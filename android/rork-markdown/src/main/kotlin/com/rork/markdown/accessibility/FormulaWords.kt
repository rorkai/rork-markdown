package com.rork.markdown.accessibility

import com.rork.markdown.accessibility.FormulaToken.Kind
import java.text.Normalizer
import java.util.Locale

/** A language that a formula can be read in, which the core names by its place in this list. */
internal enum class FormulaLanguage(val locale: Locale) {
    /** English in the words of MathSpeak, as Speech Rule Engine 4.1.6 speaks it. */
    ENGLISH(Locale.ENGLISH),

    /** Russian in words from the Russian rules of MathCAT 0.7.7. */
    RUSSIAN(Locale.forLanguageTag("ru")),
}

/**
 * Turns the tokens of a formula into words.
 *
 * Each token has words of its own. Russian follows MathCAT in two places. An accent follows its base,
 * as in "икс крышка", with "снизу" after an accent below. A root with an index reads as "корень
 * степени 3 из икс", and a root that starts while the index of another one is open reads as the root
 * of that index.
 *
 * `fixtures/formula-words` holds the names and some formulas with their words for all platforms.
 */
internal class FormulaWords(private val language: FormulaLanguage) {
    private val isEnglish = language == FormulaLanguage.ENGLISH

    /** Returns the words of a formula. */
    fun of(tokens: List<FormulaToken>): String {
        val words = ArrayList<String>()
        var openIndexes = 0
        val openAccents = ArrayDeque<Kind>()
        var isAccentBelow = false
        for ((position, token) in tokens.withIndex()) {
            val followsAccentBelow = isAccentBelow
            isAccentBelow = false
            when (token.kind) {
                Kind.SYMBOL -> {
                    val name = nameOf(token.text)
                    if (words.isNotEmpty() && isMark(name)) {
                        words[words.lastIndex] += name
                    } else {
                        words += name
                    }
                }
                Kind.NUMBER -> words += numberName(token.text)
                Kind.NAME -> words += operatorName(token.text)
                Kind.TEXT -> words += token.text
                Kind.ROOT_INDEX -> {
                    openIndexes++
                    words += if (isEnglish) "root index" else "корень степени"
                }
                Kind.START_ROOT -> {
                    val root = if (openIndexes > 0) "из" else "квадратный корень из"
                    if (openIndexes > 0) openIndexes--
                    words += if (isEnglish) "start root" else root
                }
                Kind.MODIFYING_ABOVE, Kind.MODIFYING_BELOW -> {
                    openAccents += token.kind
                    val side = if (token.kind == Kind.MODIFYING_ABOVE) "above" else "below"
                    words += if (isEnglish) "modifying $side" else quantity(tokens, position)
                }
                Kind.WITH -> {
                    val isBelow = openAccents.removeLastOrNull() == Kind.MODIFYING_BELOW
                    isAccentBelow = isBelow && !isEnglish
                    words += if (isEnglish) "with" else ""
                }
                Kind.START_MATRIX -> {
                    val (rows, columns) = token.first to token.second
                    words +=
                        if (isEnglish) {
                            "start $rows by $columns matrix"
                        } else {
                            "матрица $rows на $columns"
                        }
                }
                Kind.ROW ->
                    words += if (isEnglish) "${ordinal(token.first)} row" else "строка ${token.first}"
                Kind.COLUMN ->
                    words +=
                        if (isEnglish) "${ordinal(token.first)} column" else "столбец ${token.first}"
                else -> words += marks.getValue(token.kind)[language]
            }
            if (followsAccentBelow) words += "снизу"
        }
        return words.map(String::trim).filter(String::isNotEmpty).joinToString(" ")
    }

    /**
     * Returns the name of a character, such as "plus" for `+`.
     *
     * A letter or a digit of a mathematical alphabet that has no entry, such as `𝐯` or `ℝ`, reads as
     * the words for its style before the name of its plain character, so `ℝ` reads as "double struck
     * upper R". Any other character without a name reads as itself, which the screen reader names in
     * the language of the formula.
     */
    fun nameOf(character: String): String =
        characterNames[character]?.get(language) ?: styledNameOf(character) ?: character

    private fun styledNameOf(character: String): String? {
        val styles = stylesOf(character.codePointAt(0)) ?: return null
        val plain = plain(character)
        val isCharacter = plain.codePointCount(0, plain.length) == 1
        if (!isCharacter || plain == character) return null
        return (styles + nameOf(plain)).joinToString(" ")
    }

    /**
     * Returns a number with the words for the style of its digits before each run of digits from a
     * mathematical alphabet, as `\mathbb{1}` reads as "double struck 1".
     *
     * A character that is not a digit, such as a decimal point, joins the run beside it.
     */
    private fun numberName(digits: String): String {
        val runs = ArrayList<Pair<List<String>?, StringBuilder>>()
        for (character in digits.codePoints()) {
            val styles =
                stylesOf(character) ?: if (Character.isDigit(character)) emptyList() else null
            val plain = plain(String(Character.toChars(character)))
            val last = runs.lastOrNull()
            if (last != null && (styles == null || last.first == null || styles == last.first)) {
                runs[runs.lastIndex] = (last.first ?: styles) to last.second.append(plain)
            } else {
                runs += styles to StringBuilder(plain)
            }
        }
        return runs.joinToString(" ") { (styles, text) ->
            (styles.orEmpty() + text.toString()).joinToString(" ")
        }
    }

