#!/usr/bin/env python3
"""Small Thumb-2 disassembly helper for reverse-engineering stock firmware.

Linear-sweep disassembles a raw binary at a load address, resolving
PC-relative literal loads (``ldr rX, [pc, #n]``) to the 32-bit constant
they load. Used to find code that touches given addresses (peripheral
registers, tables).

Usage:
    python -I tools/fwdis.py IMG.bin --base 0x08001000 refs 0x48000000 0x800e3fc
    python -I tools/fwdis.py IMG.bin --base 0x08001000 range 0x8001200 0x8001300
    python -I tools/fwdis.py IMG.bin --base 0x08001000 periph 0x48000000 0x48001800
"""

import argparse
import struct
import sys

import capstone


def load(path, base):
    data = open(path, "rb").read()
    md = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_THUMB | capstone.CS_MODE_MCLASS)
    md.skipdata = True
    insns = list(md.disasm(data, base))
    return data, insns


def literal(data, base, insn):
    """Return the constant loaded by a pc-relative ldr, else None."""
    if insn.mnemonic not in ("ldr", "ldr.w") or "[pc" not in insn.op_str:
        return None
    try:
        off = int(insn.op_str.split("#")[1].rstrip("]"), 0)
    except (IndexError, ValueError):
        off = 0
    addr = ((insn.address + 4) & ~3) + off
    i = addr - base
    if 0 <= i <= len(data) - 4:
        return struct.unpack("<I", data[i:i + 4])[0]
    return None


def fmt(data, base, insn):
    lit = literal(data, base, insn)
    extra = f"    ; ={lit:#010x}" if lit is not None else ""
    return f"{insn.address:08x}: {insn.mnemonic:8s} {insn.op_str}{extra}"


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("image")
    ap.add_argument("--base", type=lambda s: int(s, 0), default=0x08001000)
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("refs", help="literal loads equal to (or within +-window of) addresses")
    r.add_argument("addrs", nargs="+", type=lambda s: int(s, 0))
    r.add_argument("--window", type=lambda s: int(s, 0), default=0)
    g = sub.add_parser("range", help="disassemble an address range")
    g.add_argument("start", type=lambda s: int(s, 0))
    g.add_argument("end", type=lambda s: int(s, 0))
    p = sub.add_parser("periph", help="all literal loads within [lo, hi)")
    p.add_argument("lo", type=lambda s: int(s, 0))
    p.add_argument("hi", type=lambda s: int(s, 0))
    args = ap.parse_args(argv)

    data, insns = load(args.image, args.base)
    if args.cmd == "range":
        for insn in insns:
            if args.start <= insn.address < args.end:
                print(fmt(data, args.base, insn))
    elif args.cmd == "refs":
        for insn in insns:
            lit = literal(data, args.base, insn)
            if lit is None:
                continue
            for a in args.addrs:
                if a - args.window <= lit <= a + args.window:
                    print(fmt(data, args.base, insn))
    elif args.cmd == "periph":
        hits = {}
        for insn in insns:
            lit = literal(data, args.base, insn)
            if lit is not None and args.lo <= lit < args.hi:
                hits.setdefault(lit, []).append(insn.address)
        for lit in sorted(hits):
            locs = ", ".join(f"{a:08x}" for a in hits[lit][:8])
            more = f" (+{len(hits[lit]) - 8})" if len(hits[lit]) > 8 else ""
            print(f"{lit:#010x}: {len(hits[lit]):3d} refs  {locs}{more}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
