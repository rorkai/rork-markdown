import UIKit

/// How new text fades in.
extension MarkdownSurfaceView {
    /// Finds the content that the document gained since the last pass, and schedules its fade.
    ///
    /// The first pass that shows the document only notes where its text ends, because nothing in it
    /// is new to the reader. Content that arrives outside the area does not fade in either.
    ///
    /// - Parameters:
    ///   - layout: The document that the view shows.
    ///   - area: The part of the document that the view draws.
    func updateFades(of layout: DocumentLayout, in area: CGRect) {
        guard fadesNewContent else {
            return
        }
        let version = (layout.revision, layout.resets)
        if let fadesVersion {
            guard fadesVersion != version else {
                return
            }
            if fadesVersion.resets != version.1 {
                removeFades()
            }
        }
        fadesVersion = version
        if fades.update(layout, in: area.minY..<area.maxY, at: currentTime()) {
            showFadingContent()
        }
        removeEndedFades()
        waitForFadeEnd()
    }

    /// Removes the masks once the last word has faded in, however many updates come until then.
    ///
    /// The timer is only ever added to the main run loop, so it fires on the main actor.
    private func waitForFadeEnd() {
        let now = currentTime()
        guard fadeEndTimer == nil, let end = fades.end, end > now else {
            return
        }
        let timer = Timer(timeInterval: end - now, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.fadeEndTimer = nil
                self?.removeEndedFades()
                self?.waitForFadeEnd()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        fadeEndTimer = timer
    }

    /// Removes the masks of the layers whose content has faded in.
    ///
    /// A layer with a mask draws off screen first, so masks that stay would slow a scroll down.
    private func removeEndedFades() {
        let now = currentTime()
        for tile in tiles.values {
            tile.removeEndedFade(at: now)
        }
    }

    /// Shows everything that still fades in, and forgets what the view has shown.
    func removeFades() {
        fades.forget()
        fadesVersion = nil
        showFadingContent()
    }

    /// Shows everything that still fades in.
    private func showFadingContent() {
        for tile in tiles.values {
            tile.removeFade()
        }
        for card in cardViews.values {
            card.fadeStart = nil
        }
        let views = imageHosts.values.map(\.view) + customHosts.values.map(\.view)
        let boxes = Array(backgrounds.values) + Array(placeholders.values)
        for layer in views.map(\.layer) + boxes {
            layer.fadeIn(from: nil)
        }
    }

    /// Returns when a part of the document that the view starts to show fades in, or `nil` when it
    /// shows at once.
    func fadeStart(of part: FadingPart) -> CFTimeInterval? {
        layout.flatMap { fades.start(of: part, in: $0, now: currentTime()) }
    }

    /// Returns the areas of a fragment that fade in, in the coordinates of the fragment.
    ///
    /// The areas cover the lines of every tile that reaches into the drawn part of the document.
    func fadingAreas(
        of fragment: PlacedFragment,
        in layout: DocumentLayout,
        near area: CGRect
    ) -> FadingAreas {
        let heights = area.insetBy(dx: 0, dy: -DocumentLayout.maximumTileHeight)
        return fades.areas(
            of: fragment.id,
            in: layout,
            near: heights.minY..<heights.maxY,
            now: currentTime()
        )
    }

    /// Returns the whole pixel on which tiles, backgrounds and cards place a height of a document.
    ///
    /// The method rounds ``DocumentLayout/pixelOrigin`` and the height's distance from it, each
    /// half up, and adds them. When the origin moves with the text, every height moves by the same
    /// number of pixels.
    ///
    /// - Parameters:
    ///   - height: The distance in points from the document's top.
    ///   - layout: The document whose origin the pixels follow.
    ///   - scale: The number of pixels in a point.
    /// - Returns: The distance in points from the document's top to that pixel.
    static func pixelAligned(_ height: CGFloat, in layout: DocumentLayout, scale: CGFloat)
        -> CGFloat
    {
        let origin = (layout.pixelOrigin * scale + 0.5).rounded(.down)
        return (origin + ((height - layout.pixelOrigin) * scale + 0.5).rounded(.down)) / scale
    }
}
