//! 접속 패널(기본 UI · [docs/22 §1](../../../docs/22-driver-extensions.md) DBeaver 폼 + Golden 로그인 리스트의 축소판).
//!
//! 사용자 09-14: *"UI는 기본만 · DB 종류·접속 정보 설정 → 연결 버튼 → 접속 상태 확인"*.
//! 핵심 로직은 전부 공용 층 — 스펙 조립 = [`ConnectSpec::from_parts`] · 테스트 = `nsql_run::test_connection` ·
//! 저장 = `nsql_vault` — CLI `nsql conn add/test`와 **같은 함수**를 부른다(패널은 값을 모아 [`PanelAction`]으로 내보낼 뿐).
//!
//! 구성(세로 폼): 프로필 콤보(Golden 로그인 리스트 자리) · DB 종류 · 호스트 · 포트 · 데이터베이스/서비스(파일 기반 방언은 파일/DSN) ·
//! 사용자 · 비밀번호(마스킹) · 비밀번호 저장 · 프로필 이름 · [Test] [Connect/Disconnect] [Save] · 상태줄(● 색 + 문구).

use nexa_ctl::controls::{ButtonTone, ComboControl};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::{
    Button, Checkbox, Combo, ComboItem, Control, EditCtxAction, InputEvent, Invalidations, Key,
    ScrollBars, TextBox, Widget,
};
use nsql_core::Dialect;
use nsql_i18n::{t, tf, Msg};
use nsql_script::ConnectSpec;

/// 패널이 호스트에 요청하는 일(I/O는 전부 호스트/워커 몫).
#[derive(Debug)]
pub(crate) enum PanelAction {
    Connect(ConnectSpec),
    /// ★ 간략 접속(사용자 10-22 · 135차): 접속 문자열 한 줄 → 호스트가 **프로필을 만들어 저장**(이름 자동 · 비밀번호는 저장하지 않음 =
    /// 세션 보관만 · 나중에 그 프로필을 고쳐 "저장" 체크 + Save로 영속) → 그 프로필로 접속. 비밀번호가 문자열에 없으면 폼의
    /// 비밀번호 칸이 필수 칸 경고로 포커스를 받는다(직접 입력).
    QuickConnect(ConnectSpec),
    Test(ConnectSpec),
    Disconnect,
    Save {
        name: String,
        spec: ConnectSpec,
        /// 목록에서 불러온 프로필의 이름을 바꿔 저장한 경우 = 옛 이름(호스트가 옛 항목을 지운다 · 사용자 09-16
        /// "New가 아니면 새 프로필이 아니라 이름 변경"). New(빈 폼)면 None.
        rename_from: Option<String>,
        /// ★ 프로필 변수(T-153 후속 10-27 · docs/63 §11 프로필 층) — 호스트가 스펙 저장 뒤 `Vault::set_vars`로 쓴다(이름은 대문자 · 값 글자 그대로).
        vars: Vec<(String, String)>,
    },
    /// ★ 폼의 [프로필 변수 (n)…] 버튼 — 호스트가 프로필 변수 창을 연다(창의 편집은 `set_var`/`remove_var`로 폼에 돌아온다 = 바뀜 · Save에 실린다).
    EditVars,
    /// 프로필 콤보에서 이름을 골랐다 — 호스트가 저장소에서 스펙을 읽어 [`ConnectPanel::fill`]로 채운다.
    LoadProfile(String),
    /// 입력란 우클릭 메뉴에서 고른 클립보드 행동 — OS 클립보드는 호스트(창) 몫.
    Edit(EditCtxAction),
    /// 저장 버튼 아래 파일 줄의 복사 버튼 — 접속 창이 목록 우클릭 메뉴와 **같은 진입점**(`ConnWin::copy_profile_file`)으로 처리한다(사용자 09-22).
    CopyFile(ProfileFile),
}

/// 저장소의 프로필 변수(`var.<이름>=값` 줄 · 없거나 실패 = 빈 목록) — 폼 `fill`의 셋째 인자(T-153 후속 10-27).
pub(crate) fn profile_vars(name: &str) -> Vec<(String, String)> {
    nsql_vault::Vault::open_default()
        .and_then(|v| v.vars(name))
        .unwrap_or_default()
}

/// 프로필 설정 파일의 무엇을 복사하는가(상세 보기 버튼 · 목록 우클릭 메뉴 공용).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProfileFile {
    /// `<해시>.conf`
    Name,
    /// 전체 경로
    Path,
}

/// 접속 상태(상태줄 색·문구의 단일 원천).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConnState {
    Idle,
    Connecting,
    Connected(String),
    Failed(String),
    Testing,
    TestOk(String),
}

/// [`ConnectPanel::tab`]의 결과(T-239 3단계).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabOut {
    /// 폼 안에서 옮겼다.
    Stayed,
    /// 폼의 끝(앞) 칸이었다 — 창이 바깥 정지로.
    Left,
}

/// 폼의 Tab 정지 하나(T-239 3단계 2) — 입력 칸이거나 입력 칸이 아닌 컨트롤(`own_focus` 의 번호).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    Field(Field),
    Ctl(usize),
}

/// 입력 칸 아닌 컨트롤의 이름(번호 = `own_focus` · `ctl_hit` 의 차례 · 포커스 덤프용).
const CTL_NAMES: [&str; 12] = [
    "dialect", "savepw", "test", "connect", "save", "env", "quickbtn", "vars", "sshbtn",
    "readonly", "nopw", "role",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    /// 간략 접속 문자열 칸(폼 맨 위 · 저장본·필수 판정 밖 · Enter = 간략 접속).
    Quick,
    Host,
    Port,
    /// ★ SSH 터널 대상 `user@host[:port]`(T-3 2차 · 160차 · `?ssh=` · 네트워크 방언만 · 선택) — 허브가 시스템 ssh로 포워딩한다(D-388).
    Ssh,
    /// SSH 개인 키 경로(`?ssh_key=` · 선택 · 비우면 사용자의 ssh 설정·에이전트).
    SshKey,
    Database,
    /// 기본 스키마(`?schema=` · Oracle CURRENT_SCHEMA · PG search_path · 그 외 숨김 · 사용자 09-18).
    Schema,
    User,
    Password,
    Name,
}

const FIELDS: [Field; 10] = [
    Field::Quick,
    Field::Name,
    Field::Host,
    Field::Port,
    Field::Database,
    Field::User,
    Field::Password,
    Field::Schema,
    Field::Ssh,
    Field::SshKey,
];

pub(crate) struct ConnectPanel {
    bounds: Rect,
    scale: f32,
    /// 상태 메시지(접속 실패/성공) — 워드랩 · 넘치면 세로 스크롤(사용자 09-14).
    status_scroll: i32,
    status_bars: ScrollBars,
    /// 페인트가 잰 상태 메시지 콘텐츠 높이(px) — 이벤트 경로(폰트 없음)가 스크롤 범위에 쓴다.
    status_content_h: std::cell::Cell<i32>,
    /// Port 입력란 폭(논리 px · 설정 `conn.port_w` · 기본 72 — 09-19 mac에서 58은 "1522"가 잘렸다).
    port_w: f32,
    focused: bool,
    dialect: Combo,
    host: TextBox,
    port: TextBox,
    /// ★ SSH 터널(T-3 2차 · 160차 · 161차 접힘): 자주 안 쓰는 칸이라 **기본 접힘**(사용자 10-28) — 프로필 변수 줄 오른쪽 [SSH 터널…]
    ///   버튼으로 펼치면 그 아래 한 줄 = 대상(왼쪽) + 키 경로(오른쪽) · 접어도 값은 유지(스펙·저장본에 그대로) · 값이 있는 프로필을
    ///   불러오면 자동 펼침 · 파일 방언은 버튼·칸 모두 숨김.
    ssh: TextBox,
    ssh_key: TextBox,
    ssh_open: bool,
    ssh_btn: Button,
    database: TextBox,
    schema: TextBox,
    user: TextBox,
    password: TextBox,
    name: TextBox,
    /// ★ 간략 접속 문자열 칸 + 버튼(사용자 10-22) — 저장본 밖(바뀜 표식 없음).
    quick: TextBox,
    quick_btn: Button,
    /// 목록에서 불러온 프로필 이름(New/clear면 None) — 저장 시 이름 변경 판정용(09-16).
    loaded_name: Option<String>,
    /// ★ 서버 유형 콤보(사용자 10-01 · 기본 스키마 줄 오른쪽) — 프로필 편집 = **영속**(Save로 저장) · 목록 우클릭과 같은 값.
    env: Combo,
    save_pw: Checkbox,
    /// ★ 읽기 전용 프로필(T-31b · D-458 · 11-04): 비밀번호 줄의 저장 체크 왼쪽 · 프로필 키 `readonly=` · 접속 문자열 `?readonly=on`.
    read_only: Checkbox,
    /// ★ 비밀번호 없음(T-133 · D-484 · 사용자 11-21 — 문서 권장 D-115 "두지 않음"을 뒤집은 결정): 사용자 줄 오른쪽 · 켜면
    ///   Password 필수 면제 + **빈 비밀번호를 명시**(`Some("")` = CLI `user:@host`와 같은 뜻 · 묻기 모달 없음) · Oracle은 User도
    ///   면제(둘 다 비면 OS 인증 `/` — OCI 드라이버만 · Thin은 안내 오류) · 프로필 키 `nopassword=on`.
    no_pw: Checkbox,
    /// 불러온 프로필의 역할(`role=SYSDBA` …) — 폼에 칸은 없지만 **그대로 들고 있다가** 스펙에 돌려준다(종전에는 폼에서
    ///   Save하면 사라졌다 · Oracle만 · 새 값은 접속 문자열/CLI로).
    role_other: Option<String>,
    /// ★ Oracle 역할 콤보(D-487 ③ · 사용자 11-21): 일반 / SYSDBA / SYSOPER — DBMS 줄 오른쪽 · Oracle일 때만 보인다 ·
    ///   값 = 드라이버가 받는 대문자 그대로(`none` = 역할 없음). 콤보에 없는 역할(SYSASM 등)은 `role_other`가 보존한다.
    role: Combo,
    test_btn: Button,
    connect_btn: Button,
    save_btn: Button,
    /// ★ 프로필 변수(T-153 후속 10-27): 폼이 든 목록(저장본과 비교 = `Dirty::Vars`) + 서버 유형 줄 아래 전폭 버튼 [프로필 변수 (n)…].
    vars: Vec<(String, String)>,
    vars_btn: Button,
    /// 저장 버튼 아래 한 줄: 프로필 설정 파일 이름(`<해시>.conf` · 사용자 09-22 "해시와 프로필을 연결해 판단할 수 있게") + 복사 버튼.
    file_rect: Rect,
    /// 파일 줄의 복사 버튼(부품 `copybtn` · 눌림 → 체크 → 복귀 · 사용자 09-23).
    copy: crate::copybtn::CopyBtn,
    /// 복사 버튼 누름(놓을 때 동작 · 사용자 10-09).
    copy_armed: bool,
    field_focus: Option<Field>,
    /// 포커스된 입력 칸 아닌 컨트롤(번호) — `field_focus` 가 `Some` 이면 늘 `None`(포커스는 [`Self::set_stop`] 하나로만 바꾼다).
    ctl_focus: Option<usize>,
    /// 마지막으로 포커스였던 입력 칸 — 마우스로 컨트롤을 누른 뒤 여기로 돌아온다(T-239 R7).
    last_field: Option<Field>,
    /// 마우스로 연 콤보가 닫히면 돌아갈 입력 칸(열린 동안만 콤보가 포커스).
    mouse_prev: Option<Option<Field>>,
    /// 동작(Test/Connect/Save)을 눌렀을 때 비어 있던 필수 칸 — 경고 띠 · 채우면 즉시 해제(22 §10).
    warn: Vec<Field>,
    /// 방언 콤보가 바꾼 기본 포트(사용자가 손대지 않은 포트 칸만 따라간다).
    auto_port: Option<u16>,
    pub(crate) state: ConnState,
    connected: bool,
    /// 저장본 스냅숏(불러오기·New·Save 성공 때 갱신) — 지금 값과 다르면 "바뀜"(T-131).
    snap: FormSnap,
    /// 마지막 `sync_dirty`의 바뀐 칸(그리기는 &self라 여기서 읽는다).
    dirty_now: Vec<Dirty>,
    /// ★ T-131 잔여(10-30): 그릴 때 적어 둔 **바뀐 칸의 라벨 사각형**(라벨 글 + 표식) — 클릭 = 그 칸만 저장본으로 되돌리기.
    label_hits: std::cell::RefCell<Vec<(Field, Rect)>>,
}

/// 폼 값의 스냅숏(저장본 · 09-19 T-131) — 칸별 비교로 "바뀜"을 판정한다(공백은 양끝만 정규화).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct FormSnap {
    pub name: String,
    pub dialect: String,
    pub host: String,
    pub port: String,
    /// SSH 터널 대상·키(네트워크 방언만 · 파일 방언은 빈 값).
    pub ssh: String,
    pub ssh_key: String,
    pub database: String,
    pub schema: String,
    pub user: String,
    pub password: String,
    pub save_pw: bool,
    pub read_only: bool,
    pub no_pw: bool,
    /// Oracle 역할 콤보 값(`none`·`SYSDBA`·`SYSOPER` · Oracle이 아니면 `none`).
    pub role: String,
    /// 서버 유형 저장 값(`none`·`dev`·`test`·`prod`).
    pub env: String,
    /// 프로필 변수(이름 대문자 · 값 글자 그대로 · 순서 포함).
    pub vars: Vec<(String, String)>,
}

/// 바뀐 칸(순수 판정 · MC/DC: 칸마다 독립).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dirty {
    Name,
    Dialect,
    Host,
    Port,
    Ssh,
    SshKey,
    Database,
    Schema,
    User,
    Password,
    SavePw,
    ReadOnly,
    NoPw,
    Role,
    Env,
    Vars,
}

/// 어느 동작의 필수 검사인가(22 §10): Save는 Password 대신 프로필 이름.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormAction {
    Connect,
    Save,
}

/// 폼의 칸 ↔ 원장의 로그인 항목.
fn field_of(f: nsql_core::LoginField) -> Field {
    use nsql_core::LoginField as L;
    match f {
        L::Host => Field::Host,
        L::Port => Field::Port,
        L::Database => Field::Database,
        L::Schema => Field::Schema,
        L::User => Field::User,
        L::Password => Field::Password,
    }
}

/// 이 방언·동작에서 필수인 폼 칸(라벨 `*`의 근거 · 원장 = `Dialect::login_required`).
fn required_fields(dialect: Dialect, action: FormAction) -> Vec<Field> {
    let mut out: Vec<Field> = dialect
        .login_required()
        .iter()
        .copied()
        .map(field_of)
        .filter(|f| action == FormAction::Connect || *f != Field::Password)
        .collect();
    if action == FormAction::Save {
        out.insert(0, Field::Name);
    }
    out
}

/// ★ "비밀번호 없음" 체크가 면제하는 칸(순수 · T-133): Password(모든 방언) · Oracle은 User도(OS 인증 `/`).
fn no_pw_exempt(dialect: Dialect, no_pw: bool, f: Field) -> bool {
    no_pw && (f == Field::Password || (f == Field::User && dialect == Dialect::Oracle))
}

