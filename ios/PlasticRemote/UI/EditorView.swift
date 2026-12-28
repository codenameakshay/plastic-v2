import Accessibility
import AVFoundation
import SwiftUI

struct EditorView: View {
    let link: MacLink
    let project: ProjectCard
    var initialChatDraft: String?

    var body: some View {
        Once {
            let editor = Editor.open(project.id, link: link)
            editor.initialChatDraft = initialChatDraft
            return (editor, ExportStore(editor: editor), ChatStore.of(editor))
        } content: { editor, exports, chat in
            EditorScreen(link: link, project: project, editor: editor, exportStore: exports, chat: chat)
        }
    }
}

private struct EditorScreen: View {
    let link: MacLink
    let project: ProjectCard
    let editor: Editor
    let exportStore: ExportStore
    let chat: ChatStore
    @Environment(\.dismiss) private var dismiss
    @State private var viewer = ViewerModel()
    @State private var panel: Panel?
    @State private var toolSheet: EditorToolSheet?
    @State private var pendingToolSheet: EditorToolSheet?
    /// How the last export ended, until the export panel opens.
    @State private var exportEnded: Job?
    /// Freezes whether a panel sits beside the picture while a modal or full screen is open above it.
    @State private var modalWide: Bool?
    /// Tracks live `beside` across `.sheet` binding closures so turning the iPhone never dismisses the open panel.
    @State private var sheetGuard = PanelSheetGuard()
    @Environment(\.verticalSizeClass) private var height

    /// An iPhone on its side: the picture is on the left, and the timeline or a panel is beside it.
    private var wide: Bool { height == .compact }
    private var modalOpen: Bool {
        viewer.fullscreen || viewer.sourceSheet != nil || viewer.showSnapshotShare || editor.timeline.activeSheet != nil || toolSheet != nil || CameraSession.shared.isOpen
    }
    private var beside: Panel? { (modalWide ?? wide) ? panel.flatMap { $0.fitsBeside ? $0 : nil } : nil }

    fileprivate enum EditorToolSheet: String, Identifiable {
        case history, verify, macWindow, proxies, package, motion, jobs, settings
        var id: String { rawValue }
    }

