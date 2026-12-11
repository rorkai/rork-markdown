package com.rork.markdown.patches

/**
 * A check from patch format 1.0 that a patch failed.
 *
 * Each [code] is the name that `docs/PatchFormat.md` gives the check, such as `major-version`. The
 * entries follow the order in which a consumer runs the checks, and a consumer reports only the
 * first check that fails. The `range` check runs twice, once while the patch is decoded and once
 * while it is applied, so it has one entry.
 */
internal enum class PatchFailure(val code: String) {
    TRUNCATED("truncated"),
    MAGIC("magic"),
    MAJOR_VERSION("major-version"),
    HEADER_LENGTH("header-length"),
    PATCH_LENGTH("patch-length"),
    GENERATION("generation"),
    REVISION("revision"),
    SECTION_TABLE("section-table"),
    SECTION_BOUNDS("section-bounds"),
    SECTION_OVERLAP("section-overlap"),
    DUPLICATE_SECTION("duplicate-section"),
    RECORDS("records"),
    DIAGNOSTICS("diagnostics"),
    OPCODE("opcode"),
    PLAIN_TEXT_POSITION("plain-text-position"),
    ANCESTOR_COUNT("ancestor-count"),
    OPERATION_BOUNDS("operation-bounds"),
    RECORD_REFERENCE("record-reference"),
    SUBTREE("subtree"),
    DEPTH("depth"),
    RANGE("range"),
    STRING_REFERENCE("string-reference"),
    UTF8("utf8"),
    MISSING_BLOCK("missing-block"),
    DUPLICATE_BLOCK("duplicate-block"),
    RECORD_INDEX("record-index"),
    ANCESTOR("ancestor"),
    SEGMENT("segment"),
    SOURCE_RANGE("source-range"),
    PLAIN_TEXT_OFFSET("plain-text-offset"),
}

/**
 * The error that the decoder and the model throw when a patch fails one of the checks of patch
 * format 1.0.
 *
 * It carries no stack trace, because a rejected patch is an expected outcome that the consumer
 * reports and not a bug.
 */
internal class PatchRejection(val failure: PatchFailure) :
    Exception("The patch fails the check ${failure.code} of patch format 1.0.", null, false, false)

/** Throws the [PatchRejection] for a failed check. */
internal fun reject(failure: PatchFailure): Nothing = throw PatchRejection(failure)
