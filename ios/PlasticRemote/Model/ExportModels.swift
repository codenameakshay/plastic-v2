import Foundation

nonisolated struct ExportPresetOption: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let container: String
    let shortSide: Int64?
    let aspectWidth: Int64?
    let aspectHeight: Int64?
    let fps: Int64?
    let bitrateMbps: Int64?
    let alpha: Bool
    let inWindowRow: Bool
    let formatIndex: Int?
    let codecIndex: Int?
    let sizeIndex: Int?
    let aspectIndex: Int?
    let fpsIndex: Int?
    let qualityIndex: Int?

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        label = json["label"].string ?? id
        container = json["container"].string ?? "mp4"
        shortSide = json["short_side"].int
        aspectWidth = json["aspect"]["width"].int
        aspectHeight = json["aspect"]["height"].int
        fps = json["fps"].int
        bitrateMbps = json["bitrate_mbps"].int
        alpha = json["alpha"].bool ?? false
        inWindowRow = json["in_window_row"].bool ?? false
        formatIndex = json["format_index"].int.map(Int.init)
        codecIndex = json["codec_index"].int.map(Int.init)
        sizeIndex = json["size_index"].int.map(Int.init)
        aspectIndex = json["aspect_index"].int.map(Int.init)
        fpsIndex = json["fps_index"].int.map(Int.init)
        qualityIndex = json["quality_index"].int.map(Int.init)
    }
}

nonisolated struct DeliveryPresetOption: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let sizeIndex: Int
    let aspectIndex: Int
    let fpsIndex: Int

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        label = json["label"].string ?? id
        sizeIndex = Int(json["size_index"].int ?? 0)
        aspectIndex = Int(json["aspect_index"].int ?? 0)
        fpsIndex = Int(json["fps_index"].int ?? 0)
    }
}

nonisolated struct ExportImportStep: Identifiable, Equatable, Sendable {
    var id: String { title }
    let title: String
    let detail: String
}

nonisolated struct ExportDestinationOption: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let shortLabel: String
    /// Quick verify can judge this kind, and missing media stops it.
    let checks: Bool
    let takesRange: Bool
    let copiesMedia: Bool
    let importSteps: [ExportImportStep]

    init(_ json: JSON) {
        id = json["id"].string ?? "video"
        label = json["label"].string ?? id
        shortLabel = json["short_label"].string ?? label
        checks = json["checks"].bool ?? true
        takesRange = json["takes_range"].bool ?? false
        copiesMedia = json["copies_media"].bool ?? false
        importSteps = (json["import_steps"].array ?? []).map {
            ExportImportStep(title: $0["title"].string ?? "", detail: $0["detail"].string ?? "")
        }
    }
}

nonisolated struct ExportCodecOption: Identifiable, Equatable, Sendable {
    var id: Int { index }
    let index: Int
    let label: String
    let fileExtension: String
    let hasBitrate: Bool
    let isProRes: Bool

    init(_ json: JSON) {
        index = Int(json["index"].int ?? 0)
        label = json["label"].string ?? ""
        fileExtension = json["extension"].string ?? "mp4"
        hasBitrate = json["has_bitrate"].bool ?? true
        isProRes = json["is_prores"].bool ?? false
    }
}

nonisolated struct ExportFormatOption: Identifiable, Equatable, Sendable {
    var id: Int { index }
    let index: Int
    let label: String
    let fileExtension: String
    let codecs: [ExportCodecOption]

    init(_ json: JSON) {
        index = Int(json["index"].int ?? 0)
        label = json["label"].string ?? ""
        fileExtension = json["extension"].string ?? "mp4"
        codecs = (json["codecs"].array ?? []).map(ExportCodecOption.init)
    }
}

nonisolated struct ExportChoice: Identifiable, Equatable, Sendable {
    var id: Int { index }
    let index: Int
    let label: String
    let shortLabel: String
    let value: Int64?
    let kind: String?

    init(_ json: JSON) {
        index = Int(json["index"].int ?? 0)
        label = json["label"].string ?? ""
        shortLabel = json["short_label"].string ?? label
        value = json["short_side"].int ?? json["fps"].int ?? json["bitrate_mbps"].int
        kind = json["kind"].string
    }
}

