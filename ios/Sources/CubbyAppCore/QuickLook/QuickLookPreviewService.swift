import CubbyClient
import Foundation
import Observation
import os
import SwiftUI

#if canImport(QuickLook)
import QuickLook
#endif

#if canImport(UIKit)
import UIKit
#endif

public nonisolated enum QuickLookPreviewError: Error, Equatable, Sendable, LocalizedError {
    case emptyPath
    case pathEscapesPrivateVault(String)
    case fileNotFound(String)
    case directoryNotPreviewable(String)

    public var errorDescription: String? {
        switch self {
        case .emptyPath:
            return "This Asset does not have a local file available to preview."
        case .pathEscapesPrivateVault:
            return "Refused to open file outside the private Cubby Vault."
        case .fileNotFound(let name):
            return "Local file '\(name)' could not be found on this iPhone."
        case .directoryNotPreviewable(let name):
            return "'\(name)' is a folder and cannot be opened in Quick Look."
        }
    }
}

/// Resolves and validates local **Asset** and **Inbox** file URLs strictly inside the private
/// `Application Support` **Vault** for instant offline iOS Quick Look (`ADR-0016`, Ticket 10).
///
/// Rejects path traversal and symlinks escaping the private Vault, preserves original file
/// extensions (`.pdf`, `.docx`, `.pptx`, `.xlsx`, images), and requires zero internet access.
public nonisolated enum QuickLookPreviewService: Sendable {
    public static func validateAndResolveFileURL(
        localFilePath: String,
        vaultURL: URL,
        expectedFilename: String? = nil
    ) throws -> URL {
        return try validateAndResolveFileURL(
            localFilePath: localFilePath,
            allowedRootURL: vaultURL,
            expectedFilename: expectedFilename
        )
    }

    public static func validateAndResolveFileURL(
        localFilePath: String,
        allowedRootURL: URL,
        expectedFilename: String? = nil
    ) throws -> URL {
        let trimmed = localFilePath.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw QuickLookPreviewError.emptyPath
        }

        let fileManager = FileManager.default
        let candidateURL = URL(fileURLWithPath: trimmed).standardizedFileURL
        let canonicalRootURL = allowedRootURL.resolvingSymlinksInPath().standardizedFileURL
        let canonicalFileURL = candidateURL.resolvingSymlinksInPath().standardizedFileURL

        let rootPrefix = canonicalRootURL.path.hasSuffix("/")
            ? canonicalRootURL.path
            : canonicalRootURL.path + "/"

        guard canonicalFileURL.path.hasPrefix(rootPrefix) else {
            CubbyLog.storage.error(
                "Blocked Quick Look / media file outside allowed storage root filename=\(candidateURL.lastPathComponent, privacy: .private)"
            )
            throw QuickLookPreviewError.pathEscapesPrivateVault(candidateURL.lastPathComponent)
        }

        var isDirectory: ObjCBool = false
        guard fileManager.fileExists(atPath: canonicalFileURL.path, isDirectory: &isDirectory) else {
            throw QuickLookPreviewError.fileNotFound(candidateURL.lastPathComponent)
        }
        guard !isDirectory.boolValue else {
            throw QuickLookPreviewError.directoryNotPreviewable(candidateURL.lastPathComponent)
        }

        _ = expectedFilename
        return canonicalFileURL
    }
}

/// `@Observable` `@MainActor` coordinator driving native offline Quick Look presentation across
/// all tabs, modal sheets, and **Gemini** result cards.
@Observable
public final class QuickLookPreviewStore {
    public var activePreviewURL: URL?
    public private(set) var activeTitle: String?
    public private(set) var errorMessage: String?

    public init() {}

