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
# ── 이력 목록이 열린 채 **지금 글과 같은 항목**의 Enter = 목록을 닫고 상자의 Enter 로 이어진다(cc8d9d3f · 종전 = 닫기만).
#   개요: 앞 실행이 "gam" 을 이력에 심고(Enter = 이동 → 편집기) · 다음 실행에서 글 gam → ↑(목록 · 포커스는 개요) → Enter = 이동(focus=Editor).
mk
OG="open:$W/ph-o.sql,${C}@after:1500:view.outline,${C}@after:2500:ui.key:char:g,${C}@after:2650:ui.key:char:a,${C}@after:2800:ui.key:char:m"
v1_gui pho2 "$OG,${C}@after:3400:ui.key:enter,${C}@after:3800:focus.dump:$W/ph-o2-f.txt,$(X 4200)" 40 lite
v1_gui pho3 "$OG,${C}@after:3400:ui.key:up,${C}@after:3700:focus.dump:$W/ph-o3-f0.txt,${C}@after:3900:ui.key:enter,${C}@after:4300:focus.dump:$W/ph-o3-f1.txt,$(X 4700)" 40 lite
fo() { head -1 "$V1_OUT/ph-$1.txt" 2>/dev/null | tr -d '\r'; }
expect_not outline-history-enter-no-panic "$V1_OUT/pho3.stderr" "panicked"
expect_eq outline-history-open-same-text-enter-jumps "$(box filter.outline)|$(fo o2-f)|$(fo o3-f0)|$(fo o3-f1)" '["gam"]|focus=Editor|focus=Outline|focus=Editor'
#   북마크: 상자의 Enter 는 선택한 행이 없으면 열지 않는다(기존 동작) → 목록을 연 채의 Enter 도 맨 Enter 와 같은 결과여야 한다(포커스 그대로 · 죽지 않음).
mk
v1_gui phb3 "$(printf "$BM" b3),${C}@after:3800:ui.key:enter,${C}@after:4200:focus.dump:$W/ph-b3-fA.txt,${C}@after:4400:ui.key:up,${C}@after:4800:ui.key:enter,${C}@after:5200:focus.dump:$W/ph-b3-fB.txt,$(X 5600)" 40 lite
expect_not bookmarks-history-enter-no-panic "$V1_OUT/phb3.stderr" "panicked"
expect_eq bookmarks-history-open-same-text-enter-equals-plain-enter "$(fo b3-fA)|$(fo b3-fB)" "focus=Bookmarks|focus=Bookmarks"
#   찾기 바(Recall 을 직접 쓰는 곳): abc → Enter = 다음 일치 → ↑(목록 · 캐럿 그대로) → Enter = **다음 일치**(종전 = 닫기만) → Enter = 그다음.
printf "abc\nabc\nabc\nabc\n" > "$V1_OUT/ph-f.sql"
ca() { head -1 "$V1_OUT/ph-$1.txt" 2>/dev/null | tr -d '\r\n' | grep -o 'caret=[0-9:]*'; }
mk
v1_gui phf "open:$W/ph-f.sql,${C}@after:1500:edit.find,${C}@after:2000:ui.key:char:a,${C}@after:2150:ui.key:char:b,${C}@after:2300:ui.key:char:c,${C}@after:2800:ui.key:enter,${C}@after:3200:editor.dump:$W/ph-f-1.txt,${C}@after:3400:ui.key:up,${C}@after:3700:editor.dump:$W/ph-f-2.txt,${C}@after:3800:ui.key:enter,${C}@after:4200:editor.dump:$W/ph-f-3.txt,${C}@after:4400:ui.key:enter,${C}@after:4800:editor.dump:$W/ph-f-4.txt,$(X 5200)" 40 lite
expect_not findbar-history-enter-no-panic "$V1_OUT/phf.stderr" "panicked"
expect_eq findbar-history-open-same-text-enter-finds-next "$(ca f-1)|$(ca f-2)|$(ca f-3)|$(ca f-4)|$(box find.query)" 'caret=2:4|caret=2:4|caret=3:4|caret=4:4|["abc"]'
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/ph-*.txt "$V1_OUT"/ph-o.sql "$V1_OUT"/ph-f.sql
v1_done
