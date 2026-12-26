import SwiftUI

/// Dispatcher for all timeline modal sheets.
struct TimelineSheetHost: View {
    let sheet: TimelineStore.Sheet
    let editor: Editor
    let store: TimelineStore
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                switch sheet {
                case .clipActions(let itemId):
                    ClipActionsSheet(itemId: itemId, editor: editor, store: store)
                case .track(let trackId):
                    TrackSheet(trackId: trackId, editor: editor, store: store)
                case .marker(let markerId):
                    MarkerSheet(markerId: markerId, editor: editor, store: store)
                case .replace(let itemId):
                    ReplaceClipSheet(itemId: itemId, editor: editor, store: store)
                case .speed(let itemId):
                    SpeedFreezeSheet(itemId: itemId, editor: editor, store: store)
                case .audio(let itemId):
                    AudioClipSheet(itemId: itemId, editor: editor, store: store)
                case .transitions:
                    TransitionsSheet(editor: editor, store: store)
                case .titles:
                    TitlesPresetSheet(editor: editor, store: store)
                case .timecode:
                    TimecodeSheet(editor: editor, store: store)
                case .keyframe(let key):
                    KeyframeSheet(key: key, editor: editor, store: store)
                }
            }
            // At half height a sheet is glass, and the timeline would show through the text.
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .preferredColorScheme(.dark)
    }
}

// MARK: Clip Actions Sheet

struct ClipActionsSheet: View {
    let itemId: String
    let editor: Editor
    let store: TimelineStore
    @State private var info: JSON = [:]
    @State private var saving: Item?
    @Environment(\.dismiss) private var dismiss

    private var item: Item? { editor.doc.item(itemId) }
    private var track: Track? { editor.doc.track(of: itemId) }
    /// The whole selection when this clip is part of it.
    private var targets: [String] { store.targets(editor, itemId) }

    /// "Mute clip", or "Mute 3 clips" when the action takes the selection.
    private func named(_ action: String) -> String { targets.count > 1 ? "\(action) \(targets.count) clips" : "\(action) clip" }

