//! **자동 완성 문맥·랭킹**(docs/47 §6 · docs/76 · 사용자 09-23 "가장 보편적이고 친숙도가 높은 방식") — 순수 함수.
//!
//! - [`context_at`]: 캐럿 문장([`crate::statement_at_in`])만 보고 **문맥**을 정한다 — `alias.`/`table.`/`schema.` 뒤 = 멤버 ·
//!   `FROM/JOIN/UPDATE/INTO/DELETE FROM` 뒤 = 관계 · 문장 시작 = 키워드 · 그 밖 = 식(컬럼·함수·키워드·문서 심볼).
//!   문자열/주석 안 = 없음. alias 표(`[schema.]table [AS] alias` · CTE)도 여기서.
//! - [`score`]/[`rank`]: 정확 > 접두 > 단어 경계(`_`·camel) > 포함 > 약어 퍼지(`s_c` → `sales_customer`) · 같은 등급은 MRU > 짧은 것 > 이름.
//!   한글 질의는 자모열([`nsql_core::hangul`]).
//! - 키워드 표 [`KEYWORDS`](ANSI + 방언 공통 · 대문자).

use crate::lexer::{classify, dollar_body_at, is_ident_char, Class};
use crate::outline::{words, Word};
use crate::split::statement_at_in;
use nsql_core::Dialect;
use std::ops::Range;

/// 캐럿 문맥 종류.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CtxKind {
    /// 문자열·주석 안 — 팝업 없음.
    None,
    /// `qualifier.` 뒤 — qualifier = alias·테이블·스키마·패키지(점 앞 마지막 이름 · `a.b.` 는 전체 `a.b`).
    Member { qualifier: String },
    /// 관계 자리(FROM/JOIN/UPDATE/INTO/DELETE FROM/DESC 뒤) — 테이블·뷰·시노님·스키마·CTE.
    Relation,
    /// 문장 시작(앞에 낱말 없음) — 키워드·명령.
    Start,
    /// 식(SELECT 목록·WHERE·ON·SET …) — 컬럼(alias 표)·함수·키워드·문서 심볼.
    Expr,
    /// ★ 관계의 **별칭을 적는 자리**(`FROM t A|` · `JOIN s.t x|` · `FROM t@link A|` · 사용자 11-19 "별칭 자리에 컬럼이 나온다"):
    /// 여기 올 수 있는 것은 새 별칭 이름이거나 다음 절의 키워드(`WHERE` · `JOIN` · `ON` · `AS` …)뿐 — 호스트는 **키워드만** 낸다
    /// (컬럼·함수·객체·문서 낱말 없음). 점 뒤(`FROM t A.|`)는 [`CtxKind::None`].
    AliasSlot,
    /// ★ 특정 종류의 객체만 고르는 자리(10-01 ⑩ · [`Want`]): `USE |` = 데이터베이스 · `ALTER SESSION SET CURRENT_SCHEMA = |`·
    /// `SET search_path TO |` = 스키마 · `EXEC|CALL |` = 루틴 · `DROP VIEW |` 등 = 그 종류.
    Want(Want),
    /// ★ 사용자 루틴의 인자 자리(T-317 10-08): `EXEC [s.]proc |` · `, |` — 시스템 표에 없는 루틴. 호스트가 메타의 인자
    /// (`ArgState` · 없으면 요청 + "불러오는 중")에서 아직 안 쓴 것을 낸다. `routine` = 적힌 이름 그대로(`dbo.PROC_TEST`).
    ExecArgs { routine: String },
}

/// ★ `CtxKind::Want`가 고르는 것(10-01 ⑩) — 호스트가 메타 저장소에서 그 종류만 낸다(키워드 없음).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// 데이터베이스 목록(SQL Server `sys.databases` · MySQL = 스키마).
    Database,
    /// 스키마 목록.
    Schema,
    /// 프로시저·함수(·Oracle 패키지) + 스키마 · SQL Server `sp_*` 시스템 프로시저.
    Routine,
    /// 한 종류(`nsql_catalog::ObjectKind::parse`가 아는 코드 · `view`·`procedure`·`sequence` …).
    Kind(&'static str),
    /// ★ SQL Server 시스템 프로시저의 **파라미터**(T-316 10-08): `EXEC [sys.]sp_x |` · `, |` · `@…` 자리 — 값 = 표의 프로시저 이름 ·
    /// 호스트는 [`crate::builtins::proc_params`]에서 아직 안 쓴 `@파라미터`를 낸다(메타 불필요).
    ProcParam(&'static str),
    /// ★ 자료형 자리(사용자 10-09 "기본 변수형 자동완성"): `CAST(x AS |` · `DECLARE @x |` · PL/SQL 선언부 `v_x |` · 루틴 파라미터
    /// `p IN |` · `RETURN |`/`RETURNS |` · `CREATE TABLE t (c |` · `ALTER TABLE … ADD c |` · `VAR x |` · PG `::|`. 호스트는 방언의
    /// 내장 자료형([`crate::builtins::types`]) + 메타의 사용자 정의 타입(`ObjectKind::Type` · 현재 스키마 + `스키마.`)을 낸다.
    DataType,
    /// ★ Oracle **DB 링크 자리**(사용자 11-19 "`테이블@` 뒤에 링크 목록"): `FROM [s.]t@|` · `JOIN t@LN|` — 관계 이름에 바로 붙은 `@` 뒤.
    /// 호스트는 메타의 `ObjectKind::DbLink`(현재 스키마 + PUBLIC)를 내고 설명 칸에 host를 보인다. 접두·치환 구간에 `@`는 없다.
    DbLink,
    /// ★ `COLLATE |` 뒤 = 정렬 이름(사용자 10-09): 방언의 정적 표([`crate::builtins::collations`]) · 메타 불필요.
    Collation,
    /// ★ `이름%|` 뒤(Oracle PL/SQL · PL/pgSQL · 사용자 10-09) = `TYPE` · `ROWTYPE`(앵커 속성) · 메타 불필요.
    TypeAttr,
}

/// alias 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alias {
    pub alias: String,
    pub schema: Option<String>,
    pub table: String,
    /// CTE/서브쿼리(카탈로그에 없음).
    pub local: bool,
    /// ★ 캐럿 블록에서 **몇 층 바깥**의 별칭인가(11-19 · [`alias_table_scoped`]만 채운다 · 0 = 캐럿이 든 블록(별칭이 있는 가장 안쪽 층) ·
    /// 문장 전체 표 = 전부 0) — bare `*` 펼치기는 0층만 대상이다.
    pub outer: u8,
    /// ★ 파생 테이블(`( SELECT … ) x` · CTE)의 **출력 컬럼**(사용자 11-19 "`C.` 뒤에는 서브쿼리가 SELECT한 컬럼만") — 실테이블 = `None`.
    pub derived: Option<Derived>,
}

/// 파생 테이블(인라인 뷰 · CTE)이 내보내는 컬럼 — SELECT 목록에서 읽는다(`projection`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Derived {
    /// 이름을 아는 출력 컬럼(SELECT 목록 순서 · `AS 별칭` → 암시 별칭 → `a.b`의 마지막 이름 · 이름 없는 식은 빠진다).
    pub cols: Vec<String>,
    /// `*` · `t.*`로 통째로 내보낸 **실테이블** `(schema, table)` — 컬럼은 호스트가 메타에서 편다.
    pub stars: Vec<(Option<String>, String)>,
    /// ★ `cols`와 나란히(11-19): 그 출력 컬럼이 **실테이블 컬럼을 그대로** 내보낸 것이면 원본 `(schema, table, column)` — `a.col [AS x]`
    /// 꼴만(식·집계는 `None` · 안쪽 파생 테이블을 거쳐도 따라간다). Ctrl 링크·설명이 인라인 뷰 컬럼에서도 원본을 찾는 데 쓴다.
    pub src: Vec<Option<ColOrigin>>,
}

/// 파생 컬럼의 원본 실테이블 컬럼 `(schema, table, column)`.
pub type ColOrigin = (Option<String>, String, String);

impl Derived {
    /// 읽어 낸 것이 하나도 없는가(SELECT 목록을 못 읽음 → 호스트는 종전 폴백으로).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cols.is_empty() && self.stars.is_empty()
    }

    /// 출력 컬럼 `name`의 원본 실테이블 컬럼(그대로 내보낸 것일 때만 · 대소문자 무시).
    #[must_use]
    pub fn origin(&self, name: &str) -> Option<&ColOrigin> {
        let i = self
            .cols
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))?;
        self.src.get(i)?.as_ref()
    }

    fn push_col(&mut self, name: &str, src: Option<ColOrigin>) {
        if !self.cols.iter().any(|c| c.eq_ignore_ascii_case(name)) {
            // `src`는 `cols`와 같은 길이로 맞춘다(목록만 있는 CTE처럼 비어 있던 경우 포함).
            self.src.resize(self.cols.len(), None);
            self.cols.push(name.to_string());
            self.src.push(src);
        }
    }
}

/// 문맥.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub kind: CtxKind,
    /// 캐럿 앞 식별자 조각(바꿀 글자).
    pub prefix: String,
    /// 바꿀 바이트 구간(`prefix` 자리 · 확정 때 이 구간을 후보로 교체).
    pub replace: Range<usize>,
    pub aliases: Vec<Alias>,
    /// 캐럿 문장 구간(없으면 빈 구간).
    pub statement: Range<usize>,
    /// 캐럿을 감싸는 **안 닫힌 `(`** 바로 앞 이름(`NVL(` · `DBMS_OUTPUT.PUT_LINE(` · `INSERT INTO emp (`) — 시그니처 도움 · 컬럼 목록 스니펫.
    pub paren_owner: Option<String>,
    /// `paren_owner` 앞 낱말이 `INTO`였는가(`INSERT INTO t (` = 컬럼 목록 자리).
    pub paren_into: bool,
    /// ★ 캐럿 바로 앞이 `*`/`alias.*`(SELECT 목록 · 09-24 "모든 컬럼" 조각) — `replace`는 그 별표(와 별칭) 전체를 덮는다.
    pub star: Option<Star>,
    /// ★ 관계 자리의 멤버(`FROM 스키마.|` · `FROM 스키마.X.|`) — FROM 규칙이 적용된다: 프로시저·스칼라 함수 제외 · 두 단계 사슬의 `X`는
    /// 패키지면 멤버(테이블 함수) · 테이블·뷰면 팝업 없음(§165 정정 · 09-24 패키지 테이블 함수 검토 ① · SQL Server 프로시저 지적).
    pub from_chain: bool,
    /// ★ 문법 절(09-24 · `grammar`): 캐럿 괄호 깊이의 **마지막 절**(`SELECT` · `FROM` · `GROUP BY` · `LEFT JOIN` …) — 서브쿼리 안이면 그 안의
    /// 절 · 함수 괄호 안이면 `None`. 호스트는 이 절의 `next`만 키워드로 낸다(`SELECT avg` 자리에 `HAVING`이 나오지 않게).
    pub clause: Option<String>,
    /// ★ T-200 절 안 위치(10-30): `clause` 안에서 캐럿 자리(첫 항목 · 콤마 뒤 · 그 밖) — 호스트가 [`crate::grammar::Grammar::next_at`]로 예약어를 좁힌다.
    pub clause_pos: crate::grammar::ClausePos,
    /// ★ T-200 CASE 식 상태(10-31 · 82 §10-4-3): 캐럿이 **짝 안 맞는 `CASE`** 안이면 그 자리 — 호스트는 절 `next` 대신
    /// [`crate::grammar::Grammar::case_next`]를 낸다(절 `clause`·`objects`는 그대로 = 컬럼·함수 후보 유지). 괄호 안이라 절을 모를 때도 안다.
    pub case_pos: Option<crate::grammar::CasePos>,
    /// 문장의 첫 낱말(대문자 · `SELECT`/`INSERT`/`WITH` …).
    pub stmt_kind: Option<String>,
    /// ★ 관계 자리에서 **자동 별칭을 붙여도 되는가**(사용자 10-09 "ALTER TABLE t A · CREATE INDEX … ON t A"): 문법이 별칭을 허용하는
    /// 자리(FROM/JOIN · MERGE INTO/USING · 방언이 허용하는 UPDATE/DELETE 대상)만 true — [`alias_allowed`].
    pub alias_ok: bool,
    /// ★ 캐럿 낱말 **뒤에 이미 별칭이 있는가**(사용자 10-29 "`FROM DMS_I002040| A` 확정 → `DMS_I002040 B A`"): 낱말 꼬리·공백 다음이
    /// `AS`·인용 이름·키워드가 아닌 식별자면 true — 호스트는 그때 자동 별칭을 붙이지 않는다. [`alias_follows_at`].
    pub alias_follows: bool,
}

/// `*` 자리 정보.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Star {
    /// `A.*`의 `A`(없으면 bare `*`).
    pub qualifier: Option<String>,
}

/// 바로 앞 낱말이 이것이면 관계 자리. `ON`·`USING`은 문장에 따라(`GRANT … ON` · `CREATE INDEX … ON` · `MERGE … USING`만 — `JOIN … ON`은
/// 컬럼 자리 · 10-01 ⑩) `relation_after_special`에서 본다.
const RELATION_AFTER: &[&str] = &[
    "FROM", "JOIN", "UPDATE", "INTO", "TABLE", "DESC", "DESCRIBE", "TRUNCATE",
];

