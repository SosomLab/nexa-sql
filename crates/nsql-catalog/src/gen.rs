//! ★ **Generate SQL**(docs/83 §3 · 09-25 · 사용자 "테이블 = DML 유형별 · 프로시저 = CALL · 공통 = DDL — 테이블·패키지·프로시저·뷰·
//! 인덱스·제약 등등"). 탐색기 우클릭 ▸ Generate SQL ▸ 항목 → 메타 세션에서 [`generate`] → SQL Preview 모달(호스트).
//!
//! - 바인드 표기 = `:컬럼`(D-203 · 엔진이 방언으로 고쳐 쓴다 DR-8) · 식별자는 방언 인용([`super::qualified`]).
//! - 키 = PK → UNIQUE → 없음([41](../../../docs/41-sql-copy-key-rules.md) 규칙) — 키가 없으면 `WHERE 1 = 0` + 주석(실수로 전부 바꾸지 않게).
//! - DDL 원천 = Oracle `DBMS_METADATA.GET_DDL`(종류 → 메타데이터 타입) · PG `pg_get_*` + sys 구성 · SQL Server `OBJECT_DEFINITION` +
//!   sys 구성 · SQLite `sqlite_master.sql` · 그 밖은 [`super::source`].
//! - CLI = `nsql cat gen <what> <object> [kind] [sub-kind sub-name]`(자동 점검 · GUI와 같은 함수).

use super::tree::{attributes, index_columns};
use super::{
    col, columns, lit, package_members, query, quote_ident, routine_args, source, table_ddl,
    table_detail, Dialect, KeyDef, ObjectInfo, ObjectKind, Session, SubKind,
};
use nsql_core::DbError;

/// 생성할 문장 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GenWhat {
    Select,
    Insert,
    Update,
    Delete,
    Merge,
    Call,
    Ddl,
}

impl GenWhat {
    pub const ALL: [GenWhat; 7] = [
        GenWhat::Select,
        GenWhat::Insert,
        GenWhat::Update,
        GenWhat::Delete,
        GenWhat::Merge,
        GenWhat::Call,
        GenWhat::Ddl,
    ];

    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            GenWhat::Select => "select",
            GenWhat::Insert => "insert",
            GenWhat::Update => "update",
            GenWhat::Delete => "delete",
            GenWhat::Merge => "merge",
            GenWhat::Call => "call",
            GenWhat::Ddl => "ddl",
        }
    }

    /// 메뉴 라벨(SQL 낱말 = 번역 없음).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            GenWhat::Select => "SELECT",
            GenWhat::Insert => "INSERT",
            GenWhat::Update => "UPDATE",
            GenWhat::Delete => "DELETE",
            GenWhat::Merge => "MERGE",
            GenWhat::Call => "CALL",
            GenWhat::Ddl => "DDL",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<GenWhat> {
        let s = s.trim().to_ascii_lowercase();
        GenWhat::ALL
            .iter()
            .copied()
            .find(|w| w.code() == s || (s == "exec" && *w == GenWhat::Call))
    }
}

/// ★ 바인드 변수 목록 주석의 위치(설정 `gen.bind_note` · 사용자 09-28 "변수들을 직관적으로 식별 가능하게 header/tail에 표시").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BindNote {
    Off,
    Header,
    Tail,
    #[default]
    Both,
}

impl BindNote {
    #[must_use]
    pub fn parse(s: &str) -> BindNote {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "0" => BindNote::Off,
            "header" | "head" | "h" => BindNote::Header,
            "tail" | "t" => BindNote::Tail,
            _ => BindNote::Both,
        }
    }
}

/// 문장 안의 `:이름` 바인드(등장 순 · 대소문자 무시 중복 제거 · 문자열/인용 식별자/주석 밖만 · `::` 캐스트 제외).
#[must_use]
pub fn bind_names(sql: &str) -> Vec<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' || c == '"' || c == '`' {
            i += 1;
            while i < chars.len() && chars[i] != c {
                i += 1;
            }
            i += 1;
            continue;
        }
        if c == '-' && chars.get(i + 1) == Some(&'-') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == ':'
            && (i == 0 || chars[i - 1] != ':')
            && chars
                .get(i + 1)
                .is_some_and(|n| n.is_alphabetic() || *n == '_')
        {
            let start = i + 1;
            let mut j = start;
            while j < chars.len()
                && (chars[j].is_alphanumeric() || matches!(chars[j], '_' | '$' | '#'))
            {
                j += 1;
            }
            let name: String = chars[start..j].iter().collect();
            if !out.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                out.push(name);
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// 바인드 목록 주석을 머리/꼬리에 붙인다(없으면 그대로). 주석은 SQL 코드의 일부라 번역하지 않는다.
#[must_use]
pub fn with_bind_note(sql: &str, mode: BindNote) -> String {
    if mode == BindNote::Off {
        return sql.to_string();
    }
    let names = bind_names(sql);
    if names.is_empty() {
        return sql.to_string();
    }
    let list = names
        .iter()
        .map(|n| format!(":{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let n = names.len();
    let mut out = String::with_capacity(sql.len() + list.len() * 2 + 96);
    if matches!(mode, BindNote::Header | BindNote::Both) {
        out.push_str(&format!("-- Bind variables ({n}): {list}\n"));
    }
    out.push_str(sql);
    if matches!(mode, BindNote::Tail | BindNote::Both) {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!(
            "-- End of statement · bind variables ({n}): {list}\n"
        ));
    }
    out
}

/// ★ 생성 옵션(DBeaver "Generated SQL" 체크박스 · 사용자 09-25 · docs/83 §3-1): 정규화 이름 · 간결 · 전체 DDL · FK 분리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenOpts {
    /// 이름을 정규화(스키마 · SQL Server는 DB까지)해서 쓴다 · 끄면 객체 이름만.
    pub qualified: bool,
    /// 빈 줄·주석 줄을 빼고 들여쓰기를 줄인다.
    pub compact: bool,
    /// 전체 DDL(사용자 09-25) = 기본(테이블·제약·인덱스)에 **설명**(SQL Server 확장 속성 · Oracle/PG `COMMENT ON`)과 Oracle 저장 절
    /// (SEGMENT/STORAGE/TABLESPACE)까지. 끄면 기본만.
    pub full_ddl: bool,
    /// 외래 키를 `ALTER TABLE … ADD CONSTRAINT`로 따로(끄면 CREATE TABLE 안에 인라인).
    pub separate_fk: bool,
    /// 바인드 변수 목록 주석(머리/꼬리 · 설정 `gen.bind_note` · 09-28).
    pub bind_note: BindNote,
    /// 별칭 방식(`intel.alias_style` · true = A, B, C · false = 약어) — SELECT·MERGE의 테이블 별칭(사용자 10-15 · nsql-core `alias`).
    pub alias_letters: bool,
    /// 별칭 대문자(`intel.alias_upper` · 기본 켬).
    pub alias_upper: bool,
    /// 생성 문장을 기본 포맷터로 정리해 보여준다(`gen.format` · GUI 미리보기만 · 문장류만).
    pub format: bool,
}

impl Default for GenOpts {
    fn default() -> Self {
        GenOpts {
            qualified: true,
            compact: false,
            full_ddl: false,
            separate_fk: true,
            bind_note: BindNote::Both,
            alias_letters: false,
            alias_upper: true,
            format: true,
        }
    }
}

impl GenOpts {
    /// CLI 토큰(`qualified=0` · `compact=1` · `full=1` · `fk=0` · `alias=letters|abbr` · `upper=0` · `format=0`)을 기본값 위에 얹는다.
    #[must_use]
    pub fn with_tokens(mut self, tokens: &[String]) -> Self {
        for t in tokens {
            let Some((k, v)) = t.split_once('=') else {
                continue;
            };
            let on = matches!(v.trim(), "1" | "on" | "true" | "yes");
            match k.trim() {
                "qualified" | "q" => self.qualified = on,
                "compact" | "c" => self.compact = on,
                "full" | "full_ddl" | "f" => self.full_ddl = on,
                "fk" | "separate_fk" => self.separate_fk = on,
                "note" | "bind_note" => self.bind_note = BindNote::parse(v),
                "alias" => self.alias_letters = matches!(v.trim(), "letters" | "abc"),
                "upper" | "alias_upper" => self.alias_upper = on,
                "format" => self.format = on,
                _ => {}
            }
        }
        self
    }
}

/// 무엇을 만들 것인가 — 주인 객체 + 종류 + (하위 항목이면) 그 폴더·이름 + 옵션.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenSpec {
    pub owner: ObjectInfo,
    pub what: GenWhat,
    /// 하위 항목(제약·인덱스·트리거)의 DDL이면 `(폴더, 이름)` · Oracle 패키지 멤버(Procedures/Functions)의 CALL이면 `(폴더, 멤버 이름)`(10-10).
    pub sub: Option<(SubKind, String)>,
    /// 하위 항목의 흐린 글(탐색기 `SubItem.detail`) — 패키지 멤버의 오버로드 번호 `#n`을 실어 그 오버로드의 인자로 CALL을 만든다
    /// (`tree::member_overload` · 10-10). 그 밖은 빈 글.
    pub sub_extra: String,
    pub opts: GenOpts,
}

/// 생성 중 이름 조립 문맥(스레드 지역 · `generate`가 넣는다): 옵션 + SQL Server DB 이름(정규화 3부 이름).
#[derive(Clone, Debug, Default)]
struct Cx {
    opts: GenOpts,
    db: Option<String>,
}

thread_local! {
    static CX: std::cell::RefCell<Cx> = std::cell::RefCell::new(Cx { opts: GenOpts::default(), db: None });
}

fn cx() -> Cx {
    CX.with(|c| c.borrow().clone())
}

/// 테이블 별칭(설정 `GenOpts.alias_letters`/`alias_upper` · nsql-core `alias` 부품 = 인텔리센스 완성과 같은 규칙 · 10-15).
fn alias_of(name: &str, taken: &[&str]) -> String {
    let o = cx().opts;
    nsql_core::alias::make(name, taken, o.alias_letters, o.alias_upper)
}

impl GenSpec {
    /// 미리보기 제목·파일 이름의 밑감(`OBJ_select` · `OBJ_PK_ddl`).
    #[must_use]
    pub fn title(&self) -> String {
        match &self.sub {
            Some((_, n)) => format!("{}.{}_{}", self.owner.name, n, self.what.code()),
            None => format!("{}_{}", self.owner.name, self.what.code()),
        }
    }
}

/// 메뉴에 낼 항목(83 §3 표) — 하위 항목은 DDL만(제약·인덱스·트리거) · 관계 = SELECT(+테이블은 DML 넷 + MERGE) + DDL ·
/// 루틴·패키지 = CALL + DDL · 시퀀스 = SELECT(NEXTVAL) + DDL · 그 밖 = DDL.
#[must_use]
pub fn gen_whats(dialect: Dialect, kind: ObjectKind, sub: Option<SubKind>) -> Vec<GenWhat> {
    use GenWhat::*;
    if let Some(sk) = sub {
        return match sk {
            // ★ Oracle 패키지 안의 프로시저·함수(사용자 10-10): CALL만 — 멤버 단독 DDL은 없다(스펙·본문은 패키지 단위).
            SubKind::Procedures | SubKind::Functions
                if dialect == Dialect::Oracle && kind == ObjectKind::Package =>
            {
                vec![Call]
            }
            SubKind::Constraints
            | SubKind::UniqueKeys
            | SubKind::CheckConstraints
            | SubKind::ForeignKeys
            | SubKind::Indexes
            | SubKind::Triggers => vec![Ddl],
            _ => Vec::new(),
        };
    }
    if kind == ObjectKind::Table {
        let mut v = vec![Select, Insert, Update, Delete];
        if !matches!(
            dialect,
            Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access
        ) {
            v.push(Merge);
        }
        v.push(Ddl);
        return v;
    }
    if kind.is_relation() {
        return vec![Select, Ddl];
    }
    if kind.is_routine() || kind == ObjectKind::Package {
        return vec![Call, Ddl];
    }
    if kind == ObjectKind::Sequence {
        return vec![Select, Ddl];
    }
    vec![Ddl]
}

/// 바인드 이름(`:이름`) — 식별자에서 글자·숫자·`_`만.
fn bind(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(":{clean}")
}

/// 키 컬럼(PK → UNIQUE → 없음).
fn key_cols(keys: &[KeyDef]) -> Vec<String> {
    keys.iter()
        .find(|k| k.kind == 'P')
        .or_else(|| keys.iter().find(|k| k.kind == 'U'))
        .map(|k| k.cols.clone())
        .unwrap_or_default()
}

fn is_key(name: &str, keys: &[String]) -> bool {
    keys.iter().any(|k| k.eq_ignore_ascii_case(name))
}

/// 문장 하나를 만든다(메타 세션 · 읽기 전용 사전 질의만).
pub fn generate(s: &mut dyn Session, spec: &GenSpec) -> Result<String, DbError> {
    let d = s.dialect();
    let o = &spec.owner;
    // 이름 조립 문맥: SQL Server 정규화 = DB.스키마.객체(DB 이름은 세션에서).
    let db = if d == Dialect::Mssql {
        query(s, "SELECT DB_NAME()")
            .ok()
            .and_then(|rs| rs.rows.first().map(|r| col(r, 0)))
            .filter(|n| !n.is_empty())
    } else {
        None
    };
    CX.with(|c| {
        *c.borrow_mut() = Cx {
            opts: spec.opts,
            db,
        };
    });
    let out = if let Some((sk, name)) = &spec.sub {
        if matches!(sk, SubKind::Procedures | SubKind::Functions) {
            member_call(s, d, o, *sk, name, &spec.sub_extra)
        } else {
            sub_ddl(s, d, o, *sk, name)
        }
    } else {
        match spec.what {
            GenWhat::Select => select_sql(s, d, o),
            GenWhat::Insert | GenWhat::Update | GenWhat::Delete | GenWhat::Merge => {
                dml_sql(s, d, o, spec.what)
            }
            GenWhat::Call => call_sql(s, d, o),
            GenWhat::Ddl => object_ddl(s, d, o),
        }
    };
    let out = out?;
    let out = if spec.opts.compact {
        compact_sql(&out)
    } else {
        out
    };
    // 바인드 목록 주석은 간결화 **뒤**에(간결화가 주석 줄을 지운다).
    Ok(with_bind_note(&out, spec.opts.bind_note))
}

/// 간결한 SQL(옵션 `compact`): 빈 줄·주석 줄을 빼고 들여쓰기는 탭 하나로.
fn compact_sql(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if t.is_empty() || t.starts_with("--") {
            continue;
        }
        if line.len() != t.len() {
            out.push('\t');
        }
        out.push_str(t.trim_end());
        out.push('\n');
    }
    out
}

/// 출력용 객체 이름(옵션 반영): 정규화 = [DB.]스키마.이름 · 아니면 이름만.
fn q(d: Dialect, o: &ObjectInfo) -> String {
    qout(d, &o.schema, &o.name)
}

fn qout(d: Dialect, schema: &str, name: &str) -> String {
    let c = cx();
    if !c.opts.qualified || schema.is_empty() {
        return ident(d, name);
    }
    match (&c.db, d) {
        (Some(db), Dialect::Mssql) => {
            format!("{}.{}.{}", ident(d, db), ident(d, schema), ident(d, name))
        }
        _ => qual(d, schema, name),
    }
}

/// 사전 조회용 정규 이름(늘 스키마.이름 · 옵션 무관).
fn qfull(d: Dialect, o: &ObjectInfo) -> String {
    qual(d, &o.schema, &o.name)
}

/// 헤더 주석(DBeaver 모양 · 사용자 09-25 샘플): `-- DB.스키마.테이블 definition` + 빈 줄.
fn header(d: Dialect, o: &ObjectInfo) -> String {
    let c = cx();
    let full = match (&c.db, d) {
        (Some(db), Dialect::Mssql) => format!("{db}.{}.{}", o.schema, o.name),
        _ if o.schema.is_empty() => o.name.clone(),
        _ => format!("{}.{}", o.schema, o.name),
    };
    format!("-- {full} definition\n\n")
}

/// 결과를 쓰지 않는 문장(PL/SQL 블록 등) — 실패는 무시(선택 사항).
pub(crate) fn exec_ignore(s: &mut dyn Session, sql: &str) {
    let _ = query(s, sql);
}

/// `('Y')` · `(getdate())`처럼 통째로 감싼 괄호 한 겹을 벗긴다(SQL Server 기본값 표기).
fn strip_parens(v: &str) -> String {
    let t = v.trim();
    if t.starts_with('(') && t.ends_with(')') {
        let inner = &t[1..t.len() - 1];
        let mut depth = 0i32;
        let balanced = inner.chars().all(|ch| {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth >= 0
        }) && depth == 0;
        if balanced {
            return inner.to_string();
        }
    }
    t.to_string()
}

fn sql_str(v: &str) -> String {
    v.replace('\'', "''")
}

