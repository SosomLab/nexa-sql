//! # nsql-core — 도메인 허브 (의존 0)
//!
//! 모든 크레이트가 이 타입으로 말한다. 드라이버·UI·스크립트 엔진은 여기에 의존하고,
//! 여기는 아무것도 모른다(계열 규칙: 허브 크레이트는 앱 의존 0).
//!
//! - [`Dialect`] — DBMS 방언. 스크립트 엔진이 바인드 문법·배치 규칙을 고르는 축.
//! - [`Value`] / [`VarType`] — 세션 변수와 결과 셀의 공통 값 모델.
//! - [`ExecRequest`] / [`ExecResult`] — 엔진 ↔ 드라이버 사이의 계약(`Session` 포트).

#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::fmt;
use std::sync::Arc;

/// DBMS 방언 — 값이 아니라 **문법 규칙의 축**이다(docs/08 §4).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Dialect {
    Oracle,
    Mssql,
    Postgres,
    Mysql,
    Sqlite,
    /// ODBC 폴백(Tibero · Altibase · CUBRID …) — `?` 위치 바인드.
    Odbc,
    /// ★ DuckDB(D-350 · 확장 전용 드라이버 · 파일/메모리 DB · `?` 바인드).
    Duckdb,
    /// ★ ClickHouse(10-24 · 138차 · 121 P5 · 확장 전용 드라이버 · HTTP 인터페이스 8123/8443 · `?` 자리 = 드라이버가 리터럴로 치환 ·
    ///   트랜잭션 없음 · 스키마 = 데이터베이스).
    Clickhouse,
    /// ★ IBM Db2(10-24 · 138차 · D-359 · 2급): IBM CLI/ODBC 드라이버 위 전용 방언 — SYSCAT 카탈로그 · `?` 바인드 · 식별자 대문자 접힘 ·
    ///   `FETCH FIRST` · `SYSIBM.SYSDUMMY1` · 세이브포인트.
    Db2,
    /// ★ MS Access(10-24 · 138차 · D-360 · 3급): ODBC(Windows ACE · Linux/mac = MDB Tools) 위 Jet SQL 방언 — 파일 기반(`access:<파일>`) ·
    ///   카탈로그 = SQLTables/SQLColumns 훅 · `TOP n` · 트랜잭션 = 드라이버 best-effort.
    Access,
}

/// 로그인 항목(접속 폼의 칸과 1:1 · `Dialect::login_required`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginField {
    Host,
    Port,
    Database,
    Schema,
    User,
    Password,
}

impl Dialect {
    /// 접속 문자열 스킴·설정 값에서 방언을 고른다(대소문자 무관).
    pub fn from_name(s: &str) -> Option<Dialect> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "oracle" | "ora" | "oci" => Dialect::Oracle,
            "mssql" | "sqlserver" | "tds" => Dialect::Mssql,
            "postgres" | "postgresql" | "pg" => Dialect::Postgres,
            // ★ PostgreSQL 와이어 호환(10-24 · 138차 · 접속 스킴 프리셋 = 기본 포트만 다름 · `nsql-script::connect::wire_preset_port`).
            "redshift" | "cockroach" | "cockroachdb" | "yugabyte" | "yugabytedb" | "greenplum"
            | "timescale" | "timescaledb" => Dialect::Postgres,
            "mysql" | "mariadb" => Dialect::Mysql,
            "sqlite" | "sqlite3" => Dialect::Sqlite,
            // ★ ODBC 벤더 스킴(T-384 · 10-24 추가 = db2 · hana · informix → `odbc_preset_for`).
            "odbc" | "tibero" | "altibase" | "cubrid" | "hana" | "informix" => Dialect::Odbc,
            "db2" | "ibmdb2" => Dialect::Db2,
            "access" | "msaccess" | "accdb" | "mdb" => Dialect::Access,
            "duckdb" => Dialect::Duckdb,
            "clickhouse" => Dialect::Clickhouse,
            _ => return None,
        })
    }

    /// 전체(접속 폼의 DB 종류 목록 순서).
    pub const ALL: [Dialect; 10] = [
        Dialect::Oracle,
        Dialect::Mssql,
        Dialect::Postgres,
        Dialect::Mysql,
        Dialect::Sqlite,
        Dialect::Odbc,
        Dialect::Duckdb,
        Dialect::Clickhouse,
        Dialect::Db2,
        Dialect::Access,
    ];

    /// 기본 포트(접속 폼·CLI에서 포트를 비우면 이 값). 파일·DSN 기반 방언은 `None`.
    pub fn default_port(self) -> Option<u16> {
        match self {
            Dialect::Oracle => Some(1521),
            Dialect::Mssql => Some(1433),
            Dialect::Postgres => Some(5432),
            Dialect::Mysql => Some(3306),
            Dialect::Clickhouse => Some(8123),
            Dialect::Db2 => Some(50000),
            Dialect::Sqlite | Dialect::Odbc | Dialect::Duckdb | Dialect::Access => None,
        }
    }

    /// 표시 이름(제품명 — 번역하지 않는다).
    pub fn display_name(self) -> &'static str {
        match self {
            Dialect::Oracle => "Oracle",
            Dialect::Mssql => "SQL Server",
            Dialect::Postgres => "PostgreSQL",
            Dialect::Mysql => "MySQL",
            Dialect::Sqlite => "SQLite",
            Dialect::Odbc => "ODBC",
            Dialect::Duckdb => "DuckDB",
            Dialect::Clickhouse => "ClickHouse",
            Dialect::Db2 => "Db2",
            Dialect::Access => "MS Access",
        }
    }

    /// ★ 접속에 **필수인 로그인 항목**(docs/22 §10 · 09-19) — 접속 폼(라벨 `*` · 빠진 칸 경고)·CLI 인자 검사·확장 드라이버
    /// 매니페스트가 같은 표를 본다. Save는 여기서 Password를 뺀 것(+ 프로필 이름). Port·Schema는 늘 선택(기본값/없음).
    pub fn login_required(self) -> &'static [LoginField] {
        match self {
            // 서비스/SID 없이는 접속 불가 · OS 인증(`/`) = 접속 창 "비밀번호 없음" + 빈 사용자(T-133 · OCI만 · Thin은 거부) —
            //   그 면제는 폼 쪽(`no_pw_exempt`)이 한다(원장은 보통 접속 기준).
            Dialect::Oracle => &[
                LoginField::Host,
                LoginField::Database,
                LoginField::User,
                LoginField::Password,
            ],
            // Database를 비우면 libpq 규칙(= 사용자 이름) · 로그인 기본 DB — 선택.
            Dialect::Postgres | Dialect::Mssql | Dialect::Mysql => {
                &[LoginField::Host, LoginField::User, LoginField::Password]
            }
            // 파일 경로 / DSN 하나(자격 없음 · ODBC 자격은 DSN 쪽).
            Dialect::Sqlite | Dialect::Odbc | Dialect::Duckdb => &[LoginField::Database],
            // 기본 사용자 `default`(비밀번호 없음)가 흔하다 → 호스트만 필수.
            Dialect::Clickhouse => &[LoginField::Host],
            // Db2 = 데이터베이스 이름이 접속 단위(서비스명처럼) · 자격 필수.
            Dialect::Db2 => &[
                LoginField::Host,
                LoginField::Database,
                LoginField::User,
                LoginField::Password,
            ],
            // Access = 파일 하나(비밀번호는 선택).
            Dialect::Access => &[LoginField::Database],
        }
    }

    /// 호스트·포트 대신 **파일 경로/DSN** 하나로 접속하는 방언인가(폼이 필드를 바꾸는 근거).
    pub fn is_file_based(self) -> bool {
        matches!(
            self,
            Dialect::Sqlite | Dialect::Odbc | Dialect::Duckdb | Dialect::Access
        )
    }
}

impl fmt::Display for Dialect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Dialect::Oracle => "oracle",
            Dialect::Mssql => "mssql",
            Dialect::Postgres => "postgres",
            Dialect::Mysql => "mysql",
            Dialect::Sqlite => "sqlite",
            Dialect::Odbc => "odbc",
            Dialect::Duckdb => "duckdb",
            Dialect::Clickhouse => "clickhouse",
            Dialect::Db2 => "db2",
            Dialect::Access => "access",
        })
    }
}

/// 세션 변수 타입 — SQL*Plus `VARIABLE` 타입의 부분집합 + [`VarType::Auto`](docs/04 §8.1).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum VarType {
    Number,
    Varchar2(u32),
    Char(u32),
    Clob,
    RefCursor,
    BinaryFloat,
    BinaryDouble,
    Date,
    Timestamp,
    /// PL/SQL `BOOLEAN` · T-SQL `BIT`(T-151) — 글자로 바인드하면 PLS-00306이라 드라이버가 진짜 불리언으로 바인드한다.
    Boolean,
    /// 선언 없이 대입으로 생긴 변수 — 값에서 타입을 따라간다(Golden 관용 · docs/08 §3-2).
    Auto,
    /// 이진 대량(그리드 편집 "파일에서 넣기" · 87 §5) — Oracle `BLOB` 바인드 · SQL Server `VARBINARY(MAX)`.
    Blob,
}

impl VarType {
    /// `VARIABLE` 문의 타입 토큰을 해석한다. 예: `NUMBER`, `VARCHAR2(30)`, `REFCURSOR`.
    /// ★ 엄격(사용자 10-07): 닫는 괄호 뒤의 잔여 글(`VARCHAR2(50) GLOBAL`) · 괄호 안의 숫자 아닌 길이(`VARCHAR2(abc)`) · 짝 없는 괄호는
    /// `None` — 종전엔 길이 변환 실패를 **4000으로 조용히 폴백**하고 뒤 낱말을 무시해 `VARCHAR2(50) GLOBAL`이 탭 `VARCHAR2(4000)`으로 선언됐다.
    /// 길이 없는 `VARCHAR2`는 4000 · `VARCHAR2(50 CHAR)`·`NUMBER(10,2)`처럼 첫 숫자 뒤 단위·정밀도는 받아 준다.
    pub fn parse(s: &str) -> Option<VarType> {
        let s = s.trim();
        let up = s.to_ascii_uppercase();
        let tail_owned: String;
        let (head, arg, tail): (&str, &str, &str) = match up.find('(') {
            Some(i) => {
                let rest = &up[i + 1..];
                let j = rest.find(')')?;
                (up[..i].trim(), rest[..j].trim(), rest[j + 1..].trim())
            }
            None => {
                let mut it = up.split_whitespace();
                let h = it.next().unwrap_or("");
                tail_owned = it.collect::<Vec<_>>().join(" ");
                (h, "", tail_owned.as_str())
            }
        };
        if !tail.is_empty() {
            return None;
        }
        let len = || -> Option<u32> {
            if arg.is_empty() {
                return Some(4000);
            }
            arg.split([',', ' '])
                .next()
                .and_then(|n| n.trim().parse().ok())
        };
        Some(match head {
            "NUMBER" | "NUM" | "INT" | "INTEGER" | "DECIMAL" | "NUMERIC" => VarType::Number,
            "VARCHAR2" | "VARCHAR" | "NVARCHAR2" | "NVARCHAR" | "STRING" => {
                VarType::Varchar2(len()?)
            }
            "CHAR" | "NCHAR" => VarType::Char(if arg.is_empty() { 1 } else { len()? }),
            "CLOB" | "NCLOB" | "TEXT" => VarType::Clob,
            "REFCURSOR" | "REF_CURSOR" | "CURSOR" | "SYS_REFCURSOR" => VarType::RefCursor,
            "BINARY_FLOAT" | "FLOAT" | "REAL" => VarType::BinaryFloat,
            "BINARY_DOUBLE" | "DOUBLE" => VarType::BinaryDouble,
            "DATE" => VarType::Date,
            "TIMESTAMP" | "DATETIME" | "DATETIME2" => VarType::Timestamp,
            "BOOLEAN" | "BOOL" | "BIT" => VarType::Boolean,
            _ => return None,
        })
    }

    /// 값에서 타입을 추론한다([`VarType::Auto`] 변수용).
    pub fn infer(v: &Value) -> VarType {
        match v {
            Value::Int(_) | Value::Decimal(_) => VarType::Number,
            Value::Float(_) => VarType::BinaryDouble,
            Value::Str(s) => VarType::Varchar2((s.chars().count().max(1)) as u32),
            Value::Bool(_) => VarType::Number,
            Value::Bytes(_) => VarType::Clob,
            Value::Cursor(_) => VarType::RefCursor,
            Value::Null => VarType::Auto,
        }
    }

    /// T-SQL 선언 타입 — `DECLARE @v <type>` · `sp_executesql @params` 양쪽에 쓴다.
    /// 사람이 읽는 타입 이름(SQL*Plus `VARIABLE` 목록 · 변수 창 · 로그). 선언 없이 생긴 변수는 `auto`.
    pub fn sql_name(&self) -> String {
        match self {
            VarType::Number => "NUMBER".into(),
            VarType::Varchar2(n) => format!("VARCHAR2({n})"),
            VarType::Char(n) => format!("CHAR({n})"),
            VarType::Clob => "CLOB".into(),
            VarType::RefCursor => "REFCURSOR".into(),
            VarType::BinaryFloat => "BINARY_FLOAT".into(),
            VarType::BinaryDouble => "BINARY_DOUBLE".into(),
            VarType::Date => "DATE".into(),
            VarType::Timestamp => "TIMESTAMP".into(),
            VarType::Boolean => "BOOLEAN".into(),
            VarType::Auto => "auto".into(),
            VarType::Blob => "BLOB".into(),
        }
    }

