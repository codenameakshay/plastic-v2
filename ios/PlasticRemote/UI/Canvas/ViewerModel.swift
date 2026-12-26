import Foundation
import Observation
import SwiftUI
import UIKit

nonisolated struct PlacedBox: Identifiable, Equatable, Sendable {
    struct BoxRect: Equatable, Sendable {
        var cx: Double
        var cy: Double
        var w: Double
        var h: Double
    }

    struct Vector: Equatable, Sendable {
        var x: Double
        var y: Double

        init(x: Double, y: Double) { (self.x, self.y) = (x, y) }
        init(_ json: JSON) { self.init(x: json[0].double ?? 0, y: json[1].double ?? 0) }
    }

    struct CropRect: Equatable, Sendable {
        var left: Double
        var top: Double
        var right: Double
        var bottom: Double

        var json: JSON {
            ["left": .number(left), "top": .number(top), "right": .number(right), "bottom": .number(bottom)]
        }

        static func from(_ json: JSON) -> CropRect {
            CropRect(
                left: json["left"].double ?? 0,
                top: json["top"].double ?? 0,
                right: json["right"].double ?? 0,
                bottom: json["bottom"].double ?? 0
            )
        }
    }

    let id: String
    let kind: String
    let name: String
    let track: String
    let locked: Bool
    let isText: Bool
    let movable: Bool
    let font: Double?
    /// Before the crop, and the upright frame around what the crop leaves.
    var full: BoxRect
    var rect: BoxRect
    /// Scaling and turning leave this point where it is.
    var pivot: Vector
    /// Where the clip's own right and down point in the picture. A flip turns the first one around.
    var right: Vector
    var down: Vector
    var tx: Double
    var ty: Double
    var scale: Double
    var rotation: Double
    let opacity: Double
    let crop: CropRect
    let hasGrade: Bool
    let animated: Set<String>
    let valueText: String?

    init?(_ json: JSON) {
        guard let id = json["id"].string else { return nil }
        self.id = id
        kind = json["kind"].string ?? "other"
        name = json["name"].string ?? id
        track = json["track"].string ?? ""
        locked = json["locked"].bool ?? false
        isText = json["text"].bool ?? false
        movable = json["movable"].bool ?? false
        font = json["font"].double
        full = BoxRect(
            cx: json["full"]["cx"].double ?? 0,
            cy: json["full"]["cy"].double ?? 0,
            w: json["full"]["w"].double ?? 0,
            h: json["full"]["h"].double ?? 0
        )
        rect = BoxRect(
            cx: json["rect"]["cx"].double ?? 0,
            cy: json["rect"]["cy"].double ?? 0,
            w: json["rect"]["w"].double ?? 0,
            h: json["rect"]["h"].double ?? 0
        )
        tx = json["transform"]["x"].double ?? 0
        ty = json["transform"]["y"].double ?? 0
        scale = json["transform"]["scale"].double ?? 1
        rotation = json["transform"]["rotation"].double ?? 0
        pivot = Vector(json["pivot"])
        right = Vector(json["axes"][0])
        down = Vector(json["axes"][1])
        opacity = json["opacity"].double ?? 1
        crop = CropRect.from(json["crop"])
        hasGrade = json["has_grade"].bool ?? false
        animated = Set((json["animated"].array ?? []).compactMap(\.string))
        valueText = json["value_text"].string
    }
}

enum ScopeKind: String, CaseIterable, Identifiable {
    case waveform, parade, vectorscope, histogram
    var id: String { rawValue }
    var label: String {
        switch self {
        case .waveform: "Waveform"
        case .parade: "Parade"
        case .vectorscope: "Vector"
        case .histogram: "Histogram"
        }
    }
}

enum CompareMode: String, Equatable {
    case grade, stabilize
}

struct ViewerErrorState: Equatable, Identifiable {
    let id = UUID()
    var frame: Int64?
    var message: String
    var showDetails = false
    var failedClipID: String?
    var failedClipName: String?
    var staleModel: String?
}

struct SourceSheetItem: Identifiable, Equatable {
    let id: String
    var jumpSeconds: Double?
}

struct SourceMarks: Equatable {
    var start: Double?
    var end: Double?
}

