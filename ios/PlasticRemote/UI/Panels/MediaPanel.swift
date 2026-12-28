import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

private enum MediaSection: String, CaseIterable, Identifiable {
    case all, video, audio, graphics, titles, transitions, effects, layouts
    var id: String { rawValue }
    var label: String { rawValue.capitalized }
    var isCatalog: Bool {
        switch self {
        case .titles, .transitions, .effects, .layouts: true
        default: false
        }
    }
}

struct MediaPanel: View {
    private enum Sheet: Identifiable {
        case entry(MediaEntry), replace(Item), save(Item), stock, link, mac, missing, insights, generate(MediaGenerateSheet.Mode, JSON?)
        var id: String {
            switch self {
            case .entry(let entry): "entry-\(entry.id)"
            case .replace(let item): "replace-\(item.id)"
            case .save(let item): "save-\(item.id)"
            case .stock: "stock"
            case .link: "link"
            case .mac: "mac"
            case .missing: "missing"
            case .insights: "insights"
            case .generate(let mode, _): "generate-\(mode.rawValue)"
            }
        }
    }

    let editor: Editor
    @State private var art: ArtStore
    @State private var uploads = Uploads.shared
    @State private var work = MediaWork.shared
    /// Kept beside the editor, so it survives turning the iPhone.
    private var section: MediaSection {
        get { editor.timeline.panelPlace["media.section"].flatMap(MediaSection.init) ?? .all }
        nonmutating set { editor.timeline.panelPlace["media.section"] = newValue.rawValue }
    }
    @State private var search = ""
    @State private var entries: [MediaEntry] = []
    @State private var capabilities = MediaCapabilities()
    @State private var missingCount = 0
    @State private var inFilter: Int64 = 0
    @State private var loaded = false
    @State private var error: String?

    @State private var pickedPhotos: [PhotosPickerItem] = []
    @State private var showPhotos = false
    @State private var showFileImporter = false
    @State private var showCamera = false
    /// Sound files that wait for an answer: music goes under the video and is left out of captions and cuts.
    @State private var sounds: [URL] = []
    @State private var askMusic = false
    /// Puts new files on the timeline too. It stays as the user left it.
    @AppStorage("media.placeImports") private var placesImports = true
    @AppStorage("media.grid") private var showsGrid = false
    @State private var sheet: Sheet?
    @State private var multiSelect = false
    @State private var ticked: Set<String> = []
    @State private var confirmBatchDelete = false
    @State private var missing: JSON?
    @State private var confirmRemoveMissing = false
    /// Jobs whose result this panel has already used.
    @State private var seen: Set<String> = []

    init(editor: Editor) {
        self.editor = editor
        _art = State(initialValue: ArtStore(link: editor.link))
    }

    private var finished: [String] {
        // The look-up of a link is a job too, and its answer is on its own sheet.
        editor.jobs.jobs.filter { $0.kind == "media" && $0.project == editor.id && $0.isDone && $0.result["platform"].isNull }.map(\.id)
    }

