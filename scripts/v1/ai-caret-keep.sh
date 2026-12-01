#!/usr/bin/env bash
# V1 ai-caret-keep — AI 도구의 실행이 사용자의 편집기 캐럿을 옮기지 않는다(T-542 · 12-01).
#   종전: AI의 `run_query`가 오류를 내면 "오류 위치로 캐럿"(editor.error_goto)이 AI 문장의 1줄을 문서 1줄로 읽어 캐럿·스크롤이 맨 위로 갔다.
#   헤드리스 · 격리 홈 · SQLite 프로필(서버 없음) · 입력 주입 0. 도구는 기동 명령 `ai.tool:<이름>|<k=v>|<파일>`.
#   k1 캐럿을 문서 끝(30줄)에 두고 AI가 오류 나는 조회 → 캐럿 = 30줄 그대로
#   k2 이어서 AI가 정상 조회             → 캐럿 = 30줄 그대로
#   k3 대조: 사용자의 전체 실행(run.all)이 3줄에서 오류 → 캐럿 = 3줄(문서에서 온 실행의 오류 이동은 유지)
. "$(dirname "$0")/../lib/v1.sh"
caret() { head -n 1 "$1" 2>/dev/null | tr -d '\r' | sed -n 's/.*|caret=\([0-9]*\):.*/\1/p'; }
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
mkdir -p "$V1_OUT"
W=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/ck-*.txt
{ for i in $(seq 1 29); do printf -- '-- line %s\n' "$i"; done; printf -- '-- line 30'; } > "$V1_OUT/ck-q.sql"
printf 'select 1;\n\nselect nosuch_col from sqlite_master;\n-- tail\n' > "$V1_OUT/ck-u.sql"
C="@connected:"
v1_gui ck "${C}open:$W/ck-q.sql,${C}@after:1500:editor.caret:end,${C}@after:1800:editor.dump:$W/ck-0.txt,${C}@after:2000:ai.tool:run_query|sql=select nosuch_col from sqlite_master|$W/ck-t1.txt,${C}@after:5000:editor.dump:$W/ck-1.txt,${C}@after:5300:ai.tool:run_query|sql=select count(*) as n from sqlite_master|$W/ck-t2.txt,${C}@after:8300:editor.dump:$W/ck-2.txt,${C}@after:8600:file.exit,${C}@after:9100:toolbar.pick:project.exit_skip" 30 lite
v1_gui cku "${C}open:$W/ck-u.sql,${C}@after:1500:editor.caret:end,${C}@after:1800:run.all,${C}@after:5000:editor.dump:$W/ck-3.txt,${C}@after:5300:file.exit,${C}@after:5800:toolbar.pick:project.exit_skip" 30 lite
expect_eq "k0-caret-at-end" "$(caret "$V1_OUT/ck-0.txt")" "30"
expect "k1-tool-ran-and-failed" "$V1_OUT/ck-t1.txt" "ok=false"
expect_eq "k1-caret-kept-after-ai-error" "$(caret "$V1_OUT/ck-1.txt")" "30"
expect "k2-tool-ok" "$V1_OUT/ck-t2.txt" "ok=true"
expect_eq "k2-caret-kept-after-ai-query" "$(caret "$V1_OUT/ck-2.txt")" "30"
expect_eq "k3-user-run-error-still-moves" "$(caret "$V1_OUT/ck-3.txt")" "3"
for t in ck cku; do expect_not "$t-no-panic" "$V1_OUT/$t.stderr" "panicked"; done
v1_done
