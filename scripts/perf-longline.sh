#!/usr/bin/env bash
# perf-longline.sh — 값 창(셀 보기)의 **긴 한 줄** 열기 · 다시 그리기 · 메모리 측정(T-555 · journal 11-29 §14와 같은 틀 · 12-10).
#   방법 = Xvfb(1600×1000) 아래 앱(실제 창 · 포커스 안 빼앗음 `NSQL_NO_ACTIVATE`) · 격리 홈 SQLite 임시 파일에 한 줄 글 값 하나 →
#   기동 명령 `run.all` → 표식(`mem.dump` 파일이 생긴 시각) 바로 뒤 `cellview.open:0;1` → `/proc/<pid>` 5 ms 표본(CPU · RSS)으로
#   ① 열기 → 한가해짐(표식 뒤 첫 CPU부터 "1초 넘게 쉬면 열기 끝"의 마지막 CPU까지) ② 다시 그리기 1회(`xrefresh` 뒤 CPU가 0.5초 쉴 때까지)
#   ③ RSS 열기 전 → 후 ④ 최고치(VmHWM). 크기별 `--reps`회 중앙값. 끝나면 앱(자기가 띄운 PID)을 끝내고 임시 파일 · 격리 홈을 지운다.
#   사용: scripts/perf-longline.sh [--exe <nexa-sql>] [--nsql <nsql>] [--sizes "1 8 32"] [--hangul 8] [--reps 3] [--tag <이름>]
#   산출 = target/perf-longline/<시각>[-<태그>]/summary.txt(표) + raw.tsv(실행마다). 성능 판정 흐름(perf.sh)과 별개 · Debug/Release 표시는 --tag로.
export MSYS2_ENV_CONV_EXCL="${MSYS2_ENV_CONV_EXCL:+$MSYS2_ENV_CONV_EXCL;}NSQL_STARTUP_CMD"   # Git Bash 가 기동 명령 값(`a:b:c`)을 경로 목록으로 보고 `;` 로 바꿔 넘기지 않게(T-596 · 12-30)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/xvfb.sh"
. "$ROOT/scripts/lib/pyhere.sh"
EXE="$ROOT/target/debug/nexa-sql"; NSQL="$ROOT/target/debug/nsql"; SIZES="1 8 32"; HANGUL=8; REPS=3; TAG=""
while [ $# -gt 0 ]; do case $1 in --exe) EXE=$2; shift;; --nsql) NSQL=$2; shift;; --sizes) SIZES=$2; shift;; --hangul) HANGUL=$2; shift;;
  --reps) REPS=$2; shift;; --tag) TAG=$2; shift;; -h|--help) sed -n '2,8p' "$0"; exit 0;; esac; shift; done
OUT="$ROOT/target/perf-longline/$(date +%Y%m%d-%H%M%S)${TAG:+-$TAG}"; mkdir -p "$OUT"
WK=$(mktemp -d "${TMPDIR:-/tmp}/nsql-pll-XXXX"); trap 'rm -rf "$WK"' EXIT
echo "# perf-longline · exe=$EXE($(stat -c '%y' "$EXE" | cut -c1-16)) · sizes=$SIZES · hangul=$HANGUL · reps=$REPS · DISPLAY=${DISPLAY:-} · $(date '+%F %T')" > "$OUT/summary.txt"
pyhere "$EXE" "$NSQL" "$WK" "$OUT" "$SIZES" "$HANGUL" "$REPS" <<'PY'
import os, sys, time, signal, sqlite3, subprocess, statistics, shutil
exe, nsql, wk, out, sizes, hangul, reps = sys.argv[1:8]
sizes = [int(x) for x in sizes.split()]; hangul = int(hangul) if hangul else 0; reps = int(reps)
TICK = os.sysconf("SC_CLK_TCK")
def cpu(pid):
    with open(f"/proc/{pid}/stat") as f: p = f.read().rsplit(")", 1)[1].split()
    return (int(p[11]) + int(p[12])) / TICK
def mem(pid):
    rss = hwm = 0
    with open(f"/proc/{pid}/status") as f:
        for l in f:
            if l.startswith("VmRSS:"): rss = int(l.split()[1]) // 1024
            elif l.startswith("VmHWM:"): hwm = int(l.split()[1]) // 1024
    return rss, hwm
def make_text(mb, kind):
    n = mb * 1024 * 1024
    unit = '{"id":12345,"name":"abcdefgh","v":[1,2,3],"ok":true},' if kind == "ascii" else '{"이름":"한글 데이터","값":[1,2,3],"memo":"abc 가나다"},'
    b = unit.encode(); reps_ = n // len(b) + 1
    return (unit * reps_).encode()[:n].decode("utf-8", "ignore")
