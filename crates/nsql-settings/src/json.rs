//! 설정 ↔ JSON(사용자 09-15 "설정을 JSON으로 편집") — 키 `a.b.c`를 **객체 계층** `{"a":{"b":{"c":…}}}`로 내보내고,
//! 파일이 저장되면 호스트가 다시 읽어 바뀐 키만 반영한다. 외부 crate 0 — 필요한 만큼의 JSON 파서·작성기(객체·배열·문자열·숫자·불·null).
//!
//! - 값 타입: `Int` → 숫자 · `Bool` → true/false · 그 외 → 문자열. `HIDDEN`(비노출)도 함께 내보낸다(`_comment`에 안내).
//! - 가져오기: JSON에 **있는** 키만 적용(없는 키는 그대로) · 모르는 키·틀린 값은 보고만 하고 나머지는 적용.

use crate::{entry, is_info, normalize_entry, Entry, SettingKind, Settings, REGISTRY};
use nsql_i18n::Msg;
pub use nsql_json::{dump, parse, Json};
use std::collections::BTreeMap;

fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// 중첩 트리(내보내기용).
#[derive(Default)]
struct Node {
    leaf: Option<String>,
    kids: BTreeMap<String, Node>,
}

fn json_value_for(kind: SettingKind, v: &str) -> String {
    match kind {
        SettingKind::Int { .. } => v
            .parse::<i64>()
            .map_or_else(|_| escape(v), |n| n.to_string()),
        // 글꼴 크기: `13`은 숫자로 · `10pt`는 문자열로(단위 보존).
        SettingKind::Size { .. } => v.parse::<f64>().map_or_else(
            |_| escape(v),
            |n| {
                if n.fract() == 0.0 {
                    format!("{}", n as i64)
                } else {
                    n.to_string()
                }
            },
        ),
        SettingKind::Bool => (v == "on").to_string(),
        _ => escape(v),
    }
}

fn write_node(out: &mut String, node: &Node, depth: usize) {
    let ind = "  ".repeat(depth);
    out.push_str("{\n");
    let n = node.kids.len();
    for (i, (k, child)) in node.kids.iter().enumerate() {
        out.push_str(&ind);
        out.push_str("  ");
        out.push_str(&escape(k));
        out.push_str(": ");
        match &child.leaf {
            Some(v) if child.kids.is_empty() => out.push_str(v),
            _ => write_node(out, child, depth + 1),
        }
        if i + 1 < n {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str(&ind);
    out.push('}');
}

/// 전체 설정을 객체 계층 JSON으로(현재 값 · 기본값 포함 · 키 사전순 · 2칸 들여쓰기).
#[must_use]
/// ★ 내보내기 범위(10-24 · 사용자 "설정 내보내기/가져오기"): `Full` = 레지스트리 전부(settings.json 편집 뷰 · 종전) ·
/// `Portable` = 다른 PC/설치본으로 옮길 것만 — **창 상태(`CatWindow`) · 정보 키(`INFO_KEYS`) · 이 PC의 흔적([`STATE_KEYS`])을 뺀다**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportScope {
    Full,
    Portable,
}

/// 이 PC·이 세션의 흔적이라 옮기지 않는 키(경로·최근 목록·한 번 본 안내·패널 치수).
pub const STATE_KEYS: &[&str] = &[
    "file.recent",
    "file.last_dir",
    "project.recent",
    "demo.prompted",
    "explorer.visible",
    "explorer.width",
    "explorer.details_collapsed",
    "explorer.details_h",
    "project.restore_last",
];

/// 키가 `Portable` 내보내기에 들어가는가(순수).
#[must_use]
pub fn portable_key(e: &Entry) -> bool {
    e.cat != Msg::CatWindow && !is_info(e.key) && !STATE_KEYS.contains(&e.key)
}

pub fn to_json(s: &Settings) -> String {
    to_json_scoped(s, ExportScope::Full)
}

/// 범위를 지정한 JSON(`_scope` 안내 포함 · `_`로 시작하는 키는 가져올 때 무시된다).
pub fn to_json_scoped(s: &Settings, scope: ExportScope) -> String {
    let mut root = Node::default();
    if scope == ExportScope::Portable {
        root.kids.insert(
            "_scope".into(),
            Node {
                leaf: Some(escape(
                    "portable - window state, machine info and local history are not included",
                )),
                kids: BTreeMap::new(),
            },
        );
    }
    root.kids.insert(
        "_comment".into(),
        Node {
            leaf: Some(escape(
                "Nexa SQL settings - edit and save; the app reloads changed keys immediately. Keys = registry (nsql config list all). Unknown keys are ignored.",
            )),
            kids: BTreeMap::new(),
        },
    );
    for e in REGISTRY {
        if scope == ExportScope::Portable && !portable_key(e) {
            continue;
        }
        let v = s.get(e.key).unwrap_or(e.default);
        let mut cur = &mut root;
        for seg in e.key.split('.') {
            cur = cur.kids.entry(seg.to_string()).or_default();
        }
        cur.leaf = Some(json_value_for(e.kind, v));
    }
    let mut out = String::new();
    write_node(&mut out, &root, 0);
    out.push('\n');
    out
}

/// 가져오기 결과.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Import {
    /// 값이 실제로 바뀐 키.
    pub changed: Vec<String>,
    /// 레지스트리에 없는 키(무시).
    pub unknown: Vec<String>,
    /// 허용 범위 밖 값(키, 값) — 무시.
    pub invalid: Vec<(String, String)>,
}

