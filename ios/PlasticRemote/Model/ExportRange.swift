import Foundation

/// A range strip in output frames, and what a finger does to it. The rules are the window's: a handle trims,
/// the inside moves, and a drag anywhere else draws a new range or, with a longest length, moves the range there.
nonisolated struct RangeDrag: Equatable, Sendable {
    enum Grip: Equatable, Sendable { case start, end, inside, outside }

    var grip: Grip
    var range: Range<Int64>
    /// The frame under the finger at the start.
    var anchor: Int64

    /// What a finger at `x` takes hold of. `start` and `end` are the edges on screen, `upper` is the top half of
    /// the strip. The handles of a narrow range share one place, so the top half is In and the bottom half is Out.
    static func grip(at x: Double, upper: Bool, start: Double, end: Double, reach: Double) -> Grip {
        let (toStart, toEnd) = (abs(x - start), abs(x - end))
        if min(toStart, toEnd) <= reach {
            if end - start < reach * 2 { return upper ? .start : .end }
            return toStart <= toEnd ? .start : .end
        }
        return x > start && x < end ? .inside : .outside
    }

    func moved(to frame: Int64, total: Int64, longest: Int64? = nil) -> Range<Int64> {
        let total = max(1, total)
        let by = frame - anchor, length = min(max(1, range.upperBound - range.lowerBound), total)
        switch grip {
        case .start:
            let first = longest.map { max(0, range.upperBound - $0) } ?? 0
            return max(first, min(range.upperBound - 1, range.lowerBound + by))..<range.upperBound
        case .end:
            let last = longest.map { min(total, range.lowerBound + $0) } ?? total
            return range.lowerBound..<min(last, max(range.lowerBound + 1, range.upperBound + by))
        case .outside where longest == nil:
            let start = max(0, min(anchor, frame, total - 1))
            return start..<min(total, max(anchor, frame, start + 1))
        case .outside: return Self.centred(range, on: frame, total: total)
        case .inside:
            let start = max(0, min(max(0, total - length), range.lowerBound + by))
            return start..<(start + length)
        }
    }

    static func centred(_ range: Range<Int64>, on frame: Int64, total: Int64) -> Range<Int64> {
        let total = max(1, total)
        let length = min(max(1, range.upperBound - range.lowerBound), total)
        let start = max(0, min(max(0, total - length), frame - length / 2))
        return start..<(start + length)
    }

    /// The part of the strip that "Zoom to range" shows: twice the range, and at least 48 frames.
    static func zoomed(_ range: Range<Int64>, total: Int64) -> Range<Int64> {
        let total = max(1, total)
        let length = min(max(1, range.upperBound - range.lowerBound), total)
        let width = min(total, max(48, length * 2))
        let start = max(0, min(max(0, total - width), range.lowerBound - (width - length) / 2))
        return start..<(start + width)
    }

    /// Saved times on the grid of the output frames, cut to the timeline.
    static func frames(_ start: Int64?, _ end: Int64?, fps: Int64, total: Int64, longest: Int64? = nil) -> Range<Int64> {
        let total = max(1, total)
        let step = Double(max(1, Flicks.perSecond / max(fps, 1)))
        let first = max(0, min(total - 1, Int64((Double(start ?? 0) / step).rounded())))
        let last = end.map { Int64((Double($0) / step).rounded()) } ?? total
        return first..<max(first + 1, min(total, last, longest.map { first + $0 } ?? total))
    }
}
