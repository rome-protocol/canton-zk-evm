#!/usr/bin/env bash
# The small checks the network scripts rely on, run without a GPU, Docker or Canton:
#   - network/canton/check-damlc.sh refuses a damlc whose registry manifest is not the pinned one (a re-pushed tag)
#   - network/canton/check-sdk-damlc.sh refuses an SDK manifest whose damlc entry is not the pinned version, even when another component has that version
#   - network/canton/fetch-jar.sh takes the Canton jar out of the release tarball and refuses a tarball or jar that is not the pinned one
#   - network/canton/dar-id.sh prints a DAR's SHA-256 and its main package id (read with Python's zipfile, no unzip)
#   - network/canton/check-package.sh refuses a package id that the participant's Ledger API does not list
#   - network/check-program-vk.sh refuses a built programVK that is not the recorded one
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
WORK=$(mktemp -d); trap 'rm -rf "$WORK"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# --- check-damlc.sh, against a curl that serves a fixed manifest
mkdir "$WORK/bin"
cat > "$WORK/bin/curl" <<'FAKE'
#!/usr/bin/env bash
echo "$*" >> "$FAKE_CURL_LOG"
out=
while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
cat "$FAKE_MANIFEST" > "${out:-/dev/stdout}"
FAKE
chmod +x "$WORK/bin/curl"
printf '{"schemaVersion":2,"layers":[{"digest":"sha256:aa"}]}' > "$WORK/manifest.json"
export FAKE_MANIFEST=$WORK/manifest.json FAKE_CURL_LOG=$WORK/curl.log
good=$(sha "$WORK/manifest.json")
PATH="$WORK/bin:$PATH" "$ROOT/network/canton/check-damlc.sh" "$good" >/dev/null || fail "check-damlc.sh refused the pinned manifest"
grep -q 'damlc/manifests/.*linux_amd64' "$FAKE_CURL_LOG" || fail "check-damlc.sh did not ask for the linux manifest of damlc"
printf '{"schemaVersion":2,"layers":[{"digest":"sha256:bb"}]}' > "$WORK/manifest.json"
out=$(PATH="$WORK/bin:$PATH" "$ROOT/network/canton/check-damlc.sh" "$good" 2>&1) && fail "check-damlc.sh accepted a changed manifest"
grep -q "$good" <<<"$out" || fail "the refusal does not name the pinned digest"
PATH="$WORK/bin:$PATH" "$ROOT/network/canton/check-damlc.sh" "not-a-sha" >/dev/null 2>&1 && fail "check-damlc.sh accepted a malformed pin"
# The pin in PINS is the default.
grep -q 'check-damlc.sh' "$ROOT/network/canton/fetch.sh" || fail "fetch.sh does not run check-damlc.sh"

# --- check-sdk-damlc.sh: it reads the damlc entry, not any line with the version
sdkm() { printf 'spec:\n  components:\n    codegen:\n      version: 3.6.2\n    damlc:\n      version: %s\n    daml-script:\n      version: 3.6.2\n' "$1" > "$WORK/sdk.yaml"; }
sdkm 3.6.2
"$ROOT/network/canton/check-sdk-damlc.sh" "$WORK/sdk.yaml" 3.6.2 >/dev/null || fail "check-sdk-damlc.sh refused a manifest whose damlc is the pinned version"
sdkm 3.6.1
out=$("$ROOT/network/canton/check-sdk-damlc.sh" "$WORK/sdk.yaml" 3.6.2 2>&1) && fail "check-sdk-damlc.sh accepted a damlc that is not the pinned version, because another component has it"
grep -q "damlc '3.6.1'" <<<"$out" || fail "check-sdk-damlc.sh: no clear error for another damlc version ($out)"
printf 'spec:\n  components:\n    codegen:\n      version: 3.6.2\n' > "$WORK/sdk.yaml"
"$ROOT/network/canton/check-sdk-damlc.sh" "$WORK/sdk.yaml" 3.6.2 >/dev/null 2>&1 && fail "check-sdk-damlc.sh accepted a manifest with no damlc"
"$ROOT/network/canton/check-sdk-damlc.sh" "$WORK/missing.yaml" 3.6.2 >/dev/null 2>&1 && fail "check-sdk-damlc.sh accepted a missing manifest"
grep -q 'check-sdk-damlc.sh' "$ROOT/network/canton/fetch.sh" || fail "fetch.sh does not run check-sdk-damlc.sh"

