import CRorkMarkdown

/// Panics in the exports that lay out a whole document.
extension PanicChecks {
    static func documentLayoutChecks() -> [PanicCheck] {
        documentCalls.map { poisoningCall($0) }
            + [recentLayoutsAdd(), textElementCopy(), imagesWithoutText()]
            + objects.flatMap { [creation(of: $0), release(of: $0)] }
            + [droppedLayoutsReleaseNext(), droppedLayoutsFree(), fadesForget()]
            + [imageSizesBox(), imageSizesInDocument()]
            + [selectedTextsCreate(), selectedTextsFree(), touchedPoint(), touchedTextFree()]
    }

    /// An export that takes a document.
    private struct DocumentCall {
        let name: String

        /// Calls the export with outputs that hold something, and returns whether it emptied them.
        let call: (DocumentSample) -> (status: RmdStatus, isEmpty: Bool)
    }

    /// The exports that create an object and free it.
    private struct ObjectCalls {
        let create: String
        let free: String
        let make: (DocumentSample, inout OpaquePointer?) -> RmdStatus
        let release: (inout OpaquePointer?) -> RmdStatus
    }

    private static func change(
        _ name: String,
        _ call:
            @escaping (DocumentSample, UnsafeMutablePointer<RmdDocumentLayoutChange>)
            -> RmdStatus
    ) -> DocumentCall {
        DocumentCall(name: "rmd_document_layout_\(name)") { document in
            var change = RmdDocumentLayoutChange(anchor_shift: 1, earlier_height: 1)
            let status = call(document, &change)
            return (status, change.anchor_shift.isNaN && change.earlier_height.isNaN)
        }
    }

    private static func record(
        _ name: String,
        _ call: @escaping (DocumentSample) -> RmdStatus
    ) -> DocumentCall {
        DocumentCall(name: "rmd_document_layout_\(name)") { (call($0), true) }
    }

    private static func read<Value: Equatable>(
        _ name: String,
        from full: Value,
        to empty: Value,
        _ call: @escaping (DocumentSample, UnsafeMutablePointer<Value>) -> RmdStatus
    ) -> DocumentCall {
        DocumentCall(name: "rmd_document_layout_\(name)") { document in
            var value = full
            let status = call(document, &value)
            return (status, value == empty)
        }
    }

    private static var documentCalls: [DocumentCall] {
        changes + records + reads + places + selections + fades
    }

    private static var changes: [DocumentCall] {
        [
            change("apply") { rmd_document_layout_apply($0.layout, $0.update, true, true, $1) },
            change("wait_for_blocks") {
                rmd_document_layout_wait_for_blocks($0.layout, RmdTextCounts(), $1)
            },
            change("set_width_and_style") {
                rmd_document_layout_set_width_and_style(
                    $0.layout,
                    200,
                    $0.style,
                    RMD_KEPT_FRAGMENTS_ALL,
                    $1
                )
            },
            change("update_heights_off_screen") {
                rmd_document_layout_update_heights_off_screen($0.layout, $1)
            },
            change("images_changed") {
                rmd_document_layout_images_changed($0.layout, true, nil, 0, $1)
            },
            change("layout_visible") { document, change in
                var options = RmdVisibleAreaOptions()
                return rmd_document_layout_layout_visible(document.layout, 0, 700, &options, change)
            },
            change("layout_from_top") { rmd_document_layout_layout_from_top($0.layout, nil, $1) },
            change("install") { rmd_document_layout_install($0.layout, $0.job, $1) },
            change("code_views_changed") {
                rmd_document_layout_code_views_changed($0.layout, true, $1)
            },
            change("view_is_ready") { rmd_document_layout_view_is_ready($0.layout, 1, 1, $1) },
            change("set_view_heights") {
                rmd_document_layout_set_view_heights($0.layout, nil, 0, $1)
            },
            change("measure_views_again") {
                rmd_document_layout_measure_views_again($0.layout, nil, 0, $1)
            },
        ]
    }

