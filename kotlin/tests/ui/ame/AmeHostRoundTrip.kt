package ui.ame

/*
 * Self-contained round-trip test for the Kotlin host adapter.
 * Run with: kotlin -> compile -> `java -cp ame-host-test.jar ui.ame.AmeHostRoundTripKt`.
 * Passing `helper` re-enters this file in emulation mode instead.
 */
import ui.ame.AmeHost
import java.io.File
import java.util.concurrent.TimeUnit

fun main(args: Array<String>) {
    if (args.isNotEmpty() && args[0] == "helper") {
        val reader = System.`in`.bufferedReader()
        var handshakeDone = false
        while (true) {
            val line = reader.readLine() ?: break
            if (!handshakeDone) {
                println("""{"type":"ready","protocol_version":${AmeHost.PROTOCOL_VERSION},"tree_version":${AmeHost.TREE_VERSION}}""")
                println("""{"type":"headless_frame","theme":"light"}""")
                handshakeDone = true
                continue
            }
            if (line.contains("\"set_binding\"")) {
                println("""{"type":"binding_updated","name":"query","value":"東京"}""")
                println("""{"type":"headless_frame","theme":"light"}""")
            } else if (line.contains("\"set_theme\"") && line.contains("\"theme\":\"dark\"")) {
                println("""{"type":"headless_frame","theme":"dark"}""")
            }
        }
        return
    }

    val jar = System.getProperty("ame.host.jar")
        ?: error("missing -Dame.host.jar=<path> system property")
    val javaBin = File(System.getProperty("java.home"), "bin/java").absolutePath
    val tree = """{"version":${AmeHost.TREE_VERSION},"root":{"id":0,"identity":{"segments":[]},"kind":{"type":"text","value":"Kotlin host"},"children":[]}}"""

    fun launch(): AmeHost =
        AmeHost.start(listOf(javaBin, "-cp", jar, "ui.ame.AmeHostRoundTripKt", "helper"), tree)

    val first = launch()
    try {
        val frame = first.next()
        check(frame.contains("headless_frame")) { "initial frame: $frame" }
        first.sendTheme("dark")
        val themed = first.next()
        check(themed.contains("\"theme\":\"dark\"")) { "theme roundtrip: $themed" }
    } finally {
        first.close()
    }

    val second = launch()
    try {
        second.next() // initial frame
        second.sendBinding("query", "\"東京\"")
        val updated = second.next()
        check(updated.contains("binding_updated") && updated.contains("東京")) { "binding: $updated" }
        second.next() // rendered frame
    } finally {
        second.close()
    }
    println("kotlin-roundtrip-ok")
}
