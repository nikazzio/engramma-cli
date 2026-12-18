"""Small searchable terminal menu. The result is a list of argument indices."""

import curses
import os
import sys

# The program directory is compared file by file on update: no __pycache__ there.
sys.dont_write_bytecode = True
from terminal_text import fit  # noqa: E402


def select(screen, title, mode, defaults, labels):
    query = ""
    cursor = 0
    chosen = set(defaults)
    help_open = False
    accent = curses.A_BOLD
    if curses.has_colors() and not os.getenv("NO_COLOR"):
        try:
            curses.use_default_colors()
            curses.init_pair(1, curses.COLOR_CYAN, -1)
            accent |= curses.color_pair(1)
        except curses.error:
            pass
    while True:
        height, width = screen.getmaxyx()
        matches = [i for i, label in enumerate(labels) if query.casefold() in label.casefold()]
        cursor = max(0, min(cursor, len(matches) - 1))
        screen.erase()

        def line(row, text, style=0):
            if row < height and width > 1:
                screen.addstr(row, 0, fit(text, width - 1), style)

        status = f"{len(matches)}/{len(labels)} visible"
        if mode == "multi":
            status += f"  {len(chosen)} selected"
        line(0, f"{title}   {status}", accent)
        line(1, "Type to filter: " + query)
        count = max(1, height - 4)
        start = max(0, cursor - count + 1)
        for pos, index in enumerate(matches[start:start + count], start):
            marker = ("[x] " if index in chosen else "[ ] ") if mode == "multi" else ""
            label = "".join(c if c.isprintable() else "?" for c in labels[index])
            line(2 + pos - start, ("> " if pos == cursor else "  ") + marker + label, curses.A_REVERSE if pos == cursor else 0)
        if not matches:
            line(2, "No matches. Press Ctrl-U to clear the filter.")
        hint = "Up/Down  Enter select  Esc cancel  ? help"
        if mode == "multi":
            hint = "Up/Down  Space toggle  Enter apply  Esc cancel  ? help"
        if help_open:
            hint = "Home/End first/last  PgUp/PgDn page  Ctrl-U clear  ? close help"
        line(max(0, height - 1), hint, curses.A_DIM)
        screen.refresh()
        key = screen.get_wch()
        if key == "\x1b":
            return None
        if key in ("\n", "\r", curses.KEY_ENTER):
            if mode == "multi":
                return sorted(chosen)
            if matches:
                return [matches[cursor]]
        elif key == curses.KEY_UP:
            cursor = max(0, cursor - 1)
        elif key == curses.KEY_DOWN:
            cursor = min(cursor + 1, max(0, len(matches) - 1))
        elif key == curses.KEY_HOME:
            cursor = 0
        elif key == curses.KEY_END:
            cursor = max(0, len(matches) - 1)
        elif key in (curses.KEY_PPAGE, curses.KEY_NPAGE):
            cursor += -count if key == curses.KEY_PPAGE else count
        elif key == "\x15":
            query = ""
            cursor = 0
        elif key in ("\b", "\x7f", curses.KEY_BACKSPACE):
            query = query[:-1]
            cursor = 0
        elif key == "?":
            help_open = not help_open
        elif key == " " and mode == "multi" and matches:
            chosen.symmetric_difference_update([matches[cursor]])
        elif isinstance(key, str) and key.isprintable():
            query += key
            cursor = 0


def main():
    mode, title, defaults, *labels = sys.argv[1:]
    indices = [int(value) for value in defaults.split(",") if value]
    with os.fdopen(os.dup(1), "w") as result, open("/dev/tty", "rb+", buffering=0) as tty:
        os.dup2(tty.fileno(), 0)
        os.dup2(tty.fileno(), 1)
        selection = curses.wrapper(select, title, mode, indices, labels)
        if selection is None:
            return 1
        print(" ".join(map(str, selection)), file=result)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (KeyboardInterrupt, curses.error, OSError):
        sys.exit(1)
