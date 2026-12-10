#!/usr/bin/env bash
# V1 filter-ask — 부분 결과에 필터를 걸 때 묻기 카드(T-285 · `grid.filter_server = ask` · 12-10).
#   판정 = `toast.dump`(카드 · 두 버튼 동작 id) · `grid.dump` 머리(`more=` · `filters=` · `promoted=` · `rows=`) · `txlog.dump`(보낸 SELECT).
#   a  ask + 부분 결과(5,000행 · 페이지 100) + 필터 `a > 50` → 카드 1장 [Query server] · [Fetched rows only] → [Query server](`toast.action`)
#      → 승격 · 보낸 SELECT에 필터 술어 · 나머지 받기 뒤 행 수 = 서버 일치 수(4,950)
#   b  다른 실행에서 [Fetched rows only](`grid.filter_ask_local`) → 카드 사라짐 · 승격 없음 · 보낸 SELECT 하나 그대로 · 로컬 필터 유지(가져온 100행 중 50행)
#   c  b에 이어 같은 결과에서 필터를 바꿔도 카드가 다시 뜨지 않는다
#   d  완전한 결과(50행 표) + 필터 = 카드 없음
#   e  auto = 카드 없이 바로 승격 · local = 카드 없음 · 승격 없음
#   f  실서버(env NSQL_PG_PROFILE 또는 NSQL_MSSQL_PROFILE 중 먼저 있는 것) = a 한 번(임시 표 `NSQLT_FA<pid>` · 끝에 DROP · 운영 표식 SKIP)
#   헤드리스 · 격리 홈 · 입력 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/fa-*.txt
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
printf '%s\n' "CREATE TABLE big (a INTEGER, b TEXT);" "INSERT INTO big WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 5000) SELECT n, 'v' || n FROM s;" \
  "CREATE TABLE small (a INTEGER, b TEXT);" "INSERT INTO small SELECT a, b FROM big WHERE a <= 50;" | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
expect_eq setup-rows "$(printf 'SELECT (SELECT COUNT(*) FROM big) || \x27/\x27 || (SELECT COUNT(*) FROM small);\n' | "$V1_NSQL" run -c lite --no-prompt -f tsv - 2>/dev/null | tail -n 1 | tr -d '\r')" "5000/50"
printf 'SELECT a, b FROM big ORDER BY a;\n' > "$V1_OUT/fa-big.sql"; printf 'SELECT a, b FROM small ORDER BY a;\n' > "$V1_OUT/fa-small.sql"
cfg() { "$V1_NSQL" config set "$1" "$2" >/dev/null 2>&1; }
cfg grid.max_rows 100
hv() { head -n 2 "$V1_OUT/fa-$1.txt" 2>/dev/null | grep -o "$2=[^ ]*" | head -n 1 | cut -d= -f2; }
ncard() { grep -c 'grid.filter_ask_server' "$V1_OUT/fa-$1.txt" 2>/dev/null; }
nsel() { grep -c '^[^|]*|SELECT' "$V1_OUT/fa-$1.txt" 2>/dev/null; }
# 실행 틀 — <태그> <sql 파일> <필터 뒤 명령들> [접두] [인자]
go() { local tag=$1 q=$2 rest=$3 p=${4:-"@connected:"} arg=${5:-lite} ex=${6:-16000}
  v1_gui "$tag" "open:$W/$q,${p}@after:1500:run.all,${p}@after:4000:grid.dump:$W/fa-$tag-pre.txt,${p}@after:4300:grid.addfilter:0;gt;50,${p}@after:5300:toast.dump:$W/fa-$tag-t1.txt,${p}@after:5400:grid.dump:$W/fa-$tag-g1.txt,$rest,${p}@after:$ex:file.exit,${p}@after:$((ex + 500)):toolbar.pick:project.exit_skip" $((ex / 1000 + 40)) $arg
  expect_not "$tag-no-panic" "$V1_OUT/$tag.stderr" "panicked"; }

