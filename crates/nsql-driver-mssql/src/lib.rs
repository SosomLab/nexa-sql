//! SQL Server 어댑터 — `tiberius`(순수 Rust TDS). `nsql_core::Session` 구현(동기 포트 · 내부 tokio 현재 스레드 런타임).
//!
//! ## 세션 변수 회수 방식(docs/05 §7 (a)+(b)의 절충)
//! tiberius는 위치 파라미터(`@P1…`)만 RPC로 보내고 OUTPUT 파라미터를 되돌려 받는 API가 없다. 그래서 배치를 이렇게 만든다:
//! ```text
//! DECLARE @V_CD NVARCHAR(4000) = @P1;      -- 값은 리터럴이 아니라 파라미터(타입 보존 · 플랜 캐시 오염 없음)
//! DECLARE @V_SEQ DECIMAL(38,10) = @P2;
//! <사용자 배치>                              -- 엔진이 :NAME → @NAME 으로 바꿔 둔 것
//! SELECT @V_CD AS [V_CD], @V_SEQ AS [V_SEQ];  -- InOut일 때만 트레일러 → 마지막 결과 집합 = OUT 값
//! ```
//! ★ 선언 없이 처음 값을 받는 변수(`Auto` · 값 NULL · `EXEC :V := (SELECT COUNT(*) …)`)는 **`sql_variant`**로 선언한다(T-162 ⑤ ·
//! 10-05 PLANDB): 종전 `NVARCHAR(4000)`은 서버가 숫자를 글자로 바꿔 돌려줘 변수가 `VARCHAR2(1)`로 남았다(다음 바인드도 글자).
//! tiberius는 sql_variant 열을 못 읽으므로 트레일러에서 값은 글자로 · 기저 타입은 `SQL_VARIANT_PROPERTY(…, 'BaseType')`을
//! `[이름$type]` 열로 함께 받아 클라이언트가 `Int`/`Decimal`/`Float`/`Bool`로 되돌린다(`variant_value`). 한계 = sql_variant는
//! `(n)varchar(max)`·`xml`·`text` 값을 못 받는다(서버 오류 · 그런 열은 `VARIABLE v VARCHAR2(8000)`로 선언하면 종전 길).
//! 배치 첫 문장 제약(CREATE PROC 등)은 엔진이 `DeclarePrepend`(리터럴)로 이미 처리했으므로 params가 비어 여기서는 그대로 보낸다.

#![cfg_attr(test, allow(clippy::unwrap_used))]

use nsql_core::MessageSink;
use nsql_core::{
    Column, CursorId, DbError, Dialect, Direction, ExecRequest, ExecResult, ResultSet, Session,
    Stage, Value,
};
use nsql_script::ConnectSpec;
use std::sync::{Arc, Mutex};
use tiberius::{AuthMethod, Client, ColumnData, Config, EncryptionLevel, Row, ToSql};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// tiberius Info 토큰(PRINT · RAISERROR … WITH NOWAIT · 서버 정보 메시지) 캡처 — 실행 중 현재 스레드의 기본 구독자.
/// 싱크가 있으면 도착 즉시 전달(실시간 로그) · 없으면 버퍼(실행 뒤 `messages`).
struct InfoCapture {
    buf: Mutex<Vec<String>>,
    sink: Option<MessageSink>,
}

struct MsgVisitor(String);

impl Visit for MsgVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0 = value.to_string();
        }
    }
}

