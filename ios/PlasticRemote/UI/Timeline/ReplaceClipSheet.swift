import AVFoundation
import SwiftUI

/// Puts another file in a clip's place: choose it, watch it, and set where the part to use starts.
struct ReplaceClipSheet: View {
    let itemId: String
    let editor: Editor
    let store: TimelineStore
    @State private var candidates: [JSON] = []
    @State private var chosen: String?
    @State private var needed = 0.0
    @State private var start = 0.0
    @State private var loading = true
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    /// The latest start that leaves enough of the source.
    private var latest: Double {
        let length = candidates.first { $0["id"].string == chosen }?["duration"].int ?? 0
        return max(0, Flicks.seconds(length) - needed)
    }

    var body: some View {
        List {
            if loading {
                ProgressView()
            } else if let problem {
                Text(problem).foregroundStyle(Theme.error)
            } else if candidates.isEmpty {
                Text("No media files are long enough to replace this clip.").foregroundStyle(Theme.tertiary)
            } else {
                if let chosen {
                    Section {
                        Once { SourceSession(project: editor.id, media: chosen, link: editor.link) } content: { session in
                            ReplacePlayer(session: session, needed: needed, latest: latest, start: $start)
                        }
                        .id(chosen)
                        Button("Replace clip") {
                            store.run(editor, "edit.timeline.replace", [
                                "item": .string(itemId),
                                "media": .string(chosen),
                                "start": .int(Flicks.from(seconds: start)),
                            ], label: "Replace clip")
                            dismiss()
                        }
                        .buttonStyle(.prominent)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("replace.confirm")
                    }
                }
                Section("Choose media") {
                    ForEach(Array(candidates.enumerated()), id: \.offset) { _, entry in
                        let id = entry["id"].string ?? ""
                        Button {
                            chosen = id
                            start = 0
                        } label: {
                            HStack {
                                Text(entry["name"].string ?? id)
                                Spacer()
                                if chosen == id { Image(systemName: "checkmark").foregroundStyle(Theme.accent) }
                            }
                        }
                        .accessibilityAddTraits(chosen == id ? .isSelected : [])
                    }
                }
            }
        }
        .navigationTitle("Replace clip")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { editor.player.pause() }
        .task {
            do {
                let reply = try await editor.ask("timeline.replace_candidates", ["item": .string(itemId)])
                candidates = reply["candidates"].array ?? []
                needed = reply["needed_secs"].double ?? 0
                chosen = candidates.first?["id"].string
            } catch { problem = error.localizedDescription }
            loading = false
        }
    }
}

private struct ReplacePlayer: View {
    @Bindable var session: SourceSession
    let needed: Double
    let latest: Double
    @Binding var start: Double
    @State private var playsRange = false

    var body: some View {
        VStack(spacing: 10) {
            ZStack {
                Color.black
                if session.isVideo {
                    if let still = session.still { Image(uiImage: still).resizable().scaledToFit() }
                    SourceSurface(layer: session.layer).opacity(session.showsVideo ? 1 : 0)
                    if session.still == nil, !session.showsVideo, session.error == nil { ProgressView() }
                } else {
                    Image(systemName: "waveform").font(.largeTitle).foregroundStyle(Theme.waveform)
                }
                if let error = session.error { Text(error).font(.caption).foregroundStyle(Theme.error).padding() }
            }
            .frame(height: 190)
            .clipShape(.rect(cornerRadius: 10))
            .contentShape(.rect)
            .onTapGesture { toggle() }
            .accessibilityElement()
            .accessibilityLabel("Source picture")
            .accessibilityIdentifier("replace.picture")

            Slider(value: Binding(get: { session.currentSeconds }, set: { playsRange = false; session.seek($0) }), in: 0...max(session.duration, 0.001))
                .accessibilityLabel("Source position")
                .accessibilityValue(String(format: "%.2f seconds", session.currentSeconds))
                .accessibilityIdentifier("replace.scrub")

            HStack(spacing: 4) {
                Button(session.isPlaying ? "Pause" : "Play", systemImage: session.isPlaying ? "pause.fill" : "play.fill") { toggle() }
                    .labelStyle(.iconOnly).font(.title3).frame(width: 44, height: 44)
                    .accessibilityIdentifier("replace.play")
                Button("Back 1 second", systemImage: "gobackward") { step(-1) }
                    .labelStyle(.iconOnly).frame(width: 44, height: 44)
                    .accessibilityIdentifier("replace.back")
                Button("Forward 1 second", systemImage: "goforward") { step(1) }
                    .labelStyle(.iconOnly).frame(width: 44, height: 44)
                    .accessibilityIdentifier("replace.forward")
                Menu(String(format: "%g×", session.speed)) {
                    ForEach(session.speeds, id: \.self) { speed in Button(String(format: "%g×", speed)) { session.speed = speed } }
                }
                .frame(minWidth: 44, minHeight: 44)
                .accessibilityLabel("Speed")
                if session.hasAudio {
                    Button(session.muted ? "Unmute" : "Mute", systemImage: session.muted ? "speaker.slash" : "speaker.wave.2") { session.muted.toggle() }
                        .labelStyle(.iconOnly).frame(width: 44, height: 44)
                }
                Spacer()
                Text(String(format: "%.2f / %.2fs", session.currentSeconds, session.duration)).font(.caption.monospacedDigit()).foregroundStyle(Theme.secondary)
                    .lineLimit(1).minimumScaleFactor(0.7)
            }

            HStack(spacing: 10) {
                Button("Start here") { start = min(session.currentSeconds, latest) }
                    .disabled(session.currentSeconds > latest + 0.001)
                    .accessibilityIdentifier("replace.start")
                Button("Play this part") {
                    session.seek(start)
                    session.play()
                    playsRange = true
                }
                .accessibilityIdentifier("replace.play_part")
            }
            .buttonStyle(.bordered)
            .frame(minHeight: 44)

            Text(session.currentSeconds > latest + 0.001
                 ? "Not enough of the source is left after this point."
                 : String(format: "Uses %.2fs to %.2fs", start, start + needed))
                .font(.caption.monospacedDigit())
                .foregroundStyle(session.currentSeconds > latest + 0.001 ? Theme.warning : Theme.secondary)
        }
        .buttonStyle(.borderless) // Otherwise a tap on the row runs every button in it.
        .onAppear { session.open() }
        .onDisappear { session.close() }
        .onChange(of: session.currentSeconds) { _, now in
            if playsRange, session.isPlaying, now >= start + needed { session.pause(); playsRange = false }
        }
    }

    private func step(_ seconds: Double) {
        playsRange = false
        session.seek(session.currentSeconds + seconds)
    }

    private func toggle() {
        playsRange = false
        session.toggle()
    }
}

private struct SourceSurface: UIViewRepresentable {
    let layer: AVSampleBufferDisplayLayer

    final class Host: UIView {
        var video: CALayer?
        override func layoutSubviews() {
            super.layoutSubviews()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            video?.frame = bounds
            CATransaction.commit()
        }
    }

    func makeUIView(context: Context) -> Host {
        let host = Host()
        host.isUserInteractionEnabled = false
        host.video = layer
        host.layer.addSublayer(layer)
        return host
    }

    func updateUIView(_ host: Host, context: Context) {}
}
