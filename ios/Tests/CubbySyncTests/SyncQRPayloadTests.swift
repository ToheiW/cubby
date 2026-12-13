import CubbySync
import Foundation
import Testing

@Suite("SyncQRPayload Parsing & Validation")
struct SyncQRPayloadTests {
    @Test func `parses full MacBook QR payload with LAN and Tailscale fallback hosts`() throws {
        let json = """
        {
          "version": 1,
          "host": "192.168.1.42",
          "port": 44123,
          "vaultId": "vault-abc-123",
          "certFingerprint": "sha256:0123456789abcdef",
          "pairingCode": "738-914",
          "fallbackHosts": ["100.64.12.8", "192.168.1.42"],
          "expiresAt": "2099-01-01T00:00:00Z"
        }
        """

        let payload = try SyncQRPayload.parse(from: json)
        #expect(payload.host == "192.168.1.42")
        #expect(payload.port == 44123)
        #expect(payload.vaultId == "vault-abc-123")
        #expect(payload.certFingerprint == "sha256:0123456789abcdef")
        #expect(payload.pairingCode == "738-914")
        #expect(payload.candidateHosts == ["192.168.1.42", "100.64.12.8"])
        #expect(!payload.isExpired())
    }

    @Test func `parses minimal QR payload without optional version or fallbackHosts`() throws {
        let json = """
        {
          "host": "100.88.77.66",
          "port": 51234,
          "vaultId": "vault-min",
          "certFingerprint": "sha256:fedcba9876543210",
          "pairingCode": "111-222"
        }
        """

        let payload = try SyncQRPayload.parse(from: json)
        #expect(payload.candidateHosts == ["100.88.77.66"])
        #expect(!payload.isExpired())
    }

    @Test func `detects expired QR payload timestamp`() throws {
        let json = """
        {
          "host": "192.168.1.42",
          "port": 44123,
          "vaultId": "vault-old",
          "certFingerprint": "sha256:abc",
          "pairingCode": "000-000",
          "expiresAt": "2020-01-01T00:00:00Z"
        }
        """

        let payload = try SyncQRPayload.parse(from: json)
        #expect(payload.isExpired())
    }

    @Test(arguments: [
        "not json at all",
        "{}",
        #"{"host":"","port":44123,"vaultId":"v","certFingerprint":"f","pairingCode":"c"}"#,
        #"{"host":"192.168.1.1/bad","port":44123,"vaultId":"v","certFingerprint":"f","pairingCode":"c"}"#,
        #"{"host":"192.168.1.1","port":0,"vaultId":"v","certFingerprint":"f","pairingCode":"c"}"#,
        #"{"host":"192.168.1.1","port":44123,"vaultId":"","certFingerprint":"f","pairingCode":"c"}"#,
        #"{"host":"192.168.1.1","port":44123,"vaultId":"v","certFingerprint":"","pairingCode":"c"}"#,
        #"{"host":"192.168.1.1","port":44123,"vaultId":"v","certFingerprint":"f","pairingCode":""}"#,
    ])
    func `rejects malformed or incomplete QR payloads`(raw: String) {
        #expect(throws: SyncQRPayloadError.self) {
            _ = try SyncQRPayload.parse(from: raw)
        }
    }
}
