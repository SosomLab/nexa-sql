//! 테이블 구조 편집의 핵심(docs/119 · 의존 0 · 순수) — 모델 [`Table`] → 차이 [`diff`] → 방언별 문장 계획 [`plan`].
//!
//! 흐름 = 원본 모델(서버에서 읽은 것)과 편집 모델(화면이 고친 것)을 비교해 [`Change`] 목록을 만들고, 방언 규칙에 따라
//! 실행 순서가 정해진 [`Stmt`] 목록으로 푼다. 방언이 못 하는 변경(SQLite의 타입 변경 · MySQL 밖의 컬럼 순서)은 문장을 만들지
//! 않고 [`Blocked`]로 돌려준다 — **테이블 재생성(drop-recreate)은 하지 않는다**(D-318 · 데이터 보호 불변식의 DDL 판).
//! 편집 모델의 각 항목은 `origin`(원본에서의 이름)으로 원본과 이어진다: `None` = 새 항목 · 이름이 달라졌으면 이름 바꾸기.

mod caps;
pub mod rebuild;
mod render;
#[cfg(test)]
mod tests;

pub use caps::{
    caps, DdlCaps, EditKind, OptChange, OptInput, OptKey, OptSpec, PartCaps, ViewCaps, ViewRename,
};
pub use render::{create_sequence, sequence_plan, view_plan};

pub use render::{
    create_table, fold_new_name, ident, index_name, qualified, script, type_names,
    INDEX_NAME_TEMPLATE,
};

/// 이 크레이트가 문장을 만들 수 있는 방언(그 밖 = 호스트가 편집기를 읽기 전용으로 연다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Oracle,
    Postgres,
    Mssql,
    Mysql,
    Sqlite,
}

/// 컬럼 하나. `data_type` = 방언 글 그대로(`VARCHAR2(20)` · `numeric(10,2)`). `default` = 식(빈 값 = 없음).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default: String,
    pub comment: String,
    /// 원본에서의 이름(`None` = 새 컬럼).
    pub origin: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyKind {
    #[default]
    Primary,
    Unique,
    Foreign,
    Check,
}

/// 제약 하나. 외래 키 = `ref_table`(스키마 포함 가능 · `스키마.이름`)·`ref_cols`·`on_delete`(빈 값 = 기본) · 체크 = `check` 식.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub kind: KeyKind,
    pub cols: Vec<String>,
    pub ref_table: String,
    pub ref_cols: Vec<String>,
    pub on_delete: String,
    /// 외래 키의 갱신 규칙(빈 값 = 기본 · Oracle에는 없다).
    pub on_update: String,
    pub check: String,
    pub origin: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    pub name: String,
    pub unique: bool,
    pub cols: Vec<String>,
    pub origin: Option<String>,
    /// 인덱스 코멘트(빈 값 = 없음 · PostgreSQL · SQL Server · MySQL 계열 — Oracle · SQLite에는 없다 · T-525 12-02).
    pub comment: String,
    /// 방언별 옵션 글(빈 값 = 없음 · T-525 12-03) — 정규 꼴 `[CLUSTERED] [USING 메서드] [INCLUDE (a, b)] [WHERE 조건]`
    /// ([`normalize_index_options`]). PostgreSQL = 메서드 · 포함 컬럼 · 조건 / SQL Server = CLUSTERED · 포함 컬럼 · 조건.
    pub options: String,
}

/// 인덱스 옵션 글을 푼 것([`parse_index_options`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexOptions {
    pub clustered: bool,
    /// 접근 메서드(소문자 · 빈 값 = 기본).
    pub method: String,
    /// 포함 컬럼(키가 아닌 컬럼 · 이름 그대로).
    pub include: Vec<String>,
    /// 부분(필터) 인덱스의 조건 — 서버가 준 글 그대로(뒤따르는 글 전부).
    pub filter: String,
}

impl IndexOptions {
    /// 정규 꼴 글(빈 옵션 = 빈 글).
    #[must_use]
    pub fn text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.clustered {
            parts.push("CLUSTERED".into());
        }
        if !self.method.is_empty() {
            parts.push(format!("USING {}", self.method));
        }
        if !self.include.is_empty() {
            parts.push(format!("INCLUDE ({})", self.include.join(", ")));
        }
        if !self.filter.is_empty() {
            parts.push(format!("WHERE {}", self.filter));
        }
        parts.join(" ")
    }
}

/// 옵션 글 → 조각. 낱말은 대소문자를 가리지 않고 순서도 자유지만 `WHERE` 뒤는 전부 조건이다. 모르는 낱말 · 닫히지 않은 괄호 ·
/// 같은 절 두 번 = `None`. 순수.
#[must_use]
pub fn parse_index_options(text: &str) -> Option<IndexOptions> {
    fn kw<'a>(s: &'a str, word: &str) -> Option<&'a str> {
        let head = s.get(..word.len())?;
        if !head.eq_ignore_ascii_case(word) {
            return None;
        }
        let rest = &s[word.len()..];
        match rest.chars().next() {
            Some(c) if c.is_alphanumeric() || c == '_' => None,
            _ => Some(rest.trim_start()),
        }
    }
    let mut o = IndexOptions::default();
    let mut rest = text.trim();
    while !rest.is_empty() {
        if let Some(r) = kw(rest, "CLUSTERED") {
            if o.clustered {
                return None;
            }
            o.clustered = true;
            rest = r;
        } else if let Some(r) = kw(rest, "USING") {
            let end = r
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(r.len());
            if end == 0 || !o.method.is_empty() {
                return None;
            }
            o.method = r[..end].to_ascii_lowercase();
            rest = r[end..].trim_start();
        } else if let Some(r) = kw(rest, "INCLUDE") {
            let inner = r.strip_prefix('(')?;
            let close = inner.find(')')?;
            let cols: Vec<String> = inner[..close]
                .split(',')
                .map(|c| c.trim().to_string())
                .collect();
            if !o.include.is_empty() || cols.iter().any(|c| c.is_empty() || c.contains('(')) {
                return None;
            }
            o.include = cols;
            rest = inner[close + 1..].trim_start();
        } else {
            // 남은 것은 `WHERE 조건`뿐이다(모르는 낱말 · 빈 조건 = 풀지 못함) — 뒤따르는 글 전부가 조건.
            let r = kw(rest, "WHERE").filter(|r| !r.is_empty())?;
            o.filter = r.trim_end().to_string();
            rest = "";
        }
    }
    Some(o)
}

