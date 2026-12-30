//! App — ★ **Ctrl 객체 하이퍼링크 + 설명 툴팁**(docs/77 §1-3 객체 척추 · docs/96 · T-256 · 사용자 09-29).
//!
//! Ctrl(맥 ⌘)을 누르는 동안: 활성 편집기의 SQL을 **위치·별칭 기준으로 분석**해 테이블/뷰 · 컬럼 · 프로시저/함수/패키지 참조를
//! 골라 링크로 삼고, 커서 아래 링크는 **설명(코멘트) 툴팁**(대상 우상단 · 설정 `objlink.tooltip_pos`) · 좌클릭 = 설명
//! 클립보드 복사(뒤에 다른 동작으로 바뀔 수 있음) · 우클릭 = 메뉴("설명 복사").
//!
//! **표시**(`objlink.display` · 사용자 09-29 2차): `all` = Ctrl 동안 전부 밑줄 · `hover`(기본) = 마우스 아래 링크 하나만 · `none` =
//! 그리지 않고 동작만. 링크는 **정상**(현재 연결 메타에서 확인 · `objlink.line_*`)과 **미확인**(객체 자리인데 메타에 없음 → 설명을
//! 가져올 수 없음 · `objlink.bad_*` 기본 = 밝은 벽돌색 물결)으로 나눠 색·두께·모양을 따로 그린다. 향상 모드(`perf::BOOST`)와 큰 파일
//! 모드는 표시를 `none`으로 고정한다(다시 그리기 0 · 기능은 유지). 큰 파일 모드 또는 `objlink.max_kb` 초과 문서는 **보이는 구간**
//! (문장 경계까지 넓힘)만 분석한다. 메타는 탐색기 스냅숏(단일 원천)만 읽고, 없는 컬럼은 요청해 둔다(지연 · 61 §1-8).

use crate::*;
use nexa_ctl::controls::ctxmenu::CtxItem;
use nexa_ctl::{LinkLine, LinkStyle};
use nsql_run::meta::{ColState, DetailState, Interner, ObjId, Snapshot};
use nsql_script::intel::{
    alias_table_scoped_in, context_at_flat, is_scope_separator, resolve_alias, Alias,
};
use nsql_script::outline::Word;

/// ★ 문장 하나의 **범위 별칭**(사용자 11-19 "한 문장이면 문장 전체의 객체 설명" · T-491): 종전에는 문장에 별칭 표가 하나(같은 이름 =
/// 바깥 것만)라 블록마다 `FROM t A`를 쓰면 안쪽 `A.컬럼`이 전부 인라인 뷰로 풀려 링크가 0개였다. 이제 토큰이 든 괄호 블록을 기준으로
/// 푼다(완성과 같은 `alias_table_scoped` · 안쪽이 이김). 문장당 낱말 분석 1회 · 블록(가장 안쪽 `(`)당 별칭 표 1회 · 토큰은 앞에서
/// 뒤로 오므로 괄호 스택을 이어서 민다(뒤로 가면 처음부터).
struct StmtScope<'t> {
    range: std::ops::Range<usize>,
    /// 문장 원문(낱말 위치의 기준 · 숨은 문자열 리터럴 판정).
    src: &'t str,
    ws: Vec<Word<'t>>,
    /// 다음에 볼 낱말 · 지금까지 열린 `(`의 낱말 색인.
    wi: usize,
    opens: Vec<usize>,
    /// 지금까지 지난 마지막 **가름 낱말**(`UNION`류 · `;`)의 색인 — 같은 괄호 층이라도 가지가 바뀌면 별칭 표가 다르다(11-19).
    sep: Option<usize>,
    /// ★ 지금 `;` 문장의 첫 낱말 색인(괄호 밖 `;` 다음 · 11-25) — 별칭 표는 이 문장 구간만 넘겨 만든다(문서 전체가 한 단위인
    ///   PL/SQL 패키지 본문에서 표 하나에 문서 전체를 훑던 것 = 크기의 제곱).
    seg: usize,
    last: usize,
    cache: HashMap<(Option<usize>, Option<usize>), Vec<Alias>>,
    dialect: Option<nsql_core::Dialect>,
}

impl<'t> StmtScope<'t> {
    fn new(
        text: &'t str,
        range: std::ops::Range<usize>,
        dialect: Option<nsql_core::Dialect>,
    ) -> Self {
        let s = text.get(range.clone()).unwrap_or("");
        let classes = nsql_script::lexer::classify(s);
        StmtScope {
            ws: nsql_script::outline::words(s, &classes),
            src: s,
            range,
            wi: 0,
            opens: Vec::new(),
            sep: None,
            seg: 0,
            last: 0,
            cache: HashMap::new(),
            dialect,
        }
    }

    /// 문서 바이트 위치 `b`의 토큰이 보는 별칭 표.
    fn aliases_at(&mut self, b: usize) -> &[Alias] {
        let rel = b.saturating_sub(self.range.start);
        if rel < self.last {
            self.wi = 0;
            self.opens.clear();
            self.sep = None;
            self.seg = 0;
        }
        self.last = rel;
        while self.wi < self.ws.len() && self.ws[self.wi].start < rel {
            match self.ws[self.wi].text {
                "(" => self.opens.push(self.wi),
                ")" => {
                    self.opens.pop();
                }
                _ => {
                    if is_scope_separator(&self.ws[self.wi]) {
                        self.sep = Some(self.wi);
                        if self.opens.is_empty() && self.ws[self.wi].text == ";" {
                            self.seg = self.wi + 1;
                        }
                    }
                }
            }
            self.wi += 1;
        }
        // 열쇠 = (가장 안쪽 괄호, 마지막 가름 낱말) — 어느 층에서든 가지가 바뀌면 가름 낱말을 지나므로 열쇠가 달라진다.
        let key = (self.opens.last().copied(), self.sep);
        let (ws, dialect, src) = (&self.ws, self.dialect, self.src);
        let (seg, wi, depth0) = (self.seg, self.wi, self.opens.len());
        self.cache.entry(key).or_insert_with(|| {
            // 문장 끝 = 지금 자리부터 괄호 밖 첫 `;`(없으면 끝).
            let mut depth = depth0;
            let mut end = ws.len();
            for (j, w) in ws.iter().enumerate().skip(wi) {
                match w.text {
                    "(" => depth += 1,
                    ")" => depth = depth.saturating_sub(1),
                    ";" if depth == 0 && !w.quoted => {
                        end = j;
                        break;
                    }
                    _ => {}
                }
            }
            alias_table_scoped_in(&ws[seg.min(end)..end], rel, dialect, src)
        })
    }
}

/// 링크 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkKind {
    Table,
    Column,
    Routine,
    /// ★ 제약(PK · UK · FK · CHECK · DEFAULT 이름 · T-315 10-08): `owner` = 테이블 · `name` = 제약 이름.
    Constraint,
    /// ★ 바인드 변수 `:이름`(T-153 ⑤ · 사용자 10-26 hover 값) — 카탈로그 아님 · `known` = 지금 값이 있는가 · 카드 = 값·타입·층(버튼 없음).
    Variable,
    /// ★ 치환 변수 `&이름`(DEFINE · 시스템 변수) — 카드 = 치환될 글.
    Macro,
}

/// ★ 본문의 변수 참조를 링크로(T-153 ⑤): `:이름`(`extract_binds` · 문자열·주석 밖) · `define_char`+식별자(`&&`는 둘째 `&`만 이름) —
/// 바이트 오프셋 → 글자 인덱스(`base` = 분석 구간 시작 글자) · `known` = 호스트가 준 존재 판정.
pub(crate) fn variable_links(
    text: &str,
    base: usize,
    define_char: Option<char>,
    has_bind: &dyn Fn(&str) -> bool,
    has_macro: &dyn Fn(&str) -> bool,
) -> Vec<Link> {
    // 바이트 → 글자 인덱스 표(끝 포함).
    let mut at_byte = vec![0usize; text.len() + 1];
    let mut ci = 0usize;
    for (bi, ch) in text.char_indices() {
        for k in 0..ch.len_utf8() {
            at_byte[bi + k] = ci;
        }
        ci += 1;
    }
    at_byte[text.len()] = ci;
    let mut out = Vec::new();
    for b in nsql_script::bind::extract_binds(text) {
        if b.name.is_empty() || b.name.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        out.push(Link {
            range: (base + at_byte[b.start], base + at_byte[b.end]),
            kind: LinkKind::Variable,
            schema: None,
            owner: None,
            known: has_bind(&b.name),
            name: b.name,
        });
    }
    if let Some(dc) = define_char {
        let classes = nsql_script::lexer::classify(text);
        let bytes = text.as_bytes();
        let dcb = dc as u32;
        let mut i = 0;
        while i < bytes.len() {
            if u32::from(bytes[i]) == dcb
                && classes.get(i) == Some(&nsql_script::lexer::Class::Code)
            {
                let start = i;
                i += 1;
                if i < bytes.len() && u32::from(bytes[i]) == dcb {
                    i += 1; // `&&이름`
                }
                let ns = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if i > ns && !bytes[ns].is_ascii_digit() {
                    let name = text[ns..i].to_ascii_uppercase();
                    out.push(Link {
                        range: (base + at_byte[start], base + at_byte[i]),
                        kind: LinkKind::Macro,
                        schema: None,
                        owner: None,
                        known: has_macro(&name),
                        name,
                    });
                }
                continue;
            }
            i += 1;
        }
    }
    out.sort_by_key(|l| l.range.0);
    out
}

/// 링크 하나(문자 인덱스 구간).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Link {
    pub range: (usize, usize),
    pub kind: LinkKind,
    pub schema: Option<String>,
    /// 컬럼 = 소속 테이블(별칭 풀이) · 루틴 = 패키지.
    pub owner: Option<String>,
    pub name: String,
    /// 현재 연결의 메타(카탈로그)에서 확인됐는가 — 아니면 미확인 스타일(설명 없음).
    pub known: bool,
}

impl Link {
    /// 표시 이름(`schema.owner.name` 중 있는 것 · `with_schema` = false면 스키마 접두 생략 — 설정 `objlink.show_schema` 기본 끔).
    pub(crate) fn qualified(&self, with_schema: bool) -> String {
        let mut s = String::new();
        if let (true, Some(sc)) = (with_schema, &self.schema) {
            s.push_str(sc);
            s.push('.');
        }
        if let Some(o) = &self.owner {
            s.push_str(o);
            s.push('.');
        }
        s.push_str(&self.name);
        s
    }
}

/// 객체 분류(메타 해석기가 돌려주는 것).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ObjClass {
    Relation,
    Routine,
    Package,
    Other,
}

/// 메타 해석 포트(순수 스캔이 호스트 메타를 묻는 창 · 시험 = 가짜 구현).
pub(crate) trait Resolver {
    /// 이름의 분류(메타에 없으면 None).
    fn object_class(&self, schema: Option<&str>, name: &str) -> Option<ObjClass>;
    /// 그 테이블에 이 컬럼이 있는가 — `Some(있다/없다)` · `None` = 컬럼 목록을 아직 모른다(호스트가 뒤에서 요청한다).
    fn has_column(&self, schema: Option<&str>, table: &str, col: &str) -> Option<bool>;
    /// 그 테이블에 이 제약(키)이 있는가 — `None` = 상세(키 목록)를 아직 모른다(T-315).
    fn has_constraint(&self, _schema: Option<&str>, _table: &str, _name: &str) -> Option<bool> {
        None
    }
}

/// 표시 방식(`objlink.display`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Display {
    All,
    #[default]
    Hover,
    None,
}

impl Display {
    fn parse(s: &str) -> Display {
        match s {
            "all" => Display::All,
            "none" => Display::None,
            _ => Display::Hover,
        }
    }
}

const RELATION_AFTER: &[&str] = &[
    "FROM", "JOIN", "INTO", "UPDATE", "TABLE", "DESC", "DESCRIBE", "TRUNCATE", "USING",
];

/// DDL 괄호 안에서 컬럼 정의가 아닌 첫 낱말(제약·키 절) — 키워드 표에 없더라도 컬럼으로 읽지 않는다(T-288).
const DDL_NOT_COLUMN: &[&str] = &[
    "CONSTRAINT",
    "PRIMARY",
    "FOREIGN",
    "UNIQUE",
    "CHECK",
    "INDEX",
    "KEY",
    "PERIOD",
    "LIKE",
    "PARTITION",
    "WITH",
    "ON",
    "TABLESPACE",
];
/// 절 표식: `CREATE/ALTER TABLE t (` 안 = 컬럼 정의 · `KEY (`/`UNIQUE (` 안 = 컬럼 목록.
const DDL_COLS: &str = "\u{1}DDL_COLS";
const DDL_KEYS: &str = "\u{1}DDL_KEYS";

/// ★ 문서 → 링크 목록(순수 · 토큰 = nsql-format 렉서 · 별칭 = nsql-script `context_at` 문장별 1회). 범위 = `text` 안의 문자 인덱스.
pub(crate) fn scan(
    text: &str,
    dialect: Option<nsql_core::Dialect>,
    res: &dyn Resolver,
) -> Vec<Link> {
    use nsql_format::{is_keyword, Kind};
    let toks = nsql_format::lex(text);
    let mut out = Vec::new();
    // 바이트 → 문자 인덱스(증분 커서).
    let mut cb = 0usize;
    let mut cc = 0usize;
    let mut char_at = |b: usize| -> usize {
        if b < cb {
            cb = 0;
            cc = 0;
        }
        cc += text[cb..b].chars().count();
        cb = b;
        cc
    };
    // 문장 문맥 캐시(별칭 표 · 문장 구간).
    let mut stmt: Option<StmtScope<'_>> = None;
    // 절 추적(괄호 깊이별 마지막 절).
    let mut clause: Vec<Option<String>> = vec![None];
    let sig = |k: usize| -> Option<&nsql_format::Token> {
        // k 앞의 주석 아닌 토큰.
        let mut j = k;
        while j > 0 {
            j -= 1;
            if !toks[j].is_comment() {
                return Some(&toks[j]);
            }
        }
        None
    };
    let next_sig = |k: usize| -> Option<&nsql_format::Token> {
        let mut j = k + 1;
        while j < toks.len() {
            if !toks[j].is_comment() {
                return Some(&toks[j]);
            }
            j += 1;
        }
        None
    };
    let is_relation = |schema: Option<&str>, name: &str| {
        res.object_class(schema, name) == Some(ObjClass::Relation)
    };
    // ★ T-288(사용자 10-07): `CREATE/ALTER TABLE t`의 `t`(토큰 index · 스키마 · 이름 · 실제 관계인가) — 뒤따르는 괄호 안 컬럼 정의 ·
    //   `KEY (…)`/`UNIQUE (…)` 목록 · `ADD`/`MODIFY` 컬럼을 **그 테이블의 컬럼**으로 푼다. 테이블이 메타에 없으면(새로 만드는 DDL) 컬럼은 링크하지 않는다.
    let mut ddl_table: Option<(usize, Option<String>, String, bool)> = None;
    // ★ T-315: `ALTER TABLE t ADD c1 T, c2 T …`(SQL Server · 괄호 없는 목록) — ADD 뒤 컬럼을 하나 읽으면 깊이 1의 `,` 다음 낱말도 컬럼.
    let mut ddl_add_list = false;
    for (i, t) in toks.iter().enumerate() {
        match t.kind {
            Kind::Punct if t.text == "(" => {
                let marker = match (&ddl_table, sig(i)) {
                    (Some((ti, ..)), Some(p)) if std::ptr::eq(p, &toks[*ti]) => {
                        Some(DDL_COLS.to_string())
                    }
                    (Some(_), Some(p)) if matches!(p.up().as_str(), "ADD" | "MODIFY") => {
                        Some(DDL_COLS.to_string())
                    }
                    // `KEY (`/`UNIQUE (` = 컬럼 목록 — CREATE TABLE 괄호 안이든 `ALTER TABLE t ADD CONSTRAINT pk PRIMARY KEY (`이든(T-315).
                    (Some(_), Some(p)) if matches!(p.up().as_str(), "KEY" | "UNIQUE") => {
                        Some(DDL_KEYS.to_string())
                    }
                    _ => None,
                };
                clause.push(marker);
                continue;
            }
            Kind::Punct if t.text == ")" => {
                if clause.len() > 1 {
                    clause.pop();
                }
                continue;
            }
            Kind::Punct if t.text == ";" => {
                clause.clear();
                clause.push(None);
                ddl_table = None;
                ddl_add_list = false;
                continue;
            }
            Kind::Word => {}
            _ => continue,
        }
        let up = t.up();
        if is_keyword(&up) {
            if matches!(
                up.as_str(),
                "SELECT"
                    | "FROM"
                    | "WHERE"
                    | "GROUP"
                    | "HAVING"
                    | "ORDER"
                    | "SET"
                    | "VALUES"
                    | "INTO"
                    | "UPDATE"
                    | "DELETE"
                    | "MERGE"
                    | "USING"
                    | "ON"
                    | "JOIN"
                    | "WITH"
            ) {
                if let Some(c) = clause.last_mut() {
                    *c = Some(up);
                }
            }
            continue;
        }
        // 다음이 `.`+이름이면 이 토큰은 한정자 — 마지막 이름에서 다룬다.
        if next_sig(i).is_some_and(|n| n.is_punct("."))
            && toks.get(i + 2).is_some_and(|n| n.kind == Kind::Word)
        {
            continue;
        }
        // 한정자 사슬(최대 둘).
        let mut quals: Vec<String> = Vec::new();
        let mut k = i;
        while k >= 2 && toks[k - 1].is_punct(".") && toks[k - 2].kind == Kind::Word {
            quals.insert(0, toks[k - 2].text.clone());
            k -= 2;
            if quals.len() == 2 {
                break;
            }
        }
        let head = k; // 사슬의 첫 토큰 index
        let prev = sig(head);
        let prev_up = prev.map(|p| p.up()).unwrap_or_default();
        // 별칭 정의 자리(`AS x` · `table x`)는 링크가 아니다 — 아래 규칙에 안 걸리면 자연히 빠진다.
        if prev_up == "AS" {
            continue;
        }
        // 문장 별칭 표.
        let b = t.span.0;
        let aliases: &[Alias] = {
            let fresh = match &stmt {
                Some(s) => !s.range.contains(&b),
                None => true,
            };
            if fresh {
                // 문장 구간만 여기서 얻고(별칭은 쓰지 않는다) 별칭은 토큰 위치마다 범위로 푼다.
                let c = context_at_flat(text, b, dialect);
                let r = if c.statement.is_empty() {
                    b..text.len()
                } else {
                    c.statement
                };
                stmt = Some(StmtScope::new(text, r, dialect));
            }
            stmt.as_mut().expect("stmt").aliases_at(b)
        };
        let cur_clause = clause.last().cloned().flatten();
        let relation_pos = (prev.is_some_and(|p| p.kind == Kind::Word)
            && RELATION_AFTER.contains(&prev_up.as_str()))
            || (prev.is_some_and(|p| p.is_punct(",")) && cur_clause.as_deref() == Some("FROM"));
        let a0 = char_at(toks[head].span.0);
        let a1 = char_at(t.span.1);
        let name = t.text.clone();
        // ★ T-315(사용자 10-08): SQL Server 확장 속성 프로시저(`sys.sp_add/update/dropextendedproperty`)의 **인자 문자열** 속 객체
        //   (`@level0name` 스키마 · `@level1name` 테이블/뷰/루틴 · `@level2name` 컬럼/제약)도 링크 — 루틴 링크 자체는 아래 보통 길로.
        if up.starts_with("SP_") && up.ends_with("EXTENDEDPROPERTY") {
            out.extend(extprop_links(&toks, i, &mut char_at, res));
        }
        // ★ T-315: `CONSTRAINT <이름>`(ADD/DROP CONSTRAINT · 컬럼 정의의 `CONSTRAINT DF_x DEFAULT` · CREATE TABLE 괄호 안) = 제약 링크
        //   (주인 = DDL 테이블 · 메타 상세의 키 목록으로 판정 · 테이블이 메타에 없으면 미확인).
        if let Some((_, dschema, dname, exists)) = &ddl_table {
            if quals.is_empty() && prev_up == "CONSTRAINT" {
                let known =
                    *exists && res.has_constraint(dschema.as_deref(), dname, &name) != Some(false);
                out.push(Link {
                    range: (a0, a1),
                    kind: LinkKind::Constraint,
                    schema: dschema.clone(),
                    owner: Some(dname.clone()),
                    name,
                    known,
                });
                continue;
            }
        }
        // ★ T-288: DDL 컬럼 자리 = `CREATE/ALTER TABLE t (` 안의 정의 첫 낱말(`(` 또는 `,` 다음) · `KEY/UNIQUE (` 목록 · `ADD/MODIFY col`.
        if let Some((_, dschema, dname, exists)) = &ddl_table {
            let in_ddl_paren = matches!(cur_clause.as_deref(), Some(c) if c == DDL_COLS || c == DDL_KEYS)
                && prev.is_some_and(|p| p.is_punct("(") || p.is_punct(","));
            // ADD/MODIFY/COLUMN/CHANGE 바로 뒤 · 또는 ADD 목록(SQL Server `ADD a T, b T`)의 `,` 뒤(T-315).
            let after_alter = clause.len() == 1
                && !relation_pos
                && (matches!(prev_up.as_str(), "ADD" | "MODIFY" | "COLUMN" | "CHANGE")
                    || (ddl_add_list && prev.is_some_and(|p| p.is_punct(","))));
            if after_alter && matches!(prev_up.as_str(), "ADD" | "COLUMN") {
                ddl_add_list = true;
            }
            if quals.is_empty()
                && (in_ddl_paren || after_alter)
                && !DDL_NOT_COLUMN.contains(&up.as_str())
            {
                if *exists {
                    let known = res.has_column(dschema.as_deref(), dname, &name) != Some(false);
                    out.push(Link {
                        range: (a0, a1),
                        kind: LinkKind::Column,
                        schema: dschema.clone(),
                        owner: Some(dname.clone()),
                        name,
                        known,
                    });
                }
                continue;
            }
        }
        let is_local = |n: &str| {
            aliases
                .iter()
                .any(|a| a.local && a.table.eq_ignore_ascii_case(n))
        };
        if relation_pos {
            if is_local(&name)
                || (quals.is_empty()
                    && aliases
                        .iter()
                        .any(|a| a.alias.eq_ignore_ascii_case(&name) && a.local))
            {
                continue;
            }
            // USING (서브쿼리) · 함수 테이블 등은 제외.
            if next_sig(i).is_some_and(|n| n.is_punct("(")) && prev_up == "USING" {
                continue;
            }
            let (schema, owner) = match quals.len() {
                0 => (None, None),
                1 => (Some(quals[0].clone()), None),
                _ => (Some(quals[0].clone()), Some(quals[1].clone())),
            };
            if owner.is_some() {
                // `schema.pkg.fn` 꼴은 루틴.
                let known = res.object_class(schema.as_deref(), owner.as_deref().unwrap_or(""))
                    == Some(ObjClass::Package);
                out.push(Link {
                    range: (a0, a1),
                    kind: LinkKind::Routine,
                    schema,
                    owner,
                    name,
                    known,
                });
            } else {
                // 관계 자리 = 구조적으로 테이블/뷰 — 메타에 있으면 정상, 없으면 미확인(설명 없음 · 벽돌색).
                let known = is_relation(schema.as_deref(), &name);
                // `CREATE/ALTER TABLE t` = 이어지는 컬럼 정의의 주인(T-288 · `TABLE` 앞이 CREATE/ALTER/TEMPORARY).
                if prev_up == "TABLE"
                    && sig(head)
                        .and_then(|p| toks.iter().position(|x| std::ptr::eq(x, p)))
                        // `sig`는 `&toks`만 잡는 Copy 클로저 — 값으로 넘겨도 뒤에서 그대로 쓴다(CI clippy 1.99 `needless_borrows_for_generic_args`).
                        .and_then(sig)
                        .is_some_and(|pp| {
                            matches!(pp.up().as_str(), "CREATE" | "ALTER" | "TEMPORARY")
                        })
                {
                    ddl_table = Some((i, schema.clone(), name.clone(), known));
                }
                out.push(Link {
                    range: (a0, a1),
                    kind: LinkKind::Table,
                    schema,
                    owner: None,
                    name,
                    known,
                });
            }
            continue;
        }
        let followed_by_paren = next_sig(i).is_some_and(|n| n.is_punct("("));
        match quals.len() {
            2 => {
                // schema.table.col 또는 schema.pkg.proc.
                let (sc, mid) = (&quals[0], &quals[1]);
                match res.object_class(Some(sc), mid) {
                    Some(ObjClass::Relation) => {
                        let known = res.has_column(Some(sc), mid, &name) != Some(false);
                        out.push(Link {
                            range: (a0, a1),
                            kind: LinkKind::Column,
                            schema: Some(sc.clone()),
                            owner: Some(mid.clone()),
                            name,
                            known,
                        })
                    }
                    Some(ObjClass::Package) => out.push(Link {
                        range: (a0, a1),
                        kind: LinkKind::Routine,
                        schema: Some(sc.clone()),
                        owner: Some(mid.clone()),
                        name,
                        known: true,
                    }),
                    _ => {}
                }
            }
            1 => {
                let q = &quals[0];
                if let Some(a) = resolve_alias(aliases, q) {
                    if !a.local {
                        // 별칭의 테이블 컬럼: 테이블이 메타에 없거나 컬럼이 없으면 미확인 · 컬럼 목록을 아직 모르면 일단 정상.
                        let known = is_relation(a.schema.as_deref(), &a.table)
                            && res.has_column(a.schema.as_deref(), &a.table, &name) != Some(false);
                        out.push(Link {
                            range: (a0, a1),
                            kind: LinkKind::Column,
                            schema: a.schema.clone(),
                            owner: Some(a.table.clone()),
                            name,
                            known,
                        });
                    } else if let Some(d) = a.derived.as_ref() {
                        // ★ 인라인 뷰·CTE 컬럼(11-19): 실테이블 컬럼을 그대로 내보낸 것이면 그 원본으로 링크(설명·카드가 원본을 보인다) ·
                        //   `*`로 내보낸 실테이블이 그 컬럼을 가졌으면 그 테이블 · 식·집계는 링크 없음. 확인된 것만(미확인 표시 금지).
                        let origin = d.origin(&name).cloned().or_else(|| {
                            d.stars
                                .iter()
                                .find(|(s, t)| res.has_column(s.as_deref(), t, &name) == Some(true))
                                .map(|(s, t)| (s.clone(), t.clone(), name.clone()))
                        });
                        if let Some((schema, table, col)) = origin {
                            if is_relation(schema.as_deref(), &table)
                                && res.has_column(schema.as_deref(), &table, &col) != Some(false)
                            {
                                out.push(Link {
                                    range: (a0, a1),
                                    kind: LinkKind::Column,
                                    schema,
                                    owner: Some(table),
                                    name: col,
                                    known: true,
                                });
                            }
                        }
                    }
                    continue;
                }
                match res.object_class(None, q) {
                    Some(ObjClass::Package) => out.push(Link {
                        range: (a0, a1),
                        kind: LinkKind::Routine,
                        schema: None,
                        owner: Some(q.clone()),
                        name,
                        known: true,
                    }),
                    Some(ObjClass::Relation) => {
                        let known = res.has_column(None, q, &name) != Some(false);
                        out.push(Link {
                            range: (a0, a1),
                            kind: LinkKind::Column,
                            schema: None,
                            owner: Some(q.clone()),
                            name,
                            known,
                        })
                    }
                    _ => match res.object_class(Some(q), &name) {
                        Some(ObjClass::Relation) => out.push(Link {
                            range: (a0, a1),
                            kind: LinkKind::Table,
                            schema: Some(q.clone()),
                            owner: None,
                            name,
                            known: true,
                        }),
                        Some(ObjClass::Routine) => out.push(Link {
                            range: (a0, a1),
                            kind: LinkKind::Routine,
                            schema: Some(q.clone()),
                            owner: None,
                            name,
                            known: true,
                        }),
                        // ★ 적힌 스키마에 없는 한정 이름(사용자 10-08 "`CREATE … APPDB.SP_X`인데 이 서버엔 APPDB_SB에만 있다 ·
                        //   Ctrl을 눌러도 링크가 없다"): DDL 머리 자리(`PROCEDURE/TABLE … 뒤`)나 호출 꼴 `(`이면 **미확인 링크**(벽돌색)로
                        //   남겨 툴팁 "(APPDB에 없음 · APPDB_SB에 있음)"과 우클릭 "다른 스키마의 같은 이름 ▸"이 닿게 한다.
                        _ => {
                            let head = ddl_head_kind(&prev_up);
                            let exec = matches!(prev_up.as_str(), "EXEC" | "EXECUTE" | "CALL");
                            if followed_by_paren || head.is_some() || exec {
                                out.push(Link {
                                    range: (a0, a1),
                                    kind: if followed_by_paren || exec {
                                        LinkKind::Routine
                                    } else {
                                        head.unwrap_or(LinkKind::Table)
                                    },
                                    schema: Some(q.clone()),
                                    owner: None,
                                    name,
                                    known: false,
                                });
                            }
                        }
                    },
                }
            }
            _ => {
                // ★ `EXEC proc @a = 1`(괄호 없는 호출 · SQL Server · 사용자 10-08) = 루틴 링크(메타에 없으면 미확인).
                if quals.is_empty() && matches!(prev_up.as_str(), "EXEC" | "EXECUTE" | "CALL") {
                    let known = matches!(
                        res.object_class(None, &name),
                        Some(ObjClass::Routine | ObjClass::Package)
                    );
                    out.push(Link {
                        range: (a0, a1),
                        kind: LinkKind::Routine,
                        schema: None,
                        owner: None,
                        name,
                        known,
                    });
                    continue;
                }
                // ★ T-315: `스키마.테이블.컬럼`(`COMMENT ON COLUMN s.t.c` · PG) — 둘째 한정자가 관계면 컬럼 링크.
                if quals.len() == 2 && is_relation(Some(&quals[0]), &quals[1]) {
                    let known = res.has_column(Some(&quals[0]), &quals[1], &name) != Some(false);
                    out.push(Link {
                        range: (a0, a1),
                        kind: LinkKind::Column,
                        schema: Some(quals[0].clone()),
                        owner: Some(quals[1].clone()),
                        name,
                        known,
                    });
                    continue;
                }
                if followed_by_paren {
                    if matches!(
                        res.object_class(None, &name),
                        Some(ObjClass::Routine | ObjClass::Package)
                    ) {
                        out.push(Link {
                            range: (a0, a1),
                            kind: LinkKind::Routine,
                            schema: None,
                            owner: None,
                            name,
                            known: true,
                        });
                    }
                    continue;
                }
                if aliases.iter().any(|a| a.alias.eq_ignore_ascii_case(&name)) {
                    continue;
                }
                // 접두 없는 컬럼 = 문장의 별칭 테이블 중 그 컬럼을 가진 첫 테이블(컬럼 목록을 모르면 요청만).
                if let Some(a) = aliases
                    .iter()
                    .filter(|a| !a.local)
                    .find(|a| res.has_column(a.schema.as_deref(), &a.table, &name) == Some(true))
                {
                    out.push(Link {
                        range: (a0, a1),
                        kind: LinkKind::Column,
                        schema: a.schema.clone(),
                        owner: Some(a.table.clone()),
                        name,
                        known: true,
                    });
                }
            }
        }
    }
    out
}

