#!/usr/bin/env bash
# V1 insert-now — 편집기 "지금 넣기"(T-331 · D-590 ④): 명령 `edit.insert_now_date|_time|_datetime|_ts`가 캐럿마다 지금 일자·시간·일시·타임스탬프를
#   **방언별 리터럴**로 넣는다(방언 = 접속 중이면 세션 · 아니면 마지막 접속 대상 · 아무것도 없으면 기본 Oracle).
#   헤드리스 · 격리 홈 · 입력 주입 0 · 클립보드 0(줄바꿈은 `editor.paste:<파일>` = 파일 글). 판정 = `editor.dump` 본문 · `palette.dump`.
#   n  접속 없음(기본 방언) — 빈 문서에 네 명령 → 줄마다 Oracle 꼴
#   s  SQLite 로컬 파일 접속 — `'YYYY-MM-DD'` · `'HH:MM:SS'` · `'… …'` · `'… ….fff'`
#   c  선택이 있으면 선택을 바꾼다 · 캐럿 둘 = 두 자리 모두
#   d  되돌리기 한 번 = 원문 · 팔레트에 네 항목
#   e  실서버(env NSQL_ORACLE_PROFILE · NSQL_MSSQL_PROFILE · NSQL_PG_PROFILE 중 있는 것) — 접속 뒤 넣은 네 리터럴을 CLI로 `SELECT`해 오류 0(읽기만 · 객체 없음)
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/in-*.txt
printf '\n' > "$V1_OUT/in-nl.txt"; : > "$V1_OUT/in-empty.sql"
printf 'abc XYZ def\n' > "$V1_OUT/in-sel.sql"; printf 'a1\nb2\n' > "$V1_OUT/in-multi.sql"; printf 'hello\n' > "$V1_OUT/in-undo.sql"
body() { tail -n +2 "$1" 2>/dev/null | tr -d '\r'; }
# 네 리터럴을 줄마다(빈 문서) — <태그> <접두(@connected: 또는 빈)> [인자…]
four() { local tag=$1 p=$2; shift 2
  v1_gui "$tag" "open:$W/in-empty.sql,${p}@after:1500:editor.caret:0,${p}@after:1700:edit.insert_now_date,${p}@after:1800:editor.paste:$W/in-nl.txt,${p}@after:1900:edit.insert_now_time,${p}@after:2000:editor.paste:$W/in-nl.txt,${p}@after:2100:edit.insert_now_datetime,${p}@after:2200:editor.paste:$W/in-nl.txt,${p}@after:2300:edit.insert_now_ts,${p}@after:2600:editor.dump:$W/in-$tag.txt,${p}@after:2900:file.exit,${p}@after:3400:toolbar.pick:project.exit_skip" 40 "$@"
  expect_not "$tag-no-panic" "$V1_OUT/$tag.stderr" "panicked"; }
# 줄 판정 — <검사> <태그> <줄 번호> <정규식(grep -E · 줄 전체)>
line_is() { local l; l=$(body "$V1_OUT/in-$2.txt" | sed -n "$3p")
  if printf '%s\n' "$l" | grep -qE "^$4\$"; then v1_pass "$1"; else v1_failmsg "$1" "줄 $3 = '$l'"; fi; }
D='[0-9]{4}-[0-9]{2}-[0-9]{2}'; T='[0-9]{2}:[0-9]{2}:[0-9]{2}'; F='\.[0-9]{3}'
check4() { local tag=$1 d=$2
  case $d in
    oracle) line_is "$tag-date" "$tag" 1 "DATE '$D'"; line_is "$tag-time" "$tag" 2 "'$T'"
            line_is "$tag-datetime" "$tag" 3 "TO_DATE\('$D $T', 'YYYY-MM-DD HH24:MI:SS'\)"; line_is "$tag-ts" "$tag" 4 "TIMESTAMP '$D $T$F'" ;;
    sqlite) line_is "$tag-date" "$tag" 1 "'$D'"; line_is "$tag-time" "$tag" 2 "'$T'"
            line_is "$tag-datetime" "$tag" 3 "'$D $T'"; line_is "$tag-ts" "$tag" 4 "'$D $T$F'" ;;
    mssql)  line_is "$tag-date" "$tag" 1 "CAST\('$D' AS date\)"; line_is "$tag-time" "$tag" 2 "CAST\('$T' AS time\(0\)\)"
            line_is "$tag-datetime" "$tag" 3 "CAST\('$D $T' AS datetime2\(0\)\)"; line_is "$tag-ts" "$tag" 4 "CAST\('$D $T$F' AS datetime2\(3\)\)" ;;
    postgres) line_is "$tag-date" "$tag" 1 "DATE '$D'"; line_is "$tag-time" "$tag" 2 "TIME '$T'"
            line_is "$tag-datetime" "$tag" 3 "TIMESTAMP '$D $T'"; line_is "$tag-ts" "$tag" 4 "TIMESTAMP '$D $T$F'" ;;
  esac; }

