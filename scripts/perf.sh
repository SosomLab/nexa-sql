#!/usr/bin/env bash
# perf.sh — 한 명령 측정 흐름(사용자 12-03 "정규화된 검증 방법을 통해 지속적으로 시도/관리" · docs/129 · verify.sh와 같은 골격).
#   속도(구간별) · 메모리(구간별) · 실행 파일 크기 · 빌드 시간을 **같은 절차**로 재고, 저장소의 기준선과 대조해 판정한다.
#   결과 = target/perf/<시각>/summary.txt(사람용 · 첫 줄 = REGRESS n · BETTER n · PASS n · NOBASE n) + metrics.tsv(기계용) + 단계별 원 로그.
#   기준선 = perf/baseline-<os>.tsv(저장소 · OS별) — 올리는 것은 `--update-baseline`으로만(= 후퇴 승인 · 사용자 확인 뒤 · 커밋에 사유).
# 사용:
#   scripts/perf.sh --level quick          # 크기 · 기동 · 2 MB 열기 · 10만 행(조회 구간 + 메모리 4시점) · CLI wall  (≈ 10분 + 첫 Release 빌드)
#   scripts/perf.sh --level full           # quick + 큰 파일(6 · 20 · 65 MB) · 누수 주기 · 빌드 시간(증분 · 전체 --timings)
#   옵션: --no-build(있는 Release lite를 그대로 쓴다) · --only <단계,…>(size,startup,scenario,palette,deco,type,longtype,memory,tree,cli,build) ·
#         --update-baseline(이번 값으로 기준선을 쓴다) · --runs <N>(기동 반복 · 기본 quick 5 / full 10 · Windows 15) · --out <폴더> ·
#         --lite-dir <폴더>(그 폴더의 nexa-sql · nsql · SQLite 확장을 잰다 = 프로필 변형 비교 · 빌드 안 함)
# 원칙:
#   · 측정 대상 = **Release lite**(배포하는 판 · D-363) — 전용 폴더 target/lite에 빌드하고 거기 exe를 그대로 쓴다(target/release를 건드리지 않는다).
#     SQLite는 lite에서 확장이라 같은 빌드의 cdylib를 `scripts/lite-dev-drivers.sh`로 드라이버 폴더에 놓고 `NSQL_DRIVER_DIR`로 준다.
#   · 격리 설정 폴더(`NSQL_HOME` = OS 임시의 nsql-perf-*) · 입력 주입 0 · `NSQL_NO_ACTIVATE=1` · 끝나면 격리 홈 삭제(시험 자료는 target/perf/data에 남겨 재사용).
#   · 조용한 기계에서만 뜻이 있다 — 다른 cargo · rustc가 돌고 있으면 시작을 거부한다(`--force`로 무시 · 결과에 표시).
#   · 실패해도 끝까지 간다 · 못 잰 지표는 metrics.tsv에 없다(요약에 `MISSING`) · 종료 코드 = REGRESS 수(+ 실패 단계 수).
#   · 실서버 수치는 재지 않는다(네트워크 변동 = 기준선 부적합 · 익명화) — 필요하면 기존 `*-perf-all` 스크립트를 env와 함께 따로.
# 지표 키(metrics.tsv 첫 칸 · 기준선과 같은 이름): size.* · start.* · open.* · query.* · mem.* · cli.* · build.* — docs/129 §4 표가 원장.
export MSYS2_ENV_CONV_EXCL="${MSYS2_ENV_CONV_EXCL:+$MSYS2_ENV_CONV_EXCL;}NSQL_STARTUP_CMD"   # Git Bash 가 기동 명령 값(`a:b:c`)을 경로 목록으로 보고 `;` 로 바꿔 넘기지 않게(T-596 · 12-30)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
LEVEL=quick; NOBUILD=0; ONLY=""; UPDATE=0; RUNS=""; OUT=""; FORCE=0; LITE_DIR=""; VISIBLE=0
while [ $# -gt 0 ]; do case "$1" in
  --level) LEVEL=$2; shift 2;; --no-build) NOBUILD=1; shift;; --only) ONLY=$2; shift 2;; --update-baseline) UPDATE=1; shift;;
  --runs) RUNS=$2; shift 2;; --out) OUT=$2; shift 2;; --force) FORCE=1; shift;; --visible) VISIBLE=1; shift;; --lite-dir) LITE_DIR=$2; NOBUILD=1; shift 2;;
  -h|--help) sed -n '2,22p' "$0"; exit 0;; *) echo "알 수 없는 인자: $1"; exit 2;; esac; done
case "$LEVEL" in quick|full) ;; *) echo "--level quick|full"; exit 2;; esac
case "$(uname -s 2>/dev/null)" in
  Darwin) OS=macos;; Linux) OS=linux;; MINGW*|MSYS*|CYGWIN*) OS=windows;; *) OS=other;; esac
EXE=""
if [ "$OS" = windows ]; then
  # Git Bash의 `/d/…` 꼴은 앱이 읽지 못한다(기동 명령 · 설정 폴더) → 저장소 경로를 `D:/…`로.
  EXE=.exe; ROOT="$(cygpath -m "$ROOT")"
elif [ "$OS" != macos ]; then
  # macOS(12-03) · Windows(12-26) 판이 있다 — Linux는 같은 함수 이름의 공용 조각(mac-common.sh · win-common.sh의 짝)을 이어 붙이는 것이 남은 일(docs/129 §6).
  echo "perf.sh: 이 OS($OS)의 측정 부품 연결은 아직 없다 — macOS에서 돌리거나 기존 ${OS}-perf-all 스크립트를 쓴다(docs/129 §6)"; exit 2