/// 빠진 필수 칸(순수 판정 · MC/DC: 방언 × 동작 × 칸별 빈 값) — 폼 순서대로.
fn missing_fields(dialect: Dialect, action: FormAction, now: &FormSnap) -> Vec<Field> {
    let empty = |f: Field| match f {
        Field::Quick => false,
        Field::Name => now.name.trim().is_empty(),
        Field::Host => now.host.trim().is_empty(),
        Field::Port => now.port.trim().is_empty(),
        // SSH 칸은 늘 선택(필수 판정 밖).
        Field::Ssh | Field::SshKey => false,
        Field::Database => now.database.trim().is_empty(),
        Field::Schema => now.schema.trim().is_empty(),
        Field::User => now.user.trim().is_empty(),
        Field::Password => now.password.is_empty(),
    };
    let req: Vec<Field> = required_fields(dialect, action)
        .into_iter()
        .filter(|f| !no_pw_exempt(dialect, now.no_pw, *f))
        .collect();
    let mut out: Vec<Field> = Vec::new();
    for f in [Field::Name]
        .into_iter()
        .chain(FIELDS.into_iter().filter(|f| *f != Field::Name))
    {
        if req.contains(&f) && empty(f) && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

pub(crate) fn dirty_fields(base: &FormSnap, now: &FormSnap) -> Vec<Dirty> {
    let ne = |a: &str, b: &str| a.trim() != b.trim();
    let mut out = Vec::new();
    if ne(&base.name, &now.name) {
        out.push(Dirty::Name);
    }
    if ne(&base.dialect, &now.dialect) {
        out.push(Dirty::Dialect);
    }
    if ne(&base.host, &now.host) {
        out.push(Dirty::Host);
    }
    if ne(&base.port, &now.port) {
        out.push(Dirty::Port);
    }
    if ne(&base.ssh, &now.ssh) {
        out.push(Dirty::Ssh);
    }
    if ne(&base.ssh_key, &now.ssh_key) {
        out.push(Dirty::SshKey);
    }
    if ne(&base.database, &now.database) {
        out.push(Dirty::Database);
    }
    if ne(&base.schema, &now.schema) {
        out.push(Dirty::Schema);
    }
    if ne(&base.user, &now.user) {
        out.push(Dirty::User);
    }
    // 비밀번호는 공백도 값이다.
    if base.password != now.password {
        out.push(Dirty::Password);
    }
    if base.save_pw != now.save_pw {
        out.push(Dirty::SavePw);
    }
    if base.read_only != now.read_only {
        out.push(Dirty::ReadOnly);
    }
    if base.no_pw != now.no_pw {
        out.push(Dirty::NoPw);
    }
    if base.role != now.role {
        out.push(Dirty::Role);
    }
    if base.env != now.env {
        out.push(Dirty::Env);
    }
    if base.vars != now.vars {
        out.push(Dirty::Vars);
    }
    out
}

/// 서버 유형 콤보 항목 — 값 = 저장 값 · 라벨 = 정식 용어 + 3자리 약어(사용자 10-01).
fn env_items() -> Vec<ComboItem> {
    std::iter::once(None)
        .chain(nsql_script::ConnEnv::ALL.into_iter().map(Some))
        .map(|e| {
            ComboItem::new(
                e.map_or("none", nsql_script::ConnEnv::as_str),
                crate::app::drop::env_label(e),
            )
        })
        .collect()
}

/// 역할 콤보 항목 — 값 = 드라이버가 받는 대문자(`none` = 없음).
fn role_items() -> Vec<ComboItem> {
    vec![
        ComboItem::new("none", t(Msg::RoleNormal)),
        ComboItem::new("SYSDBA", "SYSDBA"),
        ComboItem::new("SYSOPER", "SYSOPER"),
    ]
}

fn env_value(e: Option<nsql_script::ConnEnv>) -> &'static str {
    e.map_or("none", nsql_script::ConnEnv::as_str)
}

/// ★ 간략 접속의 자동 프로필 이름(순수 · 사용자 10-22): `방언-호스트[-DB]`(파일 방언 = `방언-파일이름`) · 이름 규칙 밖 글자는 `_` ·
/// 64자 상한 · 이미 있으면 `-2`, `-3`… (`exists` = 저장소 조회).
pub(crate) fn quick_profile_name(spec: &ConnectSpec, exists: impl Fn(&str) -> bool) -> String {
    let d = spec.dialect.map_or("db".to_string(), |d| d.to_string());
    let mut parts: Vec<String> = vec![d];
    // ★ ODBC(사용자 10-23 맥 실기 "odbc-Driver__SQL_Server__Server_192…"): 접속 문자열 전체가 `database`에 들어오므로
    //   파일 규칙 대신 `odbc-<DSN>` · `odbc-<Driver>-<host>`(Driver= 값 + `odbc_endpoint` 호스트) · 둘 다 없으면 `odbc`.
    let odbc = spec.dialect == Some(Dialect::Odbc);
    match (&spec.host, &spec.database) {
        (_, Some(cs)) if odbc => parts.extend(odbc_name_parts(cs)),
        (Some(h), db) => {
            parts.push(h.clone());
            if let Some(db) = db {
                parts.push(db.clone());
            }
        }
        (None, Some(db)) => {
            // 파일 방언 = 파일 이름(확장자 뺌) — `\`·`/` 둘 다 구분자로 잘라 3-OS 같은 결과(CI mac/linux 발견 10-22 ·
            //   Unix `Path`는 `\`를 구분자로 보지 않는다).
            let leaf = db.rsplit(['\\', '/']).next().unwrap_or(db);
            let stem = match leaf.rfind('.') {
                Some(i) if i > 0 => &leaf[..i],
                _ => leaf,
            };
            parts.push(stem.to_string());
        }
        (None, None) => {}
    }
    let raw = parts.join("-");
    let mut base: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    base = base.trim_start_matches('.').to_string();
    base.truncate(60);
    if !exists(&base) {
        return base;
    }
    (2..1000)
        .map(|n| format!("{base}-{n}"))
        .find(|c| !exists(c))
        .unwrap_or(base)
}

/// ODBC 접속 문자열에서 이름 조각(순수): `DSN=x` → `[x]` · 그 밖 = `Driver=` 값(중괄호 뺌) + 호스트(`odbc_endpoint`) 중 있는 것.
fn odbc_name_parts(cs: &str) -> Vec<String> {
    let mut driver = None;
    for part in cs.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches(|c| c == '{' || c == '}').trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "dsn" if !v.is_empty() => return vec![v.to_string()],
            "driver" if !v.is_empty() => driver = Some(v.to_string()),
            _ => {}
        }
    }
    let host = nsql_script::connect::odbc_endpoint(cs).map(|(h, _)| h);
    driver.into_iter().chain(host).collect()
}

/// 방언 콤보 항목(순수): 전 방언 + **Oracle 뒤에 드라이버 변형 2**(`Oracle (Thin)` · `Oracle (OCI)` · 사용자 10-23) — 값은 접속 문자열
/// `?driver=`와 같은 꼴(`oracle?driver=thin`) · 기본 `Oracle` = 설정 `oracle.driver`를 따른다 · 이 빌드에 없는 방언은 "(no driver)"(접속 때 자동 설치).
fn dialect_items(available: &[Dialect]) -> Vec<ComboItem> {
    let mut items = Vec::with_capacity(Dialect::ALL.len() + 2);
    for d in Dialect::ALL {
        let label = if available.contains(&d) {
            d.display_name().to_string()
        } else {
            format!("{} {}", d.display_name(), t(Msg::ValNoDriver))
        };
        items.push(ComboItem::new(d.to_string(), label));
        if d == Dialect::Oracle {
            for (drv, name) in [("thin", "Thin"), ("oci", "OCI")] {
                items.push(ComboItem::new(
                    dialect_value(d, Some(drv)),
                    format!("{} ({name})", d.display_name()),
                ));
            }
        }
    }
    items
}

/// 콤보 값 = 방언 이름 (+ `?driver=<변형>`).
fn dialect_value(d: Dialect, driver: Option<&str>) -> String {
    match driver.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => format!("{d}?driver={v}"),
        None => d.to_string(),
    }
}

/// 콤보 값 → (방언, 드라이버 변형). 모르는 값 = SQLite(종전과 같다).
fn split_dialect_value(v: &str) -> (Dialect, Option<String>) {
    let (name, tail) = v.split_once('?').unwrap_or((v, ""));
    let d = Dialect::from_name(name).unwrap_or(Dialect::Sqlite);
    let driver = tail
        .strip_prefix("driver=")
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    (d, driver)
}

fn digits_only(c: char) -> bool {
    c.is_ascii_digit()
}

impl ConnectPanel {
    /// `available` = 이 빌드에 드라이버가 있는 방언. 콤보는 **전 방언**을 보이고 없는 것은 "(no driver)"를 붙인다 —
    /// 저장된 프로필(예: PostgreSQL · 드라이버는 M4)을 그대로 불러와 보이게(09-14).
    pub(crate) fn new(available: Vec<Dialect>) -> Self {
        let first = available.first().copied().unwrap_or(Dialect::Sqlite);
        let mut p = ConnectPanel {
            bounds: Rect::new(0, 0, 0, 0),
            scale: 1.0,
            status_scroll: 0,
            status_bars: ScrollBars::new(),
            status_content_h: std::cell::Cell::new(0),
            port_w: 72.0,
            focused: false,
            // 초기 선택 = 항목 **값** 기준(Oracle 변형 2개가 끼어 `Dialect::ALL` 위치와 어긋난다 · 10-23).
            dialect: {
                let items = dialect_items(&available);
                let at = items
                    .iter()
                    .position(|i| i.value == first.to_string())
                    .unwrap_or(0);
                Combo::new(items, at)
            },
            host: TextBox::new(t(Msg::PhHost)),
            port: TextBox::new(""),
            ssh: TextBox::new(t(Msg::PhSsh)),
            ssh_key: TextBox::new(t(Msg::PhSshKey)),
            ssh_open: false,
            ssh_btn: Button::new(t(Msg::BtnSshOpen)),
            database: TextBox::new(t(Msg::PhDatabase)),
            schema: TextBox::new(t(Msg::PhSchema)),
            user: TextBox::new(t(Msg::PhUser)),
            password: TextBox::new(t(Msg::PhPassword)),
            name: TextBox::new(t(Msg::PhProfileName)),
            quick: TextBox::new(t(Msg::PhQuickConnect)),
            quick_btn: Button::new(t(Msg::BtnQuickConnect)),
            loaded_name: None,
            env: Combo::new(env_items(), 0),
            save_pw: Checkbox::new(t(Msg::LblSavePassword), true),
            read_only: Checkbox::new(t(Msg::LblReadOnly), false),
            no_pw: Checkbox::new(t(Msg::LblNoPassword), false),
            role_other: None,
            role: Combo::new(role_items(), 0),
            test_btn: Button::new(t(Msg::BtnTest)),
            connect_btn: Button::new(t(Msg::BtnConnect)),
            save_btn: Button::new(t(Msg::BtnSave)),
            vars: Vec::new(),
            vars_btn: Button::new(tf(Msg::BtnProfileVars, &["0"])),
            file_rect: Rect::default(),
            copy: crate::copybtn::CopyBtn::new(),
            copy_armed: false,
            field_focus: None,
            ctl_focus: None,
            last_field: None,
            mouse_prev: None,
            warn: Vec::new(),
            auto_port: None,
            snap: FormSnap::default(),
            dirty_now: Vec::new(),
            label_hits: std::cell::RefCell::new(Vec::new()),
            state: ConnState::Idle,
            connected: false,
        };
        p.port.set_char_filter(Some(digits_only));
        p.port.set_max_chars(5);
        p.password.set_masked(true);
        p.apply_dialect(first);
        // 저장본 = 지금의 초기값(방언 콤보 · 기본 포트 · "비밀번호 저장" 켬). 빈 `FormSnap`을 기준으로 두면
        // 아무것도 만지지 않은 첫 프레임부터 "바뀜"이라 시작 직후 Details가 저장/버림 팝업을 띄웠다(mac 09-21).
        p.mark_saved();
        p
    }

    /// 언어 전환 — 라벨·placeholder 재생성(TextBox는 본문 보존 재생성).
    pub(crate) fn relabel(&mut self) {
        self.save_pw = Checkbox::new(t(Msg::LblSavePassword), self.save_pw.is_checked());
        self.read_only = Checkbox::new(t(Msg::LblReadOnly), self.read_only.is_checked());
        self.no_pw = Checkbox::new(t(Msg::LblNoPassword), self.no_pw.is_checked());
        let ev = self.env.selected_value();
        self.env = Combo::new(env_items(), 0);
        self.env.select_value(&ev);
        self.env.set_scale(self.scale);
        let rv = self.role.selected_value();
        self.role = Combo::new(role_items(), 0);
        self.role.select_value(&rv);
        self.role.set_scale(self.scale);
        self.test_btn.set_label(t(Msg::BtnTest));
        self.save_btn.set_label(t(Msg::BtnSave));
        self.update_connect_label();
        let rebuild = |tb: &mut TextBox, ph: &str, masked: bool| {
            let text = tb.text();
            let mut n = TextBox::new(ph).with_text(&text);
            n.set_masked(masked);
            *tb = n;
        };
        let db_ph = self.database_placeholder();
        rebuild(&mut self.host, t(Msg::PhHost), false);
        rebuild(&mut self.ssh, t(Msg::PhSsh), false);
        rebuild(&mut self.ssh_key, t(Msg::PhSshKey), false);
        rebuild(&mut self.database, &db_ph, false);
        rebuild(&mut self.schema, t(Msg::PhSchema), false);
        rebuild(&mut self.user, t(Msg::PhUser), false);
        rebuild(&mut self.password, t(Msg::PhPassword), true);
        rebuild(&mut self.name, t(Msg::PhProfileName), false);
        rebuild(&mut self.quick, t(Msg::PhQuickConnect), false);
        self.quick_btn.set_label(t(Msg::BtnQuickConnect));
        self.vars_btn
            .set_label(tf(Msg::BtnProfileVars, &[&self.vars.len().to_string()]));
        self.sync_ssh_btn();
        self.layout_inner();
    }

    /// SSH 펼침 버튼 라벨 = 접힘 "SSH 터널…" · 접힘 + 값 있음 "SSH 터널 (켬)…" · 펼침 "SSH 터널 접기".
    fn sync_ssh_btn(&mut self) {
        let has = !self.ssh.text().trim().is_empty() || !self.ssh_key.text().trim().is_empty();
        self.ssh_btn.set_label(t(if self.ssh_open {
            Msg::BtnSshClose
        } else if has {
            Msg::BtnSshOpenSet
        } else {
            Msg::BtnSshOpen
        }));
    }

    /// SSH 칸 펼침/접힘(버튼 · 시험) — 접어도 값은 그대로 · 펼치면 대상 칸에 포커스.
    pub(crate) fn set_ssh_open(&mut self, open: bool) {
        if self.ssh_open == open {
            return;
        }
        self.ssh_open = open;
        if open {
            self.set_stop(Some(Stop::Field(Field::Ssh)));
        } else if matches!(self.field_focus, Some(Field::Ssh | Field::SshKey)) {
            let f = self.home_field();
            self.set_stop(Some(Stop::Field(f)));
        }
        self.sync_ssh_btn();
        self.layout_inner();
        self.sync_focus();
    }

    fn selected_dialect(&self) -> Dialect {
        split_dialect_value(&self.dialect.selected_value()).0
    }

    /// 콤보가 고른 드라이버 변형(`Oracle (Thin)` → "thin" · 기본 항목 = None = 설정 `oracle.driver`).
    fn selected_driver(&self) -> Option<String> {
        split_dialect_value(&self.dialect.selected_value()).1
    }

    fn database_placeholder(&self) -> String {
        let d = self.selected_dialect();
        let base = match d {
            Dialect::Sqlite | Dialect::Duckdb | Dialect::Access => t(Msg::PhSqliteFile),
            Dialect::Odbc => t(Msg::PhDsn),
            Dialect::Oracle => t(Msg::PhService),
            _ => t(Msg::PhDatabase),
        };
        // 선택 칸은 "(optional)"을 뒤에(22 §10 · 필수 칸은 `*`).
        if d.login_required()
            .contains(&nsql_core::LoginField::Database)
        {
            base.to_string()
        } else {
            format!("{base} {}", t(Msg::PhOptional))
        }
    }

    /// 방언 변경 — 기본 포트 반영 · 파일 기반이면 호스트/포트 숨김.
    fn apply_dialect(&mut self, d: Dialect) {
        let cur: Option<u16> = self.port.text().trim().parse().ok();
        if cur.is_none() || cur == self.auto_port {
            self.auto_port = d.default_port();
            self.port
                .set_text(&d.default_port().map(|p| p.to_string()).unwrap_or_default());
        }
        let text = self.database.text();
        self.database = TextBox::new(self.database_placeholder()).with_text(&text);
        self.layout_inner();
        self.unhide_focus();
    }

    /// 포커스가 지금 폼에 없는 칸(파일 기반의 Host · Port · 접힌 SSH · 해당 없는 Schema)에 남아 있으면 보이는 칸으로 옮긴다 —
    /// 방언을 바꾸거나 프로필을 불러 폼 꼴이 달라질 때(T-239 판정 관찰 12-10: SQLite 프로필 폼의 포커스가 숨은 Host에 있었다).
    fn unhide_focus(&mut self) {
        let Some(f) = self.field_focus else {
            return;
        };
        if self.visible_fields().contains(&f) {
            return;
        }
        let f = self.home_field();
        self.set_stop(Some(Stop::Field(f)));
    }

    /// 저장소에서 읽은 스펙으로 폼을 채운다.
    pub(crate) fn fill(&mut self, name: &str, spec: &ConnectSpec, vars: Vec<(String, String)>) {
        self.loaded_name = Some(name.to_string());
        self.vars = vars;
        self.env.select_value(env_value(spec.env));
        if let Some(d) = spec.dialect {
            self.dialect
                .select_value(&dialect_value(d, spec.driver.as_deref()));
            self.auto_port = d.default_port();
        }
        self.host.set_text(spec.host.as_deref().unwrap_or(""));
        self.port
            .set_text(&spec.port.map(|p| p.to_string()).unwrap_or_default());
        self.ssh.set_text(spec.ssh.as_deref().unwrap_or(""));
        self.ssh_key.set_text(spec.ssh_key.as_deref().unwrap_or(""));
        // 값이 있는 프로필 = 자동 펼침(사용자가 SSH가 걸린 프로필임을 바로 보게) · 없으면 접힘.
        self.ssh_open = spec.ssh.is_some() || spec.ssh_key.is_some();
        self.database
            .set_text(spec.database.as_deref().unwrap_or(""));
        self.schema.set_text(spec.schema.as_deref().unwrap_or(""));
        self.user.set_text(spec.user.as_deref().unwrap_or(""));
        self.password
            .set_text(spec.password.as_deref().unwrap_or(""));
        self.save_pw.set_checked(spec.password.is_some());
        self.read_only.set_checked(spec.read_only == Some(true));
        self.no_pw.set_checked(spec.password.as_deref() == Some(""));
        self.set_role(spec.role.as_deref());
        self.name.set_text(name);
        let d = self.selected_dialect();
        self.apply_dialect(d);
        self.mark_saved();
    }

    /// 폼 → 스펙(GUI·CLI 공용 검증). 실패 문구는 상태줄로.
    fn build_spec(&self) -> Result<ConnectSpec, String> {
        let port = self.port.text().trim().parse::<u16>().ok();
        let mut spec = ConnectSpec::from_parts(
            self.selected_dialect(),
            &self.host.text(),
            port,
            &self.database.text(),
            &self.user.text(),
            &self.password.text(),
        )?;
        let sc = self.schema.text();
        if self.schema_applies() && !sc.trim().is_empty() {
            spec.schema = Some(sc.trim().to_string());
        }
        // ★ SSH 터널(T-3 2차): 네트워크 방언만 · 빈 칸 = 없음 · 접속 문자열 `?ssh=`·`?ssh_key=`와 같은 값(볼트 `ssh=` 줄로 저장).
        if self.ssh_applies() {
            let opt = |tb: &TextBox| {
                let v = tb.text();
                let v = v.trim();
                (!v.is_empty()).then(|| v.to_string())
            };
            spec.ssh = opt(&self.ssh);
            spec.ssh_key = opt(&self.ssh_key);
        }
        // 서버 유형 = 콤보(Save = 프로필에 영속 · 접속 = 이 값으로 붙는다).
        spec.env = nsql_script::ConnEnv::from_name(&self.env.selected_value());
        // ★ 읽기 전용(T-31b · D-458): 켜졌을 때만 키를 쓴다(끔 = 키 없음 = 보통).
        spec.read_only = self.read_only.is_checked().then_some(true);
        // ★ 비밀번호 없음(T-133): 빈 비밀번호를 **명시** — `from_parts`는 빈 칸을 `None`(= 묻는다)으로 만들기 때문에 여기서 덮는다.
        if self.no_pw_on() {
            spec.password = Some(String::new());
        }
        // 역할은 폼에 칸이 없다 — 불러온 값을 그대로 돌려준다(Oracle만).
        if self.selected_dialect() == Dialect::Oracle {
            spec.role = self.role_value();
        }
        // 드라이버 변형(Oracle Thin/OCI · 사용자 10-23 "접속 폼에 드라이버 선택") = 접속 문자열 `?driver=`와 같은 값.
        spec.driver = self.selected_driver();
        Ok(spec)
    }

