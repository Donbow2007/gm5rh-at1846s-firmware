#!/usr/bin/env python3
"""Read-only diagnostic for Baofeng KDH-platform radios (default: GM-5RH).

Replays exactly the identification and read sequence that CHIRP's
``baofeng_uv17Pro`` driver uses, logging every raw byte, and saves the
decrypted memory image. It never sends a write frame: every outgoing
message is checked against an allowlist built from the CHIRP driver
(ident magic, handshake magics, and 4-byte ``R`` read frames).

This reads the channel/settings memory only. It is NOT a firmware backup:
the MCU firmware is read-protected and not reachable over this protocol.

Usage:
    python -I tools/kdh_probe.py /dev/ttyUSB0 --label radio1
    python -I tools/kdh_probe.py /dev/ttyUSB0 --label radio1 --ident-only
"""

import argparse
import datetime as dt
import hashlib
import json
import pathlib
import sys
import time

from chirp.drivers import baofeng_uv17Pro as drv

READ_OPCODE = 0x52   # b"R", as built by UV17Pro._make_read_frame
WRITE_OPCODE = 0x57  # b"W", never sent by this tool
DEFAULT_OUT = pathlib.Path(__file__).resolve().parent.parent / "local-backups"


class WriteRefused(RuntimeError):
    """Raised if anything other than an allowlisted read-side frame is sent."""


def supported_models():
    """UV17Pro-family models that use the stock CHIRP _download routine."""
    models = {}
    stack = [drv.UV17Pro]
    while stack:
        cls = stack.pop()
        stack.extend(cls.__subclasses__())
        if cls.download_function is drv._download:
            models[cls.MODEL] = cls
    return models


def ts():
    return dt.datetime.now(dt.timezone.utc).isoformat(timespec="milliseconds")


class ReadOnlyLink:
    """Wraps a serial-like object; logs traffic and enforces the allowlist."""

    def __init__(self, port, radio_cls, log_fh):
        self.port = port
        self.cls = radio_cls
        self.log_fh = log_fh
        self.allowed_exact = set(radio_cls._idents)
        self.allowed_exact.update(m for m, _ in radio_cls._magics)

    def _log(self, direction, data, note=""):
        line = f"{ts()} {direction} {len(data):4d} {data.hex(' ')}"
        if note:
            line += f"  # {note}"
        self.log_fh.write(line + "\n")
        self.log_fh.flush()

    def check_outgoing(self, data):
        if data in self.allowed_exact:
            return
        if len(data) == 4 and data[0] == READ_OPCODE:
            return
        raise WriteRefused(f"refusing to send non-allowlisted frame: {data.hex(' ')}")

    def send(self, data, note=""):
        self.check_outgoing(bytes(data))
        self._log("TX", data, note)
        self.port.write(data)

    def recv(self, amount, note=""):
        data = self.port.read(amount)
        self._log("RX", data, note)
        return data

    def drain(self):
        old = self.port.timeout
        self.port.timeout = 0.005
        junk = self.port.read(256)
        self.port.timeout = old
        if junk:
            self._log("RX", junk, "junk before ident")


def printable(b):
    return "".join(chr(c) if 32 <= c < 127 else "." for c in b)


def identify(link, cls):
    """Mirror of drv._do_ident for a single radio class. Returns a dict."""
    result = {"idents": []}
    for ident in cls._idents:
        link.drain()
        link.send(ident, "ident magic")
        ack = link.recv(len(cls._fingerprint), "ident ack")
        entry = {"ident": ident.decode("ascii", "replace"), "ack": ack.hex()}
        result["idents"].append(entry)
        if not ack.startswith(cls._fingerprint):
            continue
        entry["matched"] = True
        replies = []
        for magic, resplen in cls._magics:
            link.send(magic, "handshake magic")
            resp = link.recv(resplen, "handshake reply")
            replies.append({"sent": magic.hex(), "want": resplen,
                            "got_len": len(resp), "hex": resp.hex(),
                            "ascii": printable(resp)})
        result["handshake"] = replies
        result["ok"] = True
        return result
    result["ok"] = False
    return result


