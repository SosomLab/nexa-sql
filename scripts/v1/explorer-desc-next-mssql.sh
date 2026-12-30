#!/usr/bin/env bash
# V1 explorer-desc-next-mssql — SQL Server **실서버**: 설명(코멘트) 일치로 걸러진 행을 검색 상자의 ↓ · Enter 가 고른다(T-209 · 12-31).
#   다음 일치로 가기는 거르기가 남긴 직접 일치 집합을 쓴다 → 이름에는 없고 설명(MS_Description)에만 있는 낱말로도 그 객체가 골라져야 한다.
#   임시 표 둘 `NSQLT_DN<pid>A`(설명 = 낱말 W) · `…B`(설명 없음) — 끝에 지움(남은 수 0 판정). env 가 없으면 SKIP. 격리 홈 · 키는 앱 안 route.
#   d0 설명 포함 끔 = 일치 0   d1 설명 포함 켬 = 표 A 만 남고 ↓ = 표 A(12-31 = KNOWN)   d2 Enter 둘 = 표 A → 표 A(하나뿐이라 제자리 순환)
#   d3 대조: 이름 일치의 ↓ = 표   d4 설명 일치에서 ↓ 둘(관측값 INFO)
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE
P=$NSQL_MSSQL_PROFILE
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/dn-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
v1_set "explorer.filter_expand=on"
q() { printf '%s\n' "$1" > "$V1_OUT/dn-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/dn-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/dn-r.sql"; v1_cli run -c "$P" --no-prompt "$W/dn-r.sql" >/dev/null 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_DN$$"; WD="zqdesc$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
run "CREATE TABLE dbo.${T}A (id INT NOT NULL);
CREATE TABLE dbo.${T}B (id INT NOT NULL);
EXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = N'holds $WD rows', @level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', @level1name = N'${T}A';"
left() { q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.tables WHERE name LIKE '$T%';"; }
expect_eq "setup-two-temp-tables" "$(left)" "2"
expect_eq "setup-description-on-one" "$(q "SELECT CAST(COUNT(*) AS VARCHAR(5)) AS nm FROM sys.extended_properties WHERE name = 'MS_Description' AND major_id = OBJECT_ID('dbo.${T}A') AND minor_id = 0;")" "1"
C="@connected:@after"
objs() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | awk -F'|' '$2 == "object" { printf "%s ", $3 }' | sed 's/ $//'; }
leaf() { head -1 "$V1_OUT/$1" 2>/dev/null | tr -d '\r\n' | sed 's#.* / ##'; }
# go <태그> <on|off> <키…>
go() { local tag=$1 d=$2 t=17000 k="" i=1 key; shift 2
  for key in "$@"; do k="$k,$C:$t:ui.key:$key,$C:$((t + 250)):explorer.selpath:$W/dn-$tag-$i.txt"; t=$((t + 500)); i=$((i + 1)); done
  v1_gui dn-$tag "$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.desc:$d,$C:7500:view.explorer,$C:7800:view.explorer,$C:8100:edit.find,$C:8500:explorer.filter:${FW:-$WD},$C:16500:explorer.header:$W/dn-$tag-h.txt,$C:16700:explorer.dump:$W/dn-$tag-rows.txt$k,$C:$t:file.exit,$C:$((t + 500)):toolbar.pick:project.exit_skip" 50 "$P"
  expect_not $tag-no-panic "$V1_OUT/dn-$tag.stderr" "panicked"; }
go d0 off down
expect_eq "d0-description-off-no-match" "$(objs dn-d0-rows.txt)" ""
go d1 on down
expect_eq "d1-description-on-only-the-described-table" "$(objs dn-d1-rows.txt)" "dbo.${T}A"
#   12-31 실측 = ↓ 는 표가 아니라 그 위 폴더(`Tables (1/n)`)를 고르고 한 번 더 눌러야 표(d4) · Enter 는 바로 표(d2) · 이름 일치의 ↓ 는 바로 표(d3) — 고쳐지면 PASS 로 바뀐다.
if [ "$(leaf dn-d1-1.txt)" = "dbo.${T}A" ]; then v1_pass "d1-down-picks-the-description-match"; else echo "KNOWN $V1_NAME d1-down-picks-the-description-match :: 기대 표 · 실제 '$(leaf dn-d1-1.txt | sed "s/$T/<T>/g; s/([0-9/]*)/(n)/")'(설명 일치에서 ↓ 가 폴더를 고름 · 알려진 차이)"; fi
go d2 on enter enter
expect_eq "d2-enter-picks-the-description-match" "$(leaf dn-d2-1.txt)/$(leaf dn-d2-2.txt)" "dbo.${T}A/dbo.${T}A"
# d3 — 대조: 같은 서버 · 같은 표를 **이름**으로 찾았을 때의 ↓(설명 일치만의 문제인지 가른다) · d4 = 설명 일치에서 ↓ 를 두 번
FW="${T}A" go d3 on down
expect_eq "d3-name-match-down-picks-the-table" "$(objs dn-d3-rows.txt)|$(leaf dn-d3-1.txt)" "dbo.${T}A|dbo.${T}A"
go d4 on down down
echo "INFO $V1_NAME d4 설명 일치 ↓ 둘 = $(leaf dn-d4-1.txt | sed "s/$T/<T>/g; s/([0-9/]*)/(n)/") → $(leaf dn-d4-2.txt | sed "s/$T/<T>/g; s/([0-9/]*)/(n)/") · 선택 경로 = $(head -1 "$V1_OUT/dn-d4-1.txt" 2>/dev/null | tr -d '\r' | sed "s/$T/<T>/g; s/$A/APPDB_A/g; s/([0-9/]*)/(n)/g; s/^[^/]*/<server> /" | cut -c1-120)"
echo "INFO $V1_NAME d1 머리 = $(tr -d '\r' < "$V1_OUT/dn-d1-h.txt" 2>/dev/null | sed 's/^[^|]*|//' | tr '\n' ';' | cut -c1-120) · 행 = $(objs dn-d1-rows.txt | sed "s/$T/<T>/g") · ↓ 선택 끝 = $(leaf dn-d1-1.txt | sed "s/$T/<T>/g; s/([0-9/]*)/(n)/")"
run "IF OBJECT_ID('dbo.${T}A') IS NOT NULL DROP TABLE dbo.${T}A;
IF OBJECT_ID('dbo.${T}B') IS NOT NULL DROP TABLE dbo.${T}B;"
expect_eq "cleanup-no-temp-table-left" "$(left)" "0"
[ "$_v1_fail" = 0 ] && [ -z "${V1_KEEP:-}" ] && rm -f "$V1_OUT"/dn-*
v1_done
