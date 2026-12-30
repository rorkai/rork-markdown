import Testing

@testable import RorkMarkdown

/// Work whose pieces each take two milliseconds of a time that the test sets.
@MainActor
private final class TimedWork: IdleWork {
    static let duration = 0.002

    private(set) var pieces = 0
    private let count: Int
    private let work: () -> Void

    init(pieces count: Int, work: @escaping () -> Void) {
        self.count = count
        self.work = work
    }

    var isWaiting: Bool {
        pieces < count
    }

    func doNextPiece() {
        pieces += 1
        work()
    }

    /// Returns how many pieces some works have done together.
    static func pieces(of works: [TimedWork]) -> Int {
        works.reduce(0) { $0 + $1.pieces }
    }
}

@MainActor
@Test("Turns of the main run loop in one frame share the time that the queue may take")
func turnsShareTheTimeOfTheirFrame() {
    var time = 0.0
    let queue = IdleQueue(now: { time })
    func addWork(_ count: Int) -> [TimedWork] {
        let works = (0..<count).map { _ in TimedWork(pieces: 1) { time += TimedWork.duration } }
        for work in works {
            queue.add(work)
        }
        return works
    }

    queue.startTurn()
    let first = addWork(4)
    queue.doWaitingWork()
    #expect(TimedWork.pieces(of: first) == 2)

    time = 0.005
    queue.startTurn()
    queue.doWaitingWork()
    #expect(TimedWork.pieces(of: first) == 2)

    time = 0.009
    queue.startTurn()
    queue.doWaitingWork()
    #expect(TimedWork.pieces(of: first) == 4)
    #expect(!queue.hasWaitingWork)

    time = 0.014
    queue.startTurn()
    let second = addWork(1)
    queue.doWaitingWork()
    #expect(
        TimedWork.pieces(of: second) == 0,
        "New work in the same frame gets no time of its own."
    )

    time = 0.018
    queue.startTurn()
    queue.doWaitingWork()
    #expect(TimedWork.pieces(of: second) == 1)
}

@MainActor
@Test(
    "The queue gets time in each frame at 120 Hz, and twice in each frame at 60 Hz",
    arguments: [[0.0, 0.0083, 0.0167, 0.025], [0.0, 0.009, 0.0167, 0.0257]]
)
func eachFrameGetsTime(turns: [Double]) {
    var time = 0.0
    let queue = IdleQueue(now: { time })
    let works = (0..<12).map { _ in TimedWork(pieces: 1) { time += TimedWork.duration } }
    for work in works {
        queue.add(work)
    }
    var pieces: [Int] = []
    for turn in turns {
        let done = TimedWork.pieces(of: works)
        time = turn
        queue.startTurn()
        queue.doWaitingWork()
        pieces.append(TimedWork.pieces(of: works) - done)
    }
    #expect(pieces == [2, 2, 2, 2])
}

@MainActor
@Test("Work goes on slowly while no frame has time left for it")
func workGoesOnInFullFrames() {
    var time = 0.0
    let queue = IdleQueue(now: { time })
    let works = (0..<4).map { _ in TimedWork(pieces: 1) { time += TimedWork.duration } }
    for work in works {
        queue.add(work)
    }
    var framesWithWork: [Int] = []
    for frame in 0..<30 {
        let done = TimedWork.pieces(of: works)
        time = Double(frame) / 120
        queue.startTurn()
        time += 0.005
        queue.doWaitingWork()
        let pieces = TimedWork.pieces(of: works) - done
        #expect(pieces <= 1)
        if pieces > 0 {
            framesWithWork.append(frame)
        }
    }
    #expect(framesWithWork == [12, 25])
}
