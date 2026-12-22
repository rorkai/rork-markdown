//! Finds how far the lookups of a font's `GSUB` and `GPOS` tables read around a change in the
//! text, as [`Font::lookup_reach`](super::Font::lookup_reach) describes.

use std::cell::Cell;

use read_fonts::tables::gdef::ClassDef;
use read_fonts::tables::gpos::{Gpos, PositionLookup, PositionSubtables};
use read_fonts::tables::gsub::{
    AlternateSubst, Gsub, LigatureSubst, MultipleSubst, SingleSubst, SubstitutionLookup,
    SubstitutionSubtables,
};
use read_fonts::tables::layout::{
    ChainedSequenceContext, FeatureList, LayoutOffsetArray, LookupFlag, SequenceContext,
    SequenceLookupRecord,
};
use read_fonts::types::{GlyphId, MajorMinor, Tag};
use read_fonts::{FontRead, ReadError};

/// How far shaping reads around a change in the text in a font, as
/// [`Font::lookup_reach`](super::Font::lookup_reach) finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LookupReach {
    /// How many glyphs before a changed glyph can change with it.
    pub(crate) backward: u16,
    /// The most glyphs that a lookup reads before the glyph where it applies.
    pub(crate) backtrack: u16,
}

/// What a lookup reads and does, with the lookups that its rules apply in turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reach {
    /// The glyphs that it reads before the glyph that it applies at.
    before: u16,
    /// The glyphs that it reads from that glyph on.
    from: u16,
    /// How many lookups apply each other in the longest chain below it.
    nesting: usize,
    /// Whether it or a lookup below it is chained contextual.
    chained: bool,
    /// Whether it or a lookup below it can replace glyphs with another number of glyphs.
    resizes: bool,
}

impl Reach {
    const ONE: Self = Self {
        before: 0,
        from: 1,
        nesting: 0,
        chained: false,
        resizes: false,
    };
    const PAIR: Self = Self {
        from: 2,
        ..Self::ONE
    };
    const BACK: Self = Self {
        before: 1,
        ..Self::ONE
    };

    fn widest(self, other: Self) -> Self {
        Self {
            before: self.before.max(other.before),
            from: self.from.max(other.from),
            nesting: self.nesting.max(other.nesting),
            chained: self.chained || other.chained,
            resizes: self.resizes || other.resizes,
        }
    }

    fn total(self) -> Option<u16> {
        self.before.checked_add(self.from)
    }
}

/// Returns how far the lookups of `gsub` and `gpos` read around a change, as [`LookupReach`]
/// holds it. The backward reach is the sum over the lookups of the glyphs that each reads after
/// the glyph where it applies, counted once for each feature tag that holds the lookup. Returns
/// `None` when a lookup can carry a change back by any number of glyphs, when a substitution can
/// hide a glyph from a lookup that skips marks as [`changes_what_lookups_skip`] tells, when a
/// chained contextual lookup can change the number of glyphs as [`Lookups::reach`] tells, when the
/// `GSUB` table has a `rand` feature, when a table has feature variations or a version after 1.1,
/// when the tables hold more than [`MAX_RECORDS`], and when a table cannot be read. HarfRust picks
/// the alternates of `rand` from a sequence of random numbers that starts again with each shaped
/// range (harfrust 0.16.2, 2026-12-21).
pub(super) fn lookup_reach(
    gsub: Option<Result<Gsub<'_>, ReadError>>,
    gpos: Option<Result<Gpos<'_>, ReadError>>,
    classes: Option<&ClassDef<'_>>,
) -> Option<LookupReach> {
    let mut reach = LookupReach {
        backward: 0,
        backtrack: 0,
    };
    let budget = Budget(Cell::new(MAX_RECORDS));
    let mut add = |found: LookupReach| -> Option<()> {
        reach.backward = reach.backward.checked_add(found.backward)?;
        reach.backtrack = reach.backtrack.max(found.backtrack);
        Some(())
    };
    if let Some(gsub) = gsub {
        let gsub = gsub.ok()?;
        if gsub.version() > MajorMinor::VERSION_1_1 || gsub.feature_variations().is_some() {
            return None;
        }
        let features = gsub.feature_list().ok()?;
        let random = Tag::new(b"rand");
        if features
            .feature_records()
            .iter()
            .any(|record| record.feature_tag() == random)
        {
            return None;
        }
        let lookups = gsub.lookup_list().ok()?.lookups();
        if changes_what_lookups_skip(&lookups, classes, &budget)? {
            return None;
        }
        let applied = applications(&features, lookups.len(), &budget)?;
        add(Lookups::new(lookups, &budget).lookup_reach(&applied)?)?;
    }
    if let Some(gpos) = gpos {
        let gpos = gpos.ok()?;
        if gpos.version() > MajorMinor::VERSION_1_1 || gpos.feature_variations().is_some() {
            return None;
        }
        let lookups = gpos.lookup_list().ok()?.lookups();
        let applied = applications(&gpos.feature_list().ok()?, lookups.len(), &budget)?;
        add(Lookups::new(lookups, &budget).lookup_reach(&applied)?)?;
    }
    Some(reach)
}

