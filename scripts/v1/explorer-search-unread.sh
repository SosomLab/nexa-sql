#!/usr/bin/env bash
# V1 explorer-search-unread — 펼치지 않은 폴더의 객체가 검색으로 올라온다(T-219 · docs/84 · 28 §7-5 · 84 §10 의 수동 덤프 절차를 장면으로 · 12-29).
#   SQLite 접속 둘(lite1 = dept_one · emp · loc + 뷰 v_dept · lite2 = dept_two · other) · 아무 폴더도 펼치지 않은 채 "dept" 검색.
#   판정 = `explorer.dump`(첫 칸의 보이는 줄) · `explorer.header`(서버 헤더) · `explorer.stat`(칸별 진단):
#   ① 검색 전 = 스키마 줄만(폴더 0 · 객체 0) · 인덱스는 미리 차 있다(l1_done=1) ② 검색 뒤 = Tables (1/3) · Views (1/1) 이 다 읽힌 채(Loaded) 올라오고
#   일치 객체 줄이 보인다 · 미일치 객체는 없다 ③ 헤더 일치 수 = 서버별(2 · 1) · 접힘 0 ④ 검색어를 지우면 필터가 펼친 폴더는 다시 접힌다(스키마 줄만 · 폴더는 읽힌 채).
#   하지 않는 것: 부분 폴더 `n/?` 의 순간(SQLite 는 완성이 즉시 = 단위 시험 `index_materializes_hits_into_unloaded_folders_and_completes` 가 본다) ·
#   접힌 서버를 건너뛰는 ↑↓(키를 넣는 기동 명령이 없다).
#   ⑤ T-209 구멍 수정(12-29): 검색을 보낸 바로 그 순간(답이 오기 전)의 헤더에 접힘 0 · 오프라인 칸(explorer.keep_offline=on · 접속 해제 · 폴더는 한 번도
#   펼치지 않음)에서도 안 읽은 객체가 일치로 · 일치 상한(explorer.index_hits_max)을 채우면 헤더에 "matches capped"(기본 상한에서는 없다).
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/su-*.txt
v1_home en
v1_set explorer.filter_expand=on explorer.keep_offline=on
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/a.sqlite" -d sqlite --no-prompt >/dev/null
v1_cli conn add lite2 "sqlite:$(v1_m "$V1_HOME")/b.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE dept_one (a TEXT);\nCREATE TABLE emp (a TEXT);\nCREATE TABLE loc (a TEXT);\nCREATE VIEW v_dept AS SELECT a FROM dept_one;\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
printf 'CREATE TABLE dept_two (a TEXT);\nCREATE TABLE other (a TEXT);\n' | "$V1_NSQL" run -c lite2 --no-prompt - >/dev/null 2>&1
C="@connected:"
v1_gui su "${C}@after:1500:connect:lite2,${C}@after:4000:explorer.dump:$W/su-d0.txt,${C}@after:4000:explorer.stat:$W/su-s0.txt,${C}@after:4200:explorer.filter:dept,${C}@after:4200:explorer.header:$W/su-himm.txt,${C}@after:6500:explorer.header:$W/su-h1.txt,${C}@after:6500:explorer.dump:$W/su-d1.txt,${C}@after:6500:explorer.stat:$W/su-s1.txt,${C}@after:6800:explorer.filter:,${C}@after:7800:explorer.dump:$W/su-d2.txt,${C}@after:7800:explorer.header:$W/su-h2.txt,${C}@after:8200:file.exit,${C}@after:8700:toolbar.pick:project.exit_skip" 40 lite1
expect_not no-panic "$V1_OUT/su.stderr" "panicked"
n() { grep -c -- "$2" "$V1_OUT/$1" 2>/dev/null; }
expect_eq before-nothing-expanded "$(n su-d0.txt '|schema|main|')/$(n su-d0.txt '|folder|')/$(n su-d0.txt '|object|')" "1/0/0"
expect_eq before-index-ready-on-both "$(n su-s0.txt 'l1_done=1 .* filter=false')" "2"
expect_eq after-tables-partial-count-and-loaded "$(n su-d1.txt '|folder|Tables (1/3)|.*|Loaded|')" "1"
expect_eq after-views-count-and-loaded "$(n su-d1.txt '|folder|Views (1/1)|.*|Loaded|')" "1"
expect_eq after-matching-objects-shown "$(n su-d1.txt '|object|dept_one|')/$(n su-d1.txt '|object|v_dept|')" "1/1"
expect_eq after-no-unmatched-objects "$(n su-d1.txt '|object|emp|')/$(n su-d1.txt '|object|loc|')" "0/0"
expect_eq after-schema-suffix "$(n su-d1.txt '|schema|main|.*2 matches')" "1"
expect_eq header-counts-per-server "$(n su-h1.txt '^a\.sqlite|.*· 2 matches$')/$(n su-h1.txt '^b\.sqlite|.*· 1 matches$')/$(n su-h1.txt 'folded')" "1/1/0"
expect_eq search-finished "$(n su-s1.txt 'hits=[12] busy=false')" "2"
expect_eq clear-collapses-filter-opened-folders "$(n su-d2.txt '|schema|main|')/$(n su-d2.txt '|object|')/$(n su-h2.txt 'matches')" "1/0/0"
# 구멍 3: 검색을 보낸 바로 그 순간(답이 오기 전)의 0 은 확정이 아니다 → 접히면 안 된다.
expect_eq not-folded-before-hits-arrive "$(n su-himm.txt 'folded')" "0"
expect_eq default-limit-not-capped "$(n su-h1.txt 'capped')" "0"
# 구멍 2: 인덱스가 찬 뒤 접속을 끊은 칸(오프라인 · 폴더는 한 번도 펼치지 않음)에서도 이름을 찾는다. 구멍 5: 그 뒤 상한을 2 로 줄이고 다시 검색 = 잘림 안내.
v1_gui so "${C}@after:1500:connect:lite2,${C}@after:6000:explorer.stat:$W/su-o0.txt,${C}@after:6200:conn.disconnect,${C}@after:7500:explorer.stat:$W/su-o1.txt,${C}@after:7700:explorer.filter:dept,${C}@after:10000:explorer.header:$W/su-oh.txt,${C}@after:10200:explorer.filter:,${C}@after:10400:config.set:explorer.index_hits_max=2,${C}@after:10800:explorer.filter:dept,${C}@after:13000:explorer.header:$W/su-cap.txt,${C}@after:13000:explorer.stat:$W/su-caps.txt,${C}@after:13500:file.exit,${C}@after:14000:toolbar.pick:project.exit_skip" 45 lite1
expect_not no-panic-offline "$V1_OUT/so.stderr" "panicked"
expect_eq offline-setup-one-pane-offline-with-index "$(n su-o0.txt 'l1_done=1 .* offline=false')/$(n su-o1.txt 'offline=true')" "2/1"
expect_eq offline-pane-finds-unread-object "$(n su-oh.txt '^b\.sqlite|.*· 1 matches')/$(n su-oh.txt 'folded')" "1/0"
expect_eq hit-limit-shows-capped "$(n su-cap.txt '^a\.sqlite|.*matches capped')/$(n su-caps.txt 'hits_capped=1')" "1/1"
v1_done
