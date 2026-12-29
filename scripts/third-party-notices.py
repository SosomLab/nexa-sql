#!/usr/bin/env python3
"""THIRD-PARTY-NOTICES 초안 — `cargo metadata`의 라이선스 목록(표준 라이브러리만 · PIL 등 외부 모듈 0).

사용:  python3 scripts/third-party-notices.py <출력 파일> [--manifest-path Cargo.toml]
       (bash 래퍼 = scripts/third-party-notices.sh · PowerShell은 이 파일을 직접 부른다)

무엇을 담나
- 워크스페이스 멤버(nsql-*·nexa-sql)는 제외. 형제 저장소 nexa-ui(path 의존)는 "SosomLab 자체 크레이트" 절에 따로 적는다.
- 나머지 = 제3자 crate: 이름 · 버전 · 라이선스(SPDX 식) · 저장소 URL. 라이선스 전문은 담지 않는다 —
  전문 동봉·금지 라이선스 게이트는 T-10(cargo-deny)에서 잇는다. 이 초안은 "무엇을 썼는가"의 목록이다.
- 드라이버 어댑터의 예외 crate(DR-3)도 여기 그대로 드러난다(원장 docs/10 §3과 대조 가능).
"""
import json
import os
import subprocess
import sys
from collections import OrderedDict


def for_distribution(body: str) -> str:
    """저장소 NOTICE.md → 배포물에 싣는 글(T-320 · D-611 ⑤). 저장소 원문은 그대로 두고 여기서만 뺀다:
    - 머리 인용(첫 `## ` 앞의 `>` 줄) = 작업 폴더 · 내부 결정 메모(개발 PC 경로가 들어 있다)
    - `## 3.` 절(후속 점검 = 내부 할 일) — 다음 `## ` 앞까지
    상표 문구(§1) · 출처별 라이선스(§2) · devicon MIT 전문(§2-1 · D-539)은 그대로 남는다."""
    out, seen_h2, skip = [], False, False
    for line in body.split("\n"):
        if line.startswith("## "):
            seen_h2 = True
            skip = line.startswith("## 3.")
        if skip or (not seen_h2 and line.startswith(">")):
            continue
        if line == "" and out and out[-1] == "":
            continue
        out.append(line)
    return "\n".join(out).rstrip("\n")


