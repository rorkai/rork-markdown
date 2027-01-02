/// Collects the sections of a ``MarkdownScroll`` or the items of a section.
///
/// It takes single elements, arrays, `if`, `switch` and `for`.
@resultBuilder
public enum MarkdownScrollContentBuilder<Element> {
    /// Takes one element.
    public static func buildExpression(_ element: Element) -> [Element] {
        [element]
    }

    /// Takes the elements of an array in their order.
    public static func buildExpression(_ elements: [Element]) -> [Element] {
        elements
    }

    /// Puts the parts of a block one after the other.
    public static func buildBlock(_ parts: [Element]...) -> [Element] {
        Array(parts.joined())
    }

    /// Takes the elements of an `if` without an `else`.
    public static func buildOptional(_ elements: [Element]?) -> [Element] {
        elements ?? []
    }

    /// Takes the elements of the first branch of a condition.
    public static func buildEither(first elements: [Element]) -> [Element] {
        elements
    }

    /// Takes the elements of the second branch of a condition.
    public static func buildEither(second elements: [Element]) -> [Element] {
        elements
    }

    /// Puts the elements of each turn of a loop one after the other.
    public static func buildArray(_ parts: [[Element]]) -> [Element] {
        Array(parts.joined())
    }

    /// Takes the elements of an `if #available`.
    public static func buildLimitedAvailability(_ elements: [Element]) -> [Element] {
        elements
    }
}