impl Subscriber for InfoCapture {
    fn enabled(&self, m: &Metadata<'_>) -> bool {
        *m.level() == Level::INFO && m.target().starts_with("tiberius")
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, e: &Event<'_>) {
        let mut v = MsgVisitor(String::new());
        e.record(&mut v);
        if v.0.is_empty() {
            return;
        }
        match &self.sink {
            Some(s) => s(v.0),
            None => {
                if let Ok(mut b) = self.buf.lock() {
                    b.push(v.0);
                }
            }
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

type Tds = Client<Compat<TcpStream>>;

/// TCP keepalive 유휴 시간(초 · 0 = 끔) — 호스트가 설정에서 넣는다 · 다음 접속부터.
static KEEPALIVE_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(60);

/// 설정 `net.keepalive_secs`(docs/53).
pub fn set_keepalive_secs(secs: u64) {
    KEEPALIVE_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

/// ★ T-128(10-29): 호출 상한(초 · 0 = 없음) — 호스트가 `session.call_timeout_secs`를 넣는다(Oracle과 같은 전역) · 다음 접속부터 ·
/// 세션별 `set_call_timeout`이 덮을 수 있다(메타 세션 `explorer.timeout`).
static CALL_TIMEOUT_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 설정 `session.call_timeout_secs`(docs/53).
pub fn set_call_timeout_secs(secs: u64) {
    CALL_TIMEOUT_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

/// 암호화 범위(설정 `mssql.encrypt` · 접속 때 읽는다): 0 = 전 구간(`Required`) · 1 = 로그인만(`Off` — 로그인 뒤 평문 · **TDS Attention 취소 가능**).
static ENCRYPTION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// 호스트가 설정에서 넣는다(`required` = 0 · `login` = 1). 이미 열린 세션은 그대로.
pub fn set_encryption(login_only: bool) {
    ENCRYPTION.store(u8::from(login_only), std::sync::atomic::Ordering::Relaxed);
}

/// 취소 방식(설정 `mssql.cancel`): 0 = Attention(가능할 때 · 세션 유지) · 1 = 소켓 종료(항상 · 세션 끊김).
static CANCEL_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// 호스트가 설정에서 넣는다(`attention` = false · `socket` = true). 다음 취소부터 적용.
pub fn set_cancel_socket(socket: bool) {
    CANCEL_MODE.store(u8::from(socket), std::sync::atomic::Ordering::Relaxed);
}

fn cancel_socket_mode() -> bool {
    CANCEL_MODE.load(std::sync::atomic::Ordering::Relaxed) == 1
}

/// ★ 이 TLS 모드 글이 **서버 인증서 검증**을 요구하는가(T-157 · `?tls=` · 설정 `mssql.tls`): `verify` · `verify_ca` · `verify_identity` ·
/// libpq 이름 `verify-ca` · `verify-full`(대소문자 · `-`/`_` 무시). 그 밖(없음 · `trust` · `preferred` · `required` · `disabled` · 모르는 값) = 신뢰
/// (종전 동작). tiberius는 호스트 이름 검증만 끌 수 없어 `verify_ca`도 호스트 이름까지 본다(더 엄격한 쪽). 순수.
#[must_use]
pub fn verify_requested(tls: Option<&str>) -> bool {
    let m = tls
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_");
    matches!(
        m.as_str(),
        "verify" | "verify_ca" | "verify_identity" | "verify_full"
    )
}

fn login_only_encryption() -> bool {
    ENCRYPTION.load(std::sync::atomic::Ordering::Relaxed) == 1
}

/// TDS Attention 패킷(MS-TDS 2.2.1.6 · SSMS/SqlClient·JDBC의 취소): 헤더 8바이트만 — 타입 0x06 · EOM · 길이 8 · SPID 0 · 패킷 id 1 · 창 0.
const TDS_ATTENTION: [u8; 8] = [0x06, 0x01, 0x00, 0x08, 0x00, 0x00, 0x01, 0x00];

/// 서버 암호화 정책(PRELOGIN ENCRYPTION 응답 · MS-TDS 2.2.6.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerEncrypt {
    /// `ENCRYPT_OFF` — 로그인만 암호화 가능(Attention 가능).
    Off,
    /// `ENCRYPT_ON`.
    On,
    /// `ENCRYPT_NOT_SUP` — 암호화 없음(Attention 가능).
    NotSupported,
    /// `ENCRYPT_REQ` — 서버가 전 구간 강제(Force Encryption=Yes · Attention 불가).
    Required,
}

/// ★ 접속 **전** PRELOGIN 탐침(사용자 09-17 "접속 전에 알 수 있나"): 별도 TCP로 PRELOGIN(ENCRYPTION=OFF)을 보내고 서버의
/// ENCRYPTION 바이트만 읽는다(1 RTT · 로그인 없이 닫음). tiberius는 협상 결과를 노출하지 않으므로 이 값으로
/// "로그인만 암호화가 실제로 성립하는가"를 미리 안다.
pub fn probe_server_encryption(addr: &str, timeout: std::time::Duration) -> Option<ServerEncrypt> {
    use std::io::{Read, Write};
    let sa = std::net::ToSocketAddrs::to_socket_addrs(addr)
        .ok()?
        .next()?;
    let mut sock = std::net::TcpStream::connect_timeout(&sa, timeout).ok()?;
    sock.set_read_timeout(Some(timeout)).ok()?;
    sock.set_write_timeout(Some(timeout)).ok()?;
    // 옵션 표 5개(각 5바이트) + 종결자 = 26 → 데이터: VERSION 6 · ENCRYPTION 1 · INSTOPT 1 · THREADID 4 · MARS 1 = 13 → 39바이트.
    let mut payload: Vec<u8> = Vec::with_capacity(39);
    let mut off: u16 = 26;
    for (token, len) in [(0x00u8, 6u16), (0x01, 1), (0x02, 1), (0x03, 4), (0x04, 1)] {
        payload.push(token);
        payload.extend_from_slice(&off.to_be_bytes());
        payload.extend_from_slice(&len.to_be_bytes());
        off += len;
    }
    payload.push(0xFF);
    payload.extend_from_slice(&[0x0F, 0x00, 0x08, 0xB8, 0x00, 0x00]); // version
    payload.push(0x00); // ENCRYPT_OFF 요청
    payload.push(0x00); // instance
    payload.extend_from_slice(&[0, 0, 0, 0]); // thread id
    payload.push(0x00); // MARS off
    let len = (8 + payload.len()) as u16;
    let mut pkt = vec![0x12, 0x01];
    pkt.extend_from_slice(&len.to_be_bytes());
    pkt.extend_from_slice(&[0, 0, 1, 0]);
    pkt.extend_from_slice(&payload);
    sock.write_all(&pkt).ok()?;
    let mut hdr = [0u8; 8];
    sock.read_exact(&mut hdr).ok()?;
    let total = u16::from_be_bytes([hdr[2], hdr[3]]) as usize;
    if !(8..=4096).contains(&total) {
        return None;
    }
    let mut body = vec![0u8; total - 8];
    sock.read_exact(&mut body).ok()?;
    let _ = sock.shutdown(std::net::Shutdown::Both);
    let mut i = 0;
    while i + 5 <= body.len() && body[i] != 0xFF {
        let token = body[i];
        let o = u16::from_be_bytes([body[i + 1], body[i + 2]]) as usize;
        let l = u16::from_be_bytes([body[i + 3], body[i + 4]]) as usize;
        if token == 0x01 && l >= 1 && o < body.len() {
            return Some(match body[o] {
                0 => ServerEncrypt::Off,
                1 => ServerEncrypt::On,
                2 => ServerEncrypt::NotSupported,
                _ => ServerEncrypt::Required,
            });
        }
        i += 5;
    }
    None
}

#[allow(missing_debug_implementations)]
pub struct MssqlSession {
    rt: Runtime,
    client: Tds,
    /// 실행 취소(T-108 · docs/44 §4): tiberius에 취소(TDS Attention)가 없고 전 구간 TLS라 패킷을 직접 보낼 수도 없다 →
    /// **소켓 복제본을 닫아** 실행을 끊는다(서버가 배치를 중단·열린 트랜잭션 롤백). 세션은 죽고 다음 실행 때 자동 재접속.
    cancel_sock: std::sync::Arc<std::net::TcpStream>,
    /// 로그인만 암호화된 접속인가 → 취소 = Attention(세션 유지) · 아니면 소켓 종료(세션 끊김).
    attention_ok: bool,
    description: String,
    /// 서버 메시지 실시간 싱크(없으면 실행 뒤 `messages`).
    sink: Option<MessageSink>,
    /// 대량 적재 대상 표(싱크가 `&'a str`로 빌린다 · 89 §1-3).
    bulk_table: String,
    /// ★ T-128(10-29): 호출 상한(`session.call_timeout_secs` · Oracle `set_call_timeout`과 같은 포트) — 서버 호출 하나가 이 시간을 넘으면
    ///   `tokio::time::timeout`으로 끊는다. tiberius는 응답 스트림 중간에 future를 버리면 프로토콜이 어긋나므로 소켓을 닫고 세션을
    ///   **끊김**(`broken`)으로 표시 → `is_alive() = false` → 호스트가 다음 동작에서 재접속(docs/53 §3).
    call_timeout: Option<std::time::Duration>,
    broken: bool,
}

/// ★ T-128: 호출 상한이 있으면 그 안에서 · 넘기면 소켓을 닫고(서버가 배치를 중단) `broken`을 올린 뒤 접속 오류로 돌려준다.
fn bounded<T>(
    rt: &Runtime,
    limit: Option<std::time::Duration>,
    sock: &std::net::TcpStream,
    broken: &mut bool,
    fut: impl std::future::Future<Output = Result<T, DbError>>,
) -> Result<T, DbError> {
    let Some(limit) = limit.filter(|d| !d.is_zero()) else {
        return rt.block_on(fut);
    };
    // `timeout`은 런타임 안에서 만들어야 한다(타이머 = reactor) → async 블록 안에서.
    match rt.block_on(async { tokio::time::timeout(limit, fut).await }) {
        Ok(r) => r,
        Err(_) => {
            let _ = sock.shutdown(std::net::Shutdown::Both);
            *broken = true;
            Err(DbError {
                // -2 = SQL Server 클라이언트의 "Timeout expired" 코드(ODBC/ADO 관례) → 분류 = 접속 오류(docs/53 §3 Broken).
                code: Some(-2),
                message: format!(
                    "call timed out after {} s (session.call_timeout_secs) - connection closed, reconnect on next run",
                    limit.as_secs_f64()
                ),
                position: None,
            })
        }
    }
}

/// ★ TDS BULK INSERT 싱크(docs/89 §1-3 · T-236 B-4): 배치마다 `Client::bulk_insert`(열 메타 조회 → 행 스트림 → finalize)를 한 번씩
/// — 요청이 세션을 빌리는 동안 다른 문장을 보낼 수 없어 요청은 `flush` 안에서만 산다 · 트랜잭션은 싱크가 `BEGIN/COMMIT/ROLLBACK TRAN`
/// (D-221: 제약 검사는 서버 기본 · 트리거는 bcp처럼 건너뜀 — tiberius 0.12는 옵션 API가 없다).
struct TdsSink<'a> {
    rt: &'a Runtime,
    client: &'a mut Tds,
    table: &'a str,
    kinds: Vec<MsKind>,
    buf: Vec<Vec<ColumnData<'static>>>,
    rows: u64,
}

/// 열 타입(카탈로그 `data_type`) → 보낼 `ColumnData` 종류(TDS는 열 메타와 값 종류가 정확히 맞아야 한다).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MsKind {
    U8,
    I16,
    I32,
    I64,
    F32,
    F64,
    Bit,
    Numeric(u8),
    Str,
    Bin,
    Date,
    Time,
    DateTime2,
    DateTime,
    SmallDateTime,
    Guid,
}

impl MsKind {
    fn of(ty: &str) -> MsKind {
        let t = ty.trim().to_ascii_lowercase();
        // 숫자까지 포함해 자른다(`datetime2(0)` → `datetime2` · `datetime` 과 구별 · 09-26 TDS bulk 시험).
        let base: String = t
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        let scale = || -> u8 {
            t.split_once(',')
                .and_then(|(_, s)| s.trim_end_matches(')').trim().parse().ok())
                .unwrap_or(0)
        };
        match base.as_str() {
            "tinyint" => MsKind::U8,
            "smallint" => MsKind::I16,
            "int" => MsKind::I32,
            "bigint" => MsKind::I64,
            "real" => MsKind::F32,
            "float" => MsKind::F64,
            "bit" => MsKind::Bit,
            "decimal" | "numeric" => MsKind::Numeric(scale()),
            "money" | "smallmoney" => MsKind::Numeric(4),
            "datetime" => MsKind::DateTime,
            "datetime2" | "datetimeoffset" => MsKind::DateTime2,
            "smalldatetime" => MsKind::SmallDateTime,
            "date" => MsKind::Date,
            "time" => MsKind::Time,
            "uniqueidentifier" => MsKind::Guid,
            "binary" | "varbinary" | "image" => MsKind::Bin,
            _ => MsKind::Str,
        }
    }
}

fn bulk_err(m: String) -> DbError {
    DbError {
        code: None,
        message: m,
        position: None,
    }
}

/// 소수 문자열 → 지정 자릿수의 i128(반올림 없이 자름 · 부호 · 정수부만도 허용).
fn scaled_i128(s: &str, scale: u8) -> Option<i128> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if int.is_empty() && frac.is_empty()
        || !int.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let mut digits = String::from(if int.is_empty() { "0" } else { int });
    let mut f: String = frac.chars().take(scale as usize).collect();
    while f.len() < scale as usize {
        f.push('0');
    }
    digits.push_str(&f);
    let v: i128 = digits.parse().ok()?;
    Some(if neg { -v } else { v })
}

fn parse_naive_dt(s: &str) -> Option<chrono::NaiveDateTime> {
    let s = s.trim();
    for f in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(v) = chrono::NaiveDateTime::parse_from_str(s, f) {
            return Some(v);
        }
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
}

/// `Value` → 열 종류에 맞는 `ColumnData`(값이 종류에 안 맞으면 오류 = 러너가 단건 재실행으로 지목).
fn column_data(kind: MsKind, v: &Value) -> Result<ColumnData<'static>, DbError> {
    use chrono::Timelike;
    use std::borrow::Cow;
    if matches!(v, Value::Null | Value::Cursor(_)) {
        return Ok(match kind {
            MsKind::U8 => ColumnData::U8(None),
            MsKind::I16 => ColumnData::I16(None),
            MsKind::I32 => ColumnData::I32(None),
            MsKind::I64 => ColumnData::I64(None),
            MsKind::F32 => ColumnData::F32(None),
            MsKind::F64 => ColumnData::F64(None),
            MsKind::Bit => ColumnData::Bit(None),
            MsKind::Numeric(_) => ColumnData::Numeric(None),
            MsKind::Str => ColumnData::String(None),
            MsKind::Bin => ColumnData::Binary(None),
            MsKind::Date => ColumnData::Date(None),
            MsKind::Time => ColumnData::Time(None),
            MsKind::DateTime2 => ColumnData::DateTime2(None),
            MsKind::DateTime => ColumnData::DateTime(None),
            MsKind::SmallDateTime => ColumnData::SmallDateTime(None),
            MsKind::Guid => ColumnData::Guid(None),
        });
    }
    let text = v.display();
    let bad = || bulk_err(format!("value {text:?} does not fit column type {kind:?}"));
    Ok(match kind {
        MsKind::U8 => ColumnData::U8(Some(text.trim().parse().map_err(|_| bad())?)),
        MsKind::I16 => ColumnData::I16(Some(text.trim().parse().map_err(|_| bad())?)),
        MsKind::I32 => ColumnData::I32(Some(text.trim().parse().map_err(|_| bad())?)),
        MsKind::I64 => ColumnData::I64(Some(text.trim().parse().map_err(|_| bad())?)),
        MsKind::F32 => ColumnData::F32(Some(text.trim().parse().map_err(|_| bad())?)),
        MsKind::F64 => ColumnData::F64(Some(text.trim().parse().map_err(|_| bad())?)),
        MsKind::Bit => ColumnData::Bit(Some(match v {
            Value::Bool(b) => *b,
            _ => matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "t" | "y" | "yes" | "on"
            ),
        })),
        MsKind::Numeric(scale) => {
            ColumnData::Numeric(Some(tiberius::numeric::Numeric::new_with_scale(
                scaled_i128(&text, scale).ok_or_else(bad)?,
                scale,
            )))
        }
        MsKind::Str => ColumnData::String(Some(Cow::Owned(text))),
        MsKind::Bin => ColumnData::Binary(Some(Cow::Owned(match v {
            Value::Bytes(b) => b.clone(),
            _ => text.into_bytes(),
        }))),
        MsKind::Date => {
            let d =
                chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").map_err(|_| bad())?;
            let days = d
                .signed_duration_since(chrono::NaiveDate::from_ymd_opt(1, 1, 1).ok_or_else(bad)?)
                .num_days();
            ColumnData::Date(Some(tiberius::time::Date::new(days as u32)))
        }
        MsKind::Time => {
            let t = chrono::NaiveTime::parse_from_str(text.trim(), "%H:%M:%S%.f")
                .or_else(|_| chrono::NaiveTime::parse_from_str(text.trim(), "%H:%M:%S"))
                .map_err(|_| bad())?;
            let nanos = u64::from(t.num_seconds_from_midnight()) * 1_000_000_000
                + u64::from(t.nanosecond());
            ColumnData::Time(Some(tiberius::time::Time::new(nanos / 100, 7)))
        }
        MsKind::DateTime2 => {
            let dt = parse_naive_dt(&text).ok_or_else(bad)?;
            dt.to_sql().into_owned_cd()
        }
        MsKind::DateTime => {
            let dt = parse_naive_dt(&text).ok_or_else(bad)?;
            let days = dt
                .date()
                .signed_duration_since(chrono::NaiveDate::from_ymd_opt(1900, 1, 1).ok_or_else(bad)?)
                .num_days();
            let frag = u64::from(dt.time().num_seconds_from_midnight()) * 300
                + u64::from(dt.time().nanosecond()) * 300 / 1_000_000_000;
            ColumnData::DateTime(Some(tiberius::time::DateTime::new(
                days as i32,
                frag as u32,
            )))
        }
        MsKind::SmallDateTime => {
            let dt = parse_naive_dt(&text).ok_or_else(bad)?;
            let days = dt
                .date()
                .signed_duration_since(chrono::NaiveDate::from_ymd_opt(1900, 1, 1).ok_or_else(bad)?)
                .num_days();
            let mins = dt.time().num_seconds_from_midnight() / 60;
            ColumnData::SmallDateTime(Some(tiberius::time::SmallDateTime::new(
                days as u16,
                mins as u16,
            )))
        }
        MsKind::Guid => ColumnData::Guid(Some(
            tiberius::Uuid::parse_str(text.trim()).map_err(|_| bad())?,
        )),
    })
}

