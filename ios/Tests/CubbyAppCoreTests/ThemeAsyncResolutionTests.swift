import CubbyAppCore
import CubbySync
import Foundation
import SwiftUI
import Testing

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Regression tests ensuring dynamic Light/Dark `Color` providers can be resolved safely off the
/// main thread (e.g., by SwiftUI's `com.apple.SwiftUI.AsyncRenderer` background thread) under
/// Swift 6 `DefaultActorIsolation = MainActor`.
struct ThemeAsyncResolutionTests {
    @Test
    @MainActor
    func dynamicThemeColorsResolveSafelyOffMainThread() async {
        let colors: [Color] = [
            CubbyTheme.accent,
            CubbyTheme.accentEmphasis,
            CubbyTheme.emerald,
            CubbySyncTheme.emerald,
        ]

        let resolvedCount = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                var count = 0
                for color in colors {
                    #if canImport(UIKit)
                    let uiColor = UIColor(color)
                    _ = uiColor.resolvedColor(with: UITraitCollection(userInterfaceStyle: .light))
                    _ = uiColor.resolvedColor(with: UITraitCollection(userInterfaceStyle: .dark))
                    count += 2
                    #elseif canImport(AppKit)
                    let nsColor = NSColor(color)
                    if let aqua = NSAppearance(named: .aqua) {
                        aqua.performAsCurrentDrawingAppearance {
                            _ = nsColor.cgColor
                        }
                        count += 1
                    }
                    if let darkAqua = NSAppearance(named: .darkAqua) {
                        darkAqua.performAsCurrentDrawingAppearance {
                            _ = nsColor.cgColor
                        }
                        count += 1
                    }
                    #endif
                }
                continuation.resume(returning: count)
            }
        }

        #expect(resolvedCount == colors.count * 2)
    }
}
