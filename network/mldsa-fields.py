#!/usr/bin/env python3
"""Adds, removes and checks the ML-DSA settings in a genesis file's chain config (network/README.md, "Activating ML-DSA").

  mldsa-fields.py add GENESIS --time T --base44 N --base65 N --per-word N   write config.ostiaMlDsa (refuses if it is there)
  mldsa-fields.py remove GENESIS                                             take config.ostiaMlDsa out again (refuses if it is not there)
  mldsa-fields.py check GENESIS [--present|--absent] [--base BASE] [--time T] [--base44 N] [--base65 N] [--per-word N]
                                                                             prints the settings as JSON (null when there are none) and exits 0 if they are valid

The genesis fields of the frame transaction release (network/README.md, "The frame transaction release"), for one release time T chosen at the release:

  mldsa-fields.py release-add GENESIS --time T      write the release's price entry, time87 and ostiaFrames, all at T (refuses a genesis that has any of them)
  mldsa-fields.py release-remove GENESIS            take exactly what release-add wrote out again (refuses anything else)
  mldsa-fields.py release-check GENESIS [--present|--absent] [--base BASE] [--time T]
                                                    prints {"time": T} (null when there is no release) and exits 0 if the release is exactly what release-add writes, the first entry and T included

The object has exactly the four keys time, base44, base65, perWord, each an unsigned 64-bit whole number: all four or none, in this spelling (the node and
the guest stop on anything else; a misspelled key of config is refused here too, since it would be read as "no settings"). `--base BASE` checks that the
genesis is BASE with only that field added. The file is written back with the layout the repository's genesis files have (2-space JSON, a final newline),
the new key last in config, so add then remove gives back the same bytes; both go through a temporary file and a rename.
"""
import argparse, json, os, re, sys
from pathlib import Path

KEY = "ostiaMlDsa"
KEYS = ("time", "base44", "base65", "perWord")
FRAMES = "ostiaFrames"
# The release (the values of the merged code: guest/mldsa/vectors/mldsa-prices.json, guest/frames/vectors/frames.json and tests/frames/differential/prices-release.json;
# tests/test_mldsa_release_fields.py compares them with these). The prices start at T, with 0x14 and rule set 1. BEFORE_BASE87 is the first entry's price of ML-DSA-87:
# the reader wants one beside time87, and no block is ever priced by it (0x14 does not exist before T).
RELEASE_PRICES = {"base44": 23906, "base65": 37287, "base87": 56743, "perWord": 6}
RELEASE_GAS = {"mldsa65Gas": 37700, "mldsa87Gas": 57300}
BEFORE_BASE87 = 112000
ADDED = ("time87", "base87", "prices")
U64 = 2**64
SPELLINGS = re.compile(r"[^a-z]")


class Bad(Exception):
    pass


def load(path: Path) -> dict:
    try:
        doc = json.loads(path.read_text())
    except (OSError, ValueError) as e:
        raise Bad(f"{path} is not a JSON file: {e}")
    if not isinstance(doc, dict) or not isinstance(doc.get("config"), dict):
        raise Bad(f"{path} has no config object")
    return doc


def settings(doc: dict):
    """The settings of a genesis document, None when there are none; Bad when they are partial, misspelled or not whole numbers."""
    config = doc["config"]
    check_spelling(doc, KEY)
    if KEY not in config:
        return None
    obj = config[KEY]
    if not isinstance(obj, dict):
        raise Bad(f"{KEY} is not an object")
    extra = sorted(set(obj) - set(KEYS))
    if extra:
        hint = "; release-check reads the release's fields" if extra[0] in ADDED else ""
        raise Bad(f"{KEY} has the key {extra[0]!r}: the keys are {', '.join(KEYS)}{hint}")
    for k in KEYS:
        if k not in obj:
            raise Bad(f"{KEY} has no {k} (all four keys or none)")
        v = obj[k]
        if type(v) is not int or not 0 <= v < U64:
            raise Bad(f"{KEY}.{k} is {v!r}, not an unsigned 64-bit whole number")
    return {k: obj[k] for k in KEYS}


