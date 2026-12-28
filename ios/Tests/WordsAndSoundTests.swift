import Foundation
import Testing
@testable import PlasticRemote

struct MacLimitTests {
    @Test func theMacsRangeAndDefaultAreUsedUntilTheUserChooses() throws {
        var limits = MacLimits()
        limits.read(["pad": ["label": "Padding", "unit": "s", "min": 0, "max": 2, "default": 0.1, "step": 0.02], "broken": ["min": 1, "max": 1]])
        #expect(limits.all.keys.sorted() == ["pad"])
        #expect(limits.value("pad") == 0.1 && limits.json("pad").isNull, "without a choice the Mac uses its own default")
        limits.chosen["pad"] = 0.5
        limits.read(["pad": ["label": "Padding", "unit": "s", "min": 0, "max": 2, "default": 0.1, "step": 0.02]])
        #expect(limits.json("pad") == 0.5, "a reload keeps the choice")
        #expect(limits.all["pad"]?.text(0.5) == "0.50 s")
    }

    @Test func numbersShowAsManyDigitsAsTheirStepNeeds() throws {
        let level = try #require(MacLimit(["unit": "dB", "min": -70, "max": 0, "default": -38, "step": 1]))
        #expect(level.text(-38) == "-38 dB" && level.initial == -38)
        let pulse = try #require(MacLimit(["unit": "%", "min": 0.01, "max": 2.0, "default": 0.1, "step": 0.01]))
        #expect(pulse.text(1.5) == "150%")
    }
}

struct AutomationTests {
    private func lane(_ keys: JSON, log: Bool = false) throws -> AutomationLane {
        try #require(AutomationLane(["id": "volume", "label": "Volume", "unit": "%", "min": log ? 20 : 0, "max": log ? 20_000 : 200,
                                     "log": .bool(log), "rest": 100, "keys": keys]))
    }

    @Test func theLineIsStraightBetweenKeysAndFlatOutsideThem() throws {
        let lane = try lane([["time": 100, "value": 0.0], ["time": 300, "value": 200.0]])
        #expect(lane.height(at: 0) == 0 && lane.height(at: 200) == 0.5 && lane.height(at: 900) == 1)
        #expect(try self.lane([]).height(at: 50) == 0.5, "without keys it shows the clip's own volume")
        let step = try self.lane([["time": 100, "value": 0.0], ["time": 100, "value": 200.0]])
        #expect(step.height(at: 101) == 1)
    }

    @Test func aFilterUsesALogScale() throws {
        let lane = try lane([], log: true)
        #expect(lane.height(20) == 0 && lane.height(20_000) == 1)
        #expect(lane.value(atHeight: 1.0 / 3) == 200)
        #expect(lane.value(atHeight: -1) == 20 && lane.value(atHeight: 7) == 20_000, "a drag cannot leave the range")
    }

    @Test func aKeyIsFoundWithinHalfAFrame() throws {
        let lane = try lane([["time": 100, "value": 50.0]])
        #expect(lane.key(at: 104, frame: 10) == 0 && lane.key(at: 105, frame: 10) == nil)
        #expect(lane.key(at: Int64.min, frame: 10) == nil)
        #expect(lane.text(.nan) == "0 %")
    }
}

struct JobSummaryTests {
    @Test func finishedJobsSayWhatTheyDid() {
        #expect(CaptionsModel.summary(["words": 90, "caption_lines": 1]) == "Captions created: 1 line.")
        #expect(CaptionsModel.summary(["words": 90, "caption_lines": 0]) == "Transcript saved.")
        #expect(CaptionsModel.summary(["joins": ["fixed": 2, "healed": 1, "faded": 0, "skipped": 1]]) == "Repaired 3 joins. 1 could not be repaired.")
        #expect(CaptionsModel.summary(["cuts": []]) == nil)
        #expect(AudioModel.summary(["repair": "hum", "part": false, "clips": 1]) == "Repaired 1 clip.")
        #expect(AudioModel.summary(["preview": false, "count": 0]) == "No silences found.")
        #expect(AudioModel.summary(["preview": true, "count": 3]) == nil)
    }

    @Test func onlyFailedSpeechWorkGetsTheCardWithTheWayOut() {
        func job(_ title: String, _ state: String) -> Job { Job(json: ["title": .string(title), "state": .string(state)]) }
        #expect(CaptionsModel.failedSpeech(job("Transcribing speech", "failed")) && CaptionsModel.failedSpeech(job("Downloading speech model", "failed")))
        #expect(!CaptionsModel.failedSpeech(job("Transcribing speech", "cancelled")) && !CaptionsModel.failedSpeech(job("Checking joins", "failed")))
    }

