//! The functions behind the Kotlin class `MarkdownDocument`, and the layout of its text.

use std::ops::Range;

use rork_markdown_core::{MathDelimiters, Parser, RecordKind};
use rork_markdown_layout::content::{
    ChangedPart, DocumentContent, DocumentContentChange, PART_BLOCK_BITS, PartChange, PartContent,
};
use rork_markdown_layout::document::{
    self, BlockPlace, CardKind, DocumentLayout, FragmentPlace, KeptFragments,
};

use crate::drawing::{Drawing, Frame};
use crate::elements::{Elements, Fragment};
use crate::font_state::FontState;
use crate::jni::{Environment, NativeMethod, RawEnvironment, Reference};
use crate::style::{Color, Sizes};
use crate::{Failure, borrow, call, free, give, share};

/// Returns the functions that `CoreLibrary` declares for a document.
pub fn functions() -> [NativeMethod; 8] {
    [
        NativeMethod::new(c"documentCreate", c"()J", create as *const _),
        NativeMethod::new(c"documentAppend", c"(J[B)I", append as *const _),
        NativeMethod::new(c"documentFinish", c"(J)V", finish as *const _),
        NativeMethod::new(
            c"documentShowWaitingText",
            c"(J)V",
            show_waiting_text as *const _,
        ),
        NativeMethod::new(c"documentLayout", c"(JJ[FI)I", layout as *const _),
        NativeMethod::new(c"documentPlaces", c"(J)[B", places as *const _),
        NativeMethod::new(c"documentDrawing", c"(JJI)[B", drawing as *const _),
        NativeMethod::new(c"documentFree", c"(J)V", free_document as *const _),
    ]
}

/// The document of a `MarkdownDocument`, or nothing once a call failed.
///
/// A panic can leave a document half changed, so it drops the document, and every later call fails.
type Slot = Option<Document>;

/// A Markdown text with its layout for the view that shows it.
struct Document {
    parser: Parser,
    content: DocumentContent,
    /// The layout, or `None` before the first one.
    shown: Option<Shown>,
}

/// The layout of a document in one style.
struct Shown {
    elements: Elements,
    layout: DocumentLayout<Fragment>,
}

impl Document {
    fn new() -> Self {
        Self {
            parser: Parser::with_math(MathDelimiters::ALL),
            content: DocumentContent::new(),
            shown: None,
        }
    }

    /// Reads more of the text.
    fn append(&mut self, text: &[u8]) {
        let _ = self.parser.push(text);
        self.follow_parser();
    }

    /// Ends the text.
    fn finish(&mut self) {
        let _ = self.parser.finish();
        self.follow_parser();
    }

    fn follow_parser(&mut self) {
        let change = self.content.update(&mut self.parser);
        self.apply(&change, false);
    }

    /// Shows the text that the parser holds back because it can still turn out to be a formula.
    fn show_waiting_text(&mut self) {
        let change = self.content.show_waiting_text();
        self.apply(&change, false);
    }

    fn apply(&mut self, change: &DocumentContentChange, starts_over: bool) {
        let is_complete = self.parser.is_finished();
        if let Some(Shown { elements, layout }) = &mut self.shown {
            let _ = layout.apply(&self.content, change, starts_over, is_complete, elements);
        }
    }

    /// Lays out everything that has no layout at a width yet, and returns the height in pixels.
    ///
    /// The call does nothing when the text, the style and the width are those of the last one.
    fn layout(&mut self, fonts: &FontState, sizes: &Sizes, width: f64) -> Result<f64, Failure> {
        let shown = self.shown.as_mut();
        if let Some(shown) = shown.filter(|shown| shown.elements.is_for(fonts, sizes)) {
            let style = shown.elements.document_style();
            let kept = KeptFragments::None;
            let _ = shown
                .layout
                .set_width_and_style(width, style, kept, &mut shown.elements);
        } else {
            let elements = Elements::new(fonts, sizes).ok_or_else(|| {
                Failure::IllegalState("The core cannot read the fonts of the system.".to_owned())
            })?;
            let layout = DocumentLayout::new(width, elements.document_style());
            self.shown = Some(Shown { elements, layout });
            self.apply(&all_parts(&self.content), true);
        }
        let Some(Shown { elements, layout }) = &mut self.shown else {
            return Ok(0.0);
        };
        while let Some(job) = layout.take_job(elements) {
            let results = job.run(elements);
            let is_complete = results.iter().all(|result| result.is_complete);
            let _ = layout.install(results, job.generation(), elements);
            if !is_complete {
                break;
            }
        }
        drop(layout.take_dropped());
        let _ = layout.take_events();
        Ok(layout.height())
    }

