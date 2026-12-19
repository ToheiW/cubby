import CubbyClient
import SwiftUI

// MARK: - Compact Searchable Student & Learning Domain Pickers

struct ObservationStudentSelectionSection: View {
    let students: [MobileStudentSummary]
    @Binding var selectedStudentIds: Set<String>

    private var selectedStudents: [MobileStudentSummary] {
        students.filter { selectedStudentIds.contains($0.id) }
    }

    var body: some View {
        Section("Students") {
            if !selectedStudents.isEmpty {
                NotesFlowLayout(horizontalSpacing: 6, verticalSpacing: 6) {
                    ForEach(selectedStudents, id: \.id) { student in
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            selectedStudentIds.remove(student.id)
                        } label: {
                            HStack(spacing: 5) {
                                StudentAvatarView(
                                    name: student.shortName,
                                    colorToken: student.avatarColor,
                                    localImagePath: student.avatarLocalPath,
                                    size: 20
                                )
                                Text(student.shortName)
                                    .font(.caption.weight(.semibold))
                                Image(systemName: "xmark.circle.fill")
                                    .font(.caption2)
                                    .foregroundStyle(CubbyTheme.accentEmphasis.opacity(0.75))
                            }
                            .padding(.leading, 4)
                            .padding(.trailing, 8)
                            .padding(.vertical, 4)
                            .background(Capsule().fill(CubbyTheme.emerald.opacity(0.14)))
                            .foregroundStyle(CubbyTheme.accentEmphasis)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove \(student.fullName)")
                    }
                }
                .padding(.vertical, 4)
            }

            NavigationLink {
                StudentMultiPickerView(students: students, selectedStudentIds: $selectedStudentIds)
            } label: {
                HStack {
                    Text(selectedStudents.isEmpty ? "Whole Class (select Students)" : "Edit Students")
                        .foregroundStyle(.primary)
                    Spacer()
                    if !selectedStudents.isEmpty {
                        Text("\(selectedStudents.count)")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                }
            }
        }
    }
}

private struct StudentMultiPickerView: View {
    let students: [MobileStudentSummary]
    @Binding var selectedStudentIds: Set<String>
    @State private var searchText = ""

    private var filteredStudents: [MobileStudentSummary] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return students }
        return students.filter {
            $0.fullName.localizedCaseInsensitiveContains(query)
                || $0.shortName.localizedCaseInsensitiveContains(query)
        }
    }

    var body: some View {
        List {
            ForEach(filteredStudents, id: \.id) { student in
                let isSelected = selectedStudentIds.contains(student.id)
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    if isSelected {
                        selectedStudentIds.remove(student.id)
                    } else {
                        selectedStudentIds.insert(student.id)
                    }
                } label: {
                    HStack(spacing: 10) {
                        StudentAvatarView(
                            name: student.shortName,
                            colorToken: student.avatarColor,
                            localImagePath: student.avatarLocalPath,
                            size: 28
                        )
                        Text(student.fullName)
                            .foregroundStyle(.primary)
                        Spacer()
                        if isSelected {
                            Image(systemName: "checkmark")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(CubbyTheme.accentEmphasis)
                        }
                    }
                }
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .searchable(text: $searchText, prompt: "Search Students")
        .navigationTitle("Students")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }
}

struct ObservationDomainSelectionSection: View {
    let domains: [MobileLearningDomain]
    @Binding var selectedDomainIds: Set<String>

    private var selectedDomains: [MobileLearningDomain] {
        domains.filter { selectedDomainIds.contains($0.id) }
    }

