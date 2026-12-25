import AVFoundation
import SwiftUI

/// Puts another file in a clip's place. The part to use is set from the picture, as on the Mac.
struct MediaReplaceSheet: View {
    let editor: Editor
    let item: Item

    @Environment(\.dismiss) private var dismiss
    @State private var candidates: [JSON] = []
    @State private var loaded = false
    @State private var chosen: String?
    @State private var start = 0.0
    @State private var error: String?

    private func seconds(_ key: String) -> Double { candidates.first { $0["id"].string == chosen }?[key].int.map(Flicks.seconds) ?? 0 }

    var body: some View {
        NavigationStack {
            List {
                if let chosen {
                    Section {
                        ReplacementPlayer(editor: editor, media: chosen, needed: seconds("needed"), latest: max(0, seconds("duration") - seconds("needed")), start: $start)
                            .id(chosen)
                    } footer: {
                        Text("The clip uses \(clock(start)) to \(clock(start + seconds("needed"))) of this file.")
                    }
                    .listRowBackground(Theme.surface)
                }
                if let error { Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
                Section("Files that are long enough") {
                    ForEach(candidates, id: \.self) { candidate in
                        let id = candidate["id"].string ?? ""
                        Button {
                            start = 0
                            chosen = id
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(candidate["name"].string ?? id).foregroundStyle(Theme.text)
                                    Text(clock(Flicks.seconds(candidate["duration"].int ?? 0))).font(.caption).foregroundStyle(Theme.tertiary)
                                }
                                Spacer()
                                if chosen == id { Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.accent) }
                            }
                            .frame(minHeight: 44)
                        }
                        .accessibilityAddTraits(chosen == id ? .isSelected : [])
                        .accessibilityIdentifier("replace.media.\(id)")
                    }
                }
                .listRowBackground(Theme.surface)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if !loaded {
                    ProgressView()
                } else if candidates.isEmpty {
                    ContentUnavailableView("No replacement", systemImage: "arrow.triangle.2.circlepath",
                                           description: Text(error ?? "Add a file of the same kind that is at least as long as this clip."))
                        .background(Theme.page)
                }
            }
            .navigationTitle("Replace clip")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Replace") { Task { await confirm() } }
                        .disabled(chosen == nil)
                        .accessibilityIdentifier("replace.confirm")
                }
            }
            .task {
                editor.player.pause()
                await load()
            }
        }
    }

    private func load() async {
        do { candidates = try await editor.ask("media.replace_candidates", ["item": .string(item.id)])["candidates"].array ?? [] }
        catch { self.error = error.localizedDescription }
        loaded = true
    }

    private func confirm() async {
        guard let chosen else { return }
        do {
            try await editor.perform("edit.media.replace", ["item": .string(item.id), "media": .string(chosen), "start": .int(Flicks.from(seconds: start))])
            dismiss()
        } catch { self.error = error.localizedDescription }
    }
}

private func clock(_ seconds: Double) -> String {
    guard seconds.isFinite else { return "0:00.0" }
    let tenths = Int(min(max(0, seconds) * 10, Double(Int.max / 2)).rounded())
    return String(format: "%d:%02d.%d", tenths / 600, tenths / 10 % 60, tenths % 10)
}

private struct ReplacementPlayer: View {
    let editor: Editor
    let media: String
    let needed: Double
    /// The last point that still leaves enough of the file.
    let latest: Double
    @Binding var start: Double

    var body: some View {
        Once { SourceSession(project: editor.id, media: media, link: editor.link) } content: { session in
            Player(session: session, needed: needed, latest: latest, start: $start)
        }
        .frame(minHeight: 280)
    }

    private struct Player: View {
        let session: SourceSession
        let needed: Double
        let latest: Double
        @Binding var start: Double
        /// Stops here while the chosen part plays.
        @State private var stop: Double?

        var body: some View {
            VStack(spacing: 8) {
                ZStack {
                    Color.black
                    if session.isVideo {
                        if let still = session.still { Image(uiImage: still).resizable().scaledToFit() }
                        LayerView(layer: session.layer).opacity(session.showsVideo ? 1 : 0)
                    } else { Image(systemName: "waveform").font(.largeTitle).foregroundStyle(Theme.waveform) }
                    if let error = session.error { Text(error).font(.footnote).foregroundStyle(Theme.error).padding() }
                }
                .frame(height: 170)
                .clipShape(.rect(cornerRadius: 8))
                .accessibilityLabel("Replacement picture")
                Slider(value: Binding(get: { session.currentSeconds }, set: { stop = nil; session.seek($0) }), in: 0...max(session.duration, 0.1))
                    .accessibilityLabel("Position in the file")
                    .accessibilityValue(clock(session.currentSeconds))
                    .accessibilityIdentifier("replace.scrub")
                HStack {
                    Button(session.isPlaying ? "Pause" : "Play range", systemImage: session.isPlaying ? "pause.fill" : "play.fill") {
                        if session.isPlaying { session.pause(); return }
                        session.seek(start)
                        session.play()
                        stop = start + needed
                    }
                    .accessibilityIdentifier("replace.playRange")
                    Spacer()
                    Text(clock(session.currentSeconds)).font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
                    Spacer()
                    Button("Start here") { start = min(session.currentSeconds, latest) }
                        .disabled(session.currentSeconds > latest + 0.05)
                        .accessibilityIdentifier("replace.setIn")
                }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                if session.currentSeconds > latest + 0.05 {
                    Text("Not enough of the file is left after this point.").font(.caption).foregroundStyle(Theme.warning)
                }
            }
            .onAppear { session.open() }
            .onDisappear { session.close() }
            .onChange(of: session.currentSeconds) { _, now in
                if let stop, session.isPlaying, now >= stop { self.stop = nil; session.pause() }
            }
        }
    }
}

private struct LayerView: UIViewRepresentable {
    let layer: CALayer

    final class Host: UIView {
        var shown: CALayer?
        override func layoutSubviews() {
            super.layoutSubviews()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            shown?.frame = bounds
            CATransaction.commit()
        }
    }

    func makeUIView(context: Context) -> Host {
        let host = Host()
        host.isUserInteractionEnabled = false
        host.shown = layer
        host.layer.addSublayer(layer)
        return host
    }

    func updateUIView(_ host: Host, context: Context) {}
}
