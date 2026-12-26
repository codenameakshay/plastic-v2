import Foundation

/// A Mac this phone is paired with. The secret half lives in the keychain under the same ID.
nonisolated struct PairedMac: Codable, Equatable, Identifiable {
    var name: String
    var pin: Pin
    var port: UInt16
    /// Where the Mac said it can be reached. It sends a fresh list at every connection.
    var hosts: [String]
    /// Addresses that the user typed on this phone.
    var added: [String]?
    /// The address that worked last, tried first.
    var lastHost: String?

    var id: String { publicID }
    var publicID: String { pin.fingerprint.prefix(8).map { String(format: "%02x", $0) }.joined() }

    /// Splits a user's own address, which may carry a port.
    func route(_ host: String) -> (host: String, port: UInt16) {
        let plain = host.hasPrefix("[") ? host.split(separator: "]", maxSplits: 1, omittingEmptySubsequences: false) : nil
        if let plain, plain.count == 2 {
            return (String(plain[0].dropFirst()), plain[1].hasPrefix(":") ? UInt16(plain[1].dropFirst()) ?? port : port)
        }
        let parts = host.split(separator: ":")
        if parts.count == 2, let own = UInt16(parts[1]) { return (String(parts[0]), own) }
        return (host, port)
    }

    /// Where to try, best first: the address that worked last, then what the Mac listed.
    func routes(_ path: String, only: String? = nil) -> [(host: String, url: URL)] {
        var tried: Set<String> = []
        let all = only.map { [$0] } ?? everywhere
        return all.filter { tried.insert($0).inserted }.compactMap { host in
            Dialer.url(route(host), path, scheme: "wss").map { (host, $0) }
        }
    }

    var everywhere: [String] { [lastHost].compactMap(\.self) + hosts + (added ?? []) }

    static func saved() -> PairedMac? {
        UserDefaults.standard.data(forKey: "mac").flatMap { try? JSONDecoder().decode(PairedMac.self, from: $0) }
    }

    func save() {
        UserDefaults.standard.set(try? JSONEncoder().encode(self), forKey: "mac")
    }

    static func forget() {
        if let mac = saved() { PhoneKey.forget(mac.publicID) }
        UserDefaults.standard.removeObject(forKey: "mac")
        ProjectCache.clear()
    }
}
