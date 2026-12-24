//! Buttons shared by every app screen. The key works directly or through Enter.
use super::{TextStyle, layout::fit, terminal::Key};
use crate::style::Style;
use unicode_width::UnicodeWidthStr;

pub(crate) struct Button<A> {
    pub(crate) key: &'static str,
    pub(crate) label: String,
    pub(crate) action: A,
    pub(crate) recommended: bool,
}

impl<A> Button<A> {
    pub(crate) fn new(key: &'static str, label: impl Into<String>, action: A) -> Self {
        Self {
            key,
            label: label.into(),
            action,
            recommended: false,
        }
    }
}

pub(super) fn first<A>(buttons: &[Button<A>]) -> usize {
    buttons
        .iter()
        .position(|button| button.recommended)
        .unwrap_or(0)
}

pub(super) fn pressed<A: Copy>(buttons: &[Button<A>], key: &Key) -> Option<A> {
    let name = match key {
        Key::Text(letter) => letter.to_string(),
        Key::Tab => "Tab".into(),
        _ => return None,
    };
    buttons
        .iter()
        .find(|button| button.key == name)
        .map(|button| button.action)
}

/// Returns the new focus after a vertical move.
pub(super) fn moved(focus: usize, count: usize, key: &Key) -> usize {
    match key {
        Key::Up => focus.saturating_sub(1),
        Key::Down => (focus + 1).min(count.saturating_sub(1)),
        Key::Home => 0,
        Key::End => count.saturating_sub(1),
        _ => focus,
    }
}

pub(super) fn rows<A>(
    buttons: &[Button<A>],
    focus: Option<usize>,
    width: usize,
    style: &Style,
) -> Vec<String> {
    let widest = buttons
        .iter()
        .map(|button| button.label.width())
        .max()
        .unwrap_or_default();
    let keys = buttons
        .iter()
        .map(|button| button.key.width())
        .max()
        .unwrap_or_default();
    // Keep the shortcut visible when a long target has to be shortened.
    let label_width = widest.min(width.saturating_sub(keys + 8));
    buttons
        .iter()
        .enumerate()
        .map(|(index, button)| {
            let focused = focus == Some(index);
            let label = fit(&button.label, label_width);
            let gap = " ".repeat(label_width.saturating_sub(label.width()));
            let text = fit(
                &format!(
                    "{} [ {label}{gap}  {:>keys$} ]",
                    if focused { ">" } else { " " },
                    button.key
                ),
                width,
            );
            let note = if button.recommended && text.width() + 13 <= width {
                style.ok("  recommended")
            } else {
                String::new()
            };
            let tone: TextStyle = if focused {
                Style::focus
            } else {
                Style::command
            };
            format!("{}{note}", tone(style, &text))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_starts_on_the_recommended_button_and_stays_in_range() {
        let mut buttons = [Button::new("c", "Check", 1), Button::new("s", "Sync", 2)];
        assert_eq!(first(&buttons), 0);
        buttons[1].recommended = true;
        assert_eq!(first(&buttons), 1);
        assert_eq!(moved(1, 2, &Key::Down), 1);
        assert_eq!(moved(0, 2, &Key::Up), 0);
        assert_eq!(pressed(&buttons, &Key::Text('s')), Some(2));
        assert_eq!(pressed(&buttons, &Key::Text('x')), None);
    }
}
