import Foundation
import Observation

struct VoiceEntry: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let language: String
    let quality: String
}

/// A recording with sound, and how many clips play it.
struct SoundSource: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let clips: Int
    let isVideo: Bool
}

struct SoundRepair: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let needsSeparation: Bool
    /// Whether it can work on one part of a recording.
    let part: Bool
}

@Observable
final class AudioModel {
    var separationReady = false
    var elevenLabsReady = false
    var sfxKinds: [String] = []
    var musicMoods: [String] = []
    var voices: [VoiceEntry] = []
    var loadingVoices = false
    var limits = MacLimits()
    var repairs: [SoundRepair] = []
    var sources: [SoundSource] = []

    var maxVolume: Double { limits.all["volume"]?.range.upperBound ?? 200 }

    var loudnessResult: JSON?
    var silences: JSON?
    var beatsResult: JSON?
    var sync: JSON?
    var activeJobID: String?
    var loaded = false
    var problem: String?

    @ObservationIgnored private var loadTask: Task<Void, Never>?
    @ObservationIgnored private var handledJobID: String?

    func activeJob(_ editor: Editor) -> Job? {
        activeJobID.flatMap(editor.jobs.job)
    }

    func reload(_ editor: Editor) {
        // A job goes on when its panel closes, so an opened panel picks up the one that runs.
        activeJobID = activeJobID ?? editor.jobs.jobs.first { $0.kind == "sound" && $0.project == editor.id && $0.isRunning }?.id
        loadTask?.cancel()
        loadTask = Task {
            do {
                async let capCall = editor.ask("media.capabilities")
                async let statusCall = editor.ask("captions.status")
                async let sourceCall = Self.sources(editor)
                let (caps, status, found) = try await (capCall, statusCall, sourceCall)
                try Task.checkCancellation()
                elevenLabsReady = caps["elevenlabs"].bool ?? false
                sfxKinds = (caps["sfx_kinds"].array ?? []).compactMap(\.string)
                musicMoods = (caps["music_moods"].array ?? []).compactMap(\.string)
                separationReady = status["separation_ready"].bool ?? false
                limits.read(status["limits"])
                repairs = (status["repairs"].array ?? []).compactMap { entry in
                    guard let id = entry["id"].string else { return nil }
                    return SoundRepair(id: id, label: entry["label"].string ?? id,
                                       needsSeparation: entry["needs_separation"].bool ?? false, part: entry["part"].bool ?? false)
                }
                sources = found
                loaded = true
                problem = nil
            } catch is CancellationError {} catch {
                problem = error.localizedDescription
            }
        }
    }

    func reloadSources(_ editor: Editor) {
        Task { if let found = try? await Self.sources(editor) { sources = found } }
    }

