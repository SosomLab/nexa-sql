//! ★ 그리드 편집의 nexa-sql 어댑터 — 편집 가능 판정 · 변경 집합 → 바인드 문장(`SqlGen`) · 미리보기 리터럴(docs/87 §7 · T-182).
//!
//! 부품(`nexa_ctl::gridedit`)은 값을 `Option<String>`으로만 안다. 여기서 ① 출처 문장을 분석해 단일 테이블·컬럼 목록을 뽑고
//! ② 셀 명세(`CellSpec`)에 따라 문자열을 `Value`+`VarType` 바인드로 바꾸며 ③ 방언 능력표(`Caps.marker`)로 자리 표시를 쓴다.
//! 서버로 가는 문장은 **여기 한 곳**에서만 만든다(77 §3 2번).

use nexa_ctl::gridedit::{CellKind, CellSpec, ChangeSet, RowRef};
use nsql_core::{BindParam, Caps, Dialect, Direction, ExecRequest, Marker, Value, VarType};
use nsql_i18n::{t, tf, Msg};

/// 읽기 전용인 이유(상태줄 안내 · 87 §7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ReadOnly {
    /// 결과가 조회 문장 하나에서 오지 않았다(스크립트·DML·커서 …).
    NotQuery,
    NoTable,
    MultiTable,
    Aggregate,
    Distinct,
    SetOp,
    Subquery,
    /// 선택 항목이 열 이름이 아니다(식 · 별칭).
    Expression,
    /// ★ 선택 항목에 `*`와 열 이름이 섞였다(`A.MAX_SPLIT_NO, A.*` · 150차 · 사용자 10-27): 같은 열이 두 번 나와 편집 매핑이 모호하다 —
    ///   `*` 하나만 쓰거나 열을 전부 적으면 편집 가능.
    MixedStar,
    /// 설정 `grid.edit` 꺼짐.
    Disabled,
    /// 운영(PROD) 접속 — `tx.prod_*` 규칙.
    Prod,
    /// 행을 식별할 길이 없다(키 없음 · 물리 식별자 없음 · 비교 가능한 열 없음 · 87 §13).
    NoKey,
    /// ★ 이 방언에는 행 단위 `UPDATE`/`DELETE`가 없다(ClickHouse = `ALTER TABLE … UPDATE/DELETE` 변이 · 108 §12 T-5 · 11-06) — 종전엔 차단
    ///   없이 일반 UPDATE를 보내 서버 구문 오류가 났다.
    Dialect,
}

/// 그리드 편집(행 단위 UPDATE/DELETE/INSERT)이 되는 방언인가(순수) — ClickHouse만 아니다.
pub(crate) fn dialect_editable(d: Dialect) -> bool {
    !matches!(d, Dialect::Clickhouse)
}

impl ReadOnly {
    pub(crate) fn text(&self) -> String {
        let m = match self {
            ReadOnly::NotQuery => Msg::GeRoNotQuery,
            ReadOnly::NoTable => Msg::GeRoNoTable,
            ReadOnly::MultiTable => Msg::GeRoMultiTable,
            ReadOnly::Aggregate => Msg::GeRoAggregate,
            ReadOnly::Distinct => Msg::GeRoDistinct,
            ReadOnly::SetOp => Msg::GeRoSetOp,
            ReadOnly::Subquery => Msg::GeRoSubquery,
            ReadOnly::Expression => Msg::GeRoExpression,
            ReadOnly::MixedStar => Msg::GeRoMixedStar,
            ReadOnly::Disabled => Msg::GeRoDisabled,
            ReadOnly::Prod => Msg::GeRoProd,
            ReadOnly::NoKey => Msg::GeRoNoKey,
            ReadOnly::Dialect => Msg::GeRoDialect,
        };
        t(m).to_string()
    }
}

/// 편집 대상 — 출처 문장의 테이블 표기(사용자가 쓴 그대로) · `SELECT *`인가 · 아니면 선택한 열 이름(쓴 그대로).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EditTarget {
    pub table: String,
    pub star: bool,
    pub cols: Vec<String>,
    /// FROM 절의 테이블 별칭(대문자 · 인용 별칭은 None) — 숨은 열 주입의 한정자(87 §13 · T-231).
    pub alias: Option<String>,
}

/// 주석·문자열을 공백으로 지운 대문자 사본(구조 판정용 · 길이 유지 안 함).
fn skeleton(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let b: Vec<char> = sql.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '-' && b.get(i + 1) == Some(&'-') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            out.push(' ');
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            out.push(' ');
            continue;
        }
        if c == '\'' {
            i += 1;
            while i < b.len() {
                if b[i] == '\'' {
                    if b.get(i + 1) == Some(&'\'') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            out.push_str("'S'");
            continue;
        }
        out.push(c.to_ascii_uppercase());
        i += 1;
    }
    out
}

fn is_ident(t: &str) -> bool {
    !t.is_empty()
        && t.chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '"' | '[' | '`'))
        && t.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '#' | '"' | '[' | ']' | '`')
        })
        && !t.starts_with('.')
}

/// 출처 문장이 **단일 테이블 SELECT**(JOIN·GROUP·DISTINCT·집합·서브쿼리 FROM 없음 · 선택 항목 = `*` 또는 열 이름)인가.
pub(crate) fn analyze(sql: &str) -> Result<EditTarget, ReadOnly> {
    let sk = skeleton(sql);
    let toks: Vec<&str> = sk
        .split(|c: char| c.is_whitespace() || c == ';')
        .filter(|t| !t.is_empty())
        .collect();
    if toks.first().copied() != Some("SELECT") {
        return Err(ReadOnly::NotQuery);
    }
    // 금지 낱말(FROM 뒤든 앞이든).
    for w in toks.iter().skip(1) {
        match *w {
            "DISTINCT" => return Err(ReadOnly::Distinct),
            "UNION" | "INTERSECT" | "EXCEPT" | "MINUS" => return Err(ReadOnly::SetOp),
            "JOIN" | "HAVING" => return Err(ReadOnly::MultiTable),
            _ => {}
        }
    }
    if sk.contains("GROUP BY") {
        return Err(ReadOnly::Aggregate);
    }
    let from_at = toks
        .iter()
        .position(|t| *t == "FROM")
        .ok_or(ReadOnly::NoTable)?;
    // 선택 목록(SELECT ~ FROM).
    let sel = toks[1..from_at].join(" ");
    let star = sel == "*" || sel.ends_with(".*") && !sel.contains(',');
    let mut cols = Vec::new();
    if !star {
        if sel.contains('(') {
            return Err(ReadOnly::Expression);
        }
        for item in sel.split(',') {
            let parts: Vec<&str> = item.split_whitespace().collect();
            // `*`·`A.*`가 열 이름과 섞이면 이유를 따로(MixedStar · 150차) — 종전엔 "식·별칭"으로 뭉뚱그려 안내했다.
            if parts.len() == 1 && (parts[0] == "*" || parts[0].ends_with(".*")) {
                return Err(ReadOnly::MixedStar);
            }
            if parts.len() != 1 || !is_ident(parts[0]) || parts[0] == "*" {
                return Err(ReadOnly::Expression);
            }
            // `A.COL` → `COL`(단일 테이블이라 한정자는 버린다).
            let name = parts[0].rsplit('.').next().unwrap_or(parts[0]).to_string();
            cols.push(name);
        }
    }
    // FROM 뒤: 테이블 [별칭] 그리고 WHERE/ORDER/FETCH/LIMIT/끝 — `(`·`,` 는 거부.
    let after = &toks[from_at + 1..];
    let Some(table) = after.first() else {
        return Err(ReadOnly::NoTable);
    };
    if table.starts_with('(') {
        return Err(ReadOnly::Subquery);
    }
    if !is_ident(table.trim_end_matches(',')) || *table == "DUAL" {
        return Err(ReadOnly::NoTable);
    }
    if table.ends_with(',') {
        return Err(ReadOnly::MultiTable);
    }
    let mut j = 1;
    let mut alias: Option<String> = None;
    // 별칭(키워드가 아니면).
    if let Some(a) = after.get(j) {
        if !matches!(
            *a,
            "WHERE" | "ORDER" | "FETCH" | "LIMIT" | "OFFSET" | "FOR" | "CONNECT" | "START" | "WITH"
        ) {
            if a.starts_with(',') || a.ends_with(',') {
                return Err(ReadOnly::MultiTable);
            }
            if !is_ident(a) {
                return Err(ReadOnly::Subquery);
            }
            // `AS 별칭`이면 다음 토큰이 별칭.
            let mut a = *a;
            if a == "AS" {
                j += 1;
                match after.get(j) {
                    Some(n) if is_ident(n) && !n.contains(',') => a = n,
                    _ => return Err(ReadOnly::Subquery),
                }
            }
            if !a.contains(['"', '[', '`']) {
                alias = Some(a.to_string());
            }
            j += 1;
        }
    }
    if let Some(a) = after.get(j) {
        if a.starts_with(',') {
            return Err(ReadOnly::MultiTable);
        }
        if *a == "WITH" {
            // `WITH (NOLOCK)`은 허용 · `WITH CHECK`… 는 아님 — 간단히 허용.
        }
    }
    // FROM 절 뒤에 서브쿼리가 있어도(WHERE IN (SELECT …)) 편집에는 무관.
    // 원문의 테이블 표기(대소문자·인용 그대로) = 같은 위치의 원문 토큰.
    let raw_table = nsql_io::guess_table(sql).ok_or(ReadOnly::NoTable)?;
    Ok(EditTarget {
        table: raw_table,
        star,
        cols,
        alias,
    })
}

/// 원문에서 최상위(괄호 깊이 0 · 주석·문자열·인용 밖) `FROM` 키워드의 바이트 위치.
fn find_top_from(sql: &str) -> Option<usize> {
    let b = sql.as_bytes();
    let mut i = 0;
    let mut depth = 0i32;
    while i < b.len() {
        let c = b[i];
        match c {
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            b'\'' | b'"' | b'`' => {
                i += 1;
                while i < b.len() && b[i] != c {
                    i += 1;
                }
                i += 1;
                continue;
            }
            b'[' => {
                while i < b.len() && b[i] != b']' {
                    i += 1;
                }
                i += 1;
                continue;
            }
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        if depth == 0
            && (c == b'F' || c == b'f')
            // 바이트로 견준다 — `sql[i..i + 4]`는 `F_한글명`처럼 i + 4가 글자 중간이면 패닉했다.
            && b.get(i..i + 4).is_some_and(|w| w.eq_ignore_ascii_case(b"from"))
            && (i == 0 || !is_word_byte(b[i - 1]))
            && b.get(i + 4).is_none_or(|n| !is_word_byte(*n))
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_word_byte(c: u8) -> bool {
    // 비 ASCII 바이트(한글 등 다바이트 글자의 조각)도 식별자 글자다 — 빼면 `from한` · `한from`의 일부를 예약어로 오인한다(12-22).
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c == b'#' || c >= 0x80
}

/// 원문 첫 `SELECT` 키워드의 끝 위치(앞 공백·주석은 건너뜀).
fn select_end(sql: &str) -> Option<usize> {
    let b = sql.as_bytes();
    let mut i = 0;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) == Some(&b'-') && b.get(i + 1) == Some(&b'-') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b.get(i) == Some(&b'/') && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        break;
    }
    // 바이트로 견준다(`WITH 가 AS …`처럼 i + 6이 글자 중간일 수 있다).
    if sql
        .as_bytes()
        .get(i..i + 6)
        .is_some_and(|w| w.eq_ignore_ascii_case(b"select"))
    {
        Some(i + 6)
    } else {
        None
    }
}

/// 결과 출처 문장과 우리가 보낸 재조회 문장이 같은가(러너가 끝 `;`·공백을 다듬는다).
pub(crate) fn same_stmt(a: &str, b: &str) -> bool {
    let n = |s: &str| s.trim().trim_end_matches(';').trim().to_string();
    n(a) == n(b)
}

/// 숨은 열(재조회 주입 · 87 §13-1) — 키 열은 카탈로그 이름(인용) · 물리 식별자는 방언 표현 그대로.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HiddenCol {
    Key(String),
    /// `expr` = 문장에 넣는 식(`ROWID` · `ctid`) · `name` = 결과 열 이름 · `cast` = PG처럼 바인드를 문자열로 받아 캐스트해야 할 타입.
    Physical {
        expr: &'static str,
        name: &'static str,
        cast: Option<&'static str>,
    },
}

