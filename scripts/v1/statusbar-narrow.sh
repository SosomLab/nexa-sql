#!/usr/bin/env bash
# V1 statusbar-narrow — 주 창 최소 크기 + 좁은 창의 상태줄(T-590 · D-611 ⑧ · 12-29).
#   실서버 0 · 격리 홈 · 키·마우스 주입 0 · 판정 = `statusbar.dump:`의 배치 줄(`#win_w` · `#win_h` · `#need_w` · `#dropped` · `#overlap` · `#left`).
#   a 기억된 창 크기가 최소보다 작으면 최소 크기(기본 720×400)로 연다
#   b 넓은 창 = 칸을 빼지 않고 긴 안내를 끝까지 그린다
#   c 폭 800 = 칸은 그대로 · 긴 안내는 끝을 "…"로 줄인다(종전 = 중간에서 잘림)
#   d 최소 폭을 낮추고 폭 420 = 왼쪽 칸부터 빠지고 칩 자리를 침범하는 칸이 없다(종전 = 창 왼쪽 밖까지 그려 겹침)
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/sn-*
W=$(v1_m "$V1_OUT")
LONG=$(printf 'w%.0s' $(seq 1 60))           # 상태줄에 남는 긴 글 = "win.tab: unknown window www…"(60자)
run() { # $1 = 태그 · $2.. = 설정 줄
  local tag=$1; shift
  v1_home en; v1_set "$@"
  v1_gui "sn-$tag" "@after:1500:win.tab:$LONG,@after:1800:statusbar.dump:$W/sn-$tag.txt,@after:2500:file.exit,@after:3000:toolbar.pick:project.exit_skip" 20
  expect_not "$tag-no-panic" "$V1_OUT/sn-$tag.stderr" "panicked"
}
val() { grep -F "#$2	" "$V1_OUT/sn-$1.txt" 2>/dev/null | cut -f2; }
# ── a: 기억된 크기 500×300 → 기본 최소 720×400.
run a "window.main_size=500,300"
expect_eq "a-min-width" "$(val a win_w)" "720"
expect_eq "a-min-height" "$(val a win_h)" "400"
# ── b: 1600 = 전부.
run b "window.main_size=1600,600"
expect_eq "b-none-dropped" "$(val b dropped)" "0"
expect "b-left-full" "$V1_OUT/sn-b.txt" "#left	win.tab: unknown window $LONG"
# ── c: 800 = 칸은 그대로 · 안내는 말줄임.
run c "window.main_size=800,600"
expect_eq "c-none-dropped" "$(val c dropped)" "0"
expect_eq "c-no-overlap" "$(val c overlap)" "0"
case "$(val c left)" in "win.tab: unknown"*"…") v1_pass "c-left-ellipsized";; *) v1_failmsg "c-left-ellipsized" "'$(val c left)'";; esac
# ── d: 최소 폭 320 · 폭 420 = 칸이 빠지고 겹침 0.
run d "window.min_width=320" "window.main_size=420,600"
expect_eq "d-width-kept" "$(val d win_w)" "420"
expect_eq "d-no-overlap" "$(val d overlap)" "0"
[ "$(val d dropped)" -ge 1 ] 2>/dev/null && v1_pass "d-some-dropped" || v1_failmsg "d-some-dropped" "dropped='$(val d dropped)' need='$(val d need_w)'"
[ "$(val d need_w)" -gt 420 ] 2>/dev/null && v1_pass "d-need-wider-than-window" || v1_failmsg "d-need-wider-than-window" "need='$(val d need_w)'"
v1_done
