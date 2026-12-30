#!/usr/bin/env bash
# V1 ext-decorations — 확장 장식(T-166 ② · docs/131 · 12-06): 예제 확장 Highlight TODO(개발 폴더로 읽음 · 설치 없음)가 얹은 층을 판정한다.
#   실서버 0 · 격리 홈 · 키·마우스 주입 0 · 판정 = `editor.deco.dump:` 글(층 열쇠 | 모양 | 색 | 범위).
#   a 파일을 열면(문서 전환 사건) 층 둘 = TODO 채움(warn) · FIXME/XXX 물결(danger) · 층 열쇠 = `<확장 id>:<key>`
#   b 맨 앞에 글을 넣으면 범위가 그만큼 밀린다(확장을 다시 부르기 전 · 편집 사건 디바운스를 길게 잡아 확인)
#   c 편집 사건 뒤 = 새로 넣은 TODO까지 다시 계산된다
#   d 명령 "Clear" = 층 0 · 명령 "Refresh" = 다시 생긴다
#   e 설정 `extensions.decoration_max` = 범위 수 상한(앞에서부터만) + 로그 한 줄
#   f 설정 `extensions.decorations=off` = 층 0(요청을 받지 않는다)
#   g 확장을 끄면(`extensions.disabled`) 층 0
#   m 100만 글자 초과 문서 = 보이는 범위의 글만 뜨므로 장식이 된다(창 스냅샷)
#   h · i 큰 문서의 연료 소진 안내 · 상한 설정(`extensions.view_chars=0` = 전체 훑기)   j 큰 문서 = 보이는 범위만(기본 설정)   k 문턱 미만 = 전체
. "$(dirname "$0")/../lib/v1.sh"
WASM="$V1_ROOT/extensions/highlight-todo/highlight_todo.wasm"
[ -f "$WASM" ] || { echo "SKIP $V1_NAME 예제 확장이 빌드되지 않음(scripts/ext-build.sh highlight-todo)"; exit 0; }
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/xd-*
W=$(v1_m "$V1_OUT")
DEV="$V1_OUT/xd-dev"; rm -rf "$DEV"; mkdir -p "$DEV"; cp "$WASM" "$DEV/"
printf -- '-- TODO first\nselect 1; -- FIXME later TODOS\n-- XXX and TODO\n' > "$V1_OUT/xd-doc.sql"
printf 'TODO new\n' > "$V1_OUT/xd-ins.txt"
home() { # $1.. = 추가 설정 줄
  v1_home en
  v1_set "extensions.enabled=on" "extensions.dev_dir=$(v1_m "$DEV")" "$@"
}
# ── a · b · c · d: 디바운스를 2초로(편집 직후 = 앱이 옮긴 범위 · 2초 뒤 = 확장이 다시 계산한 범위).
home "extensions.event_debounce_ms=2000"
v1_gui xd-1 "@after:1500:open:$W/xd-doc.sql,@after:3000:editor.deco.dump:$W/xd-a.txt,\
@after:3200:editor.caret:0,@after:3400:editor.paste:$W/xd-ins.txt,@after:3700:editor.deco.dump:$W/xd-b.txt,\
@after:6500:editor.deco.dump:$W/xd-c.txt,\
@after:6700:ext.highlight_todo.clear,@after:7000:editor.deco.dump:$W/xd-d1.txt,\
@after:7200:ext.highlight_todo.refresh,@after:7500:editor.deco.dump:$W/xd-d2.txt,@after:7600:editor.deco.bench:3:$W/xd-bench.txt,@after:7640:editor.deco.seed:3,@after:7670:editor.deco.dump:$W/xd-seed.txt,@after:7700:log.dump:$W/xd-log1.txt,\
@after:8000:file.exit,@after:8500:toolbar.pick:project.exit_skip" 30
expect "a-two-layers" "$V1_OUT/xd-a.txt" "layers=2 spans=4"
expect "a-todo-fill" "$V1_OUT/xd-a.txt" "highlight-todo:todo|Fill|warn|3-7,56-60"
expect "a-fixme-squiggly" "$V1_OUT/xd-a.txt" "highlight-todo:fixme|Squiggly|danger|27-32,48-51"
expect "b-shifted-by-insert" "$V1_OUT/xd-b.txt" "highlight-todo:todo|Fill|warn|12-16,65-69"
expect "b-fixme-shifted" "$V1_OUT/xd-b.txt" "highlight-todo:fixme|Squiggly|danger|36-41,57-60"
expect "c-recomputed-after-edit-event" "$V1_OUT/xd-c.txt" "highlight-todo:todo|Fill|warn|0-4,12-16,65-69"
expect "d1-cleared" "$V1_OUT/xd-d1.txt" "layers=0 spans=0"
expect "d2-refreshed" "$V1_OUT/xd-d2.txt" "layers=2 spans=5"
expect "d3-bench-line" "$V1_OUT/xd-bench.txt" "spans=5 n=3 min_us="
expect "d4-seed-layer" "$V1_OUT/xd-seed.txt" "bench:seed|Fill|warn|0-2,3-5,6-8"
expect_not "1-no-refusal" "$V1_OUT/xd-log1.txt" "request refused"
expect_not "1-no-panic" "$V1_OUT/xd-1.stderr" "panicked"
# ── e: 상한 2 = 층마다 앞에서부터, 확장 전체 합이 2를 넘지 않는다.
home "extensions.decoration_max=2"
v1_gui xd-2 "@after:1500:open:$W/xd-doc.sql,@after:3000:editor.deco.dump:$W/xd-e.txt,@after:3200:log.dump:$W/xd-log2.txt,\
@after:3500:file.exit,@after:4000:toolbar.pick:project.exit_skip" 25
expect "e-capped" "$V1_OUT/xd-e.txt" "layers=1 spans=2"
expect "e-cap-logged" "$V1_OUT/xd-log2.txt" "extensions.decoration_max = 2"
# ── f: 장식 설정 끔.
home "extensions.decorations=off"
v1_gui xd-3 "@after:1500:open:$W/xd-doc.sql,@after:3000:ext.highlight_todo.refresh,@after:3300:editor.deco.dump:$W/xd-f.txt,\
@after:3600:file.exit,@after:4100:toolbar.pick:project.exit_skip" 25
expect "f-setting-off" "$V1_OUT/xd-f.txt" "layers=0 spans=0"
# ── g: 확장 끔.
home "extensions.disabled=highlight-todo"
v1_gui xd-4 "@after:1500:open:$W/xd-doc.sql,@after:3000:editor.deco.dump:$W/xd-g.txt,\
@after:3300:file.exit,@after:3800:toolbar.pick:project.exit_skip" 25
expect "g-extension-off" "$V1_OUT/xd-g.txt" "layers=0 spans=0"
expect_not "4-no-panic" "$V1_OUT/xd-4.stderr" "panicked"
# ── h(T-587): 큰 문서(5,000줄)에서 사건 처리기가 연료를 다 쓰면 — 조용히 사라지지 않고 상태줄에 한 번 알린다 · 그 문서에는 사건을
#   더 보내지 않는다(로그의 소진 줄 = 1 · 편집 사건 뒤에도 늘지 않음) · 차단기에 세지 않는다("disabled after" 없음).
awk 'BEGIN{for(i=0;i<5000;i++) printf "select col_a, col_b from some_table where x = %d; -- TODO big\n", i}' > "$V1_OUT/xd-big.sql"
home "extensions.event_debounce_ms=200" "extensions.view_chars=0"   # 보이는 범위 주기를 꺼 전체 훑기 = 종전 기대 그대로(12-31)
v1_gui xd-5 "@after:1500:open:$W/xd-big.sql,@after:3500:status.dump:$W/xd-h-status.txt,@after:3700:editor.deco.dump:$W/xd-h.txt,\
@after:3900:editor.caret:0,@after:4100:editor.paste:$W/xd-ins.txt,@after:5200:editor.caret:3,@after:5400:editor.paste:$W/xd-ins.txt,\
@after:6500:log.dump:$W/xd-log5.txt,@after:6800:file.exit,@after:7300:toolbar.pick:project.exit_skip" 30
expect "h-status-notice" "$V1_OUT/xd-h-status.txt" "[highlight-todo] Skipped in this document"
expect "h-no-layers" "$V1_OUT/xd-h.txt" "layers=0 spans=0"
expect_eq "h-fuel-line-once" "$(grep -c 'fuel consumed' "$V1_OUT/xd-log5.txt" 2>/dev/null)" "1"
expect_not "h-breaker-not-tripped" "$V1_OUT/xd-log5.txt" "disabled after"
expect_not "5-no-panic" "$V1_OUT/xd-5.stderr" "panicked"
# ── i(T-587 · D-611 ④): 상한을 올리면(설정 `extensions.event_fuel` 10배 = 시간 상한도 500 ms) 같은 5,000줄 문서에서 장식이 산다.
home "extensions.event_debounce_ms=200" "extensions.event_fuel=200000000" "extensions.view_chars=0"
v1_gui xd-6 "@after:1500:open:$W/xd-big.sql,@after:4500:status.dump:$W/xd-i-status.txt,@after:4700:editor.deco.dump:$W/xd-i.txt,\
@after:4900:log.dump:$W/xd-log6.txt,@after:5200:file.exit,@after:5700:toolbar.pick:project.exit_skip" 30
expect "i-layers-alive" "$V1_OUT/xd-i.txt" "highlight-todo:todo|Fill|warn|"
expect_not "i-no-skip-notice" "$V1_OUT/xd-i-status.txt" "Skipped in this document"
expect_not "i-no-fuel-line" "$V1_OUT/xd-log6.txt" "fuel consumed"
expect_not "i-no-time-limit" "$V1_OUT/xd-log6.txt" "time limit"
expect_not "6-no-panic" "$V1_OUT/xd-6.stderr" "panicked"
# ── j(T-587 첫 조각 · 12-31): 기본 설정(`extensions.view_chars` 30000 · 12-31 실측으로 100000 에서 내림)에서 같은 5,000줄 문서 = 확장이 **보이는 범위**만 훑는다.
#   소진 안내 0 · 장식 범위 > 0 이고 전부 문서 앞쪽(보이는 범위 ± 여유 50줄) · 캐럿을 아래로 옮겨 스크롤하면 장식이 새 범위로(`view` 사건) ·
#   편집 뒤 · 탭 왕복 뒤 · 명령 Refresh 뒤에도 그 근처 범위만 · 문서를 연 직후(그리기 전 빈 범위)에도 곧 채워진다.
dn() { grep -a 'highlight-todo:todo|' "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | cut -d'|' -f4 | tr ',' '\n' | grep -c -- '-'; }          # todo 층 범위 수
dmin() { grep -a 'highlight-todo:todo|' "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | cut -d'|' -f4 | tr ',' '\n' | cut -d- -f1 | sort -n | head -1; }
dmax() { grep -a 'highlight-todo:todo|' "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | cut -d'|' -f4 | tr ',' '\n' | cut -d- -f2 | sort -n | tail -1; }
near() { # $1 = 판정 이름 · $2 = 덤프 · $3 = 범위 하한 · $4 = 범위 상한 — 범위 수 1..400 이고 전부 [하한, 상한] 안
  local n lo hi; n=$(dn "$2"); lo=$(dmin "$2"); hi=$(dmax "$2")
  if [ "${n:-0}" -ge 1 ] && [ "$n" -le 400 ] && [ "${lo:-0}" -ge "$3" ] && [ "${hi:-0}" -le "$4" ]; then v1_pass "$1"; else v1_failmsg "$1" "범위 수 ${n:-0} · 처음 ${lo:--} · 끝 ${hi:--}(기대 = 1~400개 · $3~$4 안)"; fi; }
BIG=$(wc -c < "$V1_OUT/xd-big.sql" | tr -d ' ')
home "extensions.event_debounce_ms=200"
v1_gui xd-7 "@after:1500:open:$W/xd-big.sql,@after:1560:editor.deco.dump:$W/xd-j0.txt,@after:3500:editor.deco.dump:$W/xd-j1.txt,@after:3600:status.dump:$W/xd-j-status.txt,\
@after:3800:editor.caret:200000,@after:5500:editor.deco.dump:$W/xd-j2.txt,\
@after:5700:editor.paste:$W/xd-ins.txt,@after:7200:editor.deco.dump:$W/xd-j3.txt,\
@after:7400:open:$W/xd-doc.sql,@after:8400:tab.prev,@after:9800:editor.deco.dump:$W/xd-j4.txt,\
@after:10000:ext.highlight_todo.refresh,@after:10500:editor.deco.dump:$W/xd-j5.txt,@after:10600:status.dump:$W/xd-j-status2.txt,@after:10700:log.dump:$W/xd-log7.txt,\
@after:11000:file.exit,@after:11500:toolbar.pick:project.exit_skip" 35
expect_eq "j-document-over-threshold(글자 수 ≥ 30000)" "$([ "$BIG" -ge 30000 ] && echo yes)" "yes"
near "j1-only-near-the-top(보이는 범위)" xd-j1.txt 0 40000
expect_not "j-no-skip-notice" "$V1_OUT/xd-j-status.txt" "Skipped in this document"
near "j2-follows-scroll(view 사건)" xd-j2.txt 150000 250000
near "j3-kept-after-edit" xd-j3.txt 150000 250000
near "j4-kept-after-tab-round-trip" xd-j4.txt 150000 250000
near "j5-refresh-command-visible-part-only" xd-j5.txt 150000 250000
expect_not "j-no-skip-notice-at-end" "$V1_OUT/xd-j-status2.txt" "Skipped in this document"
expect_not "j-no-fuel-line" "$V1_OUT/xd-log7.txt" "fuel consumed"
expect_not "j-no-time-limit" "$V1_OUT/xd-log7.txt" "time limit"
expect_not "j-breaker-not-tripped" "$V1_OUT/xd-log7.txt" "disabled after"
expect_not "7-no-panic" "$V1_OUT/xd-7.stderr" "panicked"
echo "INFO $V1_NAME j 문서 $BIG 글자 · 범위 수/처음/끝 = 연 직후 $(dn xd-j0.txt)/$(dmin xd-j0.txt)/$(dmax xd-j0.txt) · 2 s 뒤 $(dn xd-j1.txt)/$(dmin xd-j1.txt)/$(dmax xd-j1.txt) · 스크롤 뒤 $(dn xd-j2.txt)/$(dmin xd-j2.txt)/$(dmax xd-j2.txt) · 편집 뒤 $(dn xd-j3.txt)/$(dmin xd-j3.txt)/$(dmax xd-j3.txt) · 탭 왕복 뒤 $(dn xd-j4.txt)/$(dmin xd-j4.txt)/$(dmax xd-j4.txt) · Refresh 뒤 $(dn xd-j5.txt)/$(dmin xd-j5.txt)/$(dmax xd-j5.txt)"
# ── k: 400줄(약 2.5만 글자 · 문턱 미만) = 종전대로 문서 전체(범위 400).
awk 'BEGIN{for(i=0;i<400;i++) printf "select col_a, col_b from some_table where x = %d; -- TODO big\n", i}' > "$V1_OUT/xd-mid.sql"
MID=$(wc -c < "$V1_OUT/xd-mid.sql" | tr -d ' ')
home "extensions.event_debounce_ms=200"
v1_gui xd-8 "@after:1500:open:$W/xd-mid.sql,@after:3500:editor.deco.dump:$W/xd-k.txt,@after:3700:log.dump:$W/xd-log8.txt,@after:4000:file.exit,@after:4500:toolbar.pick:project.exit_skip" 25
expect_eq "k-below-threshold-whole-document(글자 수 < 30000 · 범위 수)" "$([ "$MID" -lt 30000 ] && echo yes)/$(dn xd-k.txt)" "yes/400"
expect_not "k-no-fuel-line" "$V1_OUT/xd-log8.txt" "fuel consumed"
expect_not "8-no-panic" "$V1_OUT/xd-8.stderr" "panicked"
# ── k2: 문턱과 연료 소진 사이의 틈(12-31 실측 = 같은 줄 모양에서 5만~6.3만 글자 사이에 전체 훑기가 소진)이 없다 —
#   800줄(약 5만 글자) · 1,000줄(약 6.3만 글자) 둘 다 문턱 이상이라 보이는 범위만 · 소진 0.
for n in 800 1000; do
  awk -v n=$n 'BEGIN{for(i=0;i<n;i++) printf "select col_a, col_b from some_table where x = %d; -- TODO big\n", i}' > "$V1_OUT/xd-gap.sql"
  home "extensions.event_debounce_ms=200"
  v1_gui xd-9 "@after:1500:open:$W/xd-gap.sql,@after:3500:editor.deco.dump:$W/xd-k2.txt,@after:3600:log.dump:$W/xd-log9.txt,@after:3800:file.exit,@after:4300:toolbar.pick:project.exit_skip" 25
  near "k2-$n-lines-visible-part-only" xd-k2.txt 0 40000
  expect_not "k2-$n-no-fuel-line" "$V1_OUT/xd-log9.txt" "fuel consumed"
done
expect_not "9-no-panic" "$V1_OUT/xd-9.stderr" "panicked"
# ── m(T-587 둘째 조각 · 12-31): 100만 글자(2^20)를 넘는 문서 — `view` 를 구독한 확장에는 사건 때 보이는 범위의 글만 뜨므로(창 스냅샷) 장식이 된다.
#   20,000줄(약 127만 글자) = 연 뒤 장식 > 0 · 문서 앞쪽만 · 뒤쪽으로 옮기면 새 범위 · 편집 뒤 유지 · 소진 0. 명령 Refresh 는 전체 스냅샷 길(2^20 초과 = 범위 밖)이라 관찰만 적는다.
awk 'BEGIN{for(i=0;i<20000;i++) printf "select col_a, col_b from some_table where x = %d; -- TODO big\n", i}' > "$V1_OUT/xd-huge.sql"
HUGE=$(wc -c < "$V1_OUT/xd-huge.sql" | tr -d ' ')
home "extensions.event_debounce_ms=200"
v1_gui xd-10 "@after:1500:open:$W/xd-huge.sql,@after:4500:editor.deco.dump:$W/xd-m1.txt,@after:4600:status.dump:$W/xd-m-status.txt,\
@after:4800:editor.caret:1000000,@after:7000:editor.deco.dump:$W/xd-m2.txt,\
@after:7200:editor.paste:$W/xd-ins.txt,@after:9000:editor.deco.dump:$W/xd-m3.txt,@after:9100:log.dump:$W/xd-log10.txt,\
@after:9300:ext.highlight_todo.refresh,@after:10300:editor.deco.dump:$W/xd-m4.txt,@after:10400:status.dump:$W/xd-m-status2.txt,@after:10500:log.dump:$W/xd-log10b.txt,\
@after:10800:file.exit,@after:11300:toolbar.pick:project.exit_skip" 40
expect_eq "m-document-over-one-million-chars" "$([ "$HUGE" -gt 1048576 ] && echo yes)" "yes"
near "m1-decorated-near-the-top" xd-m1.txt 0 40000
expect_not "m-no-skip-notice" "$V1_OUT/xd-m-status.txt" "Skipped in this document"
near "m2-follows-scroll" xd-m2.txt 950000 1050000
near "m3-kept-after-edit" xd-m3.txt 950000 1050000
expect_not "m-no-fuel-line(명령 전)" "$V1_OUT/xd-log10.txt" "fuel consumed"
expect_not "m-breaker-not-tripped(명령 전)" "$V1_OUT/xd-log10.txt" "disabled after"
expect_not "10-no-panic" "$V1_OUT/xd-10.stderr" "panicked"
echo "INFO $V1_NAME m 문서 $HUGE 글자 · 범위 수/처음/끝 = 연 뒤 $(dn xd-m1.txt)/$(dmin xd-m1.txt)/$(dmax xd-m1.txt) · 옮긴 뒤 $(dn xd-m2.txt)/$(dmin xd-m2.txt)/$(dmax xd-m2.txt) · 편집 뒤 $(dn xd-m3.txt)/$(dmin xd-m3.txt)/$(dmax xd-m3.txt)"
echo "INFO $V1_NAME m 명령 Refresh 뒤(관찰) = 범위 $(dn xd-m4.txt)/$(dmin xd-m4.txt)/$(dmax xd-m4.txt) · 상태줄 '$(head -1 "$V1_OUT/xd-m-status2.txt" 2>/dev/null | tr -d '\r' | cut -c1-110)' · 로그 소진 줄 $(grep -c 'fuel consumed' "$V1_OUT/xd-log10b.txt" 2>/dev/null) · 차단기 줄 $(grep -c 'disabled after' "$V1_OUT/xd-log10b.txt" 2>/dev/null) · 확장 줄 = $(grep -a -i 'highlight\|nx_ext\|too large\|refus' "$V1_OUT/xd-log10b.txt" 2>/dev/null | grep -v 'extension loaded' | tr -d '\r' | tail -2 | cut -c1-140 | tr '\n' ';')"
# ── n: `view` 를 구독하지 않는 확장(예제 uppercase-selection = caret · edit · doc)은 큰 문서에서도 종전대로 사건을 받는다.
UP="$V1_ROOT/extensions/uppercase-selection/uppercase_selection.wasm"
if [ -f "$UP" ]; then
  cp "$UP" "$DEV/"
  home "extensions.event_debounce_ms=200"
  v1_gui xd-11 "@after:1500:open:$W/xd-big.sql,@after:3500:editor.caret:0,@after:3700:editor.paste:$W/xd-ins.txt,@after:5500:editor.deco.dump:$W/xd-n.txt,@after:5600:log.dump:$W/xd-log11.txt,@after:5900:file.exit,@after:6400:toolbar.pick:project.exit_skip" 30
  expect "n-non-view-extension-gets-doc-event" "$V1_OUT/xd-log11.txt" "doc event: "
  expect "n-non-view-extension-gets-edit-event" "$V1_OUT/xd-log11.txt" "edit event: doc "
  near "n-view-extension-still-decorates" xd-n.txt 0 40000
  expect_not "n-breaker-not-tripped" "$V1_OUT/xd-log11.txt" "disabled after"
  expect_not "11-no-panic" "$V1_OUT/xd-11.stderr" "panicked"
  rm -f "$DEV/uppercase_selection.wasm"
else
  echo "SKIP $V1_NAME n 예제 uppercase-selection 이 빌드되지 않음"
fi
rm -rf "$DEV"
v1_done