# --- fetch-jar.sh, against a curl that serves a small tarball laid out like the Canton release
# shellcheck disable=SC1091
. "$ROOT/PINS"
mkdir -p "$WORK/rel/canton-open-source-$CANTON_VERSION/lib" "$WORK/jbin"
printf 'a pretend jar' > "$WORK/rel/canton-open-source-$CANTON_VERSION/lib/canton-open-source-$CANTON_VERSION.jar"
tar -czf "$WORK/rel.tar.gz" -C "$WORK/rel" "canton-open-source-$CANTON_VERSION"
cat > "$WORK/jbin/curl" <<'FAKE'
#!/usr/bin/env bash
echo "$*" >> "$FAKE_CURL_LOG"
out=
while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
cp "$FAKE_TARBALL" "$out"
FAKE
chmod +x "$WORK/jbin/curl"
export FAKE_TARBALL=$WORK/rel.tar.gz FAKE_CURL_LOG=$WORK/jar-curl.log
tsha=$(sha "$WORK/rel.tar.gz"); jsha=$(sha "$WORK/rel/canton-open-source-$CANTON_VERSION/lib/canton-open-source-$CANTON_VERSION.jar")
: > "$FAKE_CURL_LOG"
got=$(PATH="$WORK/jbin:$PATH" "$ROOT/network/canton/fetch-jar.sh" "$WORK/jar1" "$tsha" "$jsha") || fail "fetch-jar.sh refused the pinned tarball and jar"
[ "$got" = "$WORK/jar1/canton-open-source-$CANTON_VERSION.jar" ] || fail "fetch-jar.sh did not print the path of the jar it took out ($got)"
[ "$(sha "$got")" = "$jsha" ] || fail "fetch-jar.sh did not print the path of the jar it took out ($got)"
grep -q "$CANTON_TARBALL_URL" "$FAKE_CURL_LOG" || fail "fetch-jar.sh did not download the tarball at CANTON_TARBALL_URL"
[ "$(find "$WORK/jar1" -type f | wc -l | tr -d ' ')" = 1 ] || fail "fetch-jar.sh left files next to the jar"
: > "$FAKE_CURL_LOG"
PATH="$WORK/jbin:$PATH" "$ROOT/network/canton/fetch-jar.sh" "$WORK/jar1" "$tsha" "$jsha" >/dev/null || fail "fetch-jar.sh failed on a jar that is already there"
[ ! -s "$FAKE_CURL_LOG" ] || fail "fetch-jar.sh downloaded again although the jar was there and matched"
out=$(PATH="$WORK/jbin:$PATH" "$ROOT/network/canton/fetch-jar.sh" "$WORK/jar2" "$(printf '0%.0s' $(seq 64))" "$jsha" 2>&1) && fail "fetch-jar.sh accepted a changed tarball"
grep -q 'CANTON_TARBALL_SHA256' <<<"$out" || fail "fetch-jar.sh: no clear error for a changed tarball ($out)"
[ ! -e "$WORK/jar2/canton-open-source-$CANTON_VERSION.jar" ] || fail "fetch-jar.sh kept a jar from a changed tarball"
out=$(PATH="$WORK/jbin:$PATH" "$ROOT/network/canton/fetch-jar.sh" "$WORK/jar3" "$tsha" "$(printf '1%.0s' $(seq 64))" 2>&1) && fail "fetch-jar.sh accepted a changed jar"
grep -q 'CANTON_JAR_SHA256' <<<"$out" || fail "fetch-jar.sh: no clear error for a changed jar ($out)"
[ ! -e "$WORK/jar3/canton-open-source-$CANTON_VERSION.jar" ] || fail "fetch-jar.sh kept a changed jar"
: > "$FAKE_CURL_LOG"
out=$(PATH="$WORK/jbin:$PATH" "$ROOT/network/canton/fetch-jar.sh" "$WORK/jar4" "not-a-sha" "$jsha" 2>&1) && fail "fetch-jar.sh accepted a malformed pin"
grep -q 'missing or malformed' <<<"$out" || fail "fetch-jar.sh: no clear error for a malformed pin ($out)"
[ ! -s "$FAKE_CURL_LOG" ] || fail "fetch-jar.sh downloaded before it checked its pins"
# A wrong jar already at the target path (a restart) is replaced by the pinned one, not kept.
mkdir -p "$WORK/jar5"; printf 'not the pinned jar' > "$WORK/jar5/canton-open-source-$CANTON_VERSION.jar"
: > "$FAKE_CURL_LOG"
got=$(PATH="$WORK/jbin:$PATH" "$ROOT/network/canton/fetch-jar.sh" "$WORK/jar5" "$tsha" "$jsha") || fail "fetch-jar.sh failed with a wrong jar at the target path"
[ "$(sha "$got")" = "$jsha" ] || fail "fetch-jar.sh kept a jar that is not the pinned one"
grep -q "$CANTON_TARBALL_URL" "$FAKE_CURL_LOG" || fail "fetch-jar.sh did not download again for a wrong jar at the target path"
grep -q -- '--retry' "$ROOT/network/canton/fetch-jar.sh" || fail "fetch-jar.sh does not retry its download"
grep -q 'fetch-jar.sh' "$ROOT/network/canton/fetch.sh" || fail "fetch.sh does not run fetch-jar.sh"

# --- dar-id.sh, on a DAR with a wrapped manifest as damlc writes it
ID=$(printf '6769d912%.0s' $(seq 8))
python3 - "$WORK/t.dar" "$ID" <<'PY'
import sys, zipfile
path, i = sys.argv[1:3]
d = f"canton-zk-evm-0.1.0-{i}"
main = f"{d}/{d}.dalf"
dalfs = f"{main}, {d}/daml-prim-{'3' * 64}.dalf"
def wrap(line):   # a manifest line is at most 72 bytes; a continuation starts with one space
    out, first = [], True
    while len(line) > 70:
        out.append(line[:70] if first else " " + line[:69]); line = line[70:] if first else line[69:]; first = False
    out.append(line if first else " " + line)
    return "\r\n".join(out)
m = "\r\n".join(["Manifest-Version: 1.0", "Created-By: damlc", "Name: canton-zk-evm-0.1.0", wrap("Main-Dalf: " + main), wrap("Dalfs: " + dalfs), "Format: daml-lf", ""]) + "\r\n"
with zipfile.ZipFile(path, "w") as z:
    z.writestr("META-INF/MANIFEST.MF", m)
    z.writestr(main, b"x")
PY
out=$("$ROOT/network/canton/dar-id.sh" "$WORK/t.dar")
[ "$(sed -n 's/^dar_sha256=//p' <<<"$out")" = "$(sha "$WORK/t.dar")" ] || fail "dar-id.sh: wrong dar_sha256"
[ "$(sed -n 's/^package_id=//p' <<<"$out")" = "$ID" ] || fail "dar-id.sh: wrong package_id ($out)"
"$ROOT/network/canton/dar-id.sh" "$WORK/missing.dar" >/dev/null 2>&1 && fail "dar-id.sh accepted a missing file"
echo notadar > "$WORK/bad.dar"
out=$("$ROOT/network/canton/dar-id.sh" "$WORK/bad.dar" 2>&1) && fail "dar-id.sh accepted a file that is not a DAR"
grep -q 'is not a DAR' <<<"$out" || fail "dar-id.sh: no clear error for a file that is not a DAR ($out)"
python3 -c 'import sys, zipfile; z = zipfile.ZipFile(sys.argv[1], "w"); z.writestr("x.txt", "x"); z.close()' "$WORK/nomanifest.dar"
out=$("$ROOT/network/canton/dar-id.sh" "$WORK/nomanifest.dar" 2>&1) && fail "dar-id.sh accepted a zip with no manifest"
grep -q 'is not a DAR' <<<"$out" || fail "dar-id.sh: no clear error for a zip with no manifest ($out)"
python3 -c 'import sys, zipfile; z = zipfile.ZipFile(sys.argv[1], "w"); z.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\r\nMain-Dalf: a/b-123.dalf\r\n"); z.close()' "$WORK/noid.dar"
out=$("$ROOT/network/canton/dar-id.sh" "$WORK/noid.dar" 2>&1) && fail "dar-id.sh accepted a manifest whose main dalf has no package id"
grep -q 'no main package id' <<<"$out" || fail "dar-id.sh: no clear error for a main dalf with no package id ($out)"
# It must not need unzip: with an unzip that always fails first on the path, the id is the same.
mkdir "$WORK/nounzip"; printf '#!/bin/sh\necho unzip was run >&2\nexit 99\n' > "$WORK/nounzip/unzip"; chmod +x "$WORK/nounzip/unzip"
out=$(PATH="$WORK/nounzip:$PATH" "$ROOT/network/canton/dar-id.sh" "$WORK/t.dar" 2>&1) || fail "dar-id.sh needs unzip ($out)"
[ "$(sed -n 's/^package_id=//p' <<<"$out")" = "$ID" ] || fail "dar-id.sh gave another id with no working unzip"

