#!/usr/bin/env bash
# explorer-samename-mssql.sh — SQL Server · 두 DB 에 같은 스키마.이름이 있을 때(T-599 · T-600 · D-613 ①).
#   A = 프로필의 현재 DB · B = 다른 DB(env NSQL_MSSQL_DB2). 임시 표 · 프로시저를 두 DB 에 같은 이름으로 만들고 끝에 지운다.
#   r1 다른 DB(B)의 표를 고르고 `obj.rows` = 막힘(`[otherdb] blocked rows` 1줄 · 탭 그대로 · 아무것도 실행 안 함)
#   r2 현재 DB(A)의 표를 고르고 `obj.rows` = 정상(3행 · blocked 0)
#   s1 A 의 프로시저 소스 열기 → B 의 같은 이름 소스 열기 = 새 탭(탭 +2 · 본문이 서로 다름) → A 것을 다시 열기 = 탭 그대로(T-514 중복 탭 방지 회귀)
#   ※ 라벨 경로의 `앞/` 은 데이터베이스 노드만 받는다 — 스키마 트리 모드에서는 라벨만 쓴다.
#   s1 히스토리 = 두 DB 의 같은 이름이 폴더 둘(줄기 다름) · B 것 탭의 서버 변경 확인이 B 의 소스와 견줌
#   s3 A 것 소스 열기 직후(응답 전) B 것 소스 열기 = 둘 다 열림(탭 +2)
#   s2 스키마 트리 모드(객체 db = 빈 글): 같은 프로시저를 두 번 열기 = 탭 +1 뿐
#   서버 · DB 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE NSQL_MSSQL_DB2
P=$NSQL_MSSQL_PROFILE; B=$NSQL_MSSQL_DB2
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/sn-*
v1_home en 1; v1_set "explorer.details=on"   # `obj.rows` 의 대상 = 상세 패널이 잡은 객체(패널이 꺼져 있으면 대상 없음)
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/sn-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/sn-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/sn-r.sql"; v1_cli run -c "$P" --no-prompt "$W/sn-r.sql" >/dev/null 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_SN$$"; R="NSQLT_SP$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
run "CREATE TABLE dbo.$T (id INT NOT NULL, name VARCHAR(10));
INSERT INTO dbo.$T VALUES (1, 'a1'), (2, 'a2'), (3, 'a3');"
run "CREATE PROCEDURE dbo.$R AS BEGIN SET NOCOUNT ON; SELECT 'BODY_IN_A' AS c; END"
run "USE [$B];
CREATE TABLE dbo.$T (id INT NOT NULL, name VARCHAR(10));
INSERT INTO dbo.$T VALUES (9, 'b9');"
run "USE [$B];
GO
CREATE PROCEDURE dbo.$R AS BEGIN SET NOCOUNT ON; SELECT 'BODY_IN_B' AS c; END
GO"
n_obj() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].sys.objects WHERE name IN ('$T', '$R')) AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].sys.objects WHERE name IN ('$T', '$R')) AS VARCHAR(5)) AS nm;"; }
expect_eq "setup-table-and-procedure-in-both-dbs" "$(n_obj)" "2/2"
blocked() { grep -ac "\[otherdb\] blocked${2:+ $2 }" "$V1_OUT/$1" 2>/dev/null; }
ntabs() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ac '|unsaved='; }
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
PROCS() { echo "$C:$2:explorer.expand:$1/Programmability,$C:$(($2 + 1500)):explorer.expand:$1/Programmability/Stored Procedures,$C:$(($2 + 2000)):explorer.expand:$1/Stored Procedures"; }
# r1 — 다른 DB 의 표: 행 조회 막힘
v1_gui sn-r1 "$C:3000:explorer.expand:$B,$C:5500:explorer.expand:$B/Tables,$C:9000:explorer.select:$B/dbo.$T,$C:9300:explorer.selpath:$W/sn-r1-sel.txt,$C:9500:tabs.dump:$W/sn-r1-t0.txt,$C:9700:obj.rows,$C:12500:tabs.dump:$W/sn-r1-t1.txt,$C:12700:grid.dump:$W/sn-r1-grid.txt,$C:12900:log.dump:$W/sn-r1-log.txt,$(X 13200)" 40 "$P"
expect_not r1-no-panic "$V1_OUT/sn-r1.stderr" "panicked"
expect r1-other-db-table-selected "$V1_OUT/sn-r1-sel.txt" "$T"
expect_eq "r1-rows-blocked-one-line" "$(blocked sn-r1-log.txt rows)" "1"
expect_eq "r1-no-new-tab" "$(ntabs sn-r1-t1.txt)" "$(ntabs sn-r1-t0.txt)"
expect_not r1-nothing-fetched "$V1_OUT/sn-r1-grid.txt" "b9"
expect_not r1-not-read-from-current-db "$V1_OUT/sn-r1-grid.txt" "a1"
# r2 — 현재 DB 의 표: 정상
v1_gui sn-r2 "$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:6800:explorer.selpath:$W/sn-r2-sel.txt,$C:7000:obj.rows,$C:10500:grid.dump:$W/sn-r2-grid.txt,$C:10700:log.dump:$W/sn-r2-log.txt,$(X 11000)" 40 "$P"
expect_not r2-no-panic "$V1_OUT/sn-r2.stderr" "panicked"
expect r2-current-db-table-selected "$V1_OUT/sn-r2-sel.txt" "$T"
expect_eq "r2-not-blocked" "$(blocked sn-r2-log.txt)" "0"
expect r2-rows-of-current-db "$V1_OUT/sn-r2-grid.txt" "a1"
expect r2-rows-three "$V1_OUT/sn-r2-grid.txt" "a3"
expect_not r2-not-the-other-db-rows "$V1_OUT/sn-r2-grid.txt" "b9"
# s1 — 같은 이름의 프로시저: A 소스 → B 소스 = 새 탭 · A 다시 = 그대로
v1_gui sn-s1 "$(PROCS "$A" 3000),$C:6000:explorer.expand:$B,$(PROCS "$B" 8500),$C:12000:tabs.dump:$W/sn-s1-t0.txt,$C:12200:explorer.select:$A/dbo.$R,$C:12400:explorer.selpath:$W/sn-s1-selA.txt,$C:12600:obj.source,$C:16000:tabs.dump:$W/sn-s1-t1.txt,$C:16200:editor.dump:$W/sn-s1-bodyA.txt,$C:16400:explorer.select:$B/dbo.$R,$C:16600:explorer.selpath:$W/sn-s1-selB.txt,$C:16800:obj.source,$C:20500:tabs.dump:$W/sn-s1-t2.txt,$C:20700:editor.dump:$W/sn-s1-bodyB.txt,$C:20900:explorer.select:$A/dbo.$R,$C:21100:obj.source,$C:24500:tabs.dump:$W/sn-s1-t3.txt,$C:24700:editor.dump:$W/sn-s1-bodyA2.txt,$C:24900:explorer.select:$B/dbo.$R,$C:25100:obj.source,$C:28500:tabs.dump:$W/sn-s1-t4.txt,$C:28700:log.dump:$W/sn-s1-log.txt,$C:28900:edit.history_check,$C:32000:status.dump:$W/sn-s1-hc.txt,$C:32200:editor.dump:$W/sn-s1-hcbody.txt,$(X 32500)" 65 "$P"
expect_not s1-no-panic "$V1_OUT/sn-s1.stderr" "panicked"
expect s1-procedure-of-a-selected "$V1_OUT/sn-s1-selA.txt" "$R"
expect s1-procedure-of-b-selected "$V1_OUT/sn-s1-selB.txt" "$R"
N0=$(ntabs sn-s1-t0.txt)
expect_eq "s1-source-of-a-opens-a-tab" "$(ntabs sn-s1-t1.txt)" "$((N0 + 1))"
expect s1-first-tab-holds-body-of-a "$V1_OUT/sn-s1-bodyA.txt" "BODY_IN_A"
expect_eq "s1-same-name-in-other-db-opens-new-tab" "$(ntabs sn-s1-t2.txt)" "$((N0 + 2))"
expect s1-second-tab-holds-body-of-b "$V1_OUT/sn-s1-bodyB.txt" "BODY_IN_B"
expect_not s1-second-tab-is-not-body-of-a "$V1_OUT/sn-s1-bodyB.txt" "BODY_IN_A"
expect_eq "s1-reopen-a-keeps-tab-count" "$(ntabs sn-s1-t3.txt)" "$((N0 + 2))"
expect s1-reopen-a-shows-body-of-a "$V1_OUT/sn-s1-bodyA2.txt" "BODY_IN_A"
expect_eq "s1-reopen-b-keeps-tab-count" "$(ntabs sn-s1-t4.txt)" "$((N0 + 2))"
# 히스토리(T-600 · 12-31): 두 DB 의 같은 이름 = 폴더 둘 · 줄기가 다름(프로필 DB 것 = 종전 꼴 · 다른 DB 것 = `<프로필>_<DB>_<스키마>.<이름>_<종류>`) ·
#   B 것 탭에서 서버 변경 확인 = B 의 소스와 견줌(세션의 현재 DB 는 A 그대로 — A 것과 견주면 본문이 달라 "changed" 가 된다).
hdirs() { find "$V1_HOME/history" -type f -name '*.sql' 2>/dev/null | grep -F "$R" | sed 's#/[^/]*$##' | sort -u; }
expect_eq "s1-history-two-folders-for-same-name" "$(hdirs | grep -c .)" "2"
expect_eq "s1-history-other-db-stem-has-db(<프로필>_<DB>@<스키마>.<이름> 폴더 수)" "$(hdirs | grep -c -F "/${P}_${B}@dbo.$R")" "1"
expect_eq "s1-history-profile-db-stem-unchanged(<프로필>_<스키마>.<이름> 폴더 수)" "$(hdirs | grep -c -F "/${P}_dbo.$R")" "1"
expect "s1-history-check-on-b-tab-compares-with-b" "$V1_OUT/sn-s1-hc.txt" "server source unchanged since"
expect "s1-history-check-tab-is-b" "$V1_OUT/sn-s1-hcbody.txt" "BODY_IN_B"
echo "INFO $V1_NAME s1 히스토리 폴더 = $(hdirs | sed "s#$V1_HOME/history/##; s/$B/APPDB_B/g; s/$A/APPDB_A/g; s/$P/<profile>/g; s/$R/<R>/g" | tr '\n' ';' | cut -c1-260) · 확인 뒤 상태줄 = $(head -1 "$V1_OUT/sn-s1-hc.txt" 2>/dev/null | tr -d '\r' | sed "s/$B/APPDB_B/g; s/$A/APPDB_A/g; s/$R/<R>/g" | cut -c1-120)"
# s3 — A 것 소스 열기 직후(응답 전 · 간격 0) B 의 같은 이름 소스 열기 = 둘 다 열림(진행 중 요청 중복 판정이 DB 까지 봄)
v1_gui sn-s3 "$(PROCS "$A" 3000),$C:6000:explorer.expand:$B,$(PROCS "$B" 8500),$C:12000:tabs.dump:$W/sn-s3-t0.txt,$C:12200:explorer.select:$A/dbo.$R,$C:12200:obj.source,$C:12200:explorer.select:$B/dbo.$R,$C:12200:obj.source,$C:17000:tabs.dump:$W/sn-s3-t1.txt,$C:17200:editor.dump:$W/sn-s3-body1.txt,$C:17400:tab.prev,$C:17700:editor.dump:$W/sn-s3-body2.txt,$(X 18000)" 50 "$P"
expect_not s3-no-panic "$V1_OUT/sn-s3.stderr" "panicked"
expect_eq "s3-back-to-back-opens-both" "$(ntabs sn-s3-t1.txt)" "$(( $(ntabs sn-s3-t0.txt) + 2 ))"
cat "$V1_OUT/sn-s3-body1.txt" "$V1_OUT/sn-s3-body2.txt" > "$V1_OUT/sn-s3-both.txt" 2>/dev/null
expect s3-one-tab-holds-body-of-a "$V1_OUT/sn-s3-both.txt" "BODY_IN_A"
expect s3-one-tab-holds-body-of-b "$V1_OUT/sn-s3-both.txt" "BODY_IN_B"
# f5 — 다른 DB(B)에서 연 소스 탭에서 F5(`run.all` = 본문 실행 · 객체 탭에는 "다시 읽기" 명령이 따로 없다) · 세션은 A 그대로:
#   A 의 같은 이름 프로시저가 B 의 본문으로 바뀌면 FAIL(다른 DB 의 소스가 세션 DB 에 컴파일됨) — 막히거나 B 에서 돌면 통과. 판정 = 서버의 두 정의.
def_of() { q "SELECT CASE WHEN m.definition LIKE '%BODY_IN_A%' THEN 'A' WHEN m.definition LIKE '%BODY_IN_B%' THEN 'B' ELSE '?' END AS nm FROM [$1].sys.sql_modules m JOIN [$1].sys.objects o ON o.object_id = m.object_id WHERE o.name = '$R' AND SCHEMA_NAME(o.schema_id) = 'dbo';"; }
expect_eq "f5-before(A 정의/B 정의)" "$(def_of "$A")/$(def_of "$B")" "A/B"
v1_gui sn-f5 "$(PROCS "$A" 3000),$C:6000:explorer.expand:$B,$(PROCS "$B" 8500),$C:12200:explorer.select:$B/dbo.$R,$C:12600:obj.source,$C:16200:editor.dump:$W/sn-f5-body.txt,$C:16400:run.all,$C:20500:status.dump:$W/sn-f5-s.txt,$C:20600:log.dump:$W/sn-f5-log.txt,$(X 21000)" 50 "$P"
expect_not f5-no-panic "$V1_OUT/sn-f5.stderr" "panicked"
expect f5-tab-holds-body-of-b "$V1_OUT/sn-f5-body.txt" "BODY_IN_B"
echo "INFO $V1_NAME f5 실행 뒤 상태줄 = $(head -1 "$V1_OUT/sn-f5-s.txt" 2>/dev/null | tr -d '\r' | sed "s/$B/APPDB_B/g; s/$A/APPDB_A/g; s/$R/<R>/g" | cut -c1-140) · 차단 줄 $(grep -ac '\[otherdb\] blocked' "$V1_OUT/sn-f5-log.txt" 2>/dev/null) · 뒤 정의 = A:$(def_of "$A") B:$(def_of "$B")"
expect_eq "f5-run-on-other-db-source-tab-does-not-overwrite-session-db-object(A 정의/B 정의)" "$(def_of "$A")/$(def_of "$B")" "A/B"
[ "$(def_of "$A")" = "A" ] || run "ALTER PROCEDURE dbo.$R AS BEGIN SET NOCOUNT ON; SELECT 'BODY_IN_A' AS c; END"
# h1 — 히스토리 줄기 충돌(12-31 · T-600 볼 거리): 줄기 = `<프로필>_<스키마>.<이름>_<종류>` 이고 다른 DB 는 스키마 자리에 `<DB>.<스키마>` 를 넣은 뒤
#   이름에 못 쓰는 글자(`.`)를 `_` 로 바꾼다 → 프로필 DB(A)의 스키마 `<B>_dbo` 안 객체와 다른 DB(B)의 `dbo` 안 같은 이름 객체가 같은 폴더가 되는가.
#   임시 스키마 `[<B>_dbo]` 를 A 에 만들고(끝에 지움) 그 안의 같은 이름 프로시저 소스를 연다 — s1 이 남긴 폴더 둘에 하나가 더 생기면 구분됨(3) · 그대로면 겹침(2).
HS="${B}_dbo"
run "CREATE SCHEMA [$HS]"
run "CREATE PROCEDURE [$HS].$R AS BEGIN SET NOCOUNT ON; SELECT 'BODY_IN_A2' AS c; END"
if [ "$(q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.procedures p JOIN sys.schemas s ON s.schema_id = p.schema_id WHERE p.name = '$R' AND s.name = '$HS';")" != "1" ]; then
  echo "SKIP $V1_NAME h1 판정 불가 — 임시 스키마 · 프로시저를 만들지 못함(권한)"
