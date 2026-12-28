func describe(_ status: RmdStatus) -> String {
    switch status {
    case RMD_OK: "ok"
    case RMD_NO_CHANGE: "no change"
    case RMD_BUSY: "busy"
    case RMD_INVALID_ARGUMENT: "invalid"
    case RMD_SNAPSHOT_SERVED: "snapshot served"
    case RMD_POISONED: "poisoned"
    case RMD_PANIC: "panic"
    case RMD_UNSUPPORTED: "unsupported"
    case RMD_LAYOUT_FAILED: "layout failed"
    case RMD_RECURSIVE_CALL: "recursive call"
    default: "unknown"
    }
}

func callEveryExport(text: [UInt8], generation: UInt64) -> [RmdStatus] {
    let version: UInt32 = rmd_abi_version()
    let options: [UInt32] = [
        RMD_PARSER_MATH_DOLLAR,
        RMD_PARSER_MATH_DOUBLE_DOLLAR,
        RMD_PARSER_MATH_PARENTHESES,
        RMD_PARSER_MATH_BRACKETS,
        RMD_PARSER_MATH_FENCE,
    ]
    let flags: UInt32 = options.reduce(0, |) == RMD_PARSER_MATH_ALL ? RMD_PARSER_MATH_ALL : 0
    let textCount: Int = text.count
    var parser: OpaquePointer?
    var buffer: OpaquePointer?
    var bytes: UnsafePointer<UInt8>?
    var length: Int = 0
    var message = [UInt8](repeating: 0, count: 64)
    let messageCapacity: Int = message.count
    var counts = RmdTextCounts(half_ems: 0, lines: 0, paragraphs: 0)
    let textMetrics = RmdTextMetrics(
        point_size: 17,
        line_height: 22,
        paragraph_spacing: 0,
        block_spacing: 12
    )
    let width: Double = 370
    var height: Double = 0
    return [
        version == RMD_ABI_VERSION ? RMD_OK : RMD_UNSUPPORTED,
        rmd_parser_create(flags, &parser),
        rmd_parser_append(parser, text, textCount, &buffer),
        rmd_parser_finish(parser, &buffer),
        rmd_parser_reset(parser, generation, text, textCount, &buffer),
        rmd_parser_snapshot(parser, &buffer),
        rmd_buffer_bytes(buffer, &bytes, &length),
        rmd_parser_last_error(parser, &message, messageCapacity, &length),
        rmd_text_counts(text, textCount, &counts),
        rmd_estimated_height(textMetrics, counts, width, height, &height),
        rmd_buffer_free(&buffer),
        rmd_parser_free(&parser),
    ]
}

func writingDirections() -> [RmdWritingDirection] {
    [
        RMD_WRITING_DIRECTION_LEFT_TO_RIGHT, RMD_WRITING_DIRECTION_RIGHT_TO_LEFT,
        RMD_WRITING_DIRECTION_NATURAL,
    ]
}

func tabStops() -> [RmdTabStop] {
    let alignments: [RmdTabAlignment] = [RMD_TAB_ALIGNMENT_LEFT, RMD_TAB_ALIGNMENT_NATURAL]
    return alignments.map { RmdTabStop(location: 28, alignment: $0) }
}

