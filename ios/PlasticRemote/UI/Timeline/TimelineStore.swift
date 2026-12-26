import Foundation
import Observation
import SwiftUI
import UIKit

enum TimelineTool: String, CaseIterable, Identifiable {
    case select, blade, ripple, roll, slip, hand

    var id: String { rawValue }

    var title: String {
        switch self {
        case .select: "Select"
        case .blade: "Blade"
        case .ripple: "Ripple"
        case .roll: "Roll"
        case .slip: "Slip"
        case .hand: "Hand"
        }
    }

    var symbol: String {
        switch self {
        case .select: "cursorarrow"
        case .blade: "scissors"
        case .ripple: "arrow.left.and.line.vertical.and.arrow.right"
        case .roll: "arrow.left.arrow.right"
        case .slip: "rectangle.leftthird.inset.filled"
        case .hand: "hand.draw"
        }
    }
}

struct SelectedGap: Equatable {
    let trackId: String
    let start: Int64
    let end: Int64
}

struct SelectedKey: Equatable {
    let itemId: String
    let property: String
    let time: Int64
}

struct LabelChoice: Identifiable, Equatable {
    let id: String
    let hex: UInt32
    var color: Color { Color(hex: hex) }
    var uiColor: UIColor { UIColor(hex: hex) }
}

struct TransitionChoice: Identifiable, Equatable {
    let id: String
    let label: String
}

struct TransitionGroup: Identifiable, Equatable {
    let title: String
    let items: [TransitionChoice]
    var id: String { title }
}

struct TitlePresetChoice: Identifiable, Equatable {
    let index: Int
    let name: String
    let text: String
    var id: Int { index }
}

struct SpeedRampChoice: Identifiable, Equatable {
    let index: Int
    let id: String
    let label: String
}

/// Shared state for the timeline surface, toolbar, selection tools and sheets.
@Observable
final class TimelineStore {
    /// Whether the main video stays in one piece. It stays as the user left it.
    var closesGaps = UserDefaults.standard.object(forKey: "timeline.closesGaps") as? Bool ?? true {
        didSet { UserDefaults.standard.set(closesGaps, forKey: "timeline.closesGaps") }
    }
    /// Whether this Mac supports the "Close gaps" methods. Older Macs omit it from `timeline.meta`.
    private(set) var macClosesGaps = true
    var canCloseGaps: Bool { closesGaps && macClosesGaps }
    var tool: TimelineTool = .select { didSet { if tool == .hand { looking = true } } }
    var multiSelect = false
    var snapping = true
    var trackSize: TimelineTrackSize = .medium
    var headersExpanded = false
    var expandedKeyTracks: Set<String> = []
    var selectedGap: SelectedGap?
    var selectedKey: SelectedKey?
    var zoomScale: CGFloat = 60
    /// The whole edit is on screen. The timeline works out the scale itself, and `zoomScale` waits.
    var isFitted = false
    /// The view stays where it is instead of following the playhead, so the user can look at another part.
    var looking = false
    /// A moment to bring to the middle while looking.
    private(set) var lookAt: LookAt?
    /// The scale on screen, also while the edit is fitted.
    @ObservationIgnored var shownScale: CGFloat = 60
    var showOverview = true
    /// The height of the lanes after the user dragged the handle. Nil shares the space with the picture.
    var lanesHeight: CGFloat?
    var lanesHidden = false
    /// The user chose the height, so the picture takes what is left instead of sharing.
    var isSized: Bool { lanesHidden || lanesHeight != nil }
    /// Where the lanes are on screen, to start and limit a drag of the handle.
    @ObservationIgnored var lanesFrame: CGRect = .zero
    /// A panel that something other than the tool strip wants open.
    var wantedPanel: Panel?
    /// A command wants to go back to the list of projects.
    var wantsProjects = false
    /// The tab that Adjust opens with, by the Mac's name.
    var adjustTab: String?
    /// Where the open panel is, by the name of the choice. Turning the iPhone builds the panel again, and it goes on here.
    var panelPlace: [String: String] = [:]
    /// A title whose text the user wants to type now.
    var wantedText: String?

    // Active sheets
    var activeSheet: Sheet?

