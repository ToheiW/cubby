#if canImport(UIKit)
import CubbyShareStaging
import Observation
import os
import SwiftUI
import UIKit

public struct CubbyShareSheetView: View {
    public let model: ShareSheetModel
    public let onConfirmDestination: (ShareStagingDestination) -> Void
    public let onDone: () -> Void

    /// Marked `nonisolated` so the dynamic `UIColor` provider closure does not inherit
    /// `@MainActor` isolation and trap when SwiftUI's `AsyncRenderer` resolves colors off-main.
    private nonisolated var cubbyEmerald: Color {
        Color(uiColor: UIColor { traits in
            if traits.userInterfaceStyle == .dark {
                return UIColor(red: 0.522, green: 0.686, blue: 0.784, alpha: 1.0)
            }
            return UIColor(red: 0.294, green: 0.447, blue: 0.541, alpha: 1.0)
        })
    }

    public init(
        model: ShareSheetModel,
        onConfirmDestination: @escaping (ShareStagingDestination) -> Void = { _ in },
        onDone: @escaping () -> Void
    ) {
        self.model = model
        self.onConfirmDestination = onConfirmDestination
        self.onDone = onDone
    }

    private var isClassroomSelected: Bool {
        if case .classroomPhoto = model.selectedDestination {
            return true
        }
        return false
    }

    private var selectedDestinationLabel: String {
        switch model.selectedDestination {
        case .inbox:
            return "Cubby Inbox"
        case .classroomPhoto(let activityId):
            if let activityId,
               let activity = model.recentActivities.first(where: { $0.id == activityId })
            {
                return activity.name
            }
            return "Classroom Photos (Unassigned)"
        }
    }

