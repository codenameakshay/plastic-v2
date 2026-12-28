import Foundation

/// Compares phone and Mac versions and returns one clear sentence naming the side to update.
nonisolated enum VersionCheck {
    static let protocolVersion: Int64 = 1

    /// The two apps have their own version numbers. Only the protocol says whether they understand each other.
    static func mismatch(macProtocol: Int64) -> String? {
        guard macProtocol > 0, macProtocol != protocolVersion else { return nil }
        return macProtocol > protocolVersion
            ? "This Mac runs a newer Plastic. Update Plastic on your iPhone."
            : "This iPhone runs a newer Plastic. Update Plastic on your Mac."
    }

    static var appVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.1"
    }
}

nonisolated struct MacWindowState: Equatable, Sendable {
    var open = false
    var dirty = false
    var readOnly = false
    var readOnlyReason: String?
    var prompt: String?
    var conflictCount = 0
    var conflicts: [String] = []
    var mergeBlocked = false
    var closing = false
    var status: String?
    var commandError: String?
    /// These come only with an answer to `mac.window`, not with its event.
    var conflictNames: [String] = []
    var startup: String?
    var selected: String?
    var exportPercent: Int64?

    init() {}

    init(_ json: JSON) {
        open = json["open"].bool ?? false
        dirty = json["dirty"].bool ?? false
        readOnly = json["read_only"].bool ?? false
        readOnlyReason = json["read_only_reason"].string
        prompt = json["prompt"].string
        conflicts = (json["conflicts"].array ?? []).compactMap(\.string)
        conflictCount = Int(json["conflict_count"].int ?? Int64(conflicts.count))
        mergeBlocked = json["merge_blocked"].bool ?? false
        closing = json["closing"].bool ?? false
        status = json["status"].string
        commandError = json["command_error"].string
        conflictNames = (json["conflict_names"].array ?? []).compactMap(\.string)
        startup = json["startup"].string
        selected = json["selected"].string
        exportPercent = json["export_percent"].int
    }
}

/// Unsaved work that a Mac window left behind when it crashed.
nonisolated struct CrashDraft: Equatable, Sendable {
    var id: String
    var written: Date?
    var usable: Bool
    var reason: String
    var changes: [String]
    var conflicts: [String]

    init?(_ json: JSON) {
        guard let id = json["id"].string else { return nil }
        self.id = id
        written = json["written"].double.map(Date.init(timeIntervalSince1970:))
        usable = json["usable"].bool ?? false
        reason = json["reason"].string ?? ""
        changes = (json["changes"].array ?? []).compactMap(\.string)
        conflicts = (json["conflicts"].array ?? []).compactMap(\.string)
    }
}

/// An export that an agent or the command line runs on the Mac.
nonisolated struct MacExport: Identifiable, Equatable, Sendable {
    var id: String
    var name: String
    var project: String
    var status: String
    var percent: Double?
    var isRunning: Bool

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? "Export"
        project = json["project"].string ?? ""
        status = json["status"].string ?? json["state"].string ?? ""
        percent = json["percent"].double
        isRunning = json["state"] == "running"
    }
}

/// `4:05`, or `1:15:00` from an hour on, as the Mac shows it.
nonisolated func clockText(_ seconds: Double) -> String {
    guard seconds.isFinite else { return "0:00" }
    let all = max(0, Int64(min(max(0, seconds).rounded(.down), Double(Int64.max / 2))))
    let tail = String(format: "%02d", all % 60)
    return all >= 3600 ? "\(all / 3600):" + String(format: "%02d", all / 60 % 60) + ":" + tail : "\(all / 60):" + tail
}

nonisolated struct PairedDeviceRow: Identifiable, Equatable, Sendable {
    var id: String
    var name: String
    var model: String
    var pairedAt: Date?
    var lastSeen: Date?
    var isThisDevice: Bool

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? "iPhone"
        model = json["model"].string ?? ""
        pairedAt = json["paired_at"].int.flatMap { $0 > 0 ? Date(timeIntervalSince1970: TimeInterval($0)) : nil }
        lastSeen = json["last_seen"].int.flatMap { $0 > 0 ? Date(timeIntervalSince1970: TimeInterval($0)) : nil }
        isThisDevice = json["is_this_device"].bool ?? false
    }
}

nonisolated struct PreviewQualityOption: Identifiable, Equatable, Sendable {
    var percent: Int
    var label: String
    var id: Int { percent }
}

