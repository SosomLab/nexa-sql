//! PostgreSQL 어댑터 — rust-postgres 동기 클라이언트. `nsql_core::Session` 구현. 방언 `Dialect::Postgres`(`$n` 위치 바인드).
//!
//! - 파라미터 없는 문장은 **단순 질의 프로토콜**(`simple_query`) — 모든 셀이 텍스트로 오므로 어떤 타입이든 표시된다
//!   · `CommandComplete`의 행 수를 `rows_affected`로.
//! - 파라미터 있는 문장은 확장 프로토콜(바이너리) — 자주 쓰는 타입은 [`Any`] 디코더가 값으로, 모르는 타입은 16진 문자열.
//! - OUT 파라미터가 없는 방언(함수·프로시저의 OUT은 결과 행으로 온다) — `EXEC :V := expr`는 엔진이 `SELECT expr AS "V"`로
//!   만들고 호스트가 1행 결과의 컬럼 이름을 변수로 흡수한다. `CALL p(...)`의 OUT도 1행 결과.
//! - ★ TLS(T-70 · 155차): 모드 = 접속 문자열 `?tls=`/`?sslmode=`(허브가 설정 `pg.tls`를 넣어 준다 · 없으면 preferred) ·
//!   `disabled` = 평문 · `preferred` = SSLRequest 뒤 서버가 못 하면 평문(인증서 검증 없음) · `required` = 암호화만(검증 없음 · 자체 서명용) ·
//!   `verify_ca` = 사슬 검증(CA 파일 `tls_ca`/`sslrootcert` · 비면 Mozilla 루트) · `verify_identity`/`verify_full` = 사슬 + 호스트 이름.
//!   스택 = rustls + aws-lc-rs(MySQL·Oracle Thin·nsql-net과 같은 판). 취소 토큰도 같은 커넥터로.
//! - ★ 커서 유지(T-48a · docs/43 §3-3): 동기 `postgres` 크레이트의 Portal은 `Transaction<'_>` 수명에 묶여 세션 구조체에 담을 수
//!   없다(자기 참조). 그래서 psql `FETCH_COUNT`와 같은 **SQL 커서** — `DECLARE nsql_cur NO SCROLL CURSOR WITHOUT HOLD FOR <질의>` +
//!   `FETCH FORWARD n FROM nsql_cur` + `CLOSE`. 커서는 트랜잭션 안에서만 살므로 명시 트랜잭션이 없으면 드라이버가 `BEGIN`을
//!   열고([`PgCursor::own_txn`]) 닫을 때 `COMMIT`한다(docs/43 "자동 커밋 모드에선 결과를 다 읽기 전까지 암묵 트랜잭션 유지").
//!   파라미터 없는 SELECT/WITH/VALUES/TABLE만(단순 질의 프로토콜) · 실서버 검증 전(단위 테스트 = SQL 조립·판정 규칙).

#![cfg_attr(test, allow(clippy::unwrap_used))]

use nsql_core::{
    Column, CursorHandle, CursorId, DbError, Dialect, ExecRequest, ExecResult, ResultSet, Session,
    Value,
};
use nsql_script::ConnectSpec;
use postgres::error::SqlState;
use postgres::types::{FromSql, IsNull, ToSql, Type};
use postgres::{Client, NoTls, SimpleQueryMessage};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use std::sync::Arc;
use tokio_postgres_rustls::MakeRustlsConnect;

/// `RAISE NOTICE`/WARNING 수신부 — 접속 시 `notice_callback`에 심는다. 싱크가 있으면 즉시 전달, 없으면 버퍼(실행 뒤 `messages`).
#[derive(Default)]
struct Notices {
    buf: Vec<String>,
    sink: Option<nsql_core::MessageSink>,
}

/// 서버 커서 이름(세션당 1개).
const CURSOR_NAME: &str = "nsql_cur";

/// 열린 SQL 커서(docs/43 D-70).
#[derive(Debug)]
struct PgCursor {
    id: u32,
    /// 드라이버가 `BEGIN`으로 연 트랜잭션인가(닫을 때 `COMMIT`).
    own_txn: bool,
    columns: Vec<Column>,
    /// 상한에서 엿본 다음 행.
    carry: Option<Vec<Value>>,
}

/// TCP keepalive 유휴 시간(초 · 0 = 끔) — 호스트가 설정에서 넣는다 · 다음 접속부터.
static KEEPALIVE_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(60);

/// ★ TLS 모드(T-70 · 155차 · MySQL T-388과 같은 다섯 값 · 접속 문자열 `?tls=`/`?sslmode=` · libpq 이름도 받는다).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TlsMode {
    Disabled,
    Preferred,
    Required,
    VerifyCa,
    VerifyIdentity,
}

impl TlsMode {
    /// `disabled|disable|off|allow` · `preferred|prefer` · `required|require|on` · `verify_ca|verify-ca` · `verify_identity|verify_full|verify-full`.
    #[must_use]
    pub fn parse(s: &str) -> Option<TlsMode> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "disabled" | "disable" | "off" | "none" | "false" | "allow" => Some(TlsMode::Disabled),
            "preferred" | "prefer" => Some(TlsMode::Preferred),
            "required" | "require" | "on" | "true" => Some(TlsMode::Required),
            "verify_ca" => Some(TlsMode::VerifyCa),
            "verify_identity" | "verify_full" => Some(TlsMode::VerifyIdentity),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            TlsMode::Disabled => "disabled",
            TlsMode::Preferred => "preferred",
            TlsMode::Required => "required",
            TlsMode::VerifyCa => "verify_ca",
            TlsMode::VerifyIdentity => "verify_identity",
        }
    }
}

/// 인증서를 검증하지 않는 검증기(`preferred`·`required` = 암호화만 · 자체 서명 서버) — MySQL `danger_accept_invalid_certs`와 같은 수준.
#[derive(Debug)]
struct NoVerify(rustls::crypto::CryptoProvider);

impl ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// 사슬만 검증하고 호스트 이름 불일치는 넘기는 검증기(`verify_ca`) — webpki 검증기를 감싼다.
#[derive(Debug)]
struct CaOnly(Arc<rustls::client::WebPkiServerVerifier>);

impl ServerCertVerifier for CaOnly {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        match self
            .0
            .verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
        {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::NotValidForName)) => {
                Ok(ServerCertVerified::assertion())
            }
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            other => other,
        }
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls12_signature(message, cert, dss)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.0.verify_tls13_signature(message, cert, dss)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_verify_schemes()
    }
}

/// 루트 저장소 = CA 파일(PEM · 여러 장)이 있으면 그것 · 없으면 Mozilla 루트(webpki-roots).
fn root_store(ca: Option<&std::path::Path>) -> Result<rustls::RootCertStore, DbError> {
    let mut roots = rustls::RootCertStore::empty();
    match ca {
        Some(p) => {
            use rustls::pki_types::pem::PemObject;
            let mut n = 0usize;
            for c in CertificateDer::pem_file_iter(p).map_err(|e| DbError {
                code: None,
                message: format!("TLS CA file {}: {e}", p.display()),
                position: None,
            })? {
                let c = c.map_err(|e| DbError {
                    code: None,
                    message: format!("TLS CA file {}: {e}", p.display()),
                    position: None,
                })?;
                roots.add(c).map_err(|e| DbError {
                    code: None,
                    message: format!("TLS CA file {}: {e}", p.display()),
                    position: None,
                })?;
                n += 1;
            }
            if n == 0 {
                return Err(DbError {
                    code: None,
                    message: format!("TLS CA file {}: no certificate found", p.display()),
                    position: None,
                });
            }
        }
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    }
    Ok(roots)
}

/// 모드 → rustls 클라이언트 설정(`disabled`는 None = NoTls).
pub fn client_config(
    mode: TlsMode,
    ca: Option<&std::path::Path>,
) -> Result<Option<rustls::ClientConfig>, DbError> {
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let builder = rustls::ClientConfig::builder_with_provider(Arc::new(provider.clone()))
        .with_safe_default_protocol_versions()
        .map_err(|e| DbError {
            code: None,
            message: format!("TLS: {e}"),
            position: None,
        })?;
    let cfg = match mode {
        TlsMode::Disabled => return Ok(None),
        TlsMode::Preferred | TlsMode::Required => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerify(provider)))
            .with_no_client_auth(),
        TlsMode::VerifyCa => {
            let roots = root_store(ca)?;
            let inner = rustls::client::WebPkiServerVerifier::builder_with_provider(
                Arc::new(roots),
                Arc::new(provider),
            )
            .build()
            .map_err(|e| DbError {
                code: None,
                message: format!("TLS: {e}"),
                position: None,
            })?;
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(CaOnly(inner)))
                .with_no_client_auth()
        }
        TlsMode::VerifyIdentity => builder
            .with_root_certificates(root_store(ca)?)
            .with_no_client_auth(),
    };
    Ok(Some(cfg))
}

/// ★ 접속 상한(초 · 157차 · MySQL `TLS_CONNECT_TIMEOUT_SECS`와 같은 틀): tokio-postgres의 `connect_timeout`은 **TCP 접속까지만**
/// 덮고(0.7.18 `connect_socket`) SSLRequest → TLS 핸드셰이크 → 기동/인증(`connect_raw`)에는 상한이 없다 → 서버가 TCP는 받고
/// 뒤에서 침묵하면(중간 장비 · 인증서 검증 대기 · 기동 메시지 무응답) 워커가 무한히 막혔다 — **평문도 같다**(협업 V1-b: `tls=disabled`
/// 150 s+). 동기 `postgres::Client`는 밖에서 감쌀 공개 API가 없어 접속을 스레드로 감싸 시간 안에 못 끝나면 원인을 적은 오류로
/// (스레드는 소켓이 닫히면 끝난다 · 결과는 버린다).
const CONNECT_TIMEOUT_SECS: u64 = 20;

fn connect_bounded(
    cfg: postgres::Config,
    tls: Option<rustls::ClientConfig>,
    mode: TlsMode,
) -> Result<Client, DbError> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("nsql-pg-connect".into())
        .spawn(move || {
            let r = match tls {
                None => cfg.connect(NoTls),
                Some(t) => cfg.connect(MakeRustlsConnect::new(t)),
            };
            let _ = tx.send(r);
        });
    if spawned.is_err() {
        return Err(connect_timeout_error(mode));
    }
    match rx.recv_timeout(std::time::Duration::from_secs(CONNECT_TIMEOUT_SECS)) {
        Ok(Ok(c)) => Ok(c),
        Ok(Err(e)) => Err(err(e)),
        Err(_) => Err(connect_timeout_error(mode)),
    }
}

