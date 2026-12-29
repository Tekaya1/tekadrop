"""Puts two newer attributes into the compiled manifest (see the note there).

Android recognizes an attribute by its number, not by its name, so only the
number in the table of the binary file has to change. Both are the highest
number on their element, before and after, which keeps the required order.
"""
import struct
import sys

NUMBERS = {
    0x010104F0: 0x01010603,  # requestLegacyExternalStorage
    0x010104E6: 0x01010599,  # foregroundServiceType
}
RESOURCE_MAP = 0x0180

path = sys.argv[1]
data = bytearray(open(path, "rb").read())
at, left = 8, dict(NUMBERS)
while at < len(data):
    kind, _, size = struct.unpack_from("<HHI", data, at)
    if kind == RESOURCE_MAP:
        for place in range(at + 8, at + size, 4):
            (number,) = struct.unpack_from("<I", data, place)
            if number in left:
                struct.pack_into("<I", data, place, left.pop(number))
    at += size
if left:
    sys.exit(f"not found in the manifest: {[hex(n) for n in left]}")
open(path, "wb").write(data)
