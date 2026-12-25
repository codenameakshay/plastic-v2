import SwiftUI
import UniformTypeIdentifiers

struct InspectorPanel: View {
    let editor: Editor
    /// Captions opened this page, so Back already leads to the presets and words.
    var insideCaptions = false
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @State private var model = InspectorModel()
    @State private var choosesLUT = false
    @State private var showLUTImporter = false
    @State private var showMacLUTs = false
    @State private var showMedia = false
    /// The button that waits for a point in the picture.
    @State private var picking: PointRequest?

    var body: some View {
        // Not a Group: that would call onDisappear, and cancel the load, each time the content changes.
        ZStack {
            // A short drop keeps what is on screen. Edits wait in a queue until the Mac is back.
            if editor.link.phase != .online, model.data == nil {
                ContentUnavailableView("Offline", systemImage: "wifi.slash",
                                       description: Text("Reconnect to your Mac to inspect and edit clips."))
            } else if model.loading && model.data == nil {
                ProgressView("Loading inspector…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let problem = model.problem, model.data == nil {
                ContentUnavailableView {
                    Label("Couldn't load inspector", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(problem)
                } actions: {
                    Button("Try again") { model.reload(editor, force: true) }
                        .buttonStyle(.prominent)
                }
            } else if model.mode == "summary" {
                summaryView
            } else if model.data != nil {
                itemView
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .onAppear {
            if let viewer {
                model.onRequestEyedropper = { [weak viewer] cb in viewer?.requestEyedropper(editor: editor, cb) }
            }
            if let tab = editor.timeline.adjustTab ?? editor.timeline.panelPlace["adjust.tab"] { model.selectedTab = tab }
            editor.timeline.adjustTab = nil
            model.reload(editor, force: true)
        }
        .onDisappear { model.cancel() }
        .onChange(of: model.selectedTab) { _, tab in editor.timeline.panelPlace["adjust.tab"] = tab }
        .onChange(of: editor.selection) { _, _ in model.scheduleReload(editor) }
        .onChange(of: editor.lead) { _, _ in model.scheduleReload(editor) }
        .onChange(of: model.jobs(editor)) { old, now in
            for job in now where !job.isRunning && old.contains(where: { $0.id == job.id && $0.isRunning }) { finished(job) }
        }
        .onChange(of: editor.doc.revision) { _, _ in model.scheduleReload(editor) }
        .onChange(of: editor.player.isPlaying ? -1 : editor.player.frame) { _, frame in
            if frame >= 0 { model.scheduleReload(editor) }
        }
        .onChange(of: editor.player.isPlaying) { _, playing in
            if !playing { model.scheduleReload(editor) }
        }
        .fileImporter(isPresented: $showLUTImporter, allowedContentTypes: [UTType(filenameExtension: "cube") ?? .plainText]) { result in
            switch result {
            case .success(let url): model.importLUT(editor, from: url)
            case .failure(let err):
                editor.notice = Editor.Notice(text: err.localizedDescription, isError: true)
            }
        }
        .confirmationDialog("Where is the .cube file?", isPresented: $choosesLUT, titleVisibility: .visible) {
            Button("On this iPhone") { showLUTImporter = true }
            Button("On your Mac") { showMacLUTs = true }
        }
        .sheet(isPresented: $showMacLUTs) {
            MacFilePicker(editor: editor, kind: "lut") { model.importLUT(editor, macFile: $0) }
        }
        .sheet(item: $picking) { request in
            PointPickSheet(editor: editor, request: request) { point in
                await model.start(editor, request.method, request.params.merging(point))
            }
        }
        .sheet(isPresented: $showMedia) {
            NavigationStack {
                MediaPanel(editor: editor)
                    .navigationTitle("Media")
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { showMedia = false } } }
            }
        }
    }

    /// Shows how work on the Mac ended, and draws the picture again with what it found.
    private func finished(_ job: Job) {
        if job.isFailed { editor.notice = Editor.Notice(text: job.detail, isError: true) }
        else if job.isDone { editor.notice = Editor.Notice(text: job.result["message"].string ?? "\(job.title): done.") }
        model.reload(editor, force: true)
        if job.isDone, !editor.player.isPlaying {
            if let viewer { viewer.retryPreview(editor) } else { editor.player.seek(editor.player.frame) }
        }
    }

    private var summaryView: some View {
        let s = model.summary
        return ScrollView {
            VStack(spacing: 16) {
                ContentUnavailableView(
                    s["empty"].bool == true ? "No clips on the timeline" : "Select a clip",
                    systemImage: "slider.horizontal.3",
                    description: Text(s["empty"].bool == true
                                      ? "Add media or a title to edit its properties here."
                                      : "Tap a clip on the timeline to edit its properties.")
                )
                VStack(spacing: 0) {
                    summaryRow("Duration", s["duration"].string ?? "0:00.00")
                    Divider().overlay(Theme.raised)
                    summaryRow("Canvas", s["canvas"].string ?? "")
                    Divider().overlay(Theme.raised)
                    summaryRow("Frame rate", "\(s["fps"].int ?? 30) fps")
                    Divider().overlay(Theme.raised)
                    summaryRow("Tracks", "\(s["tracks"].int ?? 0)")
                    Divider().overlay(Theme.raised)
                    summaryRow("Timeline items", "\(s["items"].int ?? 0)")
                }
                .background(Theme.surface, in: .rect(cornerRadius: 12))
                Button("Add media", systemImage: "photo.on.rectangle") { showMedia = true }
                    .buttonStyle(.bordered)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("inspector.addMedia")
                runningJobs
                ForEach(model.sections, id: \.["id"]) { sectionCard($0) }
            }
            .padding(16)
        }
    }

    @ViewBuilder private var runningJobs: some View {
        ForEach(model.jobs(editor).filter(\.isRunning)) { job in
            JobRow(job: job, store: editor.jobs)
                .padding(12)
                .background(Theme.surface, in: .rect(cornerRadius: 12))
                .accessibilityIdentifier("inspector.job")
        }
    }

    private func summaryRow(_ label: String, _ value: String) -> some View {
        HStack {
            Text(label).font(.subheadline).foregroundStyle(Theme.secondary)
            Spacer()
            Text(value).font(.subheadline.monospacedDigit())
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 44)
    }

    private var itemView: some View {
        VStack(spacing: 0) {
            clipCard
            if model.tabs.count > 1 {
                tabBar
            }
            Divider().overlay(Theme.raised)
            ScrollView {
                LazyVStack(spacing: 14) {
                    runningJobs
                    elsewhere
                    ForEach(model.sections, id: \.["id"]) { sectionCard($0) }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
            }
        }
    }

    /// The way to controls for this clip that are in another panel.
    @ViewBuilder private var elsewhere: some View {
        let tab = model.activeTab?["id"].string
        if tab == "colour" {
            link("Color looks", "camera.filters", "inspector.looks") { editor.timeline.open(.effects, tab: "looks") }
        } else if tab == "caption_general", !insideCaptions {
            link("Presets and words", "captions.bubble", "inspector.captionWords") { editor.timeline.open(.captions, tab: "captions") }
        }
    }

    private func link(_ title: String, _ symbol: String, _ identifier: String, action: @escaping () -> Void) -> some View {
        Button(title, systemImage: symbol, action: action)
            .buttonStyle(.bordered)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .accessibilityIdentifier(identifier)
    }

    private var clipCard: some View {
        let c = model.card
        let count = c["selected_count"].int ?? 1
        let locked = c["locked"].bool ?? false
        let badges = c["badges"].array?.compactMap(\.string) ?? []
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text(c["kind"].string ?? "Clip")
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Theme.raised, in: .capsule)
                    .foregroundStyle(Theme.accent)
                Text(c["name"].string ?? "")
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
                Spacer(minLength: 0)
                if locked {
                    Label("Locked", systemImage: "lock.fill")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(Theme.warning)
                } else if count > 1 {
                    Text("\(count) selected")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(Theme.secondary)
                }
            }
            HStack(spacing: 14) {
                timing("In", c["start_label"].string ?? "")
                timing("Out", c["end_label"].string ?? "")
                timing("Length", c["duration_label"].string ?? "")
                Spacer(minLength: 0)
                if let viewer, let lead = editor.lead ?? editor.selection.sorted().first,
                   viewer.box(for: lead)?.hasGrade == true || viewer.hasStabilized {
                    let isStabilize = viewer.hasStabilized && viewer.box(for: lead)?.hasGrade != true
                    CompareHoldButton(
                        label: isStabilize ? "Hold: Orig" : "Hold: Before",
                        active: viewer.compareMode != nil
                    ) { holding in
                        viewer.setCompare(holding ? (isStabilize ? .stabilize : .grade) : nil, item: lead, editor: editor)
                    }
                }
            }
            if let reason = c["read_only"].string {
                Label(reason, systemImage: "lock.fill").font(.caption).foregroundStyle(Theme.warning)
            }
            if !badges.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(badges, id: \.self) { badge in
                            Text(badge)
                                .font(.caption2)
                                .foregroundStyle(Theme.secondary)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(Theme.raised, in: .capsule)
                        }
                    }
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(Theme.surface)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("inspector.card")
    }

