//! Tests of the callbacks that lay out the elements of a document, and of the jobs that call them.

use std::cell::Cell;

use super::block_text::{
    VALUES, bounds_of_bullet, contents as text_contents, create_style, find_font, free,
};
use super::document::{EVERY_HEIGHT, TestDocument, output};
use super::fragment::contents as fragment_contents;
use super::*;

/// How many bytes the host says that an object takes.
pub(super) const OBJECT_BYTES: usize = 100;

/// What a test host keeps for an element.
pub(super) struct Made {
    /// The id of the block and the index of the element.
    pub(super) place: (u64, usize),
    text: *mut RmdAttributedText,
    pub(super) fragment: Cell<*mut RmdLayoutFragment>,
    metrics: RmdFragmentMetrics,
    simplification: RmdSimplification,
    /// What reading the measures of the table that holds the element returned, and its number of
    /// columns.
    columns: Option<(RmdStatus, usize)>,
    released: Arc<AtomicUsize>,
}

impl Drop for Made {
    fn drop(&mut self) {
        if !self.text.is_null() {
            free(self.text);
        }
        let mut fragment = self.fragment.get();
        // SAFETY: The fragment is null or came from the job, and nothing reads it any more.
        let status = unsafe { rmd_layout_fragment_free(Some(&mut fragment)) };
        if !thread::panicking() {
            assert_eq!(status, RMD_OK);
        }
        self.released.fetch_add(1, Ordering::Relaxed);
    }
}

/// A host with one font and one style, which is the context of its callbacks.
pub(super) struct TestHost {
    fonts: Fonts,
    style: *mut RmdLayoutStyle,
    colors: Vec<RmdCodeColor>,
    /// The number of styles that the host does not have, from the one without a simplification on.
    missing_styles: u32,
    /// Whether the host draws images, which then have boxes of 30 by 20 points.
    shows_images: bool,
    /// How often the host still lets a layout go on.
    pub(super) steps: usize,
    /// How often the core asked whether to go on.
    questions: usize,
    /// The blocks, the elements and the simplifications of the sources that the core asked for.
    pub(super) requests: Vec<(u64, usize, RmdSimplification)>,
    /// The document that the host calls again each time that the core asks for sources, or null.
    pub(super) document: *mut RmdDocumentLayout,
    /// What those calls returned.
    pub(super) nested: Vec<RmdStatus>,
    /// The number of calls that a document which is being freed refused.
    pub(super) refused: Arc<AtomicUsize>,
    /// The number of objects that the core released.
    pub(super) released: Arc<AtomicUsize>,
}

impl TestHost {
    pub(super) fn new() -> Self {
        Self::with_source(&TestSource::new(tables()).source())
    }

    pub(super) fn with_source(source: &RmdFontSource) -> Self {
        let fonts = Fonts::new();
        assert_eq!(fonts.add(source, &[]), (RMD_OK, 0));
        let (status, style) = create_style(Some(&VALUES));
        assert_eq!(status, RMD_OK);
        Self {
            fonts,
            style,
            colors: Vec::new(),
            missing_styles: 0,
            shows_images: true,
            steps: usize::MAX,
            questions: 0,
            requests: Vec::new(),
            document: ptr::null_mut(),
            nested: Vec::new(),
            refused: Arc::default(),
            released: Arc::default(),
        }
    }

    /// Returns the callbacks with a host as their context.
    pub(super) fn callbacks_of(host: *mut Self) -> RmdLayoutCallbacks {
        RmdLayoutCallbacks {
            context: host.cast(),
            sources: Some(give_sources),
            font: Some(find_the_font),
            formula_fonts: None,
            image_size: Some(size_of_image),
            bullet_bounds: Some(bounds_of_the_bullet),
            sized_font: None,
            splits_ligature: None,
            should_continue: Some(take_step),
            make_fragment: Some(make),
            release: Some(release),
        }
    }
}

