#!/usr/bin/env bash
# V1 tbledit-options-srv — 구조 편집기 2단계 저장 옵션(docs/132 §4 · S-2)의 서버 방언 왕복. **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP.
#   env = NSQL_PG_URL(fillfactor · UNLOGGED) · NSQL_MYSQL_URL(행 형식 · 기본 문자셋/정렬 · AUTO_INCREMENT) · NSQL_MSSQL_URL(데이터 압축) 가운데 있는 것만.
#   a 서버의 옵션 값이 옵션 섹션에 읽힌다 b 고치면 바뀐 옵션마다 문장 하나(다시 쓰는 옵션 = Warn)
#   c 적용 뒤 다시 읽어도 같은 값(dirty=false) · 다른 접속(CLI)에서 본 서버 정의가 바뀌어 있다 · 행은 그대로(2행)
#   키·마우스 주입 0 · 격리 홈 · 임시 테이블 `nsqlt_opt`는 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MYSQL_URL:-}" ] && [ -z "${NSQL_MSSQL_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MYSQL_URL · NSQL_MSSQL_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/op-*.txt "$V1_OUT"/op-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL · $3 방언 · $4 스키마 · $5 만들기 SQL 파일 · $6 정의 조회 SQL · $7 편집 명령(쉼표로 이은 기동 명령 · 시각 없이)
  local t=$1 url=$2 d=$3 sc=$4 at=8500 edits=""
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/op-$t-mk.txt" 2>&1
  local IFS=';'
  for e in $7; do edits="$edits$C:$at:$e,"; at=$((at + 100)); done
  unset IFS
  v1_gui "op-$t" "$C:2500:tbledit.open:$sc.nsqlt_opt,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:options,$C:8300:tbledit.dump:$W/op-$t-a.txt,\
${edits}$C:9600:tbledit.dump:$W/op-$t-b.txt,\
$C:9800:tbledit.apply_now,$C:14000:tbledit.section:options,$C:14300:tbledit.dump:$W/op-$t-c.txt,$C:14700:file.exit,$C:15200:toolbar.pick:project.exit_skip" 40 "c$t"
  printf '%s\n' "$6" > "$V1_OUT/op-$t-q.sql"
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/op-$t-q.sql")" > "$V1_OUT/op-$t-cli.txt" 2>&1
  printf 'SELECT COUNT(*) AS n FROM nsqlt_opt;\n' > "$V1_OUT/op-$t-n.sql"
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/op-$t-n.sql")" > "$V1_OUT/op-$t-rows.txt" 2>&1
  printf 'DROP TABLE nsqlt_opt;\n' > "$V1_OUT/op-$t-rm.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/op-$t-rm.sql")" >/dev/null 2>&1
  expect "$t-a-section" "$V1_OUT/op-$t-a.txt" "loaded=true dirty=false can_apply=false section=options"
  expect "$t-c-reloaded-clean" "$V1_OUT/op-$t-c.txt" "dirty=false can_apply=false section=options"
  expect_not "$t-c-nothing-blocked" "$V1_OUT/op-$t-b.txt" "blocked|"
  expect_eq "$t-rows-kept" "$(tail -1 "$V1_OUT/op-$t-rows.txt" | tr -d '\r ')" "2"
  expect_not "$t-no-panic" "$V1_OUT/op-$t.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_opt;\nCREATE TABLE nsqlt_opt (id integer PRIMARY KEY, name varchar(20));\nINSERT INTO nsqlt_opt VALUES (1, 'a'), (2, 'b');\n" > "$V1_OUT/op-pg-mk.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/op-pg-mk.sql" "SELECT relpersistence::text || '|' || COALESCE(array_to_string(reloptions, ','), '') AS def FROM pg_class WHERE relname = 'nsqlt_opt';" \
    "tbledit.set:1:1=70;tbledit.toggle:2:1"
  expect "pg-a-read-defaults" "$V1_OUT/op-pg-a.txt" "row|2||Logging|true|"
  expect "pg-a-access-method" "$V1_OUT/op-pg-a.txt" "row|3||Access method|heap|Can be set for a new table only"
  expect "pg-b-fillfactor-stmt" "$V1_OUT/op-pg-b.txt" "stmt|Safe|ALTER TABLE public.nsqlt_opt SET (fillfactor = 70)"
  expect "pg-b-unlogged-stmt" "$V1_OUT/op-pg-b.txt" "stmt|Warn|ALTER TABLE public.nsqlt_opt SET UNLOGGED"
  expect "pg-c-fillfactor-reread" "$V1_OUT/op-pg-c.txt" "row|1||Fill factor|70|"
  expect "pg-c-logging-reread" "$V1_OUT/op-pg-c.txt" "row|2||Logging|false|"
  expect "pg-cli-def" "$V1_OUT/op-pg-cli.txt" "u|fillfactor=70"
