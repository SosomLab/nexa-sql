#!/usr/bin/env bash
# V1 ai-stmt-hangul — `;` · 끝 개행 없이 한글로 끝나는 문장에서 AI가 편집기 글을 읽어도 패닉하지 않는다(T-579 · 12-26).
#   종전 = 문장 끝 줄 번호를 `끝 - 1` 바이트로 잘라 세어, 마지막 글자가 한글이면 글자 중간 = 패닉.
#   헤드리스 · 격리 홈 · 접속 없음 · 입력 주입 0 · 임시 폴더만.
#     h1 한 줄 문장     → ok=true · 문장 글 · 줄 범위 1-1
#     h2 두 줄 문장     → ok=true · 줄 범위 1-2(마지막 줄이 한글로 끝남)
. "$(dirname "$0")/../lib/v1.sh"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1sh-XXXX"); W=$(v1_m "$WK"); O=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/sh-*.txt
printf 'SELECT * FROM 사원' > "$WK/one.sql"
printf 'SELECT *\n  FROM 사원' > "$WK/two.sql"
v1_home en
v1_gui sh "open:$W/one.sql,@after:1500:ai.tool:get_editor_text||$O/sh-1.txt,@after:2500:open:$W/two.sql,@after:4000:ai.tool:get_editor_text||$O/sh-2.txt,@after:5500:file.exit" 20
expect "h1-ok" "$V1_OUT/sh-1.txt" "ok=true"
expect "h1-statement" "$V1_OUT/sh-1.txt" "SELECT * FROM 사원"
expect "h1-lines" "$V1_OUT/sh-1.txt" 'lines="1-1"'
expect "h2-ok" "$V1_OUT/sh-2.txt" "ok=true"
expect "h2-lines" "$V1_OUT/sh-2.txt" 'lines="1-2"'
expect_not "no-panic" "$V1_OUT/sh.stderr" "panicked"
rm -rf "${WK:?}"
v1_done
