import CubbyShareStaging
import Foundation
import os
import UniformTypeIdentifiers

public struct ShareExtensionIngestSummary: Equatable, Sendable {
    public let stagedManifests: [ShareStagingManifest]
    public let failedCount: Int

    public init(stagedManifests: [ShareStagingManifest], failedCount: Int) {
        self.stagedManifests = stagedManifests
        self.failedCount = failedCount
    }
}

public enum ShareBatchContentKind: Equatable, Sendable {
    case imageOnly
    case nonImageOrMixed
}

/// Thin OS seam over `NSItemProvider`'s file-representation API so `ShareExtensionIngestor` uses
/// real `NSItemProvider.loadFileRepresentation(forTypeIdentifier:)` on iOS while unit tests can
/// verify callback-scoped temporary URL copying deterministically without macOS sandbox-extension
/// daemon dependencies.
public protocol ShareFileRepresentationProvider: AnyObject {
    var suggestedName: String? { get }
    var registeredTypeIdentifiers: [String] { get }
    func hasItemConformingToTypeIdentifier(_ typeIdentifier: String) -> Bool
    @discardableResult
    func loadFileRepresentation(
        forTypeIdentifier typeIdentifier: String,
        completionHandler: @escaping @Sendable (URL?, (any Error)?) -> Void
    ) -> Progress
}

extension NSItemProvider: ShareFileRepresentationProvider {}

/// Ordered list of file UTTypes accepted from iOS Share Sheets (WeChat, Safari, Files, Mail).
public enum ShareExtensionSupportedTypes: Sendable {
    public static let preferredTypeIdentifiers: [String] = [
        UTType.pdf.identifier,
        "org.openxmlformats.wordprocessingml.document",
        "com.microsoft.word.doc",
        "org.openxmlformats.presentationml.presentation",
        "com.microsoft.powerpoint.ppt",
        "org.openxmlformats.spreadsheetml.sheet",
        "com.microsoft.excel.xls",
        UTType.presentation.identifier,
        UTType.spreadsheet.identifier,
        UTType.audio.identifier,
        UTType.mpeg4Audio.identifier,
        UTType.mp3.identifier,
        UTType.wav.identifier,
        UTType.image.identifier,
        UTType.png.identifier,
        UTType.jpeg.identifier,
        UTType.heic.identifier,
        UTType.rtf.identifier,
        UTType.plainText.identifier,
        UTType.fileURL.identifier,
        UTType.data.identifier,
    ]
}

/// Pure-Swift Share Extension ingestor (zero `CubbyCoreFFI` / `CubbyCore.xcframework` linkage).
///
/// Streams incoming attachments via `NSItemProvider.loadFileRepresentation(forTypeIdentifier:)`
/// and copies them disk-to-disk inside `autoreleasepool` into `<AppGroup>/ShareStaging/<uuid>/`
/// without ever reading file payloads into memory (`Data`), honoring cooperative cancellation.
public struct ShareExtensionIngestor: Sendable {
    public let store: ShareStagingStore

    public init(store: ShareStagingStore) {
        self.store = store
    }

    public func ingest(
        extensionItems: [NSExtensionItem],
        destination: ShareStagingDestination = .inbox
    ) async -> ShareExtensionIngestSummary {
        let providers = extensionItems.flatMap { $0.attachments ?? [] }
        return await ingest(itemProviders: providers, destination: destination)
    }

    public func ingest(
        itemProviders: [NSItemProvider],
        destination: ShareStagingDestination = .inbox
    ) async -> ShareExtensionIngestSummary {
        await ingest(providers: itemProviders, destination: destination)
    }

