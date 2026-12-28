//! The exports that make the style of a document.

use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::Arc;

use rork_markdown_core::TextMetrics;
use rork_markdown_layout::document::{BlockValues, DocumentStyle};
use rork_markdown_layout::fragment::RowMetrics;
use rork_markdown_layout::style::Padding;

use super::host::release;
use super::{RmdPadding, RmdReleaseCallback};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus, RmdTextMetrics, clear, guarded,
    panic_if_selected,
};

/// The space around one kind of block.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct RmdBlockStyle {
    /// The padding of the block, which a background fills.
    pub padding: RmdPadding,
    /// The space in points below the block, outside its padding.
    pub spacing_below: f64,
    /// Whether the block has a background behind its text and its padding. A code block always lies
    /// on a card, which this leaves out.
    pub has_background: bool,
}

/// The distances of a style that place the blocks of a document and estimate their heights, in
/// points.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdDocumentStyleValues {
    /// The body text, with the space between two blocks.
    pub body: RmdTextMetrics,
    /// The rows of a table, whose `paragraph_spacing` is the space above and below the text of a
    /// cell together.
    pub table: RmdTextMetrics,
    /// The rows of a table inside a quote, whose text can take the font of the quote.
    pub quoted_table: RmdTextMetrics,
    /// The lines of a code block, which have no space between them.
    pub code: RmdTextMetrics,
    /// The space around the text of a cell.
    pub cell_padding: RmdPadding,
    /// The width of the line above a row.
    pub row_border_width: f64,
    /// The height that an image can have without making a line of letters higher.
    pub letter_height: f64,
    /// The height of the rule that a thematic break draws.
    pub thematic_break_height: f64,
    /// The distance from the top of the card of a code block to the baseline of the name of its
    /// language, or not a number for a card without that name.
    pub code_header_baseline: f64,
    /// The most that drawing can move the ink of a line down to put the line on a whole pixel, which
    /// is half a point at 2 pixels per point.
    pub drawing_shift: f64,
    /// The headings of levels 1 to 6.
    pub headings: [RmdBlockStyle; 6],
    /// Code blocks.
    pub code_block: RmdBlockStyle,
    /// Display formulas.
    pub formula: RmdBlockStyle,
    /// Tables.
    pub table_block: RmdBlockStyle,
    /// Thematic breaks.
    pub thematic_break: RmdBlockStyle,
    /// Every other block.
    pub other: RmdBlockStyle,
    /// The host's number of the text size that the reader chose, which it gets back when the core
    /// asks for the size of an image.
    pub text_size: u32,
}

/// The style of a document, with what the host keeps for it.
///
/// Create one with `rmd_document_style_create` and free it with `rmd_document_style_free`. It never
/// changes, so several documents can have it. A document keeps an earlier style for as long as one
/// of its blocks shows it. The host never reads the fields.
#[derive(Clone, Debug)]
pub struct RmdDocumentStyle {
    style: Arc<DocumentStyle>,
    host: Arc<HostStyle>,
}

/// What a host keeps for a style, and what the core reads only while it lays out.
#[derive(Debug)]
struct HostStyle {
    pointer: *mut c_void,
    release: RmdReleaseCallback,
    row: RowMetrics,
}

// SAFETY: `rmd_document_style_create` requires `release` to take the pointer on any thread. The
// core reads nothing through it.
unsafe impl Send for HostStyle {}

// SAFETY: As above. A shared style only gives its pointer to the host.
unsafe impl Sync for HostStyle {}

impl Drop for HostStyle {
    fn drop(&mut self) {
        release(self.pointer, self.release);
    }
}

impl RmdDocumentStyle {
    /// Returns one of some styles by the part of it that a document keeps.
    pub(super) fn find<'a>(styles: &'a [Self], style: &Arc<DocumentStyle>) -> Option<&'a Self> {
        styles.iter().find(|known| Arc::ptr_eq(&known.style, style))
    }

    /// Returns the part of the style that a document keeps.
    pub(super) const fn style(&self) -> &Arc<DocumentStyle> {
        &self.style
    }

    /// Returns what the host keeps for the style.
    pub(super) fn pointer(&self) -> *mut c_void {
        self.host.pointer
    }

    /// Returns the space around the cells of a table, without the side that the table starts at.
    pub(super) fn row(&self) -> RowMetrics {
        self.host.row
    }

    /// Returns the style as one document has it, which tells the document from its count when no
    /// block has the style any more.
    pub(super) fn for_document(&self) -> Self {
        Self {
            style: Arc::new(DocumentStyle::clone(&self.style)),
            host: Arc::clone(&self.host),
        }
    }

    /// Returns whether both came from one call of `rmd_document_style_create`.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.host, &other.host)
    }

    /// Returns whether nothing but this value keeps the style of a document.
    pub(super) fn is_unused(&self) -> bool {
        Arc::strong_count(&self.style) == 1
    }
}