/// 방언별 물리 행 식별자(87 §13-3 · D-217 PG = ctid+xmin · D-218 SQL Server 없음).
pub(crate) fn physical_cols(d: Dialect) -> Vec<HiddenCol> {
    match d {
        Dialect::Oracle => vec![HiddenCol::Physical {
            expr: "ROWID",
            name: "ROWID",
            cast: None,
        }],
        Dialect::Sqlite => vec![HiddenCol::Physical {
            expr: "rowid",
            name: "rowid",
            cast: None,
        }],
        Dialect::Postgres => vec![
            HiddenCol::Physical {
                expr: "ctid",
                name: "ctid",
                cast: Some("tid"),
            },
            HiddenCol::Physical {
                expr: "xmin",
                name: "xmin",
                cast: Some("xid"),
            },
        ],
        _ => Vec::new(),
    }
}

/// 단일 테이블 조회 문장 끝에 숨은 열을 덧붙인 재조회 문장(원본 열 index는 그대로 · 숨은 열은 뒤에).
/// `SELECT *`는 Oracle이 `*` 뒤에 열을 허용하지 않아 `<별칭|테이블>.*`로 바꾼다. 인용 별칭·구조를 못 찾으면 None(→ 3급/읽기 전용).
pub(crate) fn inject(
    sql: &str,
    target: &EditTarget,
    d: Dialect,
    hidden: &[HiddenCol],
) -> Option<String> {
    if hidden.is_empty() {
        return None;
    }
    let se = select_end(sql)?;
    let from = find_top_from(sql)?;
    if from <= se {
        return None;
    }
    // 🔧 09-26(사용자 Linux 실기 · ORA-00923): 목록을 `trim()`해 통째로 쓰고 뒤에 `, ROWID FROM`을 공백으로 이으면,
    //   목록이 `--` 줄 주석으로 끝날 때 주입문과 FROM이 그 주석 줄에 붙어 삼켜진다. 주입은 **마지막 코드 문자 바로 뒤**
    //   (뒤따르는 주석 앞)에 넣고 원문의 공백·줄바꿈·주석은 한 바이트도 버리지 않는다. `*` 판정도 주석을 뺀 코드로.
    let raw = &sql[se..from];
    let (cs, ce) = code_span(raw)?;
    let qual = target.alias.clone().unwrap_or_else(|| target.table.clone());
    let head = if raw[cs..ce].trim() == "*" {
        format!("{}{}{qual}.*", &sql[..se], &raw[..cs])
    } else {
        format!("{}{}", &sql[..se], &raw[..ce])
    };
    let tail = format!("{}{}", &raw[ce..], &sql[from..]);
    let exprs: Vec<String> = hidden
        .iter()
        .map(|h| match h {
            HiddenCol::Key(n) => q(d, n),
            HiddenCol::Physical { expr, .. } => match &target.alias {
                Some(a) => format!("{a}.{expr}"),
                None => expr.to_string(),
            },
        })
        .collect();
    Some(format!("{head}, {}{tail}", exprs.join(", ")))
}

/// select 목록 안에서 **코드**(주석·앞뒤 공백을 뺀 부분)의 바이트 구간 `[start, end)` — 없으면 None.
/// 문자열·인용 식별자 안은 코드로 본다(`'--'`가 주석이 아니게). 스캐너는 `find_top_from`과 같은 규칙.
fn code_span(list: &str) -> Option<(usize, usize)> {
    let b = list.as_bytes();
    let (mut i, mut start, mut end) = (0usize, None, 0usize);
    while i < b.len() {
        let c = b[i];
        if c == b'-' && b.get(i + 1) == Some(&b'-') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        start.get_or_insert(i);
        if matches!(c, b'\'' | b'"' | b'`') {
            i += 1;
            while i < b.len() && b[i] != c {
                i += 1;
            }
        }
        i += 1;
        end = i.min(b.len());
    }
    start.map(|s| (s, end))
}

/// 열 하나의 편집 메타(결과 열 이름 + 명세).
#[derive(Clone, Debug)]
pub(crate) struct ColMeta {
    pub name: String,
    pub spec: CellSpec,
    /// 드라이버 타입 이름(3급 비교 가능 판정 · `editable::comparable`).
    pub type_name: String,
    /// 숨은 열(재조회로 주입 · 화면·복사·SET·INSERT 제외 · WHERE에만).
    pub hidden: bool,
    /// WHERE에 쓸 식(물리 식별자 · 인용하지 않음) — None이면 열 이름을 인용.
    pub where_expr: Option<String>,
    /// 바인드 캐스트(PG `($1::text)::tid`).
    pub bind_cast: Option<&'static str>,
    /// 생성(계산) 컬럼(T-537) — `spec.read_only`와 함께 선다(안내 문구를 가르는 데 쓴다).
    pub generated: bool,
}

impl ColMeta {
    pub(crate) fn new(
        name: impl Into<String>,
        spec: CellSpec,
        type_name: impl Into<String>,
    ) -> Self {
        ColMeta {
            name: name.into(),
            spec,
            type_name: type_name.into(),
            hidden: false,
            where_expr: None,
            bind_cast: None,
            generated: false,
        }
    }

    /// 주입된 숨은 열로 표시(읽기 전용 · 물리 식별자면 WHERE 식·캐스트).
    pub(crate) fn mark_hidden(&mut self, h: &HiddenCol) {
        self.hidden = true;
        self.spec.read_only = true;
        if let HiddenCol::Physical { expr, cast, .. } = h {
            self.where_expr = Some((*expr).to_string());
            self.bind_cast = *cast;
        }
    }
}

/// 낙관적 동시성(87 §13-5 · `grid.edit_concurrency`): WHERE에 키 외에 무엇을 더 비교하나.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Concurrency {
    /// 키만.
    #[default]
    Key,
    /// 수정한 열의 옛 값도(같은 셀을 다른 세션이 바꿨으면 0행).
    KeyOld,
    /// 비교 가능한 모든 열의 옛 값.
    AllOld,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyKind {
    /// DBMS 물리 행 식별자(Oracle ROWID · SQLite rowid · PG ctid+xmin · 숨은 열 · 87 §13-3).
    Physical,
    /// PK 또는 유니크 제약(모든 키 열이 결과에 있다).
    Constraint,
    /// 키가 없어 **전체 열 = 값**(D-198 · 엄격 1행 검사).
    AllColumns,
}

pub(crate) struct GenInput<'a> {
    pub dialect: Dialect,
    pub table: &'a str,
    pub cols: &'a [ColMeta],
    /// 키 열(열 index).
    pub key_cols: &'a [usize],
    /// 낙관적 동시성(키 외 비교 열).
    pub concurrency: Concurrency,
    /// 파일에서 넣은 이진 값(셀 → (표시 라벨, 바이트)) — 셀 글이 라벨과 같을 때만 쓴다(되돌린 뒤 남은 항목 무시 · 87 §5).
    pub blobs: Option<&'a BlobMap>,
}

/// 셀별 이진 값 보관(`Grid` 편집 상태 소유).
pub(crate) type BlobMap = std::collections::HashMap<(RowRef, usize), (String, Vec<u8>)>;

/// 이진 셀의 표시 라벨(`<name · n bytes>`).
pub(crate) fn blob_label(name: &str, n: usize) -> String {
    format!("<{name} · {n} bytes>")
}

