#!/usr/bin/env bash
# V1 win-tab-import — Import 창 Tab 순환 3단계(T-239 · 12-29): 입력 칸 넷 → **화면 자리 순의 모든 정지**(콤보 · 체크 · 라디오 묶음 ·
#   매핑 표 = 정지 하나 · 버튼). `win.tab:` · `win.key:` · `win.click:` = 키 · 마우스 처리와 같은 함수(OS 입력 아님) · `win.focus:` 덤프 대조.
#   판정 = ① 한 바퀴 + 1 = 처음 정지 ② Shift+Tab = 거꾸로 ③ 매번 켜진 정지 ≤ 1 · 줄 콤보 포커스 0 ④ 순서 = 화면 순 표의 부분열
#          ⑤ 옛 순서(null → table → batch → commit · 기존 표 = table 이 콤보)가 부분열로 남음 ⑥ 조건부 정지(ddl ↔ bypos) ⑦ Enter/Space =
#          그 정지의 동작(체크 토글 · 버튼 · 콤보 열기/고르기 · 라디오 ←→ · 매핑 표 ↑↓ · Space = 줄의 포함 체크 · Enter = 줄 콤보) ⑧ Esc = 열린 콤보만 닫음(창은 그대로)
#          ⑨ 마우스 뒤 입력 칸 아닌 정지의 포커스 0(링 ≤ 1) ⑩ 패닉 0.   헤드리스 · 격리 홈 · SQLite 프로필 · 입력 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/wti-*.txt
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE t (a TEXT, b TEXT);\n' | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
printf 'a,b\n1,x\n2,y\n' > "$V1_OUT/wti.csv"
C="@connected:"
CANON="format sheet header delim enc trim null map target table ddl bypos batch commit mode emptynull onerror start cancel close"
fo() { sed -n 's/^focus=\([^ ]*\) focused=\(.*\)/\1 \2/p' "$V1_OUT/wti-$1.txt" 2>/dev/null | tr -d '\r'; }
st() { sed -n "s/^state.* $2=\([^ ]*\).*/\1/p" "$V1_OUT/wti-$1.txt" 2>/dev/null | tr -d '\r'; }
# ── 명령 줄 쌓기: T(Tab) · B(Shift+Tab) · K <키> · CL <정지> · D <이름>(덤프) · Z <ms>(기다림)
cmd=""; t=0
_a() { t=$((t + ${2:-120})); cmd="$cmd,${C}@after:$t:$1"; }
T() { _a "win.tab:import"; }; B() { _a "win.tab:import:back"; }
K() { _a "win.key:import:$1"; }; CL() { _a "win.click:import:$1"; }
D() { _a "win.focus:import:$W/wti-$1.txt" 80; }; Z() { t=$((t + $1)); }
fin() { _a "file.exit" 400; _a "toolbar.pick:project.exit_skip" 500; }
begin() { cmd="${C}@after:1500:import.open:$1;$W/wti.csv"; t=4000; }
go() { v1_gui "wti-$1" "$cmd" $((t / 1000 + 25)) lite; expect_not "$1-no-panic" "$V1_OUT/wti-$1.stderr" "panicked"; }

