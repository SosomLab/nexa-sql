#!/usr/bin/env bash
# disk-check.sh — 개발 산출물 디스크 점검·정리(사용자 11-02 "개발에 사용된 폴더가 수십 GB를 차지하지 않도록 관리" · docs/61 §2-4 디스크 규칙).
#   11-02 사고: `target/debug` 121 GB(deps 62 + incremental 56) + 시험 산출물 수백 MB로 맥 디스크가 가득 차(ENOSPC) 두 세션의 셸이 멈췄다.
#   사용: scripts/disk-check.sh            # 점검만 — 볼륨 여유 · target/ 큰 폴더 · 지울 수 있는 것과 크기(dry-run)
#         scripts/disk-check.sh --prune    # 아래 "지워도 되는 것"을 실제로 삭제(빌드 캐시 본체·실기 exe·릴리스 판은 남긴다)
#         scripts/disk-check.sh --prune --cross   # + 교차 타깃 폴더(target/x86_64-*·aarch64-* · check-3os 전체 모드가 다시 만든다)
#   ★ 삭제는 매번 사용자에게 질문(11-02 결정 · 1분 무응답 = 미삭제로 두고 진행) — 기본은 dry-run · `--prune`은 사용자가 답한 뒤에만.
#   지울 후보(61 §2-4): ① 증분 컴파일 캐시 `target/*/incremental`(다음 빌드가 다시 만든다 · 빌드 1~2분 추가 · ★ 정기 점검 = 11-13 Windows에서
#      target/debug 330 GB(incremental 236 GB · 51만 파일)가 Debug 빌드를 느리게 한 원인으로 판단돼 전체 삭제 · 수십 GB면 정리 후보로 보고)
#     ② 시험·측정 산출물 폴더(`target/v*-*` · `target/t[0-9]*` · `func-check*` · `perf-*` · `capture-*` · `uicheck` · `ui[0-9]*` · `flick*` · `flush-*` ·
#        `textref` · `tmp` · `mac-tests-*` · `clipv1` · `code-health` · `*.log`) — 결론은 journal에 있으므로 폴더는 버려도 된다
#     ③ 세션 스크래치패드 캡처(PNG·BMP · /tmp/claude-*/…/scratchpad/cap)
#   남기는 것: `target/debug`(실기 Debug exe) · `target/release`·`target/lite`(Release lite 판) · `target/it`(통합 시험 전용 캐시 · 11-13) · `duckdb-download`(build.rs 다운로드 캐시) ·
#     `packaging`·`v130-bundle`·`rel0*`(릴리스 자산 작업본 · 릴리스 규칙) · `cargo clean`은 사용자 지시 때만(재빌드 10분+).
#   크기 집계에는 폴더마다 시간 상한이 있다(`DISK_CHECK_DU_SECS` · 기본 60초 · 12-27 Windows: target 집계 du가 25분 넘게 끝나지 않아 흐름이
#     멈췄다) — 넘으면 그 폴더는 `TIMEOUT`으로 적고 다음으로 간다(합계에는 0으로 · 줄 끝에 몇 개가 빠졌는지 적는다).
#   기준: 여유 < 20 GB = 경고 + 정리 권고 · 풀 테스트·릴리스 빌드·check-3os 전체 모드 전에는 여유 ≥ 30 GB 확인.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PRUNE=0; CROSS=0
for a in "$@"; do case $a in --prune) PRUNE=1;; --cross) CROSS=1;; -h|--help) sed -n '2,16p' "$0"; exit 0;; esac; done
hr() { echo "── $1"; }
. "$ROOT/scripts/lib/timeout.sh" 2>/dev/null || true   # GNU timeout이 없는 OS(macOS 기본)의 대역 함수
DU_SECS=${DISK_CHECK_DU_SECS:-60}; SKIPPED=0
# 폴더 하나의 크기(KB) — 시간 상한을 넘으면 빈 값.
dsz_kb() { timeout -s KILL "$DU_SECS" du -sk "$1" 2>/dev/null | cut -f1; }
human() { awk -v k="$1" 'BEGIN{ if (k >= 1048576) printf "%.1fG", k/1048576; else if (k >= 1024) printf "%.0fM", k/1024; else printf "%dK", k }'; }
free_gb() { df -Pk "$1" | awk 'NR==2{printf "%d", $4/1024/1024}'; }
hr "볼륨 여유"
df -h "$ROOT" | tail -1
FREE=$(free_gb "$ROOT")
[ "$FREE" -lt 20 ] && echo "⚠ 여유 ${FREE} GB < 20 GB — 정리 권고(--prune)" || echo "여유 ${FREE} GB"
T="$ROOT/target"
[ -d "$T" ] || { echo "target/ 없음"; exit 0; }
hr "target/ 큰 폴더(상위 12)"
for d in "$T"/*; do
  kb=$(dsz_kb "$d")
  if [ -n "$kb" ]; then printf '%s\t%s\t%s\n' "$kb" "$(human "$kb")" "${d#"$ROOT"/}"; else SKIPPED=$((SKIPPED + 1)); printf '%s\t%s\t%s\n' 999999999999 TIMEOUT "${d#"$ROOT"/}"; fi
done | sort -rn | head -12 | cut -f2-
for sib in nexa-ui nexa-license; do
  [ -d "$ROOT/../$sib/target" ] && { kb=$(dsz_kb "$ROOT/../$sib/target"); printf '%s\t../%s/target\n' "$([ -n "$kb" ] && human "$kb" || echo TIMEOUT)" "$sib"; }
done
# 지울 후보 모으기
cands=()
for d in "$T"/*/incremental "$T"/lite/*/incremental; do [ -d "$d" ] && cands+=("$d"); done
shopt -s nullglob
for p in "$T"/v[0-9]*-* "$T"/t[0-9]* "$T"/func-check* "$T"/perf-* "$T"/capture-* "$T"/uicheck "$T"/ui[0-9]* "$T"/flick* "$T"/flush-* \
         "$T"/textref "$T"/tmp "$T"/mac-tests-* "$T"/clipv1 "$T"/code-health "$T"/*.log; do
  case "$(basename "$p")" in v130-bundle) continue;; esac
  cands+=("$p")
done
if [ "$CROSS" = 1 ]; then for p in "$T"/x86_64-* "$T"/aarch64-*; do cands+=("$p"); done; fi
TMPC=/tmp; [ -d /private/tmp ] && TMPC=/private/tmp   # macOS = /tmp → /private/tmp 심볼릭 링크(같은 폴더를 두 번 세지 않는다)
for c in "$TMPC"/claude-*/*/*/scratchpad/cap; do [ -d "$c" ] && cands+=("$c"); done
shopt -u nullglob
hr "지울 수 있는 것($([ "$PRUNE" = 1 ] && echo '삭제' || echo 'dry-run · --prune으로 삭제'))"
total=0
for c in "${cands[@]}"; do
  [ -e "$c" ] || continue   # 글롭이 아닌 후보(uicheck · textref …)는 없어도 목록에 들어온다
  kb=$(dsz_kb "$c")
  if [ -n "$kb" ]; then total=$((total + kb)); printf '%7s  %s\n' "$(human "$kb")" "${c#"$ROOT"/}"; else SKIPPED=$((SKIPPED + 1)); printf '%7s  %s\n' TIMEOUT "${c#"$ROOT"/}"; fi
  [ "$PRUNE" = 1 ] && rm -rf "$c"
done
echo "합계 ≈ $((total / 1024 / 1024)) GB ($((total / 1024)) MB)$([ "$SKIPPED" -gt 0 ] && echo " · 시간 상한(${DU_SECS}초)으로 못 잰 후보 $SKIPPED개는 빠짐")"
[ "$PRUNE" = 1 ] && { hr "정리 뒤"; df -h "$ROOT" | tail -1; }
exit 0