/// 식별자 — **단순 이름**(글자·숫자·`_`·`$`·`#` · 방언 기본 대소문자 = Oracle 대문자 · PG 소문자)은 인용하지 않고, 그 밖은 방언 인용
/// (읽기 좋은 문장 · 우리 엔진의 `EXEC` 해석도 맨 이름이 편하다).
fn ident(d: Dialect, name: &str) -> String {
    let simple = !name.is_empty()
        && name.chars().enumerate().all(|(i, c)| {
            c == '_'
                || c.is_ascii_alphabetic()
                || (i > 0 && (c.is_ascii_digit() || c == '$' || c == '#'))
        });
    let case_ok = match d {
        Dialect::Oracle => name.chars().all(|c| !c.is_ascii_lowercase()),
        Dialect::Postgres => name.chars().all(|c| !c.is_ascii_uppercase()),
        _ => true,
    };
    if simple && case_ok {
        name.to_string()
    } else {
        quote_ident(d, name)
    }
}

fn qual(d: Dialect, schema: &str, name: &str) -> String {
    if schema.is_empty() {
        ident(d, name)
    } else {
        format!("{}.{}", ident(d, schema), ident(d, name))
    }
}

fn select_sql(s: &mut dyn Session, d: Dialect, o: &ObjectInfo) -> Result<String, DbError> {
    if o.kind == ObjectKind::Sequence {
        let qn = q(d, o);
        return Ok(match d {
            Dialect::Oracle => format!("SELECT {qn}.NEXTVAL FROM DUAL;\n"),
            Dialect::Mssql => format!("SELECT NEXT VALUE FOR {qn};\n"),
            Dialect::Postgres => format!("SELECT nextval('{}');\n", q(d, o).replace('\'', "''")),
            // MariaDB: `seq.NEXTVAL`은 Oracle 모드에서만 된다.
            Dialect::Mysql => format!("SELECT NEXTVAL({qn});\n"),
            _ => format!("SELECT {qn}.NEXTVAL;\n"),
        });
    }
    let cols = columns(s, &o.schema, &o.name)?;
    let keys = if o.kind == ObjectKind::Table {
        key_cols(&table_detail(s, &o.schema, &o.name)?.keys)
    } else {
        Vec::new()
    };
    // ★ 테이블 별칭 = 설정(`intel.alias_style` · `intel.alias_upper`)대로(사용자 10-15 · 종전 고정 `t`).
    let a = alias_of(&o.name, &[]);
    let mut out = String::from("SELECT\n");
    let n = cols.len();
    for (i, c) in cols.iter().enumerate() {
        out.push_str(&format!("    {a}."));
        out.push_str(&ident(d, &c.name));
        if i + 1 < n {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str(&format!("FROM {} {a}\n", q(d, o)));
    for (i, k) in keys.iter().enumerate() {
        out.push_str(if i == 0 { "WHERE " } else { "  AND " });
        out.push_str(&format!("{a}.{} = {}\n", ident(d, k), bind(k)));
    }
    let trimmed = out.trim_end().to_string();
    Ok(format!("{trimmed};\n"))
}

fn dml_sql(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
    what: GenWhat,
) -> Result<String, DbError> {
    let cols = columns(s, &o.schema, &o.name)?;
    if cols.is_empty() {
        return Err(DbError {
            code: None,
            message: format!("{}.{}: no columns", o.schema, o.name),
            position: None,
        });
    }
    let keys = key_cols(&table_detail(s, &o.schema, &o.name)?.keys);
    let qn = q(d, o);
    let names: Vec<String> = cols.iter().map(|c| ident(d, &c.name)).collect();
    let binds: Vec<String> = cols.iter().map(|c| bind(&c.name)).collect();
    let non_key: Vec<usize> = (0..cols.len())
        .filter(|&i| !is_key(&cols[i].name, &keys))
        .collect();
    let key_idx: Vec<usize> = (0..cols.len())
        .filter(|&i| is_key(&cols[i].name, &keys))
        .collect();
    let no_key_note = "-- no primary/unique key: WHERE 1 = 0 keeps this from touching every row - set your own condition\n";
    let where_keys = |indent: &str| -> String {
        if key_idx.is_empty() {
            return format!("{indent}WHERE 1 = 0\n");
        }
        let mut w = String::new();
        for (j, &i) in key_idx.iter().enumerate() {
            w.push_str(indent);
            w.push_str(if j == 0 { "WHERE " } else { "  AND " });
            w.push_str(&format!("{} = {}\n", names[i], binds[i]));
        }
        w
    };
    let out = match what {
        GenWhat::Insert => {
            let mut out = format!("INSERT INTO {qn} (\n");
            out.push_str(&list(&names, "    "));
            out.push_str(") VALUES (\n");
            out.push_str(&list(&binds, "    "));
            out.push_str(");\n");
            out
        }
        GenWhat::Update => {
            let mut out = String::new();
            if key_idx.is_empty() {
                out.push_str(no_key_note);
            }
            out.push_str(&format!("UPDATE {qn}\n"));
            let set_idx: &[usize] = if non_key.is_empty() {
                &key_idx
            } else {
                &non_key
            };
            for (j, &i) in set_idx.iter().enumerate() {
                out.push_str(if j == 0 { "   SET " } else { "       " });
                out.push_str(&format!("{} = {}", names[i], binds[i]));
                out.push_str(if j + 1 < set_idx.len() { ",\n" } else { "\n" });
            }
            out.push_str(&where_keys(" "));
            format!("{};\n", out.trim_end())
        }
        GenWhat::Delete => {
            let mut out = String::new();
            if key_idx.is_empty() {
                out.push_str(no_key_note);
            }
            out.push_str(&format!("DELETE FROM {qn}\n"));
            out.push_str(&where_keys(" "));
            format!("{};\n", out.trim_end())
        }
        GenWhat::Merge => {
            let ta = alias_of(&o.name, &[]);
            let sa = alias_of("src", &[&ta]);
            // ★ T-327 ⑦ #26(11-06): MySQL 8.0.19+(MariaDB 제외)는 `VALUES(c)`가 폐기 예고 → 행 별칭 꼴. 판은 한 번 묻는다.
            let row_alias = d == Dialect::Mysql
                && crate::server_info(s)
                    .map(|i| mysql_row_alias(&i.version))
                    .unwrap_or(false);
            merge_sql(
                d,
                &qn,
                &names,
                &binds,
                &key_idx,
                &non_key,
                (&ta, &sa),
                row_alias,
            )
        }
        _ => unreachable!("dml_sql only handles DML"),
    };
    Ok(out)
}

fn list(items: &[String], indent: &str) -> String {
    let mut out = String::new();
    let n = items.len();
    for (i, it) in items.iter().enumerate() {
        out.push_str(indent);
        out.push_str(it);
        if i + 1 < n {
            out.push(',');
        }
        out.push('\n');
    }
    out
}

/// MySQL(MariaDB 아님) 8.0.19 이상이면 `INSERT … AS new ON DUPLICATE KEY UPDATE c = new.c`(순수 · T-327 ⑦).
/// MariaDB는 행 별칭이 없고 `VALUES(c)`만 받는다 · 판을 모르면 거짓(종전 꼴).
pub(crate) fn mysql_row_alias(version: &str) -> bool {
    let v = version.trim();
    if v.to_ascii_lowercase().contains("mariadb") {
        return false;
    }
    let mut nums = v
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let (a, b, c) = (
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
        nums.next().unwrap_or(0),
    );
    (a, b, c) >= (8, 0, 19)
}

#[allow(clippy::too_many_arguments)]
fn merge_sql(
    d: Dialect,
    qn: &str,
    names: &[String],
    binds: &[String],
    key_idx: &[usize],
    non_key: &[usize],
    aliases: (&str, &str),
    mysql_row_alias: bool,
) -> String {
    if key_idx.is_empty() {
        let mut out = String::from("-- MERGE needs a primary/unique key and this table has none - INSERT is generated instead\n");
        out.push_str(&format!("INSERT INTO {qn} (\n"));
        out.push_str(&list(names, "    "));
        out.push_str(") VALUES (\n");
        out.push_str(&list(binds, "    "));
        out.push_str(");\n");
        return out;
    }
    let (ta, sa) = aliases;
    let set_idx: &[usize] = if non_key.is_empty() { key_idx } else { non_key };
    match d {
        Dialect::Sqlite | Dialect::Mysql => {
            let mut out = format!("INSERT INTO {qn} (\n");
            out.push_str(&list(names, "    "));
            out.push_str(") VALUES (\n");
            out.push_str(&list(binds, "    "));
            out.push(')');
            if d == Dialect::Sqlite {
                let ks: Vec<String> = key_idx.iter().map(|&i| names[i].clone()).collect();
                out.push_str(&format!(
                    "\nON CONFLICT ({}) DO UPDATE SET\n",
                    ks.join(", ")
                ));
                let sets: Vec<String> = set_idx
                    .iter()
                    .map(|&i| format!("{} = excluded.{}", names[i], names[i]))
                    .collect();
                out.push_str(&list(&sets, "    "));
            } else if mysql_row_alias {
                // MySQL 8.0.19+ 행 별칭(`VALUES(c)` 폐기 예고 · T-327 ⑦).
                out.push_str(&format!(" AS {sa}\nON DUPLICATE KEY UPDATE\n"));
                let sets: Vec<String> = set_idx
                    .iter()
                    .map(|&i| format!("{} = {sa}.{}", names[i], names[i]))
                    .collect();
                out.push_str(&list(&sets, "    "));
            } else {
                out.push_str("\nON DUPLICATE KEY UPDATE\n");
                let sets: Vec<String> = set_idx
                    .iter()
                    .map(|&i| format!("{} = VALUES({})", names[i], names[i]))
                    .collect();
                out.push_str(&list(&sets, "    "));
            }
            format!("{};\n", out.trim_end())
        }
        _ => {
            let alias_as = if d == Dialect::Postgres { " AS" } else { "" };
            let mut out = format!("MERGE INTO {qn}{alias_as} {ta}\nUSING (\n    SELECT\n");
            let src: Vec<String> = (0..names.len())
                .map(|i| format!("{} AS {}", binds[i], names[i]))
                .collect();
            out.push_str(&list(&src, "        "));
            if d == Dialect::Oracle {
                out.push_str("    FROM DUAL\n");
            }
            out.push_str(&format!("){alias_as} {sa}\n"));
            let on: Vec<String> = key_idx
                .iter()
                .map(|&i| format!("{ta}.{} = {sa}.{}", names[i], names[i]))
                .collect();
            if d == Dialect::Postgres {
                out.push_str(&format!("ON {}\n", on.join(" AND ")));
            } else {
                out.push_str(&format!("ON ({})\n", on.join(" AND ")));
            }
            out.push_str("WHEN MATCHED THEN UPDATE SET\n");
            let sets: Vec<String> = set_idx
                .iter()
                .map(|&i| {
                    if d == Dialect::Postgres {
                        format!("{} = {sa}.{}", names[i], names[i])
                    } else {
                        format!("{ta}.{} = {sa}.{}", names[i], names[i])
                    }
                })
                .collect();
            out.push_str(&list(&sets, "    "));
            out.push_str("WHEN NOT MATCHED THEN INSERT (\n");
            out.push_str(&list(names, "    "));
            out.push_str(") VALUES (\n");
            let vals: Vec<String> = names.iter().map(|n| format!("{sa}.{n}")).collect();
            out.push_str(&list(&vals, "    "));
            out.push(')');
            format!("{out};\n")
        }
    }
}

/// Oracle SQL*Plus `VARIABLE` 타입(OUT 인자 받기).
fn oracle_var_type(data_type: &str) -> &'static str {
    let up = data_type.to_ascii_uppercase();
    if up.contains("CURSOR") {
        "REFCURSOR"
    } else if up.contains("NUMBER")
        || up.contains("INTEGER")
        || up.contains("FLOAT")
        || up.contains("BINARY")
    {
        "NUMBER"
    } else if up.contains("CLOB") {
        "CLOB"
    } else {
        "VARCHAR2(4000)"
    }
}

/// 루틴 하나의 CALL 문(인자 = `routine_args` · 오버로드 = `overload`가 있으면 그것 · 없으면 첫 것).
fn call_one(
    s: &mut dyn Session,
    d: Dialect,
    call_name: &str,
    display: &str,
    is_function: bool,
    extra: &str,
    overload: Option<&str>,
) -> Result<String, DbError> {
    let all = routine_args(s, call_name)?;
    let want_ov = match overload {
        Some(ov) => ov.to_string(),
        None => all
            .iter()
            .map(|a| a.overload.clone())
            .min()
            .unwrap_or_default(),
    };
    let args: Vec<_> = all.into_iter().filter(|a| a.overload == want_ov).collect();
    let ret = args
        .iter()
        .find(|a| a.position == 0 || a.name.is_empty())
        .cloned();
    let params: Vec<_> = args
        .iter()
        .filter(|a| a.position != 0 && !a.name.is_empty())
        .cloned()
        .collect();
    let mut out = String::new();
    for p in &params {
        out.push_str(&format!(
            "-- {:<6} {:<30} {}\n",
            p.in_out.replace("IN/OUT", "IN OUT"),
            p.name.trim_start_matches('@'),
            p.data_type
        ));
    }
    if let Some(r) = &ret {
        if is_function {
            out.push_str(&format!("-- {:<6} {:<30} {}\n", "RETURN", "", r.data_type));
        }
    }
    match d {
        Dialect::Oracle => {
            for p in params.iter().filter(|p| p.in_out.contains("OUT")) {
                out.push_str(&format!(
                    "VARIABLE {} {}\n",
                    p.name.to_ascii_lowercase(),
                    oracle_var_type(&p.data_type)
                ));
            }
            let named: Vec<String> = params
                .iter()
                .map(|p| format!("{} => {}", p.name, bind(&p.name.to_ascii_lowercase())))
                .collect();
            if is_function {
                let ret_ty = ret.as_ref().map(|r| r.data_type.as_str()).unwrap_or("");
                if ret_ty.to_ascii_uppercase().contains("CURSOR") {
                    out.push_str("VARIABLE rc REFCURSOR\n");
                    out.push_str(&format!("EXEC :rc := {display}({})\n", named.join(", ")));
                } else {
                    out.push_str(&format!(
                        "SELECT {display}({}) FROM DUAL;\n",
                        named.join(", ")
                    ));
                }
            } else {
                out.push_str(&format!("EXEC {display}({})\n", named.join(", ")));
            }
            for p in params.iter().filter(|p| p.in_out.contains("OUT")) {
                out.push_str(&format!("PRINT {}\n", p.name.to_ascii_lowercase()));
            }
        }
        Dialect::Mssql => {
            let parts: Vec<String> = params
                .iter()
                .map(|p| {
                    let bare = p.name.trim_start_matches('@');
                    let mut t = format!("@{bare} = {}", bind(bare));
                    if p.in_out.contains("OUT") {
                        t.push_str(" OUTPUT");
                    }
                    t
                })
                .collect();
            if is_function {
                let table_fn = matches!(extra, "TF" | "IF" | "FT");
                let inner: Vec<String> = params
                    .iter()
                    .map(|p| bind(p.name.trim_start_matches('@')))
                    .collect();
                if table_fn {
                    out.push_str(&format!("SELECT * FROM {display}({});\n", inner.join(", ")));
                } else {
                    out.push_str(&format!("SELECT {display}({});\n", inner.join(", ")));
                }
            } else if parts.is_empty() {
                out.push_str(&format!("EXEC {display};\n"));
            } else {
                out.push_str(&format!("EXEC {display}\n    {};\n", parts.join(",\n    ")));
            }
        }
        Dialect::Postgres => {
            let inner: Vec<String> = params.iter().map(|p| bind(&p.name)).collect();
            if is_function {
                out.push_str(&format!("SELECT * FROM {display}({});\n", inner.join(", ")));
            } else {
                out.push_str(&format!("CALL {display}({});\n", inner.join(", ")));
            }
        }
        _ => {
            if params.is_empty() {
                out.push_str("-- argument list unknown for this DBMS - fill in the values\n");
            }
            let inner: Vec<String> = params.iter().map(|p| bind(&p.name)).collect();
            if is_function {
                out.push_str(&format!("SELECT {display}({});\n", inner.join(", ")));
            } else {
                out.push_str(&format!("CALL {display}({});\n", inner.join(", ")));
            }
        }
    }
    Ok(out)
}

/// ★ Oracle 패키지 멤버 하나의 CALL(사용자 10-10 "패키지 안 프로시저 우클릭에도 Call 스크립트") — 이름 = `SCHEMA.PKG.MEMBER` ·
/// 오버로드 = 탐색기 흐린 글의 `#n`(`sub_extra`)로 그 오버로드의 인자만.
fn member_call(
    s: &mut dyn Session,
    d: Dialect,
    pkg: &ObjectInfo,
    sk: SubKind,
    name: &str,
    extra: &str,
) -> Result<String, DbError> {
    let display = q(d, pkg);
    let ov = crate::tree::member_overload(extra);
    call_one(
        s,
        d,
        &format!("{}.{}.{}", pkg.schema, pkg.name, name),
        &format!("{display}.{}", ident(d, name)),
        sk == SubKind::Functions,
        "",
        ov,
    )
}

fn call_sql(s: &mut dyn Session, d: Dialect, o: &ObjectInfo) -> Result<String, DbError> {
    let display = q(d, o);
    let call_name = format!("{}.{}", o.schema, o.name);
    if o.kind == ObjectKind::Package {
        // 패키지 = 멤버마다 한 블록(프로시저 · 함수) — 이름 = SCHEMA.PKG.MEMBER.
        let members = package_members(s, &o.schema, &o.name)?;
        if members.is_empty() {
            return Ok(format!("-- {display}: no public members\n"));
        }
        let mut out = String::new();
        for m in members {
            let is_fn = !m.data_type.eq_ignore_ascii_case("PROCEDURE");
            // 오버로드 멤버는 **각 오버로드마다** 한 블록(10-10 · 종전 = 첫 오버로드만 두 번).
            let ov_note = if m.overload.is_empty() {
                String::new()
            } else {
                format!(" #{}", m.overload)
            };
            out.push_str(&format!("-- ── {}.{}{ov_note}\n", display, m.name));
            let block = call_one(
                s,
                d,
                &format!("{call_name}.{}", m.name),
                &format!("{display}.{}", ident(d, &m.name)),
                is_fn,
                "",
                (!m.overload.is_empty()).then_some(m.overload.as_str()),
            )?;
            out.push_str(&block);
            out.push('\n');
        }
        return Ok(out.trim_end().to_string() + "\n");
    }
    let is_fn = matches!(o.kind, ObjectKind::Function | ObjectKind::Aggregate);
    let call = if d == Dialect::Postgres && !o.extra.is_empty() {
        format!("{call_name}({})", o.extra.trim_start_matches("SETOF "))
    } else {
        call_name
    };
    call_one(s, d, &call, &display, is_fn, &o.extra, None)
}

/// Oracle `DBMS_METADATA` 객체 타입.
fn oracle_meta_type(kind: ObjectKind) -> Option<&'static str> {
    Some(match kind {
        ObjectKind::Table | ObjectKind::ExternalTable => "TABLE",
        ObjectKind::View => "VIEW",
        ObjectKind::MaterializedView => "MATERIALIZED_VIEW",
        ObjectKind::Procedure => "PROCEDURE",
        ObjectKind::Function => "FUNCTION",
        ObjectKind::Package => "PACKAGE",
        ObjectKind::PackageBody => "PACKAGE_BODY",
        ObjectKind::Sequence => "SEQUENCE",
        ObjectKind::Trigger | ObjectKind::SchemaTrigger => "TRIGGER",
        ObjectKind::Index => "INDEX",
        ObjectKind::Synonym => "SYNONYM",
        ObjectKind::Type => "TYPE",
        ObjectKind::Queue => "AQ_QUEUE",
        ObjectKind::DbLink => "DB_LINK",
        ObjectKind::JavaClass => "JAVA_CLASS",
        ObjectKind::Job | ObjectKind::SchedulerJob | ObjectKind::SchedulerProgram => "PROCOBJ",
        _ => return None,
    })
}

