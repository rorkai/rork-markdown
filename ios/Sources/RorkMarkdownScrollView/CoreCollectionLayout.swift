import CRorkMarkdown
import UIKit

/// The items of a scroll view with their places, and the place of its reader.
///
/// The layout knows only the id and the size of an item and the space around it. Neighboring items
/// form a section, whose box can be narrower than the view. The reader's place is an item with a
/// distance in it, so items above can come, go and change their heights while the reader sees the same
/// text.
final class CoreCollectionLayout {
    /// What a call changed for the scroll view, which follows the content in the same frame.
    struct Change: Equatable {
        /// How far the offset has to move, so that the reader sees the same content.
        var offsetShift: CGFloat = 0

        /// The offset at the reader's place after the call.
        var offset: CGFloat = 0

        /// The height of the content, or `nil` if the call did not change it.
        var height: CGFloat?
    }

    /// Neighboring items in one box.
    struct Section: Equatable {
        var id: UInt64
        var margins = NSDirectionalEdgeInsets.zero

        /// The largest width of the box, or `nil` for all the width between the margins.
        var maximumWidth: CGFloat?
        var alignment = HorizontalAlignment.leading

        /// Whether the box is only as wide as its widest item.
        var hugsContent = false
        var items: [Item]
    }

    /// The side of the view where the box of a section lies.
    enum HorizontalAlignment {
        case leading, center, trailing
    }

    /// An item, by what the layout needs to know of it.
    struct Item: Equatable {
        var id: UInt64
        var margins = NSDirectionalEdgeInsets.zero
        var estimatedHeight: CGFloat
    }

    /// A new size of an item.
    struct Size {
        var height: CGFloat

        /// From where to where the content reaches in its width, or `nil` if it takes all of it.
        var extent: ClosedRange<CGFloat>?
        var change: ContentChange

        /// Whether the height can still change without new content.
        var isEstimated = false
    }

    /// The part of the scroll view that shows the content.
    struct Viewport: Equatable {
        var width: CGFloat = 0
        var height: CGFloat = 0
        var topInset: CGFloat = 0
        var bottomInset: CGFloat = 0
        var isRightToLeft = false
    }

    /// Where the content lies in the view at one moment, as distances from the top edge of the view.
    struct PlaceInView {
        var contentTop: CGFloat
        var contentEnd: CGFloat

        /// The text at the reader's place with the id of the item that holds it or lies below it, or
        /// `nil` without items.
        var text: (item: UInt64, top: CGFloat)?

        /// Whether all of the content fits between the insets.
        var showsAll: Bool
    }

    /// Where an item lies in the content.
    struct Place: Equatable {
        var id: UInt64
        var index: Int

        /// The id of the section that holds the item.
        var section: UInt64

        /// The frame in the box of the section, without the margins of the item.
        var frame: CGRect

        /// How far the item shows from its place while it moves there.
        var translation: CGVector

        /// How opaque the item is, which is less than 1 while all of its section comes or goes.
        var opacity: CGFloat

        /// Where the content shows, at the width that it is laid out at, which a box as wide as its
        /// widest item can be too narrow for.
        var contentFrame: CGRect

        /// The height from the top that shows, which is less than all of it while the item opens, closes
        /// or gets higher, and more while it gets lower.
        var shownHeight: CGFloat

        /// The frame where the item shows now, also with the part of it that is cut off.
        var currentFrame: CGRect {
            frame.offsetBy(dx: translation.dx, dy: translation.dy)
        }

        /// Where the part of the item that shows lies now.
        var shownFrame: CGRect {
            var frame = currentFrame
            frame.size.height = shownHeight
            return frame
        }

        /// Whether the height is an estimate, as before the item gets its first size.
        var isEstimated: Bool
    }

    /// Where the box of a section shows in the content, which is on the way to its place while it
    /// moves.
    struct SectionPlace: Equatable {
        var id: UInt64
        var frame: CGRect

        /// How opaque the box is, which is less than 1 while all of the section comes or goes.
        var opacity: CGFloat
    }

    /// What the content of an item did when its height changed.
    enum ContentChange {
        /// The content at the reader's place moved down in the item by this distance.
        case moved(CGFloat)