cases = [(f"한 줄 {mb} MB", mb, "ascii") for mb in sizes] + ([(f"한글 섞인 한 줄 {hangul} MB", hangul, "hangul")] if hangul else [])
raw = open(os.path.join(out, "raw.tsv"), "w"); raw.write("case\trep\topen_s\tredraw_s\trss_before\trss_after\thwm\n")
rows = []
for label, mb, kind in cases:
    res = []
    for r in range(reps):
        home = os.path.join(wk, f"h-{kind}-{mb}-{r}"); os.makedirs(home)
        open(os.path.join(home, "settings.conf"), "w").write("ui.lang=en\ndemo.prompted=on\nexplorer.details=off\n")
        db = os.path.join(home, "d.sqlite"); c = sqlite3.connect(db); c.execute("CREATE TABLE b (id INTEGER, v TEXT)")
        c.execute("INSERT INTO b VALUES (1, ?)", (make_text(mb, kind),)); c.commit(); c.close()
        env = dict(os.environ, NSQL_HOME=home)
        subprocess.run([nsql, "conn", "add", "lite", f"sqlite:{db}", "-d", "sqlite", "--no-prompt"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
        q = os.path.join(home, "q.sql"); open(q, "w").write("SELECT id, v FROM b;\n")
        mark = os.path.join(home, "mark.txt")
        cmd = f"open:{q},@connected:@after:1500:run.all,@connected:@after:5000:mem.dump:{mark},@connected:@after:5050:cellview.open:0;1"
        env.update(NSQL_STARTUP_CMD=cmd, NSQL_NO_ACTIVATE="1")
        for k in ("NSQL_HEADLESS",): env.pop(k, None)
        p = subprocess.Popen([exe, "lite"], env=env, stdout=open(os.path.join(home, "out.txt"), "w"), stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        try:
            t_end = time.time() + 30
            while not os.path.exists(mark) and time.time() < t_end and p.poll() is None: time.sleep(0.005)
            if not os.path.exists(mark): raise RuntimeError("표식 없음(접속 · 실행 실패)")
            t0 = os.path.getmtime(mark); rss0, _ = mem(p.pid)
            # 열기: 표식 뒤 CPU가 처음 움직인 때부터, 1초 넘게 쉬면 그 앞의 마지작 움직임이 끝
            last_c = cpu(p.pid); last_busy = None; first_busy = None; limit = time.time() + 30 + mb * 3
            while time.time() < limit:
                time.sleep(0.005); now = time.time(); c_ = cpu(p.pid)
                if c_ > last_c:
                    if now >= t0:
                        first_busy = first_busy or now; last_busy = now
                    last_c = c_
                elif last_busy and now - last_busy > 1.0: break
            open_s = (last_busy - t0) if last_busy else float("nan")
            time.sleep(0.3); rss1, _ = mem(p.pid)
            # 다시 그리기 1회: xrefresh 뒤 CPU가 0.5초 쉴 때까지
            last_c = cpu(p.pid); t1 = time.time(); subprocess.run(["xrefresh"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            lb = None; lim = time.time() + 20
            while time.time() < lim:
                time.sleep(0.005); now = time.time(); c_ = cpu(p.pid)
                if c_ > last_c: lb = now; last_c = c_
                elif (lb and now - lb > 0.5) or (not lb and now - t1 > 1.5): break
            redraw_s = (lb - t1) if lb else 0.0
            _, hwm = mem(p.pid)
            res.append((open_s, redraw_s, rss0, rss1, hwm))
            raw.write(f"{label}\t{r}\t{open_s:.3f}\t{redraw_s:.3f}\t{rss0}\t{rss1}\t{hwm}\n"); raw.flush()
        except Exception as e:
            raw.write(f"{label}\t{r}\tERROR {e}\n")
        finally:
            if p.poll() is None:
                p.terminate()
                try: p.wait(5)
                except subprocess.TimeoutExpired: p.kill(); p.wait()
            if "panicked" in open(os.path.join(home, "out.txt"), errors="replace").read(): raw.write(f"{label}\t{r}\tPANIC\n")
            shutil.rmtree(home, ignore_errors=True)
    if res:
        med = lambda i: statistics.median([x[i] for x in res])
        rng = lambda i: f"{min(x[i] for x in res):.2f}~{max(x[i] for x in res):.2f}"
        rows.append(f"| {label} | {med(0):.2f}초 ({rng(0)}) | {med(1)*1000:.0f} ms ({rng(1)}초) | {int(med(2))}→{int(med(3))} MB | {int(med(4))} MB |")
    else:
        rows.append(f"| {label} | 실패 | – | – | – |")
s = open(os.path.join(out, "summary.txt"), "a")
s.write("\n| 글 셀 | 열기 → 한가해짐(중앙값 · 범위) | 다시 그리기 1회 | RSS 열기 전 → 후 | 최고치(HWM) |\n|---|---|---|---|---|\n")
s.write("\n".join(rows) + "\n")
PY
echo "산출 = $OUT/summary.txt"; cat "$OUT/summary.txt"