/// 옵션 글을 그 방언이 받는 것만으로 정규화한다 — 못 받는 절이 있거나 풀 수 없으면 `None`(편집기가 입력을 거절한다).
/// PostgreSQL = `USING` · `INCLUDE` · `WHERE` / SQL Server = `CLUSTERED` · `INCLUDE` · `WHERE` / 그 밖 = 빈 글만. 순수.
#[must_use]
pub fn normalize_index_options(d: Dialect, text: &str) -> Option<String> {
    let o = parse_index_options(text)?;
    let ok = match d {
        Dialect::Postgres => !o.clustered,
        Dialect::Mssql => o.method.is_empty(),
        _ => o == IndexOptions::default(),
    };
    ok.then(|| o.text())
}

/// ★ 옵션 글 안의 컬럼 이름을 옮긴다(T-525 · 12-04 — 컬럼 이름을 바꾸면 포함 컬럼 · 조건 글도 따라간다). `map(옛 이름)` = 새 이름
/// (`None` = 그대로). 포함 컬럼 = 항목이 이름과 정확히 같을 때 · 조건 = 식별자 낱말만(문자열 리터럴 · `::타입` · 함수 이름 `f(`는
/// 건드리지 않는다 · 인용된 이름은 같은 인용으로 · 맨 이름은 소문자 단순 이름이면 그대로, 아니면 `"…"`로). 풀 수 없는 글은 그대로
/// 돌려준다. 편집기의 이름 변경과 [`diff`]가 **같은 함수**를 쓴다(이름만 바뀐 인덱스를 다시 만들지 않게). 순수.
#[must_use]
pub fn rename_index_option_columns(text: &str, map: &dyn Fn(&str) -> Option<String>) -> String {
    let Some(mut o) = parse_index_options(text) else {
        return text.to_string();
    };
    for c in &mut o.include {
        if let Some(n) = map(c) {
            *c = n;
        }
    }
    o.filter = rename_in_expr(&o.filter, map);
    o.text()
}

