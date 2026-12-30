package com.rork.markdown.accessibility

import com.rork.markdown.Fixtures
import kotlin.test.Test
import kotlin.test.assertEquals

/** The names of characters and operators, which the fixtures give all platforms. */
internal class FormulaWordsTest {
    @Test
    fun theFixturesHoldEveryNameAndEveryLanguageReadsThem() {
        for (file in listOf("characters.tsv", "styled-characters.tsv")) {
            for ((character, english, russian) in rows(file)) {
                assertEquals(english, FormulaWords(FormulaLanguage.ENGLISH).nameOf(character))
                assertEquals(russian, FormulaWords(FormulaLanguage.RUSSIAN).nameOf(character))
            }
        }
        for ((name, english, russian) in rows("operators.tsv")) {
            val token = FormulaToken(FormulaToken.Kind.NAME, 0, 0, name)
            assertEquals(english, FormulaWords(FormulaLanguage.ENGLISH).of(listOf(token)))
            assertEquals(russian, FormulaWords(FormulaLanguage.RUSSIAN).of(listOf(token)))
        }
        assertEquals(rows("characters.tsv").map { it[0] }, characterNames.keys.toList())
        assertEquals(rows("operators.tsv").map { it[0] }, operatorNames.keys.toList())
    }

    @Test
    fun rowsReadWithEnglishOrdinalsAndRussianNumbers() {
        val rows = listOf(1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 111)
        val tokens = rows.map { FormulaToken(FormulaToken.Kind.ROW, it, 0, "") }
        assertEquals(
            "1st row 2nd row 3rd row 4th row 11th row 12th row 13th row 21st row 22nd row " +
                "23rd row 111th row",
            FormulaWords(FormulaLanguage.ENGLISH).of(tokens),
        )
        assertEquals("строка 1 строка 2", FormulaWords(FormulaLanguage.RUSSIAN).of(tokens.take(2)))
    }

    /** Returns the lines of a fixture below its first one, by their columns. */
    private fun rows(file: String): List<List<String>> {
        val fixture = Fixtures.files("formula-words").first { it.name == file }
        return fixture.readLines().drop(1).map { it.split('\t') }
    }
}
