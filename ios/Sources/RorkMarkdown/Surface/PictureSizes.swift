import CoreGraphics

/// The sizes that the views of a document's images told for their pictures.
///
/// Several images can have the same address, and their views can show pictures of different shapes,
/// each of which changes the boxes of all of them. A box that changes can also bring a view back on
/// screen or take it away, and a new view of an image tells its sizes from the start again. So a
/// size counts only if no earlier view of the same image told it. Without that, two views could
/// change the boxes of each other without end, and a small preview would shrink the box each time
/// the image comes back.
struct PictureSizes {
    /// What the document knows, or `nil` while no view told a size.
    ///
    /// A size that tells something new puts another object here.
    private(set) var known: CoreImageSizes?

    /// How many times the document had started over with another text when it last forgot pictures.
    var resets: UInt64 = 0

    /// The sizes that the views of each image told for its latest address, with the latest one last,
    /// by the ``PlacedImage/id`` of the image.
    private var told: [UInt32: (source: String, sizes: [CGSize])] = [:]

    /// The addresses whose pictures told something new since ``takeChangedSources()`` last ran.
    ///
    /// They are UTF-8, because the core tells addresses apart that are equal as strings of Swift.
    private var changedSources: Set<[UInt8]> = []

    /// Returns the addresses whose images need other boxes since the last call, in UTF-8.
    mutating func takeChangedSources() -> Set<[UInt8]> {
        defer { changedSources = [] }
        return changedSources
    }

    /// Takes the size that the view of an image told, unless it is not positive and finite.
    ///
    /// - Parameters:
    ///   - size: The size of the picture itself in points.
    ///   - image: The image.
    ///   - repeats: Whether the view may still tell what an earlier view of the image told. It is
    ///     `true` for a new view and becomes `false` once the view tells the latest of these sizes or
    ///     one that is new.
    mutating func take(_ size: CGSize, of image: PlacedImage, repeats: inout Bool) {
        guard size.width.isFinite, size.height.isFinite, size.width > 0, size.height > 0 else {
            return
        }
        let source = image.image.source
        let earlier = told[image.id].flatMap { $0.source == source ? $0.sizes : nil }
        var sizes = earlier ?? []
        if repeats, sizes.contains(size) {
            repeats = size != sizes.last
            return
        }
        repeats = false
        sizes.removeAll { $0 == size }
        sizes.append(size)
        told[image.id] = (source, sizes)
        if let sizes = CoreImageSizes.adding(size, ofPictureAt: source, to: known) {
            known = sizes
            changedSources.insert(Array(source.utf8))
        }
    }

    /// Forgets the pictures that a document no longer has, because another text took the place of the
    /// earlier one.
    ///
    /// The ids of its images name other ones from then on.
    mutating func forgetEarlierText(of document: OpaquePointer?) {
        told = [:]
        known = known?.kept(in: document)
    }
}
