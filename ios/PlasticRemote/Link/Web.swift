import Foundation
import Synchronization

/// Plain requests to the Mac: pictures, files, uploads and pairing.
nonisolated final class Web: NSObject, URLSessionDelegate, Sendable {
    let mac: PairedMac
    /// Nil only while pairing.
    let host: String?
    /// Set once the paired Mac itself answered, whatever it said.
    private let answered = Mutex(false)

    init(mac: PairedMac, host: String?) {
        self.mac = mac
        self.host = host
    }

    private static func configuration() -> URLSessionConfiguration {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.tlsMinimumSupportedProtocolVersion = .TLSv13
        configuration.timeoutIntervalForRequest = 20
        configuration.httpMaximumConnectionsPerHost = 4
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        return configuration
    }

    func url(_ path: String, host: String? = nil) -> URL? {
        guard let host = host ?? self.host else { return nil }
        return Dialer.url(mac.route(host), path, scheme: "https")
    }

    func session() -> URLSession {
        URLSession(configuration: Self.configuration(), delegate: self, delegateQueue: nil)
    }

    func data(_ path: String) async throws -> Data {
        guard let url = url(path) else { throw MacLink.Offline() }
        let session = session()
        defer { session.finishTasksAndInvalidate() }
        let (data, response) = try await session.data(from: url)
        try Self.check(response, data)
        return data
    }

    static func check(_ response: URLResponse, _ data: Data) throws {
        guard let status = (response as? HTTPURLResponse)?.statusCode, !(200..<300).contains(status) else { return }
        let message = (try? JSON(data))?["error"].string ?? String(decoding: data.prefix(300), as: UTF8.self)
        throw MacLink.MacError(errorDescription: message.isEmpty ? "The Mac answered with error \(status)." : message)
    }

    /// Sends the pairing secret to each address in turn. The pin stops any other machine from seeing it.
    func pair(body: Data) async throws -> (JSON, String) {
        let session = session()
        defer { session.finishTasksAndInvalidate() }
        return try await withThrowingTaskGroup(of: (String, Bool).self) { group in
            for (index, host) in mac.hosts.enumerated() {
                group.addTask {
                    try await Task.sleep(for: .milliseconds(150 * index))
                    guard let url = self.url("/v1/reach", host: host) else { return (host, false) }
                    var request = URLRequest(url: url)
                    request.timeoutInterval = 8
                    return (host, (try? await session.data(for: request)) != nil)
                }
            }
            defer { group.cancelAll() }
            while let (host, reached) = try await group.next() {
                guard reached, let url = url("/v1/pair", host: host) else { continue }
                var request = URLRequest(url: url)
                request.httpMethod = "POST"
                request.setValue("application/json", forHTTPHeaderField: "Content-Type")
                request.httpBody = body
                let (data, response) = try await session.data(for: request)
                try Self.check(response, data)
                return (try JSON(data), host)
            }
            if answered.withLock({ $0 }) {
                throw MacLink.MacError(errorDescription: "Your Mac no longer accepts this code. Show a new one on your Mac and try again.")
            }
            throw MacLink.MacError(errorDescription: "This iPhone can't reach your Mac. Connect both to the same Wi-Fi or the same Tailscale network, then show a new code.")
        }
    }

    func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        switch challenge.protectionSpace.authenticationMethod {
        case NSURLAuthenticationMethodServerTrust:
            guard let trust = challenge.protectionSpace.serverTrust, mac.pin.matches(trust) else { return (.cancelAuthenticationChallenge, nil) }
            answered.withLock { $0 = true }
            return (.useCredential, URLCredential(trust: trust))
        case NSURLAuthenticationMethodClientCertificate:
            // A phone that was removed still has its old key. The Mac refuses that one, and a new pairing with it.
            guard host != nil, let identity = PhoneKey.identity(for: mac.publicID) else { return (.performDefaultHandling, nil) }
            return (.useCredential, URLCredential(identity: identity, certificates: nil, persistence: .forSession))
        default:
            return (.performDefaultHandling, nil)
        }
    }
}
