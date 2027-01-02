import UIKit

/// Limits how many views of images the surfaces that share an ``IdleQueue`` have and make.
///
/// The text decides how many images a screen has, because a picture can be as small as a point, and
/// each of them has a hosting view that takes time and memory. An image past a limit keeps its empty
/// box. It gets a view once there is room, the images on the screen first and then the nearest ones of
/// each surface.
///
/// The surfaces share the limits, because a list can show many texts at once. A surface without a
/// window does not count, because UIKit does not lay it out. It keeps its views until it comes back.
@MainActor
final class ImageViewLimit {
    /// How many views the layout passes in one frame make at most.
    ///
    /// The other images wait for the queue. In a list that scrolled to 40 badges, their views took 28
    /// ms of the frame that showed them first, and those of 120 badges twice as long (iOS 27.2
    /// simulator, 2027-01-02).
    static let perFrame = 40

    /// How many views the surfaces in windows have at most.
    ///
    /// A view of a small picture took about 65 KB (iOS 27.2 simulator, 2027-01-02), and 78 badges
    /// filled the screen of a phone.
    static let total = 800

    /// How many views one surface has at most, so that a text with many images leaves room for the
    /// images of the others.
    static let perSurface = total / 2

    /// The surfaces that have views or wait for room.
    private let surfaces = NSHashTable<MarkdownSurfaceView>.weakObjects()

    /// When the frame started in which a layout pass last made a view, and how many views the passes
    /// made in it.
    private var made: (frame: CFTimeInterval, count: Int) = (0, 0)

    /// Returns how many views a surface can have beside those of the other surfaces in windows, and
    /// counts its views from now on.
    ///
    /// The images that the reader sees come first. If views off the screen take their room, the
    /// surfaces that have them are laid out again. They then have a smaller share and give up the
    /// views that are farthest away. Until that layout, there can be more views than ``total``.
    ///
    /// The images of a hidden surface are off the screen, such as those in a cell that a list keeps for
    /// another row.
    func share(of surface: MarkdownSurfaceView) -> Int {
        surfaces.add(surface)
        var room = Self.total
        var roomOnScreen = Self.total
        var surfacesOffScreen: [MarkdownSurfaceView] = []
        for other in surfaces.allObjects where other !== surface && other.window != nil {
            let count = other.imageHosts.count
            room -= count
            let countOnScreen = other.isInHiddenView ? 0 : min(count, other.imagesInSight)
            roomOnScreen -= countOnScreen
            if count > countOnScreen {
                surfacesOffScreen.append(other)
            }
        }
        let share = min(surface.imagesInSight, roomOnScreen)
        if share > room {
            for other in surfacesOffScreen {
                other.setNeedsLayout()
            }
        }
        return max(0, min(Self.perSurface, max(share, room)))
    }

    /// Counts a view that a layout pass wants to make.
    ///
    /// - Parameter frame: The queue's ``IdleQueue/currentFrame``.
    /// - Returns: Whether the pass may make the view.
    func takesView(in frame: CFTimeInterval) -> Bool {
        let count = made.frame == frame ? made.count : 0
        guard count < Self.perFrame else {
            return false
        }
        made = (frame, count + 1)
        return true
    }

    /// Lays out the surfaces again that wait for room, after another one removed views, left its window
    /// or scrolled its images off the screen.
    func giveRoom() {
        for surface in surfaces.allObjects where surface.waitsForImageRoom {
            surface.setNeedsLayout()
        }
    }
}
