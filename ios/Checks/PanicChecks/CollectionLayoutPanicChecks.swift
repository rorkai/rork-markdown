import CRorkMarkdown

/// Panics in the exports that place the items of a scroll view.
extension PanicChecks {
    static func collectionLayoutChecks() -> [PanicCheck] {
        [collectionLayoutCreate()] + collectionCalls.map { poisoningCall($0) }
            + [collectionLayoutFree()]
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
                return rmd_collection_layout_set_sections(layout, &section, 1, &item, 1, change)
            },
            change("set_sizes") { layout, change in
                var size = RmdItemSize()
                return rmd_collection_layout_set_sizes(layout, &size, 1, change)
            },
            change("set_viewport") { layout, change in
                rmd_collection_layout_set_viewport(layout, RmdViewport(), change)
            },
            CollectionCall("scroll") { (rmd_collection_layout_scroll($0, 1), true) },
            CollectionCall("set_follows_end") {
                (rmd_collection_layout_set_follows_end($0, false), true)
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
        ]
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
