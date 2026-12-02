"""The held deposit on the pinned Canton. Needs the nodes of tests/canton_held_withdraw.sh running; argv: the work folder. Prints "ok: ..." for each check and exits 1 at the first that fails.
The chain package is the stub form of 0.7.0 (OLD_PACKAGE_ID) and then of 0.8.0 (NEW_PACKAGE_ID, uploaded to Rome's participant here); the sender's participant has neither."""
import hashlib, json, os, sys, time, urllib.error, urllib.request, uuid
from datetime import datetime, timedelta, timezone
from pathlib import Path

WORK = Path(sys.argv[1])
IDS = dict(line.split() for line in (WORK / "rome.ids").read_text().splitlines())
OP, CONF, GATE, BUILDER, DEP, REG2 = (IDS[n] for n in ("operator", "confirmer", "gateway", "builder", "depositor", "registry2"))
SENDER, ADMIN = (WORK / "users.ids").read_text().split()
API = {"rome": 7576, "users": 7575}
OLD, NEW = os.environ["OLD_PACKAGE_ID"], os.environ["NEW_PACKAGE_ID"]
NAME = "#canton-zk-evm-stub"   # by package name: the newest vetted version
TOKENS = "#splice-test-token-v1:Splice.Testing.Tokens.TestTokenV1"
TRANSFER_FACTORY = "#splice-api-token-transfer-instruction-v1:Splice.Api.Token.TransferInstructionV1:TransferFactory"
INSTRUCTION = "#splice-api-token-transfer-instruction-v1:Splice.Api.Token.TransferInstructionV1:TransferInstruction"
ALLOCATION_FACTORY = "#splice-api-token-allocation-instruction-v1:Splice.Api.Token.AllocationInstructionV1:AllocationFactory"
NO_EXTRA = {"context": {"values": {}}, "meta": {"values": {}}}
NO_META = {"values": {}}
ZEROS, FOURS, A, B = "0" * 64, "4" * 64, "a" * 64, "b" * 64
GATEWAY_ADDR, W_TKB, W_TKC, RECIPIENT = "a7" * 20, "33" * 20, "66" * 20, "44" * 20
CHAIN_ID = 770101


def fail(text):
    print("FAIL:", text, file=sys.stderr)
    raise SystemExit(1)


def post(port, path, body, timeout=180, headers=None, raw=False):
    data = body if raw else json.dumps(body).encode()
    request = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data, headers or {"content-type": "application/json"})
    try:
        with urllib.request.urlopen(request, timeout=timeout) as r:
            return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        with e:
            return e.code, e.read().decode()


def get(port, path):
    with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}", timeout=60) as r:
        return json.loads(r.read().decode())


def submit(node, user, act, command, read=()):
    return post(API[node], "/v2/commands/submit-and-wait-for-transaction",
                {"commands": {"commands": [command], "commandId": str(uuid.uuid4()), "userId": user, "actAs": list(act), "readAs": list(read)}})


def must(node, user, act, command, what, read=()):
    status, text = submit(node, user, act, command, read)
    if status != 200:
        fail(f"{what} was refused: {status} {text[:600]}")
    return text


def events(text):
    return json.loads(text)["transaction"]["events"]


def created(text, template):
    """The contract id of the created event of `template` (Module:Entity, no package) in a transaction's answer."""
    for event in events(text):
        made = event.get("CreatedEvent")
        if made and made["templateId"].split(":", 1)[1] == template:
            return made["contractId"]
    fail(f"no {template} was created: {text[:400]}")


def contracts(node, party, template):
    """The active contracts of `party` whose template is `template` (Module:Entity): (contract id, package id, arguments)."""
    port = API[node]
    end = get(port, "/v2/state/ledger-end")["offset"]
    status, text = post(port, "/v2/state/active-contracts", {"eventFormat": {"filtersByParty": {party: {"cumulative": [{"wildcardFilter": {"value": {"includeCreatedEventBlob": False}}}]}}, "verbose": False}, "activeAtOffset": end})
    if status != 200:
        fail(f"the active contracts of {party} could not be read: {status} {text[:300]}")
    found = []
    def walk(x):
        if isinstance(x, dict):
            if "createdEvent" in x:
                e = x["createdEvent"]
                package, rest = e["templateId"].split(":", 1)
                if rest == template:
                    found.append((e["contractId"], package, e.get("createArgument")))
                return
            for v in x.values():
                walk(v)
        elif isinstance(x, list):
            for v in x:
                walk(v)
    walk(json.loads(text))
    return found