/// 상한 오류 — 모드별 안내(검증 모드만 CA 안내 · 협업 P3 "required 오류에 required 안내").
fn connect_timeout_error(mode: TlsMode) -> DbError {
    let message = match mode {
        TlsMode::Disabled => format!(
            "connect did not complete within {CONNECT_TIMEOUT_SECS}s - the server accepted the TCP connection but did not answer the startup message"
        ),
        TlsMode::Preferred | TlsMode::Required => format!(
            "TLS handshake did not complete within {CONNECT_TIMEOUT_SECS}s - the server accepted the TCP connection but did not finish the TLS negotiation or the startup message"
        ),
        TlsMode::VerifyCa | TlsMode::VerifyIdentity => format!(
            "TLS handshake did not complete within {CONNECT_TIMEOUT_SECS}s - the server accepted the TCP connection but did not finish the TLS negotiation; the server certificate may have failed verification (set pg.tls_ca to the server CA file, or use tls=verify_ca when the host name does not match)"
        ),
    };
    DbError {
        code: None,
        message,
        position: None,
    }
}

/// 이 백엔드가 TLS로 붙었는지(`pg_stat_ssl` · PG 9.5+ · 없으면 None).
fn negotiated_tls(client: &mut Client) -> Option<bool> {
    let msgs = client
        .simple_query("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()")
        .ok()?;
    msgs.iter().find_map(|m| match m {
        SimpleQueryMessage::Row(r) => r.get(0).map(|v| v == "t"),
        _ => None,
    })
}

/// 접속 스펙의 TLS 모드·CA(허브가 설정을 넣어 둔다 · 없으면 preferred · 모르는 값 = 오류로 알린다).
fn tls_of(spec: &ConnectSpec) -> Result<(TlsMode, Option<std::path::PathBuf>), DbError> {
    let mode = match spec.tls.as_deref() {
        None => TlsMode::Preferred,
        Some(v) => TlsMode::parse(v).ok_or_else(|| DbError {
            code: None,
            message: format!("TLS: unknown mode '{v}' (disabled · preferred · required · verify_ca · verify_identity)"),
            position: None,
        })?,
    };
    let ca = spec
        .tls_ca
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from);
    Ok((mode, ca))
}

/// 설정 `net.keepalive_secs`(docs/53).
pub fn set_keepalive_secs(secs: u64) {
    KEEPALIVE_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

#[allow(missing_debug_implementations)]
pub struct PgSession {
    client: Client,
    description: String,
    notices: std::sync::Arc<std::sync::Mutex<Notices>>,
    /// 페치 상한(0 = 무제한 · 세션 옵션 `max_rows`).
    max_rows: usize,
    /// 결과의 글자 값이 열린 커서 이름이면 풀어서 결과로(T-150 · 설정 `pg.refcursor_expand` · 끄면 이름 그대로 = 추가 왕복 0).
    refcursor_expand: bool,
    /// ★ 커서 결과의 열 타입을 한 번 묻는다(T-566 · 설정 `pg.describe_types` · 끄면 추가 왕복 0 · 타입 이름 빈 글 = 종전).
    ///   준비가 한 번 실패하면 이 세션에서는 끈다(같은 실패를 조회마다 되풀이하지 않는다).
    describe_types: bool,
    /// 사용자가 `BEGIN`으로 연 트랜잭션 안인가(문장 머리로 추적 · 커서 트랜잭션 소유 판정용).
    in_txn: bool,
    cursor: Option<PgCursor>,
    next_cursor: u32,
    /// ★ T-70: 이 세션의 TLS 모드·CA(취소 토큰이 같은 커넥터로 붙는다).
    tls: (TlsMode, Option<std::path::PathBuf>),
}

/// ★ `COPY … FROM STDIN`(text) 싱크(docs/89 §1-2 · T-236): 한 COPY 문장 = 원자 적재(중간 커밋 없음 · `commit` = false) ·
/// 필드 = 탭 구분 · NULL = `\N` · `\`·탭·줄바꿈 이스케이프 · 실패 = 서버가 COPY 전체를 되돌린다(러너가 단건 재실행으로 지목).
struct CopySink<'a> {
    writer: Option<postgres::CopyInWriter<'a>>,
    buf: Vec<u8>,
    rows: u64,
}

impl CopySink<'_> {
    fn escape_into(out: &mut Vec<u8>, s: &str) {
        for b in s.bytes() {
            match b {
                b'\\' => out.extend_from_slice(b"\\\\"),
                b'\t' => out.extend_from_slice(b"\\t"),
                b'\n' => out.extend_from_slice(b"\\n"),
                b'\r' => out.extend_from_slice(b"\\r"),
                _ => out.push(b),
            }
        }
    }

    fn send_buf(&mut self) -> Result<(), DbError> {
        use std::io::Write;
        if self.buf.is_empty() {
            return Ok(());
        }
        let Some(w) = self.writer.as_mut() else {
            return Err(DbError {
                code: None,
                message: "COPY already finished".into(),
                position: None,
            });
        };
        w.write_all(&self.buf).map_err(|e| DbError {
            code: None,
            message: format!("COPY write: {e}"),
            position: None,
        })?;
        self.buf.clear();
        Ok(())
    }
}

impl nsql_core::BulkSink for CopySink<'_> {
    fn push(&mut self, row: &[Value]) -> Result<(), DbError> {
        for (i, v) in row.iter().enumerate() {
            if i > 0 {
                self.buf.push(b'\t');
            }
            match v {
                Value::Null | Value::Cursor(_) => self.buf.extend_from_slice(b"\\N"),
                Value::Bytes(b) => {
                    // bytea hex 표기(`\x…`).
                    self.buf.extend_from_slice(b"\\\\x");
                    for x in b {
                        self.buf.extend_from_slice(format!("{x:02x}").as_bytes());
                    }
                }
                other => Self::escape_into(&mut self.buf, &other.display()),
            }
        }
        self.buf.push(b'\n');
        self.rows += 1;
        if self.buf.len() >= 1 << 16 {
            self.send_buf()?;
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<u64, DbError> {
        self.send_buf()?;
        Ok(self.rows)
    }
    fn commit(&mut self) -> Result<bool, DbError> {
        Ok(false)
    }
    fn rollback(&mut self) -> Result<(), DbError> {
        // 마치지 않고 버리면 서버가 COPY를 중단한다.
        self.writer = None;
        self.buf.clear();
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<u64, DbError> {
        self.send_buf()?;
        match self.writer.take() {
            Some(w) => w.finish().map_err(err),
            None => Ok(0),
        }
    }
}

fn err(e: postgres::Error) -> DbError {
    let (code, message, position) = match e.as_db_error() {
        Some(db) => {
            // T-371: 서버 위치는 1부터 세는 **글자** 인덱스 → `DbError.position`(0부터 글자).
            let pos = match db.position() {
                Some(postgres::error::ErrorPosition::Original(p)) => {
                    Some((*p as usize).saturating_sub(1))
                }
                _ => None,
            };
            let mut m = format!("{}: {}", db.code().code(), db.message());
            if let Some(d) = db.detail() {
                m.push_str("\n  ");
                m.push_str(d);
            }
            if let Some(h) = db.hint() {
                m.push_str("\n  HINT: ");
                m.push_str(h);
            }
            (sqlstate_code(db.code()), m, pos)
        }
        // ★ 원인 사슬을 ": "로 잇는다(155차 · 협업 제안) — 종전엔 "error connecting to server" 한 줄뿐이라 거부 포트 os error ·
        //   TLS 핸드셰이크·인증서 오류 원문이 묻혔다(MySQL은 원인까지 보임).
        None => (None, error_chain(&e), None),
    };
    DbError {
        code,
        message,
        position,
    }
}

/// `Display` + `source()` 사슬("a: b: c" · 같은 글은 한 번만).
fn error_chain(e: &dyn std::error::Error) -> String {
    let mut m = e.to_string();
    let mut cur = e.source();
    while let Some(s) = cur {
        let t = s.to_string();
        if !m.contains(&t) {
            m.push_str(": ");
            m.push_str(&t);
        }
        cur = s.source();
    }
    m
}

/// SQLSTATE 5자(예 `42P01`)를 숫자 코드로 — 상위 2자를 36진으로 읽어 분류만 남긴다(표시는 메시지 앞머리에 문자열 그대로).
fn sqlstate_code(s: &SqlState) -> Option<i64> {
    i64::from_str_radix(s.code(), 36).ok()
}

impl PgSession {
    /// `postgres://user:pass@host:5432/db` — 데이터베이스가 없으면 사용자 이름.
    pub fn connect(spec: &ConnectSpec) -> Result<Self, DbError> {
        let mut cfg = postgres::Config::new();
        cfg.host(spec.host.as_deref().unwrap_or("localhost"));
        cfg.port(spec.port.unwrap_or(5432));
        if let Some(u) = &spec.user {
            cfg.user(u);
        }
        if let Some(p) = &spec.password {
            cfg.password(p);
        }
        match (&spec.database, &spec.user) {
            (Some(db), _) => {
                cfg.dbname(db);
            }
            (None, Some(u)) => {
                cfg.dbname(u);
            }
            _ => {}
        }
        cfg.application_name("nexa-sql");
        cfg.connect_timeout(std::time::Duration::from_secs(15));
        // TCP keepalive(설정 `net.keepalive_secs` · docs/53 §2): 빈 세그먼트라 서버의 유휴 세션 정책을 깨우지 않으면서
        // 끊긴 경로(VPN)를 OS가 알아채 소켓을 오류 상태로 만든다 → `is_alive`가 왕복 없이 안다.
        let ka = KEEPALIVE_SECS.load(std::sync::atomic::Ordering::Relaxed);
        if ka > 0 {
            cfg.keepalives(true);
            cfg.keepalives_idle(std::time::Duration::from_secs(ka));
            cfg.keepalives_interval(std::time::Duration::from_secs(ka.clamp(5, 30)));
            cfg.keepalives_retries(3);
        } else {
            cfg.keepalives(false);
        }
        let notices = std::sync::Arc::new(std::sync::Mutex::new(Notices::default()));
        let n2 = notices.clone();
        cfg.notice_callback(move |e: postgres::error::DbError| {
            // ★ T-266(10-30): 등급 접두는 로케일 무관 영어(`parsed_severity` = 프로토콜 V 필드 · 없으면 서버 글자) — 호스트가
            //   `nsql_run::message_level`로 WARNING/EXCEPTION을 가려 Output 색·표식을 고른다.
            let sev = e.parsed_severity().map_or_else(
                || e.severity().to_string(),
                |s| format!("{s:?}").to_ascii_uppercase(),
            );
            let text = format!("{sev}: {}", e.message());
            if let Ok(mut n) = n2.lock() {
                match &n.sink {
                    Some(s) => s(text),
                    None => n.buf.push(text),
                }
            }
        });
        // ★ T-70(155차): 모드별 커넥터 — disabled = NoTls · 그 밖 = rustls(preferred = SSLRequest 거부면 평문 · required 이상 = 거부면 오류).
        let tls = tls_of(spec)?;
        cfg.ssl_mode(match tls.0 {
            TlsMode::Disabled => postgres::config::SslMode::Disable,
            TlsMode::Preferred => postgres::config::SslMode::Prefer,
            _ => postgres::config::SslMode::Require,
        });
        // 평문·TLS 모두 핸드셰이크·기동까지 상한(`CONNECT_TIMEOUT_SECS`).
        let mut client =
            connect_bounded(cfg.clone(), client_config(tls.0, tls.1.as_deref())?, tls.0)?;
        // `preferred`만 결과가 불확실(서버가 거부하면 평문)하므로 접속 때 한 번 `pg_stat_ssl`로 실제 협상 결과를 설명에 붙인다
        //   (26 §8: 접속당 1회 · 지속 트래픽 아님 · 와이어 호환 서버에 뷰가 없으면 생략). required 이상은 접속 성공 = TLS 확정.
        let mut description = spec.redacted();
        if tls.0 == TlsMode::Preferred {
            if let Some(on) = negotiated_tls(&mut client) {
                description.push_str(if on { " (TLS on)" } else { " (TLS off)" });
            }
        }
        Ok(PgSession {
            client,
            tls,
            description,
            notices,
            max_rows: 0,
            refcursor_expand: true,
            describe_types: true,
            in_txn: false,
            cursor: None,
            next_cursor: 1,
        })
    }
}

// ───────────────────────────────────────────── 값 변환

#[derive(Debug)]
struct Param<'a>(&'a Value);

impl ToSql for Param<'_> {
    fn to_sql(
        &self,
        ty: &Type,
        out: &mut postgres::types::private::BytesMut,
    ) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match self.0 {
            Value::Null => Ok(IsNull::Yes),
            Value::Int(i) => match *ty {
                Type::INT2 => (*i as i16).to_sql(ty, out),
                Type::INT4 => (*i as i32).to_sql(ty, out),
                Type::FLOAT4 => (*i as f32).to_sql(ty, out),
                Type::FLOAT8 => (*i as f64).to_sql(ty, out),
                Type::INT8 => i.to_sql(ty, out),
                _ => i.to_string().to_sql(ty, out),
            },
            Value::Float(f) => match *ty {
                Type::FLOAT4 => (*f as f32).to_sql(ty, out),
                Type::FLOAT8 => f.to_sql(ty, out),
                _ => f.to_string().to_sql(ty, out),
            },
            // ★ 문자열 값은 **텍스트 형식**으로 보낸다(`encode_format`) — 서버가 매개변수 타입(timestamp · date · numeric · uuid …)에
            //   맞춰 스스로 풀이한다. 종전엔 이진 형식으로 글자 바이트를 그대로 넣어 `"DT" = $2`(timestamp)에 '2026-09-26 10:11:12'를
            //   바인드하면 서버가 이진 timestamp로 읽다 실패했다(그리드 편집 E2E ⑥ · 09-26).
            Value::Decimal(d) | Value::Str(d) => {
                out.extend_from_slice(d.as_bytes());
                Ok(IsNull::No)
            }
            Value::Bool(b) => match *ty {
                Type::BOOL => b.to_sql(ty, out),
                _ => b.to_string().to_sql(ty, out),
            },
            Value::Bytes(b) => b.as_slice().to_sql(ty, out),
            Value::Cursor(_) => Ok(IsNull::Yes),
        }
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }

    /// 문자열·정밀 숫자 = 텍스트 형식(서버 풀이) · 그 밖(정수·실수·불·이진) = 이진 형식.
    fn encode_format(&self, _ty: &Type) -> postgres::types::Format {
        match self.0 {
            Value::Decimal(_) | Value::Str(_) => postgres::types::Format::Text,
            _ => postgres::types::Format::Binary,
        }
    }

    postgres::types::to_sql_checked!();
}

