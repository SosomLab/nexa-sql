#!/usr/bin/env bash
# test-repeat.sh — nexa-sql 본체 시험을 N번 되풀이해 **간헐 실패 · 비정상 종료**(SIGSEGV 등)를 잡는다(T-191).
#   시험 바이너리를 한 번 짓고 그 파일을 N번 돌린다(병렬 기본). 실패한 회차의 출력만 target/test-repeat/ 에 남긴다.
#   사용: scripts/test-repeat.sh [N=20] [-- <시험 필터 · 옵션>]
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT" || exit 2
N=${1:-20}; shift 2>/dev/null || true; [ "${1:-}" = "--" ] && shift
OUT="$ROOT/target/test-repeat"; rm -rf "$OUT"; mkdir -p "$OUT"
BIN=$(cargo test -p nexa-sql --bin nexa-sql --no-run --message-format=json 2>/dev/null \
  | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -1)
[ -x "$BIN" ] || { echo "시험 바이너리를 찾지 못함"; exit 2; }
fail=0
for i in $(seq 1 "$N"); do
  "$BIN" "$@" > "$OUT/run$i.log" 2>&1; rc=$?
  if [ $rc -ne 0 ]; then
    fail=$((fail + 1)); echo "run $i: exit $rc$([ $rc -gt 128 ] && echo " (signal $((rc - 128)))")"
  else
    rm -f "$OUT/run$i.log"
  fi
done
echo "test-repeat: ${N}회 · 실패 ${fail}$([ $fail -gt 0 ] && echo " · 로그 = $OUT")"
[ $fail -eq 0 ]