/// PL/SQL 단위 DDL(패키지 스펙+본문이 이어 붙어 올 수 있다)을 **블록마다 `/`** 로 끝내고 블록 사이에 빈 줄을 둔다(SQL*Plus 형식 ·
/// 사용자 09-26). 이미 `/`로 끝난 블록은 그대로 · 마지막은 `\n`으로 끝난다.
pub fn plsql_terminate(body: &str) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for line in body.lines() {
        let up = line.trim_start().to_ascii_uppercase();
        let starts = up.starts_with("CREATE OR REPLACE ") || up.starts_with("CREATE ");
        if starts && !cur.trim().is_empty() {
            blocks.push(std::mem::take(&mut cur));
        }
        cur.push_str(line);
        cur.push('\n');
    }
    if !cur.trim().is_empty() {
        blocks.push(cur);
    }
    let joined: Vec<String> = blocks
        .into_iter()
        .map(|b| {
            let t = b.trim_end();
            if t.ends_with('/') {
                t.to_string()
            } else {
                format!("{t}\n/")
            }
        })
        .collect();
    let mut out = joined.join("\n\n");
    out.push('\n');
    out
}

fn oracle_get_ddl(
    s: &mut dyn Session,
    ty: &str,
    name: &str,
    owner: &str,
) -> Result<String, DbError> {
    let sql = format!(
        "SELECT DBMS_METADATA.GET_DDL({}, {}, {}) FROM dual",
        lit(ty),
        lit(name),
        lit(owner)
    );
    let rs = query(s, &sql)?;
    let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
    let body = body.trim();
    if body.is_empty() {
        return Err(DbError {
            code: None,
            message: format!("{owner}.{name}: DDL not found ({ty})"),
            position: None,
        });
    }
    // ★ PL/SQL 단위(패키지 스펙+본문 · 프로시저 · 함수 · 트리거 · 타입)는 SQL*Plus처럼 **블록마다 `/`** 로 끝내고 블록 사이에 빈 줄을 둔다
    //   (사용자 09-26 "그대로 실행하면 선언·본문이 반영되나 · 빈 줄로 구분") — 분할기가 `/`를 문장 끝으로 보므로 붙여 넣어 실행하면 둘 다 컴파일된다.
    let plsql = matches!(
        ty,
        "PACKAGE"
            | "PACKAGE_SPEC"
            | "PACKAGE_BODY"
            | "PROCEDURE"
            | "FUNCTION"
            | "TRIGGER"
            | "TYPE"
            | "TYPE_BODY"
    );
    if plsql {
        return Ok(plsql_terminate(body));
    }
    let mut out = body.to_string();
    if !out.ends_with(';') && !out.ends_with('/') {
        out.push(';');
    }
    out.push('\n');
    Ok(out)
}

fn object_ddl(s: &mut dyn Session, d: Dialect, o: &ObjectInfo) -> Result<String, DbError> {
    // MariaDB 시퀀스 = 서버 정의 그대로(`SHOW CREATE SEQUENCE` · T-525 · 12-08).
    if d == Dialect::Mysql && o.kind == ObjectKind::Sequence {
        let sql = format!(
            "SHOW CREATE SEQUENCE {}",
            crate::qualified(d, &o.schema, &o.name)
        );
        let rs = query(s, &sql)?;
        let body = rs.rows.first().map(|r| col(r, 1)).unwrap_or_default();
        return mariadb_qualify_sequence(&body, &crate::qualified(d, &o.schema, &o.name))
            .ok_or_else(|| no_ddl(o));
    }
    match d {
        Dialect::Oracle => match oracle_meta_type(o.kind) {
            Some("TABLE") => oracle_table_ddl(s, o),
            Some(ty) => oracle_get_ddl(s, ty, &o.name, &o.schema),
            None => source(s, &o.schema, o.kind, &o.name),
        },
        Dialect::Postgres => match o.kind {
            ObjectKind::Table | ObjectKind::ForeignTable => pg_table_ddl(s, o),
            ObjectKind::Index => {
                let sql = format!("SELECT pg_get_indexdef({}::regclass)", lit(&qfull(d, o)));
                let rs = query(s, &sql)?;
                Ok(format!(
                    "{};\n",
                    rs.rows.first().map(|r| col(r, 0)).unwrap_or_default()
                ))
            }
            ObjectKind::Sequence => {
                let sql = format!(
                    "SELECT 'CREATE SEQUENCE ' || quote_ident(schemaname) || '.' || quote_ident(sequencename) || E'\\n    AS ' || data_type || E'\\n    START WITH ' || start_value || E'\\n    INCREMENT BY ' || increment_by || E'\\n    MINVALUE ' || min_value || E'\\n    MAXVALUE ' || max_value || E'\\n    CACHE ' || cache_size || CASE WHEN cycle THEN E'\\n    CYCLE' ELSE '' END || ';' FROM pg_sequences WHERE schemaname = {} AND sequencename = {}",
                    lit(&o.schema),
                    lit(&o.name)
                );
                let rs = query(s, &sql)?;
                Ok(format!(
                    "{}\n",
                    rs.rows.first().map(|r| col(r, 0)).unwrap_or_default()
                ))
            }
            ObjectKind::Type => {
                let attrs = attributes(s, d, &o.schema, &o.name)?;
                if attrs.is_empty() {
                    let sql = format!(
                        "SELECT string_agg(quote_literal(e.enumlabel), ', ' ORDER BY e.enumsortorder) FROM pg_enum e JOIN pg_type t ON t.oid = e.enumtypid JOIN pg_namespace n ON n.oid = t.typnamespace WHERE n.nspname = {} AND t.typname = {}",
                        lit(&o.schema),
                        lit(&o.name)
                    );
                    let rs = query(s, &sql)?;
                    let labels = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                    if labels.is_empty() {
                        return Err(no_ddl(o));
                    }
                    return Ok(format!("CREATE TYPE {} AS ENUM ({labels});\n", q(d, o)));
                }
                let mut out = format!("CREATE TYPE {} AS (\n", q(d, o));
                let items: Vec<String> = attrs
                    .iter()
                    .map(|a| format!("{} {}", ident(d, &a.name), a.detail))
                    .collect();
                out.push_str(&list(&items, "    "));
                out.push_str(");\n");
                Ok(out)
            }
            ObjectKind::Extension => Ok(format!(
                "CREATE EXTENSION IF NOT EXISTS {};\n",
                ident(d, &o.name)
            )),
            _ => source(s, &o.schema, o.kind, &o.name),
        },
        Dialect::Mssql => match o.kind {
            ObjectKind::Table | ObjectKind::ExternalTable => mssql_table_ddl(s, o),
            ObjectKind::Index => {
                // 부가 = "테이블 · UNIQUE · PK" — 테이블 이름은 첫 조각.
                let table = super::tree::index_table_of(&o.extra).to_string();
                if table.is_empty() {
                    return Err(no_ddl(o));
                }
                mssql_index_ddl(s, &o.schema, &table, &o.name)
            }
            ObjectKind::Sequence => {
                let sql = format!(
                    "SELECT 'CREATE SEQUENCE ' + QUOTENAME(s.name) + '.' + QUOTENAME(q.name) + ' AS ' + t.name + CHAR(10) + '    START WITH ' + CONVERT(varchar(40), q.start_value) + CHAR(10) + '    INCREMENT BY ' + CONVERT(varchar(40), q.increment) + CHAR(10) + '    MINVALUE ' + CONVERT(varchar(40), q.minimum_value) + CHAR(10) + '    MAXVALUE ' + CONVERT(varchar(40), q.maximum_value) + CASE WHEN q.is_cycling = 1 THEN CHAR(10) + '    CYCLE' ELSE '' END + CASE WHEN q.is_cached = 0 THEN CHAR(10) + '    NO CACHE' WHEN q.cache_size IS NOT NULL THEN CHAR(10) + '    CACHE ' + CONVERT(varchar(20), q.cache_size) ELSE '' END + ';' FROM sys.sequences q JOIN sys.schemas s ON s.schema_id = q.schema_id JOIN sys.types t ON t.user_type_id = q.user_type_id WHERE s.name = {} AND q.name = {}",
                    lit(&o.schema),
                    lit(&o.name)
                );
                let rs = query(s, &sql)?;
                Ok(format!(
                    "{}\n",
                    rs.rows.first().map(|r| col(r, 0)).unwrap_or_default()
                ))
            }
            _ => {
                let body = source(s, &o.schema, o.kind, &o.name)?;
                // ★ 보수적 생성(100 §5 · 12-31): 모듈에 박힌 `ANSI_NULLS` · `QUOTED_IDENTIFIER` 가 OFF 면 SET 줄로 두른다
                //   (생성 DDL · 삭제 전 백업 · 비교 — 편집기의 "소스 열기"는 본문만 그대로). 읽지 못하면 본문 그대로.
                let flags = query(
                    s,
                    &format!(
                        "SELECT CASE WHEN m.uses_ansi_nulls = 0 THEN 'N' ELSE 'Y' END, CASE WHEN m.uses_quoted_identifier = 0 THEN 'N' ELSE 'Y' END FROM sys.sql_modules m WHERE m.object_id = OBJECT_ID({})",
                        lit(&qfull(d, o))
                    ),
                )
                .ok();
                Ok(match flags.as_ref().and_then(|r| r.rows.first()) {
                    Some(row) => {
                        crate::mssql_wrap_set_options(&body, col(row, 0) != "N", col(row, 1) != "N")
                    }
                    None => body,
                })
            }
        },
        Dialect::Sqlite => {
            let sql = format!(
                "SELECT sql FROM sqlite_master WHERE name = {} AND sql IS NOT NULL",
                lit(&o.name)
            );
            let rs = query(s, &sql)?;
            let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
            if body.is_empty() {
                return Err(no_ddl(o));
            }
            let mut out = header(d, o);
            out.push_str(body.trim());
            if !out.ends_with(';') {
                out.push(';');
            }
            out.push('\n');
            if o.kind == ObjectKind::Table {
                // 인덱스·트리거도 함께(테이블 DDL 한 벌).
                let sql = format!(
                    "SELECT sql FROM sqlite_master WHERE tbl_name = {} AND type IN ('index','trigger') AND sql IS NOT NULL ORDER BY type, name",
                    lit(&o.name)
                );
                for r in query(s, &sql)?.rows {
                    out.push_str(&format!("{};\n", col(&r, 0).trim()));
                }
            }
            Ok(out)
        }
        _ if o.kind == ObjectKind::Table => table_with_keys(s, d, o),
        _ => source(s, &o.schema, o.kind, &o.name),
    }
}

fn no_ddl(o: &ObjectInfo) -> DbError {
    DbError {
        code: None,
        message: format!(
            "{}.{}: DDL not available for {:?}",
            o.schema, o.name, o.kind
        ),
        position: None,
    }
}

/// ★ SQL Server 테이블 DDL(DBeaver 모양 · 사용자 09-25 샘플): 헤더 주석 · `-- DROP TABLE` · CREATE TABLE(탭 들여쓰기 · COLLATE ·
/// DEFAULT · NULL/NOT NULL 명시 · 인라인 CONSTRAINT(PK·UNIQUE·CHECK · FK는 옵션)) · FK 분리(ALTER) · 인덱스(전체 DDL) ·
/// 확장 속성(`sp_addextendedproperty` 테이블·컬럼 설명).
/// 표 본문 마무리(MSSQL·PG 공통 · docs/93 §4): 키 제약 줄을 본문에 붙이고 닫은 뒤, FK 분리 옵션이면 표 뒤에 `ALTER TABLE … ADD`로.
#[allow(clippy::too_many_arguments)]
fn close_table_body(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
    det: &crate::TableDetail,
    separate_fk: bool,
    qn: &str,
    mut lines: Vec<String>,
    tail: &str,
    out: &mut String,
) -> Result<(), DbError> {
    let extras = extras_for(s, d, o, &det.keys);
    // 표 뒤에 낼 문장들(분리한 외래 키 · 인라인으로 못 만드는 상태의 제약 · 비활성 표시).
    let mut after: Vec<String> = Vec::new();
    for k in &det.keys {
        if let Some(line) = constraint_line(s, d, o, k, extras.as_deref())? {
            let name = ident(d, &k.name);
            let (inline_ok, add, tail) =
                key_stmts(qn, &name, &line, key_state(extras.as_deref(), k));
            if (k.kind == 'R' && separate_fk) || !inline_ok {
                after.push(add);
            } else {
                lines.push(format!("\tCONSTRAINT {name} {line}"));
            }
            after.extend(tail);
        }
    }
    out.push_str(&lines.join(",\n"));
    // 닫는 괄호 뒤의 저장 · 파티션 절(132 §3-2 — 이 절이 빠지면 그 DDL로 되살린 테이블이 다른 테이블이 된다).
    out.push_str(&format!("\n){tail};\n"));
    for st in &after {
        out.push_str(st);
    }
    Ok(())
}