impl Drop for TestHost {
    fn drop(&mut self) {
        // SAFETY: The style came from `rmd_layout_style_create`, and nothing reads it any more.
        let status = unsafe { rmd_layout_style_free(Some(&mut self.style)) };
        if !thread::panicking() {
            assert_eq!(status, RMD_OK);
        }
    }
}

/// Returns the host that a callback has as its context.
unsafe fn host<'a>(context: *mut c_void) -> &'a mut TestHost {
    // SAFETY: `TestHost::callbacks_of` makes the context from a host that outlives the call and that
    // nothing else uses during it.
    unsafe { &mut *context.cast::<TestHost>() }
}

unsafe extern "C" fn give_sources(
    context: *mut c_void,
    element: *const RmdElementRequest,
    simplification: RmdSimplification,
    out_sources: *mut RmdTextSources,
) -> bool {
    // SAFETY: As `host` asks, and the core passes an element that the callback can read and sources
    // that it can write.
    let (host, element, out) = unsafe { (host(context), &*element, &mut *out_sources) };
    host.requests
        .push((element.block, element.index, simplification));
    // SAFETY: The document is null or valid, and the call that asks for the sources uses it.
    if let Some(layout) = unsafe { host.document.as_ref() } {
        host.nested.extend(call_again(layout));
    }
    out.fonts = host.fonts.state().map_or(ptr::null(), ptr::from_ref);
    out.style = host.style;
    out.code_colors = host.colors.as_ptr();
    out.code_color_count = host.colors.len();
    out.shows_images = host.shows_images;
    simplification >= host.missing_styles
}

unsafe extern "C" fn find_the_font(
    _: *mut c_void,
    font: u32,
    traits: RmdFontTraits,
    out_font: *mut u16,
) -> bool {
    // SAFETY: `find_font` takes a null context.
    unsafe { find_font(ptr::null_mut(), font, traits, out_font) }
}

unsafe extern "C" fn size_of_image(
    _: *mut c_void,
    _image: u32,
    _room: *const RmdImageRoom,
    out_width: *mut f64,
    out_height: *mut f64,
) -> bool {
    // SAFETY: The core passes numbers that the callback can write.
    unsafe {
        out_width.write(30.0);
        out_height.write(20.0);
    }
    true
}

unsafe extern "C" fn bounds_of_the_bullet(
    _: *mut c_void,
    font: u32,
    out_bounds: *mut RmdGlyphBounds,
) {
    // SAFETY: `bounds_of_bullet` takes a null context.
    unsafe { bounds_of_bullet(ptr::null_mut(), font, out_bounds) };
}

unsafe extern "C" fn take_step(context: *mut c_void) -> bool {
    // SAFETY: As `host` asks.
    let host = unsafe { host(context) };
    host.questions += 1;
    let goes_on = host.steps > 0;
    host.steps = host.steps.saturating_sub(1);
    goes_on
}

/// Calls a document from a callback, and returns the statuses of a call that changes it and of one
/// that reads it.
pub(super) fn call_again(layout: &RmdDocumentLayout) -> [RmdStatus; 2] {
    let mut state = MaybeUninit::uninit();
    // SAFETY: The document is valid, and `state` is aligned storage for a state.
    unsafe {
        [
            rmd_document_layout_did_draw(Some(layout)),
            rmd_document_layout_state(Some(layout), Some(&mut state)),
        ]
    }
}

unsafe extern "C" fn make(
    context: *mut c_void,
    element: *const RmdLaidOutElement,
    out_byte_count: *mut usize,
) -> *mut c_void {
    // SAFETY: As `host` asks, and the core passes an element that stays valid until the callback
    // returns, with what it points to, and a number that the callback can write.
    let (host, element, table) = unsafe {
        let element = &*element;
        *out_byte_count = OBJECT_BYTES;
        (host(context), element, element.table.as_ref())
    };
    let columns = table.map(|table| {
        let mut contents = MaybeUninit::uninit();
        // SAFETY: The call writes its output before anything else.
        unsafe {
            let status = rmd_table_measures_contents(Some(table), Some(&mut contents));
            (status, contents.assume_init().column_count)
        }
    });
    let made = Made {
        place: (element.request.block, element.request.index),
        text: element.text,
        fragment: Cell::new(element.fragment),
        metrics: element.metrics,
        simplification: element.simplification,
        columns,
        released: Arc::clone(&host.released),
    };
    Box::into_raw(Box::new(made)).cast()
}

