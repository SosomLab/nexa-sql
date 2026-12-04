#!/usr/bin/env bash
# V1 tbledit-ckrename — 컬럼 이름을 바꿀 때 그 컬럼을 쓰는 CHECK 제약(T-525 · 12-05). **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP.
#   env = NSQL_PG_URL · NSQL_MSSQL_URL · NSQL_MYSQL_URL · NSQL_MARIADB_URL 가운데 있는 것만.
#   이름만 바꿈 → 적용이 된다 · 다시 읽으면 깨끗(dirty=false) · 제약 식은 새 이름. PostgreSQL = 이름 바꾸기 한 문장(서버가 식을 따라
#   고친다) · SQL Server = 서버가 이름 바꾸기를 거절하므로 그 제약만 앞에서 지우고 뒤에서 새 식으로 다시 만든다.
#   키·마우스 주입 0 · 격리 홈 · 임시 테이블 `nsqlt_ckr`은 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MSSQL_URL:-}" ] && [ -z "${NSQL_MYSQL_URL:-}" ] && [ -z "${NSQL_MARIADB_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MSSQL_URL · NSQL_MYSQL_URL · NSQL_MARIADB_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/ck-*.txt "$V1_OUT"/ck-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL · $3 방언 · $4 스키마 · $5 만들기 SQL · $6 정의 조회 SQL · $7 2차에서 넣을 새 식
  local t=$1 url=$2 d=$3 sc=$4
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/ck-$t-mk.txt" 2>&1
  printf '%s\n' "$6" > "$V1_OUT/ck-$t-q.sql"
  # 1차: qty → amount(이름만)
  v1_gui "ck-$t-1" "$C:2500:tbledit.open:$sc.nsqlt_ckr,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:columns,$C:8300:tbledit.set:2:0=amount,\
$C:8600:tbledit.section:keys,$C:8800:tbledit.dump:$W/ck-$t-a.txt,$C:9000:tbledit.apply_now,$C:13500:tbledit.section:keys,$C:13800:tbledit.dump:$W/ck-$t-b.txt,\
$C:14200:file.exit,$C:14700:toolbar.pick:project.exit_skip" 40 "c$t"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/ck-$t-q.sql")" > "$V1_OUT/ck-$t-cli1.txt" 2>&1
  printf 'DROP TABLE nsqlt_ckr;\n' > "$V1_OUT/ck-$t-rm.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/ck-$t-rm.sql")" >/dev/null 2>&1
  expect "$t-b-reloaded-clean" "$V1_OUT/ck-$t-b.txt" "dirty=false can_apply=false"
  expect_not "$t-1-no-panic" "$V1_OUT/ck-$t-1.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_ckr;\nCREATE TABLE nsqlt_ckr (id integer NOT NULL, name varchar(20), qty integer, CONSTRAINT nsqlt_ckr_ck CHECK (qty > 0));\n" > "$V1_OUT/ck-pg-mk.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/ck-pg-mk.sql" "SELECT conname, pg_get_constraintdef(oid) FROM pg_constraint WHERE conrelid = 'public.nsqlt_ckr'::regclass ORDER BY conname;"
  expect_not "pg-a-no-constraint-recreate" "$V1_OUT/ck-pg-a.txt" "CONSTRAINT nsqlt_ckr_ck"
  expect "pg-a-check-text-follows" "$V1_OUT/ck-pg-a.txt" "(amount > 0)"
  expect "pg-cli1-check-follows" "$V1_OUT/ck-pg-cli1.txt" "amount > 0"
fi
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "IF OBJECT_ID('dbo.nsqlt_ckr') IS NOT NULL DROP TABLE dbo.nsqlt_ckr;\nGO\nCREATE TABLE dbo.nsqlt_ckr (id int NOT NULL, name varchar(20), qty int, CONSTRAINT nsqlt_ckr_ck CHECK (qty > 0));\nGO\n" > "$V1_OUT/ck-ms-mk.sql"
  one ms "$NSQL_MSSQL_URL" mssql dbo "$V1_OUT/ck-ms-mk.sql" "SELECT name, definition FROM sys.check_constraints WHERE parent_object_id = OBJECT_ID('dbo.nsqlt_ckr') ORDER BY name;"
  # SQL Server는 식이 쓰는 컬럼의 이름 바꾸기를 거절한다 → 그 제약만 앞에서 지우고 뒤에서 새 식으로 다시 만든다.
  expect "ms-a-check-dropped" "$V1_OUT/ck-ms-a.txt" "DROP CONSTRAINT nsqlt_ckr_ck"
  expect "ms-a-check-recreated" "$V1_OUT/ck-ms-a.txt" "ADD CONSTRAINT nsqlt_ckr_ck CHECK (([amount]>(0)))"
  expect "ms-cli1-check-follows" "$V1_OUT/ck-ms-cli1.txt" "[amount]>(0)"
fi
# MySQL 8.4는 식이 쓰는 컬럼의 이름 바꾸기를 거절한다(#3959) · MariaDB는 받는다 — 둘을 가를 수 없어 같은 문장(지우기 → 이름 → 다시 만들기)을 낸다.
for my in my:NSQL_MYSQL_URL ma:NSQL_MARIADB_URL; do
  t=${my%%:*}; v=${my##*:}; url=${!v:-}; [ -n "$url" ] || continue
  printf "DROP TABLE IF EXISTS nsqlt_ckr;\nCREATE TABLE nsqlt_ckr (id int NOT NULL PRIMARY KEY, name varchar(20), qty int, CONSTRAINT nsqlt_ckr_ck CHECK (qty > 0));\nSELECT DATABASE();\n" > "$V1_OUT/ck-$t-mk.sql"
  v1_cli conn add "cdb$t" "$url" -d mysql --no-prompt >/dev/null
  db=$(v1_cli run -c "cdb$t" --no-prompt "$(v1_m "$V1_OUT/ck-$t-mk.sql")" | grep -A2 'DATABASE()' | tail -1 | tr -d ' \r')
  one "$t" "$url" mysql "$db" "$V1_OUT/ck-$t-mk.sql" "SELECT check_clause FROM information_schema.check_constraints WHERE constraint_schema = DATABASE() AND constraint_name = 'nsqlt_ckr_ck';"
  expect "$t-a-check-dropped" "$V1_OUT/ck-$t-a.txt" "DROP CONSTRAINT nsqlt_ckr_ck"
  expect "$t-a-check-recreated" "$V1_OUT/ck-$t-a.txt" "ADD CONSTRAINT nsqlt_ckr_ck CHECK"
  expect "$t-cli1-check-follows" "$V1_OUT/ck-$t-cli1.txt" "\`amount\` > 0"
done
v1_done