/// ★ 자동 증가 컬럼의 정의 절(T-528 ⑤ · 12-01): 컬럼 이름 → `CREATE TABLE` 컬럼 줄에 끼울 절.
///   종전에는 컬럼 메타(`columns`)가 identity를 읽지 않아 생성 DDL(객체 백업 포함)에서 **조용히 빠졌다** — 그 DDL로 되살리면
///   자동 증가가 사라진다. 사전 질의가 실패하면(옛 서버 · 권한) 빈 표 = 종전 출력 그대로(생성 자체를 막지 않는다).
///   - PostgreSQL: `GENERATED ALWAYS|BY DEFAULT AS IDENTITY [(START WITH s INCREMENT BY i)]`(시작·증분이 1·1이면 괄호 없음).
///     `serial`은 서버가 `DEFAULT nextval(...)`로 돌려주므로 대상이 아니다(시퀀스는 따로 있다).
///   - SQL Server: `IDENTITY(seed,increment)`.
///
/// 시퀀스의 **현재 값**은 DDL에 없다(구조만 · 데이터와 함께 되살릴 때는 값을 다시 맞춰야 한다).
fn identity_clauses(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
) -> std::collections::HashMap<String, String> {
    let sql = match d {
        Dialect::Postgres => format!(
            "SELECT a.attname, a.attidentity::text, COALESCE(q.seqstart::text, ''), COALESCE(q.seqincrement::text, '') FROM pg_attribute a JOIN pg_class t ON t.oid = a.attrelid JOIN pg_namespace n ON n.oid = t.relnamespace LEFT JOIN pg_sequence q ON q.seqrelid = pg_get_serial_sequence(quote_ident(n.nspname) || '.' || quote_ident(t.relname), a.attname)::regclass WHERE n.nspname = {} AND t.relname = {} AND a.attnum > 0 AND NOT a.attisdropped AND a.attidentity <> ''",
            lit(&o.schema),
            lit(&o.name)
        ),
        Dialect::Mssql => format!(
            "SELECT name, '', CAST(seed_value AS varchar(40)), CAST(increment_value AS varchar(40)) FROM sys.identity_columns WHERE object_id = OBJECT_ID({})",
            lit(&qfull(d, o))
        ),
        _ => return Default::default(),
    };
    query(s, &sql)
        .map(|rs| {
            rs.rows
                .iter()
                .filter_map(|r| {
                    identity_clause(d, &col(r, 1), &col(r, 2), &col(r, 3)).map(|c| (col(r, 0), c))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 자동 증가 절 한 개(순수): `kind` = PostgreSQL `attidentity`(`a` ALWAYS · `d` BY DEFAULT) · `start`/`incr` = 사전 글 그대로
/// (비면 모름 → PostgreSQL은 괄호 없이 · SQL Server는 1).
fn identity_clause(d: Dialect, kind: &str, start: &str, incr: &str) -> Option<String> {
    // 사전 값만 숫자로 받아들인다(그 밖의 글은 DDL에 넣지 않는다).
    let num = |v: &str| {
        let t = v.trim();
        let body = t.strip_prefix('-').unwrap_or(t);
        (!body.is_empty() && body.chars().all(|c| c.is_ascii_digit())).then(|| t.to_string())
    };
    match d {
        Dialect::Postgres => {
            let mode = match kind.trim() {
                "a" => "ALWAYS",
                "d" => "BY DEFAULT",
                _ => return None,
            };
            let mut out = format!("GENERATED {mode} AS IDENTITY");
            if let (Some(st), Some(inc)) = (num(start), num(incr)) {
                if st != "1" || inc != "1" {
                    out.push_str(&format!(" (START WITH {st} INCREMENT BY {inc})"));
                }
            }
            Some(out)
        }
        Dialect::Mssql => Some(format!(
            "IDENTITY({},{})",
            num(start).unwrap_or_else(|| "1".into()),
            num(incr).unwrap_or_else(|| "1".into())
        )),
        _ => None,
    }
}

/// ★ 생성(계산) 컬럼의 식(T-528 · 12-05 실서버 재현): 컬럼 이름 → (식 글, 종류). 종전에는 생성 DDL(객체 백업 포함)이 이런 컬럼을
///   **일반 컬럼으로** 냈다(`b integer NULL`) — 그 DDL로 되살리면 값을 계산하지 않는다(100 §5 보수적 생성 원칙 위반).
///   - PostgreSQL 12+: `pg_attribute.attgenerated`(`s` STORED · `v` VIRTUAL = 18+) + `pg_get_expr`.
///   - SQL Server: `sys.computed_columns`(`definition` · `is_persisted` · `is_nullable`).
///
/// 사전 질의가 실패하면(옛 서버 · 권한) 빈 표 = 종전 출력 그대로(생성 자체를 막지 않는다).
fn computed_clauses(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
) -> std::collections::HashMap<String, (String, String)> {
    let sql = match d {
        Dialect::Postgres => format!(
            "SELECT a.attname, pg_get_expr(ad.adbin, ad.adrelid), a.attgenerated::text FROM pg_attribute a JOIN pg_class t ON t.oid = a.attrelid JOIN pg_namespace n ON n.oid = t.relnamespace JOIN pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum WHERE n.nspname = {} AND t.relname = {} AND a.attnum > 0 AND NOT a.attisdropped AND a.attgenerated <> ''",
            lit(&o.schema),
            lit(&o.name)
        ),
        Dialect::Mssql => format!(
            "SELECT name, definition, CASE WHEN is_persisted = 1 THEN CASE WHEN is_nullable = 0 THEN 'pn' ELSE 'p' END ELSE '' END FROM sys.computed_columns WHERE object_id = OBJECT_ID({})",
            lit(&qfull(d, o))
        ),
        _ => return Default::default(),
    };
    query(s, &sql)
        .map(|rs| {
            rs.rows
                .iter()
                .filter(|r| !col(r, 1).trim().is_empty())
                .map(|r| (col(r, 0), (col(r, 1), col(r, 2))))
                .collect()
        })
        .unwrap_or_default()
}

/// 생성(계산) 컬럼의 컬럼 줄 꼬리(순수 · 컬럼 이름 뒤에 붙는다): `expr` = 사전의 식 글 · `kind` = PostgreSQL `attgenerated`
/// (`s` · `v`) / SQL Server `p`(PERSISTED) · `pn`(PERSISTED NOT NULL) · 빈 글(계산만). `data_type` · `nullable`은 PostgreSQL만 쓴다
/// (SQL Server 계산 컬럼은 타입 · 기본값 · NULL 여부를 적지 않는다 — 식이 정한다).
fn computed_column_tail(
    d: Dialect,
    data_type: &str,
    nullable: bool,
    expr: &str,
    kind: &str,
) -> String {
    match d {
        Dialect::Mssql => {
            let mut t = format!("AS {}", expr.trim());
            match kind {
                "pn" => t.push_str(" PERSISTED NOT NULL"),
                "p" => t.push_str(" PERSISTED"),
                _ => {}
            }
            t
        }
        _ => format!(
            "{data_type} GENERATED ALWAYS AS ({}) {}{}",
            expr.trim(),
            if kind == "v" { "VIRTUAL" } else { "STORED" },
            if nullable { "" } else { " NOT NULL" }
        ),
    }
}

/// ★ MySQL 계열의 자동 증가 컬럼 이름(T-528 ⑤): 이 방언의 생성 DDL은 키를 `ALTER`로 따로 붙이는데, `AUTO_INCREMENT`는
///   `CREATE TABLE` 안에서 키와 함께 있어야 해 지금 구조로는 실을 수 없다 → 빠졌다는 사실을 DDL 머리에 주석으로 남긴다
///   (조용히 빠지지 않게 · 실제로 싣는 것은 MySQL 환경에서 확인하며 = T-528 ①~④와 함께).
fn mysql_auto_increment_cols(s: &mut dyn Session, o: &ObjectInfo) -> Vec<String> {
    query(
        s,
        &format!(
            "SELECT column_name FROM information_schema.columns WHERE table_schema = {} AND table_name = {} AND extra LIKE '%auto_increment%' ORDER BY ordinal_position",
            lit(&o.schema),
            lit(&o.name)
        ),
    )
    .map(|rs| rs.rows.iter().map(|r| col(r, 0)).collect())
    .unwrap_or_default()
}

/// 자동 증가가 빠졌다는 주석 줄(순수 · 빈 목록이면 빈 글).
fn auto_increment_note(cols: &[String]) -> String {
    if cols.is_empty() {
        return String::new();
    }
    format!(
        "-- NOTE: AUTO_INCREMENT is not included in this DDL (column: {}) - add it back after the key is created.\n",
        cols.join(", ")
    )
}

/// SQL Server 소수 초 자릿수(순수): `datetime2` · `time` · `datetimeoffset` 은 자릿수를 적지 않으면 7 이 된다 —
/// 7 이 아닐 때만 `형(n)` 으로 적는다(그 밖의 형 · 이미 괄호가 붙은 글 · 읽지 못한 scale 은 그대로).
fn mssql_frac_type(data_type: &str, base: &str, scale: &str) -> String {
    let frac = ["datetime2", "time", "datetimeoffset"]
        .iter()
        .any(|t| base.eq_ignore_ascii_case(t));
    match scale.trim().parse::<u8>() {
        Ok(n) if frac && n < 7 && !data_type.contains('(') => format!("{data_type}({n})"),
        _ => data_type.to_string(),
    }
}

fn mssql_table_ddl(s: &mut dyn Session, o: &ObjectInfo) -> Result<String, DbError> {
    let d = Dialect::Mssql;
    let c = cx();
    let cols = columns(s, &o.schema, &o.name)?;
    if cols.is_empty() {
        return Err(no_ddl(o));
    }
    let det = table_detail(s, &o.schema, &o.name)?;
    let coll: std::collections::HashMap<String, String> = query(
        s,
        &format!(
            "SELECT c.name, ISNULL(c.collation_name, '') FROM sys.columns c WHERE c.object_id = OBJECT_ID({})",
            lit(&qfull(d, o))
        ),
    )
    .map(|rs| rs.rows.iter().map(|r| (col(r, 0), col(r, 1))).collect())
    .unwrap_or_default();
    let idents = identity_clauses(s, d, o);
    let computed = computed_clauses(s, d, o);
    // ★ 보수적 생성(100 §5 · 12-30 실서버 왕복에서 드러남): 소수 초 자릿수(`datetime2(3)` → 적지 않으면 (7))와
    //   사용자가 이름 붙인 기본값 제약(`CONSTRAINT DF_x DEFAULT …` → 적지 않으면 난수 이름)을 잃지 않게 따로 읽는다.
    //   컬럼 → (기본 형 이름 · scale · 이름 붙인 기본값 제약). 실패하면 빈 표 = 종전 꼴.
    let extra: std::collections::HashMap<String, (String, String, String)> = query(
        s,
        &format!(
            "SELECT c.name, t.name, c.scale, CASE WHEN d.is_system_named = 0 THEN d.name ELSE '' END FROM sys.columns c JOIN sys.types t ON t.user_type_id = c.user_type_id LEFT JOIN sys.default_constraints d ON d.object_id = c.default_object_id WHERE c.object_id = OBJECT_ID({})",
            lit(&qfull(d, o))
        ),
    )
    .map(|rs| {
        rs.rows
            .iter()
            .map(|r| (col(r, 0), (col(r, 1), col(r, 2), col(r, 3))))
            .collect()
    })
    .unwrap_or_default();
    let qn = q(d, o);
    let mut out = header(d, o);
    out.push_str(&format!("-- Drop table\n\n-- DROP TABLE {qn};\n\n"));
    out.push_str(&format!("CREATE TABLE {qn} (\n"));
    let mut lines: Vec<String> = Vec::new();
    for cdef in &cols {
        // ★ 계산 컬럼(T-528): `이름 AS 식 [PERSISTED [NOT NULL]]` — 타입 · 콜레이션 · 기본값 · NULL 여부를 적지 않는다.
        if let Some((expr, kind)) = computed.get(&cdef.name) {
            lines.push(format!(
                "\t{} {}",
                ident(d, &cdef.name),
                computed_column_tail(d, &cdef.data_type, cdef.nullable, expr, kind)
            ));
            continue;
        }
        let ex = extra.get(&cdef.name);
        let ty = match ex {
            Some((base, scale, _)) => mssql_frac_type(&cdef.data_type, base, scale),
            None => cdef.data_type.clone(),
        };
        let mut l = format!("\t{} {}", ident(d, &cdef.name), ty);
        if let Some(cl) = coll.get(&cdef.name).filter(|v| !v.is_empty()) {
            l.push_str(&format!(" COLLATE {cl}"));
        }
        if let Some(ic) = idents.get(&cdef.name) {
            l.push_str(&format!(" {ic}"));
        }
        if !cdef.default.is_empty() {
            if let Some((_, _, df)) = ex.filter(|e| !e.2.is_empty()) {
                l.push_str(&format!(" CONSTRAINT {}", ident(d, df)));
            }
            l.push_str(&format!(" DEFAULT {}", strip_parens(&cdef.default)));
        }
        l.push_str(if cdef.nullable { " NULL" } else { " NOT NULL" });
        lines.push(l);
    }
    let tail = mssql_table_tail(s, o);
    close_table_body(
        s,
        d,
        o,
        &det,
        c.opts.separate_fk,
        &qn,
        lines,
        &tail,
        &mut out,
    )?;
    // 인덱스 = 기본 범위(키가 만든 인덱스는 제약 줄이 대신한다).
    let key_names: Vec<&str> = det.keys.iter().map(|k| k.name.as_str()).collect();
    for i in &det.indexes {
        if key_names.iter().any(|k| k.eq_ignore_ascii_case(&i.name)) {
            continue;
        }
        if let Ok(t) = mssql_index_ddl(s, &o.schema, &o.name, &i.name) {
            out.push_str(&t);
        }
    }
    // 확장 속성(테이블·컬럼 설명) — DBeaver 모양 · **전체 DDL일 때만**(사용자 09-25).
    let ep = |tbl: &str, val: &str, col_name: Option<&str>| -> String {
        let proc_ = match (&c.db, c.opts.qualified) {
            (Some(db), true) => format!("{}.sys.sp_addextendedproperty", ident(d, db)),
            _ => "sys.sp_addextendedproperty".to_string(),
        };
        let mut t = format!(
            "EXEC {proc_} @name=N'MS_Description', @value=N'{}', @level0type=N'Schema', @level0name=N'{}', @level1type=N'Table', @level1name=N'{tbl}'",
            sql_str(val),
            sql_str(&o.schema)
        );
        if let Some(cn) = col_name {
            t.push_str(&format!(
                ", @level2type=N'Column', @level2name=N'{}'",
                sql_str(cn)
            ));
        }
        t.push_str(";\n");
        t
    };
    if c.opts.full_ddl && (det.comment.is_some() || !det.col_comments.is_empty()) {
        out.push_str("\n-- Extended properties\n\n");
        if let Some(cm) = &det.comment {
            out.push_str(&ep(&o.name, cm, None));
        }
        for (cn, cm) in &det.col_comments {
            out.push_str(&ep(&o.name, cm, Some(cn)));
        }
    }
    Ok(out)
}

/// ★ Oracle 테이블 DDL: 헤더 주석 + `DBMS_METADATA.GET_DDL`(세션 변환 = EMIT_SCHEMA(정규화) · PRETTY(간결 아님) · SQLTERMINATOR ·
/// SEGMENT_ATTRIBUTES/STORAGE(전체 DDL) · REF_CONSTRAINTS(FK 인라인 = 분리 아님)) + FK 분리(`GET_DEPENDENT_DDL('REF_CONSTRAINT')`) +
/// 인덱스(전체 DDL) + `COMMENT ON TABLE/COLUMN`.
/// ★ 종속 인덱스 문장의 인덱스 이름이 테이블 DDL 본문에 이미 있나(09-30): `CREATE [UNIQUE] INDEX "O"."NAME" ON …`에서 이름을 뽑아
/// 본문에서 `"NAME"`(따옴표) 또는 ` NAME `(맨 이름)을 찾는다. 순수 함수(시험 대상).
#[must_use]
pub fn index_already_in(table_ddl: &str, index_stmt: &str) -> bool {
    let up = index_stmt.to_ascii_uppercase();
    let Some(p) = up.find("INDEX ") else {
        return false;
    };
    let rest = up[p + 6..].trim_start();
    let end = rest.find(" ON").unwrap_or(rest.len());
    let full = rest[..end].trim();
    // `"O"."NAME"` · `O.NAME` · `NAME` → 마지막 조각.
    let name = full.rsplit('.').next().unwrap_or(full).trim_matches('"');
    if name.is_empty() {
        return false;
    }
    let body = table_ddl.to_ascii_uppercase();
    body.contains(&format!("\"{name}\"")) || body.contains(&format!(" {name} "))
}

fn oracle_table_ddl(s: &mut dyn Session, o: &ObjectInfo) -> Result<String, DbError> {
    let d = Dialect::Oracle;
    let c = cx();
    let set = |s: &mut dyn Session, name: &str, on: bool| {
        exec_ignore(
            s,
            &format!(
                "BEGIN DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, '{name}', {}); END;",
                if on { "TRUE" } else { "FALSE" }
            ),
        );
    };
    set(s, "EMIT_SCHEMA", c.opts.qualified);
    set(s, "PRETTY", !c.opts.compact);
    set(s, "SQLTERMINATOR", true);
    set(s, "CONSTRAINTS", true);
    set(s, "REF_CONSTRAINTS", !c.opts.separate_fk);
    set(s, "SEGMENT_ATTRIBUTES", c.opts.full_ddl);
    set(s, "STORAGE", c.opts.full_ddl);
    let body = oracle_get_ddl(s, "TABLE", &o.name, &o.schema);
    let mut out = header(d, o);
    let mut extra = String::new();
    if let Ok(b) = &body {
        if c.opts.separate_fk {
            let sql = format!(
                "SELECT DBMS_METADATA.GET_DEPENDENT_DDL('REF_CONSTRAINT', {}, {}) FROM dual",
                lit(&o.name),
                lit(&o.schema)
            );
            if let Ok(rs) = query(s, &sql) {
                let t = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                if !t.trim().is_empty() {
                    extra.push_str(t.trim());
                    extra.push('\n');
                }
            }
        }
        // 인덱스 = 기본 범위 — 제약(PK·UNIQUE)이 `USING INDEX`로 만든 인덱스는 뺀다(중복 CREATE 방지).
        let sql = format!(
            "SELECT DBMS_METADATA.GET_DEPENDENT_DDL('INDEX', {}, {}) FROM dual",
            lit(&o.name),
            lit(&o.schema)
        );
        if let Ok(rs) = query(s, &sql) {
            let t = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
            let det_keys: Vec<String> = table_detail(s, &o.schema, &o.name)
                .map(|d| d.keys.iter().map(|k| k.name.to_ascii_uppercase()).collect())
                .unwrap_or_default();
            for stmt in t.split(";\n").map(str::trim).filter(|x| !x.is_empty()) {
                let up = stmt.to_ascii_uppercase();
                // 인덱스 이름이 제약 이름과 같으면(스키마 접두 포함 `"APPDB"."X_PK"` · 맨 이름 `X_PK ON`) 키가 만든 인덱스.
                let dup = det_keys.iter().any(|k| {
                    up.contains(&format!("\"{k}\" ON")) || up.contains(&format!(" {k} ON"))
                });
                // ★ 이름이 달라도 **테이블 본문에 이미 나온 인덱스**(PK/UK가 `USING INDEX "다른 이름"`으로 받침 · Oracle이 테이블
                //   DDL 안에 CREATE UNIQUE INDEX를 함께 낸다)는 뺀다 — 09-30 DBeaver 대조(`ALCDCM_PG_MSTR_UK01` 두 번).
                if !dup && !index_already_in(b, stmt) {
                    // 종결자는 Oracle 원문 모양(` ;`)을 지킨다(DBeaver와 같은 글자).
                    let body_stmt = stmt.trim_end_matches(';').trim_end();
                    extra.push_str(body_stmt);
                    extra.push_str(" ;\n");
                }
            }
        }
        let _ = b;
    }
    exec_ignore(
        s,
        "BEGIN DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'DEFAULT'); END;",
    );
    let body = body?;
    out.push_str(body.trim());
    out.push('\n');
    if !extra.is_empty() {
        out.push('\n');
        out.push_str(&extra);
    }
    // 코멘트(테이블 · 컬럼) — 샘플 모양 · **전체 DDL일 때만**.
    let det = table_detail(s, &o.schema, &o.name)?;
    let qn = q(d, o);
    if c.opts.full_ddl && (det.comment.is_some() || !det.col_comments.is_empty()) {
        out.push('\n');
        if let Some(cm) = &det.comment {
            out.push_str(&format!("COMMENT ON TABLE {qn} IS '{}';\n", sql_str(cm)));
        }
        for (cn, cm) in &det.col_comments {
            out.push_str(&format!(
                "COMMENT ON COLUMN {qn}.{} IS '{}';\n",
                ident(d, cn),
                sql_str(cm)
            ));
        }
    }
    Ok(out)
}

/// PostgreSQL 테이블의 저장 · 파티션 속성(132 §3-2 · 생성 DDL이 잃던 것).
#[derive(Default)]
struct PgStorage {
    /// `CREATE` 뒤 낱말(`UNLOGGED `).
    head: &'static str,
    /// 닫는 괄호 뒤 절(` PARTITION BY … WITH (…) TABLESPACE …`).
    tail: String,
    /// 이 테이블이 다른 테이블의 파티션이면 (부모 이름, 경계 절).
    partition_of: Option<(String, String)>,
    /// 이 테이블의 파티션들 (이름, 경계 절).
    children: Vec<(String, String)>,
}

/// 닫는 괄호 뒤 절을 순서대로 붙인다(파티션 키 → `USING` → `WITH` → 테이블스페이스 = 서버 문법 순서). 순수.
/// 접근 방법(`USING`)은 기본 `heap`이면 싣지 않는다(T-525 · 132 §3-2 남음 — 종전에는 다른 방법으로 만든 테이블도 heap으로 되살아났다).
fn pg_storage_tail(part_key: &str, access: &str, reloptions: &str, tablespace: &str) -> String {
    let mut t = String::new();
    if !part_key.is_empty() {
        t.push_str(&format!(" PARTITION BY {part_key}"));
    }
    if !access.is_empty() && access != "heap" {
        t.push_str(&format!(" USING {}", ident(Dialect::Postgres, access)));
    }
    if !reloptions.is_empty() {
        t.push_str(&format!(" WITH ({reloptions})"));
    }
    if !tablespace.is_empty() {
        t.push_str(&format!(
            " TABLESPACE {}",
            ident(Dialect::Postgres, tablespace)
        ));
    }
    t
}

/// 사전에서 저장 · 파티션 속성을 읽는다. 질의가 실패하면(옛 서버 · 권한) 빈 값 = 종전 출력 그대로(생성 자체를 막지 않는다).
fn pg_table_storage(s: &mut dyn Session, o: &ObjectInfo) -> PgStorage {
    let mut st = PgStorage::default();
    let sql = format!(
        "SELECT c.relpersistence::text, c.relkind::text, c.relispartition::text, COALESCE(pg_get_partkeydef(c.oid), ''), COALESCE(array_to_string(c.reloptions, ', '), ''), COALESCE(ts.spcname, ''), COALESCE(pg_get_expr(c.relpartbound, c.oid), ''), COALESCE((SELECT quote_ident(pn.nspname) || '.' || quote_ident(pc.relname) FROM pg_inherits i JOIN pg_class pc ON pc.oid = i.inhparent JOIN pg_namespace pn ON pn.oid = pc.relnamespace WHERE i.inhrelid = c.oid LIMIT 1), ''), COALESCE(am.amname, '') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace LEFT JOIN pg_tablespace ts ON ts.oid = c.reltablespace LEFT JOIN pg_am am ON am.oid = c.relam WHERE n.nspname = {} AND c.relname = {}",
        lit(&o.schema),
        lit(&o.name)
    );
    let Ok(rs) = query(s, &sql) else {
        return st;
    };
    let Some(r) = rs.rows.first() else {
        return st;
    };
    if col(r, 0) == "u" {
        st.head = "UNLOGGED ";
    }
    let is_child = matches!(col(r, 2).as_str(), "t" | "true");
    st.tail = pg_storage_tail(&col(r, 3), &col(r, 8), &col(r, 4), &col(r, 5));
    if is_child && !col(r, 6).is_empty() && !col(r, 7).is_empty() {
        st.partition_of = Some((col(r, 7), col(r, 6)));
        return st;
    }
    if col(r, 1) == "p" {
        let kids = format!(
            "SELECT quote_ident(cn.nspname) || '.' || quote_ident(ch.relname), pg_get_expr(ch.relpartbound, ch.oid) FROM pg_inherits i JOIN pg_class ch ON ch.oid = i.inhrelid JOIN pg_namespace cn ON cn.oid = ch.relnamespace JOIN pg_class p ON p.oid = i.inhparent JOIN pg_namespace pn ON pn.oid = p.relnamespace WHERE pn.nspname = {} AND p.relname = {} AND ch.relispartition ORDER BY ch.relname",
            lit(&o.schema),
            lit(&o.name)
        );
        if let Ok(rs) = query(s, &kids) {
            st.children = rs
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1)))
                .filter(|(n, b)| !n.is_empty() && !b.is_empty())
                .collect();
        }
    }
    st
}

/// SQL Server 테이블의 닫는 괄호 뒤 절(132 §3-2): 파티션 스킴 `ON [스킴]([열])` · 기본이 아닌 파일 그룹 `ON [그룹]` ·
/// 데이터 압축 `WITH (DATA_COMPRESSION = …)` — 파티션마다 압축이 다르면 `… ON PARTITIONS (…)`로 나눠 싣는다(T-525 · 132 남음 ·
/// 종전 = 첫 파티션의 값 하나를 전체에). 실패 = 빈 글.
fn mssql_table_tail(s: &mut dyn Session, o: &ObjectInfo) -> String {
    let sql = format!(
        "SELECT ds.name, ds.type, ISNULL(CAST(fg.is_default AS int), 0), ISNULL(c.name, ''), p.data_compression_desc FROM sys.indexes i JOIN sys.data_spaces ds ON ds.data_space_id = i.data_space_id LEFT JOIN sys.filegroups fg ON fg.data_space_id = ds.data_space_id LEFT JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.partition_ordinal = 1 LEFT JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id AND p.partition_number = 1 WHERE i.object_id = OBJECT_ID({}) AND i.index_id IN (0, 1)",
        lit(&qfull(Dialect::Mssql, o))
    );
    let Ok(rs) = query(s, &sql) else {
        return String::new();
    };
    let Some(r) = rs.rows.first() else {
        return String::new();
    };
    let (space, space_type, part_col) = (col(r, 0), col(r, 1), col(r, 3));
    // 파티션 테이블만 파티션별 압축을 더 읽는다(질의 1 · 실패 = 첫 파티션 값 하나 = 종전 출력).
    let mut parts: Vec<(u32, String)> = Vec::new();
    if space_type.trim() == "PS" {
        let psql = format!(
            "SELECT p.partition_number, p.data_compression_desc FROM sys.partitions p WHERE p.object_id = OBJECT_ID({}) AND p.index_id IN (0, 1) ORDER BY p.partition_number",
            lit(&qfull(Dialect::Mssql, o))
        );
        if let Ok(prs) = query(s, &psql) {
            parts = prs
                .rows
                .iter()
                .filter_map(|pr| Some((col(pr, 0).trim().parse().ok()?, col(pr, 1))))
                .collect();
        }
    }
    if parts.is_empty() {
        parts.push((1, col(r, 4)));
    }
    mssql_tail(&space, &space_type, col(r, 2) == "1", &part_col, &parts)
}

/// 파티션별 압축 → `WITH (…)` 안의 글. 순수. 전부 같으면 `DATA_COMPRESSION = X` 하나(NONE · 그 밖 = 빈 글) ·
/// 다르면 ROW · PAGE인 파티션만 `DATA_COMPRESSION = X ON PARTITIONS (1, 3 TO 5)`로(적지 않은 파티션 = 서버 기본 NONE).
/// 컬럼스토어 같은 그 밖 값은 테이블 옵션이 아니므로 싣지 않는다.
fn mssql_compression(parts: &[(u32, String)]) -> String {
    let norm = |c: &str| c.trim().to_ascii_uppercase();
    let Some(first) = parts.first().map(|p| norm(&p.1)) else {
        return String::new();
    };
    if parts.iter().all(|p| norm(&p.1) == first) {
        return match first.as_str() {
            "ROW" | "PAGE" => format!("DATA_COMPRESSION = {first}"),
            _ => String::new(),
        };
    }
    let mut out: Vec<String> = Vec::new();
    for kind in ["ROW", "PAGE"] {
        let mut nums: Vec<u32> = parts
            .iter()
            .filter(|p| norm(&p.1) == kind)
            .map(|p| p.0)
            .collect();
        nums.sort_unstable();
        nums.dedup();
        if nums.is_empty() {
            continue;
        }
        // 이어진 번호는 `a TO b`로 묶는다.
        let mut runs: Vec<String> = Vec::new();
        let mut i = 0;
        while i < nums.len() {
            let mut j = i;
            while j + 1 < nums.len() && nums[j + 1] == nums[j] + 1 {
                j += 1;
            }
            runs.push(if j > i {
                format!("{} TO {}", nums[i], nums[j])
            } else {
                nums[i].to_string()
            });
            i = j + 1;
        }
        out.push(format!(
            "DATA_COMPRESSION = {kind} ON PARTITIONS ({})",
            runs.join(", ")
        ));
    }
    out.join(", ")
}

/// 위 질의의 한 행 → 절. 순수.
fn mssql_tail(
    space: &str,
    space_type: &str,
    is_default: bool,
    part_col: &str,
    parts: &[(u32, String)],
) -> String {
    let br = |n: &str| format!("[{}]", n.replace(']', "]]"));
    let mut t = String::new();
    if space_type.trim() == "PS" && !part_col.is_empty() {
        t.push_str(&format!(" ON {}({})", br(space), br(part_col)));
    } else if !space.is_empty() && !is_default {
        t.push_str(&format!(" ON {}", br(space)));
    }
    let comp = mssql_compression(parts);
    if !comp.is_empty() {
        t.push_str(&format!(" WITH ({comp})"));
    }
    t
}

/// ★ PostgreSQL 테이블 DDL: 헤더 주석 · CREATE TABLE(탭 들여쓰기 · DEFAULT · NOT NULL · 인라인 CONSTRAINT · FK 옵션) · FK 분리 ·
/// 인덱스(전체 DDL) · `COMMENT ON`.
fn pg_table_ddl(s: &mut dyn Session, o: &ObjectInfo) -> Result<String, DbError> {
    let d = Dialect::Postgres;
    let c = cx();
    let cols = columns(s, &o.schema, &o.name)?;
    if cols.is_empty() {
        return Err(no_ddl(o));
    }
    let det = table_detail(s, &o.schema, &o.name)?;
    let idents = identity_clauses(s, d, o);
    let computed = computed_clauses(s, d, o);
    let qn = q(d, o);
    let mut out = header(d, o);
    out.push_str(&format!("-- Drop table\n\n-- DROP TABLE {qn};\n\n"));
    let st = pg_table_storage(s, o);
    // ★ 다른 테이블의 파티션(132 §3-2): 컬럼 · 제약은 부모가 정한다 — `PARTITION OF 부모 경계` 꼴로만 낸다.
    if let Some((parent, bound)) = &st.partition_of {
        out.push_str(&format!(
            "CREATE {}TABLE {qn} PARTITION OF {parent} {bound}{};\n",
            st.head, st.tail
        ));
        return Ok(out);
    }
    out.push_str(&format!("CREATE {}TABLE {qn} (\n", st.head));
    let mut lines: Vec<String> = Vec::new();
    for cdef in &cols {
        // ★ 생성 컬럼(T-528): `이름 타입 GENERATED ALWAYS AS (식) STORED [NOT NULL]` — 식을 기본값(`DEFAULT`)으로 내지 않는다.
        if let Some((expr, kind)) = computed.get(&cdef.name) {
            lines.push(format!(
                "\t{} {}",
                ident(d, &cdef.name),
                computed_column_tail(d, &cdef.data_type, cdef.nullable, expr, kind)
            ));
            continue;
        }
        let mut l = format!("\t{} {}", ident(d, &cdef.name), cdef.data_type);
        if let Some(ic) = idents.get(&cdef.name) {
            l.push_str(&format!(" {ic}"));
        }
        if !cdef.default.is_empty() {
            l.push_str(&format!(" DEFAULT {}", cdef.default));
        }
        l.push_str(if cdef.nullable { " NULL" } else { " NOT NULL" });
        lines.push(l);
    }
    close_table_body(
        s,
        d,
        o,
        &det,
        c.opts.separate_fk,
        &qn,
        lines,
        &st.tail,
        &mut out,
    )?;
    // 파티션 테이블이면 그 파티션들도(부모만 되살리면 행을 받을 자리가 없다).
    for (child, bound) in &st.children {
        out.push_str(&format!(
            "CREATE TABLE {child} PARTITION OF {qn} {bound};\n"
        ));
    }
    // 인덱스 = 기본 범위.
    let key_names: Vec<&str> = det.keys.iter().map(|k| k.name.as_str()).collect();
    for i in &det.indexes {
        if key_names.iter().any(|k| k.eq_ignore_ascii_case(&i.name)) {
            continue;
        }
        let sql = format!(
            "SELECT pg_get_indexdef({}::regclass)",
            lit(&qual(d, &o.schema, &i.name))
        );
        if let Ok(rs) = query(s, &sql) {
            let t = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
            if !t.is_empty() {
                out.push_str(&format!("{t};\n"));
            }
        }
    }
    // 코멘트 = 전체 DDL일 때만(사용자 09-25).
    if c.opts.full_ddl && (det.comment.is_some() || !det.col_comments.is_empty()) {
        out.push('\n');
        if let Some(cm) = &det.comment {
            out.push_str(&format!("COMMENT ON TABLE {qn} IS '{}';\n", sql_str(cm)));
        }
        for (cn, cm) in &det.col_comments {
            out.push_str(&format!(
                "COMMENT ON COLUMN {qn}.{} IS '{}';\n",
                ident(d, cn),
                sql_str(cm)
            ));
        }
    }
    Ok(out)
}

/// MySQL 계열 테이블의 서버 정의(`SHOW CREATE TABLE` 둘째 칸) — 머리의 테이블 이름을 스키마로 한정하고(보수적 생성 원칙 ·
/// 다른 기본 데이터베이스에서 실행해도 같은 자리에 생긴다) `;`로 닫는다. 실패 · 뜻밖의 답 = `None`.
fn mysql_show_create(s: &mut dyn Session, o: &ObjectInfo) -> Option<String> {
    let d = Dialect::Mysql;
    let sql = format!(
        "SHOW CREATE TABLE {}",
        crate::qualified(d, &o.schema, &o.name)
    );
    let rs = query(s, &sql).ok()?;
    let body = rs.rows.first().map(|r| col(r, 1))?;
    mysql_qualify_create(&body, &crate::qualified(d, &o.schema, &o.name))
}

/// `CREATE SEQUENCE \`s\` start with …` → `CREATE SEQUENCE <한정 이름> start with …;` — 머리의 이름만 바꾼다(본문은 서버 글 그대로). 순수.
fn mariadb_qualify_sequence(body: &str, qualified: &str) -> Option<String> {
    let rest = body.trim().strip_prefix("CREATE SEQUENCE ")?;
    let b = rest.as_bytes();
    if b.first() != Some(&b'`') {
        return None;
    }
    let mut i = 1;
    while i < b.len() {
        if b[i] == b'`' {
            if b.get(i + 1) == Some(&b'`') {
                i += 2;
                continue;
            }
            break;
        }
        i += 1;
    }
    let tail = rest.get(i + 1..)?;
    Some(format!(
        "CREATE SEQUENCE {qualified}{};\n",
        tail.trim_end().trim_end_matches(';')
    ))
}

/// `CREATE TABLE \`t\` (…` → `CREATE TABLE <한정 이름> (…;` — 머리의 이름 하나만 바꾼다(본문은 서버 글 그대로). 순수.
/// `CREATE TABLE`로 시작하지 않으면(뷰 등) `None`.
fn mysql_qualify_create(body: &str, qualified: &str) -> Option<String> {
    let rest = body.trim().strip_prefix("CREATE TABLE ")?;
    // 이름 = 백틱 글(안의 백틱은 둘로 겹쳐 적힌다) 뒤의 ` (`까지.
    let b = rest.as_bytes();
    if b.first() != Some(&b'`') {
        return None;
    }
    let mut i = 1;
    while i < b.len() {
        if b[i] == b'`' {
            if b.get(i + 1) == Some(&b'`') {
                i += 2;
                continue;
            }
            break;
        }
        i += 1;
    }
    let tail = rest.get(i + 1..)?;
    Some(format!(
        "CREATE TABLE {qualified}{};\n",
        tail.trim_end().trim_end_matches(';')
    ))
}

/// 테이블 DDL 한 벌(일반 방언): CREATE TABLE + 제약 ALTER + 인덱스 CREATE.
fn table_with_keys(s: &mut dyn Session, d: Dialect, o: &ObjectInfo) -> Result<String, DbError> {
    // ★ T-528(12-02 · MySQL 8.4 · MariaDB 11.4 실서버로 확인): MySQL 계열은 서버가 주는 정의를 그대로 쓴다. 자체 조립은 자동 증가 ·
    //   `unsigned` · 컬럼 코멘트 · CHECK · 저장 옵션을 잃고 문자열 기본값을 따옴표 없이 냈다(되살리면 다른 테이블 · 실행도 안 됨).
    //   읽지 못하면(권한 등) 종전 조립 길 — 빠진 것은 주석으로 알린다.
    if d == Dialect::Mysql {
        if let Some(ddl) = mysql_show_create(s, o) {
            return Ok(ddl);
        }
    }
    let mut out = table_ddl(s, &o.schema, &o.name)?;
    if d == Dialect::Mysql {
        let note = auto_increment_note(&mysql_auto_increment_cols(s, o));
        out.insert_str(0, &note);
    }
    let det = table_detail(s, &o.schema, &o.name)?;
    let qn = q(d, o);
    let extras = extras_for(s, d, o, &det.keys);
    for k in &det.keys {
        if let Some(line) = constraint_line(s, d, o, k, extras.as_deref())? {
            let (_, add, tail) = key_stmts(
                &qn,
                &ident(d, &k.name),
                &line,
                key_state(extras.as_deref(), k),
            );
            out.push_str(&add);
            out.push_str(&tail.unwrap_or_default());
        }
    }
    let key_names: Vec<&str> = det.keys.iter().map(|k| k.name.as_str()).collect();
    for i in &det.indexes {
        if key_names.iter().any(|k| k.eq_ignore_ascii_case(&i.name)) {
            continue; // 키가 만든 인덱스는 제약 줄이 대신한다.
        }
        let cols: Vec<String> = i.cols.iter().map(|c| ident(d, c)).collect();
        out.push_str(&format!(
            "CREATE {}INDEX {} ON {qn} ({});\n",
            if i.unique { "UNIQUE " } else { "" },
            ident(d, &i.name),
            cols.join(", ")
        ));
    }
    Ok(out)
}

/// 제약 줄들을 만들기 전에 덧붙은 속성(규칙 · 상태)을 **한 번** 읽는다(T-527 · 종전 = 외래 키 줄마다 다시 질의). 외래 키·체크가
/// 하나도 없으면 묻지 않는다 · PostgreSQL은 서버가 정의를 통째로 주므로 묻지 않는다.
fn extras_for(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
    keys: &[KeyDef],
) -> Option<Vec<crate::KeyExtra>> {
    if d == Dialect::Postgres || !keys.iter().any(|k| matches!(k.kind, 'R' | 'C')) {
        return None;
    }
    crate::key_extras(s, &o.schema, &o.name)
}

/// 제약 하나를 다시 만드는 문장들(SQL Server 상태 보존 · T-527 · 실측 = docs/journal 11-28): `state` 글자 = `D` 비활성 · `T` 신뢰 안 됨 ·
/// `R` NOT FOR REPLICATION(본문에 이미 실렸다). 돌려주는 것 = (CREATE TABLE 안에 인라인으로 둘 수 있는가, `ALTER … ADD` 문장, 뒤따르는 문장).
/// - 신뢰 안 됨(복제 제외가 아닌 것) = `WITH NOCHECK ADD`로만 만들 수 있다 → 인라인 불가.
/// - 비활성 = 만든 뒤 `NOCHECK CONSTRAINT`.
/// - 그 밖 방언·상태 없음 = 종전 문장 그대로.
fn key_stmts(qn: &str, name: &str, body: &str, state: &str) -> (bool, String, Option<String>) {
    let (disabled, untrusted, nfr) = (
        state.contains('D'),
        state.contains('T'),
        state.contains('R'),
    );
    let with_nocheck = untrusted && !nfr;
    let add = format!(
        "ALTER TABLE {qn} {}ADD CONSTRAINT {name} {body};\n",
        if with_nocheck { "WITH NOCHECK " } else { "" }
    );
    let after = disabled.then(|| format!("ALTER TABLE {qn} NOCHECK CONSTRAINT {name};\n"));
    (!with_nocheck, add, after)
}

fn key_state<'a>(extras: Option<&'a [crate::KeyExtra]>, k: &KeyDef) -> &'a str {
    extras
        .and_then(|x| x.iter().find(|e| e.name == k.name))
        .map_or("", |e| e.state.as_str())
}

