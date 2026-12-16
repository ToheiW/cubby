import CubbyClient
import SwiftUI

/// Tab 2 — **Class** (`Notes | Photos | Roster`, with **no Class name displayed in headers**).
///
/// Silently loads the active **Class**, shows a gentle setup/pair prompt when an unpaired iPhone
/// has zero **Classes**, and surfaces `Switch Class` inside `Roster`'s `⋯` toolbar menu *only*
/// when more than one active **Class** exists (`ADR-0016`, Phase 2 Ticket 07, Phase 3 Ticket 04).
public struct ClassTabView: View {
    @Bindable public var environment: CubbyAppEnvironment
    @State private var isCreateClassSheetPresented = false

    public init(environment: CubbyAppEnvironment) {
        self.environment = environment
    }

    public var body: some View {
        Group {
            if let store = environment.classStore {
                content(store: store)
                    .task {
                        if store.notesView == nil {
                            await store.load()
                        }
                    }
                    .sheet(isPresented: $isCreateClassSheetPresented) {
                        CreateFirstClassSheet(store: store)
                    }
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(CubbyTheme.groupedBackground)
            }
        }
        .compactTabNavigationTitle("Class")
    }

    @ViewBuilder
    private func content(store: ClassStore) -> some View {
        VStack(spacing: 0) {
            Picker("Class Section", selection: $environment.selectedClassSegment) {
                ForEach(ClassSegment.allCases) { segment in
                    Text(segment.title)
                        .tag(segment)
                }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(CubbyTheme.groupedBackground)
            .accessibilityIdentifier("cubby.class.segmentPicker")

            Divider()

            if store.isLoading && store.notesView == nil {
                ProgressView("Loading Class…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(CubbyTheme.groupedBackground)
            } else if store.notesView == nil, let errorMessage = store.errorMessage {
                ContentUnavailableView {
                    Label("Couldn’t Load Class", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(errorMessage)
                } actions: {
                    Button("Try Again") {
                        Task { await store.load() }
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CubbyTheme.emerald)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(CubbyTheme.groupedBackground)
                .accessibilityIdentifier("cubby.class.errorState")
            } else if store.hasNoClasses {
                emptyClassSetupPrompt
            } else {
                switch environment.selectedClassSegment {
                case .notes:
                    ClassNotesViewContent(store: store)
                case .photos:
                    if let photosStore = environment.classPhotosStore {
                        ClassPhotosViewContent(
                            store: photosStore,
                            classStore: store,
                            environment: environment
                        )
                    } else {
                        ProgressView()
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                case .roster:
                    ClassRosterViewContent(store: store, environment: environment)
                }
            }
        }
        .background(CubbyTheme.groupedBackground)
        .toolbar {
            if environment.selectedClassSegment == .roster && store.hasMultipleActiveClasses {
                #if os(iOS)
                ToolbarItem(placement: .topBarLeading) {
                    rosterOverflowMenu(store: store)
                }
                #else
                ToolbarItem(placement: .automatic) {
                    rosterOverflowMenu(store: store)
                }
                #endif
            }
        }
    }

    private func rosterOverflowMenu(store: ClassStore) -> some View {
        Menu {
            Menu("Switch Class") {
                ForEach(store.activeClasses, id: \.id) { cls in
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        Task {
                            await store.selectClass(id: cls.id)
                            await environment.classPhotosStore?.syncSelectedClassId(cls.id)
                        }
                    } label: {
                        if cls.id == store.selectedClass?.id {
                            Label(cls.name, systemImage: "checkmark")
                        } else {
                            Text(cls.name)
                        }
                    }
                }
            }
        } label: {
            Image(systemName: "ellipsis.circle")
                .font(.body)
                .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel("Roster options")
        .accessibilityIdentifier("cubby.class.rosterOverflowMenu")
    }

    private var emptyClassSetupPrompt: some View {
        ScrollView {
            VStack(spacing: 18) {
                Image(systemName: "person.2.crop.square.stack")
                    .font(.system(size: 44))
                    .foregroundStyle(CubbyTheme.emerald)
                    .padding(.top, 24)

                VStack(spacing: 8) {
                    Text("No Class Yet")
                        .font(.title3.weight(.semibold))
                    Text(
                        "Pair with your MacBook to sync your roster, observations, and Monthly Reports — or create a Class here to start capturing notes right away."
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                }
                .padding(.horizontal, 12)

                VStack(spacing: 10) {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        let isPaired = environment.syncStore?.isPaired ?? false
                        environment.activeQRPairingMode = isPaired ? .schoolWiFiReconnect : .initialPairing
                    } label: {
                        Label("Pair with MacBook", systemImage: "qrcode.viewfinder")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CubbyTheme.emerald)
                    .accessibilityIdentifier("cubby.class.pairWithMacButton")

                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        isCreateClassSheetPresented = true
                    } label: {
                        Label("Create Class", systemImage: "plus")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("cubby.class.createFirstClassButton")
                }
                .padding(.horizontal, 16)
            }
            .padding(20)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(CubbyTheme.groupedBackground)
        .accessibilityIdentifier("cubby.class.emptySetupPrompt")
    }
}

private struct CreateFirstClassSheet: View {
    let store: ClassStore
    @Environment(\.dismiss) private var dismiss

    @State private var className = ""
    @State private var academicYear = ""
    @State private var studentNamesText = ""
    @State private var isSaving = false
    @State private var errorMessage: String?

    private var parsedStudentNames: [String] {
        studentNamesText
            .components(separatedBy: CharacterSet(charactersIn: "\n,"))
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Class") {
                    TextField("Class name (e.g. K2 Bears)", text: $className)
                        .accessibilityIdentifier("cubby.class.createNameField")
                    TextField("Academic year (optional)", text: $academicYear)
                }

                Section {
                    TextField(
                        "One student per line or comma-separated (optional)",
                        text: $studentNamesText,
                        axis: .vertical
                    )
                    .lineLimit(3...8)
                } header: {
                    Text("Initial Students")
                } footer: {
                    Text("You can edit full roster details, avatars, and report sections on your MacBook.")
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("New Class")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        Task { await submit() }
                    }
                    .disabled(className.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isSaving)
                }
            }
        }
    }

    private func submit() async {
        isSaving = true
        errorMessage = nil
        defer { isSaving = false }
        do {
            let trimmedYear = academicYear.trimmingCharacters(in: .whitespacesAndNewlines)
            try await store.createInitialClass(
                name: className,
                academicYear: trimmedYear.isEmpty ? nil : trimmedYear,
                initialStudentNames: parsedStudentNames
            )
            CubbyTheme.triggerSuccessHaptic()
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
