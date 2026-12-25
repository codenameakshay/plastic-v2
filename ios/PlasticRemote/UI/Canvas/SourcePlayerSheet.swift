import AVFoundation
import Observation
import SwiftUI
import UIKit

/// Dedicated preview session on the Mac for a single source clip (`/v1/source`).
@Observable
final class SourceSession {
    private(set) var currentSeconds: Double = 0
    private(set) var duration: Double = 0
    private(set) var hasAudio = false
    private(set) var isVideo = true
    private(set) var isPlaying = false
    /// Playing, but the next pictures or sound are not here yet.
    private(set) var isWaiting = false
    private(set) var isOffline = false
    private(set) var still: UIImage?
    private(set) var showsVideo = false
    private(set) var error: String?
    /// Something that does not stop the picture.
    private(set) var problem: String?
    private(set) var speeds: [Double] = [1]

    var speed: Double = 1 { didSet { if streaming, oldValue != speed { start() } } }
    var muted = true { didSet { if streaming, oldValue != muted { start() } } }

    @ObservationIgnored let layer = AVSampleBufferDisplayLayer()
    @ObservationIgnored private let sound = AVSampleBufferAudioRenderer()
    @ObservationIgnored private let clock = AVSampleBufferRenderSynchronizer()
    @ObservationIgnored private let project: String
    @ObservationIgnored private let media: String
    @ObservationIgnored private let link: MacLink
    @ObservationIgnored private var socket: Socket?
    @ObservationIgnored private var runner: Task<Void, Never>?
    @ObservationIgnored private var generation: UInt32 = 0
    @ObservationIgnored private var shown: UInt32 = 0
    @ObservationIgnored private var fps: Double = 24
    /// The Mac sends pictures and sound.
    @ObservationIgnored private var streaming = false
    @ObservationIgnored private var ended = false
    /// How far pictures and sound have come, in seconds of this play.
    @ObservationIgnored private var buffered: (video: Double, sound: Double) = (0, 0)
    @ObservationIgnored private var goOn: Task<Void, Never>?
    @ObservationIgnored private var decoding: Task<Void, Never>?
    @ObservationIgnored private var originSecs: Double = 0
    @ObservationIgnored private var video = VideoUnpacker()
    @ObservationIgnored private var needsKeyframe = true
    @ObservationIgnored private var ticker: CADisplayLink?
    @ObservationIgnored private var reported: Int64 = -1
    @ObservationIgnored private var watch: SoundWatch?

    init(project: String, media: String, link: MacLink, initialSeconds: Double? = nil) {
        self.project = project
        self.media = media
        self.link = link
        if let initialSeconds { currentSeconds = max(0, initialSeconds) }
        layer.videoGravity = .resizeAspect
        clock.addRenderer(layer.sampleBufferRenderer)
        clock.addRenderer(sound)
        sound.audioTimePitchAlgorithm = .timeDomain
    }

    func open() {
        error = nil
        if watch == nil {
            watch = SoundWatch(sound, pause: { [weak self] in self?.pause() }, restart: { [weak self] in
                if let self, self.streaming { self.start() }
            })
        }
        runner?.cancel()
        runner = Task { [weak self] in
            while !Task.isCancelled {
                guard let self, self.error == nil else { return }
                await self.run()
                try? await Task.sleep(for: .milliseconds(400))
            }
        }
    }

    private func run() async {
        do {
            if duration == 0 {
                let info = try await link.ask("viewer.source_info", ["project": .string(project), "media": .string(media)])
                duration = info["duration_secs"].double ?? 0
                hasAudio = info["has_audio"].bool ?? false
                isVideo = info["kind"].string == "video"
                if let list = info["speeds"].array?.compactMap(\.double), !list.isEmpty { speeds = list }
                if let rate = info["fps"].double, rate.isFinite, rate > 0 { fps = min(max(rate, 1), 1000) }
            }
            let socket = try await link.openSource(project: project, media: media)
            self.socket = socket
            isOffline = false
            if isPlaying { start() } else { seek(currentSeconds) }
            do {
                for try await message in socket.messages {
                    switch message {
                    case .binary(let data): take(data)
                    case .text(let data): if let body = try? JSON(data) { take(body) }
                    }
                }
            } catch {}
            socket.close()
            if self.socket === socket { self.socket = nil }
        } catch let refusal as MacLink.MacError {
            fail(refusal.localizedDescription)
        } catch {}
        if !Task.isCancelled { isOffline = true }
    }