def seen_by(node, party, cid):
    body = {"contractId": cid, "eventFormat": {"filtersByParty": {party: {"cumulative": [{"wildcardFilter": {"value": {"includeCreatedEventBlob": False}}}]}}, "verbose": False}}
    for _ in range(150):
        if post(API[node], "/v2/events/events-by-contract-id", body)[0] == 200:
            return cid
        time.sleep(0.2)
    fail(f"the participant of {node} never showed {cid[:16]}")


def gone_from(node, party, template, cid):
    """Wait until `party`'s participant no longer lists the contract."""
    for _ in range(150):
        if all(c[0] != cid for c in contracts(node, party, template)):
            return
        time.sleep(0.2)
    fail("the participant never saw the contract archived")


def amounts(node, party, owner):
    return sorted(float(a["holding"]["amount"]) for _, _, a in contracts(node, party, "Splice.Testing.Tokens.TestTokenV1:Token") if a["holding"]["owner"] == owner)


def deposit_id(depositor, label):
    return hashlib.sha256(f"deposit,{depositor},{label}".encode()).hexdigest()


def deposit_line(dep_id, token, amount="10.0"):
    return "/".join(["deposit", dep_id, token, RECIPIENT, amount, ""])


def instrument(admin, name):
    return {"admin": admin, "id": name}


def times():
    now = datetime.now(timezone.utc)
    return (now - timedelta(minutes=1)).isoformat(), (now + timedelta(hours=1)).isoformat(), (now + timedelta(hours=2)).isoformat()


def holding(node, user, owner, admin, name):
    text = must(node, user, [owner, admin], {"CreateCommand": {"templateId": f"{TOKENS}:Token", "createArguments": {"holding": {
        "owner": owner, "instrumentId": instrument(admin, name), "amount": "10.0", "lock": None, "meta": NO_META}}}}, "a holding")
    return created(text, "Splice.Testing.Tokens.TestTokenV1:Token")


def rules_of(node, user, admin):
    return created(must(node, user, [admin], {"CreateCommand": {"templateId": f"{TOKENS}:TokenRules", "createArguments": {"admin": admin}}}, "the token rules"),
                   "Splice.Testing.Tokens.TestTokenV1:TokenRules")


def offer(rules, label_name="TKB"):
    """The sender's transfer of 10 TKB to the gateway, pending until the gateway accepts it; returns it once Rome's participant shows it."""
    h = holding("users", "usr", SENDER, ADMIN, label_name)
    requested, ends, _ = times()
    transfer = {"sender": SENDER, "receiver": GATE, "amount": "10.0", "instrumentId": instrument(ADMIN, label_name), "requestedAt": requested, "executeBefore": ends,
                "inputHoldingCids": [h], "meta": NO_META}
    text = must("users", "usr", [SENDER, ADMIN], {"ExerciseCommand": {"templateId": TRANSFER_FACTORY, "contractId": rules, "choice": "TransferFactory_Transfer",
                                                                      "choiceArgument": {"expectedAdmin": ADMIN, "transfer": transfer, "extraArgs": NO_EXTRA}}}, "the transfer")
    return seen_by("rome", GATE, created(text, "Splice.Testing.Tokens.TestTokenV1:TokenTransferOffer"))


def withdraw(offer_cid):
    return must("users", "usr", [SENDER], {"ExerciseCommand": {"templateId": INSTRUCTION, "contractId": offer_cid, "choice": "TransferInstruction_Withdraw",
                                                                "choiceArgument": {"extraArgs": NO_EXTRA}}}, "the withdraw")


def rome_act(command, what, act=None):
    return must("rome", "rom", act or [GATE], command, what)