    var body: some View {
        let sheetShift = sheetGuard.update(beside: beside)
        VStack(spacing: 0) {
            EditorStatusBanner(editor: editor) { open(.macWindow) }
            uploadLine
            if wide { wideLayout } else { tallLayout }
        }
        // Photos and files from another app. A drop on the picture or the timeline also places them, as on the Mac.
        .dropDestination(for: PickedMediaFile.self) { files, _ in return take(files) }
        .background(Theme.page)
        .background(NoticeLayer(editor: editor, link: link))
        .navigationTitle(editor.loaded ? editor.doc.name : project.name)
        .navigationSubtitle(!editor.loaded ? "" : link.phase != .online ? "Offline" : editor.waitingEdits > 0 ? "Saving…" : "Saved")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            // The buttons of a panel beside the picture come here too, and two menus side by side look the same.
            if beside == nil { ToolbarItemGroup(placement: .topBarTrailing) {
                Button { panel = .chat } label: {
                    Image(systemName: "bubble.left.and.text.bubble.right")
                        .overlay(alignment: .topTrailing) {
                            if chat.waitsForAnswer || chat.isWorking {
                                Circle().fill(chat.waitsForAnswer ? Theme.warning : Theme.accent).frame(width: 9, height: 9).offset(x: 5, y: -3)
                            }
                        }
                }
                .accessibilityLabel(chat.waitsForAnswer ? "Chat, waiting for your answer" : chat.isWorking ? "Chat, working" : "Chat")
                .accessibilityIdentifier("toolbar.chat")
                Button { panel = .export } label: {
                    if let progress = exportStore.buttonProgress {
                        ZStack {
                            Circle().stroke(Theme.raised, lineWidth: 2)
                            Circle()
                                .trim(from: 0, to: max(0.05, progress))
                                .stroke(Theme.accent, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                                .rotationEffect(.degrees(-90))
                            Text("\(Int((progress * 100).rounded()))")
                                .font(.system(size: 8, weight: .bold).monospacedDigit())
                        }
                        .frame(width: 22, height: 22)
                    } else {
                        Image(systemName: "square.and.arrow.up")
                            .overlay(alignment: .topTrailing) {
                                if let exportEnded {
                                    Image(systemName: exportEnded.isDone ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                                        .font(.system(size: 11, weight: .bold))
                                        .foregroundStyle(exportEnded.isDone ? Theme.waveform : Theme.error)
                                        .offset(x: 6, y: -4)
                                }
                            }
                    }
                }
                .accessibilityLabel(exportLabel)
                .accessibilityIdentifier("toolbar.export")
                Menu {
                    Button("Commands…", systemImage: "magnifyingglass") { panel = .commands }
                        .accessibilityIdentifier("toolbar.commands")
                    Divider()
                    Button("Project History", systemImage: "clock.arrow.circlepath") { open(.history) }
                    Button("Verify Project", systemImage: "checkmark.shield") { open(.verify) }
                    Button("Mac Window", systemImage: "macwindow") { open(.macWindow) }
                    Divider()
                    Button("Editing Proxies", systemImage: "film.stack") { open(.proxies) }
                    Button("Motion Templates", systemImage: "sparkles") { open(.motion) }
                    Button("Portable Copy", systemImage: "archivebox") { open(.package) }
                    Divider()
                    Button("Background Jobs", systemImage: "clock") { open(.jobs) }
                    Button("Settings", systemImage: "gear") { open(.settings) }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
                .accessibilityLabel("Project tools")
                .accessibilityIdentifier("toolbar.projectTools")
            } }
        }
        .sheet(item: $toolSheet, onDismiss: releaseModalWide) { sheet in
            switch sheet {
            case .history: HistorySheet(editor: editor)
            case .verify: VerifySheet(editor: editor)
            case .macWindow: MacWindowSheet(editor: editor)
            case .proxies: ProxiesSheet(editor: editor)
            case .package: PackageProjectSheet(editor: editor)
            case .motion: MotionTemplatesSheet(editor: editor)
            case .jobs: JobsSheet(link: link)
            case .settings: SettingsView(link: link)
            }
        }
        .sheet(item: Binding(
            get: { beside == nil ? panel : nil },
            set: { if sheetGuard.acceptsDismiss(shift: sheetShift) { panel = $0 } }
        ), onDismiss: {
            if let next = pendingToolSheet {
                pendingToolSheet = nil
                toolSheet = next
            }
        }) { panel in
            page(panel)
                .modifier(EditorSheets(editor: editor, viewer: viewer, active: !viewer.fullscreen, onDismiss: releaseModalWide))
                .modifier(FullscreenCover(editor: editor, viewer: viewer, active: true, onDismiss: releaseModalWide))
                .modifier(PanelHeight(panel: panel, viewer: viewer))
                // The picture above stays live while its controls are open.
                .presentationBackgroundInteraction(.enabled(upThrough: .medium))
                .presentationContentInteraction(.scrolls)
        }
        .modifier(EditorSheets(editor: editor, viewer: viewer, active: (panel == nil || beside != nil) && !viewer.fullscreen, onDismiss: releaseModalWide))
        .modifier(FullscreenCover(editor: editor, viewer: viewer, active: panel == nil || beside != nil, onDismiss: releaseModalWide))
        .onChange(of: modalOpen) { _, open in
            if open, modalWide == nil { modalWide = wide }
        }
        // When the end of a sheet is not reported, the layout must not stay in the old form.
        .task(id: modalOpen) {
            guard !modalOpen, modalWide != nil else { return }
            try? await Task.sleep(for: .seconds(1))
            if !Task.isCancelled { releaseModalWide() }
        }
        .onAppear {
            Away.shared.registerExportEditor(editor.id)
            editor.player.onError = { [weak viewer] frame, msg in
                viewer?.handlePlayerError(frame: frame, message: msg, editor: editor)
            }
            link.listen("editor", event: { event in
                editor.take(event)
                exportStore.take(event)
            }, online: { editor.load() })
            editor.appear()
            if editor.initialChatDraft != nil {
                panel = .chat
            }
        }
        // The button shows what the agent does before the chat was opened, and pending photo exports finish on reconnect.
        .task(id: editor.loaded && link.phase == .online) {
            if editor.loaded, link.phase == .online {
                await chat.loadState()
                if exportStore.needsSync { await exportStore.sync() }
            }
        }
        .modifier(ViewerReactions(editor: editor, viewer: viewer))
        .onChange(of: editor.timeline.wantsProjects) { _, wants in if wants { dismiss() } }
        .onChange(of: exportStore.buttonProgress == nil) { _, idle in
            let last = editor.jobs.jobs.last { $0.kind == "export" && $0.project == editor.id }
            exportEnded = idle && panel != .export ? last.flatMap { $0.isDone || $0.isFailed ? $0 : nil } : nil
        }
        .task(id: editor.timeline.wantedText) {
            guard let id = editor.timeline.wantedText else { return }
            defer { if !Task.isCancelled { editor.timeline.wantedText = nil } }
            guard !editor.macWindow.readOnly else { return }
            panel = nil
            var sought = false
            let seekIfNeeded = {
                guard !sought, let item = editor.doc.item(id) else { return }
                sought = true
                if editor.playhead < item.start || editor.playhead >= item.end {
                    editor.player.seek(editor.frame(at: item.start))
                }
            }
            // The Mac needs a moment to say where the title is, and it must be on screen to be typed in.
            seekIfNeeded()
            if let box = viewer.box(for: id), box.isText {
                return viewer.beginInlineEdit(box: box, editor: editor)
            }
            for _ in 0..<30 {
                guard editor.link.phase == .online, !editor.macWindow.readOnly, panel == nil else { return }
                try? await Task.sleep(for: .milliseconds(100))
                if Task.isCancelled { return }
                seekIfNeeded()
                if let box = viewer.box(for: id), box.isText {
                    guard panel == nil, !editor.macWindow.readOnly else { return }
                    return viewer.beginInlineEdit(box: box, editor: editor)
                }
                viewer.reloadBoxes(editor, force: true)
            }
        }
        .onChange(of: editor.timeline.wantedPanel) { _, wanted in
            guard let wanted else { return }
            panel = wanted
            editor.timeline.wantedPanel = nil
        }
        .onChange(of: panel) { _, panel in
            if panel == .export { exportEnded = nil }
            // The next one opens at its beginning.
            editor.timeline.panelPlace = [:]
        }
        .onChange(of: editor.jobs.jobs.last { $0.project == editor.id && $0.isDone && MediaWork.shared.requests[$0.id] != nil }?.id) { _, id in
            if panel != .media, let job = editor.jobs.job(id) { editor.notice = Editor.Notice(text: "Done: \(job.title)") }
        }
        .onChange(of: ExportDelivery.shared.noticeEvent?.seq) { _, _ in
            if let event = ExportDelivery.shared.noticeEvent { editor.notice = event.notice }
        }
        .onChange(of: Uploads.shared.gatherWarning?.id) { _, _ in
            guard let warning = Uploads.shared.gatherWarning else { return }
            editor.notice = Editor.Notice(text: warning.message, isError: true)
            Uploads.shared.dismissGatherWarning()
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didEnterBackgroundNotification)) { _ in editor.keepCopy() }
        .onDisappear {
            Away.shared.unregisterExportEditor(editor.id)
            viewer.endReverse()
            viewer.commitInlineText(editor: editor)
            editor.close()
            link.stopListening("editor")
        }
    }
}

private extension ChatStore {
    /// A turn runs here, in the background or in the Mac window.
    var isWorking: Bool { [status, backgroundStatus, windowStatus].contains { $0?.isTurn == true } }
    var waitsForAnswer: Bool { [status, backgroundStatus, windowStatus].contains { $0?.pendingQuestion != nil } }
}

/// Keeps the picture's frames, crop, text and errors in step with the project and the playhead.
private struct ViewerReactions: ViewModifier {
    let editor: Editor
    let viewer: ViewerModel

