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
}

@MainActor
@Test("Turns of the main run loop in one frame share the time that the queue may take")
func turnsShareTheTimeOfTheirFrame() {
    var time = 0.0
    let frames = Frames()
    let queue = IdleQueue(now: { time }, nextFrame: { frames.schedule($0) })
    func addWork(_ count: Int) -> [TimedWork] {
        let works = (0..<count).map { _ in TimedWork(pieces: 1) { time += TimedWork.duration } }
        for work in works {
            queue.add(work)
        }
        return works
    }
    func piecesDone(_ works: [TimedWork]) -> Int {
        works.map(\.pieces).reduce(0, +)
    }

    queue.startTurn()
    let first = addWork(4)
    queue.doWaitingWork()
    #expect(piecesDone(first) == 2)

    time = 0.005
    queue.startTurn()
    queue.doWaitingWork()
    #expect(piecesDone(first) == 2)

    time = 0.009
    queue.startTurn()
    frames.run()
    queue.doWaitingWork()
    #expect(piecesDone(first) == 4)
    #expect(!queue.hasWaitingWork)

    time = 0.014
    queue.startTurn()
    let second = addWork(1)
    queue.doWaitingWork()
    #expect(piecesDone(second) == 0, "New work in the same frame gets no time of its own.")

    time = 0.018
    queue.startTurn()
    frames.run()
    queue.doWaitingWork()
    #expect(piecesDone(second) == 1)
}

@MainActor
@Test("Work that runs in the frame before the queue's turn counts for the time of the frame")
func earlierWorkOfTheFrameCounts() {
    var time = 0.0
    let frames = Frames()
    let queue = IdleQueue(now: { time }, nextFrame: { frames.schedule($0) })
    let work = TimedWork(pieces: 1) {}
    frames.schedule { time += 0.005 }

    time = 0.006
    queue.startTurn()
    queue.add(work)
    time = 0.011
    queue.doWaitingWork()
    #expect(work.pieces == 0)

    time = 0.014
    queue.startTurn()
    frames.run()
    queue.doWaitingWork()
    #expect(work.pieces == 0)

    time = 0.022
    queue.startTurn()
    frames.run()
    queue.doWaitingWork()
    #expect(work.pieces == 1)
}

@MainActor
@Test("Each frame of a scroll at 120 Hz gets time if the display link fires in every second one")
func framesBetweenDisplayLinkCallsGetTime() {
    var time = 0.0
    let frames = Frames()
    let queue = IdleQueue(now: { time }, nextFrame: { frames.schedule($0) })
    let works = (0..<12).map { _ in TimedWork(pieces: 1) { time += TimedWork.duration } }
    var pieces: [Int] = []
    for frame in 0..<4 {
        let done = works.map(\.pieces).reduce(0, +)
        time = Double(frame) / 120
        queue.startTurn()
        if frame == 0 {
            for work in works {
                queue.add(work)
            }
        } else if frame.isMultiple(of: 2) {
            frames.run()
        }
        queue.doWaitingWork()
        pieces.append(works.map(\.pieces).reduce(0, +) - done)
    }
    #expect(pieces == [2, 2, 2, 2])
}

@MainActor
@Test("Work goes on slowly while no frame has time left for it")
func workGoesOnInFullFrames() {
    var time = 0.0
    let frames = Frames()
    let queue = IdleQueue(now: { time }, nextFrame: { frames.schedule($0) })
    let works = (0..<4).map { _ in TimedWork(pieces: 1) { time += TimedWork.duration } }
    var framesWithWork: [Int] = []
    for frame in 0..<30 {
        let done = works.map(\.pieces).reduce(0, +)
        time = Double(frame) / 120
        queue.startTurn()
        frames.run()
        if frame == 0 {
            for work in works {
                queue.add(work)
            }
        }
        time += 0.005
        queue.doWaitingWork()
        let pieces = works.map(\.pieces).reduce(0, +) - done
        #expect(pieces <= 1)
        if pieces > 0 {
            framesWithWork.append(frame)
        }
    }
    #expect(framesWithWork == [12, 25])
}