    private static var records: [DocumentCall] {
        [
            record("wait_for_edit") { rmd_document_layout_wait_for_edit($0.layout) },
            record("wait_for_growth") { rmd_document_layout_wait_for_growth($0.layout) },
            record("keep_heights_off_screen") {
                rmd_document_layout_keep_heights_off_screen($0.layout)
            },
            record("set_visible_area") { document in
                var area = RmdVisibleArea()
                return rmd_document_layout_set_visible_area(document.layout, &area)
            },
            record("discard_lines") { rmd_document_layout_discard_lines($0.layout) },
            record("restore_lines") { rmd_document_layout_restore_lines($0.layout) },
            record("did_draw") { rmd_document_layout_did_draw($0.layout) },
            record("did_show_first_screen") {
                rmd_document_layout_did_show_first_screen($0.layout, 1)
            },
            record("set_highlighted_lines") {
                rmd_document_layout_set_highlighted_lines($0.layout, 1, true, 1)
            },
            record("code_colors_changed") {
                rmd_document_layout_code_colors_changed($0.layout, 1, 0, true)
            },
        ]
    }

    private static var reads: [DocumentCall] {
        [
            read("height_at_width", from: 1.0, to: 0.0) {
                rmd_document_layout_height_at_width($0.layout, 200, RMD_KEPT_FRAGMENTS_ALL, $1)
            },
            read("is_height_estimated", from: true, to: false) {
                rmd_document_layout_is_height_estimated($0.layout, $1)
            },
            read("awaits_heights_for_width", from: true, to: false) {
                rmd_document_layout_awaits_heights_for_width($0.layout, $1)
            },
            DocumentCall(name: "rmd_document_layout_extent") { document in
                var extent = RmdDocumentExtent(left: 1, right: 1, fills_width: true)
                let status = rmd_document_layout_extent(document.layout, &extent)
                return (status, extent.left + extent.right == 0 && !extent.fills_width)
            },
            read("needs_layout", from: true, to: false) {
                rmd_document_layout_needs_layout($0.layout, 0, 700, $1)
            },
            read("has_current_layout", from: true, to: false) {
                rmd_document_layout_has_current_layout($0.layout, 0, 700, $1)
            },
            read("take_job", from: unwritten, to: nil) {
                rmd_document_layout_take_job($0.layout, false, $1)
            },
            read("element", from: unwritten, to: nil) {
                rmd_document_layout_element($0.layout, $0.block, 0, $1)
            },
            read("take_events", from: 9, to: 0) {
                rmd_document_layout_take_events($0.layout, nil, 0, $1)
            },
            read("blocks", from: 9, to: 0) {
                rmd_document_layout_blocks($0.layout, 0, 700, 0, nil, 0, $1)
            },
            read("fragments", from: 9, to: 0) {
                rmd_document_layout_fragments($0.layout, 0, 700, false, nil, 0, $1)
            },
            read("block_fragments", from: 9, to: 0) {
                rmd_document_layout_block_fragments($0.layout, $0.block, nil, 0, $1)
            },
            read("code", from: 9, to: 0) {
                rmd_document_layout_code($0.layout, $0.block, nil, 0, $1)
            },
            read("share_blocks", from: 9, to: 0) {
                rmd_document_layout_share_blocks($0.layout, $0.recent, $1)
            },
        ]
    }

