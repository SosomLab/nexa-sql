//! Oracle 어댑터 — kubo `oracle`(ODPI-C). `nsql_core::Session` 구현.
//!
//! - 이름 바인드: 엔진이 `:NAME`을 그대로 두므로 `Statement::bind(name, …)`로 IN/InOut을 붙인다.
//! - InOut 스칼라는 **VARCHAR2(4000)** 로 바인드하고 실행 후 문자열로 회수해 [`VarType`]에 맞춰 값을 만든다
//!   (SQL*Plus의 `VARIABLE … VARCHAR2` 관용 · Oracle 암시 변환이 NUMBER↔VARCHAR2를 처리). CLOB는 `Clob`.
//! - REF CURSOR는 `OracleType::RefCursor`로 바인드 → 실행 후 `bind_value::<RefCursor>` → 핸들 보관 → `PRINT`가 1회 소비.
//! - `SET SERVEROUTPUT ON`이면 실행마다 `DBMS_OUTPUT.GET_LINE`을 폴링해 메시지로.
//! - Instant Client는 ODPI-C가 런타임 dlopen — 없으면 접속 시 오류 메시지에 그대로 드러난다(경로 안내는 CLI 몫).
//! - ★ 커서 유지(T-48a · docs/43 §3-3): 조회는 `Statement::into_result_set`으로 **소유 ResultSet**(문장 수명 = 커서 수명)을 만들고,
//!   상한(`max_rows`)까지 읽은 뒤 한 행을 **엿봐**(peek) 남은 행이 있으면 세션 구조체에 보관한다([`OpenCursor`]) →
//!   [`Session::fetch_next`]가 이어 읽는다. 세션당 1개(새 커서가 앞 커서를 대체) · 커밋/롤백/접속 해제가 닫는다.
//!   `fetch_array_size` = 세션 옵션 `fetch_size`(설정 `db.fetch_size` · SQL*Plus ARRAYSIZE 격).

use nsql_core::{
    Column, CursorHandle, CursorId, DbError, Dialect, Direction, ExecRequest, ExecResult,
    ResultSet, Session, Stage, Value, VarType,
};
use nsql_script::ConnectSpec;
use oracle::sql_type::{OracleType, RefCursor, Timestamp};
use oracle::{Connection, Connector, InitParams, Privilege, Row};
use std::collections::HashMap;

/// Instant Client 위치를 지정하는 환경변수(선택). 없으면 ODPI-C 기본 탐색(`ORACLE_HOME/lib` · macOS `~/lib`·`/usr/local/lib` · Linux `LD_LIBRARY_PATH` · Windows `PATH`).
pub const CLIENT_DIR_ENV: &str = "NSQL_ORACLE_CLIENT_DIR";

pub mod client;

/// 호스트가 정한 클라이언트 위치(설정 `oracle.client_mode = manual`일 때만 값이 있다 · 자동이면 빈 값).
static CLIENT_CONFIG: std::sync::Mutex<Option<client::ClientConfig>> = std::sync::Mutex::new(None);

/// 설정 `oracle.client_*` → 드라이버(사용자 09-21). ODPI-C는 프로세스에서 한 번만 초기화되므로 **첫 Oracle 접속 전**에 부른 값만
/// 이번 실행에 쓰인다(그 뒤의 변경은 다음 실행부터 — [`loaded_version`]으로 이미 로드됐는지 안다).
pub fn set_client_config(cfg: client::ClientConfig) {
    if let Ok(mut g) = CLIENT_CONFIG.lock() {
        *g = Some(cfg);
    }
}

/// 지금 설정(없으면 자동).
#[must_use]
pub fn client_config() -> client::ClientConfig {
    CLIENT_CONFIG
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default()
}

/// 이미 로드된 클라이언트의 버전(`19.20.0.0.0`) — 아직 Oracle에 접속한 적이 없으면 `None`(물어보려고 로드하지 않는다).
#[must_use]
pub fn loaded_version() -> Option<String> {
    if !InitParams::is_initialized() {
        return None;
    }
    oracle::Version::client().ok().map(|v| v.to_string())
}

/// ODPI-C 초기화 — 첫 접속 전에 1회. **찾은 폴더를 그대로 넘긴다**([`client::detect`] — 설정 창에 보인 것 = 실제로 로드되는 것):
/// 직접 지정한 폴더 · `NSQL_ORACLE_CLIENT_DIR` · `ORACLE_HOME` · 잘 알려진 자리. OS 검색 경로에서 찾은 경우와 못 찾은 경우는
/// 종전처럼 ODPI-C의 기본 탐색에 맡긴다. `TNS_ADMIN`은 직접 지정했거나 클라이언트 폴더에서 찾았을 때만 넘긴다(환경 변수는 OCI가 읽는다).
fn init_client() -> Result<(), DbError> {
    if InitParams::is_initialized() {
        return Ok(());
    }
    let cfg = client_config();
    let report = client::detect(&cfg);
    let mut p = InitParams::new();
    if let Some(dir) = &cfg.client_dir {
        // ★ 직접 지정 = **그 폴더만**: 라이브러리가 없어도 그대로 넘겨 ODPI-C가 그 폴더에서만 찾고 실패하게 한다(DPI-1047) —
        //   넘기지 않으면 기본 탐색(PATH 등)의 다른 클라이언트로 조용히 접속된다(09-21 실서버 테스트가 잡은 결함).
        p.oracle_client_lib_dir(dir.as_os_str())
            .map_err(|e| err(&e))?;
    } else if let (Some(dir), true) = (
        &report.dir,
        matches!(
            report.source,
            client::Source::Setting
                | client::Source::EnvVar
                | client::Source::OracleHome
                | client::Source::WellKnown
        ),
    ) {
        p.oracle_client_lib_dir(dir.as_os_str())
            .map_err(|e| err(&e))?;
    }
    if let (Some(adm), true) = (
        &report.tns_admin,
        matches!(
            report.tns_source,
            client::TnsSource::Setting | client::TnsSource::ClientDir
        ),
    ) {
        p.oracle_client_config_dir(adm.as_os_str())
            .map_err(|e| err(&e))?;
    }
    p.init().map(|_| ()).map_err(|e| err(&e))
}

/// 클라이언트 로드 실패(DPI-1047)에 설치 안내를 덧붙인다.
fn with_client_hint(mut e: DbError) -> DbError {
    if e.message.contains("DPI-1047") || e.message.to_ascii_lowercase().contains("cannot locate") {
        e.message.push_str(&format!(
            "\n→ Oracle Instant Client가 필요합니다. 설치 후 설정 ▸ DBMS ▸ Oracle에서 폴더를 직접 지정하거나({CLIENT_DIR_ENV}=<instantclient 폴더>도 된다) \
             macOS는 ~/lib 에 libclntsh.dylib 심볼릭 링크 · Linux는 LD_LIBRARY_PATH · Windows는 PATH. 자세히: docs/20 §5"
        ));
    }
    e
}

/// 한 묶음 = (읽은 행, 엿본 행 — `Some`이면 뒤에 더 있다).
type Batch = (Vec<Vec<Value>>, Option<Vec<Value>>);

