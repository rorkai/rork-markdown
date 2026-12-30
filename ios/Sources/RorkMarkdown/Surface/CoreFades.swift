import CRorkMarkdown
import QuartzCore

/// How the content that a document gained fades in for one view.
///
/// The core decides what is new, when each word starts and which part of a fragment fades. It has
/// no clock, so the view passes the time.
@MainActor
final class CoreFades {
    /// The time in seconds that a word takes to fade in.
    nonisolated static let duration: CFTimeInterval = RMD_FADE_DURATION

    private var fades: OpaquePointer?

    /// The time at which the last word has faded in, or `nil` when no word fades in.
    private(set) var end: CFTimeInterval?

    init() {
        _ = rmd_fades_create(&fades)
    }

    isolated deinit {
        _ = rmd_fades_free(&fades)
    }

    /// Finds the content that the document gained since the last call, and schedules its fade.
    ///
    /// - Parameters:
    ///   - layout: The document that the view shows.
    ///   - heights: The part of the document that the view draws, or an empty range when it shows
    ///     nothing.
    ///   - now: The time at which the view shows the update.
    /// - Returns: Whether what still faded in shows at once now, because the document has another
    ///   text.
    func update(
        _ layout: DocumentLayout,
        in heights: Range<CGFloat>,
        at now: CFTimeInterval
    ) -> Bool {
        var update = RmdFadesUpdate(end: -.infinity, is_replaced: false)
        layout.ask {
            rmd_fades_update(fades, $0, heights.lowerBound, heights.upperBound, now, &update)
        }
        end = update.end.isFinite ? update.end : nil
        return update.is_replaced
    }

    /// Forgets what the view has shown, so that nothing fades in when it shows the document again.
    func forget() {
        end = nil
        _ = rmd_fades_forget(fades)
    }

    /// Returns when a part of a document that the view starts to show fades in as a whole, or `nil`
    /// when it shows at once.
    func start(
        of part: FadingPart,
        in layout: DocumentLayout,
        now: CFTimeInterval
    ) -> CFTimeInterval? {
        guard let end, end > now else {
            return nil
        }
        let (kind, id) =
            switch part {
            case .block(let id): (RMD_FADING_BLOCK, id)
            case .formula(let start): (RMD_FADING_FORMULA, UInt64(start))
            case .image(let start): (RMD_FADING_IMAGE, UInt64(start))
            }
        var start = -CFTimeInterval.infinity
        layout.ask { rmd_fades_start(fades, $0, kind, id, now, &start) }
        return start.isFinite ? start : nil
    }

    /// Finds the parts of a fragment that fade in.
    ///
    /// - Parameters:
    ///   - fragment: The fragment.
    ///   - layout: The document of the fragment.
    ///   - heights: The part of the document whose lines the view draws.
    ///   - now: The current time.
    /// - Returns: The parts in the coordinates of the fragment.
    func areas(
        of fragment: LayoutFragmentID,
        in layout: DocumentLayout,
        near heights: Range<CGFloat>,
        now: CFTimeInterval
    ) -> FadingAreas {
        guard let end, end > now else {
            return FadingAreas()
        }
        var found = [RmdFadeArea](repeating: RmdFadeArea(), count: 16)
        var count = 0
        var rest = -CFTimeInterval.infinity
        func read() {
            layout.ask {
                rmd_fades_areas(
                    fades,
                    $0,
                    RmdFragmentId(fragment),
                    heights.lowerBound,
                    heights.upperBound,
                    now,
                    &found,
                    found.count,
                    &rest,
                    &count
                )
            }
        }
        read()
        if count > found.count {
            found = [RmdFadeArea](repeating: RmdFadeArea(), count: count)
            read()
        }
        return FadingAreas(
            areas: found.prefix(count).map(FadeArea.init),
            rest: rest.isFinite ? rest : nil
        )
    }
}

/// A part of a document that fades in as a whole.
enum FadingPart {
    /// The card, the background or the app's view of a block, by the block's id.
    case block(UInt64)

    /// A formula with a card of its own, by the offset in the source where it starts.
    case formula(Int)

    /// An image, by the offset in the source where it starts.
    case image(Int)
}

extension FadeArea {
    init(_ area: RmdFadeArea) {
        self.init(
            frame: CGRect(
                x: area.left,
                y: area.top,
                width: area.right - area.left,
                height: area.bottom - area.top
            ),
            start: area.start
        )
    }
}
