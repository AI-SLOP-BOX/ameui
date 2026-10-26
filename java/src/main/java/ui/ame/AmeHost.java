package ui.ame;

import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Thin JSON Lines process adapter. Ame owns layout, input, and rendering. */
public final class AmeHost implements AutoCloseable {
    public static final int PROTOCOL_VERSION = 9;
    public static final int TREE_VERSION = 50;

    private static final Pattern VERSION = Pattern.compile("\\\"version\\\"\\s*:\\s*(\\d+)");
    private static final Pattern TYPE = Pattern.compile("\\\"type\\\"\\s*:\\s*\\\"([^\\\"]+)\\\"");
    private static final Pattern PROTOCOL = Pattern.compile("\\\"protocol_version\\\"\\s*:\\s*(\\d+)");
    private static final Pattern TREE = Pattern.compile("\\\"tree_version\\\"\\s*:\\s*(\\d+)");
    private static final Pattern THEME = Pattern.compile("\\\"theme\\\"\\s*:\\s*\\\"([^\\\"]+)\\\"");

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
        if (!line.startsWith("{") || !line.endsWith("}")) {
            throw new IOException("Ame host event must be a JSON object");
        }
        return line;
    }

    public void sendTree(String tree) throws IOException {
        String compact = compactJson(tree);
        requireTreeVersion(compact);
        write(compact);
    }

    public void sendTheme(String theme) throws IOException {
        if (!"light".equals(theme) && !"dark".equals(theme)) {
            throw new IllegalArgumentException("theme must be light or dark");
        }
        write("{\"type\":\"set_theme\",\"theme\":\"" + theme + "\"}");
    }

    public void sendBinding(String name, String jsonValue) throws IOException {
        if (name == null || !name.matches("[A-Za-z_][A-Za-z0-9_]*")) {
            throw new IllegalArgumentException("invalid Ame binding name");
        }
        String value = compactJson(jsonValue);
        write("{\"type\":\"set_binding\",\"name\":\"" + name + "\",\"value\":" + value + "}");
    }

    public static String eventType(String event) { return stringField(TYPE, event); }
    public static String eventTheme(String event) { return stringField(THEME, event); }

    @Override
    public void close() throws IOException {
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

    private void write(String json) throws IOException {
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
}