    // Mac-owned rules loaded via `timeline.meta`
    var labels: [LabelChoice] = []
    var transitionGroups: [TransitionGroup] = []
    var titlePresets: [TitlePresetChoice] = []
    var speedRamps: [SpeedRampChoice] = []
    var previewRates: [Float] = [1, 1.25, 1.5, 2]
    var clipboardCount = 0
    var canPasteEffects = false
    var hasKeyframeClipboard = false
    var keyframeClipboardProperty: String?
    var loadedMeta = false
    var keyLabels: [String: String] = [:]
    var zoomRange: ClosedRange<CGFloat> = 1...1200
    var speedPresets: [Double] = []
    var speedRange: ClosedRange<Double> = 0.25...4
    var freezeRange: ClosedRange<Double> = 0.25...5
    var maxVolume = 100.0

    // What the Mac knows about clips beyond the project file.
    private(set) var missingMedia: Set<String> = []
    private(set) var pendingClips: Set<String> = []
    private(set) var effectNames: [String: [String]] = [:]
    /// Source seconds at even steps through each clip with a speed ramp.
    private(set) var ramps: [String: [Double]] = [:]

    /// The clip files that already are on this phone, by the job that made them.

    @ObservationIgnored private var keyFrames: Int64 = 0
    @ObservationIgnored private var movingKey = false

    struct LookAt: Equatable {
        let id = UUID()
        let time: Int64
    }

    enum Sheet: Identifiable, Equatable {
        case clipActions(String)
        case track(String)
        case marker(String)
        case replace(String)
        case speed(String)
        case audio(String)
        case transitions
        case titles
        case timecode
        case keyframe(SelectedKey)

        var id: String {
            switch self {
            case .clipActions(let id): "clip-\(id)"
            case .track(let id): "track-\(id)"
            case .marker(let id): "marker-\(id)"
            case .replace(let id): "replace-\(id)"
            case .speed(let id): "speed-\(id)"
            case .audio(let id): "audio-\(id)"
            case .transitions: "transitions"
            case .titles: "titles"
            case .timecode: "timecode"
            case .keyframe(let key): "key-\(key.itemId)-\(key.property)-\(key.time)"
            }
        }
    }

    func loadMeta(editor: Editor) async {
        guard !loadedMeta else { return }
        do {
            let reply = try await editor.ask("timeline.meta")
            applyMeta(reply)
            loadedMeta = true
        } catch {}
    }

    /// Asks for what the project file does not say, such as which files are gone.
    func loadReadouts(editor: Editor) async {
        guard let reply = try? await editor.ask("timeline.readouts") else { return }
        missingMedia = Set((reply["missing"].array ?? []).compactMap(\.string))
        pendingClips = Set((reply["pending"].array ?? []).compactMap(\.string))
        effectNames = (reply["effects"].object ?? [:]).mapValues { ($0.array ?? []).compactMap(\.string) }
        ramps = (reply["ramps"].object ?? [:]).mapValues { ($0.array ?? []).compactMap(\.double) }
    }

    func refreshClipboard(editor: Editor) async {
        if let cb = try? await editor.ask("timeline.clipboard") {
            applyClipboard(cb)
        }
    }

    func applyMeta(_ reply: JSON) {
        macClosesGaps = reply["close_gaps"].bool ?? false
        labels = (reply["labels"].array ?? []).compactMap { entry in
            guard let id = entry["id"].string, let hexString = entry["hex"].string else { return nil }
            let clean = hexString.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
            guard let value = UInt32(clean, radix: 16) else { return nil }
            return LabelChoice(id: id, hex: value)
        }
        transitionGroups = (reply["transition_groups"].array ?? []).compactMap { group in
            guard let title = group["title"].string else { return nil }
            let items = (group["items"].array ?? []).compactMap { item -> TransitionChoice? in
                guard let id = item["id"].string, let label = item["label"].string else { return nil }
                return TransitionChoice(id: id, label: label)
            }
            return TransitionGroup(title: title, items: items)
        }
        titlePresets = (reply["title_presets"].array ?? []).compactMap { preset in
            guard let idx = preset["index"].int, let name = preset["name"].string else { return nil }
            return TitlePresetChoice(index: Int(idx), name: name, text: preset["text"].string ?? name)
        }
        speedRamps = (reply["speed_ramps"].array ?? []).compactMap { ramp in
            guard let idx = ramp["index"].int, let id = ramp["id"].string, let label = ramp["label"].string else { return nil }
            return SpeedRampChoice(index: Int(idx), id: id, label: label)
        }
        let rates = (reply["preview_rates"].array ?? []).compactMap { $0.double.map(Float.init) }
        if !rates.isEmpty { previewRates = rates }
        keyLabels = Dictionary((reply["key_labels"].array ?? []).compactMap { entry in
            entry["id"].string.map { ($0, entry["label"].string ?? $0) }
        }, uniquingKeysWith: { first, _ in first })
        if let range = Self.range(reply["zoom"]) { zoomRange = CGFloat(range.lowerBound)...CGFloat(range.upperBound) }
        speedPresets = (reply["speed"]["presets"].array ?? []).compactMap(\.double)
        if let range = Self.range(reply["speed"]) { speedRange = range }
        if let range = Self.range(reply["freeze"]) { freezeRange = range }
        maxVolume = reply["max_volume"].double ?? maxVolume
        applyClipboard(reply["clipboard"])
    }

