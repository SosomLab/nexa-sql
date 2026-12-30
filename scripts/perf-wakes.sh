#!/usr/bin/env bash
# perf-wakes.sh — 이벤트 루프 깨움 · 주 창 그리기 횟수의 "지금 값"(T-578 C4 · C5 · 12-27).
#   기동 명령 `perf.counts:<경로>`(= `paints=N wakes=M` 한 줄)를 구간 앞뒤로 찍어 차를 낸다. Debug · 격리 홈 · 헤드리스 · 1400×900.
#   구간(각 3초 · C만 1.5초):
#     A idle     기동이 가라앉은 뒤 아무것도 안 함(캐럿 깜빡임만)
#     B tabhover 포인터를 편집기 탭 위에(`ui.move` = 앱 안 사건 · OS 커서는 건드리지 않는다) — 툴팁 대기 0.9초 + 뜬 뒤 머무는 구간
#     C aimock   모의 AI 호스트(`NSQL_AI_MOCK=1` · 글 조각 4개 · 5 ms 간격 + 도구 한 번)에 `ai.send` 한 번 · 기본 `ai.mode=api` 그대로 —
#                api 모드는 **AI 프로필이 있어야** 모의가 돈다(없으면 보내기가 프로필 폼을 연다 = 제품 동작 · 489cf51b) → 격리 홈에
#                모의용 프로필(`ai/profiles.conf` · 이름만 · 키 없음 — 모의는 키 조회 앞에서 갈린다)을 미리 만든다(12-27 · 종전 = `ai.mode=cli` 우회)
#   읽는 법: 헤드리스는 그리기 요청마다 깨움이 한 번 더 붙는다 → paints와 wakes를 함께 본다 · B − A가 C4 · C가 C5의 크기.
#   판정(PASS/FAIL)은 하지 않는다 — 수치만(`target/perf-wakes/<시각>/summary.txt`). 기준선 지표가 아니다(perf.sh와 별개).
#     C는 `--chunks "4 50 200"`처럼 조각 수를 여럿 줄 수 있다(`NSQL_AI_MOCK_CHUNKS` · 4 = 환경 변수 없이 종전 각본 · 구간 = 조각 수 × 5 ms + 1.5초).
#     D findhover 찾기 막대를 열고 포인터를 그 단추 위에 3초(`--find-xy x/y` · 주면 잰다 — 좌표는 배율 · 배치에 달려 기본값을 두지 않는다)
#     E explhover 격리 홈의 빈 SQLite에 접속해 객체 탐색기 행 위 3초(`--expl-xy "x/y …"` · 줄 때만 · 좌표마다 한 구간 · 끝에 캡처 하나 — 툴팁이 떴는지 눈으로)
# 사용: scripts/perf-wakes.sh [--runs N(기본 2)] [--tab-xy x/y(기본 365/80 = 배율 1의 첫 탭)] [--chunks "4 50 200"(기본 4)] [--find-xy x/y] [--expl-xy "120/120 130/144 132/168"]
export MSYS2_ENV_CONV_EXCL="${MSYS2_ENV_CONV_EXCL:+$MSYS2_ENV_CONV_EXCL;}NSQL_STARTUP_CMD"   # Git Bash 가 기동 명령 값(`a:b:c`)을 경로 목록으로 보고 `;` 로 바꿔 넘기지 않게(T-596 · 12-30)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
RUNS=2; TABXY=365/80; CHUNKS=4; FINDXY=; EXPLXY=
while [ $# -gt 0 ]; do case "$1" in --runs) RUNS=$2; shift 2;; --tab-xy) TABXY=$2; shift 2;; --chunks) CHUNKS=$2; shift 2;; --find-xy) FINDXY=$2; shift 2;; --expl-xy) EXPLXY=$2; shift 2;; *) echo "모르는 인자: $1"; exit 2;; esac; done
case "$(uname -s 2>/dev/null)" in MINGW*|MSYS*|CYGWIN*) SUF=.exe;; *) SUF=;; esac
EXE="$ROOT/target/debug/nexa-sql$SUF"
[ -x "$EXE" ] || { echo "Debug 실행 파일 없음: $EXE"; exit 1; }
OUT="$ROOT/target/perf-wakes/$(date +%Y%m%d-%H%M%S)"; mkdir -p "$OUT"
M() { cygpath -m "$1" 2>/dev/null || echo "$1"; }
O=$(M "$OUT")
SUM="$OUT/summary.txt"
echo "# perf-wakes · $(date '+%Y-%m-%d %H:%M') · $(git rev-parse --short HEAD 2>/dev/null) · Debug · 헤드리스 · 1400×900 · runs=$RUNS" > "$SUM"
printf '%-13s %-4s %8s %8s  %s\n' 구간 회차 paints wakes "(앞 → 뒤)" >> "$SUM"
one() { # <구간> <회차> <env 줄 또는 빈 글> <명령 목록> <앞 덤프> <뒤 덤프>
  local name=$1 i=$2 envs=$3 cmd=$4 f0=$5 f1=$6
  local H; H=$(mktemp -d "${TEMP:-/tmp}/nsql-wakes-XXXX")
  printf 'ui.lang=en\ndemo.prompted=on\nexplorer.details=off\nproject.ask_path_vars=off\nproject.autosave=off\nwindow.main_size=1400,900\n%b' "${EXTRA_SET:-}" > "$H/settings.conf"
  if [ -n "${WITH_AI_PROFILE:-}" ]; then mkdir -p "$H/ai"; printf 'current=mock\n\nname=mock\nprovider=claude\n' > "$H/ai/profiles.conf"; fi
  local arg=(); if [ -n "${WITH_SQLITE:-}" ]; then NSQL_HOME="$H" "$ROOT/target/debug/nsql$SUF" conn add lite "sqlite:$(M "$H")/d.sqlite" -d sqlite --no-prompt </dev/null >/dev/null 2>&1; arg=(lite); fi
  env $envs NSQL_HOME="$H" NSQL_HEADLESS=1 NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="$cmd" timeout -s KILL 40 "$EXE" "${arg[@]}" > "$OUT/$name-$i.stdout" 2> "$OUT/$name-$i.stderr"
  rm -rf "${H:?}"
  local p0 w0 p1 w1
  p0=$(sed -n 's/.*paints=\([0-9]*\).*/\1/p' "$f0" 2>/dev/null); w0=$(sed -n 's/.*wakes=\([0-9]*\).*/\1/p' "$f0" 2>/dev/null)
  p1=$(sed -n 's/.*paints=\([0-9]*\).*/\1/p' "$f1" 2>/dev/null); w1=$(sed -n 's/.*wakes=\([0-9]*\).*/\1/p' "$f1" 2>/dev/null)
  if [ -n "$p0" ] && [ -n "$p1" ] && [ -n "$w0" ] && [ -n "$w1" ]; then
    printf '%-13s %-4s %8s %8s  (paints %s → %s · wakes %s → %s)\n' "$name" "$i" "$((p1 - p0))" "$((w1 - w0))" "$p0" "$p1" "$w0" "$w1" >> "$SUM"
  else
    printf '%-13s %-4s %8s %8s  (덤프 없음)\n' "$name" "$i" - - >> "$SUM"
  fi
}
for i in $(seq 1 "$RUNS"); do
  one idle "$i" "" "@after:4000:perf.counts:$O/idle-$i-0.txt,@after:7000:perf.counts:$O/idle-$i-1.txt,@after:7500:file.exit" "$OUT/idle-$i-0.txt" "$OUT/idle-$i-1.txt"
  one tabhover "$i" "" "@after:4000:perf.counts:$O/tabhover-$i-0.txt,@after:4010:ui.move:$TABXY,@after:7010:perf.counts:$O/tabhover-$i-1.txt,@after:7500:file.exit" "$OUT/tabhover-$i-0.txt" "$OUT/tabhover-$i-1.txt"
  for n in $CHUNKS; do
    tag="aimock$n"; envs="NSQL_AI_MOCK=1"; [ "$n" = 4 ] || envs="NSQL_AI_MOCK=1 NSQL_AI_MOCK_CHUNKS=$n"
    end=$((4010 + n * 5 + 1500))
    WITH_AI_PROFILE=1 one "$tag" "$i" "$envs" "@after:2000:ai.open,@after:4000:perf.counts:$O/$tag-$i-0.txt,@after:4010:ai.send:hello,@after:$end:perf.counts:$O/$tag-$i-1.txt,@after:$((end + 100)):ai.dump:$O/$tag-$i-ai.txt,@after:$((end + 500)):file.exit" "$OUT/$tag-$i-0.txt" "$OUT/$tag-$i-1.txt"
  done
  if [ -n "$FINDXY" ]; then
    one findhover "$i" "" "@after:2000:edit.find,@after:4000:perf.counts:$O/findhover-$i-0.txt,@after:4010:ui.move:$FINDXY,@after:7010:perf.counts:$O/findhover-$i-1.txt,@after:7500:file.exit" "$OUT/findhover-$i-0.txt" "$OUT/findhover-$i-1.txt"
  fi
  for xy in $EXPLXY; do
    tag="expl${xy//\//_}"; C="@connected:"
    WITH_SQLITE=1 one "$tag" "$i" "" "${C}@after:3000:perf.counts:$O/$tag-$i-0.txt,${C}@after:3010:ui.move:$xy,${C}@after:6010:perf.counts:$O/$tag-$i-1.txt,${C}@after:6100:capture:$O/$tag-$i.png,${C}@after:6500:file.exit,@after:25000:file.exit" "$OUT/$tag-$i-0.txt" "$OUT/$tag-$i-1.txt"
  done
done
cat "$SUM"
