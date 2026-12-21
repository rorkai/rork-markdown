package import UIKit

/// A layer that shows a code card's code while the card scrolls sideways.
///
/// Strips draw a card's code at one offset of its scroll view. While the reader scrolls the code
/// sideways, the card shows this layer above the strips, and the strips draw the card without its
/// code, so nothing draws again at each offset. The layer shows an image of the code that reaches
/// ``lead`` past each side of the part of the card that the reader sees and ``verticalLead``
/// above and below it, and it moves the image with the code in the same transaction as the
/// scroll view. The image reaches the lead past an end of the code too, so that it still covers
/// the card when the reader pulls the code past that end and the scroll view bounces it back.
/// When the reader's view of the code comes within half the lead and the last step of the scroll
/// of the image's side, the strip renderer draws the next image, which reaches one and a half
/// leads past the side that the code scrolls toward and half a lead past the other. The layer
/// draws its images into two surfaces, which it reuses while it lasts.
///
/// The layer shows its image only where the card's content is whole and its border covers
/// nothing, through the ``CodeCardMask/Channel/inside`` channel of the card's mask, which it
/// stretches over the card with `contentsCenter`. The strips beneath draw the other pixels, at the
/// corners and under the border, as they do at rest. The image of a card whose background is
/// opaque holds the background, so it draws the same pixels as a strip at the same offset. The
/// image of any other card holds only the code.
@MainActor
package final class CodeTextLayer: CALayer {
    /// How far an image reaches past each side of the part of the card that the reader sees, in
    /// points.
    package static var lead: CGFloat = 128

    /// How far an image reaches above and below the part of the card that the reader sees, in
    /// points.
    static let verticalLead: CGFloat = 64

    /// What an image shows, in the code's coordinates across and the card's down.
    ///
    /// An image of an area therefore stays correct while the card moves with its code, as when a
    /// block above it grows.
    struct Area: Equatable {
        /// The code's columns, in points from the left edge of the code and its padding, reaching
        /// at most ``CodeTextLayer/lead`` past either end of the code.
        var columns: Range<CGFloat>

        /// The card's rows, in points from its top, on whole pixels.
        var rows: Range<CGFloat>
    }

    /// A unit of the code that an image draws.
    struct DrawnUnit: Equatable {
        /// The unit's serial, which changes whenever its text does.
        var serial: UInt64

        /// The distance from the card's top to the unit's top, on whole pixels.
        var top: CGFloat
    }

    /// Where a card and its code lie, as the surface sees them in a layout pass.
    struct Placement: Sendable {
        /// The card's frame in the surface, on whole pixels.
        var cardFrame: CGRect

        /// The rows of the card that the code draws in, below the row with its language, on
        /// whole pixels.
        var codeRows: Range<CGFloat>

        /// The width of the code and its padding, at least the card's width, in points.
        var contentWidth: CGFloat

        /// The rows of ``codeRows`` that the reader sees.
        var visibleRows: Range<CGFloat>

        /// The number of pixels in a point.
        var scale: CGFloat

        /// The coverage of the card's background, content and border.
        var mask: CodeCardMask

        /// Whether the card's background is opaque, so that an image holds it.
        var isOpaque: Bool
    }

    /// The offset of the code at which strips draw it.
    ///
    /// It is the offset where the scroll started until the scroll ends, and the offset where it
    /// ended from then on.
    package internal(set) var restingOffset: CGFloat

    /// Whether the scroll ended, so that the surface removes the layer once its strips draw the
    /// code at ``restingOffset``.
    ///
    /// An ending layer draws no new image. A layer whose scroll goes on again starts over as for
    /// ``hasScrolled``.
    package internal(set) var isEnding = false {
        didSet {
            if oldValue, !isEnding {
                hasScrolled = false
            }
        }
    }

    /// Whether the strip renderer failed to draw an image, so that the layer ends and shows its
    /// last image until the surface draws the code without it.
    package private(set) var hasFailed = false

    /// Whether the code moved away from ``restingOffset`` since the layer's scroll began.
    ///
    /// A touch alone makes the layer draw its first image, so that a drag that follows finds it
    /// ready, while the strips keep the code until the code moves.
    package private(set) var hasScrolled = false

    /// The traits whose colors the layer's images resolve.
    let traits: UITraitCollection

    /// Whether the layer has an image to show.
    package var isReady: Bool {
        shown != nil
    }

    /// Whether the layer shows the code across all of the part of the card that the reader sees.
    package var isCovering: Bool {
        shown.map { covers($0.area) } ?? false
    }

    /// The offset of the code at which the layer shows its image, or `nil` before the first
    /// image is ready.
    package var shownOffset: CGFloat? {
        shown.map { $0.area.columns.lowerBound - imageLayer.frame.minX }
    }

    /// The shown image's surface and its frame in the card's coordinates, or `nil` before the
    /// first image is ready.
    package var image: (surface: IOSurface, frame: CGRect)? {
        guard let shown else {
            return nil
        }
        return (shown.target.surface, imageLayer.frame)
    }

    /// The number of surfaces that the layer created for its images.
    package private(set) var surfaceCount = 0

    /// The number of images that the layer showed.
    package private(set) var imageCount = 0

    /// Called when the first image is ready to show.
    var onReady: (() -> Void)?

    /// Called when the strip renderer fails to draw an image.
    var onFailure: (() -> Void)?

    /// Runs work at the start of the next frame.
    var nextFrame: ReplyLayout.FrameScheduler = { NextFrame.main.schedule($0) }

    /// Returns what an image of an area draws, or `nil` if the card no longer exists.
    var content: ((Area) -> StripContent?)?

    /// Returns the units of the code that draw in some rows of the card.
    var units: ((Range<CGFloat>) -> [DrawnUnit])?

    /// The offset of the code that the reader sees.
    private(set) var offset: CGFloat

    private var placement: Placement
    private var direction: CGFloat = 0
    private var step: CGFloat = 0
    private var isRetryScheduled = false
    private var rejected: (area: Area, units: [DrawnUnit])?
    private var imageHeight: CGFloat
    private let imageLayer = CALayer()
    private let maskLayer = CALayer()
    private var shownMask: CodeCardMask.Key?
    private var targets: [RenderTarget] = []
    private var shown: (area: Area, units: [DrawnUnit], target: RenderTarget)?
    private var renderingArea: Area?

    /// Creates a hidden layer that draws its first image of the code at an offset.
    ///
    /// - Parameters:
    ///   - placement: Where the card and its code lie.
    ///   - offset: The offset of the code that the reader sees, where strips draw it.
    ///   - traits: The traits whose colors the layer's images resolve.
    init(placement: Placement, offset: CGFloat, traits: UITraitCollection) {
        self.placement = placement
        self.offset = offset
        self.traits = traits
        restingOffset = offset
        imageHeight = 0
        super.init()
        let none: [String: any CAAction] = [
            "bounds": NSNull(), "position": NSNull(), "contents": NSNull(), "hidden": NSNull(),
            "contentsCenter": NSNull(), "contentsScale": NSNull(),
        ]
        actions = none
        imageLayer.actions = none
        maskLayer.actions = none
        maskLayer.magnificationFilter = .nearest
        maskLayer.minificationFilter = .nearest
        isHidden = true
        mask = maskLayer
        addSublayer(imageLayer)
        place(placement)
    }

    override init(layer: Any) {
        placement = Self.emptyPlacement
        offset = 0
        restingOffset = 0
        imageHeight = 0
        traits = UITraitCollection()
        super.init(layer: layer)
    }

    required init?(coder: NSCoder) {
        nil
    }

    private nonisolated static let emptyPlacement = Placement(
        cardFrame: .zero,
        codeRows: 0..<0,
        contentWidth: 0,
        visibleRows: 0..<0,
        scale: 1,
        mask: CodeCardMask.empty,
        isOpaque: true
    )

    /// Takes where the card and its code lie now, and draws the next image if the reader's view
    /// of the code nears the side of the image or the code changed.
    ///
    /// - Parameter placement: Where the card and its code lie.
    func update(_ placement: Placement) {
        place(placement)
        drawIfNeeded()
    }

    /// Moves the image with the code to an offset, and draws the next image if the reader's view
    /// of the code nears its side.
    ///
    /// - Parameter offset: The offset of the code that the reader sees.
    func move(to offset: CGFloat) {
        if offset != self.offset {
            direction = offset > self.offset ? 1 : -1
        }
        step = abs(offset - self.offset)
        self.offset = offset
        if !isEnding, offset != restingOffset {
            hasScrolled = true
        }
        placeImage()
        drawIfNeeded()
    }

    /// Returns whether the strip renderer can draw the images of a card, whose sides must fit
    /// ``StripRenderer/maximumPixelWidth``.
    ///
    /// - Parameter placement: Where the card and its code lie.
    /// - Returns: `true` if an image that reaches the lead past the part of the card that the
    ///   reader sees fits a texture.
    static func draws(_ placement: Placement) -> Bool {
        let scale = placement.scale
        let height = pixelAligned(neededHeight(of: placement), scale: scale, rule: .up)
        return CGFloat(bandPixels(of: placement)) <= StripRenderer.maximumPixelWidth
            && (height * scale).rounded(.up) <= StripRenderer.maximumPixelWidth
    }

    /// Returns the width of an image in pixels, which is the card's and the lead past each side.
    private static func bandPixels(of placement: Placement) -> Int {
        let scale = placement.scale
        return Int((placement.cardFrame.width * scale).rounded()) + 2 * leadPixels(scale: scale)
    }

    private static func leadPixels(scale: CGFloat) -> Int {
        Int((lead * scale).rounded(.up))
    }

    private static func neededHeight(of placement: Placement) -> CGFloat {
        let visible = placement.visibleRows.upperBound - placement.visibleRows.lowerBound
        let codeHeight = placement.codeRows.upperBound - placement.codeRows.lowerBound
        return min(codeHeight, visible + 2 * verticalLead)
    }

    private func place(_ placement: Placement) {
        self.placement = placement
        let size = placement.cardFrame.size
        if bounds.size != size {
            frame = CGRect(origin: .zero, size: size)
            maskLayer.frame = bounds
        }
        let codeHeight = placement.codeRows.upperBound - placement.codeRows.lowerBound
        let height = Self.neededHeight(of: placement)
        if height > imageHeight || imageHeight > codeHeight {
            imageHeight = Self.pixelAligned(height, scale: placement.scale, rule: .up)
        }
        let mask = placement.mask
        if shownMask != mask.key {
            shownMask = mask.key
            maskLayer.contents = mask.insideImage
            maskLayer.contentsScale = placement.scale
            let width = CGFloat(mask.key.pixelWidth)
            let height = CGFloat(mask.key.pixelHeight)
            maskLayer.contentsCenter = CGRect(
                x: (width / 2).rounded(.down) / width,
                y: (height / 2).rounded(.down) / height,
                width: 1 / width,
                height: 1 / height
            )
        }
        placeImage()
    }

    private func covers(_ area: Area) -> Bool {
        let pixels = { (value: CGFloat) in Int((value * self.placement.scale).rounded()) }
        let width = placement.cardFrame.width
        let full = max(placement.contentWidth, width)
        let low = min(max(0, offset), full)
        let high = max(low, min(offset + width, full))
        let rows = placement.visibleRows
        return pixels(area.columns.lowerBound) <= pixels(low)
            && pixels(high) <= pixels(area.columns.upperBound)
            && pixels(area.rows.lowerBound) <= pixels(rows.lowerBound)
            && pixels(rows.upperBound) <= pixels(area.rows.upperBound)
    }

    private func placeImage() {
        guard let shown else {
            return
        }
        imageLayer.frame = CGRect(
            x: shown.area.columns.lowerBound - offset,
            y: shown.area.rows.lowerBound,
            width: shown.area.columns.upperBound - shown.area.columns.lowerBound,
            height: shown.area.rows.upperBound - shown.area.rows.lowerBound
        )
    }

    /// Returns the area that the next image shows, which is the shown one while the reader's view
    /// of the code stays more than half the lead and the last step of the scroll from its sides.
    private func wantedArea() -> Area? {
        let scale = placement.scale
        let pixels = { (value: CGFloat) in Int((value * scale).rounded()) }
        let width = pixels(placement.cardFrame.width)
        let full = max(Int((placement.contentWidth * scale).rounded(.up)), width)
        let lead = Self.leadPixels(scale: scale)
        let bandWidth = Self.bandPixels(of: placement)
        let base = renderingArea ?? shown?.area
        let view = offset * scale
        let margin = (Self.lead / 2 + step) * scale
        var columns = base.map { pixels($0.columns.lowerBound)..<pixels($0.columns.upperBound) }
        if let current = columns {
            let isNearLeft =
                current.lowerBound > -lead && view - margin < CGFloat(current.lowerBound)
            let isNearRight =
                current.upperBound < full + lead
                && view + CGFloat(width) + margin > CGFloat(current.upperBound)
            if isNearLeft || isNearRight || current.count != bandWidth {
                columns = nil
            }
        }
        if columns == nil {
            let behind = direction == 0 ? Self.lead : Self.lead / 2
            let ahead = direction == 0 ? Self.lead : Self.lead * 1.5
            let start = direction >= 0 ? offset - behind : offset - ahead
            let low = min(max(-lead, Int((start * scale).rounded(.down))), full + lead - bandWidth)
            columns = low..<low + bandWidth
        }
        let code = placement.codeRows
        let visible = placement.visibleRows
        guard let columns, imageHeight > 0, visible.lowerBound < visible.upperBound else {
            return nil
        }
        let codeTop = pixels(code.lowerBound)
        let codeBottom = pixels(code.upperBound)
        let visibleTop = pixels(visible.lowerBound)
        let visibleBottom = pixels(visible.upperBound)
        let height = pixels(imageHeight)
        var rows = base.map { pixels($0.rows.lowerBound)..<pixels($0.rows.upperBound) }
        if let current = rows {
            let reach = pixels(Self.verticalLead / 2)
            let isNearTop = current.lowerBound > codeTop && visibleTop - reach < current.lowerBound
            let isNearBottom =
                current.upperBound < codeBottom && visibleBottom + reach > current.upperBound
            if isNearTop || isNearBottom || current.count != height {
                rows = nil
            }
        }
        if rows == nil {
            let extra = height - (visibleBottom - visibleTop)
            let top = max(codeTop, min(visibleTop - extra / 2, codeBottom - height))
            rows = top..<top + height
        }
        return rows.map {
            Area(
                columns: CGFloat(columns.lowerBound) / scale..<CGFloat(columns.upperBound) / scale,
                rows: CGFloat($0.lowerBound) / scale..<CGFloat($0.upperBound) / scale
            )
        }
    }

    private func drawIfNeeded() {
        guard !isEnding, renderingArea == nil, let area = wantedArea() else {
            return
        }
        let units = self.units?(area.rows) ?? []
        if let shown, shown.area == area, shown.units == units {
            return
        }
        if let rejected, rejected.area == area, rejected.units == units, let shown,
            covers(shown.area), !covers(area)
        {
            return
        }
        let free = targets.first { $0 !== shown?.target && !$0.isInUse }
        guard free != nil || targets.count < 2 else {
            drawWhenSurfaceFrees()
            return
        }
        guard let content = content?(area) else {
            return
        }
        renderingArea = area
        let isDrawing = StripCache.shared.renderImage(content, reusing: free) { [weak self] in
            self?.didDraw($0, area: area, units: units)
        }
        if !isDrawing {
            renderingArea = nil
        }
    }

    /// Draws the next image in the next frame, because Core Animation holds the surface that it
    /// would reuse and tells no one when it lets go.
    private func drawWhenSurfaceFrees() {
        guard !isRetryScheduled else {
            return
        }
        isRetryScheduled = true
        nextFrame { [weak self] in
            self?.isRetryScheduled = false
            self?.drawIfNeeded()
        }
    }

    private func didDraw(
        _ result: (target: RenderTarget, image: StripImage)?,
        area: Area,
        units: [DrawnUnit]
    ) {
        renderingArea = nil
        guard superlayer != nil else {
            return
        }
        guard let result else {
            hasFailed = true
            isEnding = true
            onFailure?()
            return
        }
        if !targets.contains(where: { $0 === result.target }) {
            targets.removeAll { $0 !== shown?.target }
            targets.append(result.target)
            surfaceCount += 1
        }
        if let shown, covers(shown.area), !covers(area) {
            rejected = (area, units)
            drawIfNeeded()
            return
        }
        rejected = nil
        let wasReady = isReady
        imageLayer.contents = result.image.surface
        imageLayer.contentsScale = placement.scale
        shown = (area, units, result.target)
        imageCount += 1
        placeImage()
        if !wasReady {
            onReady?()
        }
        drawIfNeeded()
    }

    private static func pixelAligned(
        _ value: CGFloat,
        scale: CGFloat,
        rule: FloatingPointRoundingRule
    ) -> CGFloat {
        (value * scale).rounded(rule) / scale
    }
}
