//! The commands that stand for single characters, and the class of a character typed directly.
//!
//! The commands come from `symbols.txt` at the root of the crate, which records for each command
//! its character and the class that plain TeX, LaTeX, amssymb or amsmath gives it. `make
//! math-tables` turns that file and the pinned `MathClass-15.txt` of Unicode into the tables that
//! this module searches.

mod tables;

use crate::{Class, Limits};

/// What a command that stands for a single character makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Command {
    /// The character.
    pub(crate) character: char,
    /// The class of the atom.
    pub(crate) class: Class,
    /// Where the scripts of the atom go.
    pub(crate) limits: Limits,
}

/// Returns what the command with the given name makes, or `None` when the name stands for no
/// single character. The name comes without its backslash.
pub(crate) fn command(name: &str) -> Option<Command> {
    tables::COMMANDS
        .binary_search_by(|&(candidate, ..)| candidate.cmp(name))
        .ok()
        .and_then(|index| tables::COMMANDS.get(index))
        .map(|&(_, character, class, limits)| Command {
            character,
            class,
            limits,
        })
}

/// Returns the character and class that a character typed directly in a formula makes, or `None`
/// for a character that has a meaning of its own in TeX, such as `^` or `{`.
///
/// An ASCII character takes the math code that plain TeX gives it, so `-` becomes U+2212 and `*`
/// becomes U+2217. Another character takes the class of the command that `symbols.txt` marks as
/// its canonical name, and the class of its Unicode math class only when no command names it.
pub(crate) fn typed(character: char) -> Option<(char, Class)> {
    let class = match character {
        '\\' | '{' | '}' | '^' | '_' | '&' | '#' | '$' | '%' | '~' | '\'' => return None,
        '-' => return Some(('\u{2212}', Class::Bin)),
        '*' => return Some(('\u{2217}', Class::Bin)),
        '+' => Class::Bin,
        ':' | '<' | '=' | '>' => Class::Rel,
        '(' | '[' => Class::Open,
        ')' | ']' | '!' | '?' => Class::Close,
        ',' | ';' => Class::Punct,
        _ if character.is_ascii() => Class::Ord,
        _ => {
            return Some((
                character,
                canonical_class(character).unwrap_or_else(|| math_class(character)),
            ));
        }
    };
    Some((character, class))
}

/// Returns the class of the command that names `character` canonically, if any command names it.
fn canonical_class(character: char) -> Option<Class> {
    tables::CHARACTERS
        .binary_search_by(|&(candidate, _)| candidate.cmp(&character))
        .ok()
        .and_then(|index| tables::CHARACTERS.get(index))
        .map(|&(_, class)| class)
}

/// Returns the class that the Unicode math class of `character` maps to.
fn math_class(character: char) -> Class {
    tables::MATH_CLASSES
        .binary_search_by(|&(start, end, _)| {
            if end < character {
                std::cmp::Ordering::Less
            } else if start > character {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .ok()
        .and_then(|index| tables::MATH_CLASSES.get(index))
        .map_or(Class::Ord, |&(_, _, class)| class)
}