    func body(content: Content) -> some View {
        content
            .onChange(of: editor.isCurrent) { _, current in
                if current {
                    viewer.loadInfo(editor)
                    viewer.reloadBoxes(editor, force: true)
                }
            }
            .onChange(of: editor.doc.revision) { _, _ in
                viewer.endCompare(.grade, editor: editor)
                viewer.checkCrop(editor)
                viewer.loadInfo(editor)
                viewer.reloadBoxes(editor, force: true)
            }
            .onChange(of: viewer.isMoving(editor) ? -1 : editor.player.frame) { _, frame in
                if frame >= 0 { viewer.reloadBoxes(editor) }
            }
            .onChange(of: viewer.isMoving(editor)) { _, moving in
                if moving {
                    viewer.cancelCrop(editor)
                    viewer.commitInlineText(editor: editor)
                    viewer.errorState = nil
                } else {
                    viewer.reloadBoxes(editor, force: true)
                }
            }
            // A picture came, so what went wrong before is over.
            .onChange(of: editor.player.still) {
                viewer.errorState = nil
                viewer.followDraft(editor)
            }
            .onChange(of: viewer.hasStabilized) { _, has in if !has { viewer.endCompare(.stabilize, editor: editor) } }
            .onChange(of: editor.lead) { _, lead in
                viewer.endCompare(.grade, editor: editor)
                viewer.opacityHUD = nil
                if viewer.isCropping, viewer.cropItemID != lead { viewer.cancelCrop(editor) }
                if viewer.inlineItemID != nil, viewer.inlineItemID != lead { viewer.commitInlineText(editor: editor) }
            }
    }
}

private extension EditorScreen {
    var tallLayout: some View {
        VStack(spacing: 0) {
            Viewer(editor: editor, viewer: viewer)
            pictureTools
            VStack(spacing: 0) {
                Transport(editor: editor, viewer: viewer)
                TimelineView(editor: editor)
                ToolStrip(editor: editor, panel: $panel)
            }
            .disabled(!editor.loaded)
        }
    }

    var wideLayout: some View {
        let editingPicture = viewer.isCropping || viewer.inlineItemID != nil
        return VStack(spacing: 0) {
            HStack(spacing: 0) {
                VStack(spacing: 0) {
                    Viewer(editor: editor, viewer: viewer, wide: true)
                    pictureTools
                    if !editingPicture {
                        Transport(editor: editor, viewer: viewer).disabled(!editor.loaded)
                    }
                }
                .frame(maxWidth: .infinity)
                if let beside {
                    Beside(editor: editor, title: beside.title) { panel = nil } content: { beside.view(editor).scrollContentBackground(.hidden).environment(viewer) }.id(beside).frame(maxWidth: .infinity)
                } else {
                    TimelineView(editor: editor, wide: true).disabled(!editor.loaded).frame(maxWidth: .infinity)
                }
            }
            // A panel, crop or inline text needs the whole height in landscape.
            if beside == nil, !editingPicture { ToolStrip(editor: editor, panel: $panel, wide: true).disabled(!editor.loaded) }
        }
    }

    /// An empty project shows them in the middle instead.
    @ViewBuilder var uploadLine: some View {
        if editor.loaded, editor.doc.frames > 0 { UploadQueueBar(uploads: .shared, projectID: editor.id, compact: true) }
    }

    @ViewBuilder var pictureTools: some View {
        if viewer.isCropping { CropToolbarView(editor: editor, viewer: viewer).padding(.vertical, 4) }
        if viewer.inlineItemID != nil { InlineTextBar(editor: editor, viewer: viewer) }
    }

    func page(_ panel: Panel) -> some View {
        NavigationStack {
            Group {
                if panel == .export { ExportPanel(editor: editor, store: exportStore) }
                else { panel.view(editor) }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle(panel.title).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Close", systemImage: "xmark") { self.panel = nil }.accessibilityIdentifier("panel.close")
                }
            }
        }
        .environment(viewer)
    }

    var exportLabel: String {
        if let progress = exportStore.buttonProgress { return "Export, \(Int((progress * 100).rounded())) percent" }
        return exportEnded.map { $0.isDone ? "Export, finished" : "Export, failed" } ?? "Export"
    }

    /// iOS shows one of the two sheets at a time. A panel beside the picture is not a sheet, so open directly.
    func open(_ sheet: EditorToolSheet) {
        if panel != nil, beside == nil {
            pendingToolSheet = sheet
            panel = nil
        } else {
            panel = nil
            toolSheet = sheet
        }
    }

    func releaseModalWide() {
        if !modalOpen { modalWide = nil }
    }

    func take(_ files: [PickedMediaFile]) -> Bool {
        guard editor.loaded, !editor.macWindow.readOnly, !files.isEmpty else { return false }
        let batch = files.count > 1 ? Uploads.newBatch() : nil
        for file in files {
            do {
                try Uploads.shared.enqueue(fileURL: file.url, suggestedName: file.filename, projectID: editor.id, place: true, atFlicks: editor.playhead, batch: batch)
            } catch { editor.notice = Editor.Notice(text: error.localizedDescription, isError: true) }
            try? FileManager.default.removeItem(at: file.url) // The upload has its own copy.
        }
        return true
    }
}

/// Guards the panel sheet's setter against stale portrait bindings firing when `beside` takes over on rotation.
final class PanelSheetGuard {
    private(set) var beside: Panel?
    private(set) var layoutShift = 0

    func update(beside next: Panel?) -> Int {
        if beside == nil, next != nil { layoutShift &+= 1 }
        beside = next
        return layoutShift
    }

    func acceptsDismiss(shift: Int) -> Bool {
        beside == nil && layoutShift == shift
    }
}

