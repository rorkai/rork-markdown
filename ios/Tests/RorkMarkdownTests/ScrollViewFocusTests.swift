import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@_spi(UIKit) @testable import RorkMarkdownScrollView

/// The tests are part of a suite that runs one test at a time, because the others there would see a
/// text field with the focus in any window.
extension TextTouchTests {
    @MainActor
    struct ScrollViewFocusTests {
        @Test(
            "A text field with the focus moves above the keyboard with it",
            arguments: Keyboard.allCases
        )
        func fieldStaysAboveTheKeyboard(keyboard: Keyboard) async throws {
            let (screen, field) = try await list(scrolledPastField: -560)
            #expect(abs(try screen.endOfField - 600) < 1)
            screen.startAnimation { keyboard.cover(336, of: screen) }
            #expect(abs(try screen.endOfField - (640 - 336 - 8)) < 1)
            #expect(abs(screen.list.offsetAtStart - screen.list.contentOffset.y + 304) < 1)
            await screen.endAnimations()

            field.height = 90
            screen.window.layoutIfNeeded()
            #expect(!screen.list.layout.isAnimating)
            await screen.settle()
            #expect(abs(try screen.endOfField - (640 - 336 - 8)) < 1)

            let offset = screen.list.contentOffset.y
            await screen.animate { keyboard.cover(-336, of: screen) }
            #expect(screen.list.contentOffset.y == offset)
        }

        @Test("A text field that the reader scrolled away from stays there when a keyboard moves")
        func keyboardLeavesAFieldOffTheScreen() async throws {
            let (screen, field) = try await list(scrolledPastField: 700)
            let offset = screen.list.contentOffset.y
            await screen.animate { Keyboard.inset.cover(336, of: screen) }
            #expect(screen.list.contentOffset.y == offset)
            #expect(field.superview?.isHidden == false)
        }

        @Test(
            "The line with the caret stays above the keyboard if the text field is taller than that"
        )
        func caretStaysAboveTheKeyboard() async throws {
            let (screen, field) = try await list(scrolledPastField: -20) {
                $0.text = String(repeating: "A line\n", count: 40)
                $0.height = 900
                $0.selectedRange = NSRange(location: 7 * 20, length: 0)
            }
            let endOfCaret = { () throws -> CGFloat in
                let place = try #require(field.selectedTextRange?.end)
                let caret = field.convert(field.caretRect(for: place), to: screen.list)
                return caret.maxY - screen.list.contentOffset.y
            }
            #expect(try endOfCaret() > 304 && endOfCaret() < 640)
            await screen.animate { Keyboard.inset.cover(336, of: screen) }
            #expect(abs(try endOfCaret() - (640 - 336 - 8)) < 1)

            let offset = screen.list.contentOffset.y
            field.height = 940
            await screen.settle()
            #expect(screen.list.contentOffset.y == offset)

            field.selectedRange.location += 7 * 20
            field.height = 980
            await screen.settle()
            #expect(abs(try endOfCaret() - (640 - 336 - 8)) < 1)
        }

        @Test("A scroll of the app and a press on text win over a text field above a keyboard")
        func listLeavesTheFieldForAScrollOrAPress() async throws {
            let (screen, _) = try await list(scrolledPastField: -560)
            screen.list.isSelectable = true
            let offset = screen.list.contentOffset.y
            screen.list.interactionWillBegin(UITextInteraction(for: .nonEditable))
            Keyboard.inset.cover(336, of: screen)
            #expect(screen.list.contentOffset.y == offset)
            screen.list.interactionDidEnd(UITextInteraction(for: .nonEditable))
            Keyboard.inset.cover(-336, of: screen)

            screen.list.frame.size.height -= 336
            screen.list.contentOffset.y = offset - 200
            await screen.settle()
            #expect(screen.list.contentOffset.y == offset - 200)
        }

        /// The field starts 3 points below the top of what the keyboard leaves, or ends at the end of the
        /// list, which is 30 points below the screen.
        @Test(
            "The keyboard takes a list with a text field near its end to the end and not past it",
            arguments: zip([640 - 336 - 40 - 3, 0], [0, 30] as [CGFloat])
        )
        func listGoesToTheEnd(heightBelow height: CGFloat, above distance: CGFloat) async throws {
            let below = UIHostingConfiguration { Color.clear.frame(height: height) }
            let item = MarkdownScrollView.Item(
                id: 101,
                view: below.margins(.all, 0),
                estimatedHeight: height
            )
            let (screen, _) = try await list(scrolledPastField: 0, below: item)
            await screen.scrollToEnd(above: distance)
            screen.startAnimation { Keyboard.inset.cover(336, of: screen) }
            #expect(abs(screen.distanceFromEnd) < 1)
        }

        @Test(
            "Text that someone has selected in a view of the app does not scroll as the view grows"
        )
        func selectedTextStaysInPlace() async throws {
            let (screen, field) = try await list(scrolledPastField: -300) { $0.isEditable = false }
            let offset = screen.list.contentOffset.y
            field.height = 500
            await screen.settle()
            #expect(screen.list.contentOffset.y == offset)
        }

        /// Returns a list with a text field below two texts, at a distance below the top of the field.
        private func list(
            scrolledPastField distance: CGFloat,
            below: MarkdownScrollView.Item = TurningList.view(101),
            change: (FieldView) -> Void = { _ in }
        ) async throws -> (TurningList, FieldView) {
            let field = FieldView()
            field.isScrollEnabled = false
            change(field)
            let item = MarkdownScrollView.Item(
                id: 100,
                view: field.configuration,
                estimatedHeight: 40
            )
            let screen = try await TurningList(rows: 2, others: [item, below])
            try await screen.scroll(toItem: 100, below: distance)
            return (screen, field)
        }
    }
}

extension TurningList {
    /// The distance from the top of the list to the end of the text field.
    fileprivate var endOfField: CGFloat {
        get throws {
            try #require(list.frame(ofItem: 100)).maxY - list.contentOffset.y
        }
    }
}

/// Shows one view.
private struct FieldConfiguration: UIContentConfiguration {
    let field: FieldView

    func makeContentView() -> any UIView & UIContentView {
        field
    }

    func updated(for state: any UIConfigurationState) -> Self {
        self
    }
}

/// A text field that only says that it has the focus, so that no keyboard comes up.
private final class FieldView: UITextView, UIContentView {
    lazy var configuration: any UIContentConfiguration = FieldConfiguration(field: self)

    var height: CGFloat = 40 {
        didSet {
            invalidateIntrinsicContentSize()
            superview?.setNeedsLayout()
        }
    }

    override var isFirstResponder: Bool {
        true
    }

    override var intrinsicContentSize: CGSize {
        CGSize(width: UIView.noIntrinsicMetric, height: height)
    }
}
