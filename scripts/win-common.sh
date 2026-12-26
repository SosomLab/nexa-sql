# win-common.sh — Windows(Git Bash) 성능 도구 공용(12-26 · T-545 ③) — mac-common.sh와 **같은 함수 이름**. `source` 해서 쓴다.
#   측정 정의(docs/129 §3-7): foot_mb = **Private Bytes**(앱의 `mem.dump` footprint와 같은 값 · memstat.rs) · rss_mb = 워킹 셋 ·
#   cpu_ms = 커널 + 사용자 누적(OS 눈금 ≈15.6 ms) · 인자 PID는 셸의 `$!`(MSYS PID)라 /proc/<pid>/winpid로 Windows PID를 찾는다.
. "$(dirname "${BASH_SOURCE[0]}")/lib/pyhere.sh"; _pyhere_find
_WINPROC="$(cygpath -m "$(dirname "${BASH_SOURCE[0]}")/lib/win-proc.py")"
_wp() { "$NSQL_PYTHON" "$_WINPROC" "$@" </dev/null 2>/dev/null | tr -d '\r'; }
_wstat() { local p; p=$(cat "/proc/$1/winpid" 2>/dev/null) || return 1; _wp stat "$p"; }
# bash 5 = 시계 호출에 프로세스를 띄우지 않는다.
now_ms() { local t=${EPOCHREALTIME/[.,]/}; echo $((t / 1000)); }
cpu_ms() { _wstat "$1" | awk '{print $3}'; }
rss_mb() { _wstat "$1" | awk '{printf "%.1f", $2/1048576}'; }
thr_n() { _wstat "$1" | awk '{print $4}'; }
foot_mb() { _wstat "$1" | awk '{printf "%.1f", $1/1048576}'; }
med() { printf '%s\n' "$@" | sort -n | awk '{a[NR]=$1} END{print a[int((NR+1)/2)]}'; }
# Git Bash에는 bc가 없다 — mac-startup.sh · mac-leak.sh가 쓰는 한 줄 식(`<수>/1000`)만 대신한다.
command -v bc >/dev/null 2>&1 || bc() { local e; read -r e; awk "BEGIN{printf \"%.3f\", $e}"; }
# ── perf.sh가 부르는 OS 조각 ──
fsize() { stat -c %s "$1"; }
bin_sections() { _wp sections "$(cygpath -m "$1")"; }
busy_builds() { tasklist //NH //FO CSV 2>/dev/null | grep -ciE '^"(cargo|rustc)\.exe"'; }
running_apps() { ps -W 2>/dev/null | tr '\\' '/' | grep -ciE "$(cygpath -m "$1")/target/(debug|release|lite/release)/nexa-sql\.exe"; }
# macOS의 env.display_retina · env.load1_x100은 Windows에 대응하는 값이 없다 → 대신 2초 동안의 전체 CPU 사용률.
env_metrics() { m env.cpu_busy_pct "$(_wp busy 2)" pct; }
