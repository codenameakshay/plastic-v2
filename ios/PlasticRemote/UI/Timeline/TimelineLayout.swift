import Foundation

/// Pure, allocation-light layout and culling index for high-speed timeline rendering (5,000+ clips at 120 Hz).
nonisolated struct TimelineTrackIndex: Sendable {
    let starts: [Int64]
    let ends: [Int64]
    /// Prefix maximum of `ends`, allowing binary search even when clips overlap.
    let prefixMaxEnd: [Int64]

    init(items: [Item]) {
        var starts: [Int64] = []
        var ends: [Int64] = []
        var prefixMaxEnd: [Int64] = []
        starts.reserveCapacity(items.count)
        ends.reserveCapacity(items.count)
        prefixMaxEnd.reserveCapacity(items.count)
        var runningMax = Int64.min
        for item in items {
            starts.append(item.start)
            ends.append(item.end)
            if item.end > runningMax { runningMax = item.end }
            prefixMaxEnd.append(runningMax)
        }
        self.starts = starts
        self.ends = ends
        self.prefixMaxEnd = prefixMaxEnd
    }

    /// Returns the index range of clips whose `[start, end]` may intersect `[minTime, maxTime]`.
    /// O(log N) binary search for both the first candidate and the exclusive upper bound.
    func visibleRange(minTime: Int64, maxTime: Int64) -> Range<Int> {
        let count = starts.count
        guard count > 0, maxTime >= minTime else { return 0..<0 }

        // First index where prefixMaxEnd[i] >= minTime (monotonic non-decreasing).
        var lo = 0
        var hi = count
        while lo < hi {
            let mid = (lo + hi) &>> 1
            if prefixMaxEnd[mid] < minTime { lo = mid + 1 } else { hi = mid }
        }
        let first = lo
        if first >= count { return 0..<0 }

        // First index where starts[i] > maxTime (items are sorted by start).
        lo = first
        hi = count
        while lo < hi {
            let mid = (lo + hi) &>> 1
            if starts[mid] <= maxTime { lo = mid + 1 } else { hi = mid }
        }
        return first..<lo
    }
}

/// Precomputed visible clip placement for one frame of rendering.
nonisolated struct VisibleClip: Equatable, Sendable {
    let trackIndex: Int
    let itemIndex: Int
    let x: Double
    let y: Double
    let width: Double
    let height: Double
    let isGapBefore: Bool
}

