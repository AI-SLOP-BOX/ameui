/*
 * Ame host SDK for Kotlin. Mirrors java/ui/ame/AmeHost.java exactly:
 * same JSON Lines protocol and shared ViewTree version, the same
 * handshake, the same binding/asset validation contract. No dependencies.
 */
package ui.ame

import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.IOException
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.math.BigDecimal
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.util.Base64
import java.util.concurrent.TimeUnit
import java.util.regex.Matcher
import java.util.regex.Pattern

/** Thin JSON Lines process adapter. Ame owns layout, input, and rendering. */
class AmeHost private constructor(private val process: Process) : AutoCloseable {
    public companion object {
        const val PROTOCOL_VERSION = 10
        const val TREE_VERSION = 80

        private val VERSION = Pattern.compile("\\\"version\\\"\\s*:\\s*(\\d+)(?=\\s*[,}])")
        private val TYPE = Pattern.compile("\\\"type\\\"\\s*:\\s*\\\"([^\\\"]+)\\\"")
        private val PROTOCOL = Pattern.compile("\\\"protocol_version\\\"\\s*:\\s*(\\d+)(?=\\s*[,}])")
        private val TREE = Pattern.compile("\\\"tree_version\\\"\\s*:\\s*(\\d+)(?=\\s*[,}])")
        private val THEME = Pattern.compile("\\\"theme\\\"\\s*:\\s*\\\"([^\\\"]+)\\\"")

        private const val MAX_SAFE_INTEGER = 9_007_199_254_740_991L
        private val BINDING_NAME = Regex("[A-Za-z_][A-Za-z0-9_]*")
        private val ACCENT = Regex("#[0-9a-fA-F]{6}")

        /** Start the host with a complete replacement tree; validates the handshake. */
        @JvmStatic
        fun start(command: List<String>, initialTree: String): AmeHost {
            val compact = compactJson(initialTree)
            requireTreeVersion(compact)
            val host = launch(command)
            try {
                host.write(compact)
                host.waitReady()
                return host
            } catch (error: Exception) {
                host.closeQuietly()
                throw error
            }
        }

        /** Start the host in program mode (embedded.ame); validates the handshake. */
        @JvmStatic
        fun startProgram(command: List<String>): AmeHost {
            val host = launch(command)
            try {
                host.waitReady()
                return host
            } catch (error: Exception) {
                host.closeQuietly()
                throw error
            }
        }

        private fun launch(command: List<String>): AmeHost {
            require(command.isNotEmpty()) { "Ame host command must not be empty" }
            val process = ProcessBuilder(command).redirectError(ProcessBuilder.Redirect.INHERIT).start()
            return AmeHost(process)
        }

        private fun intField(pattern: Pattern, json: String): Int {
            val matcher: Matcher = pattern.matcher(json)
            return if (matcher.find()) matcher.group(1).toInt() else -1
        }

        private fun stringField(pattern: Pattern, json: String): String {
            val matcher: Matcher = pattern.matcher(json)
            return if (matcher.find()) matcher.group(1) else ""
        }

        @JvmStatic
        fun eventType(event: String): String = stringField(TYPE, event)

        @JvmStatic
        fun eventTheme(event: String): String = stringField(THEME, event)

        private fun validateAssetIdentity(assetId: String?, revision: Long) {
            require(!assetId.isNullOrEmpty() && assetId.codePointCount(0, assetId.length) <= 1024) {
                "Ame asset ID must contain 1–1024 characters"
            }
            require(revision in 0..MAX_SAFE_INTEGER) {
                "Ame asset revision must be a safe non-negative integer"
            }
        }

        private fun requireTreeVersion(json: String) {
            require(intField(VERSION, json) == TREE_VERSION) {
                "ViewTree must use version $TREE_VERSION"
            }
        }

        private fun quoteJson(value: String): String {
            val out = StringBuilder(value.length + 2).append('"')
            for (c in value) {
                when (c) {
                    '"' -> out.append("\\\"")
                    '\\' -> out.append("\\\\")
                    '\b' -> out.append("\\b")
                    '\u000C' -> out.append("\\f")
                    '\n' -> out.append("\\n")
                    '\r' -> out.append("\\r")
                    '\t' -> out.append("\\t")
                    else -> if (c < '\u0020') out.append("\\u%04x".format(c.code)) else out.append(c)
                }
            }
            return out.append('"').toString()
        }

        private fun compactJson(json: String): String {
            val out = StringBuilder(json.length)
            var quoted = false
            var escaped = false
            for (c in json) {
                if (quoted) {
                    out.append(c)
                    if (escaped) escaped = false
                    else if (c == '\\') escaped = true
                    else if (c == '"') quoted = false
                } else if (c == '"') {
                    quoted = true
                    out.append(c)
                } else if (!c.isWhitespace()) {
                    out.append(c)
                }
            }
            return out.toString()
        }

        private fun validateBindingValue(json: String) {
            BindingValueParser(json).parse()
        }
    }

