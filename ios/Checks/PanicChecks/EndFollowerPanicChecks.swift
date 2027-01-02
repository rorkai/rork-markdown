import CRorkMarkdown

/// Panics in the exports that decide whether a reader follows the end of a scroll view.
extension PanicChecks {
    static func endFollowerChecks() -> [PanicCheck] {
        [endFollowerCreate()] + followerCalls.map { poisoningCall($0) } + [endFollowerFree()]
    }

    /// An export that takes a follower.
    private struct FollowerCall {
        let name: String

        /// Calls the export with an output that holds something, and returns whether it emptied it.
        let call: (OpaquePointer?) -> (status: RmdStatus, isEmpty: Bool)

        init(_ name: String, _ call: @escaping (OpaquePointer?) -> (RmdStatus, Bool)) {
            self.name = "rmd_end_follower_\(name)"
            self.call = call
        }
    }

    private static func question(
        _ name: String,
        _ call: @escaping (OpaquePointer?, UnsafeMutablePointer<Bool>) -> RmdStatus
    ) -> FollowerCall {
        FollowerCall(name) { follower in
            var answer = true
            let status = call(follower, &answer)
            return (status, !answer)
        }
    }

    private static var followerCalls: [FollowerCall] {
        [
            FollowerCall("set_glides") { (rmd_end_follower_set_glides($0, false), true) },
            FollowerCall("handle") { follower in
                let event = RmdScrollEvent(RMD_SCROLL_EVENT_TEXT_GREW)
                return (rmd_end_follower_handle(follower, event, 0), true)
            },
            FollowerCall("return_to_end") { (rmd_end_follower_return_to_end($0), true) },
            FollowerCall("step") { follower in
                let end = RmdEndDistance(height: 100, reachable_height: 100, is_exact: true)
                var distance = 1.0
                let status = rmd_end_follower_step(follower, end, 600, 0, &distance)
                return (status, distance == 0)
            },
            FollowerCall("step_to_item") { follower in
                var distance = 1.0
                let status = rmd_end_follower_step_to_item(follower, 100, 600, 0, &distance)
                return (status, distance == 0)
            },
            question("follows_end") { rmd_end_follower_follows_end($0, $1) },
            question("follows_other_content") {
                rmd_end_follower_follows_other_content($0, $1)
            },
            question("stays_at_end") { rmd_end_follower_stays_at_end($0, $1) },
            question("needs_frame") { rmd_end_follower_needs_frame($0, $1) },
        ]
    }

    /// Checks that a panic of a call poisons its follower for every other call.
    private static func poisoningCall(_ panickingCall: FollowerCall) -> PanicCheck {
        var check = Expectations(export: panickingCall.name)
        var follower: OpaquePointer?
        guard rmd_end_follower_create(1, &follower) == RMD_OK else {
            return check.failing("could not create a follower before the check")
        }
        let (status, isEmpty) = panicking(in: check.export) { panickingCall.call(follower) }
        check.expect(status, RMD_PANIC)
        check.expect(isEmpty, "left something in its output")
        for other in followerCalls {
            let (later, isEmpty) = other.call(follower)
            check.expect(
                later == RMD_POISONED && isEmpty,
                "\(other.name) returned \(describe(later)) on the poisoned follower"
            )
        }
        check.expect(
            rmd_end_follower_free(&follower) == RMD_OK,
            "left a follower that rmd_end_follower_free refused"
        )
        return check.result
    }

    private static func endFollowerCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_end_follower_create")
        var follower = unwritten
        let status = panicking(in: check.export) { rmd_end_follower_create(1, &follower) }
        check.expect(status, RMD_PANIC)
        check.expect(follower == nil, "left a follower in its output")
        check.expect(
            rmd_end_follower_create(1, &follower) == RMD_OK,
            "failed once the panic was over"
        )
        _ = rmd_end_follower_free(&follower)
        return check.result
    }

    private static func endFollowerFree() -> PanicCheck {
        var check = Expectations(export: "rmd_end_follower_free")
        var follower: OpaquePointer?
        guard rmd_end_follower_create(1, &follower) == RMD_OK else {
            return check.failing("could not create a follower before the check")
        }
        let status = panicking(in: check.export) { rmd_end_follower_free(&follower) }
        check.expect(status, RMD_PANIC)
        check.expect(follower == nil, "left the caller's pointer set")
        check.expect(rmd_end_follower_free(&follower) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }
}
