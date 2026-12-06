#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""The M2b measurement of the fold circuit on real leaves (fold/MEASUREMENTS.md). Driven by run.sh on a prover machine; each subcommand writes its
rows under --out and prints one summary line. Nothing here talks to the chain: leaves come from the archive's public read address, by SHA-256."""
import argparse
import csv
import fcntl
import hashlib
import json
import os
import shutil
import signal
import subprocess
import sys
import threading
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import plan

UA = {"User-Agent": "Rome Protocol rome@romeprotocol.com"}
LEAF_CAP = 1 << 20
FOLD_SIZE_BOUND = 405_000  # the bound of the design's section 6 rule 4 under BLAKE3 (the sidecar's own cap is 1 MiB)


def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def http_get(url, tries=5):
    last = None
    for i in range(tries):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60) as r:
                return r.read(LEAF_CAP + 1)
        except Exception as e:  # noqa: BLE001 - any failure is retried, the last one is raised
            last = e
            time.sleep(1 + i)
    raise RuntimeError(f"GET {url}: {last}")


def archive_path(root, kind, sha):
    return Path(root) / "archive" / kind / sha[:2] / sha


def put_archive(root, kind, src, sha):
    dst = archive_path(root, kind, sha)
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)


def write_csv(path, rows):
    if not rows:
        return
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)


FOLD_FIELDS = ["tag", "k", "wall_s", "rc", "bytes", "err"]


def append_csv(path, row):
    """One fold's row, written as the fold completes (a cut run keeps every row it got to)."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    new = not path.exists()
    with open(path, "a", newline="") as f:
        w = csv.DictWriter(f, fieldnames=FOLD_FIELDS, restval="")
        if new:
            w.writeheader()
        w.writerow(row)


def load_blocks(work):
    rows = [l.split("\t") for l in Path(work, "blocks.tsv").read_text().splitlines() if l]
    return [{"number": int(r[0]), "hash": r[1], "sha": r[2], "bytes": int(r[3])} for r in rows]


# ---- leaves ---------------------------------------------------------------------------------------------------------------------------

def cmd_leaves(a):
    names = [l.strip() for l in Path(a.names).read_text().splitlines() if l.strip()]
    blocks = plan.pick_blocks(names, a.chain_id, a.first)[: a.count]
    if len(blocks) < 2:
        sys.exit(f"FAIL: {len(blocks)} blocks from {a.first} in the list")
    base = a.base.rstrip("/")
    want_vk = a.program_vk.lower().removeprefix("0x")

    def one(b):
        m = json.loads(http_get(f"{base}/{b.name}"))
        if m.get("kind") != "leaf" or m.get("programVK") != want_vk:
            raise RuntimeError(f"{b.name}: not a leaf of the live program ({m.get('kind')}, {m.get('programVK')})")
        sha = m["proofSha256"]
        dst = archive_path(a.out, "leaf", sha)
        if not (dst.exists() and sha256_file(dst) == sha):
            body = http_get(f"{base}/leaf/{sha[:2]}/{sha}")
            if len(body) > LEAF_CAP or hashlib.sha256(body).hexdigest() != sha:
                raise RuntimeError(f"{b.name}: the leaf is not the bytes of {sha}")
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes(body)
        return {"number": b.number, "hash": b.hash, "sha": sha, "bytes": dst.stat().st_size}

    with ThreadPoolExecutor(12) as ex:
        rows = list(ex.map(one, blocks))
    Path(a.out).mkdir(parents=True, exist_ok=True)
    Path(a.out, "blocks.tsv").write_text("".join(f"{r['number']}\t{r['hash']}\t{r['sha']}\t{r['bytes']}\n" for r in rows))
    sizes = [r["bytes"] for r in rows]
    print(f"leaves: {len(rows)} blocks {rows[0]['number']}..{rows[-1]['number']}, {min(sizes)}..{max(sizes)} bytes, all checked by SHA-256")


# ---- folds ----------------------------------------------------------------------------------------------------------------------------

def fold_env(a):
    env = dict(os.environ)
    env.update({"CZE_ARCHIVE_DIR": str(Path(a.out) / "archive"), "CZE_FOLD_AGG_TOML": a.agg_toml, "CZE_PROVER_LOCK_WAIT": "600",
                "CZE_FOLD_TIMEOUT": a.fold_timeout})
    env.pop("CZE_ARCHIVE_READ_BASE", None)
    return env


def free_inputs(zk_fold, shape, hashes):
    out = subprocess.run([zk_fold, "free-inputs", shape], input="".join(h + "\n" for h in hashes), capture_output=True, text=True, check=True).stdout
    return plan.parse_plan(out)


def run_fold(a, env, f, resolve, tag):
    """One fold through prover/fold-one.sh, as the checkpointer calls it. Returns the CSV row and the fold's SHA-256 ('' on failure)."""
    out = Path(a.out) / "tmp" / f"{tag}-{f.k}.proof"
    out.parent.mkdir(parents=True, exist_ok=True)
    cmd = [str(Path(a.src) / "prover/fold-one.sh"), "--prover-lock", a.lock, "--free-a", f.free_a, "--free-b", f.free_b, str(out), resolve(f.a), resolve(f.b)]
    t0 = time.time()
    p = subprocess.run(cmd, env=env, capture_output=True, text=True)
    wall = time.time() - t0
    row = {"tag": tag, "k": f.k, "wall_s": round(wall, 4), "rc": p.returncode, "bytes": out.stat().st_size if out.exists() else 0}
    sha = ""
    if p.returncode == 0:
        sha = p.stdout.strip()
        if sha256_file(out) != sha:
            row["rc"] = 99
            sha = ""
        else:
            put_archive(a.out, "fold", out, sha)
            if a.keep:
                dst = Path(a.out) / "windows" / f"{tag}-fold{f.k}.proof"
                dst.parent.mkdir(parents=True, exist_ok=True)
                if f.k in a.keep_k:
                    shutil.copyfile(out, dst)
    else:
        row["err"] = " | ".join(p.stderr.strip().splitlines()[-3:])[:400]
    out.unlink(missing_ok=True)
    return row, sha


