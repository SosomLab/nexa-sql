#!/usr/bin/env bash
# V1 explain-plan — 실행 계획(`run.explain`)이 워커 `Cmd::Explain` 갈래를 지나 결과 탭에 계획 행을 낸다(T-246 이동 전후 대조용 · 12-28).
#   헤드리스 · 격리 홈 · SQLite(서버 없음) · 입력 주입 0. 표 t = 300행 · 캐럿 문장 = `SELECT id FROM t WHERE id = 5`.
#   a 계획 실행 → grid.dump 에 계획 결과(행 1 이상 · `SCAN` 글) · b 이어서 같은 탭에서 보통 실행 → 조회 결과 1행(워커가 계획 뒤에도 산다)
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/ep-*
v1_home en
DB="$(v1_m "$V1_HOME")/d.sqlite"
v1_cli conn add lite "sqlite:$DB" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE t(id INTEGER);\nWITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 300) INSERT INTO t SELECT x FROM c;\n' \
  | "$V1_NSQL" run -c lite --no-prompt - > "$V1_OUT/ep-seed.txt" 2>&1
printf 'SELECT id FROM t WHERE id = 5;\n' > "$V1_OUT/ep-a.sql"
C="@connected:"
v1_gui epA "${C}open:$W/ep-a.sql,${C}@after:1500:run.explain,${C}@after:4500:grid.dump:$W/ep-a.grid,${C}@after:5000:run.all,${C}@after:8000:grid.dump:$W/ep-b.grid,${C}@after:8500:file.exit,${C}@after:9000:toolbar.pick:project.exit_skip" 30 lite
expect "a-plan-result-has-scan" "$V1_OUT/ep-a.grid" "SCAN"
expect_not "a-plan-result-not-empty" "$V1_OUT/ep-a.grid" "rows=0"
expect "b-run-after-plan-one-row" "$V1_OUT/ep-b.grid" "rows=1"
expect_not "epA-no-panic" "$V1_OUT/epA.stderr" "panicked"
v1_done
