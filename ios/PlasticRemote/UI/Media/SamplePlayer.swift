import AVFoundation
import Observation

/// Plays one short sample at a time: a voice, a sound or a stock video's sound.
@Observable
final class SamplePlayer {
    /// What plays now, by the ID its row uses.
    private(set) var playing: String?
    private(set) var problem: String?
    @ObservationIgnored private var player: AVPlayer?
    @ObservationIgnored private var watch: Task<Void, Never>?

    func toggle(_ id: String, _ url: URL) {
        let same = playing == id
        stop()
        if same { return }
        problem = nil
        try? AVAudioSession.sharedInstance().setCategory(.playback)
        let item = AVPlayerItem(url: url)
        let player = AVPlayer(playerItem: item)
        self.player = player
        playing = id
        player.play()
        watch = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(250))
                if Task.isCancelled { return }
                if item.status == .failed { self?.problem = "This sample can't be played."; self?.stop(); return }
                if item.duration.isNumeric, player.currentTime() >= item.duration { self?.stop(); return }
            }
        }
    }

    func stop() {
        watch?.cancel()
        player?.pause()
        (watch, player, playing) = (nil, nil, nil)
    }
}
