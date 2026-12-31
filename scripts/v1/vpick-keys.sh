#!/usr/bin/env bash
# V1 vpick-keys — 그리드 열 필터의 값 목록 팝업이 **키 사건**으로 들어온 글자 · Backspace · Tab 에 닫히지 않는다(T-209 곁가지 · e84b5b3d · 01-01).
#   종전 = 기본 `ui.ctxmenu_exclusive=on` 의 배타 규칙이 Char 사건마다 열린 메뉴를 전부 닫아, 검색 상자에 영문 한 글자를 치면 팝업이 닫혔다
#   (`grid.vpick:<글>` 시험 명령은 route 를 거치지 않아 기존 장면이 못 잡았다 · 한글 IME 입력도 다른 길).
#   ① 글자 a → 열림 · search=a · 걸러짐 → b → Backspace → Tab(여전히 열림) → ↓ → Enter = 적용(검색 결과 전부 = 필터 1 · 행 2) → 닫힘.
#   ② Esc = 적용 없이 닫힘. ③ 팝업 밖 클릭(앱 안 포인터)은 종전대로 닫는다. ④ 그리드 우클릭 메뉴가 열린 채 글자 = 종전대로 닫힌다(`NSQL_TRACE_INPUT` 의 route 줄).
#   ⑤ Space(Key) = hover 행 체크 토글 · 검색 글이 있으면 토글 아님(f0bf2237 의 `Char ' '` 길은 기동 명령으로 못 보냄).
#   SQLite 격리 접속 · 설정 기본값 그대로 · `ui.key:` · `ui.click:` · `ui.rclick:` = 앱 안 사건(OS 입력 아님).
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/vk-*.txt "$V1_OUT"/vk[0-9a-z]*.std*
C="@connected:"
v1_home en
v1_cli conn add lite "sqlite:$(v1_m "$V1_HOME")/1.sqlite" -d sqlite --no-prompt >/dev/null
printf "SELECT 'aa' AS v UNION ALL SELECT 'ab' UNION ALL SELECT 'bb' UNION ALL SELECT 'cc';\n" > "$V1_OUT/vk-t.sql"
X() { echo "${C}@after:$1:file.exit,${C}@after:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
h() { head -1 "$V1_OUT/vk-$1.txt" 2>/dev/null | tr -d '\r' | grep -o 'closed\|search=[^ ]* visible=[0-9/]*' | head -1; }
vals() { tr -d '\r' < "$V1_OUT/vk-$1.txt" 2>/dev/null | sed -n '2,$p' | sed 's/^\[.\] //' | tr '\n' ' ' | sed 's/ $//'; }
g() { head -2 "$V1_OUT/vk-$1.txt" 2>/dev/null | tr -d '\r' | tr '\n' ' ' | grep -o 'rows=[0-9]*\|filters=[0-9]*' | tr '\n' ' ' | sed 's/ $//'; }
OPEN="open:$W/vk-t.sql,${C}@after:1500:run.all,${C}@after:3500:grid.funnel:0"
D() { echo "${C}@after:$1:grid.vpick.dump:$W/vk-$2.txt"; }
# ── ① 글자 · Backspace · Tab · ↓ · Enter
v1_gui vk1 "$OPEN,$(D 3800 a0),${C}@after:4000:ui.key:char:a,$(D 4400 a1),${C}@after:4600:ui.key:char:b,$(D 5000 a2),${C}@after:5200:ui.key:backspace,$(D 5600 a3),${C}@after:5800:ui.key:tab,$(D 6200 a4),${C}@after:6400:ui.key:down,$(D 6800 a5),${C}@after:7000:ui.key:enter,$(D 7600 a6),${C}@after:7700:grid.dump:$W/vk-a-grid.txt,$(X 8200)" 40 lite
expect_not keys-no-panic "$V1_OUT/vk1.stderr" "panicked"
expect_eq opens-with-all-values "$(h a0)|$(vals a0)" "search= visible=4/4|aa ab bb cc"
expect_eq typed-char-keeps-the-popup-and-filters "$(h a1)|$(vals a1)" "search=a visible=2/4|aa ab"
expect_eq second-char-narrows "$(h a2)|$(vals a2)" "search=ab visible=1/4|ab"
expect_eq backspace-keeps-the-popup-and-widens "$(h a3)|$(vals a3)" "search=a visible=2/4|aa ab"
expect_eq tab-keeps-the-popup "$(h a4)" "search=a visible=2/4"
expect_eq down-keeps-the-popup "$(h a5)" "search=a visible=2/4"
expect_eq enter-applies-and-closes "$(h a6)|$(g a-grid)" "closed|rows=2 filters=1"
# ── ② Esc = 적용 없이 닫힘
v1_gui vk2 "$OPEN,${C}@after:4000:ui.key:char:a,$(D 4400 b1),${C}@after:4600:ui.key:escape,$(D 5000 b2),${C}@after:5100:grid.dump:$W/vk-b-grid.txt,$(X 5600)" 40 lite
expect_not escape-no-panic "$V1_OUT/vk2.stderr" "panicked"
expect_eq escape-closes-without-applying "$(h b1)|$(h b2)|$(g b-grid)" "search=a visible=2/4|closed|rows=4 filters=0"
# ── ③ 팝업 밖 클릭 = 닫힘(자리 = ① 의 rect 오른쪽 바깥 · 팝업 윗부분 높이 = 그리드 데이터 줄)
R=$(head -1 "$V1_OUT/vk-a0.txt" 2>/dev/null | tr -d '\r' | grep -o 'rect=[0-9,]*' | cut -d= -f2)
OX=$(( $(echo "$R" | cut -d, -f1) + $(echo "$R" | cut -d, -f3) + 20 )); OY=$(( $(echo "$R" | cut -d, -f2) + 30 ))
v1_gui vk3 "$OPEN,${C}@after:4000:ui.key:char:a,$(D 4400 c1),${C}@after:4600:ui.click:$OX/$OY,$(D 5000 c2),${C}@after:5100:grid.dump:$W/vk-c-grid.txt,$(X 5600)" 40 lite
expect_not outside-click-no-panic "$V1_OUT/vk3.stderr" "panicked"
expect_eq outside-click-still-closes "$(h c1)|$(h c2)|$(g c-grid)" "search=a visible=2/4|closed|rows=4 filters=0"
# ── ④ 대조: 그리드 우클릭 메뉴(비트 0x20)가 열린 채 글자 = 종전대로 닫힌다 — route 추적 줄(열린 메뉴가 있을 때만 찍힘)에서 첫 글자에 close 32 · 둘째 글자에는 0x20 없음.
T=$(grep -ao 'rect=[0-9,]*' "$V1_OUT/vk-a0.txt" 2>/dev/null | head -1 | cut -d= -f2); CX=$(( $(echo "$T" | cut -d, -f1) + 20 )); CY=$(( $(echo "$T" | cut -d, -f2) + 14 ))
NSQL_TRACE_INPUT=1 v1_gui vk4 "open:$W/vk-t.sql,${C}@after:1500:run.all,${C}@after:3500:ui.rclick:$CX/$CY,${C}@after:4000:ui.key:char:a,${C}@after:4400:ui.key:char:a,$(X 5000)" 40 lite
expect_not ctxmenu-no-panic "$V1_OUT/vk4.stderr" "panicked"
m20() { grep -a '^\[route\]' "$V1_OUT/vk4.stderr" 2>/dev/null | grep -ai 'Char' | awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^open=0x/) { v = strtonum(substr($i, 6)); if (int(v / 32) % 2 == 1) n++ } } END { print n + 0 }'; }
expect_eq grid-context-menu-still-closes-on-a-typed-char "$(m20)/$(grep -a '^\[route\]' "$V1_OUT/vk4.stderr" 2>/dev/null | grep -ai 'Char' | grep -ac 'close: 32')" "1/1"
# ── ⑤ Space = hover 행 체크 토글(상자가 비었을 때만) — f0bf2237 은 실제 키보드의 Space(`Char ' '` · app/input.rs:648)도 같은 가지로 받게 했다.
#   기동 명령은 공백 글자를 보낼 수 없다(`split_cmds` 가 앞뒤 공백을 벗겨 `ui.key:char: ` 가 빈 글자가 됨) → 여기서는 같은 가지의 `Key::Space`(`ui.key:space`)만 본다:
#   ↓(첫 행 hover) → Space = 그 행만 체크 풀림 · 검색 글은 빈 채 ‖ 글자 a 뒤의 ↓ → Space = 토글 아님(체크 그대로).
chk() { tr -d '\r' < "$V1_OUT/vk-$1.txt" 2>/dev/null | sed -n '2,$p' | cut -c1-3 | tr -d '\n'; }
v1_gui vk5 "$OPEN,${C}@after:4000:ui.key:down,${C}@after:4300:ui.key:space,$(D 4700 e1),${C}@after:4900:ui.key:space,$(D 5300 e2),$(X 5800)" 40 lite
expect_not space-no-panic "$V1_OUT/vk5.stderr" "panicked"
expect_eq space-toggles-the-hovered-row-and-keeps-the-box-empty "$(h e1)|$(chk e1)" "search= visible=4/4|[ ][x][x][x]"
expect_eq space-again-checks-it-back "$(h e2)|$(chk e2)" "search= visible=4/4|[x][x][x][x]"
v1_gui vk6 "$OPEN,${C}@after:4000:ui.key:char:a,${C}@after:4300:ui.key:down,${C}@after:4600:ui.key:space,$(D 5000 f1),$(X 5500)" 40 lite
expect_not space-with-text-no-panic "$V1_OUT/vk6.stderr" "panicked"
expect_eq space-with-search-text-does-not-toggle "$(head -1 "$V1_OUT/vk-f1.txt" 2>/dev/null | tr -d '\r' | grep -o 'visible=[0-9/]*')|$(chk f1)" "visible=2/4|[x][x]"
echo "INFO $V1_NAME ⑤ 글 a 뒤 Space(Key) 의 덤프 머리 = $(head -1 "$V1_OUT/vk-f1.txt" 2>/dev/null | tr -d '\r' | cut -c1-40)"
echo "INFO $V1_NAME rect=$R · 밖 클릭 $OX/$OY · 우클릭 $CX/$CY · route 줄 $(grep -ac '^\[route\]' "$V1_OUT/vk4.stderr" 2>/dev/null)개 · Tab 뒤 = $(h a4)"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/vk-*.txt
v1_done
