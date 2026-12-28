#!/usr/bin/env bash
# V1 ai-profile-switch — 없어진 프로필 이름을 든 세션이 보낼 때, 전환 안내가 **보낸 대화 화면**에 남는다(실기 12-28 FAIL 2 · T-586 후속).
#   헤드리스 · 격리 홈 · 모의 제공자(`NSQL_AI_MOCK=1` = 실제 호출 0 · 키 조회 앞에서 갈린다) · 입력 주입 0(세션 행 선택은 앱 안 `ui.click`).
#   A: 프로필 old-prof 로 한 차례 보냄(세션 이력에 profile=old-prof) → 프로필 파일을 new-prof 하나로 바꿈(old-prof 삭제와 같다)
#   B: 그 세션을 골라 다시 보냄 → 빈 폼 없이 new-prof 로 보내지고(이력 profile=new-prof) 대화 덤프에 안내 줄 `[note] Profile "old-prof" no longer exists …`
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; O=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/ps-*
v1_home en
v1_set "window.main_size=1400,800" "project.autosave=off"
mkdir -p "$V1_HOME/ai"; printf 'current=old-prof\n\nname=old-prof\nprovider=claude\n' > "$V1_HOME/ai/profiles.conf"
NSQL_AI_MOCK=1 v1_gui psA "@after:1500:windows.dump:$O/ps-w.txt,@after:2000:ai.open,@after:3500:ai.send:hello,@after:6000:ai.dump:$O/ps-a.txt,@after:6500:file.exit" 25
expect "a-first-turn-sent" "$V1_OUT/ps-a.txt" "[user] hello"
expect_not "a-no-switch-note-yet" "$V1_OUT/ps-a.txt" "no longer exists"
printf 'current=new-prof\n\nname=new-prof\nprovider=claude\n' > "$V1_HOME/ai/profiles.conf"
# 세션 행 좌표(배율 1 기준 120/208) → 실제 픽셀(tab-tooltip 과 같은 방식 · 덤프가 없으면 배율 1)
WPX=$(tr -d '\r' < "$V1_OUT/ps-w.txt" 2>/dev/null | sed -n 's/^.*\t\([0-9][0-9]*\)x[0-9][0-9]*\t.*$/\1/p' | sort -n | tail -1); WPX=${WPX:-1400}
xy() { echo "$(( $1 * WPX / 1400 ))/$(( $2 * WPX / 1400 ))"; }
NSQL_AI_MOCK=1 v1_gui psB "@after:2000:ai.open,@after:3500:ui.click:$(xy 120 208),@after:4500:ai.send:again,@after:7000:ai.dump:$O/ps-b.txt,@after:7500:file.exit" 25
expect "b-old-session-resumed" "$V1_OUT/ps-b.txt" "[user] hello"
expect "b-second-turn-sent" "$V1_OUT/ps-b.txt" "[user] again"
expect "b-switch-note-in-chat" "$V1_OUT/ps-b.txt" '[note] Profile "old-prof" no longer exists - sent with the current profile "new-prof"'
expect_eq "b-history-profile-moved" "$(grep -ho '"profile":"[a-z-]*"' "$V1_HOME"/ai/history/*.jsonl 2>/dev/null | sort -u | tr '\n' ' ')" '"profile":"new-prof" '
expect_eq "no-panic" "$(cat "$V1_OUT"/psA.stderr "$V1_OUT"/psB.stderr | grep -c 'panicked')" "0"
v1_done
