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
    default: "unknown"
    }
}

func callEveryExport(text: [UInt8], generation: UInt64, start: UInt32, end: UInt32) -> [RmdStatus] {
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
    let formats: [RmdExportFormat] = [RMD_EXPORT_PLAIN_TEXT, RMD_EXPORT_HTML]
    return [
        version == RMD_ABI_VERSION ? RMD_OK : RMD_UNSUPPORTED,
        rmd_parser_create(flags, &parser),
        rmd_parser_append(parser, text, textCount, &buffer),
        rmd_parser_finish(parser, &buffer),
        rmd_parser_reset(parser, generation, text, textCount, &buffer),
        rmd_parser_snapshot(parser, &buffer),
        rmd_parser_export(parser, start, end, formats[0], &buffer),
        rmd_parser_export(parser, start, end, formats[1], &buffer),
        rmd_buffer_bytes(buffer, &bytes, &length),
        rmd_parser_last_error(parser, &message, messageCapacity, &length),
        rmd_buffer_free(&buffer),
        rmd_parser_free(&parser),
    ]
}
