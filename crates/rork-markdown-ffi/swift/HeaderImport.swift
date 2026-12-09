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

func callEveryExport() -> [RmdStatus] {
    let version: UInt32 = rmd_abi_version()
    var parser: OpaquePointer?
    var buffer: OpaquePointer?
    var bytes: UnsafePointer<UInt8>?
    var length = 0
    var message = [UInt8](repeating: 0, count: 64)
    let messageCapacity = message.count
    return [
        version == RMD_ABI_VERSION ? RMD_OK : RMD_UNSUPPORTED,
        rmd_create(0, &parser),
        rmd_append(parser, nil, 0, &buffer),
        rmd_finish(parser, &buffer),
        rmd_reset(parser, 2, nil, 0, &buffer),
        rmd_snapshot(parser, &buffer),
        rmd_export(parser, 0, 0, RMD_EXPORT_PLAIN_TEXT, &buffer),
        rmd_export(parser, 0, 0, RMD_EXPORT_HTML, &buffer),
        rmd_buffer_bytes(buffer, &bytes, &length),
        rmd_last_error(parser, &message, messageCapacity, &length),
        rmd_buffer_release(&buffer),
        rmd_free(&parser),
    ]
}
