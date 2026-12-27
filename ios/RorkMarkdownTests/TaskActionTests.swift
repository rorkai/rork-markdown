@testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Returns the task whose marker starts a line of the text.
private func task(_ line: String, in text: String) throws -> MarkdownTask {
    let start = try #require(text.range(of: line)).lowerBound
    let marker = try #require(text[start...].range(of: #"\[[ xX]\]"#, options: .regularExpression))
    return try #require(MarkdownTask(markerRange: marker, in: text))
}

@Test("A task changes its own box in the app's text, and no text that the reader did not see")
func taskTogglesItsBox() throws {
    let text = "\u{1F33B} Caf\u{E9}\r\n\r\n- [ ] Buy milk\r\n- [X] Pay"
    let milk = try task("- [ ] Buy", in: text)
    let pay = try task("- [X] Pay", in: text)
    #expect(!milk.isChecked && pay.isChecked)
    #expect(text[pay.markerRange] == "[X]")

    var note = text + " the rent\r\n- [ ] Call"
    #expect(pay.toggle(in: &note))
    #expect(milk.toggle(in: &note))
    #expect(note == "\u{1F33B} Caf\u{E9}\r\n\r\n- [x] Buy milk\r\n- [ ] Pay the rent\r\n- [ ] Call")

    for other in [note, String(text.dropFirst()), "", text.replacing("\u{E9}", with: "e\u{301}")] {
        var unchanged = other
        #expect(!milk.toggle(in: &unchanged))
        #expect(unchanged.utf8.elementsEqual(other.utf8))
    }
    #expect(MarkdownTask(markerRange: text.startIndex..<text.endIndex, in: text) == nil)
    #expect(MarkdownTask(markerRange: pay.markerRange, in: "- [ ]") == nil)

    let accented = "- [ ]\u{301}"
    let marker = accented.utf8.index(accented.startIndex, offsetBy: 2)
    let end = accented.utf8.index(marker, offsetBy: 3)
    #expect(MarkdownTask(markerRange: marker..<end, in: accented) == nil)
}

/// A document in a view whose boxes react, and the tasks that its action got.
@MainActor
private final class ReactingReply {
    let hosted: HostedSurface
    private(set) var checked: [String] = []

    init(_ text: String) async throws {
        hosted = try await HostedSurface(text: text)
        turnOn()
    }

    func turnOn() {
        hosted.surface.taskResponder = TaskResponder(
            document: hosted.document,
            taskAction: MarkdownTaskAction { [unowned self] task in
                let text = hosted.document.latestText[task.markerRange.upperBound...]
                checked.append(String(text.prefix { $0 != "\n" }.dropFirst()))
            }
        )
    }

    /// Returns the boxes of the document from top to bottom.
    var boxes: [PlacedTaskBox] {
        hosted.document.layout.allUnits().flatMap { unit in
            unit.layout.taskBoxes.map {
                PlacedTaskBox(
                    box: $0,
                    unitTop: unit.top,
                    replyWidth: hosted.document.layout.width
                )
            }
        }
    }

    /// Returns the text of the task that a touch at a point means, or `nil` for no task.
    func task(at x: CGFloat, _ y: CGFloat) -> String? {
        guard let box = hosted.surface.reactingTaskBox(at: CGPoint(x: x, y: y))?.box else {
            return nil
        }
        let source = hosted.document.text as NSString
        let line = source.substring(from: box.markerStart + 4)
        return String(line.prefix { $0 != "\n" })
    }
}

@MainActor
@Test("A touch means the closest box, and no box where the reader sees something else")
func touchesFindTheirBox() async throws {
    let reply = try await ReactingReply(
        """
        Intro

        - [ ] one
        - [ ] two
        - [ ] three goes on \(String(repeating: "and on ", count: 12))
        - four
          - [ ] five

        1. [ ] six
           ```
           code
           ```
        """
    )
    let boxes = reply.boxes
    try #require(boxes.count == 5)
    let edge = boxes[0].box.textEdge
    let rows = boxes.map(\.frame.midY)

    #expect(
        boxes.map { reply.task(at: $0.frame.midX, $0.frame.midY)?.prefix(5) }
            == ["one", "two", "three", "five", "six"]
    )
    #expect(edge < 36)
    #expect(reply.task(at: -7.5, rows[1]) == "two")
    #expect(reply.task(at: -8.5, rows[1]) == nil)
    #expect(reply.task(at: edge - 1, rows[1]) == "two")
    #expect(reply.task(at: edge + 1, rows[1]) == nil)

    let border = (rows[0] + rows[1]) / 2
    #expect(reply.task(at: 20, border - 1) == "one")
    #expect(reply.task(at: 20, border + 1) == "two")
    #expect(reply.task(at: 25, rows[0] - 21) == nil)
    #expect(reply.task(at: -5, rows[0] - 21) == "one")
    #expect(reply.task(at: -5, rows[0] - 23) == nil)
    #expect(reply.task(at: 20, rows[2] + 21)?.hasPrefix("three") == true)
    #expect(reply.task(at: edge + 1, rows[2] + 21) == nil)

    let card = try #require(reply.hosted.document.layout.cards(in: .infinite).first)
    #expect(reply.task(at: card.frame.minX - 1, rows[4] + 21) == "six")
    #expect(reply.task(at: card.frame.minX + 1, card.frame.minY + 1) == nil)
}

