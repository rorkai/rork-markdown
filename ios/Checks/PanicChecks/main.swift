import Darwin

let checks = PanicChecks.run()
for check in checks {
    if check.passed {
        print("pass \(check.export)")
    } else {
        print("FAIL \(check.export): \(check.failures.joined(separator: ", "))")
    }
}
let passed = checks.filter(\.passed).count
print("\(passed) of \(checks.count) exports met their panic postconditions")
exit(passed == checks.count ? 0 : 1)