/// Creates the style of a document.
///
/// `host_style` is what the host keeps for the style, such as its fonts and colors. The core hands
/// it to the callbacks and gives it back with the places of the blocks. It passes it to `release`
/// once no document, job or caller has the style any more, on the thread that lets go of the last
/// use. With any other status than `RMD_OK`, this call releases it.
///
/// On `RMD_OK`, `*out_style` holds a style that the caller owns and frees with
/// `rmd_document_style_free`. A null `values` or `out_style` returns `RMD_INVALID_ARGUMENT`, and so
/// does a length that is not finite, apart from `code_header_baseline`. A panic leaves `*out_style`
/// null.
///
/// # Safety
///
/// `values` is null or readable. `release` is null or takes `host_style` once and on any thread.
/// `out_style` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_style_create(
    values: Option<&RmdDocumentStyleValues>,
    host_style: *mut c_void,
    release: RmdReleaseCallback,
    out_style: Option<&mut MaybeUninit<*mut RmdDocumentStyle>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let mut host = HostStyle {
            pointer: host_style,
            release,
            row: RowMetrics::default(),
        };
        let out_style = clear(out_style, ptr::null_mut());
        let values = values.filter(|values| values.are_finite());
        let (Some(values), Some(out_style)) = (values, out_style) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DocumentStyleCreate);
        host.row = RowMetrics {
            top_padding: values.cell_padding.top,
            bottom_padding: values.cell_padding.bottom,
            border_width: values.row_border_width,
            is_right_to_left: false,
            drawing_shift: values.drawing_shift,
        };
        let style = RmdDocumentStyle {
            style: Arc::new(DocumentStyle::from(values)),
            host: Arc::new(host),
        };
        *out_style = Box::into_raw(Box::new(style));
        RMD_OK
    })
}

/// Lets go of a style and sets the caller's pointer to null.
///
/// The documents and the jobs that have the style keep it. A null `style` returns
/// `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and returns `RMD_OK`. If
/// freeing it panics, the call returns `RMD_PANIC` and the pointer is null anyway. The call may run
/// on any thread.
///
/// # Safety
///
/// `style` is null or points to a null pointer or to a style from `rmd_document_style_create` that
/// nothing else frees or uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_document_style_free(
    style: Option<&mut *mut RmdDocumentStyle>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = style else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees or uses it. The caller's pointer is already null.
            let style = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::DocumentStyleFree);
            drop(style);
        }
        RMD_OK
    })
}

impl RmdDocumentStyleValues {
    fn blocks(&self) -> impl Iterator<Item = &RmdBlockStyle> {
        self.headings.iter().chain([
            &self.code_block,
            &self.formula,
            &self.table_block,
            &self.thematic_break,
            &self.other,
        ])
    }

    fn are_finite(&self) -> bool {
        let texts = [self.body, self.table, self.quoted_table, self.code];
        let texts = texts.into_iter().flat_map(|text| {
            [
                text.point_size,
                text.line_height,
                text.paragraph_spacing,
                text.block_spacing,
            ]
        });
        let sides =
            |padding: RmdPadding| [padding.top, padding.left, padding.bottom, padding.right];
        let blocks = self.blocks().flat_map(|block| {
            sides(block.padding)
                .into_iter()
                .chain([block.spacing_below])
        });
        let lengths = [
            self.row_border_width,
            self.letter_height,
            self.thematic_break_height,
            self.drawing_shift,
        ];
        texts
            .chain(blocks)
            .chain(sides(self.cell_padding))
            .chain(lengths)
            .all(f64::is_finite)
    }

    /// Returns the values of the kinds of blocks that `value` takes from the style of each.
    fn values<T>(&self, value: impl Fn(&RmdBlockStyle) -> T) -> BlockValues<T> {
        BlockValues {
            headings: self.headings.each_ref().map(&value),
            code: value(&self.code_block),
            math: value(&self.formula),
            table: value(&self.table_block),
            thematic_break: value(&self.thematic_break),
            other: value(&self.other),
        }
    }
}

impl From<&RmdDocumentStyleValues> for DocumentStyle {
    fn from(values: &RmdDocumentStyleValues) -> Self {
        let baseline = values.code_header_baseline;
        Self {
            body: TextMetrics::from(values.body),
            table: TextMetrics::from(values.table),
            quoted_table: TextMetrics::from(values.quoted_table),
            cell_left_padding: values.cell_padding.left,
            cell_right_padding: values.cell_padding.right,
            code: TextMetrics::from(values.code),
            letter_height: values.letter_height,
            thematic_break_height: values.thematic_break_height,
            text_size: values.text_size,
            spacing: values.values(|block| block.spacing_below),
            padding: values.values(|block| Padding::from(block.padding)),
            has_background: values.values(|block| block.has_background),
            code_header_baseline: (!baseline.is_nan()).then_some(baseline),
            drawing_shift: values.drawing_shift,
            point_length: 1.0,
        }
    }
}
