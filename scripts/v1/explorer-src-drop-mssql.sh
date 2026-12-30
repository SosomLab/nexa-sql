#!/usr/bin/env bash
# V1 explorer-src-drop-mssql — SQL Server **실서버**: 탐색기 "Generate SQL ▸ DDL" 본문의 왕복(T-357 · 100 §5 보수적 생성) + 탐색기 삭제 뒤의 선택 · 목록 · 삭제 전 백업(T-269). env 가 없으면 SKIP.
#   env = NSQL_MSSQL_PROFILE(프로필 이름 · 그 프로필의 DB 에 표를 만들 권한 필요). 임시 표 `NSQLT_SR<pid>` 하나(끝에 지움 · 남은 수 0 판정). 키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 삭제).
#   a DDL 생성: 표를 골라 `explorer.pick:gen:ddl` → SQL 미리보기 창의 본문을 덤프(CREATE TABLE 이 들어 있음 · 표의 "소스 열기"는 DDL 이 아니라 SELECT 문을 연다)
#   b 왕복: 표를 지우고 그 본문을 **그대로** CLI 로 실행 → 컬럼(이름 · 형 · 길이 · 정밀도 · NULL 여부 · 기본값 식 · datetime2(3) 포함) · PK(이름 · 컬럼) · 기본값 제약 이름 · 보조 인덱스 서명이 원래와 같다
#   c 삭제: 다시 만든 표를 탐색기에서 삭제(`explorer.pick:drop` → `drop.confirm`) → 서버에서 사라짐 · 탐색기 목록에서 사라지고 폴더 수 −1 · 선택이 부모 폴더로
#   d 삭제 전 백업: 격리 홈 `backups/objects/` 에 그 표의 파일 1개 → 그 파일을 그대로 실행해 다시 만든 표의 서명이 원래와 같다(백업 왕복)
#   e 편집기 탭에서 CREATE TABLE(임시 표 `NSQLT_SE<pid>`) → 읽어 둔 Tables 폴더에 나타남(로그 `explorer refresh after DDL` 은 Load 층 Timing 수준이라 기본 설정에서는 안 찍힌다 = 판정에 쓰지 않음)
#   서버 · DB · 프로필 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE
P=$NSQL_MSSQL_PROFILE
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/sr-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/sr-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/sr-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/sr-r.sql"; v1_cli run -c "$P" --no-prompt "$W/sr-r.sql" > "$V1_OUT/sr-r.out" 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_SR$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
mask() { sed "s/$A/APPDB_A/g; s/$P/<profile>/g"; }
run "CREATE TABLE dbo.$T (
  id INT NOT NULL,
  code VARCHAR(12) NOT NULL,
  name NVARCHAR(40) NULL,
  qty DECIMAL(12,3) NOT NULL CONSTRAINT DF_${T}_qty DEFAULT (0),
  made DATETIME2(3) NULL,
  CONSTRAINT PK_$T PRIMARY KEY (id, code)
);
CREATE INDEX IX_${T}_name ON dbo.$T (name);"
n_tab() { q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.tables WHERE name = '$T';"; }
# 서명 — 컬럼(이름:형:길이:정밀도:자릿수:NULL:기본값 식) · PK(이름:컬럼들) · 그 밖 인덱스(이름:컬럼들) · 기본값 제약 이름
sig_cols() { q "SELECT ISNULL((SELECT c.name + ':' + ty.name + ':' + CAST(c.max_length AS VARCHAR(8)) + ':' + CAST(c.precision AS VARCHAR(8)) + ':' + CAST(c.scale AS VARCHAR(8)) + ':' + CAST(c.is_nullable AS VARCHAR(2)) + ':' + ISNULL(dc.definition, '-') + ';' FROM sys.columns c JOIN sys.types ty ON ty.user_type_id = c.user_type_id LEFT JOIN sys.default_constraints dc ON dc.object_id = c.default_object_id WHERE c.object_id = OBJECT_ID('dbo.$T') ORDER BY c.column_id FOR XML PATH('')), 'none') AS nm;"; }
sig_ix() { q "SELECT ISNULL((SELECT i.name + ':' + (SELECT col.name + ',' FROM sys.index_columns ic JOIN sys.columns col ON col.object_id = ic.object_id AND col.column_id = ic.column_id WHERE ic.object_id = i.object_id AND ic.index_id = i.index_id ORDER BY ic.key_ordinal FOR XML PATH('')) + ';' FROM sys.indexes i WHERE i.object_id = OBJECT_ID('dbo.$T') AND i.is_primary_key = $1 AND i.type > 0 ORDER BY i.name FOR XML PATH('')), 'none') AS nm;"; }
sig_df() { q "SELECT ISNULL((SELECT dc.name + ';' FROM sys.default_constraints dc WHERE dc.parent_object_id = OBJECT_ID('dbo.$T') ORDER BY dc.name FOR XML PATH('')), 'none') AS nm;"; }
expect_eq "setup-temp-table" "$(n_tab)" "1"
C0=$(sig_cols); K0=$(sig_ix 1); I0=$(sig_ix 0); D0=$(sig_df)
made() { echo "$1" | grep -o 'made:[^;]*;'; }
expect_eq "setup-signature-read(컬럼 5 · PK 1)" "$(echo "$C0" | tr -cd ';' | wc -c | tr -d ' ')/$(echo "$K0" | tr -cd ';' | wc -c | tr -d ' ')" "5/1"
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
# a — DDL 생성(맨 앞 `@after:…status.dump` = T-596 우회 · 판정에 쓰지 않음)
v1_gui sr-a "@after:9000:status.dump:$W/sr-a-s0.txt,$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:6800:explorer.selpath:$W/sr-a-sel.txt,$C:7200:explorer.pick:gen:ddl,$C:13000:sqlprev.dump:$W/sr-a-src.txt,$C:13300:log.dump:$W/sr-a-log.txt,$(X 14000)" 45 "$P"
expect_not a-no-panic "$V1_OUT/sr-a.stderr" "panicked"
expect "a-selected-the-table" "$V1_OUT/sr-a-sel.txt" "/ dbo.$T"
expect "a-preview-window-open" "$V1_OUT/sr-a-src.txt" "---"
tr -d '\r' < "$V1_OUT/sr-a-src.txt" 2>/dev/null | awk 'f {print} /^---$/ && !f {f=1}' > "$V1_OUT/sr-body.sql"
expect_eq "a-body-has-create-table" "$(grep -ci "CREATE TABLE.*$T" "$V1_OUT/sr-body.sql")" "1"
echo "INFO $V1_NAME a 본문 $(wc -l < "$V1_OUT/sr-body.sql" | tr -d ' ')줄 · PK $(grep -ci 'PRIMARY KEY' "$V1_OUT/sr-body.sql") · INDEX $(grep -ci 'CREATE.*INDEX' "$V1_OUT/sr-body.sql") · DEFAULT $(grep -ci 'DEFAULT' "$V1_OUT/sr-body.sql") · USE $(grep -ci '^USE ' "$V1_OUT/sr-body.sql") · DROP $(grep -ci '^DROP ' "$V1_OUT/sr-body.sql")"
# b — 왕복: 지우고 본문을 그대로 실행
run "DROP TABLE dbo.$T;"
expect_eq "b-dropped-before-replay" "$(n_tab)" "0"
v1_cli run -c "$P" --no-prompt "$W/sr-body.sql" > "$V1_OUT/sr-b.out" 2>&1 </dev/null
expect_eq "b-replay-recreates-the-table" "$(n_tab)" "1"
expect_eq "b-replay-no-error" "$(grep -aci 'error\|Msg [0-9]' "$V1_OUT/sr-b.out")" "0"
C1=$(sig_cols); K1=$(sig_ix 1); I1=$(sig_ix 0); D1=$(sig_df)
if [ "$C1" = "$C0" ]; then v1_pass "b-columns-roundtrip(datetime2(3) 포함)"; else v1_failmsg "b-columns-roundtrip(datetime2(3) 포함)" "원래 '$(echo "$C0" | sed "s/$T/<T>/g")' · 뒤 '$(echo "$C1" | sed "s/$T/<T>/g")'"; fi
if [ "$K1" = "$K0" ]; then v1_pass b-primary-key-roundtrip; else v1_failmsg b-primary-key-roundtrip "원래 '$(echo "$K0" | sed "s/$T/<T>/g")' · 뒤 '$(echo "$K1" | sed "s/$T/<T>/g")'"; fi
if [ "$D1" = "$D0" ]; then v1_pass b-default-constraint-name-roundtrip; else v1_failmsg b-default-constraint-name-roundtrip "원래 '$(echo "$D0" | sed "s/$T/<T>/g")' · 뒤 '$(echo "$D1" | sed "s/$T/<T>/g")'"; fi
if [ "$I1" = "$I0" ]; then v1_pass b-secondary-index-roundtrip; else v1_failmsg b-secondary-index-roundtrip "원래 '$(echo "$I0" | sed "s/$T/<T>/g")' · 뒤 '$(echo "$I1" | sed "s/$T/<T>/g")'"; fi
echo "INFO $V1_NAME b 보조 인덱스 원래/뒤 = $(echo "$I0 / $I1" | sed "s/$T/<T>/g") · 기본값 제약 이름 원래/뒤 = $(echo "$D0 / $D1" | sed "s/$T/<T>/g")"
# 삭제 장면이 원래 꼴로 시작하게 — 왕복 뒤 빠진 것이 있어도 d 의 기준은 원래 서명(C0 · K0)
# c — 탐색기에서 삭제 → 서버 · 목록 · 선택
v1_gui sr-c "@after:9000:status.dump:$W/sr-c-s0.txt,$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:6800:explorer.selpath:$W/sr-c-sel0.txt,$C:7000:explorer.pick:drop,$C:8500:drop.dump:$W/sr-c-d0.txt,$C:8700:drop.confirm,$C:14000:drop.dump:$W/sr-c-d1.txt,$C:14200:explorer.selpath:$W/sr-c-sel1.txt,$C:14400:explorer.dump:$W/sr-c-ex.txt,$C:14600:log.dump:$W/sr-c-log.txt,$(X 15000)" 45 "$P"
expect_not c-no-panic "$V1_OUT/sr-c.stderr" "panicked"
expect "c-selected-before-drop" "$V1_OUT/sr-c-sel0.txt" "/ dbo.$T"
expect "c-drop-window-opened" "$V1_OUT/sr-c-d0.txt" "open=true"
expect_eq "c-dropped-on-server" "$(n_tab)" "0"
expect_eq "c-gone-from-explorer-list" "$(grep -ac "$T" "$V1_OUT/sr-c-ex.txt" 2>/dev/null)" "0"
cnt() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ao 'Tables ([0-9]*)' | head -1 | tr -cd '0-9'; }
N0=$(cnt sr-c-sel0.txt); N1=$(cnt sr-c-ex.txt)
expect_eq "c-tables-folder-count-drops-by-one" "${N1:-x}" "$(( ${N0:-0} - 1 ))"
expect_eq "c-selection-not-left-on-dropped-table" "$(head -1 "$V1_OUT/sr-c-sel1.txt" 2>/dev/null | grep -c "$T")" "0"
expect_eq "c-selection-moved-to-parent-folder" "$(head -1 "$V1_OUT/sr-c-sel1.txt" 2>/dev/null | tr -d '\r' | grep -c "/ Tables ([0-9]*)\$")" "1"
echo "INFO $V1_NAME c 삭제 뒤 선택 = $(head -1 "$V1_OUT/sr-c-sel1.txt" 2>/dev/null | tr -d '\r' | mask | sed 's/^[^/]*\//<server> \//' | cut -c1-120) · 창 = $(head -1 "$V1_OUT/sr-c-d1.txt" 2>/dev/null | tr -d '\r' | mask | sed "s/$T/<T>/g" | cut -c1-80)"
# d — 삭제 전 백업 파일 → 그대로 실행 = 원래 서명
BK=$(ls "$V1_HOME/backups/objects/" 2>/dev/null | grep -c "$T")
expect_eq "d-one-backup-file-for-the-drop" "$BK" "1"
if [ "$BK" = 1 ]; then
  F=$(ls "$V1_HOME/backups/objects/"*"$T"* | head -1); tr -d '\r' < "$F" > "$V1_OUT/sr-bk.sql"
  echo "INFO $V1_NAME d 백업 파일 = $(basename "$F" | mask | sed "s/$T/<T>/g; s/[0-9]\{17\}$/<17자리>/") · $(wc -l < "$V1_OUT/sr-bk.sql" | tr -d ' ')줄 · INDEX $(grep -ci 'CREATE.*INDEX' "$V1_OUT/sr-bk.sql")"
  v1_cli run -c "$P" --no-prompt "$W/sr-bk.sql" > "$V1_OUT/sr-d.out" 2>&1 </dev/null
  expect_eq "d-backup-replay-recreates-the-table" "$(n_tab)" "1"
  C2=$(sig_cols); K2=$(sig_ix 1)
  if [ "$C2" = "$C0" ]; then v1_pass "d-backup-columns-roundtrip(datetime2(3) 포함)"; else v1_failmsg "d-backup-columns-roundtrip(datetime2(3) 포함)" "원래 '$(echo "$C0" | sed "s/$T/<T>/g")' · 뒤 '$(echo "$C2" | sed "s/$T/<T>/g")'"; fi
  if [ "$K2" = "$K0" ]; then v1_pass d-backup-primary-key-roundtrip; else v1_failmsg d-backup-primary-key-roundtrip "원래 '$(echo "$K0" | sed "s/$T/<T>/g")' · 뒤 '$(echo "$K2" | sed "s/$T/<T>/g")'"; fi
  expect_eq "d-backup-default-name-and-index-roundtrip" "$(sig_df)|$(sig_ix 0)" "$D0|$I0"
