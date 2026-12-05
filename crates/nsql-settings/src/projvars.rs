//! 프로젝트 **경로 변수**의 공용 규칙(T-172 ③ · docs/73 §4-2) — GUI(`nexa-sql`의 `project.rs`)와 CLI(`nsql project vars`)가 함께 쓴다.
//!
//! - 변수 이름의 꼴 · 앵커 글자 · PC별 대응표(설정 `project.pc_paths` = `고유 번호|열쇠|경로|…`)의 읽기/쓰기는 **여기 한 곳**.
//! - 프로젝트 파일 헤더(JSON)의 `vars` · `id` · `version`을 고치는 함수도 여기 — CLI는 헤더의 다른 키를 건드리지 않고 이것만 바꾼다
//!   (GUI는 자기 모델로 읽고 쓰되 같은 상수 · 같은 이름 규칙을 쓴다).
//! - 이 부품은 디스크를 `is_dir`로도 보지 않는다(순수) — 자리가 있는지는 부르는 쪽이 본다.

use crate::json::Json;
use std::path::{Path, PathBuf};

/// 홈 폴더 앵커.
pub const ANCHOR_HOME: &str = "${userHome}";
/// 프로젝트 파일의 폴더 앵커.
pub const ANCHOR_PROJECT: &str = "${workspaceFolder}";
/// 등록 폴더 앵커 접두(`${workspaceFolder:이름}`).
pub const ANCHOR_FOLDER: &str = "${workspaceFolder:";
/// 경로 변수 앵커 접두(`${var:이름}`).
pub const ANCHOR_VAR: &str = "${var:";
/// PC별 대응표의 경로 변수 열쇠 접두(`var:이름`).
pub const PC_VAR_KEY: &str = "var:";
/// 경로 변수를 쓰는 프로젝트 파일의 버전(변수를 모르는 판이 열어 저장하면 `vars`가 사라지므로 그 판은 열지 않게).
pub const VERSION_VARS: i64 = 3;

/// 새로 정의하는 변수 이름의 꼴 — 글자 · 숫자 · `_` · `-` · `.`만(앵커 `${var:이름}` · 대응표 열쇠 `var:이름` · CLI `이름=값`에
/// 그대로 들어가므로 구분 글자를 받지 않는다). 파일에 이미 적힌 다른 꼴의 이름은 읽을 때 그대로 둔다.
#[must_use]
pub fn var_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// 정의 글의 꼴 — 비지 않고, 다른 변수 · 등록 폴더를 가리키지 않는다.
#[must_use]
pub fn var_text_ok(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty() && !t.starts_with(ANCHOR_VAR) && !t.starts_with(ANCHOR_FOLDER)
}

/// 정의 글 → 폴더: 홈 앵커 · 프로젝트 폴더 앵커 · 절대 · (그 밖) 프로젝트 파일 폴더 기준 상대. `..`는 풀지 않는다.
#[must_use]
pub fn resolve_def(text: &str, base: Option<&Path>, home: Option<&Path>) -> PathBuf {
    let tail = |rest: &str| rest.trim_start_matches(['/', '\\']).to_string();
    if let (Some(rest), Some(h)) = (text.strip_prefix(ANCHOR_HOME), home) {
        return h.join(tail(rest));
    }
    if let (Some(rest), Some(b)) = (text.strip_prefix(ANCHOR_PROJECT), base) {
        return b.join(tail(rest));
    }
    let p = PathBuf::from(text);
    if p.is_absolute() {
        return p;
    }
    match base {
        Some(b) => b.join(p),
        None => p,
    }
}

/// 홈 폴더(`HOME` → `USERPROFILE`) — `${userHome}` 앵커가 가리키는 자리.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok())
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

// ───────── PC별 대응표(설정 `project.pc_paths`) ─────────

fn pc_paths_rows(raw: &str) -> Vec<(&str, &str, &str)> {
    let mut it = raw.split('|');
    let mut out = Vec::new();
    while let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) {
        if !a.is_empty() && !b.is_empty() && !c.is_empty() {
            out.push((a, b, c));
        }
    }
    out
}

/// 대응표에서 프로젝트 `id`의 경로 변수 행(열쇠 `var:이름`) — (이름, 이 PC의 폴더).
#[must_use]
pub fn pc_paths_vars(raw: &str, id: &str) -> Vec<(String, PathBuf)> {
    pc_paths_rows(raw)
        .into_iter()
        .filter(|(i, _, _)| *i == id)
        .filter_map(|(_, k, p)| Some((k.strip_prefix(PC_VAR_KEY)?.to_string(), PathBuf::from(p))))
        .collect()
}

