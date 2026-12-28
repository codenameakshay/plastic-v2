import AVFoundation
import Observation
import UIKit

/// What iOS does to a player's sound from outside. The timeline's player and the source player both need it.
final class SoundWatch {
    private var tokens: [any NSObjectProtocol] = []

    /// `pause` when the app goes to the background, a call comes or the headphones go. iOS stops the display link in the
    /// background, and without its reports the Mac sends nothing more. `restart` when iOS threw the waiting sound away,
    /// as it does when headphones are connected.
    init(_ sound: AVSampleBufferAudioRenderer, pause: @escaping @MainActor () -> Void, restart: @escaping @MainActor () -> Void) {
        let center = NotificationCenter.default
        tokens = [
            center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated { pause() }
            },
            center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { note in
                guard note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt == AVAudioSession.InterruptionType.began.rawValue else { return }
                MainActor.assumeIsolated { pause() }
            },
            center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { note in
                guard note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue else { return }
                MainActor.assumeIsolated { pause() }
            },
            center.addObserver(forName: .AVSampleBufferAudioRendererWasFlushedAutomatically, object: sound, queue: .main) { _ in
                MainActor.assumeIsolated { restart() }
            },
        ]
    }

    func stop() {
        for token in tokens { NotificationCenter.default.removeObserver(token) }
        tokens = []
    }
}

/// The Mac's picture and sound. Paused, it shows single frames. Playing, it buffers a few seconds of
/// video and sound and plays them against one clock, so they stay in sync on any network.
@Observable
final class Player {
    private(set) var frame: Int64 = 0
    /// Playing, or about to go on after a scrub.
    private(set) var isPlaying = false
    private(set) var isWaiting = false
    /// The Mac is still drawing the next frames, for example a heavy graphic.
    private(set) var macIsBusy = false
    /// The Mac needs a while for the frame that was asked for, so the picture is an older one.
    private(set) var isDrawing = false
    private(set) var still: UIImage?
    /// The video stays up after a pause until the exact still replaces it, so the picture never blinks.
    private(set) var showsVideo = false
    private(set) var meters = Meters()
    /// The rules for the meters. They come from the Mac.
    var meterScale: Meters.Scale?
    /// Plays without sound, for a voice-over that the loudspeaker would spoil.
    var isSilent = false { didSet { sound.isMuted = isSilent } }
    var rate: Float = 1 { didSet { if streaming, oldValue != rate { start() } } }
    /// The In and Out frames, both included. Only Loop and Play In to Out keep to them.
    private(set) var markIn: Int64?
    private(set) var markOut: Int64?
    var loops = false { didSet { if oldValue != loops { spanChanged() } } }

    @ObservationIgnored let layer = AVSampleBufferDisplayLayer()
    @ObservationIgnored var onProblem: (String) -> Void = { _ in }
    @ObservationIgnored var onError: ((Int64?, String) -> Void)?

    private let project: String
    private let link: MacLink
    @ObservationIgnored private let sound = AVSampleBufferAudioRenderer()
    @ObservationIgnored private let clock = AVSampleBufferRenderSynchronizer()
    @ObservationIgnored private var socket: Socket?
    @ObservationIgnored private var runner: Task<Void, Never>?
    @ObservationIgnored private var generation: UInt32 = 0
    @ObservationIgnored private var shown: UInt32 = 0
    @ObservationIgnored private var asked: (generation: UInt32, at: ContinuousClock.Instant)?
    @ObservationIgnored private var wanted: Int64?
    @ObservationIgnored private var slow: Task<Void, Never>?
    @ObservationIgnored private var decoding: Task<Void, Never>?
    @ObservationIgnored private var comparing: JSON?
    /// The unfinished edit that the picture shows, as the Mac takes it.
    @ObservationIgnored private(set) var drafted: JSON?
    var isDrafting: Bool { drafted != nil }
    @ObservationIgnored private var frames: Int64 = 0
    @ObservationIgnored private var canvas = Canvas()
    @ObservationIgnored private var video = VideoUnpacker()
    @ObservationIgnored private var buffered: (video: Int64, sound: Int64) = (-1, -1)
    /// The Mac sends video and sound.
    @ObservationIgnored private var streaming = false
    /// The first frame that the stream does not hold.
    @ObservationIgnored private var streamEnd: Int64 = 0
    @ObservationIgnored private var playsRange = false
    @ObservationIgnored private var goOn: Task<Void, Never>?
    @ObservationIgnored private var ended = false
    @ObservationIgnored private var needsKeyframe = true
    @ObservationIgnored private var ticker: CADisplayLink?
    @ObservationIgnored private var reported: Int64 = -1
    @ObservationIgnored private var levels: [(at: Int64, peak: SIMD2<Float>)] = []
    @ObservationIgnored private var metered: CFTimeInterval = 0
    @ObservationIgnored private var falling: Task<Void, Never>?
    @ObservationIgnored private var watch: SoundWatch?
    @ObservationIgnored private var lastDraft = Date.distantPast
    @ObservationIgnored private var draftLater: Task<Void, Never>?