nonisolated struct LicenseEntry: Identifiable, Equatable, Sendable {
    var name: String
    var license: String
    var note: String
    var id: String { name }
}

nonisolated struct SettingsSnapshot: Equatable, Sendable {
    var macName = ""
    var macVersion = ""
    var protocolVersion: Int64 = 1
    var port: Int64 = 0
    var addresses: [String] = []
    var extraAddresses: [String] = []
    var stayAwake = false
    var devices: [PairedDeviceRow] = []
    var previewQuality = 100
    var qualityOptions: [PreviewQualityOption] = []
    var libraryLocation = ""
    var libraryOverridden = false
    var privacyNote = ""
    var onboardingCompleted = false
    var onboardingError: String?
    var websiteURL: URL?
    var issuesURL: URL?
    var releasesURL: URL?
    var licenses: [LicenseEntry] = []

    init(_ json: JSON) {
        macName = json["mac_name"].string ?? "Mac"
        macVersion = json["mac_version"].string ?? ""
        protocolVersion = json["protocol"].int ?? 1
        port = json["port"].int ?? 0
        addresses = (json["addresses"].array ?? []).compactMap(\.string)
        extraAddresses = (json["extra_addresses"].array ?? []).compactMap(\.string)
        stayAwake = json["stay_awake"].bool ?? false
        devices = (json["devices"].array ?? []).map(PairedDeviceRow.init)
        previewQuality = Int(json["preview_quality"]["percent"].int ?? 100)
        qualityOptions = (json["preview_quality"]["options"].array ?? []).compactMap { opt in
            guard let percent = opt["percent"].int, let label = opt["label"].string else { return nil }
            return PreviewQualityOption(percent: Int(percent), label: label)
        }
        libraryLocation = json["library"]["location"].string ?? ""
        libraryOverridden = json["library"]["overridden"].bool ?? false
        privacyNote = json["privacy_note"].string ?? ""
        onboardingCompleted = json["onboarding_completed"].bool ?? false
        onboardingError = json["onboarding_error"].string
        websiteURL = json["links"]["website"].string.flatMap(URL.init(string:))
        issuesURL = json["links"]["issues"].string.flatMap(URL.init(string:))
        releasesURL = json["links"]["releases"].string.flatMap(URL.init(string:))
        licenses = (json["licenses"].array ?? []).map {
            LicenseEntry(
                name: $0["name"].string ?? "",
                license: $0["license"].string ?? "",
                note: $0["note"].string ?? ""
            )
        }
    }
}

nonisolated struct AgentRow: Identifiable, Equatable, Sendable {
    var id: String
    var label: String
    var enabled: Bool
    var installed: Bool
    var signedIn: Bool?
    var loginCommand: String

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        label = json["label"].string ?? id
        enabled = json["enabled"].bool ?? false
        installed = json["installed"].bool ?? false
        signedIn = json["signed_in"].bool
        loginCommand = json["login_command"].string ?? ""
    }
}

nonisolated struct DoctorCheck: Identifiable, Equatable, Sendable {
    var id: String
    var name: String
    var ok: Bool
    var required: Bool
    var summary: String
    var fix: String?
    var detail: String?

    init(_ json: JSON) {
        id = json["id"].string ?? UUID().uuidString
        name = json["name"].string ?? id
        ok = json["ok"].bool ?? false
        required = json["required"].bool ?? true
        summary = json["summary"].string ?? ""
        fix = json["fix"].string
        detail = json["detail"].string
    }
}

nonisolated struct DoctorReport: Equatable, Sendable {
    var ok: Bool
    var projectCount: Int
    var setup: String
    var checks: [DoctorCheck]

    init(_ json: JSON) {
        ok = json["ok"].bool ?? false
        projectCount = Int(json["project_count"].int ?? 0)
        setup = json["setup"].string ?? ""
        checks = (json["checks"].array ?? []).map(DoctorCheck.init)
    }
}

nonisolated struct ShortcutRow: Identifiable, Equatable, Sendable {
    var group: String
    var label: String
    var key: String
    var id: String { "\(group)-\(label)-\(key)" }
}

