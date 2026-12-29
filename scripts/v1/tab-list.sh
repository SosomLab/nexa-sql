#!/usr/bin/env bash
# V1 tab-list — 한 줄 탭 바(`tabs.rows=single`)가 넘칠 때만 오른쪽 끝에 ▾ 탭 목록(T-96 · 12-29).
#   판정 = `tabs.dump`의 조건부 줄 `tab.list.btn=x,y,w,h`(버튼이 있을 때만) · `tab.list.menu=<항목 id,…>`(목록이 열려 있을 때만) ·
#   활성 탭 머리 `*`. 클릭은 앱 안 포인터 사건 `ui.click:x/y`(OS 커서 · 포커스는 건드리지 않는다 · 좌표는 덤프가 준 실제 픽셀).
#   ① 넘침 = 버튼 있음 ② 여러 줄(`multi`) = 없음 ③ 탭이 적으면 없음 ④ ▾ 클릭 = 목록(탭 수만큼 · 탭 순서)
#   ⑤ 첫 항목 클릭 = 첫 탭이 활성 · 목록 닫힘 ⑥ 바깥 클릭 = 닫힘 · 활성 그대로.
. "$(dirname "$0")/../lib/v1.sh"
O=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/tl-*.txt
N=16; NEW=""; t=1200; for _ in $(seq $N); do NEW="$NEW@after:$t:file.new,"; t=$((t + 120)); done   # 탭 = 처음 1 + 16
T0=$((t + 600))
tabs() { grep -vc '^tab\.' "$V1_OUT/$1" 2>/dev/null; }
line() { grep "^$2" "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | head -1; }
active() { grep -v '^tab\.' "$V1_OUT/$1" 2>/dev/null | grep -n '^\*' | cut -d: -f1 | head -1; }
# ①
v1_home en; v1_set "window.main_size=1000,700" "project.autosave=off" "tabs.rows=single"
v1_gui tl-a "${NEW}@after:$T0:tabs.dump:$O/tl-a.txt,@after:$((T0 + 400)):file.exit,@after:$((T0 + 900)):toolbar.pick:project.exit_skip" 30
expect_eq a-no-panic "$(grep -c panicked "$V1_OUT/tl-a.stderr")" "0"
expect_eq a-tabs "$(tabs tl-a.txt)" "$((N + 1))"
BTN=$(line tl-a.txt 'tab\.list\.btn=' | sed 's/.*=//')
if [ -n "$BTN" ]; then v1_pass a-single-overflow-has-button; else v1_failmsg a-single-overflow-has-button "tab.list.btn 줄 없음"; fi
expect_eq a-menu-closed "$(line tl-a.txt 'tab\.list\.menu=')" ""
# ② 여러 줄 · ③ 탭 둘
v1_home en; v1_set "window.main_size=1000,700" "project.autosave=off" "tabs.rows=multi"
v1_gui tl-m "${NEW}@after:$T0:tabs.dump:$O/tl-m.txt,@after:$((T0 + 400)):file.exit,@after:$((T0 + 900)):toolbar.pick:project.exit_skip" 30
expect_eq m-tabs "$(tabs tl-m.txt)" "$((N + 1))"
expect_eq m-multi-has-no-button "$(line tl-m.txt 'tab\.list\.btn=')" ""
v1_home en; v1_set "window.main_size=1000,700" "project.autosave=off" "tabs.rows=single"
v1_gui tl-f "@after:1200:file.new,@after:2000:tabs.dump:$O/tl-f.txt,@after:2400:file.exit,@after:2900:toolbar.pick:project.exit_skip" 20
expect_eq f-tabs "$(tabs tl-f.txt)" "2"
expect_eq f-fits-has-no-button "$(line tl-f.txt 'tab\.list\.btn=')" ""
# ④ ⑤ ⑥
if [ -n "$BTN" ]; then
  IFS=, read -r BX BY BW BH <<< "$BTN"
  CX=$((BX + BW / 2)); CY=$((BY + BH / 2)); IY=$((BY + BH + BH * 6 / 10)); OX=$((BX - BW * 14)); OY=$((BY + BH * 12))
  v1_home en; v1_set "window.main_size=1000,700" "project.autosave=off" "tabs.rows=single"
  v1_gui tl-b "${NEW}@after:$T0:ui.click:$CX/$CY,@after:$((T0 + 500)):tabs.dump:$O/tl-b1.txt,@after:$((T0 + 700)):ui.click:$CX/$IY,@after:$((T0 + 1300)):tabs.dump:$O/tl-b2.txt,@after:$((T0 + 1700)):file.exit,@after:$((T0 + 2200)):toolbar.pick:project.exit_skip" 30
  expect_eq b-no-panic "$(grep -c panicked "$V1_OUT/tl-b.stderr")" "0"
  M=$(line tl-b1.txt 'tab\.list\.menu=' | sed 's/.*=//')
  expect_eq b-click-opens-list-of-all-tabs "$(echo "$M" | tr ',' '\n' | grep -c '^tablist:')" "$((N + 1))"
  expect_eq b-list-in-tab-order "$(echo "$M" | tr ',' '\n' | sed 's/tablist://' | sort -n -c 2>&1 | wc -l | tr -d ' ')" "0"
  expect_eq b-active-before-pick "$(active tl-b1.txt)" "$((N + 1))"
  expect_eq b-pick-first-switches "$(active tl-b2.txt)" "1"
  expect_eq b-pick-closes-list "$(line tl-b2.txt 'tab\.list\.menu=')" ""
  v1_home en; v1_set "window.main_size=1000,700" "project.autosave=off" "tabs.rows=single"
  v1_gui tl-c "${NEW}@after:$T0:ui.click:$CX/$CY,@after:$((T0 + 500)):tabs.dump:$O/tl-c1.txt,@after:$((T0 + 700)):ui.click:$OX/$OY,@after:$((T0 + 1300)):tabs.dump:$O/tl-c2.txt,@after:$((T0 + 1700)):file.exit,@after:$((T0 + 2200)):toolbar.pick:project.exit_skip" 30
  expect_eq c-open "$(line tl-c1.txt 'tab\.list\.menu=' | grep -c tablist)" "1"
  expect_eq c-outside-click-closes "$(line tl-c2.txt 'tab\.list\.menu=')" ""
  expect_eq c-outside-click-keeps-active "$(active tl-c2.txt)" "$((N + 1))"
else
  v1_failmsg b-click-opens-list-of-all-tabs "버튼 자리 없음(①)"
fi
v1_done