    private func timing(_ label: String, _ value: String) -> some View {
        HStack(spacing: 4) {
            Text(label).font(.caption2).foregroundStyle(Theme.tertiary)
            Text(value).font(.caption.monospacedDigit()).foregroundStyle(Theme.secondary)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.7)
    }

    private var tabBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(model.tabs, id: \.self) { tab in
                    let id = tab["id"].string ?? ""
                    let title = tab["title"].string ?? id
                    let active = id == (model.activeTab?["id"].string ?? "")
                    Button {
                        withAnimation(.easeOut(duration: 0.15)) { model.selectedTab = id }
                    } label: {
                        Text(title)
                            .font(.subheadline.weight(active ? .semibold : .regular))
                            .foregroundStyle(active ? Theme.ink : Theme.secondary)
                            .padding(.horizontal, 14)
                            .frame(minHeight: 36)
                            .background(active ? Theme.accent : Theme.surface, in: .capsule)
                    }
                    .buttonStyle(.plain)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("inspector.tab.\(id)")
                    .accessibilityAddTraits(active ? .isSelected : [])
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 4)
        }
        .background(Theme.page)
    }

    private func sectionCard(_ section: JSON) -> some View {
        let title = section["title"].string ?? ""
        let controls = section["controls"].array ?? []
        return VStack(alignment: .leading, spacing: 8) {
            Text(title.uppercased())
                .font(.caption.weight(.semibold))
                .tracking(0.6)
                .foregroundStyle(Theme.secondary)
            VStack(spacing: 10) {
                // The clip is part of the identity, so nothing typed or dragged for one clip stays for the next.
                ForEach(controls, id: \.["id"]) { control in
                    controlView(control).id("\(model.clip).\(control["id"].string ?? "")")
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
    }

    @ViewBuilder
    private func controlView(_ control: JSON) -> some View {
        let id = control["id"].string ?? ""
        let kind = control["kind"].string ?? ""
        switch kind {
        case "number":
            InspectorNumberRow(editor: editor, model: model, control: control)
        case "toggle":
            InspectorToggleRow(editor: editor, model: model, control: control)
        case "choice":
            InspectorChoiceRow(editor: editor, model: model, control: control)
        case "color":
            InspectorColorRow(editor: editor, model: model, control: control)
        case "font":
            InspectorFontRow(editor: editor, model: model, control: control)
        case "action":
            if id != "scopes_open" || viewer != nil {
                InspectorActionRow(control: control, busy: control["job"].string != nil && model.jobs(editor).contains(where: \.isRunning)) {
                    act(id, control)
                }
            }
        case "readout":
            InspectorReadoutRow(control: control)
        case "multiline":
            InspectorMultilineRow(editor: editor, model: model, control: control)
        case "anchor":
            InspectorAnchorGrid(editor: editor, model: model, control: control)
        case "wheels":
            ColorWheelsView(editor: editor, model: model, control: control)
        case "curves":
            CurvesView(editor: editor, model: model, control: control)
        case "transition":
            TransitionView(editor: editor, model: model, control: control)
        case "speed":
            SpeedView(editor: editor, model: model, control: control)
        case "motion_presets":
            MotionPresetsView(editor: editor, model: model, control: control)
        case "title_animation":
            TitleAnimationView(editor: editor, model: model, control: control)
        case "match_look":
            MatchLookRow(editor: editor, model: model, control: control)
        case "reframe":
            ReframeView(editor: editor, model: model, control: control)
        case "reference_presets":
            ReferencePresetsRow(editor: editor, model: model, control: control)
        case "stabilize_report":
            StabilizeReportView(control: control)
        case "keyframes":
            KeyframesView(editor: editor, model: model, control: control)
        case "shader_point":
            ShaderPointView(editor: editor, model: model, control: control)
        case "shader_source", "graphic_source":
            CodeSourceView(editor: editor, model: model, control: control)
        case "template_params":
            TemplateParamsView(editor: editor, model: model, control: control)
        case "graphic_assets":
            GraphicAssetsView(editor: editor, model: model, control: control)
        default:
            EmptyView()
        }
    }

    private func act(_ id: String, _ control: JSON) {
        if let method = control["job"].string {
            if control["pick"].isNull { Task { await model.start(editor, method, control["params"]) } }
            else { picking = PointRequest(method: method, params: control["params"], label: control["label"].string ?? "", shown: control["pick"]) }
            return
        }
        let name = control["label"].string ?? id
        switch id {
        case "lut_import": choosesLUT = true
        case "grade_copy": model.copyGrade(editor)
        case "scopes_open": viewer?.showScopes = true
        case "graphic_new":
            model.selectedTab = "source"
            editor.run("edit.graphic_new", ["frame": .int(editor.player.frame)], done: "Graphic added.")
        // The clips that these two change can be out of sight, so the answer says what happened.
        case "stabilize_apply_all":
            model.sendNow(editor, control: id, value: true, name: name) {
                $0["changed"].bool == false ? "Every clip of this media already has these settings." : "Stabilization applied to every clip of this media."
            }
        case "caption_style_all":
            model.sendNow(editor, control: id, value: true, name: name) {
                $0["changed"].bool == false ? "All captions already match this style." : "Applied this style to the other captions."
            }
        default: model.sendNow(editor, control: id, value: true, name: name)
        }
    }
}