nonisolated struct ExportStringChoice: Identifiable, Equatable, Sendable {
    let id: String
    let label: String

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        label = json["label"].string ?? id
    }
}

nonisolated struct ExportGifCatalogue: Equatable, Sendable {
    let sizes: [Int]
    let rates: [Int]
    let palettes: [Int]
    let dithers: [ExportChoice]
    let maxSeconds: Double
    let defaultSizeIndex: Int
    let defaultRateIndex: Int
    let defaultPaletteIndex: Int
    let defaultDitherIndex: Int

    init(_ json: JSON) {
        sizes = (json["sizes"].array ?? []).compactMap { $0.int.map(Int.init) }
        rates = (json["rates"].array ?? []).compactMap { $0.int.map(Int.init) }
        palettes = (json["palettes"].array ?? []).compactMap { $0.int.map(Int.init) }
        dithers = (json["dithers"].array ?? []).map(ExportChoice.init)
        maxSeconds = json["max_seconds"].double ?? 30
        defaultSizeIndex = Int(json["defaults"]["size_index"].int ?? 0)
        defaultRateIndex = Int(json["defaults"]["rate_index"].int ?? 1)
        defaultPaletteIndex = Int(json["defaults"]["palette_index"].int ?? 2)
        defaultDitherIndex = Int(json["defaults"]["dither_index"].int ?? 1)
    }
}

nonisolated struct ExportMissingMedia: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let kind: String

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? id
        kind = json["kind"].string ?? "other"
    }
}

/// One line of the Mac's output summary, such as "Frame size: 1920 × 1080".
nonisolated struct ExportFact: Identifiable, Equatable, Sendable {
    var id: String { label }
    let label: String
    let value: String

    static func list(_ json: JSON) -> [ExportFact] {
        (json.array ?? []).compactMap { row in
            guard let label = row[0].string, let value = row[1].string else { return nil }
            return ExportFact(label: label, value: value)
        }
    }
}

nonisolated struct ExportOptionsCatalogue: Equatable, Sendable {
    let presets: [ExportPresetOption]
    let deliveryPresets: [DeliveryPresetOption]
    let destinations: [ExportDestinationOption]
    let formats: [ExportFormatOption]
    let sizes: [ExportChoice]
    let aspects: [ExportChoice]
    let rates: [ExportChoice]
    let quality: [ExportChoice]
    let gif: ExportGifCatalogue
    let audioFormats: [ExportStringChoice]
    let defaultTargetLUFS: Double
    let lufsMin: Double
    let lufsMax: Double
    let peakCeilings: [Double]
    let peakMin: Double
    let peakMax: Double
    let bitrateMin: Int
    let bitrateMax: Int
    let folders: [ExportStringChoice]
    let subtitleFormats: [ExportStringChoice]
    let rangeModes: [ExportStringChoice]
    let canvasFPSRates: [Int]
    let durationFlicks: Int64
    let canvasWidth: Int
    let canvasHeight: Int
    let canvasFPS: Int
    let defaultName: String

    init(_ json: JSON) {
        presets = (json["presets"].array ?? []).map(ExportPresetOption.init)
        deliveryPresets = (json["delivery_presets"].array ?? []).map(DeliveryPresetOption.init)
        destinations = (json["destinations"].array ?? []).map(ExportDestinationOption.init)
        formats = (json["formats"].array ?? []).map(ExportFormatOption.init)
        sizes = (json["sizes"].array ?? []).map(ExportChoice.init)
        aspects = (json["aspects"].array ?? []).map(ExportChoice.init)
        rates = (json["rates"].array ?? []).map(ExportChoice.init)
        quality = (json["quality"].array ?? []).map(ExportChoice.init)
        gif = ExportGifCatalogue(json["gif"])
        audioFormats = (json["audio"]["formats"].array ?? []).map(ExportStringChoice.init)
        defaultTargetLUFS = json["audio"]["default_target_lufs"].double ?? -14.0
        lufsMin = json["audio"]["lufs_min"].double ?? -36.0
        lufsMax = json["audio"]["lufs_max"].double ?? 0.0
        peakCeilings = (json["audio"]["peak_ceilings"].array ?? []).compactMap(\.double)
        peakMin = json["audio"]["peak_min"].double ?? -20
        peakMax = json["audio"]["peak_max"].double ?? 0
        bitrateMin = Int(json["bitrate_mbps"]["min"].int ?? 1)
        bitrateMax = Int(json["bitrate_mbps"]["max"].int ?? 1000)
        folders = (json["folders"].array ?? []).map(ExportStringChoice.init)
        subtitleFormats = (json["subtitles"]["formats"].array ?? []).map(ExportStringChoice.init)
        rangeModes = (json["range_modes"].array ?? []).map(ExportStringChoice.init)
        canvasFPSRates = (json["canvas_fps_rates"].array ?? []).compactMap { $0.int.map(Int.init) }
        durationFlicks = json["duration_flicks"].int ?? 0
        canvasWidth = Int(json["canvas"]["width"].int ?? 1920)
        canvasHeight = Int(json["canvas"]["height"].int ?? 1080)
        canvasFPS = Int(json["canvas"]["fps"].int ?? 30)
        defaultName = json["default_name"].string ?? "export"
    }
}