else
  H0=$(hdirs | grep -c .)
  v1_gui sn-h1 "$(PROCS "$A" 3000),$C:7000:explorer.select:$A/$HS.$R,$C:7200:explorer.selpath:$W/sn-h1-sel.txt,$C:7400:obj.source,$C:11000:editor.dump:$W/sn-h1-body.txt,$C:11200:edit.history_check,$C:14500:status.dump:$W/sn-h1-hc.txt,$(X 15000)" 45 "$P"
  expect_not h1-no-panic "$V1_OUT/sn-h1.stderr" "panicked"
  expect h1-source-of-the-schema-object-opened "$V1_OUT/sn-h1-body.txt" "BODY_IN_A2"
  HF=$(hdirs | grep -F "_${B}@dbo.$R" | head -1); HA=$(hdirs | grep -F "/${P}_${B}_dbo.$R" | head -1)
  echo "INFO $V1_NAME h1 폴더 수 $H0 → $(hdirs | grep -c .) · 다른 DB 폴더(<프로필>_<B>@dbo.<R>) 안 = B 것 $(grep -l BODY_IN_B "$HF"/*.sql 2>/dev/null | wc -l | tr -d ' ') 파일 · A 의 <B>_dbo 것 $(grep -l BODY_IN_A2 "$HF"/*.sql 2>/dev/null | wc -l | tr -d ' ') 파일 ‖ 프로필 DB 폴더(<프로필>_<B>_dbo.<R>) 안 = A 의 <B>_dbo 것 $(grep -l BODY_IN_A2 "$HA"/*.sql 2>/dev/null | wc -l | tr -d ' ') 파일 · B 것 $(grep -l BODY_IN_B "$HA"/*.sql 2>/dev/null | wc -l | tr -d ' ') 파일 · 확인 뒤 상태줄 = $(head -1 "$V1_OUT/sn-h1-hc.txt" 2>/dev/null | tr -d '\r' | sed "s/$B/APPDB_B/g; s/$A/APPDB_A/g; s/$R/<R>/g" | cut -c1-100)"
  #   12-31 아침 실측 = 겹쳤다(구분자 `_`) → 다른 DB 는 `<DB>@<스키마>` 로 바뀜(`@` 은 이름 정리 함수가 내지 않는 글자) = 폴더 따로 · 서로의 파일이 섞이지 않는다.
  [ -n "$HF" ] && [ -n "$HA" ] && expect_eq "h1-folders-hold-only-their-own-object(B 폴더의 A2 파일/A 폴더의 B 파일)" "$(grep -l BODY_IN_A2 "$HF"/*.sql 2>/dev/null | wc -l | tr -d ' ')/$(grep -l BODY_IN_B "$HA"/*.sql 2>/dev/null | wc -l | tr -d ' ')" "0/0"
  if [ "$(hdirs | grep -c .)" = "$((H0 + 1))" ]; then v1_pass "h1-history-stem-does-not-collide"; else echo "KNOWN $V1_NAME h1-history-stem-collides — A 의 <B>_dbo.<R> 과 B 의 dbo.<R> 이 한 히스토리 폴더(폴더 수 $H0 → $(hdirs | grep -c .) · backups::object_stem 의 구분자)"; fi
