//! The buttons in the rows above code, which copy it.

use std::ops::Range;

use rork_markdown_layout::code_header::CodeHeaderPlace;
use rork_markdown_layout::content::PartContent;
use rork_markdown_layout::document::CardKind;
use rork_markdown_layout::geometry::Extent;

use super::{Document, Part, Shown, count, with_document};
use crate::call;
use crate::code_header::{HeaderStyle, SHORTEST_SIDE, copied_symbol, copy_symbol};
use crate::drawing::{Frame, whole};
use crate::jni::{NativeMethod, RawEnvironment, Reference};

/// Returns the functions that `CoreLibrary` declares for the code of a document.
pub fn functions() -> [NativeMethod; 3] {
    [
        NativeMethod::new(c"documentCodeRows", c"(JII)[B", code_rows as *const _),
        NativeMethod::new(c"documentCodeButtonAt", c"(JFF)[B", button_at as *const _),
        NativeMethod::new(c"documentCode", c"(JJJ)[B", code as *const _),
    ]
}

/// The button in the row above some code, with the name beside it.
pub(super) struct Button {
    /// The id of the block.
    block: u64,
    /// Tells the block apart from an earlier one with the same id.
    version: u64,
    /// Where the card of the block lies.
    card: Frame,
    /// The room for the name of the language, over the whole height of the row.
    pub(super) name: Frame,
    /// The part of the row where a touch means the button.
    pub(super) area: Frame,
    /// Where the symbol lies, which is a square.
    symbol: Frame,
}

impl Shown {
    /// Returns the button of a part of the document, or `None` when it is no code with a row.
    fn button(&self, part: &Part<'_>, style: &HeaderStyle) -> Option<Button> {
        let place = &part.place;
        if place.card != Some(CardKind::Code) || part.drawing.code_header.is_none() {
            return None;
        }
        let card = self.room(part).on_pixels();
        let sizes = self.elements.sizes();
        let CodeHeaderPlace {
            name,
            button,
            touch_area,
        } = style.place(card.width(), sizes);
        let over_row = |extent: Extent| Frame {
            left: card.left + extent.left,
            top: card.top,
            right: card.left + extent.right,
            bottom: card.top + style.header.height,
        };
        let side = style.symbol_side();
        let start = if sizes.is_right_to_left {
            button.left
        } else {
            button.right - side
        };
        let left = card.left + start.min(card.width() - side).max(0.0);
        let top = card.top + (style.header.height - side) / 2.0;
        let symbol = Frame {
            left,
            top,
            right: left + side,
            bottom: top + side,
        };
        Some(Button {
            block: place.id,
            version: place.version,
            card,
            name: over_row(name).on_pixels(),
            area: over_row(touch_area).on_pixels(),
            symbol: symbol.on_pixels(),
        })
    }

    /// Returns the button above the code of a block, or `None` without such a row and while the code
    /// has no layout.
    pub(super) fn button_of(&self, block: u64) -> Option<Button> {
        let part = self.part(self.layout.block(block)?)?;
        self.button(&part, self.elements.code_header()?)
    }

    /// Returns the block in whose row above code a point lies.
    pub(super) fn row_at(&self, x: f64, y: f64) -> Option<u64> {
        let style = self.elements.code_header()?;
        let places = self.layout.blocks_in(y..y.next_up());
        let mut buttons = places.filter_map(|place| self.button(&self.part(place)?, style));
        let is_at = |Button { card, area, .. }: &Button| {
            (card.left..card.right).contains(&x) && (area.top..area.bottom).contains(&y)
        };
        buttons.find(is_at).map(|button| button.block)
    }