/// `ColumnData<'_>` → 소유(`'static`) — chrono `to_sql`이 빌린 수명을 돌려주는 것을 풀어 준다.
trait IntoOwnedCd {
    fn into_owned_cd(self) -> ColumnData<'static>;
}
impl IntoOwnedCd for ColumnData<'_> {
    fn into_owned_cd(self) -> ColumnData<'static> {
        use std::borrow::Cow;
        match self {
            ColumnData::String(s) => ColumnData::String(s.map(|c| Cow::Owned(c.into_owned()))),
            ColumnData::Binary(b) => ColumnData::Binary(b.map(|c| Cow::Owned(c.into_owned()))),
            ColumnData::U8(v) => ColumnData::U8(v),
            ColumnData::I16(v) => ColumnData::I16(v),
            ColumnData::I32(v) => ColumnData::I32(v),
            ColumnData::I64(v) => ColumnData::I64(v),
            ColumnData::F32(v) => ColumnData::F32(v),
            ColumnData::F64(v) => ColumnData::F64(v),
            ColumnData::Bit(v) => ColumnData::Bit(v),
            ColumnData::Guid(v) => ColumnData::Guid(v),
            ColumnData::Numeric(v) => ColumnData::Numeric(v),
            ColumnData::DateTime(v) => ColumnData::DateTime(v),
            ColumnData::SmallDateTime(v) => ColumnData::SmallDateTime(v),
            ColumnData::Time(v) => ColumnData::Time(v),
            ColumnData::Date(v) => ColumnData::Date(v),
            ColumnData::DateTime2(v) => ColumnData::DateTime2(v),
            ColumnData::DateTimeOffset(v) => ColumnData::DateTimeOffset(v),
            ColumnData::Xml(_) => ColumnData::String(None),
        }
    }
}

impl TdsSink<'_> {
    fn tran(&mut self, sql: &str) -> Result<(), DbError> {
        let client = &mut *self.client;
        self.rt.block_on(async {
            client
                .simple_query(sql)
                .await
                .map_err(err)?
                .into_results()
                .await
                .map_err(err)
        })?;
        Ok(())
    }
}

impl nsql_core::BulkSink for TdsSink<'_> {
    fn push(&mut self, row: &[Value]) -> Result<(), DbError> {
        let mut out = Vec::with_capacity(row.len());
        for (i, v) in row.iter().enumerate() {
            out.push(column_data(
                self.kinds.get(i).copied().unwrap_or(MsKind::Str),
                v,
            )?);
        }
        self.buf.push(out);
        self.rows += 1;
        Ok(())
    }
    fn flush(&mut self) -> Result<u64, DbError> {
        if self.buf.is_empty() {
            return Ok(self.rows);
        }
        let rows = std::mem::take(&mut self.buf);
        let client = &mut *self.client;
        let table = self.table;
        self.rt.block_on(async move {
            let mut req = client.bulk_insert(table).await.map_err(err)?;
            let mut first_err: Option<DbError> = None;
            for r in rows {
                let mut tr = tiberius::TokenRow::with_capacity(r.len());
                for cd in r {
                    tr.push(cd);
                }
                if let Err(e) = req.send(tr).await {
                    first_err = Some(err(e));
                    break;
                }
            }
            // 오류가 나도 finalize로 BULK 흐름을 끝내야 접속이 정상으로 돌아온다(행은 트랜잭션 롤백으로 버린다).
            match req.finalize().await {
                Ok(_) => {}
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(err(e));
                    }
                }
            }
            match first_err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        })?;
        Ok(self.rows)
    }
    fn commit(&mut self) -> Result<bool, DbError> {
        self.tran("IF @@TRANCOUNT > 0 COMMIT TRAN; BEGIN TRAN")?;
        Ok(true)
    }
    fn rollback(&mut self) -> Result<(), DbError> {
        self.buf.clear();
        self.tran("IF @@TRANCOUNT > 0 ROLLBACK TRAN")
    }
    fn finish(mut self: Box<Self>) -> Result<u64, DbError> {
        self.flush()?;
        self.tran("IF @@TRANCOUNT > 0 COMMIT TRAN")?;
        Ok(self.rows)
    }
}

/// T-371: 서버 오류의 줄 번호(렌더된 배치 기준 · `render_batch`가 파라미터마다 `DECLARE …;` 한 줄을 앞에 붙인다)를
/// 원문 문장(`req.sql`)의 글자 인덱스로 — 프리펜드 안의 줄이거나 줄 수를 넘으면 위치 없음.
fn err_at(e: tiberius::error::Error, head_lines: usize, sql: &str) -> DbError {
    let line = match &e {
        tiberius::error::Error::Server(t) => Some(t.line() as usize),
        _ => None,
    };
    let mut d = err(e);
    if let Some(l) = line {
        if l > head_lines {
            d.position = nsql_core::char_index_of_line(sql, l - head_lines);
        }
    }
    d
}

fn err(e: tiberius::error::Error) -> DbError {
    match &e {
        tiberius::error::Error::Server(t) => DbError {
            code: Some(i64::from(t.code())),
            message: format!("{} (line {})", t.message(), t.line()),
            position: None,
        },
        other => DbError {
            code: None,
            message: other.to_string(),
            position: None,
        },
    }
}

fn io_err(e: std::io::Error) -> DbError {
    DbError {
        code: None,
        message: e.to_string(),
        position: None,
    }
}

/// 실행 경로 — tiberius는 `query/execute`를 항상 `sp_executesql`(RPC)로 보낸다. 그 안에서 만든 `#temp`는 반환 시 사라지고
/// `SET`·`USE`도 원복되므로, **파라미터 없는 DDL·세션 문장은 SQL 배치**(`simple_query`)로 보낸다(docs/05 §7 (a) 단점).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    /// `sp_executesql` — 파라미터·OUT 트레일러·조회.
    Rpc,
    /// `sp_executesql` + rows affected — 파라미터 없는 DML.
    Execute,
    /// SQL 배치 — DDL · `#temp` · `SET`/`USE` · `IF`/`DECLARE`/`BEGIN` 등.
    Batch,
}

pub fn route(sql: &str, has_params: bool, has_outs: bool) -> Route {
    if has_outs {
        return Route::Rpc;
    }
    let up = sql.trim_start().to_ascii_uppercase();
    let first: String = up.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    match first.as_str() {
        // ★ DML은 파라미터가 있어도 `execute`(영향 행 수 = DONE 합계) — `query`로 보내면 영향 행 수가 없어(None) 그리드 편집의
        //   "영향 1행" 검사가 0으로 보고 되돌렸다(4-DBMS E2E · 09-26).
        "INSERT" | "UPDATE" | "DELETE" | "MERGE" => Route::Execute,
        // ★ `SELECT … INTO 새표`(파라미터 없음)는 SQL 배치로 — `sp_executesql` 안에서 만든 `#temp`는 돌아오면 사라진다(위 주석과 같은
        //   이유 · 12-10 실서버: `SELECT … INTO #t` 뒤 다음 문장이 Msg 208). 새 표를 만드는지는 트랜잭션 분류와 같은 판정
        //   (`TxClass::of_sql` = DdlCreate · 변수 대입 `INTO @v`는 조회). 파라미터가 있으면 종전대로 RPC(임시 표는 못 남긴다).
        "SELECT" | "WITH"
            if !has_params && nsql_core::TxClass::of_sql(sql) == nsql_core::TxClass::DdlCreate =>
        {
            Route::Batch
        }
        "SELECT" | "WITH" => Route::Rpc,
        _ if has_params => Route::Rpc,
        _ => Route::Batch,
    }
}

/// 매개변수의 T-SQL 선언 타입. 숫자 변수는 값이 돌아올 수 있으면(`OUT`/`IN OUT`) 넉넉한 `DECIMAL(38,10)`이지만, **읽기만 하는
/// 바인드**는 지금 값에 맞춘다 — 정수 = `BIGINT` · 소수 = 그 자릿수의 `DECIMAL(38,s)`. 그러지 않으면 `SELECT :V_LIMIT`이
/// `3.0000000000`으로 돌아온다(사용자 09-21 캡처 · 결과 셀은 서버가 준 자릿수를 그대로 보여 주는 것이 맞으므로 보내는 쪽을 고친다).
/// 선언 없이 **처음** 값을 받는 변수인가(`Auto` · 값 없음 · 받는 쪽) → `sql_variant`로 선언해 서버 타입을 보존한다(T-162 ⑤).
fn is_fresh_auto_out(p: &nsql_core::BindParam) -> bool {
    p.direction != Direction::In && p.ty == nsql_core::VarType::Auto && p.value == Value::Null
}