    /// 목록 메뉴에서 유형을 바꿨다(이미 저장됨) — 그 프로필이 폼에 올라와 있으면 콤보와 저장본을 함께 맞춘다(바뀜 아님).
    pub(crate) fn set_env_if_loaded(&mut self, name: &str, env: Option<nsql_script::ConnEnv>) {
        if self.loaded_name.as_deref() == Some(name) {
            self.env.select_value(env_value(env));
            self.snap.env = env_value(env).to_string();
        }
    }

    /// SSH 터널 칸이 뜻이 있는 방언 = 네트워크 방언 전부(파일 방언은 숨김) — 스펙·저장본의 기준(접힘과 무관).
    fn ssh_applies(&self) -> bool {
        !self.file_based()
    }

    /// SSH 칸이 지금 화면에 있는가 = 네트워크 방언 + 펼침(배치·Tab 순서의 기준).
    fn ssh_shown(&self) -> bool {
        self.ssh_applies() && self.ssh_open
    }

    /// 기본 스키마 칸이 뜻이 있는 방언(Oracle · PostgreSQL) — SQL Server는 Database가 그 자리 · 파일 방언은 없음.
    fn schema_applies(&self) -> bool {
        matches!(self.selected_dialect(), Dialect::Oracle | Dialect::Postgres)
    }

    /// ★ Database 칸이 **마지막 줄(서버 유형 왼쪽 · 기본 스키마 자리)** 로 가는가(사용자 10-01): 스키마 칸이 없는 네트워크 방언
    /// (SQL Server · MySQL) — Database가 선택 칸이라 기본 스키마와 같은 성격. 파일 방언은 경로 칸이 줄 전체라 제자리.
    fn db_in_last_row(&self) -> bool {
        !self.schema_applies() && !self.file_based()
    }

    /// 새 프로필 — 폼 비우기(DB 종류는 유지).
    pub(crate) fn clear(&mut self) {
        self.loaded_name = None;
        self.env.select_value("none");
        for tb in [
            &mut self.host,
            &mut self.port,
            &mut self.ssh,
            &mut self.ssh_key,
            &mut self.database,
            &mut self.schema,
            &mut self.user,
            &mut self.password,
            &mut self.name,
            &mut self.quick,
        ] {
            tb.set_text("");
        }
        self.save_pw.set_checked(false);
        self.read_only.set_checked(false);
        self.no_pw.set_checked(false);
        self.set_role(None);
        self.vars.clear();
        self.ssh_open = false;
        let d = self.selected_dialect();
        self.apply_dialect(d);
        self.mark_saved();
    }

    /// ★ 프로필 변수 목록(창이 표로 보인다 · 폼이 단일 원천).
    pub(crate) fn vars(&self) -> &[(String, String)] {
        &self.vars
    }

    /// 프로필 변수 넣기/바꾸기(이름은 대문자 정규화 · 값이 비면 삭제 = CLI `nsql conn var NAME=`와 같은 규칙) — 이름 규칙 밖이면 false.
    pub(crate) fn set_var(&mut self, name: &str, value: &str) -> bool {
        let key = name
            .trim()
            .trim_start_matches([':', '&'])
            .to_ascii_uppercase();
        if !nsql_vault::is_var_name(&key) {
            return false;
        }
        if let Some(v) = self.vars.iter_mut().find(|(n, _)| *n == key) {
            if value.is_empty() {
                self.vars.retain(|(n, _)| *n != key);
            } else {
                v.1 = value.to_string();
            }
        } else if !value.is_empty() {
            self.vars.push((key, value.to_string()));
        }
        true
    }

    pub(crate) fn remove_var(&mut self, name: &str) {
        let key = name.trim().to_ascii_uppercase();
        self.vars.retain(|(n, _)| *n != key);
    }

    /// 지금 값의 스냅숏.
    pub(crate) fn snapshot(&self) -> FormSnap {
        FormSnap {
            name: self.name.text(),
            dialect: self.dialect.selected_value(),
            host: self.host.text(),
            port: self.port.text(),
            ssh: if self.ssh_applies() {
                self.ssh.text()
            } else {
                String::new()
            },
            ssh_key: if self.ssh_applies() {
                self.ssh_key.text()
            } else {
                String::new()
            },
            database: self.database.text(),
            schema: if self.schema_applies() {
                self.schema.text()
            } else {
                String::new()
            },
            user: self.user.text(),
            // 비밀번호 없음이면 칸의 글은 쓰이지 않는다(숨긴 칸과 같은 규칙).
            password: if self.no_pw_on() {
                String::new()
            } else {
                self.password.text()
            },
            save_pw: self.save_pw.is_checked(),
            read_only: self.read_only.is_checked(),
            no_pw: self.no_pw_on(),
            role: if self.selected_dialect() == Dialect::Oracle {
                self.role.selected_value()
            } else {
                "none".to_string()
            },
            env: self.env.selected_value(),
            vars: self.vars.clone(),
        }
    }

    /// 지금 값을 저장본으로(불러오기 · New · Save 성공).
    pub(crate) fn mark_saved(&mut self) {
        self.snap = self.snapshot();
    }

    /// 저장본과 다른 칸.
    pub(crate) fn dirty(&self) -> Vec<Dirty> {
        dirty_fields(&self.snap, &self.snapshot())
    }

    /// 지금 상태(접속 전 저장 선수행의 실패 판정).
    pub(crate) fn state(&self) -> &ConnState {
        &self.state
    }

    pub(crate) fn is_dirty(&self) -> bool {
        !self.dirty().is_empty()
    }

    /// 자체 캡처용(`NSQL_STARTUP_CMD conn.edit:<프로필>`): 서비스/DB 칸과 사용자 칸에 글자를 덧붙여 "바뀜" 표식을 띄운다.
    pub(crate) fn capture_touch(&mut self) {
        let d = format!("{}X", self.database.text());
        self.database.set_text(&d);
        let u = format!("{}X", self.user.text());
        self.user.set_text(&u);
    }

    /// 그리기 직전(창이 부른다): 바뀐 칸을 컨트롤 표시(입력란 띠 · Save 색/라벨)에 반영한다.
    pub(crate) fn sync_dirty(&mut self) {
        let dirty = self.dirty();
        let is = |d: Dirty| dirty.contains(&d);
        self.host.set_modified(is(Dirty::Host));
        self.port.set_modified(is(Dirty::Port));
        self.ssh.set_modified(is(Dirty::Ssh));
        self.ssh_key.set_modified(is(Dirty::SshKey));
        self.sync_ssh_btn();
        self.database.set_modified(is(Dirty::Database));
        self.schema.set_modified(is(Dirty::Schema));
        self.user.set_modified(is(Dirty::User));
        self.password.set_modified(is(Dirty::Password));
        self.name.set_modified(is(Dirty::Name));
        // 경고 띠(빠진 필수 칸) — 글자를 넣으면 즉시 해제 · 경고 > 바뀜.
        let snap = self.snapshot();
        self.warn.retain(|f| match f {
            Field::Quick => false,
            Field::Name => snap.name.trim().is_empty(),
            Field::Host => snap.host.trim().is_empty(),
            Field::Port => snap.port.trim().is_empty(),
            Field::Ssh | Field::SshKey => false,
            Field::Database => snap.database.trim().is_empty(),
            Field::Schema => snap.schema.trim().is_empty(),
            Field::User => snap.user.trim().is_empty(),
            Field::Password => snap.password.is_empty(),
        });
        for f in FIELDS {
            let on = self.warn.contains(&f);
            self.textbox(f).set_warning(on);
        }
        let n = dirty.len();
        self.save_btn.set_tone(if n > 0 {
            ButtonTone::Accent
        } else {
            ButtonTone::Default
        });
        // 라벨은 늘 "Save" — 바뀜 표식은 그릴 때 같은 크기의 원으로 붙인다(글리프 `•`는 글꼴마다 크기가 달랐다).
        self.save_btn.set_label(t(Msg::BtnSave).to_string());
        self.vars_btn
            .set_label(tf(Msg::BtnProfileVars, &[&self.vars.len().to_string()]));
        self.dirty_now = dirty;
    }

    /// 가린 칸(비밀번호)에 포커스가 있는가 — IME 안내(`imehint`)의 조건.
    pub(crate) fn password_focused(&self) -> bool {
        self.field_focus == Some(Field::Password)
    }

    /// 비밀번호 칸의 창 좌표(IME 안내가 그 아래 붙는다).
    pub(crate) fn password_rect(&self) -> Rect {
        self.password.bounds()
    }

    /// 목록에서 불러온 프로필 이름(New면 None).
    pub(crate) fn loaded_name(&self) -> Option<String> {
        self.loaded_name.clone()
    }

    /// 폼의 접속 명칭(프로필 이름) — 접속 성공 시 '한 번 이상 접속' 목록에 올린다.
    pub(crate) fn profile_name(&self) -> String {
        self.name.text().trim().to_string()
    }

    pub(crate) fn set_state(&mut self, s: ConnState) {
        self.connected = matches!(s, ConnState::Connected(_));
        self.state = s;
        self.status_scroll = 0;
        self.update_connect_label();
    }

    fn update_connect_label(&mut self) {
        self.connect_btn.set_label(if self.connected {
            t(Msg::BtnDisconnect)
        } else {
            t(Msg::BtnConnect)
        });
    }

    // ── 레이아웃

    pub(crate) fn bounds(&self) -> Rect {
        self.bounds
    }

    fn s(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        self.scale = scale;
        for c in [
            &mut self.host,
            &mut self.port,
            &mut self.ssh,
            &mut self.ssh_key,
            &mut self.database,
            &mut self.schema,
            &mut self.user,
            &mut self.password,
            &mut self.name,
            &mut self.quick,
        ] {
            c.set_scale(scale);
        }
        self.quick_btn.set_scale(scale);
        self.dialect.set_scale(scale);
        self.env.set_scale(scale);
        self.role.set_scale(scale);
        self.save_pw.set_scale(scale);
        self.read_only.set_scale(scale);
        self.no_pw.set_scale(scale);
        self.test_btn.set_scale(scale);
        self.connect_btn.set_scale(scale);
        self.save_btn.set_scale(scale);
        self.vars_btn.set_scale(scale);
        self.ssh_btn.set_scale(scale);
        self.layout_inner();
    }

    fn file_based(&self) -> bool {
        self.selected_dialect().is_file_based()
    }

    /// 역할을 폼에 싣는다(순수하지 않은 얇은 창구): 아는 값(대소문자 무관) = 콤보 · 모르는 값 = `role_other`에 보존 · 없음 = `none`.
    fn set_role(&mut self, role: Option<&str>) {
        self.role.select_value("none");
        self.role_other = None;
        if let Some(r) = role {
            let up = r.trim().to_ascii_uppercase();
            if up == "SYSDBA" || up == "SYSOPER" {
                self.role.select_value(&up);
            } else if !up.is_empty() {
                self.role_other = Some(r.to_string());
            }
        }
    }

    /// 스펙에 실을 역할 — 콤보가 `none`이면 보존해 둔 모르는 역할(없으면 없음).
    fn role_value(&self) -> Option<String> {
        match self.role.selected_value().as_str() {
            "none" => self.role_other.clone(),
            v => Some(v.to_string()),
        }
    }

    /// "비밀번호 없음"이 켜져 있고 뜻이 있는가(파일 방언에는 칸이 없다).
    fn no_pw_on(&self) -> bool {
        self.no_pw.is_checked() && !self.file_based()
    }

    /// 라벨 위 · 필드 아래의 세로 폼. 반환: 상태줄 y.
    fn layout_inner(&mut self) {
        let mut inv = Invalidations::default();
        let b = self.bounds;
        let pad = self.s(10.0);
        // 라벨 16 + 3 — 입력란 포커스 링(바깥 2px)이 위 라벨과 겹치던 문제(사용자 09-14).
        let label_h = self.s(19.0);
        let field_h = self.s(26.0);
        let gap = self.s(8.0);
        let x = b.x + pad;
        let w = b.w - pad * 2;
        let mut y = b.y + pad;
        // 라벨 한 줄 + 컨트롤 한 줄. `inv`는 인자로 받아 캡처 충돌을 피한다.
        let place = |ctl: &mut dyn Widget, inv: &mut Invalidations, y: &mut i32, h: i32| {
            *y += label_h;
            ctl.set_bounds(Rect::new(x, *y, w, h), inv);
            *y += h + gap;
        };
        // ★ 간략 접속 줄이 맨 위(사용자 10-22): 접속 문자열 칸 + 버튼(포트 칸 폭).
        {
            y += label_h;
            let bw = self.s(self.port_w);
            self.quick
                .set_bounds(Rect::new(x, y, w - bw - gap, field_h), &mut inv);
            self.quick_btn
                .set_bounds(Rect::new(x + w - bw, y, bw, field_h), &mut inv);
            y += field_h + gap;
        }
        // 접속 명칭(프로필 이름) — 필수(사용자 09-14).
        place(&mut self.name, &mut inv, &mut y, field_h);
        let off = Rect::new(0, 0, 0, 0);
        // ★ DBMS | [역할](Oracle만 · D-487 ③) — 역할 폭 = 포트 칸의 1.5배 · 그 밖의 방언은 DBMS가 줄 전체.
        if self.selected_dialect() == Dialect::Oracle {
            y += label_h;
            let rw = self.s(self.port_w) * 3 / 2;
            self.dialect
                .set_bounds(Rect::new(x, y, w - rw - gap, field_h), &mut inv);
            self.role
                .set_bounds(Rect::new(x + w - rw, y, rw, field_h), &mut inv);
            y += field_h + gap;
        } else {
            place(&mut self.dialect, &mut inv, &mut y, field_h);
            self.role.set_bounds(off, &mut inv);
        }
        if self.file_based() {
            self.host.set_bounds(off, &mut inv);
            self.port.set_bounds(off, &mut inv);
            self.ssh.set_bounds(off, &mut inv);
            self.ssh_key.set_bounds(off, &mut inv);
        } else {
            // 호스트 + 포트 한 줄(포트 폭 고정).
            y += label_h;
            // Port = 5자리("65535")가 들어가는 58(사용자 09-14 · 43은 4자리도 잘림) · Host도 같은 14px 축소 · PANEL_W 292.
            let port_w = self.s(self.port_w);
            self.host
                .set_bounds(Rect::new(x, y, w - port_w - gap, field_h), &mut inv);
            self.port
                .set_bounds(Rect::new(x + w - port_w, y, port_w, field_h), &mut inv);
            y += field_h + gap;
        }
        if !self.db_in_last_row() {
            place(&mut self.database, &mut inv, &mut y, field_h);
        }
        // ★ 사용자 | [비밀번호 없음](T-133 · 네트워크 방언만 · 체크 폭 = 포트 칸의 1.5배 — 라벨이 길다).
        if self.file_based() {
            place(&mut self.user, &mut inv, &mut y, field_h);
            self.no_pw.set_bounds(off, &mut inv);
        } else {
            y += label_h;
            let nw = self.s(self.port_w) * 3 / 2;
            let ch = self.s(22.0);
            self.user
                .set_bounds(Rect::new(x, y, w - nw - gap, field_h), &mut inv);
            self.no_pw.set_bounds(
                Rect::new(x + w - nw, y + (field_h - ch) / 2, nw, ch),
                &mut inv,
            );
            y += field_h + gap;
        }
        // 비밀번호 + "저장" 체크박스 한 줄(사용자 10-01) — 체크 칸 폭 = 포트 칸과 같은 열(오른쪽 끝 정렬).
        {
            y += label_h;
            let cw = self.s(self.port_w);
            // ★ 비밀번호 | [읽기 전용] | [비밀번호 저장](T-31b · 체크 둘 = 포트 폭씩 · 비밀번호 칸이 그만큼 좁다).
            self.password
                .set_bounds(Rect::new(x, y, w - cw * 2 - gap * 2, field_h), &mut inv);
            let ch = self.s(22.0);
            self.read_only.set_bounds(
                Rect::new(x + w - cw * 2 - gap, y + (field_h - ch) / 2, cw, ch),
                &mut inv,
            );
            self.save_pw.set_bounds(
                Rect::new(x + w - cw, y + (field_h - ch) / 2, cw, ch),
                &mut inv,
            );
            y += field_h + gap;
        }
        // 기본 스키마(선택 칸 · 왼쪽) + 서버 유형 콤보(오른쪽) 한 줄 — 저장 버튼 바로 위(사용자 10-01).
        //   스키마 칸이 없는 네트워크 방언(SQL Server · MySQL)은 그 자리에 **Database**(선택 칸) · 파일 방언은 서버 유형이 줄 전체.
        {
            y += label_h;
            let half = (w - gap) / 2;
            let left = Rect::new(x, y, w - half - gap, field_h);
            let right = Rect::new(x + w - half, y, half, field_h);
            if self.schema_applies() {
                self.schema.set_bounds(left, &mut inv);
                self.env.set_bounds(right, &mut inv);
            } else if self.db_in_last_row() {
                self.schema.set_bounds(off, &mut inv);
                self.database.set_bounds(left, &mut inv);
                self.env.set_bounds(right, &mut inv);
            } else {
                self.schema.set_bounds(off, &mut inv);
                self.env.set_bounds(Rect::new(x, y, w, field_h), &mut inv);
            }
            y += field_h + gap;
        }
        // ★ 프로필 변수 버튼 줄(라벨 없음 · T-153 후속 10-27 · D-365: 창 기본 높이 580 → 614) — 네트워크 방언은 오른쪽 반을
        //   [SSH 터널…] 펼침 버튼이 차지(161차 · 사용자 10-28 "자주 안 쓰니 확장 버튼으로") · 파일 방언은 전폭.
        if self.ssh_applies() {
            let half = (w - gap) / 2;
            self.vars_btn
                .set_bounds(Rect::new(x, y, w - half - gap, field_h), &mut inv);
            self.ssh_btn
                .set_bounds(Rect::new(x + w - half, y, half, field_h), &mut inv);
        } else {
            self.vars_btn
                .set_bounds(Rect::new(x, y, w, field_h), &mut inv);
            self.ssh_btn.set_bounds(off, &mut inv);
        }
        y += field_h + gap;
        // ★ SSH 터널 펼침 줄(T-3 2차 · 160차 · D-389: 창 기본 높이 614 → 648 = 펼친 상태 기준): 대상 `user@host[:port]`(왼쪽) +
        //   키 경로(오른쪽) · 기본 스키마 줄과 같은 반반 나눔 · 접힘이면 자리 없음(상태줄이 그만큼 넓어진다).
        if self.ssh_shown() {
            y += label_h;
            let half = (w - gap) / 2;
            self.ssh
                .set_bounds(Rect::new(x, y, w - half - gap, field_h), &mut inv);
            self.ssh_key
                .set_bounds(Rect::new(x + w - half, y, half, field_h), &mut inv);
            y += field_h + gap;
        } else {
            self.ssh.set_bounds(off, &mut inv);
            self.ssh_key.set_bounds(off, &mut inv);
        }
        // 버튼 3개 한 줄 — 동일 너비 · 동일 간격(나머지 px는 양끝에 나눠 중앙 정렬 · 사용자 09-14).
        let bw = (w - gap * 2) / 3;
        let bh = self.s(28.0);
        let x0 = x + (w - (bw * 3 + gap * 2)) / 2;
        self.test_btn.set_bounds(Rect::new(x0, y, bw, bh), &mut inv);
        self.connect_btn
            .set_bounds(Rect::new(x0 + bw + gap, y, bw, bh), &mut inv);
        self.save_btn
            .set_bounds(Rect::new(x0 + (bw + gap) * 2, y, bw, bh), &mut inv);
        y += bh + self.s(6.0);
        // 파일 줄: 글자(이름) 왼쪽 · 복사 버튼(정사각 · 아이콘 16) 오른쪽 끝.
        let fh = self.s(22.0);
        self.file_rect = Rect::new(x, y, w, fh);
        self.copy.rect = Rect::new(x + w - fh, y, fh, fh);
    }

