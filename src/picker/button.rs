//! Commands shared by every app screen. The key works directly or through the bar.
use super::terminal::Key;

pub(crate) struct Button<A> {
    pub(crate) key: &'static str,
    pub(crate) label: String,
    pub(crate) action: A,
    /// Why this is the suggested next step.
    pub(crate) reason: Option<String>,
}

impl<A> Button<A> {
    pub(crate) fn new(key: &'static str, label: impl Into<String>, action: A) -> Self {
        Self {
            key,
            label: label.into(),
            action,
            reason: None,
        }
    }

    pub(crate) fn suggested(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }
}

pub(super) fn first<A>(buttons: &[Button<A>]) -> usize {
    buttons
        .iter()
        .position(|button| button.reason.is_some())
        .unwrap_or(0)
}

pub(super) fn pressed<A: Copy>(buttons: &[Button<A>], key: &Key) -> Option<A> {
    let name = match key {
        Key::Text(letter) => letter.to_string(),
        _ => return None,
    };
    buttons
        .iter()
        .find(|button| button.key == name)
        .map(|button| button.action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_starts_on_the_suggested_button() {
        let mut buttons = [Button::new("c", "Check", 1), Button::new("s", "Sync", 2)];
        assert_eq!(first(&buttons), 0);
        buttons[1].reason = Some("not cloned yet".into());
        assert_eq!(first(&buttons), 1);
        assert_eq!(pressed(&buttons, &Key::Text('s')), Some(2));
        assert_eq!(pressed(&buttons, &Key::Text('x')), None);
    }
}
