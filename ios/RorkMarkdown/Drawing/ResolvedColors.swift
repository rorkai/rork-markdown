import UIKit

/// The colors of recent strips without their dependence on traits.
///
/// The strips of a reply draw with the same few colors, and each strip needs them resolved on the
/// main actor. This resolves a color once for the same traits, however many strips draw with it.
struct ResolvedColors {
    /// The resolved colors by the identity of the color that each replaces.
    ///
    /// An entry also holds that color, so that no other color can take its identity.
    private var colors: [ObjectIdentifier: (original: UIColor, resolved: UIColor)] = [:]

    /// The traits that resolved the colors.
    private var traits: UITraitCollection?

    /// The most colors that it holds before it starts over.
    private static let limit = 1_024

    /// Resolves colors with traits.
    ///
    /// The caller runs on the main actor, because a dynamic color's provider can be isolated to it.
    ///
    /// - Parameters:
    ///   - originals: The colors, each once.
    ///   - traits: The traits that resolve dynamic colors.
    /// - Returns: The resolved colors, by the identity of the color that each replaces.
    @MainActor mutating func resolve(
        _ originals: [UIColor],
        with traits: UITraitCollection
    ) -> [ObjectIdentifier: UIColor] {
        if traits != self.traits || colors.count >= Self.limit {
            colors.removeAll(keepingCapacity: true)
            self.traits = traits
        }
        var found: [ObjectIdentifier: UIColor] = [:]
        found.reserveCapacity(originals.count)
        for original in originals {
            let identifier = ObjectIdentifier(original)
            let resolved =
                colors[identifier]?.resolved
                ?? UIColor(cgColor: original.resolvedColor(with: traits).cgColor)
            colors[identifier] = (original, resolved)
            found[identifier] = resolved
        }
        return found
    }
}
