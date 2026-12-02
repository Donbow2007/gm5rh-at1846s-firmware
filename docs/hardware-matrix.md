# Hardware compatibility matrix

Compiled 2026-12-01. The target is GM-5RH, with hold-8 screen `5RHL` / `1.05` / `GMRS`.

Confidence levels:
- **C**: confirmed by a primary source (source code, maintainer RE notes with dumps or photos, or our own measurement).
- **I**: inferred from related evidence.
- **U**: unknown.

| Field | UV-5RH YP07 (upstream target) | UV-5RH "L" | **GM-5RH 5RHL (ours)** | Evidence |
|---|---|---|---|---|
| Hold-8 string | `5RHNRFB-YP07 / V0.13` (C) | `5RH` + `L` (C) | `5RHL / 1.05 / GMRS` (C, observed on 3 units) | amoxu #18, #3; handoff |
| MCU | AT32F421C8T7, silk `SYN2A-000` (C) | Same CPU as other 5RH (I, OK2MOP) | **AT32F421 (C, porkfreezer teardown of a GM-5RH)** | upstream `memory.x`; amoxu README; amoxu #6 |
| Internal flash / RAM | 64 KB (4 KB KDH bootloader + 60 KB app) / 16 KB (C) | (I) same | **U** | upstream `memory.x` |
| Bootloader | KDH, entered by holding both side keys at power-on; encrypted `.BF` (C) | (I) same | **U**. Serial upgrade tool failed to connect on a GM-5RH (porkfreezer); possibly a different upgrade handshake. **SWD pads on the PCB** give a recovery path that needs opening and soldering | amoxu README; Jake FLASHING.md |
| Firmware readback | Not possible: read protection (C) | (I) same | (I) same | k5njm FLASHING-WORKFLOW |
| RF transceiver | FD6818B, chip ID `0x4829` (C) | **AT1846S** (C, amoxu #3) | **AT1846S (C)**: package marking visible in porkfreezer `top.png`; GM-5RH = UV-5RH L per that teardown. Our units not opened; board revision may differ | amoxu #3; k5njm HARDWARE §4 |
| RF bus | 3-wire, PA2 SCK / PA3 SDIO / PC13 LE; PA3 shared with FM chip SDA (C) | **Same pins, 3-wire mode (C)** | Same (I: same hardware) | upstream `src/board/rf.rs`; stock L disassembly `0x0800912C` |
| Hardware FSK modem (TEXT depends on it) | Yes, FD6818B FSK registers 0x5C/0x5D/0x72 (C) | AT1846S has no equivalent packet modem (I, datasheet still to check) | **Probably none (I)** | upstream `src/drivers/fd6818b.rs` |
| FM broadcast receiver | RDA5807 via bit-banged I²C (C) | I²C at 0x10 on PC15/PA3, same as upstream (C) | Same (I) | stock L disassembly `0x080092B0`; upstream `board/fm.rs` |
| Display | ST7735 colour TFT (C) | U | **U** (check whether the GM-5RH screen is colour) | upstream `src/drivers/st7735.rs` |
| External NOR flash | Yes: config 0x0000–0xFFFF, logo 0x0C0000, app overlays 0x14C000 (C) | U | **U** | upstream `src/flash_map.rs` |
| Calibration location | NOR 0xF000–0xF260: PA tables, squelch, battery, band, model (C) | **Same addresses, loaded at boot (C)**; values are AT1846S reg 0x0A/0x49 settings | Same (I) | upstream `src/flash_map.rs` |
| CPS handshake replies (our radio1, 2026-12-01) | — | — | `0x4D` → `5RH     +L00000` (hardware code **L**, C). `0x46` → `01 36 01 74 04 00 05 20 02 00 02 60 82 87 8a 98`: band limits **136–174, 400–520, 200–260 MHz** (C), matching the AT1846S bands; last 4 bytes unknown | `local-backups/radio1/*-traffic.log` |
| Stock CPS memory map (CHIRP) | UV17Pro: 0x0000+0x8040, 0x9000+0x40, 0xA000+0x2C0, 0xD000+0x40; 115200 baud; XOR key "CO 7" (C) | same class (C) | **Same map and framing (C); ident `PROGRAMBFGMRS05U`** | CHIRP `baofeng_uv17Pro.py` |
| Calibration readable over stock CPS? | Contradictory: k5njm runbook says yes; its `dump_nor.py` says no | U | **U**. Do not probe without a decision | k5njm `docs/FIRST-FLASH-RUNBOOK.md` vs `firmware/source-changes/dump_nor.py` |
| Keypad GPIO / audio path / PTT / LEDs | In upstream `src/board/*` (C) | LEDs PA13/14, LCD PB2/PB12, NOR CS PA8, power PF6, flashlight PF7 all match (C); keypad/PTT/amp not yet traced | Same (I) | [at1846s-stock-init.md](at1846s-stock-init.md) |
| Factory image for recovery | None for YP07 (C) | **`5RH_AT1846S_V0.07_FangtiBlueBG_230918.BF` is in the amoxu repo** (C) | No GM-5RH V1.05 image. The UV-5RH L V0.07 image restores a working (non-GMRS) radio via SWD (C, porkfreezer) | amoxu #3 |
| FCC filing | `2AJGM-5RM` (multi-model) | — | `2AJGM-5GPLUS`, PO Fung Electronic, final action **2024-02-21** (C). 7 grant rows: 462.55–462.725, 462.5625–462.7125, 467.55–467.725, 467.5625–467.7125, **136–174, 220–260, 400–520 MHz** (C). Exhibits not yet downloaded | FCC EAS search, screenshot from owner 2026-12-01 |
| FCC exhibits | — | — | 14 exhibits; **no Internal Photos, schematic or block diagram** (C). A long/short-term confidentiality request is on file, so internal photos are presumably withheld. Useful: DoS Letter, Test Report, Confidentiality Request, Scanning Receiver Declaration | FCC exhibit list, screenshot from owner 2026-12-01 |
| Band edges vs. chip | — | — | 136–174 / 220–260 / 400–520 lines up with the AT1846S's published bands (134–174, 200–260, 400–520), not with FD6818/BK4819's wide continuous coverage. **Supports AT1846S (I)**. Rule part per row not yet checked (could be RX/Part 15) | FCC EAS rows above |

## What this means

1. **No existing firmware build is safe for 5RHL.** Jake's builds target FD6818B (YP07) and FD6818 (NRF). Upstream notes that a firmware built for one RF chip boots on another but gives no RX/TX.
2. **A port needs a new AT1846S driver.** OpenRTX has a GPL AT1846S driver that could be referenced, and its licence is compatible. Calibration handling would also need to be redone for that chip.
3. **TEXT needs a different modem.** The upstream TEXT app relies on the FD6818B's hardware FSK. On the AT1846S it would need an MCU-generated AFSK modem through the mic/speaker audio path. The wiring of that path is unknown.
4. **The CHIRP-side protocol is the same family.** Only the ident string differs. That supports the "same KDH platform" hypothesis but does not prove the MCU or bootloader are identical.

## Next evidence to gather (non-invasive)

- FCC internal photos for `2AJGM-5GPLUS` are not public (confidential). Instead, read the DoS Letter (model grouping) and the Test Report (rule part per band, versions tested).
- AT1846S datasheet: confirm whether it has a data or FSK mode.
- Run `tools/kdh_probe.py` on each radio. The `0x46` and `0x4D` handshake replies carry model and version strings.
- Vendor GM-5RH `.BF`, if one exists. Decrypting it with amoxu's tool would confirm the MCU (vector table), the RF driver and the memory map.
- For the Ghost Box idea: identify the FM chip and measure how quickly the main RF chip retunes.