    /// Returns the places of the fragments, and what the document draws behind them.
    ///
    /// Every number starts with its highest byte. The number of fragments comes first with 32 bits.
    /// For each fragment follow its serial number with 64 bits, and then its top and its height in
    /// pixels with 32 bits each. The remaining bytes are a [`Drawing`] of the cards and of the quote
    /// rules beside them.
    fn places(&self) -> Vec<u8> {
        let Some(shown) = &self.shown else {
            return 0_u32.to_be_bytes().to_vec();
        };
        let fragments: Vec<_> = shown.layout.fragments(shown.all_heights()).collect();
        let count = u32::try_from(fragments.len()).unwrap_or(0);
        let mut bytes = count.to_be_bytes().to_vec();
        for fragment in &fragments {
            bytes.extend(fragment.serial.to_be_bytes());
            bytes.extend(whole(fragment.top).to_be_bytes());
            bytes.extend(whole(fragment.fragment.metrics.height).to_be_bytes());
        }
        bytes.extend(shown.cards(&fragments).bytes());
        bytes
    }

    /// Returns the drawing of the fragment that has a serial number and lies at a top, or `None`
    /// when the document has no such fragment any more.
    fn drawing(&self, serial: u64, top: f64) -> Option<&Drawing> {
        let layout = &self.shown.as_ref()?.layout;
        let mut fragments = layout.fragments(top - 1.0..top + 1.0);
        let found = fragments.find(|fragment| fragment.serial == serial)?;
        Some(&found.fragment.value.drawing)
    }
}

impl Shown {
    fn all_heights(&self) -> Range<f64> {
        0.0..self.layout.height() + 1.0
    }

    /// Draws the cards of code blocks, and the rules of the quotes beside the cards in them.
    fn cards(&self, fragments: &[FragmentPlace<'_, Fragment>]) -> Drawing {
        let mut drawing = Drawing::default();
        let mut fragments = fragments;
        let mut parts = Vec::new();
        for place in self.layout.blocks() {
            let (own, others) = fragments.split_at(place.fragment_count.min(fragments.len()));
            fragments = others;
            if let ([first, ..], [.., last]) = (own, own) {
                parts.push(Part {
                    place,
                    first: first.fragment,
                    last: last.fragment,
                });
            }
        }
        let sizes = self.elements.sizes();
        for (index, part) in parts.iter().enumerate() {
            let insets = &part.first.value.card_insets;
            let heights = part.heights();
            let card = Frame {
                left: insets.left(),
                top: heights.start,
                right: self.layout.width() - insets.right(),
                bottom: heights.end,
            };
            let card = card.on_pixels();
            if part.place.card == Some(CardKind::Code) {
                drawing.fill(Color::Card.number(), sizes.card_radius, card);
                let border = Color::CardBorder.number();
                drawing.outline(border, sizes.card_radius, sizes.card_border, card);
            }
            for (quote, distance) in &insets.quote_rules {
                let left = if insets.is_right_to_left {
                    self.layout.width() - distance - sizes.quote_rule
                } else {
                    *distance
                };
                let heights = heights_of_rule(&parts, index, *quote);
                let rule = Frame {
                    left,
                    top: heights.start,
                    right: left + sizes.quote_rule,
                    bottom: heights.end,
                };
                drawing.fill(Color::QuoteRule.number(), 0.0, rule.on_pixels());
            }
        }
        drawing
    }
}

/// A part of the document with its place and its first and last fragments.
struct Part<'a> {
    place: BlockPlace,
    first: &'a document::Fragment<Fragment>,
    last: &'a document::Fragment<Fragment>,
}

impl Part<'_> {
    /// Returns where the part lies with its padding.
    fn heights(&self) -> Range<f64> {
        let place = &self.place;
        place.top - place.top_padding..place.top + place.height + place.bottom_padding
    }

    fn content(&self) -> PartContent {
        self.first.element.content
    }

    fn is_in_block_of(&self, other: &Self) -> bool {
        const BLOCK: u64 = (1 << PART_BLOCK_BITS) - 1;
        self.place.id & BLOCK == other.place.id & BLOCK
    }

    /// Returns whether the part starts before the end of a container of its block, which the index
    /// of its record names.
    fn starts_in(&self, container: u32) -> bool {
        let mut containers = self.first.element.containers.iter();
        containers.any(|around| around.record == container)
    }

    /// Returns whether a container of the block starts in the part or above it.
    fn ends_after_start_of(&self, container: u32) -> bool {
        let element = &self.last.element;
        let shared = element.containers.len() - element.card_containers.len();
        let own = u32::try_from(element.records.len() - shared).unwrap_or(u32::MAX);
        container < element.first_record.saturating_add(own)
    }

    /// Returns whether the part is a card in an item of a list that is inside a quote.
    fn is_in_item_of(&self, quote: u32) -> bool {
        let element = &self.first.element;
        let around = element.containers.iter().zip(&element.card_containers);
        around
            .skip_while(|(container, _)| container.record != quote)
            .any(|(_, record)| record.kind == RecordKind::Item)
    }
}