    /// Kilobits per second to ask for. Learned from stalls and kept for the next play.
    /// Mobile data has its own number, so Wi-Fi at home does not decide how a train ride begins.
    private var bitrate: Int64 {
        get { UserDefaults.standard.object(forKey: link.isCostly ? "bitrate-mobile" : "bitrate") as? Int64 ?? (link.isCostly ? 1000 : 2500) }
        set { UserDefaults.standard.set(newValue, forKey: link.isCostly ? "bitrate-mobile" : "bitrate") }
    }
    @ObservationIgnored private var started = Date.distantPast
    @ObservationIgnored private var playAsked = ContinuousClock.now
    @ObservationIgnored private var lastHeard = ContinuousClock.now
    @ObservationIgnored private var steadySince: Date?

    init(project: String, link: MacLink) {
        self.project = project
        self.link = link
        layer.videoGravity = .resizeAspect
        clock.addRenderer(layer.sampleBufferRenderer)
        clock.addRenderer(sound)
        sound.audioTimePitchAlgorithm = .timeDomain
    }

    // MARK: Connection

    func open(frames: Int64, canvas: Canvas) {
        // The first use of sound takes iOS a while. Doing it here keeps it out of the first press of Play.
        Task.detached {
            let session = AVAudioSession.sharedInstance()
            if ![.playback, .playAndRecord].contains(session.category) {
                try? session.setCategory(.playback, mode: .moviePlayback)
            }
        }
        if watch == nil {
            watch = SoundWatch(sound, pause: { [weak self] in self?.pause() }, restart: { [weak self] in self?.restart() })
        }
        // After a short drop on the same address this channel often still lives. Reopening only when the host changed keeps playback smooth.
        if let socket, socket.host == link.currentHost, runner != nil { return changed(frames: frames, canvas: canvas) }
        adopt(frames, canvas)
        runner?.cancel()
        socket?.close()
        socket = nil
        runner = Task { [weak self] in
            var misses = 0
            while !Task.isCancelled {
                let heard = await self?.run() ?? false
                misses = heard ? 0 : misses + 1
                let pause = [0.4, 1.0, 2.0, 4.0][min(misses, 3)]
                try? await Task.sleep(for: .seconds(pause))
            }
        }
    }

    func changed(frames: Int64, canvas: Canvas) {
        let moved = canvas.fps != self.canvas.fps
        adopt(frames, canvas)
        // The Mac sends the new picture, or restarts the stream, without being asked. It also drops the draft.
        drafted = nil
        guard frames == 0 else {
            // The Mac goes on from the old frame number, which is another moment at another frame rate.
            if moved { jump(to: frame) }
            else if !isPlaying, still == nil, asked == nil { show(frame) }
            return
        }
        halt()
        still = nil
        showsVideo = false
    }

    private func adopt(_ frames: Int64, _ canvas: Canvas) {
        frame = min(canvas.frameNumber(of: frame, in: self.canvas), max(0, frames - 1))
        self.frames = frames
        self.canvas = canvas
    }

    func close() {
        watch?.stop()
        watch = nil
        halt()
        falling?.cancel()
        runner?.cancel()
        runner = nil
        socket?.close()
        socket = nil
        ticker?.invalidate()
        ticker = nil
    }

