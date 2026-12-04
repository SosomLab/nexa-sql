#!/usr/bin/env bash
# V1 conn-env-confirm — 저장된 운영 프로필의 유형 내리기 2단 확인(T-357 G8 · docs/114 E4와 같은 길).
#   기동 명령 `conn.env:<프로필>:<유형>` = 접속 창 우클릭 메뉴의 유형 선택과 같은 길 · 판정 = 프로필 파일의 `env=` 줄.
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_cli conn add envp "postgres://u@h.invalid:5432/d" --no-prompt > "$V1_OUT/add.txt"
F=$(grep -l "^name=envp" "$V1_HOME"/profiles/*.conf 2>/dev/null | head -1)
prd() { v1_cli conn env envp prd > /dev/null; }
env_of() { grep "^env=" "$F" 2>/dev/null | head -1; }
prd; P=$(env_of)
v1_cli conn env envp dev > /dev/null; D=$(env_of)
[ -n "$P" ] && [ -n "$D" ] && [ "$P" != "$D" ] && v1_pass "cli-env-lines" || v1_failmsg "cli-env-lines" "prd='$P' dev='$D'"

# ① 한 번만 고름 = 무장만(저장 안 함)
prd; v1_gui once "conn.env:envp:dev,@after:1500:file.exit" 20
expect_eq "once-keeps-prd" "$(env_of)" "$P"
# ② 3초 안에 같은 항목을 다시 = 저장
prd; v1_gui twice "conn.env:envp:dev,@after:900:conn.env:envp:dev,@after:2500:file.exit" 20
expect_eq "twice-in-window-applies" "$(env_of)" "$D"
# ③ 3초가 지난 뒤 다시 = 다시 무장(저장 안 함)
prd; v1_gui late "conn.env:envp:dev,@after:4500:conn.env:envp:dev,@after:6000:file.exit" 25
expect_eq "late-keeps-prd" "$(env_of)" "$P"
# ④ 다른 유형으로 바꿔 고름 = 무장이 이어지지 않음
prd; v1_gui other "conn.env:envp:test,@after:900:conn.env:envp:dev,@after:2500:file.exit" 20
expect_eq "other-target-keeps-prd" "$(env_of)" "$P"
# ⑤ 토스트 [실행] = 바로 저장
prd; v1_gui force "conn.env:envp:dev,@after:900:profile.env_force:dev:envp,@after:2500:file.exit" 20
expect_eq "toast-run-applies" "$(env_of)" "$D"
# ⑥ 올리기 = 바로(지금 dev)
v1_gui up "conn.env:envp:prd,@after:1500:file.exit" 20
expect_eq "raise-is-immediate" "$(env_of)" "$P"
# ⑦ 운영이 아닌 유형 간 = 바로
v1_cli conn env envp test > /dev/null; T=$(env_of)
v1_gui side "conn.env:envp:dev,@after:1500:file.exit" 20
expect_eq "non-prod-is-immediate" "$(env_of)" "$D"
[ "$T" != "$D" ] && v1_pass "test-line-differs" || v1_failmsg "test-line-differs" "'$T'"
# ⑧ 설정 끔 = 바로
prd; v1_set "run.prod_confirm=off"
v1_gui off "conn.env:envp:dev,@after:1500:file.exit" 20
expect_eq "setting-off-is-immediate" "$(env_of)" "$D"
v1_done