/// A panel beside the picture. It has no navigation stack, because one inside the editor's own closes the editor.
private struct Beside<Content: View>: View {
    let editor: Editor
    let title: String
    let close: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(title).font(.headline)
                Spacer()
                // The timeline and its own Undo are behind the panel.
                Button("Undo", systemImage: "arrow.uturn.backward") { editor.undo() }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
                    .disabled(!editor.canUndo || editor.macWindow.readOnly)
                    .accessibilityIdentifier("panel.undo")
                Button("Close", systemImage: "xmark", action: close)
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
                    .accessibilityIdentifier("panel.close")
            }
            .padding(.leading, 14)
            .modifier(DenseBar())
            content
        }
        .background(Theme.page)
        // A search field takes a fifth of the height here, so it waits behind a button.
        .searchToolbarBehavior(.minimize)
        .environment(\.isBeside, true)
    }
}

extension EnvironmentValues {
    /// This panel stands beside the picture, without a navigation stack.
    @Entry var isBeside = false
}

extension View {
    /// Opens a further page of a panel: as a step of its navigation stack, or in its place when it has none.
    func pages<Item: Identifiable & Hashable, Page: View>(_ item: Binding<Item?>, @ViewBuilder page: @escaping (Item) -> Page) -> some View {
        modifier(Pages(item: item, page: page))
    }
}

private struct Pages<Item: Identifiable & Hashable, Page: View>: ViewModifier {
    @Binding var item: Item?
    @ViewBuilder let page: (Item) -> Page
    @Environment(\.isBeside) private var isBeside

    func body(content: Content) -> some View {
        if isBeside {
            // The first page stays, so it is as it was after the way back.
            ZStack {
                content.opacity(item == nil ? 1 : 0).allowsHitTesting(item == nil).accessibilityHidden(item != nil)
                if let item {
                    VStack(alignment: .leading, spacing: 0) {
                        Button("Back", systemImage: "chevron.backward") { self.item = nil }
                            .frame(minHeight: 44).padding(.horizontal, 14).accessibilityIdentifier("panel.back")
                        page(item)
                    }
                    .background(Theme.page)
                }
            }
        } else { content.navigationDestination(item: $item, destination: page) }
    }
}

/// The height of a panel. The user drags it, and picking a colour in the picture brings a full panel down to half.
private struct PanelHeight: ViewModifier {
    let panel: Panel
    let viewer: ViewerModel
    @State private var detent: PresentationDetent

    init(panel: Panel, viewer: ViewerModel) {
        self.panel = panel
        self.viewer = viewer
        _detent = State(initialValue: panel.opening)
    }

    func body(content: Content) -> some View {
        content
            .presentationDetents(panel.detents, selection: $detent)
            .onChange(of: viewer.eyedropperActive) { _, picks in if picks, detent == .large { detent = .medium } }
    }
}

/// Sheets that a button in the editor, in a panel or in full screen opens. iOS shows a sheet only on top of what is there now,
/// so each of the three shows them while it is on top.
private struct EditorSheets: ViewModifier {
    let editor: Editor
    @Bindable var viewer: ViewerModel
    let active: Bool
    var onDismiss: () -> Void = {}

    private func only(_ flag: Binding<Bool>) -> Binding<Bool> {
        Binding(get: { active && flag.wrappedValue }, set: { if active { flag.wrappedValue = $0 } })
    }

    private func only<Item>(_ item: Binding<Item?>) -> Binding<Item?> {
        Binding(get: { active ? item.wrappedValue : nil }, set: { if active { item.wrappedValue = $0 } })
    }

    func body(content: Content) -> some View {
        content
            .sheet(item: only($viewer.sourceSheet), onDismiss: onDismiss) { item in
                SourcePlayerSheet(editor: editor, mediaID: item.id, jumpSeconds: item.jumpSeconds)
                    .environment(viewer)
                    .presentationDetents([.large, .medium])
            }
            .sheet(isPresented: only($viewer.showSnapshotShare), onDismiss: onDismiss) {
                if let file = viewer.snapshotFile { SnapshotShareSheet(file: file) }
            }
            .sheet(item: only(Bindable(editor.timeline).activeSheet), onDismiss: onDismiss) { sheet in
                TimelineSheetHost(sheet: sheet, editor: editor, store: editor.timeline)
                    .presentationDetents([.medium, .large])
            }
    }
}

/// Full screen over the editor, or over the panel that is open.
private struct FullscreenCover: ViewModifier {
    let editor: Editor
    let viewer: ViewerModel
    let active: Bool
    var onDismiss: () -> Void = {}

    func body(content: Content) -> some View {
        content.fullScreenCover(
            isPresented: Binding(get: { active && viewer.fullscreen }, set: { if active { viewer.fullscreen = $0 } }),
            onDismiss: onDismiss
        ) {
            FullscreenViewer(editor: editor, viewer: viewer)
                .modifier(EditorSheets(editor: editor, viewer: viewer, active: true, onDismiss: onDismiss))
        }
    }
}

/// The one place for messages: a window above the editor, so they also show in full screen and over every sheet.
private struct NoticeLayer: UIViewRepresentable {
    let editor: Editor
    let link: MacLink

    func makeUIView(context: Context) -> Anchor { Anchor(editor: editor, link: link) }
    func updateUIView(_ view: Anchor, context: Context) {}
    static func dismantleUIView(_ view: Anchor, coordinator: ()) { view.close() }

    /// Knows the scene, and keeps the window for as long as the editor is open.
    final class Anchor: UIView {
        private let editor: Editor
        private let link: MacLink
        private var overlay: Overlay?

        init(editor: Editor, link: MacLink) {
            self.editor = editor
            self.link = link
            super.init(frame: .zero)
            isUserInteractionEnabled = false
        }

        required init?(coder: NSCoder) { fatalError("not used") }