    /// Returns the rows above code in some heights with the symbols of their buttons, or nothing
    /// without any.
    ///
    /// Every number starts with its highest byte and has 32 bits, except for the ids and the versions
    /// of blocks, which have 64. The radius of the corners of a card and the number of the rows come
    /// first. These numbers follow for each row.
    ///
    /// 1. The id and the version of its block.
    /// 2. The left, top, right and bottom edge of the card.
    /// 3. The edges of the part of the row where a touch means the button.
    /// 4. The edges of the symbol.
    ///
    /// After the length of its bytes comes the [`Drawing`](crate::drawing::Drawing) of the symbol
    /// from its top left corner, and then that of the check mark after a copy.
    fn code_rows(&self, heights: Range<f64>) -> Vec<u8> {
        let Some(style) = self.elements.code_header() else {
            return Vec::new();
        };
        let places = self.layout.blocks_in(heights);
        let buttons: Vec<_> = places
            .filter_map(|place| self.button(&self.part(place)?, style))
            .collect();
        if buttons.is_empty() {
            return Vec::new();
        }
        let radius = whole(self.elements.sizes().code_radius);
        let mut bytes = [radius, count(buttons.len())]
            .map(i32::to_be_bytes)
            .concat();
        for button in &buttons {
            bytes.extend(button.block.to_be_bytes());
            bytes.extend(button.version.to_be_bytes());
            for frame in [button.card, button.area, button.symbol] {
                for edge in [frame.left, frame.top, frame.right, frame.bottom] {
                    bytes.extend(whole(edge).to_be_bytes());
                }
            }
        }
        let side = style.symbol_side();
        let copy = copy_symbol(side).to_bytes();
        bytes.extend(count(copy.len()).to_be_bytes());
        bytes.extend(copy);
        bytes.extend(copied_symbol(side).to_bytes());
        bytes
    }

    /// Returns the block whose button a finger means, by its id and its version.
    ///
    /// The area of the button reaches above its card until it is as high as Android asks of controls,
    /// but not onto the text above. It ends where the code starts, because a touch there selects
    /// code.
    pub(super) fn button_at(&self, x: f64, y: f64) -> Option<(u64, u64)> {
        let style = self.elements.code_header()?;
        let shortest_side = SHORTEST_SIDE * self.elements.sizes().density;
        let past_top = (shortest_side - style.header.height).max(0.0);
        let mut bottom_above = f64::NEG_INFINITY;
        for place in self.layout.blocks_around(y..y + past_top, 2) {
            let Some(part) = self.part(place) else {
                continue;
            };
            if let Some(button) = self.button(&part, style) {
                let Frame {
                    left,
                    top,
                    right,
                    bottom,
                } = button.area;
                let top = top.min((top - past_top).max(bottom_above));
                if (left..right).contains(&x) && (top..bottom).contains(&y) {
                    return Some((button.block, button.version));
                }
            }
            if part.content() != PartContent::Marker {
                bottom_above = part.heights().end;
            }
        }
        None
    }
}

impl Document {
    /// Returns the code of a block with all lines that have arrived, or nothing when the document has
    /// no such block any more.
    fn code(&self, block: u64, version: u64) -> Vec<u8> {
        let code = self.shown.as_ref().and_then(|shown| {
            let place = shown.layout.block(block)?;
            shown
                .layout
                .code(block)
                .filter(|_| place.version == version)
        });
        String::from_utf16_lossy(&code.unwrap_or_default()).into_bytes()
    }
}

/// Returns the rows above code in some heights, as [`Shown::code_rows`] describes them.
unsafe extern "system" fn code_rows(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    bottom: i32,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let heights = f64::from(top)..f64::from(bottom);
                let shown = document.shown.as_ref();
                let rows = shown.map(|shown| shown.code_rows(heights));
                environment.byte_array(&rows.unwrap_or_default())
            })
        })
    }
}

/// Returns the id and the version of the block whose button is at a point, in 64 bits each, or
/// nothing without a button there.
unsafe extern "system" fn button_at(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    x: f32,
    y: f32,
) -> Reference {
    // SAFETY: As in `code_rows`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let shown = document.shown.as_ref();
                let found = shown.and_then(|shown| shown.button_at(x.into(), y.into()));
                let numbers = found.map(|(block, version)| [block, version].map(u64::to_be_bytes));
                environment.byte_array(&numbers.map_or_default(|numbers| numbers.concat()))
            })
        })
    }
}

/// Returns the code of a block as UTF-8, as [`Document::code`] describes it.
unsafe extern "system" fn code(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    block: i64,
    version: i64,
) -> Reference {
    // SAFETY: As in `code_rows`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let code = document.code(block.cast_unsigned(), version.cast_unsigned());
                environment.byte_array(&code)
            })
        })
    }
}