/// How many records of a font's tables [`lookup_reach`] reads before it gives the font no bound.
/// Offsets in a font can share a table, so a small font can hold more records than bytes. Of the
/// fonts of the iOS 27.2 simulator's runtime, Hiragino Maru Gothic takes the most, 135,455 records
/// (2026-12-22).
const MAX_RECORDS: usize = 1 << 20;

/// How many more records [`lookup_reach`] reads.
struct Budget(Cell<usize>);

impl Budget {
    /// Takes `records` out of the budget, or returns `None` when it holds fewer.
    fn take(&self, records: usize) -> Option<()> {
        self.0.set(self.0.get().checked_sub(records)?);
        Some(())
    }

    /// Returns whether `test` holds for an item of `items`, each of which counts as a record, or
    /// `None` when an item before the first that it holds for cannot be read or `test` gives `None`
    /// for it.
    fn any<T>(
        &self,
        items: impl Iterator<Item = Result<T, ReadError>>,
        mut test: impl FnMut(T) -> Option<bool>,
    ) -> Option<bool> {
        for item in items {
            self.take(1)?;
            if test(item.ok()?)? {
                return Some(true);
            }
        }
        Some(false)
    }
}

/// Returns whether a substitution of `lookups` can delete a glyph that is not in the class of marks
/// that `classes`, the font's `GDEF` glyph classes, gives, can replace glyphs on one side of that
/// class with glyphs on the other, or can give a glyph that is not a mark replacements among which
/// one is, or `None` when a subtable has a format that this does not read. The core shapes from a
/// window only where neither the characters nor the shaped glyphs hold a glyph that a lookup can
/// pass over, and such a substitution can hide one from both. Without glyph classes, HarfRust takes
/// each glyph's class from its character, which no substitution changes, and only a deletion
/// counts. A contextual substitution changes glyphs only through the lookups that it applies, which
/// are among `lookups`.
fn changes_what_lookups_skip<'a>(
    lookups: &LayoutOffsetArray<'a, SubstitutionLookup<'a>>,
    classes: Option<&ClassDef<'_>>,
    budget: &Budget,
) -> Option<bool> {
    let mark = |glyph: GlyphId| classes.is_some_and(|classes| classes.get(glyph) == 3);
    for lookup in lookups.iter() {
        budget.take(1)?;
        let found = match lookup.ok()?.subtables().ok()? {
            SubstitutionSubtables::Single(subtables) => budget.any(subtables.iter(), |subtable| {
                single_changes(&subtable, mark, budget)
            }),
            SubstitutionSubtables::Multiple(subtables) => budget
                .any(subtables.iter(), |subtable| {
                    multiple_changes(&subtable, mark, budget)
                }),
            SubstitutionSubtables::Alternate(subtables) => budget
                .any(subtables.iter(), |subtable| {
                    alternate_changes(&subtable, mark, budget)
                }),
            SubstitutionSubtables::Ligature(subtables) => budget
                .any(subtables.iter(), |subtable| {
                    ligature_changes(&subtable, mark, budget)
                }),
            SubstitutionSubtables::Contextual(_)
            | SubstitutionSubtables::ChainContextual(_)
            | SubstitutionSubtables::EmptyExtension => Some(false),
            SubstitutionSubtables::Reverse(_) => None,
        };
        if found? {
            return Some(true);
        }
    }
    Some(false)
}

