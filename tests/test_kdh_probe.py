"""Tests for tools/kdh_probe.py and tools/compare_images.py using a fake radio.

The fake radio speaks the UV17Pro/KDH clone protocol as CHIRP's driver
expects it. The key test runs CHIRP's own _download against the same fake
and checks that kdh_probe produces a byte-identical image.
"""

import io
import json
import pathlib
import random
import sys

import pytest

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))

import compare_images  # noqa: E402
import kdh_probe  # noqa: E402
from chirp import chirp_common  # noqa: E402
from chirp.drivers import baofeng_uv17Pro as drv  # noqa: E402

CLS = drv.GM5RH


def addr_to_offset(cls, addr):
    off = 0
    for start, size in zip(cls.MEM_STARTS, cls.MEM_SIZES):
        if start <= addr < start + size:
            return off + (addr - start)
        off += size
    raise KeyError(hex(addr))


class FakeRadio:
    """Minimal serial-port stand-in for a KDH radio in clone mode."""

    def __init__(self, cls, image, answer_ident=True):
        self.cls = cls
        self.image = image
        self.answer_ident = answer_ident
        self.timeout = 1.5
        self.rx = bytearray()
        self.written = []
        self.magic_replies = {m: bytes((0x41 + i) % 256 for i in range(n))
                              for m, n in cls._magics}

    def write(self, data):
        data = bytes(data)
        self.written.append(data)
        if data in self.cls._idents:
            if self.answer_ident:
                self.rx += self.cls._fingerprint
        elif data in self.magic_replies:
            self.rx += self.magic_replies[data]
        elif data[:1] == b"R" and len(data) == 4:
            addr = int.from_bytes(data[1:3], "big")
            n = data[3]
            off = addr_to_offset(self.cls, addr)
            block = self.image[off:off + n]
            if self.cls._uses_encr:
                block = drv._crypt(self.cls._encrsym, block)
            self.rx += data + block
        elif data[:1] == b"W":
            raise AssertionError("fake radio received a write frame")
        return len(data)

    def log(self, msg):  # CHIRP's serial wrapper has this; _download calls it
        pass

    def read(self, n):
        out = bytes(self.rx[:n])
        del self.rx[:n]
        return out


@pytest.fixture
def image():
    rnd = random.Random(1234)
    data = bytearray(rnd.randrange(256) for _ in range(CLS.MEM_TOTAL))
    data[0:16] = b"\x00" * 8 + b"\xff" * 8  # values _crypt leaves alone
    return bytes(data)


def test_crypt_is_involution(image):
    assert drv._crypt(CLS._encrsym, drv._crypt(CLS._encrsym, image)) == image


def test_probe_matches_chirp_download(tmp_path, image):
    probe_port = FakeRadio(CLS, image)
    summary = kdh_probe.run(probe_port, CLS, tmp_path, "r1")
    probe_img = (tmp_path / "r1" / summary["image"]["file"]).read_bytes()

    chirp_radio = CLS(None)
    chirp_radio.pipe = FakeRadio(CLS, image)
    chirp_img = drv._download(chirp_radio)

    assert probe_img == chirp_img == image
    assert summary["ident"]["ok"] is True
    assert summary["warnings"] == []
    # Same bytes on the wire as CHIRP, in the same order.
    assert probe_port.written == chirp_radio.pipe.written


def test_probe_never_sends_write(tmp_path, image):
    port = FakeRadio(CLS, image)
    kdh_probe.run(port, CLS, tmp_path, "r1")
    assert port.written, "nothing was sent"
    for frame in port.written:
        assert frame[:1] != b"W"
        assert (frame in CLS._idents or frame in dict(CLS._magics)
                or (frame[:1] == b"R" and len(frame) == 4))


def test_link_refuses_write_frame():
    link = kdh_probe.ReadOnlyLink(FakeRadio(CLS, b""), CLS, io.StringIO())
    frame = drv.UV17Pro._make_frame(None, b"W", 0x0000, 0x40, b"\x00" * 0x40)
    with pytest.raises(kdh_probe.WriteRefused):
        link.send(frame)
    with pytest.raises(kdh_probe.WriteRefused):
        link.send(b"W\x00\x00\x40")  # bare 4-byte write header too


def test_ident_only_and_no_answer(tmp_path, image):
    s = kdh_probe.run(FakeRadio(CLS, image), CLS, tmp_path, "r1", ident_only=True)
    assert s["ident"]["ok"] and "image" not in s
    s = kdh_probe.run(FakeRadio(CLS, image, answer_ident=False), CLS, tmp_path, "r2")
    assert s["ident"]["ok"] is False and "image" not in s


def test_outputs_written(tmp_path, image):
    s = kdh_probe.run(FakeRadio(CLS, image), CLS, tmp_path, "r1")
    rdir = tmp_path / "r1"
    log = (rdir / s["log"]).read_text().splitlines()
    assert log[0].split()[1] == "TX" and "ident magic" in log[0]
    saved = json.loads(next(rdir.glob("*-summary.json")).read_text())
    assert saved["image"]["size"] == CLS.MEM_TOTAL
    assert saved["model"] == "GM-5RH"


def test_supported_models_include_gm5rh():
    assert kdh_probe.supported_models()["GM-5RH"] is CLS


def test_compare_images_handles_chirp_img(tmp_path, image):
    a = tmp_path / "a.bin"
    a.write_bytes(image)
    changed = bytearray(image)
    changed[0x10:0x14] = b"\x01\x02\x03\x04"
    b = tmp_path / "b.img"
    b.write_bytes(bytes(changed) + chirp_common.CloneModeRadio.MAGIC
                  + b"e30=")  # base64 of "{}"
    out = io.StringIO()
    total = compare_images.compare([a, b], out=out)
    assert total == len([i for i in range(0x10, 0x14) if image[i] != changed[i]])
    assert "0x0010" in out.getvalue()
