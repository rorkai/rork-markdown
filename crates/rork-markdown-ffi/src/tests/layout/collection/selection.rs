use std::mem::MaybeUninit;
use std::slice;

use super::{Items, found, output};
use crate::{
    RMD_EXPORT_HTML, RMD_EXPORT_MARKDOWN, RMD_EXPORT_PLAIN_TEXT, RMD_ITEM_POSITION_END,
    RMD_ITEM_POSITION_START, RMD_ITEM_POSITION_TEXT, RMD_OK, RMD_RECURSIVE_CALL,
    RmdCollectionPosition, RmdCollectionSelection, RmdDocumentPosition, RmdDocumentSelection,
    RmdExportFormat, RmdFragmentId, RmdSelectedItem, rmd_buffer_bytes, rmd_buffer_free,
    rmd_collection_layout_end_selection, rmd_collection_layout_keep_selection,
    rmd_collection_layout_position_order, rmd_collection_layout_select,
    rmd_collection_layout_select_all, rmd_collection_layout_selected_items,
    rmd_collection_layout_selection, rmd_collection_layout_selection_in_item,
    rmd_copied_items_create, rmd_copied_items_export, rmd_copied_items_free,
    rmd_copied_items_has_text, rmd_copied_items_push_view,
};

const fn text(item: u64, offset: u32) -> RmdCollectionPosition {
    RmdCollectionPosition {
        item,
        text: RmdDocumentPosition {
            fragment: RmdFragmentId {
                block: 0,
                version: 0,
                element: 0,
            },
            offset,
        },
        kind: RMD_ITEM_POSITION_TEXT,
    }
}

#[test]
fn a_selection_goes_over_items_and_loses_those_that_go_away() {
    let items = Items::new(1..=5);
    let layout = items.layout();
    // SAFETY: The layout is from this library, and the outputs point to storage.
    let selection = found(|selection, has_selection| unsafe {
        rmd_collection_layout_select(
            layout,
            text(4, 2),
            text(1, 5),
            None,
            Some(selection),
            Some(has_selection),
        )
    });
    let expected = RmdCollectionSelection {
        start: text(1, 5),
        end: text(4, 2),
    };
    assert_eq!(selection, Some(expected));
    // SAFETY: The layout is from this library, and the outputs point to storage.
    let order = found(|order, has_order| unsafe {
        let (first, second) = (expected.end, expected.start);
        rmd_collection_layout_position_order(
            layout,
            first,
            second,
            None,
            Some(order),
            Some(has_order),
        )
    });
    assert_eq!(order, Some(1));

    items.set_items([1, 2, 5]);
    // SAFETY: The layout is from this library, and the outputs point to storage.
    let selection = found(|selection, has_selection| unsafe {
        rmd_collection_layout_selection(layout, Some(selection), Some(has_selection))
    });
    let selection: Option<RmdCollectionSelection> = selection;
    assert_eq!(
        selection.map(|selection| (selection.end.item, selection.end.kind)),
        Some((2, RMD_ITEM_POSITION_END))
    );
    let mut selected = [RmdSelectedItem::default(); 2];
    // SAFETY: The layout is from this library, and the array has room for two items.
    let count = output(|count| unsafe {
        rmd_collection_layout_selected_items(layout, selected.as_mut_ptr(), 2, Some(count))
    });
    assert_eq!(count, 2);
    let parts = selected.map(|item| (item.id, item.selection.has_start, item.selection.has_end));
    assert_eq!(parts, [(1, true, false), (2, false, false)]);

    // SAFETY: The layout is from this library.
    let status = unsafe { rmd_collection_layout_keep_selection(layout, 1, None) };
    assert_eq!(status, RMD_OK);
    // SAFETY: The layout is from this library, and the outputs point to storage.
    let part = found(|selection, has_selection| unsafe {
        rmd_collection_layout_selection_in_item(
            layout,
            None,
            2,
            Some(selection),
            Some(has_selection),
        )
    });
    assert_eq!(part, None);
    // SAFETY: The layout is from this library, and the outputs point to storage.
    let part = found(|part, has_part| unsafe {
        let selection = Some(&expected);
        rmd_collection_layout_selection_in_item(layout, selection, 2, Some(part), Some(has_part))
    });
    assert_eq!(part, None);
    let expected = RmdCollectionSelection {
        end: text(2, 7),
        ..expected
    };
    // SAFETY: The layout is from this library, and the outputs point to storage.
    let part = found(|part, has_part| unsafe {
        let selection = Some(&expected);
        rmd_collection_layout_selection_in_item(layout, selection, 2, Some(part), Some(has_part))
    });
    let expected = RmdDocumentSelection {
        end: text(2, 7).text,
        has_end: true,
        ..RmdDocumentSelection::default()
    };
    assert_eq!(part, Some(expected));
    // SAFETY: The layout is from this library, and the outputs point to storage.
    let everything = found(|selection, has_selection| unsafe {
        rmd_collection_layout_select_all(layout, Some(selection), Some(has_selection))
    });
    let edges = everything.map(|all| (all.start.item, all.start.kind, all.end.item, all.end.kind));
    let expected = (1, RMD_ITEM_POSITION_START, 5, RMD_ITEM_POSITION_END);
    assert_eq!(edges, Some(expected));
    // SAFETY: The layout is from this library.
    let status = unsafe { rmd_collection_layout_end_selection(layout) };
    assert_eq!(status, RMD_OK);
}