    @discardableResult
    public func present(
        localFilePath: String?,
        title: String,
        vaultURL: URL,
        expectedFilename: String? = nil
    ) -> Bool {
        guard let localFilePath else {
            errorMessage = QuickLookPreviewError.emptyPath.localizedDescription
            return false
        }
        do {
            let resolvedURL = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: localFilePath,
                vaultURL: vaultURL,
                expectedFilename: expectedFilename
            )
            errorMessage = nil
            activeTitle = title
            activePreviewURL = resolvedURL
            CubbyLog.ui.info(
                "Presenting offline Quick Look ext=\(resolvedURL.pathExtension, privacy: .public)"
            )
            return true
        } catch {
            CubbyLog.ui.error(
                "Failed resolving Quick Look file: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            return false
        }
    }

    @discardableResult
    public func presentLocalFile(
        localFilePath: String?,
        title: String,
        allowedRootURL: URL,
        expectedFilename: String? = nil
    ) -> Bool {
        guard let localFilePath else {
            errorMessage = QuickLookPreviewError.emptyPath.localizedDescription
            return false
        }
        do {
            let resolvedURL = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: localFilePath,
                allowedRootURL: allowedRootURL,
                expectedFilename: expectedFilename
            )
            errorMessage = nil
            activeTitle = title
            activePreviewURL = resolvedURL
            CubbyLog.ui.info(
                "Presenting offline Quick Look local preview ext=\(resolvedURL.pathExtension, privacy: .public)"
            )
            return true
        } catch {
            CubbyLog.ui.error(
                "Failed resolving local Quick Look preview: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            return false
        }
    }

    @discardableResult
    public func presentAsset(assetId: String, client: CubbyClient) async -> Bool {
        do {
            let detail = try await client.assetDetail(assetId: assetId)
            return present(
                localFilePath: detail.asset.localFilePath,
                title: detail.asset.title,
                vaultURL: client.vaultURL,
                expectedFilename: detail.asset.filename
            )
        } catch {
            CubbyLog.ui.error(
                "Failed loading Asset for Quick Look assetId=\(assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            return false
        }
    }

    public func dismiss() {
        activePreviewURL = nil
        activeTitle = nil
    }

    public func clearError() {
        errorMessage = nil
    }
}

#if canImport(UIKit) && canImport(QuickLook)
/// Keep Quick Look's navigation and toolbars inside the space above the mini-player.
private struct AudioFilePreview: UIViewControllerRepresentable {
    let controller: QLPreviewController
    let close: () -> Void

    func makeUIViewController(context: Context) -> UINavigationController {
        controller.navigationItem.leftBarButtonItem = UIBarButtonItem(
            systemItem: .done, primaryAction: UIAction { [close] _ in close() }
        )
        return UINavigationController(rootViewController: controller)
    }

