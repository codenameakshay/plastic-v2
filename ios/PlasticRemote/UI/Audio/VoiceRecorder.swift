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

    /// Where the playhead was when recording began. The voice-over goes there, not where it is now.
    @ObservationIgnored private var startsAt: Int64 = 0
    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var meterTask: Task<Void, Never>?
    @ObservationIgnored private var previewTask: Task<Void, Never>?
    @ObservationIgnored private var startTask: Task<Void, Never>?

    func startRecording(at time: Int64) {
        guard state == .idle, startTask == nil else { return }
        error = nil
        startsAt = time
        startTask = Task {
            defer { startTask = nil }
            let granted = await AVAudioApplication.requestRecordPermission()
            guard !Task.isCancelled else { return }
            guard granted else {
                error = "Allow microphone access in Settings to record voice-overs."
                return
            }
            do {
                let session = AVAudioSession.sharedInstance()
                try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker])
                try session.setActive(true)
                let filename = "voiceover-\(Int(Date().timeIntervalSince1970)).m4a"
                let url = FileManager.default.temporaryDirectory.appending(path: filename)
                let settings: [String: Any] = [
                    AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
                    AVSampleRateKey: 48_000,
                    AVNumberOfChannelsKey: 1,
                    AVEncoderAudioQualityKey: AVAudioQuality.high.rawValue,
                ]
                let rec = try AVAudioRecorder(url: url, settings: settings)
                rec.isMeteringEnabled = true
                rec.record()
                recorder = rec
                elapsed = 0
                state = .recording
                startMetering()
            } catch {
                self.error = "Couldn't start recording: \(error.localizedDescription)"
            }
        }
    }

    func stopRecording() {
        meterTask?.cancel()
        meterTask = nil
        guard let rec = recorder else { return }
        let url = rec.url
        rec.stop()
        recorder = nil
        level = 0
        state = .recorded(url)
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
                suggestedName: url.lastPathComponent,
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
                StartRecordingButton(editor: editor) {
                    recorder.startRecording(at: editor.playhead)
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
        .interactiveDismissDisabled(recorder.state != .idle)
        .onDisappear { recorder.discard() }
    }
}

private struct StartRecordingButton: View {
    let editor: Editor
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label("Start recording at \(timecode(editor.player.frame, fps: editor.doc.canvas.fps))", systemImage: "record.circle")
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.prominent)
        .tint(Theme.error)
        .accessibilityIdentifier("audio.record.start")
    }
}
