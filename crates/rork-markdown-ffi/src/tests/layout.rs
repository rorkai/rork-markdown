//! Tests that lay out paragraphs through the layout exports, with a font source whose callbacks
//! count every table and context that the core gives back.

use std::ffi::c_void;
use std::ops::Range;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use rork_markdown_layout::display_list::{HEADER_LENGTH, LINE_LENGTH, RUN_LENGTH};
use rork_markdown_layout::typesetter::Typesetter;

use super::*;

mod block_text;
mod formulas;
mod fragment;
pub(super) mod row;

/// A paragraph style without a width, so that lines end only where the text ends a line, and
/// without indents or tab stops.
const STYLE: RmdParagraphStyle = RmdParagraphStyle {
    width: f64::INFINITY,
    direction: RMD_WRITING_DIRECTION_NATURAL,
    first_line_head_indent: 0.0,
    head_indent: 0.0,
    tail_indent: 0.0,
    tab_stops: ptr::null(),
    tab_stop_count: 0,
    default_tab_interval: 0.0,
    minimum_line_height: 0.0,
    line_spacing: 0.0,
    paragraph_spacing_before: 0.0,
    paragraph_spacing: 0.0,
    language: ptr::null(),
    language_len: 0,
};

/// A tab stop with an alignment that no `RMD_TAB_ALIGNMENT` value names.
static UNKNOWN_ALIGNMENT: RmdTabStop = RmdTabStop {
    location: 28.0,
    alignment: 2,
};

/// A tab stop whose location is not a number.
static NOWHERE: RmdTabStop = RmdTabStop {
    location: f64::NAN,
    alignment: RMD_TAB_ALIGNMENT_NATURAL,
};

/// The matrix that leaves a font's glyphs as they are.
const IDENTITY: RmdFontMatrix = RmdFontMatrix {
    a: 1.0,
    b: 0.0,
    c: 0.0,
    d: 1.0,
};

/// Returns the tables of a font with 1,000 units to the em, in which the space and each lowercase
/// Latin letter have a glyph of their own that is 500 units wide.
fn tables() -> Vec<([u8; 4], Vec<u8>)> {
    tables_mapping(&[[0x20, 0x20, 1], [0x61, 0x7A, 2]])
}

/// Returns the tables of a font with 1,000 units to the em and 28 glyphs that are 500 units
/// wide, whose character map holds `groups` of a first character, a last character and the glyph
/// of the first.
fn tables_mapping(groups: &[[u32; 3]]) -> Vec<([u8; 4], Vec<u8>)> {
    const GLYPHS: u16 = 28;
    let mut cmap = Vec::new();
    for value in [0_u16, 1, 3, 10] {
        cmap.extend(value.to_be_bytes());
    }
    cmap.extend(12_u32.to_be_bytes());
    for value in [12_u16, 0] {
        cmap.extend(value.to_be_bytes());
    }
    let count = u32::try_from(groups.len()).unwrap_or(0);
    for value in [16 + 12 * count, 0, count]
        .into_iter()
        .chain(groups.iter().flatten().copied())
    {
        cmap.extend(u32::to_be_bytes(value));
    }
    let mut head = vec![0; 54];
    head[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
    let mut hhea = vec![0; 36];
    hhea[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800_i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-200_i16).to_be_bytes());
    hhea[34..36].copy_from_slice(&GLYPHS.to_be_bytes());
    let hmtx = (0..GLYPHS)
        .flat_map(|_| [500_u16.to_be_bytes(), 0_u16.to_be_bytes()])
        .flatten()
        .collect();
    let mut maxp = 0x0000_5000_u32.to_be_bytes().to_vec();
    maxp.extend(GLYPHS.to_be_bytes());
    vec![
        (*b"cmap", cmap),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"maxp", maxp),
    ]
}

/// The host side of a font source, which serves a font's tables and counts what the core gives
/// back.
///
/// The core gets the source as an `Arc` pointer, and each table's owner is one more strong count
/// of it, so Miri reports a table or a context that the core never gives back as a leak.
struct TestSource {
    tables: Vec<([u8; 4], Vec<u8>)>,
    tables_given: AtomicUsize,
    tables_released: AtomicUsize,
    contexts_released: AtomicUsize,
    tables_held_at_context_release: AtomicUsize,
}

impl TestSource {
    fn new(tables: Vec<([u8; 4], Vec<u8>)>) -> Arc<Self> {
        Arc::new(Self {
            tables,
            tables_given: AtomicUsize::new(0),
            tables_released: AtomicUsize::new(0),
            contexts_released: AtomicUsize::new(0),
            tables_held_at_context_release: AtomicUsize::new(0),
        })
    }

    /// Returns a source whose context is a new strong count of `self`.
    fn source(self: &Arc<Self>) -> RmdFontSource {
        RmdFontSource {
            context: Arc::into_raw(Arc::clone(self)).cast_mut().cast(),
            copy_table: Some(copy_table),
            copy_outline: None,
            release_owner: Some(release_owner),
            release_context: Some(release_context),
        }
    }

    /// Returns how many contexts the core has released, after checking that it released each
    /// table it got and released every table before its context.
    fn contexts_released(&self) -> usize {
        assert_eq!(
            self.tables_released.load(Ordering::SeqCst),
            self.tables_given.load(Ordering::SeqCst)
        );
        assert_eq!(
            self.tables_held_at_context_release.load(Ordering::SeqCst),
            0
        );
        self.contexts_released.load(Ordering::SeqCst)
    }
}

unsafe extern "C" fn copy_table(context: *mut c_void, tag: u32, out_table: *mut RmdFontTable) {
    let context = context.cast_const().cast::<TestSource>();
    // SAFETY: The context is a strong count of a `TestSource` that the core holds until it calls
    // `release_context`.
    let source = unsafe { &*context };
    let Some((_, bytes)) = source
        .tables
        .iter()
        .find(|(name, _)| *name == tag.to_be_bytes())
    else {
        return;
    };
    source.tables_given.fetch_add(1, Ordering::SeqCst);
    // SAFETY: As above. The new strong count becomes the table's owner, which keeps the bytes.
    unsafe { Arc::increment_strong_count(context) };
    let table = RmdFontTable {
        bytes: bytes.as_ptr(),
        len: bytes.len(),
        owner: context.cast_mut().cast(),
    };
    // SAFETY: The core passes valid storage for a table.
    unsafe { out_table.write(table) };
}

/// The outline that [`copy_outline`] gives each glyph, a rectangle of 100 to 200 units right of the
/// origin and from 300 units below the baseline to 500 units above it, with a curve on its right
/// side that reaches 225 units.
const OUTLINE: [RmdPathElement; 5] = [
    step(
        RMD_PATH_ELEMENT_MOVE_TO_POINT,
        [100.0, -300.0, 0.0, 0.0, 0.0, 0.0],
    ),
    step(
        RMD_PATH_ELEMENT_ADD_LINE_TO_POINT,
        [200.0, -300.0, 0.0, 0.0, 0.0, 0.0],
    ),
    step(
        RMD_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT,
        [250.0, 100.0, 200.0, 500.0, 0.0, 0.0],
    ),
    step(
        RMD_PATH_ELEMENT_ADD_LINE_TO_POINT,
        [100.0, 500.0, 0.0, 0.0, 0.0, 0.0],
    ),
    step(RMD_PATH_ELEMENT_CLOSE_SUBPATH, [f32::NAN; 6]),
];

const fn step(kind: RmdPathElementKind, points: [f32; 6]) -> RmdPathElement {
    RmdPathElement { points, kind }
}

unsafe extern "C" fn copy_outline(context: *mut c_void, glyph: u16, out_outline: *mut RmdOutline) {
    let context = context.cast_const().cast::<TestSource>();
    if glyph == 0 {
        return;
    }
    // SAFETY: The context is a strong count of a `TestSource` that the core holds until it calls
    // `release_context`. The new strong count becomes the outline's owner.
    unsafe {
        (*context).tables_given.fetch_add(1, Ordering::SeqCst);
        Arc::increment_strong_count(context);
    }
    let outline = RmdOutline {
        elements: OUTLINE.as_ptr(),
        count: OUTLINE.len(),
        owner: context.cast_mut().cast(),
    };
    // SAFETY: The core passes valid storage for an outline.
    unsafe { out_outline.write(outline) };
}

unsafe extern "C" fn release_owner(owner: *mut c_void) {
    // SAFETY: Each owner is a strong count that `copy_table` or `copy_outline` added, which the core
    // releases once.
    let source = unsafe { Arc::from_raw(owner.cast_const().cast::<TestSource>()) };
    source.tables_released.fetch_add(1, Ordering::SeqCst);
}