/// 트레일러의 변수 값 글 — sql_variant 변수는 기저 타입별로 글자 표현을 고른다(부동소수 = 17자리 유효숫자 · 시각 = ISO 121).
fn trailer_expr(decl: &str, variant: bool) -> String {
    if !variant {
        return format!("@{decl}");
    }
    let base = format!("SQL_VARIANT_PROPERTY(@{decl}, 'BaseType')");
    format!(
        "CASE WHEN {base} IN ('float', 'real') THEN CONVERT(NVARCHAR(4000), CONVERT(FLOAT, @{decl}), 3) \
WHEN {base} IN ('datetime', 'datetime2', 'smalldatetime') THEN CONVERT(NVARCHAR(4000), CONVERT(DATETIME2, @{decl}), 121) \
WHEN {base} = 'datetimeoffset' THEN CONVERT(NVARCHAR(4000), CONVERT(DATETIMEOFFSET, @{decl}), 121) \
WHEN {base} = 'date' THEN CONVERT(NVARCHAR(4000), CONVERT(DATE, @{decl}), 23) \
WHEN {base} = 'time' THEN CONVERT(NVARCHAR(4000), CONVERT(TIME, @{decl}), 121) \
ELSE CONVERT(NVARCHAR(4000), @{decl}) END"
    )
}

/// 트레일러 `[이름$type]`의 기저 타입 이름으로 글자 값을 되돌린다 — 정수 → `Int` · decimal/money → `Decimal`(꼬리 0 정리) ·
/// float/real → `Float` · bit → `Bool` · 그 밖(문자·시각·GUID…) = 글자 그대로. NULL은 NULL.
fn variant_value(text: &Value, base: &str) -> Value {
    let Value::Str(s) = text else {
        return text.clone();
    };
    match base.to_ascii_lowercase().as_str() {
        "int" | "bigint" | "smallint" | "tinyint" => s
            .trim()
            .parse::<i64>()
            .map_or_else(|_| text.clone(), Value::Int),
        "decimal" | "numeric" | "money" | "smallmoney" => {
            tidy_decimal(&Value::Decimal(s.trim().to_string()))
        }
        "float" | "real" => s
            .trim()
            .parse::<f64>()
            .map_or_else(|_| text.clone(), Value::Float),
        "bit" => match s.trim() {
            "1" => Value::Bool(true),
            "0" => Value::Bool(false),
            _ => text.clone(),
        },
        // 그 밖(문자 · 시각 · GUID) = 글자 그대로 — 시각의 꼬리 0(`…15.0100000` → `…15.01`)만 뗀다.
        _ => tidy_decimal(text),
    }
}

/// 트레일러 열(이름 → 글자 값)에서 OUT 값 목록을 만든다 — `[이름$type]` 열은 짝의 타입 정보로만 쓰고 값으로 내지 않는다.
fn outs_from_trailer(cols: &[(String, Value)]) -> Vec<(String, Value)> {
    cols.iter()
        .filter(|(n, _)| !n.ends_with("$TYPE"))
        .map(|(n, v)| {
            let ty = cols
                .iter()
                .find(|(k, _)| {
                    k.len() == n.len() + 5 && k.starts_with(n.as_str()) && k.ends_with("$TYPE")
                })
                .and_then(|(_, t)| match t {
                    Value::Str(t) => Some(t.as_str()),
                    _ => None,
                });
            let v = match ty {
                Some(t) => variant_value(v, t),
                None => tidy_decimal(v),
            };
            (n.clone(), v)
        })
        .collect()
}

fn declared_type(p: &nsql_core::BindParam) -> String {
    if is_fresh_auto_out(p) {
        return "sql_variant".into();
    }
    if p.direction == Direction::In && p.ty == nsql_core::VarType::Number {
        match &p.value {
            Value::Int(_) => return "BIGINT".into(),
            Value::Decimal(d) => {
                let scale = d.split_once('.').map_or(0, |(_, f)| f.len()).min(38);
                return format!("DECIMAL(38,{scale})");
            }
            _ => {}
        }
    }
    p.ty.tsql_type()
}

/// ★ tiberius 위치 매개변수 이름(`@P1`…)과 겹치는 사용자 변수(`:p1` → `@P1` · 사용자 10-01 ㉚ "변수 이름 '@P1'이(가) 이미 선언되었습니다")는
///   선언·본문에서 `@P1_`로 바꿔 보낸다 — 결과 트레일러의 열 이름은 사용자 이름 그대로.
fn positional_like(n: &str) -> bool {
    let b = n.as_bytes();
    b.len() >= 2 && (b[0] == b'P' || b[0] == b'p') && b[1..].iter().all(u8::is_ascii_digit)
}

fn safe_var_name(n: &str) -> String {
    if positional_like(n) {
        format!("{n}_")
    } else {
        n.to_string()
    }
}

