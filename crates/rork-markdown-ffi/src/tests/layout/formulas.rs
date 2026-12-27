//! Tests that typeset formulas through `rmd_display_list_create` in STIX Two Math and STIX Two
//! Text, which `make math-font` downloads, for a host that adds each font at another point size
//! when the core asks for it.

use std::fs;
use std::path::Path;

use rork_markdown_layout::display_list::{LineGroup, LineGroupContents};
use rork_markdown_layout::math::TextFonts;

use crate::layout::formulas::{BoxCache, BoxKey, FormulaContent};

use super::*;

/// The file of STIX Two Math in the directory where `make math-font` downloads the fonts.
const MATH_FONT: &str = "stixfonts-v2.13b171/STIXTwoMath-Regular.otf";

/// The file of the regular face of STIX Two Text in the same directory.
const TEXT_FONT: &str = "stixfonts-v2.13b171/STIXTwoText-Regular.otf";

/// The text style of the paragraph's runs, apart from the `math` and `mathError` styles.
const TEXT_STYLE: u16 = 0;

/// The `math` text style of the formulas.
const MATH_STYLE: u16 = 1;

/// Returns the tables of a font file that `make math-font` downloads, from its table directory.
fn font_tables(file: &str) -> Vec<([u8; 4], Vec<u8>)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.build/math")
        .join(file);
    let bytes = fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "{} cannot be read, so run make math-font to download it: {error}",
            path.display()
        )
    });
    let number = |at: usize, len: usize| {
        bytes[at..at + len]
            .iter()
            .fold(0, |value, &byte| value << 8 | usize::from(byte))
    };
    (0..number(4, 2))
        .map(|index| {
            let record = 12 + 16 * index;
            let mut tag = [0; 4];
            tag.copy_from_slice(&bytes[record..record + 4]);
            let (offset, length) = (number(record + 8, 4), number(record + 12, 4));
            (tag, bytes[offset..offset + length].to_vec())
        })
        .collect()
}

/// A host with a font state that holds STIX Two Text at 10 points as font 0 and STIX Two Math
/// at 11 points as font 1, and that adds either at another size when the core asks.
struct MathHost {
    fonts: Fonts,
    tables: [Vec<([u8; 4], Vec<u8>)>; 2],
    sources: Mutex<Vec<Arc<TestSource>>>,
    asked: Mutex<Vec<(u16, f32)>>,
}

impl MathHost {
    fn new() -> Self {
        let host = Self {
            fonts: Fonts::new(),
            tables: [font_tables(TEXT_FONT), font_tables(MATH_FONT)],
            sources: Mutex::new(Vec::new()),
            asked: Mutex::new(Vec::new()),
        };
        assert_eq!(host.add(0, 10.0), Some(0));
        assert_eq!(host.add(1, 11.0), Some(1));
        host
    }

    /// Adds the font of `tables` at index `base` at `point_size`, and returns its index.
    fn add(&self, base: u16, point_size: f32) -> Option<u16> {
        let source = TestSource::new(self.tables.get(usize::from(base))?.clone());
        let (status, index) = add_at(self.fonts.state(), &source.source(), point_size);
        self.sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(source);
        (status == RMD_OK).then_some(index)
    }

    /// Returns the fonts and point sizes that the core asked for, in order.
    fn asked(&self) -> Vec<(u16, f32)> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Returns formulas over `list` that set their text in font 0, take the math font 1 and ask
    /// this host for fonts at other sizes, or ask nobody when `sized` is false.
    fn formulas(&self, list: &[RmdFormula], sized: bool) -> RmdFormulas {
        RmdFormulas {
            formulas: list.as_ptr(),
            formula_count: list.len(),
            math_font: 1,
            text_fonts: RmdTextFonts {
                regular: 0,
                bold: 0,
                italic: 0,
                bold_italic: 0,
                sans_serif: 0,
                monospace: 0,
            },
            style: MATH_STYLE,
            error_style: 2,
            rule_color: 3,
            context: ptr::from_ref(self).cast_mut().cast(),
            sized_font: sized.then_some(sized_font),
        }
    }

    /// Lays out `text` in one run of font 0 with `formulas` at an infinite width and returns its
    /// line groups, or the status of a layout that failed.
    fn layout(
        &self,
        text: &str,
        formulas: Option<&RmdFormulas>,
    ) -> Result<Vec<LineGroupContents>, RmdStatus> {
        self.layout_objects(text, (formulas, &[]), &STYLE)
    }

