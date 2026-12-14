#!/usr/bin/env bash
# Compiles the frame test account's Yul sources and the deploy frame's factory (frames/*.yul) with solc 0.8.28, no optimizer, EVM version cancun, and compares each creation code with test/vectors/frame-account.json.
# It compiles the user account (direct/DirectAccount.yul) the same way and compares its creation code with the `creation` field of test/vectors/direct-account.json.
# `check-frame-account.sh --write` rewrites the first vector file, and sets only the `creation` field of the second (load/mixed/scripts/direct-account.mjs writes the rest). solc comes from $SOLC, the PATH, or the folder forge keeps its compilers in.
set -euo pipefail
cd "$(dirname "$0")"
want=0.8.28
find_solc() {
  if [ -n "${SOLC:-}" ]; then echo "$SOLC"; return; fi
  if command -v solc > /dev/null && solc --version | grep -q "Version: $want+"; then command -v solc; return; fi
  find "$HOME/.svm" -type f -name "solc-$want*" 2> /dev/null | head -n 1
}
solc=$(find_solc)
[ -n "$solc" ] || { echo "FAIL: no solc $want found (set SOLC)" >&2; exit 1; }
"$solc" --version | grep -q "Version: $want+" || { echo "FAIL: $solc is not solc $want" >&2; exit 1; }
vectors=test/vectors/frame-account.json
direct_vectors=test/vectors/direct-account.json
declare -A files=([mldsa65]=FrameAccount65 [mldsa87]=FrameAccount87 [slh128s]=FrameAccountSlh128s [noclaim]=FrameAccountNoClaim [factory]=Create2Factory)
declare -A got
for name in mldsa65 mldsa87 slh128s noclaim factory; do
  got[$name]=0x$("$solc" --strict-assembly --evm-version cancun "frames/${files[$name]}.yul" --bin | sed -n '/^Binary representation:/{n;p;}')
  [[ ${got[$name]} =~ ^0x[0-9a-f]+$ ]] || { echo "FAIL: no code from frames/${files[$name]}.yul" >&2; exit 1; }
done
direct=0x$("$solc" --strict-assembly --evm-version cancun direct/DirectAccount.yul --bin | sed -n '/^Binary representation:/{n;p;}')
[[ $direct =~ ^0x[0-9a-f]+$ ]] || { echo "FAIL: no code from direct/DirectAccount.yul" >&2; exit 1; }
if [ "${1:-}" = "--write" ]; then
  jq -n --arg solc "$want" --arg a "${got[mldsa65]}" --arg b "${got[mldsa87]}" --arg c "${got[noclaim]}" --arg d "${got[factory]}" --arg e "${got[slh128s]}" \
    '{about: "Creation code of the frame test accounts and of the CREATE2 factory of the deploy frame, compiled from accounts/frames/*.yul by check-frame-account.sh (the claim accounts take the 32-byte key hash as one creation argument).", solc: $solc, evm: "cancun", optimizer: false, mldsa65: {initcode: $a}, mldsa87: {initcode: $b}, slh128s: {initcode: $e}, noclaim: {initcode: $c}, factory: {initcode: $d}}' > "$vectors"
  jq --arg c "$direct" '.creation = $c' "$direct_vectors" > "$direct_vectors.tmp" && mv "$direct_vectors.tmp" "$direct_vectors"
  echo "wrote $vectors and the creation of $direct_vectors"
  exit 0
fi
for name in mldsa65 mldsa87 slh128s noclaim factory; do
  [ "$(jq -r ".$name.initcode" "$vectors")" = "${got[$name]}" ] || { echo "FAIL: $name: frames/${files[$name]}.yul does not compile to $vectors" >&2; exit 1; }
done
[ "$(jq -r .creation "$direct_vectors")" = "$direct" ] || { echo "FAIL: direct/DirectAccount.yul does not compile to $direct_vectors" >&2; exit 1; }
echo "frame account check: PASS"
