import CubbyClient
import Foundation
import ImageIO
import SwiftUI

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Off-MainActor bounded cache that decodes and downsamples student avatar images via ImageIO
/// so scrolling and keystrokes never perform synchronous disk I/O on `@MainActor`.
actor StudentAvatarImageCache {
    static let shared = StudentAvatarImageCache()

    private struct CacheKey: Hashable, Sendable {
        let path: String
        let maxPixelSize: Int
    }

    private var entries: [CacheKey: CGImage] = [:]
    private var insertionOrder: [CacheKey] = []
    private let maxEntries = 128

    func image(forPath path: String, maxPixelSize: Int) async -> CGImage? {
        let clampedPixels = max(16, maxPixelSize)
        let key = CacheKey(path: path, maxPixelSize: clampedPixels)
        if let cached = entries[key] {
            return cached
        }

        let decoded: CGImage? = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let url = URL(fileURLWithPath: path)
                let sourceOptions = [kCGImageSourceShouldCache: false] as CFDictionary
                guard let source = CGImageSourceCreateWithURL(url as CFURL, sourceOptions) else {
                    continuation.resume(returning: nil)
                    return
                }
                let thumbOptions: [CFString: Any] = [
                    kCGImageSourceCreateThumbnailFromImageAlways: true,
                    kCGImageSourceCreateThumbnailWithTransform: true,
                    kCGImageSourceShouldCacheImmediately: true,
                    kCGImageSourceThumbnailMaxPixelSize: clampedPixels,
                ]
                let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions as CFDictionary)
                continuation.resume(returning: cgImage)
            }
        }

        guard let decoded else { return nil }
        if entries[key] == nil {
            if insertionOrder.count >= maxEntries, let oldest = insertionOrder.first {
                insertionOrder.removeFirst()
                entries.removeValue(forKey: oldest)
            }
            insertionOrder.append(key)
        }
        entries[key] = decoded
        return decoded
    }
}

/// Renders a synced local student avatar photo when present on disk, falling back cleanly to a
/// colored initial swatch (`ADR-0019`, Phase 2 Ticket 07).
struct StudentAvatarView: View {
    let name: String
    let colorToken: String
    let localImagePath: String?
    let size: CGFloat

    @Environment(\.displayScale) private var displayScale
    @State private var loadedCGImage: CGImage?

    private struct LoadKey: Equatable {
        let path: String?
        let pixelSize: Int
    }

    private var loadKey: LoadKey {
        LoadKey(path: localImagePath, pixelSize: Int(ceil(size * max(1, displayScale))))
    }

    private var initials: String {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(separator: " ")
        if parts.count >= 2, let first = parts.first?.first, let last = parts.last?.first {
            return "\(first)\(last)".uppercased()
        }
        return String(trimmed.prefix(1)).uppercased()
    }

    var body: some View {
        Group {
            if let loadedCGImage {
                Image(decorative: loadedCGImage, scale: max(1, displayScale))
                    .resizable()
                    .scaledToFill()
            } else {
                Circle()
                    .fill(CubbyTheme.color(for: colorToken).opacity(0.22))
                    .overlay {
                        Text(initials.isEmpty ? "?" : initials)
                            .font(.system(size: max(11, size * 0.42), weight: .semibold))
                            .foregroundStyle(CubbyTheme.color(for: colorToken))
                    }
            }
        }
        .frame(width: size, height: size)
        .clipShape(Circle())
        .task(id: loadKey) {
            guard let path = loadKey.path, !path.isEmpty else {
                loadedCGImage = nil
                return
            }
            let decoded = await StudentAvatarImageCache.shared.image(
                forPath: path,
                maxPixelSize: loadKey.pixelSize
            )
            guard !Task.isCancelled else { return }
            loadedCGImage = decoded
        }
    }
}

/// `Class → Roster` read-only active roster list (`ADR-0016`, Phase 2 Ticket 07).
struct ClassRosterViewContent: View {
    @Bindable var store: ClassStore
    @Bindable var environment: CubbyAppEnvironment

