#!/usr/bin/env python3
"""Reads the coverage that `dpm test --show-coverage` prints, for the templates and choices of one package.

usage: check.py PACKAGE DPM_TEST_OUTPUT BASELINE SRC_DIR... [--write-baseline]

The templates and choices the package defines are read from its source (SRC_DIR...: every `template` and every `choice` in it, and the `Archive` that each template
has); dpm lists the ones no test touched. The rest are covered. The BASELINE file lists the choices that have tests today, one `Module:Template:Choice` per line.
Exit 1 when a choice of the baseline is still defined and no test exercises it any more. A new choice without a test, and a removed choice, do not fail.
With --write-baseline the file is written from this run instead of being checked.
"""
import os
import re
import sys

CHOICE = re.compile(r"^\s+(?:nonconsuming\s+|preconsuming\s+|postconsuming\s+)?choice\s+([A-Z]\w*)\b")
TEMPLATE = re.compile(r"^template\s+([A-Z]\w*)\b")
MODULE = re.compile(r"^module\s+([\w.]+)")


def defined(src_dirs):
    """(templates, choices): sets of Module:Template and Module:Template:Choice."""
    templates, choices = set(), set()
    for d in src_dirs:
        for dirpath, _, files in os.walk(d):
            for name in sorted(files):
                if not name.endswith(".daml"):
                    continue
                module = template = None
                for line in open(os.path.join(dirpath, name), encoding="utf-8"):
                    m = MODULE.match(line)
                    if m:
                        module = m.group(1)
                    t = TEMPLATE.match(line)
                    if t:
                        template = t.group(1)
                        templates.add(f"{module}:{template}")
                        choices.add(f"{module}:{template}:Archive")
                    elif line[:1] not in (" ", "\t", "\n", "-", "") and template:
                        template = None  # a top-level declaration ends the template
                    c = CHOICE.match(line) if template else None
                    if c:
                        choices.add(f"{module}:{template}:{c.group(1)}")
    return templates, choices


def never(text, heading):
    """The names dpm lists under an `internal ... never ...:` line of its output."""
    found, on = set(), False
    for line in text.splitlines():
        if re.match(rf"^\s+{heading}: \d+", line):
            on = True
            continue
        if on:
            if line.startswith("    ") and re.match(r"^\s+[\w.]+(:[\w']+)+$", line):
                found.add(line.strip())
            else:
                on = False
    return found


def main(argv):
    write = "--write-baseline" in argv
    argv = [a for a in argv if a != "--write-baseline"]
    if len(argv) < 5:
        print(__doc__, file=sys.stderr)
        return 2
    pkg, output, baseline, src_dirs = argv[1], argv[2], argv[3], argv[4:]
    text = open(output, encoding="utf-8", errors="replace").read()
    if "Modules internal to this package" not in text:
        print("FAIL: no coverage in the output of dpm test")
        return 1
    templates, choices = defined(src_dirs)
    untouched_templates = never(text, "internal templates never created") & templates
    untouched_choices = never(text, "internal template choices never exercised") & choices
    covered = choices - untouched_choices
    explicit = {c for c in choices if not c.endswith(":Archive")}
    print(f"{pkg}: templates {len(templates) - len(untouched_templates)} of {len(templates)} created in the tests; "
          f"choices {len(covered)} of {len(choices)} exercised ({100.0 * len(covered) / max(len(choices), 1):.1f}%); "
          f"of those, the choices written in the source {len(covered & explicit)} of {len(explicit)}")
    for c in sorted(untouched_choices):
        print(f"  no test: {c}")
    for t in sorted(untouched_templates):
        print(f"  never created: {t}")
    if write:
        with open(baseline, "w", encoding="utf-8") as fh:
            fh.write("".join(c + "\n" for c in sorted(covered)))
        print(f"wrote {baseline} ({len(covered)} choices)")
        return 0
    base = {l.strip() for l in open(baseline, encoding="utf-8") if l.strip()}
    lost = sorted(base & untouched_choices)
    for c in lost:
        print(f"FAIL: {c} had tests and has none now")
    return 1 if lost else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
