#!/usr/bin/env bash
# wiki-publish.sh — `docs/wiki/*.md` + `docs/wiki/images/`를 GitHub 위키 저장소(nexa-sql.wiki)로 올린다(T-169 · 09-22).
#   원본은 저장소의 docs/wiki/(Home.md = 목차) · 위키 저장소는 형제 폴더 ../_wiki/nexa-sql.wiki에 clone/pull · 바뀐 것만 커밋.
#   push는 사용자가 명시적으로 부를 때만(기본 = 위키 사본에 로컬 커밋까지 · `--push`를 주면 push).
# 사용: bash scripts/wiki-publish.sh --diff [--full]   # 게시 전 확인 = 원격과의 차이만(--full = 본문까지)
#       bash scripts/wiki-publish.sh [--push]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$ROOT/docs/wiki"
DEST="$ROOT/../_wiki/nexa-sql.wiki"
REMOTE="git@kiros33.github.com:SosomLab/nexa-sql.wiki.git"   # SSH 별칭(CLAUDE.md)
# 차이만 보기(T-506 · 12-26): 임시 색인에 원격 판을 읽고 docs/wiki를 얹어 견준다 — 위키 사본의 파일 · 색인 · 커밋은 그대로 · 커밋 · push 없음.
case "${1:-}" in
  ""|--push) ;;
  --diff)
    [ -d "$DEST/.git" ] || { echo "위키 사본 없음: git clone $REMOTE \"$DEST\"" >&2; exit 2; }
    git -C "$DEST" fetch -q origin
    UP="$(git -C "$DEST" rev-parse --abbrev-ref '@{upstream}')"
    GD="$(git -C "$DEST" rev-parse --absolute-git-dir)"
    export GIT_INDEX_FILE="$GD/nsql-wiki-diff.index"
    trap 'rm -f "$GIT_INDEX_FILE"' EXIT
    cd "$SRC"
    w() { git --git-dir="$GD" --work-tree="$SRC" -c core.safecrlf=false -c core.quotepath=false --no-pager "$@"; }
    w read-tree "$UP"
    w add --ignore-removal -- '*.md' images
    echo "wiki: 원격 $UP $(w log -1 --format='%h %cs' "$UP") → docs/wiki"
    if w diff --cached --quiet "$UP"; then echo "wiki: 변경 없음"; else w diff --cached --no-renames --stat=100 --compact-summary "$UP"; fi
    # 게시는 지우지 않는다 = 이름을 바꾸거나 뺀 쪽은 원격에 남는다.
    w ls-tree -r --name-only "$UP" | while IFS= read -r f; do [ -e "$f" ] || echo "원격에만 있음(남음): $f"; done
    if [ "${2:-}" = "--full" ]; then w diff --cached --no-renames "$UP" -- '*.md'; fi
    echo "wiki: 차이만 봄(커밋 · push 없음)"; exit 0;;
  *) echo "모르는 인자: $1 (--diff [--full] | --push)" >&2; exit 2;;
esac
if [ ! -d "$DEST/.git" ]; then
  mkdir -p "$(dirname "$DEST")"
  git clone "$REMOTE" "$DEST"
else
  git -C "$DEST" pull --ff-only
fi
cp "$SRC"/*.md "$DEST"/
if [ -d "$SRC/images" ]; then mkdir -p "$DEST/images"; cp -r "$SRC/images/." "$DEST/images/" 2>/dev/null || true; fi
git -C "$DEST" add -A
if git -C "$DEST" diff --cached --quiet; then echo "wiki: 변경 없음"; exit 0; fi
git -C "$DEST" commit -q -m "wiki: sync from docs/wiki ($(git -C "$ROOT" rev-parse --short HEAD))"
echo "wiki: 커밋 $(git -C "$DEST" rev-parse --short HEAD)"
if [ "${1:-}" = "--push" ]; then git -C "$DEST" push origin HEAD; echo "wiki: push 완료"; else echo "wiki: push 생략(--push)"; fi
