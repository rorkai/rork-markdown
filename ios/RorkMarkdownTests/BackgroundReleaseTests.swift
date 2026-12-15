import RorkMarkdown
import Synchronization
import Testing

@Test("A release frees nothing while a parse or layout job runs, and frees everything once it ends")
@MainActor
func releaseWaitsForRunningJobs() async {
    let queue = ManualQueue()
    let release = BackgroundRelease(limit: 100) { queue.add($0) }
    let objects = await release.pausing {
        let objects = handOver(3, to: release)
        queue.runAll()
        #expect(objects.allSatisfy { $0.object != nil })
        return objects
    }
    queue.runAll()
    #expect(objects.allSatisfy { $0.object == nil })
}

@Test("A release that holds more than its limit while a job runs frees down to the limit")
@MainActor
func releaseFreesDownToItsLimit() async {
    let queue = ManualQueue()
    let release = BackgroundRelease(limit: 2) { queue.add($0) }
    let objects = await release.pausing {
        let objects = handOver(5, to: release)
        queue.runAll()
        #expect(objects.count { $0.object != nil } == 2)
        return objects
    }
    queue.runAll()
    #expect(objects.allSatisfy { $0.object == nil })
}

@Test("Low memory frees everything a release holds while a job runs, and later releases wait again")
@MainActor
func lowMemoryFreesEverything() async {
    let queue = ManualQueue()
    let release = BackgroundRelease(limit: 100) { queue.add($0) }
    release.memoryRunsLow()
    await release.pausing {
        let early = handOver(1, to: release)
        queue.runAll()
        #expect(early.allSatisfy { $0.object != nil })
        let objects = handOver(3, to: release)
        release.memoryRunsLow()
        queue.runAll()
        #expect(objects.allSatisfy { $0.object == nil })
        let later = handOver(1, to: release)
        queue.runAll()
        #expect(later.allSatisfy { $0.object != nil })
    }
    queue.runAll()
}

@Test("A block counts the memory of its source, its link destinations and its TextKit objects")
func blockCountsWhatItKeeps() throws {
    let destination = "https://example.com/" + String(repeating: "a", count: 10_000)
    let links = TestDocument([
        .paragraph((0..<31).flatMap { _ in [.link(destination, [.text("a")]), .text(" ")] })
    ])
    let block = try #require(links.blocks.first)
    let destinations = 31 * destination.utf8.count
    let units = LayoutUnits(of: block, source: links.source)
    #expect(units.retainedBytes >= 2 * links.source.count + destinations)
    let layout = BlockLayout(
        block: block,
        source: SourceSpan(links.source),
        style: TextSize.standard.style,
        width: LayoutSample.width
    )
    #expect(layout.retainedBytes >= destinations)
    let short = TestDocument.paragraph("a")
    let shortLayout = BlockLayout(
        block: try #require(short.blocks.first),
        source: SourceSpan(short.source),
        style: TextSize.standard.style,
        width: LayoutSample.width
    )
    #expect(shortLayout.retainedBytes >= 4_096)
}

private final class Tracked {}

private struct WeakReference {
    weak var object: Tracked?
}

/// Hands new objects to a release and returns weak references to them, so that only the release
/// holds them.
private func handOver(_ count: Int, to release: BackgroundRelease) -> [WeakReference] {
    let objects = (0..<count).map { _ in Tracked() }
    let references = objects.map { WeakReference(object: $0) }
    release.release(consume objects) { _ in 1 }
    return references
}

/// Holds the work that a release schedules until the test runs it.
private final class ManualQueue: Sendable {
    private let blocks = Mutex<[@Sendable () -> Void]>([])

    func add(_ block: @escaping @Sendable () -> Void) {
        blocks.withLock { $0.append(block) }
    }

    func runAll() {
        while let block = blocks.withLock({ $0.isEmpty ? nil : $0.removeFirst() }) {
            block()
        }
    }
}