unsafe extern "C" fn release(object: *mut c_void) {
    // SAFETY: The object came from `make`, and the core releases each one once.
    drop(unsafe { Box::from_raw(object.cast::<Made>()) });
}

/// Lays out a document with a host, and returns it.
fn laid_out(host: TestHost, markdown: &str) -> TestDocument {
    let mut document = TestDocument::with_host(host);
    document.append(markdown);
    assert_eq!(document.layout_visible(EVERY_HEIGHT).0, RMD_OK);
    document
}

#[test]
fn a_job_gives_each_element_to_the_host_and_releases_the_objects() {
    let mut document = TestDocument::new("ab\n\ncd $$a\n");
    let mut job = document.take_job(false);
    let callbacks = document.callbacks();
    // SAFETY: The job came from the document, and the callbacks take the host as their context.
    unsafe {
        assert_eq!(rmd_layout_job_run(job.as_mut(), Some(&callbacks)), RMD_OK);
        assert_eq!(document.released.load(Ordering::Relaxed), 0);
        assert_eq!(rmd_layout_job_free(Some(&mut job)), RMD_OK);
    }
    assert_eq!(job, ptr::null_mut());
    assert_eq!(document.released.load(Ordering::Relaxed), 2);
    let ids = document.blocks(EVERY_HEIGHT);
    let request = |index: usize| (ids[index].id, 0, RMD_SIMPLIFICATION_NONE);
    assert_eq!(document.host().requests, [request(0), request(1)]);

    let job = document.take_job(false);
    assert!(
        job.is_null(),
        "The document waits for the results of the first job."
    );
    assert_eq!(document.layout_visible(EVERY_HEIGHT).0, RMD_OK);
    let made = document.made();
    let metrics = made[0].metrics;
    assert_eq!((metrics.height, metrics.advance), (10.0, 10.0));
    let (status, contents) = fragment_contents(made[0].fragment.get());
    assert_eq!((status, contents.line_count), (RMD_OK, 1));
}

#[test]
fn an_element_takes_the_first_style_that_the_host_has() {
    for missing_styles in 0..=3 {
        let mut host = TestHost::new();
        host.missing_styles = missing_styles;
        let document = laid_out(host, "$$\na");
        let made = document.made();
        let has_text = missing_styles <= RMD_SIMPLIFICATION_PLAIN_TEXT;
        assert_eq!(!made[0].text.is_null(), has_text);
        assert_eq!(made[0].metrics.height > 0.0, has_text);
        let expected = missing_styles.min(RMD_SIMPLIFICATION_PLAIN_TEXT);
        assert_eq!(made[0].simplification, expected);
    }
}

#[test]
fn an_image_shows_its_alternative_text_once_the_host_draws_no_images() {
    let image = |shows_images| {
        let mut host = TestHost::new();
        host.shows_images = shows_images;
        let document = laid_out(host, "![ab](c)\n");
        let made = document.made()[0];
        (text_contents(made.text).1.text_length, made.metrics.height)
    };
    let (length, height) = image(true);
    assert!(length == 1 && height >= 20.0, "{length} {height}");
    assert_eq!(image(false), (2, 10.0));
}

