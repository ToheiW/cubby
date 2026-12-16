import CubbyClient
import SwiftUI

/// Native iOS Settings sheet exposing MacBook pairing/sync status, school Wi-Fi live QR reconnect,
/// default-off *"Auto-sync when Mac is nearby"* toggle, *"Unpair & Switch Vault"* confirmation
/// flow, and optional Gemini API key management (`ADR-0015`, `ADR-0016`, Ticket 08).
public struct SyncSettingsSheetView<AdditionalSections: View>: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable public var store: SyncStore
    private let additionalSections: AdditionalSections

    @State private var activeQRMode: QRPairingSheetMode?
    @State private var geminiKeyInput = ""
    @State private var geminiStatusMessage: String?
    @State private var unpairErrorMessage: String?

    public init(
        store: SyncStore,
        @ViewBuilder additionalSections: () -> AdditionalSections
    ) {
        self.store = store
        self.additionalSections = additionalSections()
    }

    public var body: some View {
        NavigationStack {
            Form {
                macBookSyncSection
                autoSyncSection
                additionalSections
                geminiSection
                if store.isPaired {
                    vaultSwitchSection
                }
            }
            .navigationTitle("Settings")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .sheet(item: qrSheetBinding) { sheetItem in
                QRPairingSheetView(store: store, mode: sheetItem.mode)
            }
            .confirmationDialog(
                unpairDialogTitle,
                isPresented: unpairDialogPresentedBinding,
                titleVisibility: .visible
            ) {
                Button("Unpair & Reset Local Vault", role: .destructive) {
                    Task {
                        do {
                            try await store.confirmUnpairAndSwitchVault()
                        } catch {
                            unpairErrorMessage = error.localizedDescription
                        }
                    }
                }
                Button("Cancel", role: .cancel) {
                    store.cancelUnpairRequest()
                }
            } message: {
                Text(unpairDialogMessage)
            }
            .task {
                await store.refreshLocalState()
            }
        }
        .tint(CubbySyncTheme.emerald)
    }

    @ViewBuilder
    private var macBookSyncSection: some View {
        Section("MacBook Sync") {
            if let creds = store.pairedCredentials {
                HStack {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Circle()
                                .fill(store.isPairedMacNearby ? CubbySyncTheme.emerald : Color.secondary.opacity(0.4))
                                .frame(width: 8, height: 8)
                            Text(creds.peerName)
                                .font(.body.weight(.medium))
                        }
                        if let lastSyncedAt = store.lastSyncedAt {
                            Text("Last synced \(lastSyncedAt.formatted(.relative(presentation: .named)))")
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        } else {
                            Text("Paired · Waiting for first sync")
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    if store.pendingUnsyncedEditCount > 0 {
                        Text("Changes to sync")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.secondary)
                    } else {
                        Text("Up to date")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.secondary)
                    }
                }

                if case .syncing(let progress) = store.state {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(progress.filesLabel)
                            .font(.subheadline.weight(.medium))
                        if let fraction = progress.fractionCompleted {
                            ProgressView(value: fraction)
                                .tint(CubbySyncTheme.emerald)
                        } else {
                            ProgressView()
                                .tint(CubbySyncTheme.emerald)
                        }
                    }
                    .padding(.vertical, 4)

                    Button("Cancel Sync", role: .cancel) {
                        store.cancelActiveSync()
                    }
                } else {
                    Button {
                        Task { await store.syncNow() }
                    } label: {
                        Label("Sync Now", systemImage: "arrow.triangle.2.circlepath")
                            .frame(minHeight: 44, alignment: .leading)
                    }
                    .disabled(store.state.isActiveTransfer)
                }

                Button {
                    activeQRMode = .schoolWiFiReconnect
                } label: {
                    Label("School Wi-Fi Live QR Reconnect", systemImage: "qrcode")
                        .frame(minHeight: 44, alignment: .leading)
                }
            } else {
                Text("Not paired with a MacBook yet. Pair over local Wi-Fi to mirror your Cubby Vault directly with zero cloud storage.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)

                Button {
                    activeQRMode = .initialPairing
                } label: {
                    Label("Pair with MacBook QR Code", systemImage: "qrcode.viewfinder")
                        .frame(minHeight: 44, alignment: .leading)
                }
            }

            if let guidance = store.discoveryGuidance {
                VStack(alignment: .leading, spacing: 4) {
                    Text(guidance.title)
                        .font(.footnote.weight(.semibold))
                    Text(guidance.message)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 2)
            } else if case .failed(let failure) = store.state {
                VStack(alignment: .leading, spacing: 4) {
                    Label(failure.message, systemImage: "exclamationmark.triangle.fill")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.orange)
                    if let recoveryHint = failure.recoveryHint, !recoveryHint.isEmpty {
                        Text(recoveryHint)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(.vertical, 2)
            }

            if let banner = store.oversizedInboxBanner {
                OversizedInboxWarningBannerView(banner: banner) {
                    store.dismissOversizedInboxBanner()
                }
            }
        }
    }

    @ViewBuilder
    private var autoSyncSection: some View {
        Section {
            Toggle("Auto-sync when Mac is nearby", isOn: $store.autoSyncWhenNearby)
                .frame(minHeight: 44)
        } footer: {
            Text("Off by default. When enabled, Cubby syncs automatically once your paired MacBook is discovered on the same Wi-Fi.")
        }
    }

    @ViewBuilder
    private var geminiSection: some View {
        Section {
            HStack {
                Text("API Key Status")
                Spacer()
                Text(store.isGeminiAPIKeyConfigured ? "Saved in Keychain" : "Not Set")
                    .foregroundStyle(store.isGeminiAPIKeyConfigured ? CubbySyncTheme.emerald : .secondary)
            }

            SecureField("Paste Gemini API key", text: $geminiKeyInput)
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .autocorrectionDisabled()

            Button("Save Gemini API Key") {
                do {
                    try store.saveGeminiAPIKey(geminiKeyInput)
                    geminiKeyInput = ""
                    geminiStatusMessage = "Saved securely in device Keychain."
                } catch {
                    geminiStatusMessage = error.localizedDescription
                }
            }
            .disabled(geminiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

            if store.isGeminiAPIKeyConfigured {
                Button("Remove Gemini API Key", role: .destructive) {
                    do {
                        try store.clearGeminiAPIKey()
                        geminiStatusMessage = "Removed Gemini API key from Keychain."
                    } catch {
                        geminiStatusMessage = error.localizedDescription
                    }
                }
            }

            if let geminiStatusMessage {
                Text(geminiStatusMessage)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        } header: {
            Text("Gemini Co-Planner (Optional)")
        } footer: {
            Text("Stored only in this iPhone's Keychain (never synced to MacBook). Optional — Timetable, Library, and Calendar work completely offline without a key.")
        }
    }

    @ViewBuilder
    private var vaultSwitchSection: some View {
        Section {
            Button(role: .destructive) {
                Task {
                    await store.requestUnpairAndSwitchVault()
                }
            } label: {
                Label("Unpair & Switch Vault", systemImage: "rectangle.portrait.and.arrow.right")
                    .frame(minHeight: 44, alignment: .leading)
            }
            .disabled(store.unpairState == .unpairing)

            if let unpairErrorMessage {
                Text(unpairErrorMessage)
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        } footer: {
            Text("Cubby pairs one Vault at a time. Unpairing removes MacBook sync credentials from Keychain and resets local iPhone Vault storage so a new Vault bootstraps cleanly.")
        }
    }

    private var unpairDialogTitle: String {
        if case .awaitingConfirmation(let count) = store.unpairState, count > 0 {
            return "Discard Unsynced Changes?"
        }
        return "Unpair & Switch Vault?"
    }

    private var unpairDialogMessage: String {
        if case .awaitingConfirmation(let count) = store.unpairState, count > 0 {
            return "You have local changes that have not synced to your MacBook yet. Resetting local Vault storage will permanently discard them on this iPhone."
        }
        return "This removes paired MacBook credentials and resets local iPhone Vault storage."
    }

    private var unpairDialogPresentedBinding: Binding<Bool> {
        Binding(
            get: {
                if case .awaitingConfirmation = store.unpairState {
                    return true
                }
                return false
            },
            set: { isPresented in
                if !isPresented {
                    store.cancelUnpairRequest()
                }
            }
        )
    }

    private var qrSheetBinding: Binding<QRSheetItem?> {
        Binding(
            get: { activeQRMode.map(QRSheetItem.init) },
            set: { activeQRMode = $0?.mode }
        )
    }
}

public extension SyncSettingsSheetView where AdditionalSections == EmptyView {
    init(store: SyncStore) {
        self.init(store: store) { EmptyView() }
    }
}

private struct QRSheetItem: Identifiable {
    let mode: QRPairingSheetMode
    var id: String {
        switch mode {
        case .initialPairing: return "initialPairing"
        case .schoolWiFiReconnect: return "schoolWiFiReconnect"
        }
    }
}
