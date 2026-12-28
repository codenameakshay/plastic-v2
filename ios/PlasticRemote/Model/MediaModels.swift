import Foundation

/// A single media asset inside a project's library.
nonisolated struct MediaEntry: Identifiable, Hashable, Sendable {
    let json: JSON
    var id: String { json["id"].string ?? "" }
    var name: String { json["name"].string ?? id }
    var kind: String { json["kind"].string ?? "other" }
    var width: Int64? { json["width"].int }
    var height: Int64? { json["height"].int }
    var duration: Int64? { json["duration"].int }
    var hasAudio: Bool { json["has_audio"].bool ?? false }
    var exists: Bool { json["exists"].bool ?? true }
    var missing: Bool { json["missing"].bool ?? false }
    var blocksExport: Bool { json["blocks_export"].bool ?? false }
    var usedCount: Int64 { json["used_count"].int ?? 0 }
    var usedAsMatte: Int64 { json["used_as_matte"].int ?? 0 }
    var hasVisualInsights: Bool { json["has_visual_insights"].bool ?? false }
    var hasTranscript: Bool { json["has_transcript"].bool ?? false }
    var posterKey: String { json["poster_key"].string ?? "" }
    var filename: String { json["filename"].string ?? name }

    var isVideo: Bool { kind == "video" }
    var isAudio: Bool { kind == "audio" }
    var isImage: Bool { kind == "image" }
    var isCode: Bool { kind == "code" }
    var supportsInsights: Bool { (isVideo || isAudio) && exists }

    var itemKind: Item.Kind {
        switch kind {
        case "video": .video
        case "audio": .audio
        case "image": .image
        case "code": .code
        default: .other
        }
    }

    var durationLabel: String? {
        guard let duration else { return nil }
        let secs = max(0, Flicks.seconds(duration))
        let total = Int(secs.rounded())
        return String(format: "%d:%02d", total / 60, total % 60)
    }
}

/// Capabilities reported by the Mac (booleans and presets only, never keys).
nonisolated struct MediaCapabilities: Equatable, Sendable {
    var stockPhoto = true
    var stockVideo = false
    var stockAudio = true
    var generateImage = false
    var generateVoiceSay = true
    var generateVoiceElevenlabs = false
    var generateSfx = true
    var generateMusic = true
    var referenceLink = false
    var whisper = false
    var sfxKinds: [String] = []
    var musicMoods: [String] = []
    var imageAspects: [String] = []
    var imageDurations: [Int64] = []
    var downloadHeights: [Int64] = []

    init() {}

    init(_ json: JSON) {
        stockPhoto = json["stock_photo"].bool ?? true
        stockVideo = json["stock_video"].bool ?? false
        stockAudio = json["stock_audio"].bool ?? true
        generateImage = json["generate_image"].bool ?? false
        generateVoiceSay = json["generate_voice_say"].bool ?? true
        generateVoiceElevenlabs = json["generate_voice_elevenlabs"].bool ?? false
        generateSfx = json["generate_sfx"].bool ?? true
        generateMusic = json["generate_music"].bool ?? true
        referenceLink = json["reference_link"].bool ?? false
        whisper = json["whisper"].bool ?? false
        sfxKinds = (json["sfx_kinds"].array ?? []).compactMap(\.string)
        musicMoods = (json["music_moods"].array ?? []).compactMap(\.string)
        imageAspects = (json["image_aspects"].array ?? []).compactMap(\.string)
        imageDurations = (json["image_durations"].array ?? []).compactMap(\.int)
        downloadHeights = (json["download_heights"].array ?? []).compactMap(\.int)
    }
}

nonisolated struct ProjectShapePreset: Identifiable, Hashable, Sendable {
    var id: String
    var label: String
    var width: Int64
    var height: Int64

    init?(_ json: JSON) {
        guard let id = json["id"].string, let label = json["label"].string,
              let width = json["width"].int, let height = json["height"].int else { return nil }
        self.id = id
        self.label = label
        self.width = width
        self.height = height
    }
}

nonisolated struct TrashedProject: Identifiable, Hashable, Sendable {
    let json: JSON
    var id: String { json["trash_id"].string ?? "" }
    var name: String { json["name"].string ?? "Untitled" }
    var deletedAt: Date? { json["deleted_at"].double.map(Date.init(timeIntervalSince1970:)) }
    var duration: Double? { json["duration"].int.map(Flicks.seconds) }
    var sizeText: String? {
        guard let w = json["width"].int, let h = json["height"].int else { return nil }
        return "\(w)×\(h)"
    }
}

