#!/usr/bin/env bash
# V1 popup-stale — 팝업이 떠 있는 동안 본문·탭이 바뀌어도 묵은 자리에 쓰지 않는다(T-579). 헤드리스 · 격리 홈 · 접속 없음 · 입력 주입 0.
#   u 자동완성 팝업을 연 뒤 되돌리기 = 팝업이 닫히고(후보 0) · 그 뒤 확정해도 본문이 그대로
#   p 팝업을 연 뒤 붙여넣기 = 팝업이 닫힌다(클립보드는 읽기만 · 그 내용이 파일에 남지 않게 붙여넣은 뒤의 본문은 덤프하지 않고 바로 되돌린다)
#   l 팝업을 연 뒤 줄 연산(줄 뒤집기 · AI 편집과 같은 파일의 `editor_lines_op`) = 줄이 바뀌고 팝업이 닫힌다
#   잘라내기 = 클립보드를 덮어쓰므로 넣지 않는다 · AI 코드 블록 [교체] = 몰 기동 명령이 없다(둘 다 이 시나리오 밖)
#   g 탭 A에서 Goto Symbol 목록 → 탭 B로 전환 → 고르기 = 탭 A로 돌아가 그 심볼 줄 · 탭 B의 캐럿은 그대로
#   임시 폴더 = OS 임시 `nsql-v1ps-*`(끝나면 삭제).
. "$(dirname "$0")/../lib/v1.sh"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1ps-XXXX"); W=$(v1_m "$WK"); O=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/ps-*.txt
printf 'ZSNOPNM\nAND A.' > "$WK/q.sql"; printf 'Z' > "$WK/z.txt"
printf -- '-- a1\n-- a2\n-- a3\n-- a4\nCREATE OR REPLACE PROCEDURE proc_alpha IS\nBEGIN\n  NULL;\nEND proc_alpha;\n/\n' > "$WK/a.sql"
printf -- '-- b1 가나다라마바사아자차카타파하\n-- b2 가나다라마바사아자차카타파하\nSELECT 1 FROM dual;\n' > "$WK/b.sql"
v1_home en
v1_set "project.autosave=off"
v1_gui psu "open:$W/q.sql,@after:1500:editor.caret:end,@after:1700:editor.paste:$W/z.txt,@after:2000:editor.dump:$O/ps-u0.txt,@after:2200:intel.probe,@after:3200:intel.dump:$O/ps-u1.txt,@after:3400:edit.undo,@after:3700:intel.dump:$O/ps-u2.txt,@after:3900:intel.pick:0,@after:4200:editor.dump:$O/ps-u3.txt,@after:4600:file.exit" 15
expect "u0-pasted" "$V1_OUT/ps-u0.txt" "AND A.Z"
expect "u1-popup-open" "$V1_OUT/ps-u1.txt" "ZSNOPNM"
if [ -f "$V1_OUT/ps-u2.txt" ] && [ ! -s "$V1_OUT/ps-u2.txt" ]; then v1_pass "u2-popup-closed"; else v1_failmsg "u2-popup-closed" "후보가 남음 · $(head -c 120 "$V1_OUT/ps-u2.txt" 2>/dev/null)"; fi
expect "u3-undone" "$V1_OUT/ps-u3.txt" "AND A."
expect_not "u3-pick-ignored" "$V1_OUT/ps-u3.txt" "A.Z"
closed() { if [ -f "$2" ] && [ ! -s "$2" ]; then v1_pass "$1"; else v1_failmsg "$1" "후보가 남음 · $(head -c 120 "$2" 2>/dev/null)"; fi; }
rm -rf "$V1_HOME"; V1_HOME=""
v1_home en
v1_set "project.autosave=off"
printf 'ZSNOPNM\nAND A.Z' > "$WK/p.sql"
v1_gui psp "open:$W/p.sql,@after:1500:editor.caret:end,@after:2000:intel.probe,@after:3000:intel.dump:$O/ps-p1.txt,@after:3200:edit.paste,@after:3500:intel.dump:$O/ps-p2.txt,@after:3700:edit.undo,@after:4200:file.exit" 15
expect "p1-popup-open" "$V1_OUT/ps-p1.txt" "ZSNOPNM"
closed "p2-paste-closes-popup" "$V1_OUT/ps-p2.txt"
rm -rf "$V1_HOME"; V1_HOME=""
v1_home en
v1_set "project.autosave=off"
v1_gui psl "open:$W/p.sql,@after:1500:editor.caret:end,@after:2000:intel.probe,@after:3000:intel.dump:$O/ps-l1.txt,@after:3200:edit.permute_reverse,@after:3500:intel.dump:$O/ps-l2.txt,@after:3700:editor.dump:$O/ps-l3.txt,@after:4200:file.exit" 15
expect "l1-popup-open" "$V1_OUT/ps-l1.txt" "ZSNOPNM"
closed "l2-lines-op-closes-popup" "$V1_OUT/ps-l2.txt"
if [ "$(sed -n 2p "$V1_OUT/ps-l3.txt" 2>/dev/null | tr -d '\r')" = "AND A.Z" ]; then v1_pass "l3-lines-reversed"; else v1_failmsg "l3-lines-reversed" "$(head -c 160 "$V1_OUT/ps-l3.txt" 2>/dev/null)"; fi
rm -rf "$V1_HOME"; V1_HOME=""
v1_home en
v1_set "project.autosave=off"
v1_gui psg "open:$W/b.sql,@after:1200:open:$W/a.sql,@after:2200:editor.caret:0,@after:2400:editor.dump:$O/ps-g0.txt,@after:2600:goto.symbol,@after:3000:palette.dump:$O/ps-g1.txt,@after:3200:tab.prev,@after:3500:editor.caret:0,@after:3700:editor.dump:$O/ps-g2.txt,@after:3900:palette.pick:0,@after:4400:editor.dump:$O/ps-g3.txt,@after:4600:tab.prev,@after:4900:editor.dump:$O/ps-g4.txt,@after:5200:file.exit" 15
expect "g0-tab-a" "$V1_OUT/ps-g0.txt" "a.sql|"
expect "g1-symbol-listed" "$V1_OUT/ps-g1.txt" "proc_alpha"
expect "g2-switched-to-b" "$V1_OUT/ps-g2.txt" "b.sql|"
expect "g3-back-to-a" "$V1_OUT/ps-g3.txt" "a.sql|"
expect "g3-caret-on-symbol" "$V1_OUT/ps-g3.txt" "caret=5"
expect "g4-b-caret-kept" "$V1_OUT/ps-g4.txt" "b.sql|File|false|SQL|caret=1:1|"
for t in psu psp psl psg; do expect_not "$t-no-panic" "$V1_OUT/$t.stderr" "panicked"; done
rm -rf "$WK"
v1_done