    private func fail(_ message: String) {
        halt()
        error = message
    }

    func close() {
        watch?.stop()
        watch = nil
        halt()
        runner?.cancel()
        runner = nil
        socket?.close()
        socket = nil
    }

    /// Shows a moment. Playing goes on from there when the finger rests.
    func seek(_ seconds: Double) {
        stopStream()
        currentSeconds = min(max(0, seconds), max(duration, 0))
        generation &+= 1
        send(["t": "seek", "gen": .int(Int64(generation)), "secs": .number(currentSeconds)])
        goOn?.cancel()
        guard isPlaying else { return }
        goOn = Task {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled, isPlaying else { return }
            if currentSeconds < duration - 0.05 { start() } else { isPlaying = false }
        }
    }

    func toggle() {
        if isPlaying { pause() } else { play() }
    }

    func play() {
        guard error == nil, duration > 0 else { return }
        if currentSeconds >= duration - 0.05 { currentSeconds = 0 }
        start()
    }

    private func start() {
        goOn?.cancel()
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        flush()
        generation &+= 1
        originSecs = currentSeconds
        isPlaying = true
        streaming = true
        isWaiting = true
        problem = nil
        send([
            "t": "play",
            "gen": .int(Int64(generation)),
            "from_secs": .number(currentSeconds),
            "speed": .number(speed),
            "muted": .bool(muted),
        ])
        if ticker == nil {
            let ticker = CADisplayLink(target: SourceTicker { [weak self] in self?.tick() }, selector: #selector(SourceTicker.fire))
            ticker.add(to: .main, forMode: .common)
            self.ticker = ticker
        }
    }

    func pause() {
        guard isPlaying else { return }
        halt()
        seek(currentSeconds)
    }

    private func halt() {
        goOn?.cancel()
        stopStream()
        isPlaying = false
    }

    private func stopStream() {
        guard streaming else { return }
        streaming = false
        isWaiting = false
        clock.setRate(0, time: clock.currentTime())
        ticker?.invalidate()
        ticker = nil
        send(["t": "stop"])
    }

    private func flush() {
        clock.setRate(0, time: .zero)
        layer.sampleBufferRenderer.flush()
        sound.flush()
        needsKeyframe = true
        video = VideoUnpacker()
        reported = -1
        ended = false
        buffered = (0, 0)
    }

    private func send(_ body: JSON) {
        socket?.send(body.data)
    }

    private func tick() {
        guard streaming else { return }
        let rawElapsed = clock.currentTime().seconds
        let elapsed = rawElapsed.isFinite ? max(0, rawElapsed) : 0
        currentSeconds = min(originSecs + elapsed * speed, duration)
        let frame = Int64(min(elapsed * fps, Double(Int64.max / 2)))
        if abs(frame - reported) >= 5 {
            reported = frame
            send(["t": "at", "frame": .int(frame)])
        }
        let ahead = (isVideo ? buffered.video : buffered.sound) - elapsed
        let hasAll = ended || (ahead > 0 && originSecs + (elapsed + ahead) * speed >= duration - 0.1)
        // "ended" comes with the last picture that was sent, not the last one shown.
        if currentSeconds >= duration - 0.02 || (ended && ahead <= 0) {
            currentSeconds = duration
            pause()
        } else if isWaiting {
            guard ahead >= 0.25 || hasAll else { return }
            isWaiting = false
            showsVideo = isVideo
            clock.setRate(1, time: clock.currentTime())
        } else if ahead < 0.04, !hasAll {
            // Without the next pictures, hold the clock instead of letting it run on alone.
            isWaiting = true
            clock.setRate(0, time: clock.currentTime())
        }
    }

    private func take(_ body: JSON) {
        // Something about a moment or a play that was left since.
        if let old = body["gen"].int, old != Int64(generation) { return }
        switch body["t"].string {
        case "ended": ended = true
        case "error": fail(body["message"].string ?? "Your Mac could not play this source.")
        // The Mac plays on without this sound.
        case "sound_error": problem = body["message"].string
        default: break
        }
    }

    private func take(_ data: Data) {
        guard data.count > 16 else { return }
        let data = Data(data)
        let gen = data.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: 4, as: UInt32.self)) }
        let pos = data.withUnsafeBytes { Int64(littleEndian: $0.loadUnaligned(fromByteOffset: 8, as: Int64.self)) }
        let payload = data.dropFirst(16)
        switch data[0] {
        case 1:
            if gen >= shown, !streaming {
                shown = gen
                let copy = Data(payload)
                decoding?.cancel()
                decoding = Task {
                    guard let image = await Self.decode(copy), !Task.isCancelled, !streaming else { return }
                    still = image
                    showsVideo = false
                }
            }
        case 2 where gen == self.generation:
            let key = data[1] & 1 == 1
            if needsKeyframe, !key { return }
            needsKeyframe = false
            let scale = CMTimeScale(max(1, min(Int(fps.rounded()), 1000)))
            let t = CMTime(value: pos, timescale: scale)
            guard let sample = video.sample(Data(payload), at: t, duration: CMTime(value: 1, timescale: scale), key: key) else { return }
            layer.sampleBufferRenderer.enqueue(sample)
            buffered.video = Double(pos + 1) / fps
        case 3 where gen == self.generation:
            guard let sample = Self.soundSample(Data(payload.dropFirst(8)), at: pos) else { return }
            sound.enqueue(sample)
            buffered.sound = Double(pos + 1024) / 48_000
        default: break
        }
    }

    @concurrent private nonisolated static func decode(_ jpeg: Data) async -> UIImage? {
        UIImage(data: jpeg)?.preparingForDisplay()
    }

    private static let soundFormat: CMAudioFormatDescription? = {
        var basic = AudioStreamBasicDescription(mSampleRate: 48_000, mFormatID: kAudioFormatMPEG4AAC, mFormatFlags: 0, mBytesPerPacket: 0,
                                                mFramesPerPacket: 1024, mBytesPerFrame: 0, mChannelsPerFrame: 2, mBitsPerChannel: 0, mReserved: 0)
        let config: [UInt8] = [0x11, 0x90]
        var format: CMAudioFormatDescription?
        CMAudioFormatDescriptionCreate(allocator: nil, asbd: &basic, layoutSize: 0, layout: nil, magicCookieSize: config.count, magicCookie: config, extensions: nil, formatDescriptionOut: &format)
        return format
    }()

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