    var body: some View {
        VStack(spacing: 0) {
            sections
            UploadQueueBar(uploads: uploads, projectID: editor.id)
            jobs
            if missingCount > 0, !section.isCatalog { missingBar }
            content
            if multiSelect, !section.isCatalog { selectionBar }
        }
        .background(Theme.page)
        .searchable(text: $search, prompt: section.isCatalog ? "Search \(section.label.lowercased())" : "Search names, speech and pictures")
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if !section.isCatalog { optionsMenu }
                addMenu
            }
        }
        .confirmationDialog(sounds.count == 1 ? "Is this music?" : "Are these songs?", isPresented: $askMusic, titleVisibility: .visible) {
            Button("Music, quieter under speech") {
                let files = sounds
                sounds = []
                upload(files, music: .init(volume: 25, underSpeech: true, replace: false))
            }
            .accessibilityIdentifier("media.sound.music")
            Button("A voice or a sound") {
                let files = sounds
                sounds = []
                upload(files)
            }
            .accessibilityIdentifier("media.sound.voice")
            Button("Cancel", role: .cancel) {
                let files = sounds
                sounds = []
                for url in files { Uploads.removeInboxCopy(url) }
            }
        }
        .background { Color.clear.camera(isPresented: $showCamera) { upload([$0]) } }
        // Not a PhotosPicker in the menu: that one goes away together with the menu.
        .photosPicker(isPresented: $showPhotos, selection: $pickedPhotos, selectionBehavior: .ordered, matching: .any(of: [.videos, .images]), preferredItemEncoding: .current)
        .fileImporter(isPresented: $showFileImporter, allowedContentTypes: [.movie, .video, .image, .audio], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls):
                let heard = placesImports ? urls.filter { UTType(filenameExtension: $0.pathExtension)?.conforms(to: .audio) == true } : []
                upload(urls.filter { !heard.contains($0) })
                sounds = heard
                askMusic = !heard.isEmpty
            case .failure(let failure): show(failure)
            }
        }
        .onChange(of: pickedPhotos) { _, items in
            guard !items.isEmpty else { return }
            pickedPhotos = []
            Task { _ = await uploads.enqueue(photos: items, projectID: editor.id, place: placesImports, atFlicks: placesImports ? editor.playhead : nil) }
        }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .entry(let entry):
                MediaDetailSheet(editor: editor, entry: entry, art: art, uploads: uploads) { Task { await load() } }
            case .replace(let item): replaceSheet(item)
            case .save(let item): ClipSaveSheet(editor: editor, item: item)
            case .stock: MediaStockSheet(editor: editor, capabilities: capabilities)
            case .link: MediaLinkSheet(editor: editor, capabilities: capabilities)
            case .mac: MacFilesSheet(editor: editor, places: placesImports)
            case .missing: FindMissingSheet(editor: editor)
            case .insights: InsightsSearchSheet(editor: editor)
            case .generate(let mode, let request): MediaGenerateSheet(editor: editor, capabilities: capabilities, initialMode: mode, request: request)
            }
        }
        .confirmationDialog("Delete \(ticked.count) \(ticked.count == 1 ? "file" : "files") from the library?", isPresented: $confirmBatchDelete, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { deleteTicked() }
        } message: {
            Text("The files themselves stay on your Mac. You can undo this.")
        }
        .confirmationDialog(removeTitle, isPresented: $confirmRemoveMissing, titleVisibility: .visible) {
            Button("Remove", role: .destructive) { editor.run("edit.media.remove_missing", done: "Removed missing media. Undo brings it back.") }
        } message: {
            Text((missing?["missing"].array ?? []).compactMap { $0["name"].string }.formatted(.list(type: .and)))
        }
        .task(id: "\(section.rawValue)|\(search)|\(editor.doc.revision)") {
            if !section.isCatalog { await load() }
        }
        .onChange(of: uploads.lastFinished?.seq) { _, _ in
            guard let result = uploads.lastFinished?.result, result["project"].string == editor.id else { return }
            editor.select(made: result["item_id"].string)
            Task { await load() }
        }
        .onChange(of: finished, initial: true) { old, new in
            // What was done before the panel opened is not news.
            if seen.isEmpty, old == new { seen = Set(new); return }
            for id in new where seen.insert(id).inserted {
                guard let job = editor.jobs.job(id) else { continue }
                editor.select(made: job.result["selected"].string)
                editor.notice = Editor.Notice(text: "Done: \(job.title)")
            }
        }
    }

    // MARK: Parts

    private var sections: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(MediaSection.allCases) { choice in
                    Button {
                        // A word that finds a clip finds no title, so the search starts again on the other side.
                        if choice.isCatalog || section.isCatalog, choice != section { search = "" }
                        section = choice
                    } label: {
                        Text(choice.label)
                            .font(.subheadline.weight(.medium))
                            .padding(.horizontal, 12)
                            .frame(minHeight: 34)
                            .background(section == choice ? Theme.accent : Theme.surface, in: Capsule())
                            .foregroundStyle(section == choice ? Theme.ink : Theme.text)
                            .frame(minHeight: 44)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.tap)
                    .accessibilityAddTraits(section == choice ? .isSelected : [])
                    .accessibilityIdentifier("media.filter.\(choice.rawValue)")
                }
            }
            .padding(.horizontal, 16)
        }
    }

    @ViewBuilder private var jobs: some View {
        let shown = work.shown(editor)
        if !shown.isEmpty {
            ScrollView {
                VStack(spacing: 6) {
                    ForEach(shown) { job in
                        VStack(alignment: .leading, spacing: 0) {
                            JobRow(job: job, store: editor.jobs)
                            if job.isFailed {
                                HStack(spacing: 20) {
                                    if let request = work.requests[job.id] {
                                        Button("Edit and try again") {
                                            work.dismiss(job.id)
                                            sheet = .generate(.image, request)
                                        }
                                        .accessibilityIdentifier("media.job.retry")
                                    }
                                    Button("Dismiss") { work.dismiss(job.id) }
                                        .accessibilityIdentifier("media.job.dismiss")
                                }
                                .font(.subheadline)
                                .frame(minHeight: 44)
                            } else if job.isDone {
                                HStack(spacing: 20) {
                                    if let item = job.result["item"].string.flatMap(editor.doc.item) {
                                        Button("Show on the timeline") {
                                            editor.choose(item.id)
                                            editor.player.seek(editor.frame(at: item.start))
                                        }
                                        .accessibilityIdentifier("media.job.show")
                                    }
                                    Button("Dismiss") { work.dismiss(job.id) }
                                        .accessibilityIdentifier("media.job.dismiss")
                                }
                                .font(.subheadline)
                                .frame(minHeight: 44)
                            }
                        }
                        .padding(.horizontal, 12).padding(.vertical, 8)
                        .background(Theme.surface, in: .rect(cornerRadius: 10))
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 6)
            }
            .frame(maxHeight: 190)
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var missingBar: some View {
        HStack {
            Label(missingCount == 1 ? "1 file is missing" : "\(missingCount) files are missing", systemImage: "exclamationmark.triangle")
                .font(.subheadline).foregroundStyle(Theme.warning)
            Spacer()
            Button("Find") { sheet = .missing }
                .frame(minWidth: 44, minHeight: 44)
                .accessibilityIdentifier("media.missing.find")
            Button("Remove", role: .destructive) { askRemoveMissing() }
                .frame(minWidth: 44, minHeight: 44)
                .accessibilityIdentifier("media.missing.remove")
        }
        .padding(.horizontal, 16)
        .background(Theme.surface)
    }

    @ViewBuilder private var content: some View {
        switch section {
        case .titles: TitleCatalog(editor: editor, search: $search)
        case .transitions: EffectCatalog(editor: editor, category: .transitions, search: $search)
        case .effects: EffectCatalog(editor: editor, category: .all, withoutTransitions: true, search: $search)
        case .layouts: LayoutCatalog(editor: editor, search: $search)
        default: library
        }
    }

    private var library: some View {
        VStack(spacing: 0) {
            if !search.isEmpty, loaded {
                HStack {
                    Text("\(entries.count) of \(inFilter) files").font(.caption).foregroundStyle(Theme.tertiary)
                    Spacer()
                    Button("Find moments") { sheet = .insights }.font(.subheadline).frame(minHeight: 44)
                        .accessibilityIdentifier("media.moments")
                }
                .padding(.horizontal, 16)
            }
            if showsGrid { grid } else { list }
        }
        .overlay {
            if let error, entries.isEmpty {
                ContentUnavailableView("Couldn't load media", systemImage: "exclamationmark.triangle", description: Text(error))
            } else if !loaded {
                ProgressView()
            } else if entries.isEmpty {
                ContentUnavailableView {
                    Label(search.isEmpty ? "No media yet" : "No matching media", systemImage: "photo.on.rectangle.angled")
                } actions: {
                    if search.isEmpty {
                        Button("Import from Photos") { showPhotos = true }.buttonStyle(.prominent)
                        Button("Choose files") { showFileImporter = true }.buttonStyle(.quiet)
                    } else {
                        Button("Clear search") { search = "" }.buttonStyle(.quiet)
                    }
                }
            }
        }
        // Photos and files dragged from another app.
        .dropDestination(for: PickedMediaFile.self) { files, _ in
            upload(files.map(\.url), names: files.map(\.filename))
            for file in files { try? FileManager.default.removeItem(at: file.url) } // The upload has its own copy.
            return !files.isEmpty
        }
    }

    private var list: some View {
        List {
            ForEach(entries) { entry in
                HStack(spacing: 12) {
                    if multiSelect { tick(entry) }
                    Button { open(entry) } label: {
                        HStack(spacing: 12) {
                            thumb(entry).frame(width: 64, height: 40).clipShape(.rect(cornerRadius: 6))
                            VStack(alignment: .leading, spacing: 3) {
                                Text(entry.name).font(.subheadline.weight(.medium)).foregroundStyle(Theme.text).lineLimit(1)
                                facts(entry)
                            }
                            Spacer(minLength: 0)
                        }
                        .contentShape(.rect)
                    }
                    if !multiSelect { insertButton(entry) }
                }
                .buttonStyle(.borderless)
                .listRowBackground(Theme.surface)
                .accessibilityIdentifier("media.row.\(entry.id)")
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
    }

    private var grid: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 12)], spacing: 12) {
                ForEach(entries) { entry in
                    VStack(alignment: .leading, spacing: 4) {
                        Button { open(entry) } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                Color.clear.frame(height: 88).background { thumb(entry) }.clipShape(.rect(cornerRadius: 8))
                                Text(entry.name).font(.caption.weight(.medium)).foregroundStyle(Theme.text).lineLimit(1)
                            }
                            .contentShape(.rect)
                        }
                        HStack(spacing: 0) {
                            facts(entry)
                            Spacer(minLength: 0)
                            if multiSelect { tick(entry) } else { insertButton(entry) }
                        }
                        .frame(minHeight: 44)
                    }
                    .buttonStyle(.borderless)
                    .padding(8)
                    .background(Theme.surface, in: .rect(cornerRadius: 12))
                    .accessibilityIdentifier("media.card.\(entry.id)")
                }
            }
            .padding(14)
        }
    }

    private func thumb(_ entry: MediaEntry) -> MediaThumb {
        MediaThumb(
            entry: entry,
            poster: entry.exists && (entry.isVideo || entry.isImage) ? art.mediaPoster(project: editor.id, media: entry.id, version: entry.posterKey) : nil,
            wave: entry.exists && entry.isAudio ? art.waveform(project: editor.id, media: entry.id) : nil
        )
    }

    private func facts(_ entry: MediaEntry) -> some View {
        HStack(spacing: 6) {
            Text(entry.kind.capitalized)
            if let length = entry.durationLabel { Text(length) }
            if entry.missing { Text("Missing").foregroundStyle(Theme.warning) }
            else if entry.usedCount > 0 { Text("Used ×\(entry.usedCount)") }
        }
        .font(.caption2).foregroundStyle(Theme.tertiary).lineLimit(1)
    }

    private func tick(_ entry: MediaEntry) -> some View {
        Button {
            if ticked.remove(entry.id) == nil { ticked.insert(entry.id) }
        } label: {
            Image(systemName: ticked.contains(entry.id) ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(ticked.contains(entry.id) ? Theme.accent : Theme.tertiary)
                .frame(width: 44, height: 44)
        }
        .accessibilityLabel("Choose \(entry.name)")
        .accessibilityAddTraits(ticked.contains(entry.id) ? .isSelected : [])
    }

    @ViewBuilder private func insertButton(_ entry: MediaEntry) -> some View {
        if entry.exists {
            Button("Add \(entry.name) at the playhead", systemImage: "plus.circle.fill") { editor.insert(entry) }
                .labelStyle(.iconOnly)
                .foregroundStyle(Theme.accent)
                .frame(width: 44, height: 44)
                .accessibilityIdentifier("media.insert.\(entry.id)")
        }
    }

    private var selectionBar: some View {
        HStack {
            // Adds to the ticks, so files ticked under another filter stay.
            Button("Select all") { ticked.formUnion(entries.map(\.id)) }.frame(minHeight: 44)
            Spacer()
            Text("\(ticked.count) selected").font(.caption).foregroundStyle(Theme.tertiary)
            Spacer()
            Button("Add to timeline") { insertTicked() }.frame(minHeight: 44).disabled(ticked.isEmpty || editor.macWindow.readOnly)
                .accessibilityIdentifier("media.insertSelected")
            Spacer()
            Button("Delete", role: .destructive) { askDeleteTicked() }.frame(minHeight: 44).disabled(ticked.isEmpty)
                .accessibilityIdentifier("media.deleteSelected")
        }
        .padding(.horizontal, 16)
        .background(Theme.surface)
    }

    /// One after another from the playhead, in the order of the list.
    private func insertTicked() {
        let chosen = entries.filter { ticked.contains($0.id) && $0.exists }
        multiSelect = false
        ticked.removeAll()
        guard !chosen.isEmpty else { return }
        let batch = Uploads.newBatch(), start = editor.playhead
        Task {
            var at = start
            for entry in chosen {
                guard let answer = try? await editor.perform("edit.media.insert", ["media": .string(entry.id), "at": .int(at)], batch: batch) else { return }
                // Where the Mac put it decides where the next one goes.
                at = answer["selected"].string.flatMap(editor.doc.item)?.end ?? at + (entry.duration ?? Flicks.from(seconds: 5))
            }
            editor.notice = Editor.Notice(text: chosen.count == 1 ? "Added \(chosen[0].name)." : "Added \(chosen.count) files.")
        }
    }

    private var optionsMenu: some View {
        Menu("View", systemImage: "ellipsis.circle") {
            Button(multiSelect ? "Stop selecting" : "Select files", systemImage: "checkmark.circle") {
                multiSelect.toggle()
                if !multiSelect { ticked.removeAll() }
            }
            Picker("View", selection: $showsGrid) {
                Label("List", systemImage: "list.bullet").tag(false)
                Label("Grid", systemImage: "square.grid.2x2").tag(true)
            }
            Button("Search speech and pictures", systemImage: "text.magnifyingglass") { sheet = .insights }
        }
        .accessibilityIdentifier("media.options")
    }

    private var addMenu: some View {
        Menu("Add media", systemImage: "plus.circle.fill") {
            Section {
                Button("Import from Photos", systemImage: "photo.on.rectangle") { showPhotos = true }
                Button("Import from Files", systemImage: "folder") { showFileImporter = true }
                if Camera.available { Button("Film a clip", systemImage: "camera") { showCamera = true } }
                Button("Choose on your Mac", systemImage: "desktopcomputer") { sheet = .mac }
                Toggle("Add imports at the playhead", systemImage: "timeline.selection", isOn: $placesImports)
            }
            Section {
                Button("Stock search", systemImage: "magnifyingglass.circle") { sheet = .stock }
                Button("Download link", systemImage: "link") { sheet = .link }
            }
            Section {
                if capabilities.generateImage {
                    Button("Generate image", systemImage: "sparkles") { sheet = .generate(.image, nil) }
                }
                if capabilities.generateVoiceSay || capabilities.generateVoiceElevenlabs {
                    Button("Generate voice", systemImage: "waveform") { sheet = .generate(.voice, nil) }
                }
                if capabilities.generateMusic {
                    Button("Generate music", systemImage: "music.note") { sheet = .generate(.music, nil) }
                }
                if capabilities.generateSfx {
                    Button("Add sound effect", systemImage: "speaker.wave.2") { sheet = .generate(.sfx, nil) }
                }
            }
            if let clip = editor.primary, [.video, .audio, .image].contains(clip.kind) {
                Section("Selected clip") {
                    Button("Replace clip", systemImage: "arrow.triangle.2.circlepath") { sheet = .replace(clip) }
                    if clip.kind == .video {
                        Button("Split at shot changes", systemImage: "scissors") { splitScenes(clip) }
                    }
                    Button("Save clip to iPhone", systemImage: "arrow.down.circle") { sheet = .save(clip) }
                }
            }
        }
        .accessibilityIdentifier("media.add")
    }

    // MARK: Actions

    private func open(_ entry: MediaEntry) {
        if multiSelect { if ticked.remove(entry.id) == nil { ticked.insert(entry.id) } } else { sheet = .entry(entry) }
    }

    private func upload(_ urls: [URL], names: [String?] = [], music: Uploads.Song? = nil) {
        let batch = urls.count > 1 ? Uploads.newBatch() : nil
        for (index, url) in urls.enumerated() {
            defer { Uploads.removeInboxCopy(url) }
            do {
                try uploads.enqueue(fileURL: url, suggestedName: names.indices.contains(index) ? names[index] : nil, projectID: editor.id,
                                    place: placesImports, atFlicks: placesImports ? editor.playhead : nil, batch: batch, music: music)
            } catch { show(error) }
        }
    }

    private func show(_ error: any Error) { editor.notice = Editor.Notice(text: error.localizedDescription, isError: true) }

    private func load() async {
        // One question for a word, not for each letter. The Mac reads what is known about every file for each.
        if !search.isEmpty { try? await Task.sleep(for: .milliseconds(200)) }
        guard !Task.isCancelled else { return }
        do {
            let reply = try await editor.link.ask("media.list", ["project": .string(editor.id), "filter": .string(section.rawValue), "search": .string(search)], repeats: true)
            guard !Task.isCancelled else { return }
            entries = (reply["media"].array ?? []).map(MediaEntry.init)
            capabilities = MediaCapabilities(reply["capabilities"])
            missingCount = Int(reply["missing_count"].int ?? 0)
            inFilter = reply["in_filter"].int ?? 0
            error = nil
        } catch { self.error = error.localizedDescription }
        loaded = true
    }

    private func askDeleteTicked() {
        // A file that is gone already would make the Mac refuse all of them.
        ticked.formIntersection(editor.doc.media.keys)
        guard !ticked.isEmpty else { return }
        Task {
            do {
                let answer = try await editor.ask("media.delete_check", ["media": .array(ticked.sorted().map(JSON.string))])
                if let refusal = answer["refusal"].string { editor.notice = Editor.Notice(text: refusal, isError: true) } else { confirmBatchDelete = true }
            } catch { show(error) }
        }
    }

    private func deleteTicked() {
        ticked.formIntersection(editor.doc.media.keys)
        guard !ticked.isEmpty else { return }
        editor.run("edit.media.delete", ["media": .array(ticked.sorted().map(JSON.string))], done: "Removed from the library. Undo brings it back.") { _ in
            ticked.removeAll()
            multiSelect = false
        }
    }

    private func askRemoveMissing() {
        Task {
            do {
                let answer = try await editor.ask("media.missing")
                if let refusal = answer["refusal"].string { editor.notice = Editor.Notice(text: refusal, isError: true); return }
                missing = answer
                confirmRemoveMissing = true
            } catch { show(error) }
        }
    }

    private var removeTitle: String {
        switch missing?["clips"].int ?? 0 {
        case 0: "Remove these missing files from the library?"
        case 1: "Remove these missing files and the 1 clip that uses them?"
        case let clips: "Remove these missing files and the \(clips) clips that use them?"
        }
    }

    private func replaceSheet(_ item: Item) -> some View {
        NavigationStack {
            ReplaceClipSheet(itemId: item.id, editor: editor)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { sheet = nil }
                    }
                }
        }
        .preferredColorScheme(.dark)
    }

    private func splitScenes(_ clip: Item) {
        Task {
            do { _ = try await editor.jobs.start("media.split_scenes", ["project": .string(editor.id), "item": .string(clip.id)]) } catch { show(error) }
        }
    }
}

