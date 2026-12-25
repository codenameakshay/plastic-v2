import SwiftUI

/// Full Timeline panel sheet: track management, markers, marks/loop/shuttle, view options, and quick inserts.
struct TimelinePanel: View {
    let editor: Editor
    @Bindable private var store: TimelineStore
    /// This panel is a sheet itself, so it shows its own sheets and not the timeline's.
    @State private var sheet: TimelineStore.Sheet?
    @State private var confirmDeleteAllMarkers = false

    init(editor: Editor) {
        self.editor = editor
        store = editor.timeline
    }

    var body: some View {
        List {
            // Transport, Marks & Shuttle
            Section("Playback & marks") {
                HStack(spacing: 10) {
                    Button("In") { editor.player.setMarkIn() }
                        .buttonStyle(.bordered)
                    Button("Out") { editor.player.setMarkOut() }
                        .buttonStyle(.bordered)
                    Button("Clear") { editor.player.clearMarks() }
                        .buttonStyle(.bordered)
                        .disabled(editor.player.range == nil)
                    Spacer()
                    Toggle("Loop", isOn: Binding(
                        get: { editor.player.loops },
                        set: { editor.player.loops = $0 }
                    ))
                    .labelsHidden()
                    Text("Loop").font(.caption)
                }
                HStack(spacing: 12) {
                    Button("−5s") { editor.player.seek(editor.player.frame - editor.doc.canvas.fps * 5) }
                    Button("−1f") { editor.player.seek(editor.player.frame - 1) }
                    Button(editor.player.isPlaying ? "Pause" : "Play") { editor.player.toggle() }
                    Button("+1f") { editor.player.seek(editor.player.frame + 1) }
                    Button("+5s") { editor.player.seek(editor.player.frame + editor.doc.canvas.fps * 5) }
                }
                .buttonStyle(.bordered)
                HStack {
                    Text("Preview speed")
                    Spacer()
                    Picker("Speed", selection: Binding(
                        get: { editor.player.rate },
                        set: { editor.player.rate = $0 }
                    )) {
                        ForEach(store.previewRates, id: \.self) { rate in
                            Text(String(format: "%g×", rate)).tag(rate)
                        }
                    }
                    .pickerStyle(.segmented)
                    .frame(maxWidth: 220)
                }
                Button("Go to timecode…", systemImage: "clock") { sheet = .timecode }
                HStack {
                    Button("Prev edit", systemImage: "backward.end") { store.navigate(editor, kind: "prev_edit") }
                    Spacer()
                    Button("Next edit", systemImage: "forward.end") { store.navigate(editor, kind: "next_edit") }
                }
                .buttonStyle(.borderless) // Otherwise a tap on the row runs every button in it.
                HStack {
                    Button("Beginning", systemImage: "arrow.left.to.line") { editor.player.seek(0) }
                    Spacer()
                    Button("End", systemImage: "arrow.right.to.line") { editor.player.seek(max(0, editor.doc.frames - 1)) }
                }
                .buttonStyle(.borderless) // Otherwise a tap on the row runs every button in it.
            }

            // Selection & Clipboard
            Section("Selection & clipboard") {
                Button("Select all clips", systemImage: "checkmark.square") { store.selectAll(editor) }
                if !editor.selection.isEmpty {
                    Button("Copy selection", systemImage: "doc.on.doc") { store.copySelection(editor) }
                    Button("Cut selection", systemImage: "scissors") { store.cutSelection(editor) }
                    Button("Duplicate selection", systemImage: "plus.square.on.square") { store.duplicateSelection(editor) }
                    Button("Ripple delete (all tracks)", systemImage: "trash.slash", role: .destructive) { store.rippleDelete(editor) }
                }
                Button("Split at playhead", systemImage: "square.split.2x1") { store.split(editor) }
                if store.clipboardCount > 0 {
                    Button("Paste at playhead (\(store.clipboardCount))", systemImage: "doc.on.clipboard") {
                        store.pasteAtPlayhead(editor)
                    }
                    if store.canPasteEffects, !editor.selection.isEmpty {
                        Button("Paste effects", systemImage: "wand.and.stars") { store.pasteEffects(editor) }
                    }
                }
            }

            // Quick inserts
            Section("Quick insert") {
                Button("Add transition at cut…", systemImage: "square.2.layers.3d.top.filled") { sheet = .transitions }
                Button("Add title at playhead…", systemImage: "textformat") { sheet = .titles }
            }

            // Tracks
            Section("Tracks") {
                Picker("Track height", selection: $store.trackSize) {
                    ForEach(TimelineTrackSize.allCases) { size in
                        Text(size.shortLabel).tag(size)
                    }
                }
                .pickerStyle(.segmented)

                ForEach(Array(editor.doc.tracks.enumerated()), id: \.element.id) { index, track in
                    Button {
                        sheet = .track(track.id)
                    } label: {
                        HStack {
                            Image(systemName: track.symbol)
                                .foregroundStyle(Theme.secondary)
                            VStack(alignment: .leading) {
                                Text(track.name).foregroundStyle(Theme.text)
                                Text("\(track.items.count) \(track.items.count == 1 ? "clip" : "clips")")
                                    .font(.caption2).foregroundStyle(Theme.tertiary)
                            }
                            Spacer()
                            if track.solo { statePill("S", Theme.warning) }
                            if track.locked { statePill("L", Theme.error) }
                            if track.muted { statePill("M", Theme.accent) }
                            if !track.visible { Image(systemName: "eye.slash").font(.caption).foregroundStyle(Theme.tertiary) }
                            Text("#\(index + 1)").font(.caption2.monospacedDigit()).foregroundStyle(Theme.tertiary)
                        }
                    }
                }

                HStack {
                    Button("Add video track", systemImage: "plus.rectangle") {
                        store.run(editor, "edit.timeline.track_add", ["kind": "video"], label: "Add video track")
                    }
                    Spacer()
                    Button("Add audio track", systemImage: "waveform.badge.plus") {
                        store.run(editor, "edit.timeline.track_add", ["kind": "audio"], label: "Add audio track")
                    }
                }
                .buttonStyle(.borderless) // Otherwise a tap on the row runs every button in it.
            }

            // Markers
            Section("Markers") {
                Button("Add marker at playhead", systemImage: "flag.fill") { store.addMarkerAtPlayhead(editor) }
                HStack {
                    Button("Prev marker", systemImage: "backward.end") { store.navigate(editor, kind: "prev_marker") }
                    Spacer()
                    Button("Next marker", systemImage: "forward.end") { store.navigate(editor, kind: "next_marker") }
                }
                .buttonStyle(.borderless) // Otherwise a tap on the row runs every button in it.
                ForEach(Array(editor.doc.markers.enumerated()), id: \.offset) { _, marker in
                    let id = marker["id"].string ?? ""
                    let name = marker["name"].string ?? "Marker"
                    let frame = editor.doc.canvas.frameNumber(at: marker["at"].int ?? 0)
                    Button {
                        sheet = .marker(id)
                    } label: {
                        HStack {
                            Image(systemName: "flag.fill").foregroundStyle(Theme.warning)
                            Text(name).foregroundStyle(Theme.text)
                            Spacer()
                            Text(timecode(frame, fps: editor.doc.canvas.fps))
                                .font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
                        }
                    }
                    .swipeActions {
                        Button("Jump") { editor.player.seek(frame) }.tint(Theme.accent)
                        Button("Delete", role: .destructive) {
                            store.run(editor, "edit.timeline.marker_delete", ["id": .string(id)], label: "Delete marker")
                        }
                    }
                }
                if editor.doc.markers.count >= 2 {
                    Button("Delete all markers…", role: .destructive) { confirmDeleteAllMarkers = true }
                }
            }
        }
        .sheet(item: $sheet) { sheet in
            TimelineSheetHost(sheet: sheet, editor: editor, store: store)
                .presentationDetents([.medium, .large])
        }
        .confirmationDialog("Delete all markers?", isPresented: $confirmDeleteAllMarkers, titleVisibility: .visible) {
            Button("Delete all", role: .destructive) {
                store.run(editor, "edit.timeline.marker_delete_all", [:], label: "Delete all markers")
            }
            Button("Cancel", role: .cancel) {}
        }
        .task {
            await store.loadMeta(editor: editor)
            await store.refreshClipboard(editor: editor)
        }
    }

    private func statePill(_ letter: String, _ color: Color) -> some View {
        Text(letter)
            .font(.system(size: 9, weight: .bold))
            .foregroundStyle(Theme.ink)
            .frame(width: 16, height: 16)
            .background(color, in: .rect(cornerRadius: 4))
    }
}
