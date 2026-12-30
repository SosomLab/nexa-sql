#!/usr/bin/env bash
# V1 explorer-ddl-refresh-mssql — SQL Server **실서버**: 표 DDL 왕복의 형 확장 · 편집기 DDL 뒤 탐색기 갱신 · 표 아닌 종류 · 스키마 트리 모드의 과차단 없음(T-357 · T-269 · T-598 · T-275). env 가 없으면 SKIP.
#   env = NSQL_MSSQL_PROFILE(프로필 이름 · 그 프로필의 DB 에 표 · 뷰 · 프로시저를 만들 권한 필요). 임시 객체 = `NSQLT_DR<pid>`(표) · `NSQLT_DV<pid>`(뷰) · `NSQLT_DP<pid>`(프로시저) — 끝에 지움(남은 수 0 판정).
#   키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 삭제) · 서버 · DB · 프로필 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
#   a 형 확장: `time(0)` · `datetimeoffset(6)` · `datetime2`(= 7) · 이름 없는 기본값 → Generate DDL 본문에 (0) · (6) 이 있고 (7) · `CONSTRAINT … DEFAULT` 가 없다 → 그대로 실행 = 컬럼 서명 같음 · 기본값 제약은 시스템 이름 그대로
#   b 편집기 `ALTER TABLE … ADD` → 펼쳐 둔 표의 컬럼에 새 컬럼 · 편집기 `DROP TABLE` → 읽어 둔 Tables 폴더에서 사라짐
#   c 편집기 `CREATE VIEW` · `CREATE PROCEDURE` → 읽어 둔 Views · Stored Procedures 폴더에 나타남 → 뷰는 탐색기에서 삭제(목록 0 · 선택 = Views 폴더) · 프로시저는 편집기 DROP(목록 0)
#   d 스키마 트리 모드(`explorer.mssql_tree=schema`): 현재 DB 의 표 삭제 창 · 구조 편집이 열린다(`[otherdb] blocked` 0줄)
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE
P=$NSQL_MSSQL_PROFILE
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/dr-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/dr-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/dr-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/dr-r.sql"; v1_cli run -c "$P" --no-prompt "$W/dr-r.sql" > "$V1_OUT/dr-r.out" 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_DR$$"; V="NSQLT_DV$$"; R="NSQLT_DP$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
mask() { sed "s/$A/APPDB_A/g; s/$P/<profile>/g; s/$T/<T>/g; s/$V/<V>/g; s/$R/<R>/g"; }
n_obj() { q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.objects WHERE name IN ('$T', '$V', '$R');"; }
has() { q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.objects WHERE name = '$1';"; }
sig_cols() { q "SELECT ISNULL((SELECT c.name + ':' + ty.name + ':' + CAST(c.max_length AS VARCHAR(8)) + ':' + CAST(c.precision AS VARCHAR(8)) + ':' + CAST(c.scale AS VARCHAR(8)) + ':' + CAST(c.is_nullable AS VARCHAR(2)) + ':' + ISNULL(dc.definition, '-') + ';' FROM sys.columns c JOIN sys.types ty ON ty.user_type_id = c.user_type_id LEFT JOIN sys.default_constraints dc ON dc.object_id = c.default_object_id WHERE c.object_id = OBJECT_ID('dbo.$T') ORDER BY c.column_id FOR XML PATH('')), 'none') AS nm;"; }
sysnamed() { q "SELECT ISNULL((SELECT CAST(dc.is_system_named AS VARCHAR(2)) + ';' FROM sys.default_constraints dc WHERE dc.parent_object_id = OBJECT_ID('dbo.$T') FOR XML PATH('')), 'none') AS nm;"; }
mk_table() { run "CREATE TABLE dbo.$T (
  id INT NOT NULL PRIMARY KEY,
  t0 TIME(0) NULL,
  o6 DATETIMEOFFSET(6) NULL,
  d7 DATETIME2 NULL,
  q INT NOT NULL DEFAULT (1)
);"; }
mk_table
expect_eq "setup-temp-table" "$(has "$T")" "1"
C0=$(sig_cols)
expect_eq "setup-default-is-system-named" "$(sysnamed)" "1;"
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
PRE="@after:9000:status.dump:$W/dr-s0.txt"   # T-596 우회(판정에 쓰지 않음)
# a — 형 확장 왕복
v1_gui dr-a "$PRE,$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:7200:explorer.pick:gen:ddl,$C:13000:sqlprev.dump:$W/dr-a-src.txt,$(X 13500)" 45 "$P"
expect_not a-no-panic "$V1_OUT/dr-a.stderr" "panicked"
tr -d '\r' < "$V1_OUT/dr-a-src.txt" 2>/dev/null | awk 'f {print} /^---$/ && !f {f=1}' > "$V1_OUT/dr-body.sql"
expect_eq "a-body-has-create-table" "$(grep -ci "CREATE TABLE.*$T" "$V1_OUT/dr-body.sql")" "1"
expect_eq "a-time(0)-kept" "$(grep -ci 't0 time(0)' "$V1_OUT/dr-body.sql")" "1"
expect_eq "a-datetimeoffset(6)-kept" "$(grep -ci 'o6 datetimeoffset(6)' "$V1_OUT/dr-body.sql")" "1"
expect_eq "a-datetime2-default-scale-not-written" "$(grep -ci 'd7 datetime2 ' "$V1_OUT/dr-body.sql")/$(grep -ci 'datetime2(7)' "$V1_OUT/dr-body.sql")" "1/0"
expect_eq "a-unnamed-default-stays-unnamed" "$(grep -i '	q ' "$V1_OUT/dr-body.sql" | grep -ci 'DEFAULT')/$(grep -i '	q ' "$V1_OUT/dr-body.sql" | grep -ci 'CONSTRAINT')" "1/0"
run "DROP TABLE dbo.$T;"
v1_cli run -c "$P" --no-prompt "$W/dr-body.sql" > "$V1_OUT/dr-a.out" 2>&1 </dev/null
expect_eq "a-replay-recreates-the-table" "$(has "$T")" "1"
C1=$(sig_cols)
if [ "$C1" = "$C0" ]; then v1_pass a-columns-roundtrip; else v1_failmsg a-columns-roundtrip "원래 '$(echo "$C0" | mask)' · 뒤 '$(echo "$C1" | mask)'"; fi
expect_eq "a-default-still-system-named" "$(sysnamed)" "1;"
# b — 편집기 ALTER · DROP 뒤 갱신(표를 펼쳐 컬럼을 읽어 둔 상태)
printf 'ALTER TABLE dbo.%s ADD addc INT NULL;\n' "$T" > "$V1_OUT/dr-b-alter.sql"; printf 'DROP TABLE dbo.%s;\n' "$T" > "$V1_OUT/dr-b-drop.sql"
v1_gui dr-b "$PRE,$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.expand:$A/dbo.$T,$C:9000:explorer.expand:Columns,$C:11000:explorer.dump:$W/dr-b-0.txt,$C:11200:open:$W/dr-b-alter.sql,$C:11700:run.all,$C:17000:explorer.dump:$W/dr-b-1.txt,$C:17200:open:$W/dr-b-drop.sql,$C:17700:run.all,$C:23000:explorer.dump:$W/dr-b-2.txt,$(X 23500)" 55 "$P"
expect_not b-no-panic "$V1_OUT/dr-b.stderr" "panicked"
g() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ac "$2"; }
expect_eq "b-table-columns-read(펼친 표에 d7 컬럼 줄)" "$( [ "$(g dr-b-0.txt '|d7')" -ge 1 ] && echo yes || echo no)" "yes"
expect_eq "b-new-column-appears-under-expanded-table(전/후)" "$(g dr-b-0.txt '|addc')/$(g dr-b-1.txt '|addc')" "0/1"
expect_eq "b-dropped-on-server" "$(has "$T")" "0"
expect_eq "b-table-gone-from-read-folder(전/후)" "$( [ "$(g dr-b-1.txt "$T")" -ge 1 ] && echo in || echo out)/$(g dr-b-2.txt "$T")" "in/0"
echo "INFO $V1_NAME b 펼친 표 아래 줄(ALTER 뒤) = $(tr -d '\r' < "$V1_OUT/dr-b-1.txt" 2>/dev/null | awk -F'|' -v t="dbo.$T" '$3==t {f=1; d=$1; next} f && $1>d {printf "%s:%s ", $2, $3; next} f {exit}' | mask | cut -c1-200)"
# c — 뷰 · 프로시저: 편집기 CREATE → 폴더에 나타남 → 뷰는 탐색기 삭제 · 프로시저는 편집기 DROP
printf 'CREATE VIEW dbo.%s AS SELECT 1 AS one;\n' "$V" > "$V1_OUT/dr-c-v.sql"; printf 'CREATE PROCEDURE dbo.%s AS SELECT 1 AS one;\n' "$R" > "$V1_OUT/dr-c-p.sql"; printf 'DROP PROCEDURE dbo.%s;\n' "$R" > "$V1_OUT/dr-c-dp.sql"
v1_gui dr-c "$PRE,$C:3000:explorer.expand:$A/Views,$C:5000:explorer.expand:$A/Programmability,$C:7000:explorer.expand:$A/Programmability/Stored Procedures,$C:8000:explorer.expand:$A/Stored Procedures,$C:10500:explorer.dump:$W/dr-c-0.txt,$C:10700:open:$W/dr-c-v.sql,$C:11200:run.all,$C:15000:open:$W/dr-c-p.sql,$C:15500:run.all,$C:20500:explorer.dump:$W/dr-c-1.txt,$C:20700:explorer.select:$A/dbo.$V,$C:21000:explorer.selpath:$W/dr-c-sel0.txt,$C:21200:explorer.pick:drop,$C:22700:drop.dump:$W/dr-c-d0.txt,$C:22900:drop.confirm,$C:28000:explorer.dump:$W/dr-c-2.txt,$C:28200:explorer.selpath:$W/dr-c-sel1.txt,$C:28400:open:$W/dr-c-dp.sql,$C:28900:run.all,$C:34000:explorer.dump:$W/dr-c-3.txt,$(X 34500)" 70 "$P"
expect_not c-no-panic "$V1_OUT/dr-c.stderr" "panicked"
expect_eq "c-folders-read-before(뷰 · 프로시저 폴더 Loaded)" "$(g dr-c-0.txt '|folder|Views.*|Loaded|')/$(g dr-c-0.txt '|folder|Stored Procedures.*|Loaded|')" "1/1"
expect_eq "c-view-appears-after-editor-create(전/후)" "$(g dr-c-0.txt "$V")/$(g dr-c-1.txt "$V")" "0/1"
expect_eq "c-procedure-appears-after-editor-create(전/후)" "$(g dr-c-0.txt "$R")/$(g dr-c-1.txt "$R")" "0/1"
expect "c-view-selected" "$V1_OUT/dr-c-sel0.txt" "/ dbo.$V"
expect "c-drop-window-opened-for-view" "$V1_OUT/dr-c-d0.txt" "open=true"
expect_eq "c-view-dropped-on-server" "$(has "$V")" "0"
expect_eq "c-view-gone-from-list" "$(g dr-c-2.txt "$V")" "0"
expect_eq "c-selection-moved-to-views-folder" "$(head -1 "$V1_OUT/dr-c-sel1.txt" 2>/dev/null | tr -d '\r' | grep -c '/ Views\( ([0-9]*)\)\?$')" "1"
expect_eq "c-procedure-dropped-on-server" "$(has "$R")" "0"
expect_eq "c-procedure-gone-after-editor-drop(전/후)" "$(g dr-c-2.txt "$R")/$(g dr-c-3.txt "$R")" "1/0"
echo "INFO $V1_NAME c 뷰 삭제 뒤 선택 = $(head -1 "$V1_OUT/dr-c-sel1.txt" 2>/dev/null | tr -d '\r' | mask | sed 's/^[^/]*\//<server> \//' | cut -c1-120)"
# d — 스키마 트리 모드: 현재 DB 의 표 = 삭제 창 · 구조 편집이 열린다(막히지 않는다)
mk_table
v1_home en 1; v1_set "explorer.mssql_tree=schema"
v1_gui dr-d "$PRE,$C:3000:explorer.expand:dbo,$C:5000:explorer.expand:Tables,$C:8500:explorer.dump:$W/dr-d-ex.txt,$C:8700:explorer.select:$T,$C:8900:explorer.select:dbo.$T,$C:9200:explorer.selpath:$W/dr-d-sel.txt,$C:9400:explorer.pick:drop,$C:10900:drop.dump:$W/dr-d-drop.txt,$C:11100:ui.key:escape,$C:11500:tabs.dump:$W/dr-d-t0.txt,$C:11700:explorer.pick:tbledit,$C:16000:tbledit.notice_ok,$C:16300:tbledit.dump:$W/dr-d-te.txt,$C:16500:tabs.dump:$W/dr-d-t1.txt,$C:16700:log.dump:$W/dr-d-log.txt,$(X 17000)" 50 "$P"
expect_not d-no-panic "$V1_OUT/dr-d.stderr" "panicked"
expect "d-table-selected-in-schema-tree" "$V1_OUT/dr-d-sel.txt" "$T"
expect "d-drop-window-opens(not blocked)" "$V1_OUT/dr-d-drop.txt" "open=true"
expect "d-structure-editor-opens(not blocked)" "$V1_OUT/dr-d-te.txt" "loaded=true"
expect_eq "d-no-otherdb-block" "$(grep -ac '\[otherdb\] blocked' "$V1_OUT/dr-d-log.txt" 2>/dev/null)" "0"
expect_eq "d-table-untouched" "$(has "$T")" "1"
echo "INFO $V1_NAME d 스키마 트리 선택 = $(head -1 "$V1_OUT/dr-d-sel.txt" 2>/dev/null | tr -d '\r' | mask | sed 's/^[^/]*\//<server> \//' | cut -c1-120) · 트리 머리 = $(tr -d '\r' < "$V1_OUT/dr-d-ex.txt" 2>/dev/null | grep -v '|object|' | cut -d'|' -f1,2 | head -6 | tr '\n' ' ')"
# 정리 — 남은 수 0
run "IF OBJECT_ID('dbo.$T') IS NOT NULL DROP TABLE dbo.$T;
IF OBJECT_ID('dbo.$V') IS NOT NULL DROP VIEW dbo.$V;
IF OBJECT_ID('dbo.$R') IS NOT NULL DROP PROCEDURE dbo.$R;"
expect_eq "cleanup-no-temp-object-left" "$(n_obj)" "0"
[ "$_v1_fail" = 0 ] && rm -f "$V1_OUT"/dr-*
v1_done