/// 상태(App 필드).
#[derive(Default)]
pub(crate) struct ObjLinks {
    pub active: bool,
    pub tab: u64,
    pub rev: u64,
    /// 분석에 쓴 메타 스냅숏 stamp — 메타가 채워지면(컬럼·상세 도착) 다시 판정한다.
    pub stamp: u64,
    /// ★ 분석에 쓴 **세션 키**(세션 id · 현재 스키마 · 계정) — 탭의 연결이 바뀌면 다시 판정한다(사용자 09-30 "APPDB/EDU01 전환
    ///   뒤 이전 세션의 판정이 남아 있었다").
    pub sess_key: String,
    /// 분석한 문자 구간 — 전체면 `(0, len)` · 부분(큰 파일)이면 보이는 구간을 문장 경계까지 넓힌 것.
    pub region: (usize, usize),
    pub partial: bool,
    pub display: Display,
    pub links: Vec<Link>,
    pub hot: Option<usize>,
    /// 우클릭 메뉴가 가리키는 링크.
    pub menu_link: Option<usize>,
    /// ★ 머무름 모드(T-179 ③ · `objlink.hover_ms`): Ctrl 없이 포인터가 객체 이름 위에 머물러 분석이 켜진 상태 — 툴팁만
    /// (밑줄 없음 · 클릭 동작 없음) · 포인터가 링크를 벗어나거나 키를 치면 끝난다.
    pub hover: bool,
    /// 머무름 판정 시각·자리(포인터가 멈춘 뒤 `hover_ms`).
    pub hover_due: Option<std::time::Instant>,
    pub hover_at: Option<Point>,
    /// ★ hover 카드(T-179 ③ · 77 §1-3): 마지막 그리기의 카드 자리와 버튼 — 포인터가 카드 안이면 링크를 떠나도 유지 ·
    /// 클릭은 버튼으로(편집기로 가지 않는다). 툴팁이 없으면 None.
    pub card: Option<CardLayout>,
    /// MouseDown으로 누른 카드 버튼 id — 같은 버튼 위에서 놓으면 동작(사용자 10-06 "마우스업에서 동작").
    pub card_pressed: Option<&'static str>,
    /// ★ 결과 열 머리 hover 카드(사용자 10-07): 머문 열 · 머리 칸(카드 앵커) · 머문 시작 · 띄웠으면 합성 링크 번호(목록 끝).
    pub header: Option<HeaderCard>,
    /// ★ 카드 영역 안 **다른 링크 위 머무름**(사용자 10-21 "카드가 윗줄을 덮어 `M.PROJECT_CD`로 옮겨도 카드가 안 바뀐다"): 카드 영역에선
    /// 버튼까지 가는 길에 카드를 지키려고 같은 줄 띠에서만 즉시 바꾸는데(`switch_allowed_in_zone`), 다른 줄의 링크 위에 `objlink.hover_ms`
    /// 만큼 머무르면 그 링크로 바꾼다(버튼 위는 제외). (링크 번호 · 자리 · 마감).
    pub zone_switch: Option<(usize, Point, std::time::Instant)>,
}

/// 열 머리 hover 카드 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeaderCard {
    pub col: String,
    pub anchor: Rect,
    pub since: std::time::Instant,
    pub link: Option<usize>,
}

/// hover 카드 배치(그리기가 채우고 사건 처리가 읽는다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CardLayout {
    pub rect: Rect,
    /// (버튼 id, 사각형, 활성).
    pub buttons: Vec<(&'static str, Rect, bool)>,
    /// 카드가 가리키는 링크.
    pub link: usize,
    /// 링크 글자 사각형(카드의 기준) — 링크에서 카드로 건너가는 "다리" 영역 판정에.
    pub anchor: Rect,
}

/// 포인터가 카드 **영역**(카드 ∪ 링크 글자의 둘레 상자 + 여유 `pad`) 안인가 — 링크에서 카드로 마우스를 옮기는 동안
/// 둘 사이 빈 틈(4~6 px)과 비스듬한 경로에서 카드가 사라지지 않게(사용자 10-06 "마우스를 움직이면 사라져서 클릭 불가").
fn card_zone_contains(card: Rect, anchor: Rect, pad: i32, p: Point) -> bool {
    let u = card.union(&anchor);
    Rect::new(u.x - pad, u.y - pad, u.w + pad * 2, u.h + pad * 2).contains(p)
}

/// ★ 카드 영역 안 다른 줄의 링크 = **머무름 교체** 대상인가(사용자 10-21 · 순수): 포인터 아래 링크(`other`)가 지금 hot과 다르고 · 카드 영역
/// 안이며 · 같은 줄 띠가 아니어서 즉시 교체가 막혔을 때 Some((그 링크, 머무름 배수)). 카드 **버튼** 위 = 누르려는 중일 수 있어 **2배**
/// 머무름(위로 뜬 카드의 버튼 줄은 늘 바로 윗줄을 덮으므로 제외하면 사용자 상황에서 교체가 영영 안 된다 · 협업 V1 관찰).
fn zone_dwell_target(
    other: Option<usize>,
    hot: Option<usize>,
    in_zone: bool,
    same_line: bool,
    over_button: bool,
) -> Option<(usize, u32)> {
    let k = other?;
    (Some(k) != hot && in_zone && !same_line).then_some((k, if over_button { 2 } else { 1 }))
}

/// 카드 영역 안에서 **다른 링크로 바꿔도 되는가** — 링크와 같은 줄 띠(앵커의 세로 범위)에서만(이웃 단어 위에서는 바뀐다 · 10-06 결함) ·
/// 카드로 올라가는 길에 지나는 **다른 줄**의 링크는 무시한다(사용자 10-08 "PLAN_VER_ID 카드가 마우스를 움직이면 사라짐" = 카드와 링크
/// 사이 줄의 테이블 링크를 지나며 hot이 바뀌어 카드가 교체·소멸했다).
fn switch_allowed_in_zone(anchor: Rect, p: Point) -> bool {
    p.y >= anchor.y && p.y < anchor.bottom()
}

/// 카드·툴팁의 세로 자리 — 정방향(`pos`의 위/아래)이 호스트 세로 범위 밖이면 **반대쪽**(링크 아래 ↔ 위)으로 뒤집는다
/// (61 §2-2 "정방향 → 반대쪽 → 밀어 넣기"). 밀어 넣기만 하면 링크 줄과 그 오른쪽 글자를 덮었다(협업 V1 10-06 관찰 ①②).
/// `host_y`/`host_bottom` = 호스트 세로 범위 · 반대쪽도 안 들어가면 정방향 값 그대로(호출자가 밀어 넣는다).
fn flip_vertical(pos: &str, anchor: Rect, h: i32, gap: i32, host_y: i32, host_bottom: i32) -> i32 {
    let above = anchor.y - gap - h;
    let below = anchor.bottom() + gap;
    let wants_above = !matches!(pos, "bottom_right" | "bottom_left");
    if wants_above {
        if above >= host_y || below + h > host_bottom {
            above
        } else {
            below
        }
    } else if below + h <= host_bottom || above < host_y {
        below
    } else {
        above
    }
}

/// 부분 분석 때 보이는 구간 밖으로 문장 경계(`;`)를 찾는 최대 글자 수.
const REGION_REACH: usize = 64 * 1024;

/// ★ 시스템 객체 분류(10-01 ㉙ · 사용자 "`DBMS_XPLAN.DISPLAY_CURSOR` 같은 시스템 객체는 Ctrl 링크가 안 된다"): 메타(탐색기 스냅숏)에
///   없는 이름을 nsql-script 내장 표로 — 시스템 패키지(`builtins::package` · Oracle `DBMS_*`/`UTL_*`) = Package · 사전 객체
///   (`builtins::system_objects` · `ALL_TABLES` · `DUAL` · `sys.objects` …) = Relation. 스키마가 있으면 `SYS`/`PUBLIC`/`sys`만(그 밖은 사용자
///   스키마 = 메타가 답할 일). 순수 함수.
pub(crate) fn builtin_class(
    dialect: Option<nsql_core::Dialect>,
    schema: Option<&str>,
    name: &str,
) -> Option<ObjClass> {
    use nsql_script::builtins;
    if schema
        .is_some_and(|s| !matches!(s.to_ascii_uppercase().as_str(), "SYS" | "PUBLIC" | "SYSTEM"))
    {
        // `sys.objects`(SQL Server)처럼 사전 객체 자체가 접두를 가진 것은 아래 전체 이름 비교로.
        let full = format!("{}.{name}", schema.unwrap_or(""));
        return builtins::system_objects(dialect)
            .iter()
            .any(|o| o.eq_ignore_ascii_case(&full))
            .then_some(ObjClass::Relation);
    }
    if builtins::package(dialect, name).is_some() {
        return Some(ObjClass::Package);
    }
    builtins::system_objects(dialect)
        .iter()
        .any(|o| {
            o.eq_ignore_ascii_case(name)
                || o.rsplit_once('.')
                    .is_some_and(|(_, n)| n.eq_ignore_ascii_case(name))
        })
        .then_some(ObjClass::Relation)
}

/// 탐색기 스냅숏 위의 해석기 — 없는 컬럼은 `needs`에 모아 호스트가 요청한다(지연 로딩 · 61 §1-8).
pub(crate) struct SnapResolver<'a> {
    names: &'a Interner,
    snap: &'a Snapshot,
    /// 방언(시스템 객체 폴백 `builtin_class` · ㉙).
    dialect: Option<nsql_core::Dialect>,
    needs: std::cell::RefCell<Vec<(Option<String>, String)>>,
    /// 탭 세션의 현재 스키마(서버 답 → 접속 `?schema=` → 사용자) — 스냅숏의 현재 스키마 대신(같은 서버 다른 계정 · 사용자 09-30).
    cur: Option<String>,
    /// 접근성(96 §6): 세션 계정 · 이 서버 메타를 수집한 계정 — 다른 스키마의 객체는 둘이 같을 때만 "보인다".
    session_user: Option<String>,
    collector: Option<String>,
}

/// ★ 세션이 그 스키마의 객체에 닿을 수 있는가(96 §6 · 사용자 09-30 "권한 없는 행위·설명·접근이 허용되는 것처럼 보이면 안 된다"):
/// 자기 현재 스키마 · PUBLIC · 그 서버 메타를 **자기 계정이 수집**했을 때(권한 필터가 이미 자기 것). 다른 계정이 수집한 다른 스키마는
/// 메타에 있어도 없는 객체. 순수 함수.
pub(crate) fn schema_visible(
    obj_schema: &str,
    cur: Option<&str>,
    session_user: Option<&str>,
    collector: Option<&str>,
) -> bool {
    if obj_schema.eq_ignore_ascii_case("public") {
        return true;
    }
    if cur.is_some_and(|c| c.eq_ignore_ascii_case(obj_schema)) {
        return true;
    }
    match (session_user, collector) {
        (Some(u), Some(c)) => u.eq_ignore_ascii_case(c),
        _ => false,
    }
}

impl<'a> SnapResolver<'a> {
    /// ★ T-372: 다른 기능(오류 위치 고급 분석)이 같은 판정 규칙으로 스냅숏을 보게 — 필드는 비공개 그대로.
    pub(crate) fn new(
        names: &'a Interner,
        snap: &'a Snapshot,
        dialect: Option<nsql_core::Dialect>,
        cur: Option<String>,
        session_user: Option<String>,
        collector: Option<String>,
    ) -> Self {
        SnapResolver {
            names,
            snap,
            dialect,
            needs: std::cell::RefCell::new(Vec::new()),
            cur,
            session_user,
            collector,
        }
    }
}

/// ★ T-372 오류 위치 고급 분석의 메타 포트 — 스냅숏(캐시)만 · 왕복 0. "알려짐"은 느슨하게(어느 스키마든 그 이름이 있으면) — 목적이
///   오타 후보에서 **빼는** 것이므로 넓게 보는 쪽이 헛후보를 줄인다(접근성 판정은 Ctrl 링크 몫).
impl nsql_script::errsuspect::Known for SnapResolver<'_> {
    fn has_object(&self, name: &str) -> bool {
        self.resolve(None, name).is_some()
            || !self.snap.lookup_any_schema(self.names, name).is_empty()
    }
    fn has_column(&self, schema: Option<&str>, table: &str, col: &str) -> Option<bool> {
        Resolver::has_column(self, schema, table, col)
    }
}

impl SnapResolver<'_> {
    fn resolve(&self, schema: Option<&str>, name: &str) -> Option<ObjId> {
        // ★ SQL Server(10-01 ㉗-i · 매트릭스 A9): 이름 해석은 현재 스키마(로그인 기본 · master에선 `guest`) → 없으면 **dbo**(서버 규칙).
        let id = self
            .snap
            .lookup_resolvable_from(self.names, schema, self.cur.as_deref(), name)
            .or_else(|| {
                (self.dialect == Some(nsql_core::Dialect::Mssql)
                    && schema.is_none()
                    && !self
                        .cur
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case("dbo")))
                .then(|| {
                    self.snap
                        .lookup_resolvable_from(self.names, None, Some("dbo"), name)
                })
                .flatten()
            })?;
        let o = self.snap.object(id)?;
        schema_visible(
            self.names.get(o.schema),
            self.cur.as_deref(),
            self.session_user.as_deref(),
            self.collector.as_deref(),
        )
        .then_some(id)
    }
}

impl SnapResolver<'_> {
    /// ★ T-257: 서버에서 읽은 SYS 패키지 이름(사전 버킷 `$dict`의 Package · 접속 뒤 한 번) — 정적 표(22개) 밖의 `DBMS_*`·`UTL_*`도
    ///   링크가 된다. 접두는 [`builtin_class`]와 같이 없거나 `SYS`/`PUBLIC`/`SYSTEM`만 · 버킷이 아직 없으면 None(정적 표로).
    fn dict_package(&self, schema: Option<&str>, name: &str) -> Option<ObjClass> {
        if schema.is_some_and(|s| {
            !matches!(s.to_ascii_uppercase().as_str(), "SYS" | "PUBLIC" | "SYSTEM")
        }) {
            return None;
        }
        let id = self
            .snap
            .lookup(self.names, Some(nsql_catalog::DICT_SCHEMA), name)?;
        (self.snap.object(id)?.kind == nsql_catalog::ObjectKind::Package)
            .then_some(ObjClass::Package)
    }
}

impl Resolver for SnapResolver<'_> {
    fn has_constraint(&self, schema: Option<&str>, table: &str, name: &str) -> Option<bool> {
        let id = self.resolve(schema, table)?;
        match self.snap.detail(id) {
            DetailState::Loaded { detail, .. } => Some(
                detail
                    .keys
                    .iter()
                    .any(|k| self.names.get(k.name).eq_ignore_ascii_case(name)),
            ),
            _ => None,
        }
    }
    fn object_class(&self, schema: Option<&str>, name: &str) -> Option<ObjClass> {
        // 서버가 풀 수 있고 이 세션이 닿을 수 있는 이름만 정상(96 §6) · 메타에 없으면 시스템 객체 표(㉙).
        let Some(id) = self.resolve(schema, name) else {
            return self
                .dict_package(schema, name)
                .or_else(|| builtin_class(self.dialect, schema, name));
        };
        let o = self.snap.object(id)?;
        use nsql_catalog::ObjectKind as K;
        Some(match o.kind {
            K::Table
            | K::View
            | K::MaterializedView
            | K::Synonym
            | K::ExternalTable
            | K::ForeignTable => ObjClass::Relation,
            K::Procedure | K::Function | K::Aggregate => ObjClass::Routine,
            K::Package | K::PackageBody => ObjClass::Package,
            _ => ObjClass::Other,
        })
    }
    fn has_column(&self, schema: Option<&str>, table: &str, col: &str) -> Option<bool> {
        let id = self.resolve(schema, table)?;
        match self.snap.columns(id) {
            ColState::Loaded { cols, .. } => Some(
                cols.iter()
                    .any(|c| self.names.get(c.name).eq_ignore_ascii_case(col)),
            ),
            ColState::Unknown => {
                let key = (schema.map(String::from), table.to_string());
                let mut n = self.needs.borrow_mut();
                if !n.contains(&key) {
                    n.push(key);
                }
                None
            }
            _ => None,
        }
    }
}

