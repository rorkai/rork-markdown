//! How the text of a document fills its lines, by the scripts that the document has laid out.

use std::cell::Cell;
use std::ops::Range;
use std::sync::Arc;

use super::block::Block;
use super::{BlockRequest, DocumentLayout, FrameHost, Host};
use crate::fragment::FragmentLines;
use crate::script_sample::{LineFill, SampledScript, ScriptSample};

/// The samples of the scripts that a document has laid out in its latest style.
///
/// A document learns a script only together with a layout of its own text in that script. Its
/// heights therefore do not depend on other documents, and no font loads for text that nothing lays
/// out yet. Until then, the document estimates the text of the script as if every character took
/// half an em.
#[derive(Clone, Debug, Default)]
pub(super) struct Samples {
    known: [Option<Known>; SampledScript::COUNT],
    known_count: usize,
    /// The scripts that a frame asked the host for, also those without an answer.
    asked: ScriptSet,
    /// The scripts of the text that the current frame laid out.
    shown: ScriptSet,
    /// Whether the document estimated text whose script it had not learned. That text can have a
    /// layout by now.
    pub(super) has_unlearned: bool,
    /// Whether some block keeps an estimate from before the document learned its script.
    has_earlier_estimates: bool,
}

#[derive(Clone, Debug)]
struct Known {
    sample: Arc<ScriptSample>,
    /// How the text fills its lines at the last two widths that a block asked for, the later one
    /// first.
    ///
    /// Finding it compares all parts of the sentence with each other. After a new width, each block
    /// that waits for its layout needs it at that width and at the earlier one.
    fills: Cell<[Option<(f64, LineFill)>; 2]>,
}

/// Some scripts, with one bit for each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ScriptSet(u16);

impl ScriptSet {
    const fn insert(&mut self, script: SampledScript) {
        self.0 |= 1 << script as u16;
    }

    const fn remove(&mut self, script: SampledScript) {
        self.0 &= !(1 << script as u16);
    }

    const fn contains(self, script: SampledScript) -> bool {
        self.0 & 1 << script as u16 != 0
    }

    const fn is_empty(self) -> bool {
        self.0 == 0
    }

    const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl Known {
    /// Returns how text of the script fills its lines at a width.
    fn fill(&self, width: f64) -> LineFill {
        let is_same = |known: f64| known.total_cmp(&width).is_eq();
        match self.fills.get() {
            [Some((known, fill)), _] | [_, Some((known, fill))] if is_same(known) => fill,
            [latest, _] => {
                let fill = self.sample.fill(width);
                self.fills.set([Some((width, fill)), latest]);
                fill
            }
        }
    }
}

impl Samples {
    /// Returns an empty value for another style, in which the document still has the estimates of
    /// the earlier one.
    pub(super) fn in_new_style(&self) -> Self {
        Self {
            has_unlearned: self.has_unlearned,
            ..Self::default()
        }
    }

    /// Returns how text of a script fills its lines at a width, or `None` until the document learned
    /// the script.
    pub(super) fn fill(&self, script: SampledScript, width: f64) -> Option<LineFill> {
        let known = self.known[script as usize].as_ref()?;
        Some(known.fill(width))
    }

    fn learn(&mut self, script: SampledScript, sample: Arc<ScriptSample>) {
        self.asked.insert(script);
        self.has_earlier_estimates = true;
        let known = self.known[script as usize].replace(Known {
            sample,
            fills: Cell::default(),
        });
        self.known_count += usize::from(known.is_none());
    }

    /// Returns whether the document has learned no script yet.
    pub(super) const fn is_empty(&self) -> bool {
        self.known_count == 0
    }

    fn knows(&self, script: SampledScript) -> bool {
        self.known[script as usize].is_some()
    }
}

impl<T: FragmentLines> DocumentLayout<T> {
    /// Records that the document laid out some elements of a block.
    pub(super) fn show_script(&mut self, index: usize, elements: Range<usize>) {
        if let Some(script) = self.blocks[index].elements.script_in(elements) {
            self.samples.shown.insert(script);
        }
    }