def advance(chain, header, lines, legs):
    """The builder's block: the stub sidecar takes the lines the block recorded as hex, as the Daml Script tests do."""
    storage = [("|".join(lines)).encode().hex()] if lines else []
    args = {"headerHex": header, "txsHex": "", "proofHex": "aa", "gatewayAccountNodes": ["aa"], "gatewayStorageNodes": storage, "legs": legs, "extraGateways": None}
    return submit("rome", "bld", [BUILDER], {"ExerciseCommand": {"templateId": f"{NAME}:Zk.Chain:ZkChain", "contractId": chain, "choice": "Advance", "choiceArgument": args}},
                  read=[OP, CONF, GATE, DEP, REG2])


def head(node="rome"):
    [(cid, package, args)] = contracts(node, OP, "Zk.Chain:ZkChain")
    return cid, package, int(args["headNumber"])


# ---- 1. the chain, on 0.7.0 ---------------------------------------------------------------------------------------------------------------------------------------
old = lambda entity: f"{OLD}:Zk.Chain:{entity}"
rules1 = rules_of("users", "usr", ADMIN)
rules2 = rules_of("rome", "rom", REG2)
proposal = created(rome_act({"CreateCommand": {"templateId": old("ChainProposal"), "createArguments": {
    "operator": OP, "confirmer": CONF, "gateway": GATE, "builder": BUILDER, "reader": OP, "chainId": str(CHAIN_ID), "genesisHash": ZEROS, "genesisStateRoot": FOURS,
    "programVK": A, "rootC": B, "rulesHash": B, "gasCap": "30000000", "gatewayAddress": GATEWAY_ADDR}}}, "the chain proposal", [OP, GATE]), "Zk.Chain:ChainProposal")
chain = created(rome_act({"ExerciseCommand": {"templateId": old("ChainProposal"), "contractId": proposal, "choice": "Accept", "choiceArgument": {}}}, "the chain's acceptance", [CONF]), "Zk.Chain:ZkChain")


def register(admin, name, evm_token, rules):
    p = created(rome_act({"CreateCommand": {"templateId": old("GatewayTokenProposal"), "createArguments": {
        "operator": OP, "confirmer": CONF, "gateway": GATE, "builder": BUILDER, "chainId": str(CHAIN_ID), "evmToken": evm_token,
        "instrumentId": instrument(admin, name), "factory": rules}}}, "the token proposal", [OP, GATE]), "Zk.Chain:GatewayTokenProposal")
    return created(rome_act({"ExerciseCommand": {"templateId": old("GatewayTokenProposal"), "contractId": p, "choice": "AcceptToken", "choiceArgument": {}}}, "the token's acceptance", [CONF]), "Zk.Chain:GatewayToken")


tkb = register(ADMIN, "TKB", W_TKB, rules1)
tkc = register(REG2, "TKC", W_TKC, rules2)
ip = created(rome_act({"CreateCommand": {"templateId": old("IntakeProposal"), "createArguments": {"operator": OP, "confirmer": CONF, "gateway": GATE, "builder": BUILDER, "chainId": str(CHAIN_ID)}}},
                      "the intake proposal", [OP, GATE]), "Zk.Chain:IntakeProposal")
intake = created(rome_act({"ExerciseCommand": {"templateId": old("IntakeProposal"), "contractId": ip, "choice": "AcceptIntake", "choiceArgument": {}}}, "the intake's acceptance", [CONF]), "Zk.Chain:Intake")

# An open receipt: the gateway accepts a transfer of the sender's under 0.7.0.
receipt_offer = offer(rules1)
receipt = created(rome_act({"ExerciseCommand": {"templateId": old("Intake"), "contractId": intake, "choice": "Intake_Accept", "choiceArgument": {
    "gatewayToken": tkb, "instruction": receipt_offer, "label": "r1", "recipient": RECIPIENT, "choiceContext": None}}}, "the receipt"), "Zk.Chain:Receipt")