/// Returns whether `subtable` replaces a glyph with one that `mark` treats the other way, or
/// `None` when it has a format that this does not read.
fn single_changes(
    subtable: &SingleSubst<'_>,
    mark: impl Fn(GlyphId) -> bool,
    budget: &Budget,
) -> Option<bool> {
    match subtable {
        SingleSubst::Format1(subtable) => {
            let delta = i64::from(subtable.delta_glyph_id());
            budget.any(subtable.coverage().ok()?.iter().map(Ok), |glyph| {
                let moved = (i64::from(glyph.to_u32()) + delta) & 0xFFFF;
                Some(
                    u32::try_from(moved)
                        .is_ok_and(|moved| mark(GlyphId::new(moved)) != mark(glyph)),
                )
            })
        }
        SingleSubst::Format2(subtable) => budget.any(
            subtable
                .coverage()
                .ok()?
                .iter()
                .zip(subtable.substitute_glyph_ids())
                .map(Ok),
            |(glyph, replacement)| Some(mark(replacement.get().into()) != mark(glyph)),
        ),
        _ => None,
    }
}

/// Returns whether `subtable` replaces a glyph that `mark` does not accept with no glyphs or with
/// glyphs of which it accepts one, or one that it accepts with glyphs of which it does not accept
/// one, or `None` when it has a format that this does not read.
fn multiple_changes(
    subtable: &MultipleSubst<'_>,
    mark: impl Fn(GlyphId) -> bool,
    budget: &Budget,
) -> Option<bool> {
    let MultipleSubst::Format1(subtable) = subtable else {
        return None;
    };
    let glyphs = subtable.coverage().ok()?.iter();
    let sequences = subtable.sequences().iter();
    budget.any(
        glyphs
            .zip(sequences)
            .map(|(glyph, sequence)| Ok((glyph, sequence?))),
        |(glyph, sequence)| {
            let replacements = sequence.substitute_glyph_ids();
            budget.take(replacements.len())?;
            let marks = replacements
                .iter()
                .filter(|replacement| mark(replacement.get().into()));
            let count = marks.count();
            Some(if mark(glyph) {
                count < replacements.len()
            } else {
                count > 0 || replacements.is_empty()
            })
        },
    )
}

/// Returns whether `subtable` gives a glyph an alternate that `mark` treats the other way, or
/// `None` when it has a format that this does not read.
fn alternate_changes(
    subtable: &AlternateSubst<'_>,
    mark: impl Fn(GlyphId) -> bool,
    budget: &Budget,
) -> Option<bool> {
    let AlternateSubst::Format1(subtable) = subtable else {
        return None;
    };
    let glyphs = subtable.coverage().ok()?.iter();
    let sets = subtable.alternate_sets().iter();
    budget.any(
        glyphs.zip(sets).map(|(glyph, set)| Ok((glyph, set?))),
        |(glyph, set)| {
            let alternates = set.alternate_glyph_ids();
            budget.take(alternates.len())?;
            Some(
                alternates
                    .iter()
                    .any(|alternate| mark(alternate.get().into()) != mark(glyph)),
            )
        },
    )
}

/// Returns whether `subtable` joins glyphs into a ligature that `mark` accepts though it does not
/// accept one of them, or into one that it does not accept though it accepts them all, or `None`
/// when it has a format that this does not read.
fn ligature_changes(
    subtable: &LigatureSubst<'_>,
    mark: impl Fn(GlyphId) -> bool,
    budget: &Budget,
) -> Option<bool> {
    let LigatureSubst::Format1(subtable) = subtable else {
        return None;
    };
    let glyphs = subtable.coverage().ok()?.iter();
    let sets = subtable.ligature_sets().iter();
    budget.any(
        glyphs.zip(sets).map(|(glyph, set)| Ok((glyph, set?))),
        |(first, set)| {
            budget.any(set.ligatures().iter(), |ligature| {
                let components = ligature.component_glyph_ids();
                budget.take(components.len())?;
                let all_marks = mark(first)
                    && components
                        .iter()
                        .all(|component| mark(component.get().into()));
                Some(mark(ligature.ligature_glyph().into()) != all_marks)
            })
        },
    )
}

/// Returns for each of `count` lookups how many features with different tags hold it, which bounds
/// how often shaping applies it, because HarfRust applies the lookups of each stage of its plan
/// once and gives every feature one stage. Returns `None` when a feature cannot be read or names a
/// lookup past `count`, and when `budget` runs out.
fn applications(features: &FeatureList<'_>, count: usize, budget: &Budget) -> Option<Vec<u16>> {
    let mut held: Vec<(u16, Tag)> = Vec::new();
    for record in features.feature_records() {
        let feature = record.feature(features.offset_data()).ok()?;
        let tag = record.feature_tag();
        let indices = feature.lookup_list_indices();
        budget.take(1 + indices.len())?;
        held.extend(indices.iter().map(|index| (index.get(), tag)));
    }
    held.sort_unstable();
    held.dedup();
    let mut applied = vec![0; count];
    for (index, _) in held {
        *applied.get_mut(usize::from(index))? += 1;
    }
    Some(applied)
}

