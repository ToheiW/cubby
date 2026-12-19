import SwiftUI

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Unified Mist Steel theme tokens, WCAG-safe Dark Mode contrast pairs, semantic surfaces,
/// and tactile haptics shared across `CubbyGemini` views.
enum CubbyGeminiTheme {
    /// Adaptive Mist Steel accent tint (`#4B728A` light / `#85AFC8` dark).
    /// Marked `nonisolated` so dynamic color closures do not inherit `@MainActor` isolation.
    nonisolated static var accent: Color {
        adaptiveColor(
            light: (0.294, 0.447, 0.541),
            dark: (0.522, 0.686, 0.784)
        )
    }

    /// High-contrast Mist Steel fill for white foreground text (`#4B728A` light 5.26:1 / `#2B4657` dark 9.8:1).
    nonisolated static var bubbleBackground: Color {
        adaptiveColor(
            light: (0.294, 0.447, 0.541),
            dark: (0.169, 0.275, 0.341)
        )
    }

    nonisolated static let bubbleForeground: Color = .white

    /// High-contrast warning CTA fill (`#B25000` light with white / `#FF9F0A` dark with near-black).
    nonisolated static var confirmationActionBackground: Color {
        adaptiveColor(
            light: (0.698, 0.314, 0.0),
            dark: (1.0, 0.624, 0.039)
        )
    }

    nonisolated static var confirmationActionForeground: Color {
        adaptiveColor(
            light: (1.0, 1.0, 1.0),
            dark: (0.110, 0.110, 0.118)
        )
    }

    static var primaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .systemBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }

    static var secondaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }

    static var tertiaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .tertiarySystemBackground)
        #else
        Color(nsColor: .textBackgroundColor)
        #endif
    }

    static func triggerLightImpactHaptic() {
        #if canImport(UIKit)
        let generator = UIImpactFeedbackGenerator(style: .light)
        generator.impactOccurred()
        #endif
    }

    static func triggerSelectionHaptic() {
        #if canImport(UIKit)
        let generator = UISelectionFeedbackGenerator()
        generator.selectionChanged()
        #endif
    }

    static func triggerSuccessHaptic() {
        #if canImport(UIKit)
        let generator = UINotificationFeedbackGenerator()
        generator.notificationOccurred(.success)
        #endif
    }

    private nonisolated static func adaptiveColor(
        light: (Double, Double, Double),
        dark: (Double, Double, Double)
    ) -> Color {
        #if canImport(UIKit)
        Color(uiColor: UIColor { traits in
            if traits.userInterfaceStyle == .dark {
                return UIColor(red: dark.0, green: dark.1, blue: dark.2, alpha: 1.0)
            }
            return UIColor(red: light.0, green: light.1, blue: light.2, alpha: 1.0)
        })
        #elseif canImport(AppKit)
        Color(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            if isDark {
                return NSColor(srgbRed: dark.0, green: dark.1, blue: dark.2, alpha: 1.0)
            }
            return NSColor(srgbRed: light.0, green: light.1, blue: light.2, alpha: 1.0)
        })
        #else
        Color(red: light.0, green: light.1, blue: light.2)
        #endif
    }
}
