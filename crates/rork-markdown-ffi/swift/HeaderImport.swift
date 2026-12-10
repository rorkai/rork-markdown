func describe(_ status: RmdStatus) -> String {
    switch status {
    case RMD_OK: "ok"
    case RMD_NO_CHANGE: "no change"
    case RMD_BUSY: "busy"
    case RMD_INVALID: "invalid"
    case RMD_SNAPSHOT_SERVED: "snapshot served"
    case RMD_POISONED: "poisoned"
    case RMD_PANIC: "panic"
    case RMD_UNSUPPORTED: "unsupported"
    default: "unknown"
    }
}

func callEveryExport(text: [UInt8], generation: UInt64, start: UInt32, end: UInt32) -> [RmdStatus] {
    let version: UInt32 = rmd_abi_version()
    let flags: UInt32 = 0
    let textCount: Int = text.count
    var parser: OpaquePointer?
    var buffer: OpaquePointer?
    var bytes: UnsafePointer<UInt8>?
    var length: Int = 0
    var message = [UInt8](repeating: 0, count: 64)
    let messageCapacity: Int = message.count
    return [
        version == RMD_ABI_VERSION ? RMD_OK : RMD_UNSUPPORTED,
        rmd_create(flags, &parser),
        rmd_append(parser, text, textCount, &buffer),
        rmd_finish(parser, &buffer),
        rmd_reset(parser, generation, text, textCount, &buffer),
        rmd_snapshot(parser, &buffer),
        rmd_export(parser, start, end, RMD_EXPORT_PLAIN_TEXT, &buffer),
        rmd_export(parser, start, end, RMD_EXPORT_HTML, &buffer),
        rmd_buffer_bytes(buffer, &bytes, &length),
        rmd_last_error(parser, &message, messageCapacity, &length),
        rmd_buffer_release(&buffer),
        rmd_free(&parser),
    ]
}
