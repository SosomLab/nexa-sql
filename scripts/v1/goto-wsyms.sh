#!/usr/bin/env bash
# V1 goto-wsyms — Go to Anything `#` = 열린 SQL 탭들의 심볼(T-286). 헤드리스 · 격리 홈 · 입력 주입 0.
#   a `#`만 = 열린 두 탭의 심볼이 탭 제목 · 줄과 함께 나온다(활성 탭이 아닌 탭의 것도)
#   b `#이름`으로 거른 뒤 고르면 = 그 탭이 활성이 된다
#   c 맞는 심볼이 없으면 = 범위 안내(열린 탭만)
#   d SQL이 아닌 탭(.txt)의 글은 심볼로 나오지 않는다
#   e `@` = 현재 파일의 심볼(그 모드에 들어갈 때 채워진다 · T-559 b)
#   임시 폴더 = OS 임시 `nsql-v1ws-*`(끝나면 삭제).
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_set "project.autosave=off"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1ws-XXXX")
printf 'CREATE OR REPLACE PROCEDURE proc_alpha IS\nBEGIN\n  NULL;\nEND proc_alpha;\n/\n' > "$WK/one.sql"
printf -- '-- second file\n\nCREATE OR REPLACE FUNCTION func_beta RETURN NUMBER IS\nBEGIN\n  RETURN 1;\nEND func_beta;\n/\nCREATE TABLE tab_gamma (id NUMBER);\n' > "$WK/two.sql"
printf 'CREATE PROCEDURE not_sql_here IS\n' > "$WK/note.txt"
O=$(v1_m "$V1_OUT")
v1_gui ws "@after:2000:view.goto_anything,@after:2300:palette.query:#,@after:2700:palette.dump:$O/ws-a.txt,@after:2900:palette.query:#proc_alpha,@after:3300:palette.dump:$O/ws-b.txt,@after:3500:palette.pick:0,@after:3900:tabs.dump:$O/ws-b2.txt,\
@after:4200:view.goto_anything,@after:4500:palette.query:#zz_nothing,@after:4900:palette.dump:$O/ws-c.txt,@after:5100:palette.query:#not_sql,@after:5500:palette.dump:$O/ws-d.txt,@after:5700:palette.query:@,@after:6100:palette.dump:$O/ws-e.txt,@after:6300:palette.query:@proc,@after:6700:palette.dump:$O/ws-e2.txt,@after:7000:file.exit" 25 "$(v1_m "$WK/one.sql")" "$(v1_m "$WK/two.sql")" "$(v1_m "$WK/note.txt")"
rm -rf "$WK"
expect "a-mode" "$V1_OUT/ws-a.txt" "mode=goto query=#"
expect "a-other-tab-proc" "$V1_OUT/ws-a.txt" "proc_alpha  -  "
expect "a-other-tab-title-line" "$V1_OUT/ws-a.txt" "one.sql:1"
expect "a-func-with-line" "$V1_OUT/ws-a.txt" "two.sql:3"
expect "a-table" "$V1_OUT/ws-a.txt" "tab_gamma  -  "
expect "b-filtered" "$V1_OUT/ws-b.txt" "wsym:"
expect_not "b-filtered-out" "$V1_OUT/ws-b.txt" "func_beta"
expect "b2-picked-tab-active" "$V1_OUT/ws-b2.txt" "*one.sql"
expect "c-hint" "$V1_OUT/ws-c.txt" "hint=No matching symbol in the open SQL tabs"
expect "c-no-rows" "$V1_OUT/ws-c.txt" "rows=0"
expect "d-non-sql-not-listed" "$V1_OUT/ws-d.txt" "rows=0"
# e: `@` = 현재 파일(활성 탭 = one.sql)의 심볼 — 그 모드에 들어갈 때 채워진다(T-559 b 지연 로딩).
expect "e-current-file-symbols" "$V1_OUT/ws-e.txt" "sym:"
expect "e-current-file-proc" "$V1_OUT/ws-e.txt" "proc_alpha"
expect_not "e-other-tab-not-listed" "$V1_OUT/ws-e.txt" "func_beta"
expect "e2-filtered" "$V1_OUT/ws-e2.txt" "proc_alpha"
expect_not "no-panic" "$V1_OUT/ws.stderr" "panicked"
v1_done