    var body: some View {
        List {
            if let item, let track {
                Section {
                    HStack {
                        Image(systemName: Theme.symbol(item.kind)).foregroundStyle(Color(uiColor: Theme.clip(item.kind)))
                        VStack(alignment: .leading) {
                            Text(item.title).font(.headline)
                            Text("\(track.name) · \(timecode(item.start / max(editor.doc.canvas.frame, 1), fps: editor.doc.canvas.fps)) · \(String(format: "%.2fs", Flicks.seconds(item.duration)))")
                                .font(.caption).foregroundStyle(Theme.tertiary)
                            let effects = (info["effects"].array ?? []).compactMap(\.string)
                            if !effects.isEmpty {
                                Text(effects.joined(separator: ", ")).font(.caption).foregroundStyle(Theme.secondary)
                            }
                        }
                    }
                    if track.locked {
                        Button("Unlock track", systemImage: "lock.open") {
                            store.run(editor, "edit.timeline.track_set", ["track": .string(track.id), "locked": .bool(false)], label: "Unlock track")
                        }
                    }
                }

                // Colour labels
                if !store.labels.isEmpty, !track.locked {
                    Section("Label colour") {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 12) {
                                Button {
                                    store.run(editor, "edit.timeline.label", ["item": .string(itemId), "label_color": nil], label: "Clear label")
                                } label: {
                                    Image(systemName: "slash.circle").font(.title2).foregroundStyle(Theme.secondary)
                                        .frame(width: 44, height: 44)
                                }
                                .accessibilityLabel("No label colour")

                                ForEach(store.labels) { label in
                                    Button {
                                        store.run(editor, "edit.timeline.label", ["item": .string(itemId), "label_color": .string(label.id)], label: "Label \(label.id)")
                                    } label: {
                                        Circle().fill(label.color)
                                            .frame(width: 30, height: 30)
                                            .overlay {
                                                if item.colorLabel == label.id {
                                                    Circle().strokeBorder(.white, lineWidth: 2.5)
                                                }
                                            }
                                            .frame(width: 44, height: 44)
                                    }
                                    .accessibilityLabel(label.id.capitalized)
                                }
                            }
                        }
                    }
                }

                if !track.locked {
                    Section("Edit") {
                        Button("Split at playhead", systemImage: "square.split.2x1") {
                            store.split(editor, items: [itemId])
                            dismiss()
                        }
                        if (info["markers_inside"].int ?? 0) > 0 {
                            Button("Split at markers", systemImage: "flag.and.flag.filled.crossed") {
                                store.run(editor, "edit.timeline.split_markers", ["item": .string(itemId)], label: "Split at markers")
                                dismiss()
                            }
                        }
                        if store.canCloseGaps, Magnet.isMain(itemId, in: editor.doc) {
                            Button("Move earlier", systemImage: "arrow.left.to.line.compact") { store.step(editor, item: itemId, later: false) }
                                .disabled(!Magnet.step(itemId, later: false, in: editor.doc).possible)
                                .accessibilityIdentifier("clip.earlier")
                            Button("Move later", systemImage: "arrow.right.to.line.compact") { store.step(editor, item: itemId, later: true) }
                                .disabled(!Magnet.step(itemId, later: true, in: editor.doc).possible)
                                .accessibilityIdentifier("clip.later")
                        }
                        Button("Trim start to playhead", systemImage: "arrow.right.to.line") {
                            store.trimToPlayhead(editor, item: itemId, start: true)
                            dismiss()
                        }
                        Button("Trim end to playhead", systemImage: "arrow.left.to.line") {
                            store.trimToPlayhead(editor, item: itemId, start: false)
                            dismiss()
                        }
                        if TimelineStore.cutToMove(itemId, in: editor.doc, playhead: editor.playhead) != nil {
                            Button("Move cut to playhead", systemImage: "arrow.left.arrow.right") {
                                store.moveCutToPlayhead(editor, item: itemId)
                                dismiss()
                            }
                            .accessibilityIdentifier("clip.move_cut")
                        }
                        Button("\(named("Nudge")) left 1 frame", systemImage: "chevron.left") { store.nudge(editor, items: targets, by: -1) }
                            .accessibilityIdentifier("clip.nudge_left")
                        Button("\(named("Nudge")) right 1 frame", systemImage: "chevron.right") { store.nudge(editor, items: targets, by: 1) }
                            .accessibilityIdentifier("clip.nudge_right")
                        Button("Add keyframe at playhead", systemImage: "diamond.fill") { store.addKeyframe(editor, item: itemId) }
                        Button(item.hidden ? "Show clip" : "Hide clip", systemImage: item.hidden ? "eye" : "eye.slash") {
                            store.run(editor, "edit.timeline.clip_hide", ["item": .string(itemId), "hidden": .bool(!item.hidden)], label: item.hidden ? "Show clip" : "Hide clip")
                            dismiss()
                        }
                    }

                    Section("Clipboard") {
                        Button("Copy", systemImage: "doc.on.doc") { store.copySelection(editor, items: [itemId]); dismiss() }
                        Button("Cut", systemImage: "scissors") { store.cutSelection(editor, items: [itemId]); dismiss() }
                        Button("Duplicate", systemImage: "plus.square.on.square") { store.duplicateSelection(editor, items: [itemId]); dismiss() }
                        if store.clipboardCount > 0 {
                            Button("Paste at playhead", systemImage: "doc.on.clipboard") { store.pasteAtPlayhead(editor); dismiss() }
                        }
                        if store.canPasteEffects {
                            Button("Paste effects on \(targets.count > 1 ? "\(targets.count) clips" : "clip")", systemImage: "wand.and.stars") {
                                store.pasteEffects(editor, items: targets)
                                dismiss()
                            }
                        }
                    }

                    if info["has_audio"].bool == true || item.hasAudio {
                        Section("Audio") {
                            let willMute = info["mute_intent"].bool ?? !item.isMuted
                            Button(named(willMute ? "Mute" : "Unmute"), systemImage: willMute ? "speaker.slash" : "speaker.wave.2") {
                                store.mute(editor, items: targets)
                                dismiss()
                            }
                            if info["can_detach"].bool == true {
                                Button(targets.count > 1 ? "Detach audio of \(targets.count) clips" : "Detach audio", systemImage: "waveform.path.badge.minus") {
                                    store.detachAudio(editor, items: targets)
                                    dismiss()
                                }
                            }
                            Button(targets.count > 1 ? "Remove silences from \(targets.count) clips" : "Remove silences", systemImage: "waveform.badge.minus") {
                                store.removeSilences(editor, items: targets)
                                dismiss()
                            }
                            Button("Volume, fades & cleanup…", systemImage: "slider.horizontal.3") {
                                store.activeSheet = .audio(itemId)
                            }
                        }
                    }

                    Section("Clip media") {
                        if info["can_freeze"].bool == true || item.kind == .video || item.kind == .audio {
                            Button("Speed & freeze frame…", systemImage: "speedometer") {
                                store.activeSheet = .speed(itemId)
                            }
                        }
                        if info["can_replace"].bool == true {
                            Button("Replace clip…", systemImage: "arrow.triangle.2.circlepath") {
                                store.activeSheet = .replace(itemId)
                            }
                        }
                        if info["can_download"].bool == true {
                            Button("Download clip…", systemImage: "arrow.down.circle") { saving = item }
                        }
                    }

                    Section {
                        Button("Delete clip", systemImage: "trash", role: .destructive) {
                            store.delete(editor, items: [itemId])
                            dismiss()
                        }
                        Button("Ripple delete (all tracks)", systemImage: "trash.slash", role: .destructive) {
                            store.rippleDelete(editor, items: [itemId])
                            dismiss()
                        }
                    } footer: {
                        Text("Ripple delete cuts this clip's time range out of every track.")
                    }
                }
            } else {
                Text("This clip is no longer on the timeline.").foregroundStyle(Theme.tertiary)
            }
        }
        .sheet(item: $saving) { ClipSaveSheet(editor: editor, item: $0) }
        .navigationTitle(item?.title ?? "Clip")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: editor.doc.revision) {
            if let reply = try? await editor.ask("timeline.clip_info", ["item": .string(itemId), "items": .array(targets.map(JSON.string))]) { info = reply }
        }
    }
}