fn flatten(prefix: &str, v: &Json, out: &mut Vec<(String, Json)>) {
    match v {
        Json::Obj(items) => {
            for (k, child) in items {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(&key, child, out);
            }
        }
        other => out.push((prefix.to_string(), other.clone())),
    }
}

impl Settings {
    /// JSON 텍스트를 설정에 적용(메모리) — 있는 키만 · 바뀐 키 목록.
    pub fn import_json(&mut self, text: &str) -> Result<Import, String> {
        self.import_json_since(text, None)
    }

    /// ★ 편집 뷰의 저장을 들인다(12-31 · "되돌림" 결함): `base` = 마지막으로 써 냈거나 읽은 글 — 그 글과 **값이 달라진 키만** 적용한다.
    /// 종전에는 파일의 모든 키를 지금 설정과 견줘 덮어서, 파일을 열어 둔 사이 설정 창 · 다른 길로 바꾼 값이 저장 순간
    /// 파일에 남아 있던 옛 값으로 되돌아갔다. `base` 가 없거나 JSON 이 아니면 전부 적용(가져오기 · CLI 와 같은 뜻).
    pub fn import_json_since(&mut self, text: &str, base: Option<&str>) -> Result<Import, String> {
        let v = parse(text)?;
        let mut flat = Vec::new();
        flatten("", &v, &mut flat);
        let old: Option<std::collections::HashMap<String, Option<String>>> =
            base.and_then(|b| parse(b).ok()).map(|bv| {
                let mut f = Vec::new();
                flatten("", &bv, &mut f);
                f.into_iter().map(|(k, j)| (k, j.scalar_text())).collect()
            });
        let mut r = Import::default();
        for (k, jv) in flat {
            if k.starts_with('_') {
                continue;
            }
            // 사용자가 이 줄을 건드리지 않았다 = 들이지 않는다(그동안 다른 길로 바뀐 값을 지킨다).
            if old
                .as_ref()
                .and_then(|o| o.get(&k))
                .is_some_and(|was| *was == jv.scalar_text())
            {
                continue;
            }
            let Some(e) = entry(&k) else {
                r.unknown.push(k);
                continue;
            };
            let Some(raw) = jv.scalar_text() else {
                r.unknown.push(k);
                continue;
            };
            let Some(n) = normalize_entry(e, &raw) else {
                r.invalid.push((k, raw));
                continue;
            };
            let cur = self.get(&k).unwrap_or(e.default).to_string();
            if n != cur {
                let _ = self.set(&k, &n);
                r.changed.push(k);
            }
        }
        Ok(r)
    }

    /// `settings.json` 경로(설정 파일 옆).
    #[must_use]
    pub fn json_path(&self) -> std::path::PathBuf {
        self.path().with_file_name("settings.json")
    }

