import Foundation
import Testing
@testable import PlasticRemote

struct TimelineLayoutTests {
    private func makeLargeDoc(clipCount: Int = 5000, tracks: Int = 5) -> Doc {
        var trackArray: [JSON] = []
        let perTrack = clipCount / tracks
        let frame = Flicks.perSecond / 30
        let clipLen = frame * 45
        for t in 0..<tracks {
            var items: [JSON] = []
            items.reserveCapacity(perTrack)
            for i in 0..<perTrack {
                let start = Int64(i) * clipLen
                let end = start + clipLen
                items.append([
                    "id": .string("c-\(t)-\(i)"),
                    "type": t < 3 ? "video" : "audio",
                    "name": .string("Clip \(i)"),
                    "start": .int(start),
                    "end": .int(end),
                ])
            }
            trackArray.append([
                "id": .string("t-\(t)"),
                "name": .string("Track \(t)"),
                "kind": t < 3 ? "video" : "audio",
                "items": .array(items),
            ])
        }
        return Doc(snapshot: [
            "revision": "perf",
            "frames": .int(Int64(perTrack * 45)),
            "project": [
                "name": "Perf",
                "canvas": ["width": 1920, "height": 1080, "fps": 30],
                "tracks": .array(trackArray),
            ],
        ])
    }

    @Test func binarySearchHandlesOverlappingClips() {
        let items = [
            Item(["id": "long", "type": "video", "start": 0, "end": 1000]),
            Item(["id": "a", "type": "video", "start": 100, "end": 200]),
            Item(["id": "b", "type": "video", "start": 300, "end": 400]),
            Item(["id": "c", "type": "video", "start": 600, "end": 700]),
            Item(["id": "d", "type": "video", "start": 1200, "end": 1300]),
        ]
        let index = TimelineTrackIndex(items: items)
        let range = index.visibleRange(minTime: 550, maxTime: 750)
        // "long" covers 0..1000, so prefixMaxEnd[0] == 1000 >= 550 -> range starts at 0 and stops before "d".
        #expect(range == 0..<4)
        let empty = index.visibleRange(minTime: 2000, maxTime: 3000)
        #expect(empty.isEmpty)
    }

    @Test func layoutFiveThousandClipsUnderFourMillisecondsPerFrame() {
        let doc = makeLargeDoc(clipCount: 5000, tracks: 5)
        var engine = TimelineLayoutEngine()
        engine.rebuild(for: doc)
        var buffer: [VisibleClip] = []
        buffer.reserveCapacity(128)
        let rowTops = (0..<doc.tracks.count).map { 26.0 + Double($0) * 46.0 }

        let iterations = 120
        let clock = ContinuousClock()
        let elapsed = clock.measure {
            for frame in 0..<iterations {
                let scrollX = Double(frame) * 180.0
                engine.visibleClips(
                    in: doc,
                    viewportWidth: 393,
                    viewportHeight: 320,
                    rulerHeight: 26,
                    headerWidth: 46,
                    rowHeight: 46,
                    rowTops: rowTops,
                    scale: 60,
                    scrollX: scrollX,
                    scrollY: 0,
                    middleX: 220,
                    handlePadding: 22,
                    into: &buffer
                )
            }
        }
        let perFrameMs = (Double(elapsed.components.seconds) * 1000.0 + Double(elapsed.components.attoseconds) / 1e15) / Double(iterations)
        #expect(!buffer.isEmpty)
        #expect(perFrameMs < 4.0, "5,000-clip layout took \(perFrameMs) ms/frame (budget 4 ms)")
    }

    @Test func snapPointsUseBinarySearchWindow() {
        let doc = makeLargeDoc(clipCount: 1000, tracks: 2)
        var engine = TimelineLayoutEngine()
        engine.rebuild(for: doc)
        let target = Flicks.from(seconds: 30.0)
        let points = engine.snapPoints(in: doc, around: target, reach: Flicks.from(seconds: 0.2), playhead: target, ignoring: [])
        #expect(points.contains(target))
        #expect(points.count < 20)
    }

