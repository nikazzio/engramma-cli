use super::*;

fn archive(text: &str) -> Result<Archive> {
    Archive::parse(&format!("format = 1\n{text}"))
}

fn workspace(text: &str) -> Result<Workspace> {
    Workspace::parse(text, "workspaces/demo/workspace.toml")
}

fn failure<T>(result: Result<T>) -> String {
    result.err().expect("a refused file").message
}

#[test]
fn reads_every_table_of_the_archive_in_order() {
    let archive = archive(
        r#"
ignored_skills = ["tool"]
[settings]
theme = "light"
[agents]
default = ["claude", "codex"]
claude_memory = true
[[links]]
file = "claude/settings.json"
to = "${CLAUDE_HOME}/settings.json"
merge = true
[[links]]
file = "./tool/my file.toml"
to = "${HOME}/tool file"
integration = "boost"
[requires]
zeta = "sudo apt install zeta # with a comment"
alpha = { install = "npm install -g alpha", optional = true }
beta = ""
[integrations]
boost = { hooks = "boost-hook", install = "how" }
custom = {}
[codex.plugins]
"plugin@team" = "git@example.com:team/plugins.git"
"other@lost" = ""
[codex.skills]
sample = { install = "command", note = "then restart Codex" }
[codex.paths]
"~/.codex/component" = { install = "command" }
"#,
    )
    .unwrap();
    assert!(archive.unknown.is_empty());
    assert!(archive.ignored_skills.contains("tool"));
    let agents = archive.agents.as_ref().unwrap();
    assert_eq!(agents.selected, "claude,codex");
    assert!(agents.claude_memory);
    let [settings, tool] = archive.links.as_slice() else {
        panic!("two links");
    };
    assert!(settings.merge && settings.integration.is_none());
    assert_eq!(tool.file, "./tool/my file.toml");
    assert_eq!(tool.to, "${HOME}/tool file");
    assert_eq!(tool.integration.as_deref(), Some("boost"));
    let requires = archive
        .requires
        .iter()
        .map(|entry| (entry.name.as_str(), entry.optional, entry.detail.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        requires,
        [
            ("zeta", false, "sudo apt install zeta # with a comment"),
            ("alpha", true, "npm install -g alpha"),
            ("beta", false, ""),
        ]
    );
    assert!(archive.requires("alpha") && !archive.requires("gamma"));
    assert_eq!(archive.integrations[0].hooks, "boost-hook");
    assert_eq!(archive.integrations[0].install, "how");
    assert_eq!(archive.integrations[1].hooks, "custom");
    assert_eq!(archive.codex.plugins[0].0, "plugin@team");
    assert_eq!(archive.codex.plugins[1].1, "");
    assert_eq!(archive.codex.skills[0].note, "then restart Codex");
    assert_eq!(archive.codex.paths[0].name, "~/.codex/component");
}

#[test]
fn an_archive_can_leave_out_everything_but_the_format() {
    let minimal = archive("").unwrap();
    assert!(minimal.agents.is_none() && minimal.links.is_empty());
    let none = archive("[agents]\ndefault = []\n").unwrap().agents.unwrap();
    assert_eq!(
        (none.selected.as_str(), none.claude_memory),
        ("none", false)
    );
}

#[test]
fn reads_a_workspace_in_order() {
    let workspace = workspace(
        r##"
location = "clients/studio"
claude_memory = false
hosts = ["localhost.studio.test"]
[repos]
zeta = "https://example.com/team/zeta.git"
alpha = { url = "git@example.com:team/alpha.git", branch = "main", exclude = ["*.log", "#x y"] }
[repos.beta]
url = "../beta"
[requires]
php = "legacy site"
node = { note = "build", optional = true }
"##,
    )
    .unwrap();
    assert_eq!(workspace.location.as_deref(), Some("clients/studio"));
    assert!(!workspace.claude_memory && workspace.unknown.is_empty());
    assert_eq!(workspace.hosts, ["localhost.studio.test"]);
    let folders = workspace.repos.iter().map(|repo| repo.folder.as_str());
    assert_eq!(folders.collect::<Vec<_>>(), ["zeta", "alpha", "beta"]);
    assert_eq!(workspace.repos[1].branch.as_deref(), Some("main"));
    assert_eq!(workspace.repos[1].exclude, ["*.log", "#x y"]);
    assert_eq!(workspace.requires[0].detail, "legacy site");
    assert!(workspace.requires[1].optional);
}

#[test]
fn a_workspace_without_the_file_has_no_repositories() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::load(dir.path()).unwrap();
    assert!(workspace.repos.is_empty() && workspace.claude_memory);
    std::os::unix::fs::symlink("/etc/hostname", dir.path().join(WORKSPACE)).unwrap();
    assert!(failure(Workspace::load(dir.path())).contains("not a regular file"));
    let missing = failure(Archive::load(dir.path()));
    assert!(missing.contains("must be converted") && missing.contains("eng receive"));
}

