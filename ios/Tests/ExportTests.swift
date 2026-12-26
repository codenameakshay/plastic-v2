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

struct ExportDeliveryAndOptionsTests {
    @MainActor @Test func pendingPhotoDeliveryPersistsAndSavesExactlyOnceAcrossRestarts() throws {
        let suiteName = "plastic-export-test-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let first = ExportDelivery(defaults: defaults)
        first.expectPhotos(jobID: "job-1", projectID: "proj-1")
        #expect(first.pendingPhotoJobs(for: "proj-1") == ["job-1"])
        #expect(first.isPendingPhotos(jobID: "job-1"))

        // Simulated restart reads the pending job back from disk.
        let restarted = ExportDelivery(defaults: defaults)
        #expect(restarted.pendingPhotoJobs(for: "proj-1") == ["job-1"])
        restarted.markAutoSaved(jobID: "job-1")
        #expect(restarted.pendingPhotoJobs(for: "proj-1").isEmpty)
        #expect(restarted.wasAutoSaved(jobID: "job-1"))

        // Even if the same job is enqueued again after another restart, it stays marked done.
        let afterSave = ExportDelivery(defaults: defaults)
        afterSave.expectPhotos(jobID: "job-1", projectID: "proj-1")
        #expect(afterSave.pendingPhotoJobs(for: "proj-1").isEmpty)
        #expect(afterSave.wasAutoSaved(jobID: "job-1"))

        afterSave.expectShare(jobID: "job-2", projectID: "proj-1")
        #expect(afterSave.isPendingShare(jobID: "job-2"))
        afterSave.discardAll()
        #expect(!afterSave.isPendingShare(jobID: "job-2"))
        #expect(!afterSave.wasAutoSaved(jobID: "job-1"))
    }

    @MainActor @Test func twoExportsOfOneProjectBothGoToPhotosAndAnOlderVersionsJobIsKept() throws {
        let suiteName = "plastic-export-test-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }
        defaults.set("job-old", forKey: "export-photos-proj-1")
        let delivery = ExportDelivery(defaults: defaults)
        delivery.expectPhotos(jobID: "job-1", projectID: "proj-1")
        delivery.expectPhotos(jobID: "job-2", projectID: "proj-1")
        #expect(delivery.pendingPhotoJobs(for: "proj-1") == ["job-1", "job-2", "job-old"])
        delivery.markAutoSaved(jobID: "job-2")
        #expect(ExportDelivery(defaults: defaults).pendingPhotoJobs(for: "proj-1") == ["job-1", "job-old"])
        // One that failed is over, and one that nobody knows about yet waits.
        delivery.deliverPhotoOutcome(jobID: "job-1", outcome: ExportOutcome(error: "No space"))
        delivery.deliverPhotoOutcome(jobID: "job-old", outcome: nil)
        #expect(delivery.pendingPhotoJobs(for: "proj-1") == ["job-old"])
        // Photos takes no WebM. Without this the phone fetches all of it first.
        let webm = ExportFileRecord(["id": "w", "name": "cut.webm", "kind": "video", "can_save_to_photos": false])
        delivery.deliverPhotoOutcome(jobID: "job-old", outcome: ExportOutcome(files: [webm], record: webm))
        #expect(delivery.pendingPhotoJobs(for: "proj-1").isEmpty && delivery.noticeEvent?.notice.isError == true)
    }

    @Test func theShareSheetNeverOpensOverSomethingElse() {
        #expect(!ExportDelivery.mayOpenShare(sheets: 0, watching: false, typing: false), "the timeline")
        #expect(ExportDelivery.mayOpenShare(sheets: 1, watching: true, typing: false), "the Export panel itself")
        #expect(!ExportDelivery.mayOpenShare(sheets: 1, watching: false, typing: false), "another panel")
        #expect(!ExportDelivery.mayOpenShare(sheets: 2, watching: true, typing: false), "a sheet over the Export panel")
        #expect(!ExportDelivery.mayOpenShare(sheets: 1, watching: true, typing: true))
    }

