# Stock 5RH "L" (AT1846S) firmware: what the disassembly shows

| Item | Value |
|---|---|
| Source | `5RH_AT1846S_V0.07_FangtiBlueBG_230918.BF` (amoxu repo), decrypted with `bao_fw_tool.py UNPACK` |
| Section 1 | `local-backups/fw-L/L07-dec-1.bin`, 60,232 B, loaded at 0x08001000, sha256 `fb1f67b6…c96e503` |
| Section 2 | `L07-dec-2.bin`, 2,116 B, loaded at 0x1FFFE400 (the NMI/HardFault vectors point here) |
| Tools | `tools/fwdis.py` (Capstone sweep plus literal resolution), `tools/extract_at1846s_tables.py` |
| Tables | Machine-readable in [evidence/at1846s-stock-tables.json](evidence/at1846s-stock-tables.json) |

This is the UV-5RH L build: its CPS ident is `PROGRAMBFNORMALU`, whereas our GM-5RH answers `PROGRAMBFGMRS05U`. The hardware is the same; see [evidence/porkfreezer/](evidence/porkfreezer/README.md) and radio1's handshake.

## AT1846S bus: same pins as upstream

| Routine | Address | Behaviour |
|---|---|---|
| `write(reg, val)` | `0x0800912C` | PC13 low, then send `reg`, `val>>8`, `val&0xFF` (MSB first), then PC13 high |
| `read(reg)` | `0x0800909C` | Send `reg\|0x80`, switch PA3 to input, clock in 16 bits |
| `send_byte` | `0x08008AF4` | PA2 = SCK, PA3 = SDIO, about 5 µs half-period |

This is 3-wire mode on **PA2 SCK / PA3 SDIO / PC13 SEN**, identical to upstream `src/board/rf.rs`.

## Register sequences

- **Power-up** (`0x08008B4C`):
  1. `30=0001` (soft reset), wait about 105 ms (delay arg 0x69);
  2. `30=0004`, then `04=0FD0`;
  3. the 23-entry table:
     ```
     13=B100 31=0031 33=44A5 34=2B87 41=470F 42=1036 43=00A9 0A=6D40
     44=0A00 47=7F2F 4F=2C62 53=0094 54=2A3C 55=0081 56=0B22 57=1C00
     58=841D 5A=0EDD 63=16AD 77=2264 78=D984 79=1E3C 1F=9AA9
     ```
  4. `30=40A4`, wait; `30=40A6`, wait; `30=4006`, wait 20.
- **RX mode table** (`0x08008972`): `41=4700 44=0D00 54=2A3C 58=8405 63=16AD 40=0030`
- **TX mode table** (`0x080089BC`): `41=470F 44=0F00 54=2A18 58=8405 63=3FFF 40=0031`
- **Bandwidth tables** (`0x08008A3C`, chosen by a narrow flag). They have the same register list as OpenRTX `setBandwidth`, with Baofeng-tuned values:
  - **12.5 kHz:** `38=0038`, then `15=1100 32=4495 38=0038 3A=40C3 3C=0F1E 3F=28D0 48=1BB0 59=0A91 60=2F33 62=1425 65=2494 66=EB2E 7F=0001 06..0F=0014,020C,0214,030C,0314,0324,0344,1344,1B44,3F44 12=E0EB 7F=0000`
  - **25 kHz:** `38=0032`, then `15=1F00 32=7564 38=0032 3A=44C3 3C=2230 3F=29D2 48=1F3F 59=0A91 60=101E 62=3767 65=248A 66=FF2E 7F=0001 06..0F=0024,0214,0224,0314,0324,0344,0384,1384,1B84,3F84 12=E0EB 7F=0000`
- **Frequency** (`0x08008A3C`):
  - frequencies are stored in 10 Hz units, with a crystal-correction table at `0x0800E678`;
  - the register word is `f_10Hz * 16 / 100`, written to `29` (high) and `2A` (low);
  - then `0B=0200` and `28=2A28`;
  - a variant at `0x080089E0` writes `0B=2400`/`28=0000` when reg 0x1B's high byte is above 0x30.