fi
# e — 편집기 탭에서 CREATE TABLE → 읽어 둔 Tables 폴더에 그 표가 나타난다(조용히 다시 읽음)
T2="NSQLT_SE$$"; printf 'CREATE TABLE dbo.%s (id INT NOT NULL);\n' "$T2" > "$V1_OUT/sr-e.sql"
v1_gui sr-e "@after:9000:status.dump:$W/sr-e-s0.txt,$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.dump:$W/sr-e-ex0.txt,$C:6700:open:$W/sr-e.sql,$C:7200:run.all,$C:13000:explorer.dump:$W/sr-e-ex1.txt,$C:13200:log.dump:$W/sr-e-log.txt,$(X 13600)" 45 "$P"
expect_not e-no-panic "$V1_OUT/sr-e.stderr" "panicked"
expect_eq "e-created-on-server" "$(q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.tables WHERE name = '$T2';")" "1"
expect_eq "e-new-table-appears-in-read-folder(전/후)" "$(grep -ac "$T2" "$V1_OUT/sr-e-ex0.txt" 2>/dev/null)/$(grep -ac "$T2" "$V1_OUT/sr-e-ex1.txt" 2>/dev/null)" "0/1"
# 정리 — 남은 수 0
run "IF OBJECT_ID('dbo.$T') IS NOT NULL DROP TABLE dbo.$T;
IF OBJECT_ID('dbo.$T2') IS NOT NULL DROP TABLE dbo.$T2;"
expect_eq "cleanup-no-temp-table-left" "$(q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.tables WHERE name IN ('$T', '$T2');")" "0"
[ "$_v1_fail" = 0 ] && rm -f "$V1_OUT"/sr-*
v1_done
