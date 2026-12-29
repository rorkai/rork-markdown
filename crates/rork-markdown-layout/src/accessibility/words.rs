//! Tells the language that the formulas in a text read in by the words around them.

use super::parts::characters;

/// A language in which the words of a formula can be spoken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormulaLanguage {
    /// English, also for a text in any language without words of its own here.
    English,
    /// Russian.
    Russian,
}

/// How many words of a text are in Russian.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct WordCounts {
    russian: u32,
    other: u32,
    /// Whether the text has a letter or a spelling that another language in Cyrillic has and Russian
    /// does not.
    is_other_cyrillic: bool,
}

impl WordCounts {
    /// Counts the words of a text by their first letters.
    ///
    /// Bulgarian has no letter that Russian lacks, but it writes ъ as a vowel. In Russian, only е, ё,
    /// ю and я follow that letter.
    pub(super) fn of(text: &[u16]) -> Self {
        let mut counts = Self::default();
        let mut follows_letter = false;
        let mut follows_hard_sign = false;
        for character in characters(text) {
            let ends_hard_sign = matches!(character, 'е' | 'ё' | 'ю' | 'я' | 'Е' | 'Ё' | 'Ю' | 'Я');
            counts.is_other_cyrillic |= follows_hard_sign && !ends_hard_sign;
            follows_hard_sign = matches!(character, 'ъ' | 'Ъ');
            let is_russian = matches!(character, 'А'..='я' | 'Ё' | 'ё');
            let is_letter = is_russian || character.is_alphabetic();
            counts.is_other_cyrillic |=
                is_letter && !is_russian && matches!(character, '\u{400}'..='\u{52F}');
            if is_letter && !follows_letter {
                counts.russian += u32::from(is_russian);
                counts.other += u32::from(!is_russian);
            }
            follows_letter = is_letter;
        }
        counts.is_other_cyrillic |= follows_hard_sign;
        counts
    }

    pub(super) fn add(&mut self, other: Self) {
        self.russian = self.russian.saturating_add(other.russian);
        self.other = self.other.saturating_add(other.other);
        self.is_other_cyrillic |= other.is_other_cyrillic;
    }

    pub(super) const fn is_empty(self) -> bool {
        self.russian == 0 && self.other == 0
    }

    /// Returns the language of the text.
    ///
    /// A Russian text about a program can have more English words than Russian ones, so more than a
    /// third is enough.
    pub(super) const fn language(self) -> FormulaLanguage {
        if self.russian.saturating_mul(2) > self.other && !self.is_other_cyrillic {
            FormulaLanguage::Russian
        } else {
            FormulaLanguage::English
        }
    }
}