// MARK: Track Sheet

struct TrackSheet: View {
    let trackId: String
    let editor: Editor
    let store: TimelineStore
    @State private var name = ""
    @State private var confirmDelete = false
    @Environment(\.dismiss) private var dismiss

    private var trackIndex: Int? { editor.doc.tracks.firstIndex { $0.id == trackId } }
    private var track: Track? { trackIndex.map { editor.doc.tracks[$0] } }

    var body: some View {
        List {
            if let track, let index = trackIndex {
                Section("Name") {
                    TextField("Track name", text: $name)
                        .submitLabel(.done)
                        .onSubmit { saveName() }
                    Button("Rename track") { saveName() }
                        .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || name == track.name)
                }

                Section("State") {
                    toggle("Muted", systemImage: "speaker.slash", isOn: track.muted) {
                        store.run(editor, "edit.timeline.track_set", ["track": .string(trackId), "muted": .bool(!track.muted)], label: "Toggle mute")
                    }
                    toggle("Solo", systemImage: "s.circle", isOn: track.solo) {
                        store.run(editor, "edit.timeline.track_set", ["track": .string(trackId), "solo": .bool(!track.solo)], label: "Toggle solo")
                    }
                    toggle("Locked", systemImage: "lock", isOn: track.locked) {
                        store.run(editor, "edit.timeline.track_set", ["track": .string(trackId), "locked": .bool(!track.locked)], label: "Toggle lock")
                    }
                    toggle("Visible", systemImage: "eye", isOn: track.visible) {
                        store.run(editor, "edit.timeline.track_set", ["track": .string(trackId), "visible": .bool(!track.visible)], label: "Toggle visibility")
                    }
                }

                Section("Order") {
                    Button("Move track up", systemImage: "arrow.up") {
                        store.run(editor, "edit.timeline.track_set", ["track": .string(trackId), "index": .int(Int64(index - 1))], label: "Move track up")
                    }
                    .disabled(index == 0)
                    Button("Move track down", systemImage: "arrow.down") {
                        store.run(editor, "edit.timeline.track_set", ["track": .string(trackId), "index": .int(Int64(index + 1))], label: "Move track down")
                    }
                    .disabled(index >= editor.doc.tracks.count - 1)
                }

                if !track.locked {
                    Section {
                        Button("Delete track…", systemImage: "trash", role: .destructive) {
                            confirmDelete = true
                        }
                    } footer: {
                        Text("\(track.items.count) \(track.items.count == 1 ? "clip" : "clips") will be removed. Media stays in the library.")
                    }
                }
            }
        }
        .navigationTitle(track?.name ?? "Track")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { name = track?.name ?? "" }
        .confirmationDialog("Delete track?", isPresented: $confirmDelete, titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                store.run(editor, "edit.timeline.track_delete", ["track": .string(trackId)], label: "Delete track")
                dismiss()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("This removes the track and its clips. You can undo.")
        }
    }

    private func toggle(_ title: String, systemImage: String, isOn: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                Label(title, systemImage: systemImage)
                Spacer()
                Image(systemName: isOn ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(isOn ? Theme.accent : Theme.tertiary)
            }
        }
    }

    private func saveName() {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        store.run(editor, "edit.timeline.track_set", ["track": .string(trackId), "name": .string(trimmed)], label: "Rename track")
    }
}