fi
run "IF OBJECT_ID('[$HS].$R') IS NOT NULL DROP PROCEDURE [$HS].$R"
run "IF SCHEMA_ID('$HS') IS NOT NULL DROP SCHEMA [$HS]"
expect_eq "h1-cleanup-no-temp-schema-left" "$(q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.schemas WHERE name = '$HS';")" "0"
# s2 — 스키마 트리 모드(객체의 db = 빈 글): 같은 것을 두 번 열어도 탭 하나
rm -rf "$V1_HOME"; v1_home en 1; v1_set "explorer.mssql_tree=schema" "explorer.details=on"
v1_gui sn-s2 "$C:3000:explorer.expand:dbo,$C:5500:explorer.expand:Stored Procedures,$C:8000:explorer.dump:$W/sn-s2-ex.txt,$C:8200:tabs.dump:$W/sn-s2-t0.txt,$C:8400:explorer.select:dbo.$R,$C:8500:explorer.select:$R,$C:8700:explorer.selpath:$W/sn-s2-sel.txt,$C:8900:obj.source,$C:12500:tabs.dump:$W/sn-s2-t1.txt,$C:12700:explorer.select:dbo.$R,$C:12800:explorer.select:$R,$C:13000:obj.source,$C:16500:tabs.dump:$W/sn-s2-t2.txt,$C:16700:editor.dump:$W/sn-s2-body.txt,$(X 17000)" 45 "$P"
expect_not s2-no-panic "$V1_OUT/sn-s2.stderr" "panicked"
expect s2-procedure-selected "$V1_OUT/sn-s2-sel.txt" "$R"
N0=$(ntabs sn-s2-t0.txt)
expect_eq "s2-source-opens-a-tab" "$(ntabs sn-s2-t1.txt)" "$((N0 + 1))"
expect_eq "s2-reopen-keeps-tab-count" "$(ntabs sn-s2-t2.txt)" "$((N0 + 1))"
expect s2-body-of-session-db "$V1_OUT/sn-s2-body.txt" "BODY_IN_A"
# 정리
run "DROP PROCEDURE dbo.$R; DROP TABLE dbo.$T;"
run "USE [$B];
DROP PROCEDURE dbo.$R; DROP TABLE dbo.$T;"
expect_eq "cleanup-no-temp-object-left" "$(n_obj)" "0/0"
[ -z "${V1_KEEP:-}" ] && rm -f "$V1_OUT"/sn-*
v1_done