        /// Nothing tells where the content went, so the same part of the height stays above the
        /// reader's place. A box that hugs its content keeps no earlier width.
        case scaled
    }

    private(set) var layout: OpaquePointer?

    /// Creates a layout without items, whose reader starts at the top of the first ones.
    init() {
        _ = rmd_collection_layout_create(&layout)
    }

    deinit {
        _ = rmd_collection_layout_free(&layout)
    }

    /// The offset of the scroll view at the reader's place.
    var offset: CGFloat {
        var offset = 0.0
        _ = rmd_collection_layout_offset(layout, &offset)
        return offset
    }

    /// Where the content and the reader's place lie in the view now.
    var placeInView: PlaceInView {
        var place = RmdPlaceInView()
        _ = rmd_collection_layout_place_in_view(layout, &place)
        return PlaceInView(
            contentTop: place.content_top,
            contentEnd: place.content_end,
            text: place.has_text ? (item: place.item, top: CGFloat(place.text)) : nil,
            showsAll: place.shows_all
        )
    }

    /// Returns how far down in the view the reader sees the content move since an earlier moment.
    ///
    /// The distance means nothing if the reader or the app scrolled in between.
    ///
    /// - Parameters:
    ///   - earlier: The place at the earlier moment.
    ///   - movesWithEnd: Whether the reader follows the end, so that the text moves with it.
    /// - Returns: The distance in points.
    func distanceMoved(since earlier: PlaceInView, withEnd movesWithEnd: Bool) -> CGFloat {
        let earlier = RmdPlaceInView(
            content_top: earlier.contentTop,
            content_end: earlier.contentEnd,
            text: Double(earlier.text?.top ?? 0),
            item: earlier.text?.item ?? 0,
            has_text: earlier.text != nil,
            shows_all: earlier.showsAll
        )
        var distance = 0.0
        _ = rmd_collection_layout_distance_moved_since(layout, earlier, movesWithEnd, &distance)
        return distance
    }

    /// Returns how far the end of the content is below what the view shows at an offset.
    func distanceToEnd(from offset: CGFloat) -> CoreEndFollower.Distance {
        var end = RmdEndDistance()
        _ = rmd_collection_layout_distance_to_end(layout, offset, &end)
        return .init(
            height: end.height,
            reachableHeight: end.reachable_height,
            isExact: end.is_exact
        )
    }

    /// Takes the sections with their items in their order.
    ///
    /// Items that the layout had before keep their sizes.
    ///
    /// - Parameters:
    ///   - sections: The sections with their items.
    ///   - anchor: The id of the item that stays where the reader sees it, or `nil` for the text at the
    ///     reader's place.
    ///   - followsEnd: Whether the reader stays at the end if that text moves to another place.
    ///   - isAnimated: Whether items open, close and move to their new places over some frames.
    /// - Returns: What changed for the scroll view.
    func setSections(
        _ sections: [Section],
        anchor: UInt64? = nil,
        followsEnd: Bool = false,
        isAnimated: Bool = false
    ) -> Change {
        let items = sections.flatMap(\.items).map {
            RmdItem(
                id: $0.id,
                margins: RmdMargins($0.margins),
                estimated_height: $0.estimatedHeight
            )
        }
        let sections = sections.map { section in
            let alignment =
                switch section.alignment {
                case .leading: RMD_HORIZONTAL_ALIGNMENT_LEADING
                case .center: RMD_HORIZONTAL_ALIGNMENT_CENTER
                case .trailing: RMD_HORIZONTAL_ALIGNMENT_TRAILING
                }
            return RmdSection(
                id: section.id,
                margins: RmdMargins(section.margins),
                maximum_width: section.maximumWidth ?? .infinity,
                item_count: section.items.count,
                alignment: RmdHorizontalAlignment(alignment),
                hugs_content: section.hugsContent
            )
        }
        let update = RmdCollectionUpdate(
            anchor: anchor,
            followsEnd: followsEnd,
            isAnimated: isAnimated
        )
        return change {
            rmd_collection_layout_set_sections(
                layout,
                sections,
                sections.count,
                items,
                items.count,
                update,
                &$0
            )
        }
    }

