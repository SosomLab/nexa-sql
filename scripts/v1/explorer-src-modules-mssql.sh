#!/usr/bin/env bash
# V1 explorer-src-modules-mssql — SQL Server **실서버**: 표 아닌 객체(뷰 · 프로시저 · 스칼라 함수 · 트리거)의 Generate DDL 본문 왕복(T-357 · 100 §5 보수적 생성 · 12-31). env 가 없으면 SKIP.
#   env = NSQL_MSSQL_PROFILE(프로필 이름 · 그 프로필의 DB 에 표 · 뷰 · 프로시저 · 함수 · 트리거를 만들 권한 필요).
#   임시 객체 = `NSQLT_MT<pid>`(표 · 트리거의 부모) · `NSQLT_MV`(뷰) · `NSQLT_MP`(프로시저 · QUOTED_IDENTIFIER OFF 로 만듦) · `NSQLT_MF`(스칼라 함수 · ANSI_NULLS OFF 로 만듦) · `NSQLT_MG`(트리거 · DISABLED) — 끝에 지움(남은 수 0 판정)
#   a 탐색기에서 넷을 차례로 골라 Generate DDL(`explorer.pick:gen:ddl` → `sqlprev.dump`) — 본문에 스키마 한정 이름 · 트리거 `ON dbo.<표>` 가 있다
#   b 왕복: 원본을 지우고 본문을 **그대로** CLI 로 실행 → `sys.sql_modules.definition` 이 원래와 같다(글자 그대로 / 공백 · 줄바꿈만 다름을 따로 표기) · `uses_ansi_nulls` · `uses_quoted_identifier` · 스키마 · 트리거 DISABLED 보존
#   보수적 생성(12-31): `uses_ansi_nulls`/`uses_quoted_identifier` 가 OFF 인 모듈만 앞 `SET … OFF` · 뒤 `SET … ON` 으로 두름(ON 이면 SET 줄 0) · 꺼진 트리거는 끝에 `DISABLE TRIGGER` · 정의는 `CREATE OR ALTER` 의 `OR ALTER` 자리가 공백으로 남는 차이뿐
#   키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 삭제) · 서버 · DB · 프로필 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE
P=$NSQL_MSSQL_PROFILE
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/sm-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/sm-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/sm-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/sm-r.sql"; v1_cli run -c "$P" --no-prompt "$W/sm-r.sql" > "$V1_OUT/sm-r.out" 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_MT$$"; V="NSQLT_MV$$"; R="NSQLT_MP$$"; F="NSQLT_MF$$"; G="NSQLT_MG$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
mask() { sed "s/$A/APPDB_A/g; s/$P/<profile>/g; s/$T/<T>/g; s/$V/<V>/g; s/$R/<R>/g; s/$F/<F>/g; s/$G/<G>/g"; }
n_obj() { q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.objects WHERE name IN ('$T', '$V', '$R', '$F', '$G');"; }
# 서명 = 정의 해시(글자 그대로) | 정의 해시(공백 · 줄바꿈 · 탭 뺌) | ansi_nulls | quoted_identifier | 스키마 | 트리거 disabled(아니면 -)
WS="REPLACE(REPLACE(REPLACE(REPLACE(m.definition, ' ', ''), CHAR(13), ''), CHAR(10), ''), CHAR(9), '')"
sig() { q "SELECT ISNULL((SELECT CONVERT(VARCHAR(16), HASHBYTES('SHA2_256', m.definition), 2) + '|' + CONVERT(VARCHAR(16), HASHBYTES('SHA2_256', $WS), 2) + '|' + CAST(m.uses_ansi_nulls AS VARCHAR(2)) + '|' + CAST(m.uses_quoted_identifier AS VARCHAR(2)) + '|' + SCHEMA_NAME(o.schema_id) + '|' + ISNULL((SELECT CAST(tr.is_disabled AS VARCHAR(2)) FROM sys.triggers tr WHERE tr.object_id = o.object_id), '-') FROM sys.objects o JOIN sys.sql_modules m ON m.object_id = o.object_id WHERE o.name = '$1'), 'none') AS nm;"; }
part() { echo "$1" | cut -d'|' -f"$2"; }
known() { if [ "$2" = "$3" ]; then echo "  PASS $V1_NAME $1"; else echo "KNOWN $V1_NAME $1 :: 기대 '$3' · 실제 '$2'(알려진 차이 · 고쳐지면 PASS 로 바뀐다)"; fi; }
run "CREATE TABLE dbo.$T (id INT NOT NULL PRIMARY KEY, name VARCHAR(10));"
run "CREATE VIEW dbo.$V
AS
-- view body comment
SELECT  id,
        name
FROM    dbo.$T
WHERE   id > 0;"
run "SET QUOTED_IDENTIFIER OFF
GO
CREATE PROCEDURE dbo.$R
    @id INT = 1
AS
BEGIN
    SET NOCOUNT ON;
    SELECT name FROM dbo.$T WHERE id = @id;
END
GO
SET QUOTED_IDENTIFIER ON
GO"
run "SET ANSI_NULLS OFF
GO
CREATE FUNCTION dbo.$F (@x INT)
RETURNS INT
AS
BEGIN
    RETURN @x + 1;
END
GO
SET ANSI_NULLS ON
GO"
run "CREATE TRIGGER dbo.$G ON dbo.$T
AFTER INSERT
AS
BEGIN
    SET NOCOUNT ON;
END"
run "DISABLE TRIGGER dbo.$G ON dbo.$T;"
expect_eq "setup-five-temp-objects" "$(n_obj)" "5"
SV=$(sig "$V"); SR=$(sig "$R"); SF=$(sig "$F"); SG=$(sig "$G")
expect_eq "setup-procedure-made-with-quoted-identifier-off" "$(part "$SR" 4)" "0"
expect_eq "setup-function-made-with-ansi-nulls-off" "$(part "$SF" 3)" "0"
expect_eq "setup-trigger-disabled" "$(part "$SG" 6)" "1"
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
# a — 넷의 Generate DDL 본문
v1_gui sm-a "$C:3000:explorer.expand:$A/Views,$C:4500:explorer.expand:$A/Programmability,$C:6000:explorer.expand:$A/Programmability/Stored Procedures,$C:6500:explorer.expand:$A/Stored Procedures,$C:7500:explorer.expand:$A/Programmability/Functions,$C:8000:explorer.expand:$A/Functions,$C:9500:explorer.expand:$A/Tables,$C:12500:explorer.expand:$A/dbo.$T,$C:14500:explorer.expand:Triggers,$C:16500:explorer.dump:$W/sm-a-ex.txt,$C:16700:explorer.select:$A/dbo.$V,$C:17000:explorer.pick:gen:ddl,$C:20500:sqlprev.dump:$W/sm-a-v.txt,$C:20700:explorer.select:$A/dbo.$R,$C:21000:explorer.pick:gen:ddl,$C:24500:sqlprev.dump:$W/sm-a-r.txt,$C:24700:explorer.select:$A/dbo.$F,$C:25000:explorer.pick:gen:ddl,$C:28500:sqlprev.dump:$W/sm-a-f.txt,$C:28700:explorer.select:$G,$C:28800:explorer.selpath:$W/sm-a-gsel.txt,$C:29000:explorer.pick:gen:ddl,$C:32500:sqlprev.dump:$W/sm-a-g.txt,$(X 33000)" 65 "$P"
expect_not a-no-panic "$V1_OUT/sm-a.stderr" "panicked"
body() { tr -d '\r' < "$V1_OUT/sm-a-$1.txt" 2>/dev/null | awk 'f {print} /^---$/ {f=1}' > "$V1_OUT/sm-b-$1.sql"; }
for k in v r f g; do body $k; done
expect "a-view-ddl-schema-qualified" "$V1_OUT/sm-b-v.sql" "dbo.$V"
expect "a-procedure-ddl-schema-qualified" "$V1_OUT/sm-b-r.sql" "dbo.$R"
expect "a-function-ddl-schema-qualified" "$V1_OUT/sm-b-f.sql" "dbo.$F"
expect "a-trigger-ddl-names-trigger" "$V1_OUT/sm-b-g.sql" "$G"
expect "a-trigger-ddl-on-schema-qualified-table" "$V1_OUT/sm-b-g.sql" "dbo.$T"
for k in v r f g; do echo "INFO $V1_NAME a 본문($k) $(wc -l < "$V1_OUT/sm-b-$k.sql" | tr -d ' ')줄 · SET 줄 = $(grep -aci '^ *SET \(ANSI_NULLS\|QUOTED_IDENTIFIER\)' "$V1_OUT/sm-b-$k.sql") · DISABLE 줄 = $(grep -aci 'DISABLE TRIGGER' "$V1_OUT/sm-b-$k.sql") · 첫 줄 = $(grep -av '^ *$' "$V1_OUT/sm-b-$k.sql" | head -1 | mask | cut -c1-90)"; done
setl() { grep -aci "^ *SET $2 $3" "$V1_OUT/sm-b-$1.sql" 2>/dev/null; }
expect_eq "a-view-ddl-has-no-set-lines(옵션 ON 모듈)" "$(grep -aci '^ *SET \(ANSI_NULLS\|QUOTED_IDENTIFIER\)' "$V1_OUT/sm-b-v.sql")" "0"
expect_eq "a-procedure-ddl-wraps-quoted-identifier-off(OFF 앞 · ON 뒤 · ANSI_NULLS 줄 0)" "$(setl r QUOTED_IDENTIFIER OFF)/$(setl r QUOTED_IDENTIFIER ON)/$(grep -aci '^ *SET ANSI_NULLS' "$V1_OUT/sm-b-r.sql")" "1/1/0"
expect_eq "a-function-ddl-wraps-ansi-nulls-off(OFF 앞 · ON 뒤 · QUOTED_IDENTIFIER 줄 0)" "$(setl f ANSI_NULLS OFF)/$(setl f ANSI_NULLS ON)/$(grep -aci '^ *SET QUOTED_IDENTIFIER' "$V1_OUT/sm-b-f.sql")" "1/1/0"
expect_eq "a-trigger-ddl-ends-with-disable-trigger(SET 줄 0)" "$(grep -aci 'DISABLE TRIGGER' "$V1_OUT/sm-b-g.sql")/$(grep -aci '^ *SET \(ANSI_NULLS\|QUOTED_IDENTIFIER\)' "$V1_OUT/sm-b-g.sql")" "1/0"
# b — 왕복: 원본을 지우고 본문 그대로 실행
run "DROP TRIGGER dbo.$G;"; run "DROP VIEW dbo.$V;"; run "DROP PROCEDURE dbo.$R;"; run "DROP FUNCTION dbo.$F;"
expect_eq "b-originals-dropped(표만 남음)" "$(n_obj)" "1"
for k in v r f g; do v1_cli run -c "$P" --no-prompt "$W/sm-b-$k.sql" > "$V1_OUT/sm-b-$k.out" 2>&1 </dev/null; done
cmp_one() { # <이름표> <객체> <원래 서명>
  local n; n=$(sig "$2")
  if [ "$n" = "none" ]; then v1_failmsg "b-$1-recreated" "본문 실행 뒤 객체가 없다: $(grep -ai 'error\|msg' "$V1_OUT/sm-b-$4.out" | head -2 | mask | cut -c1-200)"; return; fi
  echo "  PASS $V1_NAME b-$1-recreated"
  if [ "$(part "$n" 1)" = "$(part "$3" 1)" ]; then echo "  PASS $V1_NAME b-$1-definition-identical"
  elif [ "$(part "$n" 2)" = "$(part "$3" 2)" ]; then echo "  PASS $V1_NAME b-$1-definition-same-but-whitespace"; echo "INFO $V1_NAME b $1 정의 = 공백 · 줄바꿈만 다름"
  else v1_failmsg "b-$1-definition" "정의가 다르다(공백을 빼고도)"; fi
  expect_eq "b-$1-ansi-nulls-kept" "$(part "$n" 3)" "$(part "$3" 3)"
  expect_eq "b-$1-quoted-identifier-kept" "$(part "$n" 4)" "$(part "$3" 4)"
  expect_eq "b-$1-schema-kept" "$(part "$n" 5)" "$(part "$3" 5)"
  expect_eq "b-$1-disabled-kept" "$(part "$n" 6)" "$(part "$3" 6)"
}
cmp_one view "$V" "$SV" v; cmp_one procedure "$R" "$SR" r; cmp_one function "$F" "$SF" f; cmp_one trigger "$G" "$SG" g
# 정리 — 남은 수 0
run "IF OBJECT_ID('dbo.$G') IS NOT NULL DROP TRIGGER dbo.$G;"
run "IF OBJECT_ID('dbo.$V') IS NOT NULL DROP VIEW dbo.$V;"
run "IF OBJECT_ID('dbo.$R') IS NOT NULL DROP PROCEDURE dbo.$R;"
run "IF OBJECT_ID('dbo.$F') IS NOT NULL DROP FUNCTION dbo.$F;"
run "IF OBJECT_ID('dbo.$T') IS NOT NULL DROP TABLE dbo.$T;"
expect_eq "cleanup-no-temp-object-left" "$(n_obj)" "0"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/sm-*
v1_done