nonisolated struct HistoryRevision: Identifiable, Equatable, Sendable {
    var rev: Int64
    var label: String
    var date: Date?
    var items: Int
    var durationSecs: Double
    var writer: String
    var id: Int64 { rev }

    init(_ json: JSON) {
        rev = json["rev"].int ?? 0
        label = json["label"].string ?? "Saved revision"
        date = json["at_unix_ms"].int.flatMap { $0 > 0 ? Date(timeIntervalSince1970: TimeInterval($0) / 1000) : nil }
        items = Int(json["items"].int ?? 0)
        durationSecs = json["duration_secs"].double ?? 0
        writer = json["writer"].string ?? "Plastic"
    }
}

nonisolated struct VerifyIssue: Identifiable, Equatable, Sendable {
    var kind: String
    var severity: String
    var message: String
    var fix: String
    var item: String?
    var timeSecs: Double?
    var frame: Int64?
    let id = UUID()

    init(_ json: JSON) {
        kind = json["kind"].string ?? "finding"
        severity = json["severity"].string ?? "warning"
        message = json["message"].string ?? ""
        fix = json["fix"].string ?? ""
        item = json["item"].string
        timeSecs = json["time_secs"].double
        frame = json["frame"].int
    }
}

nonisolated struct VerifyReport: Equatable, Sendable {
    var ok: Bool
    var errors: Int
    var warnings: Int
    var items: [VerifyIssue]
    var fixedJoins: Int
    var fixedFlashes: Int

    init(_ json: JSON) {
        ok = json["ok"].bool ?? false
        errors = Int(json["errors"].int ?? 0)
        warnings = Int(json["warnings"].int ?? 0)
        items = (json["items"].array ?? []).map(VerifyIssue.init)
        fixedJoins = Int(json["fixed_joins"].int ?? 0)
        fixedFlashes = Int(json["fixed_picture_flashes"].int ?? 0)
    }
}

nonisolated struct ProxyRow: Identifiable, Equatable, Sendable {
    var id: String
    var name: String
    var status: String
    var resolution: Int?

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? id
        status = json["status"].string ?? "none"
        resolution = json["resolution"].int.map(Int.init)
    }
}

/// One field of a motion template, read from the template's own schema.
nonisolated struct MotionTemplateParam: Identifiable, Equatable, Sendable {
    var name: String
    /// More than one when the field can also be empty: `["number", "null"]`.
    var types: [String]
    var defaultText: String
    var description: String
    var choices: [String]
    var isLong: Bool
    var id: String { name }

    init(name: String, _ schema: JSON) {
        self.name = name
        types = schema["type"].string.map { [$0] } ?? (schema["type"].array ?? []).compactMap(\.string)
        description = schema["description"].string ?? ""
        choices = (schema["enum"].array ?? []).compactMap(\.string)
        isLong = schema["widget"] == "code" || types.contains("array") || types.contains("object")
        defaultText = switch schema["default"] {
        case .null: ""
        case .string(let text): text
        case let other: String(decoding: other.data, as: UTF8.self)
        }
    }

    /// What the person typed, in the type that the Mac expects.
    func value(_ text: String) throws -> JSON {
        if types == ["string"] { return .string(text) }
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.isEmpty, types.contains("null") { return .null }
        if types.contains("integer"), let whole = Int64(text) { return .int(whole) }
        if types.contains("number"), let number = Double(text.replacingOccurrences(of: ",", with: ".")) { return .number(number) }
        if types.contains("boolean"), let flag = Bool(text.lowercased()) { return .bool(flag) }
        if let json = try? JSON(Data(text.utf8)), (types.contains("array") && json.array != nil) || (types.contains("object") && json.object != nil) { return json }
        if types.contains("string") { return .string(text) }
        throw MacLink.MacError(errorDescription: "\(name): \(description.isEmpty ? "check this value." : description)")
    }
}

nonisolated struct MotionTemplate: Identifiable, Equatable, Sendable {
    var id: String
    var name: String
    var summary: String
    var defaultDuration: Double?
    var params: [MotionTemplateParam]

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? id.replacingOccurrences(of: "-", with: " ").capitalized
        summary = json["description"].string ?? ""
        defaultDuration = json["defaultDuration"].double
        params = (json["schema"]["properties"].object ?? [:]).sorted { $0.key < $1.key }.map { MotionTemplateParam(name: $0.key, $0.value) }
    }
}

nonisolated struct FontFamilyRow: Identifiable, Equatable, Sendable {
    var name: String
    var category: String
    var styles: [String]
    var id: String { name }

    init(_ json: JSON) {
        name = json["family"].string ?? json["name"].string ?? ""
        category = json["category"].string ?? ""
        styles = (json["styles"].array ?? []).compactMap(\.string)
    }
}
