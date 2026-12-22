#!/usr/bin/env python3
"""The pool's admission under many sends at once: how long eth_sendRawTransaction takes for a type 0x06 send, on the node image under test.

Not a CI test: it prints numbers and checks no target. Run it on the image of the branch's base and on the image of its head, and compare.
  OSTIA_NODE_IMAGE=<image> PYTHON=<python with eth-account> node/tests/pool_load.py [count] [clients]      (count 2,000 and clients 32 unless given)

The node starts only through network/reth/launch.sh (peer discovery off, no peers) and network/reth/check.sh must pass, as in chain.sh. The chain has ostiaFrames active.
Stages, each printing the p50, p95 and the longest answer time:
  distinct  `count` sends of the fixture's send with a broken proof (tests/frame-send.json, `forgedRaw`), each with another max_fee, so each is another transaction whose claim
            fails; they come from `clients` connections at once;
  repeat    the same `count` sends again;
  valid     the fixture's valid pool send, once.
Needs Docker, curl, jq and Python 3 with eth-account (demo/requirements.txt).
"""
import http.client, json, os, shutil, statistics, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
IMAGE = os.environ["OSTIA_NODE_IMAGE"]
COUNT = int(sys.argv[1]) if len(sys.argv) > 1 else 2000
CLIENTS = int(sys.argv[2]) if len(sys.argv) > 2 else 32
PYTHON = os.environ.get("PYTHON", "python3")
T, T87, TF = 2000, 3000, 4000
PORTS = {"RETH_HTTP_PORT": "18845", "RETH_WS_PORT": "18846", "RETH_ENGINE_PORT": "18851"}
CONTAINER = os.environ.get("RETH_CONTAINER", "cze-reth-load")
ENV = {**os.environ, **PORTS, "RETH_CONTAINER": CONTAINER}
FIXTURE = json.loads((HERE / "frame-send.json").read_text())["pool"]


def rlp_decode(data: bytes, i: int = 0):
    first = data[i]
    if first < 0x80:
        return data[i:i + 1], i + 1
    if first < 0xB8:
        return data[i + 1:i + 1 + first - 0x80], i + 1 + first - 0x80
    if first < 0xC0:
        size = int.from_bytes(data[i + 1:i + first - 0xB6], "big")
        return data[i + first - 0xB6:i + first - 0xB6 + size], i + first - 0xB6 + size
    start, size = (i + 1, first - 0xC0) if first < 0xF8 else (i + first - 0xF6, int.from_bytes(data[i + 1:i + first - 0xF6], "big"))
    items, j = [], start
    while j < start + size:
        item, j = rlp_decode(data, j)
        items.append(item)
    return items, start + size


def rlp_encode(item) -> bytes:
    if isinstance(item, bytes):
        return item if len(item) == 1 and item[0] < 0x80 else length_prefix(len(item), 0x80) + item
    body = b"".join(rlp_encode(x) for x in item)
    return length_prefix(len(body), 0xC0) + body


def length_prefix(size: int, offset: int) -> bytes:
    if size < 56:
        return bytes([offset + size])
    big = size.to_bytes((size.bit_length() + 7) // 8, "big")
    return bytes([offset + 55 + len(big)]) + big


def with_max_fee(raw: str, add: int) -> str:
    """The same type 0x06 send with `add` more in max_fee (the first item of the fee list, the sixth field): another transaction, and its proof no longer holds."""
    body = bytes.fromhex(raw.removeprefix("0x"))
    fields, _ = rlp_decode(body, 1)
    fees = fields[5]
    fees[0] = (int.from_bytes(fees[0], "big") + add).to_bytes(8, "big").lstrip(b"\0")
    return "0x" + (body[:1] + rlp_encode(fields)).hex()


def run(*args, check=True, env=ENV, **kwargs):
    return subprocess.run(args, check=check, env=env, **kwargs)


def rpc(method: str, params: list):
    conn = http.client.HTTPConnection("127.0.0.1", int(PORTS["RETH_HTTP_PORT"]), timeout=120)
    conn.request("POST", "/", json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}), {"content-type": "application/json"})
    return json.loads(conn.getresponse().read())


