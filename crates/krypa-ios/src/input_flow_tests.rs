//! The whole text-input path without a device: touches in, egui focus, the native-field
//! description out, text and submit back in. What the Swift shell does is the only part
//! these tests cannot reach.

use crate::accessibility::ElementRole;
use crate::app::{App, TextEventError};
use crate::geometry::{Insets, Viewport};
use crate::input::Phase;
use crate::text_input::{TextError, TextEventKind};
use krypa_engine_api::EngineCommand;

const LABEL: &str = "Search or enter address";

fn app() -> App {
    let insets = Insets {
        top: 59.0,
        bottom: 34.0,
        ..Insets::default()
    };
    let mut app = App::new(Viewport::new(1179, 2556, 3.0, insets).unwrap()).unwrap();
    settle(&mut app);
    app
}

fn settle(app: &mut App) {
    for i in 0..6 {
        drop(app.frame(f64::from(i) * 0.016));
    }
}

fn field_center(app: &App) -> (f32, f32) {
    let e = app
        .accessibility()
        .elements()
        .iter()
        .find(|e| e.role == ElementRole::TextField && e.label == LABEL)
        .expect("the launcher exposes the address field");
    (e.x + e.w / 2.0, e.y + e.h / 2.0)
}

fn tap(app: &mut App, x: f32, y: f32) {
    app.touch(1, Phase::Began, x, y);
    settle(app);
    app.touch(1, Phase::Ended, x, y);
    settle(app);
}

fn focus_field(app: &mut App) -> u64 {
    let (x, y) = field_center(app);
    tap(app, x, y);
    app.text_input_info()
        .expect("tapping the field focuses it")
        .generation
}

/// Why: the keyboard must come up when, and only when, the address field is tapped.
#[test]
fn tapping_the_address_field_asks_for_the_keyboard_with_its_rectangle() {
    let mut app = app();
    assert!(app.text_input_info().is_none());
    let (x, y) = field_center(&app);
    tap(&mut app, x, y);
    let info = app.text_input_info().expect("focused");
    assert_eq!(info.purpose, "address");
    assert_eq!(info.placeholder, LABEL);
    assert!(info.visible);
    let [rx, ry, rw, rh] = info.rect;
    assert!((rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y));
}

/// Why: tapping outside must hide the keyboard, and a keystroke still in flight from the
/// hidden field must not edit anything afterwards.
#[test]
fn tapping_outside_ends_the_focus_and_late_text_is_rejected() {
    let mut app = app();
    let generation = focus_field(&mut app);
    app.text_input_event(generation, TextEventKind::Set, b"exam")
        .unwrap();
    // The header area: no control there.
    tap(&mut app, 300.0, 700.0);
    assert!(app.text_input_info().is_none(), "keyboard must hide");
    let err = app.text_input_event(generation, TextEventKind::Set, b"example.evil");
    assert_eq!(err, Err(TextEventError::Stale));
    assert_eq!(app.state().address_input, "exam");
}

/// Why: a new focus is a new generation, so events of the previous one cannot leak in.
#[test]
fn a_second_focus_ignores_events_of_the_first() {
    let mut app = app();
    let first = focus_field(&mut app);
    app.text_input_event(first, TextEventKind::Dismiss, b"")
        .unwrap();
    settle(&mut app);
    assert!(app.text_input_info().is_none());
    let second = focus_field(&mut app);
    assert_ne!(first, second);
    assert_eq!(
        app.text_input_event(first, TextEventKind::Set, b"x"),
        Err(TextEventError::Stale)
    );
}

/// Why: Go must load through the existing classification: a typed URL becomes a new
/// session at exactly that URL, and the keyboard goes away.
#[test]
fn submitting_a_typed_url_opens_it_and_hides_the_keyboard() {
    let mut app = app();
    let generation = focus_field(&mut app);
    let typed = b"http://127.0.0.1:8080/ios-ui/";
    app.text_input_event(generation, TextEventKind::Set, typed)
        .unwrap();
    app.text_input_event(generation, TextEventKind::Submit, typed)
        .unwrap();
    settle(&mut app);
    assert!(app.text_input_info().is_none(), "submit hides the keyboard");
    assert!(app.state().address_input.is_empty(), "the field is cleared");
    let mut opened = None;
    while let Some(c) = app.next_command() {
        if let EngineCommand::CreateSession { initial_url, .. } = c {
            opened = initial_url;
        }
    }
    assert_eq!(opened.unwrap().as_str(), "http://127.0.0.1:8080/ios-ui/");
}

