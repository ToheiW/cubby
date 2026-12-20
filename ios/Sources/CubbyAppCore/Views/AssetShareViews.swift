import CubbyClient
import Foundation
import os
import SwiftUI

#if canImport(UIKit)
import UIKit

/// Presents `UIActivityViewController` and share alerts from the active foreground scene's
/// topmost `UIViewController`, ensuring reliable presentation from root tabs, open modal sheets
/// (`LessonDetailView`, `AssetDetailView`), and nested selection sheets (`AssetShareSelectionSheet`).
private final class TopmostActivitySharePresenter {
    private static let maxTransitionRetries = 10
    private static let transitionRetryDelay: Duration = .milliseconds(50)

    private var currentPayloadID: UUID?
    private weak var presentedActivityController: UIActivityViewController?
    private var onComplete: (() -> Void)?
    private var pendingShareTask: Task<Void, Never>?
    private var pendingAlertTask: Task<Void, Never>?

    func syncShare(payload: AssetSharePayload?, onComplete: @escaping () -> Void) {
        self.onComplete = onComplete

        guard let payload else {
            pendingShareTask?.cancel()
            pendingShareTask = nil
            currentPayloadID = nil
            presentedActivityController?.dismiss(animated: true)
            presentedActivityController = nil
            return
        }

        if currentPayloadID == payload.id,
           (presentedActivityController != nil || pendingShareTask != nil)
        {
            return
        }

        pendingShareTask?.cancel()
        pendingShareTask = nil
        currentPayloadID = payload.id

        presentShareWhenReady(payload: payload, attempt: 0)
    }

    private func presentShareWhenReady(payload: AssetSharePayload, attempt: Int) {
        guard currentPayloadID == payload.id else { return }

        guard let presenter = Self.topmostViewController() else {
            CubbyLog.ui.error("Unable to locate topmost UIViewController for share sheet")
            finishDroppedShare(payloadID: payload.id)
            return
        }

        let isTransitioning = Self.isTransitioning(presenter)
        if isTransitioning {
            guard attempt < Self.maxTransitionRetries else {
                CubbyLog.ui.warning("Timed out waiting for view controller transition before share sheet")
                finishDroppedShare(payloadID: payload.id)
                return
            }
            pendingShareTask = Task { @MainActor [weak self] in
                try? await Task.sleep(for: Self.transitionRetryDelay)
                guard let self, !Task.isCancelled, self.currentPayloadID == payload.id else { return }
                self.pendingShareTask = nil
                self.presentShareWhenReady(payload: payload, attempt: attempt + 1)
            }
            return
        }

        if presenter.presentedViewController != nil {
            CubbyLog.ui.warning("Topmost UIViewController already has a presented view controller; dropping share sheet")
            finishDroppedShare(payloadID: payload.id)
            return
        }

        let controller = UIActivityViewController(
            activityItems: payload.activityItems,
            applicationActivities: nil
        )
        if let popover = controller.popoverPresentationController {
            popover.sourceView = presenter.view
            popover.sourceRect = CGRect(
                x: presenter.view.bounds.midX,
                y: presenter.view.bounds.midY,
                width: 0,
                height: 0
            )
            popover.permittedArrowDirections = []
        }
        controller.completionWithItemsHandler = { [weak self] _, _, _, _ in
            Task { @MainActor in
                guard let self, self.currentPayloadID == payload.id else { return }
                self.currentPayloadID = nil
                self.presentedActivityController = nil
                self.onComplete?()
            }
        }

        presentedActivityController = controller
        presenter.present(controller, animated: true) { [weak self, weak controller] in
            Task { @MainActor in
                guard let self, self.currentPayloadID == payload.id else { return }
                if controller?.presentingViewController == nil {
                    CubbyLog.ui.error("UIKit dropped share sheet presentation")
                    self.finishDroppedShare(payloadID: payload.id)
                }
            }
        }

        if controller.presentingViewController == nil && presenter.presentedViewController !== controller {
            CubbyLog.ui.error("UIKit refused share sheet presentation synchronously")
            finishDroppedShare(payloadID: payload.id)
        }
    }

    private func finishDroppedShare(payloadID: UUID) {
        guard currentPayloadID == payloadID else { return }
        pendingShareTask?.cancel()
        pendingShareTask = nil
        currentPayloadID = nil
        presentedActivityController = nil
        onComplete?()
    }

    func presentAlert(
        title: String,
        message: String,
        onDismiss: @escaping () -> Void
    ) {
        pendingAlertTask?.cancel()
        pendingAlertTask = nil
        presentAlertWhenReady(title: title, message: message, attempt: 0, onDismiss: onDismiss)
    }

