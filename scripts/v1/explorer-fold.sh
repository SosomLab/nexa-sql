#!/usr/bin/env bash
# V1 explorer-fold — 검색 중 일치 0 인 서버는 헤더 줄만 남는다(T-209 "일치 없는 서버 헤더 접기" · docs/28 §7-4 · 12-29).
#   SQLite 접속 둘(lite1 = alpha_one · lite2 = alpha_two) · 판정 = `explorer.header` 덤프의 줄 끝 `|folded`(접힌 그룹만).
#   ① "one" = lite2 만 접힘 ② "alpha" = 둘 다 일치 → 접힘 0 ③ 검색어 지움 → 접힘 0(원상)
#   ④ 범위 "보이는 서버만" + 없는 글 = 필터가 걸린 서버 하나만 접힘(범위 밖 서버는 트리 그대로) ⑤ 캡처: 접힌 판이 펼친 판보다 행이 적다.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/ef-*.txt "$V1_OUT"/ef[kbl]*
v1_home en
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/a.sqlite" -d sqlite --no-prompt >/dev/null
v1_cli conn add lite2 "sqlite:$(v1_m "$V1_HOME")/b.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE alpha_one (a TEXT);\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
printf 'CREATE TABLE alpha_two (a TEXT);\n' | "$V1_NSQL" run -c lite2 --no-prompt - >/dev/null 2>&1
C="@connected:"
v1_gui ef "${C}@after:1500:connect:lite2,${C}@after:4000:explorer.filter:one,${C}@after:6000:explorer.header:$W/ef-one.txt,${C}@after:6200:explorer.dump:$W/ef-one-rows.txt,${C}@after:6500:explorer.filter:alpha,${C}@after:8500:explorer.header:$W/ef-alpha.txt,${C}@after:8700:explorer.filter:,${C}@after:9700:explorer.header:$W/ef-clear.txt,${C}@after:9900:config.set:explorer.filter_scope=shown,${C}@after:10300:explorer.filter:zzzz,${C}@after:12300:explorer.header:$W/ef-shown.txt,${C}@after:12500:config.set:explorer.filter_scope=all,${C}@after:13000:file.exit,${C}@after:13500:toolbar.pick:project.exit_skip" 45 lite1
expect_not no-panic "$V1_OUT/ef.stderr" "panicked"
n() { grep -c "$2" "$V1_OUT/$1" 2>/dev/null; }
expect_eq one-two-headers "$(wc -l < "$V1_OUT/ef-one.txt" 2>/dev/null | tr -d ' ')" "2"
expect_eq one-folds-only-the-server-without-match "$(n ef-one.txt '· 0 matches|folded$')/$(n ef-one.txt '|folded$')/$(n ef-one.txt '· 1 matches$')" "1/1/1"
expect_eq alpha-both-match-none-folded "$(n ef-alpha.txt '· 1 matches$')/$(n ef-alpha.txt 'folded')" "2/0"
expect_eq clear-unfolds "$(wc -l < "$V1_OUT/ef-clear.txt" 2>/dev/null | tr -d ' ')/$(n ef-clear.txt 'folded')/$(n ef-clear.txt 'matches')" "2/0/0"
expect_eq shown-scope-folds-only-the-filtered-server "$(n ef-shown.txt '· 0 matches|folded$')/$(n ef-shown.txt '|folded$')" "1/1"
# ── ⑥ 접힌 서버를 건너뛰는 ↑↓(12-30 · `ui.key:` = 앱 안 route · OS 입력 아님): 접속 셋(lite1 alpha_one · lite2 alpha_two · lite3 beta_one) · "one" = 가운데 lite2 만 접힘.
#   맨 위(1.sqlite 헤더)에서 ↓ 넷 = 1/main → 3.sqlite(칸 0 → 2 · 칸 1 을 밟지 않음) → 3/main → 끝에서 멈춤 · ↑ 넷 = 거꾸로 · 어느 순간에도 shown=1 없음 · 선택 행은 늘 화면 안.
v1_home en
for k in 1 2 3; do v1_cli conn add lite$k "sqlite:$(v1_m "$V1_HOME")/$k.sqlite" -d sqlite --no-prompt >/dev/null; done
printf 'CREATE TABLE alpha_one (a TEXT);\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
printf 'CREATE TABLE alpha_two (a TEXT);\n' | "$V1_NSQL" run -c lite2 --no-prompt - >/dev/null 2>&1
printf 'CREATE TABLE beta_one (a TEXT);\n' | "$V1_NSQL" run -c lite3 --no-prompt - >/dev/null 2>&1
t=9000; K=""
sp() { K="$K,${C}@after:$t:explorer.selpath:$W/ef-$1.txt"; t=$((t + 250)); }
key() { K="$K,${C}@after:$t:ui.key:$1"; t=$((t + 300)); }
for k in 1 2 3 4 5 6; do key up; done; sp k0
for k in 1 2 3 4; do key down; sp kd$k; done
for k in 1 2 3 4; do key up; sp ku$k; done
v1_gui efk "${C}@after:1500:connect:lite2,${C}@after:3500:connect:lite3,${C}@after:6000:view.explorer,${C}@after:6300:view.explorer,${C}@after:6600:explorer.filter:one,${C}@after:8600:explorer.header:$W/ef-k-h.txt$K,${C}@after:$t:file.exit,${C}@after:$((t + 500)):toolbar.pick:project.exit_skip" 60 lite1
sel() { local f="$V1_OUT/ef-$1.txt"; echo "$(head -1 "$f" 2>/dev/null | tr -d '\r')|$(sed -n 3p "$f" 2>/dev/null | cut -d' ' -f1)"; }
expect_not keys-no-panic "$V1_OUT/efk.stderr" "panicked"
expect_eq keys-middle-server-folded "$(sed -n 2p "$V1_OUT/ef-k-h.txt" 2>/dev/null | tr -d '\r')/$(n ef-k-h.txt '|folded$')" "2.sqlite|1 connections · 0 matches|folded/1"
expect_eq keys-start-at-top "$(sel k0)" "1.sqlite|shown=0"
expect_eq keys-down-1 "$(sel kd1)" "1.sqlite / main|shown=0"
expect_eq keys-down-2-skips-folded "$(sel kd2)" "3.sqlite|shown=2"
expect_eq keys-down-3 "$(sel kd3)" "3.sqlite / main|shown=2"
expect_eq keys-down-4-stays-at-end "$(sel kd4)" "3.sqlite / main|shown=2"
expect_eq keys-up-1 "$(sel ku1)" "3.sqlite|shown=2"
expect_eq keys-up-2-skips-folded "$(sel ku2)" "1.sqlite / main|shown=0"
expect_eq keys-up-3 "$(sel ku3)" "1.sqlite|shown=0"
expect_eq keys-up-4-stays-at-top "$(sel ku4)" "1.sqlite|shown=0"
expect_eq keys-never-in-folded-pane "$(cat "$V1_OUT"/ef-k[0du]*.txt 2>/dev/null | grep -c '^shown=1 ')" "0"
expect_eq keys-selection-always-visible "$(cat "$V1_OUT"/ef-k[0du]*.txt 2>/dev/null | grep -c '^visible=false')" "0"
# ── ⑦ 인덱스 읽기 실패 헤더(구멍 4 · 12-30): SQLite 가 아닌 글로 채운 파일 = 접속 · 루트는 되고 인덱스만 실패 → 검색 중 헤더 `· index failed 1` · stat `index_failed=1` · `index_err=main:…` · 멀쩡한 서버는 0.
v1_home en
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/a.sqlite" -d sqlite --no-prompt >/dev/null
v1_cli conn add bad "sqlite:$(v1_m "$V1_HOME")/bad.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE alpha_one (a TEXT);\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
printf 'this is not a sqlite database file, just some text to make it long enough ............................................................\n' > "$V1_HOME/bad.sqlite"
v1_gui efb "${C}@after:1500:connect:bad,${C}@after:4700:explorer.filter:alpha,${C}@after:7000:explorer.header:$W/ef-b-h.txt,${C}@after:7200:explorer.stat:$W/ef-b-stat.txt,${C}@after:7600:file.exit,${C}@after:8100:toolbar.pick:project.exit_skip" 40 lite1
expect_not index-failed-no-panic "$V1_OUT/efb.stderr" "panicked"
expect_eq index-failed-header "$(tr -d '\r' < "$V1_OUT/ef-b-h.txt" 2>/dev/null | grep '^bad\.sqlite|')" "bad.sqlite|1 connections · 0 matches · index failed 1|folded"
expect_eq index-failed-good-server-clean "$(tr -d '\r' < "$V1_OUT/ef-b-h.txt" 2>/dev/null | grep '^a\.sqlite|')" "a.sqlite|1 connections · 1 matches"
expect_eq index-failed-stat "$(grep -c ' index_failed=1 index_err=main:' "$V1_OUT/ef-b-stat.txt" 2>/dev/null)/$(grep -c ' index_failed=0 index_err=-' "$V1_OUT/ef-b-stat.txt" 2>/dev/null)" "1/1"
# ── ⑧ 검색 상자에서 ↓ 로 떠날 때(FilterEvent::LeaveDown) 보이는 칸이 접혀 있음: lite2 칸이 보이는 채 상자(`edit.find` = 탐색기 포커스일 때 객체 필터)에 one 입력 → lite2 접힘 → ↓.
#   종전(12-30 관찰) = 접힌 서버의 헤더 줄이 골라짐 → 12-31 T-209: 펼쳐진 칸으로 옮겨 감(아래 판정).
v1_home en
for k in 1 2; do v1_cli conn add lite$k "sqlite:$(v1_m "$V1_HOME")/$k.sqlite" -d sqlite --no-prompt >/dev/null; done
printf 'CREATE TABLE alpha_one (a TEXT);\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
printf 'CREATE TABLE alpha_two (a TEXT);\n' | "$V1_NSQL" run -c lite2 --no-prompt - >/dev/null 2>&1
v1_gui efl "${C}@after:1500:connect:lite2,${C}@after:4000:view.explorer,${C}@after:4300:view.explorer,${C}@after:4600:edit.find,${C}@after:4900:ui.key:char:o,${C}@after:5100:ui.key:char:n,${C}@after:5300:ui.key:char:e,${C}@after:7300:explorer.header:$W/ef-l-h.txt,${C}@after:7400:explorer.selpath:$W/ef-l0.txt,${C}@after:7600:ui.key:down,${C}@after:7900:explorer.selpath:$W/ef-l1.txt,${C}@after:7950:explorer.dump:$W/ef-l-rows.txt,${C}@after:8000:ui.key:down,${C}@after:8200:explorer.selpath:$W/ef-l2.txt,${C}@after:8300:ui.key:down,${C}@after:8500:explorer.selpath:$W/ef-l3.txt,${C}@after:8700:file.exit,${C}@after:9200:toolbar.pick:project.exit_skip" 40 lite1
expect_not leave-down-no-panic "$V1_OUT/efl.stderr" "panicked"
expect_eq leave-down-typed-filter-folds-shown-pane "$(tr -d '\r' < "$V1_OUT/ef-l-h.txt" 2>/dev/null | grep -c '^2\.sqlite|.*|folded$')" "1"
expect_eq leave-down-selection-visible "$(sed -n 2p "$V1_OUT/ef-l1.txt" 2>/dev/null | tr -d '\r')" "visible=true"
sel() { head -1 "$V1_OUT/$1" 2>/dev/null | tr -d '\r\n'; }; shown() { sed -n 3p "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | cut -d' ' -f1; }
#   T-209(12-31): 접힌 칸에서 ↓ = 가장 가까운 펼쳐진 칸(아래 먼저 · 없으면 위)으로 옮긴 뒤 · 다음 ↓ 는 그 칸 안에서(접힌 칸으로 돌아가지 않음).
#   사용자 12-31 결정 ①: 일치가 접힌 폴더 안(기본 `explorer.filter_expand=off`)이면 ↓ · Enter = **일치를 품은 첫 행**(스키마 `main` · 펼치지 않음 = 객체 행 0) —
#   종전 = 칸의 첫 행(서버 루트). 일치가 0 이면 종전대로 첫 행(⑨ 의 zzz).
expect_eq leave-down-moves-to-open-pane-and-picks-the-hit-holder "$(sel ef-l1.txt)|$(shown ef-l1.txt)" "1.sqlite / main|shown=0"
expect_eq leave-down-hit-holder-stays-folded "$(tr -d '\r' < "$V1_OUT/ef-l-rows.txt" 2>/dev/null | awk -F'|' '$2 == "object"' | wc -l | tr -d ' ')/$(tr -d '\r' < "$V1_OUT/ef-l-rows.txt" 2>/dev/null | grep -c '|schema|main|')" "0/1"
v1_gui efo "${C}@after:1500:connect:lite2,${C}@after:4000:view.explorer,${C}@after:4300:view.explorer,${C}@after:4600:edit.find,${C}@after:4900:ui.key:char:o,${C}@after:5100:ui.key:char:n,${C}@after:5300:ui.key:char:e,${C}@after:7600:ui.key:enter,${C}@after:7900:explorer.selpath:$W/ef-o1.txt,${C}@after:7950:explorer.dump:$W/ef-o-rows.txt,${C}@after:8200:file.exit,${C}@after:8700:toolbar.pick:project.exit_skip" 40 lite1
expect_not enter-hit-holder-no-panic "$V1_OUT/efo.stderr" "panicked"
expect_eq enter-picks-a-hit-holder-and-stays-folded "$(sel ef-o1.txt | sed 's#^[12]\.sqlite / ##')|$(tr -d '\r' < "$V1_OUT/ef-o-rows.txt" 2>/dev/null | awk -F'|' '$2 == "object"' | wc -l | tr -d ' ')" "main|0"
expect_eq leave-down-next-down-stays-in-that-pane "$(sel ef-l2.txt)|$(shown ef-l2.txt)" "1.sqlite / main|shown=0"   # 스키마가 접힌 채라 그 아래 행이 없다
expect_eq leave-down-third-down-still-in-that-pane "$(shown ef-l3.txt)/$(sed -n 2p "$V1_OUT/ef-l3.txt" 2>/dev/null | tr -d '\r')" "shown=0/visible=true"
# ── ⑨ 대조: 접힌 칸이 없을 때("alpha" = 둘 다 일치) · 전부 접혔을 때("zzz" = 일치 0)의 ↓ — 선택만 찍고 화면 안인지 본다.
K() { local t=$1 o="" c; shift; for c in "$@"; do o="$o,${C}@after:$t:ui.key:char:$c"; t=$((t + 200)); done; echo "${o#,}"; }
v1_gui efm "${C}@after:1500:connect:lite2,${C}@after:4000:view.explorer,${C}@after:4300:view.explorer,${C}@after:4600:edit.find,$(K 4900 a l p h a),${C}@after:7900:explorer.header:$W/ef-m-h.txt,${C}@after:8100:ui.key:down,${C}@after:8400:explorer.selpath:$W/ef-m1.txt,${C}@after:8800:file.exit,${C}@after:9300:toolbar.pick:project.exit_skip" 40 lite1
v1_gui efn "${C}@after:1500:connect:lite2,${C}@after:4000:view.explorer,${C}@after:4300:view.explorer,${C}@after:4600:edit.find,$(K 4900 z z z),${C}@after:7500:explorer.header:$W/ef-n-h.txt,${C}@after:7700:ui.key:down,${C}@after:8000:explorer.selpath:$W/ef-n1.txt,${C}@after:8400:file.exit,${C}@after:8900:toolbar.pick:project.exit_skip" 40 lite1
expect_not leave-down-nofold-no-panic "$V1_OUT/efm.stderr" "panicked"; expect_not leave-down-allfold-no-panic "$V1_OUT/efn.stderr" "panicked"
expect_eq leave-down-nofold-keeps-shown-pane "$(sel ef-m1.txt)|$(shown ef-m1.txt)|$(grep -c '|folded' "$V1_OUT/ef-m-h.txt" 2>/dev/null)" "2.sqlite / main|shown=1|0"
expect_eq leave-down-allfold-keeps-shown-pane "$(sel ef-n1.txt)|$(shown ef-n1.txt)|$(grep -c '|folded' "$V1_OUT/ef-n-h.txt" 2>/dev/null)|$(sed -n 2p "$V1_OUT/ef-n1.txt" 2>/dev/null | tr -d '\r')" "2.sqlite|shown=1|2|visible=true"
# ── ⑩ 다음 일치로 가기(상자의 ↓ · Enter = `select_next_hit`)가 거르기와 같은 판정을 쓴다(T-209 · 12-31): `explorer.filter_expand=on`(일치 객체가 보이는 행).
#   종전 = 라벨에 낱말이 들어 있는지만 다시 봄(낱말 여럿이면 OR) → 정규식 · 구조 질의 · 낱말 둘(AND) · 한글 자모에서는 일치 행이 보여도 첫 일치를 못 찾거나 다른 행으로 감.
#   표 alpha_one · alpha_two · beta_one · 가나다_표 · 뷰 alpha_view. 정규식 스위치 = 상자 안 `(.*)` 단추를 앱 안 포인터(`ui.click`)로 누름.
v1_home en
v1_set "explorer.filter_expand=on"
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE alpha_one (a TEXT);\nCREATE TABLE alpha_two (a TEXT);\nCREATE TABLE beta_one (a TEXT);\nCREATE TABLE "가나다_표" (a TEXT);\nCREATE VIEW alpha_view AS SELECT 1 x;\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
v1_scale; RXBTN=$(v1_xy 229 86)   # 배율 안내 줄이 좌표에 섞이지 않게 먼저 잰다
# nh <태그> <검색어> <키…> — 상자 포커스 → 검색어 → 키마다 선택 경로를 찍는다(ef-<태그>-<n>.txt) · 첫 키 직전 행 덤프(ef-<태그>-rows.txt).
nh() { local tag=$1 q=$2 pre=${NH_PRE:-} mid=${NH_MID:-} t=5600 k="" i=1 key; shift 2
  for key in "$@"; do k="$k,${C}@after:$t:ui.key:$key,${C}@after:$((t + 250)):explorer.selpath:$W/ef-$tag-$i.txt"; t=$((t + 500)); i=$((i + 1)); done
  rm -f "$V1_OUT"/ef-$tag-*.txt
  v1_gui ef$tag "${C}@after:2500:view.explorer,${C}@after:2800:view.explorer$pre,${C}@after:3100:edit.find,${C}@after:3500:explorer.filter:$q$mid,${C}@after:5300:explorer.header:$W/ef-$tag-h.txt,${C}@after:5400:explorer.dump:$W/ef-$tag-rows.txt$k,${C}@after:$t:file.exit,${C}@after:$((t + 500)):toolbar.pick:project.exit_skip" 40 lite1
  expect_not next-hit-$tag-no-panic "$V1_OUT/ef$tag.stderr" "panicked"; }
leaf() { head -1 "$V1_OUT/ef-$1.txt" 2>/dev/null | tr -d '\r\n' | sed 's#.* / ##'; }
objs() { tr -d '\r' < "$V1_OUT/ef-$1-rows.txt" 2>/dev/null | awk -F'|' '$2 == "object" { printf "%s ", $3 }' | sed 's/ $//'; }
nh w "one" down
expect_eq next-hit-word-rows "$(objs w)" "alpha_one beta_one"
expect_eq next-hit-word-down-picks-first-match "$(leaf w-1)" "alpha_one"
nh e "one" enter enter enter
expect_eq next-hit-word-enter-cycles "$(leaf e-1)/$(leaf e-2)/$(leaf e-3)" "alpha_one/beta_one/alpha_one"
#   사용자 12-31 결정 ②: 상자에 글이 있으면 ↓ = 트리로(검색 이력에 있는 글이어도 · 종전 = 첫 ↓ 가 이력 목록에 쓰임) · 이력 목록은 빈 상자의 ↓ 로.
nh h "one" down
expect_eq down-with-text-in-history-goes-straight-to-the-match "$(leaf h-1)" "alpha_one"
v1_gui efz "${C}@after:2500:view.explorer,${C}@after:2800:view.explorer,${C}@after:3100:edit.find,${C}@after:3600:ui.key:down,${C}@after:4100:explorer.selpath:$W/ef-z-1.txt,${C}@after:4300:ui.key:enter,${C}@after:5600:explorer.dump:$W/ef-z-rows.txt,${C}@after:6000:file.exit,${C}@after:6500:toolbar.pick:project.exit_skip" 40 lite1
expect_not empty-box-down-no-panic "$V1_OUT/efz.stderr" "panicked"
expect_eq empty-box-down-opens-history-and-enter-applies-it "$(leaf z-1)|$(objs z)" "|alpha_one beta_one"
nh a "alpha two" down
expect_eq next-hit-two-words-and-rows "$(objs a)" "alpha_two"
expect_eq next-hit-two-words-down-picks-the-and-match "$(leaf a-1)" "alpha_two"
nh n "alpha !one" enter enter enter
expect_eq next-hit-structured-not-rows "$(objs n)" "alpha_two alpha_view"
expect_eq next-hit-structured-not-enter-cycles "$(leaf n-1)/$(leaf n-2)/$(leaf n-3)" "alpha_two/alpha_view/alpha_two"
nh t "type:view alpha" down
expect_eq next-hit-structured-type-rows "$(objs t)" "alpha_view"
expect_eq next-hit-structured-type-down "$(leaf t-1)" "alpha_view"
#   한글 자모열(입력 순서) 일치: "간" = ㄱㅏㄴ ⊂ 가나다 — 라벨에 글자 "간" 은 없다.
nh j "간" down
expect_eq next-hit-jamo-rows "$(objs j)" "가나다_표"
expect_eq next-hit-jamo-down "$(leaf j-1)" "가나다_표"
NH_PRE=",${C}@after:2950:ui.click:$RXBTN" nh x "^alpha_t" down
expect_eq next-hit-regex-rows "$(objs x)" "alpha_two"
expect_eq next-hit-regex-down "$(leaf x-1)" "alpha_two"
NH_PRE=",${C}@after:2950:ui.click:$RXBTN" nh y "_(one|view)\$" enter enter enter enter   # Enter = 상자에 머문 채 다음 일치(↓ 는 상자를 떠나므로 한 번만 본다)
expect_eq next-hit-regex-enter-cycles "$(objs y)|$(leaf y-1)/$(leaf y-2)/$(leaf y-3)/$(leaf y-4)" "alpha_one beta_one alpha_view|alpha_one/beta_one/alpha_view/alpha_one"
#   Shift+Enter = 이전 일치(끝에서부터 · 같은 판정 집합): 보통 낱말 · 구조 질의 · 정규식.
nh p "one" shift+enter shift+enter shift+enter
expect_eq next-hit-prev-word-cycles-backward "$(leaf p-1)/$(leaf p-2)/$(leaf p-3)" "beta_one/alpha_one/beta_one"
nh q "alpha !one" shift+enter shift+enter enter
expect_eq next-hit-prev-structured "$(leaf q-1)/$(leaf q-2)/$(leaf q-3)" "alpha_view/alpha_two/alpha_view"
NH_PRE=",${C}@after:2950:ui.click:$RXBTN" nh z "_(one|view)\$" shift+enter shift+enter shift+enter shift+enter
expect_eq next-hit-prev-regex-cycles-backward "$(leaf z-1)/$(leaf z-2)/$(leaf z-3)/$(leaf z-4)" "alpha_view/beta_one/alpha_one/alpha_view"
#   옵션 토글을 **글을 넣은 뒤** 눌러도 상자가 포커스를 지킨다(T-209 · 사용자 12-31 "정규식 단추를 눌러도 검색 입력은 계속"): 종전 = 단추가 포커스를
#   가져가 이어 친 글자가 버려지고 ↓ 가 트리 첫 행으로 감. `NH_MID` = 검색어 뒤 · 덤프 앞에 끼우는 명령(단추 누름 → rows0 덤프 → 글자 둘).
MID=",${C}@after:4000:ui.click:$RXBTN,${C}@after:4500:explorer.dump:$W/ef-%s-rows0.txt"
#   (검색어 `^beta_` = 12-31 낮에는 이력에 없는 글로 골랐다 · 결정 ② 뒤로는 이력에 있어도 같다.)
NH_MID="$(printf "$MID" f),${C}@after:4700:ui.key:char:a,${C}@after:4850:ui.key:char:_" nh f "^bet" down
objs0() { tr -d '\r' < "$V1_OUT/ef-$1-rows0.txt" 2>/dev/null | awk -F'|' '$2 == "object" { printf "%s ", $3 }' | sed 's/ $//'; }
expect_eq toggle-after-text-applies-regex "$(objs0 f)" "beta_one"
expect_eq toggle-after-text-typing-goes-to-the-box "$(objs f)" "beta_one"
expect_eq toggle-after-text-down-picks-the-match "$(leaf f-1)" "beta_one"
NH_MID="$(printf "$MID" g)" nh g "^alpha" enter enter enter enter
expect_eq toggle-after-text-enter-cycles "$(objs0 g)|$(leaf g-1)/$(leaf g-2)/$(leaf g-3)/$(leaf g-4)" "alpha_one alpha_two alpha_view|alpha_one/alpha_two/alpha_view/alpha_one"
#   두 번 누르면 꺼진다(보통 낱말로 돌아옴 = `^alpha` 는 일치 없음) — 그래도 상자는 포커스: 글자를 지우고 다시 쳐 거르기가 바뀐다.
NH_MID="$(printf "$MID" k),${C}@after:4550:ui.click:$RXBTN,${C}@after:4700:ui.key:home,${C}@after:4800:ui.key:delete,${C}@after:4900:ui.key:end,${C}@after:5000:ui.key:char:_,${C}@after:5100:ui.key:char:v" nh k "^alpha" down
expect_eq toggle-twice-off-typing-still-in-the-box "$(objs0 k)|$(objs k)|$(leaf k-1)" "alpha_one alpha_two alpha_view|alpha_view|alpha_view"
echo "INFO $V1_NAME ⑧ ↓ 셋의 선택 = $(sel ef-l0.txt) → $(sel ef-l1.txt) → $(sel ef-l2.txt) → $(sel ef-l3.txt)"
echo "INFO $V1_NAME ⑨ 접힘 없음 ↓ = $(head -2 "$V1_OUT/ef-m1.txt" 2>/dev/null | tr -d '\r' | tr '\n' ' ') · 접힘 수 $(grep -c '|folded' "$V1_OUT/ef-m-h.txt" 2>/dev/null) ‖ 전부 접힘 ↓ = $(head -2 "$V1_OUT/ef-n1.txt" 2>/dev/null | tr -d '\r' | tr '\n' ' ') · 접힘 수 $(grep -c '|folded' "$V1_OUT/ef-n-h.txt" 2>/dev/null)"
v1_done