/// 외래 키 규칙 꼬리(` ON DELETE x ON UPDATE y` · 빈 값 = 생략 · Oracle은 갱신 규칙이 문법에 없다). 순수.
fn fk_rules(d: Dialect, on_delete: &str, on_update: &str) -> String {
    let mut s = String::new();
    if !on_delete.is_empty() {
        s.push_str(&format!(" ON DELETE {on_delete}"));
    }
    if !on_update.is_empty() && d != Dialect::Oracle {
        s.push_str(&format!(" ON UPDATE {on_update}"));
    }
    s
}

/// MySQL 계열 체크 제약 본문(순수): `CHECK (식)`[` NOT ENFORCED`] — 사전의 식은 MySQL이 괄호로 싸서(`(`qty` > 0)`), MariaDB는
/// 싸지 않고(`` `qty` > 0 ``) 준다 → 통째로 한 겹 싸여 있지 않으면 싼다.
fn mysql_check_body(clause: &str, not_enforced: bool) -> String {
    let c = clause.trim();
    // 맨 앞 `(`의 짝이 맨 끝 `)`인가(문자열 · 백틱 이름 안의 괄호는 세지 않는다).
    let wrapped = {
        let b = c.as_bytes();
        let (mut depth, mut i, mut quote, mut whole) =
            (0i32, 0usize, 0u8, b.first() == Some(&b'('));
        while i < b.len() && whole {
            let ch = b[i];
            if quote != 0 {
                if ch == b'\\' && quote != b'`' {
                    i += 1;
                } else if ch == quote {
                    quote = 0;
                }
            } else if matches!(ch, b'\'' | b'"' | b'`') {
                quote = ch;
            } else if ch == b'(' {
                depth += 1;
            } else if ch == b')' {
                depth -= 1;
                if depth == 0 && i + 1 != b.len() {
                    whole = false;
                }
            }
            i += 1;
        }
        whole && depth == 0
    };
    let mut out = if wrapped {
        format!("CHECK {c}")
    } else {
        format!("CHECK ({c})")
    };
    if not_enforced {
        out.push_str(" NOT ENFORCED");
    }
    out
}