class Cut(BaseException):
    """SIGTERM or Ctrl-C during the folds: the rows and windows done so far are kept and the summary is written."""


def window_row(shape, w, real, rows, k, proof):
    sub = [r for r in rows if r["k"] <= k and r["rc"] == 0]
    return {"shape": shape, "window": w, "real_leaves": plan.real_in_window(real, w), "folds": len(sub), "ok": len(sub) == k,
            "total_s": round(sum(r["wall_s"] for r in sub), 2), "median_s": round(plan.median([r["wall_s"] for r in sub]), 4) if sub else None,
            "p99_s": round(plan.percentile([r["wall_s"] for r in sub], 0.99), 4) if sub else None,
            "max_s": round(max(r["wall_s"] for r in sub), 4) if sub else None,
            "proof_bytes": proof.stat().st_size, "over_size_bound": proof.stat().st_size > FOLD_SIZE_BOUND}


def cmd_folds(a):
    blocks = load_blocks(a.out)
    real = len(blocks)
    windows = sorted({int(x) for x in a.windows.split(",")})
    env = fold_env(a)
    summary, cut = [], False
    spath = Path(a.out) / "csv" / f"folds-summary-{a.shape}.json"

    def flush():
        spath.parent.mkdir(parents=True, exist_ok=True)
        spath.write_text(json.dumps(summary, indent=1))

    def on_signal(_sig, _frame):
        raise Cut()

    signal.signal(signal.SIGTERM, on_signal)
    runs = [(a.shape, max(windows), windows)] if a.shape == "chain" else [("balanced", n, [n]) for n in windows]
    a.keep = True
    try:
        for shape, n, keep in runs:
            hashes = plan.window_hashes([b["hash"] for b in blocks], n)
            leaf_sha = [blocks[i % real]["sha"] for i in range(n)]
            steps = free_inputs(a.zk_fold, shape, hashes)
            # fold index -> window it completes: a window's proof and row are kept the moment its fold is done
            done_at = {plan.chain_fold_for_window(w) if shape == "chain" else len(steps): w for w in keep}
            a.keep_k = set(done_at)
            folds, rows, failed = {}, [], False
            tag = f"{shape}-{n}"
            csv_path = Path(a.out) / "csv" / f"folds-{tag}.csv"
            csv_path.unlink(missing_ok=True)

            def resolve(op, folds=folds, leaf_sha=leaf_sha):
                kind, i = op.split(":")
                return f"leaf:{leaf_sha[int(i) - 1]}" if kind == "leaf" else f"fold:{folds[int(i)]}"

            try:
                for f in steps:
                    row, sha = run_fold(a, env, f, resolve, tag)
                    rows.append(row)
                    append_csv(csv_path, row)
                    if not sha:
                        failed = True
                        break
                    folds[f.k] = sha
                    w = done_at.get(f.k)
                    if w is not None:
                        src = Path(a.out) / "windows" / f"{tag}-fold{f.k}.proof"
                        dst = Path(a.out) / "windows" / f"{shape}-window-{w}.proof"
                        shutil.copyfile(src, dst)
                        summary.append(window_row(shape, w, real, rows, f.k, dst))
                        flush()
            except (Cut, KeyboardInterrupt):
                cut = True
            walls = [r["wall_s"] for r in rows if r["rc"] == 0]
            finished = {s_["window"] for s_ in summary if s_["shape"] == shape}
            for w in keep:
                if w not in finished:
                    err = "cut by a signal" if cut else (rows[-1].get("err") or f"rc {rows[-1]['rc']}") if rows else "no fold ran"
                    summary.append({"shape": shape, "window": w, "ok": False, "folds": len(walls), "error": err})
            flush()
            if walls:
                print(f"{tag}: {len(walls)} folds, median {plan.median(walls):.3f} s, p99 {plan.percentile(walls, 0.99):.3f} s, max {max(walls):.3f} s", flush=True)
            if cut:
                break
    finally:
        flush()
    print(json.dumps(summary))
    sys.exit(0 if not cut and all(s_.get("ok", False) for s_ in summary) else 1)


