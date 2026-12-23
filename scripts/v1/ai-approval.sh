#!/usr/bin/env bash
# V1 ai-approval — AI 승인 수준 `ai.approval`(T-580 · D-602 · 사용자 12-24 "데이터 변경/삭제만 묻기 · 더 자주 묻는 설정도").
#   헤드리스 · 격리 홈 · SQLite 프로필(서버 없음) · 입력 주입 0. 도구는 기동 명령 `ai.gate:<이름>|<k=v>|<파일>`(승인 관문을 거친다).
#   카드가 뜨면 답 파일이 생기지 않고 `ai.dump`의 `approval=true` · 카드 없이 실행되면 답 파일 `ok=…`.
#   A 기본(changes):
#     a1 조회                → 카드 없음 · ok=true
#     a2 앱 쓰기(편집기 글)   → 카드 없음 · ok=true
#     a3 CREATE TABLE        → 카드(approval=true · 답 없음) → 거부 → ok=false
#   B all:
#     b1 조회                → 행 데이터 동의 카드 → 허용 → ok=true
#   C app:
#     c1 조회                → 카드 없음 · ok=true
#     c2 앱 쓰기             → 카드
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/ap-*.txt
printf 'select 1;\n' > "$V1_OUT/ap-q.sql"
C="@connected:"
Q="run_query|sql=select 42 as n;purpose=probe"   # 데이터 사전 조회(sqlite_master)는 ai.meta_auto로 all에서도 동의가 없다 → 일반 조회문
E="set_editor_text|text=select 2"
run() { # <태그> <명령…>
  v1_gui "$1" "${C}open:$W/ap-q.sql,$2,${C}@after:14000:file.exit,${C}@after:14500:toolbar.pick:project.exit_skip" 30 lite
}
newhome() { v1_home en; v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null; [ -n "${1:-}" ] && v1_set "$1"; }

newhome
run apA "${C}@after:1500:ai.gate:$Q|$W/ap-a1.txt,${C}@after:4000:ai.dump:$W/ap-a1d.txt,${C}@after:4500:ai.gate:$E|$W/ap-a2.txt,${C}@after:6000:ai.dump:$W/ap-a2d.txt,${C}@after:6500:ai.gate:run_query|sql=create table ap_t(a integer);purpose=make|$W/ap-a3.txt,${C}@after:8500:ai.dump:$W/ap-a3d.txt,${C}@after:9000:ai.approve:no,${C}@after:11000:ai.dump:$W/ap-a3e.txt"
expect "a1-read-runs-without-card" "$V1_OUT/ap-a1.txt" "ok=true"
expect "a1-no-approval-pending" "$V1_OUT/ap-a1d.txt" "approval=false"
expect "a2-app-write-runs-without-card" "$V1_OUT/ap-a2.txt" "ok=true"
expect "a2-no-approval-pending" "$V1_OUT/ap-a2d.txt" "approval=false"
expect "a3-db-write-asks" "$V1_OUT/ap-a3d.txt" "approval=true"
expect "a3-denied-not-run" "$V1_OUT/ap-a3.txt" "ok=false"
expect "a3-card-cleared" "$V1_OUT/ap-a3e.txt" "approval=false"

newhome "ai.approval=all"
run apB "${C}@after:1500:ai.gate:$Q|$W/ap-b1.txt,${C}@after:4000:ai.dump:$W/ap-b1d.txt,${C}@after:4500:ai.approve:yes,${C}@after:9000:ai.dump:$W/ap-b1e.txt"
expect "b1-all-asks-row-consent" "$V1_OUT/ap-b1d.txt" "approval=true"
expect "b1-runs-after-allow" "$V1_OUT/ap-b1.txt" "ok=true"

newhome "ai.approval=app"
run apC "${C}@after:1500:ai.gate:$Q|$W/ap-c1.txt,${C}@after:4000:ai.dump:$W/ap-c1d.txt,${C}@after:4500:ai.gate:$E|$W/ap-c2.txt,${C}@after:6500:ai.dump:$W/ap-c2d.txt,${C}@after:7000:ai.approve:no"
expect "c1-app-level-read-no-card" "$V1_OUT/ap-c1.txt" "ok=true"
expect "c1-no-approval-pending" "$V1_OUT/ap-c1d.txt" "approval=false"
expect "c2-app-write-asks" "$V1_OUT/ap-c2d.txt" "approval=true"
for t in apA apB apC; do expect_not "$t-no-panic" "$V1_OUT/$t.stderr" "panicked"; done
v1_done
