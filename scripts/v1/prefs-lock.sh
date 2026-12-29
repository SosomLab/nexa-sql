#!/usr/bin/env bash
# V1 prefs-lock — T-186(12-29) 두 조각.
#   ① 분류 트리: `config list all`의 머리글이 전부 `[그룹 ▸ 분류]` 꼴(그룹 없는 머리글 0 · 종전 = `[Result fetch]`가 맨 끝에 그룹 없이).
#   ② 잠긴 카드의 사유: 설정 창 덤프의 `lock <키> by=<글>` 줄 — 종속으로 잠긴 카드에만 · 막은 부모의 라벨이 들어 있다 ·
#      부모 조건을 채우면 줄이 없다 · 부모는 채웠지만 조상이 막으면 조상의 라벨.
. "$(dirname "$0")/../lib/v1.sh"
O=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/pl-*.txt
v1_home en
v1_cli config list all > "$V1_OUT/pl-config.txt" 2>/dev/null
expect_eq cli-headings-exist "$([ "$(grep -c '^\[' "$V1_OUT/pl-config.txt")" -gt 20 ] && echo yes)" "yes"
expect_eq cli-no-heading-without-group "$(grep '^\[' "$V1_OUT/pl-config.txt" | grep -vc ' ▸ ')" "0"
expect_eq cli-fetch-keys-under-a-group "$(awk '/^\[/{h=$0} /^grid\.auto_fetch /{print (h ~ / ▸ /) ? "grouped" : "bare"}' "$V1_OUT/pl-config.txt")" "grouped"
lockline() { grep "^lock $2 by=" "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | head -1; }
run() { v1_gui "$1" "edit.prefs:oracle.client,@after:3000:prefs.dump:$O/$1.txt,@after:3400:file.exit" 20; expect_not "$1-no-panic" "$V1_OUT/$1.stderr" "panicked"; }
# 기본값(드라이버 thin · 방식 auto): client_mode 는 드라이버 때문에 · client_dir 도 사슬의 첫 불충족 = 방식(자기 부모)
v1_home en; v1_set "ui.prefs_advanced=on" "oracle.driver=oci" "oracle.client_mode=auto"
run pl-a
expect "a-card-present" "$V1_OUT/pl-a.txt" "oracle.client_dir"
expect_eq a-locked-by-direct-parent "$(lockline pl-a.txt oracle.client_dir | grep -c 'client')" "1"
expect_eq a-parent-itself-not-locked "$(lockline pl-a.txt oracle.client_mode)" ""
A=$(lockline pl-a.txt oracle.client_dir)
# 부모 조건을 채움 → 사유 줄 없음
v1_home en; v1_set "ui.prefs_advanced=on" "oracle.driver=oci" "oracle.client_mode=manual"
run pl-b
expect "b-card-present" "$V1_OUT/pl-b.txt" "oracle.client_dir"
expect_eq b-unlocked-has-no-line "$(lockline pl-b.txt oracle.client_dir)" ""
# 부모는 채웠지만 조상(드라이버)이 막음 → 조상의 라벨(직접 부모 때와 다른 글)
v1_home en; v1_set "ui.prefs_advanced=on" "oracle.driver=thin" "oracle.client_mode=manual"
run pl-c
C=$(lockline pl-c.txt oracle.client_dir)
expect_eq c-locked-by-ancestor "$([ -n "$C" ] && [ "$C" != "$A" ] && echo differs)" "differs"
expect_eq c-parent-locked-too "$(lockline pl-c.txt oracle.client_mode | grep -c 'by=')" "1"
v1_done
