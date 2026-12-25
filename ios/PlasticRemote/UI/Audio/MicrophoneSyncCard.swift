import SwiftUI

/// Lines up a separate microphone with the camera by the sound that both recorded.
struct MicrophoneSyncCard: View {
    let editor: Editor
    let model: AudioModel
    @State private var camera = ""
    @State private var microphone = ""

    private var running: Bool { model.activeJob(editor)?.isRunning == true }
    private var ready: Bool { !camera.isEmpty && !microphone.isEmpty && camera != microphone }
    /// A chosen recording without a clip. Only clips on the timeline can be moved.
    private var missing: SoundSource? {
        model.sources.first { ($0.id == camera || $0.id == microphone) && $0.clips == 0 }
    }
    /// The camera's clips that still sound, for after the microphone took over.
    private var cameraClips: [String] {
        guard let camera = model.sync?["camera"].string else { return [] }
        return editor.doc.tracks.filter { !$0.locked }.flatMap(\.items).filter { $0.media == camera && $0.hasAudio && !$0.isMuted }.map(\.id)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Separate microphone")
                .font(.subheadline.weight(.semibold))
            Text("Matches the sound of two recordings and moves the microphone's clips to fit the camera. Do this before you cut.")
                .font(.caption)
                .foregroundStyle(Theme.secondary)
            picker("Camera", $camera, "audio.sync.camera")
            picker("Microphone", $microphone, "audio.sync.microphone")

            if ready, let missing {
                HStack {
                    Text("\"\(missing.name)\" is not on the timeline.")
                        .font(.caption)
                        .foregroundStyle(Theme.warning)
                    Spacer()
                    Button("Add") { editor.run("edit.media.insert", ["media": .string(missing.id), "at": .int(editor.playhead)], done: "Added \(missing.name).") }
                        .buttonStyle(.bordered)
                        .frame(minHeight: 44)
                        .accessibilityLabel("Add \(missing.name) at the playhead")
                        .accessibilityIdentifier("audio.sync.add")
                }
            }

            HStack(spacing: 8) {
                Button { model.syncMicrophone(editor, camera: camera, microphone: microphone, apply: false) } label: {
                    Text("Compare").frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .disabled(!ready || running)
                .accessibilityIdentifier("audio.sync.compare")
                Button { model.syncMicrophone(editor, camera: camera, microphone: microphone, apply: true) } label: {
                    Text("Line up").frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.prominent)
                .disabled(!ready || missing != nil || running)
                .accessibilityIdentifier("audio.sync.apply")
            }

            if let sync = model.sync {
                Text((sync["applied"].bool == true ? "Lined up. " : "") + AudioModel.describe(sync: sync))
                    .font(.caption)
                    .foregroundStyle(Theme.accent)
                    .accessibilityIdentifier("audio.sync.result")
                if sync["applied"].bool == true, !cameraClips.isEmpty {
                    Button { model.muteClips(editor, items: cameraClips) } label: {
                        Text("Mute the camera's sound").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("audio.sync.mute_camera")
                }
            }
        }
        .padding(14)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
        .onChange(of: model.sources, initial: true) { _, sources in
            // The usual case: a film with sound, and a recording without a picture.
            if !sources.contains(where: { $0.id == camera }) { camera = sources.first { $0.isVideo }?.id ?? "" }
            if !sources.contains(where: { $0.id == microphone }) { microphone = sources.first { !$0.isVideo }?.id ?? "" }
        }
        .onChange(of: [camera, microphone]) { _, _ in model.sync = nil }
    }

    private func picker(_ label: String, _ choice: Binding<String>, _ identifier: String) -> some View {
        HStack {
            Text(label).font(.subheadline)
            Spacer()
            Picker(label, selection: choice) {
                Text("Choose…").tag("")
                ForEach(model.sources) { Text($0.name).tag($0.id) }
            }
            .pickerStyle(.menu)
            .frame(minHeight: 44)
            .accessibilityIdentifier(identifier)
        }
    }
}
