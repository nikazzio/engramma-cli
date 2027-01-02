//! Saved widths are relative to the space left after both separators.
use crate::{config, storage::Snapshot};
use crate::{
    picker::{layout, terminal::Mouse},
    style::Style,
};
use std::{io, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
struct Sizes {
    left: usize,
    middle: usize,
    available: usize,
}

const TREE: usize = 28;
const PANEL: usize = 32;

fn path() -> PathBuf {
    config::directory("XDG_STATE_HOME", ".local/state").join("engramma/dashboard-widths")
}

impl Sizes {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split_whitespace();
        let mut next = || parts.next()?.parse::<u16>().ok().map(usize::from);
        let (left, middle, available) = (next()?, next()?, next()?);
        (parts.next().is_none()
            && left >= TREE
            && middle >= PANEL
            && left + middle + PANEL <= available)
            .then_some(Self {
                left,
                middle,
                available,
            })
    }

    fn scaled(self, available: usize) -> (usize, usize) {
        let scale = |n| (n * available + self.available / 2) / self.available;
        let left = scale(self.left).clamp(TREE, available - 2 * PANEL);
        let middle = scale(self.middle).clamp(PANEL, available - left - PANEL);
        (left, middle)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    First,
    Second,
}

#[derive(Default)]
pub(super) struct Dividers {
    saved: Option<Sizes>,
    hover: Option<Drag>,
    drag: Option<Drag>,
    preview: Option<Sizes>,
}

impl Dividers {
    pub fn load() -> Self {
        let saved = Snapshot::read(&path())
            .ok()
            .and_then(|s| Sizes::parse(s.text().ok()??));
        Self {
            saved,
            ..Self::default()
        }
    }

    pub fn widths(&self, columns: usize, left: usize) -> (usize, usize) {
        let available = columns - 6;
        self.preview
            .or(self.saved)
            .map_or((left, (available - left) / 2), |s| s.scaled(available))
    }

    pub fn hint(&self) -> Option<&'static str> {
        if self.drag.is_some() {
            Some("Resizing columns · Release to save")
        } else {
            self.hover.map(|_| "Drag left or right to resize columns")
        }
    }

    pub fn columns(&self, widths: (usize, usize), style: &Style) -> Columns {
        let marker = |side| {
            if self.drag == Some(side) {
                style.focus(if style.ascii_icons() { " # " } else { " ║ " })
            } else if self.hover == Some(side) {
                style.cyan(if style.ascii_icons() { " : " } else { " ┃ " })
            } else {
                layout::divider(style)
            }
        };
        Columns {
            widths,
            first: marker(Drag::First),
            second: marker(Drag::Second),
        }
    }

    fn hit(x: usize, (left, middle): (usize, usize)) -> Option<Drag> {
        if x == left + 2 {
            Some(Drag::First)
        } else if x == left + middle + 5 {
            Some(Drag::Second)
        } else {
            None
        }
    }

    pub fn hover(&mut self, x: usize, widths: (usize, usize)) -> bool {
        let next = Self::hit(x, widths);
        if self.drag.is_none() && next == self.hover {
            return false;
        }
        self.cancel();
        self.hover = next;
        true
    }

    pub fn cancel(&mut self) {
        self.hover = None;
        self.drag = None;
        self.preview = None;
    }

    pub fn mouse(
        &mut self,
        event: Mouse,
        x: usize,
        columns: usize,
        (left, middle): (usize, usize),
    ) -> io::Result<()> {
        if event == Mouse::Press {
            self.cancel();
            self.drag = Self::hit(x, (left, middle));
            return Ok(());
        }
        let Some(drag) = &self.drag else {
            return Ok(());
        };
        let available = columns - 6;
        let (new_left, new_middle) = match drag {
            Drag::First => {
                let width = x.saturating_sub(2).clamp(TREE, left + middle - PANEL);
                (width, left + middle - width)
            }
            Drag::Second => (
                left,
                x.saturating_sub(left + 5)
                    .clamp(PANEL, available - left - PANEL),
            ),
        };
        if (left, middle) != (new_left, new_middle) {
            self.preview = Some(Sizes {
                left: new_left,
                middle: new_middle,
                available,
            });
        }
        if event == Mouse::Release {
            self.drag = None;
            if let Some(s) = self.preview.take() {
                self.saved = Some(s);
                Snapshot::read(&path())?
                    .publish(format!("{} {} {}\n", s.left, s.middle, s.available).as_bytes())?;
            }
        }
        Ok(())
    }
}

pub(in crate::picker) struct Columns {
    pub widths: (usize, usize),
    pub first: String,
    pub second: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hovering_only_redraws_when_the_highlight_changes() {
        let mut d = Dividers::default();
        let style = Style::test();
        let widths = (46, 48);
        assert!(!d.hover(20, widths));
        assert!(d.hover(48, widths));
        assert!(!d.hover(48, widths));
        assert_eq!(d.columns(widths, &style).first, " : ");
        assert!(d.hover(99, widths));
        let panes = d.columns(widths, &style);
        assert_eq!(panes.first, " | ");
        assert_eq!(panes.second, " : ");
        d.mouse(Mouse::Press, 99, 149, widths).unwrap();
        assert_eq!(d.columns(widths, &style).second, " # ");
        d.mouse(Mouse::Release, 99, 149, widths).unwrap();
        assert!(d.hint().is_none());
        assert!(d.saved.is_none());
        assert!(d.hover(48, widths));
        assert!(d.hover(47, widths));
        assert!(d.hint().is_none());
    }

    #[test]
    fn proportions_respect_minimums_and_ignore_corrupt_state() {
        for input in ["", "28 40 0", "28 32 91", "1 2 3 4", "65536 45 65535"] {
            assert_eq!(Sizes::parse(input), None);
        }
        let sizes = Sizes::parse("45 60 150").unwrap();
        assert_eq!(sizes.scaled(200), (60, 80));
        assert_eq!(Sizes::parse("200 40 272").unwrap().scaled(103), (39, 32));
    }
}
