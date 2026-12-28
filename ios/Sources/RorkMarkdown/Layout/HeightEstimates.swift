import CRorkMarkdown
import SwiftUI
import UIKit

extension DocumentLayout {
    /// The line heights and spacing of a style that estimates of block heights read.
    struct HeightEstimator: Equatable {
        private let body: TextMetrics
        private let table: TextMetrics
        private let code: TextMetrics

        /// The height in points that a box can have without making a line of letters higher.
        private let letterHeight: CGFloat

        private let dynamicTypeSize: DynamicTypeSize
        private let thematicBreakHeight: CGFloat

        init(_ style: LayoutStyle) {
            body = TextMetrics(
                pointSize: style.body.font.pointSize,
                lineHeight: style.body.font.lineHeight,
                paragraphSpacing: style.paragraphSpacing
            )
            table = TextMetrics(
                pointSize: style.tableText.font.pointSize,
                lineHeight: style.tableText.lineDistance,
                paragraphSpacing: style.table.cellPadding.top + style.table.cellPadding.bottom
            )
            code = TextMetrics(
                pointSize: style.code.font.pointSize,
                lineHeight: style.code.lineDistance,
                paragraphSpacing: 0
            )
            let font = style.body.font
            letterHeight = font.ascender.rounded(.down) + (-font.descender).rounded(.down)
            dynamicTypeSize = style.dynamicTypeSize
            thematicBreakHeight = style.thematicBreakHeight
        }

        /// Estimates the height of some elements of a block in the style.
        ///
        /// An image that shares its line with no text counts with the height of its box.
        ///
        /// - Parameters:
        ///   - plan: The elements of the block.
        ///   - elements: The indices of the elements in `plan` to estimate.
        ///   - width: The width of the document in points.
        ///   - imageRenderer: The renderer that gives the boxes of images their sizes, or `nil` when
        ///     images show their alternative text.
        /// - Returns: The height in points, rounded up, or 0 for no elements.
        func height(
            of plan: TextElements,
            elements: Range<Int>,
            width: CGFloat,
            imageRenderer: ImageRenderer?
        ) -> CGFloat {
            guard !elements.isEmpty else {
                return 0
            }
            if plan.rootKind == .thematicBreak {
                return thematicBreakHeight.rounded(.up)
            }
            let (halfEms, paragraphs, lineBreaks) = plan.textCounts(ofElements: elements)
            if plan.rootKind == .code {
                return TextCounts(halfEms: halfEms, lines: max(1, paragraphs), paragraphs: 0)
                    .estimatedHeight(in: code, width: .infinity)
            }
            let images = imageRenderer.map {
                imageHeight(of: plan.elementsWithImages(in: elements), width: width, renderer: $0)
            }
            return TextCounts(
                halfEms: halfEms,
                lines: max(1, paragraphs + lineBreaks),
                paragraphs: paragraphs
            )
            .estimatedHeight(
                in: plan.rootKind == .table ? table : body,
                width: width,
                imageHeight: images ?? 0
            )
        }

        /// Returns how much higher than a line of text the images are that share their lines with no
        /// text.
        private func imageHeight(
            of elements: [TextElement],
            width: CGFloat,
            renderer: ImageRenderer
        ) -> CGFloat {
            let context = MarkdownImageContext(
                maximumWidth: max(1, width),
                lineHeight: letterHeight,
                dynamicTypeSize: dynamicTypeSize
            )
            var height: CGFloat = 0
            for element in elements {
                let records = element.records
                for index in records.indices
                where records[index].kind == .paragraph || records[index].kind == .heading {
                    let images = ParagraphImages(under: index, in: records)
                    for image in images.withoutText {
                        let box = renderer.size(of: image, in: context)
                        height += max(0, (box?.height ?? 0) - body.lineHeight)
                    }
                }
            }
            return height
        }
    }

    /// The estimated heights of a block's elements, summed from the first element.
    ///
    /// The estimated places of elements without a layout follow these sums. The sums hold for one
    /// width and one estimator. After a change to the block's elements, the entry discards the sums
    /// from the first changed element, and ``sum(_:width:estimator:imageRenderer:)`` adds them
    /// again.
    struct EstimatedElementHeights {
        private var width: CGFloat?
        private var estimator: HeightEstimator?
        private var sums: [CGFloat] = [0]