/// 대응표의 한 줄(프로젝트 `id` · 열쇠 `key`).
#[must_use]
pub fn pc_paths_get(raw: &str, id: &str, key: &str) -> Option<PathBuf> {
    pc_paths_rows(raw)
        .into_iter()
        .find(|(a, b, _)| *a == id && *b == key)
        .map(|(_, _, p)| PathBuf::from(p))
}

/// 한 줄을 넣거나 바꾼다(맨 앞으로 · 200줄 상한 = 오래된 것부터 버린다). 열쇠·경로에 `|`가 있으면 적지 않는다.
#[must_use]
pub fn pc_paths_set(raw: &str, id: &str, key: &str, path: &Path) -> String {
    let path = path.to_string_lossy();
    if id.is_empty() || key.is_empty() || key.contains('|') || path.contains('|') {
        return raw.to_string();
    }
    let mut rows: Vec<(&str, &str, &str)> = pc_paths_rows(raw)
        .into_iter()
        .filter(|(a, b, _)| !(*a == id && *b == key))
        .collect();
    rows.insert(0, (id, key, &path));
    rows.truncate(200);
    join_rows(&rows)
}

/// 한 줄을 뺀다 — 없으면 그대로.
#[must_use]
pub fn pc_paths_remove(raw: &str, id: &str, key: &str) -> String {
    let rows: Vec<(&str, &str, &str)> = pc_paths_rows(raw)
        .into_iter()
        .filter(|(a, b, _)| !(*a == id && *b == key))
        .collect();
    join_rows(&rows)
}

fn join_rows(rows: &[(&str, &str, &str)]) -> String {
    rows.iter()
        .map(|(a, b, c)| format!("{a}|{b}|{c}"))
        .collect::<Vec<_>>()
        .join("|")
}

// ───────── 프로젝트 파일 헤더(JSON 객체의 칸들) ─────────

/// 헤더에서 본 변수 하나: 이름 · 적힌 정의(없으면 정의 없이 경로에만 나오는 이름) · 그 변수 앵커로 적힌 탭 · 폴더 경로 수.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderVar {
    pub name: String,
    pub shared: Option<String>,
    pub uses: usize,
}

/// 헤더를 고치지 못한 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarErr {
    /// 이름의 꼴이 틀렸다.
    Name,
    /// 정의 글의 꼴이 틀렸다.
    Value,
    /// 그런 정의가 없다.
    NoDef,
    /// 파일 버전이 이 판이 아는 것보다 새롭다(고치지 않는다).
    Newer(i64),
}

/// 앵커 `${var:이름}`으로 시작하는 경로 글의 변수 이름.
fn anchor_name(path: &str) -> Option<&str> {
    let (name, _) = path.strip_prefix(ANCHOR_VAR)?.split_once('}')?;
    (!name.trim().is_empty()).then_some(name.trim())
}

/// 헤더의 `tabs[].path` · `folders[].path` 글 전부.
fn header_paths(fields: &[(String, Json)]) -> Vec<&str> {
    let mut out = Vec::new();
    for key in ["tabs", "folders"] {
        if let Some((_, Json::Arr(items))) = fields.iter().find(|(k, _)| k == key) {
            for it in items {
                match it {
                    Json::Obj(o) => {
                        if let Some((_, Json::Str(p))) = o.iter().find(|(k, _)| k == "path") {
                            out.push(p.as_str());
                        }
                    }
                    // 옛 꼴: 폴더가 글 하나.
                    Json::Str(p) => out.push(p.as_str()),
                    _ => {}
                }
            }
        }
    }
    out
}

/// 헤더가 아는 변수 전부 — 정의된 것(적힌 순서) → 정의 없이 경로에만 나오는 이름(이름순).
#[must_use]
pub fn header_vars(fields: &[(String, Json)]) -> Vec<HeaderVar> {
    let paths = header_paths(fields);
    let uses = |name: &str| {
        paths
            .iter()
            .filter(|p| anchor_name(p) == Some(name))
            .count()
    };
    let mut out: Vec<HeaderVar> = Vec::new();
    if let Some((_, Json::Obj(items))) = fields.iter().find(|(k, _)| k == "vars") {
        for (n, v) in items {
            if let Json::Str(text) = v {
                let n = n.trim();
                if !n.is_empty() && !text.trim().is_empty() && !out.iter().any(|x| x.name == n) {
                    out.push(HeaderVar {
                        name: n.to_string(),
                        shared: Some(text.trim().to_string()),
                        uses: uses(n),
                    });
                }
            }
        }
    }
    let mut loose: Vec<&str> = paths
        .iter()
        .filter_map(|p| anchor_name(p))
        .filter(|n| !out.iter().any(|x| x.name == *n))
        .collect();
    loose.sort_unstable();
    loose.dedup();
    out.extend(loose.into_iter().map(|n| HeaderVar {
        name: n.to_string(),
        shared: None,
        uses: uses(n),
    }));
    out
}

