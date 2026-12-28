#!/usr/bin/env bash
# V1 worker-timeout — 문장 타임아웃(`db.statement_timeout`)이 도는 문장을 취소하고 워커는 살아남는다(T-246 이동 전후 대조용 · 12-29).
#   헤드리스 · 격리 홈 · SQLite(서버 없음) · 입력 주입 0. 설정 = 1초 · 느린 문장 = 끝없는 재귀 CTE 의 count(*).
#   a 느린 문장 실행 → 1초 뒤 취소 오류가 로그에(결과 행 없음) · b 이어서 다른 파일의 보통 문장 → 1행(워커가 취소 뒤에도 산다)
#   c 대조군 = 타임아웃 0(없음)이면 같은 시각에 아직 실행 중(취소 오류 없음)
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/wt-*
v1_home en
DB="$(v1_m "$V1_HOME")/d.sqlite"
v1_cli conn add lite "sqlite:$DB" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE t(id INTEGER);\nINSERT INTO t VALUES (7);\n' | "$V1_NSQL" run -c lite --no-prompt - > "$V1_OUT/wt-seed.txt" 2>&1
printf 'WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 2000000000000) SELECT count(*) FROM c;\n' > "$V1_OUT/wt-slow.sql"
printf 'SELECT id FROM t;\n' > "$V1_OUT/wt-quick.sql"
C="@connected:"
# c 대조군(설정 전 = 기본 0): 4초 뒤에도 취소 오류가 없다 → 중지(run.stop)로 끝낸다.
v1_gui wtC "${C}open:$W/wt-slow.sql,${C}@after:1500:run.all,${C}@after:5500:log.dump:$W/wt-c.log,${C}@after:6000:run.stop,${C}@after:8000:log.dump:$W/wt-c2.log,${C}@after:8500:file.exit,${C}@after:9000:toolbar.pick:project.exit_skip" 30 lite
v1_set "db.statement_timeout=1"
v1_gui wtA "${C}open:$W/wt-slow.sql,${C}@after:1500:run.all,${C}@after:5500:log.dump:$W/wt-a.log,${C}@after:5600:status.dump:$W/wt-a.status,${C}@after:5700:grid.dump:$W/wt-a.grid,${C}@after:6000:open:$W/wt-quick.sql,${C}@after:7000:run.all,${C}@after:9500:grid.dump:$W/wt-b.grid,${C}@after:10000:file.exit,${C}@after:10500:toolbar.pick:project.exit_skip" 30 lite
expect "a-timeout-cancels-the-statement" "$V1_OUT/wt-a.log" "interrupted"
expect "a-one-error-in-status" "$V1_OUT/wt-a.status" "1 error(s)"
expect "a-no-result-rows" "$V1_OUT/wt-a.grid" "rows=0"
expect "b-worker-alive-after-timeout" "$V1_OUT/wt-b.grid" "rows=1"
expect "b-row-value" "$V1_OUT/wt-b.grid" "0|Clean|7"
expect "c-control-statement-started" "$V1_OUT/wt-c.log" "line 1: Query"
expect_not "c-control-no-cancel-without-timeout" "$V1_OUT/wt-c.log" "interrupted"
expect "c-control-stop-ends-it" "$V1_OUT/wt-c2.log" "interrupted"
expect_not "wtA-no-panic" "$V1_OUT/wtA.stderr" "panicked"
expect_not "wtC-no-panic" "$V1_OUT/wtC.stderr" "panicked"
v1_done
