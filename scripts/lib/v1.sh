# scripts/lib/v1.sh — 헤드리스 V1 시나리오 공용 조각(source 전용 · 사용자 11-21 "형식화된 Flow · Blackbox 입력 → 출력" · D-491).
#   시나리오(`scripts/v1/<이름>.sh`)는 이 조각을 읽고: 격리 홈 만들기 → 기동 명령/CLI 실행 → **덤프 문자열 대조**(expect) → 정리.
#   판정 줄 = `PASS <이름> <검사>` / `FAIL <이름> <검사> :: <근거 한 줄>` · 시나리오 종료 코드 = FAIL 수.
#   규칙: 키·마우스 주입 0 · 포커스 탈취 0(NSQL_NO_ACTIVATE) · 실제 설정 폴더는 읽기만(프로필 사본) · 산출 = $V1_OUT(verify.sh가 준 폴더) ·
#   캡처는 기본으로 남기지 않는다(V1_KEEP_CAPTURE=1이거나 실패일 때만) · 실서버가 필요한 시나리오는 프로필 이름을 env로 받는다(익명화).
# 필요한 env: V1_ROOT(저장소) · V1_OUT(산출 폴더) · V1_EXE(nexa-sql) · V1_NSQL(nsql) — verify.sh가 채운다(단독 실행 때 기본값).
# 화면이 없으면(DISPLAY · WAYLAND_DISPLAY 둘 다 빔 = ssh · cron · CI) 시나리오를 가상 화면(Xvfb) 아래에서 다시 실행한다 — 화면이 있으면 그대로 ·
#   끝나면 자기가 띄운 Xvfb만 내린다(lib/xvfb.sh · T-524 ③ · 11-29). 그래서 시나리오는 이 조각을 **첫 명령**으로 읽는다(앞의 명령은 두 번 돈다).
export MSYS2_ENV_CONV_EXCL="${MSYS2_ENV_CONV_EXCL:+$MSYS2_ENV_CONV_EXCL;}NSQL_STARTUP_CMD"   # Git Bash 가 기동 명령 값(`a:b:c`)을 경로 목록으로 보고 `;` 로 바꿔 넘기지 않게(T-596 · 12-30)
NSQL_XVFB_IF_NO_DISPLAY=1; . "$(dirname "${BASH_SOURCE[0]}")/xvfb.sh"; unset NSQL_XVFB_IF_NO_DISPLAY
# GNU `timeout`이 없는 OS(macOS 기본) = 대역 함수(lib/timeout.sh) — 없으면 v1_gui가 "timeout: command not found"(127)로 앱을 못 띄운다(11-30 맥 첫 실행).
. "$(dirname "${BASH_SOURCE[0]}")/timeout.sh"
# 파이썬 본문은 표준 입력이 아니라 파일로 실행한다(`pyhere 인자… <<'PY'`).
. "$(dirname "${BASH_SOURCE[0]}")/pyhere.sh"
V1_ROOT="${V1_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)}"
V1_OUT="${V1_OUT:-$V1_ROOT/target/v1-run}"
case "$(uname -s 2>/dev/null)" in MINGW*|MSYS*|CYGWIN*) _EXE_SUF=.exe;; *) _EXE_SUF=;; esac
V1_EXE="${V1_EXE:-$V1_ROOT/target/debug/nexa-sql$_EXE_SUF}"
V1_NSQL="${V1_NSQL:-$V1_ROOT/target/debug/nsql$_EXE_SUF}"
V1_NAME="${V1_NAME:-$(basename "${0%.sh}")}"
mkdir -p "$V1_OUT"
_v1_fail=0
# 이번 실행의 시작 표식 — 끝의 `[stall]` 집계가 이 뒤에 쓰인 stderr만 세게(공용 `target/v1-run`에는 앞 시나리오 파일이 남는다 · 12-20).
_V1_MARK="$V1_OUT/.v1-start-$$"; : > "$_V1_MARK"
v1_m() { cygpath -m "$1" 2>/dev/null || echo "$1"; }
v1_pass() { echo "PASS $V1_NAME $1"; }
v1_failmsg() { echo "FAIL $V1_NAME $1 :: $2"; _v1_fail=$((_v1_fail + 1)); }

