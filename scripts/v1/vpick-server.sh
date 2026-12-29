#!/usr/bin/env bash
# V1 vpick-server — 값 목록 팝업의 서버 읽기(T-284 · 103 §3-3 · 12-10): 부분 결과에서 `grid.funnel:<열>` → 안내 줄 누름(`grid.vpick.server`)
#   → `grid.vpick.dump` 첫 줄 `src=local|loading|server|capped:<K>` · 값 줄 `[x] 값`. 설정 `grid.filter_server_values_max`(기본 1000).
#   표 t = 5,000행(id 1..5000) · n = id % 200(수 · 고유 200) · s = 'k' || (id % 300)(글 · 고유 300) · c50 = id % 50 · g = id % 7 · 페이지 100(가져온 = id 1..100).
#   a 부분 + 팝업 = local · 값 수 = 가져온 행의 고유 수   b 서버 읽기 = server · 고유 200 / 300 · 수 순 / 글 순 · 그리드 100행 그대로 · 이어서 다시 실행 OK
#   c 상한 10 = capped:10 · 값 10   d 다른 열 필터(g = 3 · local 모드) = 그 행들의 값만(서버 기준 수)   e 서버 값 하나 골라 적용(auto) = 승격 · 행 수 = 서버 일치 수
#   f 완전한 결과 = 서버 읽기 없음(false)   g 읽는 중 다른 열로 다시 열기 = 패닉 0 · 새 팝업은 local   h 출처 표가 사라짐 = local로 돌아옴 + 상태줄 오류 · 세션 계속
#   i 실서버(env NSQL_ORACLE_PROFILE · NSQL_MSSQL_PROFILE · NSQL_PG_PROFILE 중 있는 것) = b · c(임시 `NSQLT_VP<pid>` · 끝에 DROP · Oracle PURGE)
#   헤드리스 · 격리 홈 · 입력 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/vp-*.txt
cli() { "$V1_NSQL" run -c "$1" --no-prompt -f tsv - 2>/dev/null | tail -n 1 | tr -d '\r'; }
cfg() { "$V1_NSQL" config set "$1" "$2" >/dev/null 2>&1; }
hv() { head -n 1 "$V1_OUT/vp-$1.txt" 2>/dev/null | grep -o "$2=[^ ]*" | head -n 1 | cut -d= -f2-; }
gv() { head -n 2 "$V1_OUT/vp-$1.txt" 2>/dev/null | grep -o "$2=[^ ]*" | head -n 1 | cut -d= -f2; }
vals() { tail -n +2 "$V1_OUT/vp-$1.txt" 2>/dev/null | sed 's/^\[.\] //'; }
nvals() { vals "$1" | grep -c .; }
sorted_num() { local a; a=$(vals "$1" | grep -v '^(NULL)$'); [ -n "$a" ] && [ "$a" = "$(printf '%s\n' "$a" | sort -n)" ] && echo yes || echo no; }
sorted_txt() { local a; a=$(vals "$1" | grep -v '^(NULL)$'); [ -n "$a" ] && [ "$a" = "$(printf '%s\n' "$a" | LC_ALL=C sort)" ] && echo yes || echo no; }
C="@connected:"
X() { echo "${C}@after:$1:file.exit,${C}@after:$(($1 + 500)):toolbar.pick:project.exit_skip"; }

v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
printf '%s\n' "CREATE TABLE t (id INTEGER, n INTEGER, s TEXT, c50 INTEGER, g INTEGER);" \
  "INSERT INTO t WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM r WHERE i < 5000) SELECT i, i % 200, 'k' || (i % 300), i % 50, i % 7 FROM r;" \
  "CREATE TABLE small AS SELECT * FROM t WHERE id <= 50;" "CREATE TABLE gone AS SELECT * FROM t;" | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
expect_eq setup-rows "$(printf 'SELECT (SELECT COUNT(*) FROM t) || \x27/\x27 || (SELECT COUNT(*) FROM small) || \x27/\x27 || (SELECT COUNT(*) FROM gone);\n' | cli lite)" "5000/50/5000"
DG=$(printf 'SELECT COUNT(DISTINCT n) FROM t WHERE g = 3;\n' | cli lite)
printf 'SELECT id, n, s, c50, g FROM t ORDER BY id;\n' > "$V1_OUT/vp-t.sql"
printf 'SELECT id, n, s, c50, g FROM small ORDER BY id;\n' > "$V1_OUT/vp-small.sql"
printf 'SELECT id, n, s, c50, g FROM gone ORDER BY id;\n' > "$V1_OUT/vp-gone.sql"
cfg grid.max_rows 100; cfg grid.filter_server auto

