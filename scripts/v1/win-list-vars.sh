#!/usr/bin/env bash
# V1 win-list-vars — 경로 변수 창 · 프로필 변수 창이 창 목록(`windows.dump` = `capture_windows`)에 **한 번씩만** 나온다(T-606 · cc8d9d3f · 01-01).
#   두 창을 `all_windows` 로 옮기면서 `capture_windows` 의 따로 더하기를 뺐다 → 중복 0 · 빠짐 0. 헤드리스 · 격리 홈 · 입력 주입 0.
#   투명도 · 함께 올리기 · 보조 창 활성 판정은 실제 창이 있어야 해서 여기서 보지 않는다.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/wlv-*.txt
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null
v1_gui wlv "@after:1200:windows.dump:$W/wlv-0.txt,@after:1400:project.path_vars,@after:2000:windows.dump:$W/wlv-a.txt,@after:2300:conn.toggle,@after:3200:conn.vars:lite,@after:4000:windows.dump:$W/wlv-b.txt,@after:4400:file.exit" 30
n() { tr -d '\r' < "$V1_OUT/wlv-$1.txt" 2>/dev/null | grep -c "$2"; }
wins() { head -1 "$V1_OUT/wlv-$1.txt" 2>/dev/null | tr -d '\r'; }
expect_not no-panic "$V1_OUT/wlv.stderr" "panicked"
expect_eq before-opening-neither-window-is-listed "$(n 0 'Path Variables')/$(n 0 'Profile variables')" "0/0"
expect_eq path-vars-window-listed-once "$(n a 'Path Variables')/$(n a 'Profile variables')" "1/0"
expect_eq both-vars-windows-listed-once-each "$(wins b)|$(n b 'Path Variables')/$(n b 'Profile variables')" "wins=4|1/1"
expect_eq no-duplicate-window-lines "$(tr -d '\r' < "$V1_OUT/wlv-b.txt" 2>/dev/null | tail -n +2 | sort | uniq -d | wc -l | tr -d ' ')" "0"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/wlv-*.txt
v1_done