    @Test func autoShareOnlyRunsWhenFinishedAndAppIsActive() {
        let video = ExportFileRecord(["id": "v1", "name": "cut.mp4", "kind": "video", "job": "7"])
        let ready = ExportOutcome(files: [video], record: video)
        let failed = ExportOutcome(error: "No space")

        #expect(ExportDelivery.shareAction(jobID: "7", pending: false, alreadyShared: false, isAppActive: true, outcome: ready) == .wait)
        #expect(ExportDelivery.shareAction(jobID: "7", pending: true, alreadyShared: true, isAppActive: true, outcome: ready) == .clear)
        #expect(ExportDelivery.shareAction(jobID: "7", pending: true, alreadyShared: false, isAppActive: true, outcome: nil) == .wait)
        #expect(ExportDelivery.shareAction(jobID: "7", pending: true, alreadyShared: false, isAppActive: true, outcome: failed) == .clear)
        #expect(ExportDelivery.shareAction(jobID: "7", pending: true, alreadyShared: false, isAppActive: false, outcome: ready) == .clear)
        #expect(ExportDelivery.shareAction(jobID: "7", pending: true, alreadyShared: false, isAppActive: true, outcome: ready) == .share(video))
    }

    @Test func moreOptionsOpensOnlyWhenNonDefault() {
        let catalogue = ExportOptionsCatalogue([
            "gif": ["defaults": ["size_index": 0, "rate_index": 1, "palette_index": 2, "dither_index": 1]],
        ])
        let clean = ExportDraft()
        #expect(!ExportStore.hasNonDefaultMoreOptions(draft: clean, catalogue: catalogue))

        var audio = clean; audio.destination = "audio"
        #expect(!ExportStore.hasNonDefaultMoreOptions(draft: audio, catalogue: catalogue))
        var frame = clean; frame.destination = "frame"
        #expect(!ExportStore.hasNonDefaultMoreOptions(draft: frame, catalogue: catalogue))
        var gif = clean; gif.destination = "gif"
        #expect(!ExportStore.hasNonDefaultMoreOptions(draft: gif, catalogue: catalogue))

        var xml = clean; xml.destination = "fcpxml"
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: xml, catalogue: catalogue))
        var range = clean; range.rangeMode = "custom"
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: range, catalogue: catalogue))
        var loud = clean; loud.normalizeLoudness = true
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: loud, catalogue: catalogue))
        var srt = clean; srt.srtSidecar = true
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: srt, catalogue: catalogue))
        var noBurn = clean; noBurn.burnCaptions = false
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: noBurn, catalogue: catalogue))
        var folder = clean; folder.folder = "downloads"
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: folder, catalogue: catalogue))
        var codec = clean; codec.codecIndex = 1
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: codec, catalogue: catalogue))
        var bitrate = clean; bitrate.bitrate = 20
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: bitrate, catalogue: catalogue))
        var mark = clean; mark.watermark = true
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: mark, catalogue: catalogue))
        var fps = clean; fps.fpsIndex = 2
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: fps, catalogue: catalogue))
        for path in [\ExportDraft.sizeIndex, \.aspectIndex, \.qualityIndex] {
            var changed = clean; changed[keyPath: path] = 2
            #expect(ExportStore.hasNonDefaultMoreOptions(draft: changed, catalogue: catalogue))
        }
        var named = clean; named.name = "Holiday"
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: named, catalogue: catalogue))
        named.name = catalogue.defaultName
        #expect(!ExportStore.hasNonDefaultMoreOptions(draft: named, catalogue: catalogue))
        var gifRate = gif; gifRate.gifRateIndex = 0
        #expect(ExportStore.hasNonDefaultMoreOptions(draft: gifRate, catalogue: catalogue))
    }
}