    /// Whether an item opens, closes, moves or changes its height.
    var isAnimating: Bool {
        var isAnimating = false
        _ = rmd_collection_layout_is_animating(layout, &isAnimating)
        return isAnimating
    }

    /// Moves on the items that open, close, move or change their heights by the time since the last
    /// frame.
    func advanceAnimation(by seconds: CFTimeInterval) -> Change {
        change { rmd_collection_layout_advance_animation(layout, seconds, &$0) }
    }

    /// The ids of the items that closed in the latest step.
    var closedItems: [UInt64] {
        all { rmd_collection_layout_closed_items(layout, $0, $1, &$2) }
    }

    /// Gives items other sizes.
    ///
    /// - Parameters:
    ///   - sizes: The sizes with the ids of their items.
    ///   - anchor: The id of the item that stays where the reader sees it, unless the one of an earlier
    ///     change still does.
    ///   - isAnimated: Whether the items below move to their new places over some frames.
    /// - Returns: What that changed.
    func setSizes(
        _ sizes: [(id: UInt64, size: Size)],
        anchor: UInt64? = nil,
        isAnimated: Bool = false
    ) -> Change {
        let sizes = sizes.map { id, size in
            var item = RmdItemSize()
            item.id = id
            item.height = size.height
            switch size.change {
            case .moved(let distance): item.content_shift = distance
            case .scaled: item.is_scaled = true
            }
            item.is_estimated = size.isEstimated
            if let extent = size.extent {
                item.extent_left = extent.lowerBound
                item.extent_right = extent.upperBound
            } else {
                item.fills_width = true
            }
            return item
        }
        let update = RmdCollectionUpdate(anchor: anchor, isAnimated: isAnimated)
        return change { rmd_collection_layout_set_sizes(layout, sizes, sizes.count, update, &$0) }
    }

    /// Takes the size of the scroll view and the parts of it that bars or the keyboard cover.
    func setViewport(_ viewport: Viewport) -> Change {
        let viewport = RmdViewport(
            width: viewport.width,
            height: viewport.height,
            top_inset: viewport.topInset,
            bottom_inset: viewport.bottomInset,
            is_right_to_left: viewport.isRightToLeft
        )
        return change { rmd_collection_layout_set_viewport(layout, viewport, &$0) }
    }

    /// Takes the offset after a scroll by the reader or the app, which chooses another place.
    func scroll(to offset: CGFloat) {
        _ = rmd_collection_layout_scroll(layout, offset)
    }

    /// Returns the offset that shows an item, as far as the ends of the content allow it, or `nil` if
    /// the layout does not have the item.
    ///
    /// - Parameters:
    ///   - id: The id of the item.
    ///   - position: Where the item goes in the part of the view that no bar covers. Without one of
    ///     the vertical positions, it goes the shortest way until all of it shows.
    /// - Returns: The offset, which can lie between two pixels.
    func offset(
        ofItem id: UInt64,
        at position: UICollectionView.ScrollPosition
    ) -> CGFloat? {
        func offset(at position: Int32) -> CGFloat? {
            var offset = 0.0
            var hasItem = false
            _ = rmd_collection_layout_offset_of_item(
                layout,
                id,
                RmdScrollPosition(position),
                &offset,
                &hasItem
            )
            return hasItem ? offset : nil
        }
        if position.contains(.top) {
            return offset(at: RMD_SCROLL_POSITION_TOP)
        }
        if position.contains(.centeredVertically) {
            return offset(at: RMD_SCROLL_POSITION_CENTER)
        }
        guard let bottom = offset(at: RMD_SCROLL_POSITION_BOTTOM) else {
            return nil
        }
        guard !position.contains(.bottom), let top = offset(at: RMD_SCROLL_POSITION_TOP) else {
            return bottom
        }
        return min(max(self.offset, min(top, bottom)), max(top, bottom))
    }

    /// Returns where an item lies, or `nil` if the layout does not have it.
    func place(of id: UInt64) -> Place? {
        var place = RmdItemPlace()
        var hasItem = false
        _ = rmd_collection_layout_place(layout, id, &place, &hasItem)
        return hasItem ? Place(place) : nil
    }

