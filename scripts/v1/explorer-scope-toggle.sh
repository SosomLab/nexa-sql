#!/usr/bin/env bash
# V1 explorer-scope-toggle — 객체 탐색기 검색창의 "보이는 서버만" 토글(T-209 · 12-29 · 설정 `explorer.filter_scope` all ↔ shown).
#   서버 둘(SQLite 프로필 둘 · 표 alpha_one / alpha_two) · 검색 "alpha" · 판정은 서버 헤더 덤프(`explorer.header`)의 일치 수.
#   ① 기본(all) = 두 서버 모두 1 matches ② 설정을 shown 으로(`config.set`) = 한 서버만 일치 · 토글이 켜진 모양
#   ③ 다시 all 로 두고 **토글을 눌러**(`ui.click` · OS 입력 아님) = 한 서버만 일치 · 설정 파일에 shown 저장 · 토글이 켜진 모양.
#   헤드리스 · 격리 홈 · 서버 없음 · 입력 주입 0.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/st-*.txt "$V1_OUT"/st-*.png
v1_home en
v1_cli conn add lite1 "sqlite:$(v1_m "$V1_HOME")/a.sqlite" -d sqlite --no-prompt >/dev/null
v1_cli conn add lite2 "sqlite:$(v1_m "$V1_HOME")/b.sqlite" -d sqlite --no-prompt >/dev/null
printf 'CREATE TABLE alpha_one (a TEXT);\n' | "$V1_NSQL" run -c lite1 --no-prompt - >/dev/null 2>&1
printf 'CREATE TABLE alpha_two (a TEXT);\n' | "$V1_NSQL" run -c lite2 --no-prompt - >/dev/null 2>&1
C="@connected:"
OPEN="${C}@after:1500:connect:lite2,${C}@after:4000:explorer.filter:alpha"
EXIT="file.exit"
# 1차: all → 설정으로 shown → 다시 all(2차의 출발 상태)
v1_gui st-a "$OPEN,${C}@after:5500:explorer.header:$W/st-all.txt,${C}@after:5600:windows.dump:$W/st-wins.txt,${C}@after:6000:capture:$W/st-all.png,${C}@after:6500:config.set:explorer.filter_scope=shown,${C}@after:7500:explorer.header:$W/st-cfg.txt,${C}@after:8000:capture:$W/st-cfg.png,${C}@after:8500:config.set:explorer.filter_scope=all,${C}@after:9200:$EXIT,${C}@after:9700:toolbar.pick:project.exit_skip" 40 lite1
expect_not a-no-panic "$V1_OUT/st-a.stderr" "panicked"
CONF="$V1_HOME/settings.conf"
expect_not a-conf-back-to-all "$CONF" "explorer.filter_scope=shown"
# 토글 자리 = 창 폭 1375 기준 (287, 86) · 상자 (272,72)-(301,100) — 창 덤프의 폭으로 환산
WH=$(sed -n 's/^Nexa SQL[^\t]*\t\([0-9]*x[0-9]*\)\t.*/\1/p' "$V1_OUT/st-wins.txt" 2>/dev/null | head -1); WH=${WH:-1375x945}
WPX=${WH%x*}; sc() { echo $(( $1 * WPX / 1375 )); }
XY="$(sc 287)/$(sc 86)"; BOX="$(sc 272) $(sc 72) $(sc 301) $(sc 100)"
# 2차: 토글을 누른다
v1_gui st-b "$OPEN,${C}@after:5500:ui.click:$XY,${C}@after:6500:explorer.header:$W/st-on.txt,${C}@after:7000:capture:$W/st-on.png,${C}@after:7800:$EXIT,${C}@after:8300:toolbar.pick:project.exit_skip" 40 lite1
expect_not b-no-panic "$V1_OUT/st-b.stderr" "panicked"
n() { grep -c "$2" "$V1_OUT/$1" 2>/dev/null; }
expect_eq all-both-servers-match "$(n st-all.txt '· 1 matches')" "2"
expect_eq cfg-shown-one-server-matches "$(n st-cfg.txt '· 1 matches')/$(n st-cfg.txt '· 0 matches')" "1/1"
expect_eq click-shown-one-server-matches "$(n st-on.txt '· 1 matches')/$(n st-on.txt '· 0 matches')" "1/1"
expect click-saves-setting "$CONF" "explorer.filter_scope=shown"
_pyhere_find
px() { PYTHONUTF8=1 "$NSQL_PYTHON" "$(v1_m "$(dirname "$0")/../lib")/pngbox.py" "$W/$1" "$W/$2" $BOX </dev/null 2>/dev/null | sed -n 's/.*diff=\([0-9]*\).*/\1/p'; }
# 토글 모양: 꺼짐(all) 대 설정으로 켬 · 꺼짐 대 눌러서 켬 = 둘 다 토글 상자가 달라져야 한다(누른 뒤에는 포커스 테두리가 더해져
#   설정으로 켠 모양과 화소가 같지는 않다 — 그래서 "꺼짐과 다르다"로 본다).
D_CFG=$(px st-all.png st-cfg.png); D_ON=$(px st-all.png st-on.png)
if [ "${D_CFG:-0}" -gt 0 ]; then v1_pass toggle-follows-setting; else v1_failmsg toggle-follows-setting "토글 상자 화소 차이 '${D_CFG}'(꺼짐 대 설정으로 켬)"; fi
if [ "${D_ON:-0}" -gt 0 ]; then v1_pass toggle-looks-checked-after-click; else v1_failmsg toggle-looks-checked-after-click "토글 상자 화소 차이 '${D_ON}'(꺼짐 대 누른 뒤)"; fi
[ "${V1_KEEP_CAPTURE:-0}" = 1 ] || rm -f "$V1_OUT"/st-*.png
v1_done
