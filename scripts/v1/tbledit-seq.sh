#!/usr/bin/env bash
# V1 tbledit-seq — 구조 편집기 2단계 시퀀스(docs/132 §5 · S-3). **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP.
#   env = NSQL_PG_URL · NSQL_MSSQL_URL 가운데 있는 것만.
#   a 속성이 읽힌다(증가값 · 마지막 값) b 고치면 한 문장에 묶인다(다시 잡기 = Warn) c 적용 뒤 다시 읽어도 같은 값 ·
#   다른 접속(CLI)에서 다음 값이 다시 잡은 값이다 d 새 시퀀스 = CREATE SEQUENCE → 적용 → 다른 접속에서 다음 값 = 시작 값
#   키·마우스 주입 0 · 격리 홈 · 임시 시퀀스 `nsqlt_seq` · `nsqlt_seq2`는 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MSSQL_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MSSQL_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/sq-*.txt "$V1_OUT"/sq-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL · $3 방언 · $4 스키마 · $5 만들기 SQL 파일 · $6 다음 값 조회(첫째) · $7 다음 값 조회(둘째) · $8 지우기 SQL 파일
  local t=$1 url=$2 d=$3 sc=$4
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/sq-$t-mk.txt" 2>&1
  v1_gui "sq-$t" "$C:2500:tbledit.open_seq:$sc.nsqlt_seq,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.dump:$W/sq-$t-a.txt,\
$C:8200:tbledit.set:1:1=5,$C:8300:tbledit.toggle:5:1,$C:8400:tbledit.set:7:1=100,$C:8600:tbledit.dump:$W/sq-$t-b.txt,\
$C:8800:tbledit.apply_now,$C:13000:tbledit.dump:$W/sq-$t-c.txt,\
$C:13200:tbledit.new_seq:$sc,$C:13400:tbledit.name:nsqlt_seq2,$C:13500:tbledit.set:1:1=10,$C:13600:tbledit.set:7:1=1000,$C:13800:tbledit.dump:$W/sq-$t-d.txt,\
$C:14000:tbledit.apply_now,$C:18000:tbledit.dump:$W/sq-$t-e.txt,$C:18400:file.exit,$C:18900:toolbar.pick:project.exit_skip" 45 "c$t"
  printf '%s\n' "$6" > "$V1_OUT/sq-$t-q1.sql"; printf '%s\n' "$7" > "$V1_OUT/sq-$t-q2.sql"
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/sq-$t-q1.sql")" > "$V1_OUT/sq-$t-n1.txt" 2>&1
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/sq-$t-q2.sql")" > "$V1_OUT/sq-$t-n2.txt" 2>&1
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$8")" >/dev/null 2>&1
  expect "$t-a-section" "$V1_OUT/sq-$t-a.txt" "loaded=true dirty=false can_apply=false section=options rows=8"
  expect "$t-a-increment" "$V1_OUT/sq-$t-a.txt" "row|1||Increment|1|"
  expect "$t-a-restart-empty" "$V1_OUT/sq-$t-a.txt" "row|7||Restart with||"
  expect "$t-b-one-warn-stmt" "$V1_OUT/sq-$t-b.txt" "stmt|Warn|ALTER SEQUENCE $sc.nsqlt_seq INCREMENT BY 5 CYCLE RESTART WITH 100"
  expect_not "$t-b-nothing-blocked" "$V1_OUT/sq-$t-b.txt" "blocked|"
  expect "$t-c-reloaded-clean" "$V1_OUT/sq-$t-c.txt" "dirty=false can_apply=false section=options rows=8"
  expect "$t-c-increment-reread" "$V1_OUT/sq-$t-c.txt" "row|1||Increment|5|"
  expect "$t-c-cycle-reread" "$V1_OUT/sq-$t-c.txt" "row|5||Cycle|true|"
  expect_eq "$t-next-is-restart" "$(tail -1 "$V1_OUT/sq-$t-n1.txt" | tr -d '\r ')" "100"
  expect "$t-d-create" "$V1_OUT/sq-$t-d.txt" "CREATE SEQUENCE $sc.nsqlt_seq2 START WITH 1000 INCREMENT BY 10"
  expect "$t-e-created" "$V1_OUT/sq-$t-e.txt" "nsqlt_seq2 new=false loaded=true dirty=false"
  expect_eq "$t-new-next-is-start" "$(tail -1 "$V1_OUT/sq-$t-n2.txt" | tr -d '\r ')" "1000"
  expect_not "$t-no-panic" "$V1_OUT/sq-$t.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP SEQUENCE IF EXISTS nsqlt_seq;\nDROP SEQUENCE IF EXISTS nsqlt_seq2;\nCREATE SEQUENCE nsqlt_seq;\nSELECT nextval('nsqlt_seq');\nSELECT nextval('nsqlt_seq');\n" > "$V1_OUT/sq-pg-mk.sql"
  printf "DROP SEQUENCE IF EXISTS nsqlt_seq;\nDROP SEQUENCE IF EXISTS nsqlt_seq2;\n" > "$V1_OUT/sq-pg-rm.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/sq-pg-mk.sql" "SELECT nextval('nsqlt_seq') AS n;" "SELECT nextval('nsqlt_seq2') AS n;" "$V1_OUT/sq-pg-rm.sql"
  expect "pg-a-type" "$V1_OUT/sq-pg-a.txt" "row|0||Data type|bigint|"
  expect "pg-a-last" "$V1_OUT/sq-pg-a.txt" "row|6||Last value|2|"
fi
if [ -n "${NSQL_MSSQL_URL:-}" ]; then
  printf "DROP SEQUENCE IF EXISTS dbo.nsqlt_seq;\nGO\nDROP SEQUENCE IF EXISTS dbo.nsqlt_seq2;\nGO\nCREATE SEQUENCE dbo.nsqlt_seq AS bigint START WITH 1 INCREMENT BY 1;\nGO\nSELECT NEXT VALUE FOR dbo.nsqlt_seq;\nGO\n" > "$V1_OUT/sq-ms-mk.sql"
  printf "DROP SEQUENCE IF EXISTS dbo.nsqlt_seq;\nGO\nDROP SEQUENCE IF EXISTS dbo.nsqlt_seq2;\nGO\n" > "$V1_OUT/sq-ms-rm.sql"
  one ms "$NSQL_MSSQL_URL" mssql dbo "$V1_OUT/sq-ms-mk.sql" "SELECT NEXT VALUE FOR dbo.nsqlt_seq AS n;" "SELECT NEXT VALUE FOR dbo.nsqlt_seq2 AS n;" "$V1_OUT/sq-ms-rm.sql"
  expect "ms-a-type-create-only" "$V1_OUT/sq-ms-a.txt" "row|0||Data type|bigint|Can be set for a new sequence only"
fi
v1_done
