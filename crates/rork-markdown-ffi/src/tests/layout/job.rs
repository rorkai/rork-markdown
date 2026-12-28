//! Tests that lay out blocks through the exports of jobs.

use std::cell::Cell;

use super::block_text::{
    VALUES, borrowed, bounds_of_bullet, contents as text_contents, create_style, find_font, free,
};
use super::fragment::contents as fragment_contents;
use super::*;
use crate::tests::content::{TestContent, free as free_element, take_patch};

/// How many bytes the host says that an object takes.
pub(super) const OBJECT_BYTES: usize = 100;

/// What a test host keeps for an element.
pub(super) struct Made {
    /// The index of the block in its job or its id in a document, and the index of the element.
    pub(super) place: (u64, usize),
    text: *mut RmdAttributedText,
    fragment: Cell<*mut RmdLayoutFragment>,
    metrics: RmdFragmentMetrics,
    simplification: RmdSimplification,
    open_formulas: Vec<u32>,
    /// The number of columns of the table that holds the element.
    columns: Option<usize>,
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

/// A host of a job with one font and one style, which is the context of its callbacks.
pub(super) struct TestHost {
    fonts: Fonts,
    style: *mut RmdLayoutStyle,
    colors: Vec<RmdCodeColor>,
    /// The number of styles that the host does not have, from the one without a simplification on.
    missing_styles: u32,
    /// Whether the host draws images, which then have boxes of 30 by 20 points.
    shows_images: bool,
    /// How often the host still lets a job go on.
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