    /// 이 폼의 프로필 설정 파일 이름(`<해시>.conf`) — 이름 칸이 비었거나 규칙에 안 맞으면 `None`.
    pub(crate) fn profile_file_name(&self) -> Option<String> {
        let name = self.profile_name();
        nsql_vault::is_profile_name(&name).then(|| nsql_vault::Vault::file_name(&name))
    }

    /// 상태줄 자리(파일 줄 아래).
    /// 상태 메시지 영역 — 파일 줄 아래부터 패널 바닥까지(워드랩 · 넘치면 스크롤).
    fn status_rect(&self) -> Rect {
        let b = self.file_rect;
        let pad = self.s(10.0);
        let y = b.bottom() + self.s(6.0);
        Rect::new(
            self.bounds.x + pad,
            y,
            self.bounds.w - pad * 2,
            (self.bounds.bottom() - pad - y).max(self.s(24.0)),
        )
    }

    /// 상태 메시지 스크롤 — 휠/썸 드래그. 소비했으면 true.
    fn status_scroll_event(&mut self, ev: &InputEvent) -> bool {
        let sr = self.status_rect();
        let ch = self.status_content_h.get();
        if ch <= sr.h {
            return false;
        }
        let (_, ny, consumed) =
            self.status_bars
                .on_event(ev, sr, sr.w, ch, 0, self.status_scroll, self.scale);
        let moved = ny != self.status_scroll;
        self.status_scroll = ny.clamp(0, (ch - sr.h).max(0));
        moved || consumed
    }

    /// 상태 메시지 스크롤바 틱 — 다시 그려야 하면 true.
    pub(crate) fn tick_status(&mut self, now_ms: u64) -> bool {
        self.status_bars.tick(now_ms)
    }

    pub(crate) fn status_bars_visible(&self) -> bool {
        self.status_bars.is_visible()
    }

    // ── 포커스

    pub(crate) fn set_focused(&mut self, on: bool) {
        self.focused = on;
        if on && self.field_focus.is_none() && self.ctl_focus.is_none() {
            self.set_stop(Some(Stop::Field(Field::Name)));
        }
        if !on && self.ctl_focus.is_some() {
            // 패널이 포커스를 잃으면 버튼·콤보·체크박스 링도 전부 꺼진다(포커스 규칙 — CLAUDE.md §3) — 돌아오면 마지막 입력 칸으로.
            let f = self
                .last_field
                .filter(|f| self.visible_fields().contains(f));
            self.set_stop(f.map(Stop::Field));
        }
        self.sync_focus();
    }

    /// ★ 포커스 규칙(사용자 09-14 · CLAUDE.md §3): 한 창엔 포커스 링이 **정확히 하나 이하**.
    /// nexa-ctl 버튼·콤보·체크박스는 MouseDown에서 스스로 `focused = true`가 되고 스스로 끄지 않는다 —
    /// 그래서 누를 때마다 여기서 한 번 정리한다: `hit`(방금 눌린 컨트롤)만 켜고 나머지는 끈다. 텍스트박스가 눌렸으면 전부 끈다.
    fn own_focus(&mut self, hit: Option<usize>) {
        fn set<C: Control>(c: &mut C, on: bool) {
            if c.is_focused() != on {
                c.set_focused(on);
            }
        }
        set(&mut self.dialect, hit == Some(0));
        set(&mut self.save_pw, hit == Some(1));
        set(&mut self.test_btn, hit == Some(2));
        set(&mut self.connect_btn, hit == Some(3));
        set(&mut self.save_btn, hit == Some(4));
        set(&mut self.env, hit == Some(5));
        set(&mut self.quick_btn, hit == Some(6));
        set(&mut self.vars_btn, hit == Some(7));
        set(&mut self.ssh_btn, hit == Some(8));
        set(&mut self.read_only, hit == Some(9));
        set(&mut self.no_pw, hit == Some(10));
        set(&mut self.role, hit == Some(11));
    }

    /// 눌린 지점이 어느 비텍스트 컨트롤인가(`own_focus`의 index).
    fn ctl_hit(&self, p: Point) -> Option<usize> {
        [
            self.dialect.bounds(),
            self.save_pw.bounds(),
            self.test_btn.bounds(),
            self.connect_btn.bounds(),
            self.save_btn.bounds(),
            self.env.bounds(),
            self.quick_btn.bounds(),
            self.vars_btn.bounds(),
            self.ssh_btn.bounds(),
            self.read_only.bounds(),
            self.no_pw.bounds(),
            self.role.bounds(),
        ]
        .iter()
        .position(|b| b.w > 0 && b.contains(p))
    }

    fn textbox(&mut self, f: Field) -> &mut TextBox {
        match f {
            Field::Host => &mut self.host,
            Field::Port => &mut self.port,
            Field::Ssh => &mut self.ssh,
            Field::SshKey => &mut self.ssh_key,
            Field::Database => &mut self.database,
            Field::Schema => &mut self.schema,
            Field::User => &mut self.user,
            Field::Password => &mut self.password,
            Field::Name => &mut self.name,
            Field::Quick => &mut self.quick,
        }
    }

    fn sync_focus(&mut self) {
        let cur = if self.focused { self.field_focus } else { None };
        for f in FIELDS {
            let on = cur == Some(f);
            self.textbox(f).set_focused(on);
        }
    }