/// PostgreSQL 제약 정의(`pg_get_constraintdef`) — 외래 키면 **참조 대상을 스키마까지 한정**한다(T-528 ④ · 12-05). 서버는 검색 경로에
/// 있는 테이블을 스키마 없이 돌려주는데(`REFERENCES parent(id)`), 그 DDL을 다른 검색 경로에서 실행하면 다른 스키마의 같은 이름
/// 테이블에 걸릴 수 있다(100 §5 보수적 생성 원칙). 없는 제약 = 빈 글.
fn pg_constraint_def(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
    name: &str,
) -> Result<String, DbError> {
    let sql = format!(
        "SELECT pg_get_constraintdef(c.oid, true), COALESCE(quote_ident(rn.nspname) || '.' || quote_ident(rc.relname), '') FROM pg_constraint c LEFT JOIN pg_class rc ON rc.oid = c.confrelid LEFT JOIN pg_namespace rn ON rn.oid = rc.relnamespace WHERE c.conname = {} AND c.conrelid = {}::regclass",
        lit(name),
        lit(&qfull(d, o))
    );
    let rs = query(s, &sql)?;
    Ok(rs
        .rows
        .first()
        .map(|r| qualify_fk_target(&col(r, 0), &col(r, 1)))
        .unwrap_or_default())
}

/// 외래 키 정의 글의 `REFERENCES <대상>(`에서 대상 이름을 `qualified`(`스키마.테이블` · 이미 인용된 글)로 바꾼다. 대상을 가려낼 수
/// 없거나 `qualified`가 비면 그대로. 순수.
fn qualify_fk_target(def: &str, qualified: &str) -> String {
    const KW: &str = " REFERENCES ";
    let Some(at) = def.find(KW).filter(|_| !qualified.is_empty()) else {
        return def.to_string();
    };
    let start = at + KW.len();
    let bytes = def.as_bytes();
    // 대상 = 이름[.이름] — 이름은 맨 글자 또는 `"…"`(안의 `""` = 따옴표 하나).
    let mut i = start;
    loop {
        if bytes.get(i) == Some(&b'"') {
            i += 1;
            loop {
                match bytes.get(i) {
                    Some(b'"') if bytes.get(i + 1) == Some(&b'"') => i += 2,
                    Some(b'"') => {
                        i += 1;
                        break;
                    }
                    Some(_) => i += 1,
                    None => return def.to_string(),
                }
            }
        } else {
            let from = i;
            while bytes
                .get(i)
                .is_some_and(|b| !matches!(b, b'.' | b'(' | b' ' | b'"'))
            {
                i += 1;
            }
            if i == from {
                return def.to_string();
            }
        }
        if bytes.get(i) == Some(&b'.') {
            i += 1;
        } else {
            break;
        }
    }
    // 대상 뒤는 `(`(빈칸이 낄 수 있다)여야 한다.
    if !def[i..].trim_start().starts_with('(') {
        return def.to_string();
    }
    format!("{}{qualified}{}", &def[..start], &def[i..])
}

/// 제약 본문(`PRIMARY KEY (a, b)` · `UNIQUE (…)` · `FOREIGN KEY (…) REFERENCES t (…)` · `CHECK (…)`) — 방언 사전에서 정확한 것을 우선.
fn constraint_line(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
    k: &KeyDef,
    extras: Option<&[crate::KeyExtra]>,
) -> Result<Option<String>, DbError> {
    let extra = extras.and_then(|x| x.iter().find(|e| e.name == k.name));
    // SQL Server `NOT FOR REPLICATION`(T-527): 외래 키 = 맨 끝 · 체크 = `CHECK` 낱말과 식 사이.
    let nfr = d == Dialect::Mssql && extra.is_some_and(|e| e.state.contains('R'));
    if d == Dialect::Postgres {
        return Ok(Some(pg_constraint_def(s, d, o, &k.name)?).filter(|t| !t.is_empty()));
    }
    let cols: Vec<String> = k.cols.iter().map(|c| ident(d, c)).collect();
    Ok(Some(match k.kind {
        'P' => format!("PRIMARY KEY ({})", cols.join(", ")),
        'U' => format!("UNIQUE ({})", cols.join(", ")),
        'R' => {
            let target = k.ref_table.clone().unwrap_or_default();
            let (rcols, rt) = if d == Dialect::Mssql {
                let sql = format!(
                    "SELECT SCHEMA_NAME(ro.schema_id) + '.' + ro.name, STUFF((SELECT ', ' + QUOTENAME(rc.name) FROM sys.foreign_key_columns fkc JOIN sys.columns rc ON rc.object_id = fkc.referenced_object_id AND rc.column_id = fkc.referenced_column_id WHERE fkc.constraint_object_id = fk.object_id ORDER BY fkc.constraint_column_id FOR XML PATH('')), 1, 2, '') FROM sys.foreign_keys fk JOIN sys.objects ro ON ro.object_id = fk.referenced_object_id WHERE fk.name = {} AND fk.parent_object_id = OBJECT_ID({})",
                    lit(&k.name),
                    lit(&qfull(d, o))
                );
                let rs = query(s, &sql)?;
                match rs.rows.first() {
                    Some(r) => (col(r, 1), col(r, 0)),
                    None => (String::new(), target),
                }
            } else {
                // 다른 방언 = 상세의 참조 컬럼(T-178 10-06 · 비면 종전처럼 테이블만).
                (
                    k.ref_cols
                        .iter()
                        .map(|c| ident(d, c))
                        .collect::<Vec<_>>()
                        .join(", "),
                    target,
                )
            };
            let mut body = if rcols.is_empty() {
                format!("FOREIGN KEY ({}) REFERENCES {rt}", cols.join(", "))
            } else {
                format!(
                    "FOREIGN KEY ({}) REFERENCES {rt} ({rcols})",
                    cols.join(", ")
                )
            };
            // ★ 삭제·갱신 규칙(T-526 · 11-28 · 보수적 생성 100 §5): 이 길(서버가 DDL을 만들어 주지 않는 방언)은 규칙을 싣지 않아
            //   생성 DDL·객체 백업으로 다시 만들면 `ON DELETE CASCADE`가 조용히 사라졌다 → 방언 사전에서 읽어 붙인다(못 읽으면 종전대로).
            if let Some(e) = extra.filter(|e| e.kind == 'R') {
                body.push_str(&fk_rules(d, &e.on_delete, &e.on_update));
            }
            if nfr {
                body.push_str(" NOT FOR REPLICATION");
            }
            body
        }
        _ => {
            if d == Dialect::Mssql {
                let sql = format!(
                    "SELECT definition FROM sys.check_constraints WHERE name = {} AND parent_object_id = OBJECT_ID({})",
                    lit(&k.name),
                    lit(&qfull(d, o))
                );
                let rs = query(s, &sql)?;
                let def = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                if def.is_empty() {
                    return Ok(None);
                }
                if nfr {
                    format!("CHECK NOT FOR REPLICATION {def}")
                } else {
                    format!("CHECK {def}")
                }
            } else if d == Dialect::Mysql {
                // ★ MySQL 계열 체크 제약(T-528 · 12-05): 식은 사전(`key_extras`)에서 · 강제 안 함(MySQL 8.0.16+)이면 `NOT ENFORCED`를
                //   싣는다(빠지면 되살린 제약이 강제된다 = 100 §5).
                match extra.filter(|e| e.kind == 'C' && !e.check.is_empty()) {
                    Some(e) => mysql_check_body(&e.check, e.locked || e.why.contains('E')),
                    None => return Ok(None),
                }
            } else {
                return Ok(None);
            }
        }
    }))
}

