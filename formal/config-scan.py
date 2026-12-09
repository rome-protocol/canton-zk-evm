#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 Rome Protocol
"""Refuses configuration-dependent Rust in a file the proof is about (formal/README.md, "What the translation is of").

formal/translate.sh translates guest/mldsa/src/lib.rs and sidecar/src/select.rs with no features, in the dev profile, for the host. The node, the sidecar and the
guest build the same files with other features (ostia-mldsa with `config`), in the release profile, and the guest for riscv64, and the explorer's browser module
builds select.rs for wasm32. Rust written to mean one thing in one of those configurations and another in the next would make the proof about code that does not
run, so the proved files must hold none of it: no conditional compilation (cfg, cfg_attr, cfg!, cfg_select!), nothing that reads the profile (debug_assertions,
debug_assert*), the target (target_*, size_of, align_of, offset_of, native byte order, inline assembly, feature detection), the build environment (env!,
option_env!, file!, line!, column!, module_path!) or another file (include*!), and no catching of a panic (the node unwinds, the guest does not).

A file of guest/frames-proved/ (the crate that holds only the proved files) is also refused when it has a `macro_rules`, an array length that is not an integer literal,
a const generic parameter, a block as a generic argument, a const item whose value is not an integer literal (or its own type's constructor over an array of them, with no call), or a generic
argument that names a constant (the name of a const item of the file, whatever it is written like, or a name written like one, such as `LEN` or `usize::BITS`): so a const generic argument is an integer literal, and no named
constant is computed by the type checker.

Scope: this reads the one file it is given. It does not read the other files that are compiled together with it in the builds that run it, and it does not
translate for another target; those are outside what the check covers today (formal/README.md).

Usage: config-scan.py <pinned list: formal/CONFIG> <name of the file in the repository> <the file to read>
The scan reads Rust tokens, with comments, strings and character literals skipped, as the compiler reads them. A token that is a name of the list below, anywhere, is
refused, so that `use core::env as e` is refused as well as `env!("X")`. The only lines excused are the exact attribute lines of the pinned list, each with the exact
line after it, on the top level of the file, each at most as many times as the list has it. A second `#[cfg(feature = "config")]` is refused, and so is the pinned one
in front of another line. The raw text of the file is scanned as well, for the same names, so that a token the scan above does not read as the compiler does is still
seen. Exit 0 and one line when the file is clean; exit 1 and the reason on stderr otherwise.
"""
import re
import sys

PREFIXES = ("cfg", "target_", "debug_assert")
CONTAINS = ("feature_detected", "overflow_checks", "debug_assertions")
EXACT = {
    "env", "option_env", "file", "line", "column", "module_path", "include", "include_str", "include_bytes", "compile_error",
    "asm", "global_asm", "naked_asm", "llvm_asm", "size_of", "size_of_val", "align_of", "align_of_val", "offset_of", "to_ne_bytes", "from_ne_bytes",
    "catch_unwind", "resume_unwind", "panic_any", "set_hook", "take_hook",
}


def forbidden(name):
    return name in EXACT or name.startswith(PREFIXES) or any(c in name for c in CONTAINS)


# For the raw text: the same names, but only the ones that no comment or string of an honest file needs (file, line, column and env are common words).
RAW = re.compile(
    r"(?<![A-Za-z0-9_])(cfg[A-Za-z0-9_]*|target_[A-Za-z0-9_]*|debug_assert[A-Za-z0-9_]*|[A-Za-z0-9_]*feature_detected[A-Za-z0-9_]*|"
    r"[A-Za-z0-9_]*overflow_checks[A-Za-z0-9_]*|option_env|module_path|include_str|include_bytes|compile_error|global_asm|naked_asm|llvm_asm|"
    r"size_of[A-Za-z0-9_]*|align_of[A-Za-z0-9_]*|offset_of[A-Za-z0-9_]*|[a-z]*_ne_bytes|catch_unwind|resume_unwind|panic_any)(?![A-Za-z0-9_])"
)


class Refuse(Exception):
    pass


