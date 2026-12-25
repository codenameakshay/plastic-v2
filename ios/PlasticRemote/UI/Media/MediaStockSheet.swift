import AVKit
import SwiftUI

struct MediaStockSheet: View {
    let editor: Editor
    let capabilities: MediaCapabilities

    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var kind = "photo"
    @State private var aspect = ""
    @State private var anyLicense = false
    @State private var results: [StockResult] = []
    @State private var note: String?
    @State private var searching = false
    @State private var searchGen = 0
    @State private var error: String?
    @State private var hasSearched = false
    @State private var samples = SamplePlayer()
    @State private var video: StockResult?

    private var kinds: [(String, String)] {
        var list: [(String, String)] = [("photo", "Photos")]
        if capabilities.stockVideo { list.append(("video", "Video")) }
        if capabilities.stockAudio { list += [("audio", "Sound"), ("music", "Music")] }
        return list
    }
    private var isPicture: Bool { kind == "photo" || kind == "video" }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Picker("Type", selection: $kind) {
                    ForEach(kinds, id: \.0) { id, label in Text(label).tag(id) }
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .accessibilityIdentifier("stock.kind")

                if isPicture {
                    Picker("Shape", selection: $aspect) {
                        Text("Any").tag("")
                        Text("Tall").tag("tall")
                        Text("Wide").tag("wide")
                        Text("Square").tag("square")
                    }
                    .pickerStyle(.segmented)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 8)
                }

                List {
                    if let problem = error ?? samples.problem { Text(problem).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
                    ForEach(results) { row($0) }
                    if let note, !results.isEmpty { Text(note).font(.footnote).foregroundStyle(Theme.tertiary).listRowBackground(Color.clear) }
                }
                .scrollContentBackground(.hidden)
                .overlay {
                    if searching {
                        ProgressView("Searching…")
                    } else if error == nil, hasSearched, results.isEmpty {
                        ContentUnavailableView("No matches", systemImage: "magnifyingglass")
                    } else if !hasSearched {
                        ContentUnavailableView(
                            "Search stock media",
                            systemImage: "sparkles.rectangle.stack",
                            description: Text(capabilities.stockVideo ? "Pexels and Openverse are ready on your Mac." : "Add a Pexels key on your Mac to unlock stock video.")
                        )
                    }
                }
            }
            .background(Theme.page)
            .navigationTitle("Stock media")
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $query, prompt: "Search photos, video or sound")
            .onSubmit(of: .search) { Task { await search() } }
            .onChange(of: "\(kind)|\(aspect)|\(anyLicense)") {
                samples.stop()
                results = []
                if hasSearched { Task { await search() } }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Menu("Options", systemImage: "ellipsis.circle") {
                        Toggle("Show every licence", isOn: $anyLicense)
                        Text("Some licences forbid changes or paid work.")
                    }
                }
            }
            .sheet(item: $video) { item in
                VStack(spacing: 12) {
                    if let url = URL(string: item.url) { StockVideo(url: url) }
                    Text(item.credit).font(.footnote).foregroundStyle(Theme.secondary)
                    Button("Add at playhead") { Task { await add(item) } }.buttonStyle(.prominent).controlSize(.large)
                }
                .padding(16)
                .frame(maxHeight: .infinity)
                .background(Theme.page)
                .presentationDetents([.medium, .large])
            }
            .onDisappear { samples.stop() }
        }
    }

    private func row(_ item: StockResult) -> some View {
        HStack(spacing: 12) {
            if isPicture {
                AsyncImage(url: item.thumbnail.flatMap(URL.init(string:))) { $0.resizable().scaledToFill() } placeholder: { Theme.raised }
                    .frame(width: 68, height: 48)
                    .clipShape(.rect(cornerRadius: 6))
                    .overlay {
                        if kind == "video" {
                            Button("Play \(item.title)", systemImage: "play.circle.fill") { video = item }
                                .labelStyle(.iconOnly).font(.title2).foregroundStyle(.white).frame(width: 68, height: 48)
                                .accessibilityIdentifier("stock.play")
                        }
                    }
            } else if let url = URL(string: item.url) {
                Button(samples.playing == item.id ? "Stop" : "Play \(item.title)", systemImage: samples.playing == item.id ? "stop.circle.fill" : "play.circle.fill") {
                    editor.player.pause()
                    samples.toggle(item.id, url)
                }
                .labelStyle(.iconOnly).font(.title2).frame(width: 48, height: 48)
                .accessibilityIdentifier("stock.play")
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(item.title).font(.subheadline.weight(.medium)).lineLimit(1)
                Text([item.source.capitalized, item.dimensions, item.seconds.map { String(format: "%.0f s", $0) }].compactMap { $0 }.joined(separator: " · "))
                    .font(.caption2).foregroundStyle(Theme.tertiary)
                Text(item.credit.isEmpty ? item.license : item.credit).font(.caption2).foregroundStyle(Theme.tertiary).lineLimit(2)
            }
            .contextMenu { Button("Copy credit", systemImage: "doc.on.doc") { UIPasteboard.general.string = item.credit } }
            Spacer(minLength: 0)
            Button("Add") { Task { await add(item) } }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                .accessibilityLabel("Add \(item.title) at the playhead")
                .accessibilityIdentifier("stock.add")
        }
        .buttonStyle(.borderless)
        .listRowBackground(Theme.surface)
    }

    private func search() async {
        let words = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty else { return }
        searchGen &+= 1
        let gen = searchGen
        searching = true
        error = nil
        hasSearched = true
        defer { if searchGen == gen { searching = false } }
        do {
            var params: JSON = ["query": .string(words), "kind": .string(kind), "limit": .int(20), "any_license": .bool(anyLicense)]
            if isPicture, !aspect.isEmpty { params["aspect"] = .string(aspect) }
            let reply = try await editor.link.ask("media.stock_search", params)
            guard searchGen == gen else { return }
            results = (reply["results"].array ?? []).map(StockResult.init).filter { !$0.url.isEmpty }
            note = reply["note"].string
        } catch {
            guard searchGen == gen else { return }
            self.error = error.localizedDescription
            results = []
        }
    }

    private func add(_ item: StockResult) async {
        do {
            _ = try await editor.jobs.start("media.reference_import", [
                "project": .string(editor.id),
                "url": .string(item.url),
                "name": .string(item.libraryName),
                "place": .bool(true),
                "at": .int(editor.playhead),
            ])
            video = nil
            dismiss()
        } catch {
            video = nil
            self.error = error.localizedDescription
        }
    }
}

private struct StockVideo: View {
    let url: URL

    var body: some View {
        Once { AVPlayer(url: url) } content: { player in
            VideoPlayer(player: player)
                .onAppear { player.play() }
                .onDisappear { player.pause() }
        }
    }
}
