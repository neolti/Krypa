# ADR-0004: Native text field over the address field; chrome accessibility from egui's tree

Status: Accepted for the keyboard milestone (2026-12-03). Evidence is the iOS Simulator in GitHub Actions (see `docs/IOS_STATUS.md`); nothing is verified on a device, with a hardware keyboard, with VoiceOver, or with a CJK keyboard.

## Context

Text input on iOS was left "unresolved" (IOS_INTEGRATION.md 3.5, RISKS R3). ADR-0001 preferred a `UITextInput` conformance on the Metal view backed by a Rust text mirror, and named a native `UITextField` over the egui field as the fallback. egui without winit has no soft-keyboard path of its own.

## Decision

1. **A native `UITextField` over the address field** (the ADR-0001 fallback), not `UITextInput` on the Metal view. Why: correct marked text and IME composition (Japanese, Chinese, Korean), autocorrect and capitalisation control, paste, selection handles and the loupe, dictation, hardware keyboard, and the return key all come from UIKit with no code of ours. A `UITextInput` implementation would reimplement all of that against a text model egui does not expose, and could only be verified on a device we do not have. Cost: the field is a native view above the Metal layer (as the web view is), so its look is matched by data, not drawn by egui, and egui's own caret and selection are not used.
2. **Rust decides when.** `krypa-ui` reports `FrameOutput.text_input` (rect, purpose, placeholder, theme colours) while its address field has focus. `krypa-ios` numbers each focus (`generation`) and the shell polls `krypa_view_text_input` after each frame. The shell shows the keyboard when it gets a focus and hides it when it gets none, so tapping outside (egui drops the focus), submitting, or opening a page hides the keyboard with no extra rule. Swift never decides.
3. **Text comes back as whole-field text**, `krypa_view_text_input_event(generation, kind, bytes)`, kinds Set, Submit, Dismiss. Rust requires UTF-8, refuses more than 1 MiB unread, strips control characters, bidi controls, line/paragraph separators, BOM and object-replacement characters, and caps the text at 8192 bytes at a character boundary (the navigation crate's limit). When Rust stored something different from what was sent, or changed the text itself (clear after submit), it bumps `revision` and the shell rewrites its field; the shell never rewrites its field otherwise and never during marked text. Typed text is never logged.
4. **Stale events are rejected.** An event whose generation is not the active focus returns `KRYPA_ERR_REJECTED` and changes nothing (a keystroke in flight when the field lost focus cannot edit the next address).
5. **Submit is Enter.** Submit sets the text and injects the same Enter key a hardware keyboard produces; the launcher submits through `classify_input`, so URL versus search stays in `krypa-navigation`.
6. **Keyboard layout.** The shell reports how far a bottom-docked keyboard reaches up (`krypa_view_set_keyboard`, points; floating or split keyboards report 0). Rust replaces the bottom safe-area inset with it (it covers the home indicator, so it is not added) while its own field has focus, clamped to 60 percent of the height; egui re-lays out and scrolls the focused field into view. A keyboard raised by a web page's own field is ignored: the web view handles it itself and Krypa's UI does not move.
7. **Address field keyboard:** `.URL` keyboard, autocapitalisation off, autocorrection and spell checking off, smart quotes and dashes off, return key "Go".
8. **Accessibility from egui's AccessKit tree, without the AccessKit iOS adapter.** egui already builds a full tree each pass (role, name, bounds, enabled) for the widgets it draws. `krypa-ios` reads it (`egui::accesskit`, already a dependency of egui), keeps buttons, text fields and static text, and hands them to Swift as JSON; Swift builds real `UIAccessibilityElement`s inside the Metal view. VoiceOver reads them, XCUITest taps them, and activation (VoiceOver double tap) is a synthetic tap at the centre. Because they are generated from the drawn widgets they cannot describe controls that are not there. Rejected for now: `accesskit_ios` (a new dependency whose `UIView` subclassing and egui version match are unverified; this covers what is needed for taps and reading order, not the full tree semantics such as text selection or actions beyond tap).

## Not decided here

- **Search provider.** `SearchConfig::default()` (a search-engine URL in `krypa-navigation`) is used for text that is not an address. No document decides it; it is listed as pending owner confirmation.

## Consequences

- Contract (C ABI) additions only: `krypa_view_text_input`, `krypa_view_text_input_event`, `krypa_view_set_keyboard`, `krypa_view_accessibility`, constants `KRYPA_TEXT_*`, `KRYPA_MAX_TEXT_BYTES`. A Rust test keeps header and library in step. `FrameOutput.text_input` and `AddressFieldResult.rect/has_focus` are additive in `krypa-ui`.
- egui keeps its own address-field state under the native field; both hold the same text. Selection and caret exist only in the native field.
- `accessibility` elements are rebuilt only when the list changes; the shell polls them each frame while drawing.
- No new dependency.