/// How deep HarfRust applies the lookups that the rules of other lookups apply (harfrust 0.16.2,
/// 2026-12-21).
const MAX_NESTING: usize = 64;

/// A lookup of a `GSUB` or `GPOS` table.
trait Lookup {
    fn flag(&self) -> LookupFlag;

    /// Returns the reach of the lookup's subtables, given the reach of the lookups that their
    /// rules apply, or `None` when it has no bound or `budget` runs out.
    fn reach(&self, nested: &mut dyn FnMut(u16) -> Option<Reach>, budget: &Budget)
    -> Option<Reach>;
}

/// What reading a lookup has found so far.
#[derive(Clone, Copy, Debug)]
enum Found {
    Unread,
    Reading,
    Read(Option<Reach>),
}

/// The lookups of a table, with the reach of each one that has been read.
struct Lookups<'a, 'b, T: FontRead<'a, Args = ()>> {
    table: LayoutOffsetArray<'a, T>,
    found: Vec<Found>,
    budget: &'b Budget,
}

impl<'a, 'b, T: FontRead<'a, Args = ()> + Lookup + 'a> Lookups<'a, 'b, T> {
    fn new(lookups: LayoutOffsetArray<'a, T>, budget: &'b Budget) -> Self {
        let found = vec![Found::Unread; lookups.len()];
        Self {
            table: lookups,
            found,
            budget,
        }
    }

    /// Returns the sum over the lookups of the glyphs that each reads after the glyph where it
    /// applies, counted as often as `applied` gives for it, with the most glyphs that a lookup that
    /// `applied` counts reads before that glyph, or `None` when a lookup has no bound.
    fn lookup_reach(&mut self, applied: &[u16]) -> Option<LookupReach> {
        let start = LookupReach {
            backward: 0,
            backtrack: 0,
        };
        (0..self.found.len()).try_fold(start, |found, slot| {
            let reach = self.reach(u16::try_from(slot).ok()?, 0)?;
            let times = *applied.get(slot)?;
            Some(LookupReach {
                backward: found
                    .backward
                    .checked_add(reach.from.saturating_sub(1).checked_mul(times)?)?,
                backtrack: if times > 0 {
                    found.backtrack.max(reach.before)
                } else {
                    found.backtrack
                },
            })
        })
    }

    /// Returns the reach of the lookup at `index`, which the rules of `depth` other lookups apply
    /// in turn, or `None` when it has no bound, as for a lookup that applies itself through its
    /// rules and for one with more than [`MAX_NESTING`] lookups above or below it.
    ///
    /// A chained contextual lookup that can change the number of glyphs has none either. HarfRust
    /// marks the breaks inside a match of such a lookup by comparing an index into the new glyphs
    /// with one into the old glyphs. Once the lookup has changed their number earlier in the text,
    /// it can leave a break unmarked that shaping cannot start at (harfrust 0.16.2, 2026-12-22).
    fn reach(&mut self, index: u16, depth: usize) -> Option<Reach> {
        if depth > MAX_NESTING {
            return None;
        }
        let slot = usize::from(index);
        match *self.found.get(slot)? {
            Found::Read(reach) => return reach,
            Found::Reading => return None,
            Found::Unread => {}
        }
        self.found[slot] = Found::Reading;
        let budget = self.budget;
        let reach = self.table.get(slot).ok().and_then(|lookup| {
            let reach = lookup.reach(&mut |nested| self.reach(nested, depth + 1), budget)?;
            let skips =
                LookupFlag::IGNORE_BASE_GLYPHS.to_bits() | LookupFlag::IGNORE_LIGATURES.to_bits();
            let bounded = reach.nesting <= MAX_NESTING
                && !(reach.chained && reach.resizes)
                && (reach.total()? <= 1 || lookup.flag().to_bits() & skips == 0);
            bounded.then_some(reach)
        });
        self.found[slot] = Found::Read(reach);
        reach
    }
}

