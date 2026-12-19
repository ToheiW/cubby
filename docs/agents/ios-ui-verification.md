# iOS UI Verification

Any change to iOS UI (`ios/Sources/CubbyGemini/`, `ios/Sources/CubbyAppCore/Views/`, `ios/Sources/CubbySync/Views/`, `ios/Apps/CubbyApp/`, or `ios/Apps/CubbyShareExtension/`) **must** run the `CubbyAppUITests` XCTest suite on an iOS Simulator in addition to `scripts/verify-ios.sh --ios-sim`.

Typechecking `CubbyAppSmokeUITests.swift` with `--ios-sim` only verifies compilation; it does not exercise layout, toolbar chrome, menus, focus/keyboard behavior, or accessibility identifiers at runtime.

## Required Command

List an available iPhone Simulator:

```sh
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer xcrun simctl list devices available | grep -i iphone
```

Run the UI test suite against a simulator (replace the destination name if needed):

```sh
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer xcodebuild test \
  -project ios/Cubby.xcodeproj \
  -scheme CubbyApp \
  -destination 'platform=iOS Simulator,name=iPhone 17' \
  -only-testing:CubbyAppUITests
```

For targeted iteration on a single test method, pass `-only-testing:CubbyAppUITests/CubbyAppSmokeUITests/<methodName>`, then run the full `-only-testing:CubbyAppUITests` target before finishing.

## Notes

- Update `ios/Apps/CubbyAppUITests/CubbyAppSmokeUITests.swift` whenever accessibility identifiers, toolbar controls, or composer controls move or change.
- If a simulator run fails or cannot be executed in the current environment, report the exact failure or blocker clearly instead of treating `--ios-sim` typechecking as sufficient verification.
- Keep using Swift Testing (`@Test`, `#expect`) for non-UI unit/integration tests; reserve XCTest strictly for `XCUIApplication` UI tests and `XCTMetric` benchmarks (see [docs/standards/ios.md](../standards/ios.md)).