/// In and Out of each source. They belong to one file, so after a relink or a replacement they are gone, as on the Mac.
struct SourceMarkBook {
    private var kept: [String: (marks: SourceMarks, media: JSON?)] = [:]

    func marks(of media: String, in doc: Doc) -> SourceMarks {
        guard let entry = kept[media], entry.media == doc.media[media] else { return SourceMarks() }
        return entry.marks
    }

    mutating func set(_ marks: SourceMarks, of media: String, in doc: Doc) { kept[media] = (marks, doc.media[media]) }
}

/// Shared viewer and canvas state for `EditorView`, its overlays, and its panels.
@Observable
final class ViewerModel {
    private(set) var boxes: [PlacedBox] = []
    /// The clip under the finger, until the Mac has saved the drag.
    var live: PlacedBox?
    /// A finger holds a clip, so new boxes from the Mac must not move it.
    @ObservationIgnored var isHolding = false
    private(set) var raster = CGSize(width: 960, height: 540)
    /// The size of the area that the picture lies in.
    var stage = CGSize.zero
    private(set) var info: JSON?
    private(set) var quality = 100
    var showGuides = false
    var showScopes = false { didSet { if !showScopes { scopesFromColour = false } } }
    /// The Colour workspace opened the scopes, so the Edit workspace closes them again.
    @ObservationIgnored private var scopesFromColour = false
    var scopeKind: ScopeKind = .waveform
    /// `nil` means Fit. Otherwise points on the screen for each pixel of the Mac's preview.
    var zoom: Double?
    var pan: CGSize = .zero
    var fullscreen = false

    // Before/after compare (hold-to-compare or toggle).
    var compareMode: CompareMode?
    var compareItem: String?

    // Crop mode.
    var cropItemID: String?
    var cropAspect = "free"
    private(set) var cropCurrent: PlacedBox.CropRect?
    @ObservationIgnored private var cropBefore: PlacedBox.CropRect?
    /// The clip as it was when Crop opened, and the last draft of its crop.
    @ObservationIgnored private var cropItem: Item?
    @ObservationIgnored private var cropDraft: JSON?
    @ObservationIgnored private var cropNext: JSON?
    @ObservationIgnored private var cropTask: Task<Void, Never>?
    var isCropping: Bool { cropItemID != nil }

    // Inline text edit.
    private(set) var inlineItemID: String?
    var inlineText = ""
    @ObservationIgnored private var inlineBefore = ""

    // Snap guide lines (in preview raster coords).
    var guideX: Double?
    var guideY: Double?

    // Opacity quick-adjust HUD.
    var opacityHUD: Double?

    // Eyedropper.
    var eyedropperActive = false
    var eyedropperImage: UIImage?
    @ObservationIgnored private var eyedropperCallback: ((String) -> Void)?

    // Shuttle. Forward uses `player.rate`; `reverseSpeed` is above 0 while the picture runs backwards.
    private(set) var reverseSpeed = 0
    @ObservationIgnored private var isShuttling = false
    @ObservationIgnored private var reverseTask: Task<Void, Never>?

    // Error recovery.
    var errorState: ViewerErrorState?

    // Modals & sheets.
    var sourceSheet: SourceSheetItem?
    var snapshotFile: URL?
    var showSnapshotShare = false
    /// Kept here, so the marks are still there when a source opens again.
    var sourceMarks = SourceMarkBook()

    // Sample & scope cache.
    @ObservationIgnored var samples: SampleArt?

    @ObservationIgnored private var boxesTask: Task<Void, Never>?
    @ObservationIgnored private var infoTask: Task<Void, Never>?
    @ObservationIgnored private var boxesWanted = false
    /// The boxes are those of an unfinished edit.
    @ObservationIgnored private var boxesDrafted = false
    @ObservationIgnored private var lastBoxesKey = ""
    /// The clip to grade when none is selected.
    @ObservationIgnored private(set) var topVideo: String?

    func sampleStore(for link: MacLink) -> SampleArt {
        if let samples, samples.link === link { return samples }
        let store = SampleArt(link: link)
        samples = store
        return store
    }

    var hasStabilized: Bool { info?["has_stabilized"].bool ?? false }

    var cropAspects: [(id: String, label: String)] {
        (info?["crop_aspects"].array ?? []).compactMap { entry in
            guard let id = entry["id"].string, let label = entry["label"].string else { return nil }
            return (id, label)
        }
    }

