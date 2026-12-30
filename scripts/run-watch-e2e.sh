#!/usr/bin/env bash
# run-watch-e2e.sh — 실행 감시 E2E(docs/134 · 사용자 12-18 "프로시저가 끝났는데 실행 토스트가 남는다").
#   시험용 Oracle 컨테이너(로컬 1521 · compose 기본 계정)만 쓴다. 응답 유실 = scripts/lib/blackhole-proxy.py · 앱 = 헤드리스 · 격리 홈.
#   ① 대조: 감시 간격보다 긴 정상 실행은 끊지 않는다 ② 응답 유실(자동 커밋) = 실행을 끝낸다 ③ 다른 세션의 KILL = 실행을 끝낸다
#   ④ 응답 유실(수동 커밋) = 알리기만 하고 접속을 지킨다 ⑤ ② 뒤 다음 실행 = 재접속해 결과가 나온다
#   ⑥ 감시 끔 = 종전 동작(끝없이 실행 중) 재현 ⑦ 전용 세션(편집기 CONNECT)도 ②와 같다 ⑧ 자동 커밋 UPDATE
#   ⑨ 응답이 유실된 블록의 재실행 = 한 번 더 묻는다 ⑩ 토스트 [종료 문장 열기] = 새 탭에 넣기만
# 사용: scripts/run-watch-e2e.sh [-c <컨테이너>] [-e <앱>] [-d thin|oci]
export MSYS2_ENV_CONV_EXCL="${MSYS2_ENV_CONV_EXCL:+$MSYS2_ENV_CONV_EXCL;}NSQL_STARTUP_CMD"   # Git Bash 가 기동 명령 값(`a:b:c`)을 경로 목록으로 보고 `;` 로 바꿔 넘기지 않게(T-596 · 12-30)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; . "$ROOT/scripts/lib/timeout.sh"
C=nexa-sql_devcontainer-oracle-1; EXE="$ROOT/target/debug/nexa-sql"; OUT="$ROOT/target/run-watch"; PORT=1599; DRV=thin
while getopts "c:e:d:" o; do case $o in c) C=$OPTARG;; d) DRV=$OPTARG;; e) EXE=$OPTARG;; *) exit 2;; esac; done
rm -rf "$OUT"; mkdir -p "$OUT"
sys() { docker exec -i "$C" bash -c 'sqlplus -s "sys/$ORACLE_PASSWORD@localhost/FREEPDB1 as sysdba"'; }
echo 'GRANT SELECT ON v_$session TO nexa;' | sys > "$OUT/grant.txt"
python3 "$ROOT/scripts/lib/blackhole-proxy.py" $PORT 1521 LOSTME > "$OUT/proxy.txt" 2>&1 & PX=$!
trap 'kill $PX 2>/dev/null' EXIT
sleep 1; pass=0; fail=0
chk() { if grep -qE -- "$2" "$3" 2>/dev/null; then echo "  PASS  $1"; pass=$((pass+1)); else echo "  FAIL  $1 (기대 $2)"; head -5 "$3" 2>/dev/null | sed 's/^/        /'; fail=$((fail+1)); fi; }
no()  { if grep -qE -- "$2" "$3" 2>/dev/null; then echo "  FAIL  $1 (나오면 안 됨 $2)"; fail=$((fail+1)); else echo "  PASS  $1"; pass=$((pass+1)); fi; }
# app <이름> <autocommit> <초> <기동 명령> <SQL>
app() {
  local H="$OUT/$1"; mkdir -p "$H/home"
  printf 'ui.lang=en\ndemo.prompted=on\nrun.watch_secs=%s\nsession.autocommit=%s\n' "${WATCH:-5}" "$2" > "$H/home/settings.conf"
  printf 'oracle.driver=%s\n' "$DRV" >> "$H/home/settings.conf"
  printf '%s\n' "$5" > "$H/a.sql"; printf 'SELECT 4242 AS BACK FROM dual;\n' > "$H/b.sql"
  NSQL_HOME="$H/home" NSQL_HEADLESS=1 NSQL_NO_ACTIVATE=1 \
  NSQL_STARTUP_CMD="@connected:open:$H/a.sql,@connected:@after:1200:editor.caret:0,@connected:@after:1500:${6:-run.all},$(echo "$4" | sed "s#%#$H#g")" \
    timeout -s KILL "$3" "$EXE" "oracle://nexa:nexa@127.0.0.1:$PORT/FREEPDB1" > "$H/out.txt" 2> "$H/err.txt"
}
app control on 44 '@connected:@after:20000:status.dump:%/mid.txt,@connected:@after:28000:output.dump:%/end.txt' $'BEGIN DBMS_SESSION.SLEEP(22); END;\n/'
chk "① 정상 실행 22초(간격 5초) — 도중엔 실행 중" 'Running' "$OUT/control/mid.txt"
no  "① 끊지 않음" 'session|lost' "$OUT/control/end.txt"
app lost on 54 '@connected:@after:26000:status.dump:%/st.txt,@connected:@after:10000:toast.dump:%/toast10.txt,@connected:@after:12000:toast.dump:%/toast12.txt,@connected:@after:14000:toast.dump:%/toast14.txt,@connected:@after:16000:toast.dump:%/toast16.txt,@connected:@after:18000:toast.dump:%/toast18.txt,@connected:@after:20000:toast.dump:%/toast20.txt,@connected:@after:22000:toast.dump:%/toast22.txt,@connected:@after:24000:toast.dump:%/toast24.txt,@connected:@after:26400:output.dump:%/o1.txt,@connected:@after:27000:open:%/b.sql,@connected:@after:28500:run.all,@connected:@after:36000:output.dump:%/o2.txt' $'BEGIN /*LOSTME*/ DBMS_SESSION.SLEEP(3); END;\n/'
chk "② 응답 유실 = 실행을 끝냄(상태줄)" 'response never arrived' "$OUT/lost/st.txt"
cat "$OUT"/lost/toast*.txt > "$OUT/lost/toasts.txt"; chk "② 토스트" 'response was lost' "$OUT/lost/toasts.txt"
chk "② Output" 'response never arrived' "$OUT/lost/o1.txt"
chk "⑤ 다음 실행 = 재접속 뒤 조회" '1 row' "$OUT/lost/o2.txt"
# ⑨ 응답이 유실된 블록을 다시 실행하면 묻고 같은 실행을 되풀이하면 나간다(D-595) · ⑩ [종료 문장 열기] = 새 탭에 넣기만(D-596)
app again on 60 '@connected:@after:22000:toast.action,@connected:@after:23000:editor.dump:%/kill.sql,@connected:@after:24000:open:%/a.sql,@connected:@after:26000:run.all,@connected:@after:26700:toast.dump:%/ask.txt,@connected:@after:26800:output.dump:%/ask-out.txt,@connected:@after:27500:run.all,@connected:@after:29000:status.dump:%/go.txt' $'BEGIN /*LOSTME*/ DBMS_SESSION.SLEEP(3); END;\n/'
chk "⑨ 같은 블록 재실행 = 먼저 묻는다" 'may already have committed' "$OUT/again/ask.txt"
chk "⑨ 되풀이하면 나간다" 'Running' "$OUT/again/go.txt"
chk "⑩ 종료 문장 = 새 탭" "ALTER SYSTEM KILL SESSION '[0-9]+,[0-9]+,@[0-9]+' IMMEDIATE" "$OUT/again/kill.sql"
( sleep 12; echo "BEGIN FOR r IN (SELECT sid, serial# s FROM v\$session WHERE username='NEXA' AND status='ACTIVE' AND event LIKE 'PL/SQL lock timer%') LOOP EXECUTE IMMEDIATE 'ALTER SYSTEM KILL SESSION '''||r.sid||','||r.s||''''; END LOOP; END;
/" | sys > "$OUT/kill.txt" 2>&1 ) &
app killed on 52 '@connected:@after:34000:status.dump:%/st.txt' $'BEGIN /*LOSTME*/ DBMS_SESSION.SLEEP(300); END;\n/'
chk "③ 다른 세션의 KILL = 실행을 끝냄" 'was killed on the server|no longer exists' "$OUT/killed/st.txt"
app manual off 44 '@connected:@after:26000:status.dump:%/st.txt' $'BEGIN /*LOSTME*/ DBMS_SESSION.SLEEP(3); END;\n/'
chk "④ 수동 커밋 = 알리기만" 'left connected' "$OUT/manual/st.txt"
# ⑧ 자동 커밋에서 UPDATE의 응답이 유실 = 앱이 COMMIT을 못 보냈다 → 값은 그대로 · 안내도 그렇게 말한다(시험 표는 만들고 지운다)
echo 'CREATE TABLE nexa.nsqlt_watch AS SELECT 1 AS v FROM dual;' | sys > "$OUT/mk.txt"
app dml on 44 '@connected:@after:26000:status.dump:%/st.txt' 'UPDATE /*LOSTME*/ nsqlt_watch SET v = 2;'
chk "⑧ 자동 커밋 UPDATE 응답 유실 = 커밋 안 됐을 수 있다고 안내" 'may not have been committed.*SID [0-9]+' "$OUT/dml/st.txt"
printf 'SET HEADING OFF FEEDBACK OFF\nSELECT %s||v FROM nexa.nsqlt_watch;\n' "'v='" | sys > "$OUT/dml/v.txt"
chk "⑧ 서버 값 = 그대로" 'v=1' "$OUT/dml/v.txt"
echo 'DROP TABLE nexa.nsqlt_watch PURGE;' | sys > "$OUT/rm.txt"
WATCH=0 app off on 44 '@connected:@after:26000:status.dump:%/st.txt' $'BEGIN /*LOSTME*/ DBMS_SESSION.SLEEP(3); END;\n/'
chk "⑥ 감시 끔(0) = 수정 전 동작 재현(끝없이 실행 중)" 'Running' "$OUT/off/st.txt"
# 편집기 CONNECT로 붙은 전용 세션(사용자 캡처의 자리) — 첫 실행이 접속을 열고 둘째 실행이 응답을 잃는다.
# (캐럿 문장 실행: 첫 문장 = CONNECT · 둘째 = 응답을 잃을 블록)
app private on 54 '@connected:@after:8000:editor.caret:75,@connected:@after:9000:run.statement,@connected:@after:34000:status.dump:%/st.txt,@connected:@after:34200:output.dump:%/o.txt' "CONNECT nexa/nexa@127.0.0.1:$PORT/FREEPDB1"$'\n\nBEGIN /*LOSTME*/ DBMS_SESSION.SLEEP(3); END;\n/' run.statement
chk "⑦ 전용 세션(편집기 CONNECT)도 끝냄" 'response never arrived' "$OUT/private/st.txt"
echo "PASS $pass · FAIL $fail"; [ "$fail" = 0 ]
