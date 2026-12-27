package com.rork.markdown.patches

/** The fixture steps and transcript that `docs/PatchFormat.md` defines for patch format 1.0. */
internal object PatchTranscript {
    /**
     * Runs every step of a fixture case on a new consumer and returns the transcript.
     *
     * @param input The text of the case's `input.txt`, one step per line.
     * @param patch Returns the bytes of the patch file with the given name, or `null` when the case
     *   holds no such file.
     * @return The transcript, which matches the case's `expected.txt` byte for byte when the
     *   consumer follows the specification.
     * @throws IllegalArgumentException A step cannot be read or names a missing patch.
     */
    fun replay(input: String, patch: (String) -> ByteArray?): String {
        val consumer = PatchConsumer()
        val transcript = StringBuilder()
        for (line in lines(input)) {
            transcript.append("> ").append(line).append('\n')
            val unreadable = "The step `$line` does not follow the step grammar in PatchFormat.md."
            when {
                line.startsWith("append ") -> {
                    val quoted = unquote(line.removePrefix("append "))
                    require(quoted != null && quoted.second.isEmpty()) { unreadable }
                    consumer.append(quoted.first)
                }
                line.startsWith("reset ") -> {
                    val arguments = line.removePrefix("reset ")
                    val generation = arguments.substringBefore(' ').toULongOrNull()
                    val quoted = unquote(arguments.substringAfter(' ', missingDelimiterValue = ""))
                    require(generation != null && quoted != null && quoted.second.isEmpty()) {
                        unreadable
                    }
                    consumer.reset(generation, quoted.first)
                    transcript.append(model(consumer))
                }
                line == "no-snapshot" -> {
                    if (consumer.receiveNoSnapshot()) {
                        transcript.append("plain text\n")
                    }
                    transcript.append(model(consumer))
                }
                line.startsWith("patch ") -> {
                    val bytes =
                        requireNotNull(patch(line.removePrefix("patch "))) {
                            "The step `$line` names a patch that the case folder does not hold."
                        }
                    transcript.append(delivery(consumer.receive(bytes)))
                    transcript.append(model(consumer))
                }
                else -> throw IllegalArgumentException(unreadable)
            }
        }
        return transcript.toString()
    }

    /**
     * Quotes text the way that fixture steps and transcripts write it.
     *
     * The quotation mark, the backslash, the line feed, the carriage return and the tab get their
     * own escapes. Every other code point of the general category Cc is written in uppercase
     * hexadecimal, such as `\u{1B}`. A surrogate that is not part of a pair becomes U+FFFD, as it
     * does when UTF-16 is decoded leniently.
     */
    fun quote(text: CharSequence): String {
        val quoted = StringBuilder(text.length + 2).append('"')
        var index = 0
        while (index < text.length) {
            val codePoint = Character.codePointAt(text, index)
            index += Character.charCount(codePoint)
            when {
                codePoint == '"'.code -> quoted.append("\\\"")
                codePoint == '\\'.code -> quoted.append("\\\\")
                codePoint == '\n'.code -> quoted.append("\\n")
                codePoint == '\r'.code -> quoted.append("\\r")
                codePoint == '\t'.code -> quoted.append("\\t")
                Character.getType(codePoint) == Character.CONTROL.toInt() ->
                    quoted.append("\\u{${Integer.toHexString(codePoint).uppercase()}}")
                Character.getType(codePoint) == Character.SURROGATE.toInt() ->
                    quoted.append('�')
                else -> quoted.appendCodePoint(codePoint)
            }
        }
        return quoted.append('"').toString()
    }

    /** Reads a string that [quote] wrote, and returns it with the rest of the line after it. */
    fun unquote(text: String): Pair<String, String>? {
        if (!text.startsWith('"')) {
            return null
        }
        val unquoted = StringBuilder()
        var index = 1
        while (index < text.length) {
            val character = text[index]
            index += 1
            if (character == '"') {
                return unquoted.toString() to text.substring(index)
            }
            if (character != '\\') {
                unquoted.append(character)
                continue
            }
            when (text.getOrNull(index)) {
                '"' -> unquoted.append('"')
                '\\' -> unquoted.append('\\')
                'n' -> unquoted.append('\n')
                'r' -> unquoted.append('\r')
                't' -> unquoted.append('\t')
                'u' -> {
                    val close = text.indexOf('}', startIndex = index)
                    if (text.getOrNull(index + 1) != '{' || close < 0) {
                        return null
                    }
                    val codePoint = text.substring(index + 2, close).toIntOrNull(radix = 16)
                    if (codePoint == null || !isScalarValue(codePoint)) {
                        return null
                    }
                    unquoted.appendCodePoint(codePoint)
                    index = close
                }
                else -> return null
            }
            index += 1
        }
        return null
    }

