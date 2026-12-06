#!/usr/bin/env bash
# V1 tbledit-view — 구조 편집기 2단계 뷰(docs/132 §6 · S-4). **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP.
#   env = NSQL_PG_URL · NSQL_MSSQL_URL(코멘트 · 컬럼 코멘트 · 이름 변경) · NSQL_MYSQL_URL(이름 변경만 — 뷰 코멘트 없음) 가운데 있는 것만.
#   a 뷰의 컬럼 · check option이 읽힌다 b 컬럼의 이름 · 타입은 못 고친다(변경 없음) · 코멘트와 이름만 문장이 된다(이름 = Warn)
#   c 적용 뒤 다른 접속(CLI)에서 새 이름의 뷰가 조회되고 옛 이름은 없다 · 정의는 그대로(행 수 같음)
#   키·마우스 주입 0 · 격리 홈 · 임시 `nsqlt_vt`(테이블) · `nsqlt_v` → `nsqlt_v2`(뷰)는 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MYSQL_URL:-}" ] && [ -z "${NSQL_MSSQL_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MYSQL_URL · NSQL_MSSQL_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/vw-*.txt "$V1_OUT"/vw-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL · $3 방언 · $4 스키마 · $5 만들기 SQL 파일 · $6 지우기 SQL 파일 · $7 코멘트를 고치는가(1/0)
  local t=$1 url=$2 d=$3 sc=$4 cm=""
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/vw-$t-mk.txt" 2>&1
  if [ "$7" = 1 ]; then cm="$C:8400:tbledit.set:1:4=display name,$C:8500:tbledit.comment:report view,"; fi
  v1_gui "vw-$t" "$C:2500:tbledit.open_view:$sc.nsqlt_v,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.dump:$W/vw-$t-a.txt,\
$C:8100:tbledit.set:0:0=id2,$C:8200:tbledit.set:1:1=text,$C:8250:tbledit.add,$C:8300:tbledit.dump:$W/vw-$t-l.txt,\
${cm}$C:8600:tbledit.name:nsqlt_v2,$C:8800:tbledit.dump:$W/vw-$t-b.txt,\
$C:9000:tbledit.apply_now,$C:13500:tbledit.dump:$W/vw-$t-c.txt,$C:13700:tbledit.section:options,$C:13900:tbledit.dump:$W/vw-$t-o.txt,$C:14300:file.exit,$C:14800:toolbar.pick:project.exit_skip" 40 "c$t"
  printf 'SELECT COUNT(*) AS n FROM nsqlt_v2;\n' > "$V1_OUT/vw-$t-q1.sql"
  printf 'SELECT COUNT(*) AS n FROM nsqlt_v;\n' > "$V1_OUT/vw-$t-q2.sql"
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/vw-$t-q1.sql")" > "$V1_OUT/vw-$t-new.txt" 2>&1
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/vw-$t-q2.sql")" > "$V1_OUT/vw-$t-old.txt" 2>&1; echo "rc=$?" >> "$V1_OUT/vw-$t-old.txt"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$6")" >/dev/null 2>&1
  expect "$t-a-loaded" "$V1_OUT/vw-$t-a.txt" "new=false loaded=true dirty=false can_apply=false section=columns rows=2"
  expect "$t-l-columns-locked" "$V1_OUT/vw-$t-l.txt" "dirty=false can_apply=false section=columns rows=2"
  expect_not "$t-b-nothing-blocked" "$V1_OUT/vw-$t-b.txt" "blocked|"
  expect "$t-b-rename-warn" "$V1_OUT/vw-$t-b.txt" "stmt|Warn|"
  expect "$t-c-reloaded" "$V1_OUT/vw-$t-c.txt" "nsqlt_v2 new=false loaded=true dirty=false"
  expect "$t-o-check-option" "$V1_OUT/vw-$t-o.txt" "row|0||WITH CHECK OPTION|NONE|"
  expect_eq "$t-new-name-rows" "$(tail -1 "$V1_OUT/vw-$t-new.txt" | tr -d '\r ')" "2"
  expect_not "$t-old-name-gone" "$V1_OUT/vw-$t-old.txt" "rc=0"
  expect_not "$t-no-panic" "$V1_OUT/vw-$t.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP VIEW IF EXISTS nsqlt_v;\nDROP VIEW IF EXISTS nsqlt_v2;\nDROP TABLE IF EXISTS nsqlt_vt;\nCREATE TABLE nsqlt_vt (id integer PRIMARY KEY, name varchar(20));\nINSERT INTO nsqlt_vt VALUES (1, 'a'), (2, 'b');\nCREATE VIEW nsqlt_v AS SELECT id, name FROM nsqlt_vt;\n" > "$V1_OUT/vw-pg-mk.sql"
  printf "DROP VIEW IF EXISTS nsqlt_v;\nDROP VIEW IF EXISTS nsqlt_v2;\nDROP TABLE IF EXISTS nsqlt_vt;\n" > "$V1_OUT/vw-pg-rm.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/vw-pg-mk.sql" "$V1_OUT/vw-pg-rm.sql" 1
  expect "pg-b-column-comment" "$V1_OUT/vw-pg-b.txt" "stmt|Safe|COMMENT ON COLUMN public.nsqlt_v.name IS 'display name'"
  expect "pg-b-view-comment" "$V1_OUT/vw-pg-b.txt" "stmt|Safe|COMMENT ON VIEW public.nsqlt_v IS 'report view'"
  expect "pg-b-rename" "$V1_OUT/vw-pg-b.txt" "stmt|Warn|ALTER VIEW public.nsqlt_v RENAME TO nsqlt_v2"
  expect "pg-c-comment-reread" "$V1_OUT/vw-pg-c.txt" "|display name"
