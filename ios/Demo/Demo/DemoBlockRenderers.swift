import Charts
import RorkMarkdown
import SwiftUI

/// Draws `rain` code blocks as a bar chart once they close.
///
/// Each line of such a block names a day and the rain of that day in millimeters, as in
/// `Mon 4.2`. A chart of half the lines would jump as the rest arrive, so the built-in block
/// shows the lines while they stream.
struct RainChartRenderer: MarkdownCodeBlockRenderer {
    func drawsBlocks(in language: String?) -> Bool {
        language == "rain"
    }

    func makeBody(code: MarkdownCode) -> some View {
        RainChart(days: RainDay.days(in: code.text))
    }
}

/// The rain of one day in a `rain` block.
struct RainDay: Identifiable {
    let name: String
    let millimeters: Double

    var id: String {
        name
    }

    /// Returns the days of the lines that hold a name and a number, in their order.
    static func days(in text: String) -> [RainDay] {
        text.split(separator: "\n").compactMap { line in
            let parts = line.split(separator: " ")
            guard parts.count == 2, let millimeters = Double(parts[1]) else {
                return nil
            }
            return RainDay(name: String(parts[0]), millimeters: millimeters)
        }
    }
}

/// A bar chart of the rain of each day.
struct RainChart: View {
    let days: [RainDay]

    var body: some View {
        Chart(days) { day in
            BarMark(
                x: .value("Day", day.name),
                y: .value("Rain (mm)", day.millimeters)
            )
            .foregroundStyle(.blue.gradient)
        }
        .frame(height: 180)
        .padding(12)
        .background(.fill.quaternary, in: .rect(cornerRadius: 12))
    }
}

/// Draws `console` code blocks as a terminal that shows each line as it streams.
struct ConsoleRenderer: MarkdownStreamingCodeBlockRenderer {
    func drawsBlocks(in language: String?) -> Bool {
        language == "console"
    }

    func makeBody(code: MarkdownStreamingCode) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(
                code.isComplete ? "Finished" : "Running",
                systemImage: code.isComplete ? "checkmark.circle" : "terminal"
            )
            .font(.footnote.weight(.semibold))
            .foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 2) {
                ForEach(code.lines) { line in
                    ConsoleLine(line: line)
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.fill.quaternary, in: .rect(cornerRadius: 12))
    }
}

/// One line of a `console` block, which SwiftUI compares by value before it draws it again.
struct ConsoleLine: View, Equatable {
    let line: MarkdownCodeLine

    var body: some View {
        Text(line.text)
    }
}