// MARK: Marker Sheet

struct MarkerSheet: View {
    let markerId: String
    let editor: Editor
    let store: TimelineStore
    @State private var name = ""
    @Environment(\.dismiss) private var dismiss

    private var marker: JSON? { editor.doc.markers.first { $0["id"].string == markerId } }

    var body: some View {
        List {
            if let marker {
                let frame = editor.doc.canvas.frameNumber(at: marker["at"].int ?? 0)
                Section("Marker") {
                    TextField("Name", text: $name)
                        .submitLabel(.done)
                        .onSubmit(saveName)
                    Button("Save name") { saveName() }
                        .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    Button("Jump to marker", systemImage: "arrow.right.circle") {
                        editor.player.seek(frame)
                        dismiss()
                    }
                    Button("Move to playhead", systemImage: "scope") {
                        store.run(editor, "edit.timeline.marker_update", ["id": .string(markerId), "at": .int(editor.playhead)], label: "Move marker")
                    }
                }
                Section {
                    Button("Delete marker", systemImage: "trash", role: .destructive) {
                        store.run(editor, "edit.timeline.marker_delete", ["id": .string(markerId)], label: "Delete marker")
                        dismiss()
                    }
                }
                Section {
                    Text("Position: \(timecode(frame, fps: editor.doc.canvas.fps))")
                        .font(.footnote).foregroundStyle(Theme.tertiary)
                }
            }
        }
        .navigationTitle("Marker")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { name = marker?["name"].string ?? "" }
    }

    private func saveName() {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        store.run(editor, "edit.timeline.marker_update", ["id": .string(markerId), "name": .string(trimmed)], label: "Rename marker")
    }
}

// MARK: Speed & Freeze Sheet

struct SpeedFreezeSheet: View {
    let itemId: String
    let editor: Editor
    let store: TimelineStore
    @State private var rate = 1.0
    @State private var holdSecs = 1.0
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        List {
            Section("Speed") {
                WideSlider(name: "Speed", unit: "×", value: $rate, range: store.speedRange)
                HStack(spacing: 6) {
                    ForEach(store.speedPresets, id: \.self) { preset in
                        Button(String(format: "%g×", preset)) {
                            rate = preset
                            applyRate(preset)
                        }
                        .buttonStyle(.quiet)
                        .font(.caption)
                    }
                }
                Button("Apply speed") { applyRate(rate) }
            }

            if !store.speedRamps.isEmpty {
                Section("Speed ramps") {
                    ForEach(store.speedRamps) { ramp in
                        Button(ramp.label) {
                            store.run(editor, "edit.timeline.clip_speed", ["item": .string(itemId), "ramp": .int(Int64(ramp.index))], label: ramp.label)
                            dismiss()
                        }
                    }
                }
            }

            Section("Freeze frame at playhead") {
                WideSlider(name: "Hold", unit: "s", value: $holdSecs, range: store.freezeRange)
                Button("Freeze frame here", systemImage: "snowflake") {
                    store.run(editor, "edit.timeline.clip_freeze", [
                        "item": .string(itemId),
                        "at": .int(editor.playhead),
                        "hold_secs": .number(holdSecs),
                    ], label: "Freeze frame")
                    dismiss()
                }
            }
        }
        .navigationTitle("Speed & freeze")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            if let item = editor.doc.item(itemId) { rate = item.rate }
        }
    }

    private func applyRate(_ value: Double) {
        store.run(editor, "edit.timeline.clip_speed", ["item": .string(itemId), "rate": .number(value)], label: "Clip speed")
    }
}

/// A slider over a range too wide for equal steps: each doubling takes the same distance.
private struct WideSlider: View {
    let name: String
    let unit: String
    @Binding var value: Double
    let range: ClosedRange<Double>

    private var position: Binding<Double> {
        let low = max(range.lowerBound, 0.001)
        let high = max(range.upperBound, low + 0.001)
        return Binding(
            get: { log2(min(max(value.isFinite ? value : low, low), high)) },
            set: { value = min(max((exp2($0) * 20).rounded() / 20, low), high) }
        )
    }