# --- check-package.sh, against a curl that serves a fixed package list as GET /v2/packages does
mkdir "$WORK/pkgbin"
cat > "$WORK/pkgbin/curl" <<'FAKE'
#!/usr/bin/env bash
echo "$*" >> "$FAKE_CURL_LOG"
[ -f "$FAKE_PACKAGES" ] || exit 22
cat "$FAKE_PACKAGES"
FAKE
chmod +x "$WORK/pkgbin/curl"
OTHER_ID=$(printf 'ab%.0s' $(seq 32))
export FAKE_PACKAGES=$WORK/packages.json FAKE_CURL_LOG=$WORK/pkg-curl.log
: > "$FAKE_CURL_LOG"
printf '{"packageIds":["%s","%s"]}' "$OTHER_ID" "$ID" > "$FAKE_PACKAGES"
PATH="$WORK/pkgbin:$PATH" "$ROOT/network/canton/check-package.sh" "$ID" "http://127.0.0.1:7575" >/dev/null || fail "check-package.sh refused a package the participant lists"
grep -q 'http://127.0.0.1:7575/v2/packages' "$FAKE_CURL_LOG" || fail "check-package.sh did not ask GET /v2/packages on the given ledger URL"
printf '{"packageIds":["%s"]}' "$OTHER_ID" > "$FAKE_PACKAGES"
out=$(PATH="$WORK/pkgbin:$PATH" "$ROOT/network/canton/check-package.sh" "$ID" 2>&1) && fail "check-package.sh accepted a package the participant does not list"
grep -q "$ID" <<<"$out" || fail "the refusal does not name the package id"
printf '{"packageIds":["%s"]}' "${ID}00" > "$FAKE_PACKAGES"
PATH="$WORK/pkgbin:$PATH" "$ROOT/network/canton/check-package.sh" "$ID" >/dev/null 2>&1 && fail "check-package.sh matched a longer id (it must match the whole id)"
printf '{"packageIds":[]}' > "$FAKE_PACKAGES"
PATH="$WORK/pkgbin:$PATH" "$ROOT/network/canton/check-package.sh" "$ID" >/dev/null 2>&1 && fail "check-package.sh accepted an empty package list"
printf 'not json' > "$FAKE_PACKAGES"
PATH="$WORK/pkgbin:$PATH" "$ROOT/network/canton/check-package.sh" "$ID" >/dev/null 2>&1 && fail "check-package.sh accepted an answer that is not a package list"
rm "$FAKE_PACKAGES"
out=$(PATH="$WORK/pkgbin:$PATH" "$ROOT/network/canton/check-package.sh" "$ID" 2>&1) && fail "check-package.sh accepted a Ledger API that did not answer"
grep -q 'did not answer' <<<"$out" || fail "check-package.sh: no clear error when the Ledger API does not answer ($out)"
printf '{"packageIds":["%s"]}' "$ID" > "$FAKE_PACKAGES"
PATH="$WORK/pkgbin:$PATH" "$ROOT/network/canton/check-package.sh" "not-an-id" >/dev/null 2>&1 && fail "check-package.sh accepted a malformed package id"
# With a token file, against the real curl: the server answers only to its bearer token (the admin's by default, CZE_PACKAGE_TOKEN_FILE when given).
printf 'tok-admin-1\n' > "$WORK/tok-admin"; printf 'tok-builder-2\n' > "$WORK/tok-builder"; chmod 600 "$WORK/tok-admin" "$WORK/tok-builder"
cat > "$WORK/auth_server.py" <<'PY'
import http.server, json, sys
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        ok = self.headers.get("authorization") in ("Bearer tok-admin-1", "Bearer tok-builder-2")
        self.send_response(200 if ok else 401); self.end_headers()
        self.wfile.write(json.dumps({"packageIds": [sys.argv[2]]}).encode() if ok else b"{}")
