/*
 * Ame host SDK for Kotlin. Mirrors java/ui/ame/AmeHost.java exactly:
 * same JSON Lines protocol and shared ViewTree version, the same
 * handshake, the same binding/asset validation contract. No dependencies.
 */
package ui.ame

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.math.BigDecimal
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.util.Base64
import java.util.HashMap
import java.util.concurrent.TimeUnit

/** Thin JSON Lines process adapter. Ame owns layout, input, and rendering. */
class AmeHost private constructor(private val process: Process) : AutoCloseable {
    public companion object {
        const val PROTOCOL_VERSION = 10
        const val TREE_VERSION = 80

        private const val MAX_RECORD_BYTES = 8 * 1024 * 1024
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

        private fun parseJson(json: String): BindingValueParser {
            val parser = BindingValueParser(json)
            parser.parse()
            return parser
        }

        @JvmStatic
        fun eventType(event: String): String = try {
            parseJson(event).stringField("type")
        } catch (_: IllegalArgumentException) {
            ""
        }

        @JvmStatic
        fun eventTheme(event: String): String = try {
            parseJson(event).stringField("theme")
        } catch (_: IllegalArgumentException) {
            ""
        }

        private fun validateAssetIdentity(assetId: String?, revision: Long) {
            require(!assetId.isNullOrEmpty() && assetId.codePointCount(0, assetId.length) <= 1024) {
                "Ame asset ID must contain 1–1024 characters"
            }
            require(revision in 0..MAX_SAFE_INTEGER) {
                "Ame asset revision must be a safe non-negative integer"
            }
        }

        private fun requireTreeVersion(json: String) {
            val parser = try {
                BindingValueParser(json).also {
                    require(it.parse()) { "ViewTree must be a JSON object" }
                }
            } catch (error: IllegalArgumentException) {
                throw IllegalArgumentException("invalid ViewTree JSON: ${error.message}", error)
            }
            require(parser.intField("version") == TREE_VERSION) {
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
                    else -> if (c < '\u0020' || Character.isSurrogate(c)) out.append("\\u%04x".format(c.code)) else out.append(c)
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
                } else if (c != ' ' && c != '\t' && c != '\n' && c != '\r') {
                    out.append(c)
                }
            }
            val result = out.toString()
            BindingValueParser(result).parse()
            return result
        }