/// 이 셀의 값이 파일에서 넣은 이진이면 그 바이트(라벨이 일치할 때만).
fn blob_of<'a>(
    blobs: Option<&'a BlobMap>,
    row: RowRef,
    col: usize,
    text: &Option<String>,
) -> Option<&'a Vec<u8>> {
    let (label, bytes) = blobs?.get(&(row, col))?;
    (text.as_deref() == Some(label.as_str())).then_some(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StmtKind {
    Delete,
    Update,
    Insert,
}

#[derive(Clone, Debug)]
pub(crate) struct EditStmt {
    pub kind: StmtKind,
    pub row: RowRef,
    pub req: ExecRequest,
    /// 사람이 읽는 미리보기(바인드 → 리터럴).
    pub preview: String,
    /// ★ 사전 검사문(UPDATE/DELETE = 같은 WHERE의 `SELECT COUNT(*)` · 87 §14 데이터 보호 불변식) — INSERT는 None.
    pub guard: Option<ExecRequest>,
    /// 보고용 라벨(`UPDATE #3 (ID=5)`).
    pub label: String,
}

/// 문자열 셀 → 바인드 값. `Expr` = 바인드 대신 SQL 식(`now`/`today` 토큰).
pub(crate) enum Bound {
    Val(Value, VarType),
    Expr(String),
    /// ★ 시간대 붙은 시각(정규형 `YYYY-MM-DD HH:MM:SS[.f] ±HH:MM` · T-533): 글로 묶고 **문장에서** 방언의 변환식으로 감싼다
    /// ([`tz_wrap`]) — 드라이버의 날짜 바인드는 오프셋을 나르지 못한다(Oracle thin/OCI = TIMESTAMP · SQL Server = DATETIME2).
    Tz(String),
}

/// 시간대 붙은 시각 글을 서버 값으로 바꾸는 식의 (앞, 뒤, 묶을 글). 형식을 문장에 적으므로 세션 NLS와 무관하다.
/// Oracle = `TO_TIMESTAMP_TZ(<자리>, 'YYYY-MM-DD HH24:MI:SS.FF TZH:TZM')`(소수 초가 없으면 `.0`을 넣어 형식에 맞춘다) ·
/// PostgreSQL = `(<자리>::text)::timestamptz` · SQL Server = `CAST(<자리> AS DATETIMEOFFSET)` · 그 밖 = 글 그대로. 순수.
pub(crate) fn tz_wrap(dialect: Dialect, text: &str) -> (&'static str, &'static str, String) {
    match dialect {
        Dialect::Oracle => {
            let bind = match text.rsplit_once(' ') {
                Some((body, off)) if !body.contains('.') => format!("{body}.0 {off}"),
                _ => text.to_string(),
            };
            (
                "TO_TIMESTAMP_TZ(",
                ", 'YYYY-MM-DD HH24:MI:SS.FF TZH:TZM')",
                bind,
            )
        }
        Dialect::Postgres => ("(", "::text)::timestamptz", text.to_string()),
        Dialect::Mssql => ("CAST(", " AS DATETIMEOFFSET)", text.to_string()),
        _ => ("", "", text.to_string()),
    }
}

/// 지수 표기의 수 글(`-9.99E125` · `1e-3` · `1E2`)을 지수 없는 십진 글로 **정확히** 푼다(자릿수 이동뿐 · 반올림 없음).
/// 꼴이 아니거나 지수의 크기가 400을 넘으면 None. 결과는 앞뒤 군더더기 0을 뗀 꼴(`100` · `0.001` · `-999000…`). 순수.
pub(crate) fn expand_exponent(s: &str) -> Option<String> {
    let t = s.trim();
    let (mant, exp) = t.split_once(['e', 'E'])?;
    let exp: i32 = exp.trim().parse().ok()?;
    if exp.abs() > 400 {
        return None;
    }
    let (neg, mant) = match mant.strip_prefix('-') {
        Some(m) => (true, m),
        None => (false, mant.strip_prefix('+').unwrap_or(mant)),
    };
    let (int, frac) = mant.split_once('.').unwrap_or((mant, ""));
    if (int.is_empty() && frac.is_empty())
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{int}{frac}");
    // 소수점 자리(자릿수 열에서의 위치) = 정수부 길이 + 지수.
    let point = int.len() as i64 + i64::from(exp);
    let (int_part, frac_part) = if point <= 0 {
        (
            String::new(),
            format!("{}{digits}", "0".repeat((-point) as usize)),
        )
    } else if point as usize >= digits.len() {
        (
            format!("{digits}{}", "0".repeat(point as usize - digits.len())),
            String::new(),
        )
    } else {
        (
            digits[..point as usize].to_string(),
            digits[point as usize..].to_string(),
        )
    };
    let int_part = int_part.trim_start_matches('0');
    let frac_part = frac_part.trim_end_matches('0');
    let mut out = String::new();
    if neg && (!int_part.is_empty() || !frac_part.is_empty()) {
        out.push('-');
    }
    out.push_str(if int_part.is_empty() { "0" } else { int_part });
    if !frac_part.is_empty() {
        out.push('.');
        out.push_str(frac_part);
    }
    Some(out)
}

pub(crate) fn bound_of(v: &Option<String>, kind: CellKind, dialect: Dialect) -> Bound {
    let Some(s) = v else {
        let ty = match kind {
            CellKind::Date => VarType::Date,
            CellKind::DateTime => VarType::Timestamp,
            _ => VarType::Auto,
        };
        return Bound::Val(Value::Null, ty);
    };
    match kind {
        CellKind::Number => {
            if s.is_empty() {
                return Bound::Val(Value::Null, VarType::Auto);
            }
            if let Ok(i) = s.parse::<i64>() {
                Bound::Val(Value::Int(i), VarType::Auto)
            } else if s.contains(['e', 'E']) {
                // ★ 지수 표기(`9.99E125`)는 **자릿수 그대로** 풀어 십진 글로 묶는다(11-29 실서버: f64로 묶으면 서버의 NUMBER에
                //   `9.9900000000000004E125`가 저장됐다 = 친 값과 다른 값). 풀 수 없을 때(지수가 지나치게 큼 · 꼴이 아님)만 종전 길.
                match expand_exponent(s) {
                    Some(plain) => Bound::Val(Value::Decimal(plain), VarType::Auto),
                    None => s
                        .parse::<f64>()
                        .map_or(Bound::Val(Value::Decimal(s.clone()), VarType::Auto), |f| {
                            Bound::Val(Value::Float(f), VarType::Auto)
                        }),
                }
            } else {
                Bound::Val(Value::Decimal(s.clone()), VarType::Auto)
            }
        }
        CellKind::Bool => Bound::Val(Value::Bool(s == "true"), VarType::Boolean),
        CellKind::Date | CellKind::DateTime | CellKind::Time => match s.as_str() {
            "now" => Bound::Expr(now_expr(dialect, kind == CellKind::Date)),
            "today" => Bound::Expr(now_expr(dialect, true)),
            "" => Bound::Val(Value::Null, VarType::Auto),
            // ★ 오프셋이 붙은 값(시간대 열만 검사를 통과한다 · nexa-ctl `CellSpec::tz`) = 문장에서 변환식으로 감싼다.
            _ if kind == CellKind::DateTime
                && nexa_ctl::gridedit::datetime::offset_of(s).is_some() =>
            {
                Bound::Tz(s.clone())
            }
            _ => {
                // ★ 시각 열: Oracle은 DATE에 시각이 있어 소수 초가 없으면 DATE 바인드(§151 진짜 바인드) · 그 밖(SQL Server
                //   `DECLARE @p DATE` = 시각 절단 · PG date)은 늘 TIMESTAMP(4-DBMS E2E 09-26: LEE2 2026-09-26 00:00:00).
                let ty = match kind {
                    CellKind::Date => VarType::Date,
                    CellKind::DateTime => {
                        if dialect == Dialect::Oracle && !s.contains('.') {
                            VarType::Date
                        } else {
                            VarType::Timestamp
                        }
                    }
                    _ => VarType::Auto,
                };
                Bound::Val(Value::Str(s.clone()), ty)
            }
        },
        // 긴 글(> 4000자)은 CLOB/NVARCHAR(MAX)로(Oracle VARCHAR2 4000 · SQL Server NVARCHAR(4000) 상한 · 87 §5).
        _ if s.chars().count() > 4000 => Bound::Val(Value::Str(s.clone()), VarType::Clob),
        _ => Bound::Val(Value::Str(s.clone()), VarType::Auto),
    }
}

/// 방언별 "지금"/"오늘" 식.
fn now_expr(dialect: Dialect, date_only: bool) -> String {
    match (dialect, date_only) {
        (Dialect::Oracle, false) => "SYSDATE".into(),
        (Dialect::Oracle, true) => "TRUNC(SYSDATE)".into(),
        (Dialect::Mssql, false) => "GETDATE()".into(),
        (Dialect::Mssql, true) => "CAST(GETDATE() AS date)".into(),
        (Dialect::Postgres, false) => "now()".into(),
        (Dialect::Postgres, true) => "CURRENT_DATE".into(),
        (Dialect::Mysql, false) => "NOW()".into(),
        (Dialect::Mysql, true) => "CURDATE()".into(),
        (Dialect::Sqlite, false) => "datetime('now','localtime')".into(),
        (Dialect::Sqlite, true) => "date('now','localtime')".into(),
        (Dialect::Clickhouse, false) => "now()".into(),
        (Dialect::Clickhouse, true) => "today()".into(),
        (Dialect::Db2, false) => "CURRENT TIMESTAMP".into(),
        (Dialect::Db2, true) => "CURRENT DATE".into(),
        (Dialect::Access, false) => "Now()".into(),
        (Dialect::Access, true) => "Date()".into(),
        (Dialect::Odbc | Dialect::Duckdb, false) => "CURRENT_TIMESTAMP".into(),
        (Dialect::Odbc | Dialect::Duckdb, true) => "CURRENT_DATE".into(),
    }
}

/// 미리보기 리터럴 — 날짜는 방언의 확실한 표기(문자열 암묵 변환에 기대지 않는다).
fn literal(v: &Value, ty: VarType, dialect: Dialect) -> String {
    match (v, &ty) {
        (Value::Str(s), VarType::Date | VarType::Timestamp) => match dialect {
            Dialect::Oracle => {
                if s.contains('.') {
                    format!("TO_TIMESTAMP('{s}','YYYY-MM-DD HH24:MI:SS.FF')")
                } else if s.len() <= 10 {
                    format!("TO_DATE('{s}','YYYY-MM-DD')")
                } else {
                    format!("TO_DATE('{s}','YYYY-MM-DD HH24:MI:SS')")
                }
            }
            Dialect::Mssql => format!("'{}'", s.replacen(' ', "T", 1)),
            Dialect::Postgres => {
                if s.len() <= 10 {
                    format!("DATE '{s}'")
                } else {
                    format!("TIMESTAMP '{s}'")
                }
            }
            _ => format!("'{s}'"),
        },
        _ => v.to_sql_literal(dialect),
    }
}

/// 자리 표시 + 파라미터 모음(방언 능력표 · 이름은 `p1`, `p2` …).
struct Sink {
    marker: Marker,
    params: Vec<BindParam>,
    dialect: Dialect,
    preview: String,
    sql: String,
}

impl Sink {
    fn new(dialect: Dialect) -> Self {
        Sink {
            marker: Caps::of(dialect).marker,
            params: Vec::new(),
            dialect,
            preview: String::new(),
            sql: String::new(),
        }
    }
    fn text(&mut self, s: &str) {
        self.sql.push_str(s);
        self.preview.push_str(s);
    }
    fn value(&mut self, b: Bound) {
        self.value_cast(b, None);
    }
    /// 값 자리 표시(+ 캐스트: PG 물리 식별자는 문자열로 보내 `($1::text)::tid`).
    fn value_cast(&mut self, b: Bound, cast: Option<&str>) {
        match b {
            Bound::Expr(e) => self.text(&e),
            Bound::Tz(text) => {
                let (pre, post, bind) = tz_wrap(self.dialect, &text);
                self.text(pre);
                self.value_cast(Bound::Val(Value::Str(bind), VarType::Auto), None);
                self.text(post);
            }
            Bound::Val(v, ty) => {
                let n = self.params.len() + 1;
                // ★ 이름은 대문자(`P1`): Oracle 드라이버가 SQL의 자리 표시 이름을 대문자로 모아 `p.name`과 비교한다 — 소문자면
                //   "없는 이름"으로 건너뛰어 바인드 0개 → ORA-01008(사용자 09-26 실서버 로그).
                // ★ SQL Server는 `GE{n}`: 드라이버가 이름 파라미터를 `DECLARE @이름 … = @P{n};`로 감싸므로 이름이 `P{n}`이면
                //   `DECLARE @P1 … = @P1` = "이미 선언된 변수"(4-DBMS E2E · 09-26).
                let name = if self.marker == Marker::AtName {
                    format!("GE{n}")
                } else {
                    format!("P{n}")
                };
                let ph = match self.marker {
                    Marker::Named => format!(":{name}"),
                    Marker::AtName => format!("@{name}"),
                    Marker::DollarN => format!("${n}"),
                    Marker::Question => "?".into(),
                };
                let lit = literal(&v, ty.clone(), self.dialect);
                match cast {
                    Some(c) => {
                        self.sql.push_str(&format!("({ph}::text)::{c}"));
                        self.preview.push_str(&format!("({lit}::text)::{c}"));
                    }
                    None => {
                        self.sql.push_str(&ph);
                        self.preview.push_str(&lit);
                    }
                }
                self.params.push(BindParam {
                    name,
                    value: v,
                    ty,
                    direction: Direction::In,
                });
            }
        }
    }
    /// `col = 값` 또는 `col IS NULL`(키 비교).
    fn key_eq(&mut self, col: &str, b: Bound, cast: Option<&str>) {
        match b {
            Bound::Val(Value::Null, _) => self.text(&format!("{col} IS NULL")),
            other => {
                self.text(&format!("{col} = "));
                self.value_cast(other, cast);
            }
        }
    }
    fn finish(
        self,
        kind: StmtKind,
        row: RowRef,
        guard: Option<ExecRequest>,
        label: String,
    ) -> EditStmt {
        EditStmt {
            kind,
            row,
            req: ExecRequest {
                sql: self.sql,
                params: self.params,
            },
            preview: self.preview,
            guard,
            label,
        }
    }
}

fn q(dialect: Dialect, name: &str) -> String {
    nsql_catalog::quote_ident(dialect, name)
}

/// 원본 `Value` → 부품 문자열(편집 상자·키 비교용 · 그리드 표시 문자열과 같은 규칙 · NULL = None).
pub(crate) fn value_text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Bytes(b) => Some(format!("<{} bytes>", b.len())),
        other => Some(other.display()),
    }
}

