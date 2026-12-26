"""win-proc.py — Windows 성능 측정의 작은 조회기(win-common.sh가 부른다 · 표준 라이브러리만 · 창 없음 · 다른 프로세스는 읽기만).
  stat <winpid>      → `private ws cpu_ms threads`(바이트 · 바이트 · ms · 개) — 없는 PID = 종료 코드 1
  sections <exe>     → `text const unwind`(바이트 · PE 섹션 .text · .rdata · .pdata의 VirtualSize)
  busy <초>          → 그동안의 전체 CPU 사용률(%) — GetSystemTimes 차이"""
import ctypes, struct, sys, time
from ctypes import wintypes as w
k = ctypes.WinDLL("kernel32", use_last_error=True)


class Pmc(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in (
        "peak_ws", "ws", "qpp", "qp", "qpnp", "qnp", "pagefile", "peak_pagefile", "private")]


class Te(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("tid", w.DWORD), ("pid", w.DWORD),
                ("base", w.LONG), ("delta", w.LONG), ("flags", w.DWORD)]


k.OpenProcess.restype = w.HANDLE
k.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
k.CloseHandle.argtypes = [w.HANDLE]
k.K32GetProcessMemoryInfo.argtypes = [w.HANDLE, ctypes.c_void_p, w.DWORD]
k.GetProcessTimes.argtypes = [w.HANDLE] + [ctypes.POINTER(w.FILETIME)] * 4
k.CreateToolhelp32Snapshot.restype = w.HANDLE
k.CreateToolhelp32Snapshot.argtypes = [w.DWORD, w.DWORD]
k.Thread32First.argtypes = k.Thread32Next.argtypes = [w.HANDLE, ctypes.POINTER(Te)]


def ft(x):
    return (x.dwHighDateTime << 32) | x.dwLowDateTime      # 100 ns


def stat(pid):
    h = k.OpenProcess(0x1000, False, pid)                    # PROCESS_QUERY_LIMITED_INFORMATION
    if not h:
        return 1
    m = Pmc(cb=ctypes.sizeof(Pmc))
    t = [w.FILETIME() for _ in range(4)]
    ok = k.GetProcessTimes(h, *[ctypes.byref(x) for x in t]) and k.K32GetProcessMemoryInfo(h, ctypes.byref(m), m.cb)
    k.CloseHandle(h)
    if not ok:
        return 1
    n, s, e = 0, k.CreateToolhelp32Snapshot(4, 0), Te(size=ctypes.sizeof(Te))
    more = k.Thread32First(s, ctypes.byref(e))
    while more:
        n += e.pid == pid
        more = k.Thread32Next(s, ctypes.byref(e))
    k.CloseHandle(s)
    print(m.private, m.ws, (ft(t[2]) + ft(t[3])) // 10000, n)
    return 0


def sections(path):
    b = open(path, "rb").read(65536)
    pe = struct.unpack_from("<I", b, 0x3C)[0]
    if b[pe:pe + 4] != b"PE\0\0":
        return 1
    num, opt = struct.unpack_from("<H", b, pe + 6)[0], struct.unpack_from("<H", b, pe + 20)[0]
    got = {}
    for i in range(num):
        o = pe + 24 + opt + 40 * i
        name = b[o:o + 8].rstrip(b"\0").decode("ascii", "replace")
        got[name] = got.get(name, 0) + struct.unpack_from("<I", b, o + 8)[0]
    print(got.get(".text", 0), got.get(".rdata", 0), got.get(".pdata", 0))
    return 0


def busy(secs):
    def snap():
        t = [w.FILETIME() for _ in range(3)]
        k.GetSystemTimes(*[ctypes.byref(x) for x in t])
        return [ft(x) for x in t]                            # idle · kernel(idle 포함) · user
    a = snap(); time.sleep(secs); b = snap()
    total = (b[1] - a[1]) + (b[2] - a[2])
    print(round(100 * (total - (b[0] - a[0])) / total) if total else 0)
    return 0


cmd, arg = sys.argv[1], sys.argv[2]
sys.exit({"stat": lambda: stat(int(arg)), "sections": lambda: sections(arg), "busy": lambda: busy(float(arg))}[cmd]())
