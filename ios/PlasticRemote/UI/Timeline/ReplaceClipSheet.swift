import AVFoundation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Single sheet to replace a video, picture or sound clip from Photos, Files or the project's media.
struct ReplaceClipSheet: View {
    let itemId: String
    let editor: Editor
    var store: TimelineStore? = nil

    @State private var art: ArtStore
    @State private var uploads = Uploads.shared
    @State private var candidates: [JSON] = []
    @State private var chosen: String?
    @State private var needed = 0.0
    @State private var clipKind = "video"
    @State private var hasAudioOverride = false
    @State private var start = 0.0
    @State private var loading = true
    @State private var replacing = false
    @State private var problem: String?
    @State private var showPhotos = false
    @State private var showFiles = false
    @State private var photo: PhotosPickerItem?
    /// Upload ID whose file replaces this clip as soon as the Mac finishes saving it.
    @State private var waiting: String?
    @Environment(\.dismiss) private var dismiss

    init(itemId: String, editor: Editor, store: TimelineStore? = nil) {
        self.itemId = itemId
        self.editor = editor
        self.store = store
        _art = State(initialValue: ArtStore(link: editor.link))
    }

    private var resolvedKind: Item.Kind {
        editor.doc.item(itemId)?.kind ?? Item.Kind(rawValue: clipKind) ?? .video
    }

    private var chosenEntry: JSON? {
        candidates.first { $0["id"].string == chosen }
    }

    private var chosenDuration: Double {
        chosenEntry?["duration"].int.map(Flicks.seconds) ?? 0
    }

    private var chosenTooShort: Bool {
        chosenEntry?["too_short"].bool ?? (resolvedKind != .image && needed > 0 && chosenDuration < needed)
    }

    /// The latest start that leaves enough of the source. Shorter files start at 0 so the clip gets the full new length.
    private var latest: Double {
        chosenTooShort ? 0 : max(0, chosenDuration - needed)
    }

    private var photosFilter: PHPickerFilter {
        resolvedKind == .image ? .images : .videos
    }

    private var fileTypes: [UTType] {
        switch resolvedKind {
        case .image: [.image]
        case .audio: [.audio, .movie, .video]
        default: [.movie, .video]
        }
    }

