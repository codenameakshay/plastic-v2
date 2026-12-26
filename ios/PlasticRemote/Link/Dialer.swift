import Foundation
import Network
import Synchronization

/// Opens TLS connections to one Mac: pinned certificate, this phone's certificate, TLS 1.3 only.
nonisolated struct Dialer: Sendable {
    var pin: Pin
    /// Nil only while pairing.
    var identityName: String?

    /// Set once the other side has proved to be the paired Mac.
    final class Proof: Sendable { let given = Mutex(false) }

    func parameters(webSocket: Bool, proof: Proof? = nil) -> NWParameters {
        let tls = NWProtocolTLS.Options()
        let security = tls.securityProtocolOptions
        sec_protocol_options_set_min_tls_protocol_version(security, .TLSv13)
        sec_protocol_options_add_tls_application_protocol(security, "http/1.1")
        // Addresses carry no name to check. The pin is the check.
        sec_protocol_options_set_tls_server_name(security, "plastic.local")
        sec_protocol_options_set_verify_block(security, { [pin] _, trust, done in
            let isMac = pin.matches(sec_trust_copy_ref(trust).takeRetainedValue())
            if isMac { proof?.given.withLock { $0 = true } }
            done(isMac)
        }, .global(qos: .userInitiated))
        if let identityName, let identity = PhoneKey.identity(for: identityName), let local = sec_identity_create(identity) {
            sec_protocol_options_set_local_identity(security, local)
        }
        let tcp = NWProtocolTCP.Options()
        tcp.noDelay = true
        tcp.connectionTimeout = 8
        tcp.enableKeepalive = true
        tcp.keepaliveIdle = 5
        tcp.keepaliveInterval = 3
        tcp.keepaliveCount = 3
        let parameters = NWParameters(tls: tls, tcp: tcp)
        parameters.serviceClass = .responsiveData
        if webSocket {
            let options = NWProtocolWebSocket.Options()
            options.autoReplyPing = true
            options.maximumMessageSize = 64 << 20
            parameters.defaultProtocolStack.applicationProtocols.insert(options, at: 0)
        }
        return parameters
    }

    static func url(_ route: (host: String, port: UInt16), _ path: String, scheme: String) -> URL? {
        let forbidden = CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "/?#@"))
        guard !route.host.isEmpty, route.host.rangeOfCharacter(from: forbidden) == nil else { return nil }
        let host = route.host.contains(":") ? "[\(route.host)]" : route.host
        guard let url = URL(string: "\(scheme)://\(host):\(route.port)\(path)"), url.port == Int(route.port) else { return nil }
        return url
    }
}

