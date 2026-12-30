package ui.ame

/*
 * Self-contained round-trip test for the Kotlin host adapter.
 * Run with: kotlin -> compile -> `java -cp ame-host-test.jar ui.ame.AmeHostRoundTripKt`.
 * Passing `helper` re-enters this file in emulation mode instead.
 */
import ui.ame.AmeHost
import java.io.File
import java.util.concurrent.TimeUnit

private val accentPattern = Regex("\"accent\":\"([^\"]+)\"")
private const val MAX_RECORD_BYTES = 8 * 1024 * 1024

fun main(args: Array<String>) {
    if (args.isNotEmpty() && args[0] == "helper") {
        if (args.getOrNull(1) == "bad-handshake") {
            val hugeVersion = "9".repeat(24)
            println("""{"type":"ready","protocol_version":$hugeVersion,"tree_version":${AmeHost.TREE_VERSION}}""")
            System.out.flush()
            kotlin.system.exitProcess(3)
        }
        if (args.getOrNull(1) == "huge-line") {
            println("""{"type":"ready","protocol_version":${AmeHost.PROTOCOL_VERSION},"tree_version":${AmeHost.TREE_VERSION}}""")
            System.out.flush()
            println("x".repeat(MAX_RECORD_BYTES + 1))
            System.out.flush()
            return
        }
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
                val accent = accentPattern.find(line)?.groupValues?.get(1).orEmpty()
                println("""{"type":"headless_frame","theme":"dark","accent":"$accent"}""")
            } else if (line.contains("\"asset_response\"")) {
                println(line)
            }
        }
        return
    }

    val jar = System.getProperty("ame.host.jar")
        ?: error("missing -Dame.host.jar=<path> system property")
    val javaBin = File(System.getProperty("java.home"), "bin/java").absolutePath
    val tree = """{"version":${AmeHost.TREE_VERSION},"root":{"id":0,"identity":{"segments":[]},"kind":{"type":"text","value":"Kotlin host"},"children":[]}}"""

    fun launch(mode: String? = null): AmeHost {
        val command = mutableListOf(javaBin, "-cp", jar, "ui.ame.AmeHostRoundTripKt", "helper")
        if (mode != null) command.add(mode)
        return AmeHost.start(command, tree)
    }

    fun launchProgram(mode: String?): AmeHost {
        val command = mutableListOf(javaBin, "-cp", jar, "ui.ame.AmeHostRoundTripKt", "helper")
        if (mode != null) command.add(mode)
        return AmeHost.startProgram(command)
    }

    check(AmeHost.eventType("""{"nested":{"type":"error"}}""").isEmpty()) {
        "nested type must not be extracted"
    }
    check(AmeHost.eventType("""{"type":"headless\u005fframe"}""") == "headless_frame") {
        "escaped type must be decoded"
    }
    check(AmeHost.eventType("not json").isEmpty()) { "invalid JSON must not throw" }

    val first = launch()
    try {
        val frame = first.next()
        check(frame.contains("headless_frame")) { "initial frame: $frame" }
        first.sendTheme("dark")
        val themed = first.next()
        check(themed.contains("\"theme\":\"dark\"")) { "theme roundtrip: $themed" }
        // Host protocol v10: the accent must reach the runtime verbatim.
        first.sendTheme("dark", "#E98245")
        val accented = first.next()
        check(accented.contains("\"accent\":\"#E98245\"")) { "accent roundtrip: $accented" }
        check(runCatching { first.sendTheme("dark", "#ABC") }.exceptionOrNull() != null) {
            "invalid accent must be rejected"
        }
        check(runCatching { first.sendTree("""{"version":${AmeHost.TREE_VERSION}""") }.exceptionOrNull() is IllegalArgumentException) {
            "unterminated tree JSON must be rejected"
        }
        check(runCatching { first.sendBinding("query", """{"unterminated":""") }.exceptionOrNull() is IllegalArgumentException) {
            "invalid binding JSON must be rejected"
        }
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

    try {
        launchProgram("bad-handshake")
        error("oversized handshake must fail")
    } catch (error: java.io.IOException) {
        check(error.cause !is NumberFormatException) { "overflow must be reported safely: $error" }
    }

    val huge = launchProgram("huge-line")
    try {
        huge.next()
        error("oversized line must fail")
    } catch (error: java.io.IOException) {
        check(error.message?.contains("8 MiB") == true) { "line limit message: ${error.message}" }
    } finally {
        runCatching { huge.close() }
    }

    val limiter = launch()
    try {
        val pad = "x".repeat(MAX_RECORD_BYTES + 64)
        val bigTree = """{"version":${AmeHost.TREE_VERSION},"pad":"$pad"}"""
        check(runCatching { limiter.sendTree(bigTree) }.exceptionOrNull() is java.io.IOException) {
            "oversized write must fail"
        }
    } finally {
        limiter.close()
    }

    val assetHost = launch()
    try {
        assetHost.next() // initial frame
        assetHost.failAsset("id\uD83D\uDE00", 1, "bad")
        val echoed = assetHost.next()
        check(echoed.contains("\\ud83d\\ude00")) { "surrogates must be escaped: $echoed" }
        check(runCatching { assetHost.sendBinding("value", "\"\\ud800\"") }.exceptionOrNull() is IllegalArgumentException) {
            "unpaired surrogate escape must be rejected"
        }
    } finally {
        assetHost.close()
    }
    println("kotlin-roundtrip-ok")
}