    private func run() async -> Bool {
        guard let socket = try? await link.openPreview(project: project) else { return false }
        self.socket = socket
        asked = nil
        macIsBusy = false
        lastHeard = .now
        if let comparing { send(comparing) }
        if isPlaying { start() } else { show(frame) }
        var heardAny = false
        do {
            for try await message in socket.messages {
                heardAny = true
                lastHeard = .now
                switch message {
                case .binary(let data): take(data)
                case .text(let data): if let body = try? JSON(data) { take(body) }
                }
            }
        } catch {}
        socket.close()
        if self.socket === socket { self.socket = nil }
        macIsBusy = false
        if streaming { isWaiting = true }
        return heardAny
    }

    private func send(_ body: JSON) { socket?.send(body.data) }

    // MARK: Paused

    /// Shows a frame. While a finger moves, at most one question is open, and the newest frame wins.
    /// Playing goes on from there when the finger rests.
    func seek(_ target: Int64) {
        stopStream()
        show(target)
        goOn?.cancel()
        guard isPlaying else { return }
        goOn = Task {
            try? await Task.sleep(for: .milliseconds(250))
            if !Task.isCancelled { carryOn() }
        }
    }

    /// One jump, by a button. Playing goes on at once.
    func jump(to target: Int64) {
        guard isPlaying else { return seek(target) }
        frame = clamped(target)
        carryOn()
    }

    private func clamped(_ target: Int64) -> Int64 { min(max(0, target), max(0, frames - 1)) }

    private func show(_ target: Int64) {
        frame = clamped(target)
        wanted = frame
        askForStill()
    }

    /// True only after prolonged silence with no "rendering" heartbeat from the Mac.
    nonisolated static func stillTimedOut(sinceAsked: Duration, sinceHeard: Duration, macIsBusy: Bool) -> Bool {
        !macIsBusy && sinceAsked > .seconds(12) && sinceHeard > .seconds(12)
    }

    /// True only when playback neither received frames nor heard that the Mac is still rendering.
    nonisolated static func playStartTimedOut(sinceAsked: Duration, sinceHeard: Duration, macIsBusy: Bool) -> Bool {
        !macIsBusy && sinceAsked > .seconds(6) && sinceHeard > .seconds(6)
    }