/// 조건 식 글의 식별자 낱말을 옮긴다([`rename_index_option_columns`]의 조건 몫). 순수.
fn rename_in_expr(expr: &str, map: &dyn Fn(&str) -> Option<String>) -> String {
    fn bare_ok(n: &str) -> bool {
        let mut cs = n.chars();
        cs.next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
            && cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    }
    let cs: Vec<char> = expr.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    // 식별자 뒤가 `(`면 함수 이름이다(빈칸 건너).
    let call_follows = |mut j: usize| {
        while cs.get(j).is_some_and(|c| c.is_whitespace()) {
            j += 1;
        }
        cs.get(j) == Some(&'(')
    };
    let mut out = String::with_capacity(expr.len());
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        // `::타입`(PostgreSQL 형 변환) 바로 뒤의 낱말은 타입 이름이다.
        let after_cast = i >= 2 && cs[i - 1] == ':' && cs[i - 2] == ':';
        // `[`가 인용 이름의 시작인가(SQL Server) — 식 뒤에 붙은 `a[1]` · `ARRAY[…]` · `text[]`는 첨자다.
        let bracket_ident =
            c == '[' && !(i > 0 && (word(cs[i - 1]) || matches!(cs[i - 1], ']' | ')' | '"')));
        if c == '\'' {
            // 문자열 리터럴(`''` = 따옴표 하나) — 그대로.
            let st = i;
            i += 1;
            while i < cs.len() {
                if cs[i] == '\'' {
                    if cs.get(i + 1) == Some(&'\'') {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.extend(&cs[st..i.min(cs.len())]);
        } else if c == '"' || c == '`' || bracket_ident {
            let close = if c == '[' { ']' } else { c };
            let st = i;
            let mut name = String::new();
            let mut closed = false;
            i += 1;
            while i < cs.len() {
                if cs[i] == close {
                    if cs.get(i + 1) == Some(&close) {
                        name.push(close);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                name.push(cs[i]);
                i += 1;
            }
            match map(&name).filter(|_| closed && !after_cast && !call_follows(i)) {
                Some(n) => {
                    out.push(c);
                    out.push_str(&n.replace(close, &format!("{close}{close}")));
                    out.push(close);
                }
                None => out.extend(&cs[st..i]),
            }
        } else if c.is_alphabetic() || c == '_' {
            let st = i;
            while i < cs.len() && word(cs[i]) {
                i += 1;
            }
            let name: String = cs[st..i].iter().collect();
            match map(&name).filter(|_| !after_cast && !call_follows(i)) {
                Some(n) if bare_ok(&n) => out.push_str(&n),
                Some(n) => {
                    out.push('"');
                    out.push_str(&n.replace('"', "\"\""));
                    out.push('"');
                }
                None => out.push_str(&name),
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub schema: String,
    pub name: String,
    pub comment: String,
    pub columns: Vec<Column>,
    pub keys: Vec<Key>,
    pub indexes: Vec<Index>,
    /// 테이블 수준 저장 옵션(132 §4 · 서버에서 읽은 것만 — 읽지 않은 옵션은 문장에 싣지 않는다).
    pub options: Vec<TableOption>,
    /// 파티션 목록(132 §7 · 방식과 키는 옵션 [`OptKey::PartitionBy`]) — 파티션 테이블이 아니면 비어 있다.
    pub partitions: Vec<Partition>,
}

/// 파티션 하나. `bound` = 경계 절을 **글 그대로**(`VALUES LESS THAN (2020)` · `FOR VALUES FROM (1) TO (10)` · 해시 = 빈 글) —
/// 해석하지 않는다(서버가 돌려준 식 · 사용자가 친 식).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Partition {
    pub name: String,
    pub bound: String,
    /// 원본에서의 이름(`None` = 새 파티션).
    pub origin: Option<String>,
}

/// 저장 옵션 하나. 값 = 글 그대로(체크 칸은 `"true"` / `"false"` · 빈 글 = 정하지 않음).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableOption {
    pub key: OptKey,
    pub value: String,
}

impl Table {
    /// 그 옵션의 값(없으면 빈 글).
    #[must_use]
    pub fn option(&self, key: OptKey) -> &str {
        self.options
            .iter()
            .find(|o| o.key == key)
            .map_or("", |o| o.value.as_str())
    }

    /// 옵션 값을 넣는다(있으면 바꾸고 없으면 더한다).
    pub fn set_option(&mut self, key: OptKey, value: &str) {
        match self.options.iter_mut().find(|o| o.key == key) {
            Some(o) => o.value = value.to_string(),
            None => self.options.push(TableOption {
                key,
                value: value.to_string(),
            }),
        }
    }

    /// 서버에서 읽은 모델을 편집 시작점으로: 모든 항목의 `origin`을 자기 이름으로 채운 사본.
    #[must_use]
    pub fn editable(&self) -> Table {
        let mut t = self.clone();
        for c in &mut t.columns {
            c.origin = Some(c.name.clone());
        }
        for k in &mut t.keys {
            k.origin = Some(k.name.clone());
        }
        for p in &mut t.partitions {
            p.origin = Some(p.name.clone());
        }
        for i in &mut t.indexes {
            i.origin = Some(i.name.clone());
        }
        t
    }
}

/// 변경 하나. 컬럼 변경은 **편집 뒤 컬럼 전체**(`col`)와 원본 이름(`old_name` · 위험 검사는 적용 전 이름으로 묻는다)을 함께 든다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    RenameTable {
        to: String,
    },
    /// `at_end` = 맨 끝에 더한다(자리 지정이 필요 없다).
    AddColumn {
        col: Column,
        after: Option<String>,
        at_end: bool,
    },
    DropColumn {
        name: String,
        had_default: bool,
    },
    RenameColumn {
        from: String,
        to: String,
    },
    AlterType {
        col: Column,
        old_name: String,
        from: String,
    },
    AlterNull {
        col: Column,
        old_name: String,
    },
    AlterDefault {
        col: Column,
        old_name: String,
        from: String,
    },
    MoveColumn {
        col: Column,
        after: Option<String>,
    },
    ColumnComment {
        col: Column,
        from: String,
    },
    TableComment {
        to: String,
        from: String,
    },
    /// 파티션 추가(132 §7).
    AddPartition(Partition),
    /// 파티션 삭제 — **그 파티션의 행이 전부 사라진다**(위험).
    DropPartition {
        name: String,
    },
    RenamePartition {
        from: String,
        to: String,
    },
    /// 저장 옵션 하나의 값이 달라졌다(132 §4 · 문장은 이 옵션 하나만 싣는다).
    TableOption {
        key: OptKey,
        from: String,
        to: String,
    },
    AddKey(Key),
    DropKey(Key),
    RenameKey {
        key: Key,
        from: String,
    },
    AddIndex(Index),
    DropIndex(Index),
    RenameIndex {
        index: Index,
        from: String,
    },
    /// 인덱스 코멘트만 바뀜(`index` = 편집 뒤 · `from` = 원래 코멘트). 정의가 바뀌어 다시 만드는 인덱스는 `AddIndex`가 코멘트를 싣는다.
    IndexComment {
        index: Index,
        from: String,
    },
}

/// 위험 등급 — 화면의 경고 띠와 2단 확인이 쓴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    /// 데이터에 닿지 않는다.
    Safe,
    /// 기존 데이터 때문에 실패하거나 오래 걸릴 수 있다(NOT NULL 추가 · 타입 변경 · 제약 추가).
    Warn,
    /// 데이터가 사라진다(컬럼 삭제 · 타입 축소).
    Danger,
}

/// 실행할 문장 하나(끝의 `;` 없음 · 한 번에 하나씩 실행).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stmt {
    pub sql: String,
    pub risk: Risk,
}

/// 방언이 못 하는 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// 테이블을 다시 만들어야 한다(이 프로그램은 재생성하지 않는다).
    NeedsRebuild,
    /// 그 방언에 없는 기능(SQLite 코멘트).
    NotSupported,
}

/// 문장으로 풀지 못한 변경(`what` = 대상 이름 · 화면이 사유와 함께 보인다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub what: String,
    pub reason: Reason,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub stmts: Vec<Stmt>,
    pub blocked: Vec<Blocked>,
}

impl Plan {
    /// 가장 높은 위험 등급(문장이 없으면 Safe).
    #[must_use]
    pub fn risk(&self) -> Risk {
        self.stmts
            .iter()
            .map(|s| s.risk)
            .max()
            .unwrap_or(Risk::Safe)
    }
}