    /**
     * Returns the words for the style of a character of a mathematical alphabet, such as "double
     * struck" for `ℝ`, or `null` for any other character.
     *
     * The style comes from the Unicode name of the character, such as "DOUBLE-STRUCK CAPITAL R".
     * Letters in formulas are italic already, so English says "italic" for a letter only beside
     * another style, as in "bold italic a", and Russian never says it for a letter. Russian leaves out
     * the other styles that MathCAT does not name.
     */
    private fun stylesOf(character: Int): List<String>? {
        val name = Character.getName(character) ?: return null
        if (!name.startsWith("MATHEMATICAL ") && character !in LETTERLIKE_SYMBOLS) return null
        val found = name.split(' ').filter(styles::containsKey)
        if (found.isEmpty()) return null
        val saysItalic =
            !Character.isAlphabetic(character) || isEnglish && found != listOf("ITALIC")
        val said = found.filter { saysItalic || it != "ITALIC" }
        return said.map { styles.getValue(it)[language] }.filter(String::isNotEmpty)
    }

    /**
     * Returns the name of an operator such as `sin`, the name of its character when it is only one,
     * such as the `𝔼` of `\operatorname*{\mathbb{E}}`, or the operator as it is written.
     */
    private fun operatorName(name: String): String {
        operatorNames[name]?.let { return it[language] }
        if (name.codePointCount(0, name.length) == 1) return nameOf(name)
        return name.replace(THIN_SPACE, ' ')
    }

    /**
     * Returns "количество", the word of MathCAT for a base of more than one token, if the base of the
     * accent that starts at a position has more than one, or nothing otherwise.
     */
    private fun quantity(tokens: List<FormulaToken>, position: Int): String {
        var depth = 0
        var count = 0
        for (token in tokens.subList(position + 1, tokens.size)) {
            when (token.kind) {
                Kind.MODIFYING_ABOVE, Kind.MODIFYING_BELOW -> depth++
                Kind.WITH -> if (depth-- == 0) break
                else -> {}
            }
            if (++count > 1) return "количество"
        }
        return ""
    }

    private companion object {
        /** The words of the tokens that always read the same. */
        val marks =
            mapOf(
                Kind.NOT to Words("not", "не"),
                Kind.START_FRACTION to Words("start fraction", "дробь числитель"),
                Kind.OVER to Words("over", "знаменатель"),
                Kind.END_FRACTION to Words("end fraction", "конец дроби"),
                Kind.START_BINOMIAL to Words("start binomial", "число сочетаний из"),
                Kind.CHOOSE to Words("choose", "по"),
                Kind.END_BINOMIAL to Words("end binomial", "конец числа сочетаний"),
                Kind.END_ROOT to Words("end root", "конец корня"),
                Kind.SUPERSCRIPT to Words("superscript", "верхний индекс"),
                Kind.SUBSCRIPT to Words("subscript", "нижний индекс"),
                Kind.BASELINE to Words("baseline", "конец индекса"),
                Kind.UNDERSCRIPT to Words("underscript", "снизу"),
                Kind.OVERSCRIPT to Words("overscript", "сверху"),
                Kind.ENDSCRIPTS to Words("endscripts", "конец индексов"),
                Kind.END_MATRIX to Words("end matrix", "конец матрицы"),
                Kind.START_LAYOUT to Words("start layout", "таблица"),
                Kind.END_LAYOUT to Words("end layout", "конец таблицы"),
            )

        /** The words for a style by the word that names it in Unicode. */
        val styles =
            mapOf(
                "BOLD" to Words("bold", "жирная"),
                "ITALIC" to Words("italic", "курсивная"),
                "SCRIPT" to Words("script", "рукописная"),
                "FRAKTUR" to Words("fraktur", "фрактурная"),
                "BLACK-LETTER" to Words("fraktur", "фрактурная"),
                "DOUBLE-STRUCK" to Words("double struck", "двойная"),
                "SANS-SERIF" to Words("sans serif", ""),
                "MONOSPACE" to Words("monospace", ""),
            )

        val LETTERLIKE_SYMBOLS = 0x2100..0x214F

        /** The space between the words of an operator such as `lim sup`. */
        const val THIN_SPACE = '\u2009'

        /** Returns the plain characters that a character of a mathematical alphabet stands for. */
        fun plain(character: String): String =
            Normalizer.normalize(character, Normalizer.Form.NFKD)

        /**
         * Returns whether a name is a combining mark, which has no words of its own and stays on the
         * word before it.
         */
        fun isMark(name: String): Boolean =
            when (Character.getType(name.codePointAt(0)).toByte()) {
                Character.NON_SPACING_MARK,
                Character.COMBINING_SPACING_MARK,
                Character.ENCLOSING_MARK,
                -> true
                else -> false
            }

        /** Returns a number as English counts, such as "2nd". */
        fun ordinal(number: Int): String {
            val ending =
                when {
                    number % 100 in 11..13 -> "th"
                    number % 10 == 1 -> "st"
                    number % 10 == 2 -> "nd"
                    number % 10 == 3 -> "rd"
                    else -> "th"
                }
            return "$number$ending"
        }
    }
}
