import CubbyClient
import SwiftUI

/// Native searchable **Lesson** picker sheet used when attaching a Temporary Preview from a
/// general Planning Chat (or when the teacher picks a destination Lesson explicitly).
public struct GeminiLessonPickerSheet: View {
    @Environment(\.dismiss) private var dismiss
    let store: GeminiStore
    let onSelect: (MobileLessonSummary) -> Void

    @State private var lessons: [MobileLessonSummary] = []
    @State private var searchText = ""
    @State private var isLoading = true
    @State private var errorMessage: String?

    public init(
        store: GeminiStore,
        onSelect: @escaping (MobileLessonSummary) -> Void
    ) {
        self.store = store
        self.onSelect = onSelect
    }

    private var filteredLessons: [MobileLessonSummary] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return lessons }
        return lessons.filter {
            $0.title.localizedCaseInsensitiveContains(query)
                || $0.aimsMarkdown.localizedCaseInsensitiveContains(query)
        }
    }

    public var body: some View {
        NavigationStack {
            Group {
                if isLoading {
                    ProgressView("Loading Lessons…")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let errorMessage {
                    ContentUnavailableView(
                        "Lessons Unavailable",
                        systemImage: "book.closed",
                        description: Text(errorMessage)
                    )
                } else if filteredLessons.isEmpty {
                    ContentUnavailableView(
                        searchText.isEmpty ? "No Lessons Yet" : "No Matching Lessons",
                        systemImage: "book.closed",
                        description: Text(
                            searchText.isEmpty
                                ? "Create a Lesson first to attach this material."
                                : "Try a different search term."
                        )
                    )
                } else {
                    List(filteredLessons, id: \.id) { lesson in
                        Button {
                            onSelect(lesson)
                            dismiss()
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(lesson.title)
                                    .font(.body.weight(.medium))
                                    .foregroundStyle(.primary)
                                let aims = lesson.aimsMarkdown.trimmingCharacters(in: .whitespacesAndNewlines)
                                if !aims.isEmpty {
                                    Text(aims)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(2)
                                }
                            }
                            .frame(minHeight: 44, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("cubby.gemini.lessonPicker.row.\(lesson.id)")
                    }
                }
            }
            .navigationTitle("Attach to Lesson")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .searchable(text: $searchText, prompt: "Search Lessons")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                    .accessibilityIdentifier("cubby.gemini.lessonPicker.cancel")
                }
            }
        }
        .accessibilityIdentifier("cubby.gemini.lessonPicker")
        .task {
            isLoading = true
            errorMessage = nil
            do {
                lessons = try await store.listLessonsForPicker()
                isLoading = false
            } catch {
                errorMessage = error.localizedDescription
                isLoading = false
            }
        }
    }
}
