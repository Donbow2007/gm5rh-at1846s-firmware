#!/usr/bin/env python3
"""Extract the AT1846S register tables from the stock 5RH "L" firmware.

Input is the decrypted application section (``*-dec-1.bin``) of
``5RH_AT1846S_V0.07_FangtiBlueBG_230918.BF``, loaded at 0x08001000.
Table locations were found by disassembly (see docs/at1846s-stock-init.md).
The script checks the image hash first so it can't silently decode the
wrong build.

Usage:
    python -I tools/extract_at1846s_tables.py local-backups/fw-L/L07-dec-1.bin [--json out.json]
"""

import argparse
import hashlib
import json
import struct
import sys

BASE = 0x08001000
EXPECTED_SHA256 = "fb1f67b6acf1b55179725919b2a70a7cd03d2a03bfee193417201c274c96e503"

# name: (count, register-byte-list address, u16 value-list address, caller, note)
TABLES = {
    "power_up": (23, 0x0800E417, 0x0800E4AA, 0x08008B6E,
                 "after 30=0001, 30=0004, 04=0FD0; followed by 30=40A4, 30=40A6, 30=4006"),
    "rx_mode": (6, 0x0800E3F8, 0x0800E42E, 0x08008972, "before switching to RX"),
    "tx_mode": (6, 0x0800E3F8, 0x0800E43A, 0x080089BC, "before switching to TX"),
    "bw_12k5": (25, 0x0800E3FE, 0x0800E446, 0x08008AB4, "narrow; preceded by 38=0038"),
    "bw_25k": (25, 0x0800E3FE, 0x0800E478, 0x08008ADA, "wide; preceded by 38=0032"),
}


def extract(data):
    out = {}
    for name, (n, regs, vals, caller, note) in TABLES.items():
        pairs = []
        for i in range(n):
            reg = data[regs - BASE + i]
            off = vals - BASE + 2 * i
            val = struct.unpack("<H", data[off:off + 2])[0]
            pairs.append([reg, val])
        out[name] = {"caller": f"{caller:#010x}", "note": note, "writes": pairs}
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("image")
    ap.add_argument("--json")
    ap.add_argument("--force", action="store_true", help="skip the hash check")
    args = ap.parse_args(argv)
    data = open(args.image, "rb").read()
    digest = hashlib.sha256(data).hexdigest()
    if digest != EXPECTED_SHA256 and not args.force:
        sys.exit(f"unexpected image hash {digest}; use --force to decode anyway")
    tables = extract(data)
    for name, t in tables.items():
        print(f"{name} ({t['note']}; called from {t['caller']})")
        cells = [f"{r:02X}={v:04X}" for r, v in t["writes"]]
        for i in range(0, len(cells), 8):
            print("   " + "  ".join(cells[i:i + 8]))
    if args.json:
        with open(args.json, "w") as fh:
            json.dump({"source_sha256": digest, "tables": tables}, fh, indent=1)
    return 0


if __name__ == "__main__":
    sys.exit(main())