# The crate of guest/frames-proved/ is proved as a crate of its own that holds only the proved files: its files must also be written so that what the
# type checker computes is not left to the translation. Array lengths are integer literals, no const generic parameter or argument is a computed
# expression, and there is no macro_rules (a macro the translation expands is code the reader does not see).
STRICT_PREFIX = "guest/frames-proved/"
INT = re.compile(r"^[0-9][0-9_]*(u8|u16|u32|u64|u128|usize)?$")
# An integer literal of a const item's value: decimal, or hexadecimal, with a suffix or none.
LIT = re.compile(r"^(0x[0-9a-fA-F_]+|0b[01_]+|0o[0-7_]+|[0-9][0-9_]*)(u8|u16|u32|u64|u128|usize)?$")
# A name written like a constant: capitals, digits and underscores, at least two characters, and not a type such as U256.
CONST_LIKE = re.compile(r"^[A-Z][A-Z0-9_]+$")
TYPE_LIKE = re.compile(r"^[A-Z]+[0-9]+$")
CAMEL = re.compile(r"^[A-Z][A-Za-z0-9]*[a-z][A-Za-z0-9]*$")


def const_like(tok):
    return CONST_LIKE.match(tok) is not None and TYPE_LIKE.match(tok) is None


def generic_args(toks, i):
    """toks[i] is the `<` that opens a generic argument list: the index of the `>` that closes it, or -1."""
    depth, j = 0, i
    while j < len(toks):
        t = toks[j][0]
        if t == "<":
            depth += 1
        elif t == ">" and not (j > 0 and toks[j - 1][0] == "-"):
            depth -= 1
            if depth == 0:
                return j
        elif t in (";", "{", "}"):
            return -1
        j += 1
    return -1


def const_item_value(toks, i):
    """toks[i] is `const` of an item (`const NAME: TYPE = VALUE;`): the tokens of VALUE, or None when there is none (a trait's const with no value)."""
    j, depth = i + 3, 0
    while j < len(toks):
        t = toks[j][0]
        if t in ("(", "[", "{"):
            depth += 1
        elif t in (")", "]", "}"):
            depth -= 1
        elif depth == 0 and t == "=":
            break
        elif depth == 0 and t == ";":
            return None
        j += 1
    k, depth, out = j + 1, 0, []
    while k < len(toks):
        t = toks[k][0]
        if t in ("(", "[", "{"):
            depth += 1
        elif t in (")", "]", "}"):
            depth -= 1
        elif depth == 0 and t == ";":
            return out
        out.append(t)
        k += 1
    return out


def const_item_type(toks, i):
    """toks[i] is `const` of an item (`const NAME: TYPE = VALUE;`): the tokens of TYPE."""
    j, out = i + 3, []
    while j < len(toks) and toks[j][0] not in ("=", ";"):
        out.append(toks[j][0])
        j += 1
    return out


def literal_value(typ, value):
    """The value of a const item is one integer literal, or `T([lit, lit, ...])` where T is the item's own type (a tuple struct over an array of integer literals)."""
    if len(value) == 1:
        return LIT.match(value[0]) is not None
    if len(typ) != 1 or len(value) < 5 or value[:3] != [typ[0], "(", "["] or value[-2:] != ["]", ")"]:
        return False
    items = value[3:-2]
    if items and items[-1] == ",":  # a trailing comma
        items = items[:-1]
    return len(items) > 0 and all(LIT.match(t) for t in items[0::2]) and all(t == "," for t in items[1::2]) and len(items) % 2 == 1