# An open deposit request: the Rome-hosted depositor allocates 10 TKC to the gateway, with the operator as executor, and signs a request, under 0.7.0.
h2 = holding("rome", "rom", DEP, REG2, "TKC")
requested, allocate_before, settle_before = times()
spec = {"settlement": {"executor": OP, "settlementRef": {"id": "q1", "cid": None}, "requestedAt": requested, "allocateBefore": allocate_before, "settleBefore": settle_before, "meta": NO_META},
        "transferLegId": "leg", "transferLeg": {"sender": DEP, "receiver": GATE, "amount": "10.0", "instrumentId": instrument(REG2, "TKC"), "meta": NO_META}}
allocation = created(must("rome", "rom", [DEP, REG2], {"ExerciseCommand": {"templateId": ALLOCATION_FACTORY, "contractId": rules2, "choice": "AllocationFactory_Allocate", "choiceArgument": {
    "expectedAdmin": REG2, "allocation": spec, "requestedAt": requested, "inputHoldingCids": [h2], "extraArgs": NO_EXTRA}}}, "the allocation"), "Splice.Testing.Tokens.TestTokenV1:TokenAllocation")
request = created(must("rome", "rom", [DEP], {"CreateCommand": {"templateId": old("DepositRequest"), "createArguments": {
    "operator": OP, "confirmer": CONF, "gateway": GATE, "builder": BUILDER, "chainId": str(CHAIN_ID), "depositor": DEP, "depositId": deposit_id(DEP, "q1"), "recipient": RECIPIENT,
    "allocation": allocation, "label": "q1"}}}, "the deposit request"), "Zk.Chain:DepositRequest")
_, package, n = head()
if (package, n) != (OLD, 0):
    fail(f"the chain is not at genesis under 0.7.0: {package} {n}")
print("ok: the chain, its intake, an open receipt and an open deposit request are made under 0.7.0")

# ---- 2. 0.8.0 goes onto Rome's participant only; one block settles a held deposit, the receipt and the request ----------------------------------------------------------------
for path in ("/v2/packages?vetAllPackages=true", "/v2/dars?vetAllPackages=true"):
    status, text = post(API["rome"], path, Path(os.environ["NEW_DAR"]).read_bytes(), headers={"content-type": "application/octet-stream"}, raw=True)
    if status != 404:
        break
if status != 200:
    fail(f"0.8.0 was not uploaded: {status} {text[:400]}")
time.sleep(3)
held_offer = offer(rules1)
held = created(rome_act({"ExerciseCommand": {"templateId": f"{NAME}:Zk.Chain:Intake", "contractId": intake, "choice": "Intake_Hold", "choiceArgument": {
    "gatewayToken": tkb, "instruction": held_offer, "label": "h1", "recipient": RECIPIENT}}}, "the hold on the 0.7.0 intake"), "Zk.Chain:HeldDeposit")
if amounts("rome", GATE, GATE) != [10.0]:   # the receipt's transfer, accepted at the intake; the held transfer is not
    fail(f"the gateway holds {amounts('rome', GATE, GATE)} before the block: the hold accepted the transfer")
legs = [{"tag": "HeldLeg", "value": {"held": held, "choiceContext": None}}, {"tag": "ReceiptLeg", "value": {"receipt": receipt}},
        {"tag": "DepositLeg", "value": {"request": request, "token": tkc, "choiceContext": None}}]
lines = [deposit_line(deposit_id(SENDER, "h1"), W_TKB), deposit_line(deposit_id(SENDER, "r1"), W_TKB), deposit_line(deposit_id(DEP, "q1"), W_TKC)]
status, text = advance(chain, "01", lines, legs)
if status != 200:
    fail(f"the block of the held deposit, the receipt and the request was refused: {status} {text[:600]}")
chain, package, n = head()
if (package, n) != (NEW, 1):
    fail(f"the chain is not at block 1 under 0.8.0: {package} {n}")
if amounts("rome", GATE, GATE) != [10.0, 10.0, 10.0]:
    fail(f"the gateway does not hold the three coins: {amounts('rome', GATE, GATE)}")
