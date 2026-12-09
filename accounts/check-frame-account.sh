#!/usr/bin/env bash
# Compiles the frame test account's Yul sources and the deploy frame's factory (frames/*.yul) with solc 0.8.28, no optimizer, EVM version cancun, and compares each creation code with test/vectors/frame-account.json.
# `check-frame-account.sh --write` rewrites the vector file instead. solc comes from $SOLC, the PATH, or the folder forge keeps its compilers in.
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
declare -A files=([mldsa65]=FrameAccount65 [mldsa87]=FrameAccount87 [noclaim]=FrameAccountNoClaim [factory]=Create2Factory)
declare -A got
for name in mldsa65 mldsa87 noclaim factory; do
  got[$name]=0x$("$solc" --strict-assembly --evm-version cancun "frames/${files[$name]}.yul" --bin | sed -n '/^Binary representation:/{n;p;}')
  [[ ${got[$name]} =~ ^0x[0-9a-f]+$ ]] || { echo "FAIL: no code from frames/${files[$name]}.yul" >&2; exit 1; }
done
if [ "${1:-}" = "--write" ]; then
  jq -n --arg solc "$want" --arg a "${got[mldsa65]}" --arg b "${got[mldsa87]}" --arg c "${got[noclaim]}" --arg d "${got[factory]}" \
    '{about: "Creation code of the frame test accounts and of the CREATE2 factory of the deploy frame, compiled from accounts/frames/*.yul by check-frame-account.sh (the claim accounts take the 32-byte key hash as one creation argument).", solc: $solc, evm: "cancun", optimizer: false, mldsa65: {initcode: $a}, mldsa87: {initcode: $b}, noclaim: {initcode: $c}, factory: {initcode: $d}}' > "$vectors"
  echo "wrote $vectors"
  exit 0
fi
for name in mldsa65 mldsa87 noclaim factory; do
  [ "$(jq -r ".$name.initcode" "$vectors")" = "${got[$name]}" ] || { echo "FAIL: $name: frames/${files[$name]}.yul does not compile to $vectors" >&2; exit 1; }
done
echo "frame account check: PASS"