    var body: some View {
        Section("Learning Domains") {
            if !selectedDomains.isEmpty {
                NotesFlowLayout(horizontalSpacing: 6, verticalSpacing: 6) {
                    ForEach(selectedDomains, id: \.id) { domain in
                        let color = CubbyTheme.color(for: domain.color)
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            selectedDomainIds.remove(domain.id)
                        } label: {
                            HStack(spacing: 4) {
                                Text("#\(domain.name)")
                                    .font(.caption.weight(.semibold))
                                Image(systemName: "xmark.circle.fill")
                                    .font(.caption2)
                                    .foregroundStyle(color.opacity(0.75))
                            }
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(Capsule().fill(color.opacity(0.14)))
                            .foregroundStyle(color)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove \(domain.name)")
                    }
                }
                .padding(.vertical, 4)
            }

            NavigationLink {
                DomainMultiPickerView(domains: domains, selectedDomainIds: $selectedDomainIds)
            } label: {
                HStack {
                    Text(selectedDomains.isEmpty ? "Select Learning Domains" : "Edit Learning Domains")
                        .foregroundStyle(.primary)
                    Spacer()
                    if !selectedDomains.isEmpty {
                        Text("\(selectedDomains.count)")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                }
            }
        }
    }
}

private struct DomainMultiPickerView: View {
    let domains: [MobileLearningDomain]
    @Binding var selectedDomainIds: Set<String>
    @State private var searchText = ""

    private var filteredDomains: [MobileLearningDomain] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return domains }
        return domains.filter { $0.name.localizedCaseInsensitiveContains(query) }
    }

    var body: some View {
        List {
            ForEach(filteredDomains, id: \.id) { domain in
                let isSelected = selectedDomainIds.contains(domain.id)
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    if isSelected {
                        selectedDomainIds.remove(domain.id)
                    } else {
                        selectedDomainIds.insert(domain.id)
                    }
                } label: {
                    HStack(spacing: 10) {
                        Circle()
                            .fill(CubbyTheme.color(for: domain.color))
                            .frame(width: 10, height: 10)
                        Text(domain.name)
                            .foregroundStyle(.primary)
                        Spacer()
                        if isSelected {
                            Image(systemName: "checkmark")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(CubbyTheme.accentEmphasis)
                        }
                    }
                }
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .searchable(text: $searchText, prompt: "Search Learning Domains")
        .navigationTitle("Learning Domains")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }
}

// MARK: - Wrapping Flow Layout & Formatting Helpers

struct NotesFlowLayout: Layout {
    var horizontalSpacing: CGFloat = 6
    var verticalSpacing: CGFloat = 6

    func sizeThatFits(
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var currentX: CGFloat = 0
        var currentY: CGFloat = 0
        var lineHeight: CGFloat = 0
        var measuredWidth: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > 0 && currentX + size.width > maxWidth {
                currentX = 0
                currentY += lineHeight + verticalSpacing
                lineHeight = 0
            }
            measuredWidth = max(measuredWidth, currentX + size.width)
            currentX += size.width + horizontalSpacing
            lineHeight = max(lineHeight, size.height)
        }

        return CGSize(
            width: maxWidth.isFinite ? maxWidth : measuredWidth,
            height: currentY + lineHeight
        )
    }

    func placeSubviews(
        in bounds: CGRect,
        proposal: ProposedViewSize,
        subviews: Subviews,
        cache: inout ()
    ) {
        var currentX = bounds.minX
        var currentY = bounds.minY
        var lineHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > bounds.minX && currentX + size.width > bounds.maxX {
                currentX = bounds.minX
                currentY += lineHeight + verticalSpacing
                lineHeight = 0
            }
            subview.place(
                at: CGPoint(x: currentX, y: currentY),
                proposal: ProposedViewSize(width: size.width, height: size.height)
            )
            currentX += size.width + horizontalSpacing
            lineHeight = max(lineHeight, size.height)
        }
    }
}

func formatObservationTime(_ isoTimestamp: String) -> String? {
    let trimmed = isoTimestamp.trimmingCharacters(in: .whitespacesAndNewlines)
    guard trimmed.contains("T") else { return nil }

    let fractionalFormatter = ISO8601DateFormatter()
    fractionalFormatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    if let date = fractionalFormatter.date(from: trimmed) {
        return date.formatted(date: .omitted, time: .shortened)
    }

    let standardFormatter = ISO8601DateFormatter()
    standardFormatter.formatOptions = [.withInternetDateTime]
    if let date = standardFormatter.date(from: trimmed) {
        return date.formatted(date: .omitted, time: .shortened)
    }

    return nil
}

func friendlyClassNotesError(_ error: Error, fallback: String) -> String {
    if let ffiError = error as? CubbyFfiError {
        switch ffiError {
        case .Validation(let message):
            let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? fallback : trimmed
        default:
            return fallback
        }
    }
    return fallback
}
