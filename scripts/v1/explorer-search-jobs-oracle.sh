#!/usr/bin/env bash
# V1 explorer-search-jobs-oracle — Oracle **실서버**(읽기만): 아무 폴더도 펼치지 않은 채 스케줄러 작업(DBMS_SCHEDULER) 이름을 검색하면 그 작업이 올라온다(T-209 · 12-31).
#   env = NSQL_ORACLE_PROFILE(프로필 이름). env 가 없으면 SKIP · 시스템 스키마가 아닌 보이는 스케줄러 작업이 하나도 없으면 SKIP(대상 없음) — **작업을 새로 만들지 않는다**.
#   판정 = 검색 뒤 `explorer.dump` 에 그 이름의 객체 줄이 있다 · `explorer.header` 에 일치 수가 있고 접힘이 없다 · 검색어를 지우면 그 줄이 사라진다 · 패닉 0.
#   키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 삭제) · 작업 · 스키마 · 서버 이름은 PASS/FAIL/INFO 줄에 내지 않는다(익명화). 드라이버 = thin(`NSQL_ORACLE_DRIVERS` 를 주면 그것).
export NSQL_ORACLE_DRIVERS="${NSQL_ORACLE_DRIVERS:-thin}"
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_ORACLE_PROFILE
P=$NSQL_ORACLE_PROFILE
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/sj-*
v1_home en 1
v1_set explorer.filter_expand=on explorer.search_scope=all
SYSOWN="'SYS','SYSTEM','XDB','MDSYS','CTXSYS','WMSYS','OLAPSYS','LBACSYS','DVSYS','GSMADMIN_INTERNAL','ORDSYS','EXFSYS','FLOWS_FILES','DBSNMP','OUTLN','APPQOSSYS','AUDSYS','OJVMSYS','ORDDATA','ORACLE_OCM'"
printf "SELECT 'JOB=' || MIN(job_name) KEEP (DENSE_RANK FIRST ORDER BY CASE WHEN owner IN (%s) THEN 1 ELSE 0 END, owner, job_name) FROM all_scheduler_jobs;\nSELECT 'NJOB=' || COUNT(*) FROM all_scheduler_jobs;\nSELECT 'NSYS=' || COUNT(*) FROM all_scheduler_jobs WHERE owner IN (%s);\nSELECT 'MINE=' || COUNT(*) FROM all_scheduler_jobs WHERE owner = USER;\n" "$SYSOWN" "$SYSOWN" > "$V1_OUT/sj-q.sql"
timeout 60 "$V1_NSQL" run -c "$P" --no-prompt "$W/sj-q.sql" > "$V1_OUT/sj-q.out" 2>&1 </dev/null
JOB=$(grep -ao '^JOB=[A-Za-z0-9_$#]\+' "$V1_OUT/sj-q.out" | head -1 | cut -d= -f2)
num() { grep -ao "^$1=[0-9]\+" "$V1_OUT/sj-q.out" | head -1 | cut -d= -f2; }; NJOB=$(num NJOB); NSYS=$(num NSYS); MINE=$(num MINE)
# 시스템 스키마의 작업뿐이면 대상 없음 — 12-31 관찰: 시스템 스키마 작업 이름으로 검색하면 0 matches(탐색기에 그 스키마가 보이는지 · 색인 대상인지는 가르지 않았다)
#   01-01 가름: 기본(`explorer.show_system_schemas=off`)에서는 시스템 스키마가 탐색기에 없어 인덱스 대상이 아니다(0 matches = 설계대로) · 켜면 그 작업이 올라온다 →
#   시스템 스키마 작업뿐인 서버에서는 그 설정을 켜고 같은 판정을 한다(작업이 하나도 안 보일 때만 SKIP).
if [ -n "$JOB" ] && [ "${NJOB:-0}" = "${NSYS:-x}" ]; then v1_set explorer.show_system_schemas=on; echo "INFO $V1_NAME 보이는 작업이 전부 시스템 스키마 소유 → explorer.show_system_schemas=on 으로 판정"; fi
if [ -z "$JOB" ]; then echo "SKIP $V1_NAME 대상 없음(보이는 스케줄러 작업 ${NJOB:-?}개 · 그 가운데 시스템 스키마 ${NSYS:-?}개 · 내 스키마 ${MINE:-?}개)"; rm -rf "$V1_HOME"; V1_HOME=""; rm -f "$_V1_MARK" "$V1_OUT"/sj-*; exit 0; fi
echo "INFO $V1_NAME 보이는 스케줄러 작업 = ${NJOB:-?}개(시스템 스키마 ${NSYS:-?}개 · 내 스키마 ${MINE:-?}개) · 검색어 = 그 가운데 하나의 이름(${#JOB}자)"
C="@connected:@after"
v1_gui sj "$C:9000:explorer.stat:$W/sj-s0.txt,$C:9100:explorer.dump:$W/sj-d0.txt,$C:9300:explorer.filter:$JOB,$C:45000:explorer.dump:$W/sj-d1.txt,$C:45000:explorer.header:$W/sj-h1.txt,$C:45000:explorer.stat:$W/sj-s1.txt,$C:45500:explorer.filter:,$C:47000:explorer.dump:$W/sj-d2.txt,$C:47500:file.exit,$C:48000:toolbar.pick:project.exit_skip" 90 "$P"
expect_not no-panic "$V1_OUT/sj.stderr" "panicked"
hit() { grep -ac "|$JOB|" "$V1_OUT/$1" 2>/dev/null; }
expect_eq "before-search-job-not-listed" "$(hit sj-d0.txt)" "0"
if [ "$(hit sj-d1.txt)" -ge 1 ] 2>/dev/null; then echo "  PASS $V1_NAME search-finds-unread-scheduler-job($(hit sj-d1.txt)줄)"; else v1_failmsg search-finds-unread-scheduler-job "검색 뒤 덤프에 그 이름의 줄이 없다"; fi
expect_eq "header-shows-matches" "$([ "$(grep -ac '· [1-9][0-9]* match' "$V1_OUT/sj-h1.txt" 2>/dev/null)" -ge 1 ] && echo yes)" "yes"
expect_eq "header-not-folded" "$(grep -ac 'folded' "$V1_OUT/sj-h1.txt" 2>/dev/null)" "0"
expect_eq "cleared-search-hides-it-again" "$(hit sj-d2.txt)" "0"
echo "INFO $V1_NAME 일치 줄 = $(grep -a "|$JOB|" "$V1_OUT/sj-d1.txt" 2>/dev/null | head -1 | cut -d'|' -f1-2 | tr -d '\r') · 그 위 폴더 = $(grep -a '|folder|' "$V1_OUT/sj-d1.txt" 2>/dev/null | cut -d'|' -f3 | tr -d '\r' | tr '\n' ';' | cut -c1-120) · 헤더 = $(grep -ao '· [0-9]* match[a-z]*' "$V1_OUT/sj-h1.txt" 2>/dev/null | head -1)"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/sj-*
v1_done