/// `@from`을 `@to`로(단어 경계 · 대소문자 무시 · 바인드 재작성이 이미 리터럴을 비켜 갔으므로 본문 전체에).
fn replace_var(sql: &str, from: &str, to: &str) -> String {
    let b = sql.as_bytes();
    let mut out = String::with_capacity(sql.len() + 8);
    let mut i = 0;
    let fl = from.len();
    while i < b.len() {
        let hit = b[i] == b'@'
            && i + 1 + fl <= b.len()
            && sql.is_char_boundary(i + 1 + fl)
            && sql[i + 1..i + 1 + fl].eq_ignore_ascii_case(from)
            && !b
                .get(i + 1 + fl)
                .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(*c, b'_' | b'$' | b'#'));
        if hit {
            out.push('@');
            out.push_str(to);
            i += 1 + fl;
        } else {
            let ch = sql[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// 배치 렌더링 — 순수 함수(테스트 대상). `(배치 텍스트, 위치 파라미터, 트레일러 컬럼 이름들)`.
pub fn render_batch(req: &ExecRequest) -> (String, Vec<Value>, Vec<String>) {
    let mut head = String::new();
    let mut params = Vec::new();
    let mut outs = Vec::new();
    let mut variant: Vec<bool> = Vec::new();
    let mut body = req.sql.trim_end_matches(';').to_string();
    for (i, p) in req.params.iter().enumerate() {
        let decl = safe_var_name(&p.name);
        if decl != p.name {
            body = replace_var(&body, &p.name, &decl);
        }
        head.push_str(&format!(
            "DECLARE @{} {} = @P{};\n",
            decl,
            declared_type(p),
            i + 1
        ));
        params.push(p.value.clone());
        if p.direction != Direction::In {
            outs.push(p.name.clone());
            variant.push(is_fresh_auto_out(p));
        }
    }
    let mut sql = format!("{head}{body}");
    if !outs.is_empty() {
        let mut cols: Vec<String> = Vec::new();
        for (n, v) in outs.iter().zip(&variant) {
            let decl = safe_var_name(n);
            cols.push(format!("{} AS [{n}]", trailer_expr(&decl, *v)));
            if *v {
                cols.push(format!(
                    "CAST(SQL_VARIANT_PROPERTY(@{decl}, 'BaseType') AS NVARCHAR(30)) AS [{n}$type]"
                ));
            }
        }
        sql.push_str(&format!(";\nSELECT {};", cols.join(", ")));
    }
    (sql, params, outs)
}

/// 변수는 `DECIMAL(38,10)`으로 선언해 보내므로 정수도 `63.0000000000`으로 돌아온다 → 꼬리 0을 떼고, 소수부가 없으면 정수로
/// (09-21 실서버 · 표시와 다음 바인드 둘 다 깔끔하게). 그 밖의 값은 그대로.
fn tidy_decimal(v: &Value) -> Value {
    // 시각(`DATETIME2` = 소수 초 7자리)도 같은 까닭으로 꼬리 0을 뗀다: `2026-09-22 13:45:10.0000000` → `… 13:45:10`.
    if let Value::Str(t) = v {
        let b = t.as_bytes();
        let timey = b.len() > 20
            && b[4] == b'-'
            && b[7] == b'-'
            && b[13] == b':'
            && b[16] == b':'
            && b[19] == b'.'
            && b[20..].iter().all(u8::is_ascii_digit);
        if timey {
            return Value::Str(t.trim_end_matches('0').trim_end_matches('.').to_string());
        }
        return v.clone();
    }
    let Value::Decimal(d) = v else {
        return v.clone();
    };
    if !d.contains('.') {
        return v.clone();
    }
    let t = d.trim_end_matches('0').trim_end_matches('.');
    match t.parse::<i64>() {
        Ok(i) => Value::Int(i),
        Err(_) => Value::Decimal(if t.is_empty() || t == "-" {
            "0".into()
        } else {
            t.to_string()
        }),
    }
}

/// `Value` → tiberius 파라미터(소유 값 · 문자열은 NVARCHAR).
fn to_param(v: &Value) -> Box<dyn ToSql> {
    match v {
        Value::Null => Box::new(Option::<String>::None),
        Value::Int(i) => Box::new(*i),
        Value::Float(f) => Box::new(*f),
        Value::Decimal(d) => Box::new(d.clone()),
        Value::Str(s) => Box::new(s.clone()),
        Value::Bool(b) => Box::new(*b),
        Value::Bytes(b) => Box::new(b.clone()),
        Value::Cursor(_) => Box::new(Option::<String>::None),
    }
}

fn cell(row: &Row, i: usize, data: &ColumnData<'_>) -> Value {
    match data {
        ColumnData::U8(v) => v.map_or(Value::Null, |x| Value::Int(i64::from(x))),
        ColumnData::I16(v) => v.map_or(Value::Null, |x| Value::Int(i64::from(x))),
        ColumnData::I32(v) => v.map_or(Value::Null, |x| Value::Int(i64::from(x))),
        ColumnData::I64(v) => v.map_or(Value::Null, Value::Int),
        ColumnData::F32(v) => v.map_or(Value::Null, |x| Value::Float(f64::from(x))),
        ColumnData::F64(v) => v.map_or(Value::Null, Value::Float),
        ColumnData::Bit(v) => v.map_or(Value::Null, Value::Bool),
        ColumnData::String(v) => v
            .as_ref()
            .map_or(Value::Null, |s| Value::Str(s.to_string())),
        ColumnData::Guid(v) => v.map_or(Value::Null, |g| Value::Str(g.to_string())),
        ColumnData::Binary(v) => v.as_ref().map_or(Value::Null, |b| Value::Bytes(b.to_vec())),
        ColumnData::Numeric(v) => v.map_or(Value::Null, |n| Value::Decimal(n.to_string())),
        ColumnData::Xml(v) => v
            .as_ref()
            .map_or(Value::Null, |x| Value::Str(x.to_string())),
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => row
            .try_get::<chrono::NaiveDateTime, usize>(i)
            .ok()
            .flatten()
            .map_or(Value::Null, |d| {
                Value::Str(d.format("%Y-%m-%d %H:%M:%S%.f").to_string())
            }),
        ColumnData::Date(_) => row
            .try_get::<chrono::NaiveDate, usize>(i)
            .ok()
            .flatten()
            .map_or(Value::Null, |d| Value::Str(d.to_string())),
        ColumnData::Time(_) => row
            .try_get::<chrono::NaiveTime, usize>(i)
            .ok()
            .flatten()
            .map_or(Value::Null, |d| Value::Str(d.to_string())),
        // ★ datetimeoffset(T-535 · 11-29 실서버): 종전에는 `DateTime<Utc>`로 받아 **오프셋만큼 틀린 순간**이 보였다
        //   (tiberius의 그 변환이 이미 UTC인 시각에서 오프셋을 한 번 더 뺐다 — `03:04:05 -05:30`이 `14:04:05+00:00`으로) ·
        //   원래 오프셋도 사라졌다. `DateTime<FixedOffset>`로 받아 **저장된 지역 시각 + 오프셋** 그대로 보인다
        //   (`2025-01-02 03:04:05.000001 -05:30` — 그리드 편집의 시간대 입력 꼴과 같다 · 소수 초는 0이 아닐 때만).
        ColumnData::DateTimeOffset(_) => row
            .try_get::<chrono::DateTime<chrono::FixedOffset>, usize>(i)
            .ok()
            .flatten()
            .map_or(Value::Null, |d| Value::Str(datetimeoffset_text(&d))),
    }
}

/// datetimeoffset 값의 표시 글: `YYYY-MM-DD HH:MM:SS[.소수] ±HH:MM`(지역 시각 + 원래 오프셋 · 순수).
fn datetimeoffset_text(d: &chrono::DateTime<chrono::FixedOffset>) -> String {
    d.format("%Y-%m-%d %H:%M:%S%.f %:z").to_string()
}

/// 결과 집합 메타데이터(COLMETADATA) → 컬럼 — 행이 0개라도 컬럼은 안다(10-11 · 사용자 "0건이면 결과1에 옛 데이터가 남는다").
fn meta_columns(cols: &[tiberius::Column]) -> Vec<Column> {
    cols.iter()
        .map(|c| Column {
            name: c.name().to_string(),
            type_name: format!("{:?}", c.column_type()),
        })
        .collect()
}

/// 행 0개 결과 집합 보충: 드라이버는 `into_results`가 **행이 없는 집합을 버리므로**(tiberius) 첫 결과의 메타데이터를 미리 읽어 두었다가
/// 데이터 집합이 하나도 없으면 컬럼만 있는 빈 집합을 넣는다(DBeaver처럼 헤더만 있는 결과 · 호스트 = 결과 있음으로 판정). `skip`(OUT 트레일러의
/// 컬럼 이름)과 같으면 데이터 결과가 아니라 넣지 않는다.
fn ensure_empty_set(
    result_sets: &mut Vec<ResultSet>,
    first_cols: Option<Vec<Column>>,
    skip: Option<&[String]>,
) {
    if !result_sets.is_empty() {
        return;
    }
    let Some(cols) = first_cols.filter(|c| !c.is_empty()) else {
        return;
    };
    if let Some(sk) = skip {
        let names: Vec<String> = cols.iter().map(|c| c.name.to_ascii_uppercase()).collect();
        if names == sk {
            return;
        }
    }
    result_sets.push(ResultSet {
        columns: cols,
        rows: Vec::new(),
    });
}

fn rows_to_result_set(rows: &[Row]) -> ResultSet {
    let columns: Vec<Column> = rows
        .first()
        .map(|r| {
            r.columns()
                .iter()
                .map(|c| Column {
                    name: c.name().to_string(),
                    type_name: format!("{:?}", c.column_type()),
                })
                .collect()
        })
        .unwrap_or_default();
    let data = rows
        .iter()
        .map(|r| {
            r.cells()
                .enumerate()
                .map(|(i, (_, d))| cell(r, i, d))
                .collect()
        })
        .collect();
    ResultSet {
        columns,
        rows: data,
    }
}

impl MssqlSession {
    /// `mssql://user:pass@host:1433/db` · 서버 인증서 = 기본 신뢰(사내망 자체 서명 관용) · `?tls=verify_identity`(설정 `mssql.tls=verify`)면
    /// 사슬 + 호스트 이름 검증(`?tls_ca=` = 시스템 저장소에 더할 CA 하나) + 항상 전 구간 암호화(T-157).
    pub fn connect(spec: &ConnectSpec) -> Result<Self, DbError> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(io_err)?;
        let mut config = Config::new();
        config.host(spec.host.clone().unwrap_or_else(|| "localhost".into()));
        config.port(spec.port.unwrap_or(1433));
        if let Some(db) = &spec.database {
            config.database(db);
        }
        match (&spec.user, &spec.password) {
            (Some(u), Some(p)) => config.authentication(AuthMethod::sql_server(u, p)),
            (Some(u), None) => config.authentication(AuthMethod::sql_server(u, "")),
            (None, _) => {
                #[cfg(all(windows, feature = "winauth"))]
                config.authentication(AuthMethod::Integrated);
            }
        }
        // ★ 서버 인증서(T-157): 검증을 요구하지 않으면 종전처럼 그대로 믿는다 · 요구하면 시스템 저장소(+ CA 파일)로 사슬과 호스트 이름을 본다.
        let verify = verify_requested(spec.tls.as_deref());
        let ca = spec
            .tls_ca
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty());
        match (verify, ca) {
            (false, _) => config.trust_cert(),
            (true, Some(path)) => config.trust_cert_ca(path),
            (true, None) => {}
        }
        // 로그인만 암호화(`Off`)면 로그인 뒤 평문 → 소켓 복제본으로 Attention을 보낼 수 있다(T-108 · docs/44 §4).
        config.application_name("nexa-sql");
        let addr = config.get_addr();
        // 설정이 `login`이면 먼저 PRELOGIN 탐침으로 서버 정책을 본다: 서버가 전 구간을 강제(REQ)하면 tiberius가 조용히
        // 전 구간으로 올리므로(negotiated_encryption) Attention을 보내면 TLS 스트림이 깨진다 → 이 접속만 `required`로(임시 적용).
        // 검증을 요구한 접속은 로그인 뒤 평문으로 내려가지 않는다(검증한 뜻이 사라진다) → 전 구간 암호화.
        let want_login = login_only_encryption() && !verify;
        let policy = if want_login {
            probe_server_encryption(&addr, std::time::Duration::from_secs(3))
        } else {
            None
        };
        let login_only = want_login
            && matches!(
                policy,
                Some(ServerEncrypt::Off | ServerEncrypt::NotSupported)
            );
        config.encryption(if login_only {
            EncryptionLevel::Off
        } else {
            EncryptionLevel::Required
        });
        let cert_note = if verify { " · cert=verified" } else { "" };
        let encrypt_note = match (want_login, policy) {
            (false, _) => "encrypt=required",
            (true, Some(ServerEncrypt::Off | ServerEncrypt::NotSupported)) => {
                "encrypt=login(Attention)"
            }
            (true, Some(_)) => "encrypt=required(server forces · Attention off)",
            (true, None) => "encrypt=required(probe failed · Attention off)",
        };
        // 동기 소켓으로 열고 복제본을 남긴다(취소 = 복제본 shutdown) → 논블로킹으로 바꿔 tokio에 넘긴다.
        let std_tcp = std::net::TcpStream::connect(&addr).map_err(io_err)?;
        std_tcp.set_nodelay(true).map_err(io_err)?;
        // TCP keepalive(설정 `net.keepalive_secs` · docs/53 §2) — 빈 세그먼트 · 서버 유휴 정책 무관 · 끊긴 경로를 OS가 정리.
        let ka = KEEPALIVE_SECS.load(std::sync::atomic::Ordering::Relaxed);
        if ka > 0 {
            let sock = socket2::SockRef::from(&std_tcp);
            let mut opt =
                socket2::TcpKeepalive::new().with_time(std::time::Duration::from_secs(ka));
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            {
                opt = opt.with_interval(std::time::Duration::from_secs(ka.clamp(5, 30)));
            }
            let _ = sock.set_tcp_keepalive(&opt);
        }
        let cancel_sock = std::sync::Arc::new(std_tcp.try_clone().map_err(io_err)?);
        std_tcp.set_nonblocking(true).map_err(io_err)?;
        let client = rt.block_on(async move {
            let tcp = TcpStream::from_std(std_tcp).map_err(io_err)?;
            Client::connect(config, tcp.compat_write())
                .await
                .map_err(err)
        })?;
        Ok(MssqlSession {
            rt,
            client,
            cancel_sock,
            attention_ok: login_only,
            description: format!("{} · {encrypt_note}{cert_note}", spec.redacted()),
            sink: None,
            bulk_table: String::new(),
            call_timeout: Some(CALL_TIMEOUT_SECS.load(std::sync::atomic::Ordering::Relaxed))
                .filter(|s| *s > 0)
                .map(std::time::Duration::from_secs),
            broken: false,
        })
    }
}

/// 취소 핸들: `attention` = TDS Attention 패킷(SSMS 방식 · 서버가 배치를 멈추고 `DONE_ATTN`으로 답한다 · 접속 유지) ·
/// 아니면 소켓 종료(전 구간 TLS라 패킷을 끼워 넣을 수 없을 때 · 세션 끊김).
struct MssqlCancel {
    sock: std::sync::Arc<std::net::TcpStream>,
    attention: bool,
}

impl nsql_core::CancelHandle for MssqlCancel {
    fn cancel(&self) -> Result<(), DbError> {
        use std::io::Write;
        if !self.attention {
            return self.sock.shutdown(std::net::Shutdown::Both).map_err(io_err);
        }
        // 복제본은 논블로킹 플래그를 공유할 수 있다 — 8바이트는 WouldBlock이 나면 잠깐 뒤 다시 쓴다(블로킹 모드는 바꾸지 않는다).
        let mut sock: &std::net::TcpStream = &self.sock;
        let mut left: &[u8] = &TDS_ATTENTION;
        let mut tries = 0;
        while !left.is_empty() {
            match sock.write(left) {
                Ok(n) => left = &left[n..],
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && tries < 200 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(e) => return Err(io_err(e)),
            }
        }
        let _ = sock.flush();
        Ok(())
    }

    fn drops_session(&self) -> bool {
        !self.attention
    }
}

/// 표 이름이 3부(`DB.schema.table` · 대괄호/따옴표 허용)면 `[DB].`(카탈로그 뷰 접두) · 아니면 빈 글. 순수 함수(T-309).
fn db_prefix(table: &str) -> String {
    let parts: Vec<&str> = table.split('.').collect();
    let [db, _, _] = parts.as_slice() else {
        return String::new();
    };
    let db = db.trim();
    // 길이 2 이상일 때만 벗긴다 — `"` 한 글자는 앞뒤 검사를 둘 다 통과해 `[1..0]`으로 패닉했다.
    let db = if db.len() >= 2
        && ((db.starts_with('[') && db.ends_with(']'))
            || (db.starts_with('"') && db.ends_with('"')))
    {
        &db[1..db.len() - 1]
    } else {
        db
    };
    if db.is_empty() {
        return String::new();
    }
    format!("[{}].", db.replace(']', "]]"))
}

impl MssqlSession {
    /// 표의 decimal/numeric/money 열 `(이름, scale)` — `OBJECT_ID(N'<표>')`로 1·2·3부 이름 모두(세션 DB 변경 없음 · T-309 방어층).
    fn numeric_scales(&mut self, table: &str) -> Result<Vec<(String, u8)>, DbError> {
        let lit = format!("N'{}'", table.replace('\'', "''"));
        // 3부 이름(`DB.schema.table`)이면 **그 DB의** 카탈로그 뷰에서 — 세션 DB(master)의 sys.all_columns에는 그 object_id가 없어 빈 결과 →
        //   bulk 거절 → multirow로 내려갔다(협업 bin70 · 13.9k행/s → 1.4k행/s).
        let db = db_prefix(table);
        let sql = format!(
            "SELECT c.name, c.scale FROM {db}sys.all_columns c JOIN {db}sys.types t ON t.user_type_id = c.user_type_id WHERE c.object_id = OBJECT_ID({lit}) AND t.name IN ('decimal','numeric','money','smallmoney')"
        );
        let client = &mut self.client;
        let rows = bounded(
            &self.rt,
            self.call_timeout,
            &self.cancel_sock,
            &mut self.broken,
            async {
                client
                    .simple_query(&sql)
                    .await
                    .map_err(err)?
                    .into_first_result()
                    .await
                    .map_err(err)
            },
        )?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                let name: &str = r.try_get::<&str, usize>(0).ok().flatten()?;
                let scale: u8 = r.try_get::<u8, usize>(1).ok().flatten()?;
                Some((name.to_string(), scale))
            })
            .collect())
    }

    /// ★ TDS bulk가 다루지 못해 tiberius가 `todo!()`/`unreachable!()`(panic=abort)에 닿는 열(11-06): CLR UDT(geography · geometry ·
    /// hierarchyid · `is_assembly_type`) · `sql_variant` · 널 허용 money/smallmoney(추정 · MONEYN). `INSERT BULK`는 표의 **모든** 열을
    /// 열거하므로 가져오기에서 건너뛴 열도 본다. 반환 = `이름(타입)` 목록(비면 안전).
    fn bulk_unsupported_columns(&mut self, table: &str) -> Result<Vec<String>, DbError> {
        let lit = format!("N'{}'", table.replace('\'', "''"));
        let db = db_prefix(table);
        let sql = format!(
            "SELECT c.name, t.name, c.is_nullable, t.is_assembly_type FROM {db}sys.all_columns c JOIN {db}sys.types t ON t.user_type_id = c.user_type_id WHERE c.object_id = OBJECT_ID({lit}) AND c.is_computed = 0"
        );
        let client = &mut self.client;
        let rows = bounded(
            &self.rt,
            self.call_timeout,
            &self.cancel_sock,
            &mut self.broken,
            async {
                client
                    .simple_query(&sql)
                    .await
                    .map_err(err)?
                    .into_first_result()
                    .await
                    .map_err(err)
            },
        )?;
        Ok(rows
            .iter()
            .filter_map(|r| {
                let name: &str = r.try_get::<&str, usize>(0).ok().flatten()?;
                let ty: &str = r.try_get::<&str, usize>(1).ok().flatten()?;
                let nullable = r.try_get::<bool, usize>(2).ok().flatten().unwrap_or(false);
                let clr = r.try_get::<bool, usize>(3).ok().flatten().unwrap_or(false);
                let t = ty.to_ascii_lowercase();
                let bad =
                    clr || matches!(
                        t.as_str(),
                        "geography" | "geometry" | "hierarchyid" | "sql_variant"
                    ) || (nullable && matches!(t.as_str(), "money" | "smallmoney"));
                bad.then(|| format!("{name}({ty})"))
            })
            .collect())
    }
}

