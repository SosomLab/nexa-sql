#!/usr/bin/env bash
# V1 explorer-size-zero — 탐색기 용량 칸의 "세그먼트 없는 테이블"(D-571 `explorer.size_zero` · T-524 ②): 실서버 Oracle(개발 프로필)에서
#   지연 세그먼트 생성 테이블(행 0 · `segment_created = NO`)을 임시로 만들고 `explorer.dump`의 용량 칸을 본다.
#   ① 기본(`show`) = `0B` ② `explorer.size_zero=hide` = 빈 칸. 대조 = 덤프의 그 테이블 줄 마지막 칸.
#   프로필 = env NSQL_ORACLE_PROFILE(실제 이름은 저장소에 쓰지 않는다 · 익명화) · 없으면 SKIP · 운영 표식(TYPE=PRD)이면 SKIP(접속하지 않음) ·
#   서버가 세그먼트를 바로 만드는 설정(`segment_created` ≠ NO)이면 SKIP 판정 불가.
#   임시 객체 = NSQLT_SZ_<pid> 1개(적용·데이터 없음) → 끝에 `DROP TABLE … PURGE`(휴지통에 남기지 않는다) + 남은 수 0 · 휴지통 0 대조.
#   ★ 정리는 격리 홈 삭제보다 **앞**에서 한다 — 홈이 이미 없으면 NSQL_HOME을 풀고(실제 프로필) 지운다(journal 11-27 §5 · 11-27 §6 교훈:
#     홈을 먼저 지우면 nsql이 프로필을 못 찾아 DROP이 실패하고 임시 테이블이 남는다). 중간에 죽어도 EXIT trap이 같은 정리를 한다.
#   탐색기 덤프에는 실제 스키마 이름이 들어 있어 판정이 통과하면 지운다(실패 때만 남긴다 · V1_KEEP_DUMP=1이면 늘 남김) · 키·마우스 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_ORACLE_PROFILE
PROF=$NSQL_ORACLE_PROFILE
row=$(v1_cli conn list | awk -v n="$PROF" '$1==n')
[ -n "$row" ] || { echo "SKIP $V1_NAME 프로필 없음(env NSQL_ORACLE_PROFILE)"; exit 0; }
echo "$row" | awk '{print $3}' | grep -qi prd && { echo "SKIP $V1_NAME 운영 표식 프로필 — 접속하지 않음"; exit 0; }
v1_home en 1
W=$(v1_m "$V1_OUT"); C="@connected:@after"
# 한 문장 → 마지막 값 한 줄(접속 안내 줄 = 주소가 있어 판정 밖으로 · 오류 원문은 sql.err).
sql() { printf '%s\n' "$1" | timeout 60 "$V1_NSQL" run -c "$PROF" --no-prompt -f tsv - 2> "$V1_OUT/sql.err" | grep -v '^접속\|^Connected\|^Connect' | tail -n 1; }
T="NSQLT_SZ_$$"; LEFT=""; BIN=""
drop_tmp() {
  [ -n "$T" ] || return 0
  [ -d "${V1_HOME:-/nonexistent}" ] || unset NSQL_HOME
  sql "DROP TABLE $T PURGE;" >/dev/null
  LEFT=$(sql "SELECT COUNT(*) FROM user_tables WHERE table_name = '$T';")
  BIN=$(sql "SELECT COUNT(*) FROM user_recyclebin WHERE original_name = '$T';")
  [ "$LEFT" = 0 ] && [ "$BIN" = 0 ] || echo "WARN $V1_NAME 임시 테이블 정리 확인 필요($T · 남은 수=$LEFT · 휴지통=$BIN)"
  T=""
}
trap drop_tmp EXIT
U=$(sql "SELECT USER FROM dual;")
[ -n "$U" ] || { echo "SKIP $V1_NAME 판정 불가(접속 실패: $(grep -m1 -E 'ORA-|rror' "$V1_OUT/sql.err" | cut -c1-120))"; T=""; rm -rf "$V1_HOME"; exit 0; }
sql "CREATE TABLE $T (id NUMBER CONSTRAINT ${T}_PK PRIMARY KEY, name VARCHAR2(20));" >/dev/null
SEG=$(sql "SELECT segment_created FROM user_tables WHERE table_name = '$T';")
if [ "$SEG" != NO ]; then
  echo "SKIP $V1_NAME 판정 불가(segment_created='$SEG' — 임시 테이블을 못 만들었거나 서버가 세그먼트를 바로 만든다)"
  drop_tmp; rm -rf "$V1_HOME"; exit 0
fi
v1_pass "segment-not-created"
# 한 판 — <태그>: 내 스키마 ▸ Tables를 펼치고 용량이 온 뒤 덤프 → SZ = 그 테이블 줄의 마지막 칸.
size_of() {
  v1_gui "$1" "$C:3000:explorer.expand:$U,$C:6000:explorer.expand:Tables,$C:14000:explorer.dump:$W/$1-ex.txt,$C:15000:file.exit" 45 "$PROF"
  local r; r=$(grep -F "|$T|" "$V1_OUT/$1-ex.txt" 2>/dev/null | head -1)
  if [ -n "$r" ]; then SZ=$(echo "$r" | awk -F'|' '{print $NF}'); else SZ="(줄 없음)"; fi
}
keep=${V1_KEEP_DUMP:-0}
v1_set explorer.sizes=on
size_of show; expect_eq "default-shows-0B" "$SZ" "0B"; [ "$SZ" = "0B" ] || keep=1
v1_set explorer.size_zero=hide
size_of hide; expect_eq "hide-blank" "$SZ" ""; [ -z "$SZ" ] || keep=1
[ "$keep" = 1 ] || rm -f "$V1_OUT"/show-ex.txt "$V1_OUT"/hide-ex.txt
TN=$T; drop_tmp
expect_eq "dropped" "$LEFT" "0"
expect_eq "recyclebin-empty" "$BIN" "0"
echo "INFO $V1_NAME 임시 테이블 ${TN%_*}_<pid> · 남은 수=$LEFT · 휴지통=$BIN"
v1_done