unsafe extern "C" fn release_context(context: *mut c_void) {
    // SAFETY: The context is the strong count that `TestSource::source` gave, which the core
    // releases once.
    let source = unsafe { Arc::from_raw(context.cast_const().cast::<TestSource>()) };
    let held =
        source.tables_given.load(Ordering::SeqCst) - source.tables_released.load(Ordering::SeqCst);
    source
        .tables_held_at_context_release
        .fetch_max(held, Ordering::SeqCst);
    source.contexts_released.fetch_add(1, Ordering::SeqCst);
}

/// A font state from `rmd_font_state_create`, which is freed when it is dropped.
struct Fonts {
    state: *mut RmdFontState,
}

// SAFETY: Every call that takes a font state, except the free call, may run on any thread at the
// same time as others, and only `drop` frees it.
unsafe impl Sync for Fonts {}

impl Fonts {
    fn new() -> Self {
        let mut state = MaybeUninit::new(ptr::dangling_mut());
        // SAFETY: `state` is aligned storage for a pointer.
        assert_eq!(unsafe { rmd_font_state_create(Some(&mut state)) }, RMD_OK);
        Self {
            // SAFETY: `rmd_font_state_create` writes its output before anything else.
            state: unsafe { state.assume_init() },
        }
    }

    fn state(&self) -> Option<&RmdFontState> {
        // SAFETY: The pointer is null or came from `rmd_font_state_create`, and only `drop` frees
        // it.
        unsafe { self.state.as_ref() }
    }

    fn add(&self, source: &RmdFontSource, variations: &[RmdVariation]) -> (RmdStatus, u16) {
        add(self.state(), Some(source), variations)
    }

    fn lay_out(&self, text: &str, runs: &[RmdStyleRun]) -> (RmdStatus, *mut RmdDisplayList) {
        create(self.state(), text.as_bytes(), runs, Some(&STYLE))
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: The pointer is null or came from `rmd_font_state_create`, and nothing else frees
        // it.
        let status = unsafe { rmd_font_state_free(Some(&mut self.state)) };
        if !thread::panicking() {
            assert_eq!(status, RMD_OK);
            assert!(self.state.is_null());
        }
    }
}

/// The host side of a fallback provider, which counts how often the core calls it and releases
/// its context.
///
/// When it has fonts to give, each callback adds a font with the tables it holds to the state
/// that the provider serves, from inside the layout that called it, and gives the new index. The
/// core gets the provider as an `Arc` pointer, so Miri reports a context that the core never
/// releases as a leak.
struct TestProvider {
    calls: AtomicUsize,
    contexts_released: AtomicUsize,
    state: AtomicPtr<RmdFontState>,
    picked: Option<Vec<([u8; 4], Vec<u8>)>>,
    cascade: Option<Vec<([u8; 4], Vec<u8>)>>,
    added: Mutex<Vec<Arc<TestSource>>>,
}

impl TestProvider {
    fn new() -> Arc<Self> {
        Self::adding(ptr::null_mut(), None, None)
    }

    /// Returns a provider whose `fallback_font` adds a font with the tables `picked` to `state`
    /// and gives it, and whose `cascade_font` gives a list that holds only a font with the tables
    /// `cascade`, which it adds the same way.
    fn adding(
        state: *mut RmdFontState,
        picked: Option<Vec<([u8; 4], Vec<u8>)>>,
        cascade: Option<Vec<([u8; 4], Vec<u8>)>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            contexts_released: AtomicUsize::new(0),
            state: AtomicPtr::new(state),
            picked,
            cascade,
            added: Mutex::new(Vec::new()),
        })
    }

    /// Returns a provider whose context is a new strong count of `self`.
    fn provider(self: &Arc<Self>) -> RmdFallbackProvider {
        RmdFallbackProvider {
            context: Arc::into_raw(Arc::clone(self)).cast_mut().cast(),
            fallback_font: Some(fallback_font),
            cascade_font: Some(cascade_font),
            release_context: Some(release_provider),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn contexts_released(&self) -> usize {
        self.contexts_released.load(Ordering::SeqCst)
    }

    /// Returns how many contexts the core released of each font that the provider added.
    fn added_contexts_released(&self) -> Vec<usize> {
        self.added
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|source| source.contexts_released())
            .collect()
    }

    /// Adds a font with `tables` to the state that the provider serves and writes its index to
    /// `out_font`, after counting the call.
    fn give(&self, tables: Option<&Vec<([u8; 4], Vec<u8>)>>, out_font: *mut u16) -> bool {
        self.calls.fetch_add(1, Ordering::SeqCst);
        // SAFETY: The test that sets the state frees it only after its last layout returns, and
        // the core calls the provider only during a layout.
        let state = unsafe { self.state.load(Ordering::SeqCst).as_ref() };
        let Some(tables) = tables else {
            return false;
        };
        let source = TestSource::new(tables.clone());
        let (status, index) = add(state, Some(&source.source()), &[]);
        self.added
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(source);
        assert_eq!(status, RMD_OK);
        // SAFETY: The core passes a valid `uint16_t` for the answer.
        unsafe { out_font.write(index) };
        true
    }
}

unsafe extern "C" fn fallback_font(
    context: *mut c_void,
    _base_font: u16,
    _language: *const u8,
    _language_len: usize,
    _cluster: *const u8,
    _cluster_len: usize,
    out_font: *mut u16,
) -> bool {
    // SAFETY: The context is a strong count of a `TestProvider` that the core holds until it
    // calls `release_context`.
    let provider = unsafe { &*context.cast_const().cast::<TestProvider>() };
    provider.give(provider.picked.as_ref(), out_font)
}

unsafe extern "C" fn cascade_font(
    context: *mut c_void,
    _base_font: u16,
    _language: *const u8,
    _language_len: usize,
    position: usize,
    out_font: *mut u16,
) -> bool {
    // SAFETY: As in `fallback_font`.
    let provider = unsafe { &*context.cast_const().cast::<TestProvider>() };
    provider.give(
        provider.cascade.as_ref().filter(|_| position == 0),
        out_font,
    )
}

unsafe extern "C" fn release_provider(context: *mut c_void) {
    // SAFETY: The context is the strong count that `TestProvider::provider` gave, which the core
    // releases once.
    let provider = unsafe { Arc::from_raw(context.cast_const().cast::<TestProvider>()) };
    provider.contexts_released.fetch_add(1, Ordering::SeqCst);
}

/// Calls `rmd_font_state_set_fallback_provider`.
fn set_provider(state: Option<&RmdFontState>, provider: Option<&RmdFallbackProvider>) -> RmdStatus {
    // SAFETY: The provider's callbacks keep the promises of `RmdFallbackProvider`.
    unsafe { rmd_font_state_set_fallback_provider(state, provider) }
}

/// Calls `rmd_font_state_add_font` at 10 points, without features and with the identity matrix,
/// with an output that holds a stale index.
fn add(
    state: Option<&RmdFontState>,
    source: Option<&RmdFontSource>,
    variations: &[RmdVariation],
) -> (RmdStatus, u16) {
    add_instance(state, source, variations, &[], IDENTITY, None)
}

/// Calls `rmd_font_state_add_font` at 10 points with an output that holds a stale index.
fn add_instance(
    state: Option<&RmdFontState>,
    source: Option<&RmdFontSource>,
    variations: &[RmdVariation],
    features: &[RmdFeature],
    matrix: RmdFontMatrix,
    metrics: Option<&RmdFontMetrics>,
) -> (RmdStatus, u16) {
    let mut index = MaybeUninit::new(u16::MAX);
    // SAFETY: `variations` and `features` hold as many readable values as their lengths say, and
    // the source's callbacks keep the promises of `RmdFontSource`.
    let status = unsafe {
        rmd_font_state_add_font(
            state,
            source,
            10.0,
            0,
            variations.as_ptr(),
            variations.len(),
            features.as_ptr(),
            features.len(),
            matrix,
            ptr::null(),
            0,
            false,
            metrics,
            Some(&mut index),
        )
    };
    // SAFETY: `rmd_font_state_add_font` writes its output before anything else.
    (status, unsafe { index.assume_init() })
}

/// Calls `rmd_display_list_create` without formulas and attachments, with an output that holds a
/// stale pointer.
fn create(
    state: Option<&RmdFontState>,
    text: &[u8],
    runs: &[RmdStyleRun],
    style: Option<&RmdParagraphStyle>,
) -> (RmdStatus, *mut RmdDisplayList) {
    create_with_objects(state, text, runs, (None, &[]), style)
}