/// Pure timeline layout engine built for 120 Hz scrolling with 5,000+ clips.
nonisolated struct TimelineLayoutEngine: Sendable {
    private(set) var indices: [TimelineTrackIndex] = []
    private(set) var totalEnd: Int64 = 0

    mutating func rebuild(for doc: Doc) {
        indices.removeAll(keepingCapacity: true)
        indices.reserveCapacity(doc.tracks.count)
        var maxEnd: Int64 = 0
        for track in doc.tracks {
            let index = TimelineTrackIndex(items: track.items)
            if let last = index.prefixMaxEnd.last, last > maxEnd { maxEnd = last }
            indices.append(index)
        }
        totalEnd = maxEnd
    }

    /// Computes visible clips inside `[0, viewportWidth] x [rulerHeight, viewportHeight]`.
    /// Writes into `buffer` to avoid per-frame array allocations.
    func visibleClips(
        in doc: Doc,
        viewportWidth: Double,
        viewportHeight: Double,
        rulerHeight: Double,
        headerWidth: Double,
        rowHeight: Double,
        rowTops: [Double],
        scale: Double,
        scrollX: Double,
        scrollY: Double,
        middleX: Double,
        handlePadding: Double,
        into buffer: inout [VisibleClip]
    ) {
        buffer.removeAll(keepingCapacity: true)
        guard scale > 0, viewportWidth > headerWidth else { return }

        let minX = headerWidth - handlePadding
        let maxX = viewportWidth + handlePadding
        let minTime = Flicks.from(seconds: (minX - middleX + scrollX) / scale)
        let maxTime = Flicks.from(seconds: (maxX - middleX + scrollX) / scale)
        let pxPerFlick = scale / Double(Flicks.perSecond)

        for trackIdx in doc.tracks.indices {
            let top = (rowTops.indices.contains(trackIdx) ? rowTops[trackIdx] : rulerHeight + Double(trackIdx) * rowHeight) - scrollY
            let bottom = top + rowHeight - 3.0
            guard bottom > rulerHeight, top < viewportHeight else { continue }
            guard indices.indices.contains(trackIdx) else { continue }

            let track = doc.tracks[trackIdx]
            let range = indices[trackIdx].visibleRange(minTime: minTime, maxTime: maxTime)
            for itemIdx in range {
                let item = track.items[itemIdx]
                let left = Double(item.start) * pxPerFlick + middleX - scrollX
                let right = Double(item.end) * pxPerFlick + middleX - scrollX
                if right < minX || left > maxX { continue }
                buffer.append(VisibleClip(
                    trackIndex: trackIdx,
                    itemIndex: itemIdx,
                    x: left,
                    y: top,
                    width: max(2.0, right - left - 1.0),
                    height: max(1.0, rowHeight - 3.0),
                    isGapBefore: false
                ))
            }
        }
    }

    /// The clip at `time`: the one drawn on top where clips overlap, or else the nearest one within the tolerance.
    func hitClipIndex(in doc: Doc, trackIndex: Int, time: Int64, toleranceFlicks: Int64) -> Int? {
        guard doc.tracks.indices.contains(trackIndex), indices.indices.contains(trackIndex) else { return nil }
        let track = doc.tracks[trackIndex]
        let range = indices[trackIndex].visibleRange(minTime: time - toleranceFlicks, maxTime: time + toleranceFlicks)
        var best: (index: Int, distance: Int64)?
        for itemIdx in range.reversed() {
            let item = track.items[itemIdx]
            if item.start <= time, time < item.end { return itemIdx }
            let distance = max(item.start.subtractingReportingOverflow(time).partialValue, time.subtractingReportingOverflow(item.end).partialValue)
            if distance <= toleranceFlicks, best.map({ distance < $0.distance }) ?? true { best = (itemIdx, distance) }
        }
        return best?.index
    }

    /// Where the two round fade handles sit: at the end of each fade, but far enough inside the clip to stay clear of the
    /// trim handles. Drawing and touching both use this.
    static func fadeKnobs(left: CGFloat, right: CGFloat, fadeIn: CGFloat, fadeOut: CGFloat) -> (incoming: CGFloat, outgoing: CGFloat) {
        let inset: CGFloat = 14
        return (min(left + max(fadeIn, inset), right - inset), max(right - max(fadeOut, inset), left + inset))
    }

    /// The fade that a finger at `x` takes: true for the fade in. Outside the clip there is none, because the trim handles are there.
    static func fade(at x: CGFloat, left: CGFloat, right: CGFloat, fadeIn: CGFloat, fadeOut: CGFloat) -> Bool? {
        guard x >= left, x <= right else { return nil }
        let knobs = fadeKnobs(left: left, right: right, fadeIn: fadeIn, fadeOut: fadeOut)
        let (first, second) = (abs(x - knobs.incoming), abs(x - knobs.outgoing))
        return min(first, second) <= 14 ? first <= second : nil
    }

    /// The closest snap point to any of `edges`, and how far the edges must move to reach it.
    func snap(_ edges: [Int64], in doc: Doc, reach: Int64, playhead: Int64, ignoring: Set<String>) -> (point: Int64, shift: Int64)? {
        edges.flatMap { edge in
            snapPoints(in: doc, around: edge, reach: reach, playhead: playhead, ignoring: ignoring).map { (point: $0, shift: $0 - edge) }
        }.min { abs($0.shift) < abs($1.shift) }
    }

    /// The clips on unlocked tracks that a box touches. `top` and `bottom` are measured like `rowTops`.
    func clips(in doc: Doc, from: Int64, to: Int64, top: Double, bottom: Double, rowTops: [Double], rowHeight: Double) -> [String] {
        doc.tracks.indices.flatMap { row -> [String] in
            guard !doc.tracks[row].locked, rowTops.indices.contains(row), indices.indices.contains(row),
                  rowTops[row] < bottom, rowTops[row] + rowHeight > top else { return [] }
            return indices[row].visibleRange(minTime: from, maxTime: to).map { doc.tracks[row].items[$0] }
                .filter { $0.start < to && $0.end > from }.map(\.id)
        }
    }

    /// Every clip from one clip to another, in track order.
    static func range(in doc: Doc, from anchor: String, to target: String) -> Set<String> {
        let ordered = doc.tracks.flatMap { $0.items.map(\.id) }
        guard let a = ordered.firstIndex(of: anchor), let b = ordered.firstIndex(of: target) else { return [target] }
        return Set(ordered[min(a, b)...max(a, b)])
    }

    /// The scroll position that brings a row into view with the least movement.
    static func reveal(top: Double, height: Double, scroll: Double, lanes: Double, limit: Double) -> Double {
        let next = top < scroll ? top : top + height > scroll + lanes ? top + height - lanes : scroll
        return min(max(0, next), max(0, limit))
    }

    /// Where the button that closes a gap sits, or nil when the visible part of the gap is too narrow for one.
    /// Drawing and tapping both use this, so what can be tapped is what can be seen.
    static func gapButton(left: Double, right: Double, laneLeft: Double, laneRight: Double, top: Double, rowHeight: Double) -> (frame: CGRect, named: Bool)? {
        let left = max(left, laneLeft), right = min(right, laneRight)
        guard right - left >= 28 else { return nil }
        let named = right - left >= 92
        let width = named ? 84.0 : 24.0
        return (CGRect(x: (left + right - width) / 2, y: top + (rowHeight - 3 - 24) / 2, width: width, height: 24), named)
    }

    /// Collects nearby snap points within `reach` flicks using binary search per track.
    func snapPoints(
        in doc: Doc,
        around time: Int64,
        reach: Int64,
        playhead: Int64,
        ignoring: Set<String>
    ) -> [Int64] {
        var points: [Int64] = []
        if abs(0 - time) <= reach { points.append(0) }
        if abs(playhead - time) <= reach { points.append(playhead) }
        for marker in doc.markers {
            if let at = marker["at"].int, abs(at - time) <= reach { points.append(at) }
        }
        let minT = time - reach
        let maxT = time + reach
        for trackIdx in doc.tracks.indices where indices.indices.contains(trackIdx) {
            let range = indices[trackIdx].visibleRange(minTime: minT, maxTime: maxT)
            let items = doc.tracks[trackIdx].items
            for itemIdx in range {
                let item = items[itemIdx]
                if ignoring.contains(item.id) { continue }
                if abs(item.start - time) <= reach { points.append(item.start) }
                if abs(item.end - time) <= reach { points.append(item.end) }
            }
        }
        return points
    }
}