    pub fn tsql_type(&self) -> String {
        match self {
            VarType::Number => "DECIMAL(38,10)".into(),
            VarType::Varchar2(n) => format!(
                "NVARCHAR({})",
                if *n > 4000 {
                    "MAX".into()
                } else {
                    n.to_string()
                }
            ),
            VarType::Char(n) => format!("NCHAR({n})"),
            VarType::Clob => "NVARCHAR(MAX)".into(),
            // T-SQL 커서 파라미터는 sp_executesql로 못 넘긴다(docs/05 §7) — 자리표시.
            VarType::RefCursor => "CURSOR".into(),
            VarType::BinaryFloat => "REAL".into(),
            VarType::BinaryDouble => "FLOAT".into(),
            VarType::Date => "DATE".into(),
            VarType::Timestamp => "DATETIME2".into(),
            VarType::Boolean => "BIT".into(),
            // Auto = 값에서 추론 전 — NVARCHAR로 받고 클라이언트가 다시 추론한다(SQL_VARIANT는 드라이버 회수가 불안정).
            VarType::Auto => "NVARCHAR(4000)".into(),
            VarType::Blob => "VARBINARY(MAX)".into(),
        }
    }
}

/// 서버 측 커서 핸들 — 드라이버가 발급하고 `PRINT`가 1회 소비한다(docs/04 §8.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct CursorId(pub u64);

/// 세션 변수 값 · 결과 셀 값의 공통 모델.
/// `Decimal`은 **문자 그대로** 보존한다 — Oracle `NUMBER(38)`을 f64로 깎지 않는다(docs/06 A-5 주의 (2)).
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Null,
    Int(i64),
    Float(f64),
    Decimal(String),
    Str(String),
    Bool(bool),
    Bytes(Vec<u8>),
    Cursor(CursorId),
}

impl Value {
    /// SQL 리터럴로 직렬화 — `DECLARE @v = <리터럴>` 프리펜드(docs/05 §7 (b))와 `PRINT` 표시용.
    /// 문자열은 `'` 이스케이프. `Bytes`는 16진 리터럴. 커서는 리터럴이 없다(NULL).
    pub fn to_sql_literal(&self, dialect: Dialect) -> String {
        match self {
            Value::Null => "NULL".into(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => {
                if f.is_finite() {
                    format!("{f:?}")
                } else {
                    "NULL".into()
                }
            }
            Value::Decimal(d) => d.clone(),
            Value::Str(s) => {
                let esc = s.replace('\'', "''");
                match dialect {
                    Dialect::Mssql => format!("N'{esc}'"),
                    _ => format!("'{esc}'"),
                }
            }
            Value::Bool(b) => if *b { "1" } else { "0" }.into(),
            Value::Bytes(b) => {
                let hex: String = b.iter().map(|x| format!("{x:02X}")).collect();
                match dialect {
                    Dialect::Mssql => format!("0x{hex}"),
                    Dialect::Postgres => format!("'\\x{hex}'"),
                    Dialect::Db2 => format!("BX'{hex}'"),
                    _ => format!("'{hex}'"),
                }
            }
            Value::Cursor(_) => "NULL".into(),
        }
    }

    /// 사람이 읽는 표시 문자열(`PRINT`).
    pub fn display(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Decimal(d) => d.clone(),
            Value::Str(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Bytes(b) => format!("<{} bytes>", b.len()),
            Value::Cursor(c) => format!("<refcursor #{}>", c.0),
        }
    }
}

/// 바인드 방향 — PL/SQL 블록·`EXEC`은 InOut, 조회는 In(docs/08 §4-1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    In,
    InOut,
    Out,
}

/// 드라이버로 넘기는 바인드 하나.
#[derive(Clone, PartialEq, Debug)]
pub struct BindParam {
    /// 저장소 키(대문자). 위치 바인드 방언에서도 이름을 유지해 OUT 값을 되돌려 받는다.
    pub name: String,
    pub value: Value,
    pub ty: VarType,
    pub direction: Direction,
}

/// 드라이버가 실행할 요청 — 엔진이 만든다(`nsql-script::Prepared`에서 변환).
#[derive(Clone, PartialEq, Debug)]
pub struct ExecRequest {
    pub sql: String,
    pub params: Vec<BindParam>,
}

/// 테이블 키 정보(카탈로그 → SQL 생성의 키 선택 · docs/41): `pk` = 기본 키 컬럼(순서) · `unique` = 유니크 제약/인덱스(이름, 컬럼).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct KeyInfo {
    pub pk: Vec<String>,
    pub unique: Vec<(String, Vec<String>)>,
    /// 생성(계산) 컬럼 이름(T-537) — 서버가 값을 채우므로 UPDATE·INSERT 대상이 아니다. 읽지 못했으면 빈 목록(잠그지 않는다).
    pub generated: Vec<String>,
}

/// 결과 컬럼 메타.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Column {
    pub name: String,
    /// 드라이버 원 타입 이름(`NUMBER`, `nvarchar`, `int4` …) — 표시·복사용.
    pub type_name: String,
}

/// 결과 집합 한 덩어리 — 드라이버·러너·CLI가 주고받는 **행 단위 `Vec<Value>`**(DR-33 확정 · 컬럼형/아레나는 T-102 후보).
/// GUI는 페치 단위로 받은 덩어리를 [`ResultData`]에 세그먼트로 덧붙여 한 세트로 든다. 렌더러는 [`RowSource`]로만 읽는다.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ResultSet {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
}

/// 열린 서버 커서(추가 페치용 · docs/43 §3-2) — 세션당 **1개**. 드라이버가 실행마다 새 번호를 매기므로
/// 앞 커서가 닫힌 뒤 옛 핸들로 `fetch_next`하면 오류가 난다(호스트는 OFFSET 재질의로 폴백).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct CursorHandle(pub u32);

/// 드라이버 실행 결과.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ExecResult {
    pub rows_affected: Option<u64>,
    /// OUT/InOut 바인드의 실행 후 값 — 엔진이 저장소에 흡수한다.
    pub out_params: Vec<(String, Value)>,
    pub result_sets: Vec<ResultSet>,
    /// `result_sets[i]`의 이름(없으면 비어 있거나 `None`) — 드라이버가 풀어 낸 **커서의 이름**처럼 결과 탭 제목에 쓸 것.
    /// (PostgreSQL `refcursor` · T-150. Oracle REF CURSOR는 OUT 바인드라 `out_params` 쪽에서 이름이 온다.)
    pub result_labels: Vec<Option<String>>,
    /// `DBMS_OUTPUT` · T-SQL `PRINT` 등 서버 메시지.
    pub messages: Vec<String>,
    /// 단계별 소요([`Timeline`] · docs/26). 드라이버가 채운 만큼만 — 비면 러너가 전체 시간을 `Execute`로 넣는다.
    pub timing: Timeline,
    /// **마지막 결과 집합이 페치 상한에서 잘렸고** 드라이버가 서버 커서를 열어 둔 경우만 `Some` —
    /// 호스트는 [`Session::fetch_next`]로 이어 받는다(docs/43 D-70). 커서를 못 여는 드라이버는 항상 `None`.
    pub pending: Option<CursorHandle>,
    /// ★ 이번 실행이 **이 드라이버의 제약**에 닿았다([`DriverLimit`] · docs/110 §6 · 사용자 10-13 "Warning 토스트로 안내") —
    /// 호스트가 경고로 보여 준다. 제약이 없는 드라이버는 늘 비어 있다.
    pub limits_hit: Vec<DriverLimit>,
}

/// ★ 드라이버 제약(docs/110 §6 · 사용자 10-13): **같은 DBMS의 다른 드라이버로는 되지만 이 드라이버에서는 안 되는** 기능.
/// 접속 직후([`Session::limits`] = 한 번 안내)와 그 기능이 실제로 요청됐을 때([`ExecResult::limits_hit`])에 호스트가
/// Warning 토스트·Output·로그로 알린다. 문구는 호스트(i18n) 몫 — 여기에는 종류와 영어 꼬리표만.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum DriverLimit {
    /// 실행 중 즉시 취소(■)가 없다 — 배치 경계에서 멈추고, 다시 ■ = 강제 중지.
    Cancel,
    /// 암묵 결과 집합(`DBMS_SQL.RETURN_RESULT`)을 돌려받지 못한다.
    ImplicitResults,
    /// OS/외부 인증(`/ as sysdba` · Kerberos · 지갑)이 안 된다.
    ExternalAuth,
    /// 네이티브 네트워크 암호화(NNE)가 안 된다(TLS는 된다).
    NativeEncryption,
    /// 드라이버 대량 적재 경로가 없다 — 다중 행 `INSERT` 폴백(느림).
    BulkLoad,
    /// 오래된 서버 버전을 지원하지 않는다.
    OldServer,
}

impl DriverLimit {
    pub const ALL: [DriverLimit; 6] = [
        DriverLimit::Cancel,
        DriverLimit::ImplicitResults,
        DriverLimit::ExternalAuth,
        DriverLimit::NativeEncryption,
        DriverLimit::BulkLoad,
        DriverLimit::OldServer,
    ];

    /// 오류 메시지에 박힌 꼬리표(`driver limitation: <code>`)로 제약을 찾는다 — 드라이버가 **실패한** 실행·접속에서 제약을 알리는 길
    /// (성공한 실행은 [`ExecResult::limits_hit`]). 러너가 오류 이벤트와 함께 제약 안내 이벤트를 낸다.
    #[must_use]
    pub fn find_in(message: &str) -> Option<DriverLimit> {
        let (_, tail) = message.split_once("driver limitation: ")?;
        let code: String = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        DriverLimit::ALL.into_iter().find(|l| l.code() == code)
    }

    /// 로그·CLI용 영어 꼬리표(프로그램 내부 정보 = 영어 · CLAUDE.md §3).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            DriverLimit::Cancel => "cancel",
            DriverLimit::ImplicitResults => "implicit-results",
            DriverLimit::ExternalAuth => "external-auth",
            DriverLimit::NativeEncryption => "native-encryption",
            DriverLimit::BulkLoad => "bulk-load",
            DriverLimit::OldServer => "old-server",
        }
    }
}

// ────────────────────────────────────────────── 성능 계측(docs/26 — 사용자 09-14 "어디가 느린지 단계별로")

/// 한 번의 실행이 지나는 단계. **사용자 관점** 9단계 + 서버 메시지 플러시 + 커밋.
/// 순서는 시간 순이며 어느 층이 재는지는 docs/26 §2 표가 SSOT.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Stage {
    /// 쿼리 작성(편집기 — 키 입력부터 실행 요청까지 · GUI만).
    Compose,
    /// 요청 송신(파싱·바인드·네트워크 왕복 시작 전 준비).
    Send,
    /// 서버 실행(옵티마이저·실행 — 첫 행/완료 응답까지).
    Execute,
    /// 행 페치(배열 페치 왕복 · 부분/전체).
    Fetch,
    /// 수신 디코딩(와이어 → `Value` — 드라이버 변환).
    Receive,
    /// 결과 탑재(호스트 메모리 구조 · 그리드 모델).
    Load,
    /// 화면 렌더(그리드 첫 그리기 · 이후 프레임).
    Render,
    /// 탐색(스크롤 · 추가 페치 · 페이징).
    Navigate,
    /// 중간 산출물 정리(수신 버퍼 · 렌더 캐시 · 메모리 회수).
    Cleanup,
    /// 서버 메시지 플러시(`DBMS_OUTPUT.GET_LINE(S)` 폴링 · T-SQL PRINT 수집).
    OutputFlush,
    /// 커밋/롤백.
    Commit,
}

impl Stage {
    /// 짧은 표시 이름(로그·상태줄 — 번역하지 않는다).
    pub fn label(self) -> &'static str {
        match self {
            Stage::Compose => "compose",
            Stage::Send => "send",
            Stage::Execute => "execute",
            Stage::Fetch => "fetch",
            Stage::Receive => "receive",
            Stage::Load => "load",
            Stage::Render => "render",
            Stage::Navigate => "navigate",
            Stage::Cleanup => "cleanup",
            Stage::OutputFlush => "output",
            Stage::Commit => "commit",
        }
    }
}

/// 한 단계의 측정값.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Span {
    pub stage: Stage,
    pub dur: std::time::Duration,
    /// 행 수(페치·탑재·렌더) · 줄 수(OutputFlush).
    pub rows: Option<u64>,
    /// 바이트 추정(수신·탑재).
    pub bytes: Option<u64>,
    /// 부가 설명(예: "execute+fetch (TDS stream)").
    pub note: Option<String>,
}

/// 단계별 소요의 순서 있는 목록 — 각 층이 자기 단계를 **덧붙이고**, 누구도 남의 단계를 고치지 않는다.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Timeline {
    pub spans: Vec<Span>,
}

impl Timeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, stage: Stage, dur: std::time::Duration) -> &mut Span {
        self.spans.push(Span {
            stage,
            dur,
            rows: None,
            bytes: None,
            note: None,
        });
        self.spans.last_mut().expect("just pushed")
    }

    pub fn add(&mut self, span: Span) {
        self.spans.push(span);
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// 같은 단계가 여러 번이면 합산.
    pub fn get(&self, stage: Stage) -> std::time::Duration {
        self.spans
            .iter()
            .filter(|s| s.stage == stage)
            .map(|s| s.dur)
            .sum()
    }

    pub fn total(&self) -> std::time::Duration {
        self.spans.iter().map(|s| s.dur).sum()
    }

    /// 한 줄 요약 — `execute 12.3ms · fetch 340.1ms (500 rows) · output 3.2ms (12 lines) · total 357ms`.
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(self.spans.len() + 1);
        for s in &self.spans {
            let mut p = format!("{} {}", s.stage.label(), fmt_dur(s.dur));
            if let Some(r) = s.rows {
                p.push_str(&format!(
                    " ({r} {})",
                    if s.stage == Stage::OutputFlush {
                        "lines"
                    } else {
                        "rows"
                    }
                ));
            }
            if let Some(b) = s.bytes {
                p.push_str(&format!(" {}", fmt_bytes(b)));
            }
            parts.push(p);
        }
        if self.spans.len() > 1 {
            parts.push(format!("total {}", fmt_dur(self.total())));
        }
        parts.join(" · ")
    }
}

