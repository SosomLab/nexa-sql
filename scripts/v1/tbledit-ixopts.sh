#!/usr/bin/env bash
# V1 tbledit-ixopts — 구조 편집기의 인덱스 방언 옵션 읽기·쓰기(T-525 · 12-03). **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP.
#   env = NSQL_PG_URL(PostgreSQL = `USING` · `INCLUDE` · `WHERE`) · NSQL_MSSQL_URL(SQL Server = `CLUSTERED` · `INCLUDE` · `WHERE`) 가운데 있는 것만.
#   a 서버의 포함 컬럼 · 조건 · 메서드 · 클러스터가 옵션 칸에 읽히고 그 인덱스가 잠기지 않는다(종전 = 잠금 I · W · K)
#   b 컬럼을 고쳐 다시 만들 때 옵션이 문장에 남는다(종전이라면 잃었다) · 새 인덱스 + 옵션
#   c 적용 뒤 다시 읽어도 같은 글(dirty=false) · 다른 접속(CLI)에서 본 서버 정의에 옵션이 있다
#   d 방언이 받지 않는 옵션 글은 거절(칸 그대로)
#   키·마우스 주입 0 · 격리 홈 · 임시 테이블 `nsqlt_ixo`는 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MSSQL_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MSSQL_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/xo-*.txt "$V1_OUT"/xo-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL · $3 방언 · $4 스키마 · $5 만들기 SQL · $6 정의 조회 SQL · $7 고칠 줄 · $8 새 줄 · $9 거절될 옵션 글 · $10 새 인덱스 옵션
  local t=$1 url=$2 d=$3 sc=$4 r=$7 n=$8
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/xo-$t-mk.txt" 2>&1
  v1_gui "xo-$t" "$C:2500:tbledit.open:$sc.nsqlt_ixo,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:indexes,$C:8300:tbledit.dump:$W/xo-$t-a.txt,\
$C:8500:tbledit.set:$r:4=$9,$C:8700:tbledit.dump:$W/xo-$t-r.txt,\
$C:8900:tbledit.set:$r:2=name\, id,$C:9100:tbledit.add,$C:9200:tbledit.set:$n:0=nsqlt_ixo_n,$C:9300:tbledit.set:$n:2=qty,$C:9400:tbledit.set:$n:4=${10},$C:9600:tbledit.dump:$W/xo-$t-b.txt,\
$C:9800:tbledit.apply_now,$C:14000:tbledit.section:indexes,$C:14300:tbledit.dump:$W/xo-$t-c.txt,$C:14700:file.exit,$C:15200:toolbar.pick:project.exit_skip" 40 "c$t"
  printf '%s\n' "$6" > "$V1_OUT/xo-$t-q.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/xo-$t-q.sql")" > "$V1_OUT/xo-$t-cli.txt" 2>&1
  printf 'DROP TABLE nsqlt_ixo;\n' > "$V1_OUT/xo-$t-rm.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/xo-$t-rm.sql")" >/dev/null 2>&1
  expect "$t-r-bad-option-rejected" "$V1_OUT/xo-$t-r.txt" "dirty=false"
  expect "$t-c-reloaded-clean" "$V1_OUT/xo-$t-c.txt" "dirty=false can_apply=false"
  expect "$t-c-new-index" "$V1_OUT/xo-$t-c.txt" "nsqlt_ixo_n"
  expect_not "$t-no-panic" "$V1_OUT/xo-$t.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_ixo;\nCREATE TABLE nsqlt_ixo (id integer NOT NULL, name varchar(20), qty integer);\nCREATE INDEX nsqlt_ixo_i1 ON nsqlt_ixo (name) INCLUDE (qty) WHERE qty > 0;\nCREATE INDEX nsqlt_ixo_i2 ON nsqlt_ixo USING hash (name);\n" > "$V1_OUT/xo-pg-mk.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/xo-pg-mk.sql" "SELECT indexname, regexp_replace(indexdef, '^.* ON public[.]nsqlt_ixo ', '') AS def FROM pg_indexes WHERE tablename = 'nsqlt_ixo' ORDER BY indexname;" 0 2 "CLUSTERED" "where qty < 0"
  expect "pg-a-include-and-filter-read" "$V1_OUT/xo-pg-a.txt" "INCLUDE (qty) WHERE (qty > 0)"
  expect "pg-a-method-read" "$V1_OUT/xo-pg-a.txt" "USING hash"
  expect "pg-b-recreate-keeps-options" "$V1_OUT/xo-pg-b.txt" "CREATE INDEX nsqlt_ixo_i1 ON public.nsqlt_ixo (name, id) INCLUDE (qty) WHERE (qty > 0)"
  expect "pg-b-new-index-filter" "$V1_OUT/xo-pg-b.txt" "CREATE INDEX nsqlt_ixo_n ON public.nsqlt_ixo (qty) WHERE qty < 0"
  expect "pg-c-options-reread" "$V1_OUT/xo-pg-c.txt" "INCLUDE (qty) WHERE (qty > 0)"
  expect "pg-cli-recreated-def" "$V1_OUT/xo-pg-cli.txt" "(name, id) INCLUDE (qty) WHERE (qty > 0)"
  expect "pg-cli-new-def" "$V1_OUT/xo-pg-cli.txt" "(qty) WHERE (qty < 0)"
  expect "pg-cli-hash-untouched" "$V1_OUT/xo-pg-cli.txt" "USING hash (name)"
