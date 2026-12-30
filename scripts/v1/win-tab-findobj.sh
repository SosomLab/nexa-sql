#!/usr/bin/env bash
# V1 win-tab-findobj — 객체 찾기 창 Tab 순환 3단계(T-239 · 12-29): 입력 칸 셋 + 목록 → **화면 자리 순의 모든 정지**(검색/중지 · 서버 콤보 ·
#   전 DB 체크 · 대상/종류/일치 묶음 = 정지 하나씩 + ←→ · 미리보기 스위치 · 아래 버튼 셋). `win.tab:` · `win.key:` · `win.click:` = 키 · 마우스
#   처리와 같은 함수(OS 입력 아님) · `win.focus:` 덤프 대조.
#   판정 = ① 한 바퀴 + 1 = 처음 정지 ② Shift+Tab = 거꾸로 ③ 매번 켜진 링 ≤ 1 ④ 순서 = 화면 순 표의 부분열 ⑤ 옛 순서(query → schema →
#          filter → list)가 부분열로 남음 ⑥ 묶음 = ←→ 로 커서 · Space 로 그 체크만 토글 ⑦ 서버 콤보 ↓ = 열림 · Esc = 목록만 닫음(창 그대로)
#          ⑧ 버튼 Enter = 그 버튼 ⑨ 마우스 뒤 입력 칸 아닌 정지의 포커스 0(마지막 입력 칸으로 · 링 ≤ 1) ⑩ 패닉 0.
#   헤드리스 · 격리 홈 · SQLite 프로필 · 입력 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/wtf-*.txt
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE t (a TEXT, b TEXT);\n' | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
C="@connected:"
CANON="query run server alldbs schema targets kinds filter whats list previewsw preview open reveal close"
fo() { sed -n 's/^focus=\([^ ]*\) focused=\(.*\)/\1 \2/p' "$V1_OUT/wtf-$1.txt" 2>/dev/null | tr -d '\r'; }
st() { sed -n "s/^state.* $2=\([^ ]*\).*/\1/p" "$V1_OUT/wtf-$1.txt" 2>/dev/null | tr -d '\r'; }
cmd=""; t=0
_a() { t=$((t + ${2:-120})); cmd="$cmd,${C}@after:$t:$1"; }
T() { _a "win.tab:findobj"; }; B() { _a "win.tab:findobj:back"; }
K() { _a "win.key:findobj:$1"; }; CL() { _a "win.click:findobj:$1" 200; }
D() { _a "win.focus:findobj:$W/wtf-$1.txt" 80; }; Z() { t=$((t + $1)); }
fin() { _a "file.exit" 400; _a "toolbar.pick:project.exit_skip" 500; }
begin() { cmd="${C}@after:1500:findobj.open"; t=4000; }
go() { v1_gui "wtf-$1" "$cmd" $((t / 1000 + 25)) lite; expect_not "$1-no-panic" "$V1_OUT/wtf-$1.stderr" "panicked"; }

# ── 한 바퀴(관찰)
begin; D c-f0
for i in $(seq 1 20); do T; D "c-f$i"; done
for i in $(seq 1 20); do B; D "c-b$i"; done
fin; go cycle
seqf=""; seqb=""; bad=0
for i in $(seq 0 20); do set -- $(fo "c-f$i"); seqf="$seqf ${1:-?}"; [ "${2:-9}" -le 1 ] 2>/dev/null || bad=$((bad + 1)); done
for i in $(seq 1 20); do set -- $(fo "c-b$i"); seqb="$seqb ${1:-?}"; [ "${2:-9}" -le 1 ] 2>/dev/null || bad=$((bad + 1)); done
expect_eq cycle-one-ring-at-most "$bad" "0"
set -- $seqf; first=$1; shift; per=0; n=0; CYC="$first"
for x in "$@"; do n=$((n + 1)); if [ "$x" = "$first" ]; then per=$n; break; fi; CYC="$CYC $x"; done
echo "INFO win-tab-findobj 한 바퀴($per) = $CYC"
expect_eq cycle-returns-to-first-stop "$([ "$per" -ge 10 ] && echo yes)" "yes"
expect_eq cycle-first-focus-is-query "$first" "query"
rot=""; for x in $CANON; do case " $CYC " in *" $x "*) rot="$rot $x";; esac; done; rot=$(echo $rot)
expect_eq cycle-order-is-screen-order "$(case "$rot $rot " in *"$CYC "*) echo yes;; esac)" "yes"
sub=""; for x in $rot; do case " query schema filter list " in *" $x "*) sub="$sub $x";; esac; done
expect_eq cycle-old-order-kept-as-subsequence "$(echo $sub)" "query schema filter list"
expect_eq cycle-has-new-stops "$(for x in run server targets kinds whats close; do case " $CYC " in *" $x "*) printf 1;; *) printf 0;; esac; done)" "111111"
arr=($CYC); set -- $seqf; last=${21}; li=-1; for i in "${!arr[@]}"; do [ "${arr[$i]}" = "$last" ] && li=$i; done
want=""; for i in $(seq 1 20); do want="$want ${arr[$(( ((li - i) % per + per) % per ))]}"; done
expect_eq cycle-shift-tab-reverse "$(echo $seqb)" "$(echo $want)"

