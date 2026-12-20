import CubbyClient
import SwiftUI

/// Tab 4 — **Calendar** (`ADR-0016`, Ticket 10).
///
/// Displays a compact Mon–Sun month grid highlighting Today in **Cubby Emerald** with
/// **Calendar Event** and **Todo** dots, paired below with chronological **Calendar Events** and
/// checkable **Todos** (highlighting overdue items in system `.red` and showing linked
/// **Calendar Event** pills).
public struct CalendarTabView: View {
    @Bindable public var store: CalendarStore
    @State private var eventDraft: CalendarEventDraft?
    @State private var todoSheet: CalendarTodoSheetItem?
    @State private var pendingDeleteTodo: MobileCalendarTodo?
    @State private var todoDeleteErrorMessage: String?

    private let weekdayHeaders = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    private let gridColumns = Array(repeating: GridItem(.flexible(), spacing: 4), count: 7)

    public init(store: CalendarStore) {
        self.store = store
    }

    public var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                monthGridCard
                calendarEventsSection
                todosSection
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .background(CubbyTheme.groupedBackground)
        .compactTabNavigationTitle("Calendar")
        .refreshable {
            await store.refresh()
        }
        .sheet(item: $eventDraft) { draft in
            CalendarEventEditor(store: store, draft: draft)
        }
        .sheet(item: $todoSheet) { item in
            CalendarTodoEditorSheet(store: store, original: item.todo)
        }
        .confirmationDialog(
            pendingDeleteTodo.map { "Delete “\($0.title)”?" } ?? "Delete Todo?",
            isPresented: Binding(
                get: { pendingDeleteTodo != nil },
                set: { if !$0 { pendingDeleteTodo = nil } }
            ),
            titleVisibility: .visible
        ) {
            if let todo = pendingDeleteTodo {
                Button("Delete Todo", role: .destructive) {
                    pendingDeleteTodo = nil
                    Task {
                        do {
                            try await store.deleteTodo(todoId: todo.id)
                            CubbyTheme.triggerSuccessHaptic()
                        } catch {
                            CubbyTheme.triggerErrorHaptic()
                            todoDeleteErrorMessage = error.localizedDescription
                        }
                    }
                }
                .accessibilityIdentifier("cubby.calendar.confirmDeleteTodoFromList")
            }
        } message: {
            Text("This action cannot be undone.")
        }
        .alert(
            "Unable to Delete Todo",
            isPresented: Binding(
                get: { todoDeleteErrorMessage != nil },
                set: { if !$0 { todoDeleteErrorMessage = nil } }
            )
        ) {
            Button("OK", role: .cancel) {
                todoDeleteErrorMessage = nil
            }
        } message: {
            if let todoDeleteErrorMessage {
                Text(todoDeleteErrorMessage)
            }
        }
        .task {
            if store.monthView == nil {
                await store.load()
            }
        }
    }

    // MARK: - Compact Mon–Sun Month Grid

    private var monthGridCard: some View {
        VStack(spacing: 12) {
            HStack(spacing: 8) {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.goToPreviousMonth() }
                } label: {
                    Image(systemName: "chevron.left")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Previous month")

                Spacer()

                Text(store.monthTitle)
                    .font(.headline)
                    .foregroundStyle(.primary)

                Spacer()

                Button("Today") {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.jumpToToday() }
                }
                .font(.footnote.weight(.semibold))
                .foregroundStyle(CubbyTheme.emerald)
                .frame(minHeight: 44)
                .padding(.horizontal, 6)

                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    Task { await store.goToNextMonth() }
                } label: {
                    Image(systemName: "chevron.right")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Next month")
            }

            LazyVGrid(columns: gridColumns, spacing: 4) {
                ForEach(weekdayHeaders, id: \.self) { label in
                    Text(label)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity)
                }

                ForEach(store.monthGridDays) { day in
                    monthDayCell(day)
                }
            }
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    private func monthDayCell(_ day: CalendarGridDay) -> some View {
        let isSelected = store.selectedDateISO == day.isoDate
        return Button {
            guard day.isInCurrentMonth else { return }
            CubbyTheme.triggerSelectionHaptic()
            store.toggleDateSelection(day.isoDate)
        } label: {
            VStack(spacing: 3) {
                Text("\(day.dayNumber)")
                    .font(.subheadline.weight(day.isToday || isSelected ? .bold : .regular))
                    .monospacedDigit()
                    .foregroundStyle(dayTextColor(day: day, isSelected: isSelected))
                    .frame(width: 30, height: 30)
                    .background(
                        Circle()
                            .fill(dayBackgroundColor(day: day, isSelected: isSelected))
                    )

                HStack(spacing: 3) {
                    if let marker = day.marker {
                        ForEach(Array(marker.eventColors.prefix(2).enumerated()), id: \.offset) { _, colorToken in
                            Circle()
                                .fill(EventPalette.color(colorToken))
                                .frame(width: 5, height: 5)
                        }
                        if marker.openTodoCount > 0 {
                            Circle()
                                .fill(marker.hasOverdueTodo ? Color.red : CubbyTheme.emerald)
                                .frame(width: 5, height: 5)
                        }
                    }
                }
                .frame(height: 6)
            }
            .frame(maxWidth: .infinity, minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!day.isInCurrentMonth)
        .accessibilityLabel(dayAccessibilityLabel(day))
    }

    private func dayTextColor(day: CalendarGridDay, isSelected: Bool) -> Color {
        if !day.isInCurrentMonth {
            return .secondary.opacity(0.35)
        }
        if day.isToday {
            return .white
        }
        if isSelected {
            return CubbyTheme.emerald
        }
        return .primary
    }

    private func dayBackgroundColor(day: CalendarGridDay, isSelected: Bool) -> Color {
        if day.isToday {
            return CubbyTheme.emerald
        }
        if isSelected {
            return CubbyTheme.emerald.opacity(0.16)
        }
        return .clear
    }

    private func dayAccessibilityLabel(_ day: CalendarGridDay) -> String {
        var parts = [CubbyISODate.readableDateLabel(from: day.isoDate)]
        if day.isToday { parts.append("Today") }
        if let marker = day.marker {
            if marker.eventCount > 0 {
                parts.append("\(marker.eventCount) Calendar Events")
            }
            if marker.openTodoCount > 0 {
                parts.append("\(marker.openTodoCount) Todos")
            }
        }
        return parts.joined(separator: ", ")
    }

    // MARK: - Chronological Calendar Events

    private var calendarEventsSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Calendar Events")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
                Spacer()
                Button {
                    eventDraft = CalendarEventDraft(date: store.newEventDate)
                } label: {
                    Label("Add Event", systemImage: "plus.circle.fill")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.calendar.addEvent")
            }

            if let selected = store.selectedDateISO {
                HStack {
                    Text(CubbyISODate.readableDateLabel(from: selected))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button("Show All Month") { store.selectedDateISO = nil }
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minHeight: 44)
                }
                .font(.subheadline.weight(.medium))
            }

            if store.visibleEvents.isEmpty {
                Text("No Calendar Events scheduled.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(CubbyTheme.secondaryGroupedBackground)
                    )
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(store.visibleEvents.enumerated()), id: \.element.id) { index, event in
                        Button {
                            eventDraft = CalendarEventDraft(date: event.startDate, event: event)
                        } label: {
                            HStack(alignment: .top, spacing: 10) {
                                Circle()
                                    .fill(EventPalette.color(event.color))
                                    .frame(width: 10, height: 10)
                                    .padding(.top, 5)
                                    .accessibilityHidden(true)

                                VStack(alignment: .leading, spacing: 3) {
                                    Text(event.title)
                                        .font(.body.weight(.medium))
                                        .foregroundStyle(.primary)

                                    Text(formatEventDateAndTime(event))
                                        .font(.caption)
                                        .monospacedDigit()
                                        .foregroundStyle(.secondary)

                                    if let notes = event.notes?.trimmingCharacters(in: .whitespacesAndNewlines),
                                       !notes.isEmpty
                                    {
                                        Text(notes)
                                            .font(.footnote)
                                            .foregroundStyle(.secondary)
                                    }
                                }
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.tertiary)
                                    .accessibilityHidden(true)
                            }
                            .padding(.horizontal, 14)
                            .padding(.vertical, 10)
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .multilineTextAlignment(.leading)
                        .accessibilityHint("Edit event")

                        if index < store.visibleEvents.count - 1 {
                            Divider()
                                .padding(.leading, 34)
                        }
                    }
                }
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(CubbyTheme.secondaryGroupedBackground)
                )
            }
        }
    }

    // MARK: - Checkable Todos (Overdue in Red + Linked Calendar Event Pills)

    private var todosSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Todos")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)

                Spacer()

                Button {
                    todoSheet = CalendarTodoSheetItem(todo: nil)
                } label: {
                    Label("Add Todo", systemImage: "plus.circle.fill")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.calendar.addTodo")
            }

            if store.activeTodos.isEmpty && store.completedTodos.isEmpty {
                Text("No Todos right now.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(CubbyTheme.secondaryGroupedBackground)
                    )
            } else {
                VStack(spacing: 0) {
                    let combined = store.activeTodos + store.completedTodos
                    ForEach(Array(combined.enumerated()), id: \.element.id) { index, todo in
                        todoRow(todo)
                        if index < combined.count - 1 {
                            Divider()
                                .padding(.leading, 50)
                        }
                    }
                }
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(CubbyTheme.secondaryGroupedBackground)
                )
            }
        }
    }

    private func todoRow(_ todo: MobileCalendarTodo) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Button {
                CubbyTheme.triggerLightImpactHaptic()
                Task { await store.toggleTodo(todo) }
            } label: {
                Image(systemName: todo.isCompleted ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(
                        todo.isCompleted
                            ? CubbyTheme.emerald
                            : (todo.isOverdue ? Color.red : Color.secondary)
                    )
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(todo.title), \(todo.isCompleted ? "completed" : "not completed")")
            .accessibilityIdentifier("cubby.calendar.todoToggle")

            Button {
                todoSheet = CalendarTodoSheetItem(todo: todo)
            } label: {
                HStack(spacing: 8) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(todo.title)
                            .font(.body)
                            .strikethrough(todo.isCompleted)
                            .foregroundStyle(
                                todo.isCompleted
                                    ? Color.secondary
                                    : (todo.isOverdue ? Color.red : Color.primary)
                            )

                        if let notes = todo.notes?.trimmingCharacters(in: .whitespacesAndNewlines),
                           !notes.isEmpty
                        {
                            Text(notes)
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }

                        if todo.dueDate != nil || (todo.eventTitle?.isEmpty == false) {
                            HStack(spacing: 6) {
                                if let dueDate = todo.dueDate {
                                    HStack(spacing: 4) {
                                        if todo.isOverdue {
                                            Text("Overdue")
                                                .font(.caption2.weight(.semibold))
                                                .foregroundStyle(.white)
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 2)
                                                .background(Color.red, in: Capsule())
                                        }
                                        Text(CubbyISODate.readableDateLabel(from: dueDate))
                                            .font(.caption)
                                            .monospacedDigit()
                                            .foregroundStyle(todo.isOverdue ? Color.red : Color.secondary)
                                    }
                                }

                                if let eventTitle = todo.eventTitle, !eventTitle.isEmpty {
                                    Label(eventTitle, systemImage: "calendar")
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(CubbyTheme.emerald)
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 2)
                                        .background(CubbyTheme.emerald.opacity(0.12), in: Capsule())
                                        .lineLimit(1)
                                }
                            }
                        }
                    }
                    .padding(.vertical, 10)

                    Spacer(minLength: 0)

                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .multilineTextAlignment(.leading)
            .accessibilityHint("Edit todo")
            .accessibilityIdentifier("cubby.calendar.todoRow")
            .contextMenu {
                Button {
                    todoSheet = CalendarTodoSheetItem(todo: todo)
                } label: {
                    Label("Edit Todo", systemImage: "pencil")
                }
                Button(role: .destructive) {
                    pendingDeleteTodo = todo
                } label: {
                    Label("Delete Todo", systemImage: "trash")
                }
            }
        }
        .padding(.trailing, 14)
    }

    private func formatEventDateAndTime(_ event: MobileCalendarEvent) -> String {
        var parts: [String] = []
        if event.startDate == event.endDate {
            parts.append(CubbyISODate.readableDateLabel(from: event.startDate))
        } else {
            parts.append(
                "\(CubbyISODate.readableDateLabel(from: event.startDate)) – \(CubbyISODate.readableDateLabel(from: event.endDate))"
            )
        }
        if let start = event.startTime, !start.isEmpty {
            if let end = event.endTime, !end.isEmpty {
                parts.append("\(start) – \(end)")
            } else {
                parts.append(start)
            }
        }
        return parts.joined(separator: " · ")
    }
}

