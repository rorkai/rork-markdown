//! What a font state keeps between two layouts.

use super::FontState;
use super::formulas::{BoxCache, BoxKey, FormulaContent};
use super::lock;
use crate::font::{self, Font, TableData};
use crate::language::Languages;
use crate::math::TextFonts;
use crate::shape::{FontInstance, FontMatrix};
use crate::typesetter::Typesetter;

/// Returns a font of one table, which maps the characters from the space to `z` to glyphs without
/// a width.
fn font_without_widths() -> Result<Font, font::Error> {
    let subtable = [0, 1, 0, 3, 0, 10, 0, 0, 0, 12];
    let format = [0, 12, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0];
    let group = [0, 0, 0, 1, 0, 0, 0, 0x20, 0, 0, 0, 0x7A, 0, 0, 0, 1];
    let table = [&[0, 0][..], &subtable, &format, &group].concat();
    let table = TableData::from_owner(table);
    Font::from_tables(move |tag| (&tag == b"cmap").then(|| table.clone()))
}

#[test]
fn the_pool_keeps_four_typesetters_from_paragraphs_of_at_most_1_kib() -> Result<(), font::Error> {
    let state = FontState::new();
    state.add_font(FontInstance {
        font: font_without_widths()?,
        point_size: 16.0,
        tracking: 0,
        features: Vec::new(),
        matrix: FontMatrix::default(),
        enlarges_small_emoji: false,
        metrics: None,
        languages: Languages::NONE,
    });
    let pooled = || lock(&state.typesetters).len();
    let long = "abcd ".repeat(205);
    for (text, expected) in [(&long[..], 0), (&long[..1024], 1)] {
        assert!(state.measure(text, 0).is_some());
        assert_eq!(pooled(), expected);
    }
    for _ in 0..5 {
        state.give_back(Typesetter::new(), 0);
    }
    assert_eq!(pooled(), 4);
    Ok(())
}

/// Returns the key of an inline formula whose content is `content` in fonts 0.
fn key(content: &str) -> BoxKey {
    BoxKey {
        content: content.to_owned(),
        is_display: false,
        math_font: 0,
        text_fonts: TextFonts::default(),
        fallback: 0,
        language: None,
        point_length: 1.0_f64.to_bits(),
    }
}

#[test]
fn the_box_cache_drops_the_box_used_least_recently_once_it_is_full() {
    let mut measured = BoxCache::new(usize::MAX);
    measured.insert(key("a"), FormulaContent::Source);
    let (_, one) = measured.usage();
    let mut cache = BoxCache::new(3 * one);
    for content in ["a", "b", "c"] {
        cache.insert(key(content), FormulaContent::Source);
    }
    assert_eq!(cache.usage(), (3, 3 * one));
    assert!(cache.get(&key("a")).is_some());
    cache.insert(key("d"), FormulaContent::Source);
    let kept: Vec<_> = ["a", "b", "c", "d"]
        .into_iter()
        .filter(|content| cache.get(&key(content)).is_some())
        .collect();
    assert_eq!(kept, ["a", "c", "d"]);
    cache.insert(key("c"), FormulaContent::Source);
    assert_eq!(cache.usage(), (3, 3 * one));
    let larger = "x".repeat(3 * one);
    cache.insert(key(&larger), FormulaContent::Source);
    assert_eq!(cache.usage(), (3, 3 * one));
    assert!(cache.get(&key(&larger)).is_none());
}