    var qualityOptions: [(percent: Int, label: String)] {
        (info?["qualities"].array ?? []).compactMap { entry in
            guard let p = entry["percent"].int, let l = entry["label"].string else { return nil }
            return (Int(p), l)
        }
    }

    var aspectPresets: [(label: String, width: Int, height: Int)] {
        (info?["aspects"].array ?? []).compactMap { entry in
            guard let label = entry["label"].string,
                  let w = entry["width"].int, let h = entry["height"].int else { return nil }
            return (label, Int(w), Int(h))
        }
    }

    var fpsOptions: [Int] {
        (info?["fps_options"].array ?? []).compactMap(\.int).map(Int.init)
    }

    var zooms: [Double] { (info?["zooms"].array ?? []).compactMap(\.double) }

    var scaleRange: ClosedRange<Double>? {
        guard let info, let low = info["scale"][0].double, let high = info["scale"][1].double, low < high else { return nil }
        return low...high
    }

    /// How near an edge snaps, in points on the screen.
    var snapDistance: Double { info?["snap"].double ?? 0 }

    private var rates: [Float] { (info?["rates"].array ?? []).compactMap { $0["rate"].double.map { Float($0) } } }

    // MARK: Loading

    func loadInfo(_ editor: Editor) {
        infoTask?.cancel()
        infoTask = Task {
            guard let result = try? await editor.ask("viewer.info"), !Task.isCancelled else { return }
            info = result
            if let q = result["quality"].int { quality = Int(q) }
            editor.player.meterScale = Meters.Scale(result["meters"])
            readRaster(result["canvas"]["raster"])
        }
    }

    private func readRaster(_ json: JSON) {
        if let w = json[0].double, let h = json[1].double, w > 0, h > 0 { raster = CGSize(width: w, height: h) }
    }

    /// Asks where the clips lie. One question is open at a time and the newest one wins, so the frames also follow a quick scrub.
    func reloadBoxes(_ editor: Editor, force: Bool = false) {
        guard editor.loaded, editor.doc.frames > 0, !isMoving(editor) else { return }
        let key = "\(editor.doc.revision)|\(editor.player.frame)"
        if !force, key == lastBoxesKey { return }
        lastBoxesKey = key
        boxesWanted = true
        guard boxesTask == nil else { return }
        boxesTask = Task {
            while boxesWanted {
                boxesWanted = false
                let draft = opacityHUD == nil && !isCropping ? editor.player.drafted : nil
                var params: JSON = ["frame": .int(editor.player.frame)]
                if let draft { params["draft"] = draft }
                guard let res = try? await editor.ask("viewer.boxes", params) else { continue }
                boxesDrafted = draft != nil
                readRaster(res["raster"])
                boxes = (res["items"].array ?? []).compactMap(PlacedBox.init)
                topVideo = res["top_video"].string
                // Boxes from before an edit that is still on its way would pull the clip back for a moment.
                if !boxesWanted, !isHolding, editor.waitingEdits == 0 { live = nil }
                if let cropItemID, !boxes.contains(where: { $0.id == cropItemID }) { cancelCrop(editor) }
            }
            boxesTask = nil
        }
    }

    /// The frame goes with an unfinished edit too, such as a slider in Adjust or a title that is being typed.
    /// Crop and the opacity slider compare with the saved clip, so they keep its box.
    func followDraft(_ editor: Editor) {
        guard !isHolding, !isCropping, opacityHUD == nil, editor.player.isDrafting || boxesDrafted else { return }
        reloadBoxes(editor, force: true)
    }

    func box(for id: String?) -> PlacedBox? {
        guard let id else { return nil }
        if let live, live.id == id { return live }
        return boxes.first { $0.id == id }
    }

    /// The clip to work on in the picture. While the picture runs in either direction, the boxes are not its own.
    func selectedBox(_ editor: Editor) -> PlacedBox? {
        isMoving(editor) ? nil : box(for: editor.lead)
    }

    /// The topmost clip at a point of the picture. `slack` lets a finger miss a small one.
    func hit(_ point: CGPoint, slack: Double, where fits: (PlacedBox) -> Bool = { _ in true }) -> PlacedBox? {
        boxes.last { fits($0) && $0.contains(point) } ?? boxes.last { fits($0) && $0.contains(point, slack: slack) }
    }

