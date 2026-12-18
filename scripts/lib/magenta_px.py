# 마젠타 근처 픽셀 수(R>200 · G<80 · B>200) — 인자 = PNG 경로
# 표준 모듈만 쓴다(12-19 · PIL이 없는 PC에서 값이 비어 V1 color-list · syntax-colors가 실패) — 8비트 RGB/RGBA · 비인터레이스 PNG
#   (앱의 `capture:` 산출물 = crates/nexa-sql/src/png.rs)만 읽는다. 다른 꼴이면 오류로 끝낸다.
import struct
import sys
import zlib


def pixels(path):
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise SystemExit("not a PNG: " + path)
    pos, idat, w = 8, b"", 0
    h = bpp = 0
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos : pos + 8])
        body = data[pos + 8 : pos + 8 + n]
        pos += 12 + n
        if kind == b"IHDR":
            w, h, depth, color, _, _, lace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or color not in (2, 6) or lace != 0:
                raise SystemExit("unsupported PNG (need 8-bit RGB/RGBA, non-interlaced)")
            bpp = 3 if color == 2 else 4
        elif kind == b"IDAT":
            idat += body
        elif kind == b"IEND":
            break
    raw = zlib.decompress(idat)
    stride = w * bpp
    prev = bytearray(stride)
    p = 0
    for _ in range(h):
        f = raw[p]
        row = bytearray(raw[p + 1 : p + 1 + stride])
        p += 1 + stride
        if f == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 255
        elif f == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 255
        elif f == 3:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((a + prev[i]) >> 1)) & 255
        elif f == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                pr = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                row[i] = (row[i] + pr) & 255
        elif f != 0:
            raise SystemExit("bad PNG filter")
        yield row, bpp
        prev = row


count = 0
for row, bpp in pixels(sys.argv[1]):
    for i in range(0, len(row), bpp):
        if row[i] > 200 and row[i + 1] < 80 and row[i + 2] > 200:
            count += 1
print(count)
