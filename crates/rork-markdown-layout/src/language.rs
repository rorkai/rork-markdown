//! The languages that text is shaped in.
//!
//! A font can hold forms of a letter that only some languages use. Bulgarian writes в and д in
//! other shapes than Russian, and Turkish keeps the dot of an i after an f. Shaping takes such a
//! form only when it knows the language.
//!
//! A paragraph's own language comes first, and the languages that the reader set on the device
//! follow. Text takes the first of them that is written in its script. So Marathi inside an
//! English text takes its own forms when the reader has set English and then Marathi. Text whose
//! script none of them is written in takes the first language. Android and Core Text choose among
//! the languages of the reader in the same way (Android 15 emulator and iOS 27.2 simulator,
//! 2026-12-27).

use std::sync::Arc;

use icu_locale_core::Locale;
use icu_locale_core::subtags::Script;
use icu_locale_fallback::{LocaleFallbackConfig, LocaleFallbackPriority, LocaleFallbacker};

/// The script of a language that ICU4X knows no script for, as most languages without data of
/// their own are written in it.
const LATIN: [u8; 4] = *b"Latn";

/// The languages of the reader, in the order of preference.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Languages(Vec<Language>);

impl Languages {
    /// No languages, so that text takes only the language of its paragraph.
    pub const NONE: Self = Self(Vec::new());

    /// Reads BCP 47 tags with commas between them, such as `"en-US,mr-IN"`.
    ///
    /// # Examples
    ///
    /// ```
    /// use rork_markdown_layout::language::Languages;
    ///
    /// assert_eq!(Languages::from_tags(""), Languages::NONE);
    /// assert_ne!(Languages::from_tags("en-US,mr-IN"), Languages::from_tags("mr-IN,en-US"));
    /// ```
    #[must_use]
    pub fn from_tags(tags: &str) -> Self {
        Self(tags.split(',').filter_map(Language::from_tag).collect())
    }

    /// Returns the tag of the language that text in `script` takes in a paragraph in the language
    /// `paragraph`, or `None` when no language is known.
    pub(crate) fn for_script(
        &self,
        paragraph: Option<&Language>,
        script: [u8; 4],
    ) -> Option<Arc<str>> {
        let mut languages = paragraph.into_iter().chain(&self.0);
        let first = languages.clone().next()?;
        let language = languages
            .find(|language| language.is_written_in(script))
            .unwrap_or(first);
        Some(Arc::clone(&language.tag))
    }
}

/// A language with the script that it is written in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Language {
    tag: Arc<str>,
    script: Option<[u8; 4]>,
}

impl Language {
    /// Reads a BCP 47 tag, or returns `None` when it is empty.
    pub(crate) fn from_tag(tag: &str) -> Option<Self> {
        (!tag.is_empty()).then(|| Self {
            tag: tag.into(),
            script: script(tag),
        })
    }

    /// Returns whether text in the script with the ISO 15924 code `script` can be in the language.
    fn is_written_in(&self, script: [u8; 4]) -> bool {
        self.script.is_some_and(|own| match &own {
            b"Jpan" => [*b"Hani", *b"Hira", *b"Kana"].contains(&script),
            b"Kore" => [*b"Hani", *b"Hang"].contains(&script),
            b"Hans" | b"Hant" => script == *b"Hani",
            b"Aran" => script == *b"Arab",
            _ => own == script,
        })
    }
}

/// Returns the ISO 15924 code of the script that a BCP 47 tag names, or else of the usual script of
/// its language in its region, or `None` when it names no language.
fn script(tag: &str) -> Option<[u8; 4]> {
    let locale = tag.parse::<Locale>().ok()?.id;
    if locale.script.is_none() && locale.language.is_unknown() {
        return None;
    }
    let mut config = LocaleFallbackConfig::default();
    config.priority = LocaleFallbackPriority::Script;
    let fallbacker = LocaleFallbacker::new().for_config(config);
    let mut steps = fallbacker.fallback_for((&locale).into());
    let mut script = locale.script;
    while script.is_none() && !steps.get().is_unknown() {
        script = steps.get().script;
        steps.step();
    }
    Some(script.map_or(LATIN, Script::into_raw))
}

#[cfg(test)]
mod tests {
    use super::{Language, Languages};

    /// Each expectation is the language whose forms Android and Core Text drew, on the Android 15
    /// emulator and the iOS 27.2 simulator (2026-12-27).
    #[test]
    fn text_takes_the_first_language_that_is_written_in_its_script() {
        for (tags, script, expected) in [
            ("en-US,mr-IN", b"Deva", "mr-IN"),
            ("hi,mr", b"Deva", "hi"),
            ("en,ru,bg", b"Cyrl", "ru"),
            ("uz,bg", b"Cyrl", "bg"),
            ("uz-Cyrl,bg", b"Cyrl", "uz-Cyrl"),
            ("sr-Latn-RS,bg", b"Cyrl", "bg"),
            ("pa,ur", b"Arab", "ur"),
            ("en,ur-Aran", b"Arab", "ur-Aran"),
            ("de,tr", b"Latn", "de"),
            ("nb-NO,tr", b"Latn", "nb-NO"),
            ("en,ko,zh-Hant-HK", b"Hani", "ko"),
            ("en,zh-Hant-HK", b"Hani", "zh-Hant-HK"),
            ("mr-Latn,en", b"Deva", "mr-Latn"),
            ("tr,en", b"Zyyy", "tr"),
        ] {
            let languages = Languages::from_tags(tags);
            let language = languages.for_script(None, *script);
            assert_eq!(language.as_deref(), Some(expected), "{tags}");
        }
        assert_eq!(Languages::NONE.for_script(None, *b"Latn"), None);
    }

    #[test]
    fn the_language_of_a_paragraph_comes_before_those_of_the_reader() {
        let reader = Languages::from_tags("en,bg");
        let paragraph = Language::from_tag("sr");
        for (script, expected) in [(b"Cyrl", "sr"), (b"Latn", "en"), (b"Grek", "sr")] {
            let language = reader.for_script(paragraph.as_ref(), *script);
            assert_eq!(language.as_deref(), Some(expected));
        }
    }
}
