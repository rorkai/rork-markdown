//! Finds how far back a change in the text can change the glyphs that the lookups of a font's
//! `GSUB` and `GPOS` tables give, as [`Font::backward_reach`](super::Font::backward_reach)
//! describes.

use read_fonts::tables::gpos::{Gpos, PositionLookup, PositionSubtables};
use read_fonts::tables::gsub::{Gsub, LigatureSubst, SubstitutionLookup, SubstitutionSubtables};
use read_fonts::tables::layout::{
    ChainedSequenceContext, FeatureList, LayoutOffsetArray, LookupFlag, SequenceContext,
    SequenceLookupRecord,
};
use read_fonts::types::{MajorMinor, Tag};
use read_fonts::{FontRead, ReadError};

/// The glyphs that a lookup reads before the glyph that it applies at, and from that glyph on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Reach {
    before: u16,
    from: u16,
}

impl Reach {
    const ONE: Self = Self { before: 0, from: 1 };
    const PAIR: Self = Self { before: 0, from: 2 };
    const BACK: Self = Self { before: 1, from: 1 };

    fn widest(self, other: Self) -> Self {
        Self {
            before: self.before.max(other.before),
            from: self.from.max(other.from),
        }
    }

    fn total(self) -> Option<u16> {
        self.before.checked_add(self.from)
    }
}

/// Returns how many glyphs before a changed glyph the lookups of `gsub` and `gpos` can change,
/// which is the sum over their lookups of the glyphs that each reads after the glyph where it
/// applies, counted once for each feature tag that holds the lookup. Returns `None` when a lookup
/// can carry a change back by any number of glyphs, when a table has feature variations or a
/// version after 1.1, and when a table cannot be read.
pub(super) fn backward_reach(
    gsub: Option<Result<Gsub<'_>, ReadError>>,
    gpos: Option<Result<Gpos<'_>, ReadError>>,
) -> Option<u16> {
    let mut sum: u16 = 0;
    if let Some(gsub) = gsub {
        let gsub = gsub.ok()?;
        if gsub.version() > MajorMinor::VERSION_1_1 || gsub.feature_variations().is_some() {
            return None;
        }
        let lookups = gsub.lookup_list().ok()?.lookups();
        let applied = applications(&gsub.feature_list().ok()?, lookups.len())?;
        sum = sum.checked_add(Lookups::new(lookups).backward_reach(&applied)?)?;
    }
    if let Some(gpos) = gpos {
        let gpos = gpos.ok()?;
        if gpos.version() > MajorMinor::VERSION_1_1 || gpos.feature_variations().is_some() {
            return None;
        }
        let lookups = gpos.lookup_list().ok()?.lookups();
        let applied = applications(&gpos.feature_list().ok()?, lookups.len())?;
        sum = sum.checked_add(Lookups::new(lookups).backward_reach(&applied)?)?;
    }
    Some(sum)
}

/// Returns for each of `count` lookups how many features with different tags hold it, which bounds
/// how often shaping applies it, because HarfRust applies the lookups of each stage of its plan
/// once and gives every feature one stage. Returns `None` when a feature cannot be read or names a
/// lookup past `count`.
fn applications(features: &FeatureList<'_>, count: usize) -> Option<Vec<u16>> {
    let mut held: Vec<(u16, Tag)> = Vec::new();
    for record in features.feature_records() {
        let feature = record.feature(features.offset_data()).ok()?;
        let tag = record.feature_tag();
        held.extend(
            feature
                .lookup_list_indices()
                .iter()
                .map(|index| (index.get(), tag)),
        );
    }
    held.sort_unstable();
    held.dedup();
    let mut applied = vec![0; count];
    for (index, _) in held {
        *applied.get_mut(usize::from(index))? += 1;
    }
    Some(applied)
}

/// A lookup of a `GSUB` or `GPOS` table.
trait Lookup {
    fn flag(&self) -> LookupFlag;

    /// Returns the reach of the lookup's subtables, given the reach of the lookups that their
    /// rules apply, or `None` when it has no bound.
    fn reach(&self, nested: &mut dyn FnMut(u16) -> Option<Reach>) -> Option<Reach>;
}

