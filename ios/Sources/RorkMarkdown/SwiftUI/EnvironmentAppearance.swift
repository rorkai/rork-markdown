package import SwiftUI

/// The look that documents take from the environment of a SwiftUI view.
@MainActor
package final class EnvironmentAppearance {
    /// The parts of the environment that ``style`` comes from.
    private var inputs: MarkdownStyleInputs?
    private var style: SharedLayoutStyle?

    package init() {}

    /// Returns the look that an environment gives a document.
    ///
    /// The styles run again only after a value that they depend on changed.
    package func taken(from environment: EnvironmentValues) -> DocumentAppearance {
        let inputs = MarkdownStyleInputs(environment)
        let current = inputs == self.inputs ? style : nil
        let style = current ?? SharedLayoutStyle.of(MarkdownTheme(inputs))
        self.inputs = inputs
        self.style = style
        return DocumentAppearance(
            style: style,
            codeHighlighter: environment.markdownCodeHighlighter,
            codeBlockRenderers: environment.markdownCodeBlockRenderers,
            imageRenderer: environment.imageRenderer
        )
    }
}

extension EnvironmentValues {
    /// The environment for views of the app that a hosting controller or a content configuration shows.
    ///
    /// Those views build the elements that VoiceOver finds in them once their environment says that an
    /// assistive technology is on. SwiftUI updates the view around them when one turns on only if that
    /// view reads the value.
    package var forViewsOfTheApp: EnvironmentValues {
        var environment = self
        environment.accessibilityEnabled = accessibilityEnabled
        return environment
    }
}
