import CRorkMarkdown
import Foundation

extension CoreCollectionLayout {
    /// A place in an item.
    ///
    /// A view of the app has only the places at its two edges.
    enum ItemPosition: Hashable {
        /// Above everything that the item shows, now and later.
        case start

        /// A place in the text of a document.
        case text(DocumentTextPosition)

        /// Below everything that the item shows, now and later.
        case end
    }

    /// A place in the content.
    struct Position: Hashable {
        var item: UInt64
        var position: ItemPosition

        init(item: UInt64, position: ItemPosition) {
            self.item = item
            self.position = position
        }
    }

    /// The selected part of the content, from its start to its end.
    struct Selection: Equatable {
        var start: Position
        var end: Position
    }

    /// The selected part of an item.
    ///
    /// An end that is `nil` lies at the edge of the item, so the part holds what arrives there later.
    struct SelectedItem: Equatable {
        var id: UInt64
        var start: DocumentTextPosition?
        var end: DocumentTextPosition?
    }

    /// The selection, whose ends move when their items go away.
    var selection: Selection? {
        find(RmdCollectionSelection()) { rmd_collection_layout_selection(layout, &$0, &$1) }
            .map(Selection.init)
    }

    /// Selects everything between two places, in whichever order they come.
    ///
    /// - Parameters:
    ///   - first: One end of the selection.
    ///   - second: The other end.
    ///   - document: The document of the item that both ends lie in, or `nil` if they lie in two
    ///     items.
    @MainActor
    func select(from first: Position, to second: Position, in document: DocumentLayout?) {
        withCore(of: document) { document in
            _ = find(RmdCollectionSelection()) {
                rmd_collection_layout_select(
                    layout,
                    RmdCollectionPosition(first),
                    RmdCollectionPosition(second),
                    document,
                    &$0,
                    &$1
                )
            }
        }
    }

    /// Selects everything, from the start of the first item to the end of the last one.
    func selectAll() {
        _ = find(RmdCollectionSelection()) {
            rmd_collection_layout_select_all(layout, &$0, &$1)
        }
    }

    func endSelection() {
        _ = rmd_collection_layout_end_selection(layout)
    }

    /// Returns the part of an item in the selection, or `nil` if the selection leaves it out.
    func selection(in id: UInt64) -> SelectedItem? {
        find(RmdDocumentSelection()) {
            rmd_collection_layout_selection_in_item(layout, nil, id, &$0, &$1)
        }.map { SelectedItem(id: id, $0) }
    }

    /// Returns the part of an item in any selection, such as the one that a finger changes now.
    func part(of selection: Selection, in id: UInt64) -> SelectedItem? {
        var selection = RmdCollectionSelection(
            start: RmdCollectionPosition(selection.start),
            end: RmdCollectionPosition(selection.end)
        )
        return find(RmdDocumentSelection()) {
            rmd_collection_layout_selection_in_item(layout, &selection, id, &$0, &$1)
        }.map { SelectedItem(id: id, $0) }
    }

    /// The items that the selection reaches with their selected parts, from top to bottom.
    var selectedItems: [SelectedItem] {
        all { rmd_collection_layout_selected_items(layout, $0, $1, &$2) }
            .map { (item: RmdSelectedItem) in SelectedItem(id: item.id, item.selection) }
    }

    /// Takes what a document kept of its selected part after its text changed.
    ///
    /// - Parameters:
    ///   - kept: The part, or `nil` if the text changed before an end of the selection, which ends
    ///     the whole selection.
    ///   - id: The id of the item.
    func keepSelection(_ kept: SelectedItem?, in id: UInt64) {
        guard let kept else {
            _ = rmd_collection_layout_keep_selection(layout, id, nil)
            return
        }
        var selection = RmdDocumentSelection(from: kept.start, to: kept.end)
        _ = rmd_collection_layout_keep_selection(layout, id, &selection)
    }

    /// Returns the order of two places, or `nil` if the content no longer has one of them.
    ///
    /// `document` is that of ``select(from:to:in:)``.
    @MainActor
    func compare(
        _ first: Position,
        _ second: Position,
        in document: DocumentLayout?
    ) -> ComparisonResult? {
        withCore(of: document) { document in
            find(Int8(0)) {
                rmd_collection_layout_position_order(
                    layout,
                    RmdCollectionPosition(first),
                    RmdCollectionPosition(second),
                    document,
                    &$0,
                    &$1
                )
            }.flatMap { ComparisonResult(rawValue: Int($0)) }
        }
    }

    @MainActor
    private func withCore<Result>(
        of document: DocumentLayout?,
        _ body: (OpaquePointer?) -> Result
    ) -> Result {
        document.map { $0.withCore(body) } ?? body(nil)
    }

    /// Calls an export that writes a value if there is one.
    private func find<Value>(
        _ empty: Value,
        _ export: (inout Value, inout Bool) -> RmdStatus
    ) -> Value? {
        var value = empty
        var hasValue = false
        return export(&value, &hasValue) == RMD_OK && hasValue ? value : nil
    }
}

extension CoreCollectionLayout.Position {
    fileprivate init(_ position: RmdCollectionPosition) {
        let place: CoreCollectionLayout.ItemPosition =
            switch position.kind {
            case RmdItemPositionKind(RMD_ITEM_POSITION_START): .start
            case RmdItemPositionKind(RMD_ITEM_POSITION_TEXT): .text(.init(position.text))
            default: .end
            }
        self.init(item: position.item, position: place)
    }
}

extension CoreCollectionLayout.Selection {
    fileprivate init(_ selection: RmdCollectionSelection) {
        self.init(start: .init(selection.start), end: .init(selection.end))
    }
}

extension CoreCollectionLayout.SelectedItem {
    fileprivate init(id: UInt64, _ selection: RmdDocumentSelection) {
        self.init(
            id: id,
            start: selection.has_start ? .init(selection.start) : nil,
            end: selection.has_end ? .init(selection.end) : nil
        )
    }
}

extension DocumentTextPosition {
    fileprivate init(_ position: RmdDocumentPosition) {
        self.init(fragment: LayoutFragmentID(position.fragment), offset: Int(position.offset))
    }
}

extension RmdDocumentPosition {
    fileprivate init(_ position: DocumentTextPosition) {
        self.init(fragment: RmdFragmentId(position.fragment), offset: UInt32(position.offset))
    }
}

extension RmdCollectionPosition {
    fileprivate init(_ position: CoreCollectionLayout.Position) {
        self.init()
        item = position.item
        switch position.position {
        case .start:
            kind = RmdItemPositionKind(RMD_ITEM_POSITION_START)
        case .text(let position):
            kind = RmdItemPositionKind(RMD_ITEM_POSITION_TEXT)
            text = RmdDocumentPosition(position)
        case .end:
            kind = RmdItemPositionKind(RMD_ITEM_POSITION_END)
        }
    }
}

extension RmdDocumentSelection {
    /// Creates the part of a document between two places, which reaches to the edge of the document
    /// where a place is `nil`.
    init(from start: DocumentTextPosition?, to end: DocumentTextPosition?) {
        self.init(
            start: start.map(RmdDocumentPosition.init) ?? RmdDocumentPosition(),
            end: end.map(RmdDocumentPosition.init) ?? RmdDocumentPosition(),
            has_start: start != nil,
            has_end: end != nil
        )
    }
}