    @Test func aPositiveOffsetMeansTheMicrophoneWasFirst() {
        #expect(AudioModel.describe(sync: ["offset_seconds": 1.5, "confidence": 0.87]) == "The microphone started 1.50 s before the camera. Match: 87%.")
        #expect(AudioModel.describe(sync: ["offset_seconds": -2, "confidence": 0.5]) == "The microphone started 2.00 s after the camera. Match: 50%.")
        #expect(AudioModel.describe(sync: ["offset_seconds": 0, "confidence": 1]) == "Both started together. Match: 100%.")
    }

    @MainActor @Test func leavingOrDiscardingVoiceRecorderUnmutesPlayer() {
        let player = Player(project: "p", link: MacLink(mac: nil))
        let model = VoiceRecorderModel()
        model.startFollowing(player)
        #expect(player.isSilent)
        model.leave()
        #expect(!player.isSilent)

        model.startFollowing(player)
        #expect(player.isSilent)
        model.discard()
        #expect(!player.isSilent)
    }
}

@MainActor struct TranscriptCutTests {
    private func pick(_ start: Int64, _ end: Int64) -> CaptionsModel.Pick { .init(caption: "c\(start / 100)", start: start, end: end) }

    @Test func twoTapsMarkACutInEitherOrderAndAThirdStartsAgain() {
        let early = pick(110, 120), late = pick(340, 360)
        for taps in [[early, late], [late, early]] {
            let picks = taps.reduce([]) { CaptionsModel.adding($1, to: $0) }
            let span = CaptionsModel.span(of: picks)
            #expect(span?.first == early && span?.last == late)
        }
        let again = [early, late, early].reduce([]) { CaptionsModel.adding($1, to: $0) }
        #expect(again == [early])
        #expect(CaptionsModel.adding(early, to: [early]) == [early], "the same word twice is that word alone")
        #expect(CaptionsModel.span(of: []) == nil)
    }

    @Test func picksDropWhenCaptionsMoveOrDisappear() throws {
        let row = try #require(CaptionRow(json: [
            "id": "c1", "track": "t1", "text": "hello world",
            "start": 100, "end": 300, "start_frame": 0, "end_frame": 10,
            "words": [
                ["text": "hello", "start": 0, "end": 100],
                ["text": "world", "start": 100, "end": 200],
            ],
        ]))
        let wordPick = CaptionsModel.Pick(caption: "c1", start: 100, end: 200)
        let movedPick = CaptionsModel.Pick(caption: "c1", start: 150, end: 250)
        let gonePick = CaptionsModel.Pick(caption: "c9", start: 400, end: 500)
        #expect(CaptionsModel.validPicks([wordPick, movedPick, gonePick], in: [row]) == [wordPick])
        #expect(CaptionsModel.validPicks([wordPick], in: []) == nil)
        #expect(CaptionsModel.validPicks(nil, in: [row]) == nil)
    }
}

struct CaptionSearchAndCleanupTests {
    private func row(_ id: String, _ track: String, _ startMs: Int64, _ words: [(String, Int64, Int64)]) -> CaptionRow {
        let text = words.map(\.0).joined(separator: " ")
        let endMs = words.last?.2 ?? startMs
        return CaptionRow(json: [
            "id": .string(id), "track": .string(track), "text": .string(text),
            "start": .int(startMs * 705_600), "end": .int(endMs * 705_600),
            "start_frame": .int(0), "end_frame": .int(30),
            "words": .array(words.map { ["text": .string($0.0), "start": .int(($0.1 - startMs) * 705_600), "end": .int(($0.2 - startMs) * 705_600)] }),
        ])!
    }

    @Test func searchMatchesAcrossCaptionsIgnoringCaseAndPunctuation() {
        let c1 = row("c1", "t1", 0, [("Hello,", 0, 500), ("world!", 500, 1000)])
        let c2 = row("c2", "t1", 1000, [("Don't", 1000, 1500), ("stop", 1500, 2000)])
        let matches = CaptionsModel.findMatches("world dont stop", in: [c1, c2])
        #expect(matches.count == 1)
        #expect(matches[0].captionIDs == ["c1", "c2"])
        #expect(matches[0].firstCaptionID == "c1")
        #expect(matches[0].seekTime == 500 * 705_600)

        // Separate tracks never concatenate across each other.
        let other = row("c3", "t2", 1000, [("again", 1000, 1500)])
        #expect(CaptionsModel.findMatches("world again", in: [c1, other]).isEmpty)
    }

    @Test func searchFindsSignsAndScriptsWithoutSpaces() {
        let chinese = row("c1", "t1", 0, [("你好", 0, 500), ("世界", 500, 1000)])
        let arabic = row("c2", "t1", 1000, [("مَرحبا", 1000, 1500), ("بالعالم؟", 1500, 2000)])
        let next = row("c3", "t1", 2000, [("再见", 2000, 2500), ("🎉", 2500, 3000)])
        func ids(_ query: String) -> [[String]] { CaptionsModel.findMatches(query, in: [chinese, arabic, next]).map(\.captionIDs) }
        #expect(ids("你好世界") == [["c1"]] && ids("好世") == [["c1"]])
        #expect(ids("مرحبا بالعالم") == [["c2"]])
        #expect(ids("؟") == [["c2"]] && ids("🎉") == [["c3"]])
        #expect(ids("?").isEmpty && ids("  ").isEmpty)
    }