/// 변경 집합 → 문장 목록(DELETE → UPDATE → INSERT). `original(row, col)` = 원본 셀(키 비교 · 원본 값).
/// ★ 서버 키 사전 검사문(T-231 ④ · 87 §13-2 ① "서버 검사 옵션" · 11-07 · 순수): 적용 대기 변경에서 **바꾼 키 값**(기존 행)과 **추가 행의
/// 키**가 서버에 이미 있는지 한 왕복으로 — `SELECT COUNT(*) FROM t WHERE (k1 = ? AND k2 = ?) OR (…)` · 기대 0. 제외 = 키 안 바꾼 행 ·
/// NULL/빈 키(서버 기본값·NULL은 유일성 대상 아님) · 삭제 행의 원본 키와 같은 값(DELETE가 먼저 가므로 비게 된다) · 식 키(`now` 등 = 검사 불가 → 전체 None).
/// 키 맞교환(A↔B)도 서버에 B가 있으니 걸린다 → 87 §13-2 ③ "두 번에 나눠 적용" 안내가 된다. 검사할 것이 없으면 None.
pub(crate) fn server_key_check(
    inp: &GenInput<'_>,
    cs: &ChangeSet,
    original: &dyn Fn(usize, usize) -> Value,
) -> Option<ExecRequest> {
    if inp.key_cols.is_empty() {
        return None;
    }
    let d = inp.dialect;
    let text_tuple = |vals: &[Option<String>]| -> String {
        vals.iter()
            .map(|v| v.clone().unwrap_or_else(|| "\u{0}NULL".into()))
            .collect::<Vec<_>>()
            .join("\u{1}")
    };
    let deleted: std::collections::HashSet<String> = cs
        .deleted_rows()
        .map(|row| {
            let vals: Vec<Option<String>> = inp
                .key_cols
                .iter()
                .map(|&k| value_text(&original(row, k)))
                .collect();
            text_tuple(&vals)
        })
        .collect();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut tuples: Vec<Vec<Option<String>>> = Vec::new();
    let mut touched: Vec<usize> = cs.edits().map(|((r, _), _)| *r).collect();
    touched.sort_unstable();
    touched.dedup();
    for row in touched {
        if cs.is_deleted(RowRef::Existing(row)) {
            continue;
        }
        let mut changed = false;
        let vals: Vec<Option<String>> = inp
            .key_cols
            .iter()
            .map(|&k| match cs.cell(RowRef::Existing(row), k) {
                Some(v) => {
                    changed = true;
                    v.clone()
                }
                None => value_text(&original(row, k)),
            })
            .collect();
        if !changed || vals.iter().any(Option::is_none) {
            continue;
        }
        let t = text_tuple(&vals);
        if deleted.contains(&t) || !seen.insert(t) {
            continue;
        }
        tuples.push(vals);
    }
    for (_, ir) in cs.inserted_rows() {
        let vals: Vec<Option<String>> = inp
            .key_cols
            .iter()
            .map(|&c| ir.cells.get(c).cloned().unwrap_or(None))
            .collect();
        if vals.iter().any(|v| v.as_deref().is_none_or(str::is_empty)) {
            continue;
        }
        let t = text_tuple(&vals);
        if deleted.contains(&t) || !seen.insert(t) {
            continue;
        }
        tuples.push(vals);
    }
    if tuples.is_empty() {
        return None;
    }
    let mut g = Sink::new(d);
    g.text(&format!("SELECT COUNT(*) FROM {} WHERE ", inp.table));
    for (i, vals) in tuples.iter().enumerate() {
        if i > 0 {
            g.text(" OR ");
        }
        g.text("(");
        for (j, (&k, v)) in inp.key_cols.iter().zip(vals).enumerate() {
            if j > 0 {
                g.text(" AND ");
            }
            let c = &inp.cols[k];
            let b = bound_of(v, c.spec.kind, d);
            if matches!(b, Bound::Expr(_)) {
                return None;
            }
            let lhs = c.where_expr.clone().unwrap_or_else(|| q(d, &c.name));
            g.key_eq(&lhs, b, c.bind_cast);
        }
        g.text(")");
    }
    Some(ExecRequest {
        sql: g.sql,
        params: g.params,
    })
}

