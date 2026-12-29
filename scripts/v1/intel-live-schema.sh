#!/usr/bin/env bash
# V1 intel-live-schema — 접두 없는 자리(`SELECT * FROM <머리>`)의 완성 후보에 **세션의 현재 스키마** 표가 나온다(T-264 S2 회귀). **실서버** — env가 없으면 SKIP.
#   env = NSQL_ORACLE_PROFILE · NSQL_MSSQL_PROFILE 가운데 있는 것만(프로필 이름 · 익명화). 읽기만(카탈로그 조회 · 객체 없음).
#   a CLI 로 현재 스키마의 표 이름 하나를 읽는다(이름순 첫째)   b 그 이름의 앞 세 글자를 친 자리에서 완성(`intel.probe`)을 부르면 후보에 그 표가 있다
#   키·마우스 주입 0 · 격리 홈(프로필 사본 = 끝에 즉시 삭제) · 운영(PRD) 표식 프로필은 SKIP · 표 이름은 산출물 밖으로 내지 않는다(판정 줄에는 글자 수만).
. "$(dirname "$0")/../lib/v1.sh"
if [ -z "${NSQL_ORACLE_PROFILE:-}" ] && [ -z "${NSQL_MSSQL_PROFILE:-}" ]; then
  echo "SKIP $V1_NAME env NSQL_ORACLE_PROFILE · NSQL_MSSQL_PROFILE 없음(실서버 프로필 이름은 env로 · 익명화)"; rm -f "$_V1_MARK"; exit 0
fi
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/ils-*
C="@connected:@after"
for d in oracle mssql; do
  case $d in
    oracle) P=${NSQL_ORACLE_PROFILE:-}; Q="SELECT MIN(table_name) AS v FROM user_tables WHERE table_name NOT LIKE 'BIN\$%';";;
    mssql)  P=${NSQL_MSSQL_PROFILE:-};  Q="SELECT MIN(name) AS v FROM sys.tables WHERE schema_id = SCHEMA_ID();";;
  esac
  [ -n "$P" ] || { echo "SKIP $V1_NAME $d env 없음"; continue; }
  v1_home en 1
  if v1_cli conn list | awk -v n="$P" '$1==n {print $3}' | grep -qi prd; then echo "SKIP $V1_NAME $d 운영 표식"; rm -rf "$V1_HOME"; V1_HOME=""; continue; fi
  printf '%s\n' "$Q" > "$V1_OUT/ils-$d-q.sql"
  T=$(v1_cli run -c "$P" --no-prompt -f tsv "$W/ils-$d-q.sql" | grep -v '^\[driver\]' | awk 'f {print; exit} $1=="v" || $1=="V" {f=1}' | tr -d '\r')
  if [ -z "$T" ] || [ "$T" = NULL ]; then v1_failmsg "$d-a-table-name" "현재 스키마의 표 이름을 읽지 못했다(표가 없거나 접속 실패)"; rm -rf "$V1_HOME"; V1_HOME=""; continue; fi
  v1_pass "$d-a-table-name(${#T}자)"
  printf 'SELECT * FROM %s' "$(printf '%s' "$T" | cut -c1-3)" > "$V1_OUT/ils-$d.sql"
  # 첫 호출이 버킷을 부르고(불러오는 중) 둘째 호출이 채워진 목록을 본다.
  v1_gui "ils-$d" "$C:3000:open:$W/ils-$d.sql,$C:4000:editor.caret:end,$C:4500:intel.probe,$C:9000:editor.caret:end,$C:9300:intel.probe,$C:10800:intel.dump:$W/ils-$d-c.txt,$C:11200:file.exit,$C:11600:toolbar.pick:project.exit_skip" 35 "$P"
  if grep -qiF -- "$T" "$V1_OUT/ils-$d-c.txt" 2>/dev/null; then v1_pass "$d-b-current-schema-table-in-candidates"
  else v1_failmsg "$d-b-current-schema-table-in-candidates" "후보 $(grep -c . "$V1_OUT/ils-$d-c.txt" 2>/dev/null)줄에 그 표가 없다"; fi
  expect_not "$d-no-panic" "$V1_OUT/ils-$d.stderr" "panicked"
  rm -f "$V1_OUT/ils-$d-c.txt" "$V1_OUT/ils-$d.sql"   # 표 이름이 든 산출물은 남기지 않는다
  rm -rf "$V1_HOME"; V1_HOME=""
done
v1_done
