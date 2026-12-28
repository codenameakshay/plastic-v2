import SwiftUI
import UniformTypeIdentifiers

struct ProjectCard: Identifiable, Hashable {
    let json: JSON
    var id: String { json["id"].string ?? "" }
    var name: String { json["name"].string ?? "Untitled" }
    var openOnMac: Bool { json["open_on_mac"].bool ?? false }
    var modified: Date? { json["modified"].double.map(Date.init(timeIntervalSince1970:)) }
    var modifiedLabel: String? { json["modified_label"].string }
    var duration: Double? { json["duration"].int.map(Flicks.seconds) }
    var width: Int64? { json["width"].int }
    var height: Int64? { json["height"].int }
    var fps: Int64? { json["fps"].int }
    /// False when the Mac can't read the project file.
    var readable: Bool { json["readable"].bool ?? true }
    var hasPoster: Bool { json["has_poster"].bool ?? false }
    var palette: (UInt32, UInt32) {
        let first = json["palette"][0].int.map { UInt32(truncatingIfNeeded: $0) } ?? 0x252c44
        let second = json["palette"][1].int.map { UInt32(truncatingIfNeeded: $0) } ?? 0x4c6281
        return (first, second)
    }
}

private enum ProjectSort: String, CaseIterable, Identifiable {
    case modified, name, duration
    var id: String { rawValue }
    var label: String {
        switch self {
        case .modified: "Recent"
        case .name: "Name"
        case .duration: "Length"
        }
    }
}

/// A project on the navigation path, with the chat draft that it opens with.
struct OpenedProject: Hashable {
    let project: ProjectCard
    var prompt: String?
}

struct LibraryView: View {
    let link: MacLink
    /// What another app handed over: a project file, or footage for a new project.
    @Binding var files: [URL]
    @State private var footage: [URL] = []
    @State private var art: ArtStore
    @State private var uploads = Uploads.shared
    @State private var delivery = ExportDelivery.shared
    @State private var projects: [ProjectCard] = []
    @State private var cachedProjectIDs: Set<String> = []
    @State private var shapes: [ProjectShapePreset] = []
    @State private var fpsOptions: [Int64] = []
    @State private var trashCount = 0
    @State private var loaded = false
    @State private var search = ""
    @State private var sort: ProjectSort = .modified
    @State private var problem: String?
    @State private var notice: Editor.Notice?
    @State private var undoTrash: (trashIDs: [String], what: String)?
    /// Open on the Mac, but not in its library.
    @State private var elsewhere: [ProjectCard] = []
    @State private var welcome = false
    /// What the Mac found for a search. It also looks at folder names, which the phone does not know.
    @State private var found: (query: String, ids: Set<String>)?
    @State private var selecting = false
    @State private var selected: Set<String> = []
    @State private var path: [OpenedProject] = []
    @State private var showNew = false
    @State private var showTrash = false
    @State private var showStorage = false
    @State private var showSettings = false
    @State private var showRecipes = false
    @State private var showStart = false
    @State private var picksFile = false
    @State private var renaming: ProjectCard?
    @State private var renameDraft = ""
    @State private var pendingDelete: [ProjectCard] = []
    @State private var waitingOpen: ProjectCard?
    /// The editor loses its title when it opens while a sheet is still closing, so it waits for the sheet to be gone.
    @State private var sheetUp = false
    @State private var opening: OpenedProject?

    init(link: MacLink, files: Binding<[URL]>) {
        self.link = link
        _files = files
        _art = State(initialValue: ArtStore(link: link))
        if let macID = link.mac?.publicID {
            _cachedProjectIDs = State(initialValue: ProjectCache.cachedProjectIDs(macID: macID))
            if let cached = ProjectCache.loadLibrary(macID: macID) {
                _projects = State(initialValue: (cached["projects"].array ?? []).map(ProjectCard.init))
                _elsewhere = State(initialValue: (cached["elsewhere"].array ?? []).map(ProjectCard.init))
                _shapes = State(initialValue: (cached["shapes"].array ?? []).compactMap(ProjectShapePreset.init))
                _fpsOptions = State(initialValue: (cached["fps_options"].array ?? []).compactMap(\.int))
                _trashCount = State(initialValue: Int(cached["trash_count"].int ?? 0))
                _loaded = State(initialValue: true)
            }
        }
    }