pub(crate) fn generate(
    inp: &GenInput<'_>,
    cs: &ChangeSet,
    original: &dyn Fn(usize, usize) -> Value,
) -> Result<Vec<EditStmt>, String> {
    let d = inp.dialect;
    let ncols = inp.cols.len();
    if inp.key_cols.is_empty() {
        return Err(t(Msg::GeNoKey).to_string());
    }
    for &k in inp.key_cols {
        if inp
            .cols
            .get(k)
            .is_some_and(|c| c.spec.kind == CellKind::Binary)
        {
            return Err(t(Msg::GeBinaryKey).to_string());
        }
    }
    // 동시성 비교 열(키 밖 · 비교 가능한 열만 · 87 §13-5): KeyOld = 그 행에서 수정한 열 · AllOld = 전부.
    let extra_cols = |row: usize| -> Vec<usize> {
        match inp.concurrency {
            Concurrency::Key => Vec::new(),
            Concurrency::KeyOld => {
                let mut v: Vec<usize> = cs
                    .edits()
                    .filter(|((r, c), _)| *r == row && *c < ncols)
                    .map(|((_, c), _)| *c)
                    .filter(|c| {
                        !inp.key_cols.contains(c) && crate::editable::comparable(d, &inp.cols[*c])
                    })
                    .collect();
                v.sort_unstable();
                v.dedup();
                v
            }
            Concurrency::AllOld => (0..ncols)
                .filter(|c| {
                    !inp.key_cols.contains(c) && crate::editable::comparable(d, &inp.cols[*c])
                })
                .collect(),
        }
    };
    let key_where = |sink: &mut Sink, row: usize, extra: &[usize]| {
        sink.text(" WHERE ");
        for (i, &k) in inp.key_cols.iter().chain(extra.iter()).enumerate() {
            if i > 0 {
                sink.text(" AND ");
            }
            let c = &inp.cols[k];
            let v = original(row, k);
            let b = match &v {
                Value::Null => Bound::Val(Value::Null, VarType::Auto),
                // 키 비교는 원본 타입 그대로 바인드(문자열이면 문자열 · 숫자면 숫자) — 날짜 열만 날짜 타입.
                v => {
                    let ty = match c.spec.kind {
                        CellKind::Date => VarType::Date,
                        CellKind::DateTime => VarType::Timestamp,
                        _ => VarType::Auto,
                    };
                    Bound::Val(v.clone(), ty)
                }
            };
            let lhs = c.where_expr.clone().unwrap_or_else(|| q(d, &c.name));
            sink.key_eq(&lhs, b, c.bind_cast);
        }
    };
    // 보고용 라벨: `UPDATE #행 (키=값, …)`.
    let key_text = |row: usize| -> String {
        inp.key_cols
            .iter()
            .filter_map(|&k| inp.cols.get(k).map(|c| (c, k)))
            .map(|(c, k)| format!("{}={}", c.name, original(row, k).display()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    // ★ 사전 검사문 = 같은 WHERE의 COUNT(*)(대상 행 수 = 1 · 87 §14).
    let guard_of = |row: usize, extra: &[usize]| -> ExecRequest {
        let mut g = Sink::new(d);
        g.text(&format!("SELECT COUNT(*) FROM {}", inp.table));
        key_where(&mut g, row, extra);
        ExecRequest {
            sql: g.sql,
            params: g.params,
        }
    };
    // ★ 유일성 사전 검사(D-215): 적용 대기 변경 안에서 키 튜플이 겹치면 거부(수정된 키 값 · 추가 행 · 그대로인 행).
    if !inp.key_cols.is_empty() {
        let key_tuple = |vals: &[Option<String>]| -> String {
            vals.iter()
                .map(|v| v.clone().unwrap_or_else(|| "\u{0}NULL".into()))
                .collect::<Vec<_>>()
                .join("\u{1}")
        };
        let mut seen: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut check = |tuple: String, who: String| -> Result<(), String> {
            if tuple.contains("\u{0}NULL") {
                return Ok(()); // NULL 키는 유일성 비교 대상이 아니다(DBMS도 NULL ≠ NULL).
            }
            if let Some(prev) = seen.insert(tuple, who.clone()) {
                return Err(tf(Msg::StGeDupKey, &[&format!("{prev} ↔ {who}")]));
            }
            Ok(())
        };
        // 기존 행 = 수정된 키 값 반영(삭제 행 제외).
        let mut touched: Vec<usize> = cs.edits().map(|((r, _), _)| *r).collect();
        touched.dedup();
        let mut any_key_edit = false;
        for row in touched {
            if cs.is_deleted(RowRef::Existing(row)) {
                continue;
            }
            let vals: Vec<Option<String>> = inp
                .key_cols
                .iter()
                .map(|&k| match cs.cell(RowRef::Existing(row), k) {
                    Some(v) => {
                        any_key_edit = true;
                        v.clone()
                    }
                    None => value_text(&original(row, k)),
                })
                .collect();
            check(key_tuple(&vals), format!("#{}", row + 1))?;
        }
        let inserted: Vec<(usize, Vec<Option<String>>)> = cs
            .inserted_rows()
            .map(|(k, ir)| {
                (
                    k,
                    inp.key_cols
                        .iter()
                        .map(|&c| ir.cells.get(c).cloned().unwrap_or(None))
                        .collect(),
                )
            })
            .collect();
        for (k, vals) in &inserted {
            check(key_tuple(vals), format!("+{}", k + 1))?;
        }
        let _ = any_key_edit;
    }
    let mut out = Vec::new();
    // DELETE
    for row in cs.deleted_rows() {
        let mut s = Sink::new(d);
        let extra = if inp.concurrency == Concurrency::AllOld {
            extra_cols(row)
        } else {
            Vec::new()
        };
        s.text(&format!("DELETE FROM {}", inp.table));
        key_where(&mut s, row, &extra);
        let label = tf(
            Msg::GeGuardLabel,
            &["DELETE", &(row + 1).to_string(), &key_text(row)],
        );
        out.push(s.finish(
            StmtKind::Delete,
            RowRef::Existing(row),
            Some(guard_of(row, &extra)),
            label,
        ));
    }
    // UPDATE(행별 · 수정된 열만) — ★ 키 열을 바꾸는 행을 먼저(D-215 ② · 옮겨 간 자리에 새 값이 들어오는 경우를 통과).
    let mut rows: Vec<usize> = cs.edits().map(|((r, _), _)| *r).collect();
    rows.dedup();
    let key_edit = |row: usize| -> bool {
        cs.edits()
            .any(|((r, c), _)| *r == row && inp.key_cols.contains(c))
    };
    rows.sort_by_key(|&r| !key_edit(r));
    for row in rows {
        if cs.is_deleted(RowRef::Existing(row)) {
            continue;
        }
        let mut s = Sink::new(d);
        s.text(&format!("UPDATE {} SET ", inp.table));
        let mut first = true;
        for ((r, c), v) in cs.edits() {
            if *r != row || *c >= ncols {
                continue;
            }
            let col = &inp.cols[*c];
            if col.spec.read_only {
                continue;
            }
            if !first {
                s.text(", ");
            }
            first = false;
            s.text(&format!("{} = ", q(d, &col.name)));
            match blob_of(inp.blobs, RowRef::Existing(row), *c, v) {
                Some(b) => s.value(Bound::Val(Value::Bytes(b.clone()), VarType::Blob)),
                None => s.value(bound_of(v, col.spec.kind, d)),
            }
        }
        if first {
            continue;
        }
        let extra = extra_cols(row);
        key_where(&mut s, row, &extra);
        let label = tf(
            Msg::GeGuardLabel,
            &["UPDATE", &(row + 1).to_string(), &key_text(row)],
        );
        out.push(s.finish(
            StmtKind::Update,
            RowRef::Existing(row),
            Some(guard_of(row, &extra)),
            label,
        ));
    }
    // INSERT(살아 있는 추가 행 · 값 있는 열 + 기본값 없는 NULL 열).
    for (k, ir) in cs.inserted_rows() {
        let mut s = Sink::new(d);
        let mut names = Vec::new();
        let mut vals: Vec<Bound> = Vec::new();
        for (c, col) in inp.cols.iter().enumerate() {
            if col.spec.read_only {
                continue;
            }
            let cell = ir.cells.get(c).cloned().unwrap_or(None);
            if cell.is_none() && col.spec.default.is_some() {
                continue; // 서버 기본값
            }
            names.push(q(d, &col.name));
            match blob_of(inp.blobs, RowRef::Inserted(k), c, &cell) {
                Some(b) => vals.push(Bound::Val(Value::Bytes(b.clone()), VarType::Blob)),
                None => vals.push(bound_of(&cell, col.spec.kind, d)),
            }
        }
        if names.is_empty() {
            continue;
        }
        s.text(&format!(
            "INSERT INTO {} ({}) VALUES (",
            inp.table,
            names.join(", ")
        ));
        for (i, b) in vals.into_iter().enumerate() {
            if i > 0 {
                s.text(", ");
            }
            s.value(b);
        }
        s.text(")");
        let label = tf(Msg::GeGuardLabel, &["INSERT", &format!("+{}", k + 1), ""]);
        out.push(s.finish(StmtKind::Insert, RowRef::Inserted(k), None, label));
    }
    Ok(out)
}

/// ★ 적용 뒤 **행 단위 재조회** 문장(87 §12-4 · T-230 P1): 결과 열을 그대로(숨은 열 = `where_expr`) · WHERE = 키 열
/// (그 행에서 키 열을 고쳤으면 **새 값** · 3급은 비교 가능한 전 열). 만들 수 없으면 None → 호스트는 전체 재조회로 내려간다:
/// 추가 행의 키가 비었다(서버 생성) · 물리 식별자 행 추가(rowid 모름) · 키 값이 식(`now`)이다.
pub(crate) fn refetch_stmt(
    inp: &GenInput<'_>,
    cs: &ChangeSet,
    original: &dyn Fn(usize, usize) -> Value,
    row: RowRef,
) -> Option<ExecRequest> {
    let mut s = Sink::new(inp.dialect);
    refetch_into(&mut s, inp, cs, original, row, None)?;
    Some(ExecRequest {
        sql: s.sql,
        params: s.params,
    })
}

/// ★ 행 단위 재조회를 **한 문장으로 묶는다**(T-182 · 11-29 실측: 100행 적용 시간의 1/3이 행마다 한 왕복인 재조회였다):
/// `SELECT 0, <열> FROM t WHERE <키0> UNION ALL SELECT 1, <열> FROM t WHERE <키1> …` — 맨 앞 열 = **순번**(요청 자리)이라
/// 결과를 값 비교 없이 원래 행에 되맞춘다(묶은 값과 돌아온 값의 형·정밀도가 달라도 무관) · 행마다 정확히 1행인지의 판정은
/// 종전 그대로([`split_tagged`] → `Grid::apply_done_rows`). 읽기만 바꾼다 — 사전 검사·영향 행 수(데이터 보호 세 겹)는 그대로.
/// 하나라도 만들 수 없으면 None(호스트 = 종전 길).
pub(crate) fn refetch_batch(
    inp: &GenInput<'_>,
    cs: &ChangeSet,
    original: &dyn Fn(usize, usize) -> Value,
    rows: &[RowRef],
) -> Option<ExecRequest> {
    if rows.is_empty() {
        return None;
    }
    let mut s = Sink::new(inp.dialect);
    for (i, &row) in rows.iter().enumerate() {
        if i > 0 {
            s.text(" UNION ALL ");
        }
        refetch_into(&mut s, inp, cs, original, row, Some(i))?;
    }
    Some(ExecRequest {
        sql: s.sql,
        params: s.params,
    })
}

/// 묶음 하나에 넣을 행 수: 설정(`grid.edit_refetch_batch`)과 바인드 수 상한(행 × 키 열 ≤ 900 — SQL Server 2000 · Oracle thin
/// 2000의 절반 아래) 가운데 작은 쪽 · 최소 1. 순수.
pub(crate) fn refetch_chunk(setting: usize, key_cols: usize) -> usize {
    setting.min(900 / key_cols.max(1)).max(1)
}

/// 묶은 재조회 결과를 요청 자리별 결과로 가른다: 맨 앞 열 = 순번(0..n) → 그 열을 떼고 자리마다 `ResultSet` 하나.
/// 순번을 읽을 수 없거나 범위 밖이면 None(호스트 = 행마다 따로 읽는 종전 길로). 순수.
pub(crate) fn split_tagged(
    rs: nsql_core::ResultSet,
    n: usize,
) -> Option<Vec<nsql_core::ResultSet>> {
    if rs.columns.is_empty() {
        return None;
    }
    let columns: Vec<nsql_core::Column> = rs.columns.iter().skip(1).cloned().collect();
    let mut out: Vec<nsql_core::ResultSet> = (0..n)
        .map(|_| nsql_core::ResultSet {
            columns: columns.clone(),
            rows: Vec::new(),
        })
        .collect();
    for mut row in rs.rows {
        if row.is_empty() {
            return None;
        }
        let tag = match row.remove(0) {
            Value::Int(i) => usize::try_from(i).ok()?,
            Value::Decimal(d) | Value::Str(d) => d.trim().parse::<usize>().ok()?,
            Value::Float(f) if f >= 0.0 && f.fract() == 0.0 => f as usize,
            _ => return None,
        };
        out.get_mut(tag)?.rows.push(row);
    }
    Some(out)
}

/// ★ PostgreSQL **글로 온 결과**인가(T-532): 바인드 없는 조회는 단순 질의 프로토콜이라 서버가 모든 칸을 글로 만들어 보내고
/// 드라이버는 열 타입 이름을 비워 둔다 · 바인드가 있는 조회(재조회 포함)는 바이너리로 와 드라이버가 푼다(타입 이름 있음) —
/// 두 길의 글이 다르다(`timestamptz` = 세션 시간대 글 ↔ UTC `+00` · `bytea` = `\x…` 글 ↔ 바이트 · 드라이버가 모르는 타입 = 16진).
/// 판정 = 전 열의 타입 이름이 비었다. 순수.
fn pg_text_result(d: Dialect, cols: &[ColMeta]) -> bool {
    d == Dialect::Postgres && !cols.is_empty() && cols.iter().all(|c| c.type_name.is_empty())
}

/// 글로 온 결과의 재조회 열 식(T-532): 서버가 **타입의 출력 함수**로 글을 만들게 한다 = 단순 질의가 보내는 글과 같다
/// (`format('%s', …)` · `::text`는 bool `true` · `char(n)` 공백 · inet 마스크처럼 출력 함수와 다른 타입이 있어 쓰지 않는다) ·
/// `format`은 NULL을 빈 글로 만들므로 NULL은 따로 지킨다. 순수.
fn pg_text_expr(expr: &str) -> String {
    format!("CASE WHEN {expr} IS NULL THEN NULL ELSE format('%s', {expr}) END")
}

/// 재조회 문장 하나를 조립기에 쓴다(`tag` = 묶음 안 순번 → 맨 앞 열).
fn refetch_into(
    s: &mut Sink,
    inp: &GenInput<'_>,
    cs: &ChangeSet,
    original: &dyn Fn(usize, usize) -> Value,
    row: RowRef,
    tag: Option<usize>,
) -> Option<()> {
    let d = inp.dialect;
    if inp.key_cols.is_empty() {
        return None;
    }
    let as_text = pg_text_result(d, inp.cols);
    let list: Vec<String> = inp
        .cols
        .iter()
        .map(|c| {
            let e = c.where_expr.clone().unwrap_or_else(|| q(d, &c.name));
            if as_text {
                pg_text_expr(&e)
            } else {
                e
            }
        })
        .collect();
    s.text(&format!(
        "SELECT {}{} FROM {} WHERE ",
        tag.map_or_else(String::new, |i| format!("{i}, ")),
        list.join(", "),
        inp.table
    ));
    for (i, &k) in inp.key_cols.iter().enumerate() {
        let c = inp.cols.get(k)?;
        let b = match row {
            RowRef::Existing(r) => match cs.cell(row, k) {
                Some(new) => bound_of(new, c.spec.kind, d),
                None => {
                    let v = original(r, k);
                    let ty = match c.spec.kind {
                        CellKind::Date => VarType::Date,
                        CellKind::DateTime => VarType::Timestamp,
                        _ => VarType::Auto,
                    };
                    Bound::Val(v, ty)
                }
            },
            RowRef::Inserted(n) => {
                if c.where_expr.is_some() {
                    return None; // 물리 식별자는 추가 행에 없다
                }
                let (_, ir) = cs.inserted_rows().find(|(i, _)| *i == n)?;
                let cell = ir.cells.get(k).cloned().unwrap_or(None);
                // 키가 비었다(서버 기본값/시퀀스) → 전체 재조회.
                cell.as_ref()?;
                bound_of(&cell, c.spec.kind, d)
            }
        };
        if matches!(b, Bound::Expr(_)) {
            return None;
        }
        if i > 0 {
            s.text(" AND ");
        }
        let lhs = c.where_expr.clone().unwrap_or_else(|| q(d, &c.name));
        s.key_eq(&lhs, b, c.bind_cast);
    }
    Some(())
}

/// 미리보기 본문(문장마다 `;` 줄 · 머리 주석).
pub(crate) fn preview_text(stmts: &[EditStmt], table: &str, key_kind: KeyKind) -> String {
    let n = |k: StmtKind| stmts.iter().filter(|s| s.kind == k).count();
    let mut out = format!(
        "-- {} {} · {} {} (DELETE {} · UPDATE {} · INSERT {})\n",
        t(Msg::GePreviewTable),
        table,
        stmts.len(),
        t(Msg::GePreviewStmts),
        n(StmtKind::Delete),
        n(StmtKind::Update),
        n(StmtKind::Insert)
    );
    if key_kind == KeyKind::AllColumns {
        out.push_str(&format!("-- {}\n", t(Msg::GePreviewAllKey)));
    } else if key_kind == KeyKind::Physical {
        out.push_str(&format!("-- {}\n", t(Msg::GePreviewRowid)));
    }
    for s in stmts {
        out.push_str(&s.preview);
        out.push_str(";\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★ 12-22: 예약어 후보(`F…` · `S…`) 바로 뒤가 다바이트 글자여도 패닉하지 않는다 — 종전엔 `sql[i..i + 4]` · `sql[i..i + 6]`이
    /// 글자 중간을 잘랐다(`F_한글명` 같은 열 이름 · `WITH 가 AS`).
    #[test]
    fn keyword_probe_survives_multibyte_text() {
        for sql in [
            "SELECT F_한글명 FROM t",
            "SELECT fa한 FROM t",
            "SELECT f한, fr한, fro한, from한 FROM t",
            "SELECT * FROM 한글표 WHERE f😀 = 1",
            "WITH 가 AS (SELECT 1 x FROM dual) SELECT * FROM 가",
            "s가나",
            "  se한",
            "selec한",
            "f",
            "",
        ] {
            let _ = analyze(sql);
            let _ = find_top_from(sql);
            let _ = select_end(sql);
        }
        // 판정은 그대로: 낱말 경계의 FROM만 · 앞 공백 뒤 SELECT의 끝.
        let s = "SELECT F_한글명, from한 FROM t";
        assert_eq!(find_top_from(s), s.rfind("FROM"));
        let s = "SELECT 한from, 한FROM한 FROM 한글표";
        assert_eq!(find_top_from(s), s.rfind("FROM"));
        assert_eq!(select_end("  select x"), Some(8));
        assert_eq!(select_end("  selec한"), None);
    }

    /// ★ 11-06: ClickHouse만 행 단위 DML이 없어 편집을 열지 않는다(다른 방언은 그대로).
    #[test]
    fn dialect_editable_blocks_clickhouse_only() {
        assert!(!dialect_editable(Dialect::Clickhouse));
        for d in [
            Dialect::Oracle,
            Dialect::Postgres,
            Dialect::Mssql,
            Dialect::Mysql,
            Dialect::Sqlite,
            Dialect::Duckdb,
            Dialect::Db2,
            Dialect::Odbc,
            Dialect::Access,
        ] {
            assert!(dialect_editable(d), "{d:?}");
        }
        assert!(ReadOnly::Dialect.text().contains("ClickHouse"));
    }

    #[test]
    fn analyze_single_table_only() {
        let ok =
            analyze("select * from EMP e where e.deptno = 10 order by 1").expect("single table");
        assert_eq!(ok.table, "EMP");
        assert!(ok.star);
        let ok = analyze("SELECT a.id, a.name FROM scott.emp a").expect("cols");
        assert_eq!(ok.cols, vec!["ID", "NAME"]);
        assert_eq!(ok.table, "scott.emp");
        assert_eq!(analyze("select * from a, b"), Err(ReadOnly::MultiTable));
        assert_eq!(
            analyze("select * from a join b on a.x=b.x"),
            Err(ReadOnly::MultiTable)
        );
        assert_eq!(analyze("select distinct x from a"), Err(ReadOnly::Distinct));
        assert_eq!(
            analyze("select x from a union select y from b"),
            Err(ReadOnly::SetOp)
        );
        assert_eq!(analyze("select count(*) from a"), Err(ReadOnly::Expression));
        assert_eq!(analyze("select x as y from a"), Err(ReadOnly::Expression));
        // ★ 150차: 열 + `*` 혼합은 MixedStar(이유 안내) · `A.*` 하나는 star 편집 가능.
        assert_eq!(
            analyze("select a.max_split_no, a.work_center, a.* from t a"),
            Err(ReadOnly::MixedStar)
        );
        assert_eq!(analyze("select *, x from a"), Err(ReadOnly::MixedStar));
        assert!(analyze("select a.* from t a").expect("star alias").star);
        assert_eq!(
            analyze("select x from (select 1 x from dual)"),
            Err(ReadOnly::Subquery)
        );
        assert_eq!(
            analyze("select x from a group by x"),
            Err(ReadOnly::Aggregate)
        );
        assert_eq!(analyze("update a set x = 1"), Err(ReadOnly::NotQuery));
        assert_eq!(analyze("select 1 from dual"), Err(ReadOnly::Expression));
        // 주석·문자열 안의 낱말은 무시.
        let ok =
            analyze("select * from t -- join nothing\n where s = 'a,b union'").expect("comment");
        assert_eq!(ok.table, "t");
        // WHERE 안 서브쿼리는 허용.
        assert!(analyze("select * from t where id in (select id from u)").is_ok());
    }

    fn cols() -> Vec<ColMeta> {
        vec![
            ColMeta::new(
                "ID",
                CellSpec::new("ID", CellKind::Number).not_null(),
                "NUMBER",
            ),
            ColMeta::new("NAME", CellSpec::text("NAME").max_len(10), "VARCHAR2(10)"),
            ColMeta::new("DT", CellSpec::new("DT", CellKind::DateTime), "DATE"),
            ColMeta::new(
                "MEMO",
                CellSpec::text("MEMO").default_expr("'x'"),
                "VARCHAR2(100)",
            ),
        ]
    }

    fn orig(row: usize, col: usize) -> Value {
        match col {
            0 => Value::Int(row as i64 + 1),
            1 => Value::Str(format!("n{row}")),
            2 => Value::Str("2026-01-01 00:00:00".into()),
            _ => Value::Null,
        }
    }

    /// ★ T-231 ④: 서버 키 사전 검사문 = 바꾼 키 값·추가 행 키만 · 키 안 바꾼 행·빈 키·삭제 행 원본과 같은 값 제외 · 없으면 None.
    #[test]
    fn server_key_check_collects_new_key_tuples_only() {
        let cols = cols();
        let inp = GenInput {
            dialect: Dialect::Oracle,
            table: "EMP",
            cols: &cols,
            key_cols: &[0],
            concurrency: Concurrency::Key,
            blobs: None,
        };
        let mut cs = ChangeSet::new(4);
        // 행 1의 키(2 → 7) · 행 0은 키 아닌 열만 · 행 2 삭제 · 추가 행 키 9 · 추가 행 키 빈 글(서버 기본값 → 제외).
        cs.set_cell(
            RowRef::Existing(1),
            0,
            Some("7".into()),
            Some(&Some("2".into())),
        );
        cs.set_cell(
            RowRef::Existing(0),
            1,
            Some("kim".into()),
            Some(&Some("n0".into())),
        );
        cs.toggle_delete(RowRef::Existing(2));
        cs.insert_row(None, vec![Some("9".into()), Some("new".into()), None, None]);
        cs.insert_row(
            None,
            vec![Some(String::new()), Some("x".into()), None, None],
        );
        let g = server_key_check(&inp, &cs, &orig).expect("check");
        assert_eq!(
            g.sql,
            "SELECT COUNT(*) FROM EMP WHERE (\"ID\" = :P1) OR (\"ID\" = :P2)"
        );
        assert_eq!(g.params.len(), 2);
        // 키 편집도 추가 행도 없으면 None.
        let mut cs2 = ChangeSet::new(4);
        cs2.set_cell(
            RowRef::Existing(0),
            1,
            Some("kim".into()),
            Some(&Some("n0".into())),
        );
        assert!(server_key_check(&inp, &cs2, &orig).is_none());
        // 삭제 행의 키(3)로 바꾸는 것은 DELETE가 먼저라 검사에서 뺀다 → None.
        let mut cs3 = ChangeSet::new(4);
        cs3.toggle_delete(RowRef::Existing(2));
        cs3.set_cell(
            RowRef::Existing(1),
            0,
            Some("3".into()),
            Some(&Some("2".into())),
        );
        assert!(server_key_check(&inp, &cs3, &orig).is_none());
    }

    #[test]
    fn generate_oracle_update_delete_insert() {
        let cols = cols();
        let mut cs = ChangeSet::new(4);
        cs.set_cell(
            RowRef::Existing(0),
            1,
            Some("kim".into()),
            Some(&Some("n0".into())),
        );
        cs.set_cell(
            RowRef::Existing(0),
            2,
            Some("2026-09-26 14:05:07".into()),
            None,
        );
        cs.toggle_delete(RowRef::Existing(2));
        let k = cs.insert_row(
            None,
            vec![
                Some("9".into()),
                Some("new".into()),
                Some("now".into()),
                None,
            ],
        );
        let inp = GenInput {
            dialect: Dialect::Oracle,
            table: "EMP",
            cols: &cols,
            key_cols: &[0],
            concurrency: Concurrency::Key,
            blobs: None,
        };
        let st = generate(&inp, &cs, &orig).expect("generate");
        assert_eq!(st.len(), 3);
        assert_eq!(st[0].kind, StmtKind::Delete);
        assert_eq!(st[0].req.sql, "DELETE FROM EMP WHERE \"ID\" = :P1");
        assert_eq!(st[0].preview, "DELETE FROM EMP WHERE \"ID\" = 3");
        assert_eq!(
            st[0].guard.as_ref().map(|g| g.sql.as_str()),
            Some("SELECT COUNT(*) FROM EMP WHERE \"ID\" = :P1"),
            "사전 검사문 = 같은 WHERE의 COUNT"
        );
        assert_eq!(st[0].guard.as_ref().map(|g| g.params.len()), Some(1));
        assert!(st[0].label.starts_with("DELETE #3"));
        assert_eq!(st[1].kind, StmtKind::Update);
        assert_eq!(
            st[1].req.sql,
            "UPDATE EMP SET \"NAME\" = :P1, \"DT\" = :P2 WHERE \"ID\" = :P3"
        );
        assert_eq!(st[1].req.params.len(), 3);
        assert_eq!(st[1].req.params[1].ty, VarType::Date);
        assert_eq!(
            st[1].preview,
            "UPDATE EMP SET \"NAME\" = 'kim', \"DT\" = TO_DATE('2026-09-26 14:05:07','YYYY-MM-DD HH24:MI:SS') WHERE \"ID\" = 1"
        );
        assert_eq!(st[2].kind, StmtKind::Insert);
        assert_eq!(st[2].row, RowRef::Inserted(k));
        // MEMO = NULL + 기본값 있음 → 열 생략 · DT = now → SYSDATE 식(바인드 아님).
        assert_eq!(
            st[2].req.sql,
            "INSERT INTO EMP (\"ID\", \"NAME\", \"DT\") VALUES (:P1, :P2, SYSDATE)"
        );
        assert_eq!(st[2].req.params.len(), 2);
        assert_eq!(st[2].req.params[0].value, Value::Int(9));
        assert!(st[2].guard.is_none(), "INSERT는 사전 검사 없음");
    }

    /// 유일성 사전 검사(D-215): 키 값을 이미 있는 다른 행의 키로 바꾸면 적용 전에 거부 · NULL 키는 비교 제외.
    #[test]
    fn duplicate_key_among_pending_is_rejected() {
        let cols = cols();
        let inp = GenInput {
            dialect: Dialect::Sqlite,
            table: "t",
            cols: &cols,
            key_cols: &[0],
            concurrency: Concurrency::Key,
            blobs: None,
        };
        let mut cs = ChangeSet::new(4);
        // 행 0(ID=1)의 키를 2로 → 행 1(ID=2)과 충돌(행 1도 손댔을 때 비교 대상에 든다).
        cs.set_cell(
            RowRef::Existing(0),
            0,
            Some("2".into()),
            Some(&Some("1".into())),
        );
        cs.set_cell(RowRef::Existing(1), 1, Some("zz".into()), None);
        let err = generate(&inp, &cs, &orig).expect_err("dup");
        assert!(err.contains("#1") && err.contains("#2"), "{err}");
        // 추가 행이 기존 행 키와 같아도 거부.
        let mut cs2 = ChangeSet::new(4);
        cs2.set_cell(RowRef::Existing(2), 1, Some("q".into()), None);
        cs2.insert_row(None, vec![Some("3".into()), Some("n".into()), None, None]);
        assert!(generate(&inp, &cs2, &orig).is_err());
        // NULL 키는 비교 제외.
        let mut cs3 = ChangeSet::new(4);
        cs3.insert_row(None, vec![None, Some("a".into()), None, None]);
        cs3.insert_row(None, vec![None, Some("b".into()), None, None]);
        assert!(generate(&inp, &cs3, &orig).is_ok());
    }

    /// 별칭 포착(주입 한정자) · 인용 별칭은 None.
    #[test]
    fn analyze_alias() {
        assert_eq!(
            analyze("select a, b from t x where x.a = 1")
                .expect("ok")
                .alias,
            Some("X".into())
        );
        assert_eq!(analyze("select * from t").expect("ok").alias, None);
        assert_eq!(
            analyze("select * from t as q").expect("ok").alias,
            Some("Q".into())
        );
        assert_eq!(analyze("select * from t \"Q\"").expect("ok").alias, None);
    }

    /// 🔧 09-26(사용자 Linux 실기 · ORA-00923): select 목록이 `--` 줄 주석으로 끝나면 주입문이 주석 줄 끝에 붙고 `FROM`까지 삼켜졌다.
    /// 주입은 **마지막 코드 문자 바로 뒤**(뒤따르는 주석 앞)에 · 원문 공백·줄바꿈 보존 · `*` 판정은 주석을 뺀 코드로.
    #[test]
    fn inject_keeps_trailing_line_comment_out_of_the_way() {
        let rid = physical_cols(Dialect::Oracle);
        // 사용자 원문 그대로(탭 · 두 줄 주석 · 조건 주석).
        let src = "--\t샘플 생성\nSELECT\n\t*\n--\tSELECT DISTINCT A.PLAN_VER_ID\nFROM\n\tDEMO_JOB A\nWHERE 1=1\n-- AND A.PLAN_VER_ID\t=\t'VER_202606_PW26_V01'\nAND A.PLAN_VER_ID\t=\t'VER_202607_W27_V06'\nAND\tA.TIME_INDEX\t=\t1\nAND\tA.IN_ITEM_CD\t=\t'ITEM0001@ACME'";
        let tg = analyze(src).expect("ok");
        let got = inject(src, &tg, Dialect::Oracle, &rid).expect("inject");
        assert_eq!(
            got,
            "--\t샘플 생성\nSELECT\n\tA.*, A.ROWID\n--\tSELECT DISTINCT A.PLAN_VER_ID\nFROM\n\tDEMO_JOB A\nWHERE 1=1\n-- AND A.PLAN_VER_ID\t=\t'VER_202606_PW26_V01'\nAND A.PLAN_VER_ID\t=\t'VER_202607_W27_V06'\nAND\tA.TIME_INDEX\t=\t1\nAND\tA.IN_ITEM_CD\t=\t'ITEM0001@ACME'"
        );
        // 별 아닌 목록이 주석으로 끝나는 경우 · 블록 주석 · 주석 뒤 줄바꿈 없이 FROM이 오는 경우.
        let src = "SELECT a -- c\nFROM t";
        let tg = analyze(src).expect("ok");
        assert_eq!(
            inject(src, &tg, Dialect::Oracle, &rid).as_deref(),
            Some("SELECT a, ROWID -- c\nFROM t")
        );
        let src = "SELECT a /* c */ FROM t";
        let tg = analyze(src).expect("ok");
        assert_eq!(
            inject(src, &tg, Dialect::Oracle, &rid).as_deref(),
            Some("SELECT a, ROWID /* c */ FROM t")
        );
        let src = "SELECT * /* all */\nFROM emp e";
        let tg = analyze(src).expect("ok");
        assert_eq!(
            inject(src, &tg, Dialect::Oracle, &rid).as_deref(),
            Some("SELECT E.*, E.ROWID /* all */\nFROM emp e")
        );
    }

    /// 숨은 열 주입(87 §13 · T-231): 원본 열 뒤에 덧붙임 · `*`는 Oracle 규칙으로 `<별칭|테이블>.*` · 주석·문자열 안 FROM 무시 · PG = ctid+xmin.
    #[test]
    fn inject_hidden_columns() {
        let rid = physical_cols(Dialect::Oracle);
        let tg = analyze("select a, b from t").expect("ok");
        assert_eq!(
            inject(
                "select a, b from t",
                &tg,
                Dialect::Oracle,
                &[HiddenCol::Key("ID".into())]
            )
            .as_deref(),
            Some("select a, b, \"ID\" from t")
        );
        let tg = analyze("SELECT * FROM emp e WHERE x = 1").expect("ok");
        assert_eq!(
            inject(
                "SELECT * FROM emp e WHERE x = 1",
                &tg,
                Dialect::Oracle,
                &rid
            )
            .as_deref(),
            Some("SELECT E.*, E.ROWID FROM emp e WHERE x = 1")
        );
        let tg = analyze("select * from s.t").expect("ok");
        assert_eq!(
            inject("select * from s.t", &tg, Dialect::Oracle, &rid).as_deref(),
            Some("select s.t.*, ROWID from s.t")
        );
        let src =
            "/* c */ select a from t -- from x\n where n = 'x from y' and b in (select 1 from u)";
        let tg = analyze(src).expect("ok");
        assert_eq!(
            inject(src, &tg, Dialect::Oracle, &rid).as_deref(),
            Some("/* c */ select a, ROWID from t -- from x\n where n = 'x from y' and b in (select 1 from u)")
        );
        let tg = analyze("select a from t").expect("ok");
        assert_eq!(
            inject(
                "select a from t",
                &tg,
                Dialect::Postgres,
                &physical_cols(Dialect::Postgres)
            )
            .as_deref(),
            Some("select a, ctid, xmin from t")
        );
        assert_eq!(
            inject(
                "select a from t",
                &tg,
                Dialect::Sqlite,
                &physical_cols(Dialect::Sqlite)
            )
            .as_deref(),
            Some("select a, rowid from t")
        );
        assert!(physical_cols(Dialect::Mssql).is_empty(), "D-218");
        assert!(inject("select a from t", &tg, Dialect::Oracle, &[]).is_none());
        assert!(same_stmt(
            "select a, rowid from t;\n",
            " select a, rowid from t"
        ));
    }

    /// 물리 식별자 WHERE = 인용 없는 식 · PG는 문자열 바인드 + 캐스트 · 숨은 열은 SET/INSERT에 없다 · 사전 검사도 같은 WHERE.
    #[test]
    fn generate_physical_where_and_cast() {
        let mut cols = cols();
        let mut rid = ColMeta::new("ROWID", CellSpec::text("ROWID"), "ROWID");
        rid.mark_hidden(&physical_cols(Dialect::Oracle)[0]);
        cols.push(rid);
        let orig5 = |r: usize, c: usize| -> Value {
            if c == 4 {
                Value::Str("AAAB".into())
            } else {
                orig(r, c)
            }
        };
        let mut cs = ChangeSet::new(5);
        cs.set_cell(RowRef::Existing(0), 1, Some("kim".into()), None);
        cs.insert_row(
            None,
            vec![
                Some("9".into()),
                Some("n".into()),
                None,
                None,
                Some("ZZ".into()),
            ],
        );
        let inp = GenInput {
            dialect: Dialect::Oracle,
            table: "EMP",
            cols: &cols,
            key_cols: &[4],
            concurrency: Concurrency::Key,
            blobs: None,
        };
        let st = generate(&inp, &cs, &orig5).expect("generate");
        assert_eq!(
            st[0].req.sql,
            "UPDATE EMP SET \"NAME\" = :P1 WHERE ROWID = :P2"
        );
        assert_eq!(st[0].req.params[1].value, Value::Str("AAAB".into()));
        assert_eq!(
            st[0].guard.as_ref().map(|g| g.sql.as_str()),
            Some("SELECT COUNT(*) FROM EMP WHERE ROWID = :P1")
        );
        assert!(st[0].label.contains("ROWID=AAAB"));
        assert!(
            !st[1].req.sql.contains("ROWID"),
            "숨은 열은 INSERT에 없다: {}",
            st[1].req.sql
        );
        // PG: ctid + xmin · 캐스트.
        let mut pcols = self::tests::cols();
        for h in physical_cols(Dialect::Postgres) {
            let HiddenCol::Physical { name, .. } = &h else {
                unreachable!()
            };
            let mut c = ColMeta::new(*name, CellSpec::text(*name), *name);
            c.mark_hidden(&h);
            pcols.push(c);
        }
        let porig = |r: usize, c: usize| -> Value {
            match c {
                4 => Value::Str("(0,1)".into()),
                5 => Value::Int(777),
                _ => orig(r, c),
            }
        };
        let mut cs = ChangeSet::new(6);
        cs.set_cell(RowRef::Existing(0), 1, Some("kim".into()), None);
        let inp = GenInput {
            dialect: Dialect::Postgres,
            table: "emp",
            cols: &pcols,
            key_cols: &[4, 5],
            concurrency: Concurrency::Key,
            blobs: None,
        };
        let st = generate(&inp, &cs, &porig).expect("generate");
        assert_eq!(
            st[0].req.sql,
            "UPDATE emp SET \"NAME\" = $1 WHERE ctid = ($2::text)::tid AND xmin = ($3::text)::xid"
        );
        assert_eq!(
            st[0].preview,
            "UPDATE emp SET \"NAME\" = 'kim' WHERE ctid = ('(0,1)'::text)::tid AND xmin = (777::text)::xid"
        );
        let pv = preview_text(&st, "emp", KeyKind::Physical);
        assert!(pv.contains(&t(Msg::GePreviewRowid).to_string()));
    }

    /// D-215 ②: 키 열을 바꾸는 UPDATE가 먼저 · 동시성 = 수정 열/전 열의 옛 값을 WHERE에.
    #[test]
    fn key_edit_first_and_concurrency() {
        let cols = cols();
        let mut cs = ChangeSet::new(4);
        cs.set_cell(RowRef::Existing(0), 1, Some("a".into()), None); // 행 0 = 이름만
        cs.set_cell(RowRef::Existing(1), 0, Some("7".into()), None); // 행 1 = 키 변경
        let inp = GenInput {
            dialect: Dialect::Oracle,
            table: "EMP",
            cols: &cols,
            key_cols: &[0],
            concurrency: Concurrency::Key,
            blobs: None,
        };
        let st = generate(&inp, &cs, &orig).expect("generate");
        assert_eq!(st[0].row, RowRef::Existing(1), "키 변경 행 먼저");
        assert_eq!(st[1].row, RowRef::Existing(0));
        // KeyOld: 수정한 열(NAME)의 옛 값 추가 · 키 열 자체는 중복하지 않음.
        let inp = GenInput {
            concurrency: Concurrency::KeyOld,
            ..inp
        };
        let st = generate(&inp, &cs, &orig).expect("generate");
        assert_eq!(
            st[1].req.sql,
            "UPDATE EMP SET \"NAME\" = :P1 WHERE \"ID\" = :P2 AND \"NAME\" = :P3"
        );
        assert_eq!(st[1].req.params[2].value, Value::Str("n0".into()));
        assert_eq!(
            st[0].req.sql,
            "UPDATE EMP SET \"ID\" = :P1 WHERE \"ID\" = :P2"
        );
        assert_eq!(
            st[1].guard.as_ref().map(|g| g.sql.as_str()),
            Some("SELECT COUNT(*) FROM EMP WHERE \"ID\" = :P1 AND \"NAME\" = :P2")
        );
        // AllOld: 비교 가능한 모든 열(NULL = IS NULL) · DELETE에도.
        let inp = GenInput {
            concurrency: Concurrency::AllOld,
            ..inp
        };
        let mut cs2 = ChangeSet::new(4);
        cs2.toggle_delete(RowRef::Existing(0));
        let st = generate(&inp, &cs2, &orig).expect("generate");
        assert_eq!(
            st[0].req.sql,
            "DELETE FROM EMP WHERE \"ID\" = :P1 AND \"NAME\" = :P2 AND \"DT\" = :P3 AND \"MEMO\" IS NULL"
        );
    }

    /// 시간대 붙은 시각 = 글 바인드 + 방언의 변환식(형식을 문장에 적는다 · T-533).
    #[test]
    fn time_zone_values_are_wrapped_per_dialect() {
        let v = Some("2025-01-02 03:04:05 -05:30".to_string());
        assert!(matches!(
            bound_of(&v, CellKind::DateTime, Dialect::Oracle),
            Bound::Tz(_)
        ));
        // 오프셋이 없으면 종전 길.
        let plain = Some("2025-01-02 03:04:05".to_string());
        assert!(matches!(
            bound_of(&plain, CellKind::DateTime, Dialect::Oracle),
            Bound::Val(..)
        ));
        let sql = |d: Dialect, text: &str| {
            let mut s = Sink::new(d);
            s.text("SET c = ");
            s.value(Bound::Tz(text.to_string()));
            (s.sql.clone(), s.preview.clone(), s.params[0].value.clone())
        };
        let (q, p, b) = sql(Dialect::Oracle, "2025-01-02 03:04:05 -05:30");
        assert_eq!(
            q,
            "SET c = TO_TIMESTAMP_TZ(:P1, 'YYYY-MM-DD HH24:MI:SS.FF TZH:TZM')"
        );
        assert_eq!(b, Value::Str("2025-01-02 03:04:05.0 -05:30".into()));
        assert!(
            p.contains("TO_TIMESTAMP_TZ('2025-01-02 03:04:05.0 -05:30'"),
            "{p}"
        );
        let (_, _, b) = sql(Dialect::Oracle, "2025-01-02 03:04:05.000001 +09:00");
        assert_eq!(b, Value::Str("2025-01-02 03:04:05.000001 +09:00".into()));
        let (q, _, b) = sql(Dialect::Postgres, "2025-01-02 03:04:05 -05:30");
        assert_eq!(q, "SET c = ($1::text)::timestamptz");
        assert_eq!(b, Value::Str("2025-01-02 03:04:05 -05:30".into()));
        let (q, _, _) = sql(Dialect::Mssql, "2025-01-02 03:04:05 -05:30");
        assert_eq!(q, "SET c = CAST(@GE1 AS DATETIMEOFFSET)");
        let (q, _, _) = sql(Dialect::Sqlite, "2025-01-02 03:04:05 -05:30");
        assert_eq!(q, "SET c = ?");
    }

    /// 지수 표기 입력은 자릿수 그대로 십진 글로 풀려 묶인다(f64를 거치지 않는다 · 11-29 실서버).
    #[test]
    fn exponent_input_expands_exactly() {
        for (s, want) in [
            ("1E2", "100"),
            ("9.99E125", &format!("999{}", "0".repeat(123))[..]),
            ("-1e35", &format!("-1{}", "0".repeat(35))[..]),
            ("1e-3", "0.001"),
            ("12.5e1", "125"),
            ("12.5e-1", "1.25"),
            ("1.2300E0", "1.23"),
            ("+5e0", "5"),
            ("0e5", "0"),
            ("-0.0e3", "0"),
            (".5e1", "5"),
            ("5.e-1", "0.5"),
        ] {
            assert_eq!(expand_exponent(s).as_deref(), Some(want), "{s}");
        }
        for s in ["e5", "1e", "1e999", "abc", "1.2.3e1", "1e2e3", "--1e2"] {
            assert_eq!(expand_exponent(s), None, "{s}");
        }
        // 묶음 값: 정수로 읽히는 글 = 정수 · 지수 표기 = 십진 글(f64 아님) · 풀 수 없으면 종전 길.
        let b = |s: &str| bound_of(&Some(s.to_string()), CellKind::Number, Dialect::Oracle);
        assert!(matches!(b("9.99E125"), Bound::Val(Value::Decimal(d), _) if d.len() == 126));
        assert!(matches!(b("1E2"), Bound::Val(Value::Decimal(d), _) if d == "100"));
        assert!(matches!(b("1e999"), Bound::Val(Value::Float(_), _)));
        assert!(matches!(b("42"), Bound::Val(Value::Int(42), _)));
    }

    /// ★ T-532: PostgreSQL에서 처음 조회가 글로 왔으면(열 타입 이름이 전부 빔) 재조회도 서버 출력 글로 받는다 —
    /// 타입 이름이 있으면(바인드 조회 = 바이너리) · 다른 방언이면 종전 그대로.
    #[test]
    fn refetch_pg_text_result_reads_server_text() {
        let text_cols: Vec<ColMeta> = ["id", "ts"]
            .iter()
            .map(|n| ColMeta::new(*n, CellSpec::text(*n), ""))
            .collect();
        let cs = ChangeSet::new(2);
        let o = |_: usize, _: usize| Value::Str("1".into());
        let mk = |dialect, cols: &[ColMeta]| {
            let inp = GenInput {
                dialect,
                table: "t",
                cols,
                key_cols: &[0],
                concurrency: Concurrency::Key,
                blobs: None,
            };
            refetch_batch(&inp, &cs, &o, &[RowRef::Existing(0)])
                .expect("batch")
                .sql
        };
        assert_eq!(
            mk(Dialect::Postgres, &text_cols),
            "SELECT 0, CASE WHEN \"id\" IS NULL THEN NULL ELSE format('%s', \"id\") END, \
             CASE WHEN \"ts\" IS NULL THEN NULL ELSE format('%s', \"ts\") END FROM t WHERE \"id\" = $1"
        );
        let mut typed = text_cols.clone();
        typed[1].type_name = "timestamptz".into();
        assert_eq!(
            mk(Dialect::Postgres, &typed),
            "SELECT 0, \"id\", \"ts\" FROM t WHERE \"id\" = $1"
        );
        assert!(!mk(Dialect::Sqlite, &text_cols).contains("format("));
        assert!(pg_text_result(Dialect::Postgres, &text_cols));
        assert!(!pg_text_result(Dialect::Postgres, &[]));
    }

    /// 행 단위 재조회 문장(87 §12-4): 기존 행 = 키 원본 값(키를 고쳤으면 새 값) · 추가 행 = 입력한 키 · 키 비었으면/물리 식별자 추가 행/식이면 None.
    #[test]
    fn refetch_stmt_cases() {
        let cols = cols();
        let mut cs = ChangeSet::new(4);
        cs.set_cell(RowRef::Existing(0), 1, Some("kim".into()), None);
        cs.set_cell(RowRef::Existing(1), 0, Some("7".into()), None); // 키 변경
        let k = cs.insert_row(None, vec![Some("9".into()), Some("n".into()), None, None]);
        let k2 = cs.insert_row(None, vec![None, Some("n".into()), None, None]);
        let inp = GenInput {
            dialect: Dialect::Oracle,
            table: "EMP",
            cols: &cols,
            key_cols: &[0],
            concurrency: Concurrency::Key,
            blobs: None,
        };
        let r0 = refetch_stmt(&inp, &cs, &orig, RowRef::Existing(0)).expect("row 0");
        assert_eq!(
            r0.sql,
            "SELECT \"ID\", \"NAME\", \"DT\", \"MEMO\" FROM EMP WHERE \"ID\" = :P1"
        );
        assert_eq!(r0.params[0].value, Value::Int(1));
        let r1 = refetch_stmt(&inp, &cs, &orig, RowRef::Existing(1)).expect("row 1");
        assert_eq!(r1.params[0].value, Value::Int(7), "고친 키 = 새 값");
        let ri = refetch_stmt(&inp, &cs, &orig, RowRef::Inserted(k)).expect("inserted");
        assert_eq!(ri.params[0].value, Value::Int(9));
        assert!(
            refetch_stmt(&inp, &cs, &orig, RowRef::Inserted(k2)).is_none(),
            "키 비었음"
        );
        // ★ 묶음(T-182): 순번 열 + UNION ALL · 바인드 번호는 문장 전체에서 이어진다 · 하나라도 못 만들면 None.
        let b = refetch_batch(
            &inp,
            &cs,
            &orig,
            &[
                RowRef::Existing(0),
                RowRef::Existing(1),
                RowRef::Inserted(k),
            ],
        )
        .expect("batch");
        assert_eq!(
            b.sql,
            "SELECT 0, \"ID\", \"NAME\", \"DT\", \"MEMO\" FROM EMP WHERE \"ID\" = :P1 UNION ALL \
             SELECT 1, \"ID\", \"NAME\", \"DT\", \"MEMO\" FROM EMP WHERE \"ID\" = :P2 UNION ALL \
             SELECT 2, \"ID\", \"NAME\", \"DT\", \"MEMO\" FROM EMP WHERE \"ID\" = :P3"
        );
        let vals: Vec<Value> = b.params.iter().map(|p| p.value.clone()).collect();
        assert_eq!(vals, vec![Value::Int(1), Value::Int(7), Value::Int(9)]);
        assert!(refetch_batch(
            &inp,
            &cs,
            &orig,
            &[RowRef::Existing(0), RowRef::Inserted(k2)]
        )
        .is_none());
        assert!(refetch_batch(&inp, &cs, &orig, &[]).is_none());
        // 조각 크기: 설정과 바인드 상한(행 × 키 열 ≤ 900) 가운데 작은 쪽 · 최소 1.
        assert_eq!(refetch_chunk(50, 1), 50);
        assert_eq!(refetch_chunk(200, 6), 150);
        assert_eq!(refetch_chunk(1, 1), 1);
        assert_eq!(refetch_chunk(0, 0), 1);
        // 결과 가르기: 맨 앞 열 = 순번(정수 · 십진 글 모두) → 떼고 자리별로 · 범위 밖·읽을 수 없는 순번 = None.
        let col = |n: &str| nsql_core::Column {
            name: n.into(),
            type_name: String::new(),
        };
        let rs = nsql_core::ResultSet {
            columns: vec![col("0"), col("ID"), col("NAME")],
            rows: vec![
                vec![Value::Int(1), Value::Int(7), Value::Str("b".into())],
                vec![
                    Value::Decimal("0".into()),
                    Value::Int(1),
                    Value::Str("a".into()),
                ],
                vec![Value::Int(1), Value::Int(7), Value::Str("dup".into())],
            ],
        };
        let parts = split_tagged(rs.clone(), 3).expect("split");
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].columns.len(), 2);
        assert_eq!(
            parts[0].rows,
            vec![vec![Value::Int(1), Value::Str("a".into())]]
        );
        assert_eq!(
            parts[1].rows.len(),
            2,
            "같은 순번 둘 = 키가 두 행에 걸린다 → 호스트가 전체 재조회"
        );
        assert!(
            parts[2].rows.is_empty(),
            "행 없음 = 그 행이 사라졌다 → 호스트가 전체 재조회"
        );
        assert!(split_tagged(rs, 1).is_none(), "순번이 범위 밖");
        let bad = nsql_core::ResultSet {
            columns: vec![col("0"), col("ID")],
            rows: vec![vec![Value::Null, Value::Int(1)]],
        };
        assert!(split_tagged(bad, 1).is_none());
        // 물리 식별자: 기존 행 = ROWID · 추가 행 = None · NULL 키 = IS NULL.
        let mut pc = self::tests::cols();
        let mut rid = ColMeta::new("ROWID", CellSpec::text("ROWID"), "ROWID");
        rid.mark_hidden(&physical_cols(Dialect::Oracle)[0]);
        pc.push(rid);
        let inp = GenInput {
            cols: &pc,
            key_cols: &[4],
            ..inp
        };
        let o5 = |r: usize, c: usize| {
            if c == 4 {
                Value::Str("AAAB".into())
            } else {
                orig(r, c)
            }
        };
        let cs5 = ChangeSet::new(5);
        let r = refetch_stmt(&inp, &cs5, &o5, RowRef::Existing(0)).expect("rowid");
        assert_eq!(
            r.sql,
            "SELECT \"ID\", \"NAME\", \"DT\", \"MEMO\", ROWID FROM EMP WHERE ROWID = :P1"
        );
        let mut cs6 = ChangeSet::new(5);
        let k = cs6.insert_row(None, vec![Some("1".into()), None, None, None, None]);
        assert!(refetch_stmt(&inp, &cs6, &o5, RowRef::Inserted(k)).is_none());
        let inp = GenInput {
            cols: &cols,
            key_cols: &[3],
            ..inp
        };
        let r = refetch_stmt(&inp, &cs5, &orig, RowRef::Existing(0)).expect("null key");
        assert!(r.sql.ends_with("WHERE \"MEMO\" IS NULL"), "{}", r.sql);
    }

    /// 시각 바인드 타입: Oracle = DATE(소수 초 없을 때) · SQL Server/PG = TIMESTAMP(DATE로 선언하면 시각이 잘린다 · 09-26).
    #[test]
    fn datetime_bind_type_by_dialect() {
        let v = Some("2026-09-26 10:11:12".to_string());
        let ty = |d: Dialect| match bound_of(&v, CellKind::DateTime, d) {
            Bound::Val(_, t) => t,
            Bound::Expr(_) | Bound::Tz(_) => VarType::Auto,
        };
        assert_eq!(ty(Dialect::Oracle), VarType::Date);
        assert_eq!(ty(Dialect::Mssql), VarType::Timestamp);
        assert_eq!(ty(Dialect::Postgres), VarType::Timestamp);
        assert_eq!(ty(Dialect::Sqlite), VarType::Timestamp);
        let f = Some("2026-09-26 10:11:12.5".to_string());
        assert!(matches!(
            bound_of(&f, CellKind::DateTime, Dialect::Oracle),
            Bound::Val(_, VarType::Timestamp)
        ));
        assert!(matches!(
            bound_of(&v, CellKind::Date, Dialect::Mssql),
            Bound::Val(_, VarType::Date)
        ));
    }

    #[test]
    fn generate_markers_and_null_key() {
        let cols = cols();
        let mut cs = ChangeSet::new(4);
        cs.set_cell(RowRef::Existing(1), 3, Some("m".into()), None);
        let key_all = [0usize, 1, 2, 3];
        for (d, want) in [
            (Dialect::Postgres, "UPDATE t SET \"MEMO\" = $1 WHERE \"ID\" = $2 AND \"NAME\" = $3 AND \"DT\" = $4 AND \"MEMO\" IS NULL"),
            (Dialect::Mssql, "UPDATE t SET [MEMO] = @GE1 WHERE [ID] = @GE2 AND [NAME] = @GE3 AND [DT] = @GE4 AND [MEMO] IS NULL"),
            (Dialect::Sqlite, "UPDATE t SET \"MEMO\" = ? WHERE \"ID\" = ? AND \"NAME\" = ? AND \"DT\" = ? AND \"MEMO\" IS NULL"),
        ] {
            let inp = GenInput {
                dialect: d,
                table: "t",
                cols: &cols,
                key_cols: &key_all,
                concurrency: Concurrency::Key,
                blobs: None,
            };
            let st = generate(&inp, &cs, &orig).expect("generate");
            assert_eq!(st[0].req.sql, want, "{d:?}");
            assert_eq!(st[0].req.params.len(), 4);
        }
        let pv = preview_text(&[], "t", KeyKind::AllColumns);
        assert!(pv.lines().count() >= 2);
    }

    #[test]
    fn value_text_and_bound() {
        assert_eq!(value_text(&Value::Null), None);
        assert_eq!(value_text(&Value::Int(3)), Some("3".into()));
        assert!(matches!(
            bound_of(&Some("1.5".into()), CellKind::Number, Dialect::Oracle),
            Bound::Val(Value::Decimal(_), _)
        ));
        assert!(matches!(
            bound_of(&Some("2e3".into()), CellKind::Number, Dialect::Oracle),
            Bound::Val(Value::Decimal(d), _) if d == "2000"
        ));
        assert!(
            matches!(bound_of(&Some("today".into()), CellKind::Date, Dialect::Postgres), Bound::Expr(e) if e == "CURRENT_DATE")
        );
        assert_eq!(
            literal(
                &Value::Str("2026-09-26".into()),
                VarType::Date,
                Dialect::Postgres
            ),
            "DATE '2026-09-26'"
        );
        assert_eq!(
            literal(
                &Value::Str("2026-09-26 01:02:03".into()),
                VarType::Date,
                Dialect::Mssql
            ),
            "'2026-09-26T01:02:03'"
        );
    }
}
