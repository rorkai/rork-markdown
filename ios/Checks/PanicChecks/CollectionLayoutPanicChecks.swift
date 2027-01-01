import CRorkMarkdown

/// Panics in the exports that place the items of a scroll view and select over them.
extension PanicChecks {
    static func collectionLayoutChecks() -> [PanicCheck] {
        [collectionLayoutCreate()] + collectionCalls.map { poisoningCall($0) }
            + [collectionLayoutFree()] + copyCalls.map { copyCall($0.name, $0.call) }
    }

    /// An export that takes a collection.
    private struct CollectionCall {
        let name: String

        /// Calls the export with outputs that hold something, and returns whether it emptied them.
        let call: (OpaquePointer?) -> (status: RmdStatus, isEmpty: Bool)

        init(_ name: String, _ call: @escaping (OpaquePointer?) -> (RmdStatus, Bool)) {
            self.name = "rmd_collection_layout_\(name)"
            self.call = call
        }
    }

    private static func change(
        _ name: String,
        _ call:
            @escaping (OpaquePointer?, UnsafeMutablePointer<RmdCollectionLayoutChange>)
            -> RmdStatus
    ) -> CollectionCall {
        CollectionCall(name) { layout in
            var change = RmdCollectionLayoutChange(
                offset_shift: 1,
                offset: 1,
                height: 1,
                changes_height: true
            )
            let status = call(layout, &change)
            let sum = change.offset_shift + change.offset + change.height
            return (status, sum == 0 && !change.changes_height)
        }
    }

    private static func find(
        _ name: String,
        _ call:
            @escaping (
                OpaquePointer?, UnsafeMutablePointer<RmdItemPlace>, UnsafeMutablePointer<Bool>
            ) -> RmdStatus
    ) -> CollectionCall {
        CollectionCall(name) { layout in
            var place = RmdItemPlace()
            place.id = 1
            place.width = 1
            var hasItem = true
            let status = call(layout, &place, &hasItem)
            return (status, place.id == 0 && place.width == 0 && !hasItem)
        }
    }

    private static func list<Place>(
        _ name: String,
        of place: Place,
        _ call:
            @escaping (
                OpaquePointer?, UnsafeMutablePointer<Place>, UnsafeMutablePointer<Int>
            ) -> RmdStatus
    ) -> CollectionCall {
        CollectionCall(name) { layout in
            var place = place
            var count = 1
            let status = call(layout, &place, &count)
            return (status, count == 0)
        }
    }

    private static var collectionCalls: [CollectionCall] {
        [
            change("set_sections") { layout, change in
                var section = RmdSection()
                var item = RmdItem()
                section.item_count = 1
                let update = RmdCollectionUpdate()
                return rmd_collection_layout_set_sections(
                    layout,
                    &section,
                    1,
                    &item,
                    1,
                    update,
                    change
                )
            },
            change("advance_heights") { rmd_collection_layout_advance_heights($0, 0, $1) },
            CollectionCall("has_moving_heights") { layout in
                var hasMovingHeights = true
                let status = rmd_collection_layout_has_moving_heights(layout, &hasMovingHeights)
                return (status, !hasMovingHeights)
            },
            list("closed_items", of: UInt64(1)) {
                rmd_collection_layout_closed_items($0, $1, 1, $2)
            },
            change("set_sizes") { layout, change in
                var size = RmdItemSize()
                let update = RmdCollectionUpdate()
                return rmd_collection_layout_set_sizes(layout, &size, 1, update, change)
            },
            change("set_viewport") { layout, change in
                rmd_collection_layout_set_viewport(layout, RmdViewport(), change)
            },
            CollectionCall("scroll") { (rmd_collection_layout_scroll($0, 1), true) },
            CollectionCall("distance_to_end") { layout in
                var end = RmdEndDistance(height: 1, is_exact: true)
                let status = rmd_collection_layout_distance_to_end(layout, 0, &end)
                return (status, end.height == 0 && !end.is_exact)
            },
            CollectionCall("set_needs_layout") {
                (rmd_collection_layout_set_needs_layout($0, 0, false), true)
            },
            CollectionCall("offset") { layout in
                var offset = 1.0
                let status = rmd_collection_layout_offset(layout, &offset)
                return (status, offset == 0)
            },
            CollectionCall("offset_of_item") { layout in
                var offset = 1.0
                var hasItem = true
                let status = rmd_collection_layout_offset_of_item(
                    layout,
                    0,
                    RmdScrollPosition(RMD_SCROLL_POSITION_TOP),
                    &offset,
                    &hasItem
                )
                return (status, offset == 0 && !hasItem)
            },
            find("place") { rmd_collection_layout_place($0, 0, $1, $2) },
            find("next_item") { rmd_collection_layout_next_item($0, 100, $1, $2) },
            list("items_in", of: RmdItemPlace()) {
                rmd_collection_layout_items_in($0, 0, 100, $1, 1, $2)
            },
            list("sections_in", of: RmdSectionPlace()) {
                rmd_collection_layout_sections_in($0, 0, 100, $1, 1, $2)
            },
            list("far_items", of: RmdItemPlace()) {
                rmd_collection_layout_far_items($0, 100, $1, 1, $2)
            },
        ] + selectionCalls
    }