    func updateUIViewController(_ navigation: UINavigationController, context: Context) {}
}

/// Presents `QLPreviewController` and error alerts from the active foreground scene's topmost
/// `UIViewController` so Quick Look works reliably both from root tabs AND from inside open
/// modal sheets (`LessonDetailView`, `AssetDetailView`, `PrepChecklistSheetView`,
/// `InboxTriageSheetView`).
private final class TopmostQuickLookPresenter: NSObject, QLPreviewControllerDataSource,
    QLPreviewControllerDelegate
{
    private var currentURL: URL?
    private weak var presentedPreviewController: QLPreviewController?
    private weak var presentedModal: UIViewController?
    private var onDismiss: (() -> Void)?

    func syncPreview(url: URL?, audio: AudioPlayerStore?, onDismiss: @escaping () -> Void) {
        self.onDismiss = onDismiss

        if let url {
            if currentURL == url, presentedPreviewController != nil {
                return
            }
            currentURL = url

            if let existing = presentedPreviewController, presentedModal?.presentingViewController != nil {
                existing.reloadData()
                return
            }

            guard let presenter = Self.topmostViewController() else {
                CubbyLog.ui.error("Unable to locate topmost UIViewController for Quick Look")
                return
            }

            let controller = QLPreviewController()
            controller.dataSource = self
            controller.delegate = self
            presentedPreviewController = controller
            let modal: UIViewController
            if let audio, audio.isVisible {
                let preview = AudioFilePreview(controller: controller, close: onDismiss)
                modal = UIHostingController(rootView: VStack(spacing: 0) {
                    preview
                    AudioMiniPlayerBar(store: audio)
                })
                // Keep the presenting SwiftUI view observing the preview binding for Done.
                modal.modalPresentationStyle = .overFullScreen
            } else {
                modal = controller
            }
            presentedModal = modal
            presenter.present(modal, animated: true)
        } else {
            currentURL = nil
            presentedModal?.dismiss(animated: true)
            presentedModal = nil
            presentedPreviewController = nil
        }
    }

    func presentErrorAlert(message: String, onDismiss: @escaping () -> Void) {
        guard let presenter = Self.topmostViewController() else {
            onDismiss()
            return
        }
        let alert = UIAlertController(
            title: "Preview Unavailable",
            message: message,
            preferredStyle: .alert
        )
        alert.addAction(
            UIAlertAction(title: "OK", style: .cancel) { _ in
                onDismiss()
            }
        )
        presenter.present(alert, animated: true)
    }

    // MARK: - QLPreviewControllerDataSource

    func numberOfPreviewItems(in controller: QLPreviewController) -> Int {
        currentURL == nil ? 0 : 1
    }

    func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> any QLPreviewItem {
        guard let url = currentURL else {
            preconditionFailure("QLPreviewController requested item when no preview URL is active")
        }
        return url as NSURL
    }

    // MARK: - QLPreviewControllerDelegate

    func previewControllerDidDismiss(_ controller: QLPreviewController) {
        if presentedPreviewController === controller {
            presentedPreviewController = nil
            currentURL = nil
            onDismiss?()
        }
    }

    private static func topmostViewController() -> UIViewController? {
        let scenes = UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
        let activeScene = scenes.first(where: { $0.activationState == .foregroundActive })
            ?? scenes.first(where: { $0.activationState == .foregroundInactive })
            ?? scenes.first
        let keyWindow = activeScene?.windows.first(where: \.isKeyWindow)
            ?? activeScene?.windows.first
        guard var top = keyWindow?.rootViewController else {
            return nil
        }
        while let presented = top.presentedViewController, !presented.isBeingDismissed {
            top = presented
        }
        return top
    }
}
#endif

/// View modifier wiring native offline Quick Look (`QLPreviewController` from topmost VC on iOS;
/// `.quickLookPreview` on macOS) to `QuickLookPreviewStore`.
public struct CubbyQuickLookModifier: ViewModifier {
    @Bindable public var store: QuickLookPreviewStore

    #if canImport(UIKit) && canImport(QuickLook)
    @State private var iosPresenter = TopmostQuickLookPresenter()
    #endif

    private let audio: AudioPlayerStore?

    public init(store: QuickLookPreviewStore, audio: AudioPlayerStore? = nil) {
        self.audio = audio
        self.store = store
    }

    public func body(content: Content) -> some View {
        #if canImport(UIKit) && canImport(QuickLook)
        content
            .onChange(of: store.activePreviewURL) { _, newURL in
                iosPresenter.syncPreview(url: newURL, audio: audio) { [store] in
                    store.dismiss()
                }
            }
            .onChange(of: store.errorMessage) { _, newMessage in
                guard let newMessage else { return }
                iosPresenter.presentErrorAlert(message: newMessage) {
                    store.clearError()
                }
            }
        #elseif canImport(QuickLook)
        content
            .quickLookPreview($store.activePreviewURL)
            .alert(
                "Preview Unavailable",
                isPresented: Binding(
                    get: { store.errorMessage != nil },
                    set: { isPresented in
                        if !isPresented { store.clearError() }
                    }
                )
            ) {
                Button("OK", role: .cancel) {
                    store.clearError()
                }
            } message: {
                if let errorMessage = store.errorMessage {
                    Text(errorMessage)
                }
            }
        #else
        content
        #endif
    }
}

public extension View {
    func cubbyQuickLook(store: QuickLookPreviewStore, audio: AudioPlayerStore? = nil) -> some View {
        modifier(CubbyQuickLookModifier(store: store, audio: audio))
    }
}
