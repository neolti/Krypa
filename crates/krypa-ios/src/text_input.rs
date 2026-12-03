//! Text typed into a native field that Swift lays over egui's address field (ADR-0004).
//!
//! egui reports that its address field has focus ([`TextInputRequest`]); this module turns
//! that into a numbered *focus* the shell can show a keyboard for, and checks everything
//! that comes back. Text from Swift is untrusted: it must be UTF-8, is stripped of control
//! characters and capped, and an event for a focus that has ended (a late keystroke after
//! the field lost focus) is refused instead of editing the address.
//!
//! No text is ever logged here.

use krypa_navigation::MAX_INPUT_BYTES;
use krypa_ui::{TextInputRequest, TextPurpose};
use serde::Serialize;

/// Longest text kept, in bytes. Equal to what the navigation crate accepts, so a pasted
/// address that is too long is cut here instead of failing later.
pub const MAX_TEXT_BYTES: usize = MAX_INPUT_BYTES;

/// Largest raw buffer Swift may send, in bytes. Bigger input is refused unread.
pub const MAX_RAW_BYTES: usize = 1 << 20;

/// Why text from the shell was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    /// More than [`MAX_RAW_BYTES`].
    TooLarge,
    /// Not valid UTF-8.
    NotUtf8,
}

/// Characters that are not "control" in Unicode terms but still must not reach an address:
/// bidirectional overrides and isolates (they reorder what the user sees against what is
/// loaded), line and paragraph separators, the byte-order mark and the object-replacement
/// character.
fn is_unwanted_format(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{2028}' | '\u{2029}'
            | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '\u{FFFC}'
    )
}

/// Validates and cleans text from the shell: UTF-8 or an error; control characters and
/// bidi/format characters removed; cut to [`MAX_TEXT_BYTES`] at a character boundary.
///
/// # Errors
/// [`TextError`] for oversize or non-UTF-8 input; nothing is stored then.
pub fn sanitize(raw: &[u8]) -> Result<String, TextError> {
    if raw.len() > MAX_RAW_BYTES {
        return Err(TextError::TooLarge);
    }
    let text = std::str::from_utf8(raw).map_err(|_| TextError::NotUtf8)?;
    let mut out = String::with_capacity(text.len().min(MAX_TEXT_BYTES));
    for c in text.chars() {
        if c.is_control() || is_unwanted_format(c) {
            continue;
        }
        if out.len() + c.len_utf8() > MAX_TEXT_BYTES {
            break;
        }
        out.push(c);
    }
    Ok(out)
}

/// What the shell does with a text event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEventKind {
    /// The field's text changed.
    Set,
    /// The user pressed the return key ("Go").
    Submit,
    /// The user dismissed the keyboard or the field lost the first-responder status.
    Dismiss,
}

/// The state Swift needs to show, place and fill its field. Serialised to JSON for the
/// shell; field names are part of the iOS contract (docs/adr/0004).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextInputInfo {
    /// Number of this focus; events must carry it back.
    pub generation: u64,
    /// Changes whenever Rust, not the user, changed the text (activation, sanitising,
    /// clearing): the shell then replaces its field's text with `text`.
    pub revision: u64,
    /// `"address"`.
    pub purpose: &'static str,
    /// Placeholder, also the field's accessible name.
    pub placeholder: &'static str,
    /// Field rectangle `[x, y, width, height]` in points.
    pub rect: [f32; 4],
    /// False while the field is scrolled out of the visible area: the shell keeps the
    /// keyboard but hides its field.
    pub visible: bool,
    /// Background, text and accent colours, RGBA.
    pub background: [u8; 4],
    /// Text colour, RGBA.
    pub text_color: [u8; 4],
    /// Caret colour, RGBA.
    pub accent: [u8; 4],
    /// The text now.
    pub text: String,
}

#[derive(Debug)]
struct Focus {
    generation: u64,
    revision: u64,
    request: TextInputRequest,
    visible: bool,
    /// The text as last agreed with the shell; a different text in the app state means the
    /// UI changed it.
    mirrored: String,
}

/// Focus bookkeeping for the native field and the keyboard.
#[derive(Debug, Default)]
pub struct TextInput {
    last_generation: u64,
    active: Option<Focus>,
    keyboard: f32,
}

