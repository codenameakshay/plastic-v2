import Foundation
import Network
import Synchronization

/// Why this phone can't reach its Mac, as far as the phone can tell.
nonisolated enum Trouble: Equatable, Sendable {
    /// The phone has no network at all.
    case offline
    /// iOS keeps Plastic off the local network until the user allows it.
    case localNetworkDenied
    /// The Mac is there, but nothing listens: the iPhone service is off.
    case serviceOff
    /// No answer from any address: another network, a sleeping Mac or a firewall. All look the same from here.
    case silent
    /// The two apps don't understand each other. Edits stay on the phone until they do.
    case oldMac, oldPhone

    var title: String {
        switch self {
        case .offline: "Your iPhone is offline"
        case .localNetworkDenied: "Plastic can't use your local network"
        case .serviceOff: "The iPhone service is off on your Mac"
        case .silent: "Your Mac doesn't answer"
        case .oldMac: "Plastic on your Mac is too old"
        case .oldPhone: "Plastic on this iPhone is too old"
        }
    }

    /// What to do about it, most likely cause first.
    var steps: [String] {
        switch self {
        case .offline: ["Turn on Wi-Fi or mobile data."]
        case .localNetworkDenied: ["Open Settings on this iPhone, choose Plastic, and turn on Local Network."]
        case .serviceOff: ["On your Mac, open Plastic, then Settings › iPhone, and choose Turn on."]
        case .oldMac: ["Update Plastic on your Mac. Then turn the iPhone service off and on in Settings › iPhone."]
        case .oldPhone: ["Update Plastic on this iPhone in TestFlight."]
        case .silent: [
            "Wake your Mac. A sleeping Mac can't answer.",
            "Connect both to the same Wi-Fi. Away from home, turn on Tailscale on both.",
            "On your Mac, open Plastic, then Settings › iPhone. If macOS asks about incoming connections, choose Allow.",
        ]
        }
    }

    /// One answer to a plain TCP connection.
    enum Answer: Equatable, Sendable { case open, refused, denied, noRoute, nothing }

    /// The clearest answer wins: iOS saying no explains every other silence.
    static func judge(_ answers: [Answer], online: Bool) -> Trouble {
        if !online { return .offline }
        if answers.contains(.denied) { return .localNetworkDenied }
        if answers.contains(.refused), !answers.contains(.open) { return .serviceOff }
        return .silent
    }

    /// Knocks at every address. It sends nothing, so it also tells no one anything.
    static func find(_ mac: PairedMac) async -> Trouble {
        let answers = await withTaskGroup(of: Answer.self) { group in
            for host in Set(mac.everywhere) { group.addTask { await knock(mac.route(host)) } }
            return await group.reduce(into: []) { $0.append($1) }
        }
        return judge(answers, online: await online())
    }

    private static func online() async -> Bool {
        for await path in NWPathMonitor() { return path.status == .satisfied }
        return true
    }

    private static func knock(_ route: (host: String, port: UInt16)) async -> Answer {
        guard let port = NWEndpoint.Port(rawValue: route.port) else { return .nothing }
        let connection = NWConnection(host: NWEndpoint.Host(route.host), port: port, using: .tcp)
        defer { connection.cancel() }
        return await withTaskCancellationHandler {
            await withCheckedContinuation { done in
                let once = Mutex<CheckedContinuation<Answer, Never>?>(done)
                @Sendable func finish(_ answer: Answer) {
                    once.withLock { waiting in defer { waiting = nil }; return waiting }?.resume(returning: answer)
                }
                let queue = DispatchQueue(label: "plastic.knock")
                connection.stateUpdateHandler = { [weak connection] state in
                    switch state {
                    case .ready: finish(.open)
                    case .waiting(let error), .failed(let error):
                        if connection?.currentPath?.unsatisfiedReason == .localNetworkDenied { finish(.denied) }
                        else if case .posix(.ECONNREFUSED) = error { finish(.refused) }
                        else { finish(.noRoute) }
                    case .cancelled: finish(.nothing)
                    default: break
                    }
                }
                connection.start(queue: queue)
                queue.asyncAfter(deadline: .now() + 3) { finish(.nothing) }
            }
        } onCancel: { connection.cancel() }
    }
}
