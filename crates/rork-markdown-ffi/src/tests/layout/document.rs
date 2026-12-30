//! Tests that lay out documents through the exports.

use super::block_text::borrowed;
use super::job::{Made, OBJECT_BYTES, TestHost, call_again};
use super::*;
use crate::tests::content::{TestContent, take_patch};

const TEXT: RmdTextMetrics = RmdTextMetrics {
    point_size: 10.0,
    line_height: 10.0,
    paragraph_spacing: 8.0,
    block_spacing: 8.0,
};

const BLOCK: RmdBlockStyle = RmdBlockStyle {
    padding: RmdPadding {
        top: 0.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    },
    spacing_below: 8.0,
    has_background: false,
};

const VALUES: RmdDocumentStyleValues = RmdDocumentStyleValues {
    body: TEXT,
    table: TEXT,
    quoted_table: TEXT,
    code: TEXT,
    cell_padding: BLOCK.padding,
    row_border_width: 1.0,
    letter_height: 8.0,
    thematic_break_height: 1.0,
    code_header_baseline: f64::NAN,
    drawing_shift: 0.5,
    headings: [BLOCK; 6],
    code_block: BLOCK,
    formula: BLOCK,
    table_block: BLOCK,
    thematic_break: BLOCK,
    other: BLOCK,
    text_size: 3,
};

/// The options of a frame that lays out what it shows.
const OPTIONS: RmdVisibleAreaOptions = RmdVisibleAreaOptions {
    longest_element: 0,
    follows_anchor: false,
    is_shared: false,
};

/// The heights that hold a whole document.
pub(super) const EVERY_HEIGHT: Range<f64> = f64::NEG_INFINITY..f64::INFINITY;

/// Returns the status and the output of an export.
fn output<T>(call: impl FnOnce(Option<&mut MaybeUninit<T>>) -> RmdStatus) -> (RmdStatus, T) {
    let mut output = MaybeUninit::uninit();
    let status = call(Some(&mut output));
    // SAFETY: Every export writes its outputs before anything else.
    (status, unsafe { output.assume_init() })
}

/// Returns the output of an export that succeeds.
#[track_caller]
fn value<T>(call: impl FnOnce(Option<&mut MaybeUninit<T>>) -> RmdStatus) -> T {
    let (status, value) = output(call);
    assert_eq!(status, RMD_OK);
    value
}

/// Returns up to `capacity` values that an export writes, with its status and the number that it
/// gives.
fn list<T>(
    capacity: usize,
    call: impl FnOnce(*mut T, usize, Option<&mut MaybeUninit<usize>>) -> RmdStatus,
) -> (RmdStatus, Vec<T>, usize) {
    let mut values = Vec::with_capacity(capacity);
    let (status, count) = output(|count| call(values.as_mut_ptr(), capacity, count));
    // SAFETY: The export wrote as many values as fit.
    unsafe { values.set_len(count.min(capacity)) };
    (status, values, count)
}

/// A style from `rmd_document_style_create`, which is freed when it is dropped.
struct TestStyle(*mut RmdDocumentStyle);

impl TestStyle {
    /// Creates a style that counts its releases.
    fn new(released: &Arc<AtomicUsize>) -> Self {
        let host_style = Arc::into_raw(Arc::clone(released)).cast_mut().cast();
        // SAFETY: The values are readable, and `count_release` takes the pointer.
        Self(value(|style| unsafe {
            rmd_document_style_create(Some(&VALUES), host_style, Some(count_release), style)
        }))
    }

    fn get(&self) -> Option<&RmdDocumentStyle> {
        // SAFETY: Only `drop` frees the style.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for TestStyle {
    fn drop(&mut self) {
        // SAFETY: The style came from `rmd_document_style_create`.
        let status = unsafe { rmd_document_style_free(Some(&mut self.0)) };
        if !thread::panicking() {
            assert_eq!((status, self.0), (RMD_OK, ptr::null_mut()));
        }
    }
}

unsafe extern "C" fn count_release(counter: *mut c_void) {
    // SAFETY: The pointer came from an `Arc`, and the core releases it once.
    let released = unsafe { Arc::from_raw(counter.cast::<AtomicUsize>()) };
    released.fetch_add(1, Ordering::Relaxed);
}

/// Shows each code block in a language in a view, which is live for "a".
unsafe extern "C" fn code_view(
    _: *mut c_void,
    language: *const u8,
    length: usize,
) -> RmdCodeViewKind {
    // SAFETY: The core passes the bytes of the language or null.
    match unsafe { borrowed(language, length) } {
        [] => RMD_CODE_VIEW_NONE,
        b"a" => RMD_CODE_VIEW_LIVE,
        _ => RMD_CODE_VIEW_WHEN_CLOSED,
    }
}

unsafe extern "C" fn release_host(host: *mut c_void) {
    // SAFETY: `TestDocument::empty` made the pointer from a box, and the core releases it once.
    let host = unsafe { Box::from_raw(host.cast::<TestHost>()) };
    // SAFETY: The document is null or the one that releases this host, which still exists.
    if let Some(layout) = unsafe { host.document.as_ref() } {
        let refused = call_again(layout).map(|status| status == RMD_RECURSIVE_CALL);
        let count = refused.into_iter().map(usize::from).sum();
        host.refused.fetch_add(count, Ordering::Relaxed);
    }
}

/// A document that is 100 points wide with its host and its text, which are freed when it is
/// dropped.
pub(super) struct TestDocument {
    layout: *mut RmdDocumentLayout,
    host: *mut TestHost,
    parser: Host,
    content: TestContent,
    pub(super) released: Arc<AtomicUsize>,
    styles_released: Arc<AtomicUsize>,
}

impl TestDocument {
    /// Creates a document of a text that goes on.
    pub(super) fn new(markdown: &str) -> Self {
        let mut document = Self::empty();
        document.append(markdown);
        document
    }