/// `1.234s` / `12.3ms` / `456µs`.
pub fn fmt_dur(d: std::time::Duration) -> String {
    let us = d.as_micros();
    if us >= 1_000_000 {
        format!("{:.3}s", d.as_secs_f64())
    } else if us >= 1_000 {
        format!("{:.1}ms", us as f64 / 1000.0)
    } else {
        format!("{us}µs")
    }
}

/// ★ 용량 표기(사용자 09-30 "정수만 · 단위 알파벳 1자 · 공백 없이" — 앞선 "1.1 GB" 규칙을 대체): 1024 단위로 값이 1 이상인
/// 가장 큰 단위까지 승격 · **정수 반올림** · `400M` `2G` `576K` `999B` · 반올림이 1024가 되면 한 단위 위(`1G`). 순수 함수.
#[must_use]
pub fn fmt_size(b: u64) -> String {
    let (v, k) = size_parts(b);
    format!("{v}{}", SIZE_UNITS[k])
}

/// 단위 글자(0 = B · 1 = K · 2 = M · 3 = G · 4 = T · 5 = P).
pub const SIZE_UNITS: [char; 6] = ['B', 'K', 'M', 'G', 'T', 'P'];

/// (정수 값, 단위 번호) — [`fmt_size`]와 같은 규칙(단위별 색 등에).
#[must_use]
pub fn size_parts(b: u64) -> (u64, usize) {
    let mut k = 0usize;
    let mut v = b as f64;
    while v >= 1024.0 && k + 1 < SIZE_UNITS.len() {
        v /= 1024.0;
        k += 1;
    }
    let mut r = v.round() as u64;
    if r >= 1024 && k + 1 < SIZE_UNITS.len() {
        r = 1;
        k += 1;
    }
    (r, k)
}

/// [`fmt_size`]가 고르는 단위 번호.
#[must_use]
pub fn size_unit(b: u64) -> usize {
    size_parts(b).1
}

/// 천 단위 구분(`2,043,543,552`).
#[must_use]
pub fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `1.2 MB` / `345 KB` / `12 B`.
pub fn fmt_bytes(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1u64 << 20) as f64)
    } else if b >= 1 << 10 {
        format!("{} KB", b >> 10)
    } else {
        format!("{b} B")
    }
}

impl Value {
    /// 호스트 메모리 추정(바이트) — 결과 탑재 예산·클렌징 판정용(정밀 회계가 아니라 자릿수).
    pub fn approx_bytes(&self) -> u64 {
        let inline = std::mem::size_of::<Value>() as u64;
        inline
            + match self {
                Value::Decimal(s) | Value::Str(s) => s.capacity() as u64,
                Value::Bytes(b) => b.capacity() as u64,
                _ => 0,
            }
    }
}

impl ResultSet {
    /// 행·셀의 메모리 추정(바이트).
    pub fn approx_bytes(&self) -> u64 {
        rows_approx_bytes(&self.rows)
    }
}

fn rows_approx_bytes(rows: &[Vec<Value>]) -> u64 {
    let rows_overhead = std::mem::size_of_val(rows) as u64;
    rows_overhead
        + rows
            .iter()
            .map(|r| r.iter().map(Value::approx_bytes).sum::<u64>())
            .sum::<u64>()
}

// ────────────────────────────────────────────── 트랜잭션 상태 분류(docs/44 §5 · 사용자 09-17)

/// 문장이 트랜잭션에 남기는 흔적의 종류 — 툴바 트랜잭션 버튼 색·배지, 트랜잭션 로그 Tx 열의 근거.
/// 심각도(잃는 것의 크기) 순: `DdlDrop` > `Delete`/`Truncate` > `Update` > `Insert` > `DdlCreate`/`DdlAlter` > `Read` > `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TxClass {
    /// 아무것도 없음.
    None,
    /// 조회만(SELECT/WITH/SHOW/DESC/EXPLAIN) — 수동 모드에서는 스냅샷·잠금을 쥔 읽기 트랜잭션.
    Read,
    /// 오브젝트 추가·변경(CREATE/ALTER/COMMENT/GRANT …) — 트랜잭션 DDL 방언(PG·SQL Server·SQLite)에서만 대기 상태가 된다.
    DdlCreate,
    /// 행 추가.
    Insert,
    /// 열 값 변경(UPDATE · MERGE).
    Update,
    /// 행 삭제.
    Delete,
    /// TRUNCATE — 롤백 가능 방언(PG·SQL Server)에서만 트랜잭션 대상 · Oracle/MySQL은 암묵 커밋(대상 아님).
    Truncate,
    /// 오브젝트 삭제(DROP).
    DdlDrop,
    /// 분류 밖(CALL·EXEC·PL 블록·SET …) — 영향 행이 있으면 갱신으로 취급.
    Other,
}

impl TxClass {
    /// 문장 첫 키워드로 분류(주석·공백 무시 · 대소문자 무시). CTE(`WITH`)는 조회로 본다.
    #[must_use]
    pub fn of_sql(sql: &str) -> TxClass {
        let w = first_keyword(sql);
        match w.as_str() {
            "" => TxClass::None,
            // ★ 조회 머리로 시작해도 **쓰는** 문장이 있다(T-567 · 12-10 실서버 SQL Server): `SELECT … INTO 새표`(SQL Server · PostgreSQL ·
            //   `#temp` · MySQL `INTO OUTFILE`) · `WITH … INSERT/UPDATE/DELETE/MERGE` · 데이터를 바꾸는 CTE(PG `WITH d AS (DELETE …
            //   RETURNING *) SELECT …`). 조회로 분류하면 수동 커밋 모드의 읽기 트랜잭션 자동 종료(롤백)에 휩쓸려 만든 표 · 바꾼 행이
            //   말없이 사라지고, 읽기 전용 프로필 · AI 가드 · 운영 확인도 그냥 지나간다.
            "SELECT" | "WITH" => select_write_class(sql).unwrap_or(TxClass::Read),
            // `EXPLAIN ANALYZE <DML>`은 그 문장을 **실제로 실행**한다(PostgreSQL) → 그 DML의 분류.
            "EXPLAIN" => explain_write_class(sql).unwrap_or(TxClass::Read),
            "SHOW" | "DESC" | "DESCRIBE" | "VALUES" | "TABLE" => TxClass::Read,
            "INSERT" | "REPLACE" | "COPY" | "IMPORT" => TxClass::Insert,
            "UPDATE" | "MERGE" | "UPSERT" => TxClass::Update,
            "DELETE" => TxClass::Delete,
            "TRUNCATE" => TxClass::Truncate,
            "DROP" => TxClass::DdlDrop,
            "CREATE" | "ALTER" | "COMMENT" | "GRANT" | "REVOKE" | "RENAME" => TxClass::DdlCreate,
            _ => TxClass::Other,
        }
    }

    /// 방언을 아는 분류(D-434): 그 방언의 추가 조회 머리(PG `TABLE` · DuckDB·ClickHouse `FROM`)는 [`TxClass::Read`] · 나머지 = [`TxClass::of_sql`].
    #[must_use]
    pub fn of_sql_in(sql: &str, dialect: Option<Dialect>) -> TxClass {
        if dialect.is_some_and(|d| is_query_head(d, &first_keyword(sql))) {
            return TxClass::Read;
        }
        Self::of_sql(sql)
    }

    /// 심각도(잃는 것의 크기 · 버튼 색은 가장 큰 것을 따른다).
    #[must_use]
    pub const fn severity(self) -> u8 {
        match self {
            TxClass::None => 0,
            TxClass::Read => 1,
            TxClass::DdlCreate => 2,
            TxClass::Insert => 3,
            TxClass::Other => 3,
            TxClass::Update => 4,
            TxClass::Delete | TxClass::Truncate => 5,
            TxClass::DdlDrop => 6,
        }
    }

    /// DDL(오브젝트) 종류인가.
    #[must_use]
    pub const fn is_ddl(self) -> bool {
        matches!(
            self,
            TxClass::DdlCreate | TxClass::DdlDrop | TxClass::Truncate
        )
    }
}

/// `EXPLAIN … ANALYZE … <문장>`이 쓰는 문장을 실행하면 그 분류(순수) — `ANALYZE`/`ANALYSE` 옵션(괄호 안이든 밖이든)이 있고
/// 설명 대상이 `INSERT`/`UPDATE`/`DELETE`/`MERGE`이거나 쓰는 `WITH`/`SELECT … INTO`일 때. `ANALYZE`가 없으면 계획만 보므로 `None`.
fn explain_write_class(sql: &str) -> Option<TxClass> {
    let body = strip_leading_comments(sql);
    let mut analyze = false;
    let mut start = None;
    let mut at = 0usize;
    for (i, c) in body
        .char_indices()
        .chain(std::iter::once((body.len(), ' ')))
    {
        if c.is_alphanumeric() || c == '_' {
            start.get_or_insert(i);
            continue;
        }
        let Some(s0) = start.take() else { continue };
        match body[s0..i].to_ascii_uppercase().as_str() {
            "ANALYZE" | "ANALYSE" => analyze = true,
            "INSERT" | "UPDATE" | "DELETE" | "MERGE" | "SELECT" | "WITH" | "VALUES" | "TABLE"
            | "CREATE" | "EXECUTE" | "DECLARE" => {
                at = s0;
                break;
            }
            _ => {}
        }
    }
    if !analyze || at == 0 {
        return None;
    }
    match TxClass::of_sql(&body[at..]) {
        TxClass::None | TxClass::Read => None,
        k => Some(k),
    }
}

/// `SELECT` · `WITH`로 시작하지만 쓰는 문장이면 그 분류([`TxClass::of_sql`]의 보조 · 순수):
/// ① 괄호 밖(최상위)의 `INTO <대상>` — 대상이 변수(`:v` · `@v` · `&v`)가 아니면 [`TxClass::DdlCreate`](새 표 · 임시 표 · 파일)
/// ② `WITH` 문의 본 동사(괄호 밖 첫 `SELECT`/`INSERT`/`UPDATE`/`DELETE`/`MERGE`)가 DML이면 그 분류
/// ③ 괄호를 연 바로 뒤가 `INSERT`/`UPDATE`/`DELETE`/`MERGE`면(데이터를 바꾸는 CTE) 그 분류.
/// 따옴표 글 · `"…"` · `[…]` · `` `…` `` 식별자 · 주석 안은 보지 않는다. `SELECT … FOR UPDATE`의 `UPDATE`는 본 동사가 아니다
/// (본 동사는 첫 것만 본다). 해당 없으면 `None` = 조회.
fn select_write_class(sql: &str) -> Option<TxClass> {
    let dml = |w: &str| match w {
        "INSERT" => Some(TxClass::Insert),
        "UPDATE" | "MERGE" => Some(TxClass::Update),
        "DELETE" => Some(TxClass::Delete),
        _ => None,
    };
    let b: Vec<char> = sql.chars().collect();
    let (mut i, mut depth) = (0usize, 0i32);
    // 괄호를 연 바로 뒤의 첫 낱말을 기다리는 중 · 본 동사를 이미 봤다 · 직전 최상위 낱말이 INTO다.
    let (mut paren_first, mut main_seen, mut after_into) = (false, false, false);
    let mut found: Option<TxClass> = None;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // 주석은 건너뛴다(상태를 바꾸지 않는다).
        if c == '-' && b.get(i + 1) == Some(&'-') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
            continue;
        }
        // 최상위 INTO 바로 뒤 = 대상의 첫 글자: 변수 표식이면 대입(조회) · 아니면 새 표.
        if after_into {
            after_into = false;
            if !matches!(c, ':' | '@' | '&') {
                return Some(TxClass::DdlCreate);
            }
        }
        match c {
            '\'' | '"' | '`' => {
                i += 1;
                while i < b.len() {
                    if b[i] == c {
                        if b.get(i + 1) == Some(&c) {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    i += 1;
                }
                paren_first = false;
            }
            '[' => {
                while i < b.len() && b[i] != ']' {
                    i += 1;
                }
                paren_first = false;
            }
            '(' => {
                depth += 1;
                paren_first = true;
            }
            ')' => {
                depth -= 1;
                paren_first = false;
            }
            _ if c.is_alphanumeric() || c == '_' => {
                let s0 = i;
                while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_') {
                    i += 1;
                }
                let w: String = b[s0..i].iter().collect::<String>().to_ascii_uppercase();
                if std::mem::take(&mut paren_first) {
                    if let Some(k) = dml(&w) {
                        found = found.or(Some(k));
                    }
                } else if depth == 0 {
                    if w == "INTO" && main_seen {
                        after_into = true;
                    } else if !main_seen {
                        if w == "SELECT" {
                            main_seen = true;
                        } else if let Some(k) = dml(&w) {
                            return Some(k);
                        }
                    }
                }
                continue;
            }
            _ => paren_first = false,
        }
        i += 1;
    }
    found
}