- **RX/TX state:** reg `30` bits 5/6 (`0x08008CE8`: 0 = off, 1 = RX, 2 = TX), the same as OpenRTX `setFuncMode`.
- **Tone generator:** `0x08008DA4` writes `36=0000`, then `35=freq*…`. This matches OpenRTX `enableTone` (reg 0x35). It is the candidate TX path for a TEXT modem.
- **Squelch** (`0x08008D14`): reg `49`, taken from per-band tables loaded from calibration. Band edges are 130 / 200 / 400 MHz.
- **PA drive** (`0x08008E2C`): reg `0A = table[band][power] | 0x6D40`, or `| 0x3E40` for low power below 174 MHz.

## Band and PA switching uses the AT1846S GPIOs (reg 0x1F)

`0x080095C8(band, mode)`. Each GPIO is a 2-bit field in reg 0x1F; 2 = output low, 3 = output high.

| Mode | Band 0 (VHF) / 2 (220) | Band 1 (UHF) |
|---|---|---|
| Off | GPIO3, 4, 5, 6 low | same |
| RX | GPIO5 high, GPIO6 low | GPIO6 high, GPIO5 low |
| TX | GPIO3 high, GPIO4 low | GPIO4 high, GPIO3 low |

## MCU pins seen in stock and matching upstream YP07 `src/board/*`

PA2/PA3/PC13 RF bus, PC15 RDA5807 SCL (with SDA on PA3), PB2/PB12 LCD CS/RST, PA8 NOR CS, PA13/PA14 LEDs, PF6 power latch, PF7 flashlight.

Not in upstream: PA11 (set once, in a CPS/serial-related path) and PC14 (cleared once at boot). Purpose unknown.

## Calibration (external NOR), loaded at boot (`0x08005548`)

Read routine: `nor_read(addr, dst, len)` at `0x0800B958`.

| NOR | Length | RAM | Upstream `flash_map.rs` |
|---|---|---|---|
| F000 / F010 / F020 | 16 each | 0x20000018 / 28 / 38 | `PA_TABLE_BASE_HIGH` 0xF000 |
| F040 / F050 / F060 | 16 each | 0x20000048 / 58 / 68 | `PA_TABLE_BASE_MID` 0xF040 |
| F080 / F090 / F0A0 | 16 each | 0x20000078 / 88 / 98 | `PA_TABLE_BASE_LOW` 0xF080 |
| F0C0 | 10 | 0x200000C4 | `TH_SQL_TAB_ADDR` |
| F0D0 | 10 | 0x20000100 | `TH_SQL_TAB_MUTE_ADDR` |
| F0E0 / F0F0 / F100 | 16 each | 0x200003A0 / B0 / C0 | `OFFSET_SQL_*` |
| F210 | 11 | 0x200000CE | (upstream: `DEV_BATT` at F200, `MODULATION_CAL` …) |
| F255 | 1 | 0x200005A0 | `MODEL_ADDR` 0xF255 |

The layout matches upstream closely, so its calibration reader needs only small changes. The **values** mean AT1846S settings (reg 0x0A PA drive, reg 0x49 squelch), not FD6818B ones.

## ⚠ Stock CPS write handler (`0x080085A0`)

- On `W` frames it erases the 4 KB NOR sector whenever the address is 4K-aligned, then writes 64 bytes.
- Addresses ≥ 0xF000 are copied **without decryption**.
- So a `W` to 0xF000 erases the whole calibration sector.

Any tool in this project must refuse writes at or above 0xF000. `kdh_probe.py` sends no writes at all.

## Still open

- Whether the stock **read** handler serves 0xF000+. (It is not in the literal scan; find the `R` dispatch.)
- Purpose of PA11 / PC14; the speaker amp pin (upstream PB7); the PTT pin (upstream PA10). The pin scanner couldn't resolve some PB stores.
- Section 2 (0x1FFFE400) contents.
- The GMRS build may differ from this UV-5RH build (band limits, ident, TX lock).
