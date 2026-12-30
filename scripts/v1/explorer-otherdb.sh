#!/usr/bin/env bash
# V1 explorer-otherdb — SQL Server: 현재 DB 가 아닌 DB 의 객체 삭제 · 구조 편집은 막고 안내(사용자 12-30 · T-275). **실서버** — env 가 없으면 SKIP.
#   env = NSQL_MSSQL_PROFILE(프로필 이름) · NSQL_MSSQL_DB2(같은 서버의 다른 DB 이름 = B · A 는 프로필의 DB · 두 DB 모두 표를 만들 권한 필요).
#   임시 표 `NSQLT_OD<pid>`(id · name)를 A · B 에 같은 이름으로 만들고 끝에 둘 다 지운다(남은 수 0 판정). 키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 삭제).
#   a 정상 길(과차단 없음): 접속 직후 A 의 표 = 구조 편집 열림 → 컬럼 추가 적용(A 컬럼 3) · 로그에 `[otherdb] blocked` 0줄
#   b 다른 DB 가 막힘: B 의 같은 이름 표 → 삭제 = 창 안 열림 + 로그 `[otherdb] blocked drop` · 구조 편집 = 탭 안 생김 + `[otherdb] blocked tbledit` · 두 표 그대로
#   c 탭마다 DB 를 기억: A 에서 구조 편집 탭 + 변경 → 다른 탭에서 USE B → 되돌아와 적용 = A 의 표에 적용(탭을 연 DB) · B 불변 · 막힘 0 · use-b 탭은 여전히 B
#   e USE B 뒤 B 의 표(이제 현재 DB) 구조 편집 = 정상 · 그 상태의 A 의 표 = 삭제 · 구조 편집 막힘
#   f 삭제 창을 연 뒤 다른 탭에서 USE B → 확정 = 엉뚱한 DB 의 표가 지워지지 않는다(INFO 로 단계 표시)
#   g 다른 DB 의 Tables ▸ 새 테이블 · Sequences ▸ 새 시퀀스 · 표 ▸ Import = 막힘(탭 · 창 안 열림 · `[otherdb] blocked new-table|new-sequence|import`)
#   h 현재 DB 쪽은 새 테이블 탭 · 새 시퀀스 탭 · Import 파일 창이 열림(막힘 0)   i 현재 DB 표로 CSV 2행 Import 가 실제로 됨(B 는 그대로)
#   j 메뉴 명령 `obj.edit_structure` 로 다른 DB 의 표 = 막힘   l 탐색기 Import 창을 띄운 뒤 USE B → 시작 = 막힘(`import.pick:`)
#   k 스키마 트리 모드에서 USE B 뒤 스키마 ▸ 새 표로 Import = 막히지 않고 세션의 현재 DB(B)에 표가 생긴다(트리가 세션 DB 를 따름)
#   d 정상 길 2(USE A 를 한 번 한 뒤): A 의 표를 탐색기에서 삭제 = 전송됨 · A 에서 사라짐 · B 는 그대로 · 로그에 blocked 0줄
#   서버 · DB 이름은 PASS/FAIL 줄에 내지 않는다(익명화). 운영(PRD) 표식 프로필은 SKIP.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_MSSQL_PROFILE NSQL_MSSQL_DB2
P=$NSQL_MSSQL_PROFILE; B=$NSQL_MSSQL_DB2
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/od-*
v1_home en 1
if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK"; exit 0; fi
q() { printf '%s\n' "$1" > "$V1_OUT/od-q.sql"; v1_cli run -c "$P" --no-prompt -f tsv "$W/od-q.sql" 2>/dev/null </dev/null | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="nm" {f=1}' | tr -d '\r'; }
run() { printf '%s\n' "$1" > "$V1_OUT/od-r.sql"; v1_cli run -c "$P" --no-prompt "$W/od-r.sql" >/dev/null 2>&1 </dev/null; }
A=$(q "SELECT DB_NAME() AS nm;"); T="NSQLT_OD$$"
[ -n "$A" ] || { v1_failmsg current-db "프로필의 현재 DB 를 읽지 못했다"; v1_done; }
run "CREATE TABLE dbo.$T (id INT NOT NULL, name VARCHAR(10));
USE [$B];
CREATE TABLE dbo.$T (id INT NOT NULL, name VARCHAR(10));"
# 표 수 "A/B" · 컬럼 수 "A/B"
tabs() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].sys.tables WHERE name = '$T') AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].sys.tables WHERE name = '$T') AS VARCHAR(5)) AS nm;"; }
cols() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].sys.columns c JOIN [$A].sys.tables t ON t.object_id = c.object_id WHERE t.name = '$T') AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].sys.columns c JOIN [$B].sys.tables t ON t.object_id = c.object_id WHERE t.name = '$T') AS VARCHAR(5)) AS nm;"; }
blocked() { grep -ac "\[otherdb\] blocked${2:+ $2 }" "$V1_OUT/$1" 2>/dev/null; }
expect_eq "setup-temp-table-in-both-dbs" "$(tabs)" "1/1"
C="@connected:@after"; X() { echo "$C:$1:file.exit,$C:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
printf 'USE [%s];\n' "$B" > "$V1_OUT/od-use-b.sql"; printf 'USE [%s];\n' "$A" > "$V1_OUT/od-use-a.sql"
# a — 접속 직후(USE 전) A 의 표: 구조 편집 열림 → 컬럼 추가 → 적용
#   ※ 이 줄은 전부 `@connected:@after:` 항목이다 — Git Bash 가 이런 값을 경로 목록으로 보고 `;` 로 바꿔 넘겨 기동 명령이 하나도 돌지 않던 것(T-596 · 12-30)의
#     재발 감시를 겸한다(lib/v1.sh 가 `MSYS2_ENV_CONV_EXCL=NSQL_STARTUP_CMD` 를 건다).
v1_gui od-a "$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:6800:explorer.selpath:$W/od-a-sel.txt,$C:7000:explorer.pick:tbledit,$C:11500:tbledit.notice_ok,$C:11800:tbledit.dump:$W/od-a-0.txt,$C:12000:tbledit.add,$C:12100:tbledit.set:2:0=qty,$C:12200:tbledit.set:2:1=INT,$C:12400:tbledit.dump:$W/od-a-1.txt,$C:12600:tbledit.apply_now,$C:17000:tbledit.dump:$W/od-a-2.txt,$C:17200:log.dump:$W/od-a-log.txt,$(X 17500)" 50 "$P"
expect_not a-no-panic "$V1_OUT/od-a.stderr" "panicked"
expect "a-selected-own-db-table" "$V1_OUT/od-a-sel.txt" "/ dbo.$T"
expect "a-structure-editor-opens" "$V1_OUT/od-a-0.txt" "loaded=true"
expect "a-change-pending" "$V1_OUT/od-a-1.txt" "dirty=true can_apply=true"
expect_eq "a-applied-in-own-db(컬럼 A/B)" "$(cols)" "3/2"
expect_eq "a-not-over-blocked" "$(blocked od-a-log.txt)" "0"
# b — B 의 같은 이름 표: 삭제 · 구조 편집 둘 다 막힘(B 를 펼치면 B 의 Tables · 표가 A 보다 위에 온다)
v1_gui od-b "$C:3000:explorer.expand:$B,$C:5500:explorer.expand:$B/Tables,$C:9000:explorer.select:$B/dbo.$T,$C:9300:explorer.selpath:$W/od-b-sel.txt,$C:9500:explorer.pick:drop,$C:10700:drop.dump:$W/od-b-drop.txt,$C:10900:tabs.dump:$W/od-b-t0.txt,$C:11100:explorer.pick:tbledit,$C:13000:tabs.dump:$W/od-b-t1.txt,$C:13200:log.dump:$W/od-b-log.txt,$(X 13500)" 45 "$P"
expect_not b-no-panic "$V1_OUT/od-b.stderr" "panicked"
expect_eq "b-selected-table-is-under-other-db" "$(head -1 "$V1_OUT/od-b-sel.txt" 2>/dev/null | tr -d '\r' | grep -c "/ $B / Tables.* / dbo.$T\$")" "1"
expect "b-drop-window-not-opened" "$V1_OUT/od-b-drop.txt" "open=false"
expect_eq "b-drop-blocked-logged" "$(blocked od-b-log.txt drop)" "1"
expect_eq "b-structure-editor-tab-not-opened" "$(grep -c '|' "$V1_OUT/od-b-t1.txt" 2>/dev/null)" "$(grep -c '|' "$V1_OUT/od-b-t0.txt" 2>/dev/null)"
expect_eq "b-tbledit-blocked-logged" "$(blocked od-b-log.txt tbledit)" "1"
expect_eq "b-both-tables-untouched(표 · 컬럼 A/B)" "$(tabs) $(cols)" "1/1 3/2"
# c — 탭마다 DB 를 기억한다(탭 작업 단위): A 에서 구조 편집 탭 + 변경 하나 → 다른 탭에서 USE B → 구조 편집 탭으로 돌아와 적용 = A 의 표에 적용 · B 불변 · 막힘 0
#     → use-b 탭으로 돌아가 다시 실행하면 그 탭은 여전히 B(USE 가 뒤집히지 않음).
printf 'SELECT DB_NAME() AS cur;\n' > "$V1_OUT/od-cur.sql"
#     ※ 이 탭은 본문을 바꿔 다시 실행하므로 전용 파일을 쓴다 — 고친 본문이 다음 실행에 복원돼 뒤 장면의 USE 가 안 돌던 것(12-30 내 장면 결함).
printf 'USE [%s];\n' "$B" > "$V1_OUT/od-c-use.sql"
v1_gui od-c "$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:7000:explorer.pick:tbledit,$C:11500:tbledit.notice_ok,$C:12000:tbledit.add,$C:12100:tbledit.set:3:0=late,$C:12200:tbledit.set:3:1=INT,$C:12400:tbledit.dump:$W/od-c-1.txt,$C:12600:open:$W/od-c-use.sql,$C:13100:run.all,$C:15500:tab.prev,$C:15900:tbledit.dump:$W/od-c-2.txt,$C:16100:tbledit.apply_now,$C:20000:tbledit.dump:$W/od-c-3.txt,$C:20200:log.dump:$W/od-c-log.txt,$C:20400:tab.next,$C:20800:edit.select_all,$C:20900:editor.paste:$W/od-cur.sql,$C:21200:run.all,$C:24000:grid.dump:$W/od-c-grid.txt,$(X 24500)" 55 "$P"
expect_not c-no-panic "$V1_OUT/od-c.stderr" "panicked"
expect "c-change-pending-before-use" "$V1_OUT/od-c-1.txt" "dirty=true can_apply=true"
expect "c-back-on-structure-editor-tab" "$V1_OUT/od-c-2.txt" "table=dbo.$T"
expect "c-applied-and-reloaded" "$V1_OUT/od-c-3.txt" "dirty=false can_apply=false"
expect_eq "c-applied-to-the-db-the-tab-was-opened-in(컬럼 A/B)" "$(cols)" "4/2"
expect_eq "c-not-blocked" "$(blocked od-c-log.txt)" "0"
expect_eq "c-other-tab-still-remembers-its-db" "$(tr -d '\r' < "$V1_OUT/od-c-grid.txt" 2>/dev/null | grep -c "^0|[A-Za-z]*|$B\$")" "1"
# e — 탭에서 USE B 를 한 뒤 B 의 표(이제 현재 DB)를 구조 편집으로 = 정상(B 에 적용 · A 불변 · 막힘 0) · 그 상태에서 A 의 표(이제 다른 DB)는 삭제 · 구조 편집 둘 다 막힘
v1_gui od-e "$C:2500:open:$W/od-use-b.sql,$C:3000:run.all,$C:5500:explorer.expand:$B/Tables,$C:9000:explorer.select:$B/dbo.$T,$C:9300:explorer.selpath:$W/od-e-sel.txt,$C:9500:explorer.pick:tbledit,$C:14000:tbledit.notice_ok,$C:14300:tbledit.dump:$W/od-e-0.txt,$C:14500:tbledit.add,$C:14600:tbledit.set:2:0=qty,$C:14700:tbledit.set:2:1=INT,$C:14900:tbledit.apply_now,$C:19000:tbledit.dump:$W/od-e-1.txt,$C:19200:log.dump:$W/od-e-log1.txt,$C:19400:explorer.expand:$A/Tables,$C:23000:explorer.select:$A/dbo.$T,$C:23300:explorer.selpath:$W/od-e-sel2.txt,$C:23500:explorer.pick:drop,$C:24700:drop.dump:$W/od-e-drop.txt,$C:24900:tabs.dump:$W/od-e-t0.txt,$C:25100:explorer.pick:tbledit,$C:27000:tabs.dump:$W/od-e-t1.txt,$C:27200:log.dump:$W/od-e-log2.txt,$(X 27500)" 60 "$P"
expect_not e-no-panic "$V1_OUT/od-e.stderr" "panicked"
expect_eq "e-selected-table-under-b(now current)" "$(head -1 "$V1_OUT/od-e-sel.txt" 2>/dev/null | tr -d '\r' | grep -c "/ $B / Tables.* / dbo.$T\$")" "1"
expect "e-structure-editor-opens-after-use" "$V1_OUT/od-e-0.txt" "loaded=true"
expect "e-applied-and-reloaded" "$V1_OUT/od-e-1.txt" "dirty=false can_apply=false"
expect_eq "e-applied-to-b-not-a(컬럼 A/B)" "$(cols)" "4/3"
expect_eq "e-own-db-after-use-not-blocked" "$(blocked od-e-log1.txt)" "0"
expect_eq "e-selected-table-under-a(now other)" "$(head -1 "$V1_OUT/od-e-sel2.txt" 2>/dev/null | tr -d '\r' | grep -c "/ $A / Tables.* / dbo.$T\$")" "1"
expect "e-drop-of-former-db-table-blocked" "$V1_OUT/od-e-drop.txt" "open=false"
expect_eq "e-blocked-lines(drop/tbledit)" "$(blocked od-e-log2.txt drop)/$(blocked od-e-log2.txt tbledit)" "1/1"
expect_eq "e-tab-not-opened-for-former-db-table" "$(grep -c '|' "$V1_OUT/od-e-t1.txt" 2>/dev/null)" "$(grep -c '|' "$V1_OUT/od-e-t0.txt" 2>/dev/null)"
expect_eq "e-tables-untouched(표 · 컬럼 A/B)" "$(tabs) $(cols)" "1/1 4/3"
# f — 삭제 창을 연 뒤 다른 탭에서 USE B → 창에서 확정 = 보내기 직전 차단(DropPhase::Blocked) · 두 표 그대로
v1_gui od-f "$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:7000:explorer.pick:drop,$C:8500:drop.dump:$W/od-f-0.txt,$C:8700:open:$W/od-use-b.sql,$C:9200:run.all,$C:11700:drop.dump:$W/od-f-1.txt,$C:11900:drop.confirm,$C:15500:drop.dump:$W/od-f-2.txt,$C:15700:log.dump:$W/od-f-log.txt,$(X 16000)" 45 "$P"
expect_not f-no-panic "$V1_OUT/od-f.stderr" "panicked"
expect "f-drop-window-opened-in-own-db" "$V1_OUT/od-f-0.txt" "open=true"
echo "INFO $V1_NAME f drop.dump :: use 뒤 = $(head -1 "$V1_OUT/od-f-1.txt" 2>/dev/null | cut -c1-60) · 확정 뒤 = $(head -1 "$V1_OUT/od-f-2.txt" 2>/dev/null | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g" | cut -c1-90) · blocked drop-execute = $(blocked od-f-log.txt drop-execute)"
expect "f-confirm-after-use-is-blocked" "$V1_OUT/od-f-2.txt" "phase=Blocked("
expect_eq "f-drop-execute-blocked-logged" "$(blocked od-f-log.txt drop-execute)" "1"
expect_eq "f-nothing-dropped-anywhere(표 A/B)" "$(tabs)" "1/1"
# g — 다른 DB(B)의 폴더 · 표: 새 테이블 · 새 시퀀스 · Import 가 막힘(사용자 12-30 · D-613 ① 확장) — 탭 · 창이 하나도 안 열리고 로그 세 줄
wins() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | sed -n 's/^wins=//p'; }
ntab() { grep -c '|' "$V1_OUT/$1" 2>/dev/null; }
v1_gui od-g "@after:9000:status.dump:$W/od-g-s0.txt,$C:3000:explorer.expand:$B,$C:5500:explorer.expand:$B/Tables,$C:8000:explorer.expand:$B/Programmability,$C:9500:tabs.dump:$W/od-g-t0.txt,$C:9600:windows.dump:$W/od-g-w0.txt,$C:9800:explorer.select:$B/Tables,$C:10000:explorer.selpath:$W/od-g-sel1.txt,$C:10200:explorer.pick:tblnew,$C:12000:tabs.dump:$W/od-g-t1.txt,$C:12200:explorer.select:$B/Programmability/Sequences,$C:12300:explorer.select:$B/Sequences,$C:12500:explorer.selpath:$W/od-g-sel2.txt,$C:12700:explorer.pick:seqnew,$C:14200:tabs.dump:$W/od-g-ts.txt,$C:14500:explorer.select:$B/dbo.$T,$C:14700:explorer.selpath:$W/od-g-sel3.txt,$C:14900:explorer.pick:import,$C:16400:import.dump:$W/od-g-imp.txt,$C:16500:windows.dump:$W/od-g-w2.txt,$C:16600:tabs.dump:$W/od-g-t2.txt,$C:16800:log.dump:$W/od-g-log.txt,$(X 17200)" 50 "$P"
expect_not g-no-panic "$V1_OUT/od-g.stderr" "panicked"
expect_eq "g-selected-other-db-folders-and-table" "$(head -1 "$V1_OUT/od-g-sel1.txt" 2>/dev/null | tr -d '\r' | grep -c "/ $B / Tables")/$(head -1 "$V1_OUT/od-g-sel2.txt" 2>/dev/null | tr -d '\r' | grep -c "/ $B / .*Sequences")/$(head -1 "$V1_OUT/od-g-sel3.txt" 2>/dev/null | tr -d '\r' | grep -c "/ $B / Tables.* / dbo.$T\$")" "1/1/1"
expect_eq "g-new-table-blocked-logged" "$(blocked od-g-log.txt new-table)" "1"
expect_eq "g-new-table-tab-not-opened" "$(ntab od-g-t1.txt)" "$(ntab od-g-t0.txt)"
expect_eq "g-new-sequence-blocked-logged" "$(blocked od-g-log.txt new-sequence)" "1"
expect_eq "g-new-sequence-tab-not-opened" "$(ntab od-g-ts.txt)" "$(ntab od-g-t0.txt)"
expect_eq "g-import-blocked-logged" "$(blocked od-g-log.txt import)" "1"
expect "g-import-window-not-opened" "$V1_OUT/od-g-imp.txt" "closed"
expect_eq "g-no-file-or-import-window-and-no-new-tab" "$(wins od-g-w2.txt)/$(ntab od-g-t2.txt)" "$(wins od-g-w0.txt)/$(ntab od-g-t0.txt)"
# h — 현재 DB(A) 쪽은 과차단 없음: 새 테이블 탭이 열림 · 새 시퀀스 탭이 열림 · Import = 파일 창이 열림 · 막힘 0줄
v1_gui od-h "@after:9000:status.dump:$W/od-h-s0.txt,$C:3000:explorer.expand:$A/Tables,$C:5500:explorer.expand:$A/Programmability,$C:7000:tabs.dump:$W/od-h-t0.txt,$C:7100:windows.dump:$W/od-h-w0.txt,$C:7300:explorer.select:$A/Tables,$C:7500:explorer.pick:tblnew,$C:10500:tabs.dump:$W/od-h-t1.txt,$C:10700:explorer.select:$A/Programmability/Sequences,$C:10800:explorer.select:$A/Sequences,$C:11000:explorer.selpath:$W/od-h-sel2.txt,$C:11200:explorer.pick:seqnew,$C:12700:tabs.dump:$W/od-h-ts.txt,$C:13400:explorer.select:$A/dbo.$T,$C:13600:explorer.pick:import,$C:15100:windows.dump:$W/od-h-w2.txt,$C:15300:log.dump:$W/od-h-log.txt,$(X 15700)" 50 "$P"
expect_not h-no-panic "$V1_OUT/od-h.stderr" "panicked"
expect_eq "h-new-table-tab-opens-in-own-db" "$(( $(ntab od-h-t1.txt) - $(ntab od-h-t0.txt) ))" "1"
expect_eq "h-new-sequence-tab-opens-in-own-db" "$(( $(ntab od-h-ts.txt) - $(ntab od-h-t1.txt) ))" "1"
expect_eq "h-import-opens-file-window-in-own-db" "$(( $(wins od-h-w2.txt) - $(wins od-h-w0.txt) ))" "1"
expect_eq "h-not-over-blocked" "$(blocked od-h-log.txt)" "0"
echo "INFO $V1_NAME h 탭 = $(tr -d '\r' < "$V1_OUT/od-h-ts.txt" 2>/dev/null | cut -d'|' -f1,2 | sed "s/$T/<T>/g" | tr '\n' ';' | cut -c1-120) · 창(Import 뒤) = $(tr -d '\r' < "$V1_OUT/od-h-w2.txt" 2>/dev/null | tail -n +2 | cut -f1 | sed "s/$A/APPDB_A/g; s/$P/<profile>/g" | tr '\n' ';' | cut -c1-160)"
# i — 현재 DB 의 표로 Import 가 실제로 된다(시험 명령 `import.open:` = 서버 판정 없는 길 · 작은 CSV 2행) · B 의 같은 이름 표는 그대로
printf 'id,name\n1,x\n2,y\n' > "$V1_OUT/od-i.csv"
rows() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].dbo.$T) AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].dbo.$T) AS VARCHAR(5)) AS nm;"; }
v1_gui od-i "@after:9000:status.dump:$W/od-i-s0.txt,$C:3000:import.open:dbo.$T;$W/od-i.csv,$C:6000:import.dump:$W/od-i-0.txt,$C:6200:import.start,$C:12000:import.dump:$W/od-i-1.txt,$C:12200:log.dump:$W/od-i-log.txt,$(X 12600)" 45 "$P"
expect_not i-no-panic "$V1_OUT/od-i.stderr" "panicked"
expect_eq "i-import-into-own-db-table(행 A/B)" "$(rows)" "2/0"
expect_eq "i-not-blocked" "$(blocked od-i-log.txt)" "0"
# l — 탐색기 ▸ Import 로 가져오기 창을 띄운 뒤(파일 고르기 = 시험 명령 `import.pick:`) 다른 탭에서 USE B → 시작 = 막힘(보내기 직전 판정 · 두 표의 행 그대로)
printf 'id,name\n7,p\n' > "$V1_OUT/od-l.csv"; R0=$(rows)
v1_gui od-l "$C:3000:explorer.expand:$A/Tables,$C:6500:explorer.select:$A/dbo.$T,$C:6800:explorer.pick:import,$C:8300:windows.dump:$W/od-l-w0.txt,$C:8500:import.pick:$W/od-l.csv,$C:10500:import.dump:$W/od-l-0.txt,$C:10700:open:$W/od-use-b.sql,$C:11200:run.all,$C:13500:import.start,$C:17000:import.dump:$W/od-l-1.txt,$C:17200:status.dump:$W/od-l-s1.txt,$C:17400:log.dump:$W/od-l-log.txt,$(X 17800)" 50 "$P"
expect_not l-no-panic "$V1_OUT/od-l.stderr" "panicked"
expect_eq "l-file-window-then-import-window-opened" "$(grep -ac 'Open file' "$V1_OUT/od-l-w0.txt")/$(head -1 "$V1_OUT/od-l-0.txt" 2>/dev/null | tr -d '\r' | grep -c closed)" "1/0"
expect_eq "l-start-after-use-blocked-logged" "$([ "$(blocked od-l-log.txt)" -ge 1 ] && echo yes)" "yes"
expect_eq "l-no-row-imported-anywhere(행 A/B)" "$(rows)" "$R0"
echo "INFO $V1_NAME l blocked 줄 = $(grep -a '\[otherdb\] blocked' "$V1_OUT/od-l-log.txt" 2>/dev/null | head -1 | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-110) · import = $(head -1 "$V1_OUT/od-l-1.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$T/<T>/g" | cut -c1-100)"
# j — 메뉴 명령 길(Object ▸ Edit structure = `obj.edit_structure` · 탐색기 선택에 작용): 다른 DB(B)의 표 = 막힘 · 탭 안 생김
#     ※ 상세 패널의 구조 편집 버튼(app/meta.rs detail_actions) · Ctrl 링크 카드의 `card.tbledit` 버튼은 기동 명령 훅이 없어 장면으로 못 본다(12-31).
v1_gui od-j "$C:3000:explorer.expand:$B,$C:5500:explorer.expand:$B/Tables,$C:9000:tabs.dump:$W/od-j-t0.txt,$C:9200:explorer.select:$B/dbo.$T,$C:9400:explorer.selpath:$W/od-j-sel.txt,$C:9600:obj.edit_structure,$C:11500:tabs.dump:$W/od-j-t1.txt,$C:11700:log.dump:$W/od-j-log.txt,$(X 12000)" 40 "$P"
expect_not j-no-panic "$V1_OUT/od-j.stderr" "panicked"
expect_eq "j-selected-other-db-table" "$(head -1 "$V1_OUT/od-j-sel.txt" 2>/dev/null | tr -d '\r' | grep -c "/ $B / Tables.* / dbo.$T\$")" "1"
expect_eq "j-menu-edit-structure-blocked-logged" "$(blocked od-j-log.txt tbledit)" "1"
expect_eq "j-no-tab-opened" "$(ntab od-j-t1.txt)" "$(ntab od-j-t0.txt)"
# d — USE A 를 한 번 한 뒤 A 의 표를 탐색기에서 삭제 = 정상
v1_gui od-d "$C:2500:open:$W/od-use-a.sql,$C:3000:run.all,$C:5500:explorer.expand:$A/Tables,$C:9000:explorer.select:$A/dbo.$T,$C:9500:explorer.pick:drop,$C:11000:drop.confirm,$C:15500:drop.dump:$W/od-d-drop.txt,$C:15700:log.dump:$W/od-d-log.txt,$(X 16000)" 45 "$P"
expect_not d-no-panic "$V1_OUT/od-d.stderr" "panicked"
expect_eq "d-drop-in-own-db-after-use-works(표 A/B)" "$(tabs)" "0/1"
expect_eq "d-not-over-blocked" "$(blocked od-d-log.txt)" "0"
echo "INFO $V1_NAME d drop.dump :: $(head -1 "$V1_OUT/od-d-drop.txt" 2>/dev/null | cut -c1-80)"
# k — 스키마 트리 모드(`explorer.mssql_tree=schema`): 탭에서 USE B 를 한 뒤 스키마 ▸ 새 표로 Import = 막히지 않는다 — 이 모드의 트리는 세션의 현재 DB 를 따르므로
#     (객체 DB = 세션 DB) 불일치가 아니다. 판정 = 새 표가 세션의 현재 DB(B)에 생긴다 · A 에는 생기지 않는다 · 막힘 0(12-31 · 개발 세션 판단을 결과로 확인).
TK="NSQLT_OK$$"; printf 'id,name\n1,k\n' > "$V1_OUT/od-k.csv"
newtab() { q "SELECT CAST((SELECT COUNT(*) FROM [$A].sys.tables WHERE name = '$TK') AS VARCHAR(5)) + '/' + CAST((SELECT COUNT(*) FROM [$B].sys.tables WHERE name = '$TK') AS VARCHAR(5)) AS nm;"; }
v1_home en 1; v1_set "explorer.mssql_tree=schema"
v1_gui od-k "$C:3000:explorer.expand:dbo,$C:5000:windows.dump:$W/od-k-w0.txt,$C:5200:open:$W/od-use-b.sql,$C:5700:run.all,$C:8500:explorer.dump:$W/od-k-ex.txt,$C:8700:explorer.select:dbo,$C:8900:explorer.selpath:$W/od-k-sel.txt,$C:9100:explorer.pick:import_new,$C:11000:windows.dump:$W/od-k-w1.txt,$C:11200:import.pick:$W/od-k.csv,$C:13200:import.set:table=$TK,$C:13500:import.dump:$W/od-k-imp.txt,$C:13700:import.start,$C:19500:import.dump:$W/od-k-imp1.txt,$C:19700:status.dump:$W/od-k-s1.txt,$C:19900:log.dump:$W/od-k-log.txt,$(X 20300)" 50 "$P"
expect_not k-no-panic "$V1_OUT/od-k.stderr" "panicked"
expect_eq "k-schema-node-selected" "$(head -1 "$V1_OUT/od-k-sel.txt" 2>/dev/null | tr -d '\r' | grep -c '/ dbo\( ([0-9]*)\)\?$')" "1"
expect_eq "k-file-window-opened-not-blocked(창 +1 · blocked 0)" "$(wins od-k-w1.txt)/$(blocked od-k-log.txt)" "$(( $(wins od-k-w0.txt) + 1 ))/0"
expect_eq "k-new-table-created-in-session-db-only(새 표 A/B)" "$(newtab)" "0/1"
LG=$(q "SELECT SUSER_SNAME() AS nm;"); R3=$(head -1 "$V1_OUT/od-k-ex.txt" 2>/dev/null | tr -d '\r' | cut -d'|' -f3); R4=$(head -1 "$V1_OUT/od-k-ex.txt" 2>/dev/null | tr -d '\r' | cut -d'|' -f4)
# T-604 가르기: 루트 줄 3번(라벨) · 4번(부가) 칸이 프로필 이름 · 로그인 이름 · 두 DB 이름 가운데 무엇인지(이름은 가려서)
echo "INFO $V1_NAME k 루트 줄(USE B 뒤) 라벨 = $([ "$R3" = "$P" ] && echo "<프로필 이름>" || { [ "$R3" = "$LG" ] && echo "<로그인 이름>" || echo "<그 밖>"; }) · 부가 = $(echo "$R4" | sed "s/$B/APPDB_B/g; s/$P/<profile>/g; s/$A/APPDB_A/g; s/$LG/<login>/g" | cut -c1-80) · 프로필 이름 = DB A 이름 $([ "$P" = "$A" ] && echo 같음 || echo 다름) · 프로필 이름이 A 를 품음 $(case "$P" in *"$A"*) echo 예;; *) echo 아니오;; esac)"
echo "INFO $V1_NAME k 트리 루트 = $(echo "$R4" | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g" | cut -c1-50) · import(시작 전) = $(head -1 "$V1_OUT/od-k-imp.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$TK/<TK>/g" | cut -c1-90) · 상태줄 = $(head -1 "$V1_OUT/od-k-s1.txt" 2>/dev/null | tr -d '\r' | sed "s/$A/APPDB_A/g; s/$B/APPDB_B/g; s/$TK/<TK>/g" | cut -c1-90)"
run "IF OBJECT_ID('[$A].dbo.$TK') IS NOT NULL DROP TABLE [$A].dbo.$TK;
IF OBJECT_ID('[$B].dbo.$TK') IS NOT NULL DROP TABLE [$B].dbo.$TK;"
expect_eq "k-cleanup-new-table" "$(newtab)" "0/0"
# 정리 — 두 DB 모두(이미 없으면 오류뿐) · 남은 수 0
run "IF OBJECT_ID('[$A].dbo.$T') IS NOT NULL DROP TABLE [$A].dbo.$T;
IF OBJECT_ID('[$B].dbo.$T') IS NOT NULL DROP TABLE [$B].dbo.$T;"
expect_eq "cleanup-no-temp-table-left" "$(tabs)" "0/0"
[ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/od-*
v1_done