/// 설정의 색(`#RRGGBB[AA]` · 빈 값/형식 오류 = None).
/// 컬럼 링크 툴팁의 이름 줄에 붙는 글 — `타입[ NOT NULL][ DEFAULT 식]`(T-257 · 기본값은 카탈로그가 준 식 그대로 · 한 줄로 ·
/// 길면 40자에서 `…`). 기본값이 비었거나 타입이 비면 그 조각은 붙이지 않는다.
fn col_type_label(data_type: &str, nullable: Option<bool>, default: Option<&str>) -> String {
    const DEFAULT_MAX: usize = 40;
    let mut t = data_type.to_string();
    if nullable == Some(false) {
        t.push_str(" NOT NULL");
    }
    let d: String = default
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !d.is_empty() && !t.trim().is_empty() {
        t.push_str(" DEFAULT ");
        if d.chars().count() > DEFAULT_MAX {
            t.extend(d.chars().take(DEFAULT_MAX - 1));
            t.push('…');
        } else {
            t.push_str(&d);
        }
    }
    t
}

/// 루틴 링크 툴팁의 시그니처 — `(이름 부가, …)`(T-257 · 부가 = 카탈로그가 준 타입 · 모드 그대로 · 인자 없음 = `()`).
fn routine_signature(args: &[(&str, &str)]) -> String {
    let parts: Vec<String> = args
        .iter()
        .map(|(n, d)| match (n.trim(), d.trim()) {
            (n, "") => n.to_string(),
            ("", d) => d.to_string(),
            (n, d) => format!("{n} {d}"),
        })
        .collect();
    format!("({})", parts.join(", "))
}

fn color_opt(settings: &Settings, key: &str) -> Option<nexa_ctl::Color> {
    let v = settings.get(key).unwrap_or("").trim();
    nexa_ctl::rgba_from_hex(v).map(|rgba| nexa_ctl::Color(rgba >> 8))
}

fn line_opt(settings: &Settings, key: &str) -> LinkLine {
    match settings.get(key).unwrap_or("solid") {
        "dashed" => LinkLine::Dashed,
        "dotted" => LinkLine::Dotted,
        "wavy" => LinkLine::Wavy,
        "wavy_dashed" => LinkLine::WavyDashed,
        _ => LinkLine::Solid,
    }
}

impl App {
    /// 기능이 지금 켜질 수 있는가(설정).
    fn objlink_enabled(&self) -> bool {
        self.settings.flag("objlink.enabled")
    }

    /// ★ 링크 분석을 일으키는 "Ctrl 홀드"인가(11-25): Ctrl이 눌려 있고 켜진(`armed`) 상태 — 단축키(Ctrl+C·V…)의 Ctrl은 아니다.
    pub(crate) fn link_primary(&self) -> bool {
        self.primary && self.primary_armed
    }

    /// Ctrl 눌림이 바뀔 때(`ModifiersChanged`): 새로 눌렸으면 시각을 적고(지연 0 = 즉시 켬), 뗐으면 지운다. 반환 = 지연 마감(깨울 시각).
    pub(crate) fn link_hold_set(&mut self, was: bool, now: Instant) {
        if self.primary && !was {
            self.primary_since = Some(now);
            self.primary_chord = false;
            self.primary_armed = self.link_hold_delay().is_zero();
        } else if !self.primary {
            self.primary_since = None;
            self.primary_chord = false;
            self.primary_armed = false;
        }
    }

    fn link_hold_delay(&self) -> Duration {
        Duration::from_millis(self.settings.int("objlink.hold_ms").clamp(0, 2000) as u64)
    }

    /// 명령·자체 시험이 "Ctrl을 잠시 누른 것으로 치고" 분석할 때: 눌림과 켜짐을 함께 올리고 종전 값을 돌려준다.
    pub(crate) fn link_force_on(&mut self) -> (bool, bool) {
        let was = (self.primary, self.primary_armed);
        self.primary = true;
        self.primary_armed = true;
        was
    }

    pub(crate) fn link_force_restore(&mut self, was: (bool, bool)) {
        (self.primary, self.primary_armed) = was;
    }

    /// 창 사건 하나를 본다: 수식키가 아닌 키 누름 = 단축키(이번 홀드는 분석하지 않는다 · 켜져 있었으면 걷는다) ·
    /// 마우스 이동/누름 = 링크를 쓰려는 것(즉시 켠다 · Ctrl+클릭이 지연을 기다리지 않게).
    pub(crate) fn link_hold_event(&mut self, ev: &WindowEvent) {
        if !self.primary {
            return;
        }
        match ev {
            WindowEvent::KeyboardInput { event: k, .. }
                if k.state == ElementState::Pressed && !is_modifier_key(&k.logical_key) =>
            {
                let was = self.primary_armed;
                self.primary_chord = true;
                self.primary_armed = false;
                if was {
                    self.objlink_sync();
                }
            }
            WindowEvent::CursorMoved { .. } | WindowEvent::MouseInput { .. }
                if !self.primary_armed && !self.primary_chord =>
            {
                self.primary_armed = true;
                self.objlink_sync();
            }
            _ => {}
        }
    }

    /// 틱: 지연이 지났으면 켜고 분석한다. 반환 = 아직 기다리는 중이면 마감 시각(이벤트 루프가 그때 깨운다).
    pub(crate) fn link_hold_tick(&mut self, now: Instant) -> Option<Instant> {
        if !self.primary || self.primary_armed || self.primary_chord {
            return None;
        }
        let due = self.primary_since? + self.link_hold_delay();
        if now >= due {
            self.primary_armed = true;
            self.objlink_sync();
            return None;
        }
        Some(due)
    }

    /// ★ hover 카드(설명 툴팁)를 쓸 수 있는가(사용자 10-13): 설정 `objlink.tooltip`(향상 모드 = FORCED off) · 큰 파일 모드 = 끔 ·
    /// 문서가 `ctrl.off_kb`(줄 끝 라벨과 같은 "끄는 용량" 단계 · 0 = 무제한)보다 크면 끔.
    pub(crate) fn objlink_tooltip_on(&self) -> bool {
        if !self.settings.flag("objlink.tooltip") {
            return false;
        }
        let i = self.editors.active();
        if self.editors.is_large(i) {
            return false;
        }
        let off_kb = self.settings.int("ctrl.off_kb").max(0) as usize;
        off_kb == 0 || self.editors.cur().buf().len_bytes() / 1024 <= off_kb
    }

    /// 이 탭에 써도 되는가: SQL 구문만(큰 파일·크기 상한은 끄지 않고 **부분 분석**으로 간다).
    fn objlink_suitable(&self) -> bool {
        self.editors.syntax_name() == "SQL"
    }

    /// 실제 표시 방식 — 향상 모드(`perf::BOOST` = none 강제)와 큰 파일 모드는 `none`(다시 그리기 0 · 동작은 유지).
    pub(crate) fn objlink_display(&self) -> Display {
        if self.editors.is_large(self.editors.active()) {
            return Display::None;
        }
        // 머무름 모드(Ctrl 없음) = 툴팁만 — 밑줄은 Ctrl을 눌렀을 때의 것.
        if !self.primary && self.objlinks.hover {
            return Display::None;
        }
        Display::parse(
            self.settings
                .effective("objlink.display")
                .unwrap_or("hover"),
        )
    }

    /// 부분 분석인가: 큰 파일 모드 · 문서가 `objlink.max_kb`(0 = 무제한)보다 클 때.
    pub(crate) fn objlink_partial(&self) -> bool {
        if self.editors.is_large(self.editors.active()) {
            return true;
        }
        let max_kb = self.settings.int("objlink.max_kb").max(0) as usize;
        max_kb > 0 && self.editors.cur().buf().len_bytes() > max_kb * 1024
    }

    /// ★ 밑줄 스타일(`objlink.line_*` 정상 · `objlink.bad_*` 미확인)을 전 편집기에 적용(설정 변경 · 기동).
    pub(crate) fn apply_objlink_style(&mut self) {
        let s = &self.settings;
        let ok = LinkStyle {
            color: color_opt(s, "objlink.line_color"),
            width: s.int("objlink.line_width").clamp(0, 4) as i32,
            line: line_opt(s, "objlink.line_style"),
        };
        let bad = LinkStyle {
            color: color_opt(s, "objlink.bad_color"),
            width: s.int("objlink.bad_width").clamp(0, 4) as i32,
            line: line_opt(s, "objlink.bad_style"),
        };
        if self.editors.set_link_styles(ok, bad) && self.objlinks.active {
            self.redraw();
        }
    }

    /// 표시 방식에 따라 편집기에 넣을 밑줄 구간 — 바뀌었으면 true.
    fn objlink_apply_marks(&mut self) -> bool {
        // 상시 설명 모드로만 분석이 살아 있을 때(Ctrl 없음 · 머무름 없음)는 밑줄·강조 없음(docs/111).
        let display = if self.primary || self.objlinks.hover {
            self.objlinks.display
        } else {
            Display::None
        };
        let marks: Vec<(usize, usize, bool)> = match display {
            Display::All => self
                .objlinks
                .links
                .iter()
                .map(|l| (l.range.0, l.range.1, l.known))
                .collect(),
            Display::Hover => self
                .objlinks
                .hot
                .and_then(|k| self.objlinks.links.get(k))
                .map(|l| vec![(l.range.0, l.range.1, l.known)])
                .unwrap_or_default(),
            Display::None => Vec::new(),
        };
        let hot = match display {
            Display::None => None,
            _ => self
                .objlinks
                .hot
                .and_then(|k| self.objlinks.links.get(k))
                .map(|l| l.range),
        };
        let tb = self.editors.cur_mut();
        let a = tb.set_link_marks(marks);
        let b = tb.set_link_hot(hot);
        a || b
    }

    /// 분석 구간: 전체 또는(부분) 보이는 구간을 앞뒤 `;`까지 넓힌 것(없으면 `REGION_REACH`까지).
    fn objlink_region(&self, partial: bool) -> Option<(usize, usize)> {
        let buf = self.editors.cur().buf();
        let len = buf.len();
        if !partial {
            return Some((0, len));
        }
        let (va, vb) = self.editors.cur().visible_range()?;
        let (va, vb) = (va.min(len), vb.min(len));
        let mut a = va;
        for (n, c) in buf.iter_rev_from(va).enumerate() {
            if c == ';' || n >= REGION_REACH {
                break;
            }
            a -= 1;
        }
        let mut b = vb;
        for (n, c) in buf.iter_from(vb).enumerate() {
            b += 1;
            if c == ';' || n >= REGION_REACH {
                break;
            }
        }
        Some((a, b.min(len)))
    }

    /// 지금 분석 결과를 그대로 써도 되는가(탭·본문·메타·표시 방식 같고 부분이면 보이는 구간이 안에).
    pub(crate) fn objlink_fresh(&self) -> bool {
        let o = &self.objlinks;
        if !o.active
            || o.tab != self.editors.active_id()
            || o.rev != self.editors.cur().rev()
            || o.display != self.objlink_display()
        {
            return false;
        }
        let stamp = self.explorer.meta_view(self.sess.spec.as_ref()).1.stamp;
        if stamp != o.stamp {
            return false;
        }
        if self.objlink_sess_key() != o.sess_key {
            return false;
        }
        if o.partial != self.objlink_partial() {
            return false;
        }
        if o.partial {
            match self.editors.cur().visible_range() {
                Some((va, vb)) => va >= o.region.0 && vb <= o.region.1,
                None => true,
            }
        } else {
            true
        }
    }

