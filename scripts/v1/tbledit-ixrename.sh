#!/usr/bin/env bash
# V1 tbledit-ixrename — 컬럼 이름을 바꾸면 인덱스의 옵션 글(포함 컬럼 · 조건)과 `이름 DESC` 항목이 따라간다(T-525 · 12-04). **실서버**
#   (시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP. env = NSQL_PG_URL · NSQL_MSSQL_URL 가운데 있는 것만.
#   a 이름만 바꿈 = PostgreSQL은 문장이 컬럼 이름 바꾸기뿐(인덱스를 다시 만들지 않는다) · SQL Server는 조건이 그 컬럼을 쓰는 인덱스만
#     앞에서 지우고 뒤에서 다시 만든다(서버가 이름 바꾸기를 거절 = Msg 5074) · 옵션 칸은 새 이름
#   b 적용 뒤 다시 읽어도 깨끗(dirty=false) · 서버 정의도 새 이름
#   c 이름을 바꾸면서 그 인덱스의 컬럼도 고침 = 다시 만드는 문장이 새 이름을 쓴다(옛 이름이 남지 않는다) · 적용 성공
#   키·마우스 주입 0 · 격리 홈 · 임시 테이블 `nsqlt_ixr`은 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MSSQL_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MSSQL_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/xr-*.txt "$V1_OUT"/xr-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL · $3 방언 · $4 스키마 · $5 만들기 SQL · $6 정의 조회 SQL
  local t=$1 url=$2 d=$3 sc=$4
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/xr-$t-mk.txt" 2>&1
  printf '%s\n' "$6" > "$V1_OUT/xr-$t-q.sql"
  # 1차: qty → amount(이름만)
  v1_gui "xr-$t-1" "$C:2500:tbledit.open:$sc.nsqlt_ixr,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:columns,$C:8300:tbledit.set:2:0=amount,\
$C:8600:tbledit.section:indexes,$C:8800:tbledit.dump:$W/xr-$t-a.txt,$C:9000:tbledit.apply_now,$C:13500:tbledit.section:indexes,$C:13800:tbledit.dump:$W/xr-$t-b.txt,\
$C:14200:file.exit,$C:14700:toolbar.pick:project.exit_skip" 40 "c$t"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/xr-$t-q.sql")" > "$V1_OUT/xr-$t-cli1.txt" 2>&1
  # 2차: amount → cnt + 첫 인덱스의 컬럼을 고침(다시 만들기)
  v1_gui "xr-$t-2" "$C:2500:tbledit.open:$sc.nsqlt_ixr,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:columns,$C:8300:tbledit.set:2:0=cnt,\
$C:8600:tbledit.section:indexes,$C:8800:tbledit.set:$7:2=name\, id,$C:9000:tbledit.dump:$W/xr-$t-c.txt,$C:9200:tbledit.apply_now,$C:13700:tbledit.section:indexes,$C:14000:tbledit.dump:$W/xr-$t-d.txt,\
$C:14400:file.exit,$C:14900:toolbar.pick:project.exit_skip" 40 "c$t"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/xr-$t-q.sql")" > "$V1_OUT/xr-$t-cli2.txt" 2>&1
  printf 'DROP TABLE nsqlt_ixr;\n' > "$V1_OUT/xr-$t-rm.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/xr-$t-rm.sql")" >/dev/null 2>&1
  expect "$t-b-reloaded-clean" "$V1_OUT/xr-$t-b.txt" "dirty=false can_apply=false"
  expect "$t-d-reloaded-clean" "$V1_OUT/xr-$t-d.txt" "dirty=false can_apply=false"
  expect_not "$t-1-no-panic" "$V1_OUT/xr-$t-1.stderr" "panicked"
  expect_not "$t-2-no-panic" "$V1_OUT/xr-$t-2.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_ixr;\nCREATE TABLE nsqlt_ixr (id integer NOT NULL, name varchar(20), qty integer);\nCREATE INDEX nsqlt_ixr_i1 ON nsqlt_ixr (name) INCLUDE (qty) WHERE qty > 0;\nCREATE INDEX nsqlt_ixr_i2 ON nsqlt_ixr (qty DESC);\n" > "$V1_OUT/xr-pg-mk.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/xr-pg-mk.sql" "SELECT indexname, regexp_replace(indexdef, '^.* ON public[.]nsqlt_ixr ', '') AS def FROM pg_indexes WHERE tablename = 'nsqlt_ixr' ORDER BY indexname;" 0
  expect_not "pg-a-no-index-recreate" "$V1_OUT/xr-pg-a.txt" "CREATE INDEX"
  expect_not "pg-a-no-index-drop" "$V1_OUT/xr-pg-a.txt" "DROP INDEX"
  expect "pg-a-rename-stmt" "$V1_OUT/xr-pg-a.txt" "RENAME COLUMN qty TO amount"
  expect "pg-a-options-follow" "$V1_OUT/xr-pg-a.txt" "INCLUDE (amount) WHERE (amount > 0)"
  expect "pg-a-desc-follows" "$V1_OUT/xr-pg-a.txt" "amount DESC"
  expect "pg-b-options-reread" "$V1_OUT/xr-pg-b.txt" "INCLUDE (amount) WHERE (amount > 0)"
  expect "pg-cli1-def" "$V1_OUT/xr-pg-cli1.txt" "(name) INCLUDE (amount) WHERE (amount > 0)"
  expect "pg-c-recreate-new-name" "$V1_OUT/xr-pg-c.txt" "CREATE INDEX nsqlt_ixr_i1 ON public.nsqlt_ixr (name, id) INCLUDE (cnt) WHERE (cnt > 0)"
  expect_not "pg-c-no-old-name" "$V1_OUT/xr-pg-c.txt" "(amount"
  expect "pg-cli2-def" "$V1_OUT/xr-pg-cli2.txt" "(name, id) INCLUDE (cnt) WHERE (cnt > 0)"
  expect "pg-cli2-desc" "$V1_OUT/xr-pg-cli2.txt" "(cnt DESC)"