# a · b — 수 열 n(1) · 글 열 s(2) · 그리드 그대로 · 이어서 다시 실행
v1_gui ab "open:$W/vp-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:1,${C}@after:3800:grid.vpick.dump:$W/vp-a1.txt,${C}@after:3900:grid.vpick.server,${C}@after:4000:grid.vpick.dump:$W/vp-b0.txt,${C}@after:6500:grid.vpick.dump:$W/vp-b1.txt,\
${C}@after:6700:grid.funnel:2,${C}@after:7000:grid.vpick.dump:$W/vp-a2.txt,${C}@after:7100:grid.vpick.server,${C}@after:9500:grid.vpick.dump:$W/vp-b2.txt,${C}@after:9700:grid.dump:$W/vp-b-grid.txt,\
${C}@after:9900:run.all,${C}@after:12500:grid.dump:$W/vp-b-again.txt,${C}@after:12600:status.dump:$W/vp-b-st.txt,$(X 13000)" 40 lite
expect_not ab-no-panic "$V1_OUT/ab.stderr" "panicked"
expect_eq a-num-local "$(hv a1 src)/$(nvals a1)/$(hv a1 more)" "local/100/true"
case "$(hv b0 src)" in loading|server) v1_pass "b-num-loading-right-after($(hv b0 src))";; *) v1_failmsg b-num-loading-right-after "$(hv b0 src)";; esac
expect_eq b-num-server "$(hv b1 src)/$(nvals b1)" "server/200"
expect_eq b-num-sorted-numeric "$(sorted_num b1)" "yes"
expect_eq a-text-local "$(hv a2 src)/$(nvals a2)" "local/100"
expect_eq b-text-server "$(hv b2 src)/$(nvals b2)" "server/300"
expect_eq b-text-sorted "$(sorted_txt b2)" "yes"
expect_eq b-grid-unchanged "$(gv b-grid rows)/$(gv b-grid more)" "100/true"
expect_eq b-session-free-rerun "$(gv b-again rows)" "100"
# c — 상한 10
cfg grid.filter_server_values_max 10
v1_gui c "open:$W/vp-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:3,${C}@after:3800:grid.vpick.server,${C}@after:6000:grid.vpick.dump:$W/vp-c.txt,$(X 6500)" 30 lite
expect_not c-no-panic "$V1_OUT/c.stderr" "panicked"
expect_eq c-capped "$(hv c src)/$(nvals c)" "capped:10/10"
cfg grid.filter_server_values_max 1000
# d — 다른 열 필터(g = 3) · local 모드(필터가 출처를 바꾸지 않게)
cfg grid.filter_server local
v1_gui d "open:$W/vp-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.addfilter:4;eq;3,${C}@after:4300:grid.funnel:1,${C}@after:4600:grid.vpick.server,${C}@after:7000:grid.vpick.dump:$W/vp-d.txt,$(X 7500)" 30 lite
expect_not d-no-panic "$V1_OUT/d.stderr" "panicked"
expect_eq "d-other-filter-applied(서버 기준 $DG)" "$(hv d src)/$(nvals d)" "server/$DG"
cfg grid.filter_server auto
# e — 서버 값 하나(150 = 가져온 100행에는 없는 값) 골라 적용 → 승격 · 서버 일치 25행(전체 해제 → 검색어 = 맞는 값이 저절로 체크 → 적용)
v1_gui e "open:$W/vp-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:1,${C}@after:3800:grid.vpick.server,${C}@after:6000:grid.vpick.all,${C}@after:6200:grid.vpick:150,${C}@after:6500:grid.vpick.dump:$W/vp-e1.txt,${C}@after:7100:grid.vpick.apply,${C}@after:10500:grid.dump:$W/vp-e-grid.txt,$(X 11000)" 30 lite
expect_not e-no-panic "$V1_OUT/e.stderr" "panicked"
expect_eq e-picked-server-only-value "$(tail -n +2 "$V1_OUT/vp-e1.txt" | head -n 1)" "[x] 150"
expect_eq e-promoted-rows "$(gv e-grid promoted)/$(gv e-grid rows)" "true/25"
# f — 완전한 결과
v1_gui f "open:$W/vp-small.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:1,${C}@after:3800:grid.vpick.server,${C}@after:4000:status.dump:$W/vp-f-st.txt,${C}@after:4200:grid.vpick.dump:$W/vp-f.txt,$(X 4700)" 30 lite
expect_eq f-complete-no-server "$(hv f more)/$(hv f src)/$(cat "$V1_OUT/vp-f-st.txt" 2>/dev/null)" "false/local/grid.vpick.server false"
# g — 읽는 중 다른 열로 다시 열기
v1_gui g "open:$W/vp-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:1,${C}@after:3800:grid.vpick.server,${C}@after:3810:grid.funnel:2,${C}@after:6500:grid.vpick.dump:$W/vp-g.txt,$(X 7000)" 30 lite
expect_not g-no-panic "$V1_OUT/g.stderr" "panicked"
expect_eq g-new-popup-stays-local "$(hv g col)/$(hv g src)/$(nvals g)" "2/local/100"
# k — 검색어를 서버로(T-284 ① · 103 §3-3 · 12-29 · 누를 때만): 상한 20 → 서버 읽기 = capped:20(글 열 s 의 고유 300) → 검색어 "k29" = 안내 줄이 "서버에서 이 글로 찾기"(act=search)
#     → 누름 = 그 글을 포함하는 값만 서버에서(like=k29 · 값 수 = 서버 COUNT · 전부 그 글 포함 · 상한 안이라 src=server · 누를 것 없음 act=none) → 검색어 지움 = act=all.
cfg grid.filter_server_values_max 20
DK=$(printf 'SELECT COUNT(DISTINCT s) FROM t WHERE s LIKE \x27%%k29%%\x27;\n' | cli lite)
v1_gui k "open:$W/vp-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:2,${C}@after:3800:grid.vpick.server,${C}@after:6000:grid.vpick.dump:$W/vp-k0.txt,${C}@after:6200:grid.vpick:k29,${C}@after:6500:grid.vpick.dump:$W/vp-k1.txt,${C}@after:6700:grid.vpick.server,${C}@after:9000:grid.vpick.dump:$W/vp-k2.txt,${C}@after:9200:grid.vpick:,${C}@after:9500:grid.vpick.dump:$W/vp-k3.txt,$(X 10000)" 30 lite
cfg grid.filter_server_values_max 1000
expect_not k-no-panic "$V1_OUT/k.stderr" "panicked"
expect_eq k-capped-first "$(hv k0 src)/$(hv k0 like)" "capped:20/-"
expect_eq k-search-offers-server "$(hv k1 act)" "search"
expect_eq k-pushed-search "$(hv k2 src)/$(hv k2 like)/$(hv k2 act)/$(nvals k2)/$(vals k2 | grep -vc 'k29')" "server/k29/none/$DK/0"
expect_eq k-cleared-offers-all "$(hv k3 act)/$(hv k3 like)" "all/k29"
# l · m · n — T-284 "확인하지 못한 것" 메우기(12-30). 상한 30 · 글 열 · 누를 때만 서버로.
#   l 낱말 둘(공백 = AND): "k2 9" → act=search → 누름 = like=k2+9 · 값 수 = 서버 COUNT(두 LIKE 의 AND) · 값마다 두 낱말을 모두 포함.
#   m 와일드카드 글자: 표 wc(값에 `%` 든 것 5 · `_` 든 것 5 · 그 자리에 x 인 것 5 · 나머지 v…) → "%" = `%` 를 글자 그대로 포함하는 5개만(전부가 아님) ·
#     "u_" = `u_…` 5개만(`ux…` 는 빠짐 = `_` 가 한 글자 와일드카드로 읽히지 않음).
#   n 서버로 못 보내는 검색어 = 잘린 목록에서도 누를 것 없음(act=none · like=-): 한글 낱말 · 구조 질의 꼴(size>1) · 한글이 섞인 낱말 둘 · 눌러도 그대로.
#     (이 팝업의 검색 상자에는 정규식 · 대소문자 · 낱말 옵션 버튼이 없다 = 옵션 판정 대상 없음.)
#   o 서버 읽기 실패 때 직전 목록 유지 = SQLite 로는 길 없음(읽는 중인 표를 다른 접속이 못 지움 · `conn.disconnect` 뒤에도 값 읽기는 성공) → 실서버 i 의 Oracle 갈래에서(표 삭제 · 아래 o).
printf '%s\n' "CREATE TABLE wc AS SELECT id, CASE id % 100 WHEN 0 THEN 'p%' || ((id / 100) % 5) WHEN 1 THEN 'u_' || ((id / 100) % 5) WHEN 2 THEN 'ux' || ((id / 100) % 5) ELSE 'v' || (id % 300) END AS s FROM t;" | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
printf 'SELECT id, s FROM wc ORDER BY id;\n' > "$V1_OUT/vp-wc.sql"
cfg grid.filter_server_values_max 30
DL=$(printf 'SELECT COUNT(DISTINCT s) FROM t WHERE s LIKE \x27%%k2%%\x27 AND s LIKE \x27%%9%%\x27;\n' | cli lite)
DP=$(printf 'SELECT COUNT(DISTINCT s) FROM wc WHERE instr(s, \x27%%\x27) > 0;\n' | cli lite)
DU=$(printf 'SELECT COUNT(DISTINCT s) FROM wc WHERE instr(s, \x27u_\x27) > 0;\n' | cli lite)
LP="open:$W/vp-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:2,${C}@after:3800:grid.vpick.server"
v1_gui l "$LP,${C}@after:6000:grid.vpick:k2 9,${C}@after:6300:grid.vpick.dump:$W/vp-l1.txt,${C}@after:6500:grid.vpick.server,${C}@after:8800:grid.vpick.dump:$W/vp-l2.txt,$(X 9300)" 30 lite
expect_not l-no-panic "$V1_OUT/l.stderr" "panicked"
expect_eq l-two-words-offer-server "$(hv l1 src)/$(hv l1 act)" "capped:30/search"
expect_eq l-two-words-pushed-and "$(hv l2 src)/$(hv l2 like)/$(hv l2 act)/$(nvals l2)/$(vals l2 | grep -c 'k2.*9\|9.*k2')" "server/k2+9/none/$DL/$DL"
v1_gui m "open:$W/vp-wc.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:1,${C}@after:3800:grid.vpick.server,${C}@after:6000:grid.vpick.dump:$W/vp-m0.txt,${C}@after:6200:grid.vpick:%,${C}@after:6500:grid.vpick.dump:$W/vp-m1.txt,${C}@after:6700:grid.vpick.server,${C}@after:9000:grid.vpick.dump:$W/vp-m2.txt,${C}@after:9200:grid.vpick:u_,${C}@after:9500:grid.vpick.dump:$W/vp-m3.txt,${C}@after:9700:grid.vpick.server,${C}@after:12000:grid.vpick.dump:$W/vp-m4.txt,$(X 12500)" 35 lite
expect_not m-no-panic "$V1_OUT/m.stderr" "panicked"
expect_eq m-setup-counts "$DP/$DU" "5/5"
expect_eq m-capped-first "$(hv m0 src)/$(hv m1 act)" "capped:30/search"
expect_eq m-percent-is-literal "$(hv m2 src)/$(hv m2 like)/$(nvals m2)/$(vals m2 | grep -c '%')" "server/%/$DP/$DP"
expect_eq m-underscore-offers-again "$(hv m3 act)" "search"
expect_eq m-underscore-is-literal "$(hv m4 src)/$(hv m4 like)/$(nvals m4)/$(vals m4 | grep -c 'u_')/$(vals m4 | grep -c 'ux')" "server/u_/$DU/$DU/0"
v1_gui n "$LP,${C}@after:6000:grid.vpick:가,${C}@after:6300:grid.vpick.dump:$W/vp-n1.txt,${C}@after:6500:grid.vpick.server,${C}@after:8000:grid.vpick.dump:$W/vp-n1s.txt,${C}@after:8200:grid.vpick:size>1,${C}@after:8500:grid.vpick.dump:$W/vp-n2.txt,${C}@after:8700:grid.vpick:k1 가,${C}@after:9000:grid.vpick.dump:$W/vp-n3.txt,$(X 9500)" 30 lite
expect_not n-no-panic "$V1_OUT/n.stderr" "panicked"
expect_eq n-hangul-word-local-only "$(hv n1 src)/$(hv n1 act)/$(hv n1 like)" "capped:30/none/-"
expect_eq n-press-does-nothing "$(hv n1s src)/$(hv n1s act)/$(hv n1s like)" "capped:30/none/-"
expect_eq n-structured-query-local-only "$(hv n2 act)/$(hv n2 like)" "none/-"
expect_eq n-mixed-hangul-word-local-only "$(hv n3 act)/$(hv n3 like)" "none/-"
cfg grid.filter_server_values_max 1000
# j — 큰 결과의 값 목록은 시간 예산만큼씩 이어 만든다(T-284 ②③ · 설정 grid.filter_values_budget_ms · 12-29): 20만 행 · 전부 다른 값 · 예산 1 ms →
#     여는 바로 그 순간 = `built=n/N`(n < N) · 잠시 뒤 = `built=done` 이고 값 수 = 서버가 센 고유 수(한 번에 만든 것과 같다) · 검색도 다 만든 목록에서.
printf '%s\n' "CREATE TABLE big AS WITH RECURSIVE r(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM r WHERE i < 200000) SELECT i AS id, 'name_' || printf('%011d', i) AS s FROM r;" | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
DB=$(printf 'SELECT COUNT(DISTINCT s) FROM big;\n' | cli lite)
DB7=$(printf 'SELECT COUNT(DISTINCT s) FROM big WHERE s LIKE \x27%%77%%\x27;\n' | cli lite)
printf 'SELECT s, id FROM big;\n' > "$V1_OUT/vp-big.sql"
cfg grid.max_rows 1000000; cfg grid.filter_values_budget_ms 1
v1_gui j "open:$W/vp-big.sql,${C}@after:1500:run.all,${C}@after:4000:grid.fetch_all,${C}@after:16000:grid.funnel:0,${C}@after:16000:grid.vpick.dump:$W/vp-j0.txt,${C}@after:36000:grid.vpick.dump:$W/vp-j1.txt,${C}@after:36200:grid.vpick:77,${C}@after:38000:grid.vpick.dump:$W/vp-j2.txt,$(X 38500)" 70 lite
cfg grid.max_rows 100; cfg grid.filter_values_budget_ms 30
expect_not j-no-panic "$V1_OUT/j.stderr" "panicked"
jb=$(hv j0 built); expect_eq j-opens-partly-built "$( [ "$jb" != done ] && [ "${jb#*/}" = "$DB" ] && [ "${jb%/*}" -lt "$DB" ] 2>/dev/null && echo partial || echo "$jb")" "partial"
expect_eq j-finishes-with-all-values "$(hv j1 built)/$(hv j1 visible)" "done/$DB/$DB"
expect_eq j-search-on-finished-list "$(hv j2 built)/$(hv j2 visible)" "done/$DB7/$DB"
# h(SQLite) = 판정 불가 — 그리드가 읽는 중인 SQLite 표는 다른 접속이 지우지 못한다(잠금) → h는 i의 Oracle에서(열린 커서가 있어도 DROP 가능)
echo "SKIP $V1_NAME h-sqlite 판정 불가(SQLite 잠금 · h = Oracle에서)"
rm -rf "$V1_HOME"; V1_HOME=""

# i — 실서버(b · c)
for d in oracle mssql postgres; do
  case $d in oracle) P=${NSQL_ORACLE_PROFILE:-};; mssql) P=${NSQL_MSSQL_PROFILE:-};; postgres) P=${NSQL_PG_PROFILE:-};; esac
  [ -n "$P" ] || { echo "SKIP $V1_NAME i-$d env 없음"; continue; }
  v1_home en 1
  if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME i-$d 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; continue; fi
  cfg grid.max_rows 100; cfg grid.filter_server auto; cfg driver.auto_upgrade off; cfg grid.filter_server_values_max 1000
  T="NSQLT_VP$$"
  case $d in
    oracle) MK="CREATE TABLE $T AS SELECT LEVEL AS id, MOD(LEVEL, 200) AS n, MOD(LEVEL, 50) AS c50 FROM dual CONNECT BY LEVEL <= 5000;"; DROP="DROP TABLE $T PURGE;";;
    mssql) MK="CREATE TABLE $T (id int NOT NULL, n AS (id % 200), c50 AS (id % 50)); INSERT INTO $T (id) SELECT TOP 5000 ROW_NUMBER() OVER (ORDER BY (SELECT NULL)) FROM sys.all_objects x CROSS JOIN sys.all_objects y; COMMIT;"; DROP="DROP TABLE $T; COMMIT;";;   # SELECT … INTO 새 표 = CLI에서 표가 안 생김(12-10 관찰)
    postgres) MK="CREATE TABLE $T AS SELECT i AS id, i % 200 AS n, i % 50 AS c50 FROM generate_series(1, 5000) AS s(i); COMMIT;"; DROP="DROP TABLE $T; COMMIT;";;
  esac
  printf '%s\n' "$MK" | "$V1_NSQL" run -c "$P" --no-prompt - >/dev/null 2>&1
  printf 'SELECT id, n, c50 FROM %s ORDER BY id;\n' "$T" > "$V1_OUT/vp-i-$d.sql"
  v1_gui "i$d" "open:$W/vp-i-$d.sql,${C}@after:1500:run.all,${C}@after:8000:grid.dump:$W/vp-i$d-pre.txt,${C}@after:8200:grid.funnel:1,${C}@after:8500:grid.vpick.server,${C}@after:14000:grid.vpick.dump:$W/vp-i$d-b.txt,${C}@after:14200:status.dump:$W/vp-i$d-st.txt,$(X 14500)" 50 "$P"
  cfg grid.filter_server_values_max 10
  v1_gui "i${d}c" "open:$W/vp-i-$d.sql,${C}@after:1500:run.all,${C}@after:8200:grid.funnel:2,${C}@after:8500:grid.vpick.server,${C}@after:14000:grid.vpick.dump:$W/vp-i$d-c.txt,$(X 14500)" 50 "$P"
  v1_gui "i${d}s" "open:$W/vp-i-$d.sql,${C}@after:1500:run.all,${C}@after:8200:grid.funnel:2,${C}@after:8500:grid.vpick.server,${C}@after:13000:grid.vpick:49,${C}@after:13300:grid.vpick.server,${C}@after:19000:grid.vpick.dump:$W/vp-i$d-s.txt,${C}@after:19200:status.dump:$W/vp-i$d-sst.txt,$(X 19500)" 55 "$P"
  expect_eq "i$d-s-number-column-search-pushed" "$(hv i$d-s src)/$(hv i$d-s like)/$(vals i$d-s | tr -d '\n')" "server/49/49"
  if [ $d = oracle ]; then   # h — 출처 표가 사라짐(다른 접속이 DROP) → local + 상태줄 오류 · 이어서 다른 조회 OK
    cfg grid.filter_server_values_max 1000
    printf '%s\n' "CREATE TABLE ${T}G AS SELECT LEVEL AS id, MOD(LEVEL, 200) AS n FROM dual CONNECT BY LEVEL <= 5000;" | "$V1_NSQL" run -c "$P" --no-prompt - >/dev/null 2>&1
    printf 'SELECT id, n FROM %sG ORDER BY id;\n' "$T" > "$V1_OUT/vp-h.sql"; printf 'SELECT 1 AS x FROM dual;\n' > "$V1_OUT/vp-h2.sql"
    v1_gui h "open:$W/vp-h.sql,${C}@after:1500:run.all,${C}@after:8000:grid.funnel:1,${C}@after:8100:grid.vpick.dump:$W/vp-h0.txt,${C}@after:11000:grid.vpick.server,${C}@after:16000:grid.vpick.dump:$W/vp-h.txt,${C}@after:16100:status.dump:$W/vp-h-st.txt,${C}@after:16300:open:$W/vp-h2.sql,${C}@after:17300:run.all,${C}@after:21000:grid.dump:$W/vp-h-after.txt,$(X 21500)" 50 "$P" &
    hp=$!; for k in $(seq 1 150); do [ -s "$V1_OUT/vp-h0.txt" ] && break; sleep 0.1; done
    printf 'DROP TABLE %sG PURGE;\n' "$T" | "$V1_NSQL" run -c "$P" --no-prompt - > "$V1_OUT/vp-h-drop.txt" 2>&1; wait $hp
    expect_not h-no-panic "$V1_OUT/h.stderr" "panicked"
    expect_eq "h-back-to-local(앞 src=$(hv h0 src))" "$(hv h src)" "local"
    expect "h-status-values-message" "$V1_OUT/vp-h-st.txt" "Could not read values from the server: ORA-"   # 값 읽기 실패 = 필터 문구와 다른 문구(12-30)
    expect_not "h-status-not-filter-message" "$V1_OUT/vp-h-st.txt" "Filter not applied"
    expect_eq h-session-usable "$(gv h-after rows)" "1"
    # o — 서버 목록을 받은 **뒤의** 실패(12-30): 상한 10 → 서버 읽기(capped) → "49" 를 서버로 = src=server like=49 → 다른 접속이 표를 DROP →
    #     다른 검색어 "4" 로 서버 읽기 = 실패 → 직전 목록 그대로(src · like · 값 수 불변) + 상태줄 오류 · 패닉 0 · 이어서 다른 조회 OK.
    cfg grid.filter_server_values_max 10
    printf '%s\n' "CREATE TABLE ${T}H AS SELECT LEVEL AS id, MOD(LEVEL, 200) AS n, MOD(LEVEL, 50) AS c50 FROM dual CONNECT BY LEVEL <= 5000;" | "$V1_NSQL" run -c "$P" --no-prompt - >/dev/null 2>&1
    printf 'SELECT id, n, c50 FROM %sH ORDER BY id;\n' "$T" > "$V1_OUT/vp-o.sql"
    v1_gui o "open:$W/vp-o.sql,${C}@after:1500:run.all,${C}@after:8200:grid.funnel:2,${C}@after:8500:grid.vpick.server,${C}@after:13000:grid.vpick:49,${C}@after:13300:grid.vpick.server,${C}@after:18000:grid.vpick.dump:$W/vp-o0.txt,${C}@after:26000:grid.vpick:4,${C}@after:26300:grid.vpick.dump:$W/vp-o1.txt,${C}@after:26500:grid.vpick.server,${C}@after:31500:grid.vpick.dump:$W/vp-o2.txt,${C}@after:31600:status.dump:$W/vp-o-st.txt,${C}@after:31800:open:$W/vp-h2.sql,${C}@after:32800:run.all,${C}@after:36500:grid.dump:$W/vp-o-after.txt,$(X 37000)" 70 "$P" &
    op=$!; for k in $(seq 1 250); do [ -s "$V1_OUT/vp-o0.txt" ] && break; sleep 0.1; done
    printf 'DROP TABLE %sH PURGE;\n' "$T" | "$V1_NSQL" run -c "$P" --no-prompt - > "$V1_OUT/vp-o-drop.txt" 2>&1; wait $op
    expect_not o-no-panic "$V1_OUT/o.stderr" "panicked"
    expect_eq o-before-server-list "$(hv o0 src)/$(hv o0 like)" "server/49"
    expect_eq o-other-word-offers-server "$(hv o1 act)" "search"
    expect_eq "o-failed-read-keeps-previous-list(DROP 오류 $(grep -c 'ORA-' "$V1_OUT/vp-o-drop.txt"))" "$(hv o2 src)/$(hv o2 like)/$(hv o2 visible | cut -d/ -f2)" "$(hv o0 src)/$(hv o0 like)/$(hv o0 visible | cut -d/ -f2)"
    expect "o-status-values-message" "$V1_OUT/vp-o-st.txt" "Could not read values from the server: ORA-"   # 값 읽기 실패 = 필터 문구와 다른 문구(12-30)
    expect_not "o-status-not-filter-message" "$V1_OUT/vp-o-st.txt" "Filter not applied"
    expect_eq o-session-usable "$(gv o-after rows)" "1"
    printf 'DROP TABLE %sH PURGE;\n' "$T" | "$V1_NSQL" run -c "$P" --no-prompt - >/dev/null 2>&1   # 장면이 중간에 죽어도 남지 않게(이미 없으면 오류뿐)
  fi
  expect_not "i$d-no-panic" "$V1_OUT/i$d.stderr" "panicked"
  expect_eq "i$d-b-server-200(상태줄 $(head -c 120 "$V1_OUT/vp-i$d-st.txt" 2>/dev/null | tr '\n' ' '))" "$(hv i$d-b src)/$(nvals i$d-b)" "server/200"
  expect_eq "i$d-b-sorted-numeric" "$(sorted_num i$d-b)" "yes"   # PG 글 결과도 값이 전부 수면 수 순(e26e1ee7 · 12-10)
  expect_eq "i$d-c-capped" "$(hv i$d-c src)/$(nvals i$d-c)" "capped:10/10"
  printf '%s\n' "$DROP" | "$V1_NSQL" run -c "$P" --no-prompt - >/dev/null 2>&1
  rm -rf "$V1_HOME"; V1_HOME=""
done
v1_done