# ---- kinds swapped --------------------------------------------------------------------------------------------------------------------

def cmd_swap(a):
    blocks = load_blocks(a.out)
    env = fold_env(a)
    hashes = [b["hash"] for b in blocks[:3]]
    steps = free_inputs(a.zk_fold, "chain", hashes)
    leaf = [f"leaf:{b['sha']}" for b in blocks[:3]]
    a.keep, a.keep_k = False, set()
    zero = "0,0,0,0"
    row, f1 = run_fold(a, env, steps[0], lambda op: leaf[int(op.split(":")[1]) - 1], "swap-base")
    if not f1:
        sys.exit(f"FAIL: the base fold failed: {row}")
    acc2 = steps[1].free_b
    foreign = Path(a.src) / "prover/fixtures/stark-blake3/block1.stark"
    fsha = sha256_file(foreign)
    put_archive(a.out, "leaf", foreign, fsha)
    fold1 = f"fold:{f1}"
    cases = [
        ("a leaf where the accumulator (a fold) belongs", plan.Fold(2, leaf[0], leaf[2], zero, acc2), False),
        ("a fold where a leaf belongs", plan.Fold(2, fold1, fold1, zero, acc2), False),
        ("the operands the wrong way round (leaf, fold)", plan.Fold(2, leaf[2], fold1, acc2, zero), False),
        ("a leaf of another program", plan.Fold(2, fold1, f"leaf:{fsha}", zero, acc2), False),
        ("control: the fold in the right order", plan.Fold(2, fold1, leaf[2], zero, acc2), True),
    ]
    rows, ok = [], True
    for name, f, want_accepted in cases:
        r, sha = run_fold(a, env, f, lambda op: op, "swap")
        accepted = r["rc"] == 0
        good = accepted == want_accepted
        ok &= good
        rows.append({"case": name, "refused": not accepted, "expected": "accepted" if want_accepted else "refused", "as_expected": good, "rc": r["rc"], "detail": r.get("err", "")})
        print(f"swap: {name}: {'refused' if not accepted else 'accepted'} ({'as expected' if good else 'NOT AS EXPECTED'})", flush=True)
    write_csv(Path(a.out) / "csv" / "swap.csv", rows)
    sys.exit(0 if ok else 1)