    /// Lays out `text` as [`Self::layout`] does, with `style`.
    fn layout_with_style(
        &self,
        text: &str,
        formulas: Option<&RmdFormulas>,
        style: &RmdParagraphStyle,
    ) -> Result<Vec<LineGroupContents>, RmdStatus> {
        self.layout_objects(text, (formulas, &[]), style)
    }

    /// Lays out `text` as [`Self::layout`] does, with attachments and with `style`.
    fn layout_objects(
        &self,
        text: &str,
        objects: (Option<&RmdFormulas>, &[RmdAttachment]),
        style: &RmdParagraphStyle,
    ) -> Result<Vec<LineGroupContents>, RmdStatus> {
        let runs = [run(
            0..u32::try_from(text.len()).unwrap_or(0),
            0,
            TEXT_STYLE,
        )];
        let runs = if text.is_empty() { &[][..] } else { &runs };
        let (status, display_list) = create_with_objects(
            self.fonts.state(),
            text.as_bytes(),
            runs,
            objects,
            Some(style),
        );
        if status != RMD_OK {
            assert!(display_list.is_null());
            return Err(status);
        }
        Ok(take_line_groups(display_list)
            .iter()
            .map(|bytes| LineGroup::new(bytes).map(|group| group.to_contents()))
            .collect::<Result<_, _>>()
            .unwrap_or_else(|error| panic!("the core wrote a line group that reads as {error}")))
    }

    /// Lays out `text` as [`Self::layout`] does and returns the identities of the formulas that
    /// show their source.
    fn shown_as_source(&self, text: &str, formulas: &RmdFormulas) -> Vec<u32> {
        let runs = [run(
            0..u32::try_from(text.len()).unwrap_or(0),
            0,
            TEXT_STYLE,
        )];
        let runs = if text.is_empty() { &[][..] } else { &runs };
        let (status, mut display_list) = create_with_objects(
            self.fonts.state(),
            text.as_bytes(),
            runs,
            (Some(formulas), &[]),
            Some(&STYLE),
        );
        assert_eq!(status, RMD_OK);
        // SAFETY: The display list came from `rmd_display_list_create` and has not been freed.
        let listed = unsafe { display_list.as_ref() };
        let mut count = MaybeUninit::new(usize::MAX);
        // SAFETY: A capacity of 0 lets the array be null, and `count` is writable.
        let status = unsafe {
            rmd_display_list_formulas_shown_as_source(listed, ptr::null_mut(), 0, Some(&mut count))
        };
        assert_eq!(status, RMD_OK);
        // SAFETY: The call returned `RMD_OK`, so it wrote the count.
        let mut identities = vec![0; unsafe { count.assume_init() }];
        // SAFETY: `identities` holds as many writable values as its length says.
        let status = unsafe {
            rmd_display_list_formulas_shown_as_source(
                listed,
                identities.as_mut_ptr(),
                identities.len(),
                Some(&mut count),
            )
        };
        assert_eq!(status, RMD_OK);
        // SAFETY: The display list came from `rmd_display_list_create`, and nothing uses it after
        // this call.
        let status = unsafe { rmd_display_list_free(Some(&mut display_list)) };
        assert_eq!(status, RMD_OK);
        identities
    }
}

impl Drop for MathHost {
    fn drop(&mut self) {
        let state = mem::replace(&mut self.fonts, Fonts::new());
        drop(state);
        if !thread::panicking() {
            for source in self
                .sources
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
            {
                assert_eq!(source.contexts_released(), 1);
            }
        }
    }
}

unsafe extern "C" fn sized_font(
    context: *mut c_void,
    font: u16,
    point_size: f32,
    out_font: *mut u16,
) -> bool {
    // SAFETY: The context is a `MathHost` that outlives every layout it passes it to.
    let host = unsafe { &*context.cast_const().cast::<MathHost>() };
    host.asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((font, point_size));
    let Some(index) = host.add(font, point_size) else {
        return false;
    };
    // SAFETY: The core passes a valid `uint16_t` for the answer.
    unsafe { out_font.write(index) };
    true
}

/// Calls `rmd_font_state_add_font` at `point_size`, without variations or features and with the
/// identity matrix.
fn add_at(
    state: Option<&RmdFontState>,
    source: &RmdFontSource,
    point_size: f32,
) -> (RmdStatus, u16) {
    let mut index = MaybeUninit::new(u16::MAX);
    // SAFETY: The source's callbacks keep the promises of `RmdFontSource`, and the null arrays
    // have counts of 0.
    let status = unsafe {
        rmd_font_state_add_font(
            state,
            Some(source),
            point_size,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0,
            IDENTITY,
            ptr::null(),
            0,
            false,
            None,
            Some(&mut index),
        )
    };
    // SAFETY: `rmd_font_state_add_font` writes its output before anything else.
    (status, unsafe { index.assume_init() })
}