/// ★ 이 낱말들(끝 = 커서 바로 앞 낱말) 뒤가 **관계 자리**인가([`RELATION_AFTER`] 판정 · T-274 12-05): `DESC` · `DESCRIBE`는
/// **문장의 첫 낱말일 때만**(`DESC 테이블` 명령) — `ORDER BY x DESC |`의 `DESC`는 정렬 방향이라 뒤에 테이블이 오지 않는다
/// (종전 = 무조건 관계 자리 → `ORDER BY x DESC` 뒤에 테이블 후보가 떴다). 순수.
fn relation_after_word(before: &[&Word<'_>]) -> bool {
    let Some(last) = before.last() else {
        return false;
    };
    if is_word(last, "DESC") || is_word(last, "DESCRIBE") {
        return before.len() == 1;
    }
    RELATION_AFTER.iter().any(|kw| is_word(last, kw))
}

/// ★ 관계 자리에서 테이블 뒤 **별칭이 문법상 허용되는가**(사용자 10-09 · 순수 · MC/DC 시험 `alias_allowed_rules`).
/// 허용 = `FROM`/`JOIN`(과 그 목록의 `,`) · `MERGE INTO`/`USING` · `UPDATE` 대상(SQL Server 제외 = `UPDATE t a SET`가 문법 오류 ·
/// 별칭은 `FROM` 절에서) · `DELETE FROM` 대상(SQL Server 제외). 불허 = `INSERT INTO`(방언마다 다르고 뜻이 없다) · `ALTER/CREATE/DROP/
/// TRUNCATE/LOCK TABLE` · `DESC` · `CREATE INDEX … ON` · `GRANT/REVOKE … ON` · `COMMENT ON TABLE` · 그 밖 모든 자리.
pub fn alias_allowed(
    before: &[&Word<'_>],
    stmt_kind: Option<&str>,
    dialect: Option<Dialect>,
) -> bool {
    let Some(last) = before.last() else {
        return false;
    };
    // T-149 ④(10-30): T-SQL 관계 자리 규칙은 방언 표(`Syntax::tsql_from`) — 이름은 종전 그대로.
    let mssql = dialect.is_some_and(|d| nsql_core::Caps::of(d).syntax.tsql_from);
    if is_word(last, "FROM") || is_word(last, "JOIN") || (last.text == "," && in_from_list(before))
    {
        // `DELETE FROM t a`는 SQL Server에서 불가(`DELETE a FROM t a` 꼴만).
        return !(stmt_kind == Some("DELETE") && mssql);
    }
    if is_word(last, "UPDATE") {
        return stmt_kind == Some("UPDATE") && !mssql;
    }
    if is_word(last, "INTO") || is_word(last, "USING") {
        return stmt_kind == Some("MERGE");
    }
    false
}

/// `ON`·`USING`이 관계 자리인 문장(10-01 ⑩): `GRANT/REVOKE … ON 객체` · `CREATE INDEX … ON 테이블` · `COMMENT ON TABLE` · `MERGE … USING 원천`.
fn relation_after_special(last: &Word<'_>, stmt_kind: Option<&str>) -> bool {
    (is_word(last, "ON") && matches!(stmt_kind, Some("GRANT" | "REVOKE" | "CREATE" | "COMMENT")))
        || (is_word(last, "USING") && stmt_kind == Some("MERGE"))
}

const WANT_KINDS: &[(&str, &str)] = &[
    ("VIEW", "view"),
    ("PROCEDURE", "procedure"),
    ("PROC", "procedure"),
    ("FUNCTION", "function"),
    ("SEQUENCE", "sequence"),
    ("SYNONYM", "synonym"),
    ("INDEX", "index"),
    ("TRIGGER", "trigger"),
    ("TYPE", "type"),
    ("PACKAGE", "package"),
];

/// 열 정의 자리에서 열 이름이 될 수 없는 예약어(제약·키 절의 머리).
const NOT_COLUMN: &[&str] = &[
    "CONSTRAINT",
    "PRIMARY",
    "UNIQUE",
    "FOREIGN",
    "CHECK",
    "INDEX",
    "KEY",
    "LIKE",
    "PERIOD",
    "EXCLUDE",
    "FULLTEXT",
    "SPATIAL",
];

/// 선언부에서 "이름 하나"로 끝났을 때 변수 이름이 아닌 낱말(선언의 머리·구조 키워드).
const NOT_DECL_NAME: &[&str] = &[
    "BEGIN",
    "END",
    "EXCEPTION",
    "DECLARE",
    "IS",
    "AS",
    "CURSOR",
    "TYPE",
    "SUBTYPE",
    "PROCEDURE",
    "FUNCTION",
    "PRAGMA",
    "RETURN",
    "THEN",
    "ELSE",
    "LOOP",
    "IF",
    "WHEN",
    "INTO",
    "FROM",
    "SELECT",
];

/// 괄호가 안 닫힌 `(`의 index와 그 앞 이름 사슬의 시작 index(`a.b.c(` → `(`의 index · `a`의 index).
fn open_paren(before: &[&Word<'_>]) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    let mut open: Option<usize> = None;
    for (i, w) in before.iter().enumerate().rev() {
        match w.text {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    open = Some(i);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let k = open?;
    if k == 0 || !is_name(before[k - 1]) {
        return Some((k, k));
    }
    let mut j = k - 1;
    while j >= 2 && before[j - 1].text == "." && is_name(before[j - 2]) {
        j -= 2;
    }
    Some((k, j))
}

/// ★ PL 선언 구역의 시작 index(순수): 괄호 깊이 0에서 마지막 `DECLARE`, 또는 루틴 머리(`FUNCTION`·`PROCEDURE`·`PACKAGE [BODY]`·
/// `TYPE`·`TRIGGER`) 뒤 `;`·`BEGIN` 없이 나온 `IS`/`AS`. 그 뒤 깊이 0에 `BEGIN`이 있으면 선언 구역이 끝난 것(= None).
fn declare_zone_start(before: &[&Word<'_>]) -> Option<usize> {
    let mut depth = 0i32;
    let mut zone: Option<usize> = None;
    // 루틴 머리 키워드를 본 뒤(`;`·BEGIN 전) 만나는 IS/AS만 구역.
    let mut header_open = false;
    for (i, w) in before.iter().enumerate() {
        match w.text {
            "(" => {
                depth += 1;
                continue;
            }
            ")" => {
                depth -= 1;
                continue;
            }
            _ => {}
        }
        if depth != 0 {
            continue;
        }
        if is_word(w, "DECLARE") {
            zone = Some(i);
            header_open = false;
        } else if ["FUNCTION", "PROCEDURE", "PACKAGE", "TYPE", "TRIGGER"]
            .iter()
            .any(|k| is_word(w, k))
        {
            header_open = true;
        } else if header_open && (is_word(w, "IS") || is_word(w, "AS")) {
            zone = Some(i);
            header_open = false;
        } else if is_word(w, "BEGIN") {
            zone = None;
            header_open = false;
        } else if w.text == ";" {
            header_open = false;
        }
    }
    zone
}

/// ★ 자료형 자리인가(사용자 10-09 "기본 변수형 자동완성" · 순수 · MC/DC 시험 `type_contexts`).
fn type_at(before: &[&Word<'_>], stmt_kind: Option<&str>, dialect: Option<Dialect>) -> bool {
    let n = before.len();
    let last = before[n - 1];
    let prev = (n >= 2).then(|| before[n - 2]);
    let prev2 = (n >= 3).then(|| before[n - 3]);
    let at_var = |w: &Word<'_>| {
        !w.quoted && w.text.len() > 1 && w.text.starts_with('@') && !w.text.starts_with("@@")
    };
    let plain_name = |w: &Word<'_>| is_name(w) && !w.text.starts_with(['@', ':', '&', '#', '$']);
    // ① `CAST(x AS |` · `TRY_CAST` · `TREAT(x AS |` · SQL Server `CONVERT(|`·`TRY_CONVERT(|`(첫 인자 = 자료형).
    let paren = open_paren(before);
    if is_word(last, "AS") {
        if let Some((k, _)) = paren {
            if k >= 1
                && ["CAST", "TRY_CAST", "SAFE_CAST", "TREAT"]
                    .iter()
                    .any(|f| is_word(before[k - 1], f))
            {
                return true;
            }
        }
    }
    if last.text == "(" && prev.is_some_and(|p| is_word(p, "CONVERT") || is_word(p, "TRY_CONVERT"))
    {
        return true;
    }
    // ② PostgreSQL `expr::|`(`:` 둘이 붙어 있음).
    if last.text == ":" && prev.is_some_and(|p| p.text == ":" && p.end == last.start) {
        return true;
    }
    // ③ nsql `VAR x |` · SQL*Plus `VARIABLE x |`.
    if n == 2 && (is_word(before[0], "VAR") || is_word(before[0], "VARIABLE")) && plain_name(last) {
        return true;
    }
    // ④ T-SQL 변수·파라미터: `DECLARE @x |` · `DECLARE @x AS |` · `, @y |` · `(@p |` · `CREATE PROC p @p |`(루틴 머리 안).
    let routine_stmt = matches!(stmt_kind, Some("CREATE" | "ALTER"))
        && before.iter().any(|w| {
            ["PROCEDURE", "PROC", "FUNCTION"]
                .iter()
                .any(|k| is_word(w, k))
        });
    if at_var(last) {
        if let Some(p) = prev {
            if is_word(p, "DECLARE")
                || p.text == ","
                || p.text == "("
                || (routine_stmt && plain_name(p))
            {
                return true;
            }
        }
    }
    if is_word(last, "AS") && prev.is_some_and(at_var) {
        return true;
    }
    // ⑤ 함수 반환형: `RETURNS |` · `RETURNS SETOF |`(PG) · Oracle 머리의 `RETURN |`(FUNCTION 뒤 · BEGIN 전) · `TYPE … REF CURSOR RETURN |`.
    if is_word(last, "RETURNS")
        || (is_word(last, "SETOF") && prev.is_some_and(|p| is_word(p, "RETURNS")))
    {
        return true;
    }
    if is_word(last, "RETURN") {
        let mut seen_fn = false;
        let mut depth = 0i32;
        let mut ok = false;
        for w in before.iter().take(n - 1) {
            match w.text {
                "(" => depth += 1,
                ")" => depth -= 1,
                _ if depth == 0 => {
                    if is_word(w, "FUNCTION") || is_word(w, "CURSOR") {
                        seen_fn = true;
                        ok = true;
                    } else if seen_fn
                        && (is_word(w, "BEGIN") || is_word(w, "IS") || is_word(w, "AS"))
                    {
                        ok = false;
                    }
                }
                _ => {}
            }
        }
        if ok {
            return true;
        }
    }
    // ⑥ 루틴 파라미터 목록 `FUNCTION f(p |` · `, p |` · `p IN |` · `p OUT |` · `p IN OUT |` · PG `IN p |`.
    if let Some((k, j)) = paren {
        let head_is_routine = j >= 1
            && ["FUNCTION", "PROCEDURE", "PROC"]
                .iter()
                .any(|kw| is_word(before[j - 1], kw));
        if head_is_routine && k < n - 1 {
            let mode = |w: &Word<'_>| {
                ["IN", "OUT", "INOUT", "NOCOPY"]
                    .iter()
                    .any(|m| is_word(w, m))
            };
            if mode(last)
                && prev.is_some_and(|p| plain_name(p) || mode(p) || p.text == "(" || p.text == ",")
            {
                return true;
            }
            if plain_name(last) && !mode(last) {
                if let Some(p) = prev {
                    if p.text == "(" || p.text == "," || mode(p) {
                        return true;
                    }
                }
            }
        }
        // ⑦ 열 정의 목록: `CREATE TABLE t (c |` · `, c |` · `TYPE r IS RECORD (f |` · `CREATE TYPE t AS OBJECT (f |` ·
        //    `DECLARE @t TABLE (c |` · `RETURNS TABLE (c |` · PG `CREATE TYPE t AS (f |` · `ALTER TABLE t ADD (c |`.
        let owner = (k >= 1).then(|| before[k - 1]);
        let table_list = owner.is_some_and(|o| {
            (j >= 1 && is_word(before[j - 1], "TABLE") && plain_name(o))
                || ["RECORD", "OBJECT", "TABLE", "ADD", "MODIFY"]
                    .iter()
                    .any(|kw| is_word(o, kw))
                || (is_word(o, "AS")
                    && stmt_kind == Some("CREATE")
                    && before.iter().any(|w| is_word(w, "TYPE")))
        });
        if table_list
            && plain_name(last)
            && !NOT_COLUMN.iter().any(|kw| is_word(last, kw))
            && prev.is_some_and(|p| p.text == "(" || p.text == ",")
        {
            return true;
        }
    }
    // ⑧ `ALTER TABLE … ADD [COLUMN] c |` · `MODIFY [COLUMN] c |` · `ALTER COLUMN c |` · `ALTER COLUMN c [SET DATA] TYPE |` · `CHANGE [COLUMN] a b |`.
    if stmt_kind == Some("ALTER") && before.iter().any(|w| is_word(w, "TABLE")) {
        if is_word(last, "TYPE") && prev.is_some_and(|p| plain_name(p) || is_word(p, "DATA")) {
            return true;
        }
        if plain_name(last) && !NOT_COLUMN.iter().any(|kw| is_word(last, kw)) {
            if let Some(p) = prev {
                if ["ADD", "COLUMN", "MODIFY"].iter().any(|kw| is_word(p, kw)) {
                    return true;
                }
                if plain_name(p)
                    && prev2.is_some_and(|q| is_word(q, "CHANGE") || is_word(q, "COLUMN"))
                {
                    return true;
                }
            }
        }
    }
    // ⑨ `CREATE DOMAIN d AS |` · `CREATE TYPE t FROM |`(SQL Server 별칭 타입) · `TYPE t IS TABLE OF |` · `SUBTYPE s IS |`.
    if stmt_kind == Some("CREATE") {
        if is_word(last, "AS") && before.iter().any(|w| is_word(w, "DOMAIN")) {
            return true;
        }
        if is_word(last, "FROM") && n >= 3 && is_word(before[1], "TYPE") {
            return true;
        }
    }
    if is_word(last, "OF")
        && prev.is_some_and(|p| is_word(p, "TABLE") || is_word(p, "VARRAY") || p.text == ")")
    {
        return true;
    }
    if is_word(last, "IS") && prev2.is_some_and(|q| is_word(q, "SUBTYPE")) {
        return true;
    }
    // ⑩ PL 선언 구역(Oracle PL/SQL · PG PL/pgSQL `DECLARE` · 패키지 명세): 현재 항목 = 마지막 `;` 뒤 — `이름 |` · `이름 CONSTANT |`.
    if let Some(z) = declare_zone_start(before) {
        let mut st = z + 1;
        let mut depth = 0i32;
        for (i, w) in before.iter().enumerate().skip(z + 1) {
            match w.text {
                "(" => depth += 1,
                ")" => depth -= 1,
                ";" if depth == 0 => st = i + 1,
                _ => {}
            }
        }
        let item = &before[st..];
        match item {
            [a] if plain_name(a) && !NOT_DECL_NAME.iter().any(|kw| is_word(a, kw)) => return true,
            [a, c] if plain_name(a) && is_word(c, "CONSTANT") => return true,
            _ => {}
        }
    }
    let _ = dialect;
    false
}

/// ★ 특정 종류만 고르는 자리인가(10-01 ⑩ · 순수): `before` = 접두 앞 낱말들.
/// `EXEC [@r =] [s.]proc` 뒤의 인자 자리인가 — 루틴 이름(사슬 그대로)과 "자리 맞음"(이름 바로 뒤 또는 `,` 뒤 · `=` 뒤는 값 자리).
fn exec_routine_at(before: &[&Word<'_>]) -> Option<(String, bool)> {
    let n = before.len();
    if n < 2 || !(is_word(before[0], "EXEC") || is_word(before[0], "EXECUTE")) {
        return None;
    }
    let last = before[n - 1];
    let mut k = 1;
    if k + 1 < n && before[k].text.starts_with('@') && before[k + 1].text == "=" {
        k += 2;
    }
    let mut name = String::new();
    let mut last_idx = None;
    while k < n && is_name(before[k]) && !before[k].text.starts_with('@') {
        if !name.is_empty() {
            name.push('.');
        }
        name.push_str(before[k].text);
        last_idx = Some(k);
        if k + 1 < n && before[k + 1].text == "." {
            k += 2;
        } else {
            break;
        }
    }
    let pi = last_idx?;
    // ★ 이름 바로 뒤가 `(`이면 괄호 호출(Oracle `EXEC proc(…)` · PG `CALL`) = 괄호 안 식 문맥(`paren_owner` · 이름 지정 인자 `=>`)이지
    //   T-SQL 괄호 없는 인자 자리가 아니다(E2E O② = Oracle `,` 뒤에 `@이름 = `가 나오던 결함 · 10-08).
    if before.get(pi + 1).is_some_and(|w| w.text == "(") {
        return None;
    }
    Some((name, pi == n - 1 || last.text == ","))
}

/// 사용자 루틴의 인자 자리(T-317): 시스템 표에 없는 루틴 이름 · 자리 맞을 때만.
fn exec_user_routine(before: &[&Word<'_>], dialect: Option<Dialect>) -> Option<String> {
    let (name, at) = exec_routine_at(before)?;
    if !at || crate::builtins::proc_params(dialect, &name).is_some() {
        return None;
    }
    Some(name)
}

fn want_at(
    before: &[&Word<'_>],
    stmt_kind: Option<&str>,
    dialect: Option<Dialect>,
) -> Option<Want> {
    let n = before.len();
    let last = before[n - 1];
    // ★ `COLLATE |` = 정렬 이름(사용자 10-09 · 식·열 정의·ORDER BY 어디서든).
    if is_word(last, "COLLATE") {
        return Some(Want::Collation);
    }
    // ★ `emp.ename%|` · `emp%|` = 앵커 속성 TYPE/ROWTYPE(Oracle·PG · 이름에 **붙은** `%`만 — `a % b` 나머지 연산은 띄어 쓴다).
    if last.text == "%"
        && n >= 2
        && is_name(before[n - 2])
        && before[n - 2].end == last.start
        && dialect.is_none_or(|d| nsql_core::Caps::of(d).syntax.anchored_types)
    {
        return Some(Want::TypeAttr);
    }
    // ★ 자료형 자리(사용자 10-09) — 다른 규칙보다 먼저(`ALTER TABLE t ADD c |`는 ALTER 규칙과 겹친다).
    if type_at(before, stmt_kind, dialect) {
        return Some(Want::DataType);
    }
    // `USE |`(SQL Server = 데이터베이스 · MySQL = 스키마(= DB)).
    if n == 1 && is_word(last, "USE") {
        return Some(
            if dialect.is_some_and(|d| nsql_core::Caps::of(d).syntax.use_targets_schema) {
                Want::Schema
            } else {
                Want::Database
            },
        );
    }
    // Oracle `ALTER SESSION SET CURRENT_SCHEMA = |`.
    if n >= 2 && last.text == "=" && is_word(before[n - 2], "CURRENT_SCHEMA") {
        return Some(Want::Schema);
    }
    // PostgreSQL `SET search_path TO a, |` · `SET search_path = |`.
    if stmt_kind == Some("SET")
        && before.iter().any(|w| is_word(w, "search_path"))
        && (is_word(last, "TO") || last.text == "=" || last.text == ",")
    {
        return Some(Want::Schema);
    }
    // `EXEC |` · `EXECUTE |` · `CALL |`(SQL Server `EXEC @r = |`도).
    if is_word(last, "EXEC") || is_word(last, "EXECUTE") || is_word(last, "CALL") {
        return Some(Want::Routine);
    }
    if n >= 3 && last.text == "=" && is_word(before[n - 3], "EXEC") {
        return Some(Want::Routine);
    }
    // ★ `EXEC [sys.]sp_x |` · `EXEC sp_x @a = 1, |`(T-316): 프로시저 이름 = EXEC 뒤 첫 이름 사슬의 마지막(`@r =` 꼴은 건너뜀) ·
    //   자리 = 이름 바로 뒤(공백) 또는 `,` 뒤 — `=` 뒤(값 자리)는 아니다.
    if n >= 2 && (is_word(before[0], "EXEC") || is_word(before[0], "EXECUTE")) {
        let mut k = 1;
        if k + 1 < n && before[k].text.starts_with('@') && before[k + 1].text == "=" {
            k += 2;
        }
        let mut name_idx = None;
        while k < n && is_name(before[k]) && !before[k].text.starts_with('@') {
            name_idx = Some(k);
            if k + 1 < n && before[k + 1].text == "." {
                k += 2;
            } else {
                break;
            }
        }
        if let Some(pi) = name_idx {
            if let Some(p) = crate::builtins::proc_params(dialect, before[pi].text) {
                if pi == n - 1 || last.text == "," {
                    return Some(Want::ProcParam(p.name));
                }
            }
        }
    }
    // `DROP <종류> [IF EXISTS] |` · `ALTER <종류> |`(TABLE은 관계 자리 그대로).
    if matches!(stmt_kind, Some("DROP" | "ALTER")) {
        let mut k = n;
        if k >= 2 && is_word(before[k - 1], "EXISTS") && is_word(before[k - 2], "IF") {
            k -= 2;
        }
        if k >= 2 && (k == 2 || (k == 3 && is_word(before[1], "MATERIALIZED"))) {
            let kw = before[k - 1];
            if is_word(kw, "VIEW") && k == 3 {
                return Some(Want::Kind("mview"));
            }
            if is_word(kw, "DATABASE") {
                return Some(Want::Database);
            }
            if is_word(kw, "SCHEMA") {
                return Some(Want::Schema);
            }
            for (w, code) in WANT_KINDS {
                if is_word(kw, w) {
                    return Some(Want::Kind(code));
                }
            }
        }
    }
    None
}

/// ★ SQL Server `OUTPUT INSERTED.|`·`DELETED.|`(10-01 ⑩): 변경 문장의 대상 테이블을 가진 가짜 별칭 둘 — 컬럼 완성이 그 테이블로.
fn add_output_pseudo(ws: &[Word<'_>], aliases: &mut Vec<Alias>) {
    let Some(first) = ws.first() else { return };
    if !(is_word(first, "INSERT")
        || is_word(first, "UPDATE")
        || is_word(first, "DELETE")
        || is_word(first, "MERGE"))
    {
        return;
    }
    let Some(target) = aliases.iter().find(|a| !a.local).cloned() else {
        return;
    };
    for name in ["INSERTED", "DELETED"] {
        if !aliases.iter().any(|a| a.alias.eq_ignore_ascii_case(name)) {
            aliases.push(Alias {
                alias: name.to_string(),
                schema: target.schema.clone(),
                table: target.table.clone(),
                local: false,
                outer: 0,
                derived: None,
            });
        }
    }
}
const NOT_ALIAS: &[&str] = &[
    "WHERE",
    "ON",
    "AND",
    "OR",
    "GROUP",
    "ORDER",
    "HAVING",
    "UNION",
    "INTERSECT",
    "MINUS",
    "EXCEPT",
    "SET",
    "VALUES",
    "SELECT",
    "LIMIT",
    "FETCH",
    "OFFSET",
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "CROSS",
    "OUTER",
    "NATURAL",
    "USING",
    "AS",
    "WITH",
    "START",
    "CONNECT",
    "RETURNING",
    "FOR",
    "INTO",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "CASE",
    "PARTITION",
];

/// ANSI + 방언 공통 키워드(대문자) — `Start`/`Expr` 문맥의 후보(설정 `intel.keywords`). 함수 모양(`COALESCE(` · `COUNT(*)` …)은
/// [`crate::builtins`]로 옮겼다(시그니처와 함께 · T-178).
/// ★ T-325 2차(11-04 · 108 §9 #7): **공통 표 = ANSI(109)에 있거나 지원 방언 대다수가 쓰는 낱말만** — 방언 전용어(`LIMIT`·`MINUS`·`ELSIF`·
/// `PACKAGE`·`SYNONYM`·`EXCEPTION`·`DESCRIBE`)는 방언 표로 내렸다(Oracle에서 `LIMIT`, SQL Server에서 `MINUS`가 제안되지 않게).
/// 강조·인용 판정은 `nsql_core::reserved`(예약어 표)가 맡고, 여기는 **완성 후보**(자주 쓰는 순 · 절 문법 `.sqlg`가 모르는 자리의 폴백)다.
pub const KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP BY",
    "ORDER BY",
    "HAVING",
    "JOIN",
    "INNER JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "FULL JOIN",
    "CROSS JOIN",
    "ON",
    "USING",
    "AS",
    "AND",
    "OR",
    "NOT",
    "IN",
    "EXISTS",
    "BETWEEN",
    "LIKE",
    "ESCAPE",
    "IS NULL",
    "IS NOT NULL",
    "NOT NULL",
    "ANY",
    "DISTINCT",
    "UNION",
    "UNION ALL",
    "INTERSECT",
    "EXCEPT",
    "INSERT INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE FROM",
    "MERGE INTO",
    "WHEN MATCHED",
    "WHEN NOT MATCHED",
    "CREATE",
    "ALTER",
    "DROP",
    "TRUNCATE",
    "TABLE",
    "VIEW",
    "INDEX",
    "SEQUENCE",
    "PROCEDURE",
    "FUNCTION",
    "TRIGGER",
    "IF EXISTS",
    "IF NOT EXISTS",
    "CASCADE",
    "BEGIN",
    "END",
    "DECLARE",
    "RETURN",
    "IF",
    "ELSE",
    "END IF",
    "LOOP",
    "END LOOP",
    "WHILE",
    "FOR",
    "CASE",
    "WHEN",
    "THEN",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
    "GRANT",
    "REVOKE",
    "WITH",
    "RECURSIVE",
    "OFFSET",
    "FETCH FIRST",
    "ROWS ONLY",
    "OVER",
    "PARTITION BY",
    "ROLLUP",
    "CUBE",
    "GROUPING SETS",
    "NULLS FIRST",
    "NULLS LAST",
    "CAST",
    "CURRENT_DATE",
    "CURRENT_TIMESTAMP",
    "NULL",
    "TRUE",
    "FALSE",
    "ASC",
    "DESC",
    "PRIMARY KEY",
    "FOREIGN KEY",
    "REFERENCES",
    "DEFAULT",
    "CONSTRAINT",
    "UNIQUE",
    "CHECK",
    "EXPLAIN",
];

/// 방언 고유 키워드(09-24 4-DBMS 검토 · 11-04 T-325 2차 보강 = 108 §9 조사 표 기준) — 공통 표 뒤에 붙는다(`keywords_for`).
const ORACLE_KEYWORDS: &[&str] = &[
    "COLLATE",
    "ROWNUM",
    "ROWID",
    "LEVEL",
    "CONNECT BY",
    "START WITH",
    "PRIOR",
    "NOCYCLE",
    "ORDER SIBLINGS BY",
    "NVL",
    "DECODE",
    "PIVOT",
    "UNPIVOT",
    "MERGE",
    "MINUS",
    "RETURNING INTO",
    "SYSDATE",
    "SYSTIMESTAMP",
    "DUAL",
    "FOR UPDATE",
    "NOWAIT",
    "SKIP LOCKED",
    "ELSIF",
    "EXCEPTION",
    "RAISE",
    "EXIT",
    "EXIT WHEN",
    "CURSOR",
    "TYPE",
    "PACKAGE",
    "PACKAGE BODY",
    "SYNONYM",
    "DATABASE LINK",
    "MATERIALIZED VIEW",
    "OR REPLACE",
    "CREATE OR REPLACE",
    "EXECUTE IMMEDIATE",
    "BULK COLLECT INTO",
    "FORALL",
    "PRAGMA AUTONOMOUS_TRANSACTION",
    "DESCRIBE",
];
const MSSQL_KEYWORDS: &[&str] = &[
    "COLLATE",
    "COLLATE DATABASE_DEFAULT",
    "TOP",
    "WITH TIES",
    "CROSS APPLY",
    "OUTER APPLY",
    "WITH (NOLOCK)",
    "WITH (UPDLOCK)",
    "IDENTITY",
    "GO",
    "EXEC",
    "OUTPUT",
    "PIVOT",
    "UNPIVOT",
    "FETCH NEXT",
    "GETDATE()",
    "USE",
    "SCHEMA",
    "SYNONYM",
    "CREATE OR ALTER",
    "BEGIN TRY",
    "END TRY",
    "BEGIN CATCH",
    "END CATCH",
    "THROW",
    "RAISERROR",
    "PRINT",
    "BREAK",
    "CONTINUE",
    "WAITFOR",
    "SET NOCOUNT ON",
    "OPTION (RECOMPILE)",
];
const POSTGRES_KEYWORDS: &[&str] = &[
    "COLLATE",
    "ILIKE",
    "LATERAL",
    "ON CONFLICT",
    "DO NOTHING",
    "DO UPDATE",
    "RETURNING",
    "LIMIT",
    "ARRAY",
    "UNNEST",
    "NOW()",
    "DISTINCT ON",
    "FOR UPDATE",
    "SKIP LOCKED",
    "NOWAIT",
    "TABLESAMPLE",
    "IS DISTINCT FROM",
    "ELSIF",
    "EXCEPTION",
    "RAISE",
    "RAISE NOTICE",
    "PERFORM",
    "RETURNS",
    "LANGUAGE",
    "OR REPLACE",
    "CREATE OR REPLACE",
    "MATERIALIZED VIEW",
    "REFRESH MATERIALIZED VIEW",
    "TEMP",
    "GENERATED ALWAYS AS IDENTITY",
    "ADD COLUMN",
    "DROP COLUMN",
    "RENAME TO",
    "VACUUM",
    "ANALYZE",
    "UESCAPE",
];
/// MySQL(10-01 ⑩ — 종전에는 표가 없어 공통 표만).
const MYSQL_KEYWORDS: &[&str] = &[
    "USE",
    "SHOW",
    "SHOW TABLES",
    "SHOW DATABASES",
    "SHOW CREATE TABLE",
    "DESCRIBE",
    "LIMIT",
    "REPLACE INTO",
    "INSERT IGNORE INTO",
    "ON DUPLICATE KEY UPDATE",
    "STRAIGHT_JOIN",
    "FOR UPDATE",
    "FOR SHARE",
    "SKIP LOCKED",
    "NOWAIT",
    "LOCK IN SHARE MODE",
    "WITH ROLLUP",
    "AUTO_INCREMENT",
    "UNSIGNED",
    "ENGINE",
    "CHARSET",
    "COLLATE",
    "TEMPORARY",
    "IFNULL",
    "NOW()",
    "CURDATE()",
    "CONCAT",
    "CONCAT_WS",
    "GROUP_CONCAT",
    "DATE_FORMAT",
    "STR_TO_DATE",
    "DATE_ADD",
    "DATE_SUB",
    "DATEDIFF",
    "TIMESTAMPDIFF",
    "CONVERT",
    "JSON_EXTRACT",
    "JSON_OBJECT",
    "LAST_INSERT_ID()",
    "FOUND_ROWS()",
    "CALL",
    "DELIMITER",
    "ELSEIF",
    "LEAVE",
    "ITERATE",
    "REPEAT",
    "UNTIL",
    "END REPEAT",
    "END WHILE",
    "SIGNAL SQLSTATE",
    "RESIGNAL",
    "DETERMINISTIC",
    "START TRANSACTION",
    "LOCK TABLES",
    "UNLOCK TABLES",
    "TRUNCATE TABLE",
    "RENAME TABLE",
    "RENAME TO",
    "ALTER TABLE",
    "ADD COLUMN",
    "DROP COLUMN",
    "MODIFY COLUMN",
    "CHANGE COLUMN",
];

const SQLITE_KEYWORDS: &[&str] = &[
    "PRAGMA",
    "AUTOINCREMENT",
    "WITHOUT ROWID",
    "STRICT",
    "ROWID",
    "LIMIT",
    "GLOB",
    "IS NOT",
    "ATTACH",
    "DETACH",
    "VACUUM",
    "ANALYZE",
    "REINDEX",
    "REPLACE INTO",
    "INSERT OR IGNORE INTO",
    "INSERT OR REPLACE INTO",
    "ON CONFLICT",
    "DO NOTHING",
    "DO UPDATE",
    "RETURNING",
    "EXPLAIN QUERY PLAN",
    "CREATE VIRTUAL TABLE",
    "TEMP",
    "GENERATED ALWAYS AS",
    "BEGIN TRANSACTION",
    "END TRANSACTION",
    "ADD COLUMN",
    "DROP COLUMN",
    "RENAME TO",
    "RENAME COLUMN",
    "INDEXED BY",
];
/// ★ 11-04(T-325 2차): Db2 · DuckDB · ClickHouse 표 신설(종전 = 공통 표만) — 각 DBMS 공식 문서의 문장·절 낱말 중 자주 쓰는 것.
const DB2_KEYWORDS: &[&str] = &[
    "WITH UR",
    "WITH CS",
    "WITH RS",
    "WITH RR",
    "OPTIMIZE FOR",
    "FOR READ ONLY",
    "FOR UPDATE",
    "SYSIBM.SYSDUMMY1",
    "CURRENT DATE",
    "CURRENT TIMESTAMP",
    "CURRENT SCHEMA",
    "SET SCHEMA",
    "DECLARE GLOBAL TEMPORARY TABLE",
    "SESSION",
    "LOCK TABLE",
    "IN SHARE MODE",
    "IN EXCLUSIVE MODE",
    "TRUNCATE TABLE",
    "IMMEDIATE",
    "SYNONYM",
    "ALIAS",
    "OR REPLACE",
    "CREATE OR REPLACE",
    "ELSEIF",
    "LEAVE",
    "ITERATE",
    "SIGNAL SQLSTATE",
    "RESIGNAL",
    "GENERATED ALWAYS AS IDENTITY",
    "ADD COLUMN",
    "DROP COLUMN",
    "RENAME TABLE",
    "CALL",
    "RUNSTATS ON TABLE",
    "REORG TABLE",
];
const DUCKDB_KEYWORDS: &[&str] = &[
    "LIMIT",
    "QUALIFY",
    "USING SAMPLE",
    "PIVOT",
    "UNPIVOT",
    "EXCLUDE",
    "REPLACE",
    "COLUMNS",
    "ASOF JOIN",
    "POSITIONAL JOIN",
    "SEMI JOIN",
    "ANTI JOIN",
    "UNION BY NAME",
    "GROUP BY ALL",
    "ORDER BY ALL",
    "ILIKE",
    "ON CONFLICT",
    "DO NOTHING",
    "DO UPDATE",
    "RETURNING",
    "INSERT OR REPLACE INTO",
    "INSERT OR IGNORE INTO",
    "OR REPLACE",
    "CREATE OR REPLACE",
    "CREATE MACRO",
    "STRUCT",
    "LIST",
    "MAP",
    "TEMP",
    "DESCRIBE",
    "SUMMARIZE",
    "SHOW TABLES",
    "COPY",
    "EXPORT DATABASE",
    "IMPORT DATABASE",
    "PRAGMA",
    "ATTACH",
    "DETACH",
    "CHECKPOINT",
];
const CLICKHOUSE_KEYWORDS: &[&str] = &[
    "FORMAT",
    "SETTINGS",
    "PREWHERE",
    "FINAL",
    "SAMPLE",
    "LIMIT",
    "LIMIT BY",
    "ENGINE",
    "TTL",
    "MATERIALIZED",
    "ALIAS",
    "EPHEMERAL",
    "CODEC",
    "ON CLUSTER",
    "ARRAY JOIN",
    "LEFT ARRAY JOIN",
    "GLOBAL IN",
    "GLOBAL JOIN",
    "ASOF JOIN",
    "ALL",
    "WITH TOTALS",
    "WITH FILL",
    "WITH ROLLUP",
    "WITH CUBE",
    "INTERPOLATE",
    "ILIKE",
    "NOT ILIKE",
    "MATERIALIZED VIEW",
    "DICTIONARY",
    "OPTIMIZE TABLE",
    "SYSTEM",
    "ATTACH",
    "DETACH",
    "KILL QUERY",
    "USE",
    "SHOW TABLES",
    "SHOW DATABASES",
    "SHOW CREATE TABLE",
    "DESCRIBE TABLE",
    "EXISTS TABLE",
];

/// 키워드 후보 = 공통 표 + 방언 표(중복은 뺀다). 방언을 모르면 공통 표만 · ODBC·Access = 공통 표만.
pub fn keywords_for(d: Option<Dialect>) -> impl Iterator<Item = &'static str> {
    let extra: &'static [&'static str] = match d {
        Some(Dialect::Oracle) => ORACLE_KEYWORDS,
        Some(Dialect::Mssql) => MSSQL_KEYWORDS,
        Some(Dialect::Postgres) => POSTGRES_KEYWORDS,
        Some(Dialect::Sqlite) => SQLITE_KEYWORDS,
        Some(Dialect::Mysql) => MYSQL_KEYWORDS,
        Some(Dialect::Db2) => DB2_KEYWORDS,
        Some(Dialect::Duckdb) => DUCKDB_KEYWORDS,
        Some(Dialect::Clickhouse) => CLICKHOUSE_KEYWORDS,
        _ => &[],
    };
    KEYWORDS
        .iter()
        .copied()
        .chain(extra.iter().copied().filter(|k| !KEYWORDS.contains(k)))
}

/// ★ 프로그램 내장(클라이언트) 명령 완성(사용자 10-16 "자동 완성에 `SET CONNTYPE` · `SHOW` 같은 내장 예약어가 없다"): 서버로 가지 않는
/// 명령이라 문법(`.sqlg`)이 아니라 여기 고정 표로 둔다 — 문장 시작 후보([`CLIENT_COMMANDS`]) + 명령 뒤 자리([`client_next`] · `SET |` 옵션 ·
/// `SET CONNTYPE |`/`CONNTYPE |` 서버 유형 · `SHOW |` 항목 · `VAR 이름 |` 자료형 → 층 · `WHENEVER |`). 오른쪽 설명 = 짧은 영어
/// (다른 후보의 `detail` 관례와 같음). 표에 없는 명령(`DESC` · `CONNECT` …)은 `None` = 호스트가 평소(객체·키워드) 후보로.
pub type ClientCand = (&'static str, &'static str);

/// 문장 시작에 올 수 있는 내장 명령(SQL*Plus 관용 + nexa-sql 고유 `CONNTYPE`).
pub const CLIENT_COMMANDS: &[ClientCand] = &[
    (
        "CONNECT",
        "client: connect <profile | \"url\"> (private session)",
    ),
    ("DISCONNECT", "client: back to the shared session"),
    (
        "CONNTYPE",
        "client: server type of this session (= SET CONNTYPE)",
    ),
    ("SET", "client: SET <option> <value>"),
    ("SHOW", "client: SHOW CONN | VARIABLES | ERRORS"),
    ("VAR", "client: declare a bind variable"),
    ("VARIABLE", "client: declare a bind variable"),
    ("DEFINE", "client: substitution variable"),
    ("UNDEFINE", "client: drop a substitution variable"),
    ("ACCEPT", "client: prompt for a value"),
    ("PROMPT", "client: print a line"),
    ("PRINT", "client: print a bind variable"),
    ("EXEC", "client: run a PL/SQL call"),
    ("EXECUTE", "client: run a PL/SQL call"),
    ("DESCRIBE", "client: describe an object"),
    ("COLUMN", "client: column format / NEW_VALUE"),
    ("SPOOL", "client: write output to a file"),
    ("WHENEVER", "client: WHENEVER SQLERROR EXIT | CONTINUE"),
    ("REMARK", "client: comment line"),
    ("GO", "client: batch separator (SQL Server)"),
];
const SET_OPTIONS: &[ClientCand] = &[
    ("CONNTYPE", "server type: NONE | DEV | TEST | PROD"),
    ("SERVEROUTPUT", "ON | OFF"),
    ("TIMING", "ON | OFF"),
    ("AUTOCOMMIT", "ON | OFF"),
    ("AUTOPRINT", "ON | OFF"),
    ("FEEDBACK", "ON | OFF | n"),
    ("DEFINE", "ON | OFF | <char>"),
    ("VERIFY", "ON | OFF"),
    ("ECHO", "ON | OFF"),
    ("ARRAYSIZE", "rows per fetch"),
    ("SQLFORMAT", "csv | json | ... (CLI output)"),
];
const CONN_TYPES: &[ClientCand] = &[
    ("NONE", "server type: none"),
    ("DEV", "server type: development"),
    ("TEST", "server type: test"),
    ("PROD", "server type: production"),
];
const SHOW_WHAT: &[ClientCand] = &[
    ("CONN", "connection info -> Output"),
    ("VARIABLES", "variable table"),
    ("ERRORS", "compile errors of the last unit"),
];
const ON_OFF: &[ClientCand] = &[("ON", ""), ("OFF", "")];
const VAR_TYPES: &[ClientCand] = &[
    ("NUMBER", "bind type"),
    ("VARCHAR2(", "bind type VARCHAR2(n)"),
    ("CHAR(", "bind type CHAR(n)"),
    ("DATE", "bind type"),
    ("TIMESTAMP", "bind type"),
    ("CLOB", "bind type"),
    ("BLOB", "bind type"),
    ("BOOLEAN", "bind type"),
    ("REFCURSOR", "bind type"),
    ("BINARY_FLOAT", "bind type"),
    ("BINARY_DOUBLE", "bind type"),
];
const VAR_LAYERS: &[ClientCand] = &[
    ("GLOBAL", "layer: all sessions"),
    ("SHARE", "layer: shared"),
    ("LOCAL", "layer: this tab"),
];
const WHENEVER_WHAT: &[ClientCand] = &[("SQLERROR", ""), ("OSERROR", "")];
const WHENEVER_DO: &[ClientCand] = &[("EXIT", ""), ("CONTINUE", "")];

/// 명령 뒤 자리의 후보 — `before`는 문장 첫 낱말부터 접두 앞까지(대문자). 첫 낱말이 내장 명령이 아니거나 표에 없는 명령이면 `None`.
#[must_use]
pub fn client_next(before: &[&str]) -> Option<&'static [ClientCand]> {
    let first = *before.first()?;
    if !crate::command::is_command_start(first) {
        return None;
    }
    let rest = &before[1..];
    let on_off_opt = |o: &str| {
        SET_OPTIONS.iter().any(|(n, _)| *n == o)
            && !matches!(o, "ARRAYSIZE" | "SQLFORMAT" | "CONNTYPE")
    };
    Some(match (first, rest) {
        ("SET", []) => SET_OPTIONS,
        ("SET", ["CONNTYPE"]) | ("CONNTYPE", []) => CONN_TYPES,
        ("SET", [opt]) if on_off_opt(opt) => ON_OFF,
        ("SHO" | "SHOW", []) => SHOW_WHAT,
        ("VAR" | "VARIABLE", [_]) => VAR_TYPES,
        ("VAR" | "VARIABLE", [_, ..]) => VAR_LAYERS,
        ("WHENEVER", []) => WHENEVER_WHAT,
        ("WHENEVER", [_]) => WHENEVER_DO,
        _ => return None,
    })
}

/// [`client_next`]를 문맥으로 — 캐럿 문장의 머리(접두 앞)를 낱말로 나눠 묻는다. 문장이 없거나(`Start`) 머리가 비면 `None`.
#[must_use]
pub fn client_next_in(doc: &str, ctx: &Context) -> Option<&'static [ClientCand]> {
    if ctx.statement.is_empty() || ctx.replace.start < ctx.statement.start {
        return None;
    }
    let head = doc.get(ctx.statement.start..ctx.replace.start)?;
    let words: Vec<String> = head
        .split(|c: char| c.is_whitespace() || c == ';')
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    if words.is_empty() {
        return None;
    }
    let refs: Vec<&str> = words.iter().map(String::as_str).collect();
    client_next(&refs)
}

/// ★ 문법 절 감지(`grammar` · 09-24): `before`를 뒤에서 앞으로 괄호 깊이를 세며 걷는다 — 깊이 0에서 문법의 절 이름(최대 세 낱말 ·
/// `GROUP BY`·`LEFT OUTER JOIN`)에 맞는 첫 것이 절 · 깊이 0에서 `(`를 만나면(함수 인자·IN 목록 안) `None` · 서브쿼리 안이면 그 안의
/// `SELECT`/`FROM`…이 먼저 걸린다. 첫 낱말 = 문장 종류.
///
/// ★ T-200 CASE 식 상태(10-31 · 82 §10-4-3): 같은 걷기에서 같은 괄호 깊이의 `CASE`/`END` 짝을 센다 — 절(또는 `(`)에 닿기 전에
/// **짝 안 맞는 `CASE`** 가 있으면 그 안에서 캐럿에 가장 가까운 `WHEN`/`THEN`/`ELSE`로 자리를 정한다(닫힌 안쪽 CASE … END 안의 낱말은
/// 세지 않음 · PL/SQL `END IF`/`END LOOP`는 CASE 닫기가 아니고 `END CASE`는 닫기 · MERGE `WHEN MATCHED`는 절 이름이라 먼저 걸림).
fn grammar_clause(
    before: &[&Word<'_>],
    dialect: Option<Dialect>,
) -> (
    Option<String>,
    Option<String>,
    crate::grammar::ClausePos,
    Option<crate::grammar::CasePos>,
) {
    use crate::grammar::{CasePos, ClausePos};
    let g = crate::grammar::for_dialect(dialect);
    let names = g.clause_names();
    // ★ T-200 절 안 위치(10-30): 절을 찾은 뒤 그 절의 마지막 낱말 인덱스 `i`로 자리를 판정한다 — 캐럿 바로 앞까지 낱말이 없으면 First ·
    //   마지막 낱말이 `,`면 AfterComma(깊이 0 = 같은 절 안) · 그 밖 Other.
    let pos_at = |i: usize, len: usize, last: Option<&str>| -> ClausePos {
        if i + 1 >= len {
            ClausePos::First
        } else if last == Some(",") {
            ClausePos::AfterComma
        } else {
            ClausePos::Other
        }
    };
    let up: Vec<String> = before
        .iter()
        .map(|w| {
            if w.quoted {
                String::new()
            } else {
                w.text.to_ascii_uppercase()
            }
        })
        .collect();
    let stmt = up.first().cloned().filter(|s| !s.is_empty() && s != "(");
    let mut depth = 0i32;
    // CASE 상태: 닫힌 CASE … END 깊이(뒤에서 앞으로) · 짝 안 맞는 CASE 안의 마지막 WHEN/THEN/ELSE · 판정 결과.
    let mut case_depth = 0u32;
    let mut case_word: Option<&str> = None;
    let mut case_pos: Option<CasePos> = None;
    let mut i = up.len();
    while i > 0 {
        i -= 1;
        match up[i].as_str() {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    return (stmt, None, ClausePos::Other, case_pos);
                }
                depth -= 1;
            }
            _ if depth == 0 => {
                for n in (1..=3).rev() {
                    if i + 1 >= n {
                        let cand = up[i + 1 - n..=i].join(" ");
                        if names.contains(&cand) {
                            let pos = pos_at(i, up.len(), up.last().map(String::as_str));
                            return (stmt, Some(cand), pos, case_pos);
                        }
                    }
                }
                if case_pos.is_none() {
                    match up[i].as_str() {
                        // `END IF`/`END LOOP`(PL/SQL 블록 닫기)는 건너뛰고 · 그 밖의 `END`는 CASE 닫기.
                        "END" => {
                            if !matches!(up.get(i + 1).map(String::as_str), Some("IF" | "LOOP")) {
                                case_depth += 1;
                            }
                        }
                        "CASE" => {
                            if i > 0 && up[i - 1] == "END" {
                                // `END CASE`(PL/SQL CASE 문 닫기) — END도 같이 소비.
                                case_depth += 1;
                                i -= 1;
                            } else if case_depth > 0 {
                                case_depth -= 1;
                            } else {
                                case_pos = Some(match case_word {
                                    Some("WHEN") => CasePos::AfterWhen,
                                    Some("THEN") => CasePos::AfterThen,
                                    Some("ELSE") => CasePos::AfterElse,
                                    _ => CasePos::AfterOpen,
                                });
                            }
                        }
                        w @ ("WHEN" | "THEN" | "ELSE")
                            if case_depth == 0 && case_word.is_none() =>
                        {
                            case_word = Some(w);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (stmt, None, ClausePos::Other, case_pos)
}

fn is_word(w: &Word<'_>, kw: &str) -> bool {
    !w.quoted && w.text.eq_ignore_ascii_case(kw)
}

fn is_name(w: &Word<'_>) -> bool {
    w.quoted
        || w.text
            .as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
}

/// 캐럿 문맥.
#[must_use]
pub fn context_at(src: &str, caret: usize, dialect: Option<Dialect>) -> Context {
    context_at_in(src, caret, dialect, false, true)
}

/// [`context_at`]과 같되 별칭 표가 **문장 전체**([`alias_table_deep`] · 바깥 먼저 · 범위 구분 없음) — 문장을 한 번에 분석하는
/// Ctrl 링크용(캐럿이 없다). 완성은 [`context_at`](캐럿 범위 = [`alias_table_scoped`])을 쓴다.
#[must_use]
pub fn context_at_flat(src: &str, caret: usize, dialect: Option<Dialect>) -> Context {
    context_at_in(src, caret, dialect, false, false)
}

/// `whole` = 문서 전체를 **한 문장**으로(PG 달러 인용 본문 = PL/pgSQL 블록 · `;`마다 나누면 둘째 선언부터 DECLARE 구역을 잃는다).
fn context_at_in(
    src: &str,
    caret: usize,
    dialect: Option<Dialect>,
    whole: bool,
    scoped: bool,
) -> Context {
    let mut c = context_at_raw(src, caret, dialect, whole, scoped);
    c.alias_follows = c.alias_ok && alias_follows_at(src, c.replace.end, dialect);
    c
}

/// ★ 캐럿 낱말 뒤에 별칭이 이미 있는가(순수 · 사용자 10-29): `from`부터 낱말 꼬리와 공백(줄바꿈 포함)을 건너뛴 다음 토큰이
/// `AS` · 인용 이름(`"…"` · `[…]` · `` `…` ``) · 키워드가 아닌 식별자면 true. `,` · `;` · `)` · 끝 · 키워드(`WHERE`·`JOIN`…)면 false.
pub fn alias_follows_at(src: &str, from: usize, dialect: Option<Dialect>) -> bool {
    let b = src.as_bytes();
    let mut i = from.min(b.len());
    while i < b.len() && (is_ident_char(b[i]) || b[i] == b'$' || b[i] == b'#') {
        i += 1;
    }
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    let Some(&c) = b.get(i) else {
        return false;
    };
    if matches!(c, b'"' | b'[' | b'`') {
        return true;
    }
    if !is_ident_char(c) || c.is_ascii_digit() {
        return false;
    }
    let s = i;
    while i < b.len() && is_ident_char(b[i]) {
        i += 1;
    }
    let word = src[s..i].to_ascii_uppercase();
    // ★ 별칭이 될 수 없는 낱말(`NOT_ALIAS` — `INNER`·`LEFT`·`CROSS`·`NATURAL` …)도 키워드로 본다(사용자 11-19: 완성 키워드 표에는
    //   `INNER`가 없어 `FROM t|⏎INNER JOIN …`에서 "별칭이 뒤따른다"로 오판 → 자동 별칭이 안 붙었다 · 별칭 표가 쓰는 목록과 같은 기준).
    word == "AS"
        || !(keywords_for(dialect).any(|k| k == word) || NOT_ALIAS.contains(&word.as_str()))
}

fn context_at_raw(
    src: &str,
    caret: usize,
    dialect: Option<Dialect>,
    whole: bool,
    scoped: bool,
) -> Context {
    // 글자 경계로 내림(글자 중간 위치를 받아도 패닉 없음 · T-579).
    let mut caret = caret.min(src.len());
    while !src.is_char_boundary(caret) {
        caret -= 1;
    }
    let b = src.as_bytes();
    // 접두 = 캐럿 앞 식별자 글자들(`:`·`&`·`@` 접두 포함).
    let mut s = caret;
    while s > 0 && (is_ident_char(b[s - 1]) || b[s - 1] == b'$' || b[s - 1] == b'#') {
        s -= 1;
    }
    if s > 0 && matches!(b[s - 1], b':' | b'&' | b'@') && s < caret {
        s -= 1;
    }
    let prefix = src[s..caret].to_string();
    let mut replace = s..caret;
    let none = Context {
        kind: CtxKind::None,
        prefix: prefix.clone(),
        replace: replace.clone(),
        aliases: Vec::new(),
        statement: 0..0,
        paren_owner: None,
        paren_into: false,
        star: None,
        from_chain: false,
        clause: None,
        clause_pos: crate::grammar::ClausePos::Other,
        case_pos: None,
        stmt_kind: None,
        alias_ok: false,
        alias_follows: false,
    };
    let stmt = if whole {
        0..src.len()
    } else {
        let Some(item) = statement_at_in(src, caret, dialect) else {
            // 문장이 없으면(빈 문서) 시작 문맥.
            return Context {
                kind: CtxKind::Start,
                ..none
            };
        };
        let stmt = item.span;
        // 캐럿이 문장 밖(다음 문장 앞 빈 자리)이면 시작 문맥.
        if caret < stmt.start || caret > stmt.end + 1 {
            return Context {
                kind: CtxKind::Start,
                ..none
            };
        }
        stmt
    };
    let text = &src[stmt.start..stmt.end.min(src.len())];
    let classes = classify(text);
    let rel = (s.max(stmt.start) - stmt.start).min(classes.len());
    // ★ PostgreSQL 달러 인용 본문(`$$ … $$` · 사용자 10-09): 렉서는 문자열로 보지만 완성에는 **그 안이 PL/pgSQL 문서**다 → 본문만
    //   떼어 같은 분석을 다시 하고 구간을 되돌린다(선언부 자료형 · FROM 테이블 · 식 전부 그대로).
    if let Some((bs, be)) = dollar_body_at(text, &classes, rel) {
        let body = &text[bs..be];
        let inner_caret = (caret - stmt.start).saturating_sub(bs).min(body.len());
        let mut c = context_at_in(body, inner_caret, dialect, true, scoped);
        let off = stmt.start + bs;
        c.replace = c.replace.start + off..c.replace.end + off;
        c.statement = c.statement.start + off..c.statement.end + off;
        return c;
    }
    // 접두 바로 앞 글자의 부류 — 문자열/주석이면 팝업 없음.
    if rel > 0 && !matches!(classes[rel - 1], Class::Code | Class::Ident) {
        return none;
    }
    if rel < classes.len()
        && matches!(
            classes[rel],
            Class::Str | Class::LineComment | Class::BlockComment
        )
    {
        return none;
    }
    let ws = words(text, &classes);
    // ★ 범위(사용자 11-19): 완성 = 캐럿이 든 괄호 블록부터 바깥으로(안쪽이 이긴다 · 형제 서브쿼리는 안 보인다).
    let aliases = if scoped {
        alias_table_scoped_in(&ws, rel, dialect, text)
    } else {
        let mut a = alias_table_deep(&ws);
        if dialect.is_some_and(|d| nsql_core::Caps::of(d).syntax.output_pseudo_tables) {
            add_output_pseudo(&ws, &mut a);
        }
        a
    };
    // 접두 앞의 낱말들(접두 자체는 뺀다).
    let before: Vec<&Word<'_>> = ws.iter().filter(|w| w.end <= rel).collect();
    if before.is_empty() {
        return Context {
            kind: CtxKind::Start,
            prefix,
            replace,
            aliases,
            statement: stmt,
            paren_owner: None,
            paren_into: false,
            star: None,
            from_chain: false,
            clause: None,
            clause_pos: crate::grammar::ClausePos::Other,
            case_pos: None,
            stmt_kind: None,
            alias_ok: false,
            alias_follows: false,
        };
    }
    let (stmt_kind, clause, clause_pos, case_pos) = grammar_clause(&before, dialect);
    let (paren_owner, paren_into) = paren_owner(&before).unwrap_or((None, false));
    let last = before[before.len() - 1];
    // ★ 도메인이 붙은 Oracle DB 링크 이름(T-501 · `FROM t@LINK.|` · `FROM t@LINK.EXAMPLE.CO|`): `@링크` 뒤로 **붙어서** 이어진
    //   `.조각`들 안에서도 링크 자리 — 접두·치환 구간 = `@` 뒤 전체(`LINK.EXAMPLE.CO`). 점 가지(`qualifier.`)보다 먼저 본다
    //   (종전 = 점 가지가 한정자를 못 찾아 후보 없음 · 조각만 치환).
    if dialect == Some(Dialect::Oracle) {
        let mut k = before.len();
        let mut right = rel;
        let mut dots = 0usize;
        let at = loop {
            if k == 0 {
                break None;
            }
            let w = before[k - 1];
            if w.end != right {
                break None;
            }
            if w.text == "." {
                dots += 1;
            } else if !w.quoted && w.text.len() > 1 && w.text.starts_with('@') {
                break Some(k - 1);
            } else if !is_name(w) {
                break None;
            }
            right = w.start;
            k -= 1;
        };
        if let Some(ai) = at.filter(|_| dots > 0) {
            let head = &before[..ai];
            let at_start = before[ai].start;
            if head.last().is_some_and(|w| is_name(w) && w.end == at_start)
                && relation_alias_pos(head)
            {
                let from = stmt.start + at_start + 1;
                return Context {
                    kind: CtxKind::Want(Want::DbLink),
                    prefix: src[from..caret].to_string(),
                    replace: from..caret,
                    aliases,
                    statement: stmt,
                    paren_owner,
                    paren_into,
                    star: None,
                    from_chain: false,
                    clause,
                    clause_pos,
                    case_pos,
                    alias_ok: dblink_alias_ok(head, stmt_kind.as_deref(), dialect),
                    stmt_kind,
                    alias_follows: false,
                };
            }
        }
    }
    // `qualifier.` — 점이 접두 바로 앞에 붙어 있을 때만.
    if last.text == "." && last.end == rel {
        let mut q = String::new();
        let mut k = before.len() - 1;
        // `a.b.` 사슬을 거꾸로 모은다.
        while k > 0 {
            let name = before[k - 1];
            if !is_name(name) {
                break;
            }
            if q.is_empty() {
                q = name.text.to_string();
            } else {
                q = format!("{}.{}", name.text, q);
            }
            if k >= 2 && before[k - 2].text == "." {
                k -= 2;
            } else {
                break;
            }
        }
        // ★ 관계 자리의 두 단계 사슬(`FROM 스키마.테이블.|`)은 완성 없음 — FROM 자리는 테이블 수준까지(사용자 09-24 "Table 뒤에
        //   dot이 찍혀도 인텔리센스가 동작하지 않도록"). 사슬 앞 낱말(`before[k-1]`)이 FROM/JOIN/… 또는 관계 목록의 콤마일 때.
        let chain_head = &before[..k.saturating_sub(1)];
        let rel_pos = relation_after_word(chain_head)
            || chain_head
                .last()
                .is_some_and(|w| w.text == "," && in_from_list(chain_head));
        let from_chain = rel_pos;
        // ★ 한정 이름의 관계 자리(`FROM 스키마.|` · `FROM DB.소유자.|`)도 자동 별칭 대상(사용자 10-21 "Schema.Table A · Database.owner.Table A"):
        //   별칭 허용 판정은 사슬 **앞** 낱말들(`chain_head` = FROM/JOIN/콤마로 끝남)로 — 관계 자리와 같은 규칙(`alias_allowed`).
        let alias_ok = from_chain && alias_allowed(chain_head, stmt_kind.as_deref(), dialect);
        // ★ 이름 없는 `.`(`ㅁ.`처럼 식별자가 아닌 글자 뒤 · 사용자 09-24 "별칭이 아니면 아무것도 보이지 않아야") = 고를 것 없음.
        // ★ 관계의 **별칭 자리**(`FROM t A.|` · `JOIN s.t AS A.|` · `FROM ( … ) A.|` · 사용자 11-19 "FROM 절의 `A.` 뒤에는 컬럼이
        //   들어갈 수 없다") = 고를 것 없음 — 컬럼은 ON·WHERE·SELECT 목록에서만([`relation_alias_pos`]).
        if q.is_empty() || (!rel_pos && !q.contains('.') && relation_alias_pos(chain_head)) {
            return Context {
                kind: CtxKind::None,
                ..none
            };
        }
        return Context {
            kind: CtxKind::Member { qualifier: q },
            prefix,
            replace,
            aliases,
            statement: stmt,
            paren_owner,
            paren_into,
            star: None,
            from_chain,
            clause,
            clause_pos,
            case_pos,
            stmt_kind,
            alias_ok,
            alias_follows: false,
        };
    }
    // ★ `*` / `alias.*` 바로 뒤(접두 없음 · `COUNT(*`는 제외): "모든 컬럼" 조각 자리 — 치환 구간 = 별표(와 별칭) 전체.
    let star = if prefix.is_empty() && last.text == "*" && last.end == rel {
        let n = before.len();
        let after_paren = n >= 2 && before[n - 2].text == "(";
        if after_paren {
            None
        } else if n >= 3 && before[n - 2].text == "." && is_name(before[n - 3]) {
            replace = (stmt.start + before[n - 3].start)..caret;
            Some(Star {
                qualifier: Some(before[n - 3].text.to_string()),
            })
        } else {
            replace = (stmt.start + last.start)..caret;
            Some(Star { qualifier: None })
        }
    } else {
        None
    };
    // ★ Oracle DB 링크 자리(11-19): 관계 이름에 **바로 붙은** `@`(`FROM t@|` · `FROM s.t@LN|`) — 접두에서 `@`를 떼어 링크 이름만
    //   견준다. 공백을 둔 `t @x`·식 자리의 `@`는 해당 없음.
    if dialect == Some(Dialect::Oracle) {
        let at_prefix = prefix.starts_with('@');
        let bare_at = prefix.is_empty() && last.text == "@" && last.end == rel;
        if at_prefix || bare_at {
            let (head, at_pos) = if bare_at {
                (&before[..before.len() - 1], last.start)
            } else {
                (&before[..], rel)
            };
            if head.last().is_some_and(|w| is_name(w) && w.end == at_pos)
                && relation_alias_pos(head)
            {
                let (prefix, replace) = if at_prefix {
                    (prefix[1..].to_string(), (replace.start + 1)..replace.end)
                } else {
                    (prefix, replace)
                };
                // ★ 자동 별칭(사용자 11-19 "링크가 붙은 테이블에도 Alias 붙이기"): 링크를 고르면 `t@link A` — 허용 여부는 관계 이름
                //   사슬 **앞** 낱말(FROM/JOIN/…)로 보는 종전 규칙 그대로([`alias_allowed`] · 뒤에 별칭이 이미 있으면 호출자가 끈다).
                let alias_ok = dblink_alias_ok(head, stmt_kind.as_deref(), dialect);
                return Context {
                    kind: CtxKind::Want(Want::DbLink),
                    prefix,
                    replace,
                    aliases,
                    statement: stmt,
                    paren_owner,
                    paren_into,
                    star: None,
                    from_chain: false,
                    clause,
                    clause_pos,
                    case_pos,
                    stmt_kind,
                    alias_ok,
                    alias_follows: false,
                };
            }
        }
    }
    // ★ T-317: 사용자 루틴 인자 자리(`EXEC [s.]proc |` · `, |`) — 시스템 표(`Want::ProcParam`)에 없는 루틴.
    if let Some(name) = exec_user_routine(&before, dialect) {
        return Context {
            kind: CtxKind::ExecArgs {
                routine: name.clone(),
            },
            prefix,
            replace,
            aliases,
            statement: stmt,
            paren_owner: Some(name),
            paren_into: false,
            star: None,
            from_chain: false,
            clause,
            clause_pos,
            case_pos,
            stmt_kind,
            alias_ok: false,
            alias_follows: false,
        };
    }
    // ★ 특정 종류만 고르는 자리(10-01 ⑩) — 관계 판정보다 먼저(`DROP VIEW |` · `USE |` · `EXEC |`).
    if let Some(w) = want_at(&before, stmt_kind.as_deref(), dialect) {
        // 파라미터 자리 = 시그니처 도움의 주인도 그 프로시저(`EXEC sp_x` 는 괄호가 없다 · T-316).
        let paren_owner = match w {
            Want::ProcParam(p) => Some(p.to_string()),
            _ => paren_owner,
        };
        return Context {
            kind: CtxKind::Want(w),
            prefix,
            replace,
            aliases,
            statement: stmt,
            paren_owner,
            paren_into,
            star: None,
            from_chain: false,
            clause,
            clause_pos,
            case_pos,
            stmt_kind,
            alias_ok: false,
            alias_follows: false,
        };
    }
    // 관계 자리: 바로 앞 낱말이 FROM/JOIN/… 이거나, 콤마 앞 관계 목록이 이어지는 중 · `ON`/`USING`은 문장에 따라.
    let relation = relation_after_word(&before)
        || relation_after_special(last, stmt_kind.as_deref())
        || (last.text == "," && in_from_list(&before));
    if relation {
        let alias_ok = alias_allowed(&before, stmt_kind.as_deref(), dialect);
        return Context {
            kind: CtxKind::Relation,
            prefix,
            replace,
            aliases,
            statement: stmt,
            paren_owner,
            paren_into,
            star: None,
            from_chain: false,
            clause,
            clause_pos,
            case_pos,
            stmt_kind,
            alias_ok,
            alias_follows: false,
        };
    }
    // ★ 관계 이름 바로 뒤(별칭을 적는 자리 · 11-19) — 식이 아니다.
    if star.is_none() && relation_alias_pos(&before) {
        return Context {
            kind: CtxKind::AliasSlot,
            prefix,
            replace,
            aliases,
            statement: stmt,
            paren_owner,
            paren_into,
            star: None,
            from_chain: false,
            clause,
            clause_pos,
            case_pos,
            stmt_kind,
            alias_ok: false,
            alias_follows: false,
        };
    }
    Context {
        kind: CtxKind::Expr,
        prefix,
        replace,
        aliases,
        statement: stmt,
        paren_owner,
        paren_into,
        star,
        from_chain: false,
        clause,
        clause_pos,
        case_pos,
        stmt_kind,
        alias_ok: false,
        alias_follows: false,
    }
}

/// 캐럿을 감싸는 안 닫힌 `(`의 주인 — 바로 앞 이름(`a.b.c` 사슬)과, 그 앞이 `INTO`인가. 주인이 키워드(`IN`·`VALUES`·`EXISTS` …)면 없음.
/// 반환 `Some((None, _))`는 "안 닫힌 괄호는 있으나 주인이 없다"(그룹 괄호).
fn paren_owner(before: &[&Word<'_>]) -> Option<(Option<String>, bool)> {
    let mut depth = 0i32;
    let mut open: Option<usize> = None;
    for (i, w) in before.iter().enumerate().rev() {
        match w.text {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    open = Some(i);
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let k = open?;
    if k == 0 || !is_name(before[k - 1]) || NOT_OWNER.iter().any(|x| is_word(before[k - 1], x)) {
        return Some((None, false));
    }
    // `a.b.c(` 사슬을 거꾸로.
    let mut name = before[k - 1].text.to_string();
    let mut j = k - 1;
    while j >= 2 && before[j - 1].text == "." && is_name(before[j - 2]) {
        name = format!("{}.{}", before[j - 2].text, name);
        j -= 2;
    }
    let into = j >= 1 && is_word(before[j - 1], "INTO");
    Some((Some(name), into))
}

/// `(` 앞에 있어도 함수·테이블 주인이 아닌 낱말.
const NOT_OWNER: &[&str] = &[
    "IN",
    "VALUES",
    "EXISTS",
    "AND",
    "OR",
    "NOT",
    "ON",
    "WHERE",
    "SELECT",
    "FROM",
    "SET",
    "THEN",
    "ELSE",
    "CASE",
    "WHEN",
    "OVER",
    "AS",
    "JOIN",
    "USING",
    "BY",
    "HAVING",
    "IF",
    "WHILE",
    "RETURN",
    "IS",
    "LOOP",
    "BETWEEN",
    "LIKE",
    "ANY",
    "ALL",
    "SOME",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "MINUS",
    "WITH",
    "RETURNING",
    "DEFAULT",
    "CHECK",
    "REFERENCES",
    "KEY",
    "TABLE",
    "INDEX",
    "VIEW",
    "PROCEDURE",
    "FUNCTION",
    "TRIGGER",
    "TYPE",
    "PARTITION",
    "DISTINCT",
];

/// ★ `head` 바로 뒤가 **관계의 별칭 자리**인가(11-19 · 순수) — `head`의 끝이 ① 관계 이름(`t` · `s.t` · `db.s.t`)이고 그 앞이
/// FROM/JOIN/…(또는 FROM 목록의 `,`)이거나 ② FROM 목록 안에서 닫힌 괄호(`( SELECT … )` · `f(x)` · `PARTITION (p)`)일 때 ·
/// 사이의 `AS` 하나는 건너뛴다. `ON`·`WHERE`·`CONNECT BY`·`FOR UPDATE OF` 뒤는 이름 앞이 관계 키워드가 아니라 거짓(= 컬럼 자리).
fn relation_alias_pos(head: &[&Word<'_>]) -> bool {
    let mut h = head;
    if h.last().is_some_and(|w| is_word(w, "AS")) {
        h = &h[..h.len() - 1];
    }
    let Some(last) = h.last() else {
        return false;
    };
    if last.text == ")" {
        return in_from_list(h);
    }
    // Oracle DB 링크 꼬리(`t@link` · `s.t@link.example.com`)는 먼저 건너뛴다 — 낱말 `@link` 뒤의 `.조각`들까지.
    let mut n = dblink_tail_start(h);
    // 이름 사슬을 거꾸로 건넌다.
    loop {
        if n == 0 || !is_name(h[n - 1]) {
            return false;
        }
        n -= 1;
        if n >= 1 && h[n - 1].text == "." {
            n -= 1;
        } else {
            break;
        }
    }
    let pre = &h[..n];
    // `FOR UPDATE OF a.|`의 UPDATE는 관계 키워드가 아니다(잠금 대상 컬럼 자리).
    if pre.len() >= 2 && is_word(pre[pre.len() - 1], "UPDATE") && is_word(pre[pre.len() - 2], "FOR")
    {
        return false;
    }
    pre.last().is_some_and(|w| {
        RELATION_AFTER.iter().any(|kw| is_word(w, kw)) || (w.text == "," && in_from_list(pre))
    })
}

/// DB 링크 자리의 자동 별칭 허용 — `head` = `@` 앞까지의 낱말(끝 = 관계 이름 사슬) · 사슬 **앞** 낱말로 [`alias_allowed`].
fn dblink_alias_ok(head: &[&Word<'_>], stmt_kind: Option<&str>, dialect: Option<Dialect>) -> bool {
    let mut n = head.len();
    while n > 0 && is_name(head[n - 1]) {
        n -= 1;
        if n >= 1 && head[n - 1].text == "." {
            n -= 1;
        } else {
            break;
        }
    }
    alias_allowed(&head[..n], stmt_kind, dialect)
}

/// `h`의 끝에 붙은 DB 링크 꼬리(`@link` + `.조각`들)가 시작하는 색인 — 꼬리가 없으면 `h.len()`.
fn dblink_tail_start(h: &[&Word<'_>]) -> usize {
    let mut m = h.len();
    while m >= 2 && is_name(h[m - 1]) && h[m - 2].text == "." {
        m -= 2;
    }
    if m >= 1 && !h[m - 1].quoted && h[m - 1].text.len() > 1 && h[m - 1].text.starts_with('@') {
        m - 1
    } else {
        h.len()
    }
}

/// 콤마 앞이 FROM 목록인가 — 마지막 절 키워드가 FROM/JOIN 계열이면.
fn in_from_list(before: &[&Word<'_>]) -> bool {
    let mut depth = 0i32;
    for w in before.iter().rev() {
        match w.text {
            ")" => depth += 1,
            "(" => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            _ if depth == 0 => {
                if is_word(w, "FROM") || is_word(w, "JOIN") || is_word(w, "UPDATE") {
                    return true;
                }
                if [
                    "SELECT", "WHERE", "SET", "VALUES", "GROUP", "ORDER", "HAVING", "ON", "INTO",
                ]
                .iter()
                .any(|k| is_word(w, k))
                {
                    return false;
                }
            }
            _ => {}
        }
    }
    false
}

/// ★ 서브쿼리 안의 별칭까지(10-21 · 134차 win · 사용자 "서브쿼리 안 `T1.컬럼`의 설명이 안 보인다"): [`alias_table`]은 `( … ) s`를 통째로
/// 건너뛰어 그 안 `FROM t T1`의 `T1`을 모른다 → 괄호 그룹마다 재귀해 합친다(바깥 먼저 · 같은 이름은 바깥이 이긴다 · 함수 인자 괄호는
/// FROM이 없어 아무것도 안 보탠다). 문맥([`context_at`]) = 서브쿼리 안 완성 · Ctrl 링크(문장 전체를 한 번에 분석)가 같이 쓴다.
#[must_use]
pub fn alias_table_deep(ws: &[Word<'_>]) -> Vec<Alias> {
    let mut out = alias_table(ws);
    let mut i = 0;
    while i < ws.len() {
        if ws[i].text != "(" {
            i += 1;
            continue;
        }
        let end = skip_parens(ws, i);
        // 안쪽 = `(` 다음부터 짝 `)` 앞까지(짝이 없으면 끝까지).
        let close = if end > i + 1 && ws.get(end - 1).is_some_and(|w| w.text == ")") {
            end - 1
        } else {
            end
        };
        if close > i + 1 {
            for a in alias_table_deep(&ws[i + 1..close]) {
                if !out.iter().any(|o| o.alias.eq_ignore_ascii_case(&a.alias)) {
                    out.push(a);
                }
            }
        }
        i = end.max(i + 1);
    }
    out
}

/// ★ 문장이 가리키는 **실테이블** 이름들((스키마?, 이름) · T-138 "조회는 됐는데 트리에 없다" 신호의 원천): FROM/JOIN/UPDATE/
/// INTO/DELETE 뒤의 이름을 서브쿼리 안까지 모으고 CTE·파생 테이블 별칭은 뺀다 · 대소문자 무시 중복 제거. 순수.
#[must_use]
pub fn statement_tables(sql: &str) -> Vec<(Option<String>, String)> {
    let classes = classify(sql);
    let ws = words(sql, &classes);
    let mut out: Vec<(Option<String>, String)> = Vec::new();
    for a in alias_table_deep(&ws) {
        if a.local || a.table.is_empty() {
            continue;
        }
        let same = |o: &(Option<String>, String)| {
            o.1.eq_ignore_ascii_case(&a.table)
                && o.0.as_deref().map(str::to_ascii_lowercase)
                    == a.schema.as_deref().map(str::to_ascii_lowercase)
        };
        if !out.iter().any(same) {
            out.push((a.schema, a.table));
        }
    }
    out
}

/// alias 표 — `FROM/JOIN/UPDATE/INTO/DELETE FROM` 뒤 `[schema.]table [AS] alias`(콤마·JOIN 반복) + CTE 이름.
/// 서브쿼리 안은 보지 않는다(그 안까지 = [`alias_table_deep`]).
#[must_use]
pub fn alias_table(ws: &[Word<'_>]) -> Vec<Alias> {
    alias_table_impl(ws, false, 0, &[], None)
}

/// ★ 캐럿 범위의 별칭 표(사용자 11-19 "서브쿼리는 괄호 블록 안에서만 별칭이 적용") — `pos`(낱말과 같은 바이트 기준)를 감싸는
/// 괄호 그룹을 **안쪽부터 바깥으로** 훑어 그 층의 FROM/JOIN·CTE만 모은다: 같은 이름 = 안쪽이 이긴다 · 바깥 층은 상관 서브쿼리를
/// 위해 보인다 · **형제·자식 서브쿼리 안의 별칭은 안 보인다**. 파생 테이블은 [`Alias::derived`]에 출력 컬럼.
#[must_use]
pub fn alias_table_scoped(ws: &[Word<'_>], pos: usize) -> Vec<Alias> {
    alias_table_scoped_src(ws, pos, None)
}

/// [`alias_table_scoped`] 본체 — `src` = 낱말을 뽑은 원문(문장 텍스트 · 있으면 낱말 사이에 숨은 **문자열 리터럴**을 가려
/// 원본 추적이 `'Y' AS x`를 컬럼으로 오해하지 않는다 · 낱말 목록에는 문자열이 없다).
fn alias_table_scoped_src(ws: &[Word<'_>], pos: usize, src: Option<&str>) -> Vec<Alias> {
    let mut opens: Vec<usize> = Vec::new();
    for (i, w) in ws.iter().enumerate() {
        if w.start >= pos {
            break;
        }
        if w.text == "(" {
            opens.push(i);
        } else if w.text == ")" {
            opens.pop();
        }
    }
    // 층별 표 = 바깥부터(안쪽 층이 바깥 `WITH`의 CTE를 알아야 `FROM cte`·`(SELECT * FROM cte) x`를 푼다).
    let mut parts: Vec<&[Word<'_>]> = vec![ws];
    for &open in &opens {
        parts.push(group_inner(ws, open).0);
    }
    let mut ctes: Vec<Alias> = Vec::new();
    let mut levels: Vec<Vec<Alias>> = Vec::new();
    for part in &parts {
        // ★ 같은 층의 **가지**(사용자 11-19): `UNION`/`INTERSECT`/`MINUS`/`EXCEPT`로 이어진 SELECT들과 PL/SQL 블록 안의 `;` 문장들은
        //   괄호 층은 같아도 별칭이 서로 보이지 않는다 — `pos`가 든 가지의 FROM만 모은다(종전 = 층 전체를 한 묶음 · 같은 이름은
        //   처음 것이 이겨 둘째 가지의 `A.컬럼`이 첫 가지 테이블로 풀렸다).
        let sub = branch_of(part, pos);
        let lv = if sub.len() == part.len() {
            alias_table_impl(part, true, 0, &ctes, src)
        } else {
            // 가지 밖(첫 가지 앞의 `WITH`)에서 정의한 CTE는 모든 가지에서 보인다 → **첫 가지**에서 CTE만 얻어 넘긴다.
            // ★ 종전 = 층 전체를 훑었다(11-25 사용자 "복사/붙여넣기 지연" 실측: PL/SQL 패키지 본문은 한 층에 `;` 문장이 수천 —
            //   가지마다 층 전체 = 문서 크기의 제곱 · Debug 60 KB에 11 초). `WITH`는 가지의 맨 앞에만 올 수 있어 첫 가지로 충분하고,
            //   뒤 가지가 스스로 정의한 CTE는 아래 그 가지 분석이 얻는다(다른 `;` 문장의 CTE가 새어 보이던 것도 함께 막힌다).
            let first = branch_of(part, part.first().map_or(0, |w| w.start));
            let level_ctes: Vec<Alias> = if std::ptr::eq(first.as_ptr(), sub.as_ptr()) {
                Vec::new()
            } else {
                alias_table_impl(first, true, 0, &ctes, src)
                    .into_iter()
                    .filter(is_cte)
                    .collect()
            };
            let mut vis = ctes.clone();
            vis.extend(level_ctes.iter().cloned());
            let mut lv = alias_table_impl(sub, true, 0, &vis, src);
            for c in level_ctes {
                if !lv.iter().any(|a| a.alias.eq_ignore_ascii_case(&c.alias)) {
                    lv.push(c);
                }
            }
            lv
        };
        ctes.extend(lv.iter().filter(|a| is_cte(a)).cloned());
        levels.push(lv);
    }
    // 합치기 = 안쪽부터(같은 이름은 안쪽이 이긴다 · 같은 층의 같은 이름은 종전대로 처음 것).
    let mut out: Vec<Alias> = Vec::new();
    // `outer` = 별칭이 있는 층만 센 순번(함수 괄호처럼 빈 층은 건너뛴다 → `COUNT(*|)`도 바로 그 SELECT의 FROM이 0층).
    let mut rank = 0u8;
    for lv in levels.into_iter().rev() {
        if lv.is_empty() {
            continue;
        }
        let mut here: Vec<Alias> = Vec::new();
        for mut a in lv {
            if !out.iter().any(|o| o.alias.eq_ignore_ascii_case(&a.alias))
                && !here.iter().any(|o| o.alias.eq_ignore_ascii_case(&a.alias))
            {
                a.outer = rank;
                here.push(a);
            }
        }
        out.extend(here);
        rank = rank.saturating_add(1);
    }
    out
}

/// 같은 괄호 층을 **별칭이 서로 안 보이는 가지**로 가르는 낱말인가 — 집합 연산자(`UNION` · `INTERSECT` · `MINUS` · `EXCEPT`)와
/// 문장 끝 `;`(PL/SQL 블록 안의 문장들 · 분할 단위가 블록 전체라 한 층에 여러 문장이 든다). Ctrl 링크의 별칭 캐시도 이것으로 가른다.
#[must_use]
pub fn is_scope_separator(w: &Word<'_>) -> bool {
    !w.quoted
        && (w.text == ";"
            || ["UNION", "INTERSECT", "MINUS", "EXCEPT"]
                .iter()
                .any(|k| w.text.eq_ignore_ascii_case(k)))
}

/// 층(`part` = 괄호 그룹 안쪽 또는 문장 전체)에서 `pos`가 든 가지 — 그 층의 가름 낱말만 본다(안쪽 괄호는 건너뛴다).
/// 가름 낱말이 없으면 층 전체. `pos`가 가름 낱말의 시작과 같으면 앞 가지.
fn branch_of<'w, 'a>(part: &'w [Word<'a>], pos: usize) -> &'w [Word<'a>] {
    let (mut s, mut e) = (0, part.len());
    let mut i = 0;
    while i < part.len() {
        if part[i].text == "(" {
            i = skip_parens(part, i).max(i + 1);
            continue;
        }
        if is_scope_separator(&part[i]) {
            if part[i].start < pos {
                s = i + 1;
            } else {
                e = i;
                break;
            }
        }
        i += 1;
    }
    &part[s..e]
}

/// ★ 분할 단위(`unit` = `statement_at`의 한 항목 원문) 안에서 `pos`(단위 기준 바이트)가 든 **`;` 문장**의 구간(사용자 11-19
///   "프로시저 전체가 한 문장으로 잡힌다") — PL/SQL 블록은 단독 `/`까지가 한 단위라 안의 DML들이 한 문장으로 보였다. 문자열·주석 안의
///   `;`는 낱말이 아니라 세지 않는다. 안쪽 `;`가 없는 보통 문장은 단위 전체. `pos`가 `;` 바로 뒤면 그 `;`로 끝난 문장.
#[must_use]
pub fn inner_statement_span(unit: &str, pos: usize) -> (usize, usize) {
    let classes = crate::lexer::classify(unit);
    let ws = crate::outline::words(unit, &classes);
    let (mut s, mut e) = (0, unit.len());
    for w in ws.iter().filter(|w| !w.quoted && w.text == ";") {
        if w.end < pos {
            s = w.end;
        } else {
            e = w.end;
            break;
        }
    }
    (s, e)
}

/// [`alias_table_scoped`] + 방언 꼬리(SQL Server `OUTPUT INSERTED.`/`DELETED.` 의사 테이블) — 완성 문맥과 Ctrl 링크가 같이 쓴다.
#[must_use]
pub fn alias_table_scoped_in(
    ws: &[Word<'_>],
    pos: usize,
    dialect: Option<Dialect>,
    src: &str,
) -> Vec<Alias> {
    let mut a = alias_table_scoped_src(ws, pos, Some(src));
    if dialect.is_some_and(|d| nsql_core::Caps::of(d).syntax.output_pseudo_tables) {
        add_output_pseudo(ws, &mut a);
    }
    a
}

/// ★ SELECT 목록 한 항목이 **실테이블 컬럼을 그대로** 내보내는가(11-19) — `[q.]col` · `[q.]col AS x` · `[q.]col x`만. `q`는 그 층의
/// 별칭(`level`)에서 풀고, 한정자가 없으면 그 층의 원천이 하나일 때만 그 원천. 파생 테이블이면 그 원본을 따라간다.
fn item_origin(item: &[Word<'_>], level: &[Alias], literal_before: bool) -> Option<ColOrigin> {
    // 항목 앞에 문자열 리터럴이 숨어 있다(`'Y' AS x` · `'Y' x`) = 컬럼이 아니다.
    if literal_before {
        return None;
    }
    let mut n = 0;
    while n < item.len()
        && (if n % 2 == 0 {
            is_name(&item[n])
        } else {
            item[n].text == "."
        })
    {
        n += 1;
    }
    if n % 2 == 0 {
        return None;
    }
    let rest = &item[n..];
    let alias_only = match rest {
        [] => true,
        [a] => is_name(a),
        [k, a] => is_word(k, "AS") && is_name(a),
        _ => false,
    };
    if !alias_only {
        return None;
    }
    let col = item[n - 1].text;
    let a = if n >= 3 {
        resolve_alias(level, item[n - 3].text)?
    } else if level.len() == 1 {
        &level[0]
    } else {
        return None;
    };
    match &a.derived {
        Some(d) => d.origin(col).cloned(),
        None if !a.local => Some((a.schema.clone(), a.table.clone(), col.to_string())),
        None => None,
    }
}

/// CTE 정의 줄인가(`WITH x AS (` = `alias == table` · local).
fn is_cte(a: &Alias) -> bool {
    a.local && a.alias == a.table
}

/// 이 층에서 보이는 CTE 전부 = 바깥 층 것 + 이 층에서 지금까지 정의한 것(안쪽 파생 테이블에 넘긴다).
fn visible_ctes(outer: &[Alias], here: &[Alias]) -> Vec<Alias> {
    outer
        .iter()
        .chain(here.iter().filter(|a| is_cte(a)))
        .cloned()
        .collect()
}

/// `ws[open]`(= `(`)의 안쪽 낱말들과 짝 `)` 다음 index(짝이 없으면 끝까지).
fn group_inner<'w, 'a>(ws: &'w [Word<'a>], open: usize) -> (&'w [Word<'a>], usize) {
    let end = skip_parens(ws, open);
    let close = if end > open + 1 && ws.get(end - 1).is_some_and(|w| w.text == ")") {
        end - 1
    } else {
        end
    };
    (&ws[(open + 1).min(close)..close], end)
}

/// 파생 테이블 재귀 상한(병적으로 깊은 중첩 보호).
const DERIVED_DEPTH_MAX: u8 = 12;

/// SELECT 목록 한 항목의 출력.
enum ItemOut<'a> {
    Name(&'a str),
    /// `*`(None) · `q.*`(Some(q)).
    Star(Option<&'a str>),
    Unnamed,
}

/// 낱말들이 `이름(.이름)*` 점 사슬뿐인가.
fn is_dotted_chain(ws: &[Word<'_>]) -> bool {
    ws.len() % 2 == 1
        && ws.iter().enumerate().all(|(k, w)| {
            if k % 2 == 0 {
                is_name(w)
            } else {
                w.text == "."
            }
        })
}

fn select_item<'a>(item: &[Word<'a>]) -> ItemOut<'a> {
    let n = item.len();
    let Some(last) = item.last() else {
        return ItemOut::Unnamed;
    };
    if last.text == "*" && !last.quoted {
        if n == 1 {
            return ItemOut::Star(None);
        }
        // 점 사슬 전체가 한정자일 때만(`a * b.*` 같은 식 제외).
        if n >= 3 && item[n - 2].text == "." && is_dotted_chain(&item[..n - 2]) {
            return ItemOut::Star(Some(item[n - 3].text));
        }
        return ItemOut::Unnamed;
    }
    if !is_name(last) {
        return ItemOut::Unnamed;
    }
    if n == 1 {
        return ItemOut::Name(last.text);
    }
    let prev = &item[n - 2];
    if prev.text == "." {
        // `[schema.]t.col` 그대로일 때만 컬럼 이름(식의 꼬리 `x || a.b`는 이름 없음).
        return if is_dotted_chain(item) {
            ItemOut::Name(last.text)
        } else {
            ItemOut::Unnamed
        };
    }
    if is_word(prev, "AS") {
        return ItemOut::Name(last.text);
    }
    // 암시 별칭 = 식 뒤의 이름(`MAX(x) qty` · `CASE … END flag` · `1 n`). 식의 끝 낱말(`END` · `NULL`)은 별칭이 아니다.
    if ["END", "NULL"].iter().any(|k| is_word(last, k)) {
        return ItemOut::Unnamed;
    }
    let operand_end = prev.quoted
        || prev.text == ")"
        || prev
            .text
            .as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
    if operand_end {
        ItemOut::Name(last.text)
    } else {
        ItemOut::Unnamed
    }
}

/// 별칭 하나가 내보내는 것을 `out`에 보탠다(`*` 펼치기) — 파생 = 그 컬럼 그대로 · 실테이블 = `stars`.
fn take_star(a: &Alias, out: &mut Derived) {
    if let Some(d) = &a.derived {
        for (k, c) in d.cols.iter().enumerate() {
            out.push_col(c, d.src.get(k).cloned().flatten());
        }
        for s in &d.stars {
            if !out.stars.contains(s) {
                out.stars.push(s.clone());
            }
        }
    } else if !a.local {
        let s = (a.schema.clone(), a.table.clone());
        if !out.stars.contains(&s) {
            out.stars.push(s);
        }
    }
}

/// ★ 쿼리(괄호 안쪽 낱말들)의 **출력 컬럼**(사용자 11-19) — 첫 최상위 `SELECT`의 목록을 최상위 `FROM`(또는 `INTO`·집합 연산·끝)까지
/// 콤마로 잘라 읽는다. `*`·`t.*` = 그 층 FROM의 실테이블([`Derived::stars`]) 또는 안쪽 파생 테이블의 컬럼을 그대로.
fn projection(ws: &[Word<'_>], depth: u8, ctes: &[Alias], src: Option<&str>) -> Derived {
    let mut out = Derived::default();
    if depth > DERIVED_DEPTH_MAX {
        return out;
    }
    // 통째로 괄호(`( (SELECT …) UNION … )`) = 첫 그룹 안으로.
    if ws.first().is_some_and(|w| w.text == "(") {
        return projection(group_inner(ws, 0).0, depth + 1, ctes, src);
    }
    let mut i = 0;
    let mut sel = None;
    while i < ws.len() {
        if ws[i].text == "(" {
            i = skip_parens(ws, i).max(i + 1);
            continue;
        }
        if is_word(&ws[i], "SELECT") {
            sel = Some(i);
            break;
        }
        i += 1;
    }
    let Some(sel) = sel else { return out };
    let mut j = sel + 1;
    while ws
        .get(j)
        .is_some_and(|w| ["DISTINCT", "ALL", "UNIQUE"].iter().any(|k| is_word(w, k)))
    {
        j += 1;
    }
    if ws.get(j).is_some_and(|w| is_word(w, "TOP")) {
        j += 1;
        j = if ws.get(j).is_some_and(|w| w.text == "(") {
            skip_parens(ws, j)
        } else {
            j + 1
        };
    }
    const LIST_END: &[&str] = &["FROM", "INTO", "UNION", "INTERSECT", "MINUS", "EXCEPT"];
    let mut level: Option<Vec<Alias>> = None;
    let mut start = j;
    loop {
        let at_end = j >= ws.len()
            || ws[j].text == ")"
            || ws[j].text == ";"
            || LIST_END.iter().any(|k| is_word(&ws[j], k));
        if at_end || ws[j].text == "," {
            match select_item(&ws[start.min(ws.len())..j.min(ws.len())]) {
                ItemOut::Name(n) => {
                    let item = &ws[start.min(ws.len())..j.min(ws.len())];
                    let lv = level
                        .get_or_insert_with(|| alias_table_impl(ws, true, depth + 1, ctes, src));
                    // 낱말 목록에는 문자열이 없다 → 앞 낱말과 이 항목 사이의 원문에 따옴표가 있으면 리터럴이 숨어 있다.
                    let literal_before = start > 0
                        && item.first().is_some_and(|f| {
                            src.and_then(|s| s.get(ws[start - 1].end..f.start))
                                .is_some_and(|g| g.contains('\''))
                        });
                    out.push_col(n, item_origin(item, lv, literal_before));
                }
                ItemOut::Unnamed => {}
                ItemOut::Star(q) => {
                    let lv = level
                        .get_or_insert_with(|| alias_table_impl(ws, true, depth + 1, ctes, src));
                    match q {
                        Some(q) => {
                            if let Some(a) = resolve_alias(lv, q) {
                                take_star(a, &mut out);
                            }
                        }
                        None => {
                            for a in lv.iter() {
                                take_star(a, &mut out);
                            }
                        }
                    }
                }
            }
            if at_end {
                break;
            }
            j += 1;
            start = j;
            continue;
        }
        j = if ws[j].text == "(" {
            skip_parens(ws, j).max(j + 1)
        } else {
            j + 1
        };
    }
    out
}

/// [`alias_table`] 본체 — `level_only` = 이 층만(괄호 그룹 안으로 걸어 들어가지 않는다 · [`alias_table_scoped`]) · `depth` = 파생 재귀 깊이 ·
/// `outer` = 바깥 층에서 보이는 CTE(가까운 층이 뒤).
fn alias_table_impl(
    ws: &[Word<'_>],
    level_only: bool,
    depth: u8,
    outer: &[Alias],
    src: Option<&str>,
) -> Vec<Alias> {
    let mut out: Vec<Alias> = Vec::new();
    // CTE.
    let mut i = 0;
    while i < ws.len() {
        if level_only && ws[i].text == "(" {
            i = skip_parens(ws, i).max(i + 1);
            continue;
        }
        if is_word(&ws[i], "WITH") || (ws[i].text == "," && out.iter().any(|a| a.local)) {
            let mut k = i + 1;
            if k < ws.len() && is_word(&ws[k], "RECURSIVE") {
                k += 1;
            }
            if let Some(nw) = ws.get(k).filter(|w| is_name(w)) {
                let mut m = k + 1;
                // `WITH x (c1, c2) AS (` = 컬럼 목록이 출력 이름.
                let mut listed: Vec<String> = Vec::new();
                if ws.get(m).is_some_and(|w| w.text == "(") {
                    let (inner, end) = group_inner(ws, m);
                    listed = inner
                        .iter()
                        .filter(|w| is_name(w))
                        .map(|w| w.text.to_string())
                        .collect();
                    m = end;
                }
                if ws.get(m).is_some_and(|w| is_word(w, "AS"))
                    && ws.get(m + 1).is_some_and(|w| w.text == "(")
                {
                    let derived = if listed.is_empty() {
                        projection(
                            group_inner(ws, m + 1).0,
                            depth + 1,
                            &visible_ctes(outer, &out),
                            src,
                        )
                    } else {
                        Derived {
                            cols: listed,
                            stars: Vec::new(),
                            src: Vec::new(),
                        }
                    };
                    out.push(Alias {
                        alias: nw.text.to_string(),
                        schema: None,
                        table: nw.text.to_string(),
                        local: true,
                        outer: 0,
                        derived: Some(derived),
                    });
                }
            }
        }
        i += 1;
    }
    // FROM 목록.
    let mut i = 0;
    while i < ws.len() {
        if level_only && ws[i].text == "(" {
            i = skip_parens(ws, i).max(i + 1);
            continue;
        }
        let w = &ws[i];
        // ★ 10-01 ⑩: `ALTER TABLE t`(그 뒤 컬럼) · `MERGE … USING s`(원천 별칭) · `CREATE INDEX i ON t(`(컬럼)도 별칭 표에.
        let first_is = |kw: &str| ws.first().is_some_and(|f| is_word(f, kw));
        let starts = is_word(w, "FROM")
            || is_word(w, "JOIN")
            || is_word(w, "UPDATE")
            || is_word(w, "INTO")
            || (is_word(w, "TABLE") && i > 0 && is_word(&ws[i - 1], "ALTER"))
            || (is_word(w, "USING") && first_is("MERGE"))
            || (is_word(w, "ON")
                && first_is("CREATE")
                && ws[..i].iter().any(|x| is_word(x, "INDEX")));
        if !starts {
            i += 1;
            continue;
        }
        let mut k = i + 1;
        loop {
            // 서브쿼리 `( … ) alias`.
            if ws.get(k).is_some_and(|w| w.text == "(") {
                let end = skip_parens(ws, k);
                let mut m = end;
                if ws.get(m).is_some_and(|w| is_word(w, "AS")) {
                    m += 1;
                }
                if let Some(a) = ws
                    .get(m)
                    .filter(|w| is_name(w) && !NOT_ALIAS.iter().any(|x| is_word(w, x)))
                {
                    out.push(Alias {
                        alias: a.text.to_string(),
                        schema: None,
                        table: String::new(),
                        local: true,
                        outer: 0,
                        derived: Some(projection(
                            group_inner(ws, k).0,
                            depth + 1,
                            &visible_ctes(outer, &out),
                            src,
                        )),
                    });
                    m += 1;
                }
                k = m;
            } else {
                let Some(first) = ws
                    .get(k)
                    .filter(|w| is_name(w) && !NOT_ALIAS.iter().any(|x| is_word(w, x)))
                else {
                    break;
                };
                // [db.][schema.]table — 점 사슬 전부(SQL Server 3부 `DB.스키마.테이블` · 10-01 ⑭): 마지막 = 테이블 ·
                //   앞 = 스키마 열쇠(`DB.스키마` = 메타의 복합 열쇠 버킷과 같은 글자).
                let mut segs: Vec<String> = vec![first.text.to_string()];
                let mut m = k + 1;
                while ws.get(m).is_some_and(|w| w.text == ".") && ws.get(m + 1).is_some_and(is_name)
                {
                    segs.push(ws[m + 1].text.to_string());
                    m += 2;
                }
                let table = segs.pop().unwrap_or_default();
                let schema = (!segs.is_empty()).then(|| segs.join("."));
                // ★ Oracle DB 링크 꼬리(`t@link` · `t@link.example.com` · 사용자 11-19): 별칭은 그 뒤에 온다 — 건너뛰지 않으면
                //   `@link`에서 멈춰 별칭을 못 읽었다(`FROM t@link A` → `A.` 미해석).
                if ws
                    .get(m)
                    .is_some_and(|w| !w.quoted && w.text.len() > 1 && w.text.starts_with('@'))
                {
                    m += 1;
                    while ws.get(m).is_some_and(|w| w.text == ".")
                        && ws.get(m + 1).is_some_and(is_name)
                    {
                        m += 2;
                    }
                }
                if ws.get(m).is_some_and(|w| is_word(w, "AS")) {
                    m += 1;
                }
                let alias = match ws.get(m) {
                    Some(a) if is_name(a) && !NOT_ALIAS.iter().any(|x| is_word(a, x)) => {
                        m += 1;
                        a.text.to_string()
                    }
                    _ => table.clone(),
                };
                // CTE를 가리키면 local · 출력 컬럼도 그 CTE 것을 물려받는다(이 층 → 가까운 바깥 층 순 · 스키마를 붙였으면 실테이블).
                let cte = if schema.is_none() {
                    out.iter()
                        .chain(outer.iter().rev())
                        .find(|c| is_cte(c) && c.alias.eq_ignore_ascii_case(&table))
                } else {
                    None
                };
                let local = cte.is_some();
                let derived = cte.and_then(|c| c.derived.clone());
                out.push(Alias {
                    alias,
                    schema,
                    table,
                    local,
                    outer: 0,
                    derived,
                });
                k = m;
            }
            if ws.get(k).is_some_and(|w| w.text == ",") {
                k += 1;
                continue;
            }
            break;
        }
        i = k.max(i + 1);
    }
    out
}

fn skip_parens(ws: &[Word<'_>], open: usize) -> usize {
    let mut d = 0i32;
    let mut p = open;
    while p < ws.len() {
        if ws[p].text == "(" {
            d += 1;
        } else if ws[p].text == ")" {
            d -= 1;
            if d == 0 {
                return p + 1;
            }
        }
        p += 1;
    }
    ws.len()
}

/// alias → (schema, table) 조회(대소문자 무시 · alias 없으면 테이블 이름 자체).
#[must_use]
pub fn resolve_alias<'a>(aliases: &'a [Alias], name: &str) -> Option<&'a Alias> {
    aliases
        .iter()
        .find(|a| a.alias.eq_ignore_ascii_case(name))
        .or_else(|| aliases.iter().find(|a| a.table.eq_ignore_ascii_case(name)))
}

/// 후보 일치 규칙(설정 `intel.match`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchMode {
    Prefix,
    Contains,
    Fuzzy,
}

impl MatchMode {
    #[must_use]
    pub fn parse(s: &str) -> MatchMode {
        match s {
            "prefix" => MatchMode::Prefix,
            "contains" => MatchMode::Contains,
            _ => MatchMode::Fuzzy,
        }
    }
}

/// 후보 점수(높을수록 앞) — 없으면 `None`. 빈 질의 = 전부 같은 점수.
#[must_use]
pub fn score(candidate: &str, query: &str, mode: MatchMode) -> Option<u32> {
    if query.is_empty() {
        return Some(100);
    }
    let c = candidate.to_lowercase();
    let q = query.to_lowercase();
    if c == q {
        return Some(1000);
    }
    if c.starts_with(&q) {
        return Some(900_u32.saturating_sub((c.len() - q.len()).min(100) as u32));
    }
    if mode == MatchMode::Prefix {
        return None;
    }
    // 한글 = 자모열(조합 중 글자도).
    if nsql_core::hangul::has_hangul(&q) {
        let qj = nsql_core::hangul::decompose(&q, true);
        return nsql_core::hangul::contains_jamo(&c, &qj, true).then_some(500);
    }
    // 단어 경계(`_` 뒤 · 숫자→글자 · camel 대문자 앞) 시작.
    let bounds = word_starts(candidate);
    //   `bounds`는 **원문**의 바이트 위치다 — 소문자 사본 `c`는 길이가 다를 수 있어(`İ` → `i̇`) `get`으로(경계가 아니면 불일치).
    if bounds
        .iter()
        .any(|&i| c.get(i..).is_some_and(|r| r.starts_with(&q)))
    {
        return Some(700);
    }
    if let Some(p) = c.find(&q) {
        return Some(500_u32.saturating_sub(p.min(100) as u32));
    }
    if mode == MatchMode::Contains {
        return None;
    }
    // 약어 퍼지: 질의 글자들이 단어 시작들에 순서대로 걸리면 높게, 아니면 부분열이면 낮게.
    let starts_text: String = bounds
        .iter()
        .filter_map(|&i| c.get(i..)?.chars().next())
        .collect();
    if is_subsequence(&q.replace('_', ""), &starts_text) {
        return Some(400);
    }
    // 부분열(약어 · `MI40` → `DMS_I002040`): 연속 일치가 많고(빈틈 적음) · 낱말 시작에 걸리는 글자가 많을수록 · 짧을수록 높게 — 100~399.
    fuzzy_quality(&q, &c, &bounds)
}

/// ★ 일치 위치(글자 인덱스 · 오름차순) — `score`와 같은 등급 순서로 판정해 팝업이 일치한 글자를 강조한다(사용자 09-24).
/// 빈 질의 = 없음 · 정확/접두/낱말 경계/포함 = 연속 구간 · 약어 = 낱말 시작 글자들 · 부분열 = 탐욕 매칭 위치.
#[must_use]
pub fn match_positions(candidate: &str, query: &str) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    let c: Vec<char> = candidate.to_lowercase().chars().collect();
    let q: Vec<char> = query.to_lowercase().chars().collect();
    let run = |start: usize| (start..start + q.len()).collect::<Vec<usize>>();
    let starts_with_at = |i: usize| i + q.len() <= c.len() && c[i..i + q.len()] == q[..];
    if starts_with_at(0) {
        return run(0);
    }
    let bounds: Vec<usize> = {
        // `word_starts`는 바이트 인덱스 → 글자 인덱스로.
        //   세는 글은 **원문** — 소문자 사본은 바이트 길이가 달라질 수 있어(`İ` → `i̇`) 원문의 바이트 위치로 자르면 글자 중간에서 패닉했다.
        word_starts(candidate)
            .iter()
            .map(|&b| candidate.get(..b).map_or(0, |p| p.chars().count()))
            .collect()
    };
    if let Some(&i) = bounds.iter().find(|&&i| starts_with_at(i)) {
        return run(i);
    }
    if let Some(i) = (0..c.len()).find(|&i| starts_with_at(i)) {
        return run(i);
    }
    // 약어: 낱말 시작 글자들이 질의(`_` 제외)를 순서대로 담는가.
    let qn: Vec<char> = q.iter().copied().filter(|ch| *ch != '_').collect();
    let mut acr = Vec::new();
    let mut k = 0;
    for &i in &bounds {
        if k < qn.len() && c.get(i) == Some(&qn[k]) {
            acr.push(i);
            k += 1;
        }
    }
    if k == qn.len() && !qn.is_empty() {
        return acr;
    }
    // 부분열(탐욕).
    let mut out = Vec::with_capacity(q.len());
    let mut pos = 0usize;
    for qc in q {
        match c[pos..].iter().position(|ch| *ch == qc) {
            Some(f) => {
                out.push(pos + f);
                pos += f + 1;
            }
            None => return Vec::new(),
        }
    }
    out
}

/// 부분열 품질 점수(09-24 정렬 기준 · docs/76 §11): 탐욕적으로 앞에서부터 맞추고 빈틈 수·낱말 시작 일치 수·길이 차로 보정한다.
fn fuzzy_quality(q: &str, c: &str, bounds: &[usize]) -> Option<u32> {
    let cs: Vec<(usize, char)> = c.char_indices().collect();
    let mut pos = 0usize;
    let mut matched: Vec<usize> = Vec::with_capacity(q.len());
    for qc in q.chars() {
        let found = cs[pos..].iter().position(|(_, ch)| *ch == qc)?;
        matched.push(pos + found);
        pos += found + 1;
    }
    let gaps = matched.windows(2).filter(|w| w[1] != w[0] + 1).count() as i32;
    let starts = matched
        .iter()
        .filter(|&&i| bounds.contains(&cs[i].0))
        .count() as i32;
    let excess = (c.len().saturating_sub(q.len())).min(100) as i32;
    let s = 200 + 20 * starts - 10 * gaps - excess / 5;
    Some(s.clamp(100, 399) as u32)
}

fn word_starts(s: &str) -> Vec<usize> {
    let mut out = vec![0usize];
    let cs: Vec<(usize, char)> = s.char_indices().collect();
    for k in 1..cs.len() {
        let (i, c) = cs[k];
        let (_, p) = cs[k - 1];
        if p == '_' || p == '$' || p == '#' || p == '.' {
            if c != '_' {
                out.push(i);
            }
        } else if (c.is_uppercase() && p.is_lowercase())
            || (c.is_ascii_digit() != p.is_ascii_digit()
                && c.is_alphanumeric()
                && p.is_alphanumeric())
        {
            out.push(i);
        }
    }
    out
}

fn is_subsequence(q: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    'outer: for qc in q.chars() {
        for hc in it.by_ref() {
            if hc == qc {
                continue 'outer;
            }
        }
        return false;
    }
    true
}

/// 후보 종류(아이콘·정렬 그룹).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CandKind {
    Column,
    Alias,
    Table,
    View,
    Schema,
    /// 데이터베이스(10-01 ⑩ · `USE |`).
    Database,
    Routine,
    Package,
    Sequence,
    Synonym,
    Keyword,
    Variable,
    Symbol,
    Word,
    /// 내장 함수·패키지 멤버([`crate::builtins`]) — 확정 때 `()`를 붙일 수 있다(`intel.insert_parens`).
    Function,
    /// 여러 글자를 한 번에 넣는 조각(`INSERT INTO t (` 뒤 전체 컬럼 목록 등) — `text`가 통째로 들어간다.
    Snippet,
    /// 자료형(내장 표 또는 사용자 정의 타입 · 사용자 10-09) — 확정 때 이름만.
    Type,
}

/// 후보 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cand {
    pub text: String,
    pub kind: CandKind,
    /// 오른쪽 설명(타입 · 스키마 · 종류).
    pub detail: String,
    /// 출처 순위(낮을수록 앞 · docs/29 §6-2: alias 컬럼 1 · 문장 테이블 2 · 스키마 객체 3 · 시스템 4 · 키워드 5 · 문서 6).
    pub source: u8,
    /// 호스트 태그(불투명 · 0 = 없음 — nexa-sql은 메타 객체 id·컬럼 순번을 넣어 상세 카드를 그린다 · 09-24).
    pub tag: u64,
    /// 오른쪽 표식(`PK`·`FK`·`UQ` — 팝업 단축키 자리 · 09-24).
    pub mark: String,
    /// ★ 둘러보기 순서(같은 출처 안 · 낮을수록 앞 · 09-24 정렬 기준): 컬럼 = 테이블 안 순번 · 객체 = 종류(테이블 0 · 뷰 1 · 구체화 뷰 2 ·
    /// 시노님 3 · 그 밖 4) · 키워드 = 표 순서 · 0 = 이름순.
    pub order: u32,
    /// 확정 때 앞에 붙일 한정자(JOIN 다중 테이블에서 접두 없이 고른 컬럼 = `A.` · 비어 있으면 없음 · 09-24).
    pub qualifier: String,
    /// ★ 레이어(낮을수록 위 · 사용자 09-24 "뷰는 테이블과 같은 레이어 · 함수·프로시저는 낮은 레이어"): **같은 일치 등급 안에서만**
    /// 적용된다 — 접두 일치 함수는 퍼지 일치 테이블보다 위, 같은 등급이면 테이블·뷰(0) → 테이블 함수(1) → 함수·패키지(2) → 프로시저(3).
    pub layer: u8,
}

/// 랭킹 — 일치 등급(점수/100) → **레이어** → 점수 → MRU → 출처 순위 → 둘러보기 순서 → 길이 → 이름. `max`로 자른다.
/// 레이어를 등급 안에 두는 까닭: `FN_`을 치면 접두 일치 함수가 퍼지 일치 테이블 수백 개 아래로 밀리지 않게(09-24).
#[must_use]
pub fn rank(
    cands: Vec<Cand>,
    query: &str,
    mode: MatchMode,
    mru: &[String],
    max: usize,
) -> Vec<Cand> {
    let mut scored: Vec<(u32, usize, Cand)> = cands
        .into_iter()
        .filter_map(|c| {
            let s = score(&c.text, query, mode)?;
            let m = mru
                .iter()
                .position(|x| x.eq_ignore_ascii_case(&c.text))
                .unwrap_or(usize::MAX);
            Some((s, m, c))
        })
        .collect();
    // ★ 빈 접두 = 둘러보기: 길이 기준을 빼고 **이름순**(사용자 09-24 "아무 조건 없이 테이블·뷰·테이블 순서?" — 길이순이라 12자 이름들이
    //   먼저 나와 무작위처럼 보였다). 접두가 있으면 짧은 것 = 더 가까운 일치라 길이 → 이름 그대로.
    let browse = query.is_empty();
    scored.sort_by(|a, b| {
        (b.0 / 100)
            .cmp(&(a.0 / 100))
            .then(a.2.layer.cmp(&b.2.layer))
            .then(b.0.cmp(&a.0))
            .then(a.1.cmp(&b.1))
            .then(a.2.source.cmp(&b.2.source))
            // ★ 둘러보기 순서(컬럼 순번 · 객체 종류 · 키워드 표 순서 · 09-24) → (접두 있을 때만) 길이 → 이름.
            .then(a.2.order.cmp(&b.2.order))
            .then(if browse {
                std::cmp::Ordering::Equal
            } else {
                a.2.text.len().cmp(&b.2.text.len())
            })
            .then(a.2.text.to_lowercase().cmp(&b.2.text.to_lowercase()))
    });
    // 같은 글(대소문자 무시)은 앞 것만(출처가 달라도 — 테이블 `EMP`가 있으면 문서 단어 `emp`는 숨긴다).
    let mut out: Vec<Cand> = Vec::new();
    for (_, _, c) in scored {
        // ★ 같은 이름의 컬럼이라도 alias가 다르면 둘 다(`A.ITEM_CD` · `B.ITEM_CD` · 사용자 09-24 "B.ITEM_CD가 안 보인다").
        if out.iter().any(|o| {
            o.text.eq_ignore_ascii_case(&c.text)
                && !(o.kind == CandKind::Column
                    && c.kind == CandKind::Column
                    && !o.qualifier.eq_ignore_ascii_case(&c.qualifier))
        }) {
            continue;
        }
        out.push(c);
        if out.len() >= max {
            break;
        }
    }
    out
}

/// 확정 글자의 대소문자(설정 `intel.insert_case`): default = 후보 그대로 · upper/lower · match = 접두가 대문자면 대문자.
#[must_use]
pub fn apply_case(text: &str, prefix: &str, mode: &str) -> String {
    match mode {
        "upper" => text.to_uppercase(),
        "lower" => text.to_lowercase(),
        "match" => {
            if prefix.chars().any(|c| c.is_alphabetic())
                && prefix
                    .chars()
                    .filter(|c| c.is_alphabetic())
                    .all(|c| c.is_uppercase())
            {
                text.to_uppercase()
            } else if prefix.chars().any(|c| c.is_alphabetic())
                && prefix
                    .chars()
                    .filter(|c| c.is_alphabetic())
                    .all(|c| c.is_lowercase())
            {
                text.to_lowercase()
            } else {
                text.to_string()
            }
        }
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★ 문법 절 감지(09-24 `SELECT avg` 자리의 `HAVING`): 마지막 절 · 서브쿼리 안 · 함수 괄호 안 = None · 여러 낱말 절.
    /// 프로그램 내장 명령 완성(10-16): `SET |` 옵션 · `SET CONNTYPE |`/`CONNTYPE |` 유형 · `SHOW |` 항목 · `VAR x |` 자료형 → 층 ·
    /// `UPDATE t SET |`는 SQL(None) · `DESC |`도 None(객체 후보는 호스트 몫).
    /// ★ 규칙(사용자 10-16): 파서가 받는 명령 낱말([`crate::command::COMMAND_WORDS`])은 전부 완성 표에 있어야 한다 — 약어(`CONN`·`SHO`)는
    /// 정식 낱말의 접두면 된다. 새 명령을 파서에만 넣으면 여기서 실패한다.
    #[test]
    fn client_commands_cover_parser_words() {
        for w in crate::command::COMMAND_WORDS {
            assert!(
                CLIENT_COMMANDS
                    .iter()
                    .any(|(t, _)| t == w || t.starts_with(w)),
                "명령 {w}가 완성 표(CLIENT_COMMANDS)에 없다 — 파서·완성 표를 함께 갱신"
            );
        }
        for (t, _) in CLIENT_COMMANDS {
            assert!(
                crate::command::is_command_start(t),
                "완성 표의 {t}는 파서가 명령으로 보지 않는다"
            );
        }
    }

    #[test]
    fn client_command_completion() {
        let names = |src: &str| -> Vec<&'static str> {
            let c = context_at(src, src.len(), None);
            client_next_in(src, &c)
                .map(|l| l.iter().map(|(t, _)| *t).collect())
                .unwrap_or_default()
        };
        assert!(names("SET ").contains(&"CONNTYPE"));
        assert!(names("set conn").contains(&"CONNTYPE"), "접두를 치는 중");
        assert_eq!(names("SET CONNTYPE "), vec!["NONE", "DEV", "TEST", "PROD"]);
        assert_eq!(names("CONNTYPE "), vec!["NONE", "DEV", "TEST", "PROD"]);
        assert_eq!(names("SET TIMING "), vec!["ON", "OFF"]);
        assert!(names("SHOW ").contains(&"CONN") && names("SHOW ").contains(&"ERRORS"));
        assert!(names("VAR x ").contains(&"NUMBER"));
        assert_eq!(names("VAR x NUMBER "), vec!["GLOBAL", "SHARE", "LOCAL"]);
        assert_eq!(names("WHENEVER SQLERROR "), vec!["EXIT", "CONTINUE"]);
        assert!(names("UPDATE t SET ").is_empty(), "UPDATE의 SET은 SQL");
        assert!(names("DESC ").is_empty(), "표에 없는 명령 = 호스트 폴백");
        assert!(names("SELECT 1 FROM ").is_empty());
        // 문장 시작 표에 nexa-sql 고유 명령이 있다.
        assert!(CLIENT_COMMANDS.iter().any(|(t, _)| *t == "CONNTYPE"));
        assert!(CLIENT_COMMANDS.iter().any(|(t, _)| *t == "SHOW"));
    }

    #[test]
    fn clause_detection_follows_paren_depth() {
        let lite = Some(Dialect::Sqlite);
        let c = context_at("SELECT a, avg", 13, lite);
        assert_eq!(
            (c.stmt_kind.as_deref(), c.clause.as_deref()),
            (Some("SELECT"), Some("SELECT"))
        );
        let src = "SELECT a FROM t GROUP BY a ";
        let c = context_at(src, src.len(), lite);
        assert_eq!(c.clause.as_deref(), Some("GROUP BY"));
        let src = "SELECT * FROM t LEFT OUTER JOIN u ";
        let c = context_at(src, src.len(), lite);
        assert_eq!(c.clause.as_deref(), Some("LEFT OUTER JOIN"));
        let src = "SELECT * FROM t WHERE x IN (SELECT y FROM u WHERE ";
        let c = context_at(src, src.len(), lite);
        assert_eq!(c.clause.as_deref(), Some("WHERE"), "서브쿼리 안의 절");
        let src = "SELECT nvl(a, ";
        let c = context_at(src, src.len(), Some(Dialect::Oracle));
        assert_eq!(c.clause, None, "함수 괄호 안");
        let src = "SELECT * FROM t WHERE x IN (SELECT y FROM u) AND ";
        let c = context_at(src, src.len(), lite);
        assert_eq!(
            c.clause.as_deref(),
            Some("WHERE"),
            "닫힌 서브쿼리 뒤 = 바깥 절"
        );
    }

    /// ★ T-200 CASE 식 상태(10-31 · 82 §10-4-3): 짝 안 맞는 CASE 안 = 자리(열림·WHEN 뒤·THEN 뒤·ELSE 뒤) · 닫힌 CASE 뒤 = None ·
    /// 중첩(안쪽이 닫혀도 바깥 유지) · 함수 괄호 안(절은 모르지만 CASE는 안다) · 바깥 절 유지 · MERGE `WHEN MATCHED` = 절 ·
    /// PL/SQL `END CASE` = 닫기 · `END IF` = 닫기 아님.
    #[test]
    fn case_expression_state_in_context() {
        use crate::grammar::CasePos;
        let lite = Some(Dialect::Sqlite);
        let at = |s: &str| context_at(s, s.len(), lite);
        assert_eq!(at("SELECT CASE ").case_pos, Some(CasePos::AfterOpen));
        assert_eq!(
            at("SELECT CASE a ").case_pos,
            Some(CasePos::AfterOpen),
            "단순형"
        );
        assert_eq!(
            at("SELECT CASE WHEN a = 1 ").case_pos,
            Some(CasePos::AfterWhen)
        );
        let c = at("SELECT CASE WHEN a = 1 THEN 'x' ");
        assert_eq!(c.case_pos, Some(CasePos::AfterThen));
        assert_eq!(c.clause.as_deref(), Some("SELECT"), "바깥 절 유지");
        assert_eq!(
            at("SELECT CASE WHEN a THEN 1 ELSE ").case_pos,
            Some(CasePos::AfterElse)
        );
        assert_eq!(
            at("SELECT CASE WHEN a THEN 1 END, ").case_pos,
            None,
            "닫힌 CASE 뒤"
        );
        assert_eq!(
            at("SELECT CASE WHEN a THEN 1 END x FROM t WHERE ").case_pos,
            None
        );
        assert_eq!(
            at("SELECT CASE WHEN a THEN CASE WHEN b THEN 1 END ").case_pos,
            Some(CasePos::AfterThen),
            "안쪽 CASE 닫힘 · 바깥 THEN 뒤"
        );
        assert_eq!(
            at("SELECT CASE WHEN a THEN CASE WHEN b ").case_pos,
            Some(CasePos::AfterWhen),
            "안쪽 CASE의 WHEN 뒤"
        );
        let c = at("SELECT SUM(CASE WHEN a ");
        assert_eq!(
            (c.clause.as_deref(), c.case_pos),
            (None, Some(CasePos::AfterWhen)),
            "함수 괄호 안"
        );
        assert_eq!(at("SELECT SUM(CASE WHEN a THEN 1 END) ").case_pos, None);
        let c = at("MERGE INTO t USING s ON (t.id = s.id) WHEN MATCHED ");
        assert_eq!(
            (c.clause.as_deref(), c.case_pos),
            (Some("WHEN MATCHED"), None)
        );
        assert_eq!(
            at("MERGE INTO t USING s ON (t.id = s.id) WHEN MATCHED THEN UPDATE SET x = CASE WHEN ")
                .case_pos,
            Some(CasePos::AfterWhen)
        );
        let ora = Some(Dialect::Oracle);
        let at = |s: &str| context_at(s, s.len(), ora);
        assert_eq!(
            at("BEGIN CASE a WHEN 1 THEN x := 1; END CASE; y := ").case_pos,
            None,
            "END CASE = 닫기"
        );
        assert_eq!(
            at("BEGIN CASE WHEN a THEN IF b THEN NULL; END IF; ").case_pos,
            Some(CasePos::AfterThen),
            "END IF는 CASE 닫기 아님"
        );
        let src = "INSERT INTO t (a, b) VALUES (";
        let c = context_at(src, src.len(), lite);
        assert_eq!(
            (c.stmt_kind.as_deref(), c.clause.as_deref()),
            (Some("INSERT"), None)
        );
    }

    /// 방언 키워드(09-24): 공통 + 방언 고유 · 중복 없음 · 모르면 공통만.
    #[test]
    fn dialect_keywords_extend_common_without_duplicates() {
        let ms: Vec<&str> = keywords_for(Some(Dialect::Mssql)).collect();
        assert!(ms.contains(&"TOP") && ms.contains(&"CROSS APPLY") && !ms.contains(&"ROWNUM"));
        let ora: Vec<&str> = keywords_for(Some(Dialect::Oracle)).collect();
        assert!(ora.contains(&"ROWNUM") && ora.contains(&"CONNECT BY") && !ora.contains(&"TOP"));
        assert_eq!(
            ora.iter().filter(|k| **k == "FETCH FIRST").count(),
            1,
            "공통 표에 있는 것은 한 번만"
        );
        let pg: Vec<&str> = keywords_for(Some(Dialect::Postgres)).collect();
        assert!(pg.contains(&"ILIKE") && pg.contains(&"ON CONFLICT"));
        let lite: Vec<&str> = keywords_for(Some(Dialect::Sqlite)).collect();
        assert!(lite.contains(&"PRAGMA"));
        assert_eq!(keywords_for(None).count(), KEYWORDS.len());
    }

    /// ★ T-325 2차(11-04 · 108 §9 #7): 공통 표에서 방언 전용어를 걷어 냈다 — Oracle에 `LIMIT`·`ELSEIF` 없음 · SQL Server에 `MINUS`·`LIMIT`
    /// 없음 · PG·MySQL·SQLite·DuckDB·ClickHouse에는 `LIMIT` 있음 · 공통에서 내린 `ELSIF`·`EXCEPTION`·`PACKAGE`는 Oracle(·PG)에서만 ·
    /// Db2·DuckDB·ClickHouse 표 신설 · 모든 방언에서 중복 0 · 공통 표 자체에도 중복 0.
    #[test]
    fn t325_common_keywords_are_dialect_neutral_and_tables_cover_all_dialects() {
        let kw = |d: Dialect| -> Vec<&'static str> { keywords_for(Some(d)).collect() };
        let ora = kw(Dialect::Oracle);
        assert!(!ora.contains(&"LIMIT") && !ora.contains(&"ELSEIF") && !ora.contains(&"TOP"));
        assert!(ora.contains(&"MINUS") && ora.contains(&"ELSIF") && ora.contains(&"PACKAGE"));
        let ms = kw(Dialect::Mssql);
        assert!(!ms.contains(&"MINUS") && !ms.contains(&"LIMIT") && !ms.contains(&"ELSIF"));
        assert!(ms.contains(&"OFFSET") && ms.contains(&"FETCH NEXT") && ms.contains(&"THROW"));
        for d in [
            Dialect::Postgres,
            Dialect::Mysql,
            Dialect::Sqlite,
            Dialect::Duckdb,
            Dialect::Clickhouse,
        ] {
            assert!(kw(d).contains(&"LIMIT"), "{d:?}에는 LIMIT");
        }
        assert!(!kw(Dialect::Db2).contains(&"LIMIT") && kw(Dialect::Db2).contains(&"WITH UR"));
        assert!(kw(Dialect::Duckdb).contains(&"QUALIFY"));
        assert!(kw(Dialect::Clickhouse).contains(&"PREWHERE"));
        assert_eq!(kw(Dialect::Odbc).len(), KEYWORDS.len(), "ODBC = 공통만");
        for d in [
            Dialect::Oracle,
            Dialect::Mssql,
            Dialect::Postgres,
            Dialect::Mysql,
            Dialect::Sqlite,
            Dialect::Db2,
            Dialect::Duckdb,
            Dialect::Clickhouse,
        ] {
            let v = kw(d);
            let mut u = v.clone();
            u.sort_unstable();
            u.dedup();
            assert_eq!(u.len(), v.len(), "{d:?} 중복 없음");
        }
        // 공통 표 = ANSI 예약/비예약 표에 있거나 널리 쓰는 낱말만(첫 낱말 기준 · 방언 전용 첫 낱말 금지).
        for k in KEYWORDS {
            let first = k.split(' ').next().unwrap_or(k);
            assert!(
                !matches!(
                    first,
                    "LIMIT"
                        | "MINUS"
                        | "ELSIF"
                        | "ELSEIF"
                        | "PACKAGE"
                        | "SYNONYM"
                        | "EXCEPTION"
                        | "DESCRIBE"
                        | "TOP"
                        | "PRAGMA"
                ),
                "공통 표에 방언 전용어 {k}"
            );
        }
    }

    /// ★ 빈 접두 = 이름순(길이 무시 · 사용자 09-24) · 접두가 있으면 같은 등급에서 짧은 것 먼저.
    #[test]
    fn browse_is_alphabetical_but_typed_prefers_shorter() {
        let tbl = |n: &str| Cand {
            text: n.into(),
            kind: CandKind::Table,
            detail: String::new(),
            source: 3,
            tag: 0,
            mark: String::new(),
            order: 0,
            qualifier: String::new(),
            layer: 0,
        };
        let cands = vec![
            tbl("VDMS_I002040"),
            tbl("APS_SCHE_IN_BOD"),
            tbl("GTT_PEG_CALC"),
        ];
        let r = rank(cands, "", MatchMode::Fuzzy, &[], 10);
        let names: Vec<&str> = r.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            names,
            vec!["APS_SCHE_IN_BOD", "GTT_PEG_CALC", "VDMS_I002040"]
        );
        let cands = vec![tbl("DMS_I002040_LONG"), tbl("DMS_I002040")];
        let r = rank(cands, "DMS", MatchMode::Fuzzy, &[], 10);
        assert_eq!(r[0].text, "DMS_I002040", "접두 = 짧은 것 먼저");
    }

    /// 정렬 기준(09-24): 접두 없음 = 출처 → 둘러보기 순서(순번·종류·표 순) → 이름 · 접두 있음 = 점수 → 최근 → 출처 → 순서.
    #[test]
    fn rank_browse_order_then_score_first_when_filtering() {
        let col = |name: &str, pos: u32| Cand {
            text: name.into(),
            kind: CandKind::Column,
            detail: String::new(),
            source: 1,
            tag: 0,
            mark: String::new(),
            order: pos,
            qualifier: String::new(),
            layer: 0,
        };
        let cands = vec![
            col("ZED", 1),
            col("ALPHA", 3),
            col("MID", 2),
            col("ITEM_CD", 4),
        ];
        let r = rank(cands.clone(), "", MatchMode::Fuzzy, &[], 10);
        let names: Vec<&str> = r.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            names,
            vec!["ZED", "MID", "ALPHA", "ITEM_CD"],
            "접두 없음 = 순번"
        );
        let r = rank(cands.clone(), "i", MatchMode::Fuzzy, &[], 10);
        let names: Vec<&str> = r.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(names[0], "ITEM_CD", "접두 일치가 포함(MID)보다 먼저");
        assert_eq!(names[1], "MID");
        let r = rank(cands, "d", MatchMode::Fuzzy, &["ALPHA".into()], 10);
        let names: Vec<&str> = r.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            names,
            vec!["ZED", "MID", "ITEM_CD"],
            "같은 등급(포함)은 순번 · 접두 없는 ALPHA는 제외"
        );
        // 같은 이름 컬럼 · alias 다름 = 둘 다 · 문서 낱말은 컬럼에 가려진다(09-24 `B.ITEM_CD`).
        let mut a = col("ITEM_CD", 3);
        a.qualifier = "A".into();
        let mut b = col("ITEM_CD", 1);
        b.qualifier = "B".into();
        b.order += 1000;
        let w = Cand {
            text: "item_cd".into(),
            kind: CandKind::Word,
            detail: String::new(),
            source: 6,
            tag: 0,
            mark: String::new(),
            order: 0,
            qualifier: String::new(),
            layer: 0,
        };
        let r = rank(vec![w, b, a], "item", MatchMode::Fuzzy, &[], 10);
        let q: Vec<String> = r
            .iter()
            .map(|c| format!("{}.{}", c.qualifier, c.text))
            .collect();
        assert_eq!(q, vec!["A.ITEM_CD", "B.ITEM_CD"], "{q:?}");
    }

    /// ★ 레이어는 일치 등급 안에서만(사용자 09-24): 빈 접두 = 레이어 0 전부 → 1 · 접두 일치 함수 > 퍼지 일치 테이블.
    #[test]
    fn rank_layer_applies_within_match_grade() {
        let mk = |n: &str, layer: u8| Cand {
            text: n.into(),
            kind: CandKind::Table,
            detail: String::new(),
            source: 3,
            tag: 0,
            mark: String::new(),
            order: 0,
            qualifier: String::new(),
            layer,
        };
        let r = rank(
            vec![mk("FN_A", 1), mk("V_B", 0), mk("T_A", 0)],
            "",
            MatchMode::Fuzzy,
            &[],
            10,
        );
        let names: Vec<&str> = r.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(names, vec!["T_A", "V_B", "FN_A"], "빈 접두 = 레이어 순");
        let r = rank(
            vec![mk("FN_GET", 1), mk("FINGER_T", 0), mk("FN_TAB", 0)],
            "FN_",
            MatchMode::Fuzzy,
            &[],
            10,
        );
        let names: Vec<&str> = r.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            names,
            vec!["FN_TAB", "FN_GET", "FINGER_T"],
            "같은 등급(접두)은 레이어 · 낮은 레이어라도 등급이 높으면 위"
        );
    }

    fn ctx(src: &str) -> Context {
        // `|` = 캐럿.
        let caret = src.find('|').expect("caret");
        let text = src.replacen('|', "", 1);
        context_at(&text, caret, Some(Dialect::Oracle))
    }

    fn ctx_flat(src: &str) -> Context {
        let caret = src.find('|').expect("caret");
        let text = src.replacen('|', "", 1);
        context_at_flat(&text, caret, Some(Dialect::Oracle))
    }

    /// 중첩 인라인 뷰(사용자 QA 11-19 문장의 익명화 축소판) — `@0`~`@3` 중 하나에 `AND A.|`를 넣는다.
    const NESTED: &str = "SELECT * FROM ( \
        SELECT A.SO_NO, A.SO_SEQ, C.INV_QTY, C.LOC_LIST, \
               CASE WHEN B.SALES_ORDER IS NULL THEN 'N' ELSE 'Y' END AS EXEC_YN \
        FROM ( SELECT A.SO_NO, A.SO_SEQ, 'Y' AS PROD_YN, MAX(A.REQ_QTY) AS ORDER_QTY \
               FROM T_ORD A WHERE 1=1 @1 GROUP BY A.SO_NO, A.SO_SEQ ) A \
        LEFT OUTER JOIN ( SELECT A.SALES_ORDER, A.SALES_SEQ FROM T_BOM A GROUP BY A.SALES_ORDER, A.SALES_SEQ ) B \
          ON 1=1 AND B.SALES_ORDER = A.SO_NO \
        LEFT OUTER JOIN ( SELECT A.SO_NO, A.SO_ITEM_NO, SUM(A.INV_QTY) AS INV_QTY, \
                 LISTAGG(DISTINCT A.LOC_CD, ',') WITHIN GROUP (ORDER BY A.LOC_CD) AS LOC_LIST \
               FROM T_INV A WHERE A.YMD = '20260101' @3 GROUP BY A.SO_NO, A.SO_ITEM_NO ) C \
          ON 1=1 AND C.SO_NO = A.SO_NO @2 \
        WHERE 1=1 ) A WHERE 1=1 @0";

    fn nested_at(mark: &str) -> Context {
        let mut s = NESTED.to_string();
        for m in ["@0", "@1", "@2", "@3"] {
            s = s.replace(m, if m == mark { "AND A.|" } else { "" });
        }
        ctx(&s)
    }

    fn cols_of<'a>(c: &'a Context, alias: &str) -> Vec<&'a str> {
        resolve_alias(&c.aliases, alias)
            .and_then(|a| a.derived.as_ref())
            .map(|d| d.cols.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// ★ 사용자 11-19: 파생 테이블 별칭 = 그 서브쿼리가 SELECT한 컬럼만 · 별칭은 캐럿이 든 괄호 블록 기준(같은 이름 = 안쪽이 이김 ·
    /// 형제 서브쿼리의 별칭은 안 보임).
    #[test]
    fn scoped_aliases_resolve_per_block_with_derived_columns() {
        // 가운데 블록(JOIN … ON): A = 첫 인라인 뷰 · B · C = 각 인라인 뷰의 출력 컬럼.
        let c = nested_at("@2");
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "A".into()
            }
        );
        assert_eq!(
            cols_of(&c, "A"),
            vec!["SO_NO", "SO_SEQ", "PROD_YN", "ORDER_QTY"]
        );
        assert_eq!(cols_of(&c, "B"), vec!["SALES_ORDER", "SALES_SEQ"]);
        assert_eq!(
            cols_of(&c, "C"),
            vec!["SO_NO", "SO_ITEM_NO", "INV_QTY", "LOC_LIST"],
            "집계·LISTAGG … WITHIN GROUP(…) AS 별칭까지"
        );
        // 맨 바깥: A = 바깥 인라인 뷰(LOC_LIST는 여기에만) · B·C는 안 보인다.
        let c = nested_at("@0");
        assert_eq!(
            cols_of(&c, "A"),
            vec!["SO_NO", "SO_SEQ", "INV_QTY", "LOC_LIST", "EXEC_YN"]
        );
        assert!(resolve_alias(&c.aliases, "B").is_none(), "{:?}", c.aliases);
        assert!(resolve_alias(&c.aliases, "C").is_none(), "{:?}", c.aliases);
        // 안쪽 블록: A = 그 블록의 실테이블.
        for (mark, table) in [("@1", "T_ORD"), ("@3", "T_INV")] {
            let c = nested_at(mark);
            let a = resolve_alias(&c.aliases, "A").expect("A");
            assert_eq!(
                (a.table.as_str(), a.local, a.derived.is_none()),
                (table, false, true),
                "{mark}"
            );
        }
    }

    /// `*`·`t.*` = 실테이블은 `stars`(호스트가 메타에서 편다) · 안쪽 파생 테이블은 그 컬럼 그대로 · CTE 컬럼 목록·암시 별칭.
    #[test]
    fn derived_star_cte_and_implicit_alias() {
        let c = ctx("SELECT s.| FROM (SELECT e.*, d.dname AS dn, e.sal * 2, 'x' || d.loc FROM emp e JOIN hr.dept d ON 1=1) s");
        let s = resolve_alias(&c.aliases, "s")
            .and_then(|a| a.derived.clone())
            .expect("derived");
        assert_eq!(s.cols, vec!["dn"], "이름 없는 식은 빠진다");
        assert_eq!(s.stars, vec![(None, "emp".to_string())]);
        // `*` = 그 층 전부(실테이블 + 안쪽 파생의 컬럼).
        let c =
            ctx("SELECT o.| FROM (SELECT * FROM (SELECT a.id, a.nm label FROM t1 a) i, hr.t2 b) o");
        let o = resolve_alias(&c.aliases, "o")
            .and_then(|a| a.derived.clone())
            .expect("derived");
        assert_eq!(o.cols, vec!["id", "label"]);
        assert_eq!(o.stars, vec![(Some("hr".to_string()), "t2".to_string())]);
        // CTE: 컬럼 목록이 있으면 그것 · 없으면 SELECT 목록 · `FROM cte x`도 물려받는다.
        let c = ctx("WITH t (a, b) AS (SELECT 1, 2 FROM dual), u AS (SELECT DISTINCT x.id, MAX(x.v) mx, CASE WHEN 1=1 THEN 1 END FROM tab x) SELECT | FROM t, u uu");
        assert_eq!(cols_of(&c, "t"), vec!["a", "b"]);
        assert_eq!(cols_of(&c, "uu"), vec!["id", "mx"]);
        // 안 닫힌 서브쿼리(입력 중)도 패닉 없이.
        let c = ctx("SELECT * FROM (SELECT a.x, a.| FROM t a");
        assert_eq!(
            resolve_alias(&c.aliases, "a").map(|a| a.table.as_str()),
            Some("t")
        );
    }

    /// 이진 파일을 손실 변환한 본문에서 캐럿이 어디에 있어도 문맥 분석이 패닉하지 않는다(사용자 09-23).
    #[test]
    fn binary_like_input_never_panics() {
        let mut bytes: Vec<u8> = Vec::new();
        let mut x: u32 = 0x9e37_79b9;
        for _ in 0..8_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            bytes.push((x & 0xff) as u8);
        }
        let s = String::from_utf8_lossy(&bytes).into_owned();
        let mut caret = 0;
        while caret <= s.len() {
            if s.is_char_boundary(caret) {
                for d in [None, Some(Dialect::Oracle), Some(Dialect::Mssql)] {
                    let _ = context_at(&s, caret, d);
                }
            }
            caret += 37;
        }
        let _ = context_at(&s, s.len(), Some(Dialect::Postgres));
    }

    /// ★ FROM 자리의 두 단계 사슬(사용자 09-24): `FROM 스키마.X.|` = Member + `from_chain`(호스트가 X = 패키지면 멤버 · 테이블이면
    /// 팝업 없음) · `FROM 스키마.|` = 그 스키마 객체 · SELECT 절의 `스키마.테이블.|` = 종전대로 Member(사슬 아님).
    #[test]
    fn from_schema_table_dot_has_no_completion() {
        let c = ctx("SELECT * FROM ORDDATA.ORDDCM_DOCS_USR.|");
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "ORDDATA.ORDDCM_DOCS_USR".into()
            }
        );
        assert!(c.from_chain);
        let c = ctx("SELECT * FROM emp e JOIN sch.dept.|");
        assert!(c.from_chain);
        let c = ctx("SELECT * FROM emp, sch.dept.|");
        assert!(c.from_chain);
        let c = ctx("SELECT * FROM ORDDATA.|");
        assert!(c.from_chain, "한 단계라도 FROM 자리의 멤버");
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "ORDDATA".into()
            }
        );
        let c = ctx("SELECT sch.emp.| FROM sch.emp");
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "sch.emp".into()
            }
        );
        let c = ctx("SELECT * FROM sch.emp WHERE sch.emp.|");
        assert!(!c.from_chain);
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "sch.emp".into()
            }
        );
    }

    /// ★ `*`/`A.*` 자리(사용자 09-24 "모든 컬럼"): 별칭·치환 구간 · `COUNT(*`는 아님 · `*` 뒤에 글자가 오면 아님.
    #[test]
    fn star_context_and_replace_span() {
        // 이름 없는 `.`(비식별 글자 `ㅁ` 뒤) = 없음(사용자 09-24 · 종전엔 식 문맥으로 흘러 별칭 컬럼 전체가 떴다).
        let src = "SELECT A.*\n, ㅁ. FROM emp A";
        let c = context_at(
            src,
            src.find("ㅁ.").unwrap() + "ㅁ.".len(),
            Some(Dialect::Oracle),
        );
        assert_eq!(c.kind, CtxKind::None);
        let src = "SELECT A.* FROM emp A";
        let c = context_at(src, 10, Some(Dialect::Oracle));
        assert_eq!(c.kind, CtxKind::Expr);
        assert_eq!(
            c.star.as_ref().and_then(|s| s.qualifier.as_deref()),
            Some("A")
        );
        assert_eq!(&src[c.replace.start..c.replace.end], "A.*");
        let src = "SELECT * FROM emp";
        let c = context_at(src, 8, Some(Dialect::Oracle));
        assert_eq!(c.star, Some(Star { qualifier: None }));
        assert_eq!(&src[c.replace.start..c.replace.end], "*");
        let src = "SELECT COUNT(* FROM emp";
        let c = context_at(src, 14, Some(Dialect::Oracle));
        assert!(c.star.is_none(), "COUNT(*는 아님");
        let src = "SELECT * FROM emp";
        let c = context_at(src, 7, Some(Dialect::Oracle));
        assert!(c.star.is_none(), "별표 앞");
    }

    #[test]
    fn member_relation_expr_start_and_none() {
        let c = ctx("SELECT a.| FROM sch.emp a, dept d WHERE 1=1");
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "a".into()
            }
        );
        assert_eq!(c.prefix, "");
        let a = resolve_alias(&c.aliases, "a").expect("alias a");
        assert_eq!(
            (a.schema.as_deref(), a.table.as_str()),
            (Some("sch"), "emp")
        );
        assert!(resolve_alias(&c.aliases, "d").is_some());
        assert!(
            resolve_alias(&c.aliases, "DEPT").is_some(),
            "테이블 이름으로도"
        );

        let c = ctx("SELECT a.na| FROM emp a");
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "a".into()
            }
        );
        assert_eq!(c.prefix, "na");
        assert_eq!(c.replace.len(), 2);

        let c = ctx("SELECT * FROM em|");
        assert_eq!(c.kind, CtxKind::Relation);
        assert_eq!(c.prefix, "em");
        let c = ctx("SELECT * FROM emp e, de|");
        assert_eq!(c.kind, CtxKind::Relation);
        let c = ctx("SELECT * FROM emp e JOIN |");
        assert_eq!(c.kind, CtxKind::Relation);
        let c = ctx("UPDATE |");
        assert_eq!(c.kind, CtxKind::Relation);
        let c = ctx("INSERT INTO |");
        assert_eq!(c.kind, CtxKind::Relation);

        let c = ctx("SELECT id, na| FROM emp");
        assert_eq!(c.kind, CtxKind::Expr);
        let c = ctx("SELECT * FROM emp WHERE de| = 1");
        assert_eq!(c.kind, CtxKind::Expr);

        let c = ctx("|");
        assert_eq!(c.kind, CtxKind::Start);
        let c = ctx("SELECT 1 FROM dual;\nSEL|");
        assert_eq!(c.kind, CtxKind::Start);
        assert_eq!(c.prefix, "SEL");

        let c = ctx("SELECT 'a.|' FROM dual");
        assert_eq!(c.kind, CtxKind::None);
        let c = ctx("SELECT 1 -- from x.|\nFROM dual");
        assert_eq!(c.kind, CtxKind::None);

        let c = ctx("SELECT sch.tab.| FROM dual");
        assert_eq!(
            c.kind,
            CtxKind::Member {
                qualifier: "sch.tab".into()
            }
        );
        let c = ctx("SELECT :v| FROM dual");
        assert_eq!(c.prefix, ":v");
    }

    /// 안 닫힌 괄호의 주인(T-178): 함수 · 패키지 멤버 사슬 · `INSERT INTO t (` · 키워드는 주인이 아님 · 닫힌 괄호는 건너뜀.
    #[test]
    fn paren_owner_for_signature_help_and_column_list() {
        let c = ctx("SELECT NVL(a, |) FROM dual");
        assert_eq!(c.paren_owner.as_deref(), Some("NVL"));
        assert!(!c.paren_into);
        let c = ctx("BEGIN DBMS_OUTPUT.PUT_LINE(|");
        assert_eq!(c.paren_owner.as_deref(), Some("DBMS_OUTPUT.PUT_LINE"));
        let c = ctx("INSERT INTO sch.emp (|");
        assert_eq!(c.paren_owner.as_deref(), Some("sch.emp"));
        assert!(c.paren_into);
        assert_eq!(c.kind, CtxKind::Expr);
        let c = ctx("SELECT * FROM emp WHERE id IN (|");
        assert_eq!(c.paren_owner, None, "IN은 주인이 아님");
        let c = ctx("SELECT NVL(a, 1) + |");
        assert_eq!(c.paren_owner, None, "닫힌 괄호");
        let c = ctx("SELECT NVL(SUBSTR(x, 1), |");
        assert_eq!(
            c.paren_owner.as_deref(),
            Some("NVL"),
            "안쪽이 닫혔으면 바깥"
        );
        let c = ctx("INSERT INTO emp VALUES (|");
        assert_eq!(c.paren_owner, None);
    }

    /// ★ 10-21(134차 win): 서브쿼리 안 `FROM t T1 JOIN u T2`의 별칭이 바깥 문맥에도 보인다(종전 = `( … ) S`를 통째로 건너뜀 → Ctrl 링크·
    /// 완성이 `T1.컬럼`을 못 풀어 컬럼 설명 라벨 0개) · 바깥 `S`는 그대로 local · 같은 이름은 바깥이 이김 · 함수 괄호는 영향 없음.
    /// ★ 11-19: 이 "문장 전체" 표는 Ctrl 링크용 [`context_at_flat`]만 — 완성([`context_at`])은 캐럿 범위(아래 `scoped_*` 시험).
    #[test]
    fn aliases_inside_subquery_are_visible() {
        let src = "SELECT S.PROJECT_CD, MAX(S.INV_QTY) FROM ( SELECT T1.PROJECT_CD, T2.INV_QTY FROM DME_T100010 T1 JOIN DMS_T100030 T2 ON T1.PROJECT_CD = T2.PROJECT_CD WHERE T2.YYMMDD = (SELECT MAX(X.YYMMDD) FROM DMS_T100030 X) ) S WHERE |";
        let c = ctx_flat(src);
        let names: Vec<(&str, &str, bool)> = c
            .aliases
            .iter()
            .map(|a| (a.alias.as_str(), a.table.as_str(), a.local))
            .collect();
        assert!(names.contains(&("S", "", true)), "{names:?}");
        assert!(names.contains(&("T1", "DME_T100010", false)), "{names:?}");
        assert!(names.contains(&("T2", "DMS_T100030", false)), "{names:?}");
        assert!(
            names.contains(&("X", "DMS_T100030", false)),
            "두 겹 안쪽도 {names:?}"
        );
        assert_eq!(names[0].0, "S", "바깥 먼저");
        // 같은 이름 = 바깥이 이긴다.
        let src2 = "SELECT * FROM emp T1, (SELECT 1 FROM dept T1) S WHERE |";
        let c2 = ctx_flat(src2);
        let t1: Vec<&str> = c2
            .aliases
            .iter()
            .filter(|a| a.alias == "T1")
            .map(|a| a.table.as_str())
            .collect();
        assert_eq!(t1, vec!["emp"]);
    }

    #[test]
    fn statement_tables_lists_real_tables_only() {
        let t = statement_tables(
            "WITH c AS (SELECT * FROM hr.emp e) SELECT * FROM c JOIN dept d ON d.id = c.id WHERE EXISTS (SELECT 1 FROM Dept x)",
        );
        assert!(
            t.contains(&(Some("hr".to_string()), "emp".to_string())),
            "{t:?}"
        );
        assert!(t
            .iter()
            .any(|(s, n)| s.is_none() && n.eq_ignore_ascii_case("dept")));
        assert!(
            !t.iter().any(|(_, n)| n == "c"),
            "CTE 이름은 실테이블이 아니다: {t:?}"
        );
        assert_eq!(
            t.iter()
                .filter(|(_, n)| n.eq_ignore_ascii_case("dept"))
                .count(),
            1
        );
        assert!(statement_tables("SELECT 1").is_empty());
    }

    #[test]
    fn aliases_with_cte_subquery_and_joins() {
        let src = "WITH t AS (SELECT 1 x FROM dual) SELECT * FROM t, (SELECT 2 y FROM dual) s LEFT JOIN sch.emp AS e ON e.id = s.y WHERE |";
        let c = ctx(src);
        let names: Vec<(&str, &str, bool)> = c
            .aliases
            .iter()
            .map(|a| (a.alias.as_str(), a.table.as_str(), a.local))
            .collect();
        assert!(names.contains(&("t", "t", true)), "{names:?}");
        assert!(names.contains(&("s", "", true)), "{names:?}");
        assert!(names.contains(&("e", "emp", false)), "{names:?}");
        assert!(!names.iter().any(|(a, _, _)| *a == "ON" || *a == "WHERE"));
    }

    #[test]
    fn scoring_and_ranking() {
        assert_eq!(score("emp", "emp", MatchMode::Fuzzy), Some(1000));
        // 약어 퍼지(사용자 09-23 "DMS_I002040이라면 MI40으로도"): 부분열이면 낮은 점수로라도 걸린다 · 포함/접두는 아니다.
        assert!(score("DMS_I002040", "MI40", MatchMode::Fuzzy).is_some());
        assert_eq!(score("DMS_I002040", "MI40", MatchMode::Contains), None);
        assert!(
            score("DMS_I002040", "DMS_", MatchMode::Fuzzy)
                > score("DMS_I002040", "MI40", MatchMode::Fuzzy)
        );
        // 연속 일치가 많을수록 높다(빈틈 적음) · 낱말 시작 일치 가산.
        assert!(
            score("ITEM_CD", "itcd", MatchMode::Fuzzy)
                > score("INTERIM_TYPE_CODE_X", "itcd", MatchMode::Fuzzy)
        );
        assert!(
            score("SALES_CUSTOMER", "sc", MatchMode::Fuzzy).expect("sc") >= 400,
            "약어 = 낱말 시작 둘"
        );
        // 일치 위치(팝업 강조 · 09-24): 접두 · 포함 · 약어 · 부분열 · 없음.
        assert_eq!(match_positions("ITEM_CD", "item"), vec![0, 1, 2, 3]);
        assert_eq!(match_positions("DF_ITEM_CD", "item"), vec![3, 4, 5, 6]);
        assert_eq!(match_positions("SALES_CUSTOMER", "sc"), vec![0, 6]);
        assert_eq!(match_positions("DMS_I002040", "mi40"), vec![1, 4, 9, 10]);
        assert!(match_positions("ABC", "z").is_empty() && match_positions("ABC", "").is_empty());
        assert!(
            score("employee", "emp", MatchMode::Prefix).unwrap()
                > score("sales_emp", "emp", MatchMode::Fuzzy).unwrap()
        );
        assert_eq!(score("sales_emp", "emp", MatchMode::Prefix), None);
        assert_eq!(
            score("sales_emp", "emp", MatchMode::Contains),
            Some(700),
            "단어 경계"
        );
        assert_eq!(score("resample", "amp", MatchMode::Contains), Some(497));
        assert_eq!(
            score("sales_customer", "sc", MatchMode::Fuzzy),
            Some(400),
            "약어"
        );
        assert_eq!(score("sales_customer", "sc", MatchMode::Contains), None);
        assert_eq!(
            score("sales_customer", "s_c", MatchMode::Contains),
            Some(496),
            "부분 문자열"
        );
        assert!(
            score("MyTableName", "mtn", MatchMode::Fuzzy).is_some(),
            "camel 약어"
        );
        assert_eq!(score("abc", "zz", MatchMode::Fuzzy), None);
        assert_eq!(score("고객_테이블", "ㄱ", MatchMode::Contains), Some(500));
        let cands = vec![
            Cand {
                text: "emp_no".into(),
                kind: CandKind::Column,
                detail: "".into(),
                source: 1,
                tag: 0,
                mark: String::new(),
                order: 0,
                qualifier: String::new(),
                layer: 0,
            },
            Cand {
                text: "EMP".into(),
                kind: CandKind::Table,
                detail: "".into(),
                source: 3,
                tag: 0,
                mark: String::new(),
                order: 0,
                qualifier: String::new(),
                layer: 0,
            },
            Cand {
                text: "employees".into(),
                kind: CandKind::Table,
                detail: "".into(),
                source: 3,
                tag: 0,
                mark: String::new(),
                order: 0,
                qualifier: String::new(),
                layer: 0,
            },
            Cand {
                text: "temp".into(),
                kind: CandKind::Word,
                detail: "".into(),
                source: 6,
                tag: 0,
                mark: String::new(),
                order: 0,
                qualifier: String::new(),
                layer: 0,
            },
            Cand {
                text: "emp".into(),
                kind: CandKind::Word,
                detail: "".into(),
                source: 6,
                tag: 0,
                mark: String::new(),
                order: 0,
                qualifier: String::new(),
                layer: 0,
            },
        ];
        let r = rank(cands, "emp", MatchMode::Fuzzy, &["employees".into()], 10);
        let texts: Vec<&str> = r.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts[0], "EMP", "정확 일치 · 같은 글의 Word는 제거");
        assert_eq!(texts[1], "emp_no");
        assert_eq!(texts[2], "employees");
        assert_eq!(texts[3], "temp");
        assert_eq!(apply_case("employees", "EMP", "match"), "EMPLOYEES");
        assert_eq!(apply_case("employees", "Emp", "match"), "employees");
        assert_eq!(apply_case("employees", "x", "upper"), "EMPLOYEES");
    }

    /// ★ 10-01 ⑩: 종류 자리 — USE(DB/스키마) · CURRENT_SCHEMA · search_path · EXEC/CALL · DROP 종류(IF EXISTS·MATERIALIZED) ·
    /// `JOIN … ON |`은 컬럼 자리(Expr) · `MERGE … USING |`은 관계 · ALTER TABLE/MERGE USING/CREATE INDEX ON 별칭 · OUTPUT 가짜 별칭.
    /// ★ 자료형 자리(사용자 10-09): CAST/CONVERT/`::` · T-SQL DECLARE·파라미터 · PL 선언부 · 루틴 파라미터 · RETURN(S) · 열 정의 ·
    /// ALTER TABLE · VAR · 반례(식 자리 · BEGIN 뒤 · 제약 절 · `SELECT a AS` · EXEC 인자).
    #[test]
    fn type_contexts() {
        let k = |src: &str, d: Dialect| context_at(src, src.len(), Some(d)).kind;
        let t = CtxKind::Want(Want::DataType);
        let o = Dialect::Oracle;
        // ① CAST · CONVERT
        assert_eq!(k("SELECT CAST(a AS ", o), t);
        assert_eq!(k("SELECT CAST(a AS NU", o), t, "접두 입력 중");
        assert_eq!(k("SELECT CONVERT(", Dialect::Mssql), t);
        assert_eq!(k("SELECT TRY_CAST(a AS ", Dialect::Mssql), t);
        assert_ne!(k("SELECT a AS ", o), t, "별칭 자리");
        assert_ne!(k("SELECT CAST(a AS NUMBER) AS ", o), t);
        // ② PG `::`
        assert_eq!(k("SELECT a::", Dialect::Postgres), t);
        // ③ VAR
        assert_eq!(k("VAR x ", o), t);
        assert_eq!(k("VARIABLE rc ", o), t);
        // ④ T-SQL
        assert_eq!(k("DECLARE @x ", Dialect::Mssql), t);
        assert_eq!(k("DECLARE @x AS ", Dialect::Mssql), t);
        assert_eq!(k("DECLARE @x int, @y ", Dialect::Mssql), t);
        assert_eq!(k("CREATE PROC dbo.p @a ", Dialect::Mssql), t);
        assert_eq!(k("CREATE PROCEDURE p (@a int, @b ", Dialect::Mssql), t);
        assert_eq!(k("DECLARE @t TABLE (id ", Dialect::Mssql), t);
        assert_ne!(k("SELECT @x ", Dialect::Mssql), t);
        assert_ne!(k("SET @x = @y ", Dialect::Mssql), t);
        assert_ne!(k("EXEC dbo.p @a ", Dialect::Mssql), t, "EXEC 인자 값 자리");
        // ⑤ RETURN(S)
        assert_eq!(k("CREATE FUNCTION f(p IN NUMBER) RETURN ", o), t);
        assert_eq!(k("CREATE FUNCTION f() RETURNS ", Dialect::Postgres), t);
        assert_eq!(
            k("CREATE FUNCTION f() RETURNS SETOF ", Dialect::Postgres),
            t
        );
        assert_ne!(
            k("CREATE FUNCTION f RETURN NUMBER IS BEGIN RETURN ", o),
            t,
            "본문 RETURN = 식"
        );
        // ⑥ 루틴 파라미터
        assert_eq!(k("CREATE OR REPLACE FUNCTION f(p ", o), t);
        assert_eq!(k("CREATE FUNCTION f(p IN ", o), t);
        assert_eq!(k("CREATE FUNCTION f(p IN OUT ", o), t);
        assert_eq!(k("CREATE PROCEDURE p(a NUMBER, b ", o), t);
        assert_eq!(k("CREATE FUNCTION f(IN a ", Dialect::Postgres), t);
        assert_eq!(k("CREATE PACKAGE pk IS\n  FUNCTION f(a ", o), t);
        assert_ne!(k("CREATE FUNCTION f(p IN NUMBER DEFAULT ", o), t);
        // ⑦ 열 정의
        assert_eq!(k("CREATE TABLE t (id ", o), t);
        assert_eq!(k("CREATE TABLE s.t (id NUMBER, name ", o), t);
        assert_eq!(k("CREATE GLOBAL TEMPORARY TABLE t (id ", o), t);
        assert_eq!(k("CREATE TYPE ty AS OBJECT (id ", o), t);
        assert_eq!(k("CREATE TYPE ty AS (id ", Dialect::Postgres), t);
        assert_eq!(k("DECLARE\n  TYPE r IS RECORD (id ", o), t);
        assert_ne!(
            k(
                "CREATE TABLE t (id NUMBER, CONSTRAINT pk PRIMARY KEY (id ",
                o
            ),
            t,
            "제약 열 목록"
        );
        assert_ne!(k("CREATE TABLE t (id NUMBER, CONSTRAINT ", o), t);
        assert_ne!(
            k("CREATE TABLE t (id NUMBER ", o),
            t,
            "타입 뒤 = 제약/기본값"
        );
        // ⑧ ALTER TABLE
        assert_eq!(k("ALTER TABLE t ADD c ", o), t);
        assert_eq!(k("ALTER TABLE t ADD COLUMN c ", Dialect::Postgres), t);
        assert_eq!(k("ALTER TABLE t ADD (c ", o), t);
        assert_eq!(k("ALTER TABLE t MODIFY (c ", o), t);
        assert_eq!(k("ALTER TABLE t ALTER COLUMN c ", Dialect::Mssql), t);
        assert_eq!(
            k("ALTER TABLE t ALTER COLUMN c TYPE ", Dialect::Postgres),
            t
        );
        assert_eq!(k("ALTER TABLE t CHANGE COLUMN a b ", Dialect::Mysql), t);
        assert_ne!(k("ALTER TABLE t ADD CONSTRAINT ", o), t);
        assert_ne!(k("ALTER TABLE t ADD c NUMBER ", o), t);
        // ⑨ DOMAIN · 별칭 타입 · TABLE OF · SUBTYPE
        assert_eq!(k("CREATE DOMAIN d AS ", Dialect::Postgres), t);
        assert_eq!(k("CREATE TYPE phone FROM ", Dialect::Mssql), t);
        assert_eq!(k("DECLARE\n  TYPE tt IS TABLE OF ", o), t);
        assert_eq!(k("DECLARE\n  SUBTYPE st IS ", o), t);
        // ⑩ PL 선언 구역
        assert_eq!(k("DECLARE\n  v_x ", o), t);
        assert_eq!(k("DECLARE\n  v_x CONSTANT ", o), t);
        assert_eq!(k("DECLARE\n  v_x NUMBER;\n  v_y ", o), t);
        assert_eq!(k("CREATE OR REPLACE PROCEDURE p IS\n  v_x ", o), t);
        assert_eq!(
            k("CREATE OR REPLACE FUNCTION f RETURN NUMBER AS\n  v_x ", o),
            t
        );
        assert_eq!(k("CREATE PACKAGE pk IS\n  g_x ", o), t);
        assert_eq!(
            k(
                "CREATE PACKAGE BODY pk IS\n  FUNCTION f RETURN NUMBER IS\n    l_x ",
                o
            ),
            t
        );
        assert_ne!(
            k("DECLARE\n  v_x NUMBER;\nBEGIN\n  v_x ", o),
            t,
            "본문 = 식"
        );
        assert_ne!(k("DECLARE\n  v_x NUMBER := ", o), t);
        assert_ne!(k("CREATE VIEW v AS ", o), t);
        assert_ne!(k("DECLARE\n  CURSOR c IS ", o), t);
        // 식·관계 자리는 그대로.
        assert_eq!(k("SELECT * FROM t WHERE a = ", o), CtxKind::Expr);
        assert_eq!(k("SELECT * FROM ", o), CtxKind::Relation);
    }

    /// ★ 자동 별칭 허용 자리(사용자 10-09): FROM/JOIN/목록 콤마 · MERGE INTO/USING · UPDATE/DELETE(SQL Server 제외) = 허용 ·
    /// ALTER/CREATE/DROP/TRUNCATE TABLE · CREATE INDEX ON · INSERT INTO · DESC · GRANT ON = 불허.
    /// ★ `COLLATE |` = 정렬 이름 자리(사용자 10-09) — 식·열 정의·ORDER BY 어디서든 · `COLLATE x |` 뒤는 식.
    /// ★ PG 달러 인용 본문 안(사용자 10-09): `DO $$ DECLARE v |` = 자료형 · 본문 안 FROM = 관계 · 본문 안 식 = 식 · 치환 구간은 바깥 좌표 ·
    /// 닫는 태그가 없어도(입력 중) 본문 · 보통 문자열 안은 그대로 없음.
    #[test]
    fn dollar_body_contexts() {
        let pg = Dialect::Postgres;
        let k = |src: &str| context_at(src, src.len(), Some(pg));
        let t = CtxKind::Want(Want::DataType);
        assert_eq!(k("DO $$ DECLARE v_x ").kind, t);
        assert_eq!(k("DO $$\nDECLARE\n  v_x integer;\n  v_y ").kind, t);
        assert_eq!(
            k("CREATE FUNCTION f() RETURNS int AS $body$ DECLARE v ").kind,
            t
        );
        assert_eq!(k("DO $$ BEGIN SELECT * FROM ").kind, CtxKind::Relation);
        assert_eq!(
            k("DO $$ BEGIN SELECT a FROM t WHERE x = ").kind,
            CtxKind::Expr
        );
        let c = k("DO $$ DECLARE v_x inte");
        assert_eq!(c.kind, t);
        assert_eq!(c.prefix, "inte");
        assert_eq!(c.replace, 18..22, "치환 구간 = 바깥 문서 좌표");
        // 닫힌 본문 안의 캐럿.
        let src = "DO $$ DECLARE v_x | BEGIN NULL; END $$;";
        let caret = src.find('|').unwrap();
        let text = src.replacen('|', "", 1);
        assert_eq!(context_at(&text, caret, Some(pg)).kind, t);
        // 보통 문자열 안 = 없음.
        assert_eq!(k("SELECT 'DECLARE v ").kind, CtxKind::None);
    }

    /// ★ `이름%|` = TYPE/ROWTYPE(Oracle·PG · 붙은 `%`만) · `a % |` 나머지 연산은 식.
    #[test]
    fn type_attr_contexts() {
        let k = |src: &str, d: Dialect| context_at(src, src.len(), Some(d)).kind;
        let a = CtxKind::Want(Want::TypeAttr);
        assert_eq!(k("DECLARE\n  v_name emp.ename%", Dialect::Oracle), a);
        assert_eq!(k("DECLARE\n  r emp%", Dialect::Oracle), a);
        assert_eq!(k("DO $$ DECLARE r emp%", Dialect::Postgres), a);
        assert_eq!(k("SELECT a % ", Dialect::Oracle), CtxKind::Expr);
        assert_eq!(k("SELECT a % ", Dialect::Mssql), CtxKind::Expr);
    }

    #[test]
    fn collate_contexts() {
        let k = |src: &str, d: Dialect| context_at(src, src.len(), Some(d)).kind;
        let c = CtxKind::Want(Want::Collation);
        assert_eq!(k("SELECT a COLLATE ", Dialect::Mssql), c);
        assert_eq!(k("SELECT a COLLATE Kor", Dialect::Mssql), c, "접두 입력 중");
        assert_eq!(k("WHERE USER_ID COLLATE ", Dialect::Mssql), c);
        assert_eq!(
            k("CREATE TABLE #t (c VARCHAR(20) COLLATE ", Dialect::Mssql),
            c
        );
        assert_eq!(
            k("ALTER TABLE t ADD c VARCHAR(10) COLLATE ", Dialect::Mssql),
            c
        );
        assert_eq!(
            k("SELECT * FROM t ORDER BY name COLLATE ", Dialect::Postgres),
            c
        );
        assert_eq!(k("SELECT a COLLATE ", Dialect::Mysql), c);
        assert_ne!(
            k("SELECT a COLLATE Korean_Wansung_CI_AS ", Dialect::Mssql),
            c
        );
    }

    /// 뒤에 별칭이 이미 있는가(사용자 10-29 `DMS_I002040| A` → `B A`): 식별자·`AS`·인용 = 있음 · 키워드·`,`·`;`·끝 = 없음 · 낱말 가운데 캐럿은 꼬리를 건너뛴다.
    #[test]
    fn alias_follows_rules() {
        let o = Some(Dialect::Oracle);
        let f = |src: &str, caret: usize| context_at(src, caret, o).alias_follows;
        assert!(f("SELECT * FROM DMS_I002040 A WHERE 1=1", 25));
        assert!(f("SELECT * FROM emp AS e", 17));
        assert!(f("SELECT * FROM emp \"E\"", 17), "인용 별칭");
        assert!(f("SELECT * FROM emp\n  e\nWHERE 1=1", 17), "다음 줄 별칭");
        assert!(
            f("SELECT * FROM em A", 16),
            "낱말 가운데 캐럿 = 꼬리 건너뜀"
        );
        assert!(!f("SELECT * FROM emp WHERE 1=1", 17), "키워드");
        assert!(!f("SELECT * FROM emp JOIN d", 17));
        assert!(!f("SELECT * FROM emp, dept", 17));
        assert!(!f("SELECT * FROM emp;", 17));
        assert!(!f("SELECT * FROM emp", 17), "끝");
        assert!(!f("SELECT * FROM emp 1", 17), "숫자 = 별칭 아님");
        assert!(
            !f("ALTER TABLE emp A", 15),
            "별칭 불허 자리(alias_ok = false)면 언제나 false"
        );
        assert!(alias_follows_at("x  a", 1, o) && !alias_follows_at("x  from", 1, o));
    }

    #[test]
    fn alias_allowed_rules() {
        let a = |src: &str, d: Dialect| {
            let c = context_at(src, src.len(), Some(d));
            (c.kind == CtxKind::Relation, c.alias_ok)
        };
        let o = Dialect::Oracle;
        assert_eq!(a("SELECT * FROM ", o), (true, true));
        assert_eq!(a("SELECT * FROM a JOIN ", o), (true, true));
        assert_eq!(a("SELECT * FROM a, ", o), (true, true));
        assert_eq!(a("MERGE INTO ", o), (true, true));
        assert_eq!(a("MERGE INTO t a USING ", o), (true, true));
        assert_eq!(a("UPDATE ", o), (true, true));
        assert_eq!(a("DELETE FROM ", o), (true, true));
        assert_eq!(a("UPDATE ", Dialect::Postgres), (true, true));
        // SQL Server = UPDATE/DELETE 대상 별칭 불가(FROM 절에서만).
        assert_eq!(a("UPDATE ", Dialect::Mssql), (true, false));
        assert_eq!(a("DELETE FROM ", Dialect::Mssql), (true, false));
        assert_eq!(a("SELECT * FROM ", Dialect::Mssql), (true, true));
        // ★ 한정 이름(사용자 10-21): `FROM 스키마.|` · `FROM DB.소유자.|`도 별칭 허용 · 별칭 불허 문장의 한정 이름은 그대로 불허.
        let q = |src: &str, d: Dialect| {
            let c = context_at(src, src.len(), Some(d));
            (
                matches!(c.kind, CtxKind::Member { .. }),
                c.from_chain,
                c.alias_ok,
            )
        };
        assert_eq!(q("SELECT * FROM STG.", o), (true, true, true));
        assert_eq!(q("SELECT * FROM STG.IF_PP", o), (true, true, true));
        assert_eq!(q("SELECT * FROM a, STG.", o), (true, true, true));
        assert_eq!(q("SELECT * FROM a JOIN STG.", o), (true, true, true));
        assert_eq!(
            q("SELECT * FROM PLANDB_MS.dbo.", Dialect::Mssql),
            (true, true, true)
        );
        assert_eq!(q("UPDATE dbo.", Dialect::Mssql), (true, true, false));
        assert_eq!(q("ALTER TABLE STG.", o), (true, true, false));
        assert_eq!(q("CREATE INDEX ix ON STG.", o), (true, false, false));
        // 식 자리의 한정 이름(`a.`)은 관계 사슬이 아니다.
        assert_eq!(q("SELECT a.", o), (true, false, false));
        // 불허.
        assert_eq!(a("ALTER TABLE ", o), (true, false));
        assert_eq!(a("CREATE INDEX ix ON ", o), (true, false));
        assert_eq!(a("DROP TABLE ", o), (true, false));
        assert_eq!(a("TRUNCATE TABLE ", o), (true, false));
        assert_eq!(a("INSERT INTO ", o), (true, false));
        assert_eq!(a("DESC ", o), (true, false));
        assert_eq!(a("GRANT SELECT ON ", o), (true, false));
        assert_eq!(a("COMMENT ON TABLE ", o), (true, false));
        assert_eq!(a("LOCK TABLE ", o), (true, false));
    }

    #[test]
    fn want_contexts() {
        let k = |src: &str, d: Dialect| context_at(src, src.len(), Some(d)).kind;
        assert_eq!(k("USE ", Dialect::Mssql), CtxKind::Want(Want::Database));
        assert_eq!(
            k("USE bi", Dialect::Mssql),
            CtxKind::Want(Want::Database),
            "접두 입력 중"
        );
        assert_eq!(k("use ", Dialect::Mysql), CtxKind::Want(Want::Schema));
        assert_eq!(
            k("ALTER SESSION SET CURRENT_SCHEMA = ", Dialect::Oracle),
            CtxKind::Want(Want::Schema)
        );
        assert_eq!(
            k("SET search_path TO ", Dialect::Postgres),
            CtxKind::Want(Want::Schema)
        );
        assert_eq!(
            k("SET search_path TO a, ", Dialect::Postgres),
            CtxKind::Want(Want::Schema)
        );
        assert_eq!(k("EXEC ", Dialect::Oracle), CtxKind::Want(Want::Routine));
        // ★ T-316: 시스템 프로시저 파라미터 자리(이름 뒤 · `,` 뒤 · `sys.` 접두) · `=` 뒤는 값 자리.
        assert_eq!(
            k("EXEC sys.sp_addextendedproperty ", Dialect::Mssql),
            CtxKind::Want(Want::ProcParam("sp_addextendedproperty"))
        );
        assert_eq!(
            k(
                "EXEC sp_updateextendedproperty @name = N'MS_Description', @value = N'x', ",
                Dialect::Mssql
            ),
            CtxKind::Want(Want::ProcParam("sp_updateextendedproperty"))
        );
        assert_eq!(
            k("EXEC sp_rename ", Dialect::Mssql),
            CtxKind::Want(Want::ProcParam("sp_rename"))
        );
        assert!(!matches!(
            k("EXEC sp_rename @objname = ", Dialect::Mssql),
            CtxKind::Want(Want::ProcParam(_))
        ));
        assert!(!matches!(
            k("EXEC my_proc ", Dialect::Mssql),
            CtxKind::Want(Want::ProcParam(_))
        ));
        // ★ T-317: 사용자 루틴 = ExecArgs(이름 사슬 그대로) · `=` 뒤·EXEC 바로 뒤는 아님.
        assert_eq!(
            k("EXEC PROC_TEST ", Dialect::Mssql),
            CtxKind::ExecArgs {
                routine: "PROC_TEST".into()
            }
        );
        assert_eq!(
            k(
                "EXEC dbo.PROC_TEST @VS_PROJECT_CD = 'BBBB', ",
                Dialect::Mssql
            ),
            CtxKind::ExecArgs {
                routine: "dbo.PROC_TEST".into()
            }
        );
        assert!(!matches!(
            k("EXEC PROC_TEST @a = ", Dialect::Mssql),
            CtxKind::ExecArgs { .. }
        ));
        // 괄호 호출(Oracle) = ExecArgs 아님 · 괄호 주인만(이름 지정 인자 길).
        let c = context_at("EXEC APPDB.SP_TEST2(RET => :R, ", 31, Some(Dialect::Oracle));
        assert!(
            !matches!(
                c.kind,
                CtxKind::ExecArgs { .. } | CtxKind::Want(Want::ProcParam(_))
            ),
            "{:?}",
            c.kind
        );
        assert_eq!(c.paren_owner.as_deref(), Some("APPDB.SP_TEST2"));
        assert_eq!(k("EXEC ", Dialect::Mssql), CtxKind::Want(Want::Routine));
        let c = context_at("EXEC sp_rename ", 15, Some(Dialect::Mssql));
        assert_eq!(
            c.paren_owner.as_deref(),
            Some("sp_rename"),
            "시그니처 도움 주인"
        );
        assert!(crate::builtins::proc_params(Some(Dialect::Mssql), "sys.sp_rename").is_some());
        assert!(crate::builtins::signature(Some(Dialect::Mssql), "sp_rename").is_some());
        assert_eq!(k("CALL ", Dialect::Postgres), CtxKind::Want(Want::Routine));
        assert_eq!(
            k("EXEC @r = ", Dialect::Mssql),
            CtxKind::Want(Want::Routine)
        );
        assert_eq!(
            k("DROP VIEW ", Dialect::Mssql),
            CtxKind::Want(Want::Kind("view"))
        );
        assert_eq!(
            k("DROP PROCEDURE IF EXISTS ", Dialect::Postgres),
            CtxKind::Want(Want::Kind("procedure"))
        );
        assert_eq!(
            k("DROP MATERIALIZED VIEW ", Dialect::Oracle),
            CtxKind::Want(Want::Kind("mview"))
        );
        assert_eq!(
            k("ALTER SEQUENCE ", Dialect::Oracle),
            CtxKind::Want(Want::Kind("sequence"))
        );
        assert_eq!(
            k("DROP DATABASE ", Dialect::Mssql),
            CtxKind::Want(Want::Database)
        );
        assert_eq!(
            k("DROP TABLE ", Dialect::Mssql),
            CtxKind::Relation,
            "TABLE은 관계 자리 그대로"
        );
        assert_eq!(
            k("SELECT 1 FROM a JOIN b ON ", Dialect::Oracle),
            CtxKind::Expr,
            "JOIN ON = 컬럼"
        );
        assert_eq!(k("GRANT SELECT ON ", Dialect::Oracle), CtxKind::Relation);
        assert_eq!(
            k("CREATE INDEX ix ON ", Dialect::Postgres),
            CtxKind::Relation
        );
        assert_eq!(k("MERGE INTO t USING ", Dialect::Oracle), CtxKind::Relation);
        // ★ T-274(12-05): `DESC`는 문장 첫 낱말(`DESC 테이블` 명령)일 때만 관계 자리 — 정렬 방향 `DESC` 뒤는 아니다.
        assert_eq!(k("DESC ", Dialect::Oracle), CtxKind::Relation);
        assert_eq!(k("DESCRIBE ", Dialect::Mysql), CtxKind::Relation);
        assert_ne!(
            k("SELECT a FROM t ORDER BY a DESC ", Dialect::Oracle),
            CtxKind::Relation,
            "ORDER BY x DESC 뒤에 테이블 후보가 뜨면 안 된다"
        );
        assert_ne!(
            k(
                "SELECT a FROM t ORDER BY a DESC, b DESC ",
                Dialect::Postgres
            ),
            CtxKind::Relation
        );
        assert_ne!(
            k("SELECT ROW_NUMBER() OVER (ORDER BY a DESC ", Dialect::Mssql),
            CtxKind::Relation
        );
        let c = context_at("ALTER TABLE s.t ADD ", 20, Some(Dialect::Oracle));
        assert!(
            c.aliases
                .iter()
                .any(|a| a.table == "t" && a.schema.as_deref() == Some("s")),
            "{:?}",
            c.aliases
        );
        let c = context_at("MERGE INTO t USING src s ON ", 28, Some(Dialect::Oracle));
        assert!(
            c.aliases.iter().any(|a| a.alias == "s" && a.table == "src"),
            "{:?}",
            c.aliases
        );
        let c = context_at("CREATE INDEX ix ON t (", 22, Some(Dialect::Postgres));
        assert!(c.aliases.iter().any(|a| a.table == "t"), "{:?}", c.aliases);
        let c = context_at(
            "UPDATE dbo.t SET a = 1 OUTPUT INSERTED.",
            39,
            Some(Dialect::Mssql),
        );
        assert!(matches!(&c.kind, CtxKind::Member { qualifier } if qualifier == "INSERTED"));
        assert!(
            c.aliases.iter().any(|a| a.alias == "INSERTED"
                && a.table == "t"
                && a.schema.as_deref() == Some("dbo")),
            "{:?}",
            c.aliases
        );
        let c = context_at(
            "UPDATE dbo.t SET a = 1 OUTPUT INSERTED.",
            39,
            Some(Dialect::Oracle),
        );
        assert!(
            !c.aliases.iter().any(|a| a.alias == "INSERTED"),
            "SQL Server만"
        );
        assert!(keywords_for(Some(Dialect::Mysql)).any(|k| k == "ON DUPLICATE KEY UPDATE"));
        // ★ 10-01 ⑭: 3부 이름 별칭 = 스키마 열쇠 `DB.스키마` · 테이블 = 마지막.
        let c = context_at(
            "SELECT t. FROM Database2.dbo.Tbl t",
            9,
            Some(Dialect::Mssql),
        );
        assert!(matches!(&c.kind, CtxKind::Member { qualifier } if qualifier == "t"));
        let a = c.aliases.iter().find(|a| a.alias == "t").expect("alias t");
        assert_eq!(
            (a.schema.as_deref(), a.table.as_str()),
            (Some("Database2.dbo"), "Tbl")
        );
        let c = context_at("SELECT * FROM s.t x", 20, Some(Dialect::Oracle));
        let a = c.aliases.iter().find(|a| a.alias == "x").expect("alias x");
        assert_eq!(
            (a.schema.as_deref(), a.table.as_str()),
            (Some("s"), "t"),
            "2부는 종전 그대로"
        );
    }
}
