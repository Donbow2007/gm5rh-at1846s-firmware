# Serial setup (Ubuntu 26.04)

## Detected on 2026-12-01

| Item | Value |
|---|---|
| Adapter | QinHeng Electronics **CH340** (USB `1a86:7523`) |
| Device | `/dev/ttyUSB0`, mode `crw-rw---- root:dialout` |
| User access | User is in `dialout`, so no sudo is needed |
| Driver | `ch341` kernel module (built in) |

## Python environment

The project uses `.venv/`, which has `chirp` `next-20261127` (installed from the same tarball as the desktop install), `pyserial` 3.5 and `pytest`. Always run with `-I`:

```bash
.venv/bin/python -I -m pytest tests/
.venv/bin/python -I tools/kdh_probe.py /dev/ttyUSB0 --label radio1
```

## Probing a radio (read-only)

1. The radio should be on its main screen, with a charged battery. Not the swollen one.
2. Push the cable fully into the jack. Baofeng jacks need a firm push.
3. Run `kdh_probe.py --ident-only` first. If that is acknowledged, run it again without the flag.
4. The output goes to `local-backups/<label>/`: a traffic log, `memory.bin` and `summary.json`.
5. CHIRP sends no end-of-session command either. If the radio looks stuck afterwards, power-cycle it.

## CHIRP backup (per radio)

1. Run `chirp`, then **Radio → Download from radio**. Choose port `/dev/ttyUSB0`, vendor Baofeng, model GM-5RH.
2. Use **File → Save As** to save `local-backups/radioN/radioN-chirp.img`.
3. Use **File → Export** to save `local-backups/radioN/radioN-channels.csv`.
4. Record checksums:

   ```bash
   cd local-backups && sha256sum */*.img */*.csv */*-memory.bin >> SHA256SUMS
   ```

5. Cross-check:

   ```bash
   .venv/bin/python -I tools/compare_images.py \
     local-backups/radioN/radioN-chirp.img local-backups/radioN/*-memory.bin
   ```

   This should report 0 differing bytes if nothing changed on the radio between the two reads.

## Results log

| Date | Radio | Result |
|---|---|---|
| 2026-12-01 | radio1 | Ident OK (`PROGRAMBFGMRS05U` → `06`). Full read: 33,664 bytes, sha256 `ca002788…78ed`, no header mismatches. CHIRP driver decodes 78 channels. Saved `.img` + CSV in `local-backups/radio1/` with `SHA256SUMS`. |
