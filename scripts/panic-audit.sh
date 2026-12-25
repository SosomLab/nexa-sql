#!/usr/bin/env bash
# panic-audit.sh — 패닉 부류 정적 감사(12-22 · Windows 저장 중 종료 = `t[..6]` 문자 경계 패닉 뒤 · 사용자 "기본적인 오류 전체 점검").
#   평소 게이트가 아니다(형식 검사를 늘리지 않는다) — 요청 때 · 릴리스 전에 한 번 돌려 **새로 생긴 자리만** 본다.
#   ① 타입을 아는 검사 = clippy 제한 lint를 이 실행에만 켠다(시험 코드 제외 = --lib --bins)
#      string_slice(문자열을 바이트 위치로 자름 = 문자 경계 패닉) · expect_used · panic · unreachable · todo · unimplemented
#   ② clippy에 없는 부류 = grep(시험 모듈 제외): `clamp(lo, hi)`(lo > hi 패닉) · String 경계 메서드(split_at · truncate ·
#      insert_str · replace_range · split_off) · 나눗셈 0은 잡지 않는다(소음)
#   확인을 마친 자리는 같은 줄 또는 바로 윗줄에 `// boundary-ok: <이유>`(①의 string_slice · ②) → 다음 실행부터 "확인됨"으로 빠진다.
# 사용:
#   scripts/panic-audit.sh [--target <triple>] [--out <폴더>] [--only clippy|grep]
#   결과 = target/panic-audit/<시각>/summary.txt(부류 × 크레이트 건수 · 확인됨 제외) + hits.tsv(부류 · 파일:줄 · 원문 한 줄)
#   종료 코드 = 0(감사는 판정하지 않는다 · 건수만 보고)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
. "$ROOT/scripts/lib/pyhere.sh"
TARGET=""; OUT=""; ONLY=""
while [ $# -gt 0 ]; do case "$1" in
  --target) TARGET=$2; shift 2;; --out) OUT=$2; shift 2;; --only) ONLY=$2; shift 2;;
  -h|--help) sed -n '2,14p' "$0"; exit 0;; *) echo "알 수 없는 인자: $1"; exit 2;; esac; done
STAMP=$(date +%Y%m%d-%H%M%S); OUT="${OUT:-$ROOT/target/panic-audit/$STAMP}"; mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
LINTS=(string_slice expect_used panic unreachable todo unimplemented)
WARGS=(); for l in "${LINTS[@]}"; do WARGS+=(-W "clippy::$l"); done
TARGS=(); [ -n "$TARGET" ] && TARGS=(--target "$TARGET")
if [ "$ONLY" != grep ]; then
  for ws in "$ROOT" "$ROOT/../nexa-ui"; do
    name=$(basename "$(cd "$ws" && pwd)")
    EXC=(); [ "$name" = nexa-sql ] && EXC=(--exclude nsql-driver-duckdb)
    echo "[panic-audit] clippy $name ${TARGET:-host}" >&2
    (cd "$ws" && cargo clippy --workspace ${EXC[@]+"${EXC[@]}"} --lib --bins ${TARGS[@]+"${TARGS[@]}"} --message-format=json -- "${WARGS[@]}" \
      > "$OUT/clippy-$name.json" 2> "$OUT/clippy-$name.err") || echo "[panic-audit] clippy $name 실패 — $OUT/clippy-$name.err" >&2
  done
fi
pyhere "$ROOT" "$OUT" "$ONLY" <<'PY'
import json, os, re, sys, collections
root, out, only = sys.argv[1], sys.argv[2], sys.argv[3]
top = os.path.dirname(root)
def rel(p): return os.path.relpath(p, top).replace(os.sep, '/')  # Windows도 `/` = 크레이트별 집계 · 출력이 3-OS 같게
hits = {}  # (kind, path, line) -> text
def ok_marked(lines, i):  # i = 0-based
    return any('boundary-ok:' in lines[j] for j in (i, i - 1) if 0 <= j < len(lines))
