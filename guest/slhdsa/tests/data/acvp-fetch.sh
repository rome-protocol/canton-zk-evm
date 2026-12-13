#!/usr/bin/env bash
# Makes acvp-sigver.json from NIST's ACVP SLH-DSA signature-check vectors (usnistgov/ACVP-Server) at the pinned commit.
# It fetches the two files over HTTPS, checks their git blob ids and SHA-256 against the pins below, and keeps the SLH-DSA-SHA2-128s, -192s and -256s
# groups of the pure external interface and of the internal interface. The pre-hash groups and the other parameter sets are left out.
# Run by hand when the pin changes; CI does not fetch.
set -euo pipefail
COMMIT=c719d09ba78c58c8a2083f0967c23fafb2e088bc
BLOB_PROMPT=185b8cba519cabe418998124bc3b1f18dfb6e839
SHA_PROMPT=42c00dcb860901b310ab6b3b3e25c6cb18d473306cb6a173a8675e93c88245ad
BLOB_EXPECTED=b076938898379fb81a2ffcd218f681ee6a9f5419
SHA_EXPECTED=f7a5744806df55bd603fbefc637f438756246f963cd5160c5596ec3c7919d3fe
HERE=$(cd "$(dirname "$0")" && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
base="https://raw.githubusercontent.com/usnistgov/ACVP-Server/$COMMIT/gen-val/json-files/SLH-DSA-sigVer-FIPS205"
curl -sSfL -A "Rome Protocol" -o "$TMP/prompt.json" "$base/prompt.json"
curl -sSfL -A "Rome Protocol" -o "$TMP/expectedResults.json" "$base/expectedResults.json"
echo "$SHA_PROMPT  $TMP/prompt.json" | shasum -a 256 -c -
echo "$SHA_EXPECTED  $TMP/expectedResults.json" | shasum -a 256 -c -
[ "$(git hash-object "$TMP/prompt.json")" = "$BLOB_PROMPT" ]
[ "$(git hash-object "$TMP/expectedResults.json")" = "$BLOB_EXPECTED" ]
python3 -I - "$TMP" "$COMMIT" "$SHA_PROMPT" "$SHA_EXPECTED" > "$HERE/acvp-sigver.json" <<'PY'
import json, sys
tmp, commit, sp, se = sys.argv[1:5]
p = json.load(open(tmp + "/prompt.json"))
e = json.load(open(tmp + "/expectedResults.json"))
res = {g["tgId"]: {t["tcId"]: t["testPassed"] for t in g["tests"]} for g in e["testGroups"]}
ext, internal = [], []
for g in p["testGroups"]:
    if g["parameterSet"] not in ("SLH-DSA-SHA2-128s", "SLH-DSA-SHA2-192s", "SLH-DSA-SHA2-256s"):
        continue
    for t in g["tests"]:
        row = {"set": g["parameterSet"], "tcId": t["tcId"], "pk": t["pk"].lower(), "message": t["message"].lower(),
               "signature": t["signature"].lower(), "expected": res[g["tgId"]][t["tcId"]]}
        if g["signatureInterface"] == "external" and g["preHash"] == "pure":
            row["context"] = t["context"].lower()
            ext.append(row)
        elif g["signatureInterface"] == "internal":
            internal.append(row)
doc = {"source": {"repo": "usnistgov/ACVP-Server", "commit": commit,
                  "path": "gen-val/json-files/SLH-DSA-sigVer-FIPS205",
                  "sha256": {"prompt.json": sp, "expectedResults.json": se}},
       "external_pure": ext, "internal": internal}
print(json.dumps(doc, indent=1))
PY
