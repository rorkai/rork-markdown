package import SwiftUI
package import UIKit

/// How the view makes, measures and places the views of custom blocks and images.
extension MarkdownSurfaceView {
    /// Shows, feeds and measures the views of the code blocks near the visible area that
    /// renderers of the app draw.
    ///
    /// The pass first makes every live view and gives it the code that arrived. It measures the
    /// live views and the shown views of closed blocks that need a height, nearest first. After
    /// the first one, it measures more while ``measurementBudget`` lasts, and asks for another
    /// pass for the rest. Making other views comes after, so it never uses up that budget.
    ///
    /// The pass then makes and measures the views of other closed blocks on screen in the order
    /// that ``order(of:visible:)`` gives, as ``mayPrepare(_:)`` allows. The views of the other
    /// closed blocks wait for the ``idleQueue``, which does one step of this work at a time. A
    /// closed block on screen that shows no built-in text and still has no view gets a placeholder.
    /// The pass records the heights that it measures together, so the blocks below them move once.
    ///
    /// - Returns: Whether the pass measured a view, which can move the blocks below it.
    func updateCustomBlocks(
        in area: CGRect,
        visible: CGRect,
        of layout: DocumentLayout,
        scale: CGFloat
    ) -> Bool {
        let blocks = layout.customBlocks(in: area)
        guard !blocks.isEmpty || !customHosts.isEmpty || !placeholders.isEmpty else {
            return false
        }
        let measuringStart = idleQueue.timeInTurn
        var heights: [UInt64: CGFloat] = [:]
        var waits = false
        var measuresLater = false
        var needed: Set<UInt64> = []
        let ordered = blocks.sorted {
            Self.order(of: $0, visible: visible) < Self.order(of: $1, visible: visible)
        }
        for block in ordered {
            needed.insert(block.id)
            if let host = customHosts[block.id], host.serial != block.serial {
                removeHost(of: block.id)
            }
        }
        let shownInPass = ordered.filter { $0.isLive || showsView(of: $0) }
        let waitingForViews = ordered.filter { !$0.isLive && !showsView(of: $0) }
        for block in shownInPass {
            let blockHost = preparedHost(for: block, in: layout)
            guard block.needsHeight else {
                continue
            }
            guard
                heights.isEmpty
                    || idleQueue.timeInTurn - measuringStart < Self.measurementBudget
            else {
                measuresLater = true
                continue
            }
            heights[block.id] = block.heightAhead ?? blockHost.height(at: block.frame.width)
        }
        for block in waitingForViews {
            guard needsWork(block) else {
                continue
            }
            guard Self.isOnScreen(block.frame, in: visible), mayPrepare(block) else {
                waits = true
                continue
            }
            let blockHost = host(for: block)
            var height = block.frame.height
            if block.needsHeight {
                height = block.heightAhead ?? blockHost.height(at: block.frame.width)
                heights[block.id] = height
            }
            blockHost.layoutIfNeeded(
                at: CGSize(width: block.frame.width, height: Self.round(height, scale: scale))
            )
        }
        for id in customHosts.keys where !needed.contains(id) {
            removeHost(of: id)
        }
        if measuresLater {
            setNeedsLayout()
        }
        if waits {
            hasWaitingBlocks = true
            idleQueue.add(self)
        }
        layout.setHeights(heights)
        let measured = !heights.isEmpty
        var shownPlaceholders: Set<UInt64> = []
        UIView.performWithoutAnimation {
            for block in measured ? layout.customBlocks(in: area) : blocks {
                let top = Self.pixelAligned(block.frame.minY, in: layout, scale: scale)
                let frame = CGRect(
                    x: block.frame.minX,
                    y: top,
                    width: block.frame.width,
                    height: Self.pixelAligned(block.frame.maxY, in: layout, scale: scale) - top
                )
                guard let host = customHosts[block.id] else {
                    if block.isShown, Self.isOnScreen(block.frame, in: visible),
                        let card = layout.style.codeBlockBackground
                    {
                        shownPlaceholders.insert(block.id)
                        showPlaceholder(card, of: block.id, in: frame)
                    }
                    continue
                }
                host.view.isHidden = !block.isShown
                guard block.isShown else {
                    continue
                }
                if host.view.frame != frame {
                    host.view.frame = frame
                }
            }
        }
        for (id, box) in placeholders where !shownPlaceholders.contains(id) {
            placeholders[id] = nil
            box.removeFromSuperlayer()
        }
        return measured
    }