nonisolated struct ExportDraft: Equatable, Sendable {
    var destination = "video"
    var presetID: String?
    var formatIndex = 0
    var codecIndex = 0
    var sizeIndex = 1
    var aspectIndex = 0
    var fpsIndex = 4
    var qualityIndex = 0
    /// Typed values. They win over the lists.
    var customWidth: Int?
    var customHeight: Int?
    var bitrate: Int?
    var normalizeLoudness = false
    var targetLUFS = -14.0
    var peakDBTP = -1.5
    var burnCaptions = true
    var srtSidecar = false
    var vttSidecar = false
    var subtitleTrack = false
    var watermark = false
    var includeMedia = false
    var audioFormat = "m4a"
    var subtitleFormat = "srt"
    var rangeMode = "entire"
    var customStartFlicks: Int64?
    var customEndFlicks: Int64?
    var gifSizeIndex = 0
    var gifRateIndex = 1
    var gifPaletteIndex = 2
    var gifDitherIndex = 1
    var gifStartFlicks: Int64?
    var gifEndFlicks: Int64?
    var name = ""
    /// Where a person at the Mac looks first, and where the Mac's own export starts.
    var folder = "beside"
    /// The name of a folder that was picked on the Mac. The others are in the Mac's list.
    var pickedFolder: String?
    var frameNumber: Int64?

    mutating func loadSaved(from json: JSON, catalogue: ExportOptionsCatalogue) {
        let saved = json["saved"]
        formatIndex = Int(saved["format_index"].int ?? 0)
        codecIndex = Int(saved["codec_index"].int ?? 0)
        sizeIndex = Int(saved["size_index"].int ?? 1)
        aspectIndex = Int(saved["aspect_index"].int ?? 0)
        fpsIndex = Int(saved["fps_index"].int ?? 4)
        qualityIndex = Int(saved["quality_index"].int ?? 0)
        // Source size is the project's own shape.
        if sizeIndex == 0 { aspectIndex = 0 }
        // Settings that were changed since, such as in the Mac window, are no longer this preset.
        presetID = catalogue.presets.first { $0.id == saved["preset"].string && matches($0) }?.id
        rangeMode = saved["range_mode"].string ?? "entire"
        customStartFlicks = saved["custom_start_flicks"].int
        customEndFlicks = saved["custom_end_flicks"].int
        targetLUFS = catalogue.defaultTargetLUFS
        peakDBTP = catalogue.peakCeilings.first ?? -1.5
        gifSizeIndex = catalogue.gif.defaultSizeIndex
        gifRateIndex = catalogue.gif.defaultRateIndex
        gifPaletteIndex = catalogue.gif.defaultPaletteIndex
        gifDitherIndex = catalogue.gif.defaultDitherIndex
        if name.isEmpty { name = catalogue.defaultName }
    }

    mutating func applyPreset(_ preset: ExportPresetOption) {
        destination = "video"
        presetID = preset.id
        clearTypedValues()
        if let f = preset.formatIndex { formatIndex = f }
        // A codec that only the preset has. The old index may not exist in the new format.
        codecIndex = preset.codecIndex ?? 0
        if let s = preset.sizeIndex { sizeIndex = s }
        if let a = preset.aspectIndex { aspectIndex = a }
        if let r = preset.fpsIndex { fpsIndex = r }
        if let q = preset.qualityIndex { qualityIndex = q }
        if !["mp4", "mov"].contains(preset.container.lowercased()) {
            subtitleTrack = false
        }
    }

    /// True while every setting of the preset is as the preset wants it, however it came to be so.
    func matches(_ preset: ExportPresetOption) -> Bool {
        customWidth == nil && customHeight == nil && bitrate == nil
            && formatIndex == preset.formatIndex && codecIndex == preset.codecIndex ?? 0
            && sizeIndex == preset.sizeIndex && aspectIndex == preset.aspectIndex && fpsIndex == preset.fpsIndex
            && (preset.bitrateMbps == nil || qualityIndex == preset.qualityIndex)
    }

    /// The preset to light: the one that was chosen, or the one that the settings match.
    func activePreset(in presets: [ExportPresetOption]) -> ExportPresetOption? {
        // Without its ID, a preset with its own codec would make another file.
        presets.first { $0.id == presetID } ?? presets.first { $0.codecIndex != nil && matches($0) }
    }

    mutating func chooseSize(_ index: Int) {
        presetID = nil
        (customWidth, customHeight) = (nil, nil)
        sizeIndex = index
        // Source size has the project's shape, whatever aspect was chosen.
        if index == 0 { aspectIndex = 0 }
    }

    mutating func applyDeliveryPreset(_ preset: DeliveryPresetOption) {
        presetID = nil
        (customWidth, customHeight) = (nil, nil)
        sizeIndex = preset.sizeIndex
        aspectIndex = preset.aspectIndex
        fpsIndex = preset.fpsIndex
    }

    private mutating func clearTypedValues() { (customWidth, customHeight, bitrate) = (nil, nil, nil) }

    func toJSON(selection: Set<String>) -> JSON {
        var obj: [String: JSON] = [
            "destination": .string(destination),
            "format_index": .int(Int64(formatIndex)),
            "codec_index": .int(Int64(codecIndex)),
            "size_index": .int(Int64(sizeIndex)),
            "aspect_index": .int(Int64(aspectIndex)),
            "fps_index": .int(Int64(fpsIndex)),
            "quality_index": .int(Int64(qualityIndex)),
            "normalize_loudness": .bool(normalizeLoudness),
            "target_lufs": .number(targetLUFS),
            "peak_dbtp": .number(peakDBTP),
            "burn_captions": .bool(burnCaptions),
            "srt_sidecar": .bool(srtSidecar),
            "vtt_sidecar": .bool(vttSidecar),
            "subtitle_track": .bool(subtitleTrack),
            "folder": .string(folder),
            "watermark": .bool(watermark),
            "include_media": .bool(includeMedia),
            "audio_format": .string(audioFormat),
            "subtitle_format": .string(subtitleFormat),
            "range_mode": .string(rangeMode),
            "gif_size_index": .int(Int64(gifSizeIndex)),
            "gif_rate_index": .int(Int64(gifRateIndex)),
            "gif_palette_index": .int(Int64(gifPaletteIndex)),
            "gif_dither_index": .int(Int64(gifDitherIndex)),
            "selection": .array(selection.sorted().map(JSON.string)),
        ]
        if let presetID, !presetID.isEmpty { obj["preset"] = .string(presetID) }
        if let customWidth, let customHeight {
            obj["custom_width"] = .int(Int64(customWidth))
            obj["custom_height"] = .int(Int64(customHeight))
        }
        if let bitrate { obj["bitrate_mbps"] = .int(Int64(bitrate)) }
        if let start = customStartFlicks, let end = customEndFlicks {
            obj["custom_start_flicks"] = .int(start)
            obj["custom_end_flicks"] = .int(end)
        }
        if let start = gifStartFlicks, let end = gifEndFlicks {
            obj["gif_start_flicks"] = .int(start)
            obj["gif_end_flicks"] = .int(end)
        }
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        // The Mac names a still after its frame.
        if !trimmed.isEmpty, destination != "frame" { obj["name"] = .string(trimmed) }
        if let frameNumber { obj["frame"] = .int(frameNumber) }
        return .object(obj)
    }
}