def strict(toks, name):
    """The refusals of the proved crate's files: macro_rules, an array length that is not an integer literal, a const generic parameter, a block as a generic argument,
    a const item whose value is not an integer literal and a generic argument that names a constant."""
    bad = []
    stack = []  # the open brackets: (bracket, line)
    # the name of every const item of the file, whatever it is written like (`N`, `L8`, `len`): none is a generic argument
    const_names = {toks[i + 1][0] for i in range(len(toks) - 2)
                   if toks[i][0] == "const" and toks[i + 2][0] == ":" and toks[i + 1][0] not in ("fn", "unsafe", "extern") and not (i > 0 and toks[i - 1][0] in ("<", ","))}
    for i, (tok, ln, _) in enumerate(toks):
        if tok == "macro_rules":
            bad.append(f"{name}:{ln}: `macro_rules` is not allowed in the proved crate: the translation expands macros the reader does not see")
        if tok in ("(", "[", "{"):
            stack.append(tok)
        elif tok in (")", "]", "}") and stack:
            stack.pop()
        if tok == ";" and stack and stack[-1] == "[":
            j, depth, parts = i + 1, 0, []
            while j < len(toks):
                t = toks[j][0]
                if t in ("(", "[", "{"):
                    depth += 1
                elif t in (")", "]", "}"):
                    if depth == 0:
                        break
                    depth -= 1
                parts.append(t)
                j += 1
            if len(parts) != 1 or not INT.match(parts[0]):
                bad.append(f"{name}:{ln}: an array length must be an integer literal, not `{' '.join(parts)}`")
        if tok == "const" and i + 2 < len(toks) and toks[i + 2][0] == ":" and toks[i + 1][0] not in ("fn", "unsafe", "extern") and i > 0 and toks[i - 1][0] in ("<", ","):
            bad.append(f"{name}:{ln}: a const generic parameter is not allowed in the proved crate: the type checker computes what it is used for")
        if tok == "<" and i + 1 < len(toks) and toks[i + 1][0] == "{":
            bad.append(f"{name}:{ln}: a block as a generic argument is not allowed in the proved crate: the type checker computes it")
        # a const item: its value is one integer literal, or the constructor of its own type over an array of integer literals (`U256([0, 0, 0, 0])`), nothing else:
        # no call (a const fn is run by the type checker), no operator, no cast, no path
        if tok == "const" and i + 2 < len(toks) and toks[i + 2][0] == ":" and toks[i + 1][0] not in ("fn", "unsafe", "extern") and not (i > 0 and toks[i - 1][0] in ("<", ",")):
            value = const_item_value(toks, i)
            if value is not None and not literal_value(const_item_type(toks, i), value):
                bad.append(f"{name}:{ln}: the value of the const `{toks[i + 1][0]}` must be an integer literal, or its own type's constructor over an array of them, not `{' '.join(value)}`: "
                           "a named constant is never computed in the proved crate")
        # a generic argument list, after `::` or after a type name: no name written like a constant (`LEN`, `usize::BITS`): a const generic argument is an integer literal
        if tok == "<" and i > 0 and ((toks[i - 1][0] == ":" and i > 1 and toks[i - 2][0] == ":") or CAMEL.match(toks[i - 1][0])):
            end = generic_args(toks, i)
            if end > 0:
                for t, tl, _ in toks[i + 1:end]:
                    if const_like(t) or t in const_names:
                        bad.append(f"{name}:{tl}: the generic argument `{t}` names a constant: a const generic argument must be an integer literal in the proved crate")
    return bad


def lex(src):
    """Yields (name or punctuation, line, depth) for every token that is not a comment, string or character literal."""
    i, n, line, depth = 0, len(src), 1, 0
    out = []

    def is_start(c):
        return c == "_" or c.isalpha()

    def is_cont(c):
        return c == "_" or c.isalnum()

    def raw_string(j):  # src[j] == 'r' (after any b or c): returns the index after the raw string, or -1
        k = j + 1
        hashes = 0
        while k < n and src[k] == "#":
            hashes += 1
            k += 1
        if k < n and src[k] == '"':
            end = src.find('"' + "#" * hashes, k + 1)
            if end < 0:
                raise Refuse(f"line {line}: an unterminated raw string")
            return end + 1 + hashes
        return -1

    while i < n:
        c = src[i]
        if c == "\n":
            line += 1
            i += 1
        elif c.isspace():
            i += 1
        elif src.startswith("//", i):
            while i < n and src[i] != "\n":
                i += 1
        elif src.startswith("/*", i):
            level = 0
            while i < n:
                if src.startswith("/*", i):
                    level += 1
                    i += 2
                elif src.startswith("*/", i):
                    level -= 1
                    i += 2
                    if level == 0:
                        break
                else:
                    if src[i] == "\n":
                        line += 1
                    i += 1
            if level != 0:
                raise Refuse(f"line {line}: an unterminated block comment")
        elif c == '"':
            i += 1
            while i < n and src[i] != '"':
                if src[i] == "\\":
                    i += 1
                if i < n and src[i] == "\n":
                    line += 1
                i += 1
            if i >= n:
                raise Refuse(f"line {line}: an unterminated string")
            i += 1
        elif c == "'":
            if i + 1 < n and src[i + 1] == "\\":
                i += 3  # the quote, the backslash and the escaped character (which may be a quote)
                while i < n and src[i] != "'":
                    i += 1
                if i >= n:
                    raise Refuse(f"line {line}: an unterminated character literal")
                i += 1
            elif i + 2 < n and src[i + 2] == "'" and src[i + 1] != "\n":
                i += 3
            else:  # a lifetime or a label: the quote, then a name that is read as one
                i += 1
        elif is_start(c):
            j = i
            while j < n and is_cont(src[j]):
                j += 1
            word = src[i:j]
            if word in ("r", "br", "cr"):
                end = raw_string(j - 1)
                if end >= 0:
                    line += src.count("\n", i, end)
                    i = end
                    continue
            if word in ("b", "c") and j < n and src[j] == '"':
                i = j  # the string is read on the next round
                continue
            if word == "r" and j < n and src[j] == "#" and j + 1 < n and is_start(src[j + 1]):  # r#name: a raw identifier
                k = j + 1
                while k < n and is_cont(src[k]):
                    k += 1
                out.append((src[j + 1:k], line, depth))
                i = k
                continue
            out.append((word, line, depth))
            i = j
        elif c.isdigit():
            j = i
            while j < n and (is_cont(src[j])):
                j += 1
            out.append((src[i:j], line, depth))
            i = j
        else:
            if c in "([{":
                depth += 1
            elif c in ")]}":
                depth -= 1
            out.append((c, line, depth))
            i += 1
    return out


