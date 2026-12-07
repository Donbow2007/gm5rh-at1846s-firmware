"""The AT1846S driver's register tables must equal the stock 5RH "L" firmware's.

Reference: docs/evidence/at1846s-stock-tables.json, extracted from the stock
V0.07 image by tools/extract_at1846s_tables.py. Parses the Rust source directly.
"""

import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
DRIVER = (ROOT / "firmware/src/drivers/at1846s.rs").read_text()
STOCK = json.loads((ROOT / "docs/evidence/at1846s-stock-tables.json").read_text())["tables"]


def rust_const(name):
    m = re.search(r"const " + name + r":[^=]+=\s*\[(.*?)\];", DRIVER, re.S)
    assert m, name
    return [int(x, 16) for x in re.findall(r"0x[0-9A-Fa-f]+", m.group(1))]


def pairs(name):
    v = rust_const(name)
    return [[v[i], v[i + 1]] for i in range(0, len(v), 2)]


def test_power_up_table():
    assert pairs("POWER_UP") == STOCK["power_up"]["writes"]


def test_rx_tx_mode_tables():
    assert pairs("RX_MODE") == STOCK["rx_mode"]["writes"]
    assert pairs("TX_MODE") == STOCK["tx_mode"]["writes"]


def test_bandwidth_tables():
    regs = rust_const("BW_REGS")
    for name, key in (("BW_12K5", "bw_12k5"), ("BW_25K", "bw_25k")):
        vals = rust_const(name)
        assert [[r, v] for r, v in zip(regs, vals)] == STOCK[key]["writes"], name


def test_init_sequence_matches_stock_order():
    body = DRIVER[DRIVER.index("pub fn init("):]
    body = body[: body.index("\n    }\n")]
    seq = re.findall(r"write_reg\(syst, (R30|0x04), (0x[0-9A-F]+|R30_[A-Z_]+)\)", body)
    assert seq == [("R30", "R30_SOFT_RESET"), ("R30", "0x0004"), ("0x04", "0x0FD0"),
                   ("R30", "0x40A4"), ("R30", "0x40A6"), ("R30", "R30_IDLE")]
    assert re.search(r"R30_IDLE: u16 = 0x4006", DRIVER)


def test_dcs_codeword_matches_programming_guide():
    # guide example: CDCSS 023 -> 4bH=0x0076, 4cH=0x3813
    def enc(code):
        src, rem, bit = code | 0x800, 0, 1
        for _ in range(12):
            fb = 0 if bool(src & bit) == bool(rem & 2) else 0x0C75
            bit <<= 1
            rem >>= 1
            rem ^= fb
        return (src | (rem << 11)) & 0x7FFFFF
    assert enc(0o023) == 0x763813
    assert "DCS_GOLAY_POLY: u16 = 0x0C75" in DRIVER


def test_ctcss_threshold_table_matches_stock():
    ref = STOCK["ctcss_thresh"]
    m = re.search(r"const CTCSS_THRESH_TONES:[^=]+=\s*\[(.*?)\];", DRIVER, re.S)
    assert [int(x) for x in re.findall(r"\d+", m.group(1))] == ref["tones_tenths_hz"]
    assert rust_const("CTCSS_THRESH_VALUES") == ref["thresholds_reg_0x5B"]


def test_rx_ctcss_uses_ctcss1_register():
    # stock writes the RX tone to 0x4A (ctcss1), and 55.1 Hz to 0x4D
    assert "const R_CTCSS1: u8 = 0x4A;" in DRIVER
    assert "R_CTCSS_RX" not in DRIVER