    @Test func rulerStepRespectsMinimumSpacing() {
        #expect(TimelineRuler.step(for: 60) == 2.0)
        #expect(TimelineRuler.step(for: 200) == 0.5)
        #expect(TimelineRuler.step(for: 1) == 120.0)
    }

    @Test func docGuessesAddTrackInsertAndRippleDelete() {
        let sec = Flicks.perSecond
        var doc = Doc(snapshot: [
            "revision": "r1",
            "frames": 300,
            "project": [
                "name": "T",
                "canvas": ["width": 1920, "height": 1080, "fps": 30],
                "tracks": [
                    ["id": "v1", "kind": "video", "items": [
                        ["id": "a", "type": "video", "start": 0, "end": .int(sec)],
                        ["id": "b", "type": "video", "start": .int(sec), "end": .int(2 * sec)],
                        ["id": "c", "type": "video", "start": .int(2 * sec), "end": .int(3 * sec)],
                    ]],
                ],
            ],
        ])

        doc.guess(["op": "add_track", "id": "a1", "name": "Audio", "kind": "audio", "index": 1])
        #expect(doc.tracks.count == 2 && doc.tracks[1].id == "a1")

        doc.guess(["op": "insert", "track": "a1", "item": ["id": "s1", "type": "audio", "start": .int(sec / 2), "end": .int(5 * sec / 2)]])
        #expect(doc.tracks[1].items.count == 1)

        doc.guess(["op": "ripple_delete", "ranges": [[.int(sec), .int(2 * sec)]]])
        #expect(doc.tracks[0].items.map(\.id) == ["a", "c"])
        #expect(doc.tracks[0].items[1].start == sec)
        #expect(doc.tracks[0].items[1].end == 2 * sec)
        #expect(doc.tracks[1].items[0].end == 3 * sec / 2)
    }

    // MARK: Drags

    private let sec = Flicks.perSecond

    /// v1: a 0-2 s, b 2-4 s, a gap, c 6-8 s. a1 is locked: s 0-8 s. The file is 10 s long.
    private func edit(_ extra: JSON = [:]) -> Doc {
        func clip(_ id: String, _ from: Int64, _ to: Int64, source: Int64 = 0) -> JSON {
            (["id": .string(id), "type": "video", "media": "m", "start": .int(from * sec), "end": .int(to * sec), "src_in": .int(source * sec)] as JSON).merging(extra)
        }
        return Doc(snapshot: [
            "revision": "r1", "frames": 240,
            "project": [
                "name": "T", "canvas": ["width": 1920, "height": 1080, "fps": 30],
                "media": ["m": ["type": "video", "name": "M", "duration": .int(10 * sec)]],
                "markers": [["id": "k", "name": "K", "at": .int(5 * sec)]],
                "tracks": [
                    ["id": "v1", "kind": "video", "items": [clip("a", 0, 2, source: 1), clip("b", 2, 4), clip("c", 6, 8)]],
                    ["id": "a1", "kind": "audio", "locked": true, "items": [clip("s", 0, 8)]],
                ],
            ],
        ])
    }

    private func engine(_ doc: Doc) -> TimelineLayoutEngine {
        var engine = TimelineLayoutEngine()
        engine.rebuild(for: doc)
        return engine
    }

    @Test func timesRoundToFramesOnBothSidesOfZero() {
        let canvas = Canvas(), frame = canvas.frame
        #expect(canvas.onFrame(-frame) == -frame && canvas.onFrame(-5 * frame) == -5 * frame)
        #expect(canvas.onFrame(-frame / 3) == 0 && canvas.onFrame(-frame * 2 / 3) == -frame)
        #expect(canvas.onFrame(7 * frame + 1) == 7 * frame)
        #expect(canvas.frameNumber(at: 7 * frame) == 7 && canvas.frameNumber(at: 7 * frame + 1) == 8 && canvas.frameNumber(at: -frame) == 0)
    }

