#!/usr/bin/env python3
"""Render the README terminal demo: docs/assets/engramma-demo.gif and .png.

The scenes repeat lines printed by the demo in docs/tutorial.md: update them when
that output changes. Needs ffmpeg with drawtext and the Lato and DejaVu Sans Mono
fonts (found with fc-match).
"""

import argparse
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
WIDTH, HEIGHT = 1000, 540

COLORS = {
    "page": "#101b1a", "accent": "#88e9bd", "bar_off": "#395149", "border": "#2f4440",
    "titlebar": "#162322", "body": "#091212", "rule": "#415e55", "title": "#eaf7f3",
    "muted": "#afbdb8", "dim": "#95b6a8", "command": "#eaf7f3", "ok": "#b2d5c6",
    "error": "#e3b0a0", "plain": "#b6c4c0",
}
DOTS = ["#dda696", "#e9bf84", "#87cfab"]

# (label, caption, lines): a line is ("$", command) or (style, output).
SCENES = [
    ("01 Preview", "No projects are changed.", [
        ("$", "eng sync studio --dry-run"),
        ("ok", "app  git clone <demo>/app.git"),
        ("ok", "dry run finished  [ DRY ]"),
    ]),
    ("02 Sync", "The first sync checks out the project.", [
        ("$", "eng sync studio"),
        ("ok", "app  cloned · main @ 66f4871"),
        ("$", "eng check studio"),
        ("ok", "all in place  [ OK ]"),
    ]),
    ("03 Save", "A rejected push leaves the commit on this computer.", [
        ("$", "eng save studio"),
        ("ok", "✓ 1 file in one commit 2a76b40"),
        ("error", "✗ push failed"),
    ]),
    ("04 Retry", "The same commit arrives on the Git remote.", [
        ("$", "eng save studio"),
        ("ok", "1 commit already saved, to push to the remote"),
        ("ok", "✓ pushed: the other computers receive it with eng sync"),
        ("$", "git --git-dir=remote.git show HEAD:workspaces/studio/demo.md"),
        ("plain", "Demo note"),
    ]),
]


def font(pattern):
    return subprocess.run(["fc-match", "-f", "%{file}", pattern], check=True,
                          capture_output=True, text=True).stdout


class Frame:
    def __init__(self, workdir, fonts):
        self.workdir, self.fonts, self.filters, self.texts = workdir, fonts, [], 0

    def box(self, x, y, w, h, color, thickness="fill"):
        self.filters.append(f"drawbox=x={x}:y={y}:w={w}:h={h}:color={color}:t={thickness}")

    def text(self, x, y, value, face, size, color):
        # A text file avoids escaping the characters drawtext treats as syntax.
        path = self.workdir / f"text-{len(self.filters)}.txt"
        path.write_text(value, encoding="utf-8")
        self.filters.append(f"drawtext=fontfile={self.fonts[face]}:textfile={path}:"
                            f"x={x}:y={y}:fontsize={size}:fontcolor={color}")

    def render(self, target):
        graph = ",".join(self.filters)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                        f"color=c={COLORS['page']}:s={WIDTH}x{HEIGHT}:d=1", "-vf", graph,
                        "-frames:v", "1", str(target)], check=True)


def draw(frame, index, lines, cursor):
    label, caption, _ = SCENES[index]
    frame.box(38, 30, 8, 8, COLORS["accent"])
    frame.text(56, 24, "ENGRAMMA / TERMINAL DEMO", "sans_bold", 16, COLORS["accent"])
    frame.text(38, 54, "From preview to push.", "sans_bold", 40, COLORS["title"])
    frame.text(42, 112, "Sample workspace  /  local Git remotes", "sans", 16, COLORS["muted"])
    for bar in range(len(SCENES)):
        frame.box(712 + bar * 59, 121, 48, 3, COLORS["accent"] if bar <= index else COLORS["bar_off"])
    frame.box(38, 155, 924, 336, COLORS["border"], 1)
    frame.box(39, 156, 922, 42, COLORS["titlebar"])
    frame.box(39, 198, 922, 292, COLORS["body"])
    for dot, color in enumerate(DOTS):
        frame.box(55 + dot * 17, 173, 8, 8, color)
    frame.text(115, 168, "studio / archive", "mono", 14, COLORS["muted"])
    frame.text(854, 168, "DEMO DATA", "mono", 12, COLORS["dim"])
    frame.text(70, 223, label, "sans_bold", 16, COLORS["accent"])
    y = 262
    for style, value in lines:
        if style == "$":
            frame.text(70, y, f"$ {value}", "mono", 19, COLORS["command"])
        else:
            frame.text(93, y, value, "mono", 19, COLORS[style])
        y += 38
    if cursor:
        frame.box(73, y - 4, 10, 20, COLORS["accent"])
    frame.box(38, 506, 924, 1, COLORS["rule"])
    frame.text(42, 516, caption, "sans", 14, COLORS["dim"])
    frame.text(903, 516, f"{index + 1} / {len(SCENES)}", "mono", 14, COLORS["dim"])


def states():
    """(scene, visible lines, cursor shown, seconds) for every frame of the animation."""
    for index, (_, _, lines) in enumerate(SCENES):
        shown = []
        for style, value in lines:
            if style == "$":
                for end in range(0, len(value) + 1, 3):
                    yield index, shown + [(style, value[:end])], False, 0.05
                shown.append((style, value))
                yield index, list(shown), False, 0.35
            else:
                shown.append((style, value))
                yield index, list(shown), False, 0.45
        yield index, list(shown), True, 2.2


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "docs/assets/engramma-demo")
    args = parser.parse_args()
    fonts = {"sans": font("Lato:medium"), "sans_bold": font("Lato:bold"),
             "mono": font("DejaVu Sans Mono")}
    with tempfile.TemporaryDirectory() as directory:
        workdir = Path(directory)
        playlist, last = [], None
        for number, (index, lines, cursor, seconds) in enumerate(states()):
            last = workdir / f"frame-{number:04d}.png"
            frame = Frame(workdir, fonts)
            draw(frame, index, lines, cursor)
            frame.render(last)
            playlist += [f"file '{last}'", f"duration {seconds}"]
        playlist.append(f"file '{last}'")
        (workdir / "frames.txt").write_text("\n".join(playlist) + "\n")
        args.output.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "concat", "-safe", "0",
                        "-i", str(workdir / "frames.txt"), "-vf",
                        "fps=12,split[a][b];[a]palettegen=max_colors=64:stats_mode=full[p];"
                        "[b][p]paletteuse=dither=none", "-loop", "0",
                        str(args.output.with_suffix(".gif"))], check=True)
        # The still image, for readers who prefer reduced motion.
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(last),
                        str(args.output.with_suffix(".png"))], check=True)
    print(f"{args.output.with_suffix('.gif')} and .png written")


if __name__ == "__main__":
    main()