func callEveryLayoutExport(text: [UInt8], context: UnsafeMutableRawPointer?) -> [RmdStatus] {
    let copyTable: RmdCopyTableCallback = { context, tag, table in
        table?.pointee = RmdFontTable(bytes: nil, len: Int(tag), owner: context)
    }
    let copyOutline: RmdCopyOutlineCallback = { context, glyph, outline in
        outline?.pointee = RmdOutline(elements: nil, count: Int(glyph), owner: context)
    }
    let release: RmdReleaseCallback = { pointer in _ = pointer }
    var source = RmdFontSource(
        context: context,
        copy_table: copyTable,
        copy_outline: copyOutline,
        release_owner: release,
        release_context: release
    )
    let variations = [RmdVariation(tag: 0x7767_6874, value: 700)]
    let features = [RmdFeature(tag: 0x746E_756D, value: 1)]
    let matrix = RmdFontMatrix(a: 1, b: 0, c: 0.25, d: 1)
    let characterSet = [RmdCodePointRange(first: 0x20, last: 0x7E)]
    let fallbackFont: RmdFallbackFontCallback = { _, baseFont, _, _, _, _, font in
        font?.pointee = baseFont
        return false
    }
    let cascadeFont: RmdCascadeFontCallback = { _, baseFont, _, _, position, font in
        font?.pointee = baseFont &+ UInt16(truncatingIfNeeded: position)
        return false
    }
    var provider = RmdFallbackProvider(
        context: context,
        fallback_font: fallbackFont,
        cascade_font: cascadeFont,
        release_context: release
    )
    let lineBreaks: RmdLineBreaksCallback = { _, text, length, breaks in
        guard let text, let breaks, length > 0 else { return }
        breaks[length - 1] = text[length - 1] == 0x0E04 ? 1 : 0
    }
    var breakIterator = RmdBreakIterator(
        context: context,
        line_breaks: lineBreaks,
        release_context: release
    )
    let runs = [RmdStyleRun(start: 0, end: UInt32(text.count), font: 0, style: 0)]
    let sizedFont: RmdSizedFontCallback = { _, font, pointSize, sized in
        sized?.pointee = font
        return pointSize > 0
    }
    let formulaList = [
        RmdFormula(
            start: 0,
            end: 0,
            identity: 0,
            closed: true,
            display: false,
            shows_source: false
        )
    ]
    let attachments = [RmdAttachment(start: 0, identity: 0, width: 1, height: 1, depth: 0)]
    let textFonts = RmdTextFonts(
        regular: 0,
        bold: 0,
        italic: 0,
        bold_italic: 0,
        sans_serif: 0,
        monospace: 0
    )
    let language: [UInt8] = Array("en".utf8)
    let languageLength: Int = language.count
    return formulaList.withUnsafeBufferPointer { formulaList in
        language.withUnsafeBufferPointer { language in
            var style = RmdParagraphStyle(
                width: .infinity,
                direction: RMD_WRITING_DIRECTION_NATURAL,
                first_line_head_indent: 0,
                head_indent: 0,
                tail_indent: 0,
                tab_stops: nil,
                tab_stop_count: 0,
                default_tab_interval: 0,
                minimum_line_height: 0,
                line_spacing: 0,
                paragraph_spacing_before: 0,
                paragraph_spacing: 0,
                language: language.baseAddress,
                language_len: languageLength
            )
            var state: OpaquePointer?
            var metrics = RmdFontMetrics(
                ascent: 16,
                descent: 4,
                leading: 2,
                background_ascent: 16,
                background_descent: 4,
                x_height: 8,
                underline_position: -2,
                underline_thickness: 1
            )
            var index: UInt16 = 0
            var displayList: OpaquePointer?
            var count: Int = 0
            var bytes: UnsafePointer<UInt8>?
            var length: Int = 0
            var position = RmdTextPosition(offset: 0, affinity: RMD_AFFINITY_DOWNSTREAM)
            var caret = RmdRect()
            let visible = RmdRect(x: 0, y: 0, width: 100, height: 100)
            var selectionRects = [RmdSelectionRect](repeating: RmdSelectionRect(), count: 4)
            var lineRects = [RmdRect](repeating: RmdRect(), count: 4)
            var edges = [RmdGraphemeEdges](repeating: RmdGraphemeEdges(), count: 4)
            var rectCount = 0
            var identities = [UInt32](repeating: 0, count: 4)
            var identityCount = 0
            var clusterEnds = [UInt32](repeating: 0, count: 4)
            var clusterCount = 0
            var formulas = RmdFormulas(
                formulas: formulaList.baseAddress,
                formula_count: formulaList.count,
                math_font: 0,
                text_fonts: textFonts,
                style: 1,
                error_style: 2,
                rule_color: 3,
                context: context,
                sized_font: sizedFont
            )
            return [
                rmd_font_state_create(&state),
                rmd_font_state_add_font(
                    state,
                    &source,
                    17,
                    0,
                    variations,
                    variations.count,
                    features,
                    features.count,
                    matrix,
                    characterSet,
                    characterSet.count,
                    false,
                    &metrics,
                    language.baseAddress,
                    languageLength,
                    &index
                ),
                rmd_font_state_set_fallback_provider(state, &provider),
                rmd_font_state_set_break_iterator(state, &breakIterator),
                rmd_grapheme_cluster_ends(
                    text,
                    text.count,
                    &clusterEnds,
                    clusterEnds.count,
                    &clusterCount
                ),
                rmd_display_list_create(
                    state,
                    text,
                    text.count,
                    runs,
                    runs.count,
                    &formulas,
                    attachments,
                    attachments.count,
                    &style,
                    &displayList
                ),
                rmd_display_list_line_group_count(displayList, &count),
                rmd_display_list_line_group_bytes(displayList, 0, &bytes, &length),
                rmd_display_list_closest_position(displayList, RmdPoint(x: 1, y: 1), &position),
                rmd_display_list_caret_rect(displayList, position, &caret),
                rmd_display_list_selection_rects(
                    displayList,
                    0,
                    1,
                    visible,
                    &selectionRects,
                    selectionRects.count,
                    &rectCount
                ),
                rmd_display_list_line_rects(
                    displayList,
                    0,
                    1,
                    visible,
                    &lineRects,
                    lineRects.count,
                    &rectCount
                ),
                rmd_display_list_grapheme_edges(
                    displayList,
                    0,
                    0,
                    &edges,
                    edges.count,
                    &clusterCount
                ),
                rmd_display_list_formulas_shown_as_source(
                    displayList,
                    &identities,
                    identities.count,
                    &identityCount
                ),
                rmd_display_list_free(&displayList),
                rmd_font_state_free(&state),
            ]
        }
    }
}

func measuredRows() -> [RmdMeasuredRows] {
    [RMD_MEASURED_ROWS_EVERY, RMD_MEASURED_ROWS_FILLING, RMD_MEASURED_ROWS_SHORT]
}

/// Lays out an element as a row of a table, and keeps the lines that the core gives.
final class LayoutHost {
    let state: OpaquePointer?
    let style: OpaquePointer?
    let codeColors: UnsafeBufferPointer<RmdCodeColor>
    var fragment: OpaquePointer?
    var text: OpaquePointer?

    init(
        state: OpaquePointer?,
        style: OpaquePointer?,
        codeColors: UnsafeBufferPointer<RmdCodeColor>
    ) {
        self.state = state
        self.style = style
        self.codeColors = codeColors
    }

