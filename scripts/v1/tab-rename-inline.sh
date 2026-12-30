#!/usr/bin/env bash
# V1 tab-rename-inline — 편집기 탭 제자리 이름 편집(T-160 · D-613 ② · 12-30): 탭 자리에 글 상자 · Enter 확정 · Esc 취소 · 바깥 누름 = 확정하고 그 클릭은 그대로.
#   격리 홈 · 헤드리스(창 1375×945) · 키와 클릭은 앱 안 사건(`ui.key:` · `ui.click:` = OS 입력 주입 아님) · 클립보드 0 · 실서버 없음.
#   판정 = `tabs.dump` 의 `rename=<탭 인덱스> <상자의 글>` 줄(편집 중일 때만 있음)과 탭 제목 · `editor.dump` 머리의 caret.
#   a tab.rename → 지금 이름이 든 상자 → 글자 → Enter = 제목 바뀜 · 줄 없음      b Esc = 제목 그대로
#   c 본문을 누름 = 확정 + 그 클릭이 캐럿을 옮김                                    g 한글 이름
#   d 다른 탭을 누름 = 확정 + 그 탭으로 전환      e 정식 탭 더블클릭 = 편집 시작      f 편집 중 그 탭을 닫음 = 편집 버림 · 남은 탭 이름 그대로
#   h 미리보기 탭 더블클릭 = 승격만 · 다시 더블클릭 = 편집 시작
#   탭 자리 = 배율 1 기준 첫 탭 (380, 80)(split-layout 장면과 같은 줄) → `v1_xy` 로 실제 픽셀.
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/tr-*; W=$(v1_m "$V1_OUT")
v1_scale; T1=$(v1_xy "${TR_TX1:-380}" 80); BODY=$(v1_xy 800 420)   # 배율 1 기준 → 실제 픽셀
printf 'select 1 from dual;\nselect 2 from dual;\nselect 3 from dual;\n' > "$V1_OUT/tr-body.sql"
EX() { echo "@after:$1:file.exit,@after:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
titles() { grep '|' "$V1_OUT/$1" 2>/dev/null | cut -d'|' -f1 | tr -d '\r' | tr '\n' ' ' | sed 's/ $//'; }
ren() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep '^rename=' | head -1; }
caret() { head -1 "$V1_OUT/$1" 2>/dev/null | grep -o 'caret=[0-9]*:[0-9]*'; }
# ── a · b · c · g (탭 셋 = Script_1 · Script_2 · *Script_3)
v1_home en
v1_gui tr-1 "file.new,@after:300:file.new,@after:900:editor.paste:$W/tr-body.sql,@after:1100:editor.caret:0,\
@after:1500:tab.rename,@after:1800:tabs.dump:$W/tr-a0.txt,@after:1900:ui.key:char:r,@after:2000:ui.key:char:e,@after:2100:ui.key:char:p,@after:2300:tabs.dump:$W/tr-a1.txt,@after:2400:ui.key:enter,@after:2700:tabs.dump:$W/tr-a2.txt,\
@after:3000:tab.rename,@after:3200:ui.key:char:x,@after:3400:tabs.dump:$W/tr-b0.txt,@after:3500:ui.key:escape,@after:3800:tabs.dump:$W/tr-b1.txt,\
@after:4100:tab.rename,@after:4300:ui.key:char:c,@after:4400:ui.key:char:c,@after:4600:editor.dump:$W/tr-c0.txt,@after:4700:ui.click:$BODY,@after:5000:tabs.dump:$W/tr-c1.txt,@after:5100:editor.dump:$W/tr-c2.txt,\
@after:5400:tab.rename,@after:5600:ui.key:char:보,@after:5700:ui.key:char:기,@after:5900:tabs.dump:$W/tr-g0.txt,@after:6000:ui.key:enter,@after:6300:tabs.dump:$W/tr-g1.txt,$(EX 6600)" 30
expect_not 1-no-panic "$V1_OUT/tr-1.stderr" "panicked"
expect_eq a-box-holds-current-name "$(ren tr-a0.txt)" "rename=2 Script_3"
expect_eq a-typing-replaces-selected-name "$(ren tr-a1.txt)" "rename=2 rep"
expect_eq a-enter-commits "$(titles tr-a2.txt)/$(ren tr-a2.txt)" "Script_1 Script_2 *rep/"
expect_eq b-typing "$(ren tr-b0.txt)" "rename=2 x"
expect_eq b-escape-cancels "$(titles tr-b1.txt)/$(ren tr-b1.txt)" "Script_1 Script_2 *rep/"
expect_eq c-click-outside-commits "$(titles tr-c1.txt)/$(ren tr-c1.txt)" "Script_1 Script_2 *cc/"
expect_eq c-caret-before-click "$(caret tr-c0.txt)" "caret=1:1"
if [ "$(caret tr-c2.txt)" != "caret=1:1" ] && [ -n "$(caret tr-c2.txt)" ]; then v1_pass c-outside-click-still-moves-caret; else v1_failmsg c-outside-click-still-moves-caret "클릭 뒤 = '$(caret tr-c2.txt)'"; fi
expect_eq g-hangul-typing "$(ren tr-g0.txt)" "rename=2 보기"
expect_eq g-hangul-commit "$(titles tr-g1.txt)/$(ren tr-g1.txt)" "Script_1 Script_2 *보기/"
# ── d · e · f (새 홈 · 탭 셋)
v1_home en
v1_gui tr-2 "file.new,@after:300:file.new,\
@after:1500:tab.rename,@after:1700:ui.key:char:d,@after:1900:tabs.dump:$W/tr-d0.txt,@after:2000:ui.click:$T1,@after:2300:tabs.dump:$W/tr-d1.txt,\
@after:3200:ui.click:$T1,@after:3320:ui.click:$T1,@after:3700:tabs.dump:$W/tr-e0.txt,@after:3800:ui.key:escape,@after:4000:tabs.dump:$W/tr-e1.txt,\
@after:4300:tab.rename,@after:4500:ui.key:char:z,@after:4700:tabs.dump:$W/tr-f0.txt,@after:4800:file.close_tab,@after:5200:tabs.dump:$W/tr-f1.txt,$(EX 5500)" 30
expect_not 2-no-panic "$V1_OUT/tr-2.stderr" "panicked"
expect_eq d-editing-third-tab "$(ren tr-d0.txt)" "rename=2 d"
expect_eq d-click-on-other-tab-commits-and-switches "$(titles tr-d1.txt)/$(ren tr-d1.txt)" "*Script_1 Script_2 d/"
expect_eq e-double-click-starts-editing "$(ren tr-e0.txt)" "rename=0 Script_1"
expect_eq e-escape-leaves-name "$(titles tr-e1.txt)/$(ren tr-e1.txt)" "*Script_1 Script_2 d/"
expect_eq f-editing-active-tab "$(ren tr-f0.txt)" "rename=0 z"
expect_eq f-closing-the-tab-drops-the-edit "$(grep -c '^rename=' "$V1_OUT/tr-f1.txt" 2>/dev/null)/$(titles tr-f1.txt | tr -d '*')" "0/Script_2 d"
# ── h 미리보기 탭(프로젝트 패널 한 번 클릭으로 연 탭) 더블클릭 = 승격만(이름 편집 아님) · 승격된 뒤 다시 더블클릭 = 편집 시작
#     프로젝트 패널의 파일 행 자리는 덤프가 없어 배율 1 기준 x=120 · y=130~230 을 차례로 눌러 연다(폴더 줄은 펼침 · 파일 줄은 미리보기 탭).
mkdir -p "$V1_OUT/tr-proj"; printf 'select 1;\n' > "$V1_OUT/tr-proj/aa.sql"; printf '{ "version": 1, "folders": [ { "path": "." } ] }' > "$V1_OUT/tr-proj/p.nsql-project"
v1_home en
H="project.load:$W/tr-proj/p.nsql-project,@after:1200:view.project"; t=2500
for y in 130 150 170 190 210 230; do H="$H,@after:$t:ui.click:$(v1_xy 120 $y)"; t=$((t + 500)); done
T2=$(v1_xy 452 80)
v1_gui tr-3 "$H,@after:6000:tabs.dump:$W/tr-h0.txt,@after:6300:ui.click:$T2,@after:6420:ui.click:$T2,@after:6900:tabs.dump:$W/tr-h1.txt,@after:7800:ui.click:$T2,@after:7920:ui.click:$T2,@after:8400:tabs.dump:$W/tr-h2.txt,@after:8500:ui.key:escape,$(EX 8900)" 30
expect_not 3-no-panic "$V1_OUT/tr-3.stderr" "panicked"
kind2() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | grep 'aa.sql|' | cut -d'|' -f2; }
expect_eq h-single-click-opens-preview-tab "$(kind2 tr-h0.txt)" "Preview"
if [ -n "$(kind2 tr-h1.txt)" ] && [ "$(kind2 tr-h1.txt)" != "Preview" ]; then v1_pass h-double-click-promotes; else v1_failmsg h-double-click-promotes "종류 = '$(kind2 tr-h1.txt)'"; fi
expect_eq h-promotion-does-not-start-rename "$(grep -c '^rename=' "$V1_OUT/tr-h1.txt" 2>/dev/null)" "0"
expect_eq h-second-double-click-starts-rename "$(ren tr-h2.txt)" "rename=1 aa.sql"
rm -rf "$V1_OUT/tr-proj"
rm -f "$V1_OUT/tr-body.sql"
v1_done