    /// ★ 지정한 파일로 내보내기(10-24 · 설정 창 [내보내기…] · CLI `config export <file> [portable]`).
    pub fn export_json_to(
        &self,
        path: &std::path::Path,
        scope: ExportScope,
    ) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, to_json_scoped(self, scope))
    }

    /// 현재 설정을 `settings.json`으로 써 낸다(경로 반환).
    pub fn export_json(&self) -> std::io::Result<std::path::PathBuf> {
        let p = self.json_path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(&p, to_json(self))?;
        Ok(p)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn fresh() -> Settings {
        Settings::open(std::path::PathBuf::from("__json_test_nonexistent__.conf"))
    }

    /// 12-31 "되돌림": 편집 뷰를 연 뒤 다른 길로 바뀐 값은, 파일에서 그 줄을 건드리지 않았으면 저장해도 그대로다 ·
    /// 건드린 줄만 들어온다 · 기준 글이 없으면 종전처럼 전부.
    #[test]
    fn import_since_keeps_values_changed_elsewhere() {
        let (a, b) = ("editor.caret_blink", "editor.highlight_selection");
        let mut s = fresh();
        s.set(a, "on").unwrap();
        s.set(b, "off").unwrap();
        let base = to_json(&s);
        // 파일을 열어 둔 사이 설정 창에서 a 를 끔.
        s.set(a, "off").unwrap();
        // 파일에서는 b 만 고쳐 저장(a 줄은 옛 값 on 그대로).
        let edited = {
            let mut t = Settings::open(std::path::PathBuf::from("__json_test_nonexistent__.conf"));
            t.set(a, "on").unwrap();
            t.set(b, "multiline").unwrap();
            to_json(&t)
        };
        let r = s.import_json_since(&edited, Some(&base)).unwrap();
        assert_eq!(r.changed, vec![b.to_string()]);
        assert_eq!(s.get(a), Some("off"), "건드리지 않은 줄은 되돌리지 않는다");
        assert_eq!(s.get(b), Some("multiline"));
        // 기준 글 없이(가져오기) = 파일의 값 전부.
        let r = s.import_json(&edited).unwrap();
        assert_eq!(r.changed, vec![a.to_string()]);
        assert_eq!(s.get(a), Some("on"));
        // 기준 글이 깨졌으면 전부 적용(막지 않는다).
        s.set(a, "off").unwrap();
        let r = s.import_json_since(&edited, Some("{ not json")).unwrap();
        assert_eq!(r.changed, vec![a.to_string()]);
    }

    /// T-593: 종류가 Bool → 선택형으로 바뀐 `editor.highlight_selection` — 옛 내보내기의 "on" 을 가져오면 multiline 이 된다
    /// (값 별칭 · invalid 로 보고하지 않는다) · 모르는 값은 여전히 invalid.
    #[test]
    fn import_accepts_old_bool_value_of_highlight_selection() {
        let k = "editor.highlight_selection";
        let mut s = fresh();
        s.set(k, "off").unwrap();
        let r = s
            .import_json(r#"{"editor":{"highlight_selection":"on"}}"#)
            .unwrap();
        assert!(r.invalid.is_empty(), "{:?}", r.invalid);
        assert_eq!(s.get(k).unwrap_or("multiline"), "multiline");
        let r = s
            .import_json(r#"{"editor":{"highlight_selection":"maybe"}}"#)
            .unwrap();
        assert_eq!(r.invalid.len(), 1);
    }

    /// Portable 범위(10-24): 창 상태·정보 키·이 PC 흔적은 빠지고 일반 설정은 들어간다 · `_scope`는 가져올 때 무시.
    #[test]
    fn portable_export_skips_window_state_and_local_history() {
        let mut s = fresh();
        let text = to_json_scoped(&s, ExportScope::Portable);
        assert!(text.contains("\"_scope\""), "{text}");
        assert!(text.contains("\"font_size\""), "{text}");
        assert!(!text.contains("\"main_size\""), "window.* 제외");
        assert!(!text.contains("\"recent\":"), "file.recent 제외");
        assert!(!text.contains("\"info_driver\""), "정보 키 제외");
        let r = s.import_json(&text).unwrap();
        assert!(r.unknown.is_empty() && r.changed.is_empty(), "{r:?}");
        let full = to_json_scoped(&s, ExportScope::Full);
        assert!(full.contains("\"main_size\"") && !full.contains("\"_scope\""));
    }

    #[test]
    fn export_is_nested_and_import_applies_changed_keys_only() {
        let mut s = fresh();
        let text = to_json(&s);
        assert!(text.contains("\"ui\": {"));
        assert!(text.contains("\"font_size\": 15"));
        assert!(
            text.contains("\"line_numbers\": true") || text.contains("\"line_numbers\": false")
        );
        // 다시 읽으면 바뀐 키 0.
        let r = s.import_json(&text).unwrap();
        assert!(r.changed.is_empty(), "{r:?}");
        assert!(r.unknown.is_empty());
        // 일부만 바꾼 JSON
        let r = s
            .import_json(r#"{"ui": {"font_size": 18, "theme": "dark"}, "nope": {"x": 1}, "grid": {"max_rows": "abc"}}"#)
            .unwrap();
        assert_eq!(r.changed, vec!["ui.font_size", "ui.theme"]);
        assert_eq!(r.unknown, vec!["nope.x"]);
        assert_eq!(
            r.invalid,
            vec![("grid.max_rows".to_string(), "abc".to_string())]
        );
        assert_eq!(s.int("ui.font_size"), 18);
        assert_eq!(s.get("ui.theme"), Some("dark"));
    }
}
