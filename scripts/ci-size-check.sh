#!/usr/bin/env bash
# ci-size-check.sh — 릴리스 CI에서 실행 파일 크기를 기준선과 견준다(T-545 ④ "CI size 대조" · docs/129 §3 표 "CI 매 릴리스 = size · 경고만").
#   scripts/ci-size-check.sh <windows|macos|linux> [<Release 폴더>…]
#   폴더를 주지 않으면 target/release 와 target/*/release 를 본다. 폴더마다 nexa-sql · nsql(Windows는 .exe)의 바이트 수를
#   perf/baseline-<os>.tsv 의 `size.gui_bytes` · `size.cli_bytes`(값 · 허용 %)와 견줘 한 줄씩 적는다.
#   허용 폭을 넘게 커졌으면 GitHub 경고 주석(`::warning::`)을 낸다 — **종료 코드는 언제나 0**(릴리스를 막지 않는다 · 판정은 사람이).
#   기준선은 lite 판 값이므로 lite 변형에서만 부른다. 기준선이 없는 OS(지금 linux) · 기준선과 다른 아키텍처 조각은 값만 적는다
#   (macOS 기준선 = Apple Silicon 호스트 조각 · Universal 로 합친 파일과는 견주지 않는다).
set -u
OS=${1:-}; shift 2>/dev/null || true
case "$OS" in windows|macos|linux) ;; *) echo "usage: ci-size-check.sh <windows|macos|linux> [dir…]"; exit 0;; esac
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT" || exit 0
BASE="perf/baseline-$OS.tsv"; EXE=""; [ "$OS" = windows ] && EXE=.exe
[ $# -gt 0 ] && DIRS=("$@") || DIRS=(target/release target/*/release)
fsize() { wc -c < "$1" | tr -d ' '; }
base_of() { [ -f "$BASE" ] && awk -F'\t' -v k="$1" '$1==k {print $2 "\t" $4}' "$BASE"; }
found=0
for d in "${DIRS[@]}"; do
  for b in nexa-sql:gui nsql:cli; do
    f="$d/${b%%:*}$EXE"; k="size.${b##*:}_bytes"
    [ -f "$f" ] || continue
    found=$((found + 1)); n=$(fsize "$f"); row=$(base_of "$k")
    if [ -z "$row" ]; then echo "size: $f = $n bytes (no baseline for $OS · $k)"; continue; fi
    bv=${row%%$'\t'*}; tol=${row##*$'\t'}
    pct=$(awk -v n="$n" -v b="$bv" 'BEGIN{printf "%+.1f", (n - b) * 100 / b}')
    over=$(awk -v n="$n" -v b="$bv" -v t="$tol" 'BEGIN{print ((n - b) * 100 / b > t) ? 1 : 0}')
    echo "size: $f = $n bytes · baseline $bv · $pct% · allowed ±$tol%"
    [ "$over" = 1 ] && echo "::warning::$k grew $pct% over the baseline ($n vs $bv bytes, allowed ±$tol%) — $f · see docs/129 and perf/baseline-$OS.tsv"
  done
done
[ "$found" -gt 0 ] || echo "size: no nexa-sql/nsql binary under: ${DIRS[*]}"
exit 0