    var body: some View {
        let low = max(range.lowerBound, 0.001)
        let high = max(range.upperBound, low + 0.001)
        let shown = String(format: "%.2f", value) + unit
        HStack {
            Text(name)
            Slider(value: position, in: log2(low)...log2(high))
                .accessibilityLabel(name)
                .accessibilityValue(shown)
            Text(shown).font(.callout.monospacedDigit()).frame(width: 60, alignment: .trailing)
        }
    }
}

// MARK: Audio Clip Sheet (Volume, Fades, Cleanup)

struct AudioClipSheet: View {
    let itemId: String
    let editor: Editor
    let store: TimelineStore
    @State private var volume = 100.0
    @State private var editingVolume = false
    @State private var fadeInSecs = 0.0
    @State private var fadeOutSecs = 0.0
    @Environment(\.dismiss) private var dismiss

    private var item: Item? { editor.doc.item(itemId) }
    private var duration: Double { Flicks.seconds(item?.duration ?? 0) }

    var body: some View {
        List {
            Section("Volume") {
                HStack {
                    Slider(value: $volume, in: 0...max(1, store.maxVolume), step: 1) { editing in
                        editingVolume = editing
                        if !editing {
                            editor.player.endDraft()
                            store.run(editor, "edit.timeline.volume", ["item": .string(itemId), "volume": .number(volume)], label: "Volume")
                        }
                    }
                    .onChange(of: volume) { _, next in
                        guard editingVolume, let item else { return }
                        let field = item.kind == .video ? "audio" : "gain"
                        editor.player.draft([["op": "patch", "item": .string(itemId), "set": [field: ["volume": .int(Int64(next.rounded()))]]]])
                    }
                    Text("\(Int(volume.rounded()))%").font(.callout.monospacedDigit()).frame(width: 48, alignment: .trailing)
                }
            }

            Section("Fades") {
                fade("Fade in", $fadeInSecs, room: duration - fadeOutSecs, incoming: true)
                fade("Fade out", $fadeOutSecs, room: duration - fadeInSecs, incoming: false)
            }

            Section("Cleanup") {
                Button("Remove silences", systemImage: "waveform.badge.minus") {
                    store.removeSilences(editor, items: store.targets(editor, itemId))
                    dismiss()
                }
                Button("Clean voice", systemImage: "mic.badge.plus") {
                    store.startJob(editor, "sound.clean_voice", ["item": .string(itemId)], "Cleaning voice…")
                    dismiss()
                }
                Button("Remove background music", systemImage: "music.note.slash") {
                    store.startJob(editor, "sound.remove_music", ["item": .string(itemId)], "Removing background music…")
                    dismiss()
                }
                Button("Split vocals from music", systemImage: "waveform.and.magnifyingglass") {
                    store.startJob(editor, "sound.split_vocals", ["item": .string(itemId)], "Splitting vocals…")
                    dismiss()
                }
            }

            let running = editor.jobs.jobs.filter { $0.kind == "sound" && $0.isRunning }
            if !running.isEmpty {
                Section("Running jobs") { ForEach(running) { JobRow(job: $0, store: editor.jobs) } }
            }
        }
        .navigationTitle("Audio")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear(perform: read)
        .onChange(of: editor.doc.revision) { read() }
        .onDisappear {
            if editingVolume {
                editingVolume = false
                editor.player.endDraft()
                editor.player.draft([])
            }
        }
    }

    private func read() {
        guard let item else { return }
        volume = item.volume
        fadeInSecs = Flicks.seconds(item.fadeIn)
        fadeOutSecs = Flicks.seconds(item.fadeOut)
    }

    /// The two fades share the clip, so one can take all the room. A slider needs a range even then.
    private func fade(_ name: String, _ value: Binding<Double>, room: Double, incoming: Bool) -> some View {
        VStack(alignment: .leading) {
            Text(String(format: "%@: %.2fs", name, value.wrappedValue)).font(.caption).foregroundStyle(Theme.secondary)
            Slider(value: value, in: 0...max(room, 0.001)) { editing in
                if !editing {
                    store.run(editor, "edit.timeline.fade", ["item": .string(itemId), "incoming": .bool(incoming), "flicks": .int(Flicks.from(seconds: value.wrappedValue))], label: name)
                }
            }
            .disabled(room < 0.01)
            .accessibilityLabel(name)
            .accessibilityValue(String(format: "%.2f seconds", value.wrappedValue))
            .accessibilityIdentifier(incoming ? "clip.fade_in" : "clip.fade_out")
        }
    }
}