    private func askForStill() {
        guard frames > 0, let target = wanted, asked == nil, socket != nil else { return }
        generation &+= 1
        wanted = nil
        asked = (generation, .now)
        // A picture of 30 KB instead of 90 KB, where the network needs it.
        send(["t": "seek", "gen": .int(Int64(generation)), "frame": .int(target), "quality": .int(bitrate < 1500 ? 45 : 70)])
        slow?.cancel()
        slow = Task {
            try? await Task.sleep(for: .milliseconds(400))
            if !Task.isCancelled { isDrawing = true }
            // A heavy frame sends "rendering" updates while the Mac works. Only true silence closes the socket.
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                guard !Task.isCancelled, let asked else { return }
                if Self.stillTimedOut(sinceAsked: ContinuousClock.now - asked.at, sinceHeard: ContinuousClock.now - lastHeard, macIsBusy: macIsBusy) {
                    wanted = wanted ?? frame
                    socket?.close()
                    return
                }
            }
        }
    }

    private func answered() {
        asked = nil
        slow?.cancel()
        isDrawing = false
        macIsBusy = false
    }

    /// Shows an unfinished edit without saving it, at most 30 times a second.
    func draft(_ ops: [JSON]) {
        drafted = ops.isEmpty ? nil : ["ops": .array(ops)]
        sendSoon(["t": "draft", "ops": .array(ops)])
    }

    /// Shows a title or caption with the text that is being typed.
    func draft(text: String, of item: String) {
        drafted = ["item": .string(item), "text": .string(text)]
        sendSoon(["t": "draft_text", "item": .string(item), "text": .string(text)])
    }

    private func sendSoon(_ body: JSON) {
        draftLater?.cancel()
        let wait = 1.0 / 30 - Date.now.timeIntervalSince(lastDraft)
        if wait <= 0 {
            lastDraft = .now
            send(body)
        } else {
            draftLater = Task {
                try? await Task.sleep(for: .seconds(wait))
                if !Task.isCancelled { lastDraft = .now; send(body) }
            }
        }
    }

    func endDraft() { draftLater?.cancel() }

    /// Toggles preview-only before/after compare ("grade" or "stabilize"), or nil to restore.
    func sendCompare(mode: String?, item: String? = nil) {
        var payload: JSON = ["t": "compare", "mode": mode.map(JSON.string) ?? .null]
        if let item { payload["item"] = .string(item) }
        comparing = mode == nil ? nil : payload
        send(payload)
    }

    // MARK: Marks

    var range: Range<Int64>? {
        guard markIn != nil || markOut != nil, frames > 0 else { return nil }
        let first = min(markIn ?? 0, frames - 1)
        return first..<(max(first, min(markOut ?? frames, frames - 1)) + 1)
    }

    /// The marks, unless the timeline has become too short for them.
    private var usableRange: Range<Int64>? { (markIn ?? 0) < frames ? range : nil }

    /// The frames that this play stays in. Without marks, Loop does nothing, as on the Mac.
    private var span: Range<Int64> { (loops || playsRange ? usableRange : nil) ?? 0..<max(frames, 1) }

    private func spanChanged() {
        if streaming, span.upperBound != streamEnd { carryOn() }
    }

    func setMarkIn() {
        markIn = frame
        if let out = markOut, out <= frame { markOut = nil }
        spanChanged()
    }

    func setMarkOut() {
        markOut = frame
        if let start = markIn, start >= frame { markIn = nil }
        spanChanged()
    }

    func clearMarks() {
        (markIn, markOut) = (nil, nil)
        playsRange = false
        spanChanged()
    }

    /// Plays from In to Out, or everything without marks.
    func playRange() {
        guard frames > 0 else { return }
        guard range == nil || usableRange != nil else {
            onProblem("The marked range is outside the timeline.")
            return
        }
        playsRange = true
        frame = span.lowerBound
        start()
    }

    // MARK: Playing

    /// Half the pictures are enough on a slow network, and when a faster play would need more than 60 a second, as on the Mac.
    nonisolated static func halvesRate(kbps: Int64, rate: Float, fps: Int64) -> Bool {
        kbps < 1500 || (rate != 1 && Double(rate) * Double(fps) > 60)
    }

    /// Shuttles on at a speed. What played from In to Out then goes on past Out, as on the Mac.
    func shuttle(at next: Float) {
        playsRange = false
        if rate != next { rate = next } else { spanChanged() }
    }

    func toggle() { if isPlaying { pause() } else { play() } }

    func play() {
        playsRange = false
        if frame >= span.upperBound - 1 { frame = span.lowerBound }
        start()
    }

    /// Goes on playing from `frame`, which a jump or a change of the marks may have put at the end.
    private func carryOn() {
        guard isPlaying else { return }
        if frame < span.upperBound - 1 { start() }
        else if loops, usableRange != nil { frame = span.lowerBound; start() }
        else { pause() }
    }

    /// Asks for the stream again from the frame on screen. While a finger scrubs there is none.
    private func restart() { if streaming { start() } }

    private func start() {
        guard frames > 0 else { return }
        goOn?.cancel()
        falling?.cancel()
        // While the microphone records, another category would stop it.
        if ![.playback, .playAndRecord].contains(AVAudioSession.sharedInstance().category) { try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback) }
        flush()
        generation &+= 1
        wanted = nil
        answered()
        if !isPlaying { meters = Meters() }
        isPlaying = true
        streaming = true
        isWaiting = true
        started = .distantPast
        playAsked = .now
        metered = 0
        steadySince = nil
        streamEnd = span.upperBound
        var body: JSON = ["t": "play", "gen": .int(Int64(generation)), "from": .int(frame), "kbps": .int(bitrate),
                          "half_rate": .bool(Self.halvesRate(kbps: bitrate, rate: rate, fps: canvas.fps))]
        // Without an end, the Mac plays to the end of the project, also when an edit moves it.
        if streamEnd < frames { body["to"] = .int(streamEnd) }
        send(body)
        if ticker == nil {
            let ticker = CADisplayLink(target: Ticker { [weak self] in self?.tick() }, selector: #selector(Ticker.fire))
            ticker.add(to: .main, forMode: .common)
            self.ticker = ticker
        }
    }

    func pause() {
        guard isPlaying else { return }
        halt()
        show(frame)
    }

    private func halt() {
        goOn?.cancel()
        stopStream()
        isPlaying = false
        playsRange = false
    }

    private func stopStream() {
        guard streaming else { return }
        streaming = false
        isWaiting = false
        macIsBusy = false
        clock.setRate(0, time: clock.currentTime())
        ticker?.invalidate()
        ticker = nil
        letMetersFall()
        send(["t": "stop"])
    }

    /// After the sound stops the bars sink at the Mac's pace instead of going out.
    private func letMetersFall() {
        falling?.cancel()
        guard let scale = meterScale else { return meters.rest() }
        falling = Task {
            var last = CACurrentMediaTime()
            while !meters.isSilent(scale) {
                try? await Task.sleep(for: .milliseconds(33))
                if Task.isCancelled { return }
                let now = CACurrentMediaTime()
                meters.step(.zero, time: now - last, scale: scale)
                last = now
            }
        }
    }

    func clearClipLights() {
        meters.left.clipped = false
        meters.right.clipped = false
    }

    private func flush() {
        clock.setRate(0, time: time(frame))
        // The variant that also clears the picture finishes later and would drop the frames queued after it.
        layer.sampleBufferRenderer.flush()
        needsKeyframe = true
        sound.flush()
        video = VideoUnpacker()
        buffered = (-1, -1)
        levels = []
        ended = false
        reported = -1
    }

    private func time(_ frame: Int64) -> CMTime { CMTime(value: frame, timescale: CMTimeScale(clamping: max(1, canvas.fps))) }

    private func tick() {
        guard streaming else { return }
        if !isWaiting {
            let now = clock.currentTime()
            let secs = now.seconds
            if secs.isFinite {
                let fps = Double(max(1, canvas.fps))
                frame = min(max(0, Int64((secs * fps + 0.001).clampedToInt64)), max(0, frames - 1))
                let sample = Int64((secs * 48_000).clampedToInt64)
                var peak = SIMD2<Float>.zero
                while let first = levels.first, first.at <= sample { peak = pointwiseMax(peak, first.peak); levels.removeFirst() }
                let moment = CACurrentMediaTime()
                if let meterScale { meters.step(peak, time: metered == 0 ? 0 : min(moment - metered, 0.1), scale: meterScale) }
                metered = moment
            }
        }
        if abs(frame - reported) >= canvas.fps / 5 {
            reported = frame
            send(["t": "at", "frame": .int(frame)])
        }
        if ended, frame >= streamEnd - 1 {
            if loops, let range = usableRange { frame = range.lowerBound; start() } else { halt(); show(streamEnd - 1) }
            return
        }
        // Without the next frames, hold the clock instead of letting sound run ahead of the picture.
        let ahead = Double(buffered.video - frame) / Double(canvas.fps)
        if isWaiting {
            let wanted = reported <= 0 || buffered.video < 0 ? 0.25 : 0.5
            if buffered.video >= 0, ahead >= wanted * Double(rate) || ended {
                isWaiting = false
                if started == .distantPast {
                    started = .now
                    Timing.note("play", since: playAsked)
                } else {
                    Timing.note("stall", since: playAsked)
                }
                showsVideo = true
                clock.setRate(rate, time: time(frame))
            } else if socket != nil, Self.playStartTimedOut(sinceAsked: ContinuousClock.now - playAsked, sinceHeard: ContinuousClock.now - lastHeard, macIsBusy: macIsBusy) {
                // It never got going. A smaller stream on a new connection may.
                bitrate = max(300, bitrate / 2)
                playAsked = .now
                socket?.close()
            }
        } else if ahead < 0.04, !ended {
            isWaiting = true
            playAsked = .now
            clock.setRate(0, time: clock.currentTime())
            // The Mac says "rendering" when it is the slow side. Then a smaller stream would not help.
            if !macIsBusy, started.timeIntervalSinceNow < -0.5, bitrate > 300 {
                bitrate = max(300, bitrate / 2)
                start()
            }
        } else if ahead > 2 {
            steadySince = steadySince ?? .now
            if let steady = steadySince, steady.timeIntervalSinceNow < -12, bitrate < 6000 {
                // Takes effect at the next play. Restarting a stream that runs well would only interrupt it.
                bitrate = min(6000, bitrate * 3 / 2)
                steadySince = .now
            }
        } else { steadySince = nil }
    }

    // MARK: What the Mac sends

    private func take(_ body: JSON) {
        // Something about a frame or a play that was left since.
        if let old = body["gen"].int, old != Int64(generation) { return }
        switch body["t"].string {
        case "playing":
            guard streaming else { return } // Paused in the meantime.
            // Also sent after an edit: the Mac starts the stream again with the new picture.
            flush()
            isWaiting = true
            playAsked = .now
            frame = body["from"].int ?? frame
            streamEnd = body["end"].int ?? streamEnd
            macIsBusy = false
        case "rendering": macIsBusy = true
        case "ended": ended = true
        case "error":
            halt()
            answered()
            decoding?.cancel()
            // The finger is already at another frame. Whether that one works is what counts.
            if wanted != nil { askForStill(); return }
            let msg = body["message"].string ?? "The Mac could not draw this frame."
            let errFrame = body["frame"].int
            if let onError { onError(errFrame, msg) } else { onProblem(msg) }
        case "sound_error": onProblem(body["message"].string ?? "The Mac could not play the sound.")
        default: break
        }
    }

    private func take(_ data: Data) {
        guard data.count > 16 else { return }
        let data = Data(data)
        let generation = data.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: 4, as: UInt32.self)) }
        let position = data.withUnsafeBytes { Int64(littleEndian: $0.loadUnaligned(fromByteOffset: 8, as: Int64.self)) }
        let payload = data.dropFirst(16)
        switch data[0] {
        case 1:
            if let asked, generation >= asked.generation {
                Timing.note("still", since: asked.at)
                answered()
            }
            if streaming, generation == self.generation {
                // The stream failed at this frame, but drawn alone it is fine.
                halt()
                frame = position
            }
            if generation >= shown, !streaming {
                shown = generation
                decoding?.cancel()
                decoding = Task {
                    guard let image = await Self.decode(Data(payload)), !Task.isCancelled, !streaming else { return }
                    still = image
                    showsVideo = false
                }
            }
            askForStill()
        case 2 where generation == self.generation:
            let next = time(position), key = data[1] & 1 == 1
            // A frame without the one it builds on decodes to garbage.
            if needsKeyframe, !key { return }
            needsKeyframe = false
            guard let sample = video.sample(Data(payload), at: next, duration: time(1), key: key) else { return }
            layer.sampleBufferRenderer.enqueue(sample)
            buffered.video = position
            macIsBusy = false
        case 3 where generation == self.generation:
            guard let sample = Self.soundSample(Data(payload.dropFirst(8)), at: position) else { return }
            let peak = payload.withUnsafeBytes { SIMD2($0.loadUnaligned(fromByteOffset: 0, as: Float.self), $0.loadUnaligned(fromByteOffset: 4, as: Float.self)) }
            levels.append((position, peak))
            sound.enqueue(sample)
            buffered.sound = position
        default: break
        }
    }

    @concurrent private nonisolated static func decode(_ jpeg: Data) async -> UIImage? {
        UIImage(data: jpeg)?.preparingForDisplay()
    }

    private static let soundFormat: CMAudioFormatDescription? = {
        var basic = AudioStreamBasicDescription(mSampleRate: 48_000, mFormatID: kAudioFormatMPEG4AAC, mFormatFlags: 0, mBytesPerPacket: 0,
                                                mFramesPerPacket: 1024, mBytesPerFrame: 0, mChannelsPerFrame: 2, mBitsPerChannel: 0, mReserved: 0)
        // AudioSpecificConfig: AAC-LC, 48 kHz, stereo.
        let config: [UInt8] = [0x11, 0x90]
        var format: CMAudioFormatDescription?
        CMAudioFormatDescriptionCreate(allocator: nil, asbd: &basic, layoutSize: 0, layout: nil, magicCookieSize: config.count, magicCookie: config, extensions: nil, formatDescriptionOut: &format)
        return format
    }()

    /// One ADTS packet as a sample. Packets from before the start hold the encoder's silence and are cut off.
    private static func soundSample(_ adts: Data, at position: Int64) -> CMSampleBuffer? {
        guard let format = soundFormat, adts.count > 7 else { return nil }
        let raw = Data(adts.dropFirst(7))
        guard let block = CMBlockBuffer.copying(raw) else { return nil }
        var packet = AudioStreamPacketDescription(mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: UInt32(raw.count))
        var sample: CMSampleBuffer?
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1,
                                                             presentationTimeStamp: CMTime(value: position, timescale: 48_000), packetDescriptions: &packet, sampleBufferOut: &sample)
        return sample
    }
}

