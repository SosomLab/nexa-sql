#!/usr/bin/env bash
# V1 tab-tooltip — 편집기 탭 툴팁이 프레임 간격 깨움 없이도 제때 뜨고 사라진다(T-578 C4 · 12-27).
#   앱 안 포인터 사건 `ui.move:x/y`(OS 커서는 건드리지 않는다) + 상태 덤프 `tabs.dump`의 `tab.tooltip=<0|1> idx=<n>` 줄 대조
#   (포인터가 탭 위에 없으면 그 줄이 없다 = "none"). 종전의 캡처 픽셀 판정을 대신한다(배율 · 캡처 형식과 무관).
#   시각(ms): 탭 둘(`file.new` 1500) · 기준 2500 · 첫 탭 위로 3000 · ① 3500(0.5초 = 아직 없음) · ② 4500(1.5초 = 뜸) ·
#     같은 탭 안에서 조금 이동 4600 · ②b 5200(유지) · 탭 밖 5300 · ③ 5800(사라짐) · 둘째 탭 5900 · ④ 7400(둘째 탭 것).
#   깨움 횟수 자체는 `scripts/perf-wakes.sh`가 잰다(여기서는 `perf.counts`로 머무는 3초의 깨움이 프레임 간격이 아님만 본다 = t1).
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_set "window.main_size=1400,900" "project.autosave=off"
O=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/tt-d*.txt "$V1_OUT"/tt-c*.txt
v1_gui tt "@after:1500:file.new,@after:2500:tabs.dump:$O/tt-d0.txt,@after:3000:ui.move:365/80,@after:3500:tabs.dump:$O/tt-d1.txt,@after:4500:tabs.dump:$O/tt-d2.txt,@after:4600:ui.move:375/82,@after:5200:tabs.dump:$O/tt-d2b.txt,@after:5300:ui.move:700/400,@after:5800:tabs.dump:$O/tt-d3.txt,@after:5900:ui.move:470/80,@after:7400:tabs.dump:$O/tt-d4.txt,@after:7800:file.exit,@after:8200:toolbar.pick:project.exit_skip" 30
expect_eq "no-panic" "$(grep -c 'panicked' "$V1_OUT/tt.stderr")" "0"
tip() { if [ -f "$V1_OUT/tt-$1.txt" ]; then local l; l=$(grep '^tab\.tooltip=' "$V1_OUT/tt-$1.txt" | tr -d '\r'); echo "${l:-none}"; else echo "no-dump"; fi; }
expect_eq "dumps-written" "$(ls "$V1_OUT"/tt-d*.txt 2>/dev/null | wc -l | tr -d ' ')" "6"
expect_eq "two-tabs" "$(grep -vc '^tab\.tooltip=' "$V1_OUT/tt-d0.txt" 2>/dev/null)" "2"
expect_eq "none-before-hover" "$(tip d0)" "none"
expect_eq "not-yet-at-0.5s" "$(tip d1)" "tab.tooltip=0 idx=0"
expect_eq "shown-at-1.5s" "$(tip d2)" "tab.tooltip=1 idx=0"
expect_eq "kept-on-move-inside-tab" "$(tip d2b)" "tab.tooltip=1 idx=0"
expect_eq "gone-after-leave" "$(tip d3)" "none"
expect_eq "shown-on-other-tab" "$(tip d4)" "tab.tooltip=1 idx=1"
# t1 — 탭 위 3초의 깨움이 프레임 간격(≈180)이 아니다: 유휴 대비 넉넉히 60 이하.
v1_gui tw "@after:4000:perf.counts:$O/tt-c0.txt,@after:4010:ui.move:365/80,@after:7010:perf.counts:$O/tt-c1.txt,@after:7500:file.exit" 30
W0=$(sed -n 's/.*wakes=\([0-9]*\).*/\1/p' "$V1_OUT/tt-c0.txt" 2>/dev/null); W1=$(sed -n 's/.*wakes=\([0-9]*\).*/\1/p' "$V1_OUT/tt-c1.txt" 2>/dev/null)
if [ -n "$W0" ] && [ -n "$W1" ]; then
  echo "INFO $V1_NAME 탭 위 3초 wakes +$((W1 - W0))"
  if [ $((W1 - W0)) -le 60 ]; then v1_pass "hover-wakes-not-per-frame"; else v1_failmsg "hover-wakes-not-per-frame" "wakes +$((W1 - W0))(기대 ≤ 60 · 종전 ≈190)"; fi
else
  v1_failmsg "hover-wakes-not-per-frame" "perf.counts 덤프 없음"
fi
v1_done