fi
if [ -n "${NSQL_MYSQL_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_opt;\nCREATE TABLE nsqlt_opt (id int NOT NULL AUTO_INCREMENT PRIMARY KEY, name varchar(20)) ENGINE = InnoDB ROW_FORMAT = DYNAMIC DEFAULT CHARACTER SET latin1;\nINSERT INTO nsqlt_opt (name) VALUES ('a'), ('b');\n" > "$V1_OUT/op-my-mk.sql"
  one my "$NSQL_MYSQL_URL" mysql nexa "$V1_OUT/op-my-mk.sql" "SHOW CREATE TABLE nsqlt_opt;" \
    "tbledit.set:1:1=compact;tbledit.set:2:1=utf8mb4;tbledit.set:3:1=utf8mb4_unicode_ci;tbledit.set:4:1=500"
  expect "my-a-engine" "$V1_OUT/op-my-a.txt" "row|0||Engine|InnoDB|"
  expect "my-a-row-format" "$V1_OUT/op-my-a.txt" "row|1||Row format|DYNAMIC|"
  expect "my-a-charset" "$V1_OUT/op-my-a.txt" "row|2||Default character set|latin1|"
  expect "my-b-row-format-stmt" "$V1_OUT/op-my-b.txt" "stmt|Warn|ALTER TABLE nexa.nsqlt_opt ROW_FORMAT = COMPACT"
  expect "my-b-auto-increment-stmt" "$V1_OUT/op-my-b.txt" "stmt|Safe|ALTER TABLE nexa.nsqlt_opt AUTO_INCREMENT = 500"
  expect "my-b-charset-stmt" "$V1_OUT/op-my-b.txt" "stmt|Safe|ALTER TABLE nexa.nsqlt_opt DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"
  expect_not "my-b-no-convert" "$V1_OUT/op-my-b.txt" "CONVERT TO"
  expect "my-a-auto-increment" "$V1_OUT/op-my-a.txt" "row|4||Next AUTO_INCREMENT value|3|"
  expect "my-c-reread" "$V1_OUT/op-my-c.txt" "row|1||Row format|COMPACT|"
  # 사전의 auto_increment는 통계 캐시라 옛 값이 남는다 → 편집기도 판정도 `SHOW CREATE TABLE` 글로 본다.
  expect "my-c-auto-increment-reread" "$V1_OUT/op-my-c.txt" "row|4||Next AUTO_INCREMENT value|500|"
  expect "my-cli-auto-increment" "$V1_OUT/op-my-cli.txt" "AUTO_INCREMENT=500"
  expect "my-cli-row-format" "$V1_OUT/op-my-cli.txt" "ROW_FORMAT=COMPACT"
  expect "my-cli-collation" "$V1_OUT/op-my-cli.txt" "COLLATE=utf8mb4_unicode_ci"
fi
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "IF OBJECT_ID(N'dbo.nsqlt_opt') IS NOT NULL DROP TABLE dbo.nsqlt_opt;\nGO\nCREATE TABLE dbo.nsqlt_opt (id int NOT NULL PRIMARY KEY, name varchar(20));\nGO\nINSERT INTO dbo.nsqlt_opt VALUES (1, 'a'), (2, 'b');\nGO\n" > "$V1_OUT/op-ms-mk.sql"
  one ms "$NSQL_MSSQL_URL" mssql dbo "$V1_OUT/op-ms-mk.sql" "SELECT p.data_compression_desc AS def FROM sys.partitions p WHERE p.object_id = OBJECT_ID(N'dbo.nsqlt_opt') AND p.index_id IN (0, 1);" \
    "tbledit.set:0:1=page"
  expect "ms-a-compression" "$V1_OUT/op-ms-a.txt" "row|0||Compression|NONE|"
  expect "ms-a-filegroup-locked" "$V1_OUT/op-ms-a.txt" "row|1||Filegroup / partition scheme|PRIMARY|Can be set for a new table only"
  expect "ms-b-rebuild-stmt" "$V1_OUT/op-ms-b.txt" "REBUILD WITH (DATA_COMPRESSION = PAGE)"
  expect "ms-c-reread" "$V1_OUT/op-ms-c.txt" "row|0||Compression|PAGE|"
  expect "ms-cli-def" "$V1_OUT/op-ms-cli.txt" "PAGE"
fi
v1_done
