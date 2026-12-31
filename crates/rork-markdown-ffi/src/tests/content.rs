//! Tests of the exports that split a document into parts and elements.

use super::*;

/// Content from `rmd_document_content_create`, which is freed when it is dropped.
pub(super) struct TestContent(*mut RmdDocumentContent);

impl TestContent {
    pub(super) fn new() -> Self {
        let mut content = MaybeUninit::new(ptr::dangling_mut());
        // SAFETY: `content` is aligned storage for a pointer.
        let status = unsafe { rmd_document_content_create(Some(&mut content)) };
        assert_eq!(status, RMD_OK);
        // SAFETY: `rmd_document_content_create` writes its output before anything else.
        Self(unsafe { content.assume_init() })
    }

    fn as_mut(&mut self) -> Option<&mut RmdDocumentContent> {
        // SAFETY: The pointer came from `rmd_document_content_create`, and only `drop` frees it.
        unsafe { self.0.as_mut() }
    }

    pub(super) fn update(&mut self, host: &mut Host) -> (RmdStatus, Change) {
        let content = self.as_mut();
        // SAFETY: Both objects are valid, and `change` passes aligned storage.
        change(|output| unsafe { rmd_document_content_update(content, host.parser(), output) })
    }

    fn follow_growth(&mut self, host: &mut Host) -> (RmdStatus, Change, bool) {
        let content = self.as_mut();
        let mut stays = MaybeUninit::new(true);
        // SAFETY: Both objects are valid, and the outputs are aligned storage.
        let (status, change) = change(|output| unsafe {
            rmd_document_content_follow_growth(content, host.parser(), output, Some(&mut stays))
        });
        // SAFETY: The call writes its outputs before anything else.
        (status, change, unsafe { stays.assume_init() })
    }

    fn show_plain_text(&mut self, text: &str) -> (RmdStatus, Change) {
        let content = self.as_mut();
        // SAFETY: `text` holds `text.len()` readable bytes, and `change` passes aligned storage.
        change(|output| unsafe {
            rmd_document_content_show_plain_text(content, text.as_ptr(), text.len(), output)
        })
    }

    fn show_waiting_text(&mut self) -> (RmdStatus, Change) {
        let content = self.as_mut();
        // SAFETY: The content is valid, and `change` passes aligned storage.
        change(|output| unsafe { rmd_document_content_show_waiting_text(content, output) })
    }

    /// Returns an update from the latest change, which the caller frees.
    pub(super) fn document_update(&mut self) -> *mut RmdDocumentUpdate {
        let content = self.as_mut().map(|content| &*content);
        let mut update = MaybeUninit::new(ptr::dangling_mut());
        // SAFETY: The content is valid, and `update` is aligned storage for a pointer.
        let status = unsafe { rmd_document_update_create(content, Some(&mut update)) };
        assert_eq!(status, RMD_OK);
        // SAFETY: `rmd_document_update_create` writes its output before anything else.
        unsafe { update.assume_init() }
    }

    pub(super) fn element(
        &mut self,
        part: usize,
        element: usize,
    ) -> (RmdStatus, *mut RmdTextElement) {
        let content = self.as_mut().map(|content| &*content);
        let mut taken = MaybeUninit::new(ptr::dangling_mut());
        let status =
            // SAFETY: The content is valid, and `taken` is aligned storage for a pointer.
            unsafe { rmd_document_content_element(content, part, element, Some(&mut taken)) };
        // SAFETY: `rmd_document_content_element` writes its output before anything else.
        (status, unsafe { taken.assume_init() })
    }
}

impl Drop for TestContent {
    fn drop(&mut self) {
        // SAFETY: The pointer came from `rmd_document_content_create`, and nothing else frees it.
        let status = unsafe { rmd_document_content_free(Some(&mut self.0)) };
        if !thread::panicking() {
            assert_eq!(status, RMD_OK);
            assert!(self.0.is_null());
        }
    }
}

/// A copy of what a change lends.
#[derive(Debug, PartialEq)]
pub(super) struct Change {
    parts: Vec<RmdChangedPart>,
    removed: Vec<u64>,
    waiting_start: u32,
}

const NO_CHANGE: Change = Change {
    parts: Vec::new(),
    removed: Vec::new(),
    waiting_start: RMD_NO_INDEX,
};

