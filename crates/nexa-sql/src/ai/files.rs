//! ★ AI 파일 도구의 순수 부분(사용자 12-06 "편집 탭을 거치지 않고 백그라운드 파일 I/O로") — 경로 해석 · 범위 검사 ·
//! 글 읽기 · 부분 치환. 탭 · 포커스 · 화면은 여기서 건드리지 않는다(호스트 = `App::ai_exec_tool`).
//!
//! 안전 경계: 쓰기는 **기준 폴더 안**에만(모드별 = 프로젝트 파일 폴더 · 폴더 모드의 폴더 · 파일 모드의 그 파일 폴더) ·
//! `..`로 빠져나가는 경로 · 심볼릭 링크로 밖을 가리키는 경로 · `.git` 안은 거절 · UTF-8 글만 · 크기 상한.

use std::path::{Component, Path, PathBuf};

/// 한 번에 돌려주는 글의 상한(바이트) — 넘으면 줄 범위로 나눠 읽게 한다.
pub(crate) const READ_MAX: usize = 256 * 1024;
/// 쓰기 한 번의 상한(바이트).
pub(crate) const WRITE_MAX: usize = 1024 * 1024;
/// 읽을 수 있는 파일 크기 상한(바이트) — 줄 범위를 줘도 이보다 큰 파일은 열지 않는다.
pub(crate) const FILE_MAX: u64 = 8 * 1024 * 1024;

/// 탭으로 열어 고치는 것이 본질인 파일(= SQL 편집 도구의 대상)인가 — 그 밖은 "직접 편집 탭에서 수정"이 꺼져 있으면
/// 탭으로 열지 않고 파일 도구로 다룬다.
pub(crate) fn is_sql_path(p: &Path) -> bool {
    const EXTS: [&str; 8] = ["sql", "pls", "plb", "pks", "pkb", "prc", "fnc", "trg"];
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// `..` · `.`을 글자 수준에서 걷는다(파일 시스템을 보지 않음) — 루트 위로 올라가면 `None`.
fn lexical(p: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for c in p.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => out.push(c.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if depth == 0 {
                    return None;
                }
                out.pop();
                depth -= 1;
            }
            Component::Normal(s) => {
                out.push(s);
                depth += 1;
            }
        }
    }
    Some(out)
}

