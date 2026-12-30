#!/usr/bin/env bash
# perf-ab.sh — 두 판(실행 파일)을 **번갈아** 돌려 타이핑 프레임 지표를 견준다(12-29 · T-555/T-588 가르기에서 올림).
#   한 판을 여러 번 잰 뒤 다른 판을 재면 시스템 상태 흔들림이 판 차이로 보인다 → A B A B … 순으로 돌리고 회차별 값을 전부 남긴다.
#   절차 = perf.sh `type_run` 과 같다(헤드리스 · 격리 홈 · 창 1400×900 · 한 글자 240번 · 50 ms 간격 · `NSQL_TRACE_FRAMES` 60프레임 묶음).
#   값 = 마지막 묶음의 avg · max · editor(perf.sh 와 같은 읽기) + **묶음 수 · 묶음별 avg 전부**(되먹임 = 묶음 수가 줄고 뒤 묶음이 뛴다).
# 사용: scripts/perf-ab.sh --a <exe> --b <exe> [--metric tail|ko|ascii|2m] [--runs 6] [--spike 60] [--out target/perf-ab/<id>]
#   exe = Release lite `nexa-sql`(판마다 따로 보관한 사본) · 자료 = target/perf/data(perf.sh 가 만든 것 · 없으면 perf.sh --only longtype 먼저)
#   --spike = 이 값(ms)을 넘는 회차를 "튐"으로 센다. 요약 = <out>/summary.txt · 원자료 = <out>/runs.tsv · <회차>-<판>.stderr
#   기준선과 견주지 않는다(판 둘의 상대 비교 전용) · 입력 주입 0 · 끝나면 격리 홈 삭제.
export MSYS2_ENV_CONV_EXCL="${MSYS2_ENV_CONV_EXCL:+$MSYS2_ENV_CONV_EXCL;}NSQL_STARTUP_CMD"   # Git Bash 가 기동 명령 값(`a:b:c`)을 경로 목록으로 보고 `;` 로 바꿔 넘기지 않게(T-596 · 12-30)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) ROOT="$(cygpath -m "$ROOT")"; EXE=.exe; WIN=1;; *) EXE=""; WIN=0;; esac
. "$ROOT/scripts/lib/board.sh" 2>/dev/null || board() { :; }
A=""; B=""; METRIC=tail; RUNS=6; SPIKE=60; OUT=""
while [ $# -gt 0 ]; do case "$1" in
  --a) A=$2; shift 2;; --b) B=$2; shift 2;; --metric) METRIC=$2; shift 2;; --runs) RUNS=$2; shift 2;;
  --spike) SPIKE=$2; shift 2;; --out) OUT=$2; shift 2;; *) echo "모르는 인자: $1"; exit 2;; esac; done
[ -x "$A" ] && [ -x "$B" ] || { echo "--a · --b 실행 파일이 필요하다"; exit 2; }
DATA="$ROOT/target/perf/data"
case "$METRIC" in
  tail) FILE="$DATA/line2m_ko_tail.sql"; CARET=500000; PRE=2; POST=40;;
  ko) FILE="$DATA/line2m_ko.sql"; CARET=500000; PRE=2; POST=40;;
  ascii) FILE="$DATA/line2m_ascii.sql"; CARET=1000000; PRE=2; POST=40;;
  2m) FILE="$DATA/mid2m.sql"; CARET=1000000; PRE=0; POST=0;;
  *) echo "--metric tail|ko|ascii|2m"; exit 2;; esac