/// 적용 전 위험 검사 질의의 종류(결과 = 행 수 하나 · 0이 아니면 경고).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckKind {
    /// NOT NULL로 바꾸려는 컬럼의 NULL 행 수.
    NullRows,
    /// 지우려는 컬럼에 값이 있는 행 수.
    ValueRows,
    /// 기본값 없이 NOT NULL 컬럼을 더하려는 테이블의 행 수.
    TableRows,
    /// PK/유니크로 묶으려는 컬럼 조합의 중복 묶음 수.
    DuplicateKeys,
    /// 지우려는 파티션에 든 행 수(132 §7 — 통계가 아니라 실제 `COUNT(*)`).
    PartitionRows,
    /// 테이블 전체를 다시 쓰는 옵션 변경이 건드리는 행 수(132 §4).
    RewriteRows,
    /// 이름을 바꾸려는 뷰에 기대는 객체 수(132 §6 · T-525 12-08) — 옛 이름으로 부르는 객체는 이름 변경 뒤 깨진다.
    Dependents,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RiskCheck {
    pub kind: CheckKind,
    /// 대상(컬럼 이름 또는 제약 이름).
    pub target: String,
    pub sql: String,
}

/// 타입 글 비교용 정규화(대소문자 · 공백 무시 · **같은 타입의 다른 이름**은 하나로): 서버는 정규 이름(`character varying`)으로
/// 돌려주고 사람은 줄임(`varchar`)으로 친다 — 글자만 견주면 적용이 끝난 컬럼이 "바뀜"으로 남는다(11-27 PostgreSQL 실서버).
#[must_use]
pub fn norm_type(t: &str) -> String {
    let n: String = t
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect();
    let (base, rest) = match n.find('(') {
        Some(i) => n.split_at(i),
        None => (n.as_str(), ""),
    };
    let base = match base {
        "VARCHAR" => "CHARACTERVARYING",
        "CHAR" | "BPCHAR" => "CHARACTER",
        "INT" | "INT4" => "INTEGER",
        "INT8" => "BIGINT",
        "INT2" => "SMALLINT",
        "BOOL" => "BOOLEAN",
        "DECIMAL" | "DEC" => "NUMERIC",
        "FLOAT8" => "DOUBLEPRECISION",
        "FLOAT4" => "REAL",
        "TIMESTAMPTZ" => "TIMESTAMPWITHTIMEZONE",
        "TIMESTAMPWITHOUTTIMEZONE" => "TIMESTAMP",
        "TIMETZ" => "TIMEWITHTIMEZONE",
        "TIMEWITHOUTTIMEZONE" => "TIME",
        other => other,
    };
    format!("{base}{rest}")
}

/// `이름(숫자[,숫자])` 꼴에서 (이름, 첫 숫자) — 길이 축소 판정용.
fn type_len(t: &str) -> (String, Option<u64>) {
    let n = norm_type(t);
    match n.split_once('(') {
        Some((base, rest)) => {
            let first: String = rest.chars().take_while(char::is_ascii_digit).collect();
            (base.to_string(), first.parse().ok())
        }
        None => (n, None),
    }
}

/// 타입 변경의 위험: 같은 타입에서 길이가 줄면 Danger · 그 밖의 변경은 Warn.
#[must_use]
pub fn type_change_risk(from: &str, to: &str) -> Risk {
    let (fb, fl) = type_len(from);
    let (tb, tl) = type_len(to);
    match (fl, tl) {
        (Some(a), Some(b)) if fb == tb && b < a => Risk::Danger,
        _ => Risk::Warn,
    }
}

/// 가장 긴 증가 부분열의 원소 자리(순서가 유지된 컬럼 = 옮길 필요 없는 컬럼).
fn lis_keep(seq: &[usize]) -> Vec<bool> {
    let n = seq.len();
    let mut len = vec![1usize; n];
    let mut prev = vec![usize::MAX; n];
    for i in 0..n {
        for j in 0..i {
            if seq[j] < seq[i] && len[j] + 1 > len[i] {
                len[i] = len[j] + 1;
                prev[i] = j;
            }
        }
    }
    let mut keep = vec![false; n];
    if let Some(mut i) = (0..n).max_by_key(|&i| (len[i], std::cmp::Reverse(i))) {
        loop {
            keep[i] = true;
            if prev[i] == usize::MAX {
                break;
            }
            i = prev[i];
        }
    }
    keep
}