/// 사용자가 **직접** 트랜잭션을 통제한 문장인가(docs/56 L1 — 읽기 트랜잭션 자동 종료의 예외·초기화 근거).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TxControl {
    /// 통제 문장 아님.
    None,
    /// 트랜잭션을 열거나 붙잡는다: `BEGIN [TRANSACTION|WORK|TRAN]` · `START TRANSACTION` · `SET TRANSACTION` · `SAVEPOINT` · `LOCK …`.
    Begin,
    /// 트랜잭션을 끝낸다: `COMMIT` · `ROLLBACK`(`ROLLBACK TO …` 제외) · `END` · `ABORT`.
    End,
}

impl TxControl {
    /// 문장 앞 두 단어로 판정(주석·대소문자 무시). PL/SQL 익명 블록 `BEGIN … END;`은 통제 문장이 아니다(둘째 단어로 구분).
    #[must_use]
    pub fn of_sql(sql: &str) -> TxControl {
        let up = strip_leading_comments(sql).to_ascii_uppercase();
        let mut words = up
            .split(|c: char| c.is_whitespace() || c == ';')
            .filter(|w| !w.is_empty());
        let (w1, w2) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
        match (w1, w2) {
            (
                "BEGIN",
                "" | "TRANSACTION" | "TRAN" | "WORK" | "ISOLATION" | "READ" | "DEFERRED"
                | "IMMEDIATE" | "EXCLUSIVE",
            )
            | ("START", "TRANSACTION")
            | ("SET", "TRANSACTION")
            | ("SAVEPOINT", _)
            | ("SAVE", "TRANSACTION" | "TRAN")
            | ("LOCK", _) => TxControl::Begin,
            ("ROLLBACK", "TO") => TxControl::None,
            ("COMMIT" | "ROLLBACK" | "ABORT", _) | ("END", "" | "TRANSACTION" | "WORK") => {
                TxControl::End
            }
            _ => TxControl::None,
        }
    }
}

/// 잠금이 목적인 조회인가 — `FOR UPDATE/SHARE` · `LOCK IN SHARE MODE` · SQL Server 잠금 힌트. 트랜잭션을 끝내면 뜻이 사라지므로
/// 읽기 트랜잭션 자동 종료에서 제외한다(오탐은 "안 끝냄"이라 안전 쪽).
#[must_use]
pub fn is_locking_read(sql: &str) -> bool {
    let up: String = sql
        .to_ascii_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    [
        " FOR UPDATE",
        " FOR SHARE",
        " FOR NO KEY UPDATE",
        " FOR KEY SHARE",
        "LOCK IN SHARE MODE",
        "UPDLOCK",
        "HOLDLOCK",
        "XLOCK",
        "TABLOCKX",
    ]
    .iter()
    .any(|k| up.contains(k))
}

fn strip_leading_comments(sql: &str) -> &str {
    let mut rest = sql.trim_start();
    loop {
        if let Some(r) = rest.strip_prefix("--") {
            rest = r.split_once('\n').map_or("", |(_, t)| t).trim_start();
        } else if let Some(r) = rest.strip_prefix("/*") {
            rest = r.split_once("*/").map_or("", |(_, t)| t).trim_start();
        } else {
            return rest;
        }
    }
}

/// 문장 첫 키워드(앞 주석 `--`·`/* */`·공백 건너뜀 · 대문자).
#[must_use]
pub fn first_keyword(sql: &str) -> String {
    let mut rest = sql.trim_start();
    loop {
        if let Some(r) = rest.strip_prefix("--") {
            rest = r.split_once('\n').map_or("", |(_, t)| t).trim_start();
        } else if let Some(r) = rest.strip_prefix("/*") {
            rest = r.split_once("*/").map_or("", |(_, t)| t).trim_start();
        } else {
            break;
        }
    }
    rest.split(|c: char| !c.is_alphanumeric() && c != '_')
        .find(|w| !w.is_empty())
        .map(|w| w.to_ascii_uppercase())
        .unwrap_or_default()
}

/// ★ 문장을 시작할 수 있는 낱말(모든 지원 방언의 합집합 · 대문자 · 사용자 10-30 "명백한 구문 오류는 운영 2단 확인 대상이 아니다"):
/// 조회·DML·DDL·트랜잭션·세션·PL/SQL·T-SQL 제어·MySQL 관리·PG 유지보수·DuckDB(FROM-first · PIVOT …)·ClickHouse(SYSTEM · KILL …)·Db2(CLP 포함).
/// 넉넉하게 담는다 — 여기 없는 낱말로 시작하는 문장은 [`is_statement_start`]가 "구문 오류"로 보고 운영 2단 확인을 건너뛰므로, 빠진 낱말은
/// 보호를 약하게 만든다(새 방언·문장을 더하면 같이 더한다).
pub const STATEMENT_START: &[&str] = &[
    // 조회
    "SELECT",
    "WITH",
    "VALUES",
    "TABLE",
    "FROM",
    "PIVOT",
    "UNPIVOT",
    "SUMMARIZE",
    "EXPLAIN",
    "DESCRIBE",
    "DESC",
    "SHOW",
    "PRAGMA",
    "EXISTS",
    "WATCH",
    "HELP",
    // DML
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "UPSERT",
    "REPLACE",
    "TRUNCATE",
    "COPY",
    "LOAD",
    "IMPORT",
    "EXPORT",
    "BULK",
    "READTEXT",
    "WRITETEXT",
    "UPDATETEXT",
    // DDL · 권한 · 객체 관리
    "CREATE",
    "ALTER",
    "DROP",
    "RENAME",
    "COMMENT",
    "LABEL",
    "GRANT",
    "REVOKE",
    "DENY",
    "AUDIT",
    "NOAUDIT",
    "FLASHBACK",
    "PURGE",
    "UNDROP",
    "ANALYZE",
    "ANALYSE",
    "VACUUM",
    "REINDEX",
    "CLUSTER",
    "REFRESH",
    "OPTIMIZE",
    "REPAIR",
    "CHECK",
    "CHECKPOINT",
    "ATTACH",
    "DETACH",
    "INSTALL",
    "UNINSTALL",
    "FORCE",
    "EXCHANGE",
    "MOVE",
    "TRANSFER",
    "REORG",
    "RUNSTATS",
    "ASSOCIATE",
    "DISASSOCIATE",
    "ADMINISTER",
    "DISABLE",
    "ENABLE",
    "SECURITY",
    "REASSIGN",
    "ALLOCATE",
    "FREE",
    "CACHE",
    "BINLOG",
    "CHANGE",
    "STOP",
    "KILL",
    "SYSTEM",
    "FLUSH",
    "RESET",
    "DBCC",
    "SHUTDOWN",
    "BACKUP",
    "RESTORE",
    "RECONFIGURE",
    // 트랜잭션 · 세션 · 커서
    "BEGIN",
    "START",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
    "RELEASE",
    "END",
    "ABORT",
    "XA",
    "LOCK",
    "UNLOCK",
    "SET",
    "USE",
    "CONNECT",
    "DISCONNECT",
    "DISCARD",
    "LISTEN",
    "NOTIFY",
    "UNLISTEN",
    "PREPARE",
    "DEALLOCATE",
    "EXECUTE",
    "EXEC",
    "CALL",
    "DO",
    "DECLARE",
    "OPEN",
    "CLOSE",
    "FETCH",
    "CURSOR",
    "HANDLER",
    "WHENEVER",
    "INCLUDE",
    "SETUSER",
    "REVERT",
    "SEND",
    "RECEIVE",
    "GET",
    "SIGNAL",
    "RESIGNAL",
    // 절차 제어(T-SQL · PL/SQL · SQL/PSM)
    "IF",
    "WHILE",
    "WAITFOR",
    "GO",
    "TRY",
    "GOTO",
    "RETURN",
    "BREAK",
    "CONTINUE",
    "PRINT",
    "RAISERROR",
    "THROW",
    "CASE",
    "LOOP",
    "REPEAT",
    "ITERATE",
    "LEAVE",
    "NULL",
    "RAISE",
    "FOR",
    "FORALL",
    "EXIT",
    "ELSE",
    "ELSIF",
    "ELSEIF",
    "THEN",
];

/// ★ 첫 낱말이 문장을 시작할 수 있는가(순수 · 운영 2단 확인의 "명백한 구문 오류" 판정 · 사용자 10-30): [`STATEMENT_START`]에 있으면 예 ·
/// 빈 낱말 = 아니오 · **SQL Server · ODBC · Access**는 프로시저를 이름만으로 호출할 수 있고(`dbo.p 1, 2` · `sp_who`) ODBC 뒤 DBMS는
/// 모르므로 어떤 낱말이든 예(보수적) · 숫자로 시작 = 아니오.
#[must_use]
pub fn is_statement_start(dialect: Dialect, first_word: &str) -> bool {
    if first_word.is_empty() {
        return false;
    }
    if matches!(dialect, Dialect::Mssql | Dialect::Odbc | Dialect::Access) {
        return true;
    }
    let up = first_word.to_ascii_uppercase();
    STATEMENT_START.contains(&up.as_str())
}

/// ★ D-434(10-31 · T-457): 첫 낱말이 **이 방언의 추가 조회 머리**인가(`Caps.syntax.query_heads` · PG `TABLE` · DuckDB·ClickHouse `FROM`) —
/// 운영 2단 확인에서 조회로 빼고, [`TxClass::of_sql_in`]·`SqlKind`가 조회로 분류한다. 다른 방언 = 거짓(종전 그대로).
#[must_use]
pub fn is_query_head(dialect: Dialect, first_word: &str) -> bool {
    Caps::of(dialect).syntax.is_query_head(first_word)
}

impl Dialect {
    /// DDL이 트랜잭션 안에 남는가(롤백 가능) — PG·SQL Server·SQLite = 예 · Oracle·MySQL = 암묵 커밋 · ODBC = 모름(보수적으로 예).
    #[must_use]
    pub const fn ddl_transactional(self) -> bool {
        !matches!(self, Dialect::Oracle | Dialect::Mysql)
    }

    /// TRUNCATE가 롤백 가능한가(docs/44 §5 · 사용자 09-17 "Truncate는 대상이 아니지?") — Oracle·MySQL = 아니오(DDL 암묵 커밋) ·
    /// PG·SQL Server = 예 · SQLite = 문장 없음(DELETE 최적화 · 트랜잭션) · ODBC = 모름(보수적으로 아니오).
    #[must_use]
    pub const fn truncate_transactional(self) -> bool {
        matches!(self, Dialect::Postgres | Dialect::Mssql | Dialect::Sqlite)
    }

    /// 이 문장이 이 방언에서 **암묵 커밋**을 일으키는가(Oracle/MySQL DDL · TRUNCATE 포함).
    #[must_use]
    pub fn implicit_commit(self, sql: &str) -> bool {
        if self.ddl_transactional() {
            return false;
        }
        matches!(
            first_keyword(sql).as_str(),
            "CREATE" | "ALTER" | "DROP" | "TRUNCATE" | "GRANT" | "REVOKE" | "RENAME" | "COMMENT"
        )
    }
}

// ────────────────────────────────────────────── ★ 결과 데이터 1세트 + 뷰 투영(DR-33 · 사용자 09-17)
//
// 원칙: 조회 결과는 **한 세트**만 들고(형식별 사본 0), 그리드·텍스트 보기·복사·CLI는 전부 `RowSource` 포트 하나로 읽는다.
// - `ResultSet`  = 한 덩어리(드라이버·러너·CLI).
// - `ResultData` = GUI의 한 세트: 페치 단위 세그먼트를 `Arc`로 들어 **덧붙이기 복사 0 · 변환 스레드 공유 복사 0**.
// - `View`       = 행 순서(정렬·선택)·열 순서/부분집합의 **인덱스 투영**(복사 0). 뷰 위의 뷰도 된다.

static NULL_VALUE: Value = Value::Null;

/// 행 원천 포트 — 렌더러(nsql-io) · 그리드 페인트 · 복사 · 정렬이 이 포트로만 값을 읽는다.
pub trait RowSource {
    fn ncols(&self) -> usize;
    fn column(&self, c: usize) -> &Column;
    fn len(&self) -> usize;
    /// 행 `r`의 **저장 행**(열은 [`Self::col_index`]로 푼다 — 투영 뷰는 열 순서를 바꾸므로 직접 인덱싱하지 않는다).
    fn raw_row(&self, r: usize) -> &[Value];
    /// 뷰 열 `c` → 저장 열.
    fn col_index(&self, c: usize) -> usize {
        c
    }
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// 셀(없으면 NULL).
    fn cell(&self, r: usize, c: usize) -> &Value {
        self.raw_row(r)
            .get(self.col_index(c))
            .unwrap_or(&NULL_VALUE)
    }
    /// 행 `r`의 셀을 뷰 열 순서로.
    fn cells(&self, r: usize) -> Cells<'_, Self> {
        Cells {
            src: self,
            row: self.raw_row(r),
            c: 0,
            n: self.ncols(),
        }
    }
    /// 컬럼 이름(뷰 순서).
    fn col_names(&self) -> Vec<String> {
        (0..self.ncols())
            .map(|c| self.column(c).name.clone())
            .collect()
    }
}

/// [`RowSource::cells`] 반복자.
pub struct Cells<'a, S: RowSource + ?Sized> {
    src: &'a S,
    row: &'a [Value],
    c: usize,
    n: usize,
}

impl<'a, S: RowSource + ?Sized> Iterator for Cells<'a, S> {
    type Item = &'a Value;
    fn next(&mut self) -> Option<&'a Value> {
        if self.c >= self.n {
            return None;
        }
        let v = self
            .row
            .get(self.src.col_index(self.c))
            .unwrap_or(&NULL_VALUE);
        self.c += 1;
        Some(v)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.n - self.c;
        (left, Some(left))
    }
}

impl<S: RowSource + ?Sized> ExactSizeIterator for Cells<'_, S> {}