    private fun isScalarValue(codePoint: Int): Boolean =
        codePoint in 0..0x10FFFF && Character.getType(codePoint) != Character.SURROGATE.toInt()

    private fun lines(input: String): List<String> {
        val pieces = input.split('\n')
        val ended = pieces.dropLast(1).map { it.removeSuffix("\r") }
        return if (pieces.last().isEmpty()) ended else ended + pieces.last()
    }

    private fun delivery(delivery: PatchDelivery): String =
        buildString {
            append(outcomeLine(delivery.outcome)).append('\n')
            if (delivery.requestsSnapshot) {
                append("request snapshot\n")
            }
            if (delivery.showsPlainText) {
                append("plain text\n")
            }
            if (delivery.outcome == PatchOutcome.Applied) {
                if (delivery.replacedInput) {
                    append("replaced-input\n")
                }
                for (diagnostic in delivery.diagnostics) {
                    if (diagnostic.code == PatchDiagnostic.REPLACED_INPUT_CODE) {
                        append("diagnostic replaced-input ${diagnostic.start}..${diagnostic.end} ")
                        append("value=${diagnostic.value}\n")
                    }
                }
            }
        }

    private fun outcomeLine(outcome: PatchOutcome): String =
        when (outcome) {
            PatchOutcome.Applied -> "applied"
            PatchOutcome.DroppedOlderGeneration -> "dropped older-generation"
            PatchOutcome.DroppedOlderRevision -> "dropped older-revision"
            PatchOutcome.IgnoredAwaitingSnapshot -> "ignored awaiting-snapshot"
            PatchOutcome.Gap -> "gap"
            is PatchOutcome.Rejected -> "rejected ${outcome.failure.code}"
        }

    /** Writes the generation, the revision and every record of the model that a consumer holds. */
    fun model(consumer: PatchConsumer): String =
        buildString {
            append("model generation=${consumer.generation} revision=${consumer.revision}")
            consumer.plainTextFrom?.let { append(" plain-text-from=$it") }
            if (consumer.isAwaitingSnapshot) {
                append(" awaiting-snapshot")
            }
            if (consumer.showsPlainText) {
                append(" plain-text")
            }
            append('\n')
            for (block in consumer.blocks) {
                append("block ${block.id}\n")
                var index = 0
                while (index < block.records.size) {
                    val record = block.records[index]
                    append("  ".repeat(record.depth + 1))
                    append(recordLine(record, consumer.source)).append('\n')
                    index += if (record.kind.name == null) maxOf(record.size.toInt(), 1) else 1
                }
            }
        }

    private fun recordLine(record: PatchRecord, source: CharSequence): String {
        val start = minOf(record.start, source.length.toLong()).toInt()
        val end = maxOf(minOf(record.end, source.length.toLong()).toInt(), start)
        val sourceText = quote(source.subSequence(start, end))
        val range = "${record.start}..${record.end}"
        val name =
            record.kind.name ?: return "unknown kind=${record.kind.value} $range $sourceText"
        return buildString {
            append("$name $range")
            if (record.flags != 0) {
                append(" flags=${record.flags}")
            }
            fun string(index: Int): String = quote(record.strings.getOrElse(index) { "" })
            when (record.kind) {
                RecordKind.TEXT -> append(" $sourceText")
                RecordKind.REPLACED -> append(" ${string(0)}")
                RecordKind.CODE -> append(" info=${string(0)}")
                RecordKind.LINK, RecordKind.IMAGE ->
                    append(" destination=${string(0)} title=${string(1)}")
                else ->
                    if (record.values.any { it != 0L }) {
                        append(" values=${record.values.joinToString(",")}")
                    }
            }
        }
    }
}
