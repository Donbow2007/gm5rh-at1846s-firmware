# GM-5RH first-flash plan

**Status: radio1 flashed 2026-12-01** (`gm5rh-at1846s.BF` sha 2cd1b104…; boots; 9 apps + logo installed and verified with Jake's `setup_radio.py`, Ghost Box in the `searchqt` slot, TEXT in `text`). Radios 2 and 3 stay stock. On-air checks in step 5 still pending.

## What gets flashed

`tools/build_5rhl.sh` produces `dist-5rhl/` (all files are listed in `dist-5rhl/SHA256SUMS`):

| File | What |
|---|---|
| `gm5rh-at1846s.BF` | Jake Garrett's firmware plus `drivers/at1846s.rs` (cargo feature `at1846s`), wrapped for the KDH bootloader (region 1 only, so the config region is never written) |
| `apps/text1846.app` | TEXT over DTMF for the AT1846S (replaces Jake's FSK TEXT) |
| `apps/ghostbox.app` | Receive-only sweep, FM broadcast or VHF |
| `apps/noaawx.app` | WEATHER: NOAA WX1-7, auto-pick strongest, 1050 Hz alert watch (experimental; installed in the `foxhunt` slot, MENU 6) |
| `apps/{spectrum,bandsweep,foxhunt,fm,chanmgr,rptfind,settings}.app` | Jake's apps that use only the firmware ABI |

**Never install** Jake's `textapp`, `txlab` or `scramblelab` on these radios. They write FD6818B registers directly, which is wrong on an AT1846S.

## Feature status on the AT1846S

| Feature | Status |
|---|---|
| RX / TX FM, wide/narrow, frequency, xtal correction | Implemented from stock register tables; untested on air |
| Factory calibration (PA bias, squelch, mic, volume) | Read from the same NOR addresses as stock; register mapping from stock disassembly |
| CTCSS TX/RX | Implemented (programming guide plus stock); detect threshold approximate |
| DCS TX/RX | Implemented; codeword verified against the guide's example; untested on air |
| Band/PA path switching | AT1846S GPIO3–6, identical logic to stock |
| TEXT | New DTMF modem: 7 protocol tests pass; RX code numbering and timing unverified |
| Ghost Box, spectrum, band sweep, fox hunt, FM radio, channels | ABI-only apps; expected to work |
| QT scan, frequency search | **Not available**: the AT1846S has no raw tone measurement or frequency counter |
| AM/SSB receive, scrambler, MDC1200 | **Not available** on this chip (no-ops) |
| CHIRP | **Stops working** after flashing (custom CPS protocol). Use Jake's `UV-5RM_Channels.html` |

## Legal

- Modified firmware means the radio is no longer certified GMRS (Part 95E) equipment. Do not transmit on GMRS with it.
- Jake's firmware starts with **TX inhibited** (`TXINH` on) and frequency lock `FLOCK = FCC HAM`. Leave TX inhibited unless the operator holds an amateur licence and is on amateur frequencies.
- Receive-only use (Ghost Box, scanning, FM radio) is fine.

## Steps (one radio only: the "sacrificial" unit)

1. **Back up** (read-only, already proven on radio1): `.venv/bin/python -I tools/kdh_probe.py /dev/ttyUSB0 --label radioN`. Also save a CHIRP `.img` and CSV.
2. **Bootloader probe** (read-only handshake):
   - Power off. Hold the **two small side keys below PTT** (not PTT) and power on. The screen stays black.
   - Verified on one GM-5RH 2026-12-01: `BOOTLOADER ANSWERED` (reply `aa01060000c414ef`).
   - Run `.venv/bin/python -I tools/bootloader_probe.py /dev/ttyUSB0`.
   - `BOOTLOADER ANSWERED` means continue.
   - **Anything else means stop.** The GM-5RH bootloader may need a different handshake; a teardown author reported the serial upgrade tool could not connect. The fallback is SWD, which needs the case opened and wires soldered.
3. **Flash** with Jake's `flash_bf.py` (refs) using `dist-5rhl/gm5rh-at1846s.BF` and the first 16 hex characters of its SHA-256. Use a charged battery and don't touch the cable.
4. **Install apps** with Jake's `setup_radio.py <port> <logo> 64 <apps-dir>`, pointing it at a folder containing only the `dist-5rhl/apps/*.app` files.
5. **Check, receive only:**
   - The debug serial shows `at1846s chip id = 0x1846`.
   - Squelch opens on a known signal.
   - Audio is present, the S-meter moves, CTCSS decodes.
   - The Ghost Box sweeps.
   - TEXT: send between two flashed radios on a simplex channel, TX enabled only if licensed. Otherwise this test waits.
6. **Transmit test** (licensed operator, amateur band, dummy load, SDR monitor):
   - frequency accuracy;
   - deviation;
   - CTCSS/DCS decoded by a stock radio;
   - all three power levels at reasonable current.

## Recovery

- **Bad app:** reinstall the app. The firmware is unaffected.
- **Bad firmware but the bootloader still answers:** reflash a corrected `.BF`.
- **No bootloader:** use SWD (porkfreezer method). Flashing the UV-5RH L stock image (`5RH_AT1846S_V0.07`) gives a working **UV-5RH**, not a GMRS radio, and CHIRP then uses the UV-5RH driver.
