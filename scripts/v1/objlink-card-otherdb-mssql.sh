#!/usr/bin/env bash
# objlink-card-otherdb-mssql.sh — 링크 카드 버튼의 다른 DB 차단(T-599 · T-275 · D-613 ① · 훅 `objlink.card:<버튼 id>` · 12-31).
#   A = 프로필의 현재 DB · B = 다른 DB(env NSQL_MSSQL_DB2). 임시 표를 두 DB 에 같은 이름으로(행은 a… / b…) · 끝에 지운다.
#   카드는 앱 안 포인터 사건 `ui.move:x/y` 로 이름 위에 머물러 띄운다(OS 커서 · 포커스를 건드리지 않는다).
#   p 머무를 자리 찾기(본문 첫 줄을 훑어 카드가 뜨는 자리 하나)   n 카드가 없을 때 = `objlink.card … false`
#   r1 다른 DB 표(3부 이름)의 카드 `card.rows` · `card.tbledit` = 받아지면 그 수만큼 blocked 줄 · 탭은 늘지 않고 행을 읽지 않는다
#   v 다른 DB 표의 카드 `card.reveal` = 탐색기가 그 DB 의 표를 고름   r3 세션 DB 를 3부 이름으로 적음 = 차단 0 · 정상
#   r2 현재 DB 표(2부 이름)의 카드 `card.rows` = 정상(제 DB 의 행)
#   서버 · DB 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE NSQL_MSSQL_DB2
P=$NSQL_MSSQL_PROFILE; B=$NSQL_MSSQL_DB2
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/oc-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/oc-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/oc-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/oc-r.sql"; v1_cli run -c "$P" --no-prompt "$W/oc-r.sql" >/dev/null 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_OC$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
run "CREATE TABLE dbo.$T (id INT NOT NULL, name VARCHAR(10));
INSERT INTO dbo.$T VALUES (1, 'a1'), (2, 'a2');
USE [$B];
CREATE TABLE dbo.$T (id INT NOT NULL, name VARCHAR(10));
INSERT INTO dbo.$T VALUES (9, 'b9');"
left() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].sys.tables WHERE name = '$T') AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].sys.tables WHERE name = '$T') AS VARCHAR(5)) AS nm;"; }
expect_eq "setup-temp-table-in-both-dbs" "$(left)" "1/1"
blocked() { grep -ac "\[otherdb\] blocked${2:+ $2 }" "$V1_OUT/$1" 2>/dev/null; }
ntabs() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep -ac '|unsaved='; }
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
# 본문 = 한 줄 가득 같은 이름(머무를 자리를 넉넉하게)
line() { local n=$1 o="SELECT * FROM" i; for i in 1 2 3 4 5 6; do o="$o $n x$i,"; done; echo "${o%,};"; }
line "[$B].dbo.$T" > "$V1_OUT/oc-b.sql"; line "dbo.$T" > "$V1_OUT/oc-a.sql"
v1_scale
# p — 자리 찾기: 첫 줄 높이 후보 × 가로 후보를 차례로 머물러 `card.reveal` 이 받아지는(= 카드가 떠 있는) 첫 자리
PTS="520/118 640/118 520/128 640/128 520/108 640/108 520/138 640/138 760/118 760/128"
cmd="$C:1500:open:$W/oc-a.sql"; t=9000; i=0
for pt in $PTS; do x=${pt%/*}; y=${pt#*/}; cmd="$cmd,$C:$t:ui.move:$(v1_xy 1300 850),$C:$((t + 300)):ui.move:$(v1_xy $x $y),$C:$((t + 1900)):objlink.card:card.copy,$C:$((t + 2000)):status.dump:$W/oc-p$i.txt"; t=$((t + 2300)); i=$((i + 1)); done
v1_gui oc-p "$cmd,$(X $t)" 70 "$P"
expect_not p-no-panic "$V1_OUT/oc-p.stderr" "panicked"
HIT=""; i=0; for pt in $PTS; do if [ -f "$V1_OUT/oc-p$i.txt" ] && ! grep -q 'objlink.card card.copy false' "$V1_OUT/oc-p$i.txt"; then HIT=$pt; break; fi; i=$((i + 1)); done
echo "INFO $V1_NAME p 후보별 상태줄 = $(i=0; for pt in $PTS; do printf '%s:%s ; ' "$pt" "$(head -1 "$V1_OUT/oc-p$i.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-40)"; i=$((i + 1)); done)"
if [ -z "$HIT" ]; then
  echo "SKIP $V1_NAME 카드를 띄울 자리를 찾지 못함(카드 훅 판정 불가)"