impl Lookup for SubstitutionLookup<'_> {
    fn flag(&self) -> LookupFlag {
        self.lookup_flag()
    }

    fn reach(
        &self,
        nested: &mut dyn FnMut(u16) -> Option<Reach>,
        budget: &Budget,
    ) -> Option<Reach> {
        match self.subtables().ok()? {
            SubstitutionSubtables::Single(_)
            | SubstitutionSubtables::Alternate(_)
            | SubstitutionSubtables::EmptyExtension => Some(Reach::ONE),
            SubstitutionSubtables::Multiple(subtables) => {
                let resizes = budget.any(subtables.iter(), |subtable| {
                    let MultipleSubst::Format1(subtable) = subtable else {
                        return None;
                    };
                    budget.any(subtable.sequences().iter(), |sequence| {
                        Some(sequence.substitute_glyph_ids().len() != 1)
                    })
                })?;
                Some(Reach {
                    resizes,
                    ..Reach::ONE
                })
            }
            SubstitutionSubtables::Ligature(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    budget.take(1)?;
                    let LigatureSubst::Format1(subtable) = subtable.ok()? else {
                        return None;
                    };
                    subtable
                        .ligature_sets()
                        .iter()
                        .try_fold(reach, |reach, set| {
                            budget.take(1)?;
                            set.ok()?
                                .ligatures()
                                .iter()
                                .try_fold(reach, |reach, ligature| {
                                    budget.take(1)?;
                                    let from = ligature.ok()?.component_count();
                                    Some(reach.widest(Reach {
                                        from,
                                        resizes: from != 1,
                                        ..Reach::ONE
                                    }))
                                })
                        })
                })
            }
            SubstitutionSubtables::Contextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(context_reach(&subtable.ok()?, nested, budget)?))
                })
            }
            SubstitutionSubtables::ChainContextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(chained_context_reach(&subtable.ok()?, nested, budget)?))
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

    fn reach(
        &self,
        nested: &mut dyn FnMut(u16) -> Option<Reach>,
        budget: &Budget,
    ) -> Option<Reach> {
        match self.subtables().ok()? {
            PositionSubtables::Single(_) | PositionSubtables::EmptyExtension => Some(Reach::ONE),
            PositionSubtables::Pair(_) => Some(Reach::PAIR),
            PositionSubtables::Cursive(_) => None,
            PositionSubtables::MarkToBase(_)
            | PositionSubtables::MarkToLig(_)
            | PositionSubtables::MarkToMark(_) => Some(Reach::BACK),
            PositionSubtables::Contextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(context_reach(&subtable.ok()?, nested, budget)?))
                })
            }
            PositionSubtables::ChainContextual(subtables) => {
                subtables.iter().try_fold(Reach::ONE, |reach, subtable| {
                    Some(reach.widest(chained_context_reach(&subtable.ok()?, nested, budget)?))
                })
            }
        }
    }
}

