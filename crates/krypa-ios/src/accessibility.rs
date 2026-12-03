//! The chrome's accessibility elements for the shell, taken from egui's own AccessKit tree.
//!
//! egui already describes every control it draws (role, name, rectangle, enabled). The Metal
//! view is one opaque layer to UIKit, so Swift needs that description to expose real
//! `UIAccessibilityElement`s: VoiceOver reads them and XCUITest finds and taps them. They are
//! generated from the same widgets that are drawn, never written separately, so they cannot
//! describe something that is not there. Only the data crosses the C ABI (JSON); the AccessKit
//! iOS adapter is not used (ADR-0004).

use egui::accesskit::{Role, TreeUpdate};
use serde::Serialize;

/// Most elements handed to the shell.
pub const MAX_ELEMENTS: usize = 200;
/// Longest label kept, in characters.
const MAX_LABEL_CHARS: usize = 200;

/// What kind of thing an element is, as the shell maps it to UIKit traits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ElementRole {
    /// Activated by a tap (buttons, switches, check boxes).
    Button,
    /// A text field.
    TextField,
    /// Static text.
    Text,
}

/// One accessibility element: rectangle in points in the Metal view's coordinates.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Element {
    /// Kind.
    pub role: ElementRole,
    /// Spoken name.
    pub label: String,
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
    /// False for a control that is shown but cannot be used now.
    pub enabled: bool,
}

fn role_of(role: Role) -> Option<ElementRole> {
    match role {
        Role::Button | Role::Switch | Role::CheckBox | Role::RadioButton => {
            Some(ElementRole::Button)
        }
        Role::TextInput | Role::MultilineTextInput | Role::SearchInput => {
            Some(ElementRole::TextField)
        }
        Role::Label | Role::Heading => Some(ElementRole::Text),
        _ => None,
    }
}

