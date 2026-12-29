#!/usr/bin/env bash
# V1 explorer-fold — 검색 중 일치 0 인 서버는 헤더 줄만 남는다(T-209 "일치 없는 서버 헤더 접기" · docs/28 §7-4 · 12-29).
#   SQLite 접속 둘(lite1 = alpha_one · lite2 = alpha_two) · 판정 = `explorer.header` 덤프의 줄 끝 `|folded`(접힌 그룹만).
#   ① "one" = lite2 만 접힘 ② "alpha" = 둘 다 일치 → 접힘 0 ③ 검색어 지움 → 접힘 0(원상)
#   ④ 범위 "보이는 서버만" + 없는 글 = 필터가 걸린 서버 하나만 접힘(범위 밖 서버는 트리 그대로) ⑤ 캡처: 접힌 판이 펼친 판보다 행이 적다.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/ef-*.txt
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
v1_done
