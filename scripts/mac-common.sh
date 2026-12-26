# mac-common.sh — 맥 성능 도구 공용(09-24 · linux-*.sh 이식 · `/proc` 대신 `ps`/`vmmap`). `source` 해서 쓴다.
# ★ T-464(11-01 mac V3 F): python3 기동이 160~270 ms(3.15)라 호출마다 그만큼 늦게 읽혔다 → 창 감지 루프(호출 2회/바퀴)의 값이 350~550 ms 계단으로
#   양자화(352/357 ↔ 549~599 양봉 = 회귀 아님 · 측정 자산). perl Time::HiRes = 10~20 ms(워밍 뒤). bash 3.2라 $EPOCHREALTIME 없음.
now_ms() { perl -MTime::HiRes=time -e 'printf "%d\n", time*1000' 2>/dev/null || python3 -c 'import time;print(int(time.time()*1000))'; }
# 누적 CPU(ms) — `ps -o time` = [[hh:]mm:]ss.cc
cpu_ms() { ps -o time= -p "$1" 2>/dev/null | awk -F'[:.]' '{n=NF; cs=$(n); s=$(n-1); m=(n>=3)?$(n-2):0; h=(n>=4)?$(n-3):0; printf "%d", ((h*3600+m*60+s)*100+cs)*10}'; }
rss_mb() { ps -o rss= -p "$1" 2>/dev/null | awk '{printf "%.1f", $1/1024}'; }
thr_n() { ps -M -p "$1" 2>/dev/null | awk 'NR>1' | wc -l | tr -d ' '; }
fd_n() { lsof -p "$1" 2>/dev/null | awk 'NR>1' | wc -l | tr -d ' '; }
# Physical footprint(MB · Windows Private에 가까운 값 · vmmap ≈ 0.5 s)
foot_mb() { vmmap --summary "$1" 2>/dev/null | awk '/Physical footprint:/{v=$3; if(v~/G$/){sub(/G/,"",v); printf "%.1f", v*1024} else if(v~/M$/){sub(/M/,"",v); printf "%.1f", v} else if(v~/K$/){sub(/K/,"",v); printf "%.1f", v/1024} else printf "%s", v; exit}'; }
med() { printf '%s\n' "$@" | sort -n | awk '{a[NR]=$1} END{print a[int((NR+1)/2)]}'; }
# ── perf.sh가 부르는 OS 조각(12-26 · perf.sh에서 그대로 옮김 · Windows 짝 = win-common.sh) ──
fsize() { stat -f %z "$1"; }
# 섹션(구간): `코드 상수 되감기 표` 바이트 — `size -m`의 Mach-O 섹션.
bin_sections() { size -m "$1" 2>/dev/null | awk '
  /Section __text:/ {t+=$3} /Section __const:/ {c+=$3} /Section __cstring:/ {c+=$3}
  /Section __eh_frame:/ {e+=$3} /Section __gcc_except_tab:/ {e+=$3} /Section __unwind_info:/ {e+=$3}
  END { printf "%d %d %d\n", t, c, e }'; }
busy_builds() { pgrep -fl 'cargo (build|test|clippy|check)|rustc ' 2>/dev/null | grep -vc "perf.sh"; }
running_apps() { pgrep -f "$1/target/(debug|release|lite/release)/nexa-sql" 2>/dev/null | wc -l | tr -d ' '; }
env_metrics() {
  local scale; scale=$(system_profiler SPDisplaysDataType 2>/dev/null | grep -c 'Retina')
  m env.display_retina "$([ "${scale:-0}" -gt 0 ] && echo 1 || echo 0)" flag
  # 기계 부하(1분 평균 × 100) — 판정하지 않는다. 시간 지표가 흔들렸을 때 원인을 가르는 데 쓴다.
  m env.load1_x100 "$(sysctl -n vm.loadavg 2>/dev/null | awk '{printf "%d", $2 * 100}')" count
}