    func callEveryJobExport(elements: [OpaquePointer?], shownHeights: [Double]) -> [RmdStatus] {
        let padding = RmdPadding(top: 8, left: 12, bottom: 8, right: 12)
        let nothing = RmdSpan(start: .infinity, end: -.infinity)
        let neighbor = RmdFragmentMetrics(
            height: 40,
            advance: 40,
            leading_spacing: 0,
            ink: nothing,
            clear_ink: nothing,
            first_baseline: .nan,
            can_overflow: true,
            is_wide: false
        )
        var job: OpaquePointer?
        var statuses: [RmdStatus] = [rmd_layout_job_create(370, &job)]
        statuses += measuredRows().map { measuredRows in
            withPointers(to: elements, shownHeights, neighbor) { elements, shownHeights, neighbor in
                let table = RmdLayoutJobTable(
                    left: 0,
                    right: 370,
                    direction: RMD_WRITING_DIRECTION_NATURAL,
                    point_size: 17,
                    row_height: 36,
                    cell_padding: padding,
                    border_width: 1,
                    earlier: nil,
                    unchanged_row_count: 0,
                    shown: nil,
                    shown_heights: shownHeights.baseAddress,
                    shown_height_count: shownHeights.count,
                    first_shown_row: 0,
                    measured_rows: measuredRows,
                    filled_height: .infinity
                )
                return withUnsafePointer(to: table) { table in
                    var block = RmdLayoutJobBlock(
                        elements: elements.baseAddress,
                        element_count: elements.count,
                        first_element: 0,
                        end_element: elements.count,
                        inset: 0,
                        source_formulas: nil,
                        source_formula_count: 0,
                        table: table,
                        neighbor: neighbor,
                        start: 0,
                        end: .infinity,
                        frame_row_count: 0,
                        is_right_to_left: false,
                        goes_up: false,
                        has_time: true,
                        asks_host: true
                    )
                    return rmd_layout_job_add_block(job, &block)
                }
            }
        }
        var callbacks = makeCallbacks()
        var block = RmdLaidOutBlock()
        statuses += [
            rmd_layout_job_run(job, &callbacks),
            rmd_layout_job_block(job, 0, &block),
            block.first_element + block.fragment_count == elements.count
                && block.fragments?.pointee == nil ? RMD_OK : RMD_INVALID_ARGUMENT,
        ]
        return statuses + callEveryTableExport(block.table) + callEveryFragmentExport()
            + [rmd_layout_job_free(&job), rmd_attributed_text_free(&text)]
    }

    func makeCallbacks() -> RmdLayoutCallbacks {
        let sources: RmdTextSourcesCallback = { context, _, simplification, sources in
            guard let host = context.map(LayoutHost.at) else { return false }
            sources?.pointee = RmdTextSources(
                fonts: host.state,
                style: host.style,
                code_colors: host.codeColors.baseAddress,
                code_color_count: host.codeColors.count,
                shows_images: true
            )
            return simplification != RMD_SIMPLIFICATION_SYSTEM_FONTS
                && simplification != RMD_SIMPLIFICATION_PLAIN_TEXT
        }
        let font: RmdStyleFontCallback = { _, font, _, _ in font == 0 }
        let bulletBounds: RmdBulletBoundsCallback = { _, _, _ in }
        let sizedFont: RmdSizedFontCallback = { _, _, _, _ in false }
        let splitsLigature: RmdSplitsLigatureCallback = { _, font, text, length, change in
            guard let text, change < length else { return false }
            return font == 0 && text[change] == 0x66
        }
        let shouldContinue: RmdShouldContinueCallback = { context in context != nil }
        let makeFragment: RmdMakeFragmentCallback = { context, element, byteCount in
            guard let host = context.map(LayoutHost.at), let element = element?.pointee else {
                return nil
            }
            byteCount?.pointee = 0
            let index: Int = element.request.index + element.open_formula_count
            let formula: UInt32 = element.open_formulas?.pointee ?? 0
            let isKnown = element.simplification == RMD_SIMPLIFICATION_NONE && index >= 0
            _ = rmd_attributed_text_free(&host.text)
            _ = rmd_layout_fragment_free(&host.fragment)
            host.text = element.text
            host.fragment = element.fragment
            let hasHeight = isKnown && element.metrics.height > Double(formula)
            return element.table == nil && hasHeight ? context : nil
        }
        return RmdLayoutCallbacks(
            context: Unmanaged.passUnretained(self).toOpaque(),
            sources: sources,
            font: font,
            formula_fonts: nil,
            image_size: nil,
            bullet_bounds: bulletBounds,
            sized_font: sizedFont,
            splits_ligature: splitsLigature,
            should_continue: shouldContinue,
            make_fragment: makeFragment,
            release: nil
        )
    }

    private func callEveryFragmentExport() -> [RmdStatus] {
        var paragraph = RmdFragmentParagraph()
        var contents = RmdLayoutFragmentContents()
        var decorations = [RmdFragmentRectangle](repeating: RmdFragmentRectangle(), count: 4)
        var count = 0
        return [
            rmd_layout_fragment_contents(fragment, &contents),
            rmd_layout_fragment_paragraph(fragment, 0, &paragraph),
            rmd_layout_fragment_decorations(
                fragment,
                0,
                1,
                2,
                &decorations,
                decorations.count,
                &count
            ),
            rmd_layout_fragment_free(&fragment),
        ]
    }

    private static func at(_ context: UnsafeMutableRawPointer) -> LayoutHost {
        Unmanaged<LayoutHost>.fromOpaque(context).takeUnretainedValue()
    }
}

private func withPointers(
    to elements: [OpaquePointer?],
    _ heights: [Double],
    _ neighbor: RmdFragmentMetrics,
    _ body: (
        UnsafeBufferPointer<OpaquePointer?>, UnsafeBufferPointer<Double>,
        UnsafePointer<RmdFragmentMetrics>
    ) -> RmdStatus
) -> RmdStatus {
    elements.withUnsafeBufferPointer { elements in
        heights.withUnsafeBufferPointer { heights in
            withUnsafePointer(to: neighbor) { body(elements, heights, $0) }
        }
    }
}

func callEveryTableExport(_ table: OpaquePointer?) -> [RmdStatus] {
    var measures = table
    var contents = RmdTableContents()
    let status = rmd_table_measures_contents(measures, &contents)
    let column: RmdColumn? = contents.columns?.pointee
    let edges: [Double] = [contents.left, contents.right, column?.left ?? 0, column?.width ?? 0]
    let counts: [Int] = [contents.column_count, contents.largest_frame_row_count]
    let isPlain = !contents.scrolls && !contents.is_estimate && !contents.is_right_to_left
    let isKnown = isPlain && edges.allSatisfy(\.isFinite) && counts.allSatisfy { $0 >= 0 }
    return [
        status,
        isKnown ? RMD_OK : RMD_INVALID_ARGUMENT,
        rmd_table_measures_free(&measures),
    ]
}