fi
case "$OS" in windows) . "$ROOT/scripts/win-common.sh";; *) . "$ROOT/scripts/mac-common.sh";; esac
. "$ROOT/scripts/lib/board.sh"
. "$ROOT/scripts/lib/pyhere.sh"
# Windows = 15회(12-26 실측: 5회의 최솟값은 같은 판에서 75 ↔ 92 ms로 갈렸고 15회는 89 ↔ 94 ms · 한 번이 3초라 +1분 남짓).
[ -z "$RUNS" ] && { if [ "$OS" = windows ]; then RUNS=15; elif [ "$LEVEL" = full ]; then RUNS=10; else RUNS=5; fi; }
STAMP=$(date +%Y%m%d-%H%M%S); OUT="${OUT:-$ROOT/target/perf/$STAMP}"; mkdir -p "$OUT"
[ "$OS" = windows ] && OUT="$(cygpath -m "$(cd "$OUT" && pwd)")"
SUM="$OUT/summary.txt"; MET="$OUT/metrics.tsv"; : > "$MET"
# ★ 기본 = 헤드리스(사용자 12-04 "자꾸 포커스가 이동해서 다른 작업을 할 수가 없어"): 앱 자체 헤드리스(`NSQL_HEADLESS=1` · D-436 —
#   창이 화면에 뜨지 않고 Dock · 활성화 · 포커스 · 입력과 분리 · 첫 프레임은 앱이 스스로 그린다)로 띄운다. 실제 창으로 재려면
#   `--visible`(사용자가 자리를 비웠을 때만 — 창이 수십 번 뜨며 전경을 가져간다). 두 방식의 값은 서로 견줄 수 없으므로
#   (화면 서버 합성 · 표면 수가 다르다) **기준선 파일을 따로** 둔다: 헤드리스 = baseline-<os>.tsv · 실제 창 = baseline-<os>-visible.tsv.
if [ "$VISIBLE" = 1 ]; then MODE=visible; BASE="$ROOT/perf/baseline-$OS-visible.tsv"; unset NSQL_HEADLESS NSQL_NO_ACTIVATE
else MODE=headless; BASE="$ROOT/perf/baseline-$OS.tsv"; export NSQL_HEADLESS=1 NSQL_NO_ACTIVATE=1; fi
# `--lite-dir <폴더>` = 다른 폴더의 Release 판을 잰다(프로필 변형 비교용 · 빌드하지 않는다 · 기준선은 고치지 않는 것이 보통).
LITE="${LITE_DIR:-$ROOT/target/lite/release}"; case "$LITE" in /*|[A-Za-z]:*) ;; *) LITE="$ROOT/$LITE";; esac
APP="$LITE/nexa-sql$EXE"; NSQL="$LITE/nsql$EXE"
DATA="$ROOT/target/perf/data"; mkdir -p "$DATA"
HOME_DIR=$(mktemp -d "${TMPDIR:-/tmp}/nsql-perf-XXXXXX"); [ "$OS" = windows ] && HOME_DIR="$(cygpath -m "$HOME_DIR")"
COMMIT=$(git rev-parse --short HEAD 2>/dev/null); DIRTY=$(git status --porcelain 2>/dev/null | grep -c .)
BID="perf-$STAMP"; SES="${BOARD_SESSION:-협업}"
FAILN=0; NOTE=""
want() { [ -z "$ONLY" ] || printf ',%s,' "$ONLY" | grep -q ",$1,"; }
# 지표 한 줄: 키 · 값 · 단위 · 반복 수 · 흔들림(최소~최대 또는 빈칸).
m() { printf '%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "${4:-1}" "${5:-}" >> "$MET"; }
log() { echo "[perf] $*"; }
num() { printf '%s' "$1" | grep -Eq '^-?[0-9]+(\.[0-9]+)?$'; }
EDIT_RESTORE=""
cleanup() {
  # 내용 변경 증분 측정 중에 끊겼으면 원본을 되돌린다(소스에 흔적을 남기지 않는다).
  [ -n "${EDIT_RESTORE:-}" ] && [ -f "$OUT/edit-backup.rs" ] && cp -p "$OUT/edit-backup.rs" "$EDIT_RESTORE"
  [ -n "${HOME_DIR:-}" ] && [ -d "$HOME_DIR" ] && rm -rf "$HOME_DIR"
}
trap cleanup EXIT

# ── 0. 조용한 기계인가 ───────────────────────────────────────────────────────────────────────────
BUSY=$(busy_builds)
if [ "${BUSY:-0}" -gt 0 ] && [ "$FORCE" = 0 ]; then
  echo "perf.sh: 다른 빌드가 돌고 있다(cargo/rustc ${BUSY}개) — 측정이 흔들린다. 끝난 뒤 다시 돌리거나 --force"; exit 3
fi
[ "${BUSY:-0}" -gt 0 ] && NOTE="$NOTE busy=$BUSY"
RUNNING=$(running_apps "$ROOT")
[ "${RUNNING:-0}" -gt 0 ] && NOTE="$NOTE app-running=$RUNNING"
board start "$BID" "$SES" "perf --level $LEVEL${ONLY:+ --only $ONLY}" "$([ "$LEVEL" = full ] && echo 60 || echo 15)" >/dev/null 2>&1

# ── 1. 빌드(Release lite + SQLite 확장) ──────────────────────────────────────────────────────────
s_release() {
  [ "$NOBUILD" = 1 ] && { [ -x "$APP" ] && [ -x "$NSQL" ] || { echo "Release lite 없음: $APP"; return 1; }; echo "--no-build: 있는 판 그대로"; return 0; }
  local t0=$SECONDS
  CARGO_TARGET_DIR="$ROOT/target/lite" cargo build --release -p nexa-sql -p nsql-cli -p nsql-driver-sqlite \
    --no-default-features --features nexa-sql/driver-oracle-oci,nsql-cli/driver-oracle-oci 2>&1 | grep -E '^(warning|error)|Finished|Compiling nexa-sql'
  [ "${PIPESTATUS[0]}" = 0 ] || return 1
  # 빈 창 바닥 측정용 예제(T-546) — 따로 부른다(`--example`을 위 명령에 함께 주면 cargo가 실행 파일을 빼고 예제만 만든다 · 12-04 실측).
  CARGO_TARGET_DIR="$ROOT/target/lite" cargo build --release -p nexa-sql --example bare_window \
    --no-default-features --features nexa-sql/driver-oracle-oci 2>&1 | grep -E '^(warning|error)|Finished'
  [ "${PIPESTATUS[0]}" = 0 ] || return 1
  echo "release lite build ${SECONDS}s(이번 호출 $((SECONDS - t0))s)"
}
s_drivers() {
  DRV="$ROOT/target/perf/drivers"; rm -rf "$DRV"
  bash "$ROOT/scripts/lite-dev-drivers.sh" -s "$LITE" -o "$DRV" -i sqlite || return 1
  export NSQL_DRIVER_DIR="$DRV"
}
gen_data() {
  [ -f "$DATA/rows100k.sql" ] && [ -f "$DATA/mid2m.sql" ] && { [ "$LEVEL" != full ] || [ -f "$DATA/big65m.sql" ]; } && return 0
  pyhere "$DATA" "$LEVEL" <<'PY'
import random, sys; random.seed(7); D=sys.argv[1]; full=sys.argv[2]=="full"
tables=["orders","customers","products","invoices","shipments","emp","dept"]; cols=["id","name","amount","created_at","status","project_cd","qty","memo"]
def line(i, ko):
    t=random.choice(tables); c=random.choice(cols); c2=random.choice(cols)
    if i%7==0: return f"-- section {i}: {'주석 한글 설명 줄' if ko else 'comment line'} {random.randint(1,999999)}"
    if i%5==0: return f"INSERT INTO {t} ({c}, {c2}, status) VALUES ({i}, '{'값_' if ko else 'v_'}{random.randint(1,99999)}', 'A');"
    if i%3==0: return f"UPDATE {t} SET {c} = {c} + {random.randint(1,50)} WHERE {c2} = {i} AND status IN ('A','B');"
    return f"SELECT {c}, {c2}, COUNT(*) AS cnt FROM {t} WHERE {c} > {i} GROUP BY {c}, {c2} ORDER BY cnt DESC;"
def gen(name, target, ko=False, crlf=False):
    eol="\r\n" if crlf else "\n"; size=0; i=0
    with open(f"{D}/{name}","w",encoding="utf-8",newline="") as f:
        while size<target: s=line(i,ko)+eol; f.write(s); size+=len(s.encode()); i+=1
gen("mid2m.sql",2_000_000)
if full:
    gen("big6m.sql",6_400_000); gen("big20m_ko_crlf.sql",20_000_000,True,True); gen("big65m.sql",65_000_000)
q="WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<%d)\nSELECT x AS id, 'name_'||x AS name, x*1.5 AS amount, 'status'||(x%%7) AS status, 'memo text for row '||x AS memo FROM n;\n"
open(f"{D}/rows100k.sql","w").write(q%100000); open(f"{D}/rows200.sql","w").write(q%200)
PY
}
prep_home() {
  export NSQL_HOME="$HOME_DIR" NSQL_NO_ACTIVATE=1
  # 창 크기를 고정한다 — 창 표면이 메모리의 가장 큰 몫이라(12-03 실측: 유휴 19.8 MB · 결과를 띄우면 79.3 MB) 창 크기 · 디스플레이 배율이
  #   다르면 값이 비교되지 않는다. 배율은 고칠 수 없으므로 지표로 함께 적는다(env.display_scale · 기준선과 다르면 메모리 판정은 참고).
  printf 'ui.lang=en\ndemo.prompted=on\nproject.autosave=off\nwindow.main_size=1400,900\n' > "$HOME_DIR/settings.conf"
  env_metrics   # 화면 · 기계 부하(OS별 · 판정하지 않는 참고 지표)
  "$NSQL" conn add Local "sqlite:$HOME_DIR/local.sqlite" -d sqlite --no-prompt >/dev/null 2>&1 || { echo "프로필 Local 만들기 실패"; return 1; }
  # 빌드 직후 첫 실행은 버린다(디스크 캐시 · 서명 검사 · 26 §7-5).
  #   ★ 이 실행으로 **모니터 목록도 읽어 창을 한 모니터에 고정한다**(12-04 실측): 모니터가 둘(배율 2 · 1)이면 새 창이 "그때 쓰고 있던"
  #   모니터에 생겨 창 표면이 20.2 MB(2800×1800) ↔ 5.0 MB(1400×900)로 갈렸다 = 같은 판의 메모리가 실행마다 36 ↔ 84 ↔ 110 MB로
  #   보이던 원인. 배율이 가장 큰 모니터 가운데 맨 왼쪽(앱의 `window.monitor` 번호 = 왼쪽부터 1)을 고른다.
  NSQL_TRACE_WINDOW=1 "$APP" >/dev/null 2>"$OUT/monitors.txt" & local p=$!; sleep 4; kill $p 2>/dev/null; wait $p 2>/dev/null
  local mon; mon=$(sed -n 's/^monitor \([0-9]*\):.* scale=\([0-9.]*\).*/\2 \1/p' "$OUT/monitors.txt" | sort -k1,1nr -k2,2n | head -1)
  if [ -n "$mon" ]; then
    printf 'window.monitor=%s\n' "${mon##* }" >> "$HOME_DIR/settings.conf"
    m env.monitor_count "$(grep -c '^monitor ' "$OUT/monitors.txt")" count
    m env.win_scale_x100 "$(awk -v s="${mon%% *}" 'BEGIN{printf "%d", s * 100}')" count
    echo "창 고정: 모니터 ${mon##* }(배율 ${mon%% *}) · $(grep -c '^monitor ' "$OUT/monitors.txt")대"
  else
    echo "모니터 목록을 못 읽음 — 창 고정 없음(표면 크기가 실행마다 다를 수 있다)"
  fi
  return 0
}

# ── 눈금(기계 상태) ─────────────────────────────────────────────────────────────────────────────
#   같은 판인데도 기계 상태(다른 앱 · 화면 서버 부하 · 전원 상태)에 따라 시간이 통째로 15~45 % 움직였다(12-03 실측 02:05 ↔ 02:16).
#   → 고정된 연산(perl 정수 합 300만 번)의 가장 빠른 소요를 **눈금**으로 함께 잰다. 기준선의 눈금과 10 % 넘게 다르면 시간 지표의
#     REGRESS · BETTER는 믿지 않는다(`NOISY`로 내린다 · 크기 · 메모리 판정은 그대로). 시작과 끝에 재어 작은 쪽.
calib() {
  local best=999999 v i n=7
  [ "$OS" = windows ] && n=25   # 성능 · 효율 코어가 섞인 CPU에서 7회의 최솟값은 33 ↔ 39 ms로 흔들렸다(12-26)
  for i in $(seq 1 $n); do
    v=$(perl -MTime::HiRes=time -e '$t=time; $s=0; $s+=$_ for 1..3000000; printf "%d", (time-$t)*1000000')
    [ "$v" -lt "$best" ] && best=$v
  done
  echo "$best"
}
CAL1=$(calib)