#[cfg(test)]
mod param_format_tests {
    use super::*;

    /// 문자열은 텍스트 형식 + 원문 바이트 그대로(서버가 타입에 맞춰 풀이) · 정수는 이진.
    #[test]
    fn str_params_go_as_text() {
        let v = Value::Str("2026-09-26 10:11:12".into());
        assert!(matches!(
            Param(&v).encode_format(&Type::TIMESTAMP),
            postgres::types::Format::Text
        ));
        let mut out = postgres::types::private::BytesMut::new();
        assert!(matches!(
            Param(&v).to_sql(&Type::TIMESTAMP, &mut out),
            Ok(IsNull::No)
        ));
        assert_eq!(&out[..], b"2026-09-26 10:11:12");
        assert!(matches!(
            Param(&Value::Int(3)).encode_format(&Type::INT4),
            postgres::types::Format::Binary
        ));
    }
}

/// 어떤 컬럼이든 받는 디코더 — 자주 쓰는 타입은 값으로 · 모르는 타입은 16진 문자열(타입 이름과 함께 표시).
struct Any(Value);

impl<'a> FromSql<'a> for Any {
    fn from_sql(
        ty: &Type,
        raw: &'a [u8],
    ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        let v = match *ty {
            Type::BOOL => Value::Bool(bool::from_sql(ty, raw)?),
            Type::INT2 => Value::Int(i64::from(i16::from_sql(ty, raw)?)),
            Type::INT4 => Value::Int(i64::from(i32::from_sql(ty, raw)?)),
            Type::INT8 => Value::Int(i64::from_sql(ty, raw)?),
            Type::OID => Value::Int(i64::from(u32::from_sql(ty, raw)?)),
            Type::FLOAT4 => Value::Float(f64::from(f32::from_sql(ty, raw)?)),
            Type::FLOAT8 => Value::Float(f64::from_sql(ty, raw)?),
            Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME | Type::CHAR | Type::UNKNOWN => {
                Value::Str(String::from_sql(ty, raw)?)
            }
            Type::JSON => Value::Str(String::from_utf8_lossy(raw).into_owned()),
            Type::JSONB => {
                Value::Str(String::from_utf8_lossy(raw.get(1..).unwrap_or(raw)).into_owned())
            }
            Type::BYTEA => Value::Bytes(raw.to_vec()),
            Type::NUMERIC => Value::Decimal(decode_numeric(raw)),
            Type::DATE => Value::Str(decode_date(raw)),
            Type::TIMESTAMP => Value::Str(decode_timestamp(raw, false)),
            Type::TIMESTAMPTZ => Value::Str(decode_timestamp(raw, true)),
            Type::TIME => Value::Str(decode_time(raw)),
            Type::UUID => Value::Str(decode_uuid(raw)),
            // 물리 행 식별자(그리드 편집 87 §13-3): ctid = (블록,오프셋) · xmin = 트랜잭션 id — 문자열로 돌려주고 바인드는
            //   `($1::text)::tid`로 받는다.
            Type::TID if raw.len() == 6 => Value::Str(format!(
                "({},{})",
                u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]),
                u16::from_be_bytes([raw[4], raw[5]])
            )),
            Type::XID if raw.len() == 4 => Value::Int(i64::from(u32::from_be_bytes([
                raw[0], raw[1], raw[2], raw[3],
            ]))),
            // ★ T-536: 바인드 있는 조회(확장 질의 = 바이너리)에서도 단순 질의와 같은 글로 — interval · timetz · inet/cidr ·
            //   macaddr · bit · 배열 · enum · 도메인. 그래도 모르는 타입 = 종전대로 `타입:16진`.
            _ => match decode_other(ty, raw) {
                Some(s) => Value::Str(s),
                None => Value::Str(format!(
                    "{}:{}",
                    ty.name(),
                    raw.iter().map(|b| format!("{b:02x}")).collect::<String>()
                )),
            },
        };
        Ok(Any(v))
    }

    fn from_sql_null(_ty: &Type) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        Ok(Any(Value::Null))
    }

    fn accepts(_ty: &Type) -> bool {
        true
    }
}

/// ★ T-536: 흔한 타입 밖의 바이너리 값 → 서버가 단순 질의에서 내는 것과 같은 글(기본 출력 꼴 = `IntervalStyle` postgres ·
/// `DateStyle` ISO 기준). 풀 수 없으면 `None`(호출자가 `타입:16진`으로). 길이가 맞지 않는 값도 `None`.
fn decode_other(ty: &Type, raw: &[u8]) -> Option<String> {
    use postgres::types::Kind;
    match *ty {
        Type::INTERVAL => decode_interval(raw),
        Type::TIMETZ => decode_timetz(raw),
        Type::INET | Type::CIDR => decode_inet(raw),
        Type::MACADDR | Type::MACADDR8 => (raw.len() == 6 || raw.len() == 8).then(|| {
            raw.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        }),
        Type::BIT | Type::VARBIT => decode_bits(raw),
        Type::XML => Some(String::from_utf8_lossy(raw).into_owned()),
        _ => match ty.kind() {
            Kind::Array(elem) => decode_array(elem, raw),
            Kind::Enum(_) => Some(String::from_utf8_lossy(raw).into_owned()),
            Kind::Domain(base) => Any::from_sql(base, raw).ok().and_then(|a| value_text(&a.0)),
            _ => None,
        },
    }
}

/// 값 → 서버 글 꼴(배열 원소 · 도메인용) — 불 = `t`/`f` · 이진 = `\x16진`. NULL · 커서 = `None`.
fn value_text(v: &Value) -> Option<String> {
    Some(match v {
        Value::Null | Value::Cursor(_) => return None,
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Decimal(s) | Value::Str(s) => s.clone(),
        Value::Bool(b) => if *b { "t" } else { "f" }.to_string(),
        Value::Bytes(b) => format!(
            "\\x{}",
            b.iter().map(|x| format!("{x:02x}")).collect::<String>()
        ),
    })
}

