#!/usr/bin/env bash
# V1 intel-two-accounts — 다른 계정이 읽은 메타의 객체는 완성 후보에서 숨기거나 "미확인"으로 표시한다(T-264 S5 · S7 · D-612 ④). **실서버** — env가 없으면 SKIP.
#   env = NSQL_ORACLE_PROFILE(계정 A = 먼저 접속 = 메타를 읽는 계정) · NSQL_ORACLE_PROFILE2(같은 서버 · 같은 DB 의 계정 B). 읽기만(카탈로그 조회 · 객체 없음).
#   `explorer.share_catalog=on`(한 칸 공유) — A 접속 → `connect:B` → 새 탭을 B 에 묶는다(`session.bind`).
#   h  기본(hide): B 탭의 `SELECT * FROM <A 스키마>.<머리>` 후보에 A 의 표가 없다
#   d  `intel.unverified_objects=dim`: 같은 자리에 A 의 표가 있고 그 줄에 "unverified" 표시
#   s  B 탭의 접두 없는 자리(`SELECT * FROM <머리>`)에는 B 자기 스키마의 표가 나온다(S2) — 메타 세션이 하나라 사전(dictionary) 요청이 끝난 뒤에야
#      B 스키마 버킷이 읽힌다(12-29 실측 46초 · journal §26) → 접속 뒤 `I2A_WAIT_MS`(기본 72000) 에 본다.
#   키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 즉시 삭제) · 운영(PRD) 표식 프로필은 SKIP · 스키마 · 표 이름이 든 산출물은 지운다(판정 줄에는 글자 수만).
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_ORACLE_PROFILE NSQL_ORACLE_PROFILE2
PA=$NSQL_ORACLE_PROFILE; PB=$NSQL_ORACLE_PROFILE2
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/i2a-*
C="@connected:@after"
val() { # $1 프로필 · $2 SQL(열 이름 v) → 첫 값
  printf '%s\n' "$2" > "$V1_OUT/i2a-q.sql"
  v1_cli run -c "$1" --no-prompt -f tsv "$W/i2a-q.sql" | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="v" || $1=="V" {f=1}' | tr -d '\r'
}
one() { # $1 꼬리표 · $2 추가 설정 줄
  local t=$1
  v1_home en 1
  v1_set "explorer.share_catalog=on"; [ -n "${2:-}" ] && v1_set "$2"
  if v1_cli conn list | awk -v a="$PA" -v b="$PB" '$1==a || $1==b {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
  UA=$(val "$PA" "SELECT USER AS v FROM dual;"); TA=$(val "$PA" "SELECT MIN(table_name) AS v FROM user_tables WHERE table_name NOT LIKE 'BIN\$%';")
  UB=$(val "$PB" "SELECT USER AS v FROM dual;"); TB=$(val "$PB" "SELECT MIN(table_name) AS v FROM user_tables WHERE table_name NOT LIKE 'BIN\$%';")
  if [ -z "$UA" ] || [ -z "$TA" ] || [ -z "$UB" ] || [ -z "$TB" ] || [ "$UA" = "$UB" ]; then v1_failmsg "$t-setup" "두 계정의 사용자 · 표 이름을 읽지 못했거나 같은 계정이다"; return 1; fi
  printf 'SELECT * FROM %s.%s' "$UA" "$(printf '%s' "$TA" | cut -c1-3)" > "$V1_OUT/i2a-$t-a.sql"
  printf 'SELECT * FROM %s' "$(printf '%s' "$TB" | cut -c1-3)" > "$V1_OUT/i2a-$t-b.sql"
  # 첫 호출이 버킷을 부르고 둘째 호출이 채워진 목록을 본다.
  v1_gui "i2a-$t" "$C:3000:connect:$PB,\
$C:9000:open:$W/i2a-$t-a.sql,$C:9500:session.bind:$PB,$C:10000:editor.caret:end,$C:10300:intel.probe,$C:15000:editor.caret:end,$C:15300:intel.probe,$C:16800:intel.dump:$W/i2a-$t-ca.txt,\
$C:17200:open:$W/i2a-$t-b.sql,$C:17700:session.bind:$PB,$C:18200:editor.caret:end,$C:18500:intel.probe,$C:${I2A_WAIT_MS:-72000}:editor.caret:end,$C:$(( ${I2A_WAIT_MS:-72000} + 300 )):intel.probe,$C:$(( ${I2A_WAIT_MS:-72000} + 3000 )):editor.caret:end,$C:$(( ${I2A_WAIT_MS:-72000} + 3300 )):intel.probe,$C:$(( ${I2A_WAIT_MS:-72000} + 4800 )):intel.dump:$W/i2a-$t-cb.txt,$C:$(( ${I2A_WAIT_MS:-72000} + 5000 )):status.dump:$W/i2a-$t-st.txt,\
$C:$(( ${I2A_WAIT_MS:-72000} + 5400 )):file.exit,$C:$(( ${I2A_WAIT_MS:-72000} + 5800 )):toolbar.pick:project.exit_skip" $(( ${I2A_WAIT_MS:-72000} / 1000 + 30 )) "$PA"
  expect_not "$t-no-panic" "$V1_OUT/i2a-$t.stderr" "panicked"
  [ -f "$V1_OUT/i2a-$t-ca.txt" ] && [ -f "$V1_OUT/i2a-$t-cb.txt" ] || { v1_failmsg "$t-dumps" "후보 덤프가 없다(둘째 접속 또는 탭 묶기 실패)"; return 1; }
  NA=$(grep -ciF -- "|$TA|" "$V1_OUT/i2a-$t-ca.txt"); NU=$(grep -iF -- "|$TA|" "$V1_OUT/i2a-$t-ca.txt" | grep -ci "unverified")
  NB=$(grep -ciF -- "|$TB|" "$V1_OUT/i2a-$t-cb.txt"); LA=$(grep -c . "$V1_OUT/i2a-$t-ca.txt")
  return 0
}
clean() { [ "${V1_KEEP_CAPTURE:-0}" = 1 ] || rm -f "$V1_OUT"/i2a-*-ca.txt "$V1_OUT"/i2a-*-cb.txt "$V1_OUT"/i2a-*.sql "$V1_OUT"/i2a-*-st.txt; rm -rf "$V1_HOME"; V1_HOME=""; }
if one hide ""; then
  expect_eq "h-other-account-table-hidden(후보 ${LA}줄)" "$NA" "0"
  [ "$NB" -ge 1 ] && v1_pass "s-own-schema-table-unqualified" || v1_failmsg "s-own-schema-table-unqualified" "B 자기 스키마의 표가 접두 없는 후보에 없다"
fi
clean
if one dim "intel.unverified_objects=dim"; then
  [ "$NA" -ge 1 ] && v1_pass "d-other-account-table-shown" || v1_failmsg "d-other-account-table-shown" "dim 인데 A 의 표가 후보에 없다(후보 ${LA}줄)"
  [ "$NU" -ge 1 ] && v1_pass "d-marked-unverified" || v1_failmsg "d-marked-unverified" "A 의 표 줄에 unverified 표시가 없다"
  [ "$NB" -ge 1 ] && v1_pass "d-own-schema-table-unqualified" || v1_failmsg "d-own-schema-table-unqualified" "B 자기 스키마의 표가 접두 없는 후보에 없다"
fi
clean
v1_done
