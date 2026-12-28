package ui.ame;

import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.math.BigDecimal;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.Base64;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Thin JSON Lines process adapter. Ame owns layout, input, and rendering. */
public final class AmeHost implements AutoCloseable {
    public static final int PROTOCOL_VERSION = 10;
    public static final int TREE_VERSION = 80;

    private static final Pattern VERSION = Pattern.compile("\\\"version\\\"\\s*:\\s*(\\d+)(?=\\s*[,}])");
    private static final Pattern TYPE = Pattern.compile("\\\"type\\\"\\s*:\\s*\\\"([^\\\"]+)\\\"");
    private static final Pattern PROTOCOL = Pattern.compile("\\\"protocol_version\\\"\\s*:\\s*(\\d+)(?=\\s*[,}])");
    private static final Pattern TREE = Pattern.compile("\\\"tree_version\\\"\\s*:\\s*(\\d+)(?=\\s*[,}])");
    private static final Pattern THEME = Pattern.compile("\\\"theme\\\"\\s*:\\s*\\\"([^\\\"]+)\\\"");
    private static final Pattern ACCENT = Pattern.compile("#[0-9a-fA-F]{6}");

    private final Process process;
    private final BufferedWriter input;
    private final BufferedReader output;

    private AmeHost(Process process) {
        this.process = process;
        this.input = new BufferedWriter(new OutputStreamWriter(process.getOutputStream(), StandardCharsets.UTF_8));
        this.output = new BufferedReader(new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8));
    }

    public static AmeHost start(List<String> command, String initialTree) throws IOException {
        String compact = compactJson(initialTree);
        requireTreeVersion(compact);
        AmeHost host = launch(command);
        try {
            host.write(compact);
            host.waitReady();
            return host;
        } catch (IOException | RuntimeException error) {
            host.close();
            throw error;
        }
    }

    public static AmeHost startProgram(List<String> command) throws IOException {
        AmeHost host = launch(command);
        try {
            host.waitReady();
            return host;
        } catch (IOException | RuntimeException error) {
            host.close();
            throw error;
        }
    }

    private static AmeHost launch(List<String> command) throws IOException {
        if (command.isEmpty()) throw new IllegalArgumentException("Ame host command must not be empty");
        Process process = new ProcessBuilder(command).redirectError(ProcessBuilder.Redirect.INHERIT).start();
        return new AmeHost(process);
    }

    private void waitReady() throws IOException {
        String ready = next();
        if (!"ready".equals(stringField(TYPE, ready))
                || intField(PROTOCOL, ready) != PROTOCOL_VERSION
                || intField(TREE, ready) != TREE_VERSION) {
            throw new IOException("incompatible Ame host handshake: " + ready);
        }
    }

    public String next() throws IOException {
        String line = output.readLine();
        if (line == null) throw new IOException("Ame host closed stdout");
        try {
            if (!new BindingValueParser(line).parse()) {
                throw new IOException("Ame host event must be a JSON object");
            }
        } catch (IllegalArgumentException error) {
            throw new IOException("invalid JSON from Ame host", error);
        }
        return line;
    }

    public void sendTree(String tree) throws IOException {
        String compact = compactJson(tree);
        requireTreeVersion(compact);
        write(compact);
    }

    /** Send a theme update using the runtime palette (the v9 wire shape). */
    public void sendTheme(String theme) throws IOException {
        sendTheme(theme, null);
    }

    /**
     * Send a theme update with an optional host brand colour (host protocol
     * v10). A null accent keeps the v9 wire shape; a non-null value must be
     * #RRGGBB, matching the protocol schema and the native runtime.
     */
    public void sendTheme(String theme, String accent) throws IOException {
        if (!"light".equals(theme) && !"dark".equals(theme)) {
            throw new IllegalArgumentException("theme must be light or dark");
        }
        if (accent == null) {
            write("{\"type\":\"set_theme\",\"theme\":\"" + theme + "\"}");
            return;
        }
        if (!ACCENT.matcher(accent).matches()) {
            throw new IllegalArgumentException("accent must be '#RRGGBB'");
        }
        write("{\"type\":\"set_theme\",\"theme\":\"" + theme + "\",\"accent\":\"" + accent + "\"}");
    }

    public void sendBinding(String name, String jsonValue) throws IOException {
        if (name == null || !name.matches("[A-Za-z_][A-Za-z0-9_]*")) {
            throw new IllegalArgumentException("invalid Ame binding name");
        }
        if (jsonValue == null) throw new IllegalArgumentException("binding value must not be null");
        validateBindingValue(jsonValue);
        String value = compactJson(jsonValue);
        write("{\"type\":\"set_binding\",\"name\":\"" + name + "\",\"value\":" + value + "}");
    }

    /** Return bounded app-owned image bytes requested by the runtime. */
    public void sendAsset(String assetId, long revision, String mime, byte[] data) throws IOException {
        validateAssetIdentity(assetId, revision);
        if (data == null || data.length < 1 || data.length > 4 * 1024 * 1024) {
            throw new IllegalArgumentException("Ame asset data must contain 1–4 MiB of bytes");
        }
        if (mime == null || !List.of("image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml").contains(mime)) {
            throw new IllegalArgumentException("unsupported Ame asset MIME type: " + mime);
        }
        if ("image/svg+xml".equals(mime)) {
            try {
                StandardCharsets.UTF_8.newDecoder()
                        .onMalformedInput(CodingErrorAction.REPORT)
                        .onUnmappableCharacter(CodingErrorAction.REPORT)
                        .decode(ByteBuffer.wrap(data));
            } catch (CharacterCodingException error) {
                throw new IllegalArgumentException("SVG asset data must be valid UTF-8", error);
            }
        }
        String encoded = Base64.getEncoder().encodeToString(data);
        write("{\"type\":\"asset_response\",\"asset_id\":" + quoteJson(assetId)
                + ",\"revision\":" + revision + ",\"mime\":" + quoteJson(mime)
                + ",\"data\":" + quoteJson(encoded) + "}");
    }

    /** Return a recoverable lookup/decode failure for one requested asset. */
    public void failAsset(String assetId, long revision, String message) throws IOException {
        validateAssetIdentity(assetId, revision);
        if (message == null || message.isEmpty()) {
            throw new IllegalArgumentException("Ame asset error message must not be empty");
        }
        int end = message.offsetByCodePoints(0, Math.min(1024, message.codePointCount(0, message.length())));
        write("{\"type\":\"asset_response\",\"asset_id\":" + quoteJson(assetId)
                + ",\"revision\":" + revision + ",\"error\":"
                + quoteJson(message.substring(0, end)) + "}");
    }

    private static void validateAssetIdentity(String assetId, long revision) {
        if (assetId == null || assetId.isEmpty() || assetId.codePointCount(0, assetId.length()) > 1024) {
            throw new IllegalArgumentException("Ame asset ID must contain 1–1024 characters");
        }
        if (revision < 0 || revision > 9_007_199_254_740_991L) {
            throw new IllegalArgumentException("Ame asset revision must be a safe non-negative integer");
        }
    }

    // The Java adapter intentionally uses no JSON dependency, so strings in
    // host-generated records must be escaped here before joining the fields.
    private static String quoteJson(String value) {
        StringBuilder escaped = new StringBuilder(value.length() + 2).append('"');
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            switch (c) {
                case '"' -> escaped.append("\\\"");
                case '\\' -> escaped.append("\\\\");
                case '\b' -> escaped.append("\\b");
                case '\f' -> escaped.append("\\f");
                case '\n' -> escaped.append("\\n");
                case '\r' -> escaped.append("\\r");
                case '\t' -> escaped.append("\\t");
                default -> {
                    if (c < 0x20 || Character.isSurrogate(c)) {
                        escaped.append("\\u");
                        for (int shift = 12; shift >= 0; shift -= 4) {
                            escaped.append(Character.forDigit((c >> shift) & 0xF, 16));
                        }
                    } else {
                        escaped.append(c);
                    }
                }
            }
        }
        return escaped.append('"').toString();
    }

    public static String eventType(String event) { return stringField(TYPE, event); }
    public static String eventTheme(String event) { return stringField(THEME, event); }

    @Override
    public synchronized void close() throws IOException {
        input.close();
        try {
            if (!process.waitFor(Duration.ofSeconds(2).toMillis(), TimeUnit.MILLISECONDS)) {
                process.destroyForcibly();
                process.waitFor();
            }
            if (process.exitValue() != 0) {
                throw new IOException("Ame host exited with status " + process.exitValue());
            }
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            process.destroyForcibly();
            throw new IOException("interrupted while closing Ame host", error);
        }
    }

    // Protocol records from UI and asset worker threads must never interleave.
    private synchronized void write(String json) throws IOException {
        input.write(json);
        input.newLine();
        input.flush();
    }

    private static void requireTreeVersion(String json) {
        if (intField(VERSION, json) != TREE_VERSION) {
            throw new IllegalArgumentException("ViewTree must use version " + TREE_VERSION);
        }
    }

    private static int intField(Pattern pattern, String json) {
        Matcher matcher = pattern.matcher(json);
        return matcher.find() ? Integer.parseInt(matcher.group(1)) : -1;
    }

    private static String stringField(Pattern pattern, String json) {
        Matcher matcher = pattern.matcher(json);
        return matcher.find() ? matcher.group(1) : "";
    }

    private static String compactJson(String json) {
        StringBuilder compact = new StringBuilder(json.length());
        boolean quoted = false;
        boolean escaped = false;
        for (int i = 0; i < json.length(); i++) {
            char c = json.charAt(i);
            if (quoted) {
                compact.append(c);
                if (escaped) escaped = false;
                else if (c == '\\') escaped = true;
                else if (c == '"') quoted = false;
            } else if (c == '"') {
                quoted = true;
                compact.append(c);
            } else if (!Character.isWhitespace(c)) {
                compact.append(c);
            }
        }
        return compact.toString();
    }

    private static void validateBindingValue(String json) {
        BindingValueParser parser = new BindingValueParser(json);
        parser.parse();
    }

    /** Validates JSON syntax and the cross-language numeric value contract. */
    private static final class BindingValueParser {
        private static final BigDecimal MAX_SAFE_INTEGER = new BigDecimal("9007199254740991");
        private final String source;
        private int offset;

        private BindingValueParser(String source) {
            if (source == null) throw new IllegalArgumentException("binding value must not be null");
            this.source = source;
        }

        private boolean parse() {
            skipWhitespace();
            boolean object = offset < source.length() && source.charAt(offset) == '{';
            parseValue(0);
            skipWhitespace();
            if (offset != source.length()) invalid("trailing data");
            return object;
        }

        private void parseValue(int depth) {
            skipWhitespace();
            if (depth > 128) invalid("binding value is nested too deeply");
            if (offset >= source.length()) invalid("expected a JSON value");
            switch (source.charAt(offset)) {
                case 'n' -> literal("null");
                case 't' -> literal("true");
                case 'f' -> literal("false");
                case '"' -> parseString();
                case '[' -> parseArray(depth + 1);
                case '{' -> parseObject(depth + 1);
                default -> parseNumber();
            }
        }

        private void parseArray(int depth) {
            offset++;
            skipWhitespace();
            if (take(']')) return;
            do {
                parseValue(depth);
                skipWhitespace();
            } while (take(','));
            require(']');
        }

        private void parseObject(int depth) {
            offset++;
            skipWhitespace();
            if (take('}')) return;
            do {
                skipWhitespace();
                if (offset >= source.length() || source.charAt(offset) != '"') {
                    invalid("object keys must be strings");
                }
                parseString();
                require(':');
                parseValue(depth);
                skipWhitespace();
            } while (take(','));
            require('}');
        }

        private void parseString() {
            require('"');
            while (offset < source.length()) {
                char value = source.charAt(offset++);
                if (value == '"') return;
                if (value < 0x20) invalid("unescaped control character in string");
                if (Character.isHighSurrogate(value)) {
                    if (offset >= source.length() || !Character.isLowSurrogate(source.charAt(offset))) {
                        invalid("unpaired surrogate in string");
                    }
                    offset++;
                    continue;
                }
                if (Character.isLowSurrogate(value)) invalid("unpaired surrogate in string");
                if (value != '\\') continue;
                if (offset >= source.length()) invalid("incomplete string escape");
                char escape = source.charAt(offset++);
                if (escape == 'u') {
                    char decoded = parseUnicodeEscape();
                    if (Character.isHighSurrogate(decoded)) {
                        if (offset + 1 >= source.length() || source.charAt(offset) != '\\'
                                || source.charAt(offset + 1) != 'u') {
                            invalid("unpaired surrogate escape");
                        }
                        offset += 2;
                        if (!Character.isLowSurrogate(parseUnicodeEscape())) {
                            invalid("invalid surrogate pair escape");
                        }
                    } else if (Character.isLowSurrogate(decoded)) {
                        invalid("unpaired surrogate escape");
                    }
                } else if ("\"\\/bfnrt".indexOf(escape) < 0) {
                    invalid("invalid string escape");
                }
            }
            invalid("unterminated string");
        }

        private char parseUnicodeEscape() {
            int decoded = 0;
            for (int i = 0; i < 4; i++) {
                if (offset >= source.length()) invalid("incomplete Unicode escape");
                char digit = source.charAt(offset++);
                int value = digit >= '0' && digit <= '9' ? digit - '0'
                        : digit >= 'a' && digit <= 'f' ? digit - 'a' + 10
                        : digit >= 'A' && digit <= 'F' ? digit - 'A' + 10 : -1;
                if (value < 0) invalid("invalid Unicode escape");
                decoded = (decoded << 4) | value;
            }
            return (char) decoded;
        }

        private void parseNumber() {
            int start = offset;
            take('-');
            if (take('0')) {
                if (offset < source.length() && isDigit(source.charAt(offset))) invalid("leading zero in number");
            } else {
                requireDigitOneToNine();
                while (offset < source.length() && isDigit(source.charAt(offset))) offset++;
            }
            if (take('.')) {
                requireDigit();
                while (offset < source.length() && isDigit(source.charAt(offset))) offset++;
            }
            if (take('e') || take('E')) {
                if (!take('+')) take('-');
                requireDigit();
                while (offset < source.length() && isDigit(source.charAt(offset))) offset++;
            }
            BigDecimal number;
            try {
                number = new BigDecimal(source.substring(start, offset));
            } catch (NumberFormatException error) {
                throw new IllegalArgumentException("invalid JSON number at offset " + start, error);
            }
            if (number.stripTrailingZeros().scale() <= 0
                    && number.abs().compareTo(MAX_SAFE_INTEGER) > 0) {
                invalid("binding integers must be cross-language safe");
            }
            if (!Double.isFinite(number.doubleValue())) {
                invalid("binding floats must be finite");
            }
        }

        private void literal(String expected) {
            if (!source.startsWith(expected, offset)) invalid("invalid JSON literal");
            offset += expected.length();
        }

        private boolean take(char expected) {
            if (offset < source.length() && source.charAt(offset) == expected) {
                offset++;
                return true;
            }
            return false;
        }

        private void require(char expected) {
            skipWhitespace();
            if (!take(expected)) invalid("expected '" + expected + "'");
        }

        private void skipWhitespace() {
            while (offset < source.length()) {
                char value = source.charAt(offset);
                if (value != ' ' && value != '\t' && value != '\n' && value != '\r') return;
                offset++;
            }
        }

        private void requireDigit() {
            if (offset >= source.length() || !isDigit(source.charAt(offset))) invalid("expected a digit");
            offset++;
        }

        private void requireDigitOneToNine() {
            if (offset >= source.length() || source.charAt(offset) < '1' || source.charAt(offset) > '9') {
                invalid("expected a digit");
            }
            offset++;
        }

        private static boolean isDigit(char value) {
            return value >= '0' && value <= '9';
        }

        private void invalid(String reason) {
            throw new IllegalArgumentException("invalid Ame binding JSON at offset " + offset + ": " + reason);
        }
    }
}
