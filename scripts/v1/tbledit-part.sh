#!/usr/bin/env bash
# V1 tbledit-part — 구조 편집기 2단계 파티션(docs/132 §7 · S-5). **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP.
#   env = NSQL_PG_URL(파티션 = 자식 테이블) · NSQL_MYSQL_URL(ADD/DROP PARTITION) 가운데 있는 것만.
#   a 파티션 방식 · 키 · 목록 · 경계가 읽힌다 b 추가 = Safe 문장 · 삭제 = Danger 문장(삭제가 맨 뒤)
#   c 적용 뒤 다시 읽은 목록 = 남은 것 + 새 것 · 다른 접속(CLI)에서 지운 파티션의 행만 사라졌고 새 파티션이 행을 받는다
#   키·마우스 주입 0 · 격리 홈 · 임시 테이블 `nsqlt_pt`(+ 파티션)는 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_PG_URL:-}" ] && [ -z "${NSQL_MYSQL_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_PG_URL · NSQL_MYSQL_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/pt-*.txt "$V1_OUT"/pt-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL · $3 방언 · $4 스키마 · $5 만들기 SQL 파일 · $6 새 파티션 이름 · $7 새 파티션 경계
  local t=$1 url=$2 d=$3 sc=$4
  v1_cli conn add "c$t" "$url" -d "$d" --no-prompt >/dev/null
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$5")" > "$V1_OUT/pt-$t-mk.txt" 2>&1
  v1_gui "pt-$t" "$C:2500:tbledit.open:$sc.nsqlt_pt,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:partitions,$C:8200:tbledit.dump:$W/pt-$t-a.txt,\
$C:8300:tbledit.set:0:1=changed,$C:8400:tbledit.dump:$W/pt-$t-l.txt,\
$C:8500:tbledit.add,$C:8600:tbledit.set:2:0=$6,$C:8700:tbledit.set:2:1=$7,$C:8800:tbledit.remove:0,$C:9000:tbledit.dump:$W/pt-$t-b.txt,\
$C:9200:tbledit.apply_now,$C:14500:tbledit.section:partitions,$C:14700:tbledit.dump:$W/pt-$t-c.txt,$C:15100:file.exit,$C:15600:toolbar.pick:project.exit_skip" 40 "c$t"
  printf 'SELECT COUNT(*) AS n FROM nsqlt_pt;\n' > "$V1_OUT/pt-$t-q1.sql"
  printf 'INSERT INTO nsqlt_pt (id, yr) VALUES (9, 2025);\nSELECT COUNT(*) AS n FROM nsqlt_pt WHERE yr = 2025;\n' > "$V1_OUT/pt-$t-q2.sql"
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/pt-$t-q1.sql")" > "$V1_OUT/pt-$t-left.txt" 2>&1
  v1_cli run -c "c$t" --no-prompt -f tsv "$(v1_m "$V1_OUT/pt-$t-q2.sql")" > "$V1_OUT/pt-$t-new.txt" 2>&1
  printf 'DROP TABLE nsqlt_pt;\n' > "$V1_OUT/pt-$t-rm.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/pt-$t-rm.sql")" >/dev/null 2>&1
  expect "$t-a-section" "$V1_OUT/pt-$t-a.txt" "loaded=true dirty=false can_apply=false section=partitions rows=2"
  expect "$t-l-bound-locked" "$V1_OUT/pt-$t-l.txt" "dirty=false can_apply=false section=partitions rows=2"
  expect_not "$t-b-nothing-blocked" "$V1_OUT/pt-$t-b.txt" "blocked|"
  expect "$t-b-drop-is-danger" "$V1_OUT/pt-$t-b.txt" "stmt|Danger|"
  expect "$t-c-reloaded-clean" "$V1_OUT/pt-$t-c.txt" "dirty=false can_apply=false section=partitions rows=2"
  expect "$t-c-new-partition" "$V1_OUT/pt-$t-c.txt" "|$6|"
  # 지운 파티션의 2행만 사라졌다(3 → 1) · 새 파티션이 2025년 행을 받는다.
  expect_eq "$t-rows-left" "$(tail -1 "$V1_OUT/pt-$t-left.txt" | tr -d '\r ')" "1"
  expect_eq "$t-new-partition-takes-rows" "$(tail -1 "$V1_OUT/pt-$t-new.txt" | tr -d '\r ')" "1"
  expect_not "$t-no-panic" "$V1_OUT/pt-$t.stderr" "panicked"
}
if [ -n "${NSQL_PG_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_pt;\nCREATE TABLE nsqlt_pt (id integer NOT NULL, yr integer NOT NULL) PARTITION BY RANGE (yr);\nCREATE TABLE nsqlt_pt_a PARTITION OF nsqlt_pt FOR VALUES FROM (2000) TO (2010);\nCREATE TABLE nsqlt_pt_b PARTITION OF nsqlt_pt FOR VALUES FROM (2010) TO (2020);\nINSERT INTO nsqlt_pt VALUES (1, 2001), (2, 2002), (3, 2015);\n" > "$V1_OUT/pt-pg-mk.sql"
  one pg "$NSQL_PG_URL" postgres public "$V1_OUT/pt-pg-mk.sql" nsqlt_pt_c "FOR VALUES FROM (2020) TO (2030)"
  expect "pg-a-bound" "$V1_OUT/pt-pg-a.txt" "row|0||nsqlt_pt_a|FOR VALUES FROM (2000) TO (2010)"
  expect "pg-b-add" "$V1_OUT/pt-pg-b.txt" "stmt|Safe|CREATE TABLE public.nsqlt_pt_c PARTITION OF public.nsqlt_pt FOR VALUES FROM (2020) TO (2030)"
  expect "pg-b-drop" "$V1_OUT/pt-pg-b.txt" "stmt|Danger|DROP TABLE public.nsqlt_pt_a"
fi
if [ -n "${NSQL_MYSQL_URL:-}" ]; then
  printf "DROP TABLE IF EXISTS nsqlt_pt;\nCREATE TABLE nsqlt_pt (id int NOT NULL, yr int NOT NULL) PARTITION BY RANGE (yr) (PARTITION p0 VALUES LESS THAN (2010), PARTITION p1 VALUES LESS THAN (2020));\nINSERT INTO nsqlt_pt VALUES (1, 2001), (2, 2002), (3, 2015);\n" > "$V1_OUT/pt-my-mk.sql"
  one my "$NSQL_MYSQL_URL" mysql nexa "$V1_OUT/pt-my-mk.sql" p2 "VALUES LESS THAN (2030)"
  expect "my-a-bound" "$V1_OUT/pt-my-a.txt" "row|0||p0|VALUES LESS THAN (2010)"
  expect "my-b-add" "$V1_OUT/pt-my-b.txt" "stmt|Safe|ALTER TABLE nexa.nsqlt_pt ADD PARTITION (PARTITION p2 VALUES LESS THAN (2030))"
  expect "my-b-drop" "$V1_OUT/pt-my-b.txt" "stmt|Danger|ALTER TABLE nexa.nsqlt_pt DROP PARTITION p0"
fi
v1_done