fn change(
    call: impl FnOnce(Option<&mut MaybeUninit<RmdDocumentContentChange>>) -> RmdStatus,
) -> (RmdStatus, Change) {
    let mut output = MaybeUninit::new(RmdDocumentContentChange {
        parts: ptr::dangling(),
        part_count: usize::MAX,
        removed: ptr::dangling(),
        removed_count: usize::MAX,
        waiting_start: 0,
    });
    let status = call(Some(&mut output));
    // SAFETY: Every export writes its outputs before anything else.
    let output = unsafe { output.assume_init() };
    let change = Change {
        // SAFETY: The content keeps what it lends until the next call that takes it.
        parts: unsafe { borrowed(output.parts, output.part_count) },
        // SAFETY: As above.
        removed: unsafe { borrowed(output.removed, output.removed_count) },
        waiting_start: output.waiting_start,
    };
    (status, change)
}

/// Returns a copy of values that an object lends.
///
/// # Safety
///
/// `values` points to `count` readable values unless `count` is 0.
unsafe fn borrowed<T: Clone>(values: *const T, count: usize) -> Vec<T> {
    assert_eq!(values.is_null(), count == 0);
    if count == 0 {
        return Vec::new();
    }
    // SAFETY: The caller guarantees that `values` points to `count` readable values.
    unsafe { std::slice::from_raw_parts(values, count) }.to_vec()
}

fn contents(element: *mut RmdTextElement) -> (RmdStatus, RmdTextElementContents) {
    let mut contents = MaybeUninit::<RmdTextElementContents>::uninit();
    // SAFETY: The element is null or valid, and `contents` is aligned storage.
    let status = unsafe { rmd_text_element_contents(element.as_ref(), Some(&mut contents)) };
    // SAFETY: `rmd_text_element_contents` writes its output before anything else.
    (status, unsafe { contents.assume_init() })
}

fn is_equal(first: *mut RmdTextElement, second: *mut RmdTextElement) -> (RmdStatus, bool) {
    let mut answer = MaybeUninit::new(true);
    // SAFETY: The elements are null or valid.
    let (first, second) = unsafe { (first.as_ref(), second.as_ref()) };
    // SAFETY: The elements have not been freed, and `answer` is storage for a `bool`.
    let status = unsafe { rmd_text_element_is_equal(first, second, Some(&mut answer)) };
    // SAFETY: `rmd_text_element_is_equal` writes its output before anything else.
    (status, unsafe { answer.assume_init() })
}

pub(super) fn free(mut element: *mut RmdTextElement) {
    // SAFETY: The element came from `rmd_document_content_element`, and nothing reads it any more.
    assert_eq!(unsafe { rmd_text_element_free(Some(&mut element)) }, RMD_OK);
    assert!(element.is_null());
}

pub(super) fn take_patch((status, buffer): (RmdStatus, *mut RmdBuffer)) {
    assert_eq!(status, RMD_OK);
    assert!(take(buffer).is_some());
}