    public var body: some View {
        NavigationStack {
            Group {
                switch model.state {
                case .choosingDestination(let itemCount):
                    destinationPickerView(itemCount: itemCount)

                case .staging(let itemCount, let destination):
                    let targetTitle = destination == .inbox ? "Cubby Inbox" : "Classroom Photos"
                    VStack(spacing: 16) {
                        ProgressView()
                            .controlSize(.large)
                            .tint(cubbyEmerald)
                        Text(
                            itemCount <= 1
                                ? "Saving to \(targetTitle)..."
                                : "Saving \(itemCount) items to \(targetTitle)..."
                        )
                        .font(.headline)
                        .multilineTextAlignment(.center)
                        Text("Files are staged locally with zero cloud upload.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }
                    .padding(24)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)

                case .completed(let stagedCount, let failedCount, let destination):
                    let targetTitle = destination == .inbox ? "Cubby Inbox" : "Classroom Photos"
                    VStack(spacing: 16) {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 44))
                            .foregroundStyle(cubbyEmerald)
                            .accessibilityHidden(true)
                        Text(
                            stagedCount == 1
                                ? "Saved to \(targetTitle)"
                                : "Saved \(stagedCount) photos to \(targetTitle)"
                        )
                        .font(.headline)
                        .multilineTextAlignment(.center)
                        if failedCount > 0 {
                            Text("\(failedCount) unsupported attachment(s) could not be imported.")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                                .multilineTextAlignment(.center)
                        } else {
                            Text("Open Cubby to finish filing or tagging.")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                                .multilineTextAlignment(.center)
                        }
                    }
                    .padding(24)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)

                case .failed(let message):
                    VStack(spacing: 16) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .font(.system(size: 40))
                            .foregroundStyle(.orange)
                            .accessibilityHidden(true)
                        Text("Unable to Save")
                            .font(.headline)
                        Text(message)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }
                    .padding(24)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .background(Color(.systemGroupedBackground))
            .navigationTitle("Cubby")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if case .choosingDestination = model.state {
                        Button("Cancel", action: onDone)
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if case .choosingDestination = model.state {
                        Button("Save") {
                            onConfirmDestination(model.selectedDestination)
                        }
                        .fontWeight(.semibold)
                        .tint(cubbyEmerald)
                    } else {
                        Button("Done", action: onDone)
                            .tint(cubbyEmerald)
                    }
                }
            }
        }
    }

    private func destinationPickerView(itemCount: Int) -> some View {
        List {
            Section {
                Picker(
                    "Destination",
                    selection: Binding(
                        get: { isClassroomSelected },
                        set: { useClassroom in
                            if useClassroom {
                                model.selectClassroomPhotos(activityId: model.selectedClassroomActivityId)
                            } else {
                                model.selectInboxDestination()
                            }
                        }
                    )
                ) {
                    Text("Classroom Photos").tag(true)
                    Text("Cubby Inbox").tag(false)
                }
                .pickerStyle(.segmented)
                .listRowInsets(EdgeInsets(top: 10, leading: 16, bottom: 10, trailing: 16))
            } header: {
                Text(itemCount == 1 ? "1 Photo Selected" : "\(itemCount) Photos Selected")
            }

            if isClassroomSelected {
                Section("Photo Activity") {
                    destinationRow(
                        title: "Unassigned",
                        subtitle: "File into an Activity later",
                        isSelected: model.selectedDestination == .classroomPhoto(activityId: nil)
                    ) {
                        model.selectClassroomPhotos(activityId: nil)
                    }

                    ForEach(model.recentActivities) { activity in
                        destinationRow(
                            title: activity.name,
                            subtitle: [activity.categoryLabel, activity.activityDate]
                                .compactMap { $0 }
                                .joined(separator: " · "),
                            isSelected: model.selectedDestination == .classroomPhoto(activityId: activity.id)
                        ) {
                            model.selectClassroomPhotos(activityId: activity.id)
                        }
                    }
                }
            } else {
                Section {
                    Label(
                        "Saves to Cubby Inbox for filing into Assets later.",
                        systemImage: "tray.and.arrow.down"
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                }
            }

            Section {
                Button {
                    onConfirmDestination(model.selectedDestination)
                } label: {
                    Text("Save to \(selectedDestinationLabel)")
                        .font(.headline)
                        .frame(maxWidth: .infinity, minHeight: 34)
                }
                .tint(cubbyEmerald)
            }
        }
    }

    private func destinationRow(
        title: String,
        subtitle: String?,
        isSelected: Bool,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.body.weight(isSelected ? .semibold : .regular))
                        .foregroundStyle(.primary)
                    if let subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer()
                if isSelected {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(cubbyEmerald)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// Root `UIViewController` for `CubbyShareExtension` (100% pure Swift, zero `CubbyCore.xcframework`
/// linkage).
open class CubbyShareRootViewController: UIViewController {
    private let model = ShareSheetModel()
    private let appGroupIdentifier: String
    private var hasStartedIngestion = false
    private var ingestionTask: Task<Void, Never>?
    private var pendingExtensionItems: [NSExtensionItem] = []

    public init(appGroupIdentifier: String = ShareStagingConstants.defaultAppGroupIdentifier) {
        self.appGroupIdentifier = appGroupIdentifier
        super.init(nibName: nil, bundle: nil)
    }

    override public init(nibName nibNameOrNil: String?, bundle nibBundleOrNil: Bundle?) {
        self.appGroupIdentifier = ShareStagingConstants.defaultAppGroupIdentifier
        super.init(nibName: nibNameOrNil, bundle: nibBundleOrNil)
    }

    public required init?(coder: NSCoder) {
        self.appGroupIdentifier = ShareStagingConstants.defaultAppGroupIdentifier
        super.init(coder: coder)
    }

    override open func viewDidLoad() {
        super.viewDidLoad()
        let hostingController = UIHostingController(
            rootView: CubbyShareSheetView(
                model: model,
                onConfirmDestination: { [weak self] destination in
                    self?.startStaging(destination: destination)
                },
                onDone: { [weak self] in
                    self?.finishExtension()
                }
            )
        )
        addChild(hostingController)
        hostingController.view.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(hostingController.view)
        NSLayoutConstraint.activate([
            hostingController.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            hostingController.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            hostingController.view.topAnchor.constraint(equalTo: view.topAnchor),
            hostingController.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        hostingController.didMove(toParent: self)
    }

    override open func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !hasStartedIngestion else { return }
        hasStartedIngestion = true

        let items = (extensionContext?.inputItems as? [NSExtensionItem]) ?? []
        pendingExtensionItems = items
        let attachmentCount = items.reduce(0) { $0 + ($1.attachments?.count ?? 0) }
        let batchKind = ShareExtensionIngestor.classifyBatch(extensionItems: items)

        guard let store = try? ShareStagingStore.appGroup(identifier: appGroupIdentifier) else {
            CubbyLog.shareExtension.warning(
                "App Group container unavailable for Share Extension; use Open in Cubby or Shortcut import instead."
            )
            model.fail(
                message: "Shared App Group storage is not available on this build. Use Open in Cubby or the Import Classroom Photos Shortcut instead."
            )
            return
        }

        let snapshot = store.readRecentActivitiesSnapshot()
        model.presentInitialRoute(
            batchKind: batchKind,
            itemCount: attachmentCount,
            snapshot: snapshot
        )

        if case .nonImageOrMixed = batchKind {
            startStaging(destination: .inbox, store: store)
        }
    }

    override open func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        ingestionTask?.cancel()
    }

    private func startStaging(
        destination: ShareStagingDestination,
        store preloadedStore: ShareStagingStore? = nil
    ) {
        model.beginStaging()
        let items = pendingExtensionItems
        let identifier = appGroupIdentifier

        ingestionTask?.cancel()
        ingestionTask = Task { [weak self] in
            guard let self else { return }
            do {
                let store = try preloadedStore ?? ShareStagingStore.appGroup(identifier: identifier)
                let ingestor = ShareExtensionIngestor(store: store)
                let summary = await ingestor.ingest(
                    extensionItems: items,
                    destination: destination
                )
                model.complete(summary: summary, destination: destination)
                if !summary.stagedManifests.isEmpty && summary.failedCount == 0 {
                    try? await Task.sleep(for: .milliseconds(750))
                    if !Task.isCancelled {
                        finishExtension()
                    }
                }
            } catch {
                CubbyLog.shareExtension.error(
                    "Share Extension failed: \(error.localizedDescription, privacy: .public)"
                )
                model.fail(message: error.localizedDescription)
            }
        }
    }

    private func finishExtension() {
        ingestionTask?.cancel()
        extensionContext?.completeRequest(returningItems: nil)
    }
}
#endif