    /// ★ 수식키·탭·본문·설정이 바뀔 때 — Ctrl을 누르고 있고 쓸 수 있으면 링크 목록을 만들고, 아니면 걷는다.
    pub(crate) fn objlink_sync(&mut self) {
        // ★ 상시 줄 끝 설명(docs/111 `editor.desc_inline`)도 분석을 유지한다 — 밑줄은 Ctrl/머무름일 때만(`objlink_apply_marks`).
        let want = (self.link_primary() || self.objlinks.hover || self.inline_desc_always())
            && self.objlink_enabled()
            && self.objlink_suitable();
        let tab = self.editors.active_id();
        // 다른 탭에 남긴 표시부터 걷는다(탭이 바뀌었을 때).
        if self.objlinks.active && self.objlinks.tab != tab {
            if let Some(tb) = self.editors.buf_mut_by_id(self.objlinks.tab) {
                tb.set_link_marks(Vec::new());
                tb.set_link_hot(None);
            }
            self.objlinks.active = false;
            self.objlinks.links.clear();
            self.objlinks.hot = None;
            self.redraw();
        }
        if !want {
            // ★ 우클릭 메뉴가 열려 있는 동안은 링크를 비우지 않는다(10-01 ㉗-e · 사용자 "첫 번째는 실패, 두 번째는 성공" = 메뉴를 띄운 뒤
            //   Ctrl을 떼면 목록이 비어 메뉴 항목이 가리키던 링크 번호가 무효가 됐다) — 메뉴가 닫힌 뒤 다음 동기화에서 걷는다.
            if self.objlink_menu.is_open() {
                return;
            }
            if self.objlinks.active {
                self.objlinks.active = false;
                self.objlinks.hot = None;
                self.objlinks.links.clear();
                let tb = self.editors.cur_mut();
                let a = tb.set_link_marks(Vec::new());
                let b = tb.set_link_hot(None);
                if a || b {
                    self.redraw();
                }
            }
            return;
        }
        if self.objlink_fresh() {
            return;
        }
        // ★ 우클릭 메뉴가 열려 있는 동안은 재분석을 미룬다(㉗-k · 메뉴가 닫힌 뒤 다음 동기화에서) — 항목 번호가 흔들리지 않게.
        if self.objlink_menu.is_open() && !self.objlink_menu_force_closed_for_resync {
            return;
        }
        let rev = self.editors.cur().rev();
        let partial = self.objlink_partial();
        let _timer = AnalysisTimer {
            at: Instant::now(),
            kb: self.editors.cur().buf().len_bytes() / 1024,
        };
        let display = self.objlink_display();
        // 부분 분석인데 아직 그린 적이 없으면(보이는 구간 모름) 다음 그리기 뒤 hover에서 다시 온다.
        let region = self.objlink_region(partial).unwrap_or((0, 0));
        let text: String = if partial {
            self.editors
                .cur()
                .buf()
                .slice(region.0, region.1)
                .into_owned()
        } else {
            self.editors.cur().text()
        };
        let spec = self.sess.spec.clone();
        let dialect = Some(self.sess.dialect);
        // ★ 자기 칸 메타가 비었으면 루트 읽기부터 · 현재 스키마 이름 버킷이 비었으면 그것부터(㉗-g·h) — 응답이 오면 stamp가 바뀌어 다시 분석된다.
        let cur0 = self.objlink_cur_schema();
        self.explorer.ensure_meta(spec.as_ref(), cur0.as_deref());
        let mut trace_lines: Vec<String> = Vec::new();
        let (mut links, needs, stamp) = {
            let (names, snap) = self.explorer.meta_view(spec.as_ref());
            // 탭 세션의 스키마 = 접속 `?schema=` → 사용자 이름(Oracle·PG·MSSQL 모두 기본 스키마의 근사 · 없으면 스냅숏 값).
            let cur = self.objlink_cur_schema();
            let res = SnapResolver {
                names,
                snap: &snap,
                dialect,
                needs: std::cell::RefCell::new(Vec::new()),
                cur,
                session_user: spec.as_ref().and_then(|s| s.user.clone()),
                collector: self.explorer.meta_account(spec.as_ref()),
            };
            let mut links = scan(&text, dialect, &res);
            // ★ T-153 ⑤: 변수 참조(`:이름` · `&이름`)도 링크로 — hover 카드에 지금 값·타입·층(카탈로그 무관 · 버튼 없음).
            {
                let tab_id = self.editors.active_id();
                let up = |s: &str| s.to_ascii_uppercase();
                let has_bind = |n: &str| {
                    let is = |v: &nsql_script::VarState| v.name.eq_ignore_ascii_case(n);
                    self.tab_vars.get(&tab_id).is_some_and(|l| l.iter().any(is))
                        || self.sess.shared_vars.iter().any(is)
                        || self.global_vars.iter().any(is)
                        || self.sess.fixed_vars.iter().any(is)
                };
                let has_macro = |n: &str| {
                    self.tab_defines
                        .get(&tab_id)
                        .is_some_and(|l| l.iter().any(|(k, _, _)| up(k) == n))
                        || nsql_script::engine::SYSTEM_VARS.contains(&n)
                };
                let define_char =
                    (self.settings.get("script.define") != Some("off")).then_some('&');
                links.extend(variable_links(
                    &text,
                    region.0,
                    define_char,
                    &has_bind,
                    &has_macro,
                ));
                links.sort_by_key(|l| l.range.0);
            }
            // ★ 진단(`NSQL_TRACE_OBJLINK` · 09-30): 판정에 쓰인 값 — 세션 · 현재 스키마 · 계정 · 수집 계정 · 스냅숏 현재 스키마 · 링크별 결과.
            if std::env::var_os("NSQL_TRACE_OBJLINK").is_some() {
                let snap_cur = snap
                    .current_schema
                    .map(|s| names.get(s).to_string())
                    .unwrap_or_default();
                let mut line = format!(
                    "[objlink] sess={} cur={:?} sess_cur={:?} spec_user={:?} spec_schema={:?} collector={:?} snap_cur={snap_cur:?} schemas={} links:",
                    self.sess.id,
                    res.cur,
                    self.sess.cur_schema,
                    spec.as_ref().and_then(|s| s.user.clone()),
                    spec.as_ref().and_then(|s| s.schema.clone()),
                    res.collector,
                    snap.schemas.len()
                );
                for l in &links {
                    line.push_str(&format!(
                        " {}{}={}",
                        l.schema
                            .as_deref()
                            .map(|s| format!("{s}."))
                            .unwrap_or_default(),
                        l.name,
                        if l.known { "ok" } else { "NO" }
                    ));
                }
                trace_lines.push(line);
            }
            (links, res.needs.into_inner(), snap.stamp)
        };
        for line in trace_lines.drain(..) {
            // 값이 "1"이 아니면 파일 경로로 보고 거기에도 덧붙인다(자체 관리 폴더 · 진단).
            if let Some(path) = std::env::var_os("NSQL_TRACE_OBJLINK") {
                let path = path.to_string_lossy().into_owned();
                if path != "1" {
                    use std::io::Write as _;
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&path)
                    {
                        let _ = writeln!(f, "{line}");
                    }
                }
            }
            self.log_win.push(LogEntry::new(LogKind::Info, line));
        }
        if region.0 > 0 {
            for l in &mut links {
                l.range.0 += region.0;
                l.range.1 += region.0;
            }
        }
        for (schema, table) in needs {
            self.explorer
                .request_columns(spec.as_ref(), schema.as_deref(), &table, false);
        }
        // hot은 자리로 이어 받는다(메타 도착으로 다시 판정할 때 깜빡이지 않게).
        let old_hot = self
            .objlinks
            .hot
            .and_then(|k| self.objlinks.links.get(k))
            .map(|l| l.range);
        let hot = old_hot.and_then(|r| links.iter().position(|l| l.range == r));
        // ★ 메뉴가 가리키던 링크도 구간으로 이어받는다(10-01 ㉗-k · 사용자 "메뉴 항목을 눌러도 아무 일도 없다": 메뉴를 연 뒤 항목으로
        //   가는 동안 컬럼 선적재 응답으로 stamp가 바뀌어 재분석되면 `menu_link`가 None이 돼 클릭이 아무 동작도 하지 않았다).
        let old_menu = self
            .objlinks
            .menu_link
            .and_then(|k| self.objlinks.links.get(k))
            .map(|l| l.range);
        let menu_link = old_menu.and_then(|r| links.iter().position(|l| l.range == r));
        // ★ 카드 영역 머무름 예약도 구간으로 이어받는다(10-21 · 협업 V1 ✗ = L2 컬럼 워머 응답이 300 ms마다 stamp를 바꿔 재분석 →
        //   예약이 `hover_ms`(700) 전에 지워져 교체가 한 번도 안 일어났다).
        let zone_switch = self.objlinks.zone_switch.and_then(|(k, p, due)| {
            let r = self.objlinks.links.get(k)?.range;
            links
                .iter()
                .position(|l| l.range == r)
                .map(|k2| (k2, p, due))
        });
        self.objlinks = ObjLinks {
            active: true,
            tab,
            rev,
            stamp,
            sess_key: self.objlink_sess_key(),
            region,
            partial,
            display,
            links,
            hot,
            menu_link,
            // 머무름 모드 상태는 재분석을 넘어 유지된다(모드가 끝날 때만 끈다).
            hover: self.objlinks.hover,
            hover_due: self.objlinks.hover_due,
            hover_at: self.objlinks.hover_at,
            card: None,
            card_pressed: None,
            header: self.objlinks.header.take(),
            zone_switch,
        };
        // 열 머리 카드의 합성 링크는 재분석에 밀려나므로 다시 끝에 둔다.
        self.objlink_header_restore();
        if self.objlink_apply_marks() || display != Display::None {
            self.redraw();
        }
    }

    /// 열 머리 카드가 띄워져 있으면 합성 컬럼 링크를 목록 끝에 다시 두고 hot으로.
    fn objlink_header_restore(&mut self) {
        let Some(h) = self.objlinks.header.clone() else {
            return;
        };
        if h.link.is_none() {
            return;
        }
        let Some(table) = self.grid.reveal_table() else {
            self.objlinks.header = None;
            return;
        };
        self.objlinks.links.push(Link {
            range: (0, 0),
            kind: LinkKind::Column,
            schema: None,
            owner: Some(table),
            name: h.col,
            known: true,
        });
        let k = self.objlinks.links.len() - 1;
        self.objlinks.hot = Some(k);
        if let Some(hh) = self.objlinks.header.as_mut() {
            hh.link = Some(k);
        }
    }

    /// ★ 열 머리 hover 카드 틱(사용자 10-07 "컬럼 헤더에서도 호버 카드"): 그리드가 알려 준 머리 칸에 `objlink.hover_ms` 머물면 출처 테이블
    /// (단일 테이블 결과)의 합성 컬럼 링크로 **같은 카드**(종류·이름·타입·설명·버튼)를 띄운다 · 열이 바뀌면 다시 · 머리를 떠나면 끝(카드 영역
    /// 안이면 유지). 돌려주는 값 = 다음 깨울 시각.
    pub(crate) fn objlink_header_tick(
        &mut self,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        let ms = self.settings.int("objlink.hover_ms").max(0) as u64;
        if ms == 0 || !self.objlink_tooltip_on() || self.primary {
            return None;
        }
        let hov = if self.focus_allows_hover() {
            self.grid.header_hover()
        } else {
            None
        };
        let dwell = std::time::Duration::from_millis(ms);
        match (self.objlinks.header.clone(), hov) {
            (None, Some((col, anchor))) => {
                if self.grid.reveal_table().is_some() {
                    self.objlinks.header = Some(HeaderCard {
                        col,
                        anchor,
                        since: now,
                        link: None,
                    });
                    return Some(now + dwell);
                }
                None
            }
            (Some(h), Some((col, anchor))) if h.col != col => {
                self.objlink_header_end();
                self.objlinks.header = Some(HeaderCard {
                    col,
                    anchor,
                    since: now,
                    link: None,
                });
                Some(now + dwell)
            }
            (Some(h), Some((_, anchor))) => {
                if h.link.is_some() {
                    if let Some(hh) = self.objlinks.header.as_mut() {
                        hh.anchor = anchor;
                    }
                    return None;
                }
                if now < h.since + dwell {
                    return Some(h.since + dwell);
                }
                // 머무름 완료 = 분석을 켜고 합성 링크를 띄운다.
                self.objlinks.hover = true;
                self.objlink_sync();
                if !self.objlinks.active {
                    self.objlinks.hover = false;
                    self.objlinks.header = None;
                    return None;
                }
                if let Some(hh) = self.objlinks.header.as_mut() {
                    hh.link = Some(usize::MAX); // 표식: 복원이 실제 번호로
                }
                self.objlink_header_restore();
                if let Some(k) = self.objlinks.hot {
                    self.objlink_prefetch(k);
                }
                self.redraw();
                None
            }
            (Some(h), None) => {
                let in_card = self
                    .cursor_point()
                    .is_some_and(|p| self.objlink_card_zone(p));
                if h.link.is_none() || !in_card {
                    self.objlink_header_end();
                }
                None
            }
            (None, None) => None,
        }
    }

    /// 열 머리 카드 끝 — 합성 링크를 걷고 머무름 모드도 끝낸다.
    pub(crate) fn objlink_header_end(&mut self) {
        if self.objlinks.header.take().is_some() {
            self.objlink_hover_end();
        }
    }

    /// 지금 포인터 자리(알면).
    fn cursor_point(&self) -> Option<Point> {
        (self.cursor.0 >= 0 && self.cursor.1 >= 0).then_some(Point {
            x: self.cursor.0,
            y: self.cursor.1,
        })
    }

    /// 커서 아래 링크 index.
    pub(crate) fn objlink_at(&self, p: Point) -> Option<usize> {
        if !self.objlinks.active {
            return None;
        }
        let tb = self.editors.cur();
        let idx = tb.index_at_point(p)?;
        let k = self
            .objlinks
            .links
            .iter()
            .position(|l| l.range.0 <= idx && idx < l.range.1)?;
        // 줄 끝 너머(같은 줄의 빈 자리)는 링크가 아니다.
        let end = tb.point_at(self.objlinks.links[k].range.1)?;
        if p.x > end.x {
            return None;
        }
        Some(k)
    }

    /// ★ 포인터가 멈춘 자리를 기억한다(머무름 툴팁 · Ctrl 없음) — 머무름 모드 중 링크를 벗어나면 모드를 끝낸다.
    /// `objlink_hover`보다 먼저 부른다(모드가 끝나면 그쪽이 걷는다).
    pub(crate) fn objlink_rest(&mut self, p: Point) {
        // 열 머리 카드가 떠 있으면(또는 머무는 중) 편집기 머무름 판정은 건드리지 않는다 — 끝은 `objlink_header_tick`이.
        if self.objlinks.header.is_some() {
            return;
        }
        if self.primary {
            self.objlinks.hover_due = None;
            return;
        }
        let ms = self.settings.int("objlink.hover_ms").max(0) as u64;
        if ms == 0 || !self.objlink_tooltip_on() {
            self.objlinks.hover_due = None;
            return;
        }
        if self.objlinks.hover {
            // 링크 위를 떠났다 → 끝(다음 멈춤에서 다시 잰다) · 카드 영역(카드 ∪ 링크 + 여유) 안은 떠난 것이 아니다.
            // ★ 다른 링크 위로 갔으면 카드 영역 안이라도 머무름을 끝낸다(카드 영역이 이웃 단어를 덮어 테이블 이름 위에서도 컬럼 카드가
            //   남던 결함 · 사용자 10-06) — 아래에서 새 자리로 다시 잰다.
            let over_other = self
                .objlink_at(p)
                .is_some_and(|k| Some(k) != self.objlinks.hot);
            let in_zone = self.objlink_card_zone(p);
            // 영역 밖의 다른 링크 = 끝(새 자리) · 영역 안의 다른 링크 = 같은 줄 띠일 때만 끝(다른 줄은 카드로 가는 길).
            let switch = over_other && (!in_zone || self.objlink_switch_in_zone(p));
            if switch || (self.objlink_at(p).is_none() && !in_zone) {
                self.objlink_hover_end();
            } else {
                return;
            }
        }
        let inside = self.editors.cur().bounds().contains(p) && self.focus_allows_hover();
        self.objlinks.hover_due =
            inside.then(|| std::time::Instant::now() + std::time::Duration::from_millis(ms));
        self.objlinks.hover_at = inside.then_some(p);
    }

    /// 머무름 툴팁을 띄워도 되는 상태(팝업·메뉴가 없고 편집기가 보일 때).
    fn focus_allows_hover(&self) -> bool {
        self.open_menus() == 0 && !self.intel.is_open() && !self.objlink_menu.is_open()
    }

    /// 머무름 마감(사건 루프 틱) — 때가 됐으면 분석을 켜고 그 자리의 링크를 강조한다(없으면 즉시 끈다). 돌려주는 값 = 다음 깨울 시각.
    pub(crate) fn objlink_hover_tick(
        &mut self,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        // ★ 카드 영역 안 다른 링크 머무름 교체(사용자 10-21): 마감이 지났고 아직 그 링크 위면 hot을 바꾼다(카드는 다음 그리기에서 새 링크로).
        let zone_wake = match self.objlinks.zone_switch {
            Some((k, p, due)) if now >= due => {
                self.objlinks.zone_switch = None;
                let at = self.objlink_at(p);
                let switch = self.objlinks.active && at == Some(k) && self.objlinks.hot != Some(k);
                if std::env::var_os("NSQL_TRACE_OBJLINK").is_some() {
                    eprintln!(
                        "[objlink] zone dwell due: link {k} at={at:?} hot={:?} active={} → switch={switch}",
                        self.objlinks.hot, self.objlinks.active
                    );
                }
                if switch {
                    self.objlinks.hot = Some(k);
                    self.objlink_apply_marks();
                    self.objlink_prefetch(k);
                    self.redraw();
                }
                None
            }
            Some((_, _, due)) => Some(due),
            None => None,
        };
        let Some(due) = self.objlinks.hover_due else {
            return zone_wake;
        };
        if now < due {
            return Some(zone_wake.map_or(due, |z| z.min(due)));
        }
        self.objlinks.hover_due = None;
        let p = self.objlinks.hover_at?;
        if self.primary || !self.focus_allows_hover() {
            return None;
        }
        self.objlinks.hover = true;
        self.objlink_sync();
        if !self.objlinks.active {
            self.objlinks.hover = false;
            return None;
        }
        self.objlink_hover(p);
        if self.objlinks.hot.is_none() {
            self.objlink_hover_end();
        }
        None
    }

    /// 머무름 모드 끝(키 입력 · 링크 이탈 · 탭 전환) — 분석 결과를 걷고 다시 그린다.
    pub(crate) fn objlink_hover_end(&mut self) {
        self.objlinks.hover_due = None;
        self.objlinks.header = None;
        self.objlinks.zone_switch = None;
        if self.objlinks.hover {
            self.objlinks.hover = false;
            self.objlink_sync();
            self.redraw();
        }
    }

    /// 포인터가 hover 카드 안인가(카드가 떠 있을 때만).
    pub(crate) fn objlink_card_contains(&self, p: Point) -> bool {
        self.objlinks
            .card
            .as_ref()
            .is_some_and(|c| c.rect.contains(p))
    }

    /// 포인터가 hover 카드 **영역** 안인가(`card_zone_contains` · 여유 = 8 px × 배율) — 링크 → 카드 이동 중 유지 판정.
    /// 카드 영역 안에서 포인터 아래의 **다른** 링크로 바꿔야 하는가(같은 줄 띠에서만 · `switch_allowed_in_zone`).
    fn objlink_switch_in_zone(&self, p: Point) -> bool {
        let other = self
            .objlink_at(p)
            .is_some_and(|k| Some(k) != self.objlinks.hot);
        other
            && self
                .objlinks
                .card
                .as_ref()
                .is_none_or(|c| switch_allowed_in_zone(c.anchor, p))
    }

    fn objlink_card_zone(&self, p: Point) -> bool {
        let pad = (8.0 * self.scale).round() as i32;
        self.objlinks
            .card
            .as_ref()
            .is_some_and(|c| card_zone_contains(c.rect, c.anchor, pad, p))
    }

    /// hover 카드의 버튼 명세(id · 라벨 · 활성) — 그리기 전에 셈(설정 끔 = 없음 = 글만 있는 툴팁).
    pub(crate) fn objlink_card_buttons(&self) -> Vec<(&'static str, String, bool)> {
        if !self.settings.flag("objlink.card_buttons") {
            return Vec::new();
        }
        let Some(k) = self.objlinks.hot else {
            return Vec::new();
        };
        if self
            .objlinks
            .links
            .get(k)
            .is_some_and(|l| matches!(l.kind, LinkKind::Variable | LinkKind::Macro))
        {
            return Vec::new();
        }
        let target = self.objlink_reveal_target(k);
        let can_rows = target
            .as_ref()
            .is_some_and(|t| t.kind.is_relation() && t.member.is_none());
        let mut v = vec![
            (
                "card.reveal",
                t(Msg::MnObjLinkReveal).to_string(),
                target.is_some(),
            ),
            ("card.rows", t(Msg::MnObjRows).to_string(), can_rows),
            ("card.copy", t(Msg::MnObjLinkCopyDesc).to_string(), true),
        ];
        // ★ CREATE 문의 이름 위 = "실제 객체와 비교…"(T-283 · 서버에 있을 때만 활성 · 19 §6-4).
        if self.objlink_in_create(k) {
            v.push((
                "card.compare",
                t(Msg::MnObjCompare).to_string(),
                target.is_some(),
            ));
        }
        // ★ 테이블이면 "구조 편집…"(T-525 · 탐색기 메뉴와 같은 진입 · 편집기가 꺼져 있으면 없음).
        if self.settings.flag("tbledit.enabled")
            && target
                .as_ref()
                .is_some_and(|t| super::tbledit::edit_entry(t.kind) && t.member.is_none())
        {
            v.push(("card.tbledit", t(Msg::MnEditStructure).to_string(), true));
        }
        v
    }

    /// 링크 `k`가 `CREATE … <이름>` 문장의 그 이름인가(불변 판정 · 버튼 표시용 · 문장 추출은 `compare_stmt_at_char`와 같은 길).
    fn objlink_in_create(&self, k: usize) -> bool {
        let Some(l) = self.objlinks.links.get(k) else {
            return false;
        };
        let full = self.editors.cur().text();
        let byte_pos = full
            .char_indices()
            .nth(l.range.0)
            .map_or(full.len(), |(b, _)| b);
        let Some(it) = nsql_script::statement_at_in(&full, byte_pos, Some(self.sess.dialect))
        else {
            return false;
        };
        let ds = self.meta_default_schema();
        crate::app::compare::compare_target(&full[it.span], self.sess.dialect, ds.as_deref())
            .is_some_and(|t| t.owner.name.eq_ignore_ascii_case(&l.name))
    }

    /// hover 카드 안 MouseDown — 카드 안이면 true(편집기로 가지 않는다 · 빈 자리도 삼킨다). 버튼 위면 **누름만** 기억하고
    /// 동작은 `objlink_card_release`(같은 버튼에서 놓을 때 · 사용자 10-06)에서.
    pub(crate) fn objlink_card_click(&mut self, p: Point) -> bool {
        let Some(card) = self.objlinks.card.as_ref() else {
            return false;
        };
        if !card.rect.contains(p) {
            return false;
        }
        self.objlinks.card_pressed = card
            .buttons
            .iter()
            .find(|(_, r, on)| *on && r.contains(p))
            .map(|(id, _, _)| *id);
        true
    }

    /// hover 카드 버튼 놓음 — 누른 버튼과 같은 버튼 위에서 놓았으면 동작하고 카드를 닫는다(동작은 링크 `k`가 살아 있는 동안 =
    /// 머무름을 끝내기 **전에**). 돌려주는 값 = 누름이 있었다(편집기로 가지 않는다).
    pub(crate) fn objlink_card_release(&mut self, p: Point) -> bool {
        let Some(pressed) = self.objlinks.card_pressed.take() else {
            return false;
        };
        let Some(card) = self.objlinks.card.clone() else {
            return true;
        };
        let hit = card
            .buttons
            .iter()
            .find(|(id, r, on)| *on && r.contains(p) && *id == pressed)
            .map(|(id, _, _)| *id);
        self.objlink_card_do(hit, card.link);
        true
    }

    /// 자체 시험 훅 `objlink.card:<버튼>`(T-599 · T-275): 떠 있는 카드의 **켜진** 버튼을 누른 것과 같은 길 — 카드가 없거나 그 버튼이
    /// 꺼져 있으면 false(아무 일도 없다).
    pub(crate) fn objlink_card_named(&mut self, name: &str) -> bool {
        let Some(card) = self.objlinks.card.clone() else {
            return false;
        };
        let Some(id) = card
            .buttons
            .iter()
            .find(|(id, _, on)| *on && *id == name)
            .map(|(id, _, _)| *id)
        else {
            return false;
        };
        self.objlink_card_do(Some(id), card.link);
        true
    }

    /// 카드 버튼 동작(마우스 놓음 · 시험 훅 공용).
    fn objlink_card_do(&mut self, hit: Option<&'static str>, k: usize) {
        match hit {
            Some("card.reveal") => {
                self.objlink_reveal(k);
                self.objlink_hover_end();
            }
            Some("card.rows") => {
                if let Some(t) = self.objlink_reveal_target(k) {
                    let sql = crate::identq::select_template(
                        self.sess.dialect,
                        &t.schema,
                        &t.name,
                        self.quote_always(),
                    );
                    self.objlink_hover_end();
                    // ★ 다른 DB 의 객체면 막고 안내(T-599 · `obj.rows` 와 같은 판정).
                    let label = format!("{}.{}", t.schema, t.name);
                    if self.other_db_blocked("rows", &label, t.db.as_deref().unwrap_or(""), None) {
                        return;
                    }
                    self.run_in_fresh_tab(sql);
                }
            }
            Some("card.tbledit") => {
                if let Some(t) = self.objlink_reveal_target(k) {
                    self.objlink_hover_end();
                    let server = self.sess.spec.clone();
                    self.tbledit_open_kind(
                        t.kind,
                        t.db.as_deref().unwrap_or(""),
                        &t.schema,
                        &t.name,
                        server,
                    );
                }
            }
            Some("card.compare") => {
                if let Some(stmt) = self.objlink_compare_stmt(k) {
                    self.objlink_hover_end();
                    self.obj_compare_stmt(stmt);
                }
            }
            Some("card.copy") => {
                // ★ Shift+클릭 = "이름 - 설명"(우클릭 메뉴 "이름 - 설명 복사" · Ctrl+Shift+클릭과 같은 결과 · 사용자 10-08).
                if self.shift {
                    self.objlink_copy_name_desc(k);
                } else {
                    self.objlink_copy_desc(k);
                }
                self.objlink_hover_end();
            }
            _ => {}
        }
    }

    /// 마우스 이동 — 링크 위면 강조·툴팁(표시 방식에 따라 다시 그리기).
    pub(crate) fn objlink_hover(&mut self, p: Point) {
        if !self.objlinks.active {
            return;
        }
        // 카드 영역(카드 ∪ 링크 + 여유) 안에서는 링크 판정을 바꾸지 않는다(버튼까지 가는 길에 카드가 사라지지 않게 ·
        // 링크와 카드 사이 틈도 포함) · 버튼 hover 색만 다시 그린다.
        if self.objlink_card_zone(p) && !self.objlink_switch_in_zone(p) {
            // ★ 다른 줄의 링크 위면 머무름 교체를 예약(사용자 10-21 · `zone_dwell_target`): 같은 링크면 마감 유지 · 다른 링크·빈 곳이면 새로/해제.
            let other = self.objlink_at(p);
            let (same_line, over_button) = self
                .objlinks
                .card
                .as_ref()
                .map(|c| {
                    (
                        switch_allowed_in_zone(c.anchor, p),
                        c.buttons.iter().any(|(_, r, _)| r.contains(p)),
                    )
                })
                .unwrap_or((true, false));
            match zone_dwell_target(other, self.objlinks.hot, true, same_line, over_button) {
                Some((k, factor)) => {
                    let keep = self.objlinks.zone_switch.is_some_and(|(k0, _, _)| k0 == k);
                    let base = self.settings.int("objlink.hover_ms").clamp(100, 5000) as u64;
                    let ms = base * u64::from(factor);
                    if !keep {
                        self.objlinks.zone_switch = Some((
                            k,
                            p,
                            std::time::Instant::now() + std::time::Duration::from_millis(ms),
                        ));
                        if std::env::var_os("NSQL_TRACE_OBJLINK").is_some() {
                            eprintln!(
                                "[objlink] zone dwell armed: link {k} ({}) hot={:?} same_line={same_line} over_button={over_button} ms={ms}",
                                self.objlinks.links[k].name, self.objlinks.hot
                            );
                        }
                    } else if let Some(z) = self.objlinks.zone_switch.as_mut() {
                        z.1 = p;
                        // ★ 같은 링크 위라도 **버튼 위**에 들어오면 마감을 지금 + 2배로 늘린다(협업 V1 관찰 = 버튼에 닿기 전 지나간 점에서
                        //   700 ms 예약이 걸려 버튼을 누르려는 사이 카드가 바뀔 수 있음) — 버튼에서 1.4 s 안에 누르면 그대로.
                        if over_button {
                            let later =
                                std::time::Instant::now() + std::time::Duration::from_millis(ms);
                            z.2 = z.2.max(later);
                        }
                    }
                }
                None => self.objlinks.zone_switch = None,
            }
            self.redraw();
            return;
        }
        self.objlinks.zone_switch = None;
        // 본문·탭·메타·보이는 구간이 바뀌었으면 다시 분석.
        if !self.objlink_fresh() {
            self.objlink_sync();
            if !self.objlinks.active {
                return;
            }
        }
        let hot = self.objlink_at(p);
        if hot != self.objlinks.hot {
            self.objlinks.hot = hot;
            let changed = self.objlink_apply_marks();
            // 툴팁의 설명은 메타에서 — 없으면 상세(코멘트)를 요청해 둔다(지연).
            if let Some(k) = hot {
                self.objlink_prefetch(k);
            }
            // `none`이면 밑줄이 없으니 툴팁이 켜져 있을 때만 다시 그린다.
            if changed || self.objlink_tooltip_on() {
                self.redraw();
            }
        }
    }

    /// 링크의 설명을 위해 필요한 메타(테이블 상세 = 코멘트 · 컬럼)를 요청한다.
    pub(crate) fn objlink_prefetch(&mut self, k: usize) {
        let Some(link) = self.objlinks.links.get(k).cloned() else {
            return;
        };
        let spec = self.sess.spec.clone();
        let (table, schema) = match link.kind {
            LinkKind::Column | LinkKind::Constraint => (link.owner.clone(), link.schema.clone()),
            _ => (Some(link.name.clone()), link.schema.clone()),
        };
        let Some(table) = table else { return };
        let cur = self.objlink_cur_schema();
        let id = {
            let (names, snap) = self.explorer.meta_view(spec.as_ref());
            self.objlink_resolve(names, &snap, schema.as_deref(), cur.as_deref(), &table)
        };
        if let Some(id) = id {
            let need_detail = {
                let (names, snap) = self.explorer.meta_view(spec.as_ref());
                matches!(snap.detail(id), DetailState::Unknown)
                    && match link.kind {
                        // ★ 테이블 링크 = **테이블** 코멘트를 모를 때(10-21 사용자 "탐색기엔 설명이 있는데 카드엔 (설명 없음)" = 스키마 워머가
                        //   컬럼 코멘트만 채운 테이블을 컬럼 유무로 "다 안다"고 보고 상세를 영영 안 청했다 · `Snapshot::comment_known`).
                        LinkKind::Table | LinkKind::Routine => !snap.comment_known(names, id),
                        LinkKind::Column | LinkKind::Constraint => {
                            !snap.col_comments.contains_key(&id)
                        }
                        LinkKind::Variable | LinkKind::Macro => false,
                    }
            };
            if need_detail {
                self.explorer.request_detail(spec.as_ref(), id);
            }
            // 루틴 링크 = 시그니처용 인자(T-257 · 모를 때 한 번 · 루틴이 아니면 `request_args`가 버린다).
            if link.kind == LinkKind::Routine {
                self.explorer.request_args(spec.as_ref(), id);
            }
        } else if link.kind == LinkKind::Column {
            self.explorer
                .request_columns(spec.as_ref(), schema.as_deref(), &table, true);
        }
    }

    /// 링크 판정의 세션 키(세션 id · 현재 스키마 · 계정 · 수집 계정 · 메타 세대) — 바뀌면 재판정.
    /// 메타 세대(접속 · DB 전환)가 드는 까닭(T-275 D3): 저장소의 `stamp` 는 저장소마다 0 부터라, DB 를 바꿔 저장소가 통째로
    /// 바뀌어도 두 저장소의 stamp 가 같으면 "그대로"로 판정했다(현재 스키마도 둘 다 `dbo`).
    fn objlink_sess_key(&self) -> String {
        let spec = self.sess.spec.as_ref();
        let (gen, epoch) = self.explorer.meta_epoch(spec);
        format!(
            "{}|{}|{}|{}|{gen}.{epoch}",
            self.sess.id,
            self.objlink_cur_schema().unwrap_or_default(),
            spec.and_then(|s| s.user.clone()).unwrap_or_default(),
            self.explorer.meta_account(spec).unwrap_or_default()
        )
    }

    /// 탭 세션의 현재 스키마(접속 `?schema=` → 사용자) — 링크 판정·설명·선적재가 **같은 규칙**으로 이름을 푼다(사용자 09-30
    /// "APPDB으로 접속했는데 EDU01 객체 설명이 보인다" = 설명 경로가 전 스키마 조회를 쓰고 있었다).
    pub(crate) fn objlink_cur_schema(&self) -> Option<String> {
        // 서버가 답한 현재 스키마(접속 직후) → 접속 `?schema=` → 사용자 이름.
        self.sess
            .cur_schema
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.sess
                    .spec
                    .as_ref()
                    .and_then(|s| s.schema.clone().or_else(|| s.user.clone()))
            })
            .filter(|s| !s.is_empty())
    }

    /// 이름 → 객체 id(풀이 + 접근성 · 96 §6) — 판정·설명·선적재가 같은 규칙.
    fn objlink_resolve(
        &self,
        names: &Interner,
        snap: &Snapshot,
        schema: Option<&str>,
        cur: Option<&str>,
        name: &str,
    ) -> Option<ObjId> {
        let spec = self.sess.spec.as_ref();
        // SQL Server = 현재 스키마 → dbo 폴백(㉗-i · `SnapResolver::resolve`와 같은 규칙).
        let id = snap
            .lookup_resolvable_from(names, schema, cur, name)
            .or_else(|| {
                (self.sess.dialect == nsql_core::Dialect::Mssql
                    && schema.is_none()
                    && !cur.is_some_and(|c| c.eq_ignore_ascii_case("dbo")))
                .then(|| snap.lookup_resolvable_from(names, None, Some("dbo"), name))
                .flatten()
            })?;
        let o = snap.object(id)?;
        let collector = self.explorer.meta_account(spec);
        schema_visible(
            names.get(o.schema),
            cur,
            spec.and_then(|s| s.user.as_deref()),
            collector.as_deref(),
        )
        .then_some(id)
    }

    /// 링크의 설명(코멘트) — (종류 라벨, 표시 이름, 설명 · 미확인 = None).
    /// ★ 변수 링크의 카드 글(T-153 ⑤): 바인드 = `값 · 타입 · 층[ · := 수식]`(탭 → 공유 → 글로벌 → 프로필 · 비밀 = 가림) · 치환 = 치환될 글(또는 시스템 변수) ·
    /// 없으면 "미정의". 돌려주는 값 = (종류 라벨 · 표시 이름 · 설명).
    fn variable_describe(&self, link: &Link) -> (String, String, Option<String>) {
        let tab_id = self.editors.active_id();
        match link.kind {
            LinkKind::Macro => {
                let up = link.name.to_ascii_uppercase();
                let shown = self
                    .tab_defines
                    .get(&tab_id)
                    .and_then(|l| l.iter().find(|(k, _, _)| k.to_ascii_uppercase() == up))
                    .map(|(_, _, shown)| shown.clone())
                    .or_else(|| {
                        nsql_script::engine::SYSTEM_VARS
                            .contains(&up.as_str())
                            .then(|| t(Msg::VarSystem).to_string())
                    })
                    .unwrap_or_else(|| t(Msg::VarUndefined).to_string());
                (
                    t(Msg::ObjKindMacro).to_string(),
                    format!("&{}", link.name),
                    Some(shown),
                )
            }
            _ => {
                let is = |v: &&nsql_script::VarState| v.name.eq_ignore_ascii_case(&link.name);
                let found = self
                    .tab_vars
                    .get(&tab_id)
                    .and_then(|l| l.iter().find(is))
                    .or_else(|| self.sess.shared_vars.iter().find(is))
                    .or_else(|| self.global_vars.iter().find(is))
                    .or_else(|| self.sess.fixed_vars.iter().find(is));
                let desc = match found {
                    Some(v) => {
                        let value = if v.secret {
                            "******".to_string()
                        } else {
                            match &v.value {
                                nsql_core::Value::Null => "NULL".to_string(),
                                other => {
                                    let s = other.display();
                                    if s.chars().count() > 120 {
                                        format!("{}…", s.chars().take(120).collect::<String>())
                                    } else {
                                        s
                                    }
                                }
                            }
                        };
                        let mut d = format!("{value} · {} · {}", v.ty.sql_name(), v.layer.word());
                        if let Some(f) = &v.formula {
                            d.push_str(&format!(" · := {f}"));
                        }
                        if v.stale {
                            d.push_str(" \u{21bb}");
                        }
                        d
                    }
                    None => t(Msg::VarUndefined).to_string(),
                };
                (
                    t(Msg::ObjKindVariable).to_string(),
                    format!(":{}", link.name),
                    Some(desc),
                )
            }
        }
    }

    pub(crate) fn objlink_describe(&self, k: usize) -> Option<(String, String, Option<String>)> {
        let link = self.objlinks.links.get(k)?;
        if matches!(link.kind, LinkKind::Variable | LinkKind::Macro) {
            return Some(self.variable_describe(link));
        }
        let cur = self.objlink_cur_schema();
        let (names, snap) = self.explorer.meta_view(self.sess.spec.as_ref());
        let kind_label = t(match link.kind {
            LinkKind::Table => Msg::ObjKindTable,
            LinkKind::Column => Msg::ObjKindColumn,
            LinkKind::Routine => Msg::ObjKindRoutine,
            LinkKind::Constraint => Msg::ObjKindConstraint,
            LinkKind::Variable => Msg::ObjKindVariable,
            LinkKind::Macro => Msg::ObjKindMacro,
        })
        .to_string();
        // ★ 컬럼이면 이름 줄에 데이터 타입(+ NOT NULL)을 덧붙인다(사용자 10-07 "컬럼의 경우 데이터 타입을 추가로") — 메타 L2가 있을 때만.
        let mut col_type: Option<String> = None;
        let desc = match link.kind {
            LinkKind::Column => {
                let table = link.owner.as_deref();
                let id = table.and_then(|tb| {
                    self.objlink_resolve(names, &snap, link.schema.as_deref(), cur.as_deref(), tb)
                });
                let col = &link.name;
                col_type = id.and_then(|id| match snap.columns(id) {
                    ColState::Loaded { cols, .. } => cols
                        .iter()
                        .find(|c| names.get(c.name).eq_ignore_ascii_case(col))
                        .map(|c| {
                            col_type_label(
                                names.get(c.data_type),
                                c.nullable,
                                c.default.map(|d| names.get(d)),
                            )
                        }),
                    _ => None,
                });
                id.and_then(|id| {
                    let from_cols = match snap.columns(id) {
                        ColState::Loaded { cols, .. } => cols
                            .iter()
                            .find(|c| names.get(c.name).eq_ignore_ascii_case(col))
                            .and_then(|c| c.comment)
                            .map(|s| names.get(s).to_string()),
                        _ => None,
                    };
                    from_cols
                        .or_else(|| {
                            snap.col_comments.get(&id).and_then(|cc| {
                                cc.iter()
                                    .find(|(n, _)| names.get(*n).eq_ignore_ascii_case(col))
                                    .and_then(|(_, c)| *c)
                                    .map(|s| names.get(s).to_string())
                            })
                        })
                        .or_else(|| match snap.detail(id) {
                            DetailState::Loaded { detail, .. } => detail
                                .col_comments
                                .iter()
                                .find(|(n, _)| names.get(*n).eq_ignore_ascii_case(col))
                                .map(|(_, c)| names.get(*c).to_string()),
                            _ => None,
                        })
                })
            }
            // ★ 제약(T-315): 주인 테이블 상세의 키 목록에서 종류·컬럼·참조 테이블을 설명으로.
            LinkKind::Constraint => {
                let id = link.owner.as_deref().and_then(|tb| {
                    self.objlink_resolve(names, &snap, link.schema.as_deref(), cur.as_deref(), tb)
                });
                id.and_then(|id| match snap.detail(id) {
                    DetailState::Loaded { detail, .. } => detail
                        .keys
                        .iter()
                        .find(|k| names.get(k.name).eq_ignore_ascii_case(&link.name))
                        .map(|k| {
                            let what = match k.kind {
                                'P' => "PRIMARY KEY",
                                'U' => "UNIQUE",
                                'R' => "FOREIGN KEY",
                                'C' => "CHECK",
                                _ => "CONSTRAINT",
                            };
                            let cols: Vec<&str> = k.cols.iter().map(|c| names.get(*c)).collect();
                            let mut s = format!("{what} ({})", cols.join(", "));
                            if let Some(rt) = k.ref_table {
                                s.push_str(" → ");
                                s.push_str(names.get(rt));
                                if !k.ref_cols.is_empty() {
                                    let rc: Vec<&str> =
                                        k.ref_cols.iter().map(|c| names.get(*c)).collect();
                                    s.push_str(&format!(" ({})", rc.join(", ")));
                                }
                            }
                            s
                        }),
                    _ => None,
                })
            }
            // ★ 시스템 패키지 멤버(㉙ · `DBMS_XPLAN.DISPLAY_CURSOR`) = 내장 표의 시그니처가 설명.
            LinkKind::Routine
                if link.owner.as_deref().is_some_and(|o| {
                    nsql_script::builtins::package(Some(self.sess.dialect), o).is_some()
                }) =>
            {
                nsql_script::builtins::signature(
                    Some(self.sess.dialect),
                    &format!("{}.{}", link.owner.as_deref().unwrap_or(""), link.name),
                )
                .map(str::to_string)
            }
            // 테이블·루틴도 판정과 같은 길(세션 현재 스키마 + PUBLIC + 접근성 · 96 §6) — 전 스키마 조회 금지(사용자 09-30 "엄격하게").
            _ => {
                let id = self.objlink_resolve(
                    names,
                    &snap,
                    link.schema.as_deref(),
                    cur.as_deref(),
                    &link.name,
                );
                // ★ 사용자 루틴(T-257): 인자를 알면(자동 완성과 같은 원천 `Snapshot::args` · 모르면 `objlink_prefetch`가 청한다)
                //   시그니처를 설명 앞에 — 시스템 패키지 멤버(위 갈래)와 같은 자리.
                let sig = (link.kind == LinkKind::Routine)
                    .then_some(id)
                    .flatten()
                    .and_then(|id| match snap.args(id) {
                        nsql_run::meta::ArgState::Loaded(list) => {
                            let args: Vec<(&str, &str)> = list
                                .iter()
                                .map(|a| (names.get(a.name), names.get(a.detail)))
                                .collect();
                            Some(routine_signature(&args))
                        }
                        _ => None,
                    });
                let comment = id.and_then(|id| {
                    // ★ 11-09: `ObjEntry.comment` → 스키마 코멘트 지도(`Snapshot::comment_of` · 패널과 같은 원천) → 상세(L3) 순.
                    snap.comment_of(names, id)
                        .map(|s| names.get(s).to_string())
                        .or_else(|| match snap.detail(id) {
                            DetailState::Loaded { detail, .. } => {
                                detail.comment.map(|s| names.get(s).to_string())
                            }
                            _ => None,
                        })
                });
                match (sig, comment) {
                    (Some(s), Some(c)) if !c.trim().is_empty() => Some(format!("{s} · {c}")),
                    (s, c) => s.or(c),
                }
            }
        };
        let mut name_line = link.qualified(self.settings.flag("objlink.show_schema"));
        if let Some(t) = col_type.filter(|t| !t.trim().is_empty()) {
            name_line.push_str(" · ");
            name_line.push_str(&t);
        }
        Some((kind_label, name_line, desc.filter(|d| !d.trim().is_empty())))
    }

    /// 클릭(좌 = 설정 `ctrl.click` — 캐럿 추가(기본) · 설명 복사 · 객체 탐색기에서 보기 · **Shift+좌** = `ctrl.shift_click` · 우 = `ctrl.right_click` ·
    /// 우 = 메뉴) — 링크 위였으면 true(편집기로 가지 않는다). "보기"인데 실제 객체로 풀리지 않는 링크는 설명 복사로 돌아간다.
    /// 머무름 모드(Ctrl 없음)의 클릭은 링크 동작이 아니다 — 모드를 끝내고 편집기로 보낸다(캐럿 이동).
    pub(crate) fn objlink_click(&mut self, p: Point, right: bool) -> bool {
        if !self.objlinks.active {
            return false;
        }
        // 변수 링크(T-153 ⑤)는 hover 카드만 — 클릭·우클릭은 편집기 것.
        if let Some(k) = self.objlink_at(p) {
            if matches!(
                self.objlinks.links[k].kind,
                LinkKind::Variable | LinkKind::Macro
            ) {
                return false;
            }
        }
        // hover 카드의 버튼(좌클릭) — Ctrl 유무와 무관.
        if !right && self.objlink_card_click(p) {
            return true;
        }
        if !self.primary && self.objlinks.hover {
            self.objlink_hover_end();
            return false;
        }
        let Some(k) = self.objlink_at(p) else {
            return false;
        };
        // ★ Ctrl 키 분류(D-312/D-313): 세 조합이 각각 설정 — 편집기로 보내는 값이면 false(좌 = 캐럿 토글 · 우 = 편집기 메뉴 · Shift = 범위 선택).
        if right {
            if !ctrl_rclick_links(self.settings.get("ctrl.right_click")) {
                return false;
            }
            self.objlink_open_menu(k, p);
        } else if self.shift {
            match self.settings.get("ctrl.shift_click") {
                Some("editor") => return false,
                Some("desc") => self.objlink_copy_desc(k),
                _ => self.objlink_copy_name_desc(k),
            }
        } else {
            let can_reveal = self.objlink_reveal_target(k).is_some();
            match click_action(self.settings.get("ctrl.click"), can_reveal) {
                ClickAction::Reveal => self.objlink_reveal(k),
                ClickAction::Copy => self.objlink_copy_desc(k),
                ClickAction::Caret => return false,
            }
        }
        true
    }

    /// ★ 링크 → 탐색기 찾기 대상(10-01 ㉗): 판정과 같은 길(`objlink_resolve` · 세션 현재 스키마 · 접근성) — 테이블/뷰/루틴 = 그 객체 ·
    ///   컬럼 = 소속 테이블 + 멤버(컬럼) · 패키지 멤버(`pkg.proc`) = 패키지 + 멤버. 못 풀면 None(메뉴 흐림).
    pub(crate) fn objlink_reveal_target(&self, k: usize) -> Option<crate::explorer::RevealTarget> {
        let link = self.objlinks.links.get(k)?;
        let cur = self.objlink_cur_schema();
        let (names, snap) = self.explorer.meta_view(self.sess.spec.as_ref());
        let resolve = |name: &str| {
            self.objlink_resolve(names, &snap, link.schema.as_deref(), cur.as_deref(), name)
                .and_then(|id| snap.object(id))
                .map(|o| {
                    (
                        names.get(o.schema).to_string(),
                        o.kind,
                        names.get(o.name).to_string(),
                    )
                })
        };
        let (schema, kind, name, member) = match link.kind {
            // 변수 링크는 카탈로그 대상이 없다(T-153 ⑤).
            LinkKind::Variable | LinkKind::Macro => return None,
            LinkKind::Column => {
                let (s, k, n) = resolve(link.owner.as_deref()?)?;
                (s, k, n, Some(link.name.clone()))
            }
            LinkKind::Routine => match link.owner.as_deref().and_then(resolve) {
                Some((s, k, n)) if k == nsql_catalog::ObjectKind::Package => {
                    (s, k, n, Some(link.name.clone()))
                }
                _ => {
                    let (s, k, n) = resolve(&link.name)?;
                    (s, k, n, None)
                }
            },
            LinkKind::Table => {
                let (s, k, n) = resolve(&link.name)?;
                (s, k, n, None)
            }
            // 제약 = 주인 테이블 + 멤버(탐색기 Constraints/Keys 폴더의 그 항목 · T-315).
            LinkKind::Constraint => {
                let (s, k, n) = resolve(link.owner.as_deref()?)?;
                (s, k, n, Some(link.name.clone()))
            }
        };
        // SQL Server 다른 DB 객체 = 복합 열쇠 `DB.스키마`(⑭) → DB와 스키마로.
        let (db, schema) = match (self.sess.dialect, schema.split_once('.')) {
            (nsql_core::Dialect::Mssql, Some((d, s))) if !s.is_empty() => {
                (Some(d.to_string()), s.to_string())
            }
            _ => (None, schema),
        };
        // ★ 3부 이름(`[B].dbo.T`)인데 그 DB 의 메타가 없어 **현재 DB 의 같은 이름 객체**로 풀린 경우(12-31 실서버: 카드의 행 조회가
        //   세션 DB 의 다른 표를 읽었다) — 링크는 DB 부분을 들고 있지 않으므로 본문에서 한정자를 다시 읽어 대상의 DB 로 삼는다
        //   (다른 DB 차단 · 탐색기에서 보기가 그 DB 를 본다). 표 · 루틴 링크만(컬럼 링크의 앞은 표 이름이다).
        let db = db.or_else(|| {
            (self.sess.dialect == nsql_core::Dialect::Mssql
                && matches!(link.kind, LinkKind::Table | LinkKind::Routine)
                && member.is_none())
            .then(|| {
                let buf = self.editors.cur().buf();
                let end = link.range.1.min(buf.len());
                sessions::qualified_db(&buf.slice_string(end.saturating_sub(400), end))
            })
            .flatten()
        });
        Some(crate::explorer::RevealTarget {
            db,
            schema,
            kind,
            name,
            member,
        })
    }

    /// 메뉴 "객체 탐색기에서 보기": 탐색기를 보이게 하고 그 서버 칸에서 찾아 선택(비동기 읽기는 응답마다 이어진다).
    pub(crate) fn objlink_reveal(&mut self, k: usize) {
        let Some(t) = self.objlink_reveal_target(k) else {
            return;
        };
        let spec = self.sess.spec.clone();
        self.explorer_reveal_show(spec.as_ref(), t);
    }

    /// 테이블 이름(`[스키마.]이름` · 인용 허용)과 멤버(컬럼)로 객체 탐색기에서 찾기 — 결과 그리드 열 머리 메뉴의 길(T-180 ⑤).
    /// 해석은 편집기 링크와 같다(세션 현재 스키마 · 접근성 · SQL Server dbo 폴백). 못 풀면 상태줄 안내 + `false`.
    pub(crate) fn reveal_table_member(&mut self, table: &str, member: Option<String>) -> bool {
        let (schema_q, name) = nsql_io::split_table(self.sess.dialect, table);
        let cur = self.objlink_cur_schema();
        let found = {
            let (names, snap) = self.explorer.meta_view(self.sess.spec.as_ref());
            self.objlink_resolve(names, &snap, schema_q.as_deref(), cur.as_deref(), &name)
                .and_then(|id| snap.object(id))
                .map(|o| {
                    (
                        names.get(o.schema).to_string(),
                        o.kind,
                        names.get(o.name).to_string(),
                    )
                })
        };
        let Some((schema, kind, name)) = found else {
            self.sess.status = t(Msg::StObjRevealNone).into();
            self.redraw();
            return false;
        };
        let (db, schema) = match (self.sess.dialect, schema.split_once('.')) {
            (nsql_core::Dialect::Mssql, Some((d, s))) if !s.is_empty() => {
                (Some(d.to_string()), s.to_string())
            }
            _ => (None, schema),
        };
        if !self.explorer.is_visible() {
            self.menu_action("view.explorer");
        }
        let spec = self.sess.spec.clone();
        let target = crate::explorer::RevealTarget {
            db,
            schema,
            kind,
            name,
            member,
        };
        self.explorer_reveal_show(spec.as_ref(), target)
    }

    /// 테이블 이름(`[스키마.]이름`)을 메타 객체로(세션 현재 스키마 · 접근성 · SQL Server dbo 폴백) → (스키마, 이름, id).
    fn resolve_table_obj(&self, table: &str) -> Option<(String, String, nsql_run::meta::ObjId)> {
        let (schema_q, name) = nsql_io::split_table(self.sess.dialect, table);
        let cur = self.objlink_cur_schema();
        let (names, snap) = self.explorer.meta_view(self.sess.spec.as_ref());
        let id = self.objlink_resolve(names, &snap, schema_q.as_deref(), cur.as_deref(), &name)?;
        let o = snap.object(id)?;
        Some((
            names.get(o.schema).to_string(),
            names.get(o.name).to_string(),
            id,
        ))
    }

    /// 테이블의 제약(기본 키 · 외래 키) — `Loaded` = (종류, 열들, 참조 테이블, 참조 열들) 목록 · `Unknown` = 상세 요청을
    /// 보내고 None. 참조 열들은 FK만(비면 모름 → 부모 PK 순서 폴백).
    #[allow(clippy::type_complexity)]
    fn table_keys(
        &mut self,
        id: nsql_run::meta::ObjId,
    ) -> Option<Vec<(char, Vec<String>, Option<String>, Vec<String>)>> {
        let spec = self.sess.spec.clone();
        let (names, snap) = self.explorer.meta_view(spec.as_ref());
        match snap.detail(id) {
            nsql_run::meta::DetailState::Loaded { detail, .. } => Some(
                detail
                    .keys
                    .iter()
                    .map(|k| {
                        (
                            k.kind,
                            k.cols.iter().map(|c| names.get(*c).to_string()).collect(),
                            k.ref_table.map(|t| names.get(t).to_string()),
                            k.ref_cols
                                .iter()
                                .map(|c| names.get(*c).to_string())
                                .collect(),
                        )
                    })
                    .collect(),
            ),
            nsql_run::meta::DetailState::Loading => None,
            nsql_run::meta::DetailState::Unknown => {
                self.explorer.request_detail(spec.as_ref(), id);
                None
            }
        }
    }

    /// ★ 결과 그리드의 외래 키 열 목록을 메타에서 맞춘다(T-180 ⑥ · 결과 도착·메타 도착·설정 변경 때) — 단일 테이블 결과만 ·
    /// 제약을 모르면 한 번 요청(백그라운드 메타 세션 · 테이블마다 캐시) · 끄면 비우고 요청도 않는다.
    pub(crate) fn grid_fk_sync(&mut self) {
        if !self.settings.flag("grid.fk_follow") {
            self.grid.set_fk_cols(Vec::new());
            return;
        }
        let Some((_, _, id)) = self
            .grid
            .reveal_table()
            .and_then(|t| self.resolve_table_obj(&t))
        else {
            self.grid.set_fk_cols(Vec::new());
            return;
        };
        let cols = self
            .table_keys(id)
            .map(|keys| {
                keys.into_iter()
                    .filter(|(k, _, _, _)| *k == 'R')
                    .flat_map(|(_, cols, _, _)| cols)
                    .collect()
            })
            .unwrap_or_default();
        self.grid.set_fk_cols(cols);
    }

    /// ★ 셀 메뉴 "참조 행 보기"(T-180 ⑥): 원본 행 `row`의 열 `col`이 속한 외래 키 → 부모 테이블을 **참조 열로** 조회해 새 결과 탭에.
    /// 참조 열 = 메타의 FK 참조 컬럼(`ref_cols` · T-178 10-06)이 있으면 그것(유니크 키 참조도 맞다) · 없으면 부모 PK 순서
    /// (JOIN 조건 조각과 같은 규칙) · NULL 키·열 수 불일치·제약 미로딩 = 상태줄.
    pub(crate) fn follow_fk(&mut self, row: usize, col: &str) {
        let fail = |a: &mut Self, why: Msg| {
            a.sess.status = tf(Msg::StFkCannot, &[t(why)]);
            a.redraw();
        };
        let Some((_, _, id)) = self
            .grid
            .reveal_table()
            .and_then(|t| self.resolve_table_obj(&t))
        else {
            return fail(self, Msg::StObjRevealNone);
        };
        let Some(keys) = self.table_keys(id) else {
            return fail(self, Msg::StFkLoading);
        };
        let Some((_, fk_cols, Some(parent), ref_cols)) =
            keys.into_iter().find(|(k, cols, rt, _)| {
                *k == 'R' && rt.is_some() && cols.iter().any(|c| c.eq_ignore_ascii_case(col))
            })
        else {
            return fail(self, Msg::StFkNoPk);
        };
        let Some((pschema, pname, pid)) = self.resolve_table_obj(&parent) else {
            return fail(self, Msg::StObjRevealNone);
        };
        let pk_cols = if !ref_cols.is_empty() && ref_cols.len() == fk_cols.len() {
            ref_cols
        } else {
            let Some(pkeys) = self.table_keys(pid) else {
                return fail(self, Msg::StFkLoading);
            };
            let Some((_, pk_cols, _, _)) = pkeys.into_iter().find(|(k, _, _, _)| *k == 'P') else {
                return fail(self, Msg::StFkNoPk);
            };
            if pk_cols.len() != fk_cols.len() {
                return fail(self, Msg::StFkNoPk);
            }
            pk_cols
        };
        let values = self.grid.row_values(row, &fk_cols);
        if values.len() != fk_cols.len() || values.iter().any(|(_, v)| *v == nsql_core::Value::Null)
        {
            return fail(self, Msg::StFkNull);
        }
        let d = self.sess.dialect;
        let conds: Vec<String> = pk_cols
            .iter()
            .zip(values.iter())
            .map(|(pk, (_, v))| {
                format!(
                    "{} = {}",
                    nsql_catalog::quote_ident(d, pk),
                    v.to_sql_literal(d)
                )
            })
            .collect();
        let sql = format!(
            "SELECT * FROM {} WHERE {}",
            nsql_catalog::qualified(d, &pschema, &pname),
            conds.join(" AND ")
        );
        self.run_in_fresh_tab(sql);
    }

    /// ★ 명령 `obj.reveal`(F4 · 팔레트 · T-180): **캐럿 아래** 객체를 객체 탐색기에서 찾는다 — 우클릭 메뉴와 같은 판정
    /// (실제 객체로 풀릴 때만) · 링크는 Ctrl을 누르는 동안만 분석되므로 잠시 누른 것으로 치고 분석한 뒤 되돌린다.
    /// 캐럿이 링크 안이거나 양 끝에 닿아 있으면 그 링크 · 없으면 상태줄 안내.
    pub(crate) fn objlink_reveal_at_caret(&mut self) {
        if self.focus != Focus::Editor {
            return;
        }
        let was = self.link_force_on();
        self.objlink_sync();
        let caret = self.editors.cur().caret();
        let hit = self
            .objlinks
            .links
            .iter()
            .position(|l| l.range.0 <= caret && caret <= l.range.1);
        match hit {
            Some(k) if self.objlink_reveal_target(k).is_some() => self.objlink_reveal(k),
            // 못 푼 이름인데 다른 스키마에 후보가 있으면 **후보 메뉴**를 캐럿 아래에(T-180 ⑦) — F4로도 고를 수 있게.
            Some(k) if !self.objlink_candidates(k).is_empty() => {
                let tb = self.editors.cur();
                if let Some(p) = tb.caret_point() {
                    let at = Point {
                        x: p.x,
                        y: p.y + tb.line_h(),
                    };
                    self.objlink_open_menu(k, at);
                }
            }
            _ => {
                self.sess.status = t(Msg::StObjRevealNone).into();
                self.redraw();
            }
        }
        self.link_force_restore(was);
        if !(was.0 && was.1) {
            self.objlink_sync();
        }
    }

    /// 자체 시험(기동 명령 `objlink.reveal:<이름>`): 분석된 링크 가운데 이름이 같은 첫 링크로 찾기.
    pub(crate) fn objlink_reveal_named(&mut self, name: &str) -> bool {
        // 링크는 Ctrl(⌘)을 누르는 동안만 분석된다 → 시험에서는 잠시 누른 것으로 치고 분석한 뒤 되돌린다.
        let was = self.link_force_on();
        self.objlink_sync();
        let ok = self.objlink_reveal_named_inner(name);
        self.link_force_restore(was);
        if !(was.0 && was.1) {
            self.objlink_sync();
        }
        ok
    }

    /// 자체 시험(기동 명령 `objlink.dump:<파일>` · ㉙): 분석된 링크 한 줄씩 `종류|이름|known|설명`(Ctrl을 잠시 누른 것으로 치고 분석).
    pub(crate) fn objlink_dump_text(&mut self) -> String {
        let was = self.link_force_on();
        self.objlink_sync();
        let mut out = String::new();
        for k in 0..self.objlinks.links.len() {
            let l = &self.objlinks.links[k];
            let desc = self
                .objlink_describe(k)
                .and_then(|(_, _, d)| d)
                .unwrap_or_default();
            // 다섯째 열 = "탐색기에서 보기" 활성 여부(㉗-g · 메뉴가 흐리던 보고).
            let can = self.objlink_reveal_target(k).is_some();
            out.push_str(&format!(
                "{:?}|{}|{}|{desc}|reveal={can}
",
                l.kind,
                l.qualified(true),
                l.known
            ));
        }
        self.link_force_restore(was);
        if !(was.0 && was.1) {
            self.objlink_sync();
        }
        out
    }

    fn objlink_reveal_named_inner(&mut self, name: &str) -> bool {
        let Some(k) = self
            .objlinks
            .links
            .iter()
            .position(|l| l.qualified(false).eq_ignore_ascii_case(name))
        else {
            return false;
        };
        self.objlink_reveal(k);
        true
    }

    /// ★ 링크 k의 우클릭 메뉴를 p에 연다(실제 우클릭 · 자체 시험 `objlink.menu:` 공용 · ㉗-k).
    pub(crate) fn objlink_open_menu(&mut self, k: usize, p: Point) {
        self.objlinks.menu_link = Some(k);
        // 진단(㉗-g · 메뉴가 흐리던 보고): 판정 근거 한 줄을 로그 창에.
        {
            let spec = self.sess.spec.clone();
            let (own, has, used) = self.explorer.meta_pane_info(spec.as_ref());
            let l = &self.objlinks.links[k];
            let line = format!(
                "[objlink] menu link={} kind={:?} known={} reveal={} cur={:?} own_pane={:?} own_meta={} used_pane={}",
                l.qualified(true),
                l.kind,
                l.known,
                self.objlink_reveal_target(k).is_some(),
                self.objlink_cur_schema(),
                own,
                has,
                used
            );
            self.log_win.push(LogEntry::new(LogKind::Info, line));
        }
        // ★ "객체 탐색기에서 보기"(10-01 ㉗) = 실제 객체로 풀릴 때만 활성(미확인 링크 = 흐림).
        let can = self.objlink_reveal_target(k).is_some();
        let mut items = vec![
            CtxItem::item("objlink.copy_desc", t(Msg::MnObjLinkCopyDesc)),
            CtxItem::item("objlink.copy_name_desc", t(Msg::MnObjLinkCopyNameDesc)),
            CtxItem::Separator,
            CtxItem::maybe("objlink.reveal", t(Msg::MnObjLinkReveal), can),
        ];
        // ★ 후보 팝업(T-180 ⑦): 현재 스키마에서 못 푼 이름이 **다른 스키마**에 있으면 고르게 — 자동으로 바꿔 풀지는 않는다(엄격).
        if !can {
            let cands = self.objlink_candidates(k);
            if !cands.is_empty() {
                let children: Vec<CtxItem> = cands
                    .iter()
                    .take(12)
                    .map(|(label, id)| {
                        CtxItem::item(format!("objlink.cand:{}", id.0), label.clone())
                    })
                    .collect();
                items.push(CtxItem::Separator);
                items.push(CtxItem::submenu(
                    "objlink.cands",
                    t(Msg::MnObjLinkCandidates),
                    children,
                ));
            }
        }
        let host = self.window_rect();
        self.objlink_menu.set_scale(self.scale);
        crate::menu_icons::open_at(
            &mut self.objlink_menu,
            p.x,
            p.y,
            items,
            host,
            px(100.0, self.scale),
            self.scale,
        );
        self.redraw();
    }

    /// `이름 - 설명` 복사(사용자 09-29): 테이블 = `테이블 - 설명` · 컬럼 = `테이블.컬럼 - 설명` · 스키마 접두는 `objlink.show_schema` ·
    /// 설명이 없으면 이름만 복사하고 상태줄에 알린다.
    fn objlink_copy_name_desc(&mut self, k: usize) {
        let Some((_, name, desc)) = self.objlink_describe(k) else {
            return;
        };
        let text = match &desc {
            Some(d) => format!("{name} - {d}"),
            None => name.clone(),
        };
        self.sess.status = if !clipboard::write_text(&text) {
            t(Msg::StCopyFailed).into()
        } else if desc.is_some() {
            tf(Msg::StObjLinkCopiedNameDesc, &[&text])
        } else {
            tf(Msg::StObjLinkCopiedNameOnly, &[&name])
        };
        self.redraw();
    }

    fn window_rect(&self) -> Rect {
        self.window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or(Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2))
    }

    fn objlink_copy_desc(&mut self, k: usize) {
        let Some((_, name, desc)) = self.objlink_describe(k) else {
            return;
        };
        match desc {
            Some(d) => {
                self.sess.status = if clipboard::write_text(&d) {
                    tf(Msg::StObjLinkCopied, &[&name, &d])
                } else {
                    t(Msg::StCopyFailed).into()
                };
            }
            None => self.sess.status = tf(Msg::StObjLinkNoDesc, &[&name]),
        }
        self.redraw();
    }

    /// 우클릭 메뉴 라우팅(열려 있으면 모달 · 바깥 클릭은 닫고 통과).
    pub(crate) fn route_objlink_menu(&mut self, ev: &InputEvent) -> bool {
        if !self.objlink_menu.is_open() {
            return false;
        }
        let outside = self.objlink_menu.is_outside_click(ev);
        let consumed = self.objlink_menu.on_event(ev) && !outside;
        if let Some(id) = self.objlink_menu.take_picked() {
            self.objlink_menu_pick(&id);
            self.redraw();
            return true;
        }
        if consumed || self.objlink_menu.is_open() {
            self.redraw();
            return true;
        }
        false
    }

    /// 메뉴 항목 확정(마우스 확정 · 자체 시험 `objlink.pick:<id>` 공용 · ㉗-k): 메뉴가 가리키던 링크로 동작 · 번호가 없으면 로그.
    pub(crate) fn objlink_menu_pick(&mut self, id: &str) {
        let Some(k) = self.objlinks.menu_link.take() else {
            self.log_win.push(LogEntry::new(
                LogKind::Info,
                format!(
                    "[objlink] pick id={id} but menu_link=None (links={})",
                    self.objlinks.links.len()
                ),
            ));
            return;
        };
        self.log_win.push(LogEntry::new(
            LogKind::Info,
            format!("[objlink] pick id={id} link={k}"),
        ));
        if let Some(oid) = id
            .strip_prefix("objlink.cand:")
            .and_then(|n| n.parse::<u32>().ok())
        {
            self.reveal_obj_id(ObjId(oid));
            return;
        }
        match id {
            "objlink.copy_desc" => self.objlink_copy_desc(k),
            "objlink.copy_name_desc" => self.objlink_copy_name_desc(k),
            "objlink.reveal" => self.objlink_reveal(k),
            _ => {}
        }
    }

    /// 다른 스키마의 같은 이름 후보(T-180 ⑦) — 스키마를 쓰지 않은 테이블·루틴 링크가 현재 스키마에서 안 풀릴 때만 ·
    /// (표시 라벨 `SCHEMA.NAME [종류]`, 객체 id).
    fn objlink_candidates(&self, k: usize) -> Vec<(String, ObjId)> {
        let Some(link) = self.objlinks.links.get(k) else {
            return Vec::new();
        };
        // 스키마를 적은 이름은 그 스키마에서만(사용자 10-08 "인접 추가 검사하지 않도록") · 컬럼·제약은 후보 없음.
        if link.schema.is_some() || matches!(link.kind, LinkKind::Column | LinkKind::Constraint) {
            return Vec::new();
        }
        let (names, snap) = self.explorer.meta_view(self.sess.spec.as_ref());
        snap.lookup_any_schema(names, &link.name)
            .into_iter()
            .filter_map(|id| {
                let o = snap.object(id)?;
                Some((
                    format!(
                        "{}.{}  [{:?}]",
                        names.get(o.schema),
                        names.get(o.name),
                        o.kind
                    ),
                    id,
                ))
            })
            .collect()
    }

    /// 메타 객체 id로 객체 탐색기에서 찾기(후보 팝업의 선택).
    fn reveal_obj_id(&mut self, id: ObjId) {
        let target = {
            let (names, snap) = self.explorer.meta_view(self.sess.spec.as_ref());
            snap.object(id).map(|o| {
                (
                    names.get(o.schema).to_string(),
                    o.kind,
                    names.get(o.name).to_string(),
                )
            })
        };
        let Some((schema, kind, name)) = target else {
            return;
        };
        let (db, schema) = match (self.sess.dialect, schema.split_once('.')) {
            (nsql_core::Dialect::Mssql, Some((d, s))) if !s.is_empty() => {
                (Some(d.to_string()), s.to_string())
            }
            _ => (None, schema),
        };
        let spec = self.sess.spec.clone();
        self.explorer_reveal_show(
            spec.as_ref(),
            crate::explorer::RevealTarget {
                db,
                schema,
                kind,
                name,
                member: None,
            },
        );
    }

    /// 자체 시험(㉗-k): 이름으로 링크를 찾아 **우클릭한 것처럼** 메뉴를 연다(Ctrl을 잠시 누른 것으로 치고 분석).
    pub(crate) fn objlink_menu_named(&mut self, name: &str) -> bool {
        let was = self.link_force_on();
        self.objlink_sync();
        let found = self
            .objlinks
            .links
            .iter()
            .position(|l| l.qualified(false).eq_ignore_ascii_case(name));
        // 링크 글자의 가운데(왼쪽 위 꼭짓점은 경계라 `index_at_point`가 앞 글자를 줄 수 있다).
        let pt = found.and_then(|k| {
            let tb = self.editors.cur();
            let (a, e) = self.objlinks.links[k].range;
            let p0 = tb.point_at(a)?;
            let p1 = tb.point_at(e)?;
            Some(Point {
                x: (p0.x + p1.x) / 2,
                y: p0.y + tb.line_h() / 2,
            })
        });
        self.log_win.push(LogEntry::new(
            LogKind::Info,
            format!(
                "[objlink] menu_named {name}: active={} links={} found={found:?} point={pt:?} suitable={} enabled={}",
                self.objlinks.active,
                self.objlinks.links.len(),
                self.objlink_suitable(),
                self.objlink_enabled()
            ),
        ));
        let Some(p) = pt else {
            self.link_force_restore(was);
            return false;
        };
        let diag = {
            let tb = self.editors.cur();
            let k = found.unwrap_or(0);
            let r = self.objlinks.links.get(k).map(|l| l.range);
            format!(
                "idx_at={:?} range={:?} end={:?} bounds={:?}",
                tb.index_at_point(p),
                r,
                r.and_then(|(_, e)| tb.point_at(e)),
                tb.bounds()
            )
        };
        let ok = found.is_some();
        if let Some(k) = found {
            self.objlink_open_menu(k, p);
        }
        self.log_win.push(LogEntry::new(
            LogKind::Info,
            format!(
                "[objlink] menu_named click ok={ok} open={} {diag}",
                self.objlink_menu.is_open()
            ),
        ));
        self.link_force_restore(was);
        ok
    }

    /// 자체 시험(㉗-k): 메뉴가 열린 채 재분석을 **강제**(선적재 응답으로 stamp가 바뀐 상황 흉내) — 메뉴 링크가 살아남아야 한다.
    pub(crate) fn objlink_resync_forced(&mut self) {
        let was = self.link_force_on();
        self.objlinks.stamp = u64::MAX;
        // 메뉴가 열려 있으면 미루는 규칙이 있으므로 여기서는 그 규칙을 지나쳐 재분석 본체만 돈다(최악 조건).
        let menu_was_open = self.objlink_menu.is_open();
        if menu_was_open {
            self.objlink_menu_force_closed_for_resync = true;
        }
        self.objlink_sync();
        self.objlink_menu_force_closed_for_resync = false;
        self.link_force_restore(was);
    }

    /// 그릴 툴팁(커서 아래 링크의 설명 · 표시 설정 켜짐) — (본문, 링크 글자 사각형). 페인트가 표면을 빌리기 **전에** 셈한다.
    /// 미확인 객체(메타에 없음)는 "(현재 연결에 없는 객체)".
    pub(crate) fn objlink_tip(&self) -> Option<(String, Rect)> {
        if !self.objlinks.active || !self.objlink_tooltip_on() {
            return None;
        }
        let k = self.objlinks.hot?;
        let (kind, name, desc) = self.objlink_describe(k)?;
        let link = &self.objlinks.links[k];
        let second = match desc {
            Some(d) => d,
            // ★ 없는 객체(적힌 스키마·현재 스키마에 없음)는 카드·툴팁을 띄우지 않는다(사용자 10-08 "해당 DB에 있는지만 판단 · 인접 검사 없음 ·
            //   없는 객체는 카드 없음") — 밑줄(벽돌색)만 남아 "메타에 없음"을 알린다 · 우클릭 메뉴는 그대로.
            None if !link.known => return None,
            None => t(Msg::ObjLinkNoDesc).to_string(),
        };
        let text = format!("{kind} {name}\n{second}");
        // 열 머리 카드 = 앵커가 편집기 글자가 아니라 머리 칸(사용자 10-07).
        if let Some(h) = self.objlinks.header.as_ref() {
            if h.link == Some(k) {
                return Some((text, h.anchor));
            }
        }
        let tb = self.editors.cur();
        let (a, e) = link.range;
        let (p0, p1) = (tb.point_at(a)?, tb.point_at(e)?);
        // `point_at`의 y = 줄 **바닥**(아래 팝업용) → 링크 글자 사각형은 한 줄 위부터(협업 V1 10-06 "카드가 글자를 덮음"의 원인).
        let lh = tb.line_h();
        Some((text, Rect::new(p0.x, p0.y - lh, (p1.x - p0.x).max(1), lh)))
    }
}

