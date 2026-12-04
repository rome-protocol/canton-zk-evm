#!/usr/bin/env python3
"""The three-participant test of the ostia-seat package on the real Canton in PINS.
It shows that a seat's own sidecar can refuse a block that Rome's sidecar accepts, and that the seat's participant needs this package alone.
Needs the network of tests/seat_network.sh running; argv: the test's work folder. Rome's participant hosts the operator and runs the
stand-in caller (a test-only contract that exercises Check and CheckFold on each Seat it is given, as Advance and Checkpoint do); two
other participants each host a seat party, have the seat package ALONE, and run a sidecar of their own (here a stand-in that answers from files).
Checks:
  - each seat is proposed by the operator and accepted by the seat party, on the seat's own participant;
  - a block whose every sidecar says ok commits, and each seat's own sidecar was asked, in validation mode, with the line the operator gave;
  - a `no` from one seat's sidecar alone refuses the transaction (the other sidecars say ok), for the block, for its legs, for a wrong block
    number, for legs of another state root than the proof's, and for the checkpoint; so do Rome's own sidecar's `no` and a seat's sidecar being down;
  - Rome's sidecar is asked verify3 once for each call at submission, and answering identical calls of one transaction differently (the operator's own
    call against the seats', or the seats' against each other) is refused by the submitting participant;
  - the seat's participant never has the stand-in caller's package, and the seat's own ledger shows each check that committed, with its
    block number, and none that was refused, and never the caller's own exercise.
Prints "ok: ..." for each check and exits 1 at the first that fails."""
import json, os, re, signal, subprocess, sys, time, urllib.error, urllib.request, uuid
from pathlib import Path

WORK = Path(sys.argv[1])
PARTIES = {name: pid for name, pid in (line.split() for line in (WORK / "parties.txt").read_text().splitlines())}
PORT = {"operator": 17575, "seata": 17576, "seatb": 17577}
SIDECAR = {"operator": 18185, "seata": 18186, "seatb": 18187}
SEAT = "#ostia-seat:Ostia.Seat:"
CALLER = "#ostia-seat-test-caller:Ostia.SeatCaller:"
ANSWER, LOG = os.environ["FAKE_ANSWER"], Path(os.environ["FAKE_LOG"])
VK, RC, HASH, SR, GW, FOLD, OTHER_PARENT = "ab" * 32, "cd" * 32, "11" * 32, "55" * 32, "33" * 20, "ee" * 32, "22" * 32


def fail(text):
    print("FAIL:", text, file=sys.stderr)
    raise SystemExit(1)


def ok(text):
    print("ok:", text, flush=True)


def request(node, method, path, body=None, timeout=240):
    r = urllib.request.Request(f"http://127.0.0.1:{PORT[node]}{path}", None if body is None else json.dumps(body).encode(), {"content-type": "application/json"}, method=method)
    try:
        with urllib.request.urlopen(r, timeout=timeout) as answer:
            return answer.status, json.loads(answer.read().decode() or "null")
    except urllib.error.HTTPError as e:
        with e:
            return e.code, e.read().decode()


def everything(party):
    """A filter for every event the party is a stakeholder or informee of."""
    return {"filtersByParty": {party: {"cumulative": [{"identifierFilter": {"WildcardFilter": {"value": {"includeCreatedEventBlob": False}}}}]}}, "verbose": True}


def submit(node, command):
    """One command as the node's party. Returns (status, the events of the transaction as the party sees them, with the exercises)."""
    party = PARTIES[node]
    body = {"commands": {"commands": [command], "commandId": str(uuid.uuid4()), "userId": node, "actAs": [party]},
            "transactionFormat": {"eventFormat": everything(party), "transactionShape": "TRANSACTION_SHAPE_LEDGER_EFFECTS"}}
    status, answer = request(node, "POST", "/v2/commands/submit-and-wait-for-transaction", body)
    return status, answer


def events(tree, kind):
    """Every event of one kind ("CreatedEvent", "ExercisedEvent") anywhere in an answer."""
    found = []
    if isinstance(tree, dict):
        for key, value in tree.items():
            if key == kind and isinstance(value, dict):
                found.append(value)
            else:
                found += events(value, kind)
    elif isinstance(tree, list):
        for item in tree:
            found += events(item, kind)
    return found


def short(template_id):
    return template_id.split(":")[-1]


