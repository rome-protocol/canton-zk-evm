#!/usr/bin/env python3
"""The triggers of the workflows: a new push cancels the run of the one before it, a draft pull request runs the fast checks only, the nightlies stay off ordinary pushes, and a change to
a file the Lean proofs are about starts the proof.

  1. every workflow that runs on pull_request has a top-level concurrency that is keyed on the pull request and cancels only a pull_request run (a run of main, of a schedule and
     by hand is never cancelled);
  2. a workflow that gates a job on a draft pull request (github.event.pull_request.draft) lists ready_for_review in its pull_request types, so that marking the pull request ready runs
     those jobs again at the same head (the newest run of a check is the one the head reports, and a job skipped on the draft must not stand for it); and a workflow that lists
     ready_for_review has cancel-in-progress ${{ github.event_name == 'pull_request' && github.event.action != 'ready_for_review' }}: the ready run waits for a draft run that is still
     going instead of cancelling it (a cancelled job stays in the rollup of that head and fails the merge gate);
  3. a workflow with a schedule starts on a pull request only for a change to its own files: it has paths, they name the workflow itself, and neither PINS nor the pinned-images action
     is among them (those are shared, and match the whole diff of most pull requests);
  4. formal.yml starts on a pull request for every file the proofs pin: each path of formal/FILES, of formal/*/SOURCE, of formal/OstiaFold/CIRCOM and of formal/TRUSTED is matched by one of
     its pull_request paths; and it has no paths on push (main runs everything).

A workflow whose on: this reader cannot parse, and that names pull_request or the draft gate, fails.

Plain text matching on purpose: no YAML library, nothing to install.
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORKFLOWS = os.path.join(ROOT, ".github", "workflows")
errors = []


def fail(msg):
    errors.append(msg)


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def block(text, key, indent):
    """The lines under `key:` at this indent, up to the next line at that indent or less (comments and blank lines skipped)."""
    lines = text.splitlines()
    pad = " " * indent
    out, inside = [], False
    for line in lines:
        if not inside:
            if line == pad + key + ":" or line.startswith(pad + key + ": "):
                inside = True
                out.append(line[len(pad) + len(key) + 1:].strip())
            continue
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if len(line) - len(line.lstrip()) <= indent:
            break
        out.append(line)
    return out if inside else None


def value(lines, key):
    """The text after `key:` on a line of a block, or None."""
    for line in lines or []:
        m = re.match(r"\s*" + re.escape(key) + r":\s*(.*)$", line)
        if m:
            return m.group(1)
    return None


def items(flow):
    """The items of a one-line flow sequence: [a, "b"]."""
    m = re.match(r"^\[(.*)\]\s*(#.*)?$", flow or "")
    if not m:
        return None
    return [x.strip().strip("\"'") for x in m.group(1).split(",") if x.strip()]


def glob_regex(pattern):
    out, i = "", 0
    while i < len(pattern):
        if pattern.startswith("**", i):
            out += ".*"
            i += 2
        elif pattern[i] == "*":
            out += "[^/]*"
            i += 1
        elif pattern[i] == "?":
            out += "[^/]"
            i += 1
        else:
            out += re.escape(pattern[i])
            i += 1
    return re.compile("^" + out + "$")


def covered(path, patterns):
    return any(glob_regex(p).match(path) for p in patterns)


workflows = {}
for path in sorted(glob.glob(os.path.join(WORKFLOWS, "*.yml"))):
    workflows[os.path.basename(path)] = read(path)

for name, text in workflows.items():
    on = block(text, "on", 0)
    pr = block("\n".join(on or []), "pull_request", 2) if on is not None else None
    if pr is None:
        # Fail closed: a workflow that names pull_request in its triggers, or gates on a draft, but whose on: block this reader cannot read (`on: pull_request`, `on: [pull_request, push]`,
        # `on: {pull_request: ...}`, a quoted key) must not pass unchecked.
        if on is None:
            fail(f"{name}: has no top-level on: block this test can read")
        elif re.search(r"\bpull_request\b", "\n".join(on)) or "github.event.pull_request.draft" in text:
            fail(f"{name}: names pull_request or gates on a draft, but its on: / pull_request: is not a block mapping this test can read (write `on:` then `  pull_request:` on its own lines)")
        continue
    # 1. concurrency
    conc = block(text, "concurrency", 0)
    if conc is None:
        fail(f"{name}: runs on pull_request and has no top-level concurrency: a new push must cancel the run of the one before it")
    else:
        group = value(conc, "group") or ""
        cancel = value(conc, "cancel-in-progress") or ""
        if "github.event.pull_request.number" not in group:
            fail(f"{name}: concurrency.group is not keyed on github.event.pull_request.number")
        has_ready = "ready_for_review" in (items(value(pr, "types")) or [])
        want = "${{ github.event_name == 'pull_request' && github.event.action != 'ready_for_review' }}" if has_ready else "${{ github.event_name == 'pull_request' }}"
        if cancel.strip() != want:
            fail(f"{name}: concurrency.cancel-in-progress must be {want}: only a pull request run is cancelled"
                 + (" and marking a draft ready must wait for the draft run, not cancel it (a cancelled job stays in the rollup of that head)" if has_ready else ""))
        if "github.run_id" not in group and "github.ref" not in group:
            fail(f"{name}: concurrency.group of a run that is not a pull request must carry github.run_id or github.ref")
        if "github.run_id" not in group and "github.event_name" not in group:
            fail(f"{name}: concurrency.group must keep a run of main and a run of a schedule apart (github.run_id, or github.event_name with github.ref)")
    # 2. a draft gate needs ready_for_review
    if "github.event.pull_request.draft" in text:
        types = items(value(pr, "types"))
        if not types or "ready_for_review" not in types:
            fail(f"{name}: gates a job on a draft pull request and has no ready_for_review in its pull_request types")
        else:
            for t in ("opened", "synchronize", "reopened"):
                if t not in types:
                    fail(f"{name}: pull_request types lacks {t} (the default types, which an explicit list replaces)")
    # 3. a nightly starts on a pull request for its own files only
    if re.search(r"^  schedule:", "\n".join(on), re.M):
        paths = items(value(pr, "paths"))
        if not paths:
            fail(f"{name}: has a schedule and starts on every pull request: give pull_request paths of its own files")
        else:
            if f".github/workflows/{name}" not in paths:
                fail(f"{name}: its pull_request paths do not name the workflow itself")
            for p in paths:
                if p == "PINS" or p.startswith(".github/actions/pinned-images"):
                    fail(f"{name}: a nightly starts on a pull request only for its own files, and {p} is shared")

# 4. formal.yml covers what the proofs pin
formal = workflows.get("formal.yml", "")
on = block(formal, "on", 0) or []
pr = block("\n".join(on), "pull_request", 2)
push = block("\n".join(on), "push", 2)
paths = items(value(pr, "paths")) if pr else None
if not paths:
    fail("formal.yml: pull_request has no paths")
else:
    if push is not None and value(push, "paths") is not None:
        fail("formal.yml: push to main must run without paths")
    pinned = set()
    for f in glob.glob(os.path.join(ROOT, "formal", "*", "SOURCE")) + [os.path.join(ROOT, "formal", "OstiaFold", "CIRCOM"), os.path.join(ROOT, "formal", "TRUSTED")]:
        for line in read(f).splitlines():
            m = re.match(r"^[0-9a-f]{64}\s+(\S+)$", line)
            if m:
                pinned.add(m.group(1))
    for line in read(os.path.join(ROOT, "formal", "FILES")).splitlines():
        if line.strip() and not line.startswith("#"):
            pinned.add(line.strip())
    pinned.add(".github/workflows/formal.yml")
    pinned.add("PINS")
    if len(pinned) < 40:
        fail(f"formal.yml: only {len(pinned)} pinned files found; the lists in formal/ were not read")
    for p in sorted(pinned):
        if not covered(p, paths):
            fail(f"formal.yml: the pinned file {p} is not matched by its pull_request paths: a change to it would not run the proof")

if errors:
    for e in errors:
        print("FAIL: " + e, file=sys.stderr)
    sys.exit(1)
print(f"ci_triggers_static: {len(workflows)} workflows ok")