    @Test func aTouchTakesTheClipOnTop() {
        func clip(_ id: String, _ from: Int64, _ to: Int64) -> JSON { ["id": .string(id), "type": "video", "start": .int(from * sec), "end": .int(to * sec)] }
        let doc = Doc(snapshot: ["project": ["tracks": [["id": "v", "kind": "video", "items": [clip("a", 0, 100), clip("b", 45, 95), clip("c", 110, 111)]]]]])
        let engine = engine(doc)
        func hit(_ time: Double) -> String? {
            engine.hitClipIndex(in: doc, trackIndex: 0, time: Flicks.from(seconds: time), toleranceFlicks: sec).map { doc.tracks[0].items[$0].id }
        }
        #expect(hit(52) == "b" && hit(20) == "a" && hit(97) == "a")
        #expect(hit(100.4) == "a" && hit(109.5) == "c" && hit(105) == nil, "beside a clip the nearest edge counts")
    }

    @Test func fadeHandlesStayClearOfTheTrimHandles() {
        let none = TimelineLayoutEngine.fadeKnobs(left: 100, right: 300, fadeIn: 0, fadeOut: 0)
        #expect(none.incoming == 114 && none.outgoing == 286)
        let long = TimelineLayoutEngine.fadeKnobs(left: 100, right: 300, fadeIn: 60, fadeOut: 500)
        #expect(long.incoming == 160 && long.outgoing == 114)
        func fade(_ x: CGFloat) -> Bool? { TimelineLayoutEngine.fade(at: x, left: 100, right: 300, fadeIn: 0, fadeOut: 0) }
        #expect(fade(95) == nil && fade(305) == nil, "outside the clip a finger trims")
        #expect(fade(110) == true && fade(290) == false && fade(200) == nil)
    }

    @Test func aLaneHasACurveOnlyWhenAllItsKeysAgree() {
        func curve(_ lane: Bool, _ keys: [JSON]) -> String? {
            TimelineStore.curve(of: ["ease_in_out": .bool(lane), "keyframes": .array(keys.map { ["time": 0, "value": 1, "ease": $0] })])
        }
        #expect(curve(false, [nil, nil]) == "linear" && curve(true, [nil, "ease-in-out"]) == "ease-in-out")
        #expect(curve(false, [nil, "hold"]) == nil && curve(false, []) == nil)
    }

    @Test func theEndOfAMovedClipSnapsToTheNextOne() throws {
        let doc = edit(), engine = engine(doc)
        // "b" moves right: its end comes near the start of "c" while its start is near nothing.
        let start = 4 * sec - sec / 20
        let found = try #require(engine.snap([start, start + 2 * sec], in: doc, reach: sec / 10, playhead: 0, ignoring: ["b"]))
        #expect(found.point == 6 * sec && found.shift == sec / 20)
        #expect(engine.snap([9 * sec], in: doc, reach: sec / 10, playhead: 0, ignoring: []) == nil)
        #expect(engine.snap([5 * sec + 1], in: doc, reach: sec / 10, playhead: 0, ignoring: [])?.point == 5 * sec, "markers count")
    }

    @Test func aBoxTakesTheClipsItTouchesOnUnlockedTracks() {
        let doc = edit(), engine = engine(doc)
        func hits(_ from: Int64, _ to: Int64, _ top: Double, _ bottom: Double) -> [String] {
            engine.clips(in: doc, from: from, to: to, top: top, bottom: bottom, rowTops: [26, 72], rowHeight: 46)
        }
        #expect(hits(sec, 3 * sec, 30, 200) == ["a", "b"])
        #expect(hits(4 * sec, 6 * sec, 30, 60).isEmpty, "touching edges do not count")
        #expect(hits(0, 8 * sec, 80, 100).isEmpty, "the track is locked")
    }

    @Test func aRangeRunsAcrossTracksInEitherDirection() {
        let doc = edit()
        #expect(TimelineLayoutEngine.range(in: doc, from: "b", to: "s") == ["b", "c", "s"])
        #expect(TimelineLayoutEngine.range(in: doc, from: "c", to: "a") == ["a", "b", "c"])
        #expect(TimelineLayoutEngine.range(in: doc, from: "gone", to: "a") == ["a"])
    }

