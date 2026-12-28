#!/usr/bin/env bash
# V1 win-tab — 보조 창 Tab 순환(T-239 1단계 · 12-10): `win.tab:<창>[:back]`(키 처리와 같은 함수 · OS 입력 아님) · `win.focus:<창>:<파일>`
#   (`focus=<칸|none> focused=<켜진 입력 칸 수>`)로 창마다 Tab 6번 · Shift+Tab 6번 뒤의 포커스를 차례로 덤프해 판정한다.
#   판정 = ① 매번 focused ≤ 1(포커스 링 하나 이하) ② Tab이 몇 칸을 돌아 처음 칸으로 돌아온다(한 바퀴) ③ Shift+Tab = 그 순서의 거꾸로
#          ④ 창별 기대 순서(findobj 미리보기 없음 = query → schema → filter → list · import 새 표 = null → table → batch → commit ·
#          기존 표 = table을 건너뜀 · txlog 상세가 안 보이면 search에 머묾 · license = name ↔ email) ⑤ 패닉 0.
#   2단계(12-29) = 작은 창 넷(변수 · 키 · 프로필 변수 · 경로 변수): 입력 칸 → 보이고 활성인 버튼(화면 순서) · 꺼진 버튼은 건너뜀.
#   헤드리스 · 격리 홈 · SQLite 프로필(서버 없음) · 입력 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/wt-*.txt
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/d.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE t (a TEXT, b TEXT);\n' | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
printf 'a,b\n1,x\n2,y\n' > "$V1_OUT/wt.csv"
C="@connected:"
# seq <태그> <창> <여는 명령들(쉼표)> [접속 인자] — 연 뒤 f0 · Tab 6번(f1..f6) · Shift+Tab 6번(b1..b6)
seq_run() { local tag=$1 win=$2 open=$3 arg=${4:-} p=${5:-} t=4000 c k
  c="$open,${p}@after:$t:win.focus:$win:$W/wt-$tag-f0.txt"
  for k in 1 2 3 4 5 6; do t=$((t + 200)); c="$c,${p}@after:$t:win.tab:$win,${p}@after:$((t + 100)):win.focus:$win:$W/wt-$tag-f$k.txt"; done
  for k in 1 2 3 4 5 6; do t=$((t + 200)); c="$c,${p}@after:$t:win.tab:$win:back,${p}@after:$((t + 100)):win.focus:$win:$W/wt-$tag-b$k.txt"; done
  c="$c,${p}@after:$((t + 400)):file.exit,${p}@after:$((t + 900)):toolbar.pick:project.exit_skip"
  v1_gui "wt-$tag" "$c" 40 $arg
  expect_not "$tag-no-panic" "$V1_OUT/wt-$tag.stderr" "panicked"
  pyhere "$V1_OUT" "$tag" "$6" <<'PY'
import sys, re, os
out, tag, want = sys.argv[1], sys.argv[2], sys.argv[3]
def rd(n):
    p = os.path.join(out, f"wt-{tag}-{n}.txt")
    try: s = open(p).read()
    except FileNotFoundError: return None
    m = re.search(r"focus=(\S+) focused=(\d+)", s); return (m.group(1), int(m.group(2))) if m else ("?", -1)
f = [rd(f"f{k}") for k in range(7)]; b = [rd(f"b{k}") for k in range(1, 7)]
allr = [x for x in f + b if x is not None]
def P(n, ok, why=""): print(("PASS" if ok else "FAIL") + f" win-tab {tag}-{n}" + ("" if ok else f" :: {why}"))
seqf = [x[0] if x else "<없음>" for x in f]; seqb = [x[0] if x else "<없음>" for x in b]
print(f"INFO win-tab {tag} Tab = {' → '.join(seqf)} · Shift+Tab = {' → '.join(seqb)}")
P("dumps-written", len(allr) == 13, f"덤프 {len(allr)}/13(창이 안 열렸거나 명령 미처리)")
P("one-focus-ring-at-most", all(0 <= x[1] <= 1 for x in allr), str([x for x in allr if not 0 <= x[1] <= 1]))
if want.startswith("stay:"):
    st = want[5:]; P(f"stays-{st}", all(x == st for x in seqf[1:] + seqb), f"{seqf} / {seqb}")
else:
    if want == "AUTO":   # 칸 구성이 방언마다 다른 창(접속 폼) = 처음 칸으로 돌아오는 주기를 관찰해 그 순서로 본다
        s = seqf[1:]; pr = next((i for i in range(1, len(s)) if s[i] == s[0]), None)
        exp = s[:pr] if pr else s
        P("cycle-returns-to-start", pr is not None and "none" not in exp, f"주기 없음 {s}")
    else:
        exp = want.split(",")
    n = len(exp)
    # 첫 Tab 뒤 위치부터 기대 순서의 회전인지
    s1 = seqf[1:]
    ok = s1[0] in exp and all(s1[i] == exp[(exp.index(s1[0]) + i) % n] for i in range(len(s1)))
    P(f"tab-cycle({'→'.join(exp)})", ok, f"실제 {s1}")
    last = seqf[6]
    okb = last in exp and all(seqb[i] == exp[(exp.index(last) - 1 - i) % n] for i in range(6))
    P("shift-tab-reverse", okb, f"실제 {seqb} (Tab 마지막 = {last})")
PY
}
# 결과는 파이썬이 PASS/FAIL 줄로 — v1 집계(_v1_fail)에 더한다
_pyhere_find   # 아래 run은 하위 셸이라 여기서 한 번만 찾는다
run() { local r; r=$(seq_run "$@"); echo "$r"; _v1_fail=$((_v1_fail + $(printf '%s\n' "$r" | grep -c '^FAIL'))); }
run findobj findobj "${C}@after:1500:findobj.open" lite "$C" "query,schema,filter,list"
run imp-new import "${C}@after:1500:import.open:new;$W/wt.csv" lite "$C" "null,table,batch,commit"
run imp-old import "${C}@after:1500:import.open:t;$W/wt.csv" lite "$C" "null,batch,commit"
run txlog txlog "${C}@after:1500:view.txlog" lite "$C" "search,wrap,all,prev,tab"
run license license "@after:1500:help.license" "" "" "name,email,copy,open,remove,close"
run conn conn "@after:1500:conn.toggle,@after:2500:conn.edit:lite" "" "" "AUTO"
# 작은 창(T-239 2단계 · 12-29): 입력란 → 버튼(화면 순서) · 꺼진 버튼은 건너뜀.
run vars vars "${C}@after:1500:view.variables" lite "$C" "edit,set,null,share,delete,script,refresh"
run keys keys "@after:1500:view.keys" "" "" "AUTO"
#   프로필 변수 창은 헤드리스에서 스스로 그리지 않아(자리 배치 = 그릴 때) 캡처 한 번으로 그리게 한다.
run profvars profvars "@after:1500:conn.toggle,@after:2500:conn.vars:lite,@after:3300:capture:$W/wt-profvars.png@Profile" "" "" "edit,set,close"
rm -f "$V1_OUT/wt-profvars.png"
run pathvars pathvars "@after:1500:project.path_vars" "" "" "edit,shared,close"
# 색 창(T-239 2단계): 색 패널 = 한 정지 + 버튼(화면 자리 순) — 순서는 관찰한 주기로(목록 모드 = 목록 버튼 포함).
run colors colors "colors.open:ext.rainbow_pairs.colors" "" "" "panel,add,del,down,preview,reset,close"
# 값 창(sqlprev · T-239 2단계): **읽기 전용일 때만** Tab 순환(본문 → 버튼) · 편집할 수 있는 값(기본 키 있는 표의 셀)은 Tab 이 본문에 머문다
#   (편집 모드의 Tab = 본문 입력 그대로).
printf 'CREATE TABLE tk (id INTEGER PRIMARY KEY, a TEXT);\nINSERT INTO tk VALUES (1, %s);\n' "'x'" | "$V1_NSQL" run -c lite --no-prompt - >/dev/null 2>&1
printf "SELECT 'x' AS a;\n" > "$V1_OUT/wt-ro.sql"; printf 'SELECT * FROM tk;\n' > "$V1_OUT/wt-rw.sql"
for k in ro rw; do
  col=0; [ $k = rw ] && col=1
  c="open:$W/wt-$k.sql,${C}@after:1500:run.all,${C}@after:4000:cellview.open:0;$col,${C}@after:4600:cellview.dump:$W/wt-sp-$k-d.txt,${C}@after:4700:win.focus:sqlprev:$W/wt-sp-$k-0.txt"
  t=4800; for i in 1 2 3 4 5; do c="$c,${C}@after:$t:win.tab:sqlprev,${C}@after:$((t + 50)):win.focus:sqlprev:$W/wt-sp-$k-$i.txt"; t=$((t + 150)); done
  v1_gui "wt-sp-$k" "$c,${C}@after:6200:file.exit,${C}@after:6700:toolbar.pick:project.exit_skip" 30 lite
  expect_not "sqlprev-$k-no-panic" "$V1_OUT/wt-sp-$k.stderr" "panicked"