impl<S: RowSource + ?Sized> fmt::Debug for Cells<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cells({}/{})", self.c, self.n)
    }
}

impl RowSource for ResultSet {
    fn ncols(&self) -> usize {
        self.columns.len()
    }
    fn column(&self, c: usize) -> &Column {
        &self.columns[c]
    }
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn raw_row(&self, r: usize) -> &[Value] {
        &self.rows[r]
    }
}

impl<S: RowSource + ?Sized> RowSource for &S {
    fn ncols(&self) -> usize {
        (**self).ncols()
    }
    fn column(&self, c: usize) -> &Column {
        (**self).column(c)
    }
    fn len(&self) -> usize {
        (**self).len()
    }
    fn raw_row(&self, r: usize) -> &[Value] {
        (**self).raw_row(r)
    }
    fn col_index(&self, c: usize) -> usize {
        (**self).col_index(c)
    }
}

/// GUI의 결과 **한 세트** — 페치 단위 세그먼트(`Arc`) 목록. `clone`은 Arc 몇 개 복사(셀 복사 0)라 변환 스레드에 그대로 준다.
/// 행 번호 → 세그먼트는 `starts` 이분 탐색(세그먼트 수 = 페치 횟수 · 수십 개).
#[derive(Clone, Debug, Default)]
pub struct ResultData {
    columns: Arc<Vec<Column>>,
    segs: Vec<Arc<Vec<Vec<Value>>>>,
    /// 세그먼트 i의 첫 행 번호.
    starts: Vec<usize>,
    len: usize,
    bytes: u64,
}

impl ResultData {
    /// 첫 덩어리에서(이동 · 복사 0).
    pub fn new(rs: ResultSet) -> Self {
        let mut d = ResultData {
            columns: Arc::new(rs.columns),
            ..Default::default()
        };
        d.push_rows(rs.rows);
        d
    }

    /// 다음 세그먼트 덧붙이기(이동 · 복사 0). 컬럼은 첫 덩어리 것을 쓴다(빈 세트였으면 이 덩어리 것).
    pub fn push(&mut self, page: ResultSet) {
        if self.columns.is_empty() && !page.columns.is_empty() {
            self.columns = Arc::new(page.columns);
        }
        self.push_rows(page.rows);
    }

    fn push_rows(&mut self, mut rows: Vec<Vec<Value>>) {
        if rows.is_empty() {
            return;
        }
        // 드라이버가 넉넉히 잡아 둔 바깥 벡터의 남는 자리를 놓는다(행 하나 = 24 B 자리 · 두 배로 자란 벡터면 10만 행에 2.4 MB까지 —
        // `bytes`는 길이로만 세어 이 몫이 보이지 않았다 · 12-20). 1/8 넘게 남을 때만(재할당 비용).
        if rows.capacity() - rows.len() > rows.len() / 8 {
            rows.shrink_to_fit();
        }
        self.bytes += rows_approx_bytes(&rows);
        self.starts.push(self.len);
        self.len += rows.len();
        self.segs.push(Arc::new(rows));
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    pub fn segments(&self) -> usize {
        self.segs.len()
    }

    /// 행·셀의 메모리 추정(덧붙일 때 누적 · 매번 훑지 않는다).
    pub fn approx_bytes(&self) -> u64 {
        self.bytes
    }

    fn locate(&self, r: usize) -> Option<(usize, usize)> {
        if r >= self.len {
            return None;
        }
        let i = self.starts.partition_point(|&s| s <= r).saturating_sub(1);
        Some((i, r - self.starts[i]))
    }

    /// 행 `r`(없으면 None).
    pub fn row(&self, r: usize) -> Option<&[Value]> {
        let (i, off) = self.locate(r)?;
        self.segs[i].get(off).map(Vec::as_slice)
    }

    /// 전 행 순서대로(세그먼트 경계 없이).
    pub fn rows(&self) -> impl Iterator<Item = &[Value]> + '_ {
        self.segs.iter().flat_map(|s| s.iter().map(Vec::as_slice))
    }

    /// ★ 행 하나 교체(그리드 편집 적용 뒤 **행 단위 재조회** · docs/87 §12-4 · T-230) — 그 세그먼트를 다른 쪽(변환 스레드)이
    /// 쥐고 있으면 그 세그먼트만 복사한다(`Arc::make_mut` · 나머지 세그먼트는 그대로 · 복사 0).
    pub fn set_row(&mut self, r: usize, row: Vec<Value>) -> bool {
        let Some((i, off)) = self.locate(r) else {
            return false;
        };
        let seg = Arc::make_mut(&mut self.segs[i]);
        let Some(slot) = seg.get_mut(off) else {
            return false;
        };
        let old = rows_approx_bytes(std::slice::from_ref(slot));
        let new = rows_approx_bytes(std::slice::from_ref(&row));
        *slot = row;
        self.bytes = self.bytes.saturating_sub(old) + new;
        true
    }

    /// 행 하나 덧붙이기(새 세그먼트) — 돌려주는 값 = 그 행의 번호.
    pub fn push_row(&mut self, row: Vec<Value>) -> usize {
        let idx = self.len;
        self.push_rows(vec![row]);
        idx
    }

    /// 행 제거(번호 목록 · 순서 무관 · 중복 무시) — 세그먼트를 한 덩어리로 다시 짠다(삭제는 드물어 한 번 복사로 충분).
    pub fn remove_rows(&mut self, rows: &[usize]) {
        if rows.is_empty() {
            return;
        }
        let mut del: Vec<usize> = rows.to_vec();
        del.sort_unstable();
        del.dedup();
        let mut kept: Vec<Vec<Value>> = Vec::with_capacity(self.len.saturating_sub(del.len()));
        let mut di = 0;
        for (r, row) in self.rows().enumerate() {
            if di < del.len() && del[di] == r {
                di += 1;
                continue;
            }
            kept.push(row.to_vec());
        }
        self.segs.clear();
        self.starts.clear();
        self.len = 0;
        self.bytes = 0;
        self.push_rows(kept);
    }
}

impl RowSource for ResultData {
    fn ncols(&self) -> usize {
        self.columns.len()
    }
    fn column(&self, c: usize) -> &Column {
        &self.columns[c]
    }
    fn len(&self) -> usize {
        self.len
    }
    fn raw_row(&self, r: usize) -> &[Value] {
        self.row(r).unwrap_or(&[])
    }
}

/// 인덱스 투영 — 행 순서(정렬·선택 행) · 열 순서/부분집합. 원본을 건드리지 않고 복사도 없다. `None` = 원본 그대로.
#[derive(Clone, Copy, Debug)]
pub struct View<'a, S: RowSource + ?Sized> {
    src: &'a S,
    rows: Option<&'a [usize]>,
    cols: Option<&'a [usize]>,
}

impl<'a, S: RowSource + ?Sized> View<'a, S> {
    pub fn new(src: &'a S) -> Self {
        View {
            src,
            rows: None,
            cols: None,
        }
    }
    /// 행 순서(원본 행 번호의 목록 · 부분집합 가능).
    #[must_use]
    pub fn rows(mut self, order: &'a [usize]) -> Self {
        self.rows = Some(order);
        self
    }
    /// 열 순서(원본 열 번호의 목록 · 부분집합 가능).
    #[must_use]
    pub fn cols(mut self, order: &'a [usize]) -> Self {
        self.cols = Some(order);
        self
    }
    /// 뷰 행 `r`의 원본 행 번호.
    pub fn source_row(&self, r: usize) -> usize {
        self.rows.map_or(r, |o| o[r])
    }
}

impl<S: RowSource + ?Sized> RowSource for View<'_, S> {
    fn ncols(&self) -> usize {
        self.cols.map_or_else(|| self.src.ncols(), <[usize]>::len)
    }
    fn column(&self, c: usize) -> &Column {
        self.src.column(self.cols.map_or(c, |o| o[c]))
    }
    fn len(&self) -> usize {
        self.rows.map_or_else(|| self.src.len(), <[usize]>::len)
    }
    fn raw_row(&self, r: usize) -> &[Value] {
        self.src.raw_row(self.source_row(r))
    }
    fn col_index(&self, c: usize) -> usize {
        self.src.col_index(self.cols.map_or(c, |o| o[c]))
    }
}

/// 드라이버 오류.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DbError {
    pub code: Option<i64>,
    pub message: String,
    /// ★ 문장 내 오류 위치 = **드라이버에 보낸 문장(`ExecRequest.sql`) 기준 글자 인덱스(0부터)**(T-371 · 131차 win 10-19).
    ///   드라이버가 서버 값(PG = 1부터 글자 · Oracle = 바이트 · SQLite = 바이트 · SQL Server = 배치 줄 번호)을 이 단위로 맞춘다 ·
    ///   러너는 원문 문장 기준으로 다시 맞추고(`map_error_position`) · 호스트는 편집기 캐럿을 그 자리로 옮긴다(`editor.error_goto`).
    pub position: Option<usize>,
}

/// 바이트 오프셋 → 글자 인덱스(T-371 · 글자 경계가 아니면 그 글자 · 끝을 넘으면 글자 수).
#[must_use]
pub fn char_index_of_byte(s: &str, byte: usize) -> usize {
    s.char_indices()
        .take_while(|(b, c)| b + c.len_utf8() <= byte)
        .count()
}

/// ★ Oracle PL/SQL 컴파일 오류의 위치(11-19 · 사용자 "오류 유형별로 표시·이동"): 파스 오프셋이 없고 메시지에 `ORA-06550: line N, column M:`
/// (한국어 NLS = `줄 N, 열M:` → 언어와 무관하게 **첫 두 숫자**)으로 온다 → 보낸 문장의 글자 인덱스. 줄 = 1부터 · **열 = 1부터 세는
/// 바이트**(실서버 E2E: 한글 리터럴 3글자 뒤 31열이 37로 온다) → 그 줄 안에서 글자로 바꾼다. 줄이 문장 밖이면 `None`.
/// OCI·Thin 두 드라이버가 같이 쓴다.
#[must_use]
pub fn plsql_error_position(message: &str, sql: &str) -> Option<usize> {
    let rest = message.split("ORA-06550:").nth(1)?;
    let head = rest.lines().next().unwrap_or(rest);
    let mut nums = head
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty());
    let line: usize = nums.next()?.parse().ok()?;
    let col: usize = nums.next()?.parse().ok()?;
    let start = char_index_of_line(sql, line)?;
    let line_text: String = sql.chars().skip(start).take_while(|c| *c != '\n').collect();
    Some(start + char_index_of_byte(&line_text, col.saturating_sub(1)))
}

/// ★ DBMS_OUTPUT **묶음 회수** 블록(T-49 · 11-21 · Oracle 두 드라이버 공용): 종전 = `GET_LINE` 한 줄에 왕복 한 번(1,000줄 = 1,000왕복).
/// 이 블록은 서버에서 `GET_LINE`을 돌며 줄을 `<글자 수>:<글>` 꼴로 `:buf` 하나에 이어 붙여 **왕복 한 번에 여러 줄**을 준다
/// (컬렉션 바인드가 필요 없다 — 두 드라이버 crate 어디서나 되는 VARCHAR2 OUT 몇 개 + NUMBER OUT 하나).
///
/// `cap` = 그 드라이버가 VARCHAR2 OUT 하나로 받을 수 있는 **바이트** 수(OCI 32767 · 4000으로 내려간 클라이언트 4000 · Thin 16000 =
/// crate의 기본 OUT 폭 4000글자 × 4).
/// - `:buf` = 묶인 줄([`dbms_output_unpack`]) · 예산 = `cap / 4` 바이트(DB 문자셋 → 클라이언트 UTF-8로 늘어나도 OUT 폭 안).
/// - `:c1`‥`:cN`(N = [`dbms_output_carry_parts`]) = 예산에 들지 않아 **이미 꺼낸** 한 줄(되돌려 넣을 수 없다 → 따로 준다) —
///   `cap / 4` **글자**씩 나눠 싣는다(글자당 최대 4바이트라 조각마다 OUT 폭 안 · 이어 붙이면 원문). ★ 한 덩이로 실으면 Thin에서
///   16000바이트를 넘는 줄이 ORA-06502로 그 호출 전체(같이 꺼낸 줄 포함)를 잃었다(11-21 실서버 V2: 1,504줄 중 1,328줄).
///   조각 수 상한(9)을 넘는 글자는 잘린다 = 4000 폭 클라이언트의 9,000글자 초과분뿐.
/// - `:st` = 1 버퍼 끝 · 2 넘친 줄 있음(더 남았을 수 있다 → 다시 부른다). 빈 줄(NULL)은 `0:`으로 보존된다.
#[must_use]
pub fn dbms_output_batch_sql(cap: u32) -> String {
    let unit = (cap / 4).max(64);
    let mut carry = String::new();
    for i in 0..dbms_output_carry_parts(cap) {
        let from = i as u32 * unit + 1;
        carry.push_str(&format!(":c{} := SUBSTR(l, {from}, {unit}); ", i + 1));
    }
    format!(
        "DECLARE l VARCHAR2(32767); s INTEGER; b VARCHAR2(32767); r PLS_INTEGER := 1; \
         BEGIN \
           LOOP \
             DBMS_OUTPUT.GET_LINE(l, s); \
             EXIT WHEN s <> 0; \
             IF NVL(LENGTHB(b), 0) + NVL(LENGTHB(l), 0) + 8 > {unit} THEN \
               {carry}r := 2; EXIT; \
             END IF; \
             b := b || TO_CHAR(NVL(LENGTH(l), 0)) || ':' || l; \
           END LOOP; \
           :buf := b; :st := r; \
         END;"
    )
}

