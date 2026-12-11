#!/usr/bin/env python3
"""Size and lint counts of a change as one table: report.py BASE, at the repo root (the head is HEAD). It goes to $GITHUB_STEP_SUMMARY, or to stdout.
It never fails: a count that cannot be made is `error`. LINT=1 adds the crate rows and the explorer rows (read from the files TSC_OUT and KNIP_OUT).
"""
import collections
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
EXT = {"rs", "ts", "tsx", "js", "mjs", "cjs", "py", "sh", "sol", "daml", "circom"}
TEST_DIRS = {"tests", "test", "e2e", "fixtures", "fuzz", "benches"}
TEST_NAME = re.compile(r"\.test\.(ts|tsx|mjs)$|_test\.py$|^test_.*\.py$|\.t\.sol$")
EXPORT = re.compile(r"^export\s")
PUB = {"rs": re.compile(r'^\s*pub\s+((const|async|unsafe|extern\s+"[^"]*")\s+)*(fn|struct|enum|trait|type|const|static|mod|union|use)\b'),
       **dict.fromkeys(["ts", "tsx", "js", "mjs", "cjs"], EXPORT)}
R9 = ("node", "guest/frames", "guest/frames-proved", "guest/mldsa", "guest/rules", "guest/stateless", "guest/keccak-route", "guest/keccak-route/f1600",
      "guest/crates/common/guest-common", "guest/crates/clients/reth/guest", "guest/bin/guests/stateless-validator-reth", "verifier", "sidecar", "mpt", "fold", "fold/acc")
CODES = ("clippy::too_many_lines", "clippy::cognitive_complexity", "unreachable_pub")
ERR = (OSError, subprocess.SubprocessError, LookupError, ValueError)

def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, errors="replace", **kw)

def git(*args):
    return run(["git", "-c", "core.quotepath=off", *args], check=True).stdout

def attempt(n, f, *args):
    try:
        return f(*args)
    except ERR:
        return ["error"] * n

def counted(path):
    parts = path.split("/")
    return (path.rsplit(".", 1)[-1] in EXT and "vendor" not in parts[:-1]
            and not (TEST_DIRS & set(parts[:-1])) and not TEST_NAME.search(parts[-1]))

def size(base):
    lines = 0
    for row in git("diff", "--no-renames", "--numstat", base, "HEAD").splitlines():
        added, deleted, path = row.split("\t", 2)
        if added != "-" and counted(path):
            lines += int(added) - int(deleted)
    new = sum(1 for row in git("diff", "-M", "--name-status", base, "HEAD").splitlines() if row.startswith("A\t") and counted(row[2:]))
    pub, pattern = 0, None
    inside = False
    for row in git("diff", "--no-renames", "-U0", base, "HEAD").split("\n"):
        if m := re.fullmatch(r"diff --git a/(.+) b/\1", row):
            pattern = PUB.get(m[1].rsplit(".", 1)[-1]) if counted(m[1]) else None
            inside = False
        elif row.startswith("@@"):
            inside = True
        elif inside and pattern and row[:1] in ("+", "-") and pattern.match(row[1:]):
            pub += 1 if row[0] == "+" else -1
    return [lines, new, pub]

def cargo_names(table):
    names = set()
    for key, value in table.items():
        if isinstance(value, dict):
            names |= set(value) if key.endswith("dependencies") else cargo_names(value)
    return names

def names(rev, path):
    shown = run(["git", "show", f"{rev}:{path}"])
    if shown.returncode:
        return set()
    if path.endswith("Cargo.toml"):
        return cargo_names(tomllib.loads(shown.stdout))
    data = json.loads(shown.stdout)
    return {n for key in ("dependencies", "devDependencies", "peerDependencies", "optionalDependencies") for n in data.get(key, {})}

def changed(base):
    return git("diff", "--no-renames", "--name-only", base, "HEAD").splitlines()

def deps(base):
    manifests = [p for p in changed(base) if os.path.basename(p) in ("Cargo.toml", "package.json") and "vendor" not in p.split("/")]
    return [sum(len(names("HEAD", p) - names(base, p)) for p in manifests)]

