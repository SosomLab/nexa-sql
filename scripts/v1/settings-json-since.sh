#!/usr/bin/env bash
# V1 settings-json-since — settings.json 편집을 열어 둔 사이 앱에서 바꾼 키가, 파일 저장 때 옛 값으로 되돌아가지 않는다(12-31 · `import_json_since`).
#   격리 홈 · 헤드리스 · 접속 없음 · 입력 주입 0. `settings.json_editor=builtin`(편집기 탭으로 엶 · 외부 프로그램을 띄우지 않는다).
#   흐름 = ① `edit.settings_json`(내보내기 + 저장 감시 시작) ② 앱에서 키 X 변경(`config.set:grid.null_text=ZZ`)
#          ③ **바깥에서** 그 파일(`<홈>/settings.json` · 분류별로 겹친 JSON)의 다른 키 Y 만 고쳐 저장(`ui.click_guard_ms` 350 → 400 · 이 장면의 배경 셸이 sed 로 · 파일의 X 는 옛 값 그대로)
#          ④ 1초 감시가 반영 → 종료 뒤 설정: X = ZZ(유지) · Y = 400(적용).
. "$(dirname "$0")/../lib/v1.sh"
mkdir -p "$V1_OUT"; W=$(v1_m "$V1_OUT"); rm -f "$V1_OUT"/sj2-*
v1_home en
v1_set "settings.json_editor=builtin"
# 배경 셸: JSON 파일이 생기고 X 변경(4 s)이 지난 뒤(8 s) Y 만 고친다. 파일을 못 찾으면 표식만 남긴다.
( t0=$(date +%s); J=""
  while [ $(( $(date +%s) - t0 )) -lt 8 ] || [ -z "$J" ]; do
    [ $(( $(date +%s) - t0 )) -gt 20 ] && break
    [ -f "$V1_HOME/settings.json" ] && J="$V1_HOME/settings.json"; sleep 1
  done
  if [ -n "$J" ]; then
    grep -a '"null_text"\|"click_guard_ms"' "$J" | tr -d '\r' > "$V1_OUT/sj2-before.txt"
    sed -i 's/\("click_guard_ms": *\)350/\1400/' "$J"
    grep -a '"null_text"\|"click_guard_ms"' "$J" | tr -d '\r' > "$V1_OUT/sj2-after.txt"
  else echo nofile > "$V1_OUT/sj2-nofile.txt"; fi ) &
BG=$!
v1_gui sj2 "@after:1500:edit.settings_json,@after:3500:status.dump:$W/sj2-s0.txt,@after:4000:config.set:grid.null_text=ZZ,@after:13500:status.dump:$W/sj2-s1.txt,@after:13700:log.dump:$W/sj2-log.txt,@after:14000:file.exit,@after:14500:toolbar.pick:project.exit_skip" 40
wait $BG 2>/dev/null
expect_not no-panic "$V1_OUT/sj2.stderr" "panicked"
expect_eq "json-file-found-and-edited-outside" "$([ -f "$V1_OUT/sj2-nofile.txt" ] && echo nofile || echo ok)/$(grep -ac '400' "$V1_OUT/sj2-after.txt" 2>/dev/null)" "ok/1"
expect_eq "file-still-had-old-x-when-saved(파일의 X 는 ZZ 가 아님)" "$(grep -ac 'ZZ' "$V1_OUT/sj2-after.txt" 2>/dev/null)" "0"
expect_eq "x-changed-in-app-is-kept" "$(v1_cli config get grid.null_text | tr -d '\r' | tail -1 | grep -c 'ZZ')" "1"
expect_eq "y-edited-in-file-is-applied" "$(v1_cli config get ui.click_guard_ms | tr -d '\r' | tail -1 | grep -c '400')" "1"
echo "INFO $V1_NAME 저장 반영 뒤 상태줄 = $(head -1 "$V1_OUT/sj2-s1.txt" 2>/dev/null | tr -d '\r' | sed "s#$(v1_m "$V1_HOME")#<home>#g" | cut -c1-140)"
[ "$_v1_fail" = 0 ] && [ -z "$V1_KEEP" ] && rm -f "$V1_OUT"/sj2-*
v1_done