impl TextInput {
    /// After each frame: what the UI reports (`None` = no text field has focus) and the
    /// text now in the app state. A new focus gets a new generation.
    pub fn update(&mut self, request: Option<TextInputRequest>, visible: bool, text: &str) {
        match (request, &mut self.active) {
            (None, active) => *active = None,
            (Some(request), Some(focus)) => {
                focus.request = request;
                focus.visible = visible;
                if focus.mirrored != text {
                    focus.mirrored = text.to_owned();
                    focus.revision += 1;
                }
            }
            (Some(request), active @ None) => {
                self.last_generation += 1;
                *active = Some(Focus {
                    generation: self.last_generation,
                    revision: 1,
                    request,
                    visible,
                    mirrored: text.to_owned(),
                });
            }
        }
    }

    /// Whether `generation` is the focus that is active now. A late event for an earlier
    /// focus (or for none) is stale.
    #[must_use]
    pub fn is_current(&self, generation: u64) -> bool {
        self.active
            .as_ref()
            .is_some_and(|f| f.generation == generation)
    }

    /// Records text accepted from the shell. `received` is what the shell sent (after the
    /// UTF-8 check), `stored` what was kept; if they differ the shell's field is wrong and
    /// gets the stored text back through a new revision.
    pub fn accepted(&mut self, received: &str, stored: &str) {
        if let Some(focus) = &mut self.active {
            focus.mirrored = stored.to_owned();
            if received != stored {
                focus.revision += 1;
            }
        }
    }

    /// Forces the shell to take the stored text again (it sent something refused).
    pub fn resync(&mut self) {
        if let Some(focus) = &mut self.active {
            focus.revision += 1;
        }
    }

    /// Whether a native keyboard is wanted now.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Where the shell says the keyboard reaches up to, in points (0 = none). Only the
    /// shell's own field cares: a page's keyboard is the web view's business.
    pub fn set_keyboard(&mut self, overlap: f32) {
        self.keyboard = if overlap.is_finite() {
            overlap.max(0.0)
        } else {
            0.0
        };
    }

    /// The keyboard height to lay the UI out around: zero unless our own field is the one
    /// that has the keyboard, so a keyboard raised by a web page never moves Krypa's UI.
    #[must_use]
    pub fn keyboard_for_layout(&self) -> f32 {
        if self.active.is_some() {
            self.keyboard
        } else {
            0.0
        }
    }

