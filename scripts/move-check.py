#!/usr/bin/env python3
r"""move-check.py — 순수 이동(Extract Function) 대조(T-583 · docs/93 P5·P7). 외부 패키지 0 · 재실행 가능.

분리 전(기준 = git 태그/커밋)과 후(작업 사본)의 대상 파일에서 **공백 · 들여쓰기 · 줄바꿈을 뺀 문장 조각**의 다중집합을 견줘
사라진 조각 · 새로 생긴 조각을 낸다. 함수 머리 · 호출 줄 · `return true/false` · T-583 주석처럼 이동에 따르는 것만 허용하고
그 밖의 차이가 0이면 통과(종료 코드 0).

  python scripts/move-check.py --base <태그> --old <전 경로>... --new <후 경로>... [--allow-new <정규식>]... [--allow-gone <정규식>]...
  (--new 를 생략하면 --old 와 같은 경로 · 경로는 저장소 뿌리 기준 · 전 파일이 여럿/후 파일이 여럿이면 이어 붙여 견준다)

조각 = 코드에서 공백을 모두 지우고 `;` `{` `}` `=>` 에서 자른 것(닫는 괄호 앞 쉼표 · 조각 앞뒤 쉼표는 지운다 = rustfmt가
들여쓰기 깊이에 따라 줄을 다시 접어도 같다). 주석 줄(`//`로 시작)은 줄 단위로 따로 견준다.
⚠ 문자열 리터럴 안의 공백 차이는 보지 못한다 — 여러 줄 문자열은 `--bytes <문자열 조각>`으로 전/후에 같은 바이트가 있는지 따로 본다.

이동하면서 **이름의 꼴만 바뀌는** 경우(T-246 · 지역 변수 → 풀어 받은 참조 `*suspect` · `&mut runner` → `runner` · `st.` · `io.`):
  --strip <정규식>        공백을 지운 코드에서 전/후 **양쪽 모두** 이 정규식에 맞는 글을 지운 뒤 견준다(여러 번 줄 수 있다).
                          예: --strip '(&mut|&|\*)(?=(runner|suspect|last_ok|broken_told|active_spec|active_ep)\b)' --strip '\b(st|io)\.'
                          ⚠ 지운 글은 대조되지 않는다 — 정규식은 이동에 따르는 꼴만 좁게 잡는다(요약 줄에 지운 횟수를 전/후로 낸다).
  --allow-comment <정규식>       새로 생긴 주석 줄 허용(기본 = T-583 · `//!`).
  --allow-gone-comment <정규식>  사라진 주석 줄 허용(기본 = 없음).
"""
import argparse
import collections
import io
import re
import subprocess
import sys

ALLOW_NEW = [
    r"^(#\[allow\(clippy::too_many_arguments\)\])?fncmd_\w+\(.*\)->bool$",  # T-246 갈래 함수 머리
    r"^(#\[allow\(clippy::too_many_arguments\)\])?(pub(\([a-z]+\))?)?fn\w+\(&mutself.*\)(->bool)?$",  # 새 함수 머리
    r"^(if)?(!)?self\.\w+\([\w,&.]*\)(\|\|self\.\w+\([\w,&.]*\))*$",  # 호출 줄(if self.x(id) · self.on_x(a,b))
    r"^letmutchanged=(false|self\.\w+\(\))$",
    r"^changed\|=self\.\w+\([\w,&.]*\)$",
    r"^(let\w+=)?self\.\w+\([\w,&.]*\)$",
    r"^return(true|false|changed)?$",
    r"^(true|false|changed|\w+)$",  # 꼬리 식
    r"^implApp$",
    r"^usecrate::\*$",
    r"^usesuper::\*$",
    r"^mod\w+$",
    r"^#\[allow\(clippy::too_many_arguments\)\]$",
]
ALLOW_GONE = [
    r"^return$",
    r"^continue$",
]
ALLOW_NEW_COMMENT = [r"T-583", r"^//!"]


def norm_code(text, strips=()):
    code, comments = [], []
    for line in text.splitlines():
        s = line.strip()
        if not s:
            continue
        if s.startswith("//"):
            comments.append(s)
        else:
            code.append(s)
    flat = re.sub(r"\s+", "", "".join(code))
    stripped = 0
    for pat in strips:
        flat, n = re.subn(pat, "", flat)
        stripped += n
    flat = re.sub(r",([)\]}>])", r"\1", flat)  # `>` = 여러 줄 제네릭 인자의 끝 쉼표(rustfmt가 한 줄로 접으면 사라진다)
    chunks = []
    # `=> self.x(a),다음 패턴` — 갈래 본문이 호출 한 줄로 접히면 `;`가 없다 → `),` 뒤가 경로(`Enum::`)면 거기서도 자른다(전/후 같은 규칙).
    flat = re.sub(r"\),(?=[A-Z]\w*::)", ");", flat)
    for c in re.split(r"[;{}]|=>", flat):
        c = c.strip(",")
        if c:
            chunks.append(c)
    return collections.Counter(chunks), collections.Counter(comments), stripped


