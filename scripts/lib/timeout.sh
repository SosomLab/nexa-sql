#!/usr/bin/env bash
# timeout.sh — GNU `timeout`이 없는 OS(macOS 기본)를 위한 대역(130차 mac · 10-17 · V3에서 win-*/conn-cmd E2E가 "timeout not found"로 앱을 못 띄움).
#   쓰는 법: 스크립트의 ROOT= 줄 다음에 `. "$ROOT/scripts/lib/timeout.sh"` — 있으면 그대로(GNU) · 없으면 gtimeout(Homebrew coreutils) ·
#   그것도 없으면 bash 대역 `timeout [-s SIG] SECS CMD…`(종료 코드 = 명령 그대로 · 제한 시간에 죽으면 128+신호 = GNU와 같은 꼴).
if ! command -v timeout >/dev/null 2>&1; then
  if command -v gtimeout >/dev/null 2>&1; then
    timeout() { gtimeout "$@"; }
  else
    timeout() {
      local sig=TERM
      if [ "$1" = -s ]; then sig=$2; shift 2; fi
      local secs=$1; shift
      # `<&0` = 비대화형 bash는 백그라운드 명령의 stdin을 /dev/null로 바꾼다 → 파이프 입력(`printf … | timeout 60 nsql run … -`)이 버려졌다(11-30 맥 V1).
      "$@" <&0 &
      local p=$!
      # 감시 쪽의 출력은 버린다 — 그대로 두면 `sleep`이 호출자의 파이프(`timeout … | grep …`)를 쥐고 있어, 명령이 바로 끝나도
      #   파이프 뒤쪽이 제한 시간을 다 기다린다(12-05 맥 · Oracle 시나리오의 조회 한 번이 60~120초).
      ( sleep "$secs"; kill -"$sig" "$p" 2>/dev/null ) >/dev/null 2>&1 &
      local w=$!
      wait "$p"; local rc=$?
      kill "$w" 2>/dev/null; wait "$w" 2>/dev/null
      return $rc
    }
  fi
fi

# ★ 142차(11-02): 헤드리스 공통 진입점 — NSQL_E2E_HEADLESS=1(또는 NSQL_FC_HEADLESS=1)이면 앱 자체 헤드리스(lib/headless.sh · 가드 있음).
. "${BASH_SOURCE[0]%/*}/headless.sh"