fi
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "IF OBJECT_ID('dbo.nsqlt_ixo') IS NOT NULL DROP TABLE dbo.nsqlt_ixo;\nGO\nCREATE TABLE dbo.nsqlt_ixo (id int NOT NULL, name varchar(20), qty int);\nGO\nCREATE CLUSTERED INDEX nsqlt_ixo_c ON dbo.nsqlt_ixo (id);\nGO\nCREATE INDEX nsqlt_ixo_i1 ON dbo.nsqlt_ixo (name) INCLUDE (qty) WHERE qty > 0;\nGO\n" > "$V1_OUT/xo-ms-mk.sql"
  one ms "$NSQL_MSSQL_URL" mssql dbo "$V1_OUT/xo-ms-mk.sql" "SELECT i.name, i.type_desc, COALESCE(i.filter_definition, '-'), (SELECT COUNT(*) FROM sys.index_columns ic WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 1), (SELECT COUNT(*) FROM sys.index_columns ic WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 0) FROM sys.indexes i WHERE i.object_id = OBJECT_ID('dbo.nsqlt_ixo') ORDER BY i.name;" 1 2 "USING hash" "where qty < 0"
  expect "ms-a-clustered-read" "$V1_OUT/xo-ms-a.txt" "CLUSTERED"
  expect "ms-a-include-and-filter-read" "$V1_OUT/xo-ms-a.txt" "INCLUDE (qty) WHERE ([qty]>(0))"
  expect "ms-b-recreate-keeps-options" "$V1_OUT/xo-ms-b.txt" "CREATE INDEX nsqlt_ixo_i1 ON dbo.nsqlt_ixo (name, id) INCLUDE (qty) WHERE ([qty]>(0))"
  expect "ms-c-options-reread" "$V1_OUT/xo-ms-c.txt" "INCLUDE (qty) WHERE ([qty]>(0))"
  expect "ms-cli-filter-kept" "$V1_OUT/xo-ms-cli.txt" "([qty]>(0))"
  expect "ms-cli-new-filter" "$V1_OUT/xo-ms-cli.txt" "([qty]<(0))"
  expect "ms-cli-clustered-untouched" "$V1_OUT/xo-ms-cli.txt" "CLUSTERED"
fi
# ── w. SQL Server 사전 경고(T-525 12-03): 바꾸려는 컬럼에 편집 모델 밖의 것(사용자 통계 · 계산 열 · 다른 테이블의 외래 키)이나
#    인덱스의 포함 컬럼이 걸려 있으면 미리보기 머리에 `-- NOTE: column X is used by …` 한 줄(막지 않는다 · 적용하지 않는다).
#    컬럼 줄 = id(0) a(1) b(2) c(3) d(4) e(5 계산 열) · b = 통계 · c = 계산 열 e가 씀 · d = 포함 컬럼 · id = 자식 테이블의 외래 키 · a = 걸린 것 없음(대조).
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "IF OBJECT_ID('dbo.nsqlt_ixw_ch') IS NOT NULL DROP TABLE dbo.nsqlt_ixw_ch;\nGO\nIF OBJECT_ID('dbo.nsqlt_ixw') IS NOT NULL DROP TABLE dbo.nsqlt_ixw;\nGO\nCREATE TABLE dbo.nsqlt_ixw (id int NOT NULL, a int NULL, b int NULL, c int NULL, d int NULL, e AS (c + 1), CONSTRAINT nsqlt_ixw_pk PRIMARY KEY (id));\nGO\nCREATE STATISTICS nsqlt_ixw_st ON dbo.nsqlt_ixw (b);\nGO\nCREATE INDEX nsqlt_ixw_i ON dbo.nsqlt_ixw (id) INCLUDE (d);\nGO\nCREATE TABLE dbo.nsqlt_ixw_ch (id int NOT NULL, pid int, CONSTRAINT nsqlt_ixw_fk FOREIGN KEY (pid) REFERENCES dbo.nsqlt_ixw (id));\nGO\n" > "$V1_OUT/xo-w-mk.sql"
  v1_cli run -c cms --no-prompt "$(v1_m "$V1_OUT/xo-w-mk.sql")" > "$V1_OUT/xo-w-mk.txt" 2>&1
  v1_gui xo-w "$C:2500:tbledit.open:dbo.nsqlt_ixw,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.set:0:1=bigint,$C:8100:tbledit.toggle:1:2,$C:8200:tbledit.toggle:2:2,$C:8300:tbledit.toggle:3:2,$C:8400:tbledit.toggle:4:2,$C:8600:tbledit.dump:$W/xo-w-d.txt,$C:8800:tbledit.apply,$C:11500:sqlprev.dump:$W/xo-w-p.txt,$C:12000:file.exit,$C:12500:toolbar.pick:project.exit_skip" 35 cms
  printf "DROP TABLE dbo.nsqlt_ixw_ch;\nGO\nDROP TABLE dbo.nsqlt_ixw;\nGO\n" > "$V1_OUT/xo-w-rm.sql"
  v1_cli run -c cms --no-prompt "$(v1_m "$V1_OUT/xo-w-rm.sql")" >/dev/null 2>&1
  expect "w-stats-noted" "$V1_OUT/xo-w-p.txt" "statistics nsqlt_ixw_st"
  expect "w-computed-noted" "$V1_OUT/xo-w-p.txt" "computed column e"
  expect "w-include-noted" "$V1_OUT/xo-w-p.txt" "NOTE: column d is used by nsqlt_ixw_i"
  expect "w-incoming-fk-noted" "$V1_OUT/xo-w-p.txt" "foreign key nsqlt_ixw_fk on dbo.nsqlt_ixw_ch"
  expect_not "w-free-column-not-noted" "$V1_OUT/xo-w-p.txt" "NOTE: column a "
  expect "w-statement-still-there" "$V1_OUT/xo-w-p.txt" "ALTER COLUMN"
  expect_not "w-no-panic" "$V1_OUT/xo-w.stderr" "panicked"
fi
v1_done
