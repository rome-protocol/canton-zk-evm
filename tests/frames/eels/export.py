#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""
Write the patches of the port from a working tree of EELS, so that `build.sh` makes that tree again.

    export.py WORKTREE PINNED_COMMIT_REPO

WORKTREE is a tree that `build.sh` made, with the port edited in it; PINNED_COMMIT_REPO is any clone of EELS that has
the pinned commit. The base is made as `build.sh` makes it (the pinned files, then `prepare_base.py`), and each patch is
the difference from it, for one part of the tree. A file the port deletes is named in `patches/deleted.txt` (the build removes
it before the patches apply); a file it adds is whole in its patch. The patches are made with no context lines
(`git apply --unidiff-zero`), so that they carry only the lines the port changes.
"""
import ast
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent

PARTS = [
    ("0001-ostia-fork.patch", ["src/ethereum/forks/ostia"]),
    ("0002-spec-tools.patch", ["src/ethereum_spec_tools"]),
    ("0003-framework.patch", ["packages/testing/src"]),
    ("0004-tests.patch", ["tests/ostia"]),
    ("0005-pyproject.patch", ["pyproject.toml", "uv.lock"]),
]
BASE_PATHS = [
    "src/ethereum/forks",
    "src/ethereum_spec_tools",
    "packages/testing/src",
    "tests/bogota",
    "pyproject.toml",
    "uv.lock",
]


def copy(source: Path, target: Path) -> None:
    if source.is_dir():
        shutil.copytree(source, target, ignore=shutil.ignore_patterns("__pycache__", "*.pyc", "*.egg-info"))
    else:
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)


def main(worktree: Path, repo: Path) -> None:
    pinned = dict(
        line.split("=", 1) for line in (HERE / "PINS").read_text().splitlines() if line and not line.startswith("#")
    )["EELS_COMMIT"]
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        base = root / "a"
        base.mkdir()
        archive = subprocess.run(["git", "-C", str(repo), "archive", pinned, *BASE_PATHS], check=True, capture_output=True).stdout
        subprocess.run(["tar", "-x", "-C", str(base)], input=archive, check=True)
        sys.path.insert(0, str(HERE))
        import prepare_base

        prepare_base.copy_base(base)
        mine = root / "b"
        mine.mkdir()
        for _, paths in PARTS:
            for path in paths:
                copy(worktree / path, mine / path)
        patches = HERE / "patches"
        if patches.exists():
            shutil.rmtree(patches)
        patches.mkdir()
        # What the port removes is named in two lists, which the build removes from the base before the patches apply, so that
        # the patches do not show it: whole files (deleted.txt) and top-level definitions (removed.txt).
        tests = "tests/ostia/eip8141_frame_transactions"
        deleted, removed = [], []
        for path in sorted((base / tests).rglob("*.py")):
            relative = path.relative_to(base)
            if not (mine / relative).exists():
                deleted.append(relative.as_posix())
                continue
            kept = set(prepare_base.top_level_names((mine / relative).read_text()))
            for name in prepare_base.top_level_names(path.read_text()):
                if name not in kept:
                    removed.append(f"{path.name}::{name}")
        (patches / "deleted.txt").write_text("".join(f"{name}\n" for name in deleted))
        (patches / "removed.txt").write_text("".join(f"{name}\n" for name in removed))
        prepare_base.apply_removals(base, deleted, removed)
        print(f"deleted.txt: {len(deleted)} files; removed.txt: {len(removed)} definitions")
        for name, paths in PARTS:
            chunks = []
            for path in paths:
                left = base / path
                if not left.exists():
                    # a part with no base at all (never the case here): diff against nothing
                    left = root / "empty"
                    left.mkdir(exist_ok=True)
                result = subprocess.run(
                    ["git", "diff", "--no-index", "--no-prefix", "--no-color", "--binary", "-U0", f"a/{path}", f"b/{path}"],
                    cwd=root, capture_output=True, text=True,
                )
                if result.returncode not in (0, 1):
                    raise SystemExit(result.stderr)
                chunks.append(result.stdout)
            text = "".join(chunks)
            if text:
                (patches / name).write_text(text)
                added = sum(1 for l in text.splitlines() if l.startswith("+") and not l.startswith("+++"))
                removed = sum(1 for l in text.splitlines() if l.startswith("-") and not l.startswith("---"))
                print(f"{name}: +{added} -{removed}")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