def check_spelling(doc: dict, key: str) -> None:
    """A key of the genesis, or of its config, that is `key` spelled another way would be read as "no settings": refused."""
    for k in doc:
        if k != "config" and SPELLINGS.sub("", k.lower()) == key.lower():
            raise Bad(f"the genesis has {k!r} beside config: {key} belongs inside config")
    for k in doc["config"]:
        if k != key and SPELLINGS.sub("", k.lower()) == key.lower():
            raise Bad(f"config has {k!r}: the key is spelled {key}")


def release_entries(t: int) -> tuple:
    """The three things the release adds, for the time t: the keys of ostiaMlDsa, and ostiaFrames."""
    entry = {"time": t, "base44": RELEASE_PRICES["base44"], "base65": RELEASE_PRICES["base65"], "base87": RELEASE_PRICES["base87"], "perWord": RELEASE_PRICES["perWord"]}
    added = {"time87": t, "base87": BEFORE_BASE87, "prices": [entry]}
    frames = [{"rev": 1, "time": t, **RELEASE_GAS}]
    return added, frames


def canon(value) -> str:
    """The value as JSON text, key order aside: it tells 56743 from 56743.0, 37700 from 3.77e4 and 1 from true, which Python's == does not."""
    return json.dumps(value, sort_keys=True)


def release_time(doc: dict):
    """The time T of the release in a genesis document, None when it has none of its parts; Bad when it is only part of it, or not exactly what release-add writes."""
    check_spelling(doc, FRAMES)
    config = doc["config"]
    obj = config.get(KEY)
    parts = [isinstance(obj, dict) and k in obj for k in ADDED] + [FRAMES in config]
    if not any(parts):
        return None
    if not all(parts):
        raise Bad(f"{KEY} and {FRAMES} hold only part of the release (time87, base87, prices and {FRAMES} come together)")
    t = obj["time87"]
    if type(t) is not int:
        raise Bad(f"{KEY}.time87 is {t!r}, not a whole number")
    added, frames = release_entries(t)
    if canon({k: obj[k] for k in ADDED}) != canon(added) or set(obj) != {*KEYS, *ADDED} or canon(config[FRAMES]) != canon(frames):
        raise Bad(f"{KEY} and {FRAMES} are not the release this tool writes for T = {t}: one time, the release's prices and gas, one entry each")
    first = settings(without_release(doc))   # the entry in force before the release: the four keys, each an unsigned 64-bit whole number
    if not first["time"] < t < U64:
        raise Bad(f"T = {t} is not after {KEY}.time = {first['time']} and below 2^64: the price list starts above the first entry's time")
    return t


def without_release(doc: dict) -> dict:
    out = json.loads(json.dumps(doc))
    for k in ADDED:
        out["config"].get(KEY, {}).pop(k, None)
    out["config"].pop(FRAMES, None)
    return out


def u64(text: str) -> int:
    if not re.fullmatch(r"[0-9]+", text) or int(text) >= U64:
        raise argparse.ArgumentTypeError(f"{text!r} is not an unsigned 64-bit whole number (decimal digits)")
    return int(text)


def write(path: Path, doc: dict) -> None:
    tmp = path.with_name(path.name + ".new")
    tmp.write_text(json.dumps(doc, indent=2) + "\n")
    mode = path.stat().st_mode & 0o777
    os.chmod(tmp, mode)
    os.replace(tmp, path)


def without_field(doc: dict) -> dict:
    out = json.loads(json.dumps(doc))
    out["config"].pop(KEY, None)
    return out


