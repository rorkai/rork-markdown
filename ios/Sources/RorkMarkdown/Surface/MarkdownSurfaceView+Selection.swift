package import UIKit

/// How the view selects text and finds the link under a finger.
extension MarkdownSurfaceView {
    /// Remembers the current texts of the fragments that hold the two ends of the selection.
    func holdSelectedFragmentTexts() {
        guard let selection, let start = layout?.fragmentText(at: selection.start),
            let end = layout?.fragmentText(at: selection.end)
        else {
            selectedFragmentTexts = nil
            return
        }
        selectedFragmentTexts = (start, end)
    }

    /// Returns whether the text before both ends of the selection is the text that the selection
    /// last matched.
    func selectionKeepsItsText() -> Bool {
        guard let selection, let layout, let texts = selectedFragmentTexts else {
            return false
        }
        return layout.hasSameText(before: selection.start, as: texts.start)
            && layout.hasSameText(before: selection.end, as: texts.end)
    }

    /// Returns the part of the view where it highlights selected text, which is the part that the
    /// reader sees with half its height above and below it.
    func selectionAreaNearScreen() -> CGRect {
        let visible = shownRect()
        return visible.insetBy(dx: 0, dy: -visible.height / 2)
    }

    /// Returns whether the reader has selected text in one of the scroll view's Markdown views.
    func hasSelection(in scrollView: UIScrollView) -> Bool {
        Self.selectingView?.scrollView === scrollView
    }

    @objc func didTap(_ recognizer: UITapGestureRecognizer) {
        if let touchedTask {
            self.touchedTask = nil
            taskResponder?.perform(touchedTask)
            stopWaitingForSecondTap()
        } else if let link = link(at: recognizer.location(in: self)) {
            onOpenLink?(link.destination)
        }
    }

    /// Ends the gestures that select text and still wait for a second tap.
    ///
    /// UIKit gives ``tap`` no new touch before they end. A tap on the next box within about a third of
    /// a second would do nothing (iOS 27.2, 2026-12-26).
    private func stopWaitingForSecondTap() {
        for gesture in textInteraction?.gesturesForFailureRequirements ?? [] where gesture.isEnabled
        {
            gesture.isEnabled = false
            gesture.isEnabled = true
        }
    }

    /// Returns whether a touch at a point is for a link or the box of a task and not for the text.
    func reactsToTouch(at point: CGPoint) -> Bool {
        link(at: point) != nil || reactingTaskBox(at: point) != nil
    }

    /// Returns the link that the reader sees at a point of the view.
    ///
    /// - Parameter point: The point in the view's coordinates.
    /// - Returns: The link whose text the reader sees at the point, or `nil` if there is none.
    package func link(at point: CGPoint) -> PlacedLink? {
        layout?.link(at: point, scrolledBy: cardOffsets)
    }

    /// Returns the link that the reader sees at a point, with the rectangles that its text covers
    /// in the visible part of the view, or `nil` if there is no link that can have a menu.
    func shownLink(at point: CGPoint) -> VisibleLink? {
        guard let placed = link(at: point) else {
            return nil
        }
        return VisibleLink(
            destination: placed.destination,
            frames: visibleFrames(of: areas(of: placed.link.frames, in: placed.fragment))
        )
    }

    /// Returns the text of a fragment with its places in the source, or `nil` while a new style
    /// waits for the layout.
    func sourceMappedText(of fragment: PlacedFragment, in layout: DocumentLayout)
        -> SourceMappedText?
    {
        if let known = sourceMappedTexts[fragment.id], known.layout === fragment.layout {
            return known.text
        }
        guard let (shown, ranges) = layout.locatedRecords(of: fragment),
            let root = shown.records.first
        else {
            return nil
        }
        let text = SourceMappedText(fragment.layout.text, of: shown, ranges: ranges)
        sourceMappedTexts[fragment.id] = LocatedText(
            layout: fragment.layout,
            text: text,
            source: Int(root.start)..<Int(max(root.start, root.end))
        )
        return text
    }

    func updateTextInteraction() {
        if allowsTextSelection {
            if window != nil, !waitsToAddTextInteraction {
                addTextInteraction()
            }
        } else {
            if let textInteraction {
                removeInteraction(textInteraction)
            }
            textInteraction = nil
            textTouch.map(removeGestureRecognizer)
            textTouch = nil
            isInTextInteraction = false
            clearSelection()
            if isFirstResponder {
                _ = resignFirstResponder()
            }
        }
    }

    /// Adds the text interaction at the next frame, after the view joins a window.
    ///
    /// Creating the interaction and its gesture recognizers took about a millisecond on an
    /// iPhone 17 Pro with iOS 27.0.1 (2026-12-15), and the frame that adds a new view has the
    /// most work. The reader cannot select text before the view is on screen. A view that is
    /// already on screen adds the interaction at once when selection turns on.
    func addTextInteractionAtNextFrame() {
        guard allowsTextSelection, textInteraction == nil, !waitsToAddTextInteraction,
            window != nil
        else {
            return
        }
        waitsToAddTextInteraction = true
        let nextFrame = layout?.nextFrame ?? { NextFrame.main.schedule($0) }
        nextFrame { [weak self] in
            guard let self else {
                return
            }
            waitsToAddTextInteraction = false
            if allowsTextSelection, window != nil {
                addTextInteraction()
            }
        }
    }

    private func addTextInteraction() {
        guard textInteraction == nil else {
            return
        }
        let interaction = UITextInteraction(for: .nonEditable)
        interaction.textInput = self
        interaction.delegate = self
        addInteraction(interaction)
        textInteraction = interaction
        let textTouch = TextTouch(self)
        addGestureRecognizer(textTouch)
        self.textTouch = textTouch
    }
}
