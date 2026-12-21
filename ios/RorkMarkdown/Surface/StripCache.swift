import IOSurface
package import UIKit

/// Names a strip of a reply in the geometry and appearance of one view.
package struct StripKey: Hashable, Sendable {
    /// The reply's identity, which ``StripCache`` checks against the reply it keeps.
    package var reply: ObjectIdentifier

    /// The reply's ``ReplyLayout/resets`` when the view drew it.
    ///
    /// A reset gives the reply different text under the same identity, so its strips never match
    /// those drawn before it.
    package var resets: UInt64

    /// The view's width in points.
    package var width: CGFloat

    /// The number of pixels in a point.
    package var scale: CGFloat

    /// The user interface style that resolves dynamic colors.
    package var style: UIUserInterfaceStyle

    /// The contrast that resolves dynamic colors.
    package var contrast: UIAccessibilityContrast

    /// The user interface level that resolves dynamic colors.
    package var level: UIUserInterfaceLevel

    /// The display gamut that resolves dynamic colors.
    package var gamut: UIDisplayGamut

    /// The horizontal size class that resolves dynamic colors.
    package var horizontalSizeClass: UIUserInterfaceSizeClass

    /// The vertical size class that resolves dynamic colors.
    package var verticalSizeClass: UIUserInterfaceSizeClass

    /// The user interface idiom that resolves dynamic colors.
    package var idiom: UIUserInterfaceIdiom

    /// The strip's index from ``ReplyLayout/stripOrigin``, which is negative for a strip above
    /// it.
    package var index: Int

    /// Names a strip.
    ///
    /// - Parameters:
    ///   - reply: The reply's identity.
    ///   - resets: The reply's ``ReplyLayout/resets`` when the view drew it.
    ///   - width: The view's width in points.
    ///   - scale: The number of pixels in a point.
    ///   - style: The user interface style that resolves dynamic colors.
    ///   - contrast: The contrast that resolves dynamic colors.
    ///   - level: The user interface level that resolves dynamic colors.
    ///   - gamut: The display gamut that resolves dynamic colors.
    ///   - horizontalSizeClass: The horizontal size class that resolves dynamic colors.
    ///   - verticalSizeClass: The vertical size class that resolves dynamic colors.
    ///   - idiom: The user interface idiom that resolves dynamic colors.
    ///   - index: The strip's index from the top of the reply.
    package init(
        reply: ObjectIdentifier,
        resets: UInt64 = 0,
        width: CGFloat,
        scale: CGFloat,
        style: UIUserInterfaceStyle,
        contrast: UIAccessibilityContrast,
        level: UIUserInterfaceLevel,
        gamut: UIDisplayGamut = .unspecified,
        horizontalSizeClass: UIUserInterfaceSizeClass = .unspecified,
        verticalSizeClass: UIUserInterfaceSizeClass = .unspecified,
        idiom: UIUserInterfaceIdiom = .unspecified,
        index: Int
    ) {
        self.reply = reply
        self.resets = resets
        self.width = width
        self.scale = scale
        self.style = style
        self.contrast = contrast
        self.level = level
        self.gamut = gamut
        self.horizontalSizeClass = horizontalSizeClass
        self.verticalSizeClass = verticalSizeClass
        self.idiom = idiom
        self.index = index
    }
}

/// The units that a strip draws and its height, which change whenever its pixels do.
package struct StripSignature: Hashable, Sendable {
    /// Each unit that the strip draws, from the top.
    package var units: [StripUnit]

    /// The strip's height in points.
    package var height: CGFloat

    /// Each card of a code block that the strip draws over its units, from the top.
    package var cards: [StripCard]

    /// Describes what a strip draws.
    ///
    /// - Parameters:
    ///   - units: Each unit that the strip draws, from the top.
    ///   - height: The strip's height in points.
    ///   - cards: Each card of a code block that the strip draws over its units, from the top.
    package init(units: [StripUnit], height: CGFloat, cards: [StripCard] = []) {
        self.units = units
        self.height = height
        self.cards = cards
    }

    /// Returns whether the signature draws what another one draws, apart from the offsets at
    /// which some cards draw their code and whether they leave it out.
    ///
    /// A card's code counts as the same when either signature leaves it out, or when both draw
    /// the same units of it.
    ///
    /// - Parameters:
    ///   - other: The other signature.
    ///   - cards: The ids of the cards whose code may differ, or `nil` for every card.
    /// - Returns: `true` if the two signatures draw the same apart from that code.
    package func matches(_ other: StripSignature, apartFromCodeOf cards: Set<UInt64>?) -> Bool {
        guard units == other.units, height == other.height,
            self.cards.count == other.cards.count
        else {
            return false
        }
        return zip(self.cards, other.cards).allSatisfy { card, otherCard in
            if card == otherCard {
                return true
            }
            guard cards?.contains(card.id) ?? true else {
                return false
            }
            var moved = otherCard
            moved.codeOffset = card.codeOffset
            if card.codeOffset == nil || otherCard.codeOffset == nil {
                moved.units = card.units
            }
            return card == moved
        }
    }
}