cache = {}
def src(path):
    if path not in cache:
        try: cache[path] = open(path, encoding='utf-8', errors='replace').read().split('\n')
        except OSError: cache[path] = []
    return cache[path]
wanted = {'clippy::' + l for l in 'string_slice expect_used panic unreachable todo unimplemented'.split()}
if only != 'grep':
    for name in ('nexa-sql', 'nexa-ui'):
        f = os.path.join(out, f'clippy-{name}.json')
        if not os.path.isfile(f): continue
        ws = os.path.join(top, name)
        for ln in open(f, encoding='utf-8', errors='replace'):
            try: m = json.loads(ln)
            except ValueError: continue
            msg = m.get('message') or {}
            code = (msg.get('code') or {}).get('code')
            if code not in wanted: continue
            sp = next((s for s in msg.get('spans', []) if s.get('is_primary')), None)
            if not sp: continue
            p = sp['file_name']; p = p if os.path.isabs(p) else os.path.normpath(os.path.join(ws, p))
            L = src(p); i = sp['line_start'] - 1
            hits[(code[8:], rel(p), i + 1)] = L[i].strip() if i < len(L) else ''
if only != 'clippy':
    pats = [('clamp', re.compile(r'\.clamp\(')),
            ('str_boundary_fn', re.compile(r'\.(split_at|truncate|insert_str|replace_range|split_off)\('))]
    lit_clamp = re.compile(r'\.clamp\(\s*-?[\d._]+(?:e-?\d+)?(?:[a-z]\w*)?\s*,\s*-?[\d._]+(?:e-?\d+)?(?:[a-z]\w*)?\s*\)')
    for name in ('nexa-sql', 'nexa-ui'):
        for dp, dn, fn in os.walk(os.path.join(top, name, 'crates')):
            dn[:] = [d for d in dn if d not in ('target', 'tests', 'benches', 'examples')]
            for f in fn:
                if not f.endswith('.rs'): continue
                p = os.path.join(dp, f); L = src(p)
                for i, t in enumerate(L):
                    if t.startswith('#[cfg(test)]') or re.match(r'^(pub(\(crate\))? )?mod \w*tests?\b', t): break  # 파일 끝의 시험 모듈
                    s = t.strip()
                    if s.startswith('//'): continue
                    for kind, rx in pats:
                        if not rx.search(t): continue
                        if kind == 'clamp' and lit_clamp.search(t): continue  # 두 끝이 모두 상수
                        hits[(kind, rel(p), i + 1)] = s
rows, done = [], 0
for (kind, p, line), text in sorted(hits.items()):
    L = src(os.path.join(top, p))
    if ok_marked(L, line - 1): done += 1; continue
    rows.append((kind, p, line, text))
with open(os.path.join(out, 'hits.tsv'), 'w', encoding='utf-8') as w:
    for kind, p, line, text in rows: w.write(f'{kind}\t{p}:{line}\t{text[:200]}\n')
def crate(p):
    a = p.split('/'); return a[2] if len(a) > 2 and a[1] == 'crates' else a[0]
tab = collections.defaultdict(collections.Counter)
for kind, p, _, _ in rows: tab[kind][crate(p)] += 1
with open(os.path.join(out, 'summary.txt'), 'w', encoding='utf-8') as w:
    w.write(f'# panic-audit · 남은 자리 {len(rows)} · 확인됨(boundary-ok) {done}\n\n| 부류 | 건수 | 크레이트별(많은 순) |\n|---|---|---|\n')
    for kind in sorted(tab, key=lambda k: -sum(tab[k].values())):
        w.write(f'| {kind} | {sum(tab[kind].values())} | ' + ' · '.join(f'{c} {n}' for c, n in tab[kind].most_common(12)) + ' |\n')
print(open(os.path.join(out, 'summary.txt'), encoding='utf-8').read())
PY
echo "[panic-audit] $OUT/summary.txt · hits.tsv" >&2