# a — ask · [Query server]
cfg grid.filter_server ask
A="@connected:@after:5700:toast.action,@connected:@after:8500:grid.dump:$W/fa-a-g2.txt,@connected:@after:8700:grid.fetch_all,@connected:@after:12500:grid.dump:$W/fa-a-g3.txt,@connected:@after:12700:toast.dump:$W/fa-a-t2.txt,@connected:@after:12900:txlog.dump:$W/fa-a-tx.txt"
go a fa-big.sql "$A"
expect_eq a-partial-before "$(hv a-pre more)" "true"
expect_eq a-one-card "$(ncard a-t1)" "1"
expect a-card-title "$V1_OUT/fa-a-t1.txt" "Result is partially fetched"
expect a-card-button-server "$V1_OUT/fa-a-t1.txt" "|grid.filter_ask_server"
expect a-card-button-local "$V1_OUT/fa-a-t1.txt" "|grid.filter_ask_local"
expect_eq a-local-filter-while-card "$(hv a-g1 filters)/$(hv a-g1 promoted)" "1/false"
expect_eq a-promoted-after-server "$(hv a-g2 promoted)" "true"
expect_eq a-rows-equal-server-count "$(hv a-g3 rows)" "4950"
expect_eq a-card-gone "$(ncard a-t2)" "0"
if grep -q '|SELECT.*50' "$V1_OUT/fa-a-tx.txt" 2>/dev/null && [ "$(nsel a-tx)" -ge 2 ]; then v1_pass "a-server-sql-has-filter"; else v1_failmsg "a-server-sql-has-filter" "$(grep '|SELECT' "$V1_OUT/fa-a-tx.txt" 2>/dev/null | cut -c1-200 | tr '\n' '¶')"; fi
# b · c — [Fetched rows only] · 같은 결과에서 다시 안 물음
B="@connected:@after:5700:grid.filter_ask_local,@connected:@after:6500:toast.dump:$W/fa-b-t2.txt,@connected:@after:6600:grid.dump:$W/fa-b-g2.txt,@connected:@after:6800:grid.rmfilter:0,@connected:@after:7300:grid.addfilter:0;gt;60,@connected:@after:8300:toast.dump:$W/fa-b-t3.txt,@connected:@after:8400:grid.dump:$W/fa-b-g3.txt,@connected:@after:8600:txlog.dump:$W/fa-b-tx.txt"
go b fa-big.sql "$B"
expect_eq b-one-card-first "$(ncard b-t1)" "1"
expect_eq b-card-gone-after-local "$(ncard b-t2)" "0"
expect_eq b-local-kept "$(hv b-g2 filters)/$(hv b-g2 promoted)/$(hv b-g2 rows)" "1/false/50"
expect_eq b-sql-unchanged "$(nsel b-tx)" "1"
expect_eq c-no-card-again "$(ncard b-t3)" "0"
expect_eq c-local-refilter "$(hv b-g3 promoted)/$(hv b-g3 rows)" "false/40"
# d — 완전한 결과 = 카드 없음
go d fa-small.sql "@connected:@after:5600:grid.dump:$W/fa-d-g2.txt"
expect_eq d-complete-result "$(hv d-pre more)" "false"
expect_eq d-no-card "$(ncard d-t1)" "0"
# e — auto · local 회귀
cfg grid.filter_server auto
go e1 fa-big.sql "@connected:@after:8000:grid.dump:$W/fa-e1-g2.txt"
expect_eq e-auto-no-card "$(ncard e1-t1)" "0"
expect_eq e-auto-promoted "$(hv e1-g2 promoted)" "true"
cfg grid.filter_server local
go e2 fa-big.sql "@connected:@after:8000:grid.dump:$W/fa-e2-g2.txt"
expect_eq e-local-no-card "$(ncard e2-t1)" "0"
expect_eq e-local-not-promoted "$(hv e2-g2 promoted)/$(hv e2-g2 rows)" "false/50"
rm -rf "$V1_HOME"; V1_HOME=""

# f — 실서버 하나(a 한 번)
D=""; P=""; if [ -n "${NSQL_PG_PROFILE:-}" ]; then D=postgres; P=$NSQL_PG_PROFILE; elif [ -n "${NSQL_MSSQL_PROFILE:-}" ]; then D=mssql; P=$NSQL_MSSQL_PROFILE; fi
if [ -z "$P" ]; then echo "SKIP $V1_NAME f env 없음(NSQL_PG_PROFILE · NSQL_MSSQL_PROFILE)"; else
  v1_home en 1
  if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME f 운영 표식"; else
    cfg grid.max_rows 100; cfg grid.filter_server ask; cfg driver.auto_upgrade off
    T="NSQLT_FA$$"
    if [ $D = postgres ]; then MK="CREATE TABLE $T (a integer, b text); INSERT INTO $T SELECT n, 'v' || n FROM generate_series(1, 5000) AS s(n); COMMIT;"
    else MK="CREATE TABLE $T (a int, b varchar(20)); INSERT INTO $T SELECT TOP 5000 ROW_NUMBER() OVER (ORDER BY (SELECT NULL)), 'v' FROM sys.all_objects x CROSS JOIN sys.all_objects y; COMMIT;"; fi
    printf '%s\n' "$MK" | "$V1_NSQL" run -c "$P" --no-prompt - >/dev/null 2>&1
    printf 'SELECT a, b FROM %s ORDER BY a;\n' "$T" > "$V1_OUT/fa-srv.sql"
    F="@connected:@after:5700:toast.action,@connected:@after:9000:grid.dump:$W/fa-f-g2.txt,@connected:@after:9200:grid.fetch_all,@connected:@after:40000:grid.dump:$W/fa-f-g3.txt,@connected:@after:40200:txlog.dump:$W/fa-f-tx.txt"
    go f fa-srv.sql "$F" "@connected:" "$P" 41000
    expect_eq "f-$D-one-card" "$(ncard f-t1)" "1"
    expect_eq "f-$D-promoted" "$(hv f-g2 promoted)" "true"
    expect_eq "f-$D-server-rows-equal-match-count(src · more=$(hv f-g3 more))" "$(hv f-g3 src)" "4950"
    # 12-10 관찰 = PG 단순 질의 결과 칸이 글이라 남은 로컬 필터 `a > 50`이 글자 비교 → 보이는 행 550 → T-566(c61c1db4 · `pg.describe_types` 기본 켬)으로
    #   열 타입 이름이 붙어 수 비교 = 4,950(12-11 · SQL Server는 종전부터 수)
    expect_eq "f-$D-local-filter-numeric(rows)" "$(hv f-g3 rows)" "4950"
    printf 'DROP TABLE %s;\nCOMMIT;\n' "$T" | "$V1_NSQL" run -c "$P" --no-prompt - >/dev/null 2>&1
    echo "INFO $V1_NAME f 임시 표 삭제 뒤 남은 수 = $(printf "SELECT COUNT(*) FROM information_schema.tables WHERE table_name IN ('$T', '$(echo "$T" | tr 'A-Z' 'a-z')');\n" | "$V1_NSQL" run -c "$P" --no-prompt -f tsv - 2>/dev/null | tail -n 1 | tr -d '\r')"
  fi
  rm -rf "$V1_HOME"; V1_HOME=""
fi
v1_done
