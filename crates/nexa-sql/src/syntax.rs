//! 구문 레지스트리(사용자 09-14 · Sublime 차용) — 내장(SQL · Plain Text) + **플러그인 패키지**.
//!
//! - 기본 선택 = 탭 제목의 확장자(`.sql`·`.txt` …) · 확장자 없는 새 스크립트(`Script_N`)는 SQL.
//! - 사용자 변경 = 명령 팔레트 `Set Syntax: <이름>` · 상태줄 구문 이름 클릭.
//! - 플러그인 = `<설정 폴더>/Packages/<패키지>/<이름>.nexa-syntax`(Sublime 패키지 배치 · DR-5).
//!   같은 이름이면 나중 것(사용자 패키지)이 내장을 덮는다. 파싱 실패는 stderr.

use nexa_ctl::SyntaxSpec;
use nsql_core::Dialect;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

pub(crate) struct SyntaxRegistry {
    specs: Vec<Rc<SyntaxSpec>>,
    /// ★ T-325 2차(11-04 · 108 §9): 방언별 SQL 스펙 캐시 = 내장(또는 패키지가 덮은) "SQL" + `nsql_core::reserved` 방언 예약어 표 ·
    ///   이름·확장자는 "SQL" 그대로(팔레트 `Set Syntax`에 변형이 늘지 않음) · 처음 묻는 방언만 만든다.
    sql_dialect: RefCell<Vec<(Dialect, Rc<SyntaxSpec>)>>,
    /// ★ T-69 문법 층(10-30 · 67 §8-3): `Packages/<패키지>/<이름>.nexa-settings`(Sublime `<Syntax>.sublime-settings` 차용 · JSON 객체) —
    ///   (구문 이름 소문자, (키, 원시 값)) · 같은 이름은 나중 패키지가 덮는다.
    settings: Vec<(String, Vec<(String, String)>)>,
}

impl SyntaxRegistry {
    /// 내장만(시험 · 스캔 없음).
    pub(crate) fn builtin() -> Self {
        SyntaxRegistry {
            // ★ T-76 잔여(10-30): JSON(settings.json · `.sublime-keymap` 등) 내장 — `Packages/`의 같은 이름 규격이 있으면 그쪽이 덮는다.
            specs: vec![
                Rc::new(SyntaxSpec::sql()),
                Rc::new(SyntaxSpec::json()),
                Rc::new(SyntaxSpec::plain()),
            ],
            settings: Vec::new(),
            sql_dialect: RefCell::new(Vec::new()),
        }
    }

    /// 내장 + `Packages/` 스캔.
    pub(crate) fn load() -> Self {
        let mut r = Self::builtin();
        if let Some(dir) = Self::packages_dir() {
            r.scan(&dir);
        }
        r
    }