private struct MediaThumb: View {
    let entry: MediaEntry
    let poster: UIImage?
    let wave: [Double]?
    @State private var slow = false

    var body: some View {
        ZStack {
            Theme.raised
            if let poster {
                Image(uiImage: poster).resizable().scaledToFill()
            } else if let wave {
                CardWaveform(bins: wave).padding(4)
            } else if entry.exists, !entry.isCode, !slow {
                ProgressView().controlSize(.small)
                    .task {
                        // The Mac answers within seconds, or not at all.
                        try? await Task.sleep(for: .seconds(15))
                        slow = !Task.isCancelled
                    }
            } else {
                VStack(spacing: 2) {
                    Image(systemName: entry.missing ? "exclamationmark.triangle" : Theme.symbol(entry.itemKind))
                        .foregroundStyle(entry.missing ? Theme.warning : Theme.tertiary)
                    if slow, entry.exists { Text("Preview failed").font(.system(size: 8)).foregroundStyle(Theme.tertiary).lineLimit(1) }
                }
            }
        }
        .accessibilityHidden(true)
    }
}

extension Editor {
    /// Puts a file on the timeline at the playhead and selects its clip.
    func insert(_ entry: MediaEntry) {
        run("edit.media.insert", ["media": .string(entry.id), "at": .int(playhead)], done: "Added \(entry.name).")
    }
}
