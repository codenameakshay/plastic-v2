import Foundation
import Observation
import UIKit

/// Holds the Mac-described inspector for the current selection and playhead frame.
/// The phone never duplicates Mac ranges, defaults, or batching rules.
@Observable
final class InspectorModel {
    /// Text that the user is still writing, and what the Mac had when they began.
    struct TextDraft: Equatable {
        var base: String
        var text: String
    }

    private(set) var data: JSON?
    private(set) var loading = false
    private(set) var problem: String?
    private(set) var fonts: [String] = []
    private(set) var fontsLoading = false
    private(set) var fontsError: String?
    var selectedTab = "clip"
    /// Unsaved text by clip and control, so it stays with its clip when another one is selected.
    var drafts: [String: TextDraft] = [:]
    /// Hook for the viewer slice's eyedropper: tap the preview to sample a colour.
    @ObservationIgnored var onRequestEyedropper: ((@escaping (String) -> Void) -> Void)?

    @ObservationIgnored private var loadTask: Task<Void, Never>?
    @ObservationIgnored private var lastKey = ""
    @ObservationIgnored private var pendingRefresh: Task<Void, Never>?
    /// The selection that `data` describes.
    @ObservationIgnored private var shownItems: [String] = []
    private var stills: [String: UIImage] = [:]

    var mode: String { data?["mode"].string ?? "empty" }
    var card: JSON { data?["card"] ?? .null }
    /// The clip whose values are on screen.
    var clip: String { card["id"].string ?? "" }
    var summary: JSON { data?["summary"] ?? .null }
    var sections: [JSON] { (mode == "summary" ? data?["sections"].array : activeTab?["sections"].array) ?? [] }
    var tabs: [JSON] { data?["tabs"].array ?? [] }

    var activeTab: JSON? {
        tabs.first { $0["id"].string == selectedTab } ?? tabs.first
    }

    func reload(_ editor: Editor, force: Bool = false) {
        let ids = editor.selection.sorted()
        let lead = editor.lead
        let key = "\(editor.doc.revision)|\(ids.joined(separator: ","))|\(lead ?? "")|\(editor.player.frame)"
        if !force, key == lastKey, data != nil { return }
        lastKey = key
        loadTask?.cancel()
        if data == nil { loading = true }
        loadTask = Task {
            do {
                let result = try await editor.ask("inspector.get", [
                    "items": .array(ids.map(JSON.string)),
                    "primary": lead.map(JSON.string) ?? .null,
                    "frame": .int(editor.player.frame),
                ])
                try Task.checkCancellation()
                data = result
                shownItems = ids
                problem = nil
                loading = false
                let available = result["tabs"].array?.compactMap { $0["id"].string } ?? []
                if !available.contains(selectedTab), let first = available.first {
                    selectedTab = first
                }
            } catch is CancellationError {
            } catch {
                loading = false
                problem = error.localizedDescription
            }
        }
    }

    /// Coalesces rapid scrub/revision updates into a single round trip.
    func scheduleReload(_ editor: Editor) {
        pendingRefresh?.cancel()
        pendingRefresh = Task {
            try? await Task.sleep(for: .milliseconds(80))
            guard !Task.isCancelled else { return }
            reload(editor)
        }
    }

    func cancel() {
        loadTask?.cancel()
        pendingRefresh?.cancel()
    }

    // MARK: Changing values

    /// What an edit applies to: the clip on screen, also when another one was tapped a moment ago.
    private func target(_ editor: Editor) -> JSON {
        [
            "primary": .string(clip),
            "items": .array((shownItems.isEmpty ? [clip] : shownItems).map(JSON.string)),
            "frame": .int(editor.player.frame),
        ]
    }

    /// Shows what the Mac would save for these values. The Mac leaves them open in `edit`.
    func draft(_ editor: Editor, _ edit: JSON, _ values: [Double]) {
        guard !edit.isNull else { return }
        editor.player.draft([InspectorMath.fill(edit, values)])
    }

    /// Returns the reason when the Mac refused. An edit made offline is kept and sent later.
    /// `name` is the control's label as the user reads it: Project History shows it. `done` says what the Mac's answer means.
    @discardableResult
    func send(_ editor: Editor, control: String, value: JSON, name: String, done: ((JSON) -> String)? = nil) async -> String? {
        guard !clip.isEmpty else { return "Select a clip first." }
        editor.player.endDraft()
        do {
            let reply = try await editor.perform("edit.inspector", target(editor).merging(["control": .string(control), "value": value, "name": .string(name)]))
            if let done { editor.notice = Editor.Notice(text: done(reply)) }
            if !reply["job"].isNull { await editor.jobs.load() }
            reload(editor, force: true)
            await loadTask?.value
            return nil
        } catch is MacLink.Offline {
            return nil
        } catch { return error.localizedDescription }
    }