/// Calls `rmd_display_list_create` with an output that holds a stale pointer.
fn create_with_objects(
    state: Option<&RmdFontState>,
    text: &[u8],
    runs: &[RmdStyleRun],
    (formulas, attachments): (Option<&RmdFormulas>, &[RmdAttachment]),
    style: Option<&RmdParagraphStyle>,
) -> (RmdStatus, *mut RmdDisplayList) {
    let mut display_list = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: `text`, `runs` and `attachments` hold as many readable values as their lengths say,
    // and the formulas' callback keeps the promises of `RmdSizedFontCallback`.
    let status = unsafe {
        rmd_display_list_create(
            state,
            text.as_ptr(),
            text.len(),
            runs.as_ptr(),
            runs.len(),
            formulas,
            attachments.as_ptr(),
            attachments.len(),
            style,
            Some(&mut display_list),
        )
    };
    // SAFETY: `rmd_display_list_create` writes its output before anything else.
    (status, unsafe { display_list.assume_init() })
}

fn run(range: Range<u32>, font: u16, style: u16) -> RmdStyleRun {
    RmdStyleRun {
        start: range.start,
        end: range.end,
        font,
        style,
    }
}

/// Returns copies of a display list's line groups, after checking that each one starts on a
/// 4-byte boundary, and frees the display list.
fn take_line_groups(mut display_list: *mut RmdDisplayList) -> Vec<Vec<u8>> {
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed.
    let listed = unsafe { display_list.as_ref() };
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: As above.
    let status = unsafe { rmd_display_list_line_group_count(listed, Some(&mut count)) };
    assert_eq!(status, RMD_OK);
    // SAFETY: `rmd_display_list_line_group_count` writes its output before anything else.
    let count = unsafe { count.assume_init() };
    let line_groups = (0..count)
        .map(|index| {
            let mut bytes = MaybeUninit::new(ptr::dangling());
            let mut len = MaybeUninit::new(usize::MAX);
            // SAFETY: As above.
            let status = unsafe {
                rmd_display_list_line_group_bytes(listed, index, Some(&mut bytes), Some(&mut len))
            };
            assert_eq!(status, RMD_OK);
            // SAFETY: `rmd_display_list_line_group_bytes` writes its outputs before anything else.
            let (bytes, len) = unsafe { (bytes.assume_init(), len.assume_init()) };
            // SAFETY: The call set both outputs to the line group's bytes, which stay valid until
            // `rmd_display_list_free` below.
            let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
            assert_eq!(bytes.as_ptr().align_offset(4), 0);
            bytes.to_vec()
        })
        .collect();
    // SAFETY: The display list came from `rmd_display_list_create`, and nothing reads its bytes
    // any more.
    let status = unsafe { rmd_display_list_free(Some(&mut display_list)) };
    assert_eq!((status, display_list), (RMD_OK, ptr::null_mut()));
    line_groups
}

fn field(line_group: &[u8], offset: usize) -> u32 {
    let mut bytes = [0; 4];
    bytes.copy_from_slice(&line_group[offset..offset + 4]);
    u32::from_le_bytes(bytes)
}

#[test]
fn a_paragraph_becomes_a_display_list_that_outlives_its_fonts() {
    let _exclusive = exclusive();
    let sources = [TestSource::new(tables()), TestSource::new(tables())];
    let fonts = Fonts::new();
    let weight = RmdVariation {
        tag: u32::from_be_bytes(*b"wght"),
        value: 700.0,
    };
    assert_eq!(fonts.add(&sources[0].source(), &[weight]), (RMD_OK, 0));
    assert_eq!(fonts.add(&sources[1].source(), &[]), (RMD_OK, 1));
    let (status, display_list) = fonts.lay_out("abc def", &[run(0..4, 0, 7), run(4..7, 1, 9)]);
    assert_eq!(status, RMD_OK);
    let (status, empty) = fonts.lay_out("", &[]);
    assert_eq!(status, RMD_OK);
    drop(fonts);
    assert_eq!(
        sources.each_ref().map(|source| source.contexts_released()),
        [1, 1]
    );

    let line_groups = take_line_groups(display_list);
    assert_eq!(line_groups.len(), 1);
    let line_group = &line_groups[0];
    assert_eq!(&line_group[..4], b"RMDL");
    assert_eq!(field(line_group, 4), 1);
    assert_eq!(field(line_group, 12) as usize, line_group.len());
    assert_eq!(
        [16, 20, 24].map(|offset| field(line_group, offset)),
        [1, 2, 7]
    );
    assert_eq!(take_line_groups(empty).len(), 0);
}

#[test]
fn a_font_state_lays_out_on_several_threads_at_once() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let line_groups: Vec<Vec<Vec<u8>>> = thread::scope(|scope| {
        let threads: Vec<_> = (0..3)
            .map(|_| {
                scope.spawn(|| {
                    let (status, display_list) = fonts.lay_out("abc def", &[run(0..7, 0, 0)]);
                    assert_eq!(status, RMD_OK);
                    take_line_groups(display_list)
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect()
    });
    assert!(line_groups.windows(2).all(|pair| pair[0] == pair[1]));
    drop(fonts);
    assert_eq!(source.contexts_released(), 1);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "Laying out 1 KiB under Miri takes minutes, and the pool runs no unsafe code."
)]
fn the_pool_keeps_four_typesetters_from_paragraphs_of_at_most_1_kib() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let state = fonts.state().unwrap();
    let long = "abcd ".repeat(205);
    for (text, pooled) in [(&long[..], 0), (&long[..1024], 1)] {
        let len = u32::try_from(text.len()).unwrap();
        let (status, display_list) = fonts.lay_out(text, &[run(0..len, 0, 0)]);
        assert_eq!(status, RMD_OK);
        take_line_groups(display_list);
        assert_eq!(state.pooled(), pooled);
    }
    for _ in 0..5 {
        state.give_back(Typesetter::new(), 0);
    }
    assert_eq!(state.pooled(), 4);
}

#[test]
fn a_font_that_cannot_be_added_releases_its_context_before_the_call_returns() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    let mut released = 0;
    let mut check = |(status, index): (RmdStatus, u16)| {
        released += 1;
        assert_eq!((status, index), (RMD_INVALID_ARGUMENT, 0));
        assert_eq!(source.contexts_released(), released);
    };
    check(add(None, Some(&source.source()), &[]));
    let without_copy = RmdFontSource {
        copy_table: None,
        ..source.source()
    };
    check(fonts.add(&without_copy, &[]));
    let variation = [RmdVariation {
        tag: u32::from_be_bytes(*b"wght"),
        value: 700.0,
    }];
    let feature = [RmdFeature {
        tag: u32::from_be_bytes(*b"tnum"),
        value: 1,
    }];
    let character_set = [RmdCodePointRange {
        first: 0x61,
        last: 0x7A,
    }];
    for (variations, features, character_set) in [
        (ptr::null(), feature.as_ptr(), character_set.as_ptr()),
        (variation.as_ptr(), ptr::null(), character_set.as_ptr()),
        (variation.as_ptr(), feature.as_ptr(), ptr::null()),
    ] {
        let mut index = MaybeUninit::new(u16::MAX);
        // SAFETY: Each list is null or holds one readable value, and the call rejects the null
        // one without reading it.
        let status = unsafe {
            rmd_font_state_add_font(
                fonts.state(),
                Some(&source.source()),
                10.0,
                0,
                variations,
                1,
                features,
                1,
                IDENTITY,
                character_set,
                1,
                false,
                None,
                Some(&mut index),
            )
        };
        // SAFETY: `rmd_font_state_add_font` writes its output before anything else.
        check((status, unsafe { index.assume_init() }));
    }
    // SAFETY: The source's callbacks keep the promises of `RmdFontSource`.
    let status = unsafe {
        rmd_font_state_add_font(
            fonts.state(),
            Some(&source.source()),
            10.0,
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
            None,
        )
    };
    check((status, 0));

    let without_cmap = TestSource::new(
        tables()
            .into_iter()
            .filter(|(tag, _)| tag != b"cmap")
            .collect(),
    );
    assert_eq!(
        fonts.add(&without_cmap.source(), &[]),
        (RMD_INVALID_ARGUMENT, 0)
    );
    assert_eq!(without_cmap.contexts_released(), 1);
    assert_eq!(add(fonts.state(), None, &[]), (RMD_INVALID_ARGUMENT, 0));
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
}