/// 열린 서버 커서(추가 페치용 · docs/43 D-70) — 소유 ResultSet이 문장 핸들을 쥔다(drop = 커서 닫힘).
struct OpenCursor {
    id: u32,
    src: CursorSrc,
    columns: Vec<Column>,
    /// 상한에서 엿본 다음 행(다음 `fetch_next`의 첫 행).
    carry: Option<Vec<Value>>,
}

/// 열린 커서의 원천 — 조회 문장의 소유 결과 집합, 또는 OUT으로 돌아온 REF CURSOR(T-202). `RefCursor::query()`는 문장 핸들을
/// **빌려 감싸기만** 하고 페치 위치는 문장 핸들이 기억하므로, 페이지마다 다시 감싸 이어 읽는다(unsafe 0).
enum CursorSrc {
    Stmt(oracle::ResultSet<'static, Row>),
    Ref(RefCursor),
}

/// OCI 호출 상한(초 · 0 = 없음) — 호스트가 설정에서 넣는다 · 다음 접속부터.
static CALL_TIMEOUT_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 설정 `session.call_timeout_secs`(docs/53).
pub fn set_call_timeout_secs(secs: u64) {
    CALL_TIMEOUT_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

/// 유휴 연결 생존 확인(초 · 0 = 끔 · 설정 `net.keepalive_secs` · T-577 · D-594) — 접속 기술자의 `EXPIRE_TIME`(분)으로 들어간다.
static KEEPALIVE_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn set_keepalive_secs(secs: u64) {
    KEEPALIVE_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

/// 접속 기술자에 그대로 넣어도 뜻이 바뀌지 않는 글자만(영숫자 · `.` `-` `_`) — IPv6 · `svc:dedicated` · `svc/inst` 같은 꼴은 종전 문자열로 둔다.
fn plain_token(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// 접속 대상 문자열(T-577 · D-594). 기본 = 종전 Easy Connect(`host:port/service`).
/// 호스트 · 포트 · 서비스가 모두 있고 · keepalive 가 켜져 있고 · 클라이언트가 19 이상일 때만 기술자 + `EXPIRE_TIME`(분 · 올림)로 —
/// 기술자 안의 `EXPIRE_TIME` 은 19c 클라이언트부터라서 옛 클라이언트(또는 판을 모를 때)는 건드리지 않는다.
fn connect_target(
    host: Option<&str>,
    port: Option<u16>,
    db: Option<&str>,
    keepalive_secs: u64,
    client_major: Option<i32>,
) -> String {
    if let (Some(h), Some(p), Some(d)) = (host, port, db) {
        if keepalive_secs > 0
            && client_major.is_some_and(|v| v >= 19)
            && plain_token(h)
            && plain_token(d)
        {
            let mins = keepalive_secs.div_ceil(60);
            return format!(
                "(DESCRIPTION=(EXPIRE_TIME={mins})(ADDRESS=(PROTOCOL=TCP)(HOST={h})(PORT={p}))(CONNECT_DATA=(SERVICE_NAME={d})))"
            );
        }
    }
    match (host, port, db) {
        (Some(h), Some(p), Some(db)) => format!("{h}:{p}/{db}"),
        (Some(h), None, Some(db)) => format!("{h}/{db}"),
        (Some(h), Some(p), None) => format!("{h}:{p}"),
        (Some(h), None, None) => h.to_string(),
        (None, _, _) => String::new(),
    }
}

#[allow(missing_debug_implementations)]
pub struct OracleSession {
    /// `Arc` = 실행 취소 핸들(T-108 · `break_execution`)이 다른 스레드에서 같은 접속을 가리킨다.
    conn: std::sync::Arc<Connection>,
    cursors: HashMap<u64, RefCursor>,
    next_cursor: u64,
    serveroutput: bool,
    /// ★ DBMS_OUTPUT `GET_LINE(:line)` OUT 바인드 폭(바이트) — 기본 32767(10g+ 줄 상한). **macOS Instant Client 19.16**은 PL/SQL
    ///   VARCHAR2 OUT 32767 바인드 값을 읽다 `OCI-21500 [kolrarfc: locator size is too big]`로 실패해(서버 버퍼는 이미 비워짐 → 줄 유실 ·
    ///   130차 mac 10-17 · Windows/Linux IC 23.x·Thin은 정상) `SET SERVEROUTPUT ON` 때 **탐침 한 줄**로 32767이 되는지 보고 안 되면 4000으로 내린다
    ///   (4000자 넘는 줄은 ORA-06502로 그 뒤 줄이 끊긴다 · 고지 = 다음 실행 메시지 한 줄).
    dbms_line_cap: u32,
    /// 탐침이 4000으로 내렸을 때 사용자에게 한 번 알릴 글(다음 실행의 `messages` 첫 줄 · 보낸 뒤 비움).
    dbms_cap_note: Option<String>,
    /// ★ 묶음 회수(T-49)가 이 클라이언트에서 실패했다 → 이 세션은 한 줄씩 읽는다(종전 길 · 11-21 CI: OCI 경로가 0줄).
    dbms_batch_off: bool,
    fetch_size: u32,
    /// 페치 상한(0 = 무제한 · 세션 옵션 `max_rows`). 커서 지원 세션이므로 호스트는 상한을 그대로 넘긴다(초과 판정은 peek).
    max_rows: usize,
    /// 추가 페치 커서(세션당 1개).
    open: Option<OpenCursor>,
    next_open: u32,
    description: String,
}

/// ★ 배열 바인드 DML 싱크(docs/89 §1-1 · T-236): `INSERT INTO t (…) VALUES (:1, …)`를 `Connection::batch`로 — 열 타입은
/// 결과 타입 이름에서 정한다(NUMBER → `Number` · DATE/TIMESTAMP → `Timestamp`(ISO 파싱) · CLOB → `CLOB` · 그 밖 `Varchar2(4000)`)
/// · 중간 커밋 = `conn.commit()`(진짜) · 실패 배치는 러너가 단건으로 지목한다.
struct ArraySink<'a> {
    conn: &'a Connection,
    batch: oracle::Batch<'a>,
    kinds: Vec<ColKind>,
    pending: usize,
    rows: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColKind {
    Number,
    Time,
    Clob,
    Blob,
    Text,
}

impl ArraySink<'_> {
    fn kind_of(ty: &str) -> ColKind {
        let u = ty.to_ascii_uppercase();
        if u.contains("CLOB") {
            ColKind::Clob
        } else if u.contains("BLOB") || u.contains("RAW") {
            ColKind::Blob
        } else if u.contains("DATE") || u.contains("TIMESTAMP") {
            ColKind::Time
        } else if u.contains("NUMBER")
            || u.contains("INT")
            || u.contains("FLOAT")
            || u.contains("DECIMAL")
        {
            ColKind::Number
        } else {
            ColKind::Text
        }
    }
}

/// 소유 값 + 명시 Oracle 타입(배열 바인드는 열마다 타입이 고정이라 NULL 첫 행이어도 타입을 알린다).
enum Owned {
    S(Option<String>),
    T(Option<Timestamp>),
    B(Option<Vec<u8>>),
}
struct Typed {
    val: Owned,
    ty: OracleType,
}
impl oracle::sql_type::ToSql for Typed {
    fn oratype(&self, _conn: &Connection) -> oracle::Result<OracleType> {
        Ok(self.ty.clone())
    }
    fn to_sql(&self, val: &mut oracle::SqlValue) -> oracle::Result<()> {
        match &self.val {
            Owned::S(s) => s.to_sql(val),
            Owned::T(t) => t.to_sql(val),
            Owned::B(b) => b.to_sql(val),
        }
    }
}

/// 식별자 인용(드라이버 안 · nsql-catalog 의존 없이).
fn qi(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl nsql_core::BulkSink for ArraySink<'_> {
    fn push(&mut self, row: &[Value]) -> Result<(), DbError> {
        use oracle::sql_type::ToSql;
        let mut owned: Vec<Typed> = Vec::with_capacity(row.len());
        for (i, v) in row.iter().enumerate() {
            let k = self.kinds.get(i).copied().unwrap_or(ColKind::Text);
            let text: Option<String> = match v {
                Value::Null => None,
                other => Some(other.display()),
            };
            let t = match k {
                ColKind::Number => Typed {
                    val: Owned::S(text),
                    ty: OracleType::Number(0, 0),
                },
                ColKind::Time => {
                    let ts: Option<Timestamp> = match text.as_deref() {
                        None => None,
                        Some(s) => Some(parse_iso_timestamp(s).ok_or_else(|| DbError {
                            code: None,
                            message: format!("not an ISO date/time: {s}"),
                            position: None,
                        })?),
                    };
                    Typed {
                        val: Owned::T(ts),
                        ty: OracleType::Timestamp(9),
                    }
                }
                ColKind::Clob => Typed {
                    val: Owned::S(text),
                    ty: OracleType::CLOB,
                },
                ColKind::Blob => Typed {
                    val: Owned::B(match v {
                        Value::Bytes(b) => Some(b.clone()),
                        Value::Null => None,
                        other => Some(other.display().into_bytes()),
                    }),
                    ty: OracleType::BLOB,
                },
                ColKind::Text => Typed {
                    val: Owned::S(text),
                    ty: OracleType::Varchar2(4000),
                },
            };
            owned.push(t);
        }
        let refs: Vec<&dyn ToSql> = owned.iter().map(|b| b as &dyn ToSql).collect();
        self.batch.append_row(&refs).map_err(|e| err(&e))?;
        self.pending += 1;
        self.rows += 1;
        Ok(())
    }
    fn flush(&mut self) -> Result<u64, DbError> {
        if self.pending > 0 {
            self.batch.execute().map_err(|e| err(&e))?;
            self.pending = 0;
        }
        Ok(self.rows)
    }
    fn commit(&mut self) -> Result<bool, DbError> {
        self.conn.commit().map_err(|e| err(&e))?;
        Ok(true)
    }
    fn rollback(&mut self) -> Result<(), DbError> {
        self.conn.rollback().map_err(|e| err(&e))
    }
    fn finish(mut self: Box<Self>) -> Result<u64, DbError> {
        self.flush()?;
        self.conn.commit().map_err(|e| err(&e))?;
        Ok(self.rows)
    }
}

/// T-371: 실행 중 오류의 파스 오프셋(바이트)을 보낸 문장의 글자 인덱스로.
fn err_at(e: &oracle::Error, sql: &str) -> DbError {
    let mut d = err(e);
    d.position = match d.position {
        Some(p) => Some(nsql_core::char_index_of_byte(sql, p)),
        // ★ 11-19: PL/SQL 블록의 컴파일 오류는 파스 오프셋이 0 · 위치는 메시지의 `ORA-06550: line N, column M`에 있다.
        None => nsql_core::plsql_error_position(&d.message, sql),
    };
    d
}

fn err(e: &oracle::Error) -> DbError {
    let (code, position) = match e.db_error() {
        Some(d) => (
            Some(i64::from(d.code())),
            Some(d.offset() as usize).filter(|o| *o > 0),
        ),
        None => (None, None),
    };
    DbError {
        code,
        message: e.to_string(),
        position,
    }
}

impl OracleSession {
    /// `user/pass@host:port/service` · `user/pass@tns` · `/ as sysdba`(외부 인증).
    pub fn connect(spec: &ConnectSpec) -> Result<Self, DbError> {
        // `NSQL_TRACE_CONNECT=1` = 클라이언트 적재(`init_client` · Instant Client dlopen)와 접속 왕복을 따로 잰다(T-190).
        let trace = std::env::var_os("NSQL_TRACE_CONNECT").is_some();
        let t0 = std::time::Instant::now();
        // 클라이언트를 먼저 올린다 — 접속 대상의 꼴이 클라이언트 판에 달려 있다(T-577).
        init_client().map_err(with_client_hint)?;
        let t1 = std::time::Instant::now();
        let target = connect_target(
            spec.host.as_deref(),
            spec.port,
            spec.database.as_deref(),
            KEEPALIVE_SECS.load(std::sync::atomic::Ordering::Relaxed),
            oracle::Version::client().ok().map(|v| v.major()),
        );
        let user = spec.user.clone().unwrap_or_default();
        // 비밀번호는 **빌려 쓴다**(사본 없음 — 일회성 비밀번호를 호출자가 접속 직후 덮어써 지운다 · nsql-core `secret`).
        let pass: &str = spec.password.as_deref().unwrap_or("");
        let mut connector = Connector::new(user.as_str(), pass, target.as_str());
        if user.is_empty() && pass.is_empty() {
            connector.external_auth(true);
        }
        match spec.role.as_deref() {
            Some("SYSDBA") => {
                connector.privilege(Privilege::Sysdba);
            }
            Some("SYSOPER") => {
                connector.privilege(Privilege::Sysoper);
            }
            _ => {}
        }
        let conn = connector.connect().map_err(|e| with_client_hint(err(&e)))?;
        if trace {
            eprintln!(
                "[connect] oracle init_client {:.1}ms · connect {:.1}ms · target={}",
                (t1 - t0).as_secs_f64() * 1000.0,
                t1.elapsed().as_secs_f64() * 1000.0,
                // 꼴만(주소 · 서비스 이름은 찍지 않는다) — EXPIRE_TIME 이 실제로 들어갔는지 가르는 용도(T-577).
                if target.starts_with('(') {
                    "descriptor"
                } else {
                    "easy"
                }
            );
        }
        // 호출 상한(설정 `session.call_timeout_secs` · docs/53 §2): 죽은 소켓에 보낸 호출이 OS 재전송 한도(분)까지 막히지 않게.
        let secs = CALL_TIMEOUT_SECS.load(std::sync::atomic::Ordering::Relaxed);
        if secs > 0 {
            let _ = conn.set_call_timeout(Some(std::time::Duration::from_secs(secs)));
        }
        Ok(OracleSession {
            conn: std::sync::Arc::new(conn),
            cursors: HashMap::new(),
            next_cursor: 1,
            serveroutput: false,
            dbms_line_cap: 32767,
            dbms_cap_note: None,
            dbms_batch_off: false,
            fetch_size: 500,
            max_rows: 0,
            open: None,
            next_open: 1,
            description: spec.redacted(),
        })
    }

    fn row_to_values(row: &Row) -> Result<Vec<Value>, DbError> {
        let mut out = Vec::with_capacity(row.sql_values().len());
        for sv in row.sql_values() {
            if sv.is_null().map_err(|e| err(&e))? {
                out.push(Value::Null);
                continue;
            }
            let ty = sv.oracle_type().map_err(|e| err(&e))?.clone();
            let v = match ty {
                OracleType::Number(_, _) | OracleType::Int64 | OracleType::UInt64 => {
                    let s: String = sv.get().map_err(|e| err(&e))?;
                    match s.parse::<i64>() {
                        Ok(i) => Value::Int(i),
                        Err(_) => Value::Decimal(s),
                    }
                }
                OracleType::Float(_) | OracleType::BinaryFloat | OracleType::BinaryDouble => {
                    Value::Float(sv.get::<f64>().map_err(|e| err(&e))?)
                }
                OracleType::Raw(_) | OracleType::LongRaw | OracleType::BLOB => {
                    Value::Bytes(sv.get::<Vec<u8>>().map_err(|e| err(&e))?)
                }
                OracleType::Boolean => Value::Bool(sv.get::<bool>().map_err(|e| err(&e))?),
                _ => Value::Str(sv.get::<String>().map_err(|e| err(&e))?),
            };
            out.push(v);
        }
        Ok(out)
    }

    fn columns(info: &[oracle::ColumnInfo]) -> Vec<Column> {
        info.iter()
            .map(|c| Column {
                name: c.name().to_string(),
                type_name: c.oracle_type().to_string(),
            })
            .collect()
    }

    fn poll_dbms_output(&mut self) -> Vec<String> {
        if !self.serveroutput {
            return Vec::new();
        }
        let cap = self.dbms_line_cap;
        let mut lines = self.get_lines_with(cap, 100_000).unwrap_or_default();
        if let Some(note) = self.dbms_cap_note.take() {
            lines.insert(0, note);
        }
        lines
    }

    /// DBMS_OUTPUT 줄을 `max`줄쯤까지(묶음 단위라 조금 넘을 수 있다) — OUT 폭 = `cap` 바이트. `Err` = 바인드·실행이 클라이언트 쪽에서
    /// 실패(그때까지 읽은 줄은 버린다 · 호출자가 폭을 바꿔 다시 판단).
    ///
    /// ★ T-49(11-21): 한 줄에 왕복 한 번(`GET_LINE`) → **묶음 회수**([`Self::get_lines_batch`]). 묶음이 이 클라이언트에서 실패하면
    ///   (11-21 CI: OCI 경로가 오류 없이 0줄 — 실패를 삼키고 있었다) 그 사유를 한 번 알리고 이 세션은 **한 줄씩**(종전 길)으로 읽는다.
    fn get_lines_with(&mut self, cap: u32, max: usize) -> Result<Vec<String>, ()> {
        if !self.dbms_batch_off {
            match self.get_lines_batch(cap, max) {
                Ok(lines) => return Ok(lines),
                Err(e) => {
                    self.dbms_batch_off = true;
                    self.dbms_cap_note = Some(format!(
                        "SERVEROUTPUT: batched read failed, reading line by line ({e})"
                    ));
                }
            }
        }
        self.get_lines_single(cap, max)
    }

    /// 한 줄에 왕복 한 번(`GET_LINE` · T-49 전의 길 · 묶음이 안 되는 클라이언트의 대체).
    fn get_lines_single(&mut self, cap: u32, max: usize) -> Result<Vec<String>, ()> {
        let mut lines = Vec::new();
        let mut stmt = self
            .conn
            .statement("BEGIN DBMS_OUTPUT.GET_LINE(:line, :status); END;")
            .build()
            .map_err(|_| ())?;
        for _ in 0..max {
            stmt.bind("line", &OracleType::Varchar2(cap))
                .map_err(|_| ())?;
            stmt.bind("status", &OracleType::Number(0, 0))
                .map_err(|_| ())?;
            stmt.execute(&[]).map_err(|_| ())?;
            let status: i64 = stmt.bind_value("status").unwrap_or(1);
            if status != 0 {
                break;
            }
            let line: Option<String> = stmt.bind_value("line").map_err(|_| ())?;
            lines.push(line.unwrap_or_default());
        }
        Ok(lines)
    }

    /// 묶음 회수([`nsql_core::dbms_output_batch_sql`] · 왕복 한 번에 여러 줄) — `Err` = 실패한 단계와 드라이버 오류 글.
    fn get_lines_batch(&mut self, cap: u32, max: usize) -> Result<Vec<String>, String> {
        fn at(what: &'static str) -> impl Fn(oracle::Error) -> String {
            move |e| format!("{what}: {e}")
        }
        // ★ OUT 바인드 폭 = **글자 수**(`oracle` crate의 `Varchar2(n)` = n글자 → ODPI 버퍼 n × 4바이트). 32767글자로 잡으면 버퍼가
        //   32767바이트를 넘어 ODPI의 **동적 바인드**가 되는데, 그런 OUT 바인드를 여럿 건 블록은 실행 뒤 값 수거에서
        //   `DPI-1002: invalid OCI handle`로 실패했다(11-21 CI · 서버는 이미 버퍼를 비운 뒤라 줄을 잃었다 · macOS IC 19.16의
        //   `kolrarfc`도 같은 동적 바인드 자리). → 바인드마다 8000글자(= 32000바이트) 이하의 **정적 바인드**로 잡는다:
        //   묶음 예산 = 그 글자 수만큼의 바이트 · 넘친 줄 = 그 글자 수씩 조각.
        let unit = cap.min(32_000) / 4;
        let sql_cap = unit * 4;
        let mut lines = Vec::new();
        let mut stmt = self
            .conn
            .statement(&nsql_core::dbms_output_batch_sql(sql_cap))
            .build()
            .map_err(at("prepare"))?;
        let parts: Vec<String> = (1..=nsql_core::dbms_output_carry_parts(sql_cap))
            .map(|i| format!("c{i}"))
            .collect();
        while lines.len() < max {
            stmt.bind("buf", &OracleType::Varchar2(unit))
                .map_err(at("bind buf"))?;
            for c in &parts {
                stmt.bind(c.as_str(), &OracleType::Varchar2(unit))
                    .map_err(at("bind part"))?;
            }
            stmt.bind("st", &OracleType::Number(0, 0))
                .map_err(at("bind st"))?;
            stmt.execute(&[]).map_err(at("execute"))?;
            // ★ 상태를 못 읽으면 "끝"으로 치지 않는다(종전 `unwrap_or(1)` = 읽기 실패가 0줄로 보였다) — 실패로 올려 한 줄씩으로 물러난다.
            let st: i64 = stmt.bind_value("st").map_err(at("read st"))?;
            let buf: Option<String> = stmt.bind_value("buf").map_err(at("read buf"))?;
            nsql_core::dbms_output_unpack(buf.as_deref().unwrap_or(""), &mut lines);
            if st != 2 {
                break;
            }
            // 넘친 한 줄 = 조각을 그대로 이어 붙인다(빈 조각 = NULL).
            let mut line = String::new();
            for c in &parts {
                let part: Option<String> = stmt.bind_value(c.as_str()).map_err(at("read part"))?;
                line.push_str(part.as_deref().unwrap_or(""));
            }
            lines.push(line);
        }
        Ok(lines)
    }

    /// ★ `SET SERVEROUTPUT ON` 직후 탐침: 줄 하나를 넣고 32767 폭으로 읽어 본다 — 되면 32767 · 안 되면(macOS IC 19.16 `kolrarfc`) 남은
    ///   탐침 줄을 4000 폭으로 비우고 4000으로 내린 뒤 고지 글을 예약한다. 비용 = 왕복 2(세션당 한 번 · 켤 때마다).
    fn probe_dbms_line_cap(&mut self) {
        const PROBE: &str = "nsql-serveroutput-probe";
        if self
            .conn
            .execute(
                "BEGIN DBMS_OUTPUT.PUT_LINE('nsql-serveroutput-probe'); END;",
                &[],
            )
            .is_err()
        {
            return;
        }
        match self.get_lines_with(32767, 1) {
            Ok(v) if v.first().is_some_and(|l| l == PROBE) => self.dbms_line_cap = 32767,
            _ => {
                // 실패한 호출이 탐침 줄을 이미 소비했을 수 있다 — 남아 있으면 4000으로 비운다(사용자 줄은 아직 없다).
                let _ = self.get_lines_with(4000, 4);
                self.dbms_line_cap = 4000;
                self.dbms_cap_note = Some(format!(
                    "SERVEROUTPUT: this Oracle client cannot read 32767-byte output lines (client {}); lines are limited to 4000 bytes",
                    oracle::Version::client()
                        .map(|v| v.to_string())
                        .unwrap_or_else(|_| "?".into())
                ));
            }
        }
    }

    /// 값 → 바인드할 시각. `Some(None)` = NULL · `None` = ISO 꼴이 아니다(호출자는 글자 바인드로 물러난다).
    fn timestamp_of(v: &Value) -> Option<Option<Timestamp>> {
        match v {
            Value::Null => Some(None),
            Value::Str(s) => parse_iso_timestamp(s).map(Some),
            _ => None,
        }
    }

    /// 값 → 바인드할 불리언(`Some(None)` = NULL · `None` = 불리언으로 읽을 수 없다).
    fn bool_of(v: &Value) -> Option<Option<bool>> {
        match v {
            Value::Null => Some(None),
            Value::Bool(b) => Some(Some(*b)),
            Value::Int(i) => Some(Some(*i != 0)),
            Value::Str(s) => parse_bool_text(s).map(Some),
            _ => None,
        }
    }

    /// 돌아온 시각의 표시 글자 — 결과 그리드의 DATE/TIMESTAMP 열과 같은 ISO 꼴(`2026-09-21 13:45:10[.123456]`).
    fn timestamp_text(t: &Timestamp, date_only_precision: bool) -> String {
        let base = format!(
            "{}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.year(),
            t.month(),
            t.day(),
            t.hour(),
            t.minute(),
            t.second()
        );
        iso_with_fraction(
            base,
            if date_only_precision {
                0
            } else {
                t.nanosecond()
            },
        )
    }

    /// OUT 바인드(늘 VARCHAR2로 받는다)의 글자를 변수 타입에 맞는 값으로.
    /// ★ 숫자 타입이라도 **숫자 꼴이 아닌 글자**는 `Str`로(사용자 10-07 "`'Number to String'`이 NUMBER로 표시" = 종전엔 `Decimal("Number to
    ///   String")`으로 감싸 자동 타입 변수가 글자를 들고도 NUMBER로 남았다). 숫자 꼴 판정 = `f64`로 읽히는 글(`1.5` · `-2e3` · `.5`).
    fn coerce(ty: &VarType, s: Option<String>) -> Value {
        match s {
            None => Value::Null,
            Some(s) => match ty {
                VarType::Number | VarType::BinaryFloat | VarType::BinaryDouble => {
                    match s.parse::<i64>() {
                        Ok(i) => Value::Int(i),
                        Err(_) if s.trim().parse::<f64>().is_ok() => Value::Decimal(s),
                        Err(_) => Value::Str(s),
                    }
                }
                VarType::Auto => match s.parse::<i64>() {
                    Ok(i) => Value::Int(i),
                    Err(_) => Value::Str(s),
                },
                _ => Value::Str(s),
            },
        }
    }

    /// 소유 ResultSet에서 `max`행(0 = 끝까지)을 읽고 상한에 닿았으면 한 행을 더 엿본다 — (읽은 행, 엿본 행).
    fn read_batch(
        rs: &mut oracle::ResultSet<'_, Row>,
        max: usize,
        carry: Option<Vec<Value>>,
    ) -> Result<Batch, DbError> {
        let mut out: Vec<Vec<Value>> = Vec::new();
        if let Some(c) = carry {
            out.push(c);
        }
        loop {
            if max > 0 && out.len() >= max {
                let peek = match rs.next() {
                    Some(r) => Some(Self::row_to_values(&r.map_err(|e| err(&e))?)?),
                    None => None,
                };
                return Ok((out, peek));
            }
            match rs.next() {
                Some(r) => out.push(Self::row_to_values(&r.map_err(|e| err(&e))?)?),
                None => return Ok((out, None)),
            }
        }
    }
}

/// OCIBreak — 진행 중 호출은 `ORA-01013`으로 끝난다.
struct OracleCancel(std::sync::Weak<Connection>);

impl nsql_core::CancelHandle for OracleCancel {
    fn cancel(&self) -> Result<(), DbError> {
        match self.0.upgrade() {
            Some(c) => c.break_execution().map_err(|e| err(&e)),
            None => Ok(()), // 접속이 이미 닫혔다
        }
    }
}

impl Session for OracleSession {
    fn bulk_begin<'a>(
        &'a mut self,
        table: &str,
        cols: &[String],
        types: &[String],
        opts: &nsql_core::BulkOpts,
    ) -> Result<Box<dyn nsql_core::BulkSink + 'a>, DbError> {
        let list = cols.iter().map(|c| qi(c)).collect::<Vec<_>>().join(", ");
        let ph = (1..=cols.len())
            .map(|i| format!(":{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let hint = if opts.append_hint {
            "/*+ APPEND */ "
        } else {
            ""
        };
        let sql = format!("INSERT {hint}INTO {table} ({list}) VALUES ({ph})");
        let conn: &'a Connection = &self.conn;
        let batch = conn
            .batch(&sql, opts.batch_rows.max(1) * 2)
            .build()
            .map_err(|e| err(&e))?;
        Ok(Box::new(ArraySink {
            conn,
            batch,
            kinds: types.iter().map(|t| ArraySink::kind_of(t)).collect(),
            pending: 0,
            rows: 0,
        }))
    }
    /// OCI 서버 핸들 상태(왕복 0 · `OCI_ATTR_SERVER_STATUS`): 마지막 네트워크 결과·FIN/RST를 반영한다.
    fn set_call_timeout(&mut self, timeout: Option<std::time::Duration>) {
        // 세션별 상한(메타 세션 = `explorer.timeout` · docs/107 ①) — 접속 때의 전역값(`session.call_timeout_secs`)을 덮는다.
        let _ = self.conn.set_call_timeout(timeout);
    }

    fn is_alive(&self) -> bool {
        !matches!(self.conn.status(), Ok(oracle::ConnStatus::NotConnected))
    }

    fn cancel_handle(&self) -> Option<std::sync::Arc<dyn nsql_core::CancelHandle>> {
        Some(std::sync::Arc::new(OracleCancel(
            std::sync::Arc::downgrade(&self.conn),
        )))
    }

    fn dialect(&self) -> Dialect {
        Dialect::Oracle
    }

    fn describe(&self) -> String {
        self.description.clone()
    }

    fn set_option(&mut self, name: &str, value: &str) -> Result<(), DbError> {
        match name {
            "serveroutput" => {
                let on = value.eq_ignore_ascii_case("on");
                self.serveroutput = on;
                let sql = if on {
                    "BEGIN DBMS_OUTPUT.ENABLE(NULL); END;"
                } else {
                    "BEGIN DBMS_OUTPUT.DISABLE; END;"
                };
                self.conn.execute(sql, &[]).map_err(|e| err(&e))?;
                if on {
                    self.probe_dbms_line_cap();
                }
            }
            "fetch_size" => self.fetch_size = value.parse().unwrap_or(500),
            // 기본 스키마 — 세션의 미수식 이름 해석 대상(`?schema=` · 사용자 09-18). 식별자는 따옴표로 감싸 대소문자 그대로.
            "schema" => {
                let sql = format!(
                    "ALTER SESSION SET CURRENT_SCHEMA = \"{}\"",
                    value.replace('"', "")
                );
                self.conn.execute(&sql, &[]).map_err(|e| err(&e))?;
            }
            "max_rows" => self.max_rows = value.parse().unwrap_or(0),
            "autocommit" => {
                // `Arc<Connection>`(취소 핸들은 `Weak`만 쥔다) — 취소가 진행 중인 찰나가 아니면 유일 소유자다.
                let on = value == "true";
                let mut tries = 0;
                loop {
                    if let Some(c) = std::sync::Arc::get_mut(&mut self.conn) {
                        c.set_autocommit(on);
                        break;
                    }
                    tries += 1;
                    if tries > 50 {
                        return Err(DbError {
                            code: None,
                            message: "connection busy (cancel in progress)".into(),
                            position: None,
                        });
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn execute(&mut self, req: &ExecRequest) -> Result<ExecResult, DbError> {
        let mut stmt = self
            .conn
            .statement(&req.sql)
            .fetch_array_size(self.fetch_size)
            .build()
            .map_err(|e| err_at(&e, &req.sql))?;
        // 바인드 — 실제로 문장에 있는 이름만(엔진이 추출한 이름과 OCI 이름은 같아야 하지만 방어).
        let present: Vec<String> = stmt
            .bind_names()
            .iter()
            .map(|n| n.to_ascii_uppercase())
            .collect();
        for p in &req.params {
            if !present.contains(&p.name) {
                continue;
            }
            let name = p.name.as_str();
            // ★ 날짜·불리언은 **진짜 타입으로**(T-151 · 09-21 실서버): 글자로 바인드하면 DATE는 세션 NLS 형식으로 바뀌어 시각이
            // 잘리고(`26/09/21`) 다시 쓰면 ORA-01722 · PL/SQL BOOLEAN은 PLS-00306이다. 값이 ISO 꼴이 아니면(사용자가 NLS 형식으로
            // 적은 글) 종전처럼 글자로 보내 서버의 암묵 변환에 맡긴다.
            let native = match &p.ty {
                VarType::Date | VarType::Timestamp => Self::timestamp_of(&p.value).map(|ts| {
                    let oty = if p.ty == VarType::Date {
                        OracleType::Date
                    } else {
                        OracleType::Timestamp(9)
                    };
                    stmt.bind(name, &(&ts, &oty))
                }),
                VarType::Boolean => {
                    Self::bool_of(&p.value).map(|b| stmt.bind(name, &(&b, &OracleType::Boolean)))
                }
                _ => None,
            };
            if let Some(bound) = native {
                bound.map_err(|e| err_at(&e, &req.sql))?;
                continue;
            }
            match (&p.ty, &p.direction) {
                (VarType::RefCursor, _) => stmt.bind(name, &OracleType::RefCursor),
                (VarType::Blob, _) => {
                    let init: Option<Vec<u8>> = match &p.value {
                        Value::Bytes(b) => Some(b.clone()),
                        _ => None,
                    };
                    stmt.bind(name, &(&init, &OracleType::BLOB))
                }
                (VarType::Clob, _) => {
                    let init: Option<String> = match &p.value {
                        Value::Null => None,
                        v => Some(v.display()),
                    };
                    stmt.bind(name, &(&init, &OracleType::CLOB))
                }
                (_, Direction::In) => match &p.value {
                    Value::Null => stmt.bind(name, &(&None::<String>, &OracleType::Varchar2(4000))),
                    Value::Int(i) => stmt.bind(name, i),
                    Value::Float(f) => stmt.bind(name, f),
                    Value::Bool(b) => stmt.bind(name, &i64::from(*b)),
                    Value::Bytes(b) => stmt.bind(name, b),
                    Value::Decimal(d) => stmt.bind(name, &(d, &OracleType::Number(0, 0))),
                    Value::Str(s) => stmt.bind(name, s),
                    Value::Cursor(_) => stmt.bind(name, &OracleType::RefCursor),
                },
                (_, Direction::InOut | Direction::Out) => {
                    let init: Option<String> = match &p.value {
                        Value::Null => None,
                        v => Some(v.display()),
                    };
                    stmt.bind(name, &(&init, &OracleType::Varchar2(4000)))
                }
            }
            .map_err(|e| err_at(&e, &req.sql))?;
        }
        let mut result = ExecResult::default();
        if stmt.is_query() {
            // Execute = 첫 응답까지(옵티마이저·실행) · Fetch = 배열 페치 + 디코딩(행 수 기록).
            let t0 = std::time::Instant::now();
            let mut rs = stmt
                .into_result_set::<Row>(&[])
                .map_err(|e| err_at(&e, &req.sql))?;
            let columns = Self::columns(rs.column_info());
            result.timing.push(Stage::Execute, t0.elapsed());
            let t1 = std::time::Instant::now();
            let (rows, peek) = Self::read_batch(&mut rs, self.max_rows, None)?;
            let rs_out = ResultSet {
                columns: columns.clone(),
                rows,
            };
            let span = result.timing.push(Stage::Fetch, t1.elapsed());
            span.rows = Some(rs_out.rows.len() as u64);
            span.bytes = Some(rs_out.approx_bytes());
            span.note = Some(format!("array {}", self.fetch_size));
            result.result_sets.push(rs_out);
            // 남은 행이 있으면 커서 유지(앞 커서는 대체 = 세션당 1개).
            if let Some(first) = peek {
                let id = self.next_open;
                self.next_open += 1;
                self.open = Some(OpenCursor {
                    id,
                    src: CursorSrc::Stmt(rs),
                    columns,
                    carry: Some(first),
                });
                result.pending = Some(CursorHandle(id));
            }
        } else {
            let t0 = std::time::Instant::now();
            stmt.execute(&[]).map_err(|e| err_at(&e, &req.sql))?;
            result.timing.push(Stage::Execute, t0.elapsed());
            if stmt.is_dml() {
                result.rows_affected = stmt.row_count().ok();
            } else {
                result.rows_affected = Some(0);
            }
            for p in &req.params {
                if !present.contains(&p.name) || p.direction == Direction::In {
                    continue;
                }
                if p.ty == VarType::RefCursor {
                    match stmt.bind_value::<&str, RefCursor>(p.name.as_str()) {
                        Ok(rc) => {
                            let id = self.next_cursor;
                            self.next_cursor += 1;
                            self.cursors.insert(id, rc);
                            result
                                .out_params
                                .push((p.name.clone(), Value::Cursor(CursorId(id))));
                        }
                        Err(_) => result.out_params.push((p.name.clone(), Value::Null)),
                    }
                } else if matches!(p.ty, VarType::Date | VarType::Timestamp)
                    && Self::timestamp_of(&p.value).is_some()
                {
                    let ts: Option<Timestamp> = stmt
                        .bind_value(p.name.as_str())
                        .map_err(|e| err_at(&e, &req.sql))?;
                    let v = ts.map_or(Value::Null, |t| {
                        Value::Str(Self::timestamp_text(&t, p.ty == VarType::Date))
                    });
                    result.out_params.push((p.name.clone(), v));
                } else if p.ty == VarType::Boolean && Self::bool_of(&p.value).is_some() {
                    let b: Option<bool> = stmt
                        .bind_value(p.name.as_str())
                        .map_err(|e| err_at(&e, &req.sql))?;
                    result
                        .out_params
                        .push((p.name.clone(), b.map_or(Value::Null, Value::Bool)));
                } else {
                    let s: Option<String> = stmt
                        .bind_value(p.name.as_str())
                        .map_err(|e| err_at(&e, &req.sql))?;
                    result
                        .out_params
                        .push((p.name.clone(), Self::coerce(&p.ty, s)));
                }
            }
            // 암묵 결과(DBMS_SQL.RETURN_RESULT) — **전부**(프로시저가 커서를 둘 이상 돌려줄 수 있다 · 종전은 첫 장만 · 09-21).
            while let Ok(Some(mut rc)) = stmt.implicit_result() {
                if let Ok(rs) = rc.query() {
                    let columns = Self::columns(rs.column_info());
                    let mut rows = Vec::new();
                    for row in rs.flatten() {
                        rows.push(Self::row_to_values(&row)?);
                    }
                    result.result_sets.push(ResultSet { columns, rows });
                }
            }
        }
        // DBMS_OUTPUT 플러시 — 프로시저 로그 회수 비용은 별도 단계(사용자 09-14).
        if self.serveroutput {
            let t = std::time::Instant::now();
            result.messages = self.poll_dbms_output();
            let span = result.timing.push(Stage::OutputFlush, t.elapsed());
            span.rows = Some(result.messages.len() as u64);
            span.note = Some("GET_LINE batched".into());
        }
        Ok(result)
    }

    fn fetch_cursor(&mut self, cursor: CursorId) -> Result<ResultSet, DbError> {
        self.fetch_cursor_page(cursor, 0).map(|(rs, _)| rs)
    }

    /// REF CURSOR의 첫 `max`행(0 = 전부) · 남은 행이 있으면 커서를 열린 커서 자리에 남긴다(T-202 · 앞 커서는 대체 = 세션당 1개).
    fn fetch_cursor_page(
        &mut self,
        cursor: CursorId,
        max: usize,
    ) -> Result<(ResultSet, Option<CursorHandle>), DbError> {
        let Some(mut rc) = self.cursors.remove(&cursor.0) else {
            return Err(DbError {
                code: None,
                message: "A REF CURSOR can be printed only once (same as SQL*Plus)".into(),
                position: None,
            });
        };
        let (columns, rows, peek) = {
            let mut rs = rc.query().map_err(|e| err(&e))?;
            let columns = Self::columns(rs.column_info());
            let (rows, peek) = Self::read_batch(&mut rs, max, None)?;
            (columns, rows, peek)
        };
        let out = ResultSet {
            columns: columns.clone(),
            rows,
        };
        let handle = peek.map(|first| {
            let id = self.next_open;
            self.next_open += 1;
            self.open = Some(OpenCursor {
                id,
                src: CursorSrc::Ref(rc),
                columns,
                carry: Some(first),
            });
            CursorHandle(id)
        });
        Ok((out, handle))
    }

    fn cursor_supported(&self) -> bool {
        true
    }

    fn fetch_next(&mut self, h: CursorHandle, max: usize) -> Result<(ResultSet, bool), DbError> {
        let Some(cur) = self.open.as_mut().filter(|c| c.id == h.0) else {
            return Err(DbError {
                code: None,
                message: format!("cursor #{} is not open", h.0),
                position: None,
            });
        };
        let carry = cur.carry.take();
        let r = match &mut cur.src {
            CursorSrc::Stmt(rs) => Self::read_batch(rs, max, carry),
            CursorSrc::Ref(rc) => match rc.query() {
                Ok(mut rs) => Self::read_batch(&mut rs, max, carry),
                Err(e) => Err(err(&e)),
            },
        };
        match r {
            Ok((rows, peek)) => {
                let more = peek.is_some();
                let columns = cur.columns.clone();
                cur.carry = peek;
                if !more {
                    self.open = None; // 끝 = 문장 핸들 해제
                }
                Ok((ResultSet { columns, rows }, more))
            }
            Err(e) => {
                self.open = None;
                Err(e)
            }
        }
    }

    fn close_cursor(&mut self, h: CursorHandle) -> Result<(), DbError> {
        if self.open.as_ref().is_some_and(|c| c.id == h.0) {
            self.open = None;
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<(), DbError> {
        self.open = None; // 커밋/롤백 = 커서 닫기(docs/43 · ORA-01002 방지)
        self.conn.commit().map_err(|e| err(&e))
    }

    fn rollback(&mut self) -> Result<(), DbError> {
        self.open = None;
        self.conn.rollback().map_err(|e| err(&e))
    }
}

/// 소수 초를 붙인다(뒤의 0은 뗀다 · 0이면 붙이지 않는다) — 순수.
fn iso_with_fraction(base: String, nanos: u32) -> String {
    if nanos == 0 {
        return base;
    }
    let frac = format!("{nanos:09}");
    format!("{base}.{}", frac.trim_end_matches('0'))
}

/// ISO 꼴 시각(`YYYY-MM-DD[ |T]HH:MM[:SS[.fff…]]` · 날짜만도 허용)을 읽는다 — 그 밖의 꼴(NLS 형식 글)은 `None`.
/// 자리 검사를 먼저 해서 `26/09/21` 같은 글이 엉뚱한 해로 읽히지 않게 한다.
fn parse_iso_timestamp(s: &str) -> Option<Timestamp> {
    let t = s.trim();
    let b = t.as_bytes();
    let digits = |r: std::ops::Range<usize>| -> Option<u32> {
        let part = t.get(r)?;
        (!part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, mo, d) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    let (mut h, mut mi, mut sec, mut ns) = (0, 0, 0, 0);
    if b.len() > 10 {
        if !(b[10] == b' ' || b[10] == b'T') || b.len() < 16 || b[13] != b':' {
            return None;
        }
        h = digits(11..13)?;
        mi = digits(14..16)?;
        if b.len() > 16 {
            if b[16] != b':' || b.len() < 19 {
                return None;
            }
            sec = digits(17..19)?;
            if b.len() > 19 {
                if b[19] != b'.' || b.len() == 20 || b.len() > 29 {
                    return None;
                }
                let frac = digits(20..b.len())?;
                ns = frac * 10u32.pow((29 - b.len()) as u32);
            }
        }
    }
    Timestamp::new(y as i32, mo, d, h, mi, sec, ns).ok()
}

/// 불리언 글자(`true`/`false` · `t`/`f` · `y`/`n` · `yes`/`no` · `on`/`off` · `1`/`0`).
fn parse_bool_text(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "t" | "y" | "yes" | "on" | "1" => Some(true),
        "false" | "f" | "n" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    /// T-577(D-594): 기술자 + EXPIRE_TIME 은 호스트 · 포트 · 서비스가 다 있고 · 켜져 있고 · 클라이언트 19 이상 · 평범한 글자일 때만.
    #[test]
    fn connect_target_adds_expire_time_only_when_every_condition_holds() {
        let t = super::connect_target;
        let ez = "db1.example:1521/ORCL";
        let on = t(Some("db1.example"), Some(1521), Some("ORCL"), 60, Some(23));
        assert_eq!(
            on,
            "(DESCRIPTION=(EXPIRE_TIME=1)(ADDRESS=(PROTOCOL=TCP)(HOST=db1.example)(PORT=1521))(CONNECT_DATA=(SERVICE_NAME=ORCL)))"
        );
        // 분으로 올림(61초 = 2분 · 1초 = 1분).
        assert!(t(Some("h"), Some(1), Some("s"), 61, Some(19)).contains("(EXPIRE_TIME=2)"));
        assert!(t(Some("h"), Some(1), Some("s"), 1, Some(19)).contains("(EXPIRE_TIME=1)"));
        // 조건 하나씩 빼면 종전 문자열.
        assert_eq!(
            t(Some("db1.example"), Some(1521), Some("ORCL"), 0, Some(23)),
            ez,
            "끔"
        );
        assert_eq!(
            t(Some("db1.example"), Some(1521), Some("ORCL"), 60, Some(18)),
            ez,
            "옛 클라이언트"
        );
        assert_eq!(
            t(Some("db1.example"), Some(1521), Some("ORCL"), 60, None),
            ez,
            "판 모름"
        );
        assert_eq!(
            t(Some("h"), None, Some("s"), 60, Some(23)),
            "h/s",
            "포트 없음"
        );
        assert_eq!(
            t(Some("h"), Some(1521), None, 60, Some(23)),
            "h:1521",
            "서비스 없음"
        );
        assert_eq!(
            t(Some("TNSALIAS"), None, None, 60, Some(23)),
            "TNSALIAS",
            "TNS 별칭"
        );
        assert_eq!(
            t(None, Some(1521), Some("s"), 60, Some(23)),
            "",
            "외부 인증"
        );
        // 기술자에 넣으면 뜻이 달라질 글자 = 종전 문자열.
        for (h, d) in [
            ("[::1]", "s"),
            ("h", "s:dedicated"),
            ("h", "s/inst"),
            ("h)(X=1", "s"),
            ("h", "s?a=b"),
        ] {
            assert_eq!(
                t(Some(h), Some(1521), Some(d), 60, Some(23)),
                format!("{h}:1521/{d}")
            );
        }
    }

    /// ★ OUT 글자 → 값(사용자 10-07): NUMBER 타입에 숫자 꼴은 Int/Decimal · 숫자 아닌 글은 Str(자동 타입 변수가 VARCHAR2로 따라가게) ·
    /// Auto는 정수면 Int 아니면 Str · 글자 타입은 Str · NULL은 Null.
    #[test]
    fn out_text_coerces_by_type_but_never_fakes_numbers() {
        use nsql_core::{Value, VarType};
        let c = |ty: VarType, s: &str| super::OracleSession::coerce(&ty, Some(s.to_string()));
        assert_eq!(c(VarType::Number, "1999"), Value::Int(1999));
        assert_eq!(c(VarType::Number, "1.5"), Value::Decimal("1.5".into()));
        assert_eq!(c(VarType::Number, "-2e3"), Value::Decimal("-2e3".into()));
        assert_eq!(
            c(VarType::Number, "Number to String"),
            Value::Str("Number to String".into()),
            "숫자 꼴이 아니면 Decimal로 감싸지 않는다"
        );
        assert_eq!(c(VarType::Auto, "42"), Value::Int(42));
        assert_eq!(c(VarType::Auto, "Year"), Value::Str("Year".into()));
        assert_eq!(c(VarType::Varchar2(10), "7"), Value::Str("7".into()));
        assert_eq!(
            super::OracleSession::coerce(&VarType::Number, None),
            Value::Null
        );
    }

    /// T-151 — 시각 글자: ISO 꼴만 읽는다(날짜만 · 분까지 · 초 · 소수 초 1~9자리 · `T`) · NLS 꼴·엉뚱한 글은 물러난다 ·
    /// 표시 글자는 뒤의 0을 뗀다 · 불리언 글자.
    #[test]
    fn iso_timestamp_and_bool_text() {
        let f = |s: &str| {
            super::parse_iso_timestamp(s).map(|t| {
                (
                    t.year(),
                    t.month(),
                    t.day(),
                    t.hour(),
                    t.minute(),
                    t.second(),
                    t.nanosecond(),
                )
            })
        };
        assert_eq!(f("2026-09-21"), Some((2026, 9, 21, 0, 0, 0, 0)));
        assert_eq!(f("2026-09-21 13:45"), Some((2026, 9, 21, 13, 45, 0, 0)));
        assert_eq!(
            f(" 2026-09-21T13:45:10 "),
            Some((2026, 9, 21, 13, 45, 10, 0))
        );
        assert_eq!(
            f("2026-09-21 13:45:10.123456"),
            Some((2026, 9, 21, 13, 45, 10, 123_456_000))
        );
        assert_eq!(
            f("2026-09-21 13:45:10.5"),
            Some((2026, 9, 21, 13, 45, 10, 500_000_000))
        );
        for bad in [
            "26/09/21",
            "21-SEP-26",
            "2026-13-01",
            "2026-09-21 25:00",
            "2026-09-21 13:45:10.",
            "x",
            "",
        ] {
            assert_eq!(f(bad), None, "{bad}");
        }
        assert_eq!(super::iso_with_fraction("a".into(), 0), "a");
        assert_eq!(
            super::iso_with_fraction("a".into(), 123_456_000),
            "a.123456"
        );
        assert_eq!(super::parse_bool_text(" TRUE "), Some(true));
        assert_eq!(super::parse_bool_text("off"), Some(false));
        assert_eq!(super::parse_bool_text("maybe"), None);
    }
}

// ★ 확장 드라이버 내보내기(D-350 · ABI v2): cdylib로 빌드하면 `nsql_driver_vtable`이 나간다(id = 패키지 id · 방언 = 레지스트리 키).
fn nsql_abi_open_from_spec(
    spec: &nsql_script::ConnectSpec,
) -> Result<OracleSession, nsql_core::DbError> {
    OracleSession::connect(spec)
}
nsql_abi::export_driver!("oracle-oci", "oracle", nsql_abi_open_from_spec);
