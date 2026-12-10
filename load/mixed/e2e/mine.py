#!/usr/bin/env python3
"""Builds a block every second or two on the node that network/reth/launch.sh started (mldsa-e2e.sh), taking what the pool holds, until the file STOP exists.
Uses the differential run's own driver for the node (tests/frames/differential/diff.py): the same forkchoice update with attributes and getPayload as the run makes.
  mine.py STATE_DIR STOP_FILE      (the ports are launch.sh's: RETH_HTTP_PORT, RETH_WS_PORT, RETH_ENGINE_PORT)"""
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path[:0] = [str(ROOT / "tests" / "frames" / "differential"), str(ROOT / "builder")]
import diff  # noqa: E402

node = diff.Node(Path(sys.argv[1]))
stop = Path(sys.argv[2])
while not stop.exists():
    node.build_pool([], int(node.head()["timestamp"], 16) + diff.TIME_STEP)
    time.sleep(1)
