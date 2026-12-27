#!/usr/bin/env bash
# V1 cursor-close — T-93 ⓑ(결과 탭이 사라지면 서버 커서도 닫는다 · docs/43 ③): 실서버 Oracle(개발 프로필)에서 "더 있음"으로 온 SELECT의
#   서버 커서를 **다른 접속(nsql CLI)** 의 `v$open_cursor`로 센다(CURSOR_TYPE = OPEN만 · 세션 커서 캐시 = 닫힌 것).
#   ① 결과 탭 닫기(`result.tab.close`) ② 편집기 탭 닫기(`file.close_tab` = 패널이 통째로 사라짐) ③ 대조군(닫지 않음 = 남아 있어야).
#   프로필 = env NSQL_ORACLE_PROFILE(실제 이름은 저장소에 쓰지 않는다 · 익명화) · 없으면 SKIP · 운영 표식(TYPE=PRD)이면 SKIP(접속하지 않음).
#   읽기 접속만(SELECT · v$open_cursor) · 영속 객체 0 · 격리 홈(프로필 사본)은 v1_done에서 삭제 · 키·마우스 주입 0.
#   권한 없음(ORA-00942 등)이면 SKIP 판정 불가 + 원문.
. "$(dirname "$0")/../lib/v1.sh"
v1_need_env NSQL_ORACLE_PROFILE
PROF=$NSQL_ORACLE_PROFILE
row=$(v1_cli conn list | awk -v n="$PROF" '$1==n')
[ -n "$row" ] || { echo "SKIP $V1_NAME 프로필 없음(env NSQL_ORACLE_PROFILE)"; exit 0; }
echo "$row" | awk '{print $3}' | grep -qi prd && { echo "SKIP $V1_NAME 운영 표식 프로필 — 접속하지 않음"; exit 0; }
v1_home en 1
W=$(v1_m "$V1_OUT")
TAG="NSQLCUR$$$RANDOM"
# 세는 쿼리 자신의 글에 표식이 이어 붙지 않게 LIKE 무늬를 둘로 쪼갠다 · CLI 자기 세션은 뺀다.
HALF1=${TAG:0:4}; HALF2=${TAG:4}
count_open() {   # <산출 파일> — 줄 = CURSOR_TYPE<TAB>N
  printf "SELECT cursor_type, COUNT(*) n FROM v\$open_cursor WHERE sql_text LIKE '%%%s'||'%s%%' AND sid <> SYS_CONTEXT('USERENV','SID') GROUP BY cursor_type;\n" "$HALF1" "$HALF2" \
    | "$V1_NSQL" run -c "$PROF" --no-prompt -f tsv - > "$1" 2> "$1.err"   # 접속 안내 줄(주소)은 판정 파일 밖으로
}
open_n() { awk -F'\t' '$1=="OPEN"{print $2; f=1} END{if(!f) print 0}' "$1"; }
wait_file() { local i; for i in $(seq 1 60); do [ -f "$1" ] && return 0; sleep 0.5; done; return 1; }
# 권한 문턱
count_open "$V1_OUT/probe.tsv"
if grep -qE "ORA-|error|Error" "$V1_OUT/probe.tsv.err"; then echo "SKIP $V1_NAME 판정 불가(v\$open_cursor 조회 실패: $(grep -m1 -E 'ORA-|rror' "$V1_OUT/probe.tsv.err" | cut -c1-120))"; rm -rf "$V1_HOME"; exit 0; fi
printf 'SELECT /* %s */ * FROM all_objects\n' "$TAG" > "$V1_OUT/q.sql"
# 한 판 — <태그> <닫기 명령|none>. 시각 = 접속 뒤 ms · 표식 파일로 바깥 세기와 맞춘다.
run_case() {
  local tag=$1 act=$2 c=""
  rm -f "$V1_OUT/$tag".m1 "$V1_OUT/$tag".m2
  c="@connected:open:$W/q.sql,@connected:@after:1500:run.all,@connected:@after:7000:grid.dump:$W/$tag.a.grid,@connected:@after:7200:fs.write:$W/$tag.m1|1"
  [ "$act" != none ] && c="$c,@connected:@after:15000:$act"
  c="$c,@connected:@after:16000:result.dump:$W/$tag.b.res,@connected:@after:16200:fs.write:$W/$tag.m2|1,@connected:@after:24000:file.exit"
  v1_gui "$tag" "$c" 45 "$PROF" &
  local gp=$!
  if wait_file "$V1_OUT/$tag.m1"; then count_open "$V1_OUT/$tag.before.tsv"; else echo "m1 없음" > "$V1_OUT/$tag.before.tsv"; fi
  if wait_file "$V1_OUT/$tag.m2"; then sleep 1; count_open "$V1_OUT/$tag.after.tsv"; else echo "m2 없음" > "$V1_OUT/$tag.after.tsv"; fi
  wait "$gp"
  echo "INFO $V1_NAME $tag OPEN 전=$(open_n "$V1_OUT/$tag.before.tsv") 후=$(open_n "$V1_OUT/$tag.after.tsv")"   # 접속 안내 줄에 주소가 있어 원문은 싣지 않는다(익명화)
}
run_case rtab result.tab.close
run_case etab file.close_tab
run_case ctrl none
for k in rtab etab ctrl; do expect "$k-more" "$V1_OUT/$k.a.grid" "more=true"; done
for k in rtab etab ctrl; do b=$(open_n "$V1_OUT/$k.before.tsv"); [ "$b" -ge 1 ] && v1_pass "$k-open-before" || v1_failmsg "$k-open-before" "OPEN=$b"; done
expect_eq "rtab-closed" "$(open_n "$V1_OUT/rtab.after.tsv")" 0
expect_eq "etab-closed" "$(open_n "$V1_OUT/etab.after.tsv")" 0
a=$(open_n "$V1_OUT/ctrl.after.tsv"); [ "$a" -ge 1 ] && v1_pass "ctrl-still-open" || v1_failmsg "ctrl-still-open" "OPEN=$a(대조군이 닫힘 = 판정 근거 없음)"
# ── T-93 딸린 결과 탭(스크립트 전체 실행 = 문장마다 결과 탭)의 실행 끝 정리 `prune_child_results`(6cd98db6 · 12-28):
#   세션의 서버 커서는 하나이고(주인 = 마지막으로 "더 있음"이 된 결과 탭), **서버로 가는 문장을 하나라도 더 실행하면 그 커서는 닫힌다**
#   (12-28 실측: S · D · S · S 전체 실행 뒤 D 커서 OPEN = 0). 그래서 탭 정리 때문에 닫혔는지를 보려면 다시 실행하는 문장이 서버로
#   가지 않아야 한다 → 클라이언트에서 끝나는 `DEFINE` 한 줄만 다시 실행한다.
#   pctl  = 대조군: DEFINE · D(D = 첫 결과 = 부모 탭 = 걷히지 않는다) 전체 실행 → DEFINE만 다시 실행 → D 커서가 남아 있어야.
#   prune = DEFINE · S · D(D = 딸린 탭) 전체 실행 → DEFINE만 다시 실행 → 이번 실행에서 쓰이지 않은 딸린 탭이 걷히고 D 커서가 닫혀야.
#   ※ 상한 정리(`child_result_tab` · `grid.result_tabs_max`)는 실서버 커서 수로 가를 수 없다 — 탭이 걷히려면 뒤 문장이 새 결과 탭을
#     만들어야 하는데, 그 문장의 실행이 먼저 커서를 닫는다(위 실측). 그 경로는 단위 시험 · 코드 판독으로만 본다.
count_d() {   # <산출 파일> — 표식 끝 글자 D 문장의 OPEN 커서 수 한 줄(접속 안내 줄은 .err로)
  printf "SELECT COUNT(*) n FROM v\$open_cursor WHERE sql_text LIKE '%%%s'||'%sD%%' AND cursor_type = 'OPEN' AND sid <> SYS_CONTEXT('USERENV','SID');\n" "$HALF1" "$HALF2" \
    | "$V1_NSQL" run -c "$PROF" --no-prompt -f tsv - 2> "$1.err" | awk '/^[0-9]+$/ {print; f=1} END{if(!f) print "x"}' > "$1"
}
S="SELECT /* ${TAG}S */ 1 FROM dual;"; D="SELECT /* ${TAG}D */ * FROM all_objects;"
printf 'DEFINE NSQLV = 1\n%s\n' "$D" > "$V1_OUT/q-vd.sql"
printf 'DEFINE NSQLV = 1\n%s\n%s\n' "$S" "$D" > "$V1_OUT/q-vsd.sql"
run_multi() {   # <태그> <문서> — 전체 실행 → 첫 줄(DEFINE)만 다시 실행
  local tag=$1 doc=$2 c=""
  rm -f "$V1_OUT/$tag".m1 "$V1_OUT/$tag".m2
  c="@connected:open:$W/$doc,@connected:@after:1500:run.all,@connected:@after:12000:result.dump:$W/$tag.a.res,@connected:@after:12200:fs.write:$W/$tag.m1|1"
  c="$c,@connected:@after:16000:editor.caret:0,@connected:@after:16300:run.statement"
  c="$c,@connected:@after:24000:result.dump:$W/$tag.b.res,@connected:@after:24200:fs.write:$W/$tag.m2|1,@connected:@after:32000:file.exit"
  v1_gui "$tag" "$c" 55 "$PROF" &
  local gp=$!
  if wait_file "$V1_OUT/$tag.m1"; then count_d "$V1_OUT/$tag.before.txt"; else echo x > "$V1_OUT/$tag.before.txt"; fi
  if wait_file "$V1_OUT/$tag.m2"; then sleep 1; count_d "$V1_OUT/$tag.after.txt"; else echo x > "$V1_OUT/$tag.after.txt"; fi
  wait "$gp"
  echo "INFO $V1_NAME $tag 결과 탭 전=$(grep -c '|false$' "$V1_OUT/$tag.a.res" 2>/dev/null) 후=$(grep -c '|false$' "$V1_OUT/$tag.b.res" 2>/dev/null) · D 커서 OPEN 전=$(cat "$V1_OUT/$tag.before.txt") 후=$(cat "$V1_OUT/$tag.after.txt")"
}
run_multi pctl q-vd.sql
run_multi prune q-vsd.sql
expect_eq "pctl-d-open-before" "$(cat "$V1_OUT/pctl.before.txt")" 1
expect_eq "pctl-d-still-open" "$(cat "$V1_OUT/pctl.after.txt")" 1
expect_eq "prune-tabs-before" "$(grep -c '|false$' "$V1_OUT/prune.a.res" 2>/dev/null)" 2
expect_eq "prune-d-open-before" "$(cat "$V1_OUT/prune.before.txt")" 1
expect_eq "prune-tab-gone" "$(grep -c '|false$' "$V1_OUT/prune.b.res" 2>/dev/null)" 1
expect_eq "prune-d-closed" "$(cat "$V1_OUT/prune.after.txt")" 0
v1_done