# ---- leaves beside folds --------------------------------------------------------------------------------------------------------------

class Sampler:
    """nvidia-smi every 100 ms: epoch, memory used (MiB), utilisation (%)."""

    def __init__(self):
        self.rows, self.p = [], None

    def start(self):
        try:
            self.p = subprocess.Popen(["nvidia-smi", "--query-gpu=memory.used,utilization.gpu", "--format=csv,noheader,nounits", "-lms", "100"],
                                      stdout=subprocess.PIPE, text=True)
        except FileNotFoundError:
            return
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            try:
                m, u = line.strip().split(",")
                self.rows.append((time.time(), int(m), int(u)))
            except ValueError:
                pass

    def peak(self, t0, t1):
        v = [m for t, m, _ in self.rows if t0 <= t <= t1]
        return max(v) if v else None

    def stop(self):
        if self.p:
            self.p.terminate()


def leaf_prove(a, tag, i, lock_fd, inp=None):
    """One leaf proof under the prover lock, as the builder takes it. Returns the row; wait_s is the time to get the lock."""
    out = Path(a.out) / "tmp" / f"{tag}-leaf{i}.stark"
    out.parent.mkdir(parents=True, exist_ok=True)
    t0 = time.time()
    fcntl.flock(lock_fd, fcntl.LOCK_EX)
    t1 = time.time()
    try:
        p = subprocess.run(["cargo-zisk", "remote", "prove", "-e", a.elf, "-i", inp or a.input, "-o", str(out), "--timeout", "1800"], capture_output=True, text=True)
    finally:
        t2 = time.time()
        fcntl.flock(lock_fd, fcntl.LOCK_UN)
    row = {"tag": tag, "i": i, "t0": round(t0, 3), "t1": round(t1, 3), "t2": round(t2, 3), "wait_s": round(t1 - t0, 4), "prove_s": round(t2 - t1, 4),
           "total_s": round(t2 - t0, 4), "rc": p.returncode, "bytes": out.stat().st_size if out.exists() else 0}
    out.unlink(missing_ok=True)
    return row


def phase_rows(path, rows):
    write_csv(path, rows)