// MARK: - Create / Edit Todo Sheet

private struct CalendarTodoSheetItem: Identifiable {
    let id = UUID()
    let todo: MobileCalendarTodo?
}

private struct CalendarTodoEditorSheet: View {
    @Environment(\.dismiss) private var dismiss
    let store: CalendarStore
    let original: MobileCalendarTodo?

    @State private var title: String
    @State private var notes: String
    @State private var includeDueDate: Bool
    @State private var dueDate: Date
    @State private var selectedEventId: String?
    @State private var confirmingDelete = false
    @State private var errorMessage: String?
    @State private var isSaving = false

    init(store: CalendarStore, original: MobileCalendarTodo?) {
        self.store = store
        self.original = original
        _title = State(initialValue: original?.title ?? "")
        _notes = State(initialValue: original?.notes ?? "")
        _includeDueDate = State(initialValue: original?.dueDate != nil)
        let seedDate = original?.dueDate
            .flatMap { CubbyISODate.date(from: $0) }
            ?? CubbyISODate.date(from: store.newEventDate)
            ?? Date()
        _dueDate = State(initialValue: seedDate)
        _selectedEventId = State(initialValue: original?.eventId)
    }

    private var trimmedTitle: String {
        title.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var hasEventPickerOptions: Bool {
        !store.allMonthEvents.isEmpty || original?.eventId != nil
    }

    private var linkedEventOutsideCurrentMonth: (id: String, title: String)? {
        guard let eventId = original?.eventId,
              !store.allMonthEvents.contains(where: { $0.id == eventId })
        else {
            return nil
        }
        return (eventId, original?.eventTitle ?? "Linked Event")
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Todo") {
                    TextField("What needs to be done?", text: $title)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("cubby.calendar.todoTitle")
                    TextField("Notes (optional)", text: $notes, axis: .vertical)
                        .lineLimit(2 ... 4)
                        .accessibilityIdentifier("cubby.calendar.todoNotes")
                }

                Section("Schedule") {
                    Toggle("Due Date", isOn: $includeDueDate)
                        .tint(CubbyTheme.emerald)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("cubby.calendar.todoDueDateToggle")
                    if includeDueDate {
                        DatePicker(
                            "Date",
                            selection: $dueDate,
                            displayedComponents: .date
                        )
                        .accessibilityIdentifier("cubby.calendar.todoDueDatePicker")
                    }

                    if hasEventPickerOptions {
                        Picker("Linked Calendar Event", selection: $selectedEventId) {
                            Text("None").tag(Optional<String>.none)
                            if let external = linkedEventOutsideCurrentMonth {
                                Text(external.title).tag(Optional(external.id))
                            }
                            ForEach(store.allMonthEvents, id: \.id) { event in
                                Text(event.title).tag(Optional(event.id))
                            }
                        }
                        .accessibilityIdentifier("cubby.calendar.todoEventPicker")
                    }
                }

                if let todo = original {
                    Section {
                        Button("Delete Todo", role: .destructive) {
                            confirmingDelete = true
                        }
                        .accessibilityIdentifier("cubby.calendar.deleteTodo")
                        .confirmationDialog(
                            "Delete “\(todo.title)”?",
                            isPresented: $confirmingDelete,
                            titleVisibility: .visible
                        ) {
                            Button("Delete Todo", role: .destructive) {
                                perform {
                                    try await store.deleteTodo(todoId: todo.id)
                                }
                            }
                            .accessibilityIdentifier("cubby.calendar.confirmDeleteTodo")
                        } message: {
                            Text("This action cannot be undone.")
                        }
                    }
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }
            }
            .environment(\.timeZone, .gmt)
            .navigationTitle(original == nil ? "New Todo" : "Edit Todo")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(original == nil ? "Add" : "Save") {
                        let dueISO = includeDueDate
                            ? CubbyISODate.todayISO(now: dueDate, timeZone: .gmt)
                            : nil
                        perform {
                            if let original {
                                _ = try await store.updateTodo(
                                    todoId: original.id,
                                    title: title,
                                    notes: notes,
                                    dueDate: dueISO,
                                    eventId: selectedEventId
                                )
                            } else {
                                _ = try await store.createTodo(
                                    title: title,
                                    notes: notes,
                                    dueDate: dueISO,
                                    eventId: selectedEventId
                                )
                            }
                        }
                    }
                    .disabled(trimmedTitle.isEmpty || isSaving)
                    .accessibilityIdentifier("cubby.calendar.saveTodo")
                }
            }
        }
        .disabled(isSaving)
        .interactiveDismissDisabled(isSaving)
        .tint(CubbyTheme.emerald)
    }

    private func perform(_ action: @escaping @MainActor () async throws -> Void) {
        guard !isSaving else { return }
        isSaving = true
        errorMessage = nil
        Task {
            defer { isSaving = false }
            do {
                try await action()
                CubbyTheme.triggerSuccessHaptic()
                dismiss()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