def active(node, party, template):
    """The party's active contracts of a template (a name with its module, as SEAT has them)."""
    end = request(node, "GET", "/v2/state/ledger-end")[1]["offset"]
    flt = {"filtersByParty": {party: {"cumulative": [{"identifierFilter": {"TemplateFilter": {"value": {"templateId": template, "includeCreatedEventBlob": False}}}}]}}, "verbose": False}
    status, found = request(node, "POST", "/v2/state/active-contracts", {"eventFormat": flt, "activeAtOffset": end})
    if status != 200:
        fail(f"listing {template}: {status} {found}")
    return [{"contractId": e["contractEntry"]["JsActiveContract"]["createdEvent"]["contractId"], **e["contractEntry"]["JsActiveContract"]["createdEvent"]["createArgument"]}
            for e in found if "JsActiveContract" in e["contractEntry"]]


def wait_active(node, party, template, count=1, seconds=60):
    """Another participant's commit reaches this one a moment later."""
    deadline = time.time() + seconds
    while True:
        found = active(node, party, template)
        if len(found) >= count or time.time() > deadline:
            return found
        time.sleep(0.5)


def set_answers(**by_name):
    """Writes the sidecars' answers: 'verify3' for every sidecar, 'verify3.18186' for one."""
    for name in os.listdir(os.path.dirname(ANSWER)):
        if name.startswith(os.path.basename(ANSWER) + "."):
            os.unlink(os.path.join(os.path.dirname(ANSWER), name))
    for name, text in by_name.items():
        Path(f"{ANSWER}.{name}").write_text(text)
    LOG.write_text("")


def verify3_answer(n, parent=HASH):
    return f"ok {VK} {RC} {HASH} {parent} {n} {SR} 1700000000 30000000 21000 1"


def good(n, count=1, legs_root=SR, parent=HASH):
    return {"verify3": verify3_answer(n, parent), "legs": f"ok {legs_root} {n} {GW} 1",
            "verifyFold": f"ok {VK} {RC} {FOLD} {n} {count}"}


def calls():
    return [line.split(" ", 3) + [""] for line in LOG.read_text().splitlines()]


def called(port, function, mode):
    return any(c[0] == str(port) and c[1] == function and c[2] == mode for c in calls())


def count(port, function, mode):
    """How many times this sidecar was asked this function in this mode since the answers were last set."""
    return sum(1 for c in calls() if c[0] == str(port) and c[1] == function and c[2] == mode)


LINE = "0123abcd" * 8
# Rome adds the two seats: proposed by the operator, accepted by the seat party on its own participant.
seats = {}
for node in ("seata", "seatb"):
    status, answer = submit("operator", {"CreateCommand": {"templateId": SEAT + "SeatProposal", "createArguments": {"operator": PARTIES["operator"], "seat": PARTIES[node]}}})
    status == 200 or fail(f"the operator's proposal for {node} was refused: {status} {answer}")
    [proposal] = wait_active(node, PARTIES[node], SEAT + "SeatProposal")
    # The operator cannot accept for the seat party (it has no right to act as it, so the participant refuses it).
    status, _ = submit("operator", {"ExerciseCommand": {"templateId": SEAT + "SeatProposal", "contractId": proposal["contractId"], "choice": "SeatProposal_Accept", "choiceArgument": {}}})
    status != 200 or fail("the operator accepted a seat proposal for a seat party")
    status, answer = submit(node, {"ExerciseCommand": {"templateId": SEAT + "SeatProposal", "contractId": proposal["contractId"], "choice": "SeatProposal_Accept", "choiceArgument": {}}})
    status == 200 or fail(f"{node} could not accept: {status} {answer}")
    [seat] = [e for e in events(answer, "CreatedEvent") if short(e["templateId"]) == "Seat"]
    seats[node] = seat["contractId"]
    wait_active("operator", PARTIES["operator"], SEAT + "Seat", count=len(seats))
ok("each seat is proposed by the operator and accepted by the seat party on its own participant")
status, answer = submit("operator", {"CreateCommand": {"templateId": CALLER + "SeatCaller", "createArguments": {"operator": PARTIES["operator"]}}})
status == 200 or fail(f"the caller was not made: {status} {answer}")
[caller] = [e["contractId"] for e in events(answer, "CreatedEvent") if short(e["templateId"]) == "SeatCaller"]
SEAT_IDS = [seats["seata"], seats["seatb"]]


def call_check(n, line=LINE, legs=("legs-input-1", "legs-input-2"), ids=None, verb="verify3"):
    return submit("operator", {"ExerciseCommand": {"templateId": CALLER + "SeatCaller", "contractId": caller, "choice": "CallCheck",
            "choiceArgument": {"seats": SEAT_IDS if ids is None else ids, "blockNumber": str(n), "verb": verb, "verifyLine": line, "legsInputs": list(legs)}}})