/// Writes a copy of the texts of views in a format, and asks it first whether it has any text.
fn copied(texts: &[&str], format: RmdExportFormat) -> Vec<u8> {
    // SAFETY: Each pointer comes from this library or points to storage during its call, and nothing
    // uses the copy after the last call.
    unsafe {
        let mut copy = output(|copy| rmd_copied_items_create(Some(copy)));
        for text in texts {
            let status = rmd_copied_items_push_view(copy.as_ref(), text.as_ptr(), text.len());
            assert_eq!(status, RMD_OK);
        }
        let has_text = output(|has_text| rmd_copied_items_has_text(copy.as_ref(), Some(has_text)));
        let mut buffer =
            output(|buffer| rmd_copied_items_export(copy.as_ref(), format, Some(buffer)));
        let mut bytes = MaybeUninit::uninit();
        let count =
            output(|count| rmd_buffer_bytes(buffer.as_ref(), Some(&mut bytes), Some(count)));
        let text = slice::from_raw_parts(bytes.assume_init(), count).to_vec();
        assert_eq!(has_text, !text.is_empty());
        assert_eq!(rmd_buffer_free(Some(&mut buffer)), RMD_OK);
        assert_eq!(rmd_copied_items_free(Some(&mut copy)), RMD_OK);
        text
    }
}

#[test]
fn the_texts_of_views_are_copied_with_an_empty_line_between_them() {
    let texts = ["One", "", "2 * 3"];
    assert_eq!(copied(&texts, RMD_EXPORT_PLAIN_TEXT), b"One\n\n2 * 3");
    assert_eq!(copied(&texts, RMD_EXPORT_MARKDOWN), b"One\n\n2 \\* 3");
    assert_eq!(copied(&texts, RMD_EXPORT_HTML), b"<p>One</p><p>2 * 3</p>");
    assert_eq!(copied(&[], RMD_EXPORT_HTML), b"");
}

#[test]
fn a_copy_that_a_call_uses_is_not_freed() {
    // SAFETY: The output points to storage for a pointer.
    let mut copy = output(|copy| unsafe { rmd_copied_items_create(Some(copy)) });
    // SAFETY: The copy is from this library, and nothing frees it before the last call.
    let items = unsafe { copy.as_ref() }.map(|copy| copy.items.borrow_mut());
    // SAFETY: The copy is from this library.
    let status = unsafe { rmd_copied_items_free(Some(&mut copy)) };
    assert_eq!(status, RMD_RECURSIVE_CALL);
    drop(items);
    // SAFETY: The copy is from this library, and nothing uses it anymore.
    let status = unsafe { rmd_copied_items_free(Some(&mut copy)) };
    assert_eq!((status, copy.is_null()), (RMD_OK, true));
}