# ── 한 바퀴(관찰) — 새 표 · 기존 표
cycle() { local tag=$1 open=$2 old=$3 i
  begin "$open"; D "$tag-f0"
  for i in $(seq 1 24); do T; D "$tag-f$i"; done
  for i in $(seq 1 24); do B; D "$tag-b$i"; done
  fin; go "$tag"
  local seqf="" seqb="" bad=0
  for i in $(seq 0 24); do set -- $(fo "$tag-f$i"); seqf="$seqf ${1:-?}"; [ "${2:-9}" -le 1 ] 2>/dev/null || bad=$((bad + 1)); done
  for i in $(seq 1 24); do set -- $(fo "$tag-b$i"); seqb="$seqb ${1:-?}"; [ "${2:-9}" -le 1 ] 2>/dev/null || bad=$((bad + 1)); done
  expect_eq "$tag-one-focus-at-most" "$bad" "0"
  set -- $seqf; local first=$1; shift; local per=0 n=0 x cyc="$first"
  for x in "$@"; do n=$((n + 1)); if [ "$x" = "$first" ]; then per=$n; break; fi; cyc="$cyc $x"; done
  echo "INFO win-tab-import $tag 한 바퀴($per) = $cyc"
  expect_eq "$tag-cycle-returns-to-first-stop" "$([ "$per" -ge 10 ] && echo yes)" "yes"
  expect_eq "$tag-first-focus-is-first-input" "$first" "null"
  # 화면 순 표의 부분열(회전) · 옛 순서 부분열
  local rot="" seen=0; for x in $CANON; do case " $cyc " in *" $x "*) rot="$rot $x";; esac; done
  rot=$(echo $rot); local doubled="$rot $rot"
  expect_eq "$tag-order-is-screen-order" "$(case "$doubled " in *"$cyc "*) echo yes;; esac)" "yes"
  local sub=""; for x in $rot; do case " $old " in *" $x "*) sub="$sub $x";; esac; done
  expect_eq "$tag-old-order-kept-as-subsequence" "$(echo $sub)" "$old"
  # Shift+Tab = 거꾸로(Tab 24번 뒤 자리에서)
  local arr=($cyc) last; set -- $seqf; last=${25}
  local li=-1; for i in "${!arr[@]}"; do [ "${arr[$i]}" = "$last" ] && li=$i; done
  local want=""; for i in $(seq 1 24); do want="$want ${arr[$(( ((li - i) % per + per) % per ))]}"; done
  expect_eq "$tag-shift-tab-reverse" "$(echo $seqb)" "$(echo $want)"
  CYC="$cyc"
}
cycle new new "null table batch commit"; NEWCYC=$CYC
expect_eq new-has-ddl-not-bypos "$(case " $NEWCYC " in *" ddl "*) echo ddl;; esac)$(case " $NEWCYC " in *" bypos "*) echo bypos;; esac)" "ddl"
expect_eq new-has-map-and-groups "$(for x in format header map target mode emptynull onerror close; do case " $NEWCYC " in *" $x "*) printf 1;; *) printf 0;; esac; done)" "11111111"
cycle old t "null table batch commit"; OLDCYC=$CYC
#   기존 표: DDL 보기는 숨김 · 표는 콤보(같은 자리 `table`) · "순서대로 연결"은 표의 열을 받은 뒤에만 켜진다(헤드리스 = 꺼짐일 수 있어 있고 없음을 따지지 않는다).
expect_eq old-has-no-ddl "$(case " $OLDCYC " in *" ddl "*) echo ddl;; *) echo none;; esac)" "none"