def call_check_after_own_call(n, line=LINE, legs=("legs-input-1", "legs-input-2")):
    """The stand-in for Advance: the operator's own call of the verb first, in its own view, then Check on each seat."""
    return submit("operator", {"ExerciseCommand": {"templateId": CALLER + "SeatCaller", "contractId": caller, "choice": "CallCheckAfterOwnCall",
            "choiceArgument": {"seats": SEAT_IDS, "blockNumber": str(n), "verb": "verify3", "verifyLine": line, "legsInputs": list(legs)}}})


def call_fold(first, count, line=LINE):
    return submit("operator", {"ExerciseCommand": {"templateId": CALLER + "SeatCaller", "contractId": caller, "choice": "CallCheckFold",
            "choiceArgument": {"seats": SEAT_IDS, "firstNumber": str(first), "count": str(count), "verifyFoldLine": line}}})


def result_of(answer, choice):
    [e] = [e for e in events(answer, "ExercisedEvent") if e["choice"] == choice and short(e["templateId"]) == "SeatCaller"]
    return e["exerciseResult"]


DISAGREE, DAML_FAILURE, NO_VALIDATION = "LOCAL_VERDICT_EXTERNAL_CALL_RESULT_DISAGREEMENT", "DAML_FAILURE", "CANNOT_PERFORM_ALL_VALIDATIONS"


def refused(what, status_answer, code, text=""):
    """The transaction must be refused, and with this error code (Canton's own refusal of differing answers, the choice's own check, or a sidecar that cannot be reached)."""
    status, answer = status_answer
    status != 200 or fail(f"{what}: the transaction committed, it must be refused")
    f'"code":"{code}"' in str(answer) or fail(f"{what}: refused, but not with {code}: {str(answer)[:300]}")
    text in str(answer) or fail(f"{what}: refused with {code}, but the reason does not say {text!r}: {str(answer)[:600]}")
    print(f"   {what}: refused ({status}) {str(answer)[:160]}", flush=True)


# 1. Every sidecar says ok: the block commits, with both seats' parties returned.
set_answers(**good(7))
status, answer = call_check(7)
status == 200 or fail(f"a good block was refused: {status} {str(answer)[:400]}")
result_of(answer, "CallCheck") == [PARTIES["seata"], PARTIES["seatb"]] or fail(f"the parties returned are {result_of(answer, 'CallCheck')}")
for node in ("operator", "seata", "seatb"):
    port = SIDECAR[node]
    called(port, "verify3", "validation") or fail(f"{node}'s sidecar was not asked verify3 in validation mode")
    called(port, "legs", "validation") or fail(f"{node}'s sidecar was not asked legs in validation mode")
called(SIDECAR["operator"], "verify3", "submission") or fail("Rome's sidecar was not asked verify3 at submission")
for port in (SIDECAR["seata"], SIDECAR["seatb"]):
    called(port, "verify3", "submission") and fail(f"{port}'s sidecar was asked at submission: the seat's participant did not submit it")
    sent = [c[3].strip() for c in calls() if c[0] == str(port) and c[1] == "verify3"]
    sent and all(body == LINE for body in sent) or fail(f"a seat's sidecar was not asked with the operator's line: {sent}")
ok("a block every sidecar says ok to commits; each seat's own sidecar was asked verify3 and legs, in validation mode, with the operator's line, and the parties came back")

# 1b. Does Canton ask Rome's sidecar once or once for each call? The two seats' Check calls carry the same line, and Advance makes a call of its own with
# that line too. The count of Rome's sidecar's calls at submission says whether identical calls in one transaction are made one by one.
ROME = SIDECAR["operator"]
two_seats = count(ROME, "verify3", "submission")
two_seats == 2 or fail(f"two seats' identical Check calls: Rome's sidecar was asked verify3 {two_seats} time(s) at submission, expected 2")
for node in ("seata", "seatb"):
    count(SIDECAR[node], "verify3", "validation") == 1 or fail(f"{node}'s sidecar was not asked verify3 exactly once in validation mode")