# n — 접속 없음(기본 방언 = Oracle)
v1_home en
four n ""
check4 n oracle
# c · d — 선택 바꾸기 · 캐럿 둘 · 되돌리기 · 팔레트(접속 없음 = Oracle 꼴)
#   하위 판정마다 따로 띄운다 — 고친(저장 안 한) 탭을 `file.close_tab`으로 닫으면 닫기 확인이 걸려 뒤 명령이 편집기에 닿지 않는다(12-10 첫 실행).
EXIT="@after:2800:file.exit,@after:3300:toolbar.pick:project.exit_skip"
v1_gui c1 "open:$W/in-sel.sql,@after:1500:editor.regions:4-7,@after:1700:edit.insert_now_date,@after:2000:editor.dump:$W/in-c1.txt,$EXIT" 30
v1_gui c2 "open:$W/in-multi.sql,@after:1500:editor.regions:2;5,@after:1700:edit.insert_now_time,@after:2000:editor.dump:$W/in-c2.txt,@after:2200:edit.undo,@after:2500:editor.dump:$W/in-c3.txt,$EXIT" 30
v1_gui d1 "open:$W/in-undo.sql,@after:1500:editor.caret:5,@after:1700:edit.insert_now_ts,@after:2000:editor.dump:$W/in-d1.txt,@after:2200:edit.undo,@after:2500:editor.dump:$W/in-d2.txt,$EXIT" 30
v1_gui p "@after:1500:view.palette,@after:1900:palette.query:Insert Now,@after:2400:palette.dump:$W/in-p.txt,$EXIT" 30
for t in c1 c2 d1 p; do expect_not "$t-no-panic" "$V1_OUT/$t.stderr" "panicked"; done
line_is c1-selection-replaced c1 1 "abc DATE '$D' def"
line_is c2-two-carets-line1 c2 1 "a1'$T'"
line_is c2-two-carets-line2 c2 2 "b2'$T'"
expect_eq c3-undo-multi-restores "$(body "$V1_OUT/in-c3.txt")" "$(printf 'a1\nb2')"
line_is d1-ts-inserted d1 1 "helloTIMESTAMP '$D $T$F'"
expect_eq d2-undo-once-restores "$(body "$V1_OUT/in-d2.txt")" "hello"
for k in "Insert Now: Date Literal" "Insert Now: Time Literal" "Insert Now: Date and Time Literal" "Insert Now: Timestamp Literal (fractional seconds)"; do
  expect "palette-has-${k#Insert Now: }" "$V1_OUT/in-p.txt" "$k"; done
rm -rf "$V1_HOME"; V1_HOME=""

# s — SQLite 로컬 파일 접속
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
four s "@connected:" lite
check4 s sqlite
expect_eq s-sqlite-runs "$(body "$V1_OUT/in-s.txt" | sed 's/^/SELECT /; s/$/;/' | "$V1_NSQL" run -c lite --no-prompt -f tsv - 2>&1 | grep -ac 'error\|Error')" "0"
rm -rf "$V1_HOME"; V1_HOME=""

# e — 실서버(있는 프로필만 · 읽기만)
for d in oracle mssql postgres; do
  case $d in oracle) P=${NSQL_ORACLE_PROFILE:-};; mssql) P=${NSQL_MSSQL_PROFILE:-};; postgres) P=${NSQL_PG_PROFILE:-};; esac
  [ -n "$P" ] || { echo "SKIP $V1_NAME e-$d env 없음(실서버 프로필 이름은 env로 · 익명화)"; continue; }
  v1_home en 1
  if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME e-$d 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; continue; fi
  four "e$d" "@connected:" "$P"
  check4 "e$d" "$d"
  fr=""; [ $d = oracle ] && fr=" FROM dual"
  body "$V1_OUT/in-e$d.txt" | sed "s/^/SELECT /; s/\$/ AS v$fr;/" > "$V1_OUT/in-e$d.sql"
  "$V1_NSQL" run -c "$P" --no-prompt -f tsv - < "$V1_OUT/in-e$d.sql" > "$V1_OUT/in-e$d.out" 2>&1; rc=$?
  expect_eq "e$d-server-runs(rc · 오류 줄)" "rc=$rc err=$(grep -aciE 'ORA-[0-9]|^ERROR|Msg [0-9]+|error' "$V1_OUT/in-e$d.out")" "rc=0 err=0"
  rm -rf "$V1_HOME"; V1_HOME=""
done
v1_done