    /// Records whether an item waits for a layout, which a new item does.
    func setNeedsLayout(_ needsLayout: Bool, of id: UInt64) {
        _ = rmd_collection_layout_set_needs_layout(layout, id, needsLayout)
    }

    /// Returns the item to lay out next, or `nil` if none within a distance of the visible heights
    /// waits for a layout.
    func nextItem(within reach: CGFloat) -> Place? {
        var place = RmdItemPlace()
        var hasItem = false
        _ = rmd_collection_layout_next_item(layout, reach, &place, &hasItem)
        return hasItem ? Place(place) : nil
    }

    /// Returns the items that have a layout and lie farther than a distance from the visible heights.
    func farItems(beyond reach: CGFloat) -> [Place] {
        all { rmd_collection_layout_far_items(layout, reach, $0, $1, &$2) }.map(Place.init)
    }

    /// Returns the items that lie or show in some heights of the content, in the order of their places.
    func items(in heights: Range<CGFloat>) -> [Place] {
        let (start, end) = (heights.lowerBound, heights.upperBound)
        return all { rmd_collection_layout_items_in(layout, start, end, $0, $1, &$2) }
            .map(Place.init)
    }

    /// Returns the sections whose boxes lie or show in some heights of the content, in the order of
    /// their places.
    func sections(in heights: Range<CGFloat>) -> [SectionPlace] {
        let (start, end) = (heights.lowerBound, heights.upperBound)
        return all { rmd_collection_layout_sections_in(layout, start, end, $0, $1, &$2) }
            .map(SectionPlace.init)
    }

    /// Returns what an export writes to an array, which gets a larger one if it has more.
    func all<Element>(
        _ export: (UnsafeMutablePointer<Element>?, Int, inout Int) -> RmdStatus
    ) -> [Element] {
        var capacity = 16
        while true {
            var count = 0
            let elements = [Element](unsafeUninitializedCapacity: capacity) { buffer, taken in
                _ = export(buffer.baseAddress, capacity, &count)
                taken = min(count, capacity)
            }
            guard count > capacity else {
                return elements
            }
            capacity = count
        }
    }

    private func change(
        _ export: (inout RmdCollectionLayoutChange) -> RmdStatus
    ) -> Change {
        var change = RmdCollectionLayoutChange()
        guard export(&change) == RMD_OK else {
            return Change()
        }
        return Change(
            offsetShift: change.offset_shift,
            offset: change.offset,
            height: change.changes_height ? change.height : nil
        )
    }
}

extension RmdCollectionUpdate {
    fileprivate init(anchor: UInt64?, followsEnd: Bool = false, isAnimated: Bool) {
        self.init(
            anchor: anchor ?? 0,
            has_anchor: anchor != nil,
            follows_end: followsEnd,
            is_animated: isAnimated
        )
    }
}

extension RmdMargins {
    fileprivate init(_ margins: NSDirectionalEdgeInsets) {
        self.init(
            top: margins.top,
            leading: margins.leading,
            bottom: margins.bottom,
            trailing: margins.trailing
        )
    }
}

extension CoreCollectionLayout.Place {
    fileprivate init(_ place: RmdItemPlace) {
        self.init(
            id: place.id,
            index: place.index,
            section: place.section_id,
            frame: CGRect(x: place.left, y: place.top, width: place.width, height: place.height),
            translation: CGVector(dx: place.translation_x, dy: place.translation_y),
            opacity: place.opacity,
            contentFrame: CGRect(
                x: place.content_left + place.translation_x,
                y: place.top + place.translation_y,
                width: place.content_width,
                height: place.height
            ),
            shownHeight: place.shown_height,
            isEstimated: place.is_estimated
        )
    }
}

extension CoreCollectionLayout.SectionPlace {
    fileprivate init(_ place: RmdSectionPlace) {
        self.init(
            id: place.id,
            frame: CGRect(x: place.left, y: place.top, width: place.width, height: place.height),
            opacity: place.opacity
        )
    }
}
