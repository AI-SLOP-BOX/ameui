package ui.ame;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.util.List;

/** Self-contained guard tests for the Java AmeHost adapter. */
public final class AmeHostTest {
    private static final int MAX_RECORD_BYTES = 8 * 1024 * 1024;

    public static void main(String[] args) throws Exception {
        if (args.length > 0 && "helper".equals(args[0])) {
            runHelper(args.length > 1 ? args[1] : "program");
            return;
        }

        String javaBin = System.getProperty("java.home") + "/bin/java";
        String classpath = System.getProperty("java.class.path");
        String tree = "{\"version\":" + AmeHost.TREE_VERSION + "}";

        checkFields();
        checkCompactValidation();
        checkTreeAndEventRoundTrip(javaBin, classpath, tree);
        checkOversizedHandshake(javaBin, classpath);
        checkOversizedLine(javaBin, classpath);
        checkWriteLimit(javaBin, classpath, tree);
        checkSurrogateEscaping(javaBin, classpath);
        System.out.println("java-amehost-test-ok");
    }

    private static void checkFields() {
        String spoofed = "{\"nested\":{\"type\":\"error\",\"theme\":\"dark\"},\"other\":[]}";
        check(AmeHost.eventType(spoofed).isEmpty(), "nested type must not be extracted");
        check(AmeHost.eventTheme(spoofed).isEmpty(), "nested theme must not be extracted");
        check("headless_frame".equals(AmeHost.eventType("{\"type\":\"headless\\u005fframe\"}")),
                "escaped type must be decoded");
        check("dark".equals(AmeHost.eventTheme("{\"theme\":\"dark\",\"type\":\"x\"}")),
                "top-level theme must be extracted");
        check(AmeHost.eventType("not json").isEmpty(), "invalid JSON must not throw");
    }

    private static void checkCompactValidation() throws Exception {
        try {
            AmeHost.startProgram(List.of());
            throw new AssertionError("empty command must be rejected");
        } catch (IllegalArgumentException expected) {
            // Expected before launch.
        }
        try {
            AmeHost.start(List.of("does-not-exist"), "{\"version\":80");
            throw new AssertionError("unterminated JSON must be rejected");
        } catch (IllegalArgumentException expected) {
            // Expected from compactJson validation.
        }
    }

    private static void checkTreeAndEventRoundTrip(String javaBin, String classpath, String tree)
            throws Exception {
        AmeHost host = AmeHost.start(List.of(javaBin, "-cp", classpath, "ui.ame.AmeHostTest", "helper", "tree"), tree);
        try {
            host.sendTheme("dark", "#E98245");
            String echoed = host.next();
            check(echoed.contains("\"accent\":\"#E98245\""), "theme roundtrip: " + echoed);
            check("set_theme".equals(AmeHost.eventType(echoed)), "event type: " + echoed);
            try {
                host.sendTree("{\"version\":80} trailing");
                throw new AssertionError("trailing data must be rejected");
            } catch (IllegalArgumentException expected) {
                // Expected from compactJson validation.
            }
            try {
                host.sendBinding("query", "{\"unterminated\":");
                throw new AssertionError("invalid binding JSON must be rejected");
            } catch (IllegalArgumentException expected) {
                // Expected.
            }
        } finally {
            host.close();
        }
        host.close();
    }

    private static void checkOversizedHandshake(String javaBin, String classpath) throws Exception {
        try {
            AmeHost.startProgram(List.of(javaBin, "-cp", classpath, "ui.ame.AmeHostTest", "helper", "bad-handshake"));
            throw new AssertionError("oversized handshake must fail");
        } catch (IOException expected) {
            check(expected.getMessage() != null && !(expected.getCause() instanceof NumberFormatException),
                    "overflow must be reported safely: " + expected);
        }
    }

    private static void checkOversizedLine(String javaBin, String classpath) throws Exception {
        AmeHost host = AmeHost.startProgram(
                List.of(javaBin, "-cp", classpath, "ui.ame.AmeHostTest", "helper", "huge-line"));
        try {
            host.next();
            throw new AssertionError("oversized line must fail");
        } catch (IOException expected) {
            check(expected.getMessage().contains("8 MiB"), "line limit message: " + expected.getMessage());
        } finally {
            host.close();
        }
    }

    private static void checkWriteLimit(String javaBin, String classpath, String tree) throws Exception {
        AmeHost host = AmeHost.startProgram(
                List.of(javaBin, "-cp", classpath, "ui.ame.AmeHostTest", "helper", "program"));
        try {
            StringBuilder huge = new StringBuilder(MAX_RECORD_BYTES + 64);
            huge.append("{\"version\":").append(AmeHost.TREE_VERSION).append(",\"pad\":\"");
            while (huge.length() <= MAX_RECORD_BYTES) huge.append('x');
            huge.append("\"}");
            try {
                host.sendTree(huge.toString());
                throw new AssertionError("oversized write must fail");
            } catch (IOException expected) {
                check(expected.getMessage().contains("8 MiB"), "write limit message: " + expected.getMessage());
            }
        } finally {
            host.close();
        }
    }

    private static void checkSurrogateEscaping(String javaBin, String classpath) throws Exception {
        AmeHost host = AmeHost.startProgram(
                List.of(javaBin, "-cp", classpath, "ui.ame.AmeHostTest", "helper", "program"));
        try {
            host.failAsset("id\uD83D\uDE00", 1, "bad");
            String echoed = host.next();
            check(echoed.contains("\\ud83d\\ude00"), "surrogates must be escaped: " + echoed);
            try {
                host.sendBinding("value", "\"\\ud800\"");
                throw new AssertionError("unpaired surrogate escape must be rejected");
            } catch (IllegalArgumentException expected) {
                // Expected.
            }
        } finally {
            host.close();
        }
    }

    private static void runHelper(String mode) throws Exception {
        BufferedReader reader = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        PrintWriter writer = new PrintWriter(System.out, true, StandardCharsets.UTF_8);
        if ("bad-handshake".equals(mode)) {
            writer.println("{\"type\":\"ready\",\"protocol_version\":999999999999999999999999,\"tree_version\":80}");
            System.exit(3);
            return;
        }
        if ("tree".equals(mode)) {
            reader.readLine();
        }
        writer.println("{\"type\":\"ready\",\"protocol_version\":"
                + AmeHost.PROTOCOL_VERSION + ",\"tree_version\":" + AmeHost.TREE_VERSION + "}");
        if ("huge-line".equals(mode)) {
            StringBuilder huge = new StringBuilder(MAX_RECORD_BYTES + 1);
            while (huge.length() <= MAX_RECORD_BYTES) huge.append('x');
            writer.println(huge);
            writer.flush();
            return;
        }
        while (true) {
            String line = reader.readLine();
            if (line == null) break;
            writer.println(line);
            writer.flush();
        }
    }

    private static void check(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }
}