    private static var places: [DocumentCall] {
        [
            DocumentCall(name: "rmd_document_layout_state") { document in
                var state = RmdDocumentLayoutState()
                state.height = 1
                let status = rmd_document_layout_state(document.layout, &state)
                return (status, state.height == 0)
            },
            DocumentCall(name: "rmd_document_layout_block") { document in
                var block = RmdPlacedBlock()
                block.version = 1
                let status = rmd_document_layout_block(document.layout, document.block, &block)
                return (status, block.version == 0)
            },
            fragment("fragment") { rmd_document_layout_fragment($0.layout, RmdFragmentId(), $1) },
            fragment("fragment_below") { rmd_document_layout_fragment_below($0.layout, nil, $1) },
            fragment("fragment_above") { rmd_document_layout_fragment_above($0.layout, nil, $1) },
            DocumentCall(name: "rmd_document_layout_card_place") { document in
                var place = RmdCardPlace()
                place.right = 1
                var count = 9
                let status = rmd_document_layout_card_place(
                    document.layout,
                    document.block,
                    &place,
                    nil,
                    0,
                    &count
                )
                return (status, place.right == 0 && count == 0)
            },
            DocumentCall(name: "rmd_document_layout_link_at") { document in
                var link = RmdTouchedLink()
                link.fragment.version = 1
                let status = rmd_document_layout_link_at(document.layout, 0, 0, 0, nil, 0, &link)
                return (status, link.fragment.version == 0)
            },
            DocumentCall(name: "rmd_document_layout_task_box_at") { document in
                var reach = RmdTaskReach()
                var box = RmdTouchedTaskBox()
                box.fragment.version = 1
                let status = rmd_document_layout_task_box_at(
                    document.layout,
                    0,
                    0,
                    &reach,
                    nil,
                    0,
                    &box
                )
                return (status, box.fragment.version == 0)
            },
            DocumentCall(name: "rmd_document_layout_has_link") { document in
                var hasLink = true
                let status = rmd_document_layout_has_link(document.layout, nil, 0, &hasLink)
                return (status, !hasLink)
            },
            DocumentCall(name: "rmd_document_layout_take_dropped") { document in
                var dropped = unwritten
                var byteCount = 9
                let status = rmd_document_layout_take_dropped(document.layout, &dropped, &byteCount)
                return (status, dropped == nil && byteCount == 0)
            },
        ]
    }

    /// The exports that find the places of a selection.
    private static var selections: [DocumentCall] {
        [
            caret("caret_at") {
                rmd_document_layout_caret_at($0.layout, $0.texts, 0, 0, nil, 0, $1)
            },
            caret("move_caret") { document, moved in
                var caret = RmdCaret()
                return rmd_document_layout_move_caret(
                    document.layout,
                    document.texts,
                    &caret,
                    1,
                    true,
                    nil,
                    0,
                    moved
                )
            },
            selection("character_at") {
                rmd_document_layout_character_at($0.layout, $0.texts, 0, 0, nil, 0, $1)
            },
            selection("shown_character") { document, shown in
                var word = RmdDocumentSelection()
                return rmd_document_layout_shown_character(
                    document.layout,
                    document.texts,
                    0,
                    0,
                    nil,
                    0,
                    &word,
                    shown
                )
            },
            selection("word_beside_formulas") { document, found in
                var position = RmdDocumentPosition()
                var word = RmdDocumentSelection()
                return rmd_document_layout_word_beside_formulas(
                    document.layout,
                    document.texts,
                    &position,
                    true,
                    &word,
                    found
                )
            },
            selection("text_around") { document, line in
                var caret = RmdCaret()
                return rmd_document_layout_text_around(
                    document.layout,
                    document.texts,
                    &caret,
                    true,
                    line
                )
            },
            selection("whole_characters") { document, whole in
                var selection = RmdDocumentSelection()
                return rmd_document_layout_whole_characters(
                    document.layout,
                    document.texts,
                    &selection,
                    whole
                )
            },
            selection("kept_selection") { document, kept in
                var selection = RmdDocumentSelection()
                return rmd_document_layout_kept_selection(
                    document.layout,
                    document.texts,
                    &selection,
                    kept
                )
            },
            read("selected_areas", from: 9, to: 0) { document, count in
                var selection = RmdDocumentSelection()
                return rmd_document_layout_selected_areas(
                    document.layout,
                    document.texts,
                    &selection,
                    0,
                    700,
                    nil,
                    0,
                    nil,
                    0,
                    count
                )
            },
            record("hold_selection") { document in
                var selection = RmdDocumentSelection()
                return rmd_document_layout_hold_selection(
                    document.layout,
                    document.texts,
                    &selection
                )
            },
            read("touched_text", from: unwritten, to: nil) {
                rmd_document_layout_touched_text($0.layout, 0, 0, nil, 0, $1)
            },
            DocumentCall(name: "rmd_document_layout_caret_frame") { document in
                var caret = RmdCaret()
                var frame = RmdFrame(left: 1, top: 1, right: 1, bottom: 1)
                var hasFrame = true
                let status = rmd_document_layout_caret_frame(
                    document.layout,
                    document.texts,
                    &caret,
                    2,
                    nil,
                    0,
                    &frame,
                    &hasFrame
                )
                return (status, frame.right + frame.bottom == 0 && !hasFrame)
            },
            DocumentCall(name: "rmd_document_layout_position_order") { document in
                var order: Int8 = 1
                var hasOrder = true
                let status = rmd_document_layout_position_order(
                    document.layout,
                    RmdDocumentPosition(),
                    RmdDocumentPosition(),
                    &order,
                    &hasOrder
                )
                return (status, order == 0 && !hasOrder)
            },
        ]
    }