    private static func range(_ json: JSON) -> ClosedRange<Double>? {
        guard let low = json["min"].double, let high = json["max"].double,
              low.isFinite, high.isFinite, low > 0, low < high else { return nil }
        return low...high
    }

    private func applyClipboard(_ cb: JSON) {
        clipboardCount = Int(cb["count"].int ?? 0)
        canPasteEffects = cb["can_paste_effects"].bool ?? false
        hasKeyframeClipboard = cb["has_keyframes"].bool ?? false
        keyframeClipboardProperty = cb["keyframe_property"].string
    }

    func labelColor(named name: String?) -> UIColor? {
        guard let name else { return nil }
        return labels.first { $0.id == name }?.uiColor
    }

    /// Perform an `edit.timeline.*` action and surface any Mac error as a notice.
    func run(_ editor: Editor, _ method: String, _ params: JSON = [:], label: String? = nil, guess: [JSON] = [], onSuccess: ((JSON) -> Void)? = nil) {
        var payload = params
        if let label { payload["label"] = .string(label) }
        editor.run(method, payload, guess: guess, then: onSuccess)
    }

    // MARK: Clips

    private static func list(_ ids: [String]) -> JSON { .array(ids.map(JSON.string)) }

    /// The clips that an action on `item` means: the whole selection when the clip is part of it.
    func targets(_ editor: Editor, _ item: String? = nil) -> [String] {
        guard let item, !editor.selection.contains(item) else { return editor.selection.sorted() }
        return [item]
    }

    /// Splits the selection, or the clip under the playhead when nothing is selected.
    /// With nothing chosen the Mac splits the main video, or else the first clip under the playhead that is no caption. The phone shows the same.
    static func clipToSplit(in doc: Doc, at time: Int64) -> String? {
        func under(_ item: Item) -> Bool { item.kind != .caption && item.start < time && time < item.end }
        // The video itself, and not a title that happens to lie over it.
        let track = doc.tracks.last { $0.items.contains { under($0) && Magnet.isPicture($0) } } ?? doc.tracks.first { $0.items.contains(where: under) }
        guard let track, !track.locked else { return nil }
        return (track.items.last { under($0) && Magnet.isPicture($0) } ?? track.items.first(where: under))?.id
    }

    func split(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? targets(editor)
        let shown = ids.isEmpty ? [Self.clipToSplit(in: editor.doc, at: editor.playhead)].compactMap(\.self) : ids
        run(editor, "edit.timeline.split", ["items": Self.list(ids), "at": .int(editor.playhead)], label: "Split",
            guess: shown.map { ["op": "split", "item": .string($0), "at": .int(editor.playhead)] })
    }

    /// The cut at one end of a clip that moves to the playhead: the nearer one, if another clip touches there.
    static func cutToMove(_ item: String, in doc: Doc, playhead: Int64) -> (left: Item, right: Item)? {
        guard let place = doc.place(of: item) else { return nil }
        let items = doc.tracks[place.track].items
        let clip = items[place.item]
        guard clip.end > clip.start else { return nil }
        var pairs: [(left: Item, right: Item)] = []
        for other in items where other.id != clip.id && other.end > other.start {
            if other.end == clip.start { pairs.append((other, clip)) }
            if clip.end == other.start { pairs.append((clip, other)) }
        }
        return pairs
            .filter { playhead > $0.left.start && playhead < $0.right.end && playhead != $0.left.end }
            .min {
                let da = abs($0.left.end - playhead), db = abs($1.left.end - playhead)
                return da != db ? da < db : ($0.left.start, $0.left.id, $0.right.id) < ($1.left.start, $1.left.id, $1.right.id)
            }
    }