/// Returns an inline formula over `range` of the text with the identity `identity`.
fn inline(range: Range<usize>, identity: u32, closed: bool) -> RmdFormula {
    RmdFormula {
        start: u32::try_from(range.start).unwrap_or(u32::MAX),
        end: u32::try_from(range.end).unwrap_or(u32::MAX),
        identity,
        closed,
        display: false,
        shows_source: false,
    }
}

/// Returns a display formula over all of `text` with the identity `identity`.
fn display(text: &str, identity: u32) -> RmdFormula {
    RmdFormula {
        display: true,
        ..inline(0..text.len(), identity, true)
    }
}

#[test]
#[cfg_attr(
    miri,
    ignore = "reads STIX Two from the disk, which Miri's isolation forbids"
)]
fn an_inline_formula_lays_out_as_pieces_and_asks_for_each_size_once() {
    let _exclusive = exclusive();
    let host = MathHost::new();
    let text = "a \u{2066}x^2+y\u{2069} b";
    let list = [inline(2..text.len() - 2, 40, true)];
    let formulas = host.formulas(&list, true);
    let groups = host.layout(text, Some(&formulas)).unwrap_or_default();
    let contents = &groups[0];
    let inline_boxes: Vec<_> = contents
        .inline_boxes
        .iter()
        .map(|inline_box| {
            (
                inline_box.object_id,
                inline_box.text_start,
                inline_box.text_length,
            )
        })
        .collect();
    assert_eq!(inline_boxes, [(40, 2, 5), (40, 7, 2)]);
    let fonts: Vec<_> = contents
        .runs
        .iter()
        .map(|run| (run.font, run.style))
        .collect();
    assert_eq!(
        fonts,
        [
            (0, TEXT_STYLE),
            (1, MATH_STYLE),
            (2, MATH_STYLE),
            (1, MATH_STYLE),
            (0, TEXT_STYLE)
        ]
    );
    let script = f32::from(70_u8) / 100.0 * 11.0;
    assert_eq!(host.asked(), [(1, script)]);
    assert_eq!(host.layout(text, Some(&formulas)), Ok(groups));
    assert_eq!(host.asked().len(), 1);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "reads STIX Two from the disk, which Miri's isolation forbids"
)]
fn a_display_formula_after_other_text_shares_its_line_or_takes_the_next() {
    let _exclusive = exclusive();
    let host = MathHost::new();
    let sum = r"\sum_{k=1}^{n} k = \frac{n(n+1)}{2}";
    let tab_stops = [RmdTabStop {
        location: 20.0,
        alignment: RMD_TAB_ALIGNMENT_LEFT,
    }];
    let layout = |content: &str, display: bool, width: f64| {
        let text = format!("1.\t\u{2066}{content}\u{2069}");
        let list = [RmdFormula {
            display,
            ..inline(3..text.len(), 7, true)
        }];
        let formulas = host.formulas(&list, true);
        let style = RmdParagraphStyle {
            width,
            head_indent: 20.0,
            tab_stops: tab_stops.as_ptr(),
            tab_stop_count: tab_stops.len(),
            ..STYLE
        };
        let groups = host
            .layout_with_style(&text, Some(&formulas), &style)
            .unwrap_or_default();
        let lines = groups.iter().map(|group| group.lines.len()).sum::<usize>();
        let inline_boxes: Vec<_> = groups
            .iter()
            .flat_map(|group| group.inline_boxes.iter().copied())
            .collect();
        (lines, inline_boxes, host.shown_as_source(&text, &formulas))
    };
    let (lines, inline, _) = layout(sum, false, 1000.0);
    assert_eq!((lines, inline.len()), (1, 2));
    let (lines, inline_boxes, shown_as_source) = layout(sum, true, 1000.0);
    assert_eq!((lines, inline_boxes.len()), (1, 1));
    assert_eq!(shown_as_source, [0; 0]);
    let display = &inline_boxes[0];
    assert!(display.height > inline[0].height + 5.0, "{display:?}");
    let width = f64::from(display.right - display.left);
    let (lines, inline_boxes, _) = layout(sum, true, 20.0 + width);
    assert_eq!((lines, inline_boxes.len()), (1, 1));
    assert!(!inline_boxes[0].scrolls, "{inline_boxes:?}");
    let (lines, inline_boxes, _) = layout(sum, true, 19.0 + width);
    assert_eq!((lines, inline_boxes.len()), (2, 1));
    assert!(inline_boxes[0].scrolls, "{inline_boxes:?}");
    let (_, inline_boxes, shown_as_source) = layout(r"x = 1 \tag{2}", true, 1000.0);
    assert_eq!((inline_boxes.len(), shown_as_source), (0, vec![7]));
}