# ── 2. 크기 ─────────────────────────────────────────────────────────────────────────────────────
s_size() {
  local b
  for b in nexa-sql:gui nsql:cli; do
    local f="$LITE/${b%%:*}$EXE" k=${b##*:}
    [ -f "$f" ] || { echo "없음: $f"; return 1; }
    m "size.${k}_bytes" "$(fsize "$f")" bytes
    # 섹션(구간): 코드 · 상수 · 되감기 표(unwind 비용) 바이트 — 무엇을 세는지는 OS별(docs/129 §3-7).
    bin_sections "$f" | awk -v k="$k" 'NF==3 { printf "size.%s.text_bytes\t%d\tbytes\t1\t\nsize.%s.const_bytes\t%d\tbytes\t1\t\nsize.%s.unwind_bytes\t%d\tbytes\t1\t\n", k, $1, k, $2, k, $3 }' >> "$MET"
  done
  echo "크기 기록"
}

# ── 3. 기동(구간: 앱 조립 → 창 → 첫 페인트 · 3초 CPU · 유휴 메모리) ─────────────────────────────────
#   mac-startup.sh의 MEDIAN 줄 + 마지막 실행의 `[startup] … (ms, cumulative)` 표식에서 단계별 누적 시각.
s_startup() {
  local tag out
  for tag in startup:"" startup.conn:Local; do
    local t=${tag%%:*} a=${tag##*:} key=login; [ -n "$a" ] && key=conn
    out=$(bash "$ROOT/scripts/mac-startup.sh" -e "$APP" -H "$HOME_DIR" -n "$RUNS" -s 3 -t "$t" ${a:+-a "$a"})
    echo "$out"
    local med; med=$(echo "$out" | grep 'MEDIAN:')
    [ -n "$med" ] || { echo "MEDIAN 줄 없음($t)"; return 1; }
    # 흔들림 = 실행별 app-win의 최소~최대.
    local spread; spread=$(echo "$out" | sed -n 's/.*app-win *\([0-9-]*\) |.*/\1/p' | sort -n | awk 'NR==1{a=$1} {b=$1} END{print a"~"b}')
    # ★ 판정용 = **가장 빠른 실행**(min) — 사용자 앱이 떠 있는 기계에서는 화면 서버 부하로 같은 판이 378~546 ms로 흔들렸다(12-03 실측).
    #   가장 빠른 값은 "방해받지 않았을 때의 비용"에 가깝고 반복 수가 늘수록 안정된다 · 중앙값은 참고 지표로 함께 적는다.
    local best
    best=$(echo "$out" | grep -v MEDIAN | sed -n 's/.*app-win *\([0-9]*\) |.*/\1/p' | sort -n | head -1); num "${best:-}" && m "start.$key.appwin_min_ms" "$best" ms "$RUNS" "$spread"
    best=$(echo "$out" | grep -v MEDIAN | sed -n 's/.*paint +* *\([0-9]*\) |.*/\1/p' | sort -n | head -1); num "${best:-}" && m "start.$key.paint_min_ms" "$best" ms "$RUNS"
    best=$(echo "$out" | grep -v MEDIAN | sed -n 's/.*cpu([0-9]*s) *\([0-9]*\) ms.*/\1/p' | sort -n | head -1); num "${best:-}" && m "start.$key.cpu3s_min_ms" "$best" ms "$RUNS"
    m "start.$key.window_ms"  "$(echo "$med" | sed -n 's/.*window \([0-9-]*\) ms.*/\1/p')" ms "$RUNS"
    m "start.$key.appwin_ms"  "$(echo "$med" | sed -n 's/.*app-win \([0-9-]*\) .*/\1/p' | awk '{print $1}')" ms "$RUNS" "$spread"
    m "start.$key.paint_ms"   "$(echo "$med" | sed -n 's/.*paint +\([0-9-]*\) .*/\1/p' | awk '{print $1}')" ms "$RUNS"
    m "start.$key.cpu3s_ms"   "$(echo "$med" | sed -n 's/.*cpu \([0-9-]*\) ms.*/\1/p')" ms "$RUNS"
    m "mem.$key.idle_foot_mb" "$(echo "$med" | sed -n 's/.*footprint \([0-9.]*\) MB.*/\1/p')" MB "$RUNS"
    m "mem.$key.idle_rss_mb"  "$(echo "$med" | sed -n 's/.*rss \([0-9.]*\) MB.*/\1/p')" MB "$RUNS"
    # 구간별 누적(마지막 실행 1회 · 참고 지표 = 기준선 판정은 위 중앙값으로): `[startup] <표식> … <누적 ms>`.
    if [ "$key" = login ]; then
      grep -E '^\[startup\]' "$HOME_DIR/$t.stderr" > "$OUT/startup-phases.txt" 2>/dev/null
      # 구간별 ms(= 누적의 차): `[startup] <표식> <누적> · <표식> <누적> … (ms, cumulative)` 한 줄 → start.phase.<표식>_ms(참고 지표).
      #   10 ms 넘는 구간만 싣는다(나머지는 원 로그 startup-phases.txt).
      grep -m1 -E '^\[startup\] ' "$HOME_DIR/$t.stderr" | sed 's/^\[startup\] //; s/ *(ms, cumulative).*//' | awk -F' · ' '{
        prev = 0
        for (i = 1; i <= NF; i++) {
          n = split($i, w, " "); v = w[n] + 0; name = ""
          for (j = 1; j < n; j++) name = name (j > 1 ? "_" : "") w[j]
          gsub(/[^A-Za-z0-9_]/, "_", name); d = v - prev; prev = v
          if (name != "" && d >= 10) printf "start.phase.%s_ms\t%d\tms\t1\t\n", tolower(name), d
        }
        printf "start.phase.assembled_total_ms\t%d\tms\t1\t\n", prev }' >> "$MET"
    fi
  done
  # ★ 빈 창 바닥(T-546 · 12-04): 같은 판의 winit · softbuffer로 아무것도 없는 창을 띄워 첫 프레임까지 — 이 OS가 요구하는 최소 비용.
  #   앱 값(start.login.*_min_ms)에서 이것을 뺀 것이 우리가 줄일 수 있는 몫이다. 판정하지 않는 참고 지표(가장 빠른 실행).
  local fl="$LITE/examples/bare_window$EXE"
  if [ -x "$fl" ]; then
    local i k v; : > "$OUT/floor.txt"
    for i in $(seq 1 "$RUNS"); do NSQL_FLOOR_SIZE=1400,900 "$fl" 2>&1 | grep '^\[floor\]' >> "$OUT/floor.txt"; sleep 0.3; done
    for k in event_loop resumed created visible paint; do
      v=$(sed -n "s/.*[ ]$k \([0-9]*\).*/\1/p" "$OUT/floor.txt" | sort -n | head -1)
      num "${v:-}" && m "start.floor.${k}_min_ms" "$v" ms "$RUNS"
    done
    # ★ 기동 예산 S-14(사용자 12-04 · 종전 고정 300 ms는 실제 창 빈 창 바닥 ≈293 ms와 같은 값이라 달성 불가였다) =
    #   **앱의 첫 페인트 끝 ≤ 그 기계의 빈 창 바닥 + 150 ms**. 판정은 실제 창(`--visible`)에서만 — 헤드리스는 "창 보임" 비용이
    #   양쪽에 없어 차이가 다르게 나온다(12-04 실측: 실제 창 +112~130 · 헤드리스 +157) → 헤드리스 값은 참고로만 적는다.
    local ap fp; ap=$(awk -F'\t' '$1=="start.login.paint_min_ms" {print $2}' "$MET" | tail -1)
    fp=$(awk -F'\t' '$1=="start.floor.paint_min_ms" {print $2}' "$MET" | tail -1)
    if num "${ap:-}" && num "${fp:-}"; then
      local over=$((ap - fp)); m start.login.over_floor_ms "$over" ms "$RUNS"
      echo "기동 바닥 +$over ms"
    fi
  else
    echo "빈 창 바닥 생략: $fl 없음"
  fi
}

# ── 4. 시나리오(구간: 파일 열기 · 조회 Timeline · 프레임) + 메모리 4시점 ──────────────────────────────
#   run_app <태그> <초> <기동 명령> [인자] — NSQL_TRACE_FRAMES=1로 띄우고 stderr를 $OUT/<태그>.stderr에 남긴다.
run_app() {
  local tag=$1 secs=$2 cmd=$3 arg=${4:-}
  # shellcheck disable=SC2086
  NSQL_TRACE_FRAMES=1 NSQL_STARTUP_CMD="$cmd" "$APP" $arg > "$OUT/$tag.stdout" 2> "$OUT/$tag.stderr" &
  local pid=$! i=0
  while [ $i -lt "$secs" ] && kill -0 $pid 2>/dev/null; do sleep 1; i=$((i+1)); done
  kill -0 $pid 2>/dev/null && { LAST_FOOT=$(foot_mb $pid); LAST_RSS=$(rss_mb $pid); kill $pid 2>/dev/null; } || { LAST_FOOT=""; LAST_RSS=""; }
  wait $pid 2>/dev/null
}
# `[load] fill <이름>: 12.3 ms on the UI thread`(이름에 숫자가 있을 수 있어 `: ` 뒤만 읽는다 · 여러 줄이면 가장 큰 값).
load_ms() { sed -n 's/.*\[load\] fill .*: \([0-9][0-9.]*\) ms.*/\1/p' "$1" | sort -n | tail -1; }
frame_max() { sed -n 's/.*\[frames\] n=[0-9]* .*max[ =]*\([0-9.]*\).*/\1/p' "$1" | sort -n | tail -1; }
s_scenario() {
  local v
  run_app open2m 10 "open:$DATA/mid2m.sql" Local
  v=$(load_ms "$OUT/open2m.stderr"); num "${v:-}" && m open.2m.fill_ms "$v" ms
  num "${LAST_FOOT:-}" && m mem.open2m_foot_mb "$LAST_FOOT" MB
  v=$(frame_max "$OUT/open2m.stderr"); num "${v:-}" && m open.2m.frame_max_ms "$v" ms
  if [ "$LEVEL" = full ]; then
    local f
    for f in big6m:6m:14 big20m_ko_crlf:20m:16 big65m:65m:24; do
      local name=${f%%:*} rest=${f#*:}; local k=${rest%%:*} secs=${rest##*:}
      run_app "open$k" "$secs" "open:$DATA/$name.sql,@after:2500:bigfile.open" Local
      v=$(load_ms "$OUT/open$k.stderr"); num "${v:-}" && m "open.$k.fill_ms" "$v" ms
      num "${LAST_FOOT:-}" && m "mem.open${k}_foot_mb" "$LAST_FOOT" MB
    done
  fi
  grep -hc '\[stall\]' "$OUT"/open*.stderr 2>/dev/null | awk '{s+=$1} END{printf "open.stall_count\t%d\tcount\t1\t\n", s}' >> "$MET"
}
# ── 팔레트(Go to Anything · T-560 · docs/129 §1-4): 파일 2만 개 프로젝트 + 2 MB 문서를 연 채 — 여는 시간(첫 열거 중 · 목록을 처음
#    만드는 열기 · 다시 열기) · 글자당 거르기(이어 치기 · 새 질의). 계측 = 앱의 `NSQL_TRACE_PALETTE=1`(stderr `[palette] …` µs).
s_palette() {
  local P="$DATA/goto20k"
  if [ ! -f "$P/p.nsql-project" ]; then
    pyhere "$P" 20000 <<'PY'
import os, sys, random
root, n = sys.argv[1], int(sys.argv[2]); random.seed(7)
words = ["order","customer","invoice","report","cache","file","index","util","service","model","view","ctrl","batch","daily","month","load","merge","stage","dim","fact"]
made = 0; d = 0
while made < n:
    sub = os.path.join(root, "mod%03d" % (d % 200), random.choice(words), "sub%02d" % (d % 37)); os.makedirs(sub, exist_ok=True)
    for k in range(25):
        if made >= n: break
        open(os.path.join(sub, "%s_%s_%05d.sql" % (random.choice(words), random.choice(words), made)), "w").close(); made += 1
    d += 1
open(os.path.join(root, "p.nsql-project"), "w").write('{"version": 1, "folders": [{"path": "."}]}\n')
PY
  fi
  # 열기 네 번(첫 열거 시작 → 열거 끝난 뒤 = 목록을 처음 만듦 → 다시 열기 둘) 뒤 글자를 하나씩.
  local q T=11200 CMD="@after:2500:view.goto_anything,@after:9000:view.goto_anything,@after:9800:view.goto_anything,@after:10500:view.goto_anything"
  for q in o or ord orde order zzzz cf35; do CMD="$CMD,@after:$T:palette.query:$q"; T=$((T + 400)); done
  NSQL_TRACE_PALETTE=1 run_app palette $((T / 1000 + 3)) "$CMD" "$P/p.nsql-project $DATA/mid2m.sql"
  local E="$OUT/palette.stderr" v
  # `[palette] open files=… · … · open <µs> (us cumulative)` — 줄 순서 = 열기 순서.
  local opens; opens=$(sed -n 's/^\[palette\] open .* open \([0-9]*\) (us cumulative).*/\1/p' "$E")
  local n; n=$(printf '%s\n' "$opens" | grep -c .)
  if [ "$n" -ge 4 ]; then
    ms() { awk -v u="$1" 'BEGIN{printf "%.2f", u/1000}'; }
    # 목록을 처음 만드는 열기는 실행마다 한 번뿐이라 한 번 값은 흔들린다 → 앱을 여러 번 띄워 가장 빠른 값으로 판정한다(사용자 12-28 · T-545 ②).
    #   더 띄우는 실행은 열기 둘(열거 시작 · 열거 뒤)만 한다. 횟수 = PERF_PALETTE_RUNS(첫 실행 포함). 실행별 값은 palette.open_build_runs 에 적는다.
    local runs=${PERF_PALETTE_RUNS:-5} i ob all; ob=$(printf '%s\n' "$opens" | sed -n 2p); all=$ob
    for ((i = 2; i <= runs; i++)); do
      NSQL_TRACE_PALETTE=1 run_app "palette-b$i" 12 "@after:2500:view.goto_anything,@after:9000:view.goto_anything" "$P/p.nsql-project $DATA/mid2m.sql"
      v=$(sed -n 's/^\[palette\] open .* open \([0-9]*\) (us cumulative).*/\1/p' "$OUT/palette-b$i.stderr" | sed -n 2p)
      num "${v:-}" && all="$all $v"
    done
    echo "palette.open_build 실행별(us): $all"
    m palette.open_build_ms "$(ms "$(printf '%s\n' $all | sort -n | head -1)")" ms "$(printf '%s\n' $all | grep -c .)"
    m palette.reopen_ms "$(ms "$(printf '%s\n' "$opens" | sed -n '3,4p' | sort -n | head -1)")" ms 2
  else
    echo "palette: 열기 계측 줄이 $n개(4 이상이어야 한다)"; return 1
  fi
  # `[palette] refilter n=… q="<질의>" matches=… us=<µs>` — 이어 치기(o → order) 다섯의 중앙값 · 새 질의(zzzz · cf35)의 큰 쪽.
  rf() { sed -n "s/^\\[palette\\] refilter n=[0-9]* q=\"$1\" .* us=\\([0-9]*\\).*/\\1/p" "$E" | tail -1; }
  local a=() x
  for q in o or ord orde order; do x=$(rf "$q"); num "${x:-}" && a+=("$x"); done
  [ ${#a[@]} -eq 5 ] && m palette.key_extend_ms "$(awk -v u="$(med "${a[@]}")" 'BEGIN{printf "%.2f", u/1000}')" ms 5
  local z c; z=$(rf zzzz); c=$(rf cf35)
  if num "${z:-}" && num "${c:-}"; then m palette.key_fresh_ms "$(awk -v a="$z" -v b="$c" 'BEGIN{printf "%.2f", (a>b?a:b)/1000}')" ms 2; fi
  v=$(sed -n 's/^\[palette\] refilter n=\([0-9]*\) q="o" .*/\1/p' "$E" | tail -1); num "${v:-}" && m palette.candidates "$v" count
  [ ${#a[@]} -eq 5 ] || { echo "palette: 거르기 계측 줄이 모자란다(${#a[@]}/5)"; return 1; }
}
#   10만 행: 상태줄 Timeline(구간별) + 메모리 = 조회 뒤 → 결과 탭 닫은 뒤 → 줄인 뒤(앱 안 `mem.dump` = footprint · 범주별).
s_memory() {
  "$NSQL" config set grid.max_rows 100000 >/dev/null 2>&1
  local O="$OUT"
  # 시점: 조회 전 → 조회 직후 정점(+6.5 s · 창 표면이 부풀어 있다) → 안정(+16.5 s · 유휴 표면 해제 뒤) → 결과 탭 닫은 뒤 → 줄인 뒤.
  # ★ 시각표 +2 s(12-20): 조회 전 덤프가 기동 +3.0 s였는데 유휴 표면 해제는 마지막 그리기 +1.5 s라, 기동이 느린 실행(빌드 직후 첫 실행 ·
  #   다른 부하)에서는 해제 전에 재어 `mem.rows100k.before_mb`가 표면 3장(+40 MB)으로 튀었다(12-20 두 번). 조회 뒤 간격은 그대로.
  run_app rows100k 46 "open:$DATA/rows100k.sql,@after:5000:mem.dump:$O/m0.txt,@after:5500:run.all,@after:11500:status.dump:$O/q-status.txt,@after:12000:mem.dump:$O/m1.txt,@after:22000:mem.dump:$O/m4.txt,@after:23000:result.tab.close,@after:25000:mem.dump:$O/m2.txt,@after:26000:mem.trim,@after:40000:mem.dump:$O/m3.txt" Local
  "$NSQL" config set grid.max_rows 200 >/dev/null 2>&1
  local i k
  for i in 0:before 1:peak 4:settled 2:closed 3:trimmed; do
    k=${i##*:}; local f="$O/m${i%%:*}.txt"
    [ -f "$f" ] || { echo "mem.dump 없음: $f"; continue; }
    # mem.dump 첫 줄들 = `footprint=<바이트>` 꼴(startup_cmd.rs · 80 §3) — MB로.
    local b; b=$(grep -m1 -oE 'footprint[=: ]+[0-9]+' "$f" | grep -oE '[0-9]+$')
    num "${b:-}" && m "mem.rows100k.${k}_mb" "$(awk -v b="$b" 'BEGIN{printf "%.1f", b/1048576}')" MB
    # 범주(원장)별 몫 — 창 표면 · 결과 데이터(참고 지표 · 어디가 커졌는지 가르는 데 쓴다).
    local c
    for c in Surfaces ResultData; do
      b=$(grep -m1 -E "^$c=" "$f" | cut -d= -f2)
      num "${b:-}" && m "mem.rows100k.${k}.$(echo "$c" | tr 'A-Z' 'a-z')_mb" "$(awk -v b="$b" 'BEGIN{printf "%.1f", b/1048576}')" MB
    done
  done
  # 조회 구간(Timeline): 상태줄 글의 `<이름> <수> ms` 조각들 → query.100k.<이름>_ms(소문자).
  if [ -f "$O/q-status.txt" ]; then
    tr '·|,' '\n\n\n' < "$O/q-status.txt" | sed -n 's/^ *\([A-Za-z][A-Za-z ]*[A-Za-z]\) *[:=]\{0,1\} *\([0-9][0-9.]*\) *ms.*/\1\t\2/p' \
      | awk -F'\t' '{k=tolower($1); gsub(/ +/,"_",k); printf "query.100k.%s_ms\t%s\tms\t1\t\n", k, $2}' >> "$MET"
  fi
  local v; v=$(frame_max "$OUT/rows100k.stderr"); num "${v:-}" && m query.100k.frame_max_ms "$v" ms
  if [ "$LEVEL" = full ]; then
    # 누수 기울기(되풀이 주기 뒤 절반의 MB/주기).
    local out
    out=$(bash "$ROOT/scripts/mac-leak.sh" -e "$APP" -H "$HOME_DIR" -n 8 -p 5000 -C "open:$DATA/big6m.sql;file.close_tab" -a Local -t leak.big 2>&1); echo "$out"
    v=$(echo "$out" | sed -n 's/.*slope(last half) = \(-\{0,1\}[0-9.]*\) MB.*/\1/p'); num "${v:-}" && m mem.leak.open6m_mb_per_cycle "$v" MB/cycle 8
  fi
}

# ── 5. CLI(프로세스 wall · 하네스 오버헤드 없는 cli-wall.py) ───────────────────────────────────────
s_cli() {
  local f k out n=12 sn=12
  [ "$OS" = windows ] && sn=62   # 7~15 ms짜리 짧은 실행은 10회의 최솟값이 7.2 ↔ 9.8 ms로 갈렸다(12-26) → 60회(1초 남짓)
  _pyhere_find   # 실제 실행 파일(Windows의 python3는 .bat 래퍼라 그 비용이 값에 섞인다)
  for f in rows100k:100k rows200:200; do
    k=${f##*:}; [ "$k" = 200 ] && n=$sn
    out=$("$NSQL_PYTHON" "$ROOT/scripts/cli-wall.py" -n $n -w 2 -- "$NSQL" run -c Local "$DATA/${f%%:*}.sql"); echo "cli.$k $out"
    m "cli.sqlite.${k}_wall_ms" "$(echo "$out" | sed -n 's/.*med=\([0-9.]*\).*/\1/p')" ms $((n - 2)) "$(echo "$out" | sed -n 's/.*min=\([0-9.]*\) .*max=\([0-9.]*\) .*/\1~\2/p')"
    m "cli.sqlite.${k}_wall_min_ms" "$(echo "$out" | sed -n 's/.*min=\([0-9.]*\).*/\1/p')" ms $((n - 2))
  done
  # 버전 한 줄(가장 짧은 실행 = 프로세스 시작 비용).
  out=$("$NSQL_PYTHON" "$ROOT/scripts/cli-wall.py" -n $sn -w 2 -- "$NSQL" --version)
  m cli.version_wall_ms "$(echo "$out" | sed -n 's/.*med=\([0-9.]*\).*/\1/p')" ms $((sn - 2))
  m cli.version_wall_min_ms "$(echo "$out" | sed -n 's/.*min=\([0-9.]*\).*/\1/p')" ms $((sn - 2))
}

# ── 6. 빌드 시간(full만) — 개발 주기의 실제 비용: 허리 파일을 건드린 뒤 Debug 증분 빌드 ─────────────
#   파일 내용은 바꾸지 않는다(mtime만 · `touch`) · 전용 폴더 target/perf-build(앱 빌드 캐시와 섞지 않는다) · 첫 호출은 전체 빌드라 오래 걸린다.
s_build() {
  local T="$ROOT/target/perf-build" t0 f k n
  # ★ 묵은 오브젝트 파일을 먼저 걷는다(12-07 · T-561): 증분 빌드가 남기는 `*.rcgu.o`가 며칠이면 수십만 개 쌓이고, 컴파일러가
  #   크레이트마다 이 폴더를 훑어 **모든 증분 지표가 1.5~2배** 느려진다(31만 9천 개 = 코어 증분 21~27 s · 걷은 뒤 10.7 s).
  #   측정 폴더라 전부 지운다(필요한 것은 다음 빌드가 다시 만든다) — 그래야 지표가 코드만 본다.
  if [ -d "$T/debug/deps" ]; then
    n=$(find "$T/debug/deps" -maxdepth 1 -name '*.rcgu.o' | wc -l | tr -d ' ')
    [ "$n" -gt 0 ] && { find "$T/debug/deps" -maxdepth 1 -name '*.rcgu.o' -delete; echo "묵은 오브젝트 ${n}개 삭제(측정 폴더 · 지표 아님)"; }
  fi
  t0=$SECONDS; CARGO_TARGET_DIR="$T" cargo build -q -p nexa-sql 2>&1 | tail -3; [ "${PIPESTATUS[0]}" = 0 ] || return 1
  echo "기준 빌드 $((SECONDS - t0))s(캐시가 있으면 짧다 = 지표 아님)"
  for f in crates/nexa-sql/src/app/menus.rs:bin_leaf crates/nsql-i18n/src/lib.rs:i18n crates/nsql-settings/src/lib.rs:settings crates/nsql-core/src/lib.rs:core ../nexa-ui/crates/nexa-ctl/src/controls/textbox.rs:nexa_ctl; do
    k=${f##*:}; local p=${f%%:*} a=() i s
    [ -f "$p" ] || { echo "없음: $p"; continue; }
    for i in 1 2 3; do
      touch "$p"; s=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
      CARGO_TARGET_DIR="$T" cargo build -q -p nexa-sql 2>&1 | tail -2; [ "${PIPESTATUS[0]}" = 0 ] || return 1
      a+=("$(perl -MTime::HiRes=time -e "printf '%.1f', time - $s")")
    done
    m "build.incr.${k}_s" "$(med "${a[@]}")" s 3 "$(printf '%s\n' "${a[@]}" | sort -n | awk 'NR==1{x=$1} {y=$1} END{print x"~"y}')"
    echo "build.incr.$k = ${a[*]}"
  done
  # ★ 내용을 바꾼 증분(touch는 내용 불변 = 하한): 파일 **맨 위에 주석 한 줄**을 넣어 모든 줄 번호를 한 칸 민다(자리 정보가 통째로
  #   바뀌는 편집의 상한에 가깝다) → 빌드 → 원본으로 되돌린다(사본에서 복원 · 끊겨도 EXIT 덫이 되돌린다). 공개 항목을 더하는 편집
  #   (예: 문구 하나 추가)은 이보다 클 수 있다 = 아직 재지 않는 것.
  for f in crates/nexa-sql/src/app/menus.rs:bin_leaf crates/nsql-i18n/src/lib.rs:i18n; do
    k=${f##*:}; local p=${f%%:*} a=() i s
    cp -p "$p" "$OUT/edit-backup.rs"; EDIT_RESTORE="$p"
    for i in 1 2 3; do
      { printf '// perf.sh edit probe %s\n' "$i"; cat "$OUT/edit-backup.rs"; } > "$p"
      s=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
      CARGO_TARGET_DIR="$T" cargo build -q -p nexa-sql 2>&1 | tail -2
      a+=("$(perl -MTime::HiRes=time -e "printf '%.1f', time - $s")")
    done
    cp -p "$OUT/edit-backup.rs" "$p"; EDIT_RESTORE=""
    m "build.edit.${k}_s" "$(med "${a[@]}")" s 3 "$(printf '%s\n' "${a[@]}" | sort -n | awk 'NR==1{x=$1} {y=$1} END{print x"~"y}')"
    echo "build.edit.$k = ${a[*]}"
  done
  # ★ 공개 꼴을 바꾸는 증분 = 문구(`Msg`) 하나 추가(열거형 · 대응표 · 전수 목록 세 자리 · 맨 끝에 덧붙임). 12-03 실측 = 주석 변경의
  #   2.4~2.8배(본체 bin이 통째로 다시 돈다 · 끼우는 자리와 무관). 되돌릴 때는 `cat`으로 써서 mtime을 새로 한다(`cp -p`로 되돌리면
  #   cargo가 "안 바뀜"으로 보아 탐침이 든 산출물이 남는다).
  local ip=crates/nsql-i18n/src/lib.rs ia=() ii is
  cp -p "$ip" "$OUT/edit-backup.rs"; EDIT_RESTORE="$ip"
  for ii in 1 2 3; do
    if ! pyhere "$ii" "$OUT/edit-backup.rs" "$ip" <<'PY'
import sys
i, src, dst = sys.argv[1:4]
s = open(src, encoding="utf-8").read()
import re
end = s.rindex("\n}\n", 0, s.index("\nimpl Msg {"))         # 열거형 끝
# 마지막 **이름만 있는** 문구(끝의 `Dyn(u16)` · `Area(u8, u16)` 같은 자료 변이는 건너뛴다 · 12-04 영역 틀 뒤로 맨 끝이 자료 변이다).
mm = [x for x in re.finditer(r"\n    ([A-Z][A-Za-z0-9]*),(?=\n)", s[:end])][-1]
last, h = mm.group(1), mm.end()                              # 그 줄의 끝(다음 줄 앞)
arm = s.index("\n", s.index(f"Msg::{last} => [")) + 1        # 대응표의 그 줄 다음
lst = s.index("\n", s.index(f"        Msg::{last},\n", s.index("pub const ALL"))) + 1  # 전수 목록의 그 줄 다음
assert h < arm < lst
s = (s[:h] + f"\n    PerfProbe{i}," + s[h:arm] + f'            Msg::PerfProbe{i} => ["probe {i}", "probe {i}"],\n'
     + s[arm:lst] + f"        Msg::PerfProbe{i},\n" + s[lst:])
open(dst, "w", encoding="utf-8").write(s)
PY
    then echo "build.edit.i18n_add: 문구 자리 못 찾음"; ia=(); break; fi
    is=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
    CARGO_TARGET_DIR="$T" cargo build -q -p nexa-sql 2>&1 | tail -2
    ia+=("$(perl -MTime::HiRes=time -e "printf '%.1f', time - $is")")
  done
  cat "$OUT/edit-backup.rs" > "$ip"; EDIT_RESTORE=""
  CARGO_TARGET_DIR="$T" cargo build -q -p nexa-sql 2>&1 | tail -2
  if [ ${#ia[@]} -gt 0 ]; then
    m "build.edit.i18n_add_s" "$(med "${ia[@]}")" s 3 "$(printf '%s\n' "${ia[@]}" | sort -n | awk 'NR==1{x=$1} {y=$1} END{print x"~"y}')"
    echo "build.edit.i18n_add = ${ia[*]}"
  fi
  # ★ 영역 문구 하나 추가(T-550 3단계 · docs/130): 큰 `Msg`가 아니라 영역 파일(`area/set_mssql.rs`)에 한 줄 — 그 영역을 쓰는 함수만
  #   다시 컴파일된다(12-04 시제품 = 10.3 s 대 큰 Msg 32 s). 위 `i18n_add`와 짝으로 감시한다(영역이 커져 이득이 주는지).
  local ap=crates/nsql-i18n/src/area/set_mssql.rs aa=() ai as
  if [ -f "$ap" ]; then
    cp -p "$ap" "$OUT/edit-backup.rs"; EDIT_RESTORE="$ap"
    for ai in 1 2 3; do
      if ! pyhere "$ai" "$OUT/edit-backup.rs" "$ap" <<'PY'
import sys
i, src, dst = sys.argv[1:4]
s = open(src, encoding="utf-8").read()
end = s.rindex("\n    }\n}")                                   # 영역 열거형의 끝(마지막 문구 뒤)
s = s[:end] + f'\n        PerfProbe{i} => ["probe {i}", "probe {i}"],' + s[end:]
open(dst, "w", encoding="utf-8").write(s)
PY
      then echo "build.edit.i18n_area_add: 영역 끝을 못 찾음"; aa=(); break; fi
      as=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
      CARGO_TARGET_DIR="$T" cargo build -q -p nexa-sql 2>&1 | tail -2
      aa+=("$(perl -MTime::HiRes=time -e "printf '%.1f', time - $as")")
    done
    cat "$OUT/edit-backup.rs" > "$ap"; EDIT_RESTORE=""
    CARGO_TARGET_DIR="$T" cargo build -q -p nexa-sql 2>&1 | tail -2
    if [ ${#aa[@]} -gt 0 ]; then
      m "build.edit.i18n_area_add_s" "$(med "${aa[@]}")" s 3 "$(printf '%s\n' "${aa[@]}" | sort -n | awk 'NR==1{x=$1} {y=$1} END{print x"~"y}')"
      echo "build.edit.i18n_area_add = ${aa[*]}"
    fi
  fi
  # ★ 편집 뒤 시험 · 검사(잎 파일 하나를 건드린 뒤 시험 실행 파일 만들기 · 시험 포함 clippy). 첫 호출은 그 구성의 전체 빌드
  #   (차가운 값 = 12-03 2단계의 45 s · 62 s가 이것이었다)라 버리고 둘째 값을 적는다 — 12-03 실측 = 8.9 s · 11.9 s.
  local c s2 v
  for c in "test_norun:cargo test -q -p nexa-sql --no-run" "clippy_tests:cargo clippy -q -p nexa-sql --tests"; do
    k=${c%%:*}
    for i in 1 2; do
      touch crates/nexa-sql/src/app/menus.rs; s2=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
      # shellcheck disable=SC2086
      CARGO_TARGET_DIR="$T" ${c#*:} 2>&1 | tail -2
      v=$(perl -MTime::HiRes=time -e "printf '%.1f', time - $s2")
    done
    m "build.${k}_s" "$v" s 1; echo "build.$k = $v"
  done
}

# ── 장식 따라가기(T-166 ② · docs/131 §7 · D-585 ⑨): 장식 범위 5,000개가 얹힌 문서의 맨 앞에 한 글자를 넣은 직후(전 범위가 밀린다 =
#    가장 나쁜 경우) 장식을 본문의 지금 판에 맞추는 시간(nexa-ctl `Decorations::sync`). 범위는 앱의 자체 시험 기동 명령
#    `editor.deco.seed:5000`으로 직접 얹는다 — 예제 확장(Highlight TODO)은 약 5,000줄 문서에서 사건 연료가 바닥나 범위를 못 만든다(12-28).
#    계측 = `editor.deco.bench:<N>:<파일>`(파일 한 줄 `spans=… n=… min_us=… med_us=… count_only_min_us=…` · min_us = sync + 범위 수 세기).
s_deco() {
  local DOC="$DATA/todo5k.sql" R="$OUT/deco-bench.txt"
  [ -f "$DOC" ] || awk 'BEGIN{for(i=1;i<=5000;i++) printf "-- TODO %d\n", i}' > "$DOC"
  rm -f "$R" "$R.2"
  run_app deco 9 "@after:1500:open:$DOC,@after:3500:editor.deco.seed:5000,@after:4000:editor.caret:0,@after:4300:editor.deco.bench:9:$R,@after:5000:editor.deco.bench:9:$R.2" Local
  [ -f "$R" ] || { echo "deco: 계측 결과 파일이 없다(기동 명령 editor.deco.bench 가 없는 판이거나 문서가 열리지 않음)"; return 1; }
  local sp a b c
  sp=$(sed -n 's/^spans=\([0-9]*\) .*/\1/p' "$R"); num "${sp:-}" && m deco.spans "$sp" count
  a=$(sed -n 's/.* min_us=\([0-9.]*\).*/\1/p' "$R"); b=$(sed -n 's/.* min_us=\([0-9.]*\).*/\1/p' "$R.2" 2>/dev/null)
  num "${a:-}" || { echo "deco: min_us를 읽지 못했다 — $(head -1 "$R")"; return 1; }
  num "${b:-}" && a=$(awk -v a="$a" -v b="$b" 'BEGIN{print (b<a)?b:a}')
  [ "${sp:-0}" = 5000 ] || { echo "deco: 범위 수가 5000이 아니다(${sp:-없음}) — 값을 적지 않는다 · $(head -1 "$R")"; return 1; }
  m deco.sync_5k_us "$a" us 18
  c=$(sed -n 's/.*count_only_min_us=\([0-9.]*\).*/\1/p' "$R"); num "${c:-}" && m deco.count_only_us "$c" us 9
  echo "deco.sync_5k_us = $a · 세기만 = ${c:-?} · $(head -1 "$R") / $(head -1 "$R.2" 2>/dev/null)"
}

# ── 2 MB 문서 타이핑 프레임(T-552 판단 재료 · D-609 ② · 12-28): 2 MB 문서 가운데에 캐럿을 두고 한 글자씩 240번 넣는다(50 ms 간격 ·
#    자체 시험 기동 명령 `editor.paste` = 한 글자 파일 · 키 주입 0). 계측 = `NSQL_TRACE_FRAMES`의 60프레임 묶음 줄
#    `[frames] n=60 avg … · chrome … editor …` 가운데 **마지막 둘**(= 타이핑만 든 묶음) — 평균이 작은 쪽의 프레임 평균과 편집기 몫.
#    헤드리스 값이라 실제 창(Retina · 표시 포함)의 12-03 맥 값(16.8~17.9 ms)과는 직접 견주지 않는다.
# 한 글자씩 240번 붙여 넣으며 프레임을 잰다 — $1 = 꼬리표 · $2 = 파일 · $3 = 캐럿 자리(글자) · $4 = 지표 접두 · $5 = 열기 뒤 더 기다릴 초 · $6 = 끝에 더 기다릴 초 · $7 = 읽을 마지막 묶음 수(기본 2 = 그 가운데 빠른 쪽 · 긴 줄은 붙여넣기가 합쳐져 묶음이 적으므로 1).
type_run() {
  local tag=$1 file=$2 caret=$3 pre=$4 X="$OUT/type-x.txt" i T=$(( ${5:-0} * 1000 + 4000 )) CMD
  printf 'x' > "$X"
  CMD="open:$file,@after:$(( T - 1000 )):editor.caret:$caret"
  for i in $(seq 1 240); do CMD="$CMD,@after:$T:editor.paste:$X"; T=$((T + 50)); done
  run_app "$tag" $((T / 1000 + 3 + ${6:-0})) "$CMD" Local
  local L; L=$(grep '^\[frames\] n=' "$OUT/$tag.stderr" | tail -"${7:-2}")
  [ "$(printf '%s\n' "$L" | grep -c .)" -eq "${7:-2}" ] || { echo "$tag: 프레임 묶음 줄이 모자란다($(grep -c '^\[frames\] n=' "$OUT/$tag.stderr")개)"; return 1; }
  local best; best=$(printf '%s\n' "$L" | sed -n 's/.* avg \([0-9.]*\)ms max \([0-9.]*\)ms .* editor \([0-9.]*\) .*/\1 \2 \3/p' | sort -n | head -1)
  set -- $best
  num "${1:-}" || { echo "$tag: 프레임 줄을 읽지 못했다 — $L"; return 1; }
  m "$pre.frame_avg_ms" "$1" ms 2; m "$pre.frame_max_ms" "$2" ms 2; m "$pre.editor_ms" "$3" ms 2
  echo "$pre.frame_avg_ms = $1 · max = $2 · editor = $3 · 묶음 $(grep -c '^\[frames\] n=' "$OUT/$tag.stderr")개"
}
s_type() { type_run type "$DATA/mid2m.sql" 1000000 type.2m; }
# 긴 **한 줄**(줄바꿈 없는 2 MB)에서의 타이핑 — 긴 줄 접두 폭 띠 표가 글자마다 다시 만들어지는 값(T-555 · 12-28). ASCII 줄과 한글이
#   섞인 줄 둘 · 캐럿은 줄 가운데. `--only longtype`으로만 돈다(quick · full 순서에는 넣지 않음 = 기준선 없음).
s_longtype() {
  local A="$DATA/line2m_ascii.sql" H="$DATA/line2m_ko.sql" rc=0
  [ -f "$A" ] || awk 'BEGIN{for(i=0;i<50000;i++) printf "select col_a, col_b from t where x = 1; "}' > "$A"
  [ -f "$H" ] || awk 'BEGIN{for(i=0;i<74075;i++) printf "값 가나다 abc where x = 1; "}' > "$H"
  type_run longtype-ascii "$A" 1000000 type.line2m_ascii 2 40 1 || rc=1
  type_run longtype-ko "$H" 500000 type.line2m_ko 2 40 1 || rc=1
  # 긴 줄 **뒤에 짧은 줄이 보이는** 문서(한글 줄 + 5줄) — 긴 줄의 끝 구문 상태가 편집마다 필요한 경우(T-555 아 · 12-28).
  local TL="$DATA/line2m_ko_tail.sql"
  [ -f "$TL" ] || { cat "$H"; printf '\nselect a from t; -- tail\n%.0s' 1 2 3 4 5; } > "$TL"
  type_run longtype-tail "$TL" 500000 type.line2m_tail 2 40 1 || rc=1
  return $rc
}

#   탐색기 트리 바이트(T-184 S0 · full 수준 · `--only tree`): SQLite 격리 DB 에 표 20,000개 → 스키마 · Tables 폴더 펼침 → 앱 안
#   `mem.dump` 의 `Tree*` 줄(노드 배열 + 문자열 힙 · explorer.rs `tree_stat`). 바이트는 구조에서 나오는 값이라 실행마다 같다(눈금 무관).
s_tree() {
  local S="$DATA/tree20k.sql" P="$HOME_DIR/tree20k.sqlite" O="$OUT" f="$OUT/tree20k.txt" k b
  [ -f "$S" ] || awk 'BEGIN { print "BEGIN;"; for (i = 0; i < 20000; i++) printf "CREATE TABLE tbl_perf_%05d (id INTEGER PRIMARY KEY, name TEXT, amount REAL);\n", i; print "COMMIT;" }' > "$S"
  rm -f "$P"
  "$NSQL" conn add Tree20k "sqlite:$P" -d sqlite --no-prompt >/dev/null 2>&1
  "$NSQL" run -c Tree20k --no-prompt "$S" >/dev/null 2>&1 || { echo "tree: 표 20,000개 만들기 실패"; return 1; }
  #   이어서 Tables 폴더를 하드 새로 고침(Shift+F5 와 같은 길 = 시험용 `refresh_hard`) 5번 → 떼어 낸 자리가 얼마나 남는가.
  local cmd="@connected:@after:2500:explorer.expand:main,@connected:@after:5000:explorer.expand:Tables,@connected:@after:16000:mem.dump:$f" t=16500 i
  for i in 1 2 3 4 5; do cmd="$cmd,@connected:@after:$t:explorer.select:Tables,@connected:@after:$((t + 300)):explorer.pick:refresh_hard"; t=$((t + 6000)); done
  run_app tree20k $((t / 1000 + 8)) "$cmd,@connected:@after:$t:mem.dump:$OUT/tree20k-r5.txt" Tree20k
  [ -f "$f" ] || { echo "tree: mem.dump 없음"; return 1; }
  b=$(grep -m1 -E '^TreeNodes=' "$f" | cut -d= -f2); num "${b:-}" && m mem.tree20k.nodes "$b" count
  [ "${b:-0}" -ge 20000 ] 2>/dev/null || { echo "tree: 노드 수가 모자란다(${b:-없음}) — 폴더가 펼쳐지지 않았다"; return 1; }
  for k in Tree:tree20k_mb TreeNodeBytes:tree20k.nodes_mb TreeStrings:tree20k.strings_mb Meta:tree20k.meta_mb; do
    b=$(grep -m1 -E "^${k%%:*}=" "$f" | cut -d= -f2)
    num "${b:-}" && m "mem.${k##*:}" "$(awk -v b="$b" 'BEGIN{printf "%.2f", b/1048576}')" MB
  done
  b=$(grep -m1 -E '^Tree=' "$OUT/tree20k-r5.txt" 2>/dev/null | cut -d= -f2)
  num "${b:-}" && m mem.tree20k_refresh5_mb "$(awk -v b="$b" 'BEGIN{printf "%.2f", b/1048576}')" MB
  b=$(grep -m1 -E '^TreeDetachedNodes=' "$OUT/tree20k-r5.txt" 2>/dev/null | cut -d= -f2); num "${b:-}" && m mem.tree20k_refresh5.detached "$b" count
  return 0
}

# ── 단계 실행기(verify.sh와 같은 꼴: 실패해도 끝까지 · 단계 로그 · 작업판) ───────────────────────────
PLAN=(release drivers prep); want size && PLAN+=(size); want startup && PLAN+=(startup); want scenario && PLAN+=(scenario)
want palette && PLAN+=(palette); want deco && PLAN+=(deco); want type && PLAN+=(type); { [ -n "$ONLY" ] && want longtype; } && PLAN+=(longtype); want memory && PLAN+=(memory); { [ "$LEVEL" = full ] && want tree; } && PLAN+=(tree); want cli && PLAN+=(cli); { [ "$LEVEL" = full ] && want build; } && PLAN+=(build)
printf '# perf %s · level=%s · os=%s · %s · %s%s ·%s\n\n| 단계 | 결과 | 초 |\n|---|---|---|\n' "$STAMP" "$LEVEL" "$OS" "$MODE" "$COMMIT" "$([ "$DIRTY" -gt 0 ] && echo "+dirty")" "${NOTE:- quiet}" > "$SUM"
STEPN=0; READY=1
step() {
  local name=$1 fn=$2; STEPN=$((STEPN + 1)); local t0=$SECONDS rc
  board step "$BID" "$STEPN/${#PLAN[@]}" "$name" >/dev/null 2>&1
  if [ "$READY" = 0 ] && [ "$name" != release ]; then printf '| %s | SKIP | 0 |\n' "$name" >> "$SUM"; return; fi
  "$fn" > "$OUT/$name.log" 2>&1; rc=$?
  if [ $rc -eq 0 ]; then printf '| %s | OK | %s |\n' "$name" "$((SECONDS - t0))" >> "$SUM"; log "OK $name ($((SECONDS - t0)) s)"
  else FAILN=$((FAILN + 1)); printf '| %s | FAIL | %s |\n' "$name" "$((SECONDS - t0))" >> "$SUM"; tail -3 "$OUT/$name.log" | sed 's/^/    /' >> "$SUM"; log "FAIL $name — $OUT/$name.log"
    case "$name" in release|drivers|prep) READY=0;; esac
  fi
}
s_prep() { gen_data && prep_home; }
for s in "${PLAN[@]}"; do step "$s" "s_$s"; done

CAL2=$(calib); CAL=$([ "$CAL2" -lt "$CAL1" ] && echo "$CAL2" || echo "$CAL1"); m env.calib_cpu_us "$CAL" us "$([ "$OS" = windows ] && echo 50 || echo 14)" "$CAL1~$CAL2"

# ── 판정: 기준선 대조 ───────────────────────────────────────────────────────────────────────────
#   기준선 칸 = 키 · 값 · 단위 · 허용(%) · 방향(lower|higher|info) · 판 · 커밋 · 날짜. `info` = 판정하지 않는 참고 지표.
# 누수 기울기는 값이 0 근처라 비율 허용을 넓게(±200 %) — 눈에 띄는 변화(몇 배)만 잡는다.
# 키별 예외가 먼저다 — `nsql --version`은 10 ms 아래라 1 ms 흔들림이 15 %를 넘는다(사용자 12-05 = 30 %).
tol_of() {
  case "${2:-}" in cli.version_wall_min_ms) echo 30; return;; esac
  # Windows(12-26 · 같은 판 네 번의 폭에서 정함 · docs/129 §3-7): CPU 시간은 OS 눈금이 15.6 ms라 한 눈금 = 10 %를 넘고,
  #   열기 · 팔레트 · 프레임 최댓값은 한 번만 재는 2~40 ms짜리라 폭이 크다.
  if [ "$OS" = windows ]; then
    case "${2:-}" in start.*.cpu3s_min_ms) echo 40; return;; start.*_min_ms) echo 25; return;;
      open.2m.fill_ms) echo 100; return;; palette.*_ms|query.100k.frame_max_ms|type.2m.frame_avg_ms) echo 50; return;; cli.sqlite.200_wall_min_ms) echo 30; return;; esac
  fi
  case "$1" in bytes) echo 2;; MB) echo 10;; MB/cycle) echo 200;; s) echo 25;; count) echo 0;; *) echo 15;; esac
}
if [ "$UPDATE" = 1 ]; then
  mkdir -p "$ROOT/perf"
  # ★ 일부 단계만 잰 갱신(--only · T-545 · 12-20): 눈금 · 환경(`env.*`)은 단계와 무관하게 늘 재지만 **시간 지표의 판정 기준**이라
  #   시간 단계를 다시 뜨지 않은 갱신이 덮어쓰면 안 된다(12-19 `--only size` 갱신이 env.* 5줄과 머리 주석을 바꿨다) →
  #   --only 갱신은 env.* 줄과 머리 주석을 종전 것 그대로 둔다(기준선 파일이 없던 첫 갱신만 예외).
  UPD="$MET"
  if [ -n "$ONLY" ] && [ -f "$BASE" ]; then UPD="$OUT/metrics-update.tsv"; grep -v '^env\.' "$MET" > "$UPD"; fi
  { if [ "$UPD" != "$MET" ] && grep -q '^# perf' "$BASE"; then grep -m1 '^# perf' "$BASE"
    else printf '# perf 기준선 · %s · Release lite · %s · %s(갱신 = scripts/perf.sh --update-baseline · 사유는 커밋 메시지에 · docs/129)\n' "$OS" "$COMMIT" "$(date +%F)"; fi
    printf '# key\tvalue\tunit\ttol_pct\tdir\tbuild\tcommit\tdate\n'
    # 이번에 재지 않은 키(--only · quick)는 종전 기준선 줄을 그대로 둔다.
    if [ -f "$BASE" ]; then awk -F'\t' 'NR==FNR {seen[$1]=1; next} /^#/ {next} !($1 in seen)' "$UPD" "$BASE"; fi
    while IFS=$'\t' read -r k v u n sp; do
      dir=lower; case "$k" in palette.candidates|deco.spans|deco.count_only_us|type.2m.frame_max_ms|type.2m.editor_ms|start.phase.*|start.floor.*|start.login.over_floor_ms|size.*.text_bytes|size.*.const_bytes|size.*.unwind_bytes|query.100k.*_ms|*.window_ms|env.*|mem.rows100k.*.surfaces_mb|mem.rows100k.*.resultdata_mb|mem.rows100k.peak_mb|mem.rows100k.closed_mb|*_rss_mb|start.*.appwin_ms|start.*.paint_ms|start.*.cpu3s_ms|cli.*_wall_ms|open.2m.frame_max_ms) dir=info;; esac
      case "$k" in query.100k.frame_max_ms) dir=lower;; esac
      printf '%s\t%s\t%s\t%s\t%s\tlite\t%s\t%s\n' "$k" "$v" "$u" "$(tol_of "$u" "$k")" "$dir" "$COMMIT" "$(date +%F)"
    done < "$UPD"; } | sort -t$'\t' -k1,1 -s | awk '/^#/ {print; next} {body[++n]=$0} END {for (i=1;i<=n;i++) print body[i]}' > "$BASE.new"
  # 머리 주석 두 줄을 맨 위로.
  { grep '^# perf' "$BASE.new"; grep '^# key' "$BASE.new"; grep -v '^#' "$BASE.new"; } > "$BASE"; rm -f "$BASE.new"
  log "기준선 갱신: $BASE($(grep -vc '^#' "$BASE")개 지표)"