    /// One clip gets longer by what the other loses, so nothing after them moves.
    func moveCutToPlayhead(_ editor: Editor, item: String? = nil) {
        guard let item = item ?? editor.lead else { return need(editor) }
        guard let (left, right) = Self.cutToMove(item, in: editor.doc, playhead: editor.playhead) else {
            editor.notice = Editor.Notice(text: "Put the playhead where the cut should be, inside this clip or the one that touches it.", isError: true)
            return
        }
        run(editor, "edit.timeline.roll", ["left": .string(left.id), "right": .string(right.id), "to": .int(editor.playhead)], label: "Move cut")
    }

    /// Runs a "Close gaps" method, falling back to plain timeline edits when talking to an older Mac.
    private func runMain(_ editor: Editor, _ method: String, _ params: JSON, label: String, guess: [JSON], fallback: @escaping () -> Void) {
        var payload = params
        payload["label"] = .string(label)
        Task {
            do {
                let answer = try await editor.perform(method, payload, guess: guess)
                if let text = answer["note"].string { editor.notice = Editor.Notice(text: text) }
            } catch {
                if error.localizedDescription.contains("does not know \"\(method)\"") {
                    macClosesGaps = false
                    if let failure = editor.failure, failure.text == error.localizedDescription { editor.dismiss(failure) }
                    fallback()
                }
            }
        }
    }

    func trimToPlayhead(_ editor: Editor, item: String? = nil, start: Bool) {
        guard let item = item ?? editor.lead, let clip = editor.doc.item(item) else { return need(editor) }
        let at = editor.playhead, inside = clip.start < at && at < clip.end
        let plain: () -> Void = {
            let op: JSON = start ? ["op": "trim_start", "item": .string(item), "start": .int(at)] : ["op": "trim_end", "item": .string(item), "end": .int(at)]
            self.run(editor, "edit.timeline.trim_playhead", ["item": .string(item), "edge": start ? "start" : "end", "at": .int(at)],
                     label: start ? "Trim start" : "Trim end", guess: inside ? [op] : [])
        }
        if inside, canCloseGaps, Magnet.isMain(item, in: editor.doc) {
            return runMain(editor, "edit.timeline.main_trim", ["item": .string(item), "edge": start ? "start" : "end", "to": .int(at)],
                           label: "Trim", guess: Magnet.trim(item, start: start, to: at, in: editor.doc), fallback: plain)
        }
        plain()
    }

    /// Deletes clips, or the selected gap when no clip is chosen. The selection follows by itself, and undo brings it back.
    func delete(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? targets(editor)
        if ids.isEmpty, let gap = gap(in: editor.doc) { return close(gap, editor) }
        guard !ids.isEmpty else { return need(editor) }
        let plain: () -> Void = {
            let open = ids.filter { editor.doc.track(of: $0)?.locked == false }
            self.run(editor, "edit.timeline.delete", ["items": Self.list(ids)], label: "Delete", guess: open.map { ["op": "delete", "item": .string($0)] })
        }
        if canCloseGaps, ids.allSatisfy({ Magnet.isMain($0, in: editor.doc) }) {
            return runMain(editor, "edit.timeline.main_delete", ["items": Self.list(ids)], label: "Delete",
                           guess: Magnet.delete(ids, in: editor.doc), fallback: plain)
        }
        plain()
    }

    // MARK: The main video in one piece

    func trim(_ editor: Editor, item: String, start: Bool, to: Int64) {
        let clamped = max(0, to)
        let plain: () -> Void = {
            let op: JSON = start ? ["op": "trim_start", "item": .string(item), "start": .int(clamped)] : ["op": "trim_end", "item": .string(item), "end": .int(clamped)]
            editor.apply([op], "Trim")
        }
        runMain(editor, "edit.timeline.main_trim", ["item": .string(item), "edge": start ? "start" : "end", "to": .int(to)],
                label: "Trim", guess: Magnet.trim(item, start: start, to: to, in: editor.doc), fallback: plain)
    }

