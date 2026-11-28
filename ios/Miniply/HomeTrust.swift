import CryptoKit
import Foundation
import Security

/// The server at home presents a certificate of its own. It is trusted by its
/// fingerprint only, which the app learned over the usual trusted connection.
enum HomeTrust {
    private static let lock = NSLock()
    private static let key = "mediaserver.homePins"
    /// "host:port" -> SHA-256 of the certificate; kept for downloads that resume
    /// while the app was closed.
    nonisolated(unsafe) private static var pins: [String: String] = UserDefaults.standard.dictionary(forKey: key) as? [String: String] ?? [:]

    private static func address(_ host: String, _ port: Int) -> String { "\(host):\(port)" }

    static func pin(_ url: URL, fingerprint: String) {
        guard let host = url.host else { return }
        let entry = address(host, url.port ?? 443)
        lock.lock(); defer { lock.unlock() }
        guard pins[entry] != fingerprint.lowercased() else { return }
        pins[entry] = fingerprint.lowercased()
        UserDefaults.standard.set(pins, forKey: key)
    }

    static func fingerprint(of trust: SecTrust) -> String? {
        guard let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate], let leaf = chain.first else { return nil }
        return SHA256.hash(data: SecCertificateCopyData(leaf) as Data).map { String(format: "%02x", $0) }.joined()
    }

    /// The answer to a server-trust challenge for a pinned address; nil for any
    /// other address, which keeps the system's normal certificate checks.
    static func decide(_ challenge: URLAuthenticationChallenge) -> (URLSession.AuthChallengeDisposition, URLCredential?)? {
        let space = challenge.protectionSpace
        guard space.authenticationMethod == NSURLAuthenticationMethodServerTrust, let trust = space.serverTrust else { return nil }
        lock.lock(); let wanted = pins[address(space.host, space.port)]; lock.unlock()
        guard let wanted else { return nil }
        return fingerprint(of: trust) == wanted ? (.useCredential, URLCredential(trust: trust)) : (.cancelAuthenticationChallenge, nil)
    }
}
