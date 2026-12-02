#!/usr/bin/env bash
# V1 tbledit-ixcomment — 구조 편집기의 인덱스 코멘트 읽기·쓰기(T-525 · 12-02). **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP.
#   env = NSQL_PG_URL(PostgreSQL) · NSQL_MYSQL_URL(MySQL 계열) · NSQL_MSSQL_URL(SQL Server) 가운데 있는 것만 돈다(다 없으면 SKIP). 임시 테이블 `nsqlt_ixc`는 끝에 지운다.
#   a 서버에 있는 인덱스 코멘트가 코멘트 칸에 읽힌다
#   b 코멘트만 고치면 문장 = 코멘트만(PostgreSQL `COMMENT ON INDEX` · MySQL = 한 ALTER에서 지우고 다시) · 새 인덱스 + 코멘트
#   c 적용 뒤 다시 읽어도 같은 글(dirty=false) · 다른 접속(CLI)에서 본 서버 코멘트가 바뀌어 있다
#   d 컬럼을 바꿔 다시 만드는 인덱스도 코멘트가 남는다(종전 = 조용히 잃음)
#   키·마우스 주입 0 · 격리 홈 · 판정 = `tbledit.dump:` 글과 CLI 조회.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MYSQL_URL:-}" ] && [ -z "${NSQL_MSSQL_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MYSQL_URL · NSQL_MSSQL_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/xm-*.txt "$V1_OUT"/xm-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 = 꼬리표(pg|my) · $2 = URL · $3 = 방언 · $4 = 스키마 · $5 = 만들기 SQL 파일 · $6 = 코멘트 조회 SQL
  local t=$1 url=$2 d=$3 sc=$4
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/xm-$t-mk.txt" 2>&1
  v1_gui "xm-$t" "$C:2500:tbledit.open:$sc.nsqlt_ixc,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:indexes,$C:8300:tbledit.dump:$W/xm-$t-a.txt,\
$C:8500:tbledit.set:0:3=new one,$C:8700:tbledit.add,$C:8800:tbledit.set:1:0=nsqlt_ixc_i2,$C:8900:tbledit.set:1:2=qty,$C:9000:tbledit.set:1:3=second,$C:9200:tbledit.dump:$W/xm-$t-b.txt,\
$C:9400:tbledit.apply_now,$C:13000:tbledit.section:indexes,$C:13300:tbledit.dump:$W/xm-$t-c.txt,\
$C:13500:tbledit.set:0:2=name\, qty,$C:13700:tbledit.dump:$W/xm-$t-d.txt,$C:13900:tbledit.apply_now,$C:17500:tbledit.section:indexes,$C:17800:tbledit.dump:$W/xm-$t-e.txt,\
$C:18200:file.exit,$C:18700:toolbar.pick:project.exit_skip" 45 "c$t"
  printf '%s\n' "$6" > "$V1_OUT/xm-$t-q.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/xm-$t-q.sql")" > "$V1_OUT/xm-$t-cli.txt" 2>&1
  printf 'DROP TABLE nsqlt_ixc;\n' > "$V1_OUT/xm-$t-rm.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/xm-$t-rm.sql")" >/dev/null 2>&1
  expect "$t-a-existing-comment-read" "$V1_OUT/xm-$t-a.txt" "old one"
  expect "$t-b-new-index-with-comment" "$V1_OUT/xm-$t-b.txt" "second"
  expect "$t-c-reloaded-clean" "$V1_OUT/xm-$t-c.txt" "dirty=false can_apply=false"
  expect "$t-c-reloaded-comment" "$V1_OUT/xm-$t-c.txt" "new one"
  expect "$t-c-reloaded-new-index" "$V1_OUT/xm-$t-c.txt" "nsqlt_ixc_i2"
  expect "$t-e-recreated-clean" "$V1_OUT/xm-$t-e.txt" "dirty=false can_apply=false"
  expect "$t-e-recreated-keeps-comment" "$V1_OUT/xm-$t-e.txt" "new one"
  expect "$t-cli-comment-on-server" "$V1_OUT/xm-$t-cli.txt" "new one"
  expect "$t-cli-second-on-server" "$V1_OUT/xm-$t-cli.txt" "second"
  expect_not "$t-cli-old-gone" "$V1_OUT/xm-$t-cli.txt" "old one"
  expect_not "$t-no-panic" "$V1_OUT/xm-$t.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_ixc;\nCREATE TABLE nsqlt_ixc (id integer NOT NULL, name varchar(20), qty integer);\nCREATE INDEX nsqlt_ixc_i1 ON nsqlt_ixc (name);\nCOMMENT ON INDEX nsqlt_ixc_i1 IS 'old one';\n" > "$V1_OUT/xm-pg-mk.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/xm-pg-mk.sql" "SELECT c.relname, obj_description(c.oid, 'pg_class') FROM pg_class c WHERE c.relname LIKE 'nsqlt_ixc_i%' ORDER BY 1;"
  expect "pg-b-comment-only-stmt" "$V1_OUT/xm-pg-b.txt" "COMMENT ON INDEX public.nsqlt_ixc_i1 IS 'new one'"
  expect_not "pg-b-no-recreate-for-comment" "$V1_OUT/xm-pg-b.txt" "DROP INDEX public.nsqlt_ixc_i1"
  expect "pg-d-recreate-reattaches" "$V1_OUT/xm-pg-d.txt" "COMMENT ON INDEX public.nsqlt_ixc_i1 IS 'new one'"