nonisolated struct ExportEstimate: Equatable, Sendable {
    let bytes: Int64?
    let label: String?
    let width: Int
    let height: Int
    let fps: Int
    let frames: Int64
    let durationSeconds: Double
    let filename: String
    /// The name without the number that keeps an older file.
    let wantedFilename: String
    let taken: Bool
    let folderLabel: String
    let problem: String?
    let summary: [ExportFact]
    let spanLabel: String?
    let gifRange: Range<Int64>?

    init(_ json: JSON) {
        bytes = json["bytes"].int
        label = json["label"].string
        width = Int(json["width"].int ?? 0)
        height = Int(json["height"].int ?? 0)
        fps = Int(json["fps"].int ?? 0)
        frames = json["frames"].int ?? 0
        durationSeconds = json["duration_secs"].double ?? 0
        filename = json["filename"].string ?? ""
        wantedFilename = json["wanted_filename"].string ?? filename
        taken = json["taken"].bool ?? false
        folderLabel = json["folder_label"].string ?? ""
        problem = json["problem"].string
        summary = ExportFact.list(json["summary"])
        spanLabel = json["span_label"].string
        if let from = json["gif_start_flicks"].int, let to = json["gif_end_flicks"].int, from < to { gifRange = from..<to } else { gifRange = nil }
    }
}