    fn empty() -> Self {
        Self::with_host(TestHost::new())
    }

    /// Creates a document without text.
    pub(super) fn with_host(host: TestHost) -> Self {
        let released = Arc::clone(&host.released);
        let styles_released = Arc::default();
        let style = TestStyle::new(&styles_released);
        let host = Box::into_raw(Box::new(host));
        let callbacks = RmdDocumentCallbacks {
            layout: TestHost::callbacks_of(host),
            estimated_image_size: None,
            code_view: Some(code_view),
            appearance: None,
            release_context: Some(release_host),
        };
        // SAFETY: The callbacks take the host as their context, and the document frees it.
        let layout = value(|layout| unsafe {
            rmd_document_layout_create(100.0, style.get(), Some(&callbacks), layout)
        });
        Self {
            layout,
            host,
            parser: Host::with_flags(RMD_PARSER_MATH_ALL),
            content: TestContent::new(),
            released,
            styles_released,
        }
    }

    fn get(&self) -> Option<&RmdDocumentLayout> {
        // SAFETY: Only `drop` frees the document.
        unsafe { self.layout.as_ref() }
    }

    /// Returns the callbacks for a job of the document.
    pub(super) fn callbacks(&self) -> RmdLayoutCallbacks {
        TestHost::callbacks_of(self.host)
    }

    pub(super) fn host(&mut self) -> &mut TestHost {
        // SAFETY: The host lives as long as the document, and no callback runs now.
        unsafe { &mut *self.host }
    }

    pub(super) fn append(&mut self, markdown: &str) -> RmdDocumentLayoutChange {
        take_patch(self.parser.append(markdown.as_bytes()));
        let (status, change) = self.apply(false);
        assert_eq!(status, RMD_OK);
        change
    }

    fn apply(&mut self, is_complete: bool) -> (RmdStatus, RmdDocumentLayoutChange) {
        assert_eq!(self.content.update(&mut self.parser).0, RMD_OK);
        let mut update = self.content.document_update();
        // SAFETY: The document and the update are valid.
        let change = output(|change| unsafe {
            rmd_document_layout_apply(self.get(), update.as_ref(), false, is_complete, change)
        });
        // SAFETY: The update came from `rmd_document_update_create`.
        let status = unsafe { rmd_document_update_free(Some(&mut update)) };
        assert_eq!((status, update), (RMD_OK, ptr::null_mut()));
        change
    }

    /// Gives the document a style at its width.
    fn set_style(&self, style: &TestStyle, kept: RmdKeptFragments) {
        // SAFETY: The document and the style are valid.
        value(|change| unsafe {
            let layout = self.get();
            rmd_document_layout_set_width_and_style(layout, 100.0, style.get(), kept, change)
        });
    }

    pub(super) fn state(&self) -> RmdDocumentLayoutState {
        // SAFETY: The document is valid.
        value(|state| unsafe { rmd_document_layout_state(self.get(), state) })
    }

    pub(super) fn blocks(&self, heights: Range<f64>) -> Vec<RmdPlacedBlock> {
        let (status, blocks, _) = self.blocks_up_to(16, heights);
        assert_eq!(status, RMD_OK);
        blocks
    }

    fn blocks_up_to(
        &self,
        capacity: usize,
        heights: Range<f64>,
    ) -> (RmdStatus, Vec<RmdPlacedBlock>, usize) {
        let (start, end) = (heights.start, heights.end);
        // SAFETY: The document is valid, and `list` passes room for the capacity.
        list(capacity, |blocks, capacity, count| unsafe {
            rmd_document_layout_blocks(self.get(), start, end, 0, blocks, capacity, count)
        })
    }

    fn block(&self, id: u64) -> RmdPlacedBlock {
        // SAFETY: The document is valid.
        value(|block| unsafe { rmd_document_layout_block(self.get(), id, block) })
    }

    fn fragments(&self, heights: Range<f64>, draws: bool) -> Vec<RmdPlacedFragment> {
        let (start, end) = (heights.start, heights.end);
        // SAFETY: The document is valid, and `list` passes room for the capacity.
        let (status, fragments, count) = list(16, |fragments, capacity, count| unsafe {
            rmd_document_layout_fragments(self.get(), start, end, draws, fragments, capacity, count)
        });
        assert_eq!((status, fragments.len()), (RMD_OK, count));
        fragments
    }

    /// Returns what the host keeps for each element that is laid out, from top to bottom.
    pub(super) fn made(&self) -> Vec<&Made> {
        let fragments = self.fragments(EVERY_HEIGHT, false).into_iter();
        // SAFETY: The objects came from the host, and the document keeps them until it changes.
        let made = fragments.map(|fragment| unsafe { &*fragment.object.cast::<Made>() });
        made.collect()
    }

    pub(super) fn layout_visible(
        &self,
        heights: Range<f64>,
    ) -> (RmdStatus, RmdDocumentLayoutChange) {
        let (start, end) = (heights.start, heights.end);
        // SAFETY: The document is valid.
        output(|change| unsafe {
            rmd_document_layout_layout_visible(self.get(), start, end, Some(&OPTIONS), change)
        })
    }

    pub(super) fn take_job(&self, is_first_screen: bool) -> *mut RmdLayoutJob {
        // SAFETY: The document is valid.
        value(|job| unsafe { rmd_document_layout_take_job(self.get(), is_first_screen, job) })
    }

