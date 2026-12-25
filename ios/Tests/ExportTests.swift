import Foundation
import Testing
@testable import PlasticRemote

struct RangeDragTests {
    private func drag(_ grip: RangeDrag.Grip, _ range: Range<Int64>, from anchor: Int64, to frame: Int64, longest: Int64? = nil) -> Range<Int64> {
        RangeDrag(grip: grip, range: range, anchor: anchor).moved(to: frame, total: 300, longest: longest)
    }

    @Test func handlesStopAtTheOtherEndAndTheTimeline() {
        #expect(drag(.start, 100..<200, from: 100, to: 60) == 60..<200)
        #expect(drag(.start, 100..<200, from: 100, to: 900) == 199..<200)
        #expect(drag(.end, 100..<200, from: 200, to: 20) == 100..<101)
        #expect(drag(.end, 100..<200, from: 200, to: 900) == 100..<300)
    }

    @Test func theInsideMovesWithItsLength() {
        #expect(drag(.inside, 100..<200, from: 150, to: 170) == 120..<220)
        #expect(drag(.inside, 100..<200, from: 150, to: 900) == 200..<300)
        #expect(drag(.inside, 100..<200, from: 150, to: -900) == 0..<100)
    }

    @Test func aDragOutsideDrawsANewRange() {
        #expect(drag(.outside, 100..<200, from: 20, to: 50) == 20..<50)
        #expect(drag(.outside, 100..<200, from: 50, to: 20) == 20..<50)
        #expect(drag(.outside, 100..<200, from: 300, to: 300) == 299..<300)
    }

    @Test func aGifKeepsItsLongestLength() {
        #expect(drag(.start, 100..<200, from: 100, to: 0, longest: 120) == 80..<200)
        #expect(drag(.end, 100..<200, from: 200, to: 300, longest: 120) == 100..<220)
        #expect(drag(.outside, 0..<100, from: 250, to: 250, longest: 120) == 200..<300, "it moves there and does not draw")
    }

    @Test func aNarrowRangeHasInAboveAndOutBelow() {
        #expect(RangeDrag.grip(at: 101, upper: true, start: 100, end: 104, reach: 22) == .start)
        #expect(RangeDrag.grip(at: 101, upper: false, start: 100, end: 104, reach: 22) == .end)
        #expect(RangeDrag.grip(at: 195, upper: true, start: 100, end: 200, reach: 22) == .end)
        #expect(RangeDrag.grip(at: 150, upper: true, start: 100, end: 200, reach: 22) == .inside)
        #expect(RangeDrag.grip(at: 50, upper: true, start: 100, end: 200, reach: 22) == .outside)
    }

    @Test func savedTimesAreCutToTheTimeline() {
        let second = Flicks.perSecond
        #expect(RangeDrag.frames(nil, nil, fps: 30, total: 150) == 0..<150)
        #expect(RangeDrag.frames(second, 60 * second, fps: 30, total: 150) == 30..<150)
        #expect(RangeDrag.frames(20 * second, 60 * second, fps: 30, total: 150) == 149..<150)
        #expect(RangeDrag.frames(nil, nil, fps: 10, total: 900, longest: 300) == 0..<300)
        #expect(RangeDrag.zoomed(100..<200, total: 300) == 50..<250)
        #expect(RangeDrag.zoomed(0..<10, total: 300) == 0..<48)
    }

    @Test func extremeTotalsAndFpsStaySafe() {
        let shrunk = RangeDrag(grip: .inside, range: 0..<500, anchor: 100).moved(to: 120, total: 100)
        #expect(shrunk == 0..<100)
        #expect(RangeDrag.centred(0..<500, on: 50, total: 100) == 0..<100)
        #expect(RangeDrag.frames(nil, nil, fps: Int64.max, total: 10) == 0..<10)
    }
}

struct ExportOutcomeTests {
    private let records = [ExportFileRecord(["id": "a", "name": "cut.mp4", "job": "7"]), ExportFileRecord(["id": "b", "name": "cut.srt", "job": "7"]),
                           ExportFileRecord(["id": "c", "name": "bad.mp4", "job": "8", "error": "No space", "log_file": "export-1.log"])]