    /// Shows the views of the images near the visible area over their boxes and drops the others.
    ///
    /// The pass makes the views of the images that came on screen, so that an image whose content is
    /// at hand, such as in a cache of the app, does not show an empty box first. The views of the
    /// other images wait for the ``idleQueue``.
    ///
    /// If more images come on screen than the ``ImageViewLimit`` allows for a frame, the others wait
    /// for the queue as well. Only the images nearest to what the reader sees get a view, as many as
    /// the limit leaves for the surface.
    func updateImages(
        in area: CGRect,
        visible: CGRect,
        of layout: DocumentLayout,
        scale: CGFloat
    ) {
        let near = nearImages(in: area, of: layout)
        let putOff = imagesPutOff
        imagesPutOff = []
        waitsForImageRoom = false
        let earlierInSight = imagesInSight
        imagesInSight = 0
        if !isInHiddenView {
            for image in near where isInSight(image, in: visible) {
                imagesInSight += 1
            }
        }
        if imagesInSight < earlierInSight {
            idleQueue.imageViewLimit.giveRoom()
        }
        guard !near.isEmpty || !imageHosts.isEmpty else {
            return
        }
        let share = idleQueue.imageViewLimit.share(of: self)
        let images = nearest(share, of: near, to: visible)
        removeImageHosts(except: Set(images.map(\.id)))
        var waits = false
        for image in images {
            let isPutOff = putOff.contains(image.id)
            guard
                let host = imageHosts[image.id]
                    ?? (isPutOff ? nil : makeImageHost(for: image, in: visible))
            else {
                waits = true
                continue
            }
            host.show(image)
            let (container, origin) = place(of: image)
            let frame = Self.frame(of: image, in: layout, from: origin, scale: scale)
            UIView.performWithoutAnimation {
                if host.view.superview !== container {
                    container.addSubview(host.view)
                }
                host.view.isHidden = false
                if host.view.frame != frame {
                    host.view.frame = frame
                }
                host.view.layoutIfNeeded()
            }
        }
        if waits {
            hasWaitingImages = true
            idleQueue.add(self)
        }
        waitsForImageRoom = images.count < near.count && share < ImageViewLimit.perSurface
        if waits || images.count < near.count {
            for image in near where imageHosts[image.id] == nil && isInSight(image, in: visible) {
                imagesPutOff.insert(image.id)
            }
        }
    }

    /// Returns at most a number of images, which are the nearest to what the reader sees, in the order
    /// of the document.
    private func nearest(
        _ limit: Int,
        of images: [PlacedImage],
        to visible: CGRect
    ) -> [PlacedImage] {
        guard images.count > limit else {
            return images
        }
        var order: [(distance: CGFloat, index: Int)] = []
        for (index, image) in images.enumerated() {
            order.append((distance(of: image, from: visible), index))
        }
        order.sort(by: <)
        return order.prefix(limit).map(\.index).sorted().map { images[$0] }
    }

    /// Returns the images in an area of the document that can get a view.
    ///
    /// The lines of a text end at the edge of the screen, but the text decides how many columns a table
    /// has. So only the images within half the card's width of what the reader sees can get a view, as
    /// for the tiles, and the others wait until the card scrolls there. The images on a card that has
    /// no view yet wait for the layout pass that shows the card.
    private func nearImages(in area: CGRect, of layout: DocumentLayout) -> [PlacedImage] {
        layout.images(in: area) { id in
            guard let visible = cardViews[id]?.visibleContent else {
                return 0..<0
            }
            let margin = (visible.upperBound - visible.lowerBound) / 2
            return visible.lowerBound - margin..<visible.upperBound + margin
        }
    }

