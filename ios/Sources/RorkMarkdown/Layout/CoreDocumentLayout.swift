import CRorkMarkdown
import CoreGraphics

/// The layout of a document in the core, which keeps the blocks with their places and their
/// laid-out elements.
///
/// While a call runs, the core asks ``callbacks``, and those can ask a renderer of the app. A call
/// on the document that the app makes from there finds nothing and changes nothing.
///
/// The document is not thread-safe. ``DocumentLayout`` calls it on the main actor.
final class CoreDocumentLayout {
    /// What a call changed for the views that show the document.
    struct Change {
        /// How far in points the content at the anchor moved down, or `nil` when the views show the
        /// latest places already.
        let anchorShift: CGFloat?

        /// The height that the document had before, or `nil` when it did not change.
        let earlierHeight: CGFloat?
    }

    /// The answers to what the core asks.
    let callbacks: LayoutCallbacks

    /// What the document is like after the latest call that changed it.
    private(set) var state = RmdDocumentLayoutState()

    /// Whether the core works on a call that changes the document or that can ask the app, so that
    /// it takes no other one.
    private(set) var isBusy = false

    /// Whether the core failed, after which the document has nothing to show.
    private(set) var hasFailed = false

    /// What the view that owns the anchor shows.
    private var visibleArea = RmdVisibleArea()

    /// Whether the core has an earlier ``visibleArea``.
    private var isVisibleAreaStale = false

    /// Whether the core has an earlier ``anchor`` than the one that the view set.
    private var isAnchorStale = false

    private var layout: OpaquePointer?

    /// The core's copy of the latest style.
    private var style: OpaquePointer?

    /// Creates an empty document.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at.
    ///   - style: The style of the document.
    ///   - callbacks: The answers to what the core asks.
    init(width: CGFloat, style: CoreDocumentStyle, callbacks: LayoutCallbacks) {
        self.callbacks = callbacks
        self.style = style.makePointer()
        visibleArea.scroll_end_start = 1
        var functions = callbacks.makeDocumentFunctions()
        hasFailed =
            rmd_document_layout_create(width, self.style, &functions, &layout) != RMD_OK
        readState()
    }

    deinit {
        change { rmd_document_layout_wait_for_blocks($0, RmdTextCounts(), $1) }
        releaseDroppedLayouts()
        _ = rmd_document_layout_free(&layout)
        _ = rmd_document_style_free(&style)
    }

    /// Calls an export that changes the document.
    ///
    /// - Parameter export: Calls the export with the document and the place for its change.
    /// - Returns: What the call changed for the views.
    @discardableResult
    func change(
        _ export: (OpaquePointer?, UnsafeMutablePointer<RmdDocumentLayoutChange>) -> RmdStatus
    ) -> Change {
        var change = RmdDocumentLayoutChange(anchor_shift: .nan, earlier_height: .nan)
        record { export($0, &change) }
        return Change(
            anchorShift: change.anchor_shift.isNaN ? nil : change.anchor_shift,
            earlierHeight: change.earlier_height.isNaN ? nil : change.earlier_height
        )
    }

    /// Calls an export that changes the document but nothing for the views.
    func record(_ export: (OpaquePointer?) -> RmdStatus) {
        guard !isBusy, !hasFailed else {
            return
        }
        updateVisibleArea()
        isBusy = true
        defer {
            isBusy = false
            callbacks.endCall()
        }
        note(export(layout))
        readState()
    }

    /// Records whether a call left the document without anything to show.
    @discardableResult
    private func note(_ status: RmdStatus) -> RmdStatus {
        hasFailed = hasFailed || status == RMD_PANIC || status == RMD_POISONED
        return status
    }

    private func readState() {
        var latest = RmdDocumentLayoutState()
        guard rmd_document_layout_state(layout, &latest) == RMD_OK else {
            hasFailed = true
            return
        }
        state = latest
        if !isAnchorStale {
            visibleArea.anchor = state.anchor
        }
    }

    /// Applies what changed in the parts of the document.
    ///
    /// - Parameters:
    ///   - change: The change.
    ///   - startsOver: Whether every part of the change is new, so that the document drops the
    ///     blocks that it has.
    ///   - isComplete: Whether the text after the change is final.
    /// - Returns: What the call changed for the views.
    func apply(
        _ change: DocumentContentChange,
        startsOver: Bool,
        isComplete: Bool
    ) -> Change {
        self.change {
            rmd_document_layout_apply($0, change.update.pointer, startsOver, isComplete, $1)
        }
    }

