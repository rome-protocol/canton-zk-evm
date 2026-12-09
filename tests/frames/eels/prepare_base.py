#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""
Make the base the port's patches apply to, inside a tree of EELS at its pinned commit.

    prepare_base.py TREE

The Ostia fork is Osaka's with the frame code of the Bogota fork re-derived on it, so its base is Osaka's copy with the
Bogota fork's frame files beside it (unedited); its tests start as a copy of the Bogota fork's EIP-8141 tests; and the
framework's list of the fork's EIPs starts as the Bogota one's. Then what the port removes is removed: the files in
`patches/deleted.txt` and the top-level definitions (tests, helpers, constants) in `patches/removed.txt`, one
`file::name` per line. The patches turn the base into the port, and show only the lines the port changes: nothing here
edits a file but to remove those.
"""
import ast
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TESTS = "tests/ostia/eip8141_frame_transactions"


def copy_tree(source: Path, target: Path) -> None:
    shutil.copytree(source, target, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))


def copy_base(tree: Path) -> None:
    forks = tree / "src/ethereum/forks"
    ostia = forks / "ostia"
    bogota = forks / "bogota"
    if ostia.exists():
        raise SystemExit(f"{ostia} exists: start from a clean checkout")
    copy_tree(forks / "osaka", ostia)
    # Osaka's transactions are one module; the frame transaction needs a package beside it.
    (ostia / "transactions").mkdir()
    (ostia / "transactions.py").rename(ostia / "transactions/__init__.py")
    for name in (
        "transactions/frame_transaction.py",
        "frame_processing.py",
        "vm/frame_interpreter.py",
        "vm/instructions/frame.py",
        "vm/protocol_verifiers/__init__.py",
        "vm/protocol_verifiers/mapping.py",
    ):
        target = ostia / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(bogota / name, target)
    tests = tree / "tests"
    copy_tree(tests / "bogota/eip8141_frame_transactions", tests / "ostia/eip8141_frame_transactions")
    shutil.copyfile(tests / "bogota/__init__.py", tests / "ostia/__init__.py")
    eips = tree / "packages/testing/src/execution_testing/forks/forks/eips"
    copy_tree(eips / "bogota", eips / "ostia")


def definition_names(node: ast.stmt) -> list:
    if isinstance(node, (ast.FunctionDef, ast.ClassDef)):
        return [node.name]
    if isinstance(node, ast.Assign):
        return [t.id for t in node.targets if isinstance(t, ast.Name)]
    if isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name):
        return [node.target.id]
    return []


def top_level_names(source: str) -> list:
    names = []
    for node in ast.parse(source).body:
        names += definition_names(node)
    return names


def remove_definitions(path: Path, names: set) -> None:
    """Delete the top-level definitions `names` from a file, with their decorators, the comment lines above and a docstring after."""
    source = path.read_text()
    lines = source.splitlines(keepends=True)
    body = ast.parse(source).body
    spans = []
    for index, node in enumerate(body):
        if not names.intersection(definition_names(node)):
            continue
        start = (node.decorator_list[0].lineno if getattr(node, "decorator_list", None) else node.lineno) - 1
        while start > 0 and lines[start - 1].lstrip().startswith("#"):
            start -= 1
        end = node.end_lineno
        following = body[index + 1] if index + 1 < len(body) else None
        if (
            isinstance(following, ast.Expr)
            and isinstance(getattr(following, "value", None), ast.Constant)
            and isinstance(following.value.value, str)
        ):
            end = following.end_lineno
        spans.append((start, end))
    for start, end in sorted(spans, reverse=True):
        del lines[start:end]
        while start < len(lines) and start > 1 and not lines[start - 1].strip() and not lines[start - 2].strip() and not lines[start].strip():
            del lines[start]
    path.write_text("".join(lines))


def apply_removals(tree: Path, deleted: list, removed: list) -> None:
    for name in deleted:
        (tree / name).unlink(missing_ok=True)
    by_file = {}
    for entry in removed:
        file, name = entry.split("::")
        by_file.setdefault(file, set()).add(name)
    for file, names in by_file.items():
        remove_definitions(tree / TESTS / file, names)


def read_list(path: Path) -> list:
    return [line for line in path.read_text().splitlines() if line] if path.exists() else []


def main(tree: Path) -> None:
    copy_base(tree)
    apply_removals(tree, read_list(HERE / "patches/deleted.txt"), read_list(HERE / "patches/removed.txt"))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
