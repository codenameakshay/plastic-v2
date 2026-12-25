import AVFoundation
import Observation
import SwiftUI

@Observable
final class VoiceRecorderModel {
    enum State: Equatable {
        case idle
        case recording
        case recorded(URL)
    }

    var state: State = .idle
    var elapsed: TimeInterval = 0
    var level: Float = 0
    var isPlayingPreview = false
    var error: String?

    /// Takes stay here until they are used or thrown away, also when the panel or the app closes.
    /// The name ends with the time in the project, such as `voiceover-1767000000@705600000.m4a`.
    private static func folder(_ project: String) throws -> URL {
        let folder = URL.applicationSupportDirectory.appending(path: "takes/\(project)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    /// Where the playhead was when recording began. The voice-over goes there, not where it is now.
    @ObservationIgnored private var startsAt: Int64 = 0
    /// The picture that plays along.
    @ObservationIgnored private var follows: Player?
    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var meterTask: Task<Void, Never>?
    @ObservationIgnored private var previewTask: Task<Void, Never>?
    @ObservationIgnored private var interruptionToken: (any NSObjectProtocol)?
    private var startTask: Task<Void, Never>?
    var isStarting: Bool { startTask != nil }

    /// Brings back a take that nobody used.
    func restore(project: String) {
        guard state == .idle, startTask == nil, let folder = try? Self.folder(project),
              let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil) else { return }
        for file in files.sorted(by: { $0.lastPathComponent > $1.lastPathComponent }) {
            // One that broke off with the app has no end, and nothing can play it.
            guard let sound = try? AVAudioPlayer(contentsOf: file), sound.duration > 0 else { try? FileManager.default.removeItem(at: file); continue }
            startsAt = file.deletingPathExtension().lastPathComponent.split(separator: "@").last.flatMap { Int64($0) } ?? 0
            elapsed = sound.duration
            state = .recorded(file)
            return
        }
    }

    /// The panel closes. What was said until now stays.
    func leave() {
        if state == .recording { stopRecording() }
        startTask?.cancel()
        startTask = nil
        stopWatchingInterruption()
        stopPicture()
        restoreAudioSession()
        previewTask?.cancel()
        previewTask = nil
        player?.stop()
        isPlayingPreview = false
    }

    /// The picture plays along without sound, so the words fit it.
    func startRecording(with editor: Editor) {
        let time = editor.playhead, project = editor.id
        guard state == .idle, startTask == nil else { return }
        error = nil
        startsAt = time
        watchInterruption()
        startTask = Task {
            defer { startTask = nil }
            let granted = await AVAudioApplication.requestRecordPermission()
            guard !Task.isCancelled else { stopWatchingInterruption(); return }
            guard granted else {
                stopWatchingInterruption()
                error = "Allow microphone access in Settings to record voice-overs."
                return
            }
            do {
                let session = AVAudioSession.sharedInstance()
                try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetoothHFP, .allowBluetoothA2DP])
                try session.setActive(true)
                var time = time
                // At the end there is nothing left to play.
                if editor.player.frame < editor.doc.frames - 2 {
                    startFollowing(editor.player)
                    for _ in 0..<60 where editor.player.isWaiting { try await Task.sleep(for: .milliseconds(100)) }
                    try Task.checkCancellation()
                    time = editor.playhead
                    startsAt = time
                }
                try Task.checkCancellation()
                let url = try Self.folder(project).appending(path: "voiceover-\(Int(Date().timeIntervalSince1970))@\(time).m4a")
                let settings: [String: Any] = [
                    AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
                    AVSampleRateKey: 48_000,
                    AVNumberOfChannelsKey: 1,
                    AVEncoderAudioQualityKey: AVAudioQuality.high.rawValue,
                ]
                let rec = try AVAudioRecorder(url: url, settings: settings)
                rec.isMeteringEnabled = true
                guard rec.record() else {
                    stopPicture()
                    restoreAudioSession()
                    stopWatchingInterruption()
                    try? FileManager.default.removeItem(at: url)
                    error = "The microphone is in use, for example by a call. Try again after it."
                    return
                }
                recorder = rec
                elapsed = 0
                state = .recording
                startMetering()
            } catch {
                stopPicture()
                restoreAudioSession()
                stopWatchingInterruption()
                if !(error is CancellationError) { self.error = "Couldn't start recording: \(error.localizedDescription)" }
            }
        }
    }

    func stopRecording() {
        meterTask?.cancel()
        meterTask = nil
        stopWatchingInterruption()
        guard let rec = recorder else {
            stopPicture()
            restoreAudioSession()
            return
        }
        let url = rec.url
        rec.stop()
        recorder = nil
        level = 0
        stopPicture()
        restoreAudioSession()
        if let sound = try? AVAudioPlayer(contentsOf: url), sound.duration > 0 {
            elapsed = sound.duration
            state = .recorded(url)
        } else {
            try? FileManager.default.removeItem(at: url)
            elapsed = 0
            state = .idle
        }
    }

    /// Tracks the player before muting and playing so cancelling during startup always restores sound.
    func startFollowing(_ player: Player) {
        follows = player
        player.isSilent = true
        player.play()
    }

    private func stopPicture() {
        follows?.pause()
        follows?.isSilent = false
        follows = nil
    }

    /// Returns the audio session to playback so timeline audio is not left in voice-recording mode.
    private func restoreAudioSession() {
        let session = AVAudioSession.sharedInstance()
        if session.category == .playAndRecord {
            try? session.setCategory(.playback, mode: .moviePlayback)
        }
    }

    private func watchInterruption() {
        stopWatchingInterruption()
        interruptionToken = NotificationCenter.default.addObserver(
            forName: AVAudioSession.interruptionNotification,
            object: nil,
            queue: .main
        ) { [weak self] note in
            guard note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt == AVAudioSession.InterruptionType.began.rawValue else { return }
            MainActor.assumeIsolated { self?.handleInterruption() }
        }
    }

    private func stopWatchingInterruption() {
        if let token = interruptionToken {
            NotificationCenter.default.removeObserver(token)
            interruptionToken = nil
        }
    }

    func handleInterruption() {
        if startTask != nil {
            startTask?.cancel()
            startTask = nil
            stopPicture()
            restoreAudioSession()
            stopWatchingInterruption()
            error = "The recording was interrupted. Try again after it."
        } else if state == .recording {
            stopRecording()
            error = state == .idle
                ? "The recording was interrupted before anything was captured."
                : "The recording was interrupted. What you said until then is here."
        }
    }

    func togglePreview() {
        guard case .recorded(let url) = state else { return }
        if isPlayingPreview {
            previewTask?.cancel()
            previewTask = nil
            player?.stop()
            isPlayingPreview = false
            return
        }
        do {
            let p = try AVAudioPlayer(contentsOf: url)
            p.play()
            player = p
            isPlayingPreview = true
            previewTask?.cancel()
            previewTask = Task {
                while !Task.isCancelled, p.isPlaying {
                    try? await Task.sleep(for: .milliseconds(150))
                }
                isPlayingPreview = false
            }
        } catch {
            self.error = "Couldn't play recording."
        }
    }

    func discard() {
        startTask?.cancel()
        startTask = nil
        meterTask?.cancel()
        meterTask = nil
        previewTask?.cancel()
        previewTask = nil
        stopWatchingInterruption()
        stopPicture()
        restoreAudioSession()
        if let rec = recorder {
            let url = rec.url
            rec.stop()
            recorder = nil
            try? FileManager.default.removeItem(at: url)
        }
        player?.stop()
        player = nil
        isPlayingPreview = false
        if case .recorded(let url) = state {
            try? FileManager.default.removeItem(at: url)
        }
        state = .idle
        elapsed = 0
        level = 0
        error = nil
    }

    func upload(to editor: Editor) {
        guard case .recorded(let url) = state else { return }
        player?.stop()
        isPlayingPreview = false
        do {
            _ = try Uploads.shared.enqueue(
                fileURL: url,
                suggestedName: url.lastPathComponent.split(separator: "@")[0] + ".m4a",
                projectID: editor.id,
                place: true,
                atFlicks: startsAt
            )
            editor.notice = Editor.Notice(text: "Uploading voice-over to timeline…")
            try? FileManager.default.removeItem(at: url)
            state = .idle
            elapsed = 0
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func startMetering() {
        meterTask?.cancel()
        meterTask = Task {
            while let rec = recorder, rec.isRecording {
                rec.updateMeters()
                let db = rec.averagePower(forChannel: 0)
                level = max(0, min(1, (db + 55) / 55))
                elapsed = rec.currentTime
                try? await Task.sleep(for: .milliseconds(60))
            }
            // A call or Siri took the microphone.
            guard !Task.isCancelled, state == .recording else { return }
            stopRecording()
            error = "The recording was interrupted. What you said until then is here."
        }
    }
}

struct VoiceRecorderCard: View {
    let editor: Editor
    @State private var recorder = VoiceRecorderModel()

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Record voice-over", systemImage: "mic.fill")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                Text(String(format: "%.1fs", recorder.elapsed))
                    .font(.subheadline.monospacedDigit())
                    .foregroundStyle(recorder.state == .recording ? Theme.error : Theme.tertiary)
            }

            if recorder.state == .recording {
                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Theme.raised)
                        Capsule()
                            .fill(Theme.waveform)
                            .frame(width: geo.size.width * CGFloat(recorder.level))
                    }
                }
                .frame(height: 10)
            }

            if let error = recorder.error {
                Text(error)
                    .font(.caption)
                    .foregroundStyle(Theme.error)
            }

            switch recorder.state {
            case .idle:
                StartRecordingButton(editor: editor, isStarting: recorder.isStarting) {
                    recorder.startRecording(with: editor)
                }

            case .recording:
                Button {
                    recorder.stopRecording()
                } label: {
                    Label("Stop recording", systemImage: "stop.fill")
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.prominent)
                .tint(Theme.error)
                .accessibilityIdentifier("audio.record.stop")

            case .recorded:
                HStack(spacing: 10) {
                    Button {
                        recorder.togglePreview()
                    } label: {
                        Label(recorder.isPlayingPreview ? "Stop" : "Play", systemImage: recorder.isPlayingPreview ? "stop.fill" : "play.fill")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("audio.record.play")

                    Button {
                        recorder.upload(to: editor)
                    } label: {
                        Label("Add to timeline", systemImage: "arrow.up.circle.fill")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .accessibilityIdentifier("audio.record.upload")
                }

                Button("Discard", role: .destructive) {
                    recorder.discard()
                }
                .frame(maxWidth: .infinity, minHeight: 44)
                .accessibilityIdentifier("audio.record.discard")
            }
        }
        .padding(14)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
        .interactiveDismissDisabled(recorder.state == .recording)
        .onAppear { recorder.restore(project: editor.id) }
        .onDisappear { recorder.leave() }
    }
}

private struct StartRecordingButton: View {
    let editor: Editor
    let isStarting: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label(isStarting ? "Get ready…" : "Start recording at \(timecode(editor.player.frame, fps: editor.doc.canvas.fps))", systemImage: "record.circle")
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.prominent)
        .tint(Theme.error)
        .disabled(isStarting)
        .accessibilityIdentifier("audio.record.start")
    }
}