def read_memory(link, cls, progress=None):
    """Mirror of drv._download's read loop. Returns (image, warnings)."""
    image = bytearray()
    warnings = []
    total = sum(cls.MEM_SIZES) // cls.BLOCK_SIZE
    done = 0
    for start, size in zip(cls.MEM_STARTS, cls.MEM_SIZES):
        for addr in range(start, start + size, cls.BLOCK_SIZE):
            # Same bytes as UV17Pro._make_read_frame (which only wraps _make_frame).
            frame = drv.UV17Pro._make_frame(None, bytes([READ_OPCODE]), addr,
                                            cls.BLOCK_SIZE)
            link.send(frame)
            resp = link.recv(cls.BLOCK_SIZE + 4)
            if len(resp) != cls.BLOCK_SIZE + 4:
                raise IOError(f"short read at 0x{addr:04x}: {len(resp)} bytes")
            if resp[:4] != frame:
                warnings.append(f"0x{addr:04x}: reply header {resp[:4].hex()} "
                                f"!= request {frame.hex()}")
            body = resp[4:]
            if cls._uses_encr:
                body = drv._crypt(cls._encrsym, body)
            image += body
            done += 1
            if progress:
                progress(done, total)
    return bytes(image), warnings


def run(port, cls, outdir, label, ident_only=False, progress=None):
    """Probe one radio. ``port`` is an open serial-like object."""
    stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S")
    rdir = pathlib.Path(outdir) / label
    rdir.mkdir(parents=True, exist_ok=True)
    log_path = rdir / f"{stamp}-traffic.log"
    summary = {"tool": "kdh_probe", "time": ts(), "label": label,
               "model": cls.MODEL, "baud": cls.BAUD_RATE,
               "ranges": [[hex(s), hex(n)] for s, n in
                          zip(cls.MEM_STARTS, cls.MEM_SIZES)],
               "encrypted": cls._uses_encr, "encrsym": cls._encrsym}
    with open(log_path, "w") as log_fh:
        link = ReadOnlyLink(port, cls, log_fh)
        summary["ident"] = identify(link, cls)
        if summary["ident"]["ok"] and not ident_only:
            image, warnings = read_memory(link, cls, progress)
            img_path = rdir / f"{stamp}-memory.bin"
            img_path.write_bytes(image)
            summary["image"] = {"file": img_path.name, "size": len(image),
                                "sha256": hashlib.sha256(image).hexdigest()}
            summary["warnings"] = warnings
    summary["log"] = log_path.name
    (rdir / f"{stamp}-summary.json").write_text(json.dumps(summary, indent=2))
    return summary


def main(argv=None):
    models = supported_models()
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("port", help="serial device, e.g. /dev/ttyUSB0")
    ap.add_argument("--label", required=True,
                    help="name for this radio, e.g. radio1 (output subfolder)")
    ap.add_argument("--model", default="GM-5RH", choices=sorted(models))
    ap.add_argument("--out", default=str(DEFAULT_OUT))
    ap.add_argument("--ident-only", action="store_true",
                    help="stop after the identification handshake")
    args = ap.parse_args(argv)

    import serial  # imported late so tests don't need a port
    cls = models[args.model]
    with serial.Serial(args.port, cls.BAUD_RATE, timeout=1.5) as port:
        time.sleep(0.1)

        def progress(done, total):
            print(f"\rreading block {done}/{total}", end="", file=sys.stderr)

        summary = run(port, cls, args.out, args.label, args.ident_only, progress)
    print(file=sys.stderr)
    print(json.dumps(summary, indent=2))
    if not summary["ident"]["ok"]:
        print("Radio did not acknowledge the ident. Is it powered on, on its "
              "main screen, and is the cable fully seated?", file=sys.stderr)
        return 1
    print("Done. CHIRP sends no end-of-session command either; if the radio "
          "seems stuck, power-cycle it.",
          file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