#[test]
fn a_matrix_or_a_feature_value_that_shaping_does_not_support_is_rejected() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    let mut released = 0;
    let mut check = |(status, index): (RmdStatus, u16)| {
        released += 1;
        assert_eq!((status, index), (RMD_INVALID_ARGUMENT, 0));
        assert_eq!(source.contexts_released(), released);
    };
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for matrix in [
            RmdFontMatrix {
                a: value,
                ..IDENTITY
            },
            RmdFontMatrix {
                b: value,
                ..IDENTITY
            },
            RmdFontMatrix {
                c: value,
                ..IDENTITY
            },
            RmdFontMatrix {
                d: value,
                ..IDENTITY
            },
        ] {
            check(add_instance(
                fonts.state(),
                Some(&source.source()),
                &[],
                &[],
                matrix,
                None,
            ));
        }
    }
    for matrix in [
        RmdFontMatrix { a: 0.0, ..IDENTITY },
        RmdFontMatrix {
            a: -1.0,
            ..IDENTITY
        },
        RmdFontMatrix { b: 0.5, ..IDENTITY },
    ] {
        check(add_instance(
            fonts.state(),
            Some(&source.source()),
            &[],
            &[],
            matrix,
            None,
        ));
    }
    let alternate = RmdFeature {
        tag: u32::from_be_bytes(*b"salt"),
        value: 256,
    };
    check(add_instance(
        fonts.state(),
        Some(&source.source()),
        &[],
        &[alternate],
        IDENTITY,
        None,
    ));
}

#[test]
fn line_metrics_that_are_not_finite_are_rejected() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    let metrics = RmdFontMetrics {
        ascent: 8.5,
        descent: 1.75,
        leading: -0.5,
        background_ascent: 8.0,
        background_descent: 1.75,
        x_height: 5.0,
        underline_position: -1.0,
        underline_thickness: 0.5,
    };
    let mut released = 0;
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for invalid in [
            RmdFontMetrics {
                ascent: value,
                ..metrics
            },
            RmdFontMetrics {
                descent: value,
                ..metrics
            },
            RmdFontMetrics {
                leading: value,
                ..metrics
            },
            RmdFontMetrics {
                x_height: value,
                ..metrics
            },
        ] {
            let added = add_instance(
                fonts.state(),
                Some(&source.source()),
                &[],
                &[],
                IDENTITY,
                Some(&invalid),
            );
            released += 1;
            assert_eq!(added, (RMD_INVALID_ARGUMENT, 0));
            assert_eq!(source.contexts_released(), released);
        }
    }
    let added = add_instance(
        fonts.state(),
        Some(&source.source()),
        &[],
        &[],
        IDENTITY,
        Some(&metrics),
    );
    assert_eq!(added, (RMD_OK, 0));
}

#[test]
fn a_layout_with_an_invalid_argument_returns_no_display_list() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let state = fonts.state();
    let text = b"abc";
    let runs = [run(0..3, 0, 0)];
    let invalid = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    assert_eq!(create(None, text, &runs, Some(&STYLE)), invalid);
    assert_eq!(create(state, text, &runs, None), invalid);
    for (text, runs) in [
        (&b"\xFF"[..], [run(0..1, 0, 0)]),
        (text, [run(1..3, 0, 0)]),
        (text, [run(0..3, 1, 0)]),
    ] {
        assert_eq!(create(state, text, &runs, Some(&STYLE)), invalid);
    }
    let mut display_list = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: The counts let the null text, runs and attachments stand for one value each, which
    // the call rejects before reading.
    let statuses = unsafe {
        [
            rmd_display_list_create(
                state,
                ptr::null(),
                1,
                runs.as_ptr(),
                1,
                None,
                ptr::null(),
                0,
                Some(&STYLE),
                Some(&mut display_list),
            ),
            rmd_display_list_create(
                state,
                text.as_ptr(),
                3,
                ptr::null(),
                1,
                None,
                ptr::null(),
                0,
                Some(&STYLE),
                Some(&mut display_list),
            ),
            rmd_display_list_create(
                state,
                text.as_ptr(),
                3,
                runs.as_ptr(),
                1,
                None,
                ptr::null(),
                1,
                Some(&STYLE),
                Some(&mut display_list),
            ),
            rmd_display_list_create(
                state,
                text.as_ptr(),
                3,
                runs.as_ptr(),
                1,
                None,
                ptr::null(),
                0,
                Some(&STYLE),
                None,
            ),
        ]
    };
    assert_eq!(statuses, [RMD_INVALID_ARGUMENT; 4]);
    // SAFETY: `rmd_display_list_create` writes its output before anything else.
    let display_list = unsafe { display_list.assume_init() };
    assert!(display_list.is_null());
}

#[test]
fn a_layout_with_an_invalid_style_returns_no_display_list() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let state = fonts.state();
    let text = b"abc";
    let runs = [run(0..3, 0, 0)];
    let invalid = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    for style in [
        RmdParagraphStyle {
            direction: 3,
            ..STYLE
        },
        RmdParagraphStyle {
            width: f64::NAN,
            ..STYLE
        },
        RmdParagraphStyle {
            line_spacing: -1.0,
            ..STYLE
        },
        RmdParagraphStyle {
            paragraph_spacing_before: f64::NAN,
            ..STYLE
        },
        RmdParagraphStyle {
            paragraph_spacing: -1.0,
            ..STYLE
        },
        RmdParagraphStyle {
            head_indent: f64::INFINITY,
            ..STYLE
        },
        RmdParagraphStyle {
            tail_indent: f64::NAN,
            ..STYLE
        },
        RmdParagraphStyle {
            tab_stop_count: 1,
            ..STYLE
        },
        RmdParagraphStyle {
            tab_stops: &raw const UNKNOWN_ALIGNMENT,
            tab_stop_count: 1,
            ..STYLE
        },
        RmdParagraphStyle {
            tab_stops: &raw const NOWHERE,
            tab_stop_count: 1,
            ..STYLE
        },
        RmdParagraphStyle {
            default_tab_interval: -1.0,
            ..STYLE
        },
        RmdParagraphStyle {
            language: ptr::null(),
            language_len: 2,
            ..STYLE
        },
        RmdParagraphStyle {
            language: b"\xFFen".as_ptr(),
            language_len: 3,
            ..STYLE
        },
    ] {
        assert_eq!(create(state, text, &runs, Some(&style)), invalid);
    }
}

#[test]
fn the_other_layout_exports_reject_a_null_argument_and_empty_their_outputs() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let (status, mut display_list) = fonts.lay_out("abc", &[run(0..3, 0, 0)]);
    assert_eq!(status, RMD_OK);
    let mut count = MaybeUninit::new(usize::MAX);
    let mut bytes = MaybeUninit::new(ptr::dangling());
    let mut len = MaybeUninit::new(usize::MAX);
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed, and
    // every output is aligned storage.
    let statuses = unsafe {
        [
            rmd_font_state_create(None),
            rmd_display_list_line_group_count(None, Some(&mut count)),
            rmd_display_list_line_group_count(display_list.as_ref(), None),
            rmd_display_list_line_group_bytes(
                display_list.as_ref(),
                1,
                Some(&mut bytes),
                Some(&mut len),
            ),
            rmd_display_list_line_group_bytes(display_list.as_ref(), 0, None, Some(&mut len)),
            rmd_display_list_free(None),
            rmd_font_state_free(None),
            rmd_grapheme_cluster_ends(ptr::null(), 1, ptr::null_mut(), 0, Some(&mut count)),
            rmd_grapheme_cluster_ends(b"a".as_ptr(), 1, ptr::null_mut(), 1, Some(&mut count)),
            rmd_grapheme_cluster_ends(b"a".as_ptr(), 1, ptr::null_mut(), 0, None),
        ]
    };
    assert_eq!(statuses, [RMD_INVALID_ARGUMENT; 10]);
    // SAFETY: Each export writes its outputs before anything else.
    let outputs = unsafe { (count.assume_init(), bytes.assume_init(), len.assume_init()) };
    assert_eq!(outputs, (0, ptr::null(), 0));
    // SAFETY: The display list came from `rmd_display_list_create`, and nothing reads its bytes.
    let status = unsafe { rmd_display_list_free(Some(&mut display_list)) };
    assert_eq!((status, display_list), (RMD_OK, ptr::null_mut()));
    // SAFETY: Freeing through a cleared pointer does nothing.
    let status = unsafe { rmd_display_list_free(Some(&mut display_list)) };
    assert_eq!(status, RMD_OK);
    let mut cleared = ptr::null_mut();
    // SAFETY: As above.
    let status = unsafe { rmd_font_state_free(Some(&mut cleared)) };
    assert_eq!(status, RMD_OK);
}

/// Lays out `ab cd` at 5 points a letter in lines 20 points wide, so that `ab ` fills the first
/// line and `cd` the second.
fn wrapped(fonts: &Fonts) -> *mut RmdDisplayList {
    let style = RmdParagraphStyle {
        width: 20.0,
        ..STYLE
    };
    let (status, display_list) = create(fonts.state(), b"ab cd", &[run(0..5, 0, 0)], Some(&style));
    assert_eq!(status, RMD_OK);
    display_list
}