fi
REG=0; BET=0; PAS=0; NOB=0; MIS=0; NOI=0
# 눈금 비(이번 ÷ 기준선) — 0.90~1.10 밖이면 시간 지표(ms · s)의 후퇴·개선 판정을 NOISY로 내린다.
BCAL=$( [ -f "$BASE" ] && awk -F'\t' '$1=="env.calib_cpu_us" {print $2; exit}' "$BASE" )
CALOK=1; CALNOTE=""
if num "${BCAL:-}" && [ "$BCAL" -gt 0 ]; then
  CALR=$(awk -v a="$CAL" -v b="$BCAL" 'BEGIN{printf "%.2f", a/b}')
  CALOK=$(awk -v r="$CALR" 'BEGIN{print (r >= 0.90 && r <= 1.10) ? 1 : 0}')
  CALNOTE=" · 눈금 ×$CALR$([ "$CALOK" = 0 ] && echo "(기계 상태가 기준선과 다름 → 시간 판정은 NOISY)")"
fi
{ printf '\n| 지표 | 값 | 기준 | 변화 | 허용 | 판정 |\n|---|---|---|---|---|---|\n'
  while IFS=$'\t' read -r k v u n sp; do
    line=$( [ -f "$BASE" ] && awk -F'\t' -v k="$k" '$1==k {print; exit}' "$BASE" )
    if [ -z "$line" ]; then NOB=$((NOB + 1)); printf '| %s | %s %s | - | - | - | NOBASE |\n' "$k" "$v" "$u"; continue; fi
    bv=$(echo "$line" | cut -f2); tol=$(echo "$line" | cut -f4); dir=$(echo "$line" | cut -f5)
    res=$(awk -v v="$v" -v b="$bv" -v t="$tol" -v d="$dir" 'BEGIN {
      if (b == 0) { pct = (v == 0) ? 0 : 100 } else { pct = (v - b) * 100.0 / (b < 0 ? -b : b) }
      j = "PASS"; if (d == "info") j = "INFO"; else if (d == "higher") { if (pct < -t) j = "REGRESS"; else if (pct > t) j = "BETTER" } else { if (pct > t) j = "REGRESS"; else if (pct < -t) j = "BETTER" }
      printf "%+.1f%%\t%s", pct, j }')
    j=${res##*$'\t'}
    if [ "$CALOK" = 0 ]; then case "$u:$j" in ms:REGRESS|ms:BETTER|s:REGRESS|s:BETTER) j=NOISY;; esac; fi
    case "$j" in REGRESS) REG=$((REG + 1));; BETTER) BET=$((BET + 1));; PASS) PAS=$((PAS + 1));; NOISY) NOI=$((NOI + 1));; esac
    printf '| %s | %s %s | %s | %s | ±%s%% | %s |\n' "$k" "$v" "$u" "$bv" "${res%%$'\t'*}" "$tol" "$j"
  done < "$MET"
  # 기준선에는 있는데 이번에 재지 못한 지표(같은 수준에서 기대되는 것만 알 수 없으므로 전부 적는다).
  #   ★ `--only`로 일부 단계만 돌려도 **그 단계에 속한 지표**는 본다(12-05 — 종전에는 `--only`면 이 검사가 통째로 꺼져,
  #   `--only build`에서 탐침이 깨진 `build.edit.i18n_add_s`가 조용히 빠졌다). 지표 → 단계 = 열쇠의 머리(`stage_of_key`).
  stage_of_key() { case "$1" in size.*) echo size;; start.*|mem.login.*|mem.conn.*) echo startup;; palette.*) echo palette;; deco.*) echo deco;; type.line2m*) echo longtype;; type.*) echo type;; open.*|mem.open*) echo scenario;;
    mem.tree20k*) echo tree;; mem.*|query.*) echo memory;; cli.*) echo cli;; build.*) echo build;; *) echo "";; esac; }
  if [ -f "$BASE" ]; then
    awk -F'\t' 'NR==FNR {seen[$1]=1; next} /^#/ {next} !($1 in seen) {print $1}' "$MET" "$BASE" | while read -r k; do
      if [ -n "$ONLY" ]; then st=$(stage_of_key "$k"); { [ -n "$st" ] && want "$st"; } || continue; fi
      case "$LEVEL:$k" in quick:build.*|quick:open.6m*|quick:open.20m*|quick:open.65m*|quick:mem.open6m*|quick:mem.open20m*|quick:mem.open65m*|quick:mem.leak.*|quick:mem.tree20k*) continue;; esac
      printf '| %s | - | (기준선에 있음) | - | - | MISSING |\n' "$k"
    done
  fi
} > "$OUT/judge.md"
MIS=$(grep -c '| MISSING |' "$OUT/judge.md" 2>/dev/null)
# 기동 예산(S-14 = 빈 창 바닥 + 150 ms · 실제 창에서만 판정 · 위 s_startup 주석).
BUDGET=""; OVER=$(awk -F'\t' '$1=="start.login.over_floor_ms" {print $2}' "$MET" | tail -1)
if num "${OVER:-}"; then
  if [ "$MODE" != visible ]; then BUDGET=" · 기동 바닥 +$OVER ms(헤드리스 참고 · 예산 판정은 --visible)"
  elif [ "$OVER" -le 150 ]; then BUDGET=" · 기동 예산 OK(바닥 +$OVER ≤ 150 ms)"
  else BUDGET=" · ★ 기동 예산 초과(바닥 +$OVER > 150 ms)"; fi
fi
HEAD="REGRESS $REG · BETTER $BET · PASS $PAS · NOISY $NOI · NOBASE $NOB · MISSING ${MIS:-0} · 실패 단계 $FAILN$CALNOTE${BUDGET:-}"
{ echo "$HEAD"; echo; cat "$SUM"; cat "$OUT/judge.md"; printf '\n로그 = %s\n' "$OUT"; } > "$SUM.tmp" && mv "$SUM.tmp" "$SUM"
# 이력(지표별 시계열 · verify history와 같은 꼴): 날짜 · 커밋 · 수준 · 키 · 값 · 단위.
awk -F'\t' -v d="$(date +%F)" -v c="$COMMIT" -v l="$LEVEL" '{printf "%s\t%s\t%s\t%s\t%s\t%s\n", d, c, l, $1, $2, $3}' "$MET" >> "$ROOT/target/perf/history.tsv"
board "done" "$BID" "$([ $((REG + FAILN)) -eq 0 ] && echo ok || echo fail)" "$HEAD · perf/$(basename "$OUT")/summary.txt" >/dev/null 2>&1
echo "$HEAD"; echo "요약 = $SUM"
exit $((REG + FAILN))
