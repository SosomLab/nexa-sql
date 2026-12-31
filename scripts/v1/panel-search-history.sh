#!/usr/bin/env bash
# V1 panel-search-history — 북마크 · 개요 패널의 검색 상자에서 **Enter 만** 써도 검색어가 이력에 남는다(T-209 곁가지 · e84b5b3d · 01-01).
#   종전 = 두 패널은 Enter 를 패널이 가로채 상자에 닿지 않았다 → Enter 로 포커스가 편집기로 옮겨질 때만(포커스 잃음) 남았다.
#   가려내는 조건(포커스가 상자에 남는 Enter): 개요 = 일치 0건 · 북마크 = 걸러진 행이 있고 Enter 가 이동하지 않는 경우(여기서는 관측으로 적는다).
#   판정 = `<NSQL_HOME>/search-history.json` 의 `filter.outline` · `filter.bookmarks` 에 그 글 · 대조 = Enter 없이 끝내면 그 열쇠에 글이 없다.
#   SQLite 격리 접속 · `ui.key:` = 앱 안 사건(OS 입력 아님).
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/ph-*.txt "$V1_OUT"/ph[0-9a-z]*.std*
C="@connected:"
printf "CREATE VIEW gamma_v AS SELECT 3 x;\nSELECT 1 AS first_q;\n" > "$V1_OUT/ph-o.sql"
X() { echo "${C}@after:$1:file.exit,${C}@after:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
box() { tr -d '\r\n ' < "$V1_HOME/search-history.json" 2>/dev/null | grep -o "\"$1\":\[[^]]*\]" | sed 's/^[^:]*://'; }
mk() { v1_home en; v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null; }
# ── 개요: 일치 0건(zzq) → Enter
mk
v1_gui pho0 "open:$W/ph-o.sql,${C}@after:1500:view.outline,${C}@after:2500:ui.key:char:z,${C}@after:2650:ui.key:char:z,${C}@after:2800:ui.key:char:q,${C}@after:3600:focus.dump:$W/ph-o0-f.txt,$(X 4000)" 40 lite
expect_eq outline-without-enter-leaves-no-history "$(box filter.outline)" ""
mk
v1_gui pho1 "open:$W/ph-o.sql,${C}@after:1500:view.outline,${C}@after:2500:ui.key:char:z,${C}@after:2650:ui.key:char:z,${C}@after:2800:ui.key:char:q,${C}@after:3400:ui.key:enter,${C}@after:3800:focus.dump:$W/ph-o1-f.txt,$(X 4200)" 40 lite
expect_not outline-no-panic "$V1_OUT/pho1.stderr" "panicked"
expect_eq outline-enter-with-no-match-saves-history "$(box filter.outline)|$(head -1 "$V1_OUT/ph-o1-f.txt" 2>/dev/null | tr -d '\r')" '["zzq"]|focus=Outline'
# ── 북마크: 북마크 하나 → 패널 → 글 → Enter
BM="open:$W/ph-o.sql,${C}@after:1500:bookmark.toggle,${C}@after:2000:view.bookmarks,${C}@after:2800:ui.key:char:p,${C}@after:2950:ui.key:char:h,${C}@after:3600:bm.rows:$W/ph-%s-rows.txt"
mk
v1_gui phb0 "$(printf "$BM" b0),${C}@after:3800:focus.dump:$W/ph-b0-f.txt,$(X 4200)" 40 lite
expect_eq bookmarks-without-enter-leaves-no-history "$(box filter.bookmarks)" ""
mk
v1_gui phb1 "$(printf "$BM" b1),${C}@after:3800:ui.key:enter,${C}@after:4200:focus.dump:$W/ph-b1-f.txt,$(X 4600)" 40 lite
expect_not bookmarks-no-panic "$V1_OUT/phb1.stderr" "panicked"
expect_eq bookmarks-enter-saves-history "$(box filter.bookmarks)" '["ph"]'
#   이력 목록이 열린 채 마지막 항목에서 ↓ = 목록을 닫고 북마크 첫 행으로(516b948d · 종전 = 목록이 열린 채의 LeaveDown 을 패널이 받지 않았다).
#   한 실행 안에서: 글 ph → Enter(이력에 남음 · 포커스는 상자) → Backspace 둘(빈 상자) → ↑(목록 열림 · 하나뿐인 항목) → ↓(떠남) → 글자 q 는 상자에 들어가지 않는다.
mk
v1_gui phb2 "$(printf "$BM" b2),${C}@after:3800:ui.key:enter,${C}@after:4100:ui.key:backspace,${C}@after:4250:ui.key:backspace,${C}@after:4700:ui.key:up,${C}@after:5100:ui.key:down,${C}@after:5500:bm.rows:$W/ph-b2-rows1.txt,${C}@after:5600:focus.dump:$W/ph-b2-f.txt,${C}@after:5800:ui.key:char:q,${C}@after:6400:bm.rows:$W/ph-b2-rows2.txt,$(X 6800)" 40 lite
expect_not bookmarks-history-down-no-panic "$V1_OUT/phb2.stderr" "panicked"
expect_eq bookmarks-history-last-item-down-leaves-to-the-rows "$(grep -ac . "$V1_OUT/ph-b2-rows1.txt" 2>/dev/null)/$(grep -ac . "$V1_OUT/ph-b2-rows2.txt" 2>/dev/null)|$(box filter.bookmarks)" "$(grep -ac . "$V1_OUT/ph-b2-rows1.txt" 2>/dev/null)/$(grep -ac . "$V1_OUT/ph-b2-rows1.txt" 2>/dev/null)|[\"ph\"]"
echo "INFO $V1_NAME 북마크 이력 ↓ 뒤: rows1 = $(tr -d '\r' < "$V1_OUT/ph-b2-rows1.txt" 2>/dev/null | tr '\n' ';' | cut -c1-200) · $(head -1 "$V1_OUT/ph-b2-f.txt" 2>/dev/null | tr -d '\r')"
echo "INFO $V1_NAME 북마크: 걸러진 행 $(grep -ac . "$V1_OUT/ph-b1-rows.txt" 2>/dev/null)줄 · Enter 뒤 $(head -1 "$V1_OUT/ph-b1-f.txt" 2>/dev/null | tr -d '\r') · 개요 Enter 뒤 $(head -1 "$V1_OUT/ph-o1-f.txt" 2>/dev/null | tr -d '\r')"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/ph-*.txt "$V1_OUT"/ph-o.sql
v1_done