    static func shouldAutoOpen(pathIsEmpty: Bool, waitingID: String?, finishedID: String?) -> Bool {
        guard pathIsEmpty, let waitingID, !waitingID.isEmpty, waitingID == finishedID else { return false }
        return true
    }

    private func canOpenOffline(_ project: ProjectCard) -> Bool {
        link.phase == .online || cachedProjectIDs.contains(project.id)
    }

    private func refreshCachedIDs() {
        if let macID = link.mac?.publicID { cachedProjectIDs = ProjectCache.cachedProjectIDs(macID: macID) }
        else { cachedProjectIDs = [] }
    }

    private var visible: [ProjectCard] {
        let filtered = matching(projects)
        return switch sort {
        case .modified: filtered
        case .name: filtered.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        case .duration: filtered.sorted { ($0.duration ?? 0) > ($1.duration ?? 0) }
        }
    }

    private func matching(_ cards: [ProjectCard]) -> [ProjectCard] {
        if search.isEmpty { return cards }
        // Until the Mac answers, the names here do.
        if let found, found.query == search { return cards.filter { found.ids.contains($0.id) } }
        return cards.filter { $0.name.localizedStandardContains(search) }
    }

    @ViewBuilder private func row(_ project: ProjectCard) -> some View {
        let offlineLocked = !canOpenOffline(project)
        let card = ProjectRow(
            project: project,
            poster: project.hasPoster ? art.projectPoster(for: project.id, version: "\(project.json["modified"].int ?? 0)") : nil,
            offlineLocked: offlineLocked
        )
        if offlineLocked {
            card
                .opacity(0.55)
                .accessibilityIdentifier("project.row.\(project.id)")
                .accessibilityHint("Connect to your Mac to open this project")
        } else {
            NavigationLink(value: OpenedProject(project: project)) { card }
                .accessibilityIdentifier("project.row.\(project.id)")
        }
    }