/// 옵션 값 비교 — 앞뒤 공백 · 대소문자는 무시한다(서버는 `InnoDB`로 돌려주고 사람은 `innodb`로 친다).
fn opt_eq(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// 원본 ↔ 편집 모델의 차이. 순서는 뜻이 없다(실행 순서는 [`plan`]이 정한다).
#[must_use]
pub fn diff(orig: &Table, edit: &Table) -> Vec<Change> {
    let mut out = Vec::new();
    // ── 컬럼
    let ocol = |name: &str| orig.columns.iter().position(|c| c.name == name);
    for o in &orig.columns {
        if !edit
            .columns
            .iter()
            .any(|c| c.origin.as_deref() == Some(o.name.as_str()))
        {
            out.push(Change::DropColumn {
                name: o.name.clone(),
                had_default: !o.default.trim().is_empty(),
            });
        }
    }
    let mut survivors: Vec<(usize, usize)> = Vec::new(); // (편집 자리, 원본 자리)
    for (ei, c) in edit.columns.iter().enumerate() {
        let after = ei.checked_sub(1).map(|p| edit.columns[p].name.clone());
        let Some(oi) = c.origin.as_deref().and_then(ocol) else {
            out.push(Change::AddColumn {
                col: c.clone(),
                after,
                at_end: ei + 1 == edit.columns.len(),
            });
            continue;
        };
        survivors.push((ei, oi));
        let o = &orig.columns[oi];
        if o.name != c.name {
            out.push(Change::RenameColumn {
                from: o.name.clone(),
                to: c.name.clone(),
            });
        }
        if norm_type(&o.data_type) != norm_type(&c.data_type) {
            out.push(Change::AlterType {
                col: c.clone(),
                old_name: o.name.clone(),
                from: o.data_type.clone(),
            });
        }
        if o.nullable != c.nullable {
            out.push(Change::AlterNull {
                col: c.clone(),
                old_name: o.name.clone(),
            });
        }
        if o.default.trim() != c.default.trim() {
            out.push(Change::AlterDefault {
                col: c.clone(),
                old_name: o.name.clone(),
                from: o.default.clone(),
            });
        }
        if o.comment != c.comment {
            out.push(Change::ColumnComment {
                col: c.clone(),
                from: o.comment.clone(),
            });
        }
    }
    // 순서: 남은 컬럼의 원본 자리 수열에서 증가 부분열 밖의 것만 옮긴다.
    let seq: Vec<usize> = survivors.iter().map(|&(_, oi)| oi).collect();
    for (k, keep) in lis_keep(&seq).into_iter().enumerate() {
        if !keep {
            let ei = survivors[k].0;
            out.push(Change::MoveColumn {
                col: edit.columns[ei].clone(),
                after: ei.checked_sub(1).map(|p| edit.columns[p].name.clone()),
            });
        }
    }
    // ── 제약
    for o in &orig.keys {
        if !edit
            .keys
            .iter()
            .any(|k| k.origin.as_deref() == Some(o.name.as_str()))
        {
            out.push(Change::DropKey(o.clone()));
        }
    }
    for k in &edit.keys {
        let o = k
            .origin
            .as_deref()
            .and_then(|n| orig.keys.iter().find(|o| o.name == n));
        match o {
            None => out.push(Change::AddKey(k.clone())),
            Some(o) => {
                // 원본의 컬럼 이름을 편집 뒤 이름으로 옮겨 비교한다(컬럼 이름만 바뀐 제약은 그대로다).
                let same = o.kind == k.kind
                    && renamed(&o.cols, orig, edit) == k.cols
                    && o.ref_table == k.ref_table
                    && o.ref_cols == k.ref_cols
                    && o.on_delete.eq_ignore_ascii_case(&k.on_delete)
                    && o.on_update.eq_ignore_ascii_case(&k.on_update)
                    && renamed_check(&o.check, edit) == k.check.trim();
                if !same {
                    out.push(Change::DropKey(o.clone()));
                    out.push(Change::AddKey(k.clone()));
                } else if o.name != k.name {
                    out.push(Change::RenameKey {
                        key: k.clone(),
                        from: o.name.clone(),
                    });
                }
            }
        }
    }
    // ── 인덱스
    for o in &orig.indexes {
        if !edit
            .indexes
            .iter()
            .any(|i| i.origin.as_deref() == Some(o.name.as_str()))
        {
            out.push(Change::DropIndex(o.clone()));
        }
    }
    for i in &edit.indexes {
        let o = i
            .origin
            .as_deref()
            .and_then(|n| orig.indexes.iter().find(|o| o.name == n));
        match o {
            None => out.push(Change::AddIndex(i.clone())),
            Some(o) => {
                if o.unique != i.unique
                    || renamed(&o.cols, orig, edit) != i.cols
                    || renamed_options(&o.options, edit) != i.options
                {
                    out.push(Change::DropIndex(o.clone()));
                    out.push(Change::AddIndex(i.clone()));
                } else {
                    if o.name != i.name {
                        out.push(Change::RenameIndex {
                            index: i.clone(),
                            from: o.name.clone(),
                        });
                    }
                    if o.comment != i.comment {
                        out.push(Change::IndexComment {
                            index: i.clone(),
                            from: o.comment.clone(),
                        });
                    }
                }
            }
        }
    }
    if orig.comment != edit.comment {
        out.push(Change::TableComment {
            to: edit.comment.clone(),
            from: orig.comment.clone(),
        });
    }
    // ── 파티션(이름으로 잇는다 · 기존 파티션의 경계는 바꾸지 못한다 — 화면이 잠근다).
    for o in &orig.partitions {
        if !edit
            .partitions
            .iter()
            .any(|p| p.origin.as_deref() == Some(o.name.as_str()))
        {
            out.push(Change::DropPartition {
                name: o.name.clone(),
            });
        }
    }
    for p in &edit.partitions {
        match p
            .origin
            .as_deref()
            .filter(|n| orig.partitions.iter().any(|o| o.name == *n))
        {
            None => out.push(Change::AddPartition(p.clone())),
            Some(from) if from != p.name => out.push(Change::RenamePartition {
                from: from.to_string(),
                to: p.name.clone(),
            }),
            Some(_) => {}
        }
    }
    // ── 저장 옵션(편집 모델에 있는 열쇠만 본다 — 화면에 없는 옵션은 건드리지 않는다).
    for o in &edit.options {
        let from = orig.option(o.key);
        if !opt_eq(from, &o.value) {
            out.push(Change::TableOption {
                key: o.key,
                from: from.to_string(),
                to: o.value.clone(),
            });
        }
    }
    if orig.name != edit.name {
        out.push(Change::RenameTable {
            to: edit.name.clone(),
        });
    }
    out
}

/// 원본 컬럼 이름 목록을 편집 뒤 이름으로(지워진 컬럼은 원래 이름 그대로 남긴다 = 달라진 것으로 판정된다).
fn renamed(cols: &[String], orig: &Table, edit: &Table) -> Vec<String> {
    let _ = orig;
    cols.iter()
        .map(|c| {
            // 인덱스 컬럼 항목은 `이름 [COLLATE 콜레이션] [DESC]`일 수 있다 — 이름만 옮기고 꼬리는 그대로.
            let (name, coll, desc) = split_index_col(c);
            let now = edit
                .columns
                .iter()
                .find(|e| e.origin.as_deref() == Some(name))
                .map_or(name, |e| e.name.as_str());
            index_col(now, coll, desc)
        })
        .collect()
}

/// 원본 체크 제약의 식을 편집 뒤 컬럼 이름으로(이름만 바뀐 컬럼 = 제약 변경 아님 · T-525 12-05).
fn renamed_check(check: &str, edit: &Table) -> String {
    let check = check.trim();
    if check.is_empty() {
        return String::new();
    }
    rename_in_expr(check, &|old| {
        edit.columns
            .iter()
            .find(|e| e.origin.as_deref() == Some(old) && e.name != old)
            .map(|e| e.name.clone())
    })
}

/// 원본 인덱스의 옵션 글을 편집 뒤 컬럼 이름으로(이름만 바뀐 컬럼 = 옵션 변경 아님 · T-525 12-04).
fn renamed_options(options: &str, edit: &Table) -> String {
    if options.is_empty() {
        return String::new();
    }
    rename_index_option_columns(options, &|old| {
        edit.columns
            .iter()
            .find(|e| e.origin.as_deref() == Some(old) && e.name != old)
            .map(|e| e.name.clone())
    })
}

/// ★ 인덱스 컬럼 항목의 정렬 꼬리(T-525 · 11-29): 모델의 `Index.cols` 한 항목은 `이름`(오름차순) 또는 `이름 DESC`(내림차순 ·
/// 정확히 이 꼴 = 한 칸 + 대문자)다 → (이름, 내림차순인가). 순수.
#[must_use]
pub fn split_order(col: &str) -> (&str, bool) {
    match col.strip_suffix(" DESC") {
        Some(name) if !name.is_empty() => (name, true),
        _ => (col, false),
    }
}

/// (이름, 내림차순) → 모델 항목. 순수.
#[must_use]
pub fn with_order(name: &str, desc: bool) -> String {
    if desc {
        format!("{name} DESC")
    } else {
        name.to_string()
    }
}

/// ★ 인덱스 컬럼 항목 전체(T-525 · 12-01 콜레이션): `이름` · `이름 DESC` · `이름 COLLATE 콜레이션` · `이름 COLLATE 콜레이션 DESC`
/// (정확히 이 꼴 = 한 칸씩 · 대문자 낱말 · 콜레이션 이름에 빈칸 없음) → (이름, 콜레이션, 내림차순인가). 순수.
#[must_use]
pub fn split_index_col(col: &str) -> (&str, Option<&str>, bool) {
    let (rest, desc) = split_order(col);
    match rest.rsplit_once(" COLLATE ") {
        Some((name, coll))
            if !name.is_empty() && !coll.is_empty() && !coll.contains(char::is_whitespace) =>
        {
            (name, Some(coll), desc)
        }
        _ => (rest, None, desc),
    }
}

/// (이름, 콜레이션, 내림차순) → 모델 항목. 순수.
#[must_use]
pub fn index_col(name: &str, coll: Option<&str>, desc: bool) -> String {
    match coll.filter(|c| !c.is_empty()) {
        Some(c) => with_order(&format!("{name} COLLATE {c}"), desc),
        None => with_order(name, desc),
    }
}

/// 변경 목록 → 실행 순서가 정해진 문장 계획. `orig` = 적용 전 테이블(스키마·이름 · 원본 코멘트 유무 판정).
///
/// 순서 = 제약·인덱스 삭제(외래 키 먼저) → 컬럼 이름 → 컬럼 추가 → 타입·NULL·기본값 → 컬럼 삭제 → 순서 → 제약 이름·추가(외래 키
/// 마지막) → 인덱스 → 코멘트 → 테이블 이름. 이름 바꾸기 뒤의 문장은 새 컬럼 이름을 쓴다.
#[must_use]
pub fn plan(d: Dialect, orig: &Table, changes: &[Change]) -> Plan {
    plan_keeping(d, orig, changes, &[])
}

/// [`plan`] + **다시 만들면 안 되는 제약 이름들**(`keep` · 원본 이름): 편집기가 그 속성(비활성 · 신뢰 안 됨 · `NOT FOR REPLICATION` …)을
/// 보존하지 못해 잠근 제약은, 컬럼 이름 변경 때문에라도 자동으로 지우고 다시 만들지 않는다(조용히 속성을 잃지 않게 — 그 경우
/// 서버가 이름 변경을 거절하고 사용자가 원인을 본다).
#[must_use]
pub fn plan_keeping(d: Dialect, orig: &Table, changes: &[Change], keep: &[String]) -> Plan {
    match recreate_around_rename(d, orig, changes, keep) {
        Some(fixed) => render::plan(d, orig, &fixed),
        None => render::plan(d, orig, changes),
    }
}

/// 식 글(체크 제약 · 필터 조건) 안의 컬럼 이름을 옮긴다 — [`rename_index_option_columns`]의 조건 몫과 같은 규칙(식별자 낱말만 ·
/// 문자열 리터럴 · `::타입` · 함수 이름은 그대로). 편집기의 이름 변경과 [`diff`]가 같은 함수를 쓴다. 순수.
#[must_use]
pub fn rename_expr_columns(expr: &str, map: &dyn Fn(&str) -> Option<String>) -> String {
    rename_in_expr(expr, map)
}

/// ★ SQL Server: 필터(부분) 인덱스의 **조건이 쓰는 컬럼**은 이름을 바꿀 수 없다(`sp_rename` → Msg 5074 "The index … is dependent on
/// column …" · 12-04 실서버 확인 — 포함 컬럼은 된다) → 그런 인덱스를 이름 바꾸기 앞에서 지우고 뒤에서 새 이름으로 다시 만든다.
/// 이미 다시 만드는 인덱스는 그대로 · 이름 · 코멘트만 바뀌던 인덱스는 그 변경을 다시 만들기에 싣는다.
/// ★ **체크 제약**도 같다(12-05 실서버 확인 = 식이 쓰는 컬럼의 `sp_rename`이 거절돼 적용이 실패했다) → 식이 그 컬럼을 쓰는 체크 제약을
/// 앞에서 지우고 뒤에서 새 이름의 식으로 다시 만든다 · `keep`에 든 제약(편집기가 속성을 보존하지 못해 잠근 것)은 건드리지 않는다.
/// 해당 없으면 `None`. 순수.
fn recreate_around_rename(
    d: Dialect,
    orig: &Table,
    changes: &[Change],
    keep: &[String],
) -> Option<Vec<Change>> {
    // ★ MySQL도 체크 제약이 쓰는 컬럼의 이름 변경을 거절한다(#3959 "Check constraint … uses column …, hence column cannot be dropped or
    //   renamed" · MySQL 8.4 실서버 12-05) — MariaDB 11.4는 받아서 식까지 고치지만 두 서버를 가를 수 없어 같은 문장을 낸다(유효하다).
    //   필터 인덱스 보정은 SQL Server만.
    // ★ Oracle(12-05 실서버 19c 확인): **내림차순(`DESC`) 인덱스 컬럼**은 서버가 숨은 함수 기반 컬럼으로 만들고, 그 컬럼의 이름 변경을
    //   `ORA-00900`으로 거절한다(보통 인덱스 · 체크 제약 · 가상 컬럼이 쓰는 컬럼은 받는다 · 체크 제약 식은 서버가 따라 고친다) →
    //   그런 인덱스만 앞에서 지우고 뒤에서 새 이름으로 다시 만든다. 체크 제약 보정은 하지 않는다.
    if !matches!(d, Dialect::Mssql | Dialect::Mysql | Dialect::Oracle) {
        return None;
    }
    let renames: Vec<(&str, &str)> = changes
        .iter()
        .filter_map(|c| match c {
            Change::RenameColumn { from, to } => Some((from.as_str(), to.as_str())),
            _ => None,
        })
        .collect();
    if renames.is_empty() {
        return None;
    }
    let map = |old: &str| {
        renames
            .iter()
            .find(|(f, _)| *f == old)
            .map(|(_, t)| (*t).to_string())
    };
    let mut out = changes.to_vec();
    let mut touched = false;
    let no_indexes: Vec<Index> = Vec::new();
    for o in if matches!(d, Dialect::Mssql | Dialect::Oracle) {
        &orig.indexes
    } else {
        &no_indexes
    } {
        let hit = if d == Dialect::Oracle {
            o.cols.iter().any(|c| {
                let (n, _, desc) = split_index_col(c);
                desc && map(n).is_some()
            })
        } else {
            let filter = parse_index_options(&o.options)
                .map(|p| p.filter)
                .unwrap_or_default();
            !filter.is_empty() && rename_in_expr(&filter, &map) != filter
        };
        if !hit {
            continue;
        }
        let dropped = changes
            .iter()
            .any(|c| matches!(c, Change::DropIndex(i) if i.name == o.name));
        if dropped {
            continue;
        }
        // 편집 뒤 인덱스 = 이름 · 코멘트 변경에 실린 것이 있으면 그것, 없으면 원본에서 컬럼 이름만 옮긴 것.
        let is_mine = |i: &Index| i.origin.as_deref() == Some(o.name.as_str());
        let edited = changes.iter().find_map(|c| match c {
            Change::RenameIndex { index, .. } | Change::IndexComment { index, .. }
                if is_mine(index) =>
            {
                Some(index.clone())
            }
            _ => None,
        });
        let now = edited.unwrap_or_else(|| Index {
            cols: o
                .cols
                .iter()
                .map(|c| {
                    let (n, coll, desc) = split_index_col(c);
                    index_col(&map(n).unwrap_or_else(|| n.to_string()), coll, desc)
                })
                .collect(),
            options: rename_index_option_columns(&o.options, &map),
            origin: Some(o.name.clone()),
            ..o.clone()
        });
        out.retain(|c| {
            !matches!(c, Change::RenameIndex { index, .. } | Change::IndexComment { index, .. } if is_mine(index))
        });
        out.push(Change::DropIndex(o.clone()));
        out.push(Change::AddIndex(now));
        touched = true;
    }
    let no_keys: Vec<Key> = Vec::new();
    for o in if d == Dialect::Oracle {
        &no_keys
    } else {
        &orig.keys
    } {
        if o.kind != KeyKind::Check
            || keep.contains(&o.name)
            || rename_in_expr(&o.check, &map) == o.check
        {
            continue;
        }
        let dropped = changes
            .iter()
            .any(|c| matches!(c, Change::DropKey(k) if k.name == o.name));
        if dropped {
            continue;
        }
        // 편집 뒤 제약 = 이름 변경에 실린 것이 있으면 그것, 없으면 원본에서 컬럼 이름만 옮긴 것.
        let is_mine = |k: &Key| k.origin.as_deref() == Some(o.name.as_str());
        let edited = changes.iter().find_map(|c| match c {
            Change::RenameKey { key, .. } if is_mine(key) => Some(key.clone()),
            _ => None,
        });
        let now = edited.unwrap_or_else(|| Key {
            cols: o
                .cols
                .iter()
                .map(|c| map(c).unwrap_or_else(|| c.clone()))
                .collect(),
            check: rename_in_expr(&o.check, &map),
            origin: Some(o.name.clone()),
            ..o.clone()
        });
        out.retain(|c| !matches!(c, Change::RenameKey { key, .. } if is_mine(key)));
        out.push(Change::DropKey(o.clone()));
        out.push(Change::AddKey(now));
        touched = true;
    }
    touched.then_some(out)
}

/// 뷰 이름 변경 전에 물어볼 검사(132 §6 · T-525 12-08): 이 뷰에 기대는 객체 수 한 행. 이름이 그대로면 없음.
/// - SQL Server = `sys.sql_expression_dependencies`(뷰 · 프로시저 · 함수 · 트리거)
/// - MySQL · MariaDB = 다른 뷰의 정의 글에 든 한정 이름(`` `db`.`v` `` — 서버가 정의를 그 꼴로 보관한다 · 루틴은 세지 못한다)
/// - Oracle = `ALL_DEPENDENCIES`
/// - PostgreSQL = 없음(의존 객체가 이름이 아니라 OID로 묶여 이름을 바꿔도 깨지지 않는다) · SQLite = 재생성 길이 따로 거절한다.
#[must_use]
pub fn view_rename_checks(d: Dialect, orig: &Table, edit: &Table) -> Vec<RiskCheck> {
    if orig.name == edit.name || edit.name.trim().is_empty() || orig.name.is_empty() {
        return Vec::new();
    }
    let q = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let sql = match d {
        Dialect::Mssql => {
            let br = |n: &str| format!("[{}]", n.replace(']', "]]"));
            let schema = if orig.schema.is_empty() { "dbo" } else { &orig.schema };
            format!(
                "SELECT COUNT(DISTINCT referencing_id) FROM sys.sql_expression_dependencies WHERE referenced_id = OBJECT_ID(N{})",
                q(&format!("{}.{}", br(schema), br(&orig.name)))
            )
        }
        Dialect::Mysql => {
            let bt = |n: &str| format!("`{}`", n.replace('`', "``"));
            let schema = if orig.schema.is_empty() {
                "DATABASE()".to_string()
            } else {
                q(&orig.schema)
            };
            format!(
                "SELECT COUNT(*) FROM information_schema.views WHERE INSTR(view_definition, CONCAT('`', REPLACE({schema}, '`', '``'), '`.', {})) > 0",
                q(&bt(&orig.name))
            )
        }
        Dialect::Oracle => format!(
            "SELECT COUNT(*) FROM all_dependencies WHERE referenced_owner = {} AND referenced_name = {} AND referenced_type = 'VIEW'",
            q(&orig.schema),
            q(&orig.name)
        ),
        _ => return Vec::new(),
    };
    vec![RiskCheck {
        kind: CheckKind::Dependents,
        target: orig.name.clone(),
        sql,
    }]
}

/// 적용 전에 물어볼 위험 검사 질의(전부 `SELECT COUNT(*)` 한 행 · 적용 전 이름 기준).
#[must_use]
pub fn risk_checks(d: Dialect, orig: &Table, changes: &[Change]) -> Vec<RiskCheck> {
    let t = qualified(d, &orig.schema, &orig.name);
    let mut out = Vec::new();
    for c in changes {
        match c {
            Change::AlterNull { col, old_name } if !col.nullable => out.push(RiskCheck {
                kind: CheckKind::NullRows,
                target: old_name.clone(),
                sql: format!(
                    "SELECT COUNT(*) FROM {t} WHERE {} IS NULL",
                    ident(d, old_name)
                ),
            }),
            Change::DropColumn { name, .. } => out.push(RiskCheck {
                kind: CheckKind::ValueRows,
                target: name.clone(),
                sql: format!(
                    "SELECT COUNT(*) FROM {t} WHERE {} IS NOT NULL",
                    ident(d, name)
                ),
            }),
            Change::AddColumn { col, .. } if !col.nullable && col.default.trim().is_empty() => {
                out.push(RiskCheck {
                    kind: CheckKind::TableRows,
                    target: col.name.clone(),
                    sql: format!("SELECT COUNT(*) FROM {t}"),
                });
            }
            // 파티션 삭제 = 그 파티션의 실제 행 수(132 §7 · 서버가 못 세는 방언은 묻지 않는다).
            Change::DropPartition { name } => {
                let sql = match d {
                    Dialect::Oracle | Dialect::Mysql => Some(format!(
                        "SELECT COUNT(*) FROM {t} PARTITION ({})",
                        ident(d, name)
                    )),
                    Dialect::Postgres => Some(format!(
                        "SELECT COUNT(*) FROM {}",
                        qualified(d, &orig.schema, name)
                    )),
                    Dialect::Mssql | Dialect::Sqlite => None,
                };
                if let Some(sql) = sql {
                    out.push(RiskCheck {
                        kind: CheckKind::PartitionRows,
                        target: name.clone(),
                        sql,
                    });
                }
            }
            // 테이블 전체를 다시 쓰는 옵션 = 행 수를 보인다("N행을 다시 씁니다" · 132 §4 · D-586 e).
            Change::TableOption { key, .. }
                if caps(d).option(*key).map(|o| o.change) == Some(OptChange::Rewrites) =>
            {
                out.push(RiskCheck {
                    kind: CheckKind::RewriteRows,
                    target: key.id().to_string(),
                    sql: format!("SELECT COUNT(*) FROM {t}"),
                });
            }
            Change::AddKey(k) if matches!(k.kind, KeyKind::Primary | KeyKind::Unique) => {
                // 적용 전 이름으로: 이 계획에서 이름이 바뀌는 컬럼은 옛 이름으로 되돌려 묻는다 · 새 컬럼이 끼면 물을 수 없다.
                let mut cols = Vec::new();
                for kc in &k.cols {
                    let old = changes.iter().find_map(|x| match x {
                        Change::RenameColumn { from, to } if to == kc => Some(from.clone()),
                        _ => None,
                    });
                    let name = old.unwrap_or_else(|| kc.clone());
                    if orig.columns.iter().any(|o| o.name == name) {
                        cols.push(ident(d, &name));
                    }
                }
                if cols.len() == k.cols.len() && !cols.is_empty() {
                    let list = cols.join(", ");
                    out.push(RiskCheck {
                        kind: CheckKind::DuplicateKeys,
                        target: k.name.clone(),
                        sql: format!("SELECT COUNT(*) FROM (SELECT {list} FROM {t} GROUP BY {list} HAVING COUNT(*) > 1) nsql_dup"),
                    });
                }
            }
            _ => {}
        }
    }
    out
}