/// A card of a code block that a strip draws, as of one of its layouts and one offset of its code.
package struct StripCard: Hashable, Sendable {
    /// The id of the block.
    package var id: UInt64

    /// The card's frame in points from the view's left edge and the strip's top, on whole pixels.
    package var frame: CGRect

    /// The card's corner radius in points.
    package var cornerRadius: CGFloat

    /// The width of the card's border in points.
    package var borderWidth: CGFloat

    /// The color of the card's background, which may be dynamic.
    package var background: UIColor

    /// The color of the card's border, which may be dynamic.
    package var border: UIColor

    /// The horizontal offset in points at which the strip draws the card's code, or `nil` if
    /// the strip leaves the code out because a layer of the card's own shows it.
    package var codeOffset: CGFloat?

    /// Each unit of the card's code that the strip draws, from the top.
    package var units: [StripUnit]

    /// Describes a card that a strip draws.
    ///
    /// - Parameters:
    ///   - id: The id of the block.
    ///   - frame: The card's frame in points from the view's left edge and the strip's top.
    ///   - cornerRadius: The card's corner radius in points.
    ///   - borderWidth: The width of the card's border in points.
    ///   - background: The color of the card's background.
    ///   - border: The color of the card's border.
    ///   - codeOffset: The horizontal offset in points at which the strip draws the card's code,
    ///     or `nil` if the strip leaves the code out.
    ///   - units: Each unit of the card's code that the strip draws, from the top.
    package init(
        id: UInt64,
        frame: CGRect,
        cornerRadius: CGFloat,
        borderWidth: CGFloat,
        background: UIColor,
        border: UIColor,
        codeOffset: CGFloat?,
        units: [StripUnit]
    ) {
        self.id = id
        self.frame = frame
        self.cornerRadius = cornerRadius
        self.borderWidth = borderWidth
        self.background = background
        self.border = border
        self.codeOffset = codeOffset
        self.units = units
    }
}

/// A unit that a strip draws, as of one of its layouts.
package struct StripUnit: Hashable, Sendable {
    /// The unit's serial, which changes each time the unit lays out again.
    package var serial: UInt64

    /// The distance from the top of the strip to the top of the unit, in points on a whole
    /// pixel, which is negative for a unit that starts above the strip.
    package var top: CGFloat

    /// The heights that the unit's lines in the strip cover, in points from the strip's top.
    package var heights: Range<CGFloat>

    /// Describes a unit that a strip draws.
    ///
    /// - Parameters:
    ///   - serial: The unit's serial.
    ///   - top: The distance from the top of the strip to the top of the unit, in points.
    ///   - heights: The heights that the unit's lines in the strip cover, in points from the
    ///     strip's top.
    package init(serial: UInt64, top: CGFloat, heights: Range<CGFloat>) {
        self.serial = serial
        self.top = top
        self.heights = heights
    }
}

