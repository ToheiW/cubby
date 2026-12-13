import CubbyClient
import Foundation
import os
import SwiftUI

#if canImport(AVFoundation) && canImport(UIKit)
@preconcurrency import AVFoundation
import UIKit
#endif

public enum QRPairingSheetMode: Equatable, Sendable {
    case initialPairing
    case schoolWiFiReconnect
}

/// Sheet for first-time MacBook QR pairing + initial bootstrap AND school Wi-Fi live QR
/// direct-IP reconnect when Bonjour multicast is blocked (`ADR-0015`, `ADR-0016`, Ticket 08).
public struct QRPairingSheetView: View {
    @Environment(\.dismiss) private var dismiss
    public let store: SyncStore
    public let mode: QRPairingSheetMode

    @State private var rawQRText = ""
    @State private var showManualEntry = false
    @State private var localErrorMessage: String?
    @State private var rescanToken = 0

    public init(store: SyncStore, mode: QRPairingSheetMode = .initialPairing) {
        self.store = store
        self.mode = mode
    }

    public var body: some View {
        NavigationStack {
            Form {
                if store.state.isActiveTransfer {
                    transferProgressSection
                } else {
                    scannerSection
                    manualPasteSection
                }

                if let errorText = resolvedErrorMessage {
                    Section {
                        Label(errorText, systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote)
                            .foregroundStyle(.orange)
                        Button("Scan Again") {
                            localErrorMessage = nil
                            rescanToken += 1
                        }
                        .frame(minHeight: 44, alignment: .leading)
                    }
                }
            }
            .navigationTitle(mode == .initialPairing ? "Pair with MacBook" : "School Wi-Fi Reconnect")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(store.state.isActiveTransfer ? "Cancel Sync" : "Close") {
                        if store.state.isActiveTransfer {
                            store.cancelActiveSync()
                        } else {
                            dismiss()
                        }
                    }
                }
            }
        }
        .tint(CubbySyncTheme.emerald)
    }

    @ViewBuilder
    private var transferProgressSection: some View {
        Section {
            VStack(alignment: .leading, spacing: 12) {
                switch store.state {
                case .connecting(let peerName):
                    HStack(spacing: 10) {
                        ProgressView()
                            .tint(CubbySyncTheme.emerald)
                        Text("Connecting to \(peerName)...")
                            .font(.headline)
                    }
                case .syncing(let progress):
                    Text(progress.filesLabel)
                        .font(.headline)
                    if let fraction = progress.fractionCompleted {
                        ProgressView(value: fraction)
                            .tint(CubbySyncTheme.emerald)
                    } else {
                        ProgressView()
                            .tint(CubbySyncTheme.emerald)
                    }
                    if let item = progress.currentItem, !item.isEmpty {
                        Text(item)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                default:
                    EmptyView()
                }
            }
            .padding(.vertical, 6)
        } footer: {
            Text("Keep Cubby open while transferring over local Wi-Fi. If backgrounded, transfers pause safely and resume on return.")
        }
    }

    @ViewBuilder
    private var scannerSection: some View {
        Section {
            #if canImport(AVFoundation) && canImport(UIKit)
            let cameraStatus = AVCaptureDevice.authorizationStatus(for: .video)
            if cameraStatus == .denied || cameraStatus == .restricted {
                VStack(spacing: 8) {
                    Image(systemName: "camera.fill")
                        .font(.title2)
                        .foregroundStyle(.secondary)
                    Text("Camera access is disabled in iOS Settings. Allow Camera access for Cubby, or paste the MacBook QR JSON below.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 16)
            } else {
                QRCodeCameraScannerView(rescanToken: rescanToken) { scanned in
                    handleScannedOrPastedPayload(scanned)
                }
                .frame(height: 220)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .listRowInsets(EdgeInsets(top: 8, leading: 12, bottom: 8, trailing: 12))
            }
            #else
            VStack(spacing: 8) {
                Image(systemName: "qrcode.viewfinder")
                    .font(.largeTitle)
                    .foregroundStyle(CubbySyncTheme.emerald)
                Text("Camera QR scanning is available on iPhone. Paste the MacBook QR JSON below.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 16)
            #endif
        } header: {
            Text("Scan MacBook QR Code")
        } footer: {
            if mode == .initialPairing {
                Text("Open Cubby on your MacBook -> Settings -> iPhone Sync to display a single-use pairing QR code.")
            } else {
                Text("On restricted school Wi-Fi where automatic discovery is blocked, scan your MacBook's live QR code to connect directly over LAN or Tailscale IP.")
            }
        }
    }

    @ViewBuilder
    private var manualPasteSection: some View {
        Section {
            DisclosureGroup("Paste QR Payload Manually", isExpanded: $showManualEntry) {
                TextField("Paste MacBook Cubby QR JSON", text: $rawQRText, axis: .vertical)
                    .lineLimit(3...6)
                    .font(.footnote.monospaced())
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    #endif
                    .autocorrectionDisabled()

                Button {
                    handleScannedOrPastedPayload(rawQRText)
                } label: {
                    Text(mode == .initialPairing ? "Pair & Download Vault" : "Connect & Sync Now")
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .disabled(rawQRText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
    }

    private var resolvedErrorMessage: String? {
        if let localErrorMessage {
            return localErrorMessage
        }
        if case .failed(let failure) = store.state {
            return failure.recoveryHint ?? failure.message
        }
        return nil
    }

    private func handleScannedOrPastedPayload(_ raw: String) {
        localErrorMessage = nil
        do {
            let payload = try SyncQRPayload.parse(from: raw)
            Task {
                do {
                    switch mode {
                    case .initialPairing:
                        try await store.pairAndBootstrap(using: payload)
                    case .schoolWiFiReconnect:
                        try await store.reconnectAndSync(using: payload)
                    }
                    dismiss()
                } catch {
                    localErrorMessage = error.localizedDescription
                    rescanToken += 1
                }
            }
        } catch {
            localErrorMessage = error.localizedDescription
            rescanToken += 1
        }
    }
}

#if canImport(AVFoundation) && canImport(UIKit)
private struct QRCodeCameraScannerView: UIViewControllerRepresentable {
    let rescanToken: Int
    let onCodeScanned: (String) -> Void

    func makeUIViewController(context: Context) -> QRCodeScannerViewController {
        QRCodeScannerViewController(rescanToken: rescanToken, onCodeScanned: onCodeScanned)
    }

    func updateUIViewController(_ uiViewController: QRCodeScannerViewController, context: Context) {
        uiViewController.restartScanningIfNeeded(rescanToken: rescanToken)
    }
}

private final class QRCodeScannerViewController: UIViewController {
    private let onCodeScanned: (String) -> Void
    private let session = AVCaptureSession()
    private let sessionQueue = DispatchQueue(label: "com.cubby.lessonvault.qr-camera")
    private let delegateProxy: QRMetadataDelegateProxy
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private var lastRescanToken: Int
    private var isConfigured = false
    private let hasDecoded = OSAllocatedUnfairLock(initialState: false)

    init(rescanToken: Int, onCodeScanned: @escaping (String) -> Void) {
        self.lastRescanToken = rescanToken
        self.onCodeScanned = onCodeScanned
        self.delegateProxy = QRMetadataDelegateProxy()
        super.init(nibName: nil, bundle: nil)
    }

    func restartScanningIfNeeded(rescanToken: Int) {
        guard rescanToken != lastRescanToken else { return }
        lastRescanToken = rescanToken
        hasDecoded.withLock { $0 = false }
        guard isConfigured else { return }
        let captureSession = session
        sessionQueue.async {
            if !captureSession.isRunning {
                captureSession.startRunning()
            }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is unavailable")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .secondarySystemGroupedBackground

        delegateProxy.onPayload = { [weak self] payload in
            guard let self else { return }
            let shouldDeliver = self.hasDecoded.withLock { decoded -> Bool in
                guard !decoded else { return false }
                decoded = true
                return true
            }
            guard shouldDeliver else { return }
            Task { @MainActor [weak self] in
                self?.stopSession()
                self?.onCodeScanned(payload)
            }
        }

        configureCaptureSession()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        stopSession()
    }

    private func configureCaptureSession() {
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input)
        else {
            CubbyLog.sync.info("Camera capture unavailable; falling back to manual QR paste")
            return
        }

        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else { return }

        session.addInput(input)
        session.addOutput(output)
        output.setMetadataObjectsDelegate(delegateProxy, queue: sessionQueue)
        if output.availableMetadataObjectTypes.contains(.qr) {
            output.metadataObjectTypes = [.qr]
        }

        let layer = AVCaptureVideoPreviewLayer(session: session)
        layer.videoGravity = .resizeAspectFill
        layer.frame = view.bounds
        view.layer.addSublayer(layer)
        previewLayer = layer
        isConfigured = true

        let captureSession = session
        sessionQueue.async {
            captureSession.startRunning()
        }
    }

    private func stopSession() {
        let captureSession = session
        sessionQueue.async {
            if captureSession.isRunning {
                captureSession.stopRunning()
            }
        }
    }
}

private nonisolated final class QRMetadataDelegateProxy: NSObject,
    AVCaptureMetadataOutputObjectsDelegate,
    Sendable
{
    private let handlerLock = OSAllocatedUnfairLock<(@Sendable (String) -> Void)?>(initialState: nil)

    var onPayload: (@Sendable (String) -> Void)? {
        get { handlerLock.withLock { $0 } }
        set { handlerLock.withLock { $0 = newValue } }
    }

    func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        guard let readable = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let stringValue = readable.stringValue,
              !stringValue.isEmpty
        else {
            return
        }
        onPayload?(stringValue)
    }
}
#endif
