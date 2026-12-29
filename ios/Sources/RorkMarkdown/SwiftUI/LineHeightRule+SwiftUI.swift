package import CoreText
package import Foundation
import SwiftUI

extension LineHeightRule {
    /// Creates the rule that asks for the distance that a SwiftUI line height gives a `Text`.
    ///
    /// `AttributedString.LineHeight` has no public cases, so the rule reads its `Codable` form.
    /// iOS 26.5 and 27.2 encode it the same way (2026-12-12), and a test fails if a release
    /// changes that. A line height that the rule does not know, such as `.variable`, gives the
    /// natural height.
    package init(_ lineHeight: AttributedString.LineHeight) {
        guard
            let data = try? JSONEncoder().encode(lineHeight),
            let interval = try? JSONDecoder().decode(EncodedLineHeight.self, from: data)
                .baselineInterval
        else {
            self = .natural
            return
        }
        if let exact = interval.exact {
            self = .exact(points: .styleLength(exact.points))
        } else if let multiple = interval.multiple {
            self = .multiple(factor: .styleLength(multiple.factor))
        } else if let leading = interval.leading {
            self = .leading(increase: min(leading.increase, .longestStyleLength))
        } else {
            self = .natural
        }
    }
}

/// The `Codable` form of `AttributedString.LineHeight`.
private struct EncodedLineHeight: Decodable {
    struct Interval: Decodable {
        var exact: Exact?
        var multiple: Multiple?
        var leading: Leading?
    }

    struct Exact: Decodable {
        var points: CGFloat
    }

    struct Multiple: Decodable {
        var factor: CGFloat
    }

    struct Leading: Decodable {
        var increase: CGFloat
    }

    var baselineInterval: Interval
}