/// What reading a lookup has found so far.
#[derive(Clone, Copy, Debug)]
enum Found {
    Unread,
    Reading,
    Read(Option<Reach>),
}

/// The lookups of a table, with the reach of each one that has been read.
struct Lookups<'a, T: FontRead<'a, Args = ()>> {
    lookups: LayoutOffsetArray<'a, T>,
    found: Vec<Found>,
}

impl<'a, T: FontRead<'a, Args = ()> + Lookup + 'a> Lookups<'a, T> {
    fn new(lookups: LayoutOffsetArray<'a, T>) -> Self {
        let found = vec![Found::Unread; lookups.len()];
        Self { lookups, found }
    }

    /// Returns the sum over the lookups of the glyphs that each reads after the glyph where it
    /// applies, counted as often as `applied` gives for it, or `None` when a lookup has no bound.
    fn backward_reach(&mut self, applied: &[u16]) -> Option<u16> {
        (0..self.found.len()).try_fold(0_u16, |sum, slot| {
            let reach = self.reach(u16::try_from(slot).ok()?)?;
            let back = reach
                .from
                .saturating_sub(1)
                .checked_mul(*applied.get(slot)?)?;
            sum.checked_add(back)
        })
    }

    /// Returns the reach of the lookup at `index`, or `None` when it has no bound, as for a
    /// lookup that applies itself through its rules.
    fn reach(&mut self, index: u16) -> Option<Reach> {
        let slot = usize::from(index);
        match *self.found.get(slot)? {
            Found::Read(reach) => return reach,
            Found::Reading => return None,
            Found::Unread => {}
        }
        self.found[slot] = Found::Reading;
        let reach = self.lookups.get(slot).ok().and_then(|lookup| {
            let reach = lookup.reach(&mut |nested| self.reach(nested))?;
            let skips =
                LookupFlag::IGNORE_BASE_GLYPHS.to_bits() | LookupFlag::IGNORE_LIGATURES.to_bits();
            (reach.total()? <= 1 || lookup.flag().to_bits() & skips == 0).then_some(reach)
        });
        self.found[slot] = Found::Read(reach);
        reach
    }
}

impl Lookup for SubstitutionLookup<'_> {
    fn flag(&self) -> LookupFlag {
        self.lookup_flag()
    }

    fn reach(&self, nested: &mut dyn FnMut(u16) -> Option<Reach>) -> Option<Reach> {
        match self.subtables().ok()? {
            SubstitutionSubtables::Single(_)
            | SubstitutionSubtables::Multiple(_)
            | SubstitutionSubtables::Alternate(_)
            | SubstitutionSubtables::EmptyExtension => Some(Reach::ONE),
            SubstitutionSubtables::Ligature(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    let LigatureSubst::Format1(subtable) = subtable.ok()? else {
                        return None;
                    };
                    subtable
                        .ligature_sets()
                        .iter()
                        .try_fold(reach, |reach, set| {
                            set.ok()?
                                .ligatures()
                                .iter()
                                .try_fold(reach, |reach, ligature| {
                                    let from = ligature.ok()?.component_count();
                                    Some(reach.widest(Reach { before: 0, from }))
                                })
                        })
                })
            }
            SubstitutionSubtables::Contextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(context_reach(&subtable.ok()?, nested)?))
                })
            }
            SubstitutionSubtables::ChainContextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(chained_context_reach(&subtable.ok()?, nested)?))
                })
            }
            SubstitutionSubtables::Reverse(_) => None,
        }
    }
}

impl Lookup for PositionLookup<'_> {
    fn flag(&self) -> LookupFlag {
        self.lookup_flag()
    }

    fn reach(&self, nested: &mut dyn FnMut(u16) -> Option<Reach>) -> Option<Reach> {
        match self.subtables().ok()? {
            PositionSubtables::Single(_) | PositionSubtables::EmptyExtension => Some(Reach::ONE),
            PositionSubtables::Pair(_) => Some(Reach::PAIR),
            PositionSubtables::Cursive(_) => None,
            PositionSubtables::MarkToBase(_)
            | PositionSubtables::MarkToLig(_)
            | PositionSubtables::MarkToMark(_) => Some(Reach::BACK),
            PositionSubtables::Contextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(context_reach(&subtable.ok()?, nested)?))
                })
            }
            PositionSubtables::ChainContextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(chained_context_reach(&subtable.ok()?, nested)?))
                })
            }
        }
    }
}

