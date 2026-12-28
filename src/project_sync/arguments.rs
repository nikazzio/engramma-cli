use super::Plan;
use crate::{Error, Result};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Apply,
    /// Explicit dry run, without an approval step.
    Preview,
    /// Return the proposed work for confirmation in the shell or a JSON client.
    Plan,
    /// The app can ask again after receiving changes to the archive.
    Confirm { updated: bool },
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Output {
    #[default]
    Text,
    Json,
    Screen,
}

#[derive(Clone, Default)]
pub(super) struct Arguments<'a> {
    pub(super) tree: Option<&'a crate::picker::board::Tree>,
    pub(super) names: Vec<&'a str>,
    /// Includes the shared files of this computer.
    pub(super) shared: bool,
    /// The shared files alone, without any workspace.
    pub(super) only_shared: bool,
    pub(super) directory: Option<&'a str>,
    pub(super) repo: Option<&'a str>,
    pub(super) jobs: Option<usize>,
    pub(super) prune: bool,
    pub(super) phase: Phase,
    pub(super) browse: bool,
    pub(super) select: bool,

    pub(super) verbose: bool,
    /// In a terminal: totals first, details on request.
    pub(super) brief: bool,
    pub(super) output: Output,
    /// Keeps the last known state of the remotes.
    pub(super) local: bool,
    /// Applies without asking.
    pub(super) yes: bool,
    pub(super) approved: Option<&'a Plan>,
}

impl<'a> Arguments<'a> {
    /// A Git pull or push covers the entire archive branch, never one checkout.
    pub(super) fn syncs_archive(&self) -> bool {
        self.repo.is_none()
    }

    pub(super) fn dry(&self) -> bool {
        self.phase != Phase::Apply
    }
    pub(super) fn json(&self) -> bool {
        self.output == Output::Json
    }
    pub(super) fn screen(&self) -> bool {
        self.output == Output::Screen
    }

    /// Without a name a sync covers the shared files and every workspace present.
    pub(super) fn target(mut self) -> Self {
        self.only_shared = self.names == ["shared"];
        if self.only_shared {
            self.names.clear();
        }
        self.shared = self.names.is_empty() && !self.select;
        self
    }

    pub(super) fn parse(words: &[&'a str]) -> Result<Self> {
        let mut options = Self::default();
        let bad = |message| Error::usage("sync", message);
        let mut words = words.iter().copied();
        while let Some(word) = words.next() {
            match word {
                "--path" => {
                    options.directory = Some(
                        words
                            .next()
                            .filter(|value| !value.is_empty() && !value.starts_with('-'))
                            .ok_or_else(|| bad("Missing directory after --path"))?,
                    )
                }
                "--repo" => {
                    options.repo = Some(
                        words
                            .next()
                            .filter(|value| !value.is_empty() && !value.starts_with('-'))
                            .ok_or_else(|| bad("Missing repository after --repo"))?,
                    )
                }
                "--jobs" | "-j" => {
                    options.jobs = Some(
                        words
                            .next()
                            .ok_or_else(|| {
                                Error::usage("sync", format!("Missing number after {word}"))
                            })?
                            .parse::<usize>()
                            .ok()
                            .filter(|&value| value > 0)
                            .ok_or_else(|| bad("--jobs needs a positive number"))?,
                    )
                }
                "--prune" => options.prune = true,
                "--local" => options.local = true,
                "-y" | "--yes" => options.yes = true,
                "-n" | "--dry-run" => options.phase = Phase::Preview,
                "--browse" => options.browse = true,
                "--select" => options.select = true,
                "-v" | "--verbose" => options.verbose = true,
                flag if flag.starts_with('-') => {
                    return Err(Error::usage("sync", format!("Unknown option: {flag}")));
                }
                name => options.names.push(name),
            }
        }
        crate::programs::alone("sync", &options.names)?;
        let tools = options.names == ["tools"];
        let single = tools || options.names == ["shared"];
        if options.local && !options.dry() {
            return Err(bad("--local requires --dry-run"));
        }
        if options.local && tools {
            return Err(bad("--local does not work with tools"));
        }
        if options.dry() && options.yes {
            return Err(bad("--yes and --dry-run cannot be combined"));
        }
        if options.browse && !options.dry() {
            return Err(bad("--browse requires --dry-run"));
        }
        if tools && options.browse {
            return Err(bad("--browse does not work with tools"));
        }
        if options.select
            && (single
                || options.names.len() > 1
                || options.repo.is_some()
                || options.directory.is_some())
        {
            return Err(bad(
                "--select accepts at most one workspace and cannot be combined with --repo or --path",
            ));
        }
        if single && (options.jobs.is_some() || options.prune) {
            return Err(bad("--jobs and --prune only work with sync"));
        }
        if options.repo.is_some() && (single || options.names.len() != 1) {
            return Err(bad("--repo works only with sync of a named workspace"));
        }
        if options.repo.is_some() && options.directory.is_some() {
            return Err(bad("--repo and --path cannot be used together"));
        }
        if let Some(path) = options.directory {
            if single || options.names.len() != 1 {
                return Err(bad("--path only works with sync of a single workspace"));
            }
            if path.chars().any(char::is_whitespace) {
                return Err(Error::usage(
                    "sync",
                    format!("The directory cannot contain spaces: '{path}'"),
                ));
            }
        }
        Ok(options.target())
    }
}