/// ★ 팝업 층: 설명 **카드**(툴팁 글 + 동작 버튼 줄 · T-179 ③) — 버튼이 없으면 `paint_tip`과 같은 모양. 배치는 `paint_tip`의
/// 규칙(`pos`) 뒤 `nudge_into`로 표면 안에. 돌려주는 값 = 사건 처리용 배치(호스트가 `objlinks.card`에 둔다).
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_hover_card(
    dc: &mut dyn nexa_ctl::draw::DrawCtx,
    th: &nexa_ctl::Theme,
    tip: Option<&(String, Rect)>,
    link: usize,
    buttons: &[(&'static str, String, bool)],
    pointer: Option<Point>,
    pressed: Option<&'static str>,
    pos: &str,
    scale: f32,
    clamp: Rect,
    flip_host: Rect,
) -> Option<CardLayout> {
    let (text, anchor) = tip?;
    if buttons.is_empty() {
        paint_tip(dc, th, tip, pos, scale, clamp, flip_host);
        return None;
    }
    let s = |v: f32| (v * scale).round() as i32;
    dc.select_font(nexa_ctl::FontSlot::Status, false);
    let lines: Vec<&str> = text.split('\n').collect();
    let th_line = dc.text_height();
    let text_w = lines.iter().map(|l| dc.text_width(l)).max().unwrap_or(0);
    let btn_h = th_line + s(6.0);
    let widths: Vec<i32> = buttons
        .iter()
        .map(|(_, l, _)| dc.text_width(l) + s(12.0))
        .collect();
    let btn_row_w: i32 = widths.iter().sum::<i32>() + s(6.0) * (buttons.len() as i32 - 1);
    let w = text_w.max(btn_row_w) + s(12.0);
    let h = th_line * lines.len() as i32 + s(8.0) + btn_h + s(8.0);
    let host = nexa_ctl::geom::popup_host(clamp, dc.surface_size());
    let x = match pos {
        "above" => anchor.x,
        "top_left" | "bottom_left" => anchor.x - w - s(4.0),
        _ => anchor.right() + s(4.0),
    };
    // 뒤집기 판정은 **편집기 영역**(위 공간 = 툴바·탭을 덮는 자리가 아니라 편집기 안) · 밀어 넣기는 창 전체.
    let y = flip_vertical(pos, *anchor, h, s(6.0), flip_host.y, flip_host.bottom());
    let r = nexa_ctl::geom::nudge_into(Rect::new(x, y, w, h), host);
    dc.fill_round_rect_alpha(r, s(4.0), th.text, 0.92);
    for (i, line) in lines.iter().enumerate() {
        dc.text(
            r.x + s(6.0),
            r.y + s(4.0) + th_line * i as i32,
            r,
            line,
            th.panel_bg,
        );
    }
    // 버튼 줄 — 머티리얼 텍스트 버튼(옅은 채움 · 외곽선 없음 · hover = 조금 진하게 · 비활성 = 흐린 글).
    let by = r.y + s(4.0) + th_line * lines.len() as i32 + s(6.0);
    let mut bx = r.x + s(6.0);
    let mut out = Vec::with_capacity(buttons.len());
    for ((id, label, on), bw) in buttons.iter().zip(widths) {
        let br = Rect::new(bx, by, bw, btn_h);
        let hot = *on && pointer.is_some_and(|p| br.contains(p));
        // ★ 눌림 효과(사용자 10-07 "클릭시 클릭 효과가 없어"): 누른 버튼 위에 있는 동안 채움을 진하게 + 글자 1px 아래(머티리얼 pressed).
        let down = hot && pressed == Some(*id);
        if *on {
            let a = if down {
                0.6
            } else if hot {
                0.38
            } else {
                0.18
            };
            dc.fill_round_rect_alpha(br, s(3.0), th.panel_bg, a);
        }
        let tx = br.x + (br.w - dc.text_width(label)) / 2;
        let ty = dc.text_center_y(br.y, br.h) + i32::from(down);
        dc.text(
            tx,
            ty,
            br,
            label,
            if *on { th.panel_bg } else { th.text_dim },
        );
        out.push((*id, br, *on));
        bx = br.right() + s(6.0);
    }
    dc.select_font(nexa_ctl::FontSlot::Base, false);
    Some(CardLayout {
        rect: r,
        buttons: out,
        link,
        anchor: *anchor,
    })
}

/// 팝업 층: 설명 툴팁을 링크 글자 기준 `pos`(top_right 기본 · 61 §2-2 = nexa-ctl `draw_tooltip_in`이 표면 안으로 맞춘다)에.
/// `flip_host` = 위/아래 뒤집기 판정 영역(편집기 사각형) · `clamp` = 밀어 넣기 영역(창).
pub(crate) fn paint_tip(
    dc: &mut dyn nexa_ctl::draw::DrawCtx,
    th: &nexa_ctl::Theme,
    tip: Option<&(String, Rect)>,
    pos: &str,
    scale: f32,
    clamp: Rect,
    flip_host: Rect,
) {
    let Some((text, link)) = tip else { return };
    let s = |v: f32| (v * scale).round() as i32;
    // 툴팁 크기(draw_tooltip_in과 같은 셈법: Status 글꼴 · 폭 +12 · 높이 = 줄 수 × 글자 높이 + 8).
    dc.select_font(nexa_ctl::FontSlot::Status, false);
    let lines: Vec<&str> = text.split('\n').collect();
    let w = lines.iter().map(|l| dc.text_width(l)).max().unwrap_or(0) + s(12.0);
    let h = dc.text_height() * lines.len() as i32 + s(8.0);
    let x = match pos {
        // 캐럿 위(시그니처 카드) — 왼쪽을 기준 x에 맞춘다.
        "above" => link.x,
        "top_left" | "bottom_left" => link.x - w - s(4.0),
        _ => link.right() + s(4.0),
    };
    // 위 공간이 없으면 링크 아래로(글자를 덮지 않게 · 판정 = 편집기 영역) — 그래도 안 들어가는 것은 draw_tooltip_in이 밀어 넣는다.
    let y = flip_vertical(pos, *link, h, s(6.0), flip_host.y, flip_host.bottom());
    // 자리는 여기서 다 정했다 → 0×0 기준을 "아래 6px · 가로 중앙"으로 역산해 **방향 고정(아래)** 으로 그린다. 종전 `draw_tooltip_in`은
    //   전역 기본이 "위"(nexa-ui 171 `set_tooltip_above` · 10-07)가 된 뒤 기준 **위**로 한 번 더 올려 시그니처 카드가 캐럿 줄에서
    //   카드 높이 + 12px만큼 더 떠 보였다(사용자 10-08 "캐럿 바로 윗줄에 · 여러 줄이면 끝줄이 캐럿 윗줄에").
    let anchor = Rect::new(x + w / 2, y - s(6.0), 0, 0);
    nexa_ctl::draw::draw_tooltip_in_dir(dc, th, anchor, (clamp.x, clamp.w), text, scale, false);
}

/// Ctrl+좌클릭이 할 일(`objlink.click`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ClickAction {
    Copy,
    Reveal,
    /// 캐럿 추가(기본 · 사용자 10-20 · D-312) — Ctrl+좌클릭을 편집기로 보낸다(캐럿 추가/제거) · 밑줄·툴팁·hover 카드는 그대로.
    Caret,
}

/// Ctrl+좌클릭 **누름**을 링크가 삼키는가(놓을 때 동작 · input.rs) — Shift 없음 = `ctrl.click`이 캐럿이 아닐 때 ·
/// Shift = `ctrl.shift_click`이 편집기가 아닐 때(순수 · MC/DC · D-313).
pub(crate) fn ctrl_click_arms_link(
    click: Option<&str>,
    shift_click: Option<&str>,
    shift: bool,
) -> bool {
    if shift {
        shift_click != Some("editor")
    } else {
        click_action(click, false) != ClickAction::Caret
    }
}

/// Ctrl+우클릭이 링크 메뉴를 여는가(`ctrl.right_click` · 기본 = 편집기 메뉴).
fn ctrl_rclick_links(setting: Option<&str>) -> bool {
    setting == Some("link_menu")
}

/// 설정값과 "실제 객체로 풀리는가"로 동작을 정한다 — `reveal`이어도 못 푸는 링크(미확인 · 내장 표)는 복사 ·
/// `caret`(기본 · D-312)은 풀림과 무관하게 편집기로(캐럿 토글).
fn click_action(setting: Option<&str>, can_reveal: bool) -> ClickAction {
    match setting {
        Some("reveal") if can_reveal => ClickAction::Reveal,
        Some("copy") | Some("reveal") => ClickAction::Copy,
        Some("caret") | None => ClickAction::Caret,
        _ => ClickAction::Copy,
    }
}

/// ★ T-315: SQL Server 확장 속성 프로시저의 명명 인자(`@level0type/name` 스키마 · `@level1type/name` 테이블·뷰·루틴 ·
/// `@level2type/name` 컬럼·제약)에서 **문자열 속 이름**을 링크로(범위 = 따옴표 안 · `N'…'`의 N은 별도 낱말). 순수.
fn extprop_links(
    toks: &[nsql_format::Token],
    start: usize,
    char_at: &mut dyn FnMut(usize) -> usize,
    res: &dyn Resolver,
) -> Vec<Link> {
    use nsql_format::Kind;
    // (종류, (이름, 바이트 시작, 바이트 끝)) × level 0~2
    type Level = (Option<String>, Option<(String, usize, usize)>);
    let mut lv: [Level; 3] = Default::default();
    let mut j = start + 1;
    while j < toks.len() {
        let t = &toks[j];
        if t.is_punct(";")
            || (t.kind == Kind::Word && matches!(t.up().as_str(), "EXEC" | "EXECUTE" | "GO"))
        {
            break;
        }
        // 명명 인자 = `@level1name`(렉서 = `Kind::Bind` · 접두 `@` 포함).
        if matches!(t.kind, Kind::Bind | Kind::Word) && t.text.starts_with('@') {
            let key = t.up();
            if let Some(rest) = key.strip_prefix("@LEVEL") {
                // 첫 **글자**로 가른다 — 바이트 1에서 자르면 `@level가`(렉서는 한글도 이름으로 받는다)에서 글자 중간이라 패닉한다.
                let mut it = rest.chars();
                let n = it.next().and_then(|c| c.to_digit(10)).map(|d| d as usize);
                let what = it.as_str();
                if let Some(n) = n {
                    if n < 3 {
                        let mut v = j + 1;
                        while v < toks.len() && toks[v].text != "=" {
                            v += 1;
                        }
                        v += 1;
                        while v < toks.len()
                            && toks[v].kind == Kind::Word
                            && toks[v].text.eq_ignore_ascii_case("N")
                        {
                            v += 1;
                        }
                        if let Some(st) = toks.get(v).filter(|s| s.kind == Kind::Str) {
                            // `'x'` · `N'x'`(접두는 같은 토큰 안) — 첫 따옴표와 끝 따옴표 사이가 이름.
                            let q0 = st.text.find('\'').unwrap_or(0);
                            let q1 = st.text.rfind('\'').unwrap_or(st.text.len());
                            let inner = if q1 > q0 { &st.text[q0 + 1..q1] } else { "" };
                            let s0 = st.span.0 + q0 + 1;
                            let s1 = s0 + inner.len();

                            match what {
                                "TYPE" => lv[n].0 = Some(inner.to_uppercase()),
                                "NAME" => lv[n].1 = Some((inner.to_string(), s0, s1)),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        j += 1;
    }
    let mut out = Vec::new();
    let schema = match (&lv[0].0, &lv[0].1) {
        (Some(t), Some((n, ..))) if t == "SCHEMA" => Some(n.clone()),
        _ => None,
    };
    let Some((obj, o0, o1)) = lv[1].1.clone() else {
        return out;
    };
    let obj_kind = match lv[1].0.as_deref() {
        Some("TABLE" | "VIEW") => Some(LinkKind::Table),
        Some("PROCEDURE" | "FUNCTION") => Some(LinkKind::Routine),
        _ => None,
    };
    let Some(obj_kind) = obj_kind else {
        return out;
    };
    let class = res.object_class(schema.as_deref(), &obj);
    let known = match obj_kind {
        LinkKind::Table => class == Some(ObjClass::Relation),
        _ => class == Some(ObjClass::Routine),
    };
    out.push(Link {
        range: (char_at(o0), char_at(o1)),
        kind: obj_kind,
        schema: schema.clone(),
        owner: None,
        name: obj.clone(),
        known,
    });
    if let (Some(t2), Some((m, m0, m1))) = (&lv[2].0, &lv[2].1) {
        let kind = match t2.as_str() {
            "COLUMN" => Some(LinkKind::Column),
            "CONSTRAINT" => Some(LinkKind::Constraint),
            _ => None,
        };
        if let Some(kind) = kind {
            let known = known
                && match kind {
                    LinkKind::Column => res.has_column(schema.as_deref(), &obj, m) != Some(false),
                    _ => res.has_constraint(schema.as_deref(), &obj, m) != Some(false),
                };
            out.push(Link {
                range: (char_at(*m0), char_at(*m1)),
                kind,
                schema,
                owner: Some(obj),
                name: m.clone(),
                known,
            });
        }
    }
    out
}

/// DDL 머리 낱말 뒤의 이름 자리 — `CREATE/ALTER/DROP … <종류> <이름>`의 `<종류>`가 무엇이면 어떤 링크인가(순수).
fn ddl_head_kind(prev_up: &str) -> Option<LinkKind> {
    match prev_up {
        "PROCEDURE" | "FUNCTION" | "PACKAGE" | "BODY" | "TRIGGER" | "TYPE" => {
            Some(LinkKind::Routine)
        }
        "TABLE" | "VIEW" | "SYNONYM" | "SEQUENCE" | "INDEX" => Some(LinkKind::Table),
        _ => None,
    }
}

/// 수식키 자체의 누름인가(Ctrl·Shift·Alt·Super… — 단축키의 "다른 키"가 아니다).
fn is_modifier_key(k: &Key) -> bool {
    matches!(
        k,
        Key::Named(
            NamedKey::Control
                | NamedKey::Shift
                | NamedKey::Alt
                | NamedKey::AltGraph
                | NamedKey::Super
                | NamedKey::Meta
                | NamedKey::Hyper
                | NamedKey::CapsLock
                | NamedKey::Fn
        )
    )
}

/// ★ 링크 분석 한 번의 시간(11-25 "복사/붙여넣기 지연"): 50 ms를 넘거나 `NSQL_TRACE_OBJLINK`가 있으면 stderr에 한 줄
///   (`[objlink] analysis <ms> ms · <KB> KB`). 평소 비용 = 시각 두 번.
struct AnalysisTimer {
    at: Instant,
    kb: usize,
}

impl Drop for AnalysisTimer {
    fn drop(&mut self) {
        let ms = self.at.elapsed().as_millis();
        if ms >= 50 || std::env::var_os("NSQL_TRACE_OBJLINK").is_some() {
            eprintln!("[objlink] analysis {ms} ms · {} KB", self.kb);
        }
    }
}

#[cfg(test)]
mod tests {
    /// T-257: 루틴 툴팁 시그니처 = `(이름 부가, …)` · 빈 조각은 건너뜀 · 인자 없음 = `()`.
    #[test]
    fn routine_signature_joins_name_and_detail() {
        use super::routine_signature;
        assert_eq!(routine_signature(&[]), "()");
        assert_eq!(
            routine_signature(&[("P_ID", "IN NUMBER"), ("P_NAME", "OUT VARCHAR2")]),
            "(P_ID IN NUMBER, P_NAME OUT VARCHAR2)"
        );
        assert_eq!(
            routine_signature(&[("@id", "int"), ("@x", " ")]),
            "(@id int, @x)"
        );
        assert_eq!(routine_signature(&[("", "NUMBER")]), "(NUMBER)");
    }

    /// T-257: 컬럼 툴팁 이름 줄 = 타입 · NOT NULL · 기본값(여러 줄 · 긴 식은 한 줄 40자로).
    #[test]
    fn col_type_label_adds_not_null_and_default() {
        use super::col_type_label;
        assert_eq!(col_type_label("NUMBER(10)", None, None), "NUMBER(10)");
        assert_eq!(
            col_type_label("NUMBER(10)", Some(false), None),
            "NUMBER(10) NOT NULL"
        );
        assert_eq!(
            col_type_label("CHAR(1)", Some(false), Some("'Y'")),
            "CHAR(1) NOT NULL DEFAULT 'Y'"
        );
        assert_eq!(
            col_type_label("DATE", Some(true), Some(" SYSDATE\n ")),
            "DATE DEFAULT SYSDATE"
        );
        // 빈 기본값 · 빈 타입 = 붙이지 않는다.
        assert_eq!(col_type_label("DATE", None, Some("  ")), "DATE");
        assert_eq!(col_type_label("", None, Some("1")), "");
        let long = col_type_label("VARCHAR2(200)", None, Some(&"가 ".repeat(60)));
        assert!(long.ends_with('…'), "{long}");
        assert_eq!(
            long.strip_prefix("VARCHAR2(200) DEFAULT ")
                .map(|d| d.chars().count()),
            Some(40)
        );
    }

    /// T-153 ⑤: 변수 링크 = `:이름`·`&이름`(문자열·주석 밖 · `&&` · 숫자 바인드 제외) · 글자 인덱스(한글 앞머리) · known = 호스트 판정.
    #[test]
    fn variable_links_find_binds_and_macros_in_char_indices() {
        use super::{variable_links, LinkKind};
        let text = "한글 SELECT :a, ':x &y' FROM &&tab WHERE c = :B2 AND d = &1 -- :z &q";
        let links = variable_links(text, 10, Some('&'), &|n| n == "A", &|n| n == "TAB");
        let got: Vec<(LinkKind, &str, bool, (usize, usize))> = links
            .iter()
            .map(|l| (l.kind, l.name.as_str(), l.known, l.range))
            .collect();
        // 글자 인덱스: "한글 SELECT " = 10글자 → `:a`는 10..12(+base 10 = 20..22).
        assert_eq!(got[0], (LinkKind::Variable, "A", true, (20, 22)));
        assert_eq!(got[1], (LinkKind::Macro, "TAB", true, (10 + 27, 10 + 32)));
        assert_eq!(got[2], (LinkKind::Variable, "B2", false, (53, 56)));
        assert_eq!(got.len(), 3, "{got:?} — 문자열·주석 안 · 숫자 인자 &1 제외");
    }

    /// 카드 영역 = 카드 ∪ 링크 둘레 상자 + 여유: 틈·비스듬한 경로는 안 · 멀리는 밖.
    #[test]
    fn card_zone_bridges_link_and_card() {
        use super::card_zone_contains;
        use nexa_ctl::geom::{Point, Rect};
        let link = Rect::new(100, 200, 40, 16); // 글자
        let card = Rect::new(144, 150, 300, 44); // top_right: 오른쪽 위
        let z = |x, y| card_zone_contains(card, link, 8, Point { x, y });
        assert!(z(120, 208), "링크 위");
        assert!(z(200, 170), "카드 위");
        assert!(z(142, 197), "링크와 카드 사이 틈");
        assert!(z(141, 180), "비스듬히 올라가는 길(둘레 상자 안)");
        assert!(z(96, 220), "여유 8 px 안");
        assert!(!z(60, 208), "왼쪽 멀리");
        assert!(!z(200, 260), "아래 멀리");
    }

    /// ★ 10-21(사용자 "카드가 윗줄을 덮어 다른 컬럼으로 옮겨도 안 바뀜"): 카드 영역 안 다른 줄 링크 = 머무름 교체 대상 · 같은 링크·같은 줄(즉시
    /// 교체 몫)·영역 밖·버튼 위·링크 없음 = 대상 아님(조건별 독립 영향).
    #[test]
    fn zone_dwell_target_rules() {
        use super::zone_dwell_target;
        assert_eq!(
            zone_dwell_target(Some(2), Some(1), true, false, false),
            Some((2, 1))
        );
        assert_eq!(
            zone_dwell_target(Some(1), Some(1), true, false, false),
            None,
            "같은 링크"
        );
        assert_eq!(
            zone_dwell_target(Some(2), Some(1), false, false, false),
            None,
            "영역 밖"
        );
        assert_eq!(
            zone_dwell_target(Some(2), Some(1), true, true, false),
            None,
            "같은 줄 = 즉시 교체 몫"
        );
        assert_eq!(
            zone_dwell_target(Some(2), Some(1), true, false, true),
            Some((2, 2)),
            "버튼 위 = 2배 머무름"
        );
        assert_eq!(
            zone_dwell_target(None, Some(1), true, false, false),
            None,
            "링크 없음"
        );
        assert_eq!(
            zone_dwell_target(Some(2), None, true, false, false),
            Some((2, 1)),
            "hot 없음"
        );
    }

    /// 카드 영역 안의 링크 교체 = 앵커와 같은 줄 띠에서만(사용자 10-08).
    #[test]
    fn switch_in_zone_only_on_anchor_line() {
        use super::switch_allowed_in_zone;
        use nexa_ctl::geom::{Point, Rect};
        let anchor = Rect::new(100, 200, 60, 18);
        assert!(
            switch_allowed_in_zone(anchor, Point { x: 170, y: 208 }),
            "같은 줄 이웃 단어"
        );
        assert!(
            !switch_allowed_in_zone(anchor, Point { x: 120, y: 180 }),
            "카드로 가는 길의 윗줄 링크"
        );
        assert!(
            !switch_allowed_in_zone(anchor, Point { x: 120, y: 230 }),
            "아랫줄"
        );
    }

    /// 세로 뒤집기: 위가 모자라면 아래 · 아래가 모자라면 위 · 둘 다 모자라면 정방향(밀어 넣기 몫).
    #[test]
    fn flip_vertical_rules() {
        use super::flip_vertical;
        use nexa_ctl::geom::Rect;
        let link = Rect::new(100, 20, 40, 16); // 창 위쪽 1행
                                               // top_right: 위(20-6-44 < 0) 안 됨 → 아래(36+6).
        assert_eq!(flip_vertical("top_right", link, 44, 6, 0, 600), 42);
        // 위 공간이 있으면 정방향.
        let mid = Rect::new(100, 300, 40, 16);
        assert_eq!(flip_vertical("top_right", mid, 44, 6, 0, 600), 250);
        // bottom_right: 아래가 모자라면 위.
        let low = Rect::new(100, 580, 40, 16);
        assert_eq!(flip_vertical("bottom_right", low, 44, 6, 0, 600), 530);
        assert_eq!(flip_vertical("bottom_right", mid, 44, 6, 0, 600), 322);
        // 둘 다 모자라면 정방향 값(호출자가 밀어 넣는다).
        assert_eq!(flip_vertical("top_right", link, 44, 6, 0, 60), -30);
    }

    use super::*;

    struct Fake;
    impl Resolver for Fake {
        fn object_class(&self, schema: Option<&str>, name: &str) -> Option<ObjClass> {
            match (schema, name.to_ascii_uppercase().as_str()) {
                (_, "TB_ORDER" | "TB_ITEM" | "TB_LAZY") => Some(ObjClass::Relation),
                (_, "SP_RUN" | "FN_CALC" | "SP_ADDEXTENDEDPROPERTY") => Some(ObjClass::Routine),
                (_, "PKG_X") => Some(ObjClass::Package),
                _ => None,
            }
        }
        fn has_column(&self, _schema: Option<&str>, table: &str, col: &str) -> Option<bool> {
            let table = table.to_ascii_uppercase();
            if table == "TB_LAZY" {
                return None; // 컬럼 목록을 아직 모른다.
            }
            if !matches!(table.as_str(), "TB_ORDER" | "TB_ITEM") {
                return None;
            }
            Some(matches!(
                (table.as_str(), col.to_ascii_uppercase().as_str()),
                ("TB_ORDER", "ORD_NO" | "ITEM_CD") | ("TB_ITEM", "ITEM_CD" | "ITEM_NM")
            ))
        }
    }

    /// ★ 10-21(134차 win · 사용자 "서브쿼리 안 `T1.컬럼`의 설명이 안 보인다" = 협업 진단 Column 링크 0): 바깥 SELECT로 감싼 서브쿼리 안의
    /// ★ 11-19(사용자 "한 문장인데 첫 서브쿼리에만 설명이 나온다"): 블록마다 같은 별칭 `A`가 다른 테이블 — 컬럼 링크의 주인이
    /// **그 블록의 테이블**이고, 가운데·바깥 블록의 인라인 뷰 컬럼은 원본 컬럼으로(이름을 바꾼 것 포함 · 집계는 링크 없음).
    /// ★ 큰 PL/SQL 패키지 본문의 분석 시간(11-25 사용자 "복사/붙여넣기 지연"): 한 단위 안에 `;` 문장이 수천인 문서에서 별칭 표를
    ///   문장마다 문서 전체로 만들던 것 = 크기의 제곱(Debug 60 KB에 11 초 · 200 KB는 끝나지 않음). 고친 뒤 200 KB ≈ 0.2 초 —
    ///   넉넉한 상한(5 초)으로 제곱 회귀만 잡는다. 문장 안의 별칭은 그 문장에서만 풀려야 한다(구간을 문장으로 좁힌 것의 확인).
    #[test]
    fn scan_large_package_body_is_not_quadratic() {
        let mut text = String::from(
            "CREATE OR REPLACE PACKAGE BODY pkg_big IS
",
        );
        let mut i = 0;
        while text.len() < 200 * 1024 {
            i += 1;
            text.push_str(&format!(
                "PROCEDURE cr_item_{i}(p_a VARCHAR2) IS
  v_cnt NUMBER;
BEGIN
  SELECT COUNT(*) INTO v_cnt FROM emp a JOIN dept b ON a.deptno = b.deptno WHERE a.ename = p_a;
  UPDATE emp e SET e.sal = v_cnt WHERE e.ename = p_a;
  COMMIT;
END cr_item_{i};

"
            ));
        }
        text.push_str(
            "END pkg_big;
/
",
        );
        let t0 = std::time::Instant::now();
        let v = scan(&text, Some(nsql_core::Dialect::Oracle), &Fake);
        let ms = t0.elapsed().as_millis();
        assert!(ms < 5000, "scan took {ms} ms for {} KB", text.len() / 1024);
        // 문장마다 `emp`·`dept` 테이블 링크가 나온다(문장 수만큼 · 별칭 a/b/e는 그 문장 안에서만 풀린다).
        let tables = v.iter().filter(|l| l.kind == LinkKind::Table).count();
        assert!(tables >= 3 * i, "table links {tables} for {i} procedures");
    }

    #[test]
    fn same_alias_in_each_block_links_to_its_own_table() {
        let text = "SELECT * FROM ( \
            SELECT A.ORD_NO, B.ITEM_NM, C.QTY_SUM \
            FROM ( SELECT A.ORD_NO, A.ITEM_CD AS CD FROM TB_ORDER A ) A \
            LEFT OUTER JOIN ( SELECT A.ITEM_CD, A.ITEM_NM FROM TB_ITEM A ) B ON B.ITEM_CD = A.CD \
            LEFT OUTER JOIN ( SELECT A.ORD_NO, SUM(A.ITEM_CD) AS QTY_SUM FROM TB_ORDER A ) C ON C.ORD_NO = A.ORD_NO \
            ) A WHERE A.ORD_NO = '1' ORDER BY A.ITEM_NM";
        let v = scan(text, Some(nsql_core::Dialect::Oracle), &Fake);
        let cols: Vec<(String, String)> = v
            .iter()
            .filter(|l| l.kind == LinkKind::Column && l.known)
            .map(|l| (l.owner.clone().unwrap_or_default(), l.name.clone()))
            .collect();
        let count = |t: &str, c: &str| cols.iter().filter(|x| x.0 == t && x.1 == c).count();
        // TB_ITEM의 컬럼은 둘째 블록 안(A.ITEM_CD · A.ITEM_NM) + 가운데(B.ITEM_NM · B.ITEM_CD) + 바깥(A.ITEM_NM).
        assert_eq!(count("TB_ITEM", "ITEM_NM"), 3, "{cols:?}");
        assert_eq!(count("TB_ITEM", "ITEM_CD"), 2, "{cols:?}");
        // TB_ORDER.ITEM_CD = 첫 블록 안 A.ITEM_CD + 가운데 `A.CD`(이름을 바꾼 것 → 원본) + 셋째 블록 SUM(A.ITEM_CD).
        assert_eq!(count("TB_ORDER", "ITEM_CD"), 3, "{cols:?}");
        // TB_ORDER.ORD_NO = 첫 블록 1 + 셋째 블록 1 + 가운데 A.ORD_NO ×2 · C.ORD_NO 1 + 바깥 A.ORD_NO 1.
        assert_eq!(count("TB_ORDER", "ORD_NO"), 6, "{cols:?}");
        // 집계 결과(C.QTY_SUM)는 원본이 없다 → 링크 없음.
        assert!(!cols.iter().any(|x| x.1 == "QTY_SUM"), "{cols:?}");
        let tables: Vec<&str> = v
            .iter()
            .filter(|l| l.kind == LinkKind::Table)
            .map(|l| l.name.as_str())
            .collect();
        assert_eq!(tables, vec!["TB_ORDER", "TB_ITEM", "TB_ORDER"]);
    }

    /// 별칭 컬럼도 링크가 되고(주인 = 그 별칭의 테이블) · 바깥의 서브쿼리 별칭(`S.`)도 원본 컬럼으로 링크(11-19).
    #[test]
    fn alias_columns_inside_subquery_are_linked() {
        let text = "SELECT S.ORD_NO, MAX(S.ITEM_NM) FROM ( SELECT T1.ORD_NO, T2.ITEM_NM FROM TB_ORDER T1 JOIN TB_ITEM T2 ON T1.ITEM_CD = T2.ITEM_CD ) S WHERE S.ORD_NO = '1'";
        let v = scan(text, Some(nsql_core::Dialect::Oracle), &Fake);
        let cols: Vec<(String, String, bool)> = v
            .iter()
            .filter(|l| l.kind == LinkKind::Column)
            .map(|l| (l.owner.clone().unwrap_or_default(), l.name.clone(), l.known))
            .collect();
        assert!(
            cols.contains(&("TB_ORDER".into(), "ORD_NO".into(), true)),
            "{cols:?}"
        );
        assert!(
            cols.contains(&("TB_ITEM".into(), "ITEM_NM".into(), true)),
            "{cols:?}"
        );
        assert!(
            cols.contains(&("TB_ORDER".into(), "ITEM_CD".into(), true)),
            "{cols:?}"
        );
        assert!(
            cols.contains(&("TB_ITEM".into(), "ITEM_CD".into(), true)),
            "{cols:?}"
        );
        // ★ 11-19: 바깥 `S.` 컬럼도 인라인 뷰가 그대로 내보낸 원본으로 링크(S.ORD_NO ×2 → TB_ORDER · S.ITEM_NM → TB_ITEM).
        assert_eq!(cols.len(), 7, "안쪽 4 + 바깥 `S.` 3 {cols:?}");
        assert_eq!(
            cols.iter()
                .filter(|c| **c == ("TB_ORDER".to_string(), "ORD_NO".to_string(), true))
                .count(),
            3,
            "{cols:?}"
        );
        let tables: Vec<&str> = v
            .iter()
            .filter(|l| l.kind == LinkKind::Table)
            .map(|l| l.name.as_str())
            .collect();
        assert_eq!(tables, vec!["TB_ORDER", "TB_ITEM"]);
    }

    /// ★ 적힌 스키마에 없는 한정 이름(사용자 10-08): DDL 머리 자리·호출 꼴은 미확인 링크로 남는다 · 그 밖(`x.y` 컬럼 꼴)은 종전대로 없음.
    #[test]
    fn qualified_name_missing_in_schema_is_unknown_link_at_ddl_head() {
        let v = scan(
            "CREATE OR REPLACE PROCEDURE APPDB.SP_NOPE (p IN NUMBER) AS BEGIN OTHER.FN_NOPE(1); END;",
            Some(nsql_core::Dialect::Oracle),
            &Fake,
        );
        let sp = v
            .iter()
            .find(|l| l.name == "SP_NOPE")
            .expect("ddl head link");
        assert_eq!(sp.kind, LinkKind::Routine);
        assert_eq!(sp.schema.as_deref(), Some("APPDB"));
        assert!(!sp.known);
        let fn_ = v.iter().find(|l| l.name == "FN_NOPE").expect("call link");
        assert!(!fn_.known && fn_.kind == LinkKind::Routine);
        assert_eq!(ddl_head_kind("TABLE"), Some(LinkKind::Table));
        assert_eq!(ddl_head_kind("SELECT"), None);
    }

    /// ★ T-315(사용자 10-08 예문): Oracle `ALTER TABLE t ADD (…)` · `COMMENT ON COLUMN` · 제약(ADD/DROP CONSTRAINT · 컬럼 DEFAULT 제약 ·
    /// `PRIMARY KEY (…)` 목록) · SQL Server 괄호 없는 ADD 목록 · `sp_addextendedproperty` 인자 문자열 속 스키마/테이블/컬럼.
    /// ★ 12-22: `@level` 뒤가 숫자가 아닌 다바이트 글자여도 패닉하지 않는다(종전 = `split_at(1)`이 글자 중간).
    #[test]
    fn extended_property_level_arg_with_multibyte_suffix() {
        for text in [
            "EXEC sp_addextendedproperty @level가 = N'x';",
            "EXEC sp_addextendedproperty @level😀name = N'dbo', @level = N'y', @level1 = N'z';",
            "EXEC sp_addextendedproperty @level0name = N'dbo', @level1name = N'한글표';",
        ] {
            let _ = scan(text, Some(nsql_core::Dialect::Mssql), &Fake);
        }
    }

    #[test]
    fn ddl_alter_comment_constraints_and_extended_properties() {
        let text = "ALTER TABLE TB_ORDER ADD (NEW_A VARCHAR2(10), ORD_NO VARCHAR2(5) DEFAULT 'P');\n\
COMMENT ON COLUMN TB_ORDER.ORD_NO IS 'x';\n\
COMMENT ON COLUMN S1.TB_ORDER.ITEM_CD IS 'y';\n\
ALTER TABLE TB_ORDER ADD CONSTRAINT PK_TB_ORDER PRIMARY KEY (ORD_NO);\n\
ALTER TABLE TB_ORDER DROP CONSTRAINT PK_TB_ORDER;\n\
ALTER TABLE dbo.TB_ORDER ADD USE_YN CHAR(1) NOT NULL CONSTRAINT DF_USE DEFAULT ('Y'), REG_DTTM DATETIME2(0) NULL CONSTRAINT DF_REG DEFAULT (SYSDATETIME());\n\
EXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = N'주문 상태', @level0type = N'SCHEMA', @level0name = N'dbo', @level1type = N'TABLE', @level1name = N'TB_ORDER', @level2type = N'COLUMN', @level2name = N'ORD_NO';";
        let v = scan(text, Some(nsql_core::Dialect::Oracle), &Fake);
        let of = |n: &str, k: LinkKind| {
            v.iter()
                .filter(|l| l.name == n && l.kind == k)
                .collect::<Vec<_>>()
        };
        // 테이블 링크 = ALTER ×4 · COMMENT ON COLUMN의 주인은 컬럼 링크로만 · 확장 속성 인자 1(스키마 dbo).
        let tables = of("TB_ORDER", LinkKind::Table);
        assert!(tables.len() >= 5, "{tables:?}");
        assert!(
            tables
                .iter()
                .any(|l| l.schema.as_deref() == Some("dbo") && l.known),
            "확장 속성 인자 테이블 {tables:?}"
        );
        // 새 컬럼(메타에 없음) = 미확인 · 있는 컬럼 = 정상.
        let new_a = of("NEW_A", LinkKind::Column);
        assert_eq!(new_a.len(), 1);
        assert!(!new_a[0].known);
        let ord = of("ORD_NO", LinkKind::Column);
        assert!(
            ord.len() >= 4,
            "ADD 목록 · COMMENT · PRIMARY KEY (…) · 확장 속성 = {ord:?}"
        );
        assert!(ord
            .iter()
            .all(|l| l.known && l.owner.as_deref() == Some("TB_ORDER")));
        // 스키마.테이블.컬럼(COMMENT ON COLUMN S1.TB_ORDER.ITEM_CD) = 컬럼 링크.
        let item = of("ITEM_CD", LinkKind::Column);
        assert_eq!(item.len(), 1, "{v:?}");
        assert_eq!(item[0].schema.as_deref(), Some("S1"));
        // 제약 = PK ×2(ADD · DROP) · DEFAULT 제약 ×2 · 주인 = TB_ORDER · 상세를 모르면(None) 정상.
        let pk = of("PK_TB_ORDER", LinkKind::Constraint);
        assert_eq!(pk.len(), 2, "{v:?}");
        assert!(pk
            .iter()
            .all(|l| l.owner.as_deref() == Some("TB_ORDER") && l.known));
        assert_eq!(of("DF_USE", LinkKind::Constraint).len(), 1);
        assert_eq!(of("DF_REG", LinkKind::Constraint).len(), 1);
        // SQL Server 괄호 없는 ADD 목록 = 둘 다 컬럼(메타에 없어 미확인).
        assert_eq!(of("USE_YN", LinkKind::Column).len(), 1);
        assert_eq!(of("REG_DTTM", LinkKind::Column).len(), 1, "{v:?}");
        // 확장 속성 프로시저 자체 = 루틴 링크(시스템 객체) · 인자 이름(@name 등)은 링크 아님.
        assert!(v
            .iter()
            .any(|l| l.name.eq_ignore_ascii_case("sp_addextendedproperty")
                && l.kind == LinkKind::Routine));
        assert!(v.iter().all(|l| !l.name.starts_with('@')));
    }

    /// `EXEC proc …`(괄호 없음 · 사용자 10-08): 아는 루틴 = 정상 · 모르는 이름 = 미확인 루틴 · `sys.sp_x` 한정도.
    #[test]
    fn exec_without_parens_links_routine() {
        let v = scan(
            "EXEC SP_RUN @a = 1;\nEXEC PROC_TEST @VS_PROJECT_CD = 'BBBB';\nEXECUTE dbo.PROC_TEST;",
            Some(nsql_core::Dialect::Mssql),
            &Fake,
        );
        let f = |n: &str| v.iter().filter(|l| l.name == n).collect::<Vec<_>>();
        assert!(f("SP_RUN")[0].known && f("SP_RUN")[0].kind == LinkKind::Routine);
        let p = f("PROC_TEST");
        assert_eq!(p.len(), 2, "{v:?}");
        assert!(p.iter().all(|l| l.kind == LinkKind::Routine && !l.known));
        assert_eq!(p[1].schema.as_deref(), Some("dbo"));
        assert!(v.iter().all(|l| !l.name.starts_with('@')));
    }

    fn kinds(text: &str) -> Vec<(String, LinkKind, Option<String>)> {
        scan(text, Some(nsql_core::Dialect::Oracle), &Fake)
            .into_iter()
            .map(|l| (l.name, l.kind, l.owner))
            .collect()
    }

    #[test]
    fn links_tables_columns_and_routines() {
        let v = kinds("select a.ord_no, item_nm, nvl(a.qty, 0), fn_calc(1) from appdb.tb_order a inner join tb_item b on b.item_cd = a.item_cd where pkg_x.is_ok(a.ord_no) = 'Y'");
        let names: Vec<&str> = v.iter().map(|(n, _, _)| n.as_str()).collect();
        assert!(
            names.contains(&"tb_order") && names.contains(&"tb_item"),
            "{v:?}"
        );
        assert!(
            v.iter().any(|(n, k, o)| n == "ord_no"
                && *k == LinkKind::Column
                && o.as_deref() == Some("tb_order")),
            "{v:?}"
        );
        // 접두 없는 컬럼 = 별칭 테이블에서 찾는다(item_nm → tb_item).
        assert!(
            v.iter().any(|(n, k, o)| n == "item_nm"
                && *k == LinkKind::Column
                && o.as_deref() == Some("tb_item")),
            "{v:?}"
        );
        // 함수: 카탈로그에 있는 것만(NVL은 아님).
        assert!(
            v.iter()
                .any(|(n, k, _)| n == "fn_calc" && *k == LinkKind::Routine),
            "{v:?}"
        );
        assert!(!names.contains(&"nvl"), "{v:?}");
        assert!(
            v.iter().any(|(n, k, o)| n == "is_ok"
                && *k == LinkKind::Routine
                && o.as_deref() == Some("pkg_x")),
            "{v:?}"
        );
        // 별칭 자체(a · b)와 키워드는 링크가 아니다.
        assert!(
            !names.contains(&"a") && !names.contains(&"b") && !names.contains(&"select"),
            "{v:?}"
        );
        // 스키마 한정 테이블.
        let t = scan(
            "select 1 from appdb.tb_order x",
            Some(nsql_core::Dialect::Oracle),
            &Fake,
        );
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].schema.as_deref(), Some("appdb"));
        assert_eq!(t[0].qualified(true), "appdb.tb_order");
        assert_eq!(t[0].qualified(false), "tb_order");
        assert!(t[0].known);
    }

    #[test]
    fn ranges_are_char_indices_and_ctes_are_skipped() {
        let text = "with c as (select 1 k from tb_order) select 한글, c.k from c";
        let v = scan(text, Some(nsql_core::Dialect::Oracle), &Fake);
        // tb_order만(CTE c와 c.k는 로컬).
        assert_eq!(v.len(), 1, "{v:?}");
        let (a, e) = v[0].range;
        let s: String = text.chars().skip(a).take(e - a).collect();
        assert_eq!(s, "tb_order");
    }

    /// ★ T-288(사용자 10-07): `CREATE TABLE t (…)`의 컬럼 정의 첫 낱말 · `PRIMARY KEY (…)`/`UNIQUE (…)` 목록 · `ALTER TABLE t ADD/MODIFY c` =
    /// **그 테이블의 컬럼**(테이블이 메타에 있을 때 · 있는 컬럼 = 정상 · 없는 컬럼 = 미확인) · 타입 낱말·제약 키워드·`VARCHAR2(20)` 안 숫자는 링크 아님 ·
    /// 테이블이 메타에 없으면(새 DDL) 컬럼 링크 0.
    #[test]
    fn create_table_column_definitions_resolve_to_that_table() {
        let text = "CREATE TABLE tb_order (\n ord_no NUMBER\n, nope VARCHAR2(10)\n, CONSTRAINT pk_o PRIMARY KEY (ord_no)\n, UNIQUE (nope)\n);\nALTER TABLE tb_order ADD newcol NUMBER;\nALTER TABLE tb_order MODIFY ord_no NUMBER(10);";
        let v = scan(text, Some(nsql_core::Dialect::Oracle), &Fake);
        let cols: Vec<(&str, bool)> = v
            .iter()
            .filter(|l| l.kind == LinkKind::Column)
            .map(|l| (l.name.as_str(), l.known))
            .collect();
        assert!(
            v.iter().filter(|l| l.kind == LinkKind::Table).count() == 3
                && v.iter()
                    .all(|l| l.kind != LinkKind::Table || l.name == "tb_order"),
            "{v:?}"
        );
        assert!(
            v.iter()
                .filter(|l| l.kind == LinkKind::Column)
                .all(|l| l.owner.as_deref() == Some("tb_order")),
            "{v:?}"
        );
        assert_eq!(
            cols.iter().filter(|(n, k)| *n == "ord_no" && *k).count(),
            3,
            "{cols:?}"
        );
        assert_eq!(
            cols.iter().filter(|(n, k)| *n == "nope" && !*k).count(),
            2,
            "{cols:?}"
        );
        assert!(cols.iter().any(|(n, k)| *n == "newcol" && !*k), "{cols:?}");
        let names: Vec<&str> = v.iter().map(|l| l.name.as_str()).collect();
        // `CONSTRAINT pk_o` = 제약 링크(T-315 · 컬럼이 아니다).
        assert!(
            v.iter().any(|l| l.name == "pk_o"
                && l.kind == LinkKind::Constraint
                && l.owner.as_deref() == Some("tb_order")),
            "{v:?}"
        );
        for bad in [
            "NUMBER",
            "VARCHAR2",
            "10",
            "CONSTRAINT",
            "PRIMARY",
            "KEY",
            "UNIQUE",
        ] {
            assert!(
                !names.iter().any(|n| n.eq_ignore_ascii_case(bad)),
                "{bad} {v:?}"
            );
        }
        let w = scan(
            "CREATE TABLE test_bsy (user_id VARCHAR2(20), user_no INTEGER)",
            Some(nsql_core::Dialect::Oracle),
            &Fake,
        );
        assert!(w.iter().all(|l| l.kind == LinkKind::Table), "{w:?}");
    }

    /// 미확인(사용자 09-29 2차): 관계 자리의 이름이 메타에 없으면 링크이되 `known = false` · 별칭 컬럼도 테이블/컬럼이 없으면 미확인 ·
    /// 컬럼 목록을 아직 모르는 테이블의 컬럼은 일단 정상(요청 뒤 다시 판정).
    #[test]
    fn unknown_objects_are_links_but_not_known() {
        let v = scan(
            "select a.eng_time_index, a.ord_no, z.col1 from demo_job a, tb_order b, tb_lazy z",
            Some(nsql_core::Dialect::Oracle),
            &Fake,
        );
        let find = |n: &str| {
            v.iter()
                .find(|l| l.name == n)
                .unwrap_or_else(|| panic!("{n} {v:?}"))
        };
        assert!(!find("demo_job").known);
        assert!(find("tb_order").known);
        assert!(find("tb_lazy").known);
        // demo_job는 메타에 없다 → 그 컬럼도 미확인.
        assert_eq!(find("eng_time_index").kind, LinkKind::Column);
        assert!(!find("eng_time_index").known);
        // b가 아니라 a.ord_no — a = demo_job(없음) → 미확인.
        assert!(!find("ord_no").known);
        // 컬럼 목록 미확정 테이블의 컬럼 = 정상 취급.
        assert!(find("col1").known);
        // 확인된 테이블의 없는 컬럼 = 미확인.
        let w = scan(
            "select b.nope from tb_order b",
            Some(nsql_core::Dialect::Oracle),
            &Fake,
        );
        assert!(
            !w.iter()
                .find(|l| l.name == "nope")
                .expect("nope link")
                .known,
            "{w:?}"
        );
    }

    /// ★ 접근성(96 §6 · 사용자 09-30): 자기 현재 스키마 · PUBLIC = 보임 · 다른 스키마 = 수집 계정 == 세션 계정일 때만.
    #[test]
    fn schema_visible_rules() {
        use super::schema_visible;
        // EDU01 세션(수집 계정 APPDB): 자기 스키마 O · APPDB 것 X · PUBLIC O.
        assert!(schema_visible(
            "EDU01",
            Some("EDU01"),
            Some("EDU01"),
            Some("APPDB")
        ));
        assert!(!schema_visible(
            "APPDB",
            Some("EDU01"),
            Some("EDU01"),
            Some("APPDB")
        ));
        assert!(schema_visible(
            "PUBLIC",
            Some("EDU01"),
            Some("EDU01"),
            Some("APPDB")
        ));
        // APPDB 세션(수집 계정 APPDB): EDU01 것도 O(권한이 있어 수집됐다) · 계정 모르면 X.
        assert!(schema_visible(
            "EDU01",
            Some("APPDB"),
            Some("APPDB"),
            Some("APPDB")
        ));
        assert!(!schema_visible("EDU01", Some("APPDB"), None, Some("APPDB")));
        assert!(!schema_visible("EDU01", Some("APPDB"), Some("APPDB"), None));
        // 대소문자 무시.
        assert!(schema_visible("edu01", Some("EDU01"), None, None));
    }

    /// T-257: 정적 표에 없는 SYS 패키지도 사전 버킷(`$dict` · Package)에 있으면 링크 대상 · 접두 규칙은 정적 표와 같다 ·
    /// 사전 버킷의 뷰는 패키지로 보지 않는다 · 버킷이 없으면 종전(정적 표)대로.
    #[test]
    fn dict_bucket_packages_are_link_targets() {
        use nsql_catalog::ObjectKind;
        use nsql_core::Dialect;
        use nsql_run::meta::{MetaStore, NewObj};
        let obj = |n: &str| NewObj {
            name: n.into(),
            ..Default::default()
        };
        let mut m = MetaStore::new(1 << 20);
        m.set_schemas(&["APPDB".into()], Some("APPDB"));
        let class = |m: &MetaStore, sc: Option<&str>, n: &str| {
            SnapResolver::new(
                &m.names,
                &m.snapshot(),
                Some(Dialect::Oracle),
                Some("APPDB".into()),
                Some("APPDB".into()),
                None,
            )
            .object_class(sc, n)
        };
        // 버킷 전: 정적 표에 있는 것만.
        assert_eq!(class(&m, None, "DBMS_XPLAN"), Some(ObjClass::Package));
        assert_eq!(class(&m, None, "DBMS_AQADM"), None);
        m.load_bucket(
            nsql_catalog::DICT_SCHEMA,
            ObjectKind::View,
            &[obj("ALL_QUEUES")],
            1,
        );
        m.load_bucket(
            nsql_catalog::DICT_SCHEMA,
            ObjectKind::Package,
            &[obj("DBMS_AQADM"), obj("UTL_SMTP")],
            1,
        );
        assert_eq!(class(&m, None, "DBMS_AQADM"), Some(ObjClass::Package));
        assert_eq!(class(&m, None, "dbms_aqadm"), Some(ObjClass::Package));
        assert_eq!(class(&m, Some("SYS"), "UTL_SMTP"), Some(ObjClass::Package));
        assert_eq!(class(&m, Some("APPDB"), "UTL_SMTP"), None);
        assert_eq!(class(&m, None, "DBMS_NO_SUCH"), None);
        // 사전 버킷의 뷰는 패키지가 아니다(정적 표의 사전 객체 판정은 그대로).
        assert_ne!(class(&m, None, "ALL_QUEUES"), Some(ObjClass::Package));
        assert_eq!(class(&m, None, "DBMS_XPLAN"), Some(ObjClass::Package));
    }

    /// ㉙ 시스템 객체 분류(순수): 패키지 · 사전 객체 · 접두 · 모르는 이름.
    #[test]
    fn builtin_class_rules() {
        use nsql_core::Dialect;
        assert_eq!(
            builtin_class(Some(Dialect::Oracle), None, "DBMS_XPLAN"),
            Some(ObjClass::Package)
        );
        assert_eq!(
            builtin_class(Some(Dialect::Oracle), None, "dbms_output"),
            Some(ObjClass::Package)
        );
        assert_eq!(
            builtin_class(Some(Dialect::Oracle), None, "ALL_TABLES"),
            Some(ObjClass::Relation)
        );
        assert_eq!(
            builtin_class(Some(Dialect::Oracle), Some("SYS"), "all_tables"),
            Some(ObjClass::Relation)
        );
        assert_eq!(
            builtin_class(Some(Dialect::Oracle), Some("APPDB"), "ALL_TABLES"),
            None
        );
        assert_eq!(
            builtin_class(Some(Dialect::Oracle), None, "NO_SUCH_THING"),
            None
        );
        assert_eq!(
            builtin_class(Some(Dialect::Mssql), Some("sys"), "objects"),
            Some(ObjClass::Relation)
        );
    }
}

#[cfg(test)]
mod click_tests {
    use super::{click_action, ctrl_click_arms_link, ctrl_rclick_links, ClickAction};

    /// MC/DC — 설정이 reveal일 때만 · 풀릴 때만 보기(각 조건이 단독으로 결과를 뒤집는다).
    #[test]
    fn click_action_mcdc() {
        assert_eq!(click_action(Some("reveal"), true), ClickAction::Reveal);
        assert_eq!(click_action(Some("copy"), true), ClickAction::Copy);
        assert_eq!(click_action(Some("reveal"), false), ClickAction::Copy);
        // D-312: 기본(None)·`caret` = 편집기로(캐럿 토글) · 풀림 여부와 무관.
        assert_eq!(click_action(None, true), ClickAction::Caret);
        assert_eq!(click_action(Some("caret"), true), ClickAction::Caret);
        assert_eq!(click_action(Some("caret"), false), ClickAction::Caret);
        assert_eq!(click_action(Some("bogus"), true), ClickAction::Copy);
    }

    #[test]
    fn ctrl_click_arms_link_mcdc() {
        // (ctrl.click, ctrl.shift_click, shift) → 누름을 무장(삼킴)하는가 — 조건별 독립 영향(D-313).
        assert!(!ctrl_click_arms_link(Some("caret"), None, false));
        assert!(ctrl_click_arms_link(Some("copy"), None, false));
        assert!(ctrl_click_arms_link(Some("reveal"), None, false));
        assert!(!ctrl_click_arms_link(None, None, false));
        assert!(ctrl_click_arms_link(Some("caret"), None, true));
        assert!(ctrl_click_arms_link(Some("caret"), Some("name_desc"), true));
        assert!(ctrl_click_arms_link(Some("caret"), Some("desc"), true));
        assert!(!ctrl_click_arms_link(Some("caret"), Some("editor"), true));
        assert!(!ctrl_click_arms_link(Some("copy"), Some("editor"), true));
        assert!(ctrl_rclick_links(Some("link_menu")));
        assert!(!ctrl_rclick_links(Some("editor")));
        assert!(!ctrl_rclick_links(None));
    }
}
