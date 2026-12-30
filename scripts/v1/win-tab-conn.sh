#!/usr/bin/env bash
# V1 win-tab-conn — 접속(로그인) 창 Tab 순환 3단계 1(T-239 · 12-29): 폼 안에서만 돌던 Tab → **창의 바깥 고리**
#   필터 → 상단 버튼(New · Details · Delete · Close 가운데 보이고 활성인 것) → 목록 → (펼친) 폼의 칸들 → 필터. 폼의 칸 순서는 종전 그대로.
#   `win.tab:conn` · `win.key:conn:` = 키 처리와 같은 길(창의 route · OS 입력 아님) · `win.focus:conn` 덤프 대조.
#   판정 = ① 한 바퀴 + 1 = 처음 정지 ② Shift+Tab = 거꾸로 ③ 매번 켜진 링 ≤ 1 ④ 바깥 정지가 화면 순으로 이어지고 폼의 칸은 한 덩어리
#          ⑤ 폼을 접으면 폼의 칸이 고리에서 빠진다(조건부 정지) ⑥ 상단 버튼에서 Enter/Space = 그 버튼(New = 폼 펼침 · Details = 접음)
#          ⑦ 폼 첫 포커스 = 보이는 칸(f6245fad) ⑧ 패닉 0.   헤드리스 · 격리 홈 · SQLite 프로필 · 입력 주입 0.
#   2단계(12-29): 폼 안의 정지 = 입력 칸(종전 순서 그대로) + 버튼 · 콤보 · 체크(화면 자리 순 · 보이고 활성인 것).
#   판정 = ⑨ 입력 칸끼리의 순서 불변 ⑩ 컨트롤 정지가 고리에 있다 ⑪ 비밀번호 칸 → Tab = 컨트롤 · 가린 칸 안내 대상이 아님
#          ⑫ 컨트롤에서 Space = 체크 토글 · ↓/Enter = 콤보 열기 · Enter = 고르기 · Esc = 목록만 닫음(폼 · 창 그대로)
#          ⑬ 마우스로 컨트롤을 누른 뒤 포커스 = 그 컨트롤(종전 동작 · 링 하나 · 입력 칸 포커스 없음) · 눌러 연 콤보는 닫힌 뒤에도 그 콤보
#          ⑭ 체크를 누른 뒤 Enter = 그 체크(접속 아님) ⑮ 버튼을 누른 직후의 Enter 는 연타 차단이 버리고(키 경로) 차단 시간 뒤의 Enter = 한 번 더.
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
cycle open; OPEN_FLD=$FLD; OPEN_ROT=$ROT
FIELDS_ONLY=""; CTLS_ONLY=""
for x in $OPEN_FLD; do case " quick name host port ssh sshkey database schema user password " in *" $x "*) FIELDS_ONLY="$FIELDS_ONLY $x";; *) CTLS_ONLY="$CTLS_ONLY $x";; esac; done
#   입력 칸끼리는 종전 순서(1단계 관찰: database user password … quick name) = quick 부터 읽으면 아래 차례.
rotq=""; seenq=0; for x in $FIELDS_ONLY $FIELDS_ONLY; do [ "$x" = quick ] && seenq=$((seenq + 1)); [ $seenq = 1 ] && rotq="$rotq $x"; done
expect_eq open-field-order-unchanged "$(echo $rotq)" "quick name database user password"
expect_eq open-control-stops-in-cycle "$(for x in quickbtn dialect env vars test connect save; do case " $CTLS_ONLY " in *" $x "*) printf 1;; *) printf 0;; esac; done)" "1111111"
expect_eq open-hidden-controls-skipped "$(case " $CTLS_ONLY " in *" sshbtn "*|*" role "*) echo shown;; *) echo skipped;; esac)" "skipped"
#   비밀번호 칸 → Tab: 다음 정지는 컨트롤이고 가린 칸(입력 언어 안내 대상)이 아니다
pw=-1; for i in $(seq 0 $((N - 1))); do [ "$(fo open-f$i)" = "password 1" ] && pw=$i && break; done
nx=$(set -- $(fo open-f$((pw + 1))); echo ${1:-?})
expect_eq open-after-password-is-a-control "$([ $pw -ge 0 ] && case " $CTLS_ONLY " in *" $nx "*) echo ctl;; *) echo "$nx";; esac)" "ctl"
expect_eq open-hidden-box-follows-password "$(st open-f$pw hidden)→$(st open-f$((pw + 1)) hidden)" "true→false"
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
# ── 2단계: 폼 컨트롤의 키 · 마우스 뒤
cur=database
goto() { local arr=($OPEN_ROT) n a=-1 b=-1 i; n=${#arr[@]}; for i in "${!arr[@]}"; do [ "${arr[$i]}" = "$cur" ] && a=$i; [ "${arr[$i]}" = "$1" ] && b=$i; done
  [ $a -ge 0 ] && [ $b -ge 0 ] || { v1_failmsg "goto2-$1" "정지 없음($cur → $1)"; return; }
  for i in $(seq 1 $(( (b - a + n) % n ))); do T; done; cur=$1; }
CL() { _a "win.click:conn:$1" 200; }
cmd="@after:1500:conn.toggle,@after:2500:conn.edit:lite"; t=4000
D p-0
goto savepw; D p-c0; K space; D p-c1
goto env; D p-e0; K down; D p-e1; K down; K enter; D p-e2; K enter; D p-e3; K esc; D p-e4
CL user; cur=user; D m-1
CL savepw; D m-2; K enter; D m-2e
CL env; D m-3; CL env; D m-4
cur=env; goto connect; CL database; cur=database; D m-5
CL save; D m-6; K enter; D m-7; Z 600; K enter; D m-8
fin; go form
expect_eq form-check-is-a-stop "$(fo p-c0)" "savepw 1"
expect_eq form-space-toggles-check "$([ "$(st p-c0 savepw)" != "$(st p-c1 savepw)" ] && echo flip) $(fo p-c1)" "flip savepw 1"
expect_eq form-combo-down-opens "$(st p-e1 open) $(fo p-e1)" "env env 1"
expect_eq form-combo-enter-picks "$(st p-e2 open) $([ "$(st p-e0 env)" != "$(st p-e2 env)" ] && echo changed) $(fo p-e2)" "none changed env 1"
expect_eq form-combo-enter-opens-esc-closes-list-only "$(st p-e3 open)→$(st p-e4 open) $(st p-e4 detail) $(fo p-e4)" "env→none true env 1"
expect_eq form-mouse-click-input "$(fo m-1)" "user 1"
expect_eq form-mouse-check-keeps-focus "$([ "$(st m-1 savepw)" != "$(st m-2 savepw)" ] && echo flip) $(fo m-2)" "flip savepw 1"
expect_eq form-mouse-check-then-enter-toggles-not-connect "$([ "$(st m-2 savepw)" != "$(st m-2e savepw)" ] && echo flip) $(st m-2e acts) $(st m-2e detail) $(fo m-2e)" "flip 0 true savepw 1"
expect_eq form-mouse-open-combo-one-ring "$(st m-3 open) $(fo m-3)" "env env 1"
expect_eq form-mouse-closed-combo-keeps-focus "$(st m-4 open) $(fo m-4)" "none env 1"
expect_eq form-mouse-input-after-keyboard-button "$(fo m-5)" "database 1"
expect_eq form-mouse-button-keeps-focus "$(st m-6 acts) $(fo m-6)" "1 save 1"
expect_eq form-button-enter-inside-click-guard-dropped "$(st m-7 acts)" "1"
expect_eq form-button-enter-after-guard-fires-again "$(st m-8 acts) $(fo m-8)" "2 save 1"
# ── 폼의 Test · Connect · 변수 버튼에서 Enter(T-239 · 12-31 · 창이 돌려준 동작을 호스트의 같은 길로 실행)
echo "INFO win-tab-conn 폼 펼친 고리 = $OPEN_ROT"
ebtn() { # <정지 이름> — 그 버튼으로 가서 Enter 한 번 → 동작 수 · 상태줄 · 창 수
  case " $OPEN_ROT " in *" $1 "*) ;; *) echo "INFO win-tab-conn 폼 고리에 '$1' 정지 없음"; return;; esac
  cur=database; cmd="@after:1500:conn.toggle,@after:2500:conn.edit:lite"; t=4000
  goto "$1"; D "e-$1-0"; _a "windows.dump:$W/wtc-e-$1-w0.txt" 80; K enter; Z 1500; D "e-$1-1"; _a "status.dump:$W/wtc-e-$1-st.txt" 80; _a "windows.dump:$W/wtc-e-$1-w1.txt" 80
  fin; go "enter-$1"
  expect_eq "enter-$1-button-has-the-ring" "$(fo "e-$1-0")" "$1 1"
  local w0 w1; w0=$(sed -n 's/^wins=//p' "$V1_OUT/wtc-e-$1-w0.txt" 2>/dev/null | tr -d '\r'); w1=$(sed -n 's/^wins=//p' "$V1_OUT/wtc-e-$1-w1.txt" 2>/dev/null | tr -d '\r')
  case "$1" in
    test) expect "enter-test-runs-the-test" "$V1_OUT/wtc-e-test-st.txt" "Test OK" ;;
    connect) expect "enter-connect-connects" "$V1_OUT/wtc-e-connect-st.txt" "Connected"; expect_eq "enter-connect-closes-the-window" "$w1" "$((w0 - 1))" ;;
    vars) expect_eq "enter-vars-opens-the-variables-window" "$w1" "$((w0 + 1))" ;;
  esac
  echo "INFO win-tab-conn $1 Enter 뒤 상태줄 = $(head -1 "$V1_OUT/wtc-e-$1-st.txt" 2>/dev/null | tr -d '\r' | cut -c1-110) · 창 전/후 = $(sed -n 's/^wins=//p' "$V1_OUT/wtc-e-$1-w0.txt" 2>/dev/null | tr -d '\r')/$(sed -n 's/^wins=//p' "$V1_OUT/wtc-e-$1-w1.txt" 2>/dev/null | tr -d '\r') · 포커스 = $(fo "e-$1-1")"
}
ebtn test; ebtn connect; ebtn vars
v1_done