    /// 버튼 hover 페이드 틱 — 밝기가 변했으면 true.
    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        let a = self.test_btn.tick(now_ms);
        let b = self.connect_btn.tick(now_ms);
        let c = self.save_btn.tick(now_ms)
            | self.quick_btn.tick(now_ms)
            | self.vars_btn.tick(now_ms)
            | self.ssh_btn.tick(now_ms);
        let d = self.dialect.tick_hover(now_ms)
            | self.env.tick_hover(now_ms)
            | self.role.tick_hover(now_ms);
        // 입력란 hover 페이드(회색 · Slow).
        let mut e = false;
        for f in FIELDS {
            e |= self.textbox(f).tick(now_ms);
        }
        let f = self.tick_status(now_ms);
        // 복사 버튼 애니메이션(눌림 → 체크 → 복귀).
        let g = self.copy.next_tick(std::time::Instant::now()).is_some();
        a || b || c || d || e || f || g
    }

    /// 설정 `ui.copy_feedback_ms`.
    pub(crate) fn set_copy_feedback_ms(&mut self, ms: i64) {
        self.copy.set_feedback_ms(ms);
    }

    pub(crate) fn animating(&self) -> bool {
        self.test_btn.is_animating()
            || self.connect_btn.is_animating()
            || self.save_btn.is_animating()
            || self.quick_btn.is_animating()
            || self.vars_btn.is_animating()
            || self.ssh_btn.is_animating()
            || self.dialect.hover_animating()
            || self.env.hover_animating()
            || self.role.hover_animating()
            || self.copy.next_tick(std::time::Instant::now()).is_some()
            || FIELDS.iter().any(|&f| self.textbox_ref(f).is_animating())
            || self.status_bars_visible()
    }

    /// 호스트의 IME·클립보드 라우팅 지점.
    pub(crate) fn focused_textbox(&mut self) -> Option<&mut TextBox> {
        if !self.focused {
            return None;
        }
        let f = self.field_focus?;
        Some(self.textbox(f))
    }

    pub(crate) fn focus_host(&mut self) {
        self.focused = true;
        let f = self.home_field();
        self.set_stop(Some(Stop::Field(f)));
    }

    /// 방언의 첫 접속 칸(파일 방언 = Database · 그 밖 = Host).
    fn home_field(&self) -> Field {
        if self.file_based() {
            Field::Database
        } else {
            Field::Host
        }
    }

    /// ★ 포커스를 바꾸는 **하나뿐인 길**(T-239 3단계 2) — 입력 칸이면 컨트롤 링 전부 끔 · 컨트롤이면 입력 칸 포커스 없음 · `None` = 둘 다 없음.
    /// 불변식: `field_focus` 가 `Some` 이면 포커스된 컨트롤 0 · 포커스된 컨트롤은 1 이하.
    fn set_stop(&mut self, stop: Option<Stop>) {
        match stop {
            Some(Stop::Field(f)) => {
                self.field_focus = Some(f);
                self.last_field = Some(f);
                self.ctl_focus = None;
            }
            Some(Stop::Ctl(i)) => {
                self.field_focus = None;
                self.ctl_focus = Some(i);
            }
            None => {
                self.field_focus = None;
                self.ctl_focus = None;
            }
        }
        let ring = if self.focused { self.ctl_focus } else { None };
        self.own_focus(ring);
        self.sync_focus();
        debug_assert!(self.focus_invariant());
    }

    /// 지금 정지.
    fn stop(&self) -> Option<Stop> {
        self.field_focus
            .map(Stop::Field)
            .or(self.ctl_focus.map(Stop::Ctl))
    }

    /// 켜진 컨트롤 링 수(12개 가운데).
    fn ctl_rings(&self) -> usize {
        [
            self.dialect.is_focused(),
            self.save_pw.is_focused(),
            self.test_btn.is_focused(),
            self.connect_btn.is_focused(),
            self.save_btn.is_focused(),
            self.env.is_focused(),
            self.quick_btn.is_focused(),
            self.vars_btn.is_focused(),
            self.ssh_btn.is_focused(),
            self.read_only.is_focused(),
            self.no_pw.is_focused(),
            self.role.is_focused(),
        ]
        .iter()
        .filter(|f| **f)
        .count()
    }

    fn focus_invariant(&self) -> bool {
        let rings = self.ctl_rings();
        rings <= 1
            && !(self.field_focus.is_some() && (rings > 0 || self.ctl_focus.is_some()))
            && (self.ctl_focus.is_some() || rings == 0)
    }

    /// 컨트롤 `i` 가 지금 Tab 으로 갈 수 있는가(자리를 받았고 활성 — 숨긴 SSH 버튼 · 역할 콤보 · 테스트 중 잠긴 Test/Connect 는 빠진다) + 자리.
    fn ctl_spot(&self, i: usize) -> Option<Rect> {
        use crate::winhost::TabStop;
        let (live, r) = match i {
            0 => (self.dialect.tab_live(), self.dialect.bounds()),
            1 => (self.save_pw.tab_live(), self.save_pw.bounds()),
            2 => (self.test_btn.tab_live(), self.test_btn.bounds()),
            3 => (self.connect_btn.tab_live(), self.connect_btn.bounds()),
            4 => (self.save_btn.tab_live(), self.save_btn.bounds()),
            5 => (self.env.tab_live(), self.env.bounds()),
            6 => (self.quick_btn.tab_live(), self.quick_btn.bounds()),
            7 => (self.vars_btn.tab_live(), self.vars_btn.bounds()),
            8 => (self.ssh_btn.tab_live(), self.ssh_btn.bounds()),
            9 => (self.read_only.tab_live(), self.read_only.bounds()),
            10 => (self.no_pw.tab_live(), self.no_pw.bounds()),
            11 => (self.role.tab_live(), self.role.bounds()),
            _ => return None,
        };
        live.then_some(r)
    }

    /// 폼의 Tab 정지(화면 자리 순 · T-239 R2): 입력 칸은 종전 순서(`visible_fields`) 그대로 두고, 그 사이에 컨트롤을 자리((y, x))대로 끼운다.
    fn stops(&self) -> Vec<Stop> {
        let mut ctls: Vec<(i32, i32, usize)> = (0..CTL_NAMES.len())
            .filter_map(|i| self.ctl_spot(i).map(|r| (r.y, r.x, i)))
            .collect();
        ctls.sort();
        let mut out = Vec::new();
        let mut k = 0;
        for f in self.visible_fields() {
            let b = self.textbox_ref(f).bounds();
            while k < ctls.len() && (ctls[k].0, ctls[k].1) < (b.y, b.x) {
                out.push(Stop::Ctl(ctls[k].2));
                k += 1;
            }
            out.push(Stop::Field(f));
        }
        out.extend(ctls[k..].iter().map(|c| Stop::Ctl(c.2)));
        out
    }

    /// 컨트롤 `i` 에 사건 하나.
    fn ctl_event(&mut self, i: usize, ev: &InputEvent, inv: &mut Invalidations) {
        match i {
            0 => self.dialect.on_event(ev, inv),
            1 => self.save_pw.on_event(ev, inv),
            2 => self.test_btn.on_event(ev, inv),
            3 => self.connect_btn.on_event(ev, inv),
            4 => self.save_btn.on_event(ev, inv),
            5 => self.env.on_event(ev, inv),
            6 => self.quick_btn.on_event(ev, inv),
            7 => self.vars_btn.on_event(ev, inv),
            8 => self.ssh_btn.on_event(ev, inv),
            9 => self.read_only.on_event(ev, inv),
            10 => self.no_pw.on_event(ev, inv),
            11 => self.role.on_event(ev, inv),
            _ => {}
        }
    }

    /// 컨트롤이 사건을 받은 뒤의 뒤처리 — **마우스 · 키 공용**(T-239 R6): 콤보 변경 · 버튼 클릭을 폼 동작으로.
    fn after_controls(&mut self, inv: &mut Invalidations) -> Option<PanelAction> {
        if let Some(a) = self.after_combo() {
            return Some(a);
        }
        if self.test_btn.take_clicked() {
            return self.act_test();
        }
        if self.connect_btn.take_clicked() {
            return self.act_connect();
        }
        if self.save_btn.take_clicked() {
            return self.act_save();
        }
        if self.quick_btn.take_clicked() {
            return self.act_quick();
        }
        if self.vars_btn.take_clicked() {
            return Some(PanelAction::EditVars);
        }
        if self.ssh_btn.take_clicked() {
            let open = !self.ssh_open;
            self.set_ssh_open(open);
            inv.push(self.bounds);
        }
        None
    }

    /// 열린 콤보(모달)가 사건을 받은 뒤 — 마우스로 열었던 콤보가 닫혔으면 누르기 전 입력 칸으로 돌아간다.
    fn after_modal_combo(&mut self) -> Option<PanelAction> {
        if !self.popup_open() {
            if let Some(prev) = self.mouse_prev.take() {
                let f = prev.filter(|f| self.visible_fields().contains(f));
                self.set_stop(f.map(Stop::Field));
            }
        }
        self.after_combo()
    }

    /// 자체 시험: 정지 이름의 클릭 자리(가운데) — 입력 칸은 `Field` 이름 소문자 · 컨트롤은 [`CTL_NAMES`].
    pub(crate) fn test_stop_point(&self, name: &str) -> Option<(i32, i32)> {
        let r = match CTL_NAMES.iter().position(|n| *n == name) {
            Some(i) => self.ctl_spot(i)?,
            None => {
                let f = self
                    .visible_fields()
                    .into_iter()
                    .find(|f| format!("{f:?}").to_lowercase() == name)?;
                self.textbox_ref(f).bounds()
            }
        };
        (r.w > 0 && r.h > 0).then_some((r.x + r.w / 2, r.y + r.h / 2))
    }

    /// Tab 순서 = 폼 순서(10-01): Database가 마지막 줄로 간 방언은 Tab 순서도 비밀번호 뒤.
    fn visible_fields(&self) -> Vec<Field> {
        let mut v: Vec<Field> = FIELDS
            .iter()
            .copied()
            .filter(|f| !(self.file_based() && matches!(f, Field::Host | Field::Port)))
            .filter(|f| !(matches!(f, Field::Schema) && !self.schema_applies()))
            .filter(|f| !(matches!(f, Field::Ssh | Field::SshKey) && !self.ssh_shown()))
            .collect();
        if self.db_in_last_row() {
            // Database는 마지막 줄이지만 펼친 SSH 두 칸보다는 앞(폼 순서).
            v.retain(|f| *f != Field::Database);
            let at = v.iter().position(|f| *f == Field::Ssh).unwrap_or(v.len());
            v.insert(at, Field::Database);
        }
        v
    }

    /// 자체 시험(T-239): 포커스 한 줄 — `focus=<칸|none> focused=<켜진 입력 칸 수>`.
    pub(crate) fn focus_dump(&self) -> String {
        let n = FIELDS
            .iter()
            .filter(|f| self.textbox_ref(**f).is_focused())
            .count()
            + self.ctl_rings();
        let name = match self.stop() {
            Some(Stop::Field(f)) => format!("{f:?}").to_lowercase(),
            Some(Stop::Ctl(i)) => CTL_NAMES.get(i).copied().unwrap_or("?").to_string(),
            None => "none".to_string(),
        };
        format!("focus={name} focused={n}\n")
    }

    /// 자체 시험: 폼 상태 한 줄(체크 셋 · 열린 콤보 · SSH 펼침 · 방언).
    pub(crate) fn state_dump(&self) -> String {
        let open = if self.dialect.is_open() {
            "dialect"
        } else if self.env.is_open() {
            "env"
        } else if self.role.is_open() {
            "role"
        } else {
            "none"
        };
        format!(
            "open={open} savepw={} readonly={} nopw={} ssh={} dialect={} env={}",
            self.save_pw.is_checked(),
            self.read_only.is_checked(),
            self.no_pw.is_checked(),
            self.ssh_open,
            self.dialect.value(),
            self.env.value(),
        )
    }

    /// 창의 Tab 고리에서 부른다(T-239 3단계): 폼 안에서 다음(앞) 칸으로 — 끝 칸에서 더 가면 `Left`(창이 바깥 정지로 옮긴다 · 포커스는 그대로).
    pub(crate) fn tab(&mut self, back: bool) -> TabOut {
        let stops = self.stops();
        let cur = self.stop().and_then(|c| stops.iter().position(|x| *x == c));
        let at_edge = match cur {
            Some(i) if back => i == 0,
            Some(i) => i + 1 == stops.len(),
            None => stops.is_empty(),
        };
        if at_edge {
            return TabOut::Left;
        }
        if let Some(j) = nexa_ctl::focus::tab_next(cur, stops.len(), back) {
            self.set_stop(Some(stops[j]));
        }
        TabOut::Stayed
    }

    /// 창의 Tab 고리가 폼으로 들어올 때 — 첫 정지(Shift+Tab 이면 끝 정지).
    pub(crate) fn focus_edge(&mut self, last: bool) {
        let stops = self.stops();
        let s = if last { stops.last() } else { stops.first() };
        if let Some(s) = s {
            self.set_stop(Some(*s));
        }
    }

    /// 폼 안에서 한 칸(창의 고리를 거치지 않는 길 = 모달 상태의 종전 경로) — 같은 정지 표를 돌고 끝에서는 폼 안에서 되돈다.
    fn focus_next(&mut self, back: bool) {
        if self.tab(back) == TabOut::Left {
            self.focus_edge(back);
        }
    }

    pub(crate) fn popup_open(&self) -> bool {
        self.dialect.is_open() || self.env.is_open() || self.role.is_open()
    }

    /// Port 입력란 폭 지정(설정 주입).
    pub(crate) fn set_port_w(&mut self, w: f32) {
        self.port_w = w.max(24.0);
    }

    /// 이 프로필이 테스트 중이면 Test/Connect 버튼을 잠근다(끝나면 해제 · 사용자 09-14).
    pub(crate) fn set_testing_lock(&mut self, locked: bool) {
        self.test_btn.set_enabled(!locked);
        self.connect_btn.set_enabled(!locked);
    }

    /// 지금 입력된 비밀번호(저장 여부와 무관 · 세션 보관용).
    pub(crate) fn password_text(&self) -> String {
        self.password.text()
    }

    /// 종류 콤보 영역(우클릭 메뉴 판정).
    pub(crate) fn dialect_bounds(&self) -> Rect {
        self.dialect.bounds()
    }

    /// 종류 콤보의 선택 항목 라벨.
    pub(crate) fn dialect_selected_label(&self) -> String {
        let c = self.dialect.core();
        c.items()
            .get(c.selected_index())
            .map(|it| it.label.clone())
            .unwrap_or_default()
    }

    /// 종류 콤보의 전체 항목 라벨(줄마다 하나).
    pub(crate) fn dialect_labels(&self) -> String {
        self.dialect
            .core()
            .items()
            .iter()
            .map(|it| it.label.as_str())
            .collect::<Vec<_>>()
            .join(
                "
",
            )
    }

    /// 어느 입력란의 우클릭 편집 메뉴가 열려 있는가(모달).
    pub(crate) fn edit_menu_open(&self) -> bool {
        self.field_focus
            .is_some_and(|f| self.textbox_ref(f).popup_open())
    }

    fn textbox_ref(&self, f: Field) -> &TextBox {
        match f {
            Field::Host => &self.host,
            Field::Port => &self.port,
            Field::Ssh => &self.ssh,
            Field::SshKey => &self.ssh_key,
            Field::Database => &self.database,
            Field::Schema => &self.schema,
            Field::User => &self.user,
            Field::Password => &self.password,
            Field::Name => &self.name,
            Field::Quick => &self.quick,
        }
    }

    /// 입력란 팝업(우클릭 편집 메뉴)만 — 창이 **맨 마지막**에 부른다(다른 컨트롤이 메뉴 위에 그려지던 버그 · 사용자 09-14).
    pub(crate) fn paint_popups(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        for tb in [
            &self.host,
            &self.port,
            &self.ssh,
            &self.ssh_key,
            &self.database,
            &self.schema,
            &self.user,
            &self.password,
            &self.name,
            &self.quick,
        ] {
            tb.paint_popup(dc, th);
        }
    }

    // ── 이벤트

    /// 패널 안의 이벤트. 반환 = 호스트가 할 일.
    pub(crate) fn route(
        &mut self,
        ev: &InputEvent,
        inv: &mut Invalidations,
    ) -> Option<PanelAction> {
        // 열린 콤보가 있으면 그것이 먼저(모달).
        //   Space 는 글자 사건으로 온다 → 키로 맞춰 준다(열린 목록의 Space = 고르기 · T-239 R3).
        let spaced;
        let ev = if self.popup_open() && matches!(ev, InputEvent::Char { c: ' ', .. }) {
            spaced = InputEvent::Key {
                key: Key::Space,
                shift: false,
                primary: false,
            };
            &spaced
        } else {
            ev
        };
        if self.dialect.is_open() {
            self.dialect.on_event(ev, inv);
            return self.after_modal_combo();
        }
        if self.env.is_open() {
            self.env.on_event(ev, inv);
            return self.after_modal_combo();
        }
        if self.role.is_open() {
            self.role.on_event(ev, inv);
            return self.after_modal_combo();
        }
        // 상태 메시지 스크롤(휠 · 썸 드래그) — 넘칠 때만 소비.
        if matches!(
            ev,
            InputEvent::Wheel { .. }
                | InputEvent::MouseDown { .. }
                | InputEvent::MouseUp { .. }
                | InputEvent::MouseMove { .. }
        ) && self.status_scroll_event(ev)
        {
            inv.push(self.bounds);
            return None;
        }
        // 열린 편집 메뉴(입력란 우클릭)도 모달 — 그 입력란만 받는다 · 고른 행동은 호스트에.
        if let Some(f) = self
            .field_focus
            .filter(|&f| self.textbox_ref(f).popup_open())
        {
            let tb = self.textbox(f);
            tb.on_event(ev, inv);
            if let Some(act) = tb.take_edit_ctx() {
                return Some(PanelAction::Edit(act));
            }
            return None;
        }
        if let InputEvent::MouseDown { x, y, .. } = *ev {
            let p = Point { x, y };
            // ★ T-131 잔여(10-30): 바뀐 칸의 라벨(` •`) 클릭 = 그 칸만 저장본으로 되돌리기(입력란 밖 · 라벨 띠 안).
            if let Some(f) = self.label_hit(p) {
                if self.revert_field(f) {
                    inv.push(self.bounds);
                    return None;
                }
            }
            let mut hit = None;
            for f in self.visible_fields() {
                if self.textbox(f).bounds().contains(p) {
                    hit = Some(f);
                }
            }
            if let Some(f) = hit {
                self.focused = true;
                self.set_stop(Some(Stop::Field(f)));
            }
            // 컨트롤을 누른 경우의 포커스는 아래(컨트롤이 사건을 받은 뒤)에서 정한다.
        }
        // 컨트롤 위의 누름은 포커스 입력란에 보내지 않는다(입력란 밖 누름이 캐럿 · 선택을 건드리지 않게).
        let on_ctl = match *ev {
            InputEvent::MouseDown { x, y, .. } => self.ctl_hit(Point { x, y }).is_some(),
            _ => false,
        };
        // 마우스 사건은 포커스 입력란(드래그 선택 · 우클릭 메뉴)에도 — 버튼·콤보·체크박스보다 먼저.
        if matches!(
            ev,
            InputEvent::MouseDown { .. }
                | InputEvent::MouseUp { .. }
                | InputEvent::MouseMove { .. }
                | InputEvent::RightDown { .. }
        ) && !on_ctl
        {
            if let Some(f) = self.field_focus {
                let tb = self.textbox(f);
                tb.on_event(ev, inv);
                if let Some(act) = tb.take_edit_ctx() {
                    return Some(PanelAction::Edit(act));
                }
            }
        }
        if matches!(ev, InputEvent::RightDown { .. }) {
            return None;
        }
        // 파일 줄의 복사 버튼 — hover 표시 · 클릭 = 파일 이름 복사(진입점은 접속 창의 `copy_profile_file` 하나).
        match *ev {
            InputEvent::MouseMove { x, y, .. } => {
                let over = self.profile_file_name().is_some() && self.copy.hit(Point { x, y });
                if self.copy.set_hover(over) {
                    inv.push(self.copy.rect);
                }
            }
            InputEvent::MouseDown { x, y, .. }
                if self.profile_file_name().is_some() && self.copy.hit(Point { x, y }) =>
            {
                // 누름만 기억 — 동작은 같은 자리에서 놓을 때(사용자 10-09 · 버튼 규칙).
                self.copy_armed = true;
                return None;
            }
            InputEvent::MouseUp { x, y }
                if std::mem::take(&mut self.copy_armed)
                    && self.profile_file_name().is_some()
                    && self.copy.hit(Point { x, y }) =>
            {
                // 눌림 → 체크 → 복귀(부품 시계 시작 · 실제 복사는 호스트의 `copy_profile_file` 한 길).
                self.copy.press(std::time::Instant::now());
                inv.push(self.copy.rect);
                return Some(PanelAction::CopyFile(ProfileFile::Name));
            }
            _ => {}
        }
        // 마우스 사건은 버튼·콤보·체크박스 전부에.
        if matches!(
            ev,
            InputEvent::MouseDown { .. }
                | InputEvent::MouseUp { .. }
                | InputEvent::MouseMove { .. }
        ) {
            self.dialect.on_event(ev, inv);
            self.env.on_event(ev, inv);
            self.role.on_event(ev, inv);
            self.save_pw.on_event(ev, inv);
            self.read_only.on_event(ev, inv);
            self.no_pw.on_event(ev, inv);
            self.test_btn.on_event(ev, inv);
            self.connect_btn.on_event(ev, inv);
            self.save_btn.on_event(ev, inv);
            self.quick_btn.on_event(ev, inv);
            self.vars_btn.on_event(ev, inv);
            if self.ssh_btn.bounds().w > 0 {
                self.ssh_btn.on_event(ev, inv);
            }
            // ★ 마우스 뒤 정리(T-239 R7): 컨트롤을 눌렀으면 그 컨트롤에 포커스를 남기지 않고 마지막 입력 칸으로 돌아간다 —
            //   눌러서 **열린 콤보**만 열린 동안 포커스를 갖고(링 하나) 닫히면 돌아간다(`after_modal_combo`).
            if let InputEvent::MouseDown { x, y, .. } = *ev {
                if let Some(i) = self.ctl_hit(Point { x, y }) {
                    let back = self
                        .last_field
                        .filter(|f| self.visible_fields().contains(f));
                    if self.popup_open() {
                        self.mouse_prev = Some(back);
                        self.set_stop(Some(Stop::Ctl(i)));
                    } else {
                        self.set_stop(back.map(Stop::Field));
                    }
                }
            }
            return self.after_controls(inv);
        }
        // 입력 칸 아닌 정지에 포커스(T-239 R3): Enter/Space/화살표 = 그 컨트롤 → 공용 뒤처리 · 그 밖의 글자는 버린다(Tab 은 아래로).
        if let Some(i) = self.ctl_focus.filter(|_| self.focused) {
            let tab = matches!(
                ev,
                InputEvent::Char { c: '\t', .. } | InputEvent::Key { key: Key::Tab, .. }
            );
            if !tab {
                if let Some(key) = crate::winhost::stop_key(ev) {
                    if matches!(
                        key,
                        Key::Enter | Key::Space | Key::Up | Key::Down | Key::Left | Key::Right
                    ) {
                        let ke = InputEvent::Key {
                            key,
                            shift: false,
                            primary: false,
                        };
                        self.ctl_event(i, &ke, inv);
                        inv.push(self.bounds);
                        return self.after_controls(inv);
                    }
                }
                return None;
            }
        }
        // 키 · 문자 → 포커스 텍스트박스
        match ev {
            InputEvent::Key {
                key: Key::Enter, ..
            } if self.field_focus.is_some() => {
                return if self.field_focus == Some(Field::Quick) {
                    self.act_quick()
                } else {
                    self.act_connect()
                };
            }
            InputEvent::Char { c: '\t', .. } => {
                self.focus_next(false);
                inv.push(self.bounds);
                return None;
            }
            // ★ Shift+Tab = 앞 칸(T-239 · 12-10): 호스트(접속 창)가 `Key::Tab` + shift로 보낸다 — 종전엔 Shift가 빠져 늘 앞으로만 돌았다.
            InputEvent::Key {
                key: Key::Tab,
                shift,
                ..
            } => {
                self.focus_next(*shift);
                inv.push(self.bounds);
                return None;
            }
            _ => {}
        }
        if matches!(
            ev,
            InputEvent::MouseDown { .. }
                | InputEvent::MouseUp { .. }
                | InputEvent::MouseMove { .. }
        ) {
            // 마우스는 위에서 이미 입력란에 전달했다(두 번 보내면 드래그가 꼬인다).
            return None;
        }
        if let Some(f) = self.field_focus {
            let tb = self.textbox(f);
            tb.on_event(ev, inv);
            if let Some(act) = tb.take_edit_ctx() {
                return Some(PanelAction::Edit(act));
            }
            if f == Field::Port {
                // 사용자가 포트를 직접 고치면 자동 포트 추종을 끈다.
                let cur: Option<u16> = self.port.text().trim().parse().ok();
                if cur != self.auto_port {
                    self.auto_port = None;
                }
            }
        }
        None
    }

    fn after_combo(&mut self) -> Option<PanelAction> {
        if let Some(v) = self.dialect.take_changed() {
            if let Some(d) = Dialect::from_name(&v) {
                self.apply_dialect(d);
            }
        }
        // 서버 유형은 값만 바뀐다(바뀜 표식 → Save로 영속).
        let _ = self.env.take_changed();
        let _ = self.role.take_changed();
        None
    }

    /// 필수 칸 검사(22 §10): 빠진 칸이 있으면 경고 띠 + 상태줄 `Required: …` + 첫 칸 포커스 → false(동작 안 함).
    fn check_required(&mut self, action: FormAction) -> bool {
        let missing = missing_fields(self.selected_dialect(), action, &self.snapshot());
        if missing.is_empty() {
            self.warn.clear();
            return true;
        }
        let names: Vec<String> = missing.iter().map(|f| self.field_label(*f)).collect();
        self.set_state(ConnState::Failed(tf(
            Msg::StRequiredFields,
            &[&names.join(", ")],
        )));
        self.focused = true;
        self.set_stop(Some(Stop::Field(missing[0])));
        self.warn = missing;
        false
    }

    /// 칸 라벨(방언에 따라 Database 칸 이름이 다르다).
    fn field_label(&self, f: Field) -> String {
        match f {
            Field::Quick => t(Msg::LblQuickConnect).to_string(),
            Field::Name => t(Msg::LblProfileName).to_string(),
            Field::Host => t(Msg::LblHost).to_string(),
            Field::Port => t(Msg::LblPort).to_string(),
            Field::Ssh => t(Msg::LblSsh).to_string(),
            Field::SshKey => t(Msg::LblSshKey).to_string(),
            Field::Database => match self.selected_dialect() {
                Dialect::Sqlite => t(Msg::LblFile),
                Dialect::Odbc => t(Msg::LblDsn),
                Dialect::Oracle => t(Msg::LblService),
                _ => t(Msg::LblDatabase),
            }
            .to_string(),
            Field::Schema => t(Msg::LblSchema).to_string(),
            Field::User => t(Msg::LblUser).to_string(),
            Field::Password => t(Msg::LblPassword).to_string(),
        }
    }

    fn act_test(&mut self) -> Option<PanelAction> {
        if !self.check_required(FormAction::Connect) {
            return None;
        }
        match self.build_spec() {
            Ok(spec) => {
                self.set_state(ConnState::Testing);
                Some(PanelAction::Test(spec))
            }
            Err(e) => {
                self.set_state(ConnState::Failed(e));
                None
            }
        }
    }

    /// 메뉴·툴바의 "접속/해제" — 버튼 클릭과 같은 경로.
    pub(crate) fn connect_action(&mut self) -> Option<PanelAction> {
        self.act_connect()
    }

    /// 저장(잃는 순간 지킴이 "변경 저장" · T-131).
    pub(crate) fn save_action(&mut self) -> Option<PanelAction> {
        self.act_save()
    }

    /// 변경 버리기 — 저장본(스냅숏)으로 되돌린다.
    /// ★ T-131 잔여(10-30): 점 `p`가 바뀐 칸의 라벨 위인가(그릴 때 적어 둔 사각형 · 바뀐 칸만).
    fn label_hit(&self, p: Point) -> Option<Field> {
        self.label_hits
            .borrow()
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(f, _)| *f)
    }

    /// ★ T-131 잔여(10-30): 글 칸 하나를 저장본 값으로 되돌린다(이름·호스트·포트·SSH·SSH 키·DB·스키마·사용자·비밀번호).
    ///   콤보·체크·변수는 [`Self::discard_changes`](전체 되돌리기)만 — 참 = 되돌림.
    fn revert_field(&mut self, f: Field) -> bool {
        let snap = self.snap.clone();
        let v: &str = match f {
            Field::Name => &snap.name,
            Field::Host => &snap.host,
            Field::Port => &snap.port,
            Field::Ssh => &snap.ssh,
            Field::SshKey => &snap.ssh_key,
            Field::Database => &snap.database,
            Field::Schema => &snap.schema,
            Field::User => &snap.user,
            Field::Password => &snap.password,
            Field::Quick => return false,
        };
        self.textbox(f).set_text(v);
        true
    }

    pub(crate) fn discard_changes(&mut self) {
        let snap = self.snap.clone();
        self.dialect.select_value(&snap.dialect);
        self.host.set_text(&snap.host);
        self.port.set_text(&snap.port);
        self.ssh.set_text(&snap.ssh);
        self.ssh_key.set_text(&snap.ssh_key);
        self.ssh_open |= !snap.ssh.trim().is_empty() || !snap.ssh_key.trim().is_empty();
        self.database.set_text(&snap.database);
        self.schema.set_text(&snap.schema);
        self.user.set_text(&snap.user);
        self.password.set_text(&snap.password);
        self.name.set_text(&snap.name);
        self.save_pw.set_checked(snap.save_pw);
        self.read_only.set_checked(snap.read_only);
        self.no_pw.set_checked(snap.no_pw);
        self.env.select_value(&snap.env);
        self.role.select_value(&snap.role);
        let d = self.selected_dialect();
        self.apply_dialect(d);
        self.snap = snap;
    }

    fn act_connect(&mut self) -> Option<PanelAction> {
        if self.connected {
            return Some(PanelAction::Disconnect);
        }
        if !self.check_required(FormAction::Connect) {
            return None;
        }
        match self.build_spec() {
            Ok(spec) => {
                self.set_state(ConnState::Connecting);
                Some(PanelAction::Connect(spec))
            }
            Err(e) => {
                self.set_state(ConnState::Failed(e));
                None
            }
        }
    }

    /// ★ 간략 접속(사용자 10-22): 접속 문자열을 풀어 호스트에 넘긴다(프로필 저장 + 접속은 호스트 `QuickConnect` 한 길).
    /// 스킴이 없으면 콤보의 DB 종류로. 틀린 문자열 = 상태줄.
    fn act_quick(&mut self) -> Option<PanelAction> {
        let text = self.quick.text();
        if text.trim().is_empty() {
            self.set_state(ConnState::Failed(t(Msg::ErrQuickEmpty).into()));
            self.focused = true;
            self.set_stop(Some(Stop::Field(Field::Quick)));
            return None;
        }
        match ConnectSpec::parse(&text) {
            Ok(mut spec) => {
                if spec.dialect.is_none() {
                    spec.dialect = Some(self.selected_dialect());
                }
                Some(PanelAction::QuickConnect(spec))
            }
            Err(e) => {
                self.set_state(ConnState::Failed(e));
                None
            }
        }
    }

    /// 비밀번호 칸 글자(간략 접속이 문자열의 비밀번호를 세션용으로 넣는다 · 저장과 무관).
    pub(crate) fn set_password_text(&mut self, pw: &str) {
        self.password.set_text(pw);
    }

    /// 간략 접속 칸 글자(자체 시험 `conn.quick:<문자열>`).
    pub(crate) fn set_quick_text(&mut self, s: &str) {
        self.quick.set_text(s);
    }

    /// 간략 접속 실행(기동 명령 · 버튼과 같은 길).
    pub(crate) fn quick_action(&mut self) -> Option<PanelAction> {
        self.act_quick()
    }

    fn act_save(&mut self) -> Option<PanelAction> {
        if !self.check_required(FormAction::Save) {
            return None;
        }
        let name = self.name.text().trim().to_string();
        if !nsql_vault::is_profile_name(&name) {
            self.set_state(ConnState::Failed(t(Msg::ErrProfileName).into()));
            return None;
        }
        match self.build_spec() {
            Ok(mut spec) => {
                // 비밀번호 없음(T-133)은 "저장 안 함"과 다르다 — 빈 값 명시를 그대로 저장한다(`nopassword=on`).
                if !self.save_pw.is_checked() && !self.no_pw_on() {
                    spec.password = None;
                }
                // 불러온 프로필의 이름을 바꿨으면 "이름 변경"(옛 항목 제거) — 새로 만들지 않는다.
                let rename_from = self.loaded_name.clone().filter(|old| old != &name);
                Some(PanelAction::Save {
                    name,
                    spec,
                    rename_from,
                    vars: self.vars.clone(),
                })
            }
            Err(e) => {
                self.set_state(ConnState::Failed(e));
                None
            }
        }
    }

    // ── 그리기

    pub(crate) fn paint(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        let b = self.bounds;
        dc.fill_rect(b, th.panel_bg);
        dc.fill_rect(Rect::new(b.right() - 1, b.y, 1, b.h), th.border);
        dc.select_font(FontSlot::Base, false);
        // 라벨 16 + 3 — 입력란 포커스 링(바깥 2px)이 위 라벨과 겹치던 문제(사용자 09-14).
        let label_h = self.s(19.0);
        // 바뀐 칸(T-131): 입력란 왼쪽 띠(`sync_dirty`가 켰다) + 라벨 끝 ` •` · 콤보/체크는 왼쪽에 같은 띠를 여기서 그린다.
        let dirty = &self.dirty_now;
        let is = |d: Dirty| dirty.contains(&d);
        let stripe = |dc: &mut dyn DrawCtx, r: Rect| {
            if r.w > 0 {
                let m = self.s(4.0);
                dc.fill_rect(
                    Rect::new(r.x + 1, r.y + m, self.s(2.0).max(1), (r.h - m * 2).max(1)),
                    th.accent,
                );
            }
        };
        // 필수 칸 = 라벨 뒤 `*`(Azure Data Studio식 · 22 §10) — 방언을 바꾸면 따라 바뀐다 · 빠진 칸은 경고색.
        // ★ "비밀번호 없음"(T-133)이 면제한 칸은 필수 표시도 뗀다(11-21 V1 관찰 — 체크해도 비밀번호 라벨의 필수 점이 남았다).
        let (d, no_pw) = (self.selected_dialect(), self.no_pw_on());
        let req: Vec<Field> = required_fields(d, FormAction::Connect)
            .into_iter()
            .filter(|f| !no_pw_exempt(d, no_pw, *f))
            .collect();
        let req_name = true; // 프로필 이름은 Save에 필수.
        let warn = self.warn.clone();
        self.label_hits.borrow_mut().clear();
        let label = |dc: &mut dyn DrawCtx, r: Rect, text: &str, changed: bool, field: Field| {
            if r.w == 0 {
                return;
            }
            let y = r.y - label_h + self.s(1.0);
            let missing = warn.contains(&field);
            dc.text(r.x, y, b, text, if missing { th.warn } else { th.text_dim });
            let mut x = r.x + dc.text_width(text);
            if changed {
                // ★ T-131 잔여(10-30): 라벨(글 + 표식 자리)을 클릭 대상으로 적어 둔다 — 클릭 = 이 칸만 되돌리기.
                let w = x - r.x + self.s(MARK_GAP + MARK_D) * 2;
                self.label_hits
                    .borrow_mut()
                    .push((field, Rect::new(r.x, y, w, label_h)));
            }
            // ★ 표식 = **같은 크기의 원**(필수 = 빨강 · 바뀜 = 파랑) · 글자 줄의 세로 중앙(사용자 09-19 — 종전에는 글리프
            //   `*`·`•`라 글꼴마다 크기·높이가 달랐다).
            let cy = y + dc.text_height() / 2 + self.s(1.0); // 글자 상자 중앙보다 1px 아래 = 눈에 보이는 글자 중앙
            let required = if field == Field::Name {
                req_name
            } else {
                req.contains(&field)
            };
            if required {
                x += self.s(MARK_GAP);
                mark_dot(
                    dc,
                    x,
                    cy,
                    self.s(MARK_D),
                    if missing { th.warn } else { th.danger },
                );
                x += self.s(MARK_D);
            }
            if changed {
                x += self.s(MARK_GAP);
                mark_dot(dc, x, cy, self.s(MARK_D), th.accent);
            }
        };
        label(
            dc,
            self.quick.bounds(),
            t(Msg::LblQuickConnect),
            false,
            Field::Quick,
        );
        label(
            dc,
            self.name.bounds(),
            t(Msg::LblProfileName),
            is(Dirty::Name),
            Field::Name,
        );
        // DB 종류 콤보 = 필수이나 늘 값이 있다(`*` 없이).
        {
            let r = self.dialect.bounds();
            if r.w > 0 {
                let y = r.y - label_h + self.s(1.0);
                let text = t(Msg::LblDbType);
                dc.text(r.x, y, b, text, th.text_dim);
                if is(Dirty::Dialect) {
                    let w = dc.text_width(text);
                    let cy = y + dc.text_height() / 2 + self.s(1.0);
                    mark_dot(
                        dc,
                        r.x + w + self.s(MARK_GAP),
                        cy,
                        self.s(MARK_D),
                        th.accent,
                    );
                }
            }
        }
        label(
            dc,
            self.host.bounds(),
            t(Msg::LblHost),
            is(Dirty::Host),
            Field::Host,
        );
        label(
            dc,
            self.port.bounds(),
            t(Msg::LblPort),
            is(Dirty::Port),
            Field::Port,
        );
        label(
            dc,
            self.ssh.bounds(),
            t(Msg::LblSsh),
            is(Dirty::Ssh),
            Field::Ssh,
        );
        label(
            dc,
            self.ssh_key.bounds(),
            t(Msg::LblSshKey),
            is(Dirty::SshKey),
            Field::SshKey,
        );
        let db_label = match self.selected_dialect() {
            Dialect::Sqlite => t(Msg::LblFile),
            Dialect::Odbc => t(Msg::LblDsn),
            Dialect::Oracle => t(Msg::LblService),
            _ => t(Msg::LblDatabase),
        };
        label(
            dc,
            self.database.bounds(),
            db_label,
            is(Dirty::Database),
            Field::Database,
        );
        if self.schema_applies() {
            label(
                dc,
                self.schema.bounds(),
                t(Msg::LblSchema),
                is(Dirty::Schema),
                Field::Schema,
            );
        }
        label(
            dc,
            self.user.bounds(),
            t(Msg::LblUser),
            is(Dirty::User),
            Field::User,
        );
        label(
            dc,
            self.password.bounds(),
            t(Msg::LblPassword),
            is(Dirty::Password),
            Field::Password,
        );
        for tb in [
            &self.host,
            &self.port,
            &self.ssh,
            &self.ssh_key,
            &self.database,
            &self.schema,
            &self.user,
            &self.password,
            &self.name,
            &self.quick,
        ] {
            if tb.bounds().w > 0 {
                tb.paint(dc, th);
            }
        }
        self.save_pw.paint(dc, th);
        if is(Dirty::SavePw) {
            stripe(dc, self.save_pw.bounds());
        }
        self.read_only.paint(dc, th);
        if is(Dirty::ReadOnly) {
            stripe(dc, self.read_only.bounds());
        }
        if self.no_pw.bounds().w > 0 {
            self.no_pw.paint(dc, th);
            if is(Dirty::NoPw) {
                stripe(dc, self.no_pw.bounds());
            }
        }
        if is(Dirty::Dialect) {
            stripe(dc, self.dialect.bounds());
        }
        // 서버 유형 라벨(콤보 = 늘 값이 있다 · `*` 없음) + 바뀜 원.
        {
            let r = self.env.bounds();
            if r.w > 0 {
                let y = r.y - label_h + self.s(1.0);
                let text = t(Msg::LblServerType);
                dc.text(r.x, y, b, text, th.text_dim);
                if is(Dirty::Env) {
                    let w = dc.text_width(text);
                    let cy = y + dc.text_height() / 2 + self.s(1.0);
                    mark_dot(
                        dc,
                        r.x + w + self.s(MARK_GAP),
                        cy,
                        self.s(MARK_D),
                        th.accent,
                    );
                }
            }
        }
        if is(Dirty::Env) {
            stripe(dc, self.env.bounds());
        }
        // 역할 라벨(Oracle만 · 콤보 = 늘 값이 있다) + 바뀜 원 · 띠.
        {
            let r = self.role.bounds();
            if r.w > 0 {
                let y = r.y - label_h + self.s(1.0);
                let text = t(Msg::LblRole);
                dc.text(r.x, y, b, text, th.text_dim);
                if is(Dirty::Role) {
                    let w = dc.text_width(text);
                    let cy = y + dc.text_height() / 2 + self.s(1.0);
                    mark_dot(
                        dc,
                        r.x + w + self.s(MARK_GAP),
                        cy,
                        self.s(MARK_D),
                        th.accent,
                    );
                    stripe(dc, r);
                }
            }
        }
        self.quick_btn.paint(dc, th);
        // 프로필 변수 버튼 — 바뀜(목록이 저장본과 다름)은 콤보·체크와 같은 왼쪽 띠.
        self.vars_btn.paint(dc, th);
        if is(Dirty::Vars) {
            stripe(dc, self.vars_btn.bounds());
        }
        // SSH 펼침 버튼 — 접힌 채로 SSH 값이 저장본과 다르면(불러오기 뒤 접음) 띠로 알린다.
        if self.ssh_btn.bounds().w > 0 {
            self.ssh_btn.paint(dc, th);
            if !self.ssh_open && (is(Dirty::Ssh) || is(Dirty::SshKey)) {
                stripe(dc, self.ssh_btn.bounds());
            }
        }
        self.test_btn.paint(dc, th);
        self.connect_btn.paint(dc, th);
        // Save = 바뀐 칸이 있으면 강조 + `Save •`(`sync_dirty` · 툴바 Commit 배지와 같은 문법).
        let n = dirty.len();
        self.save_btn.paint(dc, th);
        if n > 0 {
            // 가운데 정렬된 라벨의 오른쪽 끝 + 간격 · 버튼의 세로 중앙 · 색 = 강조 버튼의 글자색(흰색).
            let sb = self.save_btn.bounds();
            let tw = dc.text_width(t(Msg::BtnSave));
            let x = sb.x + (sb.w + tw) / 2 + self.s(MARK_GAP);
            mark_dot(
                dc,
                x,
                sb.y + sb.h / 2,
                self.s(MARK_D),
                nexa_ctl::Color(0x00FF_FFFF),
            );
        }
        // 파일 줄: `<해시>.conf`(흐린 글 · 이름이 없으면 —) + 복사 버튼(우클릭 메뉴의 복사 아이콘 · hover = 옅은 바탕).
        {
            let fr = self.file_rect;
            let file = self.profile_file_name();
            let label = file.clone().unwrap_or_else(|| "-".to_string());
            let ty = fr.y + (fr.h - dc.text_height()) / 2;
            let clip = Rect::new(
                fr.x,
                fr.y,
                (self.copy.rect.x - fr.x - self.s(6.0)).max(0),
                fr.h,
            );
            dc.text(fr.x, ty, clip, &label, th.text_dim);
            if file.is_some() {
                self.copy
                    .paint(dc, th, 1.0, self.scale, std::time::Instant::now());
            }
        }
        // 상태줄: ● + 문구(패널 폭 안에서 잘림)
        let sr = self.status_rect();
        let (color, text) = match &self.state {
            // 바뀐 채 아무 결과도 없으면 "저장 필요"를 상태로(결과가 오면 결과가 우선 · 상태는 한 번에 하나).
            ConnState::Idle if n > 0 => (th.accent, tf(Msg::StUnsaved, &[&n.to_string()])),
            ConnState::Idle => (th.text_dim, t(Msg::StIdle).to_string()),
            ConnState::Connecting => (th.warn, t(Msg::StConnectingShort).to_string()),
            ConnState::Testing => (th.warn, t(Msg::StTesting).to_string()),
            ConnState::Connected(d) => (th.ok, tf(Msg::StConnectedShort, &[d])),
            ConnState::TestOk(d) => (th.ok, d.clone()),
            ConnState::Failed(e) => (th.danger, e.clone()),
        };
        // 워드랩 + 세로 스크롤(오버레이 막대 · 사용자 09-14).
        let dot = self.s(MARK_D);
        let tx = sr.x + dot + self.s(6.0);
        let line_h = dc.text_height() + self.s(2.0);
        let lines = wrap_words(dc, &text, (sr.right() - tx).max(1));
        let content_h = line_h * lines.len() as i32;
        self.status_content_h.set(content_h);
        let scroll = self.status_scroll.clamp(0, (content_h - sr.h).max(0));
        // 첫 줄 글자의 세로 중앙에(스크롤되면 같이 올라간다 · 영역 밖은 그리지 않는다).
        let dot_y = sr.y - scroll + (dc.text_height() - dot) / 2 + self.s(1.0);
        if dot_y >= sr.y && dot_y + dot <= sr.bottom() {
            dc.fill_ellipse(Rect::new(sr.x, dot_y, dot, dot), color);
        }
        let mut y = sr.y - scroll;
        for line in &lines {
            if y + line_h >= sr.y && y < sr.bottom() {
                dc.text(tx, y, sr, line, th.text);
            }
            y += line_h;
        }
        self.status_bars
            .paint(dc, th, sr, sr.w, content_h.max(sr.h), 0, scroll, self.scale);
        // 콤보는 팝업을 스스로 그린다 — 열린 것이 최상위가 되게 마지막에.
        //   (콤보가 셋이 되어 일반화 — 닫힌 것 먼저 · 열린 것 마지막 · 숨긴 역할 콤보는 건너뛴다).
        let mut combos = [&self.dialect, &self.env, &self.role];
        combos.sort_by_key(|c| c.is_open());
        for c in combos {
            if c.bounds().w > 0 {
                c.paint(dc, th);
            }
        }
        // 입력란 팝업은 여기서 그리지 않는다 — 창이 맨 마지막에 `paint_popups`로(최상위).
    }
}

