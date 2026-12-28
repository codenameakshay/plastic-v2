import Foundation

/// What the code on the Mac's screen says: which Mac, where it is, and a secret that works once.
nonisolated struct PairingCode: Equatable {
    var name: String
    var fingerprint: Data
    var token: String
    var port: UInt16
    var hosts: [String]

    init?(_ text: String) {
        guard let parts = URLComponents(string: text.trimmingCharacters(in: .whitespacesAndNewlines)),
              parts.scheme == "plastic", parts.host == "pair" else { return nil }
        var fields: [String: String] = [:]
        for item in parts.queryItems ?? [] { fields[item.name] = item.value }
        guard fields["v"] == "1", let fingerprint = fields["f"].flatMap(Data.init(base64URL:)), fingerprint.count == 32,
              let token = fields["t"], !token.isEmpty, let port = fields["p"].flatMap(UInt16.init) else { return nil }
        self.name = fields["n"] ?? "Mac"
        self.fingerprint = fingerprint
        self.token = token
        self.port = port
        self.hosts = (fields["a"] ?? "").split(separator: ",").map(String.init)
    }
}

extension Data {
    nonisolated init?(base64URL text: String) {
        var text = text.replacing("-", with: "+").replacing("_", with: "/")
        text += String(repeating: "=", count: (4 - text.count % 4) % 4)
        self.init(base64Encoded: text)
    }

    nonisolated var base64URL: String {
        base64EncodedString().replacing("+", with: "-").replacing("/", with: "_").replacing("=", with: "")
    }
}
