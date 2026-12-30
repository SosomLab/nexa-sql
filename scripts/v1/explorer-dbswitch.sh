#!/usr/bin/env bash
# V1 explorer-dbswitch — SQL Server DB 전환(T-275 D2 계측 · D3 보관)의 실서버 왕복 A → B → A → B. **실서버** — env가 없으면 SKIP.
#   env = NSQL_MSSQL_PROFILE(프로필 이름) · NSQL_MSSQL_DB2(같은 서버의 다른 DB 이름 = B · A는 프로필의 DB). 읽기만(USE · 카탈로그 조회 · 객체 없음).
#   a 전환마다 stderr `[meta] db-switch <DB> restored=… schemas_ms=… first_bucket_ms=… parked=…` 한 줄(NSQL_TRACE_META=1)
#   b 처음 가는 DB = restored=0 · 되돌아온 DB = restored=1(보관분에서 꺼냄 · `explorer.db_keep` 기본 4)
#   c explorer.stat 의 db_* 칸이 채워진다 · 패닉 0
#   d `explorer.db_keep=0` 이면 되돌아와도 restored=0(종전 = 비우고 다시)
#   키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 즉시 삭제) · 운영(PRD) 표식 프로필은 SKIP. 수치(ms)는 판정하지 않고 요약 줄로만 낸다.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE NSQL_MSSQL_DB2
P=$NSQL_MSSQL_PROFILE; B=$NSQL_MSSQL_DB2
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/dbsw-*
C="@connected:@after"
one() { # $1 꼬리표 · $2 추가 설정 줄(없으면 빈)
  local t=$1
  v1_home en 1
  [ -n "${2:-}" ] && v1_set "$2"
  if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
  printf 'SELECT DB_NAME() AS cur;\n' > "$V1_OUT/dbsw-cur.sql"
  A=$(v1_cli run -c "$P" --no-prompt -f tsv "$W/dbsw-cur.sql" | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="cur" {f=1}' | tr -d '\r')
  [ -n "$A" ] || { v1_failmsg "$t-current-db" "프로필의 현재 DB 를 읽지 못했다"; return; }
  printf 'USE [%s];\n' "$B" > "$V1_OUT/dbsw-b1.sql"; printf 'USE [%s];\n' "$A" > "$V1_OUT/dbsw-a.sql"; printf 'USE [%s];\n' "$B" > "$V1_OUT/dbsw-b2.sql"
  NSQL_TRACE_META=1 v1_gui "dbsw-$t" "$C:3000:explorer.expand:Tables,$C:6000:explorer.stat:$W/dbsw-$t-0.txt,\
$C:6500:open:$W/dbsw-b1.sql,$C:7000:run.all,$C:9000:explorer.expand:Tables,$C:12000:explorer.stat:$W/dbsw-$t-1.txt,\
$C:12500:open:$W/dbsw-a.sql,$C:13000:run.all,$C:15000:explorer.expand:Tables,$C:18000:explorer.stat:$W/dbsw-$t-2.txt,\
$C:18500:open:$W/dbsw-b2.sql,$C:19000:run.all,$C:21000:explorer.expand:Tables,$C:24000:explorer.stat:$W/dbsw-$t-3.txt,$C:24300:explorer.dump:$W/dbsw-$t-tree.txt,\
$C:24600:file.exit,$C:25000:toolbar.pick:project.exit_skip" 45 "$P"
  # 서버 · DB 이름은 산출물에서 가린다(익명화): A → APPDB_A · B → APPDB_B.
  grep -a '^\[meta\] db-switch' "$V1_OUT/dbsw-$t.stderr" | sed "s/db-switch $A /db-switch APPDB_A /; s/db-switch $B /db-switch APPDB_B /" > "$V1_OUT/dbsw-$t-lines.txt"
  expect_not "$t-no-panic" "$V1_OUT/dbsw-$t.stderr" "panicked"
}
one keep ""
L="$V1_OUT/dbsw-keep-lines.txt"
expect_eq "a-three-switch-lines" "$(grep -c . "$L")" "3"
expect_eq "b-first-visit-not-restored" "$(sed -n 1p "$L" | grep -o 'APPDB_B restored=[01]')" "APPDB_B restored=0"
expect_eq "b-return-restored(A)" "$(sed -n 2p "$L" | grep -o 'APPDB_A restored=[01]')" "APPDB_A restored=1"
expect_eq "b-return-restored(B)" "$(sed -n 3p "$L" | grep -o 'APPDB_B restored=[01]')" "APPDB_B restored=1"
expect "c-stat-has-db-columns" "$V1_OUT/dbsw-keep-3.txt" "db_"
echo "INFO $V1_NAME keep :: $(tr '\n' '|' < "$L" | sed 's/\[meta\] db-switch //g')"
one nokeep "explorer.db_keep=0"
L="$V1_OUT/dbsw-nokeep-lines.txt"
expect_eq "d-keep0-never-restored" "$(grep -c 'restored=1' "$L")" "0"
echo "INFO $V1_NAME nokeep :: $(tr '\n' '|' < "$L" | sed 's/\[meta\] db-switch //g')"
# e — Ctrl 링크 후보 메뉴가 열린 채 DB 가 바뀌면 메뉴가 닫힌다(T-275 (c) · 12-30): 같은 탭에서 `objlink.menu:<표>` → `run.all`(끝 문장 = USE B) → `objlink.pick:` 은 무동작
#     (로그에 `[objlink] pick` 없음) · 대조 = USE 없는 실행은 메뉴가 남아 pick 이 로그에 찍힌다. 표 이름 = 현재 스키마의 아무 표(읽기만 · 산출물은 끝에 지움).
v1_home en 1
printf 'SELECT TOP 1 t.name AS nm FROM sys.tables t WHERE t.schema_id = SCHEMA_ID() AND t.name NOT LIKE %s ORDER BY t.name;\n' "'%[^A-Za-z0-9_]%'" > "$V1_OUT/dbsw-t.sql"
T=$(v1_cli run -c "$P" --no-prompt -f tsv "$W/dbsw-t.sql" | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r')
if [ -z "$T" ]; then echo "SKIP $V1_NAME e-link-menu 현재 스키마에 표 없음"; else
  printf 'SELECT TOP 1 * FROM %s;\nUSE [%s];\n' "$T" "$B" > "$V1_OUT/dbsw-e-use.sql"
  printf 'SELECT TOP 1 * FROM %s;\nSELECT 1 AS x;\n' "$T" > "$V1_OUT/dbsw-e-ctl.sql"
  for k in use ctl; do
    v1_gui "dbsw-e-$k" "$C:1500:open:$W/dbsw-e-$k.sql,$C:7000:objlink.menu:$T,$C:7300:status.dump:$W/dbsw-e-$k-st.txt,$C:7600:run.all,$C:12000:objlink.pick:objlink.reveal,$C:13000:log.dump:$W/dbsw-e-$k-log.txt,$C:13300:file.exit,$C:13800:toolbar.pick:project.exit_skip" 40 "$P"
    expect_not "e-$k-no-panic" "$V1_OUT/dbsw-e-$k.stderr" "panicked"
    expect "e-$k-menu-opened" "$V1_OUT/dbsw-e-$k-st.txt" "ok=true"
  done
  expect_eq "e-db-switch-closes-link-menu(pick 무동작)" "$(grep -c '\[objlink\] pick id=objlink.reveal' "$V1_OUT/dbsw-e-use-log.txt" 2>/dev/null)" "0"
  expect_eq "e-control-menu-stays-without-switch" "$(grep -c '\[objlink\] pick id=objlink.reveal' "$V1_OUT/dbsw-e-ctl-log.txt" 2>/dev/null)" "1"
fi
rm -f "$V1_OUT"/dbsw-e-* "$V1_OUT"/dbsw-t.sql; rm -rf "$V1_HOME"; V1_HOME=""
v1_done
