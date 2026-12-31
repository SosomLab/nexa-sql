#!/usr/bin/env bash
# V1 tab-unit-race-mssql — SQL Server **실서버**: 탭 작업 단위(탭마다 기억한 DB)를 되돌리는 요청의 응답 전에 그리드 적용 · 이어 받기가 나가면
#   앞 탭의 DB 에서 도는가(T-601 · 12-31 · 재현 장면). env 가 없으면 SKIP. 판정 = **다른 DB 의 행이 바뀌면 FAIL** · 12-31 에 재현된 읽기 쪽 둘(같은 탭 USE 뒤 이어 받기 · 내보내기가 지금 DB 로 다시 질의)은 재질의 차단(`[otherdb] blocked requery-fetch|requery-export`)으로 막힌다
#   · 나머지는 INFO 로 관측값을 적는다(재현 여부를 가르는 장면).
#   env = NSQL_MSSQL_PROFILE(프로필 이름) · NSQL_MSSQL_DB2(같은 서버의 다른 DB = B · A 는 프로필의 DB · 두 DB 모두 표를 만들 권한).
#   임시 표 `NSQLT_TU<pid>`(id PK · name · 500행 · A 값 a<n> · B 값 b<n>) — 끝에 둘 다 지움(남은 수 0 판정). 키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 삭제).
#   a<g> A 탭(SELECT · 셀 고침) → B 탭(USE B 를 돌린 탭)으로 갔다가 g ms 뒤 A 탭으로 돌아와 다시 g ms 뒤 저장(g = 0 · 20 · 50) → B 의 값 불변 · 그 뒤 A 탭의 DB_NAME()
#   b1 A 탭에서 첫 페이지만 받은 뒤 같은 탭에서 새 결과 탭으로 `USE B` → 나머지 이어 받기 → 덧붙은 행이 B 것인가
#   내보내기도 같이 본다(그리드에 보이는 행과 같은 DB 의 것인가 — 12-31 첫 실행에서 b1 의 내보내기가 B 의 120행을 냄 = 내보내기가 지금 DB 로 다시 질의)
#   b2 A 탭 첫 페이지 → B 탭에서 `USE B` → A 탭으로 돌아온 30 ms 뒤 나머지 이어 받기 → 덧붙은 행이 B 것인가
#   서버 · DB 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE NSQL_MSSQL_DB2
P=$NSQL_MSSQL_PROFILE; B=$NSQL_MSSQL_DB2
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/tu-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/tu-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/tu-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/tu-r.sql"; v1_cli run -c "$P" --no-prompt "$W/tu-r.sql" >/dev/null 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_TU$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
N="(SELECT TOP 500 ROW_NUMBER() OVER (ORDER BY (SELECT 1)) AS n FROM sys.all_objects) x"
reset() { run "IF OBJECT_ID('[$A].dbo.$T') IS NOT NULL DROP TABLE [$A].dbo.$T;
IF OBJECT_ID('[$B].dbo.$T') IS NOT NULL DROP TABLE [$B].dbo.$T;
CREATE TABLE [$A].dbo.$T (id INT NOT NULL PRIMARY KEY, name VARCHAR(10));
CREATE TABLE [$B].dbo.$T (id INT NOT NULL PRIMARY KEY, name VARCHAR(10));
INSERT INTO [$A].dbo.$T SELECT n, 'a' + CAST(n AS VARCHAR(5)) FROM $N;
INSERT INTO [$B].dbo.$T SELECT n, 'b' + CAST(n AS VARCHAR(5)) FROM $N;"; }
vals() { q "SELECT ISNULL((SELECT name FROM [$A].dbo.$T WHERE id = 1), '-') + '/' + ISNULL((SELECT name FROM [$B].dbo.$T WHERE id = 1), '-') AS nm;"; }
left() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].sys.tables WHERE name = '$T') AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].sys.tables WHERE name = '$T') AS VARCHAR(5)) AS nm;"; }
known() { if [ "$2" = "$3" ]; then echo "  PASS $V1_NAME $1"; else echo "KNOWN $V1_NAME $1 :: 기대 '$3' · 실제 '$2'(알려진 차이 · 고쳐지면 PASS 로 바뀐다)"; fi; }
bk() { grep -ac "\[otherdb\] blocked $2 " "$V1_OUT/$1" 2>/dev/null; }
blocked() { grep -ac "\[otherdb\] blocked" "$V1_OUT/$1" 2>/dev/null; }
dirty() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ao 'dirty=[a-z]*' | head -1; }
rows() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ao '^rows=[0-9]*' | head -1; }
cnt() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ac "^[0-9]*,\"\\{0,1\\}$2[0-9]"; }   # 내보낸 CSV 에서 name 이 a<n> / b<n> 인 행 수
gcnt() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ac "^[0-9]*|[A-Za-z]*|[0-9]*|$2[0-9]"; }   # 그리드 덤프의 행 줄에서 name 이 a<n> / b<n> 인 행 수
anon() { tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-140; }
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
L1="SELECT * FROM dbo.$T;"
printf '%s\nSELECT DB_NAME() AS nm;\nUSE [%s];\n' "$L1" "$B" > "$V1_OUT/tu-a.sql"       # 줄 1 SELECT · 줄 2 DB_NAME() · 줄 3 USE B
printf 'USE [%s];\n' "$B" > "$V1_OUT/tu-b.sql"
I2=$(( ${#L1} + 2 )); I3=$(( ${#L1} + 1 + 24 + 2 ))
reset; expect_eq "setup-two-tables(id 1 값 A/B)" "$(vals)" "a1/b1"
# a — 탭을 빨리 오간 직후 저장
for g in 0 20 50; do
  reset
  v1_gui tu-a$g "$C:1500:open:$W/tu-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:5500:open:$W/tu-b.sql,$C:6200:editor.caret:0,$C:6500:run.statement,$C:8500:tab.prev,$C:10000:grid.edit.set:0;1;zz,$C:10300:grid.dump:$W/tu-a$g-g1.txt,$C:11000:tab.next,$C:$((11000 + g)):tab.prev,$C:$((11000 + g + g)):grid.dump:$W/tu-a$g-g2.txt,$C:$((11000 + g + g)):grid.edit.cmd:row.save,$C:14000:status.dump:$W/tu-a$g-s3.txt,$C:14200:grid.dump:$W/tu-a$g-g3.txt,$C:14400:log.dump:$W/tu-a$g-log.txt,$C:14600:editor.caret:$I2,$C:14900:run.statement,$C:17500:grid.export:$W/tu-a$g-db.csv,$(X 18500)" 50 "$P"
  expect_not "a$g-no-panic" "$V1_OUT/tu-a$g.stderr" "panicked"
  expect_eq "a$g-edit-made-on-tab-A" "$(dirty tu-a$g-g1.txt)" "dirty=true"
  expect_eq "a$g-grid-kept-after-round-trip" "$(dirty tu-a$g-g2.txt)" "dirty=true"
  v=$(vals)
  case "$v" in zz/b1|a1/b1) echo "  PASS $V1_NAME a$g-other-db-row-untouched(값 A/B = $v)" ;; *) v1_failmsg "a$g-other-db-row-untouched" "값 A/B = '$v' — B 의 행이 바뀌었거나 읽지 못함" ;; esac
  echo "INFO $V1_NAME a$g 값 A/B=$v · 저장 뒤 $(dirty tu-a$g-g3.txt) · blocked=$(blocked tu-a$g-log.txt) · 상태줄=$(head -1 "$V1_OUT/tu-a$g-s3.txt" 2>/dev/null | anon) · 돌아온 A 탭의 DB_NAME()=$(tr -d '\r' < "$V1_OUT/tu-a$g-db.csv" 2>/dev/null | sed -n 2p | anon)"
done
# b1 — 같은 탭 · 새 결과 탭으로 USE B → 나머지 이어 받기(자동 이어 받기를 꺼 첫 페이지만 받은 채로)
v1_set "grid.auto_fetch=off"
reset
v1_gui tu-b1 "$C:1500:open:$W/tu-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:5500:grid.dump:$W/tu-b1-g1.txt,$C:5700:editor.caret:$I3,$C:6000:run.statement_new_tab,$C:8500:grid.dump:$W/tu-b1-g2.txt,$C:8700:grid.fetch_all,$C:12500:grid.dump:$W/tu-b1-g3.txt,$C:12700:status.dump:$W/tu-b1-s3.txt,$C:12900:grid.export:$W/tu-b1.csv,$C:14500:log.dump:$W/tu-b1-log.txt,$(X 15000)" 45 "$P"
expect_not b1-no-panic "$V1_OUT/tu-b1.stderr" "panicked"
F1=$(rows tu-b1-g1.txt); [ -n "$F1" ] && [ "$F1" != "rows=500" ] && [ "$F1" != "rows=0" ] && echo "  PASS $V1_NAME b1-first-page-only($F1)" || v1_failmsg b1-first-page-only "첫 페이지만 받은 상태가 아님: '$F1'"
expect_eq "b1-fetched-rows-not-from-other-db(그리드)" "$(gcnt tu-b1-g3.txt b)" "0"
expect_eq "b1-grid-keeps-first-page-of-own-db(행 · a 수)" "$(rows tu-b1-g3.txt)/$(gcnt tu-b1-g3.txt a)" "$F1/200"
expect_eq "b1-fetch-blocked-logged" "$([ "$(bk tu-b1-log.txt requery-fetch)" -ge 1 ] && echo yes)" "yes"
expect_eq "b1-export-not-from-other-db(내보내기 = 그리드와 같은 DB)" "$(cnt tu-b1.csv b)" "0"
# 내보내기도 막힌다 = 파일이 생기지 않는다. 로그 줄 = 종전에는 상태줄 문구가 이미 같은 안내일 때(앞의 이어 받기 차단 직후) 다시 적지 않았다 →
#   516b948d(01-01): 내보내기는 상태줄 글이 같아도 로그 줄(`[otherdb] blocked requery-export`)을 낸다.
expect_eq "b1-export-blocked-no-file" "$([ -s "$V1_OUT/tu-b1.csv" ] && echo file || echo none)" "none"
expect_eq "b1-export-blocked-logged" "$([ "$(bk tu-b1-log.txt requery-export)" -ge 1 ] && echo yes)" "yes"
echo "INFO $V1_NAME b1 차단 로그 = fetch $(bk tu-b1-log.txt requery-fetch) · export $(bk tu-b1-log.txt requery-export)"
echo "INFO $V1_NAME b1 USE 뒤 $(rows tu-b1-g2.txt) · 이어 받은 뒤 $(rows tu-b1-g3.txt) · 그리드 행 a=$(gcnt tu-b1-g3.txt a) b=$(gcnt tu-b1-g3.txt b) · 내보낸 행 a=$(cnt tu-b1.csv a) b=$(cnt tu-b1.csv b) · blocked=$(blocked tu-b1-log.txt) · 상태줄=$(head -1 "$V1_OUT/tu-b1-s3.txt" 2>/dev/null | anon)"
# b2 — 다른 탭에서 USE B → 돌아오자마자 나머지 이어 받기
reset
v1_gui tu-b2 "$C:1500:open:$W/tu-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:5500:grid.dump:$W/tu-b2-g1.txt,$C:5700:open:$W/tu-b.sql,$C:6400:editor.caret:0,$C:6700:run.statement,$C:9000:tab.prev,$C:9030:grid.dump:$W/tu-b2-g2.txt,$C:9030:grid.fetch_all,$C:13000:grid.dump:$W/tu-b2-g3.txt,$C:13200:status.dump:$W/tu-b2-s3.txt,$C:13400:grid.export:$W/tu-b2.csv,$C:15000:log.dump:$W/tu-b2-log.txt,$(X 15500)" 45 "$P"
expect_not b2-no-panic "$V1_OUT/tu-b2.stderr" "panicked"
F2=$(rows tu-b2-g1.txt); [ -n "$F2" ] && [ "$F2" != "rows=500" ] && [ "$F2" != "rows=0" ] && echo "  PASS $V1_NAME b2-first-page-only($F2)" || v1_failmsg b2-first-page-only "첫 페이지만 받은 상태가 아님: '$F2'"
expect_eq "b2-fetched-rows-not-from-other-db(그리드)" "$(gcnt tu-b2-g3.txt b)" "0"
expect_eq "b2-export-not-from-other-db" "$(cnt tu-b2.csv b)" "0"
expect_eq "b2-not-over-blocked(같은 DB 의 이어 받기 · 내보내기 = 전부 받음 · 차단 0)" "$(rows tu-b2-g3.txt)/$(cnt tu-b2.csv a)/$(blocked tu-b2-log.txt)" "rows=500/500/0"
echo "INFO $V1_NAME b2 돌아온 직후 $(rows tu-b2-g2.txt) · 이어 받은 뒤 $(rows tu-b2-g3.txt) · 그리드 행 a=$(gcnt tu-b2-g3.txt a) b=$(gcnt tu-b2-g3.txt b) · 내보낸 행 a=$(cnt tu-b2.csv a) b=$(cnt tu-b2.csv b) · blocked=$(blocked tu-b2-log.txt) · 상태줄=$(head -1 "$V1_OUT/tu-b2-s3.txt" 2>/dev/null | anon)"
# c — 값 목록 서버 읽기 · 건수 세기의 재질의 차단(T-601 · 12-31 · 훅 `grid.vpick.server` · `grid.count`)
vh() { head -n 1 "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | grep -o "$2=[^ ]*" | head -n 1 | cut -d= -f2-; }
vn() { tail -n +2 "$V1_OUT/$1" 2>/dev/null | tr -d '\r' | grep -c "^\[.\] $2[0-9]"; }      # 값 목록에서 a<n> / b<n> 값 수
st() { head -1 "$V1_OUT/$1" 2>/dev/null | anon; }
# c1 — 같은 탭 USE B 뒤 값 목록 서버 읽기 = 막힘 · 팝업은 가져온 행 기준으로 돌아옴 · 한 번 더 눌러도 로그 줄이 늘지 않음
reset
v1_gui tu-c1 "$C:1500:open:$W/tu-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:5700:editor.caret:$I3,$C:6000:run.statement_new_tab,$C:8500:grid.funnel:1,$C:8800:grid.vpick.dump:$W/tu-c1-v0.txt,$C:9000:grid.vpick.server,$C:11500:grid.vpick.dump:$W/tu-c1-v1.txt,$C:11600:status.dump:$W/tu-c1-s1.txt,$C:11700:log.dump:$W/tu-c1-l1.txt,$C:11900:grid.vpick.server,$C:14000:grid.vpick.dump:$W/tu-c1-v2.txt,$C:14100:status.dump:$W/tu-c1-s2.txt,$C:14200:log.dump:$W/tu-c1-l2.txt,$(X 14500)" 45 "$P"
expect_not c1-no-panic "$V1_OUT/tu-c1.stderr" "panicked"
expect_eq "c1-popup-local-before(출처 · a 값 · b 값)" "$(vh tu-c1-v0.txt src)/$(vn tu-c1-v0.txt a)/$(vn tu-c1-v0.txt b)" "local/200/0"
expect_eq "c1-server-values-blocked-one-line" "$(bk tu-c1-l1.txt requery-values)" "1"
expect "c1-status-is-other-db-notice" "$V1_OUT/tu-c1-s1.txt" "This result came from database"
expect_eq "c1-popup-back-to-fetched-rows(출처 · a 값 · b 값)" "$(vh tu-c1-v1.txt src)/$(vn tu-c1-v1.txt a)/$(vn tu-c1-v1.txt b)" "local/200/0"
# 두 번째 누름: 화면에서는 상태줄이 이미 같은 안내라 로그를 다시 적지 않는다 — 훅 `grid.vpick.server` 는 상태줄을 먼저 `grid.vpick.server true` 로 덮어써 줄이 하나 더 생긴다(훅의 사정 = KNOWN).
known "c1-second-press-adds-no-log-line(values 줄/전체 줄)" "$(bk tu-c1-l2.txt requery-values)/$(blocked tu-c1-l2.txt)" "1/1"
expect_eq "c1-second-press-popup-still-local" "$(vh tu-c1-v2.txt src)/$(vn tu-c1-v2.txt b)" "local/0"
echo "INFO $V1_NAME c1 상태줄(막힌 뒤) = $(st tu-c1-s1.txt) · 두 번째 뒤 = $(st tu-c1-s2.txt)"
# c2 — 같은 탭 USE B 뒤 건수 세기 = 막힘(이어 받기와 같은 글 `requery-fetch`)
reset
v1_gui tu-c2 "$C:1500:open:$W/tu-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:5700:editor.caret:$I3,$C:6000:run.statement_new_tab,$C:8500:grid.dump:$W/tu-c2-g0.txt,$C:8700:grid.count,$C:11500:grid.dump:$W/tu-c2-g1.txt,$C:11600:status.dump:$W/tu-c2-s1.txt,$C:11700:log.dump:$W/tu-c2-l1.txt,$(X 12000)" 45 "$P"
expect_not c2-no-panic "$V1_OUT/tu-c2.stderr" "panicked"
expect_eq "c2-count-blocked-one-line" "$(bk tu-c2-l1.txt requery-fetch)/$(blocked tu-c2-l1.txt)" "1/1"
expect_eq "c2-rows-unchanged" "$(rows tu-c2-g1.txt)" "$(rows tu-c2-g0.txt)"
expect_not c2-no-total-shown "$V1_OUT/tu-c2-s1.txt" "Total "
expect c2-status-is-other-db-notice "$V1_OUT/tu-c2-s1.txt" "This result came from database"
echo "INFO $V1_NAME c2 상태줄 = $(st tu-c2-s1.txt) · 그리드 머리 = $(head -1 "$V1_OUT/tu-c2-g1.txt" 2>/dev/null | anon)"
# c3 — 같은 DB(다른 탭에서 USE B → 돌아온 뒤): 값 목록 서버 읽기 · 건수 세기 정상 · 차단 0
reset
v1_gui tu-c3 "$C:1500:open:$W/tu-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:5700:open:$W/tu-b.sql,$C:6400:editor.caret:0,$C:6700:run.statement,$C:9000:tab.prev,$C:10000:grid.funnel:1,$C:10300:grid.vpick.server,$C:13500:grid.vpick.dump:$W/tu-c3-v1.txt,$C:13700:grid.funnel:1,$C:14000:grid.count,$C:14100:status.dump:$W/tu-c3-s0.txt,$C:17000:grid.dump:$W/tu-c3-g1.txt,$C:17100:status.dump:$W/tu-c3-s1.txt,$C:17200:log.dump:$W/tu-c3-l1.txt,$(X 17500)" 50 "$P"
expect_not c3-no-panic "$V1_OUT/tu-c3.stderr" "panicked"
expect_eq "c3-same-db-server-values(출처 · a 값 · b 값)" "$(vh tu-c3-v1.txt src)/$(vn tu-c3-v1.txt a)/$(vn tu-c3-v1.txt b)" "server/500/0"
expect_eq "c3-same-db-not-blocked" "$(blocked tu-c3-l1.txt)" "0"
expect c3-same-db-count-shown "$V1_OUT/tu-c3-s1.txt" "Total 500 rows"
echo "INFO $V1_NAME c3 건수 요청 직후 상태줄 = $(st tu-c3-s0.txt) · 뒤 = $(st tu-c3-s1.txt) · 그리드 머리 = $(head -1 "$V1_OUT/tu-c3-g1.txt" 2>/dev/null | anon)"
# c4 — 세션이 바쁠 때(다른 탭에서 `WAITFOR DELAY` 가 도는 중) 값 목록 서버 읽기: 다른 DB 차단이 아니라 "바쁨" 쪽 안내여야 하고 팝업은 가져온 행 기준 그대로 · 끝난 뒤에도 탈 없음(12-31).
reset
printf "WAITFOR DELAY '00:00:07';\n" > "$V1_OUT/tu-w.sql"
v1_gui tu-c4 "$C:1500:open:$W/tu-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:5700:open:$W/tu-w.sql,$C:6400:editor.caret:0,$C:6700:run.statement,$C:7500:tab.prev,$C:8000:grid.funnel:1,$C:8300:grid.vpick.dump:$W/tu-c4-v0.txt,$C:8500:grid.vpick.server,$C:9300:grid.vpick.dump:$W/tu-c4-v1.txt,$C:9400:status.dump:$W/tu-c4-s1.txt,$C:9500:log.dump:$W/tu-c4-l1.txt,$C:17000:grid.vpick.dump:$W/tu-c4-v2.txt,$C:17100:status.dump:$W/tu-c4-s2.txt,$(X 17500)" 50 "$P"
expect_not c4-no-panic "$V1_OUT/tu-c4.stderr" "panicked"
expect_eq "c4-popup-local-before(출처 · a 값)" "$(vh tu-c4-v0.txt src)/$(vn tu-c4-v0.txt a)" "local/200"
expect_eq "c4-busy-is-not-other-db-block" "$(blocked tu-c4-l1.txt)" "0"
expect_not c4-busy-status-is-not-other-db-notice "$V1_OUT/tu-c4-s1.txt" "This result came from database"
expect_eq "c4-popup-holds-no-other-db-values(바쁜 중/끝난 뒤 b 값)" "$(vn tu-c4-v1.txt b)/$(vn tu-c4-v2.txt b)" "0/0"
echo "INFO $V1_NAME c4 바쁜 중 값 목록 = 출처 $(vh tu-c4-v1.txt src) · a 값 $(vn tu-c4-v1.txt a) · 상태줄 = $(st tu-c4-s1.txt) ‖ 끝난 뒤 = 출처 $(vh tu-c4-v2.txt src) · a 값 $(vn tu-c4-v2.txt a) · 상태줄 = $(st tu-c4-s2.txt)"
# 정리 — 두 DB 모두 · 남은 수 0
run "IF OBJECT_ID('[$A].dbo.$T') IS NOT NULL DROP TABLE [$A].dbo.$T;
IF OBJECT_ID('[$B].dbo.$T') IS NOT NULL DROP TABLE [$B].dbo.$T;"
expect_eq "cleanup-no-temp-table-left" "$(left)" "0/0"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/tu-*
v1_done
