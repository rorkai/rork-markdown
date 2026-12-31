//! The views of an app that show code in place of the built-in blocks.

use std::ops::Range;

use rork_markdown_core::RecordKind;
use rork_markdown_layout::document::{CodeEvent, NewCode};
use rork_markdown_layout::element_layout::ElementLayouts;

use super::{Document, Shown, count, with_document};
use crate::call;
use crate::drawing::{Frame, whole};
use crate::elements::Elements;
use crate::jni::{NativeMethod, RawEnvironment, Reference};

/// Returns the functions that `CoreLibrary` declares for the views of an app.
pub fn functions() -> [NativeMethod; 8] {
    [
        NativeMethod::new(
            c"documentSetCodeViews",
            c"(JZ)V",
            set_code_views as *const _,
        ),
        NativeMethod::new(
            c"documentCodeViewsOnScreen",
            c"(J)[B",
            code_views_on_screen as *const _,
        ),
        NativeMethod::new(c"documentCodeViews", c"(JII)[B", code_views as *const _),
        NativeMethod::new(c"documentCodeView", c"(JJ)[B", code_view as *const _),
        NativeMethod::new(c"documentCodeLanguage", c"(JJ)[B", language as *const _),
        NativeMethod::new(c"documentNewCode", c"(JJZ)[B", new_code as *const _),
        NativeMethod::new(
            c"documentSetViewHeights",
            c"(J[I)V",
            set_view_heights as *const _,
        ),
        NativeMethod::new(
            c"documentLacksViewHeights",
            c"(J)Z",
            lacks_view_heights as *const _,
        ),
    ]
}

/// A block of code that the app draws.
pub(super) struct ViewPlace {
    id: u64,
    version: u64,
    /// The number of the view, which is another one once the view has to show other code.
    serial: u64,
    /// The edges of the view, or of the built-in block until the view has a height.
    pub(super) frame: Frame,
    /// Whether the view has no height at this width yet.
    needs_height: bool,
}

impl ViewPlace {
    /// Adds the place to some bytes, where every number starts with its highest byte.
    ///
    /// The id and the version of the block and the number of the view have 64 bits each. The left,
    /// top, right and bottom edge follow in whole pixels with 32 bits each, and last whether the view
    /// has to be measured at this width, which is 0 or 1 in 32 bits.
    fn write(&self, bytes: &mut Vec<u8>) {
        for number in [self.id, self.version, self.serial] {
            bytes.extend(number.to_be_bytes());
        }
        let Frame {
            left,
            top,
            right,
            bottom,
        } = self.frame;
        for edge in [left, top, right, bottom] {
            bytes.extend(whole(edge).to_be_bytes());
        }
        bytes.extend(i32::from(self.needs_height).to_be_bytes());
    }
}

impl Document {
    /// Asks the app again which code it draws with views of its own, or shows all code in the
    /// built-in blocks.
    fn set_code_views(&mut self, has_code_views: bool) {
        self.has_code_views = has_code_views;
        if let Some(shown) = &mut self.shown {
            shown.elements.set_code_views(has_code_views);
            let mut elements = ElementLayouts::new(&mut shown.elements);
            let change = shown.layout.code_views_changed(&mut elements);
            shown.follow(change);
        }
    }

    /// Returns the blocks of code that the app draws in some heights, or on the screen for `None`, from
    /// top to bottom.
    ///
    /// Their count comes first in 32 bits, and then each of them as [`ViewPlace::write`] describes.
    fn code_views(&self, heights: Option<Range<f64>>) -> Vec<u8> {
        let mut bytes = 0_i32.to_be_bytes().to_vec();
        if let Some(shown) = self.shown.as_ref().filter(|_| self.has_code_views) {
            let views = shown.views_in(heights.unwrap_or_else(|| shown.visible_area()));
            for view in &views {
                view.write(&mut bytes);
            }
            bytes[..4].copy_from_slice(&count(views.len()).to_be_bytes());
        }
        bytes
    }

    /// Returns one of the blocks as [`ViewPlace::write`] describes, or nothing when the app does not
    /// draw it any longer.
    fn code_view(&self, block: u64) -> Vec<u8> {
        let shown = self.shown.as_ref().filter(|_| self.has_code_views);
        let mut bytes = Vec::new();
        if let Some(place) = shown.and_then(|shown| shown.view_place(block)) {
            place.write(&mut bytes);
        }
        bytes
    }

    /// Returns the word that names the language of a block of code as UTF-8, or nothing without one.
    fn code_language(&self, block: u64) -> &[u8] {
        let shown = self.shown.as_ref();
        let first = shown.and_then(|shown| shown.layout.elements_of(block).first());
        let language = first.and_then(|first| first.code_language());
        language.unwrap_or_default().as_bytes()
    }

    /// Returns the code that the live view of a block lacks, or nothing when it has all of it.
    ///
    /// The first byte is 0 when the code replaces what the view has, and 1 when the code follows it.
    /// The code comes after that as UTF-8. `is_new_view` says that the view has none yet.
    fn new_code(&mut self, block: u64, is_new_view: bool) -> Vec<u8> {
        let shown = self.shown.as_mut();
        let Some(code) = shown.and_then(|shown| shown.layout.new_code(block, is_new_view)) else {
            return Vec::new();
        };
        let (kind, code) = match code {
            NewCode::Whole(code) => (0, code),
            NewCode::Added(code) => (1, code),
        };
        [&[kind], String::from_utf16_lossy(&code).as_bytes()].concat()
    }

