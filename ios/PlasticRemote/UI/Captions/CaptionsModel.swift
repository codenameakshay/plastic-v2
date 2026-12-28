import Foundation
import Observation
import SwiftUI

struct CaptionPresetInfo: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let isSubject: Bool
    let previewPath: String
}

/// A word with its times from the caption's start. The Mac checks an edit against all three.
nonisolated struct CaptionWordInfo: Equatable, Sendable {
    let text: String
    let start: Int64
    let end: Int64

    init(_ json: JSON) {
        text = json["text"].string ?? ""
        start = json["start"].int ?? 0
        end = json["end"].int ?? 0
    }

    var json: JSON { ["text": .string(text), "start": .int(start), "end": .int(end)] }
}

struct CaptionRow: Identifiable, Equatable, Sendable {
    let id: String
    let track: String
    let trackName: String
    let locked: Bool
    let start: Int64
    let end: Int64
    let startFrame: Int64
    let endFrame: Int64
    var text: String
    let words: [CaptionWordInfo]
    let preset: String
    var position: String
    var highlight: String
    var textColor: String?
    var backgroundColor: String?
    let wordsPerLine: Int
    var behindSubject: Bool
    let hasVideoBelow: Bool

    init?(json: JSON) {
        guard let id = json["id"].string else { return nil }
        self.id = id
        track = json["track"].string ?? ""
        trackName = json["track_name"].string ?? "Captions"
        locked = json["locked"].bool ?? false
        start = json["start"].int ?? 0
        end = json["end"].int ?? 0
        startFrame = json["start_frame"].int ?? 0
        endFrame = json["end_frame"].int ?? 0
        text = json["text"].string ?? ""
        words = (json["words"].array ?? []).map(CaptionWordInfo.init)
        preset = json["style"]["preset"].string ?? ""
        position = json["style"]["position"].string ?? "auto"
        highlight = json["style"]["highlight"].string ?? ""
        textColor = json["style"]["text_color"].string
        backgroundColor = json["style"]["background_color"].string
        wordsPerLine = Int(json["words_per_line"].int ?? 6)
        behindSubject = json["behind_subject"].bool ?? false
        hasVideoBelow = json["has_video_below"].bool ?? false
    }
}

/// A plain clean-up strength provided by the Mac.
nonisolated struct CleanupPresetInfo: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let description: String
    let silenceDB: Double
    let minSilence: Double
    let pad: Double

    static let fallback: [CleanupPresetInfo] = [
        .init(id: "gentle", label: "Gentle", description: "Keeps natural breaths and only trims long pauses.", silenceDB: -44, minSilence: 0.6, pad: 0.16),
        .init(id: "normal", label: "Normal", description: "Balanced pacing for most talking videos.", silenceDB: -38, minSilence: 0.35, pad: 0.1),
        .init(id: "tight", label: "Tight", description: "Cuts shorter pauses closer to each word.", silenceDB: -32, minSilence: 0.2, pad: 0.06),
    ]

    init(id: String, label: String, description: String, silenceDB: Double, minSilence: Double, pad: Double) {
        self.id = id
        self.label = label
        self.description = description
        self.silenceDB = silenceDB
        self.minSilence = minSilence
        self.pad = pad
    }

    init?(_ json: JSON) {
        guard let id = json["id"].string,
              let silenceDB = json["silence_db"].double,
              let minSilence = json["min_silence"].double,
              let pad = json["pad"].double else { return nil }
        self.id = id
        label = json["label"].string ?? id.capitalized
        description = json["description"].string ?? ""
        self.silenceDB = silenceDB
        self.minSilence = minSilence
        self.pad = pad
    }
}

/// A phrase match across one or more adjacent captions on the same track.
nonisolated struct CaptionSearchMatch: Identifiable, Equatable, Sendable {
    let id: String
    let firstCaptionID: String
    let captionIDs: [String]
    let seekTime: Int64
    let snippet: String
}

/// A preset that was just applied. It can be taken back only while it is the newest edit.
struct PresetReceipt: Equatable {
    let preset: String
    let count: Int
    let itemID: String
    let revision: String
}

/// What to save as subtitles: the captions, everything that is said, or one recording.
struct SubtitleRequest: Identifiable {
    let id = UUID()
    let format: String
    var source = "captions"
    var media: String?
}

struct SubtitleFile {
    let name: String
    let text: String
    let url: URL
}