/// 실제로 있는 가장 깊은 조상을 정규화한 경로 + 나머지(아직 없는 폴더 · 파일) — 심볼릭 링크로 밖을 가리키는지 보는 데 쓴다.
fn real_path(p: &Path) -> PathBuf {
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = p.to_path_buf();
    loop {
        if let Ok(c) = cur.canonicalize() {
            let mut out = c;
            for r in rest.iter().rev() {
                out.push(r);
            }
            return out;
        }
        match (cur.file_name().map(|s| s.to_os_string()), cur.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                cur = parent.to_path_buf();
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// 도구가 준 경로 → 기준 폴더 안의 절대 경로. 상대 경로는 기준 폴더 아래 · 절대 경로는 기준 폴더 안일 때만.
pub(crate) fn resolve(base: &Path, raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("path is empty".into());
    }
    let given = Path::new(raw);
    let joined = if given.is_absolute() {
        given.to_path_buf()
    } else {
        base.join(given)
    };
    let outside = || {
        format!(
            "path is outside the base folder {} - file tools only work under it",
            base.display()
        )
    };
    let Some(path) = lexical(&joined) else {
        return Err(outside());
    };
    let Some(base_lex) = lexical(base) else {
        return Err(outside());
    };
    if !path.starts_with(&base_lex) || path == base_lex {
        return Err(outside());
    }
    // 심볼릭 링크로 밖을 가리키면 거절(있는 조상까지 정규화해 다시 본다).
    let real = real_path(&path);
    let real_base = real_path(&base_lex);
    if !real.starts_with(&real_base) {
        return Err(outside());
    }
    // `.git` 안 = 글자 그대로의 경로와 **정규화한 실제 경로** 둘 다 본다 — Windows의 8.3 짧은 이름(`GIT~1`) · 링크로
    // 닿는 경우는 실제 경로에서만 드러난다.
    let rel = path.strip_prefix(&base_lex).unwrap_or(&path);
    let real_rel = real.strip_prefix(&real_base).unwrap_or(&real);
    if in_git(rel) || in_git(real_rel) {
        return Err("paths inside .git are not written or read by file tools".into());
    }
    Ok(path)
}

/// 경로 조각이 `.git` 폴더를 가리키는가 — Win32는 이름 끝의 점 · 공백을 떼고(`.git.` · `.git `) `:` 뒤를 스트림 이름으로
/// 읽으므로(`.git::$INDEX_ALLOCATION`) 그 꼴도 같은 폴더다. 다른 OS에서는 별개 이름이지만 막는 쪽이 안전하다.
fn is_git_name(name: &std::ffi::OsStr) -> bool {
    let s = name.to_string_lossy();
    s.split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches(['.', ' '])
        .eq_ignore_ascii_case(".git")
}

fn in_git(rel: &Path) -> bool {
    rel.components()
        .any(|c| matches!(c, Component::Normal(s) if is_git_name(s)))
}

/// 기준 폴더에 대한 상대 표기(`/` 구분) — 화면 · 도구 결과용.
pub(crate) fn rel_text(base: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// 바이트 → 글(UTF-8만 · BOM은 걷어 돌려주고 있었는지 알린다).
pub(crate) fn decode(bytes: &[u8]) -> Result<(String, bool), String> {
    let (body, bom) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(b) => (b, true),
        None => (bytes, false),
    };
    if body.contains(&0) {
        return Err("binary file (not text)".into());
    }
    std::str::from_utf8(body)
        .map(|s| (s.to_string(), bom))
        .map_err(|_| "not UTF-8 text - open it in an editor tab to choose the encoding".into())
}

/// 글 → 디스크 바이트: 원래 파일의 줄 끝(CRLF) · BOM을 따른다.
pub(crate) fn encode(text: &str, crlf: bool, bom: bool) -> Vec<u8> {
    let lf = text.replace("\r\n", "\n");
    let body = if crlf { lf.replace('\n', "\r\n") } else { lf };
    let mut out = Vec::with_capacity(body.len() + 3);
    if bom {
        out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    out.extend_from_slice(body.as_bytes());
    out
}

/// 줄 범위(1부터 · 양끝 포함 · 0 = 끝까지)로 자른 글과 전체 줄 수. 상한을 넘으면 오류(범위를 좁히라고 알린다).
pub(crate) fn slice_lines(text: &str, from: usize, to: usize) -> Result<(String, usize), String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let total = lines.len();
    let a = from.max(1);
    let b = if to == 0 { total } else { to.min(total) };
    if a > total || a > b {
        return Err(format!(
            "line range {a}..{b} is outside the file ({total} lines)"
        ));
    }
    let out = lines[a - 1..b].join("\n");
    if out.len() > READ_MAX {
        return Err(format!(
            "that range is {} bytes (limit {READ_MAX}) - read a smaller from_line..to_line range ({total} lines in the file)",
            out.len()
        ));
    }
    Ok((out, total))
}

/// 부분 치환 계획 — `old`가 정확히 한 번(또는 `all`이면 한 번 이상) 있어야 한다. 돌려주는 것 = 새 글 · 바꾼 곳 수.
/// 줄 끝은 LF로 맞춰 견준다(파일이 CRLF여도 AI가 준 글은 LF라서).
pub(crate) fn plan_edit(
    text: &str,
    old: &str,
    new: &str,
    all: bool,
) -> Result<(String, usize), String> {
    let text = text.replace("\r\n", "\n");
    let old = old.replace("\r\n", "\n");
    let new = new.replace("\r\n", "\n");
    if old.is_empty() {
        return Err("old_text is empty (to create or replace a whole file use write_file)".into());
    }
    if old == new {
        return Err("old_text and new_text are the same".into());
    }
    let n = text.matches(&old).count();
    match n {
        0 => Err("old_text was not found in the file (it must match exactly, including spaces and line breaks - read_file first)".into()),
        1 => Ok((text.replacen(&old, &new, 1), 1)),
        _ if all => Ok((text.replace(&old, &new), n)),
        _ => Err(format!(
            "old_text occurs {n} times - add surrounding lines to make it unique, or set replace_all=true"
        )),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nsql-aifiles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }

    #[test]
    fn resolve_keeps_paths_inside_base() {
        let base = tmp("resolve");
        // 상대 경로 · 아직 없는 폴더 = 기준 폴더 아래.
        assert_eq!(
            resolve(&base, "docs/notes/a.md").unwrap(),
            base.join("docs").join("notes").join("a.md")
        );
        assert_eq!(resolve(&base, "./x/../y.md").unwrap(), base.join("y.md"));
        // 기준 폴더 안의 절대 경로는 허용.
        let abs = base.join("z.md");
        assert_eq!(resolve(&base, abs.to_str().unwrap()).unwrap(), abs);
        // 밖으로 나가는 것 · 기준 폴더 자신 · 빈 경로 · .git 안 = 거절.
        assert!(resolve(&base, "../out.md").is_err());
        assert!(resolve(&base, "a/../../out.md").is_err());
        assert!(resolve(&base, ".").is_err());
        assert!(resolve(&base, "  ").is_err());
        assert!(resolve(&base, ".git/config").is_err());
        assert!(resolve(&base, "sub/.GIT/hooks/x").is_err());
        // Win32가 `.git`과 같은 폴더로 푸는 꼴(끝의 점 · 공백 · 스트림 이름)도 거절 · 비슷한 이름의 파일은 허용.
        std::fs::create_dir_all(base.join(".git")).unwrap();
        assert!(resolve(&base, ".git./hooks/x").is_err());
        assert!(resolve(&base, ".git /hooks/x").is_err());
        assert!(resolve(&base, ".GIT.. ./config").is_err());
        assert!(resolve(&base, ".git::$INDEX_ALLOCATION/hooks/x").is_err());
        assert!(resolve(&base, "sub/.git:x/y").is_err());
        assert!(resolve(&base, ".gitignore").is_ok());
        assert!(resolve(&base, ".git.txt").is_ok());
        assert!(resolve(&base, "docs/.github/a.md").is_ok());
        let other = std::env::temp_dir().join("nsql-aifiles-elsewhere.md");
        assert!(resolve(&base, other.to_str().unwrap()).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_rejects_symlink_escape() {
        let base = tmp("symlink");
        let outside = tmp("symlink-out");
        std::os::unix::fs::symlink(&outside, base.join("link")).unwrap();
        assert!(resolve(&base, "link/a.md").is_err());
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn decode_encode_keep_bom_and_line_ends() {
        let (t, bom) = decode(b"\xEF\xBB\xBFa\r\nb").unwrap();
        assert!(bom);
        assert_eq!(t, "a\r\nb");
        assert!(decode(&[0xFF, 0xFE, 0x41]).is_err());
        assert!(decode(b"a\0b").is_err());
        assert_eq!(encode("a\nb", true, true), b"\xEF\xBB\xBFa\r\nb");
        // 이미 CRLF인 글을 다시 CRLF로 바꿔도 겹치지 않는다.
        assert_eq!(encode("a\r\nb", true, false), b"a\r\nb");
        assert_eq!(encode("a\r\nb", false, false), b"a\nb");
    }

    #[test]
    fn slice_lines_ranges() {
        let t = "1\n2\n3\n4";
        assert_eq!(slice_lines(t, 0, 0).unwrap(), (t.to_string(), 4));
        assert_eq!(slice_lines(t, 2, 3).unwrap().0, "2\n3");
        assert_eq!(slice_lines(t, 3, 99).unwrap().0, "3\n4");
        assert!(slice_lines(t, 5, 0).is_err());
        assert!(slice_lines(t, 3, 2).is_err());
        let big = "x".repeat(READ_MAX + 1);
        assert!(slice_lines(&big, 0, 0).is_err());
    }

    #[test]
    fn plan_edit_needs_a_unique_match() {
        // 없음 · 한 번 · 여러 번(all 끔/켬) · 빈 old · 같은 글 = 갈래 전부.
        assert!(plan_edit("abc", "x", "y", false).is_err());
        assert_eq!(
            plan_edit("abc", "b", "B", false).unwrap(),
            ("aBc".into(), 1)
        );
        assert!(plan_edit("aXbX", "X", "y", false).is_err());
        assert_eq!(
            plan_edit("aXbX", "X", "y", true).unwrap(),
            ("ayby".into(), 2)
        );
        assert!(plan_edit("abc", "", "y", false).is_err());
        assert!(plan_edit("abc", "b", "b", false).is_err());
        // CRLF 파일도 LF로 준 글과 맞는다.
        assert_eq!(
            plan_edit("a\r\nb\r\nc", "a\nb", "A\nB", false).unwrap().0,
            "A\nB\nc"
        );
    }

    #[test]
    fn sql_paths() {
        assert!(is_sql_path(Path::new("a/b.SQL")));
        assert!(is_sql_path(Path::new("x.pkb")));
        assert!(!is_sql_path(Path::new("README.md")));
        assert!(!is_sql_path(Path::new("noext")));
    }
}
