#!/usr/bin/env bash
# V1 prefs-goto — 설정 창 `prefs.goto:<키>` 가 그 카드로 스크롤하는가(12-30 · T-186 검증에서 발견).
#   위험 = 첫 화면 밖의 카드는 배치 때 높이 0 이라 "높이 > 0 인 카드"만 찾던 이동이 헛돌았다(분류만 열리고 scroll=0).
#   격리 홈 · 헤드리스 · 입력 주입 0. 판정 = 덤프의 `scroll=<n> top_card=<키>` 한 줄.
#   a 분류 중간 키(첫 화면 밖) → top_card = 그 키 · scroll > 0
#   b 분류 마지막 키 → scroll > 0 이고 a 보다 크거나 같다(끝은 클램프 = top_card 가 그 키가 아닐 수 있다)
#   c 첫 화면 안의 키(분류 둘째) → top_card = 그 키(종전 동작)
#   d 열린 뒤 없는 키 → 변화 없음(c 와 같은 줄)   e 분류 첫 키 → top_card = 그 키 · scroll 은 위 여백(20 이하)
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/pg-*; O=$(v1_m "$V1_OUT")
v1_home en; v1_set "ui.prefs_advanced=on"
v1_cli config list all > "$V1_OUT/pg-config.txt" 2>/dev/null
MID=ui.busy_ring
# MID 가 든 분류의 키 목록(순서 = 설정 창과 같다 · T-186)
awk -v k="$MID" '/^\[/{if(hit){exit} n=0; next} /^[a-z_0-9]+\./{a[++n]=$1; if($1==k)hit=1} END{for(i=1;i<=n;i++)print a[i]}' "$V1_OUT/pg-config.txt" | tr -d '\r' > "$V1_OUT/pg-keys.txt"
FIRST=$(sed -n 1p "$V1_OUT/pg-keys.txt"); SECOND=$(sed -n 2p "$V1_OUT/pg-keys.txt"); LAST=$(tail -1 "$V1_OUT/pg-keys.txt")
POS=$(grep -n "^$MID\$" "$V1_OUT/pg-keys.txt" | cut -d: -f1)
expect_eq "mid-key-is-off-first-screen" "$([ "${POS:-0}" -gt 12 ] && echo yes)" "yes"
line() { grep '^scroll=' "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | head -1; }
scr() { line "$1" | sed 's/^scroll=\([0-9-]*\).*/\1/'; }
top() { line "$1" | sed 's/.*top_card=//'; }
run() { v1_gui "pg-$1" "prefs.goto:$2,@after:3000:prefs.paint,@after:3400:prefs.dump:$O/pg-$1.txt${3:+,$3},@after:${4:-3800}:file.exit" 20; expect_not "$1-no-panic" "$V1_OUT/pg-$1.stderr" "panicked"; }
run a "$MID"
expect_eq "a-mid-top-card" "$(top pg-a.txt)" "$MID"
expect_eq "a-mid-scrolled" "$([ "$(scr pg-a.txt)" -gt 0 ] 2>/dev/null && echo yes)" "yes"
run b "$LAST"
expect_eq "b-last-scrolled-at-least-mid" "$([ "$(scr pg-b.txt)" -ge "$(scr pg-a.txt)" ] 2>/dev/null && [ "$(scr pg-b.txt)" -gt 0 ] 2>/dev/null && echo yes)" "yes"
run c "$SECOND" "@after:3700:prefs.goto:no.such_key_zz,@after:4000:prefs.paint,@after:4300:prefs.dump:$O/pg-d.txt" 4700
expect_eq "c-second-top-card" "$(top pg-c.txt)" "$SECOND"
expect_eq "d-missing-key-no-change" "$(line pg-d.txt)" "$(line pg-c.txt)"
run e "$FIRST"
expect_eq "e-first-key-top-card" "$(top pg-e.txt)" "$FIRST"
expect_eq "e-first-key-scroll-is-top-margin" "$([ "$(scr pg-e.txt)" -le 20 ] 2>/dev/null && echo yes)" "yes"
# 열린 창에서 다시 이동(창이 이미 떠 있을 때의 길 = focus_key 직접) — 스크롤은 첫 그리기에서 맞고, 카드 자리(top_card)는
#   그다음 그리기에 따라온다(헤드리스는 다시 그리기 사건이 없어 `prefs.paint` 를 한 번 더 넣는다).
v1_gui pg-f "prefs.goto:$FIRST,@after:3000:prefs.paint,@after:3300:prefs.goto:$MID,@after:3700:prefs.paint,@after:4000:prefs.dump:$O/pg-f1.txt,@after:4200:prefs.paint,@after:4500:prefs.dump:$O/pg-f.txt,@after:4900:file.exit" 20
expect_eq "f-reopen-path-scrolled-same-as-a" "$(scr pg-f1.txt)" "$(scr pg-a.txt)"
expect_eq "f-reopen-path-mid-top-card" "$(top pg-f.txt)" "$MID"
v1_done
