#!/usr/bin/env bash
# V1 run-vars — 결과 탭이 실행 변수를 든다(T-582 · 사용자 12-25) + 재질의가 그 값을 쓴다(T-581 ④ "내보내기에 변수가 반영이 안 된다").
#   헤드리스 · 격리 홈 · SQLite(서버 없음) · 입력 주입 0. 표 t = 300행 · 첫 세그먼트 200행.
#   a 바인드 조회(:LIM = 250) 실행 → grid.dump `run_vars pin=true binds=1` · 내보내기(CSV · 원본 질의 재실행) = 250행
#     (종전 = 원문만 보내 값이 없어 실패 또는 0행)
#   b 변수 없는 조회를 같은 탭에서 다시 실행 → `run_vars pin=false binds=0`(재실행 = 지우고 다시)
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/rv-*
v1_home en
DB="$(v1_m "$V1_HOME")/d.sqlite"
v1_cli conn add lite "sqlite:$DB" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE t(id INTEGER);\nWITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 300) INSERT INTO t SELECT x FROM c;\n' \
  | "$V1_NSQL" run -c lite --no-prompt - > "$V1_OUT/rv-seed.txt" 2>&1
printf 'VAR LIM NUMBER = 250\nSELECT id FROM t WHERE id <= :LIM ORDER BY id;\n' > "$V1_OUT/rv-a.sql"
printf 'SELECT id FROM t ORDER BY id;\n' > "$V1_OUT/rv-b.sql"
C="@connected:"
v1_gui rvA "${C}open:$W/rv-a.sql,${C}@after:1500:run.all,${C}@after:5000:grid.dump:$W/rv-a.grid,${C}@after:5500:grid.export:$W/rv-a.csv,${C}@after:10000:file.exit,${C}@after:10500:toolbar.pick:project.exit_skip" 30 lite
expect "a-result-keeps-run-vars" "$V1_OUT/rv-a.grid" "run_vars pin=true binds=1"
expect "a-local-var-row" "$V1_OUT/rv-a.grid" "local_var :LIM type=NUMBER value=250"
expect "a-first-segment-200" "$V1_OUT/rv-a.grid" "rows=200"
expect_eq "a-export-uses-bind-250-rows" "$(grep -c '^[0-9]' "$V1_OUT/rv-a.csv" 2>/dev/null)" "250"
v1_gui rvB "${C}open:$W/rv-a.sql,${C}@after:1500:run.all,${C}@after:4500:grid.dump:$W/rv-b0.grid,${C}@after:5000:open:$W/rv-b.sql,${C}@after:6000:run.all,${C}@after:9500:grid.dump:$W/rv-b.grid,${C}@after:10000:file.exit,${C}@after:10500:toolbar.pick:project.exit_skip" 30 lite
expect "b-first-run-has-vars" "$V1_OUT/rv-b0.grid" "run_vars pin=true binds=1"
expect "b-rerun-without-vars-clears" "$V1_OUT/rv-b.grid" "run_vars pin=false binds=0"
expect_not "b-rerun-drops-local-var-rows" "$V1_OUT/rv-b.grid" "local_var :"
for t in rvA rvB; do expect_not "$t-no-panic" "$V1_OUT/$t.stderr" "panicked"; done
v1_done