    /// Gives the views of the app the heights that they asked for, and shows them from then on.
    ///
    /// Each block has three numbers, which are the upper and the lower 32 bits of its id and the
    /// height in pixels.
    fn set_view_heights(&mut self, numbers: &[i32]) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let (blocks, _) = numbers.as_chunks::<3>();
        let heights: Vec<_> = blocks
            .iter()
            .map(|&[upper, lower, height]| {
                let id = u64::from(upper.cast_unsigned()) << 32 | u64::from(lower.cast_unsigned());
                (id, f64::from(height))
            })
            .collect();
        let mut elements = ElementLayouts::new(&mut shown.elements);
        for &(id, _) in &heights {
            let place = shown.layout.card_place(id, &mut elements);
            if let Some(serial) = place.and_then(|place| place.view) {
                let _ = shown.layout.view_is_ready(id, serial);
            }
        }
        let change = shown.layout.set_view_heights(&heights, &mut elements);
        shown.follow(change);
    }

    /// Returns whether the height of the document is an estimate because a view of the app has none
    /// yet at this width.
    ///
    /// A view far from the screen gets its height once the reader comes closer.
    fn lacks_view_heights(&self) -> bool {
        let shown = self.shown.as_ref().filter(|_| self.has_code_views);
        shown.is_some_and(|shown| {
            let views = shown.views_in(f64::NEG_INFINITY..f64::INFINITY);
            views.iter().any(|view| view.needs_height)
        })
    }
}

impl Shown {
    /// Asks for new heights of the live views whose code changed.
    pub(super) fn measure_changed_views(&mut self, events: &[CodeEvent]) {
        let changed = events.iter().filter_map(|event| match event {
            CodeEvent::CodeChanged { block, .. } => Some(*block),
            _ => None,
        });
        let changed: Vec<_> = changed.collect();
        if changed.is_empty() {
            return;
        }
        let mut elements = ElementLayouts::new(&mut self.elements);
        let change = self.layout.measure_views_again(&changed, &mut elements);
        self.follow(change);
    }

    fn views_in(&self, heights: Range<f64>) -> Vec<ViewPlace> {
        let mut elements = self.elements.clone();
        let blocks = self.layout.blocks_in(heights);
        let code = blocks.filter(|block| block.kind == Some(RecordKind::Code));
        code.filter_map(|block| self.view_place_with(block.id, &mut elements))
            .collect()
    }

    /// Returns where the view of a block lies, or `None` when the app does not draw the block.
    pub(super) fn view_place(&self, block: u64) -> Option<ViewPlace> {
        self.view_place_with(block, &mut self.elements.clone())
    }

    fn view_place_with(&self, block: u64, elements: &mut Elements) -> Option<ViewPlace> {
        let place = self.layout.block(block)?;
        let card = self
            .layout
            .card_place(block, &mut ElementLayouts::new(elements))?;
        Some(ViewPlace {
            id: block,
            version: place.version,
            serial: card.view?,
            frame: Frame {
                left: card.columns.start,
                top: place.top - place.top_padding,
                right: card.columns.end,
                bottom: place.top + place.height + place.bottom_padding,
            },
            needs_height: card.needs_height,
        })
    }
}

unsafe extern "system" fn set_code_views(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    has_code_views: bool,
) {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.set_code_views(has_code_views);
                Ok(())
            })
        });
    }
}

/// Returns the views on the screen, as [`Document::code_views`] describes them.
unsafe extern "system" fn code_views_on_screen(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> Reference {
    // SAFETY: As in `set_code_views`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(&document.code_views(None))
            })
        })
    }
}

/// Returns the views in some heights, as [`Document::code_views`] describes them.
unsafe extern "system" fn code_views(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    bottom: i32,
) -> Reference {
    // SAFETY: As in `set_code_views`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let heights = f64::from(top)..f64::from(bottom);
                environment.byte_array(&document.code_views(Some(heights)))
            })
        })
    }
}

/// Returns the view of a block, as [`Document::code_view`] describes it.
unsafe extern "system" fn code_view(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    block: i64,
) -> Reference {
    // SAFETY: As in `set_code_views`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(&document.code_view(block.cast_unsigned()))
            })
        })
    }
}

/// Returns the language of a block, as [`Document::code_language`] describes it.
unsafe extern "system" fn language(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    block: i64,
) -> Reference {
    // SAFETY: As in `set_code_views`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(document.code_language(block.cast_unsigned()))
            })
        })
    }
}

/// Returns the code that a view lacks, as [`Document::new_code`] describes it.
unsafe extern "system" fn new_code(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    block: i64,
    is_new_view: bool,
) -> Reference {
    // SAFETY: As in `set_code_views`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(&document.new_code(block.cast_unsigned(), is_new_view))
            })
        })
    }
}

/// Takes the heights of some views, as [`Document::set_view_heights`] describes them.
unsafe extern "system" fn set_view_heights(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    heights: Reference,
) {
    // SAFETY: As in `set_code_views`.
    unsafe {
        call(environment, |environment| {
            let heights = environment.integers(heights)?;
            with_document(document, |document| {
                document.set_view_heights(&heights);
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn lacks_view_heights(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> bool {
    // SAFETY: As in `set_code_views`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(document.lacks_view_heights()))
        })
    }
}