    @Test func searchSkipsHebrewVowelSignsButSplitsOnHebrewPunctuation() {
        let hebrew = row("c1", "t1", 0, [("שָׁלוֹם", 0, 500), ("עַל־יְדֵי", 500, 1000), ("סוֹף׃חָדָשׁ", 1000, 1500)])
        #expect(CaptionsModel.searchTokens("שָׁלוֹם") == ["שלום"])
        #expect(CaptionsModel.searchTokens("עַל־יְדֵי") == ["על", "ידי"])
        #expect(CaptionsModel.searchTokens("סוֹף׃חָדָשׁ") == ["סוף", "חדש"])
        #expect(CaptionsModel.findMatches("שלום על ידי", in: [hebrew]).map(\.captionIDs) == [["c1"]])
        #expect(CaptionsModel.findMatches("סוף חדש", in: [hebrew]).map(\.captionIDs) == [["c1"]])
    }

    @Test func searchFollowsNewCaptionsAndANewQuery() {
        let model = CaptionsModel()
        model.captions = [row("c1", "t1", 0, [("Hello", 0, 500)])]
        model.search = "hello"
        #expect(model.searchMatches.count == 1)
        model.search = "again"
        #expect(model.searchMatches.isEmpty)
        model.captions.append(row("c2", "t1", 500, [("again", 500, 900)]))
        #expect(model.searchMatches.map(\.firstCaptionID) == ["c2"])
    }

    @Test func cleanupPresetsApplyAndMatchNormalDefaults() {
        let model = CaptionsModel()
        model.limits.read([
            "silence_db": ["label": "dB", "unit": "dB", "min": -70, "max": 0, "default": -38, "step": 1],
            "min_silence": ["label": "Min", "unit": "s", "min": 0.05, "max": 10, "default": 0.35, "step": 0.05],
            "pad": ["label": "Pad", "unit": "s", "min": 0, "max": 2, "default": 0.1, "step": 0.02],
        ])
        #expect(model.activeCleanupPreset == "normal")
        let tight = model.cleanupPresets.first { $0.id == "tight" }!
        model.applyCleanupPreset(tight)
        #expect(model.activeCleanupPreset == "tight")
        #expect(model.limits.value("silence_db") == -32)
    }

    @Test func colorHexParsesRGBAndRGBA() {
        #expect(CaptionsModel.color(fromHex: "#FFFFFF") != nil)
        #expect(CaptionsModel.color(fromHex: "#00000080") != nil)
        #expect(CaptionsModel.color(fromHex: "bad") == nil)
        #expect(CaptionsModel.color(fromHex: "") == nil)
    }
}

struct TrackVolumeAndReplaceTests {
    @Test func trackVolumePreservesRatiosAndSkipsKeyframedClips() {
        let v1 = Item(["id": "v1", "type": "video", "audio": ["volume": 100]])
        let a1 = Item(["id": "a1", "type": "audio", "gain": ["volume": 50]])
        let keyed = Item(["id": "k1", "type": "audio", "gain": ["volume": 80, "fx": ["volumeKeyframes": [["time": 0, "value": 40]]]]])
        let track = Track(json: ["id": "t1", "name": "Music", "kind": "audio"], items: [v1, a1, keyed])
        let state = AudioModel.trackVolumeState(of: track)
        #expect(state.keyedCount == 1)
        #expect(state.snapshot.count == 2)
        #expect(state.current == 100)

        let ops = AudioModel.trackVolumeOps(snapshot: state.snapshot, base: state.current, target: 60)
        #expect(ops.count == 2)
        #expect(ops[0]["item"] == "v1" && ops[0]["set"]["audio"]["volume"] == 60)
        #expect(ops[1]["item"] == "a1" && ops[1]["set"]["gain"]["volume"] == 30)

        // When all plain clips start at 0%, lifting raises all of them together.
        let zero = AudioModel.trackVolumeOps(snapshot: [.init(id: "z", field: "gain", volume: 0)], base: 0, target: 75)
        #expect(zero.count == 1 && zero[0]["set"]["gain"]["volume"] == 75)
    }

    @Test func replaceDurationSummaryExplainsShortFiles() {
        #expect(ReplaceClipSheet.durationSummary(duration: 2.0, needed: 5.0, tooShort: true) == "Has 0:02.0 · needs 0:05.0 · Clip will shorten")
        #expect(ReplaceClipSheet.durationSummary(duration: 8.5, needed: 5.0, tooShort: false) == "0:08.5")
    }
}
