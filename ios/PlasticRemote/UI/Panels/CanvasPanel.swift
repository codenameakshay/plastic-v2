import SwiftUI

/// Canvas settings, viewer controls, and layout/slot editing (`f4_layouts` & `layout_slots`).
struct CanvasPanel: View {
    let editor: Editor
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @State private var layouts: JSON?
    @State private var loadingLayouts = false
    @State private var layoutsGeneration = 0
    @State private var layoutError: String?
    @State private var selectedWindowID: String?
    @State private var customWidth = ""
    @State private var customHeight = ""
    @State private var slotPicker: SlotPickerTarget?
    @State private var zoomPercentText = ""
    @State private var easeText = ""
    @State private var startText = ""
    @State private var endText = ""
    @State private var preview: LayoutPreview?

    private struct LayoutPreview {
        let id: String
        let label: String
        /// What it was made from. When that changes, the preview is out of date.
        let source: String
        var image: UIImage?
        var problem: String?
    }

    private var previewSource: String { "\(editor.doc.revision)|\(editor.player.frame)" }

    private struct SlotPickerTarget: Identifiable {
        let layoutID: String
        let index: Int
        var id: String { "\(layoutID):\(index)" }
    }

    var body: some View {
        ScrollViewReader { proxy in
            List {
                canvasSection
                viewerSection
                layoutsSection
            }
            // Media opens this panel at the slots of the layout that it added.
            .onChange(of: windows.isEmpty, initial: true) { _, none in
                guard !none, editor.timeline.adjustTab == "slots" else { return }
                editor.timeline.adjustTab = nil
                proxy.scrollTo("canvas.window", anchor: .top)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .onAppear {
            syncCustomSize()
            viewer?.loadInfo(editor)
            loadLayouts()
        }
        .onChange(of: editor.doc.revision) { _, _ in
            syncCustomSize()
            loadLayouts()
        }
        // Reads the frame only while a preview is open, so playing does not draw this list again and again.
        .onChange(of: preview == nil ? "" : previewSource) { old, _ in if !old.isEmpty { preview = nil } }
        .onChange(of: editor.selection) { _, _ in
            if let lead = editor.lead, windows.contains(where: { $0["id"].string == lead }) {
                selectedWindowID = lead
                syncWindowFields()
            }
        }
        .sheet(item: $slotPicker) { target in
            SlotPicker(editor: editor, layoutID: target.layoutID, slotIndex: target.index) {
                loadLayouts()
            }
        }
    }

    // MARK: Canvas aspect, size, fps

    private var canvasSection: some View {
        Section("Canvas") {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    let current = viewer?.info?["canvas"]["aspect"].string
                    ForEach(viewer?.aspectPresets ?? [], id: \.label) { preset in
                        let active = current == preset.label
                        Button(preset.label) {
                            editor.run("edit.viewer.canvas", ["aspect": .string(preset.label)])
                        }
                        .font(.subheadline.weight(active ? .semibold : .regular))
                        .foregroundStyle(active ? Theme.ink : Theme.text)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 44)
                        .background(active ? Theme.accent : Theme.raised, in: Capsule())
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("canvas.aspect.\(preset.label)")
                    }
                }
                .padding(.vertical, 4)
            }
            .listRowBackground(Theme.surface)

            HStack(spacing: 10) {
                TextField("Width", text: $customWidth)
                    .keyboardType(.numberPad)
                    .textFieldStyle(.field)
                    .accessibilityIdentifier("canvas.width")
                Text("×").foregroundStyle(Theme.tertiary)
                TextField("Height", text: $customHeight)
                    .keyboardType(.numberPad)
                    .textFieldStyle(.field)
                    .accessibilityIdentifier("canvas.height")
                Button("Set") { applyCustomSize() }
                    .buttonStyle(.prominent)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("canvas.size.apply")
            }
            .listRowBackground(Theme.surface)

            let now = Int(editor.doc.canvas.fps)
            // A project can have a rate that the list does not hold, and the picker needs a row for it.
            let fpsOptions = Set((viewer?.fpsOptions ?? []) + [now]).sorted()
            Picker("Frame rate", selection: Binding(
                get: { now },
                set: { next in
                    editor.run("edit.viewer.canvas", ["fps": .int(Int64(next))])
                }
            )) {
                ForEach(fpsOptions, id: \.self) { fps in
                    Text("\(fps) fps").tag(fps)
                }
            }
            .frame(minHeight: 44)
            .listRowBackground(Theme.surface)
            .accessibilityIdentifier("canvas.fps")

            Text("Background is black on this version of Plastic.")
                .font(.caption)
                .foregroundStyle(Theme.tertiary)
                .listRowBackground(Theme.surface)
        }
        .disabled(editor.macWindow.readOnly)
    }

    // MARK: Viewer overlays, quality, compare, snapshot

    private var viewerSection: some View {
        Section("Viewer") {
            if let viewer {
                Toggle("Safe areas & guides", isOn: Binding(
                    get: { viewer.showGuides },
                    set: { viewer.showGuides = $0 }
                ))
                .frame(minHeight: 44)
                .accessibilityIdentifier("canvas.guides")

                Toggle("Live scopes", isOn: Binding(
                    get: { viewer.showScopes },
                    set: { viewer.showScopes = $0 }
                ))
                .frame(minHeight: 44)
                .accessibilityIdentifier("canvas.scopes")

                Picker("Preview quality", selection: Binding(
                    get: { viewer.quality },
                    set: { viewer.setQuality($0, editor: editor) }
                )) {
                    ForEach(viewer.qualityOptions, id: \.percent) { opt in
                        Text(opt.label).tag(opt.percent)
                    }
                }
                .frame(minHeight: 44)
                .accessibilityIdentifier("canvas.quality")

                Picker("Zoom", selection: Binding(
                    get: { viewer.zoom ?? -1 },
                    set: { next in
                        viewer.setZoom(next < 0 ? nil : next)
                    }
                )) {
                    Text("Fit").tag(-1.0)
                    ForEach(viewer.zooms, id: \.self) { zoom in Text(viewer.name(ofZoom: zoom)).tag(zoom) }
                    if let zoom = viewer.zoom, !viewer.zooms.contains(zoom) { Text(viewer.name(ofZoom: zoom)).tag(zoom) }
                }
                .frame(minHeight: 44)
                .accessibilityIdentifier("canvas.zoom")

                if viewer.hasStabilized {
                    Toggle("Compare unstabilized", isOn: Binding(
                        get: { viewer.compareMode == .stabilize },
                        set: { on in viewer.setCompare(on ? .stabilize : nil, editor: editor) }
                    ))
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("canvas.compareStabilize")
                }

                if let lead = editor.lead ?? editor.selection.sorted().first,
                   viewer.box(for: lead)?.hasGrade == true {
                    Toggle("Compare ungraded clip", isOn: Binding(
                        get: { viewer.compareMode == .grade },
                        set: { on in viewer.setCompare(on ? .grade : nil, item: lead, editor: editor) }
                    ))
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("canvas.compareGrade")
                }

                Button("Save current frame", systemImage: "camera") {
                    viewer.captureFrame(editor)
                }
                .frame(minHeight: 44)
                .accessibilityIdentifier("canvas.snapshot")
            }
        }
        .listRowBackground(Theme.surface)
    }

    // MARK: Layouts & slots

    private var windows: [JSON] { layouts?["windows"].array ?? [] }
    private var presets: [JSON] { layouts?["presets"].array ?? [] }
    private var videoTracks: [JSON] { layouts?["tracks"].array ?? [] }

    private var activeWindow: JSON? {
        if let selectedWindowID, let found = windows.first(where: { $0["id"].string == selectedWindowID }) { return found }
        if let lead = editor.lead, let found = windows.first(where: { $0["id"].string == lead }) { return found }
        return windows.first
    }

    private var layoutsSection: some View {
        Section("Layouts & camera motion") {
            if loadingLayouts && layouts == nil {
                ProgressView()
                    .listRowBackground(Theme.surface)
            } else if let layoutError {
                Text(layoutError).font(.footnote).foregroundStyle(Theme.error)
                    .listRowBackground(Theme.surface)
            }

            if !windows.isEmpty {
                Picker("Layout window", selection: Binding(
                    get: { activeWindow?["id"].string ?? "" },
                    set: { id in
                        selectedWindowID = id
                        editor.selection = [id]
                        syncWindowFields()
                        // A layout card changes the window at the playhead, so go to the one that was picked.
                        if let start = activeWindow?["start"].int, let end = activeWindow?["end"].int, !(start..<max(end, start + 1)).contains(editor.playhead) {
                            let frame = max(editor.doc.canvas.frame, 1)
                            editor.player.seek((start + frame - 1) / frame)
                        }
                    }
                )) {
                    ForEach(windows, id: \.self) { win in
                        let name = win["name"].string ?? "Layout"
                        let start = Flicks.seconds(win["start"].int ?? 0)
                        Text("\(name) · \(String(format: "%.1fs", start))").tag(win["id"].string ?? "")
                    }
                }
                .frame(minHeight: 44)
                .id("canvas.window")
                .listRowBackground(Theme.surface)

                if let win = activeWindow {
                    activeWindowControls(win)
                }
            }

            if let preview { layoutPreview(preview) }

            Button {
                applyLayoutPreset("dynamic-zoom")
            } label: {
                HStack(spacing: 12) {
                    layoutThumb("dynamic-zoom")
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Dynamic Zoom").font(.subheadline.weight(.semibold))
                        Text("Smooth camera push over the clip").font(.caption).foregroundStyle(Theme.tertiary)
                    }
                    Spacer()
                    Image(systemName: "plus.circle").foregroundStyle(Theme.accent)
                }
                .frame(minHeight: 52)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .listRowBackground(Theme.surface)
            .accessibilityIdentifier("canvas.layout.dynamicZoom")
            .swipeActions { Button("Preview", systemImage: "eye") { showPreview("dynamic-zoom", "Dynamic Zoom") }.tint(Theme.accent) }
            .contextMenu { Button("Preview", systemImage: "eye") { showPreview("dynamic-zoom", "Dynamic Zoom") } }

            LazyVGrid(columns: [GridItem(.adaptive(minimum: 98), spacing: 10)], spacing: 10) {
                ForEach(Array(presets.enumerated()), id: \.offset) { _, preset in
                    let id = preset["id"].string ?? ""
                    let label = preset["label"].string ?? id
                    let slotCount = preset["slots"].array?.count ?? 0
                    Button {
                        applyLayoutPreset(id)
                    } label: {
                        VStack(spacing: 5) {
                            layoutThumb(id)
                            Text(label).font(.caption2.weight(.medium)).lineLimit(1).foregroundStyle(Theme.text)
                            Text("\(slotCount) slots").font(.caption2).foregroundStyle(Theme.tertiary)
                        }
                        .padding(6)
                        .background(Theme.raised, in: RoundedRectangle(cornerRadius: 10))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("canvas.layout.\(id)")
                    .overlay(alignment: .topTrailing) {
                        Button("Preview \(label)", systemImage: "eye") { showPreview(id, label) }
                            .labelStyle(.iconOnly)
                            .font(.caption)
                            .foregroundStyle(Theme.text)
                            .frame(width: 44, height: 44)
                            .contentShape(.rect)
                            .buttonStyle(.plain)
                            .shadow(color: .black, radius: 2)
                            .accessibilityIdentifier("canvas.layout.\(id).preview")
                    }
                }
            }
            .padding(.vertical, 4)
            .listRowBackground(Theme.surface)
        }
        .disabled(editor.macWindow.readOnly)
    }

    private func layoutPreview(_ preview: LayoutPreview) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Preview · \(preview.label)").font(.subheadline.weight(.semibold))
                Spacer()
                Button("Close", systemImage: "xmark") { self.preview = nil }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
                    .accessibilityIdentifier("canvas.layoutPreview.close")
            }
            if let image = preview.image {
                Image(uiImage: image).resizable().scaledToFit().frame(maxWidth: .infinity, maxHeight: 200)
                    .accessibilityLabel("Your picture in \(preview.label)")
            } else if let problem = preview.problem {
                Text(problem).font(.footnote).foregroundStyle(Theme.error)
            } else {
                ProgressView("Rendering preview…").frame(maxWidth: .infinity, minHeight: 100)
            }
            Button("Use \(preview.label)") { applyLayoutPreset(preview.id) }
                .buttonStyle(.prominent)
                .disabled(preview.image == nil)
                .accessibilityIdentifier("canvas.layoutPreview.use")
        }
        .buttonStyle(.borderless) // Otherwise a tap on the row runs every button in it.
        .listRowBackground(Theme.surface)
    }

    private func showPreview(_ id: String, _ label: String) {
        guard let store = viewer?.sampleStore(for: editor.link) else { return }
        let source = previewSource
        preview = LayoutPreview(id: id, label: label, source: source)
        Task {
            var next = LayoutPreview(id: id, label: label, source: source)
            do { next.image = try await store.layoutPreview(project: editor.id, preset: id, frame: editor.player.frame) }
            catch { next.problem = error.localizedDescription }
            if preview?.id == id, preview?.source == source { preview = next }
        }
    }

    @ViewBuilder
    private func activeWindowControls(_ win: JSON) -> some View {
        let wid = win["id"].string ?? ""
        let locked = win["locked"].bool ?? false
        if win["kind"].string == "switch",
           let presetID = win["preset"].string,
           let preset = presets.first(where: { $0["id"].string == presetID }),
           let slotRects = preset["slots"].array {
            let bindings = win["slots"].array ?? []
            ForEach(0..<slotRects.count, id: \.self) { idx in
                let boundTrack = bindings.first(where: { $0["slotIndex"].int == Int64(idx) })?["trackId"].string
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("Slot \(idx + 1)").font(.subheadline.weight(.semibold))
                        Spacer()
                        Button("Fill from library") {
                            slotPicker = SlotPickerTarget(layoutID: wid, index: idx)
                        }
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Theme.accent)
                        .buttonStyle(.borderless)
                        .disabled(locked)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("canvas.slot.\(idx).fill")
                    }
                    Picker("Track", selection: Binding(
                        get: { boundTrack ?? "" },
                        set: { next in
                            editor.run("edit.viewer.layout_slot", [
                                "item": .string(wid),
                                "index": .int(Int64(idx)),
                                "track": next.isEmpty ? .null : .string(next),
                            ]) { _ in loadLayouts() }
                        }
                    )) {
                        Text("None").tag("")
                        ForEach(videoTracks, id: \.self) { track in
                            Text(track["name"].string ?? "").tag(track["id"].string ?? "")
                        }
                    }
                    .disabled(locked)
                    .frame(minHeight: 40)
                    .accessibilityIdentifier("canvas.slot.\(idx).track")
                }
                .listRowBackground(Theme.surface)
            }
        }

        HStack(spacing: 10) {
            fieldBox("Start (s)", text: $startText) { commitLayoutField(wid, field: "start", value: startText) }
            fieldBox("End (s)", text: $endText) { commitLayoutField(wid, field: "end", value: endText) }
        }
        .disabled(locked)
        .listRowBackground(Theme.surface)

        if win["kind"].string == "zoom" {
            HStack(spacing: 10) {
                fieldBox("Zoom (%)", text: $zoomPercentText) { commitLayoutField(wid, field: "zoom", value: zoomPercentText) }
                fieldBox("Ease (s)", text: $easeText) { commitLayoutField(wid, field: "ease", value: easeText) }
            }
            .disabled(locked)
            .listRowBackground(Theme.surface)
        }
    }

    private func fieldBox(_ title: String, text: Binding<String>, onCommit: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.caption2).foregroundStyle(Theme.tertiary)
            HStack(spacing: 4) {
                TextField(title, text: text)
                    .keyboardType(.decimalPad)
                    .textFieldStyle(.field)
                    .onSubmit(onCommit)
                Button("OK", action: onCommit)
                    .font(.caption.weight(.semibold))
                    .frame(minWidth: 44, minHeight: 44)
                    .buttonStyle(.borderless)
            }
        }
    }

    @ViewBuilder
    private func layoutThumb(_ presetID: String) -> some View {
        let store = viewer?.sampleStore(for: editor.link)
        if let image = store?.layoutSample(project: editor.id, preset: presetID) {
            Image(uiImage: image)
                .resizable()
                .scaledToFill()
                .frame(width: 84, height: 48)
                .clipShape(RoundedRectangle(cornerRadius: 6))
        } else {
            RoundedRectangle(cornerRadius: 6)
                .fill(Color(hex: 0x263957))
                .frame(width: 84, height: 48)
        }
    }

    // MARK: Actions

    private func syncCustomSize() {
        customWidth = "\(Int(editor.doc.canvas.width))"
        customHeight = "\(Int(editor.doc.canvas.height))"
    }

    private func applyCustomSize() {
        guard let w = Int64(customWidth), let h = Int64(customHeight) else {
            editor.notice = Editor.Notice(text: "Enter whole numbers for width and height.", isError: true)
            return
        }
        editor.run("edit.viewer.canvas", ["width": .int(w), "height": .int(h)])
    }

    /// Changes the window at the playhead, or adds one there.
    private func applyLayoutPreset(_ id: String) {
        editor.run("edit.media.layout_apply", ["preset": .string(id), "at": .int(editor.playhead)]) { answer in
            selectedWindowID = answer["selected"].string
            preview = nil
            loadLayouts()
        }
    }

    private func commitLayoutField(_ id: String, field: String, value: String) {
        editor.run("edit.viewer.layout_field", [
            // The keyboard types a comma in many countries. The Mac reads a point.
            "item": .string(id), "field": .string(field), "value": .string(value.replacingOccurrences(of: ",", with: ".")),
        ]) { _ in loadLayouts() }
    }

    private func loadLayouts() {
        layoutsGeneration &+= 1
        let gen = layoutsGeneration
        loadingLayouts = true
        Task {
            do {
                var params: JSON = [:]
                if let lead = editor.lead { params["item"] = .string(lead) }
                let reply = try await editor.ask("viewer.layouts", params)
                guard layoutsGeneration == gen else { return }
                layouts = reply
                layoutError = nil
                if !windows.contains(where: { $0["id"].string == selectedWindowID }) {
                    let at = editor.playhead
                    selectedWindowID = windows.first { ($0["start"].int ?? 0) <= at && at < ($0["end"].int ?? 0) }?["id"].string
                }
                syncWindowFields()
            } catch {
                guard layoutsGeneration == gen else { return }
                layoutError = error.localizedDescription
            }
            if layoutsGeneration == gen { loadingLayouts = false }
        }
    }

    private func syncWindowFields() {
        guard let win = activeWindow else { return }
        // Rounded values would change the window when OK is pressed without a change.
        func text(_ value: Double) -> String { String(format: "%.8g", value) }
        startText = text(Flicks.seconds(win["start"].int ?? 0))
        endText = text(Flicks.seconds(win["end"].int ?? 0))
        if let scale = win["zoom"]["scale"].double { zoomPercentText = text(scale * 100) }
        if let ease = win["zoom"]["ease_duration"].double { easeText = text(ease) }
    }
}
