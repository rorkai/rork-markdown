//! The alphabets of math and the characters that Unicode gives each letter in them.

use crate::Symbol;

/// An alphabet of math, named as MathML names the values of `mathvariant`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Variant {
    /// Upright letters, as `\mathrm` and `\text` set.
    #[default]
    Normal,
    /// Bold upright letters, as `\mathbf` sets.
    Bold,
    /// Italic letters, as `\mathit` sets.
    Italic,
    /// Bold italic letters, as `\boldsymbol` sets for letters that are italic by default.
    BoldItalic,
    /// Double-struck letters, as `\mathbb` sets.
    DoubleStruck,
    /// Bold Fraktur letters, as `\boldsymbol{\mathfrak{…}}` sets.
    BoldFraktur,
    /// Script letters, as `\mathcal` and `\mathscr` set.
    Script,
    /// Bold script letters, as `\boldsymbol{\mathcal{…}}` sets.
    BoldScript,
    /// Fraktur letters, as `\mathfrak` sets.
    Fraktur,
    /// Sans-serif letters, as `\mathsf` sets.
    SansSerif,
    /// Bold sans-serif letters, as `\boldsymbol{\mathsf{…}}` sets.
    BoldSansSerif,
    /// Italic sans-serif letters.
    SansSerifItalic,
    /// Bold italic sans-serif letters.
    SansSerifBoldItalic,
    /// Monospace letters, as `\mathtt` sets.
    Monospace,
}

impl Variant {
    /// Returns the bold form of this alphabet, as `\boldsymbol` applies it, or the alphabet itself
    /// when Unicode has no bold form of it.
    #[must_use]
    pub fn bold(self) -> Self {
        match self {
            Self::Normal | Self::Bold => Self::Bold,
            Self::Italic | Self::BoldItalic => Self::BoldItalic,
            Self::Fraktur | Self::BoldFraktur => Self::BoldFraktur,
            Self::Script | Self::BoldScript => Self::BoldScript,
            Self::SansSerif | Self::BoldSansSerif => Self::BoldSansSerif,
            Self::SansSerifItalic | Self::SansSerifBoldItalic => Self::SansSerifBoldItalic,
            Self::DoubleStruck | Self::Monospace => self,
        }
    }
}

/// The Greek characters of each Greek alphabet in Mathematical Alphanumeric Symbols, in the order
/// that Unicode gives them there.
const GREEK: [char; 58] = [
    'Α', 'Β', 'Γ', 'Δ', 'Ε', 'Ζ', 'Η', 'Θ', 'Ι', 'Κ', 'Λ', 'Μ', 'Ν', 'Ξ', 'Ο', 'Π', 'Ρ', 'ϴ', 'Σ',
    'Τ', 'Υ', 'Φ', 'Χ', 'Ψ', 'Ω', '∇', 'α', 'β', 'γ', 'δ', 'ε', 'ζ', 'η', 'θ', 'ι', 'κ', 'λ', 'μ',
    'ν', 'ξ', 'ο', 'π', 'ρ', 'ς', 'σ', 'τ', 'υ', 'φ', 'χ', 'ψ', 'ω', '∂', 'ϵ', 'ϑ', 'ϰ', 'ϕ', 'ϱ',
    'ϖ',
];

/// The letters that Unicode encodes in Letterlike Symbols rather than in Mathematical
/// Alphanumeric Symbols, which leaves a hole at their place there.
const HOLES: [(Variant, char, char); 24] = [
    (Variant::Italic, 'h', '\u{210E}'),
    (Variant::Script, 'B', '\u{212C}'),
    (Variant::Script, 'E', '\u{2130}'),
    (Variant::Script, 'F', '\u{2131}'),
    (Variant::Script, 'H', '\u{210B}'),
    (Variant::Script, 'I', '\u{2110}'),
    (Variant::Script, 'L', '\u{2112}'),
    (Variant::Script, 'M', '\u{2133}'),
    (Variant::Script, 'R', '\u{211B}'),
    (Variant::Script, 'e', '\u{212F}'),
    (Variant::Script, 'g', '\u{210A}'),
    (Variant::Script, 'o', '\u{2134}'),
    (Variant::Fraktur, 'C', '\u{212D}'),
    (Variant::Fraktur, 'H', '\u{210C}'),
    (Variant::Fraktur, 'I', '\u{2111}'),
    (Variant::Fraktur, 'R', '\u{211C}'),
    (Variant::Fraktur, 'Z', '\u{2128}'),
    (Variant::DoubleStruck, 'C', '\u{2102}'),
    (Variant::DoubleStruck, 'H', '\u{210D}'),
    (Variant::DoubleStruck, 'N', '\u{2115}'),
    (Variant::DoubleStruck, 'P', '\u{2119}'),
    (Variant::DoubleStruck, 'Q', '\u{211A}'),
    (Variant::DoubleStruck, 'R', '\u{211D}'),
    (Variant::DoubleStruck, 'Z', '\u{2124}'),
];