fn header_version(fields: &[(String, Json)]) -> i64 {
    match fields.iter().find(|(k, _)| k == "version") {
        Some((_, Json::Num(n))) => *n as i64,
        _ => 1,
    }
}

/// 헤더의 `vars`에 정의를 넣거나 고친다(다른 키는 그대로) — 변수를 쓰게 됐으므로 버전을 [`VERSION_VARS`]로 올린다.
pub fn header_set_var(
    fields: &mut Vec<(String, Json)>,
    name: &str,
    text: &str,
) -> Result<(), VarErr> {
    let (name, text) = (name.trim(), text.trim());
    if !var_name_ok(name) {
        return Err(VarErr::Name);
    }
    if !var_text_ok(text) {
        return Err(VarErr::Value);
    }
    let ver = header_version(fields);
    if ver > VERSION_VARS {
        return Err(VarErr::Newer(ver));
    }
    let val = Json::Str(text.to_string());
    match fields.iter_mut().find(|(k, _)| k == "vars") {
        Some((_, Json::Obj(items))) => match items.iter_mut().find(|(k, _)| k.trim() == name) {
            Some(slot) => slot.1 = val,
            None => items.push((name.to_string(), val)),
        },
        Some(slot) => slot.1 = Json::Obj(vec![(name.to_string(), val)]),
        None => fields.push(("vars".into(), Json::Obj(vec![(name.to_string(), val)]))),
    }
    let v = Json::Num(VERSION_VARS as f64);
    match fields.iter_mut().find(|(k, _)| k == "version") {
        Some(slot) => slot.1 = v,
        None => fields.insert(0, ("version".into(), v)),
    }
    Ok(())
}

/// 헤더의 `vars`에서 정의를 뺀다 — 그 변수 앵커로 적힌 경로는 그대로 남는다(정의 없는 이름이 된다 · 열 때 다시 묻는다).
pub fn header_unset_var(fields: &mut [(String, Json)], name: &str) -> Result<(), VarErr> {
    let name = name.trim();
    let ver = header_version(fields);
    if ver > VERSION_VARS {
        return Err(VarErr::Newer(ver));
    }
    let Some((_, Json::Obj(items))) = fields.iter_mut().find(|(k, _)| k == "vars") else {
        return Err(VarErr::NoDef);
    };
    let before = items.len();
    items.retain(|(k, _)| k.trim() != name);
    if items.len() == before {
        return Err(VarErr::NoDef);
    }
    Ok(())
}

