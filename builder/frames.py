"""Type 0x06 (EIP-8141 frame) transactions, as far as the builder needs them: the sender, which is the transaction's own field (a frame transaction has no
signature to recover), and the gas it may use, which the pool's order and the block's budget are worked out from.

It reads the bytes by the frame crate's `decode`, rule for rule and error for error (that crate's vector file is replayed in tests/test_frames.py). It differs
in one way, and only toward being more permissive: it does not apply the static rules or the profile (a frame count of 0, a state limit, a blob hash), which the
node decides."""

import re

FRAME_TX_TYPE = 0x06
MAX_FRAMES = 64
INTRINSIC, PER_FRAME, VALUE_COST, STANDARD_TOKEN, FLOOR_TOKEN = 12_000, 475, 6_000, 4, 10
MAX_U64 = (1 << 64) - 1


class FrameTxError(ValueError):
    """`code` is the frame crate's error name: "WrongType", "Rlp(Truncated)", "InvalidMode", ..."""

    def __init__(self, code: str):
        super().__init__(f"not a frame transaction this chain can read: {code}")
        self.code = code


def _rlp_error(name: str) -> FrameTxError:
    return FrameTxError(f"Rlp({name})")


def _item(buf: bytes) -> tuple:
    """(is a list, the payload, what follows) of the strict canonical RLP item at the front of `buf`."""
    if not buf:
        raise _rlp_error("Truncated")
    first = buf[0]
    if first < 0x80:
        return False, buf[:1], buf[1:]
    is_list = first >= 0xC0
    if first <= 0xB7 or 0xC0 <= first <= 0xF7:
        header, length = 1, first - (0xC0 if is_list else 0x80)
    else:
        n = first - (0xF7 if is_list else 0xB7)
        if len(buf) - 1 < n:
            raise _rlp_error("Truncated")
        size = buf[1:1 + n]
        if size[0] == 0:
            raise _rlp_error("NonCanonicalLength")
        length = int.from_bytes(size, "big")
        if length < 56:
            raise _rlp_error("NonCanonicalLength")
        header = 1 + n
    if len(buf) < header or length > len(buf) - header:
        raise _rlp_error("Truncated")
    payload = buf[header:header + length]
    if not is_list and first == 0x81 and payload[0] < 0x80:
        raise _rlp_error("NonCanonicalLength")
    return is_list, payload, buf[header + length:]


class _Cursor:
    def __init__(self, buf: bytes):
        self.buf = buf

    def _next(self) -> tuple:
        if not self.buf:
            raise _rlp_error("WrongShape")
        is_list, payload, self.buf = _item(self.buf)
        return is_list, payload

    def string(self) -> bytes:
        is_list, payload = self._next()
        if is_list:
            raise _rlp_error("WrongShape")
        return payload

    def list(self) -> bytes:
        is_list, payload = self._next()
        if not is_list:
            raise _rlp_error("WrongShape")
        return payload

    def integer(self) -> bytes:
        s = self.string()
        if s[:1] == b"\x00":
            raise _rlp_error("NonCanonicalInt")
        return s

    def u64(self):
        """At most 64 bits; None when it has more bytes than that."""
        s = self.integer()
        return None if len(s) > 8 else int.from_bytes(s, "big")

    def u256(self) -> int:
        s = self.integer()
        if len(s) > 32:
            raise _rlp_error("TooLong")
        return int.from_bytes(s, "big")

    def end(self) -> None:
        if self.buf:
            raise _rlp_error("WrongShape")


class Frame:
    __slots__ = ("mode", "flags", "target", "exec_limit", "state_limit", "value", "data")

    def __init__(self, mode, flags, target, exec_limit, state_limit, value, data):
        self.mode, self.flags, self.target, self.exec_limit, self.state_limit, self.value, self.data = mode, flags, target, exec_limit, state_limit, value, data


class FrameTx:
    def __init__(self, chain_id, nonce, sender, frames, max_fee, max_priority_fee_per_gas):
        self.chain_id, self.nonce, self.sender, self.frames, self.max_fee, self.max_priority_fee_per_gas = chain_id, nonce, sender, frames, max_fee, max_priority_fee_per_gas


def _frame(c: _Cursor) -> Frame:
    mode = c.u64()
    if mode is None or mode > 3:
        raise FrameTxError("InvalidMode")
    flags = c.u64()
    if flags is None or flags > 7:
        raise FrameTxError("InvalidFlags")
    target = c.string()
    if len(target) not in (0, 20):
        raise _rlp_error("WrongShape")
    limits = _Cursor(c.list())
    exec_limit = limits.u64()
    if exec_limit is None:
        raise FrameTxError("TotalFrameGasOverflow")
    state_limit = limits.u64()
    if state_limit is None:
        raise FrameTxError("TotalFrameGasOverflow")
    limits.end()
    value = c.u256()
    data = c.string()
    c.end()
    return Frame(mode, flags, "0x" + target.hex() if target else None, exec_limit, state_limit, value, data)