/// Why: text without a host is a search; the provider question is the owner's, but the
/// route must be the same `classify_input` one.
#[test]
fn submitting_words_takes_the_search_route() {
    let mut app = app();
    let generation = focus_field(&mut app);
    app.text_input_event(generation, TextEventKind::Submit, b"rust lang")
        .unwrap();
    settle(&mut app);
    let mut url = None;
    while let Some(c) = app.next_command() {
        if let EngineCommand::CreateSession { initial_url, .. } = c {
            url = initial_url;
        }
    }
    let url = url.expect("a search session").to_string();
    assert!(url.contains("rust%20lang"), "{url}");
}

/// Why: text from Swift is untrusted. Nothing here may panic, and the stored text is
/// always clean, whatever arrives.
#[test]
fn hostile_text_is_cleaned_or_refused_and_never_panics() {
    let mut app = app();
    let generation = focus_field(&mut app);
    let before = app.text_input_info().unwrap().revision;

    app.text_input_event(
        generation,
        TextEventKind::Set,
        "a\nb\u{202E}c\u{0}".as_bytes(),
    )
    .unwrap();
    assert_eq!(app.state().address_input, "abc");
    settle(&mut app);
    assert!(
        app.text_input_info().unwrap().revision > before,
        "the shell must be told its field holds something else"
    );

    assert_eq!(
        app.text_input_event(generation, TextEventKind::Set, &[0xFF, 0xFE]),
        Err(TextEventError::Invalid(TextError::NotUtf8))
    );
    assert_eq!(
        app.state().address_input,
        "abc",
        "refused text changes nothing"
    );

    let huge = "a".repeat(100_000);
    app.text_input_event(generation, TextEventKind::Set, huge.as_bytes())
        .unwrap();
    assert_eq!(
        app.state().address_input.len(),
        crate::text_input::MAX_TEXT_BYTES
    );
}

/// Why: with the keyboard up the UI must lay out above it so the field and the Go button
/// stay visible, and go back when it is dismissed.
#[test]
fn the_keyboard_shrinks_the_layout_while_the_field_has_focus_and_restores_it() {
    let mut app = app();
    let full = app.ctx().content_rect().max.y;
    assert_eq!(full, 852.0 - 34.0);
    let generation = focus_field(&mut app);
    app.set_keyboard_overlap(336.0);
    settle(&mut app);
    assert_eq!(app.ctx().content_rect().max.y, 852.0 - 336.0);
    app.text_input_event(generation, TextEventKind::Dismiss, b"")
        .unwrap();
    app.set_keyboard_overlap(0.0);
    settle(&mut app);
    assert_eq!(app.ctx().content_rect().max.y, full);
}

/// Why: a page's own keyboard (web form) belongs to the web view; Krypa's UI must not
/// move for it.
#[test]
fn a_keyboard_raised_by_a_web_page_does_not_move_the_ui() {
    let mut app = app();
    let full = app.ctx().content_rect().max.y;
    app.set_keyboard_overlap(336.0);
    settle(&mut app);
    assert_eq!(app.ctx().content_rect().max.y, full);
    assert!(app.text_input_info().is_none());
}

/// Why: the field must stay reachable and in view in landscape, where the keyboard covers
/// half of a 393 pt tall screen.
#[test]
fn the_focused_field_is_scrolled_into_view_above_the_keyboard_in_landscape() {
    let insets = Insets {
        left: 59.0,
        right: 59.0,
        bottom: 21.0,
        ..Insets::default()
    };
    let mut app = App::new(Viewport::new(2556, 1179, 3.0, insets).unwrap()).unwrap();
    settle(&mut app);
    let generation = focus_field(&mut app);
    app.set_keyboard_overlap(200.0);
    settle(&mut app);
    settle(&mut app);
    let info = app.text_input_info().unwrap();
    let bottom = info.rect[1] + info.rect[3];
    assert!(info.visible);
    assert!(
        bottom <= 393.0 - 200.0 + 1.0,
        "field bottom {bottom} is under the keyboard"
    );
    assert_eq!(generation, info.generation);
}
