# pngbox.py <a.png> <b.png> [x0 y0 x1 y1] — 두 PNG(RGB 8비트 = 기동 명령 `capture:`의 형식)의 다른 화소 수와 그 둘레 상자.
#   상자를 주면 그 안만 센다. 출력 한 줄 = `<폭>x<높이> diff=<n>[ box=(x0,y0)-(x1,y1)]` · 크기가 다르면 `SIZE …`.
#   표준 라이브러리만(V1 장면의 화소 판정용 · T-209 · T-247).
import sys, zlib, struct
def load(p):
    d = open(p, "rb").read(); i = 8; idat = b""; w = h = 0
    while i < len(d):
        n, t = struct.unpack(">I4s", d[i:i+8]); c = d[i+8:i+8+n]; i += 12 + n
        if t == b"IHDR": w, h, bd, ct = struct.unpack(">IIBB", c[:10]); assert (bd, ct) == (8, 2)
        elif t == b"IDAT": idat += c
    raw = zlib.decompress(idat); st = w * 3 + 1; rows = []; prev = bytearray(w * 3)
    for y in range(h):
        f = raw[y * st]; r = bytearray(raw[y * st + 1:(y + 1) * st])
        if f == 1:
            for x in range(3, len(r)): r[x] = (r[x] + r[x - 3]) & 255
        elif f == 2:
            for x in range(len(r)): r[x] = (r[x] + prev[x]) & 255
        elif f == 3:
            for x in range(len(r)): r[x] = (r[x] + ((r[x - 3] if x >= 3 else 0) + prev[x]) // 2) & 255
        elif f == 4:
            for x in range(len(r)):
                a = r[x - 3] if x >= 3 else 0; b = prev[x]; c = prev[x - 3] if x >= 3 else 0
                p = a + b - c; pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                r[x] = (r[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(r)); prev = r
    return w, h, rows
a = load(sys.argv[1]); b = load(sys.argv[2])
if a[:2] != b[:2]: print("SIZE", a[:2], b[:2]); sys.exit()
bx = [int(v) for v in sys.argv[3:7]] if len(sys.argv) >= 7 else [0, 0, a[0] - 1, a[1] - 1]
n = 0; x0 = y0 = 10**9; x1 = y1 = -1
for y in range(max(bx[1], 0), min(bx[3], a[1] - 1) + 1):
    if a[2][y] != b[2][y]:
        for x in range(max(bx[0], 0), min(bx[2], a[0] - 1) + 1):
            if a[2][y][3*x:3*x+3] != b[2][y][3*x:3*x+3]:
                n += 1; x0 = min(x0, x); x1 = max(x1, x); y0 = min(y0, y); y1 = max(y1, y)
print(f"{a[0]}x{a[1]} diff={n}" + (f" box=({x0},{y0})-({x1},{y1})" if n else ""))
