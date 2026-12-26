#!/usr/bin/env bash
# V1 tab-tooltip — 편집기 탭 툴팁이 프레임 간격 깨움 없이도 제때 뜨고 사라진다(T-578 C4 · 12-27).
#   앱 안 포인터 사건 `ui.move:x/y`(OS 커서는 건드리지 않는다) + 주 창 캡처. 툴팁 상태를 내는 덤프가 없어 **카드 영역의 픽셀 차**로 판정한다:
#   캡처 PNG는 압축하지 않은 RGB(행 = 1 + 폭×3 바이트)라 `cmp -l`의 바이트 위치 → 행으로 바꿔 세로 100~170(배율 1 · 탭 줄 바로 아래)만 센다.
#   배율이 1이 아니거나 캡처 형식이 바뀌면 SKIP한다(파일 크기로 확인).
#   시각(ms): 탭 둘(`file.new` 1500) · 기준 2500 · 첫 탭 위로 3000 · ① 3500(0.5초 = 아직 없음) · ② 4500(1.5초 = 카드) ·
#     같은 탭 안에서 조금 이동 4600 · ②b 5200(카드 유지) · 탭 밖 5300 · ③ 5800(사라짐) · 둘째 탭 5900 · ④ 7400(새 카드).
#   깨움 횟수 자체는 `scripts/perf-wakes.sh`가 잰다(여기서는 `perf.counts`로 머무는 3초의 깨움이 프레임 간격이 아님만 본다 = t1).
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_set "window.main_size=1400,900" "project.autosave=off"
O=$(v1_m "$V1_OUT")
rm -f "$V1_OUT"/tt-*.png "$V1_OUT"/tt-c*.txt
v1_gui tt "@after:1500:file.new,@after:2500:capture:$O/tt-base.png,@after:3000:ui.move:365/80,@after:3500:capture:$O/tt-1.png,@after:4500:capture:$O/tt-2.png,@after:4600:ui.move:375/82,@after:5200:capture:$O/tt-2b.png,@after:5300:ui.move:700/400,@after:5800:capture:$O/tt-3.png,@after:5900:ui.move:470/80,@after:7400:capture:$O/tt-4.png,@after:7800:file.exit,@after:8200:toolbar.pick:project.exit_skip" 30
expect_eq "no-panic" "$(grep -c 'panicked' "$V1_OUT/tt.stderr")" "0"
SZ=$(wc -c < "$V1_OUT/tt-base.png" 2>/dev/null | tr -d ' ')
if [ -z "$SZ" ]; then
  v1_failmsg "captures-written" "tt-base.png 없음"
elif [ "$SZ" -lt 3780900 ] || [ "$SZ" -gt 3783000 ]; then
  echo "SKIP $V1_NAME 캡처가 1400×900 비압축 RGB가 아님(크기 $SZ · 배율 1이 아니거나 형식이 바뀜)"
else
  v1_pass "captures-written"
  band() { cmp -l "$V1_OUT/tt-$1.png" "$V1_OUT/tt-$2.png" 2>/dev/null | awk '{r=int(($1-60)/4201); if(r>=100 && r<170) n++} END{print n+0}'; }
  D1=$(band base 1); D2=$(band 1 2); D2B=$(band 2 2b); D3=$(band base 3); D4=$(band 3 4); D24=$(band 2 4)
  echo "INFO $V1_NAME 카드 영역 차(바이트) 기준↔①=$D1 · ①↔②=$D2 · ②↔②b=$D2B · 기준↔③=$D3 · ③↔④=$D4 · ②↔④=$D24"
  expect_eq "not-yet-at-0.5s" "$D1" "0"
  if [ "$D2" -ge 2000 ]; then v1_pass "shown-at-1.5s"; else v1_failmsg "shown-at-1.5s" "카드 영역 차 $D2(기대 ≥ 2000)"; fi
  expect_eq "kept-on-move-inside-tab" "$D2B" "0"
  expect_eq "gone-after-leave" "$D3" "0"
  if [ "$D4" -ge 2000 ]; then v1_pass "shown-on-other-tab"; else v1_failmsg "shown-on-other-tab" "카드 영역 차 $D4(기대 ≥ 2000)"; fi
  if [ "$D24" -ge 500 ]; then v1_pass "other-tab-card-differs"; else v1_failmsg "other-tab-card-differs" "②↔④ 차 $D24(기대 ≥ 500 · 다른 탭의 카드)"; fi
fi
# t1 — 탭 위 3초의 깨움이 프레임 간격(≈180)이 아니다: 유휴 대비 넉넉히 60 이하.
v1_gui tw "@after:4000:perf.counts:$O/tt-c0.txt,@after:4010:ui.move:365/80,@after:7010:perf.counts:$O/tt-c1.txt,@after:7500:file.exit" 30
W0=$(sed -n 's/.*wakes=\([0-9]*\).*/\1/p' "$V1_OUT/tt-c0.txt" 2>/dev/null); W1=$(sed -n 's/.*wakes=\([0-9]*\).*/\1/p' "$V1_OUT/tt-c1.txt" 2>/dev/null)
if [ -n "$W0" ] && [ -n "$W1" ]; then
  echo "INFO $V1_NAME 탭 위 3초 wakes +$((W1 - W0))"
  if [ $((W1 - W0)) -le 60 ]; then v1_pass "hover-wakes-not-per-frame"; else v1_failmsg "hover-wakes-not-per-frame" "wakes +$((W1 - W0))(기대 ≤ 60 · 종전 ≈190)"; fi
else
  v1_failmsg "hover-wakes-not-per-frame" "perf.counts 덤프 없음"
fi
[ "${V1_KEEP_CAPTURE:-0}" = 1 ] || [ "$_v1_fail" -gt 0 ] || rm -f "$V1_OUT"/tt-*.png
v1_done