    func sendNow(_ editor: Editor, control: String, value: JSON, name: String, done: ((JSON) -> String)? = nil) {
        Task { await send(editor, control: control, value: value, name: name, done: done) }
    }

    /// Saves a text and forgets the draft, unless the Mac refused it.
    func sendText(_ editor: Editor, control: String, value: JSON, draft key: String, name: String) async -> String? {
        let sent = drafts[key]
        let problem = await send(editor, control: control, value: value, name: name)
        if problem == nil, drafts[key] == sent { drafts[key] = nil }
        return problem
    }

    // MARK: Work on the Mac

    /// Jobs that the panel starts and shows.
    func jobs(_ editor: Editor) -> [Job] {
        editor.jobs.jobs.filter { $0.project == editor.id && ["stabilize", "subject"].contains($0.kind) }
    }

    /// Returns the reason when the Mac did not start.
    @discardableResult
    func start(_ editor: Editor, _ method: String, _ params: JSON) async -> String? {
        do {
            _ = try await editor.jobs.start(method, target(editor).merging(params).merging(["project": .string(editor.id)]))
            return nil
        } catch {
            editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            return error.localizedDescription
        }
    }

    /// Asks something about the clip on screen and says how it went.
    private func ask(_ editor: Editor, _ method: String, _ params: JSON = [:], done: @escaping (JSON) -> String) {
        Task {
            do {
                let answer = try await editor.ask(method, target(editor).merging(params))
                editor.notice = Editor.Notice(text: done(answer))
                reload(editor, force: true)
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    func copyGrade(_ editor: Editor) { ask(editor, "inspector.grade_copy") { _ in "Grade copied." } }

    func copyKeyframes(_ editor: Editor, property: String) {
        ask(editor, "inspector.keyframes_copy", ["property": .string(property)]) { answer in
            let count = answer["count"].int ?? 0
            return "Copied \(count) keyframe\(count == 1 ? "" : "s")."
        }
    }

    // MARK: Files and pictures

    /// Takes a `.cube` file that is already on the Mac.
    func importLUT(_ editor: Editor, macFile: MacFile) {
        editor.run("edit.import_lut", target(editor).merging(["mac_file": .string(macFile.id), "name": "Import LUT"]), done: "LUT imported.")
    }

    /// Sends the file in pieces, because one request to the Mac has a size limit. The saved edit names only the file.
    func importLUT(_ editor: Editor, from url: URL) {
        let target = target(editor)
        Task {
            do {
                let pieces = try await Self.readLUT(url)
                let upload = UUID().uuidString
                var sent = 0
                for piece in pieces {
                    _ = try await editor.ask("inspector.lut_part", [
                        "upload": .string(upload), "first": .bool(sent == 0), "at": .int(Int64(sent)), "text": .string(piece),
                    ])
                    sent += piece.utf8.count
                }
                editor.run("edit.import_lut", target.merging(["upload": .string(upload), "name": "Import LUT"]), done: "LUT imported.")
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    @concurrent private nonisolated static func readLUT(_ url: URL) async throws -> [String] {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        // The Mac takes the same size.
        guard let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > 0, size <= 16 << 20 else {
            throw MacLink.MacError(errorDescription: "Choose a .cube file of up to 16 MB.")
        }
        // Old files can hold bytes that are not UTF-8. As text they take more room, so the pieces are cut after the change.
        let text = String(decoding: try Data(contentsOf: url), as: UTF8.self)
        return InspectorMath.pieces(of: Data(text.utf8), size: 1 << 20)
    }

    /// One of the two pictures beside a cut, or nil while it loads. `key` says what it shows.
    func still(_ key: String) -> UIImage? { stills[key] }

    func loadStill(_ editor: Editor, edge: String, side: String, key: String) async {
        guard stills[key] == nil, let web = editor.link.web,
              let item = clip.addingPercentEncoding(withAllowedCharacters: .alphanumerics),
              let data = try? await web.data("/v1/projects/\(editor.id)/cut/\(item)/\(edge)/\(side)"),
              let image = await Self.decodeImage(data) else { return }
        if stills.count > 40 { stills = [:] }
        stills[key] = image
    }

    @concurrent private nonisolated static func decodeImage(_ data: Data) async -> UIImage? {
        UIImage(data: data)?.preparingForDisplay()
    }

    /// `again` looks for fonts that were installed since.
    func loadFonts(_ editor: Editor, again: Bool = false) {
        guard fonts.isEmpty || again, !fontsLoading else { return }
        fontsLoading = fonts.isEmpty
        fontsError = nil
        Task {
            do {
                let res = try await editor.ask("inspector.fonts")
                fonts = res["fonts"].array?.compactMap(\.string) ?? []
                fontsLoading = false
            } catch {
                fontsLoading = false
                fontsError = error.localizedDescription
            }
        }
    }
}