@Observable
final class CaptionsModel {
    var whisperReady = false
    var whisperModelSize: Int64 = 0
    var hasMedia = false
    var hasAudioMedia = false
    var hasTranscript = false
    var captionTrackLocked = false
    var presets: [CaptionPresetInfo] = []
    var positions: [(id: String, label: String)] = []
    var languages: [String] = []
    var limits = MacLimits()
    var cleanupPresets: [CleanupPresetInfo] = CleanupPresetInfo.fallback
    var defaultPreset = ""
    var defaultWordsPerLine = 6
    var maxWordsPerLine = 20
    var defaultFillers: [String] = []
    var missingMedia: [(id: String, name: String)] = []

    var captions: [CaptionRow] = []
    var fps: Int64 = 30
    var loaded = false
    var loading = false
    var problem: String?
    var search = ""
    var applyToAll = true
    private(set) var receipt: PresetReceipt?
    var presetImages: [String: UIImage] = [:]

    var findText = ""
    var replaceText = ""
    var caseSensitive = false
    var wholeWord = false
    var findPreviewCount: Int?
    var findPreviewCaptions: Int?

    var cleanup: JSON?
    var activeJobID: String?
    var failure: Failure?
    var showErrorDetails = false
    private(set) var textDraft: TextDraft?

    /// Why transcribing failed. `kind` is the Mac's word for what helps.
    struct Failure: Equatable {
        let detail: String
        let kind: String
    }

    /// Caption text that is not saved yet. `old` is the text it replaces.
    struct TextDraft: Equatable {
        let id: String
        let old: String
        var text: String
        /// The Mac refused it, so only the Save button may send it again.
        var refused = false
    }

    @ObservationIgnored private var loadingTask: Task<Void, Never>?
    @ObservationIgnored private var presetTasks: [String: Task<Void, Never>] = [:]
    @ObservationIgnored private var draftTask: Task<Void, Never>?
    @ObservationIgnored private var handledJobID: String?

    /// The screen asks at every frame while the video plays, and a long transcript has thousands of words.
    @ObservationIgnored private var streams: (rows: [CaptionRow], tracks: [SearchTrack])?
    @ObservationIgnored private var found: (query: String, rows: [CaptionRow], matches: [CaptionSearchMatch])?

    var searchMatches: [CaptionSearchMatch] {
        let (query, rows) = (search, captions)
        // Two copies of one array compare at once.
        if let found, found.query == query, found.rows == rows { return found.matches }
        let tracks = if let streams, streams.rows == rows { streams.tracks } else { Self.searchTracks(rows) }
        streams = (rows, tracks)
        let matches = Self.findMatches(query, in: tracks)
        found = (query, rows, matches)
        return matches
    }

    var filteredCaptions: [CaptionRow] {
        let q = search.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { return captions }
        let matched = Set(searchMatches.flatMap(\.captionIDs))
        return captions.filter { matched.contains($0.id) }
    }

    /// Scripts that put no space between words, so every sign counts as one.
    private nonisolated static func isUnspaced(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.value {
        case 0x0E00...0x0EFF, 0x1000...0x109F, 0x1780...0x17FF, 0x3040...0x30FF, 0x31F0...0x31FF,
             0x3400...0x9FFF, 0xF900...0xFAFF, 0x20000...0x3FFFF: true
        default: false
        }
    }

