#!/usr/bin/env bash
# The Daml tests cannot read a file, so the hash chain's test vector (vectors/hash-chain-v1.json) is written out again in test/src/Zk/ProofHashTest.daml.
# This checks that the two agree: every hash and input text of the file is a literal of the test, the seed's result is the SHA-256 of its input, each link's
# input is the previous result and the block hash, and each result is the SHA-256 of its input (so the file is itself right). Needs python3.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
python3 -I - "$here/vectors/hash-chain-v1.json" "$here/test/src/Zk/ProofHashTest.daml" <<'PY'
import hashlib, json, re, sys
vec = json.load(open(sys.argv[1]))
test = open(sys.argv[2]).read()
sha = lambda t: hashlib.sha256(t.encode("ascii")).hexdigest()
hex64 = re.compile(r"^[0-9a-f]{64}$")
def need(v):
    assert ('"%s"' % v) in test, "the test does not hold the literal %s" % v
def literal_int(n):
    assert re.search(r"= %d\b" % n, test), "the test does not hold the chain id %d" % n
s = vec["seed"]
assert s["tag"] == "ostia-hash-chain-v1,", "tag"
assert s["input"] == "%s%d,%s" % (s["tag"], s["chainId"], s["parentHash"]), "the seed's input"
assert sha(s["input"]) == s["result"], "the seed's result"
need(s["tag"]); literal_int(s["chainId"]); need(s["parentHash"]); need(s["result"]); need(s["input"])
prev = s["result"]
assert len(vec["links"]) == 3, "three links"
for l in vec["links"]:
    assert l["previous"] == prev, "a link does not follow the one before"
    assert l["input"] == l["previous"] + l["blockHash"], "a link's input"
    assert sha(l["input"]) == l["result"], "a link's result"
    for k in ("previous", "blockHash", "result"):
        assert hex64.match(l[k]), k + " is not 64 lowercase hex digits"
    need(l["blockHash"]); need(l["result"]); need(l["input"])
    prev = l["result"]
print("hash-chain-v1: the vector file and the Daml test agree")
PY