#[test]
#[cfg_attr(
    miri,
    ignore = "reads STIX Two from the disk, which Miri's isolation forbids"
)]
fn attachments_lie_around_a_formula_and_never_inside_it() {
    let _exclusive = exclusive();
    let host = MathHost::new();
    let text = "\u{FFFC}\u{2066}x\u{FFFC}\u{2069}\u{FFFC}";
    let attachment = |start, identity| RmdAttachment {
        start,
        identity,
        width: 20.0,
        height: 15.0,
        depth: 0.0,
    };
    let formula = inline(3..13, 40, true);
    let source = RmdFormula {
        shows_source: true,
        ..formula
    };
    for (formula, expected) in [(formula, &[1, 40, 2][..]), (source, &[1, 2])] {
        let list = [formula];
        let formulas = host.formulas(&list, true);
        let around = [attachment(0, 1), attachment(13, 2)];
        let groups = host
            .layout_objects(text, (Some(&formulas), &around), &STYLE)
            .unwrap_or_default();
        let identities: Vec<_> = groups[0]
            .inline_boxes
            .iter()
            .map(|inline_box| inline_box.object_id)
            .collect();
        assert_eq!(identities, expected);
        assert_eq!(
            host.layout_objects(text, (Some(&formulas), &[attachment(7, 1)]), &STYLE),
            Err(RMD_INVALID_ARGUMENT)
        );
    }
    let list = [display("x", 40)];
    let formulas = host.formulas(&list, true);
    assert_eq!(
        host.layout_objects("x", (Some(&formulas), &[attachment(1, 1)]), &STYLE),
        Err(RMD_INVALID_ARGUMENT)
    );
}

#[test]
#[cfg_attr(
    miri,
    ignore = "reads STIX Two from the disk, which Miri's isolation forbids"
)]
fn a_tag_typesets_except_on_a_row_of_a_matrix() {
    let _exclusive = exclusive();
    let host = MathHost::new();
    let wide = RmdParagraphStyle {
        width: 300.0,
        ..STYLE
    };
    for tagged in ["x=1 \\tag{1}", "\\begin{gather} x=1 \\tag{1} \\end{gather}"] {
        let list = [display(tagged, 7)];
        let formulas = host.formulas(&list, true);
        let typeset = host.layout_with_style(tagged, Some(&formulas), &wide);
        let typeset = typeset.unwrap_or_default();
        let [inline_box] = typeset[0].inline_boxes.as_slice() else {
            panic!("{} inline boxes", typeset[0].inline_boxes.len());
        };
        assert_eq!(inline_box.right, 300.0);
        assert_eq!(host.shown_as_source(tagged, &formulas), []);
        assert!(typeset[0].runs.iter().all(|run| run.style == MATH_STYLE));
    }
    let row_tagged = "\\begin{matrix} x=1 \\tag{1} \\end{matrix}";
    let list = [display(row_tagged, 7)];
    let narrow = RmdParagraphStyle {
        width: 20.0,
        ..STYLE
    };
    let source = host.layout_with_style(row_tagged, Some(&host.formulas(&list, true)), &narrow);
    assert_eq!(source, host.layout_with_style(row_tagged, None, &narrow));
    assert_eq!(
        host.shown_as_source(row_tagged, &host.formulas(&list, true)),
        [7]
    );
    let negative = RmdParagraphStyle {
        width: -1.0,
        ..STYLE
    };
    assert_eq!(
        host.layout_with_style(row_tagged, Some(&host.formulas(&list, true)), &negative),
        Err(RMD_INVALID_ARGUMENT)
    );
    let source = source.unwrap_or_default();
    assert_eq!(source[0].inline_boxes, []);
    let glyphs: u32 = source[0].runs.iter().map(|run| run.glyph_count).sum();
    assert_eq!(glyphs, 39);
    assert!(source[0].runs.iter().all(|run| run.style == TEXT_STYLE));
}

