import UIKit

/// One chrome control as UIKit's accessibility system sees it. Created from the elements Rust
/// reports (they come from the widgets egui draws), so VoiceOver and UI tests see exactly what
/// is on screen. Activating it (VoiceOver double tap) is a tap in the middle of its rectangle,
/// the same touch a finger would make.
final class KrypaAccessibilityElement: UIAccessibilityElement {
    var onActivate: (() -> Void)?

    override func accessibilityActivate() -> Bool {
        guard let onActivate else { return false }
        onActivate()
        return true
    }
}

/// Keeps the Metal view's accessibility elements in step with Rust.
final class KrypaAccessibilityController {
    private weak var host: KrypaMetalView?
    private var knownRevision: UInt64 = 0
    private var raw: [[String: Any]] = []
    private var hidingTextField = false

    init(host: KrypaMetalView) { self.host = host }

    /// After every frame. `nativeFieldActive`: the native text field is up, so egui's
    /// text-field element would be a duplicate of it.
    func afterFrame(nativeFieldActive: Bool) {
        guard let host, let core = host.core else { return }
        var changed = nativeFieldActive != hidingTextField
        if let update = core.accessibility(known: knownRevision) {
            knownRevision = update.revision
            raw = update.elements
            changed = true
        }
        guard changed else { return }
        hidingTextField = nativeFieldActive
        let elements = raw.compactMap { make($0, host: host) }
        host.accessibilityElementList = elements
        if UIAccessibility.isVoiceOverRunning {
            UIAccessibility.post(notification: .layoutChanged, argument: nil)
        }
    }

    private func make(_ e: [String: Any], host: KrypaMetalView) -> KrypaAccessibilityElement? {
        guard let role = e["role"] as? String, let label = e["label"] as? String, !label.isEmpty,
            let x = (e["x"] as? NSNumber)?.doubleValue, let y = (e["y"] as? NSNumber)?.doubleValue,
            let w = (e["w"] as? NSNumber)?.doubleValue, let h = (e["h"] as? NSNumber)?.doubleValue
        else { return nil }
        if role == "textfield" && hidingTextField { return nil }
        let element = KrypaAccessibilityElement(accessibilityContainer: host)
        let frame = CGRect(x: x, y: y, width: w, height: h)
        element.accessibilityLabel = label
        element.accessibilityFrameInContainerSpace = frame
        switch role {
        case "button": element.accessibilityTraits = .button
        case "text": element.accessibilityTraits = .staticText
        default: element.accessibilityTraits = .none
        }
        if (e["enabled"] as? Bool) == false { element.accessibilityTraits.insert(.notEnabled) }
        if role != "text" {
            let center = CGPoint(x: frame.midX, y: frame.midY)
            element.onActivate = { [weak host] in host?.syntheticTap(at: center) }
        }
        return element
    }
}