def cmd_beside(a):
    blocks = load_blocks(a.out)
    real = len(blocks)
    env = fold_env(a)
    a.keep, a.keep_k = False, set()
    sampler = Sampler()
    sampler.start()
    time.sleep(1)
    idle = sampler.peak(time.time() - 1, time.time())
    lock_fd = os.open(a.lock, os.O_RDWR | os.O_CREAT, 0o644)
    leaves, summary = [], []

    def folds_for(k, n_leaves, need=None):
        need = need or max(2, n_leaves * (k + 1) + 1)
        hashes = plan.window_hashes([b["hash"] for b in blocks], need)
        leaf_sha = [blocks[i % real]["sha"] for i in range(need)]
        return free_inputs(a.zk_fold, "chain", hashes), leaf_sha

    def mk_resolve(folds, leaf_sha):
        def resolve(op):
            kind, i = op.split(":")
            return f"leaf:{leaf_sha[int(i) - 1]}" if kind == "leaf" else f"fold:{folds[int(i)]}"
        return resolve

    # warm: one leaf, so the first timed one does not pay the worker's first start
    leaf_prove(a, "warm", 0, lock_fd)

    def phase(name, k, mode, n_leaves, inp=None):
        # A race folds back to back for as long as the leaves last (a chain of up to 2,400 leaves is 2,399 folds).
        steps, leaf_sha = folds_for(k, n_leaves, 2400 if mode == "race" else None)
        folds, frows, lrows = {}, [], []
        resolve = mk_resolve(folds, leaf_sha)
        idx = [0]
        stop = threading.Event()

        def next_fold():
            """Runs the next fold; returns its row, or None when the plan is used up or a fold failed (the next one would lack its input)."""
            if idx[0] >= len(steps) or (frows and frows[-1]["rc"] != 0):
                return None
            f = steps[idx[0]]
            idx[0] += 1
            row, sha = run_fold(a, env, f, resolve, name)
            frows.append(row)
            if sha:
                folds[f.k] = sha
            return row

        def folder():
            while not stop.is_set() and next_fold() is not None:
                pass

        t_start = time.time()
        if mode == "race":
            th = threading.Thread(target=folder)
            th.start()
        for i in range(1, n_leaves + 1):
            tick = time.time()
            lrows.append(leaf_prove(a, name, i, lock_fd, inp))
            if lrows[-1]["rc"] != 0:
                break
            if mode == "serial":
                for _ in range(k + 1):
                    if next_fold() is None:
                        break
                if frows and frows[-1]["rc"] != 0:
                    break
            elif mode == "race":
                time.sleep(max(0.0, a.interval - (time.time() - tick)))
        stop.set()
        if mode == "race":
            th.join()
        t_end = time.time()
        write_csv(Path(a.out) / "csv" / f"beside-{name}-leaves.csv", lrows)
        write_csv(Path(a.out) / "csv" / f"beside-{name}-folds.csv", frows)
        ok = [r for r in lrows if r["rc"] == 0]
        fk = [r["wall_s"] for r in frows if r["rc"] == 0]
        wait_max = round(max(r["wait_s"] for r in ok), 3) if ok else None
        fold_max = round(max(fk), 3) if fk else None
        s = {"phase": name, "mode": mode, "k": k, "leaves": len(ok), "leaf_failed": len(lrows) - len(ok), "stopped_early": len(lrows) < n_leaves,
             "input_bytes": os.path.getsize(inp or a.input), "input_is_probe": sha256_file(inp or a.input) == sha256_file(a.input),
             "leaf_p50_s": round(plan.median([r["prove_s"] for r in ok]), 3) if ok else None,
             "leaf_p99_s": round(plan.percentile([r["prove_s"] for r in ok], 0.99), 3) if ok else None,
             "leaf_wait_max_s": wait_max,
             "leaf_wait_p50_s": round(plan.median([r["wait_s"] for r in ok]), 3) if ok else None,
             "folds": len(fk), "fold_failed": len(frows) - len(fk), "fold_median_s": round(plan.median(fk), 3) if fk else None,
             "fold_max_s": fold_max, "gpu_peak_mib": sampler.peak(t_start, t_end)}
        if mode == "race":
            # The row's claim: a leaf due during a fold waits at most one fold.
            s["leaf_waits_at_most_one_fold"] = wait_max is not None and fold_max is not None and wait_max <= fold_max
        summary.append(s)
        print(json.dumps(s), flush=True)
        if mode == "race":
            print(f"{name}: leaf wait max {wait_max} s against fold max {fold_max} s: {'at most one fold' if s['leaf_waits_at_most_one_fold'] else 'MORE THAN ONE FOLD'}", flush=True)

    phase("alone", 0, "alone", a.leaves)
    for k in [int(x) for x in a.ks.split(",")]:
        phase(f"serial-k{k}", k, "serial", a.leaves)
    # One leaf right after a fold with the sampler on: the heaviest real input there is (--heavy-input, else the probe), its GPU memory peak in the row.
    phase("heavy-k1", 1, "serial", a.heavy_leaves, a.heavy_input or None)
    if summary[-1]["input_is_probe"]:
        print("heavy-k1: its input is the probe, a light block: the memory of a HEAVY leaf right after a fold is NOT measured (pass M2B_HEAVY)", flush=True)
    phase("race-k1", 1, "race", a.race_leaves)
    sampler.stop()
    Path(a.out, "csv").mkdir(parents=True, exist_ok=True)
    Path(a.out, "csv", "beside-summary.json").write_text(json.dumps({"idle_loaded_mib": idle, "phases": summary}, indent=1))
    sys.exit(0 if all(s["leaf_failed"] == 0 and s["fold_failed"] == 0 and not s["stopped_early"] for s in summary) else 1)


# ---- soundness terms ------------------------------------------------------------------------------------------------------------------

