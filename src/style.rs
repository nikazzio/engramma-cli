use crate::config::{Config, variable};
use std::io::{self, IsTerminal};
use std::path::Path;

pub(crate) fn shell_path(path: &Path) -> String {
    let shown = crate::config::short(path);
    if let Some(relative) = shown.strip_prefix("~/") {
        format!("~/{}", shell_quote(relative))
    } else {
        shell_quote(&shown)
    }
}

pub(crate) fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".into();
    }
    if value.chars().any(char::is_control) {
        let escaped: String = value
            .chars()
            .map(|c| match c {
                '\\' => "\\\\".into(),
                '\'' => "\\'".into(),
                c if c.is_control() => format!("\\u{:04x}", u32::from(c)),
                _ => c.to_string(),
            })
            .collect();
        return format!("$'{escaped}'");
    }
    let mut result = String::new();
    for c in value.chars() {
        if !(c.is_alphanumeric() || "/._-+:,@%=".contains(c)) {
            result.push('\\');
        }
        result.push(c);
    }
    result
}

#[derive(Clone, Copy)]
pub(crate) struct Style {
    enabled: bool,
    pub(crate) plain: bool,
    palette: Palette,
    warning: &'static str,
    icons: Icons,
}

#[derive(Clone, Copy)]
enum Palette {
    Basic,
    Mocha,
    Light,
}

#[derive(Clone, Copy)]
enum Icons {
    Nerd,
    Unicode,
    Ascii,
}

impl Style {
    /// ASCII icons and no color, whatever the terminal of the tests.
    #[cfg(test)]
    pub(crate) fn test() -> Self {
        Self {
            enabled: false,
            plain: true,
            palette: Palette::Basic,
            warning: "!",
            icons: Icons::Ascii,
        }
    }

    pub(crate) fn new(config: &Config, plain: bool, flag: Option<&str>) -> Self {
        let tty = io::stdout().is_terminal();
        let term = variable("TERM").unwrap_or_else(|| "dumb".into());
        let force = ["FORCE_COLOR", "CLICOLOR_FORCE"]
            .iter()
            .any(|k| variable(k).is_some_and(|s| s != "0"));
        let setting = config.get("color");
        let mode = flag.unwrap_or_else(|| {
            if plain {
                "never"
            } else if matches!(
                variable("ENGRAMMA_COLOR").as_deref(),
                Some("auto" | "always" | "never")
            ) {
                &setting
            } else if force {
                "always"
            } else if variable("NO_COLOR").is_some() {
                "never"
            } else {
                &setting
            }
        });
        let enabled = mode == "always" || (mode == "auto" && tty && term != "dumb");
        let theme = config.get("theme");
        let mocha = theme == "mocha"
            || (theme == "auto"
                && (matches!(
                    variable("COLORTERM").as_deref(),
                    Some("truecolor" | "24bit")
                ) || ["WT_SESSION", "KITTY_WINDOW_ID", "ALACRITTY_SOCKET"]
                    .iter()
                    .any(|k| variable(k).is_some())
                    || matches!(
                        variable("TERM_PROGRAM").as_deref(),
                        Some("vscode" | "iTerm.app" | "WezTerm" | "ghostty" | "Hyper")
                    )
                    || term.contains("direct")
                    || matches!(term.as_str(), "xterm-kitty" | "xterm-ghostty")));
        let icons = match if plain {
            "ascii".into()
        } else {
            config.get("icons")
        }
        .as_str()
        {
            "nerd" => Icons::Nerd,
            "unicode" => Icons::Unicode,
            "auto" if tty && !plain => Icons::Unicode,
            _ => Icons::Ascii,
        };
        let warning = match icons {
            Icons::Nerd => "\u{f071}",
            Icons::Unicode => "▲",
            Icons::Ascii => "!",
        };
        Self {
            enabled,
            plain,
            palette: if theme == "light" {
                Palette::Light
            } else if mocha {
                Palette::Mocha
            } else {
                Palette::Basic
            },
            warning,
            icons,
        }
    }

    fn paint(&self, text: &str, basic: &str, dark: &str, light: &str, bold: bool) -> String {
        if !self.enabled {
            return text.into();
        }
        let prefix = if bold { "\x1b[1m" } else { "" };
        let code = match self.palette {
            Palette::Basic => basic.to_owned(),
            Palette::Mocha => format!("38;2;{dark}"),
            Palette::Light => format!("38;2;{light}"),
        };
        format!("{prefix}\x1b[{code}m{text}\x1b[0m")
    }