    /// Returns the view that holds the view of an image, and the point of this view at its origin.
    ///
    /// The views of the images in a table lie on its card, which moves and clips them with the text.
    func place(of image: PlacedImage) -> (container: UIView, origin: CGPoint) {
        guard let card = image.card.flatMap({ cardViews[$0] }) else {
            return (cardContainer, .zero)
        }
        return (card.imageContainer(), card.contentOrigin)
    }

    /// Returns the frame of an image's view from a point of the document, whose size stays the same
    /// wherever the image moves.
    private static func frame(
        of image: PlacedImage,
        in layout: DocumentLayout,
        from origin: CGPoint,
        scale: CGFloat
    ) -> CGRect {
        CGRect(
            x: round(image.frame.minX - origin.x, scale: scale),
            y: pixelAligned(image.frame.minY, in: layout, scale: scale) - origin.y,
            width: round(image.frame.width, scale: scale),
            height: round(image.frame.height, scale: scale)
        )
    }

    /// Makes the view of an image that came on screen, or returns `nil` for any other image and after
    /// the last view that the layout of the current frame makes.
    private func makeImageHost(for image: PlacedImage, in visible: CGRect) -> ImageHost? {
        let isMade =
            isInSight(image, in: visible)
            && idleQueue.imageViewLimit.takesView(in: idleQueue.currentFrame)
        return isMade ? makeImageHost(for: image) : nil
    }

    /// Returns whether the reader sees any part of an image, also if its card is scrolled.
    private func isInSight(_ image: PlacedImage, in visible: CGRect) -> Bool {
        let content = image.card.flatMap { cardViews[$0]?.visibleContent }
        return Self.isOnScreen(image.frame, in: visible)
            && content?.overlaps(image.frame.minX..<image.frame.maxX) ?? true
    }

    /// Returns how far in points an image lies from what the reader sees, above, below or beside it, or
    /// 0 only if the reader sees a part of it.
    private func distance(of image: PlacedImage, from visible: CGRect) -> CGFloat {
        guard !isInSight(image, in: visible) else {
            return 0
        }
        let content = image.card.flatMap { cardViews[$0]?.visibleContent }
        let beside = content.map {
            max(0, $0.lowerBound - image.frame.maxX, image.frame.minX - $0.upperBound)
        }
        return max(
            .leastNonzeroMagnitude,
            Self.distance(of: image.frame, from: visible),
            beside ?? 0
        )
    }

    private func makeImageHost(for image: PlacedImage) -> ImageHost {
        let host = ImageHost(image, environment: rendererEnvironment) { [weak self] host, size in
            self?.layout?.rememberPictureSize(size, from: host)
            self?.setNeedsLayout()
        }
        if let start = fadeStart(of: .image(Int(image.id))) {
            host.view.layer.fadeIn(from: start)
        }
        addHidden(host.view, of: host.controller, to: place(of: image).container)
        imageHosts[image.id] = host
        return host
    }

    /// Removes the views of the images other than some, which gives their room to other images.
    func removeImageHosts(except kept: Set<UInt32> = []) {
        let removed = imageHosts.filter { !kept.contains($0.key) }
        guard !removed.isEmpty else {
            return
        }
        for (id, host) in removed {
            imageHosts[id] = nil
            remove(host.view, of: host.controller)
        }
        idleQueue.imageViewLimit.giveRoom()
    }

    /// The hosting controllers of the SwiftUI views that renderers draw.
    private var hostingControllers: [UIViewController] {
        customHosts.values.compactMap(\.controller) + imageHosts.values.map(\.controller)
    }

    /// The view controller whose view holds this view.
    var nearestController: UIViewController? {
        sequence(first: self as UIResponder, next: \.next).lazy
            .compactMap { $0 as? UIViewController }.first
    }

