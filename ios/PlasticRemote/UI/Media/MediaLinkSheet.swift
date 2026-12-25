import SwiftUI

struct MediaLinkSheet: View {
    private enum Want: String, CaseIterable { case media = "Video or file", sound = "Sound only", page = "Picture of the page" }

    let editor: Editor
    let capabilities: MediaCapabilities

    @Environment(\.dismiss) private var dismiss
    @State private var urlText = ""
    @State private var want = Want.media
    @State private var height: Int64 = 0
    @State private var fullPage = false
    @State private var dark = false
    @State private var inspected: JSON?
    /// The look-up whose answer still counts. Cancel and a new link end the old one.
    @State private var lookup: UUID?
    /// Its job on the Mac.
    @State private var job: String?
    @State private var busy = false
    @State private var error: String?
    @State private var placeAtPlayhead = false

    private var url: String { urlText.trimmingCharacters(in: .whitespacesAndNewlines) }
    /// Only the Mac's supported sites offer sound or a smaller picture.
    private var isSite: Bool { inspected?["platform"].bool == true }

    var body: some View {
        NavigationStack {
            Form {
                Section("Link") {
                    TextField("https://…", text: $urlText)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.URL)
                        .submitLabel(.go)
                        .onSubmit(inspect)
                        .onChange(of: urlText) { forget() }
                        .accessibilityIdentifier("link.urlField")
                    if lookup == nil {
                        HStack {
                            Button("Check link", action: inspect).disabled(url.isEmpty).accessibilityIdentifier("link.inspect")
                            Spacer()
                            PasteButton(payloadType: String.self) { texts in
                                guard let text = texts.first else { return }
                                Task { @MainActor in urlText = text }
                            }
                        }
                        .buttonStyle(.borderless)
                        .frame(minHeight: 44)
                    } else {
                        HStack {
                            ProgressView()
                            Text("Checking…").foregroundStyle(Theme.secondary)
                            Spacer()
                            Button("Cancel", action: forget).buttonStyle(.borderless).accessibilityIdentifier("link.cancel")
                        }
                        .frame(minHeight: 44)
                    }
                }
                .listRowBackground(Theme.surface)

                if let inspected {
                    Section("Found") {
                        if let picture = inspected["thumbnail"].string.flatMap(URL.init(string:)) {
                            AsyncImage(url: picture) { $0.resizable().scaledToFit() } placeholder: { Theme.raised }
                                .frame(maxWidth: .infinity).frame(height: 150)
                                .clipShape(.rect(cornerRadius: 8))
                                .accessibilityHidden(true)
                        }
                        Text(inspected["title"].string ?? "Video").font(.headline)
                        if let seconds = inspected["duration"].double {
                            LabeledContent("Length", value: Duration.seconds(seconds).formatted(.time(pattern: .minuteSecond)))
                        }
                    }
                    .listRowBackground(Theme.surface)
                    Section {
                        Picker("Get", selection: $want) {
                            ForEach(Want.allCases.filter { $0 != .sound || isSite }, id: \.self) { Text($0.rawValue).tag($0) }
                        }
                        .accessibilityIdentifier("link.want")
                        if want == .media, isSite {
                            Picker("Largest picture", selection: $height) {
                                Text("Best").tag(Int64(0))
                                ForEach(capabilities.downloadHeights, id: \.self) { Text("\($0)p").tag($0) }
                            }
                        }
                        if want == .page {
                            Toggle("The whole page", isOn: $fullPage)
                            Toggle("Dark page", isOn: $dark)
                        } else {
                            Toggle("Add at playhead", isOn: $placeAtPlayhead)
                        }
                        Button(want == .page ? "Take picture" : "Download into project") { Task { await fetch() } }
                            .buttonStyle(.prominent)
                            .disabled(busy)
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("link.import")
                    }
                    .listRowBackground(Theme.surface)
                }

                if let error { Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Download link")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
            .onChange(of: editor.jobs.job(job)) { _, now in if let now { take(now) } }
            .onDisappear(perform: forget)
        }
    }

    private func forget() {
        if let running = editor.jobs.job(job), running.isRunning { editor.jobs.cancel(running) }
        (lookup, job, inspected) = (nil, nil, nil)
        want = .media
    }

    private func inspect() {
        guard !url.isEmpty else { return }
        forget()
        error = nil
        let mine = UUID(), params: JSON = ["url": .string(url)]
        lookup = mine
        Task {
            do {
                let started = try await editor.jobs.start("media.reference_inspect", params)
                MediaWork.shared.dismiss(started.id) // This sheet shows it.
                guard lookup == mine else { editor.jobs.cancel(started); return }
                job = started.id
                // It may be done before the phone knows its ID.
                if let now = editor.jobs.job(started.id) { take(now) }
            } catch {
                guard lookup == mine else { return }
                self.error = error.localizedDescription
                lookup = nil
            }
        }
    }

    private func take(_ now: Job) {
        guard now.id == job, !now.isRunning else { return }
        if now.isDone { inspected = now.result }
        if now.isFailed { error = now.detail }
        (lookup, job) = (nil, nil)
    }

    private func fetch() async {
        busy = true
        error = nil
        defer { busy = false }
        var params: JSON = ["project": .string(editor.id), "url": .string(url)]
        do {
            if want == .page {
                params["full_page"] = .bool(fullPage)
                params["theme"] = dark ? "dark" : "light"
                _ = try await editor.jobs.start("media.capture_page", params)
            } else {
                params["place"] = .bool(placeAtPlayhead)
                params["at"] = .int(editor.playhead)
                params["audio_only"] = .bool(want == .sound)
                if height > 0, want == .media { params["max_height"] = .int(height) }
                if let title = inspected?["title"].string { params["name"] = .string(title) }
                _ = try await editor.jobs.start("media.reference_import", params)
            }
            dismiss()
        } catch { self.error = error.localizedDescription }
    }
}