/// Pure ruler step picker matching the Mac's minimum spacing.
nonisolated enum TimelineRuler {
    static let steps: [Double] = [0.1, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800]

    static func step(for scale: Double, minSpacing: Double = 64) -> Double {
        guard scale.isFinite, scale > 0 else { return 1 }
        return steps.first { $0 * scale >= minSpacing } ?? max(1, (minSpacing / (scale * 3600)).rounded(.up) * 3600)
    }

    static func label(_ second: Double, step: Double) -> String {
        guard second.isFinite else { return "0:00" }
        let clamped = min(max(0, second), Double(Int.max / 2))
        let whole = Int(step < 1 ? clamped : clamped.rounded())
        let tail = step < 1 ? String(format: "%04.1f", clamped.truncatingRemainder(dividingBy: 60)) : String(format: "%02d", whole % 60)
        return whole >= 3600 ? String(format: "%d:%02d:", whole / 3600, whole / 60 % 60) + tail : "\(whole / 60):" + tail
    }
}

/// Track size matching `pro_timeline::TrackSize`.
nonisolated enum TimelineTrackSize: String, CaseIterable, Identifiable, Sendable {
    case small, medium, large

    var id: String { rawValue }
    var shortLabel: String {
        switch self {
        case .small: "S"
        case .medium: "M"
        case .large: "L"
        }
    }
    var title: String {
        switch self {
        case .small: "Small tracks"
        case .medium: "Medium tracks"
        case .large: "Large tracks"
        }
    }
    var rowHeight: Double {
        switch self {
        case .small: 34
        case .medium: 46
        case .large: 64
        }
    }
}