nonisolated struct ExportWarning: Identifiable, Equatable, Sendable {
    let id = UUID()
    let message: String
    let item: String?
    let frame: Int64?
    let timeLabel: String?

    init(_ json: JSON) {
        message = json["message"].string ?? ""
        item = json["item"].string
        frame = json["frame"].int
        timeLabel = json["time_label"].string
    }
}

nonisolated struct ExportCheckResult: Equatable, Sendable {
    /// Names the project, rate and range that the Mac looked at. It refuses an export of anything else.
    let checked: String?
    let missingMedia: [ExportMissingMedia]
    let warnings: [ExportWarning]

    init(_ json: JSON) {
        checked = json["checked"].string
        missingMedia = (json["missing_media"].array ?? []).map(ExportMissingMedia.init)
        warnings = (json["warnings"].array ?? []).map(ExportWarning.init)
    }
}

nonisolated struct ExportProgressState: Equatable, Sendable {
    var job: String?
    var stage: String
    var stageLabel: String
    var percent: Int
    var elapsedSeconds: Double
    var remainingSeconds: Double?
    var speed: Double?

    init(_ json: JSON) {
        job = json["job"].string
        stage = json["stage"].string ?? "starting"
        stageLabel = json["stage_label"].string ?? "Preparing export"
        percent = Int(json["percent"].int ?? 0)
        elapsedSeconds = json["elapsed_secs"].double ?? 0
        remainingSeconds = json["remaining_secs"].double
        speed = json["speed"].double
    }
}

