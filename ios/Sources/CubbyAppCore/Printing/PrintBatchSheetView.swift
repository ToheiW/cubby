import CubbyClient
import SwiftUI

/// Shared native iOS **Print Batch** review and submission sheet opened from Timetable Day,
/// Prep Checklist (*Print Remaining*), Lesson Detail, Asset Group, Asset Detail, and Gemini PDF cards.
public struct PrintBatchSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @Bindable public var store: PrintBatchStore
    public let onQuickLook: (_ localFilePath: String?, _ title: String, _ expectedFilename: String?) -> Void

    @State private var isTelemetryExpanded = false
    @State private var isAlreadyReadyExpanded = false
    @State private var expandedRowIds: Set<String> = []

    public init(
        store: PrintBatchStore,
        onQuickLook: @escaping (_ localFilePath: String?, _ title: String, _ expectedFilename: String?) -> Void
    ) {
        self.store = store
        self.onQuickLook = onQuickLook
    }

    public var body: some View {
        NavigationStack {
            Group {
                if case .loading = store.state, store.rows.isEmpty && store.skipped.isEmpty {
                    ProgressView("Preparing Print Batch…")
                        .tint(CubbyTheme.emerald)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(CubbyTheme.groupedBackground)
                } else if let loadError = store.loadError {
                    ContentUnavailableView(
                        "Print Batch Unavailable",
                        systemImage: "printer.fill",
                        description: Text(loadError)
                    )
                    .background(CubbyTheme.groupedBackground)
                } else {
                    batchListContent
                }
            }
            .navigationTitle(store.title)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(store.state.isRunning ? "Stop" : "Cancel") {
                        if store.state.isRunning {
                            store.cancelActiveSubmission()
                        } else {
                            dismiss()
                        }
                    }
                    .accessibilityIdentifier("cubby.printSheet.cancel")
                }

                #if os(iOS)
                ToolbarItem(placement: .topBarTrailing) {
                    refreshTelemetryButton
                }
                #else
                ToolbarItem(placement: .automatic) {
                    refreshTelemetryButton
                }
                #endif
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if store.loadError == nil {
                    stickyActionBar
                }
            }
        }
        .tint(CubbyTheme.emerald)
        .interactiveDismissDisabled(store.state.isRunning)
        .task {
            if store.rows.isEmpty && store.skipped.isEmpty && store.loadError == nil {
                await store.load()
            }
        }
    }

    private var refreshTelemetryButton: some View {
        Button {
            CubbyTheme.triggerLightImpactHaptic()
            Task { await store.refreshPrinterStatus() }
        } label: {
            Group {
                if store.isLoadingPrinterStatus {
                    ProgressView()
                } else {
                    Image(systemName: "arrow.clockwise")
                }
            }
            .frame(minWidth: 44, minHeight: 44)
        }
        .disabled(store.isLoadingPrinterStatus || store.selectedPrinter == nil)
        .accessibilityLabel("Refresh Copier Status")
        .accessibilityIdentifier("cubby.printSheet.refreshIpp")
    }

    // MARK: - Main Grouped List

    private var batchListContent: some View {
        List {
            copierTelemetrySection

            if !store.toPrintRows.isEmpty {
                Section("To Print") {
                    ForEach(store.toPrintRows) { row in
                        printRowView(row: row)
                    }
                }
            } else if store.alreadyReadyRows.isEmpty && store.skipped.isEmpty {
                Section {
                    ContentUnavailableView(
                        "Nothing to Print",
                        systemImage: "printer",
                        description: Text("No printable Assets were found for this selection.")
                    )
                }
            }

            if !store.alreadyReadyRows.isEmpty {
                Section {
                    DisclosureGroup(isExpanded: $isAlreadyReadyExpanded) {
                        ForEach(store.alreadyReadyRows) { row in
                            printRowView(row: row)
                        }
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(CubbyTheme.emerald)
                            Text("Already Ready")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.primary)
                            Spacer()
                            Text("\(store.alreadyReadyRows.count)")
                                .font(.subheadline.weight(.medium))
                                .monospacedDigit()
                                .foregroundStyle(.secondary)
                        }
                        .frame(minHeight: 44)
                    }
                }
            }

            if !store.skipped.isEmpty {
                Section("Skipped") {
                    ForEach(store.skipped) { skippedItem in
                        skippedRowView(skippedItem)
                    }
                }
            }
        }
        #if os(iOS)
        .listStyle(.insetGrouped)
        #endif
    }

    // MARK: - Copier Telemetry Strip

    private var copierTelemetrySection: some View {
        Section {
            VStack(alignment: .leading, spacing: 12) {
                telemetryHeaderRow

                if isTelemetryExpanded, let status = store.printerStatus {
                    telemetryDetailsView(status: status)
                }

                // Hard blocks (NEVER bypassable)
                if !store.hardBlocks.isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(store.hardBlocks) { block in
                            HStack(alignment: .top, spacing: 10) {
                                Image(systemName: "xmark.octagon.fill")
                                    .foregroundStyle(.red)
                                    .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(block.title)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(.primary)
                                    Text(block.recoveryAction)
                                        .font(.footnote)
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.red.opacity(0.10), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                }

                // Transient IPP blocks (overrideable ONLY via explicit toggle when no hard block exists)
                if !store.transientIppBlocks.isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(store.transientIppBlocks, id: \.self) { message in
                            HStack(alignment: .top, spacing: 8) {
                                Image(systemName: "wifi.exclamationmark")
                                    .foregroundStyle(.red)
                                    .accessibilityHidden(true)
                                Text(message)
                                    .font(.footnote.weight(.medium))
                                    .foregroundStyle(.primary)
                            }
                        }

                        if store.hardBlocks.isEmpty {
                            Toggle(isOn: $store.overrideIppPreflight) {
                                Text("Override copier check and try sending anyway")
                                    .font(.footnote.weight(.medium))
                                    .foregroundStyle(.primary)
                            }
                            .tint(.orange)
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("cubby.printSheet.overrideIppToggle")
                        }
                    }
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.red.opacity(0.08), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                }

                // Non-blocking IPP warnings (keep Print enabled)
                if !store.nonBlockingWarnings.isEmpty {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(store.nonBlockingWarnings, id: \.self) { warning in
                            HStack(alignment: .top, spacing: 8) {
                                Image(systemName: "exclamationmark.triangle.fill")
                                    .foregroundStyle(.orange)
                                    .accessibilityHidden(true)
                                Text(warning)
                                    .font(.footnote)
                                    .foregroundStyle(.primary)
                            }
                        }
                    }
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                }
            }
            .padding(.vertical, 4)
        }
    }

    private var telemetryHeaderRow: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 4) {
                if store.printers.count >= 2, let selected = store.selectedPrinter {
                    Menu {
                        ForEach(store.printers) { printer in
                            Button {
                                CubbyTheme.triggerSelectionHaptic()
                                Task { await store.selectPrinter(id: printer.id) }
                            } label: {
                                if printer.id == selected.id {
                                    Label(printer.name, systemImage: "checkmark")
                                } else {
                                    Text(printer.name)
                                }
                            }
                        }
                    } label: {
                        HStack(spacing: 6) {
                            Text(selected.name)
                                .font(.headline)
                                .foregroundStyle(.primary)
                                .multilineTextAlignment(.leading)
                            Image(systemName: "chevron.up.chevron.down")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(CubbyTheme.emerald)
                        }
                        .frame(minHeight: 44, alignment: .leading)
                    }
                    .disabled(store.state.isRunning)
                } else {
                    Text(store.selectedPrinter?.name ?? "No Copier Provisioned")
                        .font(.headline)
                        .foregroundStyle(.primary)
                }

                HStack(spacing: 6) {
                    Circle()
                        .fill(telemetryStatusColor)
                        .frame(width: 8, height: 8)
                        .accessibilityHidden(true)
                    Text(telemetryStatusLabel)
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(.secondary)
                    if let queued = store.printerStatus?.queuedJobCount, queued > 0 {
                        Text("· \(queued) queued")
                            .font(.footnote)
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                }
            }

            Spacer(minLength: 8)

            if hasExpandableTelemetry {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    toggleTelemetryExpansion()
                } label: {
                    HStack(spacing: 4) {
                        Text(isTelemetryExpanded ? "Hide" : "Trays")
                            .font(.caption.weight(.semibold))
                        Image(systemName: isTelemetryExpanded ? "chevron.up" : "chevron.down")
                            .font(.caption2.weight(.semibold))
                    }
                    .foregroundStyle(CubbyTheme.emerald)
                    .padding(.horizontal, 10)
                    .frame(minWidth: 44, minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isTelemetryExpanded ? "Hide paper trays and toner" : "Show paper trays and toner")
            }
        }
    }

    private var hasExpandableTelemetry: Bool {
        guard let status = store.printerStatus else { return false }
        return !status.trays.isEmpty || !status.markers.isEmpty
    }

    private func toggleTelemetryExpansion() {
        if reduceMotion {
            isTelemetryExpanded.toggle()
        } else {
            withAnimation(.easeInOut(duration: 0.2)) {
                isTelemetryExpanded.toggle()
            }
        }
    }

    private var telemetryStatusColor: Color {
        guard let printer = store.selectedPrinter else { return .red }
        if !printer.authStatus.isUsable { return .red }
        if store.isLoadingPrinterStatus { return .secondary }
        guard printer.supportsIppStatus else { return CubbyTheme.emerald }
        guard let status = store.printerStatus else { return .secondary }
        if !status.transientBlockMessages.isEmpty { return .red }
        if !status.warnings.isEmpty { return .orange }
        return CubbyTheme.emerald
    }

    private var telemetryStatusLabel: String {
        guard let printer = store.selectedPrinter else { return "Sync with Mac to set up" }
        if !printer.authStatus.isUsable { return "Auth missing" }
        if store.isLoadingPrinterStatus { return "Checking copier…" }
        guard printer.supportsIppStatus else { return "Ready (IPP status off)" }
        guard let status = store.printerStatus else { return "Status unavailable" }
        if !status.reachable { return "Offline" }
        switch status.state {
        case .idle:
            return status.acceptingJobs ? "Ready" : "Not accepting jobs"
        case .processing:
            return "Printing"
        case .stopped:
            return "Stopped"
        case .unknown:
            return status.acceptingJobs ? "Ready" : "Unavailable"
        }
    }

    private func telemetryDetailsView(status: FfiPrinterStatus) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Divider()

            if !status.trays.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Paper Trays")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    ForEach(Array(status.trays.enumerated()), id: \.offset) { _, tray in
                        HStack(spacing: 8) {
                            Text(tray.name)
                                .font(.caption)
                                .foregroundStyle(.primary)
                            Spacer()
                            if let percent = tray.levelPercent {
                                Text("\(percent)%")
                                    .font(.caption.weight(.medium))
                                    .monospacedDigit()
                                    .foregroundStyle(trayColor(for: tray))
                            } else {
                                Text(tray.statusLabel)
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(trayColor(for: tray))
                            }
                        }
                    }
                }
            }

            if !status.markers.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Toner")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    HStack(spacing: 10) {
                        ForEach(Array(status.markers.enumerated()), id: \.offset) { _, marker in
                            VStack(alignment: .leading, spacing: 4) {
                                HStack(spacing: 4) {
                                    Text(markerShortLabel(for: marker))
                                        .font(.caption2.weight(.bold))
                                        .foregroundStyle(.secondary)
                                    Spacer(minLength: 2)
                                    if let pct = marker.levelPercent {
                                        Text("\(pct)%")
                                            .font(.caption2)
                                            .monospacedDigit()
                                            .foregroundStyle(marker.isLow ? .orange : .secondary)
                                    }
                                }
                                GeometryReader { geo in
                                    let fraction = Double(max(0, min(100, marker.levelPercent ?? 0))) / 100.0
                                    ZStack(alignment: .leading) {
                                        Capsule()
                                            .fill(CubbyTheme.separator.opacity(0.35))
                                        Capsule()
                                            .fill(markerColor(for: marker))
                                            .frame(width: geo.size.width * fraction)
                                    }
                                }
                                .frame(height: 6)
                            }
                            .frame(maxWidth: .infinity)
                        }
                    }
                }
            }
        }
    }

    private func trayColor(for tray: FfiPrinterTray) -> Color {
        if tray.isEmpty { return .red }
        if tray.isLow { return .orange }
        if tray.levelPercent != nil { return CubbyTheme.emerald }
        return .secondary
    }

    private func markerShortLabel(for marker: FfiPrinterMarker) -> String {
        let lower = marker.name.lowercased()
        let hex = marker.color?.lowercased()
        if lower.contains("cyan") || hex == "#00ffff" { return "C" }
        if lower.contains("magenta") || hex == "#ff00ff" { return "M" }
        if lower.contains("yellow") || hex == "#ffff00" { return "Y" }
        if lower.contains("black") || lower.contains("toner k") || hex == "#000000" { return "K" }
        return String(marker.name.prefix(3)).uppercased()
    }

    private func markerColor(for marker: FfiPrinterMarker) -> Color {
        let lower = marker.name.lowercased()
        let hex = marker.color?.lowercased()
        if lower.contains("cyan") || hex == "#00ffff" { return .cyan }
        if lower.contains("magenta") || hex == "#ff00ff" { return .pink }
        if lower.contains("yellow") || hex == "#ffff00" { return .yellow }
        if lower.contains("black") || lower.contains("toner k") || hex == "#000000" { return .primary }
        return .secondary
    }

    // MARK: - Printable Asset Row

    private func printRowView(row: PrintBatchRow) -> some View {
        let isExpanded = expandedRowIds.contains(row.id)
        let previewPath: String? = row.cachedOfficeURL?.path
            ?? (row.item.localFilePath.isEmpty ? nil : row.item.localFilePath)

        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 8) {
                // 44x44pt Emerald selection checkmark
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    store.toggleRowSelection(rowId: row.id)
                } label: {
                    Image(systemName: row.isSelected ? "checkmark.circle.fill" : "circle")
                        .font(.title3)
                        .foregroundStyle(row.isSelected ? CubbyTheme.emerald : .secondary)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(store.state.isRunning)
                .accessibilityLabel(row.isSelected ? "Deselect \(row.item.title)" : "Select \(row.item.title)")

                VStack(alignment: .leading, spacing: 4) {
                    Text(row.item.title)
                        .font(.body.weight(.semibold))
                        .foregroundStyle(row.isSelected ? .primary : .secondary)
                        .fixedSize(horizontal: false, vertical: true)

                    if !row.item.slotLabels.isEmpty {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 6) {
                                ForEach(row.item.slotLabels, id: \.self) { label in
                                    Text(label)
                                        .font(.caption2.weight(.medium))
                                        .foregroundStyle(.secondary)
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 3)
                                        .background(CubbyTheme.secondaryBackground, in: Capsule())
                                }
                            }
                        }
                    }

                    Text(row.settings.recipeSummary(profileName: store.profileName(for: row.selectedProfileId)))
                        .font(.footnote)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .lineLimit(2)

                    if let readyReason = row.item.alreadyReadyReason {
                        Text(readyReason)
                            .font(.caption)
                            .foregroundStyle(CubbyTheme.emerald)
                    }

                    if let rangeError = row.pageRangeError, row.isSelected {
                        Label(rangeError, systemImage: "exclamationmark.circle.fill")
                            .font(.caption)
                            .foregroundStyle(.red)
                    }

                    rowSubmissionBadge(status: row.submissionStatus)
                }
                .padding(.top, 8)

                Spacer(minLength: 4)

                HStack(spacing: 0) {
                    if previewPath != nil {
                        Button {
                            onQuickLook(previewPath, row.item.title, row.item.filename)
                        } label: {
                            Image(systemName: "eye")
                                .font(.body)
                                .foregroundStyle(CubbyTheme.emerald)
                                .frame(minWidth: 44, minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Preview \(row.item.title)")
                    }

                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        toggleRowExpansion(row.id)
                    } label: {
                        Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
                            .font(.footnote.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isExpanded ? "Hide print options for \(row.item.title)" : "Edit print options for \(row.item.title)")
                }
            }

            if isExpanded {
                expandedRowControls(row: row)
                    .padding(.leading, 8)
                    .padding(.bottom, 4)
            }
        }
        .padding(.vertical, 2)
    }

    @ViewBuilder
    private func rowSubmissionBadge(status: PrintRowSubmissionStatus) -> some View {
        switch status {
        case .pending:
            EmptyView()
        case .preparing:
            Label("Preparing PDF…", systemImage: "doc.badge.gearshape")
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
        case .submitting:
            Label("Sending to copier…", systemImage: "printer.fill")
                .font(.caption.weight(.medium))
                .foregroundStyle(CubbyTheme.emerald)
        case .succeeded:
            Label("Sent", systemImage: "checkmark.circle.fill")
                .font(.caption.weight(.semibold))
                .foregroundStyle(CubbyTheme.emerald)
        case .failed(let message):
            Label(message, systemImage: "exclamationmark.triangle.fill")
                .font(.caption.weight(.medium))
                .foregroundStyle(.red)
        case .unsent:
            Label("Not sent yet", systemImage: "clock")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private func toggleRowExpansion(_ rowId: String) {
        let mutate = {
            if expandedRowIds.contains(rowId) {
                expandedRowIds.remove(rowId)
            } else {
                expandedRowIds.insert(rowId)
            }
        }
        if reduceMotion {
            mutate()
        } else {
            withAnimation(.easeInOut(duration: 0.18), mutate)
        }
    }

    // MARK: - Inline Expanded Print Controls

    private func expandedRowControls(row: PrintBatchRow) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Divider()

            // Print Profile Picker
            if !store.profiles.isEmpty {
                Picker(
                    "Print Profile",
                    selection: Binding<String?>(
                        get: { row.selectedProfileId },
                        set: { newId in
                            CubbyTheme.triggerSelectionHaptic()
                            store.applyProfile(newId, to: row.id)
                        }
                    )
                ) {
                    Text("Custom").tag(String?.none)
                    ForEach(store.profiles) { profile in
                        Text(profile.name).tag(Optional(profile.id))
                    }
                }
                .pickerStyle(.menu)
                .disabled(store.state.isRunning)
            }

            // Copies Stepper + Numeric Field
            HStack(spacing: 12) {
                Text("Copies")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)

                Spacer()

                TextField(
                    "1",
                    value: Binding(
                        get: { Int(row.settings.copies) },
                        set: { value in
                            let clamped = max(1, min(FfiPrintSettings.copiesRange.upperBound, value))
                            store.updateSettings(for: row.id) { $0.updating(copies: clamped) }
                        }
                    ),
                    format: .number
                )
                #if os(iOS)
                .keyboardType(.numberPad)
                #endif
                .multilineTextAlignment(.trailing)
                .monospacedDigit()
                .frame(width: 56, height: 44)
                .padding(.horizontal, 8)
                .background(CubbyTheme.secondaryBackground, in: RoundedRectangle(cornerRadius: 8))
                .disabled(store.state.isRunning)

                Stepper(
                    "",
                    value: Binding(
                        get: { Int(row.settings.copies) },
                        set: { value in
                            CubbyTheme.triggerSelectionHaptic()
                            store.updateSettings(for: row.id) { $0.updating(copies: value) }
                        }
                    ),
                    in: FfiPrintSettings.copiesRange
                )
                .labelsHidden()
                .disabled(store.state.isRunning)
            }
            .frame(minHeight: 44)

            segmentedRow(title: "Paper") {
                Picker(
                    "Paper",
                    selection: Binding(
                        get: { row.settings.paperSize },
                        set: { size in
                            CubbyTheme.triggerSelectionHaptic()
                            store.updateSettings(for: row.id) { $0.updating(paperSize: size) }
                        }
                    )
                ) {
                    ForEach(FfiPrintPaperSize.allCases, id: \.self) { size in
                        Text(size.label).tag(size)
                    }
                }
                .pickerStyle(.segmented)
                .disabled(store.state.isRunning)
            }

            segmentedRow(title: "Tray") {
                Picker(
                    "Tray",
                    selection: Binding(
                        get: { row.settings.paperSource },
                        set: { source in
                            CubbyTheme.triggerSelectionHaptic()
                            store.updateSettings(for: row.id) { $0.updating(paperSource: source) }
                        }
                    )
                ) {
                    ForEach(FfiPrintPaperSource.allCases, id: \.self) { source in
                        Text(source.label).tag(source)
                    }
                }
                .pickerStyle(.segmented)
                .disabled(store.state.isRunning)
            }

            segmentedRow(title: "Color") {
                Picker(
                    "Color",
                    selection: Binding(
                        get: { row.settings.colorMode },
                        set: { mode in
                            CubbyTheme.triggerSelectionHaptic()
                            store.updateSettings(for: row.id) { $0.updating(colorMode: mode) }
                        }
                    )
                ) {
                    ForEach(FfiPrintColorMode.allCases, id: \.self) { mode in
                        Text(mode.label).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
                .disabled(store.state.isRunning)
            }

            segmentedRow(title: "Sides") {
                Picker(
                    "Sides",
                    selection: Binding(
                        get: { row.settings.duplexMode },
                        set: { duplex in
                            CubbyTheme.triggerSelectionHaptic()
                            store.updateSettings(for: row.id) { $0.updating(duplexMode: duplex) }
                        }
                    )
                ) {
                    ForEach(FfiPrintDuplexMode.allCases, id: \.self) { duplex in
                        Text(duplex.label).tag(duplex)
                    }
                }
                .pickerStyle(.segmented)
                .disabled(store.state.isRunning)
            }

            segmentedRow(title: "Scaling") {
                Picker(
                    "Scaling",
                    selection: Binding(
                        get: { row.settings.scalingMode },
                        set: { scaling in
                            CubbyTheme.triggerSelectionHaptic()
                            store.updateSettings(for: row.id) { $0.updating(scalingMode: scaling) }
                        }
                    )
                ) {
                    ForEach(FfiPrintScalingMode.allCases, id: \.self) { scaling in
                        Text(scaling.label).tag(scaling)
                    }
                }
                .pickerStyle(.segmented)
                .disabled(store.state.isRunning)
            }

            // Page Range
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 12) {
                    Text("Pages")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    Spacer()
                    TextField(
                        "All (e.g. 1-3, 5)",
                        text: Binding(
                            get: { row.settings.pageRange ?? "" },
                            set: { value in
                                store.updateSettings(for: row.id) {
                                    $0.updating(pageRange: .some(value.isEmpty ? nil : value))
                                }
                            }
                        )
                    )
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    #endif
                    .autocorrectionDisabled()
                    .multilineTextAlignment(.trailing)
                    .monospacedDigit()
                    .frame(maxWidth: 180, minHeight: 44)
                    .padding(.horizontal, 8)
                    .background(CubbyTheme.secondaryBackground, in: RoundedRectangle(cornerRadius: 8))
                    .disabled(store.state.isRunning)
                }

                if let rangeError = row.pageRangeError {
                    Text(rangeError)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }

            // Calm "Save as Default" button (only visible when modified for Vault Assets)
            if row.isModifiedFromBaseline && !row.isUnsavedLocalFile {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    Task { await store.saveRowAsDefault(rowId: row.id) }
                } label: {
                    HStack(spacing: 6) {
                        if row.isSavingDefault {
                            ProgressView()
                        } else {
                            Image(systemName: "square.and.arrow.down")
                        }
                        Text("Save as Default")
                            .font(.subheadline.weight(.medium))
                    }
                    .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .tint(CubbyTheme.emerald)
                .disabled(row.isSavingDefault || row.pageRangeError != nil || store.state.isRunning)
            } else if let feedback = row.saveDefaultFeedback {
                Label(feedback, systemImage: "checkmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(CubbyTheme.emerald)
            }

            if let saveError = row.saveDefaultError {
                Text(saveError)
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
    }

    private func segmentedRow<Control: View>(
        title: String,
        @ViewBuilder control: () -> Control
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
            control()
        }
    }

    // MARK: - Skipped Row

    private func skippedRowView(_ item: FfiSkippedPrintItem) -> some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(item.title)
                    .font(.body)
                    .foregroundStyle(.secondary)
                Text(item.reason)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }

            Spacer(minLength: 8)

            if let localPath = item.localFilePath {
                Button {
                    onQuickLook(localPath, item.title, item.filename)
                } label: {
                    Image(systemName: "eye")
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Preview \(item.title)")
            }
        }
        .padding(.vertical, 2)
    }

    // MARK: - Sticky Bottom Action Bar

    private var stickyActionBar: some View {
        VStack(alignment: .leading, spacing: 10) {
            Divider()

            Group {
                switch store.state {
                case .loading:
                    HStack(spacing: 10) {
                        ProgressView()
                            .tint(CubbyTheme.emerald)
                        Text("Loading batch…")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, minHeight: 50)

                case .preparing(let current, let total, let label):
                    progressStatusView(
                        headline: "Preparing \(current) of \(total)…",
                        detail: label,
                        fraction: Double(current) / Double(max(1, total))
                    )

                case .submitting(let current, let total, let label):
                    progressStatusView(
                        headline: "Sending \(current) of \(total)…",
                        detail: label,
                        fraction: Double(current) / Double(max(1, total))
                    )

                case .completed(let sentCount, let prepMarkedCount):
                    VStack(spacing: 10) {
                        HStack(spacing: 8) {
                            Image(systemName: "checkmark.circle.fill")
                                .font(.title3)
                                .foregroundStyle(CubbyTheme.emerald)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Sent \(sentCount) \(sentCount == 1 ? "Asset" : "Assets")")
                                    .font(.headline)
                                    .monospacedDigit()
                                if prepMarkedCount > 0 {
                                    Text("Marked \(prepMarkedCount) weekly Print Prep \(prepMarkedCount == 1 ? "Step" : "Steps") complete.")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            Spacer()
                        }

                        Button {
                            CubbyTheme.triggerSuccessHaptic()
                            dismiss()
                        } label: {
                            Text("Done")
                                .font(.headline)
                                .frame(maxWidth: .infinity, minHeight: 50)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(CubbyTheme.emerald)
                    }

                case .halted(let sentCount, _, _, let error):
                    let liveRemainingCount = store.remainingCheckedRows.count
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(alignment: .top, spacing: 8) {
                            Image(systemName: "exclamationmark.triangle.fill")
                                .foregroundStyle(.orange)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Stopped after \(sentCount) sent · \(liveRemainingCount) remaining")
                                    .font(.subheadline.weight(.semibold))
                                    .monospacedDigit()
                                Text(error)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }

                        Button {
                            CubbyTheme.triggerLightImpactHaptic()
                            Task { await store.retryRemaining() }
                        } label: {
                            Text("Retry Remaining (\(liveRemainingCount))")
                                .font(.headline)
                                .monospacedDigit()
                                .frame(maxWidth: .infinity, minHeight: 50)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(CubbyTheme.emerald)
                        .disabled(!store.canSubmit || liveRemainingCount == 0)
                    }

                case .idle:
                    idleActionBarContent
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 12)
        }
        .background(.regularMaterial)
    }

    private var idleActionBarContent: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                let count = store.checkedRows.count
                Text("\(count) \(count == 1 ? "Asset" : "Assets")")
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()
                Spacer()
                Text("\(store.totalEstimatedSheets) \(store.totalEstimatedSheets == 1 ? "sheet" : "sheets")")
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(store.requiresLargeBatchConfirmation ? .orange : .secondary)
            }

            if store.awaitingLargeBatchConfirmation {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                        Text("Large batch (\(store.totalEstimatedSheets) sheets). Tap again to confirm.")
                            .font(.footnote.weight(.semibold))
                            .monospacedDigit()
                    }

                    HStack(spacing: 10) {
                        Button("Cancel") {
                            store.cancelLargeBatchConfirmation()
                        }
                        .buttonStyle(.bordered)
                        .frame(minHeight: 50)

                        Button {
                            CubbyTheme.triggerSuccessHaptic()
                            Task { await store.requestSubmit() }
                        } label: {
                            Text("Confirm Print · \(store.totalEstimatedSheets) sheets")
                                .font(.headline)
                                .monospacedDigit()
                                .frame(maxWidth: .infinity, minHeight: 50)
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.orange)
                        .disabled(!store.canSubmit)
                    }
                }
            } else {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    Task { await store.requestSubmit() }
                } label: {
                    let count = store.checkedRows.count
                    Text("Print \(count) \(count == 1 ? "Asset" : "Assets") · \(store.totalEstimatedSheets) sheets")
                        .font(.headline)
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, minHeight: 50)
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .disabled(!store.canSubmit)
                .accessibilityIdentifier("cubby.printSheet.submitButton")
            }
        }
    }

    private func progressStatusView(
        headline: String,
        detail: String,
        fraction: Double
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(headline)
                    .font(.subheadline.weight(.semibold))
                    .monospacedDigit()
                Spacer()
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            ProgressView(value: fraction)
                .tint(CubbyTheme.emerald)
        }
        .padding(.vertical, 6)
    }
}