#[test]
#[cfg_attr(
    miri,
    ignore = "reads STIX Two from the disk, which Miri's isolation forbids"
)]
fn a_formula_whose_size_the_host_does_not_give_shows_its_source() {
    let _exclusive = exclusive();
    let host = MathHost::new();
    let text = "\u{2066}x^2\u{2069} \u{2066}y\u{2069}";
    let list = [inline(0..9, 0, true), inline(10..text.len(), 20, true)];
    let groups = host.layout(text, Some(&host.formulas(&list, false)));
    let groups = groups.unwrap_or_default();
    let inline_boxes: Vec<_> = groups[0]
        .inline_boxes
        .iter()
        .map(|inline_box| inline_box.object_id)
        .collect();
    assert_eq!(inline_boxes, [20]);
    assert_eq!(groups[0].runs[0].style, TEXT_STYLE);
    assert_eq!(host.asked(), []);
    assert_eq!(
        host.shown_as_source(text, &host.formulas(&list, false)),
        [0]
    );
}

#[test]
#[cfg_attr(
    miri,
    ignore = "reads STIX Two from the disk, which Miri's isolation forbids"
)]
fn a_streaming_formula_that_the_host_marks_keeps_showing_its_source() {
    let _exclusive = exclusive();
    let host = MathHost::new();
    let open = |text: &str| RmdFormula {
        closed: false,
        ..display(text, 4)
    };
    let nested = format!("{}x", "{".repeat(33));
    let list = [open(&nested)];
    assert_eq!(
        host.shown_as_source(&nested, &host.formulas(&list, true)),
        [4]
    );
    let list = [open("")];
    assert_eq!(host.shown_as_source("", &host.formulas(&list, true)), []);
    let text = "x^2";
    let list = [open(text)];
    assert_eq!(host.shown_as_source(text, &host.formulas(&list, true)), []);
    let marked = [RmdFormula {
        shows_source: true,
        ..open(text)
    }];
    assert_eq!(
        host.shown_as_source(text, &host.formulas(&marked, true)),
        [4]
    );
    assert_eq!(
        host.layout(text, Some(&host.formulas(&marked, true))),
        host.layout(text, None)
    );
}

#[test]
#[cfg_attr(
    miri,
    ignore = "reads STIX Two from the disk, which Miri's isolation forbids"
)]
fn formulas_that_do_not_match_their_text_or_fonts_are_rejected() {
    let _exclusive = exclusive();
    let host = MathHost::new();
    let text = "a \u{2066}x\u{2069}\u{2066}y\u{2069}";
    let first = inline(2..9, 2, true);
    let second = inline(9..16, 9, true);
    assert!(
        host.layout(text, Some(&host.formulas(&[first, second], true)))
            .is_ok()
    );
    for list in [
        vec![second, first],
        vec![inline(2..12, 2, true), second],
        vec![inline(0..9, 0, true)],
        vec![inline(2..8, 2, true)],
        vec![inline(2..9, 2, false)],
        vec![inline(2..20, 2, true)],
        vec![
            RmdFormula {
                display: true,
                ..inline(0..2, 0, true)
            },
            first,
        ],
    ] {
        let formulas = host.formulas(&list, true);
        assert_eq!(
            host.layout(text, Some(&formulas)),
            Err(RMD_INVALID_ARGUMENT)
        );
    }
    let only_first = [first];
    let mut formulas = host.formulas(&only_first, true);
    formulas.math_font = 0;
    assert_eq!(
        host.layout(text, Some(&formulas)),
        Err(RMD_INVALID_ARGUMENT)
    );
    formulas.math_font = 2;
    assert_eq!(
        host.layout(text, Some(&formulas)),
        Err(RMD_INVALID_ARGUMENT)
    );
    let mut formulas = host.formulas(&only_first, true);
    formulas.formulas = ptr::null();
    assert_eq!(
        host.layout(text, Some(&formulas)),
        Err(RMD_INVALID_ARGUMENT)
    );
    formulas.formula_count = 0;
    assert!(host.layout(text, Some(&formulas)).is_ok());
    let empty = [RmdFormula {
        closed: false,
        ..display("", 0)
    }];
    assert_eq!(
        host.layout("", Some(&host.formulas(&empty, true))),
        Ok(Vec::new())
    );
}

/// Returns the key of an inline formula whose content is `content` in fonts 0.
fn key(content: &str) -> BoxKey {
    BoxKey {
        content: content.to_owned(),
        display: false,
        math_font: 0,
        text_fonts: TextFonts::default(),
        provider: 0,
        language: None,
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