#[test]
fn an_error_names_the_file_the_line_and_the_key_but_not_the_value() {
    for (text, place, reason) in [
        ("[requires]\ntool = 'secret\n", ", line 3", ""),
        (
            "[requires]\ntool = [\"secret\"]",
            ", line 3",
            "requires.tool: needs a table",
        ),
        (
            "[requires]\ntool = \"\"\ntool = \"secret\"",
            ", line 4",
            "duplicate key",
        ),
        (
            "[requires]\ntool = \"secret\\u001b\"",
            ", line 3",
            "requires.tool: control characters",
        ),
        (
            "[requires]\n\"-x\" = \"secret\"",
            ", line 3",
            "cannot start with -",
        ),
        (
            "[[links]]\nfile = \"../secret\"\nto = \"x\"",
            ", line 3",
            "links.file: needs a path inside shared/",
        ),
        (
            "[[links]]\nfile = \"/secret\"\nto = \"x\"",
            ", line 3",
            "links.file",
        ),
        (
            "[[links]]\nfile = \".\"\nto = \"x\"",
            ", line 3",
            "links.file",
        ),
        (
            "[[links]]\nfile = \"x\"",
            ", line 2",
            "links: to is missing",
        ),
        (
            "[[links]]\nfile = \"x\"\nto = \"y\"\nmerge = \"secret\"",
            ", line 5",
            "links.merge: needs true or false",
        ),
        ("[links]\nfile = \"x\"", ", line 2", "[[links]]"),
        (
            "[integrations]\nBoost = {}",
            ", line 3",
            "integrations.Boost",
        ),
        (
            "[integrations]\nboost = { hooks = \"\" }",
            ", line 3",
            "integrations.boost.hooks: cannot be empty",
        ),
        (
            "[agents]\ndefault = [\"claude\", \"claude\"]",
            ", line 3",
            "agents.default",
        ),
        (
            "[agents]\nclaude_memory = false",
            ", line 2",
            "agents: default is missing",
        ),
        (
            "[agents]\ndefault = [\"codex\"]\nclaude_memory = true",
            ", line 2",
            "claude_memory needs claude",
        ),
        (
            "[codex.plugins]\n\"x@y\" = \"--secret\"",
            ", line 3",
            "cannot start with -",
        ),
        (
            "[codex.skills]\n\"../x\" = {}",
            ", line 3",
            "name of a skill",
        ),
        ("settings = 1", ", line 2", "settings: needs a table"),
        (
            "ignored_skills = \"secret\"",
            ", line 2",
            "ignored_skills: needs a list",
        ),
    ] {
        let message = failure(archive(text));
        let expected = format!("engramma.toml{place}: ");
        assert!(message.starts_with(&expected), "{text}: {message}");
        assert!(message.contains(reason), "{text}: {message}");
        assert!(!message.contains("secret"), "{text}: {message}");
    }
}

#[test]
fn unsafe_values_of_a_workspace_are_refused() {
    for text in [
        "location = \"/clients\"",
        "location = \"clients/../..\"",
        "location = \"my clients\"",
        "location = \"\"",
        "claude_memory = \"off\"",
        "hosts = [\"two words\"]",
        "[repos]\n\"../x\" = \"secret\"",
        "[repos]\n\"-x\" = \"secret\"",
        "[repos]\n\"x$(touch pwned)\" = \"secret\"",
        "[repos]\n\"x`id`\" = \"secret\"",
        "[repos]\n\"x;y\" = \"secret\"",
        "[repos]\n\".git\" = \"secret\"",
        "[repos]\n_workspace = \"secret\"",
        "[repos]\n\"\" = \"secret\"",
        "[repos]\n\"a\\u001b[31m\" = \"secret\"",
        "[repos]\nx = \"\"",
        "[repos]\nx = \"--upload-pack=secret\"",
        "[repos]\nx = \"https://example.com/\\u001b[31mred.git\"",
        "[repos]\nx = { branch = \"main\" }",
        "[repos]\nx = { url = \"secret\", branch = \"-b\" }",
        "[repos]\nx = { url = \"secret\", exclude = [\"a\\nb\"] }",
        "[repos]\nx = \"secret\"\nx = \"secret\"",
    ] {
        let message = failure(workspace(text));
        assert!(
            message.starts_with("workspaces/demo/workspace.toml, line "),
            "{text}: {message}"
        );
        assert!(!message.contains("secret") && !message.contains('\u{1b}'));
    }
    let reserved = failure(workspace(
        "[repos]\ndocs = \"git@example.com:team/docs.git\"",
    ));
    assert!(reserved.contains("reserved") && reserved.contains("team-docs"));
}

