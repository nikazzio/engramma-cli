"""Print the results collected by `eng check --json` or `eng list --json`.

Fields arrive on stdin separated by US (0x1f), records by RS (0x1e) and
groups by GS (0x1d), so messages can contain any printable text.
"""

import json
import sys

VERSION = 1


def records(group):
    return [record.split("\x1f") for record in group.split("\x1e") if record]


def check(groups):
    exit_code, problems, results, repos = groups
    return {
        "format": "engramma.check",
        "version": VERSION,
        "ok": int(exit_code) == 0,
        "exit_status": int(exit_code),
        "problems": int(problems),
        "results": [
            {"section": section, "detail": detail or None, "repo": repo or None, "status": status, "message": message, "suggestion": hint[0] if hint else None}
            for section, detail, repo, status, message, *hint in records(results)
        ],
        "repos": [
            {"section": section, "repo": repo, "status": status, "message": message or None}
            for section, repo, status, message in records(repos)
        ],
    }


def listing(groups):
    workspaces, repos = groups
    found = {}
    result = []
    for name, directory, present in records(workspaces):
        entry = {"name": name, "directory": directory, "present": present == "1", "repos": []}
        found[name] = entry
        result.append(entry)
    for workspace, directory, url, branch, cloned in records(repos):
        found[workspace]["repos"].append(
            {"directory": directory, "url": url, "branch": branch or None, "cloned": cloned == "1"}
        )
    return {"format": "engramma.list", "version": VERSION, "workspaces": result}


def main(kind):
    data = sys.stdin.buffer.read().decode("utf-8", "replace")
    groups = data.split("\x1d")
    document = check(groups) if kind == "check" else listing(groups)
    json.dump(document, sys.stdout, ensure_ascii=False, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main(sys.argv[1])