/// Returns the reach of the rules of a contextual subtable, or `None` for a format that this
/// does not read and when `budget` runs out.
fn context_reach(
    subtable: &SequenceContext<'_>,
    nested: &mut dyn FnMut(u16) -> Option<Reach>,
    budget: &Budget,
) -> Option<Reach> {
    budget.take(1)?;
    let mut reach = Reach::ONE;
    let mut add = |count: u16, records: &[SequenceLookupRecord]| {
        budget.take(1 + records.len())?;
        reach = reach.widest(rule_reach((0, count, 0), records, nested)?);
        Some(())
    };
    match subtable {
        SequenceContext::Format1(subtable) => {
            let sets = subtable.seq_rule_sets();
            budget.take(sets.len())?;
            for set in sets.iter().flatten() {
                for rule in set.ok()?.seq_rules().iter() {
                    let rule = rule.ok()?;
                    add(rule.glyph_count(), rule.seq_lookup_records())?;
                }
            }
        }
        SequenceContext::Format2(subtable) => {
            let sets = subtable.class_seq_rule_sets();
            budget.take(sets.len())?;
            for set in sets.iter().flatten() {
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
    budget: &Budget,
) -> Option<Reach> {
    budget.take(1)?;
    let mut reach = Reach {
        chained: true,
        ..Reach::ONE
    };
    let mut add = |counts: (u16, u16, u16), records: &[SequenceLookupRecord]| {
        budget.take(1 + records.len())?;
        reach = reach.widest(rule_reach(counts, records, nested)?);
        Some(())
    };
    match subtable {
        ChainedSequenceContext::Format1(subtable) => {
            let sets = subtable.chained_seq_rule_sets();
            budget.take(sets.len())?;
            for set in sets.iter().flatten() {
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
            let sets = subtable.chained_class_seq_rule_sets();
            budget.take(sets.len())?;
            for set in sets.iter().flatten() {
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
        ..Reach::ONE
    };
    for record in records {
        let applied = nested(record.lookup_list_index())?;
        let index = record.sequence_index();
        reach = reach.widest(Reach {
            before: applied.before.saturating_sub(index),
            from: index.checked_add(applied.from)?,
            nesting: applied.nesting + 1,
            ..applied
        });
    }
    Some(reach)
}

#[cfg(test)]
mod tests {
    use read_fonts::tables::gsub::Gsub;
    use read_fonts::{FontData, FontRead};

    use super::{MAX_NESTING, lookup_reach};

    fn words(words: &[u16]) -> Vec<u8> {
        words.iter().copied().flat_map(u16::to_be_bytes).collect()
    }

    /// Returns a `GSUB` table that applies none of its `count` lookups, of which each but the last
    /// applies the next one to glyph 1, and the last replaces glyph 1 with glyph 2. When `reversed`
    /// holds, each but the first applies the one before it, and the first replaces the glyph.
    fn nested(count: u16, reversed: bool) -> Vec<u8> {
        let mut lookups: Vec<Vec<u8>> = (1..count)
            .map(|index| if reversed { index - 1 } else { index })
            .map(|applied| words(&[6, 0, 1, 8, 3, 0, 1, 16, 0, 1, 0, applied, 1, 1, 1]))
            .collect();
        let replacing = words(&[1, 0, 1, 8, 2, 8, 1, 2, 1, 1, 1]);
        lookups.insert(if reversed { 0 } else { lookups.len() }, replacing);
        let mut offset = 2 + 2 * count;
        let mut offsets = Vec::new();
        for lookup in &lookups {
            offsets.push(offset);
            offset += u16::try_from(lookup.len()).unwrap_or(u16::MAX);
        }
        [
            words(&[1, 0, 10, 12, 14, 0, 0, count]),
            words(&offsets),
            lookups.concat(),
        ]
        .concat()
    }

    /// Returns a `GSUB` table with one lookup, which replaces glyph 1 with glyph 2, and `count`
    /// features that all share one list, which names the lookup 1,024 times.
    fn sharing(count: u16) -> Vec<u8> {
        let record = [b"calt".to_vec(), (2 + 6 * count).to_be_bytes().to_vec()].concat();
        [
            words(&[1, 0, 10, 38, 12, 0, 1, 4]),
            words(&[1, 0, 1, 8, 2, 8, 1, 2, 1, 1, 1]),
            words(&[count]),
            record.repeat(usize::from(count)),
            words(&[0, 1_024]),
            words(&[0; 1_024]),
        ]
        .concat()
    }

    /// Returns a `GSUB` table whose `count` lookups are all the same one, a contextual lookup with
    /// 4,096 empty places for rule sets, and which applies none of them.
    fn without_rules(count: u16) -> Vec<u8> {
        [
            words(&[1, 0, 10, 12, 14, 0, 0, count]),
            words(&[2 + 2 * count]).repeat(usize::from(count)),
            words(&[5, 0, 1, 8, 1, 6 + 2 * 4_096, 4_096]),
            words(&[0; 4_096]),
            words(&[1, 1, 1]),
        ]
        .concat()
    }

    #[test]
    fn lookups_that_share_a_long_list_of_empty_rule_sets_have_no_bound() {
        for (count, bounded) in [(1, true), (512, false)] {
            let table = without_rules(count);
            let gsub = Gsub::read(FontData::new(&table));
            assert_eq!(
                lookup_reach(Some(gsub), None, None).is_some(),
                bounded,
                "{count} lookups"
            );
        }
    }

    #[test]
    fn features_that_share_a_long_list_of_lookups_have_no_bound() {
        for (count, bounded) in [(1, true), (2_048, false)] {
            let table = sharing(count);
            let gsub = Gsub::read(FontData::new(&table));
            assert_eq!(
                lookup_reach(Some(gsub), None, None).is_some(),
                bounded,
                "{count} features"
            );
        }
    }

    #[test]
    fn lookups_nested_deeper_than_harfrust_applies_them_have_no_bound() {
        for (count, bounded) in [(MAX_NESTING + 1, true), (MAX_NESTING + 2, false)] {
            for reversed in [false, true] {
                let table = nested(u16::try_from(count).unwrap_or(u16::MAX), reversed);
                let gsub = Gsub::read(FontData::new(&table));
                assert_eq!(
                    lookup_reach(Some(gsub), None, None).is_some(),
                    bounded,
                    "{count} lookups, reversed {reversed}"
                );
            }
        }
    }
}
