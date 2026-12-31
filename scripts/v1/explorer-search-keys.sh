#!/usr/bin/env bash
# V1 explorer-search-keys — 탐색기 검색 상자의 남은 키 · 토글 동작(T-209 남은 확인 C~F · 01-01). SQLite 격리 접속 하나 · 실서버 없음.
#   ① 스키마를 펼친 채(종류 폴더는 접힘 · 기본 `explorer.filter_expand=off`) ↓ · Enter = 일치를 품은 첫 행 = **스키마**(부모가 먼저라 폴더가 아니다 — 지금 동작의 기록).
#   ② 접힌 상태의 Shift+Enter = 일치를 품은 첫 행(보이는 일치가 없으므로 `select_next_hit(false)` 실패 → `select_hit_holder`) · 펼치지 않음.
#   ③ 이력: Enter 만 써도 이력에 남는다 · 빈 상자의 ↑ → Enter = 이력 글 적용 · 글이 있는 상자의 ↑ = 그 글을 품은 이력만 → Enter 적용 · 이력이 없는 홈의 빈 상자 ↓ = 트리로(첫 행).
#   ④ 대소문자(Aa) · 낱말(ab) 토글: 글을 넣은 뒤 눌러도 거르기가 바뀌고 · 이어 친 글자가 상자에 들어가고 · ↓ 가 그 일치로 간다(888d7a2e).
#   `ui.key:` · `ui.click:` = 앱 안 사건(OS 입력 아님). 단추 좌표는 탐색기 폭 기본(260) · 창 1400×900 · 배율 1 기준(Aa 185/86 · ab 207/86 · (.*) 229/86).
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/sk-*.txt "$V1_OUT"/sk[a-z0-9]*.std*
C="@connected:"
sel() { head -1 "$V1_OUT/sk-$1.txt" 2>/dev/null | tr -d '\r\n'; }
leaf() { sel "$1" | sed 's#.* / ##'; }
objs() { tr -d '\r' < "$V1_OUT/sk-$1.txt" 2>/dev/null | awk -F'|' '$2 == "object" { printf "%s ", $3 }' | sed 's/ $//'; }
kinds() { tr -d '\r' < "$V1_OUT/sk-$1.txt" 2>/dev/null | awk -F'|' '{ c[$2]++ } END { printf "schema=%d folder=%d object=%d", c["schema"], c["folder"], c["object"] }'; }
EXIT() { echo "${C}@after:$1:file.exit,${C}@after:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
BOX="${C}@after:2500:view.explorer,${C}@after:2800:view.explorer"   # 탐색기 포커스(두 번 = 켜진 채 포커스만) → 뒤의 edit.find 가 객체 필터 상자로 간다

# ── ①② 접힌 상태(filter_expand 기본 off)
v1_home en
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE alpha_one (a TEXT);\nCREATE TABLE beta_one (a TEXT);\nCREATE VIEW gamma_view AS SELECT 1 x;\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
#   ① 스키마 펼침 + 폴더 접힘: ↓ 와 Enter.
for k in down enter; do
  v1_gui skc$k "${C}@after:1800:explorer.expand:main,$BOX,${C}@after:3100:edit.find,${C}@after:3500:explorer.filter:one,${C}@after:5300:explorer.dump:$W/sk-c$k-rows.txt,${C}@after:5600:ui.key:$k,${C}@after:5900:explorer.selpath:$W/sk-c$k-1.txt,${C}@after:6000:explorer.dump:$W/sk-c$k-rows1.txt,$(EXIT 6400)" 40 lite1
  expect_not open-schema-$k-no-panic "$V1_OUT/skc$k.stderr" "panicked"
  expect_eq open-schema-folded-folders-before-$k "$(kinds c$k-rows)" "schema=1 folder=$(tr -d '\r' < "$V1_OUT/sk-c$k-rows.txt" 2>/dev/null | awk -F'|' '$2 == "folder"' | wc -l | tr -d ' ') object=0"
  expect_eq open-schema-$k-picks-the-schema-not-the-folder "$(sel c$k-1)" "1.sqlite / main"
  expect_eq open-schema-$k-does-not-unfold "$(kinds c$k-rows1 | sed 's/.* //')" "object=0"
done
echo "INFO $V1_NAME ① 스키마 펼침 뒤 보이는 행 = $(kinds cdown-rows) · 폴더 = $(tr -d '\r' < "$V1_OUT/sk-cdown-rows.txt" 2>/dev/null | awk -F'|' '$2 == "folder" { printf "%s; ", $3 }')"
#   ② 전부 접힘: Shift+Enter 둘.
v1_gui skd "$BOX,${C}@after:3100:edit.find,${C}@after:3500:explorer.filter:one,${C}@after:5300:explorer.dump:$W/sk-d-rows.txt,${C}@after:5600:ui.key:shift+enter,${C}@after:5900:explorer.selpath:$W/sk-d-1.txt,${C}@after:6100:ui.key:shift+enter,${C}@after:6400:explorer.selpath:$W/sk-d-2.txt,${C}@after:6500:explorer.dump:$W/sk-d-rows1.txt,$(EXIT 6900)" 40 lite1
expect_not folded-shift-enter-no-panic "$V1_OUT/skd.stderr" "panicked"
expect_eq folded-shift-enter-picks-the-hit-holder "$(sel d-1)/$(sel d-2)" "1.sqlite / main/1.sqlite / main"
expect_eq folded-shift-enter-does-not-unfold "$(kinds d-rows1 | sed 's/.* //')" "object=0"

# ── ③ 이력(filter_expand=on = 일치 객체가 보이는 행)
v1_home en
v1_set "explorer.filter_expand=on"
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE alpha_one (a TEXT);\nCREATE TABLE alpha_two (a TEXT);\nCREATE TABLE beta_one (a TEXT);\nCREATE VIEW alpha_view AS SELECT 1 x;\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
#   이력이 없는 홈: 빈 상자의 ↓ = 열 목록이 없으므로 트리로.
v1_gui ske0 "$BOX,${C}@after:3100:edit.find,${C}@after:3600:ui.key:down,${C}@after:4000:explorer.selpath:$W/sk-e0-1.txt,$(EXIT 4400)" 40 lite1
expect_not empty-history-no-panic "$V1_OUT/ske0.stderr" "panicked"
expect_eq empty-box-down-without-history-goes-to-the-tree "$([ -n "$(sel e0-1)" ] && echo tree)" "tree"
#   Enter(다음 일치로)만 쓰고 끝내도 검색어가 이력에 남는다(214adc1f · 종전 = ↓ 로 떠날 때만 남아 홈에 search-history.json 이 안 생겼다).
v1_gui sken "$BOX,${C}@after:3100:edit.find,${C}@after:3500:explorer.filter:one,${C}@after:5300:ui.key:enter,${C}@after:5600:explorer.selpath:$W/sk-en-1.txt,$(EXIT 6000)" 40 lite1
expect_eq enter-picks-the-match-and-saves-history "$(leaf en-1)|$(grep -c '"one"' "$V1_HOME/search-history.json" 2>/dev/null)" "alpha_one|1"
#   이력 심기: "one" 을 넣고 ↓(상자를 떠남 = 이력에 남는다).
v1_gui skes "$BOX,${C}@after:3100:edit.find,${C}@after:3500:explorer.filter:one,${C}@after:5300:ui.key:down,${C}@after:5600:explorer.selpath:$W/sk-es-1.txt,$(EXIT 6000)" 40 lite1
expect_eq history-seed-down-picks-the-match-and-saves "$(leaf es-1)|$(grep -c '"one"' "$V1_HOME/search-history.json" 2>/dev/null)" "alpha_one|1"
#   빈 상자를 누르면(글 영역 클릭 = 앱 안 포인터) 이력 목록이 열린다 → ↓ → Enter = 적용.
v1_scale >/dev/null; BOXPT=$(v1_xy 110 86)
v1_gui skec "$BOX,${C}@after:3100:edit.find,${C}@after:3600:ui.click:$BOXPT,${C}@after:4000:ui.key:down,${C}@after:4400:ui.key:enter,${C}@after:5800:explorer.dump:$W/sk-ec-rows.txt,$(EXIT 6200)" 40 lite1
expect_not box-click-no-panic "$V1_OUT/skec.stderr" "panicked"
expect_eq box-click-opens-history-and-down-enter-applies-it "$(objs ec-rows)" "alpha_one beta_one"
#   빈 상자의 ↑ → Enter = 이력 글이 적용된다(선택은 아직 상자 = 트리 선택 없음).
v1_gui skeu "$BOX,${C}@after:3100:edit.find,${C}@after:3600:ui.key:up,${C}@after:4000:explorer.selpath:$W/sk-eu-1.txt,${C}@after:4200:ui.key:enter,${C}@after:5600:explorer.dump:$W/sk-eu-rows.txt,$(EXIT 6000)" 40 lite1
expect_not empty-box-up-no-panic "$V1_OUT/skeu.stderr" "panicked"
expect_eq empty-box-up-opens-history-and-enter-applies-it "$(leaf eu-1)|$(objs eu-rows)" "|alpha_one beta_one"
#   글 "e"(alpha_one · beta_one · alpha_view 일치)가 있는 상자의 ↑ = "e" 를 품은 이력("one") → Enter 로 적용 = alpha_view 가 빠진다.
v1_gui sket "$BOX,${C}@after:3100:edit.find,${C}@after:3500:ui.key:char:e,${C}@after:5000:explorer.dump:$W/sk-et-rows0.txt,${C}@after:5200:ui.key:up,${C}@after:5600:ui.key:enter,${C}@after:6600:explorer.selpath:$W/sk-et-1.txt,${C}@after:7000:explorer.dump:$W/sk-et-rows.txt,$(EXIT 7400)" 40 lite1
expect_not text-box-up-no-panic "$V1_OUT/sket.stderr" "panicked"
expect_eq text-box-up-offers-matching-history-and-enter-applies-it "$(objs et-rows0)|$(objs et-rows)" "alpha_one beta_one alpha_view|alpha_one beta_one"
expect_eq history-enter-with-another-text-only-changes-the-text "$(leaf et-1)" ""
#   이력 목록이 열린 채 **지금 글과 같은 항목**의 Enter = 목록을 닫고 다음 일치로(cc8d9d3f · 종전 = 닫기만 해서 선택이 없었다) · Enter 한 번 더 = 그다음 일치.
v1_gui skeh "$BOX,${C}@after:3100:edit.find,${C}@after:3500:explorer.filter:one,${C}@after:5300:ui.key:up,${C}@after:5600:explorer.selpath:$W/sk-eh-0.txt,${C}@after:5800:ui.key:enter,${C}@after:6200:explorer.selpath:$W/sk-eh-1.txt,${C}@after:6400:ui.key:enter,${C}@after:6800:explorer.selpath:$W/sk-eh-2.txt,$(EXIT 7200)" 40 lite1
expect_not history-same-text-enter-no-panic "$V1_OUT/skeh.stderr" "panicked"
expect_eq history-open-same-text-enter-goes-to-the-next-match "$(leaf eh-0)|$(leaf eh-1)|$(leaf eh-2)" "|alpha_one|beta_one"

# ── ③-2 상자를 Enter · ↓ 없이 떠남(편집기를 누름 = 앱 안 포인터): 검색어가 이력에 오르고 상자 포커스가 풀린다(516b948d · 종전 = 탐색기가 포커스를 잃어도
#   상자는 포커스를 쥔 채라 이력에 안 남았다). 돌아온 뒤(`view.explorer` 둘 = 탐색기 포커스)의 키는 상자가 아니라 트리로 간다(↓ = 행 선택 · 거르기는 그대로).
v1_home en
v1_set "explorer.filter_expand=on"
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE alpha_one (a TEXT);\nCREATE TABLE beta_one (a TEXT);\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
v1_scale >/dev/null; EDPT=$(v1_xy 700 250)
TYPE="${C}@after:3100:edit.find,${C}@after:3400:ui.key:char:b,${C}@after:3550:ui.key:char:e,${C}@after:3700:ui.key:char:t"
hist() { tr -d '\r\n ' < "$V1_HOME/search-history.json" 2>/dev/null | grep -o '"filter.explorer":\[[^]]*\]' | sed 's/^[^:]*://'; }
v1_gui skl0 "$BOX,$TYPE,${C}@after:5200:explorer.dump:$W/sk-l0-rows.txt,$(EXIT 5600)" 40 lite1
expect_eq typed-text-without-leaving-saves-no-history "$(objs l0-rows)|$(hist)" "beta_one|"
v1_gui skl1 "$BOX,$TYPE,${C}@after:5200:ui.click:$EDPT,${C}@after:5600:focus.dump:$W/sk-l1-f.txt,${C}@after:5800:view.explorer,${C}@after:6100:view.explorer,${C}@after:6400:ui.key:down,${C}@after:6700:explorer.selpath:$W/sk-l1-1.txt,${C}@after:6900:ui.key:char:z,${C}@after:7600:explorer.dump:$W/sk-l1-rows.txt,$(EXIT 8000)" 40 lite1
expect_not leave-by-click-no-panic "$V1_OUT/skl1.stderr" "panicked"
expect_eq leaving-by-click-saves-history "$(head -1 "$V1_OUT/sk-l1-f.txt" 2>/dev/null | tr -d '\r')|$(hist)" 'focus=Editor|["bet"]'
expect_eq back-in-the-explorer-keys-go-to-the-tree "$([ -n "$(sel l1-1)" ] && echo row)|$(objs l1-rows)" "row|beta_one"
echo "INFO $V1_NAME ③-2 돌아온 뒤 ↓ 의 선택 = $(sel l1-1)"
# ── ④ 대소문자 · 낱말 토글(filter_expand=on)
v1_home en
v1_set "explorer.filter_expand=on"
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE Alpha_One (a TEXT);\nCREATE TABLE Alpha_two (a TEXT);\nCREATE TABLE alpha_Twin (a TEXT);\nCREATE TABLE one (a TEXT);\nCREATE TABLE oneness (a TEXT);\nCREATE TABLE "big one" (a TEXT);\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
v1_scale; CASEBTN=$(v1_xy 185 86); WORDBTN=$(v1_xy 207 86)
# tg <태그> <단추 좌표> <검색어> <이어 칠 글자…> — 검색어 → rowsA → 단추 → rowsB → 글자 → rowsC → ↓ → 선택.
tg() { local tag=$1 btn=$2 q=$3 t=4700 k="" ch; shift 3
  for ch in "$@"; do k="$k,${C}@after:$t:ui.key:char:$ch"; t=$((t + 150)); done
  v1_gui sk$tag "$BOX,${C}@after:3100:edit.find,${C}@after:3300:explorer.filter:$q,${C}@after:3900:explorer.dump:$W/sk-$tag-rowsA.txt,${C}@after:4000:ui.click:$btn,${C}@after:4500:explorer.dump:$W/sk-$tag-rowsB.txt$k,${C}@after:6300:explorer.dump:$W/sk-$tag-rowsC.txt,${C}@after:6500:ui.key:down,${C}@after:6800:explorer.selpath:$W/sk-$tag-1.txt,$(EXIT 7200)" 40 lite1
  expect_not toggle-$tag-no-panic "$V1_OUT/sk$tag.stderr" "panicked"; }
srt() { objs "$1" | tr ' ' '\n' | sort | tr '\n' ' ' | sed 's/ $//'; }   # "big one" 은 두 토막으로 보인다(big · one)
tg cs "$CASEBTN" "Alpha" _ t
expect_eq case-off-matches-any-case "$(srt cs-rowsA)" "Alpha_One Alpha_two alpha_Twin"
expect_eq case-toggle-after-text-narrows "$(srt cs-rowsB)" "Alpha_One Alpha_two"
expect_eq case-toggle-typing-goes-to-the-box "$(srt cs-rowsC)" "Alpha_two"
expect_eq case-toggle-down-picks-the-match "$(leaf cs-1)" "Alpha_two"
tg wd "$WORDBTN" "on" e
echo "INFO $V1_NAME ④ 낱말 토글: 앞 = [$(srt wd-rowsA)] · 토글 뒤(on) = [$(srt wd-rowsB)] · e 를 친 뒤(one) = [$(srt wd-rowsC)] · ↓ = $(leaf wd-1)"
expect_eq word-off-matches-substring "$([ "$(objs wd-rowsA | wc -w | tr -d ' ')" -ge 4 ] && echo many)" "many"
expect_eq word-toggle-after-text-narrows-to-none "$(objs wd-rowsB)" ""
expect_eq word-toggle-typing-goes-to-the-box-and-skips-oneness "$(objs wd-rowsC | tr ' ' '\n' | grep -c '^oneness$')/$(objs wd-rowsC | tr ' ' '\n' | grep -c '^one$')" "0/2"
expect_eq word-toggle-down-picks-a-match "$([ -n "$(leaf wd-1)" ] && echo picked)" "picked"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/sk-*.txt
v1_done