fi
if [ -n "${NSQL_MYSQL_URL:-}" ]; then
  SC=$(printf '%s' "$NSQL_MYSQL_URL" | sed 's|.*/||; s|?.*||')
  printf "DROP TABLE IF EXISTS nsqlt_ixc;\nCREATE TABLE nsqlt_ixc (id int NOT NULL, name varchar(20), qty int, KEY nsqlt_ixc_i1 (name) COMMENT 'old one');\n" > "$V1_OUT/xm-my-mk.sql"
  one my "$NSQL_MYSQL_URL" mysql "$SC" "$V1_OUT/xm-my-mk.sql" "SELECT DISTINCT index_name, index_comment FROM information_schema.statistics WHERE table_name = 'nsqlt_ixc' ORDER BY 1;"
  expect "my-b-comment-is-one-alter" "$V1_OUT/xm-my-b.txt" "DROP INDEX nsqlt_ixc_i1, ADD INDEX nsqlt_ixc_i1 (name) COMMENT 'new one'"
  expect "my-d-recreate-keeps-comment" "$V1_OUT/xm-my-d.txt" "COMMENT 'new one'"
fi
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "IF OBJECT_ID('dbo.nsqlt_ixc') IS NOT NULL DROP TABLE dbo.nsqlt_ixc;\nGO\nCREATE TABLE dbo.nsqlt_ixc (id int NOT NULL, name varchar(20), qty int);\nGO\nCREATE INDEX nsqlt_ixc_i1 ON dbo.nsqlt_ixc (name);\nGO\nEXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = N'old one', @level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', @level1name = N'nsqlt_ixc', @level2type = N'INDEX', @level2name = N'nsqlt_ixc_i1';\nGO\n" > "$V1_OUT/xm-ms-mk.sql"
  one ms "$NSQL_MSSQL_URL" mssql dbo "$V1_OUT/xm-ms-mk.sql" "SELECT i.name, CAST(ep.value AS nvarchar(200)) FROM sys.indexes i JOIN sys.extended_properties ep ON ep.class = 7 AND ep.major_id = i.object_id AND ep.minor_id = i.index_id WHERE i.object_id = OBJECT_ID('dbo.nsqlt_ixc') ORDER BY 1;"
  expect "ms-b-comment-is-update-property" "$V1_OUT/xm-ms-b.txt" "sp_updateextendedproperty"
  expect "ms-b-level2-index" "$V1_OUT/xm-ms-b.txt" "@level2type = N'INDEX', @level2name = N'nsqlt_ixc_i1'"
  expect "ms-d-recreate-adds-property-back" "$V1_OUT/xm-ms-d.txt" "sp_addextendedproperty"
fi
v1_done