    private var list: some View {
        List(selection: $selected) {
            if welcome, search.isEmpty, !selecting { welcomeSection }
            Section {
                ForEach(visible) { project in
                    row(project)
                        .contextMenu { if link.phase == .online { projectMenu(project) } }
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            if link.phase == .online {
                                Button("Delete", role: .destructive) { pendingDelete = [project] }
                            }
                        }
                        .swipeActions(edge: .leading) {
                            if link.phase == .online {
                                Button("Rename") { startRename(project) }.tint(Theme.accent)
                                Button("Duplicate") { Task { await duplicate(project) } }.tint(.indigo)
                            }
                        }
                }
            } header: {
                if !visible.isEmpty { Text("\(visible.count) project\(visible.count == 1 ? "" : "s")").accessibilityIdentifier("library.count") }
            }
            .listRowBackground(Theme.surface)
            if !selecting, !matching(elsewhere).isEmpty {
                Section("Open on your Mac, outside the library") {
                    ForEach(matching(elsewhere)) { project in row(project) }
                }
                .listRowBackground(Theme.surface)
            }
        }
        .environment(\.editMode, .constant(selecting ? .active : .inactive))
        .scrollContentBackground(.hidden)
        .background(Theme.page)
    }

    private var welcomeSection: some View {
        Section {
            VStack(alignment: .leading, spacing: 8) {
                Text("Welcome to Plastic").font(.headline)
                Text("Start with the sample edit, add your own media, or connect a local agent in Settings.")
                    .font(.subheadline).foregroundStyle(Theme.secondary)
                HStack(spacing: 16) {
                    Button("Sample edit") { Task { await createSample() } }.accessibilityIdentifier("welcome.sample")
                    Button("Settings") { showSettings = true }.accessibilityIdentifier("welcome.settings")
                    Spacer()
                    Button("Got it") { Task { await finishWelcome() } }.accessibilityIdentifier("welcome.done")
                }
                .buttonStyle(.borderless)
                .frame(minHeight: 44)
            }
        }
        .listRowBackground(Theme.surface)
    }

    var body: some View {
        NavigationStack(path: $path) {
            list.safeAreaInset(edge: .top, spacing: 0) { UploadQueueBar(uploads: uploads, projectID: nil) }
            .overlay {
                if let trouble = link.trouble, projects.isEmpty && elsewhere.isEmpty {
                    VStack(spacing: 18) {
                        TroubleSteps(trouble: trouble)
                        Button("Try now", systemImage: "arrow.clockwise") { link.retry() }.buttonStyle(.glass).controlSize(.large)
                    }
                    .padding(24)
                } else if let problem, projects.isEmpty && elsewhere.isEmpty {
                    ContentUnavailableView("Can't load projects", systemImage: "wifi.exclamationmark", description: Text(problem))
                } else if !loaded {
                    ProgressView()
                } else if visible.isEmpty && matching(elsewhere).isEmpty && !(welcome && search.isEmpty) {
                    ContentUnavailableView(
                        search.isEmpty ? "No projects yet" : "No matches",
                        systemImage: "film.stack",
                        description: Text(search.isEmpty ? "Create a project or add a sample edit." : "Try a different search.")
                    )
                }
            }
            .overlay(alignment: .bottom) {
                if let undoTrash {
                    HStack {
                        Text("Moved \(undoTrash.what) to Trash")
                            .font(.subheadline).lineLimit(1)
                        Spacer(minLength: 8)
                        Button("Undo") { Task { await restore(undoTrash.trashIDs) } }
                            .font(.subheadline.weight(.semibold))
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("library.undoTrash")
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 6)
                    .glassEffect(.regular)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)
                    .task(id: undoTrash.trashIDs) {
                        try? await Task.sleep(for: .seconds(7))
                        if self.undoTrash?.trashIDs == undoTrash.trashIDs { self.undoTrash = nil }
                    }
                } else {
                    MessageBar(notice: $notice).padding(.bottom, 12)
                }
            }
            .navigationTitle(selecting ? (selected.isEmpty ? "Select projects" : "\(selected.count) selected") : "Projects")
            .searchable(text: $search, prompt: "Search projects")
            .task(id: search) { await find() }
            // What the person can't see must not be deleted with the rest.
            .onChange(of: visible.map(\.id)) { _, ids in selected.formIntersection(ids) }
            .toolbar { if selecting { selectionToolbar } else { mainToolbar } }
            .navigationDestination(for: OpenedProject.self) { opened in
                EditorView(link: link, project: opened.project, initialChatDraft: opened.prompt)
            }
            .fileImporter(isPresented: $picksFile, allowedContentTypes: [UTType(filenameExtension: "plasticproj") ?? .data]) { result in
                switch result {
                case .success(let file): send(file)
                case .failure(let error): say(error)
                }
            }
            // The shapes for a new project come with the list.
            .onChange(of: loaded ? files : [], initial: true) { _, new in
                guard !new.isEmpty else { return }
                files = []
                for file in new where file.pathExtension.lowercased() == "plasticproj" { send(file) }
                let clips = new.filter { $0.pathExtension.lowercased() != "plasticproj" }
                guard !clips.isEmpty else { return }
                footage += clips
                showNew = true
            }
            .refreshable { await load() }
            .sheet(isPresented: $showNew, onDismiss: { footage = []; openWaiting() }) {
                NewProjectSheet(link: link, uploads: uploads, shapes: shapes, fpsOptions: fpsOptions, footage: $footage, onOpen: { created in
                    Task { await load() }
                    open(created)
                }, onWaitingForUpload: { created in
                    waitingOpen = created
                    Task { await load() }
                })
            }
            .onChange(of: showNew || showStart || showRecipes) { _, up in if up { sheetUp = true } }
            .onChange(of: path.isEmpty) { _, empty in
                if !empty {
                    waitingOpen = nil
                } else {
                    refreshCachedIDs()
                }
            }
            .onChange(of: delivery.noticeEvent?.seq) { _, _ in
                guard path.isEmpty, let event = delivery.noticeEvent else { return }
                notice = event.notice
            }
            .onChange(of: uploads.gatherWarning?.id) { _, _ in
                guard path.isEmpty, let warning = uploads.gatherWarning else { return }
                notice = Editor.Notice(text: warning.message, isError: true)
                uploads.dismissGatherWarning()
            }
            .onChange(of: uploads.lastFinished?.seq) { _, _ in
                guard let finished = uploads.lastFinished else { return }
                let id = finished.result["project"].string
                if let waiting = waitingOpen, id == waiting.id {
                    waitingOpen = nil
                    if Self.shouldAutoOpen(pathIsEmpty: path.isEmpty, waitingID: waiting.id, finishedID: id) {
                        open(waiting)
                    }
                }
                Task {
                    await load()
                    // Another project that was opened meanwhile stays.
                    guard finished.archive, path.isEmpty, let id else { return }
                    open((projects + elsewhere).first { $0.id == id } ?? ProjectCard(json: ["id": .string(id), "name": finished.result["name"]]))
                }
            }
            .sheet(isPresented: $showTrash) {
                TrashSheet(link: link) { Task { await load() } }
            }
            .sheet(isPresented: $showStorage) {
                StorageSheet(link: link, canMove: true)
            }
            // Settings can bring the welcome back.
            .sheet(isPresented: $showSettings, onDismiss: { Task { await load() } }) {
                SettingsView(link: link, canMoveLibrary: true)
            }
            .sheet(isPresented: $showStart, onDismiss: openWaiting) {
                ChatStartSheet(link: link, projects: projects) { project, prompt in
                    open(project, prompt: prompt)
                }
            }
            .sheet(isPresented: $showRecipes, onDismiss: openWaiting) {
                RecipesView(link: link, projects: projects) { created, prompt in
                    Task { await load() }
                    open(created, prompt: prompt)
                }
            }
            .alert("Rename project", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
                TextField("Project name", text: $renameDraft)
                Button("Suggest") { if let target = renaming { Task { await suggestName(target) } } }
                Button("Cancel", role: .cancel) { renaming = nil }
                Button("Save") { if let target = renaming { Task { await saveRename(target) } } }
            }
            .confirmationDialog(
                "Move \(name(pendingDelete)) to Trash?",
                isPresented: Binding(get: { !pendingDelete.isEmpty }, set: { if !$0 { pendingDelete = [] } }),
                titleVisibility: .visible
            ) {
                Button("Move to Trash", role: .destructive) {
                    let targets = pendingDelete
                    Task { await delete(targets) }
                }
                Button("Cancel", role: .cancel) { pendingDelete = [] }
            } message: {
                Text("Linked original media files stay on your Mac.")
            }
        }
        .onAppear {
            refreshCachedIDs()
            if let warning = uploads.gatherWarning {
                notice = Editor.Notice(text: warning.message, isError: true)
                uploads.dismissGatherWarning()
            }
            Editor.onRefused = { notice = Editor.Notice(text: $0, isError: true) }
            link.listen("library", event: { event in
                if event["event"].string == "library.changed" { Task { await load() } }
                let job = Job(json: event["job"])
                // A project's ID comes from its folder, so one that is open now belongs to the old library.
                if job.kind == "library_move", job.isDone, !path.isEmpty {
                    path = []
                    notice = Editor.Notice(text: "The library moved. Open the project again from this list.")
                }
            })
        }
        .task(id: link.phase == .online) {
            if link.phase == .online { await load() }
        }
    }

    @ToolbarContentBuilder private var mainToolbar: some ToolbarContent {
        ToolbarItem(placement: .topBarLeading) { LinkBadge(link: link) }
        ToolbarItemGroup(placement: .topBarTrailing) {
            Menu {
                Button("New project", systemImage: "plus.rectangle") { showNew = true }
                    .accessibilityIdentifier("library.new")
                Button("Start with a prompt", systemImage: "text.badge.star") { showStart = true }
                    .accessibilityIdentifier("library.start")
                Button("Recipes", systemImage: "sparkles.rectangle.stack") { showRecipes = true }
                    .accessibilityIdentifier("library.recipes")
                Divider()
                Button("Open project file", systemImage: "doc.badge.arrow.up") { picksFile = true }
                    .accessibilityIdentifier("library.openFile")
                Button("Sample edit", systemImage: "sparkles") { Task { await createSample() } }
            } label: {
                Image(systemName: "plus")
            }
            .accessibilityLabel("New")
            .accessibilityIdentifier("library.add")
            Menu {
                Picker("Sort", selection: $sort) {
                    ForEach(ProjectSort.allCases) { option in
                        Text(option.label).tag(option)
                    }
                }
                Button("Select projects", systemImage: "checkmark.circle") { selecting = true }
                    .disabled(visible.isEmpty)
                    .accessibilityIdentifier("library.select")
                Divider()
                Button(trashCount > 0 ? "Deleted Projects (\(trashCount))" : "Deleted Projects", systemImage: "trash") {
                    showTrash = true
                }
                Button("Storage", systemImage: "internaldrive") { showStorage = true }
                Button("Settings", systemImage: "gear") { showSettings = true }
                    .accessibilityIdentifier("library.settings")
            } label: {
                Image(systemName: "ellipsis")
            }
            .accessibilityLabel("Library options")
            .accessibilityIdentifier("library.menu")
        }
    }

    @ToolbarContentBuilder private var selectionToolbar: some ToolbarContent {
        ToolbarItem(placement: .topBarLeading) {
            Button("Cancel") { stopSelecting() }.accessibilityIdentifier("library.selectCancel")
        }
        ToolbarItem(placement: .topBarTrailing) {
            Button(selected.count == visible.count ? "Clear" : "Select all") {
                selected = selected.count == visible.count ? [] : Set(visible.map(\.id))
            }
            .accessibilityIdentifier("library.selectAll")
        }
        ToolbarItem(placement: .bottomBar) {
            Button("Move to Trash", systemImage: "trash", role: .destructive) { pendingDelete = visible.filter { selected.contains($0.id) } }
                .labelStyle(.titleAndIcon)
                .disabled(selected.isEmpty)
                .accessibilityIdentifier("library.deleteSelected")
        }
    }

    private func open(_ project: ProjectCard, prompt: String = "") {
        let next = OpenedProject(project: project, prompt: prompt.isEmpty ? nil : prompt)
        if sheetUp { opening = next } else { path.append(next) }
    }

    private func openWaiting() {
        sheetUp = false
        if let opening { path.append(opening) }
        opening = nil
    }

    private func say(_ error: Error) { notice = Editor.Notice(text: error.localizedDescription, isError: true) }

    /// Sends a portable project to the Mac. It opens by itself when it is there.
    private func send(_ file: URL) {
        guard file.pathExtension.lowercased() == "plasticproj" else {
            notice = Editor.Notice(text: "That is not a Plastic project. Choose a file that ends in .plasticproj.", isError: true)
            return
        }
        do {
            try uploads.enqueue(fileURL: file, archive: true)
            // The list shows how far the file is.
            path = []
        } catch { say(error) }
        if Uploads.isInboxCopy(file) { try? FileManager.default.removeItem(at: file) }
    }

    private func stopSelecting() {
        selecting = false
        selected = []
    }

    @ViewBuilder private func projectMenu(_ project: ProjectCard) -> some View {
        Button("Rename", systemImage: "pencil") { startRename(project) }
        Button("Duplicate", systemImage: "doc.on.doc") { Task { await duplicate(project) } }
        Divider()
        Button("Move to Trash", systemImage: "trash", role: .destructive) { pendingDelete = [project] }
    }

    private func load() async {
        do {
            let reply = try await link.ask("library.list", repeats: true)
            projects = (reply["projects"].array ?? []).map(ProjectCard.init)
            elsewhere = (reply["elsewhere"].array ?? []).map(ProjectCard.init)
            welcome = reply["welcome"].bool ?? false
            shapes = (reply["shapes"].array ?? []).compactMap(ProjectShapePreset.init)
            fpsOptions = (reply["fps_options"].array ?? []).compactMap(\.int)
            trashCount = Int(reply["trash_count"].int ?? 0)
            if let macID = link.mac?.publicID {
                ProjectCache.later { ProjectCache.saveLibrary(reply, macID: macID) }
                cachedProjectIDs = ProjectCache.cachedProjectIDs(macID: macID)
            }
            problem = nil
            loaded = true
            if !search.isEmpty { await find() }
        } catch {
            problem = error.localizedDescription
            loaded = true
        }
    }

    private func startRename(_ project: ProjectCard) {
        renameDraft = project.name
        renaming = project
    }

    private func suggestName(_ project: ProjectCard) async {
        if let suggestion = try? await link.ask("library.suggest_name", ["project": .string(project.id)])["name"].string {
            renameDraft = suggestion
        } else {
            notice = Editor.Notice(text: "No suggested name from this project's media.")
        }
        renaming = project
    }

    private func saveRename(_ project: ProjectCard) async {
        let trimmed = renameDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        renaming = nil
        guard !trimmed.isEmpty else { return }
        do {
            _ = try await link.ask("library.rename", ["project": .string(project.id), "name": .string(trimmed)])
            await load()
        } catch {
            say(error)
        }
    }

    private func duplicate(_ project: ProjectCard) async {
        do {
            _ = try await link.ask("library.duplicate", ["project": .string(project.id)])
            notice = Editor.Notice(text: "Duplicated \"\(project.name)\"")
            await load()
        } catch {
            say(error)
        }
    }

    private func name(_ projects: [ProjectCard]) -> String {
        projects.count == 1 ? "\u{201C}\(projects[0].name)\u{201D}" : "\(projects.count) projects"
    }

    private func delete(_ projects: [ProjectCard]) async {
        pendingDelete = []
        do {
            let reply = try await link.ask("library.delete", ["projects": .array(projects.map { .string($0.id) })])
            let trashed = (reply["trashed"].array ?? []).compactMap { $0["trash_id"].string }
            let gone = Set((reply["trashed"].array ?? []).compactMap { $0["id"].string })
            if !trashed.isEmpty { undoTrash = (trashed, name(projects.filter { gone.contains($0.id) })) }
            if let error = reply["errors"][0]["error"].string {
                // What stayed stays selected, so the person sees which ones.
                notice = Editor.Notice(text: projects.count == 1 ? error : "\(projects.count - gone.count) stayed: \(error)", isError: true)
            } else {
                stopSelecting()
            }
            await load()
        } catch {
            say(error)
        }
    }

    private func restore(_ trashIDs: [String]) async {
        undoTrash = nil
        do {
            for id in trashIDs { _ = try await link.ask("library.restore", ["trash_id": .string(id)]) }
        } catch {
            say(error)
        }
        await load()
    }

    private func find() async {
        guard !search.isEmpty else { found = nil; return }
        try? await Task.sleep(for: .milliseconds(250))
        guard !Task.isCancelled, let reply = try? await link.ask("library.list", ["search": .string(search)], repeats: true), !Task.isCancelled else { return }
        let cards = (reply["projects"].array ?? []) + (reply["elsewhere"].array ?? [])
        found = (search, Set(cards.compactMap { $0["id"].string }))
    }

    private func finishWelcome() async {
        do {
            _ = try await link.ask("settings.reset_onboarding", ["completed": .bool(true)])
            welcome = false
        } catch {
            say(error)
        }
    }

    private func createSample() async {
        do {
            let reply = try await link.ask("library.sample")
            await load()
            if let id = reply["id"].string, let match = projects.first(where: { $0.id == id }) {
                open(match)
            }
        } catch {
            say(error)
        }
    }
}

