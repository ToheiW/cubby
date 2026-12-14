import Foundation
import SwiftUI

#if os(iOS)
import UIKit

/// Wraps native `UIActivityViewController` so **"Pick for Parents"** can hand an entire batch of
/// local photo file URLs directly to WeChat, AirDrop, Messages, or parent apps in one tap.
struct NativeActivityShareSheet: UIViewControllerRepresentable {
    let activityItems: [Any]
    var onComplete: (@MainActor (Bool) -> Void)?

    func makeUIViewController(context: Context) -> UIActivityViewController {
        let controller = UIActivityViewController(
            activityItems: activityItems,
            applicationActivities: nil
        )
        controller.completionWithItemsHandler = { _, completed, _, _ in
            Task { @MainActor in
                onComplete?(completed)
            }
        }
        return controller
    }

    func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}
#endif

struct ShareBatchPayload: Identifiable {
    let id = UUID()
    let urls: [URL]
}

extension View {
    func cubbyNativePhotoShareSheet(
        payload: Binding<ShareBatchPayload?>,
        onComplete: (@MainActor (Bool) -> Void)? = nil
    ) -> some View {
        sheet(item: payload) { batch in
            #if os(iOS)
            NativeActivityShareSheet(
                activityItems: batch.urls,
                onComplete: { completed in
                    onComplete?(completed)
                }
            )
            .ignoresSafeArea()
            #else
            VStack(spacing: 16) {
                Text("Share \(batch.urls.count) Photo\(batch.urls.count == 1 ? "" : "s")")
                    .font(.headline)
                ShareLink(items: batch.urls) {
                    Label("Share Photos", systemImage: "square.and.arrow.up")
                }
                .buttonStyle(.borderedProminent)
                Button("Done") {
                    payload.wrappedValue = nil
                    onComplete?(true)
                }
            }
            .padding(24)
            #endif
        }
    }
}