    var body: some View {
        List {
            Section("From this iPhone") {
                UploadQueueBar(uploads: uploads, projectID: editor.id)
                HStack(spacing: 10) {
                    if resolvedKind != .audio {
                        Button {
                            showPhotos = true
                        } label: {
                            Label("Photos", systemImage: "photo.on.rectangle")
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                        .disabled(replacing || waiting != nil)
                        .accessibilityIdentifier("replace.photos")
                    }

                    Button {
                        showFiles = true
                    } label: {
                        Label("Files", systemImage: "folder")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .disabled(replacing || waiting != nil)
                    .accessibilityIdentifier("replace.files")
                }
                if waiting != nil {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text("Uploading… this clip will be replaced as soon as it arrives. Keep this page open.")
                            .font(.caption)
                            .foregroundStyle(Theme.secondary)
                    }
                }
            }
            .listRowBackground(Theme.surface)

            if let problem {
                Section {
                    Text(problem)
                        .font(.footnote)
                        .foregroundStyle(Theme.error)
                }
                .listRowBackground(Theme.surface)
            }

            if loading {
                ProgressView()
                    .listRowBackground(Theme.surface)
            } else {
                if let chosen {
                    Section {
                        if resolvedKind == .image {
                            ImagePreview(editor: editor, art: art, media: chosen)
                        } else {
                            Once { SourceSession(project: editor.id, media: chosen, link: editor.link) } content: { session in
                                ReplacePlayer(session: session, needed: needed, latest: latest, tooShort: chosenTooShort, start: $start)
                            }
                            .id(chosen)
                        }

                        if hasAudioOverride {
                            Text("This clip's old sound was cleaned or detached. Replacing it uses the new file's own sound.")
                                .font(.caption)
                                .foregroundStyle(Theme.secondary)
                        }

                        Button(replacing ? "Replacing…" : "Replace clip") {
                            Task { await replace(with: chosen, start: resolvedKind == .image || chosenTooShort ? 0 : start) }
                        }
                        .buttonStyle(.prominent)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .disabled(replacing || waiting != nil)
                        .accessibilityIdentifier("replace.confirm")
                    }
                    .listRowBackground(Theme.surface)
                }

                Section("In this project") {
                    if candidates.isEmpty {
                        Text("No matching files in this project yet. Pick one from Photos or Files above.")
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                    } else {
                        ForEach(Array(candidates.enumerated()), id: \.offset) { _, entry in
                            let id = entry["id"].string ?? ""
                            let dur = entry["duration"].int.map(Flicks.seconds)
                            let short = entry["too_short"].bool ?? false
                            Button {
                                chosen = id
                                start = 0
                                problem = nil
                            } label: {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(entry["name"].string ?? id)
                                            .foregroundStyle(Theme.text)
                                        if let dur, resolvedKind != .image {
                                            Text(Self.durationSummary(duration: dur, needed: needed, tooShort: short))
                                                .font(.caption)
                                                .foregroundStyle(short ? Theme.warning : Theme.tertiary)
                                        } else {
                                            Text("Picture")
                                                .font(.caption)
                                                .foregroundStyle(Theme.tertiary)
                                        }
                                    }
                                    Spacer()
                                    if chosen == id {
                                        Image(systemName: "checkmark.circle.fill")
                                            .foregroundStyle(Theme.accent)
                                    }
                                }
                                .frame(minHeight: 44)
                                .contentShape(.rect)
                            }
                            .buttonStyle(.tap)
                            .accessibilityAddTraits(chosen == id ? .isSelected : [])
                            .accessibilityIdentifier("replace.media.\(id)")
                        }
                    }
                }
                .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .navigationTitle("Replace clip")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { editor.player.pause() }
        .task { await load() }
        .photosPicker(isPresented: $showPhotos, selection: $photo, matching: photosFilter, preferredItemEncoding: .current)
        .fileImporter(isPresented: $showFiles, allowedContentTypes: fileTypes) { result in
            do {
                let url = try result.get()
                problem = nil
                waiting = try uploads.enqueue(fileURL: url, projectID: editor.id)
            } catch {
                problem = error.localizedDescription
            }
        }
        .onChange(of: photo) { _, item in
            guard let item else { return }
            photo = nil
            problem = nil
            Task {
                waiting = await uploads.enqueue(photos: [item], projectID: editor.id).first
                if waiting == nil {
                    problem = "Couldn't start uploading that item. Try choosing it again."
                }
            }
        }
        .onChange(of: uploads.lastFinished?.seq) { _, _ in
            guard let result = uploads.lastFinished?.result,
                  let waiting,
                  result["id"].string == waiting,
                  let media = result["media_id"].string else {
                // Another file is there now. It can be the one that failed here and was sent again.
                Task { await load() }
                return
            }
            self.waiting = nil
            Task { await replace(with: media, start: 0) }
        }
        .onChange(of: uploads.items.first { $0.id == waiting }?.state) { _, state in
            guard waiting != nil, let stopped = Self.stopped(state) else { return }
            waiting = nil
            problem = stopped
        }
    }

    private func load() async {
        do {
            let reply = try await editor.ask("timeline.replace_candidates", ["item": .string(itemId)])
            candidates = reply["candidates"].array ?? []
            needed = reply["needed_secs"].double ?? 0
            clipKind = reply["kind"].string ?? clipKind
            hasAudioOverride = reply["has_audio_override"].bool ?? false
            if chosen == nil || !candidates.contains(where: { $0["id"].string == chosen }) {
                chosen = candidates.first?["id"].string
            }
        } catch {
            problem = error.localizedDescription
        }
        loading = false
    }

    private func replace(with mediaId: String, start: Double) async {
        replacing = true
        problem = nil
        defer { replacing = false }
        do {
            try await editor.perform("edit.timeline.replace", [
                "item": .string(itemId),
                "media": .string(mediaId),
                "start": .int(Flicks.from(seconds: start)),
                "allow_shorter": .bool(true),
                "use_new_audio": .bool(true),
                "close_gaps": .bool(editor.timeline.closesGaps),
            ])
            editor.notice = Editor.Notice(text: "Clip replaced. The old file stays in your project.")
            dismiss()
        } catch is MacLink.Offline {
            editor.notice = Editor.Notice(text: "Queued to replace when your Mac reconnects.")
            dismiss()
        } catch {
            problem = error.localizedDescription
            await load()
        }
    }

    /// Why the upload will not replace the clip any more, or nil while it still can.
    nonisolated static func stopped(_ state: Uploads.State?) -> String? {
        switch state {
        case nil: "The upload was cancelled, so the clip stays as it is."
        case .failed: "That file did not reach your Mac. Choose it again, or try another one."
        default: nil
        }
    }

    nonisolated static func clock(_ seconds: Double) -> String {
        guard seconds.isFinite else { return "0:00.0" }
        let tenths = Int(min(max(0, seconds) * 10, Double(Int.max / 2)).rounded())
        return String(format: "%d:%02d.%d", tenths / 600, tenths / 10 % 60, tenths % 10)
    }

    nonisolated static func durationSummary(duration: Double, needed: Double, tooShort: Bool) -> String {
        if tooShort {
            return "Has \(clock(duration)) · needs \(clock(needed)) · Clip will shorten"
        }
        return clock(duration)
    }
}

private struct ImagePreview: View {
    let editor: Editor
    let art: ArtStore
    let media: String