    var body: some View {
        List {
            if store.selectedClass != nil {
                Section("Planning Context") {
                    ClassPulseSummaryRow(pulse: store.classPulse) {
                        CubbyTheme.triggerSelectionHaptic()
                        environment.isClassPulseSheetPresented = true
                    }
                }
            }

            if store.students.isEmpty {
                ContentUnavailableView(
                    "No Active Students",
                    systemImage: "person.2",
                    description: Text("Add students on your MacBook and sync to see your roster here.")
                )
            } else {
                Section {
                    ForEach(store.students, id: \.id) { student in
                        NavigationLink {
                            StudentDetailView(
                                student: student,
                                store: store,
                                environment: environment
                            )
                        } label: {
                            HStack(spacing: 12) {
                                StudentAvatarView(
                                    name: student.fullName,
                                    colorToken: student.avatarColor,
                                    localImagePath: student.avatarLocalPath,
                                    size: 40
                                )

                                VStack(alignment: .leading, spacing: 2) {
                                    Text(student.fullName)
                                        .font(.body.weight(.medium))
                                        .foregroundStyle(.primary)

                                    HStack(spacing: 6) {
                                        Text("@\(student.shortName)")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                        if let pronouns = student.pronouns, !pronouns.isEmpty {
                                            Text("· \(pronouns)")
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                        }
                                    }
                                }

                                Spacer()

                                Text("\(student.windowObservationCount)/\(student.windowTarget)")
                                    .font(.caption.weight(.semibold))
                                    .monospacedDigit()
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 4)
                                    .background(
                                        Capsule()
                                            .fill(
                                                student.belowTarget
                                                    ? Color.orange.opacity(0.16)
                                                    : CubbyTheme.emerald.opacity(0.16)
                                            )
                                    )
                                    .foregroundStyle(
                                        student.belowTarget ? Color.orange : CubbyTheme.emerald
                                    )
                            }
                            .padding(.vertical, 3)
                        }
                        .accessibilityIdentifier("cubby.class.rosterRow.\(student.id)")
                    }
                } footer: {
                    Text("Manage roster details, learning domains, and report sections on your MacBook.")
                }
            }
        }
        #if os(iOS)
        .listStyle(.insetGrouped)
        #endif
        .refreshable {
            await store.refresh()
        }
        .sheet(isPresented: $environment.isClassPulseSheetPresented) {
            ClassPulseEditorSheet(store: store, environment: environment)
        }
        .accessibilityIdentifier("cubby.class.rosterList")
    }
}

/// Calm read-only **Student Detail** timeline (`All | Quotes | Milestones` filter, `+ Log Note`,
/// and read-only **Monthly Reports** with Copy & Share).
public struct StudentDetailView: View {
    public let student: MobileStudentSummary
    @Bindable public var store: ClassStore
    @Bindable public var environment: CubbyAppEnvironment

    @Environment(\.dismiss) private var dismiss
    @State private var timeline: StudentTimelineView?
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var observationFilter: StudentObservationFilter = .all
    @State private var editingObservation: MobileObservation?
    @State private var copiedReportId: String?
    @State private var loadGeneration: UInt64 = 0

    public init(
        student: MobileStudentSummary,
        store: ClassStore,
        environment: CubbyAppEnvironment
    ) {
        self.student = student
        self.store = store
        self.environment = environment
    }

    private var activeStudent: MobileStudentSummary {
        timeline?.student ?? student
    }