/// An open WebSocket. `messages` ends when the connection does.
nonisolated final class Socket: Sendable {
    enum Message: Sendable { case text(Data), binary(Data) }

    let host: String
    let messages: AsyncThrowingStream<Message, Error>
    private let connection: NWConnection
    private let queue = DispatchQueue(label: "plastic.socket", qos: .userInteractive)

    private init(_ connection: NWConnection, host: String) {
        self.connection = connection
        self.host = host
        let (stream, feed) = AsyncThrowingStream<Message, Error>.makeStream()
        messages = stream
        feed.onTermination = { _ in connection.cancel() }
        connection.stateUpdateHandler = { state in
            switch state {
            case .failed(let error): feed.finish(throwing: error)
            case .cancelled: feed.finish()
            default: break
            }
        }
        // A phone that walks out of Wi-Fi keeps a dead connection for a long time unless told.
        connection.viabilityUpdateHandler = { viable in
            if !viable { feed.finish(throwing: NWError.posix(.ENETDOWN)) }
        }
        Self.receive(connection, into: feed)
    }

    private static func receive(_ connection: NWConnection, into feed: AsyncThrowingStream<Message, Error>.Continuation) {
        connection.receiveMessage { data, context, _, error in
            if let error { feed.finish(throwing: error); return }
            let kind = (context?.protocolMetadata(definition: NWProtocolWebSocket.definition) as? NWProtocolWebSocket.Metadata)?.opcode
            switch kind {
            case .text: feed.yield(.text(data ?? Data()))
            case .binary: feed.yield(.binary(data ?? Data()))
            case .close, nil: feed.finish(); return
            default: break
            }
            receive(connection, into: feed)
        }
    }

    func send(_ text: Data) {
        let context = NWConnection.ContentContext(identifier: "text", metadata: [NWProtocolWebSocket.Metadata(opcode: .text)])
        connection.send(content: text, contentContext: context, completion: .contentProcessed { [connection] error in
            if error != nil { connection.cancel() }
        })
    }

    func close() { connection.cancel() }

    /// Tries every address at once, a moment apart, and keeps the first that proves to be the paired Mac.
    static func open(_ routes: [(host: String, url: URL)], dialer: Dialer) async throws -> Socket {
        try await withThrowingTaskGroup(of: Socket?.self) { group in
            for (index, route) in routes.enumerated() {
                group.addTask {
                    try await Task.sleep(for: .milliseconds(120 * index))
                    // Each address tries again with backoff, for at most 8 seconds, without hammering a dead route.
                    let end = ContinuousClock.now + .seconds(8)
                    var pauseMs = 300
                    while !Task.isCancelled, .now < end {
                        let proof = Dialer.Proof()
                        do { return try await connect(.url(route.url), host: route.host, dialer: dialer, proof: proof) } catch {
                            // Only the Mac itself can say that this phone was removed. Another computer at that address cannot.
                            if case .tls(let status) = error as? NWError, Refused.codes.contains(status), proof.given.withLock({ $0 }) { throw Refused() }
                        }
                        try? await Task.sleep(for: .milliseconds(pauseMs))
                        pauseMs = min(pauseMs * 2, 2400)
                    }
                    return nil
                }
            }
            defer { group.cancelAll() }
            while let result = try await group.next() {
                if let socket = result { return socket }
            }
            throw Unreachable()
        }
    }

    struct Unreachable: LocalizedError { var errorDescription: String? { "Your Mac can't be reached." } }

    /// The Mac answered and turned this phone away.
    struct Refused: LocalizedError {
        static let codes: Set<OSStatus> = [errSSLPeerCertUnknown, errSSLPeerBadCert, errSSLPeerAccessDenied, errSSLPeerCertRevoked, -9876]
        var errorDescription: String? { "This iPhone is no longer paired with your Mac." }
    }

    private static func connect(_ endpoint: NWEndpoint, host: String, dialer: Dialer, proof: Dialer.Proof) async throws -> Socket {
        let connection = NWConnection(to: endpoint, using: dialer.parameters(webSocket: true, proof: proof))
        let queue = DispatchQueue(label: "plastic.dial", qos: .userInteractive)
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, Error>) in
                let once = Mutex<CheckedContinuation<Void, Error>?>(done)
                @Sendable func finish(_ result: Result<Void, Error>) {
                    once.withLock { waiting in defer { waiting = nil }; return waiting }?.resume(with: result)
                }
                connection.stateUpdateHandler = { state in
                    switch state {
                    case .ready: finish(.success(()))
                    // Waiting means no route now. Another address may work; this one is tried again on the next round.
                    case .waiting(let error), .failed(let error): connection.cancel(); finish(.failure(error))
                    case .cancelled: finish(.failure(CancellationError()))
                    default: break
                    }
                }
                connection.start(queue: queue)
                // `connectionTimeout` ends with TCP. A firewall can accept that and then never let TLS answer.
                queue.asyncAfter(deadline: .now() + 6) {
                    if once.withLock({ $0 != nil }) { connection.cancel(); finish(.failure(NWError.posix(.ETIMEDOUT))) }
                }
            }
        } onCancel: { connection.cancel() }
        return Socket(connection, host: host)
    }
}