    public func ingest(
        providers: [any ShareFileRepresentationProvider],
        destination: ShareStagingDestination = .inbox
    ) async -> ShareExtensionIngestSummary {
        var manifests: [ShareStagingManifest] = []
        var failedCount = 0

        for provider in providers {
            if Task.isCancelled {
                CubbyLog.shareExtension.info("Share ingestion cancelled before next attachment")
                break
            }

            guard let typeIdentifier = Self.preferredTypeIdentifier(for: provider) else {
                CubbyLog.shareExtension.warning(
                    "Skipping attachment with no supported file representation"
                )
                failedCount += 1
                continue
            }

            let suggestedName = provider.suggestedName
            do {
                let manifest = try await Self.stageFileRepresentation(
                    from: provider,
                    typeIdentifier: typeIdentifier,
                    suggestedName: suggestedName,
                    destination: destination,
                    store: store
                )
                manifests.append(manifest)
            } catch is CancellationError {
                CubbyLog.shareExtension.info("Share ingestion cancelled mid-attachment")
                break
            } catch {
                failedCount += 1
                CubbyLog.shareExtension.error(
                    "Failed staging attachment type=\(typeIdentifier, privacy: .public): \(error.localizedDescription, privacy: .public)"
                )
            }
        }

        if !manifests.isEmpty {
            ShareStagingDarwinNotifier.postStagingUpdated(
                notificationName: store.darwinNotificationName
            )
            CubbyLog.shareExtension.info(
                "Completed share batch staged=\(manifests.count, privacy: .public) failed=\(failedCount, privacy: .public)"
            )
        }

        return ShareExtensionIngestSummary(
            stagedManifests: manifests,
            failedCount: failedCount
        )
    }

    public static func preferredTypeIdentifier(
        for provider: any ShareFileRepresentationProvider
    ) -> String? {
        for identifier in ShareExtensionSupportedTypes.preferredTypeIdentifiers {
            if provider.hasItemConformingToTypeIdentifier(identifier) {
                return identifier
            }
        }
        return provider.registeredTypeIdentifiers.first
    }

    public static func classifyBatch(
        extensionItems: [NSExtensionItem]
    ) -> ShareBatchContentKind {
        let providers = extensionItems.flatMap { $0.attachments ?? [] }
        return classifyBatch(providers: providers)
    }

    public static func classifyBatch(
        providers: [any ShareFileRepresentationProvider]
    ) -> ShareBatchContentKind {
        guard !providers.isEmpty else {
            return .nonImageOrMixed
        }
        return providers.allSatisfy(isImageProvider) ? .imageOnly : .nonImageOrMixed
    }

    public static func isImageProvider(_ provider: any ShareFileRepresentationProvider) -> Bool {
        if let preferred = preferredTypeIdentifier(for: provider),
           isImageTypeIdentifier(preferred, suggestedName: provider.suggestedName)
        {
            return true
        }
        return provider.registeredTypeIdentifiers.contains {
            isImageTypeIdentifier($0, suggestedName: provider.suggestedName)
        }
    }

    private static let knownImageTypeIdentifiers: Set<String> = [
        UTType.image.identifier,
        UTType.jpeg.identifier,
        UTType.png.identifier,
        UTType.heic.identifier,
        UTType.heif.identifier,
        UTType.webP.identifier,
        UTType.gif.identifier,
        UTType.tiff.identifier,
        UTType.bmp.identifier,
        UTType.rawImage.identifier,
        "public.heic",
        "public.heif",
        "com.apple.live-photo",
    ]

    private static let knownImageExtensions: Set<String> = [
        "jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "tif", "tiff", "bmp", "dng",
    ]

    private static func isImageTypeIdentifier(
        _ typeIdentifier: String,
        suggestedName: String?
    ) -> Bool {
        if knownImageTypeIdentifiers.contains(typeIdentifier) {
            return true
        }
        if let utType = UTType(typeIdentifier), utType.conforms(to: .image) {
            return true
        }
        if typeIdentifier == UTType.fileURL.identifier || typeIdentifier == UTType.data.identifier,
           let suggestedName
        {
            let ext = (suggestedName as NSString).pathExtension.lowercased()
            if !ext.isEmpty {
                if knownImageExtensions.contains(ext) {
                    return true
                }
                if let extType = UTType(filenameExtension: ext), extType.conforms(to: .image) {
                    return true
                }
            }
        }
        return false
    }

    private nonisolated struct ContinuationState: Sendable {
        var continuation: CheckedContinuation<ShareStagingManifest, Error>?
        var cancelled = false
    }