s = http.server.HTTPServer(("127.0.0.1", int(sys.argv[1])), H)
print("up", flush=True); s.serve_forever()
PY
python3 "$WORK/auth_server.py" 17582 "$ID" > "$WORK/auth_server.log" & AUTH_PID=$!
for _ in $(seq 1 30); do grep -q up "$WORK/auth_server.log" && break; sleep 0.2; done
CZE_TOKEN_FILE_ADMIN=$WORK/tok-admin "$ROOT/network/canton/check-package.sh" "$ID" http://127.0.0.1:17582 >/dev/null 2>&1 || { kill $AUTH_PID; fail "check-package.sh did not send the admin token"; }
CZE_PACKAGE_TOKEN_FILE=$WORK/tok-builder CZE_TOKEN_FILE_ADMIN=$WORK/no-such-file "$ROOT/network/canton/check-package.sh" "$ID" http://127.0.0.1:17582 >/dev/null 2>&1 || { kill $AUTH_PID; fail "check-package.sh did not use CZE_PACKAGE_TOKEN_FILE"; }
"$ROOT/network/canton/check-package.sh" "$ID" http://127.0.0.1:17582 >/dev/null 2>&1 && { kill $AUTH_PID; fail "check-package.sh got an answer without a token"; }
out=$(CZE_PACKAGE_TOKEN_FILE=$WORK/tok-builder "$ROOT/network/canton/check-package.sh" "$ID" http://127.0.0.1:17582 2>&1); kill $AUTH_PID
! grep -q 'tok-builder' <<<"$out" || fail "check-package.sh printed a token"

# --- check-program-vk.sh
REC=$(printf 'e7%.0s' $(seq 32)); OTHER=$(printf '69%.0s' $(seq 32))
printf 'zisk=1\nprogramVK=0x%s\nrootC=0xaa\n' "$REC" > "$WORK/session.txt"
export CZE_SESSION_FILE=$WORK/session.txt
"$ROOT/network/check-program-vk.sh" "0x$REC" >/dev/null || fail "check-program-vk.sh refused the recorded key"
out=$("$ROOT/network/check-program-vk.sh" "0x$OTHER" 2>&1) && fail "check-program-vk.sh accepted another key"
grep -q "$OTHER" <<<"$out" || fail "the refusal does not show the built key"
grep -q "$REC" <<<"$out" || fail "the refusal does not show the recorded key"
"$ROOT/network/check-program-vk.sh" "" >/dev/null 2>&1 && fail "check-program-vk.sh accepted an empty key"
printf 'zisk=1\n' > "$WORK/session.txt"
"$ROOT/network/check-program-vk.sh" "0x$REC" >/dev/null 2>&1 && fail "check-program-vk.sh accepted a session file with no recorded key"
# --- make-state.sh puts the gateway into each run's genesis, and into nothing else
# shellcheck disable=SC1091
GATEWAY_ADDRESS=$(. "$ROOT/PINS"; echo "$GATEWAY_ADDRESS")
CODE=0x$(cat "$ROOT/gateway/Gateway.bin-runtime")
gw() { jq -c --arg a "$GATEWAY_ADDRESS" '.alloc[$a]' "$1"; }
# The plain genesis: the gateway is added, with nonce 1 and no storage, and nothing else changes.
CZE_STATE_DIR=$WORK/g1 "$ROOT/network/make-state.sh"
[ "$(jq -c --arg a "$GATEWAY_ADDRESS" '.alloc[$a] | {code, nonce, balance, storage: (.storage // null)}' "$WORK/g1/genesis.json")" \
  = "$(jq -nc --arg c "$CODE" '{code: $c, nonce: "0x1", balance: "0x0", storage: null}')" ] \
  || fail "make-state.sh did not put the gateway's runtime code, nonce 1, no balance and no storage at GATEWAY_ADDRESS: $(gw "$WORK/g1/genesis.json" | cut -c1-120)"
[ "$(jq -S --arg a "$GATEWAY_ADDRESS" 'del(.alloc[$a])' "$WORK/g1/genesis.json")" = "$(jq -S . "$ROOT/network/genesis.json")" ] \
  || fail "make-state.sh changed more than the gateway's account"
[ "$(gw "$ROOT/network/genesis.json")" = null ] || fail "network/genesis.json holds the gateway"
# A named genesis (the demo's funded one) gets the gateway too, and keeps its own accounts.
jq '.alloc["0x00000000000000000000000000000000000000aa"] = {"balance": "0x1"}' "$ROOT/network/genesis.json" > "$WORK/funded.json"
CZE_STATE_DIR=$WORK/g2 CZE_GENESIS_FILE=$WORK/funded.json "$ROOT/network/make-state.sh"
[ "$(gw "$WORK/g2/genesis.json")" = "$(gw "$WORK/g1/genesis.json")" ] || fail "a named genesis did not get the same gateway account"
[ "$(jq -c '.alloc["0x00000000000000000000000000000000000000aa"]' "$WORK/g2/genesis.json")" = '{"balance":"0x1"}' ] || fail "make-state.sh lost the named genesis's own account"
# Running it again on the same state folder gives the same genesis.
CZE_STATE_DIR=$WORK/g2 CZE_GENESIS_FILE=$WORK/funded.json "$ROOT/network/make-state.sh"
[ "$(jq -S . "$WORK/g2/genesis.json")" = "$(jq -S --arg a "$GATEWAY_ADDRESS" --argjson g "$(gw "$WORK/g1/genesis.json")" '.alloc[$a] = $g' "$WORK/funded.json")" ] || fail "a second make-state.sh run changed the genesis"
# A genesis that already holds something else at that address is refused, and nothing is written.
jq --arg a "$GATEWAY_ADDRESS" '.alloc[$a] = {"balance": "0x0", "code": "0x00", "nonce": "0x1"}' "$ROOT/network/genesis.json" > "$WORK/other-code.json"
CZE_STATE_DIR=$WORK/g3 CZE_GENESIS_FILE=$WORK/other-code.json "$ROOT/network/make-state.sh" >/dev/null 2>&1 && fail "make-state.sh accepted a genesis with other code at the gateway's address"
[ ! -e "$WORK/g3/genesis.json" ] || fail "make-state.sh wrote a genesis it had refused"
jq --arg a "$GATEWAY_ADDRESS" '.alloc[$a] = {"balance": "0x5"}' "$ROOT/network/genesis.json" > "$WORK/funded-gw.json"
CZE_STATE_DIR=$WORK/g4 CZE_GENESIS_FILE=$WORK/funded-gw.json "$ROOT/network/make-state.sh" >/dev/null 2>&1 && fail "make-state.sh accepted a genesis that funds the gateway's address"
# The same address written with capital letters, or without the 0x, is still that address and is refused.
for key in "0x$(tr a-f A-F <<<"${GATEWAY_ADDRESS#0x}")" "${GATEWAY_ADDRESS#0x}"; do
  jq --arg k "$key" '.alloc[$k] = {"balance": "0x5"}' "$ROOT/network/genesis.json" > "$WORK/spelled.json"
  rm -rf "$WORK/g4b"
  CZE_STATE_DIR=$WORK/g4b CZE_GENESIS_FILE=$WORK/spelled.json "$ROOT/network/make-state.sh" >/dev/null 2>&1 && fail "make-state.sh accepted a genesis that holds the gateway's address spelled $key"
  [ ! -e "$WORK/g4b/genesis.json" ] || fail "make-state.sh wrote a genesis it had refused ($key)"
done
# A chain's own copy is make-state's output (the plain copy P), with the ML-DSA settings (four.json), after the release also the release's fields (rel.json) and after release 2 also its two (rel2.json): each is accepted and comes out as it went in.
P=$WORK/g1/genesis.json
FIELDS=$ROOT/network/mldsa-fields.py
cp "$P" "$WORK/four.json"
"$FIELDS" add "$WORK/four.json" --time 100 --base44 112000 --base65 150000 --per-word 6 >/dev/null
cp "$WORK/four.json" "$WORK/rel.json"
"$FIELDS" release-add "$WORK/rel.json" --time 1793188800 >/dev/null
cp "$WORK/rel.json" "$WORK/rel2.json"
"$FIELDS" release2-add "$WORK/rel2.json" --time 1793188900 >/dev/null
for copy in rel2.json rel.json four.json g1/genesis.json; do
  rm -rf "$WORK/g6"
  CZE_STATE_DIR=$WORK/g6 CZE_GENESIS_FILE=$WORK/$copy "$ROOT/network/make-state.sh" || fail "make-state.sh refused the chain's own genesis $copy"
  [ "$(jq -S . "$WORK/g6/genesis.json")" = "$(jq -S . "$WORK/$copy")" ] || fail "make-state.sh changed the chain's own genesis $copy"
done
# Nothing else is accepted: another key or value in config, a changed or missing part of the release, a bad value in the first four keys, another gateway account.
refused() {   # name, a jq filter that makes the refused genesis from the one given as $3 (rel2.json, rel.json, four.json or g1/genesis.json)
  jq --arg a "$GATEWAY_ADDRESS" --argjson g "$(gw "$P")" "$2" "$WORK/$3" > "$WORK/refused.json"
  rm -rf "$WORK/g7"
  CZE_STATE_DIR=$WORK/g7 CZE_GENESIS_FILE=$WORK/refused.json "$ROOT/network/make-state.sh" >/dev/null 2>&1 && fail "make-state.sh accepted a chain genesis with $1"
  [ ! -e "$WORK/g7/genesis.json" ] || fail "make-state.sh wrote a genesis it had refused ($1)"
}
refused "another key in config" '.config.fooTime = 1' rel.json
refused "a changed price in ostiaFrames" '.config.ostiaFrames[0].mldsa65Gas += 1' rel.json
refused "ostiaFrames missing" 'del(.config.ostiaFrames)' rel.json
refused "another osakaTime" '.config.osakaTime = 1793188800' rel.json
# shellcheck disable=SC2016
refused "the gateway's address also spelled with capitals and funded" '.alloc["0x" + ($a[2:] | ascii_upcase)] = {"balance": "0x5"}' rel.json
# shellcheck disable=SC2016
refused "a funded gateway" '.alloc[$a].balance = "0x1"' rel.json
# shellcheck disable=SC2016
refused "storage at the gateway" '.alloc[$a].storage = {"0x00": "0x01"}' rel.json
# shellcheck disable=SC2016
refused "the gateway's exact account under its address in capitals, and nothing at the lowercase key" '.alloc |= (del(.[$a]) | .["0x" + ($a[2:] | ascii_upcase)] = $g)' rel.json
# shellcheck disable=SC2016
refused "the gateway's exact account under its address without the 0x, and nothing at the lowercase key" '.alloc |= (del(.[$a]) | .[$a[2:]] = $g)' rel.json
refused "ostiaSlhDsa without the rev-2 entry" 'del(.config.ostiaFrames[1])' rel2.json
refused "the rev-2 entry without ostiaSlhDsa" 'del(.config.ostiaSlhDsa)' rel2.json
refused "a changed base128s" '.config.ostiaSlhDsa.base128s += 1' rel2.json
refused "a bad value in the first four keys of ostiaMlDsa" '.config.ostiaMlDsa.base44 = -1' four.json
refused "the first four keys of ostiaMlDsa and ostiaFrames without the rest of the release" '.config.ostiaFrames = [{rev: 1, time: 1793188800, mldsa65Gas: 37700, mldsa87Gas: 57300}]' four.json
# --- network/external/sidecar.sh: the keys and the ZisK release come from the record it is given (restart.sh gives it the chain's own guest.txt)
T=$WORK/sc; mkdir -p "$T/network/external" "$T/sidecar/target/release" "$T/fbin"
cp "$ROOT/network/external/sidecar.sh" "$T/network/external/"; cp "$ROOT/network/sidecar-keys.sh" "$T/network/"; cp "$ROOT/PINS" "$T/"
# shellcheck disable=SC2016
printf '#!/usr/bin/env bash\necho "$*" > "$FAKE_SC_ARGS"\nexec -a "zk-sidecar $*" sleep 30\n' > "$T/sidecar/target/release/zk-sidecar"
printf '#!/usr/bin/env bash\nexit 0\n' > "$T/fbin/cargo"; printf '#!/usr/bin/env bash\nexit 0\n' > "$T/fbin/curl"
# The stand-in's argument list ends with the "30" of its sleep, which a real sidecar's does not: the ps seen by the script drops it.
printf '#!/usr/bin/env bash\n/bin/ps "$@" | sed '"'"'s/ 30$//'"'"'\n' > "$T/fbin/ps"
chmod +x "$T/sidecar/target/release/zk-sidecar" "$T/fbin/cargo" "$T/fbin/curl" "$T/fbin/ps"
K1=$(printf '0a%.0s' $(seq 32)); R1=$(printf '6b%.0s' $(seq 32)); K2=$(printf 'db%.0s' $(seq 32)); R2=$(printf 'c3%.0s' $(seq 32))
export FAKE_SC_ARGS=$T/args CZE_STATE_DIR=$T/state
side() { PATH="$T/fbin:$PATH" "$T/network/external/sidecar.sh" "$@"; }
runs() { # record text, expected program key, expected release
  printf '%s' "$1" > "$T/rec.txt"; rm -f "$FAKE_SC_ARGS"; mkdir -p "$CZE_STATE_DIR/net"
  CZE_SESSION_FILE=$T/rec.txt side start 127.0.0.1:18085 >/dev/null || fail "sidecar.sh refused the record: $1"
  for _ in $(seq 1 20); do [ -s "$FAKE_SC_ARGS" ] && break; sleep 0.1; done
  grep -q -- "--program-vk $2 " "$FAKE_SC_ARGS" || fail "sidecar.sh did not pin the record's program key ($2): $(cat "$FAKE_SC_ARGS")"
  grep -q -- "--zisk-release $3 --listen" "$FAKE_SC_ARGS" || fail "sidecar.sh did not start the sidecar for release $3: $(cat "$FAKE_SC_ARGS")"
  side stop 127.0.0.1:18085 >/dev/null
}
trap 'side stop 127.0.0.1:18085 >/dev/null 2>&1; rm -rf "$WORK"' EXIT
# A record with no release is refused (none is assumed); a release goes through with ZisK's -alpha removed.
printf 'programVK=0x%s\nrootC=0x%s\n' "$K2" "$R2" > "$T/rec.txt"; mkdir -p "$CZE_STATE_DIR/net"
CZE_SESSION_FILE=$T/rec.txt side start 127.0.0.1:18085 >/dev/null 2>&1 && fail "sidecar.sh started a sidecar for a record with no zisk= line"
side stop 127.0.0.1:18085 >/dev/null 2>&1 || true
runs "programVK=0x$K2
rootC=0x$R2
zisk=1.3.1
" "$K2" 1.3.1
runs "programVK=0x$K1
rootC=0x$R1
zisk=1.3.2-alpha
" "$K1" 1.3.2
# Any other release is passed on as it is, so that the sidecar refuses it; it is not turned into 1.3.1.
runs "programVK=0x$K1
rootC=0x$R1
zisk=1.3.3-alpha
" "$K1" 1.3.3
runs "programVK=0x$K1
rootC=0x$R1
zisk=1.3.2x
" "$K1" 1.3.2x
# The kind in zisk= and the key= lines (the switch to the STARK proof): a STARK record starts one --key of its own kind with no range, a record with key= lines starts those lines and nothing else.
B1=$(sed -n 's/^GUEST_PROGRAM_VK_BLAKE3=0x//p' "$ROOT/PINS"); B2=$(sed -n 's/^BLAKE3_ROOT_C=0x//p' "$ROOT/PINS")
P1=$(sed -n 's/^GUEST_PROGRAM_VK=0x//p' "$ROOT/PINS"); P2=$(sed -n 's/^GUEST_ROOT_C=0x//p' "$ROOT/PINS")
FOLD=$(printf 'ab%.0s' $(seq 32))
args_of() { # record text -> the sidecar's whole command line, or fails
  printf '%s' "$1" > "$T/rec.txt"; rm -f "$FAKE_SC_ARGS"; mkdir -p "$CZE_STATE_DIR/net"
  CZE_SESSION_FILE=$T/rec.txt side start 127.0.0.1:18085 >/dev/null 2>&1 || return 1
  for _ in $(seq 1 20); do [ -s "$FAKE_SC_ARGS" ] && break; sleep 0.1; done
  cat "$FAKE_SC_ARGS"; side stop 127.0.0.1:18085 >/dev/null
}
refuses() { # what, record text
  rm -f "$FAKE_SC_ARGS"; side stop 127.0.0.1:18085 >/dev/null 2>&1 || true
  if args_of "$2" >/dev/null; then side stop 127.0.0.1:18085 >/dev/null 2>&1 || true; fail "sidecar.sh accepted $1"; fi
  [ ! -s "$FAKE_SC_ARGS" ] || fail "sidecar.sh started a sidecar for $1"
}
expect_args() { # what, record text, expected command line
  got=$(args_of "$2") || fail "sidecar.sh refused $1"
  [ "$got" = "$3" ] || fail "$1: got '$got', want '$3'"
}
L=127.0.0.1:18085
# The proof settings come from the shell (network/sidecar-keys.sh): a sidecar that checks STARK or fold proofs is started with its store, its put listener (the PATH of the
# token file, never the token) and its source, after --listen. The token below is a stand-in that no command line may carry.
TOK=$T/put-token; printf 'stand-in-token-never-on-a-command-line\n' > "$TOK"
PS_VARS="CZE_PROOF_STORE CZE_PROOF_STORE_CAP CZE_PROOF_PUT_LISTEN CZE_PROOF_PUT_TOKEN_FILE CZE_PROOF_SERVE CZE_PROOF_PUT_RATE CZE_PROOF_FETCH_BUDGET_MS CZE_PROOF_RETENTION CZE_PROOF_SOURCES"
# shellcheck disable=SC2086
proofs_off() { unset $PS_VARS; }
proofs_on() {
  proofs_off
  export CZE_PROOF_STORE=$T/proofs CZE_PROOF_STORE_CAP=1073741824 CZE_PROOF_PUT_LISTEN=127.0.0.1:18095 CZE_PROOF_PUT_TOKEN_FILE=$TOK CZE_PROOF_SOURCES='https://archive.example/leaf/{sha2}/{sha}'
}
PA="--proof-store $T/proofs --proof-store-cap 1073741824 --proof-put-listen 127.0.0.1:18095 --proof-put-token-file $TOK --proof-source https://archive.example/leaf/{sha2}/{sha}"
proofs_on
expect_args "a STARK record" "programVK=0x$B1
rootC=0x$B2
zisk=1.4.0-alpha-stark
" "--key $B1:$B2:1.4.0-stark --listen $L $PA"
expect_args "a STARK record without -alpha" "programVK=0x$B1
rootC=0x$B2
zisk=1.4.0-stark
" "--key $B1:$B2:1.4.0-stark --listen $L $PA"
# A PLONK record is what it was: the single-key options, nothing else (no proof setting given: no proof flag).
proofs_off
expect_args "a PLONK record on today's pair" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
" "--program-vk $P1 --root-c $P2 --zisk-release 1.4.0 --listen $L"
proofs_on
# With the settings given it takes them too, after --listen.
expect_args "a PLONK record with proof settings" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
" "--program-vk $P1 --root-c $P2 --zisk-release 1.4.0 --listen $L $PA"
# The switch: the PLONK range up to N and the STARK range from N, each on its own pair, in the record's order.
expect_args "the switch's two ranges" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2:1.4.0@..500
key=$B1:$B2:1.4.0-stark@500..
" "--key $P1:$P2:1.4.0@..500 --key $B1:$B2:1.4.0-stark@500.. --listen $L $PA"
# A fold range is a key= line too.
expect_args "a fold range beside the STARK range" "programVK=0x$B1
rootC=0x$B2
zisk=1.4.0-alpha-stark
key=$B1:$B2:1.4.0-stark@500..
key=$B1:$B2:1.4.0-fold+$FOLD@500..
" "--key $B1:$B2:1.4.0-stark@500.. --key $B1:$B2:1.4.0-fold+$FOLD@500.. --listen $L $PA"
# The keys action prints the same lines, one per line, and starts and builds nothing.
printf 'programVK=0x%s\nrootC=0x%s\nzisk=1.4.0-alpha\nkey=%s:%s:1.4.0@..500\nkey=%s:%s:1.4.0-stark@500..\n' "$P1" "$P2" "$P1" "$P2" "$B1" "$B2" > "$T/rec.txt"
rm -f "$FAKE_SC_ARGS"
[ "$(CZE_SESSION_FILE=$T/rec.txt side keys)" = "--key
$P1:$P2:1.4.0@..500
--key
$B1:$B2:1.4.0-stark@500.." ] || fail "sidecar.sh keys did not print the record's key arguments"
[ ! -e "$FAKE_SC_ARGS" ] || fail "sidecar.sh keys started a sidecar"
# A STARK range on the PLONK pair or a PLONK range on the Blake3 pair is refused (it would stall at N), as is a text that is not a key line.
refuses "a STARK record on the PLONK pair" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha-stark
"
refuses "a STARK record whose root is the PLONK root" "programVK=0x$B1
rootC=0x$P2
zisk=1.4.0-alpha-stark
"
refuses "a STARK key= line on the PLONK pair" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2:1.4.0@..500
key=$P1:$P2:1.4.0-stark@500..
"
refuses "a fold key= line on the PLONK pair" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2:1.4.0-fold+$FOLD@500..
"
refuses "a PLONK key= line on the Blake3 pair" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$B1:$B2:1.4.0@..500
key=$B1:$B2:1.4.0-stark@500..
"
# Each half of the guard on each side: the program key alone or the root alone of the other family's pair is enough to refuse.
refuses "a PLONK key= line with the Blake3 root" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$B2:1.4.0@..500
key=$B1:$B2:1.4.0-stark@500..
"
refuses "a PLONK key= line with the Blake3 program key" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$B1:$P2:1.4.0@..500
key=$B1:$B2:1.4.0-stark@500..
"
refuses "a STARK key= line with the PLONK root" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2:1.4.0@..500
key=$B1:$P2:1.4.0-stark@500..
"
refuses "a STARK key= line with the PLONK program key" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2:1.4.0@..500
key=$P1:$B2:1.4.0-stark@500..
"
# A chain built from another genesis has its own program keys (the roots are the same for every guest): its two ranges are accepted, though neither program key is one of PINS.
CK=$(printf 'c1%.0s' $(seq 32)); CB=$(printf 'd2%.0s' $(seq 32))
expect_args "the switch's two ranges of a chain with its own guest" "programVK=0x$CK
rootC=0x$P2
zisk=1.4.0-alpha
key=$CK:$P2:1.4.0@..500
key=$CB:$B2:1.4.0-stark@500..
" "--key $CK:$P2:1.4.0@..500 --key $CB:$B2:1.4.0-stark@500.. --listen $L $PA"
# On a chain with its own guest the PINS values are not its keys: the guard also compares with the record's own programVK= (a PLONK record's program key on a STARK or fold line, a STARK record's on a PLONK line).
proofs_on
refuses "a STARK key= line that carries the record's own PLONK program key" "programVK=0x$CK
rootC=0x$P2
zisk=1.4.0-alpha
key=$CK:$P2:1.4.0@..500
key=$CK:$B2:1.4.0-stark@500..
"
refuses "a fold key= line that carries the record's own PLONK program key" "programVK=0x$CK
rootC=0x$P2
zisk=1.4.0-alpha
key=$CK:$P2:1.4.0@..500
key=$CK:$B2:1.4.0-fold+$FOLD@500..
"
refuses "a PLONK key= line that carries the record's own STARK program key" "programVK=0x$CB
rootC=0x$B2
zisk=1.4.0-alpha-stark
key=$CB:$P2:1.4.0@..500
key=$CB:$B2:1.4.0-stark@500..
"
proofs_off
refuses "a fold kind in zisk=" "programVK=0x$B1
rootC=0x$B2
zisk=1.4.0-fold+$FOLD
"
refuses "a key= line with a 0x" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=0x$P1:$P2:1.4.0@..500
"
refuses "a key= line with a range that is not from..until" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2:1.4.0@500
"
refuses "a key= line that is cut short" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2
"
refuses "a STARK record with no release" "programVK=0x$B1
rootC=0x$B2
zisk=-stark
"
# The proof settings: every one reaches the command line, in the sidecar's own flags, and the token file is a path.
proofs_on
export CZE_PROOF_SERVE=1 CZE_PROOF_PUT_RATE=30 CZE_PROOF_FETCH_BUDGET_MS=2500 CZE_PROOF_RETENTION=24h
export CZE_PROOF_SOURCES='https://archive.example/leaf/{sha2}/{sha} https://mirror.example/leaf/{sha2}/{sha}'
STARK_REC="programVK=0x$B1
rootC=0x$B2
zisk=1.4.0-alpha-stark
"
expect_args "a STARK record with every proof setting" "$STARK_REC" "--key $B1:$B2:1.4.0-stark --listen $L --proof-store $T/proofs --proof-store-cap 1073741824 --proof-put-listen 127.0.0.1:18095 --proof-put-token-file $TOK --serve-proofs --proof-put-rate-per-minute 30 --proof-source https://archive.example/leaf/{sha2}/{sha} --proof-source https://mirror.example/leaf/{sha2}/{sha} --proof-fetch-budget-ms 2500 --proof-retention-after-checkpoint 24h"
! args_of "$STARK_REC" | grep -q stand-in-token || fail "sidecar.sh put the token's contents on the command line"
# A store with a put listener and no source, and a store with a source and no put listener, are each enough.
proofs_on; unset CZE_PROOF_SOURCES
expect_args "a STARK record with a put listener and no source" "$STARK_REC" "--key $B1:$B2:1.4.0-stark --listen $L --proof-store $T/proofs --proof-store-cap 1073741824 --proof-put-listen 127.0.0.1:18095 --proof-put-token-file $TOK"
proofs_on; unset CZE_PROOF_PUT_LISTEN CZE_PROOF_PUT_TOKEN_FILE
expect_args "a STARK record with a source and no put listener" "$STARK_REC" "--key $B1:$B2:1.4.0-stark --listen $L --proof-store $T/proofs --proof-store-cap 1073741824 --proof-source https://archive.example/leaf/{sha2}/{sha}"
# A record with a STARK or fold key and no store, or no put listener and no source, is refused: the sidecar would have no source of proofs and refuse every block from N.
proofs_off
refuses "a STARK record with no proof settings" "$STARK_REC"
refuses "a STARK key= line (the switch's two ranges) with no proof settings" "programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
key=$P1:$P2:1.4.0@..500
key=$B1:$B2:1.4.0-stark@500..
"
refuses "a fold key= line with no proof settings" "programVK=0x$B1
rootC=0x$B2
zisk=1.4.0-alpha-stark
key=$B1:$B2:1.4.0-fold+$FOLD@500..
"
export CZE_PROOF_SOURCES='https://archive.example/leaf/{sha2}/{sha}'
refuses "a STARK record with a source and no store" "$STARK_REC"
proofs_on; unset CZE_PROOF_PUT_LISTEN CZE_PROOF_PUT_TOKEN_FILE CZE_PROOF_SOURCES
refuses "a STARK record with a store and neither a put listener nor a source" "$STARK_REC"
# A setting that is not complete or not well formed is refused for a PLONK record too.
PLONK_REC="programVK=0x$P1
rootC=0x$P2
zisk=1.4.0-alpha
"
for bad in "CZE_PROOF_STORE_CAP=" "CZE_PROOF_STORE_CAP=lots" "CZE_PROOF_PUT_TOKEN_FILE=" "CZE_PROOF_PUT_TOKEN_FILE=$T/no-such-token" "CZE_PROOF_PUT_TOKEN_FILE=stand-in-token-never-on-a-command-line" \
  "CZE_PROOF_PUT_LISTEN=nowhere" "CZE_PROOF_SERVE=yes" "CZE_PROOF_PUT_RATE=fast" "CZE_PROOF_FETCH_BUDGET_MS=soon" "CZE_PROOF_RETENTION=forever" "CZE_PROOF_SOURCES=http://archive.example/{sha}"; do
  proofs_on; export "${bad?}"
  [ "${bad#*=}" != "" ] || unset "${bad%%=*}"
  refuses "a PLONK record with $bad" "$PLONK_REC"
done
proofs_off; export CZE_PROOF_STORE=$T/proofs
refuses "a PLONK record with a store and no cap" "$PLONK_REC"
proofs_off; export CZE_PROOF_PUT_LISTEN=127.0.0.1:18095 CZE_PROOF_PUT_TOKEN_FILE=$TOK
refuses "a PLONK record with a put listener and no store" "$PLONK_REC"
proofs_off; export CZE_PROOF_STORE=$T/proofs CZE_PROOF_STORE_CAP=1073741824 CZE_PROOF_SERVE=1 CZE_PROOF_SOURCES='https://archive.example/leaf/{sha2}/{sha}'
refuses "serve-proofs with no put listener" "$STARK_REC"
# The keys action needs no proof settings and prints the key arguments only.
proofs_off
printf '%s' "$STARK_REC" > "$T/rec.txt"
[ "$(CZE_SESSION_FILE=$T/rec.txt side keys)" = "--key
$B1:$B2:1.4.0-stark" ] || fail "sidecar.sh keys needed the proof settings or printed more than the keys"
# A sidecar that runs already is the same one only with the same proof settings: the settings are part of the comparison.
proofs_on
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null || fail "sidecar.sh did not start a STARK sidecar with its proof settings"
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 || fail "sidecar.sh took the same keys and proof settings on the same address for another sidecar"
CZE_PROOF_STORE_CAP=2147483648 CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 && fail "sidecar.sh took a sidecar with another store cap for this one"
CZE_PROOF_SOURCES='https://other.example/leaf/{sha2}/{sha}' CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 && fail "sidecar.sh took a sidecar with another source for this one"
( unset CZE_PROOF_SOURCES; CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 ) && fail "sidecar.sh took a sidecar with fewer proof settings for this one"
side stop $L >/dev/null
# One started on the same keys with no proof flag (a hand start, or an older script) is not the one that the settings describe.
nohup "$T/sidecar/target/release/zk-sidecar" --key "$B1:$B2:1.4.0-stark" --listen $L >/dev/null 2>&1 < /dev/null &
echo $! > "$CZE_STATE_DIR/net/sidecar-18085.pid"
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 && fail "sidecar.sh took a sidecar with no proof flag for one with a store"
side stop $L >/dev/null
# A PLONK sidecar that runs with no proof flag is still the one a PLONK record without settings describes, and is not the one for a record with settings.
proofs_off
printf '%s' "$PLONK_REC" > "$T/rec.txt"
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null || fail "sidecar.sh did not start the PLONK sidecar"
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 || fail "sidecar.sh took the same PLONK sidecar for another one"
proofs_on
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 && fail "sidecar.sh took a PLONK sidecar with no proof flag for one with proof settings"
side stop $L >/dev/null
proofs_off
# A sidecar that runs already on the very same key list is not an error either, and one on another list is.
proofs_on
printf 'programVK=0x%s\nrootC=0x%s\nzisk=1.4.0-alpha\nkey=%s:%s:1.4.0@..500\nkey=%s:%s:1.4.0-stark@500..\n' "$P1" "$P2" "$P1" "$P2" "$B1" "$B2" > "$T/rec.txt"
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null || fail "sidecar.sh did not start the list"
CZE_SESSION_FILE=$T/rec.txt side start $L >/dev/null 2>&1 || fail "sidecar.sh took the same key list on the same address for another sidecar"
printf 'programVK=0x%s\nrootC=0x%s\nzisk=1.4.0-alpha-stark\n' "$B1" "$B2" > "$T/rec2.txt"
CZE_SESSION_FILE=$T/rec2.txt side start $L >/dev/null 2>&1 && fail "sidecar.sh took a sidecar on two ranges for one on a STARK key"
side stop $L >/dev/null
proofs_off
# A sidecar that runs already without the flag is the 1.3.1 one for the same keys and address, not "another one".
printf 'programVK=0x%s\nrootC=0x%s\nzisk=1.3.1\n' "$K2" "$R2" > "$T/rec.txt"
CZE_SESSION_FILE=$T/rec.txt side start 127.0.0.1:18085 >/dev/null
side stop 127.0.0.1:18085 >/dev/null
nohup "$T/sidecar/target/release/zk-sidecar" --program-vk "$K2" --root-c "$R2" --listen 127.0.0.1:18085 >/dev/null 2>&1 < /dev/null &
echo $! > "$CZE_STATE_DIR/net/sidecar-18085.pid"
CZE_SESSION_FILE=$T/rec.txt side start 127.0.0.1:18085 >/dev/null 2>&1 || fail "sidecar.sh calls a 1.3.1 sidecar started without --zisk-release 'not this one'"
printf 'programVK=0x%s\nrootC=0x%s\nzisk=1.3.2-alpha\n' "$K2" "$R2" > "$T/rec.txt"
CZE_SESSION_FILE=$T/rec.txt side start 127.0.0.1:18085 >/dev/null 2>&1 && fail "sidecar.sh took a sidecar without --zisk-release for a 1.3.2 one"
side stop 127.0.0.1:18085 >/dev/null

# Missing runtime code: refused, not skipped.
mkdir -p "$WORK/norepo/network" "$WORK/norepo/gateway"
cp "$ROOT/network/make-state.sh" "$ROOT/network/genesis.json" "$WORK/norepo/network/"; cp "$ROOT/PINS" "$WORK/norepo/"
cp "$ROOT/network/mldsa-fields.py" "$WORK/norepo/network/"
CZE_STATE_DIR=$WORK/g5 "$WORK/norepo/network/make-state.sh" >/dev/null 2>&1 && fail "make-state.sh went on without the gateway's runtime code"
echo "network checks passed"
