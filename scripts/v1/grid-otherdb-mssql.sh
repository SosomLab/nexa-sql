#!/usr/bin/env bash
# V1 grid-otherdb-mssql — SQL Server **실서버**: 결과 그리드를 만든 뒤 같은 탭에서 `USE` 로 DB 를 옮기면 셀 편집 적용을 막는다(D-613 ① · 데이터 보호 · 12-30). env 가 없으면 SKIP.
#   위험 = 2부 이름(`dbo.T`)의 UPDATE 가 세션의 지금 DB 의 **같은 이름 표**로 가서 엉뚱한 DB 의 행이 바뀜.
#   env = NSQL_MSSQL_PROFILE(프로필 이름) · NSQL_MSSQL_DB2(같은 서버의 다른 DB = B · A 는 프로필의 DB · 두 DB 모두 표를 만들 권한).
#   임시 표 `NSQLT_GO<pid>`(id PK · name) 를 A · B 에 같은 이름으로(값 a1 · b1) — 끝에 둘 다 지움(남은 수 0 판정). 키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 삭제).
#   a A 에서 SELECT → 셀 고침 → 같은 탭에서 `USE B` → 저장 = 막힘(`[otherdb] blocked grid-apply` 1 · 두 표 값 불변 · 그리드 dirty 유지)
#   b a 에 이어 `USE A` → 저장 = 적용(A 의 그 행만 · B 불변 · 막힘 줄은 a 의 1 그대로)
#   c 3부 이름(`A.dbo.T`)으로 SELECT → 셀 고침 → `USE B` → 저장 = 막지 않고 A 에 적용(B 불변)
#   d USE 없이 보통 편집 = 적용(막힘 0줄)
#   서버 · DB 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE NSQL_MSSQL_DB2
P=$NSQL_MSSQL_PROFILE; B=$NSQL_MSSQL_DB2
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/go-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/go-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/go-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/go-r.sql"; v1_cli run -c "$P" --no-prompt "$W/go-r.sql" >/dev/null 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_GO$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
reset() { run "IF OBJECT_ID('[$A].dbo.$T') IS NOT NULL DROP TABLE [$A].dbo.$T;
IF OBJECT_ID('[$B].dbo.$T') IS NOT NULL DROP TABLE [$B].dbo.$T;
CREATE TABLE [$A].dbo.$T (id INT NOT NULL PRIMARY KEY, name VARCHAR(10));
CREATE TABLE [$B].dbo.$T (id INT NOT NULL PRIMARY KEY, name VARCHAR(10));
INSERT INTO [$A].dbo.$T VALUES (1, 'a1');
INSERT INTO [$B].dbo.$T VALUES (1, 'b1');"; }
vals() { q "SELECT ISNULL((SELECT name FROM [$A].dbo.$T WHERE id = 1), '-') + '/' + ISNULL((SELECT name FROM [$B].dbo.$T WHERE id = 1), '-') AS nm;"; }
left() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].sys.tables WHERE name = '$T') AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].sys.tables WHERE name = '$T') AS VARCHAR(5)) AS nm;"; }
blocked() { grep -ac "\[otherdb\] blocked${2:+ $2 }" "$V1_OUT/$1" 2>/dev/null; }
dirty() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ao 'dirty=[a-z]*' | head -1; }
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
# 한 탭의 본문 = 줄 1 SELECT · 줄 2 USE B · 줄 3 USE A — SELECT 는 `run.statement` · USE 는 `run.statement_new_tab`(같은 편집기 탭 · 같은 세션 · 새 결과 탭 = 고친 그리드가 남는다) 뒤 `result.tab.prev` 로 고친 그리드에 돌아온다
mkfile() { printf '%s\nUSE [%s];\nUSE [%s];\n' "$2" "$B" "$A" > "$V1_OUT/$1"; }
L1="SELECT * FROM dbo.$T;"; L3="SELECT * FROM [$A].dbo.$T;"
i2() { echo $(( ${#1} + 2 )); }                       # 줄 2 안(USE B)
i3() { echo $(( ${#1} + 1 + ${#B} + 8 + 2 )); }        # 줄 3 안(USE A) — 줄 2 = `USE [B];` = 길이 B + 7 · 줄바꿈 1
reset; expect_eq "setup-two-tables(값 A/B)" "$(vals)" "a1/b1"
# a — USE B 뒤 저장 = 막힘
mkfile go-a.sql "$L1"
v1_gui go-a "$C:1500:open:$W/go-a.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:6000:grid.dump:$W/go-a-g0.txt,$C:6200:grid.edit.set:0;1;zz,$C:6400:status.dump:$W/go-a-s1.txt,$C:6600:grid.dump:$W/go-a-g1.txt,$C:6800:editor.caret:$(i2 "$L1"),$C:7100:run.statement_new_tab,$C:9800:result.dump:$W/go-a-r2.txt,$C:10000:status.dump:$W/go-a-s2.txt,$C:10200:grid.dump:$W/go-a-g2.txt,$C:10400:grid.edit.cmd:row.save,$C:13500:status.dump:$W/go-a-s3.txt,$C:13700:grid.dump:$W/go-a-g3.txt,$C:13900:log.dump:$W/go-a-log.txt,$(X 14300)" 45 "$P"
expect_not a-no-panic "$V1_OUT/go-a.stderr" "panicked"
expect "a-cell-edit-accepted" "$V1_OUT/go-a-s1.txt" "grid.edit.set 0,1 ok=true"
expect_eq "a-grid-dirty-after-edit" "$(dirty go-a-g1.txt)" "dirty=true"
expect_eq "a-grid-still-there-and-dirty-after-use" "$(dirty go-a-g2.txt)" "dirty=true"
expect_eq "a-apply-blocked-logged" "$(blocked go-a-log.txt grid-apply)" "1"
expect_eq "a-nothing-changed-in-either-db(값 A/B)" "$(vals)" "a1/b1"
expect_eq "a-change-set-kept" "$(dirty go-a-g3.txt)" "dirty=true"
echo "INFO $V1_NAME a 상태줄(막힌 뒤) = $(head -1 "$V1_OUT/go-a-s3.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-140)"
# b — a 와 같은 길 + USE A 로 돌아와 저장 = 적용
reset; mkfile go-b.sql "$L1"
v1_gui go-b "$C:1500:open:$W/go-b.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:6200:grid.edit.set:0;1;zz,$C:6800:editor.caret:$(i2 "$L1"),$C:7100:run.statement_new_tab,$C:10400:grid.edit.cmd:row.save,$C:13000:editor.caret:$(i3 "$L1"),$C:13300:run.statement_new_tab,$C:16000:result.dump:$W/go-b-r1.txt,$C:16200:grid.dump:$W/go-b-g1.txt,$C:16400:grid.edit.cmd:row.save,$C:19500:status.dump:$W/go-b-s2.txt,$C:19700:grid.dump:$W/go-b-g2.txt,$C:19900:log.dump:$W/go-b-log.txt,$(X 20300)" 50 "$P"
expect_not b-no-panic "$V1_OUT/go-b.stderr" "panicked"
expect_eq "b-still-dirty-after-use-back" "$(dirty go-b-g1.txt)" "dirty=true"
expect_eq "b-applied-to-own-db-only(값 A/B)" "$(vals)" "zz/b1"
expect_eq "b-clean-after-apply" "$(dirty go-b-g2.txt)" "dirty=false"
expect_eq "b-blocked-once-only(USE B 때)" "$(blocked go-b-log.txt grid-apply)" "1"
# c — 3부 이름 = 문장이 DB 를 스스로 적는다 → USE B 뒤에도 막지 않고 A 에 적용
reset; mkfile go-c.sql "$L3"
v1_gui go-c "$C:1500:open:$W/go-c.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:6200:grid.edit.set:0;1;yy,$C:6400:status.dump:$W/go-c-s1.txt,$C:6800:editor.caret:$(i2 "$L3"),$C:7100:run.statement_new_tab,$C:10400:grid.edit.cmd:row.save,$C:13500:status.dump:$W/go-c-s2.txt,$C:13700:grid.dump:$W/go-c-g2.txt,$C:13900:log.dump:$W/go-c-log.txt,$(X 14300)" 45 "$P"
expect_not c-no-panic "$V1_OUT/go-c.stderr" "panicked"
expect "c-cell-edit-accepted" "$V1_OUT/go-c-s1.txt" "grid.edit.set 0,1 ok=true"
expect_eq "c-three-part-name-not-blocked" "$(blocked go-c-log.txt)" "0"
expect_eq "c-applied-to-named-db(값 A/B)" "$(vals)" "yy/b1"
echo "INFO $V1_NAME c 저장 뒤 = $(dirty go-c-g2.txt) · 상태줄 = $(head -1 "$V1_OUT/go-c-s2.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-120)"
# d — USE 없이 보통 편집 = 과차단 없음
reset; mkfile go-d.sql "$L1"
v1_gui go-d "$C:1500:open:$W/go-d.sql,$C:2200:editor.caret:0,$C:2500:run.statement,$C:6200:grid.edit.set:0;1;ww,$C:6600:grid.edit.cmd:row.save,$C:9700:grid.dump:$W/go-d-g1.txt,$C:9900:log.dump:$W/go-d-log.txt,$(X 10300)" 40 "$P"
expect_not d-no-panic "$V1_OUT/go-d.stderr" "panicked"
expect_eq "d-plain-edit-applies(값 A/B)" "$(vals)" "ww/b1"
expect_eq "d-clean-and-not-over-blocked" "$(dirty go-d-g1.txt)/$(blocked go-d-log.txt)" "dirty=false/0"
# 정리 — 두 DB 모두 · 남은 수 0
run "IF OBJECT_ID('[$A].dbo.$T') IS NOT NULL DROP TABLE [$A].dbo.$T;
IF OBJECT_ID('[$B].dbo.$T') IS NOT NULL DROP TABLE [$B].dbo.$T;"
expect_eq "cleanup-no-temp-table-left" "$(left)" "0/0"
[ "$_v1_fail" = 0 ] && rm -f "$V1_OUT"/go-*
v1_done