/// [`dbms_output_batch_sql`]이 넘친 줄을 싣는 OUT 조각 수(`:c1`‥) — 줄 상한 32767글자를 `cap / 4` 글자씩 · 최대 9.
#[must_use]
pub fn dbms_output_carry_parts(cap: u32) -> usize {
    let unit = (cap / 4).max(64);
    (32767u32.div_ceil(unit) as usize).min(9)
}

/// [`dbms_output_batch_sql`]의 `:buf` → 줄들(`<글자 수>:<글>` 반복 · 글자 수 = Oracle `LENGTH` = 코드포인트). 꼴이 어긋나면
/// (있을 수 없지만 문자셋 변환이 글자 수를 바꾼 경우) 남은 글을 한 줄로 내고 그친다 — 글을 버리지 않는다.
pub fn dbms_output_unpack(buf: &str, out: &mut Vec<String>) {
    let mut rest = buf;
    while !rest.is_empty() {
        let head = rest
            .find(':')
            .and_then(|c| Some((c, rest[..c].parse::<usize>().ok()?)));
        let Some((colon, n)) = head else {
            out.push(rest.to_string());
            return;
        };
        let body = &rest[colon + 1..];
        let end = body.char_indices().nth(n).map_or(body.len(), |(i, _)| i);
        out.push(body[..end].to_string());
        rest = &body[end..];
    }
}