    /// ★ T-325 2차: 방언별 SQL 강조 스펙 — "SQL" 키워드 ∪ 그 방언의 예약어(대문자 · `case_insensitive`) · 같은 방언은 같은 `Rc`.
    pub(crate) fn sql_for(&self, dialect: Dialect) -> Rc<SyntaxSpec> {
        if let Some((_, s)) = self
            .sql_dialect
            .borrow()
            .iter()
            .find(|(d, _)| *d == dialect)
        {
            return s.clone();
        }
        let base = self
            .get("SQL")
            .unwrap_or_else(|| Rc::new(SyntaxSpec::sql()));
        let mut spec = (*base).clone();
        for w in nsql_core::reserved::reserved_words(dialect) {
            spec.keywords.insert(if spec.case_insensitive {
                w.to_uppercase()
            } else {
                (*w).to_string()
            });
        }
        // ★ T-78(11-05 · nexa-ui 260차): 방언 내장 함수(nsql-script builtins · 공통 + 방언) → 함수 색(`TokenKind::Function`).
        fn builtins_of(d: Dialect) -> &'static [nsql_script::builtins::Builtin] {
            use nsql_script::builtins as b;
            match d {
                Dialect::Oracle => b::ORACLE,
                Dialect::Postgres | Dialect::Duckdb => b::POSTGRES,
                Dialect::Mssql => b::MSSQL,
                Dialect::Mysql => b::MYSQL,
                Dialect::Sqlite => b::SQLITE,
                _ => &[],
            }
        }
        for b in nsql_script::builtins::COMMON
            .iter()
            .chain(builtins_of(dialect).iter())
        {
            spec.functions.insert(if spec.case_insensitive {
                b.name.to_uppercase()
            } else {
                b.name.to_string()
            });
        }
        // ★ T-78 ⓐ(11-22): 방언 내장 자료형(nsql-script `builtins::types` · 방언 + 공통) → 자료형 색(`TokenKind` 자료형). 기본 "SQL"
        //   스펙의 공통 표에 **더하기만** 한다(다른 방언의 자료형을 빼지는 않는다) · 여러 낱말 이름(`TIMESTAMP WITH TIME ZONE`)은
        //   첫 낱말만(`WITH`·`TO` 같은 낱말이 자료형 색이 되면 안 된다).
        for name in datatype_words(dialect) {
            spec.datatypes.insert(if spec.case_insensitive {
                name.to_uppercase()
            } else {
                name
            });
        }
        let rc = Rc::new(spec);
        self.sql_dialect.borrow_mut().push((dialect, rc.clone()));
        rc
    }

    /// `<설정 폴더>/Packages`.
    pub(crate) fn packages_dir() -> Option<PathBuf> {
        nsql_settings::config_dir().map(|d| d.join("Packages"))
    }

    fn scan(&mut self, root: &std::path::Path) {
        let Ok(pkgs) = std::fs::read_dir(root) else {
            return;
        };
        let mut pkg_dirs: Vec<PathBuf> = pkgs
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        pkg_dirs.sort();
        for pkg in pkg_dirs {
            let Ok(files) = std::fs::read_dir(&pkg) else {
                continue;
            };
            let mut files: Vec<PathBuf> = files
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .is_some_and(|e| e == "nexa-syntax" || e == "nexa-settings")
                })
                .collect();
            files.sort();
            for f in files {
                if f.extension().is_some_and(|e| e == "nexa-settings") {
                    match std::fs::read_to_string(&f)
                        .map_err(|e| e.to_string())
                        .and_then(|t| nsql_settings::json::parse(&t))
                    {
                        Ok(js) => {
                            let name = f
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_lowercase())
                                .unwrap_or_default();
                            self.add_settings(&name, &js);
                        }
                        Err(e) => eprintln!("syntax settings: {}: {e}", f.display()),
                    }
                    continue;
                }
                match std::fs::read_to_string(&f)
                    .map_err(|e| e.to_string())
                    .and_then(|t| SyntaxSpec::parse(&t))
                {
                    Ok(spec) => self.add(spec),
                    Err(e) => {
                        eprintln!("syntax: {}: {e}", f.display());
                    }
                }
            }
        }
    }

    fn add(&mut self, spec: SyntaxSpec) {
        self.specs.retain(|s| s.name != spec.name);
        self.specs.push(Rc::new(spec));
    }

    /// `<이름>.nexa-settings` 본문(JSON 객체) 등록 — 객체가 아니면 무시 · 값은 원시 글자(`project::json_raw`).
    fn add_settings(&mut self, name: &str, js: &nsql_settings::json::Json) {
        let nsql_settings::json::Json::Obj(items) = js else {
            return;
        };
        let kv: Vec<(String, String)> = items
            .iter()
            .filter_map(|(k, v)| crate::project::json_raw(v).map(|r| (k.clone(), r)))
            .collect();
        self.settings.retain(|(n, _)| n != name);
        self.settings.push((name.to_string(), kv));
    }

    /// 문법 층의 들여쓰기(구문 이름 소문자 → (탭 폭, 공백 여부) · 각각 있을 때만) — `editor.tab_size`·`editor.indent_spaces`만 본다.
    pub(crate) fn indent_defaults(
        &self,
    ) -> std::collections::BTreeMap<String, (Option<u8>, Option<bool>)> {
        let mut out = std::collections::BTreeMap::new();
        for (name, kv) in &self.settings {
            let mut v: (Option<u8>, Option<bool>) = (None, None);
            for (k, raw) in kv {
                match k.as_str() {
                    "editor.tab_size" => {
                        v.0 = raw.parse::<u8>().ok().filter(|n| (1..=16).contains(n));
                    }
                    "editor.indent_spaces" => {
                        v.1 = match raw.as_str() {
                            "on" | "true" => Some(true),
                            "off" | "false" => Some(false),
                            _ => None,
                        };
                    }
                    _ => {}
                }
            }
            if v.0.is_some() || v.1.is_some() {
                out.insert(name.clone(), v);
            }
        }
        out
    }

    pub(crate) fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.specs.iter().map(|s| s.name.clone()).collect();
        v.sort();
        v
    }

    pub(crate) fn get(&self, name: &str) -> Option<Rc<SyntaxSpec>> {
        self.specs.iter().find(|s| s.name == name).cloned()
    }

    /// 탭 제목(파일명)에서 기본 구문 — 확장자 매칭 · **확장자가 있는데 아무 구문에도 없으면 Plain Text**(`.rs`·`.toml`·`.exe`… 를 SQL로 열면
    /// `--`가 주석이 돼 `[--flag`가 "짝 없는 괄호"로 그어졌다 · 사용자 10-07 캡처) · 확장자 없음(`Script_N`·`NoName`) = SQL.
    pub(crate) fn for_title(&self, title: &str) -> Rc<SyntaxSpec> {
        let ext = title
            .rsplit_once('.')
            .map(|(stem, e)| (stem, e.to_lowercase()))
            .filter(|(stem, e)| !stem.is_empty() && !e.is_empty() && !e.contains(' '));
        if let Some((_, ext)) = ext {
            if let Some(s) = self.specs.iter().find(|s| s.extensions.contains(&ext)) {
                return s.clone();
            }
            // ★ 객체 백업 파일(D-305 · 10-15) = 확장자가 17자리 시각 `yyyyMMddHHmmssSSS` → SQL(모르는 확장자 규칙의 예외).
            if ext.len() == 17 && ext.bytes().all(|b| b.is_ascii_digit()) {
                if let Some(s) = self.get("SQL") {
                    return s;
                }
            }
            return self
                .get("Plain Text")
                .unwrap_or_else(|| Rc::new(SyntaxSpec::plain()));
        }
        self.get("SQL")
            .or_else(|| self.specs.first().cloned())
            .unwrap_or_else(|| Rc::new(SyntaxSpec::plain()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg() -> SyntaxRegistry {
        SyntaxRegistry {
            sql_dialect: RefCell::new(Vec::new()),
            specs: vec![
                Rc::new(SyntaxSpec::sql()),
                Rc::new(SyntaxSpec::json()),
                Rc::new(SyntaxSpec::plain()),
            ],
            settings: Vec::new(),
        }
    }

    /// ★ T-69 문법 층: `<이름>.nexa-settings` 객체 → 들여쓰기 기본(탭 폭·공백 각각) · 객체 아님·범위 밖 = 무시 · 같은 이름은 덮음.
    #[test]
    fn syntax_settings_layer_indent_defaults() {
        let mut r = reg();
        r.add_settings(
            "sql",
            &nsql_settings::json::parse(r#"{"editor.tab_size": 2, "other": "x"}"#).expect("json"),
        );
        r.add_settings(
            "json",
            &nsql_settings::json::parse(
                r#"{"editor.indent_spaces": false, "editor.tab_size": 99}"#,
            )
            .expect("json"),
        );
        r.add_settings(
            "plain text",
            &nsql_settings::json::parse("[1]").expect("json"),
        );
        let d = r.indent_defaults();
        assert_eq!(d.get("sql"), Some(&(Some(2), None)));
        assert_eq!(d.get("json"), Some(&(None, Some(false))));
        assert!(!d.contains_key("plain text"));
        r.add_settings(
            "sql",
            &nsql_settings::json::parse(r#"{"editor.tab_size": 8}"#).expect("json"),
        );
        assert_eq!(r.indent_defaults().get("sql"), Some(&(Some(8), None)));
    }

    /// ★ T-76 잔여(10-30): settings.json · 사용자 키맵 파일은 JSON 규격 · SQL은 그대로.
    #[test]
    fn json_files_get_json_syntax() {
        let r = reg();
        assert_eq!(r.for_title("settings.json").name, "JSON");
        assert_eq!(r.for_title("Default (Windows).sublime-keymap").name, "JSON");
        assert_eq!(r.for_title("query.sql").name, "SQL");
        assert!(r.names().contains(&"JSON".to_string()));
    }

    /// 확장자 → 구문: .sql = SQL · .txt/.log/.md = Plain Text · **모르는 확장자(.rs/.toml/.exe) = Plain Text** · 확장자 없음 = SQL ·
    /// `.`으로 시작하는 이름(.gitignore)은 확장자가 아니다 = SQL(종전과 같음).
    #[test]
    fn for_title_falls_back_to_plain_for_unknown_extension() {
        let r = reg();
        assert_eq!(r.for_title("a.sql").name, "SQL");
        assert_eq!(r.for_title("A.SQL").name, "SQL");
        assert_eq!(r.for_title("readme.md").name, "Plain Text");
        // 객체 백업 파일(D-305) = 17자리 시각 확장자 → SQL · 16자리·글자 섞임 = Plain Text.
        assert_eq!(
            r.for_title("APPDB_HR.EMP_TABLE.20261015174436123").name,
            "SQL"
        );
        assert_eq!(r.for_title("x.2026101517443612").name, "Plain Text");
        assert_eq!(r.for_title("x.2026101517443612a").name, "Plain Text");
        assert_eq!(r.for_title("main.rs").name, "Plain Text");
        assert_eq!(r.for_title("rust-toolchain.toml").name, "Plain Text");
        assert_eq!(
            r.for_title("nexa-clip-0.1.6-windows-x64-setup.exe").name,
            "Plain Text"
        );
        assert_eq!(r.for_title("Script_1").name, "SQL");
        assert_eq!(r.for_title("NoName1").name, "SQL");
        assert_eq!(r.for_title("테스트1").name, "SQL");
        assert_eq!(r.for_title(".gitignore").name, "SQL");
    }
}

#[cfg(test)]
mod dialect_tests {
    use super::*;

    /// ★ T-325 2차: 방언 스펙 = 내장 SQL ⊇ · 방언 예약어 포함 · 이름 "SQL" 그대로 · 캐시 = 같은 Rc.
    #[test]
    fn sql_for_dialect_adds_reserved_words_and_keeps_name() {
        // ★ T-78: 방언 내장 함수 → functions 집합(공통 COALESCE · Oracle NVL · MSSQL은 NVL 없음).
        let reg0 = SyntaxRegistry::builtin();
        assert!(reg0.sql_for(Dialect::Oracle).functions.contains("NVL"));
        assert!(reg0
            .sql_for(Dialect::Postgres)
            .functions
            .contains("COALESCE"));
        let r = SyntaxRegistry::builtin();
        let base = r.get("SQL").expect("SQL");
        let ms = r.sql_for(Dialect::Mssql);
        assert_eq!(ms.name, "SQL");
        assert!(ms.keywords.is_superset(&base.keywords));
        assert!(ms.keywords.contains("TOP"), "SQL Server TOP");
        assert!(
            r.sql_for(Dialect::Mysql).keywords.contains("LIMIT"),
            "MySQL LIMIT"
        );
        assert!(
            r.sql_for(Dialect::Sqlite)
                .keywords
                .contains("AUTOINCREMENT"),
            "SQLite AUTOINCREMENT"
        );
        assert!(
            r.sql_for(Dialect::Oracle).keywords.contains("ROWNUM")
                || r.sql_for(Dialect::Oracle).keywords.contains("MINUS"),
            "Oracle 고유어"
        );
        assert!(Rc::ptr_eq(&ms, &r.sql_for(Dialect::Mssql)), "캐시");
        assert!(!Rc::ptr_eq(&ms, &r.sql_for(Dialect::Postgres)));
    }
}

/// 방언의 내장 자료형 이름을 강조기 낱말로(순수): 이름의 **첫 낱말**(영숫자·`_`만) · 중복 없음 · 표 순서.
fn datatype_words(dialect: Dialect) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in nsql_script::builtins::types(Some(dialect)) {
        let Some(w) = b.name.split_whitespace().next() else {
            continue;
        };
        if w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !out.iter().any(|o| o.eq_ignore_ascii_case(w))
        {
            out.push(w.to_string());
        }
    }
    out
}

#[cfg(test)]
mod datatype_tests {
    use super::*;

    /// ★ T-78 ⓐ: 방언 고유 자료형이 그 방언의 강조 스펙에만 더해진다 · 여러 낱말 이름은 첫 낱말만 · 공통 표는 그대로.
    #[test]
    fn dialect_datatypes_reach_the_highlighter() {
        let words = |d| datatype_words(d);
        let has = |v: &[String], w: &str| v.iter().any(|x| x.eq_ignore_ascii_case(w));
        let (ora, ms, pg) = (
            words(Dialect::Oracle),
            words(Dialect::Mssql),
            words(Dialect::Postgres),
        );
        assert!(has(&ora, "VARCHAR2") && has(&ora, "NUMBER") && has(&ora, "INTEGER"));
        assert!(!has(&ms, "VARCHAR2") && !has(&pg, "VARCHAR2"));
        for v in [&ora, &ms, &pg] {
            assert!(
                !has(v, "WITH") && !has(v, "TO") && !has(v, "PRECISION"),
                "{v:?}"
            );
            assert!(
                v.iter().all(|w| !w.contains(' ') && !w.contains('(')),
                "{v:?}"
            );
        }
        let reg = SyntaxRegistry::builtin();
        let base = reg.get("SQL").expect("SQL spec");
        let (so, sm) = (reg.sql_for(Dialect::Oracle), reg.sql_for(Dialect::Mssql));
        assert!(so.datatypes.len() >= base.datatypes.len());
        assert!(
            base.datatypes.iter().all(|w| sm.datatypes.contains(w)),
            "공통 표는 빼지 않는다"
        );
        // 방언에만 있는 자료형 하나씩(표에 있는 이름으로 판정 — 표가 바뀌어도 "그 방언 표의 첫 고유 이름").
        let only = |mine: &[String], other: &[String]| {
            mine.iter()
                .find(|w| !has(other, w) && !base.datatypes.contains(&w.to_uppercase()))
                .cloned()
        };
        if let Some(w) = only(&ms, &ora) {
            assert!(sm.datatypes.contains(&w.to_uppercase()), "{w}");
            assert!(!so.datatypes.contains(&w.to_uppercase()), "{w}");
        }
    }
}

#[cfg(test)]
mod structure_span_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nexa_ctl::{Highlighter, PairOpts, PairTable, TokenKind};

    /// `structure_spans`를 따로 두지 않은 강조기 = 종전 길(`line_spans`).
    #[derive(Debug)]
    struct Full(Rc<SyntaxSpec>);
    impl Highlighter for Full {
        fn line_spans(&self, line: &str, state: &mut u32, out: &mut Vec<(usize, TokenKind)>) {
            self.0.line_spans(line, state, out);
        }
        fn name(&self) -> &str {
            self.0.name()
        }
        fn doubled_quote_escapes(&self) -> bool {
            self.0.doubled_quote_escapes()
        }
        fn strings_span_lines(&self) -> bool {
            self.0.strings_span_lines()
        }
    }

    /// ★ T-555(12-28): 구현된 방언 전부의 강조 규격에서 `structure_spans`(괄호 쌍 표용 · 낱말 분류 없음)가 `line_spans`와 토큰
    /// 경계 · 줄 끝 상태가 같고 낱말 종류만 `Plain`이며, 두 길로 만든 쌍 표가 같다 — 난수 본문에 그 방언의 낱말을 섞는다.
    #[test]
    fn structure_spans_match_line_spans_for_every_dialect() {
        fn rng(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }
        let word = |k: TokenKind| {
            matches!(
                k,
                TokenKind::Keyword | TokenKind::Datatype | TokenKind::Function | TokenKind::Command
            )
        };
        let reg = SyntaxRegistry::builtin();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for d in Dialect::ALL {
            let spec = reg.sql_for(d);
            let mut pieces: Vec<String> = [
                " ", " ", "\t", "\n", "\n", "(", ")", "[", "]", "{", "}", "/*", "*/", "--", "#",
                "'", "''", "\"", "`", "\\", ";", ",", ":b", "@v", "$$", "1.5", "x_1", "값", "/\n",
                "go\n",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            for set in [&spec.keywords, &spec.datatypes, &spec.functions] {
                let mut ws: Vec<&String> = set.iter().collect();
                ws.sort();
                pieces.extend(
                    ws.iter()
                        .step_by(ws.len() / 12 + 1)
                        .map(|w| w.to_lowercase()),
                );
            }
            let mut words = 0usize;
            for _ in 0..20 {
                let mut text = String::new();
                for _ in 0..500 {
                    text.push_str(&pieces[(rng(&mut seed) as usize) % pieces.len()]);
                    if rng(&mut seed) % 3 == 0 {
                        text.push(' ');
                    }
                }
                let (mut sa, mut sb) = (0u32, 0u32);
                let (mut a, mut b) = (Vec::new(), Vec::new());
                for line in text.split('\n') {
                    a.clear();
                    b.clear();
                    spec.line_spans(line, &mut sa, &mut a);
                    spec.structure_spans(line, &mut sb, &mut b);
                    assert_eq!(sa, sb, "{d:?} 줄 끝 상태: {line:?}");
                    // 스팬은 (길이, 종류)의 이어 붙인 꼴 — 낱말 종류를 `Plain`으로 접고 이웃한 같은 종류를 합치면 구조 스팬과 같아야 한다.
                    let mut folded: Vec<(usize, TokenKind)> = Vec::new();
                    for &(n, k) in &a {
                        let k = if word(k) {
                            words += 1;
                            TokenKind::Plain
                        } else {
                            k
                        };
                        match folded.last_mut() {
                            Some(last) if last.1 == k => last.0 += n,
                            _ => folded.push((n, k)),
                        }
                    }
                    assert_eq!(folded, b, "{d:?} 스팬: {line:?}");
                }
                let opts = PairOpts::default();
                let full = Full(spec.clone());
                let (ta, tb) = (
                    PairTable::build(&text, Some(&full), opts),
                    PairTable::build(&text, Some(&*spec), opts),
                );
                assert_eq!(ta.len(), tb.len(), "{d:?} 쌍 수");
                for i in 0..ta.len() {
                    assert_eq!(ta.get(i), tb.get(i), "{d:?} 쌍 {i}");
                }
            }
            assert!(words > 100, "{d:?}: 낱말 갈래를 타지 않았다({words})");
        }
    }
    /// ★ T-555 사(12-28): 방언 전부의 강조 규격이 **조각 스캔을 지원**하고(기호 자료에 공백류 없음 = 긴 한 줄의 줄 안 체크포인트가
    /// 켜진다), 긴 한 줄에 편집을 한 건씩 거듭해도 증분 쌍 표(글자 단위 수렴 → 안 되면 줄 단위)가 처음부터 만든 표와 같다.
    #[test]
    fn inline_checkpoint_rebuild_matches_full_build_for_every_dialect() {
        use nexa_ctl::controls::pairs::Region;
        use std::borrow::Cow;
        fn rng(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }
        let reg = SyntaxRegistry::builtin();
        let opts = PairOpts::default();
        let mut seed = 0xD1B5_4A32_D192_ED03u64;
        for d in Dialect::ALL {
            let spec = reg.sql_for(d);
            assert!(
                spec.fragment_scan(),
                "{d:?}: 조각 스캔 미지원(기호 자료에 공백류)"
            );
            let hl: Option<&dyn Highlighter> = Some(&*spec);
            let mut words: Vec<String> = Vec::new();
            for set in [&spec.keywords, &spec.datatypes, &spec.functions] {
                let mut ws: Vec<&String> = set.iter().collect();
                ws.sort();
                words.extend(
                    ws.iter()
                        .step_by(ws.len() / 6 + 1)
                        .map(|w| w.to_lowercase()),
                );
            }
            // 본문 재료 = 닫힌 덩어리만 · 편집 재료 = 열린 주석 · 인용부호까지.
            let base = [
                " ",
                " ",
                "\t",
                "(",
                ")",
                "[",
                "]",
                "{",
                "}",
                "''",
                "1e-5",
                "값 ",
                ";",
                ",",
                ":b",
                "/* c ( */",
                "'s [ t'",
                "\"q\"",
                "x_1",
            ];
            let edits = [
                " ", "(", ")", "[", "]", "'", "\"", "`", "--", "#", "/*", "*/", "\\", "x", "값",
                "1e-5", ";", "$$",
            ];
            let mut cur: Vec<char> = "head (\n".chars().collect();
            while cur.len() < 40_000 {
                let k = (rng(&mut seed) as usize) % (base.len() + words.len());
                match base.get(k) {
                    Some(p) => cur.extend(p.chars()),
                    None => {
                        cur.extend(words[k - base.len()].chars());
                        cur.push(' ');
                    }
                }
            }
            cur.extend("\n) tail".chars());
            let text = |cur: &[char]| cur.iter().collect::<String>();
            let mut table = PairTable::build(&text(&cur), hl, opts);
            // 줄 시작 하나 + 줄 안 둘 이상(4만 자 줄 · 16,384자 간격).
            assert!(
                table.checkpoint_count() >= 3,
                "{d:?}: 줄 안 체크포인트 없음"
            );
            for step in 0..60 {
                // 긴 줄 안의 한 줄짜리 편집(개행을 넣거나 지우지 않는다).
                let at = 7 + (rng(&mut seed) as usize) % (cur.len() - 7 - 8);
                let del = (rng(&mut seed) as usize) % 9;
                let mut ins: Vec<char> = Vec::new();
                for _ in 0..(rng(&mut seed) % 4) {
                    ins.extend(edits[(rng(&mut seed) as usize) % edits.len()].chars());
                }
                let ins_n = ins.len();
                cur.splice(at..at + del, ins);
                let s = text(&cur);
                let lines: Vec<&str> = s.split('\n').collect();
                let (n, len) = (lines.len(), cur.len());
                let line_at = |l: usize| Cow::Borrowed(lines[l]);
                let inc = table
                    .rebuild_chars(line_at, n, len, hl, opts, 1, 7, (at, del, ins_n))
                    .unwrap_or_else(|| {
                        let end_char = 7 + lines[1].chars().count() + 1;
                        let changed = Region {
                            lo: 1,
                            hi: 2,
                            end_char,
                        };
                        table.rebuild_lines(line_at, n, len, hl, opts, changed)
                    });
                let full = PairTable::build(&s, hl, opts);
                assert_eq!(inc.pairs, full.pairs, "{d:?} step {step} at {at}");
                assert_eq!(inc.unmatched, full.unmatched, "{d:?} step {step} at {at}");
                assert_eq!(
                    inc.marks_in(0, len),
                    full.marks_in(0, len),
                    "{d:?} step {step} at {at}"
                );
                table = inc;
            }
        }
    }
}