    func move(_ editor: Editor, item: String, before: String?) {
        let guess = Magnet.move(item, before: before, in: editor.doc)
        let movedStart = guess.first { $0["op"].string == "move" && $0["item"].string == item }?["start"].int
        let plain: () -> Void = {
            if let movedStart { editor.apply([["op": "move", "item": .string(item), "start": .int(movedStart)]], "Move") }
        }
        runMain(editor, "edit.timeline.main_move", ["item": .string(item), "before": before.map(JSON.string) ?? .null],
                label: "Move", guess: guess, fallback: plain)
    }

    /// Without a drag, for a thumb and for VoiceOver.
    func step(_ editor: Editor, item: String, later: Bool) {
        let place = Magnet.step(item, later: later, in: editor.doc)
        if place.possible { move(editor, item: item, before: place.before) }
    }

    func lift(_ editor: Editor, item: String) {
        run(editor, "edit.timeline.lift", ["item": .string(item)], label: "Move above the video")
    }

    func rippleDelete(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? targets(editor)
        guard !ids.isEmpty else { return need(editor) }
        run(editor, "edit.timeline.ripple_delete", ["items": Self.list(ids)], label: "Ripple delete")
    }

    func nudge(_ editor: Editor, items: [String]? = nil, by frames: Int64) {
        let ids = items ?? targets(editor)
        guard !ids.isEmpty else { return need(editor) }
        run(editor, "edit.timeline.nudge", ["items": Self.list(ids), "frames": .int(frames)], label: frames < 0 ? "Nudge left" : "Nudge right")
    }

    /// The selected clips that have sound and can change. The Mac mutes them all when one can be heard.
    func soundClips(_ editor: Editor) -> [Item] {
        editor.doc.tracks.lazy.filter { !$0.locked }.flatMap(\.items).filter { editor.selection.contains($0.id) && $0.hasAudio }
    }

    func mute(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? targets(editor)
        guard !ids.isEmpty else { return need(editor) }
        run(editor, "edit.timeline.mute_clips", ["items": Self.list(ids)], label: "Mute clips")
    }

    func detachAudio(_ editor: Editor, items: [String]) {
        run(editor, "edit.timeline.detach_audio", ["items": Self.list(items)], label: "Detach audio")
    }

    func pasteEffects(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? targets(editor)
        guard !ids.isEmpty else { return need(editor) }
        run(editor, "edit.timeline.paste_effects", ["items": Self.list(ids)], label: "Paste effects")
    }

    func removeSilences(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? targets(editor)
        guard !ids.isEmpty else { return need(editor) }
        startJob(editor, "sound.remove_silences", ["items": Self.list(ids)], "Looking for silences…")
    }

    func addKeyframe(_ editor: Editor, item: String? = nil) {
        guard let item = item ?? editor.lead else { return need(editor) }
        run(editor, "edit.timeline.key_add", ["item": .string(item), "at": .int(editor.playhead)], label: "Add keyframe")
    }

    /// The Mac's default title when no preset is given.
    func addTitle(_ editor: Editor, preset: TitlePresetChoice? = nil) {
        var params: JSON = ["at": .int(editor.playhead)]
        if let preset { params["preset_index"] = .int(Int64(preset.index)) }
        run(editor, "edit.timeline.title_add", params, label: "Add \(preset?.name ?? "title")")
    }

    /// Adds a transition at the cut near the playhead, then calls `then`. Without a preset the Mac adds its default,
    /// or finds the transition that is there already.
    func addTransition(_ editor: Editor, preset: TransitionChoice? = nil, then: @escaping () -> Void) {
        var params = cut(editor)
        if let preset { params["preset"] = .string(preset.id) }
        let chosen = editor.selection
        run(editor, "edit.timeline.transition", params, label: preset?.label ?? "Transition") { answer in
            // Not after the user chose something else.
            if editor.selection == chosen, let focus = answer["selected"].string, editor.doc.item(focus) != nil { editor.choose(focus) }
            then()
        }
    }

    /// What the Mac needs to find the cut that the user looks at.
    func cut(_ editor: Editor) -> JSON {
        ["frame": .int(editor.player.frame), "items": Self.list(editor.selection.sorted()), "zoom": .number(Double(shownScale))]
    }

    private func need(_ editor: Editor) {
        editor.notice = Editor.Notice(text: "Select a clip first.", isError: true)
    }