    private nonisolated final class ProgressCancelBox: Sendable {
        private let cancelAction = OSAllocatedUnfairLock<(@Sendable () -> Void)?>(initialState: nil)
        private let cancelled = OSAllocatedUnfairLock<Bool>(initialState: false)

        func setCancelAction(_ action: @escaping @Sendable () -> Void) {
            let shouldCancelNow = cancelled.withLock { $0 }
            if shouldCancelNow {
                action()
                return
            }
            cancelAction.withLock { $0 = action }
            if cancelled.withLock({ $0 }) {
                cancelAction.withLock { stored -> (@Sendable () -> Void)? in
                    let fn = stored
                    stored = nil
                    return fn
                }?()
            }
        }

        func cancel() {
            cancelled.withLock { $0 = true }
            let action = cancelAction.withLock { stored -> (@Sendable () -> Void)? in
                let fn = stored
                stored = nil
                return fn
            }
            action?()
        }
    }

    private static func stageFileRepresentation(
        from provider: any ShareFileRepresentationProvider,
        typeIdentifier: String,
        suggestedName: String?,
        destination: ShareStagingDestination,
        store: ShareStagingStore
    ) async throws -> ShareStagingManifest {
        try Task.checkCancellation()

        let stateLock = OSAllocatedUnfairLock(initialState: ContinuationState())
        let progressBox = ProgressCancelBox()

        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let cancelledBeforeRegister = stateLock.withLock { state -> Bool in
                    if state.cancelled {
                        return true
                    }
                    state.continuation = continuation
                    return false
                }
                if cancelledBeforeRegister {
                    continuation.resume(throwing: CancellationError())
                    return
                }

                let progress = provider.loadFileRepresentation(
                    forTypeIdentifier: typeIdentifier
                ) { tempURL, error in
                    let isAlreadyCancelled = stateLock.withLock { $0.cancelled }
                    if isAlreadyCancelled {
                        return
                    }

                    let result: Result<ShareStagingManifest, Error>
                    if let error {
                        result = .failure(error)
                    } else if let tempURL {
                        // Copy immediately before the OS reclaims `tempURL`, inside
                        // `autoreleasepool` so peak memory stays flat regardless of size.
                        do {
                            let resolvedSuggestedName = Self.resolvedFilename(
                                suggestedName: suggestedName,
                                tempURL: tempURL,
                                typeIdentifier: typeIdentifier
                            )
                            let manifest = try autoreleasepool {
                                try store.stageFile(
                                    from: tempURL,
                                    suggestedFilename: resolvedSuggestedName,
                                    utTypeIdentifier: typeIdentifier,
                                    destination: destination,
                                    postNotification: false
                                )
                            }
                            result = .success(manifest)
                        } catch {
                            result = .failure(error)
                        }
                    } else {
                        result = .failure(
                            ShareStagingError.stagingFailed(
                                "System returned nil temporary file URL for \(typeIdentifier)"
                            )
                        )
                    }

                    let pendingContinuation = stateLock.withLock {
                        state -> CheckedContinuation<ShareStagingManifest, Error>? in
                        let c = state.continuation
                        state.continuation = nil
                        return c
                    }
                    pendingContinuation?.resume(with: result)
                }

                progressBox.setCancelAction { [progress] in
                    progress.cancel()
                }
            }
        } onCancel: {
            progressBox.cancel()
            let pendingContinuation = stateLock.withLock {
                state -> CheckedContinuation<ShareStagingManifest, Error>? in
                state.cancelled = true
                let c = state.continuation
                state.continuation = nil
                return c
            }
            pendingContinuation?.resume(throwing: CancellationError())
        }
    }

    private nonisolated static func resolvedFilename(
        suggestedName: String?,
        tempURL: URL,
        typeIdentifier: String
    ) -> String {
        let baseName = ShareStagingStore.sanitizeFilename(suggestedName, fallbackURL: tempURL)
        let existingExtension = (baseName as NSString).pathExtension
        if !existingExtension.isEmpty {
            return baseName
        }

        let tempExtension = tempURL.pathExtension
        if !tempExtension.isEmpty {
            return "\(baseName).\(tempExtension)"
        }

        if let utType = UTType(typeIdentifier),
           let preferredExt = utType.preferredFilenameExtension,
           !preferredExt.isEmpty
        {
            return "\(baseName).\(preferredExt)"
        }

        return baseName
    }
}
