# SPDX-License-Identifier: MPL-2.0
"""The eye's plan for the release phones -- each made from its die, booted, a call arriving (its ring) and answered
(the call), then each of its factory games from its held state
(the bench's, `tools/measure/ngfxe-bench/classes.toml`: made by `ngfxe-bench classes`, kept in <cache>/bench/) played
with its class's keys.

    python plan.py --cache DIR --out PLAN.json [--phones 0408,0634,0440,7250i,rh37] [--game-gs N] [--call-gs N]
                   [--ring-gs N] [--idle STEPS] [--held DIR] [--root DIR]

A game's held state is `--held`'s `held-<name>-landmarks.snap` where there is one (held.py makes them: the app loads
a bench state, made with the landmarks off, only where the phone's firmware has none of them -- the 3220's), else the
bench's from <cache>/bench. A phone whose die or a game whose held state is missing is left out, loudly. `--root`
rewrites the paths' cache folder (a copy in WSL's home for Linux WebKit, where the measured files must not cross 9P);
`--held`'s files are then named as there, `<root>/held/<file>`."""

import argparse
import json
import pathlib
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
CLASSES = HERE.parent.parent / "measure" / "ngfxe-bench" / "classes.toml"

# the release phones: the eye's name, the build in the dies' cache, its games' classes in list order
PHONES = {
    "0408": ("rh20-0408", ["lle-java1-0408", "lle-java2-0408"]),
    "0634": ("rh20-0634", ["lle-java1-0634", "lle-java2-0634"]),
    "0440": ("rm37-0440", ["lle-java1-0440", "lle-java2-0440"]),
    "7250i": ("nhl4jx-v0541", ["lle-java1-7250i", "lle-java2-7250i"]),
    "rh37": (
        "rh37-v0622",
        ["lle-java1-rh37", "lle-java2-rh37", "lle-java3-rh37", "lle-java4-rh37", "lle-java5-rh37"],
    ),
}


def steps(spec: str) -> int:
    """A step count as the classes write it: `52M`, `1.5G`, `130000`."""
    mult = {"K": 1_000, "M": 1_000_000, "G": 1_000_000_000}
    if spec[-1] in mult:
        return round(float(spec[:-1]) * mult[spec[-1]])
    return int(spec)


def keys_of(specs: list[str]) -> list[list]:
    """A class's `--keys` (`+STEP:KEY[:HOLD]`) as the eye's [step, key, hold?]."""
    out = []
    for s in specs:
        parts = s.lstrip("+").split(":")
        k = [steps(parts[0]), parts[1]]
        if len(parts) > 2:
            k.append(steps(parts[2]))
        out.append(k)
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--cache", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--phones", default=",".join(PHONES))
    ap.add_argument("--game-gs", type=float, default=20)
    ap.add_argument("--call-gs", type=float, default=15)
    ap.add_argument("--ring-gs", type=float, default=8)
    ap.add_argument("--idle", default="500M")
    ap.add_argument("--held", default=None)
    ap.add_argument("--root", default=None)
    a = ap.parse_args()
    doc = tomllib.loads(CLASSES.read_text(encoding="utf-8"))
    cache = pathlib.Path(a.cache)
    root = a.root.rstrip("/") if a.root else None

    held_dir = pathlib.Path(a.held) if a.held else None

    def path(p: pathlib.Path) -> str:
        if held_dir is not None and p.parent == held_dir:
            return f"{root}/held/{p.name}" if root else p.as_posix()
        rel = p.relative_to(cache).as_posix()
        return f"{root}/{rel}" if root else p.as_posix()

    phones = []
    for name in a.phones.split(","):
        build, classes = PHONES[name]
        die = cache / "dies" / build / "r3" / "final.nor"
        if not die.is_file():
            print(f"plan.py: {name}: no die at {die}: left out", file=sys.stderr)
            continue
        items = [{"id": "ring", "kind": "ring", "gs": a.ring_gs}, {"id": "call", "kind": "call", "gs": a.call_gs}]
        for c in classes:
            cls = doc["class"][c]
            mine = held_dir / f"held-{cls['held']}-landmarks.snap" if held_dir else None
            held = [mine] if mine and mine.is_file() else sorted((cache / "bench").glob(f"held-{cls['held']}-*.snap"))
            if len(held) != 1:
                print(f"plan.py: {name}: {c}: {len(held)} held states held-{cls['held']}-*: left out", file=sys.stderr)
                continue
            items.append(
                {
                    "id": c.removeprefix("lle-").split("-")[0],
                    "class": c,
                    "kind": "held",
                    "snap": path(held[0]),
                    "gs": a.game_gs,
                    "keys": keys_of(cls.get("keys", [])),
                }
            )
        phones.append({"id": name, "build": build, "die": path(die), "idle": steps(a.idle), "items": items})
    pathlib.Path(a.out).write_text(json.dumps({"dsp": "lle", "phones": phones}, indent=1), encoding="utf-8")
    print(f"plan.py: {len(phones)} phones, {sum(len(p['items']) for p in phones)} items -> {a.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