/// 폼 표식(필수 · 바뀜 · 상태)의 **원 지름**과 앞 간격(논리 px) — 전부 같은 크기(사용자 09-19).
const MARK_D: f32 = 6.0;
const MARK_GAP: f32 = 4.0;

/// 표식 원 — 왼쪽 끝 `x` · 세로 중심 `cy` · 지름 `d`.
fn mark_dot(dc: &mut dyn DrawCtx, x: i32, cy: i32, d: i32, color: nexa_ctl::Color) {
    dc.fill_ellipse(Rect::new(x, cy - d / 2, d, d), color);
}

/// 단어 단위 워드랩 — `max_w` 안에 맞게 줄을 나눈다(한 단어가 넘치면 글자 단위로 자른다 · 줄바꿈 문자는 존중).
fn wrap_words(dc: &mut dyn DrawCtx, text: &str, max_w: i32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if dc.text_width(&cand) <= max_w {
                line = cand;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // 한 단어가 폭을 넘으면 글자 단위로.
            let mut piece = String::new();
            for ch in word.chars() {
                let mut try_p = piece.clone();
                try_p.push(ch);
                if dc.text_width(&try_p) <= max_w || piece.is_empty() {
                    piece = try_p;
                } else {
                    out.push(std::mem::take(&mut piece));
                    piece.push(ch);
                }
            }
            line = piece;
        }
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

#[cfg(test)]
mod dirty_tests {
    use super::*;

    /// ★ T-131 잔여(10-30): 칸 하나 되돌리기 = 그 칸만 저장본으로(다른 바뀐 칸은 그대로) · Quick = 아무것도 안 함 ·
    ///   전체 되돌리기(`discard_changes`)는 전부.
    #[test]
    fn revert_one_field_keeps_other_changes() {
        let mut p = ConnectPanel::new(vec![Dialect::Postgres]);
        p.host.set_text("h1");
        p.user.set_text("u1");
        p.mark_saved();
        p.host.set_text("h2");
        p.user.set_text("u2");
        assert_eq!(p.dirty(), vec![Dirty::Host, Dirty::User]);
        assert!(p.revert_field(Field::Host));
        assert_eq!(p.host.text(), "h1");
        assert_eq!(p.dirty(), vec![Dirty::User], "사용자 칸의 변경은 남는다");
        assert!(!p.revert_field(Field::Quick));
        assert_eq!(p.dirty(), vec![Dirty::User]);
        p.discard_changes();
        assert!(p.dirty().is_empty());
        assert_eq!(p.user.text(), "u1");
        // 라벨 사각형은 그릴 때 채워진다 — 비어 있으면 어떤 점도 맞지 않는다.
        assert_eq!(p.label_hit(Point { x: 1, y: 1 }), None);
    }

    fn base() -> FormSnap {
        FormSnap {
            name: "A".into(),
            dialect: "oracle".into(),
            host: "h".into(),
            port: "1521".into(),
            ssh: "".into(),
            ssh_key: "".into(),
            database: "db".into(),
            schema: "".into(),
            user: "u".into(),
            password: "p".into(),
            save_pw: true,
            read_only: false,
            no_pw: false,
            role: "none".into(),
            env: "none".into(),
            vars: Vec::new(),
        }
    }

    /// 새 패널은 깨끗하다 — 생성자가 준 초기값(첫 방언 · 기본 포트 · 비밀번호 저장 켬)이 저장본이다.
    /// 종전엔 저장본이 빈 `FormSnap`이라 시작 직후 Details가 "바뀜" 팝업을 띄웠다(mac 09-21).
    /// 간략 접속 자동 이름(사용자 10-22): 방언-호스트-DB · 규칙 밖 글자 `_` · 파일 방언 = 파일 이름 · 중복 = `-2`.
    #[test]
    fn quick_profile_names() {
        let s = |url: &str| ConnectSpec::parse(url).expect("spec");
        let none = |_: &str| false;
        assert_eq!(
            quick_profile_name(&s("mysql://nexa:pw@127.0.0.1:3306/nexa"), none),
            "mysql-127.0.0.1-nexa"
        );
        assert_eq!(
            quick_profile_name(&s("oracle://u@host"), none),
            "oracle-host"
        );
        assert_eq!(
            quick_profile_name(&s("sqlite:C:\\data\\my db.db"), none),
            "sqlite-my_db"
        );
        assert_eq!(
            quick_profile_name(&s("pg://u@h/db"), |n| n == "postgres-h-db"
                || n == "postgres-h-db-2"),
            "postgres-h-db-3"
        );
        // ODBC(10-23 맥): DSN 이름 · Driver + 호스트 · 접속 문자열 전체가 이름이 되지 않는다.
        assert_eq!(
            quick_profile_name(&s("odbc:DSN=Sales;UID=scott"), none),
            "odbc-Sales"
        );
        assert_eq!(
            quick_profile_name(
                &s("odbc:Driver={SQL Server};Server=172.16.1.58,1433;Database=PLANDB;UID=u"),
                none
            ),
            "odbc-SQL_Server-172.16.1.58"
        );
        assert_eq!(
            quick_profile_name(&s("odbc:Trusted_Connection=yes"), none),
            "odbc"
        );
        let long = quick_profile_name(&s(&format!("mssql://u@{}/d", "h".repeat(90))), none);
        assert!(
            long.len() <= 64 && nsql_vault::is_profile_name(&long),
            "{long}"
        );
    }

    #[test]
    fn fresh_panel_is_not_dirty() {
        for avail in [
            vec![Dialect::Sqlite, Dialect::Oracle],
            vec![Dialect::Oracle, Dialect::Mssql], // 첫 방언에 기본 포트(1521)가 있는 경우
            vec![],
        ] {
            let p = ConnectPanel::new(avail.clone());
            assert!(p.dirty().is_empty(), "{avail:?}: {:?}", p.dirty());
            assert!(!p.is_dirty());
        }
        // 값을 만지면 그때부터 바뀜 · 다시 저장본으로 삼으면 깨끗.
        let mut p = ConnectPanel::new(vec![Dialect::Oracle]);
        p.host.set_text("h");
        assert_eq!(p.dirty(), vec![Dirty::Host]);
        p.mark_saved();
        assert!(!p.is_dirty());
    }

    /// MC/DC — 칸 하나만 바꾸면 그 칸만 나온다(14칸 독립 · T-31b 읽기 전용 포함) · 같으면 빈 목록.
    #[test]
    fn each_field_independently() {
        let b = base();
        assert!(dirty_fields(&b, &b).is_empty());
        type Mut = fn(&mut FormSnap);
        let cases: [(Mut, Dirty); 16] = [
            (|s| s.name = "B".into(), Dirty::Name),
            (|s| s.dialect = "pg".into(), Dirty::Dialect),
            (|s| s.host = "x".into(), Dirty::Host),
            (|s| s.port = "1".into(), Dirty::Port),
            (|s| s.ssh = "me@bastion:2222".into(), Dirty::Ssh),
            (|s| s.ssh_key = "/k/id".into(), Dirty::SshKey),
            (|s| s.database = "y".into(), Dirty::Database),
            (|s| s.schema = "S".into(), Dirty::Schema),
            (|s| s.user = "v".into(), Dirty::User),
            (|s| s.password = "q".into(), Dirty::Password),
            (|s| s.save_pw = false, Dirty::SavePw),
            (|s| s.read_only = true, Dirty::ReadOnly),
            (|s| s.no_pw = true, Dirty::NoPw),
            (|s| s.role = "SYSDBA".into(), Dirty::Role),
            (|s| s.env = "prod".into(), Dirty::Env),
            (|s| s.vars.push(("X".into(), "1".into())), Dirty::Vars),
        ];
        for (f, want) in cases {
            let mut n = base();
            f(&mut n);
            assert_eq!(dirty_fields(&b, &n), vec![want]);
        }
    }

    /// ★ 프로필 변수(T-153 후속 10-27): 이름 대문자·`:`/`&` 벗김 · 잘못된 이름 거절 · 같은 이름 덮어쓰기 · 빈 값 = 삭제 ·
    /// 목록이 저장본과 다르면 `Dirty::Vars` 하나 · Save 액션에 실린다 · `fill`은 받은 목록을 저장본으로.
    #[test]
    fn profile_vars_edit_and_dirty() {
        let mut p = ConnectPanel::new(vec![Dialect::Oracle]);
        assert!(p.set_var(":owner", "scott"));
        assert!(p.set_var("&Proj", "PLANDB"));
        assert!(!p.set_var("1bad", "x"));
        assert!(!p.set_var("a-b", "x"));
        assert_eq!(
            p.vars(),
            &[
                ("OWNER".to_string(), "scott".to_string()),
                ("PROJ".to_string(), "PLANDB".to_string())
            ]
        );
        assert_eq!(p.dirty(), vec![Dirty::Vars]);
        assert!(p.set_var("owner", "tiger"));
        assert!(p.set_var("proj", ""));
        assert_eq!(p.vars(), &[("OWNER".to_string(), "tiger".to_string())]);
        p.remove_var("owner");
        assert!(p.vars().is_empty());
        assert!(p.dirty().is_empty(), "{:?}", p.dirty());
        // 불러오기 = 저장본 · 그 뒤 고치면 바뀜 · Save에 지금 목록이 실린다.
        let spec = ConnectSpec::from_parts(Dialect::Oracle, "h", Some(1521), "db", "u", "p")
            .expect("spec");
        p.fill("A", &spec, vec![("X".into(), "1".into())]);
        assert!(!p.is_dirty());
        p.set_var("Y", "2");
        assert_eq!(p.dirty(), vec![Dirty::Vars]);
        match p.act_save() {
            Some(PanelAction::Save { vars, .. }) => assert_eq!(vars.len(), 2),
            other => panic!("{other:?}"),
        }
    }

    /// ★ T-3 2차(160차): SSH 칸 ↔ 스펙 왕복 — 불러오기(`?ssh=`·`?ssh_key=`)가 두 칸에 들어가고 저장본이 된다 · 고치면 그 칸만 바뀜 ·
    /// Save/Connect 스펙에 `ssh`·`ssh_key`로 실린다(빈 칸 = None · 양끝 공백 제거) · 파일 방언(SQLite)은 칸이 숨고 스펙에도 안 실린다.
    #[test]
    fn ssh_fields_round_trip() {
        let mut p = ConnectPanel::new(vec![Dialect::Postgres, Dialect::Sqlite]);
        p.set_bounds(Rect::new(0, 0, 292, 640), 1.0);
        let spec =
            ConnectSpec::parse("postgres://u:pw@h:5432/db?ssh=me@bastion:2222&ssh_key=/k/id")
                .expect("spec");
        p.fill("A", &spec, Vec::new());
        assert_eq!(
            (p.ssh.text().as_str(), p.ssh_key.text().as_str()),
            ("me@bastion:2222", "/k/id")
        );
        assert!(!p.is_dirty(), "{:?}", p.dirty());
        // 값이 있는 프로필 = 자동 펼침 · 접어도 스펙·저장본에 값은 그대로(바뀜 아님) · 다시 펼침.
        assert!(p.ssh_open);
        assert!(p.ssh.bounds().w > 0 && p.ssh_key.bounds().w > 0);
        p.set_ssh_open(false);
        assert_eq!(p.ssh.bounds().w, 0);
        assert!(!p.is_dirty());
        assert_eq!(
            p.build_spec().expect("collapsed").ssh.as_deref(),
            Some("me@bastion:2222")
        );
        p.set_ssh_open(true);
        p.ssh.set_text(" me@other ");
        assert_eq!(p.dirty(), vec![Dirty::Ssh]);
        p.ssh_key.set_text("");
        assert_eq!(p.dirty(), vec![Dirty::Ssh, Dirty::SshKey]);
        let built = p.build_spec().expect("build");
        assert_eq!(built.ssh.as_deref(), Some("me@other"));
        assert_eq!(built.ssh_key, None);
        assert!(
            built.connection_string().contains("ssh=me@other"),
            "{}",
            built.connection_string()
        );
        // 버리기 = 저장본으로.
        p.discard_changes();
        assert_eq!(p.ssh.text(), "me@bastion:2222");
        assert!(!p.is_dirty());
        // 값 없는 프로필 = 접힘 · New = 접힘.
        let plain = ConnectSpec::parse("postgres://u:pw@h:5432/db").expect("plain");
        p.fill("B", &plain, Vec::new());
        assert!(!p.ssh_open);
        p.set_ssh_open(true);
        p.clear();
        assert!(!p.ssh_open);
        // 파일 방언: 버튼·칸 숨김 · Tab 순서 밖 · 스펙에 안 실림(글자가 남아 있어도).
        p.dialect.select_value(&Dialect::Sqlite.to_string());
        p.apply_dialect(Dialect::Sqlite);
        p.database.set_text(":memory:");
        p.set_ssh_open(true);
        assert_eq!((p.ssh.bounds().w, p.ssh_key.bounds().w), (0, 0));
        assert_eq!(p.ssh_btn.bounds().w, 0);
        assert!(!p.visible_fields().contains(&Field::Ssh));
        let built = p.build_spec().expect("sqlite");
        assert_eq!((built.ssh, built.ssh_key), (None, None));
        assert_eq!(p.snapshot().ssh, "");
    }

    /// ★ T-133 MC/DC: "비밀번호 없음" × 칸 × 방언 — 체크가 Password를, Oracle에서는 User까지 면제한다(다른 칸은 그대로).
    #[test]
    fn no_password_exempts_password_and_oracle_user() {
        assert!(no_pw_exempt(Dialect::Postgres, true, Field::Password));
        assert!(!no_pw_exempt(Dialect::Postgres, false, Field::Password));
        assert!(!no_pw_exempt(Dialect::Postgres, true, Field::User));
        assert!(no_pw_exempt(Dialect::Oracle, true, Field::User));
        assert!(!no_pw_exempt(Dialect::Oracle, false, Field::User));
        assert!(!no_pw_exempt(Dialect::Oracle, true, Field::Host));
        // 폼 판정: 비밀번호 빈 칸 = 보통은 빠짐 · 체크하면 통과.
        let mut s = base();
        s.password.clear();
        assert_eq!(
            missing_fields(Dialect::Postgres, FormAction::Connect, &s),
            vec![Field::Password]
        );
        s.no_pw = true;
        assert!(missing_fields(Dialect::Postgres, FormAction::Connect, &s).is_empty());
        // OS 인증 모양(사용자도 빔): Oracle만 통과 · PG는 User가 빠진다.
        s.user.clear();
        assert!(missing_fields(Dialect::Oracle, FormAction::Connect, &s).is_empty());
        assert_eq!(
            missing_fields(Dialect::Postgres, FormAction::Connect, &s),
            vec![Field::User]
        );
    }

    /// 필수 칸 판정 MC/DC(22 §10): 방언 × 동작 × 칸별 빈 값 — 각 조건이 결과를 독립적으로 바꾼다.
    #[test]
    fn required_fields_by_dialect_and_action() {
        let full = base();
        // 다 채웠으면 어느 방언·동작이든 빠진 것 없음.
        for d in [
            Dialect::Oracle,
            Dialect::Postgres,
            Dialect::Mssql,
            Dialect::Sqlite,
        ] {
            assert!(
                missing_fields(d, FormAction::Connect, &full).is_empty(),
                "{d:?}"
            );
        }
        // Oracle: Database(서비스) 필수 · PG/MSSQL: 선택.
        let mut no_db = base();
        no_db.database.clear();
        assert_eq!(
            missing_fields(Dialect::Oracle, FormAction::Connect, &no_db),
            vec![Field::Database]
        );
        assert!(missing_fields(Dialect::Postgres, FormAction::Connect, &no_db).is_empty());
        assert!(missing_fields(Dialect::Mssql, FormAction::Connect, &no_db).is_empty());
        // SQLite: 파일(Database)만 필수 — 호스트·사용자·비밀번호 없어도 됨.
        let file_only = FormSnap {
            database: "/tmp/a.db".into(),
            ..Default::default()
        };
        assert!(missing_fields(Dialect::Sqlite, FormAction::Connect, &file_only).is_empty());
        assert_eq!(
            missing_fields(Dialect::Sqlite, FormAction::Connect, &FormSnap::default()),
            vec![Field::Database]
        );
        // Password: Connect엔 필수 · Save엔 아님 · Save는 이름이 필수.
        let mut no_pw = base();
        no_pw.password.clear();
        assert_eq!(
            missing_fields(Dialect::Oracle, FormAction::Connect, &no_pw),
            vec![Field::Password]
        );
        assert!(missing_fields(Dialect::Oracle, FormAction::Save, &no_pw).is_empty());
        let mut no_name = base();
        no_name.name.clear();
        assert!(missing_fields(Dialect::Oracle, FormAction::Connect, &no_name).is_empty());
        assert_eq!(
            missing_fields(Dialect::Oracle, FormAction::Save, &no_name),
            vec![Field::Name]
        );
        // Port·Schema·SSH는 늘 선택 · 여러 칸이면 폼 순서(Name · Host · … · Password).
        let mut sparse = base();
        sparse.port.clear();
        sparse.schema.clear();
        sparse.ssh.clear();
        sparse.ssh_key.clear();
        sparse.host = " ".into();
        sparse.user.clear();
        assert_eq!(
            missing_fields(Dialect::Postgres, FormAction::Connect, &sparse),
            vec![Field::Host, Field::User]
        );
    }

    /// 폼 배치(사용자 10-01): 비밀번호 + "저장" 체크 한 줄 · 그 아래 기본 스키마(왼쪽) + 서버 유형(오른쪽) 한 줄 · 그 아래 버튼.
    /// 스키마가 없는 방언(SQL Server)은 서버 유형이 줄 전체.
    #[test]
    fn form_layout_rows() {
        let mut p = ConnectPanel::new(vec![Dialect::Oracle, Dialect::Mssql]);
        p.set_bounds(Rect::new(0, 0, 292, 600), 1.0);
        let (pw, chk, sc, env, btn) = (
            p.password.bounds(),
            p.save_pw.bounds(),
            p.schema.bounds(),
            p.env.bounds(),
            p.save_btn.bounds(),
        );
        // ★ SSH(T-3 2차 · 161차 접힘): 기본 접힘 = 칸 없음 · [SSH 터널…] 버튼이 프로필 변수 버튼 오른쪽 같은 줄.
        assert_eq!((p.ssh.bounds().w, p.ssh_key.bounds().w), (0, 0));
        assert!(!p.ssh_open);
        {
            let (vb, sb) = (p.vars_btn.bounds(), p.ssh_btn.bounds());
            assert_eq!((vb.y, vb.h), (sb.y, sb.h), "{vb:?} {sb:?}");
            assert!(sb.w > 0 && sb.x > vb.right(), "{vb:?} {sb:?}");
        }
        // 비밀번호 줄: 체크는 같은 줄 오른쪽 · 비밀번호는 그만큼 좁다.
        assert!(
            chk.y >= pw.y && chk.bottom() <= pw.bottom(),
            "{pw:?} {chk:?}"
        );
        assert!(chk.x > pw.right(), "{pw:?} {chk:?}");
        assert!(p.user.bounds().w > pw.w);
        // 스키마 · 서버 유형 = 같은 줄 · 비밀번호 아래 · 버튼 위.
        assert_eq!((sc.y, sc.h), (env.y, env.h));
        assert!(sc.w > 0 && env.x > sc.right(), "{sc:?} {env:?}");
        assert!(sc.y > pw.bottom() && btn.y > sc.bottom());
        // ★ 프로필 변수 버튼 = 서버 유형 줄 아래 · 저장 버튼 위 · 네트워크 방언은 왼쪽 반(오른쪽 = SSH 버튼 · 10-28).
        let vb = p.vars_btn.bounds();
        assert!(vb.y > sc.bottom() && btn.y > vb.bottom(), "{vb:?} {btn:?}");
        assert_eq!(vb.x, p.user.bounds().x);
        assert!(vb.w < p.user.bounds().w);
        // 펼치면 그 줄 아래 SSH 대상(왼쪽) + 키(오른쪽) 한 줄 · 버튼 3개는 그만큼 내려간다 · 접으면 원위치 + 값 유지.
        p.ssh.set_text("me@b");
        p.set_ssh_open(true);
        let (sh, sk, btn2) = (p.ssh.bounds(), p.ssh_key.bounds(), p.save_btn.bounds());
        assert_eq!((sh.y, sh.h), (sk.y, sk.h), "{sh:?} {sk:?}");
        assert!(sh.w > 0 && sk.x > sh.right(), "{sh:?} {sk:?}");
        assert!(
            sh.y > vb.bottom() && btn2.y > sh.bottom(),
            "{vb:?} {sh:?} {btn2:?}"
        );
        assert!(btn2.y > btn.y);
        assert_eq!(p.field_focus, Some(Field::Ssh));
        assert_eq!(p.visible_fields().last().copied(), Some(Field::SshKey));
        p.set_ssh_open(false);
        assert_eq!(p.save_btn.bounds(), btn);
        assert_eq!(p.ssh.text(), "me@b");
        assert_eq!(p.field_focus, Some(Field::Host));
        p.ssh.set_text("");
        // SQL Server: 스키마 숨김 · 그 자리에 Database(왼쪽) + 서버 유형(오른쪽) 한 줄 · User는 호스트 바로 아래로 올라온다(사용자 10-01).
        p.dialect.select_value(&Dialect::Mssql.to_string());
        p.apply_dialect(Dialect::Mssql);
        p.set_bounds(Rect::new(0, 0, 292, 600), 1.0);
        let (db, env, pw) = (p.database.bounds(), p.env.bounds(), p.password.bounds());
        assert_eq!(p.schema.bounds().w, 0);
        assert_eq!((db.y, db.h), (env.y, env.h), "{db:?} {env:?}");
        assert!(db.w > 0 && env.x > db.right(), "{db:?} {env:?}");
        assert!(db.y > pw.bottom() && p.save_btn.bounds().y > db.bottom());
        assert!(p.user.bounds().y < pw.y && p.user.bounds().y > p.host.bounds().y);
        // Tab 순서도 폼 순서: … → Password → Database(마지막) · SSH 두 칸은 접혀 있으면 순서 밖 · 펼치면 Database 뒤.
        let vis = p.visible_fields();
        assert_eq!(vis.last().copied(), Some(Field::Database));
        assert!(
            vis.iter().position(|f| *f == Field::Password)
                < vis.iter().position(|f| *f == Field::Database)
        );
        assert!(!vis.contains(&Field::Ssh));
        p.set_ssh_open(true);
        let vis = p.visible_fields();
        let at = |f: Field| vis.iter().position(|x| *x == f).expect("visible");
        assert_eq!(
            (at(Field::Database), at(Field::Ssh), at(Field::SshKey)),
            (vis.len() - 3, vis.len() - 2, vis.len() - 1)
        );
        p.set_ssh_open(false);
        // Tab · Shift+Tab(T-239): 끝에서 돌아가고 Shift+Tab은 거꾸로 — 앞으로 한 번 + 뒤로 한 번 = 제자리.
        //   (2단계부터 한 바퀴 = 입력 칸 + 자리를 받은 컨트롤 · 입력 칸끼리의 순서는 `form_stops_keep_field_order_and_one_focus`).
        let vis = p.visible_fields();
        let stops = p.stops();
        p.set_stop(Some(stops[0]));
        p.focus_next(true);
        assert_eq!(p.stop(), stops.last().copied());
        p.focus_next(false);
        assert_eq!(p.stop(), Some(stops[0]));
        p.focus_next(false);
        assert_eq!(p.stop(), Some(stops[1]));
        // 창의 Tab 고리(T-239 3단계): 끝(앞) 정지에서는 `Left`(포커스 그대로) · 그 밖에는 폼 안에서 옮긴다 · 들어올 때는 첫/끝 정지
        //   (2단계부터 정지 = 입력 칸 + 자리를 받은 컨트롤).
        let stops = p.stops();
        p.focus_edge(true);
        assert_eq!(p.stop(), stops.last().copied());
        assert_eq!(p.tab(false), TabOut::Left);
        assert_eq!(p.stop(), stops.last().copied());
        assert_eq!(p.tab(true), TabOut::Stayed);
        assert_eq!(p.stop(), Some(stops[stops.len() - 2]));
        p.focus_edge(false);
        assert_eq!(p.stop(), Some(stops[0]));
        assert_eq!(p.tab(true), TabOut::Left);
        assert_eq!(p.tab(false), TabOut::Stayed);
        assert_eq!(p.stop(), Some(stops[1]));
        let mut inv = Invalidations::default();
        p.route(
            &InputEvent::Key {
                key: Key::Tab,
                shift: true,
                primary: false,
            },
            &mut inv,
        );
        assert_eq!(p.field_focus, Some(vis[0]));
        // 방언이 파일 기반으로 바뀌면 숨는 Host에 포커스가 남지 않는다(→ Database).
        p.focus_host();
        assert_eq!(p.field_focus, Some(Field::Host));
        p.dialect.select_value(&Dialect::Sqlite.to_string());
        p.apply_dialect(Dialect::Sqlite);
        assert_eq!(p.field_focus, Some(Field::Database));
        assert!(p.visible_fields().contains(&Field::Database));
        // SQLite(파일): 경로 칸은 제자리(줄 전체) · 서버 유형이 마지막 줄 전체.
        let mut q = ConnectPanel::new(vec![Dialect::Sqlite]);
        q.set_bounds(Rect::new(0, 0, 292, 600), 1.0);
        assert_eq!(q.database.bounds().w, q.user.bounds().w);
        assert!(q.database.bounds().y < q.user.bounds().y);
        assert_eq!(q.env.bounds().w, q.user.bounds().w);
    }

    /// ★ 역할 콤보(D-487 ③): Oracle만 보인다 · 불러온 값(대소문자 무관) 표시 · 바꾸면 바뀜 · 스펙에 실림 · 모르는 역할은 보존 ·
    ///   다른 방언의 스펙에는 역할이 없다.
    #[test]
    fn role_combo_roundtrip() {
        let mut p = ConnectPanel::new(vec![Dialect::Oracle, Dialect::Mssql]);
        p.set_bounds(Rect::new(0, 0, 292, 600), 1.0);
        let mut spec = ConnectSpec::from_parts(Dialect::Oracle, "h", Some(1521), "svc", "u", "pw")
            .expect("spec");
        spec.role = Some("sysdba".into());
        p.fill("A", &spec, Vec::new());
        let (d, r) = (p.dialect.bounds(), p.role.bounds());
        assert!(
            r.w > 0 && r.x > d.right() && (r.y, r.h) == (d.y, d.h),
            "{d:?} {r:?}"
        );
        assert_eq!(p.role.selected_value(), "SYSDBA");
        assert!(!p.is_dirty());
        assert_eq!(
            p.build_spec().expect("spec").role.as_deref(),
            Some("SYSDBA")
        );
        p.role.select_value("none");
        assert_eq!(p.dirty(), vec![Dirty::Role]);
        assert_eq!(p.build_spec().expect("spec").role, None);
        p.discard_changes();
        assert_eq!(p.role.selected_value(), "SYSDBA");
        // 콤보에 없는 역할은 `none`으로 보이되 스펙에는 그대로.
        spec.role = Some("SYSASM".into());
        p.fill("A", &spec, Vec::new());
        assert_eq!(p.role.selected_value(), "none");
        assert_eq!(
            p.build_spec().expect("spec").role.as_deref(),
            Some("SYSASM")
        );
        p.clear();
        assert_eq!(p.role.selected_value(), "none");
        assert_eq!(p.snapshot().role, "none");
    }

    /// 서버 유형 콤보(사용자 10-01): 불러온 값 표시 · 바꾸면 바뀜 · Save 스펙에 실림 · 목록 메뉴(이미 저장)는 바뀜 아님.
    #[test]
    fn env_combo_roundtrip() {
        let mut p = ConnectPanel::new(vec![Dialect::Oracle]);
        let mut spec = ConnectSpec::from_parts(Dialect::Oracle, "h", Some(1521), "svc", "u", "pw")
            .expect("spec");
        spec.env = Some(nsql_script::ConnEnv::Test);
        p.fill("A", &spec, Vec::new());
        assert_eq!(p.env.selected_value(), "test");
        assert!(!p.is_dirty());
        p.env.select_value("prod");
        assert_eq!(p.dirty(), vec![Dirty::Env]);
        assert_eq!(
            p.build_spec().expect("spec").env,
            Some(nsql_script::ConnEnv::Prod)
        );
        p.env.select_value("none");
        assert_eq!(p.build_spec().expect("spec").env, None);
        p.discard_changes();
        assert_eq!(p.env.selected_value(), "test");
        p.set_env_if_loaded("A", Some(nsql_script::ConnEnv::Dev));
        assert_eq!(p.env.selected_value(), "dev");
        assert!(!p.is_dirty(), "목록 메뉴 = 이미 저장됨");
        p.clear();
        assert_eq!(p.env.selected_value(), "none");
    }

    /// 양끝 공백은 바뀜이 아니다 — 비밀번호만 공백도 값.
    #[test]
    fn trims_except_password() {
        let b = base();
        let mut n = base();
        n.host = " h ".into();
        n.name = "A ".into();
        assert!(dirty_fields(&b, &n).is_empty());
        n.password = "p ".into();
        assert_eq!(dirty_fields(&b, &n), vec![Dirty::Password]);
    }

    /// 여러 칸이면 폼 순서대로 전부.
    #[test]
    fn multiple_in_form_order() {
        let b = base();
        let mut n = base();
        n.user = "w".into();
        n.host = "z".into();
        assert_eq!(dirty_fields(&b, &n), vec![Dirty::Host, Dirty::User]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★ 방언 콤보의 Oracle 드라이버 변형(사용자 10-23): 값 왕복 · 항목 순서(Oracle 바로 뒤) · 스펙 driver로 이어진다.
    #[test]
    fn oracle_driver_variants_in_dialect_combo() {
        assert_eq!(
            dialect_value(Dialect::Oracle, Some("thin")),
            "oracle?driver=thin"
        );
        assert_eq!(dialect_value(Dialect::Oracle, None), "oracle");
        assert_eq!(dialect_value(Dialect::Oracle, Some("  ")), "oracle");
        assert_eq!(
            split_dialect_value("oracle?driver=oci"),
            (Dialect::Oracle, Some("oci".into()))
        );
        assert_eq!(split_dialect_value("postgres"), (Dialect::Postgres, None));
        assert_eq!(split_dialect_value("nope"), (Dialect::Sqlite, None));
        let items = dialect_items(&[Dialect::Oracle]);
        let values: Vec<&str> = items.iter().map(|i| i.value.as_str()).collect();
        let o = values.iter().position(|v| *v == "oracle").expect("oracle");
        assert_eq!(
            &values[o..o + 3],
            ["oracle", "oracle?driver=thin", "oracle?driver=oci"]
        );
        assert_eq!(items.len(), Dialect::ALL.len() + 2);
        let mut p = ConnectPanel::new(vec![Dialect::Oracle]);
        let mut spec = ConnectSpec::parse("oracle://u:p@h:1521/svc?driver=thin").expect("spec");
        p.fill("x", &spec, Vec::new());
        assert_eq!(p.dialect.selected_value(), "oracle?driver=thin");
        assert_eq!(p.selected_dialect(), Dialect::Oracle);
        let built = p.build_spec().expect("spec");
        assert_eq!(built.driver.as_deref(), Some("thin"));
        spec.driver = None;
        p.fill("y", &spec, Vec::new());
        assert_eq!(p.dialect.selected_value(), "oracle");
        assert_eq!(p.build_spec().expect("spec").driver, None);
    }

    /// T-239 3단계 2: 폼의 Tab 정지 = 입력 칸(종전 순서 그대로) 사이에 컨트롤이 화면 자리 순으로 · 포커스 불변식
    /// (`field_focus` 가 있으면 켜진 컨트롤 0 · 켜진 컨트롤은 1 이하)이 한 바퀴 내내 · 마우스 누름 뒤에도 지켜진다.
    #[test]
    fn form_stops_keep_field_order_and_one_focus() {
        let mut p = ConnectPanel::new(vec![Dialect::Oracle, Dialect::Sqlite]);
        p.set_bounds(Rect::new(0, 0, 292, 700), 1.0);
        p.set_focused(true);
        let stops = p.stops();
        let fields: Vec<Field> = stops
            .iter()
            .filter_map(|s| match s {
                Stop::Field(f) => Some(*f),
                Stop::Ctl(_) => None,
            })
            .collect();
        assert_eq!(
            fields,
            p.visible_fields(),
            "입력 칸 순서는 종전 그대로(부분열)"
        );
        let ctls: Vec<&str> = stops
            .iter()
            .filter_map(|s| match s {
                Stop::Ctl(i) => Some(CTL_NAMES[*i]),
                Stop::Field(_) => None,
            })
            .collect();
        for want in [
            "quickbtn", "dialect", "role", "env", "vars", "test", "connect", "save",
        ] {
            assert!(ctls.contains(&want), "{want} 가 정지에 없다: {ctls:?}");
        }
        // 화면 순: 간략 접속 버튼은 Quick 칸 바로 뒤 · 아래 버튼 셋은 맨 끝.
        assert_eq!(stops[0], Stop::Field(Field::Quick));
        assert_eq!(stops[1], Stop::Ctl(6));
        let tail: Vec<Stop> = stops[stops.len() - 3..].to_vec();
        assert!(
            tail.iter().all(|s| matches!(s, Stop::Ctl(2..=4))),
            "{tail:?}"
        );
        // 한 바퀴: 매 정지에서 불변식 · 끝에서 Left.
        p.focus_edge(false);
        let mut seen = vec![p.stop()];
        while p.tab(false) == TabOut::Stayed {
            assert!(p.focus_invariant());
            match p.stop() {
                Some(Stop::Ctl(_)) => {
                    assert!(p.field_focus.is_none());
                    assert!(p.focused_textbox().is_none());
                    assert_eq!(p.ctl_rings(), 1);
                }
                Some(Stop::Field(_)) => assert_eq!(p.ctl_rings(), 0),
                None => panic!("정지 없음"),
            }
            seen.push(p.stop());
            assert!(seen.len() <= stops.len(), "끝나지 않는다");
        }
        assert_eq!(seen.len(), stops.len());
        // 비밀번호 칸을 떠나 컨트롤에 서면 "가린 칸 포커스"가 아니다(창의 입력 언어 안내가 꺼지는 근거).
        p.set_stop(Some(Stop::Field(Field::Password)));
        assert!(p.password_focused());
        assert_eq!(p.tab(false), TabOut::Stayed);
        assert!(matches!(p.stop(), Some(Stop::Ctl(_))));
        assert!(!p.password_focused());
        // 컨트롤에서 Space = 그 체크(글자 사건으로 와도) · Enter 는 접속으로 새지 않는다.
        let mut inv = Invalidations::default();
        let at = p.stop();
        let before = (
            p.read_only.is_checked(),
            p.save_pw.is_checked(),
            p.no_pw.is_checked(),
        );
        assert!(p
            .route(&InputEvent::Char { c: ' ', now_ms: 0 }, &mut inv)
            .is_none());
        let after = (
            p.read_only.is_checked(),
            p.save_pw.is_checked(),
            p.no_pw.is_checked(),
        );
        assert_ne!(before, after, "체크가 바뀌지 않았다(정지 {at:?})");
        assert_eq!(p.stop(), at);
        // 마우스로 체크를 누르면 포커스는 마지막 입력 칸으로 돌아간다(링 하나).
        p.set_stop(Some(Stop::Field(Field::User)));
        let r = p.save_pw.bounds();
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        p.route(
            &InputEvent::MouseDown {
                x,
                y,
                shift: false,
                primary: false,
            },
            &mut inv,
        );
        p.route(&InputEvent::MouseUp { x, y }, &mut inv);
        assert_eq!(p.stop(), Some(Stop::Field(Field::User)));
        assert!(p.focus_invariant());
        assert_eq!(p.ctl_rings(), 0);
        // 패널이 포커스를 잃으면 컨트롤 링도 꺼지고, 돌아오면 입력 칸.
        p.set_stop(Some(Stop::Ctl(4)));
        p.set_focused(false);
        assert_eq!(p.ctl_rings(), 0);
        p.set_focused(true);
        assert!(matches!(p.stop(), Some(Stop::Field(_))));
    }
}