set_answers(**good(11))
status, answer = call_check_after_own_call(11)
status == 200 or fail(f"a good block with the operator's own call first was refused: {status} {str(answer)[:400]}")
result_of(answer, "CallCheckAfterOwnCall") == [PARTIES["seata"], PARTIES["seatb"]] or fail("the parties returned after the operator's own call are not the seats'")
own_and_two_seats = count(ROME, "verify3", "submission")
own_and_two_seats == 3 or fail(f"the operator's own call and two seats' Check calls: Rome's sidecar was asked verify3 {own_and_two_seats} time(s) at submission, expected 3")
ok("Rome's sidecar is asked verify3 once for each call at submission (2 for two seats' identical Check calls, 3 with Advance's own call too), the calls are not merged")

# 1c. The calls are separate, so Rome's sidecar can answer them differently. Here it answers the call of Advance's own with a parent equal to the chain's
# head (HASH) and the two seats' Check calls with another parent, and the seats' own sidecars answer that other parent. Check compares no parent, so
# only Canton can refuse this: it does, when the submitting participant builds the request (the same call with two outputs in one transaction).
CONFLICT = "records conflicting outputs for the same external call"
set_answers(**good(12, parent=OTHER_PARENT), **{f"{ROME}.verify3.submission": verify3_answer(12, HASH) + "\n" + verify3_answer(12, OTHER_PARENT)})
refused("Rome's sidecar answers Advance's own call and the seats' identical calls differently", call_check_after_own_call(12), "MALFORMED_REQUEST", CONFLICT)
count(ROME, "verify3", "submission") == 3 or fail("the case did not make the three calls at submission")
# The same without Advance's own call: the first seat's Check call gets one answer and the second seat's another.
set_answers(**good(13, parent=OTHER_PARENT), **{f"{ROME}.verify3.submission": verify3_answer(13, HASH) + "\n" + verify3_answer(13, OTHER_PARENT)})
refused("Rome's sidecar answers the two seats' identical calls differently", call_check(13), "MALFORMED_REQUEST", CONFLICT)
count(ROME, "verify3", "submission") == 2 or fail("the case did not make the two calls at submission")
ok("Rome's sidecar answering identical calls of one transaction differently (Advance's own call against the seats', or the two seats' against each other): refused by the submitting participant")

# 2. A seat's sidecar says no, the others ok: refused, whichever seat says it.
for node in ("seata", "seatb"):
    set_answers(**good(8), **{f"{SIDECAR[node]}.verify3": "no the proof does not verify"})
    refused(f"{node}'s sidecar says no to the proof", call_check(8), DISAGREE)
    called(SIDECAR[node], "verify3", "validation") or fail(f"{node}'s sidecar was not asked, so the case did not test the seat")
ok("a `no` from a seat's sidecar alone refuses the block, whichever seat says it")
set_answers(**good(8), **{f"{SIDECAR['seata']}.legs": "no the legs are not the ones the block recorded"})
refused("a seat's sidecar says no to the legs", call_check(8), DISAGREE)
set_answers(**good(8), **{f"{SIDECAR['seatb']}.verify3": good(9)["verify3"]})
refused("a seat's sidecar answers for another block number", call_check(8), DISAGREE)
set_answers(**good(8), **{f"{SIDECAR['seatb']}.legs": good(9)["legs"]})
refused("a seat's sidecar answers the legs of another block number", call_check(8), DISAGREE)
set_answers(**good(8), **{f"{SIDECAR['seata']}.verify3": "ok"})
refused("a seat's sidecar answers ok and nothing else", call_check(8), DISAGREE)
set_answers(**good(8), **{f"{SIDECAR['operator']}.verify3": "no the proof does not verify"})
refused("Rome's own sidecar says no", call_check(8), DAML_FAILURE)
# Every sidecar agrees and every one answers for another block: Canton's check of the answers has nothing to refuse, so it is the choice's own check.
set_answers(**good(9))
refused("every sidecar answers for another block number than the one asked", call_check(8), DAML_FAILURE)
# Every sidecar agrees and every one gives legs of another state root than its own proof's: again only the choice's own check can refuse it.
set_answers(**good(8, legs_root="66" * 32))
refused("every sidecar answers the legs of another state root than the proof's", call_check(8), DAML_FAILURE)
ok("a no to the legs, an answer for another block number, a bare ok and Rome's own no each refuse the block, and so does an answer all of them agree on but for another block or for legs of another state root than the proof's")

# 3. The checkpoint.
set_answers(**good(100, 24))
status, answer = call_fold(100, 24)
status == 200 or fail(f"a good checkpoint was refused: {status} {str(answer)[:400]}")
result_of(answer, "CallCheckFold") == [PARTIES["seata"], PARTIES["seatb"]] or fail("the parties returned for the checkpoint are not the seats'")
for node in ("seata", "seatb"):
    called(SIDECAR[node], "verifyFold", "validation") or fail(f"{node}'s sidecar was not asked verifyFold")