private final class SourceTicker: NSObject {
    private let action: () -> Void
    init(_ action: @escaping () -> Void) { self.action = action }
    @objc func fire() { action() }
}

/// Source viewer sheet: scrub & play a media asset, mark In/Out, and Insert / Overwrite / Append.
struct SourcePlayerSheet: View {
    let editor: Editor
    @Environment(ViewerModel.self) private var viewer
    let mediaID: String
    var jumpSeconds: Double?

    var body: some View {
        Once {
            (SourceSession(project: editor.id, media: mediaID, link: editor.link, initialSeconds: jumpSeconds), ArtStore(link: editor.link))
        } content: { session, art in
            SourcePlayer(editor: editor, viewer: viewer, mediaID: mediaID, session: session, art: art)
        }
    }
}

private struct SourcePlayer: View {
    let editor: Editor
    let viewer: ViewerModel
    let mediaID: String
    @Bindable var session: SourceSession
    let art: ArtStore

    @Environment(\.dismiss) private var dismiss
    @State private var fullScreen = false
    /// Why the Mac did not make the last edit.
    @State private var refusal: String?

    private var marks: SourceMarks { viewer.sourceMarks.marks(of: mediaID, in: editor.doc) }

    private func setMark(end: Bool) {
        let now = session.currentSeconds
        var marks = self.marks
        if end {
            marks.end = now
            if let start = marks.start, start >= now { marks.start = nil }
        } else {
            marks.start = now
            if let end = marks.end, end <= now { marks.end = nil }
        }
        viewer.sourceMarks.set(marks, of: mediaID, in: editor.doc)
    }

    private var title: String {
        editor.doc.media[mediaID]?["name"].string ?? mediaID
    }

