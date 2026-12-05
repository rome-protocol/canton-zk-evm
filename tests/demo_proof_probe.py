#!/usr/bin/env python3
"""Part of tests/demo_proof_switch.sh, on the local Canton network (no login).
Usage: demo_proof_probe.py <state dir> chain|records|logs|accept-no-log
  chain          one JSON line about the chain contract (the operator's view): the package id it was made under (the part of its template id before the first ':'),
                 headNumber, headHash, programVK, rootC, hashChain (null before block N), seats, changeDelay in microseconds or null
  records        one JSON line, block number -> {package, proofSha256, hashChain, proofHexLength, checkedBy} of each BlockRecord
  logs           one JSON line: the active CheckpointLogs, as {startNumber, lastNumber, lastHashChain, changeDelay, foldKeys}
  accept-no-log  the confirmer exercises AcceptChangeDelay on the pending ChangeDelayProposal with the chain and NO log; prints {"refused": <reason>} or {"accepted": true}"""
import json, sys, urllib.error
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "network" / "canton"))
import propose

state, command = Path(sys.argv[1]), sys.argv[2]
parties = propose.read_env_file(state / "canton" / "parties.env")


def events(url: str, party: str, template: str) -> list:
    offset = propose.get(url + "/v2/state/ledger-end")["offset"]
    flt = {"cumulative": [{"identifierFilter": {"TemplateFilter": {"value": {"templateId": propose.PKG + template, "includeCreatedEventBlob": False}}}}]}
    body = {"eventFormat": {"filtersByParty": {party: flt}, "verbose": False}, "activeAtOffset": offset}
    return [e["contractEntry"]["JsActiveContract"]["createdEvent"] for e in propose.post(url + "/v2/state/active-contracts", body)
            if "JsActiveContract" in e["contractEntry"]]


def micros(value):
    return (value or {}).get("microseconds") if isinstance(value, dict) else value


operator = ("http://127.0.0.1:7575", parties["OPERATOR_PARTY"])
if command == "chain":
    (e,) = events(*operator, "ZkChain")
    a = e["createArgument"]
    print(json.dumps({"package": e["templateId"].split(":")[0], "contractId": e["contractId"], "chainId": a["chainId"], "headNumber": a["headNumber"], "headHash": a["headHash"], "programVK": a["programVK"],
                      "rootC": a["rootC"], "hashChain": a.get("hashChain"), "seats": a.get("seats"), "changeDelay": micros(a.get("changeDelay"))}))
elif command == "records":
    print(json.dumps({e["createArgument"]["number"]: {"package": e["templateId"].split(":")[0], "proofSha256": e["createArgument"].get("proofSha256"),
                                                        "hashChain": e["createArgument"].get("hashChain"), "proofHexLength": len(e["createArgument"]["proofHex"]),
                                                        "checkedBy": e["createArgument"].get("checkedBy")} for e in events(*operator, "BlockRecord")}))
elif command == "logs":
    print(json.dumps([{"startNumber": e["createArgument"]["startNumber"], "lastNumber": e["createArgument"]["lastNumber"], "lastHashChain": e["createArgument"]["lastHashChain"],
                       "changeDelay": micros(e["createArgument"].get("changeDelay")), "foldKeys": e["createArgument"]["foldKeys"]} for e in events(*operator, "CheckpointLog")]))
elif command == "accept-no-log":
    ledger = propose.confirmer_ledger("http://127.0.0.1:7576", parties)
    (chain,) = ledger.active("ZkChain")
    (proposal,) = ledger.wait_for("ChangeDelayProposal", 30)   # the proposal reaches the confirmer's participant a moment after the operator's commit
    try:
        ledger.submit({"ExerciseCommand": {"templateId": propose.PKG + "ChangeDelayProposal", "contractId": proposal["contractId"], "choice": "AcceptChangeDelay",
                                           "choiceArgument": {"chain": chain["contractId"]}}})
        print(json.dumps({"accepted": True}))
    except urllib.error.HTTPError as err:
        print(json.dumps({"refused": err.read().decode(errors="replace")[:1500]}))
else:
    raise SystemExit(__doc__)
