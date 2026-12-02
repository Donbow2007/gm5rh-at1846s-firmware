# porkfreezer.com GM-5RH teardown (2024-10-12)

Source: https://porkfreezer.com/posts/2024/10/unlocking-a-cheap-baofeng-gm-5rh-gmrs-radio/ (fetched 2026-12-01).
The photos referred to below (`top.png`, `bottom.png`, `swd-big.png`, `reset2-big.png`) are in that post. They are not included in this repository.

## What it establishes

- **The GM-5RH hardware is identical to the UV-5RH "L" version**, according to the author, who opened a GM-5RH.
- **RF transceiver: AT1846S.** The package marking `AT 1846S` is legible in `top.png`, in the shielded section left of centre.
- **MCU: Artery AT32F421** (top-left QFP48 in `top.png`).
- **PCB silkscreen:** `5RH10W-V05`, dated `23.10.12` (`bottom.png`). Our units' board revision is unknown; they report `V01` hardware and firmware `1.05`, which may be a newer batch.
- **Serial firmware upgrade failed on the GM-5RH.** The upgrade tool could not connect. The author suspects the GMRS model uses a different upgrade handshake, just as its CPS ident differs (`PROGRAMBFGMRS05U`). amoxu issue #8 reports others flashing successfully with the normal tool.
- **SWD recovery works.** SWD pads are broken out on the main PCB (shared with the RX/TX LEDs). Reset is on MCU pin 7, at the R/C next to the crystal. The author flashed with Artery's OpenOCD fork plus a patch for the 4 KB bootloader-flash extension. A Blue Pill running as an ST-Link was enough.
  - `flash disable_access_protection 0` **mass-erases the chip**, so the original GM-5RH firmware is lost and cannot be read out this way.
  - SWD means a bad flash is always recoverable, provided the radio is opened and wires are soldered on.
- **A full stock image for the L hardware exists.** It was built from amoxu's `dumped_btldr.bin` plus the two decrypted sections of `5RH_AT1846S_V0.07_FangtiBlueBG_230918.BF`, linked at 0x08000000 / 0x08001000 / 0x1FFFE400. Flashing it turns the GM-5RH into a UV-5RH (losing the GMRS identity and lock).

## Stock L firmware we already have

`refs/Baofeng-UV-5RM-5RH-RE/factory_firmware/L_AT1846S/5RH_AT1846S_V0.07_FangtiBlueBG_230918.BF`
62,364 bytes, sha256 `ecc0eb191b2303a04bb2a9217e9cbe3fe83f525c0110be8a6b01c7a088253129`.

Decrypting and disassembling it would give the AT1846S pin map, init sequence and calibration layout needed for a port. It has not been run yet (needs owner approval).

## Caveat

The author's purpose was transmitting outside GMRS. That is not this project's goal, and doing so is subject to the same licensing limits noted in go-no-go.md.