impl Session for MssqlSession {
    fn bulk_begin<'a>(
        &'a mut self,
        table: &str,
        cols: &[String],
        types: &[String],
        _opts: &nsql_core::BulkOpts,
    ) -> Result<Box<dyn nsql_core::BulkSink + 'a>, DbError> {
        self.bulk_table = table.to_string();
        // ★ 사전 판정(11-06): tiberius bulk가 패닉하는 열이 표에 있으면 거절 → nsql-run이 다중 행 INSERT로 자동 폴백(`driver refused`).
        let bad = self.bulk_unsupported_columns(table)?;
        if !bad.is_empty() {
            return Err(bulk_err(format!(
                "bulk: {table} has column(s) unsupported by TDS bulk ({}) - using row INSERT",
                bad.join(", ")
            )));
        }
        let mut kinds: Vec<MsKind> = types.iter().map(|t| MsKind::of(t)).collect();
        // ★ 방어층(T-309 · 10-07): TDS bulk는 Numeric의 scale이 열 scale과 **정확히** 같아야 한다 — 어긋나면 tiberius가 `todo!()`로 프로세스를
        //   끝낸다(panic=abort · GUI Import 창도 같은 길). 호출자가 준 타입 글(`decimal`만 · scale 없음)을 믿지 않고 서버 `sys.all_columns`에서
        //   scale을 읽어 덮어쓴다 · 못 읽으면 bulk를 거절(일반 INSERT 경로로).
        if kinds.iter().any(|k| matches!(k, MsKind::Numeric(_))) {
            let server = self.numeric_scales(table)?;
            for (i, k) in kinds.iter_mut().enumerate() {
                if let MsKind::Numeric(sc) = k {
                    let name = cols.get(i).map(String::as_str).unwrap_or("");
                    match server.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                        Some((_, s)) => *sc = *s,
                        None => {
                            return Err(bulk_err(format!(
                                "bulk: cannot verify decimal scale of column {name} in {table} - use --mode insert"
                            )))
                        }
                    }
                }
            }
        }
        let MssqlSession {
            rt,
            client,
            bulk_table,
            ..
        } = self;
        let mut sink = TdsSink {
            rt,
            client,
            table: bulk_table.as_str(),
            kinds,
            buf: Vec::new(),
            rows: 0,
        };
        sink.tran("IF @@TRANCOUNT = 0 BEGIN TRAN")?;
        Ok(Box::new(sink))
    }
    fn cancel_handle(&self) -> Option<std::sync::Arc<dyn nsql_core::CancelHandle>> {
        // Attention은 로그인만 암호화된 접속에서만 · 설정이 소켓 종료면 항상 소켓 종료.
        Some(std::sync::Arc::new(MssqlCancel {
            sock: self.cancel_sock.clone(),
            attention: self.attention_ok && !cancel_socket_mode(),
        }))
    }

    fn dialect(&self) -> Dialect {
        Dialect::Mssql
    }

    fn describe(&self) -> String {
        self.description.clone()
    }

    fn set_message_sink(&mut self, sink: Option<MessageSink>) {
        self.sink = sink;
    }

    fn execute(&mut self, req: &ExecRequest) -> Result<ExecResult, DbError> {
        // PRINT/RAISERROR 캡처 — 이 스레드에서 실행되는 동안만 기본 구독자(다른 스레드·다른 크레이트 무영향).
        let capture = Arc::new(InfoCapture {
            buf: Mutex::new(Vec::new()),
            sink: self.sink.clone(),
        });
        let _guard = tracing::subscriber::set_default(capture.clone());
        let mut result = self.execute_inner(req)?;
        if let Ok(mut b) = capture.buf.lock() {
            result.messages.append(&mut b);
        }
        Ok(result)
    }

    /// 커서 유지 없음(T-48a 1차 · docs/43 §3-3) — tiberius `QueryStream`은 클라이언트를 빌려 세션 구조체에 담을 수 없다.
    /// 호스트가 OFFSET 재질의로 폴백한다. 스트림 유지(워커 태스크)는 T-48c.
    fn cursor_supported(&self) -> bool {
        false
    }

    fn fetch_cursor(&mut self, _cursor: CursorId) -> Result<ResultSet, DbError> {
        Err(DbError { code: None, message: "SQL Server: a cursor variable cannot be passed through sp_executesql - return a result set instead".into(), position: None })
    }

    /// `schema` = 기본 데이터베이스 전환(`USE [db]` · SQL Server는 세션 기본 스키마를 바꿀 수 없어 DB 전환이 그 자리 · 사용자 09-18).
    fn set_option(&mut self, name: &str, value: &str) -> Result<(), DbError> {
        if name != "schema" {
            return Ok(());
        }
        let sql = format!("USE [{}]", value.replace(']', "]]"));
        let client = &mut self.client;
        bounded(
            &self.rt,
            self.call_timeout,
            &self.cancel_sock,
            &mut self.broken,
            async {
                client
                    .simple_query(&sql)
                    .await
                    .map_err(err)?
                    .into_results()
                    .await
                    .map_err(err)?;
                Ok(())
            },
        )
    }

    fn commit(&mut self) -> Result<(), DbError> {
        let client = &mut self.client;
        bounded(
            &self.rt,
            self.call_timeout,
            &self.cancel_sock,
            &mut self.broken,
            async {
                client
                    .simple_query("IF @@TRANCOUNT > 0 COMMIT")
                    .await
                    .map_err(err)?
                    .into_results()
                    .await
                    .map_err(err)
            },
        )?;
        Ok(())
    }

    fn rollback(&mut self) -> Result<(), DbError> {
        let client = &mut self.client;
        bounded(
            &self.rt,
            self.call_timeout,
            &self.cancel_sock,
            &mut self.broken,
            async {
                client
                    .simple_query("IF @@TRANCOUNT > 0 ROLLBACK")
                    .await
                    .map_err(err)?
                    .into_results()
                    .await
                    .map_err(err)
            },
        )?;
        Ok(())
    }

    /// ★ T-128: 호출 상한(`session.call_timeout_secs` · 메타 세션 `explorer.timeout`) — Oracle과 같은 포트 · 0/None = 없음.
    fn set_call_timeout(&mut self, timeout: Option<std::time::Duration>) {
        self.call_timeout = timeout;
    }

    /// 호출 상한으로 끊긴 뒤 = 죽은 세션(소켓 닫힘 · 프로토콜 어긋남) → 호스트가 재접속.
    fn is_alive(&self) -> bool {
        !self.broken
    }
}

