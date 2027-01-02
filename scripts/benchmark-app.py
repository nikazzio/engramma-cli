"""Measure a real dashboard session in the benchmark's isolated workstation."""

import os
import re
import subprocess
import sys
import tempfile
import time

program, count, mode = sys.argv[1:]
with tempfile.TemporaryFile() as output:
    with subprocess.Popen(
        ["script", "-qefc", 'stty rows 40 cols 150; exec timeout 60 "$PROGRAM" app --timings', "/dev/null"],
        env=dict(os.environ, PROGRAM=program, TERM="xterm-256color"),
        stdin=subprocess.PIPE, stdout=output,
    ) as app:

        frame = b""
        offset = 0
        while app.poll() is None:
            data = os.pread(output.fileno(), 65536, offset)
            offset += len(data)
            frame = frame[-100:] + data
            if b"to review" in frame or b"No local issues found" in frame:
                app.stdin.write(b"\x1b[D\x1b\x1b")
                app.stdin.flush()
                break
            time.sleep(0.01)
        if app.wait() != 0:
            raise SystemExit("Dashboard did not complete the benchmark")
    output.seek(0)
    report = output.read()
    for label in ("First dashboard frame", "First result"):
        value = re.search(label.encode() + rb" +([0-9.]+) ms", report)
        if value is None:
            raise SystemExit(f"Missing timing for {label}")
        print(f"{count:<6} {mode:<6} {label:<22} {float(value[1]):10.2f}")
