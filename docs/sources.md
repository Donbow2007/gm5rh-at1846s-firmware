# Sources

All repositories were checked on 2026-12-01. Shallow clones are in `refs/` (gitignored). Each one is pinned to the commit below.

## Firmware and reverse-engineering repositories

| Repo | Commit | Date | License | What it is |
|---|---|---|---|---|
| [jakegarrett13-afk/UV-5RM-Radio-Mod](https://github.com/jakegarrett13-afk/UV-5RM-Radio-Mod) | `d605767763edda6b9bb094cfd25b885dddf8a892` | 2026-11-15 | GPL-3.0 | Jake Garrett's mod: TEXT, bands, sweep, repeater finder, fox hunt, QT scan. Binary `.BF` plus Rust source. **Target: `5RHNRFB-YP07` only.** |
| [jakegarrett13-afk/UV-5RM-PLUS-Radio-Mod](https://github.com/jakegarrett13-afk/UV-5RM-PLUS-Radio-Mod) | not cloned | 2026-11-17 | GPL-3.0 | Same mod for UV-5RM Plus. **Target: `5RHNRF` only.** |
| [sophiel-meow/bf-5rh-firmware-open](https://github.com/sophiel-meow/bf-5rh-firmware-open) | `e52b2360af7b3152df72f1255682503a0555bb98` | 2026-09-06 | GPL-3.0 | Open from-scratch Rust firmware ("bf5rh-fw"). Jake's base. Experimental. |
| [amoxu/Baofeng-UV-5RM-5RH-RE](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE) | `cc03870e0e29d9ded34a55d907d00167e8e0bb6f` | 2024-03-07 | see repo | Bootloader dump, `.BF` wrap/encrypt tool, hardware notes (BK4819 boards). |
| [k5njm/uv-5rm-research](https://github.com/k5njm/uv-5rm-research) | `8c31e4c755d00470b13653955b20de287475ed47` | 2026-11-12 | GPL-3.0 | Collected docs, variant table, flashing runbook. A secondary source that is sometimes internally inconsistent (see hardware-matrix.md). |
| [OpenRTX/OpenRTX](https://github.com/OpenRTX/OpenRTX) | `e6ae5d0576be12b47c5b4f824c2d4e595e7e4ddb` | 2026-12-01 (cloned) | GPL-3.0 | Reference AT1846S driver: `platform/drivers/baseband/AT1846S*` |
| [isod89/nova-firmware](https://github.com/isod89/nova-firmware) | not cloned | 2026-11-15 | GPL-3.0 | Ghost Box reference (`docs/ghost-box.md`). This is for a different radio, the ATS Mini (ESP32-S3 + SI4732). |

The name in the handoff was wrong: the GitHub user is **`jakegarrett13-afk`**. No `JakeGarrett13` account exists (the GitHub API returns 404).

## Key issue threads

- [amoxu #3](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE/issues/3): the hold-8 screen shows `5RH` + a hardware code (`BK`, `FK`, `NRF`, `L`) + `VER:` + `BF`. **The `L` version uses the AT1846S.** A factory image named `5RHL_AT1846S_V0.07_230918` is reported to recover bricked L units (QQ group; not located).
- [amoxu #6](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE/issues/6): OK2MOP reports that UV-17L and BF UV-5RH/AT1846S share non-RF hardware and the CPU (`SYN2A-000`).
- [amoxu #18](https://github.com/amoxu/Baofeng-UV-5RM-5RH-RE/issues/18): YP07 = FD6818B. Flashing firmware for another variant boots but gives no RX/TX.

## CHIRP

- Installed version: CHIRP `next-20261127`. Driver: `chirp/drivers/baofeng_uv17Pro.py`, class `GM5RH(UV17Pro)`. Classes `UV5GPlus(GM5RH)` (Radioddity) and `UV5RH(UV17Pro)` are related.
- Upstream: https://github.com/kk7ds/chirp

## Not yet obtained (manual steps)

- **FCC filing.** The FCC ID is printed as `2AJGM5GPLUS`, but the filing is `2AJGM-5GPLUS` (grantee `2AJGM`, product `-5GPLUS`, grant dated around 2024-01-26). fccid.io, fcc.report and device.report return 403 to scripts, and apps.fcc.gov returned 503. To do: in a browser, download the **Internal Photos** and any model-difference letter PDFs into `docs/evidence/fcc/`. Do the same for `2AJGM-5RM` for comparison.
- **Vendor firmware.** No GM-5RH `.BF`/update was found on baofengtech.com or radioddity.com in a search. To do: check the download pages by hand and email support for a GM-5RH V1.05 update file.