        // Full screen takes this view out of its window for a while. The messages must stay then.
        override func didMoveToWindow() {
            super.didMoveToWindow()
            guard overlay == nil, let scene = window?.windowScene else { return }
            let overlay = Overlay(windowScene: scene)
            let host = UIHostingController(rootView: NoticeBar(editor: editor, link: link, areas: { [weak overlay] rects in overlay?.areas = rects },
                                                                       helpClosed: { [weak self] in self?.window?.makeKey() }))
            host.view.backgroundColor = .clear
            overlay.rootViewController = host
            overlay.windowLevel = UIWindow.Level(rawValue: UIWindow.Level.normal.rawValue + 1)
            overlay.isHidden = false
            self.overlay = overlay
        }

        func close() {
            overlay?.isHidden = true
            overlay = nil
        }
    }

    final class Overlay: UIWindow {
        /// Where interactive messages sit. Every other touch goes to the screen below.
        var areas: [CGRect] = []
        /// The keyboard stays with the field below, except for the address field of the connection help.
        override var canBecomeKey: Bool { rootViewController?.presentedViewController != nil }
        override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
            if rootViewController?.presentedViewController != nil { return super.point(inside: point, with: event) }
            return areas.contains { $0.contains(point) }
        }
    }
}

private struct NoticeBar: View {
    let editor: Editor
    let link: MacLink
    /// Tells where the messages take touches.
    let areas: ([CGRect]) -> Void
    let helpClosed: () -> Void
    @State private var showLinkHelp = false
    @State private var stateArea = CGRect.zero
    @State private var cardsArea = CGRect.zero

    private var isOffline: Bool { link.phase != .online }

    private var state: String? {
        if isOffline {
            let why = link.trouble.map { "\($0.title)." }
            guard editor.waitingEdits > 0 else { return why ?? "Looking for your Mac…" }
            return "\(why ?? "Offline.") \(editor.waitingEdits == 1 ? "1 edit waits" : "\(editor.waitingEdits) edits wait") here and will be sent when your Mac is back."
        }
        // Before the project is open, the banner over the picture says it and offers Retry.
        return editor.loaded ? editor.problem : nil
    }

    private func reportAreas() {
        var rects: [CGRect] = []
        if isOffline, state != nil, stateArea != .zero { rects.append(stateArea) }
        if (editor.failure != nil || editor.message != nil), cardsArea != .zero { rects.append(cardsArea) }
        areas(rects)
    }

    var body: some View {
        VStack(spacing: 6) {
            if let state {
                if isOffline {
                    Button { showLinkHelp = true } label: {
                        HStack(spacing: 6) {
                            Text(state).font(.footnote.weight(.medium)).lineLimit(6).multilineTextAlignment(.leading)
                            Image(systemName: "chevron.right").font(.caption2.weight(.semibold)).foregroundStyle(Theme.tertiary)
                        }
                        .padding(.horizontal, 14)
                        .padding(.vertical, 9)
                        .frame(minHeight: 44)
                        .glassEffect(.regular)
                    }
                    .buttonStyle(.tap)
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
                        stateArea = $0
                        reportAreas()
                    }
                    .accessibilityHint("Shows what is wrong and how to reconnect")
                    .accessibilityIdentifier("notice.state")
                } else {
                    Text(state).font(.footnote.weight(.medium)).lineLimit(6).padding(.horizontal, 14).padding(.vertical, 9)
                        .glassEffect(.regular)
                        .allowsHitTesting(false)
                        .accessibilityIdentifier("notice.state")
                }
            }
            VStack(spacing: 6) {
                if let failure = editor.failure { FailureCard(editor: editor, notice: failure).id(failure.id) }
                if let message = editor.message { line(message) }
            }
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
                cardsArea = $0
                reportAreas()
            }
        }
        .foregroundStyle(Theme.text)
        .padding(.horizontal, 16)
        // Under the title bar, so Close and Done stay in reach.
        .padding(.top, 50)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .onChange(of: state == nil) { _, empty in if empty { stateArea = .zero; reportAreas() } }
        .onChange(of: isOffline) { _, offline in if !offline { showLinkHelp = false; stateArea = .zero; reportAreas() } }
        .onChange(of: editor.failure == nil && editor.message == nil) { _, empty in if empty { cardsArea = .zero; reportAreas() } }
        .sheet(isPresented: $showLinkHelp, onDismiss: helpClosed) { LinkSheet(link: link) }
    }

    private func line(_ notice: Editor.Notice) -> some View {
        Text(notice.text).font(.footnote.weight(.medium)).padding(.horizontal, 14).padding(.vertical, 9)
            .glassEffect(.regular)
            .onTapGesture { editor.dismiss(notice) }
            .task(id: notice.id) {
                AccessibilityNotification.Announcement(notice.text).post()
                try? await Task.sleep(for: .seconds(5))
                if !Task.isCancelled { editor.dismiss(notice) }
            }
            .accessibilityHint("Hides it")
            .accessibilityIdentifier("notice")
    }
}

/// What went wrong. It stays until it is tapped away, and a long text scrolls.
private struct FailureCard: View {
    let editor: Editor
    let notice: Editor.Notice
    @State private var height: CGFloat = 18

    /// The locked track that refused the edit.
    private var locked: Track? { notice.unlock.flatMap { id in editor.doc.tracks.first { $0.id == id && $0.locked } } }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top, spacing: 0) {
                ScrollView {
                    Text(notice.text)
                        .font(.footnote.weight(.medium))
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
                        .accessibilityIdentifier("notice")
                }
                .frame(height: min(height, 180))
                .scrollBounceBehavior(.basedOnSize)
                .padding(.vertical, 13)
                Button("Dismiss", systemImage: "xmark") { editor.dismiss(notice) }
                    .labelStyle(.iconOnly)
                    .font(.caption.weight(.semibold))
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
                    .accessibilityIdentifier("notice.dismiss")
            }
            if let locked {
                Button("Unlock \(locked.name)", systemImage: "lock.open") {
                    editor.timeline.run(editor, "edit.timeline.track_set", ["track": .string(locked.id), "locked": false], label: "Unlock track")
                    editor.dismiss(notice)
                }
                .buttonStyle(.prominent)
                .frame(minHeight: 44)
                .padding(.bottom, 10)
                .accessibilityIdentifier("timeline.unlock")
            }
        }
        .buttonStyle(.tap)
        .padding(.leading, 14)
        .contentShape(.rect)
        .onTapGesture { editor.dismiss(notice) }
        .glassEffect(.regular.tint(Theme.error.opacity(0.35)), in: .rect(cornerRadius: 18))
        .task { AccessibilityNotification.Announcement(notice.text).post() }
    }
}

