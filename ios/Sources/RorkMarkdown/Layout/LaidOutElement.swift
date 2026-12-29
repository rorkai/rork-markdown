/// An element of a document with its layout, which the core keeps for as long as anything shows it.
final class LaidOutElement {
    /// The records and the text that ``layout`` shows.
    let element: TextElement

    let layout: any LayoutFragment

    /// Runs of the lines of ``layout``, each at most ``DocumentLayout/maximumTileHeight`` tall.
    ///
    /// A line that is taller has a run of its own. A table row has a single run whatever its
    /// height, because the lines of its cells lie side by side.
    let lineRuns: [Range<Int>]

    init(_ element: TextElement, layout: any LayoutFragment, lineRuns: [Range<Int>]) {
        self.element = element
        self.layout = layout
        self.lineRuns = lineRuns
    }

    /// Returns the element that the core keeps under a pointer.
    static func at(_ pointer: UnsafeMutableRawPointer) -> LaidOutElement {
        Unmanaged<LaidOutElement>.fromOpaque(pointer).takeUnretainedValue()
    }

    /// About how many bytes of memory the element and its layout keep.
    var retainedBytes: Int { element.retainedBytes + layout.retainedBytes }
}
