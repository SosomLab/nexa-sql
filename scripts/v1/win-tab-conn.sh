#!/usr/bin/env bash
# V1 win-tab-conn — 접속(로그인) 창 Tab 순환 3단계 1(T-239 · 12-29): 폼 안에서만 돌던 Tab → **창의 바깥 고리**
#   필터 → 상단 버튼(New · Details · Delete · Close 가운데 보이고 활성인 것) → 목록 → (펼친) 폼의 칸들 → 필터. 폼의 칸 순서는 종전 그대로.
#   `win.tab:conn` · `win.key:conn:` = 키 처리와 같은 길(창의 route · OS 입력 아님) · `win.focus:conn` 덤프 대조.
#   판정 = ① 한 바퀴 + 1 = 처음 정지 ② Shift+Tab = 거꾸로 ③ 매번 켜진 링 ≤ 1 ④ 바깥 정지가 화면 순으로 이어지고 폼의 칸은 한 덩어리
#          ⑤ 폼을 접으면 폼의 칸이 고리에서 빠진다(조건부 정지) ⑥ 상단 버튼에서 Enter/Space = 그 버튼(New = 폼 펼침 · Details = 접음)
#          ⑦ 폼 첫 포커스 = 보이는 칸(f6245fad) ⑧ 패닉 0.   헤드리스 · 격리 홈 · SQLite 프로필 · 입력 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/wtc-*.txt
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
OUTER="filter new edit delete close list"
fo() { sed -n 's/^focus=\([^ ]*\) focused=\(.*\)/\1 \2/p' "$V1_OUT/wtc-$1.txt" 2>/dev/null | tr -d '\r'; }
st() { sed -n "s/^state.* $2=\([^ ]*\).*/\1/p" "$V1_OUT/wtc-$1.txt" 2>/dev/null | tr -d '\r'; }
cmd=""; t=0
_a() { t=$((t + ${2:-120})); cmd="$cmd,@after:$t:$1"; }
T() { _a "win.tab:conn"; }; B() { _a "win.tab:conn:back"; }; K() { _a "win.key:conn:$1"; }
D() { _a "win.focus:conn:$W/wtc-$1.txt" 80; }; Z() { t=$((t + $1)); }
fin() { _a "file.exit" 400; _a "toolbar.pick:project.exit_skip" 500; }
go() { v1_gui "wtc-$1" "$cmd" $((t / 1000 + 25)); expect_not "$1-no-panic" "$V1_OUT/wtc-$1.stderr" "panicked"; }
N=26
cycle() { local tag=$1 i x
  D "$tag-f0"
  for i in $(seq 1 $N); do T; D "$tag-f$i"; done
  for i in $(seq 1 $N); do B; D "$tag-b$i"; done
  fin; go "$tag"
  local seqf="" seqb="" bad=0
  for i in $(seq 0 $N); do set -- $(fo "$tag-f$i"); seqf="$seqf ${1:-?}"; [ "${2:-9}" -le 1 ] 2>/dev/null || bad=$((bad + 1)); done
  for i in $(seq 1 $N); do set -- $(fo "$tag-b$i"); seqb="$seqb ${1:-?}"; [ "${2:-9}" -le 1 ] 2>/dev/null || bad=$((bad + 1)); done
  expect_eq "$tag-one-ring-at-most" "$bad" "0"
  set -- $seqf; FIRST=$1; shift; local per=0 n=0; CYC="$FIRST"
  for x in "$@"; do n=$((n + 1)); if [ "$x" = "$FIRST" ]; then per=$n; break; fi; CYC="$CYC $x"; done
  echo "INFO win-tab-conn $tag 한 바퀴($per) = $CYC"
  expect_eq "$tag-cycle-returns-to-first-stop" "$([ "$per" -ge 3 ] && echo yes)" "yes"
  local arr=($CYC) last li=-1; set -- $seqf; eval "last=\${$((N + 1))}"
  for i in "${!arr[@]}"; do [ "${arr[$i]}" = "$last" ] && li=$i; done
  local want=""; for i in $(seq 1 $N); do want="$want ${arr[$(( ((li - i) % per + per) % per ))]}"; done
  expect_eq "$tag-shift-tab-reverse" "$(echo $seqb)" "$(echo $want)"
  # filter 에서 시작하게 돌려 놓고: 바깥 정지(화면 순) 뒤에 폼의 칸이 한 덩어리
  local fi=-1; for i in "${!arr[@]}"; do [ "${arr[$i]}" = "filter" ] && fi=$i; done
  ROT=""; for i in $(seq 0 $((per - 1))); do ROT="$ROT ${arr[$(( (fi + i) % per ))]}"; done; ROT=$(echo $ROT)
  OUT=""; FLD=""; local infld=0 mixed=0
  for x in $ROT; do case " $OUTER " in *" $x "*) OUT="$OUT $x"; [ $infld = 1 ] && mixed=1;; *) FLD="$FLD $x"; infld=1;; esac; done
  OUT=$(echo $OUT); FLD=$(echo $FLD)
  local want_out=""; for x in $OUTER; do case " $OUT " in *" $x "*) want_out="$want_out $x";; esac; done
  expect_eq "$tag-outer-stops-in-screen-order" "$OUT" "$(echo $want_out)"
  expect_eq "$tag-outer-has-filter-new-close-list" "$(for x in filter new close list; do case " $OUT " in *" $x "*) printf 1;; *) printf 0;; esac; done)" "1111"
  expect_eq "$tag-form-fields-are-one-block" "$mixed" "0"
}
# ── 폼을 펼친 상태(저장된 프로필 편집)
cmd="@after:1500:conn.toggle,@after:2500:conn.edit:lite"; t=4000
cycle open; OPEN_FLD=$FLD
expect_eq open-first-focus-visible-field "$FIRST" "database"
expect_eq open-form-fields-in-cycle "$([ $(echo $OPEN_FLD | wc -w) -ge 2 ] && echo yes) $(case " $OPEN_FLD " in *" database "*) echo database;; esac)" "yes database"
expect_eq open-no-hidden-host-port "$(case " $OPEN_FLD " in *" host "*|*" port "*) echo shown;; *) echo hidden;; esac)" "hidden"
# ── 폼을 접은 상태: 폼의 칸은 고리에 없다
cmd="@after:1500:conn.toggle"; t=4000
cycle closed
expect_eq closed-no-form-fields "$FLD" ""
CLOSED=$ROT
# ── 상단 버튼의 Enter/Space
cur=$FIRST
goto() { local arr=($CLOSED) n a=-1 b=-1 i; n=${#arr[@]}; for i in "${!arr[@]}"; do [ "${arr[$i]}" = "$cur" ] && a=$i; [ "${arr[$i]}" = "$1" ] && b=$i; done
  [ $a -ge 0 ] && [ $b -ge 0 ] || { v1_failmsg "goto-$1" "정지 없음($cur → $1)"; return; }
  for i in $(seq 1 $(( (b - a + n) % n ))); do T; done; cur=$1; }
cmd="@after:1500:conn.toggle"; t=4000
D k-0; goto new; D k-1; K enter; Z 400; D k-2
fin; go keys
expect_eq key-tab-reaches-new-button "$(fo k-1) $(st k-1 detail)" "new 1 false"
expect_eq key-enter-on-new-opens-form "$(st k-2 detail)" "true"
expect_eq key-after-new-one-ring "$(set -- $(fo k-2); echo ${2:-9})" "1"
cmd="@after:1500:conn.toggle"; t=4000; cur=$FIRST
goto new; K space; Z 400; D s-1
fin; go space
expect_eq key-space-on-new-opens-form "$(st s-1 detail)" "true"
v1_done
