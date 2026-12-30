#!/usr/bin/env bash
# win-objlink-reveal-e2e.sh — Ctrl 객체 링크 우클릭 ▸ "객체 탐색기에서 보기" E2E(10-01 ㉗ · docs/96 §8).
#   격리 홈에 실제 프로필을 복사해 GUI를 기동 명령으로만 몬다(키 주입 0 · docs/61 §4).
#   ① 테이블 링크(`SELECT * FROM <테이블>`) → `objlink.reveal:<이름>` → 탐색기 선택 경로 = `… / Tables (n) / <테이블>` · 트리 덤프에 그 객체 행
#   ② 패키지 멤버(`pkg.proc` · 실서버의 첫 패키지 프로시저 · 없으면 SKIP) → 선택 경로 = `… / Packages / PKG / Procedures / PROC`
#   ③ 없는 이름(`nsqlt_no_such_table`) = 링크가 미확인이라 reveal 안 됨(ok=false · 선택 없음)
#   ④ 두 연결(-s 두 번째 프로필 먼저 접속 + -p 추가) → 두 번째 칸에서 선택 + `visible=true`(세트 공용 스크롤 · ㉗-b)
#   ⑥ EDU01 계정 · 소문자 trx_demand · 첫 시도 바로가기(㉗-f 사용자 요청)
#   ⑦ APPDB_SB(-b) 접속 뒤 APPDB(-p) 추가 → 첫 시도 메뉴 활성(reveal=true)·바로가기(㉗-g 사용자 보고 재현)
#   ⑧ 메뉴 경로(우클릭 → 재분석 → 확정 · ㉗-k) + 5) 시점 탐색기 추종(㉗-j)
#   ⑤ 시스템 객체(㉙): `DBMS_XPLAN.DISPLAY_CURSOR` 루틴 링크 + 시그니처 · `all_tables` 사전 객체 · 모르는 패키지는 링크 아님(`objlink.dump`)
#
# 사용: scripts/win-objlink-reveal-e2e.sh -o <출력폴더> [-g target/debug/nexa-sql.exe] [-n target/debug/nsql.exe] [-p APPDB] [-t 테이블(없으면 user_tables 첫 것)] [-s EDU01] [-b APPDB_SB] [-P <실제 설정 폴더>]
export MSYS2_ENV_CONV_EXCL="${MSYS2_ENV_CONV_EXCL:+$MSYS2_ENV_CONV_EXCL;}NSQL_STARTUP_CMD"   # Git Bash 가 기동 명령 값(`a:b:c`)을 경로 목록으로 보고 `;` 로 바꿔 넘기지 않게(T-596 · 12-30)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
. "$ROOT/scripts/lib/timeout.sh"   # macOS = GNU timeout 없음 → 대역(130차 mac)
OUT=""; EXE="$ROOT/target/debug/nexa-sql.exe"; NSQL="$ROOT/target/debug/nsql.exe"; PROFILE="APPDB"; TABLE=""; SECOND="EDU01"; THIRD="APPDB_SB"; PROF="${APPDATA:-$HOME/.config}/nexa-sql"
while getopts "o:g:n:p:t:s:b:P:" o; do case $o in o) OUT=$OPTARG;; g) EXE=$OPTARG;; n) NSQL=$OPTARG;; p) PROFILE=$OPTARG;; t) TABLE=$OPTARG;; s) SECOND=$OPTARG;; b) THIRD=$OPTARG;; P) PROF=$OPTARG;; esac; done
[ -n "$OUT" ] || { echo "usage: -o <out dir> [-g gui] [-n cli] [-p profile] [-t table] [-P real-config-dir]"; exit 2; }
mkdir -p "$OUT"; H="$OUT/home"; rm -rf "$H"; mkdir -p "$H"
[ -d "$PROF/profiles" ] && cp -R "$PROF/profiles" "$H/" && cp "$PROF/device.key" "$H/" 2>/dev/null
printf 'ui.lang=ko\ndemo.prompted=on\nexplorer.details=off\nwindow.main_size=1400x900\n' > "$H/settings.conf"
export NSQL_HOME="$H"
REPORT="$OUT/objlink-reveal-e2e.txt"; : > "$REPORT"
say() { echo "$*"; echo "$*" >> "$REPORT"; }
pass=0; fail=0; skip=0
sk()  { say "  SKIP  $1"; skip=$((skip+1)); }
# 이 PC 볼트에 그 프로필이 있는가(없으면 그 구간은 건너뜀 · 10-11 Linux 전수에서 EDU01·APPDB_SB 부재로 FAIL 하던 것).
has_prof() { "$NSQL" conn list 2>/dev/null | grep -qE "^$1[[:space:]]"; }
ok()  { say "  PASS  $1"; pass=$((pass+1)); }
bad() { say "  FAIL  $1"; fail=$((fail+1)); [ -n "${2:-}" ] && echo "$2" | head -12 | sed 's/^/        /' | tee -a "$REPORT" >/dev/null; }
chk() { if echo "$3" | grep -qE -- "$2"; then ok "$1"; else bad "$1 (기대 $2)" "$3"; fi; }
run_gui() { # $1 = sql 파일 · $2 = 링크 이름 · $3 = 선택 경로 파일 · $4 = 덤프 파일 · $5 = 로그 접미
  local fw; fw=$(cygpath -w "$1" 2>/dev/null || echo "$1"); rm -f "$3" "$4"
  NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="@connected:open:$fw,@after:7000:objlink.reveal:$2,@after:12500:explorer.selpath:$3,@after:13000:explorer.dump:$4" \
    timeout -s KILL 16 "$EXE" "$PROFILE" > "$OUT/gui$5.stdout" 2> "$OUT/gui$5.stderr"
}
say "=== Ctrl 링크 ▸ 객체 탐색기에서 보기 E2E · 프로필 $PROFILE · 테이블 $TABLE · $(date '+%F %T')"

