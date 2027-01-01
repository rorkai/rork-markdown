import Foundation

/// The conversation that the demo opens with, which the `-scenario` launch argument chooses.
///
/// Each scenario shows one state that a screenshot or a recording needs, so the state can be
/// opened again without tapping through the app.
enum DemoScenario: String, CaseIterable, Identifiable {
    case chat
    case streaming
    case long
    case rightToLeft = "rtl"
    case styled
    case history
    case code
    case blocks
    case tables
    case math
    case images
    case readme
    case uikit
    case sections
    case rows

    var id: String {
        rawValue
    }

    var title: String {
        switch self {
        case .chat: "Chat"
        case .streaming: "Streaming"
        case .long: "Long text"
        case .rightToLeft: "Right to left"
        case .styled: "Custom styles"
        case .history: "Earlier messages"
        case .code: "Code"
        case .blocks: "Block views"
        case .tables: "Tables"
        case .math: "Math"
        case .images: "Images"
        case .readme: "README"
        case .uikit: "UIKit list"
        case .sections: "Sections"
        case .rows: "Rows that move"
        }
    }

    static func fromLaunchArguments() -> DemoScenario {
        UserDefaults.standard.string(forKey: "scenario").flatMap(DemoScenario.init) ?? .chat
    }
}
