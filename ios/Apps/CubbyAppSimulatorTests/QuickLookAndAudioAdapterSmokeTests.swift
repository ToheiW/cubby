import AVFoundation
import CubbyAppCore
import CubbyClient
import Foundation
import QuickLook
import Testing
import UIKit

@Suite("Simulator Real Quick Look & AVAudioSession Smoke Tests")
struct QuickLookAndAudioAdapterSmokeTests {
    @Test func `real Quick Look URL staging from private Application Support preserves all file extensions and rejects escapes`() throws {
        let tempBase = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-sim-ql-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: tempBase) }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempBase)
        let vaultDir = try storage.prepareVaultDirectorySync()
        let assetsDir = vaultDir.appendingPathComponent("assets", isDirectory: true)

        let fixtures: [(filename: String, data: Data, expectQLCanPreview: Bool)] = [
            ("worksheet.pdf", Data("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n".utf8), true),
            ("lesson-plan.docx", Data([0x50, 0x4B, 0x03, 0x04, 0x14, 0x00]), false),
            ("circle-slides.pptx", Data([0x50, 0x4B, 0x03, 0x04, 0x14, 0x00]), false),
            ("prep-roster.xlsx", Data([0x50, 0x4B, 0x03, 0x04, 0x14, 0x00]), false),
            ("flashcard.png", Self.makeOnePixelPNG(), true),
        ]

        let previewStore = QuickLookPreviewStore()

        for fixture in fixtures {
            let fileURL = assetsDir.appendingPathComponent(fixture.filename)
            try fixture.data.write(to: fileURL)

            let resolvedURL = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: fileURL.path,
                vaultURL: vaultDir,
                expectedFilename: fixture.filename
            )
            let expectedExt = (fixture.filename as NSString).pathExtension
            #expect(resolvedURL.pathExtension == expectedExt)
            #expect(FileManager.default.isReadableFile(atPath: resolvedURL.path))

            if fixture.expectQLCanPreview {
                #expect(QLPreviewController.canPreview(resolvedURL as NSURL))
            }

            let didPresent = previewStore.present(
                localFilePath: fileURL.path,
                title: fixture.filename,
                vaultURL: vaultDir,
                expectedFilename: fixture.filename
            )
            #expect(didPresent)
            #expect(previewStore.activePreviewURL == resolvedURL)
            previewStore.dismiss()
        }

        // Escape outside private Vault must fail closed.
        let outsideFile = tempBase.appendingPathComponent("outside.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: outsideFile)
        #expect(throws: QuickLookPreviewError.self) {
            _ = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: outsideFile.path,
                vaultURL: vaultDir
            )
        }
    }

    @Test func `real AVAudioPlaybackAdapter configures playback session and auto-pauses on interruption and Bluetooth route disconnect`() async throws {
        let tempBase = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-sim-audio-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: tempBase) }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempBase)
        let vaultDir = try storage.prepareVaultDirectorySync()
        let audioURL = vaultDir
            .appendingPathComponent("assets", isDirectory: true)
            .appendingPathComponent("morning-song.wav")
        try Self.makeSineWaveWAV(durationSeconds: 3.0).write(to: audioURL)

        let adapter = AVAudioPlaybackAdapter()
        let store = AudioPlayerStore(adapter: adapter)
        defer {
            store.stop()
            store.stopObserving()
        }

        store.play(
            assetId: "sim-audio-1",
            title: "Morning Greeting Song",
            localFilePath: audioURL.path,
            vaultURL: vaultDir
        )

        #expect(store.isPlaying)
        #expect(AVAudioSession.sharedInstance().category == .playback)

        // Post real AVAudioSession interruption (.began) notification -> must auto-pause cleanly.
        NotificationCenter.default.post(
            name: AVAudioSession.interruptionNotification,
            object: AVAudioSession.sharedInstance(),
            userInfo: [
                AVAudioSessionInterruptionTypeKey: AVAudioSession.InterruptionType.began.rawValue,
            ]
        )

        let pausedForInterruption = await Self.waitUntil {
            if case .paused(_, _, _, .interruption) = store.state { return true }
            return false
        }
        #expect(pausedForInterruption)
        #expect(!store.isPlaying)

        // Resume playback, then post real route-change (.oldDeviceUnavailable) -> must auto-pause.
        store.resume()
        #expect(store.isPlaying)

        NotificationCenter.default.post(
            name: AVAudioSession.routeChangeNotification,
            object: AVAudioSession.sharedInstance(),
            userInfo: [
                AVAudioSessionRouteChangeReasonKey: AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue,
            ]
        )

        let pausedForRouteChange = await Self.waitUntil {
            if case .paused(_, _, _, .routeChange) = store.state { return true }
            return false
        }
        #expect(pausedForRouteChange)
        #expect(!store.isPlaying)

        store.stop()
        #expect(store.state == .idle)
    }

    private static func waitUntil(
        timeout: Duration = .seconds(3),
        condition: @MainActor () -> Bool
    ) async -> Bool {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        while clock.now < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    private static func makeOnePixelPNG() -> Data {
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 2))
        return renderer.pngData { context in
            UIColor.systemGreen.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 2, height: 2))
        }
    }

    /// Generates a valid 16-bit mono PCM WAV file (44.1 kHz) so `AVAudioPlayer` plays real audio
    /// inside iOS Simulator without external fixtures.
    private static func makeSineWaveWAV(durationSeconds: Double) -> Data {
        let sampleRate: UInt32 = 16_000
        let channels: UInt16 = 1
        let bitsPerSample: UInt16 = 16
        let sampleCount = Int(Double(sampleRate) * durationSeconds)
        let dataSize = UInt32(sampleCount * Int(channels) * Int(bitsPerSample / 8))
        let byteRate = sampleRate * UInt32(channels) * UInt32(bitsPerSample / 8)
        let blockAlign = channels * (bitsPerSample / 8)
        let riffChunkSize: UInt32 = 36 + dataSize

        var data = Data()
        data.reserveCapacity(44 + Int(dataSize))
        data.append(contentsOf: "RIFF".utf8)
        data.append(contentsOf: withUnsafeBytes(of: riffChunkSize.littleEndian, Array.init))
        data.append(contentsOf: "WAVE".utf8)
        data.append(contentsOf: "fmt ".utf8)
        data.append(contentsOf: withUnsafeBytes(of: UInt32(16).littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: UInt16(1).littleEndian, Array.init)) // PCM
        data.append(contentsOf: withUnsafeBytes(of: channels.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: sampleRate.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: byteRate.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: blockAlign.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: bitsPerSample.littleEndian, Array.init))
        data.append(contentsOf: "data".utf8)
        data.append(contentsOf: withUnsafeBytes(of: dataSize.littleEndian, Array.init))

        // Quiet 440 Hz tone
        for index in 0 ..< sampleCount {
            let phase = (2.0 * Double.pi * 440.0 * Double(index)) / Double(sampleRate)
            let sample = Int16(sin(phase) * 1200.0)
            data.append(contentsOf: withUnsafeBytes(of: sample.littleEndian, Array.init))
        }
        return data
    }
}
