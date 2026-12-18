use crate::config::{Config, variable};
use std::io::{self, IsTerminal};

pub(crate) struct Style {
    enabled: bool,
    mocha: bool,
    warning: &'static str,
}

impl Style {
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
        let warning = match config.get("icons").as_str() {
            "nerd" => "\u{f071}",
            "unicode" => "▲",
            "auto" if tty && !plain => "▲",
            _ => "!",
        };
        Self {
            enabled,
            mocha,
            warning,
        }
    }

    fn paint(&self, text: &str, basic: &str, rgb: &str, bold: bool) -> String {
        if !self.enabled {
            return text.into();
        }
        let prefix = if bold { "\x1b[1m" } else { "" };
        let code = if self.mocha {
            format!("38;2;{rgb}")
        } else {
            basic.into()
        };
        format!("{prefix}\x1b[{code}m{text}\x1b[0m")
    }

    pub(crate) fn warning(&self) -> String {
        self.warn(self.warning)
    }
    pub(crate) fn ok(&self, text: &str) -> String {
        self.paint(text, "92", "166;227;161", false)
    }
    pub(crate) fn dim(&self, text: &str) -> String {
        self.paint(text, "37", "127;132;156", false)
    }
    pub(crate) fn text(&self, text: &str) -> String {
        self.paint(text, "39", "205;214;244", false)
    }
    pub(crate) fn title(&self, text: &str) -> String {
        self.paint(text, "97", "180;190;254", true)
    }
    pub(crate) fn reference(&self, text: &str) -> String {
        self.paint(text, "95", "245;194;231", false)
    }
    pub(crate) fn warn(&self, text: &str) -> String {
        self.paint(text, "93", "249;226;175", false)
    }
    pub(crate) fn repo(&self, text: &str) -> String {
        self.paint(text, "95", "203;166;247", true)
    }
    pub(crate) fn file(&self, text: &str) -> String {
        self.paint(text, "93", "250;179;135", false)
    }
    pub(crate) fn error(&self, text: &str) -> String {
        self.paint(text, "91", "243;139;168", false)
    }
}