    /// Moves the hosting controllers of the renderers' views to a parent.
    ///
    /// Each layout pass calls this as well, because UIKit does not tell a view that a view around it
    /// moved to another page of the same window.
    ///
    /// - Parameter parent: The new parent, or `nil` to leave the controllers without one.
    func setParentOfHostingControllers(_ parent: UIViewController?) {
        for controller in hostingControllers where controller.parent !== parent {
            if let parent {
                parent.addChild(controller)
                controller.didMove(toParent: parent)
            } else {
                controller.willMove(toParent: nil)
                controller.removeFromParent()
            }
        }
    }

    /// Adds the view of a renderer to a container and hides it until its place is known.
    ///
    /// UIKit supports a sheet or a cover only from a controller in the hierarchy of the page, so
    /// ``pageController`` becomes the parent while this view is in a window.
    ///
    /// - Parameters:
    ///   - view: The view to add.
    ///   - controller: The hosting controller of a SwiftUI view, or `nil` for a UIKit view.
    ///   - container: The view that holds it from now on.
    private func addHidden(
        _ view: UIView,
        of controller: UIViewController?,
        to container: UIView
    ) {
        view.isHidden = true
        if let controller, window != nil, let parent = pageController {
            parent.addChild(controller)
            container.addSubview(view)
            controller.didMove(toParent: parent)
        } else {
            container.addSubview(view)
        }
        cachedElements = nil
    }

    func remove(_ view: UIView, of controller: UIViewController?) {
        controller?.willMove(toParent: nil)
        view.removeFromSuperview()
        controller?.removeFromParent()
        cachedElements = nil
    }

    /// Makes the view of the nearest image that waits for one and lays it out hidden.
    ///
    /// The images with a view are always the nearest ones. So while the ``ImageViewLimit`` leaves the
    /// surface another view, the nearest image without one is the next to get it.
    ///
    /// - Returns: `false` if no image waits, or if one waits for room.
    private func makeNextImageHost() -> Bool {
        guard let layout, window != nil else {
            return false
        }
        let share = idleQueue.imageViewLimit.share(of: self)
        guard imageHosts.count < share else {
            waitsForImageRoom = share < ImageViewLimit.perSurface
            return false
        }
        let visible = shownRect()
        let area = nearArea(of: visible, in: layout)
        guard !area.isNull, !area.isEmpty else {
            return false
        }
        var nearest: (image: PlacedImage, distance: CGFloat)?
        for image in nearImages(in: area, of: layout) where imageHosts[image.id] == nil {
            let distance = distance(of: image, from: visible)
            if distance < nearest?.distance ?? .infinity {
                nearest = (image, distance)
            }
        }
        guard let image = nearest?.image else {
            return false
        }
        let scale = max(1, traitCollection.displayScale)
        let frame = Self.frame(of: image, in: layout, from: .zero, scale: scale)
        makeImageHost(for: image).layout(at: frame.size)
        setNeedsLayout()
        return true
    }

    /// Shows the card box of a built-in code block in place of a view that is not made yet.
    private func showPlaceholder(_ card: BlockBackground, of id: UInt64, in frame: CGRect) {
        let box: BackgroundLayer
        if let existing = placeholders[id] {
            box = existing
        } else {
            box = BackgroundLayer()
            box.fadeIn(from: fadeStart(of: .block(id)))
            backgroundContainer.addSublayer(box)
            placeholders[id] = box
        }
        let card = card.limitingCornerRadius(to: frame.size)
        if box.background != card {
            box.configure(card, traits: traitCollection)
        }
        if box.frame != frame {
            box.frame = frame
        }
    }

    /// Returns whether a layout pass can make and measure the view of a closed block on screen.
    ///
    /// The first block on screen in each main run loop turn gets its view, across all the surfaces
    /// that share the queue, so the blocks on screen get their views even while every turn runs
    /// long. After that, a block that shows no built-in text gets its view while the turn has run
    /// for less than ``viewsOnScreenLimit``. A block that still shows the built-in block gets its
    /// view only while the turn has time to spare.
    private func mayPrepare(_ block: PlacedCustomBlock) -> Bool {
        let limit = block.isShown ? Self.viewsOnScreenLimit : IdleQueue.turnLimit
        guard idleQueue.timeInTurn < limit || !idleQueue.hasStepOnScreenInTurn else {
            return false
        }
        idleQueue.recordStepOnScreen()
        return true
    }