    private func presentAlertWhenReady(
        title: String,
        message: String,
        attempt: Int,
        onDismiss: @escaping () -> Void
    ) {
        guard let presenter = Self.topmostViewController() else {
            onDismiss()
            return
        }

        if Self.isTransitioning(presenter) {
            guard attempt < Self.maxTransitionRetries else {
                onDismiss()
                return
            }
            pendingAlertTask = Task { @MainActor [weak self] in
                try? await Task.sleep(for: Self.transitionRetryDelay)
                guard let self, !Task.isCancelled else { return }
                self.pendingAlertTask = nil
                self.presentAlertWhenReady(
                    title: title,
                    message: message,
                    attempt: attempt + 1,
                    onDismiss: onDismiss
                )
            }
            return
        }

        guard presenter.presentedViewController == nil else {
            onDismiss()
            return
        }

        var didDismiss = false
        let finishDismiss: () -> Void = {
            guard !didDismiss else { return }
            didDismiss = true
            onDismiss()
        }

        let alert = UIAlertController(
            title: title,
            message: message,
            preferredStyle: .alert
        )
        alert.addAction(
            UIAlertAction(title: "OK", style: .cancel) { _ in
                finishDismiss()
            }
        )
        presenter.present(alert, animated: true) { [weak alert] in
            Task { @MainActor in
                if alert?.presentingViewController == nil {
                    finishDismiss()
                }
            }
        }
        if alert.presentingViewController == nil && presenter.presentedViewController !== alert {
            finishDismiss()
        }
    }

