#!/usr/bin/env python3
# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.
"""Turn the FAULT lines that xepayd writes on a fatal memory fault into function names.

    scripts/src/symbolize-crash.py <xepayd binary> [debug.log]

Reads the last FAULT report from debug.log (default ~/.xepay/debug.log), takes the load address
from the FAULT-MAP lines, and looks every frame up in the symbol table of the binary (the binary
must not be stripped, and must be the same build that crashed). Standard library only.
"""
import bisect
import os
import re
import struct
import sys


def demangle(name):
    """Rust legacy mangling: _ZN<len><part>...17h<hash>E -> a::b::c. Anything else is returned as is."""
    if not (name.startswith("_ZN") and name.endswith("E")):
        return name
    rest, parts = name[3:-1], []
    while rest:
        m = re.match(r"(\d+)", rest)
        if not m:
            return name
        n = int(m.group(1))
        part = rest[m.end():m.end() + n]
        rest = rest[m.end() + n:]
        parts.append(part)
    if parts and re.fullmatch(r"h[0-9a-f]{16}", parts[-1]):
        parts.pop()
    return "::".join(p.replace("$LT$", "<").replace("$GT$", ">").replace("$u20$", " ").replace("..", "::") for p in parts)


def read_symbols(path):
    """(is_pie, sorted [(address, size, name)]) of the function symbols of an ELF64 little endian file."""
    with open(path, "rb") as f:
        data = f.read()
    if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
        raise SystemExit("not a 64-bit little-endian ELF file: %s" % path)
    e_type = struct.unpack_from("<H", data, 16)[0]
    e_shoff = struct.unpack_from("<Q", data, 40)[0]
    e_shentsize, e_shnum = struct.unpack_from("<HH", data, 58)
    sections = []
    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        name, typ, flags, addr, offset, size, link, info, align, entsize = struct.unpack_from("<IIQQQQIIQQ", data, off)
        sections.append((typ, offset, size, link, entsize))
    symbols = []
    for typ, offset, size, link, entsize in sections:
        if typ not in (2, 11):  # SHT_SYMTAB, SHT_DYNSYM
            continue
        str_off, str_size = sections[link][1], sections[link][2]
        strtab = data[str_off:str_off + str_size]
        for k in range(size // 24):
            st_name, st_info, _other, _shndx, st_value, st_size = struct.unpack_from("<IBBHQQ", data, offset + k * 24)
            if (st_info & 0xF) == 2 and st_value:  # STT_FUNC
                end = strtab.index(b"\0", st_name)
                symbols.append((st_value, st_size, strtab[st_name:end].decode("utf-8", "replace")))
    symbols.sort()
    return e_type == 3, symbols


def lookup(symbols, address):
    keys = [s[0] for s in symbols]
    i = bisect.bisect_right(keys, address) - 1
    if i < 0:
        return "?"
    start, size, name = symbols[i]
    if size and address >= start + size:
        return "? (after %s)" % demangle(name)
    return "%s +0x%x" % (demangle(name), address - start)


def last_report(log_path):
    report, maps = None, []
    with open(log_path, errors="replace") as f:
        for line in f:
            if "FAULT-MAP " in line:
                maps.append(line.split("FAULT-MAP ", 1)[1].strip())
            elif "FAULT signal=" in line:
                report, maps = line.split("FAULT signal=", 1)[1].strip(), []
    return report, maps


def main(argv):
    if len(argv) < 2:
        raise SystemExit(__doc__)
    binary = argv[1]
    log_path = argv[2] if len(argv) > 2 else os.path.expanduser("~/.xepay/debug.log")
    report, maps = last_report(log_path)
    if report is None:
        raise SystemExit("no FAULT report in %s" % log_path)
    head = report.split(" 0x", 1)[0]
    ips = [int(x, 16) for x in re.findall(r"\b0x([0-9a-f]+)\b", report.split("frames=", 1)[1].split(" ", 1)[1])] if "frames=0" not in report else []
    is_pie, symbols = read_symbols(binary)
    base = 0
    if is_pie:
        starts = [int(m.split("-")[0], 16) for m in maps if m.split()[2] == "00000000"]
        if not starts:
            raise SystemExit("the report has no mapping at offset 0 of the executable; cannot place the frames")
        base = min(starts)
    print("signal/thread:", head)
    for n, ip in enumerate(ips):
        print("%2d  0x%x  %s" % (n, ip, lookup(symbols, ip - base)))


if __name__ == "__main__":
    main(sys.argv)
