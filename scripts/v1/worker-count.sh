#!/usr/bin/env bash
# V1 worker-count — 결과 도구줄의 Σ(행 수 세기)가 워커 `Cmd::Count` 갈래를 지나 전체 건수를 낸다(T-246 이동 전후 대조용 · 12-29).
#   헤드리스 · 격리 홈 · SQLite(서버 없음) · 입력 주입 0(Σ 버튼은 앱 안 `ui.click` · 건수 세기를 부르는 기동 명령이 없다).
#   표 t = 3,210행 · 첫 쪽 200행만 받은 상태(more=true)에서:
#   a Σ 클릭 → 상태줄 · 로그에 "Total 3210 rows"(받은 행 200은 그대로) · b 이어서 다시 실행 → 200행(워커가 건수 뒤에도 산다)
#   c 대조군 = 클릭 없이 같은 시각 → "Total" 없음
#   Σ 자리 = 창 1375×945 기준 (691, 900) — 창 폭이 다르면(배율) windows.dump 의 폭으로 환산한다.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/wc-*
v1_home en
DB="$(v1_m "$V1_HOME")/d.sqlite"
v1_cli conn add lite "sqlite:$DB" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE t(id INTEGER);\nWITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 3210) INSERT INTO t SELECT x FROM c;\n' \
  | "$V1_NSQL" run -c lite --no-prompt - > "$V1_OUT/wc-seed.txt" 2>&1
printf 'SELECT id FROM t;\n' > "$V1_OUT/wc-a.sql"
C="@connected:"
# c 대조군 + 창 크기 읽기.
v1_gui wcC "${C}open:$W/wc-a.sql,${C}@after:1500:run.all,${C}@after:4000:windows.dump:$W/wc-w.txt,${C}@after:4200:grid.dump:$W/wc-0.grid,${C}@after:7000:status.dump:$W/wc-c.status,${C}@after:7100:log.dump:$W/wc-c.log,${C}@after:7500:file.exit,${C}@after:8000:toolbar.pick:project.exit_skip" 30 lite
WH=$(tr -d '\r' < "$V1_OUT/wc-w.txt" 2>/dev/null | sed -n 's/^.*\t\([0-9][0-9]*x[0-9][0-9]*\)\t.*$/\1/p' | sort -n | tail -1); WH=${WH:-1375x945}
WPX=${WH%x*}; HPX=${WH#*x}
XY="$(( 691 * WPX / 1375 ))/$(( HPX - 45 * WPX / 1375 ))"
v1_gui wcA "${C}open:$W/wc-a.sql,${C}@after:1500:run.all,${C}@after:4500:ui.click:$XY,${C}@after:7000:grid.dump:$W/wc-a.grid,${C}@after:7200:status.dump:$W/wc-a.status,${C}@after:7300:log.dump:$W/wc-a.log,${C}@after:7600:run.all,${C}@after:10000:grid.dump:$W/wc-b.grid,${C}@after:10500:file.exit,${C}@after:11000:toolbar.pick:project.exit_skip" 30 lite
expect "0-first-page-only" "$V1_OUT/wc-0.grid" "rows=200"
expect "0-more-rows-remain" "$V1_OUT/wc-0.grid" "fetch more=true"
expect "a-count-in-status" "$V1_OUT/wc-a.status" "Total 3210 rows"
expect "a-count-in-log" "$V1_OUT/wc-a.log" "Total 3210 rows"
expect "a-fetched-rows-kept" "$V1_OUT/wc-a.grid" "rows=200"
expect "b-run-after-count" "$V1_OUT/wc-b.grid" "rows=200"
expect_not "c-control-no-count-without-click" "$V1_OUT/wc-c.status" "Total"
expect_not "c-control-no-count-in-log" "$V1_OUT/wc-c.log" "Total"
expect_not "wcA-no-panic" "$V1_OUT/wcA.stderr" "panicked"
v1_done