#[test]
fn an_element_outlives_its_document_content_and_gives_what_it_holds() {
    let mut host = Host::new();
    let mut content = TestContent::new();
    take_patch(host.append(b"1. [a](b)\n2. ```\n   code\n   ```\n"));
    let (status, change) = content.update(&mut host);
    assert_eq!(status, RMD_OK);
    let ids: Vec<_> = change
        .parts
        .iter()
        .map(|part| (part.index, part.id))
        .collect();
    let block = change.parts[0].id;
    let piece = |position: u64| block | position << RMD_PART_BLOCK_BITS;
    assert_eq!(ids, [(0, block), (1, piece(1)), (2, piece(2))]);
    assert!(
        change
            .parts
            .iter()
            .all(|part| (part.change, part.element_count) == (RMD_PART_NEW, 1))
    );

    let (status, first) = content.element(0, 0);
    let (_, card) = content.element(2, 0);
    assert_eq!(status, RMD_OK);
    drop(content);
    let (status, held) = contents(first);
    assert_eq!(
        (status, held.block, held.content),
        (RMD_OK, block, RMD_PART_TEXT)
    );
    assert_eq!(
        (held.first_child, held.end_child, held.marker_digits),
        (0, 1, 2)
    );
    // SAFETY: The element keeps what it lends until it is freed below.
    let (records, strings, ends, text) = unsafe {
        (
            borrowed(held.records, held.record_count),
            borrowed(held.strings, held.strings_length),
            borrowed(held.string_ends, held.string_count),
            borrowed(held.text, held.text_length),
        )
    };
    let kinds: Vec<_> = records.iter().map(|record| record.kind).collect();
    let expected = [
        RMD_RECORD_LIST,
        RMD_RECORD_ITEM,
        RMD_RECORD_PARAGRAPH,
        RMD_RECORD_LINK,
        RMD_RECORD_TEXT,
    ];
    assert_eq!(kinds, expected);
    assert_eq!((records[3].start, records[3].end), (3, 9));
    assert_eq!(records[3].values[..2], [0, 1]);
    assert_eq!((strings, ends), (b"b".to_vec(), vec![1, 1]));
    assert_eq!(String::from_utf16(&text).unwrap(), "1. [a](b)\n");

    let (_, held) = contents(card);
    assert_eq!(
        (held.content, held.card_container_count),
        (RMD_PART_CARD, 2)
    );
    // SAFETY: As above.
    let containers = unsafe { borrowed(held.containers, held.container_count) };
    assert_eq!(
        containers[0],
        RmdContainer {
            record: 0,
            position: 1,
            marker_digits: 2
        }
    );
    assert_eq!(is_equal(first, first), (RMD_OK, true));
    assert_eq!(is_equal(first, card), (RMD_OK, false));
    free(first);
    free(card);
}

#[test]
fn a_change_names_the_elements_that_changed_and_the_parts_that_are_gone() {
    let mut host = Host::with_flags(RMD_PARSER_MATH_ALL);
    let mut content = TestContent::new();
    take_patch(host.append(b"```\none\ntw"));
    content.update(&mut host);
    assert_eq!(content.update(&mut host), (RMD_OK, NO_CHANGE));
    take_patch(host.append(b"o\n```\n\nIt costs $5"));
    let (_, change) = content.update(&mut host);
    let [code, paragraph] = change.parts[..] else {
        panic!("The change names other parts: {change:?}");
    };
    let (kind, element, record) = (code.change, code.first_element, code.first_record);
    assert_eq!((kind, element, record), (RMD_PART_ELEMENTS_CHANGED, 0, 2));
    assert_eq!((paragraph.change, change.waiting_start), (RMD_PART_NEW, 26));

    let (status, change) = content.show_waiting_text();
    assert_eq!((status, change.waiting_start), (RMD_OK, RMD_NO_INDEX));
    let (_, element) = content.element(1, 0);
    let (_, held) = contents(element);
    // SAFETY: The element keeps its records until it is freed below.
    let records = unsafe { borrowed(held.records, held.record_count) };
    assert!(
        records
            .iter()
            .any(|record| record.flags & RMD_RECORD_SHOWS_WAITING_TEXT != 0)
    );
    free(element);

    let (status, change) = content.show_plain_text("all of it");
    assert_eq!(
        (status, &*change.removed),
        (RMD_OK, &[code.id, paragraph.id][..])
    );
    assert_eq!(change.parts[0].id, RMD_PLAIN_TEXT_PART);
}

#[test]
fn content_follows_a_new_parser_of_a_longer_text() {
    let mut content = TestContent::new();
    for (text, is_longer) in [
        ("One\n\nTwo", true),
        ("One\n\nTwo\n\nThree", true),
        ("# Other", false),
    ] {
        let mut host = Host::new();
        take_patch(host.append(text.as_bytes()));
        let (status, change, stays) = content.follow_growth(&mut host);
        assert_eq!((status, stays), (RMD_OK, is_longer), "{text}");
        assert_eq!(change.parts.is_empty(), !is_longer, "{text}");
    }
}