def git_show(base, path):
    r = subprocess.run(["git", "show", "%s:%s" % (base, path)], capture_output=True)
    if r.returncode != 0:
        sys.exit("git show 실패: %s:%s" % (base, path))
    return r.stdout.decode("utf-8")


def read(path):
    with io.open(path, "r", encoding="utf-8", newline="") as f:
        return f.read()


def split_allowed(items, pats):
    ok, bad = [], []
    for s, n in sorted(items.items()):
        (ok if any(re.search(p, s) for p in pats) else bad).append((s, n))
    return ok, bad


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True)
    ap.add_argument("--old", nargs="+", required=True)
    ap.add_argument("--new", nargs="*")
    ap.add_argument("--allow-new", action="append", default=[])
    ap.add_argument("--allow-gone", action="append", default=[])
    ap.add_argument("--strip", action="append", default=[], help="전/후 양쪽의 공백 지운 코드에서 지울 정규식(이름의 꼴 변화)")
    ap.add_argument("--allow-comment", action="append", default=[])
    ap.add_argument("--allow-gone-comment", action="append", default=[])
    ap.add_argument("--bytes", action="append", default=[], help="전/후에 같은 횟수로 있어야 하는 바이트 조각(\\n \\t 풀어 씀)")
    ap.add_argument("-v", action="store_true")
    a = ap.parse_args()
    try:
        sys.stdout.reconfigure(encoding="utf-8")
    except Exception:
        pass
    old = "\n".join(git_show(a.base, p) for p in a.old)
    new = "\n".join(read(p) for p in (a.new or a.old))
    oc, om, o_strip = norm_code(old, a.strip)
    nc, nm, n_strip = norm_code(new, a.strip)
    gone, born = oc - nc, nc - oc
    gone_m, born_m = om - nm, nm - om
    g_ok, g_bad = split_allowed(gone, ALLOW_GONE + a.allow_gone)
    b_ok, b_bad = split_allowed(born, ALLOW_NEW + a.allow_new)
    bm_ok, bm_bad = split_allowed(born_m, ALLOW_NEW_COMMENT + a.allow_comment)
    _, gm_bad = split_allowed(gone_m, a.allow_gone_comment)
    byte_bad = []
    for raw in a.bytes:
        frag = raw.encode("utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8")
        co, cn = old.replace("\r\n", "\n").count(frag), new.replace("\r\n", "\n").count(frag)
        if co != cn or co == 0:
            byte_bad.append((raw, co, cn))
    cnt = lambda xs: sum(n for _, n in xs)
    print(
        "move-check: 코드 사라짐 %d(허용 %d) · 새 조각 %d(허용 %d) · 주석 사라짐 %d · 새 주석 %d(허용 %d) · 바이트 조각 %d개 중 불일치 %d"
        % (cnt(g_ok) + cnt(g_bad), cnt(g_ok), cnt(b_ok) + cnt(b_bad), cnt(b_ok), cnt(gm_bad), cnt(bm_ok) + cnt(bm_bad), cnt(bm_ok), len(a.bytes), len(byte_bad))
    )
    if a.strip:
        print("strip: 전 %d곳 · 후 %d곳 지움(대조에서 빠짐)" % (o_strip, n_strip))
    for title, xs in (("허용 밖 사라진 코드", g_bad), ("허용 밖 새 코드", b_bad), ("사라진 주석", gm_bad), ("허용 밖 새 주석", bm_bad)):
        if xs:
            print("## %s (%d)" % (title, cnt(xs)))
            for s, n in xs[:60]:
                print("  x%d %s" % (n, s[:220]))
    for raw, co, cn in byte_bad:
        print("## 바이트 조각 불일치: %r 전 %d · 후 %d" % (raw[:60], co, cn))
    if a.v:
        for title, xs in (("허용된 사라진 코드", g_ok), ("허용된 새 코드", b_ok)):
            print("## %s (%d)" % (title, cnt(xs)))
            for s, n in xs:
                print("  x%d %s" % (n, s[:160]))
    bad = g_bad or b_bad or gm_bad or bm_bad or byte_bad
    print("RESULT: %s" % ("FAIL" if bad else "PASS"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
