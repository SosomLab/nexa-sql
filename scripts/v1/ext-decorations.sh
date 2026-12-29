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
home "extensions.event_debounce_ms=200"
v1_gui xd-5 "@after:1500:open:$W/xd-big.sql,@after:3500:status.dump:$W/xd-h-status.txt,@after:3700:editor.deco.dump:$W/xd-h.txt,\
@after:3900:editor.caret:0,@after:4100:editor.paste:$W/xd-ins.txt,@after:5200:editor.caret:3,@after:5400:editor.paste:$W/xd-ins.txt,\
@after:6500:log.dump:$W/xd-log5.txt,@after:6800:file.exit,@after:7300:toolbar.pick:project.exit_skip" 30
expect "h-status-notice" "$V1_OUT/xd-h-status.txt" "[highlight-todo] Skipped in this document"
expect "h-no-layers" "$V1_OUT/xd-h.txt" "layers=0 spans=0"
expect_eq "h-fuel-line-once" "$(grep -c 'fuel consumed' "$V1_OUT/xd-log5.txt" 2>/dev/null)" "1"
expect_not "h-breaker-not-tripped" "$V1_OUT/xd-log5.txt" "disabled after"
expect_not "5-no-panic" "$V1_OUT/xd-5.stderr" "panicked"
# ── i(T-587 · D-611 ④): 상한을 올리면(설정 `extensions.event_fuel` 10배 = 시간 상한도 500 ms) 같은 5,000줄 문서에서 장식이 산다.
home "extensions.event_debounce_ms=200" "extensions.event_fuel=200000000"
v1_gui xd-6 "@after:1500:open:$W/xd-big.sql,@after:4500:status.dump:$W/xd-i-status.txt,@after:4700:editor.deco.dump:$W/xd-i.txt,\
@after:4900:log.dump:$W/xd-log6.txt,@after:5200:file.exit,@after:5700:toolbar.pick:project.exit_skip" 30
expect "i-layers-alive" "$V1_OUT/xd-i.txt" "highlight-todo:todo|Fill|warn|"
expect_not "i-no-skip-notice" "$V1_OUT/xd-i-status.txt" "Skipped in this document"
expect_not "i-no-fuel-line" "$V1_OUT/xd-log6.txt" "fuel consumed"
expect_not "i-no-time-limit" "$V1_OUT/xd-log6.txt" "time limit"
expect_not "6-no-panic" "$V1_OUT/xd-6.stderr" "panicked"
rm -rf "$DEV"
v1_done