        /// The sum of the estimated heights of the elements before an element.
        ///
        /// Read it only after ``sum(_:width:estimator:imageRenderer:)`` for the block's current
        /// elements. The number of elements stands for the sum of all of them.
        subscript(element: Int) -> CGFloat {
            sums[element]
        }

        /// Sums the estimated heights of the elements that have no sum yet.
        ///
        /// If the width or the estimator differs from that of the sums, every element gets a new
        /// sum. If every element already has a sum, the call writes nothing. A copy of the entry
        /// that shares the sums then does not make them copy their storage.
        ///
        /// - Parameters:
        ///   - plan: The block's current elements.
        ///   - width: The width of the document in points.
        ///   - estimator: The estimator of the block's style.
        ///   - imageRenderer: The renderer of the document's images. After it changes, the entry
        ///     discards the sums.
        mutating func sum(
            _ plan: TextElements,
            width: CGFloat,
            estimator: HeightEstimator,
            imageRenderer: ImageRenderer?
        ) {
            if self.width != width || self.estimator != estimator {
                self.width = width
                self.estimator = estimator
                sums.removeSubrange(1...)
            }
            guard sums.count <= plan.count else {
                return
            }
            for element in (sums.count - 1)..<plan.count {
                let height = estimator.height(
                    of: plan,
                    elements: element..<(element + 1),
                    width: width,
                    imageRenderer: imageRenderer
                )
                sums.append(sums[element] + height)
            }
        }

        /// Discards the sums that include an element or any element after it.
        mutating func discard(from element: Int) {
            sums.removeSubrange(min(element + 1, sums.count)...)
        }
    }
}

/// The counts of a document's text that estimate its height before it is laid out.
///
/// Each character counts as it counts in the width that the core gives each segment.
package struct TextCounts: Equatable {
    /// The width of the text in half ems.
    ///
    /// A character that is East Asian Wide or Fullwidth counts as two, and every other character,
    /// line breaks included, as one.
    package var halfEms = 0

    /// The number of lines that hold text, ended by a line feed, a carriage return or both.
    ///
    /// A line of spaces holds no text.
    package var lines = 0

    /// The number of runs of lines between blank lines.
    package var paragraphs = 0

    /// Creates the counts of blocks, where each paragraph and each line break starts a line.
    init(halfEms: Int, lines: Int, paragraphs: Int) {
        self.halfEms = halfEms
        self.lines = lines
        self.paragraphs = paragraphs
    }

    /// Counts the text of a document whose blocks are not known yet.
    ///
    /// The count reads the Markdown source, so it also counts the syntax that segments leave out,
    /// such as the `*` around emphasis. The core reads the text eight bytes at a time, so the count
    /// is fastest when lines are long and in ASCII. If the core fails, every count is 0.
    ///
    /// - Parameter text: The text to count.
    package init(of text: String) {
        var text = text
        var counts = RmdTextCounts()
        _ = text.withUTF8 { rmd_text_counts($0.baseAddress, $0.count, &counts) }
        halfEms = counts.half_ems
        lines = counts.lines
        paragraphs = counts.paragraphs
    }

    /// Estimates the height of the text in points when it wraps at a width.
    ///
    /// - Parameters:
    ///   - metrics: The measures of the text's style.
    ///   - width: The width in points. An infinite width estimates the text as if no line wraps.
    ///   - imageHeight: The height in points that the images in the text take beyond their lines.
    /// - Returns: The height rounded up to a whole point, or 0 if the core fails.
    func estimatedHeight(
        in metrics: TextMetrics,
        width: CGFloat,
        imageHeight: CGFloat = 0
    ) -> CGFloat {
        let counts = RmdTextCounts(half_ems: halfEms, lines: lines, paragraphs: paragraphs)
        let metrics = RmdTextMetrics(
            point_size: metrics.pointSize,
            line_height: metrics.lineHeight,
            paragraph_spacing: metrics.paragraphSpacing,
            block_spacing: metrics.blockSpacing
        )
        var height = 0.0
        _ = rmd_estimated_height(metrics, counts, width, imageHeight, &height)
        return height
    }
}

/// The measures of a style that estimate the height of its text, in points.
struct TextMetrics: Equatable {
    /// The point size of the text's font.
    var pointSize: CGFloat

    /// The distance between the tops of two lines.
    var lineHeight: CGFloat

    /// The space that each paragraph or table row adds to its lines.
    var paragraphSpacing: CGFloat

    /// The space that each paragraph after the first one adds, which is 0 for a parsed block.
    var blockSpacing: CGFloat = 0
}
