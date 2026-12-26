#!/usr/bin/env bash
# V1 cli-precheck — CLI 접속 전 빠른 판정(T-345 · docs/26 §8) + SSH 터널 접속은 원래 호스트를 찌르지 않기: 격리 홈 · 로컬(127.0.0.1)만.
#   a. 닫힌 로컬 포트 = `run` · `conn test` · 스크립트 CONNECT가 "Server unreachable"로 곧 실패 · 비밀번호가 없어도 묻기 전에 실패
#   b. 같은 대상에 `?ssh=` = 선검사 없이 터널 단계까지 간다(ssh.command = 없는 실행 파일 → 프로세스 · 네트워크 0) · CLI와 GUI 둘 다
#   c. SQLite 파일 = 그대로 동작
#   d. 상한 `probe.timeout_ms` = 300으로 줄이면 판정 시간도 줄어든다. 닫힌 포트를 OS가 바로 거절하면(맥 · Linux) 상한을 볼 수 없어 SKIP
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_set "ssh.command=nsql-no-such-ssh" "ssh.connect_timeout_secs=2" "driver.auto_install=off"
D="postgres://u:p@127.0.0.1:1/d"; O=$(v1_m "$V1_OUT"); H=$(v1_m "$V1_HOME")
printf 'SELECT 41+1 AS n;\n' > "$V1_HOME/q.sql"
rm -f "$V1_OUT"/pc*.txt "$V1_OUT"/pc*.rc "$V1_OUT"/pc*.ms
run() { # <태그> <nsql 인자…> — 출력 · 종료 코드 · 걸린 ms
  local tag=$1 t0; shift; t0=$(date +%s%N)
  timeout -s KILL 30 "$V1_NSQL" "$@" </dev/null > "$V1_OUT/$tag.txt" 2>&1; echo $? > "$V1_OUT/$tag.rc"
  echo $(( ($(date +%s%N) - t0) / 1000000 )) > "$V1_OUT/$tag.ms"
}
fails() { if [ "$(cat "$V1_OUT/$2.rc")" != 0 ]; then v1_pass "$1"; else v1_failmsg "$1" "종료 0"; fi; }
within() { local ms; ms=$(cat "$V1_OUT/$2.ms"); if [ "$ms" -le "$3" ]; then v1_pass "$1"; else v1_failmsg "$1" "${ms} ms > $3"; fi; }
U="Server unreachable: 127.0.0.1:1"

# ── a. 닫힌 포트 ───────────────────────────────────────────────────────────────
run pc-run run -c "$D" "$H/q.sql"; fails a-run-rc pc-run; expect a-run-msg "$V1_OUT/pc-run.txt" "$U"; within a-run-5s pc-run 5000
v1_cli conn add PcShut "$D" --no-prompt > "$V1_OUT/pc-add0.txt"
run pc-test conn test PcShut; fails a-test-rc pc-test; expect a-test-msg "$V1_OUT/pc-test.txt" "$U"; within a-test-5s pc-test 5000
run pc-nopw run -c "postgres://u@127.0.0.1:1/d" "$H/q.sql"
expect a-nopw-msg "$V1_OUT/pc-nopw.txt" "$U"; expect_not a-nopw-no-password "$V1_OUT/pc-nopw.txt" "assword"
printf 'CONNECT %s\nSELECT 1;\n' "$D" > "$V1_HOME/c.sql"
run pc-script run -c "sqlite:$H/t.sqlite" "$H/c.sql"; expect a-script-msg "$V1_OUT/pc-script.txt" "$U"

# ── b. SSH 터널 접속 ─────────────────────────────────────────────────────────────
S="$D?ssh=me@127.0.0.1"
run pc-ssh run -c "$S" "$H/q.sql"; fails b-cli-rc pc-ssh
expect_not b-cli-no-precheck "$V1_OUT/pc-ssh.txt" "Server unreachable"; expect b-cli-reaches-tunnel "$V1_OUT/pc-ssh.txt" "nsql-no-such-ssh"
v1_cli conn add PcTun "$S" --no-prompt > "$V1_OUT/pc-add.txt"
v1_gui pc-gui "@after:6000:log.dump:$O/pc-guilog.txt,@after:7000:file.exit" 25 PcTun
expect_not b-gui-no-precheck "$V1_OUT/pc-guilog.txt" "Server unreachable"; expect b-gui-reaches-tunnel "$V1_OUT/pc-guilog.txt" "nsql-no-such-ssh"

# ── c. 파일 방언 ────────────────────────────────────────────────────────────────
run pc-lite run -c "sqlite:$H/t.sqlite" "$H/q.sql"; expect_eq c-sqlite-rc "$(cat "$V1_OUT/pc-lite.rc")" 0; expect c-sqlite-val "$V1_OUT/pc-lite.txt" "42"

# ── d. 상한 ───────────────────────────────────────────────────────────────────
ms_of() { sed -n 's/.*fast check, \([0-9]*\) ms.*/\1/p' "$V1_OUT/$1.txt" | head -1; }
M2=$(ms_of pc-run)   # 앱이 잰 판정 시간(기본 상한 2000) — 위의 5초는 프로세스 기동까지 넣은 넉넉한 값
if [ "${M2:-9999}" -le 2600 ]; then v1_pass d-default-cap; else v1_failmsg d-default-cap "${M2:-?} ms > 2600"; fi
v1_set "probe.timeout_ms=300"; run pc-300 run -c "$D" "$H/q.sql"; M3=$(ms_of pc-300)
if [ "${M2:-0}" -lt 600 ]; then echo "SKIP $V1_NAME d-cap OS가 바로 거절(${M2:-?} ms) = 상한을 볼 수 없음"
elif [ "${M3:-9999}" -ge 250 ] && [ "$M3" -le 600 ]; then v1_pass d-cap; else v1_failmsg d-cap "상한 300인데 ${M3:-?} ms(기본 상한 때 $M2)"; fi
echo "INFO $V1_NAME run $(cat "$V1_OUT/pc-run.ms") ms · test $(cat "$V1_OUT/pc-test.ms") ms · ssh $(cat "$V1_OUT/pc-ssh.ms") ms · 상한 300 → ${M3:-?} ms(기본 → ${M2:-?} ms)"
v1_done
