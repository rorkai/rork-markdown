//! The exports that name the language of a code block and measure the row above its code.

use std::mem::MaybeUninit;
use std::{ptr, str};

use rork_markdown_layout::code_header::{CodeHeader, CodeHeaderPlace, NameFont, language_name};
use rork_markdown_layout::geometry::Extent;

use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdPadding, RmdStatus, clear, guarded,
    input, panic_if_selected,
};

/// The measures of the row above the code of a code block, in points.
///
/// The row lies inside the top edge of the block, and the space above the code starts below it. The
/// name and the symbol of the button lie in the middle of its height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdCodeHeader {
    /// The height of the row.
    pub height: f64,
    /// The distance from the top of the row to the baseline of the name.
    pub baseline: f64,
    /// The size of the font whose symbol for a copy fits beside the name.
    pub symbol_size: f64,
}

/// From where to where a part of the row above the code reaches, in points from the left edge of the
/// block.
///
/// A part without any room has both edges at the same place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdExtent {
    /// The left edge.
    pub left: f64,
    /// The right edge.
    pub right: f64,
}

/// Where the parts of the row above the code lie, each over the whole height of the row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdCodeHeaderPlace {
    /// The room for the name.
    pub name: RmdExtent,
    /// The room for the symbol of the button, which ends where the lines of the code do.
    pub button: RmdExtent,
    /// The part of the row where a touch means the button.
    pub touch_area: RmdExtent,
}

/// Gives the name that people know a language by, such as "JavaScript" for `js`.
///
/// `word` is the first word after the fence of a code block in UTF-8, and the case of its letters
/// does not matter. A word that has no name sets `*out_name` to null, and the host shows the word.
/// The name is UTF-8 without a null byte at its end, and it stays valid until the process ends.
///
/// The call returns `RMD_INVALID_ARGUMENT` when an output is null, and when `word` is null and `len`
/// is not 0. Every other status than `RMD_OK` leaves `*out_name` null and `*out_len` at 0. Any thread
/// can make the call.
///
/// # Safety
///
/// `word` points to `len` readable bytes unless `len` is 0. `out_name` is null or points to aligned
/// storage for a pointer, and `out_len` to such storage for a `size_t`. The outputs may be
/// uninitialized, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_code_language_name(
    word: *const u8,
    len: usize,
    out_name: Option<&mut MaybeUninit<*const u8>>,
    out_len: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_name = clear(out_name, ptr::null());
        let out_len = clear(out_len, 0);
        // SAFETY: The caller guarantees that `word` points to `len` readable bytes unless `len` is
        // 0, and `input` checks the null pointer.
        let word = unsafe { input(word, len) };
        let (Some(word), Some(out_name), Some(out_len)) = (word, out_name, out_len) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::CodeLanguageName);
        if let Some(name) = str::from_utf8(word).ok().and_then(language_name) {
            *out_name = name.as_ptr();
            *out_len = name.len();
        }
        RMD_OK
    })
}

/// Measures the row above the code for the font of the name.
///
/// `font_size` is the size of the font, `line_height` the height of a line in it, and `ascent` the
/// distance from the top of a line to its baseline, all in points.
///
/// A null `out_header` returns `RMD_INVALID_ARGUMENT`, and a panic leaves `*out_header` at zeros. Any
/// thread can make the call.
///
/// # Safety
///
/// `out_header` is null or points to aligned storage for the measures, which may be uninitialized
/// and which nothing else reads or writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_code_header_measure(
    font_size: f64,
    line_height: f64,
    ascent: f64,
    out_header: Option<&mut MaybeUninit<RmdCodeHeader>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_header) = clear(out_header, RmdCodeHeader::default()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::CodeHeaderMeasure);
        let font = NameFont {
            size: font_size,
            line_height,
            ascent,
        };
        *out_header = RmdCodeHeader::from(CodeHeader::new(&font, 1.0));
        RMD_OK
    })
}

/// Tells where the name and the button lie in the row above the code.
///
/// The symbol of the button ends where the lines of the code do. A touch beside it means the button
/// too, up to the edge of the block and at least over `shortest_side`, or over the whole width of a
/// narrower block. Below the row, a touch selects code.
///
/// `header` holds the measures from `rmd_code_header_measure`, `width` is the width of the block and
/// `padding` the space around its code. In a layout from right to left, the name lies at the right
/// edge and the button at the left one.
///
/// A null `out_place` returns `RMD_INVALID_ARGUMENT`, and a panic leaves `*out_place` at zeros. Any
/// thread can make the call.
///
/// # Safety
///
/// `out_place` is null or points to aligned storage for the place, which may be uninitialized and
/// which nothing else reads or writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_code_header_place(
    header: RmdCodeHeader,
    width: f64,
    padding: RmdPadding,
    is_right_to_left: bool,
    shortest_side: f64,
    out_place: Option<&mut MaybeUninit<RmdCodeHeaderPlace>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_place) = clear(out_place, RmdCodeHeaderPlace::default()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::CodeHeaderPlace);
        let header = CodeHeader::from(header);
        let place = header.place(width, &padding.into(), is_right_to_left, shortest_side);
        *out_place = RmdCodeHeaderPlace::from(place);
        RMD_OK
    })
}

impl From<CodeHeader> for RmdCodeHeader {
    fn from(header: CodeHeader) -> Self {
        Self {
            height: header.height,
            baseline: header.baseline,
            symbol_size: header.symbol_size,
        }
    }
}

impl From<RmdCodeHeader> for CodeHeader {
    fn from(header: RmdCodeHeader) -> Self {
        Self {
            height: header.height,
            baseline: header.baseline,
            symbol_size: header.symbol_size,
        }
    }
}

impl From<Extent> for RmdExtent {
    fn from(extent: Extent) -> Self {
        Self {
            left: extent.left,
            right: extent.right,
        }
    }
}

impl From<CodeHeaderPlace> for RmdCodeHeaderPlace {
    fn from(place: CodeHeaderPlace) -> Self {
        Self {
            name: place.name.into(),
            button: place.button.into(),
            touch_area: place.touch_area.into(),
        }
    }
}