/// Returns the reach of the rules of a contextual subtable, or `None` for a format that this
/// does not read.
fn context_reach(
    subtable: &SequenceContext<'_>,
    nested: &mut dyn FnMut(u16) -> Option<Reach>,
) -> Option<Reach> {
    let mut reach = Reach::ONE;
    let mut add = |count: u16, records: &[SequenceLookupRecord]| {
        reach = reach.widest(rule_reach((0, count, 0), records, nested)?);
        Some(())
    };
    match subtable {
        SequenceContext::Format1(subtable) => {
            for set in subtable.seq_rule_sets().iter().flatten() {
                for rule in set.ok()?.seq_rules().iter() {
                    let rule = rule.ok()?;
                    add(rule.glyph_count(), rule.seq_lookup_records())?;
                }
            }
        }
        SequenceContext::Format2(subtable) => {
            for set in subtable.class_seq_rule_sets().iter().flatten() {
                for rule in set.ok()?.class_seq_rules().iter() {
                    let rule = rule.ok()?;
                    add(rule.glyph_count(), rule.seq_lookup_records())?;
                }
            }
        }
        SequenceContext::Format3(subtable) => {
            add(subtable.glyph_count(), subtable.seq_lookup_records())?;
        }
        _ => return None,
    }
    Some(reach)
}

/// Returns the reach of the rules of a chained contextual subtable, or `None` for a format that
/// this does not read.
fn chained_context_reach(
    subtable: &ChainedSequenceContext<'_>,
    nested: &mut dyn FnMut(u16) -> Option<Reach>,
) -> Option<Reach> {
    let mut reach = Reach::ONE;
    let mut add = |counts: (u16, u16, u16), records: &[SequenceLookupRecord]| {
        reach = reach.widest(rule_reach(counts, records, nested)?);
        Some(())
    };
    match subtable {
        ChainedSequenceContext::Format1(subtable) => {
            for set in subtable.chained_seq_rule_sets().iter().flatten() {
                for rule in set.ok()?.chained_seq_rules().iter() {
                    let rule = rule.ok()?;
                    let counts = (
                        rule.backtrack_glyph_count(),
                        rule.input_glyph_count(),
                        rule.lookahead_glyph_count(),
                    );
                    add(counts, rule.seq_lookup_records())?;
                }
            }
        }
        ChainedSequenceContext::Format2(subtable) => {
            for set in subtable.chained_class_seq_rule_sets().iter().flatten() {
                for rule in set.ok()?.chained_class_seq_rules().iter() {
                    let rule = rule.ok()?;
                    let counts = (
                        rule.backtrack_glyph_count(),
                        rule.input_glyph_count(),
                        rule.lookahead_glyph_count(),
                    );
                    add(counts, rule.seq_lookup_records())?;
                }
            }
        }
        ChainedSequenceContext::Format3(subtable) => {
            let counts = (
                subtable.backtrack_glyph_count(),
                subtable.input_glyph_count(),
                subtable.lookahead_glyph_count(),
            );
            add(counts, subtable.seq_lookup_records())?;
        }
        _ => return None,
    }
    Some(reach)
}

/// Returns the reach of a rule that matches `before` glyphs, then `input` glyphs from the glyph
/// that it applies at, then `after` glyphs, and applies the lookups of `records` to its input.
/// A lookup that a record applies at a later input glyph reads from that glyph.
fn rule_reach(
    (before, input, after): (u16, u16, u16),
    records: &[SequenceLookupRecord],
    nested: &mut dyn FnMut(u16) -> Option<Reach>,
) -> Option<Reach> {
    let mut reach = Reach {
        before,
        from: input.checked_add(after)?,
    };
    for record in records {
        let applied = nested(record.lookup_list_index())?;
        let index = record.sequence_index();
        reach = reach.widest(Reach {
            before: applied.before.saturating_sub(index),
            from: index.checked_add(applied.from)?,
        });
    }
    Some(reach)
}