    pub(crate) fn error_icon(&self) -> &'static str {
        match self.icons {
            Icons::Ascii => "x",
            Icons::Unicode => "✖",
            Icons::Nerd => "\u{f00d}",
        }
    }

    pub(crate) fn info(&self) -> String {
        self.cyan(match self.icons {
            Icons::Ascii => "i",
            Icons::Unicode => "•",
            Icons::Nerd => "\u{f05a}",
        })
    }

    pub(crate) fn suggestion(&self) -> &'static str {
        match self.icons {
            Icons::Ascii => ">",
            Icons::Unicode => "↳",
            Icons::Nerd => "\u{f054}",
        }
    }

    pub(crate) fn warning_icon(&self) -> &'static str {
        self.warning
    }
    pub(crate) fn warning(&self) -> String {
        self.warn(self.warning)
    }
    pub(crate) fn ok(&self, text: &str) -> String {
        self.paint(text, "92", "166;227;161", "35;100;48", false)
    }
    pub(crate) fn rule(&self, text: &str) -> String {
        self.paint(text, "90", "88;91;112", "105;113;127", false)
    }
    /// Closes the header of every screen.
    pub(crate) fn brand_rule(&self, width: usize) -> String {
        self.brand_text(&if self.ascii_icons() { "-" } else { "─" }.repeat(width))
    }
    pub(crate) fn horizontal_rule(&self, width: usize) -> String {
        self.rule(&if self.ascii_icons() { "-" } else { "─" }.repeat(width))
    }
    pub(crate) fn changed(&self, text: &str) -> String {
        self.paint(text, "36", "148;226;213", "14;105;98", false)
    }
    pub(crate) fn dim(&self, text: &str) -> String {
        self.paint(text, "37", "127;132;156", "88;96;111", false)
    }
    pub(crate) fn text(&self, text: &str) -> String {
        self.paint(text, "39", "205;214;244", "39;46;62", false)
    }
    pub(crate) fn title(&self, text: &str) -> String {
        self.paint(text, "97", "180;190;254", "52;65;158", true)
    }
    pub(crate) fn reference(&self, text: &str) -> String {
        self.paint(text, "95", "245;194;231", "135;49;106", false)
    }
    pub(crate) fn warn(&self, text: &str) -> String {
        self.paint(text, "93", "249;226;175", "121;81;4", false)
    }
    pub(crate) fn cyan(&self, text: &str) -> String {
        self.paint(text, "96", "137;220;235", "17;102;126", false)
    }
    pub(crate) fn command(&self, text: &str) -> String {
        self.paint(text, "96", "148;226;213", "14;105;98", false)
    }
    pub(crate) fn bold(&self, text: &str) -> String {
        if self.enabled {
            format!("\x1b[1m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
    pub(crate) fn focus(&self, text: &str) -> String {
        if self.enabled {
            format!("\x1b[7m{}", self.title(text))
        } else {
            text.into()
        }
    }

    pub(crate) fn uses_color(&self) -> bool {
        self.enabled
    }
    pub(crate) fn brand(&self) -> String {
        self.brand_text("engramma")
    }
    pub(crate) fn brand_text(&self, text: &str) -> String {
        if !self.enabled {
            return text.to_owned();
        }
        let colors = match self.palette {
            Palette::Light => return self.title(text),
            Palette::Mocha => [
                "255;60;200",
                "255;90;230",
                "225;120;255",
                "180;150;255",
                "130;180;255",
                "80;210;255",
                "40;235;255",
                "60;255;220",
            ],
            Palette::Basic => [
                "1;95", "1;95", "1;95", "1;95", "1;94", "1;94", "1;96", "1;96",
            ],
        };
        let mut brand = String::from("\x1b[1m");
        let width = text.chars().count();
        let mut previous = "";
        for (index, letter) in text.chars().enumerate() {
            let color = colors[index * colors.len() / width];
            if color != previous {
                brand.push_str(if matches!(self.palette, Palette::Mocha) {
                    "\x1b[38;2;"
                } else {
                    "\x1b["
                });
                brand.push_str(color);
                brand.push('m');
                previous = color;
            }
            brand.push(letter);
        }
        brand.push_str("\x1b[0m");
        brand
    }
    pub(crate) fn ascii_icons(&self) -> bool {
        matches!(self.icons, Icons::Ascii)
    }
    pub(crate) fn arrow(&self) -> &'static str {
        match self.icons {
            Icons::Nerd => "\u{f061}",
            Icons::Unicode => "⟶",
            Icons::Ascii => "->",
        }
    }
    pub(crate) fn message(&self, text: &str) -> String {
        text.replace('→', self.arrow())
    }
    pub(crate) fn present(&self) -> &'static str {
        if self.ascii_icons() { "*" } else { "●" }
    }
    pub(crate) fn absent(&self) -> &'static str {
        if self.ascii_icons() { "." } else { "○" }
    }
    pub(crate) fn ahead(&self) -> &'static str {
        if self.ascii_icons() { "^" } else { "↑" }
    }
    pub(crate) fn behind(&self) -> &'static str {
        if self.ascii_icons() { "v" } else { "↓" }
    }
    pub(crate) fn preview(&self) -> &'static str {
        match self.icons {
            Icons::Nerd => "\u{f06e}",
            Icons::Unicode => "◇",
            Icons::Ascii => "~",
        }
    }
    pub(crate) fn ok_icon(&self) -> &'static str {
        match self.icons {
            Icons::Nerd => "\u{f00c}",
            Icons::Unicode => "✔",
            Icons::Ascii => "o",
        }
    }
    pub(crate) fn done_icon(&self) -> &'static str {
        match self.icons {
            Icons::Nerd => "\u{f067}",
            Icons::Unicode => "✚",
            Icons::Ascii => "+",
        }
    }
    pub(crate) fn repo(&self, text: &str) -> String {
        self.paint(text, "95", "203;166;247", "97;55;153", true)
    }
    pub(crate) fn file(&self, text: &str) -> String {
        self.paint(text, "93", "250;179;135", "139;62;22", false)
    }
    pub(crate) fn error(&self, text: &str) -> String {
        self.paint(text, "91", "243;139;168", "164;38;62", false)
    }
}
