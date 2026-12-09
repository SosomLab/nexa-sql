#!/usr/bin/env bash
# V1 invisible-codes — 편집기가 보이지 않는 글자(U+00A0 등)를 `<0xa0>` 꼴 코드로 그린다(설정 `editor.invisible_codes` · 기본 켬 · 12-02).
#   표시는 코드 글 6글자 폭 · 동작은 한 글자(캐럿 한 칸 = 글자 인덱스 1). 끄면 글꼴이 그리는 대로(빈칸 한 칸 = 메모장처럼).
#   헤드리스 · 격리 홈 · 접속 없음 · 입력 주입 0. 판정 = 캐럿 x(`editor.caret_x:`) 차이.
#   본문: 1줄 `ABCDEFGH` · 2줄 = U+00A0 둘 + `AND X`. 글자 인덱스 0·6 = 1줄의 6글자 폭(w6) · 9·10·11 = 2줄 시작 · 첫째 뒤 · 둘째 뒤.
#   i1 켬: 0xA0 하나의 폭 = w6(고정폭 글꼴)        i2 켬: 둘째도 같은 폭(글자마다 따로)   i3 켬: 캐럿 위치는 2줄 2열·3열(한 글자씩)
#   i4 끔: 0xA0 하나의 폭 < w6의 절반(빈칸 한 칸)   i5 끔 → 켬은 설정만으로 갈린다(같은 파일)
. "$(dirname "$0")/../lib/v1.sh"
WK=$(mktemp -d "${TEMP:-/tmp}/nsql-v1ic-XXXX"); W=$(v1_m "$WK"); O=$(v1_m "$V1_OUT")
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/ic-*.txt
printf 'ABCDEFGH\n\302\240\302\240AND X\n' > "$WK/q.sql"
xof() { sed -n 's/^x=\(-\{0,1\}[0-9]*\)$/\1/p' "$1" 2>/dev/null | head -n 1; }
run() { # $1 = 접두(on|off)
  v1_gui "ic-$1" "open:$W/q.sql,@after:1500:editor.caret:0,@after:1900:editor.caret_x:$O/ic-$1-0.txt,@after:2100:editor.caret:6,@after:2500:editor.caret_x:$O/ic-$1-6.txt,@after:2700:editor.caret:9,@after:3100:editor.caret_x:$O/ic-$1-9.txt,@after:3300:editor.caret:10,@after:3700:editor.caret_x:$O/ic-$1-10.txt,@after:3800:editor.dump:$O/ic-$1-d10.txt,@after:3900:editor.caret:11,@after:4300:editor.caret_x:$O/ic-$1-11.txt,@after:4400:editor.dump:$O/ic-$1-d11.txt,@after:4600:capture:$O/ic-$1.png,@after:5200:file.exit" 15
}
v1_home en
run on
A0=$(xof "$V1_OUT/ic-on-0.txt"); A6=$(xof "$V1_OUT/ic-on-6.txt"); A9=$(xof "$V1_OUT/ic-on-9.txt"); A10=$(xof "$V1_OUT/ic-on-10.txt"); A11=$(xof "$V1_OUT/ic-on-11.txt")
W6=$(( ${A6:-0} - ${A0:-0} ))
if [ "$W6" -gt 0 ]; then v1_pass "i0-six-char-width($W6)"; else v1_failmsg "i0-six-char-width" "x0=$A0 x6=$A6"; fi
expect_near "i1-on-first-nbsp-is-six-wide" "$(( ${A10:-0} - ${A9:-0} ))" "$W6"
expect_near "i2-on-second-nbsp-is-six-wide" "$(( ${A11:-0} - ${A10:-0} ))" "$W6"
expect "i3-on-caret-col2-after-one-char" "$V1_OUT/ic-on-d10.txt" "|caret=2:2|"
expect "i3-on-caret-col3-after-two-chars" "$V1_OUT/ic-on-d11.txt" "|caret=2:3|"
rm -rf "$V1_HOME"; V1_HOME=""
v1_home en
v1_set "editor.invisible_codes=off"
run off
B0=$(xof "$V1_OUT/ic-off-0.txt"); B6=$(xof "$V1_OUT/ic-off-6.txt"); B9=$(xof "$V1_OUT/ic-off-9.txt"); B10=$(xof "$V1_OUT/ic-off-10.txt")
V6=$(( ${B6:-0} - ${B0:-0} )); N1=$(( ${B10:-0} - ${B9:-0} ))
if [ "$V6" -gt 0 ] && [ "$N1" -ge 0 ] && [ $((N1 * 2)) -lt "$V6" ]; then v1_pass "i4-off-nbsp-is-one-blank($N1<$V6/2)"; else v1_failmsg "i4-off-nbsp-is-one-blank" "nbsp=$N1 six=$V6"; fi
expect_near "i5-same-plain-width-both-ways" "$V6" "$W6"
expect "i5-off-caret-still-one-char" "$V1_OUT/ic-off-d10.txt" "|caret=2:2|"
for t in ic-on ic-off; do expect_not "$t-no-panic" "$V1_OUT/$t.stderr" "panicked"; done
rm -rf "$WK"
v1_done
