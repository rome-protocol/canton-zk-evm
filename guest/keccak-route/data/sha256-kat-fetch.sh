#!/usr/bin/env bash
# Makes sha256-kat.json from NIST's ACVP SHA2-256 vectors (usnistgov/ACVP-Server) at the pinned commit.
# It fetches the prompt and expectedResults file of SHA2-256-1.0 over HTTPS, checks their SHA-256 against the pins below, and keeps the 512 algorithm functional tests (AFT)
# and the one Monte Carlo test (MCT, the "alternate" version) with its 100 digests. The 4 large-data tests are left out: their messages expand to gigabytes.
# Each AFT message is cut to its length (the vector writes "00" for an empty message), and each digest is checked against Python's hashlib before the file is written;
# the 100 MCT digests are worked out here by NIST's alternate algorithm and must equal the file's. Run by hand when the pin changes; CI does not fetch.
set -euo pipefail
COMMIT=c719d09ba78c58c8a2083f0967c23fafb2e088bc
HERE=$(cd "$(dirname "$0")" && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
DIR=SHA2-256-1.0
SP=9c4ec74e526cced84cd6dfdf130f2908e2d340b45ea5d9ea0a4019987ee49dac
SE=776688ef7b6e4dd18ce203ee7d9ee45c6c597248f6c00ec70bdbd59176109e05
base="https://raw.githubusercontent.com/usnistgov/ACVP-Server/$COMMIT/gen-val/json-files/$DIR"
curl -sSfL -A "Rome Protocol" -o "$TMP/prompt.json" "$base/prompt.json"
curl -sSfL -A "Rome Protocol" -o "$TMP/expected.json" "$base/expectedResults.json"
echo "$SP  $TMP/prompt.json" | shasum -a 256 -c -
echo "$SE  $TMP/expected.json" | shasum -a 256 -c -
python3 -I - "$TMP" "$COMMIT" "$DIR" "$SP" "$SE" > "$HERE/sha256-kat.json" <<'PY'
import hashlib, json, sys
tmp, commit, d, sp, se = sys.argv[1:6]
p = json.load(open(f"{tmp}/prompt.json"))
e = json.load(open(f"{tmp}/expected.json"))
assert p["algorithm"] == "SHA2-256"
groups = {g["tgId"]: g for g in p["testGroups"]}
want = {g["tgId"]: g for g in e["testGroups"]}
aft_tg = [g["tgId"] for g in p["testGroups"] if g["testType"] == "AFT"]
mct_tg = [g["tgId"] for g in p["testGroups"] if g["testType"] == "MCT"]
assert len(aft_tg) == 1 and len(mct_tg) == 1
md = {t["tcId"]: t["md"].lower() for t in want[aft_tg[0]]["tests"]}
aft = []
for t in groups[aft_tg[0]]["tests"]:
    assert t["len"] % 8 == 0
    msg = bytes.fromhex(t["msg"])[: t["len"] // 8]
    assert len(msg) == t["len"] // 8
    assert hashlib.sha256(msg).hexdigest() == md[t["tcId"]], t["tcId"]
    aft.append({"tcId": t["tcId"], "msg": msg.hex(), "md": md[t["tcId"]]})
assert len(aft) == 512
assert groups[mct_tg[0]]["mctVersion"] == "alternate" and len(groups[mct_tg[0]]["tests"]) == 1
t = groups[mct_tg[0]]["tests"][0]
seed = bytes.fromhex(t["msg"])[: t["len"] // 8]
res = [r["md"].lower() for r in want[mct_tg[0]]["tests"][0]["resultsArray"]]
assert len(res) == 100
# NIST's alternate Monte Carlo test for SHA-2 (ACVP SHA specification, section 6.2)
size, s, mine = len(seed), seed, []
for _ in range(100):
    a = b = c = s
    for _ in range(1000):
        m = a + b + c
        m = m[:size] if len(m) >= size else m + bytes(size - len(m))
        x = hashlib.sha256(m).digest()
        a, b, c = b, c, x
    mine.append(x.hex())
    s = x
assert mine == res
print(json.dumps({"source": {"repo": "usnistgov/ACVP-Server", "commit": commit, "path": f"gen-val/json-files/{d}", "sha256": {"prompt.json": sp, "expectedResults.json": se}},
                  "aft": aft, "mct": {"tcId": t["tcId"], "seed": seed.hex(), "md": res}}, indent=0))
PY