FOLD_EVIDENCE = ("a fold is accepted through zisk_verifier::verify (sidecar/src/fold.rs:55; fold_outputs in fold/tests/real_fold.rs), which picks the verifier by the "
                 "proof's family and compressed flag (verifier/src/verifier.rs:291-306 at ZisK 64a1f16): a BLAKE3 fold goes to blake3/vadcop_final.rs, with only the root "
                 "changed, so the soundness level verifyFold gets for a fold is vadcop_final's; the setup writes no starkinfo into the recurser's folder "
                 "(recurser/src/setup/proving_key.rs:235-236)")


def fold_starkinfo(a):
    """Returns (evidence, the recurser's own usable starkinfo files with their levels, its starkinfo files that cannot be read). The setup is not expected
    to write any starkinfo into the recurser's folder, so the folder is checked at run time: with none, the level is vadcop_final's (FOLD_EVIDENCE); with
    readable ones, theirs; a file that cannot be read, or no recurser folder to look in, leaves the level unknown."""
    rec = Path(a.setup_home) / "recurser" if a.setup_home else None
    if rec is None or not rec.is_dir():
        return None, [], ["no recurser folder under the setup home"]
    own, unread = [], []
    for p in sorted(rec.rglob("*starkinfo*")):
        if not p.is_file():
            continue
        rel = str(p.relative_to(a.setup_home))
        try:
            info = json.loads(p.read_text())
            if not isinstance(info["starkStruct"]["numQueries"], int) or "security" not in info:
                raise ValueError("not a single-stage starkinfo")
            own.append({"file": rel, "level_bits": round(plan.level_bits(info)["level"], 1)})
        except (ValueError, KeyError, TypeError, OSError):
            unread.append(rel)
    if own:
        return "the recurser's own starkinfo files are used", own, unread
    return (None if unread else FOLD_EVIDENCE), own, unread


def cmd_bits(a):
    rows, skipped, no_evmap = [], [], []
    root = Path(a.proving_key).resolve()
    for p in sorted(root.rglob("*.starkinfo.json")):
        info = json.loads(p.read_text())
        # vadcop_final_compressed chains several stages (lists of queries and grinding bits): it is not on the path of a live leaf or of a fold.
        if "security" not in info or not isinstance(info["starkStruct"]["numQueries"], int):
            skipped.append(p.name)
            continue
        try:
            lv = plan.level_bits(info)
        except ValueError as e:
            no_evmap.append(f"{p.name}: {e}")
            continue
        s = info["starkStruct"]
        c = plan.commit_bits(info)
        rows.append({"file": str(p.relative_to(root)), "rate_log2": s["nBitsExt"] - s["nBits"], "domain_log2": s["nBitsExt"], "queries": s["numQueries"],
                     "grinding": s["grindingBitsQueries"], "delta": round(info["security"]["proximityParameter"], 4), "m": c["m"], "batch": c["batch"],
                     "query_bits": round(lv["query"], 1), "commit_bits": round(lv["commit"], 1), "level_bits": round(lv["level"], 1)})
    if not rows:
        sys.exit(f"FAIL: no usable starkinfo files under {a.proving_key}: {no_evmap}")
    write_csv(Path(a.out) / "csv" / "starkinfo-bits.csv", rows)
    vg = [r for r in rows if r["file"].endswith("vadcop_final.starkinfo.json")]
    leaf_min = min(r["level_bits"] for r in rows)
    evidence, own, unread = fold_starkinfo(a)
    fold_level = min(o["level_bits"] for o in own) if own else (vg[0]["level_bits"] if vg and evidence else None)
    res = {"files": len(rows), "skipped": skipped, "no_evmap": no_evmap, "leaf_levels_min": leaf_min, "leaf_levels_max": max(r["level_bits"] for r in rows),
           "query_min": min(r["query_bits"] for r in rows), "commit_min": min(r["commit_bits"] for r in rows), "fold_level": fold_level,
           "fold_starkinfo_evidence": evidence, "recurser_starkinfo_files": own, "recurser_starkinfo_unreadable": unread, "fold_at_least_leaf_min": fold_level is not None and fold_level >= leaf_min,
           "bound": "BCIKS20 theorem 1.2 proximity gap with the batched-FRI factor l = len(evMap) (correlated agreement over a curve of degree l)"}
    Path(a.out, "csv", "starkinfo-bits.json").write_text(json.dumps(res, indent=1))
    print(json.dumps(res))
    sys.exit(0 if not no_evmap and res["fold_at_least_leaf_min"] else 1)