func mathExpressionKinds() -> [RmdMathExpressionKind] {
    [
        RMD_MATH_EXPRESSION_NUMBER, RMD_MATH_EXPRESSION_IDENTIFIER, RMD_MATH_EXPRESSION_OPERATOR,
        RMD_MATH_EXPRESSION_TEXT, RMD_MATH_EXPRESSION_ROW, RMD_MATH_EXPRESSION_FENCED,
        RMD_MATH_EXPRESSION_FRACTION, RMD_MATH_EXPRESSION_ROOT,
        RMD_MATH_EXPRESSION_SUB_SUPERSCRIPT, RMD_MATH_EXPRESSION_UNDER_OVER,
        RMD_MATH_EXPRESSION_TABLE, RMD_MATH_EXPRESSION_TABLE_ROW, RMD_MATH_EXPRESSION_TABLE_CELL,
    ]
}

func spokenTokenKinds() -> [RmdSpokenTokenKind] {
    [
        RMD_SPOKEN_SYMBOL, RMD_SPOKEN_NUMBER, RMD_SPOKEN_NAME, RMD_SPOKEN_TEXT, RMD_SPOKEN_NOT,
        RMD_SPOKEN_START_FRACTION, RMD_SPOKEN_OVER, RMD_SPOKEN_END_FRACTION,
        RMD_SPOKEN_START_BINOMIAL, RMD_SPOKEN_CHOOSE, RMD_SPOKEN_END_BINOMIAL,
        RMD_SPOKEN_ROOT_INDEX, RMD_SPOKEN_START_ROOT, RMD_SPOKEN_END_ROOT, RMD_SPOKEN_SUPERSCRIPT,
        RMD_SPOKEN_SUBSCRIPT, RMD_SPOKEN_BASELINE, RMD_SPOKEN_UNDERSCRIPT, RMD_SPOKEN_OVERSCRIPT,
        RMD_SPOKEN_ENDSCRIPTS, RMD_SPOKEN_MODIFYING_ABOVE, RMD_SPOKEN_MODIFYING_BELOW,
        RMD_SPOKEN_WITH, RMD_SPOKEN_START_MATRIX, RMD_SPOKEN_END_MATRIX, RMD_SPOKEN_START_LAYOUT,
        RMD_SPOKEN_END_LAYOUT, RMD_SPOKEN_ROW, RMD_SPOKEN_COLUMN,
    ]
}

func callEveryAccessibilityExport(source: [UInt8], display: Bool) -> [RmdStatus] {
    var accessibility: OpaquePointer?
    var nodes: UnsafePointer<RmdMathExpressionNode>?
    var tokens: UnsafePointer<RmdSpokenToken>?
    var bytes: UnsafePointer<UInt8>?
    var count: Int = 0
    let status = rmd_formula_accessibility_create(
        source,
        source.count,
        display,
        true,
        &accessibility
    )
    let expression = rmd_formula_accessibility_expression(accessibility, &nodes, &count)
    let node: RmdMathExpressionNode? = nodes?.pointee
    let spokenForm = rmd_formula_accessibility_spoken_form(accessibility, &tokens, &count)
    let token: RmdSpokenToken? = count > 0 ? tokens?.pointee : nil
    let text = rmd_formula_accessibility_text(accessibility, &bytes, &count)
    let fields: [UInt32] = [
        node?.kind ?? 0, node?.child_count ?? 0, node?.text_start ?? 0, node?.text_length ?? 0,
        token?.kind ?? 0, token?.text_start ?? 0, token?.text_length ?? 0, token?.rows ?? 0,
        token?.columns ?? 0,
    ]
    return [
        status, expression, spokenForm, text,
        fields.allSatisfy { $0 < UInt32.max } ? RMD_OK : RMD_INVALID_ARGUMENT,
        rmd_formula_accessibility_free(&accessibility),
    ]
}

func recordKinds() -> [RmdRecordKind] {
    [
        RmdRecordKind(RMD_RECORD_PARAGRAPH), RmdRecordKind(RMD_RECORD_HEADING),
        RmdRecordKind(RMD_RECORD_QUOTE), RmdRecordKind(RMD_RECORD_LIST),
        RmdRecordKind(RMD_RECORD_ITEM), RmdRecordKind(RMD_RECORD_CODE),
        RmdRecordKind(RMD_RECORD_MATH), RmdRecordKind(RMD_RECORD_TABLE),
        RmdRecordKind(RMD_RECORD_ROW), RmdRecordKind(RMD_RECORD_CELL),
        RmdRecordKind(RMD_RECORD_THEMATIC_BREAK), RmdRecordKind(RMD_RECORD_HTML),
        RmdRecordKind(RMD_RECORD_TEXT), RmdRecordKind(RMD_RECORD_REPLACED),
        RmdRecordKind(RMD_RECORD_EMPHASIS), RmdRecordKind(RMD_RECORD_STRONG),
        RmdRecordKind(RMD_RECORD_STRIKETHROUGH), RmdRecordKind(RMD_RECORD_CODE_SPAN),
        RmdRecordKind(RMD_RECORD_LINK), RmdRecordKind(RMD_RECORD_IMAGE),
        RmdRecordKind(RMD_RECORD_INLINE_MATH), RmdRecordKind(RMD_RECORD_INLINE_HTML),
    ]
}

func partContents() -> [RmdPartContent] {
    [RMD_PART_TEXT, RMD_PART_MARKER, RMD_PART_CARD]
}

func partChanges() -> [RmdPartChange] {
    [RMD_PART_NEW, RMD_PART_REPLACED, RMD_PART_ELEMENTS_CHANGED]
}

func lineHeightRules() -> [RmdLineHeightRule] {
    [
        RMD_LINE_HEIGHT_NATURAL, RMD_LINE_HEIGHT_EXACT, RMD_LINE_HEIGHT_MULTIPLE,
        RMD_LINE_HEIGHT_LEADING,
    ]
}