    private static func selection(
        _ name: String,
        _ call:
            @escaping (
                OpaquePointer?, UnsafeMutablePointer<RmdCollectionSelection>,
                UnsafeMutablePointer<Bool>
            ) -> RmdStatus
    ) -> CollectionCall {
        CollectionCall(name) { layout in
            var selection = RmdCollectionSelection()
            selection.end.item = 1
            var hasSelection = true
            let status = call(layout, &selection, &hasSelection)
            return (status, selection.end.item == 0 && !hasSelection)
        }
    }

    private static var selectionCalls: [CollectionCall] {
        let position = RmdCollectionPosition()
        return [
            selection("select") {
                rmd_collection_layout_select($0, position, position, nil, $1, $2)
            },
            selection("select_all") { rmd_collection_layout_select_all($0, $1, $2) },
            selection("selection") { rmd_collection_layout_selection($0, $1, $2) },
            CollectionCall("end_selection") { (rmd_collection_layout_end_selection($0), true) },
            CollectionCall("selection_in_item") { layout in
                var selection = RmdDocumentSelection()
                selection.has_end = true
                var hasSelection = true
                let status = rmd_collection_layout_selection_in_item(
                    layout,
                    nil,
                    0,
                    &selection,
                    &hasSelection
                )
                return (status, !selection.has_end && !hasSelection)
            },
            list("selected_items", of: RmdSelectedItem()) {
                rmd_collection_layout_selected_items($0, $1, 1, $2)
            },
            CollectionCall("keep_selection") {
                (rmd_collection_layout_keep_selection($0, 0, nil), true)
            },
            CollectionCall("position_order") { layout in
                var order: Int8 = 1
                var hasOrder = true
                let status = rmd_collection_layout_position_order(
                    layout,
                    position,
                    position,
                    nil,
                    &order,
                    &hasOrder
                )
                return (status, order == 0 && !hasOrder)
            },
        ]
    }

    private typealias CopyCall = (
        _ copy: OpaquePointer?, _ document: OpaquePointer?, _ buffer: inout OpaquePointer?
    ) -> RmdStatus

    private static var copyCalls: [(name: String, call: CopyCall)] {
        [
            (
                "rmd_copied_items_push_document",
                { copy, document, _ in
                    var selection = RmdDocumentSelection()
                    return rmd_copied_items_push_document(copy, document, &selection)
                }
            ),
            (
                "rmd_copied_items_push_view",
                { copy, _, _ in rmd_copied_items_push_view(copy, [0x41], 1) }
            ),
            (
                "rmd_copied_items_export",
                { copy, _, buffer in
                    rmd_copied_items_export(copy, RMD_EXPORT_PLAIN_TEXT, &buffer)
                }
            ),
        ]
    }

    /// Checks that a panic of a call leaves the copy as it was, so that the call works afterward.
    private static func copyCall(_ name: String, _ call: CopyCall) -> PanicCheck {
        var check = Expectations(export: name)
        var copy: OpaquePointer?
        guard rmd_copied_items_create(&copy) == RMD_OK else {
            return check.failing("could not create a copy before the check")
        }
        defer { _ = rmd_copied_items_free(&copy) }
        var buffer: OpaquePointer?
        let documents = [DocumentSample(), DocumentSample()]
        withExtendedLifetime(documents) {
            let status = panicking(in: name) { call(copy, documents[0].layout, &buffer) }
            check.expect(status, RMD_PANIC)
            check.expect(buffer == nil, "left a buffer in its output")
            check.expect(
                call(copy, documents[1].layout, &buffer) == RMD_OK,
                "failed once the panic was over"
            )
        }
        _ = rmd_buffer_free(&buffer)
        return check.result
    }

    /// Checks that a panic of a call poisons its collection for every other call.
    private static func poisoningCall(_ panickingCall: CollectionCall) -> PanicCheck {
        var check = Expectations(export: panickingCall.name)
        var layout: OpaquePointer?
        guard rmd_collection_layout_create(&layout) == RMD_OK else {
            return check.failing("could not create a collection before the check")
        }
        let (status, isEmpty) = panicking(in: check.export) { panickingCall.call(layout) }
        check.expect(status, RMD_PANIC)
        check.expect(isEmpty, "left something in its outputs")
        for other in collectionCalls {
            let (later, isEmpty) = other.call(layout)
            check.expect(
                later == RMD_POISONED && isEmpty,
                "\(other.name) returned \(describe(later)) on the poisoned collection"
            )
        }
        check.expect(
            rmd_collection_layout_free(&layout) == RMD_OK,
            "left a collection that rmd_collection_layout_free refused"
        )
        return check.result
    }

    private static func collectionLayoutCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_collection_layout_create")
        var layout = unwritten
        let status = panicking(in: check.export) { rmd_collection_layout_create(&layout) }
        check.expect(status, RMD_PANIC)
        check.expect(layout == nil, "left a collection in its output")
        check.expect(
            rmd_collection_layout_create(&layout) == RMD_OK,
            "failed once the panic was over"
        )
        _ = rmd_collection_layout_free(&layout)
        return check.result
    }

    private static func collectionLayoutFree() -> PanicCheck {
        var check = Expectations(export: "rmd_collection_layout_free")
        var layout: OpaquePointer?
        guard rmd_collection_layout_create(&layout) == RMD_OK else {
            return check.failing("could not create a collection before the check")
        }
        let status = panicking(in: check.export) { rmd_collection_layout_free(&layout) }
        check.expect(status, RMD_PANIC)
        check.expect(layout == nil, "left the caller's pointer set")
        check.expect(rmd_collection_layout_free(&layout) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }
}