    private static func caret(
        _ name: String,
        _ call: @escaping (DocumentSample, UnsafeMutablePointer<RmdCaret>) -> RmdStatus
    ) -> DocumentCall {
        DocumentCall(name: "rmd_document_layout_\(name)") { document in
            var caret = RmdCaret()
            caret.position.fragment.version = 1
            let status = call(document, &caret)
            return (status, caret.position.fragment.version == 0)
        }
    }

    private static func selection(
        _ name: String,
        _ call:
            @escaping (DocumentSample, UnsafeMutablePointer<RmdDocumentSelection>)
            -> RmdStatus
    ) -> DocumentCall {
        DocumentCall(name: "rmd_document_layout_\(name)") { document in
            var selection = RmdDocumentSelection()
            (selection.has_start, selection.has_end) = (true, true)
            let status = call(document, &selection)
            return (status, !selection.has_start && !selection.has_end)
        }
    }

    private static func selectedTextsCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_selected_texts_create")
        let texts = panicking(in: check.export) { rmd_selected_texts_create() }
        check.expect(texts == nil, "returned an object")
        let later = rmd_selected_texts_create()
        check.expect(later != nil, "failed once the panic was over")
        rmd_selected_texts_free(later)
        return check.result
    }

    private static func selectedTextsFree() -> PanicCheck {
        var check = Expectations(export: "rmd_selected_texts_free")
        let texts = rmd_selected_texts_create()
        check.expect(texts != nil, "had nothing to free")
        panicking(in: check.export) { rmd_selected_texts_free(texts) }
        return check.result
    }

    /// Checks that a panic while the core looks for the character under a finger empties the outputs.
    private static func touchedPoint() -> PanicCheck {
        var check = Expectations(export: "rmd_document_layout_touched_point")
        let document = DocumentSample()
        guard let touched = document.touchedText() else {
            return check.failing("could not touch a text before the check")
        }
        defer { rmd_touched_text_free(touched) }
        var (x, y, hasPoint) = (1.0, 1.0, true)
        let status = panicking(in: check.export) {
            rmd_document_layout_touched_point(document.layout, nil, touched, &x, &y, &hasPoint)
        }
        check.expect(status, RMD_PANIC)
        check.expect(x == 0 && y == 0 && !hasPoint, "left a point in its outputs")
        return check.result
    }

    private static func touchedTextFree() -> PanicCheck {
        var check = Expectations(export: "rmd_touched_text_free")
        let document = DocumentSample()
        let touched = document.touchedText()
        check.expect(touched != nil, "had nothing to free")
        panicking(in: check.export) { rmd_touched_text_free(touched) }
        return check.result
    }

    /// The exports that ask how the content of a document fades in.
    private static var fades: [DocumentCall] {
        [
            fades("rmd_fades_update", from: 1) { fades, document, end in
                var update = RmdFadesUpdate(end: end, is_replaced: true)
                let status = rmd_fades_update(fades, document.layout, 0, 100, 0, &update)
                end = update.is_replaced ? 1 : update.end
                return status
            },
            fades("rmd_fades_start", from: 1) { fades, document, start in
                rmd_fades_start(fades, document.layout, RMD_FADING_BLOCK, document.block, 0, &start)
            },
            fades("rmd_fades_areas", from: 1) { fades, document, rest in
                var area = RmdFadeArea()
                var count = 9
                let status = rmd_fades_areas(
                    fades,
                    document.layout,
                    RmdFragmentId(),
                    0,
                    100,
                    0,
                    &area,
                    1,
                    &rest,
                    &count
                )
                rest = count == 0 ? rest : 1
                return status
            },
        ]
    }

    /// Checks a call on the fades of a view, whose time is negative infinity when nothing fades in.
    private static func fades(
        _ name: String,
        from full: Double,
        _ call: @escaping (OpaquePointer?, DocumentSample, inout Double) -> RmdStatus
    ) -> DocumentCall {
        DocumentCall(name: name) { document in
            var fades: OpaquePointer?
            _ = rmd_fades_create(&fades)
            defer { _ = rmd_fades_free(&fades) }
            var time = full
            let status = call(fades, document, &time)
            return (status, time == -.infinity)
        }
    }

    private static func fadesForget() -> PanicCheck {
        var check = Expectations(export: "rmd_fades_forget")
        var fades: OpaquePointer?
        _ = rmd_fades_create(&fades)
        defer { _ = rmd_fades_free(&fades) }
        check.expect(panicking(in: check.export) { rmd_fades_forget(fades) }, RMD_PANIC)
        check.expect(rmd_fades_forget(fades) == RMD_OK, "failed once the panic was over")
        return check.result
    }

    private static func fragment(
        _ name: String,
        _ call: @escaping (DocumentSample, UnsafeMutablePointer<RmdPlacedFragment>) -> RmdStatus
    ) -> DocumentCall {
        DocumentCall(name: "rmd_document_layout_\(name)") { document in
            var fragment = RmdPlacedFragment()
            fragment.serial = 1
            let status = call(document, &fragment)
            return (status, fragment.serial == 0)
        }
    }

    /// Checks that a panic of a call poisons its document for every other call.
    private static func poisoningCall(_ panickingCall: DocumentCall) -> PanicCheck {
        var check = Expectations(export: panickingCall.name)
        let document = DocumentSample()
        guard document.isReady else {
            return check.failing("could not lay out a document before the check")
        }
        let (status, isEmpty) = panicking(in: check.export) { panickingCall.call(document) }
        check.expect(status, RMD_PANIC)
        check.expect(isEmpty, "left something in its outputs")
        for other in documentCalls {
            let (later, isEmpty) = other.call(document)
            check.expect(
                later == RMD_POISONED && isEmpty,
                "\(other.name) returned \(describe(later)) on the poisoned document"
            )
        }
        check.expect(
            document.free() == RMD_OK,
            "left a document that rmd_document_layout_free refused"
        )
        return check.result
    }

    private static var objects: [ObjectCalls] {
        [
            ObjectCalls(
                create: "rmd_document_update_create",
                free: "rmd_document_update_free",
                make: { rmd_document_update_create($0.content, &$1) },
                release: { rmd_document_update_free(&$0) }
            ),
            ObjectCalls(
                create: "rmd_document_style_create",
                free: "rmd_document_style_free",
                make: { DocumentSample.makeStyle(&$1) },
                release: { rmd_document_style_free(&$0) }
            ),
            ObjectCalls(
                create: "rmd_document_layout_create",
                free: "rmd_document_layout_free",
                make: { $0.makeLayout(&$1) },
                release: { rmd_document_layout_free(&$0) }
            ),
            ObjectCalls(
                create: "rmd_recent_layouts_create",
                free: "rmd_recent_layouts_free",
                make: { rmd_recent_layouts_create(&$1) },
                release: { rmd_recent_layouts_free(&$0) }
            ),
            ObjectCalls(
                create: "rmd_copied_items_create",
                free: "rmd_copied_items_free",
                make: { rmd_copied_items_create(&$1) },
                release: { rmd_copied_items_free(&$0) }
            ),
            ObjectCalls(
                create: "rmd_fades_create",
                free: "rmd_fades_free",
                make: { rmd_fades_create(&$1) },
                release: { rmd_fades_free(&$0) }
            ),
            ObjectCalls(
                create: "rmd_image_sizes_with_picture",
                free: "rmd_image_sizes_free",
                make: { rmd_image_sizes_with_picture(nil, nil, 0, 90, 20, &$1) },
                release: { rmd_image_sizes_free(&$0) }
            ),
        ]
    }

    private static func creation(of object: ObjectCalls) -> PanicCheck {
        var check = Expectations(export: object.create)
        let document = DocumentSample()
        var pointer = unwritten
        let status = panicking(in: check.export) { object.make(document, &pointer) }
        check.expect(status, RMD_PANIC)
        check.expect(pointer == nil, "left an object in its output")
        check.expect(object.make(document, &pointer) == RMD_OK, "failed once the panic was over")
        check.expect(
            object.release(&pointer) == RMD_OK,
            "made an object that \(object.free) refused"
        )
        return check.result
    }

    private static func release(of object: ObjectCalls) -> PanicCheck {
        var check = Expectations(export: object.free)
        let document = DocumentSample()
        var pointer: OpaquePointer?
        guard object.make(document, &pointer) == RMD_OK else {
            return check.failing("\(object.create) failed before the check")
        }
        let status = panicking(in: check.export) { object.release(&pointer) }
        check.expect(status, RMD_PANIC)
        check.expect(pointer == nil, "left the caller's pointer set")
        check.expect(object.release(&pointer) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    private static func recentLayoutsAdd() -> PanicCheck {
        var check = Expectations(export: "rmd_recent_layouts_add")
        let document = DocumentSample()
        var other: OpaquePointer?
        _ = rmd_recent_layouts_create(&other)
        let status = panicking(in: check.export) { rmd_recent_layouts_add(document.recent, other) }
        check.expect(status, RMD_PANIC)
        check.expect(
            rmd_recent_layouts_add(document.recent, other) == RMD_OK,
            "failed once the panic was over"
        )
        _ = rmd_recent_layouts_free(&other)
        return check.result
    }

    private static func imageSizesBox() -> PanicCheck {
        var check = Expectations(export: "rmd_image_sizes_box")
        var (width, height) = (9.0, 9.0)
        var room = RmdImageRoom()
        room.maximum_width = 300
        room.line_height = 20
        let status = panicking(in: check.export) {
            rmd_image_sizes_box(nil, nil, 0, true, &room, &width, &height)
        }
        check.expect(status, RMD_PANIC)
        check.expect(width == 0 && height == 0, "left a size in its outputs")
        check.expect(
            rmd_image_sizes_box(nil, nil, 0, true, &room, &width, &height) == RMD_OK
                && width == 300 && height == 200,
            "failed once the panic was over"
        )
        return check.result
    }

    private static func imageSizesInDocument() -> PanicCheck {
        var check = Expectations(export: "rmd_image_sizes_in_document")
        let document = DocumentSample()
        var sizes: OpaquePointer?
        guard rmd_image_sizes_with_picture(nil, nil, 0, 90, 20, &sizes) == RMD_OK else {
            return check.failing("could not create sizes before the check")
        }
        var kept = unwritten
        let status = panicking(in: check.export) {
            rmd_image_sizes_in_document(sizes, document.layout, &kept)
        }
        check.expect(status, RMD_PANIC)
        check.expect(kept == nil, "left sizes in its output")
        check.expect(
            rmd_image_sizes_in_document(sizes, document.layout, &kept) == RMD_POISONED,
            "left the document usable"
        )
        _ = rmd_image_sizes_free(&sizes)
        return check.result
    }

    private static func textElementCopy() -> PanicCheck {
        var check = Expectations(export: "rmd_text_element_copy")
        let document = DocumentSample()
        var element: OpaquePointer?
        var copy = unwritten
        _ = rmd_document_layout_element(document.layout, document.block, 0, &element)
        let status = panicking(in: check.export) { rmd_text_element_copy(element, &copy) }
        check.expect(status, RMD_PANIC)
        check.expect(copy == nil, "left an element in its output")
        check.expect(rmd_text_element_copy(element, &copy) == RMD_OK, "failed after the panic")
        _ = rmd_text_element_free(&copy)
        _ = rmd_text_element_free(&element)
        return check.result
    }

    private static func imagesWithoutText() -> PanicCheck {
        var check = Expectations(export: "rmd_text_element_images_without_text")
        let document = DocumentSample()
        var element: OpaquePointer?
        var count = 9
        _ = rmd_document_layout_element(document.layout, document.block, 0, &element)
        let status = panicking(in: check.export) {
            rmd_text_element_images_without_text(element, nil, 0, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left a number in its output")
        check.expect(
            rmd_text_element_images_without_text(element, nil, 0, &count) == RMD_OK,
            "failed after the panic"
        )
        _ = rmd_text_element_free(&element)
        return check.result
    }

    private static func droppedLayoutsReleaseNext() -> PanicCheck {
        var check = Expectations(export: "rmd_dropped_layouts_release_next")
        let document = DocumentSample()
        guard var dropped = document.dropLayouts() else {
            return check.failing("could not drop a layout before the check")
        }
        var byteCount = 9
        var isEmpty = true
        let status = panicking(in: check.export) {
            rmd_dropped_layouts_release_next(dropped, &byteCount, &isEmpty)
        }
        check.expect(status, RMD_PANIC)
        check.expect(byteCount == 0 && !isEmpty, "left values in its outputs")
        while !isEmpty,
            rmd_dropped_layouts_release_next(dropped, &byteCount, &isEmpty) == RMD_OK
        {}
        check.expect(isEmpty, "released nothing after the panic")
        _ = rmd_dropped_layouts_free(&dropped)
        return check.result
    }

    private static func droppedLayoutsFree() -> PanicCheck {
        var check = Expectations(export: "rmd_dropped_layouts_free")
        let document = DocumentSample()
        guard var dropped = document.dropLayouts() else {
            return check.failing("could not drop a layout before the check")
        }
        let status = panicking(in: check.export) { rmd_dropped_layouts_free(&dropped) }
        check.expect(status, RMD_PANIC)
        check.expect(dropped == nil, "left the caller's pointer set")
        check.expect(rmd_dropped_layouts_free(&dropped) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }
}

/// A document of one block with a layout, and what the exports take besides.
final class DocumentSample {
    private(set) var layout: OpaquePointer?
    private(set) var content: OpaquePointer?
    private(set) var update: OpaquePointer?
    private(set) var style: OpaquePointer?
    private(set) var recent: OpaquePointer?
    let texts = rmd_selected_texts_create()

    /// A job that has laid out the document, whose results the document does not have yet.
    private(set) var job: OpaquePointer?

    /// The id of the only block.
    private(set) var block: UInt64 = 0

    /// What reading the columns of the latest row returned, and their number, or `nil` without a
    /// table.
    private(set) var columns: (status: RmdStatus, count: Int)?

    /// The lines of the element that was laid out last.
    private var fragment: OpaquePointer?

    private var fonts = PanicChecks.fontState()
    private var textStyle = PanicChecks.layoutStyle()

    init(of markdown: String = "Hello, world\n") {
        var change = RmdDocumentLayoutChange()
        content = PanicChecks.content(of: markdown)
        _ = rmd_document_update_create(content, &update)
        _ = Self.makeStyle(&style)
        _ = rmd_recent_layouts_create(&recent)
        _ = makeLayout(&layout)
        _ = rmd_document_layout_apply(layout, update, true, true, &change)
        _ = rmd_document_layout_take_job(layout, false, &job)
        block = placedBlock()?.id ?? 0
        _ = runJob()
    }

    deinit {
        _ = rmd_layout_job_free(&job)
        _ = rmd_layout_fragment_free(&fragment)
        _ = rmd_document_layout_free(&layout)
        _ = rmd_recent_layouts_free(&recent)
        _ = rmd_document_style_free(&style)
        _ = rmd_document_update_free(&update)
        _ = rmd_document_content_free(&content)
        _ = rmd_layout_style_free(&textStyle)
        _ = rmd_font_state_free(&fonts)
        rmd_selected_texts_free(texts)
    }

    var isReady: Bool { layout != nil && job != nil }

    func free() -> RmdStatus { rmd_document_layout_free(&layout) }

    /// Shows the text of the document and returns what a finger at its start touches.
    func touchedText() -> OpaquePointer? {
        var change = RmdDocumentLayoutChange()
        var touched: OpaquePointer?
        _ = rmd_document_layout_install(layout, job, &change)
        _ = rmd_document_layout_touched_text(layout, 0, 0, nil, 0, &touched)
        return touched
    }

    func runJob() -> RmdStatus {
        var callbacks = callbacks.layout
        return rmd_layout_job_run(job, &callbacks)
    }

    /// Returns the job, which the caller frees.
    func takeJob() -> OpaquePointer? {
        defer { job = nil }
        return job
    }

    /// Returns the lines of the element, which the caller frees.
    func takeFragment() -> OpaquePointer? {
        defer { fragment = nil }
        return fragment
    }

    /// Installs the results of the job, and returns the number of fragments that the block then
    /// has.
    func fragmentCount() -> Int {
        var change = RmdDocumentLayoutChange()
        _ = rmd_document_layout_install(layout, job, &change)
        return placedBlock()?.fragment_count ?? 0
    }

    private func placedBlock() -> RmdPlacedBlock? {
        var block = RmdPlacedBlock()
        var count = 0
        let status = rmd_document_layout_blocks(
            layout,
            -.infinity,
            .infinity,
            0,
            &block,
            1,
            &count
        )
        return status == RMD_OK && count == 1 ? block : nil
    }

    static func makeStyle(_ style: inout OpaquePointer?) -> RmdStatus {
        var values = RmdDocumentStyleValues()
        values.code_header_baseline = .nan
        return rmd_document_style_create(&values, nil, nil, &style)
    }

    func makeLayout(_ layout: inout OpaquePointer?) -> RmdStatus {
        var callbacks = callbacks
        return rmd_document_layout_create(370, style, &callbacks, &layout)
    }

    /// Shows the document and then nothing, and returns the layouts that it showed.
    func dropLayouts() -> OpaquePointer?? {
        var change = RmdDocumentLayoutChange()
        var dropped: OpaquePointer?
        var byteCount = 0
        guard rmd_document_layout_install(layout, job, &change) == RMD_OK,
            rmd_document_layout_wait_for_blocks(layout, RmdTextCounts(), &change) == RMD_OK,
            rmd_document_layout_take_dropped(layout, &dropped, &byteCount) == RMD_OK,
            dropped != nil
        else {
            return nil
        }
        return dropped
    }

    /// Answers what the core asks, and keeps each fragment as the context itself.
    private var callbacks: RmdDocumentCallbacks {
        var callbacks = RmdDocumentCallbacks()
        callbacks.layout.context = Unmanaged.passUnretained(self).toOpaque()
        callbacks.layout.sources = { context, _, _, sources in
            guard let context, let sources else {
                return false
            }
            let document = Unmanaged<DocumentSample>.fromOpaque(context).takeUnretainedValue()
            sources.pointee.fonts = document.fonts
            sources.pointee.style = document.textStyle
            return true
        }
        callbacks.layout.font = { _, font, _, _ in font == 0 }
        callbacks.layout.bullet_bounds = { _, _, _ in }
        callbacks.layout.make_fragment = { context, element, _ in
            guard let context, let element = element?.pointee else {
                return nil
            }
            let document = Unmanaged<DocumentSample>.fromOpaque(context).takeUnretainedValue()
            var text = element.text
            _ = rmd_attributed_text_free(&text)
            _ = rmd_layout_fragment_free(&document.fragment)
            document.fragment = element.fragment
            if let table = element.table {
                var contents = RmdTableContents()
                contents.column_count = 99
                let status = rmd_table_measures_contents(table, &contents)
                document.columns = (status, contents.column_count)
            }
            return context
        }
        return callbacks
    }
}