def main() -> int:
    # 콘솔 인코딩과 무관하게 UTF-8로 찍는다 — Windows 러너 기본 cp1252가 한글 요약 줄에서 UnicodeEncodeError(v0.1.0 첫 릴리스 실행).
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    out = sys.argv[1]
    extra = sys.argv[2:]
    cmd = ["cargo", "metadata", "--format-version", "1", "--locked"] + extra
    meta = json.loads(subprocess.check_output(cmd))
    members = set(meta["workspace_members"])
    pkgs = {p["id"]: p for p in meta["packages"]}

    # 실제로 링크되는 것만: resolve 그래프에서 워크스페이스 멤버가 닿는 노드(dev-dependency 제외는 하지 않는다 — 초안).
    resolve = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen = set()
    stack = list(members)
    while stack:
        pid = stack.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in resolve.get(pid, {}).get("deps", []):
            # dev-dependency만인 간선은 배포 산출물에 링크되지 않는다.
            kinds = {k.get("kind") for k in dep.get("dep_kinds", [])}
            if kinds and kinds <= {"dev"}:
                continue
            stack.append(dep["pkg"])

    own, third = OrderedDict(), OrderedDict()
    for pid in sorted(seen, key=lambda i: (pkgs[i]["name"], pkgs[i]["version"])):
        p = pkgs[pid]
        if pid in members:
            continue
        row = (p["name"], p["version"], p.get("license") or p.get("license_file") or "(unspecified)", p.get("repository") or "")
        # path 의존(source == None)이면서 멤버가 아니면 형제 저장소(nexa-ui) 크레이트.
        (own if p.get("source") is None else third)[pid] = row

    lines = [
        "THIRD-PARTY NOTICES - Nexa SQL",
        "",
        "Nexa SQL itself is licensed under PolyForm Noncommercial 1.0.0 (see LICENSE.md). This file lists the",
        "third-party Rust crates statically linked into the binaries together with their SPDX license",
        "identifiers. The list is generated from `cargo metadata` (pinned by Cargo.lock) by",
        "scripts/third-party-notices.py.",
        "",
        "== SosomLab crates (sibling repositories, path dependencies) ==",
    ]
    for name, ver, lic, repo in own.values():
        lines.append(f"  {name} {ver}  [{lic}]  {repo}")
    lines += ["", f"== Third-party crates ({len(third)}) ==", ""]
    for name, ver, lic, repo in third.values():
        lines.append(f"  {name} {ver}  [{lic}]  {repo}")
    # 라이선스별 집계 — 정책 검토(NC와 양립 · copyleft 유무)를 한눈에.
    tally = OrderedDict()
    for _, _, lic, _ in third.values():
        tally[lic] = tally.get(lic, 0) + 1
    lines += ["", "== Count by license =="]
    for lic, n in sorted(tally.items(), key=lambda kv: -kv[1]):
        lines.append(f"  {n:4d}  {lic}")
    lines.append("")
    # ★ 정적으로 동봉한 네이티브 라이브러리(D-362 · 10-25): crate 목록에는 래퍼 crate만 보이므로 C 라이브러리 자체의 라이선스를 따로 적는다.
    #   unixODBC = LGPL-2.1-or-later · Linux/macOS의 nsql-driver-odbc(앱 내장 + 확장 cdylib)에 `odbc-sys vendored-unix-odbc`로 정적 링크 ·
    #   §6 재링크 요건 = 이 저장소의 소스 공개(github.com/SosomLab/nexa-sql)로 충족. Windows는 인박스 odbc32.dll(동봉 없음).
    lines += [
        "== Bundled native libraries (statically linked) ==",
        "",
        "  unixODBC (Driver Manager)  [LGPL-2.1-or-later]  https://www.unixodbc.org/",
        "    Linked statically into nsql-driver-odbc on Linux and macOS via the odbc-sys crate",
        "    (feature vendored-unix-odbc, crate unix-odbc). Not used on Windows (inbox odbc32.dll).",
        "    Source of the combined work is available at https://github.com/SosomLab/nexa-sql,",
        "    which satisfies LGPL section 6 (relinking). The unixODBC source and license text:",
        "    https://github.com/lurcher/unixODBC/blob/master/COPYING",
        "",
    ]
    # DBMS 로고(내장 PNG) 출처·라이선스·상표 고지 — 저장소의 NOTICE.md를 싣는다(T-277 · devicon MIT 고지 포함 · 머리 인용과 §3 후속 점검은 배포물에서 뺀다 = `for_distribution` · D-611 ⑤).
    notice = os.path.join(meta["workspace_root"], "crates", "nexa-sql", "assets", "dbms", "NOTICE.md")
    if os.path.isfile(notice):
        with open(notice, encoding="utf-8") as f:
            body = for_distribution(f.read().rstrip("\n"))
        lines += ["== DBMS logos (crates/nexa-sql/assets/dbms/NOTICE.md) ==", "", body, ""]
    else:
        print(f"경고: DBMS 로고 고지 없음 — {notice}", file=sys.stderr)
    # UI 아이콘 글리프(Material Symbols Apache-2.0 · Fluent UI System Icons MIT · 자체 도형) 고지 — 저장소의 NOTICE.md를 그대로(D-285 · 10-13).
    icons = os.path.join(meta["workspace_root"], "crates", "nexa-sql", "assets", "icons", "NOTICE.md")
    if os.path.isfile(icons):
        with open(icons, encoding="utf-8") as f:
            body = f.read().rstrip("\n")
        lines += ["== UI icons (crates/nexa-sql/assets/icons/NOTICE.md) ==", "", body, ""]
    else:
        print(f"경고: UI 아이콘 고지 없음 — {icons}", file=sys.stderr)
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines))
    print(f"{out}: 제3자 {len(third)}개 · 자체 {len(own)}개")
    return 0


if __name__ == "__main__":
    sys.exit(main())
