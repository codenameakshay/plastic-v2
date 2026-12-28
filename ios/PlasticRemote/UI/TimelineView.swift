import Observation
import SwiftUI
import UIKit

/// Visible timeline range shared between `TimelineSurface` and `TimelineOverview` without invalidating
/// `TimelineView` or `TimelineBar` on every playing frame or mutating `@State` during `updateUIView`.
@Observable
final class TimelineViewport {
    var visibleStart: Int64 = 0
    var visibleEnd: Int64 = 0
    @ObservationIgnored var width: CGFloat = 390
}

/// Full timeline container: overview mini-map, thumb toolbar, 120 Hz CoreGraphics timeline, and sheets.
struct TimelineView: View {
    let editor: Editor
    /// Beside the picture, where the height is given and the divider has nothing to share.
    private let wide: Bool
    private let store: TimelineStore
    @State private var viewport = TimelineViewport()

    init(editor: Editor, wide: Bool = false) {
        self.editor = editor
        self.wide = wide
        store = editor.timeline
    }

    var body: some View {
        VStack(spacing: 0) {
            if store.showOverview, wide || !store.lanesHidden {
                TimelineOverview(
                    editor: editor,
                    store: store,
                    viewport: viewport
                )
                .padding(.horizontal, 10)
                .padding(.vertical, 3)
                .background(Theme.page)
            }
            TimelineBar(editor: editor, store: store, viewport: viewport, wide: wide)
            if wide || !store.lanesHidden { lanes }
        }
        .background(Theme.page)
        .frame(maxHeight: wide || store.isSized ? .infinity : nil, alignment: wide ? .top : .bottom)
        .layoutPriority(!wide && store.isSized ? -1 : 0)
        .task(id: editor.doc.revision) {
            guard editor.loaded else { return }
            await store.loadMeta(editor: editor)
            // Several quick edits need only one answer.
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { await store.loadReadouts(editor: editor) }
        }
    }

    private var lanes: some View {
        TimelineHost(
            editor: editor,
            store: store,
            viewport: viewport
        )
        .accessibilityIdentifier("timeline")
        .frame(height: wide ? nil : store.lanesHeight)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { store.lanesFrame = $0 }
    }

}

private struct TimelineHost: UIViewRepresentable {
    let editor: Editor
    let store: TimelineStore
    let viewport: TimelineViewport

    func makeUIView(context: Context) -> TimelineSurface {
        TimelineSurface(editor: editor, store: store, viewport: viewport)
    }

    func updateUIView(_ view: TimelineSurface, context: Context) {
        // Read here so that arriving pictures cause a redraw.
        _ = editor.art.revision
        view.sync(
            doc: editor.doc,
            selection: editor.selection,
            frame: editor.player.frame,
            store: store
        )
    }
}

/// One expanded keyframe property lane directly under its track.
struct KeyLaneRow {
    let trackIndex: Int
    let itemId: String
    let property: String
    let keyframes: [JSON]
    let top: CGFloat
    let height: CGFloat
}

final class TimelineSurface: UIView, UIScrollViewDelegate, UIGestureRecognizerDelegate {
    private enum Drag {
        case move(lead: Item, group: [Item], row: Int)
        case trim(Item, start: Bool)
        case ripple(Item, start: Bool)
        case roll(left: Item, right: Item)
        case slip(Item)
        case fade(Item, incoming: Bool)
        case key(item: String, property: String, time: Int64)
        case marker(id: String, name: String, at: Int64)
        case blade(Item)
        /// A box from this moment and height, in the scrolled content, on top of the clips chosen before.
        case box(time: Int64, y: CGFloat, base: Set<String>)
        case scrub
    }

    private let editor: Editor
    private let store: TimelineStore
    private let viewport: TimelineViewport
    private var syncedLabels: [LabelChoice] = []

    private let scroll = UIScrollView()
    private let content = UIView()
    private let art = TimelineArt()

    private var doc = Doc()
    private var layoutEngine = TimelineLayoutEngine()
    private var visibleBuffer: [VisibleClip] = []
    private var rowTops: [Double] = []
    private var keyLanes: [KeyLaneRow] = []

    private var scale: CGFloat = 60
    private var pinchScale: CGFloat = 60
    private var following = false
    private var scrolledX: CGFloat = 0
    private var lookedAt: UUID?
    private var wasLooking = false
    private var revealed: (lead: String?, frame: Int64) = (nil, -1)
    /// It played when the finger came down, so it plays on afterwards.
    private var resumes = false

    // The drag that goes on now.
    private var drag: Drag?
    private var touchDown = CGPoint.zero
    /// From the grabbed edge to the finger. Without it the edge would jump to the finger.
    private var grab: Int64 = 0
    private var moved = false
    private var pendingOps: [JSON] = []
    private var lastSnap: Int64?
    private var refusedTrack: String?
    /// What letting go shows, where that differs from what the drag shows.
    private var closing: [JSON]?
    /// Moves the lanes while a finger rests at their edge.
    private var edgeScroll: EdgeScrollLink?
    private var finger = CGPoint.zero
    /// The lanes moved under the finger, away from the playhead.
    private var travelled = false
    private var syncedClosesGaps = true
    private var syncedReadOnly = false

    // What the Mac says a tool would do.
    private struct Question {
        let params: JSON
        let name: String
        /// Where the moving edge was, or nil when nothing moves on the timeline.
        let edge: Int64?
    }
    private var wanted: Question?
    private var asking = false
    /// Counts drags, so that a late answer does not reach the next one.
    private var round = 0
    private var trialOps: [JSON] = []
    /// The last request that the Mac accepted. Nil until it accepted one.
    private var accepted: [JSON]?

    private let click = UISelectionFeedbackGenerator()
    private let impact = UIImpactFeedbackGenerator(style: .medium)
    private var cachedElements: [UIAccessibilityElement]?
    private var spokenClips: [VisibleClip] = []

    static let ruler: CGFloat = 26
    static let collapsedHeader: CGFloat = 46
    static let expandedHeader: CGFloat = 158
    static let handle: CGFloat = 22
    static let edge: CGFloat = 44
    static let keyLaneHeight: CGFloat = 24
    /// Width of each of the two arrows in the name of a keyframe lane.
    static let laneArrow: CGFloat = 40

    private var headerWidth: CGFloat {
        store.headersExpanded ? Self.expandedHeader : Self.collapsedHeader
    }

    private var rowHeight: CGFloat {
        CGFloat(store.trackSize.rowHeight)
    }

