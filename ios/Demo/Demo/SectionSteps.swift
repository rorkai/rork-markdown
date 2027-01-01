import RorkMarkdown
import RorkMarkdownScrollView
import SwiftUI
import UIKit

/// The steps of the work behind the last note, each a row that opens under a tap.
///
/// The bodies are a text with a list, a chart, the code of a step that failed, and a log that grows
/// while the note below it grows too.
@MainActor
final class SectionSteps {
    /// Shows the steps again, with the id of the item that stays where it is.
    var onChange: (AnyHashable?) -> Void = { _ in }

    private var steps: [Step]
    private let states: (open: String, closed: String)
    private let log = MarkdownDocument("```text\n", isComplete: false)

    init(texts: SectionTexts) {
        states = texts.stepStates
        steps = [
            Step(title: texts.steps[0], state: .done) {
                .init(id: "guide", document: MarkdownDocument(texts.guide), margins: Step.margins)
            },
            Step(title: texts.steps[1], state: .done) {
                let chart = UIHostingConfiguration { ForecastChart(rainTitle: texts.rain) }
                    .margins(.all, 0)
                return .init(
                    id: "forecast",
                    view: chart,
                    estimatedHeight: 180,
                    margins: Step.margins
                )
            },
            Step(title: texts.steps[2], state: .failed) {
                let document = MarkdownDocument(SampleDocuments.timetableScript)
                return .init(id: "timetable", document: document, margins: Step.margins)
            },
        ]
        steps.append(
            Step(title: texts.steps[3], state: .running) { [log] in
                .init(id: "log", document: log, margins: Step.margins)
            }
        )
    }

    /// The steps as sections, each with a title and with a body while it is open.
    var sections: [MarkdownScrollView.Section] {
        steps.indices.map { index in
            let isOpen = steps[index].isOpen
            let title = StepTitle(step: steps[index]) { [weak self] in
                self?.toggle(index)
            }
            .accessibilityValue(isOpen ? states.open : states.closed)
            let view = UIHostingConfiguration { title }.margins(.all, 0)
            var section = MarkdownScrollView.Section(
                id: "step \(index)",
                items: [.init(id: "step \(index)", view: view, estimatedHeight: 40)]
            )
            if steps[index].isOpen {
                section.items.append(steps[index].body)
            }
            section.margins = .init(top: 0, leading: 16, bottom: 0, trailing: 16)
            return section
        }
    }

    /// Adds lines to the log of the last step, which is open while it runs.
    func run() async {
        steps[3].isOpen = true
        onChange(nil)
        for tile in 1...16 where !Task.isCancelled {
            log.append("Tile \(tile) of 16, \(12 + tile * 37 % 80) kB\n")
            try? await Task.sleep(for: .milliseconds(250))
        }
        log.finish()
        steps[3].state = .done
        if !steps[3].wasTapped {
            steps[3].isOpen = false
        }
        onChange(nil)
    }

    private func toggle(_ index: Int) {
        steps[index].isOpen.toggle()
        steps[index].wasTapped = true
        onChange("step \(index)")
    }
}

/// One step with a body that the demo makes when the step opens for the first time.
@MainActor
private struct Step {
    enum State {
        case running, done, failed
    }

    static let margins = NSDirectionalEdgeInsets(top: 4, leading: 30, bottom: 12, trailing: 0)

    let title: String
    var state: State
    var isOpen = false

    /// Whether a person opened or closed the step, which the demo then leaves as it is.
    var wasTapped = false
    private let makeBody: () -> MarkdownScrollView.Item
    private(set) lazy var body = makeBody()

    init(title: String, state: State, body: @escaping () -> MarkdownScrollView.Item) {
        self.title = title
        self.state = state
        makeBody = body
    }
}

/// The title of a step with its state and an arrow that turns.
private struct StepTitle: View {
    let step: Step
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                icon.frame(width: 20)
                Text(step.title)
                    .font(.subheadline.weight(.medium))
                Image(systemName: "chevron.forward")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .rotationEffect(.degrees(step.isOpen ? angle : 0))
                    .animation(.snappy, value: step.isOpen)
            }
            .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    @Environment(\.layoutDirection) private var layoutDirection

    /// How far the arrow turns to point down.
    private var angle: Double {
        layoutDirection == .rightToLeft ? -90 : 90
    }

    @ViewBuilder private var icon: some View {
        switch step.state {
        case .running: ProgressView().controlSize(.small)
        case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
        case .failed: Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
        }
    }
}

/// The temperatures of a day in bars, and its rain below them once a person asks for it.
private struct ForecastChart: View {
    private static let temperatures = [6, 7, 9, 12, 15, 17, 18, 17, 14, 11]
    private static let chancesOfRain = [5, 5, 10, 10, 20, 35, 60, 80, 55, 30]

    let rainTitle: String

    @State private var showsRain = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            bars(of: Self.temperatures, unit: "°", color: .orange, scale: 6)
                .frame(height: 150, alignment: .bottom)
            Button {
                withAnimation(.snappy) {
                    showsRain.toggle()
                }
            } label: {
                Label(rainTitle, systemImage: showsRain ? "minus.circle" : "plus.circle")
                    .contentTransition(.symbolEffect(.replace))
            }
            .font(.subheadline)
            if showsRain {
                bars(of: Self.chancesOfRain, unit: "%", color: .blue, scale: 1)
            }
        }
        .frame(minHeight: 0, maxHeight: .infinity, alignment: .top)
    }

    private func bars(of values: [Int], unit: String, color: Color, scale: CGFloat) -> some View {
        HStack(alignment: .bottom, spacing: 8) {
            ForEach(Array(values.enumerated()), id: \.offset) { hour, value in
                VStack(spacing: 4) {
                    Text("\(value)\(unit)")
                    RoundedRectangle(cornerRadius: 4)
                        .fill(color.gradient)
                        .frame(height: CGFloat(value) * scale)
                    Text("\(hour + 8)")
                        .foregroundStyle(.secondary)
                }
            }
        }
        .font(.caption2)
        .monospacedDigit()
    }
}

extension SampleDocuments {
    /// A message and the 300 lines of the script that it is about.
    fileprivate static var timetableScript: String {
        let stops = ["Lake", "Mill", "North Gate", "Forest", "Harbor", "Old Bridge"]
        let functions = (0..<30).map { index in
            let stop = stops[index % stops.count]
            let name = stop.lowercased().replacing(" ", with: "_")
            return """
                def departures_from_\(name)_\(index + 1)(day):
                    times = load_times("\(stop)", day)
                    if not times:
                        return []
                    late = [time for time in times if time.hour >= \(16 + index % 6)]
                    for time in late:
                        print("\(stop)", time)
                    # The last bus waits for the train.
                    return late

                """
        }
        return """
            The page with the timetable did not answer, so the last bus is not certain.

            ```python
            \(functions.joined(separator: "\n"))
            ```
            """
    }
}
