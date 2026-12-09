#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""
Pin and pack the fixtures the port fills.

    pack.py write FIXTURE_DIR    # write fixtures/MANIFEST.sha256 and one fixtures/ostia-<format>.tar.xz per format
    pack.py check FIXTURE_DIR    # the files of a new fill are exactly the manifest's, byte for byte
    pack.py verify               # the committed archives hold exactly the manifest's files
    pack.py unpack OUT           # unpack the committed archives into OUT (the layout of a fill)

The manifest is the pin: the SHA-256 of each fixture file, the path relative to the fill's directory, sorted, and its own
SHA-256 is `FIXTURES_MANIFEST_SHA256` in PINS. The archives are for people and for the engines' replay; their bytes are not
pinned, since they depend on the compressor. The fill's `.meta` directory (its time and command line) is not a fixture.
"""
import hashlib
import io
import lzma
import sys
import tarfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "fixtures"
MANIFEST = OUT / "MANIFEST.sha256"
FORMATS = ["state_tests", "transaction_tests", "blockchain_tests", "blockchain_tests_engine"]


def hashes(root: Path) -> dict:
    result = {}
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root)
        if path.is_file() and relative.parts[0] in FORMATS:
            result[relative.as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
    return result


def read_manifest() -> dict:
    result = {}
    for line in MANIFEST.read_text().splitlines():
        digest, name = line.split("  ", 1)
        result[name] = digest
    return result


def write(root: Path) -> None:
    OUT.mkdir(exist_ok=True)
    found = hashes(root)
    MANIFEST.write_text("".join(f"{digest}  {name}\n" for name, digest in found.items()))
    for fmt in FORMATS:
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w", format=tarfile.GNU_FORMAT) as tar:
            for name in found:
                if name.split("/")[0] != fmt:
                    continue
                data = (root / name).read_bytes()
                info = tarfile.TarInfo(name)
                info.size = len(data)
                info.mtime = 0
                info.mode = 0o644
                tar.addfile(info, io.BytesIO(data))
        (OUT / f"ostia-{fmt}.tar.xz").write_bytes(lzma.compress(buffer.getvalue(), preset=6))
    digest = hashlib.sha256(MANIFEST.read_bytes()).hexdigest()
    print(f"{len(found)} fixture files, manifest SHA-256 {digest}")


def check(root: Path) -> int:
    want, have = read_manifest(), hashes(root)
    bad = [name for name in sorted(set(want) | set(have)) if want.get(name) != have.get(name)]
    for name in bad[:20]:
        print("differs:", name)
    print(f"{len(have)} files, {len(bad)} differ from the manifest")
    return 1 if bad else 0


def unpack(target: Path) -> dict:
    found = {}
    for fmt in FORMATS:
        with tarfile.open(OUT / f"ostia-{fmt}.tar.xz") as tar:
            for member in tar.getmembers():
                data = tar.extractfile(member).read()
                found[member.name] = hashlib.sha256(data).hexdigest()
                if target is not None:
                    path = target / member.name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(data)
    return found


def verify() -> int:
    want, have = read_manifest(), unpack(None)
    bad = [name for name in sorted(set(want) | set(have)) if want.get(name) != have.get(name)]
    for name in bad[:20]:
        print("differs:", name)
    print(f"{len(have)} files in the archives, {len(bad)} differ from the manifest")
    return 1 if bad else 0


if __name__ == "__main__":
    command = sys.argv[1]
    if command == "write":
        write(Path(sys.argv[2]))
    elif command == "check":
        sys.exit(check(Path(sys.argv[2])))
    elif command == "verify":
        sys.exit(verify())
    elif command == "unpack":
        unpack(Path(sys.argv[2]))
    else:
        raise SystemExit(__doc__)