say "--- ① 테이블 링크"
if [ -z "$TABLE" ]; then
  Q0="$OUT/tbl.sql"; printf "SELECT table_name FROM (SELECT table_name FROM user_tables ORDER BY table_name) WHERE ROWNUM = 1
" > "$Q0"
  TABLE=$("$NSQL" run -c "$PROFILE" "$Q0" 2>/dev/null | grep -oE '^[A-Z0-9_$#]+$' | grep -vE '^(TABLE_NAME)$' | head -1)
fi
say "        테이블 = $TABLE"
F1="$OUT/t1.sql"; printf 'SELECT *\nFROM %s\nWHERE 1=1;\n' "$TABLE" > "$F1"; S1="$OUT/sel1.txt"; D1="$OUT/tree1.txt"
run_gui "$F1" "$TABLE" "$S1" "$D1" 1
if [ -s "$S1" ]; then
  s1=$(cat "$S1"); say "        > $s1"
  chk "① 선택 = Tables 폴더 아래 $TABLE" "/ Tables( \([0-9]+\))? / $TABLE\$" "$s1"
  t1=$(cat "$D1" 2>/dev/null); chk "① 트리에 그 객체 행(펼쳐져 보임)" "\|object\|$TABLE\|" "$t1"
  chk "① 선택 행이 화면 안(스크롤 맞춤)" "^visible=true$" "$s1"
else bad "① 선택 경로 없음(reveal 실패 · 상태줄 = $(grep -o 'objlink.reveal [^"]*' "$OUT/gui1.stdout" | tail -1))" "$(tail -3 "$OUT/gui1.stderr")"; fi