done
sq() { for i in 0 1 2 3 4 5; do sed -n 's/^focus=\([^ ]*\).*/\1/p' "$V1_OUT/wt-sp-$1-$i.txt" 2>/dev/null; done | tr '\n' ' '; }
expect sqlprev-ro-is-read-only "$V1_OUT/wt-sp-ro-d.txt" "editable=false"
expect sqlprev-rw-is-editable "$V1_OUT/wt-sp-rw-d.txt" "editable=true"
expect_eq sqlprev-ro-tab-cycles-body-then-buttons "$(sq ro)" "body btn0 btn1 btn2 body btn0 "
expect_eq sqlprev-rw-tab-stays-in-body "$(sq rw)" "body body body body body body "
expect_not sqlprev-one-ring-at-most "$V1_OUT/wt-sp-ro-3.txt" "focused=2"
# 목록이 Tab 정지인 창(T-239 2단계 · 12-29 · 드라이버 창): 목록 = 첫 정지 · 처음 포커스. 판정 = ① Tab 전 키 동작 불변(↓ = 커서 줄 고름 1 →
#   Space = 풀림 0 → Space = 다시 1) ② Tab 한 번 = 첫 버튼 · 그 상태의 Space 는 목록을 건드리지 않음(고름 수 그대로) ③ Shift+Tab 으로 목록에
#   돌아온 뒤 Space = 다시 토글. `win.key:` = 키 처리와 같은 함수(OS 입력 아님).
dk() { echo "@after:$1:win.key:driver:$2"; }; df() { echo "@after:$1:win.focus:driver:$W/wt-drv-$2.txt"; }
v1_gui wt-drv "@after:1500:view.drivers,$(df 3000 0),$(dk 3100 down),$(df 3200 1),$(dk 3300 space),$(df 3400 2),$(dk 3500 space),$(df 3600 3),@after:3700:win.tab:driver,$(df 3800 4),$(dk 3900 space),$(df 4000 5),@after:4100:win.tab:driver:back,$(df 4200 6),$(dk 4300 space),$(df 4400 7),@after:4800:file.exit,@after:5300:toolbar.pick:project.exit_skip" 30
expect_not drv-no-panic "$V1_OUT/wt-drv.stderr" "panicked"
dl() { tr '\n' ' ' < "$V1_OUT/wt-drv-$1.txt" 2>/dev/null | sed 's/ rows=[0-9]* *$//'; }
expect_eq drv-opens-on-list "$(dl 0)" "focus=list focused=1 marked=0"
expect_eq drv-down-before-tab-selects "$(dl 1)" "focus=list focused=1 marked=1"
expect_eq drv-space-before-tab-toggles-off "$(dl 2)" "focus=list focused=1 marked=0"
expect_eq drv-space-before-tab-toggles-on "$(dl 3)" "focus=list focused=1 marked=1"
expect_eq drv-tab-goes-to-first-button "$(dl 4)" "focus=refresh focused=1 marked=1"
expect_eq drv-space-on-button-leaves-list "$(dl 5)" "focus=refresh focused=1 marked=1"
expect_eq drv-shift-tab-back-to-list "$(dl 6)" "focus=list focused=1 marked=1"
expect_eq drv-space-on-list-toggles-again "$(dl 7)" "focus=list focused=1 marked=0"
# 순서 창(T-239 2단계 · 목록 = 첫 정지): ① 고정 항목(툴바 순서) = 목록에서 열림 · Tab 전 Space = 선택 줄 표시 토글(종전) · Tab = ▲ ·
#   버튼 포커스 중 Space 는 표시를 건드리지 않음 · Shift+Tab 으로 목록에 돌아와 Space = 다시 토글 ② 자유 항목(제외 폴더) = 입력란에서
#   열림(종전) · 한 바퀴 = 입력란 → ▲ → ▼ → 추가 → 삭제 → 기본값 → 목록 → 입력란.
ok() { echo "@after:$1:win.key:order:$2"; }; of() { echo "@after:$1:win.focus:order:$W/wt-ord-$2.txt"; }; od() { echo "@after:$1:order.dump:$W/wt-ord-d$2.txt"; }
v1_gui wt-ord "order.open:toolbar.order,$(of 1500 0),$(od 1550 0),$(ok 1600 space),$(od 1700 1),@after:1800:win.tab:order,$(of 1850 1),$(ok 1900 space),$(od 2000 2),@after:2100:win.tab:order:back,$(of 2150 2),$(ok 2200 space),$(od 2300 3),@after:2700:file.exit,@after:3200:toolbar.pick:project.exit_skip" 20
expect_not ord-no-panic "$V1_OUT/wt-ord.stderr" "panicked"
ofo() { sed -n 's/^focus=\([^ ]*\) focused=\(.*\)/\1 \2/p' "$V1_OUT/wt-ord-$1.txt" 2>/dev/null; }
osel() { sed -n 's/^>\(\[.\]\).*/\1/p' "$V1_OUT/wt-ord-d$1.txt" 2>/dev/null | head -1; }
expect_eq ord-opens-on-list "$(ofo 0)" "list 1"
expect_eq ord-space-before-tab-toggles "$(osel 0)$(osel 1)" "[x][ ]"
expect_eq ord-tab-goes-to-first-button "$(ofo 1)" "up 1"
expect_eq ord-space-on-button-leaves-check "$(osel 2)" "[ ]"
expect_eq ord-shift-tab-back-to-list "$(ofo 2)" "list 1"
expect_eq ord-space-on-list-toggles-again "$(osel 3)" "[x]"
c="order.open:project.exclude,$(of 1500 f0)"; t=1600
for i in 1 2 3 4 5 6 7; do c="$c,@after:$t:win.tab:order,$(of $((t + 50)) f$i)"; t=$((t + 150)); done
v1_gui wt-ordf "$c,@after:3000:file.exit,@after:3500:toolbar.pick:project.exit_skip" 20
expect_not ordf-no-panic "$V1_OUT/wt-ordf.stderr" "panicked"
expect_eq ordf-cycle "$(for i in 0 1 2 3 4 5 6 7; do ofo f$i; done | tr '\n' ' ')" "input 1 up 1 down 1 add 1 remove 1 reset 1 list 1 input 1 "
# 접속 폼 첫 포커스 = 보이는 칸(f6245fad · 파일 기반 방언 = Database · 12-10 · 종전 = 숨은 host 칸)
expect_eq conn-first-focus-visible "$(sed -n 's/^focus=\([^ ]*\).*/\1/p' "$V1_OUT/wt-conn-f0.txt" 2>/dev/null)" "database"
# 기동 명령 `tx.log`(툴바 버튼 · 키맵과 같은 id)도 트랜잭션 로그 창을 연다(12-27 · 종전 = 팝업 픽 묶음 `tx.`이 삼켜 무동작) —
#   열기 전 = 포커스 없음 · 연 뒤 = 검색 칸(`view.txlog`로 연 위 txlog 장면의 f0과 같은 값).
v1_gui wt-txcmd "${C}@after:1500:win.focus:txlog:$W/wt-txcmd-0.txt,${C}@after:1800:tx.log,${C}@after:4000:win.focus:txlog:$W/wt-txcmd-1.txt,${C}@after:4400:file.exit,${C}@after:4900:toolbar.pick:project.exit_skip" 40 lite
expect_not txcmd-no-panic "$V1_OUT/wt-txcmd.stderr" "panicked"
expect_eq txcmd-closed-before "$(sed -n 's/^focus=\([^ ]*\).*/\1/p' "$V1_OUT/wt-txcmd-0.txt" 2>/dev/null)" "none"
expect_eq txcmd-opens-like-view-txlog "$(sed -n 's/^focus=\([^ ]*\).*/\1/p' "$V1_OUT/wt-txcmd-1.txt" 2>/dev/null)" "$(sed -n 's/^focus=\([^ ]*\).*/\1/p' "$V1_OUT/wt-txlog-f0.txt" 2>/dev/null)"
expect_eq txcmd-focus-search "$(sed -n 's/^focus=\([^ ]*\).*/\1/p' "$V1_OUT/wt-txcmd-1.txt" 2>/dev/null)" "search"
v1_done