    private val input: BufferedWriter = BufferedWriter(
        OutputStreamWriter(process.outputStream, StandardCharsets.UTF_8)
    )
    private val output: BufferedReader = BufferedReader(
        InputStreamReader(process.inputStream, StandardCharsets.UTF_8)
    )
    @Volatile
    private var closed = false

    /** Read one protocol event line; the runtime validates typed schemas. */
    @Throws(IOException::class)
    fun next(): String {
        val line = output.readLine() ?: throw IOException("Ame host closed stdout")
        if (!isJsonObjectStrict(line)) throw IOException("Ame host event must be a JSON object")
        return line
    }

    private fun isJsonObjectStrict(line: String): Boolean = try {
        BindingValueParser(line).parse()
    } catch (_: IllegalArgumentException) {
        false
    }

    @Throws(IOException::class, IllegalArgumentException::class)
    fun sendTree(json: String) {
        val compact = compactJson(json)
        requireTreeVersion(compact)
        write(compact)
    }

    /**
     * Send a theme update. A non-null accent is the optional host protocol v10
     * #RRGGBB brand colour; null keeps the v9 wire shape and runtime palette.
     */
    @Throws(IOException::class, IllegalArgumentException::class)
    fun sendTheme(theme: String, accent: String? = null) {
        require(theme == "light" || theme == "dark") { "theme must be light or dark" }
        if (accent == null) {
            write("{\"type\":\"set_theme\",\"theme\":\"$theme\"}")
            return
        }
        require(ACCENT.matches(accent)) { "accent must be '#RRGGBB'" }
        write("{\"type\":\"set_theme\",\"theme\":\"$theme\",\"accent\":\"$accent\"}")
    }

    @Throws(IOException::class, IllegalArgumentException::class)
    fun sendBinding(name: String, jsonValue: String) {
        require(BINDING_NAME.matches(name)) { "invalid Ame binding name" }
        validateBindingValue(jsonValue)
        val value = compactJson(jsonValue)
        write("{\"type\":\"set_binding\",\"name\":\"$name\",\"value\":$value}")
    }