def main():
    if len(sys.argv) != 4:
        print("usage: config-scan.py <formal/CONFIG> <repository path of the file> <the file>", file=sys.stderr)
        return 64
    pinned_file, name, path = sys.argv[1:]
    pins = []
    with open(pinned_file, encoding="utf-8") as f:
        for raw in f.read().split("\n"):
            if raw == "" or raw.startswith("# "):
                continue
            parts = raw.split("\t")
            if len(parts) != 3 or not all(parts):
                print(f"FAIL: {pinned_file} has a line that is not <file>, <attribute line> and <next line>, separated by tabs: {raw}", file=sys.stderr)
                return 1
            if parts[0] == name:
                pins.append((parts[1], parts[2]))
    with open(path, "rb") as f:
        data = f.read()
    try:
        src = data.decode("utf-8")
    except UnicodeDecodeError:
        print(f"FAIL: {name} is not UTF-8", file=sys.stderr)
        return 1
    if "\r" in src or "\x00" in src:
        print(f"FAIL: {name} has a carriage return or a NUL byte", file=sys.stderr)
        return 1
    lines = src.split("\n")
    try:
        toks = lex(src)
    except Refuse as e:
        print(f"FAIL: {name}: {e}", file=sys.stderr)
        return 1
    top = {}  # line -> True when the first token of the line is at depth 0 before it (the "#" is read at depth 0)
    for tok, ln, depth in toks:
        if ln not in top:
            top[ln] = (tok == "#" and depth == 0)
    # the excused lines: an exact attribute line of the list, with the exact next non-blank line, on the top level, each entry once
    left = list(pins)
    excused = set()
    for idx, text in enumerate(lines):
        s = text.strip()
        for e in left:
            if s != e[0]:
                continue
            nxt = next((l.strip() for l in lines[idx + 1:] if l.strip() != ""), None)
            if nxt == e[1] and top.get(idx + 1) is True and text == s:
                left.remove(e)
                excused.add(idx + 1)
                break
    bad = []
    if name.startswith(STRICT_PREFIX):
        bad.extend(strict(toks, name))
    for tok, ln, _ in toks:
        if ln in excused:
            continue
        if forbidden(tok):
            bad.append(f"{name}:{ln}: `{tok}` depends on the configuration (features, profile or target) the file is built in")
    for idx, text in enumerate(lines):
        if idx + 1 in excused:
            continue
        m = RAW.search(text)
        if m:
            bad.append(f"{name}:{idx + 1}: the text `{m.group(1)}` depends on the configuration (features, profile or target) the file is built in")
    if bad:
        print("FAIL: " + name + " holds code that means one thing in one build configuration and another in the next, and the translation is made in one only "
              "(formal/README.md, \"What the translation is of\"); a line of formal/CONFIG excuses the exact lines it lists, once each:", file=sys.stderr)
        for b in bad[:20]:
            print("  " + b, file=sys.stderr)
        return 1
    print(f"formal/config-scan.py: {name} holds no configuration-dependent code ({len(excused)} pinned lines excused)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