def wait_for_node():
    for _ in range(90):
        try:
            if "result" in rpc("eth_chainId", []):
                return
        except OSError:
            pass
        time.sleep(1)
    raise SystemExit("FAIL: the node does not answer")


def percentile(sorted_times, q):
    return sorted_times[min(len(sorted_times) - 1, int(q * len(sorted_times)))]


def stage(name: str, raws: list[str], clients: int, expect: str):
    """Sends `raws` from `clients` connections; every answer must be the refusal or the hash that `expect` names."""
    local = __import__("threading").local()

    def send(raw: str) -> float:
        if not hasattr(local, "conn"):
            local.conn = http.client.HTTPConnection("127.0.0.1", int(PORTS["RETH_HTTP_PORT"]), timeout=120)
        started = time.perf_counter()
        local.conn.request("POST", "/", json.dumps({"jsonrpc": "2.0", "id": 1, "method": "eth_sendRawTransaction", "params": [raw]}), {"content-type": "application/json"})
        answer = json.loads(local.conn.getresponse().read())
        elapsed = time.perf_counter() - started
        assert expect in json.dumps(answer), f"{name}: the answer is not the expected one ({expect}): {answer}"
        return elapsed

    started = time.perf_counter()
    with ThreadPoolExecutor(clients) as pool:
        times = sorted(pool.map(send, raws))
    total = time.perf_counter() - started
    print(f"{name:9} {len(raws):5} sends  p50 {1000 * statistics.median(times):8.1f} ms  p95 {1000 * percentile(times, 0.95):8.1f} ms  max {1000 * times[-1]:8.1f} ms  "
          f"({len(raws) / total:.1f} sends/s over {total:.1f} s)", flush=True)


def main():
    work = Path(tempfile.mkdtemp())
    state = work / "state"
    repo = work / "repo"
    repo.mkdir()
    for folder in ("network", "gateway"):
        shutil.copytree(ROOT / folder, repo / folder)
    shutil.rmtree(repo / "gateway" / "tests", ignore_errors=True)
    pins = [f"RETH_IMAGE={IMAGE}" if line.startswith("RETH_IMAGE=") else line for line in (ROOT / "PINS").read_text().splitlines()]
    (repo / "PINS").write_text("\n".join(pins) + "\n")
    launch_env = {**ENV, "CZE_STATE_DIR": str(state / "reth"), "CZE_PERSIST": "1"}

    def launch(**extra):
        run(str(repo / "network/reth/launch.sh"), env={**launch_env, **extra}, stdout=subprocess.DEVNULL)
        wait_for_node()
        run(str(repo / "network/reth/check.sh"), CONTAINER)

    def chain(*args):
        run(PYTHON, str(HERE / "chain.py"), *args, stdout=subprocess.DEVNULL)

    def stop(*flags):
        run(str(repo / "network/reth/stop.sh"), *flags, env=launch_env, check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    try:
        chain("genesis", str(state))
        launch(CZE_GENESIS_FILE=str(state / "genesis.json"))
        chain("build", str(state), "100")
        stop("--keep-data")
        genesis = str(state / "reth" / "genesis.json")
        chain("add-field", genesis, str(T))
        chain("add-level87", genesis, str(T87))
        chain("add-frames", genesis, str(TF))
        launch(CZE_RESUME="1")
        chain("build", str(state), str(TF + 1))
        raws = [with_max_fee(FIXTURE["forgedRaw"], i + 1) for i in range(COUNT)]
        print(f"image {IMAGE}: {COUNT} sends from {CLIENTS} connections")
        stage("distinct", raws, CLIENTS, "claim")
        stage("repeat", raws, CLIENTS, "claim")
        stage("valid", [FIXTURE["raw"]], 1, FIXTURE["txHash"])
    finally:
        stop("--wipe-persistent")
        shutil.rmtree(work, ignore_errors=True)


main()