    private var filteredObservations: [MobileObservation] {
        observationFilter.filter(timeline?.observations ?? [])
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                headerCard

                if let photoSummary = timeline?.photoSummary {
                    photoCoverageSummaryCard(photoSummary)
                }

                if let errorMessage {
                    Text(errorMessage)
                        .font(.footnote)
                        .foregroundStyle(.red)
                }

                observationsSection

                monthlyReportsSection
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
        }
        .background(CubbyTheme.groupedBackground)
        .navigationTitle(activeStudent.shortName)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .refreshable {
            await loadTimeline()
        }
        .task(id: "\(student.id)-\(store.refreshRevision)") {
            await loadTimeline()
        }
        .sheet(item: $editingObservation) { obs in
            ObservationEditSheet(
                store: store,
                observation: obs,
                onSaved: { Task { await loadTimeline() } },
                onDeleted: { Task { await loadTimeline() } }
            )
        }
    }

    private var headerCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 14) {
                StudentAvatarView(
                    name: activeStudent.fullName,
                    colorToken: activeStudent.avatarColor,
                    localImagePath: activeStudent.avatarLocalPath,
                    size: 56
                )

                VStack(alignment: .leading, spacing: 4) {
                    Text(activeStudent.fullName)
                        .font(.title3.weight(.semibold))
                    HStack(spacing: 6) {
                        Text("@\(activeStudent.shortName)")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                        if let pronouns = activeStudent.pronouns, !pronouns.isEmpty {
                            Text("· \(pronouns)")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                    }

                    Text(
                        "\(activeStudent.windowObservationCount)/\(activeStudent.windowTarget) observations since \(CubbyISODate.readableDateLabel(from: activeStudent.windowStartDate))"
                    )
                    .font(.caption.weight(.medium))
                    .foregroundStyle(activeStudent.belowTarget ? Color.orange : CubbyTheme.emerald)
                }

                Spacer()
            }

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                dismiss()
                environment.startQuickNoteForStudent(activeStudent.mentionLabel)
            } label: {
                Label("Log Note for @\(activeStudent.shortName)", systemImage: "plus.bubble.fill")
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity, minHeight: 42)
            }
            .buttonStyle(.borderedProminent)
            .tint(CubbyTheme.emerald)
            .accessibilityIdentifier("cubby.class.studentDetail.logNoteButton")
        }
        .padding(16)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    private func photoCoverageSummaryCard(_ summary: MobileStudentPhotoSummary) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Face matching", systemImage: "faceid")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                if summary.faceConsent {
                    let refLabel = summary.faceReferenceCount == 1 ? "1 ref" : "\(summary.faceReferenceCount) refs"
                    Text("Enrolled · \(refLabel)")
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(CubbyTheme.emerald.opacity(0.16)))
                        .foregroundStyle(CubbyTheme.emerald)
                } else {
                    Text("Off")
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(CubbyTheme.tertiaryGroupedBackground))
                        .foregroundStyle(.secondary)
                }
            }
            .accessibilityIdentifier("cubby.class.studentDetail.faceMatchingStatus")

            if let semesterName = summary.semesterName {
                Divider()

                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("\(semesterName) Photos")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                        Spacer()
                        if let status = summary.reportStatus, status != .notReady {
                            let label = status == .done ? "Report Done" : "Report Ready"
                            Text(label)
                                .font(.caption2.weight(.semibold))
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(Capsule().fill(CubbyTheme.emerald.opacity(0.16)))
                                .foregroundStyle(CubbyTheme.emerald)
                        }
                    }

                    HStack(spacing: 8) {
                        categoryCountPill(
                            label: "English",
                            count: summary.englishPhotographedCount,
                            colorToken: MobileActivityCategory.english.colorToken
                        )
                        categoryCountPill(
                            label: "IB",
                            count: summary.ibPhotographedCount,
                            colorToken: MobileActivityCategory.ib.colorToken
                        )
                        categoryCountPill(
                            label: "Art",
                            count: summary.artPhotographedCount,
                            colorToken: MobileActivityCategory.art.colorToken
                        )
                    }
                }
                .accessibilityIdentifier("cubby.class.studentDetail.semesterPhotoCounts")
            }
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    private func categoryCountPill(label: String, count: UInt32, colorToken: String) -> some View {
        let tint = count > 0 ? CubbyTheme.color(for: colorToken) : Color.secondary
        return HStack(spacing: 4) {
            Text(label)
                .font(.caption.weight(.medium))
            Text("\(count)")
                .font(.caption.weight(.bold))
                .monospacedDigit()
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(count > 0 ? tint.opacity(0.14) : CubbyTheme.tertiaryGroupedBackground)
        )
        .foregroundStyle(tint)
    }

    private var observationsSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Observations")
                    .font(.headline)
                Spacer()
                if isLoading && timeline == nil {
                    ProgressView()
                        .controlSize(.small)
                }
            }

            Picker("Observation Filter", selection: $observationFilter) {
                ForEach(StudentObservationFilter.allCases) { filter in
                    Text(filter.title)
                        .tag(filter)
                }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("cubby.class.studentDetail.filterPicker")

            if filteredObservations.isEmpty {
                Text(emptyObservationMessage)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(CubbyTheme.secondaryGroupedBackground)
                    )
            } else {
                ForEach(filteredObservations, id: \.id) { obs in
                    ObservationRowCard(observation: obs) {
                        editingObservation = obs
                    }
                }
            }
        }
    }

    private var emptyObservationMessage: String {
        switch observationFilter {
        case .all:
            return "No observations recorded for \(activeStudent.shortName) yet."
        case .quotes:
            return "No verbatim Quotes recorded yet."
        case .milestones:
            return "No Milestones recorded yet."
        }
    }

    private var monthlyReportsSection: some View {
        let reports = timeline?.monthlyReports ?? []
        return VStack(alignment: .leading, spacing: 10) {
            Text("Monthly Reports")
                .font(.headline)

            if reports.isEmpty {
                Text("Monthly Reports drafted on your MacBook will appear here for reading and sharing.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(CubbyTheme.secondaryGroupedBackground)
                    )
            } else {
                ForEach(reports, id: \.id) { report in
                    readOnlyReportCard(report)
                }
            }
        }
    }

    private func readOnlyReportCard(_ report: MobileMonthlyReport) -> some View {
        let heading = report.periodLabel?.isEmpty == false
            ? (report.periodLabel ?? "")
            : "\(CubbyISODate.readableDateLabel(from: report.periodStart)) – \(CubbyISODate.readableDateLabel(from: report.periodEnd))"

        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(heading)
                        .font(.subheadline.weight(.semibold))
                    Text("\(report.periodStart) – \(report.periodEnd)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                Spacer()

                reportStatusPill(report.status)
            }

            if report.draftText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Text("No draft text yet.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .italic()
            } else {
                Text(report.draftText)
                    .font(.subheadline)
                    .foregroundStyle(.primary)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)

                HStack(spacing: 10) {
                    Button {
                        copyTextToClipboard(report.draftText)
                        CubbyTheme.triggerSuccessHaptic()
                        copiedReportId = report.id
                    } label: {
                        Label(
                            copiedReportId == report.id ? "Copied" : "Copy",
                            systemImage: copiedReportId == report.id ? "checkmark" : "doc.on.doc"
                        )
                        .font(.caption.weight(.semibold))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    ShareLink(item: report.draftText) {
                        Label("Share", systemImage: "square.and.arrow.up")
                            .font(.caption.weight(.semibold))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
        .accessibilityIdentifier("cubby.class.studentDetail.report.\(report.id)")
    }

    private func reportStatusPill(_ status: MobileMonthlyReportStatus) -> some View {
        let (label, tint): (String, Color) = switch status {
        case .todo: ("To Do", .secondary)
        case .draft: ("Draft", .orange)
        case .done: ("Done", CubbyTheme.emerald)
        }
        return Text(label)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Capsule().fill(tint.opacity(0.16)))
            .foregroundStyle(tint)
    }

    private func copyTextToClipboard(_ text: String) {
        #if canImport(UIKit)
        UIPasteboard.general.string = text
        #elseif canImport(AppKit)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #endif
    }

    private func loadTimeline() async {
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = true
        errorMessage = nil
        do {
            let loaded = try await store.loadStudentTimeline(studentId: student.id)
            guard generation == loadGeneration && !Task.isCancelled else { return }
            timeline = loaded
            isLoading = false
        } catch is CancellationError {
            if generation == loadGeneration {
                isLoading = false
            }
        } catch {
            guard generation == loadGeneration && !Task.isCancelled else { return }
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }
}
