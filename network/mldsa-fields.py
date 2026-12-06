#!/usr/bin/env python3
"""Adds, removes and checks the ML-DSA settings in a genesis file's chain config (network/README.md, "Activating ML-DSA").

  mldsa-fields.py add GENESIS --time T --base44 N --base65 N --per-word N   write config.ostiaMlDsa (refuses if it is there)
  mldsa-fields.py remove GENESIS                                             take config.ostiaMlDsa out again (refuses if it is not there)
  mldsa-fields.py check GENESIS [--present|--absent] [--base BASE] [--time T] [--base44 N] [--base65 N] [--per-word N]
                                                                             prints the settings as JSON (null when there are none) and exits 0 if they are valid

The object has exactly the four keys time, base44, base65, perWord, each an unsigned 64-bit whole number: all four or none, in this spelling (the node and
the guest stop on anything else; a misspelled key of config is refused here too, since it would be read as "no settings"). `--base BASE` checks that the
genesis is BASE with only that field added. The file is written back with the layout the repository's genesis files have (2-space JSON, a final newline),
the new key last in config, so add then remove gives back the same bytes; both go through a temporary file and a rename.
"""
import argparse, json, os, re, sys
from pathlib import Path

KEY = "ostiaMlDsa"
KEYS = ("time", "base44", "base65", "perWord")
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
    for k in doc:
        if k != "config" and SPELLINGS.sub("", k.lower()) == KEY.lower():
            raise Bad(f"the genesis has {k!r} beside config: {KEY} belongs inside config")
    for k in config:
        if k != KEY and SPELLINGS.sub("", k.lower()) == KEY.lower():
            raise Bad(f"config has {k!r}: the key is spelled {KEY}")
    if KEY not in config:
        return None
    obj = config[KEY]
    if not isinstance(obj, dict):
        raise Bad(f"{KEY} is not an object")
    extra = sorted(set(obj) - set(KEYS))
    if extra:
        raise Bad(f"{KEY} has the key {extra[0]!r}: the keys are {', '.join(KEYS)}")
    for k in KEYS:
        if k not in obj:
            raise Bad(f"{KEY} has no {k} (all four keys or none)")
        v = obj[k]
        if type(v) is not int or not 0 <= v < U64:
            raise Bad(f"{KEY}.{k} is {v!r}, not an unsigned 64-bit whole number")
    return {k: obj[k] for k in KEYS}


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
            doc["config"].pop(KEY)
            write(a.genesis, doc)
            print("null")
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