    var body: some View {
        NavigationStack {
            // At half height and in landscape the column is taller than the sheet.
            ScrollView {
                VStack(spacing: 14) {
                    picture(active: !fullScreen)
                        .frame(maxWidth: .infinity)
                        .frame(height: 210)
                        .clipShape(RoundedRectangle(cornerRadius: 12))
                        .accessibilityIdentifier("source.picture")
                    scrubber
                    transport
                    markButtons
                    editButtons
                }
                .padding(16)
            }
            .scrollBounceBehavior(.basedOnSize)
            .background(Theme.page)
            .foregroundStyle(Theme.text)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close") { dismiss() }
                        .accessibilityIdentifier("source.close")
                }
            }
            .fullScreenCover(isPresented: $fullScreen) { fullScreenPlayer }
            .onAppear {
                viewer.stopShuttle(editor)
                session.open()
            }
            .onDisappear { session.close() }
        }
    }

    /// The picture as large as the screen allows, with the same controls under it.
    private var fullScreenPlayer: some View {
        VStack(spacing: 10) {
            HStack {
                Button("Done") { fullScreen = false }
                    .font(.subheadline.weight(.semibold))
                    .frame(minWidth: 44, minHeight: 44)
                    .accessibilityIdentifier("source.fullscreen.done")
                Spacer()
                Text(title).font(.footnote).lineLimit(1).foregroundStyle(Theme.secondary)
            }
            picture(active: fullScreen)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityIdentifier("source.fullscreen.picture")
            scrubber
            transport
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
        .foregroundStyle(Theme.text)
        .background(Color.black.ignoresSafeArea())
    }

    /// The sheet and full screen share one video layer. The one that is `active` has it.
    private func picture(active: Bool) -> some View {
        ZStack {
            Color.black
            if session.isVideo {
                if let still = session.still { Image(uiImage: still).resizable().scaledToFit() }
                VideoSurface(layer: session.layer, active: active).opacity(session.showsVideo ? 1 : 0)
            } else if let bins = art.waveform(project: editor.id, media: mediaID) {
                HStack(spacing: 2) {
                    ForEach(Array(bins.enumerated()), id: \.offset) { _, v in
                        RoundedRectangle(cornerRadius: 1)
                            .fill(Theme.waveform)
                            .frame(width: 3, height: max(4, CGFloat(v) * 120))
                    }
                }
                .padding(.horizontal, 12)
            } else {
                Image(systemName: "waveform").font(.largeTitle).foregroundStyle(Theme.waveform)
            }
            if let error = session.error {
                Color.black
                ContentUnavailableView {
                    Label("Source unavailable", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(error)
                } actions: {
                    Button("Try again") { session.open() }.buttonStyle(.prominent).accessibilityIdentifier("source.retry")
                }
            } else if session.isOffline {
                Label("Looking for your Mac…", systemImage: "wifi.slash")
                    .font(.footnote).padding(10).background(.ultraThinMaterial, in: Capsule())
            } else if session.isWaiting || (session.isVideo && session.still == nil) {
                ProgressView().controlSize(.large)
            }
        }
        .contentShape(.rect)
        .onTapGesture { session.toggle() }
    }

    /// With the In and Out range on it.
    private var scrubber: some View {
        VStack(spacing: 6) {
            GeometryReader { geo in
                let w = max(geo.size.width, 1)
                let frac = session.duration > 0 ? session.currentSeconds / session.duration : 0
                ZStack(alignment: .leading) {
                    Capsule().fill(Theme.raised).frame(height: 6)
                    if marks != SourceMarks(), session.duration > 0 {
                        let inn = marks.start ?? 0, out = marks.end ?? session.duration
                        Rectangle()
                            .fill(Theme.accent.opacity(0.45))
                            .frame(width: max(2, CGFloat((out - inn) / session.duration) * w), height: 6)
                            .offset(x: CGFloat(inn / session.duration) * w)
                    }
                    Circle().fill(Theme.accent).frame(width: 16, height: 16)
                        .offset(x: max(0, min(w - 16, CGFloat(frac) * w - 8)))
                }
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { value in
                            let f = min(max(0, value.location.x / w), 1)
                            session.seek(Double(f) * session.duration)
                        }
                )
            }
            .frame(height: 44)
            .accessibilityElement()
            .accessibilityLabel("Position")
            .accessibilityValue(formatClock(session.currentSeconds))
            .accessibilityAdjustableAction { session.seek(session.currentSeconds + ($0 == .increment ? 1 : -1)) }
            .accessibilityIdentifier("source.scrub")

            HStack {
                Text(formatClock(session.currentSeconds)).font(.caption.monospacedDigit())
                Spacer()
                if marks != SourceMarks() {
                    Text("In \(formatClock(marks.start ?? 0)) · Out \(formatClock(marks.end ?? session.duration))")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(Theme.accent)
                        .accessibilityIdentifier("source.marks")
                }
                Spacer()
                Text(formatClock(session.duration)).font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
            }
            if let problem = session.problem {
                Text(problem).font(.caption).foregroundStyle(Theme.warning).lineLimit(3)
            }
        }
    }

    private var transport: some View {
        HStack(spacing: 12) {
            Button("-1s", systemImage: "gobackward") { session.seek(session.currentSeconds - 1) }
                .frame(minWidth: 44, minHeight: 44)
                .accessibilityIdentifier("source.back")
            Button(session.isPlaying ? "Pause" : "Play", systemImage: session.isPlaying ? "pause.fill" : "play.fill") {
                session.toggle()
            }
            .font(.title2)
            .frame(minWidth: 44, minHeight: 44)
            .accessibilityIdentifier("source.play")
            Button("+1s", systemImage: "goforward") { session.seek(session.currentSeconds + 1) }
                .frame(minWidth: 44, minHeight: 44)
                .accessibilityIdentifier("source.forward")
            Spacer()
            Menu {
                ForEach(session.speeds, id: \.self) { s in
                    Button("\(String(format: "%g", s))×") { session.speed = s }
                }
            } label: {
                Text("\(String(format: "%g", session.speed))×")
                    .font(.caption.monospacedDigit().weight(.semibold))
                    .padding(.horizontal, 10)
                    .frame(minHeight: 36)
                    .background(Theme.surface, in: Capsule())
                    .frame(minHeight: 44)
                    .contentShape(.rect)
            }
            .accessibilityIdentifier("source.speed")

            if session.hasAudio {
                Button(session.muted ? "Unmute" : "Mute", systemImage: session.muted ? "speaker.slash.fill" : "speaker.wave.2.fill") {
                    session.muted.toggle()
                }
                .frame(minWidth: 44, minHeight: 44)
                .accessibilityIdentifier("source.mute")
            }
            Button(fullScreen ? "Reduce" : "Expand", systemImage: fullScreen ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right") {
                fullScreen.toggle()
            }
            .frame(minWidth: 44, minHeight: 44)
            .accessibilityIdentifier("source.expand")
        }
        .labelStyle(.iconOnly)
        .foregroundStyle(Theme.text)
    }

    private var markButtons: some View {
        HStack(spacing: 10) {
            Button("Mark In") { setMark(end: false) }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                .accessibilityIdentifier("source.markIn")
            Button("Mark Out") { setMark(end: true) }
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                .accessibilityIdentifier("source.markOut")
            if marks != SourceMarks() {
                Button("Clear") { viewer.sourceMarks.set(SourceMarks(), of: mediaID, in: editor.doc) }
                    .font(.subheadline)
                    .foregroundStyle(Theme.secondary)
                    .frame(minHeight: 44)
            }
        }
    }

    /// Insert (W), Overwrite (D) and Append (E) on the Mac.
    private var editButtons: some View {
        VStack(spacing: 10) {
            HStack(spacing: 10) {
                Button("Insert") { edit("insert") }
                    .buttonStyle(.prominent)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .accessibilityIdentifier("source.insert")
                Button("Overwrite") { edit("overwrite") }
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .accessibilityIdentifier("source.overwrite")
                Button("Append") { edit("append") }
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .accessibilityIdentifier("source.append")
            }
            .disabled(session.error != nil || editor.macWindow.readOnly)
            if let refusal {
                Text(refusal)
                    .font(.footnote)
                    .foregroundStyle(Theme.error)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("source.refusal")
            }
        }
    }

    /// The player stays open, so more parts of the same source can follow.
    private func edit(_ mode: String) {
        var params: JSON = [
            "media": .string(mediaID),
            "mode": .string(mode),
            "at": .int(editor.playhead),
        ]
        if let start = marks.start { params["in_flicks"] = .int(Flicks.from(seconds: start)) }
        if let end = marks.end { params["out_flicks"] = .int(Flicks.from(seconds: end)) }
        if let lead = editor.lead { params["selected"] = .string(lead) }
        let done = ["insert": "Inserted", "overwrite": "Overwrote with", "append": "Added at the end:"][mode] ?? "Added"
        refusal = nil
        Task {
            do {
                let answer = try await editor.perform("edit.viewer.source_edit", params)
                editor.notice = Editor.Notice(text: answer["note"].string ?? "\(done) \(title).")
            } catch {
                refusal = error.localizedDescription
                // It stands under the buttons now, so it need not cover the picture too.
                if let failure = editor.failure, failure.text == refusal { editor.dismiss(failure) }
            }
        }
    }

    private func formatClock(_ secs: Double) -> String {
        guard secs.isFinite else { return "0:00.000" }
        let clamped = min(max(0, secs), Double(Int.max / 2))
        let whole = Int(clamped)
        return String(format: "%d:%02d.%03d", whole / 60, whole % 60, Int((clamped - Double(whole)) * 1000))
    }
}
