#!/usr/bin/env bash
# V1 conn-env-confirm — 저장된 운영 프로필의 유형 내리기 확인(T-357 G8 · T-570 = 접속 창 안의 확인 띠 · docs/114 E4와 같은 길).
#   기동 명령 `conn.env:<프로필>:<유형>` = 접속 창 우클릭 메뉴의 유형 선택과 같은 길 · `conn.save_env:` = 폼 [저장] 길 ·
#   `conn.env_confirm` = 띠의 [변경] · `conn.env_cancel` = [취소] · `conn.env_dump:<파일>` = 띠 상태 · 판정 = 프로필 파일의 `env=` 줄.
. "$(dirname "$0")/../lib/v1.sh"
v1_home en
v1_cli conn add envp "postgres://u@h.invalid:5432/d" --no-prompt > "$V1_OUT/add.txt"
F=$(grep -l "^name=envp" "$V1_HOME"/profiles/*.conf 2>/dev/null | head -1)
W=$(v1_m "$V1_OUT")
prd() { v1_cli conn env envp prd > /dev/null; }
env_of() { grep "^env=" "$F" 2>/dev/null | head -1; }
prd; P=$(env_of)
v1_cli conn env envp dev > /dev/null; D=$(env_of)
[ -n "$P" ] && [ -n "$D" ] && [ "$P" != "$D" ] && v1_pass "cli-env-lines" || v1_failmsg "cli-env-lines" "prd='$P' dev='$D'"
O="@after:800:conn.toggle"

# ① 고르기만 = 띠만 뜬다(저장 안 함 · 포커스 = [취소])
prd; v1_gui once "$O,@after:1500:conn.env:envp:dev,@after:2200:conn.env_dump:$W/once.txt,@after:2600:file.exit" 20
expect_eq "once-keeps-prd" "$(env_of)" "$P"
expect_eq "once-band" "$(cat "$V1_OUT/once.txt" 2>/dev/null)" "env_arm=envp|cur=prod|to=dev|save=false|focus=cancel"
# ② 띠의 [변경] = 저장 · 띠 걷힘
prd; v1_gui apply "$O,@after:1500:conn.env:envp:dev,@after:2200:conn.env_confirm,@after:2800:conn.env_dump:$W/apply.txt,@after:3200:file.exit" 20
expect_eq "confirm-applies" "$(env_of)" "$D"
expect_eq "confirm-band-gone" "$(cat "$V1_OUT/apply.txt" 2>/dev/null)" "env_arm=none"
# ③ 띠의 [취소] = 그대로
prd; v1_gui cancel "$O,@after:1500:conn.env:envp:dev,@after:2200:conn.env_cancel,@after:2800:conn.env_dump:$W/cancel.txt,@after:3200:file.exit" 20
expect_eq "cancel-keeps-prd" "$(env_of)" "$P"
expect_eq "cancel-band-gone" "$(cat "$V1_OUT/cancel.txt" 2>/dev/null)" "env_arm=none"
# ④ 만료(login.delete_confirm_ms) = 그대로 · 띠 걷힘 · 같은 항목을 다시 골라도 저장되지 않는다(다시 띠)
prd; v1_set "login.delete_confirm_ms=1500"
v1_gui expire "$O,@after:1500:conn.env:envp:dev,@after:4500:conn.env_dump:$W/expire.txt,@after:4800:conn.env:envp:dev,@after:5300:conn.env_dump:$W/again.txt,@after:5700:file.exit" 25
expect_eq "expire-keeps-prd" "$(env_of)" "$P"
expect_eq "expire-band-gone" "$(cat "$V1_OUT/expire.txt" 2>/dev/null)" "env_arm=none"
expect_eq "reselect-arms-again" "$(cat "$V1_OUT/again.txt" 2>/dev/null)" "env_arm=envp|cur=prod|to=dev|save=false|focus=cancel"
v1_set "login.delete_confirm_ms=5000"
# ⑤ 폼 [저장]으로 내리기 = 같은 띠(저장 안 함) → [변경] = 저장
prd; v1_gui save1 "$O,@after:1500:conn.save_env:envp:dev,@after:2400:conn.env_dump:$W/save1.txt,@after:2800:file.exit" 20
expect_eq "form-save-keeps-prd" "$(env_of)" "$P"
expect_eq "form-save-band" "$(cat "$V1_OUT/save1.txt" 2>/dev/null)" "env_arm=envp|cur=prod|to=dev|save=true|focus=cancel"
prd; v1_gui save2 "$O,@after:1500:conn.save_env:envp:dev,@after:2400:conn.env_confirm,@after:3200:file.exit" 20
expect_eq "form-save-confirm-applies" "$(env_of)" "$D"
# ⑥ 올리기 = 바로(지금 dev)
v1_gui up "$O,@after:1500:conn.env:envp:prd,@after:2200:conn.env_dump:$W/up.txt,@after:2600:file.exit" 20
expect_eq "raise-is-immediate" "$(env_of)" "$P"
expect_eq "raise-no-band" "$(cat "$V1_OUT/up.txt" 2>/dev/null)" "env_arm=none"
# ⑦ 운영이 아닌 유형 간 = 바로
v1_cli conn env envp test > /dev/null; T=$(env_of)
v1_gui side "$O,@after:1500:conn.env:envp:dev,@after:2600:file.exit" 20
expect_eq "non-prod-is-immediate" "$(env_of)" "$D"
[ "$T" != "$D" ] && v1_pass "test-line-differs" || v1_failmsg "test-line-differs" "'$T'"
# ⑧ 설정 끔 = 바로(메뉴 · 폼 저장)
prd; v1_set "run.prod_confirm=off"
v1_gui off "$O,@after:1500:conn.env:envp:dev,@after:2600:file.exit" 20
expect_eq "setting-off-is-immediate" "$(env_of)" "$D"
prd; v1_gui offsave "$O,@after:1500:conn.save_env:envp:dev,@after:2800:file.exit" 20
expect_eq "setting-off-form-save-immediate" "$(env_of)" "$D"
v1_done