    /// Learns the scripts of the text that a frame just laid out, and returns the first block whose
    /// estimated height changed.
    ///
    /// The layout of that text has loaded the fonts, so a sentence in them takes little time. The
    /// frame lays one out only if text of its script still has an estimated height. Only estimates
    /// that start at `top` or below it change, so that the text in view stays in place. The next
    /// results of a job change the others.
    pub(super) fn learn_shown_scripts(
        &mut self,
        top: f64,
        host: &mut dyn FrameHost<T>,
    ) -> Option<usize> {
        let shown = std::mem::take(&mut self.samples.shown);
        let unknown = shown.without(self.samples.asked);
        let mut has_learned = false;
        for index in self.find_unlearned(unknown, &|_, _| true) {
            let block = &self.blocks[index];
            let element = block.elements.items().first();
            let Some((script, element)) = block.elements.script().zip(element) else {
                continue;
            };
            self.samples.asked.insert(script);
            if let Some(sample) = host.sample(script, element, &self.style) {
                self.samples.learn(script, sample);
                has_learned = true;
            }
        }
        has_learned.then(|| self.update_estimates(top, host))?
    }

    /// Learns the scripts whose sentences a job laid out, and returns the first block whose
    /// estimated height changed.
    pub(super) fn learn_scripts(
        &mut self,
        samples: Vec<(SampledScript, Arc<ScriptSample>)>,
        host: &mut dyn Host,
    ) -> Option<usize> {
        self.samples.shown = ScriptSet::default();
        for (script, sample) in samples {
            self.samples.learn(script, sample);
        }
        let is_due = self.samples.has_earlier_estimates;
        is_due.then(|| self.update_estimates(f64::NEG_INFINITY, host))?
    }

    /// Estimates the height of text again whose script the document has learned since its last
    /// estimate, and returns the first block whose estimated height changed.
    ///
    /// Estimates that start above `top` wait for another call, and so do those of blocks that keep the
    /// height of an earlier width.
    fn update_estimates(&mut self, top: f64, host: &mut dyn Host) -> Option<usize> {
        let mut first = None;
        self.samples.has_earlier_estimates = false;
        for index in 0..self.blocks.len() {
            let block = &self.blocks[index];
            if block.unlearned_script().is_none() || self.fill(block, self.width).is_none() {
                continue;
            }
            let start = block.top + block.fragments_height() - block.estimate();
            if start < top || block.keeps_earlier_height() {
                self.samples.has_earlier_estimates = true;
                continue;
            }
            self.estimate_from(index, block.fragments_end(), host);
            first = first.or(Some(index));
        }
        first
    }
}

impl<T> DocumentLayout<T> {
    /// Lets the blocks of a job also lay out the sentences that the document needs for text outside
    /// the job, each after the first block of its script.
    ///
    /// That block loads the font anyway. A script needs its sentence only until the document has
    /// learned it, and only if a block that `is_outside` accepts still estimates text of it.
    pub(super) fn add_sentences(
        &mut self,
        blocks: &mut [BlockRequest<'_>],
        is_outside: &dyn Fn(&Self, &Block<T>) -> bool,
    ) {
        let mut unknown = ScriptSet::default();
        for request in &mut *blocks {
            let index = self.index(request.block);
            let script = index.and_then(|index| self.blocks[index].elements.script());
            let is_new =
                |&script: &SampledScript| !self.samples.knows(script) && !unknown.contains(script);
            request.sampled_script = script.filter(is_new);
            if let Some(script) = request.sampled_script {
                unknown.insert(script);
            }
        }
        let mut needed = ScriptSet::default();
        for index in self.find_unlearned(unknown, is_outside) {
            if let Some(script) = self.blocks[index].elements.script() {
                needed.insert(script);
            }
        }
        for request in blocks {
            let script = request.sampled_script;
            request.sampled_script = script.filter(|&script| needed.contains(script));
        }
    }

    /// Returns the first accepted block for each of some scripts whose text still has an estimated
    /// height from before the document learned the script.
    ///
    /// The search goes through the blocks only while some of them can have such an estimate, so the
    /// jobs of a stream do not each look at the whole document.
    fn find_unlearned(
        &mut self,
        scripts: ScriptSet,
        accepts: &dyn Fn(&Self, &Block<T>) -> bool,
    ) -> Vec<usize> {
        let mut found = Vec::new();
        if !self.samples.has_unlearned {
            return found;
        }
        let mut missing = scripts;
        let mut has_unlearned = false;
        for (index, block) in self.blocks.iter().enumerate() {
            if missing.is_empty() {
                return found;
            }
            let Some(script) = block.unlearned_script() else {
                continue;
            };
            has_unlearned = true;
            if missing.contains(script) && accepts(self, block) {
                missing.remove(script);
                found.push(index);
            }
        }
        self.samples.has_unlearned = has_unlearned;
        found
    }
}