say "--- ② 패키지 멤버 링크"
Q="$OUT/pkg.sql"; printf "SELECT object_name || '.' || procedure_name AS X FROM user_procedures WHERE object_type = 'PACKAGE' AND procedure_name IS NOT NULL AND ROWNUM = 1\n" > "$Q"
PM=$("$NSQL" run -c "$PROFILE" "$Q" 2>/dev/null | grep -oE '^[A-Z0-9_$#]+\.[A-Z0-9_$#]+$' | head -1)
if [ -n "$PM" ]; then
  PKG=${PM%%.*}; PRC=${PM#*.}
  F2="$OUT/t2.sql"; printf 'BEGIN\n  %s.%s;\nEND;\n/\n' "$PKG" "$PRC" > "$F2"; S2="$OUT/sel2.txt"; D2="$OUT/tree2.txt"
  run_gui "$F2" "$PM" "$S2" "$D2" 2
  if [ -s "$S2" ]; then
    s2=$(cat "$S2"); say "        > $s2"
    chk "② 선택 = Packages / $PKG / Procedures / $PRC" "/ Packages( \([0-9]+\))? / $PKG / Procedures( \([0-9]+\))? / $PRC\$" "$s2"
    chk "② 선택 행이 화면 안" "^visible=true$" "$s2"
  else bad "② 선택 경로 없음($PM)" "$(tail -3 "$OUT/gui2.stderr")"; fi
else
  say "  SKIP  ② 패키지 프로시저가 없다(user_procedures)"
fi

say "--- ③ 없는 객체 = 메뉴 비활성(reveal 안 됨)"
F3="$OUT/t3.sql"; printf 'SELECT * FROM nsqlt_no_such_table;\n' > "$F3"; S3="$OUT/sel3.txt"; D3="$OUT/tree3.txt"
run_gui "$F3" "nsqlt_no_such_table" "$S3" "$D3" 3
if [ -f "$S3" ]; then
  s3=$(cat "$S3"); say "        > $s3"; echo "$s3" | grep -qE "/ (Tables|Views|Packages|Procedures)" && bad "③ 객체가 선택됐다" "$s3" || ok "③ 미확인 링크 = 객체 선택 없음(기본 선택 = 스키마)"
else bad "③ 덤프 없음" "$(tail -3 "$OUT/gui3.stderr")"; fi
if has_prof "$SECOND"; then
say "--- ④ 두 연결(같은 서버 · $SECOND 먼저 + $PROFILE 추가) = 두 번째 연결 칸에서 찾고 화면 안에 보임(㉗-b)"
F4="$OUT/t4.sql"; cp "$F1" "$F4"; S4="$OUT/sel4.txt"; D4="$OUT/tree4.txt"; rm -f "$S4" "$D4"; fw4=$(cygpath -w "$F4" 2>/dev/null || echo "$F4")
NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="@connected:connect:$PROFILE,@after:6000:open:$fw4,@after:11000:objlink.reveal:$TABLE,@after:16000:explorer.selpath:$S4,@after:16500:explorer.dump:$D4" \
  timeout -s KILL 19 "$EXE" "$SECOND" > "$OUT/gui4.stdout" 2> "$OUT/gui4.stderr"
if [ -s "$S4" ]; then
  s4=$(cat "$S4"); say "        > $(echo "$s4" | tr '\n' ' ')"
  chk "④ 선택 = $PROFILE 칸의 Tables / $TABLE" "/ Tables( \([0-9]+\))? / $TABLE\$" "$s4"
  chk "④ 선택 행이 화면 안(두 번째 칸이라도 스크롤 맞춤)" "^visible=true$" "$s4"
else bad "④ 선택 경로 없음" "$(tail -3 "$OUT/gui4.stderr")"; fi
else sk "④ 건너뜀: 프로필 $SECOND 없음(이 PC 볼트)"; fi
say "--- ⑤ 시스템 객체 링크(㉙ · 메타에 없는 DBMS_XPLAN·ALL_TABLES = 내장 표로 판정 · 툴팁 = 시그니처)"
F5="$OUT/t5.sql"; printf "SELECT *\nFROM TABLE (DBMS_XPLAN.DISPLAY_CURSOR(NULL, NULL, 'ALLSTATS LAST')) A;\nSELECT owner, table_name FROM all_tables WHERE ROWNUM < 3;\nSELECT nsqlt_no_such_pkg.foo(1) FROM dual;\n" > "$F5"
L5="$OUT/links5.txt"; rm -f "$L5"; fw5=$(cygpath -w "$F5" 2>/dev/null || echo "$F5")
NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="@connected:open:$fw5,@after:7000:objlink.dump:$L5" \
  timeout -s KILL 11 "$EXE" "$PROFILE" > "$OUT/gui5.stdout" 2> "$OUT/gui5.stderr"
if [ -s "$L5" ]; then
  l5=$(cat "$L5"); echo "$l5" | sed 's/^/        > /' | tee -a "$REPORT" >/dev/null
  chk "⑤ DBMS_XPLAN.DISPLAY_CURSOR = 루틴 링크(known) + 시그니처 설명" "^Routine\|DBMS_XPLAN\.DISPLAY_CURSOR\|true\|DBMS_XPLAN\.DISPLAY_CURSOR\(" "$l5"
  chk "⑤ all_tables = 사전 객체 링크(known)" "^Table\|all_tables\|true\|" "$l5"
  echo "$l5" | grep -qiE "nsqlt_no_such_pkg[^|]*\|true\|" && bad "⑤ 없는 패키지가 known 링크가 됐다" "$l5" || ok "⑤ 모르는 패키지(nsqlt_no_such_pkg.foo · 호출 자리)는 링크 아님"
else bad "⑤ 링크 덤프 없음" "$(tail -3 "$OUT/gui5.stderr")"; fi
# ⑥ 사용자 10-01 ㉗-f: EDU01 계정으로 접속해 **소문자** `trx_demand`를 첫 시도에 바로가기(Tables 미확장 상태 · 재시도 없음).
if has_prof "$SECOND"; then
say "--- ⑥ $SECOND 계정 · 소문자 trx_demand · 첫 시도"
F6="$OUT/t6.sql"; printf 'SELECT\n\t*\nFROM\n\ttrx_demand A\nWHERE 1=1\n;\n' > "$F6"; S6="$OUT/sel6.txt"; D6="$OUT/tree6.txt"; rm -f "$S6" "$D6"; fw6=$(cygpath -w "$F6" 2>/dev/null || echo "$F6")
NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="@connected:open:$fw6,@after:7000:objlink.reveal:trx_demand,@after:12500:explorer.selpath:$S6,@after:13000:explorer.dump:$D6" \
  timeout -s KILL 16 "$EXE" "$SECOND" > "$OUT/gui6.stdout" 2> "$OUT/gui6.stderr"
if [ -s "$S6" ]; then
  s6=$(cat "$S6"); say "        > $(echo "$s6" | head -2 | tr '\n' ' ')"
  chk "⑥ 첫 시도에 선택 = $SECOND / Tables / TRX_DEMAND" "/ $SECOND / Tables( \([0-9]+\))? / TRX_DEMAND\$" "$s6"
  chk "⑥ 선택 행이 화면 안" "^visible=true$" "$s6"
  t6=$(cat "$D6" 2>/dev/null); chk "⑥ 트리에 TRX_DEMAND 행(Tables 펼쳐짐)" "\|object\|TRX_DEMAND\|" "$t6"
else bad "⑥ 선택 경로 없음" "$(tail -3 "$OUT/gui6.stderr")"; fi
else sk "⑥ 건너뜀: 프로필 $SECOND 없음(이 PC 볼트)"; fi
# ⑦ 사용자 10-01 ㉗-g: APPDB_SB(-b) 접속 뒤 APPDB(-p) 추가 → 첫 시도에 "탐색기에서 보기" 활성(`reveal=true`) + 선택 + 화면 안.
if has_prof "$THIRD"; then
say "--- ⑦ $THIRD 접속 뒤 $PROFILE 추가 · 첫 시도 메뉴 활성·바로가기"
F7="$OUT/t7.sql"; cp "$F1" "$F7"; S7="$OUT/sel7.txt"; L7="$OUT/links7.txt"; rm -f "$S7" "$L7"; fw7=$(cygpath -w "$F7" 2>/dev/null || echo "$F7")
NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="@connected:connect:$PROFILE,@after:6000:open:$fw7,@after:7500:objlink.dump:$L7,@after:8000:objlink.reveal:$TABLE,@after:14000:explorer.selpath:$S7" \
  timeout -s KILL 17 "$EXE" "$THIRD" > "$OUT/gui7.stdout" 2> "$OUT/gui7.stderr"
if [ -s "$L7" ] && [ -s "$S7" ]; then
  l7=$(cat "$L7"); s7=$(cat "$S7"); say "        > $(head -1 "$L7")"; say "        > $(echo "$s7" | head -2 | tr '\n' ' ')"
  chk "⑦ 메뉴 판정 = 활성(reveal=true · 7.5초)" "^Table\|$TABLE\|true\|[^|]*\|reveal=true$" "$l7"
  chk "⑦ 첫 시도에 선택 = $PROFILE 칸 Tables / $TABLE" "/ Tables( \([0-9]+\))? / $TABLE\$" "$s7"
  chk "⑦ 선택 행이 화면 안" "^visible=true$" "$s7"
else bad "⑦ 덤프 없음(links $([ -s "$L7" ] && echo o || echo x) · sel $([ -s "$S7" ] && echo o || echo x))" "$(tail -3 "$OUT/gui7.stderr")"; fi
else sk "⑦ 건너뜀: 프로필 $THIRD 없음(이 PC 볼트)"; fi
# ⑧ 사용자 10-01 ㉗-k: **메뉴 경로** — EDU01 접속 → 새 편집창 → 붙여넣기 → 같은 탭에 APPDB 추가 → 우클릭 메뉴 열기(`objlink.menu`) →
#    항목으로 가는 동안 선적재 응답으로 재분석되는 상황을 강제(`objlink.resync`) → 항목 확정(`objlink.pick:objlink.reveal`) = 첫 시도에 선택.
#    (종전엔 재분석이 `menu_link`를 지워 항목을 눌러도 아무 동작도 하지 않았다 — 사용자 로그 `[objlink] menu … reveal=true` 뒤 `[reveal]` 없음)
if has_prof "$SECOND"; then
say "--- ⑧ 메뉴 경로(우클릭 → 재분석 → 확정) · $SECOND → $PROFILE 같은 탭 · 5) 시점 탐색기 추종"
F8="$OUT/t8.sql"; cp "$F1" "$F8"; S8="$OUT/sel8.txt"; P8="$OUT/sel8_pre.txt"; L8="$OUT/log8.txt"; rm -f "$S8" "$P8" "$L8"; fw8=$(cygpath -w "$F8" 2>/dev/null || echo "$F8")
NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="@connected:file.new,@after:4000:editor.paste:$fw8,@after:5000:connect:$PROFILE,@after:8000:explorer.selpath:$P8,@after:9000:objlink.menu:$TABLE,@after:9500:objlink.resync,@after:10000:objlink.pick:objlink.reveal,@after:14500:explorer.selpath:$S8,@after:15000:log.dump:$L8" \
  timeout -s KILL 18 "$EXE" "$SECOND" > "$OUT/gui8.stdout" 2> "$OUT/gui8.stderr"
if [ -s "$S8" ]; then
  p8=$(cat "$P8" 2>/dev/null); s8=$(cat "$S8"); l8=$(cat "$L8" 2>/dev/null)
  say "        > 5) $(echo "$p8" | head -1)"; say "        > 7) $(echo "$s8" | head -2 | tr '\n' ' ')"
  chk "⑧ 5) APPDB 추가 접속 뒤 탐색기 = APPDB 칸 현재 스키마로 이동(㉗-j)" "^APPDB / APPDB$" "$(echo "$p8" | head -1)"
  chk "⑧ 메뉴 확정이 동작에 닿음(로그 pick)" "\[objlink\] pick id=objlink.reveal link=" "$l8"
  chk "⑧ 7) 첫 시도에 선택 = $PROFILE / Tables / $TABLE" "/ $PROFILE / Tables( \([0-9]+\))? / $TABLE\$" "$s8"
  chk "⑧ 선택 행이 화면 안" "^visible=true$" "$s8"
else bad "⑧ 선택 경로 없음" "$(tail -3 "$OUT/gui8.stderr")"; fi
else sk "⑧ 건너뜀: 프로필 $SECOND 없음(이 PC 볼트)"; fi
say ""; say "== 합계: 통과 $pass · 실패 $fail · 건너뜀 $skip  ($(date '+%F %T'))"
exit $fail
