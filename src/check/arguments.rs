use crate::{Error, Result, config::Config};
pub(super) struct Arguments<'a> {
    pub names: Vec<&'a str>,
    pub repo: Option<&'a str>,
    pub select: bool,
    pub browse: bool,
    pub refresh: bool,
    pub verbose: bool,
}

impl<'a> Arguments<'a> {
    pub fn parse(
        args: &[&'a str],
        config: &Config,
        interactive: bool,
        json_output: bool,
    ) -> Result<Self> {
        let explicit_browse = args.contains(&"--browse");
        let select = args.contains(&"--select");

        for (enabled, option) in [(explicit_browse, "--browse"), (select, "--select")] {
            if enabled && json_output {
                return Err(Error::usage(
                    "check",
                    format!("{option} cannot be combined with --json"),
                ));
            }
            if enabled && !interactive {
                return Err(Error::usage(
                    "check",
                    format!("{option} requires an interactive terminal"),
                ));
            }
        }
        let browse = explicit_browse || select;
        // --refresh is the default. It stays valid for existing scripts.
        let refresh = !args.contains(&"--local");
        if !refresh && args.contains(&"--refresh") {
            return Err(Error::usage(
                "check",
                "--local and --refresh cannot be combined",
            ));
        }
        let verbose = crate::report::verbose(
            config,
            args.iter().any(|arg| matches!(*arg, "-v" | "--verbose")),
        );
        let mut names = Vec::new();
        let mut repo = None;
        let mut words = args.iter().copied();
        while let Some(arg) = words.next() {
            match arg {
                "--local" | "--refresh" | "--browse" | "--select" | "-v" | "--verbose" => {}
                "--repo" => {
                    if repo.is_some() {
                        return Err(Error::usage("check", "--repo may be specified once"));
                    }
                    repo = Some(
                        words
                            .next()
                            .filter(|value| !value.is_empty() && !value.starts_with('-'))
                            .ok_or_else(|| {
                                Error::usage("check", "Missing repository after --repo")
                            })?,
                    );
                }
                "--" => return Err(Error::usage("check", "Unexpected --")),
                flag if flag.starts_with('-') => {
                    return Err(Error::usage("check", format!("Unknown option: {flag}")));
                }
                name => names.push(name),
            }
        }
        crate::programs::alone("check", &names)?;
        let computer = matches!(names.as_slice(), ["global" | "tools"]);
        if repo.is_some() && (names.len() != 1 || computer || select) {
            return Err(Error::usage(
                "check",
                "--repo requires one named workspace without --select",
            ));
        }
        if select && (names.len() > 1 || computer) {
            return Err(Error::usage(
                "check",
                "--select accepts at most one named workspace",
            ));
        }

        Ok(Self {
            names,
            repo,
            select,
            browse,
            refresh,
            verbose,
        })
    }
}