# 격리 홈 — <lang en|ko> [copy-profiles 0|1]. 프로필 사본이 든 홈은 v1_done에서 즉시 지운다.
v1_home() {
  # 앞 홈은 지우고 새로(한 시나리오가 여러 번 부르면 v1_done은 마지막 것만 지운다 — 11-29 toolbar-side 3개 잔류)
  [ -n "${V1_HOME:-}" ] && [ -d "$V1_HOME" ] && rm -rf "${V1_HOME:?}"
  V1_HOME=$(mktemp -d "${TEMP:-/tmp}/nsql-v1-XXXX")
  # project.ask_path_vars=off — 프로젝트를 열 때 경로 변수 창이 저절로 뜨지 않게(T-172 ① · 그 창을 보는 시나리오만 켠다).
  printf 'ui.lang=%s\ndemo.prompted=on\nexplorer.details=off\nproject.ask_path_vars=off\n' "${1:-en}" > "$V1_HOME/settings.conf"
  if [ "${2:-0}" = 1 ]; then
    # 실제 설정 폴더 = Windows %APPDATA% · macOS ~/Library/Application Support · 그 밖 ~/.config(11-30 맥: .config로 보면 프로필 사본이 빔)
    local base="${APPDATA:-$HOME/.config}"; [ -z "${APPDATA:-}" ] && [ "$(uname -s 2>/dev/null)" = Darwin ] && base="$HOME/Library/Application Support"
    local P="${NSQL_REAL_HOME:-$base/nexa-sql}"
    cp -R "$P/profiles" "$V1_HOME/" 2>/dev/null; cp "$P/device.key" "$V1_HOME/" 2>/dev/null; cp -R "$P/drivers" "$V1_HOME/" 2>/dev/null
  fi
  export NSQL_HOME="$V1_HOME"
}
v1_set() { printf '%s\n' "$@" >> "$V1_HOME/settings.conf"; }   # 설정 줄 추가(`key=value`)

# GUI 헤드리스 1회 — <태그> <기동 명령 목록(쉼표)> [초 상한 · 기본 25] [인자…]. 끝에 file.exit를 붙여 두는 것은 호출자 몫.
v1_gui() {
  local tag=$1 cmd=$2 lim=${3:-25}; shift 3 2>/dev/null || shift $#
  NSQL_HEADLESS=1 NSQL_NO_ACTIVATE=1 NSQL_STARTUP_CMD="$cmd" timeout -s KILL "$lim" "$V1_EXE" "$@" > "$V1_OUT/$tag.stdout" 2> "$V1_OUT/$tag.stderr"
  echo $? > "$V1_OUT/$tag.exit"
}
# 창 배율 — `ui.click:x/y` 류의 좌표는 **실제 픽셀**이라 배율 1 기준 고정값은 100 % 가 아닌 화면(원격 접속 · 고배율 모니터)에서 과녁을 벗어난다
#   (12-30: 새벽 100 % → 저녁 150 % 에서 탭 클릭이 전부 빗나감). `v1_scale` = 앱을 한 번 띄워 `ui.scale:<파일>` 로 배율을 받아 V1_SCALE 에 둔다
#   (한 시나리오에 한 번 · 격리 홈이 없으면 만든다 · 못 읽으면 1). `v1_xy <x> <y>` = 배율 1 기준 좌표 → 실제 픽셀 `X/Y`. 덤프가 준 rect 는 이미 실제 픽셀이니 곱하지 않는다.
v1_scale() {
  [ -n "${V1_SCALE:-}" ] && return 0
  [ -n "${V1_HOME:-}" ] || v1_home en
  rm -f "$V1_OUT/.v1-scale.txt"
  v1_gui .v1-scale "@after:800:ui.scale:$(v1_m "$V1_OUT")/.v1-scale.txt,@after:1000:file.exit,@after:1500:toolbar.pick:project.exit_skip" 20
  V1_SCALE=$(tr -d '\r\n ' < "$V1_OUT/.v1-scale.txt" 2>/dev/null); case "$V1_SCALE" in ''|*[!0-9.]*) V1_SCALE=1;; esac
  rm -f "$V1_OUT/.v1-scale.txt" "$V1_OUT"/.v1-scale.std* "$V1_OUT/.v1-scale.exit"
  echo "INFO $V1_NAME 창 배율 $V1_SCALE"
}
v1_xy() { v1_scale; awk -v x="$1" -v y="$2" -v s="$V1_SCALE" 'BEGIN { printf "%d/%d", x * s + 0.5, y * s + 0.5 }'; }
v1_cli() { "$V1_NSQL" "$@" </dev/null 2>&1; }