private final class Ticker: NSObject {
    private let action: () -> Void
    init(_ action: @escaping () -> Void) { self.action = action }
    @objc func fire() { action() }
}

extension CMBlockBuffer {
    nonisolated static func copying(_ data: Data) -> CMBlockBuffer? {
        guard !data.isEmpty else { return nil }
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: data.count, blockAllocator: nil, customBlockSource: nil,
                                                 offsetToData: 0, dataLength: data.count, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block) == noErr, let block else { return nil }
        let copied = data.withUnsafeBytes { buffer -> OSStatus in
            guard let base = buffer.baseAddress else { return kCMBlockBufferBadLengthParameterErr }
            return CMBlockBufferReplaceDataBytes(with: base, blockBuffer: block, offsetIntoDestination: 0, dataLength: data.count)
        }
        return copied == noErr ? block : nil
    }
}

private extension Double {
    nonisolated var clampedToInt64: Double {
        let limit = Double(Int64.max / 2)
        return min(max(self, -limit), limit)
    }
}

/// Turns the encoder's Annex B stream into samples that the phone's decoder accepts.
nonisolated struct VideoUnpacker {
    private var format: CMVideoFormatDescription?
    private var parameters: [Data] = []

    static func units(_ stream: Data) -> [Data] {
        let bytes = [UInt8](stream)
        var starts: [(code: Int, body: Int)] = []
        var index = 0
        while index + 2 < bytes.count {
            if bytes[index] == 0, bytes[index + 1] == 0, bytes[index + 2] == 1 {
                starts.append((index > 0 && bytes[index - 1] == 0 ? index - 1 : index, index + 3))
                index += 3
            } else { index += 1 }
        }
        return starts.enumerated().map { number, start in
            Data(bytes[start.body..<(number + 1 < starts.count ? starts[number + 1].code : bytes.count)])
        }
    }

    mutating func sample(_ stream: Data, at time: CMTime, duration: CMTime, key: Bool) -> CMSampleBuffer? {
        var body = Data()
        var fresh: [Data] = []
        for unit in Self.units(stream) {
            guard let first = unit.first else { continue }
            switch first & 0x1f {
            case 7, 8: fresh.append(unit)
            case 1, 5:
                withUnsafeBytes(of: UInt32(unit.count).bigEndian) { body.append(contentsOf: $0) }
                body.append(unit)
            default: break
            }
        }
        if fresh.count >= 2, fresh != parameters {
            parameters = fresh
            format = Self.format(fresh)
        }
        guard let format, !body.isEmpty, let block = CMBlockBuffer.copying(body) else { return nil }
        var timing = CMSampleTimingInfo(duration: duration, presentationTimeStamp: time, decodeTimeStamp: .invalid)
        var size = body.count
        var sample: CMSampleBuffer?
        CMSampleBufferCreateReady(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 1,
                                  sampleTimingArray: &timing, sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &sample)
        if !key, let sample, let list = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? [NSMutableDictionary] {
            list.first?[kCMSampleAttachmentKey_NotSync] = true
        }
        return sample
    }

    private static func format(_ sets: [Data]) -> CMVideoFormatDescription? {
        let bytes = sets.map { [UInt8]($0) }
        guard !bytes.isEmpty, bytes.allSatisfy({ !$0.isEmpty }) else { return nil }
        var format: CMVideoFormatDescription?
        func with(_ index: Int, _ pointers: [UnsafePointer<UInt8>]) {
            if index == bytes.count {
                CMVideoFormatDescriptionCreateFromH264ParameterSets(allocator: nil, parameterSetCount: pointers.count, parameterSetPointers: pointers,
                                                                    parameterSetSizes: bytes.map(\.count), nalUnitHeaderLength: 4, formatDescriptionOut: &format)
            } else {
                bytes[index].withUnsafeBufferPointer { buffer in
                    guard let base = buffer.baseAddress else { return }
                    with(index + 1, pointers + [base])
                }
            }
        }
        with(0, [])
        return format
    }
}