    private func job(_ state: String, _ more: JSON = [:]) -> Job { Job(json: (["id": "7", "state": .string(state)] as JSON).merging(more)) }

    @Test func aRunningExportHasNoOutcome() {
        #expect(ExportOutcome.of("7", job: job("running"), records: [], upToDate: true) == nil)
    }

    @Test func aFinishedJobNamesItsFiles() {
        let done = job("done", ["result": ["files": [["id": "a", "name": "cut.mp4"], ["id": "b", "name": "cut.srt"]]]])
        #expect(ExportOutcome.of("7", job: done, records: [], upToDate: false)?.files.map(\.id) == ["a", "b"])
        #expect(ExportOutcome.of("7", job: job("cancelled"), records: [], upToDate: true)?.cancelled == true)
    }

    @Test func aMacThatForgotTheJobStillHasTheFiles() {
        #expect(ExportOutcome.of("7", job: nil, records: records, upToDate: true)?.files.map(\.name) == ["cut.mp4", "cut.srt"])
        let failed = ExportOutcome.of("8", job: nil, records: records, upToDate: true)
        #expect(failed?.error == "No space" && failed?.files.isEmpty == true && failed?.record?.hasLog == true)
    }

    @Test func nothingIsCalledLostBeforeTheListsAreFresh() {
        #expect(ExportOutcome.of("9", job: nil, records: records, upToDate: false) == nil)
        #expect(ExportOutcome.of("9", job: nil, records: records, upToDate: true)?.error != nil)
    }

    @Test func photoDeliverySkipsWhenOffOrAlreadySavedAndNeverDoubles() {
        let video = ExportFileRecord(["id": "v1", "name": "cut.mp4", "kind": "video", "job": "7"])
        let srt = ExportFileRecord(["id": "s1", "name": "cut.srt", "kind": "subtitles", "job": "7"])
        let ready = ExportOutcome(files: [srt, video], record: video)
        let failed = ExportOutcome(error: "No space")
        let cancelled = ExportOutcome(cancelled: true)

        #expect(ExportStore.deliveryAction(forPhotos: "7", goesToPhotos: false, delivering: nil, outcome: ready, savedToPhotos: [], savingToPhotos: []) == .clear)
        #expect(ExportStore.deliveryAction(forPhotos: "7", goesToPhotos: true, delivering: "7", outcome: ready, savedToPhotos: [], savingToPhotos: []) == .wait)
        #expect(ExportStore.deliveryAction(forPhotos: "7", goesToPhotos: true, delivering: nil, outcome: ready, savedToPhotos: ["v1"], savingToPhotos: []) == .clear)
        #expect(ExportStore.deliveryAction(forPhotos: "7", goesToPhotos: true, delivering: nil, outcome: ready, savedToPhotos: [], savingToPhotos: ["v1"]) == .wait)
        #expect(ExportStore.deliveryAction(forPhotos: "7", goesToPhotos: true, delivering: nil, outcome: failed, savedToPhotos: [], savingToPhotos: []) == .clear)
        #expect(ExportStore.deliveryAction(forPhotos: "7", goesToPhotos: true, delivering: nil, outcome: cancelled, savedToPhotos: [], savingToPhotos: []) == .clear)
        #expect(ExportStore.deliveryAction(forPhotos: "7", goesToPhotos: true, delivering: nil, outcome: ready, savedToPhotos: [], savingToPhotos: []) == .save("7", video))
    }

    @Test func awayProgressClampsAndIgnoresNonFiniteValues() {
        #expect(Away.nextProgress(current: 100, work: [Away.Work(title: "Export", progress: .nan)]) > 100)
        #expect(Away.nextProgress(current: 100, work: [Away.Work(title: "Export", progress: 2.5)]) == 980)
        #expect(Away.nextProgress(current: 500, work: [Away.Work(title: "Export", progress: 0.1)]) == 500)
    }
}