    func picture(in stage: CGSize) -> PictureFrame { PictureFrame(stage: stage, raster: raster, zoom: zoom, pan: pan) }

    /// Saves what a drag, pinch or twist did, as one edit.
    func commitLive(from before: PlacedBox, editor: Editor) {
        isHolding = false
        (guideX, guideY) = (nil, nil)
        editor.player.endDraft()
        guard let live, let set = live.change(from: before) else { return dropLive(editor) }
        saveTransform(live.id, set, editor)
    }

    func dropLive(_ editor: Editor) {
        isHolding = false
        (guideX, guideY) = (nil, nil)
        live = nil
        editor.player.endDraft()
        editor.player.draft([])
    }

    func saveTransform(_ item: String, _ set: JSON, _ editor: Editor) {
        editor.player.endDraft()
        Task {
            do {
                _ = try await editor.perform("edit.viewer.transform", ["item": .string(item), "frame": .int(editor.player.frame), "set": set])
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
            reloadBoxes(editor, force: true)
        }
    }

    // MARK: Quality, zoom, compare

    func setQuality(_ percent: Int, editor: Editor) {
        let previous = quality
        quality = percent
        Task {
            do {
                let res = try await editor.link.ask("viewer.quality_set", ["percent": .int(Int64(percent))])
                if let q = res["percent"].int { quality = Int(q) }
                editor.notice = Editor.Notice(text: "Preview quality set to \(percent == 100 ? "Full" : "\(percent)%").")
            } catch {
                quality = previous
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    func setCompare(_ mode: CompareMode?, item: String? = nil, editor: Editor) {
        compareMode = mode
        compareItem = mode == .grade ? (item ?? editor.lead ?? editor.selection.sorted().first) : nil
        editor.player.sendCompare(mode: mode?.rawValue, item: compareItem)
    }

    /// Ends a comparison with what it compared, as on the Mac: a grade at each edit and with another clip,
    /// stabilization when nothing is stabilized any more.
    func endCompare(_ mode: CompareMode, editor: Editor) {
        if compareMode == mode { setCompare(nil, editor: editor) }
    }

    // MARK: Workspaces

    func openColourScopes() {
        guard !showScopes else { return }
        showScopes = true
        scopesFromColour = true
    }

    func closeColourScopes() { if scopesFromColour { showScopes = false } }

    func clearZoom() { setZoom(nil) }

    func setZoom(_ zoom: Double?) {
        self.zoom = zoom
        pan = .zero
    }

    func name(ofZoom zoom: Double) -> String { "\(Int((zoom * 100).rounded()))%" }

    // MARK: Error recovery

    func handlePlayerError(frame: Int64?, message: String, editor: Editor) {
        endReverse()
        var state = ViewerErrorState(frame: frame, message: message)
        errorState = state
        guard let frame else { return }
        Task {
            if let info = try? await editor.ask("viewer.error_info", ["frame": .int(frame), "detail": .string(message)]) {
                state.failedClipID = info["failed_clip"]["id"].string
                state.failedClipName = info["failed_clip"]["name"].string
                state.staleModel = info["stale_stabilization"]["model"].string
                if errorState?.message == message { errorState = state }
            }
        }
    }

    func retryPreview(_ editor: Editor) {
        let target = errorState?.frame ?? editor.player.frame
        errorState = nil
        Task {
            // Without this the renderer can answer with the graphics and paths it kept, and fail in the same way.
            _ = try? await editor.ask("viewer.redraw")
            editor.player.seek(target)
        }
    }

    func removeFailedClip(_ editor: Editor) {
        guard let id = errorState?.failedClipID else { return }
        errorState = nil
        editor.run("edit.viewer.remove_item", ["item": .string(id)])
    }

    func restabilize(_ editor: Editor) {
        let detail = errorState?.message ?? ""
        let item = editor.lead ?? editor.selection.sorted().first
        errorState = nil
        Task {
            do {
                var params: JSON = ["detail": .string(detail)]
                if let item { params["item"] = .string(item) }
                _ = try await editor.ask("viewer.restabilize", params)
                await editor.jobs.load()
                editor.notice = Editor.Notice(text: "Re-stabilizing footage…")
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    // MARK: Crop mode

    func beginCrop(editor: Editor) {
        guard let box = selectedBox(editor), box.movable else { return }
        guard let item = editor.doc.item(box.id) else { return }
        commitInlineText(editor: editor)
        cropItemID = box.id
        cropItem = item
        cropAspect = "free"
        cropBefore = box.crop
        cropCurrent = box.crop
    }

    /// After a saved edit. Crop ends when the clip changed or got locked, or Apply would overwrite the newer crop.
    /// Any other edit only took the draft off the picture.
    func checkCrop(_ editor: Editor) {
        guard let id = cropItemID else { return }
        if editor.doc.item(id) != cropItem || editor.doc.track(of: id)?.locked == true { cancelCrop(editor) }
        else if let cropDraft { editor.player.draft([cropDraft]) }
    }

    func previewCropAspect(_ aspect: String, editor: Editor) {
        guard let cropCurrent else { return }
        cropAspect = aspect
        previewCrop(["baseline": cropCurrent.json], editor)
    }

    /// `start` is the crop from before the drag, and `delta` the whole way since then in percent.
    func dragCrop(from start: PlacedBox.CropRect, edge: Int, delta: Double, editor: Editor) {
        previewCrop(["baseline": start.json, "edge": .int(Int64(edge)), "delta": .number(delta)], editor)
    }

    /// Asks the Mac for the crop. One question is open at a time, and the newest one wins.
    private func previewCrop(_ change: JSON, _ editor: Editor) {
        guard let id = cropItemID, let box = box(for: id), box.full.h > 0 else { return }
        cropNext = change.merging([
            "item": .string(id),
            "frame": .int(editor.player.frame),
            "aspect": .string(cropAspect),
            "source_ratio": .number(box.full.w / box.full.h),
        ])
        guard cropTask == nil else { return }
        cropTask = Task {
            while let next = cropNext {
                cropNext = nil
                guard let answer = try? await editor.ask("viewer.crop_preview", next), cropItemID == next["item"].string else { continue }
                cropCurrent = PlacedBox.CropRect.from(answer["crop"])
                guard !answer["op"].isNull else { continue }
                cropDraft = answer["op"]
                editor.player.draft([answer["op"]])
            }
            cropTask = nil
        }
    }

    func commitCrop(editor: Editor) {
        Task {
            // The last movement of the finger may still be on its way.
            await cropTask?.value
            guard let id = cropItemID, let crop = cropCurrent else { return }
            guard crop != cropBefore else { return cancelCrop(editor) }
            // The crop that this one replaces. The Mac refuses when it has a newer one.
            let was = box(for: id)?.crop ?? crop
            endCrop()
            editor.player.endDraft()
            editor.run("edit.viewer.crop", ["item": .string(id), "frame": .int(editor.player.frame), "crop": crop.json, "was": was.json])
            reloadBoxes(editor, force: true)
        }
    }

    func cancelCrop(_ editor: Editor) {
        guard isCropping else { return }
        endCrop()
        editor.player.endDraft()
        editor.player.draft([])
    }

    private func endCrop() {
        cropItemID = nil
        cropNext = nil
        cropCurrent = nil
        cropBefore = nil
        cropItem = nil
        cropDraft = nil
    }

    // MARK: Inline text editing

    func beginInlineEdit(box: PlacedBox, editor: Editor) {
        guard box.isText, !box.locked, !editor.macWindow.readOnly else { return }
        cancelCrop(editor)
        editor.choose(box.id)
        inlineBefore = box.valueText ?? ""
        inlineText = inlineBefore
        inlineItemID = box.id
    }

    func draftInlineText(_ editor: Editor) {
        guard let inlineItemID else { return }
        editor.player.draft(text: inlineText, of: inlineItemID)
    }

    func commitInlineText(editor: Editor) {
        guard let id = inlineItemID else { return }
        let text = inlineText
        let isEmpty = text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        guard !isEmpty, text != inlineBefore else {
            if isEmpty { editor.notice = Editor.Notice(text: "Text can't be empty. It was not changed.", isError: true) }
            return cancelInlineText(editor)
        }
        inlineItemID = nil
        editor.player.endDraft()
        Task {
            do {
                _ = try await editor.perform("edit.viewer.text", ["item": .string(id), "text": .string(text), "was": .string(inlineBefore)])
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
            reloadBoxes(editor, force: true)
        }
    }

    func cancelInlineText(_ editor: Editor) {
        inlineItemID = nil
        editor.player.endDraft()
        editor.player.draft([])
    }

    // MARK: Eyedropper

    func requestEyedropper(editor: Editor, _ onPick: @escaping (String) -> Void) {
        commitInlineText(editor: editor)
        cancelCrop(editor)
        stopShuttle(editor)
        eyedropperCallback = onPick
        eyedropperActive = true
        Task {
            eyedropperImage = await sampleStore(for: editor.link).fetchFrameImage(
                project: editor.id, frame: editor.player.frame, compare: compareMode, item: compareItem
            ) ?? editor.player.still
        }
    }

    func finishEyedropper(hex: String?) {
        let cb = eyedropperCallback
        eyedropperCallback = nil
        eyedropperActive = false
        eyedropperImage = nil
        if let hex { cb?(hex) }
    }

    // MARK: J-K-L Shuttle

    func jogForward(_ editor: Editor) {
        if reverseSpeed > 0 { return stopJogging(editor) }
        let player = editor.player
        guard player.isPlaying else {
            player.rate = 1
            if errorState == nil { player.play() }
            return
        }
        isShuttling = true
        player.shuttle(at: rates.first { $0 > player.rate + 0.01 } ?? player.rate)
    }

    func jogReverse(_ editor: Editor) {
        let player = editor.player
        if player.isPlaying, player.rate != 1 {
            player.shuttle(at: rates.last { $0 < player.rate - 0.01 } ?? player.rate)
            return
        }
        let fastest = Int(info?["reverse_most"].int ?? 1)
        let speed = reverseSpeed == 0 ? 1 : min(reverseSpeed * 2, fastest)
        stopJogging(editor)
        guard player.frame > 0 else { return }
        reverseSpeed = speed
        runBackwards(player, fps: Double(max(editor.doc.canvas.fps, 1)))
    }

    /// Stops the shuttle for good. The next play is at normal speed, also when the speed came from the menu.
    func stopJogging(_ editor: Editor) {
        stopShuttle(editor)
        editor.player.rate = 1
    }

    /// Stops in either direction. A speed that the shuttle set goes back to normal, one from the menu stays.
    func stopShuttle(_ editor: Editor) {
        endReverse()
        editor.player.pause()
        if isShuttling { editor.player.rate = 1 }
        isShuttling = false
    }

    func endReverse() {
        reverseTask?.cancel()
        reverseTask = nil
        reverseSpeed = 0
    }

    func isMoving(_ editor: Editor) -> Bool { editor.player.isPlaying || reverseSpeed > 0 }

    func togglePlay(_ editor: Editor) {
        if isMoving(editor) { return stopShuttle(editor) }
        if isShuttling { editor.player.rate = 1 }
        isShuttling = false
        // The Mac does not play over an error either.
        if errorState == nil { editor.player.play() }
    }

    private func runBackwards(_ player: Player, fps: Double) {
        let (from, since, speed) = (player.frame, Date.now, Double(reverseSpeed))
        reverseTask = Task {
            var last = from
            while last > 0 {
                try? await Task.sleep(for: .milliseconds(33))
                if Task.isCancelled { return }
                // Anything else that moves the playhead or plays takes over.
                guard player.frame == last, !player.isPlaying else { break }
                let next = max(0, from - Int64(Date.now.timeIntervalSince(since) * fps * speed))
                if next != last { player.seek(next) }
                last = next
            }
            reverseSpeed = 0
        }
    }

    // MARK: Snapshot

    func captureFrame(_ editor: Editor) {
        stopShuttle(editor)
        let frame = editor.player.frame
        Task {
            do {
                let png = try await sampleStore(for: editor.link).framePNG(project: editor.id, frame: frame, compare: compareMode, item: compareItem)
                let file = URL.temporaryDirectory.appending(path: "frame-\(frame).png")
                try png.write(to: file, options: .atomic)
                snapshotFile = file
                showSnapshotShare = true
            } catch {
                editor.notice = Editor.Notice(text: "Could not save this frame. \(error.localizedDescription)", isError: true)
            }
        }
    }
}