    @Throws(IOException::class, IllegalArgumentException::class)
    fun sendAsset(assetId: String, revision: Long, mime: String, data: ByteArray) {
        validateAssetIdentity(assetId, revision)
        require(data.size in 1..4_194_304) {
            "Ame asset data must contain 1–4 MiB of bytes"
        }
        require(mime in setOf("image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml")) {
            "unsupported Ame asset MIME type: $mime"
        }
        if (mime == "image/svg+xml") {
            try {
                StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(data))
            } catch (error: CharacterCodingException) {
                throw IllegalArgumentException("SVG asset data must be valid UTF-8", error)
            }
        }
        val encoded = Base64.getEncoder().encodeToString(data)
        write(
            "{\"type\":\"asset_response\",\"asset_id\":${quoteJson(assetId)}," +
                "\"revision\":$revision,\"mime\":${quoteJson(mime)},\"data\":${quoteJson(encoded)}}"
        )
    }

    @Throws(IOException::class, IllegalArgumentException::class)
    fun failAsset(assetId: String, revision: Long, message: String) {
        validateAssetIdentity(assetId, revision)
        require(message.isNotEmpty()) { "Ame asset error message must not be empty" }
        val truncated = if (message.codePointCount(0, message.length) > 1024) {
            val end = message.offsetByCodePoints(0, 1024)
            message.substring(0, end)
        } else {
            message
        }
        write(
            "{\"type\":\"asset_response\",\"asset_id\":${quoteJson(assetId)}," +
                "\"revision\":$revision,\"error\":${quoteJson(truncated)}}"
        )
    }

    private fun waitReady() {
        val ready = next()
        if (stringField(TYPE, ready) != "ready"
            || intField(PROTOCOL, ready) != PROTOCOL_VERSION
            || intField(TREE, ready) != TREE_VERSION
        ) {
            throw IOException("incompatible Ame host handshake: $ready")
        }
    }

    private fun closeQuietly() {
        try {
            input.close()
        } catch (_: IOException) {
            // best effort
        }
        if (process.isAlive) {
            process.destroyForcibly()
            process.waitFor()
        }
    }

    @Synchronized
    @Throws(IOException::class)
    override fun close() {
        if (closed) return
        closed = true
        try {
            input.close()
            if (!process.waitFor(2, TimeUnit.SECONDS)) {
                process.destroyForcibly()
                process.waitFor()
            }
            if (process.exitValue() != 0) {
                throw IOException("Ame host exited with status ${process.exitValue()}")
            }
        } catch (error: InterruptedException) {
            Thread.currentThread().interrupt()
            process.destroyForcibly()
            throw IOException("interrupted while closing Ame host", error)
        }
    }

    // Protocol records from UI and asset worker threads must never interleave.
    @Synchronized
    @Throws(IOException::class)
    private fun write(json: String) {
        if (closed) throw IOException("Ame host is closed")
        input.write(json)
        input.newLine()
        input.flush()
    }

    /** Validates JSON syntax and the cross-language numeric value contract. */
    private class BindingValueParser(private val source: String?) {
        private var offset = 0

        fun parse(): Boolean {
            requireNotNull(source) { "binding value must not be null" }
            skipWhitespace()
            val objectStart = offset < source!!.length && source!![offset] == '{'
            parseValue(0)
            skipWhitespace()
            if (offset != source!!.length) invalid("trailing data")
            return objectStart
        }

        private fun parseValue(depth: Int) {
            skipWhitespace()
            if (depth > 128) invalid("binding value is nested too deeply")
            if (offset >= source!!.length) invalid("expected a JSON value")
            when (source!![offset]) {
                'n' -> literal("null")
                't' -> literal("true")
                'f' -> literal("false")
                '"' -> parseString()
                '[' -> {
                    offset++
                    skipWhitespace()
                    if (take(']')) return
                    do {
                        parseValue(depth + 1)
                        skipWhitespace()
                    } while (take(','))
                    require(']')
                }
                '{' -> {
                    offset++
                    skipWhitespace()
                    if (take('}')) return
                    do {
                        skipWhitespace()
                        if (offset >= source!!.length || source!![offset] != '"') {
                            invalid("object keys must be strings")
                        }
                        parseString()
                        require(':')
                        parseValue(depth + 1)
                        skipWhitespace()
                    } while (take(','))
                    require('}')
                }
                else -> parseNumber()
            }
        }

        private fun parseString() {
            require('"')
            while (offset < source!!.length) {
                val value = source!![offset++]
                if (value == '"') return
                if (value < '\u0020') invalid("unescaped control character in string")
                if (value.isHighSurrogate()) {
                    if (offset >= source!!.length || !source!![offset].isLowSurrogate()) {
                        invalid("unpaired surrogate in string")
                    }
                    offset++
                    continue
                }
                if (value.isLowSurrogate()) invalid("unpaired surrogate in string")
                if (value != '\\') continue
                if (offset >= source!!.length) invalid("incomplete string escape")
                val escape = source!![offset++]
                if (escape == 'u') {
                    val decoded = parseUnicodeEscape()
                    if (decoded.isHighSurrogate()) {
                        if (offset + 1 >= source!!.length || source!![offset] != '\\' || source!![offset + 1] != 'u') {
                            invalid("unpaired surrogate escape")
                        }
                        offset += 2
                        if (!parseUnicodeEscape().isLowSurrogate()) invalid("invalid surrogate pair escape")
                    } else if (decoded.isLowSurrogate()) {
                        invalid("unpaired surrogate escape")
                    }
                } else if ("\"\\/bfnrt".indexOf(escape) < 0) {
                    invalid("invalid string escape")
                }
            }
            invalid("unterminated string")
        }

        private fun parseUnicodeEscape(): Char {
            var decoded = 0
            repeat(4) {
                if (offset >= source!!.length) invalid("incomplete Unicode escape")
                val digit = source!![offset++]
                val value = when {
                    digit in '0'..'9' -> digit - '0'
                    digit in 'a'..'f' -> digit - 'a' + 10
                    digit in 'A'..'F' -> digit - 'A' + 10
                    else -> -1
                }
                if (value < 0) invalid("invalid Unicode escape")
                decoded = (decoded shl 4) or value
            }
            return decoded.toChar()
        }

        private fun parseNumber() {
            val start = offset
            take('-')
            if (take('0')) {
                if (offset < source!!.length && source!![offset] in '0'..'9') invalid("leading zero in number")
            } else {
                requireDigitOneToNine()
                while (offset < source!!.length && source!![offset] in '0'..'9') offset++
            }
            if (take('.')) {
                requireDigit()
                while (offset < source!!.length && source!![offset] in '0'..'9') offset++
            }
            if (take('e') || take('E')) {
                if (!take('+')) take('-')
                requireDigit()
                while (offset < source!!.length && source!![offset] in '0'..'9') offset++
            }
            val number = try {
                BigDecimal(source!!.substring(start, offset))
            } catch (error: NumberFormatException) {
                throw IllegalArgumentException("invalid JSON number at offset $start", error)
            }
            if (number.stripTrailingZeros().scale() <= 0
                && number.abs() > BigDecimal.valueOf(MAX_SAFE_INTEGER)
            ) {
                invalid("binding integers must be cross-language safe")
            }
            if (!number.toDouble().isFinite()) invalid("binding floats must be finite")
        }

        private fun literal(expected: String) {
            if (source!!.regionMatches(offset, expected, 0, expected.length, ignoreCase = false)) {
                offset += expected.length
            } else {
                invalid("invalid JSON literal")
            }
        }

        private fun take(expected: Char): Boolean {
            if (offset < source!!.length && source!![offset] == expected) {
                offset++
                return true
            }
            return false
        }

        private fun require(expected: Char) {
            skipWhitespace()
            if (!take(expected)) invalid("expected '$expected'")
        }

        private fun skipWhitespace() {
            while (offset < source!!.length) {
                val value = source!![offset]
                if (value != ' ' && value != '\t' && value != '\n' && value != '\r') return
                offset++
            }
        }

        private fun requireDigit() {
            if (offset >= source!!.length || !source!![offset] in '0'..'9') invalid("expected a digit")
            offset++;
        }

        private fun requireDigitOneToNine() {
            if (offset >= source!!.length || source!![offset] !in '1'..'9') invalid("expected a digit")
            offset++
        }

        private fun invalid(reason: String): Nothing =
            throw IllegalArgumentException("invalid Ame binding JSON at offset $offset: $reason")
    }

}
