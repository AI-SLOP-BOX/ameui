package ui.ame;

import java.util.List;

/** Minimal host-language roundtrip against a compiled .ame ViewTree. */
public final class Example {
    public static void main(String[] args) throws Exception {
        if (args.length != 2) {
            System.err.println("usage: Example JSON_HOST APP.ame");
            System.exit(2);
        }
        try (AmeHost host = AmeHost.startProgram(List.of(args[0], "--ame", args[1], "--headless"))) {
            String frame = host.next();
            System.out.println(AmeHost.eventType(frame));
            host.sendBinding("query", "\"東京\"");
            String textUpdate = host.next();
            if (!textUpdate.contains("\"name\":\"query\"") || !textUpdate.contains("東京")) {
                throw new IllegalStateException("typed query binding failed: " + textUpdate);
            }
            System.out.println("typed query binding accepted");
            host.next();
            host.sendTheme("dark");
            String themed = host.next();
            if (!"dark".equals(AmeHost.eventTheme(themed))) {
                throw new IllegalStateException("dark theme update was not applied: " + themed);
            }
            System.out.println("dark theme applied by Java host");
            // Host protocol v10: an optional #RRGGBB accent is accepted by the
            // runtime, while a malformed one is rejected before any write.
            host.sendTheme("dark", "#E98245");
            String accented = host.next();
            if (!"headless_frame".equals(AmeHost.eventType(accented))) {
                throw new IllegalStateException("accented theme update failed: " + accented);
            }
            try {
                host.sendTheme("dark", "#ABC");
                throw new IllegalStateException("invalid accent must be rejected");
            } catch (IllegalArgumentException expected) {
                // Expected: validation happens before writing to the host.
            }
            System.out.println("accented dark theme applied by Java host");
            host.sendBinding("include_archived", "true");
            String boolUpdate = host.next();
            if (!boolUpdate.contains("\"name\":\"include_archived\"") || !boolUpdate.contains("true")) {
                throw new IllegalStateException("typed boolean binding failed: " + boolUpdate);
            }
            System.out.println("typed boolean binding accepted");
            host.next();
            host.sendBinding("query", "false");
            String rejected = host.next();
            if (!"error".equals(AmeHost.eventType(rejected)) || !rejected.contains("\"binding\":\"query\"")) {
                throw new IllegalStateException("binding type mismatch was not rejected: " + rejected);
            }
            System.out.println("binding type mismatch rejected by Rust runtime");

            for (String name : List.of("maybe_count", "maybe_zoom", "maybe_enabled", "maybe_label")) {
                assertBinding(host, name, "null", "null");
            }
            assertBinding(host, "maybe_count", "42", "42");
            // Float? must accept an integral JSON token from hosts without a float distinction.
            // The JSON host echoes the raw token (`1`), not the canonicalized 1.0.
            assertBinding(host, "maybe_zoom", "1", "1");
            assertBinding(host, "maybe_enabled", "true", "true");
            assertBinding(host, "maybe_label", "\"東京\"", "\"東京\"");
            System.out.println("optional scalar null and value roundtrips accepted");
        }
    }

    private static void assertBinding(AmeHost host, String name, String jsonValue, String expectedValue) throws Exception {
        host.sendBinding(name, jsonValue);
        String update = host.next();
        if (!update.contains("\"type\":\"binding_updated\"")
                || !update.contains("\"name\":\"" + name + "\"")
                || !update.contains("\"value\":" + expectedValue)) {
            throw new IllegalStateException("binding update for " + name + " failed: " + update);
        }
        String frame = host.next();
        if (!"headless_frame".equals(AmeHost.eventType(frame))) {
            throw new IllegalStateException("binding update for " + name + " did not render: " + frame);
        }
    }
}