func callEveryTextExport(state: OpaquePointer?, element: OpaquePointer?) -> [RmdStatus] {
    let text = RmdTextStyle(
        point_size: 17,
        x_height: 9,
        line_height: 24,
        line_height_rule: lineHeightRules()[1],
        font: 0,
        color: 0
    )
    let padding = RmdPadding(top: 0, left: 0, bottom: 0, right: 0)
    let list = RmdListStyle(
        indent: .nan,
        marker_spacing: 8,
        paragraph_spacing: 12,
        bullet_size: .nan,
        task_box_size: 17,
        number_color: 0
    )
    let lists = (list, list, list, list, list, list, list, list, list, list)
    var values = RmdLayoutStyleValues(
        body: text,
        code: text,
        thematic_break: text,
        headings: (text, text, text, text, text, text),
        table: text,
        table_header: text,
        quote: RmdQuoteStyle(text: text, indent: 16, paragraph_spacing: 12, rule_width: 3),
        bulleted_lists: lists,
        ordered_lists: lists,
        heading_padding: (padding, padding, padding, padding, padding, padding),
        code_padding: padding,
        code_line_width: 100_000,
        formula_padding: padding,
        thematic_break_padding: padding,
        code_tab_interval: 40,
        tab_interval: 28,
        thematic_break_height: 1,
        hidden_color: 0,
        code_span_font: RMD_NO_INDEX,
        code_span_color: RMD_NO_INDEX,
        code_span_background: RMD_NO_INDEX,
        link_color: RMD_NO_INDEX,
        inline_formula_color: RMD_NO_INDEX,
        formula_font: RMD_NO_INDEX,
        formula_color: RMD_NO_INDEX,
        is_link_underlined: true,
        is_table_header_bold: true
    )
    let font: RmdStyleFontCallback = { _, font, traits, index in
        index?.pointee = UInt16(font)
        let known =
            RMD_FONT_TRAIT_BOLD | RMD_FONT_TRAIT_ITALIC | RMD_FONT_TRAIT_MONOSPACED_DIGITS
        return traits & known == traits
    }
    let formulaFonts: RmdFormulaFontsCallback = { _, _, fonts in fonts != nil }
    let imageSize: RmdImageSizeCallback = { _, _, width, height, outWidth, outHeight in
        outWidth?.pointee = width
        outHeight?.pointee = height
        return true
    }
    let bulletBounds: RmdBulletBoundsCallback = { _, _, bounds in
        bounds?.pointee = RmdGlyphBounds(x: 1, y: 4, width: 6, height: 6)
    }
    var style: OpaquePointer?
    var attributedText: OpaquePointer?
    var contents = RmdAttributedTextContents()
    var insets = [Double](repeating: 0, count: Int(RMD_MAXIMUM_TEXT_DEPTH))
    var insetCount = 0
    let created = rmd_layout_style_create(&values, &style)
    var options = RmdAttributedTextOptions(
        width: 370,
        wrapping_width: .infinity,
        context: nil,
        font: font,
        formula_fonts: formulaFonts,
        image_size: imageSize,
        bullet_bounds: bulletBounds,
        cell: RMD_NO_INDEX,
        is_plain_text: false,
        locates_records: true
    )
    let statuses: [RmdStatus] = [
        rmd_attributed_text_create(state, style, element, &options, &attributedText),
        rmd_text_element_card_insets(
            element,
            state,
            style,
            &options,
            &insets,
            insets.count,
            &insetCount
        ),
    ]
    let read = rmd_attributed_text_contents(attributedText, &contents)
    let rule: RmdThematicBreak? =
        contents.thematic_break_count > 0 ? contents.thematic_breaks?.pointee : nil
    let width: Double = (rule?.inset ?? 0) + (rule?.trailing_inset ?? 0)
    let link: RmdTextLink? = contents.link_count > 0 ? contents.links?.pointee : nil
    let heading: RmdTextHeading? = contents.heading_count > 0 ? contents.headings?.pointee : nil
    let delimiters: RmdFormulaDelimiters? =
        contents.delimiter_count > 0 ? contents.delimiters?.pointee : nil
    let ends: [UInt32] = [rule?.offset, link?.end, heading?.end].compactMap(\.self)
    let isInside =
        ends.allSatisfy { Int($0) <= contents.text_length } && width >= 0
        && link?.destination != RMD_NO_INDEX && heading?.level ?? 1 <= 6
        && delimiters?.opening_length ?? 1 > 0 && delimiters?.closing_length ?? 0 >= 0
    return [
        created,
        read,
        isInside && isInsideContainers(contents) && holdsRuns(contents)
            ? RMD_OK : RMD_INVALID_ARGUMENT,
        rmd_attributed_text_free(&attributedText),
        rmd_layout_style_free(&style),
    ] + statuses
}

/// Returns whether the markers, the quotes, the list items and the records of a text lie inside it.
private func isInsideContainers(_ contents: RmdAttributedTextContents) -> Bool {
    let marker: RmdListMarker? =
        contents.list_marker_count > 0 ? contents.list_markers?.pointee : nil
    let quote: RmdQuote? = contents.quote_count > 0 ? contents.quotes?.pointee : nil
    let quoted: RmdQuotedText? =
        contents.quoted_text_count > 0 ? contents.quoted_text?.pointee : nil
    let item: RmdListItemStart? =
        contents.list_item_start_count > 0 ? contents.list_item_starts?.pointee : nil
    let record: RmdTextRange? =
        contents.record_range_count > 0 ? contents.record_ranges?.pointee : nil
    let kinds: [RmdListMarkerKind] = [
        RMD_LIST_MARKER_TASK,
        RMD_LIST_MARKER_COMPLETED_TASK,
        RMD_LIST_MARKER_DISC,
        RMD_LIST_MARKER_CIRCLE,
        RMD_LIST_MARKER_SQUARE,
    ]
    let ends: [UInt32] = [marker?.end, quote?.end, quoted?.end, item?.offset, record?.end]
        .compactMap(\.self)
    return ends.allSatisfy { Int($0) <= contents.text_length }
        && kinds.contains(marker?.kind ?? RMD_LIST_MARKER_TASK)
        && marker?.level ?? 1 > 0 && marker?.is_ordered != true && marker?.source_start ?? 0 >= 0
        && quote?.inset ?? 0 >= 0 && quoted?.is_start ?? true && quote?.is_open != true
}