        private fun validateBindingValue(json: String) {
            BindingValueParser(json).parse()
        }
    }

    private val stdin: OutputStream = process.outputStream
    private val stdout: InputStream = process.inputStream
    private val readLock = Any()
    private val writeLock = Any()
    private val readBuffer = ByteArray(8192)
    private var readOffset = 0
    private var readLimit = 0
    private var readEnd = false

    @Volatile
    private var closed = false

    /** Read one protocol event line; the runtime validates typed schemas. */
    @Throws(IOException::class)
    fun next(): String = synchronized(readLock) {
        val line = readLineBounded() ?: throw IOException("Ame host closed stdout")
        try {
            if (!BindingValueParser(line).parse()) throw IOException("Ame host event must be a JSON object")
        } catch (error: IllegalArgumentException) {
            throw IOException("invalid JSON from Ame host", error)
        }
        line
    }

    private fun readLineBounded(): String? {
        val line = ByteArrayOutputStream()
        var sawByte = false
        while (true) {
            val b = readByte()
            if (b < 0) {
                if (!sawByte) return null
                break
            }
            sawByte = true
            if (b == '\n'.code) break
            if (line.size() >= MAX_RECORD_BYTES) throw IOException("Ame host event exceeded 8 MiB")
            line.write(b)
        }
        val bytes = line.toByteArray()
        var length = bytes.size
        if (length > 0 && bytes[length - 1] == '\r'.code.toByte()) length--
        return try {
            StandardCharsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes, 0, length))
                .toString()
        } catch (error: CharacterCodingException) {
            throw IOException("Ame host produced invalid UTF-8", error)
        }
    }

    private fun readByte(): Int {
        if (readOffset >= readLimit) {
            if (readEnd) return -1
            readLimit = stdout.read(readBuffer)
            readOffset = 0
            if (readLimit <= 0) {
                readEnd = true
                readLimit = 0
                return -1
            }
        }
        return readBuffer[readOffset++].toInt() and 0xFF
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
        val fields = try {
            parseJson(ready)
        } catch (error: IllegalArgumentException) {
            throw IOException("invalid JSON from Ame host", error)
        }
        if (fields.stringField("type") != "ready"
            || fields.intField("protocol_version") != PROTOCOL_VERSION
            || fields.intField("tree_version") != TREE_VERSION
        ) {
            throw IOException("incompatible Ame host handshake: $ready")
        }
    }

    private fun closeQuietly() {
        closed = true
        try {
            stdin.close()
        } catch (_: IOException) {
            // best effort
        }
        process.destroyForcibly()
        try {
            process.waitFor()
        } catch (error: InterruptedException) {
            Thread.currentThread().interrupt()
        }
        try {
            stdout.close()
        } catch (_: IOException) {
            // best effort
        }
    }

    private fun closePipesQuietly() {
        try {
            stdin.close()
        } catch (_: IOException) {
            // best effort
        }
        try {
            stdout.close()
        } catch (_: IOException) {
            // best effort
        }
    }

    @Synchronized
    @Throws(IOException::class)
    override fun close() {
        if (closed) return
        closed = true
        var failure: IOException? = null
        try {
            stdin.close()
        } catch (error: IOException) {
            failure = error
        }
        val exit: Int
        try {
            if (!process.waitFor(2, TimeUnit.SECONDS)) {
                process.destroyForcibly()
                process.waitFor()
            }
            exit = process.exitValue()
        } catch (error: InterruptedException) {
            Thread.currentThread().interrupt()
            process.destroyForcibly()
            closePipesQuietly()
            throw IOException("interrupted while closing Ame host", error)
        }
        try {
            stdout.close()
        } catch (error: IOException) {
            if (failure == null) failure = error
        }
        failure?.let { throw it }
        if (exit != 0) throw IOException("Ame host exited with status $exit")
    }

    // Protocol records from UI and asset worker threads must never interleave.
    @Throws(IOException::class)
    private fun write(json: String) {
        synchronized(writeLock) {
            if (closed) throw IOException("Ame host is closed")
            val payload = json.toByteArray(StandardCharsets.UTF_8)
            if (payload.size > MAX_RECORD_BYTES) throw IOException("Ame host message exceeded 8 MiB")
            stdin.write(payload)
            stdin.write('\n'.code)
            stdin.flush()
        }
    }

    /** Validates JSON syntax and extracts top-level protocol fields safely. */
    private class BindingValueParser(private val source: String) {
        private val topLevelStrings = HashMap<String, String>()
        private val topLevelNumbers = HashMap<String, BigDecimal>()
        private var offset = 0

        fun parse(): Boolean {
            skipWhitespace()
            val objectStart = offset < source.length && source[offset] == '{'
            parseValue(0)
            skipWhitespace()
            if (offset != source.length) invalid("trailing data")
            return objectStart
        }

        fun stringField(key: String): String = topLevelStrings[key] ?: ""

        fun intField(key: String): Int {
            val value = topLevelNumbers[key] ?: return -1
            return try {
                value.intValueExact()
            } catch (_: ArithmeticException) {
                -1
            }
        }

        private fun parseValue(depth: Int): Any? {
            skipWhitespace()
            if (depth > 128) invalid("binding value is nested too deeply")
            if (offset >= source.length) invalid("expected a JSON value")
            return when (source[offset]) {
                'n' -> {
                    literal("null")
                    null
                }
                't' -> {
                    literal("true")
                    true
                }
                'f' -> {
                    literal("false")
                    false
                }
                '"' -> parseString()
                '[' -> {
                    parseArray(depth + 1)
                    null
                }
                '{' -> {
                    parseObject(depth + 1)
                    null
                }
                else -> parseNumber()
            }
        }

        private fun parseArray(depth: Int) {
            offset++
            skipWhitespace()
            if (take(']')) return
            do {
                parseValue(depth)
                skipWhitespace()
            } while (take(','))
            require(']')
        }

        private fun parseObject(depth: Int) {
            offset++
            skipWhitespace()
            if (take('}')) return
            do {
                skipWhitespace()
                if (offset >= source.length || source[offset] != '"') {
                    invalid("object keys must be strings")
                }
                val key = parseString()
                require(':')
                val value = parseValue(depth)
                if (depth == 1) {
                    when (value) {
                        is String -> {
                            topLevelStrings[key] = value
                            topLevelNumbers.remove(key)
                        }
                        is BigDecimal -> {
                            topLevelNumbers[key] = value
                            topLevelStrings.remove(key)
                        }
                        else -> {
                            topLevelStrings.remove(key)
                            topLevelNumbers.remove(key)
                        }
                    }
                }
                skipWhitespace()
            } while (take(','))
            require('}')
        }

        private fun parseString(): String {
            require('"')
            val decoded = StringBuilder()
            while (offset < source.length) {
                val value = source[offset++]
                if (value == '"') return decoded.toString()
                if (value < '\u0020') invalid("unescaped control character in string")
                if (value.isHighSurrogate()) {
                    if (offset >= source.length || !source[offset].isLowSurrogate()) {
                        invalid("unpaired surrogate in string")
                    }
                    decoded.append(value).append(source[offset++])
                    continue
                }
                if (value.isLowSurrogate()) invalid("unpaired surrogate in string")
                if (value != '\\') {
                    decoded.append(value)
                    continue
                }
                if (offset >= source.length) invalid("incomplete string escape")
                when (val escape = source[offset++]) {
                    '"' -> decoded.append('"')
                    '\\' -> decoded.append('\\')
                    '/' -> decoded.append('/')
                    'b' -> decoded.append('\b')
                    'f' -> decoded.append('\u000C')
                    'n' -> decoded.append('\n')
                    'r' -> decoded.append('\r')
                    't' -> decoded.append('\t')
                    'u' -> {
                        val first = parseUnicodeEscape()
                        if (first.isHighSurrogate()) {
                            if (offset + 1 >= source.length || source[offset] != '\\' || source[offset + 1] != 'u') {
                                invalid("unpaired surrogate escape")
                            }
                            offset += 2
                            val second = parseUnicodeEscape()
                            if (!second.isLowSurrogate()) invalid("invalid surrogate pair escape")
                            decoded.append(first).append(second)
                        } else if (first.isLowSurrogate()) {
                            invalid("unpaired surrogate escape")
                        } else {
                            decoded.append(first)
                        }
                    }
                    else -> invalid("invalid string escape")
                }
            }
            invalid("unterminated string")
        }

        private fun parseUnicodeEscape(): Char {
            var decoded = 0
            repeat(4) {
                if (offset >= source.length) invalid("incomplete Unicode escape")
                val digit = source[offset++]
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

        private fun parseNumber(): BigDecimal {
            val start = offset
            take('-')
            if (take('0')) {
                if (offset < source.length && source[offset] in '0'..'9') invalid("leading zero in number")
            } else {
                requireDigitOneToNine()
                while (offset < source.length && source[offset] in '0'..'9') offset++
            }
            if (take('.')) {
                requireDigit()
                while (offset < source.length && source[offset] in '0'..'9') offset++
            }
            if (take('e') || take('E')) {
                if (!take('+')) take('-')
                requireDigit()
                while (offset < source.length && source[offset] in '0'..'9') offset++
            }
            if (offset - start > 1024) invalid("number is too long")
            val number = try {
                BigDecimal(source.substring(start, offset))
            } catch (error: NumberFormatException) {
                throw IllegalArgumentException("invalid JSON number at offset $start", error)
            }
            if (number.stripTrailingZeros().scale() <= 0
                && number.abs() > BigDecimal.valueOf(MAX_SAFE_INTEGER)
            ) {
                invalid("binding integers must be cross-language safe")
            }
            if (!number.toDouble().isFinite()) invalid("binding floats must be finite")
            return number
        }

        private fun literal(expected: String) {
            if (source.regionMatches(offset, expected, 0, expected.length, ignoreCase = false)) {
                offset += expected.length
            } else {
                invalid("invalid JSON literal")
            }
        }

        private fun take(expected: Char): Boolean {
            if (offset < source.length && source[offset] == expected) {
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
            while (offset < source.length) {
                val value = source[offset]
                if (value != ' ' && value != '\t' && value != '\n' && value != '\r') return
                offset++
            }
        }

        private fun requireDigit() {
            if (offset >= source.length || source[offset] !in '0'..'9') invalid("expected a digit")
            offset++
        }

        private fun requireDigitOneToNine() {
            if (offset >= source.length || source[offset] !in '1'..'9') invalid("expected a digit")
            offset++
        }

        private fun invalid(reason: String): Nothing =
            throw IllegalArgumentException("invalid Ame binding JSON at offset $offset: $reason")
    }

}