#[test]
fn the_cells_of_a_table_show_images_once_the_host_gives_them_boxes() {
    let mut document = TestDocument::new("|a|\n|-|\n|![abc](d)|\n|![abc](e)|\n");
    let images_changed = |document: &TestDocument, shows_images, source: Option<&[u8]>| {
        let bytes = source.map_or(ptr::null(), <[u8]>::as_ptr);
        let length = source.map_or(0, <[u8]>::len);
        // SAFETY: The document is valid, and the address is readable.
        output(|change| unsafe {
            rmd_document_layout_images_changed(document.get(), shows_images, bytes, length, change)
        })
        .0
    };
    let lengths = |document: &mut TestDocument| {
        let job = document.take_job(false);
        if !job.is_null() {
            document.run(job);
        }
        let made = mem::take(&mut document.host().requests);
        let rows = document.made().into_iter();
        let lengths: Vec<_> = rows
            .map(|row| text_contents(row.text).1.text_length)
            .collect();
        (made.len(), lengths)
    };
    assert_eq!(lengths(&mut document).1, [1, 3, 3]);
    assert_eq!(images_changed(&document, true, None), RMD_OK);
    assert_eq!(lengths(&mut document).1, [1, 1, 1]);
    assert_eq!(images_changed(&document, true, Some(b"f")), RMD_OK);
    assert_eq!(lengths(&mut document), (0, vec![1, 1, 1]));
    assert_eq!(
        images_changed(&document, true, Some(&[0xFF])),
        RMD_INVALID_ARGUMENT
    );
    assert_eq!(images_changed(&document, false, None), RMD_OK);
    assert_eq!(lengths(&mut document).1, [1, 3, 3]);
}

#[test]
fn a_row_comes_with_the_columns_of_its_table() {
    let document = laid_out(TestHost::new(), "|ab|c|\n|-|-|\n|a|abc|\n|a|b|\n");
    let rows = document.made().into_iter();
    let rows: Vec<_> = rows.map(|row| (row.place.1, row.columns)).collect();
    let row = |index| (index, Some((RMD_OK, 2)));
    assert_eq!(rows, [row(0), row(1), row(2)]);
}

#[test]
fn a_job_stops_when_the_host_stops_it() {
    let mut document = TestDocument::new("- a\n- b\n- c\n- d\n- e\n\nf\n");
    document.host().steps = 3;
    let job = document.take_job(false);
    document.run(job);
    assert_eq!((document.made().len(), document.host().questions), (3, 4));
    assert!(document.state().needs_job);
}

#[test]
fn the_job_exports_need_their_arguments() {
    let document = TestDocument::new("a\n");
    let mut job = document.take_job(false);
    let callbacks = document.callbacks();
    let invalid = RMD_INVALID_ARGUMENT;
    // SAFETY: Null arguments need nothing else, and the other ones are valid.
    unsafe {
        assert_eq!(rmd_layout_job_run(None, Some(&callbacks)), invalid);
        assert_eq!(rmd_layout_job_run(job.as_mut(), None), invalid);
        let without_fragments = RmdLayoutCallbacks {
            make_fragment: None,
            ..callbacks
        };
        let status = rmd_layout_job_run(job.as_mut(), Some(&without_fragments));
        assert_eq!(status, invalid);
        assert_eq!(rmd_layout_job_free(None), invalid);
        assert_eq!(rmd_layout_job_free(Some(&mut ptr::null_mut())), RMD_OK);
        assert_eq!(rmd_layout_job_free(Some(&mut job)), RMD_OK);
        assert_eq!(rmd_table_measures_contents(None, None), invalid);
    }
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_job_export_leaves_no_results() {
    let document = TestDocument::new("|a|\n|-|\n|b|\n");
    let mut job = document.take_job(false);
    let callbacks = document.callbacks();
    // SAFETY: The job came from the document, and the callbacks take the host as their context.
    let run = || unsafe { rmd_layout_job_run(job.as_mut(), Some(&callbacks)) };
    assert_eq!(run(), RMD_OK);
    assert_eq!(inject(Function::LayoutJobRun, run), RMD_PANIC);
    assert_eq!(document.released.load(Ordering::Relaxed), 2);
    // SAFETY: Nothing reads the job any more.
    let status = inject(Function::LayoutJobFree, || unsafe {
        rmd_layout_job_free(Some(&mut job))
    });
    assert_eq!((status, job), (RMD_PANIC, ptr::null_mut()));
    inject(Function::TableMeasuresContents, || {
        document.layout_visible(EVERY_HEIGHT)
    });
    assert_eq!(document.made()[0].columns, Some((RMD_PANIC, 0)));
}
