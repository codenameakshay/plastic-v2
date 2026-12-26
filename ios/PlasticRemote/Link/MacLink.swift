import Foundation
import Network
import Observation
import UIKit

/// The phone's connection to its Mac. It keeps itself open: after sleep, a network change or a Mac
/// restart it finds the Mac again and carries on.
@Observable
final class MacLink {
    enum Phase: Equatable {
        case unpaired
        case connecting(since: Date)
        case online
        /// The Mac turned this phone away.
        case removed
    }

    private(set) var phase: Phase = .unpaired
    private(set) var mac: PairedMac?
    /// Milliseconds for one question and answer, for the connection label.
    private(set) var delay: Double?
    private(set) var macVersion = ""
    private(set) var macProtocol: Int64 = 0
    /// Why the Mac can't be reached. Nil while connected and in the first seconds without a connection.
    private(set) var trouble: Trouble?
    /// Mobile data, a hotspot or Low Data Mode.
    private(set) var isCostly = false
    var currentHost: String? { socket?.host ?? mac?.lastHost }

    @ObservationIgnored private var listeners: [String: (event: (JSON) -> Void, online: () -> Void)] = [:]

    /// `event` gets everything the Mac sends. `online` runs after every new connection, before waiting
    /// requests go out again. A name replaces its earlier listener.
    func listen(_ name: String, event: @escaping (JSON) -> Void, online: @escaping () -> Void = {}) { listeners[name] = (event, online) }
    func stopListening(_ name: String) { listeners[name] = nil }

    @ObservationIgnored private var socket: Socket?
    @ObservationIgnored private var runner: Task<Void, Never>?
    @ObservationIgnored private var nextID: Int64 = 1
    /// When the Mac last said anything.
    @ObservationIgnored private var heard = ContinuousClock.now
    @ObservationIgnored private var waiting: [Int64: Waiting] = [:]
    @ObservationIgnored private var nudge: AsyncStream<Void>.Continuation?
    @ObservationIgnored private var examNudge: AsyncStream<Void>.Continuation?
    @ObservationIgnored private var pathSatisfied = true
    @ObservationIgnored private var resetBackoff = false

    private struct Waiting {
        var body: Data
        /// Safe to send again after a reconnect.
        var repeats: Bool
        weak var socket: Socket?
        var done: CheckedContinuation<JSON, Error>
    }

    /// Raised when the messages change in a way that an older app would get wrong.
    static let spoken: Int64 = 1
    private struct Mismatch: Error { var trouble: Trouble }
    struct MacError: LocalizedError { var errorDescription: String? }
    /// Pairing never reached the Mac.
    struct Blocked: LocalizedError {
        var trouble: Trouble
        var errorDescription: String? { trouble.title }
    }
    struct Offline: LocalizedError { var errorDescription: String? { "Not connected to your Mac." } }