nonisolated struct StorageReport: Equatable, Sendable {
    var location = ""
    var overridden = false
    var projectBytes: Int64 = 0
    var temporaryBytes: Int64 = 0
    var deletedBytes: Int64 = 0
    var freeBytes: Int64 = 0
    var projects: [(name: String, bytes: Int64)] = []

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.location == rhs.location && lhs.projectBytes == rhs.projectBytes
            && lhs.temporaryBytes == rhs.temporaryBytes && lhs.deletedBytes == rhs.deletedBytes
            && lhs.freeBytes == rhs.freeBytes && lhs.projects.count == rhs.projects.count
    }

    init(_ json: JSON) {
        location = json["location"].string ?? ""
        overridden = json["overridden"].bool ?? false
        projectBytes = json["project_bytes"].int ?? 0
        temporaryBytes = json["temporary_bytes"].int ?? 0
        deletedBytes = json["deleted_bytes"].int ?? 0
        freeBytes = json["free_bytes"].int ?? 0
        projects = (json["projects"].array ?? []).map { ($0["name"].string ?? "", $0["bytes"].int ?? 0) }
    }
}

/// A missing file with the files on the Mac that could be it.
nonisolated struct MissingMatch: Identifiable, Hashable, Sendable {
    let id: String
    let name: String
    let filename: String
    let files: [MacFile]

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? id
        filename = json["filename"].string ?? ""
        files = (json["matches"].array ?? []).map(MacFile.init)
    }

    /// The file to take without asking: the first one that is the same as the lost one.
    var best: String? { files.first { $0.difference == nil }?.id }
}

/// A file or folder on the Mac, as the Mac listed it. The ID means nothing anywhere else.
nonisolated struct MacFile: Identifiable, Hashable, Sendable {
    let id: String
    let name: String
    let folder: String
    let kind: String
    let bytes: Int64?
    let modified: Date?
    let difference: String?

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? ""
        folder = json["folder"].string ?? ""
        kind = json["kind"].string ?? ""
        bytes = json["bytes"].int
        modified = json["modified"].double.map(Date.init(timeIntervalSince1970:))
        difference = json["difference"].string
    }

    var symbol: String {
        switch kind {
        case "video": "film"
        case "audio": "waveform"
        case "image": "photo"
        default: "folder"
        }
    }

    var facts: String {
        [folder, bytes.map(formatBytes), modified?.formatted(date: .abbreviated, time: .omitted)].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

nonisolated struct InsightSegment: Identifiable, Hashable, Sendable {
    let kind: String
    let from: Double
    let to: Double
    let text: String
    var mediaID: String?
    var mediaName: String?

    var id: String { "\(mediaID ?? "")-\(kind)-\(from)-\(to)-\(text.prefix(16))" }

    init(_ json: JSON) {
        kind = json["kind"].string ?? "visual"
        from = json["from"].double ?? 0
        to = json["to"].double ?? from
        // The labels of a picture come joined. Without any, the row still has to say something.
        let found = json["text"].string ?? ""
        text = found.isEmpty ? "No confident labels" : kind == "visual" ? found.replacingOccurrences(of: " · ", with: ", ") : found
        mediaID = json["media"].string
        mediaName = json["media_name"].string
    }

    var rangeLabel: String {
        "\(Self.clock(from)) – \(Self.clock(to))"
    }

    private static func clock(_ seconds: Double) -> String {
        guard seconds.isFinite else { return "0:00" }
        let total = max(0, Int(min(max(0, seconds).rounded(.down), Double(Int.max / 2))))
        return String(format: "%d:%02d", total / 60, total % 60)
    }
}

nonisolated struct StockResult: Identifiable, Hashable, Sendable {
    let json: JSON
    var id: String { url }
    var url: String { json["url"].string ?? "" }
    var title: String {
        let t = json["title"].string ?? ""
        return t.isEmpty ? (json["credit"].string ?? "Stock item") : t
    }
    var credit: String { json["credit"].string ?? "" }
    /// Creative Commons media has to name its author, so the name in the library does.
    var libraryName: String { source == "pexels" || credit.isEmpty ? title : credit }
    var license: String { json["license"].string ?? "" }
    var source: String { json["source"].string ?? "" }
    var thumbnail: String? { json["thumbnail"].string }
    var seconds: Double? { json["seconds"].double }
    var dimensions: String? {
        guard let w = json["width"].int, let h = json["height"].int, w > 0, h > 0 else { return nil }
        return "\(w)×\(h)"
    }
}

nonisolated func formatBytes(_ bytes: Int64) -> String {
    ByteCountFormatter.string(fromByteCount: max(0, bytes), countStyle: .binary)
}