    private static func isTransitioning(_ presenter: UIViewController) -> Bool {
        presenter.isBeingDismissed
            || presenter.isBeingPresented
            || (presenter.presentedViewController?.isBeingDismissed ?? false)
            || (presenter.presentedViewController?.isBeingPresented ?? false)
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

/// View modifier wiring native iOS `UIActivityViewController` (or macOS `ShareLink` sheet)
/// to `AssetShareController`.
public struct CubbyAssetShareModifier: ViewModifier {
    @Bindable public var controller: AssetShareController

    #if canImport(UIKit)
    @State private var iosPresenter = TopmostActivitySharePresenter()
    #endif

    public init(controller: AssetShareController) {
        self.controller = controller
    }

    public func body(content: Content) -> some View {
        #if canImport(UIKit)
        content
            .onChange(of: controller.activePayload?.id) { _, _ in
                iosPresenter.syncShare(payload: controller.activePayload) { [controller, iosPresenter] in
                    let pendingNotice = controller.skippedNotice
                    controller.completeCurrentShare()
                    if let pendingNotice {
                        iosPresenter.presentAlert(
                            title: "Some Files Skipped",
                            message: pendingNotice
                        ) {
                            controller.clearSkippedNotice()
                        }
                    }
                }
            }
            .onChange(of: controller.errorMessage) { _, newMessage in
                guard let newMessage else { return }
                iosPresenter.presentAlert(
                    title: "Unable to Share",
                    message: newMessage
                ) {
                    controller.clearError()
                }
            }
        #else
        content
            .sheet(
                item: $controller.activePayload,
                onDismiss: { controller.completeCurrentShare() }
            ) { payload in
                VStack(spacing: 16) {
                    Text("Share \(payload.activityItems.count) Item\(payload.activityItems.count == 1 ? "" : "s")")
                        .font(.headline)
                    if let notice = payload.skippedNotice {
                        Text(notice)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                    Button("Done") {
                        controller.completeCurrentShare()
                    }
                    .buttonStyle(.borderedProminent)
                }
                .padding(24)
            }
            .alert(
                "Unable to Share",
                isPresented: Binding(
                    get: { controller.errorMessage != nil },
                    set: { if !$0 { controller.clearError() } }
                )
            ) {
                Button("OK", role: .cancel) {
                    controller.clearError()
                }
            } message: {
                if let errorMessage = controller.errorMessage {
                    Text(errorMessage)
                }
            }
        #endif
    }
}

public extension View {
    func cubbyAssetShare(controller: AssetShareController) -> some View {
        modifier(CubbyAssetShareModifier(controller: controller))
    }
}

// MARK: - Multi-Select Share Sheet (Asset Groups & Lesson Attachments)

/// Reusable sheet for selecting a subset of **Assets** (from an **Asset Group** or **Lesson**
/// attachments) to share together via the native iOS share sheet.
public struct AssetShareSelectionSheet: View {
    @Environment(\.dismiss) private var dismiss
    public let target: AssetShareSelectionTarget
    public let onConfirm: @MainActor ([MobileAssetSummary]) -> Void

    @State private var selection = AssetShareSelection()

    public init(
        target: AssetShareSelectionTarget,
        onConfirm: @escaping @MainActor ([MobileAssetSummary]) -> Void
    ) {
        self.target = target
        self.onConfirm = onConfirm
    }

    private var shareableAssets: [MobileAssetSummary] {
        target.assets.filter(AssetSharePreparation.isShareable)
    }

    private var allShareableSelected: Bool {
        !shareableAssets.isEmpty && shareableAssets.allSatisfy { selection.isSelected($0.id) }
    }

    public var body: some View {
        NavigationStack {
            List {
                if target.assets.isEmpty {
                    ContentUnavailableView(
                        "No Assets",
                        systemImage: "doc.on.doc",
                        description: Text("There are no Assets to share here.")
                    )
                } else {
                    Section {
                        ForEach(target.assets, id: \.id) { asset in
                            let shareable = AssetSharePreparation.isShareable(asset)
                            let selected = selection.isSelected(asset.id)
                            Button {
                                guard shareable else { return }
                                CubbyTheme.triggerSelectionHaptic()
                                selection.toggle(asset.id)
                            } label: {
                                HStack(spacing: 12) {
                                    Image(
                                        systemName: selected
                                            ? "checkmark.circle.fill"
                                            : (shareable ? "circle" : "exclamationmark.triangle")
                                    )
                                    .font(.title3)
                                    .foregroundStyle(
                                        selected
                                            ? CubbyTheme.emerald
                                            : (shareable ? Color.secondary : Color.orange)
                                    )
                                    .frame(width: 24)

                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(asset.title)
                                            .font(.body.weight(.medium))
                                            .foregroundStyle(shareable ? .primary : .secondary)
                                            .lineLimit(2)

                                        HStack(spacing: 6) {
                                            Text(CubbyTheme.kindLabel(for: asset.kind))
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                            if !shareable {
                                                Text("Unavailable on this iPhone")
                                                    .font(.caption)
                                                    .foregroundStyle(.orange)
                                            }
                                        }
                                    }

                                    Spacer()
                                }
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(!shareable)
                            .accessibilityAddTraits(selected ? [.isSelected] : [])
                            .accessibilityIdentifier("cubby.shareSelection.row.\(asset.id)")
                        }
                    } header: {
                        HStack {
                            Text("\(selection.count) of \(shareableAssets.count) selected")
                                .monospacedDigit()
                            Spacer()
                            if !shareableAssets.isEmpty {
                                Button(allShareableSelected ? "Clear" : "Select All") {
                                    CubbyTheme.triggerSelectionHaptic()
                                    if allShareableSelected {
                                        selection.clear()
                                    } else {
                                        selection.selectAll(from: target.assets)
                                    }
                                }
                                .textCase(nil)
                                .font(.footnote.weight(.semibold))
                                .foregroundStyle(CubbyTheme.emerald)
                                .accessibilityIdentifier(
                                    allShareableSelected
                                        ? "cubby.shareSelection.clear"
                                        : "cubby.shareSelection.selectAll"
                                )
                            }
                        }
                    }
                }
            }
            .navigationTitle("Share \(target.title)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .accessibilityIdentifier("cubby.shareSelection.cancel")
                }
            }
            .safeAreaInset(edge: .bottom) {
                VStack(spacing: 0) {
                    Divider()
                    Button {
                        let chosen = selection.selectedAssets(from: target.assets)
                        guard !chosen.isEmpty else { return }
                        CubbyTheme.triggerLightImpactHaptic()
                        onConfirm(chosen)
                        dismiss()
                    } label: {
                        Label(
                            selection.count == 1 ? "Share 1 Item" : "Share \(selection.count) Items",
                            systemImage: "square.and.arrow.up"
                        )
                        .font(.headline)
                        .frame(maxWidth: .infinity, minHeight: 48)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CubbyTheme.emerald)
                    .disabled(selection.isEmpty)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
                    .accessibilityIdentifier("cubby.shareSelection.confirm")
                }
                .background(.bar)
            }
        }
        .onAppear {
            selection.selectAll(from: target.assets)
        }
    }
}

private struct CubbyAssetShareSelectionSheetModifier: ViewModifier {
    @Binding var target: AssetShareSelectionTarget?
    let environment: CubbyAppEnvironment
    @State private var pendingAssetsToShare: [MobileAssetSummary]?

    func body(content: Content) -> some View {
        content.background(
            Color.clear
                .sheet(
                    item: $target,
                    onDismiss: {
                        if let pending = pendingAssetsToShare {
                            pendingAssetsToShare = nil
                            environment.shareAssets(pending)
                        }
                    }
                ) { selectionTarget in
                    AssetShareSelectionSheet(target: selectionTarget) { chosen in
                        pendingAssetsToShare = chosen
                    }
                }
        )
    }
}

public extension View {
    func cubbyAssetShareSelectionSheet(
        target: Binding<AssetShareSelectionTarget?>,
        environment: CubbyAppEnvironment
    ) -> some View {
        modifier(CubbyAssetShareSelectionSheetModifier(target: target, environment: environment))
    }
}