struct Viewer: View {
    let editor: Editor
    @Bindable var viewer: ViewerModel
    /// The picture's buttons stand beside it, because height is short.
    var wide = false
    @State private var width: CGFloat = 390
    private var player: Player { editor.player }

    /// As high as the picture, so the timeline gets what would be black bars. A little more lets a finger take the corners.
    private var height: CGFloat {
        let canvas = editor.doc.canvas
        guard hasPicture, viewer.errorState == nil, canvas.width > 0 else { return 360 }
        let picture = width * CGFloat(canvas.height) / CGFloat(canvas.width) + 20
        return min(360, max(viewer.showScopes ? 240 : 160, picture))
    }
    private var hasPicture: Bool { editor.loaded && editor.doc.frames > 0 }

    var body: some View {
        VStack(spacing: 0) {
            if !wide, hasPicture, !viewer.isCropping, viewer.inlineItemID == nil { viewerTopBar }
            HStack(spacing: 0) {
                if wide, hasPicture, !viewer.isCropping, viewer.inlineItemID == nil { viewerSideBar }
                GeometryReader { area in
                    stage(viewer.picture(in: area.size))
                        .onChange(of: area.size, initial: true) { _, size in viewer.stage = size }
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel("Preview")
                .accessibilityIdentifier("viewer")
                // Beside the picture, not in a sheet: a colour panel leaves only this part of the screen in view.
                if hasPicture, viewer.showScopes { ScopesView(editor: editor, viewer: viewer).frame(width: 160) }
            }
            .frame(maxWidth: .infinity, maxHeight: wide || editor.timeline.isSized ? .infinity : height)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        }
    }

    private func stage(_ picture: PictureFrame) -> some View {
        ZStack {
            Color.black
            PictureView(player: player, guides: viewer.showGuides, active: !viewer.fullscreen)
                .frame(width: picture.rect.width, height: picture.rect.height)
                .position(x: picture.rect.midX, y: picture.rect.midY)
                .allowsHitTesting(false)
            if hasPicture { CanvasOverlay(editor: editor, viewer: viewer, picture: picture) }
            if let error = viewer.errorState { errorCard(error) }
            else if let words = stateWords { stateLabel(words) }
            else if editor.loaded, editor.doc.frames == 0 { startCard }
            if hasPicture, viewer.errorState == nil, !viewer.eyedropperActive, viewer.opacityHUD == nil { compareChip }
        }
        .clipped()
    }

    /// What the Mac is doing while there is no picture, or an old one.
    private var stateWords: String? {
        // The banner says why a project does not open, and nothing loads then.
        if !editor.loaded { return editor.problem == nil ? "Loading project…" : nil }
        if editor.link.phase != .online { return "Preview paused while offline" }
        guard editor.doc.frames > 0 else { return nil }
        if player.isWaiting { return player.macIsBusy ? "Preparing graphics…" : "Buffering…" }
        return (player.still == nil && !player.showsVideo) || player.isDrawing ? "Rendering preview…" : nil
    }

    private func stateLabel(_ words: String) -> some View {
        HStack(spacing: 8) {
            if editor.loaded && editor.link.phase != .online {
                Image(systemName: "wifi.slash").font(.caption.weight(.semibold)).foregroundStyle(Theme.warning)
            } else {
                ProgressView()
            }
            Text(words).font(.caption.weight(.medium))
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 36)
        .background(.ultraThinMaterial, in: Capsule())
        .allowsHitTesting(false)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("viewer.state")
    }

    private var startCard: some View {
        VStack(spacing: 10) {
            Text("Start with media").font(.subheadline.weight(.semibold)).foregroundStyle(Theme.secondary)
            Text("Import files, or add clips and titles from the tools below.").font(.caption).foregroundStyle(Theme.tertiary)
            ImportButtons(editor: editor, place: true)
            UploadQueueBar(uploads: Uploads.shared, projectID: editor.id)
        }
        .multilineTextAlignment(.center)
        .padding(12)
    }

    @ViewBuilder
    private var compareChip: some View {
        let hasGrade = viewer.box(for: editor.lead)?.hasGrade == true
        if viewer.hasStabilized || hasGrade {
            let mode: CompareMode = hasGrade ? .grade : .stabilize
            let holding = viewer.compareMode != nil
            CompareHoldButton(
                label: mode == .stabilize ? (holding ? "Original" : "Stabilized") : (holding ? "Before" : "Compare"),
                active: holding
            ) { viewer.setCompare($0 ? mode : nil, item: editor.lead, editor: editor) }
                .padding(8)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        }
    }

    private var viewerTopBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) { viewerChips }.padding(.horizontal, 12)
        }
        .modifier(DenseBar())
        .background(Theme.page)
    }

    private var viewerSideBar: some View {
        ScrollView(showsIndicators: false) { VStack(spacing: 0) { viewerChips } }
            .modifier(DenseBar())
            .frame(width: 64)
            .background(Theme.page)
    }

    @ViewBuilder private var viewerChips: some View {
        if viewer.selectedBox(editor)?.movable == true {
            Button { viewer.beginCrop(editor: editor) } label: {
                chip {
                    if wide { Image(systemName: "crop").font(.caption.weight(.semibold)) }
                    else { Label("Crop", systemImage: "crop").font(.caption2.weight(.semibold)) }
                }
                .accessibilityLabel("Crop")
            }
            .disabled(editor.macWindow.readOnly)
            .accessibilityIdentifier("viewer.crop")
        }

        Menu {
            ForEach(viewer.aspectPresets, id: \.label) { preset in
                Button(preset.label) { editor.run("edit.viewer.canvas", ["aspect": .string(preset.label)]) }
            }
        } label: {
            chipLabel(viewer.info?["canvas"]["aspect"].string ?? "\(Int(editor.doc.canvas.width))×\(Int(editor.doc.canvas.height))")
        }
        .disabled(editor.macWindow.readOnly)
        .accessibilityLabel("Project aspect ratio")
        .accessibilityIdentifier("viewer.aspect")

        Menu {
            Button("Fit") { viewer.clearZoom() }
            ForEach(viewer.zooms, id: \.self) { zoom in Button(viewer.name(ofZoom: zoom)) { viewer.setZoom(zoom) } }
        } label: {
            chipLabel(viewer.zoom.map(viewer.name(ofZoom:)) ?? "Fit")
        }
        .accessibilityLabel("Zoom")
        .accessibilityIdentifier("viewer.zoom")

        Menu {
            ForEach(viewer.qualityOptions, id: \.percent) { opt in
                Button(opt.label) { viewer.setQuality(opt.percent, editor: editor) }
            }
        } label: {
            chipLabel(viewer.qualityOptions.first { $0.percent == viewer.quality }?.label ?? "\(viewer.quality)%")
        }
        .accessibilityLabel("Preview quality")
        .accessibilityIdentifier("viewer.quality")

        viewerIconChip("Guides", symbol: "grid", active: viewer.showGuides) { viewer.showGuides.toggle() }
            .accessibilityIdentifier("viewer.guides")
        viewerIconChip("Scopes", symbol: "waveform.path.ecg", active: viewer.showScopes) { viewer.showScopes.toggle() }
            .accessibilityIdentifier("viewer.scopes")
        viewerIconChip("Save frame", symbol: "camera", active: false) { viewer.captureFrame(editor) }
            .accessibilityIdentifier("viewer.snapshot")
        viewerIconChip("Full screen", symbol: "arrow.up.left.and.arrow.down.right", active: false) { viewer.fullscreen = true }
            .accessibilityIdentifier("viewer.fullscreen")
    }

    /// A small capsule in a target that a thumb can hit.
    private func chip(active: Bool = false, @ViewBuilder _ content: () -> some View) -> some View {
        content()
            .foregroundStyle(active ? Theme.ink : Theme.text)
            .padding(.horizontal, 9)
            .frame(minWidth: 34, minHeight: 30)
            .background(active ? Theme.accent : Theme.surface, in: Capsule())
            .frame(minWidth: 44, minHeight: 44)
            .contentShape(.rect)
    }

    private func chipLabel(_ text: String) -> some View {
        chip { Text(text).font(.caption2.weight(.semibold)) }
    }

    private func viewerIconChip(_ label: String, symbol: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            chip(active: active) { Image(systemName: symbol).font(.caption.weight(.semibold)) }
        }
        .accessibilityLabel(label)
        .accessibilityAddTraits(active ? .isSelected : [])
    }

    private func errorCard(_ err: ViewerErrorState) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(err.staleModel != nil ? "Stabilization out of date" : "Preview unavailable", systemImage: "exclamationmark.triangle.fill")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Theme.error)
            if err.showDetails {
                ScrollView {
                    Text(err.message)
                        .font(.caption.monospaced())
                        .foregroundStyle(Theme.secondary)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 120)
            }
            HStack(spacing: 8) {
                Button(err.showDetails ? "Hide details" : "Details") {
                    viewer.errorState?.showDetails.toggle()
                }
                .font(.caption)
                .frame(minHeight: 44)
                .buttonStyle(.quiet)
                if err.staleModel != nil {
                    Button("Re-stabilize") { viewer.restabilize(editor) }
                        .font(.caption.weight(.semibold))
                        .frame(minHeight: 44)
                        .buttonStyle(.prominent)
                } else {
                    Button("Retry") { viewer.retryPreview(editor) }
                        .font(.caption.weight(.semibold))
                        .frame(minHeight: 44)
                        .buttonStyle(.prominent)
                    if let name = err.failedClipName {
                        Button("Remove \(name)", role: .destructive) { viewer.removeFailedClip(editor) }
                            .disabled(editor.macWindow.readOnly)
                            .font(.caption)
                            .frame(minHeight: 44)
                            .buttonStyle(.quiet)
                    }
                }
            }
        }
        .padding(14)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 14))
        .padding(16)
        .accessibilityIdentifier("viewer.error")
    }
}

