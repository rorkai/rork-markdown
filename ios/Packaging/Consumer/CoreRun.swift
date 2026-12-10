#if CORE
    import CRorkMarkdown
#endif
import Darwin
import Foundation

/// The parts of a packaging run that call the core, which the stream-only baseline skips.
enum CoreRun {
    /// Makes `rmd_append` panic on one parser, then checks that the parser is poisoned and that a
    /// new parser works.
    static func panicAndRecover() -> String {
        #if CORE
            let text = Array("# Title\n\nSome *text*.\n".utf8)
            var parser: OpaquePointer?
            var buffer: OpaquePointer?
            guard rmd_create(0, &parser) == RMD_OK else {
                return "create-failed"
            }
            setenv(PanicChecks.variable, "rmd_append", 1)
            let status = rmd_append(parser, text, text.count, &buffer)
            unsetenv(PanicChecks.variable)
            let poisoned = rmd_append(parser, text, text.count, &buffer)
            _ = rmd_free(&parser)
            guard status == RMD_PANIC, buffer == nil else {
                return "not-caught-\(describe(status))"
            }
            guard poisoned == RMD_POISONED else {
                return "not-poisoned-\(describe(poisoned))"
            }
            var fresh: OpaquePointer?
            guard rmd_create(0, &fresh) == RMD_OK,
                rmd_append(fresh, text, text.count, &buffer) == RMD_OK,
                rmd_buffer_release(&buffer) == RMD_OK,
                rmd_free(&fresh) == RMD_OK
            else {
                return "no-recovery"
            }
            return "recovered"
        #else
            return "skipped"
        #endif
    }

    /// Runs the panic checks and returns their summary line, after a line for each failed export.
    static func panicChecks() -> String {
        #if CORE
            let checks = PanicChecks.run()
            for check in checks where !check.passed {
                Harness.report(
                    "PANIC FAIL \(check.export) \(check.failures.joined(separator: ", "))"
                )
            }
            let passed = checks.filter(\.passed).count
            return "PANICS app=\(Harness.app) passed=\(passed)/\(checks.count)"
        #else
            return "PANICS app=\(Harness.app) skipped"
        #endif
    }

    /// Times the bare call and the empty append in batches of 1,000 calls.
    ///
    /// Each batch subtracts the median time of an empty batch, which holds the timer's own cost,
    /// and the result is the time of one call in nanoseconds.
    static func bench() -> String {
        #if CORE
            let stored = UserDefaults.standard.integer(forKey: "batches")
            let batches = stored > 0 ? stored : 200
            let thermalStart = Harness.thermal
            var parser: OpaquePointer?
            guard rmd_create(0, &parser) == RMD_OK else {
                return "BENCH app=\(Harness.app) error=create-failed"
            }
            let empty = batchTimes(batches) { 0 }
            let crossing = batchTimes(batches) {
                var sum: UInt32 = 0
                for _ in 0..<1000 {
                    sum &+= rmd_abi_version()
                }
                return sum
            }
            let append = batchTimes(batches) {
                var sum: UInt32 = 0
                var buffer: OpaquePointer?
                for _ in 0..<1000 {
                    sum &+= rmd_append(parser, nil, 0, &buffer)
                }
                return sum
            }
            _ = rmd_free(&parser)
            let overhead = percentile(empty, 0.5)
            let fields =
                ["BENCH app=\(Harness.app) batches=\(batches)"]
                + summary("crossing", crossing, overhead)
                + summary("empty_append", append, overhead)
                + ["thermal_start=\(thermalStart)", "thermal_end=\(Harness.thermal)"]
            return fields.joined(separator: " ")
        #else
            return "BENCH app=\(Harness.app) skipped"
        #endif
    }

    private static func batchTimes(_ batches: Int, _ body: () -> UInt32) -> [Double] {
        var times: [Double] = []
        times.reserveCapacity(batches)
        var sink: UInt32 = 0
        for _ in 0..<batches {
            let start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            sink &+= body()
            let end = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            times.append(Double(end - start))
        }
        if sink == UInt32.max {
            Harness.report("BENCH sink=\(sink)")
        }
        return times
    }

    private static func summary(_ name: String, _ times: [Double], _ overhead: Double) -> [String] {
        let perCall = times.map { max($0 - overhead, 0) / 1000 }
        return [
            String(format: "\(name)_ns_p50=%.2f", percentile(perCall, 0.5)),
            String(format: "\(name)_ns_p99=%.2f", percentile(perCall, 0.99)),
            String(format: "\(name)_ns_min=%.2f", perCall.min() ?? 0),
            String(format: "\(name)_ns_max=%.2f", perCall.max() ?? 0),
        ]
    }

    private static func percentile(_ values: [Double], _ fraction: Double) -> Double {
        let sorted = values.sorted()
        guard !sorted.isEmpty else {
            return 0
        }
        let index = Int((Double(sorted.count - 1) * fraction).rounded())
        return sorted[index]
    }
}
