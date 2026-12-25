import SwiftUI

/// Every action of the editor in one list to search. The names are those of the Mac's command list.
struct CommandPanel: View {
    let editor: Editor
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var searching = true
    /// Runs when this panel is gone. iOS shows one sheet at a time, and some commands open another.
    @State private var next: (() -> Void)?
    @State private var tool: ProjectTool?

    private var store: TimelineStore { editor.timeline }
    private var player: Player { editor.player }

    private enum ProjectTool: String, Identifiable {
        case history, verify, macWindow, proxies, package, motion, jobs, settings
        var id: String { rawValue }
    }

    private struct Command: Identifiable {
        enum Kind { case now, opensNext, opensHere }
        let group: String
        let title: String
        let symbol: String
        let words: String
        let isOn: Bool
        let enabled: Bool
        let kind: Kind
        let run: () -> Void
        var id: String { title }
    }

    var body: some View {
        let found = commands.filter { CommandSearch.matches(query, [$0.group, $0.title, $0.words]) }
        let groups = found.reduce(into: [String]()) { if $0.last != $1.group, !$0.contains($1.group) { $0.append($1.group) } }
        List {
            ForEach(groups, id: \.self) { group in
                Section(group) {
                    ForEach(found.filter { $0.group == group }) { row($0) }
                }
                .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .overlay { if found.isEmpty { ContentUnavailableView.search(text: query) } }
        .searchable(text: $query, isPresented: $searching, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search commands")
        .onSubmit(of: .search) { if let first = found.first(where: \.enabled) { start(first) } }
        .sheet(item: $tool) { tool in
            switch tool {
            case .history: HistorySheet(editor: editor)
            case .verify: VerifySheet(editor: editor)
            case .macWindow: MacWindowSheet(editor: editor)
            case .proxies: ProxiesSheet(editor: editor)
            case .package: PackageProjectSheet(editor: editor)
            case .motion: MotionTemplatesSheet(editor: editor)
            case .jobs: JobsSheet(link: editor.link)
            case .settings: SettingsView(link: editor.link)
            }
        }
        .task {
            await store.loadMeta(editor: editor)
            await store.refreshClipboard(editor: editor)
        }
        .onDisappear {
            next?()
            next = nil
        }
    }

    private func row(_ command: Command) -> some View {
        Button { start(command) } label: {
            HStack(spacing: 12) {
                Image(systemName: command.symbol).foregroundStyle(Theme.secondary).frame(width: 26)
                Text(command.title).foregroundStyle(command.enabled ? Theme.text : Theme.tertiary)
                Spacer(minLength: 0)
                if command.isOn { Image(systemName: "checkmark").foregroundStyle(Theme.accent) }
            }
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .disabled(!command.enabled)
        .accessibilityAddTraits(command.isOn ? .isSelected : [])
        .accessibilityIdentifier("command.\(command.title.lowercased())")
    }

    private func start(_ command: Command) {
        switch command.kind {
        case .opensHere: command.run()
        case .opensNext: next = command.run; dismiss()
        case .now: command.run(); dismiss()
        }
    }

    // MARK: The list

    private var commands: [Command] {
        var list: [Command] = []
        func add(_ group: String, _ title: String, _ symbol: String, words: String = "", isOn: Bool = false, enabled: Bool = true,
                 kind: Command.Kind = .now, _ run: @escaping () -> Void) {
            list.append(Command(group: group, title: title, symbol: symbol, words: words, isOn: isOn, enabled: enabled, kind: kind, run: run))
        }
        let fps = editor.doc.canvas.fps, last = max(0, editor.doc.frames - 1)
        let chosen = !editor.selection.isEmpty, editable = !editor.macWindow.readOnly
        let lead = editor.lead.flatMap(editor.doc.item)

        let playback = "Playback"
        add(playback, player.isPlaying ? "Pause" : "Play", player.isPlaying ? "pause.fill" : "play.fill") { if let viewer { viewer.togglePlay(editor) } else { player.toggle() } }
        add(playback, "Faster playback", "forward.fill", words: "speed rate", enabled: player.rate < store.previewRates.last ?? 1) { step(1) }
        add(playback, "Slower playback", "backward.fill", words: "speed rate", enabled: player.rate > store.previewRates.first ?? 1) { step(-1) }
        add(playback, "Seek back five seconds", "gobackward.5") { player.seek(player.frame - 5 * fps) }
        add(playback, "Seek forward five seconds", "goforward.5") { player.seek(player.frame + 5 * fps) }
        add(playback, "Previous frame", "backward.frame.fill") { player.seek(player.frame - 1) }
        add(playback, "Next frame", "forward.frame.fill") { player.seek(player.frame + 1) }
        add(playback, "First frame", "arrow.left.to.line", words: "beginning start") { player.seek(0) }
        add(playback, "Last frame", "arrow.right.to.line", words: "end") { player.seek(last) }
        add(playback, "Previous edit", "backward.end.fill", words: "cut") { store.navigate(editor, kind: "prev_edit") }
        add(playback, "Next edit", "forward.end.fill", words: "cut") { store.navigate(editor, kind: "next_edit") }
        add(playback, "Go to timecode", "clock", words: "time jump", kind: .opensNext) { store.activeSheet = .timecode }
        if let viewer {
            add(playback, "Jog reverse", "backward.fill", words: "shuttle") { viewer.jogReverse(editor) }
            add(playback, "Jog forward", "forward.fill", words: "shuttle") { viewer.jogForward(editor) }
            add(playback, "Stop jogging", "stop.fill", words: "shuttle normal speed") { viewer.stopJogging(editor) }
        }
        add(playback, "Mark In", "arrow.right.to.line", isOn: player.markIn != nil) { player.setMarkIn() }
        add(playback, "Mark Out", "arrow.left.to.line", isOn: player.markOut != nil) { player.setMarkOut() }
        add(playback, "Clear In and Out", "xmark", enabled: player.range != nil) { player.clearMarks() }
        add(playback, "Play In to Out", "play.rectangle") { player.playRange() }
        add(playback, "Toggle loop", "repeat", isOn: player.loops) { player.loops.toggle() }

        let edit = "Edit"
        add(edit, "Undo", "arrow.uturn.backward", enabled: editor.canUndo && editable) { editor.undo() }
        add(edit, "Redo", "arrow.uturn.forward", enabled: editor.canRedo && editable) { editor.redo() }
        add(edit, "Copy selection", "doc.on.doc", enabled: chosen) { store.copySelection(editor) }
        add(edit, "Cut selection", "scissors", enabled: chosen && editable) { store.cutSelection(editor) }
        add(edit, "Paste", "doc.on.clipboard", enabled: store.clipboardCount > 0 && editable) { store.pasteAtPlayhead(editor) }
        add(edit, "Paste effects", "wand.and.stars", enabled: store.canPasteEffects && chosen && editable) { store.pasteEffects(editor) }
        add(edit, "Duplicate selection", "plus.square.on.square", enabled: chosen && editable) { store.duplicateSelection(editor) }
        add(edit, "Select all", "checkmark.square", words: "clips") { store.selectAll(editor) }
        add(edit, "Clear selection", "xmark.square", enabled: chosen) { editor.selection = [] }
        add(edit, "Select several clips", "checkmark.circle", words: "multi box marquee range", isOn: store.multiSelect) { store.multiSelect.toggle() }

        let timeline = "Timeline"
        add(timeline, "Split at playhead", "square.split.2x1", words: "cut blade", enabled: editable) { store.split(editor) }
        add(timeline, "Trim start to playhead", "arrow.right.to.line", enabled: chosen && editable) { store.trimToPlayhead(editor, start: true) }
        add(timeline, "Trim end to playhead", "arrow.left.to.line", enabled: chosen && editable) { store.trimToPlayhead(editor, start: false) }
        add(timeline, "Move cut to playhead", "arrow.left.arrow.right", words: "roll edit frame", enabled: chosen && editable) { store.moveCutToPlayhead(editor) }
        add(timeline, "Delete selection or gap", "trash", words: "remove clip", enabled: (chosen || store.gap(in: editor.doc) != nil) && editable) { store.delete(editor) }
        add(timeline, "Ripple delete selection", "trash.slash", words: "remove close", enabled: chosen && editable) { store.rippleDelete(editor) }
        add(timeline, "Nudge selection left", "chevron.left", words: "move frame", enabled: chosen && editable) { store.nudge(editor, by: -1) }
        add(timeline, "Nudge selection right", "chevron.right", words: "move frame", enabled: chosen && editable) { store.nudge(editor, by: 1) }
        add(timeline, "Mute selected", "speaker.slash", words: "unmute sound", enabled: !store.soundClips(editor).isEmpty && editable) { store.mute(editor) }
        add(timeline, "Remove silences", "waveform.badge.minus", words: "sound pauses", enabled: !store.soundClips(editor).isEmpty && editable) { store.removeSilences(editor) }
        add(timeline, "Add transition at playhead", "square.2.layers.3d.top.filled", words: "dissolve", enabled: editable, kind: .opensNext) {
            store.addTransition(editor) { store.activeSheet = .transitions }
        }
        add(timeline, "Transitions", "square.2.layers.3d.top.filled", words: "dissolve wipe push cut settings", kind: .opensNext) { store.activeSheet = .transitions }
        add(timeline, "Add keyframe", "diamond.fill", words: "animate", enabled: chosen && editable) { store.addKeyframe(editor) }
        add(timeline, "Toggle keyframe lanes", "diamond", isOn: !store.expandedKeyTracks.isEmpty) { store.toggleAllKeyframeLanes(editor.doc) }
        add(timeline, "Add marker", "flag.fill", enabled: editable) { store.addMarkerAtPlayhead(editor) }
        add(timeline, "Previous marker", "chevron.left", enabled: !editor.doc.markers.isEmpty) { store.navigate(editor, kind: "prev_marker") }
        add(timeline, "Next marker", "chevron.right", enabled: !editor.doc.markers.isEmpty) { store.navigate(editor, kind: "next_marker") }
        add(timeline, "Zoom in", "plus.magnifyingglass", words: "tool") { store.zoom(by: 1.5) }
        add(timeline, "Zoom out", "minus.magnifyingglass", words: "tool") { store.zoom(by: 1 / 1.5) }
        add(timeline, "Fit the whole edit", "arrow.up.left.and.arrow.down.right", words: "zoom", isOn: store.isFitted) { store.toggleFit() }
        add(timeline, "Follow the playhead", "scope", enabled: store.looking) { store.followPlayhead() }
        add(timeline, store.lanesHidden ? "Show the timeline" : "Hide the timeline", "timeline.selection", words: "toggle resize") { store.lanesHidden.toggle() }
        add(timeline, "Snapping", "arrow.right.and.line.vertical.and.arrow.left", isOn: store.snapping) { store.snapping.toggle() }
        for tool in TimelineTool.allCases {
            add(timeline, "\(tool.title) tool", tool.symbol, isOn: store.tool == tool) { store.tool = tool }
        }
        add(timeline, "Add video track", "plus.rectangle", enabled: editable) { store.run(editor, "edit.timeline.track_add", ["kind": "video"], label: "Add video track") }
        add(timeline, "Add audio track", "waveform.badge.plus", enabled: editable) { store.run(editor, "edit.timeline.track_add", ["kind": "audio"], label: "Add audio track") }

        if let lead {
            let clip = "Selected clip"
            add(clip, "Clip actions", "ellipsis.circle", words: "menu label colour hide download detach", kind: .opensNext) { store.activeSheet = .clipActions(lead.id) }
            if lead.kind == .video || lead.kind == .audio {
                add(clip, "Speed and freeze frame", "speedometer", words: "slow fast ramp", kind: .opensNext) { store.activeSheet = .speed(lead.id) }
                add(clip, "Replace clip", "arrow.triangle.2.circlepath", words: "swap media", kind: .opensNext) { store.activeSheet = .replace(lead.id) }
            }
            if lead.hasAudio {
                add(clip, "Volume and fades", "slider.horizontal.3", words: "sound clean voice", kind: .opensNext) { store.activeSheet = .audio(lead.id) }
            }
        }

        let tools = "Tools"
        add(tools, "Add title", "textformat", words: "text", enabled: editable) { store.addTitle(editor) }
        add(tools, "Colour", "camera.filters", words: "color grade adjust", kind: .opensNext) { store.open(.inspector, tab: "colour") }
        if let viewer {
            add(tools, "Colour workspace", "waveform.path.ecg", words: "color grade scopes", kind: .opensNext) { openColour(viewer) }
            // On the phone a workspace is its panel, with the scopes only where they belong.
            add(tools, "Edit workspace", "timeline.selection", words: "close panels scopes") { viewer.closeColourScopes() }
            add(tools, "Audio workspace", "waveform", words: "sound music voice", kind: .opensNext) {
                viewer.showScopes = false
                store.open(.audio)
            }
            add(tools, "Deliver workspace", "square.and.arrow.up", words: "export share render", kind: .opensNext) { store.open(.export) }
            add(tools, "Scopes", "waveform.path.ecg", words: "waveform parade vectorscope histogram", isOn: viewer.showScopes) { viewer.showScopes.toggle() }
            add(tools, "Viewer guides", "grid", words: "safe area thirds", isOn: viewer.showGuides) { viewer.showGuides.toggle() }
            add(tools, "Fit the picture", "arrow.down.right.and.arrow.up.left", words: "viewer zoom reset") { viewer.clearZoom() }
            add(tools, "Crop", "crop", enabled: chosen && editable) { viewer.beginCrop(editor: editor) }
            add(tools, "Save this frame", "camera", words: "snapshot picture still", kind: .opensNext) { viewer.captureFrame(editor) }
            add(tools, "Full screen", "arrow.up.left.and.arrow.down.right", words: "viewer", kind: .opensNext) { viewer.fullscreen = true }
        }

        let panels = "Panels"
        for panel in Panel.allCases where panel != .commands {
            add(panels, panel.title, panel.symbol, words: words(panel), kind: .opensNext) { store.open(panel) }
        }

        let project = "Project"
        add(project, "Projects", "square.grid.2x2", words: "new open project dashboard library list back", kind: .opensNext) { store.wantsProjects = true }
        add(project, "Save on Mac", "macwindow", enabled: editor.macWindow.open) { Task { await editor.saveOnMac() } }
        add(project, "Project history", "clock.arrow.circlepath", words: "versions restore", kind: .opensHere) { tool = .history }
        add(project, "Verify project", "checkmark.shield", words: "check problems", kind: .opensHere) { tool = .verify }
        add(project, "Mac window", "macwindow", words: "open keep save local changes over conflicts use saved project", kind: .opensHere) { tool = .macWindow }
        add(project, "Editing proxies", "film.stack", kind: .opensHere) { tool = .proxies }
        add(project, "Motion templates", "sparkles", words: "graphics", kind: .opensHere) { tool = .motion }
        add(project, "Portable copy", "archivebox", words: "package share", kind: .opensHere) { tool = .package }
        add(project, "Background jobs", "clock", kind: .opensHere) { tool = .jobs }
        add(project, "Settings", "gear", kind: .opensHere) { tool = .settings }
        return list
    }

    private func words(_ panel: Panel) -> String {
        switch panel {
        case .inspector: "inspector properties motion transform"
        case .media: "library import media upload append insert overwrite source viewer edit"
        case .text: "text"
        case .captions: "subtitles transcript"
        case .audio: "sound music voice"
        case .effects: "looks transitions"
        case .layout: "aspect size layout"
        case .timeline: "tracks markers"
        case .chat: "agent ask"
        case .export: "share render deliver"
        case .commands: ""
        }
    }

    private func step(_ direction: Int) {
        let rates = store.previewRates
        guard let now = rates.firstIndex(where: { abs($0 - player.rate) < 0.01 }) else { player.rate = 1; return }
        player.rate = rates[min(max(0, now + direction), rates.count - 1)]
    }

    /// Scopes and colour controls together, on the top clip at the playhead when none is selected.
    private func openColour(_ viewer: ViewerModel) {
        if editor.selection.isEmpty {
            if let top = viewer.topVideo { editor.choose(top) }
        }
        viewer.openColourScopes()
        store.open(.inspector, tab: "colour")
    }
}