fi
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "IF OBJECT_ID('dbo.nsqlt_ixr') IS NOT NULL DROP TABLE dbo.nsqlt_ixr;\nGO\nCREATE TABLE dbo.nsqlt_ixr (id int NOT NULL, name varchar(20), qty int);\nGO\nCREATE INDEX nsqlt_ixr_i1 ON dbo.nsqlt_ixr (name) INCLUDE (qty) WHERE qty > 0;\nGO\nCREATE INDEX nsqlt_ixr_i2 ON dbo.nsqlt_ixr (id) INCLUDE (qty);\nGO\n" > "$V1_OUT/xr-ms-mk.sql"
  one ms "$NSQL_MSSQL_URL" mssql dbo "$V1_OUT/xr-ms-mk.sql" "SELECT i.name, COALESCE(i.filter_definition, '-') AS flt, (SELECT STRING_AGG(c.name, ',') FROM sys.index_columns ic JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 1) AS inc FROM sys.indexes i WHERE i.object_id = OBJECT_ID('dbo.nsqlt_ixr') AND i.name IS NOT NULL ORDER BY i.name;" 0
  # SQL Server는 조건이 쓰는 컬럼의 이름 바꾸기를 거절한다(Msg 5074) → 그 인덱스만 앞에서 지우고 뒤에서 새 이름으로 다시 만든다 · 포함 컬럼만 걸린 인덱스는 그대로.
  expect "ms-a-filter-index-dropped" "$V1_OUT/xr-ms-a.txt" "DROP INDEX nsqlt_ixr_i1"
  expect "ms-a-filter-index-recreated" "$V1_OUT/xr-ms-a.txt" "INCLUDE (amount) WHERE ([amount]>(0))"
  expect_not "ms-a-include-only-untouched" "$V1_OUT/xr-ms-a.txt" "INDEX nsqlt_ixr_i2"
  expect "ms-cli1-include-only-follows" "$V1_OUT/xr-ms-cli1.txt" "nsqlt_ixr_i2"
  expect "ms-a-options-follow" "$V1_OUT/xr-ms-a.txt" "INCLUDE (amount) WHERE ([amount]>(0))"
  expect "ms-b-options-reread" "$V1_OUT/xr-ms-b.txt" "INCLUDE (amount) WHERE ([amount]>(0))"
  expect "ms-cli1-filter" "$V1_OUT/xr-ms-cli1.txt" "([amount]>(0))"
  expect "ms-c-recreate-new-name" "$V1_OUT/xr-ms-c.txt" "INCLUDE (cnt) WHERE ([cnt]>(0))"
  expect_not "ms-c-no-old-name" "$V1_OUT/xr-ms-c.txt" "WHERE ([amount]"
  expect "ms-cli2-filter" "$V1_OUT/xr-ms-cli2.txt" "([cnt]>(0))"
fi
v1_done
