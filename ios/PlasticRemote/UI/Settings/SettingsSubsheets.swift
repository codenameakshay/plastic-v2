import SwiftUI

struct DoctorSheet: View {
    let link: MacLink

    @Environment(\.dismiss) private var dismiss
    @State private var report: DoctorReport?
    @State private var showPaths = false
    @State private var error: String?
    @State private var loading = true
    @State private var jobs: JobStore
    @State private var activeJobID: String?

    init(link: MacLink) {
        self.link = link
        _jobs = State(initialValue: JobStore(link: link))
    }

    var body: some View {
        NavigationStack {
            List {
                if let report {
                    Section {
                        HStack(spacing: 12) {
                            Image(systemName: report.ok ? "checkmark.seal.fill" : "exclamationmark.triangle.fill")
                                .font(.title2)
                                .foregroundStyle(report.ok ? Theme.waveform : Theme.warning)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(report.ok ? "All required tools are ready" : "Some Mac tools need attention")
                                    .font(.headline)
                                if !report.setup.isEmpty {
                                    Text(report.setup).font(.caption).foregroundStyle(Theme.tertiary)
                                }
                            }
                        }
                        .padding(.vertical, 4)
                    }
                    .listRowBackground(Theme.surface)

                    Section("Checks") {
                        ForEach(report.checks) { check in
                            VStack(alignment: .leading, spacing: 6) {
                                HStack {
                                    Image(systemName: check.ok ? "checkmark.circle.fill" : (check.required ? "xmark.circle.fill" : "minus.circle.fill"))
                                        .foregroundStyle(check.ok ? Theme.waveform : (check.required ? Theme.error : Theme.warning))
                                        .accessibilityLabel(check.ok ? "Installed" : "Missing")
                                    Text(check.name).font(.subheadline.weight(.medium))
                                    Spacer()
                                    Text(check.summary).font(.caption).foregroundStyle(Theme.tertiary)
                                }
                                if let fix = check.fix, !fix.isEmpty {
                                    Text(fix).font(.caption).foregroundStyle(Theme.secondary)
                                }
                                if showPaths, let detail = check.detail, !detail.isEmpty {
                                    Text(detail).font(.caption2.monospaced()).foregroundStyle(Theme.tertiary)
                                }
                            }
                            .padding(.vertical, 2)
                        }
                    }
                    .listRowBackground(Theme.surface)

                    Section {
                        Button("Update the video downloader", systemImage: "arrow.down.circle") { Task { await updateDownloader() } }
                            .disabled(jobs.job(activeJobID)?.isRunning == true)
                            .accessibilityIdentifier("doctor.updateDownloader")
                        if let job = jobs.job(activeJobID) { JobRow(job: job, store: jobs) }
                        if let error { Text(error).font(.caption).foregroundStyle(Theme.error) }
                    } footer: {
                        Text("Do this when links from a site stop working.")
                    }
                    .listRowBackground(Theme.surface)

                    Section {
                        Toggle("Show Mac paths", isOn: $showPaths)
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if loading && report == nil {
                    ProgressView("Checking tools on your Mac…")
                } else if let error, report == nil {
                    ContentUnavailableView("Couldn't check tools", systemImage: "wrench.and.screwdriver", description: Text(error))
                }
            }
            .navigationTitle("Tools Check")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Button("Recheck", systemImage: "arrow.clockwise") { Task { await load() } }
                        .disabled(loading)
                        .accessibilityIdentifier("doctor.recheck")
                }
            }
            .onAppear { link.listen("doctor_sheet", event: { jobs.take($0) }, online: { Task { await jobs.load() } }) }
            .onDisappear { link.stopListening("doctor_sheet") }
            .onChange(of: jobs.job(activeJobID)?.isDone) { _, done in if done == true { Task { await load() } } }
            .task { await load() }
        }
    }

    private func updateDownloader() async {
        do { activeJobID = try await jobs.start("settings.update_downloader", [:]).id } catch { self.error = error.localizedDescription }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            report = DoctorReport(try await link.ask("settings.doctor", repeats: true))
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct ShortcutsSheet: View {
    let link: MacLink

    @Environment(\.dismiss) private var dismiss
    @State private var rows: [ShortcutRow] = []
    @State private var query = ""
    @State private var error: String?
    @State private var loading = true

    private var grouped: [(group: String, items: [ShortcutRow])] {
        let filtered = query.isEmpty ? rows : rows.filter {
            $0.label.localizedStandardContains(query) || $0.key.localizedStandardContains(query) || $0.group.localizedStandardContains(query)
        }
        var order: [String] = []
        var map: [String: [ShortcutRow]] = [:]
        for row in filtered {
            if map[row.group] == nil { order.append(row.group) }
            map[row.group, default: []].append(row)
        }
        return order.map { ($0, map[$0] ?? []) }
    }

    var body: some View {
        NavigationStack {
            List {
                ForEach(grouped, id: \.group) { section in
                    Section(section.group) {
                        ForEach(section.items) { row in
                            HStack {
                                Text(row.label)
                                Spacer()
                                if !row.key.isEmpty {
                                    Text(row.key)
                                        .font(.caption.monospaced())
                                        .padding(.horizontal, 8).padding(.vertical, 3)
                                        .background(Theme.raised, in: RoundedRectangle(cornerRadius: 6))
                                        .foregroundStyle(Theme.secondary)
                                }
                            }
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .searchable(text: $query, prompt: "Search shortcuts")
            .overlay {
                if loading && rows.isEmpty { ProgressView() }
                else if let error, rows.isEmpty {
                    ContentUnavailableView("Couldn't load shortcuts", systemImage: "keyboard", description: Text(error))
                } else if grouped.isEmpty {
                    ContentUnavailableView("No matches", systemImage: "magnifyingglass")
                }
            }
            .navigationTitle("Mac Shortcuts")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .task { await load() }
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            let reply = try await link.ask("settings.shortcuts", repeats: true)
            rows = (reply["shortcuts"].array ?? []).map {
                ShortcutRow(group: $0["group"].string ?? "Other", label: $0["label"].string ?? "", key: $0["key"].string ?? "")
            }
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct DocsSheet: View {
    let link: MacLink
    var initialTopic: String? = nil

    var body: some View {
        NavigationStack {
            DocsContentView(link: link, initialTopic: initialTopic, isRoot: true)
        }
    }
}

private struct DocsContentView: View {
    let link: MacLink
    var initialTopic: String? = nil
    var isRoot: Bool

    @Environment(\.dismiss) private var dismiss
    @State private var markdown = ""
    @State private var topics: [String] = []
    @State private var error: String?
    @State private var loading = true

    var body: some View {
        List {
            if !topics.isEmpty && initialTopic == nil {
                Section("Guides") {
                    ForEach(topics, id: \.self) { topic in
                        NavigationLink(topic.capitalized) {
                            DocsContentView(link: link, initialTopic: topic, isRoot: false)
                        }
                    }
                }
                .listRowBackground(Theme.surface)
            }
            if !markdown.isEmpty {
                Section {
                    Text(markdown)
                        .font(.callout)
                        .foregroundStyle(Theme.secondary)
                        .textSelection(.enabled)
                }
                .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .overlay {
            if loading && markdown.isEmpty { ProgressView("Loading guide…") }
            else if let error, markdown.isEmpty {
                ContentUnavailableView("Couldn't load help", systemImage: "book", description: Text(error))
            }
        }
        .navigationTitle(initialTopic?.capitalized ?? "Help")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if isRoot {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
        }
        .task { await load() }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            let params: JSON = initialTopic.map { ["topic": .string($0)] } ?? [:]
            let reply = try await link.ask("docs.get", params, repeats: true)
            let text = reply["markdown"].string ?? ""
            markdown = text
            if initialTopic == nil {
                topics = text.split(separator: "\n")
                    .compactMap { $0.hasPrefix("- ") ? String($0.dropFirst(2)).trimmingCharacters(in: .whitespaces) : nil }
            }
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct JobsSheet: View {
    let link: MacLink
    @State private var store: JobStore
    @State private var exports: [MacExport] = []
    @State private var error: String?

    @Environment(\.dismiss) private var dismiss

    init(link: MacLink) {
        self.link = link
        _store = State(initialValue: JobStore(link: link))
    }

    var body: some View {
        NavigationStack {
            List {
                ForEach(store.jobs.reversed()) { job in
                    JobRow(job: job, store: store)
                        .listRowBackground(Theme.surface)
                }
                if !exports.isEmpty {
                    Section("Exports started on the Mac") {
                        ForEach(exports) { export in exportRow(export) }
                    }
                    .listRowBackground(Theme.surface)
                }
                if let error { Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if store.jobs.isEmpty && exports.isEmpty && error == nil {
                    ContentUnavailableView("No background jobs", systemImage: "clock.badge.checkmark", description: Text("Long tasks like exports, proxies and previews appear here."))
                }
            }
            .navigationTitle("Jobs")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Button("Refresh", systemImage: "arrow.clockwise") { Task { await load() } }
                }
            }
            .onAppear {
                link.listen("jobs_sheet", event: { store.take($0) }, online: { Task { await load() } })
            }
            .onDisappear { link.stopListening("jobs_sheet") }
            .task {
                await load()
                // These are not jobs of the remote service, so no event tells about them.
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(3))
                    if exports.contains(where: \.isRunning) { await loadExports() }
                }
            }
        }
    }

    private func exportRow(_ export: MacExport) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(export.name).font(.subheadline.weight(.medium)).lineLimit(1)
                if export.isRunning, let percent = export.percent { ProgressView(value: min(max(percent, 0), 100), total: 100) }
                Text("\(export.project) · \(export.status)").font(.caption).foregroundStyle(Theme.tertiary).lineLimit(2)
            }
            Spacer(minLength: 0)
            if export.isRunning {
                Button("Cancel", systemImage: "xmark.circle.fill") { Task { await cancel(export) } }
                    .labelStyle(.iconOnly).buttonStyle(.borderless).frame(width: 44, height: 44)
                    .accessibilityLabel("Cancel \(export.name)")
                    .accessibilityIdentifier("jobs.cancelExport.\(export.id)")
            }
        }
    }

    private func load() async {
        await store.load()
        await loadExports()
    }

    private func loadExports() async {
        do {
            exports = (try await link.ask("settings.mac_exports", repeats: true)["exports"].array ?? []).map(MacExport.init)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func cancel(_ export: MacExport) async {
        do {
            _ = try await link.ask("settings.cancel_mac_export", ["id": .string(export.id)])
            await loadExports()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct FontsSheet: View {
    let link: MacLink

    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var category = "all"
    @State private var fonts: [FontFamilyRow] = []
    @State private var loading = false
    @State private var error: String?
    @State private var jobs: JobStore
    @State private var activeJobID: String?

    private let categories = [("all", "All"), ("sans-serif", "Sans"), ("serif", "Serif"), ("display", "Display"), ("handwriting", "Hand"), ("monospace", "Mono")]

    init(link: MacLink) {
        self.link = link
        _jobs = State(initialValue: JobStore(link: link))
    }

    var body: some View {
        NavigationStack {
            List {
                if let job = jobs.job(activeJobID) {
                    Section("Installing") {
                        JobRow(job: job, store: jobs)
                    }
                    .listRowBackground(Theme.surface)
                }
                Section {
                    Picker("Category", selection: $category) {
                        ForEach(categories, id: \.0) { id, label in
                            Text(label).tag(id)
                        }
                    }
                    .pickerStyle(.segmented)
                }
                .listRowBackground(Color.clear)

                Section("Google Fonts") {
                    ForEach(fonts) { font in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(font.name).font(.headline)
                                Text("\(font.category.capitalized) · \(font.styles.count) styles")
                                    .font(.caption).foregroundStyle(Theme.tertiary)
                            }
                            Spacer()
                            Button("Install") { Task { await install(font) } }
                                .buttonStyle(.borderedProminent)
                                .controlSize(.small)
                                .frame(minHeight: 44)
                                .accessibilityIdentifier("font.install.\(font.name)")
                        }
                    }
                }
                .listRowBackground(Theme.surface)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .searchable(text: $query, prompt: "Search fonts (e.g. Poppins)")
            .onSubmit(of: .search) { Task { await search() } }
            .onChange(of: category) { _, _ in Task { await search() } }
            .overlay {
                if loading && fonts.isEmpty { ProgressView("Searching Google Fonts…") }
                else if let error, fonts.isEmpty {
                    ContentUnavailableView("Couldn't search fonts", systemImage: "textformat", description: Text(error))
                } else if !loading && fonts.isEmpty {
                    ContentUnavailableView("No fonts found", systemImage: "textformat")
                }
            }
            .navigationTitle("Fonts")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .onAppear { link.listen("fonts_sheet", event: { jobs.take($0) }, online: { Task { await jobs.load() } }) }
            .onDisappear { link.stopListening("fonts_sheet") }
            .task { await search() }
        }
    }

    private func search() async {
        loading = true
        defer { loading = false }
        do {
            var params: JSON = ["limit": .int(30)]
            if !query.trimmingCharacters(in: .whitespaces).isEmpty { params["query"] = .string(query) }
            if category != "all" { params["category"] = .string(category) }
            let reply = try await link.ask("fonts.search", params)
            fonts = (reply["fonts"].array ?? reply["families"].array ?? reply["results"].array ?? []).map(FontFamilyRow.init)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func install(_ font: FontFamilyRow) async {
        do {
            let job = try await jobs.start("fonts.install", ["family": .string(font.name)])
            activeJobID = job.id
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct LicensesSheet: View {
    let licenses: [LicenseEntry]

    var body: some View {
        List {
            ForEach(licenses) { entry in
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text(entry.name).font(.headline)
                        Spacer()
                        Text(entry.license).font(.caption.monospaced()).foregroundStyle(Theme.tertiary)
                    }
                    Text(entry.note).font(.caption).foregroundStyle(Theme.secondary)
                }
                .padding(.vertical, 2)
                .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .navigationTitle("Licences")
        .navigationBarTitleDisplayMode(.inline)
    }
}