struct ExportDraftTests {
    @Test func aStillGetsItsNameFromTheMac() {
        var draft = ExportDraft()
        draft.name = "cut"
        #expect(draft.toJSON(selection: [])["name"] == "cut")
        draft.destination = "frame"
        #expect(draft.toJSON(selection: [])["name"].isNull)
    }

    @Test func aPresetClearsTypedValues() {
        var draft = ExportDraft()
        (draft.customWidth, draft.customHeight, draft.bitrate) = (640, 800, 33)
        #expect(draft.toJSON(selection: [])["custom_width"] == 640 && draft.toJSON(selection: [])["bitrate_mbps"] == 33)
        draft.applyPreset(ExportPresetOption(["id": "reel"]))
        #expect(draft.toJSON(selection: [])["custom_width"].isNull && draft.toJSON(selection: [])["bitrate_mbps"].isNull)
    }

    @Test func aNonMP4PresetClearsSubtitleTrack() {
        var draft = ExportDraft()
        draft.subtitleTrack = true
        draft.applyPreset(ExportPresetOption(["id": "web", "container": "webm"]))
        #expect(!draft.subtitleTrack)
        #expect(draft.toJSON(selection: [])["subtitle_track"] == false)

        draft.subtitleTrack = true
        draft.applyPreset(ExportPresetOption(["id": "reel", "container": "mp4"]))
        #expect(draft.subtitleTrack)
    }

    private let reel = ExportPresetOption(["id": "reel", "format_index": 0, "codec_index": 1, "size_index": 2, "aspect_index": 2, "fps_index": 3, "quality_index": 1, "bitrate_mbps": 20])
    private let own = ExportPresetOption(["id": "alpha", "format_index": 1, "size_index": 0, "aspect_index": 0, "fps_index": 0])

    @Test func aPresetWithItsOwnCodecLeavesNoOldCodec() {
        var draft = ExportDraft()
        draft.codecIndex = 4
        draft.applyPreset(own)
        #expect(draft.codecIndex == 0 && draft.activePreset(in: [reel, own])?.id == "alpha")
        draft.presetID = nil
        #expect(draft.activePreset(in: [reel, own]) == nil, "without its ID it would be another file")
    }

    @Test func settingsThatMatchAPresetLightIt() {
        var draft = ExportDraft()
        draft.applyPreset(reel)
        draft.presetID = nil
        #expect(draft.activePreset(in: [own, reel])?.id == "reel")
        draft.bitrate = 33
        #expect(draft.activePreset(in: [own, reel]) == nil)
    }

    @Test func sourceSizeHasTheShapeOfTheProject() {
        var draft = ExportDraft()
        (draft.aspectIndex, draft.customWidth, draft.customHeight) = (2, 640, 800)
        draft.chooseSize(3)
        #expect(draft.aspectIndex == 2 && draft.customWidth == nil)
        draft.chooseSize(0)
        #expect(draft.aspectIndex == 0)
    }

    @Test func aSavedPresetCountsOnlyWhileItsSettingsStand() {
        func loaded(size: JSON) -> ExportDraft {
            let json: JSON = ["presets": [["id": "alpha", "format_index": 1, "size_index": 0, "aspect_index": 0, "fps_index": 0]],
                              "saved": ["preset": "alpha", "format_index": 1, "codec_index": 0, "size_index": size, "aspect_index": 0, "fps_index": 0]]
            var draft = ExportDraft()
            draft.loadSaved(from: json, catalogue: ExportOptionsCatalogue(json))
            return draft
        }
        #expect(loaded(size: 0).presetID == "alpha")
        #expect(loaded(size: 2).presetID == nil)
    }
}

struct AgeTests {
    @Test func saysHowLongAgoInOneUnit() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        #expect(ageText(now - 20, now: now) == "Just now")
        #expect(ageText(now - 605, now: now) == "10 min ago")
        #expect(ageText(now - 3 * 3600, now: now) == "3 h ago")
        #expect(!ageText(now - 3 * 86400, now: now).contains("ago"))
    }
}
