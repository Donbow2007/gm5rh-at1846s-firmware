#!/usr/bin/env python3
"""Compare memory images from several radios, per CHIRP memory range.

Accepts raw images from kdh_probe.py (*-memory.bin) or CHIRP .img files
(CHIRP's trailing metadata blob is stripped). Reports, for each range,
which byte offsets differ between radios, grouped into runs, so that
per-unit data (serials, calibration-like areas, personal channels) can be
told apart from common data.

Usage:
    python -I tools/compare_images.py radio1.img radio2.img radio3.bin
"""

import argparse
import hashlib
import pathlib
import sys

from chirp import chirp_common
from chirp.drivers import baofeng_uv17Pro as drv


def load_image(path, mem_total):
    raw = pathlib.Path(path).read_bytes()
    data, meta = chirp_common.CloneModeRadio._strip_metadata(raw)
    if len(data) > mem_total:
        # Older CHIRP images append the model name after the memory.
        data = data[:mem_total]
    return data, meta


def ranges_for(cls):
    """Map CHIRP's radio address ranges onto offsets in the flat image."""
    out, off = [], 0
    for start, size in zip(cls.MEM_STARTS, cls.MEM_SIZES):
        out.append((start, size, off))
        off += size
    return out


def diff_runs(images, lo, hi):
    """Yield (start, end) offset runs in [lo, hi) where images disagree."""
    run_start = None
    for i in range(lo, hi):
        differs = len({img[i] for img in images}) > 1
        if differs and run_start is None:
            run_start = i
        elif not differs and run_start is not None:
            yield run_start, i
            run_start = None
    if run_start is not None:
        yield run_start, hi


def compare(paths, cls=drv.GM5RH, max_runs=40, out=sys.stdout):
    images = []
    for p in paths:
        data, meta = load_image(p, cls.MEM_TOTAL)
        images.append(data)
        model = meta.get("rclass") or meta.get("model") or "-"
        print(f"{p}: {len(data)} bytes, sha256 {hashlib.sha256(data).hexdigest()[:16]}, "
              f"chirp model {model}", file=out)
    sizes = {len(i) for i in images}
    if sizes != {cls.MEM_TOTAL}:
        print(f"WARNING: expected {cls.MEM_TOTAL} bytes each, got {sorted(sizes)}",
              file=out)
    n = min(sizes)
    total_diff = 0
    for start, size, off in ranges_for(cls):
        lo, hi = off, min(off + size, n)
        runs = list(diff_runs(images, lo, hi)) if lo < hi else []
        ndiff = sum(e - s for s, e in runs)
        total_diff += ndiff
        print(f"\nrange 0x{start:04x}+0x{size:04x}: {ndiff} differing bytes "
              f"in {len(runs)} runs", file=out)
        for s, e in runs[:max_runs]:
            addr = start + (s - off)
            vals = "  |  ".join(img[s:e][:16].hex(" ") for img in images)
            print(f"  0x{addr:04x}-0x{addr + (e - s) - 1:04x} ({e - s:3d} B): {vals}",
                  file=out)
        if len(runs) > max_runs:
            print(f"  ... {len(runs) - max_runs} more runs", file=out)
    return total_diff


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("images", nargs="+")
    ap.add_argument("--max-runs", type=int, default=40)
    args = ap.parse_args(argv)
    if len(args.images) < 2:
        ap.error("need at least two images")
    compare(args.images, max_runs=args.max_runs)
    return 0


if __name__ == "__main__":
    sys.exit(main())