else
  HX=$(v1_xy ${HIT%/*} ${HIT#*/}); AWAY=$(v1_xy 1300 850)
  echo "INFO $V1_NAME p 카드가 뜬 자리(배율 1 기준) = $HIT"
  # n — 카드가 없을 때
  v1_gui oc-n "$C:1500:open:$W/oc-a.sql,$C:8000:ui.move:$AWAY,$C:9000:objlink.card:card.rows,$C:9200:status.dump:$W/oc-n.txt,$(X 9500)" 40 "$P"
  expect "n-no-card-reports-false" "$V1_OUT/oc-n.txt" "objlink.card card.rows false"
  # r1 · t1 — 다른 DB 표(3부 이름)의 카드: 같은 줄의 가로 후보마다 `card.copy`(카드가 떠 있는가) → `card.rows` → `card.tbledit` 를 차례로
  BX="430 520 610 700 790 880"; Y=${HIT#*/}
  cmd="$C:1500:open:$W/oc-b.sql,$C:8500:tabs.dump:$W/oc-r1-t0.txt"; t=9000
  for x in $BX; do for b in copy rows tbledit; do cmd="$cmd,$C:$t:ui.move:$AWAY,$C:$((t + 300)):ui.move:$(v1_xy $x $Y),$C:$((t + 1900)):objlink.card:card.$b,$C:$((t + 2000)):status.dump:$W/oc-r1-$x-$b.txt"; t=$((t + 2300)); done; done
  v1_gui oc-r1 "$cmd,$C:$((t + 1500)):tabs.dump:$W/oc-r1-t1.txt,$C:$((t + 1600)):grid.dump:$W/oc-r1-g.txt,$C:$((t + 1700)):log.dump:$W/oc-r1-log.txt,$(X $((t + 2000)))" 90 "$P"
  expect_not r1-no-panic "$V1_OUT/oc-r1.stderr" "panicked"
  acc() { [ -f "$V1_OUT/oc-r1-$1-$2.txt" ] && ! grep -q "objlink.card card.$2 false" "$V1_OUT/oc-r1-$1-$2.txt"; }
  NC=0; NR=0; NT=0; for x in $BX; do acc $x copy && NC=$((NC + 1)); acc $x rows && NR=$((NR + 1)); acc $x tbledit && NT=$((NT + 1)); done
  echo "INFO $V1_NAME r1 다른 DB 표 위 후보 $(echo $BX | wc -w)곳 가운데 받은 수 = copy $NC · rows $NR · tbledit $NT · blocked 줄 = rows $(blocked oc-r1-log.txt rows) · 전체 $(blocked oc-r1-log.txt) · 탭 $(ntabs oc-r1-t0.txt) → $(ntabs oc-r1-t1.txt)"
  [ "$NC" -ge 1 ] && v1_pass "r1-card-shows-on-other-db-name" || v1_failmsg "r1-card-shows-on-other-db-name" "다른 DB 표 이름 위에서 카드가 한 번도 뜨지 않음"
  # 버튼이 받아졌으면 그 수만큼 차단 줄 · 받아지지 않았으면(버튼 꺼짐) 차단 줄 0 — 어느 쪽이든 탭이 늘지 않고 행을 읽지 않는다.
  [ "$NR" -ge 1 ] && v1_pass "r1-rows-button-pressed-on-other-db-card" || v1_failmsg "r1-rows-button-pressed-on-other-db-card" "행 조회 버튼이 한 번도 받아지지 않음"
  expect_eq "r1-rows-press-count-equals-blocked-lines" "$(blocked oc-r1-log.txt rows)" "$NR"
  expect_eq "r1-every-press-blocked(행 조회 + 구조 편집 = 차단 줄 전체)" "$(blocked oc-r1-log.txt)" "$((NR + NT))"
  expect_eq "r1-no-new-tab(행 조회 · 구조 편집 어느 것도)" "$(ntabs oc-r1-t1.txt)" "$(ntabs oc-r1-t0.txt)"
  expect_not r1-nothing-read-from-current-db "$V1_OUT/oc-r1-g.txt" "|a1"
  expect_not r1-nothing-read-from-other-db "$V1_OUT/oc-r1-g.txt" "|b9"
  echo "INFO $V1_NAME r1 차단 줄 = $(grep -a '\[otherdb\] blocked' "$V1_OUT/oc-r1-log.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-110 | sort | uniq -c | tr '\n' ';')"
  # v — 다른 DB 표의 카드 `card.reveal` = 탐색기가 그 DB(B)의 표를 고른다
  BHIT=""; for x in $BX; do acc $x copy && { BHIT=$x; break; }; done
  if [ -n "$BHIT" ]; then
    v1_gui oc-v "$C:1500:open:$W/oc-b.sql,$C:9000:ui.move:$(v1_xy $BHIT $Y),$C:10800:objlink.card:card.reveal,$C:10900:status.dump:$W/oc-v-s0.txt,$C:15500:explorer.selpath:$W/oc-v-sel.txt,$(X 15800)" 45 "$P"
    expect_not v-no-panic "$V1_OUT/oc-v.stderr" "panicked"
    expect_not v-reveal-pressed "$V1_OUT/oc-v-s0.txt" "objlink.card card.reveal false"
    expect_eq "v-reveal-selects-the-table-under-other-db(경로에 B · 표)" "$(head -1 "$V1_OUT/oc-v-sel.txt" 2>/dev/null | tr -d '\r' | grep -F "/ $B /" | grep -c -F "$T")" "1"
    echo "INFO $V1_NAME v 탐색기 선택 = $(head -1 "$V1_OUT/oc-v-sel.txt" 2>/dev/null | tr -d '\r' | sed "s/$B/APPDB_B/g; s/$A/APPDB_A/g; s/$T/<T>/g" | sed 's/^[^/]*/<server> /' | cut -c1-120)"
  fi
  # r3 — 세션 DB 를 3부 이름으로 적은 경우(`[A].dbo.<T>` · 세션 = A) = 차단 0 · 정상 조회
  line "[$A].dbo.$T" > "$V1_OUT/oc-a3.sql"
  cmd="$C:1500:open:$W/oc-a3.sql"; t=9000
  for x in $BX; do cmd="$cmd,$C:$t:ui.move:$AWAY,$C:$((t + 300)):ui.move:$(v1_xy $x $Y),$C:$((t + 1900)):objlink.card:card.rows,$C:$((t + 2000)):status.dump:$W/oc-r3-$x.txt,$C:$((t + 4500)):grid.dump:$W/oc-r3-g$x.txt,$C:$((t + 4600)):tab.prev"; t=$((t + 5000)); done
  v1_gui oc-r3 "$cmd,$C:$t:log.dump:$W/oc-r3-log.txt,$(X $((t + 300)))" 80 "$P"
  expect_not r3-no-panic "$V1_OUT/oc-r3.stderr" "panicked"
  N3=0; G3=0; for x in $BX; do if [ -f "$V1_OUT/oc-r3-$x.txt" ] && ! grep -q "objlink.card card.rows false" "$V1_OUT/oc-r3-$x.txt"; then N3=$((N3 + 1)); grep -q '|a1' "$V1_OUT/oc-r3-g$x.txt" 2>/dev/null && ! grep -q '|b9' "$V1_OUT/oc-r3-g$x.txt" && G3=$((G3 + 1)); fi; done
  [ "$N3" -ge 1 ] && v1_pass "r3-card-shows-on-three-part-name-of-session-db" || v1_failmsg "r3-card-shows-on-three-part-name-of-session-db" "카드 행 조회가 한 번도 받아지지 않음"
  expect_eq "r3-session-db-three-part-not-blocked" "$(blocked oc-r3-log.txt)" "0"
  expect_eq "r3-rows-of-session-db(받은 수 = 제 DB 행이 보인 수)" "$G3" "$N3"
  # r2 — 현재 DB 표의 카드 → 정상
  v1_gui oc-r2 "$C:1500:open:$W/oc-a.sql,$C:9000:ui.move:$HX,$C:10800:objlink.card:card.rows,$C:10900:status.dump:$W/oc-r2-s0.txt,$C:14500:grid.dump:$W/oc-r2-g.txt,$C:14700:log.dump:$W/oc-r2-log.txt,$(X 15000)" 45 "$P"
  expect_not r2-card-was-up "$V1_OUT/oc-r2-s0.txt" "objlink.card card.rows false"
  expect_eq "r2-not-blocked" "$(blocked oc-r2-log.txt)" "0"
  expect r2-rows-of-current-db "$V1_OUT/oc-r2-g.txt" "a1"
  expect_not r2-not-the-other-db-rows "$V1_OUT/oc-r2-g.txt" "b9"
  # ── 12-31 덧붙임: 3부 이름의 다른 꼴 — 2점 이름 · 4부 이름 · 컬럼 링크 · database 없는 프로필.
  #   cb <태그> <본문 파일> = 가로 후보마다 copy → rows → tbledit · 끝에 탭 · 그리드 · 로그 → NC/NR/NT(받은 수) · BL(차단 줄) · TD(탭 증감) · GA/GB(그리드에 A/B 행이 보였나)
  cb() { local tag=$1 f=$2 x b t=9000 cmd
    cmd="$C:1500:open:$W/$f,$C:8500:tabs.dump:$W/oc-$tag-t0.txt"
    for x in $BX; do for b in copy rows tbledit; do cmd="$cmd,$C:$t:ui.move:$AWAY,$C:$((t + 300)):ui.move:$(v1_xy $x $Y),$C:$((t + 1900)):objlink.card:card.$b,$C:$((t + 2000)):status.dump:$W/oc-$tag-$x-$b.txt"; t=$((t + 2300)); done; done
    v1_gui oc-$tag "$cmd,$C:$((t + 2500)):tabs.dump:$W/oc-$tag-t1.txt,$C:$((t + 2600)):grid.dump:$W/oc-$tag-g.txt,$C:$((t + 2700)):log.dump:$W/oc-$tag-log.txt,$(X $((t + 3000)))" 95 "$P"
    expect_not $tag-no-panic "$V1_OUT/oc-$tag.stderr" "panicked"
    NC=0; NR=0; NT=0
    for x in $BX; do for b in copy rows tbledit; do if [ -f "$V1_OUT/oc-$tag-$x-$b.txt" ] && ! grep -q "objlink.card card.$b false" "$V1_OUT/oc-$tag-$x-$b.txt"; then case $b in copy) NC=$((NC + 1));; rows) NR=$((NR + 1));; tbledit) NT=$((NT + 1));; esac; fi; done; done
    BL=$(blocked oc-$tag-log.txt); TD=$(( $(ntabs oc-$tag-t1.txt) - $(ntabs oc-$tag-t0.txt) ))
    GA=$(grep -ac '|a1' "$V1_OUT/oc-$tag-g.txt" 2>/dev/null); GB=$(grep -ac '|b9' "$V1_OUT/oc-$tag-g.txt" 2>/dev/null)
    echo "INFO $V1_NAME $tag 받은 수 = copy $NC · rows $NR · tbledit $NT · blocked 줄 $BL · 탭 증감 $TD · 그리드 A행 $GA · B행 $GB · 차단 줄 = $(grep -a '\[otherdb\] blocked' "$V1_OUT/oc-$tag-log.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-110 | sort | uniq -c | tr '\n' ';')"; }
  # 다른 DB 이름 꼴의 공통 판정: 카드가 떴으면(받은 누름 ≥ 1) 누른 수만큼 차단 · 탭 그대로 · 어느 DB 의 행도 읽지 않음. 카드가 안 뜨면 판정 불가(SKIP 줄).
  judge() { local tag=$1
    if [ "$((NR + NT))" -lt 1 ]; then echo "SKIP $V1_NAME $tag 판정 불가 — 카드의 행 조회 · 구조 편집이 한 번도 받아지지 않음(copy $NC)"; return; fi
    expect_eq "$tag-every-press-blocked" "$BL" "$((NR + NT))"
    expect_eq "$tag-no-new-tab" "$TD" "0"
    expect_eq "$tag-nothing-read(A행/B행)" "$GA/$GB" "0/0"; }
  # d2 — 2점 이름 `[B]..<T>`(스키마 생략)
  line "[$B]..$T" > "$V1_OUT/oc-d2.sql"; cb d2 oc-d2.sql; judge d2
  # p4 — 4부 이름 `[srv].[B].dbo.<T>`(연결된 서버 없음 = 본문 글만) — 카드가 뜨면 차단 줄의 DB 가 B 여야 한다
  line "[NSQLT_SRV].[$B].dbo.$T" > "$V1_OUT/oc-p4.sql"; cb p4 oc-p4.sql; judge p4
  [ "$((NR + NT))" -ge 1 ] && expect_eq "p4-blocked-lines-name-the-other-db" "$(grep -a '\[otherdb\] blocked' "$V1_OUT/oc-p4-log.txt" 2>/dev/null | grep -ac "db=$B")" "$BL"
  # c3 — 컬럼 링크 `[B].dbo.<T>.name`(member 있음): 카드의 행 조회가 세션 DB 의 같은 이름 표를 읽으면 FAIL(결함 후보)
  { o="SELECT"; for i in 1 2 3 4 5 6; do o="$o [$B].dbo.$T.name c$i,"; done; echo "${o%,}"; echo "FROM [$B].dbo.$T;"; } > "$V1_OUT/oc-c3.sql"; cb c3 oc-c3.sql
  if [ "$((NC + NR + NT))" -lt 1 ]; then echo "SKIP $V1_NAME c3 판정 불가 — 컬럼 이름 위에서 카드가 뜨지 않음"; else
    expect_eq "c3-column-link-does-not-read-session-db-table(그리드 A행)" "$GA" "0"
    expect_eq "c3-column-link-no-table-editor-on-session-db(탭 증감 − 행 조회로 읽힌 B 탭)" "$([ "$TD" -le "$([ "$GB" -ge 1 ] && echo 1 || echo 0)" ] && echo ok || echo "tabs+$TD")" "ok"
    expect_eq "c3-presses-blocked-or-read-other-db(차단 줄 + B행 ≥ 1 · rows 받은 수 $NR)" "$([ "$NR" -eq 0 ] || [ "$((BL + GB))" -ge 1 ] && echo ok || echo none)" "ok"
  fi
  # nd — 프로필에 database 가 없을 때(격리 홈 사본의 프로필에서 database 줄만 지움 = 로그인 기본 DB 로 접속): 세션 DB 가 아닌 쪽의 3부 이름이 막히는가
  PF=$(grep -rl "^name=$P\s*$" "$(v1_cli conn path | tr -d '\r')/profiles" 2>/dev/null | head -1)
  if [ -n "$PF" ] && grep -q '^database=' "$PF"; then
    sed -i '/^database=/d' "$PF"; D=$(q "SELECT DB_NAME() AS nm;")
    if [ -z "$D" ]; then echo "SKIP $V1_NAME nd 판정 불가 — database 없는 프로필로 접속하지 못함"; else
      O=$B; [ "$D" = "$B" ] && O=$A
      echo "INFO $V1_NAME nd 기본 DB 가 프로필 DB 와 $([ "$D" = "$A" ] && echo 같음 || echo 다름) · 다른 DB 로 쓴 쪽 = $([ "$O" = "$B" ] && echo B || echo A)"
      line "[$O].dbo.$T" > "$V1_OUT/oc-nd.sql"; cb nd oc-nd.sql; judge nd
      [ "$((NR + NT))" -ge 1 ] && expect_eq "nd-blocked-lines-name-the-other-db" "$(grep -a '\[otherdb\] blocked' "$V1_OUT/oc-nd-log.txt" 2>/dev/null | grep -ac "db=$O")" "$BL"
    fi
  else echo "SKIP $V1_NAME nd 판정 불가 — 프로필 파일(database 줄)을 찾지 못함"; fi
fi
run "IF OBJECT_ID('[$A].dbo.$T') IS NOT NULL DROP TABLE [$A].dbo.$T;
IF OBJECT_ID('[$B].dbo.$T') IS NOT NULL DROP TABLE [$B].dbo.$T;"
expect_eq "cleanup-no-temp-table-left" "$(left)" "0/0"
[ -z "${V1_KEEP:-}" ] && rm -f "$V1_OUT"/oc-*
v1_done
