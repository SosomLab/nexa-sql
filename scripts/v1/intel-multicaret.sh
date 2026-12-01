#!/usr/bin/env bash
# V1 intel-multicaret — 다중 캐럿에서 자동완성 확정 = 모든 캐럿에 들어간다(사용자 12-01 · 종전 = 주 캐럿 한 줄만 · 다중 캐럿 풀림).
#   헤드리스 · 격리 홈 · 접속 없음 · 입력 주입 0 · 임시 파일만.
#   본문 4줄: 1줄 = 문서 낱말 원천(`ZSNOPNM`) · 2~4줄 `AND A.Z = n`의 `Z` 뒤에 캐럿 셋(15 · 27 · 39 · 마지막 = 주 캐럿)
#   m1 후보 목록이 뜬다(`intel.probe` → `intel.dump`)          m2~m4 후보 0번 확정(`intel.pick:0`) 뒤 세 줄 모두 그 글로 바뀐다
#   m5 캐럿 하나일 때는 종전대로 그 줄만
. "$(dirname "$0")/../lib/v1.sh"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1mc-XXXX"); W=$(v1_m "$WK"); O=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/mc-*.txt
printf 'ZSNOPNM\nAND A.Z = 1\nAND A.Z = 2\nAND A.Z = 3\n' > "$WK/q.sql"
v1_home en
v1_gui mc "open:$W/q.sql,@after:1500:editor.regions:15;27;39,@after:2000:intel.probe,@after:3000:intel.dump:$O/mc-c.txt,@after:3300:intel.pick:0,@after:4000:editor.dump:$O/mc-1.txt,@after:4500:file.exit" 15
C=$(head -1 "$V1_OUT/mc-c.txt" 2>/dev/null | cut -d'|' -f2)
if [ -n "$C" ] && [ "$C" != "Z" ]; then v1_pass "m1-candidates($C)"; else v1_failmsg "m1-candidates" "후보 없음 · $(head -c 120 "$V1_OUT/mc-c.txt" 2>/dev/null)"; fi
for n in 1 2 3; do expect "m$((n+1))-line$n-replaced" "$V1_OUT/mc-1.txt" "AND A.$C = $n"; done
rm -rf "$V1_HOME"; V1_HOME=""
v1_home en
v1_gui mc2 "open:$W/q.sql,@after:1500:editor.caret:39,@after:2000:intel.probe,@after:3300:intel.pick:0,@after:4000:editor.dump:$O/mc-2.txt,@after:4500:file.exit" 15
expect "m5-single-caret-line3" "$V1_OUT/mc-2.txt" "AND A.$C = 3"
expect "m5-single-caret-line1-untouched" "$V1_OUT/mc-2.txt" "AND A.Z = 1"
for t in mc mc2; do expect_not "$t-no-panic" "$V1_OUT/$t.stderr" "panicked"; done
rm -rf "$WK"
v1_done