    /// Runs a job of the document and installs its results.
    pub(super) fn run(&mut self, mut job: *mut RmdLayoutJob) -> RmdDocumentLayoutChange {
        assert!(!job.is_null(), "The document has a job.");
        let callbacks = self.callbacks();
        // SAFETY: The job came from the document, and the callbacks take the host as their context.
        unsafe {
            assert_eq!(rmd_layout_job_run(job.as_mut(), Some(&callbacks)), RMD_OK);
            let change =
                value(|change| rmd_document_layout_install(self.get(), job.as_mut(), change));
            assert_eq!(rmd_layout_job_free(Some(&mut job)), RMD_OK);
            change
        }
    }

    /// Takes the events of the code blocks, up to `capacity` in a call.
    fn events(&self, capacity: usize) -> Vec<RmdCodeEvent> {
        // SAFETY: The document is valid, and `list` passes room for the capacity.
        let (status, events, count) = list(capacity, |events, capacity, count| unsafe {
            rmd_document_layout_take_events(self.get(), events, capacity, count)
        });
        assert_eq!((status, events.len()), (RMD_OK, count));
        events
    }

    fn free(&mut self) -> RmdStatus {
        // SAFETY: The document came from `rmd_document_layout_create`.
        unsafe { rmd_document_layout_free(Some(&mut self.layout)) }
    }
}

impl Drop for TestDocument {
    fn drop(&mut self) {
        let status = self.free();
        if !thread::panicking() {
            assert_eq!((status, self.layout), (RMD_OK, ptr::null_mut()));
        }
    }
}

/// Returns the block and the element that an object shows.
fn place(fragment: &RmdPlacedFragment) -> (u64, usize) {
    // SAFETY: The object came from the host, and the document keeps it.
    unsafe { &*fragment.object.cast::<Made>() }.place
}

/// Returns a paragraph of `count` lines that are 10 points high in a document of 100 points.
fn paragraph(count: usize) -> String {
    let mut text = vec!["abcdefghij klmnopqr"; count].join("\\\n");
    text.push_str("\n\n");
    text
}

#[test]
fn a_document_gives_the_places_of_what_a_view_shows() {
    let _exclusive = exclusive();
    let mut document = TestDocument::empty();
    let change = document.append("# a\n\nbc\n\nde\n");
    assert_eq!(change.earlier_height.to_bits(), 0.0_f64.to_bits());
    let state = document.state();
    assert!(state.needs_first_layout && state.goes_on_from_top && state.needs_job);
    assert!(document.fragments(EVERY_HEIGHT, true).is_empty());
    // SAFETY: The document is valid.
    let needs_layout = |document: &TestDocument| unsafe {
        value(|out| rmd_document_layout_needs_layout(document.get(), 0.0, 30.0, out))
    };
    assert!(needs_layout(&document));
    assert_eq!(document.layout_visible(0.0..30.0).0, RMD_OK);
    assert!(!needs_layout(&document));

    let blocks = document.blocks(EVERY_HEIGHT);
    let tops: Vec<_> = blocks.iter().map(|block| block.top).collect();
    assert_eq!(tops, [0.0, 18.0, 36.0]);
    let heading = document.block(blocks[0].id);
    assert_eq!((heading.kind, heading.height), (RMD_RECORD_HEADING, 10.0));
    assert_eq!((heading.fragment_count, heading.element_count), (1, 1));
    assert!(heading.shows_latest_text && !heading.is_in_view);
    let host_style = Arc::as_ptr(&document.styles_released);
    assert_eq!(heading.style.cast_const().cast(), host_style);
    let (status, first, count) = document.blocks_up_to(2, EVERY_HEIGHT);
    assert_eq!((status, first.len(), count), (RMD_OK, 2, 3));

    let fragments = document.fragments(0.0..20.0, false);
    let ids: Vec<_> = fragments.iter().map(place).collect();
    assert_eq!(ids, [(blocks[0].id, 0), (blocks[1].id, 0)]);
    let levels: Vec<_> = fragments.iter().map(|item| item.heading_level).collect();
    assert_eq!(levels, [1, 0]);
    assert_eq!(document.block(u64::MAX).version, 0);
}

#[test]
fn a_document_tells_how_far_its_text_reaches() {
    for (text, fills_width) in [("a\n", false), ("a\n\n---\n", true)] {
        let document = TestDocument::new(text);
        assert_eq!(document.layout_visible(0.0..100.0).0, RMD_OK);
        // SAFETY: The document is valid.
        let extent = value(|extent| unsafe { rmd_document_layout_extent(document.get(), extent) });
        assert_eq!((extent.left, extent.fills_width), (0.0, fills_width));
        assert_eq!(extent.right < 100.0, !fills_width);
    }
}

#[test]
fn a_fragment_leads_to_its_neighbors() {
    let _exclusive = exclusive();
    let document = TestDocument::new("a\n\nb\n");
    assert_eq!(document.layout_visible(0.0..30.0).0, RMD_OK);
    let ids: Vec<_> = document.fragments(EVERY_HEIGHT, true);
    let ids: Vec<_> = ids.iter().map(|fragment| fragment.id).collect();
    // SAFETY: The document and the ids are valid.
    let (below, above) = unsafe {
        (
            |id: Option<&RmdFragmentId>| {
                value(|out| rmd_document_layout_fragment_below(document.get(), id, out))
            },
            |id: Option<&RmdFragmentId>| {
                value(|out| rmd_document_layout_fragment_above(document.get(), id, out))
            },
        )
    };
    assert_eq!((below(None).id, above(None).id), (ids[0], ids[1]));
    assert_eq!(below(Some(&ids[0])).id, ids[1]);
    assert_eq!(above(Some(&ids[1])).id, ids[0]);
    assert_eq!(below(Some(&ids[1])).serial, 0);
    // SAFETY: As above.
    let known = value(|out| unsafe { rmd_document_layout_fragment(document.get(), ids[1], out) });
    assert_eq!((known.id, known.top), (ids[1], 18.0));
}

#[test]
fn a_job_lays_out_the_blocks_that_wait() {
    let _exclusive = exclusive();
    let mut document = TestDocument::new(&paragraph(30).repeat(2));
    document.host().steps = 0;
    assert_eq!(document.layout_visible(0.0..50.0).0, RMD_OK);
    assert!(document.state().has_waiting_blocks);
    assert!(document.take_job(true).is_null());
    document.host().steps = usize::MAX;
    let job = document.take_job(false);
    document.run(job);
    let state = document.state();
    assert!(!state.needs_job && !state.has_waiting_blocks);
    let blocks = document.blocks(EVERY_HEIGHT);
    assert!(blocks.iter().all(|block| block.shows_latest_text));
    let job = document.take_job(false);
    assert!(job.is_null());
    // SAFETY: The document is valid, and null arguments need nothing else.
    let status = output(|change| unsafe {
        rmd_document_layout_install(document.get(), job.as_mut(), change)
    });
    assert_eq!(status.0, RMD_INVALID_ARGUMENT);
}

#[test]
fn the_first_screen_of_a_document_that_waited_for_its_blocks_has_a_job() {
    let _exclusive = exclusive();
    let mut document = TestDocument::empty();
    let counts = RmdTextCounts {
        half_ems: 40,
        lines: 2,
        paragraphs: 2,
    };
    // SAFETY: The document is valid.
    unsafe {
        let layout = document.get();
        value(|change| rmd_document_layout_wait_for_blocks(layout, counts, change));
        let area = RmdVisibleArea {
            anchor: 0.0,
            height: 50.0,
            scroll_end_start: 1.0,
            scroll_end_end: 0.0,
            has_selection: false,
            first_selected: RmdFragmentId::default(),
            last_selected: RmdFragmentId::default(),
        };
        let status = rmd_document_layout_set_visible_area(layout, Some(&area));
        assert_eq!(status, RMD_OK);
    }
    assert!(document.state().waits_for_text);
    document.append("a\n\nb\n");
    let job = document.take_job(true);
    assert!(document.state().waits_for_first_screen);
    let generation = document.state().generation;
    document.run(job);
    assert!(!document.state().waits_for_first_screen);
    assert_eq!(document.fragments(EVERY_HEIGHT, true).len(), 2);
    // SAFETY: The document is valid.
    let status = unsafe { rmd_document_layout_did_show_first_screen(document.get(), generation) };
    assert_eq!(status, RMD_OK);
}

#[test]
fn a_new_style_keeps_the_earlier_one_for_the_blocks_that_show_it() {
    let _exclusive = exclusive();
    let mut document = TestDocument::new("a\n\nb\n");
    assert_eq!(document.layout_visible(0.0..30.0).0, RMD_OK);
    let earlier = document.blocks(EVERY_HEIGHT)[0].style;
    let released = Arc::default();
    let style = TestStyle::new(&released);
    // SAFETY: The document and the style are valid.
    unsafe {
        assert_eq!(rmd_document_layout_did_draw(document.get()), RMD_OK);
        let (all, layout) = (RMD_KEPT_FRAGMENTS_ALL, document.get());
        value(|change| {
            rmd_document_layout_set_width_and_style(layout, 50.0, style.get(), all, change)
        });
    }
    drop(style);
    assert_eq!(document.blocks(EVERY_HEIGHT)[0].style, earlier);
    assert_eq!(document.styles_released.load(Ordering::Relaxed), 0);
    let job = document.take_job(false);
    document.run(job);
    let latest: *const AtomicUsize = Arc::as_ptr(&released);
    assert_eq!(
        document.blocks(EVERY_HEIGHT)[0].style,
        latest.cast_mut().cast()
    );
    assert_eq!(document.styles_released.load(Ordering::Relaxed), 1);
    assert_eq!(document.free(), RMD_OK);
    assert_eq!(released.load(Ordering::Relaxed), 1);
}

#[test]
fn fragments_are_current_again_in_the_style_that_they_have() {
    let _exclusive = exclusive();
    let document = TestDocument::new("a\n");
    let styles = [
        TestStyle::new(&Arc::default()),
        TestStyle::new(&Arc::default()),
    ];
    document.set_style(&styles[0], RMD_KEPT_FRAGMENTS_NONE);
    assert_eq!(document.layout_visible(0.0..30.0).0, RMD_OK);
    // SAFETY: The document is valid.
    let status = unsafe { rmd_document_layout_did_draw(document.get()) };
    assert_eq!(status, RMD_OK);
    let is_current = || {
        // SAFETY: The document is valid.
        value(|out| unsafe {
            rmd_document_layout_has_current_layout(document.get(), 0.0, 30.0, out)
        })
    };
    document.set_style(&styles[1], RMD_KEPT_FRAGMENTS_ALL);
    assert!(!is_current());
    document.set_style(&styles[0], RMD_KEPT_FRAGMENTS_ALL);
    assert!(is_current());
}

#[test]
fn documents_that_shared_a_style_release_it() {
    let _exclusive = exclusive();
    let documents = [TestDocument::new("a\n"), TestDocument::new("a\n")];
    let released = Arc::default();
    let (shared, latest) = (TestStyle::new(&released), TestStyle::new(&Arc::default()));
    for document in &documents {
        document.set_style(&shared, RMD_KEPT_FRAGMENTS_NONE);
    }
    drop(shared);
    let counts = documents.each_ref().map(|document| {
        document.set_style(&latest, RMD_KEPT_FRAGMENTS_NONE);
        released.load(Ordering::Relaxed)
    });
    assert_eq!(counts, [0, 1]);
}

/// Drops the blocks of a document, and takes them with the number of their bytes.
fn drop_blocks(document: &TestDocument) -> (*mut RmdDroppedLayouts, usize) {
    // SAFETY: The document is valid.
    value(|change| unsafe {
        rmd_document_layout_wait_for_blocks(document.get(), RmdTextCounts::default(), change)
    });
    assert!(document.state().has_dropped);
    let dropped = take_dropped(document);
    assert!(!document.state().has_dropped);
    dropped
}

fn take_dropped(document: &TestDocument) -> (*mut RmdDroppedLayouts, usize) {
    let mut byte_count = MaybeUninit::uninit();
    // SAFETY: The document is valid.
    let dropped = value(|out| unsafe {
        rmd_document_layout_take_dropped(document.get(), out, Some(&mut byte_count))
    });
    // SAFETY: The call writes its outputs before anything else.
    (dropped, unsafe { byte_count.assume_init() })
}

/// Lets go of what a document dropped piece by piece, and returns the bytes of each piece.
fn release_all(mut dropped: *mut RmdDroppedLayouts, mut after_each: impl FnMut()) -> Vec<usize> {
    let mut byte_counts = Vec::new();
    let mut is_empty = MaybeUninit::new(false);
    // SAFETY: The call writes its outputs before anything else.
    while !unsafe { is_empty.assume_init() } {
        // SAFETY: Nothing else uses what the document dropped.
        byte_counts.push(value(|count| unsafe {
            rmd_dropped_layouts_release_next(dropped.as_mut(), count, Some(&mut is_empty))
        }));
        after_each();
    }
    // SAFETY: As above.
    let status = unsafe { rmd_dropped_layouts_free(Some(&mut dropped)) };
    assert_eq!((status, dropped), (RMD_OK, ptr::null_mut()));
    byte_counts
}

#[test]
fn dropped_blocks_go_back_one_by_one() {
    let _exclusive = exclusive();
    let mut document = TestDocument::new("- a\n- b\n\nc\n");
    assert_eq!(document.layout_visible(0.0..60.0).0, RMD_OK);
    assert_eq!(take_dropped(&document), (ptr::null_mut(), 0));
    let (dropped, byte_count) = drop_blocks(&document);
    assert_eq!(byte_count, 3 * OBJECT_BYTES);
    assert_eq!(document.free(), RMD_OK);
    assert_eq!(document.released.load(Ordering::Relaxed), 0);
    let mut released = Vec::new();
    let byte_counts = release_all(dropped, || {
        released.push(document.released.load(Ordering::Relaxed));
    });
    assert_eq!(byte_counts, [OBJECT_BYTES, 2 * OBJECT_BYTES]);
    assert_eq!(released, [1, 3]);
}

#[test]
fn dropped_elements_without_a_fragment_count_their_text() {
    let _exclusive = exclusive();
    let [short, long] = ["More", "More text"].map(|hidden| {
        let mut document = TestDocument::new(&format!("Some text\n\n{hidden}\n"));
        document.host().steps = 0;
        assert_eq!(document.layout_visible(0.0..10.0).0, RMD_OK);
        let (dropped, byte_count) = drop_blocks(&document);
        let byte_counts = release_all(dropped, || {});
        assert_eq!(byte_counts.iter().sum::<usize>(), byte_count);
        assert_eq!(byte_counts.last(), Some(&OBJECT_BYTES));
        byte_count
    });
    assert_eq!(long - short, 2 * " text".len());
}

#[test]
fn what_a_document_dropped_is_freed_at_once_too() {
    let _exclusive = exclusive();
    let document = TestDocument::new("a\n\nb\n");
    assert_eq!(document.layout_visible(0.0..30.0).0, RMD_OK);
    // SAFETY: The document is valid, and nothing else uses what it dropped.
    let status = unsafe {
        let counts = RmdTextCounts::default();
        value(|change| rmd_document_layout_wait_for_blocks(document.get(), counts, change));
        let mut byte_count = MaybeUninit::uninit();
        let mut dropped = value(|out| {
            rmd_document_layout_take_dropped(document.get(), out, Some(&mut byte_count))
        });
        rmd_dropped_layouts_free(Some(&mut dropped))
    };
    assert_eq!(
        (status, document.released.load(Ordering::Relaxed)),
        (RMD_OK, 2)
    );
}

#[test]
fn a_document_gives_back_the_objects_of_the_lines_that_it_discards() {
    let _exclusive = exclusive();
    let mut document = TestDocument::new("a\n\nb\n");
    assert_eq!(document.layout_visible(0.0..30.0).0, RMD_OK);
    let shown = document.fragments(EVERY_HEIGHT, false);
    // SAFETY: The document is valid.
    let status = unsafe { rmd_document_layout_discard_lines(document.get()) };
    assert_eq!(status, RMD_OK);
    let (dropped, byte_count) = take_dropped(&document);
    assert_eq!(byte_count, 2 * OBJECT_BYTES);
    release_all(dropped, || {});
    assert_eq!(document.released.load(Ordering::Relaxed), 2);
    let places = |fragments: &[RmdPlacedFragment]| {
        let places = fragments.iter().map(|item| (item.serial, item.top));
        places.collect::<Vec<_>>()
    };
    let lacking = document.fragments(EVERY_HEIGHT, false);
    assert!(lacking.iter().all(|fragment| fragment.object.is_null()));
    assert_eq!(places(&lacking), places(&shown));

    assert!(!document.state().needs_job);
    // SAFETY: As above.
    let status = unsafe { rmd_document_layout_restore_lines(document.get()) };
    assert_eq!(status, RMD_OK);
    let job = document.take_job(false);
    document.run(job);
    let fragments = document.fragments(EVERY_HEIGHT, false);
    assert_eq!(places(&fragments), places(&shown));
    assert_eq!(document.made().len(), 2);
    assert!(fragments.iter().all(|fragment| !fragment.object.is_null()));
}

#[test]
fn documents_with_the_same_text_share_what_one_of_them_laid_out() {
    let _exclusive = exclusive();
    let first = TestDocument::new("a\n\nb\n");
    assert_eq!(first.layout_visible(0.0..30.0).0, RMD_OK);
    let mut second = TestDocument::new("a\n\nb\n");
    // SAFETY: The documents and the stores are valid, and nothing reads the stores after the free.
    unsafe {
        let mut shared = value(|recent| rmd_recent_layouts_create(recent));
        let mut recent = value(|recent| rmd_recent_layouts_create(recent));
        let byte_count =
            value(|count| rmd_document_layout_share_blocks(first.get(), shared.as_ref(), count));
        assert_eq!(byte_count, 2 * OBJECT_BYTES);
        let status = rmd_recent_layouts_add(recent.as_ref(), shared.as_ref());
        assert_eq!(status, RMD_OK);
        let status = rmd_recent_layouts_add(recent.as_ref(), recent.as_ref());
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        value(|change| rmd_document_layout_layout_from_top(second.get(), recent.as_ref(), change));
        for store in [&mut shared, &mut recent] {
            assert_eq!(rmd_recent_layouts_free(Some(store)), RMD_OK);
            assert!(store.is_null());
        }
    }
    let objects = |document: &TestDocument| -> Vec<_> {
        let fragments = document.fragments(EVERY_HEIGHT, true);
        fragments.iter().map(|fragment| fragment.object).collect()
    };
    assert_eq!(objects(&first).len(), 2);
    assert_eq!(objects(&second), objects(&first));
    assert_eq!(second.host().requests, []);
}

#[test]
fn a_view_of_the_app_shows_a_code_block() {
    let _exclusive = exclusive();
    let document = TestDocument::new("```a\nb\n```\n\n```c\nd\n```\n\ne\n");
    assert_eq!(document.events(4), []);
    // SAFETY: The document is valid.
    value(|change| unsafe { rmd_document_layout_code_views_changed(document.get(), true, change) });
    let blocks = document.blocks(EVERY_HEIGHT);
    assert_eq!((blocks[0].is_in_view, blocks[1].is_in_view), (true, false));
    let first = document.events(1);
    assert!(document.state().has_events);
    let events: Vec<_> = first.into_iter().chain(document.events(8)).collect();
    assert!(!document.state().has_events);
    let kinds: Vec<_> = events
        .iter()
        .map(|event| (event.kind, event.view))
        .collect();
    let expected = [
        (RMD_CODE_EVENT_VIEW_ADDED, RMD_CODE_VIEW_LIVE),
        (RMD_CODE_EVENT_CLOSED, RMD_CODE_VIEW_NONE),
        (RMD_CODE_EVENT_VIEW_ADDED, RMD_CODE_VIEW_WHEN_CLOSED),
    ];
    assert_eq!(kinds, expected);

    let layout = document.get();
    let heights = blocks[..2].iter().map(|block| RmdViewHeight {
        block: block.id,
        height: 70.0,
    });
    let heights: Vec<_> = heights.collect();
    // SAFETY: The document is valid, and the array holds as many heights as its count tells.
    unsafe {
        let (block, serial) = (events[2].block, events[2].serial);
        value(|change| rmd_document_layout_view_is_ready(layout, block, serial, change));
        let is_estimated = || value(|out| rmd_document_layout_is_height_estimated(layout, out));
        assert!(is_estimated());
        assert!(value(|out| {
            rmd_document_layout_awaits_heights_for_width(layout, out)
        }));
        assert_eq!(document.layout_visible(0.0..300.0).0, RMD_OK);
        assert!(is_estimated());
        value(|change| {
            rmd_document_layout_set_view_heights(layout, heights.as_ptr(), heights.len(), change)
        });
        assert!(!is_estimated());
        assert!(!value(|out| {
            rmd_document_layout_awaits_heights_for_width(layout, out)
        }));
        let ids = [blocks[0].id];
        value(|change| rmd_document_layout_measure_views_again(layout, ids.as_ptr(), 1, change));
        assert!(is_estimated());
    }
    let shown = document.blocks(EVERY_HEIGHT);
    assert_eq!((shown[1].is_in_view, shown[1].height), (true, 70.0));
}

#[test]
fn a_code_block_loses_its_colors_only_when_a_highlighted_line_changes() {
    let _exclusive = exclusive();
    let mut document = TestDocument::new("```\na\nb\nc");
    assert_eq!(document.layout_visible(0.0..300.0).0, RMD_OK);
    let id = document.blocks(EVERY_HEIGHT)[0].id;
    assert!(!document.state().needs_job);
    let highlight = |document: &TestDocument, line_count: usize| {
        // SAFETY: The document is valid.
        let status = unsafe {
            rmd_document_layout_set_highlighted_lines(document.get(), id, true, line_count)
        };
        assert_eq!(status, RMD_OK);
    };
    highlight(&document, 2);
    // SAFETY: The document is valid.
    let status = unsafe { rmd_document_layout_code_colors_changed(document.get(), id, 0, true) };
    assert_eq!((status, document.state().needs_job), (RMD_OK, true));
    document.append("d");
    assert_eq!(document.events(4), []);
    highlight(&document, 3);
    document.append("e");
    let events = document.events(4);
    assert_eq!(events.len(), 1);
    let (kind, block) = (events[0].kind, events[0].block);
    assert_eq!((kind, block), (RMD_CODE_EVENT_COLORS_DROPPED, id));
}

/// Returns the text of the first element of a block.
fn text_of(document: &TestDocument, block: u64) -> Vec<u16> {
    // SAFETY: The document is valid, and nothing reads its element after the free.
    unsafe {
        let mut element = value(|out| rmd_document_layout_element(document.get(), block, 0, out));
        let contents = value(|out| rmd_text_element_contents(element.as_ref(), out));
        let text = borrowed(contents.text, contents.text_length).to_vec();
        assert_eq!(rmd_text_element_free(Some(&mut element)), RMD_OK);
        text
    }
}

#[test]
fn a_document_gives_the_code_of_its_code_blocks() {
    let _exclusive = exclusive();
    let document = TestDocument::new("a\n\n> ```\n> b\n>\n> c\n> ```\n");
    let blocks = document.blocks(EVERY_HEIGHT);
    let code = |id, capacity| {
        // SAFETY: The document is valid, and `list` passes room for the capacity.
        list(capacity, |code, capacity, count| unsafe {
            rmd_document_layout_code(document.get(), id, code, capacity, count)
        })
    };
    let (none, text) = (Vec::new(), "b\n\nc".encode_utf16().collect::<Vec<_>>());
    assert_eq!(code(blocks[0].id, 8), (RMD_OK, none.clone(), 0));
    assert_eq!(code(u64::MAX, 8), (RMD_OK, none.clone(), 0));
    assert_eq!(code(blocks[1].id, 8), (RMD_OK, text.clone(), 4));
    assert_eq!(code(blocks[1].id, 2), (RMD_OK, text[..2].to_vec(), 4));
    assert_eq!(code(blocks[1].id, 0), (RMD_OK, none, 4));
}

#[test]
fn an_element_of_a_document_outlives_it() {
    let _exclusive = exclusive();
    let document = TestDocument::new("ab\n");
    let blocks = document.blocks(EVERY_HEIGHT);
    let element = |block: u64, index: usize| {
        // SAFETY: The document is valid.
        value(|out| unsafe { rmd_document_layout_element(document.get(), block, index, out) })
    };
    let mut taken = element(blocks[0].id, 0);
    assert!(element(blocks[0].id, 1).is_null());
    assert!(element(u64::MAX, 0).is_null());
    drop(document);
    // SAFETY: The document gave the element, and nothing reads it after the free.
    unsafe {
        let contents = value(|out| rmd_text_element_contents(taken.as_ref(), out));
        let text = borrowed(contents.text, contents.text_length);
        assert_eq!(text, [97, 98]);
        assert_eq!(rmd_text_element_free(Some(&mut taken)), RMD_OK);
    }
}

#[test]
fn an_update_outlives_its_content() {
    let _exclusive = exclusive();
    let mut document = TestDocument::empty();
    take_patch(document.parser.append(b"a\n"));
    assert_eq!(document.content.update(&mut document.parser).0, RMD_OK);
    let mut update = document.content.document_update();
    document.content = TestContent::new();
    // SAFETY: The document and the update are valid, and nothing reads the update after the free.
    unsafe {
        let layout = document.get();
        value(|out| rmd_document_layout_apply(layout, update.as_ref(), false, true, out));
        assert_eq!(rmd_document_update_free(Some(&mut update)), RMD_OK);
    }
    assert_eq!(
        text_of(&document, document.blocks(EVERY_HEIGHT)[0].id),
        [97]
    );
}

#[test]
fn a_card_in_a_quote_tells_where_it_lies() {
    let _exclusive = exclusive();
    let document = TestDocument::new("> ```\n> a\n> ```\n");
    let blocks = document.blocks(EVERY_HEIGHT);
    assert_eq!(blocks[0].card, RMD_CARD_CODE);
    let mut place = MaybeUninit::uninit();
    let mut card = |id, capacity| {
        // SAFETY: The document is valid, and `list` passes room for the capacity.
        let rules = list(capacity, |rules, capacity, count| unsafe {
            let place = Some(&mut place);
            rmd_document_layout_card_place(document.get(), id, place, rules, capacity, count)
        });
        // SAFETY: The call writes its outputs before anything else.
        (unsafe { place.assume_init() }, rules)
    };
    let (place, (status, rules, count)) = card(blocks[0].id, 4);
    assert_eq!((status, count), (RMD_OK, 1));
    assert_eq!((place.left, place.right), (place.leading_inset, 100.0));
    assert_eq!((place.left, place.needs_height), (16.0, false));
    assert_eq!((rules[0].record, rules[0].distance), (0, 0.0));
    assert_eq!(card(blocks[0].id, 0).1.2, 1);
    assert_eq!(card(u64::MAX, 4).1.0, RMD_INVALID_ARGUMENT);
}

#[test]
fn a_call_from_a_callback_leaves_the_document_as_it_is() {
    let _exclusive = exclusive();
    let mut document = TestDocument::new("a\n\n> ```\n> b\n> ```\n");
    let layout = document.layout;
    document.host().document = layout;
    assert_eq!(document.layout_visible(0.0..5.0).0, RMD_OK);
    let nested = mem::take(&mut document.host().nested);
    assert_ne!(nested, []);
    assert!(nested.iter().all(|&status| status == RMD_RECURSIVE_CALL));
    let ids: Vec<_> = document.blocks(EVERY_HEIGHT);
    assert_eq!(ids.len(), 2);

    let released = Arc::default();
    let style = TestStyle::new(&released);
    // SAFETY: The document and the style are valid.
    unsafe {
        let (none, layout) = (RMD_KEPT_FRAGMENTS_NONE, document.get());
        value(|change| {
            rmd_document_layout_set_width_and_style(layout, 80.0, style.get(), none, change)
        });
        document.host().nested.clear();
        let (id, place) = (ids[1].id, &mut MaybeUninit::uninit());
        let (status, ..) = list(4, |rules, capacity, count| {
            rmd_document_layout_card_place(document.get(), id, Some(place), rules, capacity, count)
        });
        assert_eq!(status, RMD_OK);
    }
    let nested = mem::take(&mut document.host().nested);
    assert!(nested.iter().all(|&status| status == RMD_RECURSIVE_CALL));
    assert_ne!(nested, []);
    let refused = Arc::clone(&document.host().refused);
    assert_eq!(document.free(), RMD_OK);
    assert_eq!(refused.load(Ordering::Relaxed), 2);
}

#[test]
fn the_document_exports_need_their_arguments() {
    let _exclusive = exclusive();
    let document = TestDocument::new("a\n");
    let layout = document.get();
    let nan = f64::NAN;
    let (invalid, null) = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    let style = TestStyle::new(&Arc::default());
    let unknown = RMD_KEPT_FRAGMENTS_NONE + 1;
    // SAFETY: Null arguments need nothing else, and the other ones are valid.
    unsafe {
        let outcome = output(|out| rmd_document_layout_create(1.0, style.get(), None, out));
        assert_eq!(outcome, (invalid, null));
        let released = Arc::<AtomicUsize>::default();
        let mut callbacks = TestHost::callbacks_of(ptr::null_mut());
        callbacks.context = Arc::into_raw(Arc::clone(&released)).cast_mut().cast();
        callbacks.sources = None;
        let callbacks = RmdDocumentCallbacks {
            layout: callbacks,
            estimated_image_size: None,
            code_view: None,
            appearance: None,
            release_context: Some(count_release),
        };
        let outcome =
            output(|out| rmd_document_layout_create(1.0, style.get(), Some(&callbacks), out));
        assert_eq!(outcome, (invalid, null));
        assert_eq!(released.load(Ordering::Relaxed), 1);
        for (width, kept) in [(nan, RMD_KEPT_FRAGMENTS_ALL), (1.0, unknown)] {
            let (status, change) = output(|out| {
                rmd_document_layout_set_width_and_style(layout, width, style.get(), kept, out)
            });
            assert_eq!(status, invalid);
            assert!(change.anchor_shift.is_nan() && change.earlier_height.is_nan());
            let height =
                |out: Option<&mut _>| rmd_document_layout_height_at_width(layout, width, kept, out);
            assert_eq!(output(height), (invalid, 0.0));
        }
        assert_eq!(document.layout_visible(nan..1.0).0, invalid);
        assert_eq!(document.blocks_up_to(1, 0.0..nan).0, invalid);
        let status =
            output(|out| rmd_document_layout_blocks(layout, 0.0, 1.0, 0, ptr::null_mut(), 1, out));
        assert_eq!(status, (invalid, 0));
        let status =
            output(|out| rmd_document_layout_set_view_heights(layout, ptr::null(), 1, out));
        assert_eq!(status.0, invalid);
        let (status, state) = output(|out| rmd_document_layout_state(None, out));
        assert_eq!(
            (status, state),
            (invalid, RmdDocumentLayoutState::default())
        );
        assert_eq!(rmd_document_layout_did_draw(None), invalid);
        assert_eq!(rmd_document_layout_set_visible_area(layout, None), invalid);
        assert_eq!(rmd_document_layout_free(None), invalid);
        assert_eq!(rmd_document_layout_free(Some(&mut ptr::null_mut())), RMD_OK);
        let values = RmdDocumentStyleValues {
            letter_height: nan,
            ..VALUES
        };
        let released = Arc::<AtomicUsize>::default();
        let host_style = Arc::into_raw(Arc::clone(&released)).cast_mut().cast();
        let outcome = output(|out| {
            rmd_document_style_create(Some(&values), host_style, Some(count_release), out)
        });
        assert_eq!(outcome, (invalid, ptr::null_mut()));
        assert_eq!(released.load(Ordering::Relaxed), 1);
    }
}

#[cfg(feature = "panic-injection")]
#[test]
fn a_panic_poisons_a_document() {
    let _exclusive = exclusive();
    let mut document = TestDocument::new("a\n");
    let change = inject(Function::DocumentLayoutLayoutVisible, || {
        document.layout_visible(0.0..30.0)
    });
    assert_eq!(change.0, RMD_PANIC);
    assert!(change.1.anchor_shift.is_nan() && change.1.earlier_height.is_nan());
    assert_eq!(document.layout_visible(0.0..30.0).0, RMD_POISONED);
    // SAFETY: The document is valid.
    let state = output(|state| unsafe { rmd_document_layout_state(document.get(), state) });
    assert_eq!(state, (RMD_POISONED, RmdDocumentLayoutState::default()));
    assert_eq!(document.apply(true).0, RMD_POISONED);
    assert_eq!(document.free(), RMD_OK);
}
