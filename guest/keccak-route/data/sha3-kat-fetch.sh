#!/usr/bin/env bash
# Makes sha3-kat.json from NIST's ACVP SHA-3 and SHAKE vectors (usnistgov/ACVP-Server) at the pinned commit.
# It fetches the prompt and expectedResults file of each of the six algorithms over HTTPS, checks their SHA-256 against the pins below, and keeps the
# algorithm functional tests (AFT) whose message length and output length are whole bytes (the crate hashes bytes). The Monte Carlo and large-data groups are left out.
# Run by hand when the pin changes; CI does not fetch.
set -euo pipefail
COMMIT=c719d09ba78c58c8a2083f0967c23fafb2e088bc
HERE=$(cd "$(dirname "$0")" && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
PINS='SHA3-224-2.0 3302fcb3d7b7265cc3c2513f3f87ca7d036e7ce2d6aecd37d98414272f40845a 42785618dd8edbadaffec821ba74efe50e36477bc33c88e6a622aedcaa8bc496
SHA3-256-2.0 1dd47c747b93dfdef583d62074a2097f207753d94969766a84ce3e917a1e1446 f3d600d1cd031bb339f8d32ff94e19a6ab5f4e82d3f6115e564ebbf521d22e70
SHA3-384-2.0 7b4814a836ed6374c7a550b05527308ca9992624162c4eb7aff6f5d4054d8f36 ff8b8b6f5180db234581746d76cc71892a4735670233316bfb78381b95dfaa54
SHA3-512-2.0 670801995987d9f80ec2a124477020242bbfee51d02d799b60fd05fc9147c2df a6bd247f6d0b45b0c41c11d6284fe8ac833c2bcfc8c9375361ee8493c2b56d82
SHAKE-128-FIPS202 afebc2a6b0366ff77d87d6824af64c5ff44a7dc50300af3e0fed417d85eedaa1 aa71446ad7a6f700b1f47a585d49b49ffbdca476c18a0f9a2dd37dbceeae1e9d
SHAKE-256-FIPS202 b9d6e0e74cbfe485e7f3c0ccec98d21f3e68216678b1486d0ac49e821310d662 7a346ad391c2e945d099eb8ad8fbb3d9d7f9526a3a2d094927c0055df8c0e068'
while read -r dir sp se; do
  base="https://raw.githubusercontent.com/usnistgov/ACVP-Server/$COMMIT/gen-val/json-files/$dir"
  curl -sSfL -o "$TMP/$dir.prompt.json" "$base/prompt.json"
  curl -sSfL -o "$TMP/$dir.expected.json" "$base/expectedResults.json"
  echo "$sp  $TMP/$dir.prompt.json" | shasum -a 256 -c -
  echo "$se  $TMP/$dir.expected.json" | shasum -a 256 -c -
done <<< "$PINS"
python3 -I - "$TMP" "$COMMIT" "$PINS" > "$HERE/sha3-kat.json" <<'PY'
import json, sys
tmp, commit, pins = sys.argv[1:4]
src, tests = {}, []
for line in pins.splitlines():
    d, sp, se = line.split()
    p = json.load(open(f"{tmp}/{d}.prompt.json"))
    e = json.load(open(f"{tmp}/{d}.expected.json"))
    alg = p["algorithm"]
    src[d] = {"prompt.json": sp, "expectedResults.json": se}
    res = {g["tgId"]: {t["tcId"]: t["md"] for t in g["tests"]} for g in e["testGroups"] if g["tgId"] in {x["tgId"] for x in p["testGroups"] if x["testType"] == "AFT"}}
    for g in p["testGroups"]:
        if g["testType"] != "AFT":
            continue
        for t in g["tests"]:
            if t["len"] % 8 or t.get("outLen", 0) % 8:
                continue
            row = {"alg": alg, "tcId": t["tcId"], "msg": t["msg"].lower(), "md": res[g["tgId"]][t["tcId"]].lower()}
            if "outLen" in t:
                row["outLen"] = t["outLen"] // 8
            tests.append(row)
print(json.dumps({"source": {"repo": "usnistgov/ACVP-Server", "commit": commit, "path": "gen-val/json-files", "sha256": src}, "tests": tests}, indent=0))
PY
