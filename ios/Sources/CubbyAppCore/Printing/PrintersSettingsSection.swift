import CubbyClient
import Foundation
import Observation
import SwiftUI

/// `@Observable` `@MainActor` store backing the read-only **Printers** section inside Settings.
@Observable
public final class PrintersSettingsStore {
    public private(set) var printers: [ProvisionedPrinter] = []
    public private(set) var isLoading = false
    public private(set) var loadError: String?
    public private(set) var testingPrinterIds: Set<String> = []
    public private(set) var liveStatusByPrinterId: [String: MobilePrinterStatus] = [:]

    private var port: any MobilePrintPort

    public init(port: any MobilePrintPort) {
        self.port = port
    }

    public func attachPort(_ newPort: any MobilePrintPort) {
        self.port = newPort
    }

    public func load() async {
        isLoading = true
        loadError = nil
        do {
            printers = try await port.listProvisionedPrinters()
        } catch {
            loadError = error.localizedDescription
        }
        isLoading = false
    }

    public func testConnection(for printer: ProvisionedPrinter) async {
        guard !testingPrinterIds.contains(printer.id) else { return }
        testingPrinterIds.insert(printer.id)
        let status = await port.queryPrinterStatus(printerId: printer.id)
        liveStatusByPrinterId[printer.id] = status
        testingPrinterIds.remove(printer.id)
    }
}

/// Read-only **Printers** section embedded in `SyncSettingsSheetView`, showing Mac-provisioned
/// printers, Default Emerald pill, Keychain auth status, safety caps, and a live IPP
/// **Test Connection** button.
public struct PrintersSettingsSection: View {
    @Bindable public var store: PrintersSettingsStore

    public init(store: PrintersSettingsStore) {
        self.store = store
    }

    public var body: some View {
        Section {
            if store.isLoading && store.printers.isEmpty {
                HStack(spacing: 10) {
                    ProgressView()
                    Text("Loading provisioned printers…")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                .frame(minHeight: 44)
            } else if store.printers.isEmpty {
                Text("No school printers provisioned yet. Configure your copier on your MacBook and sync over local Wi-Fi.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(store.printers) { printer in
                    printerRow(printer)
                }
            }

            if let error = store.loadError {
                Text(error)
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        } header: {
            Text("Printers")
        } footer: {
            Text("Printers, authentication presets, and safety caps are managed on your MacBook and synced securely into this iPhone's Keychain.")
        }
        .task {
            await store.load()
        }
    }

    private func printerRow(_ printer: ProvisionedPrinter) -> some View {
        let isTesting = store.testingPrinterIds.contains(printer.id)
        let liveStatus = store.liveStatusByPrinterId[printer.id]

        return VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .center, spacing: 8) {
                Text(printer.name)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.primary)
                Spacer(minLength: 6)
                if printer.isDefault {
                    Text("Default")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(CubbyTheme.emerald)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(CubbyTheme.emerald.opacity(0.14), in: Capsule())
                }
            }

            authBadge(for: printer.authStatus)

            Text("Caps: max \(printer.maxCopiesPerItem) copies/item · max \(printer.maxTotalSheetsPerBatch) sheets/batch")
                .font(.caption)
                .monospacedDigit()
                .foregroundStyle(.secondary)

            if let liveStatus {
                liveStatusSummary(liveStatus)
            }

            if printer.supportsIppStatus {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    Task { await store.testConnection(for: printer) }
                } label: {
                    HStack(spacing: 8) {
                        if isTesting {
                            ProgressView()
                        } else {
                            Image(systemName: "network")
                        }
                        Text(isTesting ? "Testing Connection…" : "Test Connection")
                            .font(.subheadline.weight(.medium))
                    }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                }
                .disabled(isTesting)
                .accessibilityIdentifier("cubby.settings.printer.test.\(printer.id)")
            }
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder
    private func authBadge(for status: PrinterAuthStatus) -> some View {
        switch status {
        case .ready:
            Label("Auth Provisioned", systemImage: "checkmark.shield.fill")
                .font(.footnote.weight(.medium))
                .foregroundStyle(CubbyTheme.emerald)
        case .notRequired:
            Label("No Auth Required", systemImage: "checkmark.circle")
                .font(.footnote)
                .foregroundStyle(.secondary)
        case .missingPreset, .incompleteCredentials:
            Label("Auth Missing — Re-sync with Mac", systemImage: "exclamationmark.triangle.fill")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(.orange)
        }
    }

    @ViewBuilder
    private func liveStatusSummary(_ status: MobilePrinterStatus) -> some View {
        if !status.transientBlockMessages.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(status.transientBlockMessages, id: \.self) { message in
                    Label(message, systemImage: "xmark.circle.fill")
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
        } else if !status.warnings.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                Label("Connected · \(status.state.rawValue.capitalized)", systemImage: "checkmark.circle.fill")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(CubbyTheme.emerald)
                ForEach(status.warnings, id: \.self) { warning in
                    Label(warning, systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.orange)
                }
            }
        } else {
            Label("Connected · \(status.state.rawValue.capitalized)", systemImage: "checkmark.circle.fill")
                .font(.caption.weight(.medium))
                .foregroundStyle(CubbyTheme.emerald)
        }
    }
}