func cellAlignments() -> [RmdCellAlignment] {
    [
        RMD_CELL_ALIGNMENT_START, RMD_CELL_ALIGNMENT_LEFT, RMD_CELL_ALIGNMENT_CENTER,
        RMD_CELL_ALIGNMENT_RIGHT,
    ]
}

/// Returns whether a text has runs and paragraphs, and formulas, images, shapes and cells inside
/// it.
private func holdsRuns(_ contents: RmdAttributedTextContents) -> Bool {
    let run: RmdTextRun? = contents.run_count > 0 ? contents.runs?.pointee : nil
    let paragraphs: RmdStyledParagraphs? =
        contents.styled_paragraph_count > 0 ? contents.styled_paragraphs?.pointee : nil
    let formula: RmdTextFormula? = contents.formula_count > 0 ? contents.formulas?.pointee : nil
    let attachment: RmdTextAttachment? =
        contents.attachment_count > 0 ? contents.attachments?.pointee : nil
    let shape: RmdTextShape? = contents.shape_count > 0 ? contents.shapes?.pointee : nil
    let cell: RmdCellText? = contents.cell_count > 0 ? contents.cells?.pointee : nil
    let padding: Double = contents.left_padding + contents.right_padding
    let ends: [UInt32] = [run?.end, paragraphs?.end, formula?.end, attachment?.offset, cell?.end]
        .compactMap(\.self)
    return ends.allSatisfy { Int($0) <= contents.text_length } && padding >= 0
        && contents.text?.pointee != 0 && run?.is_struck != run?.is_underlined
        && formula?.shows_source != true && shape?.ascent ?? 1 > 0 && shape?.start ?? 0 >= 0
        && cellAlignments().contains(cell?.alignment ?? RMD_CELL_ALIGNMENT_START)
}

func callEveryDocumentExport(parser: OpaquePointer?, text: [UInt8]) -> [RmdStatus] {
    var content: OpaquePointer?
    var element: OpaquePointer?
    var change = RmdDocumentContentChange()
    var contents = RmdTextElementContents()
    var isEqual: Bool = false
    var excerpt: OpaquePointer?
    var statuses: [RmdStatus] = [
        rmd_document_content_create(&content),
        rmd_document_content_update(content, parser, &change),
        rmd_document_content_show_waiting_text(content, &change),
        rmd_document_content_show_plain_text(content, text, text.count, &change),
    ]
    let part: RmdChangedPart? = change.part_count > 0 ? change.parts?.pointee : nil
    let removed: UInt64? = change.removed_count > 0 ? change.removed?.pointee : nil
    let isPlainText = (part?.id ?? removed ?? 0) & RMD_PLAIN_TEXT_PART != 0
    let block: UInt64 = (part?.id ?? 0) & (1 << RMD_PART_BLOCK_BITS - 1)
    statuses += [
        rmd_document_content_element(
            content,
            part?.index ?? 0,
            Int(part?.first_element ?? 0),
            &element
        ),
        rmd_text_element_contents(element, &contents),
        rmd_text_element_is_equal(element, element, &isEqual),
    ]
    var copy: OpaquePointer?
    var update: OpaquePointer?
    statuses += [
        rmd_text_element_copy(element, &copy),
        rmd_text_element_free(&copy),
        rmd_document_update_create(content, &update),
    ]
    statuses += callEveryDocumentLayoutExport(update: update)
    statuses.append(rmd_document_update_free(&update))
    let elements: [OpaquePointer?] = [element]
    let formats: [RmdExportFormat] = [RMD_EXPORT_MARKDOWN, RMD_EXPORT_HTML]
    let start = contents.text_start
    let end = start + UInt32(contents.text_length)
    for format in formats {
        statuses += [
            rmd_text_elements_export(elements, elements.count, start, end, format, &excerpt),
            rmd_buffer_free(&excerpt),
        ]
    }
    let record: RmdRecord? = contents.records?.pointee
    let container: RmdContainer? = contents.containers?.pointee
    let cut: RmdCutContainer? = contents.cuts?.pointee
    let showsWaitingText = (record?.flags ?? 0) & UInt16(RMD_RECORD_SHOWS_WAITING_TEXT) != 0
    let numbers: [UInt32] = [
        record?.values.0 ?? 0, container?.record ?? 0, cut?.first_position ?? 0,
        change.waiting_start, part?.first_record ?? 0, part?.same_element_count ?? 0,
        UInt32(RMD_LINES_PER_ELEMENT),
    ]
    let isKnown =
        partContents().contains(contents.content)
        && partChanges().contains(part?.change ?? RMD_PART_NEW)
        && recordKinds().contains(record?.kind ?? RmdRecordKind(RMD_RECORD_TEXT))
    statuses += [
        isKnown && isEqual && isPlainText && !showsWaitingText && block < UInt64(numbers.count)
            ? RMD_OK : RMD_INVALID_ARGUMENT,
        rmd_text_element_free(&element),
        rmd_document_content_free(&content),
    ]
    return statuses
}

func cardKinds() -> [RmdCardKind] {
    [RMD_CARD_NONE, RMD_CARD_CODE, RMD_CARD_TABLE, RMD_CARD_FORMULA]
}

func codeViewKinds() -> [RmdCodeViewKind] {
    [RMD_CODE_VIEW_NONE, RMD_CODE_VIEW_WHEN_CLOSED, RMD_CODE_VIEW_LIVE]
}