for template, cid in (("Zk.Chain:HeldDeposit", held), ("Zk.Chain:Receipt", receipt), ("Zk.Chain:DepositRequest", request)):
    if any(c[0] == cid for c in contracts("rome", OP, template)):
        fail(f"{template} is still open after its leg settled")
if any(c[0] == held_offer for c in contracts("rome", GATE, "Splice.Testing.Tokens.TestTokenV1:TokenTransferOffer")):
    fail("the held transfer is still pending after the block")
print("ok: one block under 0.8.0 settles a held deposit (noted on the 0.7.0 intake), a 0.7.0 receipt and a 0.7.0 request; the transfer is accepted in that transaction, the sender's participant having no package of Rome's")


# ---- 3. a withdraw before the block: the block is refused, the head is unchanged, the coin is back with the sender ----------------------------------------------------------
def held_of(label):
    o = offer(rules1)
    h = created(rome_act({"ExerciseCommand": {"templateId": f"{NAME}:Zk.Chain:Intake", "contractId": intake, "choice": "Intake_Hold", "choiceArgument": {
        "gatewayToken": tkb, "instruction": o, "label": label, "recipient": RECIPIENT}}}, "the hold"), "Zk.Chain:HeldDeposit")
    return o, h


def refused_block(label, o, h, wait):
    withdraw(o)
    if wait:
        gone_from("rome", GATE, "Splice.Testing.Tokens.TestTokenV1:TokenTransferOffer", o)
    status, text = advance(chain, "11", [deposit_line(deposit_id(SENDER, label), W_TKB)], [{"tag": "HeldLeg", "value": {"held": h, "choiceContext": None}}])
    if status == 200:
        fail(f"the block of {label} committed although its transfer was withdrawn")
    now_chain, package, n = head()
    if (now_chain, package, n) != (chain, NEW, 1):
        fail(f"the head moved after the refused block of {label}: {n}")
    if amounts("users", SENDER, SENDER).count(10.0) < 1 or amounts("rome", GATE, GATE) != [10.0, 10.0, 10.0]:
        fail(f"the coin is not back with the sender, or the gateway's custody changed: {amounts('users', SENDER, SENDER)} {amounts('rome', GATE, GATE)}")
    if all(c[0] != h for c in contracts("rome", OP, "Zk.Chain:HeldDeposit")):
        fail("the held deposit is gone with the refused block")
    return text


before = len(amounts("users", SENDER, SENDER))
o, h = held_of("w1")
text = refused_block("w1", o, h, wait=False)
print(f"ok: a withdraw just before the block: the block is refused ({text[:120].strip()!r}...), the head is unchanged, the coin is back with the sender")
o2, h2_ = held_of("w2")
text = refused_block("w2", o2, h2_, wait=True)
print(f"ok: a withdraw that Rome's participant has seen: the block is refused ({text[:120].strip()!r}...), the head is unchanged, the coin is back with the sender")
if len(amounts("users", SENDER, SENDER)) != before + 2:
    fail("the sender does not hold the two withdrawn coins")
for dropped in (h, h2_):
    rome_act({"ExerciseCommand": {"templateId": f"{NAME}:Zk.Chain:HeldDeposit", "contractId": dropped, "choice": "HeldDeposit_Drop", "choiceArgument": {}}}, "the drop")
print("ok: the gateway drops the two held deposits whose transfers are gone")

# ---- 4. a good held deposit still commits --------------------------------------------------------------------------------------------------------------------------------
o3, h3 = held_of("g1")
status, text = advance(chain, "11", [deposit_line(deposit_id(SENDER, "g1"), W_TKB)], [{"tag": "HeldLeg", "value": {"held": h3, "choiceContext": None}}])
if status != 200:
    fail(f"the good held deposit was refused: {status} {text[:600]}")
_, package, n = head()
if (package, n) != (NEW, 2) or amounts("rome", GATE, GATE) != [10.0, 10.0, 10.0, 10.0]:
    fail(f"the chain or the gateway's custody is not as it should be after block 2: {package} {n} {amounts('rome', GATE, GATE)}")
print("ok: a later block with a good held deposit commits")