    @Test func gapsEndAtTheNextClip() {
        let doc = edit()
        let gap = doc.tracks[0].gap(at: 5 * sec)
        #expect(gap?.start == 4 * sec && gap?.end == 6 * sec)
        #expect(doc.tracks[0].gap(at: sec) == nil && doc.tracks[0].gap(at: 9 * sec) == nil)
        #expect(doc.tracks[1].gap(at: 9 * sec) == nil, "locked")
    }

    @Test func theGapButtonStaysInsideTheVisibleGap() throws {
        func button(_ left: Double, _ right: Double) -> (frame: CGRect, named: Bool)? {
            TimelineLayoutEngine.gapButton(left: left, right: right, laneLeft: 46, laneRight: 390, top: 26, rowHeight: 46)
        }
        #expect(button(100, 120) == nil, "no button, so nothing to tap by accident")
        let small = try #require(button(100, 150))
        #expect(!small.named && small.frame.minX >= 100 && small.frame.maxX <= 150)
        let cut = try #require(button(-500, 200))
        #expect(cut.named && cut.frame.midX == (46 + 200) / 2)
    }

    @Test func aRowIsRevealedWithTheLeastScrolling() {
        func reveal(_ top: Double, _ scroll: Double) -> Double {
            TimelineLayoutEngine.reveal(top: top, height: 46, scroll: scroll, lanes: 150, limit: 200)
        }
        #expect(reveal(60, 40) == 40 && reveal(0, 40) == 0)
        #expect(reveal(230, 40) == 126 && reveal(400, 0) == 200)
    }

    @Test func aTrimStopsWhereTheSourceEnds() {
        var doc = edit()
        // "a" starts 1 s into its source, but the timeline starts at 0.
        doc.guess(["op": "move", "item": "a", "start": .int(3 * sec)])
        doc.guess(["op": "trim_start", "item": "a", "start": 0])
        #expect(doc.item("a")?.start == 2 * sec && doc.item("a")?.json["src_in"] == 0)
        doc.guess(["op": "trim_end", "item": "b", "end": .int(100 * sec)])
        #expect(doc.item("b")?.end == 12 * sec, "10 s of source from 2 s on")
    }

    @Test func aReversedClipTrimsTheOtherEndOfItsSource() {
        var doc = edit(["speed": ["rate": 1.0, "reverse": true, "source_end": .int(6 * sec)]])
        doc.guess(["op": "trim_start", "item": "c", "start": .int(7 * sec)])
        #expect(doc.item("c")?.sourceEnd == 5 * sec && doc.item("c")?.json["src_in"] == 0)
        doc.guess(["op": "trim_start", "item": "c", "start": 0])
        #expect(doc.item("c")?.start == 2 * sec, "4 s of source are left after the 6th second")
    }

    @Test func rulerLabelsShowHoursOnlyWhenThereAreSome() {
        #expect(TimelineRuler.label(75, step: 5) == "1:15" && TimelineRuler.label(3675, step: 60) == "1:01:15")
        #expect(TimelineRuler.label(1.5, step: 0.5) == "0:01.5")
        #expect(TimelineRuler.step(for: 0.01) * 0.01 >= 64)
        #expect(TimelineRuler.step(for: 0) == 1 && TimelineRuler.step(for: .nan) == 1)
        #expect(TimelineRuler.label(.nan, step: 1) == "0:00" && TimelineRuler.label(-5, step: 1) == "0:00")
    }

    @Test func commandsMatchEveryWordInAnyOrder() {
        #expect(CommandSearch.matches("", ["Split at playhead"]))
        #expect(CommandSearch.matches("playhead SPLIT", ["Timeline", "Split at playhead"]))
        #expect(CommandSearch.matches("timeline split", ["Timeline", "Split at playhead"]))
        #expect(!CommandSearch.matches("split audio", ["Timeline", "Split at playhead"]))
    }
}
