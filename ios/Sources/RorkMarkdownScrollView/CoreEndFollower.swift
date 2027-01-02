import CRorkMarkdown
import QuartzCore

/// Decides whether the reader of a scroll view follows the end of its content, and how the content
/// moves there.
///
/// The core holds the rules, which are the same on every platform. The scroll view tells it what
/// happens and asks it in each frame how far to scroll.
@MainActor
final class CoreEndFollower {
    /// Something that happens in the scroll view.
    enum Event {
        /// A finger holds the content, or no finger holds it anymore.
        case touched, letGo

        /// The reader or the app scrolled down by a distance, or up by a negative one.
        case scrolled(CGFloat)

        /// The scroll view moved on by itself, as after a drag or in a scroll that the app animates.
        case flung(CGFloat)

        /// A text grew or a new item shows a text that is still open, or such a text is finished.
        case textGrew, textFinished

        /// The reader selected text, or no text is selected anymore.
        case textSelected, selectionEnded

        /// The reader opened a row that stays in place, and what it shows takes the end off the screen.
        case rowOpened

        /// The app scrolls to the end, which the reader follows from then on.
        case sentToEnd

        /// Other documents took the place of the ones that the reader saw.
        case documentReplaced

        /// The scroll view got another size.
        case resized
    }

    /// How far the end of the content is below what the scroll view shows.
    struct Distance: Equatable {
        var height: CGFloat = 0

        /// How much of the height the scroll view can scroll now, which is less while a row below opens.
        var reachableHeight: CGFloat = 0

        /// Whether the height holds no estimates.
        var isExact = false
    }

    /// The shortest length in points by which the follower moves the content.
    let pixel: CGFloat

    private var follower: OpaquePointer?

    /// Creates a follower for a scroll view that nobody has seen yet.
    ///
    /// - Parameter pixel: The shortest length in points by which the scroll view can scroll.
    init(pixel: CGFloat) {
        self.pixel = pixel
        _ = rmd_end_follower_create(pixel, &follower)
    }

    isolated deinit {
        _ = rmd_end_follower_free(&follower)
    }

    /// Whether the content glides to the end or goes there at once.
    var glides = true {
        didSet {
            if glides != oldValue {
                _ = rmd_end_follower_set_glides(follower, glides)
            }
        }
    }

    /// Whether the reader is at the end again in a view of another size.
    var followsEnd: Bool {
        var followsEnd = false
        _ = rmd_end_follower_follows_end(follower, &followsEnd)
        return followsEnd
    }

    /// Whether other content than text moves the reader with the end too, because a text still grows
    /// or has grown since the last touch.
    var followsOtherContent: Bool {
        var followsOtherContent = false
        _ = rmd_end_follower_follows_other_content(follower, &followsOtherContent)
        return followsOtherContent
    }

    /// Whether the reader stays at the end while rows take other heights in the same frame, as after a
    /// step to an end that was not exact.
    var staysAtEnd: Bool {
        var staysAtEnd = false
        _ = rmd_end_follower_stays_at_end(follower, &staysAtEnd)
        return staysAtEnd
    }

    /// Whether the content still moves, or a text grew since the latest step.
    var needsFrame: Bool {
        var needsFrame = false
        _ = rmd_end_follower_needs_frame(follower, &needsFrame)
        return needsFrame
    }

    func handle(_ event: Event) {
        let (event, distance): (Int32, CGFloat) =
            switch event {
            case .touched: (RMD_SCROLL_EVENT_TOUCHED, 0)
            case .letGo: (RMD_SCROLL_EVENT_LET_GO, 0)
            case .scrolled(let distance): (RMD_SCROLL_EVENT_SCROLLED, distance)
            case .flung(let distance): (RMD_SCROLL_EVENT_FLUNG, distance)
            case .textGrew: (RMD_SCROLL_EVENT_TEXT_GREW, 0)
            case .textFinished: (RMD_SCROLL_EVENT_TEXT_FINISHED, 0)
            case .textSelected: (RMD_SCROLL_EVENT_TEXT_SELECTED, 0)
            case .selectionEnded: (RMD_SCROLL_EVENT_SELECTION_ENDED, 0)
            case .rowOpened: (RMD_SCROLL_EVENT_ROW_OPENED, 0)
            case .sentToEnd: (RMD_SCROLL_EVENT_SENT_TO_END, 0)
            case .documentReplaced: (RMD_SCROLL_EVENT_DOCUMENT_REPLACED, 0)
            case .resized: (RMD_SCROLL_EVENT_RESIZED, 0)
            }
        _ = rmd_end_follower_handle(follower, RmdScrollEvent(event), distance)
    }

    /// Takes the reader to the end in the next step.
    func returnToEnd() {
        _ = rmd_end_follower_return_to_end(follower)
    }

    /// Returns how far to scroll in this frame on the way to an item that the app scrolls to.
    ///
    /// - Parameters:
    ///   - distance: How far down the item is in this frame, or a negative distance up.
    ///   - height: The height of the part of the scroll view that no bar covers.
    ///   - seconds: The time since the frame of the call before.
    /// - Returns: A whole number of pixels, which is never more than the distance.
    func step(
        toItemAt distance: CGFloat,
        height: CGFloat,
        seconds: CFTimeInterval
    ) -> CGFloat {
        var step = 0.0
        _ = rmd_end_follower_step_to_item(follower, distance, height, seconds, &step)
        return step
    }

    /// Returns how far to scroll down in this frame.
    ///
    /// - Parameters:
    ///   - end: The distance to the end in this frame.
    ///   - height: The height of the part of the scroll view that no bar covers.
    ///   - seconds: The time since the frame of the call before.
    /// - Returns: A whole number of pixels, which can be more than is left to an end that is not exact.
    func step(to end: Distance, height: CGFloat, seconds: CFTimeInterval) -> CGFloat {
        let end = RmdEndDistance(
            height: end.height,
            reachable_height: end.reachableHeight,
            is_exact: end.isExact
        )
        var distance = 0.0
        _ = rmd_end_follower_step(follower, end, height, seconds, &distance)
        return distance
    }
}