#[test]
fn a_null_or_wrong_argument_returns_invalid_and_empties_the_outputs() {
    let mut host = Host::new();
    let mut content = TestContent::new();
    let invalid = (RMD_INVALID_ARGUMENT, NO_CHANGE);
    // SAFETY: Null arguments are allowed, and `change` passes aligned storage.
    unsafe {
        assert_eq!(rmd_document_content_create(None), RMD_INVALID_ARGUMENT);
        assert_eq!(
            change(|output| rmd_document_content_update(None, host.parser(), output)),
            invalid
        );
        let borrowed = content.as_mut();
        assert_eq!(
            change(|output| rmd_document_content_update(borrowed, None, output)),
            invalid
        );
        let borrowed = content.as_mut();
        assert_eq!(
            change(|output| {
                rmd_document_content_follow_growth(borrowed, host.parser(), output, None)
            }),
            invalid
        );
        let borrowed = content.as_mut();
        assert_eq!(
            change(|output| rmd_document_content_show_plain_text(borrowed, ptr::null(), 1, output)),
            invalid
        );
        assert_eq!(
            change(|output| rmd_document_content_show_waiting_text(None, output)),
            invalid
        );
        assert_eq!(rmd_document_content_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(
            rmd_document_content_free(Some(&mut ptr::null_mut())),
            RMD_OK
        );
        assert_eq!(rmd_text_element_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_text_element_free(Some(&mut ptr::null_mut())), RMD_OK);
    }
    assert_eq!(
        content.element(0, 0),
        (RMD_INVALID_ARGUMENT, ptr::null_mut())
    );
    let (status, held) = contents(ptr::null_mut());
    assert_eq!((status, held.record_count), (RMD_INVALID_ARGUMENT, 0));
    assert_eq!(
        is_equal(ptr::null_mut(), ptr::null_mut()),
        (RMD_INVALID_ARGUMENT, false)
    );
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_empties_the_content_and_poisons_only_the_parser() {
    let mut host = Host::new();
    let mut content = TestContent::new();
    take_patch(host.append(b"text\n\nmore\n\n"));
    let (_, change) = content.update(&mut host);
    assert_eq!(change.parts.len(), 2);

    let (_, element) = content.element(0, 0);
    let taken = inject(Function::DocumentContentElement, || content.element(0, 0));
    assert_eq!(taken, (RMD_PANIC, ptr::null_mut()));
    let (status, held) = inject(Function::TextElementContents, || contents(element));
    assert_eq!((status, held.record_count), (RMD_PANIC, 0));
    let answer = inject(Function::TextElementIsEqual, || is_equal(element, element));
    assert_eq!(answer, (RMD_PANIC, false));
    let mut freed = element;
    // SAFETY: The element came from `rmd_document_content_element`, and nothing reads it any more.
    let status = inject(Function::TextElementFree, || unsafe {
        rmd_text_element_free(Some(&mut freed))
    });
    assert_eq!((status, freed), (RMD_PANIC, ptr::null_mut()));

    let failed = (RMD_PANIC, NO_CHANGE);
    let outcome = inject(Function::DocumentContentShowWaitingText, || {
        content.show_waiting_text()
    });
    assert_eq!(outcome, failed);
    assert_eq!(content.element(0, 0).0, RMD_INVALID_ARGUMENT);
    let (_, change) = content.update(&mut host);
    assert_eq!(change.parts.len(), 2);
    let outcome = inject(Function::DocumentContentShowPlainText, || {
        content.show_plain_text("text")
    });
    assert_eq!(outcome, failed);

    let mut other = Host::new();
    let (status, change, stays) = inject(Function::DocumentContentFollowGrowth, || {
        content.follow_growth(&mut other)
    });
    assert_eq!((status, change), failed);
    assert!(!stays);

    let outcome = inject(Function::DocumentContentUpdate, || {
        content.update(&mut host)
    });
    assert_eq!(outcome, failed);
    assert_eq!(content.update(&mut host), (RMD_POISONED, NO_CHANGE));
    assert!(
        host.last_error()
            .starts_with("rmd_document_content_update panicked")
    );

    let mut output = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: `output` is aligned storage for a pointer.
    let status = inject(Function::DocumentContentCreate, || unsafe {
        rmd_document_content_create(Some(&mut output))
    });
    // SAFETY: `rmd_document_content_create` writes its output before anything else.
    let created = unsafe { output.assume_init() };
    assert_eq!((status, created), (RMD_PANIC, ptr::null_mut()));
    let mut content = mem::replace(&mut content.0, ptr::null_mut());
    // SAFETY: The content came from `rmd_document_content_create`, and nothing else frees it.
    let status = inject(Function::DocumentContentFree, || unsafe {
        rmd_document_content_free(Some(&mut content))
    });
    assert_eq!((status, content), (RMD_PANIC, ptr::null_mut()));
}
