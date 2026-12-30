#!/usr/bin/env bash
# V1 split-layout — 동시 편집 칸의 배치(T-135 · `editor.split_layout` = columns 기본 · rows · grid · 12-30).
#   위험 = 배치 값이 무시됨(늘 열) · 칸을 눌러도 활성 탭이 안 바뀜 · 설정 카드가 엉뚱한 자리.
#   격리 홈 · 헤드리스 · 앱 안 마우스 사건(`ui.cclick` · `ui.click` = OS 입력 주입 아님) · 클립보드 0 · 창 1375×945(헤드리스 기본).
#   탭 넷(Script_1 · fa · fb · fc) 중 fc 가 활성 → fa · fb 를 Ctrl+클릭 = 칸 셋(fa · fb · fc 순).
#   편집기 덤프에 칸 영역 줄이 없어 **누른 자리의 활성 탭**으로 배치를 가린다 — 두 자리의 답이 배치마다 다르다:
#     P1 = 본문 오른쪽 위(1100/180)  : columns → fc(셋째 열) · rows → fa(첫 행) · grid → fb(윗줄 오른쪽)
#     P2 = 본문 가운데 아래(800/420) : columns → fb(가운데 열) · rows → fc(셋째 행) · grid → fc(아랫줄 전체 폭)
#     P3 = 본문 왼쪽 위(480/180)     : 셋 다 fa
#   + 실행 중 `config.set` 으로 바꿔도 바로 반영 · 설정 창 카드 순서 = editor.split_max 바로 아래.
#   좌표는 배율 1 기준으로 적고 `v1_xy` 로 실제 픽셀로 바꾼다(12-30: 150 % 화면에서 탭 Ctrl+클릭이 빗나가 15 FAIL — 코드가 아니라 좌표 탓).
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; rm -f "$V1_OUT"/sl-*; W=$(v1_m "$V1_OUT")
v1_scale; T2=$(v1_xy 452 80); T3=$(v1_xy 531 80); P1=$(v1_xy 1100 180); P2=$(v1_xy 800 420); P3=$(v1_xy 480 180)
for n in a b c; do printf 'select %s from dual;\n-- file %s\n' $n $n > "$V1_OUT/sl-f$n.sql"; done
mv "$V1_OUT/sl-fa.sql" "$V1_OUT/fa.sql"; mv "$V1_OUT/sl-fb.sql" "$V1_OUT/fb.sql"; mv "$V1_OUT/sl-fc.sql" "$V1_OUT/fc.sql"
OPEN="open:$W/fa.sql,open:$W/fb.sql,open:$W/fc.sql,@after:2000:ui.cclick:$T2,@after:2400:ui.cclick:$T3"
EX() { echo "@after:$1:file.exit,@after:$(($1 + 500)):toolbar.pick:project.exit_skip"; }
# `tabs.dump` 의 `split=<배치> <탭>:x,y,w,h …` 줄(동시 편집 중일 때만 · 12-30)을 좌표로 가린다 → "ok" 또는 어긋난 까닭.
#   columns = y · h 같고 x 가 겹침 없이 늘어남 · rows = x · w 같고 y 가 겹침 없이 늘어남 · grid = 윗줄 둘(y · h 같음) + 아랫줄 하나(윗줄 아래 · 윗줄 전체 폭) · 어느 둘도 겹침 0.
geom() { tr -d '\r' < "$V1_OUT/$1" 2>/dev/null | awk -v want="$2" '
  /^split=/ { seen = 1; lay = substr($1, 7); n = NF - 1
    for (i = 2; i <= NF; i++) { split($i, a, ":"); split(a[2], r, ","); x[i-1] = r[1]; y[i-1] = r[2]; w[i-1] = r[3]; h[i-1] = r[4] } }
  END { if (!seen) { print "no split line"; exit } if (lay != want) { print "layout=" lay; exit } if (n != 3) { print "panes=" n; exit }
    for (i = 1; i <= n; i++) { if (w[i] <= 0 || h[i] <= 0) { print "empty pane " i; exit }
      for (j = i + 1; j <= n; j++) if (x[i] < x[j] + w[j] && x[j] < x[i] + w[i] && y[i] < y[j] + h[j] && y[j] < y[i] + h[i]) { print "overlap " i "," j; exit } }
    if (want == "columns") ok = (y[1] == y[2] && y[2] == y[3] && h[1] == h[2] && h[2] == h[3] && x[1] + w[1] <= x[2] && x[2] + w[2] <= x[3])
    else if (want == "rows") ok = (x[1] == x[2] && x[2] == x[3] && w[1] == w[2] && w[2] == w[3] && y[1] + h[1] <= y[2] && y[2] + h[2] <= y[3])
    else ok = (y[1] == y[2] && h[1] == h[2] && x[1] + w[1] <= x[2] && y[1] + h[1] <= y[3] && x[3] == x[1] && x[3] + w[3] == x[2] + w[2])
    if (ok) print "ok"; else { s = "shape"; for (i = 1; i <= n; i++) s = s " " x[i] "," y[i] "," w[i] "," h[i]; print s } }'; }
active() { grep '^\*' "$V1_OUT/$1" 2>/dev/null | head -1 | cut -d'|' -f1 | tr -d '\r'; }
# <배치> <P1 기대> <P2 기대>
one() { local L=$1 p1=$2 p2=$3
  v1_home en; [ "$L" = default ] || v1_set "editor.split_layout=$L"
  v1_gui "sl-$L" "$OPEN,@after:3000:tabs.dump:$W/sl-$L-t0.txt${SL_CAPTURE:+,@after:3200:capture:$W/sl-$L.png},@after:3600:ui.click:$P1,@after:3900:tabs.dump:$W/sl-$L-t1.txt,@after:4200:ui.click:$P2,@after:4500:tabs.dump:$W/sl-$L-t2.txt,@after:4800:ui.click:$P3,@after:5100:tabs.dump:$W/sl-$L-t3.txt,$(EX 5600)" 25
  expect_not "$L-no-panic" "$V1_OUT/sl-$L.stderr" "panicked"
  expect_eq "$L-tabs-4" "$(grep -c '|' "$V1_OUT/sl-$L-t0.txt" 2>/dev/null)" "4"
  local G=$L; [ "$L" = default ] && G=columns
  expect_eq "$L-split-line-geometry" "$(geom sl-$L-t0.txt $G)" "ok"
  expect_eq "$L-p1-right-top" "$(active sl-$L-t1.txt)" "*$p1"
  expect_eq "$L-p2-center-bottom" "$(active sl-$L-t2.txt)" "*$p2"
  expect_eq "$L-p3-left-top" "$(active sl-$L-t3.txt)" "*fa.sql"
}
one default fc.sql fb.sql   # 기본값 = 종전(열)
one columns fc.sql fb.sql
one rows    fa.sql fc.sql
one grid    fb.sql fc.sql
# 실행 중 바꾸기 = 즉시 반영(columns → rows → grid)
v1_home en
v1_gui sl-live "$OPEN,@after:1700:tabs.dump:$W/sl-single.txt,@after:3000:ui.click:$P1,@after:3300:tabs.dump:$W/sl-live-c.txt,@after:3600:config.set:editor.split_layout=rows,@after:4000:ui.click:$P1,@after:4300:tabs.dump:$W/sl-live-r.txt,@after:4600:config.set:editor.split_layout=grid,@after:5000:ui.click:$P1,@after:5300:tabs.dump:$W/sl-live-g.txt,$(EX 5800)" 25
expect_not "live-no-panic" "$V1_OUT/sl-live.stderr" "panicked"
expect_eq "live-columns" "$(active sl-live-c.txt)" "*fc.sql"
expect_eq "live-to-rows" "$(active sl-live-r.txt)" "*fa.sql"
expect_eq "live-grid-split-line" "$(geom sl-live-g.txt grid)" "ok"
expect_eq "single-has-no-split-line" "$(grep -c '^split=' "$V1_OUT/sl-single.txt" 2>/dev/null)" "0"
expect_eq "live-to-grid" "$(active sl-live-g.txt)" "*fb.sql"
# 설정 창 카드 순서 + CLI 순서 = split_max 바로 아래
v1_home en; v1_set "ui.prefs_advanced=on"
v1_gui sl-prefs "prefs.goto:editor.split_max,@after:3000:prefs.dump:$W/sl-prefs.txt,@after:3400:file.exit" 20
expect_eq "prefs-card-right-after-split-max" "$(tr -d '\r' < "$V1_OUT/sl-prefs.txt" 2>/dev/null | grep -A1 '^editor\.split_max$' | tail -1)" "editor.split_layout"
v1_cli config list all > "$V1_OUT/sl-config.txt" 2>/dev/null
expect_eq "cli-right-after-split-max" "$(tr -d '\r' < "$V1_OUT/sl-config.txt" | grep -A1 '^editor\.split_max ' | tail -1 | awk '{print $1 " " $2}')" "editor.split_layout columns"
rm -f "$V1_OUT"/f[abc].sql
v1_done