/// Returns the caret position that `rmd_display_list_closest_position` finds nearest a point.
fn closest(display_list: *mut RmdDisplayList, x: f32, y: f32) -> (RmdStatus, RmdTextPosition) {
    let mut position = MaybeUninit::new(RmdTextPosition {
        offset: u32::MAX,
        affinity: u32::MAX,
    });
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed.
    let status = unsafe {
        rmd_display_list_closest_position(
            display_list.as_ref(),
            RmdPoint { x, y },
            Some(&mut position),
        )
    };
    // SAFETY: `rmd_display_list_closest_position` writes its output before anything else.
    (status, unsafe { position.assume_init() })
}

/// Returns the caret rectangle that `rmd_display_list_caret_rect` gives a position.
fn caret(
    display_list: *mut RmdDisplayList,
    offset: u32,
    affinity: RmdAffinity,
) -> (RmdStatus, RmdRect) {
    let mut rect = MaybeUninit::new(RmdRect {
        x: f32::NAN,
        ..RmdRect::default()
    });
    let position = RmdTextPosition { offset, affinity };
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed.
    let display_list = unsafe { display_list.as_ref() };
    // SAFETY: As above, and the call only reads the display list while it runs.
    let status = unsafe { rmd_display_list_caret_rect(display_list, position, Some(&mut rect)) };
    // SAFETY: `rmd_display_list_caret_rect` writes its output before anything else.
    (status, unsafe { rect.assume_init() })
}