# ── 키 동작 · 마우스 뒤
cur=query
goto() { local n=${#arr[@]} a=-1 b=-1 i; for i in "${!arr[@]}"; do [ "${arr[$i]}" = "$cur" ] && a=$i; [ "${arr[$i]}" = "$1" ] && b=$i; done
  [ $a -ge 0 ] && [ $b -ge 0 ] || { v1_failmsg "goto-$1" "정지 없음($cur → $1)"; return; }
  for i in $(seq 1 $(( (b - a + n) % n ))); do T; done; cur=$1; }
begin
goto targets; D k-g0; K right; D k-g1; K space; D k-g2; K left; D k-g3
goto whats; D k-w0; K right; K right; K space; D k-w1
goto server; K down; D k-s1; K esc; D k-s2
goto close; K enter; D k-close
CL query; cur=query; D m-1
goto run; CL schema; cur=schema; D m-2
goto close; CL targets; cur=list; D m-3      # schema → close 로 Tab 하며 filter · list 를 지났다 = 마지막 입력 칸 · 목록은 list
CL server; D m-4; CL server; D m-5
goto targets; CL filter; cur=filter; D m-6
fin; go keys
bit() { local s; s=$(st "$1" "$2"); echo "${s:$3:1}"; }
expect_eq key-group-is-one-stop "$(fo k-g0)" "targets 1"
expect_eq key-group-right-moves-cursor "$(st k-g0 grp | cut -d, -f1)$(st k-g1 grp | cut -d, -f1) $(fo k-g1)" "01 targets 1"
expect_eq key-group-space-toggles-only-that-check "$([ "$(bit k-g1 targets 1)" != "$(bit k-g2 targets 1)" ] && echo flip) $([ "$(bit k-g1 targets 0)$(bit k-g1 targets 2)$(bit k-g1 targets 3)" = "$(bit k-g2 targets 0)$(bit k-g2 targets 2)$(bit k-g2 targets 3)" ] && echo rest-same)" "flip rest-same"
expect_eq key-group-left-moves-back "$(st k-g3 grp | cut -d, -f1)" "0"
expect_eq key-whats-space-toggles-third "$([ "$(bit k-w0 whats 2)" != "$(bit k-w1 whats 2)" ] && echo flip) $(st k-w1 grp | cut -d, -f3)" "flip 2"
expect_eq key-server-down-opens "$(st k-s1 server_open) $(fo k-s1)" "true server 1"
expect_eq key-esc-closes-list-only "$(st k-s2 server_open) $(fo k-s2) $(st k-s2 note)" "false server 1 none"
expect_eq key-close-button-enter "$(st k-close note)" "close"
expect_eq mouse-click-input-takes-the-only-ring "$(fo m-1)" "query 1"
expect_eq mouse-input-after-keyboard-button "$(fo m-2)" "schema 1"
expect_eq mouse-check-returns-to-last-input-or-list "$(fo m-3)" "list 0"
expect_eq mouse-open-server-one-ring "$(st m-4 server_open) $(fo m-4)" "true server 1"
expect_eq mouse-closed-server-returns-to-last "$(st m-5 server_open) $(fo m-5)" "false list 0"
expect_eq mouse-input-after-keyboard-group "$(fo m-6)" "filter 1"
# ── 검색 버튼(run)에서 Enter = 검색을 시작한다(T-239 · 12-31 · 창 밖으로 나가는 동작의 장면 판정)
cur=query; begin
goto run; D r-0; K enter; D r-e;      # 검색어가 비어 있으면 아무 일도 없다
_a "findobj.query:t" 150; D r-q; K enter; Z 800; D r-1; _a "status.dump:$W/wtf-r-st.txt" 80
fin; go runenter
expect_eq run-button-has-the-ring "$(fo r-0)" "run 1"
expect_eq run-button-enter-with-empty-query-does-nothing "$(st r-e note)" "none"
expect_eq run-button-enter-starts-search "$(st r-1 note)" "search"
echo "INFO win-tab-findobj 검색어를 넣은 뒤 포커스 · note = $(fo r-q) · $(st r-q note)"
echo "INFO win-tab-findobj run Enter 뒤 상태줄 = $(head -1 "$V1_OUT/wtf-r-st.txt" 2>/dev/null | tr -d '\r' | cut -c1-100) · running=$(st r-1 running) · 포커스=$(fo r-1)"
v1_done