    /// What to tell the shell, or `None` when no field has focus.
    #[must_use]
    pub fn info(&self, text: &str) -> Option<TextInputInfo> {
        let f = self.active.as_ref()?;
        let r = f.request.rect;
        let TextPurpose::Address = f.request.purpose;
        Some(TextInputInfo {
            generation: f.generation,
            revision: f.revision,
            purpose: "address",
            placeholder: f.request.placeholder,
            rect: [r.min.x, r.min.y, r.width(), r.height()],
            visible: f.visible,
            background: f.request.background,
            text_color: f.request.text,
            accent: f.request.accent,
            text: text.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Rect};

    fn request() -> TextInputRequest {
        TextInputRequest {
            rect: Rect::from_min_size(pos2(16.0, 100.0), vec2(300.0, 48.0)),
            purpose: TextPurpose::Address,
            placeholder: "Search or enter address",
            background: [255, 255, 255, 255],
            text: [0, 0, 0, 255],
            accent: [0, 0, 255, 255],
        }
    }

    /// Why: a newline or tab pasted into the field must not become part of an address, and
    /// bidi controls must not make the shown text differ from what loads.
    #[test]
    fn control_and_bidi_characters_are_stripped() {
        let raw = "exa\u{0}mple\n.com\t/\u{202E}evil\u{2066}x\u{85}\u{7F}\u{FEFF}";
        assert_eq!(sanitize(raw.as_bytes()).unwrap(), "example.com/evilx");
    }

    #[test]
    fn ordinary_international_text_and_emoji_survive() {
        let raw = "münchen.de/日本語 ☕ \u{200D}";
        assert_eq!(sanitize(raw.as_bytes()).unwrap(), raw);
    }

    /// Why: text from Swift is untrusted. Invalid UTF-8 must be an error, never a panic and
    /// never lossy-converted into something that looks valid.
    #[test]
    fn invalid_utf8_is_refused() {
        for bad in [&[0xFF, 0xFE][..], &[0xC3][..], &[0xED, 0xA0, 0x80][..]] {
            assert_eq!(sanitize(bad), Err(TextError::NotUtf8));
        }
    }

    #[test]
    fn text_is_cut_at_the_cap_on_a_character_boundary() {
        // 3-byte characters: the cap (8192) is not a multiple of 3, a naive byte cut would
        // split a character.
        let raw = "あ".repeat(5000);
        let out = sanitize(raw.as_bytes()).unwrap();
        assert!(out.len() <= MAX_TEXT_BYTES);
        assert_eq!(out.len(), (MAX_TEXT_BYTES / 3) * 3);
        assert!(out.chars().all(|c| c == 'あ'));
    }

    #[test]
    fn absurd_raw_sizes_are_refused_before_being_read() {
        let big = vec![b'a'; MAX_RAW_BYTES + 1];
        assert_eq!(sanitize(&big), Err(TextError::TooLarge));
        assert_eq!(
            sanitize(&big[..MAX_RAW_BYTES]).unwrap().len(),
            MAX_TEXT_BYTES
        );
    }

    #[test]
    fn empty_input_is_fine() {
        assert_eq!(sanitize(b"").unwrap(), "");
    }

    /// Why: the keyboard must follow the field's focus exactly: up when a field gets it,
    /// down when it ends.
    #[test]
    fn focus_starts_and_ends_with_the_ui_report() {
        let mut t = TextInput::default();
        assert!(!t.is_active());
        assert!(t.info("").is_none());
        t.update(Some(request()), true, "");
        assert!(t.is_active());
        let info = t.info("").unwrap();
        assert_eq!((info.generation, info.revision), (1, 1));
        assert_eq!(info.rect, [16.0, 100.0, 300.0, 48.0]);
        t.update(None, true, "");
        assert!(!t.is_active());
        assert!(t.info("").is_none());
    }

    /// Why: a keystroke that was in flight when the field lost focus (or an event from the
    /// previous focus) must not edit the address of the next one.
    #[test]
    fn events_of_an_ended_focus_are_stale() {
        let mut t = TextInput::default();
        t.update(Some(request()), true, "");
        assert!(t.is_current(1));
        t.update(None, true, "");
        assert!(!t.is_current(1), "no focus: everything is stale");
        t.update(Some(request()), true, "");
        assert!(!t.is_current(1), "the second focus has its own number");
        assert!(t.is_current(2));
        assert!(!t.is_current(0));
        assert!(!t.is_current(3));
    }

    #[test]
    fn the_same_focus_across_frames_keeps_its_generation() {
        let mut t = TextInput::default();
        for _ in 0..5 {
            t.update(Some(request()), true, "");
        }
        assert_eq!(t.info("").unwrap().generation, 1);
    }

    /// Why: when Rust changes the text (cleared after submit, sanitised), the shell must
    /// notice; when the user types, it must not be told to rewrite its own field (that
    /// would fight the cursor and an IME composition).
    #[test]
    fn the_revision_moves_only_when_rust_changed_the_text() {
        let mut t = TextInput::default();
        t.update(Some(request()), true, "");
        let first = t.info("").unwrap().revision;

        // The user types "abc": accepted as is, the UI then sees the same text.
        t.accepted("abc", "abc");
        t.update(Some(request()), true, "abc");
        assert_eq!(t.info("abc").unwrap().revision, first);

        // The user pastes text with a newline: stored differently, the field must be fixed.
        t.accepted("a\nb", "ab");
        t.update(Some(request()), true, "ab");
        assert_eq!(t.info("ab").unwrap().revision, first + 1);

        // The UI itself changes the text.
        t.update(Some(request()), true, "");
        assert_eq!(t.info("").unwrap().revision, first + 2);
    }

    /// Why: a keyboard raised by a web page's own input must not move Krypa's UI.
    #[test]
    fn a_page_keyboard_does_not_change_the_layout() {
        let mut t = TextInput::default();
        t.set_keyboard(336.0);
        assert_eq!(t.keyboard_for_layout(), 0.0, "no Krypa field has focus");
        t.update(Some(request()), true, "");
        assert_eq!(t.keyboard_for_layout(), 336.0);
        t.update(None, true, "");
        assert_eq!(t.keyboard_for_layout(), 0.0, "restored when the field ends");
    }

    #[test]
    fn nonsense_keyboard_reports_are_ignored() {
        let mut t = TextInput::default();
        t.update(Some(request()), true, "");
        for bad in [f32::NAN, f32::INFINITY, -10.0] {
            t.set_keyboard(bad);
            assert_eq!(t.keyboard_for_layout(), 0.0, "{bad}");
        }
    }
}