# ── 키 동작(새 표) — 관찰한 순서로 정지까지 Tab 을 센다
cur=null
goto() { local arr=($NEWCYC) n=${#arr[@]} a=-1 b=-1 i; for i in "${!arr[@]}"; do [ "${arr[$i]}" = "$cur" ] && a=$i; [ "${arr[$i]}" = "$1" ] && b=$i; done
  [ $a -ge 0 ] && [ $b -ge 0 ] || { v1_failmsg "goto-$1" "정지 없음($cur → $1)"; return; }
  for i in $(seq 1 $(( (b - a + n) % n ))); do T; done; cur=$1; }
begin new; D k-0
goto trim; D k-trim0; K space; Z 700; D k-trim1
goto map; D k-map0; K down; D k-map1; K up; D k-map2; K down; Z 200; K enter; D k-map3; K esc; D k-map4; K space; D k-map5; K space; D k-map6
goto onerror; D k-err0; K right; D k-err1; K left; D k-err2
goto mode; D k-mode0; K space; D k-mode1; Z 500; K enter; D k-mode2   # 버튼 연타 차단(350 ms)보다 띄운다
goto emptynull; D k-en0; K space; D k-en1
goto format; K down; D k-fmt1; K down; K enter; Z 700; D k-fmt2; K enter; D k-fmt3; K esc; D k-fmt4
goto close; K enter; D k-close
# 마우스 뒤(R7): 버튼에 포커스 → 입력 칸 클릭 = 입력 칸 하나 · 콤보를 열고 닫은 뒤 · 체크 · 라디오 클릭 뒤 = 입력 칸 아닌 정지 0
CL null; D m-1
CL format; D m-2; CL format; D m-3
CL null; D m-4
CL emptynull; D m-5
CL onerror; D m-6
CL batch; D m-7
fin; go keys
expect_eq key-first-focus "$(fo k-0)" "null 1"
expect_eq key-space-toggles-check "$(st k-trim0 trim)→$(st k-trim1 trim)" "false→true"
expect_eq key-check-change-reinspects "$(st k-trim1 note)" "reinspect"
expect_eq key-map-is-one-stop "$(fo k-map0)" "map 1"
expect_eq key-map-down-up "$(st k-map0 map_cur)$(st k-map1 map_cur)$(st k-map2 map_cur)" "010"
expect_eq key-map-enter-opens-row-combo "$(st k-map3 open) $(st k-map3 map_cur)" "row 1"
expect_eq key-esc-closes-combo-only "$(st k-map4 open) $(st k-map4 rowfocus) $(fo k-map4)" "none 0 map 1"
expect_eq key-map-space-toggles-that-row-only "$(st k-map4 rowon)→$(st k-map5 rowon)→$(st k-map6 rowon) $(st k-map5 open) $(fo k-map5)" "11→10→11 none map 1"
expect_eq key-radio-arrows "$(st k-err0 onerror)$(st k-err1 onerror)$(st k-err2 onerror)" "$(st k-err0 onerror)$((1 - $(st k-err0 onerror)))$(st k-err0 onerror)"
expect_eq key-button-space-and-enter "$(( ($(st k-mode2 mode) - $(st k-mode0 mode) + 8) % 4 ))" "2"
expect_eq key-button-keeps-focus "$(fo k-mode2)" "mode 1"
expect_eq key-space-toggles-option-check "$([ "$(st k-en0 emptynull)" != "$(st k-en1 emptynull)" ] && echo flipped)" "flipped"
expect_eq key-combo-down-opens "$(st k-fmt1 open)" "format"
expect_eq key-combo-enter-picks "$(st k-fmt2 open) $([ "$(st k-fmt1 fmt)" != "$(st k-fmt2 fmt)" ] && echo changed) $(st k-fmt2 note)" "none changed reinspect"
expect_eq key-combo-keeps-focus "$(fo k-fmt2)" "format 1"
expect_eq key-combo-enter-opens-esc-closes "$(st k-fmt3 open)→$(st k-fmt4 open) $(fo k-fmt4)" "format→none format 1"
expect_eq key-close-button-enter "$(st k-close note)" "close"
expect_eq mouse-click-input-takes-the-only-focus "$(fo m-1)" "null 1"
expect_eq mouse-open-combo-one-focus "$(st m-2 open) $(fo m-2)" "format format 1"
expect_eq mouse-closed-combo-no-focus "$(st m-3 open) $(fo m-3)" "none none 0"
expect_eq mouse-input-after-combo-one-ring "$(fo m-4)" "null 1"
expect_eq mouse-check-leaves-no-focus "$(fo m-5)" "none 0"
expect_eq mouse-radio-leaves-no-focus "$(fo m-6)" "none 0"
expect_eq mouse-input-after-radio-one-ring "$(fo m-7)" "batch 1"

# ── 기존 표: 매핑 표 Enter = 대상 열 콤보 · 표 콤보 Enter/Esc
cur=null; NEWCYC=$OLDCYC
begin t; goto map; K enter; D o-map; K esc; D o-map2
goto table; K enter; D o-tab; K esc; D o-tab2
fin; go oldkeys
expect_eq old-map-enter-opens-target-combo "$(st o-map open)→$(st o-map2 open)" "row→none"
expect_eq old-table-combo-enter-esc "$(st o-tab open)→$(st o-tab2 open) $(fo o-tab2)" "table→none table 1"
v1_done
