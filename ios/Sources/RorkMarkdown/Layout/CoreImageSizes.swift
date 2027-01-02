import CRorkMarkdown
import SwiftUI

/// What a document knows about the sizes of its pictures, by the addresses of their images.
///
/// It is `Sendable`, with its pointer `nonisolated(unsafe)`, because the core never changes sizes once
/// it creates them, and every call on them except the free call may run on any thread at the same
/// time as others. A document that learns another size gets new sizes, so a layout job goes on with
/// those that it started with.
final class CoreImageSizes: Sendable {
    private nonisolated(unsafe) let pointer: OpaquePointer

    private init(taking pointer: OpaquePointer) {
        self.pointer = pointer
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_image_sizes_free(&pointer)
    }

    /// Returns the size of the box of an image whose size the app does not know.
    ///
    /// - Parameters:
    ///   - image: The image.
    ///   - context: The room that the image has.
    ///   - sizes: What the document knows, or `nil` while it knows no size.
    /// - Returns: The size in points, or `nil` if the core failed.
    static func box(
        of image: MarkdownImage,
        in context: MarkdownImageContext,
        with sizes: CoreImageSizes?
    ) -> CGSize? {
        var source = image.source
        var room = context.room
        return source.withUTF8 { source in
            withExtendedLifetime(sizes) {
                var (width, height) = (0.0, 0.0)
                let status = rmd_image_sizes_box(
                    sizes?.pointer,
                    source.baseAddress,
                    source.count,
                    image.isAlone,
                    &room,
                    &width,
                    &height
                )
                return status == RMD_OK ? CGSize(width: width, height: height) : nil
            }
        }
    }

    /// Returns what a document knows once it learned the size of a picture.
    ///
    /// - Parameters:
    ///   - size: The size of the picture itself in points.
    ///   - source: The address of the image.
    ///   - sizes: What the document knew before, or `nil` if it knew no size.
    /// - Returns: The sizes, or `nil` if the picture tells nothing new.
    static func adding(
        _ size: CGSize,
        ofPictureAt source: String,
        to sizes: CoreImageSizes?
    ) -> CoreImageSizes? {
        var source = source
        return source.withUTF8 { source in
            withExtendedLifetime(sizes) {
                var pointer: OpaquePointer?
                _ = rmd_image_sizes_with_picture(
                    sizes?.pointer,
                    source.baseAddress,
                    source.count,
                    size.width,
                    size.height,
                    &pointer
                )
                return pointer.map(CoreImageSizes.init(taking:))
            }
        }
    }

    /// Returns the sizes of the pictures that a document still has, or `nil` if it has none of them
    /// or the core failed.
    func kept(in document: OpaquePointer?) -> CoreImageSizes? {
        withExtendedLifetime(self) {
            var kept: OpaquePointer?
            _ = rmd_image_sizes_in_document(pointer, document, &kept)
            return kept.map(CoreImageSizes.init(taking:))
        }
    }
}

extension MarkdownImageContext {
    /// Creates the context that an app gets for an image in the room that the core gives it.
    init(_ room: RmdImageRoom, dynamicTypeSize: DynamicTypeSize) {
        self.init(
            maximumWidth: room.is_in_cell ? room.cell_column_share : room.maximum_width,
            lineHeight: room.line_height,
            dynamicTypeSize: dynamicTypeSize
        )
        if room.is_in_cell {
            cell = Cell(largestWidth: room.maximum_width, pointSize: room.cell_point_size)
        }
    }

    /// The room as the core takes it, whose lengths are all at least a point.
    fileprivate var room: RmdImageRoom {
        RmdImageRoom(
            maximum_width: max(1, largestWidth),
            line_height: max(1, lineHeight),
            is_in_cell: cell != nil,
            cell_point_size: cell.map { max(1, $0.pointSize) } ?? 0,
            cell_column_share: cell == nil ? 0 : max(1, maximumWidth)
        )
    }
}