fn mssql_index_ddl(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
    index: &str,
) -> Result<String, DbError> {
    let d = Dialect::Mssql;
    let sql = format!(
        "SELECT i.is_unique, i.type_desc FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE s.name = {} AND o.name = {} AND i.name = {}",
        lit(schema),
        lit(table),
        lit(index)
    );
    let rs = query(s, &sql)?;
    let Some(r) = rs.rows.first() else {
        return Err(DbError {
            code: None,
            message: format!("{schema}.{table}.{index}: index not found"),
            position: None,
        });
    };
    let unique = matches!(col(r, 0).as_str(), "1" | "true" | "True");
    let ty = col(r, 1);
    let cols = index_columns(s, d, schema, index, table)?;
    let keys: Vec<String> = cols
        .iter()
        .filter(|c| !c.detail.contains("INCLUDE"))
        .map(|c| {
            let mut t = ident(d, &c.name);
            if c.detail.contains("DESC") {
                t.push_str(" DESC");
            }
            t
        })
        .collect();
    let incl: Vec<String> = cols
        .iter()
        .filter(|c| c.detail.contains("INCLUDE"))
        .map(|c| ident(d, &c.name))
        .collect();
    let mut out = format!(
        "CREATE {}{} INDEX {} ON {} ({})",
        if unique { "UNIQUE " } else { "" },
        ty.to_ascii_uppercase(),
        ident(d, index),
        qout(d, schema, table),
        keys.join(", ")
    );
    if !incl.is_empty() {
        out.push_str(&format!(" INCLUDE ({})", incl.join(", ")));
    }
    out.push_str(";\n");
    Ok(out)
}

/// 하위 항목(제약 · 인덱스 · 트리거)의 DDL.
fn sub_ddl(
    s: &mut dyn Session,
    d: Dialect,
    o: &ObjectInfo,
    sk: SubKind,
    name: &str,
) -> Result<String, DbError> {
    let is_index = sk == SubKind::Indexes;
    let is_trigger = sk == SubKind::Triggers;
    match d {
        Dialect::Oracle => {
            if is_index {
                return oracle_get_ddl(s, "INDEX", name, &o.schema);
            }
            if is_trigger {
                return oracle_get_ddl(s, "TRIGGER", name, &o.schema);
            }
            // 제약: 일반 → 외래 키 순으로 시도(종류를 모르므로).
            oracle_get_ddl(s, "CONSTRAINT", name, &o.schema)
                .or_else(|_| oracle_get_ddl(s, "REF_CONSTRAINT", name, &o.schema))
        }
        Dialect::Postgres => {
            if is_index {
                let sql = format!(
                    "SELECT pg_get_indexdef({}::regclass)",
                    lit(&qual(d, &o.schema, name))
                );
                let rs = query(s, &sql)?;
                return Ok(format!(
                    "{};\n",
                    rs.rows.first().map(|r| col(r, 0)).unwrap_or_default()
                ));
            }
            if is_trigger {
                return source(s, &o.schema, ObjectKind::Trigger, name);
            }
            let def = pg_constraint_def(s, d, o, name)?;
            if def.is_empty() {
                return Err(no_ddl(o));
            }
            Ok(format!(
                "ALTER TABLE {} ADD CONSTRAINT {} {def};\n",
                q(d, o),
                ident(d, name)
            ))
        }
        Dialect::Mssql => {
            if is_index {
                return mssql_index_ddl(s, &o.schema, &o.name, name);
            }
            if is_trigger {
                return source(s, &o.schema, ObjectKind::Trigger, name);
            }
            let det = table_detail(s, &o.schema, &o.name)?;
            let Some(k) = det.keys.iter().find(|k| k.name.eq_ignore_ascii_case(name)) else {
                return Err(no_ddl(o));
            };
            let extras = extras_for(s, d, o, std::slice::from_ref(k));
            match constraint_line(s, d, o, k, extras.as_deref())? {
                Some(line) => {
                    let (_, add, tail) = key_stmts(
                        &q(d, o),
                        &ident(d, name),
                        &line,
                        key_state(extras.as_deref(), k),
                    );
                    Ok(format!("{add}{}", tail.unwrap_or_default()))
                }
                None => Err(no_ddl(o)),
            }
        }
        Dialect::Sqlite => {
            if is_index || is_trigger {
                let sql = format!(
                    "SELECT sql FROM sqlite_master WHERE name = {} AND sql IS NOT NULL",
                    lit(name)
                );
                let rs = query(s, &sql)?;
                let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                if body.is_empty() {
                    return Err(no_ddl(o));
                }
                return Ok(format!("{};\n", body.trim()));
            }
            // SQLite 제약은 테이블 정의 안에 있다 — 테이블 DDL을 낸다.
            let mut out =
                format!("-- SQLite keeps constraints inside the table definition ({name})\n");
            out.push_str(&object_ddl(s, d, o)?);
            Ok(out)
        }
        _ => {
            // 일반: 키·인덱스는 사전에서 만든 줄로.
            let det = table_detail(s, &o.schema, &o.name)?;
            if is_index {
                if let Some(i) = det
                    .indexes
                    .iter()
                    .find(|i| i.name.eq_ignore_ascii_case(name))
                {
                    let cols: Vec<String> = i.cols.iter().map(|c| ident(d, c)).collect();
                    return Ok(format!(
                        "CREATE {}INDEX {} ON {} ({});\n",
                        if i.unique { "UNIQUE " } else { "" },
                        ident(d, name),
                        q(d, o),
                        cols.join(", ")
                    ));
                }
                return Err(no_ddl(o));
            }
            if let Some(k) = det.keys.iter().find(|k| k.name.eq_ignore_ascii_case(name)) {
                let extras = extras_for(s, d, o, std::slice::from_ref(k));
                if let Some(line) = constraint_line(s, d, o, k, extras.as_deref())? {
                    let (_, add, tail) = key_stmts(
                        &q(d, o),
                        &ident(d, name),
                        &line,
                        key_state(extras.as_deref(), k),
                    );
                    return Ok(format!("{add}{}", tail.unwrap_or_default()));
                }
            }
            Err(no_ddl(o))
        }
    }
}

#[cfg(test)]
mod tests {
    /// 12-31 실서버 왕복: OFF 로 만든 모듈만 SET 줄로 두르고 세션을 되돌린다 · 둘 다 ON 이면 본문 그대로.
    #[test]
    fn mssql_set_options_wrap_only_the_off_ones() {
        let w = crate::mssql_wrap_set_options;
        let body = "CREATE OR ALTER PROC [dbo].[p] AS SELECT 1\nGO\n";
        assert_eq!(w(body, true, true), body);
        assert_eq!(
            w(body, true, false),
            format!("SET QUOTED_IDENTIFIER OFF\nGO\n{body}SET QUOTED_IDENTIFIER ON\nGO\n")
        );
        assert_eq!(
            w(body, false, false),
            format!(
                "SET ANSI_NULLS OFF\nGO\nSET QUOTED_IDENTIFIER OFF\nGO\n{body}SET ANSI_NULLS ON\nGO\nSET QUOTED_IDENTIFIER ON\nGO\n"
            )
        );
        assert!(w("X", false, true).starts_with("SET ANSI_NULLS OFF\nGO\nX\nSET ANSI_NULLS ON"));
    }

    /// 12-30 실서버 왕복: 소수 초 자릿수는 7 이 아닐 때만 적는다 · 다른 형과 읽지 못한 값은 그대로.
    #[test]
    fn mssql_frac_type_keeps_fractional_seconds_precision() {
        let f = super::mssql_frac_type;
        assert_eq!(f("datetime2", "datetime2", "3"), "datetime2(3)");
        assert_eq!(f("time", "time", "0"), "time(0)");
        assert_eq!(
            f("datetimeoffset", "DATETIMEOFFSET", "6"),
            "datetimeoffset(6)"
        );
        assert_eq!(
            f("datetime2", "datetime2", "7"),
            "datetime2",
            "기본값 7 은 적지 않는다"
        );
        assert_eq!(f("decimal(12,3)", "decimal", "3"), "decimal(12,3)");
        assert_eq!(f("datetime", "datetime", "3"), "datetime");
        assert_eq!(
            f("datetime2", "datetime2", ""),
            "datetime2",
            "scale 을 못 읽음"
        );
        assert_eq!(
            f("datetime2(3)", "datetime2", "3"),
            "datetime2(3)",
            "이미 붙어 있음"
        );
    }

    /// 닫는 괄호 뒤 절(132 §3-2): 순서와 빈 값 생략.
    #[test]
    fn storage_tails() {
        use super::{mssql_tail, pg_storage_tail};
        let one = |c: &str| vec![(1u32, c.to_string())];
        let many = |v: &[(u32, &str)]| {
            v.iter()
                .map(|(n, c)| (*n, c.to_string()))
                .collect::<Vec<_>>()
        };
        assert_eq!(pg_storage_tail("", "", "", ""), "");
        // 접근 방법: 기본 heap은 싣지 않는다 · 그 밖은 파티션 키 뒤 · WITH 앞.
        assert_eq!(
            pg_storage_tail("", "heap", "fillfactor=70", ""),
            " WITH (fillfactor=70)"
        );
        assert_eq!(
            pg_storage_tail("RANGE (yr)", "columnar", "", "fast"),
            " PARTITION BY RANGE (yr) USING columnar TABLESPACE fast"
        );
        assert_eq!(
            pg_storage_tail("RANGE (created)", "", "fillfactor=70, autovacuum_enabled=false", "fast"),
            " PARTITION BY RANGE (created) WITH (fillfactor=70, autovacuum_enabled=false) TABLESPACE fast"
        );
        assert_eq!(
            pg_storage_tail("", "", "", "Fast TS"),
            " TABLESPACE \"Fast TS\""
        );
        // SQL Server: 기본 파일 그룹은 싣지 않는다 · 스킴은 분할 열과 함께 · 압축 NONE은 싣지 않는다.
        assert_eq!(mssql_tail("PRIMARY", "FG", true, "", &one("NONE")), "");
        assert_eq!(
            mssql_tail("FG2", "FG", false, "", &one("PAGE")),
            " ON [FG2] WITH (DATA_COMPRESSION = PAGE)"
        );
        assert_eq!(
            mssql_tail("ps_year", "PS", false, "created", &one("NONE")),
            " ON [ps_year]([created])"
        );
        assert_eq!(
            mssql_tail("", "", false, "", &one("row")),
            " WITH (DATA_COMPRESSION = ROW)"
        );
        // 파티션마다 다른 압축: 종류별로 번호를 묶는다(이어진 번호 = TO) · NONE인 파티션은 적지 않는다.
        assert_eq!(
            mssql_tail(
                "ps_year",
                "PS",
                false,
                "created",
                &many(&[(1, "NONE"), (2, "PAGE"), (3, "ROW"), (4, "ROW"), (5, "ROW"), (6, "PAGE")])
            ),
            " ON [ps_year]([created]) WITH (DATA_COMPRESSION = ROW ON PARTITIONS (3 TO 5), DATA_COMPRESSION = PAGE ON PARTITIONS (2, 6))"
        );
        // 파티션이 여럿이어도 전부 같으면 종전처럼 한 값.
        assert_eq!(
            mssql_tail(
                "ps_year",
                "PS",
                false,
                "created",
                &many(&[(1, "PAGE"), (2, "page")])
            ),
            " ON [ps_year]([created]) WITH (DATA_COMPRESSION = PAGE)"
        );
        // 컬럼스토어 같은 그 밖 값은 테이블 옵션이 아니다 — 싣지 않는다.
        assert_eq!(
            mssql_tail("PRIMARY", "FG", true, "", &one("COLUMNSTORE")),
            ""
        );
    }

    /// 실측한 다섯 상태(비활성, 신뢰 안 됨, 복제 제외) → 문장(T-527 · 조건별 독립 영향).
    #[test]
    fn key_stmts_reproduce_sql_server_states() {
        let f = |st: &str| key_stmts("dbo.T", "FK1", "FOREIGN KEY (a) REFERENCES dbo.P (id)", st);
        // (0,0,0) = 종전 문장 그대로 · 인라인 가능.
        assert_eq!(
            f(""),
            (
                true,
                "ALTER TABLE dbo.T ADD CONSTRAINT FK1 FOREIGN KEY (a) REFERENCES dbo.P (id);\n"
                    .to_string(),
                None
            )
        );
        // (0,1,0) = WITH NOCHECK로만 · 인라인 불가.
        let (inline, add, tail) = f("T");
        assert!(
            !inline
                && add.starts_with("ALTER TABLE dbo.T WITH NOCHECK ADD CONSTRAINT FK1 ")
                && tail.is_none()
        );
        // (1,1,0) = WITH NOCHECK + 뒤에 NOCHECK CONSTRAINT.
        let (inline, add, tail) = f("DT");
        assert!(!inline && add.contains(" WITH NOCHECK ADD "));
        assert_eq!(
            tail.as_deref(),
            Some("ALTER TABLE dbo.T NOCHECK CONSTRAINT FK1;\n")
        );
        // (0,1,1) = 본문의 NOT FOR REPLICATION이면 충분 · 인라인 가능 · WITH NOCHECK 없음.
        let (inline, add, tail) = f("TR");
        assert!(inline && !add.contains("WITH NOCHECK") && tail.is_none());
        // (1,1,1) = 인라인 가능 + 뒤에 NOCHECK CONSTRAINT.
        let (inline, add, tail) = f("DTR");
        assert!(inline && !add.contains("WITH NOCHECK") && tail.is_some());
    }

    #[test]
    fn fk_rules_tail() {
        assert_eq!(fk_rules(Dialect::Mssql, "", ""), "");
        assert_eq!(
            fk_rules(Dialect::Mssql, "CASCADE", ""),
            " ON DELETE CASCADE"
        );
        assert_eq!(
            fk_rules(Dialect::Mysql, "SET NULL", "CASCADE"),
            " ON DELETE SET NULL ON UPDATE CASCADE"
        );
        // Oracle에는 갱신 규칙 문법이 없다.
        assert_eq!(
            fk_rules(Dialect::Oracle, "CASCADE", "CASCADE"),
            " ON DELETE CASCADE"
        );
    }

    /// 바인드 목록 주석(09-28): 등장 순 · 중복 제거 · 문자열/주석/`::` 제외 · 머리/꼬리/둘 다/끔.
    #[test]
    fn bind_note_lists_binds_in_order() {
        use super::{bind_names, with_bind_note, BindNote};
        let sql = "UPDATE t SET a = :A, b = ':X' WHERE id = :ID AND a = :a -- :C\n AND x::int = :B";
        assert_eq!(bind_names(sql), vec!["A", "ID", "B"]);
        let both = with_bind_note(sql, BindNote::Both);
        assert!(both.starts_with("-- Bind variables (3): :A, :ID, :B\n"));
        assert!(both.ends_with("-- End of statement · bind variables (3): :A, :ID, :B\n"));
        assert!(with_bind_note(sql, BindNote::Header).ends_with(":B"));
        assert!(!with_bind_note(sql, BindNote::Tail).starts_with("--"));
        assert_eq!(with_bind_note(sql, BindNote::Off), sql);
        assert_eq!(with_bind_note("SELECT 1", BindNote::Both), "SELECT 1");
        assert_eq!(BindNote::parse("header"), BindNote::Header);
        assert_eq!(BindNote::parse("weird"), BindNote::Both);
    }

    use super::*;

    #[test]
    fn plsql_terminate_splits_spec_and_body_with_blank_line() {
        let spec_body = "\n  CREATE OR REPLACE PACKAGE \"A\".\"P\" AS\n  PROCEDURE x;\nEND P;\n  CREATE OR REPLACE PACKAGE BODY \"A\".\"P\" AS\n  PROCEDURE x IS BEGIN NULL; END;\nEND P;";
        let out = plsql_terminate(spec_body);
        assert_eq!(out.matches("\n/").count(), 2, "{out}");
        assert!(
            out.contains("END P;\n/\n\n  CREATE OR REPLACE PACKAGE BODY"),
            "{out}"
        );
        assert!(out.ends_with("END P;\n/\n"), "{out}");
        // 이미 `/`로 끝난 블록은 그대로.
        let one = plsql_terminate("CREATE OR REPLACE PROCEDURE p AS BEGIN NULL; END;\n/\n");
        assert_eq!(
            one,
            "CREATE OR REPLACE PROCEDURE p AS BEGIN NULL; END;\n/\n"
        );
    }

    fn info(kind: ObjectKind) -> ObjectInfo {
        ObjectInfo {
            db: String::new(),
            schema: "HR".into(),
            name: "EMP".into(),
            kind,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        }
    }

    /// 83 §3 표: 테이블 = DML 넷 + MERGE + DDL · 뷰 = SELECT + DDL · 루틴·패키지 = CALL + DDL · 시퀀스 = SELECT + DDL ·
    /// 하위 항목 = 제약·인덱스·트리거만 DDL · 그 밖 = DDL.
    #[test]
    fn menu_items_follow_the_table() {
        use GenWhat::*;
        assert_eq!(
            gen_whats(Dialect::Oracle, ObjectKind::Table, None),
            vec![Select, Insert, Update, Delete, Merge, Ddl]
        );
        assert_eq!(
            gen_whats(Dialect::Odbc, ObjectKind::Table, None),
            vec![Select, Insert, Update, Delete, Ddl]
        );
        assert_eq!(
            gen_whats(Dialect::Mssql, ObjectKind::View, None),
            vec![Select, Ddl]
        );
        assert_eq!(
            gen_whats(Dialect::Oracle, ObjectKind::Package, None),
            vec![Call, Ddl]
        );
        assert_eq!(
            gen_whats(Dialect::Postgres, ObjectKind::Sequence, None),
            vec![Select, Ddl]
        );
        assert_eq!(
            gen_whats(Dialect::Oracle, ObjectKind::Synonym, None),
            vec![Ddl]
        );
        assert_eq!(
            gen_whats(Dialect::Oracle, ObjectKind::Table, Some(SubKind::Indexes)),
            vec![Ddl]
        );
        assert!(gen_whats(Dialect::Oracle, ObjectKind::Table, Some(SubKind::Columns)).is_empty());
        for w in GenWhat::ALL {
            assert_eq!(GenWhat::parse(w.code()), Some(w));
        }
        assert_eq!(GenWhat::parse("EXEC"), Some(Call));
    }