    /// Returns whether the document shows a block's view and the surface has the view.
    private func showsView(of block: PlacedCustomBlock) -> Bool {
        block.isShown && customHosts[block.id]?.serial == block.serial
    }

    /// Returns the first closed block in the order of ``order(of:visible:)`` whose view waits to be
    /// made or measured before it shows, and whether the block is on screen.
    private func nearestWaitingBlock() -> (block: PlacedCustomBlock, isOnScreen: Bool)? {
        guard let layout, window != nil else {
            return nil
        }
        let visible = visibleRect()
        let area = nearArea(of: visible, in: layout)
        guard !area.isNull, !area.isEmpty else {
            return nil
        }
        let first = layout.customBlocks(in: area).filter {
            !$0.isLive && !showsView(of: $0) && needsWork($0)
        }.min {
            Self.order(of: $0, visible: visible) < Self.order(of: $1, visible: visible)
        }
        return first.map { ($0, Self.isOnScreen($0.frame, in: visible)) }
    }

    /// Returns the order in which blocks near the visible area get their views, lowest first.
    ///
    /// Blocks on screen that show no built-in text come first, because only a placeholder stands
    /// in for them. The other blocks follow, nearest first.
    private static func order(of block: PlacedCustomBlock, visible: CGRect) -> (Int, CGFloat) {
        let isFirst = block.isShown && isOnScreen(block.frame, in: visible)
        return (isFirst ? 0 : 1, distance(of: block.frame, from: visible))
    }

    /// Returns whether the reader sees any part of a frame, which a frame that only touches the
    /// visible area does not.
    private static func isOnScreen(_ frame: CGRect, in visible: CGRect) -> Bool {
        frame.maxY > visible.minY && frame.minY < visible.maxY
    }

    /// Returns how far in points a frame lies above or below the visible area, or 0 if it
    /// overlaps it.
    private static func distance(of frame: CGRect, from visible: CGRect) -> CGFloat {
        max(0, visible.minY - frame.maxY, frame.minY - visible.maxY)
    }

    /// Returns whether a block's view needs to be made, receive code or be measured.
    private func needsWork(_ block: PlacedCustomBlock) -> Bool {
        guard let host = customHosts[block.id], host.serial == block.serial else {
            return true
        }
        return needsCode(host, block) || block.needsHeight
    }

    /// Returns whether a block's UIKit view has not received the block's latest code.
    private func needsCode(_ host: CustomBlockHost, _ block: PlacedCustomBlock) -> Bool {
        guard case .uiKit = block.content else {
            return false
        }
        return host.receivedRevision != block.revision
    }

    /// Returns the host of a block's view after giving a UIKit view the block's latest code.
    private func preparedHost(for block: PlacedCustomBlock, in layout: DocumentLayout)
        -> CustomBlockHost
    {
        var blockHost = host(for: block)
        guard needsCode(blockHost, block) else {
            return blockHost
        }
        if !blockHost.appendCode(ofBlock: block.id, in: layout) {
            removeHost(of: block.id)
            blockHost = host(for: block)
            _ = blockHost.appendCode(ofBlock: block.id, in: layout)
        }
        blockHost.receivedRevision = block.revision
        return blockHost
    }

    /// Gives the SwiftUI views of renderers the environment of the view that shows the document.
    ///
    /// New views get it at once. The views that exist get it in the next layout pass that shows the
    /// document's latest layout, before that pass measures them. Until then, spare time neither
    /// makes nor measures a view.
    ///
    /// - Parameter environment: The environment that the views read.
    package func setRendererEnvironment(_ environment: EnvironmentValues) {
        rendererEnvironment = environment
        hasEnvironmentToShow = true
        setNeedsLayout()
    }