# ---- the folder the tests read ----------------------------------------------------------------------------------------------------------

def cmd_folder(a):
    """hashes.txt, keys.txt, fold-<n>.proof and leaf-1.proof, in the shape fold/tests/real_fold.rs reads, from what `leaves` and `folds` left."""
    blocks = load_blocks(a.out)
    windows = [int(x) for x in a.windows.split(",")]
    dest = Path(a.dest)
    dest.mkdir(parents=True, exist_ok=True)
    hashes = plan.window_hashes([b["hash"] for b in blocks], a.hashes)
    (dest / "hashes.txt").write_text("".join(h + "\n" for h in hashes))
    (dest / "keys.txt").write_text(f"programVK={a.program_vk.removeprefix('0x')}\nrootC={a.root_c.removeprefix('0x')}\nfoldRoot={a.fold_root.removeprefix('0x')}\nfirst={blocks[0]['number']}\n")
    shutil.copyfile(archive_path(a.out, "leaf", blocks[0]["sha"]), dest / "leaf-1.proof")
    got = []
    for n in windows:
        src = Path(a.out) / "windows" / f"{a.shape}-window-{n}.proof"
        if src.exists():
            shutil.copyfile(src, dest / f"fold-{n}.proof")
            got.append(n)
    print(f"folder {dest}: {a.hashes} hashes, folds {got}")
    sys.exit(0 if got else 1)


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)

    def common(p):
        p.add_argument("--out", required=True)
        return p

    p = common(sub.add_parser("leaves"))
    p.add_argument("--base", required=True)
    p.add_argument("--names", required=True)
    p.add_argument("--chain-id", type=int, default=770101)
    p.add_argument("--first", type=int, required=True)
    p.add_argument("--count", type=int, default=100000)
    p.add_argument("--program-vk", required=True)
    p.set_defaults(f=cmd_leaves)

    def fold_args(p):
        p.add_argument("--src", required=True)
        p.add_argument("--zk-fold", required=True)
        p.add_argument("--agg-toml", required=True)
        p.add_argument("--lock", required=True)
        p.add_argument("--fold-timeout", default="300")

    p = common(sub.add_parser("folds"))
    fold_args(p)
    p.add_argument("--shape", choices=["chain", "balanced"], required=True)
    p.add_argument("--windows", required=True)
    p.set_defaults(f=cmd_folds)

    p = common(sub.add_parser("swap"))
    fold_args(p)
    p.set_defaults(f=cmd_swap)

    p = common(sub.add_parser("beside"))
    fold_args(p)
    p.add_argument("--elf", required=True)
    p.add_argument("--input", required=True)
    p.add_argument("--leaves", type=int, default=100)
    p.add_argument("--ks", default="1,2")
    p.add_argument("--race-leaves", type=int, default=60)
    p.add_argument("--heavy-input", default="")
    p.add_argument("--heavy-leaves", type=int, default=5)
    p.add_argument("--interval", type=float, default=7.0)
    p.set_defaults(f=cmd_beside)

    p = common(sub.add_parser("folder"))
    p.add_argument("--dest", required=True)
    p.add_argument("--shape", choices=["chain", "balanced"], required=True)
    p.add_argument("--windows", required=True)
    p.add_argument("--hashes", type=int, required=True)
    p.add_argument("--program-vk", required=True)
    p.add_argument("--root-c", required=True)
    p.add_argument("--fold-root", required=True)
    p.set_defaults(f=cmd_folder)

    p = common(sub.add_parser("bits"))
    p.add_argument("--proving-key", required=True)
    p.add_argument("--setup-home", default="")
    p.set_defaults(f=cmd_bits)

    a = ap.parse_args()
    a.f(a)


if __name__ == "__main__":
    main()
