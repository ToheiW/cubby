#if canImport(UIKit)
import CubbyShareStaging
import Observation
import os
import SwiftUI
import UIKit

public enum ShareSheetState: Equatable, Sendable {
    case staging(itemCount: Int)
    case completed(stagedCount: Int, failedCount: Int)
    case failed(message: String)
}

@Observable
public final class ShareSheetModel {
    public private(set) var state: ShareSheetState = .staging(itemCount: 0)

    public init() {}

    public func begin(itemCount: Int) {
        state = .staging(itemCount: itemCount)
    }

    public func complete(summary: ShareExtensionIngestSummary) {
        if summary.stagedManifests.isEmpty && summary.failedCount > 0 {
            state = .failed(message: "Could not copy the shared file into Cubby Inbox.")
        } else {
            state = .completed(
                stagedCount: summary.stagedManifests.count,
                failedCount: summary.failedCount
            )
        }
    }

    public func fail(message: String) {
        state = .failed(message: message)
    }
}

public struct CubbyShareSheetView: View {
    public let model: ShareSheetModel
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

    public init(model: ShareSheetModel, onDone: @escaping () -> Void) {
        self.model = model
        self.onDone = onDone
    }

    public var body: some View {
        NavigationStack {
            VStack(spacing: 16) {
                switch model.state {
                case .staging(let itemCount):
                    ProgressView()
                        .controlSize(.large)
                        .tint(cubbyEmerald)
                    Text(itemCount <= 1 ? "Saving to Cubby Inbox..." : "Saving \(itemCount) files to Cubby Inbox...")
                        .font(.headline)
                        .multilineTextAlignment(.center)
                    Text("Files are staged locally with zero cloud upload.")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)

                case .completed(let stagedCount, let failedCount):
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 44))
                        .foregroundStyle(cubbyEmerald)
                        .accessibilityHidden(true)
                    Text(stagedCount == 1 ? "Saved to Cubby Inbox" : "Saved \(stagedCount) files to Cubby Inbox")
                        .font(.headline)
                        .multilineTextAlignment(.center)
                    if failedCount > 0 {
                        Text("\(failedCount) unsupported attachment(s) could not be imported.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    } else {
                        Text("Open Cubby to file or attach them to a lesson.")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    }

                case .failed(let message):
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
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(.systemGroupedBackground))
            .navigationTitle("Cubby")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done", action: onDone)
                        .tint(cubbyEmerald)
                }
            }
        }
    }
}

/// Root `UIViewController` for `CubbyShareExtension` (100% pure Swift, zero `CubbyCore.xcframework`
/// linkage).
open class CubbyShareRootViewController: UIViewController {
    private let model = ShareSheetModel()
    private let appGroupIdentifier: String
    private var hasStartedIngestion = false
    private var ingestionTask: Task<Void, Never>?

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
            rootView: CubbyShareSheetView(model: model) { [weak self] in
                self?.finishExtension()
            }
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
        let attachmentCount = items.reduce(0) { $0 + ($1.attachments?.count ?? 0) }
        model.begin(itemCount: attachmentCount)

        ingestionTask = Task { [weak self] in
            guard let self else { return }
            do {
                let store = try ShareStagingStore.appGroup(identifier: appGroupIdentifier)
                let ingestor = ShareExtensionIngestor(store: store)
                let summary = await ingestor.ingest(extensionItems: items)
                model.complete(summary: summary)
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

    override open func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        ingestionTask?.cancel()
    }

    private func finishExtension() {
        ingestionTask?.cancel()
        extensionContext?.completeRequest(returningItems: nil)
    }
}
#endif