def crates(base):
    found = set()
    paths = changed(base)
    for path in paths:
        d = os.path.dirname(path)
        while d and not os.path.exists(os.path.join(d, "Cargo.toml")):
            d = os.path.dirname(d)
        try:
            if d and "vendor" not in d.split("/") and "package" in tomllib.loads(pathlib.Path(d, "Cargo.toml").read_text()):
                found.add(d)
        except ValueError:
            pass
    if ".github/size-report/clippy.toml" in paths:
        found |= set(R9)
    return sorted(found)

def clippy(crate, thresholds):
    target = tempfile.mkdtemp()
    env = {**os.environ, "CARGO_TARGET_DIR": target}
    if thresholds:
        env["CLIPPY_CONF_DIR"] = HERE
    try:
        run(["rustup", "component", "add", "clippy"], cwd=crate, check=True)
        out = run(["cargo", "clippy", "--locked", "--message-format=json", "--", *[f"-W{c}" for c in CODES]], cwd=crate, env=env, check=True).stdout
    finally:
        shutil.rmtree(target, ignore_errors=True)
    manifest = os.path.realpath(os.path.join(crate, "Cargo.toml"))
    found = collections.Counter()
    for row in out.splitlines():
        msg = json.loads(row)
        if msg.get("reason") == "compiler-message" and os.path.realpath(msg["manifest_path"]) == manifest:
            found[(msg["message"].get("code") or {}).get("code")] += 1
    return [found[c] for c in CODES]

def unused(text, status, crate):
    if status not in (0, 1):
        raise ValueError(f"cargo machete exited {status}")
    manifest, count, heads = os.path.realpath(os.path.join(crate, "Cargo.toml")), 0, 0
    mine = False
    for row in text.splitlines():
        if m := re.fullmatch(r"(.+) -- (.+):", row):
            heads += 1
            mine = os.path.realpath(m[2]) == manifest
        elif mine and row.startswith("\t"):
            count += 1
    if status == 1 and not heads:
        raise ValueError("cargo machete output not understood")
    return count

def machete(crate):
    out = run(["cargo", "machete", crate])
    return [unused(out.stdout, out.returncode, crate)]

def tsc(path):
    with open(path, encoding="utf-8") as f:
        rows = f.read().splitlines()
    status = re.fullmatch(r"exit=(\d+)", rows[-1])
    count = sum(1 for r in rows if re.search(r"error TS\d+:", r))
    if not status or (status[1] != "0" and not count):
        raise ValueError("tsc output has no status or no error line for a failure")
    return count

def knip(path):
    with open(path, encoding="utf-8") as f:
        issues = json.load(f)["issues"]
    total = lambda *keys: sum(len(i[k]) for i in issues for k in keys)  # noqa: E731
    return [total("files"), total("exports", "types"), total("dependencies", "devDependencies")]

def table(base):
    rows = [("net added non-test lines", "change"), ("new non-test files", "change"), ("new public items", "change"), ("new dependencies", "change")]
    cells = attempt(3, size, base) + attempt(1, deps, base)
    if os.environ.get("LINT") == "1":
        for crate in attempt(0, crates, base):
            rows += [(name, crate) for name in (*CODES, "unused dependencies")]
            cells += attempt(3, clippy, crate, crate in R9) + attempt(1, machete, crate)
        rows += [("tsc exactOptionalPropertyTypes", "explorer"), ("knip unused files", "explorer"), ("knip unused exports", "explorer"), ("knip unused dependencies", "explorer")]
        cells += attempt(1, lambda p: [tsc(p)], os.environ.get("TSC_OUT", "")) + attempt(3, knip, os.environ.get("KNIP_OUT", ""))
    return "| Check | Where | Count |\n|---|---|---|\n" + "".join(f"| {a} | {b} | {c} |\n" for (a, b), c in zip(rows, cells))

def main(base):
    text = table(base)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
            f.write(text)
    else:
        print(text, end="")


if __name__ == "__main__":
    try:
        main(sys.argv[1])
    except Exception as e:  # report only: nothing here may fail the job
        print(f"report.py: {e}", file=sys.stderr)
