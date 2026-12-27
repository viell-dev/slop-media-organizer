"""Make a short tone in DSD, which FFmpeg cannot write: python3 dsd.py tone.dsf or tone.dff."""

import math
import struct
import sys

RATE = 2_822_400
SAMPLES = int(RATE * 0.07) // 8 * 8
BLOCK = 4096


def bits():
    """One bit for each sample, whose mean over a short time follows the wave."""
    first = second = 0.0
    out = 1
    for index in range(SAMPLES):
        wave = math.sin(2 * math.pi * 440 * index / RATE) / 8
        first += wave - out
        second += first - 2 * out
        out = 1 if second >= 0 else -1
        yield out > 0


def packed(places):
    """The bits as bytes, which have the first one at the first of these places."""
    sound = bytearray(SAMPLES // 8)
    for index, bit in enumerate(bits()):
        sound[index // 8] |= bit << places[index % 8]
    return bytes(sound)


def dsf():
    sound = packed(range(8))
    sound += bytes(-len(sound) % BLOCK)
    form = struct.pack("<4sQ6IQ2I", b"fmt ", 52, 1, 0, 1, 1, RATE, 1, SAMPLES, BLOCK, 0)
    size = 28 + len(form) + 12 + len(sound)
    data = struct.pack("<4sQ", b"data", 12 + len(sound)) + sound
    return struct.pack("<4sQQQ", b"DSD ", 28, size, 0) + form + data


def dff():
    def chunk(name, content):
        return struct.pack(">4sQ", name, len(content)) + content + bytes(len(content) % 2)

    kind = b"not compressed"
    about = [
        chunk(b"FS  ", struct.pack(">I", RATE)),
        chunk(b"CHNL", struct.pack(">H4s", 1, b"C   ")),
        chunk(b"CMPR", b"DSD " + bytes([len(kind)]) + kind),
    ]
    parts = [
        chunk(b"FVER", b"\x01\x05\0\0"),
        chunk(b"PROP", b"SND " + b"".join(about)),
        chunk(b"DSD ", packed(range(7, -1, -1))),
    ]
    return chunk(b"FRM8", b"DSD " + b"".join(parts))


for path in sys.argv[1:]:
    with open(path, "wb") as file:
        file.write(dsf() if path.endswith(".dsf") else dff())
