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
