/// A check from patch format 1.0 that a patch failed.
///
/// Each raw value is the name that `docs/PatchFormat.md` gives the check, such as `major-version`.
/// The cases follow the order in which a consumer runs the checks, and a consumer reports only the
/// first check that fails. The `range` check runs twice, once while the patch is decoded and once
/// while it is applied, so it has one case.
package enum PatchFailure: String, Error, Sendable, CaseIterable {
    case truncated
    case magic
    case majorVersion = "major-version"
    case headerLength = "header-length"
    case patchLength = "patch-length"
    case generation
    case revision
    case sectionTable = "section-table"
    case sectionBounds = "section-bounds"
    case sectionOverlap = "section-overlap"
    case duplicateSection = "duplicate-section"
    case records
    case diagnostics
    case opcode
    case plainTextPosition = "plain-text-position"
    case ancestorCount = "ancestor-count"
    case operationBounds = "operation-bounds"
    case recordReference = "record-reference"
    case subtree
    case depth
    case range
    case stringReference = "string-reference"
    case utf8
    case missingBlock = "missing-block"
    case duplicateBlock = "duplicate-block"
    case recordIndex = "record-index"
    case ancestor
    case segment
    case sourceRange = "source-range"
    case plainTextOffset = "plain-text-offset"
}