func codeEventKinds() -> [RmdCodeEventKind] {
    [
        RMD_CODE_EVENT_VIEW_ADDED, RMD_CODE_EVENT_VIEW_REMOVED, RMD_CODE_EVENT_CODE_CHANGED,
        RMD_CODE_EVENT_CLOSED, RMD_CODE_EVENT_COLORS_DROPPED,
    ]
}

private func documentStyleValues() -> RmdDocumentStyleValues {
    let text = RmdTextMetrics(
        point_size: 17,
        line_height: 22,
        paragraph_spacing: 0,
        block_spacing: 12
    )
    let padding = RmdPadding(top: 0, left: 0, bottom: 0, right: 0)
    let block = RmdBlockStyle(padding: padding, spacing_below: 12, has_background: false)
    return RmdDocumentStyleValues(
        body: text,
        table: text,
        quoted_table: text,
        code: text,
        cell_padding: padding,
        row_border_width: 1,
        letter_height: 18,
        thematic_break_height: 1,
        code_header_baseline: .nan,
        drawing_shift: 0.5,
        headings: (block, block, block, block, block, block),
        code_block: block,
        formula: block,
        table_block: block,
        thematic_break: block,
        other: block,
        text_size: 3
    )
}

private func documentCallbacks(of host: LayoutHost) -> RmdDocumentCallbacks {
    let imageSize: RmdEstimatedImageSizeCallback = {
        _,
        element,
        image,
        maximumWidth,
        lineHeight,
        textSize,
        width,
        height in
        width?.pointee = maximumWidth + Double(image)
        height?.pointee = lineHeight + Double(textSize)
        return element != nil
    }
    let codeView: RmdCodeViewCallback = { _, language, length in
        language != nil && length > 0 ? RMD_CODE_VIEW_LIVE : RMD_CODE_VIEW_NONE
    }
    let appearance: RmdAppearanceCallback = { _, block, version in block ^ version }
    return RmdDocumentCallbacks(
        layout: host.makeCallbacks(),
        estimated_image_size: imageSize,
        code_view: codeView,
        appearance: appearance,
        release_context: { _ in }
    )
}

private func callEveryDocumentLayoutExport(update: OpaquePointer?) -> [RmdStatus] {
    let colors = UnsafeBufferPointer<RmdCodeColor>(start: nil, count: 0)
    let host = LayoutHost(state: nil, style: nil, codeColors: colors)
    defer { withExtendedLifetime(host) {} }
    var values = documentStyleValues()
    var callbacks = documentCallbacks(of: host)
    var style: OpaquePointer?
    var layout: OpaquePointer?
    var statuses: [RmdStatus] = [
        rmd_document_style_create(&values, nil, { _ in }, &style),
        rmd_document_layout_create(370, style, &callbacks, &layout),
    ]
    statuses += changeEveryPart(of: layout, update: update, style: style)
    statuses += layOutBlocks(of: layout) + callEveryCodeExport(layout)
    statuses += readEveryBlock(of: layout) + readEveryFragment(of: layout)
    return statuses + [
        rmd_document_layout_free(&layout),
        rmd_document_style_free(&style),
    ]
}

private func changeEveryPart(
    of layout: OpaquePointer?,
    update: OpaquePointer?,
    style: OpaquePointer?
) -> [RmdStatus] {
    var change = RmdDocumentLayoutChange()
    var height: Double = 0
    let counts = RmdTextCounts(half_ems: 10, lines: 1, paragraphs: 1)
    let first = RmdFragmentId(block: 1, version: 1, element: 0)
    var area = RmdVisibleArea(
        anchor: 0,
        height: 700,
        scroll_end_start: 1,
        scroll_end_end: 0,
        has_selection: true,
        first_selected: first,
        last_selected: first
    )
    let kept: [RmdKeptFragments] = [
        RMD_KEPT_FRAGMENTS_ALL, RMD_KEPT_FRAGMENTS_SELECTED_OR_LONG, RMD_KEPT_FRAGMENTS_NONE,
    ]
    let widths = kept.map { kept in
        rmd_document_layout_set_width_and_style(layout, 320, style, kept, &change)
    }
    let statuses: [RmdStatus] = [
        rmd_document_layout_wait_for_blocks(layout, counts, &change),
        rmd_document_layout_apply(layout, update, true, false, &change),
        rmd_document_layout_wait_for_edit(layout),
        rmd_document_layout_set_visible_area(layout, &area),
        rmd_document_layout_height_at_width(layout, 320, kept[0], &height),
        rmd_document_layout_keep_heights_off_screen(layout),
        rmd_document_layout_update_heights_off_screen(layout, &change),
        rmd_document_layout_images_changed(layout, &change),
    ]
    let isKnown = change.anchor_shift.isNaN && change.earlier_height.isNaN && height >= 0
    return widths + statuses + [isKnown ? RMD_OK : RMD_INVALID_ARGUMENT]
}

private func layOutBlocks(of layout: OpaquePointer?) -> [RmdStatus] {
    var change = RmdDocumentLayoutChange()
    var options = RmdVisibleAreaOptions(
        longest_element: 2_048,
        follows_anchor: true,
        is_shared: false
    )
    var recent: OpaquePointer?
    var other: OpaquePointer?
    var job: OpaquePointer?
    var dropped: OpaquePointer?
    var byteCount: Int = 0
    var isEstimated: Bool = false
    var isEmpty: Bool = false
    return [
        rmd_document_layout_layout_visible(layout, 0, 700, &options, &change),
        rmd_recent_layouts_create(&recent),
        rmd_recent_layouts_create(&other),
        rmd_document_layout_layout_from_top(layout, recent, &change),
        rmd_document_layout_did_draw(layout),
        rmd_document_layout_take_job(layout, false, &job),
        rmd_document_layout_install(layout, job, &change),
        rmd_layout_job_free(&job),
        rmd_document_layout_did_show_first_screen(layout, readState(of: layout).generation),
        rmd_document_layout_is_height_estimated(layout, &isEstimated),
        rmd_document_layout_share_blocks(layout, other, &byteCount),
        rmd_recent_layouts_add(recent, other),
        rmd_recent_layouts_free(&other),
        rmd_recent_layouts_free(&recent),
        rmd_document_layout_take_dropped(layout, &dropped, &byteCount),
        rmd_dropped_layouts_release_next(dropped, &byteCount, &isEmpty),
        rmd_dropped_layouts_free(&dropped),
    ]
}