    /// Lays out the document again at a width and in a style.
    ///
    /// - Parameters:
    ///   - width: The width in points.
    ///   - style: The style, or `nil` to keep the latest one.
    ///   - kept: Which elements keep their earlier layout until the new one is there.
    /// - Returns: What the call changed for the views.
    func setWidth(
        _ width: CGFloat,
        style: CoreDocumentStyle? = nil,
        keeping kept: RmdKeptFragments
    ) -> Change {
        if let pointer = style?.makePointer() {
            _ = rmd_document_style_free(&self.style)
            self.style = pointer
        }
        return change {
            rmd_document_layout_set_width_and_style($0, width, self.style, kept, $1)
        }
    }

    /// Takes the next job.
    ///
    /// - Parameter isFirstScreen: Whether the job is the one for the first screen.
    /// - Returns: The job, or `nil` when there is none to run.
    func takeJob(isFirstScreen: Bool) -> CoreLayoutJob? {
        var job: OpaquePointer?
        record { rmd_document_layout_take_job($0, isFirstScreen, &job) }
        return job.map { CoreLayoutJob(taking: $0, generation: state.generation, of: callbacks) }
    }

    /// Puts the results of a job in place.
    func install(_ job: CoreLayoutJob) -> Change {
        change { layout, change in
            let status = rmd_document_layout_install(layout, job.pointer, change)
            job.isInstalled = status == RMD_OK
            return status
        }
    }

    /// Takes the events of the code blocks since the last call, from the first to the last.
    func takeEvents() -> [RmdCodeEvent] {
        var events: [RmdCodeEvent] = []
        var capacity = 16
        while state.has_events, !hasFailed {
            var count = 0
            events += [RmdCodeEvent](unsafeUninitializedCapacity: capacity) { buffer, taken in
                record { rmd_document_layout_take_events($0, buffer.baseAddress, capacity, &count) }
                taken = count
            }
            capacity *= 2
        }
        return events
    }

    /// Adds the blocks that show their latest text to a store for other documents.
    ///
    /// - Returns: The number of bytes that the blocks keep.
    func share(with recentLayouts: OpaquePointer?) -> Int {
        read(0) { rmd_document_layout_share_blocks($0, recentLayouts, $1) }
    }

    /// Hands what the document no longer shows to ``BackgroundRelease``.
    func releaseDroppedLayouts() {
        guard state.has_dropped else {
            return
        }
        var dropped: OpaquePointer?
        var byteCount = 0
        record { rmd_document_layout_take_dropped($0, &dropped, &byteCount) }
        if let dropped {
            BackgroundRelease.shared.release(dropped, byteCount: byteCount)
        }
    }

    /// The distance in points from the top of the document to the content that stays in place.
    var anchor: CGFloat {
        get { visibleArea.anchor }
        set {
            setVisibleArea { $0.anchor = newValue }
            isAnchorStale = true
        }
    }

    /// The height in points of the area that a view shows, from ``anchor`` down.
    var visibleHeight: CGFloat {
        get { visibleArea.height }
        set { setVisibleArea { $0.height = newValue } }
    }

    /// The heights that a view shows at the end of its scroll view, or `nil` when it then shows
    /// none of the document.
    var scrollEndArea: Range<CGFloat>? {
        get {
            let (start, end) = (visibleArea.scroll_end_start, visibleArea.scroll_end_end)
            return start <= end ? start..<end : nil
        }
        set {
            setVisibleArea { area in
                area.scroll_end_start = newValue.map { Double($0.lowerBound) } ?? 1
                area.scroll_end_end = newValue.map { Double($0.upperBound) } ?? 0
            }
        }
    }

    /// The first and the last fragment of the text that the reader selected, or `nil` without one.
    var selection: (first: LayoutFragmentID, last: LayoutFragmentID)? {
        get {
            visibleArea.has_selection
                ? (
                    LayoutFragmentID(visibleArea.first_selected),
                    LayoutFragmentID(visibleArea.last_selected)
                ) : nil
        }
        set {
            setVisibleArea { area in
                area.has_selection = newValue != nil
                area.first_selected = newValue.map { RmdFragmentId($0.first) } ?? RmdFragmentId()
                area.last_selected = newValue.map { RmdFragmentId($0.last) } ?? RmdFragmentId()
            }
        }
    }

    private func setVisibleArea(_ change: (inout RmdVisibleArea) -> Void) {
        change(&visibleArea)
        isVisibleAreaStale = true
    }

    /// Gives the core the latest visible area, unless it works on a call.
    private func updateVisibleArea() {
        if isVisibleAreaStale, !isBusy {
            isVisibleAreaStale = false
            isAnchorStale = false
            _ = rmd_document_layout_set_visible_area(layout, &visibleArea)
        }
    }

    /// Calls an export that reads the document.
    ///
    /// - Parameters:
    ///   - empty: The value to return if the core gives none.
    ///   - export: Calls the export with the document and the place for its value.
    /// - Returns: The value of the core, or `empty`.
    func read<Value>(
        _ empty: Value,
        _ export: (OpaquePointer?, UnsafeMutablePointer<Value>) -> RmdStatus
    ) -> Value {
        updateVisibleArea()
        defer { endRead() }
        var value = empty
        return note(export(layout, &value)) == RMD_OK ? value : empty
    }