fi
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "DROP VIEW IF EXISTS dbo.nsqlt_v;\nGO\nDROP VIEW IF EXISTS dbo.nsqlt_v2;\nGO\nDROP TABLE IF EXISTS dbo.nsqlt_vt;\nGO\nCREATE TABLE dbo.nsqlt_vt (id int NOT NULL PRIMARY KEY, name varchar(20));\nGO\nINSERT INTO dbo.nsqlt_vt VALUES (1, 'a'), (2, 'b');\nGO\nCREATE VIEW dbo.nsqlt_v AS SELECT id, name FROM dbo.nsqlt_vt;\nGO\n" > "$V1_OUT/vw-ms-mk.sql"
  printf "DROP VIEW IF EXISTS dbo.nsqlt_v;\nGO\nDROP VIEW IF EXISTS dbo.nsqlt_v2;\nGO\nDROP TABLE IF EXISTS dbo.nsqlt_vt;\nGO\n" > "$V1_OUT/vw-ms-rm.sql"
  one ms "$NSQL_MSSQL_URL" mssql dbo "$V1_OUT/vw-ms-mk.sql" "$V1_OUT/vw-ms-rm.sql" 1
  expect "ms-b-column-comment" "$V1_OUT/vw-ms-b.txt" "@level1type = N'VIEW', @level1name = N'nsqlt_v', @level2type = N'COLUMN', @level2name = N'name'"
  expect "ms-b-rename" "$V1_OUT/vw-ms-b.txt" "stmt|Warn|EXEC sp_rename N'[dbo].[nsqlt_v]', N'nsqlt_v2'"
  expect "ms-c-comment-reread" "$V1_OUT/vw-ms-c.txt" "|display name"
fi
if [ -n "${NSQL_MYSQL_URL:-}" ]; then
  printf "DROP VIEW IF EXISTS nsqlt_v;\nDROP VIEW IF EXISTS nsqlt_v2;\nDROP TABLE IF EXISTS nsqlt_vt;\nCREATE TABLE nsqlt_vt (id int NOT NULL PRIMARY KEY, name varchar(20));\nINSERT INTO nsqlt_vt VALUES (1, 'a'), (2, 'b');\nCREATE VIEW nsqlt_v AS SELECT id, name FROM nsqlt_vt;\n" > "$V1_OUT/vw-my-mk.sql"
  printf "DROP VIEW IF EXISTS nsqlt_v;\nDROP VIEW IF EXISTS nsqlt_v2;\nDROP TABLE IF EXISTS nsqlt_vt;\n" > "$V1_OUT/vw-my-rm.sql"
  one my "$NSQL_MYSQL_URL" mysql nexa "$V1_OUT/vw-my-mk.sql" "$V1_OUT/vw-my-rm.sql" 0
  expect "my-b-rename" "$V1_OUT/vw-my-b.txt" "stmt|Warn|RENAME TABLE nexa.nsqlt_v TO nexa.nsqlt_v2"
fi
v1_done
