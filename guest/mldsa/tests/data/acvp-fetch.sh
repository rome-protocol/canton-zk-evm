#!/usr/bin/env bash
# Makes acvp-sigver.json from NIST's ACVP ML-DSA signature-check vectors (usnistgov/ACVP-Server) at the pinned commit.
# It fetches the two files over HTTPS, checks their SHA-256 against the pins below, and keeps the ML-DSA-44, ML-DSA-65 and ML-DSA-87
# groups of the pure external interface and of the internal interface with the message given (not the externally computed mu).
# Run by hand when the pin changes; CI does not fetch.
set -euo pipefail
COMMIT=c719d09ba78c58c8a2083f0967c23fafb2e088bc
SHA_PROMPT=c079f98addbde09bb8a577fa37683fa592a32e82ea116f1de21c91eda8c8c9bb
SHA_EXPECTED=09404115e6ae01df4d7da39d26923f5e7d0f4f4aa8337968e06151ec322e4013
HERE=$(cd "$(dirname "$0")" && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
base="https://raw.githubusercontent.com/usnistgov/ACVP-Server/$COMMIT/gen-val/json-files/ML-DSA-sigVer-FIPS204"
curl -sSfL -A "Rome Protocol rome@romeprotocol.com" -o "$TMP/prompt.json" "$base/prompt.json"
curl -sSfL -A "Rome Protocol rome@romeprotocol.com" -o "$TMP/expectedResults.json" "$base/expectedResults.json"
echo "$SHA_PROMPT  $TMP/prompt.json" | shasum -a 256 -c -
echo "$SHA_EXPECTED  $TMP/expectedResults.json" | shasum -a 256 -c -
python3 -I - "$TMP" "$COMMIT" "$SHA_PROMPT" "$SHA_EXPECTED" > "$HERE/acvp-sigver.json" <<'PY'
import json, sys
tmp, commit, sp, se = sys.argv[1:5]
p = json.load(open(tmp + "/prompt.json"))
e = json.load(open(tmp + "/expectedResults.json"))
res = {g["tgId"]: {t["tcId"]: t["testPassed"] for t in g["tests"]} for g in e["testGroups"]}
ext, internal = [], []
for g in p["testGroups"]:
    if g["parameterSet"] not in ("ML-DSA-44", "ML-DSA-65", "ML-DSA-87"):
        continue
    for t in g["tests"]:
        row = {"set": g["parameterSet"], "tcId": t["tcId"], "pk": t["pk"].lower(), "message": t["message"].lower() if "message" in t else None,
               "signature": t["signature"].lower(), "expected": res[g["tgId"]][t["tcId"]]}
        if g["signatureInterface"] == "external" and g["preHash"] == "pure":
            row["context"] = t["context"].lower()
            ext.append(row)
        elif g["signatureInterface"] == "internal" and not g["externalMu"]:
            internal.append(row)
doc = {"source": {"repo": "usnistgov/ACVP-Server", "commit": commit,
                  "path": "gen-val/json-files/ML-DSA-sigVer-FIPS204",
                  "sha256": {"prompt.json": sp, "expectedResults.json": se}},
       "external_pure": ext, "internal": internal}
print(json.dumps(doc, indent=1))
PY
