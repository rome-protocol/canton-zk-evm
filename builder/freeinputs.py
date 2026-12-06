"""The free inputs of a fold, from `zk-fold free-inputs chain` (fold/SPEC.md section 10). ZisK refuses a fold side that does not have exactly four, so the
fold client (prover/fold-one.sh) takes them as `--free-a` and `--free-b`. For a left chain, fold k joins `fold:k-1` (or `leaf:1`) and `leaf:k+1`: the left side's
are zeros and the right side's are the accumulator after leaf k. They depend on the window's block hashes up to leaf k+1 only, so a window that is still open has them."""
import re, subprocess

FOUR = re.compile(r"^[0-9]+(,[0-9]+){3}$")


class FreeInputsError(Exception):
    pass


def run_with_input(argv: list, text: str, timeout: float) -> tuple:
    try:
        done = subprocess.run(argv, input=text, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return 124, "", f"did not finish in {timeout:g} s"
    except OSError as e:
        return 127, "", str(e)
    return done.returncode, done.stdout, done.stderr


def last_fold(output: str, count: int) -> tuple:
    """(free_a, free_b) of the last fold of a chain over `count` hashes, from the command's rows `<k> <a> <b> <free a> <free b>`."""
    rows = [line.split() for line in output.splitlines() if line.strip()]
    if len(rows) != count - 1 or not rows or any(len(r) != 5 for r in rows):
        raise FreeInputsError(f"zk-fold gave {len(rows)} rows for {count} blocks")
    k, a, b, free_a, free_b = rows[-1]
    expect_a = "leaf:1" if count == 2 else f"fold:{count - 2}"
    if (k, a, b) != (str(count - 1), expect_a, f"leaf:{count}") or not FOUR.match(free_a) or not FOUR.match(free_b):
        raise FreeInputsError(f"zk-fold's last row is not the chain's fold {count - 1}: {' '.join(rows[-1])[:200]}")
    return free_a, free_b


class FreeInputs:
    """`cmd free-inputs chain` reads the window's hashes, one a line, on standard input. Called with the hashes of leaves 1..m (m >= 2), it gives the free inputs of fold m-1."""

    def __init__(self, cmd: list, run=run_with_input, timeout: float = 60.0):
        self.cmd, self.run, self.timeout = list(cmd), run, timeout

    def __call__(self, hashes: list) -> tuple:
        if len(hashes) < 2:
            raise FreeInputsError("a fold needs two blocks")
        code, out, err = self.run([*self.cmd, "free-inputs", "chain"], "".join(h + "\n" for h in hashes), self.timeout)
        if code != 0:
            raise FreeInputsError(f"zk-fold failed (exit {code}): {(err.strip() or out.strip())[-300:]}")
        return last_fold(out, len(hashes))
