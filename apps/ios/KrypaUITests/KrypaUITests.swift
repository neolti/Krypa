import XCTest

/// Real taps and typing in the iOS Simulator. Krypa draws its chrome with Rust, so the
/// controls found here are the accessibility elements Rust reports (the same ones VoiceOver
/// reads); the page content is WKWebView's own. Nothing sleeps for a fixed time: every step
/// waits for the condition it needs. Needs the local fixture server on 127.0.0.1:8080
/// (tests/web-fixtures), started by CI.
final class KrypaUITests: XCTestCase {
    private var app: XCUIApplication!
    private let fixture = "http://127.0.0.1:8080/ios-ui/"
    private let addressLabel = "Search or enter address"
    private let indexHeading = "Krypa iOS UI fixture: index"
    private let pageTwoHeading = "Krypa iOS UI fixture: page two"
    private let popupHeading = "Krypa iOS UI fixture: new window"

    override func setUpWithError() throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        app = XCUIApplication()
        app.launch()
    }

    override func tearDownWithError() throws {
        XCUIDevice.shared.orientation = .portrait
    }

    // MARK: helpers

    /// Any element with exactly this label, wherever it is (chrome elements come from Rust,
    /// page elements from WebKit).
    private func element(_ label: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    private func button(containing text: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    private func expectExists(_ e: XCUIElement, _ what: String, timeout: TimeInterval = 30) {
        XCTAssertTrue(e.waitForExistence(timeout: timeout), "expected \(what) on screen")
    }

    private func expectGone(_ e: XCUIElement, _ what: String, timeout: TimeInterval = 15) {
        let wait = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: e)
        XCTAssertEqual(XCTWaiter().wait(for: [wait], timeout: timeout), .completed, "expected \(what) to go away")
    }

    /// Polls a condition (short run-loop turns, not a fixed sleep) until it holds.
    private func expectEventually(_ what: String, timeout: TimeInterval = 20, _ condition: () -> Bool) {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end {
            if condition() { return }
            RunLoop.current.run(until: Date().addingTimeInterval(0.1))
        }
        XCTFail("timed out waiting for: \(what)")
    }

    private func isEnabled(_ b: XCUIElement) -> Bool { b.exists && b.isEnabled }

    /// Screenshots go to a folder CI collects (KRYPA_SHOTS) and to the result bundle.
    private func shot(_ name: String) {
        let screenshot = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: screenshot)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        if let dir = ProcessInfo.processInfo.environment["KRYPA_SHOTS"] {
            let url = URL(fileURLWithPath: dir, isDirectory: true)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            try? screenshot.pngRepresentation.write(to: url.appendingPathComponent("\(name).png"))
        }
    }

    /// Taps the address field, types the fixture address with the software keyboard and
    /// submits with the keyboard's Go key. Leaves the fixture's index page showing.
    private func openFixtureByTyping() {
        let launcherField = element(addressLabel)
        expectExists(launcherField, "the launcher's address field")
        launcherField.tap()

        let field = app.textFields[addressLabel]
        expectExists(field, "the native text field", timeout: 15)
        expectExists(app.keyboards.firstMatch, "the keyboard", timeout: 15)
        field.typeText(fixture)
        XCTAssertEqual(field.value as? String, fixture, "the typed text is in the field")
        shot("keyboard-typed")

        let go = app.keyboards.buttons["Go"]
        XCTAssertTrue(go.exists, "the return key reads Go")
        go.tap()
        expectGone(app.keyboards.firstMatch, "the keyboard after submitting")
        expectExists(element(indexHeading), "the fixture's index page")
        XCTAssertTrue(element("Not secure").exists, "the chrome says the http page is not secure")
    }

    // MARK: tests

    /// Keyboard up on a tap, URL keyboard with a Go key, typed text lands in the field, Go
    /// loads the page and hides the keyboard; tapping outside also hides it.
    func testTypeAddressSubmitAndLoad() {
        openFixtureByTyping()
        shot("page-loaded")
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        XCTAssertFalse(app.textFields[addressLabel].exists, "the native field is gone with the keyboard")
    }

    func testTappingOutsideHidesTheKeyboard() {
        let launcherField = element(addressLabel)
        expectExists(launcherField, "the launcher's address field")
        launcherField.tap()
        expectExists(app.keyboards.firstMatch, "the keyboard")
        app.textFields[addressLabel].typeText("abc")
        // The title is plain text on the launcher, not a control.
        let outside = element("Krypa")
        expectExists(outside, "the launcher title")
        outside.tap()
        expectGone(app.keyboards.firstMatch, "the keyboard after tapping outside")
        expectGone(app.textFields[addressLabel], "the native field after tapping outside")
    }

    /// Home shows the launcher without closing the page; the page comes back from the
    /// switcher; Reload reloads; links, Back and Forward move through history.
    func testLauncherReloadBackAndForward() {
        openFixtureByTyping()

        app.buttons["Home"].tap()
        expectExists(element(addressLabel), "the launcher")
        expectGone(element(indexHeading), "the page behind the launcher")

        app.buttons["Show open pages"].tap()
        let card = button(containing: "127.0.0.1")
        expectExists(card, "the page's card in the switcher")
        card.tap()
        expectExists(element(indexHeading), "the page after coming back")
        expectExists(element("Navigation type: navigate"), "the first load")

        app.buttons["Reload"].tap()
        expectExists(element("Navigation type: reload"), "the page reloaded")

        element("Open page two").tap()
        expectExists(element(pageTwoHeading), "page two")
        expectEventually("Back becomes available") { isEnabled(app.buttons["Back"]) }
        app.buttons["Back"].tap()
        expectExists(element(indexHeading), "the index after Back")
        expectEventually("Forward becomes available") { isEnabled(app.buttons["Forward"]) }
        app.buttons["Forward"].tap()
        expectExists(element(pageTwoHeading), "page two after Forward")
    }

    /// target=_blank opens a second session instead of replacing the page.
    func testALinkToANewWindowOpensASecondPage() {
        openFixtureByTyping()
        element("Open in a new window").tap()
        expectExists(element(popupHeading), "the new window's page")
        XCTAssertFalse(isEnabled(app.buttons["Back"]), "a new window starts with no history")

        app.buttons["Home"].tap()
        app.buttons["Show open pages"].tap()
        expectEventually("two pages in the switcher") {
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "127.0.0.1")).count == 2
        }
    }

    /// A tel: link is never opened by the page: Krypa asks first, and Cancel keeps the page.
    func testAnExternalSchemeAsksFirstAndCancelKeepsThePage() {
        openFixtureByTyping()
        element("Call a fictional number").tap()
        let cancel = app.buttons["Cancel"]
        expectExists(cancel, "the confirmation dialog")
        expectExists(app.buttons["Open"], "the dialog's Open button")
        XCTAssertTrue(
            app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", "wants to open another app"))
                .firstMatch.exists,
            "the dialog names who asks")
        shot("external-dialog")
        cancel.tap()
        expectGone(cancel, "the dialog after Cancel")
        expectExists(element("Call a fictional number"), "the page after Cancel")
    }

    /// The web view stays between the toolbars in both orientations.
    func testRotationKeepsTheWebViewBetweenTheToolbars() {
        openFixtureByTyping()
        assertWebViewBetweenToolbars("portrait")

        XCUIDevice.shared.orientation = .landscapeLeft
        expectEventually("the window is wider than tall") {
            let f = app.windows.firstMatch.frame
            return f.width > f.height
        }
        expectEventually("the web view follows") { webViewIsPlaced(landscape: true) }
        assertWebViewBetweenToolbars("landscape")
        expectExists(element(indexHeading), "the page content in landscape")
        shot("landscape")

        XCUIDevice.shared.orientation = .portrait
        expectEventually("the window is taller than wide") {
            let f = app.windows.firstMatch.frame
            return f.height > f.width
        }
        expectEventually("the web view follows back") { webViewIsPlaced(landscape: false) }
        assertWebViewBetweenToolbars("portrait again")
        expectExists(element(indexHeading), "the page content in portrait again")
    }

    private func webViewIsPlaced(landscape: Bool) -> Bool {
        let web = app.webViews.firstMatch
        let reload = app.buttons["Reload"]
        let back = app.buttons["Back"]
        guard web.exists, reload.exists, back.exists else { return false }
        let win = app.windows.firstMatch.frame
        let f = web.frame
        return (landscape ? win.width > win.height : win.height > win.width)
            && f.minY >= reload.frame.maxY - 2 && f.maxY <= back.frame.minY + 2 && f.width > win.width * 0.6
    }

    private func assertWebViewBetweenToolbars(_ when: String) {
        let web = app.webViews.firstMatch.frame
        let win = app.windows.firstMatch.frame
        let reload = app.buttons["Reload"].frame
        let back = app.buttons["Back"].frame
        XCTAssertTrue(win.insetBy(dx: -1, dy: -1).contains(web), "\(when): web view \(web) inside window \(win)")
        XCTAssertGreaterThanOrEqual(web.minY, reload.maxY - 2, "\(when): below the top toolbar")
        XCTAssertLessThanOrEqual(web.maxY, back.minY + 2, "\(when): above the bottom toolbar")
        XCTAssertGreaterThan(web.width, win.width * 0.6, "\(when): the web view uses the width")
        XCTAssertGreaterThan(web.height, 100, "\(when): the web view has room")
    }
}