    var body: some View {
        ZStack {
            Theme.raised
            if let poster = art.mediaPoster(project: editor.id, media: media, version: "replace-\(media)") {
                Image(uiImage: poster).resizable().scaledToFit()
            } else {
                Image(systemName: "photo").font(.largeTitle).foregroundStyle(Theme.tertiary)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 160, maxHeight: 190)
        .clipShape(.rect(cornerRadius: 10))
        .accessibilityLabel("Replacement picture")
    }
}

private struct ReplacePlayer: View {
    @Bindable var session: SourceSession
    let needed: Double
    let latest: Double
    let tooShort: Bool
    @Binding var start: Double
    @State private var playsRange = false

    private var playEnd: Double {
        tooShort ? session.duration : start + needed
    }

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
                if !tooShort {
                    Button("Start here") { start = min(session.currentSeconds, latest) }
                        .disabled(session.currentSeconds > latest + 0.001)
                        .accessibilityIdentifier("replace.start")
                }
                Button(tooShort ? "Play all" : "Play this part") {
                    session.seek(tooShort ? 0 : start)
                    session.play()
                    playsRange = true
                }
                .accessibilityIdentifier("replace.play_part")
            }
            .buttonStyle(.quiet)
            .frame(minHeight: 44)

            if tooShort {
                Text("This file is \(ReplaceClipSheet.clock(session.duration)). The clip needs \(ReplaceClipSheet.clock(needed)), so the clip will become \(ReplaceClipSheet.clock(session.duration)).")
                    .font(.caption)
                    .foregroundStyle(Theme.warning)
            } else {
                Text(session.currentSeconds > latest + 0.001
                     ? "Not enough of the source is left after this point."
                     : "Uses \(ReplaceClipSheet.clock(start)) to \(ReplaceClipSheet.clock(start + needed))")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(session.currentSeconds > latest + 0.001 ? Theme.warning : Theme.secondary)
            }
        }
        .buttonStyle(.borderless)
        .onAppear { session.open() }
        .onDisappear { session.close() }
        .onChange(of: session.currentSeconds) { _, now in
            if playsRange, session.isPlaying, now >= playEnd { session.pause(); playsRange = false }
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
