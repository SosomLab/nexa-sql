#!/usr/bin/env bash
# V1 grid-count-oracle — Oracle **실서버**(읽기만): 건수 세기 훅 `grid.count` · 값 목록 서버 읽기 `grid.vpick.server` 가 정상으로 돈다
#   (SQL Server 의 다른 DB 차단이 Oracle 에 끼어들지 않는지 · T-601 · 12-31). env 가 없으면 SKIP. 객체를 만들지 않는다(`dual` 로 700행).
#   자동 이어 받기 끔 → 첫 페이지만 받은 채로 건수 세기 = 상태줄 `Total 700 rows` · 차단 줄 0 · 값 목록 = 출처 server · 700값.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_ORACLE_PROFILE
P=$NSQL_ORACLE_PROFILE
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/gco-*
v1_home en 1
v1_set "grid.auto_fetch=off"
printf "SELECT 'v' || TO_CHAR(LEVEL) AS name, LEVEL AS n FROM dual CONNECT BY LEVEL <= 700;\n" > "$V1_OUT/gco.sql"
C="@connected:@after"
v1_gui gco "$C:1500:open:$W/gco.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:7000:grid.dump:$W/gco-g0.txt,$C:7200:grid.count,$C:11000:status.dump:$W/gco-s1.txt,$C:11200:grid.funnel:0,$C:11500:grid.vpick.dump:$W/gco-v0.txt,$C:11700:grid.vpick.server,$C:16000:grid.vpick.dump:$W/gco-v1.txt,$C:16100:status.dump:$W/gco-s2.txt,$C:16200:log.dump:$W/gco-log.txt,$C:16500:file.exit,$C:17000:toolbar.pick:project.exit_skip" 50 "$P"
rows() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ao '^rows=[0-9]*' | head -1; }
vh() { head -n 1 "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | grep -o "$2=[^ ]*" | head -n 1 | cut -d= -f2-; }
vn() { tail -n +2 "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | grep -c '^\[.\] v[0-9]'; }
expect_not no-panic "$V1_OUT/gco.stderr" "panicked"
R0=$(rows gco-g0.txt); R0=${R0#rows=}
[ -n "$R0" ] && [ "$R0" -gt 0 ] && [ "$R0" -lt 700 ] && v1_pass "first-page-only-fetched" || v1_failmsg "first-page-only-fetched" "첫 페이지 행 수 = '${R0:-없음}'(0 < n < 700 이어야 건수 세기가 뜻이 있다)"
expect count-shows-total "$V1_OUT/gco-s1.txt" "Total 700 rows"
expect_eq "not-blocked-on-oracle" "$(grep -ac '\[otherdb\] blocked' "$V1_OUT/gco-log.txt" 2>/dev/null)" "0"
expect_eq "value-list-local-before(출처)" "$(vh gco-v0.txt src)" "local"
expect_eq "value-list-from-server(출처 · 값 수)" "$(vh gco-v1.txt src)/$(vn gco-v1.txt)" "server/700"
echo "INFO $V1_NAME 첫 페이지 $R0 행 · 건수 뒤 상태줄 = $(head -1 "$V1_OUT/gco-s1.txt" 2>/dev/null | tr -d '\r' | cut -c1-80) · 값 목록 머리 = $(head -1 "$V1_OUT/gco-v1.txt" 2>/dev/null | tr -d '\r' | cut -c1-100)"
[ "$_v1_fail" = 0 ] && [ -z "${V1_KEEP:-}" ] && rm -f "$V1_OUT"/gco-*
v1_done