@MainActor
@Test(
    "A bullet or a number beside the box of a nested task is not part of the box",
    arguments: ["-", "1."]
)
func touchesOnOuterMarkerMissTheBox(marker: String) async throws {
    let reply = try await ReactingReply("\(marker) - [ ] Milk")
    let box = try #require(reply.boxes.first)
    let unit = try #require(reply.hosted.document.layout.allUnits().first)
    let left = unit.layout.lines[0].bounds.minX
    #expect(left < box.frame.minX)
    #expect(reply.task(at: left + 1, box.frame.midY) == nil)
    #expect(reply.task(at: box.frame.minX + 1, box.frame.midY) == "Milk")
}

@MainActor
@Test("A box right of its text takes touches at the right edge of the view and past it")
func touchesFindTheBoxOfRightToLeftText() async throws {
    let reply = try await ReactingReply(
        "- [ ] \u{05E9}\u{05DC}\u{05D5}\u{05DD}\n- [ ] \u{05DE}\u{05D4}"
    )
    let surface = reply.hosted.surface
    let box = try #require(reply.boxes.last)
    let edge = box.box.textEdge
    #expect(edge > surface.bounds.maxX - 44)
    #expect(reply.task(at: surface.bounds.maxX + 7.5, box.frame.midY) == "\u{05DE}\u{05D4}")
    #expect(reply.task(at: surface.bounds.maxX + 8.5, box.frame.midY) == nil)
    #expect(reply.task(at: edge - 1, box.frame.midY) == nil)

    let beside = CGPoint(x: surface.bounds.maxX + 5, y: box.frame.midY)
    #expect(surface.point(inside: beside, with: nil))
    surface.taskResponder = nil
    #expect(!surface.point(inside: beside, with: nil))
    #expect(reply.task(at: box.frame.midX, box.frame.midY) == nil)
}

@MainActor
@Test("A wide table beside a box right of it covers the box only inside its card")
func touchesFindTheBoxBesideAWideTable() async throws {
    let cells =
        "| a long heading | another heading | a third heading | a fourth one | the last one |"
    let reply = try await ReactingReply(
        "- [ ]\n  \(cells)\n  |---|---|---|---|---|\n  | 1 | 2 | 3 | 4 | 5 |\n- [ ] \u{05E9}\u{05DC}"
    )
    let box = try #require(reply.boxes.first)
    let card = try #require(reply.hosted.document.layout.cards(in: .infinite).first)
    #expect(card.frame.maxX < box.frame.minX)
    #expect(reply.task(at: box.frame.midX, box.frame.midY) != nil)
    #expect(reply.task(at: card.frame.maxX - 1, box.frame.midY) == nil)
}

/// The event with which UIKit looks for the view under the pointer.
private final class HoverEvent: UIEvent {
    override var type: EventType { .hover }
}

@MainActor
@Test("The pointer finds a box and nothing else, and a touch on the box reaches the text")
func pointerFindsBoxes() async throws {
    let reply = try await ReactingReply("- [ ] one")
    let surface = reply.hosted.surface
    let box = try #require(reply.boxes.first)
    let onBox = CGPoint(x: box.frame.midX, y: box.frame.midY)
    let onText = CGPoint(x: box.box.textEdge + 5, y: box.frame.midY)

    #expect(surface.hitTest(onBox, with: HoverEvent()) is TaskPointerView)
    #expect(surface.hitTest(onText, with: HoverEvent()) === surface)
    #expect(surface.hitTest(onBox, with: nil) === surface)

    surface.taskResponder = nil
    #expect(surface.hitTest(onBox, with: HoverEvent()) === surface)
}