    init(mac: PairedMac? = PairedMac.saved()) {
        self.mac = mac
        if mac != nil { start() }
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.wake() }
        }
    }

    // MARK: Pairing

    func pair(with code: PairingCode) async throws {
        let mac = PairedMac(name: code.name, pin: Pin(fingerprint: code.fingerprint), port: code.port, hosts: code.hosts)
        let key = try PhoneKey.make(for: mac.publicID)
        let web = Web(mac: mac, host: nil)
        let body: JSON = ["token": .string(code.token), "key": .string(key.base64URL),
                          "name": .string(UIDevice.current.name), "model": .string(UIDevice.current.localizedModel)]
        let (reply, host): (JSON, String)
        do { (reply, host) = try await web.pair(body: body.data) } catch is Socket.Unreachable {
            throw Blocked(trouble: await Trouble.find(mac))
        }
        guard let certificate = reply["certificate"].string.flatMap(Data.init(base64URL:)) else {
            throw MacError(errorDescription: "The Mac's answer made no sense. Update Plastic on your Mac.")
        }
        try PhoneKey.store(certificate: certificate, for: mac.publicID)
        guard PhoneKey.identity(for: mac.publicID) != nil else {
            throw PhoneKey.Failure(what: "This iPhone could not save the pairing.")
        }
        let previousMac = self.mac?.publicID ?? UserDefaults.standard.string(forKey: "last-paired-mac")
        if let old = self.mac, old.publicID != mac.publicID { PhoneKey.forget(old.publicID) }
        if let previousMac, previousMac != mac.publicID {
            Editor.discardAll()
            ProjectCache.clear()
            ExportDelivery.shared.discardAll()
        }
        UserDefaults.standard.set(mac.publicID, forKey: "last-paired-mac")
        var paired = mac
        paired.lastHost = host
        paired.save()
        self.mac = paired
        start()
    }

    /// One more place to look for the Mac, for example its Tailscale name. The pin still decides whether it is the Mac.
    func add(address: String) {
        var host = address.trimmingCharacters(in: .whitespacesAndNewlines)
        for prefix in ["https://", "http://"] where host.lowercased().hasPrefix(prefix) {
            host = String(host.dropFirst(prefix.count))
        }
        while host.hasSuffix("/") { host.removeLast() }
        guard !host.isEmpty, var mac, Dialer.url(mac.route(host), "/v1/control", scheme: "wss") != nil else { return }
        // Tried first until something else works.
        mac.lastHost = host
        mac.added = Array(([host] + (mac.added ?? []).filter { $0 != host }).prefix(4))
        mac.save()
        self.mac = mac
        retry()
    }

    /// The user asks for a new attempt. One that is under way can hang on a dead address for some seconds, so it ends.
    func retry() {
        guard mac != nil, phase != .removed else { return }
        guard phase != .online else { return wake() }
        trouble = nil
        start()
    }

    func unpair() {
        runner?.cancel()
        socket?.close()
        socket = nil
        fail(Offline())
        PairedMac.forget()
        ExportDelivery.shared.discardAll()
        mac = nil
        trouble = nil
        phase = .unpaired
    }

    // MARK: Staying connected

    private func start() {
        runner?.cancel()
        nudge?.finish()
        examNudge?.finish()
        socket?.close()
        socket = nil
        phase = .connecting(since: .now)
        runner = Task { [weak self] in await self?.run() }
    }

    /// Something changed that makes a new attempt worthwhile now: the app opened or the network came back.
    private func wake() {
        resetBackoff = true
        nudge?.yield()
        examNudge?.yield()
        // The connection may have died while the phone slept. A question finds out quickly.
        if phase == .online { Task { await checkPulse(patience: 4) } }
    }

    /// Backoff seconds before the next dial attempt, longer when mismatched or in the background to save battery.
    nonisolated static func retryPause(attempt: Int, mismatch: Bool, background: Bool) -> Double {
        if mismatch { return 60 }
        // Someone is looking at the screen, and a Mac that wakes up should not leave them waiting.
        let steps: [Double] = [0.2, 0.5, 1, 2, 3, 5, 8]
        let base = steps[min(max(0, attempt), steps.count - 1)]
        return background ? max(base, 30) : base
    }

    private func run() async {
        let (nudges, nudge) = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
        self.nudge = nudge
        let (examNudges, examNudge) = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
        self.examNudge = examNudge
        let monitor = NWPathMonitor()
        // A connection over the old network can look alive for a long time, so a change also checks it.
        monitor.pathUpdateHandler = { path in
            let satisfied = path.status == .satisfied
            let costly = path.isExpensive || path.isConstrained
            Task { @MainActor [weak self] in
                guard let self else { return }
                let wasSatisfied = self.pathSatisfied
                self.pathSatisfied = satisfied
                self.isCostly = costly
                if satisfied { self.wake() }
                else if wasSatisfied { self.examNudge?.yield() }
            }
        }
        monitor.start(queue: .main)
        defer { monitor.cancel() }
        let doctor = Task { await examine(nudges: examNudges) }
        defer { doctor.cancel() }
        var nudged = nudges.makeAsyncIterator()
        var attempt = 0
        phase = .connecting(since: .now)
        var lost = ContinuousClock.now
        while !Task.isCancelled, let mac {
            if resetBackoff { attempt = 0; resetBackoff = false }
            if !pathSatisfied {
                // No network at all: wait for NWPathMonitor or a manual wake instead of burning radio power.
                _ = await nudged.next()
                continue
            }
            var mismatched = false
            var opened: Socket?
            do {
                let dialer = Dialer(pin: mac.pin, identityName: mac.publicID)
                let socket = try await Socket.open(mac.routes("/v1/control"), dialer: dialer)
                if Task.isCancelled { socket.close(); return }
                opened = socket
                self.socket = socket
                let listener = Task { try await self.listen(to: socket) }
                defer { listener.cancel() }
                let limit = Task { try await Task.sleep(for: .seconds(8)); socket.close() }
                defer { limit.cancel() }
                try await greet(socket)
                limit.cancel()
                attempt = 0
                Timing.note("connect", since: lost)
                let pulse = Task { while !Task.isCancelled { try? await Task.sleep(for: .seconds(5)); await self.checkPulse(patience: 10) } }
                defer { pulse.cancel() }
                try await listener.value
            } catch let other as Mismatch {
                if !Task.isCancelled {
                    trouble = other.trouble
                    mismatched = true
                }
            } catch is Socket.Refused {
                opened?.close()
                if self.socket === opened { self.socket = nil }
                if Task.isCancelled { return }
                phase = .removed
                // This iPhone may no longer see the projects. Edits that wait stay, for when it is paired again.
                ProjectCache.clear()
                fail(Socket.Refused())
                return
            } catch {
                // This address answers but goes no further. The others get their turn before it.
                if !Task.isCancelled, phase != .online, let host = opened?.host, self.mac?.lastHost == host { self.mac?.lastHost = nil }
            }
            opened?.close()
            if self.socket === opened { self.socket = nil }
            if Task.isCancelled { return }
            if case .online = phase {
                phase = .connecting(since: .now)
                lost = .now
            }
            // Short waits first: most drops are a network change that is over in a second.
            let pause = Self.retryPause(attempt: attempt, mismatch: mismatched, background: UIApplication.shared.applicationState == .background)
            attempt += 1
            let timer = Task { try? await Task.sleep(for: .seconds(pause)); nudge.yield() }
            _ = await nudged.next()
            timer.cancel()
        }
    }

    /// Finds out what is wrong when a connection takes longer than a network change does.
    private func examine(nudges: AsyncStream<Void>) async {
        var woken = nudges.makeAsyncIterator()
        var checks = 0
        while !Task.isCancelled {
            guard let mac, case .connecting(let since) = phase else {
                trouble = nil
                checks = 0
                try? await Task.sleep(for: .seconds(1))
                continue
            }
            if UIApplication.shared.applicationState != .active {
                try? await Task.sleep(for: .seconds(2))
                continue
            }
            // Already known from the Mac itself.
            if trouble == .oldMac || trouble == .oldPhone {
                try? await Task.sleep(for: .seconds(2))
                continue
            }
            let elapsed = Date.now.timeIntervalSince(since)
            if elapsed <= 4 {
                try? await Task.sleep(for: .seconds(min(1, 4.1 - elapsed)))
                continue
            }
            let found = await Trouble.find(mac)
            if case .connecting = phase, trouble != .oldMac, trouble != .oldPhone { trouble = found }
            let wait = [5.0, 15.0, 30.0, 60.0][min(checks, 3)]
            checks += 1
            let timer = Task { [examNudge] in try? await Task.sleep(for: .seconds(wait)); examNudge?.yield() }
            _ = await woken.next()
            timer.cancel()
            if trouble == nil { checks = 0 }
        }
    }

    private func greet(_ socket: Socket) async throws {
        let hello = try await ask("hello", [:], repeats: false, on: socket)
        guard var mac else { return }
        macVersion = hello["version"].string ?? ""
        macProtocol = hello["protocol"].int ?? 0
        guard macProtocol == Self.spoken else { throw Mismatch(trouble: macProtocol < Self.spoken ? .oldMac : .oldPhone) }
        mac.name = hello["mac"].string ?? mac.name
        mac.hosts = hello["addresses"].array?.compactMap(\.string) ?? mac.hosts
        mac.port = hello["port"].int.flatMap(UInt16.init(exactly:)) ?? mac.port
        mac.lastHost = socket.host
        self.mac = mac
        mac.save()
        phase = .online
        trouble = nil
        for listener in listeners.values { listener.online() }
        for id in waiting.keys.sorted() { if let request = waiting[id] { socket.send(request.body) } }
    }

    /// On a slow network a big answer can be ahead of this one, so the regular check waits longer.
    private func checkPulse(patience: Double) async {
        guard let socket else { return }
        let start = ContinuousClock.now
        let timeout = Task {
            repeat { try await Task.sleep(for: .seconds(patience)) } while heard > .now - .seconds(patience)
            socket.close()
        }
        _ = try? await ask("ping", [:], repeats: false, on: socket)
        timeout.cancel()
        delay = (ContinuousClock.now - start) / .milliseconds(1)
    }

    private func listen(to socket: Socket) async throws {
        // Nobody will answer these now. Leaving them open would also block the next attempt to connect.
        defer {
            for (id, request) in waiting where !request.repeats && request.socket === socket {
                waiting[id] = nil
                request.done.resume(throwing: Offline())
            }
        }
        for try await message in socket.messages {
            heard = .now
            guard case .text(let data) = message else { continue }
            // Parsing a big change off the main actor keeps scrolling smooth.
            guard let body = try? await parse(data) else { continue }
            if body["event"].string != nil {
                for listener in listeners.values { listener.event(body) }
            } else if let id = body["id"].int, let request = waiting.removeValue(forKey: id) {
                if let message = body["error"].string { request.done.resume(throwing: MacError(errorDescription: message)) }
                else { request.done.resume(returning: body["result"]) }
            }
        }
    }

    @concurrent private nonisolated func parse(_ data: Data) async throws -> JSON { try JSON(data) }

    // MARK: Asking

    /// Asks the Mac something. With `repeats`, the question survives a lost connection and is sent again.
    /// Use it only for questions that are safe to ask twice.
    /// With `stops`, a cancelled task stops waiting for the answer. The Mac does the work all the same, so without it
    /// the caller still hears what the Mac made and can take that back.
    func ask(_ method: String, _ params: JSON = [:], repeats: Bool = false, stops: Bool = false) async throws -> JSON {
        guard phase != .unpaired, phase != .removed else { throw Offline() }
        if socket == nil || phase != .online, !repeats { throw Offline() }
        return try await ask(method, params, repeats: repeats, stops: stops, on: phase == .online ? socket : nil)
    }

    private func ask(_ method: String, _ params: JSON, repeats: Bool, stops: Bool = false, on socket: Socket?) async throws -> JSON {
        let id = nextID
        nextID += 1
        let body = (["id": .int(id), "method": .string(method), "params": params] as JSON).data
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { done in
                if stops, Task.isCancelled {
                    done.resume(throwing: CancellationError())
                    return
                }
                waiting[id] = Waiting(body: body, repeats: repeats, socket: socket, done: done)
                socket?.send(body)
            }
        } onCancel: {
            if stops { Task { @MainActor [weak self] in self?.cancelRequest(id) } }
        }
    }

    private func cancelRequest(_ id: Int64) {
        waiting.removeValue(forKey: id)?.done.resume(throwing: CancellationError())
    }

    private func fail(_ error: Error) {
        let requests = waiting.values
        waiting = [:]
        for request in requests { request.done.resume(throwing: error) }
    }

    // MARK: Other connections to the same Mac

    /// Opens the picture channel on the address that the control channel found.
    func openPreview(project: String) async throws -> Socket {
        guard let mac, let host = socket?.host else { throw Offline() }
        let dialer = Dialer(pin: mac.pin, identityName: mac.publicID)
        return try await Socket.open(mac.routes("/v1/preview?project=\(project)", only: host), dialer: dialer)
    }

    /// Opens a source clip preview channel on the same Mac address.
    func openSource(project: String, media: String) async throws -> Socket {
        guard let mac, let host = socket?.host else { throw Offline() }
        let dialer = Dialer(pin: mac.pin, identityName: mac.publicID)
        let enc = media.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? media
        return try await Socket.open(mac.routes("/v1/source?project=\(project)&media=\(enc)", only: host), dialer: dialer)
    }

    var web: Web? {
        guard let mac else { return nil }
        return Web(mac: mac, host: socket?.host ?? mac.lastHost)
    }
}