    /// Returns what a call finds that takes the document beside other arguments.
    func withPointer<Result>(_ body: (OpaquePointer?) -> Result) -> Result {
        updateVisibleArea()
        return body(layout)
    }

    /// Calls an export that reads the document and can ask the app, such as for the size of an
    /// image.
    ///
    /// - Parameters:
    ///   - empty: The value to return if the core gives none.
    ///   - export: Calls the export with the document and the place for its value.
    /// - Returns: The value of the core, or `empty`.
    func ask<Value>(
        _ empty: Value,
        _ export: (OpaquePointer?, UnsafeMutablePointer<Value>) -> RmdStatus
    ) -> Value {
        guard !isBusy else {
            return empty
        }
        updateVisibleArea()
        isBusy = true
        defer {
            isBusy = false
            callbacks.endCall()
        }
        return read(empty, export)
    }

    /// Lets go of what a call that only reads made the core ask for, unless the call came from a
    /// callback of another one.
    private func endRead() {
        if !isBusy {
            callbacks.endCall()
        }
    }

    /// Calls an export that gives an array, and again if the first one was too short.
    ///
    /// - Parameter export: Calls the export with the document, the array with its capacity and the
    ///   place for the number of values.
    /// - Returns: The values, or none if the core fails.
    private func list<Value>(
        _ export: (OpaquePointer?, UnsafeMutablePointer<Value>?, Int, UnsafeMutablePointer<Int>)
            -> RmdStatus
    ) -> [Value] {
        defer { endRead() }
        var capacity = 16
        while true {
            var total = 0
            let values = [Value](unsafeUninitializedCapacity: capacity) { buffer, count in
                note(export(layout, buffer.baseAddress, capacity, &total))
                count = min(total, capacity)
            }
            guard total > capacity else {
                return values
            }
            capacity = total
        }
    }

    /// Returns the blocks that overlap some heights and up to a number of neighbors around them,
    /// from top to bottom.
    func blocks(in heights: ClosedRange<CGFloat>, neighbors: Int = 0) -> [RmdPlacedBlock] {
        list {
            rmd_document_layout_blocks(
                $0,
                heights.lowerBound,
                heights.upperBound,
                neighbors,
                $1,
                $2,
                $3
            )
        }
    }

    /// Returns every block from top to bottom.
    func allBlocks() -> [RmdPlacedBlock] {
        blocks(in: -.infinity ... .infinity)
    }

    /// Returns a block by its id, or `nil` when the document has none.
    func block(_ id: UInt64) -> RmdPlacedBlock? {
        let block = read(RmdPlacedBlock()) { rmd_document_layout_block($0, id, $1) }
        return block.version == 0 ? nil : block
    }

    /// Returns the block of a fragment, or `nil` when the document no longer has it.
    func block(of id: LayoutFragmentID) -> RmdPlacedBlock? {
        block(id.block).flatMap { $0.version == id.version ? $0 : nil }
    }

    /// Returns the last block, or `nil` for an empty document.
    var lastBlock: RmdPlacedBlock? {
        blocks(in: .infinity ... .infinity, neighbors: 1).last
    }

    /// Finds the fragments between two heights.
    ///
    /// - Parameters:
    ///   - heights: The heights in points from the top of the document.
    ///   - draws: Whether a fragment also counts by the ink that reaches past its box.
    /// - Returns: The fragments from top to bottom.
    func fragments(in heights: ClosedRange<CGFloat>, draws: Bool = false) -> [PlacedFragment] {
        let fragments = list {
            rmd_document_layout_fragments(
                $0,
                heights.lowerBound,
                heights.upperBound,
                draws,
                $1,
                $2,
                $3
            )
        }
        return fragments.compactMap(PlacedFragment.init)
    }

    /// Returns the fragments of a block from top to bottom.
    func fragments(ofBlock id: UInt64) -> [PlacedFragment] {
        list { rmd_document_layout_block_fragments($0, id, $1, $2, $3) }
            .compactMap(PlacedFragment.init)
    }

    /// Returns a fragment that an export finds.
    func fragment(
        _ export: (OpaquePointer?, UnsafeMutablePointer<RmdPlacedFragment>) -> RmdStatus
    ) -> PlacedFragment? {
        PlacedFragment(read(RmdPlacedFragment(), export))
    }

    /// Returns a fragment with the element that it shows.
    func laidOutElement(_ id: LayoutFragmentID) -> LaidOutElement? {
        read(RmdPlacedFragment()) { rmd_document_layout_fragment($0, RmdFragmentId(id), $1) }
            .object.map(LaidOutElement.at)
    }

