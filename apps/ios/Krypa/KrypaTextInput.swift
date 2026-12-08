import UIKit

/// Shows a native UITextField over egui's address field while Rust says that field has focus
/// (docs/adr/0004-text-input-and-accessibility.md). UIKit then provides the keyboard, marked
/// text and IME composition, autocorrect settings, paste, selection, dictation and hardware
/// keyboard. This class decides nothing: it mirrors what Rust asks for, sends the field's
/// text back (Rust validates, cleans and caps it) and reports the keyboard's height.
/// Typed text is never logged.
final class KrypaTextInputController: NSObject, UITextFieldDelegate {
    private weak var host: KrypaMetalView?
    private let container: UIView
    private let field = UITextField()
    /// Focus number from Rust of the field on screen; 0 = none.
    private var generation: UInt64 = 0
    private var appliedRevision: UInt64 = 0
    private var wantsFirstResponder = false

    init(container: UIView, host: KrypaMetalView) {
        self.container = container
        self.host = host
        super.init()
        field.delegate = self
        field.addTarget(self, action: #selector(editingChanged), for: .editingChanged)
        // An address is not prose: a URL keyboard, nothing capitalised, nothing corrected,
        // nothing smart-quoted, and the return key says what it does.
        field.keyboardType = .URL
        field.autocapitalizationType = .none
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.smartQuotesType = .no
        field.smartDashesType = .no
        field.smartInsertDeleteType = .no
        field.returnKeyType = .go
        field.enablesReturnKeyAutomatically = false
        field.clearButtonMode = .never
        field.font = .systemFont(ofSize: 17)
        field.layer.cornerRadius = 8
        field.layer.borderWidth = 1.5
        for side in [\UITextField.leftView, \UITextField.rightView] {
            field[keyPath: side] = UIView(frame: CGRect(x: 0, y: 0, width: 14, height: 1))
        }
        field.leftViewMode = .always
        field.rightViewMode = .always
        let center = NotificationCenter.default
        center.addObserver(
            self, selector: #selector(keyboardFrameChanged(_:)),
            name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        center.addObserver(
            self, selector: #selector(keyboardHidden), name: UIResponder.keyboardWillHideNotification, object: nil)
    }

    deinit { NotificationCenter.default.removeObserver(self) }

    /// Whether the native field is on screen: the accessibility list then leaves out its
    /// egui twin.
    var isActive: Bool { generation != 0 }

    // MARK: Rust -> field

    /// After every frame: show, move, fill or remove the field as Rust says.
    func afterFrame() {
        guard let info = host?.core?.textInput() else {
            deactivate()
            return
        }
        if info.generation != generation { activate(info) }
        if field.frame != info.rect { field.frame = info.rect }
        // Scrolled out of view: keep the keyboard, hide the field.
        field.alpha = info.visible ? 1 : 0
        if info.revision != appliedRevision, field.markedTextRange == nil {
            // Rust changed the text (cleared after a submit, cleaned a paste): take it, but
            // never while an IME composition is in progress.
            if field.text != info.text { field.text = info.text }
            appliedRevision = info.revision
        }
        if wantsFirstResponder, !field.isFirstResponder, field.window != nil {
            wantsFirstResponder = !field.becomeFirstResponder()
        }
    }

    private func activate(_ info: TextInputInfo) {
        generation = info.generation
        appliedRevision = 0
        field.backgroundColor = info.background
        field.textColor = info.textColor
        field.tintColor = info.accent
        field.layer.borderColor = info.accent.cgColor
        field.attributedPlaceholder = NSAttributedString(
            string: info.placeholder,
            attributes: [.foregroundColor: info.textColor.withAlphaComponent(0.5)])
        field.accessibilityLabel = info.placeholder
        field.accessibilityIdentifier = info.placeholder
        field.text = ""
        field.frame = info.rect
        if field.superview !== container { container.addSubview(field) }
        wantsFirstResponder = true
        ciLog("text-input active")
    }

    private func deactivate() {
        guard generation != 0 else { return }
        generation = 0  // first: the resign below must not be reported as a dismissal
        wantsFirstResponder = false
        field.resignFirstResponder()
        field.removeFromSuperview()
        ciLog("text-input inactive")
    }

    // MARK: field -> Rust

    private func send(_ kind: UInt32) {
        guard generation != 0, let core = host?.core else { return }
        let status = core.textEvent(generation: generation, kind: kind, text: field.text ?? "")
        if status == Int32(KRYPA_ERR_INVALID_ARG) { appliedRevision = 0 }  // take Rust's text back
        host?.wake()
    }

    @objc private func editingChanged() { send(UInt32(KRYPA_TEXT_SET)) }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        send(UInt32(KRYPA_TEXT_SUBMIT))
        return false
    }

    func textFieldDidEndEditing(_ textField: UITextField) {
        // The keyboard was dismissed by the system or the user while Rust still thinks the
        // field has focus.
        send(UInt32(KRYPA_TEXT_DISMISS))
    }

    // MARK: keyboard height

    @objc private func keyboardFrameChanged(_ note: Notification) {
        guard let host, let window = host.window,
            let end = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue
        else { return }
        let local = host.convert(end, from: window.screen.coordinateSpace)
        // Only a keyboard docked at the bottom takes space; a floating or split one does not.
        let docked = local.maxY >= host.bounds.maxY - 1 && local.minY < host.bounds.maxY
        report(docked ? min(host.bounds.height, host.bounds.maxY - local.minY) : 0)
    }

    @objc private func keyboardHidden() { report(0) }

    private func report(_ overlap: CGFloat) {
        host?.core?.setKeyboard(overlap: max(0, overlap))
        host?.wake()
        ciLog("keyboard overlap=\(Int(overlap))")
    }
}