// MARK: Transitions Sheet

struct TransitionsSheet: View {
    let editor: Editor
    let store: TimelineStore
    /// The Mac's own settings for the transition at this cut.
    @State private var model = InspectorModel()
    @State private var cut: JSON?

    private var hasTransition: Bool { cut?["has_transition"].bool == true }

    /// The settings of the edge that is at the playhead.
    private var settings: JSON? {
        guard hasTransition, let focus = cut?["focus"].string, editor.lead == focus, let item = editor.doc.item(focus) else { return nil }
        let edge = abs(item.start - editor.playhead) <= abs(item.end - editor.playhead) ? "in" : "out"
        for tab in model.tabs {
            for section in tab["sections"].array ?? [] {
                for control in section["controls"].array ?? [] where control["kind"].string == "transition" && control["edge"].string == edge { return control }
            }
        }
        return nil
    }

    var body: some View {
        Group {
            if hasTransition {
                ScrollView {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Transition at the playhead")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(Theme.secondary)
                        if let settings {
                            TransitionView(editor: editor, model: model, control: settings)
                                .padding(14)
                                .background(Theme.surface, in: .rect(cornerRadius: 12))
                        } else {
                            ProgressView().frame(maxWidth: .infinity, minHeight: 80)
                        }
                    }
                    .padding(14)
                }
                .background(Theme.page)
            } else {
                List {
                    Section {
                        Button("Add default dissolve at playhead", systemImage: "sparkles") { store.addTransition(editor, then: refresh) }
                            .accessibilityIdentifier("transitions.default")
                    } footer: {
                        if cut?["found"].bool == false { Text("Put the playhead on a cut between two clips.") }
                    }
                    ForEach(store.transitionGroups) { group in
                        Section(group.title) {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 110), spacing: 8)], spacing: 8) {
                                ForEach(group.items) { preset in
                                    Button { store.addTransition(editor, preset: preset, then: refresh) } label: {
                                        Text(preset.label)
                                            .font(.caption.weight(.medium))
                                            .frame(maxWidth: .infinity, minHeight: 44)
                                            .background(Theme.surface, in: .rect(cornerRadius: 8))
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                            .padding(.vertical, 4)
                        }
                    }
                }
            }
        }
        .navigationTitle("Transitions")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: "\(editor.doc.revision)|\(editor.player.isPlaying ? -1 : editor.player.frame)") { await load() }
        .onDisappear { model.cancel() }
    }

    private func refresh() { Task { await load() } }

    private func load() async {
        guard let reply = try? await editor.ask("timeline.cut_info", store.cut(editor)) else { return }
        cut = reply
        guard hasTransition, let focus = reply["focus"].string, editor.doc.item(focus) != nil else { return }
        // The settings work on the lead clip.
        if editor.lead != focus { editor.choose(focus) }
        model.reload(editor)
    }
}

// MARK: Titles Sheet

struct TitlesPresetSheet: View {
    let editor: Editor
    let store: TimelineStore
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        List(store.titlePresets) { preset in
            Button {
                store.addTitle(editor, preset: preset)
                dismiss()
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(preset.name).font(.headline)
                    Text(preset.text).font(.caption).foregroundStyle(Theme.tertiary)
                }
                .padding(.vertical, 4)
            }
        }
        .navigationTitle("Add title")
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: Timecode Sheet