/// 헤더의 프로젝트 고유 번호(`id` · PC별 대응표의 열쇠).
#[must_use]
pub fn header_id(fields: &[(String, Json)]) -> Option<String> {
    match fields.iter().find(|(k, _)| k == "id") {
        Some((_, Json::Str(s))) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

/// 헤더에 고유 번호를 적는다(없을 때만 부른다).
pub fn header_set_id(fields: &mut Vec<(String, Json)>, id: &str) {
    match fields.iter_mut().find(|(k, _)| k == "id") {
        Some(slot) => slot.1 = Json::Str(id.to_string()),
        None => fields.push(("id".into(), Json::Str(id.to_string()))),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::json::{dump, parse};

    fn obj(text: &str) -> Vec<(String, Json)> {
        match parse(text).unwrap() {
            Json::Obj(f) => f,
            _ => panic!("object"),
        }
    }

    #[test]
    fn names_and_texts() {
        for ok in ["DATA", "d_1", "a-b.c", "자료"] {
            assert!(var_name_ok(ok), "{ok}");
        }
        for bad in ["", "a b", "a=b", "a|b", "a/b", "${x}", "a:b"] {
            assert!(!var_name_ok(bad), "{bad}");
        }
        assert!(var_text_ok("../x") && var_text_ok("${userHome}/d") && var_text_ok("/abs"));
        assert!(
            !var_text_ok(" ")
                && !var_text_ok("${var:A}/x")
                && !var_text_ok("${workspaceFolder:lib}")
        );
    }

    #[test]
    fn resolve_def_rules() {
        let (b, h) = (Path::new("/p/proj"), Path::new("/home/u"));
        assert_eq!(
            resolve_def("${userHome}/d", Some(b), Some(h)),
            Path::new("/home/u/d")
        );
        assert_eq!(
            resolve_def("${workspaceFolder}/s", Some(b), Some(h)),
            Path::new("/p/proj/s")
        );
        assert_eq!(
            resolve_def("../x", Some(b), Some(h)),
            Path::new("/p/proj/../x")
        );
        #[cfg(not(windows))]
        assert_eq!(resolve_def("/abs/d", Some(b), Some(h)), Path::new("/abs/d"));
        // 홈을 모르면 앵커 글은 프로젝트 폴더 아래 글자 그대로.
        assert_eq!(
            resolve_def("${userHome}/d", Some(b), None),
            Path::new("/p/proj/${userHome}/d")
        );
    }

    #[test]
    fn pc_paths_set_get_remove() {
        let t = pc_paths_set("", "id1", "var:A", Path::new("/a"));
        let t = pc_paths_set(&t, "id1", "var:B", Path::new("/b"));
        let t = pc_paths_set(&t, "id2", "var:A", Path::new("/other"));
        assert_eq!(pc_paths_get(&t, "id1", "var:A"), Some(PathBuf::from("/a")));
        assert_eq!(pc_paths_vars(&t, "id1").len(), 2);
        // `|` 든 경로 · 열쇠는 적지 않는다.
        assert_eq!(pc_paths_set(&t, "id1", "var:C", Path::new("/x|y")), t);
        let t2 = pc_paths_remove(&t, "id1", "var:A");
        assert_eq!(pc_paths_get(&t2, "id1", "var:A"), None);
        assert_eq!(
            pc_paths_get(&t2, "id2", "var:A"),
            Some(PathBuf::from("/other"))
        );
        assert_eq!(pc_paths_remove(&t2, "id1", "var:A"), t2);
    }

    #[test]
    fn header_vars_set_unset() {
        let mut f = obj(
            r#"{"version": 2, "folders": [{"path": "."}, {"path": "${var:LIB}/x"}], "tabs": [{"path": "${var:DATA}/a.sql"}, {"path": "${var:DATA}/b.sql"}, {"path": "${var:NOPE}/c.sql"}, {"path": "plain.sql"}], "keep": {"z": 1}}"#,
        );
        let names = |f: &[(String, Json)]| -> Vec<(String, bool, usize)> {
            header_vars(f)
                .into_iter()
                .map(|v| (v.name, v.shared.is_some(), v.uses))
                .collect()
        };
        assert_eq!(
            names(&f),
            vec![
                ("DATA".into(), false, 2),
                ("LIB".into(), false, 1),
                ("NOPE".into(), false, 1)
            ]
        );
        assert_eq!(header_set_var(&mut f, "bad name", "x"), Err(VarErr::Name));
        assert_eq!(
            header_set_var(&mut f, "DATA", "${var:LIB}/d"),
            Err(VarErr::Value)
        );
        header_set_var(&mut f, "DATA", "${userHome}/data").unwrap();
        header_set_var(&mut f, "SPARE", "../spare").unwrap();
        header_set_var(&mut f, "DATA", "/abs/data").unwrap();
        assert_eq!(
            names(&f),
            vec![
                ("DATA".into(), true, 2),
                ("SPARE".into(), true, 0),
                ("LIB".into(), false, 1),
                ("NOPE".into(), false, 1)
            ]
        );
        let out = dump(&Json::Obj(f.clone()));
        assert!(
            out.contains(r#""version":3"#) || out.contains(r#""version": 3"#),
            "{out}"
        );
        assert!(out.contains("/abs/data") && out.contains("keep"), "{out}");
        assert_eq!(header_unset_var(&mut f, "NOPE"), Err(VarErr::NoDef));
        header_unset_var(&mut f, "DATA").unwrap();
        // 정의를 빼도 그 앵커로 적힌 경로는 남는다(정의 없는 이름).
        assert!(names(&f).contains(&("DATA".into(), false, 2)));
        // 고유 번호.
        assert_eq!(header_id(&f), None);
        header_set_id(&mut f, "00aa");
        assert_eq!(header_id(&f).as_deref(), Some("00aa"));
        // 더 새 판의 파일은 고치지 않는다.
        let mut newer = obj(r#"{"version": 9}"#);
        assert_eq!(header_set_var(&mut newer, "A", "x"), Err(VarErr::Newer(9)));
    }
}