    /// MERGE 문 모양(방언별) — 키가 없으면 INSERT로 대신하고 주석.
    #[test]
    fn merge_shapes_per_dialect() {
        let names = vec!["ID".to_string(), "NAME".to_string()];
        let binds = vec![":ID".to_string(), ":NAME".to_string()];
        let ora = merge_sql(
            Dialect::Oracle,
            "HR.EMP",
            &names,
            &binds,
            &[0],
            &[1],
            ("t", "s"),
            false,
        );
        assert!(
            ora.contains("MERGE INTO HR.EMP t")
                && ora.contains("FROM DUAL")
                && ora.contains("ON (t.ID = s.ID)")
        );
        assert!(ora.contains("t.NAME = s.NAME") && ora.trim_end().ends_with(';'));
        let pg = merge_sql(
            Dialect::Postgres,
            "hr.emp",
            &names,
            &binds,
            &[0],
            &[1],
            ("t", "s"),
            false,
        );
        assert!(
            pg.contains("MERGE INTO hr.emp AS t")
                && pg.contains("ON t.ID = s.ID")
                && pg.contains("    NAME = s.NAME")
        );
        let lite = merge_sql(
            Dialect::Sqlite,
            "emp",
            &names,
            &binds,
            &[0],
            &[1],
            ("t", "s"),
            false,
        );
        assert!(
            lite.contains("ON CONFLICT (ID) DO UPDATE SET")
                && lite.contains("NAME = excluded.NAME")
        );
        let my = merge_sql(
            Dialect::Mysql,
            "emp",
            &names,
            &binds,
            &[0],
            &[1],
            ("t", "s"),
            false,
        );
        assert!(my.contains("ON DUPLICATE KEY UPDATE") && my.contains("NAME = VALUES(NAME)"));
        // ★ T-327 ⑦ #26: MySQL 8.0.19+ 행 별칭 꼴(`VALUES(c)` 폐기 예고) · MariaDB·구판은 종전 꼴.
        let my8 = merge_sql(
            Dialect::Mysql,
            "emp",
            &names,
            &binds,
            &[0],
            &[1],
            ("t", "s"),
            true,
        );
        assert!(
            my8.contains(") AS s\nON DUPLICATE KEY UPDATE") && my8.contains("NAME = s.NAME"),
            "{my8}"
        );
        assert!(!my8.contains("VALUES(NAME)"));
        assert!(
            mysql_row_alias("8.0.19") && mysql_row_alias("8.4.2-log") && mysql_row_alias("9.1.0")
        );
        assert!(
            !mysql_row_alias("8.0.18")
                && !mysql_row_alias("5.7.44")
                && !mysql_row_alias("11.4.2-MariaDB-ubu2404")
                && !mysql_row_alias("")
        );
        let none = merge_sql(
            Dialect::Oracle,
            "HR.EMP",
            &names,
            &binds,
            &[],
            &[0, 1],
            ("t", "s"),
            false,
        );
        assert!(none.starts_with("-- MERGE needs") && none.contains("INSERT INTO HR.EMP"));
    }

    /// Oracle 패키지 멤버 = CALL만(DDL 없음) · 다른 DBMS·다른 주인은 그대로 없음(10-10).
    #[test]
    fn package_member_offers_call_only() {
        assert_eq!(
            gen_whats(
                Dialect::Oracle,
                ObjectKind::Package,
                Some(SubKind::Procedures)
            ),
            vec![GenWhat::Call]
        );
        assert_eq!(
            gen_whats(
                Dialect::Oracle,
                ObjectKind::Package,
                Some(SubKind::Functions)
            ),
            vec![GenWhat::Call]
        );
        assert!(gen_whats(
            Dialect::Postgres,
            ObjectKind::Package,
            Some(SubKind::Functions)
        )
        .is_empty());
        assert!(gen_whats(
            Dialect::Oracle,
            ObjectKind::Table,
            Some(SubKind::Procedures)
        )
        .is_empty());
    }

    #[test]
    fn spec_title_and_bind_names() {
        let sp = GenSpec {
            owner: info(ObjectKind::Table),
            what: GenWhat::Ddl,
            sub: Some((SubKind::Indexes, "EMP_PK".into())),
            sub_extra: String::new(),
            opts: GenOpts::default(),
        };
        assert_eq!(sp.title(), "EMP.EMP_PK_ddl");
        assert_eq!(
            GenSpec {
                owner: info(ObjectKind::Table),
                what: GenWhat::Select,
                sub: None,
                sub_extra: String::new(),
                opts: GenOpts::default(),
            }
            .title(),
            "EMP_select"
        );
        assert_eq!(bind("Order Date"), ":Order_Date");
        assert_eq!(ident(Dialect::Oracle, "EMP"), "EMP");
        assert_eq!(ident(Dialect::Oracle, "Emp"), "\"Emp\"");
        assert_eq!(ident(Dialect::Postgres, "emp_v2"), "emp_v2");
        assert_eq!(ident(Dialect::Postgres, "Emp"), "\"Emp\"");
        assert_eq!(ident(Dialect::Mssql, "Order Date"), "[Order Date]");
        assert_eq!(qual(Dialect::Oracle, "HR", "EMP"), "HR.EMP");
        assert_eq!(strip_parens("('Y')"), "'Y'");
        assert_eq!(strip_parens("(getdate())"), "getdate()");
        assert_eq!(strip_parens("(a)+(b)"), "(a)+(b)");
        let o =
            GenOpts::default().with_tokens(&["qualified=0".into(), "fk=0".into(), "full=1".into()]);
        assert!(!o.qualified && !o.separate_fk && o.full_ddl && !o.compact);
        // 별칭 토큰(10-15): 기본 = 약어 + 대문자 + 포맷 켬.
        let d = GenOpts::default();
        assert!(!d.alias_letters && d.alias_upper && d.format);
        let o = GenOpts::default().with_tokens(&[
            "alias=letters".into(),
            "upper=0".into(),
            "format=0".into(),
        ]);
        assert!(o.alias_letters && !o.alias_upper && !o.format);
        assert_eq!(
            compact_sql("-- x\n\nCREATE TABLE t (\n    a int,\n    b int\n);\n"),
            "CREATE TABLE t (\n\ta int,\n\tb int\n);\n"
        );
        assert_eq!(oracle_var_type("REF CURSOR"), "REFCURSOR");
        assert_eq!(oracle_var_type("NUMBER"), "NUMBER");
        assert_eq!(oracle_var_type("DATE"), "VARCHAR2(4000)");
    }

    /// ★ 테이블 DDL 본문에 이미 나온 인덱스는 종속 인덱스에서 뺀다(09-30 · PK `USING INDEX "ALCDCM_PG_MSTR_UK01"`).
    #[test]
    fn dependent_index_already_in_table_ddl_is_skipped() {
        let body = "CREATE TABLE \"APPDB\".\"T\" (\"A\" NUMBER) ;\n  CREATE UNIQUE INDEX \"APPDB\".\"T_UK01\" ON \"APPDB\".\"T\" (\"A\") ;\nALTER TABLE \"APPDB\".\"T\" ADD CONSTRAINT \"PK_T\" PRIMARY KEY (\"A\") USING INDEX \"APPDB\".\"T_UK01\" ENABLE;";
        assert!(index_already_in(
            body,
            "CREATE UNIQUE INDEX \"APPDB\".\"T_UK01\" ON \"APPDB\".\"T\" (\"A\")"
        ));
        assert!(!index_already_in(
            body,
            "CREATE INDEX \"APPDB\".\"T_IDX01\" ON \"APPDB\".\"T\" (\"A\")"
        ));
        assert!(index_already_in(
            "create table t (a number); create index t_ix on t (a);",
            "CREATE INDEX T_IX ON T (A)"
        ));
        assert!(!index_already_in(body, "garbage"));
    }

    /// T-528(12-05): MySQL 계열 체크 본문 — 통째로 싸인 식은 그대로 · 아니면 싼다 · 문자열 안의 괄호는 세지 않는다 · NOT ENFORCED.
    #[test]
    fn mysql_check_body_wraps_once() {
        use super::mysql_check_body as b;
        assert_eq!(b("(`qty` > 0)", false), "CHECK (`qty` > 0)");
        assert_eq!(b("`qty` > 0", false), "CHECK (`qty` > 0)");
        assert_eq!(
            b("(`a` > 0) and (`b` > 0)", false),
            "CHECK ((`a` > 0) and (`b` > 0))"
        );
        assert_eq!(
            b("(`note` <> _utf8mb4')(')", true),
            "CHECK (`note` <> _utf8mb4')(') NOT ENFORCED"
        );
        assert_eq!(
            b("(`a` in (1,2))", true),
            "CHECK (`a` in (1,2)) NOT ENFORCED"
        );
    }

    /// T-528 ④(12-05): PostgreSQL 외래 키 정의의 참조 대상을 스키마까지 한정한다 — 맨 이름 · 인용 이름 · 이미 한정된 이름 ·
    /// 외래 키가 아닌 정의 · 가려낼 수 없는 꼴은 그대로.
    #[test]
    fn pg_fk_target_is_schema_qualified() {
        use super::qualify_fk_target as q;
        assert_eq!(
            q(
                "FOREIGN KEY (pid) REFERENCES parent(id) ON DELETE CASCADE",
                "public.parent"
            ),
            "FOREIGN KEY (pid) REFERENCES public.parent(id) ON DELETE CASCADE"
        );
        assert_eq!(
            q(
                "FOREIGN KEY (a) REFERENCES \"My \"\"T\"(id)",
                "s1.\"My \"\"T\""
            ),
            "FOREIGN KEY (a) REFERENCES s1.\"My \"\"T\"(id)"
        );
        assert_eq!(
            q(
                "FOREIGN KEY (a) REFERENCES other.parent(id)",
                "other.parent"
            ),
            "FOREIGN KEY (a) REFERENCES other.parent(id)"
        );
        assert_eq!(
            q("FOREIGN KEY (a) REFERENCES p (id)", "public.p"),
            "FOREIGN KEY (a) REFERENCES public.p (id)"
        );
        assert_eq!(q("CHECK (a > 0)", ""), "CHECK (a > 0)");
        assert_eq!(
            q("CHECK (note <> ' REFERENCES x(')", ""),
            "CHECK (note <> ' REFERENCES x(')"
        );
        assert_eq!(
            q("FOREIGN KEY (a) REFERENCES \"broken", "s.t"),
            "FOREIGN KEY (a) REFERENCES \"broken"
        );
    }

    /// T-528(12-05): 생성(계산) 컬럼의 컬럼 줄 꼬리 — PostgreSQL은 타입 + `GENERATED ALWAYS AS (식) STORED|VIRTUAL`(+ NOT NULL) ·
    /// SQL Server는 타입 없이 `AS 식`(+ PERSISTED · PERSISTED NOT NULL).
    #[test]
    fn computed_column_tail_per_dialect() {
        use super::{computed_column_tail as t, Dialect};
        assert_eq!(
            t(Dialect::Postgres, "integer", true, "(a * 2)", "s"),
            "integer GENERATED ALWAYS AS ((a * 2)) STORED"
        );
        assert_eq!(
            t(Dialect::Postgres, "numeric(10,2)", false, " a + 1 ", "v"),
            "numeric(10,2) GENERATED ALWAYS AS (a + 1) VIRTUAL NOT NULL"
        );
        assert_eq!(
            t(Dialect::Mssql, "int", true, "([a]*(2))", ""),
            "AS ([a]*(2))"
        );
        assert_eq!(
            t(Dialect::Mssql, "int", true, "([a]+(1))", "p"),
            "AS ([a]+(1)) PERSISTED"
        );
        assert_eq!(
            t(Dialect::Mssql, "int", false, "([a]+(1))", "pn"),
            "AS ([a]+(1)) PERSISTED NOT NULL"
        );
    }

    /// T-528 ⑤: 자동 증가 절 — PostgreSQL은 ALWAYS/BY DEFAULT · 시작·증분이 1·1이면 괄호 없음 · SQL Server는 `IDENTITY(seed,incr)`.
    #[test]
    fn identity_clause_per_dialect() {
        use super::{identity_clause, Dialect};
        let pg = |k, s, i| identity_clause(Dialect::Postgres, k, s, i);
        assert_eq!(
            pg("a", "1", "1").as_deref(),
            Some("GENERATED ALWAYS AS IDENTITY")
        );
        assert_eq!(
            pg("d", "100", "5").as_deref(),
            Some("GENERATED BY DEFAULT AS IDENTITY (START WITH 100 INCREMENT BY 5)")
        );
        // 시퀀스 값을 읽지 못했으면(빈 글) 괄호 없이.
        assert_eq!(
            pg("d", "", "").as_deref(),
            Some("GENERATED BY DEFAULT AS IDENTITY")
        );
        assert_eq!(
            pg("a", "1", "-1").as_deref(),
            Some("GENERATED ALWAYS AS IDENTITY (START WITH 1 INCREMENT BY -1)")
        );
        assert_eq!(pg("", "1", "1"), None);
        let ms = |s, i| identity_clause(Dialect::Mssql, "", s, i);
        assert_eq!(ms("1", "1").as_deref(), Some("IDENTITY(1,1)"));
        assert_eq!(ms("1000", "10").as_deref(), Some("IDENTITY(1000,10)"));
        // 숫자가 아닌 글은 DDL에 넣지 않는다.
        assert_eq!(ms("1; DROP", "x").as_deref(), Some("IDENTITY(1,1)"));
        assert_eq!(identity_clause(Dialect::Oracle, "a", "1", "1"), None);
    }

    /// T-528: MySQL 계열 서버 정의의 머리 이름만 한정한다 — 본문(자동 증가 · 코멘트 · 저장 옵션)은 그대로 · 백틱 든 이름 · 뷰는 None.
    #[test]
    fn mariadb_sequence_head_is_qualified() {
        use super::mariadb_qualify_sequence;
        assert_eq!(
            mariadb_qualify_sequence(
                "CREATE SEQUENCE `s` start with 5 minvalue 1 maxvalue 9223372036854775806 increment by 2 cache 10 nocycle ENGINE=InnoDB",
                "`db`.`s`"
            )
            .as_deref(),
            Some("CREATE SEQUENCE `db`.`s` start with 5 minvalue 1 maxvalue 9223372036854775806 increment by 2 cache 10 nocycle ENGINE=InnoDB;\n")
        );
        assert_eq!(
            mariadb_qualify_sequence("CREATE SEQUENCE `a``b` start with 1", "`db`.`a``b`")
                .as_deref(),
            Some("CREATE SEQUENCE `db`.`a``b` start with 1;\n")
        );
        assert!(mariadb_qualify_sequence("CREATE TABLE `t` (x int)", "`db`.`t`").is_none());
        assert!(mariadb_qualify_sequence("", "`db`.`s`").is_none());
    }

    #[test]
    fn mysql_show_create_head_is_qualified() {
        use super::mysql_qualify_create;
        let body = "CREATE TABLE `t` (\n  `id` int NOT NULL AUTO_INCREMENT,\n  PRIMARY KEY (`id`)\n) ENGINE=InnoDB AUTO_INCREMENT=100";
        assert_eq!(
            mysql_qualify_create(body, "`db`.`t`").as_deref(),
            Some("CREATE TABLE `db`.`t` (\n  `id` int NOT NULL AUTO_INCREMENT,\n  PRIMARY KEY (`id`)\n) ENGINE=InnoDB AUTO_INCREMENT=100;\n")
        );
        assert_eq!(
            mysql_qualify_create("CREATE TABLE `a``b` (\n  `x` int\n)", "`db`.`a``b`").as_deref(),
            Some("CREATE TABLE `db`.`a``b` (\n  `x` int\n);\n")
        );
        assert!(mysql_qualify_create(
            "CREATE ALGORITHM=UNDEFINED VIEW `v` AS select 1",
            "`db`.`v`"
        )
        .is_none());
        assert!(mysql_qualify_create("", "`db`.`t`").is_none());
    }

    /// T-528 ⑤: MySQL 계열 = 자동 증가가 빠졌다는 주석 줄(없으면 빈 글).
    #[test]
    fn auto_increment_note_lists_columns() {
        use super::auto_increment_note;
        assert_eq!(auto_increment_note(&[]), "");
        let n = auto_increment_note(&["id".to_string()]);
        assert!(
            n.starts_with("-- NOTE: AUTO_INCREMENT")
                && n.contains("(column: id)")
                && n.ends_with('\n'),
            "{n}"
        );
    }
}