private func readState(of layout: OpaquePointer?) -> RmdDocumentLayoutState {
    var state = RmdDocumentLayoutState()
    _ = rmd_document_layout_state(layout, &state)
    let places: [Double] = [state.width, state.height, state.anchor, state.pixel_origin]
    let counts: [UInt64] = [state.revision, state.update_count, state.reset_count]
    let flags: [Bool] = [
        state.last_reset_removed_anchor, state.waits_for_text, state.has_waiting_blocks,
        state.needs_job, state.needs_first_layout, state.goes_on_from_top,
        state.waits_for_first_screen, state.keeps_heights_off_screen, state.has_events,
        state.has_dropped,
    ]
    let isKnown = places.allSatisfy(\.isFinite) && counts.allSatisfy { $0 < .max }
    return isKnown && flags.contains(false) ? state : RmdDocumentLayoutState()
}

private func callEveryCodeExport(_ layout: OpaquePointer?) -> [RmdStatus] {
    var change = RmdDocumentLayoutChange()
    let heights = [RmdViewHeight(block: 1, height: 40)]
    let blocks: [UInt64] = [1]
    var events = [RmdCodeEvent](repeating: RmdCodeEvent(), count: 4)
    var count: Int = 0
    let statuses: [RmdStatus] = [
        rmd_document_layout_code_views_changed(layout, true, &change),
        rmd_document_layout_view_is_ready(layout, 1, 1, &change),
        rmd_document_layout_set_view_heights(layout, heights, heights.count, &change),
        rmd_document_layout_measure_views_again(layout, blocks, blocks.count, &change),
        rmd_document_layout_set_highlighted_lines(layout, 1, true, 3),
        rmd_document_layout_code_colors_changed(layout, 1, 0, true),
        rmd_document_layout_take_events(layout, &events, events.count, &count),
    ]
    let isKnown = events.prefix(count).allSatisfy { event in
        codeEventKinds().contains(event.kind) && codeViewKinds().contains(event.view)
            && event.block | event.serial | UInt64(event.line) < .max
    }
    return statuses + [isKnown ? RMD_OK : RMD_INVALID_ARGUMENT]
}

private func readEveryBlock(of layout: OpaquePointer?) -> [RmdStatus] {
    var blocks = [RmdPlacedBlock](repeating: RmdPlacedBlock(), count: 4)
    var rules = [RmdQuoteRule](repeating: RmdQuoteRule(), count: 4)
    var place = RmdCardPlace()
    var element: OpaquePointer?
    var needsLayout: Bool = false
    var hasLayout: Bool = false
    var count: Int = 0
    let statuses: [RmdStatus] = [
        rmd_document_layout_needs_layout(layout, 0, 700, &needsLayout),
        rmd_document_layout_has_current_layout(layout, 0, 700, &hasLayout),
        rmd_document_layout_blocks(layout, 0, 700, 1, &blocks, blocks.count, &count),
        rmd_document_layout_block(layout, 1, &blocks[0]),
        rmd_document_layout_element(layout, 1, 0, &element),
        rmd_text_element_free(&element),
        rmd_document_layout_card_place(layout, 1, &place, &rules, rules.count, &count),
    ]
    let block = blocks[0]
    let heights: [Double] = [
        block.top, block.height, block.estimate, block.top_padding, block.bottom_padding,
        block.marker_height, place.left, place.right, place.leading_inset, rules[0].distance,
    ]
    let counts: [Int] = [
        block.index, block.first_fragment, block.fragment_count, block.element_count,
        Int(block.heading_level), Int(rules[0].record),
    ]
    let flags: [Bool] = [
        block.is_in_view, block.shows_latest_text, block.is_finished, place.is_right_to_left,
        place.needs_height,
    ]
    let isKnown =
        cardKinds().contains(block.card) && partContents().contains(block.content)
        && heights.allSatisfy(\.isFinite) && counts.allSatisfy { $0 >= 0 }
        && (block.kind == 0 || recordKinds().contains(block.kind)) && flags.contains(false)
        && block.id <= block.version && !block.fragments_width.isInfinite && block.style == nil
    return statuses + [isKnown ? RMD_OK : RMD_INVALID_ARGUMENT]
}

private func readEveryFragment(of layout: OpaquePointer?) -> [RmdStatus] {
    var fragments = [RmdPlacedFragment](repeating: RmdPlacedFragment(), count: 4)
    var count: Int = 0
    var id = RmdFragmentId(block: 1, version: 1, element: 0)
    let statuses: [RmdStatus] = [
        rmd_document_layout_fragments(layout, 0, 700, true, &fragments, fragments.count, &count),
        rmd_document_layout_block_fragments(layout, 1, &fragments, fragments.count, &count),
        rmd_document_layout_fragment(layout, id, &fragments[0]),
        rmd_document_layout_fragment_below(layout, &id, &fragments[0]),
        rmd_document_layout_fragment_above(layout, nil, &fragments[0]),
    ]
    let fragment = fragments[0]
    let isKnown =
        fragment.object == nil && fragment.serial == 0 && fragment.top >= 0
        && fragment.id.element == 0 && fragment.heading_level <= 6 && !fragment.is_marker
        && cardKinds().contains(fragment.card)
    return statuses + [isKnown ? RMD_OK : RMD_INVALID_ARGUMENT]
}