/// Returns the selection rectangles of a range that meet `visible`, from an array that holds
/// `capacity` of them, and how many there are.
fn selection(
    display_list: *mut RmdDisplayList,
    range: Range<u32>,
    visible: RmdRect,
    capacity: usize,
) -> (RmdStatus, Vec<RmdSelectionRect>, usize) {
    let mut rects = vec![RmdSelectionRect::default(); capacity];
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed, and
    // `rects` holds `capacity` writable rectangles.
    let status = unsafe {
        rmd_display_list_selection_rects(
            display_list.as_ref(),
            range.start,
            range.end,
            visible,
            rects.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_display_list_selection_rects` writes `*out_count` before anything else.
    let count = unsafe { count.assume_init() };
    rects.truncate(count);
    (status, rects, count)
}

/// Returns the line rectangles of a range that meet `visible`, and how many there are.
fn line_rects(
    display_list: *mut RmdDisplayList,
    range: Range<u32>,
    visible: RmdRect,
) -> (RmdStatus, Vec<RmdRect>) {
    let mut rects = vec![RmdRect::default(); 4];
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed, and
    // `rects` holds 4 writable rectangles.
    let status = unsafe {
        rmd_display_list_line_rects(
            display_list.as_ref(),
            range.start,
            range.end,
            visible,
            rects.as_mut_ptr(),
            rects.len(),
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_display_list_line_rects` writes `*out_count` before anything else.
    rects.truncate(unsafe { count.assume_init() });
    (status, rects)
}

/// Returns the edges of the grapheme clusters of a line, from an array that holds `capacity` of
/// them, and how many there are.
fn grapheme_edges(
    display_list: *mut RmdDisplayList,
    line_group: usize,
    line: usize,
    capacity: usize,
) -> (RmdStatus, Vec<RmdGraphemeEdges>, usize) {
    let mut edges = vec![RmdGraphemeEdges::default(); capacity];
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed, and
    // `edges` holds `capacity` writable values.
    let status = unsafe {
        rmd_display_list_grapheme_edges(
            display_list.as_ref(),
            line_group,
            line,
            edges.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_display_list_grapheme_edges` writes `*out_count` before anything else.
    let count = unsafe { count.assume_init() };
    edges.truncate(count);
    (status, edges, count)
}

/// A rectangle that every line meets.
const EVERYWHERE: RmdRect = RmdRect {
    x: f32::NEG_INFINITY,
    y: f32::NEG_INFINITY,
    width: f32::INFINITY,
    height: f32::INFINITY,
};

fn rect(x: f32, y: f32, width: f32, height: f32) -> RmdRect {
    RmdRect {
        x,
        y,
        width,
        height,
    }
}

fn selection_rect(rect: RmdRect, contains_start: bool, contains_end: bool) -> RmdSelectionRect {
    RmdSelectionRect {
        rect,
        direction: RMD_WRITING_DIRECTION_LEFT_TO_RIGHT,
        contains_start,
        contains_end,
    }
}

/// Calls `rmd_grapheme_cluster_ends` with room for `capacity` ends, and returns its status, the
/// ends that it wrote and the number of clusters that it counted.
fn cluster_ends(text: &[u8], capacity: usize) -> (RmdStatus, Vec<u32>, usize) {
    let mut ends = vec![u32::MAX; capacity];
    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: `text` holds `text.len()` readable bytes, `ends` holds `capacity` writable values,
    // and `count` is aligned storage.
    let status = unsafe {
        rmd_grapheme_cluster_ends(
            text.as_ptr(),
            text.len(),
            ends.as_mut_ptr(),
            capacity,
            Some(&mut count),
        )
    };
    // SAFETY: `rmd_grapheme_cluster_ends` writes `*out_count` before anything else.
    let count = unsafe { count.assume_init() };
    ends.truncate(count.min(capacity));
    (status, ends, count)
}

#[test]
fn grapheme_cluster_ends_count_utf16_code_units_and_fill_only_the_room_given() {
    let _exclusive = exclusive();
    let text = "a\u{1B13}\u{1B44}\u{1B31}\u{1F469}\u{200D}\u{1F4BB}\r\n\u{301}";
    let ends = vec![1, 4, 9, 11, 12];
    assert_eq!(cluster_ends(text.as_bytes(), 8), (RMD_OK, ends, 5));
    assert_eq!(cluster_ends(text.as_bytes(), 2), (RMD_OK, vec![1, 4], 5));
    assert_eq!(cluster_ends(b"", 1), (RMD_OK, Vec::new(), 0));
    assert_eq!(
        cluster_ends(b"a\xFF", 2),
        (RMD_INVALID_ARGUMENT, Vec::new(), 0)
    );
}

#[test]
fn a_display_list_finds_its_carets_and_the_rectangles_of_its_text() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let mut display_list = wrapped(&fonts);

    let upstream = RmdTextPosition {
        offset: 3,
        affinity: RMD_AFFINITY_UPSTREAM,
    };
    let downstream = RmdTextPosition {
        offset: 3,
        affinity: RMD_AFFINITY_DOWNSTREAM,
    };
    assert_eq!(closest(display_list, 100.0, 5.0), (RMD_OK, upstream));
    assert_eq!(closest(display_list, 1.0, 15.0), (RMD_OK, downstream));
    assert_eq!(
        caret(display_list, 3, RMD_AFFINITY_UPSTREAM),
        (RMD_OK, rect(15.0, 0.0, 0.0, 10.0))
    );
    assert_eq!(
        caret(display_list, 3, RMD_AFFINITY_DOWNSTREAM),
        (RMD_OK, rect(0.0, 10.0, 0.0, 10.0))
    );

    let both = vec![
        selection_rect(rect(5.0, 0.0, 15.0, 10.0), true, false),
        selection_rect(rect(0.0, 10.0, 5.0, 10.0), false, true),
    ];
    assert_eq!(
        selection(display_list, 1..4, EVERYWHERE, 4),
        (RMD_OK, both.clone(), 2)
    );
    assert_eq!(
        selection(display_list, 1..4, EVERYWHERE, 1),
        (RMD_OK, both[..1].to_vec(), 2)
    );
    assert_eq!(
        selection(display_list, 1..4, EVERYWHERE, 0),
        (RMD_OK, Vec::new(), 2)
    );
    assert_eq!(
        line_rects(display_list, 0..5, EVERYWHERE),
        (
            RMD_OK,
            vec![rect(0.0, 0.0, 15.0, 10.0), rect(0.0, 10.0, 10.0, 10.0)]
        )
    );
    assert_eq!(
        line_rects(display_list, 0..5, rect(0.0, 12.0, 1.0, 1.0)),
        (RMD_OK, vec![rect(0.0, 10.0, 10.0, 10.0)])
    );
    let second_line = vec![
        RmdGraphemeEdges {
            text_start: 3,
            text_end: 4,
            start_x: 0.0,
            end_x: 5.0,
            direction: RMD_WRITING_DIRECTION_LEFT_TO_RIGHT,
        },
        RmdGraphemeEdges {
            text_start: 4,
            text_end: 5,
            start_x: 5.0,
            end_x: 10.0,
            direction: RMD_WRITING_DIRECTION_LEFT_TO_RIGHT,
        },
    ];
    assert_eq!(
        grapheme_edges(display_list, 0, 1, 4),
        (RMD_OK, second_line.clone(), 2)
    );
    assert_eq!(
        grapheme_edges(display_list, 0, 1, 1),
        (RMD_OK, second_line[..1].to_vec(), 2)
    );

    // SAFETY: The display list came from `rmd_display_list_create`, and nothing reads its bytes.
    let status = unsafe { rmd_display_list_free(Some(&mut display_list)) };
    assert_eq!(status, RMD_OK);
    let (status, empty) = fonts.lay_out("", &[]);
    assert_eq!(status, RMD_OK);
    assert_eq!(
        closest(empty, 1.0, 1.0),
        (RMD_OK, RmdTextPosition::default())
    );
    assert_eq!(
        caret(empty, 0, RMD_AFFINITY_DOWNSTREAM),
        (RMD_OK, RmdRect::default())
    );
    assert_eq!(
        selection(empty, 0..1, EVERYWHERE, 4),
        (RMD_OK, Vec::new(), 0)
    );
    assert_eq!(take_line_groups(empty).len(), 0);
}

#[test]
fn a_paragraph_style_gives_the_layout_its_indents_and_tab_stops() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let stops = [RmdTabStop {
        location: 30.0,
        alignment: RMD_TAB_ALIGNMENT_NATURAL,
    }];
    let style = RmdParagraphStyle {
        width: 100.0,
        first_line_head_indent: 10.0,
        head_indent: 20.0,
        tail_indent: -15.0,
        tab_stops: stops.as_ptr(),
        tab_stop_count: stops.len(),
        default_tab_interval: 25.0,
        ..STYLE
    };
    let text = "ab\tc\td\u{2028}a";
    let runs = [run(0..10, 0, 0)];
    let (status, display_list) = create(fonts.state(), text.as_bytes(), &runs, Some(&style));
    assert_eq!(status, RMD_OK);
    let x = |offset| caret(display_list, offset, RMD_AFFINITY_DOWNSTREAM).1.x;
    assert_eq!([x(0), x(3), x(5), x(7)], [10.0, 30.0, 55.0, 20.0]);
    assert_eq!(take_line_groups(display_list).len(), 1);
}

#[test]
fn a_geometry_query_with_an_invalid_argument_empties_its_outputs() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let display_list = wrapped(&fonts);
    let invalid = (RMD_INVALID_ARGUMENT, RmdTextPosition::default());
    assert_eq!(closest(ptr::null_mut(), 1.0, 1.0), invalid);
    assert_eq!(closest(display_list, f32::NAN, 1.0), invalid);
    assert_eq!(closest(display_list, 1.0, f32::NAN), invalid);
    assert_eq!(
        closest(display_list, f32::NEG_INFINITY, f32::INFINITY),
        (
            RMD_OK,
            RmdTextPosition {
                offset: 3,
                affinity: RMD_AFFINITY_DOWNSTREAM
            }
        )
    );
    let invalid = (RMD_INVALID_ARGUMENT, RmdRect::default());
    assert_eq!(caret(ptr::null_mut(), 0, RMD_AFFINITY_DOWNSTREAM), invalid);
    assert_eq!(caret(display_list, 0, 2), invalid);
    let invalid = (RMD_INVALID_ARGUMENT, Vec::new(), 0);
    assert_eq!(selection(ptr::null_mut(), 0..1, EVERYWHERE, 4), invalid);
    #[expect(
        clippy::reversed_empty_ranges,
        reason = "the range is the invalid argument"
    )]
    let reversed = 2..1;
    assert_eq!(
        selection(display_list, reversed.clone(), EVERYWHERE, 4),
        invalid
    );
    let not_a_number = rect(0.0, 0.0, f32::NAN, 1.0);
    assert_eq!(selection(display_list, 0..1, not_a_number, 4), invalid);
    assert_eq!(
        line_rects(display_list, reversed, EVERYWHERE),
        (RMD_INVALID_ARGUMENT, Vec::new())
    );
    let invalid = (RMD_INVALID_ARGUMENT, Vec::new(), 0);
    assert_eq!(grapheme_edges(ptr::null_mut(), 0, 0, 4), invalid);
    assert_eq!(grapheme_edges(display_list, 1, 0, 4), invalid);
    assert_eq!(grapheme_edges(display_list, 0, usize::MAX, 4), invalid);

    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed, and
    // every output is aligned storage or null.
    let statuses = unsafe {
        [
            rmd_display_list_closest_position(display_list.as_ref(), RmdPoint::default(), None),
            rmd_display_list_caret_rect(display_list.as_ref(), RmdTextPosition::default(), None),
            rmd_display_list_selection_rects(
                display_list.as_ref(),
                0,
                1,
                EVERYWHERE,
                ptr::null_mut(),
                1,
                Some(&mut count),
            ),
            rmd_display_list_line_rects(
                display_list.as_ref(),
                0,
                1,
                EVERYWHERE,
                ptr::null_mut(),
                0,
                None,
            ),
            rmd_display_list_grapheme_edges(display_list.as_ref(), 0, 0, ptr::null_mut(), 0, None),
            rmd_display_list_formulas_shown_as_source(
                display_list.as_ref(),
                ptr::null_mut(),
                0,
                None,
            ),
        ]
    };
    assert_eq!(statuses, [RMD_INVALID_ARGUMENT; 6]);
    // SAFETY: `rmd_display_list_selection_rects` writes `*out_count` before anything else.
    assert_eq!(unsafe { count.assume_init() }, 0);
    take_line_groups(display_list);
}

#[test]
fn a_fallback_provider_is_released_once_when_it_is_replaced_cleared_or_freed() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let providers = [
        TestProvider::new(),
        TestProvider::new(),
        TestProvider::new(),
    ];
    let released = || {
        assert!(providers.iter().all(|provider| provider.calls() == 0));
        providers
            .each_ref()
            .map(|provider| provider.contexts_released())
    };
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    assert_eq!(
        set_provider(fonts.state(), Some(&providers[0].provider())),
        RMD_OK
    );
    let (status, display_list) = fonts.lay_out("abc", &[run(0..3, 0, 0)]);
    assert_eq!(status, RMD_OK);
    take_line_groups(display_list);
    assert_eq!(released(), [0, 0, 0]);
    assert_eq!(
        set_provider(fonts.state(), Some(&providers[1].provider())),
        RMD_OK
    );
    assert_eq!(released(), [1, 0, 0]);
    assert_eq!(set_provider(fonts.state(), None), RMD_OK);
    assert_eq!(released(), [1, 1, 0]);
    assert_eq!(
        set_provider(fonts.state(), Some(&providers[2].provider())),
        RMD_OK
    );
    let without_context = RmdFallbackProvider {
        context: ptr::null_mut(),
        fallback_font: None,
        cascade_font: None,
        release_context: Some(release_provider),
    };
    assert_eq!(set_provider(fonts.state(), Some(&without_context)), RMD_OK);
    assert_eq!(released(), [1, 1, 1]);
    assert_eq!(
        set_provider(fonts.state(), Some(&providers[0].provider())),
        RMD_OK
    );
    drop(fonts);
    assert_eq!(released(), [2, 1, 1]);

    assert_eq!(
        set_provider(None, Some(&providers[1].provider())),
        RMD_INVALID_ARGUMENT
    );
    assert_eq!(released(), [2, 2, 1]);
    assert_eq!(set_provider(None, None), RMD_INVALID_ARGUMENT);
}

/// The host side of a break iterator, which breaks its text before each `ค`, keeps the paragraphs
/// that the core asks about and counts how often the core releases its context. The core gets the
/// iterator as an `Arc` pointer, so Miri reports a context that the core never releases as a leak.
#[derive(Default)]
struct TestBreakIterator {
    asked: Mutex<Vec<String>>,
    contexts_released: AtomicUsize,
}

impl TestBreakIterator {
    /// Returns an iterator whose context is a new strong count of `self`.
    fn iterator(self: &Arc<Self>) -> RmdBreakIterator {
        RmdBreakIterator {
            context: Arc::into_raw(Arc::clone(self)).cast_mut().cast(),
            line_breaks: Some(break_before_kho_khwai),
            release_context: Some(release_iterator),
        }
    }

    fn contexts_released(&self) -> usize {
        self.contexts_released.load(Ordering::SeqCst)
    }
}

unsafe extern "C" fn break_before_kho_khwai(
    context: *mut c_void,
    text: *const u16,
    text_len: usize,
    out_breaks: *mut u8,
) {
    // SAFETY: The context is a strong count of a `TestBreakIterator` that the core holds until it
    // calls `release_context`.
    let iterator = unsafe { &*context.cast_const().cast::<TestBreakIterator>() };
    // SAFETY: The core passes as many readable code units and writable bytes as the length says.
    let (text, breaks) = unsafe {
        (
            std::slice::from_raw_parts(text, text_len),
            std::slice::from_raw_parts_mut(out_breaks, text_len),
        )
    };
    assert!(breaks.iter().all(|&starts| starts == 0));
    for (&unit, starts) in text.iter().zip(breaks) {
        *starts = u8::from(unit == 0x0E04);
    }
    let paragraph = String::from_utf16(text).unwrap();
    iterator
        .asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(paragraph);
}

unsafe extern "C" fn release_iterator(context: *mut c_void) {
    // SAFETY: The context is the strong count that `TestBreakIterator::iterator` gave, which the
    // core releases once.
    let iterator = unsafe { Arc::from_raw(context.cast_const().cast::<TestBreakIterator>()) };
    iterator.contexts_released.fetch_add(1, Ordering::SeqCst);
}

/// Calls `rmd_font_state_set_break_iterator`.
fn set_break_iterator(
    state: Option<&RmdFontState>,
    iterator: Option<&RmdBreakIterator>,
) -> RmdStatus {
    // SAFETY: The iterator's callback keeps the promises of `RmdBreakIterator`.
    unsafe { rmd_font_state_set_break_iterator(state, iterator) }
}

/// Returns where each line of a text starts, in UTF-16 code units, when the text wraps at `width`.
fn line_starts(fonts: &Fonts, text: &str, width: f64) -> Vec<u32> {
    let style = RmdParagraphStyle { width, ..STYLE };
    let runs = [run(0..u32::try_from(text.len()).unwrap(), 0, 0)];
    let (status, display_list) = create(fonts.state(), text.as_bytes(), &runs, Some(&style));
    assert_eq!(status, RMD_OK);
    let line_groups = take_line_groups(display_list);
    let lines = field(&line_groups[0], 16) as usize;
    (0..lines)
        .map(|line| field(&line_groups[0], HEADER_LENGTH + LINE_LENGTH * line + 28))
        .collect()
}

#[test]
fn a_break_iterator_breaks_the_paragraphs_with_dictionary_scripts() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let line_starts = || line_starts(&fonts, "ab\n\u{1D400} กขคง\ncd", 22.0);
    let iterator = Arc::new(TestBreakIterator::default());
    let without = line_starts();
    assert_eq!(
        set_break_iterator(fonts.state(), Some(&iterator.iterator())),
        RMD_OK
    );
    assert_eq!(line_starts(), [0, 3, 8, 11]);
    assert_eq!(*iterator.asked.lock().unwrap(), ["\u{1D400} กขคง\n"]);
    assert_eq!(set_break_iterator(fonts.state(), None), RMD_OK);
    assert_eq!(line_starts(), without);
    assert_ne!(without, [0, 3, 8, 11]);
}

#[test]
fn a_break_iterator_without_a_callback_breaks_no_line_otherwise() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    let line_starts = || line_starts(&fonts, "ก “ab”", 25.0);
    assert_eq!(line_starts(), [0, 2]);
    let iterator = Arc::new(TestBreakIterator::default());
    let absent = RmdBreakIterator {
        line_breaks: None,
        ..iterator.iterator()
    };
    assert_eq!(set_break_iterator(fonts.state(), Some(&absent)), RMD_OK);
    assert_eq!(line_starts(), [0, 2]);
}

#[test]
fn a_break_iterator_is_released_once_when_it_is_replaced_cleared_or_freed() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let iterators: [Arc<TestBreakIterator>; 3] = Default::default();
    let released = || {
        iterators
            .each_ref()
            .map(|iterator| iterator.contexts_released())
    };
    let set = |fonts: &Fonts, index: usize| {
        let iterator = iterators[index].iterator();
        assert_eq!(set_break_iterator(fonts.state(), Some(&iterator)), RMD_OK);
    };
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));
    set(&fonts, 0);
    let (status, display_list) = fonts.lay_out("กข", &[run(0..6, 0, 0)]);
    assert_eq!(status, RMD_OK);
    take_line_groups(display_list);
    assert_eq!(released(), [0, 0, 0]);
    set(&fonts, 1);
    assert_eq!(released(), [1, 0, 0]);
    assert_eq!(set_break_iterator(fonts.state(), None), RMD_OK);
    assert_eq!(released(), [1, 1, 0]);
    set(&fonts, 2);
    let without_context = RmdBreakIterator {
        context: ptr::null_mut(),
        line_breaks: None,
        release_context: Some(release_iterator),
    };
    assert_eq!(
        set_break_iterator(fonts.state(), Some(&without_context)),
        RMD_OK
    );
    assert_eq!(released(), [1, 1, 1]);
    let (status, display_list) = fonts.lay_out("กข", &[run(0..6, 0, 0)]);
    assert_eq!(status, RMD_OK);
    take_line_groups(display_list);
    set(&fonts, 0);
    drop(fonts);
    assert_eq!(released(), [2, 1, 1]);

    assert_eq!(
        set_break_iterator(None, Some(&iterators[1].iterator())),
        RMD_INVALID_ARGUMENT
    );
    assert_eq!(released(), [2, 2, 1]);
    assert_eq!(set_break_iterator(None, None), RMD_INVALID_ARGUMENT);
}

/// Returns the font of each glyph run of a display list's only line group, which holds one line.
fn run_fonts(display_list: *mut RmdDisplayList) -> Vec<u32> {
    let line_groups = take_line_groups(display_list);
    let line_group = &line_groups[0];
    assert_eq!(field(line_group, 16), 1);
    (0..field(line_group, 20) as usize)
        .map(|run| field(line_group, HEADER_LENGTH + LINE_LENGTH + RUN_LENGTH * run) & 0xFFFF)
        .collect()
}

#[test]
fn a_fallback_provider_can_add_the_font_it_picks_while_the_layout_that_asks_waits() {
    let _exclusive = exclusive();
    let latin = TestSource::new(tables());
    let greek = tables_mapping(&[[0x3A9, 0x3A9, 1]]);
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&latin.source(), &[]), (RMD_OK, 0));
    let provider = TestProvider::adding(fonts.state, Some(greek), None);
    assert_eq!(
        set_provider(fonts.state(), Some(&provider.provider())),
        RMD_OK
    );
    let lay_out = || {
        let (status, display_list) = fonts.lay_out("aΩa", &[run(0..4, 0, 0)]);
        assert_eq!(status, RMD_OK);
        run_fonts(display_list)
    };
    let laid_out: Vec<Vec<u32>> = thread::scope(|scope| {
        let threads: Vec<_> = (0..2).map(|_| scope.spawn(lay_out)).collect();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect()
    });
    let calls = provider.calls();
    assert!((1..=2).contains(&calls));
    assert!(laid_out.windows(2).all(|pair| pair[0] == pair[1]));
    let picked = laid_out[0][1];
    assert_eq!(laid_out[0], [0, picked, 0]);
    assert!((1..=2).contains(&picked));
    assert_eq!(lay_out(), [0, picked, 0]);
    assert_eq!(provider.calls(), calls);
    drop(fonts);
    assert_eq!(provider.contexts_released(), 1);
    assert_eq!(provider.added_contexts_released(), vec![1; calls]);
    assert_eq!(latin.contexts_released(), 1);
}

#[test]
fn a_cluster_that_the_picked_font_cannot_show_takes_a_font_that_the_cascade_list_adds() {
    let _exclusive = exclusive();
    let latin = TestSource::new(tables());
    let greek = tables_mapping(&[[0x3A9, 0x3A9, 1]]);
    let fonts = Fonts::new();
    assert_eq!(fonts.add(&latin.source(), &[]), (RMD_OK, 0));
    let provider = TestProvider::adding(fonts.state, Some(tables()), Some(greek));
    assert_eq!(
        set_provider(fonts.state(), Some(&provider.provider())),
        RMD_OK
    );
    let (status, display_list) = fonts.lay_out("aΩ", &[run(0..3, 0, 0)]);
    assert_eq!(status, RMD_OK);
    assert_eq!(run_fonts(display_list), [0, 2]);
    assert_eq!(provider.calls(), 2);
}

#[test]
fn a_character_that_a_font_maps_outside_its_character_set_takes_a_fallback_font() {
    let _exclusive = exclusive();
    let latin = TestSource::new(tables());
    let fonts = Fonts::new();
    let first_half = [RmdCodePointRange {
        first: 0x61,
        last: 0x6D,
    }];
    let mut index = MaybeUninit::new(u16::MAX);
    // SAFETY: `first_half` holds one readable value, and the source's callbacks keep the promises
    // of `RmdFontSource`.
    let status = unsafe {
        rmd_font_state_add_font(
            fonts.state(),
            Some(&latin.source()),
            10.0,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0,
            IDENTITY,
            first_half.as_ptr(),
            first_half.len(),
            false,
            None,
            Some(&mut index),
        )
    };
    // SAFETY: `rmd_font_state_add_font` writes its output before anything else.
    assert_eq!((status, unsafe { index.assume_init() }), (RMD_OK, 0));
    let provider = TestProvider::adding(fonts.state, Some(tables()), None);
    assert_eq!(
        set_provider(fonts.state(), Some(&provider.provider())),
        RMD_OK
    );
    let (status, display_list) = fonts.lay_out("az", &[run(0..2, 0, 0)]);
    assert_eq!(status, RMD_OK);
    assert_eq!(run_fonts(display_list), [0, 1]);
    assert_eq!(provider.calls(), 1);
}

#[test]
fn a_font_matrix_scales_the_advances_of_a_paragraph_with_a_language() {
    let _exclusive = exclusive();
    let source = TestSource::new(tables());
    let fonts = Fonts::new();
    let features = [RmdFeature {
        tag: u32::from_be_bytes(*b"tnum"),
        value: 1,
    }];
    let wide = RmdFontMatrix { a: 2.0, ..IDENTITY };
    let added = add_instance(
        fonts.state(),
        Some(&source.source()),
        &[],
        &features,
        wide,
        None,
    );
    assert_eq!(added, (RMD_OK, 0));
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 1));
    let language = "zh-Hans";
    let style = RmdParagraphStyle {
        language: language.as_ptr(),
        language_len: language.len(),
        ..STYLE
    };
    let right_edge = |font: u16| {
        let (status, display_list) =
            create(fonts.state(), b"abc", &[run(0..3, font, 0)], Some(&style));
        assert_eq!(status, RMD_OK);
        let line_groups = take_line_groups(display_list);
        f32::from_bits(field(&line_groups[0], 56 + 24))
    };
    assert_eq!((right_edge(0), right_edge(1)), (30.0, 15.0));
}

/// Asserts that a panic in each export that reads the geometry of a display list of the text `abc`
/// empties its outputs.
#[cfg(feature = "panic-injection")]
fn assert_injected_panics_empty_geometry(display_list: *mut RmdDisplayList) {
    let outcome = inject(Function::DisplayListClosestPosition, || {
        closest(display_list, 1.0, 1.0)
    });
    assert_eq!(outcome, (RMD_PANIC, RmdTextPosition::default()));
    let outcome = inject(Function::DisplayListCaretRect, || {
        caret(display_list, 1, RMD_AFFINITY_DOWNSTREAM)
    });
    assert_eq!(outcome, (RMD_PANIC, RmdRect::default()));
    let outcome = inject(Function::DisplayListSelectionRects, || {
        selection(display_list, 0..3, EVERYWHERE, 4)
    });
    assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));
    let outcome = inject(Function::DisplayListLineRects, || {
        line_rects(display_list, 0..3, EVERYWHERE)
    });
    assert_eq!(outcome, (RMD_PANIC, Vec::new()));
    let outcome = inject(Function::DisplayListGraphemeEdges, || {
        grapheme_edges(display_list, 0, 0, 4)
    });
    assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_layout_export_empties_its_outputs_and_frees_what_it_interrupts() {
    let _exclusive = exclusive();
    let mut state = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: `state` is aligned storage for a pointer.
    let status = inject(Function::FontStateCreate, || unsafe {
        rmd_font_state_create(Some(&mut state))
    });
    // SAFETY: `rmd_font_state_create` writes its output before anything else.
    let created = unsafe { state.assume_init() };
    assert_eq!((status, created), (RMD_PANIC, ptr::null_mut()));

    let source = TestSource::new(tables());
    let mut fonts = Fonts::new();
    let outcome = inject(Function::FontStateAddFont, || {
        fonts.add(&source.source(), &[])
    });
    assert_eq!(outcome, (RMD_PANIC, 0));
    assert_eq!(source.contexts_released(), 1);
    assert_eq!(fonts.add(&source.source(), &[]), (RMD_OK, 0));

    let outcome = inject(Function::GraphemeClusterEnds, || cluster_ends(b"ab", 2));
    assert_eq!(outcome, (RMD_PANIC, Vec::new(), 0));

    let runs = [run(0..3, 0, 0)];
    let outcome = inject(Function::DisplayListCreate, || fonts.lay_out("abc", &runs));
    assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    let (status, mut display_list) = fonts.lay_out("abc", &runs);
    assert_eq!(status, RMD_OK);

    let mut count = MaybeUninit::new(usize::MAX);
    // SAFETY: The display list came from `rmd_display_list_create` and has not been freed.
    let status = inject(Function::DisplayListLineGroupCount, || unsafe {
        rmd_display_list_line_group_count(display_list.as_ref(), Some(&mut count))
    });
    // SAFETY: `rmd_display_list_line_group_count` writes its output before anything else.
    assert_eq!((status, unsafe { count.assume_init() }), (RMD_PANIC, 0));
    let mut bytes = MaybeUninit::new(ptr::dangling());
    let mut len = MaybeUninit::new(usize::MAX);
    // SAFETY: As above.
    let status = inject(Function::DisplayListLineGroupBytes, || unsafe {
        rmd_display_list_line_group_bytes(
            display_list.as_ref(),
            0,
            Some(&mut bytes),
            Some(&mut len),
        )
    });
    // SAFETY: `rmd_display_list_line_group_bytes` writes its outputs before anything else.
    let outputs = unsafe { (bytes.assume_init(), len.assume_init()) };
    assert_eq!((status, outputs), (RMD_PANIC, (ptr::null(), 0)));
    assert_injected_panics_empty_geometry(display_list);
    let mut identities = [u32::MAX];
    let mut shown_as_source = |count: &mut MaybeUninit<usize>| {
        // SAFETY: The display list came from `rmd_display_list_create` and has not been freed,
        // and `identities` holds one writable value.
        unsafe {
            rmd_display_list_formulas_shown_as_source(
                display_list.as_ref(),
                identities.as_mut_ptr(),
                identities.len(),
                Some(count),
            )
        }
    };
    count = MaybeUninit::new(usize::MAX);
    let status = inject(Function::DisplayListFormulasShownAsSource, || {
        shown_as_source(&mut count)
    });
    // SAFETY: `rmd_display_list_formulas_shown_as_source` writes `*out_count` before anything
    // else.
    assert_eq!((status, unsafe { count.assume_init() }), (RMD_PANIC, 0));
    count = MaybeUninit::new(usize::MAX);
    let status = shown_as_source(&mut count);
    // SAFETY: As above.
    assert_eq!((status, unsafe { count.assume_init() }), (RMD_OK, 0));
    // SAFETY: The display list came from `rmd_display_list_create`, and nothing reads its bytes.
    let status = inject(Function::DisplayListFree, || unsafe {
        rmd_display_list_free(Some(&mut display_list))
    });
    assert_eq!((status, display_list), (RMD_PANIC, ptr::null_mut()));

    let provider = TestProvider::new();
    let replacement = TestProvider::new();
    assert_eq!(
        set_provider(fonts.state(), Some(&provider.provider())),
        RMD_OK
    );
    let status = inject(Function::FontStateSetFallbackProvider, || {
        set_provider(fonts.state(), Some(&replacement.provider()))
    });
    assert_eq!(status, RMD_PANIC);
    assert_eq!(replacement.contexts_released(), 1);
    assert_eq!(provider.contexts_released(), 0);

    let iterator = Arc::new(TestBreakIterator::default());
    let replacement = Arc::new(TestBreakIterator::default());
    assert_eq!(
        set_break_iterator(fonts.state(), Some(&iterator.iterator())),
        RMD_OK
    );
    let status = inject(Function::FontStateSetBreakIterator, || {
        set_break_iterator(fonts.state(), Some(&replacement.iterator()))
    });
    assert_eq!(status, RMD_PANIC);
    assert_eq!(replacement.contexts_released(), 1);
    assert_eq!(iterator.contexts_released(), 0);

    let mut state = mem::replace(&mut fonts.state, ptr::null_mut());
    // SAFETY: The state came from `rmd_font_state_create`, and nothing else frees it.
    let status = inject(Function::FontStateFree, || unsafe {
        rmd_font_state_free(Some(&mut state))
    });
    assert_eq!((status, state), (RMD_PANIC, ptr::null_mut()));
    assert_eq!(source.contexts_released(), 2);
    assert_eq!(provider.contexts_released(), 1);
    assert_eq!(iterator.contexts_released(), 1);
}