/// Press-and-hold before/after compare button reused in both Viewer and Inspector.
struct CompareHoldButton: View {
    let label: String
    let active: Bool
    let onHoldChanged: (Bool) -> Void
    @State private var holding = false

    var body: some View {
        Text(label)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(active ? Theme.ink : Theme.text)
            .padding(.horizontal, 10)
            .frame(minHeight: 30)
            .background(active ? Theme.warning : Theme.surface.opacity(0.88), in: Capsule())
            .frame(minHeight: 44)
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { _ in
                        if !holding {
                            holding = true
                            onHoldChanged(true)
                        }
                    }
                    .onEnded { _ in
                        holding = false
                        onHoldChanged(false)
                    }
            )
            .accessibilityLabel(label)
            .accessibilityHint("Press and hold to compare before and after")
            .accessibilityIdentifier("viewer.compare")
    }
}

private struct FullscreenViewer: View {
    let editor: Editor
    @Bindable var viewer: ViewerModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            VStack(spacing: 10) {
                HStack {
                    Button("Done") { dismiss() }
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 44)
                    Spacer()
                    Text(timecode(editor.player.frame, fps: editor.doc.canvas.fps))
                        .font(.callout.monospacedDigit())
                        .foregroundStyle(.white)
                    Spacer()
                    Button { viewer.showGuides.toggle() } label: {
                        Image(systemName: "grid")
                            .foregroundStyle(viewer.showGuides ? Theme.accent : .white)
                            .frame(width: 44, height: 44)
                    }
                    .accessibilityLabel("Guides")
                }
                .padding(.horizontal, 8)