    fn callbacks(&mut self) -> RmdLayoutCallbacks {
        Self::callbacks_of(self)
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

    pub(super) fn run(&mut self, job: &TestJob) -> RmdStatus {
        let callbacks = self.callbacks();
        // SAFETY: The job is valid, and the callbacks take this host as their context.
        unsafe { rmd_layout_job_run(job.0.as_mut(), Some(&callbacks)) }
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
    // SAFETY: `TestHost::callbacks` makes the context from a host that outlives the run and that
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
    _maximum_width: f64,
    _line_height: f64,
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
    let goes_on = host.steps > 0;
    host.questions += 1;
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
    let (host, element, open_formulas, table) = unsafe {
        let element = &*element;
        let formulas = borrowed(element.open_formulas, element.open_formula_count);
        *out_byte_count = OBJECT_BYTES;
        (host(context), element, formulas, element.table.as_ref())
    };
    let columns = table.map(|table| {
        let mut contents = MaybeUninit::uninit();
        // SAFETY: The call writes its output before anything else.
        unsafe {
            rmd_table_measures_contents(Some(table), Some(&mut contents));
            contents.assume_init().column_count
        }
    });
    let made = Made {
        place: (element.request.block, element.request.index),
        text: element.text,
        fragment: Cell::new(element.fragment),
        metrics: element.metrics,
        simplification: element.simplification,
        open_formulas: open_formulas.to_vec(),
        columns,
        released: Arc::clone(&host.released),
    };
    Box::into_raw(Box::new(made)).cast()
}

unsafe extern "C" fn release(object: *mut c_void) {
    // SAFETY: The object came from `make`, and the core releases each one once.
    drop(unsafe { Box::from_raw(object.cast::<Made>()) });
}

/// The elements of the parts of a document.
pub(super) struct Elements(Vec<Vec<*const RmdTextElement>>);

impl Elements {
    pub(super) fn new(markdown: &str) -> Self {
        let mut host = Host::with_flags(RMD_PARSER_MATH_ALL);
        let mut content = TestContent::new();
        take_patch(host.append(markdown.as_bytes()));
        assert_eq!(content.update(&mut host).0, RMD_OK);
        let mut elements = |part| -> Vec<_> {
            let taken = (0..).map(|element| content.element(part, element));
            let taken = taken.take_while(|(status, _)| *status == RMD_OK);
            taken.map(|(_, element)| element.cast_const()).collect()
        };
        let parts = (0..).map(&mut elements).take_while(|part| !part.is_empty());
        Self(parts.collect())
    }

    /// Returns a block that lays out all elements of a part in a job.
    pub(super) fn block(&self, part: usize) -> RmdLayoutJobBlock {
        let elements = &self.0[part];
        RmdLayoutJobBlock {
            elements: elements.as_ptr(),
            element_count: elements.len(),
            first_element: 0,
            end_element: elements.len(),
            inset: 0.0,
            source_formulas: ptr::null(),
            source_formula_count: 0,
            table: ptr::null(),
            neighbor: ptr::null(),
            start: 0.0,
            end: f64::INFINITY,
            frame_row_count: 0,
            is_right_to_left: false,
            goes_up: false,
            has_time: true,
            asks_host: true,
        }
    }
}

impl Drop for Elements {
    fn drop(&mut self) {
        for element in self.0.iter().flatten() {
            free_element(element.cast_mut());
        }
    }
}

/// A table that nothing measured before.
const TABLE: RmdLayoutJobTable = RmdLayoutJobTable {
    left: 0.0,
    right: 100.0,
    direction: RMD_WRITING_DIRECTION_NATURAL,
    point_size: 10.0,
    row_height: 16.0,
    cell_padding: RmdPadding {
        top: 3.0,
        left: 5.0,
        bottom: 3.0,
        right: 5.0,
    },
    border_width: 1.0,
    earlier: ptr::null(),
    unchanged_row_count: 0,
    shown: ptr::null(),
    shown_heights: ptr::null(),
    shown_height_count: 0,
    first_shown_row: 0,
    measured_rows: RMD_MEASURED_ROWS_EVERY,
    filled_height: 0.0,
};

/// A job for a document that is 100 points wide, which is freed when it is dropped.
pub(super) struct TestJob(*mut RmdLayoutJob);

impl TestJob {
    pub(super) fn new(blocks: &[&RmdLayoutJobBlock]) -> Self {
        let mut job = MaybeUninit::new(ptr::dangling_mut());
        // SAFETY: `job` is aligned storage for a pointer.
        let status = unsafe { rmd_layout_job_create(100.0, Some(&mut job)) };
        assert_eq!(status, RMD_OK);
        // SAFETY: `rmd_layout_job_create` writes its output before anything else.
        let job = Self(unsafe { job.assume_init() });
        for block in blocks {
            assert_eq!(job.add(Some(block)), RMD_OK);
        }
        job
    }

    fn add(&self, block: Option<&RmdLayoutJobBlock>) -> RmdStatus {
        // SAFETY: The job is valid, and the arrays of the block hold as many readable values as
        // their counts say, unless they are null.
        unsafe { rmd_layout_job_add_block(self.0.as_mut(), block) }
    }

    fn block(&self, index: usize) -> (RmdStatus, RmdLaidOutBlock) {
        let mut block = MaybeUninit::uninit();
        // SAFETY: The job is valid.
        let status = unsafe { rmd_layout_job_block(self.0.as_ref(), index, Some(&mut block)) };
        // SAFETY: `rmd_layout_job_block` writes its output before anything else.
        (status, unsafe { block.assume_init() })
    }

    /// Returns the index of the first element of a block that has an object, and the objects.
    pub(super) fn made(&self, index: usize) -> (usize, Vec<&Made>) {
        let (status, block) = self.block(index);
        assert_eq!(status, RMD_OK);
        free_measures(block.table);
        // SAFETY: The objects came from `make` and belong to the job, which outlives the result.
        let made = unsafe {
            let made = borrowed(block.fragments.cast::<*const Made>(), block.fragment_count);
            made.iter().map(|made| &**made).collect()
        };
        (block.first_element, made)
    }

    /// Returns the lines of the first element.
    pub(super) fn fragment(&self) -> *mut RmdLayoutFragment {
        self.made(0).1[0].fragment.get()
    }

    /// Takes the lines of the first element from its object, which then holds none.
    #[cfg(feature = "panic-injection")]
    pub(super) fn take_fragment(&self) -> *mut RmdLayoutFragment {
        self.made(0).1[0].fragment.replace(ptr::null_mut())
    }

    /// Returns the measures of a table, which the caller frees.
    fn measures(&self, index: usize) -> *mut RmdTableMeasures {
        let (status, block) = self.block(index);
        assert_eq!(status, RMD_OK);
        block.table
    }
}

impl Drop for TestJob {
    fn drop(&mut self) {
        // SAFETY: The job came from `rmd_layout_job_create`, and nothing reads it any more.
        let status = unsafe { rmd_layout_job_free(Some(&mut self.0)) };
        if !thread::panicking() {
            assert_eq!((status, self.0), (RMD_OK, ptr::null_mut()));
        }
    }
}

fn free_measures(mut measures: *mut RmdTableMeasures) {
    // SAFETY: The measures are null or came from a job, and nothing reads them any more.
    let status = unsafe { rmd_table_measures_free(Some(&mut measures)) };
    assert_eq!((status, measures), (RMD_OK, ptr::null_mut()));
}

#[test]
fn a_job_gives_each_element_to_the_host_and_releases_the_objects() {
    let _exclusive = exclusive();
    let elements = Elements::new("ab\n\ncd $$a\n");
    let job = TestJob::new(&[&elements.block(0), &elements.block(1)]);
    drop(elements);
    let mut host = TestHost::new();
    assert_eq!(host.run(&job), RMD_OK);
    let released = Arc::clone(&host.released);
    let none = RMD_SIMPLIFICATION_NONE;
    assert_eq!(host.requests, [(0, 0, none), (1, 0, none)]);
    drop(host);
    let (first, made) = job.made(0);
    assert_eq!((first, made.len()), (0, 1));
    let metrics = made[0].metrics;
    assert_eq!((metrics.height, metrics.advance), (10.0, 10.0));
    assert_eq!((metrics.first_baseline, metrics.can_overflow), (8.0, true));
    let (status, contents) = fragment_contents(made[0].fragment.get());
    assert_eq!((status, contents.line_count), (RMD_OK, 1));
    assert_eq!(job.made(1).1[0].place, (1, 0));
    assert_eq!(released.load(Ordering::Relaxed), 0);
    drop(job);
    assert_eq!(released.load(Ordering::Relaxed), 2);
}

#[test]
fn an_element_takes_the_first_style_that_the_host_has() {
    let _exclusive = exclusive();
    let elements = Elements::new("$$\na");
    let job = TestJob::new(&[&elements.block(0)]);
    let mut host = TestHost::new();
    for missing_styles in 0..=3 {
        host.missing_styles = missing_styles;
        assert_eq!(host.run(&job), RMD_OK);
        let (_, made) = job.made(0);
        let has_text = missing_styles <= RMD_SIMPLIFICATION_PLAIN_TEXT;
        assert_eq!(!made[0].text.is_null(), has_text);
        assert_eq!(made[0].metrics.height > 0.0, has_text);
        let expected = missing_styles.min(RMD_SIMPLIFICATION_PLAIN_TEXT);
        assert_eq!(made[0].simplification, expected);
        let formulas: &[u32] = if has_text { &[0] } else { &[] };
        assert_eq!(made[0].open_formulas, formulas);
    }
    assert_eq!(host.released.load(Ordering::Relaxed), 3, "earlier results");
}

#[test]
fn an_image_shows_its_alternative_text_once_the_host_draws_no_images() {
    let _exclusive = exclusive();
    let elements = Elements::new("![ab](c)\n");
    let job = TestJob::new(&[&elements.block(0)]);
    let mut host = TestHost::new();
    let mut run = |shows_images| {
        host.shows_images = shows_images;
        assert_eq!(host.run(&job), RMD_OK);
        let made = &job.made(0).1[0];
        (text_contents(made.text).1.text_length, made.metrics.height)
    };
    let (length, height) = run(true);
    assert!(length == 1 && height >= 20.0, "{length} {height}");
    assert_eq!(run(false), (2, 10.0));
}

#[test]
fn a_table_gives_measures_that_a_later_job_takes() {
    let _exclusive = exclusive();
    let elements = Elements::new("|ab|c|\n|-|-|\n|a|abc|\n|a|b|\n");
    let block = RmdLayoutJobBlock {
        table: &TABLE,
        ..elements.block(0)
    };
    let job = TestJob::new(&[&block]);
    let mut host = TestHost::new();
    assert_eq!(host.run(&job), RMD_OK);
    let (first, made) = job.made(0);
    assert_eq!((first, made.len()), (0, 3));
    let rows: Vec<_> = made
        .iter()
        .map(|row| (row.place.1, row.columns, row.metrics.height))
        .collect();
    let row = |index| (index, Some(2), 16.0);
    assert_eq!(rows, [row(0), row(1), row(2)]);

    let measures = job.measures(0);
    drop(job);
    host.requests.clear();
    let heights = [20.0];
    let table = RmdLayoutJobTable {
        earlier: measures,
        unchanged_row_count: 2,
        shown: measures,
        shown_heights: heights.as_ptr(),
        shown_height_count: 1,
        first_shown_row: 2,
        ..TABLE
    };
    let job = TestJob::new(&[&RmdLayoutJobBlock {
        first_element: 2,
        table: &raw const table,
        ..block
    }]);
    free_measures(measures);
    assert_eq!(host.run(&job), RMD_OK);
    let rows: Vec<_> = host.requests.iter().map(|request| request.1).collect();
    assert_eq!(rows, [2, 2], "one row to measure and to place");
    let (first, made) = job.made(0);
    assert_eq!((first, made.len(), made[0].metrics.height), (2, 1, 20.0));
}

#[test]
fn a_layout_stops_at_its_end_and_when_the_host_stops_it() {
    let _exclusive = exclusive();
    let elements = Elements::new("- a\n- b\n- c\n- d\n- e\n");
    let block = elements.block(0);
    let count = block.element_count;
    assert!(count > 2);
    let mut host = TestHost::new();
    let mut run = |block: &RmdLayoutJobBlock, steps| {
        host.steps = steps;
        host.questions = 0;
        let job = TestJob::new(&[block, block]);
        assert_eq!(host.run(&job), RMD_OK);
        let (first, made) = job.made(0);
        (first, made.len(), job.block(1).0, host.questions)
    };
    assert_eq!(run(&block, usize::MAX), (0, count, RMD_OK, 2 * count));
    assert_eq!(run(&block, 2), (0, 2, RMD_INVALID_ARGUMENT, 3));
    let short = RmdLayoutJobBlock { end: 1.0, ..block };
    assert_eq!(run(&short, usize::MAX), (0, 1, RMD_OK, 2));
    let up = RmdLayoutJobBlock {
        goes_up: true,
        ..short
    };
    assert_eq!(run(&up, usize::MAX), (count - 1, 1, RMD_OK, 4));
}

#[test]
fn a_job_refuses_a_block_with_a_wrong_value() {
    let _exclusive = exclusive();
    let elements = Elements::new("|a|\n|-|\n|b|\n");
    let job = TestJob::new(&[]);
    let with_table = |table: &RmdLayoutJobTable| {
        job.add(Some(&RmdLayoutJobBlock {
            table,
            ..elements.block(0)
        }))
    };
    let null = [ptr::null()];
    let wrong_blocks = [
        RmdLayoutJobBlock {
            elements: ptr::null(),
            ..elements.block(0)
        },
        RmdLayoutJobBlock {
            elements: null.as_ptr(),
            element_count: 1,
            end_element: 1,
            ..elements.block(0)
        },
        RmdLayoutJobBlock {
            first_element: 3,
            ..elements.block(0)
        },
        RmdLayoutJobBlock {
            first_element: 1,
            ..elements.block(0)
        },
        RmdLayoutJobBlock {
            source_formula_count: 1,
            ..elements.block(0)
        },
        RmdLayoutJobBlock {
            inset: f64::NAN,
            ..elements.block(0)
        },
        RmdLayoutJobBlock {
            end: f64::NAN,
            ..elements.block(0)
        },
    ];
    for block in &wrong_blocks {
        assert_eq!(job.add(Some(block)), RMD_INVALID_ARGUMENT, "{block:?}");
    }
    let wrong_tables = [
        RmdLayoutJobTable {
            direction: 9,
            ..TABLE
        },
        RmdLayoutJobTable {
            measured_rows: 9,
            ..TABLE
        },
        RmdLayoutJobTable {
            right: -1.0,
            ..TABLE
        },
        RmdLayoutJobTable {
            row_height: f64::INFINITY,
            ..TABLE
        },
        RmdLayoutJobTable {
            shown_height_count: 1,
            ..TABLE
        },
    ];
    for table in &wrong_tables {
        assert_eq!(with_table(table), RMD_INVALID_ARGUMENT, "{table:?}");
    }
}

#[test]
fn a_job_refuses_a_neighbor_whose_sizes_are_not_finite() {
    let _exclusive = exclusive();
    let elements = Elements::new("a\n");
    let job = TestJob::new(&[]);
    let without_bottom = RmdFragmentMetrics {
        height: 10.0,
        advance: 10.0,
        leading_spacing: 0.0,
        ink: RmdSpan {
            start: 0.0,
            end: f64::INFINITY,
        },
        clear_ink: RmdSpan {
            start: f64::INFINITY,
            end: f64::NEG_INFINITY,
        },
        first_baseline: f64::NAN,
        can_overflow: true,
        is_wide: false,
    };
    let without_top = RmdFragmentMetrics {
        ink: RmdSpan {
            start: f64::NAN,
            end: 10.0,
        },
        ..without_bottom
    };
    let without_height = RmdFragmentMetrics {
        height: f64::NAN,
        ink: without_bottom.clear_ink,
        ..without_bottom
    };
    for neighbor in [without_bottom, without_top, without_height] {
        let block = RmdLayoutJobBlock {
            neighbor: &raw const neighbor,
            ..elements.block(0)
        };
        let status = job.add(Some(&block));
        assert_eq!(status, RMD_INVALID_ARGUMENT, "{neighbor:?}");
    }
}

#[test]
fn the_job_exports_need_their_arguments() {
    let _exclusive = exclusive();
    let elements = Elements::new("a\n");
    let block = elements.block(0);
    let job = TestJob::new(&[]);
    assert_eq!(job.add(None), RMD_INVALID_ARGUMENT);
    assert_eq!(job.block(0).0, RMD_INVALID_ARGUMENT);
    let mut host = TestHost::new();
    let callbacks = host.callbacks();
    let mut made = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: Null arguments need nothing else, and the other ones are valid.
    unsafe {
        assert_eq!(
            rmd_layout_job_add_block(None, Some(&block)),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(rmd_layout_job_create(100.0, None), RMD_INVALID_ARGUMENT);
        let status = rmd_layout_job_create(f64::NAN, Some(&mut made));
        let expected = (RMD_INVALID_ARGUMENT, ptr::null_mut());
        assert_eq!((status, made.assume_init()), expected);
        assert_eq!(
            rmd_layout_job_run(None, Some(&callbacks)),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(
            rmd_layout_job_run(job.0.as_mut(), None),
            RMD_INVALID_ARGUMENT
        );
        let without_fragments = RmdLayoutCallbacks {
            make_fragment: None,
            ..callbacks
        };
        let status = rmd_layout_job_run(job.0.as_mut(), Some(&without_fragments));
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        assert_eq!(
            rmd_layout_job_block(job.0.as_ref(), 0, None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(rmd_layout_job_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_layout_job_free(Some(&mut ptr::null_mut())), RMD_OK);
        assert_eq!(
            rmd_table_measures_contents(None, None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(rmd_table_measures_free(None), RMD_INVALID_ARGUMENT);
    }
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_in_a_job_export_empties_its_outputs() {
    let _exclusive = exclusive();
    let mut made = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: `made` is aligned storage for a pointer.
    let status = inject(Function::LayoutJobCreate, || unsafe {
        rmd_layout_job_create(100.0, Some(&mut made))
    });
    // SAFETY: `rmd_layout_job_create` writes its output before anything else.
    let made = unsafe { made.assume_init() };
    assert_eq!((status, made), (RMD_PANIC, ptr::null_mut()));
    let elements = Elements::new("|a|\n|-|\n|b|\n");
    let block = RmdLayoutJobBlock {
        table: &TABLE,
        ..elements.block(0)
    };
    let mut job = TestJob::new(&[]);
    let status = inject(Function::LayoutJobAddBlock, || job.add(Some(&block)));
    assert_eq!(status, RMD_PANIC);
    assert_eq!(job.add(Some(&block)), RMD_OK);
    let mut host = TestHost::new();
    assert_eq!(host.run(&job), RMD_OK);
    let (status, empty) = inject(Function::LayoutJobBlock, || job.block(0));
    assert_eq!((status, empty.fragment_count), (RMD_PANIC, 0));
    let mut measures = job.measures(0);
    let mut contents = MaybeUninit::uninit();
    // SAFETY: The measures came from the job, and the call writes its output before anything else.
    let status = inject(Function::TableMeasuresContents, || unsafe {
        rmd_table_measures_contents(measures.as_ref(), Some(&mut contents))
    });
    // SAFETY: As above.
    let columns = unsafe { contents.assume_init() }.column_count;
    assert_eq!((status, columns), (RMD_PANIC, 0));
    // SAFETY: Nothing reads the measures any more.
    let status = inject(Function::TableMeasuresFree, || unsafe {
        rmd_table_measures_free(Some(&mut measures))
    });
    assert_eq!((status, measures), (RMD_PANIC, ptr::null_mut()));
    let status = inject(Function::LayoutJobRun, || host.run(&job));
    assert_eq!((status, job.block(0).0), (RMD_PANIC, RMD_INVALID_ARGUMENT));
    assert_eq!(host.released.load(Ordering::Relaxed), 2);
    // SAFETY: The job came from `rmd_layout_job_create`, and nothing reads it any more.
    let status = inject(Function::LayoutJobFree, || unsafe {
        rmd_layout_job_free(Some(&mut job.0))
    });
    assert_eq!((status, job.0), (RMD_PANIC, ptr::null_mut()));
}
