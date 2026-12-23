package import UIKit

/// The colors of the strips that a view asks for in one pass, without their dependence on traits.
///
/// The strips of a reply draw with the same few colors, and each strip needs them resolved on the
/// main actor. This resolves a color once for all strips of the pass. The next pass resolves it
/// again, because a dynamic color's provider can read more than the traits, such as a theme that
/// the reader picks in the app.
package struct ResolvedColors {
    /// The traits that resolve the colors.
    package let traits: UITraitCollection

    /// The resolved colors by the identity of the color that each replaces.
    ///
    /// An entry also holds that color, so that no other color can take its identity.
    private var colors: [ObjectIdentifier: (original: UIColor, resolved: UIColor)] = [:]

    /// Starts without colors.
    ///
    /// - Parameter traits: The traits that resolve the colors.
    package init(traits: UITraitCollection) {
        self.traits = traits
    }

    /// Resolves colors.
    ///
    /// It runs on the main actor, because a dynamic color's provider can be isolated to it.
    ///
    /// - Parameter originals: The colors, each once.
    /// - Returns: The resolved colors, by the identity of the color that each replaces.
    @MainActor mutating func resolve(_ originals: [UIColor]) -> [ObjectIdentifier: UIColor] {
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