def decode(envelope: bytes) -> FrameTx:
    """Decodes `0x06 || rlp(payload)`. Raises a FrameTxError named as the frame crate names its errors."""
    if envelope[:1] != bytes([FRAME_TX_TYPE]):
        raise FrameTxError("WrongType")
    is_list, payload, rest = _item(envelope[1:])
    if rest:
        raise _rlp_error("TrailingBytes")
    if not is_list:
        raise _rlp_error("WrongShape")
    p = _Cursor(payload)
    chain_id = p.u256()
    keys = _Cursor(p.list())
    while keys.buf:
        keys.integer()
    nonce = p.u64()
    if nonce is None:
        raise FrameTxError("NonceTooHigh")
    sender = p.string()
    if len(sender) != 20:
        raise _rlp_error("WrongShape")
    frames_list, fees, blobs = _Cursor(p.list()), _Cursor(p.list()), _Cursor(p.list())
    p.end()
    frames = []
    while frames_list.buf:
        if len(frames) == MAX_FRAMES:
            raise FrameTxError("FrameCount")
        frames.append(_frame(_Cursor(frames_list.list())))
    max_fee, max_priority = fees.u256(), fees.u256()
    fees.end()
    while blobs.buf:
        blobs.string()
    return FrameTx(chain_id, nonce, "0x" + sender.hex(), frames, max_fee, max_priority)


def sender_of(envelope: bytes) -> str:
    """The sender field of a frame transaction, lowercase `0x` hex. Nothing is recovered from a signature."""
    return decode(envelope).sender


def sender_if_frame(raw_hex) -> "str | None":
    """The sender of a raw transaction (a `0x` hex string) that is a frame transaction; None for a transaction of any other type, and for no transaction."""
    if not isinstance(raw_hex, str) or not raw_hex[2:4].lower() == "06" or len(raw_hex) % 2:
        return None
    return sender_of(bytes.fromhex(raw_hex[2:]))


class Anchors:
    def __init__(self, intrinsic, floor, standard, max_gas):
        self.intrinsic, self.floor, self.standard, self.max_gas = intrinsic, floor, standard, max_gas


def _tokens(data: bytes) -> int:
    return sum(1 if byte == 0 else 4 for byte in data)


def anchors(sender: str, frames: list) -> Anchors:
    """The gas anchors from the fields alone, in one dimension (the frame crate's `anchors`). `max_gas` is the most the transaction may use and must fit the block."""
    weight = data_bytes = values = exec_sum = 0
    for f in frames:
        weight += _tokens(f.data[:64]) + 4 * len(f.data[64:]) if f.mode == 3 else _tokens(f.data)
        data_bytes += len(f.data)
        if f.target is not None and f.value != 0 and f.target != sender:
            values += VALUE_COST
        exec_sum += f.exec_limit
    base = INTRINSIC + len(frames) * PER_FRAME + values
    intrinsic, floor = base + STANDARD_TOKEN * weight, base + FLOOR_TOKEN * 4 * data_bytes
    standard = intrinsic + exec_sum
    top = max(standard, floor)
    if top > MAX_U64:
        raise FrameTxError("Overflow")
    return Anchors(intrinsic, floor, standard, top)


def _small(v, what: str) -> int:
    """A frame's mode or flags: the node writes them as JSON numbers; a hex quantity is read too."""
    if isinstance(v, int) and not isinstance(v, bool) and v >= 0:
        return v
    return _quantity(v, what)


def _quantity(v, what: str) -> int:
    if isinstance(v, str) and re.fullmatch(r"0x(0|[1-9a-fA-F][0-9a-fA-F]*)", v):
        return int(v, 16)
    raise ValueError(f"{what} is not a quantity")


def frames_of_json(t: dict) -> list:
    """The frames of a frame transaction as the node's JSON gives them: `mode` and `flags` (JSON numbers, or quantities), `target`, `gasLimit` and `stateGasLimit` (quantities), `value` (a quantity) and `data`."""
    out = []
    for f in t.get("frames") or []:
        target = f.get("target")
        out.append(Frame(_small(f.get("mode"), "a frame's mode"), _small(f.get("flags", 0), "a frame's flags"), target.lower() if target else None,
                         _quantity(f.get("gasLimit", "0x0"), "a frame's gas limit"), _quantity(f.get("stateGasLimit", "0x0"), "a frame's state gas limit"),
                         _quantity(f.get("value", "0x0"), "a frame's value"), bytes.fromhex(f.get("data", "0x")[2:])))
    return out