    func startJob(_ editor: Editor, _ method: String, _ params: JSON, _ note: String) {
        Task {
            do {
                _ = try await editor.jobs.start(method, params.merging(["project": .string(editor.id)]))
                editor.notice = Editor.Notice(text: note)
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    // MARK: Gaps

    /// The selected gap, as long as the project still has it.
    func gap(in doc: Doc) -> SelectedGap? {
        guard let gap = selectedGap, let track = doc.tracks.first(where: { $0.id == gap.trackId }),
              let now = track.gap(at: gap.start + (gap.end - gap.start) / 2), now == (gap.start, gap.end) else { return nil }
        return gap
    }

    func close(_ gap: SelectedGap, _ editor: Editor) {
        run(editor, "edit.timeline.close_gap", [
            "track": .string(gap.trackId), "at": .int(gap.start + (gap.end - gap.start) / 2), "start": .int(gap.start), "end": .int(gap.end),
        ], label: "Delete gap")
        selectedGap = nil
    }

    // MARK: Keyframes

    /// The selected keyframe, as long as the clip still has it.
    func key(in doc: Doc) -> SelectedKey? {
        guard let key = selectedKey, let lane = doc.item(key.itemId)?.keyframeLanes.first(where: { $0["property"].string == key.property }),
              (lane["keyframes"].array ?? []).contains(where: { $0["time"].int == key.time }) else { return nil }
        return key
    }

    /// The curve that all keys of a lane have, by the Mac's name, or nil when they differ. A key without its own follows the lane.
    nonisolated static func curve(of lane: JSON) -> String? {
        let curves = Set((lane["keyframes"].array ?? []).map { $0["ease"].string ?? (lane["ease_in_out"].bool == true ? "ease-in-out" : "linear") })
        return curves.count == 1 ? curves.first : nil
    }

    /// Moves the selected keyframe. Quick taps add up instead of asking for a key that has already moved.
    func nudgeKey(_ editor: Editor, by frames: Int64) {
        keyFrames += frames
        guard !movingKey else { return }
        movingKey = true
        Task {
            defer { movingKey = false; keyFrames = 0 }
            while keyFrames != 0, let key = selectedKey {
                let step = keyFrames
                keyFrames = 0
                do {
                    let answer = try await editor.perform("edit.timeline.key_move", [
                        "item": .string(key.itemId), "property": .string(key.property), "time": .int(key.time), "frames": .int(step), "label": "Move keyframe",
                    ])
                    land(key, at: answer["time"].int, editor)
                } catch {
                    editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
                    return
                }
            }
        }
    }

    /// Keeps a moved keyframe selected and shows the picture at it, as the Mac does.
    func land(_ key: SelectedKey, at time: Int64?, _ editor: Editor) {
        guard let time, let item = editor.doc.item(key.itemId) else { selectedKey = nil; return }
        selectedKey = SelectedKey(itemId: key.itemId, property: key.property, time: time)
        editor.player.seek(editor.doc.canvas.frameNumber(at: item.start + time))
    }

    func deleteKey(_ editor: Editor) {
        guard let key = key(in: editor.doc) else { return }
        run(editor, "edit.timeline.key_delete", ["item": .string(key.itemId), "property": .string(key.property), "time": .int(key.time)], label: "Delete keyframe")
        selectedKey = nil
    }

    /// Goes to the next keyframe of a lane and selects it.
    func stepKey(_ editor: Editor, item: String, property: String, next: Bool) {
        navigate(editor, kind: next ? "next_key" : "prev_key", item: item, property: property) { [self] frame in
            guard let clip = editor.doc.item(item), let lane = clip.keyframeLanes.first(where: { $0["property"].string == property }),
                  let time = (lane["keyframes"].array ?? []).compactMap({ $0["time"].int })
                      .first(where: { editor.doc.canvas.frameNumber(at: clip.start + $0) == frame }) else { return }
            selectedKey = SelectedKey(itemId: item, property: property, time: time)
        }
    }

    // MARK: Moving around

    func navigate(_ editor: Editor, kind: String, item: String? = nil, property: String? = nil, then: ((Int64) -> Void)? = nil) {
        Task {
            var params: JSON = ["kind": .string(kind), "frame": .int(editor.player.frame)]
            if let item { params["item"] = .string(item) }
            if let property { params["property"] = .string(property) }
            do {
                let reply = try await editor.ask("timeline.nav", params)
                if let target = reply["frame"].int {
                    editor.player.seek(target)
                    UISelectionFeedbackGenerator().selectionChanged()
                    then?(target)
                } else if let message = reply["message"].string {
                    editor.notice = Editor.Notice(text: message)
                }
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    func copySelection(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? editor.selection.sorted()
        guard !ids.isEmpty else { return }
        Task {
            do {
                let reply = try await editor.ask("timeline.copy", ["items": .array(ids.map(JSON.string))])
                let count = Int(reply["count"].int ?? 0)
                clipboardCount = count
                await refreshClipboard(editor: editor)
                editor.notice = Editor.Notice(text: count == 1 ? "Copied 1 clip." : "Copied \(count) clips.")
                UISelectionFeedbackGenerator().selectionChanged()
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
    }

    func cutSelection(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? editor.selection.sorted()
        guard !ids.isEmpty else { return }
        run(editor, "edit.timeline.cut", ["items": .array(ids.map(JSON.string))], label: "Cut") { _ in
            Task { await self.refreshClipboard(editor: editor) }
        }
    }

    func pasteAtPlayhead(_ editor: Editor) {
        run(editor, "edit.timeline.paste", ["at": .int(editor.playhead)], label: "Paste")
    }

    func duplicateSelection(_ editor: Editor, items: [String]? = nil) {
        let ids = items ?? editor.selection.sorted()
        guard !ids.isEmpty else { return }
        run(editor, "edit.timeline.duplicate", ["items": .array(ids.map(JSON.string))], label: "Duplicate")
    }

    func selectAll(_ editor: Editor) {
        let all = editor.doc.tracks.flatMap { $0.items.map(\.id) }
        let lead = editor.lead
        editor.selection = Set(all)
        if let first = lead ?? editor.doc.tracks.first(where: { !$0.items.isEmpty })?.items.first?.id { editor.choose(first) }
        UISelectionFeedbackGenerator().selectionChanged()
    }

    /// Adds every clip from the lead to `target`, as Shift does on the Mac.
    func selectRange(_ editor: Editor, to target: String) {
        guard let anchor = editor.lead else { return editor.choose(target) }
        editor.selection.formUnion(TimelineLayoutEngine.range(in: editor.doc, from: anchor, to: target))
        editor.choose(target)
    }

    func addMarkerAtPlayhead(_ editor: Editor) {
        run(editor, "edit.timeline.marker_add", ["at": .int(editor.playhead)], label: "Add marker") { _ in
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        }
    }

    func toggleAllKeyframeLanes(_ doc: Doc) {
        let withKeys = Set(doc.tracks.filter { track in
            track.items.contains { !$0.keyframeLanes.isEmpty }
        }.map(\.id))
        guard !withKeys.isEmpty else { return }
        if expandedKeyTracks == withKeys { expandedKeyTracks.removeAll() } else { expandedKeyTracks = withKeys }
        UISelectionFeedbackGenerator().selectionChanged()
    }

    /// Shows the whole edit, or goes back to the zoom and place before.
    func toggleFit() {
        isFitted.toggle()
        looking = isFitted || tool == .hand
        UISelectionFeedbackGenerator().selectionChanged()
    }

    func zoom(by factor: CGFloat) {
        zoomScale = min(max(shownScale * factor, zoomRange.lowerBound), zoomRange.upperBound)
        if isFitted { looking = tool == .hand }
        isFitted = false
    }

    /// Fills the view with the selection. The playhead stays where it is.
    func zoomToSelection(editor: Editor, availableWidth: CGFloat) {
        let chosen = editor.doc.tracks.flatMap(\.items).filter { editor.selection.contains($0.id) }
        guard let start = chosen.map(\.start).min(), let end = chosen.map(\.end).max(), end > start else { return need(editor) }
        let lanes = availableWidth - (headersExpanded ? TimelineSurface.expandedHeader : TimelineSurface.collapsedHeader)
        isFitted = false
        zoomScale = min(max((lanes - 40) / CGFloat(max(Flicks.seconds(end - start), 0.1)), zoomRange.lowerBound), zoomRange.upperBound)
        looking = true
        lookAt = LookAt(time: start + (end - start) / 2)
    }

    /// Lets the view follow the playhead again.
    func followPlayhead() {
        if isFitted { zoomScale = shownScale }
        isFitted = false
        looking = false
        if tool == .hand { tool = .select }
    }

    /// Opens Adjust at one of its tabs. The strip under the timeline owns the open panel.
    func open(_ panel: Panel, tab: String? = nil) {
        adjustTab = tab
        wantedPanel = panel
    }
}
