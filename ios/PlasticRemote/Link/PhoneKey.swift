import CryptoKit
import Foundation
import Security

/// This phone's half of the pairing. The private key is made in the Secure Enclave and never leaves it.
nonisolated enum PhoneKey {
    private static func tag(_ mac: String) -> Data { Data("dev.plastic.remote.key.\(mac)".utf8) }
    /// The key of a pairing that the Mac has not answered yet. The working one stays until it has.
    private static func newTag(_ mac: String) -> Data { Data("dev.plastic.remote.new-key.\(mac)".utf8) }
    private static func label(_ mac: String) -> String { "Plastic pairing \(mac)" }

    struct Failure: LocalizedError {
        var what: String
        var status: OSStatus?
        var errorDescription: String? { status.map { "\(what) (\($0))" } ?? what }
    }

    /// Makes a new key for a Mac and returns its public half. `store` puts it to use.
    static func make(for mac: String) throws -> Data {
        SecItemDelete([kSecClass: kSecClassKey, kSecAttrApplicationTag: newTag(mac)] as CFDictionary)
        #if targetEnvironment(simulator)
        let key = try create(mac, enclave: true) ?? create(mac, enclave: false)
        #else
        let key = try create(mac, enclave: true)
        #endif
        guard let key, let open = SecKeyCopyPublicKey(key), let point = SecKeyCopyExternalRepresentation(open, nil) else {
            throw Failure(what: "This iPhone could not make a key.")
        }
        return point as Data
    }

    private static func create(_ mac: String, enclave: Bool) throws -> SecKey? {
        // Readable after the first unlock, so uploads can go on while the phone is locked. Never backed up or synced.
        guard let access = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
                                                           enclave ? .privateKeyUsage : [], nil) else { return nil }
        var query: [CFString: Any] = [
            kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom, kSecAttrKeySizeInBits: 256,
            kSecPrivateKeyAttrs: [kSecAttrIsPermanent: true, kSecAttrApplicationTag: newTag(mac), kSecAttrAccessControl: access] as [CFString: Any],
        ]
        if enclave { query[kSecAttrTokenID] = kSecAttrTokenIDSecureEnclave }
        return SecKeyCreateRandomKey(query as CFDictionary, nil)
    }

    static func store(certificate der: Data, for mac: String) throws {
        guard let certificate = SecCertificateCreateWithData(nil, der as CFData) else { throw Failure(what: "The Mac sent a bad certificate.") }
        forget(mac)
        let moved = SecItemUpdate([kSecClass: kSecClassKey, kSecAttrApplicationTag: newTag(mac)] as CFDictionary,
                                  [kSecAttrApplicationTag: tag(mac)] as CFDictionary)
        guard moved == errSecSuccess else { throw Failure(what: "This iPhone could not save the pairing.", status: moved) }
        let status = SecItemAdd([
            kSecClass: kSecClassCertificate, kSecValueRef: certificate, kSecAttrLabel: label(mac),
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ] as CFDictionary, nil)
        guard status == errSecSuccess || status == errSecDuplicateItem else { throw Failure(what: "This iPhone could not save the pairing.", status: status) }
    }

    /// The key and its certificate together, as TLS wants them.
    static func identity(for mac: String) -> SecIdentity? {
        var found: CFTypeRef?
        let status = SecItemCopyMatching([
            kSecClass: kSecClassIdentity, kSecAttrLabel: label(mac), kSecReturnRef: true,
        ] as CFDictionary, &found)
        guard status == errSecSuccess, let found, CFGetTypeID(found) == SecIdentityGetTypeID() else { return nil }
        return (found as! SecIdentity)
    }

    static func forget(_ mac: String) {
        SecItemDelete([kSecClass: kSecClassKey, kSecAttrApplicationTag: tag(mac)] as CFDictionary)
        SecItemDelete([kSecClass: kSecClassCertificate, kSecAttrLabel: label(mac)] as CFDictionary)
    }
}

/// The only Mac this phone trusts is the one whose certificate it saw in the pairing code.
nonisolated struct Pin: Equatable, Codable {
    var fingerprint: Data

    func matches(_ trust: SecTrust) -> Bool {
        guard let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate], let leaf = chain.first else { return false }
        return Data(SHA256.hash(data: SecCertificateCopyData(leaf) as Data)) == fingerprint
    }
}