fn clean_label(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MAX_LABEL_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Elements of one egui pass, top to bottom then left to right (reading order). egui sends
/// the whole tree every pass, so nothing from earlier passes is kept. Nodes without a name or
/// with an unusable rectangle are left out, and a caption that only repeats the name of the
/// control next to it is dropped so VoiceOver does not read everything twice.
#[must_use]
pub fn elements(update: &TreeUpdate) -> Vec<Element> {
    let mut out: Vec<Element> = Vec::new();
    for (_, node) in &update.nodes {
        let Some(role) = role_of(node.role()) else {
            continue;
        };
        let Some(b) = node.bounds() else { continue };
        let (x, y, w, h) = (
            b.x0 as f32,
            b.y0 as f32,
            (b.x1 - b.x0) as f32,
            (b.y1 - b.y0) as f32,
        );
        if ![x, y, w, h].iter().all(|v| v.is_finite()) || w < 1.0 || h < 1.0 {
            continue;
        }
        let raw = node.label().or_else(|| node.value()).unwrap_or_default();
        let label = clean_label(raw);
        if label.is_empty() {
            continue;
        }
        out.push(Element {
            role,
            label,
            x,
            y,
            w,
            h,
            enabled: !node.is_disabled(),
        });
    }
    let interactive: Vec<String> = out
        .iter()
        .filter(|e| e.role != ElementRole::Text)
        .map(|e| e.label.clone())
        .collect();
    out.retain(|e| e.role != ElementRole::Text || !interactive.contains(&e.label));
    out.sort_by(|a, b| {
        a.y.total_cmp(&b.y)
            .then(a.x.total_cmp(&b.x))
            .then_with(|| a.label.cmp(&b.label))
    });
    out.truncate(MAX_ELEMENTS);
    out
}

/// The latest elements and a revision that moves only when they change.
#[derive(Debug, Default)]
pub struct Accessibility {
    elements: Vec<Element>,
    revision: u64,
}

impl Accessibility {
    /// Takes the tree of the pass that was just drawn.
    pub fn update(&mut self, update: &TreeUpdate) {
        let next = elements(update);
        if next != self.elements {
            self.elements = next;
            self.revision += 1;
        }
    }

    /// Changes whenever the element list changes.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The current elements.
    #[must_use]
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    /// The elements as JSON for the shell.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.elements).unwrap_or_else(|_| "[]".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Node, NodeId, Rect, TreeId, TreeInfo};

    fn node(role: Role, label: &str, x: f64, y: f64, w: f64, h: f64) -> (NodeId, Node) {
        let mut n = Node::new(role);
        n.set_label(label);
        n.set_bounds(Rect {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        });
        (NodeId(x as u64 * 1000 + y as u64 + 1), n)
    }

    fn tree(nodes: Vec<(NodeId, Node)>) -> TreeUpdate {
        TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(NodeId(0))),
            tree_id: TreeId::ROOT,
            focus: NodeId(0),
        }
    }

    /// Why: VoiceOver and XCUITest must find controls by their real name and rectangle,
    /// in reading order, and a disabled control must say so.
    #[test]
    fn controls_become_named_elements_in_reading_order() {
        let mut disabled = node(Role::Button, "Back", 0.0, 800.0, 44.0, 44.0);
        disabled.1.set_disabled();
        let update = tree(vec![
            node(Role::Button, "Reload", 340.0, 60.0, 44.0, 44.0),
            disabled,
            node(
                Role::TextInput,
                "Search or enter address",
                16.0,
                150.0,
                300.0,
                48.0,
            ),
            node(Role::Window, "root", 0.0, 0.0, 390.0, 844.0),
        ]);
        let e = elements(&update);
        let names: Vec<_> = e.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(names, ["Reload", "Search or enter address", "Back"]);
        assert_eq!(e[1].role, ElementRole::TextField);
        assert!(e[0].enabled && !e[2].enabled);
        assert_eq!((e[1].x, e[1].y, e[1].w, e[1].h), (16.0, 150.0, 300.0, 48.0));
    }

    #[test]
    fn unnamed_or_degenerate_nodes_are_not_exposed() {
        let update = tree(vec![
            node(Role::Button, "", 0.0, 0.0, 44.0, 44.0),
            node(Role::Button, "Zero width", 0.0, 0.0, 0.0, 44.0),
            node(Role::Button, "Not finite", f64::NAN, 0.0, 44.0, 44.0),
            node(Role::Button, "Fine", 0.0, 100.0, 44.0, 44.0),
        ]);
        let names: Vec<_> = elements(&update).into_iter().map(|e| e.label).collect();
        assert_eq!(names, ["Fine"]);
    }

    /// Why: a caption that repeats its control's name would be read twice.
    #[test]
    fn a_caption_that_repeats_a_control_name_is_dropped() {
        let update = tree(vec![
            node(Role::Label, "Go", 0.0, 0.0, 40.0, 20.0),
            node(Role::Button, "Go", 300.0, 150.0, 64.0, 48.0),
            node(Role::Label, "Recent pages", 0.0, 300.0, 100.0, 20.0),
        ]);
        let e = elements(&update);
        assert_eq!(e.len(), 2);
        assert!(e
            .iter()
            .any(|e| e.role == ElementRole::Text && e.label == "Recent pages"));
    }

    /// Why: labels can derive from page titles; they must not carry control characters or
    /// grow without bound into UIKit.
    #[test]
    fn labels_are_cleaned_and_capped() {
        let long = format!("A\nB\u{0}{}", "x".repeat(1000));
        let e = elements(&tree(vec![node(Role::Button, &long, 0.0, 0.0, 44.0, 44.0)]));
        assert!(e[0].label.starts_with("ABxx"));
        assert_eq!(e[0].label.chars().count(), MAX_LABEL_CHARS);
        let many: Vec<_> = (0..500)
            .map(|i| {
                node(
                    Role::Button,
                    &format!("b{i}"),
                    0.0,
                    f64::from(i) * 50.0,
                    44.0,
                    44.0,
                )
            })
            .collect();
        assert_eq!(elements(&tree(many)).len(), MAX_ELEMENTS);
    }

    #[test]
    fn the_revision_moves_only_when_the_elements_change() {
        let mut a = Accessibility::default();
        let t = tree(vec![node(Role::Button, "Reload", 0.0, 0.0, 44.0, 44.0)]);
        a.update(&t);
        let r = a.revision();
        a.update(&t);
        assert_eq!(a.revision(), r, "same tree, same revision");
        a.update(&tree(vec![node(
            Role::Button,
            "Stop",
            0.0,
            0.0,
            44.0,
            44.0,
        )]));
        assert_eq!(a.revision(), r + 1);
        assert!(a.to_json().contains("\"role\":\"button\""));
    }
}
