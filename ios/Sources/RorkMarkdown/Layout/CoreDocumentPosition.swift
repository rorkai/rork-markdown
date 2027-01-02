package import CRorkMarkdown

extension DocumentTextPosition {
    package init(_ position: RmdDocumentPosition) {
        self.init(fragment: LayoutFragmentID(position.fragment), offset: Int(position.offset))
    }
}

extension RmdDocumentPosition {
    package init(_ position: DocumentTextPosition) {
        self.init(fragment: RmdFragmentId(position.fragment), offset: UInt32(position.offset))
    }
}

extension RmdDocumentSelection {
    /// Creates the part of a document between two places, which reaches to the edge of the document
    /// where a place is `nil`.
    package init(from start: DocumentTextPosition?, to end: DocumentTextPosition?) {
        self.init(
            start: start.map(RmdDocumentPosition.init) ?? RmdDocumentPosition(),
            end: end.map(RmdDocumentPosition.init) ?? RmdDocumentPosition(),
            has_start: start != nil,
            has_end: end != nil
        )
    }
}