    /// Lowercased alphanumeric tokens, stripping apostrophes inside words and treating other punctuation as breaks.
    nonisolated static func searchTokens(_ text: String) -> [String] {
        var out: [String] = []
        var current = ""
        for scalar in text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current).unicodeScalars {
            // Folding leaves the vowel signs of Arabic and Hebrew, and nobody types those in a search.
            if scalar == "'" || scalar == "\u{2019}" || "\u{064B}"..."\u{065F}" ~= scalar || scalar == "\u{0670}"
                || ("\u{0591}"..."\u{05C7}" ~= scalar && scalar.properties.generalCategory == .nonspacingMark) {
                continue
            } else if isUnspaced(scalar) {
                if !current.isEmpty { out.append(current) }
                current.removeAll(keepingCapacity: true)
                if CharacterSet.alphanumerics.contains(scalar) { out.append(String(scalar)) }
            } else if CharacterSet.alphanumerics.contains(scalar) {
                current.unicodeScalars.append(scalar)
            } else if !current.isEmpty {
                out.append(current)
                current.removeAll(keepingCapacity: true)
            }
        }
        if !current.isEmpty { out.append(current) }
        return out
    }

    nonisolated struct SearchToken: Sendable {
        let text: String
        let captionID: String
        let captionIndex: Int
        let start: Int64
    }
    /// The captions of one track in order, and every word in them.
    nonisolated struct SearchTrack: Sendable {
        var rows: [CaptionRow]
        var stream: [SearchToken] = []
    }

    nonisolated static func searchTracks(_ captions: [CaptionRow]) -> [SearchTrack] {
        // Group per track in timeline order so overlapping tracks never concatenate.
        var byTrack: [String: [CaptionRow]] = [:]
        var trackOrder: [String] = []
        for row in captions {
            if byTrack[row.track] == nil { trackOrder.append(row.track) }
            byTrack[row.track, default: []].append(row)
        }
        return trackOrder.map { track in
            let rows = (byTrack[track] ?? []).sorted { ($0.start, $0.id) < ($1.start, $1.id) }
            var stream: [SearchToken] = []
            for (ci, row) in rows.enumerated() {
                if row.words.isEmpty {
                    for word in searchTokens(row.text) {
                        stream.append(SearchToken(text: word, captionID: row.id, captionIndex: ci, start: row.start))
                    }
                } else {
                    for w in row.words {
                        let start = row.start + w.start
                        for word in searchTokens(w.text) {
                            stream.append(SearchToken(text: word, captionID: row.id, captionIndex: ci, start: start))
                        }
                    }
                }
            }
            return SearchTrack(rows: rows, stream: stream)
        }
    }

    nonisolated static func findMatches(_ query: String, in captions: [CaptionRow]) -> [CaptionSearchMatch] {
        findMatches(query, in: searchTracks(captions))
    }

    /// Finds `query` across borders of adjacent captions on the same track, ignoring case and punctuation.
    nonisolated static func findMatches(_ query: String, in tracks: [SearchTrack]) -> [CaptionSearchMatch] {
        let needle = searchTokens(query)
        var results: [CaptionSearchMatch] = []
        for track in tracks {
            let (rows, stream) = (track.rows, track.stream)
            // Only signs, such as "?" or an emoji. Words ignore those, so look at the text itself.
            guard !needle.isEmpty else {
                let sign = query.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !sign.isEmpty else { return [] }
                results += rows.filter { $0.text.contains(sign) }.map {
                    CaptionSearchMatch(id: $0.id, firstCaptionID: $0.id, captionIDs: [$0.id], seekTime: $0.start, snippet: $0.text)
                }
                continue
            }
            guard stream.count >= needle.count else { continue }
            var i = 0
            while i <= stream.count - needle.count {
                let matched: Bool
                if needle.count == 1 {
                    matched = stream[i].text.contains(needle[0])
                } else {
                    matched = (0..<needle.count).allSatisfy { offset in
                        let token = stream[i + offset].text
                        let want = needle[offset]
                        return offset == needle.count - 1 ? token.hasPrefix(want) : token == want
                    }
                }
                if matched {
                    let span = stream[i..<(i + needle.count)]
                    var ids: [String] = []
                    var indices: [Int] = []
                    for tok in span where ids.last != tok.captionID {
                        ids.append(tok.captionID)
                        indices.append(tok.captionIndex)
                    }
                    let first = span.first!
                    let snippet = indices.map { rows[$0].text }.joined(separator: " ")
                    results.append(CaptionSearchMatch(
                        id: "\(first.captionID)-\(first.start)-\(i)",
                        firstCaptionID: first.captionID,
                        captionIDs: ids,
                        seekTime: first.start,
                        snippet: snippet
                    ))
                    i += needle.count
                } else {
                    i += 1
                }
            }
        }
        return results.sorted { ($0.seekTime, $0.id) < ($1.seekTime, $1.id) }
    }

    func activeJob(_ editor: Editor) -> Job? {
        activeJobID.flatMap(editor.jobs.job)
    }

    func selectedCaption(_ editor: Editor) -> CaptionRow? {
        if let lead = editor.lead, let match = captions.first(where: { $0.id == lead }) {
            return match
        }
        let now = editor.playhead
        return captions.first(where: { $0.start <= now && now < $0.end }) ?? captions.first
    }

    func reload(_ editor: Editor) {
        // A job goes on when its panel closes, so an opened panel picks up the one that runs, or says how the last one failed.
        let last = editor.jobs.jobs.last { $0.kind == "captions" && $0.project == editor.id }
        activeJobID = activeJobID ?? last.flatMap { $0.isRunning || Self.failedSpeech($0) ? $0.id : nil }
        loadingTask?.cancel()
        loading = true
        loadingTask = Task {
            do {
                async let statusCall = editor.ask("captions.status")
                async let listCall = editor.ask("captions.list")
                let (status, list) = try await (statusCall, listCall)
                try Task.checkCancellation()
                read(status: status)
                captions = (list["captions"].array ?? []).compactMap(CaptionRow.init)
                picks = Self.validPicks(picks, in: captions)
                fps = list["fps"].int ?? editor.doc.canvas.fps
                problem = nil
                loaded = true
                loading = false
            } catch is CancellationError {
                // The load that replaced this one says when it is done.
            } catch {
                problem = error.localizedDescription
                loading = false
            }
        }
    }

    private func read(status: JSON) {
        whisperReady = status["whisper_ready"].bool ?? false
        whisperModelSize = status["whisper_model_size"].int ?? 0
        hasMedia = status["has_media"].bool ?? false
        hasAudioMedia = status["has_audio_media"].bool ?? false
        hasTranscript = status["has_transcript"].bool ?? false
        captionTrackLocked = status["caption_track_locked"].bool ?? false
        defaultPreset = status["default_preset"].string ?? defaultPreset
        defaultWordsPerLine = Int(status["default_words_per_line"].int ?? 6)
        maxWordsPerLine = max(1, Int(status["max_words_per_line"].int ?? 20))
        defaultFillers = (status["default_fillers"].array ?? []).compactMap(\.string)
        languages = (status["languages"].array ?? []).compactMap(\.string)
        limits.read(status["limits"])
        let parsedPresets = (status["cleanup_presets"].array ?? []).compactMap(CleanupPresetInfo.init)
        cleanupPresets = parsedPresets.isEmpty ? CleanupPresetInfo.fallback : parsedPresets
        presets = (status["presets"].array ?? []).compactMap { entry in
            guard let id = entry["id"].string else { return nil }
            return CaptionPresetInfo(
                id: id,
                label: entry["label"].string ?? id,
                isSubject: entry["is_subject"].bool ?? false,
                previewPath: entry["preview_url"].string ?? "/v1/captions/presets/\(id)"
            )
        }
        positions = (status["positions"].array ?? []).compactMap { entry in
            guard let id = entry["id"].string else { return nil }
            return (id: id, label: entry["label"].string ?? id)
        }
        missingMedia = (status["missing_media"].array ?? []).compactMap { entry in
            guard let id = entry["id"].string else { return nil }
            return (id: id, name: entry["name"].string ?? id)
        }
        if failure?.kind == "media", missingMedia.isEmpty { failure = nil }
    }

    func loadPresetImage(_ preset: CaptionPresetInfo, link: MacLink) {
        guard presetImages[preset.id] == nil, presetTasks[preset.id] == nil, let web = link.web else { return }
        presetTasks[preset.id] = Task {
            defer { presetTasks[preset.id] = nil }
            guard let data = try? await web.data(preset.previewPath),
                  let image = await Self.decodeImage(data) else { return }
            presetImages[preset.id] = image
        }
    }

    @concurrent private nonisolated static func decodeImage(_ data: Data) async -> UIImage? {
        UIImage(data: data)?.preparingForDisplay()
    }

    func cancel() {
        loadingTask?.cancel()
        loading = false
        for task in presetTasks.values { task.cancel() }
        presetTasks.removeAll()
    }

    // MARK: Text of a caption

    /// Starts to edit a caption's text. Another caption's text is saved first.
    func editText(_ editor: Editor, _ caption: CaptionRow) {
        guard textDraft?.id != caption.id else { return }
        saveText(editor)
        guard !caption.locked else { return }
        editor.player.pause()
        textDraft = TextDraft(id: caption.id, old: caption.text, text: caption.text)
    }

    func text(of caption: CaptionRow) -> String {
        textDraft?.id == caption.id ? textDraft?.text ?? "" : caption.text
    }

    /// Takes what the user typed, and shows it on the picture as the Mac would draw it.
    func setText(_ editor: Editor, _ caption: CaptionRow, _ text: String) {
        guard text != self.text(of: caption) else { return }
        editText(editor, caption)
        guard textDraft?.id == caption.id else { return }
        textDraft?.text = text
        draftTask?.cancel()
        draftTask = Task {
            try? await Task.sleep(for: .milliseconds(120))
            let typed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !Task.isCancelled, !typed.isEmpty,
                  let answer = try? await editor.ask("captions.text_draft", ["item": .string(caption.id), "text": .string(typed)]),
                  !Task.isCancelled else { return }
            editor.player.draft(answer["ops"].array ?? [])
        }
    }

    /// Saves the text being edited. Leaving it does this too, as on the Mac.
    func saveText(_ editor: Editor, asked: Bool = false) {
        guard let draft = textDraft else { return }
        textDraft = nil
        draftTask?.cancel()
        let text = draft.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, text != draft.old, asked || !draft.refused else {
            editor.player.draft([])
            return
        }
        // Shows at once, not when the list comes back.
        if let row = captions.firstIndex(where: { $0.id == draft.id }) { captions[row].text = text }
        Task {
            do {
                try await editor.perform("edit.captions.text", ["item": .string(draft.id), "old": .string(draft.old), "text": .string(text)])
            } catch is MacLink.Offline {
                // It waits on disk until the Mac is back.
            } catch {
                // Typed text must survive a refusal. It opens again on top of what the caption says now.
                reload(editor)
                guard textDraft == nil, let now = editor.doc.item(draft.id)?.json["text"].string else { return }
                textDraft = TextDraft(id: draft.id, old: now, text: draft.text, refused: true)
            }
        }
    }

    func cancelText(_ editor: Editor) {
        textDraft = nil
        draftTask?.cancel()
        editor.player.draft([])
    }

    // MARK: Transcribing

    func startTranscribe(_ editor: Editor, words: Int, preset: String, language: String, captions: Bool = true,
                         newTrack: Bool = false, listenAgain: Bool = false) {
        let wish = Self.transcribing(words: words, preset: preset, language: language, captions: captions, newTrack: newTrack, listenAgain: listenAgain)
        // The first time the Mac has no speech model yet. It fetches one, then goes on with this.
        let onlyKnownWords = hasTranscript && !listenAgain && language == "auto"
        if whisperReady || onlyKnownWords { startSpeechJob(editor, "captions.transcribe", wish) }
        else { startSpeechJob(editor, "captions.download_model", ["then_transcribe": wish.merging(["project": .string(editor.id)])]) }
    }

    private static func transcribing(words: Int, preset: String, language: String = "auto", captions: Bool = true, newTrack: Bool,
                                     listenAgain: Bool = false) -> JSON {
        [
            "words": .int(Int64(words)),
            "preset": .string(preset),
            "language": .string(language),
            "captions": .bool(captions),
            "preserve_existing": .bool(newTrack),
            "force": .bool(listenAgain),
        ]
    }

    func transcribeRecording(_ editor: Editor, media: String, language: String, again: Bool) {
        startSpeechJob(editor, "captions.transcribe", ["media": .string(media), "language": .string(language), "force": .bool(again)])
    }

    func startModelDownload(_ editor: Editor) {
        // As on the Mac: its job goes on to transcribe, beside captions that are there already. So this panel, or the app, can close.
        let next = Self.transcribing(words: defaultWordsPerLine, preset: defaultPreset, newTrack: true)
        startSpeechJob(editor, "captions.download_model", ["then_transcribe": next.merging(["project": .string(editor.id)])])
    }

    private func startSpeechJob(_ editor: Editor, _ method: String, _ params: JSON = [:]) {
        failure = nil
        showErrorDetails = false
        Task {
            do {
                activeJobID = try await editor.jobs.start(method, params.merging(["project": .string(editor.id)])).id
            } catch { await fail(editor, error.localizedDescription) }
        }
    }

    private func fail(_ editor: Editor, _ detail: String) async {
        let kind = try? await editor.ask("captions.failure", ["detail": .string(detail)])["kind"].string
        failure = Failure(detail: detail, kind: kind ?? "other")
    }

    // MARK: Style

    func applyPreset(_ editor: Editor, preset: CaptionPresetInfo, itemID: String) {
        changePreset(editor, "edit.captions.preset", ["all": .bool(applyToAll), "preset": .string(preset.id)], itemID: itemID)
    }

    func stepPreset(_ editor: Editor, itemID: String, delta: Int) {
        changePreset(editor, "edit.captions.preset_step", ["all": .bool(applyToAll), "delta": .int(Int64(delta))], itemID: itemID)
    }

    /// Keeps the preset on this caption and gives the others their old one back.
    func keepPresetOnlyThis(_ editor: Editor, _ shown: PresetReceipt) {
        changePreset(editor, "edit.captions.preset_only", ["preset": .string(shown.preset), "revision": .string(shown.revision)], itemID: shown.itemID)
    }

    func undoPreset(_ editor: Editor, _ shown: PresetReceipt) {
        receipt = nil
        editor.run("edit.captions.preset_undo", ["revision": .string(shown.revision)])
    }

    private func changePreset(_ editor: Editor, _ method: String, _ params: JSON, itemID: String) {
        receipt = nil
        editor.run(method, params.merging(["item": .string(itemID)])) { [weak self] answer in
            // Without a change there is nothing to take back, and Undo would reach an older edit.
            guard answer["changed"].bool == true, let revision = answer["revision"].string,
                  let preset = answer["preset"].string ?? params["preset"].string else { return }
            self?.receipt = PresetReceipt(preset: preset, count: Int(answer["count"].int ?? 1), itemID: itemID, revision: revision)
        }
    }

    /// The notice about a preset, while it is still the newest edit and its caption is on show.
    func shownReceipt(_ editor: Editor, for caption: CaptionRow) -> PresetReceipt? {
        receipt.flatMap { $0.itemID == caption.id && $0.revision == editor.doc.revision && editor.waitingEdits == 0 ? $0 : nil }
    }

    func setPosition(_ editor: Editor, itemID: String, position: String) {
        let all = applyToAll
        change(editor, "edit.captions.position", itemID, ["position": .string(position), "all": .bool(all)], all: all) { $0.position = position }
    }

    /// Sends a step and not a number, so quick taps add up.
    func stepWordsPerLine(_ editor: Editor, itemID: String, by delta: Int64) {
        editor.run("edit.captions.words_per_line", ["item": .string(itemID), "delta": .int(delta), "all": .bool(applyToAll)])
    }

    func toggleBehindSubject(_ editor: Editor, itemID: String, behind: Bool) {
        let all = applyToAll
        change(editor, "edit.captions.layer", itemID, ["behind": .bool(behind), "all": .bool(all)], all: all) {
            if !behind || $0.hasVideoBelow { $0.behindSubject = behind }
        }
    }

    func setColor(_ editor: Editor, itemID: String, target: String, hex: String) {
        let all = applyToAll
        change(editor, "edit.captions.color", itemID, ["target": .string(target), "color": .string(hex), "all": .bool(all)], all: all) { row in
            switch target {
            case "text": row.textColor = hex.isEmpty ? nil : hex
            case "spoken": if !hex.isEmpty { row.highlight = hex }
            case "background": row.backgroundColor = hex.isEmpty ? nil : hex
            default: break
            }
        }
    }

    /// Shows a tap at once, not when the list comes back. After a refusal the list shows what the Mac has.
    private func change(_ editor: Editor, _ method: String, _ itemID: String, _ params: JSON, all: Bool = false, show: (inout CaptionRow) -> Void) {
        if all {
            for index in captions.indices where !captions[index].locked { show(&captions[index]) }
        } else if let row = captions.firstIndex(where: { $0.id == itemID }) {
            show(&captions[row])
        }
        Task {
            do { try await editor.perform(method, params.merging(["item": .string(itemID)])) }
            catch is MacLink.Offline {} // It waits on disk until the Mac is back.
            catch { reload(editor) }
        }
    }

    func copyStyleToAll(_ editor: Editor, itemID: String) {
        editor.run("edit.captions.style_all", ["item": .string(itemID)]) { answer in
            let count = Int(answer["count"].int ?? 0)
            editor.notice = Editor.Notice(
                text: count == 0 ? "All captions already match this style." : "Applied style to \(count) caption\(count == 1 ? "" : "s")."
            )
        }
    }

    func resetStyle(_ editor: Editor, itemID: String) {
        editor.run("edit.captions.reset", ["item": .string(itemID), "all": .bool(applyToAll)])
    }

    // MARK: Hex colour helpers

    nonisolated static func color(fromHex hex: String?) -> Color? {
        guard let raw = hex?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else { return nil }
        let cleaned = raw.hasPrefix("#") ? String(raw.dropFirst()) : raw
        guard cleaned.count == 6 || cleaned.count == 8, let value = UInt64(cleaned, radix: 16) else { return nil }
        if cleaned.count == 6 {
            let r = Double((value >> 16) & 0xFF) / 255
            let g = Double((value >> 8) & 0xFF) / 255
            let b = Double(value & 0xFF) / 255
            return Color(.sRGB, red: r, green: g, blue: b, opacity: 1)
        } else {
            let r = Double((value >> 24) & 0xFF) / 255
            let g = Double((value >> 16) & 0xFF) / 255
            let b = Double((value >> 8) & 0xFF) / 255
            let a = Double(value & 0xFF) / 255
            return Color(.sRGB, red: r, green: g, blue: b, opacity: a)
        }
    }

    static func hexString(from color: Color, includeAlpha: Bool) -> String {
        let ui = UIColor(color)
        var r: CGFloat = 1, g: CGFloat = 1, b: CGFloat = 1, a: CGFloat = 1
        ui.getRed(&r, green: &g, blue: &b, alpha: &a)
        let ri = Int((max(0, min(1, r)) * 255).rounded())
        let gi = Int((max(0, min(1, g)) * 255).rounded())
        let bi = Int((max(0, min(1, b)) * 255).rounded())
        let ai = Int((max(0, min(1, a)) * 255).rounded())
        if includeAlpha && ai < 255 {
            return String(format: "#%02X%02X%02X%02X", ri, gi, bi, ai)
        }
        return String(format: "#%02X%02X%02X", ri, gi, bi)
    }

    // MARK: Splitting, joining and removing

    func splitCaption(_ editor: Editor, itemID: String, at time: Int64) {
        saveText(editor)
        editor.run("edit.captions.split", ["item": .string(itemID), "at": .int(time)])
    }

    func mergeCaptions(_ editor: Editor, ids: [String]) {
        saveText(editor)
        editor.run("edit.captions.merge", ["items": .array(ids.map(JSON.string))])
    }

    func deleteCaption(_ editor: Editor, itemID: String) {
        if textDraft?.id == itemID { cancelText(editor) }
        editor.apply([["op": "delete", "item": .string(itemID)]], "Delete caption")
        editor.selection.remove(itemID)
    }

    /// Cuts from the first to the last caption. The Mac refuses when either has moved since it was shown.
    /// A word, or a whole line, that was tapped to mark one end of a cut.
    struct Pick: Equatable {
        let caption: String
        let start: Int64
        let end: Int64
    }
    /// Nil when nothing is being chosen, empty before the first tap.
    var picks: [Pick]?

    /// What will be cut: everything from the earlier pick to the end of the later one.
    static func span(of picks: [Pick]) -> (first: Pick, last: Pick)? {
        guard let first = picks.min(by: { $0.start < $1.start }), let last = picks.max(by: { $0.end < $1.end }) else { return nil }
        return (first, last)
    }

    /// The first tap marks one end, the second the other. A third starts again.
    static func adding(_ pick: Pick, to picks: [Pick]) -> [Pick] {
        picks.count == 1 && picks[0] != pick ? picks + [pick] : [pick]
    }

    /// Drops picks whose caption or word moved or disappeared, and leaves cut mode when no captions remain.
    static func validPicks(_ picks: [Pick]?, in captions: [CaptionRow]) -> [Pick]? {
        guard let picks else { return nil }
        guard !captions.isEmpty else { return nil }
        return picks.filter { pick in
            guard let row = captions.first(where: { $0.id == pick.caption }) else { return false }
            if row.start == pick.start && row.end == pick.end { return true }
            return row.words.contains { row.start + $0.start == pick.start && row.start + $0.end == pick.end }
        }
    }

    func pick(_ pick: Pick) { picks = Self.adding(pick, to: picks ?? []) }

    func cutPicks(_ editor: Editor) {
        guard let span = Self.span(of: picks ?? []), span.last.end > span.first.start else { return }
        saveText(editor)
        let seconds = Flicks.seconds(span.last.end - span.first.start)
        editor.run("edit.transcript.remove_range", [
            "first": .string(span.first.caption), "last": .string(span.last.caption), "start": .int(span.first.start), "end": .int(span.last.end),
        ], done: String(format: "Cut %.1f s. Undo brings it back.", seconds))
        editor.player.seek(editor.frame(at: span.first.start))
        picks = nil
    }

    // MARK: Find and replace

    func previewFindReplace(_ editor: Editor) {
        findPreviewCount = nil
        findPreviewCaptions = nil
        let asked = (findText, caseSensitive, wholeWord)
        guard !asked.0.isEmpty else { return }
        Task {
            guard let res = try? await editor.ask("captions.find_preview", [
                "find": .string(asked.0),
                "case_sensitive": .bool(asked.1),
                "whole_word": .bool(asked.2),
            ]), asked == (findText, caseSensitive, wholeWord) else { return }
            findPreviewCount = Int(res["matches"].int ?? 0)
            findPreviewCaptions = Int(res["captions"].int ?? 0)
        }
    }

    func runFindReplace(_ editor: Editor) {
        guard !findText.isEmpty else { return }
        saveText(editor)
        editor.run("edit.captions.find_replace", [
            "find": .string(findText),
            "replace": .string(replaceText),
            "case_sensitive": .bool(caseSensitive),
            "whole_word": .bool(wholeWord),
        ]) { [weak self] res in
            let count = Int(res["replacements"].int ?? 0)
            let caps = Int(res["captions"].int ?? 0)
            editor.notice = Editor.Notice(
                text: count == 0 ? "No matches found." : "Replaced \(count) occurrence\(count == 1 ? "" : "s") across \(caps) caption\(caps == 1 ? "" : "s")."
            )
            self?.findPreviewCount = nil
            self?.findPreviewCaptions = nil
        }
    }

    // MARK: Subtitles as a file

    func makeSubtitles(_ editor: Editor, _ request: SubtitleRequest, words: Int) async throws -> SubtitleFile {
        var params: JSON = ["format": .string(request.format), "source": .string(request.source), "words": .int(Int64(words))]
        if let media = request.media { params["media"] = .string(media) }
        let answer = try await editor.ask("transcript.export", params)
        let name = answer["filename"].string ?? "Subtitles.\(request.format)", text = answer["text"].string ?? ""
        let folder = FileManager.default.temporaryDirectory.appending(path: "subtitles", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appending(path: name.replacingOccurrences(of: "/", with: "-"))
        try Data(text.utf8).write(to: url, options: .atomic)
        return SubtitleFile(name: name, text: text, url: url)
    }

    // MARK: Clean-up

    var activeCleanupPreset: String? {
        let db = limits.value("silence_db")
        let minS = limits.value("min_silence")
        let pad = limits.value("pad")
        return cleanupPresets.first {
            abs($0.silenceDB - db) < 0.01 && abs($0.minSilence - minS) < 0.005 && abs($0.pad - pad) < 0.005
        }?.id
    }

    func applyCleanupPreset(_ preset: CleanupPresetInfo) {
        limits.chosen["silence_db"] = preset.silenceDB
        limits.chosen["min_silence"] = preset.minSilence
        limits.chosen["pad"] = preset.pad
    }

    func runCleanup(_ editor: Editor, mode: String, preview: Bool, words: String) {
        cleanup = nil
        startJob(editor, preview ? "transcript.cleanup_preview" : "transcript.cleanup_apply", [
            "mode": .string(mode),
            "silence_db": limits.json("silence_db"),
            "min_silence": limits.json("min_silence"),
            "pad": limits.json("pad"),
            "words": .string(words),
        ])
    }

    func cutSelectedPauses(_ editor: Editor, revision: String, cuts: [JSON], excluded: Set<Int>) {
        let ranges: [JSON] = cuts.enumerated().compactMap { index, cut in
            guard !excluded.contains(index), let from = cut["from"].double, let to = cut["to"].double, to > from else { return nil }
            return ["from": .number(from), "to": .number(to)]
        }
        guard !ranges.isEmpty else { return }
        let removed = cuts.enumerated().reduce(0.0) { total, pair in
            guard !excluded.contains(pair.offset), let from = pair.element["from"].double, let to = pair.element["to"].double, to > from else { return total }
            return total + (to - from)
        }
        editor.run("edit.transcript.cut_pauses", [
            "revision": .string(revision),
            "ranges": .array(ranges),
        ], done: String(format: "Removed %.1f s of pauses. Undo brings them back.", removed)) { [weak self] _ in
            self?.cleanup = nil
        }
    }

    func runSnapJoins(_ editor: Editor, allowHeal: Bool) {
        startJob(editor, "transcript.snap_joins", ["allow_heal": .bool(allowHeal)])
    }

    private func startJob(_ editor: Editor, _ method: String, _ params: JSON) {
        Task {
            do {
                activeJobID = try await editor.jobs.start(method, params.merging(["project": .string(editor.id)])).id
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    /// The panel and a page on top of it both report. Each job counts once.
    func handleJobUpdate(_ editor: Editor, job: Job) {
        guard job.id == activeJobID, job.id != handledJobID, !job.isRunning else { return }
        handledJobID = job.id
        if Self.failedSpeech(job) {
            // The model may be there now, although the transcription after it failed.
            Task { await fail(editor, job.detail) }
            reload(editor)
        }
        guard job.isDone else { return }
        let result = job.result
        if !result["cuts"].isNull { cleanup = result }
        if let text = Self.summary(result) { editor.notice = Editor.Notice(text: text) }
        reload(editor)
    }

    /// Whether the card with the way out is for this job. Other work in this panel shows its reason in its own row.
    nonisolated static func failedSpeech(_ job: Job) -> Bool {
        job.isFailed && (job.title.hasPrefix("Transcribing") || job.title.hasPrefix("Downloading"))
    }

    /// What a finished job did, for jobs that show nothing else.
    nonisolated static func summary(_ result: JSON) -> String? {
        if let lines = result["caption_lines"].int {
            return lines == 0 ? "Transcript saved." : "Captions created: \(lines) line\(lines == 1 ? "" : "s")."
        }
        if !result["media"].isNull, let words = result["words"].int { return "Recording transcribed: \(words) words." }
        let joins = result["joins"]
        guard !joins.isNull else { return nil }
        let repaired = ["fixed", "healed", "faded"].compactMap { joins[$0].int }.reduce(0, +)
        let skipped = joins["skipped"].int ?? 0
        let left = skipped > 0 ? " \(skipped) could not be repaired." : ""
        return (repaired == 0 ? "No joins repaired." : "Repaired \(repaired) join\(repaired == 1 ? "" : "s").") + left
    }
}