/// ★ 닫지 않은 따옴표·주석이 **시작한 자리**(글자 인덱스 · T-495 · 11-20): Oracle Thin 드라이버는 닫지 않은 `'…` · `"…` ·
/// `q'[…` · `/* …`를 서버에 보내기 전에 스스로 거르는데(`parse error at position N in text …`), 그 N은 **문장 끝**(마지막 줄 안의
/// 바이트 열)이라 고칠 자리를 가리키지 못한다 → 같은 어휘 규칙으로 문장을 훑어 끝까지 닫히지 않은 토큰이 열린 자리를 준다.
/// 줄 주석(`--`) 안의 따옴표는 세지 않는다 · `''`는 닫고 다시 여는 것과 같아 따로 다루지 않는다. 전부 닫혀 있으면 `None`.
#[must_use]
pub fn unclosed_token_position(sql: &str) -> Option<usize> {
    let cs: Vec<char> = sql.chars().collect();
    let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$' || c == '#';
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        let next = cs.get(i + 1).copied();
        match c {
            '-' if next == Some('-') => {
                while i < cs.len() && cs[i] != '\n' {
                    i += 1;
                }
            }
            '/' if next == Some('*') => {
                let open = i;
                i += 2;
                loop {
                    match (cs.get(i), cs.get(i + 1)) {
                        (Some('*'), Some('/')) => {
                            i += 2;
                            break;
                        }
                        (Some(_), _) => i += 1,
                        (None, _) => return Some(open),
                    }
                }
            }
            // q'[…]' · Q'!…!' · nq'…' — 앞 글자가 이름의 일부면(`seq'`) 보통 문자열이다.
            'q' | 'Q'
                if next == Some('\'')
                    && cs.get(i + 2).is_some()
                    && (i == 0
                        || !ident(cs[i - 1])
                        || (matches!(cs[i - 1], 'n' | 'N') && (i < 2 || !ident(cs[i - 2])))) =>
            {
                let open = i;
                let close = match cs[i + 2] {
                    '[' => ']',
                    '{' => '}',
                    '(' => ')',
                    '<' => '>',
                    d => d,
                };
                i += 3;
                loop {
                    match (cs.get(i), cs.get(i + 1)) {
                        (Some(a), Some('\'')) if *a == close => {
                            i += 2;
                            break;
                        }
                        (Some(_), _) => i += 1,
                        (None, _) => return Some(open),
                    }
                }
            }
            '\'' | '"' => {
                let open = i;
                i += 1;
                loop {
                    match cs.get(i) {
                        Some(a) if *a == c => {
                            i += 1;
                            break;
                        }
                        Some(_) => i += 1,
                        None => return Some(open),
                    }
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// 1부터 세는 줄 번호 → 그 줄 첫 글자의 글자 인덱스(T-371 · 줄 수를 넘으면 `None`).
#[must_use]
pub fn char_index_of_line(s: &str, line1: usize) -> Option<usize> {
    if line1 == 0 {
        return None;
    }
    let mut line = 1usize;
    let mut idx = 0usize;
    for ch in s.chars() {
        if line == line1 {
            return Some(idx);
        }
        if ch == '\n' {
            line += 1;
        }
        idx += 1;
    }
    (line == line1).then_some(idx)
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(c) => write!(f, "[{c}] {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for DbError {}

/// 세션 포트 — 드라이버 크레이트가 구현한다. 엔진은 이 트레이트만 안다.
/// 서버 메시지 실시간 싱크(드라이버 스레드에서 불린다 — 호스트는 채널로 넘겨 UI/stdout에).
pub type MessageSink = std::sync::Arc<dyn Fn(String) + Send + Sync>;

/// ★ 실행 취소 핸들(T-108 · docs/44 §4) — 워커가 실행에 갇혀 있는 동안 **다른 스레드**(UI)에서 부른다.
/// 드라이버가 지원할 때만 있다: SQLite `InterruptHandle` · PostgreSQL `CancelToken` · Oracle `break_execution` · SQL Server 없음.
pub trait CancelHandle: Send + Sync {
    fn cancel(&self) -> Result<(), DbError>;
    /// 취소가 **세션을 끊는** 방식인가(SQL Server = 소켓 종료 · 열린 트랜잭션은 서버가 롤백 · 다음 실행 때 재접속).
    fn drops_session(&self) -> bool {
        false
    }
}

/// ★ 드라이버가 직접 내는 카탈로그 표 한 줄(T-383 2차 · ODBC `SQLTables`): `kind` = 드라이버 표기 그대로(`TABLE` · `VIEW` ·
/// `SYSTEM TABLE` …). information_schema가 없는 곳(Access · Excel · 일부 벤더 드라이버)의 탐색기 원천.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CatalogTable {
    pub catalog: String,
    pub schema: String,
    pub name: String,
    pub kind: String,
}

/// ★ 드라이버가 직접 내는 컬럼 한 줄(ODBC `SQLColumns`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CatalogColumn {
    pub name: String,
    /// 드라이버 타입 이름(`varchar` · `int` · `DECIMAL` …).
    pub type_name: String,
    pub size: Option<i64>,
    pub decimal_digits: Option<i64>,
    /// `None` = 드라이버가 모른다.
    pub nullable: Option<bool>,
    pub position: i64,
    pub default: String,
}

pub trait Session {
    fn dialect(&self) -> Dialect;
    /// ★ 능력표(T-152 · 포트): 엔진·러너는 방언이 아니라 이것을 묻는다. 기본 = 내장 방언의 표([`Caps::of`]) — 확장 드라이버·ODBC
    /// 뒤의 DBMS처럼 방언 표와 다른 능력을 가진 세션은 덮어쓴다.
    fn caps(&self) -> Caps {
        Caps::of(self.dialect())
    }
    /// 드라이버 이름(표시용 · 영어) — 같은 방언에 드라이버가 둘일 때 구별한다(Oracle = "Oracle (OCI)" / "Oracle Thin").
    /// 기본 = 방언 이름.
    fn driver_name(&self) -> String {
        self.dialect().to_string()
    }
    /// ★ 이 드라이버의 제약 목록([`DriverLimit`] · docs/110 §6) — 접속 직후 호스트가 한 번 안내한다. 기본 = 없음.
    fn limits(&self) -> &'static [DriverLimit] {
        &[]
    }
    /// 실행 취소 핸들 — 지원하지 않으면 `None`(호스트는 전체 조회 배치 경계에서만 멈춘다).
    fn cancel_handle(&self) -> Option<std::sync::Arc<dyn CancelHandle>> {
        None
    }
    fn execute(&mut self, req: &ExecRequest) -> Result<ExecResult, DbError>;
    /// 서버 커서를 1회 소비해 결과 집합으로(REFCURSOR `PRINT`).
    fn fetch_cursor(&mut self, cursor: CursorId) -> Result<ResultSet, DbError>;
    /// ★ 서버 커서(REFCURSOR)의 **첫 `max`행만**(0 = 전부) 읽고, 남은 행이 있으면 세션의 열린 커서로 남겨 핸들을 돌려준다
    /// (T-202 · docs/43 §3-3 — 이어 받기는 [`Self::fetch_next`] · 커서는 세션당 1개라 앞 커서는 대체). 기본 = 전부 읽고 핸들 없음.
    fn fetch_cursor_page(
        &mut self,
        cursor: CursorId,
        max: usize,
    ) -> Result<(ResultSet, Option<CursorHandle>), DbError> {
        let _ = max;
        self.fetch_cursor(cursor).map(|rs| (rs, None))
    }
    fn commit(&mut self) -> Result<(), DbError>;
    fn rollback(&mut self) -> Result<(), DbError>;
    /// 세션 옵션(`serveroutput` = on/off · `fetch_size` = n …). 모르는 옵션은 무시한다.
    fn set_option(&mut self, name: &str, value: &str) -> Result<(), DbError> {
        let _ = (name, value);
        Ok(())
    }
    /// ★ 서버 메시지 실시간 싱크(사용자 09-15 "실행 중 로그") — 설정되면 드라이버는 `PRINT`/`RAISERROR … WITH NOWAIT`(SQL Server) ·
    /// `RAISE NOTICE`(PostgreSQL)를 **도착 즉시** 싱크로 보내고 `ExecResult::messages`에는 넣지 않는다. 없으면 실행 끝에 messages로.
    /// Oracle `DBMS_OUTPUT`은 호출이 끝나야 읽히므로(서버 제약) 항상 실행 뒤 messages — 실시간은 로그 테이블/V$SESSION 폴링(docs/32).
    fn set_message_sink(&mut self, sink: Option<MessageSink>) {
        let _ = sink;
    }
    /// 접속 설명(상태줄).
    fn describe(&self) -> String {
        self.dialect().to_string()
    }
    /// 서버 커서 유지가 되는가(docs/43 §3-3). `false`면 호스트가 OFFSET 재질의로 폴백하고 [`ExecResult::pending`]은 늘 `None`.
    fn cursor_supported(&self) -> bool {
        false
    }
    /// 열린 커서에서 다음 `max`행(0 = 끝까지) — `(결과, 더 있음)`. `더 있음 = false`면 드라이버가 커서를 닫은 뒤다.
    /// 옛 핸들(닫힘·교체)이면 `Err`.
    fn fetch_next(&mut self, h: CursorHandle, max: usize) -> Result<(ResultSet, bool), DbError> {
        let _ = max;
        Err(DbError {
            code: None,
            message: format!("cursor #{} is not open", h.0),
            position: None,
        })
    }
    /// 커서를 닫는다(이미 닫혔으면 무시). 새 실행·커밋·롤백·접속 해제 때 호스트/드라이버가 부른다.
    fn close_cursor(&mut self, h: CursorHandle) -> Result<(), DbError> {
        let _ = h;
        Ok(())
    }
    /// 세션이 살아 있다고 **드라이버가 아는가** — 서버 왕복 없이(docs/53 §2): 마지막 네트워크 결과 · 소켓 FIN/RST 인지.
    /// `false`면 끊긴 것이 확실하다 · `true`는 "아직 모른다"일 수 있다(반쯤 열린 소켓). 기본 = 모른다(true).
    fn is_alive(&self) -> bool {
        true
    }

    /// ★ 호출 상한(docs/107 D-265 · T-313 ①): 서버 호출 하나가 이 시간을 넘으면 드라이버가 끊는다 — 죽은 소켓에 보낸 호출이
    ///   OS 재전송 한도(분)까지 막히지 않게. 기본 = 지원 없음(아무 일도 안 함). 메타 세션이 `explorer.timeout`으로 건다(Oracle).
    fn set_call_timeout(&mut self, _timeout: Option<std::time::Duration>) {}

    /// ★ 대량 적재 싱크(docs/89 · T-236): `table`의 `cols`(이름 · `types` = 결과 타입 이름 · 같은 길이)에 행을 넣을 드라이버 최속 경로.
    /// 기본 = 없음(`Err`) → 러너는 다중 행 `INSERT` 폴백. 싱크는 이 세션을 빌리고 트랜잭션도 스스로 다룬다.
    fn bulk_begin<'a>(
        &'a mut self,
        table: &str,
        cols: &[String],
        types: &[String],
        opts: &bulk::BulkOpts,
    ) -> Result<Box<dyn bulk::BulkSink + 'a>, DbError> {
        let _ = (table, cols, types, opts);
        Err(bulk::unsupported())
    }

    /// ★ 드라이버 카탈로그 — 표 목록(T-383 2차 · ODBC `SQLTables`): `schema` = 없으면 전부. 기본 = `None`(카탈로그 크레이트가
    /// 방언 SQL로 조회). `Some`이면 그 목록이 원천이다(Access·Excel처럼 information_schema가 없는 곳).
    fn catalog_tables(
        &mut self,
        schema: Option<&str>,
    ) -> Result<Option<Vec<CatalogTable>>, DbError> {
        let _ = schema;
        Ok(None)
    }

    /// ★ 드라이버 카탈로그 — 한 표의 컬럼(ODBC `SQLColumns`). 기본 = `None`.
    fn catalog_columns(
        &mut self,
        schema: Option<&str>,
        table: &str,
    ) -> Result<Option<Vec<CatalogColumn>>, DbError> {
        let _ = (schema, table);
        Ok(None)
    }

    /// ★ 서버 형식화 추출(docs/89 §1-2 · B-3): `sql`의 결과를 서버가 CSV(`csv` = 헤더 포함) 또는 탭 텍스트로 만들어 `out`에
    /// 그대로 흘린다(PG `COPY … TO STDOUT`). 돌려주는 값 = 행 수. 기본 = 없음(`Err`) → 호출자는 일반 페치+렌더로.
    fn copy_out(
        &mut self,
        sql: &str,
        csv: bool,
        out: &mut dyn std::io::Write,
    ) -> Result<u64, DbError> {
        let _ = (sql, csv, out);
        Err(bulk::unsupported())
    }
}

pub mod bulk;
pub use bulk::{BulkLoad, BulkOpts, BulkSink};
pub mod alias;
pub mod caps;
pub mod filterq;
pub mod hangul;
pub mod secret;
pub use caps::{CallSignature, Caps, CursorOut, ExecForm, IdentFold, Marker, OutValues};
pub use secret::Secret;
pub mod dberr;
pub use dberr::{classify, native_code, Classified, ErrorClass};
pub mod ddl;
pub use ddl::{ddl_target, DdlKind, DdlTarget, DdlVerb};
pub mod savequeue;
pub use savequeue::SaveQueue;
pub mod reserved; // ★ T-325 방언별 예약어 표(의존 0)
#[doc(hidden)]
pub mod testpath; // 시험용 임시 경로 가드(T-465 · D-445) — 의존 0(std만)

#[cfg(test)]
mod tests {
    use super::*;

    /// 바이트 추정은 **가법적**(121차 win · 워커 전체 조회 진행 보고가 조각마다 더해 쓴다): 조각들의 `approx_bytes` 합 = 이어 붙인
    /// 전체의 `approx_bytes`. 바깥 벡터 머리(`size_of_val`)는 항목 수 기준이라 조각 경계에서 빠지거나 겹치지 않는다.
    #[test]
    fn approx_bytes_is_additive_over_chunks() {
        let rs = |rows: Vec<Vec<Value>>| ResultSet {
            columns: vec![],
            rows,
        };
        let a = rs(vec![
            vec![Value::Int(1), Value::Str("ab".repeat(7))],
            vec![Value::Null, Value::Bytes(vec![0u8; 33])],
        ]);
        let b = rs(vec![vec![
            Value::Decimal("12.5".into()),
            Value::Str(String::new()),
        ]]);
        let c = rs(vec![]);
        let mut whole = rs(Vec::new());
        whole.rows.extend(a.rows.iter().cloned());
        whole.rows.extend(b.rows.iter().cloned());
        whole.rows.extend(c.rows.iter().cloned());
        assert_eq!(
            a.approx_bytes() + b.approx_bytes() + c.approx_bytes(),
            whole.approx_bytes()
        );
        assert_eq!(c.approx_bytes(), 0, "빈 조각 = 0");
    }

    /// 행 단위 교체·추가·제거(87 §12-4 · T-230) — 세그먼트 경계를 넘어 번호가 맞고, 공유 세그먼트는 그쪽만 복사된다.
    #[test]
    fn result_data_set_push_remove_rows() {
        let col = |n: &str| Column {
            name: n.into(),
            type_name: String::new(),
        };
        let mut d = ResultData::new(ResultSet {
            columns: vec![col("a")],
            rows: vec![vec![Value::Int(0)], vec![Value::Int(1)]],
        });
        d.push(ResultSet {
            columns: vec![],
            rows: vec![vec![Value::Int(2)], vec![Value::Int(3)]],
        });
        let shared = Arc::clone(&d.segs[1]);
        assert!(d.set_row(2, vec![Value::Int(20)]));
        assert_eq!(d.row(2), Some(&[Value::Int(20)][..]));
        assert_eq!(
            shared[0],
            vec![Value::Int(2)],
            "공유 중이던 세그먼트는 옛 값 그대로(복사됨)"
        );
        assert!(!d.set_row(9, vec![Value::Null]));
        assert_eq!(d.push_row(vec![Value::Int(4)]), 4);
        assert_eq!(d.len(), 5);
        d.remove_rows(&[3, 0, 3]);
        assert_eq!(
            d.rows().map(|r| r[0].clone()).collect::<Vec<_>>(),
            vec![Value::Int(1), Value::Int(20), Value::Int(4)]
        );
        assert_eq!(d.segments(), 1);
        assert_eq!(d.len(), 3);
        assert!(d.approx_bytes() > 0);
    }

    /// docs/44 §5: 분류 · 주석 건너뜀 · 심각도 순서 · TRUNCATE/DDL 방언 규칙.
    #[test]
    fn tx_control_and_locking_read() {
        assert_eq!(TxControl::of_sql("begin"), TxControl::Begin);
        assert_eq!(
            TxControl::of_sql("-- c\nBEGIN TRANSACTION;"),
            TxControl::Begin
        );
        assert_eq!(TxControl::of_sql("START TRANSACTION"), TxControl::Begin);
        assert_eq!(
            TxControl::of_sql("set transaction isolation level serializable"),
            TxControl::Begin
        );
        assert_eq!(TxControl::of_sql("SAVEPOINT a"), TxControl::Begin);
        assert_eq!(
            TxControl::of_sql("LOCK TABLE t IN EXCLUSIVE MODE"),
            TxControl::Begin
        );
        assert_eq!(
            TxControl::of_sql("BEGIN dbms_output.put_line('x'); END;"),
            TxControl::None,
            "PL/SQL 블록"
        );
        assert_eq!(TxControl::of_sql("commit"), TxControl::End);
        assert_eq!(TxControl::of_sql("ROLLBACK;"), TxControl::End);
        assert_eq!(TxControl::of_sql("rollback to a"), TxControl::None);
        assert_eq!(TxControl::of_sql("END"), TxControl::End);
        assert_eq!(TxControl::of_sql("select 1"), TxControl::None);
        assert!(is_locking_read("select * from t\n  for update nowait"));
        assert!(is_locking_read("SELECT * FROM t WITH (UPDLOCK, ROWLOCK)"));
        assert!(is_locking_read("select 1 from t lock in share mode"));
        assert!(!is_locking_read("select * from t where a = 1"));
    }

    /// ★ D-434: 방언을 아는 분류 — DuckDB·ClickHouse `FROM t` · PG `TABLE t` = 조회 · 같은 글이 Oracle·방언 없음이면 종전(`FROM` = Other ·
    /// `TABLE` = 공통 Read).
    #[test]
    fn tx_class_query_heads_by_dialect() {
        use Dialect::{Clickhouse, Duckdb, Oracle, Postgres};
        assert_eq!(TxClass::of_sql_in("from t", Some(Duckdb)), TxClass::Read);
        assert_eq!(
            TxClass::of_sql_in("-- c\nFROM t SELECT a", Some(Clickhouse)),
            TxClass::Read
        );
        assert_eq!(TxClass::of_sql_in("from t", Some(Oracle)), TxClass::Other);
        assert_eq!(TxClass::of_sql_in("from t", None), TxClass::Other);
        assert_eq!(TxClass::of_sql_in("table t", Some(Postgres)), TxClass::Read);
        assert_eq!(
            TxClass::of_sql_in("update t set a = 1", Some(Duckdb)),
            TxClass::Update,
            "조회 머리가 아니면 종전 분류"
        );
        assert!(is_query_head(Duckdb, "from") && !is_query_head(Duckdb, "select"));
    }

    #[test]
    fn tx_class_and_dialect_rules() {
        assert_eq!(
            TxClass::of_sql("  -- 주석\n/* c */ select 1"),
            TxClass::Read
        );
        assert_eq!(
            TxClass::of_sql("WITH x AS (SELECT 1) SELECT * FROM x"),
            TxClass::Read
        );
        assert_eq!(TxClass::of_sql("insert into t values (1)"), TxClass::Insert);
        // ★ 조회 머리로 시작하는 쓰기(T-567): 새 표를 만드는 `SELECT … INTO` · `WITH` 뒤의 DML · 데이터를 바꾸는 CTE.
        for (sql, want) in [
            ("SELECT TOP 3 id INTO NSQLT_X FROM sys.all_objects", TxClass::DdlCreate),
            ("select a, b\n  into [dbo].[t2]\n  from t", TxClass::DdlCreate),
            ("SELECT * INTO #tmp FROM t", TxClass::DdlCreate),
            ("SELECT * INTO \"New T\" FROM t", TxClass::DdlCreate),
            ("WITH x AS (SELECT 1 a) SELECT a INTO t3 FROM x", TxClass::DdlCreate),
            ("SELECT a INTO OUTFILE '/tmp/x' FROM t", TxClass::DdlCreate),
            ("WITH x AS (SELECT 1 a) INSERT INTO t SELECT a FROM x", TxClass::Insert),
            ("WITH x AS (SELECT 1 a) UPDATE t SET a = 1", TxClass::Update),
            ("WITH x AS (SELECT 1 a)\nDELETE FROM t WHERE a IN (SELECT a FROM x)", TxClass::Delete),
            ("WITH x AS (SELECT 1 a) MERGE INTO t USING x ON (1=1) WHEN MATCHED THEN UPDATE SET a = 1", TxClass::Update),
            ("WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d", TxClass::Delete),
            ("WITH i AS ( /* c */ INSERT INTO t VALUES (1) RETURNING a) SELECT a FROM i", TxClass::Insert),
            // 변수 대입 · 글/주석/식별자 속 낱말 · 잠금 조회는 조회 그대로.
            ("SELECT 10 INTO :v", TxClass::Read),
            ("SELECT a, b INTO :A, :B FROM t WHERE a = 2", TxClass::Read),
            ("SELECT a INTO @v FROM t", TxClass::Read),
            ("SELECT 'x INTO t' AS s, [into] FROM t -- into t9", TxClass::Read),
            ("SELECT a /* INTO t */ FROM t", TxClass::Read),
            ("SELECT * FROM t WHERE a = 1 FOR UPDATE", TxClass::Read),
            ("SELECT * FROM (SELECT a FROM t) x WHERE a IN (SELECT 1)", TxClass::Read),
            ("WITH x AS (SELECT 'delete' AS d) SELECT * FROM x", TxClass::Read),
            ("SELECT (SELECT COUNT(*) FROM t) AS n", TxClass::Read),
            // EXPLAIN: ANALYZE가 있으면 실행한다 → 대상 문장의 분류 · 없으면 계획만(조회).
            ("EXPLAIN ANALYZE DELETE FROM t", TxClass::Delete),
            ("explain (analyze, buffers) update t set a = 1", TxClass::Update),
            ("EXPLAIN ANALYZE WITH x AS (SELECT 1) INSERT INTO t SELECT * FROM x", TxClass::Insert),
            ("EXPLAIN ANALYZE SELECT * FROM t", TxClass::Read),
            ("EXPLAIN DELETE FROM t", TxClass::Read),
            ("EXPLAIN PLAN FOR UPDATE t SET a = 1", TxClass::Read),
            ("EXPLAIN (FORMAT JSON) SELECT 1", TxClass::Read),
        ] {
            assert_eq!(TxClass::of_sql(sql), want, "{sql}");
        }
        assert_eq!(
            TxClass::of_sql("MERGE INTO t USING s ON (1=1)"),
            TxClass::Update
        );
        assert_eq!(TxClass::of_sql("delete from t"), TxClass::Delete);
        assert_eq!(TxClass::of_sql("TRUNCATE TABLE t"), TxClass::Truncate);
        assert_eq!(TxClass::of_sql("drop view v"), TxClass::DdlDrop);
        assert_eq!(
            TxClass::of_sql("create or replace package p as end;"),
            TxClass::DdlCreate
        );
        assert_eq!(TxClass::of_sql("BEGIN NULL; END;"), TxClass::Other);
        assert_eq!(TxClass::of_sql(""), TxClass::None);
        assert!(TxClass::DdlDrop.severity() > TxClass::Delete.severity());
        assert!(TxClass::Delete.severity() > TxClass::Update.severity());
        assert!(TxClass::Update.severity() > TxClass::Insert.severity());
        assert!(TxClass::Insert.severity() > TxClass::DdlCreate.severity());
        assert!(TxClass::DdlCreate.severity() > TxClass::Read.severity());
        assert!(
            !Dialect::Oracle.truncate_transactional() && !Dialect::Mysql.truncate_transactional()
        );
        assert!(
            Dialect::Postgres.truncate_transactional() && Dialect::Mssql.truncate_transactional()
        );
        assert!(Dialect::Oracle.implicit_commit("truncate table t"));
        assert!(!Dialect::Postgres.implicit_commit("truncate table t"));
        assert!(Dialect::Mysql.implicit_commit("CREATE TABLE t(a int)"));
        assert!(!Dialect::Sqlite.implicit_commit("CREATE TABLE t(a int)"));
    }

    fn col(n: &str) -> Column {
        Column {
            name: n.into(),
            type_name: String::new(),
        }
    }

    /// 세그먼트 덧붙이기 = 복사 0(Arc 공유) · 행 번호는 세그먼트 경계를 넘어 이어진다 · 바이트는 누적.
    #[test]
    fn result_data_segments_index_across_pages() {
        let mut d = ResultData::new(ResultSet {
            columns: vec![col("a"), col("b")],
            rows: vec![vec![Value::Int(1), Value::Str("x".into())]],
        });
        d.push(ResultSet {
            columns: vec![],
            rows: vec![
                vec![Value::Int(2), Value::Null],
                vec![Value::Int(3), Value::Str("z".into())],
            ],
        });
        d.push(ResultSet::default()); // 빈 페이지는 세그먼트를 만들지 않는다.
        assert_eq!((d.len(), d.segments(), d.ncols()), (3, 2, 2));
        assert_eq!(d.row(0).unwrap()[0], Value::Int(1));
        assert_eq!(d.row(1).unwrap()[0], Value::Int(2));
        assert_eq!(d.row(2).unwrap()[1], Value::Str("z".into()));
        assert!(d.row(3).is_none());
        assert_eq!(d.rows().count(), 3);
        assert!(d.approx_bytes() > 0);
        let shared = d.clone();
        assert_eq!(shared.len(), 3);
        // 세그먼트 Arc가 공유된다(복사 0).
        assert!(Arc::ptr_eq(&d.segs[0], &shared.segs[0]));
    }

    /// 뷰 = 행·열 인덱스 투영 — 정렬(행 순서)·열 이동·부분집합을 복사 없이, 뷰 위의 뷰도 합성된다.
    #[test]
    fn view_projects_rows_and_cols_without_copy() {
        let rs = ResultSet {
            columns: vec![col("a"), col("b"), col("c")],
            rows: vec![
                vec![Value::Int(1), Value::Int(10), Value::Int(100)],
                vec![Value::Int(2), Value::Int(20), Value::Int(200)],
                vec![Value::Int(3), Value::Int(30), Value::Int(300)],
            ],
        };
        let order = [2usize, 0];
        let cols = [2usize, 0];
        let v = View::new(&rs).rows(&order).cols(&cols);
        assert_eq!((v.len(), v.ncols()), (2, 2));
        assert_eq!(v.column(0).name, "c");
        assert_eq!(v.cell(0, 0), &Value::Int(300));
        assert_eq!(v.cell(1, 1), &Value::Int(1));
        let got: Vec<&Value> = v.cells(0).collect();
        assert_eq!(got, vec![&Value::Int(300), &Value::Int(3)]);
        assert_eq!(v.col_names(), vec!["c", "a"]);
        // 뷰 위의 뷰: 열을 다시 뒤집으면 원래 (a, c) 순서.
        let flip = [1usize, 0];
        let vv = View::new(&v).cols(&flip);
        assert_eq!(vv.col_names(), vec!["a", "c"]);
        assert_eq!(vv.cell(0, 0), &Value::Int(3));
        // 없는 열은 NULL(패닉 없음).
        let wide = [5usize];
        let bad = View::new(&rs).cols(&wide);
        assert_eq!(bad.cell(0, 0), &Value::Null);
    }

    #[test]
    fn dialect_names_round_trip() {
        for d in [
            Dialect::Oracle,
            Dialect::Mssql,
            Dialect::Postgres,
            Dialect::Mysql,
            Dialect::Sqlite,
            Dialect::Odbc,
        ] {
            assert_eq!(Dialect::from_name(&d.to_string()), Some(d));
        }
        assert_eq!(Dialect::from_name("Tibero"), Some(Dialect::Odbc));
        assert_eq!(Dialect::from_name("nope"), None);
    }

    #[test]
    fn var_type_parse_variants() {
        assert_eq!(VarType::parse("NUMBER"), Some(VarType::Number));
        assert_eq!(VarType::parse("varchar2(30)"), Some(VarType::Varchar2(30)));
        assert_eq!(
            VarType::parse("VARCHAR2(30 CHAR)"),
            Some(VarType::Varchar2(30))
        );
        assert_eq!(VarType::parse("VARCHAR2"), Some(VarType::Varchar2(4000)));
        assert_eq!(VarType::parse("REFCURSOR"), Some(VarType::RefCursor));
        assert_eq!(VarType::parse("CHAR"), Some(VarType::Char(1)));
        assert_eq!(VarType::parse("BLOB"), None);
    }

    #[test]
    fn literals_escape_and_prefix() {
        assert_eq!(
            Value::Str("it's".into()).to_sql_literal(Dialect::Oracle),
            "'it''s'"
        );
        assert_eq!(
            Value::Str("x".into()).to_sql_literal(Dialect::Mssql),
            "N'x'"
        );
        assert_eq!(
            Value::Bytes(vec![0xAB, 1]).to_sql_literal(Dialect::Mssql),
            "0xAB01"
        );
        assert_eq!(Value::Null.to_sql_literal(Dialect::Postgres), "NULL");
        assert_eq!(
            Value::Decimal("12345678901234567890.5".into()).to_sql_literal(Dialect::Oracle),
            "12345678901234567890.5"
        );
    }

    #[test]
    fn tsql_types() {
        assert_eq!(VarType::Varchar2(30).tsql_type(), "NVARCHAR(30)");
        assert_eq!(VarType::Varchar2(8000).tsql_type(), "NVARCHAR(MAX)");
        assert_eq!(VarType::Number.tsql_type(), "DECIMAL(38,10)");
    }

    /// 단위 승격 · 10 미만 소수 1자리 · `.0` 제거 · 반올림 승격(사용자 09-30).
    #[test]
    fn fmt_size_escalates() {
        use super::fmt_size;
        assert_eq!(fmt_size(0), "0B");
        assert_eq!(fmt_size(999), "999B");
        assert_eq!(fmt_size(1536), "2K");
        assert_eq!(fmt_size(10_243 << 20), "10G");
        assert_eq!(fmt_size((1.1 * (1u64 << 30) as f64) as u64), "1G");
        assert_eq!(fmt_size((1.9 * (1u64 << 30) as f64) as u64), "2G");
        assert_eq!(fmt_size(1 << 30), "1G");
        assert_eq!(fmt_size(123 << 20), "123M");
        assert_eq!(fmt_size((1023.6 * (1u64 << 20) as f64) as u64), "1G");
        assert_eq!(super::size_unit(999), 0);
        assert_eq!(super::size_unit(1536), 1);
        assert_eq!(super::size_unit(10_243 << 20), 3);
        assert_eq!(super::size_unit((1023.6 * (1u64 << 20) as f64) as u64), 3);
        assert_eq!(super::group_digits(0), "0");
        assert_eq!(super::group_digits(999), "999");
        assert_eq!(super::group_digits(2_043_543_552), "2,043,543,552");
    }
}

#[cfg(test)]
mod errpos_tests {
    use super::*;

    #[test]
    fn byte_to_char_index_counts_multibyte_once() {
        let s = "SELECT 가나 FROM t";
        assert_eq!(char_index_of_byte(s, 0), 0);
        assert_eq!(char_index_of_byte(s, 7), 7, "ASCII 구간 = 그대로");
        assert_eq!(
            char_index_of_byte(s, 13),
            9,
            "한글 2자(6바이트) 뒤 = 글자 9"
        );
        assert_eq!(char_index_of_byte(s, 8), 7, "글자 중간 바이트 = 그 글자");
        assert_eq!(
            char_index_of_byte(s, 999),
            s.chars().count(),
            "끝 넘김 = 글자 수"
        );
    }

    #[test]
    fn line_to_char_index_is_line_start() {
        let s = "a\n가나\n\nd";
        assert_eq!(char_index_of_line(s, 1), Some(0));
        assert_eq!(char_index_of_line(s, 2), Some(2));
        assert_eq!(char_index_of_line(s, 3), Some(5));
        assert_eq!(char_index_of_line(s, 4), Some(6));
        assert_eq!(char_index_of_line(s, 5), None, "줄 수 초과");
        assert_eq!(char_index_of_line(s, 0), None);
        assert_eq!(char_index_of_line("x\n", 2), Some(2), "끝 개행 뒤 빈 줄");
    }
}

#[cfg(test)]
mod plsql_errpos_tests {
    use super::plsql_error_position;

    /// ★ T-49: 묶음 풀기 — 빈 줄 보존 · 글 안의 `:`·숫자 · 한글(글자 수 기준) · 꼴이 어긋나면 남은 글을 한 줄로.
    #[test]
    fn dbms_output_batch_unpacks_lines() {
        use super::{dbms_output_batch_sql, dbms_output_unpack};
        let un = |s: &str| {
            let mut v = Vec::new();
            dbms_output_unpack(s, &mut v);
            v
        };
        assert_eq!(un(""), Vec::<String>::new());
        assert_eq!(un("2:ab0:3:12:"), vec!["ab", "", "12:"]);
        assert_eq!(un("3:가나다5:a:1:b"), vec!["가나다", "a:1:b"]);
        // 글자 수가 남은 글보다 크면 끝까지 · 머리가 숫자가 아니면 남은 글 그대로.
        assert_eq!(un("9:abc"), vec!["abc"]);
        assert_eq!(un("1:xoops"), vec!["x", "oops"]);
        // 예산 = 폭의 1/4(문자셋 변환 여유) · 넘는 줄은 폭의 1/4 글자씩 조각으로(:c1‥ · 줄 상한 32767글자를 덮는다 · 최대 9).
        use super::dbms_output_carry_parts as parts;
        let sql = dbms_output_batch_sql(32767);
        assert_eq!(parts(32767), 5);
        assert!(sql.contains("> 8191 THEN") && sql.contains(":c5 := SUBSTR(l, 32765, 8191);"));
        assert!(!sql.contains(":c6"));
        // OCI 어댑터가 쓰는 폭(8000글자 정적 바인드 = 32000) — 조각 5개가 줄 상한을 덮는다.
        let sql = dbms_output_batch_sql(32000);
        assert_eq!(parts(32000), 5);
        assert!(sql.contains("> 8000 THEN") && sql.contains(":c5 := SUBSTR(l, 32001, 8000);"));
        let sql = dbms_output_batch_sql(16000);
        assert_eq!(parts(16000), 9);
        assert!(sql.contains("> 4000 THEN") && sql.contains(":c9 := SUBSTR(l, 32001, 4000);"));
        let sql = dbms_output_batch_sql(4000);
        assert_eq!(parts(4000), 9);
        assert!(sql.contains("> 1000 THEN") && sql.contains(":c1 := SUBSTR(l, 1, 1000);"));
        assert!(sql.contains(":buf") && sql.contains(":st") && !sql.contains(":carry"));
    }

    /// ★ T-495: 닫지 않은 토큰이 **열린 자리**를 준다(문장 끝이 아니라) — 뒤 문장까지 삼킨 글에서도 · 한글 뒤에서도 글자 인덱스.
    #[test]
    fn unclosed_token_points_at_its_opener() {
        use super::unclosed_token_position as pos;
        let at = |sql: &str| pos(sql).map(|p| sql.chars().skip(p).take(6).collect::<String>());
        // 닫지 않은 문자열 — 분할기가 뒤 문장까지 삼켰다(E2E T8 꼴).
        let sql = "SELECT '가나' a, 'oops FROM dual;\nSELECT 2 FROM dual";
        assert_eq!(at(sql).as_deref(), Some("'oops "));
        // 전부 닫힘 · `''` 이스케이프 · 줄 주석 안의 따옴표 · 닫힌 블록 주석.
        assert_eq!(
            pos("SELECT 'it''s', \"Q\" FROM t -- don't\n WHERE a = 'x' /* ' */"),
            None
        );
        // 블록 주석 · 큰따옴표 식별자 · q-문자열(짝 괄호 · 같은 글자 · N 접두).
        assert_eq!(at("SELECT 1 /* open\nFROM dual").as_deref(), Some("/* ope"));
        assert_eq!(at("SELECT \"Col FROM t").as_deref(), Some("\"Col F"));
        assert_eq!(at("SELECT q'[a'b] FROM t").as_deref(), Some("q'[a'b"));
        assert_eq!(pos("SELECT q'[a'b]', Q'!x'y!', nq'<z>' FROM t"), None);
        assert_eq!(at("SELECT nq'<z> FROM t").as_deref(), Some("q'<z> "));
        // 이름 끝의 q는 q-문자열이 아니다(`seq'…'` = 이름 + 보통 문자열).
        assert_eq!(pos("SELECT seq'a' FROM t"), None);
        assert_eq!(at("SELECT seq'a FROM t").as_deref(), Some("'a FRO"));
        // q-문자열 안의 주석 표시는 주석이 아니다 · 주석 안의 q'도 아니다.
        assert_eq!(pos("SELECT q'[--]' FROM t"), None);
        assert_eq!(pos("SELECT 1 -- q'[\nFROM t"), None);
        assert_eq!(pos(""), None);
    }

    #[test]
    fn ora_06550_line_and_byte_column_map_to_char_index() {
        let sql = "BEGIN\n  v := '가나다'; no_such_proc(1);\n  other(2);\nEND;";
        let at = |p: usize, n: usize| sql.chars().skip(p).take(n).collect::<String>();
        // 줄 2 · 한글 3글자(9바이트) 뒤 = 글자 열 15 · 바이트 열 21.
        let msg = "ORA-06550: line 2, column 21:\nPLS-00201: identifier 'NO_SUCH_PROC' must be declared\nORA-06550: line 2, column 21:\nPL/SQL: Statement ignored";
        let p = plsql_error_position(msg, sql).expect("pos");
        assert_eq!(at(p, 12), "no_such_proc");
        // 한국어 메시지(숫자만 읽는다 · `열3`처럼 붙어 있어도).
        let ko = "ORA-06550: 줄 3, 열3:\nPLS-00201: 식별자가 정의되어야 합니다";
        let p = plsql_error_position(ko, sql).expect("pos");
        assert_eq!(at(p, 5), "other");
        // 줄이 문장 밖 · ORA-06550이 아님 · 숫자 부족 · 열이 줄 길이를 넘으면 줄 끝.
        assert_eq!(
            plsql_error_position("ORA-06550: line 9, column 1:", sql),
            None
        );
        assert_eq!(
            plsql_error_position("ORA-00942: table or view does not exist", sql),
            None
        );
        assert_eq!(plsql_error_position("ORA-06550: line 3", sql), None);
        let p = plsql_error_position("ORA-06550: line 1, column 99:", sql).expect("pos");
        assert_eq!(p, 5, "줄 끝(BEGIN 뒤)");
    }
}