    private static func sources(_ editor: Editor) async throws -> [SoundSource] {
        (try await editor.ask("sound.sources")["sources"].array ?? []).compactMap { entry in
            guard let id = entry["id"].string else { return nil }
            return SoundSource(id: id, name: entry["name"].string ?? id, clips: Int(entry["clips"].int ?? 0), isVideo: entry["video"].bool ?? false)
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    func cancel() {
        loadTask?.cancel()
    }

    func loadVoices(_ editor: Editor, engine: String, search: String = "") {
        loadingVoices = true
        Task {
            defer { loadingVoices = false }
            var params: JSON = ["engine": .string(engine)]
            let trimmed = search.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty { params["search"] = .string(trimmed) }
            guard let res = try? await editor.ask("media.voices", params) else {
                voices = []
                return
            }
            let list = res["voices"].array ?? res.array ?? []
            voices = list.compactMap { entry in
                let name = entry["name"].string ?? entry["id"].string ?? ""
                let id = entry["voice_id"].string ?? entry["name"].string ?? name
                guard !id.isEmpty else { return nil }
                return VoiceEntry(
                    id: id,
                    name: name,
                    language: entry["language"].string ?? "",
                    quality: entry["quality"].string ?? ""
                )
            }
        }
    }

    // MARK: Clip & Track edits

    func muteClips(_ editor: Editor, items: [String]) {
        editor.run("edit.sound.mute", ["items": .array(items.map(JSON.string))])
    }

    func detachAudio(_ editor: Editor, items: [String]) {
        editor.run("edit.sound.detach", ["items": .array(items.map(JSON.string))])
    }

    func setTrackMuted(_ editor: Editor, trackID: String, muted: Bool) {
        editor.run("edit.sound.mute_track", ["track": .string(trackID), "muted": .bool(muted)])
    }

    func setTrackSolo(_ editor: Editor, trackID: String, solo: Bool) {
        editor.run("edit.sound.solo_track", ["track": .string(trackID), "solo": .bool(solo)])
    }

    // MARK: Volume helpers (batched into one undo step on finger lift)

    struct VolumeSnapshot: Equatable, Sendable {
        let id: String
        let field: String
        let volume: Double
    }

    struct TrackVolumeState: Equatable, Sendable {
        let snapshot: [VolumeSnapshot]
        let keyedCount: Int
        let current: Double
    }

    nonisolated static func volumeField(for item: Item) -> String {
        item.kind == .video ? "audio" : "gain"
    }

    nonisolated static func trackVolumeState(of track: Track) -> TrackVolumeState {
        let sounding = track.items.filter(\.hasAudio)
        let plain = sounding.filter { $0.volumeKeyframes.isEmpty }
        let keyedCount = sounding.count - plain.count
        let snapshot = plain.map { VolumeSnapshot(id: $0.id, field: volumeField(for: $0), volume: $0.volume) }
        // Track level tracks the loudest plain clip so scaling preserves ratios without clipping.
        let current = snapshot.map(\.volume).max() ?? 0
        return TrackVolumeState(snapshot: snapshot, keyedCount: keyedCount, current: current)
    }

    nonisolated static func trackVolumeOps(
        snapshot: [VolumeSnapshot],
        base: Double,
        target: Double,
        maxVolume: Double = 200
    ) -> [JSON] {
        let clamped = min(max(0, target), maxVolume)
        return snapshot.compactMap { entry in
            let next: Double
            if base > 0 {
                next = min(max(0, entry.volume * (clamped / base)), maxVolume)
            } else {
                next = clamped
            }
            let rounded = Int64(next.rounded())
            guard rounded != Int64(entry.volume.rounded()) else { return nil }
            return ["op": "patch", "item": .string(entry.id), "set": [entry.field: ["volume": .int(rounded)]]]
        }
    }

    nonisolated static func clipVolumeOp(item: Item, volume: Double, maxVolume: Double = 200) -> JSON {
        let rounded = Int64(min(max(0, volume), maxVolume).rounded())
        return ["op": "patch", "item": .string(item.id), "set": [volumeField(for: item): ["volume": .int(rounded)]]]
    }

    func applyTrackVolume(_ editor: Editor, snapshot: [VolumeSnapshot], base: Double, target: Double) {
        // A clip that was deleted while the slider moved must not make the Mac refuse all of them.
        let there = snapshot.filter { editor.doc.item($0.id) != nil }
        let ops = Self.trackVolumeOps(snapshot: there, base: base, target: target, maxVolume: maxVolume)
        // Back where it was: nothing to save, but the player still has the last try.
        guard !ops.isEmpty else { return editor.player.draft([]) }
        editor.apply(ops, "Track volume")
    }

    func applyClipVolume(_ editor: Editor, item: Item, volume: Double) {
        let rounded = Int64(min(max(0, volume), maxVolume).rounded())
        guard rounded != Int64(item.volume.rounded()) else { return editor.player.draft([]) }
        editor.apply([Self.clipVolumeOp(item: item, volume: volume, maxVolume: maxVolume)], "Clip volume")
    }

    // MARK: Jobs

    private func start(_ editor: Editor, _ method: String, _ params: JSON = [:]) {
        Task {
            do {
                activeJobID = try await editor.jobs.start(method, params.merging(["project": .string(editor.id)])).id
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    /// Clean voice, Remove music or Split vocals on one clip only.
    func runClipJob(_ editor: Editor, method: String, itemID: String) {
        start(editor, method, ["item": .string(itemID)])
    }

    func installSeparation(_ editor: Editor) {
        start(editor, "sound.separation_setup")
    }

    /// Repairs the recording that a clip plays, in every clip that uses it, or only its part as a new file.
    func repair(_ editor: Editor, _ repair: SoundRepair, itemID: String, part: Bool) {
        start(editor, "sound.repair", ["item": .string(itemID), "repair": .string(repair.id), "part": .bool(part && repair.part)])
    }

    func syncMicrophone(_ editor: Editor, camera: String, microphone: String, apply: Bool) {
        sync = nil
        start(editor, "sound.sync", ["camera": .string(camera), "microphone": .string(microphone), "apply": .bool(apply)])
    }

    func compressVoice(_ editor: Editor, itemID: String, replace: Bool) {
        start(editor, "sound.compress", ["item": .string(itemID), "ceiling": limits.json("ceiling"), "replace": .bool(replace)])
    }

    func removeSilences(_ editor: Editor, items: [String], preview: Bool) {
        silences = nil
        start(editor, "sound.remove_silences", [
            "items": .array(items.map(JSON.string)),
            "threshold_db": limits.json("silence_db"),
            "min_duration": limits.json("clip_min_silence"),
            "pad_ms": limits.json("clip_pad_ms"),
            "preview": .bool(preview),
        ])
    }

    /// Measures the mix, a part of it, or the part of a recording that one clip plays.
    func measureLoudness(_ editor: Editor, itemID: String? = nil, frames: Range<Int64>? = nil) {
        loudnessResult = nil
        var params: JSON = [:]
        if let itemID { params["item"] = .string(itemID) }
        if let frames {
            params["from"] = .number(Flicks.seconds(frames.lowerBound * editor.doc.canvas.frame))
            params["to"] = .number(Flicks.seconds(frames.upperBound * editor.doc.canvas.frame))
        }
        start(editor, "sound.loudness", params)
    }

    func normalizeMix(_ editor: Editor) {
        loudnessResult = nil
        start(editor, "sound.normalize", ["target": limits.json("target"), "ceiling": limits.json("ceiling")])
    }

    func duckTrack(_ editor: Editor, trackID: String, off: Bool) {
        start(editor, "sound.duck_track", [
            "track": .string(trackID),
            "amount": limits.json("duck_amount"),
            "threshold": limits.json("duck_threshold"),
            "attack": limits.json("duck_attack"),
            "release": limits.json("duck_release"),
            "off": .bool(off),
        ])
    }

    /// Finds beats in a whole recording, or only in the part that `itemID` plays.
    func detectBeats(_ editor: Editor, mediaID: String, itemID: String?, markers: Bool, pulseItem: String?) {
        beatsResult = nil
        var params: JSON = [
            "media": .string(mediaID),
            "every": limits.json("beat_every"),
            "markers": .bool(markers),
            "amount": limits.json("pulse"),
        ]
        if let itemID { params["item"] = .string(itemID) }
        if let pulseItem { params["pulse"] = .string(pulseItem) }
        start(editor, "sound.beats", params)
    }

    func generateVoice(
        _ editor: Editor,
        text: String,
        engine: String,
        voice: String?,
        at: Double,
        captions: Bool,
        speed: Double,
        stability: Double,
        style: Double
    ) {
        var params: JSON = [
            "text": .string(text),
            "engine": .string(engine),
            "at": .number(at),
            "captions": .bool(captions),
        ]
        if let voice, !voice.isEmpty { params["voice"] = .string(voice) }
        if engine == "elevenlabs" {
            params["speed"] = .number(speed)
            params["stability"] = .number(stability)
            params["style"] = .number(style)
        }
        start(editor, "media.generate_voice", params)
    }

    func generateMusic(_ editor: Editor, mood: String, from: Double, to: Double?, bpm: Double?, volume: Int, underSpeech: Bool, replace: Bool = false) {
        var params: JSON = [
            "mood": .string(mood),
            "under_speech": .bool(underSpeech),
            "replace": .bool(replace),
            "from": .number(from),
            "volume": .int(Int64(volume)),
        ]
        if let to { params["to"] = .number(to) }
        if let bpm { params["bpm"] = .number(bpm) }
        start(editor, "media.generate_music", params)
    }

    func generateSFX(_ editor: Editor, kind: String, at: Double, duration: Double?, volume: Int) {
        var params: JSON = [
            "kind": .string(kind),
            "at": .number(at),
            "volume": .int(Int64(volume)),
        ]
        if let duration { params["duration"] = .number(duration) }
        start(editor, "media.generate_sfx", params)
    }

    /// The panel and a page on top of it both report. Each job counts once.
    func handleJobUpdate(_ editor: Editor, job: Job) {
        guard job.id == activeJobID, job.id != handledJobID, !job.isRunning else { return }
        handledJobID = job.id
        guard job.isDone else { return }
        let result = job.result
        if !result["integrated_lufs"].isNull || !result["before"].isNull { loudnessResult = result }
        if result["preview"].bool == true { silences = result }
        if !result["bpm"].isNull || !result["beats"].isNull { beatsResult = result }
        if !result["sync"].isNull { sync = result["sync"] }
        editor.notice = Editor.Notice(text: Self.summary(result) ?? "Done: \(job.title).")
        reload(editor)
    }

    /// What a finished job did, for jobs that show nothing else.
    nonisolated static func summary(_ result: JSON) -> String? {
        if result["replaced"].bool == false { return "The new music is there, but the old music could not be removed. Delete it on the timeline." }
        if !result["repair"].isNull {
            if result["part"].bool == true { return "The repaired part is in Media." }
            let clips = result["clips"].int ?? 0
            return clips == 1 ? "Repaired 1 clip." : "Repaired \(clips) clips."
        }
        if result["preview"].bool == false {
            let count = result["count"].int ?? 0
            return count == 0 ? "No silences found." : String(format: "Removed %.1f s of silence.", result["removed_seconds"].double ?? 0)
        }
        return nil
    }

    /// A sentence about two compared recordings. The offset is the microphone's time when the camera starts.
    nonisolated static func describe(sync: JSON) -> String {
        let offset = sync["offset_seconds"].double ?? 0
        let match = Int(((sync["confidence"].double ?? 0) * 100).rounded())
        let order = offset >= 0 ? "before" : "after"
        let start = abs(offset) < 0.001 ? "Both started together."
            : String(format: "The microphone started %.2f s \(order) the camera.", abs(offset))
        return "\(start) Match: \(match)%."
    }
}