struct TimecodeSheet: View {
    let editor: Editor
    let store: TimelineStore
    @State private var input = ""
    @State private var error: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Form {
            Section {
                TextField("00:01:02:15, a frame, or +10 / -10", text: $input)
                    .font(.body.monospacedDigit())
                    .keyboardType(.numbersAndPunctuation)
                    .accessibilityIdentifier("timecode.field")
                    .submitLabel(.go)
                    .onSubmit(jump)
                if let error { Text(error).font(.caption).foregroundStyle(Theme.error) }
            } footer: {
                Text("Enter a time as the clock shows it, such as 00:01:02:15 for 15 frames after 1:02. 1:02.15 is the same. A plain number is a frame. +15 and -30 move by frames.")
            }
            Button("Go to frame") { jump() }
                .disabled(input.trimmingCharacters(in: .whitespaces).isEmpty)
        }
        .onAppear { input = timecode(editor.player.frame, fps: editor.doc.canvas.fps) }
        .navigationTitle("Go to timecode")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func jump() {
        Task {
            do {
                let reply = try await editor.ask("timeline.timecode", [
                    "text": .string(input),
                    "current": .int(editor.player.frame),
                ])
                if let frame = reply["frame"].int {
                    editor.player.seek(frame)
                    dismiss()
                }
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

// MARK: Keyframe Sheet

struct KeyframeSheet: View {
    let opened: SelectedKey
    let editor: Editor
    let store: TimelineStore
    @Environment(\.dismiss) private var dismiss

    init(key: SelectedKey, editor: Editor, store: TimelineStore) {
        opened = key
        self.editor = editor
        self.store = store
    }

    /// The key moves while the sheet is open, so its time comes from the timeline.
    private var key: SelectedKey { store.key(in: editor.doc) ?? opened }
    private var name: String { store.keyLabels[key.property] ?? key.property }
    private var item: Item? { editor.doc.item(key.itemId) }
    private var lane: JSON? { item?.keyframeLanes.first { $0["property"].string == key.property } }

    var body: some View {
        List {
            Section("\(item?.title ?? "Clip") · \(name)") {
                if let item, let value = (lane?["keyframes"].array ?? []).first(where: { $0["time"].int == key.time })?["value"].double {
                    LabeledContent("Value", value: value.formatted(.number.precision(.fractionLength(0...3)).grouping(.never)))
                        .accessibilityIdentifier("key.value")
                    LabeledContent("Time", value: timecode(editor.doc.canvas.frameNumber(at: item.start + key.time), fps: editor.doc.canvas.fps))
                        .accessibilityIdentifier("key.time")
                }
                Button("Nudge left 1 frame", systemImage: "chevron.left") { store.nudgeKey(editor, by: -1) }
                    .accessibilityIdentifier("key.nudge_left")
                Button("Nudge right 1 frame", systemImage: "chevron.right") { store.nudgeKey(editor, by: 1) }
                    .accessibilityIdentifier("key.nudge_right")
                Button("Previous key", systemImage: "backward.end") { store.stepKey(editor, item: key.itemId, property: key.property, next: false) }
                Button("Next key", systemImage: "forward.end") { store.stepKey(editor, item: key.itemId, property: key.property, next: true) }
            }
            Section("Lane curve") {
                curve("Ease in and out", "ease-in-out")
                curve("Linear", "linear")
            }
            Section("Clipboard") {
                Button("Copy lane keyframes", systemImage: "doc.on.doc") {
                    Task {
                        do {
                            let reply = try await editor.ask("timeline.keyframe_copy", ["item": .string(key.itemId), "property": .string(key.property)])
                            store.hasKeyframeClipboard = true
                            store.keyframeClipboardProperty = reply["property"].string
                            editor.notice = Editor.Notice(text: "Copied keyframes.")
                        } catch {
                            editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
                        }
                    }
                }
                if store.hasKeyframeClipboard {
                    Button("Paste keyframes at playhead", systemImage: "doc.on.clipboard") {
                        store.run(editor, "edit.timeline.key_paste", ["item": .string(key.itemId), "at": .int(editor.playhead)], label: "Paste keyframes")
                        dismiss()
                    }
                }
            }
            Section {
                Button("Delete keyframe", systemImage: "trash", role: .destructive) {
                    store.deleteKey(editor)
                    dismiss()
                }
            }
        }
        .navigationTitle("Keyframe")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { store.selectedKey = opened }
        // Keyframes copied in Adjust can be pasted here too.
        .task { await store.refreshClipboard(editor: editor) }
    }

    /// The tick shows the curve that every key of the lane has.
    private func curve(_ title: String, _ easing: String) -> some View {
        let isOn = lane.flatMap(TimelineStore.curve(of:)) == easing
        return Button {
            store.run(editor, "edit.timeline.key_ease", ["item": .string(key.itemId), "property": .string(key.property), "easing": .string(easing)], label: title)
        } label: {
            HStack {
                Text(title)
                Spacer()
                if isOn { Image(systemName: "checkmark").foregroundStyle(Theme.accent) }
            }
        }
        .accessibilityAddTraits(isOn ? .isSelected : [])
        .accessibilityIdentifier("key.curve.\(easing)")
    }
}
