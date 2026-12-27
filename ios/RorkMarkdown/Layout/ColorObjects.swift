import UIKit

/// The color objects that a fragment draws with, each once.
struct ColorObjects {
    private(set) var colors: [UIColor] = []
    private var identifiers: Set<ObjectIdentifier> = []

    mutating func insert(_ color: UIColor) {
        guard color !== colors.last, identifiers.insert(ObjectIdentifier(color)).inserted else {
            return
        }
        colors.append(color)
    }

    mutating func insert(contentsOf newColors: some Sequence<UIColor>) {
        for color in newColors {
            insert(color)
        }
    }
}