impl MssqlSession {
    fn execute_inner(&mut self, req: &ExecRequest) -> Result<ExecResult, DbError> {
        let (sql, values, outs) = render_batch(req);
        // T-371: 실행 오류의 줄 번호 → 원문 글자 인덱스(복사 가능한 닫힘 = async 블록 안에서도 그대로).
        let fix = |e: tiberius::error::Error| err_at(e, req.params.len(), &req.sql);
        let boxed: Vec<Box<dyn ToSql>> = values.iter().map(to_param).collect();
        let refs: Vec<&dyn ToSql> = boxed.iter().map(|b| b.as_ref()).collect();
        let client = &mut self.client;
        let mut result = ExecResult::default();
        match route(&req.sql, !values.is_empty(), !outs.is_empty()) {
            Route::Rpc => {
                // ★ 첫 결과의 메타데이터를 먼저 본다(행 0개 집합은 `into_results`가 버린다 · 10-11).
                // ★ T-47(10-29): Execute = 요청 송신 → 첫 응답(메타데이터) · Fetch = TDS 스트림의 행 수신(러너의 합산 대신 단계별).
                let t0 = std::time::Instant::now();
                let (first_cols, sets, exec_dur, fetch_dur): (
                    Option<Vec<Column>>,
                    Vec<Vec<Row>>,
                    std::time::Duration,
                    std::time::Duration,
                ) = bounded(
                    &self.rt,
                    self.call_timeout,
                    &self.cancel_sock,
                    &mut self.broken,
                    async {
                        let mut stream = client.query(sql.as_str(), &refs).await.map_err(fix)?;
                        let cols = stream.columns().await.map_err(fix)?.map(meta_columns);
                        let exec_dur = t0.elapsed();
                        let t1 = std::time::Instant::now();
                        let sets = stream.into_results().await.map_err(fix)?;
                        Ok::<_, DbError>((cols, sets, exec_dur, t1.elapsed()))
                    },
                )?;
                result.timing.push(Stage::Execute, exec_dur);
                let span = result.timing.push(Stage::Fetch, fetch_dur);
                span.rows = Some(sets.iter().map(|s| s.len() as u64).sum());
                span.note = Some("TDS stream".into());
                let mut result_sets: Vec<ResultSet> = sets
                    .iter()
                    .filter(|s| !s.is_empty())
                    .map(|s| rows_to_result_set(s))
                    .collect();
                let mut trailer_names: Option<Vec<String>> = None;
                if !outs.is_empty() {
                    if let Some(trailer) = result_sets.pop() {
                        trailer_names = Some(
                            trailer
                                .columns
                                .iter()
                                .map(|c| c.name.to_ascii_uppercase())
                                .collect(),
                        );
                        if let Some(row) = trailer.rows.first() {
                            let cols: Vec<(String, Value)> = trailer
                                .columns
                                .iter()
                                .zip(row.iter())
                                .map(|(c, v)| (c.name.to_ascii_uppercase(), v.clone()))
                                .collect();
                            result.out_params.extend(outs_from_trailer(&cols));
                        }
                    }
                }
                ensure_empty_set(&mut result_sets, first_cols, trailer_names.as_deref());
                if !outs.is_empty() && result_sets.is_empty() {
                    result.rows_affected = Some(0);
                }
                result.result_sets = result_sets;
            }
            Route::Execute => {
                let n = bounded(
                    &self.rt,
                    self.call_timeout,
                    &self.cancel_sock,
                    &mut self.broken,
                    async { client.execute(sql.as_str(), &refs).await.map_err(fix) },
                )?;
                // ★ 파라미터 배치는 `DECLARE @x … = @P1;`마다 DONE 1행이 붙어 `total()`이 부풀린다(3 파라미터 + UPDATE 1행 = 4 ·
                //   4-DBMS E2E 09-26) → 마지막 문장(실제 DML)의 수만.
                // ★ 행 수가 **오지 않았으면 None**(11-15 실서버 · T-483): `SET NOCOUNT ON` 뒤에는 DONE 토큰에 수가 없어 종전에는
                //   `Some(0)`으로 알렸다 → 호스트가 INSERT를 "0행 = 변경 없음"으로 읽어 대기 목록에 올리지 않았다(서버엔 미커밋 행).
                //   모르는 것은 모른다고 알린다(호스트 = 행 수 모르는 DML은 대기로).
                result.rows_affected = if n.rows_affected().is_empty() {
                    None
                } else if values.is_empty() {
                    Some(n.total())
                } else {
                    n.rows_affected().last().copied()
                };
            }
            Route::Batch => {
                // SQL 배치(sp_executesql 아님) — `#temp`·SET·USE 같은 세션 상태가 남는다. 파라미터 없음.
                let (first_cols, sets): (Option<Vec<Column>>, Vec<Vec<Row>>) = bounded(
                    &self.rt,
                    self.call_timeout,
                    &self.cancel_sock,
                    &mut self.broken,
                    async {
                        let mut stream = client.simple_query(sql.as_str()).await.map_err(fix)?;
                        let cols = stream.columns().await.map_err(fix)?.map(meta_columns);
                        let sets = stream.into_results().await.map_err(fix)?;
                        Ok::<_, DbError>((cols, sets))
                    },
                )?;
                let mut result_sets: Vec<ResultSet> = sets
                    .iter()
                    .filter(|s| !s.is_empty())
                    .map(|s| rows_to_result_set(s))
                    .collect();
                ensure_empty_set(&mut result_sets, first_cols, None);
                result.result_sets = result_sets;
                if result.result_sets.is_empty() {
                    result.rows_affected = None;
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    /// T-157: 인증서 검증을 요구하는 모드 글만 참 — 없음 · 신뢰 · 종전 모드 이름 · 모르는 값은 종전 동작(신뢰).
    #[test]
    fn verify_requested_only_for_verify_modes() {
        use super::verify_requested as v;
        for m in [
            "verify",
            "verify_ca",
            "verify_identity",
            "VERIFY-FULL",
            " verify-ca ",
        ] {
            assert!(v(Some(m)), "{m}");
        }
        for m in [
            "",
            "trust",
            "preferred",
            "required",
            "disabled",
            "on",
            "verify_x",
        ] {
            assert!(!v(Some(m)), "{m}");
        }
        assert!(!v(None));
    }

    /// ★ 10-11: 행 0개 결과 보충 — 데이터 집합이 없을 때만 · 컬럼이 있을 때만 · OUT 트레일러 컬럼과 같으면 안 넣는다(조건 3 독립 영향).
    #[test]
    fn ensure_empty_set_rules() {
        use super::ensure_empty_set;
        use nsql_core::{Column, ResultSet};
        let cols = || {
            vec![Column {
                name: "A".into(),
                type_name: "Int4".into(),
            }]
        };
        let mut v: Vec<ResultSet> = Vec::new();
        ensure_empty_set(&mut v, Some(cols()), None);
        assert_eq!(v.len(), 1, "데이터 집합 없음 + 컬럼 있음 = 빈 집합 하나");
        assert!(v[0].rows.is_empty() && v[0].columns[0].name == "A");
        let mut w: Vec<ResultSet> = vec![ResultSet {
            columns: cols(),
            rows: vec![vec![]],
        }];
        ensure_empty_set(&mut w, Some(cols()), None);
        assert_eq!(w.len(), 1, "데이터 집합이 있으면 그대로");
        let mut x: Vec<ResultSet> = Vec::new();
        ensure_empty_set(&mut x, None, None);
        assert!(x.is_empty(), "메타데이터 없음(비조회) = 그대로");
        let mut y: Vec<ResultSet> = Vec::new();
        ensure_empty_set(
            &mut y,
            Some(vec![Column {
                name: "o1".into(),
                type_name: String::new(),
            }]),
            Some(&["O1".to_string()]),
        );
        assert!(
            y.is_empty(),
            "첫 메타데이터가 OUT 트레일러면 데이터 결과가 아니다"
        );
    }

    #[test]
    fn datetimeoffset_shows_local_time_and_its_offset() {
        use chrono::TimeZone;
        // 서버 값 `2025-01-02 03:04:05.000001 -05:30` = UTC 08:34:05.000001.
        let off = chrono::FixedOffset::east_opt(-(5 * 3600 + 30 * 60)).expect("offset");
        let utc = chrono::NaiveDate::from_ymd_opt(2025, 1, 2)
            .and_then(|d| d.and_hms_micro_opt(8, 34, 5, 1))
            .expect("date");
        let d = off.from_utc_datetime(&utc);
        assert_eq!(datetimeoffset_text(&d), "2025-01-02 03:04:05.000001 -05:30");
        // 소수 초가 0이면 붙이지 않는다 · +00:00도 그대로 적는다.
        let z = chrono::FixedOffset::east_opt(0).expect("offset");
        let whole = chrono::NaiveDate::from_ymd_opt(2026, 11, 29)
            .and_then(|d| d.and_hms_opt(1, 11, 12))
            .expect("date");
        assert_eq!(
            datetimeoffset_text(&z.from_utc_datetime(&whole)),
            "2026-11-29 01:11:12 +00:00"
        );
        let k = chrono::FixedOffset::east_opt(9 * 3600).expect("offset");
        assert_eq!(
            datetimeoffset_text(&k.from_utc_datetime(&whole)),
            "2026-11-29 10:11:12 +09:00"
        );
    }

    /// T-309: 3부 이름 = `[DB].` 접두(대괄호/따옴표 벗김 · `]` 이스케이프) · 1·2부 = 빈 글.
    #[test]
    fn db_prefix_only_for_three_part_names() {
        assert_eq!(super::db_prefix("PLANDB_MS.dbo.NSQLT_BULK"), "[PLANDB_MS].");
        assert_eq!(super::db_prefix("[My DB].[dbo].[T]"), "[My DB].");
        assert_eq!(super::db_prefix("\"a]b\".dbo.T"), "[a]]b].");
        // ★ 12-22: 따옴표 · 대괄호 한 글자는 벗기지 않는다(종전 = `[1..0]` 패닉).
        assert_eq!(super::db_prefix("\".dbo.T"), "[\"].");
        assert_eq!(super::db_prefix("[.dbo.T"), "[[].");
        let _ = super::db_prefix("\"\".dbo.T");
        assert_eq!(super::db_prefix("dbo.T"), "");
        assert_eq!(super::db_prefix("T"), "");
        assert_eq!(super::db_prefix("..T"), "");
    }

    use super::*;
    use nsql_core::{BindParam, VarType};

    #[test]
    fn batch_declares_params_and_trailer_select() {
        let req = ExecRequest {
            sql: "SELECT @V_CD = A.CD, @V_SEQ = A.SEQ FROM T A WHERE X = @V_IN".into(),
            params: vec![
                BindParam {
                    name: "V_CD".into(),
                    value: Value::Null,
                    ty: VarType::Auto,
                    direction: Direction::InOut,
                },
                BindParam {
                    name: "V_SEQ".into(),
                    value: Value::Int(3),
                    ty: VarType::Number,
                    direction: Direction::InOut,
                },
                BindParam {
                    name: "V_IN".into(),
                    value: Value::Str("x".into()),
                    ty: VarType::Varchar2(10),
                    direction: Direction::In,
                },
            ],
        };
        let (sql, params, outs) = render_batch(&req);
        // V_CD = 선언 없이 처음 받는 변수 → sql_variant + 기저 타입 열(T-162 ⑤) · V_SEQ = NUMBER 선언 → 종전 그대로.
        assert!(
            sql.starts_with(
                "DECLARE @V_CD sql_variant = @P1;\nDECLARE @V_SEQ DECIMAL(38,10) = @P2;\nDECLARE @V_IN NVARCHAR(10) = @P3;\nSELECT @V_CD = A.CD, @V_SEQ = A.SEQ FROM T A WHERE X = @V_IN;\nSELECT CASE WHEN SQL_VARIANT_PROPERTY(@V_CD, 'BaseType') IN ('float', 'real')"
            ),
            "{sql}"
        );
        assert!(
            sql.ends_with(
                "ELSE CONVERT(NVARCHAR(4000), @V_CD) END AS [V_CD], CAST(SQL_VARIANT_PROPERTY(@V_CD, 'BaseType') AS NVARCHAR(30)) AS [V_CD$type], @V_SEQ AS [V_SEQ];"
            ),
            "{sql}"
        );
        assert_eq!(params.len(), 3);
        assert_eq!(outs, vec!["V_CD", "V_SEQ"]);
    }

    /// T-162 ⑤ — 트레일러의 기저 타입으로 값을 되돌린다 · `$type` 열은 값으로 내지 않는다 · 타입 열 없는 값은 종전(decimal 정리).
    #[test]
    fn variant_trailer_restores_server_types() {
        let s = |t: &str| Value::Str(t.into());
        assert_eq!(variant_value(&s("5"), "int"), Value::Int(5));
        assert_eq!(variant_value(&s("5"), "bigint"), Value::Int(5));
        assert_eq!(
            variant_value(&s("5.50"), "decimal"),
            Value::Decimal("5.5".into())
        );
        assert_eq!(variant_value(&s("5.00"), "numeric"), Value::Int(5));
        assert_eq!(variant_value(&s("1.5"), "float"), Value::Float(1.5));
        assert_eq!(variant_value(&s("1"), "bit"), Value::Bool(true));
        assert_eq!(variant_value(&s("abc"), "nvarchar"), s("abc"));
        assert_eq!(
            variant_value(&s("2026-10-05 17:22:15.0100000"), "datetime2"),
            s("2026-10-05 17:22:15.01")
        );
        assert_eq!(
            variant_value(&s("x"), "int"),
            s("x"),
            "못 읽으면 글자 그대로"
        );
        assert_eq!(variant_value(&Value::Null, "int"), Value::Null);
        let cols = vec![
            ("V_CNT".to_string(), s("5")),
            ("V_CNT$TYPE".to_string(), s("int")),
            ("V_NAME".to_string(), s("spt_values")),
            ("V_NAME$TYPE".to_string(), s("nvarchar")),
            ("V_SEQ".to_string(), Value::Decimal("63.0000000000".into())),
        ];
        assert_eq!(
            outs_from_trailer(&cols),
            vec![
                ("V_CNT".to_string(), Value::Int(5)),
                ("V_NAME".to_string(), s("spt_values")),
                ("V_SEQ".to_string(), Value::Int(63)),
            ]
        );
    }

    #[test]
    fn routing_rules() {
        assert_eq!(route("SELECT 1", false, false), Route::Rpc);
        assert_eq!(
            route("INSERT INTO t VALUES (1)", false, false),
            Route::Execute
        );
        assert_eq!(route("CREATE TABLE #t (a INT)", false, false), Route::Batch);
        // 새 표를 만드는 SELECT … INTO = 배치(`#temp`가 남게) · 변수 대입 · 파라미터 있는 것은 종전대로.
        assert_eq!(route("SELECT a INTO #t FROM s", false, false), Route::Batch);
        assert_eq!(
            route(
                "WITH x AS (SELECT 1 a) SELECT a INTO t2 FROM x",
                false,
                false
            ),
            Route::Batch
        );
        assert_eq!(
            route("SELECT a INTO #t FROM s WHERE b = @P1", true, false),
            Route::Rpc
        );
        assert_eq!(route("SELECT @v = 1", false, false), Route::Rpc);
        assert_eq!(
            route("IF OBJECT_ID('x') IS NOT NULL DROP TABLE x", false, false),
            Route::Batch
        );
        assert_eq!(route("SET NOCOUNT ON", false, false), Route::Batch);
        // 파라미터 있는 DML = execute(영향 행 수 필요 · 그리드 편집 87 §14).
        assert_eq!(
            route("UPDATE t SET a = @GE1 WHERE b = @GE2", true, false),
            Route::Execute
        );
        assert_eq!(
            route("SELECT COUNT(*) FROM t WHERE b = @GE1", true, false),
            Route::Rpc
        );
        assert_eq!(
            route("UPDATE t SET a = @V", true, true),
            Route::Rpc,
            "OUT 트레일러는 RPC"
        );
        assert_eq!(
            route("INSERT INTO t VALUES (@V)", true, false),
            Route::Execute
        );
    }

    /// 돌아온 DECIMAL의 꼬리 0: 정수면 Int · 소수는 필요한 자리만 · 아주 큰 수·다른 값은 그대로.
    #[test]
    fn trailer_decimals_are_tidied() {
        let d = |s: &str| tidy_decimal(&Value::Decimal(s.into()));
        assert_eq!(d("63.0000000000"), Value::Int(63));
        assert_eq!(d("-7.0"), Value::Int(-7));
        assert_eq!(d("1.2500000000"), Value::Decimal("1.25".into()));
        assert_eq!(d("0.0000000000"), Value::Int(0));
        assert_eq!(
            d("12345678901234567890.0"),
            Value::Decimal("12345678901234567890".into())
        );
        assert_eq!(d("42"), Value::Decimal("42".into()));
        let t = |x: &str| tidy_decimal(&Value::Str(x.into()));
        assert_eq!(
            t("2026-09-22 13:45:10.0000000"),
            Value::Str("2026-09-22 13:45:10".into())
        );
        assert_eq!(
            t("2026-09-22 13:45:10.1230000"),
            Value::Str("2026-09-22 13:45:10.123".into())
        );
        assert_eq!(
            t("version 10.0000000 of x.y.0"),
            Value::Str("version 10.0000000 of x.y.0".into())
        );
        assert_eq!(
            tidy_decimal(&Value::Str("1.0".into())),
            Value::Str("1.0".into())
        );
    }

    #[test]
    fn plain_query_has_no_trailer() {
        let req = ExecRequest {
            sql: "SELECT 1".into(),
            params: vec![],
        };
        let (sql, params, outs) = render_batch(&req);
        assert_eq!(sql, "SELECT 1");
        assert!(params.is_empty() && outs.is_empty());
    }

    /// ㉚ `:p1`·`:P2` 같은 이름은 tiberius `@P1…`과 겹친다 → `@P1_`로 선언·본문 치환 · 트레일러 열 이름은 원래 이름 · `@P10`은 `@P1`에 안 걸린다.
    #[test]
    fn positional_like_names_are_renamed() {
        let mk = |n: &str, dir: Direction| nsql_core::BindParam {
            name: n.into(),
            ty: nsql_core::VarType::Auto,
            value: Value::Str("x".into()),
            direction: dir,
        };
        let req = ExecRequest {
            sql: "SELECT @t AS t, @P1 AS a, @p10 AS b WHERE @P2 = 'x'".into(),
            params: vec![
                mk("T", Direction::In),
                mk("P1", Direction::In),
                mk("P10", Direction::In),
                mk("P2", Direction::Out),
            ],
        };
        let (sql, _, outs) = render_batch(&req);
        assert!(
            sql.starts_with(
                "DECLARE @T NVARCHAR(4000) = @P1;
DECLARE @P1_ NVARCHAR(4000) = @P2;
DECLARE @P10_ NVARCHAR(4000) = @P3;
DECLARE @P2_ NVARCHAR(4000) = @P4;
"
            ),
            "{sql}"
        );
        assert!(
            sql.contains("SELECT @t AS t, @P1_ AS a, @P10_ AS b WHERE @P2_ = 'x'"),
            "{sql}"
        );
        assert!(sql.ends_with("SELECT @P2_ AS [P2];"), "{sql}");
        assert_eq!(outs, vec!["P2".to_string()]);
        assert!(positional_like("p7") && !positional_like("P") && !positional_like("PX1"));
    }
}

// ★ 확장 드라이버 내보내기(D-350 · ABI v2): cdylib로 빌드하면 `nsql_driver_vtable`이 나간다(id = 패키지 id · 방언 = 레지스트리 키).
fn nsql_abi_open_from_spec(
    spec: &nsql_script::ConnectSpec,
) -> Result<MssqlSession, nsql_core::DbError> {
    MssqlSession::connect(spec)
}
nsql_abi::export_driver!("mssql", "mssql", nsql_abi_open_from_spec);