def main(argv) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    values = argparse.ArgumentParser(add_help=False)
    for flag, dest in (("--time", "time"), ("--base44", "base44"), ("--base65", "base65"), ("--per-word", "perWord")):
        values.add_argument(flag, dest=dest, type=u64)
    add = sub.add_parser("add", parents=[values])
    add.add_argument("genesis", type=Path)
    rem = sub.add_parser("remove")
    rem.add_argument("genesis", type=Path)
    chk = sub.add_parser("check", parents=[values])
    chk.add_argument("genesis", type=Path)
    where = chk.add_mutually_exclusive_group()
    where.add_argument("--present", action="store_true")
    where.add_argument("--absent", action="store_true")
    chk.add_argument("--base", type=Path)
    radd = sub.add_parser("release-add")
    radd.add_argument("genesis", type=Path)
    radd.add_argument("--time", dest="time", type=u64, required=True)
    rrem = sub.add_parser("release-remove")
    rrem.add_argument("genesis", type=Path)
    rchk = sub.add_parser("release-check")
    rchk.add_argument("genesis", type=Path)
    rwhere = rchk.add_mutually_exclusive_group()
    rwhere.add_argument("--present", action="store_true")
    rwhere.add_argument("--absent", action="store_true")
    rchk.add_argument("--base", type=Path)
    rchk.add_argument("--time", dest="time", type=u64)
    a = ap.parse_args(argv)
    try:
        doc = load(a.genesis)
        if a.cmd == "add":
            missing = [k for k in KEYS if getattr(a, k) is None]
            if missing:
                raise Bad(f"add needs all four values; missing {', '.join(missing)}")
            if KEY in doc["config"]:
                raise Bad(f"{a.genesis} has {KEY} already")
            settings(doc)   # a misspelled key of config is refused before anything is written
            doc["config"][KEY] = {k: getattr(a, k) for k in KEYS}
            write(a.genesis, doc)
            print(json.dumps(settings(doc)))
        elif a.cmd == "remove":
            if KEY not in doc["config"]:
                raise Bad(f"{a.genesis} has no {KEY}")
            if FRAMES in doc["config"] or set(doc["config"][KEY] if isinstance(doc["config"][KEY], dict) else ()) & set(ADDED):
                raise Bad(f"{a.genesis} has the release's fields: release-remove takes them out first")
            doc["config"].pop(KEY)
            write(a.genesis, doc)
            print("null")
        elif a.cmd == "release-add":
            check_spelling(doc, FRAMES)
            obj = doc["config"].get(KEY)
            if FRAMES in doc["config"] or (isinstance(obj, dict) and set(obj) & set(ADDED)):
                raise Bad(f"{a.genesis} has the release's fields already ({FRAMES}, or time87, base87 or prices in {KEY})")
            existing = settings(doc)   # the four keys, and nothing else in the entry
            if existing is None:
                raise Bad(f"{a.genesis} has no {KEY}: the release adds to the entry that is in force")
            if a.time <= existing["time"]:
                raise Bad(f"T = {a.time} is not after {KEY}.time = {existing['time']}: the price list starts above the first entry's time")
            added, frames = release_entries(a.time)
            new = json.loads(json.dumps(doc))
            new["config"][KEY].update(added)
            new["config"][FRAMES] = frames
            t = release_time(new)   # the document is checked in full before anything is written: a failure leaves the file as it was
            write(a.genesis, new)
            print(json.dumps({"time": t}))
        elif a.cmd == "release-remove":
            if release_time(doc) is None:
                raise Bad(f"{a.genesis} has no release (no {FRAMES}, and no time87, base87 and prices in {KEY})")
            doc = without_release(doc)
            write(a.genesis, doc)
            print("null")
        elif a.cmd == "release-check":
            t = release_time(doc)
            if a.present and t is None:
                raise Bad(f"{a.genesis} has no release")
            if a.absent and t is not None:
                raise Bad(f"{a.genesis} has the release (T = {t})")
            if a.time is not None and t != a.time:
                raise Bad(f"the release's T is {t}, expected {a.time}")
            if a.base is not None:
                base = load(a.base)
                if release_time(base) is not None:
                    raise Bad(f"the base {a.base} has the release already")
                if without_release(doc) != base:
                    raise Bad(f"{a.genesis} differs from {a.base} in more than the release")
            print(json.dumps(None if t is None else {"time": t}))
        else:
            got = settings(doc)
            if a.present and got is None:
                raise Bad(f"{a.genesis} has no {KEY}")
            if a.absent and got is not None:
                raise Bad(f"{a.genesis} has {KEY}")
            for k in KEYS:
                want = getattr(a, k)
                if want is not None and (got is None or got[k] != want):
                    raise Bad(f"{KEY}.{k} is {None if got is None else got[k]}, expected {want}")
            if a.base is not None:
                base = load(a.base)
                if settings(base) is not None:
                    raise Bad(f"the base {a.base} has {KEY} already")
                if without_field(doc) != base:
                    raise Bad(f"{a.genesis} differs from {a.base} in more than {KEY}")
            print(json.dumps(got))
    except Bad as e:
        print(f"mldsa-fields: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