impl Symbol {
    /// Returns the character that shows this symbol in its alphabet.
    ///
    /// A letter or digit maps to its character in Mathematical Alphanumeric Symbols, or in
    /// Letterlike Symbols where Unicode put it there, such as U+210E for an italic h and U+211D for
    /// a double-struck R. TeX's default sets Latin letters, lowercase Greek letters, their
    /// variants, `\partial` and the dotless i and j in italic. A character with no form in the
    /// alphabet, such as an operator or a digit in Fraktur, stays as it is.
    #[must_use]
    pub fn styled_character(self) -> char {
        let variant = match self.variant {
            Some(variant) => variant,
            None if self.character.is_ascii_alphabetic()
                || matches!(self.character, 'ı' | 'ȷ')
                || GREEK[26..].contains(&self.character) =>
            {
                Variant::Italic
            }
            None => return self.character,
        };
        styled(self.character, variant)
    }

    /// Returns the character that names this symbol to assistive technology, which is the styled
    /// character of an alphabet that a command chose and the character itself under TeX's
    /// default, whose italic is only how the letter looks.
    pub(crate) fn accessible_character(self) -> char {
        if self.variant.is_some() {
            self.styled_character()
        } else {
            self.character
        }
    }
}

/// Returns the character that shows `character` in the alphabet `variant`.
fn styled(character: char, variant: Variant) -> char {
    if let Some(&(_, _, hole)) = HOLES
        .iter()
        .find(|&&(alphabet, letter, _)| alphabet == variant && letter == character)
    {
        return hole;
    }
    let latin = match variant {
        Variant::Normal => None,
        Variant::Bold => Some(0x1D400),
        Variant::Italic => Some(0x1D434),
        Variant::BoldItalic => Some(0x1D468),
        Variant::Script => Some(0x1D49C),
        Variant::BoldScript => Some(0x1D4D0),
        Variant::Fraktur => Some(0x1D504),
        Variant::DoubleStruck => Some(0x1D538),
        Variant::BoldFraktur => Some(0x1D56C),
        Variant::SansSerif => Some(0x1D5A0),
        Variant::BoldSansSerif => Some(0x1D5D4),
        Variant::SansSerifItalic => Some(0x1D608),
        Variant::SansSerifBoldItalic => Some(0x1D63C),
        Variant::Monospace => Some(0x1D670),
    };
    let greek = match variant {
        Variant::Bold => Some(0x1D6A8),
        Variant::Italic => Some(0x1D6E2),
        Variant::BoldItalic => Some(0x1D71C),
        Variant::BoldSansSerif => Some(0x1D756),
        Variant::SansSerifBoldItalic => Some(0x1D790),
        _ => None,
    };
    let digits = match variant {
        Variant::Bold | Variant::BoldItalic => Some(0x1D7CE),
        Variant::DoubleStruck => Some(0x1D7D8),
        Variant::SansSerif | Variant::SansSerifItalic => Some(0x1D7E2),
        Variant::BoldSansSerif | Variant::SansSerifBoldItalic => Some(0x1D7EC),
        Variant::Monospace => Some(0x1D7F6),
        _ => None,
    };
    let code = u32::from(character);
    let mapped = match character {
        'A'..='Z' => latin.map(|base| base + code - u32::from('A')),
        'a'..='z' => latin.map(|base| base + 26 + code - u32::from('a')),
        '0'..='9' => digits.map(|base| base + code - u32::from('0')),
        'ı' if variant == Variant::Italic => Some(0x1D6A4),
        'ȷ' if variant == Variant::Italic => Some(0x1D6A5),
        _ => greek.and_then(|base| {
            GREEK
                .iter()
                .position(|&letter| letter == character)
                .and_then(|index| u32::try_from(index).ok())
                .map(|index| base + index)
        }),
    };
    mapped.and_then(char::from_u32).unwrap_or(character)
}
