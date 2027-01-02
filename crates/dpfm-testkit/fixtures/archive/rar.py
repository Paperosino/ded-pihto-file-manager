"""Small single-member stored archives, without proprietary encoders."""
from struct import pack
from zlib import crc32


def rar4(name, data):
    def header(kind, flags, body):
        block = pack("<BHH", kind, flags, len(body) + 7) + body
        return pack("<H", crc32(block) & 0xffff) + block

    record = pack("<IIBIIBBHI", len(data), len(data), 3, crc32(data),
                  0x50210000, 20, 0x30, len(name), 0o100644) + name
    return (b"Rar!\x1a\x07\0" + header(0x73, 0, bytes(6))
            + header(0x74, 0x8000, record) + data + header(0x7b, 0, b""))


def rar5(name, data):
    def integer(number):
        if number < 128:
            return bytes([number])
        return bytes([128 | (number & 127)]) + integer(number >> 7)

    def header(*fields):
        body = b"".join(integer(v) if isinstance(v, int) else v for v in fields)
        block = integer(len(body)) + body
        return pack("<I", crc32(block)) + block

    record = header(2, 2, len(data), 4, len(data), 0o100644,
                    pack("<I", crc32(data)), 0, 1, len(name), name)
    return (b"Rar!\x1a\x07\x01\0" + header(1, 0, 0)
            + record + data + header(5, 0, 0))
