@testable import CubbySync
import Foundation
import Network
import Testing

@Suite("NWPeerDiscoveryAdapter Endpoint Extraction")
struct NWPeerDiscoveryAdapterTests {
    @Test func `strips interface scope suffix from resolved Bonjour IPv4 endpoints`() throws {
        let scopedWiFi = try #require(IPv4Address("192.168.2.121%en0"))
        let port = try #require(NWEndpoint.Port(rawValue: 57640))
        let endpoint = NWEndpoint.hostPort(host: .ipv4(scopedWiFi), port: port)

        let extracted = try #require(
            NWPeerDiscoveryAdapter.extractRoutableHostAndPort(from: endpoint)
        )
        #expect(extracted.0 == "192.168.2.121")
        #expect(extracted.1 == 57640)
    }

    @Test func `strips interface scope suffix from loopback IPv4 endpoints`() throws {
        let scopedLoopback = try #require(IPv4Address("127.0.0.1%lo0"))
        let port = try #require(NWEndpoint.Port(rawValue: 57640))
        let endpoint = NWEndpoint.hostPort(host: .ipv4(scopedLoopback), port: port)

        let extracted = try #require(
            NWPeerDiscoveryAdapter.extractRoutableHostAndPort(from: endpoint)
        )
        #expect(extracted.0 == "127.0.0.1")
        #expect(extracted.1 == 57640)
    }

    @Test func `rejects link-local IPv6 and strips scope suffix from routable IPv6`() throws {
        let port = try #require(NWEndpoint.Port(rawValue: 57640))

        let linkLocal = try #require(IPv6Address("fe80::1%en0"))
        #expect(
            NWPeerDiscoveryAdapter.extractRoutableHostAndPort(
                from: .hostPort(host: .ipv6(linkLocal), port: port)
            ) == nil
        )

        let ula = try #require(IPv6Address("fd00::42%en0"))
        let extracted = try #require(
            NWPeerDiscoveryAdapter.extractRoutableHostAndPort(
                from: .hostPort(host: .ipv6(ula), port: port)
            )
        )
        #expect(extracted.0 == "fd00::42")
        #expect(extracted.1 == 57640)
    }

    @Test func `preserves plain IPv4 and hostname endpoints`() throws {
        let port = try #require(NWEndpoint.Port(rawValue: 44123))

        let plainIPv4 = try #require(IPv4Address("100.64.0.9"))
        let v4 = try #require(
            NWPeerDiscoveryAdapter.extractRoutableHostAndPort(
                from: .hostPort(host: .ipv4(plainIPv4), port: port)
            )
        )
        #expect(v4.0 == "100.64.0.9")
        #expect(v4.1 == 44123)

        let named = try #require(
            NWPeerDiscoveryAdapter.extractRoutableHostAndPort(
                from: .hostPort(host: .name("scotts-laptop.local", nil), port: port)
            )
        )
        #expect(named.0 == "scotts-laptop.local")
        #expect(named.1 == 44123)
    }
}
