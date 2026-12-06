#!/usr/bin/env python3
"""The probe contract of the node's chain test: calls one precompile and reports what came back, so that the chain test can read the answer, the failure
and the gas boundary of 0x12 and 0x13 from the EVM itself.

Calldata: address byte (1) || gas for the call (8, big endian) || the precompile's input. It returns four words: the call's success flag, the size of the
return data, the gas spent between the two GAS readings that surround the call (a constant plus the call's own cost), and the first return word (zero when
there is none). It stores the success flag, the size, the first return word and the gas in slots 0, 1, 2 and 3.

`python3 probe.py code` prints the runtime code in hex; `python3 -m unittest tests/test_probe.py` runs it on a tiny EVM that knows only the opcodes used here.
"""
import sys

OPS = {"STOP": 0x00, "SUB": 0x03, "GAS": 0x5A, "SHR": 0x1C, "CALLDATALOAD": 0x35, "CALLDATASIZE": 0x36, "CALLDATACOPY": 0x37, "RETURNDATASIZE": 0x3D,
       "RETURNDATACOPY": 0x3E, "POP": 0x50, "MLOAD": 0x51, "MSTORE": 0x52, "SSTORE": 0x55, "CALL": 0xF1, "RETURN": 0xF3}


def assemble(program: list[tuple]) -> bytes:
    out = bytearray()
    for item in program:
        op = item[0]
        if op.startswith("PUSH"):
            n = int(op[4:])
            out.append(0x5F + n)
            out.extend(item[1].to_bytes(n, "big"))
        elif op.startswith("DUP"):
            out.append(0x7F + int(op[3:]))
        elif op.startswith("SWAP"):
            out.append(0x8F + int(op[4:]))
        else:
            out.append(OPS[op])
    return bytes(out)


PROGRAM = [
    ("PUSH1", 9), ("CALLDATASIZE",), ("SUB",),                       # n = size - 9
    ("DUP1",), ("PUSH1", 9), ("PUSH1", 0), ("CALLDATACOPY",),        # mem[0..n) = the precompile's input
    ("PUSH1", 0), ("CALLDATALOAD",), ("PUSH1", 0xF8), ("SHR",),      # a = the address byte
    ("PUSH1", 1), ("CALLDATALOAD",), ("PUSH1", 0xC0), ("SHR",),      # L = the gas for the call
    ("GAS",),                                                        # g0
    ("PUSH1", 0), ("PUSH1", 0), ("DUP6",),                           # retSize, retOffset, argsSize = n
    ("PUSH1", 0), ("PUSH1", 0), ("DUP8",), ("DUP8",),                # argsOffset, value, address a, gas L
    ("CALL",),
    ("SWAP1",), ("GAS",), ("SWAP1",), ("SUB",),                      # g0 - g1
    ("PUSH1", 0x40), ("MSTORE",),                                    # mem[0x40] = the gas spent
    ("PUSH1", 0), ("MSTORE",),                                       # mem[0] = success
    ("POP",), ("POP",), ("POP",),
    ("RETURNDATASIZE",), ("PUSH1", 0x20), ("MSTORE",),               # mem[0x20] = the return data size
    ("PUSH1", 0), ("PUSH1", 0x60), ("MSTORE",),                      # mem[0x60] = 0, then the return data over it
    ("RETURNDATASIZE",), ("PUSH1", 0), ("PUSH1", 0x60), ("RETURNDATACOPY",),
    ("PUSH1", 0), ("MLOAD",), ("PUSH1", 0), ("SSTORE",),
    ("PUSH1", 0x20), ("MLOAD",), ("PUSH1", 1), ("SSTORE",),
    ("PUSH1", 0x60), ("MLOAD",), ("PUSH1", 2), ("SSTORE",),
    ("PUSH1", 0x40), ("MLOAD",), ("PUSH1", 3), ("SSTORE",),
    ("PUSH1", 0x80), ("PUSH1", 0), ("RETURN",),
]


def code() -> bytes:
    return assemble(PROGRAM)


def calldata(addr: int, gas: int, data: bytes) -> bytes:
    return bytes([addr]) + gas.to_bytes(8, "big") + data


def run(code: bytes, cd: bytes, call):
    """A tiny EVM for the opcodes above. `call(address, gas, input)` answers (success, return data). Returns (output, storage)."""
    stack: list[int] = []
    mem = bytearray()
    storage: dict[int, int] = {}
    last = b""
    pc = 0
    gas_left = [1_000_000]

    def touch(end: int):
        if end > len(mem):
            mem.extend(b"\0" * (end - len(mem)))

    def pop():
        return stack.pop()

    while pc < len(code):
        op = code[pc]
        pc += 1
        if 0x60 <= op <= 0x7F:
            n = op - 0x5F
            stack.append(int.from_bytes(code[pc:pc + n], "big"))
            pc += n
        elif 0x80 <= op <= 0x8F:
            stack.append(stack[-(op - 0x7F)])
        elif 0x90 <= op <= 0x9F:
            n = op - 0x8F
            stack[-1], stack[-1 - n] = stack[-1 - n], stack[-1]
        elif op == OPS["GAS"]:
            gas_left[0] -= 2
            stack.append(gas_left[0])
        elif op == OPS["SUB"]:
            a, b = pop(), pop()
            stack.append((a - b) % 2**256)
        elif op == OPS["SHR"]:
            shift, value = pop(), pop()
            stack.append(value >> shift)
        elif op == OPS["CALLDATALOAD"]:
            off = pop()
            stack.append(int.from_bytes(cd[off:off + 32].ljust(32, b"\0"), "big"))
        elif op == OPS["CALLDATASIZE"]:
            stack.append(len(cd))
        elif op == OPS["CALLDATACOPY"]:
            dest, off, size = pop(), pop(), pop()
            touch(dest + size)
            mem[dest:dest + size] = cd[off:off + size].ljust(size, b"\0")
        elif op == OPS["RETURNDATASIZE"]:
            stack.append(len(last))
        elif op == OPS["RETURNDATACOPY"]:
            dest, off, size = pop(), pop(), pop()
            assert off + size <= len(last), "returndatacopy out of range"
            touch(dest + size)
            mem[dest:dest + size] = last[off:off + size]
        elif op == OPS["POP"]:
            pop()
        elif op == OPS["MLOAD"]:
            off = pop()
            touch(off + 32)
            stack.append(int.from_bytes(mem[off:off + 32], "big"))
        elif op == OPS["MSTORE"]:
            off, value = pop(), pop()
            touch(off + 32)
            mem[off:off + 32] = value.to_bytes(32, "big")
        elif op == OPS["SSTORE"]:
            key, value = pop(), pop()
            storage[key] = value
        elif op == OPS["CALL"]:
            gas, addr, value, aoff, asize, roff, rsize = (pop() for _ in range(7))
            assert value == 0 and roff == 0 and rsize == 0
            touch(aoff + asize)
            ok, last = call(addr, gas, bytes(mem[aoff:aoff + asize]))
            gas_left[0] -= 100
            stack.append(1 if ok else 0)
            if not ok:
                last = b""
        elif op == OPS["RETURN"]:
            off, size = pop(), pop()
            touch(off + size)
            assert not stack, f"stack not empty at RETURN: {stack}"
            return bytes(mem[off:off + size]), storage
        else:
            raise AssertionError(f"opcode {op:#x} at {pc - 1}")
    raise AssertionError("ran off the end")


if __name__ == "__main__":
    if sys.argv[1:] == ["code"]:
        print(code().hex())
    else:
        sys.exit(__doc__)
