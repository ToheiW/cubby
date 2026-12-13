import CubbyAppCore
import SwiftUI

@main
struct CubbyApp: App {
    @State private var environment = CubbyAppEnvironment()

    var body: some Scene {
        WindowGroup {
            CubbyRootView(environment: environment)
        }
    }
}
