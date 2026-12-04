#!/usr/bin/env bash
# V1 tbledit-mycheck — MySQL · MariaDB의 체크 제약을 구조 편집기에서 고친다(T-528 · 12-05: 종전에는 이 방언들의 체크 제약이 편집기에
#   아예 없었다). **실서버**(시험용 컨테이너 · CI 서비스) — env가 없으면 SKIP. env = NSQL_MYSQL_URL · NSQL_MARIADB_URL 가운데 있는 것만.
#   a 열기 = 체크 제약 줄이 식과 함께 보인다 · 변경 없음
#   b 식을 고침 = 지우기(두 서버가 모두 받는 `DROP CONSTRAINT`) + 다시 만들기 문장
#   c 적용 뒤 다시 읽어도 깨끗 · 서버의 식이 바뀌어 있다
#   키·마우스 주입 0 · 격리 홈 · 임시 테이블 `nsqlt_myc`는 끝에 지운다.
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_MYSQL_URL:-}" ] && [ -z "${NSQL_MARIADB_URL:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_MYSQL_URL · NSQL_MARIADB_URL 없음(실서버 = 시험용 컨테이너 · 익명화)"; exit 0
fi
v1_home en
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/myc-*.txt "$V1_OUT"/myc-*.sql
W=$(v1_m "$V1_OUT")
C="@connected:@after"
one() { # $1 꼬리표 · $2 URL
  local t=$1 url=$2
  v1_cli conn add "c$t" "$url" -d mysql --no-prompt >/dev/null
  printf "DROP TABLE IF EXISTS nsqlt_myc;\nCREATE TABLE nsqlt_myc (id int NOT NULL PRIMARY KEY, qty int, CONSTRAINT nsqlt_myc_ck CHECK (qty > 0));\nSELECT DATABASE();\n" > "$V1_OUT/myc-$t-mk.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/myc-$t-mk.sql")" > "$V1_OUT/myc-$t-mk.txt" 2>&1
  local db; db=$(grep -A2 'DATABASE()' "$V1_OUT/myc-$t-mk.txt" | tail -1 | tr -d ' \r')
  printf "SELECT check_clause FROM information_schema.check_constraints WHERE constraint_schema = DATABASE() AND constraint_name = 'nsqlt_myc_ck';\n" > "$V1_OUT/myc-$t-q.sql"
  v1_gui "myc-$t" "$C:2500:tbledit.open:$db.nsqlt_myc,$C:4200:tbledit.notice_ok,$C:6300:tbledit.notice_ok,$C:8000:tbledit.section:keys,$C:8300:tbledit.dump:$W/myc-$t-a.txt,\
$C:8500:tbledit.set:0:3=qty > 5,$C:8800:tbledit.dump:$W/myc-$t-b.txt,$C:9000:tbledit.apply_now,$C:13500:tbledit.section:keys,$C:13800:tbledit.dump:$W/myc-$t-c.txt,\
$C:14200:file.exit,$C:14700:toolbar.pick:project.exit_skip" 40 "c$t"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/myc-$t-q.sql")" > "$V1_OUT/myc-$t-cli.txt" 2>&1
  printf 'DROP TABLE nsqlt_myc;\n' > "$V1_OUT/myc-$t-rm.sql"
  v1_cli run -c "c$t" --no-prompt "$(v1_m "$V1_OUT/myc-$t-rm.sql")" >/dev/null 2>&1
  expect "$t-a-check-row" "$V1_OUT/myc-$t-a.txt" "|nsqlt_myc_ck|CHECK|"
  expect "$t-a-clean" "$V1_OUT/myc-$t-a.txt" "dirty=false can_apply=false"
  expect "$t-b-drop" "$V1_OUT/myc-$t-b.txt" "DROP CONSTRAINT nsqlt_myc_ck"
  expect "$t-b-add" "$V1_OUT/myc-$t-b.txt" "ADD CONSTRAINT nsqlt_myc_ck CHECK (qty > 5)"
  expect "$t-c-reloaded-clean" "$V1_OUT/myc-$t-c.txt" "dirty=false can_apply=false"
  expect "$t-cli-new-clause" "$V1_OUT/myc-$t-cli.txt" "> 5"
  expect_not "$t-no-panic" "$V1_OUT/myc-$t.stderr" "panicked"
}
[ -n "${NSQL_MYSQL_URL:-}" ] && one my "$NSQL_MYSQL_URL"
[ -n "${NSQL_MARIADB_URL:-}" ] && one ma "$NSQL_MARIADB_URL"
v1_done
