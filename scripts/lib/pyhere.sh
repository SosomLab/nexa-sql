# scripts/lib/pyhere.sh — 스크립트 안의 파이썬 본문을 **파일로** 실행한다(source 전용 · 3-OS · 12-26).
#   이유 = Windows의 `python3`는 pyenv-win .bat 래퍼라 표준 입력으로 넘긴 본문(`python3 - <<PY`)이 깨지거나 대화형 REPL로 떠
#   끝없이 출력할 수 있다(12-13 사고 · 전역 규칙 §4 "표준 입력으로 스크립트를 넘기지 않는다").
#   사용: `pyhere <인자…> <<'PY'` … `PY` — 본문을 임시 파일(OS 임시 `nsql-py-*`)에 쓰고 실제 실행 파일로 돌린 뒤 지운다 · 종료 코드 그대로 ·
#   본문에서 `sys.argv[1:]` = 인자(`python3 - 인자…`와 같다) · 파이썬의 표준 입력은 비어 있다.
#   인터프리터(mac-bulk-e2e.sh와 같은 순서): `NSQL_PYTHON`(실행 파일 경로) → Windows = `pyenv which python` → `py -3` → `python` · 그 밖 = python3 → python.
_pyhere_find() {
  [ -n "${NSQL_PYTHON:-}" ] && return 0
  local p=""
  case "$(uname -s 2>/dev/null)" in
    MINGW*|MSYS*|CYGWIN*)
      p=$(pyenv which python 2>/dev/null </dev/null | tr -d '\r' | head -1) || p=""
      if [ -z "$p" ] || [ ! -f "$p" ]; then p=$(py -3 -c 'import sys;print(sys.executable)' 2>/dev/null </dev/null | tr -d '\r' | head -1) || p=""; fi
      [ -n "$p" ] && [ -f "$p" ] || p=python;;
    *) p=$(command -v python3 || command -v python) || p=python3;;
  esac
  export NSQL_PYTHON="$p"   # 한 번만 찾는다(pyenv 호출이 느리다)
}
pyhere() {
  local d f rc=0
  d=$(mktemp -d "${TMPDIR:-${TEMP:-/tmp}}/nsql-py-XXXXXX") || return 1
  f="$d/body.py"; cat > "$f"
  _pyhere_find
  PYTHONUTF8=1 "$NSQL_PYTHON" "$(cygpath -m "$f" 2>/dev/null || echo "$f")" "$@" </dev/null || rc=$?
  rm -rf "$d"
  return $rc
}
