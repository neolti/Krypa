# iOS status (2026-11-24)

First code on Apple platforms. Evidence: GitHub Actions, macOS 15 runner (Xcode 16.4 default), iOS 18.x Simulator, no physical device. Nothing here is verified on a device.

![Krypa launcher in the iOS Simulator](ios-simulator-launcher.png)

## What works (proven by CI run 43741085386)

- The whole workspace formats, lints (clippy `-D warnings`) and passes its tests on macOS, and the platform-neutral crates build for `aarch64-apple-ios-sim` and `aarch64-apple-ios` (SQLite bundled builds fine for iOS).
- `crates/krypa-ios` (C ABI static library) and `apps/ios` (Swift/UIKit shell, XcodeGen) build, boot in the Simulator and draw the real `krypa-ui` launcher through wgpu/Metal. The CI job fails if the app is not alive 10 s after launch or the Rust side logs a failure.
- Design: [ADR-0002](adr/0002-ios-shell-c-abi.md).

## Web content in a WKWebView (proven by CI run 45286821657, branch `ios-webview`)

A `WKWebView` per session sits above the Metal view in the content rectangle Rust reports; commands and events cross the C ABI as JSON ([ADR-0003](adr/0003-webview-adapter-boundary.md)). Simulator screenshots from the run:

| Case | Screenshot | What it shows |
|---|---|---|
| `https://example.com/` | ![https](ios-webview-https.png) | Page content between the top bar and the bottom bar, "Secure connection" in green, origin `example.com`. |
| self-signed https on 127.0.0.1 | ![cert](ios-webview-cert-error.png) | "Certificate problem" in red, Krypa's own "This page did not load" view, no page content. |

A plain http page shows "Not secure" with the fixture page below the bar (screenshot only in the CI artifact: 308 KB, over the size limit for this folder).

Not verified or not done: downloads, permissions (camera, microphone and motion are denied by default), find in page, private mode, manifest fetch ("Add to Krypa" is not offered: `manifest_fetch` is false), Web Inspector only in Debug. 

## Typing and tapping (proven by CI run 47181505342, branch `ios-keyboard`, PR 3)

A native `UITextField` appears over the launcher's address field while it has focus and brings the keyboard ([ADR-0004](adr/0004-text-input-and-accessibility.md)); the chrome's controls are real accessibility elements generated from egui's AccessKit tree. `apps/ios/KrypaUITests` (XCUITest, six tests, 120 s) taps and types in the simulator against the local fixture server:

| Case | Screenshot | What it shows |
|---|---|---|
| typed address | ![keyboard](ios-keyboard-typed.png) | Launcher with the field focused (accent border, caret), `http://127.0.0.1:8080/ios-ui/` typed, URL keyboard with `.`, `/`, `.com` and a blue "go" key; the Go button above the keyboard. |
| after Go | ![page](ios-keyboard-page-loaded.png) | Keyboard gone, "Not secure" in amber, origin `127.0.0.1:8080`, the fixture page between the bars. |
| `tel:` link | ![dialog](ios-external-dialog.png) | Krypa's own dialog "127.0.0.1:8080 wants to open another app", Cancel and Open; the page is removed behind it (black) by design. |
| landscape | ![landscape](ios-keyboard-landscape.png) | Rotated upright for this file (XCUIScreen returns the portrait buffer): top bar, page full width, bottom bar. |
| error view | ![cert](ios-webview-cert-error.png) | The error sentence now wraps in two lines with side margins. |

CI-proven interactions: tap the field (keyboard up), type, Go submits and loads, keyboard hidden after submit and after tapping outside, Home to launcher, switcher back to the page, Reload (the page reports a reload navigation), a fixture link, Back, Forward, a `target=_blank` link opening a second session (Back disabled, two cards in the switcher), the `tel:` dialog and Cancel, rotation to landscape and back with the web view between the toolbars.

Not proven: IME composition, autocorrect behaviour, paste, selection handles, dictation and hardware keyboard (all UIKit's, none exercised); VoiceOver itself (the elements exist and XCUITest uses them); the keyboard height maths on a device (floating and split keyboards report 0); a web page's own keyboard (designed not to move Krypa's UI, not exercised); the address field only exists on the launcher.

Search text goes through `SearchConfig::default()`; the provider is not decided in any document (owner decision pending).

## Corrections to the Phase 0 documents (CI showed otherwise)

- wgpu 30.0.2 `request_device` with default limits **fails on the Simulator** (`max_inter_stage_shader_variables` 15 < 16). Krypa requests the adapter's own limits.
- `RequestAdapterOptions` has a new field `apply_limit_buckets`; `TexturesDelta` must be consumed or egui panics on drop. `CurrentSurfaceTexture`, `Queue::present` and `InstanceDescriptor::new_without_display_handle` are as the docs said.
- A Rust staticlib does not carry its framework dependencies into Xcode: the app links `Metal`, `QuartzCore`, `CoreGraphics`, `Foundation`, `UIKit` and `libc++` by hand (`apps/ios/project.yml`). That list linked successfully.
- `CAMetalLayer` pointer to `create_surface_unsafe(CoreAnimationLayer)` works; no raw-window-handle or winit.
- Panic policy changed from "undecided" to catch-and-poison (ADR-0002).

## Not done (next steps, in order)

1. Storage location on device, navigation, accessibility (AccessKit), dark/light system theme, scene lifecycle and background/foreground surface handling, physical-device run (needs signing: owner decision).

Known issue: the display link sleeps when idle but the full-screen layer is opaque and redraws on every touch move; battery has not been measured.