@MainActor
@Test(
    "The action runs for the box that the finger landed on, unless the text up to it changed",
    arguments: [
        ("Intro\n\n- [ ] one\n- [ ] two\n- [ ] three", "two"),
        ("Intro\n\n- [ ] one\n- [ ] two and\n\n[a]: /b", "two and"),
        ("Intro\n\n- [ ] one\n- [ ] two\n- [x] three", "two"),
        ("Intro\n\n- [x] one\n- [ ] two", nil),
        ("Intro\n\n- [ ] one\n- [x] two", nil),
        ("Longer intro\n\n- [ ] one\n- [ ] two", nil),
        ("Intro\n\n- [ ] one\n- [ ] two\n  ---", nil),
        ("Intro\n\n- [ ] one\n- [ ] call", nil),
        ("Another text", nil),
    ]
)
func actionRunsForTheTouchedTask(newText: String, expected: String?) async throws {
    let reply = try await ReactingReply("Intro\n\n- [ ] one\n- [ ] two")
    let responder = try #require(reply.hosted.surface.taskResponder)
    let box = try #require(reply.boxes.last)
    #expect(responder.task(markedAt: box.box.markerStart, isChecked: true) == nil)
    let touched = try #require(responder.task(markedAt: box.box.markerStart, isChecked: false))
    reply.hosted.document.update(text: newText, isComplete: true)
    #expect(responder.perform(touched) == (expected != nil))
    #expect(reply.checked == [expected].compactMap(\.self))
}

@MainActor
@Test("VoiceOver finds a toggle for each task once the boxes react, and runs the action with it")
func voiceOverTogglesTasks() async throws {
    let reply = try await ReactingReply(
        "Intro\n\n- [ ] one [link](https://example.com)\n- [x] two\n- three"
    )
    let elements = try #require(
        reply.hosted.surface.accessibilityElements as? [UIAccessibilityElement]
    )
    var toggles: [String?] {
        elements.filter { $0.accessibilityTraits.contains(.toggleButton) }
            .map { $0.accessibilityLabel }
    }
    #expect(toggles == ["one link", "two"])
    #expect(elements.map { $0.accessibilityActivate() } == [false, true, true, true, false])
    #expect(reply.checked == ["one [link](https://example.com)", "two"])

    reply.hosted.surface.taskResponder = nil
    #expect(toggles.isEmpty)
    #expect(elements.map { $0.accessibilityActivate() }.filter(\.self).count == 1)
    #expect(reply.checked.count == 2)
}

@MainActor
@Test("A touch counts only while the whole text that the reader saw is still there")
func actionSkipsATaskOfAnotherText() async throws {
    let reply = try await ReactingReply("- [ ]\n  Pay\n- [ ] Call")
    let responder = try #require(reply.hosted.surface.taskResponder)
    let touched = try reply.boxes.map {
        try #require(responder.task(markedAt: $0.box.markerStart, isChecked: false))
    }
    let texts = [
        "- [ ]\n  Buy\n- [ ] Call", "- [ ]\n  Pay rent\n- [ ] Call", "- [ ]\n  Pay\n- [ ] Cook",
    ]
    for text in texts {
        reply.hosted.document.update(text: text, isComplete: true)
        #expect(touched.map(responder.perform) == [false, false])
    }
    reply.hosted.document.update(text: "- [ ]\n  Pay\n- [x] Call home", isComplete: true)
    #expect(touched.map(responder.perform) == [true, false])
}

@MainActor
@Test("The boxes of a Markdown view run the app's newest action")
func actionIsTheNewestClosure() throws {
    let window = try makeWindow()
    let markdown = Markdown("- [ ] one")
    let host = UIHostingController(rootView: AnyView(markdown))
    window.rootViewController = host
    window.isHidden = false
    func box() throws -> UIAccessibilityElement {
        window.layoutIfNeeded()
        let surface = try #require(markdownSurface(in: host.view))
        return try #require(surface.accessibilityElements?.first as? UIAccessibilityElement)
    }
    #expect(try !box().accessibilityActivate())
    var ran: [Int] = []
    for number in 1...2 {
        host.rootView = AnyView(markdown.markdownTaskAction { _ in ran.append(number) })
        #expect(try box().accessibilityActivate())
    }
    #expect(ran == [1, 2])
}
