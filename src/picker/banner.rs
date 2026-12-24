//! Tall header shared by every app screen: this computer above, the archive remote below.
use super::{Line, layout::fit, terminal::APP};
use crate::{archive_overview::Overview, config, git::Repository, style::Style};
use unicode_width::UnicodeWidthStr;

const LOGO: [&str; 2] = [
    "█▀▀ █▄ █ █▀▀ █▀█ ▄▀█ █▀▄▀█ █▀▄▀█ ▄▀█",
    "██▄ █ ▀█ █▄█ █▀▄ █▀█ █ ▀ █ █ ▀ █ █▀█",
];
const LOGO_WIDTH: usize = 36;

#[derive(Clone)]
pub(super) struct Banner {
    computer: String,
    path: String,
    remote: String,
    state: State,
}

#[derive(Clone)]
struct State {
    save: usize,
    branch: Option<(usize, usize)>,
    host: &'static str,
    checked: String,
}

/// Shows where the archive lives without a user name, a token or a protocol.
fn remote_name(url: &str) -> String {
    let url = url.trim();
    if url.starts_with(['/', '.', '~']) || url.starts_with("file://") {
        return config::short(std::path::Path::new(url.trim_start_matches("file://")));
    }
    let address = url.split_once("://").map_or(url, |(_, address)| address);
    let (host, path) = match address.find(['/', ':']) {
        Some(end) => address.split_at(end),
        None => (address, ""),
    };
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    // Credentials can contain a colon, so the user part may still be in the path.
    let (host, path) = match path.split_once('@') {
        Some((_, rest)) => rest.split_at(rest.find(['/', ':']).unwrap_or(rest.len())),
        None => (host, path),
    };
    let path = path.trim_start_matches([':', '/']);
    let path = path.strip_suffix(".git").unwrap_or(path);
    if host == "github.com" {
        path.into()
    } else {
        format!("{host}/{path}")
    }
}

impl Banner {
    /// Reads local Git data. The remote is contacted only by a refresh or a sync.
    pub(super) fn load() -> Option<Self> {
        let directory = APP.with_borrow(|app| app.as_ref().map(|app| app.directory.clone()))?;
        let dir = crate::archive::select(directory.as_deref()).ok()?;
        let config = config::Config::load().ok()?;
        let style = Style::new(&config, false, None);
        let profile = crate::profile::ComputerProfile::load(&dir, &config, &style).ok()?;
        let overview = Overview::load(&dir, profile.agents.claude_memory).ok()?;
        let remote = overview
            .branch
            .as_ref()
            .and_then(|branch| {
                let (remote, name) = branch.name.split_once('/')?;
                let url = Repository::new(&dir)
                    .probe(&["config", "--get", &format!("remote.{remote}.url")])
                    .ok()??;
                Some(format!(
                    "{} · {name}",
                    remote_name(&String::from_utf8_lossy(&url))
                ))
            })
            .unwrap_or_else(|| "no remote configured".into());
        Some(Self {
            computer: rustix::system::uname()
                .nodename()
                .to_string_lossy()
                .into_owned(),
            path: config::short(&dir),
            remote,
            state: State {
                save: overview.to_save(),
                branch: overview
                    .branch
                    .as_ref()
                    .map(|branch| (branch.ahead, branch.behind)),
                host: overview.host(),
                checked: overview.freshness(),
            },
        })
    }

    pub(super) fn fits(height: usize, columns: usize) -> bool {
        height >= 24 && columns >= 75
    }

    pub(super) fn rows(&self, height: usize, columns: usize, style: &Style) -> Vec<String> {
        let state = &self.state;
        let save: Line = if state.save > 0 {
            (
                Style::warn,
                format!("{} {} to save", style.present(), state.save),
            )
        } else {
            (Style::ok, format!("{} all saved", style.ok_icon()))
        };
        let first = vec![
            (Style::title as super::TextStyle, "This computer  ".into()),
            (Style::text, format!("{} · {}   ", self.computer, self.path)),
            save,
        ];
        let exchange = match state.branch {
            Some((ahead, behind)) => vec![
                (Style::text as super::TextStyle, " ".repeat(15)),
                if ahead > 0 {
                    (Style::warn, format!("{} {ahead} to send   ", style.ahead()))
                } else {
                    (Style::dim, format!("{} 0 to send   ", style.ahead()))
                },
                if behind > 0 {
                    (
                        Style::cyan,
                        format!("{} {behind} to receive   ", style.behind()),
                    )
                } else {
                    (Style::dim, format!("{} 0 to receive   ", style.behind()))
                },
                (Style::dim, state.checked.clone()),
            ],
            None => vec![(
                Style::warn as super::TextStyle,
                format!(
                    "{}{} changes stay on this computer",
                    " ".repeat(15),
                    style.warning_icon()
                ),
            )],
        };
        let host = if state.host == "GitHub" {
            "GitHub"
        } else {
            "Remote"
        };
        let last = vec![
            (Style::title as super::TextStyle, format!("{host:<15}")),
            (Style::text, self.remote.clone()),
        ];
        let logo = height >= 28 && columns >= 110 && !style.ascii_icons();
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        [first, exchange, last]
            .iter()
            .enumerate()
            .map(|(index, line)| {
                if !logo {
                    return super::layout::painted(line, columns, style);
                }
                let mark = LOGO.get(index).map_or_else(
                    || {
                        let text = fit(&version, LOGO_WIDTH);
                        let gap = " ".repeat(LOGO_WIDTH - text.width());
                        format!("{}{gap}", style.dim(&text))
                    },
                    |row| style.brand_text(row),
                );
                format!(
                    "{mark}    {}",
                    super::layout::painted(line, columns - LOGO_WIDTH - 4, style)
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_remote_never_shows_credentials() {
        for url in [
            "git@github.com:team/notes.git",
            "https://github.com/team/notes.git",
            "https://user:secret@github.com/team/notes",
            "ssh://git@github.com/team/notes.git\n",
        ] {
            assert_eq!(remote_name(url), "team/notes");
        }
        assert_eq!(
            remote_name("https://token@git.example.com/team/notes.git"),
            "git.example.com/team/notes"
        );
        assert_eq!(remote_name("/srv/notes.git"), "/srv/notes.git");
    }

    #[test]
    fn logo_rows_have_the_declared_width() {
        assert!(LOGO.iter().all(|row| row.width() == LOGO_WIDTH));
    }
}