nonisolated struct ExportFileRecord: Identifiable, Equatable, Sendable {
    let id: String
    let name: String
    let kind: String
    let fileExtension: String
    let contentType: String
    let size: Int64
    let created: TimeInterval
    let width: Int?
    let height: Int?
    let fps: Int?
    let durationSeconds: Double?
    let folder: String
    let job: String?
    /// Why this export failed. Such a record has no file, but it may have a log.
    let error: String?
    let summary: [ExportFact]
    let warnings: [String]
    let hasLog: Bool
    let canSaveToPhotos: Bool
    let hasThumbnail: Bool

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? id
        kind = json["kind"].string ?? "video"
        fileExtension = json["extension"].string ?? ""
        contentType = json["content_type"].string ?? "application/octet-stream"
        size = json["size"].int ?? 0
        created = json["created"].double ?? Double(json["created"].int ?? 0)
        width = json["width"].int.map(Int.init)
        height = json["height"].int.map(Int.init)
        fps = json["fps"].int.map(Int.init)
        durationSeconds = json["duration_secs"].double
        folder = json["folder"].string ?? "project"
        job = json["job"].string
        error = json["error"].string
        summary = ExportFact.list(json["summary"])
        warnings = (json["warnings"].array ?? []).compactMap(\.string)
        hasLog = json["log_file"].string != nil
        canSaveToPhotos = json["can_save_to_photos"].bool ?? false
        hasThumbnail = json["has_thumbnail"].bool ?? false
    }

    var formattedSize: String {
        ByteCountFormatter.string(fromByteCount: size, countStyle: .file)
    }

    var createdDate: Date {
        Date(timeIntervalSince1970: created)
    }
}

/// The export that the Mac runs now, as it lists it.
nonisolated struct ExportRunning: Equatable, Sendable {
    let job: String?
    let name: String
    let folderLabel: String
    let summary: [ExportFact]

    init(_ json: JSON) {
        job = json["job"].string
        name = json["name"].string ?? ""
        folderLabel = json["folder_label"].string ?? ""
        summary = ExportFact.list(json["summary"])
    }
}

/// `10 min ago`. After a day the date says more.
nonisolated func ageText(_ date: Date, now: Date) -> String {
    let minutes = Int(now.timeIntervalSince(date) / 60)
    if minutes < 1 { return "Just now" }
    if minutes < 60 { return "\(minutes) min ago" }
    if minutes < 24 * 60 { return "\(minutes / 60) h ago" }
    return date.formatted(date: .abbreviated, time: .shortened)
}

/// How one export ended. The main file comes first, then the files beside it.
nonisolated struct ExportOutcome: Equatable, Sendable {
    var files: [ExportFileRecord] = []
    var error: String?
    var cancelled = false
    /// The record with the log.
    var record: ExportFileRecord?

    /// Nil while the job runs, or while the phone cannot know yet. A Mac that restarted forgets its jobs, but the
    /// list of exports still names the job that made each file.
    static func of(_ id: String, job: Job?, records: [ExportFileRecord], upToDate: Bool) -> ExportOutcome? {
        let own = records.filter { $0.job == id }
        if let job {
            if job.isRunning { return nil }
            if job.isDone {
                let files = (job.result["files"].array ?? []).map(ExportFileRecord.init)
                return ExportOutcome(files: files, record: files.first)
            }
            if job.isFailed { return ExportOutcome(error: job.detail.isEmpty ? "Export failed." : job.detail, record: own.first) }
            return ExportOutcome(cancelled: true)
        }
        if let first = own.first {
            return first.error == nil ? ExportOutcome(files: own, record: first) : ExportOutcome(error: first.error, record: first)
        }
        return upToDate ? ExportOutcome(error: "Plastic on your Mac stopped before this export was ready. Start it again.") : nil
    }
}

/// One picture of a range strip: a source file and the second in it. Nil seconds means a still picture.
nonisolated struct ExportStripTile: Equatable, Sendable {
    let media: String
    let seconds: Double?

    init?(_ json: JSON) {
        guard let media = json["media"].string else { return nil }
        self.media = media
        seconds = json["at"].double
    }
}