                Spacer(minLength: 0)
                ZStack {
                    PictureView(player: editor.player, guides: viewer.showGuides, active: true)
                    if viewer.errorState != nil {
                        Label("Preview unavailable. Tap Done for details.", systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote).padding(12).background(.ultraThinMaterial, in: Capsule())
                    } else if editor.player.isWaiting || editor.player.isDrawing { ProgressView().controlSize(.large) }
                }
                .aspectRatio(max(editor.doc.canvas.aspect, 0.2), contentMode: .fit)
                .contentShape(.rect)
                .onTapGesture { viewer.togglePlay(editor) }
                Spacer(minLength: 0)

                Transport(editor: editor, viewer: viewer)
                    .padding(.bottom, 8)
            }
        }
    }
}

/// The frame or the video, with the guides on it.
private struct PictureView: View {
    let player: Player
    let guides: Bool
    /// The editor and full screen share one video layer. The one in view has it.
    let active: Bool

    var body: some View {
        ZStack {
            if let still = player.still { Image(uiImage: still).resizable().scaledToFit() }
            VideoSurface(layer: player.layer, active: active).opacity(player.showsVideo ? 1 : 0)
            if guides { GuidesLayer() }
        }
    }
}

struct VideoSurface: UIViewRepresentable {
    let layer: AVSampleBufferDisplayLayer
    let active: Bool

    final class Host: UIView {
        var video: CALayer?
        override func layoutSubviews() {
            super.layoutSubviews()
            guard let video, video.superlayer === layer else { return }
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            video.frame = bounds
            CATransaction.commit()
        }
    }

    func makeUIView(context: Context) -> Host {
        let host = Host()
        host.isUserInteractionEnabled = false
        host.video = layer
        return host
    }

    func updateUIView(_ host: Host, context: Context) {
        guard active, layer.superlayer !== host.layer else { return }
        host.layer.addSublayer(layer)
        host.setNeedsLayout()
    }
}

struct Transport: View {
    let editor: Editor
    @Bindable var viewer: ViewerModel
    private var player: Player { editor.player }

    var body: some View {
        VStack(spacing: 2) {
            HStack(spacing: 0) {
                Button { editor.timeline.activeSheet = .timecode } label: {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(timecode(player.frame, fps: editor.doc.canvas.fps))
                            .font(.callout.monospacedDigit())
                        Text(timecode(editor.doc.frames, fps: editor.doc.canvas.fps))
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(Theme.tertiary)
                    }
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .frame(minWidth: 80, alignment: .leading)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.tap)
                .accessibilityLabel("Go to timecode")
                .accessibilityValue(timecode(player.frame, fps: editor.doc.canvas.fps))
                .accessibilityIdentifier("time.now")

                Spacer(minLength: 0)

                button("Shuttle reverse", "backward.fill", active: viewer.reverseSpeed > 0) { viewer.jogReverse(editor) }
                    .accessibilityValue(viewer.reverseSpeed > 0 ? "\(viewer.reverseSpeed) times" : "")
                    .accessibilityIdentifier("transport.jogReverse")
                // A tap goes one frame. Holding shows the longer ways.
                Menu {
                    Button("Back 5 seconds", systemImage: "gobackward.5") { jump(-5 * editor.doc.canvas.fps) }
                    Button("Previous edit", systemImage: "backward.end") { go("prev_edit") }
                    Button("Previous marker", systemImage: "flag") { go("prev_marker") }.disabled(editor.doc.markers.isEmpty)
                    Button("First frame", systemImage: "arrow.left.to.line") { jump(-editor.doc.frames) }
                } label: {
                    Image(systemName: "backward.frame.fill").frame(width: 44, height: 44).contentShape(.rect)
                } primaryAction: { jump(-1) }
                    .accessibilityLabel("Previous frame")
                    .accessibilityIdentifier("transport.back")
                button(viewer.isMoving(editor) ? "Pause" : "Play", viewer.isMoving(editor) ? "pause.fill" : "play.fill") { viewer.togglePlay(editor) }
                    .font(.title2)
                    .disabled(viewer.errorState != nil || editor.doc.frames == 0)
                    .accessibilityIdentifier("play")
                Menu {
                    Button("Forward 5 seconds", systemImage: "goforward.5") { jump(5 * editor.doc.canvas.fps) }
                    Button("Next edit", systemImage: "forward.end") { go("next_edit") }
                    Button("Next marker", systemImage: "flag") { go("next_marker") }.disabled(editor.doc.markers.isEmpty)
                    Button("Last frame", systemImage: "arrow.right.to.line") { jump(editor.doc.frames) }
                } label: {
                    Image(systemName: "forward.frame.fill").frame(width: 44, height: 44).contentShape(.rect)
                } primaryAction: { jump(1) }
                    .accessibilityLabel("Next frame")
                    .accessibilityIdentifier("transport.forward")
                button("Shuttle forward", "forward.fill", active: player.isPlaying && player.rate > 1.01) { viewer.jogForward(editor) }
                    .accessibilityIdentifier("transport.jogForward")

                Spacer(minLength: 0)

                StereoMetersView(player: player)
            }
            .foregroundStyle(Theme.text)
            .padding(.horizontal, 12)
        }
        .modifier(DenseBar())
    }

    private func button(_ name: String, _ symbol: String, active: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).frame(width: 44, height: 44).contentShape(.rect)
        }
        .foregroundStyle(active ? Theme.accent : Theme.text)
        .accessibilityLabel(name)
        .accessibilityShowsLargeContentViewer { Label(name, systemImage: symbol) }
    }

    private func jump(_ frames: Int64) {
        viewer.endReverse()
        player.jump(to: player.frame + frames)
    }

    private func go(_ kind: String) {
        viewer.endReverse()
        editor.timeline.navigate(editor, kind: kind)
    }
}

private struct SnapshotShareSheet: UIViewControllerRepresentable {
    let file: URL
    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [file], applicationActivities: nil)
    }
    func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}