private struct ProjectRow: View {
    let project: ProjectCard
    let poster: UIImage?
    var offlineLocked = false

    var body: some View {
        HStack(spacing: 14) {
            ZStack {
                if let poster {
                    Image(uiImage: poster).resizable().scaledToFill()
                } else {
                    LinearGradient(
                        colors: [Color(hex: project.palette.0), Color(hex: project.palette.1)],
                        startPoint: .topLeading, endPoint: .bottomTrailing
                    )
                    Text(String(project.name.prefix(2)).uppercased())
                        .font(.headline.weight(.semibold))
                        .foregroundStyle(.white.opacity(0.85))
                }
            }
            .frame(width: 84, height: 50)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 4) {
                Text(project.name).font(.headline).lineLimit(1)
                HStack(spacing: 6) {
                    if project.openOnMac {
                        Label("Open on Mac", systemImage: "macwindow").foregroundStyle(Theme.accent)
                    }
                    if let label = project.modifiedLabel {
                        Text(label)
                    } else if let modified = project.modified {
                        Text(modified, format: .relative(presentation: .named))
                    }
                    Text(project.duration.map(clockText) ?? "–")
                }
                .font(.caption).foregroundStyle(Theme.tertiary).labelStyle(.titleAndIcon).lineLimit(1)
                if offlineLocked {
                    Text("Connect to your Mac to open this project").font(.caption).foregroundStyle(Theme.tertiary).lineLimit(1)
                } else if !project.readable {
                    Text("Your Mac can't read this project").font(.caption).foregroundStyle(Theme.warning).lineLimit(1)
                } else if let width = project.width, let height = project.height {
                    Text("\(String(width))×\(String(height))" + (project.fps.map { " · \($0) fps" } ?? ""))
                        .font(.caption).foregroundStyle(Theme.tertiary).lineLimit(1)
                }
            }
        }
        .padding(.vertical, 4)
        .frame(minHeight: 56)
    }
}