    /// Gives the SwiftUI views of renderers that exist the environment that
    /// ``setRendererEnvironment(_:)`` set last.
    func showRendererEnvironment() {
        guard hasEnvironmentToShow, let rendererEnvironment else {
            return
        }
        hasEnvironmentToShow = false
        for host in customHosts.values {
            host.setEnvironment(rendererEnvironment)
        }
        for host in imageHosts.values {
            host.setEnvironment(rendererEnvironment)
        }
    }

    /// Returns whether a selection can start at a point.
    ///
    /// A selection cannot start on a view that a renderer of the app draws, because that view
    /// has no text. A selection that started in the text can still grow over such a view. A long
    /// press on a link opens the link's menu instead, unless the link has none.
    package func interactionShouldBegin(
        _ interaction: UITextInteraction,
        at point: CGPoint
    ) -> Bool {
        let point = textTouch?.point(movedWithText: point) ?? point
        guard shownLink(at: point) == nil, reactingTaskBox(at: point) == nil else {
            return false
        }
        let images = imageHosts.values.filter { host in
            host.image.card.flatMap { cardViews[$0]?.frame.contains(point) } ?? true
        }
        return !(customHosts.values.map(\.view) + images.map(\.view)).contains { view in
            !view.isHidden && view.convert(view.bounds, to: self).contains(point)
        }
    }

    /// Returns the host of a block's view, which shows the block's current content.
    private func host(for block: PlacedCustomBlock) -> CustomBlockHost {
        if let host = customHosts[block.id], host.serial == block.serial {
            return host
        }
        removeHost(of: block.id)
        let host = CustomBlockHost(
            content: block.content,
            serial: block.serial,
            environment: rendererEnvironment
        )
        if let start = fadeStart(of: .block(block.id)) {
            host.view.layer.fadeIn(from: start)
        }
        addHidden(host.view, of: host.controller, to: cardContainer)
        customHosts[block.id] = host
        return host
    }

    func removeHost(of id: UInt64) {
        guard let host = customHosts.removeValue(forKey: id) else {
            return
        }
        remove(host.view, of: host.controller)
    }
}

extension MarkdownSurfaceView: IdleWork {
    package var isWaiting: Bool {
        (hasWaitingBlocks || hasWaitingImages) && window != nil && layout != nil
    }

    /// Whether the nearest waiting block is on screen and no view on screen has taken a step in
    /// this turn.
    package var isUrgent: Bool {
        guard isWaiting, !idleQueue.hasStepOnScreenInTurn else {
            return false
        }
        return nearestWaitingBlock()?.isOnScreen == true
    }

    /// Takes the next step for the view of the first waiting closed block in the order of
    /// ``order(of:visible:)``, or makes the view of the nearest waiting image when no block waits.
    ///
    /// A view takes one step in each turn. The queue makes the view, then measures it. If the
    /// document does not show the view yet, the queue next lays it out hidden at that height. The
    /// last step gives the document the height. A turn then pays for at most one of these costs of
    /// a new view, unless a layout pass in it also brings a view on screen up to date.
    ///
    /// The view takes no step while the views wait for the environment that
    /// ``setRendererEnvironment(_:)`` set last, so that no view is measured in the environment that it
    /// is about to lose.
    package func doNextPiece() {
        guard !hasEnvironmentToShow else {
            return
        }
        guard let layout, let (block, isOnScreen) = nearestWaitingBlock() else {
            hasWaitingBlocks = false
            hasWaitingImages = makeNextImageHost()
            return
        }
        if isOnScreen, !showsView(of: block) {
            idleQueue.recordStepOnScreen()
        }
        guard let host = customHosts[block.id], host.serial == block.serial else {
            _ = self.host(for: block)
            if block.isShown {
                setNeedsLayout()
            }
            return
        }
        guard let height = block.heightAhead else {
            layout.setHeightAhead(host.height(at: block.frame.width), ofCustomBlock: block.id)
            return
        }
        let scale = max(1, traitCollection.displayScale)
        let size = CGSize(width: block.frame.width, height: Self.round(height, scale: scale))
        if !block.isShown, host.layoutSize != size {
            host.layoutIfNeeded(at: size)
            return
        }
        layout.setHeights([block.id: height])
    }
}
