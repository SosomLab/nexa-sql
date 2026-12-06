#!/usr/bin/env bash
# target-prune.sh — 빌드 폴더(`target/<폴더>/debug/deps`)에 쌓인 **묵은 오브젝트 파일**(`*.rcgu.o`)을 지운다.
#   왜(12-07 · T-561 · docs/129): 증분 빌드가 남기는 `.rcgu.o`가 지워지지 않고 쌓인다(며칠 = 수십만 개). 컴파일러는 크레이트마다
#   이 폴더를 훑으므로 파일이 많을수록 **모든 크레이트의 컴파일이 느려진다** — 측정 폴더 `target/perf-build` 실측: 31만 9천 개일 때
#   코어 증분 빌드 21~27 s → 묵은 파일을 걷은 뒤 10.7 s(새 폴더 9.9~11.6 s와 같음). 코드가 아니라 폴더가 느렸다.
#   사용: scripts/target-prune.sh                  # dry-run — 폴더별 파일 수 · 지울 수만 보인다
#         scripts/target-prune.sh --apply          # 실제 삭제
#         scripts/target-prune.sh --days 0         # 보존 기간(기본 2일 · 0 = 전부 — 다음 빌드가 필요한 것만 다시 만든다)
#         scripts/target-prune.sh --only debug     # 폴더 하나만(debug = 기본 빌드 폴더 · it · perf-build … · 기본 = 전부)
#   지우는 것 = `debug/deps` 바로 아래의 `*.rcgu.o`뿐(rlib · rmeta · 실행 파일 · 증분 캐시는 건드리지 않는다).
#   영향 = 지운 오브젝트를 쓰던 실행 파일은 다시 빌드하기 전까지 디버거 · 역추적의 줄 정보가 빠질 수 있다(macOS 분리 디버그 정보).
#          보존 기간 안의 파일은 남기므로 방금 만든 실행 파일은 그대로다. 3-OS 공통(bash · find).
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APPLY=0; DAYS=2; ONLY=""
while [ $# -gt 0 ]; do case $1 in --apply) APPLY=1;; --days) DAYS=${2:-2}; shift;; --only) ONLY=${2:-}; shift;; -h|--help) sed -n '2,13p' "$0"; exit 0;; esac; shift; done
age=(); [ "$DAYS" -gt 0 ] 2>/dev/null && age=(-mtime "+$((DAYS - 1))")
tot=0; del=0
for d in "$ROOT/target" "$ROOT"/target/*/; do
  d=${d%/}; deps="$d/debug/deps"; [ -d "$deps" ] || continue
  # 기본 빌드 폴더(`target` 자신 = `target/debug/deps`)의 이름은 `debug`로 부른다.
  name=${d#"$ROOT"/target}; name=${name#/}; [ -z "$name" ] && name=debug
  [ -n "$ONLY" ] && [ "$name" != "$ONLY" ] && continue
  all=$(find "$deps" -maxdepth 1 -name '*.rcgu.o' | wc -l | tr -d ' ')
  old=$(find "$deps" -maxdepth 1 -name '*.rcgu.o' ${age[@]+"${age[@]}"} | wc -l | tr -d ' ')
  tot=$((tot + all)); del=$((del + old))
  [ "$all" -gt 0 ] && printf '%-34s 오브젝트 %7d개 · 지울 것 %7d개\n' "$name" "$all" "$old"
  if [ "$APPLY" = 1 ] && [ "$old" -gt 0 ]; then
    find "$deps" -maxdepth 1 -name '*.rcgu.o' ${age[@]+"${age[@]}"} -delete
  fi
done
if [ "$APPLY" = 1 ]; then echo "★ 삭제 ${del}개(전체 ${tot}개 중 · 보존 ${DAYS}일)"; else echo "후보 ${del}개(전체 ${tot}개 중 · 보존 ${DAYS}일) — 지우려면 --apply"; fi