set_answers(**good(100, 24), **{f"{SIDECAR['seatb']}.verifyFold": "no a block proof is not accepted as a folded proof"})
refused("a seat's sidecar says no to the checkpoint", call_fold(100, 24), DISAGREE)
set_answers(**good(100, 24), **{f"{SIDECAR['seata']}.verifyFold": good(101, 24)["verifyFold"]})
refused("a seat's sidecar answers for another first block", call_fold(100, 24), DISAGREE)
set_answers(**good(100, 24), **{f"{SIDECAR['seata']}.verifyFold": good(100, 25)["verifyFold"]})
refused("a seat's sidecar answers for another count", call_fold(100, 24), DISAGREE)
ok("a checkpoint every sidecar says ok to commits (verifyFold on each seat's own sidecar); a no, another first block and another count each refuse it")

# 4. A block with one seat only, and with none.
set_answers(**good(9))
status, answer = call_check(9, ids=[seats["seatb"]])
status == 200 and result_of(answer, "CallCheck") == [PARTIES["seatb"]] or fail("a block with one seat in the list did not return that seat")
status, answer = call_check(9, ids=[])
status == 200 and result_of(answer, "CallCheck") == [] or fail("a block with no seat did not commit")
ok("a list of one seat asks that seat alone; an empty list asks none and commits")

# 5. The seat's participant has the seat package alone, and its ledger shows each check.
caller_package = os.environ["CALLER_PACKAGE_ID"]
seat_package = os.environ["SEAT_PACKAGE_ID"]
for node in ("seata", "seatb"):
    status, listed = request(node, "GET", "/v2/packages")
    ids = listed["packageIds"]
    seat_package in ids or fail(f"{node} does not hold the seat package")
    caller_package not in ids or fail(f"{node} holds the stand-in caller's package: the test does not show that the seat package alone is enough")
status, listed = request("operator", "GET", "/v2/packages")
caller_package in listed["packageIds"] and seat_package in listed["packageIds"] or fail("Rome's participant lacks one of the packages")
ok("each seat's participant holds the seat package and not the caller's; Rome's holds both")
for node in ("seata", "seatb"):
    end = request(node, "GET", "/v2/state/ledger-end")[1]["offset"]
    body = {"beginExclusive": 0, "endInclusive": end, "updateFormat": {"includeTransactions": {"eventFormat": everything(PARTIES[node]), "transactionShape": "TRANSACTION_SHAPE_LEDGER_EFFECTS"}}}
    status, updates = request(node, "POST", "/v2/updates", body)
    status == 200 or fail(f"{node}'s updates: {status} {updates}")
    exercised = events(updates, "ExercisedEvent")
    choices = [short(e["templateId"]) + "." + e["choice"] for e in exercised if short(e["templateId"]) != "SeatProposal"]
    "SeatCaller.CallCheck" not in choices and "SeatCaller.CallCheckFold" not in choices or fail(f"{node}'s ledger shows the caller's own exercise: {choices}")
    numbers = sorted(int(e["choiceArgument"]["blockNumber"]) for e in exercised if e["choice"] == "Check")
    want = [7, 9, 11] if node == "seatb" else [7, 11]
    numbers == want or fail(f"{node}'s ledger shows Check for blocks {numbers}, expected {want}")
    folds = [(e["choiceArgument"]["firstNumber"], e["choiceArgument"]["count"]) for e in exercised if e["choice"] == "CheckFold"]
    folds == [("100", "24")] or fail(f"{node}'s ledger shows CheckFold for {folds}, expected one for 100, 24")
    all(e["choiceArgument"]["verifyLine"] == LINE for e in exercised if e["choice"] == "Check") or fail(f"{node}'s ledger shows another line")
ok("each seat's own ledger shows the checks that committed with their block numbers (and the checkpoint), none that were refused, and not the caller's exercise")

# 6. A seat's sidecar is down: every block is refused.
pid = int((WORK / f"sidecar-{SIDECAR['seata']}.pid").read_text())
os.kill(pid, signal.SIGTERM)
time.sleep(1)
set_answers(**good(10))
started = time.time()
refused("a seat's sidecar is down", call_check(10), NO_VALIDATION)
ok(f"a seat whose sidecar is down refuses the block (after {time.time() - started:.0f} s)")
print("seat network test passed")