[ -f "$FILE" ] || { echo "자료 없음: $FILE (scripts/perf.sh --level quick --only type,longtype 를 먼저)"; exit 2; }
OUT="${OUT:-$ROOT/target/perf-ab/$(date +%Y%m%d-%H%M%S)-$METRIC}"; mkdir -p "$OUT"
NSQL="$ROOT/target/lite/release/nsql$EXE"
H=$(mktemp -d "${TMPDIR:-/tmp}/nsql-perfab-XXXXXX"); [ "$WIN" = 1 ] && H="$(cygpath -m "$H")"
export NSQL_HOME="$H" NSQL_NO_ACTIVATE=1 NSQL_HEADLESS=1
[ -d "$ROOT/target/perf/drivers" ] && export NSQL_DRIVER_DIR="$ROOT/target/perf/drivers"
printf 'ui.lang=en\ndemo.prompted=on\nproject.autosave=off\nwindow.main_size=1400,900\nwindow.monitor=1\n' > "$H/settings.conf"
ARG=""; [ -x "$NSQL" ] && "$NSQL" conn add Local "sqlite:$H/local.sqlite" -d sqlite --no-prompt >/dev/null 2>&1 && ARG=Local
X="$OUT/x.txt"; printf 'x' > "$X"
T=$(( PRE * 1000 + 4000 )); CMD="open:$FILE,@after:$(( T - 1000 )):editor.caret:$CARET"
for i in $(seq 1 240); do CMD="$CMD,@after:$T:editor.paste:$X"; T=$((T + 50)); done
SECS=$(( T / 1000 + 3 + POST ))
TSV="$OUT/runs.tsv"; printf 'run\tver\tavg\tmax\teditor\tbundles\tall_avg\n' > "$TSV"
BID="perf-ab-$$"; board start "$BID" "${BOARD_SES:-협업}" "perf-ab $METRIC × $RUNS" "$(( RUNS * 2 * SECS / 60 + 1 ))" >/dev/null 2>&1
one() { # <판> <exe> <회차>
  local tag="$3-$1" pid i=0 best all n
  # shellcheck disable=SC2086
  NSQL_TRACE_FRAMES=1 NSQL_STARTUP_CMD="$CMD" "$2" $ARG > "$OUT/$tag.stdout" 2> "$OUT/$tag.stderr" &
  pid=$!
  while [ $i -lt $SECS ] && kill -0 $pid 2>/dev/null; do sleep 1; i=$((i+1)); done
  kill $pid 2>/dev/null; wait $pid 2>/dev/null
  n=$(grep -c '^\[frames\] n=' "$OUT/$tag.stderr")
  best=$(grep '^\[frames\] n=' "$OUT/$tag.stderr" | tail -1 | sed -n 's/.* avg \([0-9.]*\)ms max \([0-9.]*\)ms .* editor \([0-9.]*\) .*/\1\t\2\t\3/p')
  all=$(grep '^\[frames\] n=' "$OUT/$tag.stderr" | sed -n 's/.* avg \([0-9.]*\)ms.*/\1/p' | paste -sd' ' -)
  printf '%s\t%s\t%s\t%s\t%s\n' "$3" "$1" "${best:-?	?	?}" "$n" "$all" >> "$TSV"
}
for r in $(seq 1 "$RUNS"); do
  one A "$A" "$r"; one B "$B" "$r"
  board step "$BID" "$r/$RUNS" "$METRIC $(tail -1 "$TSV" | cut -f2-3 | tr '\t' ' ')" >/dev/null 2>&1
done
rm -rf "$H"
{
  echo "# perf-ab $METRIC · 회차 $RUNS · 튐 기준 > $SPIKE ms · $(date '+%Y-%m-%d %H:%M')"
  echo "A = $A"; echo "B = $B"; echo
  echo "| 회차 | A avg · max · editor(묶음) | A 묶음별 avg | B avg · max · editor(묶음) | B 묶음별 avg |"
  echo "|---|---|---|---|---|"
  for r in $(seq 1 "$RUNS"); do
    awk -F'\t' -v r="$r" '$1==r && $2=="A"{a=$3" · "$4" · "$5" ("$6")"; aa=$7} $1==r && $2=="B"{b=$3" · "$4" · "$5" ("$6")"; bb=$7} END{print "| " r " | " a " | " aa " | " b " | " bb " |"}' "$TSV"
  done
  echo
  for v in A B; do
    awk -F'\t' -v v="$v" -v sp="$SPIKE" '$2==v && $3+0>0 {n++; x[n]=$3+0; if ($3+0>sp) s++} END{ if(!n){print v ": 값 없음"; exit}
      for(i=1;i<=n;i++)for(j=i+1;j<=n;j++)if(x[j]<x[i]){t=x[i];x[i]=x[j];x[j]=t}
      med=(n%2)?x[(n+1)/2]:(x[n/2]+x[n/2+1])/2; printf "%s: min %.2f · 중앙값 %.2f · max %.2f · 튐 %d/%d\n", v, x[1], med, x[n], s+0, n}' "$TSV"
  done
} > "$OUT/summary.txt"
cat "$OUT/summary.txt"
board done "$BID" ok "$(tail -2 "$OUT/summary.txt" | paste -sd' ' - | cut -c1-120)" >/dev/null 2>&1