# 대조 — <검사 이름> <파일> <기대 문자열(grep -F)>  /  없어야 하는 것은 expect_not.
expect() { if grep -qF -- "$3" "$2" 2>/dev/null; then v1_pass "$1"; else v1_failmsg "$1" "'$3' 없음 · $(head -c 160 "$2" 2>/dev/null | tr '\n' ' ')"; fi; }
expect_not() { if grep -qF -- "$3" "$2" 2>/dev/null; then v1_failmsg "$1" "'$3' 있음"; else v1_pass "$1"; fi; }
# 경로가 든 문자열 대조 — Windows는 같은 경로가 `\`(앱이 정규화한 값) · `/`(넣은 값) · `\\`(JSON)로 섞여 나오므로 양쪽을 `/`로 맞춘 뒤 본다.
#   맥 · Linux는 `\`가 이름에 쓸 수 있는 글자라 바꾸지 않는다(expect · expect_not과 같다).
v1_slash() { case "$_EXE_SUF" in .exe) sed 's#\\\\*#/#g';; *) cat;; esac; }
_v1_has_path() { [ -f "$1" ] && v1_slash < "$1" | grep -F -- "$(printf '%s' "$2" | v1_slash)" >/dev/null; }
expect_path() { if _v1_has_path "$2" "$3"; then v1_pass "$1"; else v1_failmsg "$1" "'$3' 없음 · $(head -c 160 "$2" 2>/dev/null | tr '\n' ' ')"; fi; }
expect_not_path() { if _v1_has_path "$2" "$3"; then v1_failmsg "$1" "'$3' 있음"; else v1_pass "$1"; fi; }
expect_eq() { if [ "$2" = "$3" ]; then v1_pass "$1"; else v1_failmsg "$1" "기대 '$3' · 실제 '$2'"; fi; }
# 화면 좌표(px) 비교 — 글자 폭이 정수가 아닌 글꼴(Linux ≈ 7.4 px)에서는 누적 x가 반올림돼 같은 폭이 1 px 달라진다 → ±$4(기본 1)까지 같다고 본다.
expect_near() { local d=$(( $2 - $3 )); [ "$d" -lt 0 ] && d=$(( -d )); if [ "$d" -le "${4:-1}" ]; then v1_pass "$1"; else v1_failmsg "$1" "기대 '$3'(±${4:-1}) · 실제 '$2'"; fi; }

# 실서버 시나리오 문턱 — <env 이름…>: 비어 있으면 SKIP(종료 0 · 판정 불가 표시).
v1_need_env() { local e; for e in "$@"; do if [ -z "${!e:-}" ]; then echo "SKIP $V1_NAME env $e 없음(실서버 프로필 이름은 env로 · 익명화)"; rm -f "$_V1_MARK"; exit 0; fi; done; }

# 끝 — 격리 홈 삭제 · `[stall]` 요약 · 종료 코드 = FAIL 수.
v1_done() {
  [ -n "${V1_HOME:-}" ] && rm -rf "$V1_HOME"
  # 이번 실행이 쓴 stderr만(시작 표식보다 새 파일) — 종전에는 폴더 전체를 세어 다른 시나리오의 묵은 줄이 경고로 나왔다.
  local s; s=$(find "$V1_OUT" -maxdepth 1 -name '*.stderr' -newer "$_V1_MARK" -exec cat {} + 2>/dev/null | grep -c "\[stall\]")
  rm -f "$_V1_MARK"
  [ "${s:-0}" -gt 0 ] && echo "WARN $V1_NAME [stall] ${s}줄"
  exit $_v1_fail
}