/// A message at the bottom of a screen. News goes away by itself. An error stays until it is dismissed.
struct MessageBar: View {
    @Binding var notice: Editor.Notice?
    /// The error that is open to read all of it.
    @State private var opened: UUID?

    var body: some View {
        if let notice {
            let isOpen = opened == notice.id
            VStack(alignment: .leading, spacing: 0) {
                if isOpen {
                    // Long text scrolls. Short text takes only the room it needs.
                    ViewThatFits(in: .vertical) {
                        words(notice)
                        ScrollView { words(notice) }
                    }
                    .frame(maxHeight: 240)
                    .padding(.vertical, 9)
                } else {
                    Text(notice.text).lineLimit(3).padding(.vertical, 9)
                }
                if notice.isError {
                    HStack(spacing: 20) {
                        Button(isOpen ? "Hide details" : "Details") { opened = isOpen ? nil : notice.id }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("message.details")
                        Button("Dismiss") { self.notice = nil }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("message.dismiss")
                    }
                }
            }
            .font(.footnote.weight(.medium))
            .padding(.horizontal, 14)
            .glassEffect(.regular.tint(notice.isError ? Theme.error.opacity(0.35) : nil), in: .rect(cornerRadius: 18))
            .padding(.horizontal, 16)
            .task(id: notice.id) {
                guard !notice.isError else { return }
                try? await Task.sleep(for: .seconds(4))
                if !Task.isCancelled { self.notice = nil }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("message")
        }
    }

    private func words(_ notice: Editor.Notice) -> some View {
        Text(notice.text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
    }
}