    /// Returns the fragment that comes after another one, or the first one of the document.
    func fragment(after id: LayoutFragmentID?) -> PlacedFragment? {
        withPointer(to: id) { id in
            fragment { rmd_document_layout_fragment_below($0, id, $1) }
        }
    }

    /// Returns the fragment that comes before another one, or the last one of the document.
    func fragment(before id: LayoutFragmentID?) -> PlacedFragment? {
        withPointer(to: id) { id in
            fragment { rmd_document_layout_fragment_above($0, id, $1) }
        }
    }

    private func withPointer<Result>(
        to id: LayoutFragmentID?,
        _ body: (UnsafePointer<RmdFragmentId>?) -> Result
    ) -> Result {
        guard let id else {
            return body(nil)
        }
        return withUnsafePointer(to: RmdFragmentId(id)) { body($0) }
    }

    /// Returns an element of the latest text of a block, or `nil` when the block has none with the
    /// index.
    func element(_ index: Int, ofBlock id: UInt64) -> TextElement? {
        read(nil) { rmd_document_layout_element($0, id, index, $1) }
            .flatMap { try? TextElement(taking: $0) }
    }

    /// Returns the elements of the latest text of a block, which read the document for as long as
    /// it does not change, or `nil` if the core fails.
    func elements(of block: RmdPlacedBlock) -> TextElements? {
        TextElements(count: block.element_count) { self.element($0, ofBlock: block.id) }
    }

    /// Returns the code of a block with its lines joined by line feeds, or `nil` when the document
    /// has no code block with the id.
    func code(ofBlock id: UInt64) -> String? {
        guard block(id)?.recordKind == .code else {
            return nil
        }
        let code: [UInt16] = list { rmd_document_layout_code($0, id, $1, $2, $3) }
        return String(decoding: code, as: UTF16.self)
    }

    /// Returns where a block with a card, or with a view of the app, lies between the edges of the
    /// document, and the rules of the quotes around it.
    func cardPlace(ofBlock id: UInt64) -> (place: RmdCardPlace, quoteRules: [RmdQuoteRule]) {
        var place = RmdCardPlace()
        let rules = list {
            rmd_document_layout_card_place($0, id, &place, $1, $2, $3)
        }
        return (place, rules)
    }
}

extension RmdPlacedBlock {
    /// The style that places the block, which is that of its fragments.
    var coreStyle: CoreDocumentStyle? {
        style.map(CoreDocumentStyle.at)
    }

    /// The version of the block, which tells it apart from an earlier one with the same id.
    var blockVersion: DocumentLayout.BlockVersion {
        DocumentLayout.BlockVersion(id: id, version: version)
    }

    var recordKind: RecordKind? {
        kind == 0 ? nil : RecordKind(rawValue: kind)
    }

    /// Whether the block holds text that the parser did not read.
    var isPlainText: Bool { PartID.isPlainText(id) }

    /// Whether the block is only the markers of the list items that start with the card in the next
    /// block.
    var isMarker: Bool { content == RMD_PART_MARKER }

    /// The distance in points from the top of the document to the top of the block's padding.
    var paddedTop: CGFloat { top - top_padding }

    /// The distance in points from the top of the document to the end of the block's padding.
    ///
    /// The view of a renderer ends no higher than the markers beside it, so that the block below
    /// never overlaps them.
    var paddedBottom: CGFloat {
        let bottom = top + height + (height > 0 ? bottom_padding : 0)
        guard marker_height > 0, is_in_view || height > 0 else {
            return bottom
        }
        return max(bottom, top - (height > 0 ? top_padding : 0) + marker_height)
    }

    /// The height of the block with its padding.
    var paddedHeight: CGFloat { top_padding + height + bottom_padding }
}

extension PlacedFragment {
    /// Reads a fragment that the core placed, or returns `nil` when the core found none.
    init?(_ fragment: RmdPlacedFragment) {
        guard let object = fragment.object else {
            return nil
        }
        let element = LaidOutElement.at(object)
        self.init(
            serial: fragment.serial,
            id: LayoutFragmentID(fragment.id),
            layout: element.layout,
            lineRuns: element.lineRuns,
            top: fragment.top,
            headingLevel: fragment.heading_level == 0 ? nil : Int(fragment.heading_level),
            isMarker: fragment.is_marker,
            card: fragment.card == RMD_CARD_NONE ? nil : CardID(block: fragment.id.block)
        )
    }
}

extension LayoutFragmentID {
    init(_ id: RmdFragmentId) {
        self.init(block: id.block, version: id.version, index: id.element)
    }
}

extension RmdFragmentId {
    init(_ id: LayoutFragmentID) {
        self.init(block: id.block, version: id.version, element: id.index)
    }
}