#[test]
fn ordinary_repository_names_are_accepted() {
    for folder in ["catalog-api", "Site.js", ".github", "a_b", "1"] {
        assert!(check_folder(folder).is_ok(), "{folder}");
    }
}

#[test]
fn unknown_keys_are_kept_apart_with_their_place() {
    let archive = archive(
        "extra = 1\n[agents]\ndefault = []\ndefualt = 1\n[settings]\nanything = 1\n[[links]]\nfile = \"a\"\nto = \"b\"\nmode = 1\n",
    )
    .unwrap();
    let mut unknown = archive.unknown;
    unknown.sort();
    assert_eq!(
        unknown,
        [
            "engramma.toml, line 11: unknown key links.mode",
            "engramma.toml, line 2: unknown key extra",
            "engramma.toml, line 5: unknown key agents.defualt",
        ]
    );
    let workspace = workspace("[repos]\nx = { url = \"y\", brnach = \"z\" }").unwrap();
    assert_eq!(
        workspace.unknown,
        ["workspaces/demo/workspace.toml, line 2: unknown key repos.x.brnach"]
    );
}

#[test]
fn links_of_an_old_version_are_read_even_when_the_rest_is_not_valid() {
    let links = listed_links(
        "format = 9\n[agents]\ndefault = 1\n[[links]]\nfile = \"a\"\nto = \"b\"\n[[links]]\nfile = 1\n",
    );
    assert_eq!(links, [("a".to_owned(), "b".to_owned())]);
    assert!(listed_links("[[links").is_empty());
}

#[test]
fn no_message_shows_the_user_information_of_an_address() {
    for url in [
        "https://user:secret@example.com/docs.git",
        "https://user:secret@example.com:8443/docs.git",
        "https://secret@example.com",
        "user:secret@example.com/docs.git",
        "secret@example.com:docs.git",
    ] {
        let message = failure(workspace(&format!("[repos]\ndocs = \"{url}\"")));
        assert!(message.contains("reserved"), "{message}");
        assert!(
            !message.contains("secret") && !message.contains("user:"),
            "{message}"
        );
    }
    let team = failure(workspace(
        "[repos]\ndocs = \"https://user:secret@example.com/team/docs.git\"",
    ));
    assert!(
        team.contains("team-docs") && !team.contains("secret"),
        "{team}"
    );
}

fn add(text: &str, folder: &str, branch: Option<&str>) -> Result<String> {
    let repository = Repository {
        folder: folder.into(),
        url: format!("git@example.com:team/{folder}.git"),
        branch: branch.map(str::to_owned),
        exclude: Vec::new(),
    };
    add_repository(text, "demo", &repository)
}

#[test]
fn a_new_repository_leaves_the_rest_of_the_file_alone() {
    let text = "# mine\nhosts = [ 'x' ]  # odd\n\n[repos]\n# first\nzeta  =  \"z\"  # why\n\n[requires]\nphp = \"\"";
    assert_eq!(
        add(text, "alpha", None).unwrap(),
        "# mine\nhosts = [ 'x' ]  # odd\n\n[repos]\n# first\nzeta  =  \"z\"  # why\nalpha = \"git@example.com:team/alpha.git\"\n\n[requires]\nphp = \"\"\n"
    );
    let empty = add("", "alpha", Some("main")).unwrap();
    assert_eq!(
        empty,
        "[repos]\nalpha = { url = \"git@example.com:team/alpha.git\", branch = \"main\" }\n"
    );
    for text in [
        "location = \"x\"",
        "[repos.beta]\nurl = \"b\"\n",
        "repos = { beta = \"b\" }",
        "[requires]\nphp = \"\"\n",
    ] {
        let updated = add(text, "alpha.js", None).unwrap();
        let folders = workspace(&updated).unwrap().repos;
        assert!(
            folders.iter().any(|repo| repo.folder == "alpha.js"),
            "{updated}"
        );
        let kept = |line: &str| updated.contains(line.trim_end_matches(" }"));
        assert!(text.lines().all(kept), "{updated}");
    }
    assert!(failure(add("[repos\n", "alpha", None)).contains("line 1"));
    assert!(failure(add("", "docs", None)).contains("reserved"));
}

#[test]
fn a_new_workspace_is_valid_and_ready_for_repositories() {
    let text = new_workspace(Some("clients/studio"));
    let location = workspace(&text).unwrap().location;
    assert_eq!(location.as_deref(), Some("clients/studio"));
    let updated = add(&new_workspace(None), "alpha", None).unwrap();
    let read = workspace(&updated).unwrap();
    assert!(read.location.is_none() && read.repos.len() == 1);
    assert!(updated.starts_with(&new_workspace(None)));
}