/// The strips that the render actor drew or is drawing, which every view shares.
///
/// The cache keeps a strip until its bytes no longer fit the budget, least recently used first.
/// The budget covers the screen and the distance that views draw ahead and behind at the fastest
/// scroll they plan for, so strips of the screen and of rows about to come on screen stay. A strip
/// that a view shows stays alive while its layer holds the surface, even after the cache drops it.
///
/// While no layer shows a strip, its surface is purgeable, so the system may discard its pixels
/// when memory runs low and does not count them in the app's footprint. The cache makes the
/// surface nonpurgeable again before it hands the strip out, and draws the strip again if the
/// system discarded it.
@MainActor
package final class StripCache {
    /// What the cache did since the process started.
    package struct Statistics: Sendable, Encodable {
        /// The strips that the render actor finished.
        package var stripsRendered = 0

        /// The images of cards' code that the render actor finished for layers that show the
        /// code while it scrolls sideways.
        package var codeImagesRendered = 0

        /// The strips that a host asked for before a view showed them.
        package var stripsPrepared = 0

        /// Visible strips that were not ready while their view drew tiles in their place, counted
        /// again in each layout pass that found them so.
        package var visibleStripWaits = 0

        /// How long each wait of a view for the strips of a new layout lasted, in milliseconds, in
        /// the order that the waits ended, while ``StripCache/recordsWaitDurations`` is on.
        ///
        /// A wait lasts from the change until the strips of the new layout are ready. The view
        /// shows the new layout in the layout pass of the next frame, as it would show the change
        /// without a wait. So a wait shorter than one frame shows the change at most one frame
        /// later than that, and a wait shorter than two frames at most two frames later.
        package var stripWaitMilliseconds: [Double] = []

        /// The waits for strips that ended at ``MarkdownSurfaceView/stripWaitLimit``.
        package var stripWaitsEndedByLimit = 0

        /// The waits for strips that ended because a scroll showed more than the view had drawn.
        package var stripWaitsEndedByScroll = 0

        /// The layout passes in which a view that drew with strips found a visible strip not
        /// ready, so that tiles drew the text in place of its strips.
        package var tileFallbacks = 0

        /// The most bytes of strips that the cache held at once.
        package var largestBytes = 0

        /// The budget in bytes when the cache held the most.
        package var budget = 0

        /// The value of `CACurrentMediaTime()` in the layout pass in which a view first showed
        /// strips in place of its tiles, or `nil` before any view did.
        package var firstStripsTime: CFTimeInterval?
    }

    /// The cache of the process.
    package static let shared = StripCache()

    /// What the cache did since the process started.
    package var statistics = Statistics()

    /// Whether ``Statistics/stripWaitMilliseconds`` gets the length of each wait.
    ///
    /// It is off by default, because the list grows with every wait. A benchmark turns it on.
    package var recordsWaitDurations = false

    /// Whether the strip renderer is ready to draw.
    package private(set) var isRendererReady = false

    /// Whether the cache keeps a strip that no layer shows until the budget evicts it.
    ///
    /// While it is `false`, the surface of a hidden strip is purgeable, so the system can discard
    /// its pixels when memory runs low, and a memory warning drops every strip that is not
    /// drawing. A view that asks for such a strip again gets it drawn again. A test that hides
    /// strips and expects the cache to hand the same strips back sets it to `true`, so that
    /// neither can happen in the meantime.
    package var keepsHiddenStrips = false

    /// The height of a strip in points.
    package nonisolated static let stripHeight: CGFloat = 128

    /// The distance below the scroll direction's edge of the visible area that views draw ahead
    /// at the least, in points.
    package nonisolated static let shortestLead: CGFloat = 256

    /// The time of scrolling that views draw ahead of the visible area, in seconds.
    ///
    /// A strip takes a few milliseconds to draw, and its view shows it in the next layout pass
    /// after it is ready.
    package nonisolated static let leadTime: CGFloat = 0.1

    /// The fastest scroll that the lead plans for, in points per second.
    package nonisolated static let fastestScroll: CGFloat = 12_000

    /// The distance on the other side of the visible area that views keep their strips, in
    /// points.
    package nonisolated static let trailingDistance: CGFloat = 128

    private final class Entry {
        weak var reply: ReplyLayout?
        var latest: StripSignature
        var image: (StripImage, StripSignature)?
        var rendering: StripSignature?
        var queued: (StripSignature, StripContent)?
        var failed: StripSignature?
        var waiters: [ObjectIdentifier: (StripImage?, StripSignature) -> Void] = [:]
        var lastUse: UInt64 = 0

        init(reply: ReplyLayout, latest: StripSignature) {
            self.reply = reply
            self.latest = latest
        }
    }

    private var entries: [StripKey: Entry] = [:]
    private var bytes = 0
    private var uses: UInt64 = 0
    private var budget = 0
    private var waitingForRenderer: [@MainActor () -> Void] = []
    private var isLoading = false
    private var isUnavailable = false
    private var applicationObservers: [any NSObjectProtocol] = []
    /// A strip that waits for one of the renders that the cache allows at once.
    private struct PendingRender {
        var key: StripKey
        var entry: Entry
        var signature: StripSignature
        var content: StripContent

        /// Whether the strip already failed once, so a second failure gives up on it.
        var isRetry = false
    }

    private var pendingRenders: [PendingRender] = []
    private var rendersInFlight = 0

    /// The images of cards' code that the render actor draws now.
    private var imagesInFlight = 0

    /// Whether the app is in the background, where iOS can reject work on the GPU.
    private var isSuspended = false

    /// The most strips that the render actor draws at once.
    ///
    /// The actor starts the next strip while it waits for the GPU, so without a limit every strip
    /// that views asked for would hold a surface that is not purgeable until it finished.
    private static let maximumRendersInFlight = 2

    /// The number of layers that show each strip, by the strips' serials.
    private var showCounts: [UInt64: Int] = [:]
    private var idleWaiters: [(continuation: CheckedContinuation<Void, Never>, lastRender: Int?)] =
        []

    /// The number of strips that the render actor has finished since the cache was created,
    /// including those that failed.
    private var finishedRenders = 0

    /// Draws a strip's content, or returns `nil` if it fails.
    ///
    /// The cache calls it on the main actor in the order that it starts strips.
    private let drawStrip: @MainActor (StripContent) async -> StripImage?

    /// Creates an empty cache without a budget.
    ///
    /// The cache keeps every strip until ``fitBudget(toScreen:scale:)`` sets a budget.
    ///
    /// - Parameter drawStrip: Draws a strip's content, or returns `nil` if it fails. The default
    ///   draws with the shared strip renderer. A test passes its own to decide when each strip
    ///   finishes.
    package init(
        drawStrip: @escaping @MainActor (StripContent) async -> StripImage? = { content in
            await StripRenderer.shared?.render(content)
        }
    ) {
        self.drawStrip = drawStrip
    }

    /// Returns how far ahead of the visible area views draw at a scroll speed, in points.
    ///
    /// - Parameter velocity: The scroll speed in points per second, of either sign.
    /// - Returns: At least ``shortestLead``, growing with the speed up to ``fastestScroll``.
    package nonisolated static func lead(atVelocity velocity: CGFloat) -> CGFloat {
        max(shortestLead, min(abs(velocity), fastestScroll) * leadTime)
    }

    /// Calls a closure once the strip renderer is ready, and starts creating it if nothing has.
    ///
    /// If the renderer is ready, the closure runs before this method returns. If the device has
    /// no Metal or the shaders do not compile, the closure never runs. The cache starts to follow
    /// memory warnings and moves to the background when it starts creating the renderer, so it
    /// already holds its strips if the app leaves the foreground while the renderer loads.
    ///
    /// - Parameter body: The closure to call on the main actor.
    package func loadRenderer(then body: @escaping @MainActor () -> Void) {
        guard !isRendererReady else {
            body()
            return
        }
        guard !isUnavailable else {
            return
        }
        waitingForRenderer.append(body)
        guard !isLoading else {
            return
        }
        isLoading = true
        observeLowMemoryAndBackground()
        Task {
            let isReady = await StripRenderer.load()
            isLoading = false
            isRendererReady = isReady
            isUnavailable = !isReady
            let calls = waitingForRenderer
            waitingForRenderer = []
            guard isReady else {
                return
            }
            for call in calls {
                call()
            }
        }
    }

    /// Makes the budget cover a screen, unless it covers a larger one.
    ///
    /// - Parameters:
    ///   - size: The screen's size in points.
    ///   - scale: The number of pixels in a point.
    package func fitBudget(toScreen size: CGSize, scale: CGFloat) {
        let height =
            size.height + Self.lead(atVelocity: Self.fastestScroll) + Self.trailingDistance
            + 2 * Self.stripHeight
        let rowBytes = Int((size.width * scale).rounded(.up)) * 4
        let screenBudget = rowBytes * Int((height * scale).rounded(.up)) * 5 / 4
        guard screenBudget > budget else {
            return
        }
        budget = screenBudget
        evict()
    }

    /// Returns a strip whose pixels match a signature, marks it as used and makes its surface
    /// nonpurgeable.
    ///
    /// Show the strip in a ``StripLayer``, which makes the surface purgeable again once it stops
    /// showing the strip.
    ///
    /// - Parameters:
    ///   - key: The strip.
    ///   - reply: The reply that `key` names.
    ///   - signature: What the strip has to draw.
    /// - Returns: The strip, or `nil` if the cache has no strip that draws `signature`.
    package func image(
        for key: StripKey,
        of reply: ReplyLayout,
        signature: StripSignature
    ) -> StripImage? {
        guard let entry = entries[key], entry.reply === reply,
            entry.image?.1 == signature, let (image, _) = takeImage(of: entry)
        else {
            return nil
        }
        uses += 1
        entry.lastUse = uses
        return image
    }

    /// Returns whether the cache holds a strip whose pixels match a signature, and marks it as
    /// used.
    ///
    /// Unlike ``image(for:of:signature:)``, this method leaves a purgeable surface purgeable.
    ///
    /// - Parameters:
    ///   - key: The strip.
    ///   - reply: The reply that `key` names.
    ///   - signature: What the strip has to draw.
    /// - Returns: Whether the strip is in the cache and the system has not discarded its pixels.
    package func contains(
        _ key: StripKey,
        of reply: ReplyLayout,
        signature: StripSignature
    ) -> Bool {
        guard let entry = entries[key], entry.reply === reply,
            let (image, drawn) = entry.image, drawn == signature
        else {
            return false
        }
        if showCounts[image.serial] == nil {
            var state: IOSurfacePurgeabilityState = []
            image.surface.setPurgeable(.purgeableKeepCurrent, oldState: &state)
            if state.contains(.purgeableEmpty) {
                bytes -= image.bytes
                entry.image = nil
                return false
            }
        }
        uses += 1
        entry.lastUse = uses
        return true
    }

    /// Returns whether the render actor failed twice to draw a strip for a signature.
    ///
    /// The cache does not draw that signature of the strip again until the system warns that
    /// memory is low or the app moves to the background. Show the strip's units another way.
    ///
    /// - Parameters:
    ///   - key: The strip.
    ///   - reply: The reply that `key` names.
    ///   - signature: What the strip has to draw.
    /// - Returns: Whether the last attempt to draw `signature` failed.
    package func hasFailed(
        _ key: StripKey,
        of reply: ReplyLayout,
        signature: StripSignature
    ) -> Bool {
        guard let entry = entries[key], entry.reply === reply else {
            return false
        }
        return entry.failed == signature
    }

    /// Asks the render actor for a strip unless the cache has it or draws it already.
    ///
    /// If the render actor fails twice to draw the strip, the cache calls the completion with
    /// `nil`, and ``hasFailed(_:of:signature:)`` returns true for the signature from then on.
    ///
    /// - Parameters:
    ///   - key: The strip.
    ///   - reply: The reply that `key` names.
    ///   - signature: What the strip has to draw.
    ///   - content: Builds the strip's content. It runs only if the strip has to draw.
    ///   - owner: Who waits for the strip. A later request from the same owner replaces its
    ///     earlier completion.
    ///   - completion: Runs on the main actor with the strip and the signature that it draws once
    ///     a strip that draws the latest signature that anyone asked for is ready. If someone
    ///     asked for another signature after this request, the signature differs from
    ///     `signature`.
    /// - Returns: Whether the request started a render or changed what a pending render draws.
    @discardableResult
    package func request(
        _ key: StripKey,
        of reply: ReplyLayout,
        signature: StripSignature,
        content: () -> StripContent,
        owner: ObjectIdentifier? = nil,
        completion: ((StripImage?, StripSignature) -> Void)? = nil
    ) -> Bool {
        let entry: Entry
        if let existing = entries[key], existing.reply === reply {
            entry = existing
        } else {
            dropEntry(for: key)
            entry = Entry(reply: reply, latest: signature)
            entries[key] = entry
        }
        guard entry.failed != signature else {
            return false
        }
        entry.failed = nil
        entry.latest = signature
        if let owner, let completion {
            entry.waiters[owner] = completion
        }
        if entry.image?.1 == signature, let (image, _) = takeImage(of: entry) {
            uses += 1
            entry.lastUse = uses
            callWaiters(of: entry, with: image, signature: signature)
            makePurgeable(image)
            return false
        }
        if entry.rendering == signature {
            entry.queued = nil
            return false
        }
        if entry.queued?.0 == signature {
            return false
        }
        if entry.rendering != nil {
            if let index = pendingRenders.firstIndex(where: { $0.entry === entry }) {
                entry.rendering = signature
                pendingRenders[index].signature = signature
                pendingRenders[index].content = content()
                pendingRenders[index].isRetry = false
            } else {
                entry.queued = (signature, content())
            }
            return true
        }
        render(content(), signature: signature, for: key, in: entry)
        return true
    }

    /// Removes the completion that an owner gave for a strip, so the strip no longer draws
    /// before the strips that only a host asked for.
    ///
    /// - Parameters:
    ///   - owner: The owner that asked for the strip.
    ///   - key: The strip.
    package func removeWaiter(_ owner: ObjectIdentifier, for key: StripKey) {
        entries[key]?.waiters[owner] = nil
    }

    /// Counts a layer that starts showing a strip.
    ///
    /// - Parameter image: A strip that the cache handed out. Its surface is not purgeable.
    package func noteShowing(_ image: StripImage) {
        showCounts[image.serial, default: 0] += 1
    }

    /// Counts a layer that stops showing a strip, and makes the strip's surface purgeable once no
    /// layer shows it.
    ///
    /// - Parameter image: A strip that ``noteShowing(_:)`` counted.
    package func noteStoppedShowing(_ image: StripImage) {
        guard let count = showCounts[image.serial] else {
            return
        }
        if count > 1 {
            showCounts[image.serial] = count - 1
            return
        }
        showCounts[image.serial] = nil
        if !keepsHiddenStrips {
            image.surface.setPurgeable(.purgeableVolatile, oldState: nil)
        }
    }

    /// Returns the strip of an entry with a surface that is not purgeable, or `nil` if the entry
    /// has none or the system discarded its pixels.
    private func takeImage(of entry: Entry) -> (StripImage, StripSignature)? {
        guard let (image, signature) = entry.image else {
            return nil
        }
        guard showCounts[image.serial] == nil else {
            return (image, signature)
        }
        var previous: IOSurfacePurgeabilityState = []
        image.surface.setPurgeable([], oldState: &previous)
        guard !previous.contains(.purgeableEmpty) else {
            bytes -= image.bytes
            entry.image = nil
            return nil
        }
        return (image, signature)
    }

    /// Makes a strip's surface purgeable unless a layer shows it.
    ///
    /// Call it for a strip from ``image(for:of:signature:)`` that no layer goes on to show.
    ///
    /// - Parameter image: A strip that the cache handed out.
    package func makePurgeable(_ image: StripImage) {
        if showCounts[image.serial] == nil, !keepsHiddenStrips {
            image.surface.setPurgeable(.purgeableVolatile, oldState: nil)
        }
    }

    /// Returns once the render actor has finished every strip that the cache asked it for.
    ///
    /// A view that keeps asking for strips can keep the cache from ever finishing. Pass a number
    /// of renders to return after that many strips at the latest.
    ///
    /// - Parameter renders: The most strips to wait for, or `nil` to wait until no strip draws
    ///   or waits to draw.
    package func rendersFinished(atMost renders: Int? = nil) async {
        guard rendersInFlight > 0 || !pendingRenders.isEmpty || imagesInFlight > 0 else {
            return
        }
        let lastRender = renders.map { finishedRenders + $0 }
        await withCheckedContinuation { idleWaiters.append(($0, lastRender)) }
    }

    /// Draws an image of a card's code into a target that the caller draws into again, as
    /// ``StripRenderer/render(_:reusing:)`` describes.
    ///
    /// The image does not wait for the strips that the cache draws, and
    /// ``rendersFinished(atMost:)`` waits for it as for a strip from the call on. Nothing draws
    /// while the app is in the background.
    ///
    /// - Parameters:
    ///   - content: What the image draws.
    ///   - target: A target that the call may draw into again, or `nil` to create one.
    ///   - completion: Runs on the main actor with the target that the call drew into and the
    ///     image, or with `nil` if the render fails, before ``rendersFinished(atMost:)`` returns.
    /// - Returns: Whether the image started to draw, which it does not while the app is in the
    ///   background. The completion runs only if it did.
    @discardableResult
    package func renderImage(
        _ content: StripContent,
        reusing target: RenderTarget?,
        completion: @escaping @MainActor ((target: RenderTarget, image: StripImage)?) -> Void
    ) -> Bool {
        guard !isSuspended else {
            return false
        }
        imagesInFlight += 1
        Task {
            let result = await StripRenderer.shared?.render(content, reusing: target)
            imagesInFlight -= 1
            if result != nil {
                statistics.codeImagesRendered += 1
            }
            completion(result)
            resumeIdleWaiters()
        }
        return true
    }

    /// Counts a strip that a host asked for before a view showed it.
    package func notePrepared() {
        statistics.stripsPrepared += 1
    }

    /// Records a wait of a view for the strips of a new layout.
    ///
    /// - Parameters:
    ///   - seconds: How long the wait lasted.
    ///   - endedByLimit: Whether the wait ended at ``MarkdownSurfaceView/stripWaitLimit``.
    ///   - endedByScroll: Whether the wait ended because a scroll showed more than the view drew.
    package func noteStripWait(seconds: CFTimeInterval, endedByLimit: Bool, endedByScroll: Bool) {
        if recordsWaitDurations {
            statistics.stripWaitMilliseconds.append(seconds * 1_000)
        }
        if endedByLimit {
            statistics.stripWaitsEndedByLimit += 1
        }
        if endedByScroll {
            statistics.stripWaitsEndedByScroll += 1
        }
    }

    /// Counts a layout pass in which tiles drew the text of a view in place of a visible strip
    /// that was not ready.
    package func noteTileFallback() {
        statistics.tileFallbacks += 1
    }

    /// Counts the visible strips that are not ready in a layout pass in which their view draws
    /// tiles in their place.
    ///
    /// - Parameter count: The number of those strips.
    package func noteVisibleWaits(_ count: Int) {
        statistics.visibleStripWaits += count
    }

    /// Records the time of the first layout pass in which a view shows strips in place of its
    /// tiles.
    package func noteStripsReplacedTiles() {
        if statistics.firstStripsTime == nil {
            statistics.firstStripsTime = CACurrentMediaTime()
        }
    }

    private func render(
        _ content: StripContent,
        signature: StripSignature,
        for key: StripKey,
        in entry: Entry
    ) {
        entry.rendering = signature
        pendingRenders.append(
            PendingRender(key: key, entry: entry, signature: signature, content: content)
        )
        startPendingRenders()
    }

    /// Starts the pending strips that the limit on renders allows, those that a view waits for
    /// first and then in the order that views asked for them.
    ///
    /// Nothing starts while the app is in the background. If the reply of a pending strip no
    /// longer exists or has reset since the request, the cache drops the strip instead.
    private func startPendingRenders() {
        while !isSuspended, rendersInFlight < Self.maximumRendersInFlight,
            !pendingRenders.isEmpty
        {
            let index = pendingRenders.firstIndex { !$0.entry.waiters.isEmpty } ?? 0
            let next = pendingRenders.remove(at: index)
            guard isCurrent(next) else {
                dropStalePendingRenders(next)
                continue
            }
            rendersInFlight += 1
            Task {
                let image = await drawStrip(next.content)
                finish(next, image: image)
            }
        }
    }

    /// Returns whether a pending strip's reply still exists and has not reset since the request.
    private func isCurrent(_ pending: PendingRender) -> Bool {
        guard let reply = pending.entry.reply else {
            return false
        }
        return reply.resets == pending.key.resets
    }

    /// Drops a pending strip that is not current, with every other pending strip that is not, in
    /// one pass over the queue.
    ///
    /// - Parameter removed: A strip that is no longer in the queue and not current.
    private func dropStalePendingRenders(_ removed: PendingRender) {
        var stale = [removed]
        pendingRenders.removeAll { pending in
            guard !isCurrent(pending) else {
                return false
            }
            stale.append(pending)
            return true
        }
        for pending in stale {
            pending.entry.rendering = nil
            if entries[pending.key] === pending.entry {
                entries[pending.key] = nil
                bytes -= pending.entry.image?.0.bytes ?? 0
            }
        }
        resumeIdleWaiters()
    }

    /// Stores a finished strip and hands it to the views that wait for it.
    ///
    /// A strip that fails for the first time draws once more, so a strip that fails while the
    /// app moves to the background draws again when it returns. A strip that fails twice is
    /// marked as failed, and its waiters get `nil`.
    private func finish(_ finished: PendingRender, image: StripImage?) {
        let key = finished.key
        let entry = finished.entry
        let signature = finished.signature
        entry.rendering = nil
        rendersInFlight -= 1
        finishedRenders += 1
        defer {
            startPendingRenders()
            resumeIdleWaiters()
        }
        guard entries[key] === entry else {
            return
        }
        if image == nil, entry.queued == nil {
            if !finished.isRetry, signature == entry.latest {
                var retry = finished
                retry.isRetry = true
                entry.rendering = signature
                pendingRenders.append(retry)
                return
            }
            entry.failed = signature
            callWaiters(of: entry, with: nil, signature: signature)
        }
        if let image {
            statistics.stripsRendered += 1
            if entry.image == nil || signature == entry.latest {
                bytes -= entry.image?.0.bytes ?? 0
                entry.image = (image, signature)
                bytes += image.bytes
                uses += 1
                entry.lastUse = uses
            }
            if signature == entry.latest {
                callWaiters(of: entry, with: image, signature: signature)
            }
            makePurgeable(image)
        }
        if let (queuedSignature, queuedContent) = entry.queued {
            entry.queued = nil
            if queuedSignature == entry.latest {
                render(queuedContent, signature: queuedSignature, for: key, in: entry)
            }
        }
        if bytes > statistics.largestBytes {
            statistics.largestBytes = bytes
            statistics.budget = budget
        }
        evict()
    }

    private func callWaiters(of entry: Entry, with image: StripImage?, signature: StripSignature) {
        let waiters = entry.waiters
        entry.waiters = [:]
        for waiter in waiters.values {
            waiter(image, signature)
        }
    }

    private func dropEntry(for key: StripKey) {
        guard let entry = entries.removeValue(forKey: key) else {
            return
        }
        bytes -= entry.image?.0.bytes ?? 0
        pendingRenders.removeAll { $0.entry === entry }
        resumeIdleWaiters()
    }

    /// Resumes the callers of ``rendersFinished(atMost:)`` once no strip draws or waits to draw,
    /// or once the render actor has finished the strips that a caller waits for.
    private func resumeIdleWaiters() {
        let isIdle = rendersInFlight == 0 && pendingRenders.isEmpty && imagesInFlight == 0
        var waiting: [(continuation: CheckedContinuation<Void, Never>, lastRender: Int?)] = []
        for waiter in idleWaiters {
            if isIdle || waiter.lastRender.map({ finishedRenders >= $0 }) == true {
                waiter.continuation.resume()
            } else {
                waiting.append(waiter)
            }
        }
        idleWaiters = waiting
    }

    /// Drops the strips of replies that no longer exist, then the least recently used strips
    /// until the rest fit the budget.
    ///
    /// A strip that the render actor still draws stays, and so do the strips of its entry.
    private func evict() {
        for (key, entry) in entries where entry.reply == nil && entry.rendering == nil {
            dropEntry(for: key)
        }
        guard budget > 0, bytes > budget else {
            return
        }
        let candidates = entries.filter { $0.value.image != nil && $0.value.rendering == nil }
            .sorted { $0.value.lastUse < $1.value.lastUse }
        for (key, _) in candidates where bytes > budget {
            dropEntry(for: key)
        }
    }

    /// Drops every strip and evicts the atlas down to its budgets when the system warns that
    /// memory is low and when the app moves to the background, and holds pending strips while
    /// the app is in the background.
    ///
    /// The observers deliver their notifications on the main operation queue, so the callbacks
    /// run on the main actor.
    private func observeLowMemoryAndBackground() {
        guard applicationObservers.isEmpty else {
            return
        }
        let center = NotificationCenter.default
        applicationObservers = [
            center.addObserver(
                forName: UIApplication.didReceiveMemoryWarningNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.dropUnusedStrips()
                }
            },
            center.addObserver(
                forName: UIApplication.didEnterBackgroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.isSuspended = true
                    self?.dropUnusedStrips()
                }
            },
            center.addObserver(
                forName: UIApplication.willEnterForegroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.isSuspended = false
                    self?.startPendingRenders()
                }
            },
        ]
    }

    private func dropUnusedStrips() {
        for (key, entry) in entries where entry.rendering == nil && !keepsHiddenStrips {
            dropEntry(for: key)
        }
        Task { @TextRenderActor in
            StripRenderer.shared?.glyphRenderer.atlas.evictToBudget()
        }
    }
}
