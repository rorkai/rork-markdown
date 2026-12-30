//! The export that cuts the colors of a highlighter to the lines of a code block.

use std::mem::MaybeUninit;

use rork_markdown_layout::block_text::CodeColor;
use rork_markdown_layout::code_highlights::{CodeHighlight, line_colors};

use crate::layout::{outputs, values, write};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdCodeColor, RmdStatus, clear, guarded,
    panic_if_selected,
};

/// A part of some code that a highlighter colors.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdCodeHighlight {
    /// The offset in UTF-16 code units from the start of the code where the part starts.
    pub start: u32,
    /// The offset where the part ends, which can lie past the end of the code. A part that ends
    /// before it starts colors nothing.
    pub end: u32,
    /// The host's number of the color.
    pub color: u32,
}

/// Cuts the colors of a highlighter to the lines of the code, in the order of the code.
///
/// The highlighter received the lines with a line feed between them, and `line_lengths` holds the
/// number of UTF-16 code units of each line without its line feed. The lines of the colors count
/// from the first line of the code.
///
/// Where highlights overlap, the last one of them shows, and the others color what it leaves free. A
/// highlight that goes over several lines is cut where they end, so an empty line has no colors. No
/// two parts overlap.
///
/// The call writes at most `capacity` colors to `out_colors` and sets `*out_count` to the number of
/// colors. An array for twice the highlights and one more color for each line is always large
/// enough. A caller whose array was too small calls again with a larger one. `out_colors` may be
/// null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `out_count` is null, and when another pointer is null
/// although its count or its capacity is not 0. It reads its inputs only while it runs, and it may
/// run on any thread. A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `highlights` points to `highlight_count` readable highlights and `line_lengths` to `line_count`
/// readable `uint32_t` values, unless their counts are 0, and both stay unchanged during the call.
/// `out_colors` points to `capacity` writable colors unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_code_line_colors(
    highlights: *const RmdCodeHighlight,
    highlight_count: usize,
    line_lengths: *const u32,
    line_count: usize,
    out_colors: *mut RmdCodeColor,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `highlights` points to `highlight_count` readable
        // highlights unless that is 0, and `values` checks the null pointer.
        let highlights = unsafe { values(highlights, highlight_count) };
        // SAFETY: The caller guarantees that `line_lengths` points to `line_count` readable values
        // unless that is 0, and `values` checks the null pointer.
        let line_lengths = unsafe { values(line_lengths, line_count) };
        // SAFETY: The caller guarantees that `out_colors` points to `capacity` writable colors that
        // nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the null
        // pointer.
        let out_colors = unsafe { outputs(out_colors, capacity) };
        let (Some(highlights), Some(line_lengths), Some(out_colors), Some(out_count)) =
            (highlights, line_lengths, out_colors, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::CodeLineColors);
        let highlights: Vec<_> = highlights.iter().map(CodeHighlight::from).collect();
        let colors = line_colors(&highlights, line_lengths);
        *out_count = write(colors.into_iter().map(RmdCodeColor::from), out_colors);
        RMD_OK
    })
}

impl From<&RmdCodeHighlight> for CodeHighlight {
    fn from(highlight: &RmdCodeHighlight) -> Self {
        Self {
            range: highlight.start..highlight.end,
            color: highlight.color,
        }
    }
}

impl From<CodeColor> for RmdCodeColor {
    fn from(color: CodeColor) -> Self {
        Self {
            line: color.line,
            start: color.range.start,
            end: color.range.end,
            color: color.color,
        }
    }
}
