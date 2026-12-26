#!/usr/bin/env bash
# V1 license-flash — 라이선스 창 안내 글(플래시)이 유지 구간에 다시 그리지 않고, 끝나면 지워지고 멈춘다(T-578 C2(b) · 12-27).
#   기동 명령 `license.flash:<글>` = 클립보드를 건드리지 않고 `set_flash`만 · `license.dump:` 끝 줄 `paints=<그리기 횟수> flash=<0|1>`.
#   시각(ms · 플래시 = 2000): d0 2100(직후) · d1 3600(유지 2초 안) · 캡처① 3700 · d2 8500(유지 2000 + 페이드 3000 지남) · d3 9500 · 캡처② 9700.
#   캡처는 그리기를 한 번 일으키므로 d0→d1 · d2→d3 구간 밖에 둔다(d1→d2 증가분에는 캡처① 한 번이 섞인다).
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_set "ui.flash_hold_ms=2000" "ui.flash_ms=3000"
O=$(v1_m "$V1_OUT")
v1_gui lf "@after:1200:help.license,@after:2000:license.flash:Copied,@after:2100:license.dump:$O/lf-d0.txt,@after:3600:license.dump:$O/lf-d1.txt,@after:3700:capture:$O/lf-1.png@license,@after:8500:license.dump:$O/lf-d2.txt,@after:9500:license.dump:$O/lf-d3.txt,@after:9700:capture:$O/lf-2.png@license,@after:10300:file.exit" 30
pv() { sed -n 's/.*paints=\([0-9][0-9]*\).*/\1/p' "$V1_OUT/lf-$1.txt" 2>/dev/null | tail -1; }
fv() { sed -n 's/.*flash=\([01]\).*/\1/p' "$V1_OUT/lf-$1.txt" 2>/dev/null | tail -1; }
P0=$(pv d0); P1=$(pv d1); P2=$(pv d2); P3=$(pv d3)
expect_eq "no-panic" "$(grep -c 'panicked' "$V1_OUT/lf.stderr")" "0"
if [ -z "$P0" ] || [ -z "$P1" ] || [ -z "$P2" ] || [ -z "$P3" ]; then
  v1_failmsg "dumps-written" "paints 줄 없음(d0='$P0' d1='$P1' d2='$P2' d3='$P3')"
else
  v1_pass "dumps-written"
  echo "INFO $V1_NAME paints d0=$P0 d1=$P1 d2=$P2 d3=$P3 · 유지 구간 +$((P1 - P0)) · 페이드(캡처 1회 포함) +$((P2 - P1)) · 끝난 뒤 +$((P3 - P2))"
  expect_eq "flash-shown" "$(fv d0)" "1"
  expect_eq "flash-held" "$(fv d1)" "1"
  # 유지 구간(1.5초)에 다시 그리기 ≤ 1 — 종전(그리기 안에서 매번 다시 청함)이면 수십~수백.
  if [ $((P1 - P0)) -le 1 ]; then v1_pass "hold-no-repaint"; else v1_failmsg "hold-no-repaint" "유지 구간 그리기 +$((P1 - P0))(기대 ≤ 1)"; fi
  # 페이드는 실제로 프레임을 그려야 한다(0이면 한 번에 사라진 것).
  if [ $((P2 - P1)) -ge 3 ]; then v1_pass "fade-frames"; else v1_failmsg "fade-frames" "페이드 그리기 +$((P2 - P1))(기대 ≥ 3)"; fi
  expect_eq "flash-cleared" "$(fv d2)" "0"
  expect_eq "idle-after" "$((P3 - P2))" "0"
fi
[ "${V1_KEEP_CAPTURE:-0}" = 1 ] || [ "$_v1_fail" -gt 0 ] || rm -f "$V1_OUT/lf-1.png" "$V1_OUT/lf-2.png"
v1_done