    init(editor: Editor, store: TimelineStore, viewport: TimelineViewport) {
        self.editor = editor
        self.store = store
        self.viewport = viewport
        super.init(frame: .zero)
        backgroundColor = UIColor(Theme.page)
        clipsToBounds = true
        isAccessibilityElement = false

        art.isUserInteractionEnabled = false
        art.isOpaque = true
        art.contentMode = .redraw
        addSubview(art)

        scroll.delegate = self
        scroll.showsHorizontalScrollIndicator = false
        scroll.showsVerticalScrollIndicator = false
        scroll.alwaysBounceHorizontal = true
        scroll.isDirectionalLockEnabled = true
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.addSubview(content)
        addSubview(scroll)

        scroll.addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tap)))
        scroll.addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinch)))

        let hold = UILongPressGestureRecognizer(target: self, action: #selector(holdAndMove))
        hold.minimumPressDuration = 0.26
        scroll.addGestureRecognizer(hold)

        let editPan = UIPanGestureRecognizer(target: self, action: #selector(editPan))
        editPan.delegate = self
        editPan.name = "edit"
        scroll.addGestureRecognizer(editPan)
        scroll.panGestureRecognizer.require(toFail: editPan)
        NotificationCenter.default.addObserver(self, selector: #selector(appWillResignActive), name: UIApplication.willResignActiveNotification, object: nil)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { cancel() }
    }

    @objc private func appWillResignActive() { cancel() }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard scroll.frame != bounds else { return }
        scroll.frame = bounds
        art.frame = bounds
        recomputeRows()
        rescale()
        redraw()
    }

    func sync(doc nextDoc: Doc, selection: Set<String>, frame: Int64, store: TimelineStore) {
        if drag != nil, store.activeSheet != nil { cancel() }
        if drag == nil, doc != nextDoc {
            doc = nextDoc
            layoutEngine.rebuild(for: nextDoc)
            recomputeRows()
            resize()
            cachedElements = nil
        }
        if art.headersExpanded != store.headersExpanded || art.trackSize != store.trackSize || art.expandedKeyTracks != store.expandedKeyTracks {
            recomputeRows()
            resize()
            cachedElements = nil
        }
        if art.selection != selection || syncedClosesGaps != store.canCloseGaps || syncedReadOnly != editor.macWindow.readOnly {
            syncedClosesGaps = store.canCloseGaps
            syncedReadOnly = editor.macWindow.readOnly
            cachedElements = nil
        }
        art.selection = selection
        art.leadItem = editor.lead
        art.headersExpanded = store.headersExpanded
        art.trackSize = store.trackSize
        art.expandedKeyTracks = store.expandedKeyTracks
        art.selectedGap = store.gap(in: doc)
        art.selectedKey = store.selectedKey
        art.keyLabels = store.keyLabels
        art.markIn = editor.player.markIn
        art.markOut = editor.player.markOut
        if syncedLabels != store.labels {
            syncedLabels = store.labels
            art.labelColors = Dictionary(store.labels.map { ($0.id, $0.uiColor) }, uniquingKeysWith: { first, _ in first })
        }
        if art.missingMedia != store.missingMedia || art.pendingClips != store.pendingClips || art.effectNames != store.effectNames {
            cachedElements = nil
        }
        art.missingMedia = store.missingMedia
        art.pendingClips = store.pendingClips
        art.effectNames = store.effectNames
        art.ramps = store.ramps

        if drag == nil {
            if wantedScale != scale || store.looking != wasLooking { rescale() }
            if let target = store.lookAt, target.id != lookedAt {
                lookedAt = target.id
                place(target.time)
            }
            if !scroll.isTracking, !scroll.isDecelerating {
                if !store.looking { follow(frame) }
                reveal(frame)
            }
        }
        redraw()
    }

    // MARK: Coordinate helpers

    private var middle: CGFloat { headerWidth + (bounds.width - headerWidth) / 2 }
    private func x(_ time: Int64) -> CGFloat { CGFloat(Flicks.seconds(time)) * scale + middle - scroll.contentOffset.x }
    private func time(_ x: CGFloat) -> Int64 { Flicks.from(seconds: Double((x - middle + scroll.contentOffset.x) / scale)) }

    /// The scale that shows the whole edit between the track names and the edge.
    private var fittedScale: CGFloat {
        let lanes = max(bounds.width - headerWidth - 24, 1)
        return min(lanes / CGFloat(max(Flicks.seconds(layoutEngine.totalEnd), 1)), store.zoomRange.upperBound)
    }

    private var wantedScale: CGFloat { store.isFitted && bounds.width > headerWidth ? fittedScale : store.zoomScale }

    /// Takes over a new scale and keeps the right moment in the middle.
    private func rescale() {
        let kept = time(middle)
        scale = wantedScale
        wasLooking = store.looking
        resize()
        if store.isFitted { place(layoutEngine.totalEnd / 2) }
        else if store.looking { place(kept) }
        else { follow(editor.player.frame) }
    }

    private func recomputeRows() {
        rowTops.removeAll(keepingCapacity: true)
        keyLanes.removeAll(keepingCapacity: true)
        var y = Self.ruler
        let rowH = rowHeight
        for (index, track) in doc.tracks.enumerated() {
            rowTops.append(Double(y))
            y += rowH
            if store.expandedKeyTracks.contains(track.id) {
                for item in track.items {
                    for lane in item.keyframeLanes {
                        guard let prop = lane["property"].string, let keys = lane["keyframes"].array, !keys.isEmpty else { continue }
                        keyLanes.append(KeyLaneRow(
                            trackIndex: index,
                            itemId: item.id,
                            property: prop,
                            keyframes: keys,
                            top: y,
                            height: Self.keyLaneHeight
                        ))
                        y += Self.keyLaneHeight
                    }
                }
            }
        }
    }

    private func rowTop(_ index: Int) -> CGFloat {
        (rowTops.indices.contains(index) ? CGFloat(rowTops[index]) : Self.ruler + CGFloat(index) * rowHeight) - scroll.contentOffset.y
    }

    private func trackIndex(atY y: CGFloat) -> Int? {
        guard y > Self.ruler else { return nil }
        let contentY = y + scroll.contentOffset.y
        let rowH = rowHeight
        for index in doc.tracks.indices {
            let top = rowTops.indices.contains(index) ? CGFloat(rowTops[index]) : Self.ruler + CGFloat(index) * rowH
            if contentY >= top && contentY < top + rowH { return index }
        }
        return nil
    }

    private func keyLane(atY y: CGFloat) -> KeyLaneRow? {
        guard y > Self.ruler else { return nil }
        let contentY = y + scroll.contentOffset.y
        return keyLanes.first { contentY >= $0.top && contentY < $0.top + $0.height }
    }

    private func resize() {
        let endFlicks = max(layoutEngine.totalEnd, doc.canvas.frame)
        let width = CGFloat(Flicks.seconds(endFlicks)) * scale + max(bounds.width, 1)
        let rowsEnd = max(rowTops.last.map { CGFloat($0) + rowHeight } ?? Self.ruler, keyLanes.last.map { $0.top + $0.height } ?? 0)
        content.frame = CGRect(x: 0, y: 0, width: width, height: max(bounds.height, rowsEnd + 20))
        scroll.contentSize = content.frame.size
    }

    private func follow(_ frame: Int64) { place(frame * doc.canvas.frame) }

    /// Puts a moment in the middle of the lanes.
    private func place(_ time: Int64) {
        guard bounds.width > 0 else { return }
        following = true
        scroll.contentOffset.x = CGFloat(Flicks.seconds(time)) * scale
        scrolledX = scroll.contentOffset.x
        following = false
    }

    /// Scrolls the tracks to the chosen clip after it was chosen, and after a seek to a place where it shows.
    private func reveal(_ frame: Int64) {
        guard !editor.player.isPlaying, revealed.lead != editor.lead || revealed.frame != frame else { return }
        let sought = revealed.lead == editor.lead
        revealed = (editor.lead, frame)
        guard let place = editor.lead.flatMap(doc.place(of:)), rowTops.indices.contains(place.track) else { return }
        let item = doc.tracks[place.track].items[place.item]
        if sought, x(item.end) < headerWidth || x(item.start) > bounds.width { return }
        let next = TimelineLayoutEngine.reveal(top: rowTops[place.track] - Double(Self.ruler), height: Double(rowHeight), scroll: Double(scroll.contentOffset.y),
                                               lanes: Double(bounds.height - Self.ruler), limit: Double(scroll.contentSize.height - bounds.height))
        if abs(next - Double(scroll.contentOffset.y)) > 0.5 {
            following = true
            scroll.contentOffset.y = CGFloat(next)
            following = false
        }
    }

    private func redraw() {
        layoutEngine.visibleClips(
            in: doc,
            viewportWidth: Double(bounds.width),
            viewportHeight: Double(bounds.height),
            rulerHeight: Double(Self.ruler),
            headerWidth: Double(headerWidth),
            rowHeight: Double(rowHeight),
            rowTops: rowTops,
            scale: Double(scale),
            scrollX: Double(scroll.contentOffset.x),
            scrollY: Double(scroll.contentOffset.y),
            middleX: Double(middle),
            handlePadding: Double(Self.handle),
            into: &visibleBuffer
        )
        // Other clips, or the same at another place or size: what VoiceOver knows is out of date.
        if cachedElements != nil, visibleBuffer != spokenClips {
            cachedElements = nil
            spokenClips.removeAll(keepingCapacity: true)
        }
        art.doc = doc
        art.pictures = editor.art
        art.visibleClips = visibleBuffer
        art.rowTops = rowTops
        art.keyLanes = keyLanes
        art.scale = scale
        art.offset = scroll.contentOffset
        art.contentHeight = scroll.contentSize.height
        art.headerWidth = headerWidth
        art.rowHeight = rowHeight
        art.playhead = editor.playhead
        // While a finger scrubs, the middle is the playhead. A frame can be wide, so its own place would jitter.
        art.playheadX = store.looking || drag != nil || editor.player.isPlaying ? x(editor.playhead) : middle
        art.setNeedsDisplay()

        store.shownScale = scale
        let start = max(0, time(headerWidth))
        let end = max(start, time(bounds.width))
        viewport.width = bounds.width
        if viewport.visibleStart != start || viewport.visibleEnd != end {
            DispatchQueue.main.async { [weak viewport] in
                guard let viewport else { return }
                viewport.visibleStart = start
                viewport.visibleEnd = end
            }
        }
    }

    // MARK: Scrubbing & zooming

    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        scrolledX = scroll.contentOffset.x
        if !scroll.isDecelerating { resumes = false }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        redraw()
        // A scroll up or down shows other tracks. It is not a scrub.
        guard !following, scroll.isTracking || scroll.isDecelerating, abs(scroll.contentOffset.x - scrolledX) > 0.01 else { return }
        scrolledX = scroll.contentOffset.x
        if store.looking {
            if store.isFitted { store.zoomScale = scale; store.isFitted = false }
            return
        }
        guard scale > 0, scale.isFinite else { return }
        let raw = (Double(scroll.contentOffset.x / scale) * Double(doc.canvas.fps)).rounded()
        let frame = raw.isFinite ? max(0, Int64(min(raw, Double(Int64.max / 2)))) : 0
        seek(frame)
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
        if !decelerate { endScroll() }
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) { endScroll() }

    private func endScroll() {
        cachedElements = nil
        endScrub()
        if !store.looking { follow(editor.player.frame) }
        redraw()
    }

    private func seek(_ frame: Int64) {
        guard frame != editor.player.frame || editor.player.isPlaying else { return }
        if editor.player.isPlaying { resumes = true }
        editor.player.seek(frame)
    }

    private func endScrub() {
        if resumes, !editor.player.isPlaying { editor.player.play() }
        resumes = false
    }

    @objc private func pinch(_ gesture: UIPinchGestureRecognizer) {
        if gesture.state == .began { pinchScale = scale }
        guard drag == nil else { return }
        let stillLooking = store.isFitted ? store.tool == .hand : store.looking
        let at = stillLooking ? gesture.location(in: self).x : middle
        let held = stillLooking ? time(at) : editor.playhead
        scale = min(max(pinchScale * gesture.scale, store.zoomRange.lowerBound), store.zoomRange.upperBound)
        store.zoomScale = scale
        if store.isFitted {
            store.isFitted = false
            store.looking = store.tool == .hand
            wasLooking = store.looking
        }
        resize()
        // Keeps the moment between the fingers, or the playhead, where it is.
        place(held - Flicks.from(seconds: Double((at - middle) / scale)))
        cachedElements = nil
        redraw()
    }

    // MARK: Hit-testing

    private func hit(_ point: CGPoint) -> (Item, Int)? {
        guard point.x >= headerWidth, let row = trackIndex(atY: point.y) else { return nil }
        let tolerance = Flicks.from(seconds: Double(max(6 / scale, 0)))
        if let idx = layoutEngine.hitClipIndex(in: doc, trackIndex: row, time: time(point.x), toleranceFlicks: tolerance) {
            return (doc.tracks[row].items[idx], row)
        }
        // Fallback for very short clips so thumbs can still grab them.
        let track = doc.tracks[row]
        let near = track.items.filter { x($0.start) - 6 <= point.x && point.x <= max(x($0.end), x($0.start) + 24) + 6 }
        return near.min { abs((x($0.start) + x($0.end)) / 2 - point.x) < abs((x($1.start) + x($1.end)) / 2 - point.x) }.map { ($0, row) }
    }

    private func hitKeyDiamond(at point: CGPoint) -> (KeyLaneRow, Int64)? {
        guard point.x >= headerWidth, let lane = keyLane(atY: point.y), let item = doc.item(lane.itemId) else { return nil }
        let near = lane.keyframes.compactMap { $0["time"].int }.map { ($0, abs(x(item.start + $0) - point.x)) }.min { $0.1 < $1.1 }
        guard let near, near.1 <= 14 else { return nil }
        return (lane, near.0)
    }

    private func hitMarker(at point: CGPoint) -> JSON? {
        guard point.y <= Self.ruler + 6, point.x >= headerWidth else { return nil }
        return doc.markers.first { marker in
            guard let at = marker["at"].int else { return false }
            return abs(x(at) - point.x) <= 12
        }
    }

    private func hitRollCut(at point: CGPoint) -> (Item, Item)? {
        guard point.x >= headerWidth, let row = trackIndex(atY: point.y), !doc.tracks[row].locked else { return nil }
        let items = doc.tracks[row].items
        let frame = doc.canvas.frame
        for i in 0..<max(0, items.count - 1) {
            let left = items[i], right = items[i + 1]
            if abs(right.start - left.end) <= frame && abs(x(left.end) - point.x) <= 16 {
                return (left, right)
            }
        }
        return nil
    }

    /// Only near the dot itself, which is drawn when both clips are wide enough. The rest of the edge still picks a clip.
    private func hitCutDot(at point: CGPoint) -> (Item, Item)? {
        guard let (left, right) = hitRollCut(at: point), left.takesTransition, right.takesTransition, left.end == right.start, let row = trackIndex(atY: point.y),
              x(left.end) - x(left.start) >= 60, x(right.end) - x(right.start) >= 60,
              abs(point.y - rowTop(row) - rowHeight / 2) <= 16, abs(x(left.end) - point.x) <= 14 else { return nil }
        return (left, right)
    }

    private func hitFadeHandle(at point: CGPoint) -> Drag? {
        guard let leadId = editor.lead,
              let item = doc.item(leadId),
              let place = doc.place(of: leadId),
              !doc.tracks[place.track].locked,
              item.hasAudio else { return nil }
        let left = x(item.start), right = x(item.end)
        guard right - left >= 48 else { return nil }
        let top = rowTop(place.track)
        guard (top - 6...top + 22).contains(point.y) else { return nil }
        return TimelineLayoutEngine.fade(at: point.x, left: left, right: right, fadeIn: CGFloat(Flicks.seconds(item.fadeIn)) * scale,
                                         fadeOut: CGFloat(Flicks.seconds(item.fadeOut)) * scale).map { .fade(item, incoming: $0) }
    }

    private func hitTrimHandle(at point: CGPoint) -> Drag? {
        guard let item = editor.lead.flatMap(doc.item),
              let place = doc.place(of: item.id),
              !doc.tracks[place.track].locked else { return nil }
        let top = rowTop(place.track)
        guard point.x >= headerWidth, (top...top + rowHeight).contains(point.y) else { return nil }
        let ripples = store.tool == .ripple
        if (x(item.start) - Self.handle - 8...x(item.start) + 6).contains(point.x) {
            return ripples ? .ripple(item, start: true) : .trim(item, start: true)
        }
        if (x(item.end) - 6...x(item.end) + Self.handle + 8).contains(point.x) {
            return ripples ? .ripple(item, start: false) : .trim(item, start: false)
        }
        return nil
    }

    /// What a finger that goes down here moves. A finger that rests first can also take a marker, a clip or a box;
    /// one that moves at once scrolls instead.
    private func grip(at point: CGPoint, held: Bool) -> Drag? {
        guard point.x >= headerWidth else { return nil }
        let readOnly = editor.macWindow.readOnly
        if held, !readOnly, let marker = hitMarker(at: point), let id = marker["id"].string {
            return .marker(id: id, name: marker["name"].string ?? "Marker", at: marker["at"].int ?? 0)
        }
        if store.looking, point.y <= Self.ruler { return .scrub }
        if store.tool == .hand { return nil }
        if !readOnly, let (lane, time) = hitKeyDiamond(at: point) { return .key(item: lane.itemId, property: lane.property, time: time) }
        // Slip and Blade work on the clip under the finger, also next to the handles of the selected one.
        if !readOnly, store.tool != .slip, store.tool != .blade {
            if let fade = hitFadeHandle(at: point) { return fade }
            if store.tool == .roll, let (left, right) = hitRollCut(at: point) { return .roll(left: left, right: right) }
            // Zoomed out, the handle covers most of a short neighbour. A finger that rests there means the neighbour.
            let onNeighbour = held && hit(point).map { $0.0.id != editor.lead && x($0.0.end) - x($0.0.start) < 2 * (Self.handle + 8) } ?? false
            if !onNeighbour, let trim = hitTrimHandle(at: point) { return trim }
        }
        let clip = hit(point)
        if let (item, row) = clip {
            if readOnly || doc.tracks[row].locked { return nil }
            if store.tool == .slip, item.kind == .video || item.kind == .audio { return .slip(item) }
            guard held else { return nil }
            if store.tool == .blade { return cuts(item) == nil ? nil : .blade(item) }
            let group = editor.selection.contains(item.id)
                ? doc.tracks.filter { !$0.locked }.flatMap { $0.items.filter { editor.selection.contains($0.id) } } : [item]
            return .move(lead: item, group: group, row: row)
        }
        if held, store.multiSelect, point.y > Self.ruler {
            return .box(time: time(point.x), y: point.y + scroll.contentOffset.y, base: editor.selection)
        }
        return nil
    }

    /// Where the Mac lets a clip be cut: more than one frame from each end.
    private func cuts(_ item: Item) -> ClosedRange<Int64>? {
        let first = item.start + 2 * doc.canvas.frame, last = item.end - 2 * doc.canvas.frame
        return first <= last ? first...last : nil
    }

    // MARK: Tap handling

    @objc private func tap(_ gesture: UITapGestureRecognizer) {
        let point = gesture.location(in: self)

        if point.x < headerWidth {
            handleHeaderTap(at: point)
            return
        }

        if let gap = store.gap(in: doc), let row = doc.tracks.firstIndex(where: { $0.id == gap.trackId }),
           let button = TimelineLayoutEngine.gapButton(left: Double(x(gap.start)), right: Double(x(gap.end)), laneLeft: Double(headerWidth),
                                                       laneRight: Double(bounds.width), top: Double(rowTop(row)), rowHeight: Double(rowHeight)) {
            // A finger needs more than the button, but never a part of the clips beside the gap.
            let space = CGRect(x: x(gap.start), y: rowTop(row), width: x(gap.end) - x(gap.start), height: rowHeight)
            if button.frame.insetBy(dx: -10, dy: -10).intersection(space).contains(point) {
                store.close(gap, editor)
                redraw()
                return
            }
        }

        // Marker tap -> seek
        if let marker = hitMarker(at: point), let at = marker["at"].int {
            editor.player.seek(doc.canvas.frameNumber(at: at))
            click.selectionChanged()
            return
        }

        // Keyframe diamond tap
        if let (lane, localTime) = hitKeyDiamond(at: point), let item = doc.item(lane.itemId) {
            let selected = SelectedKey(itemId: lane.itemId, property: lane.property, time: localTime)
            if store.selectedKey == selected {
                store.activeSheet = .keyframe(selected)
            } else {
                store.selectedKey = selected
                editor.selection = [lane.itemId]
                editor.player.seek(doc.canvas.frameNumber(at: item.start + localTime))
                click.selectionChanged()
            }
            redraw()
            return
        }

        // Blade cut mode
        if store.tool == .blade, let (item, row) = hit(point) {
            if doc.tracks[row].locked { refuse(doc.tracks[row]) }
            else if let range = cuts(item), range.contains(doc.canvas.onFrame(time(point.x))) { cut(item, at: doc.canvas.onFrame(time(point.x))) }
            return
        }

        // The dot on a cut
        if store.tool == .select, !store.multiSelect, !editor.macWindow.readOnly, let (left, right) = hitCutDot(at: point) {
            store.selectedGap = nil
            store.selectedKey = nil
            editor.choose(right.id)
            editor.player.seek(doc.canvas.frameNumber(at: left.end))
            store.activeSheet = .transitions
            click.selectionChanged()
            redraw()
            return
        }

        // Clip tap
        if let (item, _) = hit(point) {
            store.selectedGap = nil
            store.selectedKey = nil
            if store.multiSelect, editor.selection.contains(item.id) {
                editor.selection.remove(item.id)
            } else {
                if store.multiSelect { editor.selection.insert(item.id) }
                editor.choose(item.id)
            }
            click.selectionChanged()
            redraw()
            return
        }

        // Empty track space -> clear selection, seek, and pick gap if one exists.
        // Everywhere else, such as the ruler and the space under the tracks, only the playhead moves.
        if let row = trackIndex(atY: point.y) {
            editor.selection = []
            store.selectedKey = nil
            chooseGap(on: doc.tracks[row], at: time(point.x))
        }
        editor.player.seek(doc.canvas.frameNumber(at: time(point.x)))
        redraw()
    }

    private func chooseGap(on track: Track, at time: Int64) {
        store.selectedGap = track.gap(at: max(0, time)).map { SelectedGap(trackId: track.id, start: $0.start, end: $0.end) }
    }

    private func cut(_ item: Item, at: Int64) {
        store.run(editor, "edit.timeline.split", ["items": [.string(item.id)], "at": .int(at)], label: "Blade split",
                  guess: [["op": "split", "item": .string(item.id), "at": .int(at)]])
        impact.impactOccurred()
    }

    private func refuse(_ track: Track) {
        editor.notice = Editor.Notice(text: "Track \"\(track.name)\" is locked.", isError: true, unlock: track.id)
    }

    private func handleHeaderTap(at point: CGPoint) {
        click.selectionChanged()
        guard store.headersExpanded, point.y >= Self.ruler else {
            guard point.y < Self.ruler || trackIndex(atY: point.y) != nil || keyLane(atY: point.y) != nil else { return }
            store.headersExpanded.toggle()
            return
        }
        if let lane = keyLane(atY: point.y) {
            // The two arrows sit at the end of the name.
            guard point.x >= headerWidth - 2 * Self.laneArrow else { return }
            store.stepKey(editor, item: lane.itemId, property: lane.property, next: point.x >= headerWidth - Self.laneArrow)
            return
        }
        guard let row = trackIndex(atY: point.y) else { return }
        let track = doc.tracks[row]
        // Expanded header inline button strip at bottom of row: S, Lock, M, Eye, (KF), More
        let top = rowTop(row)
        let localY = point.y - top
        if localY < rowHeight * 0.45 {
            store.activeSheet = .track(track.id)
            return
        }
        let slot = Int((point.x - 6) / 25)
        switch slot {
        case 0:
            store.run(editor, "edit.timeline.track_set", ["track": .string(track.id), "solo": .bool(!track.solo)], label: "Toggle solo")
        case 1:
            store.run(editor, "edit.timeline.track_set", ["track": .string(track.id), "locked": .bool(!track.locked)], label: "Toggle lock")
        case 2:
            store.run(editor, "edit.timeline.track_set", ["track": .string(track.id), "muted": .bool(!track.muted)], label: "Toggle mute")
        case 3:
            store.run(editor, "edit.timeline.track_set", ["track": .string(track.id), "visible": .bool(!track.visible)], label: "Toggle visibility")
        case 4 where track.items.contains(where: { !$0.keyframeLanes.isEmpty }):
            if store.expandedKeyTracks.remove(track.id) == nil { store.expandedKeyTracks.insert(track.id) }
        default:
            store.activeSheet = .track(track.id)
        }
    }

    // MARK: Snapping

    /// How far to move so that one of these times meets an edge, a marker or the playhead. Nil when none is near.
    private func snap(_ edges: [Int64], ignoring: Set<String>) -> Int64? {
        let reach = Flicks.from(seconds: Double(9 / scale))
        let found = store.snapping ? layoutEngine.snap(edges, in: doc, reach: reach, playhead: editor.playhead, ignoring: ignoring) : nil
        if let found, found.point != lastSnap { click.selectionChanged() }
        lastSnap = found?.point
        return found?.shift
    }

    /// The nearest snap point or whole frame.
    private func settle(_ time: Int64, ignoring: Set<String>) -> Int64 {
        snap([time], ignoring: ignoring).map { time + $0 } ?? doc.canvas.onFrame(time)
    }

    // MARK: Drags

    /// Resting a finger takes what is under it. Letting go without moving opens its sheet.
    @objc private func holdAndMove(_ gesture: UILongPressGestureRecognizer) {
        let point = gesture.location(in: self)
        switch gesture.state {
        case .began:
            touchDown = point
            if store.multiSelect, editor.lead != nil, let (item, _) = hit(point), !editor.selection.contains(item.id) {
                store.selectRange(editor, to: item.id)
            } else if let next = grip(at: point, held: true) {
                begin(next, at: point)
            } else if let (item, _) = hit(point) {
                store.activeSheet = .clipActions(item.id)
            } else if point.x >= headerWidth, let row = trackIndex(atY: point.y), doc.tracks[row].gap(at: time(point.x)) != nil {
                editor.selection = []
                chooseGap(on: doc.tracks[row], at: time(point.x))
            } else { return }
            impact.impactOccurred()
        case .changed:
            preview(point)
        case .ended:
            finish(point)
        default:
            cancel()
        }
    }

    override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        gesture.name != "edit" || grip(at: touchDown, held: false) != nil
    }

    /// Notes where the finger goes down. By the time a drag begins, a quick one has already left a small grip.
    func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        if gesture.name == "edit" { touchDown = touch.location(in: self) }
        return true
    }

    @objc private func editPan(_ gesture: UIPanGestureRecognizer) {
        let point = gesture.location(in: self)
        switch gesture.state {
        case .began:
            if let next = grip(at: touchDown, held: false) { begin(next, at: touchDown) }
            preview(point)
        case .changed:
            preview(point)
        case .ended:
            finish(point)
        default:
            cancel()
        }
    }

    private func begin(_ next: Drag, at point: CGPoint) {
        drag = next
        moved = false
        round += 1
        let edge: Int64 = switch next {
        case .move(let lead, _, _): lead.start
        case .trim(let item, let start), .ripple(let item, let start): start ? item.start : item.end
        case .roll(let left, _): left.end
        case .fade(let item, let incoming): incoming ? item.start + item.fadeIn : item.end - item.fadeOut
        case .key(let id, _, let time): (doc.item(id)?.start ?? 0) + time
        case .marker(_, _, let at): at
        case .slip, .blade, .box, .scrub: time(point.x)
        }
        grab = time(point.x) - edge
        switch next {
        case .blade, .scrub:
            // These work from the first touch.
            moved = true
            preview(point)
        default: break
        }
    }

    /// Width of each edge-scroll zone, shrunk on narrow screens so left and right never overlap.
    private var edgeZone: CGFloat {
        min(Self.edge, max(0, (bounds.width - headerWidth) / 4))
    }

    /// While a finger rests at the edge, the lanes go on under it.
    private func scrollAtEdge(_ point: CGPoint) {
        finger = point
        let zone = edgeZone
        let atEdge = zone > 0 && (point.x < headerWidth + zone || point.x > bounds.width - zone)
        switch drag {
        case .move, .trim, .ripple, .marker, .box: break
        default: return
        }
        guard moved, atEdge, !store.isFitted else { edgeScroll?.stop(); edgeScroll = nil; return }
        guard edgeScroll == nil else { return }
        edgeScroll = EdgeScrollLink(surface: self)
    }

    fileprivate func edgeStep(_ link: CADisplayLink) {
        guard drag != nil, !store.isFitted else { edgeScroll?.stop(); edgeScroll = nil; return }
        let zone = edgeZone
        guard zone > 0 else { edgeScroll?.stop(); edgeScroll = nil; return }
        let left = headerWidth + zone - finger.x, right = finger.x - (bounds.width - zone)
        let push = left > 0 ? -min(left / zone, 1) : max(0, min(right / zone, 1))
        let dt = min(max(0, link.targetTimestamp - link.timestamp), 0.1)
        // Up to one width of the lanes in a second.
        let next = scroll.contentOffset.x + push * bounds.width * CGFloat(dt)
        let limited = min(max(0, next), max(0, scroll.contentSize.width - bounds.width))
        guard limited != scroll.contentOffset.x else { return }
        travelled = true
        following = true
        scroll.contentOffset.x = limited
        scrolledX = limited
        following = false
        preview(finger)
    }

    private func preview(_ point: CGPoint) {
        guard let drag else { return }
        defer { scrollAtEdge(point) }
        if !moved {
            // A finger that rests still shakes a little.
            guard abs(point.x - touchDown.x) >= 4 || abs(point.y - touchDown.y) >= 8 else { return }
            moved = true
        }
        let at = time(point.x) - grab, frame = doc.canvas.frame
        art.snapTime = nil
        switch drag {
        case .move(let lead, let group, let row) where store.canCloseGaps && group.count == 1 && (trackIndex(atY: point.y) ?? row) == row
            && Magnet.isMain(lead.id, in: editor.doc):
            if !editor.selection.contains(lead.id) || editor.lead != lead.id { editor.choose(lead.id) }
            let before = Magnet.neighbour(of: lead.id, at: time(point.x), in: editor.doc)
            let ops = Magnet.move(lead.id, before: before, in: editor.doc)
            if ops != trialOps { click.selectionChanged() }
            show(ops)
            pendingOps = ops.isEmpty ? [] : [["_method": "edit.timeline.main_move", "item": .string(lead.id), "before": before.map(JSON.string) ?? .null]]
            art.ghost = (row, lead.start, lead.end)
            badge(ops.isEmpty ? "Here" : before.flatMap(editor.doc.item).map { "Before \($0.title)" } ?? "At the end", at: doc.item(lead.id)?.start)
            redraw()
        case .move(let lead, let group, let row):
            previewMove(lead, group, from: row, to: at, over: trackIndex(atY: point.y) ?? row)
        case .trim(let item, let start):
            let to = settle(at, ignoring: [item.id])
            show([start ? ["op": "trim_start", "item": .string(item.id), "start": .int(to)] : ["op": "trim_end", "item": .string(item.id), "end": .int(to)]])
            pendingOps = trialOps
            if store.canCloseGaps, Magnet.isMain(item.id, in: editor.doc) {
                // The end takes the rest along at once. The start stays under the finger, and the gap closes on release.
                closing = Magnet.trim(item.id, start: start, to: to, in: editor.doc)
                if !start { show(closing ?? []) }
                pendingOps = to == (start ? item.start : item.end) ? [] : [["_method": "edit.timeline.main_trim", "item": .string(item.id), "edge": start ? "start" : "end", "to": .int(to)]]
            }
            guard let now = doc.item(item.id) else { return }
            let edge = start ? now.start : now.end
            art.snapTime = edge == lastSnap ? edge : nil
            badge(String(format: "%+.2fs", Flicks.seconds(edge - (start ? item.start : item.end))), at: edge, line: true)
        case .ripple(let item, let start):
            let edge = start ? item.start : item.end
            let to = start ? min(max(0, doc.canvas.onFrame(at)), item.end - frame) : max(doc.canvas.onFrame(at), item.start + frame)
            pendingOps = [["_method": "edit.timeline.ripple", "item": .string(item.id), "edge": start ? "start" : "end", "to": .int(to)]]
            tryOut(["tool": start ? "ripple_start" : "ripple_end", "item": .string(item.id), "to": .int(to)], name: "Ripple", edge: edge, asked: to - edge)
        case .roll(let left, let right):
            let to = max(0, doc.canvas.onFrame(at))
            pendingOps = [["_method": "edit.timeline.roll", "left": .string(left.id), "right": .string(right.id), "to": .int(to)]]
            tryOut(["tool": "roll", "item": .string(left.id), "right": .string(right.id), "to": .int(to)], name: "Roll", edge: left.end, asked: to - left.end)
        case .slip(let item):
            let shift = doc.canvas.onFrame(time(point.x) - time(touchDown.x))
            pendingOps = [["_method": "edit.timeline.slip", "item": .string(item.id), "shift": .int(shift)]]
            tryOut(["tool": "slip", "item": .string(item.id), "shift": .int(shift)], name: "Slip", edge: nil, asked: shift)
        case .fade(let item, let incoming):
            let room = max(0, item.duration - (incoming ? item.fadeOut : item.fadeIn))
            let length = min(max(0, incoming ? at - item.start : item.end - at), room)
            let field = item.kind == .video ? "audio" : "gain"
            let value: JSON = length > 0 ? .int(length) : .null
            show([["op": "patch", "item": .string(item.id), "set": .nested([field, incoming ? "fade_in" : "fade_out"], value)]])
            pendingOps = [["_method": "edit.timeline.fade", "item": .string(item.id), "incoming": .bool(incoming), "flicks": .int(length)]]
            badge(String(format: "Fade %.2fs", Flicks.seconds(length)), at: incoming ? item.start + length : item.end - length)
        case .key(let id, let property, let time):
            guard let item = doc.item(id) else { return }
            let frames = doc.canvas.onFrame(at - item.start - time) / frame
            pendingOps = [["_method": "edit.timeline.key_move", "item": .string(id), "property": .string(property), "time": .int(time), "frames": .int(frames), "drag": true]]
            tryOut(["tool": "key", "item": .string(id), "property": .string(property), "time": .int(time), "frames": .int(frames)],
                   name: "Key", edge: item.start + time, asked: frames * frame)
        case .marker(let id, let name, _):
            let to = max(0, settle(at, ignoring: []))
            show([["op": "marker", "marker": ["id": .string(id), "name": .string(name), "at": .int(to)]]])
            pendingOps = trialOps
            badge(clock(to), at: to, line: true)
        case .blade(let item):
            guard let range = cuts(item) else { return }
            let to = min(max(range.lowerBound, settle(at, ignoring: [item.id])), range.upperBound)
            pendingOps = [["op": "split", "item": .string(item.id), "at": .int(to)]]
            badge(clock(to), at: to, line: true)
            redraw()
        case .box(let from, let y, let base):
            let to = time(point.x), bottom = point.y + scroll.contentOffset.y
            art.box = (min(from, to), max(from, to), min(y, bottom), max(y, bottom))
            let hits = layoutEngine.clips(in: doc, from: min(from, to), to: max(from, to), top: Double(min(y, bottom)), bottom: Double(max(y, bottom)),
                                          rowTops: rowTops, rowHeight: Double(rowHeight))
            let next = base.union(hits)
            if next != editor.selection {
                editor.selection = next
                if let last = hits.last { editor.choose(last) }
                click.selectionChanged()
            }
            redraw()
        case .scrub:
            seek(doc.canvas.frameNumber(at: max(0, time(point.x))))
            redraw()
        }
    }

    private func previewMove(_ lead: Item, _ group: [Item], from row: Int, to at: Int64, over target: Int) {
        if !editor.selection.contains(lead.id) || editor.lead != lead.id { editor.choose(lead.id) }
        let ids = Set(group.map(\.id)), raw = max(0, at)
        let start = snap([raw, raw + lead.duration], ignoring: ids).map { raw + $0 } ?? doc.canvas.onFrame(raw)
        // The earliest clip of the group stops at the start of the timeline.
        let delta = max(start - lead.start, -(group.map(\.start).min() ?? lead.start))
        let to = doc.tracks[target]
        let changesTrack = group.count == 1 && target != row && to.kind == doc.tracks[row].kind
        refusedTrack = changesTrack && to.locked ? to.id : nil
        show(group.map { item in
            var op: JSON = ["op": "move", "item": .string(item.id), "start": .int(item.start + delta)]
            if changesTrack, !to.locked { op["to_track"] = .string(to.id) }
            return op
        })
        pendingOps = delta == 0 && !(changesTrack && !to.locked) ? [] : trialOps
        art.ghost = (row, lead.start, lead.end)
        let first = lead.start + delta, last = lead.end + delta
        art.snapTime = lastSnap == first || lastSnap == last ? lastSnap : nil
        badge(String(format: "%+.2fs", Flicks.seconds(delta)), at: art.snapTime ?? first)
        redraw()
    }

    private func clock(_ time: Int64) -> String { timecode(doc.canvas.frameNumber(at: time), fps: doc.canvas.fps) }

    private func badge(_ text: String, at time: Int64?, line: Bool = false) {
        art.dragBadge = text
        art.badgeTime = time
        art.cutTime = line ? time : nil
    }

    /// Shows an unfinished edit in the lanes and in the picture. Nothing is saved.
    private func show(_ ops: [JSON]) {
        trialOps = ops
        var next = editor.doc
        for op in ops { next.guess(op) }
        doc = next
        layoutEngine.rebuild(for: next)
        if !keyLanes.isEmpty { recomputeRows() }
        redraw()
        editor.player.draft(ops)
    }

    /// Asks the Mac what a tool would do, so that the drag stops where the edit will. One question is open at a
    /// time, and the newest place of the finger wins.
    private func tryOut(_ params: JSON, name: String, edge: Int64?, asked: Int64) {
        if accepted == nil { tell(asked, name, edge); redraw() } // Also what an offline phone shows.
        wanted = Question(params: params, name: name, edge: edge)
        guard !asking else { return }
        asking = true
        Task {
            while let question = wanted {
                wanted = nil
                let round = round, sent = pendingOps
                let answer = try? await editor.ask("timeline.trial", question.params)
                guard self.round == round, let drag else { continue }
                guard let answer else {
                    // There is no room there. Letting go keeps the last place that worked.
                    if wanted == nil, let accepted { pendingOps = accepted }
                    continue
                }
                accepted = sent
                show(answer["ops"].array ?? [])
                if case .key(let id, let property, _) = drag, let time = answer["time"].int, let start = doc.item(id)?.start {
                    store.selectedKey = SelectedKey(itemId: id, property: property, time: time)
                    editor.player.seek(doc.canvas.frameNumber(at: start + time))
                    tell((answer["frames"].int ?? 0) * doc.canvas.frame, question.name, question.edge)
                } else {
                    tell(answer["delta"].int ?? 0, question.name, question.edge)
                }
                redraw()
            }
            asking = false
        }
    }

    private func tell(_ delta: Int64, _ name: String, _ edge: Int64?) {
        var far = String(format: "%+.2fs", Flicks.seconds(delta))
        if case .key = drag { far = String(format: "%+d f", delta / doc.canvas.frame) }
        badge("\(name) \(far)", at: edge.map { $0 + delta }, line: edge != nil)
    }

    private func finish(_ point: CGPoint) {
        guard let done = drag else { return }
        guard moved else {
            cancel()
            switch done {
            case .move(let item, _, _), .slip(let item): store.activeSheet = .clipActions(item.id)
            case .marker(let id, _, _): store.activeSheet = .marker(id)
            case .key(let id, let property, let time): store.activeSheet = .keyframe(SelectedKey(itemId: id, property: property, time: time))
            default: break
            }
            return
        }
        let ops = pendingOps, guess = closing ?? trialOps, shown = !trialOps.isEmpty, refused = refusedTrack
        // The lanes go back to the playhead now, so it goes to the clip that was carried away.
        var landed: Int64?
        if travelled, !store.looking, case .move(let lead, _, _) = done { landed = doc.item(lead.id)?.start }
        clearDrag()
        endScrub()
        editor.player.endDraft()
        if case .blade(let item) = done, let at = ops.first?["at"].int {
            cut(item, at: at)
        } else if let first = ops.first, let method = first["_method"].string, case .object(var fields) = first {
            fields["_method"] = nil
            if method == "edit.timeline.main_move", let item = fields["item"]?.string {
                store.move(editor, item: item, before: fields["before"]?.string)
            } else if method == "edit.timeline.main_trim", let item = fields["item"]?.string, let edge = fields["edge"]?.string, let to = fields["to"]?.int {
                store.trim(editor, item: item, start: edge == "start", to: to)
            } else {
                var then: ((JSON) -> Void)?
                if case .key(let id, let property, let time) = done {
                    then = { [store, editor] answer in store.land(SelectedKey(itemId: id, property: property, time: time), at: answer["time"].int, editor) }
                }
                store.run(editor, method, .object(fields), guess: guess, onSuccess: then)
            }
        } else if !ops.isEmpty {
            let label = switch done {
            case .move: "Move"
            case .marker: "Move marker"
            default: "Trim"
            }
            editor.apply(ops, label)
        } else if shown {
            show([])
        }
        if let track = doc.tracks.first(where: { $0.id == refused }) { refuse(track) }
        if let landed { editor.player.seek(doc.canvas.frameNumber(at: landed)) }
        cachedElements = nil
        redraw()
    }

    private func cancel() {
        guard drag != nil else { return }
        let shown = !trialOps.isEmpty
        clearDrag()
        endScrub()
        if shown { show([]) } else { redraw() } // An empty draft takes the unfinished edit off the picture.
    }

    private func clearDrag() {
        drag = nil
        closing = nil
        travelled = false
        edgeScroll?.stop()
        edgeScroll = nil
        round += 1
        wanted = nil
        accepted = nil
        pendingOps = []
        trialOps = []
        lastSnap = nil
        refusedTrack = nil
        art.dragBadge = nil
        art.badgeTime = nil
        art.cutTime = nil
        art.snapTime = nil
        art.ghost = nil
        art.box = nil
    }

    // MARK: VoiceOver accessibility elements

    override var accessibilityElements: [Any]? {
        get {
            if let cachedElements { return cachedElements }
            var elements: [UIAccessibilityElement] = []
            for entry in visibleBuffer {
                guard doc.tracks.indices.contains(entry.trackIndex) else { continue }
                let track = doc.tracks[entry.trackIndex]
                guard track.items.indices.contains(entry.itemIndex) else { continue }
                let item = track.items[entry.itemIndex]
                let elem = UIAccessibilityElement(accessibilityContainer: self)
                let frame = CGRect(x: entry.x, y: entry.y, width: max(entry.width, 16), height: entry.height)
                elem.accessibilityFrameInContainerSpace = frame
                let startFrame = item.start / max(doc.canvas.frame, 1)
                let lenSecs = String(format: "%.2f seconds", Flicks.seconds(item.duration))
                var state = ""
                if item.hidden { state += ", hidden" }
                if item.isMuted { state += ", muted" }
                if store.pendingClips.contains(item.id) { state += ", pending" }
                if item.media.map(store.missingMedia.contains) == true { state += ", file missing" }
                if track.locked { state += ", track locked" }
                if editor.selection.contains(item.id) { state += ", selected" }
                elem.accessibilityLabel = "\(item.title), \(item.kind.rawValue) clip on \(track.name)\(state)"
                elem.accessibilityValue = "Starts at \(timecode(startFrame, fps: doc.canvas.fps)), length \(lenSecs)\(store.effectNames[item.id].map { ", effects: " + $0.joined(separator: ", ") } ?? "")"
                elem.accessibilityTraits = editor.selection.contains(item.id) ? [.button, .selected] : .button
                var actions: [UIAccessibilityCustomAction] = [
                    UIAccessibilityCustomAction(name: "Select") { [weak self] _ in
                        guard let self else { return false }
                        self.editor.selection = [item.id]
                        return true
                    },
                ]
                if !editor.macWindow.readOnly, !track.locked {
                    let closeGaps = store.canCloseGaps && Magnet.isMain(item.id, in: doc)
                    actions += [
                        UIAccessibilityCustomAction(name: "Move left 1 frame") { [weak self] _ in
                            guard let self else { return false }
                            self.store.nudge(self.editor, items: self.store.targets(self.editor, item.id), by: -1)
                            return true
                        },
                        UIAccessibilityCustomAction(name: "Move right 1 frame") { [weak self] _ in
                            guard let self else { return false }
                            self.store.nudge(self.editor, items: self.store.targets(self.editor, item.id), by: 1)
                            return true
                        },
                    ]
                    if closeGaps, Magnet.step(item.id, later: false, in: doc).possible {
                        actions.append(UIAccessibilityCustomAction(name: "Move before the clip on the left") { [weak self] _ in
                            guard let self else { return false }
                            self.store.step(self.editor, item: item.id, later: false)
                            return true
                        })
                    }
                    if closeGaps, Magnet.step(item.id, later: true, in: doc).possible {
                        actions.append(UIAccessibilityCustomAction(name: "Move after the clip on the right") { [weak self] _ in
                            guard let self else { return false }
                            self.store.step(self.editor, item: item.id, later: true)
                            return true
                        })
                    }
                    if item.duration > doc.canvas.frame {
                        actions += [
                            UIAccessibilityCustomAction(name: "Trim start later 1 frame") { [weak self] _ in
                                guard let self else { return false }
                                let next = min(item.end - self.doc.canvas.frame, item.start + self.doc.canvas.frame)
                                if self.store.canCloseGaps, Magnet.isMain(item.id, in: self.editor.doc) {
                                    self.store.trim(self.editor, item: item.id, start: true, to: next)
                                } else {
                                    self.editor.apply([["op": "trim_start", "item": .string(item.id), "start": .int(next)]], "Trim start")
                                }
                                return true
                            },
                            UIAccessibilityCustomAction(name: "Trim end earlier 1 frame") { [weak self] _ in
                                guard let self else { return false }
                                let next = max(item.start + self.doc.canvas.frame, item.end - self.doc.canvas.frame)
                                if self.store.canCloseGaps, Magnet.isMain(item.id, in: self.editor.doc) {
                                    self.store.trim(self.editor, item: item.id, start: false, to: next)
                                } else {
                                    self.editor.apply([["op": "trim_end", "item": .string(item.id), "end": .int(next)]], "Trim end")
                                }
                                return true
                            },
                        ]
                    }
                }
                actions.append(UIAccessibilityCustomAction(name: "More actions") { [weak self] _ in
                    self?.store.activeSheet = .clipActions(item.id)
                    return true
                })
                elem.accessibilityCustomActions = actions
                elements.append(elem)
            }
            spokenClips = visibleBuffer
            cachedElements = elements
            return elements
        }
        set {}
    }
}

/// Weak bridge so `CADisplayLink` never retains `TimelineSurface`.
private final class EdgeScrollLink {
    private weak var surface: TimelineSurface?
    private var link: CADisplayLink?

    init(surface: TimelineSurface) {
        self.surface = surface
        let link = CADisplayLink(target: self, selector: #selector(step))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc private func step(_ link: CADisplayLink) {
        guard let surface else { link.invalidate(); self.link = nil; return }
        surface.edgeStep(link)
    }

    func stop() {
        link?.invalidate()
        link = nil
    }
}