/// INTERVAL(마이크로초 i64 · 일 i32 · 월 i32) → `1 year 2 mons 3 days 04:05:06.7`(서버 `IntervalStyle = postgres`와 같은 규칙:
/// 단위는 값이 1이 아니면 복수 · 앞 부분이 음수였고 이 부분이 양수면 `+` · 시각 부분은 0이 아니거나 전부 0일 때).
fn decode_interval(raw: &[u8]) -> Option<String> {
    if raw.len() != 16 {
        return None;
    }
    let (us, days, months) = (be_i64(raw, 0), be_i32(raw, 8), be_i32(raw, 12));
    let mut out = String::new();
    let mut before = false;
    for (v, unit) in [(months / 12, "year"), (months % 12, "mon"), (days, "day")] {
        if v == 0 {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        if before && v > 0 {
            out.push('+');
        }
        out.push_str(&format!("{v} {unit}{}", if v == 1 { "" } else { "s" }));
        before = v < 0;
    }
    if us != 0 || out.is_empty() {
        if !out.is_empty() {
            out.push(' ');
        }
        if us < 0 {
            out.push('-');
        } else if before {
            out.push('+');
        }
        out.push_str(&fmt_time_us(us.unsigned_abs().min(i64::MAX as u64) as i64));
    }
    Some(out)
}

/// TIMETZ(마이크로초 i64 · UTC 서쪽 초 i32) → `10:11:12+05:30`(분이 0이면 `+09` · 초가 있으면 `+05:30:15`).
fn decode_timetz(raw: &[u8]) -> Option<String> {
    if raw.len() != 12 {
        return None;
    }
    let east = -i64::from(be_i32(raw, 8));
    let a = east.abs();
    let mut s = format!(
        "{}{}{:02}",
        fmt_time_us(be_i64(raw, 0)),
        if east < 0 { '-' } else { '+' },
        a / 3600
    );
    if a % 3600 != 0 {
        s.push_str(&format!(":{:02}", (a / 60) % 60));
        if a % 60 != 0 {
            s.push_str(&format!(":{:02}", a % 60));
        }
    }
    Some(s)
}

/// INET · CIDR(패밀리 · 비트 · cidr 여부 · 길이 · 주소) → `192.0.2.1/24` — inet은 호스트 전체 비트면 `/n`을 뗀다 · cidr은 늘 붙인다.
fn decode_inet(raw: &[u8]) -> Option<String> {
    let (family, bits, is_cidr, len) = (*raw.first()?, *raw.get(1)?, *raw.get(2)?, *raw.get(3)?);
    let addr = raw.get(4..)?;
    if addr.len() != usize::from(len) {
        return None;
    }
    let (text, max) = match (family, addr.len()) {
        (2, 4) => (
            std::net::Ipv4Addr::new(addr[0], addr[1], addr[2], addr[3]).to_string(),
            32,
        ),
        (3, 16) => {
            let mut a = [0u8; 16];
            a.copy_from_slice(addr);
            (std::net::Ipv6Addr::from(a).to_string(), 128)
        }
        _ => return None,
    };
    Some(if is_cidr != 0 || bits != max {
        format!("{text}/{bits}")
    } else {
        text
    })
}

/// BIT · VARBIT(비트 수 i32 + 바이트) → `10110`.
fn decode_bits(raw: &[u8]) -> Option<String> {
    if raw.len() < 4 {
        return None;
    }
    let n = usize::try_from(be_i32(raw, 0)).ok()?;
    let data = &raw[4..];
    if data.len() * 8 < n {
        return None;
    }
    Some(
        (0..n)
            .map(|i| {
                if data[i / 8] & (0x80 >> (i % 8)) != 0 {
                    '1'
                } else {
                    '0'
                }
            })
            .collect(),
    )
}

/// 배열(차원 수 · NULL 유무 · 원소 타입 · 차원마다 (길이, 하한) · 원소마다 (길이 i32 = -1이면 NULL, 바이트)) → `{a,"b c",NULL}`.
/// 다차원 = 중첩 중괄호 · 하한이 1이 아닌 배열의 `[2:3]=` 머리는 붙이지 않는다(드문 경우 · 값은 같다).
/// 원소를 풀 수 없으면 `None`(통째로 16진).
fn decode_array(elem: &Type, raw: &[u8]) -> Option<String> {
    if raw.len() < 12 {
        return None;
    }
    let ndim = usize::try_from(be_i32(raw, 0)).ok()?;
    if ndim == 0 {
        return Some("{}".into());
    }
    if ndim > 6 || raw.len() < 12 + ndim * 8 {
        return None;
    }
    let dims: Vec<usize> = (0..ndim)
        .map(|d| usize::try_from(be_i32(raw, 12 + d * 8)).ok())
        .collect::<Option<_>>()?;
    let total = dims.iter().try_fold(1usize, |a, d| a.checked_mul(*d))?;
    let mut at = 12 + ndim * 8;
    let mut items: Vec<String> = Vec::with_capacity(total.min(4096));
    for _ in 0..total {
        let len = be_i32(raw.get(at..at + 4)?, 0);
        at += 4;
        if len < 0 {
            items.push("NULL".into());
            continue;
        }
        let data = raw.get(at..at + len as usize)?;
        at += len as usize;
        let v = Any::from_sql(elem, data).ok()?.0;
        // 풀지 못해 `타입:16진`이 된 원소가 섞이면 배열 글이 거짓이 된다 → 통째로 포기.
        if matches!(&v, Value::Str(s) if !is_known(elem) && s.starts_with(&format!("{}:", elem.name())))
        {
            return None;
        }
        items.push(array_quote(&value_text(&v)?));
    }
    // 차원대로 중괄호를 친다(마지막 차원부터 묶어 올린다).
    let mut level = items;
    for d in dims.iter().rev() {
        if *d == 0 {
            return Some("{}".into());
        }
        level = level
            .chunks(*d)
            .map(|c| format!("{{{}}}", c.join(",")))
            .collect();
    }
    level.into_iter().next()
}

/// 이 디코더가 글로 풀 줄 아는 원소 타입인가(배열 원소가 16진으로 떨어졌는지 가리는 데 쓴다).
fn is_known(ty: &Type) -> bool {
    use postgres::types::Kind;
    !matches!(ty.kind(), Kind::Simple) || decode_other(ty, &[]).is_some() || {
        matches!(
            *ty,
            Type::BOOL
                | Type::INT2
                | Type::INT4
                | Type::INT8
                | Type::OID
                | Type::FLOAT4
                | Type::FLOAT8
                | Type::TEXT
                | Type::VARCHAR
                | Type::BPCHAR
                | Type::NAME
                | Type::CHAR
                | Type::UNKNOWN
                | Type::JSON
                | Type::JSONB
                | Type::BYTEA
                | Type::NUMERIC
                | Type::DATE
                | Type::TIMESTAMP
                | Type::TIMESTAMPTZ
                | Type::TIME
                | Type::UUID
                | Type::INTERVAL
                | Type::TIMETZ
                | Type::INET
                | Type::CIDR
                | Type::MACADDR
                | Type::MACADDR8
                | Type::BIT
                | Type::VARBIT
                | Type::XML
        )
    }
}

/// 배열 원소 글의 따옴표 규칙(서버 `array_out`): 빈 글 · `NULL`(대소문자 무시) · 중괄호 · 쉼표 · 따옴표 · 역슬래시 · 공백이 있으면
/// 큰따옴표로 싸고 `"` · `\`를 역슬래시로 막는다.
fn array_quote(s: &str) -> String {
    let need = s.is_empty()
        || s.eq_ignore_ascii_case("null")
        || s.chars()
            .any(|c| matches!(c, '{' | '}' | ',' | '"' | '\\') || c.is_whitespace());
    if !need {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

fn be_i16(b: &[u8], at: usize) -> i16 {
    i16::from_be_bytes([b[at], b[at + 1]])
}
fn be_i32(b: &[u8], at: usize) -> i32 {
    i32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn be_i64(b: &[u8], at: usize) -> i64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    i64::from_be_bytes(a)
}

/// NUMERIC 바이너리(ndigits · weight · sign · dscale · base-10000 자리) → 십진 문자열.
fn decode_numeric(raw: &[u8]) -> String {
    if raw.len() < 8 {
        return String::new();
    }
    let ndigits = be_i16(raw, 0) as usize;
    let weight = be_i16(raw, 2) as i32;
    let sign = be_i16(raw, 4) as u16;
    let dscale = be_i16(raw, 6) as usize;
    if sign == 0xC000 {
        return "NaN".into();
    }
    if raw.len() < 8 + ndigits * 2 {
        return String::new();
    }
    let digits: Vec<i16> = (0..ndigits).map(|i| be_i16(raw, 8 + i * 2)).collect();
    let mut int_part = String::new();
    let mut frac_part = String::new();
    // weight = 최상위 자리(base 10000)의 지수. weight >= 0 이면 정수부에 weight+1 자리.
    let int_groups = if weight >= 0 { weight as usize + 1 } else { 0 };
    for i in 0..int_groups {
        let d = digits.get(i).copied().unwrap_or(0);
        if i == 0 {
            int_part.push_str(&d.to_string());
        } else {
            int_part.push_str(&format!("{d:04}"));
        }
    }
    if int_part.is_empty() {
        int_part.push('0');
    }
    // 소수부: weight < 0 이면 앞에 0000 그룹이 (-weight-1)개.
    let mut idx = int_groups;
    if weight < 0 {
        for _ in 0..(-weight - 1) {
            frac_part.push_str("0000");
        }
    }
    while idx < ndigits {
        frac_part.push_str(&format!("{:04}", digits[idx]));
        idx += 1;
    }
    let mut s = String::new();
    if sign == 0x4000 {
        s.push('-');
    }
    s.push_str(int_part.trim_start_matches('0'));
    if s.is_empty() || s == "-" {
        s.push('0');
    }
    if dscale > 0 {
        frac_part.truncate(dscale);
        while frac_part.len() < dscale {
            frac_part.push('0');
        }
        s.push('.');
        s.push_str(&frac_part);
    }
    s
}

/// 2000-01-01 기준 일수 → `YYYY-MM-DD`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant의 days_from_civil 역함수(1970 기준) — PG 기준일(2000-01-01 = 10957일)을 더한다.
    let z = days + 10957 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn decode_date(raw: &[u8]) -> String {
    if raw.len() < 4 {
        return String::new();
    }
    let d = be_i32(raw, 0);
    match d {
        i32::MAX => "infinity".into(),
        i32::MIN => "-infinity".into(),
        _ => {
            let (y, m, dd) = civil_from_days(i64::from(d));
            format!("{y:04}-{m:02}-{dd:02}")
        }
    }
}

fn decode_timestamp(raw: &[u8], tz: bool) -> String {
    if raw.len() < 8 {
        return String::new();
    }
    let us = be_i64(raw, 0);
    match us {
        i64::MAX => return "infinity".into(),
        i64::MIN => return "-infinity".into(),
        _ => {}
    }
    let days = us.div_euclid(86_400_000_000);
    let rem = us.rem_euclid(86_400_000_000);
    let (y, m, d) = civil_from_days(days);
    let mut s = format!("{y:04}-{m:02}-{d:02} {}", fmt_time_us(rem));
    if tz {
        s.push_str("+00");
    }
    s
}

fn fmt_time_us(us: i64) -> String {
    let h = us / 3_600_000_000;
    let mi = (us / 60_000_000) % 60;
    let sec = (us / 1_000_000) % 60;
    let frac = us % 1_000_000;
    if frac == 0 {
        format!("{h:02}:{mi:02}:{sec:02}")
    } else {
        let f = format!("{frac:06}");
        format!("{h:02}:{mi:02}:{sec:02}.{}", f.trim_end_matches('0'))
    }
}

fn decode_time(raw: &[u8]) -> String {
    if raw.len() < 8 {
        return String::new();
    }
    fmt_time_us(be_i64(raw, 0))
}

fn decode_uuid(raw: &[u8]) -> String {
    if raw.len() != 16 {
        return String::new();
    }
    let h: Vec<String> = raw.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        h[0..4].concat(),
        h[4..6].concat(),
        h[6..8].concat(),
        h[8..10].concat(),
        h[10..16].concat()
    )
}

// ───────────────────────────────────────────── 실행

/// 결과 행이 있을 법한 문장(확장 프로토콜에서 `query` vs `execute` 선택).
fn returns_rows(sql: &str) -> bool {
    let up = sql.trim_start().to_ascii_uppercase();
    let head = up.split_whitespace().next().unwrap_or("");
    matches!(
        head,
        "SELECT" | "WITH" | "SHOW" | "EXPLAIN" | "VALUES" | "TABLE" | "CALL" | "FETCH"
    ) || up.contains(" RETURNING ")
}

/// 서버 커서로 감쌀 수 있는 문장인가 — 파라미터 없는 SELECT/WITH/VALUES/TABLE(`DECLARE … FOR`가 받는 형태).
fn cursorable(sql: &str) -> bool {
    let up = sql.trim_start().to_ascii_uppercase();
    let head = up.split_whitespace().next().unwrap_or("");
    matches!(head, "SELECT" | "WITH" | "VALUES" | "TABLE") && !up.contains(" INTO ") && !writes(sql)
}

/// 조회 머리로 시작하지만 **데이터를 바꾸는** 문장인가 — 데이터를 바꾸는 CTE(`WITH d AS (DELETE … RETURNING *) SELECT …`).
/// 서버는 이런 문장의 커서를 거절한다(`0A000: DECLARE CURSOR must not contain data-modifying statements in WITH` · T-569
/// 12-11 실서버) → 커서 없이 그대로 보낸다(결과는 한 번에 온다 · 바뀐 행 수만큼이라 페이지가 필요 없다).
fn writes(sql: &str) -> bool {
    use nsql_core::TxClass;
    let class = TxClass::of_sql_in(sql, Some(nsql_core::Dialect::Postgres));
    matches!(class, TxClass::Insert | TxClass::Update | TxClass::Delete) || class.is_ddl()
}

/// 트랜잭션 경계 문장의 머리 → `Some(true)` = 열림 · `Some(false)` = 닫힘 · `None` = 무관.
fn txn_boundary(sql: &str) -> Option<bool> {
    let up = strip_semicolon(sql).to_ascii_uppercase();
    let mut it = up.split_whitespace();
    let head = it.next().unwrap_or("");
    match head {
        "BEGIN" => Some(true),
        "START" if it.next() == Some("TRANSACTION") => Some(true),
        "COMMIT" | "END" | "ROLLBACK" | "ABORT" => Some(false),
        _ => None,
    }
}

/// 뒤의 `;`를 뗀 본문.
fn strip_semicolon(sql: &str) -> &str {
    let mut s = sql.trim();
    while let Some(rest) = s.strip_suffix(';') {
        s = rest.trim_end();
    }
    s
}

/// 열 타입 조회(T-566)의 고정 문장들 — 커서 이름 · 세이브포인트 이름은 드라이버 것.
const DESCRIBE_SQL: &str = "FETCH FORWARD 0 FROM nsql_cur";
const DESCRIBE_SAVEPOINT: &str = "SAVEPOINT nsql_describe";
const DESCRIBE_ROLLBACK: &str = "ROLLBACK TO SAVEPOINT nsql_describe";
const DESCRIBE_RELEASE: &str = "RELEASE SAVEPOINT nsql_describe";

fn declare_sql(sql: &str) -> String {
    format!(
        "DECLARE {CURSOR_NAME} NO SCROLL CURSOR WITHOUT HOLD FOR {}",
        strip_semicolon(sql)
    )
}

/// `n` 0 = 남은 전부.
fn fetch_sql(n: usize) -> String {
    if n == 0 {
        format!("FETCH FORWARD ALL FROM {CURSOR_NAME}")
    } else {
        format!("FETCH FORWARD {n} FROM {CURSOR_NAME}")
    }
}

fn close_sql() -> String {
    format!("CLOSE {CURSOR_NAME}")
}

// ───────────── refcursor → 결과 집합(T-150 · docs/63 §3-1) ─────────────

/// 커서 이름을 찾아볼 결과의 행 수 상한 — 커서를 돌려주는 호출은 몇 줄이다(큰 조회 결과를 훑지 않는다).
const REFCURSOR_SCAN_ROWS: usize = 32;
/// 식별자 길이 상한(PostgreSQL `NAMEDATALEN` - 1).
const IDENT_MAX: usize = 63;

/// 이 결과가 **커서 이름을 담고 있을 수도 있는가** — 있으면 후보(셀 순서 · 중복 없음)를 돌려준다. 순수 판정:
/// 문장에 호출 괄호가 있고 · 결과가 작고 · 셀이 짧은 글자이며 숫자가 아니다. 후보가 진짜 열린 커서인지는 `pg_cursors`가 가린다
/// (단순 질의 경로에는 열 타입이 없다 — `refcursor` 타입으로는 가릴 수 없어서 이름으로 가린다).
fn cursor_candidates(sql: &str, rs: &ResultSet) -> Vec<String> {
    if !sql.contains('(') || rs.rows.is_empty() || rs.rows.len() > REFCURSOR_SCAN_ROWS {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for row in &rs.rows {
        for v in row {
            let Value::Str(s) = v else { continue };
            if s.is_empty() || s.len() > IDENT_MAX || s.parse::<f64>().is_ok() {
                continue;
            }
            if !out.iter().any(|x| x == s) {
                out.push(s.clone());
            }
        }
    }
    out
}

/// 식별자 인용(`"` → `""`).
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// 커서에서 행을 꺼내는 문장 — `max` 0 = 전부.
fn fetch_in_sql(name: &str, max: usize) -> String {
    if max == 0 {
        format!("FETCH ALL IN {}", quote_ident(name))
    } else {
        format!("FETCH FORWARD {max} IN {}", quote_ident(name))
    }
}

/// 드라이버가 트랜잭션으로 감싸도 되는 문장인가 — refcursor는 **만든 트랜잭션 안에서만** 산다. 자동 커밋이면 호출과 FETCH를
/// 한 트랜잭션으로 묶어야 한다. `CALL`은 감싸지 않는다(프로시저가 안에서 COMMIT하면 명시적 트랜잭션 블록에서 실패한다 —
/// 그 경우는 사용자가 수동 커밋·`BEGIN`으로 연다 · psql도 같다).
fn wrappable(sql: &str) -> bool {
    let up = sql.trim_start().to_ascii_uppercase();
    let head = up.split_whitespace().next().unwrap_or("");
    matches!(head, "SELECT" | "WITH" | "VALUES") && sql.contains('(')
}

/// 결과가 **커서 이름뿐**인가(모든 셀이 풀어 낸 커서) — 그러면 이름 표는 빼고 커서의 내용만 보여 준다.
fn only_cursor_names(rs: &ResultSet, opened: &[String]) -> bool {
    !rs.rows.is_empty()
        && rs.rows.iter().all(|row| {
            !row.is_empty()
                && row
                    .iter()
                    .all(|v| matches!(v, Value::Str(s) if opened.iter().any(|o| o == s)))
        })
}

/// `DECLARE … FOR ` 접두 길이(오류 위치를 원문 기준으로 되돌릴 때).
fn declare_prefix_len() -> usize {
    declare_sql("").len()
}

fn rows_to_result_set(rows: &[postgres::Row]) -> ResultSet {
    let Some(first) = rows.first() else {
        return ResultSet::default();
    };
    let columns: Vec<Column> = first
        .columns()
        .iter()
        .map(|c| Column {
            name: c.name().to_string(),
            type_name: c.type_().name().to_string(),
        })
        .collect();
    let data = rows
        .iter()
        .map(|r| {
            (0..columns.len())
                .map(|i| r.try_get::<_, Any>(i).map_or(Value::Null, |a| a.0))
                .collect()
        })
        .collect();
    ResultSet {
        columns,
        rows: data,
    }
}

/// `CancelToken::cancel_query` — 별도 짧은 접속으로 서버에 취소 요청(문장은 `57014`로 끝난다).
struct PgCancel(postgres::CancelToken, (TlsMode, Option<std::path::PathBuf>));

impl nsql_core::CancelHandle for PgCancel {
    fn cancel(&self) -> Result<(), DbError> {
        // 취소 접속도 세션과 같은 TLS(서버가 hostssl만 허용하면 평문 취소는 거부된다 · T-70).
        match client_config(self.1 .0, self.1 .1.as_deref())? {
            None => self.0.cancel_query(NoTls).map_err(err),
            Some(c) => self.0.cancel_query(MakeRustlsConnect::new(c)).map_err(err),
        }
    }
}

impl Session for PgSession {
    fn copy_out(
        &mut self,
        sql: &str,
        csv: bool,
        out: &mut dyn std::io::Write,
    ) -> Result<u64, DbError> {
        let stmt = if csv {
            format!(
                "COPY ({}) TO STDOUT WITH (FORMAT csv, HEADER)",
                sql.trim().trim_end_matches(';')
            )
        } else {
            format!("COPY ({}) TO STDOUT", sql.trim().trim_end_matches(';'))
        };
        let mut reader = self.client.copy_out(stmt.as_str()).map_err(err)?;
        let n = std::io::copy(&mut reader, out).map_err(|e| DbError {
            code: None,
            message: format!("COPY TO: {e}"),
            position: None,
        })?;
        // 행 수는 스트림 줄 수로 세지 않는다(값 안 줄바꿈) — 바이트 수 대신 서버 보고가 없어 0 이상 보장만 · 호출자는 줄 수를 센다.
        Ok(n)
    }
    fn bulk_begin<'a>(
        &'a mut self,
        table: &str,
        cols: &[String],
        _types: &[String],
        _opts: &nsql_core::BulkOpts,
    ) -> Result<Box<dyn nsql_core::BulkSink + 'a>, DbError> {
        let list = cols
            .iter()
            .map(|c| format!("\"{}\"", c.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!("COPY {table} ({list}) FROM STDIN");
        let writer = self.client.copy_in(sql.as_str()).map_err(err)?;
        Ok(Box::new(CopySink {
            writer: Some(writer),
            buf: Vec::with_capacity(1 << 16),
            rows: 0,
        }))
    }
    /// 소켓이 닫힌 것을 클라이언트가 알았는가(왕복 0 · keepalive가 끊김을 잡으면 여기서 드러난다).
    fn is_alive(&self) -> bool {
        !self.client.is_closed()
    }

    fn cancel_handle(&self) -> Option<std::sync::Arc<dyn nsql_core::CancelHandle>> {
        Some(std::sync::Arc::new(PgCancel(
            self.client.cancel_token(),
            self.tls.clone(),
        )))
    }

    fn dialect(&self) -> Dialect {
        Dialect::Postgres
    }

    fn describe(&self) -> String {
        self.description.clone()
    }

    fn set_message_sink(&mut self, sink: Option<nsql_core::MessageSink>) {
        if let Ok(mut n) = self.notices.lock() {
            n.sink = sink;
        }
    }

    fn execute(&mut self, req: &ExecRequest) -> Result<ExecResult, DbError> {
        let r = self.execute_inner(req);
        if r.is_ok() {
            if let Some(open) = txn_boundary(&req.sql) {
                self.in_txn = open;
                if !open {
                    self.cursor = None; // 사용자의 COMMIT/ROLLBACK = WITHOUT HOLD 커서 소멸
                }
            }
        }
        let mut result = r?;
        if let Ok(mut n) = self.notices.lock() {
            result.messages.append(&mut n.buf);
        }
        Ok(result)
    }

    fn set_option(&mut self, name: &str, value: &str) -> Result<(), DbError> {
        match name {
            "max_rows" => self.max_rows = value.parse().unwrap_or(0),
            "refcursor_expand" => self.refcursor_expand = value != "off",
            "describe_types" => self.describe_types = value != "off",
            // 기본 스키마 = `search_path`(`?schema=` · 사용자 09-18) — 뒤에 public을 남겨 공용 객체는 그대로 보이게.
            "schema" => {
                let sql = format!("SET search_path TO \"{}\", public", value.replace('"', ""));
                self.client.simple_query(&sql).map_err(err)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn cursor_supported(&self) -> bool {
        true
    }

    fn fetch_next(&mut self, h: CursorHandle, max: usize) -> Result<(ResultSet, bool), DbError> {
        if !self.cursor.as_ref().is_some_and(|c| c.id == h.0) {
            return Err(DbError {
                code: None,
                message: format!("cursor #{} is not open", h.0),
                position: None,
            });
        }
        let carry_n = usize::from(self.cursor.as_ref().is_some_and(|c| c.carry.is_some()));
        // 상한+1을 받아 마지막 한 행으로 "더 있음"을 판정(carry 포함).
        let want = if max == 0 {
            0
        } else {
            max + 1 - carry_n.min(max + 1)
        };
        let fetched = match self.simple_rows(&fetch_sql(want)) {
            Ok(x) => x,
            Err(e) => {
                self.close_open_cursor();
                return Err(e);
            }
        };
        let Some(cur) = self.cursor.as_mut() else {
            return Err(DbError {
                code: None,
                message: format!("cursor #{} is not open", h.0),
                position: None,
            });
        };
        let mut rows: Vec<Vec<Value>> = cur.carry.take().into_iter().collect();
        let (cols, data) = fetched;
        if cur.columns.is_empty() {
            cur.columns = cols;
        }
        rows.extend(data);
        let more = max > 0 && rows.len() > max;
        if more {
            cur.carry = rows.pop();
        }
        let columns = cur.columns.clone();
        if !more {
            self.close_open_cursor();
        }
        Ok((ResultSet { columns, rows }, more))
    }

    fn close_cursor(&mut self, h: CursorHandle) -> Result<(), DbError> {
        if self.cursor.as_ref().is_some_and(|c| c.id == h.0) {
            self.close_open_cursor();
        }
        Ok(())
    }

    fn fetch_cursor(&mut self, _cursor: CursorId) -> Result<ResultSet, DbError> {
        Err(DbError {
            code: None,
            message:
                "PostgreSQL: refcursor는 같은 트랜잭션 안에서 FETCH ALL FROM <name>으로 읽으세요"
                    .into(),
            position: None,
        })
    }

    fn commit(&mut self) -> Result<(), DbError> {
        self.close_open_cursor();
        self.in_txn = false;
        self.client.simple_query("COMMIT").map(|_| ()).map_err(err)
    }

    fn rollback(&mut self) -> Result<(), DbError> {
        self.close_open_cursor();
        self.in_txn = false;
        self.client
            .simple_query("ROLLBACK")
            .map(|_| ())
            .map_err(err)
    }
}

impl PgSession {
    /// 단순 질의 1회 → (컬럼, 행) — 첫 결과 집합만(커서 FETCH용).
    fn simple_rows(&mut self, sql: &str) -> Result<(Vec<Column>, Vec<Vec<Value>>), DbError> {
        let msgs = self.client.simple_query(sql).map_err(err)?;
        let mut columns: Vec<Column> = Vec::new();
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for m in msgs {
            match m {
                SimpleQueryMessage::RowDescription(desc) => {
                    columns = desc
                        .iter()
                        .map(|c| Column {
                            name: c.name().to_string(),
                            type_name: String::new(),
                        })
                        .collect();
                }
                SimpleQueryMessage::Row(r) => {
                    if columns.is_empty() {
                        columns = r
                            .columns()
                            .iter()
                            .map(|c| Column {
                                name: c.name().to_string(),
                                type_name: String::new(),
                            })
                            .collect();
                    }
                    rows.push(
                        (0..columns.len())
                            .map(|i| r.get(i).map_or(Value::Null, |s| Value::Str(s.to_string())))
                            .collect(),
                    );
                }
                _ => {}
            }
        }
        Ok((columns, rows))
    }

    /// 열린 커서를 닫는다(`CLOSE` · 우리가 연 트랜잭션이면 `COMMIT`) — 오류는 무시(이미 소멸했을 수 있다).
    fn close_open_cursor(&mut self) {
        if let Some(c) = self.cursor.take() {
            let _ = self.client.simple_query(&close_sql());
            if c.own_txn {
                let _ = self.client.simple_query("COMMIT");
            }
        }
    }

    /// 서버 커서로 조회(파라미터 없는 SELECT · 상한 > 0). 상한+1행을 받아 남은 행이 있으면 커서를 열어 둔다.
    fn execute_cursor(&mut self, sql: &str) -> Result<ExecResult, DbError> {
        self.close_open_cursor();
        let own_txn = !self.in_txn;
        if own_txn {
            self.client.simple_query("BEGIN").map_err(err)?;
        }
        if let Err(e) = self.client.simple_query(&declare_sql(sql)) {
            if own_txn {
                let _ = self.client.simple_query("ROLLBACK");
            }
            let mut d = err(e);
            // 오류 위치를 원문 기준으로.
            if let Some(p) = d.position.as_mut() {
                *p = p.saturating_sub(declare_prefix_len());
            }
            return Err(d);
        }
        let types = self.cursor_types();
        let max = self.max_rows;
        // 타입을 받았으면 세이브포인트가 남아 있다 → 해제를 첫 FETCH와 **한 번에** 보낸다(왕복을 늘리지 않는다 · 결과는 FETCH 것만 읽힌다).
        let first = if types.is_some() {
            format!("{DESCRIBE_RELEASE}; {}", fetch_sql(max + 1))
        } else {
            fetch_sql(max + 1)
        };
        let (mut columns, mut rows) = match self.simple_rows(&first) {
            Ok(x) => x,
            Err(e) => {
                let _ = self.client.simple_query(&close_sql());
                if own_txn {
                    let _ = self.client.simple_query("ROLLBACK");
                }
                return Err(e);
            }
        };
        // 열 수가 맞을 때만 타입 이름을 붙인다(값은 글 그대로 — 호스트는 "글로 온 결과"임을 따로 안다).
        if let Some(t) = types.filter(|t| t.len() == columns.len()) {
            for (c, name) in columns.iter_mut().zip(t) {
                c.type_name = name;
            }
        }
        let mut result = ExecResult::default();
        if rows.len() > max {
            let carry = rows.pop();
            let id = self.next_cursor;
            self.next_cursor += 1;
            self.cursor = Some(PgCursor {
                id,
                own_txn,
                columns: columns.clone(),
                carry,
            });
            result.pending = Some(CursorHandle(id));
            result.result_sets.push(ResultSet { columns, rows });
        } else {
            result.result_sets.push(ResultSet { columns, rows });
            // ★ 돌려받은 refcursor는 **이 트랜잭션이 끝나기 전에** 풀어 낸다(T-150).
            self.expand_refcursors(sql, &mut result);
            let _ = self.client.simple_query(&close_sql());
            if own_txn {
                let _ = self.client.simple_query("COMMIT");
            }
        }
        Ok(result)
    }

    /// ★ 열린 커서의 **열 타입 이름**(T-566): 단순 질의는 값을 글로 주고 라이브러리는 열 이름만 넘긴다 → 수 열의 필터 · 정렬이
    /// 글자 순이 됐다. 커서를 연 직후 `FETCH FORWARD 0 FROM nsql_cur`를 **준비만**(Parse + Describe · 실행 없음 · 왕복 1) 해서 결과 열의
    /// 타입을 받는다 — 사용자 SQL이 아니라 우리가 만든 고정 문장이라 사용자 SQL 때문에 실패하지 않는다. 그래도 실패하면 트랜잭션이
    /// 중단 상태가 되므로(미커밋 변경을 잃는다) **세이브포인트로 감싼다**: 실패 = 세이브포인트로 되돌리고(커서는 그 앞에 열려 남는다)
    /// 이 세션에서는 다시 묻지 않는다. 추가 왕복 = 세이브포인트 1 + 준비 1(해제는 부른 쪽이 첫 FETCH와 함께 보낸다) — 설정으로 끌 수 있다.
    /// `Some` = 세이브포인트가 **아직 남아 있다**(부른 쪽이 해제) · `None` = 남은 것 없음.
    fn cursor_types(&mut self) -> Option<Vec<String>> {
        if !self.describe_types {
            return None;
        }
        self.client.simple_query(DESCRIBE_SAVEPOINT).ok()?;
        match self.client.prepare(DESCRIBE_SQL) {
            Ok(st) => {
                let names = st
                    .columns()
                    .iter()
                    .map(|c| c.type_().name().to_string())
                    .collect();
                // 세이브포인트 해제는 부른 쪽이 첫 FETCH와 함께 보낸다.
                Some(names)
            }
            Err(_) => {
                self.describe_types = false;
                let _ = self.client.simple_query(DESCRIBE_ROLLBACK);
                let _ = self.client.simple_query(DESCRIBE_RELEASE);
                None
            }
        }
    }

    /// 결과 속의 커서 이름을 그 커서의 **내용**으로 바꾼다(T-150): 후보 → `pg_cursors`로 확인 → `FETCH … IN "이름"` → `CLOSE`.
    /// 트랜잭션 안에서만 부른다(커서가 살아 있는 동안). 이름뿐인 결과(`SELECT f()`)는 이름 표를 빼고 내용만 · 섞여 있으면 뒤에 덧붙인다.
    /// 실패는 조용히 — 원래 결과(이름)는 그대로 남는다.
    fn expand_refcursors(&mut self, sql: &str, result: &mut ExecResult) {
        if !self.refcursor_expand || result.pending.is_some() || result.result_sets.len() != 1 {
            return;
        }
        let cands = cursor_candidates(sql, &result.result_sets[0]);
        if cands.is_empty() {
            return;
        }
        let Ok((_, open)) = self.simple_rows("SELECT name FROM pg_cursors") else {
            return;
        };
        let open: Vec<String> = open
            .into_iter()
            .filter_map(|r| match r.into_iter().next() {
                Some(Value::Str(s)) if s != CURSOR_NAME => Some(s),
                _ => None,
            })
            .collect();
        let names: Vec<String> = cands.into_iter().filter(|c| open.contains(c)).collect();
        if names.is_empty() {
            return;
        }
        let max = self.max_rows;
        let mut sets: Vec<(String, ResultSet)> = Vec::with_capacity(names.len());
        for name in &names {
            match self.simple_rows(&fetch_in_sql(name, max)) {
                Ok((columns, rows)) => sets.push((name.clone(), ResultSet { columns, rows })),
                Err(_) => return, // 원래 결과를 그대로 둔다.
            }
            let _ = self
                .client
                .simple_query(&format!("CLOSE {}", quote_ident(name)));
        }
        if only_cursor_names(&result.result_sets[0], &names) {
            result.result_sets.clear();
        }
        result.result_labels = vec![None; result.result_sets.len()];
        for (name, rs) in sets {
            result.result_sets.push(rs);
            result.result_labels.push(Some(name));
        }
    }

    fn execute_inner(&mut self, req: &ExecRequest) -> Result<ExecResult, DbError> {
        if req.params.is_empty() && self.max_rows > 0 && cursorable(&req.sql) {
            return self.execute_cursor(&req.sql);
        }
        // refcursor(T-150): 커서는 만든 트랜잭션 안에서만 산다 — 자동 커밋이면 호출과 FETCH를 한 트랜잭션으로 묶는다.
        let wrap = !self.in_txn && wrappable(&req.sql);
        if wrap {
            self.client.simple_query("BEGIN").map_err(err)?;
        }
        match self.execute_plain(req) {
            Ok(mut result) => {
                if wrap || self.in_txn {
                    self.expand_refcursors(&req.sql, &mut result);
                }
                if wrap {
                    self.client.simple_query("COMMIT").map_err(err)?;
                }
                Ok(result)
            }
            Err(e) => {
                if wrap {
                    let _ = self.client.simple_query("ROLLBACK");
                }
                Err(e)
            }
        }
    }

    /// 커서 경로가 아닌 실행(단순 질의 · 바인드 질의).
    fn execute_plain(&mut self, req: &ExecRequest) -> Result<ExecResult, DbError> {
        let mut result = ExecResult::default();
        if req.params.is_empty() {
            // 단순 질의 프로토콜 — 텍스트 셀 · 여러 결과 집합 · 행 수.
            let msgs = self.client.simple_query(&req.sql).map_err(err)?;
            let mut columns: Vec<Column> = Vec::new();
            let mut rows: Vec<Vec<Value>> = Vec::new();
            for m in msgs {
                match m {
                    SimpleQueryMessage::Row(r) => {
                        if columns.is_empty() {
                            columns = r
                                .columns()
                                .iter()
                                .map(|c| Column {
                                    name: c.name().to_string(),
                                    type_name: String::new(),
                                })
                                .collect();
                        }
                        rows.push(
                            (0..columns.len())
                                .map(|i| {
                                    r.get(i).map_or(Value::Null, |s| Value::Str(s.to_string()))
                                })
                                .collect(),
                        );
                    }
                    SimpleQueryMessage::CommandComplete(n) => {
                        if !columns.is_empty() {
                            result.result_sets.push(ResultSet {
                                columns: std::mem::take(&mut columns),
                                rows: std::mem::take(&mut rows),
                            });
                        } else {
                            result.rows_affected = Some(n);
                        }
                    }
                    SimpleQueryMessage::RowDescription(desc) => {
                        columns = desc
                            .iter()
                            .map(|c| Column {
                                name: c.name().to_string(),
                                type_name: String::new(),
                            })
                            .collect();
                    }
                    _ => {}
                }
            }
            if !columns.is_empty() || !rows.is_empty() {
                result.result_sets.push(ResultSet { columns, rows });
            }
            return Ok(result);
        }
        let params: Vec<Param<'_>> = req.params.iter().map(|p| Param(&p.value)).collect();
        let refs: Vec<&(dyn ToSql + Sync)> =
            params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();
        if returns_rows(&req.sql) {
            let rows = self.client.query(req.sql.as_str(), &refs).map_err(err)?;
            result.result_sets.push(rows_to_result_set(&rows));
        } else {
            let n = self.client.execute(req.sql.as_str(), &refs).map_err(err)?;
            result.rows_affected = Some(n);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_binary_decodes() {
        // 1234.5 → ndigits 2, weight 0, sign 0, dscale 1, digits [1234, 5000]
        let raw = [0, 2, 0, 0, 0, 0, 0, 1, 0x04, 0xD2, 0x13, 0x88];
        assert_eq!(decode_numeric(&raw), "1234.5");
        // -0.05 → ndigits 1, weight -1, sign 0x4000, dscale 2, digits [500]
        let raw = [0, 1, 0xFF, 0xFF, 0x40, 0, 0, 2, 0x01, 0xF4];
        assert_eq!(decode_numeric(&raw), "-0.05");
        // 0 → ndigits 0 weight 0 sign 0 dscale 0
        assert_eq!(decode_numeric(&[0, 0, 0, 0, 0, 0, 0, 0]), "0");
    }

    #[test]
    fn dates_and_timestamps_decode() {
        assert_eq!(decode_date(&0i32.to_be_bytes()), "2000-01-01");
        assert_eq!(decode_date(&9700i32.to_be_bytes()), "2026-07-23");
        let us: i64 = 9700 * 86_400_000_000 + 3_723_000_500; // 01:02:03.0005
        assert_eq!(
            decode_timestamp(&us.to_be_bytes(), false),
            "2026-07-23 01:02:03.0005"
        );
        assert_eq!(decode_date(&(-1i32).to_be_bytes()), "1999-12-31");
    }

    /// refcursor 후보(T-150): 호출 괄호가 있는 작은 결과의 **짧은 글자 셀**만 · 숫자·빈 글·긴 글·큰 결과는 아니다 · 중복은 한 번.
    #[test]
    fn refcursor_candidates_and_helpers() {
        let rs = |rows: Vec<Vec<Value>>| ResultSet {
            columns: vec![Column {
                name: "f".into(),
                type_name: String::new(),
            }],
            rows,
        };
        let s = |x: &str| Value::Str(x.into());
        let one = rs(vec![vec![s("<unnamed portal 1>")]]);
        assert_eq!(
            cursor_candidates("select f()", &one),
            vec!["<unnamed portal 1>"]
        );
        assert!(
            cursor_candidates("select name from t", &one).is_empty(),
            "호출 괄호가 없으면 찾지 않는다"
        );
        let mixed = rs(vec![
            vec![s("cur_a"), s("42"), Value::Null, s("")],
            vec![s("cur_a"), s("3.5"), s("cur_b"), s(&"x".repeat(64))],
        ]);
        assert_eq!(
            cursor_candidates("select f(), n", &mixed),
            vec!["cur_a", "cur_b"]
        );
        let big = rs((0..REFCURSOR_SCAN_ROWS + 1).map(|_| vec![s("c")]).collect());
        assert!(cursor_candidates("select f()", &big).is_empty());
        assert!(cursor_candidates("select f()", &rs(vec![])).is_empty());
        // 이름뿐인 결과만 통째로 바꾼다.
        let names = vec!["cur_a".to_string(), "cur_b".to_string()];
        assert!(only_cursor_names(
            &rs(vec![vec![s("cur_a")], vec![s("cur_b")]]),
            &names
        ));
        assert!(!only_cursor_names(&mixed, &names));
        assert!(!only_cursor_names(&rs(vec![]), &names));
        // 인용 · FETCH 문장.
        assert_eq!(quote_ident("<unnamed portal 1>"), "\"<unnamed portal 1>\"");
        assert_eq!(quote_ident("we\"ird"), "\"we\"\"ird\"");
        assert_eq!(fetch_in_sql("c", 0), "FETCH ALL IN \"c\"");
        assert_eq!(fetch_in_sql("c", 200), "FETCH FORWARD 200 IN \"c\"");
        // 감싸기: 조회 + 호출 괄호만 · CALL은 아니다(프로시저 안의 COMMIT이 막힌다).
        assert!(wrappable("select pg_temp.f()"));
        assert!(wrappable("  WITH x AS (select 1) select * from x"));
        assert!(!wrappable("select 1"));
        assert!(!wrappable("call p('c')"));
        assert!(!wrappable("insert into t values (1)"));
    }

    #[test]
    fn routing_rules() {
        assert!(returns_rows("select 1"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(returns_rows("INSERT INTO t VALUES (1) RETURNING id"));
        assert!(!returns_rows("UPDATE t SET a = $1"));
        assert!(returns_rows("CALL p($1)"));
    }

    /// 커서 유지(T-48a): 어떤 문장을 DECLARE로 감싸는가 · 조립 SQL · 트랜잭션 경계 추적.
    /// 원인 사슬이 메시지에 이어진다(거부 포트 · TLS 오류 원문이 묻히지 않게).
    /// 157차 P3(협업): 상한 문구에 줄 이음 공백이 섞이지 않는다(모드 3가지 · 검증 모드만 CA 안내).
    #[test]
    fn connect_timeout_messages_are_single_spaced() {
        for m in [
            TlsMode::Disabled,
            TlsMode::Required,
            TlsMode::VerifyIdentity,
        ] {
            let msg = connect_timeout_error(m).message;
            assert!(!msg.contains("  "), "{msg}");
            assert!(msg.contains("within 20s"), "{msg}");
            assert_eq!(
                msg.contains("pg.tls_ca"),
                m == TlsMode::VerifyIdentity,
                "{msg}"
            );
        }
        assert!(connect_timeout_error(TlsMode::Disabled)
            .message
            .starts_with("connect did not"));
        assert!(connect_timeout_error(TlsMode::Required)
            .message
            .starts_with("TLS handshake"));
    }

    #[test]
    fn error_chain_joins_sources() {
        let inner = std::io::Error::other("inner cause");
        let outer = std::io::Error::other(inner);
        let m = error_chain(&outer);
        assert_eq!(
            m, "inner cause",
            "io::Error::new(_, inner)는 Display가 안쪽 글과 같아 한 번만"
        );
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("error connecting to server")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        let o = Outer(std::io::Error::other("os error 10061"));
        assert_eq!(
            error_chain(&o),
            "error connecting to server: os error 10061"
        );
    }

    /// ★ T-70(155차): 모드 파싱(libpq 이름 포함) · 모드별 rustls 설정 · 없는 CA 파일 = 오류 · 스펙에서 모드/CA 읽기.
    #[test]
    fn tls_mode_parse_and_config() {
        assert_eq!(TlsMode::parse("verify-full"), Some(TlsMode::VerifyIdentity));
        assert_eq!(TlsMode::parse("prefer"), Some(TlsMode::Preferred));
        assert_eq!(TlsMode::parse("nope"), None);
        assert!(client_config(TlsMode::Disabled, None)
            .expect("cfg")
            .is_none());
        assert!(client_config(TlsMode::Required, None)
            .expect("cfg")
            .is_some());
        assert!(client_config(TlsMode::VerifyIdentity, None)
            .expect("cfg")
            .is_some());
        assert!(client_config(
            TlsMode::VerifyCa,
            Some(std::path::Path::new("Z:/no/such/ca.pem"))
        )
        .is_err());
        let spec = ConnectSpec::parse("postgres://u@h/db?sslmode=verify-ca&sslrootcert=/x.pem")
            .expect("spec");
        let (m, ca) = tls_of(&spec).expect("tls");
        assert_eq!(m, TlsMode::VerifyCa);
        assert_eq!(
            ca.as_deref().map(|p| p.to_string_lossy().into_owned()),
            Some("/x.pem".to_string())
        );
        assert!(tls_of(&ConnectSpec::parse("postgres://u@h/db?tls=weird").expect("spec")).is_err());
    }

    #[test]
    fn cursor_sql_and_rules() {
        assert!(cursorable("select * from t"));
        assert!(cursorable("  WITH x AS (SELECT 1) SELECT * FROM x;"));
        assert!(cursorable("VALUES (1), (2)"));
        assert!(!cursorable("SELECT * INTO t2 FROM t"), "SELECT INTO는 DDL");
        assert!(!cursorable("SHOW search_path"));
        assert!(!cursorable("EXPLAIN SELECT 1"));
        assert!(!cursorable("INSERT INTO t VALUES (1) RETURNING id"));
        // T-569: 데이터를 바꾸는 CTE는 커서로 감싸지 않는다(서버가 0A000으로 거절) · 읽기만 하는 CTE는 그대로.
        assert!(!cursorable(
            "WITH d AS (DELETE FROM t WHERE id <= 2 RETURNING *) SELECT COUNT(*) FROM d"
        ));
        assert!(!cursorable(
            "with u as (update t set a = 1 returning id) select * from u"
        ));
        assert!(!cursorable(
            "WITH i AS (INSERT INTO t VALUES (1) RETURNING id) SELECT id FROM i"
        ));
        assert!(cursorable(
            "WITH x AS (SELECT 'delete from t' AS s) SELECT * FROM x"
        ));
        assert!(cursorable("TABLE t"));
        assert_eq!(
            declare_sql("select * from t;"),
            "DECLARE nsql_cur NO SCROLL CURSOR WITHOUT HOLD FOR select * from t"
        );
        assert_eq!(fetch_sql(201), "FETCH FORWARD 201 FROM nsql_cur");
        assert_eq!(fetch_sql(0), "FETCH FORWARD ALL FROM nsql_cur");
        assert_eq!(close_sql(), "CLOSE nsql_cur");
        assert_eq!(declare_prefix_len(), 51);
        assert_eq!(txn_boundary("begin"), Some(true));
        assert_eq!(
            txn_boundary("START TRANSACTION ISOLATION LEVEL SERIALIZABLE"),
            Some(true)
        );
        assert_eq!(txn_boundary("start something"), None);
        assert_eq!(txn_boundary("COMMIT;"), Some(false));
        assert_eq!(txn_boundary("rollback"), Some(false));
        assert_eq!(txn_boundary("SELECT 1"), None);
    }
}

// ★ 확장 드라이버 내보내기(D-350 · ABI v2): cdylib로 빌드하면 `nsql_driver_vtable`이 나간다(id = 패키지 id · 방언 = 레지스트리 키).
fn nsql_abi_open_from_spec(
    spec: &nsql_script::ConnectSpec,
) -> Result<PgSession, nsql_core::DbError> {
    PgSession::connect(spec)
}
nsql_abi::export_driver!("pg", "postgres", nsql_abi_open_from_spec);

#[cfg(test)]
mod other_type_decode_tests {
    use super::*;

    fn interval(us: i64, days: i32, months: i32) -> Vec<u8> {
        let mut b = us.to_be_bytes().to_vec();
        b.extend_from_slice(&days.to_be_bytes());
        b.extend_from_slice(&months.to_be_bytes());
        b
    }

    /// T-536: interval = 서버 `IntervalStyle = postgres` 글과 같은 규칙(복수 · 부호 · 시각 부분 · 소수 끝 0 떼기).
    #[test]
    fn interval_matches_server_text() {
        let t = |us, d, m| decode_interval(&interval(us, d, m)).expect("interval");
        assert_eq!(t(93_784_000_000, 0, 0), "26:03:04");
        assert_eq!(t(7_384_000_000, 1, 0), "1 day 02:03:04");
        assert_eq!(t(14_706_700_000, 3, 14), "1 year 2 mons 3 days 04:05:06.7");
        assert_eq!(t(0, 0, 0), "00:00:00");
        assert_eq!(t(0, 2, 0), "2 days");
        assert_eq!(t(0, 0, -12), "-1 years");
        assert_eq!(
            t(3_600_000_000, 3, -14),
            "-1 years -2 mons +3 days 01:00:00"
        );
        assert_eq!(t(-3_600_000_000, 0, 0), "-01:00:00");
        assert_eq!(t(1, -1, 0), "-1 days +00:00:00.000001");
        assert!(decode_interval(&[0; 15]).is_none());
    }

    /// timetz = 시각 + 동쪽 오프셋(분 0이면 시만) · inet은 호스트 전체 비트면 `/n` 없음 · cidr은 늘 붙음 · IPv6 · bit.
    #[test]
    fn timetz_inet_bits_match_server_text() {
        let tz = |us: i64, west: i32| {
            let mut b = us.to_be_bytes().to_vec();
            b.extend_from_slice(&west.to_be_bytes());
            decode_timetz(&b).expect("timetz")
        };
        let at = (10 * 3600 + 11 * 60 + 12) * 1_000_000i64;
        assert_eq!(tz(at, -19800), "10:11:12+05:30");
        assert_eq!(tz(at, -32400), "10:11:12+09");
        assert_eq!(tz(at + 500_000, 18000), "10:11:12.5-05");
        assert_eq!(tz(at, 0), "10:11:12+00");
        assert_eq!(
            decode_inet(&[2, 24, 0, 4, 192, 0, 2, 1]).as_deref(),
            Some("192.0.2.1/24")
        );
        assert_eq!(
            decode_inet(&[2, 32, 0, 4, 192, 0, 2, 1]).as_deref(),
            Some("192.0.2.1")
        );
        assert_eq!(
            decode_inet(&[2, 32, 1, 4, 192, 0, 2, 1]).as_deref(),
            Some("192.0.2.1/32")
        );
        let mut v6 = vec![3, 64, 0, 16, 0x20, 0x01, 0x0d, 0xb8];
        v6.extend_from_slice(&[0; 11]);
        v6.push(1);
        assert_eq!(decode_inet(&v6).as_deref(), Some("2001:db8::1/64"));
        assert!(decode_inet(&[2, 24, 0, 4, 192, 0]).is_none());
        assert_eq!(
            decode_bits(&[0, 0, 0, 5, 0b1011_0000]).as_deref(),
            Some("10110")
        );
        assert_eq!(
            decode_other(&Type::MACADDR, &[8, 0, 0x2b, 1, 2, 3]).as_deref(),
            Some("08:00:2b:01:02:03")
        );
    }

    fn array(elem_oid: u32, dims: &[i32], items: &[Option<&[u8]>]) -> Vec<u8> {
        let mut b = (dims.len() as i32).to_be_bytes().to_vec();
        b.extend_from_slice(&i32::from(items.iter().any(Option::is_none)).to_be_bytes());
        b.extend_from_slice(&elem_oid.to_be_bytes());
        for d in dims {
            b.extend_from_slice(&d.to_be_bytes());
            b.extend_from_slice(&1i32.to_be_bytes());
        }
        for it in items {
            match it {
                Some(v) => {
                    b.extend_from_slice(&(v.len() as i32).to_be_bytes());
                    b.extend_from_slice(v);
                }
                None => b.extend_from_slice(&(-1i32).to_be_bytes()),
            }
        }
        b
    }

    /// 배열 = `{a,"b c",NULL}` — 따옴표가 필요한 원소만 싸고 `"` · `\`는 막는다 · 정수 · 2차원 · 빈 배열 · 불 원소 `t`/`f`.
    #[test]
    fn arrays_match_server_text() {
        let text = array(
            25,
            &[4],
            &[Some(b"a"), Some(b"b c"), None, Some(b"x\"y\\z")],
        );
        assert_eq!(
            decode_array(&Type::TEXT, &text).as_deref(),
            Some(r#"{a,"b c",NULL,"x\"y\\z"}"#)
        );
        let (one, two, three, four) = (
            1i32.to_be_bytes(),
            2i32.to_be_bytes(),
            3i32.to_be_bytes(),
            4i32.to_be_bytes(),
        );
        let ints = array(
            23,
            &[2, 2],
            &[Some(&one), Some(&two), Some(&three), Some(&four)],
        );
        assert_eq!(
            decode_array(&Type::INT4, &ints).as_deref(),
            Some("{{1,2},{3,4}}")
        );
        assert_eq!(
            decode_array(&Type::INT4, &array(23, &[], &[])).as_deref(),
            Some("{}")
        );
        let bools = array(16, &[2], &[Some(&[1]), Some(&[0])]);
        assert_eq!(decode_array(&Type::BOOL, &bools).as_deref(), Some("{t,f}"));
        let quoted = array(25, &[3], &[Some(b""), Some(b"null"), Some(b"a,b")]);
        assert_eq!(
            decode_array(&Type::TEXT, &quoted).as_deref(),
            Some(r#"{"","null","a,b"}"#)
        );
        // 잘린 바이트 = 풀지 않는다(호출자가 16진으로).
        assert!(decode_array(&Type::TEXT, &text[..text.len() - 2]).is_none());
        // `Any`를 거쳐도 같은 글 · 모르는 타입은 종전대로 `타입:16진`.
        let any = Any::from_sql(&Type::TEXT_ARRAY, &text).expect("any").0;
        assert_eq!(any, Value::Str(r#"{a,"b c",NULL,"x\"y\\z"}"#.into()));
        let unknown = Any::from_sql(&Type::POINT, &[0, 1]).expect("any").0;
        assert_eq!(unknown, Value::Str("point:0001".into()));
    }
}