/// Returns from where to where the rule of a quote reaches beside the card at an index.
///
/// Text above and below the card draws the rule beside itself, so this one fills the space between
/// them. It starts at the bottom of another card above, and at the markers of the items that start
/// with the card when these lie higher than the card.
fn heights_of_rule(parts: &[Part<'_>], card: usize, quote: u32) -> Range<f64> {
    let (above, below) = (&parts[..card], &parts[card + 1..]);
    let card = &parts[card];
    let is_near = |part: &&Part<'_>| part.is_in_block_of(card);
    let is_marker = |part: &&Part<'_>| part.content() == PartContent::Marker;
    let mut heights = card.heights();
    let markers = above.last().filter(is_marker).filter(is_near);
    let above = above
        .iter()
        .rev()
        .find(|part| !is_marker(part))
        .filter(is_near);
    if let Some(above) = above.filter(|part| part.ends_after_start_of(quote)) {
        heights.start = above.heights().end;
    } else if let Some(markers) = markers.filter(|_| card.is_in_item_of(quote)) {
        heights.start = heights.start.min(markers.place.top);
    }
    let below = below.iter().find(|part| !is_marker(part)).filter(is_near);
    let text = below.filter(|part| part.content() == PartContent::Text && part.starts_in(quote));
    if let Some(text) = text {
        heights.end = heights.end.max(text.place.top);
    }
    heights
}

/// Returns a change that names every part of a text as new.
fn all_parts(content: &DocumentContent) -> DocumentContentChange {
    let parts = (0..content.part_count()).filter_map(|index| {
        let (id, _) = content.part(index)?;
        Some(ChangedPart {
            index,
            id,
            change: PartChange::New,
            same_element_count: 0,
        })
    });
    DocumentContentChange {
        parts: parts.collect(),
        removed: Vec::new(),
    }
}

/// Returns a distance in whole pixels.
#[expect(
    clippy::cast_possible_truncation,
    reason = "The number stops at the largest one that fits."
)]
fn whole(distance: f64) -> i32 {
    distance.round() as i32
}

/// Runs the work of a call on the document that Kotlin holds.
///
/// # Safety
///
/// As for [`borrow`] with a [`Slot`].
unsafe fn with_document<T>(
    document: i64,
    work: impl FnOnce(&mut Document) -> Result<T, Failure>,
) -> Result<T, Failure> {
    // SAFETY: The caller guarantees what `borrow` asks for.
    let slot = unsafe { borrow::<Slot>(document) };
    let mut document = slot.take().ok_or_else(|| {
        Failure::IllegalState("An earlier call of the document failed.".to_owned())
    })?;
    let result = work(&mut document);
    *slot = Some(document);
    result
}

unsafe extern "system" fn create(environment: *mut RawEnvironment, _library: Reference) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe { call(environment, |_| Ok(give::<Slot>(Some(Document::new())))) }
}

/// Returns the offset of the text that the parser holds back from its start on, or -1 without any.
unsafe extern "system" fn append(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    text: Reference,
) -> i32 {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            let text = environment.all_bytes(text)?;
            with_document(document, |document| {
                document.append(&text);
                let wait = document.content.hidden_wait();
                Ok(wait.and_then(|start| start.try_into().ok()).unwrap_or(-1))
            })
        })
    }
}

unsafe extern "system" fn finish(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.finish();
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn show_waiting_text(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.show_waiting_text();
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn layout(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    fonts: i64,
    sizes: Reference,
    width: i32,
) -> i32 {
    // SAFETY: As in `append`, and `FontState` passes a state that nothing frees during the call.
    unsafe {
        call(environment, |environment| {
            let sizes = Sizes::read(&environment.floats(sizes)?).ok_or_else(|| {
                Failure::IllegalArgument("The style has a number that is no size.".to_owned())
            })?;
            let fonts = share::<FontState>(fonts);
            with_document(document, |document| {
                let height = document.layout(fonts, &sizes, f64::from(width))?;
                Ok(whole(height.ceil()))
            })
        })
    }
}

unsafe extern "system" fn places(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> Reference {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |environment: &Environment| {
            with_document(document, |document| {
                environment.byte_array(&document.places())
            })
        })
    }
}

/// Returns the drawing of a fragment as [`Drawing`] describes it, which is empty when the document
/// has no such fragment.
unsafe extern "system" fn drawing(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    serial: i64,
    top: i32,
) -> Reference {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |environment: &Environment| {
            with_document(document, |document| {
                let drawing = document.drawing(serial.cast_unsigned(), top.into());
                environment.byte_array(drawing.map_or(&[], Drawing::bytes))
            })
        })
    }
}

unsafe extern "system" fn free_document(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `append`. `MarkdownDocument` never uses the address again.
    unsafe {
        call(environment, |_| {
            free::<Slot>(document);
            Ok(())
        });
    }
}
