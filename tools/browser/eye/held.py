# SPDX-License-Identifier: MPL-2.0
"""The eye's held states the paced app loads -- each game class's held state made again with the landmarks on, as the
app runs every phone (its built-in signatures).

The bench makes its held states with `ngfxe run --no-landmarks` (the trials' library's maker,
`tools/testkits/ngfxe-trial-builds/src/held/make.rs`, which the bench runs), and the app refuses one where the phone's
firmware has a landmark the snapshot lacks ("the assert landmark (--signatures) is 0 in the snapshot and ... in this
machine": the 6220's, the 6610i's and the 7250i's builds; the 3220's 06.22 has none, so its bench states load as they
are). This makes them as the bench does, but for the last run: the class's scenario (`--no-landmarks`, as the bench's)
gives each press's step and the mark's; then the presses as `--keys`, the landmarks on, run to the mark, its snapshot
kept as `held-<name>-landmarks.snap` in `--out` (plan.py's `--held` folder).

    python held.py --ngfxe EXE --cache DIR --out DIR [--phones 0408,0634,0440,7250i]"""

import argparse
import pathlib
import subprocess
import sys
import tempfile
import tomllib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
sys.dont_write_bytecode = True  # no __pycache__ left beside plan.py in the tree
from plan import CLASSES, PHONES  # noqa: E402 (beside this file, whatever the interpreter's path)


def reached(stdout: str) -> tuple[str, int]:
    """The scenario run's presses as `--keys` (`STEP:KEY:HOLD,...`) and the mark's step (the maker's `reached`)."""
    result = next((l for l in stdout.splitlines() if l.startswith("SCN result")), None)
    if result is None or not result.startswith("SCN result PASS"):
        raise RuntimeError(f"the scenario did not pass: {result}")
    downs, keys = [], []
    for line in stdout.splitlines():
        if not line.startswith("SCN key "):
            continue
        w = line.split()
        name = w[2]
        step = int(next(x for x in w if x.startswith("step=")).split("=", 1)[1])
        if line.endswith(" down"):
            downs.append((name, step))
        elif line.endswith(" up"):
            i = next(i for i, (n, _) in enumerate(downs) if n == name)
            n, at = downs.pop(i)
            keys.append(f"{at}:{n}:{step - at}")
    if downs:
        raise RuntimeError(f"the key {downs[0][0]} is still down at the mark")
    mark = next(l for l in stdout.splitlines() if l.startswith("SCN mark ") and l.split()[2] == "hold")
    return ",".join(keys), int(next(x for x in mark.split() if x.startswith("step=")).split("=", 1)[1])


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ngfxe", required=True)
    ap.add_argument("--cache", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--phones", default="0408,0634,0440,7250i")
    a = ap.parse_args()
    doc = tomllib.loads(CLASSES.read_text(encoding="utf-8"))
    out = pathlib.Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    failed = 0
    for phone in a.phones.split(","):
        build, classes = PHONES[phone]
        die = pathlib.Path(a.cache) / "dies" / build / "r3" / "final.nor"
        for c in classes:
            name = doc["class"][c]["held"]
            held = doc["held"][name]
            snap = out / f"held-{name}-landmarks.snap"
            if snap.is_file():
                print(f"held.py: {name}: kept ({snap})")
                continue
            args = list(held.get("args", [])) + list(held.get("prep", []))
            with tempfile.TemporaryDirectory() as tmp:
                scn = pathlib.Path(tmp) / "reach.scn"
                scn.write_text(held["script"], encoding="utf-8")
                base = [a.ngfxe, "run"]
                r = subprocess.run(
                    [*base, "--no-landmarks", "--flash", str(die), *args, "--scenario", str(scn), "--steps", "4000M"],
                    capture_output=True,
                    text=True,
                    cwd=tmp,
                )
                try:
                    keys, step = reached(r.stdout)
                except (RuntimeError, StopIteration) as e:
                    print(f"held.py: {name}: {e}; exit {r.returncode}: {r.stderr.strip()[-400:]}", file=sys.stderr)
                    failed += 1
                    continue
                cmd = [*base, "--flash", str(die), *args]
                if keys:
                    cmd += ["--keys", keys]
                cmd += ["--steps", str(step), "--snapshot-out", str(snap), "--quiet", "--mute"]
                r = subprocess.run(cmd, capture_output=True, text=True, cwd=tmp)
                if r.returncode != 0 or not snap.is_file():
                    print(f"held.py: {name}: the keys' run exited {r.returncode}: {r.stderr.strip()[-400:]}", file=sys.stderr)
                    failed += 1
                    continue
                print(f"held.py: {name}: step {step}, {len(keys.split(',')) if keys else 0} presses -> {snap}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
