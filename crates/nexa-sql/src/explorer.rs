//! 오브젝트 탐색기(docs/28 · 사용자 09-15) — 메인 창 왼쪽 트리. **메타 전용 세션**을 별도 스레드가 가지며(D-46 separate)
//! 펼친 노드의 **직계 자식만 그때** 읽는다. 오류는 그 노드에만(⚠ + 사유 · 다시 펼치면 재시도) — 편집기 세션·앱 상태 무영향.
//!
//! 노드: Root(접속) → Schema → Folder(종류) → Object → Column(테이블/뷰만). 카탈로그 SQL은 `nsql-catalog`(CLI `nsql cat`과 공용).
//! 동작: 클릭 = 선택 · 글리프/더블클릭 = 펼침 · 더블클릭(테이블·뷰) = `SELECT *` 템플릿 새 탭 · 더블클릭(소스 있는 것) = 소스 새 탭 ·
//! 우클릭 = 메뉴(Select rows · Open source · Refresh · Copy name) · ↑↓←→ Enter.

use crate::dbms_icons;
use crate::exp_icons::{self, IconKind};
use nexa_ctl::controls::ctxmenu::{ContextMenu as CtxMenu, CtxItem};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::{Color, Theme};
use nexa_ctl::tokens::{hover_alpha, FadeSpeed, IntentFade};
use nexa_ctl::{InputEvent, Key as CtlKey, ScrollBars};
use nexa_gfx::IconImage;
use nsql_catalog::{
    ColumnInfo, DetailSection, GenOpts, GenSpec, ObjectInfo, ObjectKind, SchemaOpts, SubIcon,
    SubItem, SubKind,
};
use nsql_core::{DbError, Dialect, Session};
use nsql_i18n::{t, tf, Msg};
use nsql_script::ConnectSpec;
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// 트리 노드 종류.
#[derive(Clone, Debug)]
enum NodeKind {
    Root,
    Schema(String),
    Folder {
        schema: String,
        kind: ObjectKind,
    },
    Object(ObjectInfo),
    Column(ColumnInfo),
    /// ★ 객체 아래 하위 폴더(83 §1 · Columns·Constraints·Foreign Keys·…) — 표 `nsql_catalog::sub_kinds`가 만든다.
    Sub {
        owner: Box<ObjectInfo>,
        sub: SubKind,
    },
    /// 하위 폴더의 잎(제약·인덱스·트리거·인자 …).
    Item(SubItem),
    /// ★ SQL Server Databases 층(101 §2 · SSMS 골격): 데이터베이스 노드 — 아래는 종류 폴더·묶음(스키마 층 없음 · 객체 = `스키마.이름`).
    Database(String),
    /// ★ SSMS 골격의 묶음 폴더(101 §2) — `db` = 소속 DB(서버 수준 묶음이면 None).
    Group {
        db: Option<String>,
        group: GroupKind,
    },
    /// 떼어 낸 자리(T-184 S3) — 저장된 노드에서만 나온다(만들 때는 쓰지 않는다).
    Tomb,
}

/// 객체 상태의 작은 꼴(T-184 S2) — 흔한 셋은 글 없이 · 그 밖은 [`ObjMore::status`] 에 원문.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjSt {
    Blank,
    Valid,
    Invalid,
    Other,
}

/// 객체 노드의 드문 값(T-184 S2) — 있는 것만 한 덩어리 글에 이어 붙인다(차례 = 상태 원문 · 수정 시각 · 부가 · DB · 스키마).
/// `has` = 있는 것의 비트(없음과 빈 문자열을 가른다 — `db` · `schema` 는 조상에서 얻은 값과 **다를 때만** 들고, 빈 문자열일 수도 있다).
#[derive(Clone, Debug)]
struct ObjMore {
    text: Box<str>,
    /// 앞 네 조각의 끝 자리(다섯째는 글 끝까지).
    ends: [u32; 4],
    has: u8,
}

const M_STATUS: usize = 0;
const M_MODIFIED: usize = 1;
const M_EXTRA: usize = 2;
const M_DB: usize = 3;
const M_SCHEMA: usize = 4;

impl ObjMore {
    /// 다섯 조각(없으면 `None`)으로 만든다 — 전부 없으면 `None`.
    fn build(parts: [Option<&str>; 5]) -> Option<Box<ObjMore>> {
        if parts.iter().all(Option::is_none) {
            return None;
        }
        let mut text = String::with_capacity(parts.iter().flatten().map(|p| p.len()).sum());
        let (mut ends, mut has) = ([0u32; 4], 0u8);
        for (k, p) in parts.iter().enumerate() {
            if let Some(p) = p {
                text.push_str(p);
                has |= 1 << k;
            }
            if k < 4 {
                ends[k] = u32::try_from(text.len()).unwrap_or(u32::MAX);
            }
        }
        Some(Box::new(ObjMore {
            text: text.into_boxed_str(),
            ends,
            has,
        }))
    }

    fn get(&self, k: usize) -> Option<&str> {
        if self.has & (1 << k) == 0 {
            return None;
        }
        let a = if k == 0 { 0 } else { self.ends[k - 1] as usize };
        let b = if k < 4 {
            self.ends[k] as usize
        } else {
            self.text.len()
        };
        self.text.get(a..b)
    }
}

/// 트리 전용 압축 객체(T-184 S2): 이름 · 종류 · 상태만 제자리에 — `ObjectInfo`(문자열 6개 = 152바이트)를 통째로 들지 않는다.
/// 소속 DB · 스키마는 조상 노드에서 얻는다([`Explorer::inherit`]) · 조립 = [`Explorer::object_info`](종전 `ObjectInfo` 와 필드 단위로 같다).
#[derive(Clone, Debug)]
struct TreeObj {
    name: Box<str>,
    kind: ObjectKind,
    st: ObjSt,
    /// 부가가 이름과 같다(SQLite 표 = `tbl_name`) — 따로 들지 않는다.
    extra_is_name: bool,
    more: Option<Box<ObjMore>>,
}

impl TreeObj {
    fn part(&self, k: usize) -> Option<&str> {
        self.more.as_ref().and_then(|m| m.get(k))
    }
    fn status(&self) -> &str {
        match self.st {
            ObjSt::Blank => "",
            ObjSt::Valid => "VALID",
            ObjSt::Invalid => "INVALID",
            ObjSt::Other => self.part(M_STATUS).unwrap_or(""),
        }
    }
    fn modified(&self) -> &str {
        self.part(M_MODIFIED).unwrap_or("")
    }
    fn extra(&self) -> &str {
        if self.extra_is_name {
            &self.name
        } else {
            self.part(M_EXTRA).unwrap_or("")
        }
    }
    /// 힙 바이트(진단).
    fn heap(&self) -> usize {
        self.name.len()
            + self
                .more
                .as_ref()
                .map_or(0, |m| std::mem::size_of::<ObjMore>() + m.text.len())
    }
}

/// 저장되는 노드 종류(T-184 S2) — [`NodeKind`](만들 때 · 읽을 때의 온전한 꼴)의 압축판. 오가는 길 = [`Explorer::pack`] · [`Explorer::full`].
#[derive(Clone, Debug)]
enum Kind {
    Root,
    Schema(Box<str>),
    Folder {
        schema: Box<str>,
        kind: ObjectKind,
    },
    Object(TreeObj),
    Column(Box<ColumnInfo>),
    /// 주인은 들지 않는다 — 부모(객체 · 패키지 멤버 잎)에서 조립한다([`Explorer::sub_owner`]).
    Sub(SubKind),
    Item(Box<SubItem>),
    Database(Box<str>),
    Group {
        db: Option<Box<str>>,
        group: GroupKind,
    },
    /// 떼어 낸 자리 — 힙 0 · 어느 `children` 에도 없다.
    Tomb,
}

/// 부모 없음(뿌리 · 떼어 낸 자리).
const NO_PARENT: u32 = u32::MAX;

/// 저장되는 노드(T-184 S2 · 72바이트 이하 — 종전 `Node` = 216). 만드는 쪽은 종전대로 [`Node`] 를 쓰고 붙일 때 바뀐다.
#[derive(Clone, Debug)]
struct Slot {
    kind: Kind,
    children: Vec<usize>,
    state: LoadState,
    parent: u32,
    depth: u16,
    expanded: bool,
    expandable: bool,
}

const _: () = assert!(std::mem::size_of::<Slot>() <= 72);

/// ★ SSMS 묶음 폴더 종류(101 §2) — 서버 수준(Databases · ServerObjects) · DB 수준(그 외).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GroupKind {
    Databases,
    SystemDbs,
    ExternalResources,
    Programmability,
    /// ★ 스토리지(T-272 · 11-21 · SSMS DB ▸ 스토리지): 파일 그룹 · 파티션 구성표 · 파티션 함수.
    Storage,
    Security,
    ServerObjects,
    /// ★ 서버 수준 보안(10-01 ㉖ · 데이터베이스와 같은 층): 로그인 · 서버 역할 · 자격 증명 · 암호화 공급자 · 감사 · 서버 감사 사양.
    ServerSecurity,
}

fn group_msg(g: GroupKind) -> Msg {
    match g {
        GroupKind::Databases => Msg::ExpDatabases,
        GroupKind::SystemDbs => Msg::ExpSystemDbs,
        GroupKind::ExternalResources => Msg::ExpExternalResources,
        GroupKind::Programmability => Msg::ExpProgrammability,
        GroupKind::Storage => Msg::ExpStorage,
        GroupKind::Security | GroupKind::ServerSecurity => Msg::ExpSecurity,
        GroupKind::ServerObjects => Msg::ExpServerObjects,
    }
}

fn folder_node(db: Option<&str>, kind: ObjectKind, depth: usize) -> Node {
    let _ = db;
    Node {
        kind: NodeKind::Folder {
            schema: String::new(),
            kind,
        },
        depth,
        children: Vec::new(),
        expanded: false,
        expandable: true,
        state: LoadState::Idle,
    }
}

fn group_node(db: Option<&str>, group: GroupKind, depth: usize) -> Node {
    Node {
        kind: NodeKind::Group {
            db: db.map(str::to_string),
            group,
        },
        depth,
        children: Vec::new(),
        expanded: false,
        expandable: true,
        state: LoadState::Idle,
    }
}

/// ★ D-117(순수): 연결 행에 보일 탭 수 — 2 이상이고 오프라인이 아닐 때만(하나뿐이면 정보가 없다 · 단수 문구도 없다).
pub(crate) fn tab_count_shown(n: usize, offline: bool) -> Option<usize> {
    (n >= 2 && !offline).then_some(n)
}

/// ★ SSMS 골격의 DB 노드 자식(101 §2 · 순수): 테이블 · 뷰 · 외부 리소스 · 동의어 · 프로그래밍 기능 · 스토리지(T-272 · 11-21) · 보안 —
/// 다이어그램·Service Broker는 생략(D-247).
fn ssms_db_children(db: &str, depth: usize) -> Vec<Node> {
    vec![
        folder_node(Some(db), ObjectKind::Table, depth),
        folder_node(Some(db), ObjectKind::View, depth),
        group_node(Some(db), GroupKind::ExternalResources, depth),
        folder_node(Some(db), ObjectKind::Synonym, depth),
        group_node(Some(db), GroupKind::Programmability, depth),
        group_node(Some(db), GroupKind::Storage, depth),
        group_node(Some(db), GroupKind::Security, depth),
    ]
}

/// ★ SSMS 묶음 폴더의 자식(101 §2 · 순수) — 서버 왕복 0.
fn ssms_group_children(db: Option<&str>, group: GroupKind, depth: usize) -> Vec<Node> {
    match group {
        GroupKind::ExternalResources => vec![folder_node(db, ObjectKind::ExternalTable, depth)],
        GroupKind::Programmability => vec![
            folder_node(db, ObjectKind::Procedure, depth),
            folder_node(db, ObjectKind::Function, depth),
            folder_node(db, ObjectKind::SchemaTrigger, depth),
            folder_node(db, ObjectKind::Type, depth),
            folder_node(db, ObjectKind::Sequence, depth),
        ],
        GroupKind::Storage => vec![
            folder_node(db, ObjectKind::Filegroup, depth),
            folder_node(db, ObjectKind::PartitionScheme, depth),
            folder_node(db, ObjectKind::PartitionFunction, depth),
        ],
        GroupKind::Security => vec![
            folder_node(db, ObjectKind::DbUser, depth),
            folder_node(db, ObjectKind::DbRole, depth),
            folder_node(db, ObjectKind::Schema, depth),
        ],
        // ★ 서버 개체(10-01 ㉖ · SSMS 순서) = 백업 디바이스 · 엔드포인트 · 연결된 서버 · 트리거 / 서버 보안 = 로그인 · 서버 역할 · 자격 증명 · 암호화 공급자 · 감사 · 서버 감사 사양.
        GroupKind::ServerObjects => vec![
            folder_node(None, ObjectKind::BackupDevice, depth),
            folder_node(None, ObjectKind::Endpoint, depth),
            folder_node(None, ObjectKind::LinkedServer, depth),
            folder_node(None, ObjectKind::ServerTrigger, depth),
            // ★ 데이터베이스 스냅샷(T-272 · 사용자 11-21 · 목록만 — SSMS는 데이터베이스 아래지만 이 트리의 서버 수준 폴더 자리는 여기).
            folder_node(None, ObjectKind::DbSnapshot, depth),
        ],
        GroupKind::ServerSecurity => vec![
            folder_node(None, ObjectKind::Login, depth),
            folder_node(None, ObjectKind::ServerRole, depth),
            folder_node(None, ObjectKind::Credential, depth),
            folder_node(None, ObjectKind::CryptoProvider, depth),
            folder_node(None, ObjectKind::ServerAudit, depth),
            folder_node(None, ObjectKind::AuditSpec, depth),
        ],
        GroupKind::Databases | GroupKind::SystemDbs => Vec::new(),
    }
}

/// ★ 탐색기에서 객체 찾기 대상(10-01 ㉗ · Ctrl 링크 우클릭 ▸ "객체 탐색기에서 보기"): 스키마·종류·이름 + 멤버(패키지 프로시저/함수 ·
///   컬럼) · SQL Server는 DB(없으면 현재 DB). 찾기는 단계 기계(`step_reveal`) — 폴더 읽기가 비동기라 응답마다 한 단계씩 나아간다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RevealTarget {
    pub db: Option<String>,
    pub schema: String,
    pub kind: ObjectKind,
    pub name: String,
    pub member: Option<String>,
}

fn db_node(name: &str, depth: usize) -> Node {
    Node {
        kind: NodeKind::Database(name.to_string()),
        depth,
        children: Vec::new(),
        expanded: false,
        expandable: true,
        state: LoadState::Idle,
    }
}

/// ★ 데이터베이스 목록 → (사용자 DB 노드들, 시스템 DB 노드들)(101 §2 · D-251 · 순수) — `extra == "SYSTEM"` = database_id ≤ 4.
fn ssms_split_dbs(list: &[ObjectInfo], depth: usize) -> (Vec<Node>, Vec<Node>) {
    let mut user = Vec::new();
    let mut sys = Vec::new();
    for o in list {
        if o.extra == "SYSTEM" {
            sys.push(db_node(&o.name, depth + 1));
        } else {
            user.push(db_node(&o.name, depth));
        }
    }
    (user, sys)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadState {
    Idle,
    Loading,
    Loaded,
    /// ★ 부분(84 §3): 검색 인덱스가 올린 일치 객체만 든 폴더 — 전체 목록은 순차 완성 큐가(또는 사용자가 펼치면) 채운다.
    Partial,
    /// 오류 — 글은 [`Explorer::err_text`] 에(노드를 작게 · T-184 S2).
    Error,
}

/// 급한 세션으로 보낸 버킷 요청 하나(T-594) — 실패하면 배경 세션으로 넘길 때 쓴다.
struct UrgentBucket {
    gen: u64,
    /// 질의에 쓰는 스키마 · DB(버킷 열쇠와 다를 수 있다 = SQL Server `DB.스키마`).
    sc: String,
    db: Option<String>,
    /// 배경 세션에도 이미 줄 서 있는가(승격) — 그러면 넘기지 않고 그 답을 기다린다.
    queued: bool,
}

/// ★ 검색 인덱스 설정 한 벌(`explorer.search_index` · `explorer.index_max` · `explorer.index_hits_max` · 84 §5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct IndexCfg {
    pub on: bool,
    /// 스키마 하나의 인덱스 상한(0 = 무제한).
    pub max: usize,
    /// 한 필터에 트리로 올리는 일치 상한.
    pub hits_max: usize,
    /// ★ L1 접속 직후 채움(85 §2): 검색이 없어도 스키마 하나씩 이름 인덱스를 채운다(백그라운드 메타 세션 · 다 읽으면 0).
    pub prefetch: bool,
    /// L1 스키마 사이 간격(ms).
    pub idle_ms: u64,
    /// ★ L2 워머(85 §3): 현재 스키마 관계의 컬럼을 뒤에서 미리 읽는 상한(0 = 끔) · 간격(ms).
    pub warm_columns_max: usize,
    pub warm_idle_ms: u64,
    /// ★ L3 회수(85 §4): 상세 상한 · 상세 TTL(s) · 현재 스키마 밖 컬럼 TTL(s) — 0 = 끔.
    pub detail_max: usize,
    pub detail_ttl_secs: u64,
    pub cols_ttl_secs: u64,
    /// ★ L1 디스크 캐시(85 §9 · `meta.disk_cache`): 접속마다 이름 층을 파일에 남기고 다음 실행 첫 검색·완성을 즉시.
    pub disk_cache: bool,
    /// ★ L2 코멘트 워머(86 §5 · `meta.warm_comments`): 관계 폴더를 읽은 스키마의 테이블·컬럼 코멘트를 뒤에서 채운다.
    pub warm_comments: bool,
    /// ★ 설명 포함 검색(`explorer.search_desc` · 사용자 10-15 · 127차): 객체 필터가 이름뿐 아니라 **객체 설명(코멘트 · Oracle `ALL_TAB_COMMENTS`)**도
    ///   본다 — 필터 틀 오른쪽 "Include Description" 토글과 같은 값(기본 끔). 켜면 검색 중인 모든 스키마의 코멘트를 `warm_comments`와 무관하게 읽는다.
    pub search_desc: bool,
    /// ★ 검색 범위(`explorer.search_scope` · 사용자 10-15 · 기본 전체): 거짓 = 전체 DBMS(모든 스키마 · SQL Server = 모든 DB) · 참 = 현재 스키마/DB만.
    pub scope_current: bool,
}

impl Default for IndexCfg {
    fn default() -> Self {
        Self {
            on: true,
            max: 200_000,
            hits_max: 2000,
            prefetch: true,
            idle_ms: 250,
            warm_columns_max: 200,
            warm_idle_ms: 300,
            detail_max: 64,
            detail_ttl_secs: 300,
            cols_ttl_secs: 600,
            disk_cache: true,
            warm_comments: true,
            search_desc: false,
            scope_current: false,
        }
    }
}

/// 트리 바이트 진단 한 벌(T-184 S0 · [`Explorer::tree_stat`]) — 바이트는 전부 대략(문자열 = 용량 · 할당자 머리 제외).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TreeStat {
    /// 살아 있는(뿌리에서 닿는) 노드 수.
    pub live: usize,
    /// 떼어 낸(어느 `children` 에도 없는) 노드 수.
    pub detached: usize,
    /// 노드 배열(`size_of::<Node>() × 용량`) + `children` 배열.
    pub node_bytes: usize,
    /// 살아 있는 노드의 문자열 힙(주인 사본 제외).
    pub str_live: usize,
    /// 떼어 낸 노드의 문자열 힙(주인 사본 포함).
    pub str_detached: usize,
    /// 살아 있는 `Sub` 노드가 든 주인(`ObjectInfo`) 사본.
    pub owner_copies: usize,
    /// 소문자 라벨 사본(`lower_labels`).
    pub lower: usize,
}

impl TreeStat {
    pub(crate) fn add(&mut self, o: &TreeStat) {
        self.live += o.live;
        self.detached += o.detached;
        self.node_bytes += o.node_bytes;
        self.str_live += o.str_live;
        self.str_detached += o.str_detached;
        self.owner_copies += o.owner_copies;
        self.lower += o.lower;
    }

    /// 트리 합(바이트).
    pub(crate) fn total(&self) -> usize {
        self.node_bytes + self.str_live + self.str_detached + self.owner_copies + self.lower
    }

    /// `mem.dump` 줄들.
    pub(crate) fn dump(&self) -> String {
        format!(
            "Tree={}\nTreeNodes={}\nTreeNodeBytes={}\nTreeStrings={}\nTreeDetachedNodes={}\nTreeDetached={}\nTreeOwnerCopies={}\nTreeLower={}\nTreeNodeSize={}\n",
            self.total(),
            self.live,
            self.node_bytes,
            self.str_live,
            self.detached,
            self.str_detached,
            self.owner_copies,
            self.lower,
            std::mem::size_of::<Slot>(),
        )
    }
}

#[derive(Clone, Debug)]
struct Node {
    kind: NodeKind,
    depth: usize,
    children: Vec<usize>,
    expanded: bool,
    expandable: bool,
    state: LoadState,
}

/// ★ 트리 노드 끌기(사용자 10-15 "객체 탐색기 객체 DnD" · 결과 열 머리 끌기 121차와 같은 모양): 누른 노드 · 누른 점 · 지금 커서 ·
/// 문턱(4 px)을 넘어 **끌기**가 되었는가. 칩(커서 옆 이름 · Shift = 전체 이름)은 호스트가 팝업 층에 그린다(`dragchip`) · 놓기는
/// 호스트(`app/input.rs` 이름 끌기 블록 = 편집기 캐럿 선 · 필터/찾기 상자 · 조건 바).
#[derive(Clone, Copy, Debug)]
struct TreeDrag {
    node: usize,
    press: Point,
    cur: Point,
    active: bool,
}

/// 탐색기 타입어헤드 설정 한 벌(`explorer.typeahead*` · 호스트가 만들어 전 칸에 준다).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct TypeAheadCfg {
    pub enabled: bool,
    pub timeout_ms: u64,
    pub filter: nexa_ctl::TypeAheadFilter,
    pub pos: nexa_ctl::HudPos,
}

impl Default for TypeAheadCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            timeout_ms: nexa_ctl::TYPEAHEAD_TIMEOUT_MS,
            filter: nexa_ctl::TypeAheadFilter::default(),
            pos: nexa_ctl::HudPos::BottomLeft,
        }
    }
}

/// 메타 스레드에 보내는 요청(`gen` = 접속 세대 · 옛 세대의 응답은 버린다).
enum Req {
    Open {
        gen: u64,
        spec: ConnectSpec,
        /// 비밀번호가 **일회성**(입력 창으로 받은 것)이다 — 접속에만 쓰고 지운다 · 유휴 재개용으로 기억하지 않는다.
        once: bool,
    },
    Close,
    /// 메타 세션만 닫는다(유휴 회수 · docs/52 §2-2) — 스펙은 기억해 두었다가 **다음 요청 때 조용히 다시 연다**.
    Suspend,
    /// ★ L0 네트워크 신호(docs/107 ⑤): 다음 카탈로그 요청은 판정부터(`MetaGuard.suspect`) · 성공하면 복귀(의심 해소)를 알린다.
    NetChanged,
    /// ★ 백그라운드 메타 스레드용(09-24): 세션을 **열지 않고** 재개 스펙·세대만 기억한다 — 첫 요청이 올 때 연다(연결 +1은
    ///   미리 읽기/선적재가 실제로 있을 때만 · 26 §8).
    Prepare {
        gen: u64,
        spec: ConnectSpec,
    },
    Schemas {
        gen: u64,
        node: usize,
        opts: SchemaOpts,
    },
    Objects {
        gen: u64,
        node: usize,
        schema: String,
        kind: ObjectKind,
        /// ★ 다른 DB(101 · SQL Server Databases 층 · None = 연결의 현재 DB) — 메타 세션이 `USE`로 따라간다.
        db: Option<String>,
    },
    /// ★ 데이터베이스 목록(101 §2 · `sys.databases` · 루트 아래 Databases 층).
    Databases {
        gen: u64,
        node: usize,
    },
    /// ★ 세션의 현재 DB가 바뀌었다(`USE` · 101 §3): 메타 세션의 기준 DB — 다음 요청부터 그 DB로.
    UseDb {
        gen: u64,
        db: String,
        /// DB 전환 세대(`Explorer::db_epoch`) — 바뀌면 스레드가 줄 선 저장소 요청(옛 DB 것)을 버리고 응답 표식을 올린다.
        epoch: u32,
    },
    /// ★ 객체 용량(사용자 09-30) — 한 스키마·종류의 객체별 바이트(백그라운드 메타 세션 · 폴더가 읽힐 때 한 번).
    Sizes {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        /// SSMS 트리(㉕-c): 그 DB로 `USE`한 뒤 전 스키마(`schema` 빈 값) — 키는 `DB.스키마`.
        db: Option<String>,
    },
    /// ★ 객체 **하나**의 용량(사용자 11-19 "CTAS 뒤 용량이 바로 안 보인다"): 방금 만든 객체만 이름으로 읽는다 — 스키마 전체
    ///   조회(`Sizes`)는 느리고 백그라운드 큐 뒤라 늦다. 급한 메타 세션으로 보낸다(질의 하나 · 세그먼트 이름 조건).
    SizeOne {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        name: String,
    },
    /// ★ 데이터베이스 용량(사용자 10-01 ㉕ · SQL Server Databases 층) — 서버의 DB 전부 한 번(데이터·로그 파일 바이트).
    DbSizes {
        gen: u64,
    },
    /// ★ 이름 인덱스(84 §2) — 스키마 하나의 (종류, 이름) 전부 · 검색 중일 때만 · 한 번에 하나.
    Index {
        gen: u64,
        schema: String,
        max: usize,
        /// SSMS 골격(101 · 10-15) = **현재 DB**(기준 DB가 master인 로그인은 객체가 다른 DB에 있다) · 그 밖 None = 기준 DB.
        db: Option<String>,
    },
    /// ★ 검색 매칭을 스레드로(85 §6 · 사용자 09-25 "검색과 애니메이션이 엮이지 않게 상태만 교환"): 백그라운드 메타 스레드가 자기가 읽은
    /// L1 이름 사본에 대해 판정하고 일치만 `Resp::Hits`로 — UI 스레드는 스캔 0 · 노드 삽입만.
    Search {
        gen: u64,
        rev: u64,
        matcher: crate::filterbar::Matcher,
        limit: usize,
        /// 설명(코멘트)도 판정 대상(10-15 · `IndexCfg::search_desc`).
        desc: bool,
        /// 검색 범위(10-15 · `explorer.search_scope`): Some(단위 열쇠들) = 그 단위만 · None = 전부.
        scope: Option<Vec<String>>,
    },
    SearchStop {
        gen: u64,
    },
    /// ★ 오프라인 칸의 검색(T-209 구멍 2 · 12-29): `go_offline` 이 새로 띄운 스레드에 세대를 알리고 **검색 전용**으로 돌린다 —
    /// 이 뒤로는 이름 심기 · 검색 판정만 받고(질의 0) 그 밖의 요청은 버린다(종전처럼 · 세션이 없다). `Open`/`Prepare` 가 푼다.
    Offline {
        gen: u64,
    },
    /// 디스크 캐시의 이름을 스레드 사본에 심는다(85 §9 · 서버가 이미 준 스키마는 건너뜀).
    NamesSeed {
        gen: u64,
        schema: String,
        list: Vec<nsql_catalog::NameEntry>,
    },
    /// 트리가 읽은 전체 목록으로 스레드의 이름 사본을 맞춘다(84 §6 · 인덱스와 트리가 어긋나지 않게).
    NamesUpdate {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        names: Vec<String>,
    },
    Columns {
        gen: u64,
        node: usize,
        schema: String,
        table: String,
        db: Option<String>,
    },
    /// 하위 폴더의 잎(제약·인덱스·트리거·인자 … · 83 §1) — `nsql_catalog::sub_items`.
    SubItems {
        gen: u64,
        node: usize,
        owner: ObjectInfo,
        sub: SubKind,
    },
    /// Generate SQL(83 §3) — `nsql_catalog::generate`.
    GenSql {
        gen: u64,
        spec: GenSpec,
    },
    /// 객체 상세(86) — `nsql_catalog::object_details`(급한 세션 · 사용자가 보고 있다).
    Details {
        gen: u64,
        owner: ObjectInfo,
        /// 컬럼 상세면 그 컬럼(코멘트 질의 1).
        col: Option<ColumnInfo>,
        opts: GenOpts,
    },
    /// ★ 테이블·컬럼 코멘트 한 번에(86 §4 · 사용자 09-25 "컬럼 설명을 이미 알면 바로") — 패널이 테이블 단위로 캐시 · 값은 그대로(NULL/공백).
    Comments {
        gen: u64,
        owner: ObjectInfo,
    },
    /// ★ 스키마 전체 코멘트(86 §5 · L2 워머 · 백그라운드 세션 · 질의 2) → 메타 저장소 `set_schema_comments`.
    SchemaComments {
        gen: u64,
        schema: String,
        /// `Index`와 같은 규칙(현재 DB).
        db: Option<String>,
    },
    /// 메타 저장소용 컬럼(자동 완성 즉시 채움 · docs/47 §4 · 트리 노드 없이).
    ColumnsMeta {
        gen: u64,
        schema: String,
        table: String,
        /// 팝업이 지금 기다리는 대상(참)은 큐 맨 앞 · 선적재(거짓)는 뒤(09-23).
        urgent: bool,
        /// 메타 저장 열쇠(스키마 버킷 · 이름) — 사전 객체(`ALL_TABLES` · `sys.tables`)는 DB 소유 스키마로 읽고 `$dict`에 저장(09-24).
        key: (String, String),
        /// 패키지면 컬럼 대신 멤버(`nsql_catalog::package_members` · 09-24).
        pkg: bool,
        /// 다른 DB(⑭ · SQL Server · 열쇠 `key.0`이 `DB.스키마`).
        db: Option<String>,
    },
    /// 자동 완성 즉시 채움 — 스키마 한 종류의 객체 목록(트리 노드 없이 · 09-23 사용자 "`스키마.` 입력 시 그 시점에 캐싱").
    /// ★ `db`(10-01 ⑭ · SQL Server 다른 DB) = 메타 세션이 `USE`로 따라간 뒤 `schema`를 읽는다 · 메타 버킷 열쇠는 `key`(`DB.스키마` 복합).
    ObjectsMeta {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        db: Option<String>,
        key: String,
    },
    /// 권한 반영 사전 뷰(`nsql_catalog::dictionary_part` · 접속당 한 번 · 조각 = 뷰 / 패키지 따로 · T-595).
    DictMeta {
        gen: u64,
        part: nsql_catalog::DictPart,
    },
    /// 테이블 상세(제약·인덱스 — 완성 상세 카드 · 09-24 · 급한 세션).
    DetailMeta {
        gen: u64,
        schema: String,
        table: String,
    },
    /// ★ 테이블 구조 편집기(119 · 11-27)의 읽기 한 묶음: 컬럼 + 제약/인덱스/코멘트 + 위험 검사 질의(`checks` = `COUNT(*)`들).
    TableEdit {
        gen: u64,
        schema: String,
        table: String,
        checks: Vec<String>,
        /// 무엇을 읽는가(132 — 시퀀스 속성 · 뷰 · 그릇은 같은 `TableEditData`).
        kind: nsql_ddl::EditKind,
    },
    /// ★ 루틴 인자(T-317 · `EXEC proc |` 완성) — 백그라운드 세션 · 카탈로그 `sub_items(Arguments)`.
    Args {
        gen: u64,
        id: nsql_run::meta::ObjId,
        owner: ObjectInfo,
    },
    Source {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        name: String,
        title: String,
        /// 탭 출처(객체 이름 그대로 · 종류 = 연 종류 · 서버는 `ExplorerSet`이 채운다 · 09-30).
        origin: ObjectOrigin,
        /// 머리 줄 스키마 한정(설정 `explorer.source_schema`).
        qualify: bool,
        /// 다른 DB의 객체(101).
        db: Option<String>,
        /// ★ 요청 표식(T-513 · 0 = 보통 열기): 호스트가 "이 응답은 탭을 열지 말고 나에게"로 건 요청에 싣는다 — 응답·실패가
        ///   그대로 들고 돌아온다(이름·시간으로 추측하지 않는다).
        token: u64,
    },
    /// 라이브 로그 폴링(T-71) — 메타 세션으로 V$SESSION 또는 로그 테이블을 읽는다.
    Live {
        gen: u64,
        req: LiveReq,
    },
    /// 실행 감시(docs/134) — 편집기 세션 `sess`의 실행 `run`이 서버에서 아직 도는가.
    RunWatch {
        gen: u64,
        sess: u64,
        run: u64,
        key: crate::app::runwatch::WatchKey,
    },
    /// 막힘 감지(docs/56 L3) — 편집기 세션(`sid`) 때문에 기다리는 세션 목록을 메타 세션으로 읽는다.
    Blockers {
        gen: u64,
        sid: String,
    },
    /// 유휴 워터마크(docs/57 T2) — 스키마마다 1행 질의로 "마지막 DDL 시각·객체 수" 지문을 읽는다.
    Watermark {
        gen: u64,
        schemas: Vec<String>,
    },
}

/// 스키마의 변경 지문 질의(방언별 1행 · 지원하지 않으면 `None`). 값 자체는 뜻이 없고 **앞선 값과 다른가**만 본다.
pub(crate) fn watermark_sql(dialect: Dialect, schema: &str) -> Option<String> {
    let s = schema.replace('\'', "''");
    Some(match dialect {
        Dialect::Oracle => format!(
            "SELECT TO_CHAR(MAX(LAST_DDL_TIME),'YYYYMMDDHH24MISS')||':'||COUNT(*) FROM ALL_OBJECTS WHERE OWNER = '{s}'"
        ),
        Dialect::Mssql => format!(
            "SELECT ISNULL(CONVERT(varchar(33), MAX(modify_date), 126), '') + ':' + CAST(COUNT(*) AS varchar(20)) FROM sys.objects WHERE schema_id = SCHEMA_ID('{s}')"
        ),
        // PostgreSQL에는 DDL 시각이 없다 → 개수 · 최대 oid · 컬럼 수 합(ADD/DROP COLUMN) + 루틴 개수·최대 oid.
        Dialect::Postgres => format!(
            "SELECT (SELECT COUNT(*)::text||':'||COALESCE(MAX(c.oid::bigint),0)::text||':'||COALESCE(SUM(c.relnatts),0)::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = '{s}') || '/' || (SELECT COUNT(*)::text||':'||COALESCE(MAX(p.oid::bigint),0)::text FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = '{s}')"
        ),
        Dialect::Mysql => format!(
            "SELECT CONCAT(COUNT(*), ':', COALESCE(MAX(CREATE_TIME), '')) FROM information_schema.tables WHERE table_schema = '{s}'"
        ),
        Dialect::Sqlite => "PRAGMA schema_version".to_string(),
        // Db2(D-359): 표 수 + 마지막 ALTER 시각(SYSCAT.TABLES.alter_time).
        Dialect::Db2 => format!(
            "SELECT TRIM(CHAR(COUNT(*))) || ':' || COALESCE(VARCHAR_FORMAT(MAX(alter_time), 'YYYYMMDDHH24MISS'), '') FROM SYSCAT.TABLES WHERE tabschema = '{s}'"
        ),
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => return None,
    })
}

fn watermark_query(
    s: &mut dyn Session,
    schemas: &[String],
) -> Vec<(String, Result<String, String>)> {
    let d = s.dialect();
    schemas
        .iter()
        .filter_map(|schema| {
            let sql = watermark_sql(d, schema)?;
            let r = s
                .execute(&nsql_core::ExecRequest {
                    sql,
                    params: vec![],
                })
                .map(|r| {
                    r.result_sets
                        .into_iter()
                        .next()
                        .and_then(|rs| {
                            rs.rows
                                .first()
                                .and_then(|row| row.first().map(|v| v.display()))
                        })
                        .unwrap_or_default()
                })
                .map_err(|e| e.message);
            Some((schema.clone(), r))
        })
        .collect()
}

/// 막힘 감지 결과 — (편집기 세션 id, 기다리는 세션 설명들 또는 오류).
pub(crate) type BlockersResult = (String, Result<Vec<String>, String>);

/// 라이브 폴링 결과 — (줄들, 마지막 시각).
// ★ 라이브 모니터 형·폴링 문장은 nsql-run 부품으로(T-71 2차 · 11-04 · CLI `--live`와 공용 · docs/32 §2).
pub(crate) use nsql_run::live::{LiveReq, LiveResult};

/// docs/56 L3 — "세션 `sid`가 쥔 잠금 때문에 기다리는 세션"을 한 문장으로 읽는다(방언별 카탈로그 · 권한 없으면 오류 → 호스트가 기능을 끈다).
/// `sid`는 숫자만 받는다(문장에 그대로 들어간다). 결과 한 줄 = "세션 사용자 프로그램 대기초".
fn blockers_query(s: &mut dyn Session, sid: &str) -> Result<Vec<String>, String> {
    let Some(sql) = blockers_sql(s.dialect(), sid) else {
        return Ok(Vec::new());
    };
    let rs = s
        .execute(&nsql_core::ExecRequest {
            sql,
            params: vec![],
        })
        .map(|r| r.result_sets.into_iter().next().unwrap_or_default())
        .map_err(|e| e.message)?;
    Ok(rs
        .rows
        .iter()
        .filter_map(|row| row.first())
        .map(|v| v.display().split_whitespace().collect::<Vec<_>>().join(" "))
        .collect())
}

/// 방언별 막힘 질의(지원하지 않는 방언 · 숫자가 아닌 id = `None`).
pub(crate) fn blockers_sql(dialect: Dialect, sid: &str) -> Option<String> {
    let sid = sid.trim();
    if sid.is_empty() || !sid.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(match dialect {
        Dialect::Oracle => format!(
            "SELECT sid || ' ' || NVL(username, '?') || ' ' || NVL(program, '') || ' ' || seconds_in_wait || 's' FROM v$session WHERE blocking_session = {sid}"
        ),
        Dialect::Postgres => format!(
            "SELECT pid || ' ' || COALESCE(usename, '?') || ' ' || COALESCE(application_name, '') || ' ' || COALESCE(EXTRACT(EPOCH FROM (now() - query_start))::int, 0) || 's' FROM pg_stat_activity WHERE {sid} = ANY(pg_blocking_pids(pid))"
        ),
        Dialect::Mssql => format!(
            "SELECT CAST(r.session_id AS varchar(10)) + ' ' + ISNULL(s.login_name, '?') + ' ' + ISNULL(s.program_name, '') + ' ' + CAST(r.wait_time / 1000 AS varchar(12)) + 's' FROM sys.dm_exec_requests r JOIN sys.dm_exec_sessions s ON s.session_id = r.session_id WHERE r.blocking_session_id = {sid}"
        ),
        Dialect::Mysql => format!(
            "SELECT CONCAT(waiting_pid, ' ', wait_age_secs, 's') FROM sys.innodb_lock_waits WHERE blocking_pid = {sid}"
        ),
        // Db2 = MON_GET_APPL_LOCKWAIT + MON_GET_CONNECTION(10-26 · nsql-catalog `DB2_BLOCKERS_SQL` · 권한 없으면 −551 = 기존 규칙대로 끔).
        Dialect::Db2 => nsql_catalog::DB2_BLOCKERS_SQL.replace("{sid}", sid),
        Dialect::Sqlite
        | Dialect::Odbc
        | Dialect::Duckdb
        | Dialect::Clickhouse
        | Dialect::Access => return None,
    })
}

enum Resp {
    /// ★ 메타 세션 생존 판정 결과(docs/107 ① · T-313): 끊김 확정(`alive=false` · 사유) / 복귀. 끝점 = `host:port`.
    Health {
        gen: u64,
        alive: bool,
        ep: String,
        reason: String,
    },
    Opened {
        gen: u64,
        /// (방언 · 설명 · ★ 서버 정보 101 = 버전·로그인·현재 DB).
        r: Result<(Dialect, String, nsql_catalog::ServerInfo), String>,
    },
    /// ★ 데이터베이스 목록(101 §2).
    Databases {
        gen: u64,
        node: usize,
        r: Result<Vec<ObjectInfo>, String>,
    },
    Schemas {
        gen: u64,
        node: usize,
        r: Result<Vec<String>, String>,
        /// 서버가 알려 준 현재 스키마(`nsql_catalog::current_schema` · 실패·빈 값 = None).
        current: Option<String>,
    },
    Objects {
        gen: u64,
        node: usize,
        r: Result<Vec<ObjectInfo>, String>,
    },
    /// 이름 인덱스 한 스키마 분(84 §2) — (항목, 잘림).
    Index {
        gen: u64,
        schema: String,
        /// 요청의 DB(SSMS DB 단위 = 스키마 "" + DB · 단위 열쇠 `index_key`).
        db: Option<String>,
        r: Result<(Vec<nsql_catalog::NameEntry>, bool), String>,
    },
    /// 객체 용량 한 스키마·종류 분(사용자 09-30).
    Sizes {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        db: Option<String>,
        r: Result<Vec<(String, u64)>, String>,
    },
    /// 객체 하나의 용량(`None` = 세그먼트 없음 · 조회 실패).
    SizeOne {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        name: String,
        bytes: Option<u64>,
    },
    /// 데이터베이스 용량 전부(이름, 데이터, 로그 · 사용자 10-01 ㉕).
    DbSizes {
        gen: u64,
        r: Result<Vec<(String, u64, u64)>, String>,
    },
    /// 검색 일치(스레드 판정 · `rev` = 보낸 검색어 세대 · 스키마 하나 분 또는 전부).
    Hits {
        gen: u64,
        rev: u64,
        hits: Vec<Hit>,
    },
    Columns {
        gen: u64,
        node: usize,
        r: Result<Vec<ColumnInfo>, String>,
    },
    /// 하위 폴더의 잎 목록(83 §1).
    SubItems {
        gen: u64,
        node: usize,
        r: Result<Vec<SubItem>, String>,
    },
    GenSql {
        gen: u64,
        spec: GenSpec,
        r: Result<String, String>,
    },
    Details {
        gen: u64,
        owner: ObjectInfo,
        col: Option<ColumnInfo>,
        r: Result<Vec<nsql_catalog::DetailSection>, String>,
    },
    /// ★ DB 전환 세대를 실은 저장소 응답([`stamp_db`]) — `epoch` 이 지금과 다르면 버린다.
    InDb {
        epoch: u32,
        inner: Box<Resp>,
    },
    Comments {
        gen: u64,
        owner: ObjectInfo,
        table: Option<String>,
        cols: Vec<(String, Option<String>)>,
    },
    SchemaComments {
        gen: u64,
        schema: String,
        db: Option<String>,
        tables: Vec<(String, Option<String>)>,
        cols: Vec<(String, String, Option<String>)>,
    },
    ColumnsMeta {
        gen: u64,
        schema: String,
        table: String,
        r: Result<Vec<ColumnInfo>, String>,
        key: (String, String),
    },
    ObjectsMeta {
        gen: u64,
        schema: String,
        kind: ObjectKind,
        r: Result<Vec<ObjectInfo>, String>,
    },
    DictMeta {
        gen: u64,
        part: nsql_catalog::DictPart,
        r: Result<Vec<ObjectInfo>, String>,
    },
    DetailMeta {
        gen: u64,
        schema: String,
        table: String,
        r: Result<nsql_catalog::TableDetail, String>,
    },
    TableEdit {
        gen: u64,
        schema: String,
        table: String,
        r: Result<nsql_catalog::TableEditData, String>,
    },
    /// 루틴 인자(T-317): (이름, 부가) 목록.
    Args {
        gen: u64,
        id: nsql_run::meta::ObjId,
        r: Result<Vec<(String, String)>, String>,
    },
    Source {
        gen: u64,
        title: String,
        r: Result<String, String>,
        origin: ObjectOrigin,
        /// ★ 객체가 속한 DB(SQL Server/MySQL 트리 · 요청의 `db` 그대로) — 호스트가 소스 탭의 작업 단위를 이 DB로 심는다(사용자 10-08
        ///   "PLANDB_MS 프로시저를 열면 탭이 master" · T-312는 행 조회 탭만이었다).
        db: Option<String>,
        /// 요청의 표식 그대로(T-513 · 0 = 보통 열기).
        token: u64,
    },
    Live {
        gen: u64,
        r: LiveResult,
    },
    Blockers {
        gen: u64,
        r: BlockersResult,
    },
    RunWatch {
        gen: u64,
        r: crate::app::runwatch::WatchResult,
    },
    Watermark {
        gen: u64,
        r: Vec<(String, Result<String, String>)>,
    },
}

/// 호스트가 처리할 요청.
/// ★ 객체 상세 패널의 대상(docs/86 · T-223): 트리 선택에서 뽑는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DetailTarget {
    Object(ObjectInfo),
    Column {
        owner: ObjectInfo,
        col: ColumnInfo,
    },
    Item {
        owner: ObjectInfo,
        sub: SubKind,
        item: SubItem,
    },
    Schema(String),
}

impl DetailTarget {
    /// 다른 DB 의 객체(101 Databases 층 · `db` 가 있다)는 열쇠 끝에 DB 를 붙인다(T-275 D1.d) — 종전엔 두 DB 의 같은 이름이
    /// 한 열쇠였다. 끝에 붙이므로 무효화 판정(`l3_key_hit` = 앞부분 `스키마.이름`)은 그대로다.
    fn db_tail(&self) -> String {
        let db = match self {
            DetailTarget::Object(o) => &o.db,
            DetailTarget::Column { owner, .. } | DetailTarget::Item { owner, .. } => &owner.db,
            DetailTarget::Schema(_) => return String::new(),
        };
        if !db.is_empty() {
            format!("@{}", db.to_lowercase())
        } else {
            String::new()
        }
    }

    /// 같은 대상 판정용 열쇠.
    pub(crate) fn key(&self) -> String {
        let head = match self {
            DetailTarget::Object(o) => format!("o:{}.{}:{:?}", o.schema, o.name, o.kind),
            DetailTarget::Column { owner, col } => {
                format!("c:{}.{}.{}", owner.schema, owner.name, col.name)
            }
            DetailTarget::Item { owner, sub, item } => {
                format!("i:{}.{}:{:?}:{}", owner.schema, owner.name, sub, item.name)
            }
            DetailTarget::Schema(s) => return format!("s:{s}"),
        };
        head + &self.db_tail()
    }
}

// 상세 캐시 항목·열쇠 판정은 218차에 `nsql_run::meta::{L3Cache, l3_key_hit}`로 이관(T-227 · 86 §5 L3).

/// 섹션들의 대략 바이트(메모리 창 집계 · L3Cache bytes).
fn detail_bytes(secs: &[DetailSection]) -> usize {
    secs.iter()
        .map(|s| {
            s.rows
                .iter()
                .map(|r| r.iter().map(String::len).sum::<usize>() + 24)
                .sum::<usize>()
                + s.text.as_ref().map_or(0, String::len)
                + 64
        })
        .sum()
}

/// ★ 소스 열기 탭의 **출처**(09-30 · 사용자 "객체 소스 탭 F5 = 객체 단위 실행"): 어느 서버의 어떤 객체를 연 탭인지 —
/// F5는 본문을 나누지 않고 한 단위로 보내고, 탭은 그 서버의 세션에 묶인다(활성 공유 세션이 다른 서버여도).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ObjectOrigin {
    pub schema: String,
    pub name: String,
    /// 연 종류(패키지 **본문**은 `PackageBody`).
    pub kind: ObjectKind,
    /// 객체의 DB(T-600 · SQL Server 처럼 한 연결에 DB 가 여럿일 때 같은 스키마 · 이름을 가른다) — 객체가 제 DB 를 모르면
    /// 연 때의 칸 현재 DB · 그것도 없으면 빈 글. 저장되지 않는다(북마크 열쇠에는 넣지 않음).
    pub db: String,
    /// 카탈로그의 접속 스펙(`ExplorerSet`이 채운다 · 없으면 활성 세션).
    pub server: Option<ConnectSpec>,
}

impl ObjectOrigin {
    /// `PROCEDURE APPDB.SP_X` 꼴(메시지 · 상태줄).
    pub(crate) fn label(&self) -> (String, String) {
        (
            self.kind.code().to_ascii_uppercase(),
            format!("{}.{}", self.schema, self.name),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExplorerAction {
    /// ★ 필터 틀 "Include Description" 토글(10-15) — 호스트가 설정 `explorer.search_desc`를 뒤집는다(프로젝트 탐색기 숨김 토글과 같은 길).
    ToggleDescSearch,
    /// 필터 틀 "보이는 서버만" 토글(T-209) — 호스트가 설정 `explorer.filter_scope`(all ↔ shown)를 뒤집는다.
    ToggleFilterScope,
    /// 새 편집기 탭에 텍스트(SELECT 템플릿 · 소스).
    OpenSql {
        title: String,
        text: String,
        /// 객체 소스 탭이면 출처(SELECT 템플릿은 `None`).
        origin: Option<ObjectOrigin>,
        /// ★ 표가 속한 데이터베이스(SQL Server/MySQL 트리 · `db_of` · None = 연결 현재 DB) — 호스트가 새 탭의 작업 단위를 이 DB로 심는다
        ///   (사용자 10-08 "행 조회 탭이 접속 기본 DB(master)에 머물러 실행되지 않음").
        db: Option<String>,
        /// 이 칸의 서버(`ExplorerSet`이 채운다) — SELECT 템플릿 탭도 소스 탭처럼 **그 서버 세션에 묶은 뒤** DB를 심는다(활성 세션이 다른 서버일 때).
        server: Option<ConnectSpec>,
        /// 소스 조회 서버 왕복(ms · 요청→응답 · SELECT 템플릿 = 0) — 상태줄 "소스 열림(서버 N ms)"(협업 10-16: 편집기 적재 0 ms를 왕복으로 읽힘).
        took_ms: u128,
        /// ★ 요청 표식(T-513 · 0 = 보통 열기 → 탭) — 0이 아니면 호스트가 건 요청의 답이다(탭을 열지 않고 그 요청의 주인에게).
        token: u64,
    },
    /// 사용자가 알아야 하는 안내(상태줄 + 경고 토스트) — 예: 연결이 해제된 서버에서 새로 고침을 골랐다.
    Notice(String),
    /// ★ 소스 요청이 **실패로 끝났다**(응답이 오류 · 검토 11-23) — 호스트가 그 소스를 기다리던 상태(히스토리의 서버 변경 확인)를
    ///   접는다. 타임아웃 안내(`Fail`만 · 요청은 살아 있고 늦게 올 수 있다)와 구별하려고 따로 둔다. 값 = 그 요청의 표식
    ///   (T-513 · 0 = 보통 열기 · 호스트는 0을 무시) · 응답 오류 · 세대 바뀜 · 끊김·재결합으로 버려진 요청에서 나간다.
    SourceError(u64),
    /// ★ 사용자가 객체 소스를 **열려고 했다**(더블클릭 · 메뉴 "소스 열기"/"본문 열기" · T-514 · D-510) — 호스트가 같은 객체의 탭이
    ///   이미 있으면 그 탭으로 가고(서버에 묻지 않는다), 없으면 `ExplorerSet::request_source`로 요청을 되돌려 보낸다.
    WantSource {
        o: ObjectInfo,
        kind: ObjectKind,
        title: String,
        server: Option<ConnectSpec>,
    },
    /// ★ 실패 안내(docs/107 §5 · "상태줄 한 줄로 끝내지 않는다"): 제목 + 본문 → 오류 토스트 + 상태줄 + 로그 1줄.
    Fail {
        title: String,
        body: String,
    },
    /// ★ 서버 건강(docs/107 ①): 메타 세션이 끊김을 확정했거나(`alive=false`) 다시 닿았다. 호스트 = 토스트·로그 + 같은 끝점 세션 투영.
    Health {
        alive: bool,
        ep: String,
        reason: String,
    },
    /// 상태줄 한 줄.
    Status(String),
    /// 로그 창 한 줄(진단 · "탐색기에서 보기" 단계 ㉗-f).
    Log(String),
    /// ★ 서버 정보·현재 스키마가 도착/갱신됐다(101 · 10-01 ⑫) — 호스트는 세션 UI(툴바 작업 단위 등)를 다시 맞춘다.
    ServerInfo,
    /// 클립보드에 복사할 텍스트.
    Copy(String),
    /// 오프라인 서버를 탐색기에서 지운다(루트 우클릭 · `ExplorerSet`이 처리).
    RemoveServer,
    /// 루트 메뉴(09-19 연결 모델 · docs/54): 이 서버의 모든 세션 해제 / 다시 연결 / 이 연결로 새 탭 — 스펙은 `ExplorerSet`이 채운다.
    DisconnectServer(Option<ConnectSpec>),
    ConnectServer(Option<ConnectSpec>),
    NewTabHere(Option<ConnectSpec>),
    /// ★ 객체 상세(86 · T-223) — 상세 패널이 받는다.
    Details {
        owner: ObjectInfo,
        col: Option<ColumnInfo>,
        r: Result<Vec<nsql_catalog::DetailSection>, String>,
    },
    /// 테이블·컬럼 코멘트 그대로(86 §4) — 패널 캐시(NULL = None · 공백 = Some("")).
    /// `server` = 응답이 온 칸의 서버(`ExplorerSet::take_actions`가 채움 · 11-09) — 메타는 **그 칸**에 쓰고 패널 캐시는 그 서버 태그로.
    Comments {
        owner: ObjectInfo,
        table: Option<String>,
        cols: Vec<(String, Option<String>)>,
        server: Option<ConnectSpec>,
    },
    /// 스키마 코멘트가 메타에 들어왔다(86 §5) — 패널이 그 스키마 대상이면 메타에서 다시 읽는다.
    CommentsLoaded {
        schema: String,
    },
    /// ★ Generate SQL 결과(83 §3) → 호스트가 SQL Preview 모달을 연다(`server` = 이 칸의 서버 · `ExplorerSet`이 채운다).
    Preview {
        spec: GenSpec,
        r: Result<String, String>,
        server: Option<ConnectSpec>,
    },
    /// ★ 표 우클릭 ▸ Import Data…(89 §3-3 · 09-26) → 호스트가 파일 창 → Import 창(`server` = 이 칸의 서버 · `ExplorerSet`이 채운다).
    Import {
        owner: ObjectInfo,
        server: Option<ConnectSpec>,
    },
    /// ★ 127 §2-1 ②: 스키마 ▸ Import Data(new table)… — 파일로 새 표.
    ImportNew {
        schema: String,
        server: Option<ConnectSpec>,
    },
    /// ★ 객체 삭제 요청(10-01 · 탐색기 ▸ Delete… · 서버는 `ExplorerSet`이 채운다).
    DropObject {
        owner: ObjectInfo,
        server: Option<ConnectSpec>,
    },
    /// ★ 테이블 ▸ 구조 편집…(119 · 11-27 · 서버는 `ExplorerSet`이 채운다).
    EditTable {
        owner: ObjectInfo,
        server: Option<ConnectSpec>,
    },
    /// ★ Tables 폴더 ▸ 새 테이블…
    NewTable {
        schema: String,
        /// 그 폴더의 DB(SSMS 식 트리 · 빈 글 = 칸의 현재 DB) — 다른 DB 면 막는다(D-613 ①).
        db: String,
        server: Option<ConnectSpec>,
    },
    /// ★ Sequences 폴더 ▸ 새 시퀀스…(132 §5)
    NewSequence {
        schema: String,
        db: String,
        server: Option<ConnectSpec>,
    },
    /// ★ 구조 편집기가 청한 읽기의 답([`Req::TableEdit`]).
    TableEditData {
        schema: String,
        table: String,
        r: Result<nsql_catalog::TableEditData, String>,
        server: Option<ConnectSpec>,
    },
}

/// 틴트 아이콘 캐시 — `(종류, rgb)` → 이미지.
/// (종류 · 색 · **표시 크기 px**) → 미리 스케일한 아이콘(09-15 사전 스케일 캐시 — 매 프레임 bilinear 샘플링 제거).
type IconCache = HashMap<(IconKind, (u8, u8, u8), i32), Rc<IconImage>>;
/// 루트 브랜드 아이콘 캐시(이름 · 색 · 크기).
type BrandCache = HashMap<(&'static str, bool, dbms_icons::Src, i32), Rc<IconImage>>;

/// 아이콘 기본 크기 16×16(논리 px · 기본 글꼴 17px 기준) — 글꼴 크기에 비례해 스케일(사용자 09-15).
const ICON_BASE_PX: f32 = 16.0;
const ICON_REF_FONT_PX: f32 = 17.0;

const ROW_H: f32 = 22.0;
const INDENT: f32 = 14.0;
/// 더블클릭 판정 시간의 기본값 — 실제 값은 설정 `ui.dblclick_ms`(`set_dblclick_ms` · 다른 패널과 같은 키 · 11-23 종전엔 여기만 고정).
const DBLCLICK_MS: u128 = 500;

pub(crate) struct Explorer {
    nodes: Vec<Slot>,
    /// 오류 상태 노드의 글(노드 → 글 · [`LoadState::Error`]).
    err_text: HashMap<usize, String>,
    /// 부모에서 조립한 주인과 **다른** 주인을 받은 하위 폴더의 주인(노드 → 주인 · 평소 비어 있다 — 안전 그물).
    owner_over: HashMap<usize, Box<ObjectInfo>>,
    /// 떼어 낸 자리 수(`Kind::Tomb`) — 압축 판정([`Self::compact_due`]).
    tombs: usize,
    /// 노드 인덱스를 실은 요청(Schemas · Objects · Databases · Columns · SubItems) 가운데 아직 답이 안 온 수 — 0 일 때만 압축한다
    /// (답이 옛 인덱스를 들고 온다). 답 없이 버려진 요청이 있으면 0 으로 안 돌아온다 = 압축을 안 할 뿐(세대가 바뀌면 0).
    node_reqs: usize,
    bounds: Rect,
    scale: f32,
    scroll: i32,
    bars: ScrollBars,
    selected: Option<usize>,
    /// 선택 없음일 때의 캐럿 노드(빈 곳 클릭 · 테두리만 · 키 이동 시작점 · 사용자 09-23).
    caret: Option<usize>,
    hover: Option<usize>,
    /// 호버 행 = 1초에 걸쳐 서서히 진해짐(`IntentFade` Slow · 그리드·접속 목록과 같은 부품 · 사용자 09-15).
    hover_fade: IntentFade,
    tx: mpsc::Sender<Req>,
    /// 백그라운드 메타 스레드(미리 읽기·선적재 · 자기 세션 · 09-24).
    tx_bg: mpsc::Sender<Req>,
    rx: mpsc::Receiver<Resp>,
    /// 지금 메타 스레드 둘의 핸들(T-191) — 시험에서는 `Drop`이 채널을 닫고 끝나기를 기다린다. 다시 만들면 앞 것은 떼어 둔다
    /// (요청 채널이 닫혀 스스로 끝난다).
    meta_threads: Vec<std::thread::JoinHandle<()>>,
    /// UI 깨우기(메타 스레드를 교체할 때 다시 쓴다).
    wake: Arc<Mutex<Box<dyn Fn() + Send>>>,
    gen: u64,
    dialect: Option<Dialect>,
    conn_desc: String,
    /// 서버가 알려 준 현재 스키마(접속 뒤 · 트리 선택과 메타의 현재 스키마 판정에 먼저 쓴다).
    server_schema: Option<String>,
    /// 자동 완성이 `스키마.`로 읽어 온 버킷(트리가 펼친 것·현재 스키마·사전은 제외) — 열린 문서가 그 이름을 더 이상 쓰지 않으면
    /// 즉시 해제한다(`reclaim_intel_buckets` · 사용자 09-23 "미사용 판정 즉시 회수").
    intel_buckets: Vec<(String, ObjectKind)>,
    /// ★ 메타에 없는 객체의 컬럼 요청(이번 세션에 만든 테이블 = L1/디스크 캐시에 없음 · 사용자 09-26 `DEMO_JOB A.` 완성 안 됨):
    ///   그 스키마 관계 목록을 다시 읽은 뒤 다시 요청 · 같은 이름은 한 번만(없는 이름을 키마다 되묻지 않게).
    pending_cols: Vec<(String, String, bool)>,
    missing_cols: HashSet<String>,
    /// `intel.from_routines` — 자동 완성 채움에 함수·패키지·프로시저 버킷도(09-24).
    routines: bool,
    /// 접속 직후 현재 스키마·사전 미리 읽기(`intel.preload`).
    preload: bool,
    /// 루트 표시 = 프로필 이름(굵게) + 호스트:포트(흐리게 · docs/28 §1 · 사용자 09-15).
    profile_name: String,
    endpoint: String,
    /// ★ 묶음 모드(docs/54 §9 · 09-25): 같은 서버의 연결들이 한 헤더 아래 놓인다 — 루트 행 = **연결(DB · 계정)** 행 · 들여쓰기 +1.
    grouped: bool,
    /// ★ 이 칸의 연결과 같은 서버에 붙은 **전용 세션의 탭 제목**(사용자 10-12 · 설계 A) — 연결 행 'P' 칩 + "전용 · 탭".
    private_tabs: Vec<String>,
    /// ★ D-117(T-462 ② · 사용자 11-21): 이 연결을 쓰는 탭 수(공유 + 전용) — 2 이상이면 연결 행 흐린 글 끝에 `· N tabs`.
    tab_count: usize,
    /// 연결의 DB(서비스)·계정(묶음 모드 루트 행 라벨).
    conn_db: String,
    conn_user: String,
    /// ★ 이 메타 저장소에 읽어 넣은 계정들(T-264 S1 · `계정\u{1f}역할` 소문자 · 접속하면 그 계정 하나 · 자격 재결합마다 더함).
    /// 둘 이상이면 저장소가 누구의 눈으로 본 것인지 말할 수 없다 → 수집 계정 없음([`Self::collector`]).
    meta_users: Vec<String>,
    /// ★ 서버 정보(101 · 접속 직후 1회 · 헤더 `호스트:포트 (SQL Server 버전 - 로그인)`).
    server_info: nsql_catalog::ServerInfo,
    /// ★ 이 연결 세션의 **현재 DB**(101 §3 · 접속 직후 `DB_NAME()` · `USE` 뒤 호스트가 `set_current_db`) — DB 노드 "(현재)" · 메타 기준.
    current_db: Option<String>,
    /// ★ SQL Server 트리 = SSMS 골격(설정 `explorer.mssql_tree` · D-246) · 시스템 DB 폴더 표시(`explorer.mssql_system_dbs`).
    ssms: bool,
    show_system_dbs: bool,
    /// ★ 탐색기 검색창(docs/28 §7 · 09-25): 걸러진 노드 집합(None = 필터 없음) · 직접 일치 수 · 강조용 질의 낱말(소문자).
    filter_keep: Option<std::collections::HashSet<usize>>,
    filter_hits: usize,
    /// 필터에 **직접** 일치한 노드(T-209 · `refilter` 가 채운다) — 다음 일치로 가기가 거르기와 같은 판정을 쓰게
    /// (종전 = 라벨에 낱말이 들어 있는지만 다시 봐서 정규식 · 구조 질의 · 자모 · 설명 일치에서는 일치 행을 못 찾았다).
    filter_direct: HashSet<usize>,
    filter_tokens: Vec<String>,
    /// 보관한 판정기 — 자식이 생기거나 빠질 때마다 `refilter`(⑩ 09-25: 동기 생성 자식이 keep 집합에 없어 숨던 결함).
    filter: Option<crate::filterbar::Matcher>,
    /// 필터가 **대신 펼친** 노드(사용자가 펼친 적 없음) — 필터를 지우면 다시 접는다(사용자 09-25 "UI가 복잡해진다").
    filter_expanded: std::collections::HashSet<usize>,
    /// ★ 검색 일치 폴더 자동 펼침(`explorer.filter_expand` · 기본 끔 · 사용자 10-08 "셰브론을 자동 확장하지 않고 개수만 표시 · 직접 찾아 보게").
    filter_expand: bool,
    /// ★ L1 이름 층 빌더(84 §2 · 85 §2): 스키마 단위로 순차(현재 스키마 먼저 · 한 번에 하나) — 항목은 `MetaStore`(`Coverage::Names`)에 산다(단일 원천) ·
    /// 검색 판정용 사본은 백그라운드 메타 스레드가 든다(85 §6) · `index_done`의 스키마는 다 들어갔다.
    index_done: HashSet<String>,
    index_q: VecDeque<String>,
    index_inflight: Option<String>,
    index_truncated: bool,
    /// 이름 인덱스를 읽지 못한 단위와 오류(T-209 구멍 4 · 앞 8개만) — 헤더 "인덱스 실패 n" · 진단 줄. `index_reset` 이 비운다.
    index_errs: Vec<(String, String)>,
    /// 지금 검색어의 일치가 상한(`explorer.index_hits_max`)에서 잘렸는가(T-209 구멍 5 · 묶음 하나라도 상한을 채웠다).
    hits_capped: bool,
    /// 검색을 보내고 답(`Resp::Hits`)을 기다리는 중(T-209 구멍 3) = (세대, 검색어 세대, 보낸 시각) — 그 사이의 일치 0 은 확정이 아니다.
    hits_wait: Option<(u64, u64, Instant)>,
    /// ★ 완성이 **급한 세션**으로 보낸 버킷 요청(T-594 · 배경 세션의 긴 질의 뒤에 서지 않게): 열쇠 = (버킷 열쇠, 종류) ·
    ///   값 = (세대, 질의 스키마, DB, 배경 세션에도 줄 서 있는가). 급한 세션이 실패하면(호출 상한) 배경 세션으로 한 번 넘긴다 ·
    ///   답이 오면 지운다.
    urgent_buckets: HashMap<(String, ObjectKind), UrgentBucket>,
    index_cfg: IndexCfg,
    /// 마지막 인덱스 응답 시각(L1 간격 기준).
    index_last_at: Option<Instant>,
    /// ★ L2 워머(85 §3): 현재 스키마 관계의 컬럼을 뒤에서 하나씩(간격 · 상한) — 첫 완성·카드가 즉시 나오게.
    warm_q: VecDeque<nsql_run::meta::ObjId>,
    warm_inflight: Option<nsql_run::meta::ObjId>,
    /// ★ 저장소만 바뀐 응답(L2 컬럼 워머 `ColumnsMeta` · 사전 `DictMeta`)이 왔다 — 트리 픽셀은 그대로라 `drain`의 `changed`에 넣지 않고
    ///   따로 알린다(133차 Linux 10-20 · 협업 B 측정 = 응답마다 창 전체 재그리기 + 링크 재분석 ≈ 12 ms × 200). 소비 = 호스트
    ///   `take_meta_changed`(완성 팝업 "불러오는 중"·링크 표시 중일 때만 다시 그림).
    meta_only_changed: bool,
    warm_last: Option<Instant>,
    warm_sent: usize,
    /// ★ L2 코멘트 워머(86 §5): 관계 폴더가 읽힌 스키마를 하나씩 · 진행 중 하나.
    comment_q: VecDeque<String>,
    comment_inflight: Option<String>,
    /// ★ 설명 포함 검색(10-15)이 받은 스키마 코멘트 응답(`enqueue_desc_comments` 재요청 방지 · 세대 리셋 때 비움).
    desc_comments_done: HashSet<String>,
    /// ★ 트리 쪽 설명 판정용 코멘트 사본(스키마 → 소문자 이름 → 코멘트 · 10-15 2차): 메타(`set_schema_comments`)는 그 스키마 이름이
    ///   등재돼 있을 때만 받아 주므로 `refilter`가 메타에만 기대면 일치가 비었다(E2E 1차 = 이름 1건 · 설명 0건) → 응답을 그대로 여기에도.
    desc_comments: HashMap<String, HashMap<String, String>>,
    /// L1 디스크 캐시 파일(접속 자격 열쇠의 해시 · 85 §9) · 이번 접속에 저장했는가.
    cache_path: Option<std::path::PathBuf>,
    cache_saved: bool,
    /// 디스크 캐시 열쇠의 재료(접속 열쇠 · 접속 때의 DB)와 지금 열쇠([`disk_key`]).
    cache_id: String,
    cache_db: String,
    cache_key: String,
    /// ★ DB 전환 세대(T-275 D1.b): SQL Server 에서 현재 DB 가 바뀌어 메타를 바꿀 때마다 +1 · 접속 세대가 바뀌면 0.
    db_epoch: u32,
    /// ★ DB별 저장소 보관함(T-275 D3 · D-612): SQL Server 에서 떠난 DB 의 메타 저장소(정규화한 것 = 목록만 · `MetaStore::park`).
    /// 뒤쪽이 최근 · `db_keep` 개까지 · 되돌아오면 꺼내 즉시 쓰고 낡음(Stale)이라 다음 요청이 다시 읽는다. 노드 인덱스는 들지 않는다.
    db_park: Vec<ParkedDb>,
    /// 보관할 DB 수(`explorer.db_keep` · 0 = 보관하지 않음 = 종전처럼 비우고 다시).
    db_keep: usize,
    /// 지금 저장소의 내용이 `current_db` 의 것이라고 믿을 수 없다(루트를 읽는 중의 전환 · 자격 재결합) — 다음 전환 때 보관하지 않는다.
    meta_tainted: bool,
    /// DB 전환 계측(T-275 D2 · `explorer.stat` 과 `NSQL_TRACE_META`).
    db_trace: DbTrace,
    /// ★ 부분 폴더 완성 큐(84 §4) — 인덱스가 올린 폴더의 전체 목록을 보이는 순서로 하나씩.
    complete_q: VecDeque<usize>,
    completing: Option<usize>,
    /// 한 묶음으로 노드를 여럿 만드는 동안 `refilter`를 미룬다(끝에 한 번).
    batching: bool,
    /// 검색어 세대(스레드 판정 응답 `Resp::Hits`의 짝 맞추기).
    filter_rev: u64,
    /// ★ 노드별 소문자 라벨 캐시(refilter용 · 09-25 92 ms → ms): 노드 인덱스 → 소문자 라벨 · 종류가 바뀌면 비운다.
    lower_labels: Vec<Option<Box<str>>>,
    /// Generate SQL 옵션(설정 `gen.*` · 호스트가 준다).
    gen_opts: GenOpts,
    /// ★ 소스 열기 머리 줄에 소유 스키마(설정 `explorer.source_schema` · 기본 켬 · 09-30).
    source_qualify: bool,
    /// ★ SELECT 템플릿의 스키마·테이블 인용 = 늘(`editor.quote_idents` = always) · 아니면 필요할 때만(`identq` · 사용자 10-08).
    quote_always: bool,
    /// Shift가 눌려 있는가(호스트가 수식키 사건마다 준다) — 우클릭 메뉴 "이름 복사" ↔ "전체 이름 복사"(10-10).
    shift: bool,
    /// 노드 끌기 상태(10-15).
    drag: Option<TreeDrag>,
    /// 열린 우클릭 메뉴의 항목(Shift 전환 때 라벨만 바꿔 다시 넣는다) + 그때의 글 폭.
    menu_items: Vec<CtxItem>,
    menu_text_w: i32,
    /// 스키마 목록 옵션(설정 `explorer.show_system_schemas`/`hide_empty_schemas`).
    schema_opts: SchemaOpts,
    /// ★ 카탈로그 공유(docs/54 §10): 이 칸에 붙은 연결들의 계정(루트 행 라벨) — `ExplorerSet`이 준다.
    users: Vec<String>,
    /// 자격만 바꾸는 재접속 중(`rebind`) — 열림 응답에서 트리를 건드리지 않는다.
    rebinding: bool,
    menu: CtxMenu,
    /// ★ 우클릭 메뉴를 연 순간의 대상(**값** = 뿌리부터의 노드 열쇠 경로 · 인덱스 아님) — 고를 때 지금 선택과 다르면 실행하지
    /// 않는다(메뉴가 열린 동안 응답이 선택을 옮기면 A 에서 연 Delete 가 B 로 가던 결함 · 데이터 보호).
    menu_target: Option<String>,
    actions: Vec<ExplorerAction>,
    last_click: Option<(usize, Instant)>,
    /// 더블클릭 판정 시간(설정 `ui.dblclick_ms`).
    dblclick_ms: u128,
    visible: bool,
    focused: bool,
    /// 오브젝트 아이콘(설정 `explorer.icons`) · 틴트 이미지 캐시 `(종류, rgb)`.
    icons_on: bool,
    /// ★ 용량 표시(설정 `explorer.sizes` · 향상 모드 끔 · 사용자 09-30): 테이블·MV·인덱스 폴더가 읽히면 그 스키마·종류의
    ///   용량을 백그라운드 메타 세션으로 한 번(지연 로딩) → 행 오른쪽 흐린 글자(`nsql_core::fmt_size`) · 스키마 행 = 테이블 합.
    sizes_on: bool,
    sizes: HashMap<(String, ObjectKind, String), u64>,
    /// 용량을 **시도한** (스키마, 종류) — 빈 결과·실패도 포함(스키마 합의 `+` 판정 · MV 0개도 읽음).
    sizes_loaded: HashSet<(String, ObjectKind)>,
    /// 보냈고 아직 답이 없는 용량 조회(스키마, 종류) — 그동안 값이 없는 객체 행은 빈 칸 대신 `…`(사용자 11-19).
    sizes_pending: HashSet<(String, ObjectKind)>,
    /// 0바이트 용량을 빈 칸으로(설정 `explorer.size_zero = hide`).
    size_zero_hide: bool,
    /// 방금 만든 객체(DDL)의 용량을 목록 갱신 뒤 이름 하나로 읽을 것 — (폴더 노드, 문장에 적힌 이름).
    size_want: Vec<(usize, String)>,
    /// 조용한 갱신이 도는 중에 **또** 요청된 노드 — 답이 오면 한 번 더 읽는다(사용자 11-19 · 종전 = 버려서 DDL 직전 목록이 남았다 ·
    ///   루트의 스키마 목록은 `soft_again`/`schemas_resp_done`이 따로 맡는다).
    soft_redo: HashSet<usize>,
    /// ★ 데이터베이스 용량(사용자 10-01 ㉕ · SQL Server Databases 층): DB 이름 → (데이터, 로그) 바이트 · 우클릭 "용량 확인"에서만 읽는다.
    db_sizes: HashMap<String, (u64, u64)>,
    /// ★ 진행 중인 "탐색기에서 보기"(㉗) — 응답마다 `step_reveal`이 한 단계씩 · 끝나면 None.
    reveal: Option<RevealTarget>,
    /// 선택을 막 옮겼다(세트가 공용 스크롤을 맞추고 비운다).
    reveal_done: bool,
    icon_cache: IconCache,
    /// ★ 객체 상세 캐시(사용자 09-26 "이미 본 대상은 깜빡임 없이 · 상한/미사용 회수 · 새로 고침 범위는 무효화") —
    ///   열쇠 = `DetailTarget::key` · 값 = 섹션 · `dirty` = 새로 고침(수동·DDL·워터마크)이 닿아 다음 클릭에 다시 읽는다(보이는 건 즉시 · 도착하면 교체).
    ///   ★ 218차(T-227): 저장 구조·TTL·LRU·무효화 판정은 `nsql_run::meta::L3Cache`(메타 회수 원장과 같은 모듈) — 여기는 섹션 타입만 붙인다.
    detail_cache: nsql_run::meta::L3Cache<Vec<DetailSection>>,
    /// 새로 고침 범위 전파 기록(스키마, 객체) — 호스트가 가져가 상세 패널의 코멘트 캐시도 버린다(T-227 후속 · 09-26).
    detail_invalidated: Vec<(Option<String>, Option<String>)>,
    /// 루트 브랜드 아이콘 캐시(이름 · 색 · 크기 → 그림 · dbms_icons · 사용자 09-22).
    brand_cache: BrandCache,
    /// 마지막 페인트의 화면 행(노드 index · 부모) — `row_at`(MouseMove마다)이 다시 펼치지 않게(09-15 C).
    rows_cache: Vec<(Option<usize>, usize)>,
    /// ★ 메타 저장소(docs/47 · docs/76): 트리에 도착한 스키마·객체·컬럼을 **함께** 담는다 — 자동 완성이 스냅샷만 읽는다.
    meta: nsql_run::meta::MetaStore,
    /// 호스트가 알려 주는 현재 트리 글꼴 크기(논리 px) — 아이콘 스케일 기준.
    font_px: f32,
    /// 소스 요청 중(더블클릭 연타 방지).
    source_pending: bool,
    /// ★ 이 칸의 끝점이 끊겼다(docs/107 ② · 레지스트리 투영 · 벽시계 = 헤더 "끊김 hh:mm").
    broken_since: Option<std::time::SystemTime>,
    /// ★ 세션 층(107 §9-3 · ⑥): 이 끝점의 끊긴 **전용** 세션 수 — 헤더 색은 바꾸지 않고 툴팁 한 줄만.
    priv_broken: u32,
    /// ★ 소스 요청 시각·이름(docs/107 ① 호출 상한 · `explorer.timeout`이 지나면 실패 안내 · 늦게 오면 그때 연다).
    source_since: Option<Instant>,
    source_name: String,
    /// 진행 중인 소스 요청의 서명(`extra` · PG 오버로드 구분 · 11-06 — 같은 이름의 다른 오버로드를 연달아 열면 뒤 요청이 버려졌다).
    source_extra: String,
    /// 진행 중인 소스 요청의 DB(T-600 · 출처와 같은 규칙 — 두 DB 의 같은 이름을 연달아 열면 뒤 요청이 중복으로 버려지지 않게).
    source_db: String,
    /// ★ 소스 요청이 진행 중일 때 들어온 **최신** 요청 하나(덮어쓰기 · 10-16 사용자 "밀린 요청은 버리고 최신만") — 진행 중인 것이 끝나면 발행.
    source_queued: Option<(ObjectInfo, ObjectKind, String)>,
    /// ★ 진행 중인 소스 요청의 표식(T-513 · 0 = 보통 열기) — 요청이 버려질 때(끊김 · 재결합) 호스트에 알리려고 기억한다.
    source_token: u64,
    /// 마지막 페인트의 행 높이(글꼴 높이 + 여백 · 글꼴 크기를 따라간다 · 사용자 09-15).
    row_px: i32,
    /// 로딩 점 애니메이션(300ms 단계) — 로딩 중인 노드가 있을 때만 다시 그린다(nexa-dir2 "Loading…" 자리 · 사용자 09-15).
    dots_step: u64,
    /// 타입어헤드(nexa-ctl 부품 · nexa-beep 이식 · 사용자 09-19): 버퍼+한글 조합+타임아웃. 매칭은 이 파일(`label`).
    typeahead: nexa_ctl::TypeAhead,
    ta_cfg: TypeAheadCfg,
    /// 마지막 틱 시각(ms) — 키 사건에는 시각이 없어 틱이 준 값을 쓴다.
    now_hint: u64,
    /// ★ 로드 시작 시각(ms · 노드별) — `explorer.timeout`(T-249) 판정용.
    loading_since: HashMap<usize, u64>,
    load_timeout_ms: u64,
    /// 노드 툴팁 카드(`explorer.tooltip` · T-249).
    tooltip: bool,
    /// 라이브 로그 응답(호스트가 가져간다) · 요청 진행 중 표시.
    live_results: Vec<LiveResult>,
    pub(crate) live_inflight: bool,
    /// 막힘 감지 응답(호스트가 가져간다) · 요청 진행 중 표시(docs/56 L3).
    blockers_results: Vec<BlockersResult>,
    blockers_inflight: bool,
    run_watch_results: Vec<crate::app::runwatch::WatchResult>,
    /// 답을 기다리는 실행 감시 물음(세대 · 편집기 세션).
    run_watch_inflight: HashSet<(u64, u64)>,
    /// 이 서버에 붙은 세션이 하나도 없어 메타 접속을 닫았다 — **트리(읽어 둔 메타)는 남긴다**(docs/52 §2-2 · 다시 붙으면 새로 읽는다).
    offline: bool,
    /// 메타 세션을 유휴로 닫아 두었다(다음 요청 때 메타 스레드가 다시 연다).
    suspended: bool,
    /// 일회성 비밀번호로 붙은 서버 — 메타 세션을 유휴로 닫으면 다시 열 자격이 없으므로 **닫지 않는다**.
    one_time: bool,
    /// 마지막으로 메타 요청을 보낸 시각(유휴 회수 판정).
    last_used: Instant,
    /// 우클릭 메뉴가 놓일 수 있는 영역 — 여러 서버가 세로로 쌓이면 한 칸(`bounds`)이 한 줄 높이일 수 있어 탐색기 전체 영역을 받는다.
    menu_host: Rect,
    /// 보이는 창(호스트가 준다) — 여러 서버의 트리를 **한 트리처럼 이어 붙여** 하나의 스크롤로 움직일 때, 이 칸의 `bounds`는
    /// 내용 전체 높이라 영역 밖으로 나갈 수 있다 → 그리기·히트 테스트는 이 창과의 교집합만(`None` = bounds 그대로).
    clip: Option<Rect>,
    /// 가로 스크롤(호스트 공용 · 09-19 사용자) — 그리기·히트 테스트의 x에서 뺀다.
    scroll_x: i32,
    /// 마지막 그리기에서 잰 내용 폭(가장 긴 행의 오른쪽 끝 + 여백 · bounds.x 기준).
    content_w: i32,
    /// ★ 마지막 그리기에서 잰 **서버 헤더** 폭(아이콘 · 이름 · "연결 N개 · 전용 M" 부가 글까지 · bounds.x 기준 · 사용자 10-13): 가로
    ///   스크롤 상한은 트리 행 폭만 봤기 때문에 헤더가 트리보다 길면 부가 글 끝까지 못 갔다 → [`Self::content_width`]가 둘 중 큰 쪽.
    header_w: i32,
    /// **조용한 갱신**(docs/57 §2-2) 요청 중인 노드 — 응답이 오면 자식을 통째로 갈지 않고 디프로 반영한다.
    soft: HashSet<usize>,
    /// ★ 조용한 재읽기가 **이미 날아가 있는 동안** 또 요청된 노드 = 응답이 오면 한 번 더(10-11 Linux 전수 E2 · [`Self::request_schemas_soft`]).
    soft_again: HashSet<usize>,
    /// 방금 생긴 노드(디프로 추가됨) → 강조가 끝나는 시각(ms · `now_hint` 기준).
    fresh: Vec<(usize, u64)>,
    /// 새 객체 강조 시간(설정 `meta.refresh_highlight_ms` · 0 = 없음).
    highlight_ms: u64,
    /// "못 찾음" 신호로 마지막에 갱신한 시각(폴더별 60초에 1회 · docs/57 T4).
    missing_at: HashMap<usize, Instant>,
    /// ★ "조회는 됐는데 트리에 없다"로 이미 한 번 갱신을 걸어 본 이름(`스키마|이름` 소문자 · T-138): 다시 읽어도 없는 이름(시노님 ·
    /// `DUAL` · 사전 뷰)이 실행할 때마다 폴더를 다시 읽게 하지 않는다. 상한을 넘으면 비운다.
    present_tried: HashSet<String>,
    /// 스키마별 변경 지문(docs/57 T2) · 질의 진행 중 표시.
    watermarks: HashMap<String, String>,
    wm_inflight: bool,
}

/// "객체 없음" 오류문에서 객체 이름을 뽑는다(docs/57 T4) — PostgreSQL `relation "x" does not exist` · SQL Server
/// `Invalid object name 'dbo.x'` · SQLite `no such table: x` · Oracle 23 `table or view "S"."X" does not exist`.
/// 이름이 없는 오류문(옛 Oracle ORA-00942)은 `None` — 호출자가 현재 스키마의 테이블·뷰 폴더로 넓힌다.
pub(crate) fn missing_name(msg: &str) -> Option<String> {
    if let Some(i) = msg.find("no such table:") {
        let rest = msg[i + "no such table:".len()..].trim();
        let name: String = rest
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != ',' && *c != ';')
            .collect();
        return (!name.is_empty()).then_some(name);
    }
    // 마지막 따옴표 구간(`"S"."X"` = X · `'dbo.x'` = dbo.x)을 이름으로.
    for q in ['"', '\''] {
        let parts: Vec<&str> = msg.split(q).collect();
        if parts.len() >= 3 {
            let name = parts[parts.len() - 2].trim();
            if !name.is_empty() && !name.contains(' ') {
                return Some(name.to_string());
            }
        }
    }
    None
}

/// `nsql_core::DdlKind` → 탐색기 폴더 종류(스키마는 폴더가 아니라 루트 목록).
pub(crate) fn folder_kind(k: nsql_core::DdlKind) -> Option<ObjectKind> {
    use nsql_core::DdlKind as D;
    Some(match k {
        D::Table => ObjectKind::Table,
        D::View => ObjectKind::View,
        D::MaterializedView => ObjectKind::MaterializedView,
        D::Index => ObjectKind::Index,
        D::Sequence => ObjectKind::Sequence,
        D::Procedure => ObjectKind::Procedure,
        D::Function => ObjectKind::Function,
        D::Package => ObjectKind::Package,
        D::PackageBody => ObjectKind::PackageBody,
        D::Trigger => ObjectKind::Trigger,
        D::Synonym => ObjectKind::Synonym,
        D::Type => ObjectKind::Type,
        D::Schema => return None,
    })
}

/// 디프용 노드 열쇠 — 같은 부모 아래에서 "같은 것"을 알아보는 값(이름 + 종류 · 대소문자 구분).
fn node_key(k: &NodeKind) -> String {
    match k {
        NodeKind::Root => "root".into(),
        NodeKind::Schema(s) => format!("s:{s}"),
        NodeKind::Folder { schema, kind } => format!("f:{schema}:{kind:?}"),
        NodeKind::Object(o) => format!("o:{:?}:{}:{}", o.kind, o.name, o.extra),
        NodeKind::Column(c) => format!("c:{}", c.name),
        // 형제는 주인이 같다 → 하위 폴더 종류만(저장 꼴 `slot_key` 와 같은 글).
        NodeKind::Sub { sub, .. } => format!("sub:{sub:?}"),
        NodeKind::Item(it) => format!("i:{:?}:{}", it.icon, it.name),
        NodeKind::Database(d) => format!("d:{d}"),
        NodeKind::Group { db, group } => format!("g:{}:{group:?}", db.as_deref().unwrap_or("")),
        NodeKind::Tomb => "tomb".into(),
    }
}

/// 저장 꼴의 디프 열쇠 — [`node_key`] 와 **같은 글**(조립 없이 · 시험 `slot_key_equals_node_key`).
fn slot_key(k: &Kind) -> String {
    match k {
        Kind::Root => "root".into(),
        Kind::Schema(s) => format!("s:{s}"),
        Kind::Folder { schema, kind } => format!("f:{schema}:{kind:?}"),
        Kind::Object(o) => format!("o:{:?}:{}:{}", o.kind, o.name, o.extra()),
        Kind::Column(c) => format!("c:{}", c.name),
        Kind::Sub(sub) => format!("sub:{sub:?}"),
        Kind::Item(it) => format!("i:{:?}:{}", it.icon, it.name),
        Kind::Database(d) => format!("d:{d}"),
        Kind::Group { db, group } => format!("g:{}:{group:?}", db.as_deref().unwrap_or("")),
        Kind::Tomb => "tomb".into(),
    }
}

fn err_s(e: DbError) -> String {
    e.message
}

/// 메타 스레드 — 세션 하나 · 순차 처리 · 요청마다 `catch_unwind`(드라이버 패닉이 UI로 번지지 않게).
/// 메타 세션을 연다 — 비밀번호 자리가 없는 스펙이면 **세션 자격 금고**에서 빌려 그 접속에만 쓰고 지운다. 금고에도 없으면
/// 서버에 가지 않는다(빈 비밀번호 로그인 시도가 쌓이면 계정이 잠긴다 · docs/26 §8).
/// 메타·검색용 세션 열기(비밀번호 = 세션 자격 금고 · 객체 찾기 엔진 `findobj_engine`도 같은 길 · 113 §4).
pub(crate) fn open_meta(spec: &ConnectSpec, default: Dialect) -> Result<Box<dyn Session>, DbError> {
    if !crate::worker::password_required(spec, default) {
        return nsql_drivers::open(spec, default);
    }
    let lent = crate::worker::remember_session_password()
        .then(|| nsql_vault::session::recall(&crate::worker::cred_id(spec, default)))
        .flatten();
    crate::worker::vault_trace(
        if lent.is_some() {
            "meta recall(hit)"
        } else {
            "meta recall(miss)"
        },
        &crate::worker::cred_id(spec, default),
    );
    let Some(secret) = lent else {
        return Err(DbError {
            code: None,
            message: t(Msg::ErrPasswordRequired).into(),
            position: None,
        });
    };
    let mut once = spec.clone();
    once.password = Some(secret.expose().to_string());
    drop(secret);
    let r = nsql_drivers::open(&once, default);
    nsql_core::secret::wipe_opt(&mut once.password);
    // 서버가 거부한 값은 폐기한다(메타 스레드는 묻지 않는다 — 다음 접속 때 워커가 다시 묻는다).
    if let Err(e) = &r {
        if crate::worker::stale_password(spec.dialect.unwrap_or(default), e) {
            crate::worker::vault_trace(
                "meta forget(rejected)",
                &crate::worker::cred_id(spec, default),
            );
            nsql_vault::session::forget(&crate::worker::cred_id(spec, default));
        }
    }
    r
}

/// 계측 라벨(요청 종류 · 대상).
fn req_label(r: &Req) -> String {
    match r {
        Req::Open { .. } => "open".into(),
        Req::Prepare { .. } => "prepare".into(),
        Req::Close => "close".into(),
        Req::Suspend => "suspend".into(),
        Req::Schemas { .. } => "schemas".into(),
        Req::Objects { schema, kind, .. } => format!("objects {schema} {kind:?}"),
        Req::Index { schema, .. } => format!("index {schema}"),
        Req::Sizes {
            schema, kind, db, ..
        } => format!("sizes {schema} {kind:?} {db:?}"),
        Req::SizeOne { schema, name, .. } => format!("size {schema}.{name}"),
        Req::DbSizes { .. } => "db-sizes".into(),
        Req::Search { .. } => "search".into(),
        Req::SearchStop { .. } => "search-stop".into(),
        Req::Offline { .. } => "offline".into(),
        Req::SchemaComments { .. } => "schema-comments".into(),
        Req::NamesUpdate { schema, kind, .. } => format!("names-update {schema} {kind:?}"),
        Req::NamesSeed { schema, .. } => format!("names-seed {schema}"),
        Req::SubItems { owner, sub, .. } => format!("sub {} {sub:?}", owner.name),
        Req::GenSql { spec, .. } => format!("gen {}", spec.title()),
        Req::Columns { schema, table, .. } => format!("columns {schema}.{table}"),
        Req::ColumnsMeta {
            schema,
            table,
            urgent,
            ..
        } => format!(
            "columns-meta {schema}.{table}{}",
            if *urgent { "" } else { " (bg)" }
        ),
        Req::ObjectsMeta { schema, kind, .. } => format!("objects-meta {schema} {kind:?}"),
        Req::DictMeta { part, .. } => match part {
            nsql_catalog::DictPart::Views => "dictionary".into(),
            nsql_catalog::DictPart::Packages => "dictionary packages".into(),
        },
        Req::DetailMeta { schema, table, .. } => format!("detail {schema}.{table}"),
        Req::TableEdit { schema, table, .. } => format!("table-edit {schema}.{table}"),
        Req::Args { owner, .. } => format!("args {}.{}", owner.schema, owner.name),
        // 테이블 단위 코멘트(상세 패널 · 테이블 새로 고침 · 10-21 — 종전엔 `other`로 찍혀 진단에서 구별이 안 됐다).
        Req::Comments { owner, .. } => format!("comments {}.{}", owner.schema, owner.name),
        Req::Source { name, .. } => format!("source {name}"),
        _ => "other".into(),
    }
}

/// 지금 처리 중인 입력이 기동 명령의 **합성 사건**인가(`App::startup_cmd`가 켠다) — OS 큐 대기 시간이 뜻 없는 값이라 보정하지 않는다.
pub(crate) static SYNTH_INPUT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// 메타 워커 큐의 우선순위(낮을수록 먼저 · 09-23).
fn req_prio(r: &Req) -> u8 {
    match r {
        Req::Open { .. } | Req::Prepare { .. } | Req::Close | Req::Suspend => 0,
        // ★ DB 전환은 맨 앞(T-275 D1.a): 종전 기본 2 라 같이 쌓인 스키마 목록 · 급한 컬럼(1)이 **옛 DB** 에서 먼저 돌았다.
        Req::UseDb { .. } => 0,
        Req::Offline { .. } => 0,
        Req::Schemas { .. }
        | Req::Objects { .. }
        | Req::Columns { .. }
        | Req::SubItems { .. }
        | Req::GenSql { .. }
        | Req::Details { .. }
        | Req::Comments { .. }
        | Req::Args { .. } => 1,
        // ★ 소스 열기는 같은 급의 다른 요청보다 앞(T-517 · 11-25): 더블클릭의 **첫 클릭**이 보낸 상세·코멘트 조회(선택이 바뀌면
        //   나간다) 뒤에 줄을 서서 "느리지만 열린다"였다 — 사용자가 기다리는 것은 소스다. 진행 중인 질의는 끊지 않는다.
        Req::Source { .. } => 0,
        Req::ColumnsMeta { urgent: true, .. } | Req::DetailMeta { .. } | Req::TableEdit { .. } => 1,
        // 검색 판정·중지 = 즉시(질의 없음 · ms 단위) · 인덱스 = 사용자 클릭(1) 다음 · 백그라운드 메타(3~5) 앞.
        Req::Search { .. }
        | Req::SearchStop { .. }
        | Req::NamesUpdate { .. }
        | Req::NamesSeed { .. } => 1,
        Req::Index { .. } => 2,
        Req::ColumnsMeta { urgent: false, .. } => 3,
        Req::ObjectsMeta { .. }
        | Req::SchemaComments { .. }
        | Req::Sizes { .. }
        | Req::DbSizes { .. } => 4,
        Req::DictMeta { .. } => 5,
        _ => 2,
    }
}

/// ★ 메타 세션 생존 가드(docs/107 ① · T-313 · 실행 세션 워커의 `ensure_alive`와 같은 규칙 = `sessions::live_plan`): 마지막 성공 시각 ·
///   직전 접속성 오류 · 끊김 알림 여부 · 설정 스냅숏(5초마다 다시 읽음 — 카탈로그 요청마다 설정 파일을 열지 않게).
struct MetaGuard {
    last_ok: Instant,
    suspect: bool,
    broken_told: bool,
    /// L0 신호로 의심 중 — 다음 성공 때 `Health(alive)`로 해소를 알린다.
    net_told: bool,
    /// (빠른 판정 상한 · 오래됨 기준 · 자동 재접속 · 호출 상한 초).
    cfg: (Duration, Duration, bool, u64),
    cfg_at: Instant,
}

impl MetaGuard {
    fn new() -> Self {
        Self {
            last_ok: Instant::now(),
            suspect: false,
            broken_told: false,
            net_told: false,
            cfg: meta_liveness(),
            cfg_at: Instant::now(),
        }
    }

    fn cfg(&mut self) -> (Duration, Duration, bool, u64) {
        if self.cfg_at.elapsed() >= Duration::from_secs(5) {
            self.cfg = meta_liveness();
            self.cfg_at = Instant::now();
        }
        self.cfg
    }
}

/// 생존 설정(워커 `liveness_settings`와 같은 키 + 메타 호출 상한 `meta.call_timeout_secs` · 0 = `explorer.timeout`).
fn meta_liveness() -> (Duration, Duration, bool, u64) {
    let Ok(s) = nsql_settings::Settings::open_default() else {
        return (Duration::from_secs(2), Duration::from_secs(60), true, 15);
    };
    let mut call = s.int("meta.call_timeout_secs").max(0) as u64;
    if call == 0 {
        call = s.int("explorer.timeout").max(0) as u64;
    }
    (
        Duration::from_millis(s.int("probe.timeout_ms").clamp(100, 60_000) as u64),
        Duration::from_secs(s.int("probe.stale_secs").max(0) as u64),
        s.flag("connect.auto_reconnect"),
        call,
    )
}

/// 스펙의 끝점 `host:port`(파일 방언 = None).
fn ep_of(spec: Option<&ConnectSpec>) -> Option<(String, u16)> {
    let s = spec?;
    // SSH 터널 접속은 직접 찌르지 않는다(T-345 · `ConnectSpec::direct_endpoint`와 같은 이유).
    s.direct_endpoint()?;
    Some((s.host.clone()?, s.port?))
}

fn send_health(
    tx: &mpsc::Sender<Resp>,
    wake: &dyn Fn(),
    gen: u64,
    ep: &(String, u16),
    alive: bool,
    reason: String,
) {
    let _ = tx.send(Resp::Health {
        gen,
        alive,
        ep: format!("{}:{}", ep.0, ep.1),
        reason,
    });
    wake();
}

/// 메타 세션의 호출 상한(Oracle · 그 밖은 no-op).
fn apply_call_timeout(session: &mut Option<Box<dyn Session>>, secs: u64) {
    if let (Some(s), true) = (session.as_mut(), secs > 0) {
        s.set_call_timeout(Some(Duration::from_secs(secs)));
    }
}

thread_local! {
    /// `with_session`이 남긴 마지막 오류 — 요청 뒤 접속성 오류 분류(docs/107 L3)에 쓴다(한 요청에 한 번 · 꺼내면 비운다).
    static META_LAST_ERR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// `bg` = 배경 스레드(선적재 컬럼 · 사전 · 인덱스 · 용량 — 사용자가 기다리지 않는 긴 질의): 생존 가드는 같되 **호출 상한은 걸지 않는다**
///   (Oracle 사전 14.6 s 실측 · 협업 V1 bin97 — 15 s 상한이 정상 질의를 끊을 뻔했다). 전경 스레드(사용자가 기다리는 요청)만 상한.
fn meta_thread(
    rx: mpsc::Receiver<Req>,
    tx: mpsc::Sender<Resp>,
    wake: Box<dyn Fn() + Send>,
    bg: bool,
) {
    let mut session: Option<Box<dyn Session>> = None;
    let mut cur_gen = 0u64;
    // DB 전환 세대(`Req::UseDb` 가 올린다 · 새 접속이면 0) — 저장소 응답에 실어 보낸다([`stamp_db`]).
    let mut db_epoch = 0u32;
    let mut guard = MetaGuard::new();
    let call_cap = |guard: &mut MetaGuard| if bg { 0 } else { guard.cfg().3 };
    // ★ 101 §4: 메타 세션의 DB 전환 — 기준 DB(연결의 현재 DB) · 메타 세션이 지금 서 있는 DB.
    let mut base_db: Option<String> = None;
    let mut meta_db: Option<String> = None;
    // 유휴로 닫힌 뒤 다시 열 스펙(`Suspend`는 남기고 `Close`는 지운다).
    let mut resume: Option<ConnectSpec> = None;
    // ★ 우선순위 큐(사용자 09-23 "컬럼 로딩이 너무 느리다 · alias 대상부터"): 한 세션이 한 번에 한 질의를 하므로, 쌓인 요청
    //   가운데 **급한 것부터**(접속/닫기 → 트리·팝업이 기다리는 컬럼 → 폴링 → 선적재 컬럼 → 스키마 미리 읽기 → 사전) 꺼낸다.
    //   같은 급은 도착 순. 실행 중인 질의는 끊지 않는다(그래서 느린 질의는 잘게 — `nsql_catalog::dictionary`).
    let mut pending: std::collections::VecDeque<Req> = std::collections::VecDeque::new();
    // ★ 검색 스레드 몫(85 §6): 이 스레드가 읽은 L1 이름 사본(스키마별) + 살아 있는 검색어 — 판정은 여기서, UI는 일치만 받는다.
    let mut l1_names: HashMap<String, Vec<nsql_catalog::NameEntry>> = HashMap::new();
    // ★ 설명 포함 검색(10-15): 이 스레드가 읽은 스키마 코멘트 사본(스키마 → 소문자 이름 → 코멘트) — `Req::SchemaComments`마다 쌓이고 세대가 바뀌면 비운다.
    let mut l1_comments: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut search: Option<LiveSearch> = None;
    // 오프라인 칸의 검색 전용 상태(T-209 구멍 2 · `Req::Offline`).
    let mut offline_only = false;
    loop {
        if pending.is_empty() {
            match rx.recv() {
                Ok(r) => pending.push_back(r),
                Err(_) => break,
            }
        }
        while let Ok(r) = rx.try_recv() {
            pending.push_back(r);
        }
        let pick = (0..pending.len())
            .min_by_key(|&i| req_prio(&pending[i]))
            .unwrap_or(0);
        let Some(req) = pending.remove(pick) else {
            break;
        };
        // 오프라인 칸 = 세션이 없다: 이름 사본 · 검색 판정 말고는 답하지 않는다(세대가 맞아도 "접속 안 됨" 오류를 만들지 않게).
        if offline_only
            && !matches!(
                req,
                Req::Open { .. }
                    | Req::Prepare { .. }
                    | Req::Close
                    | Req::Suspend
                    | Req::Offline { .. }
                    | Req::Search { .. }
                    | Req::SearchStop { .. }
                    | Req::NamesSeed { .. }
                    | Req::NamesUpdate { .. }
            )
        {
            continue;
        }
        // 유휴로 닫혀 있었으면 카탈로그 요청 앞에서 다시 연다(사용자 동작 1회당 1접속 · 26 §8).
        if session.is_none()
            && !matches!(
                req,
                Req::Open { .. } | Req::Prepare { .. } | Req::Close | Req::Suspend
            )
        {
            if let Some(spec) = resume.as_ref() {
                let default = spec.dialect.unwrap_or(Dialect::Oracle);
                // 재개 전 빠른 판정(docs/53): 끊긴 서버에 메타 스레드가 접속 타임아웃까지 갇히지 않게.
                if reachable(spec, guard.cfg().0) {
                    if let Ok(Ok(s)) = catch_unwind(AssertUnwindSafe(|| open_meta(spec, default))) {
                        session = Some(s);
                        // 새 세션은 접속 때의 DB 에 서 있다(T-275 D3) — 다음 `switch_db` 가 반드시 `USE` 하게.
                        meta_db = None;
                        let call = call_cap(&mut guard);
                        apply_call_timeout(&mut session, call);
                    }
                } else if let Some(ep) = ep_of(Some(spec)) {
                    // ★ 끊김 확정(docs/107 ①) — 한 번만 알린다 · 요청은 아래서 "접속 안 됨"으로 즉시 실패.
                    guard.suspect = true;
                    if !guard.broken_told {
                        guard.broken_told = true;
                        let m = tf(
                            Msg::ErrServerUnreachable,
                            &[
                                &format!("{}:{}", ep.0, ep.1),
                                &guard.cfg().0.as_millis().to_string(),
                            ],
                        );
                        send_health(&tx, &*wake, cur_gen, &ep, false, m);
                    }
                }
            }
        }
        // ★ 동작 직전 판정(docs/107 L1 · 실행 세션 `ensure_alive`와 같은 `live_plan`): 살아 있다고 믿던 세션도 직전 오류·드라이버 힌트·
        //   오래됨(`probe.stale_secs`)이면 SYN 1회 → 죽었으면 세션을 버리고(죽은 소켓에 질의 금지 · 다음 요청은 재개 길) 끊김을 알린다 ·
        //   살아 있고 재접속 조건이면 조용히 다시 연다.
        let catalog_req = !matches!(
            req,
            Req::Open { .. } | Req::Prepare { .. } | Req::Close | Req::Suspend | Req::NetChanged
        );
        if catalog_req && session.is_some() {
            let (timeout, stale, auto, _) = guard.cfg();
            let call = call_cap(&mut guard);
            let dead_hint = session.as_ref().is_some_and(|s| !s.is_alive());
            let stale_now = stale.as_secs() > 0 && guard.last_ok.elapsed() >= stale;
            let plan =
                crate::sessions::live_plan(false, guard.suspect, dead_hint, stale_now, true, auto);
            if let (true, Some(ep)) = (plan.probe, ep_of(resume.as_ref())) {
                let t = Instant::now();
                // ICMP 보조 판정 없이(TCP 한 번 = 상한이 `probe.timeout_ms` 한 번에 그친다 · 협업 V1 bin97 ③ = ICMP까지 3.5 s).
                if crate::probe::probe_once(
                    &ep.0,
                    ep.1,
                    timeout,
                    false,
                    crate::probe::DEFAULT_DNS_TTL,
                ) != crate::probe::Outcome::Up
                {
                    guard.suspect = true;
                    session = None;
                    if !guard.broken_told {
                        guard.broken_told = true;
                        let m = tf(
                            Msg::ErrServerUnreachable,
                            &[
                                &format!("{}:{}", ep.0, ep.1),
                                &t.elapsed().as_millis().to_string(),
                            ],
                        );
                        send_health(&tx, &*wake, cur_gen, &ep, false, m);
                    }
                } else if plan.reconnect {
                    if let Some(spec) = resume.as_ref() {
                        let default = spec.dialect.unwrap_or(Dialect::Oracle);
                        match catch_unwind(AssertUnwindSafe(|| open_meta(spec, default))) {
                            Ok(Ok(s)) => {
                                session = Some(s);
                                meta_db = None;
                                apply_call_timeout(&mut session, call);
                                guard.suspect = false;
                            }
                            _ => {
                                session = None;
                            }
                        }
                    }
                }
            }
        }
        let used_session = catalog_req && session.is_some();
        META_LAST_ERR.with(|c| *c.borrow_mut() = None);
        // 계측(09-24 "컬럼 캐싱 속도"): 300 ms를 넘는 메타 질의는 stderr에 종류와 시간을 남긴다(개발자 모드 캡처용).
        let t0 = Instant::now();
        let what = req_label(&req);
        let resp = match req {
            Req::Open {
                gen,
                mut spec,
                once,
            } => {
                session = None;
                cur_gen = gen;
                db_epoch = 0;
                offline_only = false;
                // 일회성 비밀번호는 재개용 스펙에 넣지 않는다(이 칸은 유휴 회수도 하지 않는다 — `Explorer::one_time`).
                resume = Some(if once {
                    let mut keep = spec.clone();
                    nsql_core::secret::wipe_opt(&mut keep.password);
                    keep
                } else {
                    spec.clone()
                });
                let default = spec.dialect.unwrap_or(Dialect::Oracle);
                // (비밀번호 자리가 없는 스펙 = `open_meta`가 금고에서 빌리거나, 없으면 서버에 가지 않고 거절한다.)
                let r = if reachable(&spec, guard.cfg().0) {
                    catch_unwind(AssertUnwindSafe(|| open_meta(&spec, default)))
                } else {
                    Ok(Err(DbError {
                        code: None,
                        message: tf(
                            Msg::ErrServerUnreachable,
                            &[
                                &format!(
                                    "{}:{}",
                                    spec.host.clone().unwrap_or_default(),
                                    spec.port.unwrap_or(0)
                                ),
                                "2000",
                            ],
                        ),
                        position: None,
                    }))
                };
                if once {
                    nsql_core::secret::wipe_opt(&mut spec.password);
                }
                let r = match r {
                    Ok(Ok(s)) => {
                        let d = s.dialect();
                        let desc = s.describe();
                        session = Some(s);
                        // ★ 새 접속 = 가드 초기화 + 메타 호출 상한(docs/107 ① · D-265).
                        guard = MetaGuard::new();
                        {
                            let call = call_cap(&mut guard);
                            apply_call_timeout(&mut session, call);
                        }
                        // ★ 서버 정보 1회(101 · D-253): 버전·로그인·현재 DB — 실패는 빈 값(헤더는 호스트:포트만).
                        let info = with_session(&mut session, |s| {
                            nsql_catalog::server_info(s).map_err(err_s)
                        })
                        .unwrap_or_default();
                        base_db = (d == Dialect::Mssql && !info.current_db.is_empty())
                            .then(|| info.current_db.clone());
                        meta_db = base_db.clone();
                        Ok((d, desc, info))
                    }
                    Ok(Err(e)) => Err(e.message),
                    Err(_) => Err("internal: driver panicked".into()),
                };
                Resp::Opened { gen, r }
            }
            Req::Prepare { gen, spec } => {
                session = None;
                cur_gen = gen;
                db_epoch = 0;
                offline_only = false;
                resume = Some(spec);
                // 옛 접속의 기준 DB 를 새 접속에 쓰지 않는다(T-275 D3 · 이 스레드는 `Open` 을 받지 않아 `UseDb` 로만 배운다).
                base_db = None;
                meta_db = None;
                l1_names.clear();
                l1_comments.clear();
                search = None;
                continue;
            }
            Req::Search {
                gen,
                rev,
                matcher,
                limit,
                desc,
                scope,
            } => {
                if gen != cur_gen {
                    continue;
                }
                let hits = search_hits(
                    &l1_names,
                    &l1_comments,
                    &matcher,
                    limit,
                    desc,
                    scope.as_deref(),
                );
                search = Some(LiveSearch {
                    rev,
                    m: matcher,
                    limit,
                    desc,
                    scope,
                });
                let _ = tx.send(Resp::Hits { gen, rev, hits });
                wake();
                continue;
            }
            Req::SearchStop { gen } => {
                if gen == cur_gen {
                    search = None;
                }
                continue;
            }
            Req::Offline { gen } => {
                session = None;
                resume = None;
                cur_gen = gen;
                offline_only = true;
                l1_names.clear();
                l1_comments.clear();
                search = None;
                continue;
            }
            Req::NamesSeed { gen, schema, list } => {
                if gen != cur_gen || l1_names.contains_key(&schema) {
                    continue;
                }
                if let Some(ls) = &search {
                    let one: HashMap<String, Vec<nsql_catalog::NameEntry>> =
                        HashMap::from([(schema.clone(), list.clone())]);
                    let hits = search_hits(
                        &one,
                        &l1_comments,
                        &ls.m,
                        ls.limit,
                        ls.desc,
                        ls.scope.as_deref(),
                    );
                    if !hits.is_empty() {
                        let _ = tx.send(Resp::Hits {
                            gen,
                            rev: ls.rev,
                            hits,
                        });
                        wake();
                    }
                }
                l1_names.insert(schema, list);
                continue;
            }
            Req::NamesUpdate {
                gen,
                schema,
                kind,
                names,
            } => {
                if gen != cur_gen {
                    continue;
                }
                if let Some(v) = l1_names.get_mut(&schema) {
                    v.retain(|e| e.kind != kind);
                    v.extend(names.into_iter().map(|name| nsql_catalog::NameEntry {
                        schema: schema.clone(),
                        kind,
                        name,
                        extra: String::new(),
                    }));
                }
                continue;
            }
            Req::Close => {
                resume = None;
                if let Some(mut s) = session.take() {
                    let _ = s.rollback();
                }
                continue;
            }
            Req::Suspend => {
                if let Some(mut s) = session.take() {
                    let _ = s.rollback();
                }
                continue;
            }
            Req::NetChanged => {
                guard.suspect = true;
                guard.net_told = true;
                continue;
            }
            Req::Schemas { gen, node, opts } => {
                if gen != cur_gen {
                    continue;
                }
                // 기준 DB/스키마로 먼저(⑳ · `UseDb` 뒤 첫 요청이 스키마 목록이면 여기서 따라가야 "현재 스키마"가 새 값).
                switch_db(&mut session, &mut meta_db, &base_db, None);
                let r = with_session(&mut session, |s| {
                    nsql_catalog::schemas_opt(s, opts).map_err(err_s)
                });
                // 현재 스키마는 서버가 안다(SQL Server `SCHEMA_NAME()` = dbo · PG `current_schema()` · Oracle CURRENT_SCHEMA) —
                //   계정 이름과 같은 스키마를 찾던 종전 규칙은 SQL Server·PG에서 비어 완성에 테이블이 0이었다(사용자 09-23).
                let current = with_session(&mut session, |s| {
                    nsql_catalog::current_schema(s).map_err(err_s)
                })
                .ok()
                .filter(|c| !c.is_empty());
                Resp::Schemas {
                    gen,
                    node,
                    r,
                    current,
                }
            }
            Req::Objects {
                gen,
                node,
                schema,
                kind,
                db,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                let r = with_session(&mut session, |s| {
                    nsql_catalog::objects(s, &schema, kind).map_err(err_s)
                });
                Resp::Objects { gen, node, r }
            }
            Req::Databases { gen, node } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, None);
                let r = with_session(&mut session, |s| {
                    nsql_catalog::objects(s, "", ObjectKind::Database).map_err(err_s)
                });
                Resp::Databases { gen, node, r }
            }
            Req::UseDb { gen, db, epoch } => {
                if gen != cur_gen {
                    continue;
                }
                if epoch != db_epoch {
                    db_epoch = epoch;
                    // 줄 선 저장소 요청은 옛 DB 를 보고 보낸 것(인자 요청은 옛 저장소의 id 를 든다) — 새 DB 에서 돌리지 않는다.
                    pending.retain(|r| !is_store_req(r));
                }
                base_db = Some(db);
                // 이름·코멘트 사본 중 스키마 단위는 현재 DB의 것(10-15) — 현재 DB가 바뀌면 버린다(UI는 `set_current_db`가
                // 인덱스를 무효화해 다시 읽는다). `db:<DB>` 단위는 남긴다(T-275 · `keep_on_db_switch`).
                l1_names.retain(|k, _| keep_on_db_switch(k));
                l1_comments.retain(|k, _| keep_on_db_switch(k));
                continue;
            }
            Req::Index {
                gen,
                schema,
                max,
                db,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                // SSMS DB 단위(스키마 "") = 스키마 필터 없이 DB 전체(T-351).
                let scs: &[String] = if schema.is_empty() {
                    &[]
                } else {
                    std::slice::from_ref(&schema)
                };
                let r = with_session(&mut session, |s| {
                    nsql_catalog::name_index(s, scs, max).map_err(err_s)
                });
                // 사본 갱신 + 살아 있는 검색어가 있으면 이 단위 분 일치를 바로(UI는 스캔 없이 삽입만).
                if let Ok((list, _)) = &r {
                    let key = index_key(&schema, db.as_deref());
                    // 대소문자만 다른 옛 단위(`USE appdb` 뒤의 `db:appdb` 와 목록의 `db:APPDB`)는 같은 DB — 둘 다 남으면 일치가 겹친다.
                    l1_names.retain(|k, _| *k == key || !k.eq_ignore_ascii_case(&key));
                    l1_names.insert(key.clone(), list.clone());
                    if let Some(ls) = &search {
                        let one: HashMap<String, Vec<nsql_catalog::NameEntry>> =
                            HashMap::from([(key, list.clone())]);
                        let hits = search_hits(
                            &one,
                            &l1_comments,
                            &ls.m,
                            ls.limit,
                            ls.desc,
                            ls.scope.as_deref(),
                        );
                        if !hits.is_empty() {
                            let _ = tx.send(Resp::Hits {
                                gen,
                                rev: ls.rev,
                                hits,
                            });
                        }
                    }
                }
                Resp::Index { gen, schema, db, r }
            }
            Req::Columns {
                gen,
                node,
                schema,
                table,
                db,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                let r = with_session(&mut session, |s| {
                    nsql_catalog::columns(s, &schema, &table).map_err(err_s)
                });
                Resp::Columns { gen, node, r }
            }
            Req::SubItems {
                gen,
                node,
                owner,
                sub,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(
                    &mut session,
                    &mut meta_db,
                    &base_db,
                    Some(owner.db.as_str()),
                );
                let r = with_session(&mut session, |s| {
                    nsql_catalog::sub_items(s, &owner, sub).map_err(err_s)
                });
                Resp::SubItems { gen, node, r }
            }
            Req::GenSql { gen, spec } => {
                if gen != cur_gen {
                    continue;
                }
                // 메타 세션은 마지막 요청의 DB 에 서 있다 — 객체의 DB(빈 글 = 기준 DB)로 맞추고 만든다(T-275).
                switch_db(
                    &mut session,
                    &mut meta_db,
                    &base_db,
                    Some(spec.owner.db.as_str()),
                );
                let r = with_session(&mut session, |s| {
                    nsql_catalog::generate(s, &spec).map_err(err_s)
                });
                Resp::GenSql { gen, spec, r }
            }
            Req::Details {
                gen,
                owner,
                col,
                opts,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(
                    &mut session,
                    &mut meta_db,
                    &base_db,
                    Some(owner.db.as_str()),
                );
                let r = with_session(&mut session, |s| match &col {
                    Some(c) => nsql_catalog::column_details(s, &owner, c).map_err(err_s),
                    None => nsql_catalog::object_details(s, &owner, opts).map_err(err_s),
                });
                Resp::Details { gen, owner, col, r }
            }
            Req::SchemaComments { gen, schema, db } => {
                if gen != cur_gen {
                    continue;
                }
                // 코멘트는 인덱스와 같은 DB에서(SSMS = 현재 DB · 그 밖 기준 DB · 앞 요청이 다른 DB로 `USE`해 두었을 수 있다 · 10-15).
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                let (tables, cols) = with_session(&mut session, |s| {
                    Ok(nsql_catalog::schema_comments_raw(s, &schema))
                })
                .unwrap_or_default();
                // ★ 설명 포함 검색(10-15): 사본에 쌓고, 살아 있는 검색이 설명을 보면 이 스키마 분 일치를 바로(이름 일치가 섞여도 UI가
                //   이미 있는 자식 이름으로 거른다 · `materialize_hits`).
                let key = index_key(&schema, db.as_deref());
                let by_name: HashMap<String, String> = tables
                    .iter()
                    .filter_map(|(t, c)| c.as_ref().map(|c| (t.to_lowercase(), c.clone())))
                    .collect();
                l1_comments.insert(key.clone(), by_name);
                if let Some(ls) = &search {
                    if ls.desc {
                        if let Some(list) = l1_names.get(&key) {
                            let one: HashMap<String, Vec<nsql_catalog::NameEntry>> =
                                HashMap::from([(key.clone(), list.clone())]);
                            let hits = search_hits(
                                &one,
                                &l1_comments,
                                &ls.m,
                                ls.limit,
                                true,
                                ls.scope.as_deref(),
                            );
                            if !hits.is_empty() {
                                let _ = tx.send(Resp::Hits {
                                    gen,
                                    rev: ls.rev,
                                    hits,
                                });
                            }
                        }
                    }
                }
                Resp::SchemaComments {
                    gen,
                    schema,
                    db,
                    tables,
                    cols,
                }
            }
            Req::Sizes {
                gen,
                schema,
                kind,
                db,
            } => {
                if gen != cur_gen {
                    continue;
                }
                // SSMS(㉕-c): 그 DB로 `USE`한 뒤(메타 세션 추종) 전 스키마 용량.
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                let r = with_session(&mut session, |s| {
                    nsql_catalog::object_sizes(s, &schema, kind).map_err(err_s)
                });
                Resp::Sizes {
                    gen,
                    schema,
                    kind,
                    db,
                    r,
                }
            }
            Req::SizeOne {
                gen,
                schema,
                kind,
                name,
            } => {
                if gen != cur_gen {
                    continue;
                }
                // 스키마 트리의 용량 한 건 = 기준 DB 의 객체(T-275 · 다른 DB 를 읽고 온 세션이면 되돌린다).
                switch_db(&mut session, &mut meta_db, &base_db, None);
                let bytes = with_session(&mut session, |s| {
                    Ok(nsql_catalog::object_size_detail(s, &schema, &name, kind).map(|d| d.0))
                })
                .ok()
                .flatten();
                Resp::SizeOne {
                    gen,
                    schema,
                    kind,
                    name,
                    bytes,
                }
            }
            Req::DbSizes { gen } => {
                if gen != cur_gen {
                    continue;
                }
                let r = with_session(&mut session, |s| {
                    nsql_catalog::database_sizes(s).map_err(err_s)
                });
                Resp::DbSizes { gen, r }
            }
            Req::Comments { gen, owner } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(
                    &mut session,
                    &mut meta_db,
                    &base_db,
                    Some(owner.db.as_str()),
                );
                let (table, cols) = with_session(&mut session, |s| {
                    Ok(nsql_catalog::comments_raw(s, &owner.schema, &owner.name))
                })
                .unwrap_or((None, Vec::new()));
                Resp::Comments {
                    gen,
                    owner,
                    table,
                    cols,
                }
            }
            Req::ColumnsMeta {
                gen,
                schema,
                table,
                urgent: _,
                key,
                pkg,
                db,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                let r = with_session(&mut session, |s| {
                    if pkg {
                        nsql_catalog::package_members(s, &schema, &table)
                            .map(|v| {
                                v.iter()
                                    .map(nsql_catalog::PackageMember::as_column)
                                    .collect()
                            })
                            .map_err(err_s)
                    } else {
                        nsql_catalog::columns(s, &schema, &table).map_err(err_s)
                    }
                });
                Resp::ColumnsMeta {
                    gen,
                    schema,
                    table,
                    r,
                    key,
                }
            }
            Req::ObjectsMeta {
                gen,
                schema,
                kind,
                db,
                key,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                let r = with_session(&mut session, |s| {
                    nsql_catalog::objects(s, &schema, kind).map_err(err_s)
                });
                // 메타 버킷 열쇠 = `key`(다른 DB면 `DB.스키마` · 그 DB의 스키마 목록이면 `DB`).
                Resp::ObjectsMeta {
                    gen,
                    schema: key,
                    kind,
                    r,
                }
            }
            Req::DictMeta { gen, part } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, None);
                let r = with_session(&mut session, |s| {
                    nsql_catalog::dictionary_part(s, part).map_err(err_s)
                });
                Resp::DictMeta { gen, part, r }
            }
            Req::DetailMeta { gen, schema, table } => {
                if gen != cur_gen {
                    continue;
                }
                // ★ 현재 DB 에서 돈다(T-275 D3): `UseDb` 는 `USE` 를 미루므로, 전환 뒤 첫 요청이 상세면 옛 DB 에서 돌았다.
                switch_db(&mut session, &mut meta_db, &base_db, None);
                let r = with_session(&mut session, |s| {
                    nsql_catalog::table_detail(s, &schema, &table).map_err(err_s)
                });
                Resp::DetailMeta {
                    gen,
                    schema,
                    table,
                    r,
                }
            }
            Req::TableEdit {
                gen,
                schema,
                table,
                checks,
                kind,
            } => {
                if gen != cur_gen {
                    continue;
                }
                // 구조 편집은 기준 DB(칸의 현재 DB)의 객체만 연다(다른 DB 는 호스트가 막는다) — 다른 DB 를 읽고 온 세션이면
                // 되돌린 뒤 읽는다(종전 = 마지막 요청의 DB 에서 같은 이름 표를 읽을 수 있었다).
                switch_db(&mut session, &mut meta_db, &base_db, None);
                let r = with_session(&mut session, |s| {
                    match kind {
                        nsql_ddl::EditKind::Sequence => {
                            nsql_catalog::sequence_edit_load(s, &schema, &table)
                        }
                        nsql_ddl::EditKind::View => {
                            nsql_catalog::view_edit_load(s, &schema, &table)
                        }
                        nsql_ddl::EditKind::Table => {
                            nsql_catalog::table_edit_load(s, &schema, &table, &checks)
                        }
                    }
                    .map_err(err_s)
                });
                Resp::TableEdit {
                    gen,
                    schema,
                    table,
                    r,
                }
            }
            Req::Source {
                gen,
                schema,
                kind,
                name,
                title,
                origin,
                qualify,
                db,
                token,
            } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, db.as_deref());
                let r = with_session(&mut session, |s| {
                    nsql_catalog::source_with(
                        s,
                        &schema,
                        kind,
                        &name,
                        nsql_catalog::SourceOpts { qualify },
                    )
                    .map_err(err_s)
                });
                Resp::Source {
                    gen,
                    title,
                    r,
                    origin,
                    db,
                    token,
                }
            }
            Req::Args { gen, id, owner } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(
                    &mut session,
                    &mut meta_db,
                    &base_db,
                    (!owner.db.is_empty()).then_some(owner.db.as_str()),
                );
                let r = with_session(&mut session, |s| {
                    nsql_catalog::sub_items(s, &owner, SubKind::Arguments)
                        .map(|v| v.into_iter().map(|it| (it.name, it.detail)).collect())
                        .map_err(err_s)
                });
                Resp::Args { gen, id, r }
            }
            Req::Live { gen, req } => {
                if gen != cur_gen {
                    continue;
                }
                let r = with_session(&mut session, |s| nsql_run::live::live_query(s, &req));
                Resp::Live { gen, r }
            }
            Req::Blockers { gen, sid } => {
                if gen != cur_gen {
                    continue;
                }
                let r = with_session(&mut session, |s| blockers_query(s, &sid));
                Resp::Blockers { gen, r: (sid, r) }
            }
            Req::RunWatch {
                gen,
                sess,
                run,
                key,
            } => {
                if gen != cur_gen {
                    continue;
                }
                let r = with_session(&mut session, |s| crate::app::runwatch::watch_query(s, &key));
                Resp::RunWatch {
                    gen,
                    r: (sess, run, r),
                }
            }
            Req::Watermark { gen, schemas } => {
                if gen != cur_gen {
                    continue;
                }
                switch_db(&mut session, &mut meta_db, &base_db, None);
                let r = with_session(&mut session, |s| Ok(watermark_query(s, &schemas)))
                    .unwrap_or_default();
                Resp::Watermark { gen, r }
            }
        };
        // ★ 요청 뒤 분류(docs/107 L3): 접속성 오류로 끝났으면 다음 요청이 반드시 판정부터(`suspect`) · 정상이면 마지막 성공 갱신 ·
        //   끊겼다고 알렸던 뒤 첫 성공 = 복귀 알림.
        if used_session {
            let err = META_LAST_ERR.with(|c| c.borrow_mut().take());
            match err {
                Some(e) if crate::probe::is_connection_error(None, &e) => {
                    guard.suspect = true;
                    if let (false, Some(ep)) = (guard.broken_told, ep_of(resume.as_ref())) {
                        guard.broken_told = true;
                        send_health(&tx, &*wake, cur_gen, &ep, false, e);
                    }
                }
                Some(_) => {}
                None => {
                    guard.last_ok = Instant::now();
                    if let (true, Some(ep)) = (guard.broken_told, ep_of(resume.as_ref())) {
                        guard.broken_told = false;
                        guard.net_told = false;
                        send_health(&tx, &*wake, cur_gen, &ep, true, String::new());
                    } else if let (true, Some(ep)) = (guard.net_told, ep_of(resume.as_ref())) {
                        // 의심(L0)이 성공으로 풀렸다 — 레지스트리 Suspect → Alive(알림 없음).
                        guard.net_told = false;
                        send_health(&tx, &*wake, cur_gen, &ep, true, String::new());
                    }
                }
            }
        }
        let ms = t0.elapsed().as_millis();
        // 인덱스·검색은 늘 남긴다(스키마당 1줄 · 09-25 "검색이 끝나지 않는다" 진단).
        // `NSQL_TRACE_META=1` = 전 요청(결과 상태 포함 · 10-01 ⑭ 진단).
        let trace_all = std::env::var_os("NSQL_TRACE_META").is_some();
        if trace_all
            || ms >= 300
            || what.starts_with("columns")
            || what.starts_with("detail")
            || what.starts_with("index")
        {
            eprintln!(
                "[meta] {what} took {ms} ms{}",
                if trace_all {
                    resp_tag(&resp)
                } else {
                    String::new()
                }
            );
        }
        if tx.send(stamp_db(resp, db_epoch)).is_err() {
            break;
        }
        wake();
    }
}

/// 접속 전 빠른 판정(호스트:포트 TCP · 상한 = `probe.timeout_ms` — 종전 고정 2 s · docs/107 P1 "≤ probe.timeout_ms" · 파일 방언은 해당 없음).
fn reachable(spec: &ConnectSpec, timeout: Duration) -> bool {
    // SSH 터널 접속 = 원래 호스트는 직접 닿지 않는 것이 정상 → 판정 없이 통과(T-345).
    if spec.direct_endpoint().is_none() {
        return true;
    }
    match (&spec.host, spec.port) {
        (Some(h), Some(p)) => {
            crate::probe::probe_once(h, p, timeout, false, Duration::ZERO)
                == crate::probe::Outcome::Up
        }
        _ => true,
    }
}

/// ★ 검색 판정(스레드 · 85 §6): 스키마 사본 전부에서 이름이 매처에 맞는 것(상한 `limit`) — 순수 함수(시험).
///   `desc`(10-15 · 설명 포함)면 이름이 안 맞는 객체는 `comments`(스키마 → 소문자 이름 → 코멘트)의 설명으로 한 번 더 판정한다 —
///   종류·용량 술어는 같은 사실로(`type:view 재고` = 뷰이면서 이름 또는 설명에 '재고').
/// 검색 일치 한 건 = (DB · 스키마 · 종류 · 이름) — DB는 SSMS DB 단위일 때만(그 밖 빈 문자열 · 10-15 T-351).
pub(crate) type Hit = (String, String, ObjectKind, String);

/// 스레드의 살아 있는 검색(85 §6 · 10-15): 검색어 세대 · 매처 · 상한 · 설명 포함 · 범위(단위 열쇠 · None = 전부).
struct LiveSearch {
    rev: u64,
    m: crate::filterbar::Matcher,
    limit: usize,
    desc: bool,
    scope: Option<Vec<String>>,
}

/// ★ 인덱스·코멘트 단위 열쇠(10-15 · T-351): 비SSMS = 스키마 · SSMS = `db:<DB>`(스키마 "" + DB · DB당 스키마 필터 없는 질의 1회).
fn index_key(schema: &str, db: Option<&str>) -> String {
    if schema.is_empty() {
        format!("db:{}", db.unwrap_or(""))
    } else {
        schema.to_string()
    }
}

/// 단위 열쇠가 DB 단위면 그 DB 이름.
fn unit_db(key: &str) -> Option<&str> {
    key.strip_prefix("db:")
}

/// 단위 열쇠 → 요청 인자(스키마 · DB).
fn unit_parts(key: &str) -> (String, Option<String>) {
    match unit_db(key) {
        Some(d) => (String::new(), Some(d.to_string())),
        None => (key.to_string(), None),
    }
}

/// 검색 답을 기다리는 상한(T-209 구멍 3): 판정은 질의 없는 ms 단위 일이라 이 안에 오지 않으면 스레드가 답하지 못하는 것으로 보고
/// "진행 중"을 푼다(영영 바쁨 = 호스트의 빠른 타이머가 계속 도는 것을 막는 안전판 · 사용자 설정 대상 아님).
const HITS_WAIT_MAX: Duration = Duration::from_secs(3);

fn search_hits(
    names: &HashMap<String, Vec<nsql_catalog::NameEntry>>,
    comments: &HashMap<String, HashMap<String, String>>,
    m: &crate::filterbar::Matcher,
    limit: usize,
    desc: bool,
    scope: Option<&[String]>,
) -> Vec<Hit> {
    let mut out = Vec::new();
    let mut schemas: Vec<&String> = names.keys().collect();
    schemas.sort_by(|a, b| nexa_ctl::natural::cmp_names(a, b));
    'outer: for sc in schemas {
        // 범위(10-15): 단위 열쇠가 범위 밖이면 통째로 건너뛴다(현재 스키마/DB만).
        if scope.is_some_and(|keys| !keys.iter().any(|k| k == sc)) {
            continue;
        }
        let db = unit_db(sc).unwrap_or("").to_string();
        let cm = if desc { comments.get(sc) } else { None };
        for e in &names[sc] {
            let kind = format!("{:?}", e.kind).to_lowercase();
            let facts = crate::filterbar::NodeFacts {
                text: &e.name,
                kind: Some(&kind),
                size: None,
                fields: &[],
            };
            // 코멘트 열쇠 = DB 단위면 `스키마.이름`(카탈로그가 그렇게 돌려준다) · 그 밖 이름.
            let ck = if db.is_empty() {
                e.name.to_lowercase()
            } else {
                format!("{}.{}", e.schema, e.name).to_lowercase()
            };
            let hit = m.matches_facts(&facts)
                || cm.and_then(|c| c.get(&ck)).is_some_and(|d| {
                    m.matches_facts(&crate::filterbar::NodeFacts {
                        text: d,
                        kind: Some(&kind),
                        size: None,
                        fields: &[],
                    })
                });
            if hit {
                out.push((db.clone(), e.schema.clone(), e.kind, e.name.clone()));
                if out.len() >= limit {
                    break 'outer;
                }
            }
        }
    }
    out
}

/// 메타 저장소를 읽은 계정의 열쇠(T-264 S1): 계정 + 역할(같은 이름이라도 SYSDBA 와 일반 접속은 보이는 것이 다르다) · 소문자.
fn meta_user_key(spec: &ConnectSpec) -> String {
    format!(
        "{}\u{1f}{}",
        spec.user.as_deref().unwrap_or_default().to_lowercase(),
        spec.role.as_deref().unwrap_or_default().to_lowercase()
    )
}

/// 보관한 DB 하나(T-275 D3): 소문자 DB 이름 · 정규화한 저장소 · 그 DB 에서의 현재 스키마.
struct ParkedDb {
    db: String,
    meta: nsql_run::meta::MetaStore,
    server_schema: Option<String>,
}

/// DB 전환 계측(T-275 D2): 전환 시각에서 스키마 목록 도착 · 첫 버킷 적재까지의 ms(마지막 전환 것 · 없으면 None).
#[derive(Default)]
struct DbTrace {
    at: Option<Instant>,
    restored: bool,
    schemas_ms: Option<u32>,
    bucket_ms: Option<u32>,
}

/// 메타 저장소(현재 DB 의 버킷 · 컬럼 · 상세 · 인자 · 스키마 코멘트)로 들어가는 요청인가 — DB 가 바뀌면 줄 선 것은 버린다.
fn is_store_req(r: &Req) -> bool {
    matches!(
        r,
        Req::ObjectsMeta { .. }
            | Req::ColumnsMeta { .. }
            | Req::DetailMeta { .. }
            | Req::Args { .. }
            | Req::SchemaComments { .. }
            | Req::Watermark { .. }
    )
}

/// ★ 저장소 응답에 "질의가 돈 때의 DB 전환 세대"를 싣는다(T-275 D1.b) — `USE` 는 세대(gen)를 올리지 않아 옛 DB 의 늦은 응답
/// (열쇠 `dbo`)이 새 DB 버킷에 들어갈 수 있었다. 받는 쪽(`drain`)이 지금 세대와 다르면 버린다.
/// 노드 응답 중 **저장소에도 넣는 셋**(객체 목록 · 컬럼 · 이름 인덱스)도 싣는다 — 스키마 트리(`explorer.mssql_tree=schema`)의
/// 노드는 DB 를 몰라 옛 DB 의 늦은 목록이 새 DB 의 `dbo` 버킷을 채웠다(읽음으로 표시돼 다시 읽지도 않는다). 받는 쪽은
/// 이 셋을 버리지 않고 **저장소에만 넣지 않는다**([`stale_pass`] · 기다림 표식은 걷어야 한다).
fn stamp_db(resp: Resp, epoch: u32) -> Resp {
    if matches!(
        resp,
        Resp::ObjectsMeta { .. }
            | Resp::Objects { .. }
            | Resp::Columns { .. }
            | Resp::Index { .. }
            | Resp::ColumnsMeta { .. }
            | Resp::DetailMeta { .. }
            | Resp::Args { .. }
            | Resp::SchemaComments { .. }
            | Resp::Watermark { .. }
    ) {
        Resp::InDb {
            epoch,
            inner: Box::new(resp),
        }
    } else {
        resp
    }
}

/// 옛 DB 전환 세대의 응답을 어떻게 할지(T-275) — `None` = 버린다 · `Some(stale)` = 반영하되 `stale` 이면 저장소에는 넣지 않는다.
/// - 객체 목록 · 컬럼(노드 응답): 내려보낸다 — 기다림 표식(`node_reqs` · `loading_since` · `completing`)을 걷어야 압축이
///   막히지 않는다. 트리에는 그대로 붙고(곧 스키마 응답이 트리를 바꾼다) 저장소 판정은 받는 쪽이 `stale` 로 한다.
/// - 이름 인덱스: DB 를 적어 보낸 것(`db:<DB>` 단위)은 세대가 달라도 내용이 맞다 → 그대로. DB 없는 것(스키마 단위)은 버린다.
/// - 그 밖(저장소 응답)은 버린다.
fn stale_pass(resp: &Resp) -> Option<bool> {
    match resp {
        Resp::Objects { .. } | Resp::Columns { .. } => Some(true),
        Resp::Index { db: Some(_), .. } => Some(false),
        _ => None,
    }
}

/// 현재 DB 가 바뀔 때 스레드의 이름 · 코멘트 사본에서 남길 단위(T-275): `db:<DB>` 단위는 DB 이름이 열쇠라 전환과 무관하게
/// 맞다(버리면 검색 중 전환 때 일치가 비고 모든 DB 를 다시 읽는다) · 스키마 단위는 "현재 DB 의 스키마"라 버린다.
fn keep_on_db_switch(key: &str) -> bool {
    unit_db(key).is_some()
}

/// L1 디스크 캐시의 파일 열쇠(T-275 D1.e): 접속 때의 DB 면 접속 열쇠 그대로(종전 파일 유지) · `USE` 로 옮긴 DB 는 그 이름을 더한다
/// (D-250 "디스크 키에 DB 포함"을 전환 뒤에도 — 종전엔 A 의 파일을 B 에서 읽고 썼다).
fn disk_key(conn_key: &str, conn_db: &str, cur_db: Option<&str>) -> String {
    match cur_db {
        Some(db) if !db.eq_ignore_ascii_case(conn_db) => {
            format!("{conn_key}\u{1f}use={}", db.to_lowercase())
        }
        _ => conn_key.to_string(),
    }
}

/// 진단용(`NSQL_TRACE_META`): 응답의 결과 상태 한 조각.
fn resp_tag(r: &Resp) -> String {
    match r {
        Resp::ObjectsMeta {
            r, schema, kind, ..
        } => match r {
            Ok(v) => format!(" → {schema} {kind:?} ok {}", v.len()),
            Err(e) => format!(" → {schema} {kind:?} ERR {e}"),
        },
        Resp::ColumnsMeta { r, key, .. } => match r {
            Ok(v) => format!(" → {}.{} ok {}", key.0, key.1, v.len()),
            Err(e) => format!(" → {}.{} ERR {e}", key.0, key.1),
        },
        Resp::Objects { r, .. } => match r {
            Ok(v) => format!(" ok {}", v.len()),
            Err(e) => format!(" ERR {e}"),
        },
        _ => String::new(),
    }
}

/// ★ 메타 세션의 DB 전환(101 §4 · SQL Server만): 요청의 `db`(None/빈 = 연결의 기준 DB `base`)가 지금 메타 세션의 DB(`meta_db`)와
/// 다르면 `USE`(드라이버 `set_option("schema")`) — 같으면 왕복 0. 기존 카탈로그 함수(`sys.*` · `OBJECT_DEFINITION`)가 그대로
/// 다른 DB에서 동작한다(3부 이름 재작성 없음).
fn switch_db(
    session: &mut Option<Box<dyn Session>>,
    meta_db: &mut Option<String>,
    base: &Option<String>,
    want: Option<&str>,
) {
    let Some(s) = session.as_mut() else { return };
    // SQL Server = DB(`USE`) · Oracle = 스키마(`ALTER SESSION SET CURRENT_SCHEMA`) · PG = search_path · MySQL = DB —
    // 드라이버 `set_option("schema")`가 방언별로 안다(10-01 ⑮). 파일 방언은 없음.
    // ClickHouse는 `USE db` = 데이터베이스 전환이 있다(드라이버 `set_option("schema")`) → 파일 방언 목록에 넣지 않는다.
    if matches!(
        s.dialect(),
        Dialect::Sqlite | Dialect::Odbc | Dialect::Duckdb
    ) {
        return;
    }
    let target = match want.filter(|d| !d.is_empty()) {
        Some(d) => d.to_string(),
        None => match base {
            Some(b) => b.clone(),
            None => return,
        },
    };
    if meta_db.as_deref() == Some(target.as_str()) {
        return;
    }
    if s.set_option("schema", &target).is_ok() {
        *meta_db = Some(target);
    }
}

fn with_session<T>(
    session: &mut Option<Box<dyn Session>>,
    f: impl FnOnce(&mut dyn Session) -> Result<T, String>,
) -> Result<T, String> {
    let Some(s) = session.as_mut() else {
        return Err(t(Msg::ExpNotConnected).to_string());
    };
    let r = match catch_unwind(AssertUnwindSafe(|| f(s.as_mut()))) {
        Ok(r) => r,
        Err(_) => Err("internal: catalog panicked".into()),
    };
    if let Err(e) = &r {
        META_LAST_ERR.with(|c| *c.borrow_mut() = Some(e.clone()));
    }
    r
}

/// ★ 현재 스키마 판정(순수 · 09-23): 서버가 알려 준 값(목록에 있을 때) → 접속 계정과 같은 이름 → 방언 기본(`public` · `dbo` ·
/// `main`) → 스키마가 하나뿐이면 그것. 대소문자 무시 · 반환은 목록의 표기.
fn pick_current_schema(list: &[String], server: Option<&str>, user: &str) -> Option<String> {
    let find = |name: &str| {
        (!name.is_empty())
            .then(|| list.iter().find(|s| s.eq_ignore_ascii_case(name)).cloned())
            .flatten()
    };
    server
        .and_then(find)
        .or_else(|| find(user))
        .or_else(|| find("public"))
        .or_else(|| find("dbo"))
        .or_else(|| find("main"))
        .or_else(|| (list.len() == 1).then(|| list[0].clone()))
}

/// 종류 폴더 라벨(i18n · 방언별 이름 = DBeaver: Oracle·SQL Server "Table Triggers" · SQL Server·PG "Data Types" · 83 §1).
fn folder_label(dialect: Option<Dialect>, kind: ObjectKind) -> String {
    let msg = match (dialect, kind) {
        (Some(Dialect::Oracle | Dialect::Mssql), ObjectKind::Trigger) => Msg::ExpTableTriggers,
        (Some(Dialect::Mssql | Dialect::Postgres), ObjectKind::Type) => Msg::ExpDataTypes,
        // SSMS 용어(101 §2): 저장 프로시저 · 데이터베이스 트리거.
        (Some(Dialect::Mssql), ObjectKind::Procedure) => Msg::ExpStoredProcedures,
        (Some(Dialect::Mssql), ObjectKind::SchemaTrigger) => Msg::ExpDbTriggers,
        _ => folder_msg(kind),
    };
    t(msg).to_string()
}

/// 하위 폴더 라벨(i18n · DBMS 용어라 영어 그대로).
pub(crate) fn sub_msg(sub: SubKind) -> Msg {
    match sub {
        SubKind::Columns => Msg::SubColumns,
        SubKind::Constraints => Msg::SubConstraints,
        SubKind::UniqueKeys => Msg::SubUniqueKeys,
        SubKind::CheckConstraints => Msg::SubCheckConstraints,
        SubKind::ForeignKeys => Msg::SubForeignKeys,
        SubKind::References => Msg::SubReferences,
        SubKind::Indexes => Msg::SubIndexes,
        SubKind::Triggers => Msg::SubTriggers,
        SubKind::Partitions => Msg::SubPartitions,
        SubKind::Dependencies => Msg::SubDependencies,
        SubKind::Rules => Msg::SubRules,
        SubKind::Policies => Msg::SubPolicies,
        SubKind::ExtendedProperties => Msg::SubExtendedProperties,
        SubKind::Arguments => Msg::SubArguments,
        SubKind::Attributes => Msg::SubAttributes,
        SubKind::Methods => Msg::SubMethods,
        SubKind::Procedures => Msg::SubProcedures,
        SubKind::Functions => Msg::SubFunctions,
        SubKind::Catalogs => Msg::SubCatalogs,
        SubKind::LinkedTables => Msg::SubLinkedTables,
    }
}

/// 종류 폴더 라벨(i18n).
fn folder_msg(kind: ObjectKind) -> Msg {
    match kind {
        ObjectKind::Table => Msg::ExpTables,
        ObjectKind::View => Msg::ExpViews,
        ObjectKind::MaterializedView => Msg::ExpMatViews,
        ObjectKind::Procedure => Msg::ExpProcedures,
        ObjectKind::Function => Msg::ExpFunctions,
        ObjectKind::Package => Msg::ExpPackages,
        ObjectKind::PackageBody => Msg::ExpPackageBodies,
        ObjectKind::Sequence => Msg::ExpSequences,
        ObjectKind::Trigger => Msg::ExpTriggers,
        ObjectKind::Index => Msg::ExpIndexes,
        ObjectKind::Synonym => Msg::ExpSynonyms,
        ObjectKind::Type => Msg::ExpTypes,
        ObjectKind::ExternalTable => Msg::ExpExternalTables,
        ObjectKind::ForeignTable => Msg::ExpForeignTables,
        ObjectKind::Aggregate => Msg::ExpAggregates,
        ObjectKind::Queue => Msg::ExpQueues,
        ObjectKind::DbLink => Msg::ExpDbLinks,
        ObjectKind::JavaClass => Msg::ExpJava,
        ObjectKind::Job => Msg::ExpJobs,
        ObjectKind::SchedulerJob => Msg::ExpSchedulerJobs,
        ObjectKind::SchedulerProgram => Msg::ExpSchedulerPrograms,
        ObjectKind::SchemaTrigger => Msg::ExpSchemaTriggers,
        ObjectKind::Extension => Msg::ExpExtensions,
        ObjectKind::EventTrigger => Msg::ExpEventTriggers,
        ObjectKind::Database => Msg::ExpDatabases,
        ObjectKind::DbUser => Msg::ExpDbUsers,
        ObjectKind::DbRole => Msg::ExpDbRoles,
        ObjectKind::LinkedServer => Msg::ExpLinkedServers,
        ObjectKind::Schema => Msg::ExpDbSchemas,
        ObjectKind::Login => Msg::ExpSrvLogins,
        ObjectKind::ServerRole => Msg::ExpServerRoles,
        ObjectKind::Credential => Msg::ExpCredentials,
        ObjectKind::CryptoProvider => Msg::ExpCryptoProviders,
        ObjectKind::ServerAudit => Msg::ExpAudits,
        ObjectKind::AuditSpec => Msg::ExpAuditSpecs,
        ObjectKind::BackupDevice => Msg::ExpBackupDevices,
        ObjectKind::Endpoint => Msg::ExpEndpoints,
        ObjectKind::ServerTrigger => Msg::ExpServerTriggers,
        ObjectKind::Filegroup => Msg::ExpFilegroups,
        ObjectKind::PartitionScheme => Msg::ExpPartitionSchemes,
        ObjectKind::PartitionFunction => Msg::ExpPartitionFunctions,
        ObjectKind::DbSnapshot => Msg::ExpDbSnapshots,
    }
}

/// 종류별 칩 색(작은 사각형 — 글리프 대신 · 폰트 무관).
fn kind_color(kind: ObjectKind, th: &Theme) -> Color {
    match kind {
        ObjectKind::Table => th.accent,
        ObjectKind::View | ObjectKind::MaterializedView => th.syn_string,
        ObjectKind::Procedure
        | ObjectKind::Function
        | ObjectKind::Package
        | ObjectKind::PackageBody => th.syn_keyword,
        ObjectKind::Trigger | ObjectKind::SchemaTrigger | ObjectKind::EventTrigger => th.warn,
        ObjectKind::ExternalTable | ObjectKind::ForeignTable => th.accent,
        ObjectKind::Database
        | ObjectKind::DbUser
        | ObjectKind::DbRole
        | ObjectKind::LinkedServer
        | ObjectKind::Schema
        | ObjectKind::Login
        | ObjectKind::ServerRole
        | ObjectKind::Credential
        | ObjectKind::CryptoProvider
        | ObjectKind::ServerAudit
        | ObjectKind::AuditSpec
        | ObjectKind::BackupDevice
        | ObjectKind::Endpoint
        | ObjectKind::ServerTrigger
        | ObjectKind::Filegroup
        | ObjectKind::PartitionScheme
        | ObjectKind::PartitionFunction
        | ObjectKind::DbSnapshot => th.text_dim,
        ObjectKind::Aggregate => th.syn_keyword,
        ObjectKind::Sequence
        | ObjectKind::Index
        | ObjectKind::Synonym
        | ObjectKind::Type
        | ObjectKind::Queue
        | ObjectKind::DbLink
        | ObjectKind::JavaClass
        | ObjectKind::Job
        | ObjectKind::SchedulerJob
        | ObjectKind::SchedulerProgram
        | ObjectKind::Extension => th.syn_number,
    }
}

/// 잎 항목 아이콘(카탈로그 힌트 → 탐색기 아이콘 종류).
fn sub_icon_kind(icon: SubIcon) -> IconKind {
    match icon {
        SubIcon::Column | SubIcon::Argument | SubIcon::Attribute => IconKind::Column,
        SubIcon::Key | SubIcon::Check | SubIcon::ForeignKey => IconKind::Constraint,
        SubIcon::Reference | SubIcon::Dependency => IconKind::Synonym,
        SubIcon::Index => IconKind::Index,
        SubIcon::Trigger => IconKind::Trigger,
        SubIcon::Partition => IconKind::Partition,
        SubIcon::Rule | SubIcon::Policy => IconKind::Rule,
        SubIcon::Property => IconKind::Property,
        SubIcon::Method | SubIcon::Procedure => IconKind::Procedure,
        SubIcon::Function => IconKind::Function,
    }
}

/// ★ T-191(09-24 게이트의 간헐 SIGSEGV): 메타 스레드를 떼어 둔 채 시험 프로세스가 끝나면, 스레드가 아직 정리 중일 때 런타임이
/// 내려가 죽는 일이 있었다 → **시험 빌드에서만** 요청 채널을 닫고 두 스레드가 끝나기를 기다린다(시험의 메타 스레드는 접속이 없어
/// 곧바로 끝난다). 실제 앱은 기다리지 않는다 — 긴 질의에 갇힌 메타 스레드가 창 닫기·종료를 붙잡으면 안 된다(즉시 해제 규약 09-16).
impl Drop for Explorer {
    fn drop(&mut self) {
        if !cfg!(test) {
            return;
        }
        // 보내는 쪽을 버려 채널을 닫는다(빈 채널로 바꿔치기) → `recv`가 끝나 스레드가 나온다.
        self.tx = mpsc::channel().0;
        self.tx_bg = mpsc::channel().0;
        for h in self.meta_threads.drain(..) {
            let _ = h.join();
        }
    }
}

impl Explorer {
    /// 메타 스레드 **둘** 시작(급한 것 · 백그라운드 — 요청 채널 둘 · 응답 채널 하나).
    /// ★ 09-24(사용자 "테이블 1개 컬럼 캐싱이 느리다"): 우선순위 큐로도 **실행 중인** 긴 질의(스키마 미리 읽기 `ALL_OBJECTS` · 사전
    ///   `ALL_VIEWS`)는 끊지 못해 그 뒤에 섰다 → 미리 읽기·선적재는 **자기 세션**(`nsql-explorer-bg` · 첫 요청 때 연다)에서 돌리고
    ///   트리·팝업이 기다리는 요청은 급한 세션이 즉시 처리한다. 연결 +1은 백그라운드 요청이 실제로 있을 때만(26 §8).
    fn spawn_meta(
        wake: &Arc<Mutex<Box<dyn Fn() + Send>>>,
    ) -> (
        mpsc::Sender<Req>,
        mpsc::Sender<Req>,
        mpsc::Receiver<Resp>,
        Vec<std::thread::JoinHandle<()>>,
    ) {
        let (tx, req_rx) = mpsc::channel::<Req>();
        let (tx_bg, bg_rx) = mpsc::channel::<Req>();
        let (resp_tx, rx) = mpsc::channel::<Resp>();
        let resp_bg = resp_tx.clone();
        let mk_wake = |w: Arc<Mutex<Box<dyn Fn() + Send>>>| -> Box<dyn Fn() + Send> {
            Box::new(move || {
                if let Ok(f) = w.lock() {
                    f();
                }
            })
        };
        let wake_fn = mk_wake(Arc::clone(wake));
        let mut threads = Vec::with_capacity(2);
        threads.extend(
            std::thread::Builder::new()
                .name("nsql-explorer".into())
                .spawn(move || meta_thread(req_rx, resp_tx, wake_fn, false)),
        );
        let wake_bg = mk_wake(Arc::clone(wake));
        threads.extend(
            std::thread::Builder::new()
                .name("nsql-explorer-bg".into())
                .spawn(move || meta_thread(bg_rx, resp_bg, wake_bg, true)),
        );
        (tx, tx_bg, rx, threads)
    }

    pub(crate) fn new(wake: Box<dyn Fn() + Send>, visible: bool) -> Self {
        let wake = Arc::new(Mutex::new(wake));
        let (tx, tx_bg, rx, meta_threads) = Self::spawn_meta(&wake);
        let mut e = Explorer {
            nodes: Vec::new(),
            err_text: HashMap::new(),
            owner_over: HashMap::new(),
            tombs: 0,
            node_reqs: 0,
            bounds: Rect::default(),
            scale: 1.0,
            scroll: 0,
            bars: ScrollBars::new(),
            selected: None,
            caret: None,
            hover: None,
            hover_fade: IntentFade::with_speed(FadeSpeed::Slow),
            tx,
            tx_bg,
            rx,
            meta_threads,
            wake,
            gen: 0,
            dialect: None,
            conn_desc: String::new(),
            server_schema: None,
            intel_buckets: Vec::new(),
            pending_cols: Vec::new(),
            missing_cols: HashSet::new(),
            routines: true,
            preload: true,
            profile_name: String::new(),
            endpoint: String::new(),
            menu: CtxMenu::new(),
            actions: Vec::new(),
            last_click: None,
            dblclick_ms: DBLCLICK_MS,
            visible,
            focused: false,
            icons_on: true,
            sizes_on: true,
            sizes: HashMap::new(),
            sizes_loaded: HashSet::new(),
            sizes_pending: HashSet::new(),
            size_zero_hide: false,
            size_want: Vec::new(),
            soft_redo: HashSet::new(),
            db_sizes: HashMap::new(),
            reveal: None,
            reveal_done: false,
            icon_cache: HashMap::new(),
            detail_cache: nsql_run::meta::L3Cache::new(),
            detail_invalidated: Vec::new(),
            brand_cache: HashMap::new(),
            rows_cache: Vec::new(),
            menu_target: None,
            meta: nsql_run::meta::MetaStore::new(64 << 20),
            font_px: ICON_REF_FONT_PX,
            source_pending: false,
            broken_since: None,
            priv_broken: 0,
            source_since: None,
            source_name: String::new(),
            source_extra: String::new(),
            source_db: String::new(),
            source_queued: None,
            source_token: 0,
            row_px: 0,
            dots_step: 0,
            grouped: false,
            conn_db: String::new(),
            server_info: nsql_catalog::ServerInfo::default(),
            current_db: None,
            ssms: true,
            show_system_dbs: true,
            conn_user: String::new(),
            meta_users: Vec::new(),
            private_tabs: Vec::new(),
            tab_count: 0,
            filter_keep: None,
            filter_hits: 0,
            filter_direct: HashSet::new(),
            filter_tokens: Vec::new(),
            filter: None,
            filter_expanded: std::collections::HashSet::new(),
            filter_expand: false,
            gen_opts: GenOpts::default(),
            source_qualify: true,
            quote_always: false,
            shift: false,
            drag: None,
            menu_items: Vec::new(),
            menu_text_w: 0,
            schema_opts: SchemaOpts::default(),
            users: Vec::new(),
            rebinding: false,
            typeahead: nexa_ctl::TypeAhead::default(),
            ta_cfg: TypeAheadCfg::default(),
            now_hint: 0,
            loading_since: HashMap::new(),
            load_timeout_ms: 15_000,
            tooltip: true,
            live_results: Vec::new(),
            live_inflight: false,
            blockers_results: Vec::new(),
            run_watch_results: Vec::new(),
            run_watch_inflight: HashSet::new(),
            blockers_inflight: false,
            offline: false,
            suspended: false,
            one_time: false,
            last_used: Instant::now(),
            menu_host: Rect::default(),
            clip: None,
            scroll_x: 0,
            content_w: 0,
            header_w: 0,
            soft: HashSet::new(),
            soft_again: HashSet::new(),
            index_done: HashSet::new(),
            index_q: VecDeque::new(),
            index_inflight: None,
            index_truncated: false,
            index_errs: Vec::new(),
            hits_capped: false,
            hits_wait: None,
            urgent_buckets: HashMap::new(),
            index_cfg: IndexCfg::default(),
            index_last_at: None,
            warm_q: VecDeque::new(),
            warm_inflight: None,
            meta_only_changed: false,
            warm_last: None,
            warm_sent: 0,
            comment_q: VecDeque::new(),
            comment_inflight: None,
            desc_comments_done: HashSet::new(),
            desc_comments: HashMap::new(),
            cache_path: None,
            cache_saved: false,
            cache_id: String::new(),
            cache_db: String::new(),
            cache_key: String::new(),
            db_epoch: 0,
            db_park: Vec::new(),
            db_keep: 4,
            meta_tainted: false,
            db_trace: DbTrace::default(),
            complete_q: VecDeque::new(),
            completing: None,
            batching: false,
            filter_rev: 0,
            lower_labels: Vec::new(),
            fresh: Vec::new(),
            highlight_ms: 2000,
            missing_at: HashMap::new(),
            present_tried: HashSet::new(),
            watermarks: HashMap::new(),
            wm_inflight: false,
        };
        e.reset_tree();
        e
    }

    fn reset_tree(&mut self) {
        self.soft.clear();
        self.soft_again.clear();
        self.size_want.clear();
        self.soft_redo.clear();
        self.lower_labels.clear();
        self.index_reset();
        self.complete_q.clear();
        self.completing = None;
        self.warm_q.clear();
        self.warm_inflight = None;
        self.warm_sent = 0;
        self.comment_q.clear();
        self.comment_inflight = None;
        self.desc_comments_done.clear();
        self.desc_comments.clear();
        self.sizes.clear();
        self.sizes_loaded.clear();
        self.sizes_pending.clear();
        self.db_sizes.clear();
        self.fresh.clear();
        self.missing_at.clear();
        self.watermarks.clear();
        self.wm_inflight = false;
        self.meta.clear();
        self.db_park.clear();
        self.meta_tainted = false;
        self.db_trace = DbTrace::default();
        self.server_schema = None;
        self.intel_buckets.clear();
        self.nodes = vec![Slot {
            kind: Kind::Root,
            children: Vec::new(),
            state: LoadState::Idle,
            parent: NO_PARENT,
            depth: 0,
            expanded: false,
            expandable: false,
        }];
        self.err_text.clear();
        self.owner_over.clear();
        self.tombs = 0;
        self.selected = None;
        self.hover = None;
        // 옛 트리의 인덱스를 든 나머지 보유처(새 노드를 가리키지 않게).
        self.caret = None;
        self.last_click = None;
        self.drag = None;
        self.filter_keep = None;
        self.filter_expanded.clear();
        self.rows_cache.clear();
        self.loading_since.clear();
        self.menu_target = None;
        self.hover_fade.jump(None);
        self.scroll = 0;
    }

    /// 트리 글꼴 크기(논리 px) — 아이콘 = 16 × (글꼴/17) × 배율.
    pub(crate) fn set_font_px(&mut self, px: f32) {
        self.font_px = px.max(1.0);
    }

    /// 용량 표시 켬/끔 — 끄면 읽어 둔 값도 비운다(다시 켜면 폴더를 읽을 때 다시 채운다).
    pub(crate) fn set_size_zero_hide(&mut self, hide: bool) {
        self.size_zero_hide = hide;
    }

    pub(crate) fn set_sizes(&mut self, on: bool) {
        self.sizes_on = on;
        if !on {
            self.sizes.clear();
            self.sizes_loaded.clear();
            self.sizes_pending.clear();
            self.db_sizes.clear();
        }
    }

    /// 용량을 보일 종류(테이블 · MV · 인덱스).
    fn sizeable(kind: ObjectKind) -> bool {
        matches!(
            kind,
            ObjectKind::Table | ObjectKind::MaterializedView | ObjectKind::Index
        )
    }

    /// ★ 단위별 색(사용자 09-30 재지정 · 도형 없이 **텍스트 색만**): B 연한 회색 · K 진한 회색 · M 검정 · G 연한 오렌지 ·
    ///   T 진한 주황(벽돌색) · P(마지막) 완전 빨강. 어두운 테마는 회색 계열만 뒤집는다(검정 → 흰색). (09-30 재조정 "G 더 진하게 ·
    ///   흐리멍텅": B 회색 600 · K 회색 800 · G 오렌지 700.)
    fn size_color(unit: usize, th: &Theme) -> nexa_ctl::Color {
        const LIGHT: [u32; 6] = [
            0x0075_7575,
            0x0042_4242,
            0x0021_2121,
            0x00EF_6C00,
            0x00BF_360C,
            0x00FF_0000,
        ];
        const DARK: [u32; 6] = [
            0x009E_9E9E,
            0x00E0_E0E0,
            0x00FF_FFFF,
            0x00FF_A726,
            0x00FF_7043,
            0x00FF_1744,
        ];
        let p = if th.is_dark { &DARK } else { &LIGHT };
        nexa_ctl::Color(p[unit.min(5)])
    }

    /// 행 오른쪽에 보일 용량 글(없으면 None): 객체 = 자기 값 · 폴더 = 그 종류 합 · 스키마 = 읽힌 종류(테이블·MV·인덱스) 합. 순수.
    fn size_text(&self, i: usize, parent: usize) -> Option<(String, usize, bool)> {
        let n = &self.nodes[i];
        let full = self.full(i);
        let Some(bytes) = self.size_bytes(i, parent) else {
            // ★ 읽는 중(사용자 11-19): 값이 아직 없는 객체 행은 그 (스키마, 종류) 조회가 도는 동안 `…` — "없음"과 "아직"을 가른다.
            if let (true, NodeKind::Object(o)) = (self.sizes_on, &full) {
                if Self::sizeable(o.kind)
                    && self
                        .sizes_pending
                        .iter()
                        .any(|(s, k)| *k == o.kind && *s == o.schema)
                {
                    return Some(("…".to_string(), 0, true));
                }
            }
            return None;
        };
        // ★ 부분 합 표시(사용자 09-30 "확인된 용량만 보여 주는 것을 표시"): 스키마 행 = 테이블·MV·인덱스 셋이 다 읽히지 않았으면
        //   `27G+`(더 있을 수 있음 · 흐린 색) · 셋 다 읽히면 `27G`(단위 색). 미리 읽지 않는다.
        let _ = n;
        let partial = match &full {
            // SSMS DB 노드(㉝-b · 사용자 10-02 "DB 용량이 우선"): 용량 확인 값이 없어 하위 합계를 보이는 동안은 늘 `+`
            //   (합계는 시스템 테이블·로그·빈 공간을 모르므로 DB 용량보다 작다) · 용량 확인 값이 있으면 그 값 = 확정(`+` 없음).
            NodeKind::Database(d) => Self::db_size_pick(self.db_file_size(d), self.db_used_sum(d))
                .is_some_and(|(_, plus)| plus),
            NodeKind::Schema(schema) => {
                // 읽음 = 용량을 시도했거나(빈 결과·실패 포함) · 그 종류 폴더를 읽었는데 객체가 0개(사용자 09-30 "+가 없어져야").
                let loaded = |k: ObjectKind| {
                    self.sizes_loaded.contains(&(schema.clone(), k))
                        || self.nodes.iter().any(|f| {
                            matches!(&f.kind, Kind::Folder { schema: s, kind: kk } if **s == *schema && *kk == k)
                                && f.state == LoadState::Loaded
                                && f.children.is_empty()
                        })
                };
                !(loaded(ObjectKind::Table)
                    && loaded(ObjectKind::MaterializedView)
                    && loaded(ObjectKind::Index))
            }
            _ => false,
        };
        let mut s = nsql_core::fmt_size(bytes);
        if partial {
            s.push('+');
        }
        Some((s, nsql_core::size_unit(bytes), partial))
    }

    /// 노드의 용량(바이트 · 모르면 None) — 표시·필터 술어(`size>1G`) 공용.
    fn size_bytes(&self, i: usize, parent: usize) -> Option<u64> {
        let n = &self.nodes[i];
        if !self.sizes_on || (self.sizes.is_empty() && self.db_sizes.is_empty()) {
            return None;
        }
        let sum_of = |schema: &str, kind: ObjectKind| -> Option<u64> {
            let mut any = false;
            let sum: u64 = self
                .sizes
                .iter()
                .filter(|((s, k, _), _)| s == schema && *k == kind)
                .map(|(_, b)| {
                    any = true;
                    *b
                })
                .sum();
            any.then_some(sum)
        };
        // SSMS(㉕-c): 키 스키마 = `DB.스키마`(객체) · 폴더 합 = `DB.` 접두 전부.
        let ssms = self.ssms_mode();
        let db_key =
            |i: usize| -> Option<String> { self.db_of(i).or_else(|| self.current_db.clone()) };
        let prefix_sum = |prefix: &str, kind: ObjectKind| -> Option<u64> {
            let mut any = false;
            let sum: u64 = self
                .sizes
                .iter()
                .filter(|((s, k, _), _)| *k == kind && s.starts_with(prefix))
                .map(|(_, b)| {
                    any = true;
                    *b
                })
                .sum();
            any.then_some(sum)
        };
        let bytes = match &self.full(i) {
            NodeKind::Object(o) if Self::sizeable(o.kind) => {
                let sk = if ssms {
                    format!("{}.{}", db_key(parent)?, o.schema)
                } else {
                    o.schema.clone()
                };
                let b = *self.sizes.get(&(sk, o.kind, o.name.clone()))?;
                // 저장 공간이 없는 객체(0바이트)를 빈 칸으로 보이는 설정.
                if b == 0 && self.size_zero_hide {
                    return None;
                }
                b
            }
            NodeKind::Folder { schema, kind } if Self::sizeable(*kind) => {
                if ssms && schema.is_empty() {
                    prefix_sum(&format!("{}.", db_key(parent)?), *kind)?
                } else {
                    sum_of(schema, *kind)?
                }
            }
            // 스키마 = 읽힌 종류 전부의 합(테이블 + MV + 인덱스 · 사용자 09-30 "Tables 27G Indexes 18G면 APPDB이 27G인 게 맞아?").
            NodeKind::Schema(schema) => {
                let parts: Vec<u64> = [
                    ObjectKind::Table,
                    ObjectKind::MaterializedView,
                    ObjectKind::Index,
                ]
                .into_iter()
                .filter_map(|k| sum_of(schema, k))
                .collect();
                if parts.is_empty() {
                    return None;
                }
                parts.iter().sum()
            }
            // ★ 테이블 아래 Indexes 하위 폴더의 항목(사용자 09-30 "인덱스에도 용량") — 스키마 인덱스 용량 표에서.
            NodeKind::Item(it) => match &self.nodes.get(parent).map(|_| self.full(parent))? {
                NodeKind::Sub { owner, sub } if *sub == SubKind::Indexes => {
                    let sk = if ssms {
                        format!("{}.{}", db_key(parent)?, owner.schema)
                    } else {
                        owner.schema.clone()
                    };
                    *self.sizes.get(&(sk, ObjectKind::Index, it.name.clone()))?
                }
                _ => return None,
            },
            // ★ SQL Server DB 노드(10-02 ㉝ · ㉝-b 우선순위 = 사용자 10-02): ① "용량 확인" 값(데이터 + 로그 파일 · `db_sizes`)이 있으면
            //   **그 값으로 확정** — 뒤에 하위 용량이 읽혀도 바뀌지 않고, 하위 합계를 보이던 중 용량 확인이 수행되면 덮어쓴다 ② 없을 때만
            //   아래 폴더(테이블·인덱스)의 읽힌 합계를 `+`로(`size_text`). 툴팁은 둘 다.
            NodeKind::Database(d) => {
                Self::db_size_pick(self.db_file_size(d), self.db_used_sum(d))?.0
            }
            NodeKind::Group {
                group: GroupKind::Databases | GroupKind::SystemDbs,
                ..
            } => {
                let mut any = false;
                let sum: u64 = n
                    .children
                    .iter()
                    .filter_map(|&c| match &self.nodes.get(c)?.kind {
                        Kind::Database(d) => self.db_sizes.get(&**d).map(|(a, b)| a + b),
                        _ => None,
                    })
                    .inspect(|_| any = true)
                    .sum();
                if !any {
                    return None;
                }
                sum
            }
            _ => return None,
        };
        Some(bytes)
    }

    /// 노드 종류 이름(`type:` 술어 · 소문자 · 객체 = `table` `view` `materializedview` … · 스키마 = `schema`).
    fn kind_name(n: &Slot) -> Option<String> {
        Some(match &n.kind {
            Kind::Schema(_) => "schema".to_string(),
            Kind::Object(o) => format!("{:?}", o.kind).to_lowercase(),
            Kind::Column(_) => "column".to_string(),
            Kind::Item(it) => format!("{:?}", it.icon).to_lowercase(),
            _ => return None,
        })
    }

    /// ★ 우클릭 "용량 확인"(사용자 09-30): 펼치지 않고 그 스키마의 테이블·MV·인덱스 용량을 읽는다.
    fn request_sizes(&mut self, schema: &str) {
        if !self.sizes_on {
            return;
        }
        for kind in [
            ObjectKind::Table,
            ObjectKind::MaterializedView,
            ObjectKind::Index,
        ] {
            self.sizes_pending.insert((schema.to_string(), kind));
            let _ = self.tx_bg.send(Req::Sizes {
                gen: self.gen,
                schema: schema.to_string(),
                kind,
                db: None,
            });
        }
    }

    /// ★ 우클릭 "용량 확인"(DB 노드·데이터베이스 묶음 · 사용자 10-01 ㉕): 서버의 DB 용량 전부를 한 번에(데이터·로그 파일).
    pub(crate) fn request_db_sizes(&mut self) {
        if !self.sizes_on {
            return;
        }
        let _ = self.tx_bg.send(Req::DbSizes { gen: self.gen });
    }

    /// "용량 확인" 값(데이터 + 로그 파일 · ㉕ · 모르면 None).
    fn db_file_size(&self, db: &str) -> Option<u64> {
        self.db_sizes.get(db).map(|(data, log)| data + log)
    }

    /// ★ 그 DB 아래 읽힌 테이블·인덱스 용량의 합(㉝ · 키 `DB.스키마` 접두 · 하나도 없으면 None).
    fn db_used_sum(&self, db: &str) -> Option<u64> {
        let pre = format!("{db}.");
        let mut any = false;
        let sum: u64 = self
            .sizes
            .iter()
            .filter(|((s, k, _), _)| {
                matches!(k, ObjectKind::Table | ObjectKind::Index) && s.starts_with(&pre)
            })
            .map(|(_, b)| {
                any = true;
                *b
            })
            .sum();
        any.then_some(sum)
    }

    /// ★ DB 노드 용량의 우선순위(㉝-b · 순수 규칙 · 시험용): (용량 확인 값, 하위 합계) → (표시 바이트, `+` 여부).
    ///   용량 확인 값이 있으면 그 값 = 확정 · 없으면 하위 합계 `+` · 둘 다 없으면 None.
    pub(crate) fn db_size_pick(file: Option<u64>, used: Option<u64>) -> Option<(u64, bool)> {
        match (file, used) {
            (Some(f), _) => Some((f, false)),
            (None, Some(u)) => Some((u, true)),
            (None, None) => None,
        }
    }

    /// DB 노드의 용량 상세(데이터, 로그 · 툴팁·시험용 · 모르면 None).
    pub(crate) fn db_size_of(&self, db: &str) -> Option<(u64, u64)> {
        self.db_sizes.get(db).copied()
    }

    pub(crate) fn set_icons(&mut self, on: bool) {
        self.icons_on = on;
        if !on {
            self.icon_cache.clear();
        }
    }

    /// 노드 로드 타임아웃(초 · 0 = 없음 · `explorer.timeout` · T-249).
    pub(crate) fn set_load_timeout(&mut self, secs: u64) {
        self.load_timeout_ms = secs.saturating_mul(1000);
    }

    /// 노드 툴팁 카드(`explorer.tooltip` · T-249).
    pub(crate) fn set_tooltip(&mut self, on: bool) {
        self.tooltip = on;
    }

    /// 마우스 아래 노드의 툴팁(설정 `explorer.tooltip` · T-249 · 28 §툴팁 카드): (본문, 행 사각형) — 이름(부제) · 종류/경로 · 오류.
    /// 이 점 아래 노드(상태 행·빈 곳 = None).
    pub(crate) fn node_at(&self, p: Point) -> Option<usize> {
        self.row_at(p).and_then(|(n, _)| n)
    }

    /// 지금 이 점 아래 행이 hover 행인가(툴팁 표시 조건 · 스크롤로 밀렸으면 false).
    pub(crate) fn hover_under(&self, p: Point) -> bool {
        self.hover.is_some() && self.row_at(p).and_then(|(n, _)| n) == self.hover
    }

    pub(crate) fn hover_tip(&self) -> Option<(String, Rect)> {
        if !self.tooltip {
            return None;
        }
        let i = self.hover?;
        let rows = self.screen_rows();
        let pos = rows.iter().position(|(n, _)| *n == Some(i))?;
        let rh = self.row_h();
        let rect = Rect::new(
            self.bounds.x,
            self.bounds.y + pos as i32 * rh - self.scroll,
            self.bounds.w,
            rh,
        );
        let (main, dim) = self.label(i);
        let n = &self.nodes[i];
        let kind = match &self.full(i) {
            NodeKind::Tomb => String::new(),
            NodeKind::Root => t(Msg::TipExplorerServer).to_string(),
            NodeKind::Schema(s) => format!("{} {s}", t(Msg::TipExplorerSchema)),
            // DB 노드 툴팁 = 이름 + (읽혔으면) 데이터·로그 파일 용량(10-01 ㉕).
            // DB 툴팁(㉝) = 파일(데이터·로그 · 빈 공간 포함) + 사용 합(테이블+인덱스 · 읽힌 것만 · `+`).
            NodeKind::Database(d) => {
                let mut s = format!("{} {d}", t(Msg::ExpDatabases));
                if let Some((data, log)) = self.db_size_of(d) {
                    s.push_str(" · ");
                    s.push_str(&tf(
                        Msg::TipDbSize,
                        &[&nsql_core::fmt_size(data), &nsql_core::fmt_size(log)],
                    ));
                }
                if let Some(sum) = self.db_used_sum(d) {
                    s.push_str(" · ");
                    s.push_str(&tf(
                        Msg::TipDbUsed,
                        &[&format!("{}+", nsql_core::fmt_size(sum))],
                    ));
                }
                s
            }
            NodeKind::Group { .. } => String::new(),
            NodeKind::Folder { schema, kind } => format!("{kind:?} · {schema}"),
            NodeKind::Object(o) => {
                let mut s = format!("{:?} · {}.{}", o.kind, o.schema, o.name);
                // 루틴 세부 타입(SQL Server `type_desc` · ㉛)·PG 서명은 툴팁에 · 스토리지 종류(T-272)는 목록뿐이라 부가(유형 · DEFAULT ·
                // 파티션 수)를 볼 자리가 여기뿐이다(11-21 V1: 파일 그룹 `PRIMARY`의 부가가 어디에도 안 보였다).
                if matches!(
                    o.kind,
                    ObjectKind::Procedure
                        | ObjectKind::Function
                        | ObjectKind::Filegroup
                        | ObjectKind::PartitionScheme
                        | ObjectKind::PartitionFunction
                        | ObjectKind::DbSnapshot
                ) && !o.extra.is_empty()
                {
                    s.push_str(" · ");
                    s.push_str(&o.extra);
                }
                if !o.status.is_empty() {
                    s.push_str(" · ");
                    s.push_str(&o.status);
                }
                if !o.modified.is_empty() {
                    s.push_str(" · ");
                    s.push_str(&o.modified);
                }
                s
            }
            NodeKind::Column(c) => format!(
                "{} · {}{}",
                t(Msg::ObjKindColumn),
                c.data_type,
                if c.nullable { "" } else { " NOT NULL" }
            ),
            NodeKind::Sub { sub, owner } => format!("{sub:?} · {}.{}", owner.schema, owner.name),
            NodeKind::Item(_) => String::new(),
        };
        // ★ 객체 노드는 둘째 줄(`종류 · 스키마.이름 · 상태 · 수정일`)에 이름이 이미 들어 있어 첫 줄(이름만)을 뺀다(사용자 10-08).
        let mut text = if matches!(n.kind, Kind::Object(_)) && !kind.is_empty() {
            kind
        } else {
            let mut text = main;
            if !dim.is_empty() {
                text.push_str("  ");
                text.push_str(&dim);
            }
            if !kind.is_empty() {
                text.push('\n');
                text.push_str(&kind);
            }
            text
        };
        // 전용 세션 연결 행 = 툴팁에 탭 이름 목록(사용자 10-13 "연결된 탭의 이름은 툴팁에만").
        if matches!(n.kind, Kind::Root) && !self.private_tabs.is_empty() {
            text.push('\n');
            text.push_str(&tf(
                Msg::ExpPrivateTabList,
                &[&self.private_tabs.join(", ")],
            ));
        }
        if let Some(e) = self.err_of(i) {
            text.push('\n');
            text.push_str(e);
        }
        Some((text, rect))
    }

    fn icon_for(&self, n: &Slot) -> Option<(IconKind, (u8, u8, u8))> {
        Some(match &n.kind {
            Kind::Tomb => return None,
            Kind::Root => (
                IconKind::Dbms,
                self.dialect
                    .map_or(IconKind::Dbms.color(), exp_icons::dbms_color),
            ),
            Kind::Schema(_) => (IconKind::Schema, IconKind::Schema.color()),
            Kind::Folder { .. } => (IconKind::Folder, IconKind::Folder.color()),
            Kind::Database(_) => (IconKind::Schema, IconKind::Schema.color()),
            Kind::Group { .. } => (IconKind::Folder, IconKind::Folder.color()),
            Kind::Object(o) => {
                let k = exp_icons::object_icon(o.kind);
                (k, k.color())
            }
            Kind::Column(_) => (IconKind::Column, IconKind::Column.color()),
            Kind::Sub(_) => (IconKind::Folder, IconKind::Folder.color()),
            Kind::Item(it) => {
                let k = sub_icon_kind(it.icon);
                (k, k.color())
            }
        })
    }

    /// 서버 브랜드 아이콘(`dbms_icons` · 64 px 원본을 표시 크기로 줄임 · 테마별 그림) — 루트 행(묶음 아님) · 서버 헤더(묶음 ·
    /// `ExplorerSet`) 공용. 보통 아이콘의 1.35배. 돌려주는 값 = 그린 폭.
    fn draw_brand(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        x: i32,
        vcy: i32,
        sz: i32,
        rr: Rect,
    ) -> i32 {
        let rs = ((sz as f32) * 1.35).round() as i32;
        let dstr = Rect::new(x, vcy - rs / 2, rs, rs);
        let img = self.brand_image(th.is_dark, dbms_icons::Src::Large, rs);
        dc.image_scaled(dstr, &img, rr);
        rs
    }

    /// 폴더 개수 글자: 필터 중이면 "일치/전체"(사용자 09-25) · 아니면 전체.
    fn count_label(&self, n: &Slot) -> String {
        // 부분 폴더(84 §3) = 전체 수를 아직 모른다 → "일치/?" · **지금 전체 목록을 읽는 중인 폴더**는 "?…"(T-220 · 84 §11 —
        // 기다리면 숫자로 바뀐다는 표시 · 접힌 채 큐에 없는 부분 폴더는 "?" 그대로 = 펼쳐야 읽는다).
        let total = if n.state == LoadState::Partial {
            let reading = self
                .completing
                .and_then(|c| self.nodes.get(c))
                .is_some_and(|c| std::ptr::eq(c, n));
            if reading { "?…" } else { "?" }.to_string()
        } else {
            n.children.len().to_string()
        };
        match &self.filter_keep {
            Some(keep) if self.filter.is_some() => {
                let kept = n.children.iter().filter(|c| keep.contains(c)).count();
                format!("{kept}/{total}")
            }
            _ => total,
        }
    }

    fn base_depth(&self) -> usize {
        usize::from(self.grouped)
    }

    /// 묶음 모드(docs/54 §9): 참이면 루트 행이 연결(DB · 계정) 행이 되고 트리는 한 단 들여쓴다 — 서버 헤더는 `ExplorerSet`이 그린다.
    #[cfg(test)]
    pub(crate) fn is_grouped(&self) -> bool {
        self.grouped
    }

    /// 시험용 — `ExplorerSet`이 놓아 준 영역(빈 자리 배치 검증 · 10-12).
    #[cfg(test)]
    pub(crate) fn test_bounds(&self) -> Rect {
        self.bounds
    }

    pub(crate) fn set_grouped(&mut self, on: bool) {
        if self.grouped != on {
            self.grouped = on;
            self.rows_cache = self.screen_rows();
        }
    }

    /// ★ 서버 헤더 행(묶음 모드 · `ExplorerSet`이 그룹 첫 칸에 부탁): 브랜드 아이콘 + 호스트:포트 + 흐린 부가(연결 수).
    pub(crate) fn paint_server_header(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        r: Rect,
        sub: &str,
    ) {
        if r.h <= 0 || r.w <= 0 {
            return;
        }
        let s = self.scale;
        dc.fill_rect(r, th.panel_bg);
        dc.select_font(FontSlot::Base, false);
        let asc = dc.text_ascent();
        let ty = dc.text_center_y(r.y, r.h);
        let vcy = ty + (asc as f32 * 0.62).round() as i32;
        // 시작 x = 필터 상자의 왼쪽(패널 여백 8px)과 맞춘다(사용자 09-25) — 셰브론 자리를 비우지 않는다.
        let mut x = r.x - self.scroll_x + (8.0 * s).round() as i32;
        if self.icons_on {
            let sz = (ICON_BASE_PX * self.font_px / ICON_REF_FONT_PX * s)
                .round()
                .max(8.0) as i32;
            let adv = self.draw_brand(dc, th, x, vcy, sz, r);
            x += adv + (6.0 * s).round() as i32;
        }
        dc.select_font(FontSlot::Base, false);
        let label = self.server_label();
        // 끊긴 끝점(107 §5 "끊긴 동안 지속") = 이름을 위험색으로 + "끊김 hh:mm".
        let broken = self.broken_since;
        // "끊김 hh:mm"은 서버 이름 **앞**에(이름이 길면 뒤가 잘린다 · 협업 V1 bin101 관찰 ①).
        if let Some(t0) = broken {
            let lost = tf(Msg::ExpHeaderBroken, &[&crate::app::health::hhmm(t0)]);
            dc.text(x, ty, r, &lost, th.danger);
            x += dc.text_width(&lost) + (6.0 * s).round() as i32;
        }
        dc.text(
            x,
            ty,
            r,
            &label,
            if broken.is_some() { th.danger } else { th.text },
        );
        let mut end = x + dc.text_width(&label);
        if !sub.is_empty() {
            let sx0 = end + (8.0 * s).round() as i32;
            dc.text(sx0, ty, r, sub, th.text_dim);
            end = sx0 + dc.text_width(sub);
        }
        // 헤더 폭(스크롤 되돌린 값 · bounds.x 기준 + 여백) — 가로 스크롤 상한에 들어간다(부가 글 끝까지 볼 수 있게).
        self.header_w = end + self.scroll_x - r.x + (12.0 * s).round() as i32;
    }

    /// ★ L0 네트워크 신호(⑤): 두 메타 스레드의 다음 요청은 판정부터.
    pub(crate) fn net_changed(&mut self) {
        if self.conn_desc.is_empty() || self.offline {
            return;
        }
        let _ = self.tx.send(Req::NetChanged);
        let _ = self.tx_bg.send(Req::NetChanged);
    }

    /// 끝점 끊김/복귀 투영(docs/107 ② · `ExplorerSet::set_ep_broken`).
    pub(crate) fn set_broken(&mut self, since: Option<std::time::SystemTime>) {
        self.broken_since = since;
    }

    pub(crate) fn broken_since(&self) -> Option<std::time::SystemTime> {
        self.broken_since
    }

    /// 세션 층(⑥): 끊긴 전용 세션 수(툴팁 한 줄).
    pub(crate) fn set_private_broken(&mut self, n: u32) {
        self.priv_broken = n;
    }

    pub(crate) fn private_broken(&self) -> u32 {
        self.priv_broken
    }

    /// 이 연결의 DBMS 그림(제품 힌트 → 방언) — 테마 · 원본 크기 · 표시 크기별 캐시.
    fn brand_image(&mut self, dark: bool, src: dbms_icons::Src, px: i32) -> Rc<IconImage> {
        let hint = format!("{} {}", self.profile_name, self.conn_desc);
        let id = dbms_icons::pick(self.dialect, &hint);
        self.brand_cache
            .entry((id, dark, src, px))
            .or_insert_with(|| Rc::new(dbms_icons::image(id, dark, src, px.max(1) as u32)))
            .clone()
    }

    fn icon_image(&mut self, kind: IconKind, rgb: (u8, u8, u8), size: i32) -> Rc<IconImage> {
        self.icon_cache
            .entry((kind, rgb, size))
            .or_insert_with(|| {
                let base = exp_icons::image(kind, rgb);
                Rc::new(base.resized(size.max(1) as u32, size.max(1) as u32))
            })
            .clone()
    }

    pub(crate) fn set_visible(&mut self, on: bool) {
        self.visible = on;
    }

    pub(crate) fn set_focused(&mut self, on: bool) {
        if !on {
            self.typeahead.clear();
        }
        self.focused = on;
        if !on {
            self.menu.close();
        }
    }

    /// 우클릭 메뉴 닫기(풀다운과 배타 · 09-22).
    pub(crate) fn close_menu(&mut self) {
        self.menu.close();
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_open()
    }

    /// 열린 우클릭 메뉴의 영역(하위 메뉴 포함 · 닫혀 있으면 빈 영역) — 호스트가 "메뉴 안의 사건인가"를 판정한다.
    pub(crate) fn menu_bounds(&self) -> Rect {
        self.menu.bounds()
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        self.scale = scale;
        self.clamp_scroll();
    }

    /// 접속됨 — 메타 세션을 따로 연다(편집기 세션과 분리).
    /// 보이는 창 지정(이어 붙인 트리의 공용 뷰포트).
    pub(crate) fn set_clip(&mut self, r: Rect) {
        self.clip = Some(r);
    }

    /// 공용 가로 스크롤 값(호스트가 준다).
    pub(crate) fn set_scroll_x(&mut self, x: i32) {
        self.scroll_x = x;
    }

    /// 마지막 그리기에서 잰 내용 폭(가로 스크롤 범위용).
    pub(crate) fn content_width(&self) -> i32 {
        self.content_w.max(self.header_w)
    }

    /// 실제로 보이는 영역 = bounds ∩ 창.
    pub(crate) fn visible_rect(&self) -> Rect {
        match self.clip {
            Some(c) => self.bounds.intersection(&c),
            None => self.bounds,
        }
    }

    /// ★ 선택 노드에 메뉴 동작을 **메뉴 없이** 적용(`obj.*` 명령 · 팔레트/키 · T-180 ④) — 우클릭 메뉴와 같은 길(`menu_pick`).
    /// 선택이 없으면 거짓. 서버 해제·삭제처럼 묻는 동작은 여기로 오지 않는다(호스트가 거른다).
    pub(crate) fn act_selected(&mut self, id: &str) -> bool {
        if self.selected.is_none() {
            return false;
        }
        self.menu_pick(id);
        true
    }

    /// ★ 선택 노드의 우클릭 메뉴를 **키보드로** 연다(`obj.menu` · Shift+F10) — 그 행의 가운데를 우클릭한 것과 같다(같은 항목 구성).
    pub(crate) fn open_menu_selected(&mut self) -> bool {
        let Some((y, h)) = self.selected_span() else {
            return false;
        };
        self.on_event(&InputEvent::RightDown {
            x: self.bounds.x + self.bounds.w / 3,
            y: y + h / 2,
        })
    }

    /// 선택 행의 세로 범위(창 좌표 · y, 높이) — 호스트가 키보드 이동 뒤 공용 스크롤을 맞춘다.
    pub(crate) fn selected_span(&self) -> Option<(i32, i32)> {
        let sel = self.selected?;
        let pos = self
            .screen_rows()
            .iter()
            .position(|(n, _)| *n == Some(sel))?;
        let rh = self.row_h();
        Some((self.bounds.y + pos as i32 * rh - self.scroll, rh))
    }

    /// 우클릭 메뉴 영역(탐색기 전체).
    pub(crate) fn set_menu_host(&mut self, r: Rect) {
        self.menu_host = r;
    }

    /// 트리 전체 높이(px) — 여러 서버의 트리를 이어 붙일 때 이 트리가 차지하는 높이.
    pub(crate) fn content_height(&self) -> i32 {
        self.content_h().max(self.row_h())
    }

    /// 다른 서버의 트리를 눌렀다 — 선택은 탐색기 전체에 하나만.
    pub(crate) fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// 선택 행이 보이는 행 가운데 몇 번째인지와 행 수 — `ExplorerSet`이 키보드가 이웃 서버 칸으로 넘어갈지 판정한다(mac 09-21).
    pub(crate) fn selected_pos(&self) -> Option<(usize, usize)> {
        let rows = self.visible_rows();
        let sel = self.selected?;
        let pos = rows.iter().position(|&r| r == sel)?;
        Some((pos, rows.len()))
    }

    /// 보이는 행 가운데 `idx`번째를 선택(범위 밖이면 마지막 행) — 세트가 페이지·경계 이동의 목적지를 고른다.
    pub(crate) fn select_visible(&mut self, idx: usize) {
        let rows = self.visible_rows();
        if let Some(&n) = rows.get(idx.min(rows.len().saturating_sub(1))) {
            self.selected = Some(n);
            self.ensure_visible(n);
        }
    }

    /// 보이는 행 수.
    pub(crate) fn visible_count(&self) -> usize {
        self.visible_rows().len()
    }

    /// 행 높이(px) — 세트가 공용 뷰포트로 페이지 크기를 잰다(칸의 bounds는 내용 전체 높이라 쓸 수 없다).
    pub(crate) fn row_px(&self) -> i32 {
        self.row_h()
    }

    /// 타입어헤드 접두사가 살아 있는가 — 그동안 ↑/↓는 이 트리의 매치 안에서만 돈다.
    pub(crate) fn typeahead_active(&self) -> bool {
        !self.typeahead.composing().is_empty()
    }

    /// 우클릭 메뉴(팝업 층) — 모든 서버의 트리를 그린 **뒤에** 그린다(아래 칸이 위 칸의 메뉴를 덮지 않게).
    pub(crate) fn paint_menu(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        self.menu.paint(dc, th);
    }

    pub(crate) fn is_offline(&self) -> bool {
        self.offline
    }

    /// 소스 요청을 **지금 바로** 보낼 수 있는가 — 접속돼 있고 진행 중·대기 중인 소스 요청이 없다. 호스트가 "응답을 가로챌"
    /// 요청(히스토리의 서버 본 다시 받기)을 걸기 전에 본다: 오프라인이면 요청이 나가지 않고, 진행 중이면 최신 의도 하나만 남는
    /// 대기 칸으로 들어가 밀려날 수 있어 응답이 온다는 보장이 없다(검토 11-23).
    pub(crate) fn source_ready(&self) -> bool {
        !self.offline && !self.source_pending && self.source_queued.is_none()
    }

    /// ★ T-121 (b)(10-30): 이 칸 메타의 대략 바이트(LRU 상한 판정).
    pub(crate) fn meta_bytes(&self) -> usize {
        self.meta.approx_bytes()
            + self
                .db_park
                .iter()
                .map(|p| p.meta.approx_bytes())
                .sum::<usize>()
    }

    /// 보관할 DB 수(`explorer.db_keep` · T-275 D3) — 줄이면 오래된 것부터 버린다 · 0 = 보관하지 않는다.
    pub(crate) fn set_db_keep(&mut self, n: usize) {
        self.db_keep = n.min(16);
        let over = self.db_park.len().saturating_sub(self.db_keep);
        self.db_park.drain(..over);
    }

    /// 메타 세대(접속 세대 · DB 전환 세대) — 저장소의 `stamp` 는 저장소마다 0 부터라, 저장소를 통째로 바꾸는 전환을
    /// 가르려면 이것을 함께 본다(T-275 D3 · Ctrl 링크 · 인라인 라벨 캐시의 열쇠).
    pub(crate) fn meta_epoch(&self) -> (u64, u32) {
        (self.gen, self.db_epoch)
    }

    /// ★ 저장소 교체(T-275 D3): 떠나는 DB(`prev`)의 저장소를 정규화해 보관함에 넣고, 가는 DB(`db`)의 것이 보관돼 있으면
    /// 꺼낸다(없으면 빈 저장소). 반환 = 꺼냈는가. 내용을 믿을 수 없는 저장소(`meta_tainted`)는 보관하지 않고 버린다.
    fn db_swap_store(&mut self, prev: Option<&str>, db: &str) -> bool {
        let fresh = self.meta.new_like();
        let mut old = std::mem::replace(&mut self.meta, fresh);
        let old_schema = self.server_schema.take();
        let tainted = std::mem::take(&mut self.meta_tainted);
        if self.db_keep == 0 {
            self.db_park.clear();
            return false;
        }
        if let Some(p) = prev.filter(|p| !p.is_empty() && !tainted) {
            let key = p.to_lowercase();
            old.park();
            self.db_park.retain(|e| e.db != key);
            self.db_park.push(ParkedDb {
                db: key,
                meta: old,
                server_schema: old_schema,
            });
        }
        let key = db.to_lowercase();
        let restored = match self.db_park.iter().position(|e| e.db == key) {
            Some(i) => {
                let e = self.db_park.remove(i);
                self.meta = e.meta;
                self.server_schema = e.server_schema;
                true
            }
            None => false,
        };
        let over = self.db_park.len().saturating_sub(self.db_keep);
        self.db_park.drain(..over);
        restored
    }

    /// 마지막 사용 뒤 지난 초(LRU 순서).
    pub(crate) fn idle_secs(&self) -> u64 {
        self.last_used.elapsed().as_secs()
    }

    /// ★ T-121 (b): 메타 줄이기 — `hard = false` = 컬럼 층(L2)만 Unknown으로(이름·트리는 유지) · `true` = 메타 통째 비움(다음 접속 때 재적재).
    pub(crate) fn shrink_meta(&mut self, hard: bool) {
        // 보관분은 컬럼 없이 목록만 든다 — 통째 비울 때만 함께 버린다.
        if hard {
            self.meta.clear();
            self.db_park.clear();
        } else {
            let _ = self.meta.mark_columns_unknown(None);
        }
    }

    /// 이 서버에 붙은 세션이 0이 됐다 — 메타 접속만 닫고 읽어 둔 트리는 남긴다(펼치지 않은 가지는 더 못 읽는다).
    pub(crate) fn go_offline(&mut self) {
        if self.offline || self.conn_desc.is_empty() {
            return;
        }
        self.offline = true;
        self.suspended = false;
        self.gen += 1;
        self.node_reqs = 0;
        self.db_epoch = 0;
        self.db_park.clear();
        self.detail_cache.clear();
        self.pending_cols.clear();
        self.missing_cols.clear();
        let _ = self.tx.send(Req::Close);
        let _ = self.tx_bg.send(Req::Close);
        let (tx, tx_bg, rx, threads) = Self::spawn_meta(&self.wake);
        self.tx = tx;
        self.tx_bg = tx_bg;
        self.rx = rx;
        self.meta_threads = threads;
        self.live_inflight = false;
        self.source_abandon();
        for n in &mut self.nodes {
            if n.state == LoadState::Loading {
                n.state = LoadState::Idle;
            }
        }
        // 옛 세대의 답은 버려진다 — 그 답을 기다리던 표식을 걷는다.
        self.soft.clear();
        self.soft_again.clear();
        self.soft_redo.clear();
        self.completing = None;
        self.complete_q.clear();
        self.loading_since.clear();
        self.seed_offline_names();
    }

    /// ★ 오프라인 칸의 검색(T-209 구멍 2 · 12-29): 새로 띄운 스레드는 이름 사본이 비고 세대도 모른다 → 읽어 둔 이름(L1 =
    /// `MetaStore`)을 다시 심고 검색 전용으로 돌린다(질의 0 · 접속 0) — 종전엔 오프라인 칸의 검색이 트리에 올라온 노드만 봤다.
    /// 단위 열쇠 = 온라인 때와 같다(스키마 · SSMS 는 현재 DB 하나). 검색 중이면 같은 검색어를 다시 보낸다.
    fn seed_offline_names(&mut self) {
        let _ = self.tx_bg.send(Req::Offline { gen: self.gen });
        let snap = self.meta.snapshot();
        let mut by: HashMap<String, Vec<nsql_catalog::NameEntry>> = HashMap::new();
        let db_unit = if self.ssms_mode() {
            self.current_db.as_deref().map(|d| index_key("", Some(d)))
        } else {
            None
        };
        for ((sc, kind), b) in &snap.buckets {
            let schema = self.meta.names.get(*sc);
            if schema.is_empty() || !b.coverage.has_list() {
                continue;
            }
            let unit = match (&db_unit, self.ssms_mode()) {
                (Some(u), _) => u.clone(),
                (None, true) => continue,
                (None, false) => schema.to_string(),
            };
            let list = by.entry(unit).or_default();
            for id in &b.objs {
                if let Some(o) = snap.objs.get(id.0 as usize) {
                    list.push(nsql_catalog::NameEntry {
                        schema: schema.to_string(),
                        kind: *kind,
                        name: self.meta.names.get(o.name).to_string(),
                        extra: String::new(),
                    });
                }
            }
        }
        for (schema, list) in by {
            let _ = self.tx_bg.send(Req::NamesSeed {
                gen: self.gen,
                schema,
                list,
            });
        }
        if self.filter.is_some() {
            self.send_search();
        }
    }

    /// 유휴 회수 — 한동안 메타 요청이 없었으면 메타 세션만 닫는다(트리·세대 유지 · 다음 요청 때 자동 재개).
    pub(crate) fn suspend_if_idle(&mut self, limit_secs: u64) {
        if limit_secs == 0
            || self.offline
            || self.one_time
            || self.suspended
            || self.conn_desc.is_empty()
            || self.live_inflight
            || self.last_used.elapsed().as_secs() < limit_secs
            || self.nodes.iter().any(|n| n.state == LoadState::Loading)
        {
            return;
        }
        self.suspended = true;
        let _ = self.tx.send(Req::Suspend);
        let _ = self.tx_bg.send(Req::Suspend);
    }

    pub(crate) fn connect(&mut self, spec: &ConnectSpec, profile_name: &str, once: bool) {
        self.one_time = once;
        self.offline = false;
        // 🔧 131차 win(사용자 10-19 · 협업 V1 `win-health-header-e2e.sh`): 새 접속은 끊김 표식을 물려받지 않는다 — 열쇠가 풀린 칸을
        //   다음 접속(같은/다른 프로필)이 재사용하면 "끊김 hh:mm"이 그 칸에 옮겨 붙어 영영 남았다(끝점이 달라 `Up`이 안 옴 · 0.2.2 동일).
        //   서버가 아직 죽어 있으면 메타 세션 판정이 다시 켠다.
        self.broken_since = None;
        self.suspended = false;
        self.last_used = Instant::now();
        self.gen += 1;
        self.node_reqs = 0;
        self.db_epoch = 0;
        // 세대가 바뀌면 진행 중이던 소스 요청은 워커가 답 없이 버린다 → 여기서 접는다(표식이 달렸으면 호스트에 알림 · 검토 11-23).
        self.source_abandon();
        self.detail_cache.clear();
        self.pending_cols.clear();
        self.missing_cols.clear();
        self.dialect = None;
        self.conn_desc = spec.redacted();
        self.profile_name = profile_name.to_string();
        self.conn_db = spec.database.clone().unwrap_or_default();
        self.conn_user = spec.user.clone().unwrap_or_default();
        // 새 접속 = 저장소를 비우고 이 계정이 처음부터 읽는다 · 실패한 재결합의 표식을 물려받지 않는다(T-264 S1).
        self.meta_users = vec![meta_user_key(spec)];
        self.rebinding = false;
        self.server_info = nsql_catalog::ServerInfo::default();
        self.current_db = None;
        self.endpoint = match (&spec.host, spec.port) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.clone(),
            // 파일 방언(SQLite) = 전체 경로 대신 **파일 이름만**(사용자 09-18 · 전체 경로는 접속 창·탭 툴팁에 있다).
            _ => {
                let db = spec.database.clone().unwrap_or_default();
                std::path::Path::new(&db)
                    .file_name()
                    .map_or(db.clone(), |f| f.to_string_lossy().into_owned())
            }
        };
        self.reset_tree();
        self.cache_id = crate::worker::cred_id(spec, Dialect::Oracle);
        self.cache_db = spec.database.clone().unwrap_or_default();
        self.cache_key = self.cache_id.clone();
        self.cache_path = if self.index_cfg.disk_cache {
            crate::metacache::path_for(&self.cache_key)
        } else {
            None
        };
        self.cache_saved = false;
        self.nodes[0].state = LoadState::Loading;
        self.loading_since.insert(0, self.now_hint);
        let _ = self.tx.send(Req::Open {
            gen: self.gen,
            spec: spec.clone(),
            once,
        });
        // 백그라운드 스레드는 열지 않고 준비만(일회성 비밀번호는 넘기지 않는다 — 금고에서 빌리거나 못 열면 미리 읽기만 실패).
        let mut prepared = spec.clone();
        if once {
            nsql_core::secret::wipe_opt(&mut prepared.password);
        }
        let _ = self.tx_bg.send(Req::Prepare {
            gen: self.gen,
            spec: prepared,
        });
    }

    /// 접속 해제 — **서버 상태와 무관하게 즉시**(사용자 09-16: VPN 끊긴 채 "Loading…"이면 해제가 안 됐다).
    /// 메타 스레드가 카탈로그 조회에 갇혀 있을 수 있으므로 기다리지 않는다: 옛 스레드에 Close를 남기고 채널을 버리면
    /// (갇힌 호출이 타임아웃으로 풀린 뒤) 세션을 닫고 스스로 끝난다 · 다음 요청은 새 스레드가 받는다.
    pub(crate) fn disconnect(&mut self) {
        self.offline = false;
        self.suspended = false;
        self.gen += 1;
        self.node_reqs = 0;
        self.db_epoch = 0;
        self.detail_cache.clear();
        self.pending_cols.clear();
        self.missing_cols.clear();
        self.dialect = None;
        self.conn_desc.clear();
        self.profile_name.clear();
        self.endpoint.clear();
        self.reset_tree();
        let _ = self.tx.send(Req::Close);
        let _ = self.tx_bg.send(Req::Close);
        let (tx, tx_bg, rx, threads) = Self::spawn_meta(&self.wake);
        self.tx = tx;
        self.tx_bg = tx_bg;
        self.rx = rx;
        self.meta_threads = threads;
        self.live_inflight = false;
    }

    pub(crate) fn take_actions(&mut self) -> Vec<ExplorerAction> {
        std::mem::take(&mut self.actions)
    }

    // ── 메타 저장소(docs/47 · docs/76) — 트리에 도착한 것을 같은 시점에 담는다(서버 접속 추가 0).

    fn now_secs() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// 접속 문자열의 사용자 = 현재 스키마(`select_current_schema`와 같은 규칙).
    fn conn_user(&self) -> String {
        self.conn_desc
            .split("://")
            .nth(1)
            .unwrap_or("")
            .split(['/', '@'])
            .next()
            .unwrap_or("")
            .to_string()
    }

    fn meta_set_schemas(&mut self, list: &[String], server: Option<&str>) {
        let user = self.conn_user();
        let current = pick_current_schema(list, server, &user);
        self.server_schema = current.clone();
        self.meta.set_schemas(list, current.as_deref());
        if let (Some(t), None) = (self.db_trace.at, self.db_trace.schemas_ms) {
            self.db_trace.schemas_ms =
                Some(t.elapsed().as_millis().min(u128::from(u32::MAX)) as u32);
        }
    }

    /// ★ 접속 직후 미리 읽기(`intel.preload` · 사용자 09-23 "기본 스키마는 접속 시 바로 메모리에"): 현재 스키마의 관계 객체
    /// (테이블·뷰·구체화 뷰·시노님)와 권한 반영 사전 뷰를 메타 세션으로 한 번 요청한다(26 §8 — 접속 성공 뒤 1회 · 재시도 없음).
    fn preload_meta(&mut self) {
        if !self.preload || self.offline {
            return;
        }
        if let Some(cur) = self.server_schema.clone() {
            self.request_objects(&cur);
        }
        self.request_objects(nsql_catalog::DICT_SCHEMA);
    }

    pub(crate) fn set_preload(&mut self, on: bool) {
        self.preload = on;
    }

    pub(crate) fn set_routines(&mut self, on: bool) {
        self.routines = on;
    }

    /// 메모리 맵 보고(docs/80): 메타 저장소(탐색기·완성 공용) · 아이콘 캐시(종류 틴트 + 브랜드).
    pub(crate) fn mem_report(&self, acc: &mut crate::memstat::Acc) {
        use crate::memstat::Cat;
        // 3층(85 §5): L1 이름·목록 · L2 컬럼 · L3 상세.
        let (l1, l2, l3) = self.meta.layer_bytes();
        // 보관한 DB 의 저장소(T-275 D3 · 정규화돼 목록 층만 남는다)도 메타 몫.
        let parked: usize = self
            .db_park
            .iter()
            .map(|p| {
                let (a, b, c) = p.meta.layer_bytes();
                a + b + c
            })
            .sum();
        acc.add(Cat::Meta, (l1 + parked) as u64);
        acc.add(Cat::MetaCols, l2 as u64);
        acc.add(Cat::MetaDetail, (l3 + self.detail_cache.bytes()) as u64);
        let icons: usize = self
            .icon_cache
            .values()
            .map(|i| i.rgba.len())
            .sum::<usize>()
            + self
                .brand_cache
                .values()
                .map(|i| i.rgba.len())
                .sum::<usize>();
        acc.add(Cat::Icons, icons as u64);
    }

    /// ★ 트리 바이트 진단(T-184 S0 · `mem.dump` 의 `Tree*` 줄): 노드 배열 · 문자열 힙 · 주인 사본 · 소문자 라벨 사본.
    /// 살아 있는 노드 = 뿌리에서 `children` 으로 닿는 것 · 떼어 낸 노드 = 그 밖(자리는 남아 있다).
    pub(crate) fn tree_stat(&self) -> TreeStat {
        let mut live = vec![false; self.nodes.len()];
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            if i < live.len() && !live[i] {
                live[i] = true;
                stack.extend(self.nodes[i].children.iter().copied());
            }
        }
        let mut st = TreeStat {
            node_bytes: self.nodes.capacity() * std::mem::size_of::<Slot>(),
            ..TreeStat::default()
        };
        for (i, n) in self.nodes.iter().enumerate() {
            st.node_bytes += n.children.capacity() * std::mem::size_of::<usize>();
            let strs = match &n.kind {
                Kind::Root | Kind::Sub(_) | Kind::Tomb => 0,
                Kind::Schema(s) | Kind::Database(s) => s.len(),
                Kind::Folder { schema, .. } => schema.len(),
                Kind::Object(o) => o.heap(),
                Kind::Column(c) => {
                    std::mem::size_of::<ColumnInfo>()
                        + c.name.capacity()
                        + c.data_type.capacity()
                        + c.default.capacity()
                }
                Kind::Item(it) => {
                    std::mem::size_of::<SubItem>()
                        + it.name.capacity()
                        + it.detail.capacity()
                        + it.status.capacity()
                }
                Kind::Group { db, .. } => db.as_ref().map_or(0, |d| d.len()),
            } + self.err_text.get(&i).map_or(0, String::capacity);
            if live[i] {
                st.live += 1;
                st.str_live += strs;
            } else {
                st.detached += 1;
                st.str_detached += strs;
            }
        }
        // 주인 사본 = 조립으로 못 맞춰 따로 든 것뿐(평소 0).
        st.owner_copies = self
            .owner_over
            .values()
            .map(|o| {
                std::mem::size_of::<ObjectInfo>()
                    + o.db.capacity()
                    + o.schema.capacity()
                    + o.name.capacity()
                    + o.status.capacity()
                    + o.modified.capacity()
                    + o.extra.capacity()
            })
            .sum();
        st.lower = self.lower_labels.capacity() * std::mem::size_of::<Option<Box<str>>>()
            + self
                .lower_labels
                .iter()
                .map(|l| l.as_ref().map_or(0, |s| s.len()))
                .sum::<usize>();
        st
    }

    /// ★ 자동 완성이 청한 **종류 하나** 적재(사용자 10-09 "ALTER TABLE 자료형 팝업에서 선택 불가"): 종전 [`Self::request_objects`]는
    /// 관계 넷(+루틴)만 읽어 `Type`(사용자 정의 타입) · 루틴 끔일 때의 `Function`/`Package` 버킷이 영영 Missing → 팝업이 "불러오는 중"을
    /// 유지한 채 메타가 올 때마다 다시 조립돼 선택이 풀렸다. 이미 읽었거나 읽는 중·실패면 0 · SQL Server `DB.스키마` 복합 열쇠 지원 ·
    /// 현재 스키마가 아니면 회수 대상.
    pub(crate) fn request_object_kind(&mut self, schema: &str, kind: ObjectKind) {
        let Some(d) = self.dialect else { return };
        if self.offline || schema.is_empty() || schema == nsql_catalog::DICT_SCHEMA {
            return;
        }
        if !nsql_catalog::kinds_for_server(d, &self.server_info.version).contains(&kind) {
            return;
        }
        let (sc, db) = match (d == Dialect::Mssql)
            .then(|| self.split_db_key(schema))
            .flatten()
        {
            Some((db, sc)) => (sc, Some(db)),
            None => (schema.to_string(), None),
        };
        // 팝업이 기다리는 요청 = 급한 세션(T-594).
        if !self.send_bucket(schema, kind, sc, db, true, true) {
            return;
        }
        let is_current = self
            .server_schema
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(schema));
        if !is_current
            && !self
                .intel_buckets
                .iter()
                .any(|(s, k)| s.eq_ignore_ascii_case(schema) && *k == kind)
        {
            self.intel_buckets.push((schema.to_string(), kind));
        }
        self.last_used = Instant::now();
        self.suspended = false;
    }

    /// 버킷(열쇠 × 종류)의 지금 채움 상태 — 스냅숏은 여기서 놓는다(쥔 채 표시하면 스냅숏 전체가 복제된다).
    fn bucket_cov(&self, key: &str, kind: ObjectKind) -> nsql_run::meta::Coverage {
        let snap = self.meta.snapshot();
        self.meta
            .names
            .find(key)
            .map_or(nsql_run::meta::Coverage::Missing, |s| {
                snap.coverage(s, kind)
            })
    }

    /// ★ 버킷 요청 하나(T-594): 아직 없거나 낡았으면(`names_ok` = 이름 층도) "불러오는 중"으로 표시하고 보낸다 — `urgent` =
    /// 급한 세션(팝업이 기다린다 · 호출 상한 있음) · 아니면 배경 세션(미리 읽기 · 상한 없음). **이미 읽는 중인데 급한 요청**이면
    /// 배경에 줄 선 것을 급한 세션으로 한 번 더 보낸다(승격 · 세대당 버킷당 한 번 — 배경 세션이 긴 질의에 묶여 있어도 완성이 뜬다).
    /// 반환 = 보냈는가.
    fn send_bucket(
        &mut self,
        key: &str,
        kind: ObjectKind,
        sc: String,
        db: Option<String>,
        urgent: bool,
        names_ok: bool,
    ) -> bool {
        use nsql_run::meta::Coverage;
        let cov = self.bucket_cov(key, kind);
        let fresh = match cov {
            Coverage::Missing | Coverage::Stale { .. } => true,
            Coverage::Names {
                upgrading: false, ..
            } => names_ok,
            _ => false,
        };
        let slot = (key.to_string(), kind);
        let promote = !fresh
            && urgent
            && matches!(
                cov,
                Coverage::Loading
                    | Coverage::Names {
                        upgrading: true,
                        ..
                    }
            )
            && !matches!(self.urgent_buckets.get(&slot), Some(u) if u.gen == self.gen);
        if !fresh && !promote {
            return false;
        }
        if fresh {
            self.meta.mark_loading(key, kind);
        }
        let req = Req::ObjectsMeta {
            gen: self.gen,
            schema: sc.clone(),
            kind,
            db: db.clone(),
            key: key.to_string(),
        };
        if urgent {
            let gen = self.gen;
            self.urgent_buckets.retain(|_, v| v.gen == gen);
            self.urgent_buckets.insert(
                slot,
                UrgentBucket {
                    gen,
                    sc,
                    db,
                    queued: promote,
                },
            );
            let _ = self.tx.send(req);
        } else {
            let _ = self.tx_bg.send(req);
        }
        true
    }

    /// ★ 사전(권한 반영 사전 뷰 · 한 요청이 수십 초 걸릴 수 있다)을 미뤄 둘 때(T-594): 이름 인덱스 선적재(L1)가 도는 접속에서는
    /// L1 이 끝난 뒤에 읽는다(`arm_warm`) — 접속 직후에 보내면 배경 세션이 그 질의에 묶여 L1 · 미리 읽기가 전부 뒤에 선다.
    /// 완성이 사전을 직접 청하면(급함) 미루지 않는다.
    fn dict_hold(&self) -> bool {
        let c = self.index_cfg;
        c.on && c.prefetch
            && !self.ssms_mode()
            && !self.schema_names().is_empty()
            && !self.l1_complete()
    }

    /// ★ 스키마 하나의 관계 객체(또는 `DICT_SCHEMA` = 사전 뷰)를 **배경 세션**으로(미리 읽기 · 워머 · 명시 갱신). 이미 읽었거나
    /// 읽는 중이면 0 · 실패한 것은 다시 묻지 않는다(26 §8). 현재 스키마·사전이 아닌 스키마는 회수 대상으로 적어 둔다.
    pub(crate) fn request_objects(&mut self, schema: &str) {
        self.request_objects_with(schema, false);
    }

    /// ★ 자동 완성 즉시 채움(T-594) — [`Self::request_objects`]와 같되 **급한 세션**으로(팝업이 기다린다 · 배경 세션의 사전 ·
    /// 미리 읽기 뒤에 서지 않는다). 사전만은 늘 배경 세션(긴 질의가 트리 클릭을 막지 않게).
    pub(crate) fn request_objects_urgent(&mut self, schema: &str) {
        self.request_objects_with(schema, true);
    }

    fn request_objects_with(&mut self, schema: &str, urgent: bool) {
        let Some(d) = self.dialect else { return };
        if self.offline {
            return;
        }
        // ★ SQL Server 3부 이름(10-01 ⑭): `DB.스키마` = 그 DB·스키마의 관계 객체(복합 열쇠 버킷 · 메타 세션이 `USE`로 따라감) ·
        //   `DB`(다른 DB 이름) = 그 DB의 스키마 목록(`(DB, Schema)` 버킷).
        if d == Dialect::Mssql {
            if let Some((db, sc)) = self.split_db_key(schema) {
                let mut kinds = vec![ObjectKind::Table, ObjectKind::View, ObjectKind::Synonym];
                if self.routines {
                    kinds.extend([ObjectKind::Function, ObjectKind::Procedure]);
                }
                for kind in kinds {
                    self.send_bucket(schema, kind, sc.clone(), Some(db.clone()), urgent, false);
                }
                self.last_used = Instant::now();
                self.suspended = false;
                return;
            }
            if self.is_other_db(schema) {
                if self.send_bucket(
                    schema,
                    ObjectKind::Schema,
                    String::new(),
                    Some(schema.to_string()),
                    urgent,
                    false,
                ) {
                    self.last_used = Instant::now();
                    self.suspended = false;
                }
                return;
            }
        }
        // ★ 빈 스키마 = 데이터베이스 버킷(10-01 ⑩ · `USE |` 완성 · SQL Server `sys.databases` · 그 밖 방언은 없음).
        if schema.is_empty() {
            if d == Dialect::Mssql
                && self.send_bucket(
                    schema,
                    ObjectKind::Database,
                    String::new(),
                    None,
                    urgent,
                    false,
                )
            {
                self.last_used = Instant::now();
                self.suspended = false;
            }
            return;
        }
        if schema == nsql_catalog::DICT_SCHEMA {
            if !matches!(
                self.bucket_cov(schema, ObjectKind::View),
                nsql_run::meta::Coverage::Missing | nsql_run::meta::Coverage::Stale { .. }
            ) {
                return;
            }
            // 미리 읽기가 보낸 사전은 L1 뒤로(표시도 하지 않는다 = `arm_warm` 이 다시 청한다 · T-594).
            if !urgent && self.dict_hold() {
                return;
            }
            self.meta.mark_loading(schema, ObjectKind::View);
            self.last_used = Instant::now();
            self.suspended = false;
            // ★ T-595(12-31): 뷰와 패키지를 따로 — 패키지 질의가 수십 초인 계정에서 뷰 후보가 그만큼 기다리지 않고,
            //   두 요청 사이에 다른 메타 요청도 끼어들 수 있다(같은 배경 세션 · 총 시간은 같다).
            for part in [
                nsql_catalog::DictPart::Views,
                nsql_catalog::DictPart::Packages,
            ] {
                let _ = self.tx_bg.send(Req::DictMeta {
                    gen: self.gen,
                    part,
                });
            }
            return;
        }
        let is_current = self
            .server_schema
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(schema));
        let mut sent = false;
        // 관계 넷 + (`intel.from_routines`) 함수·패키지·프로시저 — 종류당 `ALL_OBJECTS` 한 질의(26 §8 · 09-24).
        let mut kinds = vec![
            ObjectKind::Table,
            ObjectKind::View,
            ObjectKind::MaterializedView,
            ObjectKind::Synonym,
        ];
        if self.routines {
            kinds.extend([
                ObjectKind::Function,
                ObjectKind::Package,
                ObjectKind::Procedure,
            ]);
        }
        for kind in kinds {
            if !nsql_catalog::kinds_for_server(d, &self.server_info.version).contains(&kind) {
                continue;
            }
            if !self.send_bucket(schema, kind, schema.to_string(), None, urgent, true) {
                continue;
            }
            sent = true;
            if !is_current
                && !self
                    .intel_buckets
                    .iter()
                    .any(|(s, k)| s.eq_ignore_ascii_case(schema) && *k == kind)
            {
                self.intel_buckets.push((schema.to_string(), kind));
            }
        }
        if sent {
            self.last_used = Instant::now();
            self.suspended = false;
        }
    }

    /// ★ 미사용 판정 즉시 회수(사용자 09-23): `스키마.`로 읽어 온 버킷 가운데 `used(스키마)`가 거짓인 것(열린 문서 어디에도
    /// 그 이름이 없음)을 바로 버린다. 반환 = 비운 버킷 수.
    pub(crate) fn reclaim_intel_buckets(&mut self, used: &dyn Fn(&str) -> bool) -> usize {
        if self.intel_buckets.is_empty() {
            return 0;
        }
        let mut n = 0;
        let mut keep = Vec::with_capacity(self.intel_buckets.len());
        for (schema, kind) in std::mem::take(&mut self.intel_buckets) {
            if used(&schema) {
                keep.push((schema, kind));
            } else if self.meta.drop_bucket(&schema, kind) {
                n += 1;
            }
        }
        self.intel_buckets = keep;
        n
    }

    fn meta_load_objects(&mut self, schema: &str, kind: ObjectKind, list: &[ObjectInfo]) {
        // DB 전환 계측(T-275 D2): 전환 뒤 첫 버킷 적재(데이터베이스 목록 되심기 = 빈 스키마는 제외).
        if let (Some(t), false) = (self.db_trace.at, schema.is_empty()) {
            let ms = t.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
            self.db_trace.bucket_ms = Some(ms);
            self.db_trace.at = None;
            if std::env::var_os("NSQL_TRACE_META").is_some() {
                eprintln!(
                    "[meta] db-switch {} restored={} schemas_ms={} first_bucket_ms={ms} parked={}",
                    self.current_db.as_deref().unwrap_or(""),
                    u8::from(self.db_trace.restored),
                    self.db_trace
                        .schemas_ms
                        .map_or_else(|| "-".to_string(), |v| v.to_string()),
                    self.db_park.len()
                );
            }
        }
        let objs: Vec<nsql_run::meta::NewObj> = list
            .iter()
            .map(|o| nsql_run::meta::NewObj {
                name: o.name.clone(),
                status: match o.status.as_str() {
                    "VALID" => nsql_run::meta::ObjStatus::Valid,
                    "INVALID" => nsql_run::meta::ObjStatus::Invalid,
                    _ => nsql_run::meta::ObjStatus::Unknown,
                },
                modified: None,
                comment: None,
                extra: (!o.extra.is_empty()).then(|| o.extra.clone()),
            })
            .collect();
        self.meta.load_bucket(schema, kind, &objs, Self::now_secs());
    }

    fn meta_set_columns(&mut self, schema: &str, table: &str, list: &[ColumnInfo]) {
        let Some(id) = self
            .meta
            .snapshot()
            .lookup(&self.meta.names, Some(schema), table)
        else {
            return;
        };
        let cols: Vec<nsql_run::meta::NewCol> = list
            .iter()
            .map(|c| nsql_run::meta::NewCol {
                name: c.name.clone(),
                data_type: c.data_type.clone(),
                nullable: Some(c.nullable),
                position: c.position.clamp(0, u16::MAX as i64) as u16,
                default: (!c.default.is_empty()).then(|| c.default.clone()),
                comment: None,
                key: 0,
            })
            .collect();
        self.meta.set_columns(id, &cols, Self::now_secs());
    }

    fn meta_columns_error(&mut self, schema: &str, table: &str, _e: &str) {
        // 실패 = 상태만 되돌린다(Unknown) — 자동 재시도 없음(26 §8).
        let _ = (schema, table);
    }

    /// 자동 완성이 읽는 스냅샷(접속 전이면 빈 스냅샷).
    /// 이 칸의 메타에 스키마 목록이 있는가(비어 있으면 같은 카탈로그의 다른 칸 메타를 쓴다 · `ExplorerSet::meta_pane`).
    pub(crate) fn meta_has_schemas(&self) -> bool {
        !self.meta.snapshot().schemas.is_empty()
    }

    /// ★ 메타가 비었고 루트를 아직 안 읽었으면 루트 읽기를 시작한다(10-01 ㉗-g · 복원된 연결 칸의 루트가 접힌 채면 그 칸 메타가 비어
    ///   같은 카탈로그의 다른 칸 스냅숏으로 대신 답했고, 거기엔 이 세션 스키마 이름이 유휴 선적재 전까지 없었다). 시작했으면 true.
    pub(crate) fn kick_meta_load(&mut self) -> bool {
        if self.offline || self.nodes.is_empty() || self.nodes[0].state != LoadState::Idle {
            return false;
        }
        self.load(0);
        true
    }

    pub(crate) fn meta_view(
        &self,
    ) -> (
        &nsql_run::meta::Interner,
        std::sync::Arc<nsql_run::meta::Snapshot>,
    ) {
        (&self.meta.names, self.meta.snapshot())
    }

    /// 자동 완성 즉시 채움(47 §4): 그 테이블 컬럼을 메타 세션으로 1건 요청(트리 노드 없이 · 이미 로드/로딩 중이면 0).
    /// ★ Import 창(127 §2-2): 표의 열(이름 · 형)이 메타 캐시에 있으면 — 없으면 `None`(호스트는 `request_columns(.., true)` 뒤 다시 묻는다).
    pub(crate) fn columns_cached(
        &self,
        schema: Option<&str>,
        table: &str,
    ) -> Option<Vec<nsql_run::bulk::TargetCol>> {
        let snap = self.meta.snapshot();
        let schema_name = match schema {
            Some(s) => s.to_string(),
            None => self.meta.names.get(snap.current_schema?).to_string(),
        };
        let id = snap.lookup(&self.meta.names, Some(&schema_name), table)?;
        match snap.columns(id) {
            // ★ D-455(11-04): NULL 허용 · 기본값 · PK/UQ 비트도 — Import 창의 사전 판정(미연결 NOT NULL 차단 · 키 표시).
            nsql_run::meta::ColState::Loaded { cols, .. } => Some(
                cols.iter()
                    .map(|c| nsql_run::bulk::TargetCol {
                        name: self.meta.names.get(c.name).to_string(),
                        ty: self.meta.names.get(c.data_type).to_string(),
                        nullable: c.nullable,
                        has_default: c.default.is_some(),
                        pk: c.key & nsql_run::meta::KEY_PK != 0,
                        unique: c.key & nsql_run::meta::KEY_UQ != 0,
                    })
                    .collect(),
            ),
            _ => None,
        }
    }

    /// ★ Import 창 기존 표 콤보(D-455): 스키마의 표 이름(메타 캐시 버킷 · 정렬) — 버킷이 아직 없으면 `None`.
    pub(crate) fn tables_cached(&self, schema: Option<&str>) -> Option<Vec<String>> {
        let snap = self.meta.snapshot();
        let sym = match schema {
            Some(s) => snap
                .schemas
                .iter()
                .copied()
                .find(|x| self.meta.names.get(*x).eq_ignore_ascii_case(s))
                .or_else(|| self.meta.names.find(s))?,
            None => snap.current_schema?,
        };
        let b = snap.buckets.get(&(sym, ObjectKind::Table))?;
        let mut v: Vec<String> = b
            .objs
            .iter()
            .filter_map(|id| snap.objs.get(id.0 as usize))
            .map(|o| self.meta.names.get(o.name).to_string())
            .collect();
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup();
        Some(v)
    }

    pub(crate) fn request_columns(&mut self, schema: Option<&str>, table: &str, urgent: bool) {
        if self.dialect.is_none() {
            return;
        }
        let snap = self.meta.snapshot();
        let schema_name = match schema {
            Some(s) => s.to_string(),
            None => match snap.current_schema {
                Some(c) => self.meta.names.get(c).to_string(),
                None => return,
            },
        };
        let id = match snap.lookup(&self.meta.names, Some(&schema_name), table) {
            Some(id) => id,
            None => {
                // ★ 사전 객체(`ALL_TABLES` · `sys.tables` · `pg_catalog.pg_class` · 사용자 09-24 "ALL_TABLES 컬럼이 안 온다"):
                //   현재 스키마에 없으면 사전 버킷에서 찾는다(Oracle = 맨이름 · 그 밖 = `스키마.이름`).
                let dict_name = match (schema, self.dialect) {
                    (Some(s), Some(d)) if d != Dialect::Oracle => format!("{s}.{table}"),
                    _ => table.to_string(),
                };
                match snap.lookup(
                    &self.meta.names,
                    Some(nsql_catalog::DICT_SCHEMA),
                    &dict_name,
                ) {
                    Some(id) => id,
                    None => {
                        // 메타에 없는 이름 = 이번 세션에 생겼거나(L1 이름·디스크 캐시 이전) 아직 안 읽은 스키마 → 관계 목록을 다시 읽고 도착하면 재요청(1회).
                        let key =
                            format!("{}.{}", schema_name.to_lowercase(), table.to_lowercase());
                        if self.missing_cols.insert(key) {
                            self.meta.mark_stale(Some(&schema_name));
                            self.pending_cols.push((
                                schema_name.clone(),
                                table.to_string(),
                                urgent,
                            ));
                            self.request_objects_with(&schema_name, urgent);
                        }
                        return;
                    }
                }
            }
        };
        if !matches!(snap.columns(id), nsql_run::meta::ColState::Unknown) {
            return;
        }
        self.request_columns_for(id, urgent);
    }

    /// 객체 id로 컬럼 요청(사전 객체는 DB 소유 스키마로 질의 · 메타에는 자기 버킷 열쇠로 저장 · 09-24).
    fn request_columns_for(&mut self, id: nsql_run::meta::ObjId, urgent: bool) {
        let snap = self.meta.snapshot();
        let Some(o) = snap.object(id) else { return };
        let key_schema = self.meta.names.get(o.schema).to_string();
        let key_name = self.meta.names.get(o.name).to_string();
        let (db_schema, db_table) = if key_schema == nsql_catalog::DICT_SCHEMA {
            match self.dialect {
                Some(Dialect::Oracle) => ("SYS".to_string(), key_name.clone()),
                _ => match key_name.split_once('.') {
                    Some((s, n)) => (s.to_string(), n.to_string()),
                    None => ("main".to_string(), key_name.clone()),
                },
            }
        } else {
            (key_schema.clone(), key_name.clone())
        };
        // ★ 복합 열쇠 `DB.스키마`(⑭)면 그 DB로 `USE`한 뒤 `스키마`로 읽는다.
        let (db, db_schema) = match self.split_db_key(&db_schema) {
            Some((db, sc)) if key_schema != nsql_catalog::DICT_SCHEMA => (Some(db), sc),
            _ => (None, db_schema),
        };
        self.meta.mark_columns_loading(id);
        self.last_used = Instant::now();
        self.suspended = false;
        // 급한 것(팝업이 기다림)은 급한 세션 · 선적재는 백그라운드 세션(09-24).
        let tx = if urgent { &self.tx } else { &self.tx_bg };
        let _ = tx.send(Req::ColumnsMeta {
            gen: self.gen,
            schema: db_schema,
            table: db_table,
            urgent,
            key: (key_schema, key_name),
            pkg: o.kind == ObjectKind::Package,
            db,
        });
    }

    /// 완성 상세 카드 — 테이블 상세(제약·인덱스) 1건 요청(급한 세션 · 이미 있거나 읽는 중이면 0 · 09-24).
    pub(crate) fn request_detail(&mut self, id: nsql_run::meta::ObjId) {
        if self.dialect.is_none() || self.offline {
            return;
        }
        let snap = self.meta.snapshot();
        if !matches!(snap.detail(id), nsql_run::meta::DetailState::Unknown) {
            return;
        }
        let Some(o) = snap.object(id) else { return };
        if !o.kind.is_relation() {
            return;
        }
        let (schema, table) = (
            self.meta.names.get(o.schema).to_string(),
            self.meta.names.get(o.name).to_string(),
        );
        self.meta.mark_detail_loading(id);
        self.last_used = Instant::now();
        self.suspended = false;
        // 상세는 카드용(부차) — 백그라운드 세션에서(급한 컬럼 요청을 절대 막지 않게 · 09-24 실측 1.3 s).
        let _ = self.tx_bg.send(Req::DetailMeta {
            gen: self.gen,
            schema,
            table,
        });
    }

    /// ★ 테이블 구조 편집기의 읽기(119 · 11-27) — 급한 세션(사용자가 탭을 열고 기다린다 · 적용 직전 재확인도 이 길).
    pub(crate) fn request_table_edit(
        &mut self,
        schema: &str,
        table: &str,
        checks: Vec<String>,
        kind: nsql_ddl::EditKind,
    ) {
        self.last_used = Instant::now();
        self.suspended = false;
        let _ = self.tx.send(Req::TableEdit {
            gen: self.gen,
            schema: schema.to_string(),
            table: table.to_string(),
            checks,
            kind,
        });
    }

    /// ★ 루틴 인자 요청(T-317 · `EXEC proc |` 완성) — 모를 때 한 번 · 백그라운드 세션 · SQL Server 다른 DB 루틴은 `DB.스키마` 열쇠를 가른다.
    pub(crate) fn request_args(&mut self, id: nsql_run::meta::ObjId) {
        if self.dialect.is_none() || self.offline {
            return;
        }
        let snap = self.meta.snapshot();
        if !matches!(snap.args(id), nsql_run::meta::ArgState::Unknown) {
            return;
        }
        let Some(o) = snap.object(id) else { return };
        if !o.kind.is_routine() {
            return;
        }
        let schema_key = self.meta.names.get(o.schema).to_string();
        let (db, schema) = match (self.dialect, schema_key.split_once('.')) {
            (Some(Dialect::Mssql), Some((d, s))) if !s.is_empty() => (d.to_string(), s.to_string()),
            _ => (String::new(), schema_key),
        };
        let owner = ObjectInfo {
            db,
            schema,
            name: self.meta.names.get(o.name).to_string(),
            kind: o.kind,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        };
        self.meta.mark_args_loading(id);
        self.last_used = Instant::now();
        self.suspended = false;
        let _ = self.tx_bg.send(Req::Args {
            gen: self.gen,
            id,
            owner,
        });
    }

    /// 완성 상세 카드 — 객체 id로 컬럼 1건 요청(급한 세션).
    pub(crate) fn request_columns_by_id(&mut self, id: nsql_run::meta::ObjId) {
        if self.dialect.is_none() || self.offline {
            return;
        }
        let snap = self.meta.snapshot();
        if !matches!(snap.columns(id), nsql_run::meta::ColState::Unknown) {
            return;
        }
        let Some(o) = snap.object(id) else { return };
        if !o.kind.is_relation() && o.kind != ObjectKind::Package {
            return;
        }
        self.request_columns_for(id, true);
    }

    /// 라이브 로그 폴링 요청(메타 세션 · 진행 중이면 무시).
    pub(crate) fn live_poll(&mut self, req: LiveReq) {
        if self.live_inflight || self.offline || self.dialect != Some(Dialect::Oracle) {
            return;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        self.live_inflight = true;
        let _ = self.tx.send(Req::Live { gen: self.gen, req });
    }

    pub(crate) fn take_live(&mut self) -> Vec<LiveResult> {
        std::mem::take(&mut self.live_results)
    }

    /// 실행 감시 요청(docs/134) — 오프라인이면 안 함. 겹침은 간격(`run.watch_secs`)과 실행 번호가 막는다.
    pub(crate) fn run_watch(&mut self, sess: u64, run: u64, key: crate::app::runwatch::WatchKey) {
        // 앞 물음의 답이 아직이면 쌓지 않는다 — 막혔다 풀리는 순간 여러 답이 한꺼번에 와 "간격을 둔 두 번 확인"이 무너진다.
        if self.offline || self.run_watch_inflight.contains(&(self.gen, sess)) {
            return;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        self.run_watch_inflight.insert((self.gen, sess));
        let _ = self.tx.send(Req::RunWatch {
            gen: self.gen,
            sess,
            run,
            key,
        });
    }

    pub(crate) fn take_run_watch(&mut self) -> Vec<crate::app::runwatch::WatchResult> {
        std::mem::take(&mut self.run_watch_results)
    }

    /// 막힘 감지 요청(메타 세션 · 진행 중이면 무시 · 오프라인이면 안 함 — 접속한 적 없는 서버에 트래픽 0 · 26 §8).
    pub(crate) fn blockers_poll(&mut self, sid: &str) -> bool {
        if self.blockers_inflight || self.offline {
            return false;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        self.blockers_inflight = true;
        let _ = self.tx.send(Req::Blockers {
            gen: self.gen,
            sid: sid.to_string(),
        });
        true
    }

    pub(crate) fn take_blockers(&mut self) -> Vec<BlockersResult> {
        std::mem::take(&mut self.blockers_results)
    }

    /// 스레드 응답 반영 — 바뀐 게 있으면 true.
    pub(crate) fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok(resp) = self.rx.try_recv() {
            // ★ 옛 DB 에서 돈 저장소 응답은 버린다(T-275 D1.b · 기다리던 표식은 전환 때 이미 걷었다).
            let mut stale = false;
            let resp = match resp {
                Resp::InDb { epoch, inner } => {
                    if epoch != self.db_epoch {
                        match stale_pass(&inner) {
                            Some(s) => stale = s,
                            None => continue,
                        }
                    }
                    *inner
                }
                r => r,
            };
            // 저장소만 바뀌는 응답은 화면 변경으로 세지 않는다(`meta_only_changed` · 위 필드 주석).
            if matches!(resp, Resp::ColumnsMeta { .. } | Resp::DictMeta { .. }) {
                self.meta_only_changed = true;
            } else {
                changed = true;
            }
            match resp {
                Resp::Opened { gen, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    match r {
                        Ok((d, desc, info)) => {
                            self.dialect = Some(d);
                            self.conn_desc = desc;
                            // 현재 DB는 DB 전환이 있는 방언만(SQL Server·MySQL) — Oracle의 `DB_NAME`은 스키마와 겹쳐(APPDB) 전환 판정을 흐린다(⑮).
                            self.current_db = (matches!(d, Dialect::Mssql | Dialect::Mysql)
                                && !info.current_db.is_empty())
                            .then(|| info.current_db.clone());
                            self.server_info = info;
                            self.actions.push(ExplorerAction::ServerInfo);
                            if std::mem::take(&mut self.rebinding) {
                                // 자격만 바뀐 재접속(카탈로그 공유 · docs/54 §10) — 트리·메타는 그대로.
                                continue;
                            }
                            let root = &mut self.nodes[0];
                            root.expandable = true;
                            root.state = LoadState::Idle;
                            // 접속되면 스키마 1단계는 바로 펼친다(docs/28 §0-1 · 그 아래는 안 읽음).
                            self.toggle(0);
                        }
                        Err(e) => {
                            // 재결합이 실패했다 — 표식을 내린다(남으면 다음 정상 접속의 응답이 "자격만 바뀜"으로 빠져 루트가 멈춘다).
                            self.rebinding = false;
                            self.set_err(0, e);
                        }
                    }
                }
                Resp::Schemas {
                    gen,
                    node,
                    r,
                    current,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.node_reqs = self.node_reqs.saturating_sub(1);
                    // 답이 왔다 = 기다림 끝(타임아웃 설정과 무관 · 남으면 압축이 영영 안 된다).
                    self.loading_since.remove(&node);
                    match r {
                        // ★ SSMS 골격(101): 루트의 스키마 목록 = 메타(완성·인덱스)만 · 보안 ▸ 스키마 묶음 = 잎 목록.
                        Ok(list) if self.ssms_mode() => {
                            if node == 0 {
                                self.meta_set_schemas(&list, current.as_deref());
                                self.actions.push(ExplorerAction::ServerInfo);
                                self.preload_meta();
                                self.index_invalidate();
                                self.seed_from_cache();
                            } else {
                                let depth = self.depth_of(node) + 1;
                                let kids: Vec<Node> = list
                                    .into_iter()
                                    .map(|s| Node {
                                        kind: NodeKind::Schema(s),
                                        depth,
                                        children: Vec::new(),
                                        expanded: false,
                                        expandable: false,
                                        state: LoadState::Loaded,
                                    })
                                    .collect();
                                if self.soft.remove(&node) {
                                    self.diff_children(node, kids);
                                } else {
                                    self.set_children(node, kids);
                                }
                            }
                        }
                        Ok(list) => {
                            self.meta_set_schemas(&list, current.as_deref());
                            self.actions.push(ExplorerAction::ServerInfo);
                            let mut kids: Vec<Node> = list
                                .into_iter()
                                .map(|s| Node {
                                    kind: NodeKind::Schema(s),
                                    depth: 1,
                                    children: Vec::new(),
                                    expanded: false,
                                    expandable: true,
                                    state: LoadState::Idle,
                                })
                                .collect();
                            // DB 수준 폴더(PG Extensions·Event Triggers · 83 §1) = 스키마 목록 뒤 · 스키마 없음("").
                            if let Some(d) = self.dialect {
                                for k in nsql_catalog::db_kinds_for(d) {
                                    kids.push(Node {
                                        kind: NodeKind::Folder {
                                            schema: String::new(),
                                            kind: *k,
                                        },
                                        depth: 1,
                                        children: Vec::new(),
                                        expanded: false,
                                        expandable: true,
                                        state: LoadState::Idle,
                                    });
                                }
                            }
                            if self.soft.remove(&node) {
                                self.diff_children(node, kids);
                            } else {
                                self.set_children(node, kids);
                                self.select_current_schema();
                                self.preload_meta();
                                // 스키마 목록이 새로 왔다 = 인덱스는 처음부터(검색 중이면 바로 다시 채움 — 필터 중 새 접속 · 사용자 09-25 1번 이미지).
                                self.index_invalidate();
                                // ★ 디스크 캐시 심기(85 §9): 지난 실행의 이름을 Names로 — 서버 L1이 곧 덮어쓴다(index_done엔 넣지 않음).
                                self.seed_from_cache();
                            }
                        }
                        // 조용한 갱신의 실패는 옛 트리를 그대로 둔다(오류 행으로 바꾸지 않는다).
                        Err(e) => {
                            if !self.soft.remove(&node) {
                                self.set_error(node, e);
                            }
                        }
                    }
                    self.schemas_resp_done(node);
                }
                // ★ 101 §2: 루트 = [데이터베이스 ▸ (시스템 DB ▸ …) · 사용자 DB …] + [서버 개체 ▸ 연결된 서버] · 현재 DB 자동 펼침.
                Resp::Databases { gen, node, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.node_reqs = self.node_reqs.saturating_sub(1);
                    // 답이 왔다 = 기다림 끝(타임아웃 설정과 무관 · 남으면 압축이 영영 안 된다).
                    self.loading_since.remove(&node);
                    match r {
                        Ok(list) => {
                            // 완성(`USE` 뒤 · 10-01 ⑩)용 버킷 — 스키마 "" · 종류 Database.
                            self.meta_load_objects("", ObjectKind::Database, &list);
                            let soft = self.soft.remove(&node);
                            let depth = self.depth_of(node) + 1;
                            // 루트 = 데이터베이스 · 보안(서버) · 서버 개체(10-01 ㉖ · SSMS 순서).
                            let root_kids = vec![
                                group_node(None, GroupKind::Databases, depth),
                                group_node(None, GroupKind::ServerSecurity, depth),
                                group_node(None, GroupKind::ServerObjects, depth),
                            ];
                            self.diff_children(node, root_kids);
                            let gi = self.nodes[node].children[0];
                            let (user, sys) = ssms_split_dbs(&list, depth + 1);
                            let mut kids = Vec::new();
                            if self.show_system_dbs && !sys.is_empty() {
                                kids.push(group_node(None, GroupKind::SystemDbs, depth + 1));
                            }
                            kids.extend(user);
                            self.diff_children(gi, kids);
                            if self.show_system_dbs && !sys.is_empty() {
                                let si = self.nodes[gi].children[0];
                                self.diff_children(si, sys);
                            }
                            if !soft {
                                self.expand_current_db();
                                // ★ 루트(DB 목록)가 다 읽혔다 = 검색 단위(DB)가 생겼다(T-351 · 10-15 E2E ⑦): 접속 직후 바로 친 필터는
                                //   루트 미완료로 인덱스를 못 시작했으므로 여기서 다시(스키마 목록 응답의 `index_invalidate`와 같은 역할).
                                self.index_invalidate();
                            }
                        }
                        Err(e) => {
                            if !self.soft.remove(&node) {
                                self.set_error(node, e);
                            }
                        }
                    }
                }
                Resp::Index { gen, schema, db, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    let key = index_key(&schema, db.as_deref());
                    if self.index_inflight.as_deref() == Some(key.as_str()) {
                        self.index_inflight = None;
                    }
                    self.index_last_at = Some(Instant::now());
                    match r {
                        Ok((list, trunc)) => {
                            // ★ L1 = MetaStore 한 곳(85 §2): 스키마의 모든 종류를 한 번에(빈 종류 = 부정 캐시) · 완성·검색이 같은 표를 읽는다 ·
                            //   일치는 스레드가 `Resp::Hits`로 따로 준다(UI 스캔 0). SSMS DB 단위(스키마 "")는 **현재 DB**일 때만 스키마별로 메타에
                            //   (메타 = 현재 DB 것만 · 101 · 다른 DB 분은 검색 스레드 사본으로 충분).
                            if let Some(d) = self.dialect {
                                let is_cur = db.as_deref().is_none_or(|x| {
                                    self.current_db
                                        .as_deref()
                                        .is_some_and(|c| c.eq_ignore_ascii_case(x))
                                });
                                if !schema.is_empty() {
                                    let names: Vec<(ObjectKind, String, String)> = list
                                        .into_iter()
                                        .map(|e| (e.kind, e.name, e.extra))
                                        .collect();
                                    self.meta.load_names_x(
                                        &schema,
                                        nsql_catalog::kinds_for_server(
                                            d,
                                            &self.server_info.version,
                                        ),
                                        &names,
                                        Self::now_secs(),
                                    );
                                } else if is_cur {
                                    let mut by: std::collections::BTreeMap<
                                        String,
                                        Vec<(ObjectKind, String, String)>,
                                    > = std::collections::BTreeMap::new();
                                    for e in list {
                                        by.entry(e.schema)
                                            .or_default()
                                            .push((e.kind, e.name, e.extra));
                                    }
                                    for (sc, names) in by {
                                        self.meta.load_names_x(
                                            &sc,
                                            nsql_catalog::kinds_for_server(
                                                d,
                                                &self.server_info.version,
                                            ),
                                            &names,
                                            Self::now_secs(),
                                        );
                                    }
                                }
                            }
                            self.index_truncated |= trunc;
                            self.index_done.insert(key);
                            if self.l1_complete() {
                                self.arm_warm();
                                self.save_cache();
                            }
                        }
                        // 실패한 단위 = 트리에 읽힌 것만 검색 대상(다음 무효화 때 다시) — "일치 0"과 구별되게 남긴다
                        //   (T-209 구멍 4 · 헤더 "인덱스 실패 n" · 진단 줄 `index_err`).
                        Err(e) => {
                            if self.index_errs.len() < 8
                                && !self.index_errs.iter().any(|(k, _)| *k == key)
                            {
                                self.index_errs.push((key.clone(), e));
                            }
                            self.index_done.insert(key);
                        }
                    }
                    if self.filter.is_some() {
                        self.pump_index();
                    } else {
                        // L1은 검색이 없어도 이어 간다(간격은 `l1_step`이).
                        self.index_last_at = Some(Instant::now());
                    }
                }
                Resp::Details { gen, owner, col, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    if let Ok(secs) = &r {
                        let key = match &col {
                            Some(c) => DetailTarget::Column {
                                owner: owner.clone(),
                                col: c.clone(),
                            }
                            .key(),
                            None => DetailTarget::Object(owner.clone()).key(),
                        };
                        self.detail_cache.insert(
                            key,
                            secs.clone(),
                            detail_bytes(secs),
                            Self::now_secs(),
                        );
                    }
                    self.actions.push(ExplorerAction::Details { owner, col, r });
                }
                Resp::Comments {
                    gen,
                    owner,
                    table,
                    cols,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.actions.push(ExplorerAction::Comments {
                        owner,
                        table,
                        cols,
                        server: None,
                    });
                }
                Resp::Sizes {
                    gen,
                    schema,
                    kind,
                    db,
                    r,
                } => {
                    if gen != self.gen || !self.sizes_on {
                        continue;
                    }
                    if db.is_none() {
                        self.sizes_pending.remove(&(schema.clone(), kind));
                    }
                    // 실패를 조용히 삼키지 않는다(사용자 11-19 · 권한·질의 오류가 "빈 칸"으로만 보였다) — 진단 출력 한 줄.
                    if let Err(e) = &r {
                        eprintln!("explorer: object sizes {schema} {kind:?} failed: {e}");
                    }
                    // SSMS(㉕-c): 이름이 `스키마.이름`으로 오고 키 스키마는 `DB.스키마` · 읽음 표식은 `DB.`(그 DB 전체).
                    if let Ok(list) = r {
                        for (name, bytes) in list {
                            let key = match (&db, name.split_once('.')) {
                                (Some(d), Some((sc, nm))) => {
                                    (format!("{d}.{sc}"), kind, nm.to_string())
                                }
                                _ => (schema.clone(), kind, name),
                            };
                            self.sizes.insert(key, bytes);
                        }
                    }
                    // 시도했으면 읽음(빈 결과·실패 포함) — 세 종류를 다 시도하면 스키마 합의 `+`가 사라진다.
                    let loaded_key = match &db {
                        Some(d) => format!("{d}."),
                        None => schema,
                    };
                    self.sizes_loaded.insert((loaded_key, kind));
                }
                Resp::SizeOne {
                    gen,
                    schema,
                    kind,
                    name,
                    bytes,
                } => {
                    if gen != self.gen || !self.sizes_on {
                        continue;
                    }
                    if let Some(b) = bytes {
                        self.sizes.insert((schema, kind, name), b);
                        changed = true;
                    }
                }
                Resp::DbSizes { gen, r } => {
                    if gen != self.gen || !self.sizes_on {
                        continue;
                    }
                    // 실패(권한 없음 등) = 조용히(용량 글만 안 보인다 · `Resp::Sizes`와 같게).
                    if let Ok(list) = r {
                        for (name, data, log) in list {
                            self.db_sizes.insert(name, (data, log));
                        }
                    }
                }
                Resp::SchemaComments {
                    gen,
                    schema,
                    db,
                    tables,
                    cols,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    let key = index_key(&schema, db.as_deref());
                    if self.comment_inflight.as_deref() == Some(key.as_str()) {
                        self.comment_inflight = None;
                        self.warm_last = Some(Instant::now());
                    }
                    self.desc_comments_done.insert(key.clone());
                    self.desc_comments.insert(
                        key,
                        tables
                            .iter()
                            .filter_map(|(t, c)| c.as_ref().map(|c| (t.to_lowercase(), c.clone())))
                            .collect(),
                    );
                    if !schema.is_empty() {
                        self.meta.set_schema_comments(&schema, &tables, &cols);
                        // 진단(10-21): 테이블 0 · 컬럼 n이면 테이블 질의가 실패한 것 — 카드는 상세(L3)로 보충한다(`comment_known`).
                        if std::env::var_os("NSQL_TRACE_META").is_some() {
                            eprintln!(
                                "[meta] schema comments {schema}: tables {} · cols {}",
                                tables.len(),
                                cols.len()
                            );
                        }
                    }
                    // ★ 설명 포함 검색(10-15): 트리에 이미 있는 노드도 설명으로 다시 거른다(스레드 일치는 `Resp::Hits`로 따로 온다).
                    if self.filter.is_some() && self.index_cfg.search_desc {
                        self.refilter();
                    }
                    self.actions.push(ExplorerAction::CommentsLoaded { schema });
                }
                Resp::Hits { gen, rev, hits } => {
                    if gen != self.gen || rev != self.filter_rev || self.filter.is_none() {
                        continue;
                    }
                    // 이 검색어의 답이 왔다(구멍 3) · 묶음이 상한을 채웠으면 잘린 것(구멍 5 · 묶음 = 단위 하나 또는 전체).
                    self.hits_wait = None;
                    let t0 = Instant::now();
                    let n = hits.len();
                    if n >= self.index_cfg.hits_max.max(1) {
                        self.hits_capped = true;
                    }
                    let added = self.materialize_hits(&hits);
                    let t1 = Instant::now();
                    // 새 노드가 없으면 다시 거를 것도 없다(입력마다 두 번 걸리던 refilter 하나 절감).
                    if added > 0 {
                        self.refilter();
                    }
                    let t2 = Instant::now();
                    self.pump_complete();
                    let ms = t0.elapsed().as_millis();
                    if ms >= 20 {
                        eprintln!(
                            "[explorer] hits {n} took {ms} ms (materialize {} · refilter {} · nodes {})",
                            (t1 - t0).as_millis(),
                            (t2 - t1).as_millis(),
                            self.nodes.len()
                        );
                    }
                }
                Resp::Objects { gen, node, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.node_reqs = self.node_reqs.saturating_sub(1);
                    // 답이 왔다 = 기다림 끝(타임아웃 설정과 무관 · 남으면 압축이 영영 안 된다).
                    self.loading_since.remove(&node);
                    let was_completing = self.completing == Some(node);
                    if was_completing {
                        self.completing = None;
                    }
                    match r {
                        Ok(list) => {
                            // ★ 101: 다른 DB의 객체는 `db`를 달고(요청·소스·상세가 그 DB로) · 메타는 현재 DB 것만.
                            let db = self.db_of(node);
                            // DB 를 모르는 노드(스키마 트리)의 옛 전환 세대 응답 = 옛 DB 것 → 저장소에 넣지 않는다(T-275).
                            let is_cur = match db.as_deref() {
                                Some(d) => self
                                    .current_db
                                    .as_deref()
                                    .is_some_and(|c| c.eq_ignore_ascii_case(d)),
                                None => !stale,
                            };
                            let list: Vec<ObjectInfo> = list
                                .into_iter()
                                .map(|mut o| {
                                    if let Some(d) = &db {
                                        o.db = d.clone();
                                    }
                                    o
                                })
                                .collect();
                            if let NodeKind::Folder { schema, kind } = &self.full(node) {
                                let (s, k) = (schema.clone(), *kind);
                                if s.is_empty() && is_cur && self.ssms_mode() {
                                    // SSMS 골격 = 폴더가 모든 스키마 → 스키마별로 나눠 메타에(완성은 스키마 버킷).
                                    let mut by: std::collections::BTreeMap<
                                        String,
                                        Vec<ObjectInfo>,
                                    > = std::collections::BTreeMap::new();
                                    for o in &list {
                                        if !o.schema.is_empty() {
                                            by.entry(o.schema.clone()).or_default().push(o.clone());
                                        }
                                    }
                                    for (sc, objs) in by {
                                        self.meta_load_objects(&sc, k, &objs);
                                        self.intel_buckets.retain(|(a, b)| {
                                            !(a.eq_ignore_ascii_case(&sc) && *b == k)
                                        });
                                    }
                                }
                                // ★ SSMS 폴더(스키마 빈 값 · ㉕-c "테이블 옆 용량이 안 보인다"): 그 DB 전 스키마 용량을 한 번(키 = `DB.스키마`).
                                // 현재 DB가 아니어도(㉕-d · master인 채 APPDB_MS Tables) — DB는 `db_of`로 안다.
                                if s.is_empty()
                                    && self.ssms_mode()
                                    && self.sizes_on
                                    && Self::sizeable(k)
                                {
                                    let db = self.db_of(node).or_else(|| self.current_db.clone());
                                    if db.is_some() {
                                        let _ = self.tx_bg.send(Req::Sizes {
                                            gen: self.gen,
                                            schema: String::new(),
                                            kind: k,
                                            db,
                                        });
                                    }
                                }
                                if !s.is_empty() && is_cur {
                                    self.meta_load_objects(&s, k, &list);
                                    self.intel_buckets
                                        .retain(|(a, b)| !(a.eq_ignore_ascii_case(&s) && *b == k));
                                    // ★ 86 §5: 관계 폴더가 읽히면 그 스키마 코멘트를 뒤에서(기본 목록 뒤 · 순서대로).
                                    if k.is_relation() {
                                        self.enqueue_schema_comments(&s);
                                    }
                                    // ★ 용량(사용자 09-30 · 지연 로딩): 이 폴더의 종류가 용량 대상이면 백그라운드 메타 세션으로 한 번.
                                    if self.sizes_on && Self::sizeable(k) {
                                        self.sizes_pending.insert((s.clone(), k));
                                        let _ = self.tx_bg.send(Req::Sizes {
                                            gen: self.gen,
                                            schema: s.clone(),
                                            kind: k,
                                            db: None,
                                        });
                                    }
                                    // 스레드의 이름 사본도 전체 목록으로(84 §6).
                                    if self.index_done.contains(&s) {
                                        let _ = self.tx_bg.send(Req::NamesUpdate {
                                            gen: self.gen,
                                            schema: s.clone(),
                                            kind: k,
                                            names: list.iter().map(|o| o.name.clone()).collect(),
                                        });
                                    }
                                }
                            }
                            let depth = self.depth_of(node) + 1;
                            let dlg = self.dialect;
                            let kids: Vec<Node> = list
                                .into_iter()
                                .map(|o| Node {
                                    // 하위 폴더가 하나라도 있으면 펼침(83 §1 표).
                                    expandable: dlg.is_some_and(|d| {
                                        !nsql_catalog::sub_kinds(d, o.kind).is_empty()
                                    }),
                                    kind: NodeKind::Object(o),
                                    depth,
                                    children: Vec::new(),
                                    expanded: false,
                                    state: LoadState::Idle,
                                })
                                .collect();
                            if self.soft.remove(&node) {
                                self.diff_children(node, kids);
                            } else {
                                self.set_children(node, kids);
                            }
                        }
                        Err(e) => {
                            if !self.soft.remove(&node) {
                                self.set_error(node, e);
                            }
                        }
                    }
                    if was_completing {
                        self.pump_complete();
                    }
                }
                Resp::Columns { gen, node, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.node_reqs = self.node_reqs.saturating_sub(1);
                    // 답이 왔다 = 기다림 끝(타임아웃 설정과 무관 · 남으면 압축이 영영 안 된다).
                    self.loading_since.remove(&node);
                    match r {
                        Ok(list) => {
                            // 컬럼 폴더의 주인(관계)만 메타에(83 §1 — 인덱스 컬럼은 `SubItems` 길).
                            // ★ 메타 저장소는 **현재 DB** 의 것이다(T-275): 다른 DB 의 노드(SSMS 골격의 Databases 층)에서 온 컬럼을
                            //   넣으면 현재 DB 의 같은 `스키마.이름` 표를 덮는다(완성 · 카드가 남의 컬럼을 보인다 · 다시 읽지도 않는다).
                            //   바로 위 `Resp::Objects` 의 `is_cur` 와 같은 판정 — 트리 노드에는 그대로 붙인다.
                            let owner = match &self.full(node) {
                                NodeKind::Object(o) => {
                                    Some((o.db.clone(), o.schema.clone(), o.name.clone()))
                                }
                                NodeKind::Sub { owner, .. } if owner.kind.is_relation() => Some((
                                    owner.db.clone(),
                                    owner.schema.clone(),
                                    owner.name.clone(),
                                )),
                                _ => None,
                            };
                            if let Some((d, s, n)) = owner {
                                let is_cur = if d.is_empty() {
                                    !stale
                                } else {
                                    self.current_db
                                        .as_deref()
                                        .is_some_and(|c| c.eq_ignore_ascii_case(&d))
                                };
                                if is_cur {
                                    self.meta_set_columns(&s, &n, &list);
                                }
                            }
                            let depth = self.depth_of(node) + 1;
                            let kids: Vec<Node> = list
                                .into_iter()
                                .map(|c| Node {
                                    kind: NodeKind::Column(c),
                                    depth,
                                    children: Vec::new(),
                                    expanded: false,
                                    expandable: false,
                                    state: LoadState::Loaded,
                                })
                                .collect();
                            if self.soft.remove(&node) {
                                self.diff_children(node, kids);
                            } else {
                                self.set_children(node, kids);
                            }
                        }
                        Err(e) => {
                            if !self.soft.remove(&node) {
                                self.set_error(node, e);
                            }
                        }
                    }
                }
                Resp::SubItems { gen, node, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.node_reqs = self.node_reqs.saturating_sub(1);
                    // 답이 왔다 = 기다림 끝(타임아웃 설정과 무관 · 남으면 압축이 영영 안 된다).
                    self.loading_since.remove(&node);
                    // ★ 테이블의 Indexes 하위 폴더 = 그 스키마의 인덱스 용량을 한 번(이미 있으면 생략 · 사용자 09-30).
                    if let (true, NodeKind::Sub { owner, sub }) = (self.sizes_on, &self.full(node))
                    {
                        // SSMS(㉕-c) = 그 DB 전체 인덱스 용량(키 `DB.`) · 그 밖 = 스키마.
                        let ssms = self.ssms_mode();
                        let db = if ssms {
                            self.db_of(node).or_else(|| self.current_db.clone())
                        } else {
                            None
                        };
                        let loaded_key = match &db {
                            Some(d) => format!("{d}."),
                            None => owner.schema.clone(),
                        };
                        // ★ 조용한 갱신(DDL 뒤 · F5)으로 다시 읽을 때는 용량도 다시(사용자 11-19 · 종전 = 처음 한 번뿐이라
                        //   나중에 만든 인덱스가 빈 칸이었다).
                        if *sub == SubKind::Indexes
                            && (self.soft.contains(&node)
                                || !self.sizes_loaded.contains(&(loaded_key, ObjectKind::Index)))
                        {
                            if db.is_none() {
                                self.sizes_pending
                                    .insert((owner.schema.clone(), ObjectKind::Index));
                            }
                            let _ = self.tx_bg.send(Req::Sizes {
                                gen: self.gen,
                                schema: if ssms {
                                    String::new()
                                } else {
                                    owner.schema.clone()
                                },
                                kind: ObjectKind::Index,
                                db,
                            });
                        }
                    }
                    match r {
                        Ok(list) => {
                            let depth = self.depth_of(node) + 1;
                            // ★ 패키지 멤버 잎(Procedures/Functions)은 Arguments 폴더를 가진다(사용자 09-29) · 연결된 서버의
                            //   카탈로그 잎은 Tables 폴더를 가진다(T-272 · 11-21).
                            let expandable = match (&self.full(node), self.dialect) {
                                (NodeKind::Sub { owner, sub }, Some(d)) => {
                                    matches!(
                                        owner.kind,
                                        ObjectKind::Package | ObjectKind::LinkedServer
                                    ) && !nsql_catalog::member_sub_kinds(d, *sub).is_empty()
                                }
                                _ => false,
                            };
                            let kids: Vec<Node> = list
                                .into_iter()
                                .map(|it| {
                                    // 본문 전용(비공개) 멤버는 `ALL_ARGUMENTS`에 인자가 없다 → 펼치지 않는다(11-25).
                                    let expandable =
                                        expandable && it.status != nsql_catalog::PRIVATE_MEMBER;
                                    (it, expandable)
                                })
                                .map(|(it, expandable)| Node {
                                    kind: NodeKind::Item(it),
                                    depth,
                                    children: Vec::new(),
                                    expanded: false,
                                    expandable,
                                    state: if expandable {
                                        LoadState::Idle
                                    } else {
                                        LoadState::Loaded
                                    },
                                })
                                .collect();
                            if self.soft.remove(&node) {
                                self.diff_children(node, kids);
                            } else {
                                self.set_children(node, kids);
                            }
                        }
                        Err(e) => {
                            if !self.soft.remove(&node) {
                                self.set_error(node, e);
                            }
                        }
                    }
                }
                Resp::ColumnsMeta {
                    gen,
                    schema,
                    table,
                    r,
                    key,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    if let Some(w) = self.warm_inflight {
                        let done =
                            self.meta
                                .snapshot()
                                .lookup(&self.meta.names, Some(&key.0), &key.1)
                                == Some(w);
                        if done {
                            self.warm_inflight = None;
                            self.warm_last = Some(Instant::now());
                        }
                    }
                    match r {
                        Ok(list) => self.meta_set_columns(&key.0, &key.1, &list),
                        Err(e) => {
                            self.meta_columns_error(&schema, &table, &e);
                            // 실패 = 상태 되돌림(다음 요청 때 다시 · 자동 재시도 없음).
                            if let Some(id) =
                                self.meta
                                    .snapshot()
                                    .lookup(&self.meta.names, Some(&key.0), &key.1)
                            {
                                self.meta.reset_columns(id);
                            }
                        }
                    }
                }
                Resp::ObjectsMeta {
                    gen,
                    schema,
                    kind,
                    r,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    let urgent = self.urgent_buckets.remove(&(schema.clone(), kind));
                    match r {
                        Ok(list) => {
                            self.meta_load_objects(&schema, kind, &list);
                            self.retry_pending_cols(&schema);
                            // ★ L2(85 §3): 현재 스키마의 관계 목록이 오면 그 컬럼을 뒤에서 미리 읽는 큐에.
                            if kind.is_relation()
                                && self
                                    .server_schema
                                    .as_deref()
                                    .is_some_and(|c| c.eq_ignore_ascii_case(&schema))
                            {
                                self.enqueue_warm_columns(&schema, kind);
                            }
                        }
                        Err(e) => {
                            // 같은 버킷을 두 세션이 읽을 수 있다(T-594 승격) — 다른 쪽 답이 이미 채웠으면 오류로 덮지 않는다.
                            let loading = matches!(
                                self.bucket_cov(&schema, kind),
                                nsql_run::meta::Coverage::Loading
                                    | nsql_run::meta::Coverage::Names {
                                        upgrading: true,
                                        ..
                                    }
                            );
                            match urgent {
                                // 급한 세션의 실패(호출 상한 등) = 배경 세션으로 한 번 넘긴다(상한 없음 · 이미 줄 서 있으면 그 답을 기다린다).
                                Some(u) if loading && u.gen == self.gen => {
                                    if !u.queued {
                                        let _ = self.tx_bg.send(Req::ObjectsMeta {
                                            gen,
                                            schema: u.sc,
                                            kind,
                                            db: u.db,
                                            key: schema.clone(),
                                        });
                                    }
                                }
                                _ if loading => {
                                    self.meta.mark_error(&schema, kind, &e, Self::now_secs());
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Resp::TableEdit {
                    gen,
                    schema,
                    table,
                    r,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.actions.push(ExplorerAction::TableEditData {
                        schema,
                        table,
                        r,
                        server: None,
                    });
                    changed = true;
                }
                Resp::DetailMeta {
                    gen,
                    schema,
                    table,
                    r,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    let snap = self.meta.snapshot();
                    let Some(id) = snap.lookup(&self.meta.names, Some(&schema), &table) else {
                        continue;
                    };
                    match r {
                        Ok(d) => {
                            let nd = nsql_run::meta::NewDetail {
                                keys: d
                                    .keys
                                    .into_iter()
                                    .map(|k| (k.name, k.kind, k.cols, k.ref_table, k.ref_cols))
                                    .collect(),
                                indexes: d
                                    .indexes
                                    .into_iter()
                                    .map(|i| (i.name, i.unique, i.cols))
                                    .collect(),
                                comment: d.comment,
                                col_comments: d.col_comments,
                            };
                            self.meta.set_detail(id, &nd, Self::now_secs());
                        }
                        Err(_) => self.meta.reset_detail(id),
                    }
                }
                Resp::Args { gen, id, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    match r {
                        Ok(list) => self.meta.set_args(id, &list),
                        Err(_) => self.meta.reset_args(id),
                    }
                }
                // 위에서 풀었다(겹쳐 싣지 않는다).
                Resp::InDb { .. } => {}
                Resp::DictMeta { gen, part, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    // ★ T-257: SYS 패키지 이름은 같은 가짜 스키마의 **Package 버킷**으로(완성은 View 버킷만 읽는다 ·
                    //   Ctrl 링크 판정이 Package 버킷을 본다) — 패키지가 0개여도 버킷은 만든다(읽었음 표시).
                    // ★ T-595: 조각마다 제 버킷만 싣는다 · 패키지 조각의 실패(세션 오류)는 버킷을 만들지 않는다(정적 표로 판정).
                    match (part, r) {
                        (nsql_catalog::DictPart::Views, Ok(list)) => self.meta_load_objects(
                            nsql_catalog::DICT_SCHEMA,
                            ObjectKind::View,
                            &list,
                        ),
                        (nsql_catalog::DictPart::Views, Err(e)) => self.meta.mark_error(
                            nsql_catalog::DICT_SCHEMA,
                            ObjectKind::View,
                            &e,
                            Self::now_secs(),
                        ),
                        (nsql_catalog::DictPart::Packages, Ok(list)) => self.meta_load_objects(
                            nsql_catalog::DICT_SCHEMA,
                            ObjectKind::Package,
                            &list,
                        ),
                        (nsql_catalog::DictPart::Packages, Err(_)) => {}
                    }
                }
                Resp::Health {
                    gen,
                    alive,
                    ep,
                    reason,
                } => {
                    if gen != self.gen {
                        continue;
                    }
                    if !alive {
                        // 끊김 = 기다리던 소스는 오지 않는다(진행 표시 걷기 · 다시 고르면 재요청).
                        self.source_abandon();
                    }
                    self.actions
                        .push(ExplorerAction::Health { alive, ep, reason });
                    changed = true;
                }
                Resp::Watermark { gen, r } => {
                    self.wm_inflight = false;
                    if gen != self.gen {
                        continue;
                    }
                    for (schema, v) in r {
                        let Ok(v) = v else { continue };
                        let old = self.watermarks.insert(schema.clone(), v.clone());
                        // 처음 읽은 값은 기준일 뿐 — **앞선 값과 다를 때만** 그 스키마의 읽어 둔 폴더를 조용히 다시 읽는다.
                        if old.is_some_and(|o| o != v) {
                            if let Some(i) = self.schema_node(Some(&schema)) {
                                self.soft_refresh_subtree(i);
                            }
                        }
                    }
                }
                Resp::Live { gen, r } => {
                    self.live_inflight = false;
                    if gen != self.gen {
                        continue;
                    }
                    self.live_results.push(r);
                }
                Resp::RunWatch { gen, r } => {
                    self.run_watch_inflight
                        .retain(|&(g, s)| g == self.gen && (g, s) != (gen, r.0));
                    if gen == self.gen {
                        self.run_watch_results.push(r);
                    }
                }
                Resp::Blockers { gen, r } => {
                    self.blockers_inflight = false;
                    if gen != self.gen {
                        continue;
                    }
                    self.blockers_results.push(r);
                }
                Resp::GenSql { gen, spec, r } => {
                    if gen != self.gen {
                        continue;
                    }
                    self.actions.push(ExplorerAction::Preview {
                        spec,
                        r,
                        server: None,
                    });
                }
                Resp::Source {
                    gen,
                    title,
                    r,
                    origin,
                    db,
                    token,
                } => {
                    // 소요 시간 로그(10-16 사용자 "줄 클릭 뒤 0.5초 지연 원인" — 서버 왕복인지 보이게).
                    let took = self.source_since.map_or(0, |t0| t0.elapsed().as_millis());
                    // 진행 중인 요청의 답일 때만 진행 표시를 내린다 — 타임아웃 뒤 늦게 온 **앞 요청**의 답(표식이 다르다)이
                    //   지금 진행 중인 요청의 상태까지 지우지 않게(검토 11-23 · 표식 없는 요청끼리는 종전대로).
                    if token == self.source_token {
                        self.source_pending = false;
                        self.source_since = None;
                        self.source_token = 0;
                    }
                    if gen != self.gen {
                        // 세대가 바뀐 뒤 온 답 = 버린다 — 표식이 달린 요청이었으면 호스트에 "오지 않는다"를 알린다(T-513).
                        if token != 0 {
                            self.actions.push(ExplorerAction::SourceError(token));
                        }
                        continue;
                    }
                    self.actions.push(ExplorerAction::Log(format!(
                        "[source] {} · {} ms",
                        origin.name, took
                    )));
                    match r {
                        // 소스 탭도 그 객체의 DB로(사용자 10-08 · 행 조회 탭 T-312와 같은 길 = 호스트 `tab_unit` + `apply_tab_unit`).
                        Ok(text) => self.actions.push(ExplorerAction::OpenSql {
                            title,
                            text,
                            origin: Some(origin),
                            db,
                            server: None,
                            took_ms: took,
                            token,
                        }),
                        // 실패 = 상태줄 한 줄로 끝내지 않는다(docs/107 §5 · 사건 = "아무 메시지 없음").
                        Err(e) => {
                            self.actions.push(ExplorerAction::SourceError(token));
                            self.actions.push(ExplorerAction::Fail {
                                title: t(Msg::ExpSourceFailedTitle).to_string(),
                                body: e,
                            });
                        }
                    }
                }
            }
        }
        // ★ 사용자 11-19: ① 도는 중에 또 요청된 조용한 갱신을 한 번 더 ② 방금 만든 객체의 용량을 이름 하나로.
        if !self.soft_redo.is_empty() {
            let again: Vec<usize> = self
                .soft_redo
                .iter()
                .copied()
                .filter(|i| !self.soft.contains(i))
                .collect();
            for i in again {
                self.soft_redo.remove(&i);
                if i < self.nodes.len() {
                    self.soft_refresh(i);
                }
            }
        }
        if !self.size_want.is_empty() {
            let wants = std::mem::take(&mut self.size_want);
            for (folder, name) in wants {
                // 목록 갱신이 아직 도는 중(또는 한 번 더 예약됨)이면 기다린다.
                if self.soft.contains(&folder) || self.soft_redo.contains(&folder) {
                    self.size_want.push((folder, name));
                    continue;
                }
                let Some(f) = self.nodes.get(folder) else {
                    continue;
                };
                let want = name.trim_matches(|c| c == '"' || c == '`' || c == '[' || c == ']');
                let found = f.children.iter().find_map(|&c| match &self.nodes[c].kind {
                    Kind::Object(o) if o.name.eq_ignore_ascii_case(want) => {
                        Some((self.obj_schema(c).to_string(), o.kind, o.name.to_string()))
                    }
                    _ => None,
                });
                if let Some((schema, kind, name)) = found {
                    let _ = self.tx.send(Req::SizeOne {
                        gen: self.gen,
                        schema,
                        kind,
                        name,
                    });
                }
            }
        }
        if changed && self.reveal.is_some() {
            self.step_reveal();
        }
        // 진행 중이던 소스 요청이 끝났으면(응답·끊김·시간 초과 어느 길이든) 대기하던 최신 요청 하나를 발행.
        if !self.source_pending {
            if let Some((o, k, title)) = self.source_queued.take() {
                self.open_source_kind(&o, k, title, 0);
                changed = true;
            }
        }
        changed
    }

    // ── ★ 탐색기에서 객체 찾기(10-01 ㉗) ───────────────────────────────────────────────────────────────
    /// 찾기 시작 — 바로 닿는 데까지 한 번 나아가고, 폴더 읽기가 필요하면 응답이 올 때 `drain`이 이어 간다.
    pub(crate) fn reveal(&mut self, t: RevealTarget) {
        self.reveal = Some(t);
        self.step_reveal();
    }

    /// 선택 노드 번호(세트가 "탐색기에서 보기" 스크롤에 쓴다).
    pub(crate) fn selected_node(&self) -> Option<usize> {
        self.selected
    }

    pub(crate) fn take_reveal_done(&mut self) -> bool {
        std::mem::take(&mut self.reveal_done)
    }

    /// 선택 노드까지의 라벨 경로(`루트 / … / 객체` · 자체 시험 `explorer.selpath:<파일>`).
    pub(crate) fn selected_path(&self) -> String {
        let Some(mut i) = self.selected else {
            return String::new();
        };
        let mut parts = vec![self.label(i).0];
        while let Some(p) = self.parent_of(i) {
            parts.push(self.label(p).0);
            i = p;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// 노드가 펼쳐져 자식을 쓸 수 있는가 — 안 펼쳐졌으면 펼친다(로컬 = 즉시 · 서버 = 읽기 요청) · 읽는 중 = false(다음 응답에서).
    fn reveal_ready(&mut self, i: usize) -> Option<bool> {
        if matches!(self.nodes[i].state, LoadState::Error) {
            return None;
        }
        if !self.nodes[i].expanded {
            self.toggle(i);
        } else if self.nodes[i].children.is_empty()
            && self.nodes[i].state == LoadState::Idle
            && self.nodes[i].expandable
        {
            // 펼쳐졌다고 표시돼 있는데 자식이 없다(복원·갱신 뒤) = 다시 읽는다(㉗-f).
            self.load(i);
        }
        self.reveal_log(format!(
            "ready node={i} {} expanded={} state={:?} children={}",
            self.label(i).0,
            self.nodes[i].expanded,
            self.nodes[i].state,
            self.nodes[i].children.len()
        ));
        if self.nodes[i].state == LoadState::Loading {
            return Some(false);
        }
        // 부분 폴더(검색 인덱스가 올린 것만) = 전체를 채운 뒤 찾는다.
        if self.nodes[i].state == LoadState::Partial {
            self.request_complete(i);
            return Some(false);
        }
        Some(true)
    }

    /// 앵커 아래에서 종류 폴더 — 묶음(Group)은 로컬이라 펼쳐 가며 본다(폴더 안으로는 안 들어간다).
    fn reveal_find_folder(&mut self, anchor: usize, kind: ObjectKind) -> Option<usize> {
        let mut stack = vec![anchor];
        while let Some(n) = stack.pop() {
            for &c in &self.nodes[n].children.clone() {
                match &self.full(c) {
                    NodeKind::Folder { kind: k, .. } if *k == kind => return Some(c),
                    NodeKind::Group { .. } => {
                        if self.nodes[c].children.is_empty() {
                            self.toggle(c);
                        }
                        stack.push(c);
                    }
                    _ => {}
                }
            }
        }
        None
    }

    /// 찾기 단계 로그(로그 창 · F10 · 찾기가 진행 중일 때만 · ㉗-f).
    fn reveal_log(&mut self, line: String) {
        self.actions
            .push(ExplorerAction::Log(format!("[reveal] {line}")));
    }

    /// 못 찾음 = 상태줄에 이름 + **단계**(어디서 멈췄는지 · 10-01 ㉗-d 사용자 보고를 바로 좁히려고).
    fn reveal_fail(&mut self, t: &RevealTarget, stage: &str) {
        self.reveal_log(format!("fail stage={stage} target={t:?}"));
        self.reveal = None;
        let name = match &t.member {
            Some(m) => format!("{}.{m}", t.name),
            None => t.name.clone(),
        };
        self.actions.push(ExplorerAction::Status(tf(
            Msg::StRevealObjFailed,
            &[&format!("{name} ({stage})")],
        )));
    }

    fn reveal_select(&mut self, i: usize) {
        self.reveal_log(format!("select node={i} {}", self.label(i).0));
        // 조상 전부 펼침(자식이 있는 노드만 = 이미 읽힌 것).
        let mut p = self.parent_of(i);
        while let Some(a) = p {
            self.nodes[a].expanded = true;
            p = self.parent_of(a);
        }
        self.selected = Some(i);
        self.ensure_visible(i);
        self.reveal = None;
        self.reveal_done = true;
    }

    /// 한 단계: 앵커(스키마 · SSMS = DB 노드) → 종류 폴더 → 객체 → (멤버 = 컬럼/패키지 멤버 하위 폴더 → 잎). 못 찾음 = 상태줄.
    fn step_reveal(&mut self) {
        let Some(t) = self.reveal.clone() else { return };
        self.reveal_log(format!(
            "step target={}.{}{} ssms={} nodes={} root={:?}",
            t.schema,
            t.name,
            t.member
                .as_deref()
                .map(|m| format!(".{m}"))
                .unwrap_or_default(),
            self.ssms_mode(),
            self.nodes.len(),
            self.nodes.first().map(|n| &n.state)
        ));
        let anchor = if self.ssms_mode() {
            let db = t.db.clone().or_else(|| self.current_db.clone());
            db.and_then(|d| {
                (0..self.nodes.len()).find(|&i| {
                    matches!(&self.nodes[i].kind, Kind::Database(n) if n.eq_ignore_ascii_case(&d))
                })
            })
        } else {
            (0..self.nodes.len()).find(|&i| {
                matches!(&self.nodes[i].kind, Kind::Schema(s) if s.eq_ignore_ascii_case(&t.schema))
            })
        };
        // ★ 앵커가 없고 루트가 아직 읽히지 않았으면(재시작 뒤 접힌 연결 칸 · 사용자 10-01 ㉗-c EDU01) 루트부터 읽고 다음 응답에서 잇는다.
        let a = match anchor {
            Some(a) => a,
            None if !self.nodes.is_empty()
                && matches!(self.nodes[0].state, LoadState::Idle | LoadState::Loading) =>
            {
                if self.reveal_ready(0) == Some(false) {
                    return;
                }
                self.reveal_fail(&t, "루트 읽기 실패");
                return;
            }
            None => {
                self.reveal_fail(&t, "스키마/DB 노드 없음");
                return;
            }
        };
        match self.reveal_ready(a) {
            Some(true) => {}
            Some(false) => return,
            None => {
                self.reveal_fail(&t, "스키마 노드 읽기 오류");
                return;
            }
        }
        let Some(f) = self.reveal_find_folder(a, t.kind) else {
            self.reveal_fail(&t, "종류 폴더 없음");
            return;
        };
        match self.reveal_ready(f) {
            Some(true) => {}
            Some(false) => return,
            None => {
                self.reveal_fail(&t, "폴더 읽기 오류");
                return;
            }
        }
        self.reveal_log(format!(
            "folder node={f} state={:?} children={}",
            self.nodes[f].state,
            self.nodes[f].children.len()
        ));
        let obj = self.nodes[f].children.iter().copied().find(|&c| {
            matches!(&self.nodes[c].kind, Kind::Object(o)
                if o.name.eq_ignore_ascii_case(&t.name)
                    && (t.schema.is_empty() || self.obj_schema(c).eq_ignore_ascii_case(&t.schema)))
        });
        let Some(o) = obj else {
            self.reveal_fail(&t, "폴더 목록에 없음");
            return;
        };
        let Some(member) = t.member.clone() else {
            self.reveal_select(o);
            return;
        };
        // 멤버 = 객체의 하위 폴더(로컬) 가운데 컬럼/프로시저/함수 폴더를 읽어 잎을 찾는다.
        if !self.nodes[o].expandable {
            self.reveal_fail(&t, "하위 폴더 없음");
            return;
        }
        if self.nodes[o].children.is_empty() {
            self.toggle(o);
        }
        let subs: Vec<usize> = self.nodes[o]
            .children
            .iter()
            .copied()
            .filter(|&c| {
                matches!(&self.full(c), NodeKind::Sub { sub, .. }
                if matches!(
                    sub,
                    SubKind::Columns
                        | SubKind::Procedures
                        | SubKind::Functions
                        // 제약 링크·탭 메뉴의 멤버(T-315) = 제약/키/외래 키/인덱스 폴더.
                        | SubKind::Constraints
                        | SubKind::UniqueKeys
                        | SubKind::CheckConstraints
                        | SubKind::ForeignKeys
                        | SubKind::Indexes
                ))
            })
            .collect();
        if subs.is_empty() {
            self.reveal_fail(&t, "멤버 폴더 없음");
            return;
        }
        let mut waiting = false;
        for s in subs {
            match self.reveal_ready(s) {
                Some(true) => {}
                Some(false) => {
                    waiting = true;
                    continue;
                }
                None => continue,
            }
            let hit = self.nodes[s]
                .children
                .iter()
                .copied()
                .find(|&c| match &self.full(c) {
                    NodeKind::Item(it) => it.name.eq_ignore_ascii_case(&member),
                    NodeKind::Column(col) => col.name.eq_ignore_ascii_case(&member),
                    _ => false,
                });
            if let Some(h) = hit {
                self.reveal_select(h);
                return;
            }
        }
        if !waiting {
            self.reveal_fail(&t, "멤버 없음");
        }
    }

    /// ★ 이 칸의 현재 스키마(SSMS = 현재 DB) 노드를 선택하고 세트가 그 행으로 스크롤하게(`reveal_done` · 10-01 ㉗-j · 탭의 연결이 바뀌면 탐색기도 따라감).
    pub(crate) fn focus_current(&mut self) -> bool {
        let target = if self.ssms_mode() {
            self.current_db_node()
        } else {
            let cur = self
                .server_schema
                .clone()
                .or_else(|| self.users.first().cloned());
            cur.and_then(|c| {
                (0..self.nodes.len()).find(
                    |&i| matches!(&self.nodes[i].kind, Kind::Schema(s) if s.eq_ignore_ascii_case(&c)),
                )
            })
        };
        let Some(i) = target else { return false };
        self.selected = Some(i);
        self.reveal_done = true;
        true
    }

    /// 접속 사용자의 스키마(= 접속 설명의 사용자)를 선택해 눈에 띄게.
    fn select_current_schema(&mut self) {
        if self.ssms_mode() {
            return;
        }
        let user = self
            .conn_desc
            .split("://")
            .nth(1)
            .unwrap_or("")
            .split(['/', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if user.is_empty() {
            return;
        }
        let kids = self.nodes[0].children.clone();
        for i in kids {
            if let NodeKind::Schema(s) = &self.full(i) {
                if s.eq_ignore_ascii_case(&user) {
                    self.selected = Some(i);
                    self.toggle(i);
                    break;
                }
            }
        }
    }

    /// ★ 객체 폴더의 자식 = 자연 정렬(전역 `ui.sort_natural` · nexa-ctl `natural::cmp_names` · 사용자 10-09): 서버가 `ORDER BY name`
    ///   (바이트 순 · `T1 T10 T2 t3`)으로 준 순서를 그대로 쓰던 것을 **객체·데이터베이스 노드만** 다시 정렬한다(종류 폴더·묶음 순서는 고정
    ///   · 협업 V1 bin121 b = 탐색기만 적용 안 됨). 자연 정렬이 꺼져 있으면 대소문자 무시 글자 순(`cmp_ci`).
    fn sort_kids_natural(&self, ids: &mut [usize]) {
        let name_of = |i: usize| -> Option<&str> {
            match &self.nodes[i].kind {
                Kind::Object(o) => Some(&*o.name),
                Kind::Database(d) => Some(&**d),
                _ => None,
            }
        };
        if ids.is_empty() || !ids.iter().all(|&i| name_of(i).is_some()) {
            return;
        }
        ids.sort_by(|&a, &b| {
            nexa_ctl::natural::cmp_names(name_of(a).unwrap_or(""), name_of(b).unwrap_or(""))
        });
    }

    fn set_children(&mut self, node: usize, kids: Vec<Node>) {
        // 떼어 낸 자리로 온 늦은 응답 = 버린다(자식을 달지 않는다 · T-184 S3).
        if matches!(self.nodes[node].kind, Kind::Tomb) {
            return;
        }
        // 옛 자식은 버린다(인덱스는 재사용하지 않는다 — 단순함 우선 · 노드 수는 수천 규모).
        let old: Vec<usize> = std::mem::take(&mut self.nodes[node].children);
        for o in old {
            self.detach(o);
        }
        let mut ids = Vec::with_capacity(kids.len());
        let big = kids.len() >= 1024;
        self.nodes.reserve(kids.len());
        for k in kids {
            ids.push(self.attach(node, k));
        }
        // 대량 적재 뒤 남는 용량(두 배씩 늘어 20,006 에 32,768칸)을 돌려준다 — 여유가 25 % 를 넘을 때만 · 작은 목록에서는 하지 않는다.
        let len = self.nodes.len();
        if big && self.nodes.capacity() > len + len / 4 {
            self.nodes.shrink_to(len + len / 8);
        }
        self.sort_kids_natural(&mut ids);
        self.nodes[node].children = ids;
        self.nodes[node].state = LoadState::Loaded;
        self.nodes[node].expanded = true;
        self.clamp_scroll();
        if self.filter.is_some() && !self.batching {
            self.refilter();
        }
    }

    /// **디프 반영**(docs/57 §2-2): 새 목록과 옛 자식을 열쇠(이름+종류)로 맞춘다 — 남는 노드는 **그대로**(펼침·자식·선택 보존) ·
    /// 새 노드는 새 목록의 자리에 · 사라진 노드만 뗀다(선택돼 있었으면 부모로). 새 노드는 잠깐 강조(선택은 옮기지 않는다).
    fn diff_children(&mut self, node: usize, kids: Vec<Node>) {
        if matches!(self.nodes[node].kind, Kind::Tomb) {
            return;
        }
        let old: Vec<usize> = std::mem::take(&mut self.nodes[node].children);
        let mut by_key: HashMap<String, usize> = old
            .iter()
            .map(|&i| (slot_key(&self.nodes[i].kind), i))
            .collect();
        let until = self.now_hint + self.highlight_ms;
        let mut ids = Vec::with_capacity(kids.len());
        for k in kids {
            match by_key.remove(&node_key(&k.kind)) {
                Some(i) => {
                    // 같은 객체 — 표시 정보(상태·형식)만 새 값으로 · 구조는 보존.
                    self.repack(node, i, k.kind);
                    if let Some(c) = self.lower_labels.get_mut(i) {
                        *c = None;
                    }
                    ids.push(i);
                }
                None => {
                    let i = self.attach(node, k);
                    if self.highlight_ms > 0 && !old.is_empty() {
                        self.fresh.push((i, until));
                    }
                    ids.push(i);
                }
            }
        }
        // 남은 것 = 사라진 객체.
        for (_, gone) in by_key {
            let had_sel = self
                .selected
                .is_some_and(|s| s == gone || self.is_under(s, gone));
            self.detach(gone);
            self.missing_at.remove(&gone);
            if had_sel {
                self.selected = Some(node);
            }
        }
        self.sort_kids_natural(&mut ids);
        self.nodes[node].children = ids;
        self.nodes[node].state = LoadState::Loaded;
        self.clamp_scroll();
        if self.filter.is_some() && !self.batching {
            self.refilter();
        }
    }

    /// `i`가 `anc`의 자손인가(깊이가 얕아 재귀로 충분).
    fn is_under(&self, i: usize, anc: usize) -> bool {
        self.nodes[anc]
            .children
            .iter()
            .any(|&c| c == i || self.is_under(i, c))
    }

    /// 조용한 갱신 — 이미 읽어 둔 노드만(안 읽은 폴더는 펼칠 때 새로 읽으므로 할 일이 없다) · 상태·펼침은 건드리지 않는다.
    fn soft_refresh(&mut self, i: usize) -> bool {
        if self.offline || self.nodes[i].state != LoadState::Loaded {
            return false;
        }
        // 이미 도는 중 = 그 요청은 이 변경보다 **먼저** 떠났을 수 있다 → 답이 오면 한 번 더(버리지 않는다 · `poll` 끝).
        if self.soft.contains(&i) {
            if i != 0 {
                self.soft_redo.insert(i);
            }
            return false;
        }
        let gen = self.gen;
        let req = match self.full(i) {
            NodeKind::Root => Req::Schemas {
                gen,
                node: i,
                opts: self.schema_opts,
            },
            NodeKind::Folder { schema, kind } => Req::Objects {
                gen,
                node: i,
                schema,
                kind,
                db: self.db_of(i),
            },
            NodeKind::Sub { owner, sub } if sub == SubKind::Columns && owner.kind.is_relation() => {
                Req::Columns {
                    gen,
                    node: i,
                    schema: owner.schema.clone(),
                    table: owner.name.clone(),
                    db: (!owner.db.is_empty()).then(|| owner.db.clone()),
                }
            }
            NodeKind::Sub { owner, sub } => Req::SubItems {
                gen,
                node: i,
                owner: *owner,
                sub,
            },
            _ => return false,
        };
        self.last_used = Instant::now();
        self.suspended = false;
        self.soft.insert(i);
        self.node_reqs += 1;
        let _ = self.tx.send(req);
        true
    }

    /// `root` 아래(자신 포함)의 읽어 둔 노드를 전부 조용히 다시 읽는다 — 돌려주는 값 = 보낸 요청 수.
    fn soft_refresh_subtree(&mut self, root: usize) -> usize {
        let mut n = 0;
        let mut stack = vec![root];
        while let Some(i) = stack.pop() {
            stack.extend(self.nodes[i].children.iter().copied());
            n += usize::from(self.soft_refresh(i));
        }
        n
    }

    // ── 압축 노드 ↔ 온전한 꼴(T-184 S2) ─────────────────────────────────────────────────────────────

    /// 부모(없으면 `None` — 뿌리 · 떼어 낸 자리).
    fn parent_of(&self, i: usize) -> Option<usize> {
        let p = self.nodes.get(i)?.parent;
        (p != NO_PARENT).then_some(p as usize)
    }

    /// 조상에서 얻는 `(DB, 스키마)` — `from` 부터 위로: 스키마 = 가장 가까운 스키마 노드 · 스키마가 적힌 종류 폴더 /
    /// DB = 가장 가까운 데이터베이스 노드 · DB 가 적힌 묶음. 없으면 빈 문자열. 객체는 이 값과 **다를 때만** 자기 값을 든다.
    fn inherit(&self, from: Option<usize>) -> (&str, &str) {
        let (mut db, mut sc): (Option<&str>, Option<&str>) = (None, None);
        let mut cur = from;
        while let Some(i) = cur {
            let n = &self.nodes[i];
            match &n.kind {
                Kind::Schema(s) => {
                    sc.get_or_insert(s);
                }
                Kind::Folder { schema, .. } if !schema.is_empty() => {
                    sc.get_or_insert(schema);
                }
                Kind::Database(d) => {
                    db.get_or_insert(d);
                }
                Kind::Group { db: Some(d), .. } => {
                    db.get_or_insert(d);
                }
                _ => {}
            }
            if db.is_some() && sc.is_some() {
                break;
            }
            cur = (n.parent != NO_PARENT).then_some(n.parent as usize);
        }
        (db.unwrap_or(""), sc.unwrap_or(""))
    }

    /// 온전한 꼴 → 저장 꼴(부모 `parent` 아래에 붙일 때). `Sub` 의 주인 · `Tomb` 는 여기서 버린다(주인 = [`Self::attach`] 가 대조).
    fn pack(&self, parent: Option<usize>, k: NodeKind) -> Kind {
        match k {
            NodeKind::Root => Kind::Root,
            NodeKind::Schema(s) => Kind::Schema(s.into_boxed_str()),
            NodeKind::Folder { schema, kind } => Kind::Folder {
                schema: schema.into_boxed_str(),
                kind,
            },
            NodeKind::Object(o) => {
                let (db, sc) = self.inherit(parent);
                let st = match o.status.as_str() {
                    "" => ObjSt::Blank,
                    "VALID" => ObjSt::Valid,
                    "INVALID" => ObjSt::Invalid,
                    _ => ObjSt::Other,
                };
                let extra_is_name = !o.extra.is_empty() && o.extra == o.name;
                let more = ObjMore::build([
                    (st == ObjSt::Other).then_some(o.status.as_str()),
                    (!o.modified.is_empty()).then_some(o.modified.as_str()),
                    (!o.extra.is_empty() && !extra_is_name).then_some(o.extra.as_str()),
                    (o.db != db).then_some(o.db.as_str()),
                    (o.schema != sc).then_some(o.schema.as_str()),
                ]);
                Kind::Object(TreeObj {
                    name: o.name.into_boxed_str(),
                    kind: o.kind,
                    st,
                    extra_is_name,
                    more,
                })
            }
            NodeKind::Column(c) => Kind::Column(Box::new(c)),
            NodeKind::Sub { sub, .. } => Kind::Sub(sub),
            NodeKind::Item(it) => Kind::Item(Box::new(it)),
            NodeKind::Database(d) => Kind::Database(d.into_boxed_str()),
            NodeKind::Group { db, group } => Kind::Group {
                db: db.map(String::into_boxed_str),
                group,
            },
            NodeKind::Tomb => Kind::Tomb,
        }
    }

    /// 객체 노드의 소속 DB(자기 값 또는 조상) — 객체가 아니면 빈 문자열.
    fn obj_db(&self, i: usize) -> &str {
        match &self.nodes[i].kind {
            Kind::Object(t) => match t.part(M_DB) {
                Some(d) => d,
                None => self.inherit(self.parent_of(i)).0,
            },
            _ => "",
        }
    }

    /// 객체 노드의 스키마(자기 값 또는 조상) — 객체가 아니면 빈 문자열.
    fn obj_schema(&self, i: usize) -> &str {
        match &self.nodes[i].kind {
            Kind::Object(t) => match t.part(M_SCHEMA) {
                Some(s) => s,
                None => self.inherit(self.parent_of(i)).1,
            },
            _ => "",
        }
    }

    /// ★ 객체 노드 → 온전한 `ObjectInfo`(조립) — DROP · 소스 열기 · 복사 · 끌기 · 상세가 쓰는 이름은 전부 여기를 지난다.
    /// 만들 때 받은 `ObjectInfo` 와 필드 단위로 같다([`Self::attach`] 가 디버그에서 대조).
    fn object_info(&self, i: usize) -> Option<ObjectInfo> {
        let Kind::Object(t) = &self.nodes.get(i)?.kind else {
            return None;
        };
        Some(ObjectInfo {
            db: self.obj_db(i).to_string(),
            schema: self.obj_schema(i).to_string(),
            name: t.name.to_string(),
            kind: t.kind,
            status: t.status().to_string(),
            modified: t.modified().to_string(),
            extra: t.extra().to_string(),
        })
    }

    /// ★ 하위 폴더(`Sub`)의 주인 — 부모가 객체면 그 객체 · 패키지 멤버 잎이면 `패키지.멤버`(조립). 못 찾으면 `None`(요청을 보내지 않는다).
    fn sub_owner(&self, i: usize) -> Option<ObjectInfo> {
        if !matches!(self.nodes.get(i)?.kind, Kind::Sub(_)) {
            return None;
        }
        if let Some(o) = self.owner_over.get(&i) {
            return Some((**o).clone());
        }
        let p = self.parent_of(i)?;
        match &self.nodes[p].kind {
            Kind::Object(_) => self.object_info(p),
            Kind::Item(it) => {
                let gp = self.parent_of(p)?;
                let Kind::Sub(gsub) = self.nodes[gp].kind else {
                    return None;
                };
                let go = self.sub_owner(gp)?;
                nsql_catalog::member_object(&go, gsub, it)
            }
            _ => None,
        }
    }

    /// 저장 꼴 → 온전한 꼴(복제 · 조립) — 읽는 쪽 대부분이 쓴다. 주인을 못 찾는 하위 폴더 · 떼어 낸 자리 = `Tomb`(아무 갈래에도 안 걸린다).
    fn full(&self, i: usize) -> NodeKind {
        match &self.nodes[i].kind {
            Kind::Root => NodeKind::Root,
            Kind::Schema(s) => NodeKind::Schema(s.to_string()),
            Kind::Folder { schema, kind } => NodeKind::Folder {
                schema: schema.to_string(),
                kind: *kind,
            },
            Kind::Object(_) => self.object_info(i).map_or(NodeKind::Tomb, NodeKind::Object),
            Kind::Column(c) => NodeKind::Column((**c).clone()),
            Kind::Sub(sub) => match self.sub_owner(i) {
                Some(o) => NodeKind::Sub {
                    owner: Box::new(o),
                    sub: *sub,
                },
                None => NodeKind::Tomb,
            },
            Kind::Item(it) => NodeKind::Item((**it).clone()),
            Kind::Database(d) => NodeKind::Database(d.to_string()),
            Kind::Group { db, group } => NodeKind::Group {
                db: db.as_ref().map(|d| d.to_string()),
                group: *group,
            },
            Kind::Tomb => NodeKind::Tomb,
        }
    }

    /// 만든 노드를 부모 아래 자리에 넣는다(자식 목록에 잇는 것은 부르는 쪽) — 저장 꼴로 바꾸고 부모 링크를 단다.
    fn attach(&mut self, parent: usize, n: Node) -> usize {
        assert!(
            self.nodes.len() < NO_PARENT as usize,
            "explorer tree too large"
        );
        let owner = match &n.kind {
            NodeKind::Sub { owner, .. } => Some(owner.clone()),
            _ => None,
        };
        #[cfg(debug_assertions)]
        let orig = match &n.kind {
            NodeKind::Object(o) => Some(o.clone()),
            _ => None,
        };
        let kind = self.pack(Some(parent), n.kind);
        self.nodes.push(Slot {
            kind,
            children: n.children,
            state: n.state,
            parent: parent as u32,
            depth: u16::try_from(n.depth).unwrap_or(u16::MAX),
            expanded: n.expanded,
            expandable: n.expandable,
        });
        let id = self.nodes.len() - 1;
        if let Some(o) = owner {
            if self.sub_owner(id).as_ref() != Some(&*o) {
                self.owner_over.insert(id, o);
            }
        }
        #[cfg(debug_assertions)]
        if let Some(o) = orig {
            debug_assert_eq!(self.object_info(id).as_ref(), Some(&o));
        }
        id
    }

    /// 깊이(만드는 쪽 단위 = usize).
    fn depth_of(&self, i: usize) -> usize {
        usize::from(self.nodes[i].depth)
    }

    /// 있는 노드 `i`(부모 `parent`)의 종류를 새 값으로(디프 — 구조는 그대로).
    fn repack(&mut self, parent: usize, i: usize, k: NodeKind) {
        let owner = match &k {
            NodeKind::Sub { owner, .. } => Some(owner.clone()),
            _ => None,
        };
        self.nodes[i].kind = self.pack(Some(parent), k);
        self.owner_over.remove(&i);
        if let Some(o) = owner {
            if self.sub_owner(i).as_ref() != Some(&*o) {
                self.owner_over.insert(i, o);
            }
        }
    }

    /// 오류 상태로(글은 옆 지도).
    fn set_err(&mut self, i: usize, e: String) {
        // 떼어 낸 자리로 온 늦은 오류 = 버린다.
        if matches!(self.nodes[i].kind, Kind::Tomb) {
            return;
        }
        self.nodes[i].state = LoadState::Error;
        self.err_text.insert(i, e);
    }

    /// 오류 글(오류 상태일 때만).
    fn err_of(&self, i: usize) -> Option<&str> {
        (self.nodes[i].state == LoadState::Error)
            .then(|| self.err_text.get(&i).map_or("", String::as_str))
    }

    /// ★ SSMS 골격인가(101 · D-246): SQL Server + 설정 `explorer.mssql_tree = ssms`.
    fn ssms_mode(&self) -> bool {
        self.ssms && self.dialect == Some(Dialect::Mssql)
    }

    /// ★ 복합 열쇠 `DB.스키마`(10-01 ⑭ · SQL Server): 앞부분이 메타의 데이터베이스 이름이면 `(DB, 스키마)`.
    fn split_db_key(&self, key: &str) -> Option<(String, String)> {
        if self.dialect != Some(Dialect::Mssql) {
            return None;
        }
        let (db, sc) = key.split_once('.')?;
        if sc.is_empty() || !self.databases().iter().any(|d| d.eq_ignore_ascii_case(db)) {
            return None;
        }
        Some((db.to_string(), sc.to_string()))
    }

    /// 메타가 아는 **다른** 데이터베이스 이름인가(현재 DB는 제외 · SQL Server).
    fn is_other_db(&self, name: &str) -> bool {
        self.dialect == Some(Dialect::Mssql)
            && !self
                .current_db
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(name))
            && self
                .databases()
                .iter()
                .any(|d| d.eq_ignore_ascii_case(name))
    }

    /// ★ 노드가 속한 데이터베이스(101 · Database 조상 · 서버 수준/다른 방언 = None = 연결의 현재 DB).
    /// ★ 새 탭에 심을 **작업 단위**(사용자 10-08 "소유 데이터베이스/스키마로"): SQL Server/MySQL = 객체의 DB(`db_of`) · Oracle = 객체의
    ///   스키마(툴바 작업 단위 = `ALTER SESSION SET CURRENT_SCHEMA` ⑮) · PG = 고정(None).
    fn unit_of(&self, i: usize, schema: &str) -> Option<String> {
        self.db_of(i).or_else(|| {
            (self.dialect == Some(Dialect::Oracle) && !schema.is_empty())
                .then(|| schema.to_string())
        })
    }

    /// 객체 정보로 같은 판정(트리 노드 없이 · 소스 열기).
    fn unit_for(&self, o: &ObjectInfo) -> Option<String> {
        if !o.db.is_empty() {
            Some(o.db.clone())
        } else if self.dialect == Some(Dialect::Oracle) && !o.schema.is_empty() {
            Some(o.schema.clone())
        } else {
            None
        }
    }

    fn db_of(&self, i: usize) -> Option<String> {
        let mut cur = Some(i);
        while let Some(n) = cur {
            match &self.full(n) {
                NodeKind::Database(d) => return Some(d.clone()),
                NodeKind::Group { db: Some(d), .. } => return Some(d.clone()),
                NodeKind::Object(o) if !o.db.is_empty() => return Some(o.db.clone()),
                NodeKind::Root => return None,
                _ => {}
            }
            cur = self.parent_of(n);
        }
        None
    }

    /// Databases 묶음 안의 현재 DB 노드.
    fn current_db_node(&self) -> Option<usize> {
        let cur = self.current_db.as_deref()?;
        let gi = self.nodes[0].children.iter().copied().find(|&c| {
            matches!(
                self.full(c),
                NodeKind::Group {
                    group: GroupKind::Databases,
                    ..
                }
            )
        })?;
        let mut stack = vec![gi];
        while let Some(g) = stack.pop() {
            for &c in &self.nodes[g].children {
                match &self.full(c) {
                    NodeKind::Database(d) if d.eq_ignore_ascii_case(cur) => return Some(c),
                    NodeKind::Group {
                        group: GroupKind::SystemDbs,
                        ..
                    } => stack.push(c),
                    _ => {}
                }
            }
        }
        None
    }

    /// 이름이 `db`인 DB 노드(Databases·System Databases 묶음 아래 어디든).
    fn db_node(&self, db: &str) -> Option<usize> {
        self.nodes
            .iter()
            .position(|n| matches!(&n.kind, Kind::Database(d) if d.eq_ignore_ascii_case(db)))
    }

    /// ★ SSMS 골격: `db`의 `kind` 폴더(검색 일치 삽입 · 101) — 묶음(프로그래밍 기능 …) 안까지 · 없으면 DB 노드의 자식을 만들어서 · T-351 = 현재 DB 아닌 DB도.
    fn ssms_folder_in(&mut self, db: &str, kind: ObjectKind) -> Option<usize> {
        let dbn = self.db_node(db)?;
        if self.nodes[dbn].children.is_empty() {
            let NodeKind::Database(d) = self.full(dbn) else {
                return None;
            };
            let depth = self.depth_of(dbn) + 1;
            let kids = ssms_db_children(&d, depth);
            self.set_children(dbn, kids);
        }
        let mut stack = vec![dbn];
        while let Some(n) = stack.pop() {
            for &c in &self.nodes[n].children.clone() {
                match &self.full(c) {
                    NodeKind::Folder { kind: k, .. } if *k == kind => return Some(c),
                    NodeKind::Group { db, group } => {
                        if self.nodes[c].children.is_empty() {
                            let depth = self.depth_of(c) + 1;
                            let kids = ssms_group_children(db.as_deref(), *group, depth);
                            self.set_children(c, kids);
                        }
                        stack.push(c);
                    }
                    _ => {}
                }
            }
        }
        None
    }

    /// ★ Databases 묶음과 현재 DB 노드를 펼치고 선택(101 §2 · 접속 직후 · `USE` 뒤).
    fn expand_current_db(&mut self) {
        let Some(gi) = self.nodes[0].children.iter().copied().find(|&c| {
            matches!(
                self.full(c),
                NodeKind::Group {
                    group: GroupKind::Databases,
                    ..
                }
            )
        }) else {
            return;
        };
        self.nodes[gi].expanded = true;
        if let Some(c) = self.current_db_node() {
            // 조상 묶음(시스템 데이터베이스 …)도 펼친다 — 현재 DB가 master면 접힌 묶음 아래 숨는다(E2E 10-01).
            let mut p = self.parent_of(c);
            while let Some(a) = p {
                if a == 0 {
                    break;
                }
                self.nodes[a].expanded = true;
                p = self.parent_of(a);
            }
            self.selected = Some(c);
            if !self.nodes[c].expanded {
                self.toggle(c);
            }
        }
    }

    /// ★ 세션의 현재 DB가 바뀌었다(`USE` · 101 §3): 표시 + 메타 세션 추종 + 메타는 현재 DB 기준으로 다시(D-250).
    pub(crate) fn set_current_db(&mut self, db: &str) {
        if db.is_empty()
            || self
                .current_db
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(db))
        {
            return;
        }
        let prev = self.current_db.replace(db.to_string());
        self.lower_labels.clear();
        // 인덱스·코멘트는 DB의 것(10-15): 현재 DB가 바뀌면 버리고 검색 중이면 새 DB로 다시 읽는다(스레드 사본은 `UseDb`가 비운다).
        self.index_invalidate();
        self.desc_comments.clear();
        self.desc_comments_done.clear();
        // 메타를 통째로 바꾸는 전환(SQL Server · 아래 갈래)이면 전환 세대를 올린다 — 스레드가 같은 값을 받아 응답에 싣는다.
        let swap = !self.offline
            && self.dialect == Some(Dialect::Mssql)
            && self
                .nodes
                .first()
                .is_some_and(|n| n.state == LoadState::Loaded);
        if swap {
            self.db_epoch += 1;
        }
        for tx in [&self.tx, &self.tx_bg] {
            let _ = tx.send(Req::UseDb {
                gen: self.gen,
                db: db.to_string(),
                epoch: self.db_epoch,
            });
        }
        if self.offline {
            self.meta_tainted |= prev.is_some();
            return;
        }
        // ★ 루트를 아직 읽는 중(접속 직후 탭 단위 맞춤 `SetUnit` → `DbChanged` · 방언도 아직 모를 수 있다 · 10-01 ㉗-i): 표시 값만 두고
        //   돌아간다 — 종전엔 비-SQL Server 분기로 빠져 `soft.insert(0)`을 남겼고, 첫 `Resp::Databases`가 조용한 갱신으로 오인돼
        //   현재 DB 펼침을 건너뛰었다(E2E ① 데이터베이스 묶음이 접힌 채).
        if self.dialect.is_none()
            || self.nodes.is_empty()
            || self.nodes[0].state != LoadState::Loaded
        {
            // 이름만 바뀌고 저장소는 그대로다 — 알던 DB 에서 옮긴 것이면 내용과 이름이 어긋날 수 있어 다음 전환 때 보관하지 않는다(T-275 D3).
            self.meta_tainted |= prev.is_some();
            return;
        }
        if self.dialect == Some(Dialect::Mssql) {
            // DB가 바뀜 = 객체 세계가 바뀜 → 메타 비우고 L1부터(D-250). ★ 데이터베이스 목록 버킷(`("", Database)`)은 서버 사실이라 보존
            //   (10-01 ⑰ · 비우면 툴바 작업 단위 메뉴가 "목록 없음"이 되어 두 번째 전환이 안 됐다).
            let dbs: Vec<ObjectInfo> = self
                .databases()
                .into_iter()
                .map(|name| ObjectInfo {
                    db: String::new(),
                    schema: String::new(),
                    name,
                    kind: ObjectKind::Database,
                    status: String::new(),
                    modified: String::new(),
                    extra: String::new(),
                })
                .collect();
            // ★ 보관 · 꺼내기(T-275 D3 · D-612 = D-250 "비우고 다시" 개정): 떠나는 DB 의 저장소는 보관함으로, 되돌아온 DB 는
            //   보관분을 꺼내 **목록을 즉시** 쓴다(낡음 표시라 아래 스키마 응답 뒤의 요청이 다시 읽는다 · 컬럼 · 상세는 비워 둔 것).
            let restored = self.db_swap_store(prev.as_deref(), db);
            self.db_trace = DbTrace {
                at: Some(Instant::now()),
                restored,
                schemas_ms: None,
                bucket_ms: None,
            };
            if !dbs.is_empty() {
                self.meta_load_objects("", ObjectKind::Database, &dbs);
            }
            self.intel_buckets.clear();
            self.index_reset();
            // ★ 옛 DB 의 것을 기다리거나 든 표식을 걷는다(T-275 D1.c · 워머 상한 `warm_sent` 는 DB 마다 새로 ·
            //   워머 큐는 옛 저장소의 id) · 상세 캐시는 현재 DB 의 객체가 DB 이름 없이 들어 있다(D1.d).
            self.warm_q.clear();
            self.warm_inflight = None;
            self.warm_sent = 0;
            self.comment_q.clear();
            self.comment_inflight = None;
            self.pending_cols.clear();
            self.missing_cols.clear();
            self.watermarks.clear();
            // 옛 DB 의 폴링 응답은 전환 세대로 버려진다 — 기다리는 표식을 내려 새 DB 의 폴링이 막히지 않게(D3).
            self.wm_inflight = false;
            self.detail_cache.clear();
            // 디스크 캐시 = 현재 DB 의 파일로(D1.e).
            self.cache_key = disk_key(&self.cache_id, &self.cache_db, Some(db));
            self.cache_path = (self.index_cfg.disk_cache && !self.cache_id.is_empty())
                .then(|| crate::metacache::path_for(&self.cache_key))
                .flatten();
            self.cache_saved = false;
            self.node_reqs += 1;
            let _ = self.tx.send(Req::Schemas {
                gen: self.gen,
                node: 0,
                opts: self.schema_opts,
            });
            if self.ssms_mode() {
                self.expand_current_db();
            }
        } else {
            // Oracle 현재 스키마·PG search_path·MySQL DB(= 스키마) = 같은 서버 안의 **기본 스키마**만 바뀜(⑮) → 스키마 목록(현재 표식)만 조용히
            //   다시 읽는다(메타 세션은 `switch_db`가 같은 문장으로 따라가므로 서버가 말한 현재 스키마가 새 값).
            self.server_schema = None;
            self.request_schemas_soft(0);
        }
    }

    /// ★ 조용한 스키마 목록 재읽기(현재 표식) — 같은 노드의 요청이 **이미 날아가 있으면 끝난 뒤 한 번 더**만 예약한다.
    ///   10-11 Linux 전수(E2 · `ALTER SESSION SET CURRENT_SCHEMA` 셋을 한 스크립트로): 요청 셋을 그대로 보내면 `soft` 표식은
    ///   집합이라 첫 응답이 소비하고 둘째·셋째 응답은 **일반 재적재**(`set_children` = 옛 노드 버리고 새로 · 47 → 93)로 처리돼
    ///   펼쳐진 현재 스키마가 자식 없는 `Loaded`로 남고 "탐색기에서 보기"가 "종류 폴더 없음"으로 실패했다. 마지막 응답이 서버의
    ///   최종 현재 스키마이므로 "한 번 더"면 충분하다(요청 ≤ 2).
    fn request_schemas_soft(&mut self, node: usize) {
        if self.soft.contains(&node) {
            self.soft_again.insert(node);
            return;
        }
        self.soft.insert(node);
        self.node_reqs += 1;
        let _ = self.tx.send(Req::Schemas {
            gen: self.gen,
            node,
            opts: self.schema_opts,
        });
    }

    /// 스키마 응답을 다 처리한 뒤: 예약된 "한 번 더"가 있으면 지금 보낸다.
    fn schemas_resp_done(&mut self, node: usize) {
        if self.soft_again.remove(&node) {
            self.request_schemas_soft(node);
        }
    }

    /// ★ 서버 헤더 라벨(101 · D-253): `호스트:포트 (SQL Server 15.0.4375.4 - APPDB_MS)` · 버전을 모르면 종전대로.
    /// ★ 객체 찾기 창 서버 목록 라벨(사용자 10-16): **프로필 이름**이 있으면 그것 · 없으면(개별 `CONNECT` 등) 끝점(연결 문자열).
    pub(crate) fn find_label(&self) -> String {
        if self.profile_name.is_empty() {
            self.endpoint.clone()
        } else {
            self.profile_name.clone()
        }
    }

    pub(crate) fn server_label(&self) -> String {
        let base = if self.endpoint.is_empty() {
            self.profile_name.clone()
        } else {
            self.endpoint.clone()
        };
        // ★ 헤더 = 끝점(또는 프로필 이름)만(사용자 10-13 "(Oracle - APPDB)은 툴팁에 있으니 표시하지 않게") — DBMS·버전·로그인은
        //   머무름 툴팁 `server_tip`에(필드명 접두).
        base
    }

    /// 세션 창 서버 머리줄에 덧붙는 한 줄(T-466 · 사용자 12-09 "추천대로" = 드라이버 불변 · 이미 읽어 둔 서버 정보만).
    pub(crate) fn server_line(&self) -> String {
        server_line(
            self.dialect.map_or("", Dialect::display_name),
            &self.server_info,
        )
    }

    /// 서버 헤더 머무름 툴팁(사용자 10-13): `DBMS 버전` · 에디션 · 로그인(여럿이면 수) · 현재 DB · 끝점/프로필 — 줄마다 하나.
    pub(crate) fn server_tip(&self) -> String {
        // 줄마다 필드명(사용자 10-13 "정보 앞에 필드명") — 값이 없는 줄은 뺀다.
        let dbms = self.dialect.map_or("", Dialect::display_name);
        let mut lines: Vec<String> = Vec::new();
        if !dbms.is_empty() {
            lines.push(tf(Msg::TipSrvDbms, &[dbms]));
        }
        if !self.server_info.version.is_empty() {
            lines.push(tf(Msg::TipSrvVersion, &[&self.server_info.version]));
        }
        if !self.server_info.edition.is_empty() {
            lines.push(tf(Msg::TipSrvEdition, &[&self.server_info.edition]));
        }
        let who = if self.users.len() > 1 {
            tf(Msg::ExpLogins, &[&self.users.len().to_string()])
        } else if !self.server_info.login.is_empty() {
            self.server_info.login.clone()
        } else {
            self.conn_user.clone()
        };
        if !who.is_empty() {
            lines.push(tf(Msg::TipSrvLogin, &[&who]));
        }
        if !self.server_info.current_db.is_empty() {
            lines.push(tf(Msg::TipSrvDb, &[&self.server_info.current_db]));
        }
        if !self.endpoint.is_empty() {
            lines.push(tf(Msg::TipSrvEndpoint, &[&self.endpoint]));
        }
        if !self.profile_name.is_empty() {
            lines.push(tf(Msg::TipSrvProfile, &[&self.profile_name]));
        }
        // ★ 세션 층(107 §9-3 · ⑥): 전용 세션만 끊겼으면 헤더 색은 그대로 두고 여기 한 줄.
        if self.priv_broken > 0 {
            lines.push(tf(Msg::TipSrvPrivBroken, &[&self.priv_broken.to_string()]));
        }
        lines.join("\n")
    }

    /// 설정 `explorer.mssql_tree` · `explorer.mssql_system_dbs`(바뀌면 SQL Server 트리를 다시).
    pub(crate) fn set_mssql_tree(&mut self, ssms: bool, system: bool) {
        let changed = self.ssms != ssms || self.show_system_dbs != system;
        self.ssms = ssms;
        self.show_system_dbs = system;
        if changed && self.dialect == Some(Dialect::Mssql) && !self.conn_desc.is_empty() {
            self.reset_tree();
            self.nodes[0].expandable = true;
            self.toggle(0);
        }
    }

    /// 노드가 속한 스키마 이름(루트 = None) — 부모를 따라 올라간다.
    fn schema_of(&self, i: usize) -> Option<String> {
        let mut cur = Some(i);
        while let Some(n) = cur {
            match &self.full(n) {
                NodeKind::Schema(s) => return Some(s.clone()),
                NodeKind::Folder { schema, .. } => return Some(schema.clone()),
                NodeKind::Object(o) => return Some(o.schema.clone()),
                _ => {}
            }
            cur = self.parent_of(n);
        }
        None
    }

    /// ★ 명시 메타 갱신(79 §4 · T-188): `schema`(None = 이 서버 전부 + 사전)를 `Stale`/`Unknown`으로 표시하고 그 스키마(전부면
    /// 현재 스키마·사전)는 바로 다시 읽는다(백그라운드 세션 · 미리 읽기와 같은 길). 반환 = (표시한 버킷, 비운 객체).
    pub(crate) fn refresh_meta(&mut self, schema: Option<&str>) -> (usize, usize) {
        self.invalidate_details(schema, None);
        let buckets = self.meta.mark_stale(schema);
        let objs = self.meta.mark_columns_unknown(schema);
        self.index_invalidate();
        match schema {
            Some(s) => self.request_objects(s),
            None => {
                let _ = self.meta.mark_stale(Some(nsql_catalog::DICT_SCHEMA));
                if let Some(cur) = self.server_schema.clone() {
                    self.request_objects(&cur);
                }
                self.request_objects(nsql_catalog::DICT_SCHEMA);
            }
        }
        (buckets, objs)
    }

    /// 서버가 말한 현재 스키마.
    pub(crate) fn server_schema(&self) -> Option<&str> {
        self.server_schema.as_deref()
    }

    /// ★ 이 연결 세션의 현재 DB(101 §3).
    pub(crate) fn current_db(&self) -> Option<&str> {
        self.current_db.as_deref()
    }

    /// ★ 메타의 데이터베이스 목록(`("", Database)` 버킷 · SQL Server · 이름순) — 툴바 작업 단위 드롭다운(10-01 ⑫).
    pub(crate) fn databases(&self) -> Vec<String> {
        let (names, snap) = self.meta_view();
        let Some(empty) = names.find("") else {
            return Vec::new();
        };
        let mut v: Vec<String> = snap
            .prefix(names, empty, ObjectKind::Database, "", usize::MAX)
            .into_iter()
            .map(|h| names.get(h.name).to_string())
            .collect();
        v.sort_by(|a, b| nexa_ctl::natural::cmp_names(a, b));
        v
    }

    /// 메타의 스키마 목록(MySQL = 데이터베이스).
    pub(crate) fn schemas(&self) -> Vec<String> {
        let (names, snap) = self.meta_view();
        snap.schemas
            .iter()
            .map(|s| names.get(*s).to_string())
            .collect()
    }

    /// **수동 새로 고침 = 계층형**(docs/57 T3 · 사용자 09-19 우클릭 메뉴 · F5): 고른 노드 **아래 전부**가 대상이다.
    ///
    /// | 고른 곳 | 다시 읽는 것 |
    /// |---|---|
    /// | 서버(루트) | 스키마 목록 + 읽어 둔 모든 종류 폴더 + 컬럼을 읽어 둔 모든 객체 |
    /// | 스키마 | 그 스키마의 읽어 둔 폴더·객체 |
    /// | 종류 폴더(Tables …) | 그 종류의 객체 목록 + 그 아래 컬럼을 읽어 둔 객체 |
    /// | 테이블·뷰 | 그 객체의 컬럼만 |
    /// | 그 밖의 객체 · 컬럼 | 자기가 속한 목록(폴더 / 테이블) 하나 |
    ///
    /// 읽어 둔 것은 **디프**로(펼침·선택·스크롤 보존) · 아직 안 읽었거나 오류인 노드는 새로 읽는다 · `hard` = 캐시를 버리고
    /// 그 노드부터 새로(Shift+F5). 아직 펼쳐 본 적 없는 하위는 대상이 아니다 — 펼칠 때 어차피 새로 읽는다.
    pub(crate) fn refresh_selected(&mut self, hard: bool) {
        let picked = self.selected.unwrap_or(0);
        // 자식이 없는 노드(프로시저 같은 객체 · 컬럼)는 자기가 속한 목록을 다시 읽는다.
        let leaf = match &self.full(picked) {
            NodeKind::Column(_) => true,
            NodeKind::Item(_) => !self.nodes[picked].expandable,
            NodeKind::Object(o) => self
                .dialect
                .is_none_or(|d| nsql_catalog::sub_kinds(d, o.kind).is_empty()),
            _ => false,
        };
        let i = if leaf {
            self.parent_of(picked).unwrap_or(picked)
        } else {
            picked
        };
        // ★ **연결이 해제된 서버**(오프라인 · 사용자 09-21 "새로 고침해도 아무 동작이 없다 — 해제된 상태에 맞는 정보가 보여야"):
        //   새로 읽을 수 없으므로, 고른 자리의 읽어 둔 목록을 **"접속 안 됨" 안내 줄로 바꾼다**(옛 목록을 새로 고친 것처럼 두지 않는다) +
        //   상태줄·경고 토스트. 접힌 노드는 펼치지 않고 읽어 둔 것만 버린다(다음에 펼치면 같은 안내가 나온다). 스키마 = 그 아래 폴더들.
        if self.offline {
            let msg = t(Msg::ExpOfflineRefresh).to_string();
            let targets: Vec<usize> = match &self.full(i) {
                NodeKind::Root => Vec::new(),
                NodeKind::Schema(_) => self.nodes[i].children.clone(),
                _ => vec![i],
            };
            for n in targets {
                if self.nodes[n].state == LoadState::Idle && self.nodes[n].children.is_empty() {
                    continue;
                }
                let old: Vec<usize> = std::mem::take(&mut self.nodes[n].children);
                for o in old {
                    self.detach(o);
                }
                // 안내 줄은 짧게("접속 안 됨" — 좁은 패널에서 잘리지 않게) · 긴 설명은 토스트·상태줄에.
                self.nodes[n].state = if self.nodes[n].expanded {
                    self.err_text.insert(n, t(Msg::ExpNotConnected).to_string());
                    LoadState::Error
                } else {
                    LoadState::Idle
                };
            }
            self.clamp_scroll();
            self.actions.push(ExplorerAction::Notice(msg));
            return;
        }
        let what = self.label(i).0;
        // ★ 메타(완성·툴팁 공용)도 같이 낡음 표시(79 §3 · T-187): 루트 = 전부 · 그 밖 = 그 스키마(버킷 Stale · 컬럼 Unknown · 목록은
        //   유지 → 다음 요청 때 다시 읽음). 트리 자체의 다시 읽기는 아래 종전 규칙.
        match &self.full(i) {
            NodeKind::Root => {
                let _ = self.meta.mark_stale(None);
                let _ = self.meta.mark_columns_unknown(None);
            }
            // ★ 테이블·뷰 한 개 새로 고침(사용자 10-21 "테이블 새로 고침 때 그 테이블 메타도 갱신"): 스키마 전체가 아니라 **그 객체의
            //   메타만**(컬럼·상세·코멘트) 비우고 **바로 다시 읽는다**(컬럼 = 급한 길 · 상세 = 백그라운드 · 코멘트 = 테이블 단위) →
            //   완성·Ctrl 카드·줄 끝 라벨·상세 패널이 트리와 같은 시점의 값을 본다(종전 = 스키마 전체 Stale/Unknown + 다음 요청 때 지연).
            NodeKind::Object(o) if o.kind.is_relation() => {
                let o = o.clone();
                let id = self
                    .meta
                    .snapshot()
                    .lookup(&self.meta.names, Some(&o.schema), &o.name);
                if let Some(id) = id {
                    let _ = self.meta.mark_object_unknown(id);
                }
                self.invalidate_details(Some(&o.schema), Some(&o.name));
                self.request_columns(Some(&o.schema), &o.name, true);
                if let Some(id) = id {
                    self.request_detail(id);
                }
                self.request_comments(o);
            }
            _ => {
                if let Some(sc) = self.schema_of(i) {
                    let _ = self.meta.mark_stale(Some(&sc));
                    let _ = self.meta.mark_columns_unknown(Some(&sc));
                }
            }
        }
        let sent = if hard || self.nodes[i].state != LoadState::Loaded {
            if i == 0 {
                self.watermarks.clear();
            }
            if self.nodes[i].expanded {
                self.refresh(i);
                1
            } else {
                // ★ **접혀 있는 노드는 새로 고침으로 펼치지 않는다**(사용자 09-21 — 한 번도 열지 않은 스키마에서 새로 고침을 하면
                //   저절로 펼쳐졌다). 읽어 둔 것이 있으면 버리기만 한다 → 다음에 펼칠 때 새로 읽는다(그것이 곧 새로 고침이다).
                let old: Vec<usize> = std::mem::take(&mut self.nodes[i].children);
                for o in old {
                    self.detach(o);
                }
                self.nodes[i].state = LoadState::Idle;
                0
            }
        } else if leaf {
            // 목록 하나만(그 아래 다른 객체의 컬럼까지 건드리지 않는다).
            usize::from(self.soft_refresh(i))
        } else {
            self.soft_refresh_subtree(i)
        };
        // ★ 고른 결과는 **항상** 상태줄에 남긴다(사용자 09-21 "새로 고침이 안 된다" — 바뀐 것이 없으면 화면이 그대로라
        //   눌렸는지조차 알 수 없었다): 오프라인 = 연결 안 됨 · 그 밖 = 새로 고침함(다시 읽을 것이 없는 스키마 노드 포함).
        let _ = sent;
        self.actions.push(ExplorerAction::Status(tf(
            Msg::StExplorerRefreshed,
            &[&what],
        )));
    }

    /// 이름으로 스키마 노드 찾기(대소문자 무시 · `None` = 접속 계정의 스키마 → 스키마가 하나뿐이면 그것).
    fn schema_node(&self, schema: Option<&str>) -> Option<usize> {
        let kids = &self.nodes[0].children;
        let find = |name: &str| {
            kids.iter().copied().find(
                |&i| matches!(&self.nodes[i].kind, Kind::Schema(s) if s.eq_ignore_ascii_case(name)),
            )
        };
        match schema {
            Some(s) => find(s),
            None => {
                let user = self
                    .conn_desc
                    .split("://")
                    .nth(1)
                    .unwrap_or("")
                    .split(['/', '@'])
                    .next()
                    .unwrap_or("");
                self.server_schema
                    .as_deref()
                    .and_then(find)
                    .or_else(|| find(user))
                    .or_else(|| find("public"))
                    .or_else(|| find("dbo"))
                    .or_else(|| (kids.len() == 1).then(|| kids[0]))
            }
        }
    }

    fn folder_node(&self, schema_node: usize, kind: ObjectKind) -> Option<usize> {
        self.nodes[schema_node]
            .children
            .iter()
            .copied()
            .find(|&i| matches!(&self.full(i), NodeKind::Folder { kind: k, .. } if *k == kind))
    }

    /// `root` 아래에서 `kind` 폴더 찾기 — 묶음(프로그래밍 기능 · 스토리지 …) 안까지 · 객체 아래로는 내려가지 않는다(SSMS 식 트리).
    fn folder_under(&self, root: usize, kind: ObjectKind) -> Option<usize> {
        let mut stack = vec![root];
        while let Some(g) = stack.pop() {
            for &c in &self.nodes[g].children {
                match self.full(c) {
                    NodeKind::Folder { kind: k, .. } if k == kind => return Some(c),
                    NodeKind::Group { .. } => stack.push(c),
                    _ => {}
                }
            }
        }
        None
    }

    /// **실행한 DDL 반영**(docs/57 T1): 그 (스키마, 종류) 폴더 하나만 조용히 다시 읽는다. `default_schema` = 문장에 스키마가
    /// 없을 때 그 세션의 현재 스키마(모르면 접속 계정). 돌려주는 값 = 보낸 요청 수(0 = 읽어 둔 적 없는 자리라 할 일 없음).
    pub(crate) fn apply_ddl(
        &mut self,
        t: &nsql_core::DdlTarget,
        default_schema: Option<&str>,
    ) -> usize {
        use nsql_core::{DdlKind, DdlVerb};
        // 상세 캐시 무효화(DDL이 닿은 객체 · 스키마 없으면 기본 스키마) — 다음 클릭에 다시 읽는다.
        let sc_owned = t
            .schema
            .clone()
            .or_else(|| default_schema.map(str::to_string));
        self.invalidate_details(sc_owned.as_deref(), Some(&t.name));
        let Some(kind) = folder_kind(t.kind) else {
            // 스키마/사용자 = 루트의 스키마 목록.
            return usize::from(self.soft_refresh(0));
        };
        // ★ SSMS 식 트리(SQL Server · 12-30 실서버: 삭제 뒤에도 표가 목록에 남았다): 루트 아래는 스키마가 아니라 DB 노드라
        //   `schema_node` 가 늘 None → 요청 0. 실행 세션의 DB = 탐색기의 현재 DB(다른 DB 의 쓰기는 `other_db` 가 막는다) —
        //   그 DB 노드 아래(묶음 안까지)의 그 종류 폴더를 찾는다(폴더 하나에 전 스키마).
        let (sn, folder) = if self.ssms_mode() {
            let Some(dbn) = self.current_db_node() else {
                return 0;
            };
            (dbn, self.folder_under(dbn, kind))
        } else {
            let Some(sn) = self.schema_node(t.schema.as_deref().or(default_schema)) else {
                return 0;
            };
            (sn, self.folder_node(sn, kind))
        };
        let Some(folder) = folder else {
            return 0;
        };
        let mut n = 0;
        if t.verb.changes_list() {
            n += usize::from(self.soft_refresh(folder));
            // ★ 새로 만든 객체의 용량은 그 이름 하나만 바로 읽는다(사용자 11-19 `CREATE TABLE … AS SELECT` 뒤 빈 칸 —
            //   스키마 전체 조회는 느리고 백그라운드 큐 뒤다). 목록이 다시 읽힌 뒤 사전에 적힌 이름으로 보낸다(`poll` 끝).
            if t.verb == DdlVerb::Create
                && self.sizes_on
                && Self::sizeable(kind)
                && !self.ssms_mode()
                && self.soft.contains(&folder)
            {
                self.size_want.push((folder, t.name.clone()));
            }
            // 테이블이 사라지면 딸린 인덱스·트리거 목록도 바뀐다.
            if t.verb == DdlVerb::Drop && t.kind == DdlKind::Table {
                for k in [ObjectKind::Index, ObjectKind::Trigger] {
                    if let Some(f) = self.folder_node(sn, k) {
                        n += usize::from(self.soft_refresh(f));
                    }
                }
            }
        }
        // 구조 변경(ALTER · COMMENT) = 그 객체가 펼쳐져(컬럼을 읽어) 있으면 컬럼만.
        if matches!(t.verb, DdlVerb::Alter | DdlVerb::Comment) {
            let obj = self.nodes[folder].children.iter().copied().find(
                |&i| matches!(&self.nodes[i].kind, Kind::Object(o) if o.name.eq_ignore_ascii_case(&t.name)),
            );
            if let Some(o) = obj {
                // 객체 아래 = 하위 폴더(83 §1) → 읽어 둔 폴더(컬럼·제약·인덱스 …)만 다시.
                n += self.soft_refresh_subtree(o);
            }
        }
        n
    }

    /// **"못 찾음" 신호**(docs/57 T4): 실행이 "테이블/뷰 없음"으로 실패했다 — 그 이름이 트리에 **있으면** 트리가 낡은 것 →
    /// 그 폴더를 다시 읽는다. 이름을 모르면(오류문에 이름이 없는 방언) 현재 스키마의 테이블·뷰 폴더. 폴더당 60초에 1회.
    pub(crate) fn note_missing(
        &mut self,
        name: Option<&str>,
        default_schema: Option<&str>,
    ) -> usize {
        let rel = [
            ObjectKind::Table,
            ObjectKind::View,
            ObjectKind::MaterializedView,
        ];
        let mut folders: Vec<usize> = Vec::new();
        match name {
            Some(full) => {
                let last = full.rsplit('.').next().unwrap_or(full);
                for (i, n) in self.nodes.iter().enumerate() {
                    let Kind::Folder { kind, .. } = &n.kind else {
                        continue;
                    };
                    if !rel.contains(kind) || n.state != LoadState::Loaded {
                        continue;
                    }
                    let has = n.children.iter().any(
                        |&c| matches!(&self.nodes[c].kind, Kind::Object(o) if o.name.eq_ignore_ascii_case(last)),
                    );
                    if has {
                        folders.push(i);
                    }
                }
            }
            None => {
                if let Some(sn) = self.schema_node(default_schema) {
                    folders.extend(rel.iter().filter_map(|k| self.folder_node(sn, *k)));
                }
            }
        }
        self.soft_refresh_limited(folders)
    }

    /// 폴더들을 조용히 다시 읽는다 — 폴더당 60초에 1회(못 찾음 · 있음 신호 공용). 다시 읽기를 건 수.
    fn soft_refresh_limited(&mut self, folders: Vec<usize>) -> usize {
        let now = Instant::now();
        let mut n = 0;
        for f in folders {
            let recent = self
                .missing_at
                .get(&f)
                .is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60));
            if !recent && self.soft_refresh(f) {
                self.missing_at.insert(f, now);
                n += 1;
            }
        }
        n
    }

    /// ★ **"있음" 신호**(docs/57 T4의 성공 쪽 · T-138): 문장이 **성공했는데** 그 테이블 이름이 트리의 읽어 둔 폴더들에 없다 =
    /// 트리가 낡았다(다른 세션·도구가 만든 객체) → 그 스키마의 **읽어 둔** 테이블·뷰·구체화 뷰 폴더를 다시 읽는다.
    /// 판정은 3값: 읽어 둔 폴더에 있음 = 그대로 · 읽어 둔 폴더가 하나도 없음(안 펼침) = 모름 = 그대로(지연 로딩 — 안 본 폴더를
    /// 읽지 않는다) · 스키마를 트리에서 못 찾음(다른 DB · 3부 이름) = 그대로. 한 이름은 한 번만 시도한다(다시 읽어도 없는 시노님 ·
    /// `DUAL` · 사전 뷰가 실행할 때마다 폴더를 깨우지 않게) · 폴더당 60초 제한은 못 찾음 신호와 공용. 다시 읽기를 건 수.
    pub(crate) fn note_present(
        &mut self,
        tables: &[(Option<String>, String)],
        default_schema: Option<&str>,
    ) -> usize {
        let rel = [
            ObjectKind::Table,
            ObjectKind::View,
            ObjectKind::MaterializedView,
        ];
        let mut total = 0;
        for (schema, name) in tables {
            let Some(sn) = self.schema_node(schema.as_deref().or(default_schema)) else {
                continue;
            };
            let loaded: Vec<usize> = rel
                .iter()
                .filter_map(|k| self.folder_node(sn, *k))
                .filter(|&f| self.nodes[f].state == LoadState::Loaded)
                .collect();
            if loaded.is_empty() {
                continue;
            }
            let has = loaded.iter().any(|&f| {
                self.nodes[f].children.iter().any(
                    |&c| matches!(&self.nodes[c].kind, Kind::Object(o) if o.name.eq_ignore_ascii_case(name)),
                )
            });
            if has {
                continue;
            }
            let key = format!("{sn}|{}", name.to_lowercase());
            if self.present_tried.contains(&key) {
                continue;
            }
            // 실제로 다시 읽기를 건 때에만 "시도함"으로 적는다 — 폴더가 60초 제한에 걸려 못 읽은 이름은 제한이 풀린 뒤
            // 다시 조회하면 갱신돼야 한다(11-29 협업 관찰 · 종전 = 제한 판정 앞에서 적어 영영 갱신되지 않을 수 있었다).
            let n = self.soft_refresh_limited(loaded);
            if n > 0 {
                if self.present_tried.len() > 512 {
                    self.present_tried.clear();
                }
                self.present_tried.insert(key);
                total += n;
            }
        }
        total
    }

    /// **유휴 워터마크**(docs/57 T2): 읽어 둔 폴더가 있는 스키마마다 지문 1행을 묻는다(`all` = 지문 없이 읽어 둔 것 전부 다시).
    /// 메타 세션이 유휴로 닫혀 있으면 **깨우지 않는다**(주기 폴링이 접속을 되살리면 유휴 회수가 무의미해진다).
    pub(crate) fn watermark_poll(&mut self, all: bool) -> bool {
        if self.offline || self.suspended || self.wm_inflight || self.dialect.is_none() {
            return false;
        }
        if all {
            return self.soft_refresh_subtree(0) > 0;
        }
        let schemas: Vec<String> = self.nodes[0]
            .children
            .iter()
            .filter_map(|&i| match &self.full(i) {
                NodeKind::Schema(s)
                    if self.nodes[i]
                        .children
                        .iter()
                        .any(|&f| self.nodes[f].state == LoadState::Loaded) =>
                {
                    Some(s.clone())
                }
                _ => None,
            })
            .collect();
        if schemas.is_empty() {
            return false;
        }
        self.wm_inflight = true;
        let _ = self.tx.send(Req::Watermark {
            gen: self.gen,
            schemas,
        });
        true
    }

    /// 새 객체 강조 시간(설정 `meta.refresh_highlight_ms`).
    pub(crate) fn set_highlight_ms(&mut self, ms: u64) {
        self.highlight_ms = ms;
    }

    /// 공용 스크롤 고정용(`ExplorerSet`): 이 칸 안 `off` px 지점의 (노드, 행 안쪽 px).
    pub(crate) fn anchor_at(&self, off: i32) -> Option<(usize, i32)> {
        let h = self.row_h().max(1);
        let rows = self.screen_rows();
        let idx = (off / h).max(0) as usize;
        // 상태 행이면 그 위의 실제 노드로.
        let node = rows.get(idx).map(|(n, parent)| n.unwrap_or(*parent))?;
        Some((node, off - idx as i32 * h))
    }

    /// 노드의 화면 행 위쪽 px(이 칸 기준 · 안 보이면 `None`).
    pub(crate) fn row_top_of(&self, node: usize) -> Option<i32> {
        let h = self.row_h();
        self.screen_rows()
            .iter()
            .position(|(n, _)| *n == Some(node))
            .map(|p| p as i32 * h)
    }

    fn detach(&mut self, i: usize) {
        let kids = std::mem::take(&mut self.nodes[i].children);
        for k in kids {
            self.detach(k);
        }
        // ★ 떼어 낸 자리(T-184 S3): 힙을 바로 돌려준다 · 자리는 그대로(유휴 때 `compact_nodes` 가 모은다).
        let n = &mut self.nodes[i];
        if !matches!(n.kind, Kind::Tomb) {
            self.tombs += 1;
        }
        n.kind = Kind::Tomb;
        n.parent = NO_PARENT;
        n.state = LoadState::Idle;
        n.expandable = false;
        n.expanded = false;
        self.err_text.remove(&i);
        self.owner_over.remove(&i);
        if let Some(c) = self.lower_labels.get_mut(i) {
            *c = None;
        }
        if self.selected == Some(i) {
            self.selected = None;
        }
        if self.caret == Some(i) {
            self.caret = None;
        }
        if self.hover == Some(i) {
            self.hover = None;
        }
    }

    // ── 떼어 낸 자리 모으기(T-184 S3) ───────────────────────────────────────────────────────────────

    /// 지금 모아도 되는가: 떼어 낸 자리 > max(4096, 살아 있는 노드의 절반) **그리고** 노드 인덱스를 든 일이 하나도 진행 중이 아님 —
    /// 답 안 온 노드 요청 0 · 읽는 중 노드 0 · 조용한 다시 읽기 0 · 폴더 완성 0 · 끌기 0 · 메뉴 닫힘 · 묶음 처리 중 아님.
    fn compact_due(&self) -> bool {
        let live = self.nodes.len() - self.tombs;
        self.tombs > 4096.max(live / 2)
            && self.node_reqs == 0
            && self.soft.is_empty()
            && self.soft_again.is_empty()
            && self.soft_redo.is_empty()
            && self.completing.is_none()
            && self.complete_q.is_empty()
            && self.loading_since.is_empty()
            && self.drag.is_none()
            && !self.menu.is_open()
            && !self.batching
            && !self.nodes.iter().any(|n| n.state == LoadState::Loading)
    }

    /// ★ 노드 인덱스를 든 **모든 보유처**를 한 곳에서 옮긴다(`f` = 옛 인덱스 → 새 인덱스 · `None` = 버린다). 압축과 디버그 검증
    /// ([`Self::dangling_refs`])이 같은 목록을 쓴다 — 보유처를 새로 만들면 **여기에** 더한다(노드 배열의 `children` · `parent` 포함).
    /// ⚠ 검증은 **이 목록 안**만 본다 — 목록 밖 필드에 든 인덱스는 못 잡는다(그래서 시험 `explorer_field_count_guard` 가 필드 수를
    /// 세어, 필드를 더하면 여기를 다시 보게 한다). 여기서 옮기지 않고 **비우는** 것 = `rows_cache`(화면 행 순서 사본 — 떼어 낸 행을
    /// 빼면 아래 행이 당겨져 화면과 어긋난다 → 다시 그릴 때까지 `row_at` = None) · `hover_fade`(현재 hover 로 바로 맞춘다).
    fn remap_refs(&mut self, f: &dyn Fn(usize) -> Option<usize>) {
        fn set(s: &mut HashSet<usize>, f: &dyn Fn(usize) -> Option<usize>) {
            *s = s.iter().filter_map(|&i| f(i)).collect();
        }
        fn map<V>(m: &mut HashMap<usize, V>, f: &dyn Fn(usize) -> Option<usize>) {
            *m = std::mem::take(m)
                .into_iter()
                .filter_map(|(i, v)| f(i).map(|j| (j, v)))
                .collect();
        }
        for n in &mut self.nodes {
            n.children = n.children.iter().filter_map(|&c| f(c)).collect();
            if n.parent != NO_PARENT {
                n.parent = f(n.parent as usize).map_or(NO_PARENT, |p| p as u32);
            }
        }
        map(&mut self.err_text, f);
        map(&mut self.owner_over, f);
        map(&mut self.loading_since, f);
        map(&mut self.missing_at, f);
        self.selected = self.selected.and_then(f);
        self.caret = self.caret.and_then(f);
        self.hover = self.hover.and_then(f);
        self.completing = self.completing.and_then(f);
        if let Some(k) = &mut self.filter_keep {
            set(k, f);
        }
        set(&mut self.filter_expanded, f);
        set(&mut self.filter_direct, f);
        set(&mut self.soft, f);
        set(&mut self.soft_again, f);
        set(&mut self.soft_redo, f);
        self.complete_q = self.complete_q.iter().filter_map(|&i| f(i)).collect();
        self.size_want = std::mem::take(&mut self.size_want)
            .into_iter()
            .filter_map(|(i, s)| f(i).map(|j| (j, s)))
            .collect();
        self.fresh = self
            .fresh
            .iter()
            .filter_map(|&(i, t)| f(i).map(|j| (j, t)))
            .collect();
        self.drag = self
            .drag
            .and_then(|d| f(d.node).map(|node| TreeDrag { node, ..d }));
        self.last_click = self.last_click.and_then(|(i, t)| f(i).map(|j| (j, t)));
        // 소문자 라벨 사본은 노드 자리와 나란하다.
        let old = std::mem::take(&mut self.lower_labels);
        for (i, l) in old.into_iter().enumerate() {
            if let (Some(l), Some(j)) = (l, f(i)) {
                if self.lower_labels.len() <= j {
                    self.lower_labels.resize(j + 1, None);
                }
                self.lower_labels[j] = Some(l);
            }
        }
    }

    /// 보유처가 가리키는 노드 가운데 없는 자리 · 떼어 낸 자리의 수(디버그 검증 — 떼어 낸 자리를 가리키던 것은 걷힌다).
    #[cfg(any(test, debug_assertions))]
    fn dangling_refs(&mut self) -> usize {
        let ok: Vec<bool> = self
            .nodes
            .iter()
            .map(|n| !matches!(n.kind, Kind::Tomb))
            .collect();
        let bad = std::cell::Cell::new(0usize);
        self.remap_refs(&|i| {
            if ok.get(i).copied().unwrap_or(false) {
                Some(i)
            } else {
                bad.set(bad.get() + 1);
                None
            }
        });
        bad.get()
    }

    /// ★ 떼어 낸 자리를 모은다 — 살아 있는 노드를 앞으로 당기고(순서 그대로 = 자식이 부모보다 뒤) 모든 보유처의 인덱스를 옮긴다.
    /// 부르는 쪽이 [`Self::compact_due`] 를 본다(진행 중인 노드 요청이 있으면 답이 옛 인덱스를 들고 온다). 돌려주는 값 = 걷은 자리 수.
    fn compact_nodes(&mut self) -> usize {
        let n = self.nodes.len();
        let mut to: Vec<u32> = vec![NO_PARENT; n];
        let mut next = 0u32;
        for (i, s) in self.nodes.iter().enumerate() {
            if i == 0 || !matches!(s.kind, Kind::Tomb) {
                to[i] = next;
                next += 1;
            }
        }
        let gone = n - next as usize;
        if gone == 0 {
            return 0;
        }
        self.remap_refs(&|i| {
            to.get(i)
                .copied()
                .filter(|&j| j != NO_PARENT)
                .map(|j| j as usize)
        });
        let mut i = 0;
        self.nodes.retain(|_| {
            let keep = to[i] != NO_PARENT;
            i += 1;
            keep
        });
        let len = self.nodes.len();
        self.nodes.shrink_to(len + len / 8);
        self.lower_labels.truncate(len);
        self.lower_labels.shrink_to(len + len / 8);
        self.tombs = 0;
        // 화면 행 사본은 버린다(다시 그리면 채워진다 · 그 사이의 클릭은 무동작) · hover 페이드는 옮긴 hover 로 바로.
        self.rows_cache.clear();
        self.hover_fade.jump(self.hover);
        #[cfg(debug_assertions)]
        debug_assert_eq!(self.dangling_refs(), 0);
        gone
    }

    fn set_error(&mut self, node: usize, e: String) {
        self.set_err(node, e);
        self.nodes[node].expanded = !matches!(self.nodes[node].kind, Kind::Tomb);
    }

    /// 펼침/접힘 · 처음 펼치면 로드 요청.
    fn toggle(&mut self, i: usize) {
        // 사용자가 직접 접거나 펼친 노드 = 필터가 대신 펼친 기록에서 뺀다(필터 해제 때 건드리지 않는다).
        self.filter_expanded.remove(&i);
        if !self.nodes[i].expandable {
            return;
        }
        if self.nodes[i].expanded {
            self.nodes[i].expanded = false;
            self.clamp_scroll();
            return;
        }
        self.nodes[i].expanded = true;
        if self.nodes[i].state == LoadState::Loaded {
            return;
        }
        if self.nodes[i].state == LoadState::Partial {
            // 부분 폴더를 직접 펼침 = 전체를 조용히 채운다(있는 항목은 그대로 · 84 §4).
            self.request_complete(i);
            return;
        }
        self.load(i);
    }

    /// (재)로드 요청 — Schema는 로컬로 폴더를 만든다(서버 왕복 0).
    fn load(&mut self, i: usize) {
        // 오프라인(이 서버에 붙은 세션 0) = 읽어 둔 것만 보여 준다 — 새로 읽으러 서버에 붙지 않는다(사용자가 끊은 서버).
        if self.offline {
            if !matches!(self.full(i), NodeKind::Schema(_)) {
                self.set_err(i, t(Msg::ExpNotConnected).to_string());
                return;
            }
        } else {
            self.last_used = Instant::now();
            self.suspended = false;
        }
        let gen = self.gen;
        match self.full(i) {
            NodeKind::Root => {
                self.nodes[i].state = LoadState::Loading;
                self.loading_since.insert(i, self.now_hint);
                self.node_reqs += 1;
                let _ = self.tx.send(Req::Schemas {
                    gen,
                    node: i,
                    opts: self.schema_opts,
                });
                // ★ SSMS 골격(101): 스키마 목록은 메타(완성)용 · 트리는 Databases 층으로.
                if self.ssms_mode() {
                    self.node_reqs += 1;
                    let _ = self.tx.send(Req::Databases { gen, node: i });
                }
            }
            NodeKind::Schema(_) => {
                self.make_folders(i);
                self.nodes[i].expanded = true;
            }
            // ★ 101: DB 노드·묶음 폴더 = 자식을 로컬로(서버 왕복 0) · 보안 ▸ 스키마만 서버에 묻는다.
            NodeKind::Database(d) => {
                let depth = self.depth_of(i) + 1;
                let kids = ssms_db_children(&d, depth);
                self.set_children(i, kids);
                self.nodes[i].expanded = true;
            }
            NodeKind::Group { db, group } => {
                let depth = self.depth_of(i) + 1;
                let kids = ssms_group_children(db.as_deref(), group, depth);
                self.set_children(i, kids);
                self.nodes[i].expanded = true;
            }
            NodeKind::Folder { schema, kind } => {
                self.nodes[i].state = LoadState::Loading;
                self.loading_since.insert(i, self.now_hint);
                let db = self.db_of(i);
                self.node_reqs += 1;
                let _ = self.tx.send(Req::Objects {
                    gen,
                    node: i,
                    schema,
                    kind,
                    db,
                });
            }
            // 객체 = 하위 폴더(표 · 83 §1) — 서버 왕복 없이 즉시 · 잎은 폴더를 펼칠 때 읽는다.
            NodeKind::Object(o) => {
                let Some(d) = self.dialect else { return };
                let subs = nsql_catalog::sub_kinds(d, o.kind);
                if subs.is_empty() {
                    return;
                }
                let depth = self.depth_of(i) + 1;
                let owner = Box::new(o);
                let kids: Vec<Node> = subs
                    .iter()
                    .map(|sub| Node {
                        kind: NodeKind::Sub {
                            owner: owner.clone(),
                            sub: *sub,
                        },
                        depth,
                        children: Vec::new(),
                        expanded: false,
                        expandable: true,
                        state: LoadState::Idle,
                    })
                    .collect();
                self.set_children(i, kids);
            }
            NodeKind::Sub { owner, sub } => {
                self.nodes[i].state = LoadState::Loading;
                self.loading_since.insert(i, self.now_hint);
                let req = if sub == SubKind::Columns && owner.kind.is_relation() {
                    // 관계의 컬럼 = 메타 저장소와 공용 길(`Column` 노드 · 완성에 바로 쓰인다).
                    Req::Columns {
                        gen,
                        node: i,
                        schema: owner.schema.clone(),
                        table: owner.name.clone(),
                        db: (!owner.db.is_empty()).then(|| owner.db.clone()),
                    }
                } else {
                    Req::SubItems {
                        gen,
                        node: i,
                        owner: *owner,
                        sub,
                    }
                };
                self.node_reqs += 1;
                let _ = self.tx.send(req);
            }
            // ★ 패키지 멤버 잎 = 하위 폴더(Arguments) — 서버 왕복 없이 즉시 · 주인은 `패키지.멤버`.
            NodeKind::Item(it) => {
                let Some(d) = self.dialect else { return };
                let Some(p) = self.parent_of(i) else { return };
                let NodeKind::Sub { owner, sub } = &self.full(p) else {
                    return;
                };
                let Some(member) = nsql_catalog::member_object(owner, *sub, &it) else {
                    return;
                };
                let subs = nsql_catalog::member_sub_kinds(d, *sub);
                if subs.is_empty() {
                    return;
                }
                let depth = self.depth_of(i) + 1;
                let member = Box::new(member);
                let kids: Vec<Node> = subs
                    .iter()
                    .map(|sub| Node {
                        kind: NodeKind::Sub {
                            owner: member.clone(),
                            sub: *sub,
                        },
                        depth,
                        children: Vec::new(),
                        expanded: false,
                        expandable: true,
                        state: LoadState::Idle,
                    })
                    .collect();
                self.set_children(i, kids);
            }
            _ => {}
        }
    }

    fn refresh(&mut self, i: usize) {
        self.invalidate_details_at(i);
        let old: Vec<usize> = std::mem::take(&mut self.nodes[i].children);
        for o in old {
            self.detach(o);
        }
        self.nodes[i].state = LoadState::Idle;
        self.nodes[i].expanded = true;
        self.load(i);
    }

    /// 더블클릭/Enter — 테이블·뷰는 SELECT 템플릿 · 소스 있는 것은 소스 · 그 외는 펼침.
    fn activate(&mut self, i: usize) {
        match self.full(i) {
            NodeKind::Object(o) if o.kind.is_relation() => {
                let Some(d) = self.dialect else { return };
                self.actions.push(ExplorerAction::OpenSql {
                    title: format!("{}.sql", o.name),
                    // 스키마·테이블 인용 = 조건 바와 같은 정책(`identq` · needed = 필요할 때만 · 사용자 10-08).
                    text: crate::identq::select_template(d, &o.schema, &o.name, self.quote_always),
                    origin: None,
                    // 표의 DB/스키마(다른 DB·스키마 표 = 새 탭을 그 작업 단위로 · 사용자 10-08).
                    db: self.unit_of(i, &o.schema),
                    server: None,
                    took_ms: 0,
                    token: 0,
                });
            }
            NodeKind::Object(o) if o.kind.has_source() => self.want_source(&o, o.kind),
            NodeKind::Column(c) => self.actions.push(ExplorerAction::Copy(c.name)),
            NodeKind::Item(_) if self.nodes[i].expandable => self.toggle(i),
            NodeKind::Item(it) => self.actions.push(ExplorerAction::Copy(it.name)),
            _ => self.toggle(i),
        }
    }

    /// 잎 노드의 주인(객체 종류 · 하위 폴더) — 부모 `Sub` 노드에서.
    fn item_owner(&self, i: usize) -> Option<(ObjectKind, SubKind)> {
        let p = self.parent_of(i)?;
        match &self.full(p) {
            NodeKind::Sub { owner, sub } => Some((owner.kind, *sub)),
            _ => None,
        }
    }

    /// 우클릭 ▸ Generate SQL ▸ 항목(83 §3): 객체 = 그 객체 · 잎(제약·인덱스·트리거) = 주인 객체 + `(폴더, 이름)`.
    fn gen_pick(&mut self, i: usize, what: nsql_catalog::GenWhat) {
        let spec = match &self.full(i) {
            NodeKind::Object(o) => GenSpec {
                owner: o.clone(),
                what,
                sub: None,
                sub_extra: String::new(),
                opts: self.gen_opts,
            },
            NodeKind::Item(it) => {
                let Some(p) = self.parent_of(i) else { return };
                let NodeKind::Sub { owner, sub } = &self.full(p) else {
                    return;
                };
                GenSpec {
                    owner: (**owner).clone(),
                    what,
                    sub: Some((*sub, it.name.clone())),
                    // 패키지 멤버의 오버로드 번호(`#n`)가 여기 실려 그 오버로드의 CALL이 된다(10-10).
                    sub_extra: it.detail.clone(),
                    opts: self.gen_opts,
                }
            }
            _ => return,
        };
        self.gen_sql(spec);
    }

    pub(crate) fn set_source_qualify(&mut self, on: bool) {
        self.source_qualify = on;
    }

    pub(crate) fn set_quote_always(&mut self, on: bool) {
        self.quote_always = on;
    }

    /// 더블클릭 판정 시간(설정 `ui.dblclick_ms`).
    pub(crate) fn set_dblclick_ms(&mut self, ms: u128) {
        self.dblclick_ms = ms.max(1);
    }

    /// Shift 상태 갱신(10-10): 메뉴가 열려 있으면 "이름 복사" ↔ "전체 이름 복사" 라벨만 바꿔 **열린 채** 다시 넣는다(위치·hover 유지).
    /// 돌려주는 값 = 다시 그릴 것.
    pub(crate) fn set_shift(&mut self, on: bool) -> bool {
        if self.shift == on {
            return false;
        }
        self.shift = on;
        if !self.menu.is_open() || self.menu_items.is_empty() {
            // 끌기 중이면 칩 글(이름 ↔ 전체 이름)이 바뀐다 → 다시 그림(10-15 미비 점검).
            return self.drag_active();
        }
        let items = relabel_copy(self.menu_items.clone(), on);
        self.menu.replace_items(items, self.menu_text_w);
        true
    }

    /// ★ 전체 이름(사용자 10-10 · Shift + 이름 복사): 조각 = [`full_name_parts`] · 조각마다 `identq::quote`(`editor.quote_idents`).
    fn full_name_of(&self, i: usize) -> Option<String> {
        let d = self.dialect?;
        let parent = self.parent_of(i).and_then(|p| match &self.full(p) {
            NodeKind::Sub { owner, sub } => Some(((**owner).clone(), *sub)),
            _ => None,
        });
        let parts = full_name_parts(d, &self.full(i), parent.as_ref().map(|(o, s)| (o, *s)));
        if parts.is_empty() {
            return None;
        }
        // 식별자 노드만 인용(폴더·묶음 라벨은 식별자가 아니다 · 10-15).
        let quote = matches!(
            self.full(i),
            NodeKind::Object(_)
                | NodeKind::Column(_)
                | NodeKind::Item(_)
                | NodeKind::Schema(_)
                | NodeKind::Database(_)
        );
        Some(
            parts
                .iter()
                .map(|p| {
                    if quote {
                        crate::identq::quote(d, p, self.quote_always)
                    } else {
                        p.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join("."),
        )
    }

    /// 노드의 "이름"(이름 복사 · 끌기 칩 · 10-15): 식별자 노드 = `copy_name_of` · 그 밖(서버 · 폴더 · 묶음) = 행의 주 글자.
    fn name_of(&self, i: usize) -> Option<String> {
        copy_name_of(&self.full(i)).or_else(|| {
            let main = self.label(i).0;
            (!main.is_empty()).then_some(main)
        })
    }

    // ── 노드 끌기(10-15) — 호스트가 묻는 API ────────────────────────────────────────────────────────
    pub(crate) fn drag_active(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.active)
    }

    /// 끌기 끝(놓음 · Esc · 호스트가 놓기를 처리한 뒤). 돌려주는 값 = 끌기 중이었는가.
    pub(crate) fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some_and(|d| d.active)
    }

    /// 칩 = (보이는 이름 · 커서). Shift = 전체 이름(우클릭 "전체 이름 복사"와 같은 글).
    pub(crate) fn drag_chip(&self) -> Option<(String, Point)> {
        let d = self.drag.as_ref().filter(|d| d.active)?;
        let name = if self.shift {
            self.full_name_of(d.node).or_else(|| self.name_of(d.node))
        } else {
            self.name_of(d.node)
        }?;
        Some((name, d.cur))
    }

    /// 놓을 글 = 인용 정책을 거친 이름(`editor.quote_idents` · 전체 이름은 이미 인용됨 · 폴더류는 그대로).
    pub(crate) fn drag_text(&self) -> Option<String> {
        let d = self.drag.as_ref().filter(|d| d.active)?;
        if self.shift {
            if let Some(f) = self.full_name_of(d.node) {
                return Some(f);
            }
        }
        let name = self.name_of(d.node)?;
        let ident = copy_name_of(&self.full(d.node)).is_some();
        Some(match (self.dialect, ident) {
            (Some(dl), true) => crate::identq::quote(dl, &name, self.quote_always),
            _ => name,
        })
    }

    pub(crate) fn set_gen_opts(&mut self, opts: GenOpts) {
        self.gen_opts = opts;
    }

    pub(crate) fn set_schema_opts(&mut self, opts: SchemaOpts) {
        self.schema_opts = opts;
    }

    /// 스키마 목록을 조용히 다시(설정 변경 · 읽어 둔 루트만).
    pub(crate) fn reload_schemas(&mut self) {
        if self.nodes[0].state == LoadState::Loaded && !self.offline {
            self.soft_refresh(0);
        }
    }

    pub(crate) fn set_users(&mut self, users: Vec<String>) {
        self.users = users;
    }

    /// ★ 전용 세션 탭 제목(사용자 10-12 · 설계 A) — 바뀌면 행 라벨 캐시를 새로.
    pub(crate) fn set_private_tabs(&mut self, tabs: Vec<String>) {
        if self.private_tabs != tabs {
            self.private_tabs = tabs;
            self.rows_cache = self.screen_rows();
        }
    }

    /// ★ D-117: 이 연결을 쓰는 탭 수 — 바뀌면 행 라벨 캐시를 새로.
    pub(crate) fn set_tab_count(&mut self, n: usize) {
        if self.tab_count != n {
            self.tab_count = n;
            self.rows_cache = self.screen_rows();
        }
    }

    pub(crate) fn private_count(&self) -> usize {
        self.private_tabs.len()
    }

    pub(crate) fn bound_user(&self) -> String {
        self.conn_user.clone()
    }

    /// ★ 수집 계정(T-264 S1 · 96 §6): 이 저장소를 **한 계정만** 읽었으면 그 계정(= 지금 메타 세션의 계정) · 자격 재결합으로
    /// 둘 이상이 읽어 넣었으면 None(누구의 눈인지 말할 수 없다 → 다른 스키마의 객체는 누구에게도 "확인됨"이 아니다).
    /// 종전 = 칸을 처음 만든 연결의 계정(칸 열쇠) — 재결합 뒤에도 옛 계정으로 남아, 그 계정이 돌아오면 다른 계정이 읽은 객체가
    /// 자기가 읽은 것으로 판정됐다.
    /// 이 저장소를 읽은 것이 **그 연결의 계정 하나뿐**인가(T-264 · 계정 + 역할 · 계정 이름이 빈 접속도 같은 접속이면 참) —
    /// 거짓이면 그 연결에게 이 저장소는 남이 읽은 것이다(현재 스키마 · PUBLIC 밖의 객체 = 미확인).
    pub(crate) fn sole_reader_is(&self, spec: &ConnectSpec) -> bool {
        self.meta_users.len() == 1 && self.meta_users[0] == meta_user_key(spec)
    }

    pub(crate) fn collector(&self) -> Option<String> {
        (self.meta_users.len() == 1 && !self.conn_user.is_empty()).then(|| self.conn_user.clone())
    }

    /// ★ 자격만 바꾸는 재접속(docs/54 §10): 메타 세션을 지금 붙어 있는 다른 연결의 자격으로 다시 연다 — 트리·메타 저장소는 그대로.
    /// 진행 중이던 요청은 세대가 바뀌어 버려지므로 읽는 중이던 노드는 `Idle`로(다시 펼치면 읽는다).
    pub(crate) fn rebind(&mut self, spec: &ConnectSpec) {
        self.gen += 1;
        self.node_reqs = 0;
        self.db_epoch = 0;
        // 다른 계정의 눈으로 본 보관분은 쓰지 않는다 · 재결합 뒤 `Opened` 가 현재 DB 를 접속 DB 로 되돌려도 저장소는 옮긴 DB 것(T-275 D3).
        self.db_park.clear();
        self.meta_tainted = true;
        self.detail_cache.clear();
        self.pending_cols.clear();
        self.missing_cols.clear();
        self.rebinding = true;
        self.offline = false;
        self.suspended = false;
        self.one_time = false;
        self.last_used = Instant::now();
        self.conn_desc = spec.redacted();
        self.conn_user = spec.user.clone().unwrap_or_default();
        let who = meta_user_key(spec);
        if !self.meta_users.contains(&who) {
            self.meta_users.push(who);
        }
        for n in &mut self.nodes {
            if n.state == LoadState::Loading {
                n.state = LoadState::Idle;
            }
        }
        self.soft.clear();
        self.soft_again.clear();
        self.size_want.clear();
        self.soft_redo.clear();
        // 옛 세대의 폴더 완성은 답이 버려진다 — 대기를 비워야 새 세대에서 다시 돈다.
        self.completing = None;
        self.complete_q.clear();
        self.loading_since.clear();
        self.source_abandon();
        let _ = self.tx.send(Req::Open {
            gen: self.gen,
            spec: spec.clone(),
            once: false,
        });
        let _ = self.tx_bg.send(Req::Prepare {
            gen: self.gen,
            spec: spec.clone(),
        });
    }

    /// 자체 시험(86): `row`번째 보이는 행을 선택한다(클릭과 같은 결과 · 펼치지 않음).
    pub(crate) fn capture_select(&mut self, row: usize) -> bool {
        let rows = self.visible_rows();
        let Some(&i) = rows.get(row) else {
            return false;
        };
        self.selected = Some(i);
        true
    }

    /// ★ 객체 상세 패널의 대상(86): 선택 노드 → 객체/컬럼(주인 포함)/잎(주인·하위 폴더 포함)/스키마.
    pub(crate) fn selected_target(&self) -> Option<DetailTarget> {
        let i = self.selected?;
        self.nodes.get(i)?;
        match &self.full(i) {
            NodeKind::Object(o) => Some(DetailTarget::Object(o.clone())),
            NodeKind::Schema(s) => Some(DetailTarget::Schema(s.clone())),
            NodeKind::Column(c) => {
                let mut cur = self.parent_of(i);
                while let Some(p) = cur {
                    match &self.full(p) {
                        NodeKind::Object(o) => {
                            return Some(DetailTarget::Column {
                                owner: o.clone(),
                                col: c.clone(),
                            })
                        }
                        NodeKind::Sub { owner, .. } => {
                            return Some(DetailTarget::Column {
                                owner: (**owner).clone(),
                                col: c.clone(),
                            })
                        }
                        _ => cur = self.parent_of(p),
                    }
                }
                None
            }
            NodeKind::Item(it) => {
                let p = self.parent_of(i)?;
                match &self.full(p) {
                    NodeKind::Sub { owner, sub } => Some(DetailTarget::Item {
                        owner: (**owner).clone(),
                        sub: *sub,
                        item: it.clone(),
                    }),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// ★ 스키마의 종류별 객체 수(86 §3 · 서버 왕복 0): 메타 저장소에 목록이 있는 종류만(L1 이름 층 포함) · (종류, 개수).
    pub(crate) fn schema_kind_counts(&self, schema: &str) -> Vec<(ObjectKind, usize)> {
        let Some(d) = self.dialect else {
            return Vec::new();
        };
        let Some(sc) = self.meta.names.find(schema) else {
            return Vec::new();
        };
        let snap = self.meta.snapshot();
        nsql_catalog::kinds_for_server(d, &self.server_info.version)
            .iter()
            .filter_map(|&k| match snap.coverage(sc, k) {
                nsql_run::meta::Coverage::Loaded { n, .. }
                | nsql_run::meta::Coverage::Stale { n, .. }
                | nsql_run::meta::Coverage::Names { n, .. } => Some((k, n)),
                _ => None,
            })
            .collect()
    }

    /// 테이블·컬럼 코멘트 요청(86 §4 · 급한 세션 · 테이블 단위 1~2 질의 · 값 그대로).
    pub(crate) fn request_comments(&mut self, owner: ObjectInfo) {
        if self.dialect.is_none() || self.offline {
            return;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        let _ = self.tx.send(Req::Comments {
            gen: self.gen,
            owner,
        });
    }

    /// 객체 상세 요청(86 · L3 = 즉시 · 급한 세션).
    pub(crate) fn request_details(&mut self, owner: ObjectInfo, col: Option<ColumnInfo>) {
        if self.dialect.is_none() || self.offline {
            return;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        let _ = self.tx.send(Req::Details {
            gen: self.gen,
            owner,
            col,
            opts: self.gen_opts,
        });
    }

    /// 관계 목록이 새로 왔다 → 그 스키마에서 기다리던 컬럼 요청을 다시(이제는 객체가 있다 · 없으면 `missing_cols`가 되묻지 않게 막는다).
    fn retry_pending_cols(&mut self, schema: &str) {
        let mine: Vec<(String, String, bool)> = {
            let (a, b): (Vec<_>, Vec<_>) = self
                .pending_cols
                .drain(..)
                .partition(|(sc, _, _)| sc.eq_ignore_ascii_case(schema));
            self.pending_cols = b;
            a
        };
        for (sc, table, urgent) in mine {
            if self
                .meta
                .snapshot()
                .lookup(&self.meta.names, Some(&sc), &table)
                .is_some()
            {
                self.request_columns(Some(&sc), &table, urgent);
            }
        }
    }

    /// 캐시된 상세(있으면 즉시 표시용 사본 · `true` = 새로 고침 범위였거나 TTL이 지나 **다시 읽어 교체**해야 한다).
    pub(crate) fn cached_details(&mut self, key: &str) -> Option<(Vec<DetailSection>, bool)> {
        let ttl = self.index_cfg.detail_ttl_secs.max(1);
        let (v, stale) = self.detail_cache.get(key, Self::now_secs(), ttl)?;
        Some((v.clone(), stale))
    }

    /// 새로 고침 범위 전파: 스키마(`name` 없음) 또는 객체 하나의 상세를 무효화(다음 클릭에 다시 읽는다).
    fn invalidate_details(&mut self, schema: Option<&str>, name: Option<&str>) {
        self.detail_cache.invalidate(schema, name);
        self.detail_invalidated
            .push((schema.map(str::to_string), name.map(str::to_string)));
        // ★ 코멘트도 같은 범위로 잊는다(10-21 · 사용자 "메타를 전체 갱신하는 방법이 없다 · 변경된 내용 다시 캐시"): 메타 지도·객체 코멘트
        //   → 스키마/전체 범위면 설명 검색 사본도 비우고, 관계 폴더를 읽어 둔 스키마는 워머 큐에 다시(완료 표시가 걷혀 `enqueue`가 받는다) ·
        //   테이블 단위(DDL `COMMENT ON` · 객체 새로 고침)는 다음 조회(상세 패널·Ctrl 링크 선적재)가 그 테이블만 다시 읽는다 = 지연.
        //   들어오는 길 = 계층형 새로 고침(F5·우클릭) · 메타 새로 고침(`refresh_meta` · Ctrl+Shift+R) · DDL 반영(`apply_ddl`).
        let forgot = self.meta.forget_comments(schema, name);
        if name.is_none() {
            let same = |k: &str| schema.is_none_or(|s| unit_parts(k).0.eq_ignore_ascii_case(s));
            self.desc_comments.retain(|k, _| !same(k));
            self.desc_comments_done.retain(|k| !same(k));
            let scs: Vec<String> = {
                let snap = self.meta.snapshot();
                let mut v: Vec<String> = snap
                    .buckets
                    .iter()
                    .filter(|((sc, k), b)| {
                        k.is_relation()
                            && matches!(
                                b.coverage,
                                nsql_run::meta::Coverage::Loaded { .. }
                                    | nsql_run::meta::Coverage::Stale { .. }
                            )
                            && schema
                                .is_none_or(|s| self.meta.names.get(*sc).eq_ignore_ascii_case(s))
                    })
                    .map(|((sc, _), _)| self.meta.names.get(*sc).to_string())
                    .collect();
                v.sort();
                v.dedup();
                v
            };
            for sc in scs {
                self.enqueue_schema_comments(&sc);
            }
            if forgot > 0 && std::env::var_os("NSQL_TRACE_META").is_some() {
                eprintln!(
                    "[meta] comments forgotten: schema {} · {forgot} schema map(s) · warm queue {}",
                    schema.unwrap_or("*"),
                    self.comment_q.len()
                );
            }
        }
    }

    /// 호스트가 가져가는 무효화 범위(1회성) — 상세 패널의 테이블 코멘트 캐시를 같은 범위로 버리게.
    pub(crate) fn take_detail_invalidations(&mut self) -> Vec<(Option<String>, Option<String>)> {
        std::mem::take(&mut self.detail_invalidated)
    }

    /// 노드 기준 무효화(수동 새로 고침) — 루트 = 전부 · 스키마/폴더 = 그 스키마 · 객체/하위/컬럼 = 그 객체.
    fn invalidate_details_at(&mut self, i: usize) {
        let mut cur = Some(i);
        while let Some(n) = cur {
            match &self.full(n) {
                NodeKind::Root => {
                    self.invalidate_details(None, None);
                    return;
                }
                NodeKind::Schema(sc) | NodeKind::Folder { schema: sc, .. } => {
                    let sc = sc.clone();
                    self.invalidate_details(Some(&sc), None);
                    return;
                }
                NodeKind::Object(o) => {
                    let (sc, nm) = (o.schema.clone(), o.name.clone());
                    self.invalidate_details(Some(&sc), Some(&nm));
                    return;
                }
                NodeKind::Sub { owner, .. } => {
                    let (sc, nm) = (owner.schema.clone(), owner.name.clone());
                    self.invalidate_details(Some(&sc), Some(&nm));
                    return;
                }
                _ => cur = self.parent_of(n),
            }
        }
    }

    /// 상세 캐시 회수(85 §4 · 유휴 30초 틱): TTL 지난 미사용 항목 제거 · 개수 상한(`meta.detail_max`)은 오래된 것부터.
    fn reclaim_details(&mut self) -> usize {
        let c = self.index_cfg;
        self.detail_cache.reclaim(
            Self::now_secs(),
            c.detail_ttl_secs.max(1),
            c.detail_max.max(1),
        )
    }

    /// 객체 찾기 창에서 소스 탭 열기(탐색기 메뉴 "소스 열기"와 한 길).
    pub(crate) fn open_source_of(&mut self, o: &ObjectInfo) {
        if o.kind == ObjectKind::Package {
            self.open_source(o);
        } else {
            self.open_source_kind(o, o.kind, format!("{}.sql", o.name), 0);
        }
    }

    /// ★ O-1 `server` 시점(11-10): 열린 탭 출처의 소스를 **다시** 받는다(패키지 본문은 종류만 `PackageBody` · 제목은 응답 가로채기라 안 쓰임).
    pub(crate) fn reload_source_of(&mut self, o: &ObjectInfo, kind: ObjectKind) {
        self.open_source_kind(o, kind, format!("{}.sql", o.name), 0);
    }

    /// ★ 표식이 달린 소스 요청(T-513): 응답이 탭으로 열리지 않고 `OpenSql { token }`으로 호스트에 돌아간다. 호스트는
    /// [`Explorer::source_ready`]일 때만 부른다(진행 중·대기 중이면 최신 의도 칸으로 밀려 표식을 잃는다) — 그래도 못 보내면
    /// (오프라인 · 진행 중) `false`.
    pub(crate) fn reload_source_tok(
        &mut self,
        o: &ObjectInfo,
        kind: ObjectKind,
        token: u64,
    ) -> bool {
        if !self.source_ready() {
            return false;
        }
        self.open_source_kind(o, kind, format!("{}.sql", o.name), token);
        true
    }

    /// 진행 중인 소스 요청을 버린다(끊김 · 재결합 · 오프라인 전환) — 표식이 달려 있었으면 호스트에 알린다(T-513).
    fn source_abandon(&mut self) {
        self.source_pending = false;
        self.source_since = None;
        let token = std::mem::take(&mut self.source_token);
        if token != 0 {
            self.actions.push(ExplorerAction::SourceError(token));
        }
    }

    /// 객체 찾기 창에서 SELECT 생성(탐색기 Generate SQL ▸ SELECT와 한 길).
    pub(crate) fn gen_select_of(&mut self, o: &ObjectInfo) {
        self.gen_sql(GenSpec {
            owner: o.clone(),
            what: nsql_catalog::GenWhat::Select,
            sub: None,
            sub_extra: String::new(),
            opts: self.gen_opts,
        });
    }

    pub(crate) fn gen_sql(&mut self, spec: GenSpec) {
        if self.offline {
            self.actions
                .push(ExplorerAction::Status(t(Msg::ExpNotConnected).to_string()));
            return;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        self.actions.push(ExplorerAction::Status(tf(
            Msg::StGenerating,
            &[&spec.title()],
        )));
        let _ = self.tx.send(Req::GenSql {
            gen: self.gen,
            spec,
        });
    }

    /// ★ 사용자의 소스 열기(T-514): 바로 요청하지 않고 호스트에 묻는다 — 이미 열린 객체면 그 탭으로 · 아니면 호스트가
    /// [`Explorer::request_source`]로 되돌려 보낸다. 오프라인이면 종전 길 그대로(안내만).
    fn want_source(&mut self, o: &ObjectInfo, kind: ObjectKind) {
        let title = if kind == ObjectKind::PackageBody {
            format!("{}.body.sql", o.name)
        } else {
            format!("{}.sql", o.name)
        };
        if self.offline {
            self.open_source_kind(o, kind, title, 0);
            return;
        }
        self.actions.push(ExplorerAction::WantSource {
            o: o.clone(),
            kind,
            title,
            server: None,
        });
    }

    /// 호스트가 되돌려 보낸 소스 요청(T-514 · 열린 탭이 없을 때) — 보통 열기와 한 길.
    pub(crate) fn request_source(&mut self, o: &ObjectInfo, kind: ObjectKind, title: String) {
        self.open_source_kind(o, kind, title, 0);
    }

    /// 소스 열기(스펙) — 패키지 **본문**(사용자 09-26 · `CREATE OR REPLACE PACKAGE BODY …`를 새 탭에 · 고쳐서 실행하면 컴파일)은
    /// `want_source(o, PackageBody)`(같은 길 · 종류만 다르다).
    fn open_source(&mut self, o: &ObjectInfo) {
        self.open_source_kind(o, o.kind, format!("{}.sql", o.name), 0);
    }

    fn open_source_kind(&mut self, o: &ObjectInfo, kind: ObjectKind, title: String, token: u64) {
        if self.offline {
            self.actions
                .push(ExplorerAction::Status(t(Msg::ExpNotConnected).to_string()));
            return;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        let want_db = if o.db.is_empty() {
            self.current_db().unwrap_or_default().to_string()
        } else {
            o.db.clone()
        };
        if self.source_pending {
            // 진행 중이면 **최신 요청만** 기억(앞서 쌓인 것은 버림 · 99 LatestIntent 사상) → 응답이 오면 `drain` 끝에서 발행.
            //   단 진행 중인 것과 **같은 객체**면 중복(같은 응답이 올 것) — 넣지 않는다(10-16 ↓ 연타 1행 결함).
            //   ★ 같은 객체 = 이름 **+ 서명**(PG 오버로드는 이름이 같고 `extra`가 다르다 · 11-06).
            //   ★ 표식이 달린 요청(히스토리의 서버 본 다시 받기 · T-513)이 진행 중일 때는 중복으로 보지 않는다 — 그 답은
            //   히스토리로만 가고 탭을 열지 않는다(같은 이름이어도 이 열기는 대기 칸에 넣어 그 뒤에 따로 보낸다 · 검토 11-23).
            if self.source_token == 0
                && self.source_name.eq_ignore_ascii_case(&o.name)
                && self.source_extra == o.extra
                && self.source_db.eq_ignore_ascii_case(&want_db)
            {
                self.source_queued = None;
            } else {
                self.source_queued = Some((o.clone(), kind, title));
            }
            return;
        }
        self.source_pending = true;
        self.source_since = Some(Instant::now());
        self.source_token = token;
        self.source_name = o.name.clone();
        self.source_extra = o.extra.clone();
        self.source_db.clone_from(&want_db);
        let name = if o.kind == ObjectKind::Function || o.kind == ObjectKind::Procedure {
            // PG 오버로드 — 서명 포함 이름으로(`SETOF ` 접두 = 반환 집합 표시일 뿐 서명이 아니다 → 뗀다 · tree.rs와 같게 · 11-06
            //   — 종전엔 `f(SETOF a integer)::regprocedure`로 가 변환 오류).
            if self.dialect == Some(Dialect::Postgres) && !o.extra.is_empty() {
                format!("{}({})", o.name, o.extra.trim_start_matches("SETOF "))
            } else {
                o.name.clone()
            }
        } else {
            o.name.clone()
        };
        self.actions.push(ExplorerAction::Status(tf(
            Msg::ExpLoadingSource,
            &[&o.name],
        )));
        let _ = self.tx.send(Req::Source {
            gen: self.gen,
            schema: o.schema.clone(),
            kind,
            name,
            title,
            origin: ObjectOrigin {
                schema: o.schema.clone(),
                name: o.name.clone(),
                kind,
                db: want_db,
                server: None,
            },
            qualify: self.source_qualify,
            // 소스 탭의 작업 단위 = 객체의 DB(SQL Server/MySQL) 또는 스키마(Oracle · 사용자 10-08 "오라클도").
            db: self.unit_for(o),
            token,
        });
    }

    fn visible_rows(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            if self.filter_keep.as_ref().is_some_and(|k| !k.contains(&i)) {
                continue;
            }
            out.push(i);
            let n = &self.nodes[i];
            if n.expanded {
                for &c in n.children.iter().rev() {
                    stack.push(c);
                }
            }
        }
        out
    }

    /// ★ 검색창 필터(docs/28 §7 · 사용자 09-25 "노드 자체 일치 · 자식 일치 두 조건으로 미일치와 그 부모를 모두 제거 · 최소 레벨은
    /// 유지"): 판정기를 보관하고 거른다(비면 해제). 남는 노드 = ① 라벨 일치 ② 일치 자손이 있음(조상) ③ 일치 노드의 자손(펼치면 그
    /// 안은 전부) — 그 밖(미일치 · 아직 안 읽은 폴더 포함)은 전부 숨긴다. **최소 표시 레벨 = 루트(연결 행)**(서버 헤더는
    /// `ExplorerSet`이 늘 그린다 · 일치 0이면 헤더에 "일치 0"). 일치 자손을 품은 읽어 둔 노드는 펼친다.
    pub(crate) fn apply_filter(&mut self, m: Option<crate::filterbar::Matcher>) {
        let t0 = Instant::now();
        self.filter = m.filter(|m| !m.is_empty());
        self.filter_rev += 1;
        self.hits_capped = false;
        self.hits_wait = None;
        if self.filter.is_some() {
            // ★ 84 §1 세 단계: ① 선별(인덱스 · 스키마 순차) → ② 일치를 부분 노드로 즉시 → ③ 그 폴더들을 순차 완성.
            //   판정은 스레드가(85 §6 · `Req::Search` → `Resp::Hits`) — UI는 일치만 받아 노드로 올린다.
            self.ensure_index();
            self.send_search();
            self.enqueue_desc_comments();
        } else {
            // 검색이 끝나면 완성 큐·인덱스 읽기는 멈춘다(미사용 즉시 회수 · 진행 중인 하나는 응답을 그대로 받는다).
            self.complete_q.clear();
            self.index_q.clear();
            let _ = self.tx_bg.send(Req::SearchStop { gen: self.gen });
        }
        let t1 = Instant::now();
        self.refilter();
        let t2 = Instant::now();
        self.pump_complete();
        let ms = t0.elapsed().as_millis();
        if ms >= 20 {
            eprintln!(
                "[explorer] apply_filter {ms} ms (prepare {} · refilter {} · nodes {})",
                (t1 - t0).as_millis(),
                (t2 - t1).as_millis(),
                self.nodes.len()
            );
        }
    }

    pub(crate) fn set_index_cfg(&mut self, c: IndexCfg) {
        if self.index_cfg == c {
            return;
        }
        // ★ 설명 포함 토글만 바뀐 경우(10-15) = 인덱스는 그대로(읽은 이름을 버리지 않는다) · 검색어가 있으면 같은 글을 설명까지/이름만으로
        //   다시 판정(스레드 재전송 = 이미 있는 자식은 `materialize_hits`가 거른다 · 트리 = `refilter`).
        let only_desc = IndexCfg {
            search_desc: c.search_desc,
            scope_current: c.scope_current,
            ..self.index_cfg
        } == c;
        self.index_cfg = c;
        if !only_desc {
            self.index_invalidate();
        } else if self.filter.is_some() {
            // 범위가 넓어졌으면 새 단위를 읽어야 한다(현재 → 전체).
            self.ensure_index();
            self.send_search();
            self.enqueue_desc_comments();
            self.refilter();
            self.pump_complete();
        }
    }

    /// ★ 뒤에서 할 일이 남았는가(L1 스키마 남음 · L2 컬럼 큐 · 검색 완성) — 호스트가 빠른 타이머를 유지해 `prefetch_step`이 돌게(85 §2 · 09-25 결함:
    /// 유휴면 틱이 멈춰 L1이 진행되지 않았다).
    /// 저장소만 바뀐 응답(`ColumnsMeta`·`DictMeta`)이 있었는가 — 한 번 읽으면 비운다.
    pub(crate) fn take_meta_changed(&mut self) -> bool {
        std::mem::take(&mut self.meta_only_changed)
    }

    pub(crate) fn background_pending(&self) -> bool {
        if self.offline || self.dialect.is_none() || self.nodes[0].state != LoadState::Loaded {
            return false;
        }
        let c = self.index_cfg;
        let l1 = c.on
            && c.prefetch
            && (self.index_inflight.is_some()
                || self
                    .schema_names()
                    .iter()
                    .any(|s| !self.index_done.contains(s)));
        // ★ L2 컬럼·코멘트 워머는 여기서 뺀다(133차 Linux 10-20): 큐가 남아 있는 80 s 내내 호스트 빠른 타이머(≈30 ms)를 켜 두던 것이
        //   협업 B 측정의 유휴 CPU 25~30 ms/s(워머 끝나면 0)의 정체 — 워머 걸음은 `warm_idle_ms`(300) 간격이고 응답은 Wake로 오므로
        //   폴링이 필요 없다 → [`Self::background_wake_at`]가 **다음 걸음 시각**만 알려 주고 호스트는 그때 한 번 깬다.
        l1 || self.search_busy()
    }

    /// 다음 L2 걸음(컬럼·코멘트 워머)이 올 시각 — 큐가 있고 진행 중이 없을 때만 `warm_last + warm_idle_ms`(지났으면 `now`).
    /// 진행 중(응답 대기)·오프라인·끊김·빈 큐 = `None`(응답은 Wake로 오고, 그 뒤 다시 묻는다).
    pub(crate) fn background_wake_at(&self, now: Instant) -> Option<Instant> {
        if self.offline || self.broken_since.is_some() {
            return None;
        }
        let l2_due = !self.warm_q.is_empty() && self.warm_inflight.is_none();
        let cm_due = !self.comment_q.is_empty() && self.comment_inflight.is_none();
        if !(l2_due || cm_due) {
            return None;
        }
        let idle = Duration::from_millis(self.index_cfg.warm_idle_ms);
        Some(self.warm_last.map_or(now, |t| (t + idle).max(now)))
    }

    /// 진단 한 줄(기동 명령 `explorer.stat` · 09-25): 스키마 수 · L1 완료 수 · 진행 중 · 큐 · 완성 · 일치 · 검색 중.
    pub(crate) fn stat_line(&self) -> String {
        format!(
            "schemas={} l1_done={} inflight={:?} index_q={} completing={:?} complete_q={} hits={} busy={} warm_q={} warm_inflight={:?} offline={} root={:?} filter={} details={} desc={} comment_q={} comment_inflight={:?} desc_done={} db_epoch={} db_keep={} db_parked={} db_restored={} db_schemas_ms={} db_bucket_ms={} hits_capped={} index_failed={} index_err={}",
            self.schema_names().len(),
            self.index_done.len(),
            self.index_inflight,
            self.index_q.len(),
            self.completing,
            self.complete_q.len(),
            self.filter_hits,
            self.search_busy(),
            self.warm_q.len(),
            self.warm_inflight,
            self.offline,
            self.nodes[0].state,
            self.filter.is_some(),
            self.detail_cache.len(),
            self.index_cfg.search_desc,
            self.comment_q.len(),
            self.comment_inflight,
            self.desc_comments_done.len(),
            self.db_epoch,
            self.db_keep,
            self.db_park.len(),
            u8::from(self.db_trace.restored),
            self.db_trace
                .schemas_ms
                .map_or_else(|| "-".to_string(), |v| v.to_string()),
            self.db_trace
                .bucket_ms
                .map_or_else(|| "-".to_string(), |v| v.to_string()),
            u8::from(self.hits_capped()),
            self.index_errs.len(),
            // 마지막 칸 = 첫 오류(단위: 원문 · 줄바꿈은 공백으로) — 글에 공백이 있어 맨 끝에 둔다.
            self.index_errs.first().map_or_else(
                || "-".to_string(),
                |(k, e)| format!("{k}: {}", e.replace(['\r', '\n'], " "))
            )
        )
    }

    /// 검색이 아직 진행 중인가(인덱스 읽기·완성 큐 중 하나라도) — 필터 틀의 진행 표시용(84 §8).
    pub(crate) fn search_busy(&self) -> bool {
        self.filter.is_some()
            && (self.hits_waiting()
                || (!self.offline
                    && (self.index_inflight.is_some()
                || !self.index_q.is_empty()
                || self.completing.is_some()
                || !self.complete_q.is_empty()
                // 설명 포함(10-15) = 코멘트 읽기도 검색의 일부(진행 표시).
                || (self.index_cfg.search_desc
                    && (self.comment_inflight.is_some() || !self.comment_q.is_empty())))))
    }

    /// 보낸 검색의 답을 아직 못 받았는가(T-209 구멍 3 · 오프라인 칸도 같다 = 검색 전용 스레드가 답한다). 세대 · 검색어가 바뀌었으면
    /// 옛 기다림은 뜻이 없고, 스레드가 답하지 못하는 경우(요청을 버림 · 죽음)에 매달리지 않게 [`HITS_WAIT_MAX`] 뒤에는 접는다.
    fn hits_waiting(&self) -> bool {
        self.hits_wait.is_some_and(|(g, r, at)| {
            g == self.gen && r == self.filter_rev && at.elapsed() < HITS_WAIT_MAX
        })
    }

    /// 이름 인덱스를 읽지 못한 단위 수(헤더 안내용 · T-209 구멍 4).
    pub(crate) fn index_failed(&self) -> usize {
        self.index_errs.len()
    }

    /// 일치가 상한에서 잘렸는가(헤더 안내용 · T-209 구멍 5).
    pub(crate) fn hits_capped(&self) -> bool {
        self.filter.is_some() && self.hits_capped
    }

    /// 루트를 아직 읽지 못했는가(읽는 중 · 접속 오류) — 그런 칸의 일치 0 은 확정이 아니라 서버 헤더를 접지 않는다(T-209 구멍 3 ·
    /// 접으면 오류 행이 가려진다). 접속한 적 없는 빈 칸 · 오프라인 칸(읽어 둔 트리가 전부)은 해당 없음.
    pub(crate) fn root_unread(&self) -> bool {
        !self.conn_desc.is_empty() && !self.offline && self.nodes[0].state != LoadState::Loaded
    }

    /// 인덱스가 상한에서 잘렸는가(헤더 안내용).
    pub(crate) fn index_truncated(&self) -> bool {
        self.index_truncated
    }

    /// 지금 인덱스가 읽고 있는 단위(스키마 · SSMS는 `DB.스키마`) — 헤더 "인덱싱 n/N (이름)"용(T-220 · 84 §11) · 진행 중이 아니면 None.
    pub(crate) fn index_reading(&self) -> Option<&str> {
        self.index_progress()?;
        self.index_inflight.as_deref().filter(|s| !s.is_empty())
    }

    /// 인덱스 진행(읽은 스키마, 전체) — 헤더 "인덱싱 n/N"용 · 검색 중이 아니거나 다 읽었으면 None.
    pub(crate) fn index_progress(&self) -> Option<(usize, usize)> {
        if self.filter.is_none() || !self.index_cfg.on || self.offline {
            return None;
        }
        let total = self.index_units().len();
        let done = self.index_done.len().min(total);
        (done < total).then_some((done, total))
    }

    /// ★ 유휴 선적재 한 걸음(84 §7 · 호스트가 주기적으로 부른다): 검색이 없고 · 인덱스가 켜져 있고 · 온라인이며 · 마지막 응답 뒤 `idle_ms`가 지났으면
    /// 아직 없는 스키마 하나를 **백그라운드 메타 세션**으로 읽는다(사용자 클릭 세션을 막지 않는다). 다 읽으면 트래픽 0.
    pub(crate) fn prefetch_step(&mut self, now: Instant) -> bool {
        // 감시(09-25 "검색이 끝나지 않는다"): 검색 중이면 큐를 매 틱 한 번 더 민다 — 응답 경로가 어떤 이유로 끊겨도 멈추지 않게(비용 0).
        if self.filter.is_some() {
            self.pump_index();
            self.pump_complete();
        }
        let l1 = self.l1_step(now);
        let l2 = self.warm_step(now);
        l1 || l2
    }

    /// L1 완성 여부(스키마 전부 들어갔는가).
    fn l1_complete(&self) -> bool {
        let names = self.schema_names();
        !names.is_empty() && names.iter().all(|s| self.index_done.contains(s))
    }

    /// ★ L2 워머 준비(85 §3): L1이 끝나면 현재 스키마의 관계 목록(상태 포함)을 승격하고 사전을 읽는다 — 컬럼 큐는 그 응답에서 채운다.
    fn arm_warm(&mut self) {
        if self.offline || !self.preload {
            return;
        }
        if let Some(cur) = self.server_schema.clone() {
            self.request_objects(&cur);
            // ★ 현재 스키마 코멘트도 여기서 큐에(10-21 · 134차 협업 V1 관찰 = 기동 뒤 폴더를 펼치기 전엔 코멘트 워머가 한 번도 안 돌아
            //   Ctrl 링크 카드·완성 카드가 상세(L3) 왕복에 기댔다): 종전 = 관계 **폴더를 읽었을 때만**(`Resp::Objects`). 비용 = 질의 2 ·
            //   스위치 = `meta.warm_comments` · 간격 = `warm_idle_ms` · 이미 읽었으면 0(`enqueue`가 거른다).
            self.enqueue_schema_comments(&cur);
        }
        self.request_objects(nsql_catalog::DICT_SCHEMA);
    }

    /// 현재 스키마 `kind` 관계 가운데 컬럼이 없는 것을 큐에(상한 `warm_columns_max` · 이름순 = 목록 순).
    fn enqueue_warm_columns(&mut self, schema: &str, kind: ObjectKind) {
        let cap = self.index_cfg.warm_columns_max;
        if cap == 0 {
            return;
        }
        let snap = self.meta.snapshot();
        let Some(sc) = self.meta.names.find(schema) else {
            return;
        };
        for h in snap.prefix(&self.meta.names, sc, kind, "", usize::MAX) {
            if self.warm_sent + self.warm_q.len() >= cap {
                break;
            }
            if matches!(snap.columns(h.id), nsql_run::meta::ColState::Unknown)
                && !self.warm_q.contains(&h.id)
            {
                self.warm_q.push_back(h.id);
            }
        }
    }

    /// ★ 설명 포함 검색(10-15): 필터가 살아 있고 `search_desc`면 트리의 **모든 스키마** 코멘트를 큐에(`meta.warm_comments` 무관 · 이미 읽었거나
    ///   대기 중이면 0) — 한 번에 하나씩 백그라운드 세션으로(`comment_step`) · 응답은 스레드가 설명 일치를 바로 보낸다(`Resp::Hits`).
    ///   `desc_comments_done` = 이 칸이 받은 응답(메타가 그 스키마를 모르면 `has_schema_comments`가 영영 거짓이라 따로 센다).
    fn enqueue_desc_comments(&mut self) {
        if !self.index_cfg.search_desc || self.filter.is_none() || self.offline {
            return;
        }
        for sc in self.index_units() {
            if self.desc_comments_done.contains(&sc)
                || (unit_db(&sc).is_none() && self.meta.has_schema_comments(&sc))
                || self.comment_inflight.as_deref() == Some(sc.as_str())
                || self.comment_q.iter().any(|s| *s == sc)
            {
                continue;
            }
            self.comment_q.push_back(sc);
        }
    }

    /// ★ 설명 포함 검색(10-15 · 트리 쪽): 객체 노드의 설명(메타에 읽어 둔 스키마 코멘트 · 왕복 0)이 필터에 맞는가 — 관계 객체만(코멘트가 있는 종류).
    fn desc_matches(&self, m: &crate::filterbar::Matcher, i: usize) -> bool {
        let NodeKind::Object(o) = &self.full(i) else {
            return false;
        };
        // 열쇠 = 비SSMS `스키마`→이름 · SSMS `db:<DB>`(빈 db = 현재 DB)→`스키마.이름`(T-351).
        let (key, nk) = if self.ssms_mode() {
            let db = if o.db.is_empty() {
                self.current_db.clone().unwrap_or_default()
            } else {
                o.db.clone()
            };
            (
                format!("db:{db}"),
                format!("{}.{}", o.schema, o.name).to_lowercase(),
            )
        } else {
            (o.schema.clone(), o.name.to_lowercase())
        };
        let d = match self.desc_comments.get(&key).and_then(|m| m.get(&nk)) {
            Some(d) => d.clone(),
            None => match self.meta.comments_of(&o.schema, &o.name) {
                Some((Some(d), _)) => d,
                _ => return false,
            },
        };
        let kind = Self::kind_name(&self.nodes[i]);
        m.matches_facts(&crate::filterbar::NodeFacts {
            text: &d,
            kind: kind.as_deref(),
            size: None,
            fields: &[],
        })
    }

    /// 스키마 코멘트를 큐에(이미 읽었거나 대기 중이면 0 · `meta.warm_comments`).
    fn enqueue_schema_comments(&mut self, schema: &str) {
        if !self.index_cfg.warm_comments
            || self.meta.has_schema_comments(schema)
            || self.comment_inflight.as_deref() == Some(schema)
            || self.comment_q.iter().any(|s| s == schema)
        {
            return;
        }
        self.comment_q.push_back(schema.to_string());
    }

    /// 스키마 코멘트 한 걸음(86 §5): 진행 중 없고 간격이 지났으면 큐 앞 스키마를 백그라운드 세션으로.
    fn comment_step(&mut self, now: Instant) -> bool {
        if self.offline
            || self.broken_since.is_some()
            || self.comment_inflight.is_some()
            || self.comment_q.is_empty()
        {
            return false;
        }
        if self.warm_last.is_some_and(|t| {
            now.duration_since(t).as_millis() < u128::from(self.index_cfg.warm_idle_ms)
        }) {
            return false;
        }
        while let Some(sc) = self.comment_q.pop_front() {
            if unit_db(&sc).is_none() && self.meta.has_schema_comments(&sc) {
                continue;
            }
            self.comment_inflight = Some(sc.clone());
            let (schema, db) = unit_parts(&sc);
            let _ = self.tx_bg.send(Req::SchemaComments {
                gen: self.gen,
                schema,
                db,
            });
            return true;
        }
        false
    }

    /// 객체(관계)의 코멘트 그대로 — 메타에 스키마 코멘트가 있을 때만(86 §5 · 왕복 0).
    pub(crate) fn comments_of(&self, owner: &ObjectInfo) -> Option<nsql_run::meta::CommentsOf> {
        self.meta.comments_of(&owner.schema, &owner.name)
    }

    /// ★ 테이블 단위 코멘트(상세 패널 요청의 응답)를 메타에도(10-21) — hover 카드·완성 카드가 패널과 같은 설명을 본다.
    pub(crate) fn meta_set_object_comments(
        &mut self,
        owner: &ObjectInfo,
        table: Option<&str>,
        cols: &[(String, Option<String>)],
    ) {
        if owner.kind.is_relation() {
            self.meta
                .set_object_comments(&owner.schema, &owner.name, table, cols);
        }
    }

    /// L2 한 걸음: 간격이 지났고 진행 중이 없으면 큐 앞의 컬럼 하나를 백그라운드 세션으로.
    fn warm_step(&mut self, now: Instant) -> bool {
        if self.comment_step(now) {
            return true;
        }
        // 끊긴 끝점(docs/107 §4) = 배경 선적재 정지 · 복귀(`set_broken(None)`) 뒤 다음 틱에 재개 · 알림 없음.
        if self.offline
            || self.broken_since.is_some()
            || self.warm_inflight.is_some()
            || self.warm_q.is_empty()
        {
            return false;
        }
        if self.warm_last.is_some_and(|t| {
            now.duration_since(t).as_millis() < u128::from(self.index_cfg.warm_idle_ms)
        }) {
            return false;
        }
        while let Some(id) = self.warm_q.pop_front() {
            if !matches!(
                self.meta.snapshot().columns(id),
                nsql_run::meta::ColState::Unknown
            ) {
                continue;
            }
            self.warm_inflight = Some(id);
            self.warm_sent += 1;
            self.request_columns_for(id, false);
            return true;
        }
        false
    }

    /// ★ L3 회수(85 §4 · 호스트 유휴 틱): 상세 TTL/상한 · 현재 스키마 밖 컬럼 TTL. 반환 = (상세, 컬럼) 비운 수.
    pub(crate) fn reclaim_meta(&mut self) -> (usize, usize) {
        let c = self.index_cfg;
        let keep = self
            .server_schema
            .as_deref()
            .and_then(|s| self.meta.names.find(s));
        let _ = self.reclaim_details();
        self.meta.reclaim(
            Self::now_secs(),
            keep,
            c.detail_max,
            c.detail_ttl_secs,
            c.cols_ttl_secs,
        )
    }

    /// ★ T-123(219차): 적재된 L1 메타에서 객체 부가(`extra` · Oracle GTT = `TEMPORARY` · SQL Server 테이블 함수 코드) — 왕복 0 ·
    ///   스키마 없음 = 현재 스키마 규칙(`Snapshot::lookup`) · 이름이 없거나 아직 안 읽었으면 None(정직한 한계).
    /// ★ AI 도구 `search_objects`(docs/110 · 11-11): 메타 스냅샷에서 이름 부분 일치(대소문자 무시) · 종류 필터 · 상한.
    /// ★ AI 도구 `search_objects`(검색 하네스 · docs/110 §15-17): 메모리 스냅샷만 · 점수 순(정확 > 접두 > 낱말 머리 > 부분 > 퍼지 ·
    ///   현재 스키마 +50) · 낱말 AND · `schema.name` · 종류/스키마 필터 · `in_columns`면 읽힌 컬럼 이름도(객체 점수보다 아래).
    ///   첫 줄 = 요약(적중/읽힌 객체/스키마/현재 스키마) · 행 = `schema.name<TAB>kind<TAB>status<TAB>cols=loaded(N)|-`.
    pub(crate) fn ai_search_objects(
        &self,
        query: &str,
        kind: &str,
        schema: &str,
        in_columns: bool,
        limit: usize,
    ) -> Vec<String> {
        use crate::ai::search::{name_score, parse_query, words_score};
        let snap = self.meta.snapshot();
        let names = &self.meta.names;
        let (qschema, words) = parse_query(query);
        let schema_f = if schema.trim().is_empty() {
            qschema
        } else {
            Some(schema.trim().to_lowercase())
        };
        let k = kind.trim().to_lowercase();
        let cur = snap.current_schema;
        // ★ 한글 등 비ASCII 낱말이면 컬럼 **코멘트**도 늘 찾는다(11-14 메타 우선 하네스: 뜻은 코멘트에 있다 — `in_columns`는 컬럼
        //   이름까지 넓히는 스위치로 남는다).
        let col_comments_too = in_columns || words.iter().any(|w| !w.is_ascii());
        let mut hits: Vec<(i32, String)> = Vec::new();
        for (i, o) in snap.objs.iter().enumerate() {
            let kind_s = format!("{:?}", o.kind).to_lowercase();
            if !k.is_empty() && !kind_s.contains(&k) {
                continue;
            }
            if let Some(sf) = &schema_f {
                if names.lower(o.schema) != sf.as_str() {
                    continue;
                }
            }
            let bonus = if cur == Some(o.schema) { 50 } else { 0 };
            let cols = snap.cols.get(i);
            let cols_s = match cols {
                Some(nsql_run::meta::ColState::Loaded { cols, .. }) => {
                    format!("loaded({})", cols.len())
                }
                _ => "-".to_string(),
            };
            // ★ 코멘트(사용자 11-12 "TABLE - APPDB.DMS_I301090 - 기준정보 - 설비(워크센터)관리를 찾아야"): 이름은 코드라 뜻이 코멘트에 있다 —
            //   모든 낱말이 코멘트(소문자)에 있으면 이름 점수 아래(350)로 적중 · 행에 `comment=` 열.
            // ★ 코멘트 원천 = 편집기 인라인 설명과 같게(11-14): 객체 항목 → 스키마 코멘트 지도(`comment_of`) → 상세(L3) 순.
            let oid = nsql_run::meta::ObjId(i as u32);
            let comment_sym = snap
                .comment_of(names, oid)
                .or_else(|| match snap.detail(oid) {
                    nsql_run::meta::DetailState::Loaded { detail, .. } => detail.comment,
                    _ => None,
                });
            let comment_lower = comment_sym.map(|c| names.lower(c).to_string());
            let com_sc = comment_lower
                .as_deref()
                .filter(|c| !words.is_empty() && words.iter().all(|w| c.contains(w.as_str())))
                .map(|_| 350);
            let name_sc = words_score(&words, names.lower(o.name));
            if let Some(sc) = name_sc.max(com_sc) {
                let comment_s = comment_sym
                    .map(|c| names.get(c).chars().take(80).collect::<String>())
                    .unwrap_or_else(|| "-".into());
                hits.push((
                    sc + bonus,
                    format!(
                        "{}.{}\t{}\t{:?}\tcols={}\tcomment={}",
                        names.get(o.schema),
                        names.get(o.name),
                        kind_s,
                        o.status,
                        cols_s,
                        comment_s
                    ),
                ));
            }
            // 컬럼 코멘트(읽힌 것만 · 원천 셋 = 컬럼 항목 → 스키마 코멘트 → 상세): 낱말이 전부 들어 있으면 컬럼 행(250).
            if col_comments_too && !words.is_empty() {
                let mut seen: Vec<nsql_run::meta::Sym> = Vec::new();
                let mut pairs: Vec<(nsql_run::meta::Sym, nsql_run::meta::Sym)> = Vec::new();
                if let Some(nsql_run::meta::ColState::Loaded { cols, .. }) = cols {
                    for c in cols.iter() {
                        if let Some(cm) = c.comment {
                            seen.push(c.name);
                            pairs.push((c.name, cm));
                        }
                    }
                }
                if let Some(cc) = snap.col_comments.get(&oid) {
                    for (col, cm) in cc.iter() {
                        if let (Some(cm), false) = (cm, seen.contains(col)) {
                            seen.push(*col);
                            pairs.push((*col, *cm));
                        }
                    }
                }
                if let nsql_run::meta::DetailState::Loaded { detail, .. } = snap.detail(oid) {
                    for (col, cm) in detail.col_comments.iter() {
                        if !seen.contains(col) {
                            seen.push(*col);
                            pairs.push((*col, *cm));
                        }
                    }
                }
                for (col, cm) in pairs {
                    let low = names.lower(cm);
                    if words.iter().all(|w| low.contains(w.as_str())) {
                        hits.push((
                            250 + bonus,
                            format!(
                                "{}.{}.{}\tcolumn\tcomment={}\tof {}",
                                names.get(o.schema),
                                names.get(o.name),
                                names.get(col),
                                names.get(cm).chars().take(80).collect::<String>(),
                                kind_s
                            ),
                        ));
                    }
                }
            }
            if in_columns && !words.is_empty() {
                if let Some(nsql_run::meta::ColState::Loaded { cols, .. }) = cols {
                    for c in cols.iter() {
                        if let Some(sc) = words.iter().try_fold(0, |acc, w| {
                            name_score(w, names.lower(c.name)).map(|s| acc + s)
                        }) {
                            hits.push((
                                sc + bonus - 300,
                                format!(
                                    "{}.{}.{}\tcolumn\t{}\tof {}",
                                    names.get(o.schema),
                                    names.get(o.name),
                                    names.get(c.name),
                                    names.get(c.data_type),
                                    kind_s
                                ),
                            ));
                        }
                    }
                }
            }
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let total = hits.len();
        let mut out = Vec::with_capacity(limit + 1);
        // 코멘트를 읽어 둔 스키마(뜻으로 찾는 검색이 닿는 범위 — 모델이 "코멘트가 아직 없다"를 알 수 있게 · 11-14).
        let mut com: Vec<&str> = snap.comment_schemas.iter().map(|s| names.get(*s)).collect();
        com.sort_unstable();
        let com_s = if com.is_empty() {
            "none".to_string()
        } else {
            let shown: Vec<&str> = com.iter().take(6).copied().collect();
            let more = com.len().saturating_sub(shown.len());
            if more > 0 {
                format!("{} +{more}", shown.join(", "))
            } else {
                shown.join(", ")
            }
        };
        out.push(format!(
            "{total} hits (showing {}) · {} loaded objects in {} schemas · current schema {} · comments loaded for: {com_s}",
            total.min(limit),
            snap.objs.len(),
            snap.schemas.len(),
            cur.map(|s| names.get(s)).unwrap_or("-")
        ));
        out.extend(hits.into_iter().take(limit).map(|(_, l)| l));
        out
    }

    /// ★ AI 검색이 **뜻(코멘트)** 으로 못 찾았을 때(11-14): 그 스키마(빈 글 = 현재 스키마) 하나의 코멘트가 아직 없으면 적재를
    /// 건다(지연 로딩 = 필요한 것만 · 설정 `meta.warm_comments`를 따른다). 걸었거나 이미 도는 중이면 그 스키마 이름.
    pub(crate) fn ai_warm_comments(&mut self, schema: &str) -> Option<String> {
        let snap = self.meta.snapshot();
        let want = schema.trim();
        let name = if want.is_empty() {
            snap.current_schema
                .map(|s| self.meta.names.get(s).to_string())?
        } else {
            // 등재된 표기로(대소문자 무시).
            snap.schemas
                .iter()
                .map(|s| self.meta.names.get(*s))
                .find(|n| n.eq_ignore_ascii_case(want))
                .map(str::to_string)?
        };
        if self.meta.has_schema_comments(&name) {
            return None;
        }
        self.enqueue_schema_comments(&name);
        let queued = self.comment_inflight.as_deref() == Some(name.as_str())
            || self.comment_q.iter().any(|s| *s == name);
        queued.then_some(name)
    }

    /// ★ AI 도구 `meta_stats`: 스키마별 읽힌 객체 수(종류별) · 컬럼 읽힌 객체 수 — 모델이 사전 질의 전에 "앱이 아는 범위"를 안다.
    pub(crate) fn ai_meta_stats(&self) -> String {
        use std::collections::BTreeMap;
        let snap = self.meta.snapshot();
        let names = &self.meta.names;
        let mut per: BTreeMap<String, (BTreeMap<String, usize>, usize)> = BTreeMap::new();
        for (i, o) in snap.objs.iter().enumerate() {
            let e = per.entry(names.get(o.schema).to_string()).or_default();
            *e.0.entry(format!("{:?}", o.kind).to_lowercase())
                .or_default() += 1;
            if matches!(
                snap.cols.get(i),
                Some(nsql_run::meta::ColState::Loaded { .. })
            ) {
                e.1 += 1;
            }
        }
        let mut s = format!(
            "loaded objects={} schemas={} current_schema={}\n",
            snap.objs.len(),
            snap.schemas.len(),
            snap.current_schema.map(|x| names.get(x)).unwrap_or("-")
        );
        for (schema, (kinds, with_cols)) in &per {
            let ks: Vec<String> = kinds.iter().map(|(k, n)| format!("{k}={n}")).collect();
            s.push_str(&format!(
                "- {schema}: {} · columns loaded for {with_cols}\n",
                ks.join(" ")
            ));
        }
        if per.is_empty() {
            s.push_str("(nothing loaded — connect and expand the explorer, or run a query)\n");
        }
        s
    }

    /// 객체로 이동(reveal)이 아직 도는 중인가(펼치기·적재를 기다리는 단계 기계 · AI 도구 `reveal_object`의 완료 판정).
    pub(crate) fn reveal_pending(&self) -> bool {
        self.reveal.is_some()
    }

    /// ★ AI 도구 `describe_object`의 지연 적재(사용자 11-14 "메타에 컬럼이 있을 텐데 왜 `WHERE 1=0`으로 컬럼을 조회하나"):
    /// 탐색기는 **펼치거나 쓴 객체의 컬럼만** 읽어 둔다(지연 로딩) — 아직 안 읽은 객체를 물으면 종전에는 "not loaded"만 답해
    /// 어시스턴트가 빈 조회로 컬럼을 알아냈다. 이제 그 객체 하나의 컬럼·상세 적재를 건다.
    /// `None` = 객체 없음 · `Some(true)` = 지금 답할 수 있다(이미 읽음 · 적재를 걸 수 없음) · `Some(false)` = 적재 중(기다린다).
    pub(crate) fn ai_ensure_columns(&mut self, schema: Option<&str>, name: &str) -> Option<bool> {
        use nsql_run::meta::ColState;
        let snap = self.meta.snapshot();
        let id = snap.lookup(&self.meta.names, schema, name).or_else(|| {
            snap.lookup_any_schema(&self.meta.names, name)
                .into_iter()
                .next()
        })?;
        if matches!(snap.columns(id), ColState::Loaded { .. }) {
            return Some(true);
        }
        self.request_detail(id);
        self.request_columns_by_id(id);
        let after = self.meta.snapshot();
        Some(!matches!(after.columns(id), ColState::Loading))
    }

    /// 그 객체의 컬럼 적재가 끝났는가(읽음 또는 오류 = 더 기다리지 않는다 · 객체가 사라졌어도 참).
    pub(crate) fn ai_columns_settled(&self, schema: Option<&str>, name: &str) -> bool {
        use nsql_run::meta::ColState;
        let snap = self.meta.snapshot();
        let id = snap.lookup(&self.meta.names, schema, name).or_else(|| {
            snap.lookup_any_schema(&self.meta.names, name)
                .into_iter()
                .next()
        });
        match id {
            Some(id) => !matches!(snap.columns(id), ColState::Loading | ColState::Unknown),
            None => true,
        }
    }

    /// ★ AI 도구 `describe_object`: 종류·상태·부가 + 탐색기에 이미 읽힌 컬럼(없으면 안내).
    pub(crate) fn ai_describe(&self, schema: Option<&str>, name: &str) -> Option<String> {
        let snap = self.meta.snapshot();
        let id = snap.lookup(&self.meta.names, schema, name).or_else(|| {
            snap.lookup_any_schema(&self.meta.names, name)
                .into_iter()
                .next()
        })?;
        let o = snap.objs.get(id.0 as usize)?;
        let mut s = format!(
            "{}.{}\nkind={:?}\nstatus={:?}\n",
            self.meta.names.get(o.schema),
            self.meta.names.get(o.name),
            o.kind,
            o.status
        );
        if let Some(x) = o.extra {
            s.push_str(&format!("extra={}\n", self.meta.names.get(x)));
        }
        let names = &self.meta.names;
        let detail = match snap.detail(id) {
            nsql_run::meta::DetailState::Loaded { detail, .. } => Some(detail),
            _ => None,
        };
        // 테이블 코멘트 = 편집기 인라인 설명과 같은 원천(객체 항목 → 스키마 코멘트 → 상세 · 11-14).
        let table_comment = snap
            .comment_of(names, id)
            .or_else(|| detail.as_ref().and_then(|d| d.comment));
        if let Some(c) = table_comment {
            s.push_str(&format!("comment={}\n", names.get(c)));
        }
        match snap.cols.get(id.0 as usize) {
            Some(nsql_run::meta::ColState::Loaded { cols, .. }) => {
                // ★ 컬럼 코멘트도 함께(11-14 메타 우선 하네스: 종전에는 없어서 어시스턴트가 ALL_COL_COMMENTS를 SQL로 물었다) —
                //   컬럼 항목 → 스키마 코멘트 → 상세 순 · 줄 끝 `-- 코멘트`.
                s.push_str("columns (name, type, nullability, key, -- comment):\n");
                let cc = snap.col_comments.get(&id);
                for c in cols.iter() {
                    let comment = c
                        .comment
                        .or_else(|| {
                            cc.and_then(|v| {
                                v.iter().find(|(n, _)| *n == c.name).and_then(|(_, m)| *m)
                            })
                        })
                        .or_else(|| {
                            detail.as_ref().and_then(|d| {
                                d.col_comments
                                    .iter()
                                    .find(|(n, _)| *n == c.name)
                                    .map(|(_, m)| *m)
                            })
                        });
                    s.push_str(&format!(
                        "  {}\t{}\t{}{}{}\n",
                        names.get(c.name),
                        names.get(c.data_type),
                        match c.nullable {
                            Some(true) => "NULL",
                            Some(false) => "NOT NULL",
                            None => "",
                        },
                        if c.key & 1 != 0 { "\tPK" } else { "" },
                        comment
                            .map(|m| format!("\t-- {}", names.get(m)))
                            .unwrap_or_default()
                    ));
                }
            }
            _ => s.push_str(
                "columns: not loaded yet (expand the object in the explorer, or run a query)\n",
            ),
        }
        Some(s)
    }

    /// ★ AI 도구 `object_source`: 스냅샷의 객체 → `ObjectInfo`(소스 열기용).
    pub(crate) fn ai_object_info(&self, schema: Option<&str>, name: &str) -> Option<ObjectInfo> {
        let snap = self.meta.snapshot();
        let id = snap.lookup(&self.meta.names, schema, name).or_else(|| {
            snap.lookup_any_schema(&self.meta.names, name)
                .into_iter()
                .next()
        })?;
        let o = snap.objs.get(id.0 as usize)?;
        Some(ObjectInfo {
            db: String::new(),
            schema: self.meta.names.get(o.schema).to_string(),
            name: self.meta.names.get(o.name).to_string(),
            kind: o.kind,
            status: format!("{:?}", o.status),
            modified: String::new(),
            extra: o
                .extra
                .map(|x| self.meta.names.get(x).to_string())
                .unwrap_or_default(),
        })
    }

    pub(crate) fn object_extra(&self, schema: Option<&str>, name: &str) -> Option<String> {
        let snap = self.meta.snapshot();
        let id = snap.lookup(&self.meta.names, schema, name)?;
        let x = snap.objs.get(id.0 as usize)?.extra?;
        Some(self.meta.names.get(x).to_string())
    }

    /// L1 한 걸음(85 §2): 접속 직후부터 스키마 하나씩(간격 `idle_ms`) — 검색 중이면 `pump_index`가 대신 돈다.
    fn l1_step(&mut self, now: Instant) -> bool {
        let c = self.index_cfg;
        // ★ SSMS 골격 = **Lazy**(사용자 10-15 "최초 실행 시점에 미리 준비하지 말고 필요한 시점에"): 접속 직후 선적재 없음 · 이름 인덱스·
        //   코멘트는 검색을 시작할 때(`ensure_index`·`enqueue_desc_comments`)만 읽는다. 다른 방언은 종전대로(85 §2).
        if !c.on
            || !c.prefetch
            || self.ssms_mode()
            || self.offline
            // 끊긴 끝점(docs/107 §4) = 유휴 인덱스 선적재도 정지(협업 V1 bin102 ④ · 복귀 때 재개).
            || self.broken_since.is_some()
            || self.dialect.is_none()
            || self.filter.is_some()
            || self.index_inflight.is_some()
            || self.nodes[0].state != LoadState::Loaded
        {
            return false;
        }
        if self
            .index_last_at
            .is_some_and(|t| now.duration_since(t).as_millis() < u128::from(c.idle_ms))
        {
            return false;
        }
        let Some(next) = self
            .schema_names()
            .into_iter()
            .find(|s| !self.index_done.contains(s))
        else {
            return false;
        };
        let _ = self.tx_bg.send(Req::Index {
            gen: self.gen,
            schema: next.clone(),
            max: c.max,
            db: None,
        });
        self.index_inflight = Some(next);
        true
    }

    /// ★ 디스크 캐시 → L1(85 §9): 파일의 항목 가운데 지금 스키마 목록에 있는 것만 `Names`로 심고 스레드 사본에도 준다.
    fn seed_from_cache(&mut self) {
        let Some(path) = self.cache_path.clone() else {
            return;
        };
        let Some(d) = self.dialect else { return };
        let Some((_, _, entries)) = crate::metacache::load(&path) else {
            return;
        };
        let live: HashSet<String> = self.schema_names().into_iter().collect();
        let mut by_schema: HashMap<String, Vec<(ObjectKind, String)>> = HashMap::new();
        for (schema, kind, name) in entries {
            if live.contains(&schema) {
                by_schema.entry(schema).or_default().push((kind, name));
            }
        }
        let at = Self::now_secs();
        for (schema, names) in by_schema {
            self.meta.load_names(
                &schema,
                nsql_catalog::kinds_for_server(d, &self.server_info.version),
                &names,
                at,
            );
            let list: Vec<nsql_catalog::NameEntry> = names
                .into_iter()
                .map(|(kind, name)| nsql_catalog::NameEntry {
                    schema: schema.clone(),
                    kind,
                    name,
                    extra: String::new(),
                })
                .collect();
            let _ = self.tx_bg.send(Req::NamesSeed {
                gen: self.gen,
                schema,
                list,
            });
        }
    }

    /// ★ L1 → 디스크 캐시(85 §9): 스키마 전부 들어갔을 때 한 번 — 파일 쓰기는 별 스레드(UI 프레임을 막지 않게).
    fn save_cache(&mut self) {
        if self.cache_saved {
            return;
        }
        let Some(path) = self.cache_path.clone() else {
            return;
        };
        let Some(d) = self.dialect else { return };
        let snap = self.meta.snapshot();
        let schemas = self.schema_names();
        let mut entries: Vec<crate::metacache::Entry> = Vec::new();
        for sname in &schemas {
            let Some(sc) = self.meta.names.find(sname) else {
                continue;
            };
            for &kind in nsql_catalog::kinds_for_server(d, &self.server_info.version) {
                if !snap.coverage(sc, kind).has_list() {
                    continue;
                }
                for h in snap.prefix(&self.meta.names, sc, kind, "", usize::MAX) {
                    entries.push((sname.clone(), kind, self.meta.names.get(h.name).to_string()));
                }
            }
        }
        self.cache_saved = true;
        let stamp = Self::now_secs();
        let _ = std::thread::Builder::new()
            .name("nsql-metacache".into())
            .spawn(move || crate::metacache::store(&path, stamp, &schemas, &entries));
    }

    fn index_reset(&mut self) {
        self.index_done.clear();
        self.index_q.clear();
        self.index_inflight = None;
        self.index_truncated = false;
        self.index_errs.clear();
    }

    /// 인덱스 무효화(스키마 목록·메타 갱신·설정 변경 뒤) — 검색 중이면 바로 다시 채우기 시작하고 **검색 요청도 다시 보낸다**
    /// (09-25 결함: 검색어가 있는 채로 새 서버에 접속하면 `Prepare`가 스레드의 검색어를 지워 인덱스만 돌고 일치가 오지 않았다).
    fn index_invalidate(&mut self) {
        self.index_reset();
        if self.filter.is_some() {
            self.ensure_index();
            self.send_search();
            self.enqueue_desc_comments();
        }
    }

    /// 지금 검색어를 스레드에(세대·검색어 세대 포함) — 응답은 `Resp::Hits{rev}`로 짝을 맞춘다.
    fn send_search(&mut self) {
        let Some(m) = self.filter.clone() else { return };
        let _ = self.tx_bg.send(Req::Search {
            gen: self.gen,
            rev: self.filter_rev,
            matcher: m,
            limit: self.index_cfg.hits_max,
            desc: self.index_cfg.search_desc,
            scope: self.search_scope(),
        });
        // 답이 올 때까지 "진행 중"(구멍 3) — 보내기에 실패해도 상한(`HITS_WAIT_MAX`) 뒤에는 풀린다.
        self.hits_wait = Some((self.gen, self.filter_rev, Instant::now()));
    }

    /// ★ 인덱스·코멘트 단위(10-15 · T-351 · 설정 `explorer.search_scope`): 비SSMS = 스키마(현재 스키마 먼저 · 현재 범위면 현재 스키마만) ·
    ///   SSMS = `db:<DB>`(현재 DB 먼저 · 그다음 트리의 DB 노드 순 = 시스템 DB는 표시 설정대로 · 현재 범위면 현재 DB만). Lazy = 검색 시작 때만 읽는다.
    fn index_units(&self) -> Vec<String> {
        if self.ssms_mode() {
            let mut v: Vec<String> = Vec::new();
            if let Some(cur) = &self.current_db {
                v.push(format!("db:{cur}"));
            }
            if !self.index_cfg.scope_current {
                for n in &self.nodes {
                    if let Kind::Database(d) = &n.kind {
                        if !v
                            .iter()
                            .any(|k| unit_db(k).is_some_and(|x| x.eq_ignore_ascii_case(d)))
                        {
                            v.push(format!("db:{d}"));
                        }
                    }
                }
            }
            v
        } else {
            let mut v = self.schema_names();
            if self.index_cfg.scope_current {
                if let Some(cur) = &self.server_schema {
                    v.retain(|s| s.eq_ignore_ascii_case(cur));
                }
            }
            v
        }
    }

    /// 스레드에 보낼 검색 범위: 현재 범위면 단위 열쇠 목록 · 전체면 None.
    fn search_scope(&self) -> Option<Vec<String>> {
        self.index_cfg.scope_current.then(|| self.index_units())
    }

    /// 트리의 스키마 이름(현재 스키마 먼저 · 그다음 트리 순서) — 인덱스·L1 선적재·설명 포함 검색 코멘트 큐의 원천.
    /// ★ SSMS 골격(101 · 10-15): 루트 아래는 DB·묶음 노드라 스키마 노드가 없다 → **메타가 받은 스키마 목록**(`meta_set_schemas` · 현재 DB)으로.
    ///   종전엔 빈 목록이라 SQL Server에선 서버 전체 이름 인덱스도 코멘트 큐도 돌지 않았다(사용자 10-15 "MSSQL은 검색 건수 0").
    fn schema_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.nodes[0]
            .children
            .iter()
            .filter_map(|&c| match &self.full(c) {
                NodeKind::Schema(s) => Some(s.clone()),
                _ => None,
            })
            .collect();
        if v.is_empty() && self.ssms_mode() {
            let snap = self.meta.snapshot();
            v = snap
                .schemas
                .iter()
                .map(|s| self.meta.names.get(*s).to_string())
                .collect();
        }
        if let Some(cur) = &self.server_schema {
            if let Some(p) = v.iter().position(|s| s.eq_ignore_ascii_case(cur)) {
                let c = v.remove(p);
                v.insert(0, c);
            }
        }
        v
    }

    /// ① 선별 준비: 아직 안 읽은 스키마를 큐에 넣고(현재 스키마 먼저) 하나를 보낸다.
    fn ensure_index(&mut self) {
        if !self.index_cfg.on
            || self.offline
            || self.dialect.is_none()
            || self.nodes[0].state != LoadState::Loaded
        {
            return;
        }
        if self.index_q.is_empty() {
            let names = self.index_units();
            self.index_q = names
                .into_iter()
                .filter(|s| {
                    !self.index_done.contains(s) && self.index_inflight.as_deref() != Some(s)
                })
                .collect();
        }
        self.pump_index();
    }

    fn pump_index(&mut self) {
        // 끊긴 끝점 = 인덱스 읽기도 정지(검색은 읽어 둔 캐시만 · docs/107 §4).
        if self.index_inflight.is_some() || self.offline || self.broken_since.is_some() {
            return;
        }
        while let Some(s) = self.index_q.pop_front() {
            if self.index_done.contains(&s) {
                continue;
            }
            self.last_used = Instant::now();
            self.suspended = false;
            // 인덱스는 늘 백그라운드 세션(이름 사본이 한 스레드에 모이게 · 사용자 클릭 세션을 막지 않게).
            let (schema, db) = unit_parts(&s);
            let _ = self.tx_bg.send(Req::Index {
                gen: self.gen,
                schema,
                max: self.index_cfg.max,
                db,
            });
            self.index_inflight = Some(s);
            return;
        }
    }

    /// 스키마 노드의 종류 폴더를 만든다(서버 왕복 0 · 펼침 상태는 그대로).
    fn make_folders(&mut self, i: usize) {
        let NodeKind::Schema(schema) = self.full(i) else {
            return;
        };
        let Some(d) = self.dialect else { return };
        let was = self.nodes[i].expanded;
        let depth = self.depth_of(i) + 1;
        let kids: Vec<Node> = nsql_catalog::kinds_for_server(d, &self.server_info.version)
            .iter()
            .map(|k| Node {
                kind: NodeKind::Folder {
                    schema: schema.clone(),
                    kind: *k,
                },
                depth,
                children: Vec::new(),
                expanded: false,
                expandable: true,
                state: LoadState::Idle,
            })
            .collect();
        self.set_children(i, kids);
        self.nodes[i].expanded = was;
    }

    /// ② 일치를 트리로: 인덱스에서 필터에 맞는 항목을 그 (스키마, 종류) 폴더의 **부분** 자식으로 올린다(이미 전체가 읽힌/읽는 중인 폴더는 건너뜀 ·
    /// 상한 `hits_max`) · 올라간 폴더는 완성 큐에.
    fn materialize_hits(&mut self, hits: &[Hit]) -> usize {
        if self.filter.is_none() {
            return 0;
        }
        let Some(d) = self.dialect else { return 0 };
        if hits.is_empty() {
            return 0;
        }
        let mut added = 0usize;
        let schema_node: HashMap<String, usize> = self.nodes[0]
            .children
            .iter()
            .filter_map(|&c| match &self.full(c) {
                NodeKind::Schema(s) => Some((s.clone(), c)),
                _ => None,
            })
            .collect();
        let picked: Vec<Hit> = hits.to_vec();
        if picked.is_empty() {
            return 0;
        }
        let mut names: HashMap<usize, HashSet<String>> = HashMap::new();
        let ssms = self.ssms_mode();
        self.batching = true;
        for (hdb, schema, kind, name) in picked {
            // ★ SSMS 골격(101 · T-351): 일치는 **그 DB**(빈 db = 현재 DB)의 그 종류 폴더(모든 스키마)로.
            let is_cur_db = hdb.is_empty()
                || self
                    .current_db
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&hdb));
            let fi = if ssms {
                let cur;
                let target: &str = if is_cur_db {
                    cur = self.current_db.clone().unwrap_or_default();
                    &cur
                } else {
                    &hdb
                };
                match self.ssms_folder_in(target, kind) {
                    Some(f) => f,
                    None => continue,
                }
            } else {
                let Some(&sn) = schema_node.get(&schema) else {
                    continue;
                };
                if self.nodes[sn].children.is_empty() {
                    self.make_folders(sn);
                }
                let Some(fi) = self.nodes[sn].children.iter().copied().find(
                    |&c| matches!(&self.full(c), NodeKind::Folder { kind: k, .. } if *k == kind),
                ) else {
                    continue;
                };
                fi
            };
            if !matches!(self.nodes[fi].state, LoadState::Idle | LoadState::Partial) {
                continue;
            }
            let set = names.entry(fi).or_insert_with(|| {
                self.nodes[fi]
                    .children
                    .iter()
                    .filter_map(|&c| match &self.nodes[c].kind {
                        Kind::Object(o) => Some(o.name.to_string()),
                        _ => None,
                    })
                    .collect()
            });
            if !set.insert(name.clone()) {
                continue;
            }
            let depth = self.depth_of(fi) + 1;
            let o = ObjectInfo {
                // 101 규칙: 빈 db = 연결의 현재 DB · 다른 DB의 일치는 그 DB를 단다(요청·소스·상세가 그 DB로).
                db: if ssms && !is_cur_db {
                    hdb
                } else {
                    String::new()
                },
                schema,
                name,
                kind,
                status: String::new(),
                modified: String::new(),
                extra: String::new(),
            };
            let id = self.attach(
                fi,
                Node {
                    expandable: !nsql_catalog::sub_kinds(d, kind).is_empty(),
                    kind: NodeKind::Object(o),
                    depth,
                    children: Vec::new(),
                    expanded: false,
                    state: LoadState::Idle,
                },
            );
            self.nodes[fi].children.push(id);
            added += 1;
            if self.nodes[fi].state == LoadState::Idle {
                self.nodes[fi].state = LoadState::Partial;
            }
            if !self.complete_q.contains(&fi) && self.completing != Some(fi) {
                self.complete_q.push_back(fi);
            }
        }
        self.batching = false;
        // 부분 폴더의 자식은 이름순(전체 목록이 오면 그 순서로 바뀐다).
        for &fi in names.keys() {
            let mut kids = std::mem::take(&mut self.nodes[fi].children);
            kids.sort_by(|&a, &b| {
                let na = match &self.nodes[a].kind {
                    Kind::Object(o) => &*o.name,
                    _ => "",
                };
                let nb = match &self.nodes[b].kind {
                    Kind::Object(o) => &*o.name,
                    _ => "",
                };
                // 자연 정렬 부품(전역 `ui.sort_natural` · 사용자 10-09): `DME_I30102 < DME_I301010`.
                nexa_ctl::natural::cmp_names(na, nb)
            });
            self.nodes[fi].children = kids;
        }
        self.clamp_scroll();
        added
    }

    /// ③ 완성: 큐의 부분 폴더를 하나씩(보이는 순서 = 넣은 순서) 전체 목록으로 — 검색 중일 때만.
    fn pump_complete(&mut self) {
        if self.completing.is_some() || self.filter.is_none() || self.offline {
            return;
        }
        while let Some(f) = self.complete_q.pop_front() {
            if self
                .nodes
                .get(f)
                .is_none_or(|n| n.state != LoadState::Partial)
            {
                continue;
            }
            self.request_complete(f);
            return;
        }
    }

    /// 부분 폴더 하나의 전체 목록을 조용히(있는 노드 유지 · 디프) 요청한다.
    fn request_complete(&mut self, f: usize) {
        let NodeKind::Folder { schema, kind } = self.full(f) else {
            return;
        };
        if self.soft.contains(&f) {
            return;
        }
        self.last_used = Instant::now();
        self.suspended = false;
        self.soft.insert(f);
        let db = self.db_of(f);
        self.node_reqs += 1;
        let _ = self.tx.send(Req::Objects {
            gen: self.gen,
            node: f,
            schema,
            kind,
            db,
        });
        if self.completing.is_none() {
            self.completing = Some(f);
        }
    }

    /// 보관한 판정기로 다시 거른다 — 자식이 생기거나 빠질 때(`set_children`·`diff_children`·`detach`)마다.
    fn refilter(&mut self) {
        let Some(m) = self.filter.clone() else {
            // 필터 해제: 필터가 대신 펼쳤던 노드는 다시 접는다(사용자가 그 사이 직접 누른 것은 `toggle`에서 빠졌다).
            for i in std::mem::take(&mut self.filter_expanded) {
                if let Some(n) = self.nodes.get_mut(i) {
                    n.expanded = false;
                }
            }
            if self.filter_keep.take().is_some() {
                self.rows_cache = self.screen_rows();
                self.clamp_scroll();
            }
            self.filter_hits = 0;
            self.filter_direct.clear();
            self.filter_tokens.clear();
            return;
        };
        self.filter_tokens = m
            .text()
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .collect();
        let n = self.nodes.len();
        let mut strong = vec![false; n];
        let mut hit = vec![false; n];
        // 부모 표를 한 번에(종전 `parent_of` = 노드마다 전체 스캔 = O(n²) · 09-25 실측 2,230 노드 67 ms → ms).
        let mut parents: Vec<Option<usize>> = vec![None; n];
        for (p, node) in self.nodes.iter().enumerate() {
            for &c in &node.children {
                if let Some(slot) = parents.get_mut(c) {
                    *slot = Some(p);
                }
            }
        }
        // 자식이 부모보다 뒤에 만들어진다(인덱스 증가) → 뒤에서 앞으로 한 번에.
        for i in (0..n).rev() {
            let node = &self.nodes[i];
            let attached = i == 0 || parents[i].is_some();
            if !attached {
                continue;
            }
            // 검색 대상 = 객체·컬럼·잎·스키마 이름(폴더·하위 폴더 라벨은 대상이 아니다 — "Tables"가 "b"에 걸리지 않게).
            let searchable = !matches!(
                node.kind,
                Kind::Root | Kind::Folder { .. } | Kind::Sub(_) | Kind::Tomb
            )
                // ★ `size` 술어가 있으면 스키마 행(= 합계)은 일치가 아니다 — 스키마가 걸리면 그 아래가 전부 보여 64K 테이블까지
                //   나왔다(사용자 09-30 "필터 확인" · 회귀 시험 `size_filter_keeps_only_big_objects`).
                && !(matches!(node.kind, Kind::Schema(_))
                    && m.query().is_some_and(|q| q.has_key("size")));
            let direct = searchable && {
                if self.lower_labels.len() <= i {
                    self.lower_labels.resize(i + 1, None);
                }
                if self.lower_labels[i].is_none() {
                    // 이름은 종류에서 바로(라벨 조립 = 할당 여럿 · 09-25 실측 39 µs/노드) · 그 밖은 라벨.
                    let name: &str = match &self.nodes[i].kind {
                        Kind::Schema(s) => s,
                        Kind::Object(o) => &o.name,
                        Kind::Column(c) => c.name.as_str(),
                        Kind::Item(it) => it.name.as_str(),
                        _ => "",
                    };
                    let lower = if name.is_empty() {
                        self.label(i).0.to_lowercase()
                    } else {
                        name.to_lowercase()
                    };
                    self.lower_labels[i] = Some(lower.into_boxed_str());
                }
                let lower = self.lower_labels[i].clone().unwrap_or_default();
                if m.query().is_some() {
                    // ★ 구조 질의(docs/98): 이름 + 종류 + 용량(읽힌 것만 · 모르면 술어 거짓).
                    let text = self.label(i).0;
                    let kind = Self::kind_name(&self.nodes[i]);
                    let facts = crate::filterbar::NodeFacts {
                        text: &text,
                        kind: kind.as_deref(),
                        size: self.size_bytes(i, parents[i].unwrap_or(0)),
                        fields: &[],
                    };
                    m.matches_facts(&facts)
                } else {
                    m.matches_cached(&lower, || self.label(i).0)
                }
            };
            // ★ 설명 포함(10-15): 이름이 안 맞는 객체는 읽어 둔 설명으로 한 번 더(설정이 켜졌을 때만 · 비용 = 메타 조회 1).
            let direct =
                direct || (searchable && self.index_cfg.search_desc && self.desc_matches(&m, i));
            let child_strong = node.children.iter().any(|&c| strong[c]);
            hit[i] = direct;
            strong[i] = direct || child_strong;
        }
        // 앞에서 뒤로: 일치 노드의 자손은 전부(`under`) · 루트는 늘(최소 표시 레벨).
        let mut under = vec![false; n];
        let mut keep = vec![false; n];
        for i in 0..n {
            let parent = if i == 0 { None } else { parents[i] };
            if i != 0 && parent.is_none() {
                continue;
            }
            under[i] = parent.is_some_and(|p| hit[p] || under[p]);
            keep[i] = i == 0 || strong[i] || under[i];
        }
        // ★ 자동 펼침은 설정일 때만(사용자 10-08): 기본은 접힌 노드를 그대로 두고 폴더 `일치/전체` · 스키마 `일치 N`만 보여 사용자가
        //   직접 펼쳐 본다(펼친 상태는 사용자가 둔 그대로 · 필터를 지워도 되돌릴 것이 없다).
        if self.filter_expand {
            for i in 0..n {
                if strong[i]
                    && matches!(self.nodes[i].state, LoadState::Loaded | LoadState::Partial)
                    && self.nodes[i].children.iter().any(|&c| strong[c])
                    && !self.nodes[i].expanded
                {
                    self.nodes[i].expanded = true;
                    self.filter_expanded.insert(i);
                }
            }
        }
        self.filter_hits = hit.iter().filter(|h| **h).count();
        self.filter_direct = hit
            .iter()
            .enumerate()
            .filter_map(|(i, h)| h.then_some(i))
            .collect();
        self.filter_keep = Some((0..n).filter(|&i| keep[i]).collect());
        self.rows_cache = self.screen_rows();
        self.clamp_scroll();
    }

    pub(crate) fn filter_hits(&self) -> usize {
        self.filter_hits
    }

    /// 검색 일치 폴더 자동 펼침(`explorer.filter_expand`).
    pub(crate) fn set_filter_expand(&mut self, on: bool) {
        self.filter_expand = on;
    }

    /// 필터 중 스키마/DB 노드 아래의 일치 객체 수(폴더들의 kept 자식 합 · 접힌 스키마도 개수는 보이게 · 사용자 10-08).
    fn schema_hit_count(&self, n: &Slot) -> usize {
        let Some(keep) = self.filter_keep.as_ref() else {
            return 0;
        };
        n.children
            .iter()
            .filter_map(|&f| self.nodes.get(f))
            .map(|f| f.children.iter().filter(|c| keep.contains(c)).count())
            .sum()
    }

    /// 다음(또는 이전) 직접 일치 행으로 선택을 옮긴다(보이는 순서 · 끝이면 처음부터) — 검색창 Enter.
    pub(crate) fn select_next_hit(&mut self, forward: bool) -> bool {
        if self.filter_tokens.is_empty() {
            return false;
        }
        let rows = self.visible_rows();
        let hits: Vec<usize> = rows
            .iter()
            .copied()
            .filter(|&i| {
                !matches!(
                    self.nodes[i].kind,
                    Kind::Root | Kind::Folder { .. } | Kind::Sub(_) | Kind::Tomb
                ) && self.filter_direct.contains(&i)
            })
            .collect();
        if hits.is_empty() {
            return false;
        }
        let cur = self
            .selected
            .and_then(|s| hits.iter().position(|&h| h == s));
        let next = match (cur, forward) {
            (Some(c), true) => (c + 1) % hits.len(),
            (Some(c), false) => (c + hits.len() - 1) % hits.len(),
            (None, true) => 0,
            (None, false) => hits.len() - 1,
        };
        let i = hits[next];
        self.selected = Some(i);
        self.caret = Some(i);
        self.ensure_visible(i);
        true
    }

    /// 보이는 일치 행이 없을 때(일치가 접힌 폴더 안 · 기본 `explorer.filter_expand=off`) **일치를 품은 첫 보이는 행**(스키마 ·
    /// `Tables (2/40)` 같은 폴더)을 고른다 — 펼침 상태는 건드리지 않는다(사용자가 → 로 편다 · T-209 · 사용자 12-31 결정).
    pub(crate) fn select_hit_holder(&mut self) -> bool {
        if self.filter_direct.is_empty() {
            return false;
        }
        let holds = |i: usize| -> bool {
            let mut stack: Vec<usize> = self.nodes[i].children.clone();
            while let Some(c) = stack.pop() {
                if self.filter_direct.contains(&c) {
                    return true;
                }
                if let Some(n) = self.nodes.get(c) {
                    stack.extend(n.children.iter().copied());
                }
            }
            false
        };
        let Some(i) = self
            .visible_rows()
            .into_iter()
            .find(|&i| !matches!(self.nodes[i].kind, Kind::Root) && holds(i))
        else {
            return false;
        };
        self.selected = Some(i);
        self.caret = Some(i);
        self.ensure_visible(i);
        true
    }

    /// 라벨 안 첫 질의 낱말의 (바이트 시작, 바이트 끝) — 강조 그리기·일치 판정(대소문자 무시 · 한글 자모는 부품 판정과 달라 안 그린다).
    fn label_hit(&self, i: usize) -> Option<(usize, usize)> {
        let label = self.label(i).0;
        let low = label.to_lowercase();
        if low.len() != label.len() {
            return self
                .filter_tokens
                .iter()
                .any(|t| low.contains(t))
                .then_some((0, 0));
        }
        for t in &self.filter_tokens {
            if let Some(b) = low.find(t.as_str()) {
                // 소문자 사본의 자리를 원문에 쓴다 — 전체 길이가 같아도 글자별 길이는 다를 수 있다(`İẞ` → `i̇ß`) →
                // 원문의 글자 경계가 아니면 일치만 알리고 띠는 그리지 않는다(T-579).
                let e = b + t.len();
                let fits = label.is_char_boundary(b) && label.is_char_boundary(e);
                return Some(if fits { (b, e) } else { (0, 0) });
            }
        }
        None
    }

    fn row_h(&self) -> i32 {
        if self.row_px > 0 {
            self.row_px
        } else {
            (ROW_H * self.scale).round() as i32
        }
    }

    /// 상태 행(자식 자리)을 보일 노드인가 — 로딩은 펼침과 무관(접속 중 루트 포함) · 오류는 펼쳤을 때.
    fn shows_status_row(n: &Slot) -> bool {
        if matches!(n.kind, Kind::Tomb) {
            return false;
        }
        match n.state {
            LoadState::Loading => true,
            LoadState::Error => n.expanded,
            _ => false,
        }
    }

    fn content_h(&self) -> i32 {
        let mut n = self.visible_rows().len() as i32;
        // 오류/로딩 행(자식 자리) 하나씩.
        n += self
            .nodes
            .iter()
            .filter(|x| Self::shows_status_row(x))
            .count() as i32;
        n * self.row_h()
    }

    fn clamp_scroll(&mut self) {
        let max = (self.content_h() - self.bounds.h).max(0);
        self.scroll = self.scroll.clamp(0, max);
    }

    /// 화면 행 목록: (노드 index 또는 None = 상태 행, 상태 행의 부모).
    fn screen_rows(&self) -> Vec<(Option<usize>, usize)> {
        let mut out = Vec::new();
        for i in self.visible_rows() {
            out.push((Some(i), i));
            if Self::shows_status_row(&self.nodes[i]) {
                out.push((None, i));
            }
        }
        out
    }

    /// 마우스 아래 행 — **마지막 페인트의 행 캐시**로 판정(구조가 바뀌면 곧 다시 그려져 캐시가 따라온다).
    fn row_at(&self, p: Point) -> Option<(Option<usize>, usize)> {
        if !self.visible_rect().contains(p) {
            return None;
        }
        let idx = (p.y - self.bounds.y + self.scroll) / self.row_h();
        if idx < 0 {
            return None;
        }
        self.rows_cache.get(idx as usize).copied()
    }

    fn ensure_visible(&mut self, i: usize) {
        let rows = self.screen_rows();
        if let Some(pos) = rows.iter().position(|(n, _)| *n == Some(i)) {
            let top = pos as i32 * self.row_h();
            if top < self.scroll {
                self.scroll = top;
            } else if top + self.row_h() > self.scroll + self.bounds.h {
                self.scroll = top + self.row_h() - self.bounds.h;
            }
            self.clamp_scroll();
        }
    }

    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        self.now_hint = now_ms;
        // 떼어 낸 자리가 쌓였고 진행 중인 요청이 없으면 모은다(T-184 S3 · `drain` 안에서는 하지 않는다 — 호스트가 그 앞뒤로 노드를 든다).
        let compacted = self.compact_due() && self.compact_nodes() > 0;
        let a = compacted | self.bars.tick(now_ms) | self.typeahead.tick(now_ms);
        let b = self.hover_fade.tick(now_ms);
        // 로딩 점(…)은 300ms마다 한 단계 — 로딩 노드가 있을 때만.
        let mut c = false;
        if self.is_loading() {
            let step = now_ms / 300;
            if step != self.dots_step {
                self.dots_step = step;
                c = true;
            }
        }
        // ★ 노드 로드 타임아웃(`explorer.timeout` · T-249 · 28 §오류 비확산): 지나면 **그 노드만** 오류로(요청 스레드는 그대로 두고 늦게
        //   온 결과가 오면 덮는다 · 어댑터 호출은 동기라 끊지 못한다).
        let mut d = false;
        if self.load_timeout_ms > 0 && !self.loading_since.is_empty() {
            let expired: Vec<usize> = self
                .loading_since
                .iter()
                .filter(|(i, since)| {
                    now_ms.saturating_sub(**since) > self.load_timeout_ms
                        && self
                            .nodes
                            .get(**i)
                            .is_some_and(|n| n.state == LoadState::Loading)
                })
                .map(|(i, _)| *i)
                .collect();
            for i in expired {
                self.loading_since.remove(&i);
                let secs = (self.load_timeout_ms / 1000).to_string();
                self.set_error(i, tf(Msg::StExplorerTimeout, &[&secs]));
                d = true;
            }
            self.loading_since.retain(|i, _| {
                self.nodes
                    .get(*i)
                    .is_some_and(|n| n.state == LoadState::Loading)
            });
        }
        // ★ 소스 열기 상한(docs/107 ① · 사건 = 죽은 소켓에 갇혀 "아무 메시지 없음"): `explorer.timeout`이 지나면 실패 안내(토스트) ·
        //   요청은 그대로 두고 늦게 오면 그때 연다(노드 로드와 같은 규칙).
        if self.load_timeout_ms > 0
            && self.source_pending
            && self
                .source_since
                .is_some_and(|t| t.elapsed().as_millis() as u64 > self.load_timeout_ms)
        {
            self.source_pending = false;
            self.source_since = None;
            let secs = (self.load_timeout_ms / 1000).to_string();
            self.actions.push(ExplorerAction::Fail {
                title: t(Msg::ExpSourceFailedTitle).to_string(),
                body: tf(Msg::ExpSourceTimeout, &[&self.source_name, &secs]),
            });
            d = true;
        }
        // 새 객체 강조 — 시간이 지나면 걷는다(남아 있는 동안은 서서히 옅어지므로 계속 그린다).
        let had = !self.fresh.is_empty();
        self.fresh.retain(|(_, until)| *until > now_ms);
        a || b || c || d || had
    }

    fn is_loading(&self) -> bool {
        // 소스 요청이 진행 중일 때도 점 애니메이션을 돌린다(그 객체 행에 표시 · 사용자 11-24).
        self.source_pending || self.nodes.iter().any(|n| n.state == LoadState::Loading)
    }

    /// 이 노드의 소스를 지금 읽는 중인가(더블클릭·"소스 열기" 뒤 답이 오기 전) — 행 오른쪽 끝에 점을 그린다.
    /// 사용자 11-24 "더블클릭이 안 열리는 것 같다 · 느리지만 열린다": 답이 오기까지 표시가 상태줄 한 줄뿐이라 안 된 줄 알고
    /// 다시 눌렀다.
    fn source_busy(&self, n: &Slot) -> bool {
        self.source_pending
            && self.source_token == 0
            && matches!(&n.kind, Kind::Object(o)
                if o.name.eq_ignore_ascii_case(&self.source_name) && o.extra() == self.source_extra)
    }

    /// 호스트의 빠른 타이머(≈30ms)를 유지해야 하는가 — 스크롤바 · 호버 페이드 · 로딩 애니메이션.
    pub(crate) fn bars_visible(&self) -> bool {
        self.visible
            && (self.bars.is_visible()
                || self.hover_fade.is_animating()
                || self.is_loading()
                || !self.fresh.is_empty())
    }

    /// 이벤트 — 다시 그려야 하면 true.
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        if !self.visible {
            return false;
        }
        // 열린 우클릭 메뉴가 먼저(바깥 클릭은 닫고 통과 · CLAUDE.md §3).
        if self.menu.is_open() {
            let outside = self.menu.is_outside_click(ev);
            let consumed = self.menu.on_event(ev) && !outside;
            if let Some(id) = self.menu.take_picked() {
                self.menu_chosen(&id);
                return true;
            }
            if consumed {
                return true;
            }
            // ★ 메뉴가 열려 있는 동안 마우스 이동은 메뉴 몫(사용자 09-30 "메뉴 이동과 트리 hover가 같이 일어난다") — 뒤 트리의
            //   hover 판정·페이드·툴팁을 돌리지 않는다(중복 사건 0 = 성능). 닫힌 뒤 `rehover`가 커서 아래를 다시 판정한다.
            if matches!(ev, InputEvent::MouseMove { .. }) {
                return false;
            }
        }
        let content_h = self.content_h();
        let (_, ny, consumed) = self.bars.on_event(
            ev,
            self.bounds,
            self.bounds.w,
            content_h.max(self.bounds.h),
            0,
            self.scroll,
            self.scale,
        );
        if ny != self.scroll {
            self.scroll = ny;
            self.clamp_scroll();
        }
        if consumed {
            return true;
        }
        match *ev {
            InputEvent::MouseMove { x, y } => {
                // ★ 노드 끌기(10-15): 누른 채 문턱을 넘으면 끌기 시작(hover 끔) · 끄는 동안 이동은 커서만 기억.
                if let Some(d) = self.drag.as_mut() {
                    d.cur = Point { x, y };
                    if !d.active {
                        let th = (4.0 * self.scale).round() as i32;
                        if (x - d.press.x).abs() > th || (y - d.press.y).abs() > th {
                            d.active = true;
                            self.hover = None;
                            self.hover_fade.set(None);
                        }
                    }
                    if d.active {
                        return true;
                    }
                }
                let h = self.row_at(Point { x, y }).and_then(|(n, _)| n);
                self.hover_fade.set(h);
                if h != self.hover {
                    self.hover = h;
                    return true;
                }
                false
            }
            InputEvent::MouseDown { x, y, .. } => {
                let p = Point { x, y };
                let Some((node, parent)) = self.row_at(p) else {
                    // 빈 곳(행 아래) 클릭 = 선택 해제 · 캐럿(테두리)만(사용자 09-23).
                    if self.bounds.contains(p) && self.selected.is_some() {
                        self.caret = self.selected;
                        self.selected = None;
                        return true;
                    }
                    return false;
                };
                let Some(i) = node else {
                    // 상태 행(⚠) 클릭 = 재시도.
                    if matches!(self.nodes[parent].state, LoadState::Error) {
                        self.refresh(parent);
                    }
                    return true;
                };
                self.selected = Some(i);
                let glyph_x = self.bounds.x - self.scroll_x
                    + (((self.depth_of(i) + self.base_depth()) as f32 * INDENT + 4.0) * self.scale)
                        .round() as i32;
                let glyph_w = (16.0 * self.scale).round() as i32;
                // ★ 누른 시각 = **OS가 사건을 만든 시각**(T-517 · 11-25): 종전 = 처리 시점의 `Instant::now()` → 첫 클릭의 처리
                //   (상세 패널 동기화 · 전체 그리기)가 길면 둘째 누름이 큐에서 기다린 만큼 간격이 길게 재져 더블클릭이 버려졌다
                //   ("세 번 눌러야 열린다" = 둘째 클릭은 처리가 가벼워 2→3 간격만 제대로 재졌다). 큐 대기 시간(Windows
                //   `GetMessageTime` · 그 밖 OS = 0)을 빼 사건 시각으로 되돌린다(상한 5 초 = 엉뚱한 값 방어).
                let waited = if SYNTH_INPUT.load(std::sync::atomic::Ordering::Relaxed) {
                    Duration::ZERO
                } else {
                    Duration::from_millis(u64::from(
                        nexa_sys::last_message_age_ms().unwrap_or(0).min(5000),
                    ))
                };
                let now = Instant::now()
                    .checked_sub(waited)
                    .unwrap_or_else(Instant::now);
                let dbl = matches!(self.last_click, Some((j, t)) if j == i && now.saturating_duration_since(t).as_millis() < self.dblclick_ms);
                // ★ 진단(사용자 11-24 "더블클릭이 안 열린다"): 더블클릭이 **될 뻔했는데 안 된** 경우를 로그 창에 한 줄 — 간격 초과
                //   (판정 시간의 3배 안) · 두 클릭 사이에 다른 행(행이 밀렸거나 다른 줄을 누름). 원인이 설정인지 화면 밀림인지 가린다.
                if !dbl {
                    if let Some((j, t0)) = self.last_click {
                        let ms = now.saturating_duration_since(t0).as_millis();
                        if j == i && ms < self.dblclick_ms * 3 {
                            self.actions.push(ExplorerAction::Log(format!(
                                "[explorer] double-click missed: {ms} ms between clicks (limit {} ms · ui.dblclick_ms · this click waited {} ms in the queue)",
                                self.dblclick_ms,
                                waited.as_millis()
                            )));
                        } else if j != i && ms < self.dblclick_ms {
                            self.actions.push(ExplorerAction::Log(format!(
                                "[explorer] double-click missed: second click hit another row ({ms} ms)"
                            )));
                        }
                    }
                }
                self.last_click = Some((i, now));
                if dbl {
                    self.last_click = None;
                    self.activate(i);
                } else if x >= glyph_x && x < glyph_x + glyph_w {
                    self.toggle(i);
                } else {
                    // 행 본문 누름 = 끌기 후보(문턱을 넘어야 끌기 · 10-15).
                    self.drag = Some(TreeDrag {
                        node: i,
                        press: p,
                        cur: p,
                        active: false,
                    });
                }
                true
            }
            // 놓음(칸 안) = 끌기 끝(놓기 판정은 호스트가 먼저 했다).
            InputEvent::MouseUp { .. } => self.cancel_drag(),
            InputEvent::RightDown { x, y } => {
                let p = Point { x, y };
                let Some((Some(i), _)) = self.row_at(p) else {
                    return false;
                };
                self.selected = Some(i);
                let mut items = Vec::new();
                let gen_menu = |whats: Vec<nsql_catalog::GenWhat>| {
                    // DDL 앞 구분자(사용자 09-25) — DML/CALL 무리와 DDL을 나눈다(DDL만 있으면 구분자 없음).
                    let mut kids = Vec::new();
                    for w in &whats {
                        if *w == nsql_catalog::GenWhat::Ddl && !kids.is_empty() {
                            kids.push(CtxItem::Separator);
                        }
                        kids.push(CtxItem::item(format!("gen:{}", w.code()), w.label()));
                    }
                    CtxItem::submenu("gen", t(Msg::MnGenSql), kids)
                };
                match &self.full(i) {
                    NodeKind::Object(o) => {
                        if o.kind.is_relation() {
                            items.push(CtxItem::item("select", t(Msg::ExpSelectRows)));
                        }
                        // ★ 파일 → 표 적재(89 §3-3): 표만(뷰·MV는 제외).
                        if o.kind == ObjectKind::Table {
                            items.push(CtxItem::item("import", t(Msg::MnImportData)));
                        }
                        if crate::app::tbledit::edit_entry(o.kind) {
                            items.push(CtxItem::item("tbledit", t(Msg::MnEditStructure)));
                        }
                        if o.kind.has_source() {
                            items.push(CtxItem::item("source", t(Msg::ExpOpenSource)));
                        }
                        // 패키지 = 스펙과 본문이 따로(D-202 · Package Bodies 폴더 없음) → 본문 열기.
                        if o.kind == ObjectKind::Package {
                            items.push(CtxItem::item("body", t(Msg::ExpOpenBody)));
                        }
                        // ★ Generate SQL(83 §3): 종류별 항목(테이블 = DML 유형별 · 루틴 = CALL · 공통 = DDL).
                        if let Some(d) = self.dialect {
                            let whats = nsql_catalog::gen_whats(d, o.kind, None);
                            if !whats.is_empty() {
                                items.push(gen_menu(whats));
                            }
                        }
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        // ★ 객체 삭제(10-01 · 모달 확인 + 백업 · `app/drop.rs`) — 삭제 문을 만들 수 있는 종류만.
                        if let Some(d) = self.dialect {
                            if nsql_catalog::drop_sql(d, o).is_some() {
                                items.push(CtxItem::Separator);
                                items.push(CtxItem::item("drop", t(Msg::ExpDropObject)));
                            }
                        }
                        // ★ 새로 고침은 **계층형**(사용자 09-19): 서버 = 그 서버 전부 · 스키마 = 그 스키마 · 종류 폴더 = 그 종류의
                        //   객체 전부 · 테이블/뷰 = 그 객체의 정보(컬럼)만 · 그 밖의 객체·컬럼 = 자기가 속한 목록.
                        items.push(CtxItem::Separator);
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                    }
                    NodeKind::Column(_) | NodeKind::Item(_) => {
                        // 잎(제약·인덱스·트리거)의 DDL.
                        if let (Some(d), Some((owner_kind, sub))) =
                            (self.dialect, self.item_owner(i))
                        {
                            let whats = nsql_catalog::gen_whats(d, owner_kind, Some(sub));
                            if !whats.is_empty() {
                                items.push(gen_menu(whats));
                            }
                        }
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        items.push(CtxItem::Separator);
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                    }
                    NodeKind::Schema(_) => {
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        // ★ 파일 → 새 표(127 §2-1 ②).
                        items.push(CtxItem::item("import_new", t(Msg::MnImportNew)));
                        if self.sizes_on {
                            // ★ 펼치지 않고 용량 읽기(사용자 09-30).
                            items.push(CtxItem::item("sizes", t(Msg::ExpLoadSizes)));
                        }
                        items.push(CtxItem::Separator);
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                        items.push(CtxItem::item("refresh_meta", t(Msg::ExpRefreshMeta)));
                    }
                    // 루트 = 연결 항목(DBeaver 항해자와 같은 자리 · docs/54): 연결됨 → 새 탭 · 새로 고침 · 해제 / 오프라인 → 연결 · 제거.
                    NodeKind::Root if self.offline => {
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        items.push(CtxItem::item("connect", t(Msg::ExpConnectServer)));
                        items.push(CtxItem::item("remove", t(Msg::ExpRemoveServer)));
                    }
                    NodeKind::Root => {
                        // ★ 모든 노드에 "이름 복사"(사용자 10-15) — 서버 = 연결 행 글자(끝점/DB/로그인) · Shift = 그대로.
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        items.push(CtxItem::item("newtab", t(Msg::ExpNewTabHere)));
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                        items.push(CtxItem::item("refresh_meta", t(Msg::ExpRefreshMeta)));
                        items.push(CtxItem::Separator);
                        items.push(CtxItem::item(
                            "disconnect",
                            t(if self.grouped {
                                Msg::ExpDisconnectConn
                            } else {
                                Msg::ExpDisconnectServer
                            }),
                        ));
                    }
                    // ★ SQL Server DB 노드·데이터베이스 묶음(사용자 10-01 ㉕): 이름 복사 · 용량 확인(서버 DB 전부 한 번).
                    NodeKind::Database(_)
                    | NodeKind::Group {
                        group: GroupKind::Databases | GroupKind::SystemDbs,
                        ..
                    } => {
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        if self.sizes_on {
                            items.push(CtxItem::item("sizes", t(Msg::ExpLoadSizes)));
                        }
                        items.push(CtxItem::Separator);
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                    }
                    // ★ Tables 폴더 = 새 테이블…(구조 편집기 119 · 11-27) + 폴더 공통.
                    NodeKind::Folder {
                        kind: ObjectKind::Table,
                        ..
                    } => {
                        items.push(CtxItem::item("tblnew", t(Msg::MnNewTable)));
                        items.push(CtxItem::Separator);
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                    }
                    NodeKind::Folder {
                        kind: ObjectKind::Sequence,
                        ..
                    } if crate::app::tbledit::edit_entry(ObjectKind::Sequence) => {
                        items.push(CtxItem::item(
                            "seqnew",
                            t(nsql_i18n::area::Tbe2Msg::MnNewSequence.msg()),
                        ));
                        items.push(CtxItem::Separator);
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                    }
                    // 폴더(종류 · 하위 · 묶음)도 이름 복사(사용자 10-15 "모든 대상") — 전체 이름 = 주인 + 폴더 라벨.
                    _ => {
                        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
                        items.push(CtxItem::item("refresh", t(Msg::ExpRefresh)));
                    }
                }
                let text_w = (160.0 * self.scale).round() as i32;
                // ★ 아이콘(사용자 10-10) + Shift 라벨(이름 복사 ↔ 전체 이름 복사).
                let items = decorate_menu(items, self.shift);
                self.menu_items = items.clone();
                self.menu_text_w = text_w;
                self.menu.set_scale(self.scale);
                let host = if self.menu_host.h > 0 {
                    self.menu_host
                } else {
                    self.bounds
                };
                // ★ 누른 자리에 가깝게 · **대상 이름은 가리지 않게**(사용자 09-21): 그 행 바로 아래(자리가 없으면 위)에 연다.
                let row_h = self.row_h();
                let idx = (y - self.bounds.y + self.scroll) / row_h;
                let row = Rect::new(
                    self.bounds.x,
                    self.bounds.y - self.scroll + idx * row_h,
                    self.bounds.w,
                    row_h,
                );
                self.menu.open_beside(x, y, row, items, host, text_w);
                self.menu_mark_target();
                true
            }
            InputEvent::Key { key, .. } if self.focused => {
                let rows: Vec<usize> = self.visible_rows();
                let pos = self
                    .selected
                    .or(self.caret)
                    .and_then(|s| rows.iter().position(|&r| r == s));
                // 타입어헤드 활성이면 ↑/↓ = **접두 매치 안에서만 순환**(역방향 포함) · 순환 중엔 타임아웃 기준을 되돌린다(nexa-beep 규칙).
                let ta = self.typeahead.composing();
                match key {
                    CtlKey::Down if !ta.is_empty() => {
                        self.typeahead.touch(self.now_hint);
                        let n = rows.len().max(1);
                        let from = pos.map_or(0, |p| (p + 1) % n);
                        if let Some(k) =
                            nexa_ctl::typeahead::find_prefix(rows.len(), from, &ta, |k| {
                                self.label(rows[k]).0
                            })
                        {
                            self.selected = Some(rows[k]);
                            self.ensure_visible(rows[k]);
                        }
                    }
                    CtlKey::Up if !ta.is_empty() => {
                        self.typeahead.touch(self.now_hint);
                        let n = rows.len().max(1);
                        let from = pos.map_or(0, |p| (p + n - 1) % n);
                        if let Some(k) =
                            nexa_ctl::typeahead::find_prefix_rev(rows.len(), from, &ta, |k| {
                                self.label(rows[k]).0
                            })
                        {
                            self.selected = Some(rows[k]);
                            self.ensure_visible(rows[k]);
                        }
                    }
                    CtlKey::Down => {
                        let np = pos.map_or(0, |p| (p + 1).min(rows.len().saturating_sub(1)));
                        if let Some(&n) = rows.get(np) {
                            self.selected = Some(n);
                            self.ensure_visible(n);
                        }
                    }
                    CtlKey::Up => {
                        let np = pos.map_or(0, |p| p.saturating_sub(1));
                        if let Some(&n) = rows.get(np) {
                            self.selected = Some(n);
                            self.ensure_visible(n);
                        }
                    }
                    // → = 접힌 노드면 펼치고 · 이미 펼쳐져 있으면 **첫 자식으로**(DBeaver/SWT · Windows 탐색기 · 09-19).
                    CtlKey::Right => {
                        if let Some(i) = self.selected {
                            if self.nodes[i].expandable && !self.nodes[i].expanded {
                                self.toggle(i);
                            } else if let Some(&c) = self.nodes[i].children.first() {
                                if self.nodes[i].expanded {
                                    self.selected = Some(c);
                                    self.ensure_visible(c);
                                }
                            }
                        }
                    }
                    // Home/End = 첫/마지막 행 · PageUp/PageDown = 보이는 행 수만큼(DBeaver 내비게이터 · 09-19).
                    CtlKey::Home => {
                        if let Some(&n) = rows.first() {
                            self.selected = Some(n);
                            self.ensure_visible(n);
                        }
                    }
                    CtlKey::End => {
                        if let Some(&n) = rows.last() {
                            self.selected = Some(n);
                            self.ensure_visible(n);
                        }
                    }
                    CtlKey::PageUp | CtlKey::PageDown => {
                        let page = (self.bounds.h / self.row_h().max(1)).max(1) as usize;
                        let np = match key {
                            CtlKey::PageUp => pos.map_or(0, |p| p.saturating_sub(page)),
                            _ => pos.map_or(0, |p| (p + page).min(rows.len().saturating_sub(1))),
                        };
                        if let Some(&n) = rows.get(np) {
                            self.selected = Some(n);
                            self.ensure_visible(n);
                        }
                    }
                    // ← = 펼쳐진 노드면 접고 · 아니면(잎·접힘) **상위 노드로**(파일 탐색기 관례 · 사용자 09-19).
                    CtlKey::Left => {
                        if let Some(i) = self.selected {
                            if self.nodes[i].expanded && self.nodes[i].expandable {
                                self.toggle(i);
                            } else if let Some(p) = pos.and_then(|p| {
                                let d = self.depth_of(i);
                                rows[..p]
                                    .iter()
                                    .rev()
                                    .copied()
                                    .find(|&r| self.depth_of(r) < d)
                            }) {
                                self.selected = Some(p);
                                self.ensure_visible(p);
                            }
                        }
                    }
                    CtlKey::Enter => {
                        if let Some(i) = self.selected {
                            self.activate(i);
                        }
                    }
                    CtlKey::Escape => {
                        self.typeahead.clear();
                        self.menu.close();
                        // 끌기 중 Esc = 취소(열 머리 끌기와 같다).
                        self.drag = None;
                    }
                    _ => return false,
                }
                true
            }
            // 글자 키(DBeaver/SWT 트리 관례 · 09-19): 타입어헤드가 비어 있을 때 Backspace = 상위 · `*` = 하위 전부 펼침(읽어 둔 것만) ·
            //   `+`/`-` = 펼침/접힘. 그 밖의 글자(또는 접두 입력 중의 모든 글자) = **타입어헤드**(nexa-ctl 부품 · 설정 `explorer.typeahead*`).
            InputEvent::Char { c, .. } if self.focused => self.on_char(c),
            _ => false,
        }
    }

    fn on_char(&mut self, c: char) -> bool {
        let rows = self.visible_rows();
        let Some(i) = self.selected else {
            return false;
        };
        let pos = rows.iter().position(|&r| r == i);
        match c {
            '\u{8}' if self.typeahead.is_active() => {
                if let Some(q) = self.typeahead.backspace(self.now_hint) {
                    if let Some(k) = nexa_ctl::typeahead::find_prefix(
                        rows.len(),
                        pos.unwrap_or(0),
                        &q.prefix,
                        |k| self.label(rows[k]).0,
                    ) {
                        self.selected = Some(rows[k]);
                        self.ensure_visible(rows[k]);
                    }
                }
                true
            }
            '\u{8}' => {
                let d = self.depth_of(i);
                if let Some(p) = pos.and_then(|p| {
                    rows[..p]
                        .iter()
                        .rev()
                        .copied()
                        .find(|&r| self.depth_of(r) < d)
                }) {
                    self.selected = Some(p);
                    self.ensure_visible(p);
                }
                true
            }
            '+' if !self.typeahead.is_active() => {
                if self.nodes[i].expandable && !self.nodes[i].expanded {
                    self.toggle(i);
                }
                true
            }
            '-' if !self.typeahead.is_active() => {
                if self.nodes[i].expanded {
                    self.toggle(i);
                }
                true
            }
            '*' if !self.typeahead.is_active() => {
                self.expand_loaded_subtree(i);
                self.ensure_visible(i);
                true
            }
            c => self.typeahead_char(c, pos, &rows),
        }
    }

    /// 타입어헤드 글자 처리 — 설정 필터를 지난 글자를 버퍼에 넣고(한글은 조합) 접두 매치로 점프.
    /// `include_caret`(접두 확장)이면 지금 행부터, 새 접두면 다음 행부터 순환(nexa-beep 규칙).
    fn typeahead_char(&mut self, c: char, pos: Option<usize>, rows: &[usize]) -> bool {
        if !self.ta_cfg.enabled || !self.ta_cfg.filter.accepts(c) {
            return false;
        }
        let q = self.typeahead.push(c, self.now_hint);
        let n = rows.len();
        if n == 0 {
            return true;
        }
        let from = pos.map_or(0, |p| if q.include_caret { p } else { (p + 1) % n });
        if let Some(k) =
            nexa_ctl::typeahead::find_prefix(n, from, &q.prefix, |k| self.label(rows[k]).0)
        {
            self.selected = Some(rows[k]);
            self.ensure_visible(rows[k]);
        }
        true
    }

    /// 타입어헤드 설정(호스트 · 바뀔 때).
    pub(crate) fn set_typeahead(&mut self, cfg: TypeAheadCfg) {
        self.ta_cfg = cfg;
        self.typeahead.set_timeout(cfg.timeout_ms);
        if !cfg.enabled {
            self.typeahead.clear();
        }
    }

    /// 입력 중인 접두(HUD 표시용 · 비면 없음).
    pub(crate) fn typeahead_text(&self) -> String {
        self.typeahead.composing()
    }

    /// 타입어헤드 HUD 위치(설정).
    pub(crate) fn typeahead_pos(&self) -> nexa_ctl::HudPos {
        self.ta_cfg.pos
    }

    /// 선택 노드와 그 아래 **읽어 둔** 하위를 전부 펼친다(`*` · 아직 안 읽은 폴더는 요청만 나가고 그 아래는 다음 `*`로).
    fn expand_loaded_subtree(&mut self, root: usize) {
        let mut stack = vec![root];
        while let Some(i) = stack.pop() {
            if self.nodes[i].expandable && !self.nodes[i].expanded {
                self.toggle(i);
            }
            if self.nodes[i].state == LoadState::Loaded {
                stack.extend(self.nodes[i].children.iter().copied());
            }
        }
    }

    /// 자체 캡처용(기동 명령 `explorer.menu[:<n번째 보이는 줄>]`): 그 줄에서 **우클릭한 것과 같은 사건**을 컨트롤에 직접 준다
    /// (OS 입력 주입 없음) — 메뉴가 뜨는지 · 항목을 골랐을 때 동작하는지 확인하려고.
    /// 자체 시험용(10-15 노드 DnD E2E) — `row`번째 보이는 줄의 창 좌표(행 왼쪽 1/3 · 세로 가운데 근처). `capture_menu`와 같은 훑기.
    pub(crate) fn row_point(&self, row: usize) -> Option<Point> {
        let step = (4.0 * self.scale).max(1.0) as i32;
        let mut seen: Vec<usize> = Vec::new();
        let mut y = self.bounds.y + step;
        while y < self.bounds.bottom() {
            if let Some((Some(i), _)) = self.row_at(Point {
                x: self.bounds.x + self.bounds.w / 2,
                y,
            }) {
                if !seen.contains(&i) {
                    seen.push(i);
                    if seen.len() == row + 1 {
                        return Some(Point {
                            x: self.bounds.x + self.bounds.w / 3,
                            y: y + self.row_h() / 2 - step,
                        });
                    }
                }
            }
            y += step;
        }
        None
    }

    pub(crate) fn capture_menu(&mut self, row: usize) -> bool {
        let step = (4.0 * self.scale).max(1.0) as i32;
        let mut seen: Vec<usize> = Vec::new();
        let mut y = self.bounds.y + step;
        while y < self.bounds.bottom() {
            if let Some((Some(i), _)) = self.row_at(Point {
                x: self.bounds.x + self.bounds.w / 2,
                y,
            }) {
                if !seen.contains(&i) {
                    seen.push(i);
                    if seen.len() == row + 1 {
                        return self.on_event(&InputEvent::RightDown {
                            x: self.bounds.x + self.bounds.w / 3,
                            y,
                        });
                    }
                }
            }
            y += step;
        }
        false
    }

    /// 자체 시험용(기동 명령 `explorer.expand<row>`): `row`번째 보이는 줄을 **펼친다**(이미 펼쳐졌으면 그대로 · 접지 않는다).
    pub(crate) fn capture_expand(&mut self, row: usize) -> bool {
        let rows = self.visible_rows();
        let Some(&i) = rows.get(row) else {
            return false;
        };
        if !self.nodes[i].expandable {
            return false;
        }
        self.selected = Some(i);
        if !self.nodes[i].expanded {
            self.toggle(i);
        }
        true
    }

    /// 자체 시험용(기동 명령 `explorer.expand:<라벨>` 또는 `<DB>/<라벨>` · 101): 보이는 행 가운데 라벨이 같은 첫 노드를 펼친다 —
    /// `DB/라벨`이면 그 데이터베이스 노드 아래(더 깊은 행)에서만 찾는다.
    pub(crate) fn capture_expand_label(&mut self, path: &str) -> bool {
        match self.visible_row_by_label(path) {
            Some(r) => self.capture_expand(r),
            None => false,
        }
    }

    /// 자체 시험용(기동 명령 `explorer.select:<라벨>` · 10-11 119차): 라벨이 같은 보이는 첫 행을 **선택**한다(펼치지 않음 · 상세 패널 대상).
    ///   종전엔 행 번호만 받았고 `explorer.select:3`처럼 콜론을 붙이면 조용히 무시돼 성능 s10·s12가 상세를 못 채웠다.
    pub(crate) fn capture_select_label(&mut self, path: &str) -> bool {
        match self.visible_row_by_label(path) {
            Some(r) => self.capture_select(r),
            None => false,
        }
    }

    /// 라벨 경로 → 보이는 행 번호(`라벨` · `DB/라벨` · `/라벨` = 서버 수준만 · 루트 행 제외 · `(수)` 꼬리 무시 · 대소문자 무시).
    pub(crate) fn visible_row_by_label(&self, path: &str) -> Option<usize> {
        // ★ `/라벨` = 서버 수준(루트 바로 아래)만(10-01 ㉖ · DB 아래 "보안"과 서버 "보안"이 같은 글이라).
        let server_only = path.starts_with('/');
        let path = path.trim_start_matches('/');
        let (db, label) = match path.split_once('/') {
            Some((d, l)) => (Some(d.trim()), l.trim()),
            None => (None, path.trim()),
        };
        let rows = self.visible_rows();
        let mut start = 0usize;
        let mut min_depth = 0usize;
        let root_depth = rows.first().map(|&i| self.depth_of(i)).unwrap_or(0);
        if let Some(d) = db {
            let pos = rows.iter().position(
                |&i| matches!(&self.nodes[i].kind, Kind::Database(n) if n.eq_ignore_ascii_case(d)),
            )?;
            start = pos + 1;
            min_depth = self.depth_of(rows[pos]) + 1;
        }
        for (r, &i) in rows.iter().enumerate().skip(start) {
            if db.is_some() && self.depth_of(i) < min_depth {
                break;
            }
            if server_only && self.depth_of(i) != root_depth + 1 {
                continue;
            }
            // 루트(연결 행 · 라벨 = 로그인/서비스 이름)는 라벨 펼침 대상이 아니다(SQL Server 로그인 `APPDB_MS` = DB 이름과 같아 DB 노드를 가렸다 · 10-01).
            if matches!(self.full(i), NodeKind::Root) {
                continue;
            }
            let (l, _) = self.label(i);
            let base = l.split(" (").next().unwrap_or(&l);
            if base.eq_ignore_ascii_case(label) {
                return Some(r);
            }
        }
        None
    }

    /// 자체 시험용(기동 명령 `explorer.dump:<파일>`): 보이는 줄을 `깊이|종류|라벨|부가|상태` 한 줄씩(트리 구조 자동 점검 · 83 §1).
    pub(crate) fn dump_rows(&self) -> String {
        let mut out = String::new();
        for i in self.visible_rows() {
            let n = &self.nodes[i];
            let tag = match &n.kind {
                Kind::Root => "root".to_string(),
                Kind::Schema(_) => "schema".into(),
                Kind::Folder { .. } => "folder".into(),
                Kind::Object(o) => {
                    format!("object{}", if o.st == ObjSt::Invalid { "!" } else { "" })
                }
                Kind::Column(_) => "column".into(),
                Kind::Sub(_) => "sub".into(),
                Kind::Item(it) => format!("item:{:?}", it.icon),
                Kind::Database(_) => "database".into(),
                Kind::Group { group, .. } => format!("group:{group:?}"),
                Kind::Tomb => "tomb".into(),
            };
            let (label, sub) = self.label(i);
            // 끝 열 = 용량 글(없으면 빈 칸 · 10-01 ㉕ — 앞 열 위치는 그대로).
            let parent = self.parent_of(i).unwrap_or(i);
            let size = self
                .size_text(i, parent)
                .map(|(s, _, _)| s)
                .unwrap_or_default();
            out.push_str(&format!(
                "{}|{tag}|{label}|{sub}|{:?}|{size}\n",
                n.depth, n.state
            ));
        }
        out
    }

    /// 자체 캡처용(기동 명령 `explorer.pick:<id>`): 열린 메뉴에서 그 항목을 **클릭한 것과 같은 경로**로 고른다.
    /// 자체 시험용(기동 명령 `explorer.pick:<id>`): 메뉴 항목을 고른 것과 **같은 길**. 메뉴가 닫혀 있어도 선택 행이 있으면
    /// 그 행으로 고른다(10-15 — 비활성 창에서는 우클릭 직후 메뉴가 닫혀 `menu not open`으로 흔들렸다 · 키·마우스 주입 0 규칙).
    pub(crate) fn capture_pick(&mut self, id: &str) -> bool {
        if self.menu.is_open() {
            self.menu.close();
        } else if self.selected.is_none() {
            return false;
        }
        self.menu_pick(id);
        true
    }

    pub(crate) fn has_selected(&self) -> bool {
        self.selected.is_some()
    }

    /// 뿌리부터의 노드 열쇠 경로(종류 + 이름 · 부가 = [`slot_key`]) — 노드를 **값**으로 가리킨다(인덱스는 압축 · 다시 읽기로 바뀐다).
    fn path_key(&self, i: usize) -> String {
        let mut v = Vec::new();
        let mut c = Some(i);
        while let Some(n) = c {
            v.push(slot_key(&self.nodes[n].kind));
            c = self.parent_of(n);
        }
        v.reverse();
        v.join("\u{1f}")
    }

    /// 메뉴를 연 순간의 대상을 기억한다(우클릭이 그 행을 선택한 직후).
    fn menu_mark_target(&mut self) {
        self.menu_target = self.selected.map(|i| self.path_key(i));
    }

    /// ★ 열린 메뉴에서 항목을 골랐다 — 메뉴를 연 대상과 지금 선택이 같을 때만 실행한다. 다르면 **아무것도 하지 않고** 닫으며 안내.
    /// (메뉴 없이 오는 길 = `act_selected` · `capture_pick` 은 그 순간의 선택이 곧 뜻이라 여기를 지나지 않는다.)
    fn menu_chosen(&mut self, id: &str) {
        let now = self.selected.map(|i| self.path_key(i));
        let same = now.is_some() && now == self.menu_target;
        self.menu_target = None;
        if !same {
            self.menu.close();
            self.actions.push(ExplorerAction::Status(
                t(nsql_i18n::area::ExplorerFilterMsg::StMenuTargetChanged.msg()).to_string(),
            ));
            return;
        }
        self.menu_pick(id);
    }

    fn menu_pick(&mut self, id: &str) {
        let Some(i) = self.selected else { return };
        if let Some(code) = id.strip_prefix("gen:") {
            if let Some(what) = nsql_catalog::GenWhat::parse(code) {
                self.gen_pick(i, what);
            }
            return;
        }
        match id {
            "select" => self.activate(i),
            // 🔧 뷰의 "소스 열기"가 행 조회(SELECT 템플릿)로 가던 결함(09-30): 관계형이라도 메뉴가 소스면 소스.
            "source" => match self.full(i) {
                NodeKind::Object(o) if o.kind.has_source() => self.want_source(&o, o.kind),
                _ => self.activate(i),
            },
            "body" => {
                if let NodeKind::Object(o) = self.full(i) {
                    self.want_source(&o, ObjectKind::PackageBody);
                }
            }
            "import" => {
                if let NodeKind::Object(o) = self.full(i) {
                    self.actions.push(ExplorerAction::Import {
                        owner: o,
                        server: None,
                    });
                }
            }
            "tbledit" => {
                // 팔레트(`obj.edit_structure`)는 메뉴를 거치지 않고 여기로 온다 — 메뉴와 같은 판정으로 거른다(12-06 · 132 §3-1).
                match self.full(i) {
                    NodeKind::Object(o) if crate::app::tbledit::edit_entry(o.kind) => {
                        self.actions.push(ExplorerAction::EditTable {
                            owner: o,
                            server: None,
                        });
                    }
                    _ => {}
                }
            }
            "tblnew" => {
                if let NodeKind::Folder { schema, .. } = self.full(i) {
                    self.actions.push(ExplorerAction::NewTable {
                        schema,
                        db: self.db_of(i).unwrap_or_default(),
                        server: None,
                    });
                }
            }
            "seqnew" => {
                if let NodeKind::Folder { schema, .. } = self.full(i) {
                    self.actions.push(ExplorerAction::NewSequence {
                        schema,
                        db: self.db_of(i).unwrap_or_default(),
                        server: None,
                    });
                }
            }
            "import_new" => {
                if let NodeKind::Schema(sch) = self.full(i) {
                    self.actions.push(ExplorerAction::ImportNew {
                        schema: sch,
                        server: None,
                    });
                }
            }
            "drop" => {
                if let NodeKind::Object(o) = self.full(i) {
                    self.actions.push(ExplorerAction::DropObject {
                        owner: o,
                        server: None,
                    });
                }
            }
            // 읽어 둔 노드 = 디프로 조용히(펼침·선택 보존 · docs/57 T3) · 오류/미로딩 = 새로 읽기.
            "refresh" => {
                self.selected = Some(i);
                self.refresh_selected(false);
            }
            // 자체 시험용(T-184 S0): Shift+F5 와 같은 길(캐시를 버리고 새로) — 메뉴에는 없다.
            "refresh_hard" => {
                self.selected = Some(i);
                self.refresh_selected(true);
            }
            "sizes" => {
                if matches!(self.full(i), NodeKind::Database(_) | NodeKind::Group { .. }) {
                    self.request_db_sizes();
                } else if let Some(s) = self.schema_of(i) {
                    self.request_sizes(&s);
                }
            }
            // ★ 메타(완성 캐시)만 새로 고침(79 §4): 루트 = 이 서버 전부 · 스키마 = 그 스키마.
            "refresh_meta" => {
                let scope = match &self.full(i) {
                    NodeKind::Root => None,
                    _ => self.schema_of(i),
                };
                let (b, o) = self.refresh_meta(scope.as_deref());
                self.actions.push(ExplorerAction::Status(tf(
                    Msg::StIntelRefreshed,
                    &[&b.to_string(), &o.to_string()],
                )));
            }
            "remove" => self.actions.push(ExplorerAction::RemoveServer),
            "disconnect" => self.actions.push(ExplorerAction::DisconnectServer(None)),
            "connect" => self.actions.push(ExplorerAction::ConnectServer(None)),
            "newtab" => self.actions.push(ExplorerAction::NewTabHere(None)),
            "copy" => {
                // ㉞(사용자 10-02): 메뉴에 "이름 복사"가 있는 노드는 전부 여기서 이름이 나와야 한다(`copy_name_of` 한 자리).
                // ★ Shift(사용자 10-10) = 전체 이름(Oracle `스키마.객체`·`스키마.패키지.멤버` · SQL Server `DB.스키마.객체` · 인용 =
                //   `editor.quote_idents` 정책 = `identq` 한 자리).
                let name = if self.shift {
                    self.full_name_of(i).or_else(|| self.name_of(i))
                } else {
                    self.name_of(i)
                };
                if let Some(name) = name {
                    self.actions.push(ExplorerAction::Copy(name));
                }
            }
            _ => {}
        }
    }

    fn label(&self, i: usize) -> (String, String) {
        let n = &self.nodes[i];
        match &self.full(i) {
            NodeKind::Tomb => (String::new(), String::new()),
            NodeKind::Root if self.grouped && !self.conn_desc.is_empty() => {
                // 묶음 모드(docs/54 §9): 연결 행 = DB(서비스) · 흐리게 = 계정 · 프로필(· 오프라인).
                // ★ 파일 방언(SQLite · 사용자 09-28 "파일 = 서버 1 · 연결 1 · 다른 서버와 같은 구조"): 헤더 = 파일 이름(서버) ·
                //   연결 행 = 파일 이름(DB) · 흐리게 = 프로필 · 폴더(계정 자리에 폴더 — 전체 경로는 접속 창·툴팁에도 있다).
                let file_dialect = self.dialect.is_some_and(|d| d.is_file_based());
                // ★ SQL Server(사용자 10-01 ⑬): 로그인 ID와 DB는 별개 개념 → 연결 행의 주 글자 = **로그인 계정**(칸 = 계정 단위 ·
                //   같은 계정은 한 행 · 다른 계정은 두 행) · 현재 DB는 흐린 글("현재 DB: x")과 트리의 "(현재)"로.
                let sql_server = self.dialect == Some(Dialect::Mssql);
                let login = if !self.users.is_empty() {
                    self.users.join(", ")
                } else {
                    self.conn_user.clone()
                };
                let main = if file_dialect {
                    self.endpoint.clone()
                } else if sql_server && !login.is_empty() {
                    login
                } else if !self.conn_db.is_empty() {
                    self.conn_db.clone()
                } else if let Some(cur) = &self.current_db {
                    cur.clone()
                } else {
                    self.endpoint.clone()
                };
                let mut dim: Vec<String> = Vec::new();
                if let Some(cur) = &self.current_db {
                    if !file_dialect && !cur.eq_ignore_ascii_case(&main) {
                        // Oracle/PG는 스키마 전환(⑮·㉑) · SQL Server/MySQL은 DB.
                        let m = if matches!(self.dialect, Some(Dialect::Oracle | Dialect::Postgres))
                        {
                            Msg::ExpCurrentSchema
                        } else {
                            Msg::ExpCurrentDb
                        };
                        dim.push(tf(m, &[cur]));
                    }
                }
                if file_dialect {
                    if let Some(dir) = std::path::Path::new(&self.conn_db)
                        .parent()
                        .map(|d| d.to_string_lossy().into_owned())
                        .filter(|d| !d.is_empty())
                    {
                        // 폴더는 대폭 줄여서(홈 = `~` · 가운데 생략 · 마지막 폴더만 · 사용자 10-04) — 전체 경로는 접속 창·상세에.
                        let home = crate::sessions::home_dir_str();
                        dim.push(crate::sessions::short_dir(&dir, home.as_deref(), 1));
                    }
                } else if sql_server {
                    // 주 글자가 이미 계정 — 흐린 글에는 다시 넣지 않는다.
                } else if !self.users.is_empty() {
                    dim.push(self.users.join(", "));
                } else if !self.conn_user.is_empty() {
                    dim.push(self.conn_user.clone());
                }
                // ★ 전용 세션(사용자 10-12 설계 A → 10-13 재지시): 흐린 글은 **공유 행과 같다**(탭 글 없음) · 전용 표시는 행 **맨 뒤** P 칩
                //   (개수·이름은 툴팁) · 탭 이름은 행 툴팁 줄(`hover_tip`)에.
                if !self.profile_name.is_empty() && self.profile_name != main {
                    // 프로필은 파일 방언에서 앞(폴더보다 먼저 읽히게).
                    if file_dialect {
                        dim.insert(0, self.profile_name.clone());
                    } else {
                        dim.push(self.profile_name.clone());
                    }
                }
                // ★ D-117(T-462 ②): 참조 탭 수 — 툴바 해제 배지와 같은 문턱(2 이상)에서만 · 오프라인 행에는 없다.
                if let Some(n) = tab_count_shown(self.tab_count, self.offline) {
                    dim.push(tf(Msg::ExpPrivateTabs, &[&n.to_string()]));
                }
                if self.offline {
                    dim.push(t(Msg::ExpOffline).to_string());
                }
                (main, dim.join(" · "))
            }
            NodeKind::Root => {
                if self.conn_desc.is_empty() {
                    (t(Msg::ExpNotConnected).to_string(), String::new())
                } else if self.profile_name.is_empty() {
                    // 접속 문자열로 붙은 서버(프로필 이름 없음)도 오프라인이면 그렇게 보인다(종전에는 표시가 없었다).
                    let dim = if self.offline {
                        t(Msg::ExpOffline).to_string()
                    } else {
                        String::new()
                    };
                    (self.endpoint.clone(), dim)
                } else if self.offline {
                    // 오프라인 = 읽어 둔 메타만(이 서버에 붙은 세션 없음).
                    (
                        self.profile_name.clone(),
                        format!("{} · {}", self.endpoint, t(Msg::ExpOffline)),
                    )
                } else {
                    (self.profile_name.clone(), self.endpoint.clone())
                }
            }
            // ★ 스키마 노드 "(현재)"(사용자 10-01 ㉑ · Oracle/PG/MySQL): 세션이 전환한 스키마(`current_db` · 비-SQL Server) → 서버가 말한 현재 스키마.
            NodeKind::Schema(s) => {
                let cur = if self.dialect == Some(Dialect::Mssql) {
                    None
                } else {
                    self.current_db.as_deref().or(self.server_schema.as_deref())
                };
                let mut suffix = if cur.is_some_and(|c| c.eq_ignore_ascii_case(s)) {
                    t(Msg::ExpCurrentDbMark).to_string()
                } else {
                    String::new()
                };
                // 필터 중 = "일치 N"(접힌 스키마에서도 몇 개가 맞는지 · 사용자 10-08).
                if self.filter.is_some() {
                    let hits = self.schema_hit_count(n);
                    if hits > 0 {
                        let h = tf(Msg::ExpFilterHits, &[&hits.to_string()]);
                        suffix = if suffix.is_empty() {
                            h
                        } else {
                            format!("{suffix} · {h}")
                        };
                    }
                }
                (s.clone(), suffix)
            }
            // ★ 101: DB 노드 = 이름 + "(현재)" · 묶음 = i18n 라벨.
            NodeKind::Database(d) => {
                let cur = self
                    .current_db
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(d));
                (
                    d.clone(),
                    if cur {
                        t(Msg::ExpCurrentDbMark).to_string()
                    } else {
                        String::new()
                    },
                )
            }
            NodeKind::Group { group, .. } => (t(group_msg(*group)).to_string(), String::new()),
            NodeKind::Folder { kind, .. } => {
                let base = folder_label(self.dialect, *kind);
                if matches!(n.state, LoadState::Loaded | LoadState::Partial) {
                    (format!("{base} ({})", self.count_label(n)), String::new())
                } else {
                    (base, String::new())
                }
            }
            NodeKind::Object(o) => {
                // 루틴의 부가 = PG 오버로드 서명(`(a int)` · 이름 구별에 필요) → 라벨에 붙임 · SQL Server 세부 타입(`SQL_STORED_PROCEDURE` ·
                //   종전 `(P)`·`(IF)`)은 **라벨에서 빼고** 객체 상세·머리줄 칩·툴팁에(사용자 10-02 ㉛).
                let extra = if (o.kind == ObjectKind::Function || o.kind == ObjectKind::Procedure)
                    && self.dialect != Some(Dialect::Mssql)
                {
                    if o.extra.is_empty() {
                        String::new()
                    } else {
                        format!("({})", o.extra)
                    }
                } else {
                    String::new()
                };
                // ★ 인덱스 = `테이블.인덱스`(사용자 09-30 · `extra` = 테이블 이름 · 필터·타입어헤드도 이 라벨로 맞는다).
                if o.kind == ObjectKind::Index && !o.extra.is_empty() {
                    let status = if o.status == "VALID" || o.status == "INVALID" {
                        String::new()
                    } else {
                        o.status.clone()
                    };
                    return (format!("{}.{}", o.extra, o.name), status);
                }
                // 유효성은 아이콘 배지로(83 §2) — `VALID`/`INVALID` 글자는 뗀다 · 그 밖 상태(`DISABLED` …)는 흐린 글자.
                let status = if o.status == "VALID" || o.status == "INVALID" {
                    String::new()
                } else {
                    o.status.clone()
                };
                // ★ SSMS 골격(101 §2): 폴더가 모든 스키마를 담으므로 객체 = `스키마.이름`.
                if self.ssms_mode() && !o.schema.is_empty() {
                    return (format!("{}.{}{extra}", o.schema, o.name), status);
                }
                (format!("{}{extra}", o.name), status)
            }
            NodeKind::Sub { sub, .. } => {
                let base = t(sub_msg(*sub)).to_string();
                if matches!(n.state, LoadState::Loaded | LoadState::Partial) {
                    (format!("{base} ({})", self.count_label(n)), String::new())
                } else {
                    (base, String::new())
                }
            }
            NodeKind::Item(it) => (
                it.name.clone(),
                match (it.detail.is_empty(), it.status.is_empty()) {
                    (true, true) => String::new(),
                    (false, true) => it.detail.clone(),
                    (true, false) => it.status.clone(),
                    (false, false) => format!("{} · {}", it.detail, it.status),
                },
            ),
            NodeKind::Column(c) => (
                c.name.clone(),
                format!(
                    "{}{}",
                    c.data_type,
                    if c.nullable { "" } else { " NOT NULL" }
                ),
            ),
        }
    }

    pub(crate) fn paint(&mut self, dc: &mut dyn DrawCtx, th: &Theme) {
        if !self.visible {
            return;
        }
        let b = self.bounds;
        let s = self.scale;
        // 보이는 부분만(이어 붙인 트리에서는 bounds가 영역 밖으로 나간다).
        let vis = self.visible_rect();
        if vis.h <= 0 || vis.w <= 0 {
            self.rows_cache = self.screen_rows();
            return;
        }
        dc.fill_rect(vis, th.panel_bg);
        dc.fill_rect(Rect::new(b.right() - 1, vis.y, 1, vis.h), th.border);
        dc.select_font(FontSlot::Base, false);
        let th_txt = dc.text_height();
        let asc = dc.text_ascent();
        // 행 높이·셰브론·칩은 글꼴 높이에 비례(글꼴을 키우면 같이 커진다).
        self.row_px = th_txt + (7.0 * s).round() as i32;
        let row_h = self.row_h();
        let indent = (INDENT * s).round() as i32;
        let chip = (th_txt as f32 * 0.55).round() as i32;
        self.rows_cache = self.screen_rows();
        let rows = std::mem::take(&mut self.rows_cache);
        let first = ((vis.y - b.y + self.scroll) / row_h.max(1)).max(0) as usize;
        let sx = self.scroll_x;
        let mut content_w = 0;
        for (pos, (node, parent)) in rows.iter().enumerate().skip(first) {
            let y = b.y + pos as i32 * row_h - self.scroll;
            if y >= vis.bottom() {
                break;
            }
            let rr = Rect::new(b.x, y, b.w, row_h).intersection(&vis);
            if rr.h <= 0 {
                continue;
            }
            let ty = dc.text_center_y(y, row_h);
            // 글리프 시각 중심(대문자·한글 몸통) — 셰브론·칩을 여기에 맞춘다(사용자 09-15 "폰트 기준 세로 중앙").
            let vcy = ty + (asc as f32 * 0.62).round() as i32;
            match node {
                None => {
                    // 상태 행: 로딩 중 / 오류(클릭 = 재시도).
                    let depth = self.depth_of(*parent) + 1 + self.base_depth();
                    let x = b.x - sx + ((depth as f32 * INDENT + 8.0) * s).round() as i32;
                    match self.nodes[*parent].state {
                        LoadState::Loading => {
                            // "Loading" + 점 0~3개(300ms 단계) — 비동기 로드 중임이 보이게(nexa-dir2 · 사용자 09-15).
                            let base = t(Msg::ExpLoading).trim_end_matches('…');
                            let dots = ".".repeat((self.dots_step % 4) as usize);
                            dc.text(x, ty, rr, &format!("{base}{dots}"), th.text_dim);
                        }
                        LoadState::Error => {
                            let e = self.err_of(*parent).unwrap_or("");
                            let msg = format!("⚠ {}", e.lines().next().unwrap_or(""));
                            dc.text(x, ty, rr, &msg, th.warn);
                        }
                        _ => {}
                    }
                }
                Some(i) => {
                    let n = &self.nodes[*i];
                    // 용량 글(사용자 09-30) — 아래의 가변 차용(아이콘 캐시) 전에 미리.
                    let size_txt = self.size_text(*i, *parent);
                    if self.selected == Some(*i) {
                        dc.fill_rect(
                            rr,
                            if self.focused {
                                th.sel_bg
                            } else {
                                th.sel_bg_inactive
                            },
                        );
                    } else if self.selected.is_none() && self.caret == Some(*i) {
                        dc.stroke_round_rect(rr, 0, th.text_dim, 1.0);
                    } else {
                        // 방금 생긴 객체 = 옅은 강조가 서서히 사라진다(선택은 옮기지 않는다 · docs/57 D-110).
                        if let Some((_, until)) = self.fresh.iter().find(|(f, _)| f == i) {
                            let left = until.saturating_sub(self.now_hint) as f32
                                / self.highlight_ms.max(1) as f32;
                            dc.fill_rect_alpha(rr, th.accent, 0.22 * left.clamp(0.0, 1.0));
                        }
                        // 호버 = 전경색을 알파로 덮어 서서히(진행도 × 토큰 알파).
                        let ha = hover_alpha(false, self.hover_fade.value(*i));
                        if ha > 0.0 {
                            dc.fill_rect_alpha(rr, th.text, ha);
                        }
                    }
                    let gx = b.x - sx
                        + (((usize::from(n.depth) + self.base_depth()) as f32 * INDENT + 4.0) * s)
                            .round() as i32;
                    // 셰브론(nexa-dir2 파일 그리드와 같은 부품 · 사용자 09-15) — 읽어서 자식이 없으면 그리지 않는다.
                    let empty_loaded = n.state == LoadState::Loaded && n.children.is_empty();
                    // ★ 부분적으로 잘린 행(위로 반쯤 스크롤된 첫 행 · 상태줄에 걸린 마지막 행)도 셰브론·아이콘을 **클립해서** 그린다
                    //   — 종전(09-15)엔 셰브론에 클립이 없어 아예 건너뛰었고, 그래서 반 줄만 올려도 ANONYMOUS의 셰브론·아이콘이
                    //   사라졌다(사용자 09-19 캡처). 이제 `draw_chevron_90_in(.., Some(rr))` · 아이콘은 원래 `rr`로 클립.
                    if n.expandable && !empty_loaded {
                        let cw = th_txt.max(10); // 사용자 09-15: 글꼴 높이의 1.0배
                        let chev = Rect::new(gx, vcy - cw / 2, cw, cw);
                        // 색: 접힘 = 진한 회색 · 마우스 오버 또는 펼침 = 본문색(검정) (사용자 09-15).
                        let color = if n.expanded || self.hover == Some(*i) {
                            th.text
                        } else {
                            th.text_dim
                        };
                        nexa_ctl::controls::draw_chevron_90_in(
                            dc,
                            chev,
                            color,
                            n.expanded,
                            Some(rr),
                        );
                    }
                    // ★ 빈 자리 "접속 안 됨"(키 없는 칸의 루트 · 사용자 10-12 "연결됐을 때와 같은 위치"): 서버 헤더
                    //   (`paint_server_header`)와 **같은 기하** = 셰브론 자리 없이 왼쪽 여백 8 px · 아이콘 슬롯 1.35×sz · 간격 6.
                    // 루트 여부는 미리(아래 그리기 호출이 `self`를 가변 차용해 `n`을 뒤에서 다시 못 쓴다).
                    let is_root = matches!(n.kind, Kind::Root);
                    let placeholder =
                        matches!(n.kind, Kind::Root) && !self.grouped && self.conn_desc.is_empty();
                    let mut x = if placeholder {
                        b.x - sx + (8.0 * s).round() as i32
                    } else {
                        gx + (16.0 * s).round() as i32
                    };
                    // 아이콘(설정 켬 · DBMS/스키마/폴더/종류별 · 글꼴 높이 크기) 또는 색 칩(끔).
                    if self.icons_on {
                        if let Some((k, rgb)) = self.icon_for(n) {
                            let sz = (ICON_BASE_PX * self.font_px / ICON_REF_FONT_PX * s)
                                .round()
                                .max(8.0) as i32;
                            let dst = Rect::new(x, vcy - sz / 2, sz, sz);
                            let mut adv = sz;
                            if matches!(n.kind, Kind::Root)
                                && !self.grouped
                                && !self.conn_desc.is_empty()
                            {
                                // ★ 서버 루트 = DBMS 그림(dbms_icons · 64 px 원본 · 사용자 10-04) — 루트만 조금 크게(1.35배).
                                adv = self.draw_brand(dc, th, x, vcy, sz, rr);
                            } else if placeholder {
                                // ★ 빈 자리 "접속 안 됨"(사용자 10-12 "서버 헤더와 같은 레벨 · 같은 위치 · 아이콘은 연결 행 크기"):
                                //   헤더와 같은 슬롯(1.35×sz → 글자 x가 헤더와 같다) 안에 연결 행 크기(sz)의 작은 그림을 가운데.
                                let slot = ((sz as f32) * 1.35).round() as i32;
                                let dst = Rect::new(x + (slot - sz) / 2, vcy - sz / 2, sz, sz);
                                let img = self.brand_image(th.is_dark, dbms_icons::Src::Small, sz);
                                dc.image_scaled(dst, &img, rr);
                                adv = slot;
                            } else if matches!(n.kind, Kind::Root) {
                                // ★ 연결 행(묶음 모드) = 같은 DBMS의 작은 그림(20 px 원본 · 사용자 10-04).
                                let img = self.brand_image(th.is_dark, dbms_icons::Src::Small, sz);
                                dc.image_scaled(dst, &img, rr);
                            } else {
                                // ★ 유효성 배지(83 §2 · DBeaver 관례): INVALID = 아이콘 오른쪽 아래 빨간 점(흰 테).
                                let invalid =
                                    matches!(&n.kind, Kind::Object(o) if o.st == ObjSt::Invalid);
                                let img = self.icon_image(k, rgb, sz);
                                dc.image_scaled(dst, &img, rr);
                                {
                                    if invalid {
                                        let r = ((sz as f32) * 0.22).round().max(2.0) as i32;
                                        let cx = dst.x + dst.w - r;
                                        let cy = dst.y + dst.h - r;
                                        let ring =
                                            Rect::new(cx - r - 1, cy - r - 1, 2 * r + 2, 2 * r + 2)
                                                .intersection(&rr);
                                        dc.fill_round_rect(ring, r + 1, th.panel_bg);
                                        let dot = Rect::new(cx - r, cy - r, 2 * r, 2 * r)
                                            .intersection(&rr);
                                        dc.fill_round_rect(dot, r, th.danger);
                                    }
                                }
                            }
                            x += adv + (6.0 * s).round() as i32;
                        }
                    } else if let Kind::Object(o) = &n.kind {
                        let cr = Rect::new(x, vcy - chip / 2, chip, chip);
                        let color = if o.st == ObjSt::Invalid {
                            th.danger
                        } else {
                            kind_color(o.kind, th)
                        };
                        dc.fill_round_rect(cr, 2, color);
                        x += chip + (6.0 * s).round() as i32;
                    } else if let Kind::Column(_) | Kind::Item(_) = &n.kind {
                        let cr = Rect::new(x + 2, vcy - chip / 4, chip / 2, chip / 2);
                        dc.fill_round_rect(cr, 2, th.text_dim);
                        x += chip + (6.0 * s).round() as i32;
                    }
                    let (label, sub) = self.label(*i);
                    // 메뉴와 같은 글꼴·크기·굵기(DBeaver 캡처 기준 · 사용자 09-15) — 굵게 없음.
                    dc.select_font(FontSlot::Base, false);
                    // ★ 검색창 일치 강조(docs/28 §7): 첫 질의 낱말 자리에 옅은 강조색 띠.
                    if !self.filter_tokens.is_empty() {
                        if let Some((b0, b1)) = self.label_hit(*i) {
                            if b1 > b0 {
                                let w0 = dc.text_width(&label[..b0]);
                                let w1 = dc.text_width(&label[b0..b1]);
                                let hr = Rect::new(x + w0, ty, w1, th_txt).intersection(&rr);
                                dc.fill_rect_alpha(hr, th.accent, 0.28);
                            }
                        }
                    }
                    dc.text(x, ty, rr, &label, th.text);
                    let lw = dc.text_width(&label);
                    dc.select_font(FontSlot::Base, false);
                    let mut right = x + lw;
                    let sub_x = x + lw + (8.0 * s).round() as i32;
                    if !sub.is_empty() {
                        let color = if sub == "INVALID" {
                            th.danger
                        } else {
                            th.text_dim
                        };
                        let sx0 = sub_x;
                        dc.text(sx0, ty, rr, &sub, color);
                        right = sx0 + dc.text_width(&sub);
                    }
                    // ★ 전용 세션 칩 'P'(편집기 탭 배지 P와 같은 뜻·강조색) — 묶음 모드 연결 행 **맨 뒤**(사용자 10-13 "정보를 보여 준
                    //   뒤에 P 아이콘") · 개수·이름은 툴팁.
                    if is_root && self.grouped && !self.private_tabs.is_empty() {
                        let chip = "P".to_string();
                        // 보통 굵기(사용자 10-13 "Bold 해제" · 편집기 탭 배지와 같은 스타일).
                        dc.select_font(FontSlot::Base, false);
                        let pw = dc.text_width(&chip);
                        let ch = th_txt.max(10);
                        let cw = pw + (6.0 * s).round() as i32;
                        let cx = right + (8.0 * s).round() as i32;
                        let cr = Rect::new(cx, vcy - ch / 2, cw, ch);
                        dc.fill_round_rect_alpha(cr, (cw / 4).max(2), th.accent, 0.16);
                        let cty = dc.text_center_y(cr.y, cr.h);
                        dc.text(cr.x + (cw - pw) / 2, cty, rr, &chip, th.accent);
                        dc.select_font(FontSlot::Base, false);
                        right = cr.right();
                    }
                    // ★ 소스 읽는 중(사용자 11-24): 그 행 오른쪽 끝에 움직이는 점(용량 글 자리 · 읽는 동안은 용량 대신).
                    let busy = self.source_busy(&self.nodes[*i]);
                    if busy {
                        let dots = "•".repeat(1 + (self.dots_step % 3) as usize);
                        let w = dc.text_width("•••");
                        let dx = rr.right() - (10.0 * s).round() as i32 - w;
                        dc.text(dx, ty, rr, &dots, th.accent);
                    }
                    // ★ 용량(사용자 09-30 · DBeaver식): 행 오른쪽 끝에 흐리게 · 라벨과 겹치면 생략.
                    if let Some((sz, unit, partial)) = size_txt.filter(|_| !busy) {
                        // 보조(Status) 글꼴보다 1pt(≈1.33px) 더 작게(사용자 09-30) · 단위별 색(텍스트 색만).
                        //   증분 = 논리 px(배율은 그리기 쪽이 곱한다 · 10-02 — 여기서 또 곱하면 2배율에서 두 배로 줄어든다).
                        dc.select_font_sized(FontSlot::Status, false, -(4.0 / 3.0));
                        let w = dc.text_width(&sz);
                        let sx0 = rr.right() - (10.0 * s).round() as i32 - w;
                        if sx0 > right + (12.0 * s).round() as i32 {
                            let sty = dc.text_center_y(y, row_h);
                            // 미확정(`+`)도 자기 단위 색(사용자 09-30).
                            let _ = partial;
                            dc.text(sx0, sty, rr, &sz, Self::size_color(unit, th));
                        }
                        dc.select_font(FontSlot::Base, false);
                    }
                    // 내용 폭 = 가장 긴 행의 오른쪽 끝(스크롤 되돌린 값) + 여백.
                    content_w = content_w.max(right + sx - b.x + (12.0 * s).round() as i32);
                    let _ = indent;
                }
            }
        }
        // 보이는 행만 쟀으므로 줄어들 때는 천천히(스크롤 중 폭이 요동치지 않게) · 늘 때는 즉시.
        self.content_w = if content_w >= self.content_w {
            content_w
        } else {
            self.content_w.max(content_w)
        };
        // 이어 붙인 트리(창이 주어짐)에서는 공용 스크롤바를 호스트가 그린다.
        if self.clip.is_none() {
            self.bars
                .paint(dc, th, b, b.w, self.content_h().max(b.h), 0, self.scroll, s);
        }
        // (우클릭 메뉴는 `paint_menu` — 호스트가 모든 서버의 트리를 그린 뒤에 그린다.)
        self.rows_cache = rows;
    }
}

#[cfg(test)]
mod blockers_tests {
    #![allow(clippy::unwrap_used)]
    use super::blockers_sql;
    use nsql_core::Dialect;

    /// docs/56 L3 — 방언별 막힘 질의: 숫자 id만 · 지원 방언만 · id가 문장에 그대로 들어간다.
    #[test]
    fn blockers_sql_per_dialect_and_id_validation() {
        let o = blockers_sql(Dialect::Oracle, "123").unwrap();
        assert!(o.contains("v$session") && o.contains("blocking_session = 123"));
        let p = blockers_sql(Dialect::Postgres, " 4567 ").unwrap();
        assert!(p.contains("pg_blocking_pids") && p.contains("4567 = ANY"));
        assert!(blockers_sql(Dialect::Mssql, "55")
            .unwrap()
            .contains("blocking_session_id = 55"));
        assert!(blockers_sql(Dialect::Mysql, "9")
            .unwrap()
            .contains("blocking_pid = 9"));
        assert!(
            blockers_sql(Dialect::Sqlite, "1").is_none(),
            "SQLite = 해당 없음"
        );
        assert!(blockers_sql(Dialect::Oracle, "").is_none());
        assert!(
            blockers_sql(Dialect::Oracle, "1; DROP TABLE t").is_none(),
            "숫자가 아니면 거부"
        );
    }
}

/// ★ 우클릭 ▸ "이름 복사"가 넣을 글자(㉞ · 10-02): 메뉴가 그 항목을 보이는 종류(스키마 · 객체 · 컬럼 · 잎 · **SQL Server DB**)는
///   전부 Some — 종전엔 DB 노드가 빠져 빈 이름 = 무동작이었다. 묶음·폴더·루트는 None(메뉴에도 없음).
/// 전체 이름 조각(순수 · 10-10): 객체 = [DB(SQL Server · 알 때)] · 스키마 · 이름 · 컬럼/하위 항목 = 주인 객체 조각 + 이름(패키지 멤버 =
/// `스키마.패키지.멤버`) · 스키마/DB = 그 하나 · 그 밖 = 없음. 인용은 호출자가 조각마다.
fn full_name_parts(
    d: Dialect,
    kind: &NodeKind,
    parent: Option<(&ObjectInfo, SubKind)>,
) -> Vec<String> {
    fn obj(d: Dialect, o: &ObjectInfo) -> Vec<String> {
        let mut v = Vec::new();
        if d == Dialect::Mssql && !o.db.is_empty() {
            v.push(o.db.clone());
        }
        if !o.schema.is_empty() {
            v.push(o.schema.clone());
        }
        // 패키지 멤버를 주인으로 가진 잎(Arguments)은 이름이 `PKG.MEMBER` — 조각으로 가른다.
        v.extend(o.name.split('.').map(str::to_string));
        v
    }
    match kind {
        NodeKind::Schema(s) => vec![s.clone()],
        NodeKind::Database(db) => vec![db.clone()],
        NodeKind::Object(o) => obj(d, o),
        NodeKind::Column(c) => match parent {
            Some((o, _)) => {
                let mut v = obj(d, o);
                v.push(c.name.clone());
                v
            }
            None => vec![c.name.clone()],
        },
        NodeKind::Item(it) => match parent {
            Some((o, _)) => {
                let mut v = obj(d, o);
                v.push(it.name.clone());
                v
            }
            None => vec![it.name.clone()],
        },
        // ★ 폴더류(10-15 "각 객체별 확장 가능한 형태"): 종류 폴더 = 스키마.라벨 · 하위 폴더 = 주인.라벨 · 묶음 = DB.라벨.
        NodeKind::Folder { schema, kind } => {
            let mut v = Vec::new();
            if !schema.is_empty() {
                v.push(schema.clone());
            }
            v.push(folder_label(Some(d), *kind));
            v
        }
        NodeKind::Sub { owner, sub } => {
            let mut v = obj(d, owner);
            v.push(t(sub_msg(*sub)).to_string());
            v
        }
        NodeKind::Group { db, group } => {
            let mut v = Vec::new();
            if let Some(db) = db {
                v.push(db.clone());
            }
            v.push(t(group_msg(*group)).to_string());
            v
        }
        NodeKind::Root | NodeKind::Tomb => Vec::new(),
    }
}

/// 메뉴 항목에 아이콘을 붙이고(id → 그림) "이름 복사" 라벨을 Shift에 맞춘다(10-10). 아이콘 설정이 꺼져 있으면 그림을 만들지 않는다.
fn decorate_menu(items: Vec<CtxItem>, shift: bool) -> Vec<CtxItem> {
    let icons_on = nexa_ctl::controls::ctxmenu::menu_icons_enabled();
    relabel_copy(items, shift)
        .into_iter()
        .map(|it| {
            let id = match &it {
                CtxItem::Item { id, .. } if icons_on => Some(id.clone()),
                _ => None,
            };
            match id {
                Some(id) => {
                    let ic = menu_icon_for(&id);
                    it.with_icon(ic)
                }
                None => it,
            }
        })
        .collect()
}

/// "copy" 항목의 라벨 = Shift면 전체 이름 복사.
fn relabel_copy(items: Vec<CtxItem>, shift: bool) -> Vec<CtxItem> {
    items
        .into_iter()
        .map(|it| match it {
            CtxItem::Item {
                id,
                enabled,
                icon,
                shortcut,
                sub,
                emph,
                marks,
                children,
                checked,
                active,
                mark,
                ..
            } if id == "copy" => CtxItem::Item {
                id,
                label: t(if shift {
                    Msg::ExpCopyFullName
                } else {
                    Msg::ExpCopyName
                })
                .to_string(),
                enabled,
                icon,
                shortcut,
                sub,
                emph,
                danger: false,
                marks,
                children,
                checked,
                active,
                mark,
            },
            other => other,
        })
        .collect()
}

/// 메뉴 id → 아이콘(탐색기 도형 또는 툴바·Material 글리프 · 없으면 `None`).
fn menu_icon_for(id: &str) -> Option<nexa_ctl::controls::ctxmenu::MenuIcon> {
    use crate::toolicons as ti;
    let kind_icon = |k: IconKind| {
        let img = exp_icons::image(k, k.color());
        let alpha: Vec<u8> = img.rgba.chunks(4).map(|p| p[3]).collect();
        nexa_ctl::controls::ctxmenu::MenuIcon {
            w: img.w,
            h: img.h,
            alpha: alpha.into(),
            rgba: Some(img.rgba.into()),
        }
    };
    Some(match id {
        "select" => kind_icon(IconKind::Table),
        "import" => ti::mi_upload(),
        "source" | "body" => ti::mi_code(),
        "gen" => ti::mi_data_object(),
        "copy" => ti::mi_copy(),
        "drop" | "remove" => ti::mi_delete(),
        "refresh" | "refresh_meta" => ti::mi_refresh(),
        "sizes" => ti::mi_db(),
        "connect" => ti::mi_connect(),
        "disconnect" => ti::mi_disconnect(),
        "newtab" => ti::mi_add(),
        _ => return None,
    })
}

fn copy_name_of(kind: &NodeKind) -> Option<String> {
    match kind {
        NodeKind::Schema(s) => Some(s.clone()),
        NodeKind::Object(o) => Some(o.name.clone()),
        NodeKind::Column(c) => Some(c.name.clone()),
        NodeKind::Item(it) => Some(it.name.clone()),
        NodeKind::Database(d) => Some(d.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod refresh_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nsql_core::{DdlKind, DdlTarget, DdlVerb};

    /// ★ 전체 이름 조각(10-10): Oracle 객체 = 스키마.이름 · 패키지 멤버 = 스키마.패키지.멤버 · SQL Server = DB.스키마.이름 · 컬럼 = 주인 + 컬럼 ·
    /// Arguments 주인(`PKG.MEMBER`)은 조각으로 갈린다 · 루트·묶음 = 없음.
    #[test]
    fn full_name_parts_per_kind_and_dialect() {
        let pkg = ObjectInfo {
            db: String::new(),
            schema: "APPDB_SB".into(),
            name: "PKG_STAT_GATHER_BSY".into(),
            kind: ObjectKind::Package,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        };
        assert_eq!(
            full_name_parts(Dialect::Oracle, &NodeKind::Object(pkg.clone()), None),
            vec!["APPDB_SB", "PKG_STAT_GATHER_BSY"]
        );
        let member = nsql_catalog::SubItem {
            name: "PRC_RUN_ALL".into(),
            detail: "#2".into(),
            icon: nsql_catalog::SubIcon::Procedure,
            status: String::new(),
        };
        assert_eq!(
            full_name_parts(
                Dialect::Oracle,
                &NodeKind::Item(member),
                Some((&pkg, SubKind::Procedures))
            ),
            vec!["APPDB_SB", "PKG_STAT_GATHER_BSY", "PRC_RUN_ALL"]
        );
        let ms = ObjectInfo {
            db: "PLANDB_MS".into(),
            schema: "dbo".into(),
            name: "SP_RUN".into(),
            kind: ObjectKind::Procedure,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        };
        assert_eq!(
            full_name_parts(Dialect::Mssql, &NodeKind::Object(ms.clone()), None),
            vec!["PLANDB_MS", "dbo", "SP_RUN"]
        );
        // 다른 방언은 DB 조각을 쓰지 않는다.
        assert_eq!(
            full_name_parts(Dialect::Postgres, &NodeKind::Object(ms), None),
            vec!["dbo", "SP_RUN"]
        );
        assert!(full_name_parts(Dialect::Oracle, &NodeKind::Root, None).is_empty());
        // ★ 폴더류(10-15 "각 객체별 확장 가능한 형태"): 종류 폴더 = 스키마.라벨 · 하위 폴더 = 주인.라벨 · 묶음 = DB.라벨.
        let folder = NodeKind::Folder {
            schema: "HR".into(),
            kind: ObjectKind::Table,
        };
        assert_eq!(
            full_name_parts(Dialect::Oracle, &folder, None),
            vec![
                "HR".to_string(),
                folder_label(Some(Dialect::Oracle), ObjectKind::Table)
            ]
        );
        let owner = ObjectInfo {
            db: "PLANDB_MS".into(),
            schema: "dbo".into(),
            name: "T".into(),
            kind: ObjectKind::Table,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        };
        let sub = NodeKind::Sub {
            owner: Box::new(owner),
            sub: SubKind::Indexes,
        };
        assert_eq!(
            full_name_parts(Dialect::Mssql, &sub, None),
            vec![
                "PLANDB_MS".to_string(),
                "dbo".to_string(),
                "T".to_string(),
                t(sub_msg(SubKind::Indexes)).to_string()
            ]
        );
        let grp = NodeKind::Group {
            db: Some("PLANDB_MS".into()),
            group: GroupKind::Security,
        };
        assert_eq!(
            full_name_parts(Dialect::Mssql, &grp, None),
            vec![
                "PLANDB_MS".to_string(),
                t(group_msg(GroupKind::Security)).to_string()
            ]
        );
        // 라벨 전환: Shift = 전체 이름 복사 · 아니면 이름 복사 · 다른 항목은 그대로.
        let items = vec![CtxItem::item("copy", "x"), CtxItem::item("refresh", "r")];
        let on = relabel_copy(items.clone(), true);
        let CtxItem::Item { label, .. } = &on[0] else {
            panic!()
        };
        assert_eq!(label, &t(Msg::ExpCopyFullName).to_string());
        let off = relabel_copy(items, false);
        let CtxItem::Item { label, .. } = &off[0] else {
            panic!()
        };
        assert_eq!(label, &t(Msg::ExpCopyName).to_string());
        let CtxItem::Item { label, .. } = &off[1] else {
            panic!()
        };
        assert_eq!(label, "r");
    }

    /// ㉞(사용자 10-02): SSMS DB 노드의 "이름 복사" = DB 이름 · 메뉴에 그 항목이 있는 종류는 전부 Some · 묶음·루트는 None.
    #[test]
    fn copy_name_covers_every_kind_that_shows_the_menu_item() {
        assert_eq!(
            copy_name_of(&NodeKind::Database("CUSTC_DEMO".into())).as_deref(),
            Some("CUSTC_DEMO")
        );
        assert_eq!(
            copy_name_of(&NodeKind::Schema("HR".into())).as_deref(),
            Some("HR")
        );
        assert_eq!(copy_name_of(&NodeKind::Root), None);
        assert_eq!(
            copy_name_of(&NodeKind::Group {
                group: GroupKind::Databases,
                db: None
            }),
            None
        );
    }

    /// ㉝-b(사용자 10-02): DB 용량(용량 확인)이 하위 합계보다 우선 — MC/DC 네 짝.
    #[test]
    fn db_size_pick_prefers_file_size_over_used_sum() {
        // 용량 확인 값만 → 확정(`+` 없음).
        assert_eq!(Explorer::db_size_pick(Some(100), None), Some((100, false)));
        // 둘 다 → 용량 확인 값(하위 합계가 더 커도 · 덮어쓰기).
        assert_eq!(
            Explorer::db_size_pick(Some(100), Some(999)),
            Some((100, false))
        );
        // 하위 합계만 → 합계 `+`.
        assert_eq!(Explorer::db_size_pick(None, Some(7)), Some((7, true)));
        // 둘 다 없음 → 표시 없음.
        assert_eq!(Explorer::db_size_pick(None, None), None);
    }

    fn node(kind: NodeKind, depth: usize) -> Node {
        Node {
            expandable: !matches!(kind, NodeKind::Column(_) | NodeKind::Item(_)),
            kind,
            depth,
            children: Vec::new(),
            expanded: false,
            state: LoadState::Idle,
        }
    }

    fn obj(name: &str) -> NodeKind {
        NodeKind::Object(ObjectInfo {
            db: String::new(),
            schema: "HR".into(),
            name: name.into(),
            kind: ObjectKind::Table,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        })
    }

    /// 루트 → HR 스키마 → Tables(읽음: A·B·C) + Views(안 읽음) 한 벌.
    /// 객체 노드 아래 하위 폴더 노드(83 §1 · 시험용).
    fn sub_of(ex: &Explorer, obj: usize, sub: SubKind) -> Node {
        let NodeKind::Object(o) = &ex.full(obj) else {
            panic!("not an object");
        };
        node(
            NodeKind::Sub {
                owner: Box::new(o.clone()),
                sub,
            },
            ex.depth_of(obj) + 1,
        )
    }

    fn sample() -> (Explorer, usize, usize) {
        let mut ex = Explorer::new(Box::new(|| {}), true);
        ex.dialect = Some(Dialect::Oracle);
        ex.conn_desc = "oracle://hr@host/db".into();
        ex.nodes[0].state = LoadState::Loaded;
        ex.nodes[0].expanded = true;
        ex.set_children(0, vec![node(NodeKind::Schema("HR".into()), 1)]);
        let schema = ex.nodes[0].children[0];
        ex.set_children(
            schema,
            vec![
                node(
                    NodeKind::Folder {
                        schema: "HR".into(),
                        kind: ObjectKind::Table,
                    },
                    2,
                ),
                node(
                    NodeKind::Folder {
                        schema: "HR".into(),
                        kind: ObjectKind::View,
                    },
                    2,
                ),
            ],
        );
        let tables = ex.nodes[schema].children[0];
        ex.set_children(
            tables,
            vec![node(obj("A"), 3), node(obj("B"), 3), node(obj("C"), 3)],
        );
        (ex, schema, tables)
    }

    /// T-184 S2 · S3: 압축 저장 ↔ 조립 — 붙인 객체의 `object_info` 가 넣은 `ObjectInfo` 와 필드 단위로 같다(조상에서 얻는 값 ·
    /// 덮어쓰기 · 드문 값) · 하위 폴더의 주인 = 부모에서 조립(사본 0) · 떼어 낸 자리 = 빈 자리이고 늦은 응답이 아무것도 바꾸지 않는다.
    #[test]
    fn packed_objects_assemble_to_the_original_info() {
        let (mut ex, _schema, tables) = sample();
        let mk = |db: &str, schema: &str, name: &str, status: &str, modified: &str, extra: &str| {
            ObjectInfo {
                db: db.into(),
                schema: schema.into(),
                name: name.into(),
                kind: ObjectKind::Table,
                status: status.into(),
                modified: modified.into(),
                extra: extra.into(),
            }
        };
        let cases = vec![
            mk("", "HR", "A", "", "", ""),
            mk("", "HR", "B", "VALID", "2026-01-01 10:00", ""),
            mk("", "HR", "C", "INVALID", "", "(a int)"),
            mk("", "HR", "D", "DISABLED", "x", "D"),
            mk("", "", "E", "", "", ""),
            mk("OTHERDB", "dbo", "F", "", "", "F2"),
            mk("", "hr", "G", "", "", ""),
            mk("", "HR", "한글", "valid", "", ""),
        ];
        ex.set_children(
            tables,
            cases
                .iter()
                .cloned()
                .map(|o| node(NodeKind::Object(o), 3))
                .collect(),
        );
        let kids = ex.nodes[tables].children.clone();
        assert_eq!(kids.len(), cases.len());
        let got: Vec<ObjectInfo> = kids.iter().filter_map(|&k| ex.object_info(k)).collect();
        for o in &cases {
            assert!(got.contains(o), "조립이 원본과 다르다: {o:?} · {got:?}");
        }
        let at = |name: &str| {
            kids.iter()
                .copied()
                .find(|&k| matches!(&ex.nodes[k].kind, Kind::Object(t) if &*t.name == name))
                .expect(name)
        };
        // 디프 열쇠: 저장 꼴에서 바로 만든 글 = 조립한 꼴의 글(전 노드).
        for i in 0..ex.nodes.len() {
            assert_eq!(
                slot_key(&ex.nodes[i].kind),
                node_key(&ex.full(i)),
                "node {i}"
            );
        }
        // 흔한 객체(조상과 같은 스키마 · 드문 값 없음) · 부가 = 이름 은 상자 없이.
        assert!(matches!(&ex.nodes[at("A")].kind, Kind::Object(t) if t.more.is_none()));
        assert!(
            matches!(&ex.nodes[at("D")].kind, Kind::Object(t) if t.extra_is_name && t.extra() == "D")
        );
        assert!(std::mem::size_of::<Slot>() <= 72);
        // 하위 폴더의 주인 = 부모에서 조립 · 따로 든 사본 0.
        let f = at("F");
        let sub_node = sub_of(&ex, f, SubKind::Columns);
        ex.set_children(f, vec![sub_node]);
        let sub = ex.nodes[f].children[0];
        assert_eq!(ex.sub_owner(sub), ex.object_info(f));
        assert_eq!(ex.sub_owner(sub).as_ref(), Some(&cases[5]));
        assert!(ex.owner_over.is_empty());
        assert_eq!(ex.parent_of(sub), Some(f));
        // 떼어 낸 가지 = 빈 자리(힙 0 · 부모 없음) · 그 자리로 온 늦은 응답은 아무것도 바꾸지 않는다.
        ex.set_children(tables, vec![node(obj("Z"), 3)]);
        assert!(matches!(ex.nodes[f].kind, Kind::Tomb));
        assert!(matches!(ex.nodes[sub].kind, Kind::Tomb));
        assert_eq!(ex.parent_of(sub), None);
        assert!(matches!(ex.full(sub), NodeKind::Tomb));
        let n = ex.nodes.len();
        ex.set_children(sub, vec![node(obj("LATE"), 5)]);
        ex.diff_children(f, vec![node(obj("LATE"), 4)]);
        ex.set_error(sub, "late".into());
        assert_eq!(ex.nodes.len(), n, "떼어 낸 자리에 자식이 달렸다");
        assert!(ex.nodes[sub].children.is_empty() && ex.nodes[f].children.is_empty());
        assert_eq!(ex.nodes[sub].state, LoadState::Idle);
        assert!(!ex.nodes[sub].expanded && ex.err_text.is_empty());
        let st = ex.tree_stat();
        assert_eq!(st.str_detached, 0, "떼어 낸 자리의 문자열이 남았다");
        assert_eq!(st.owner_copies, 0);
    }

    /// ★ 메뉴 대상 고정(데이터 보호): A 에서 메뉴를 연 뒤 응답이 선택을 B 로 옮기면(현재 스키마 따라가기 · 찾아가기) 고른 Delete 는
    /// **실행되지 않는다**(고치기 전 = B 의 DropObject). 선택이 그대로면 A 로 나간다.
    #[test]
    fn menu_pick_refuses_when_selection_moved_while_open() {
        let (mut ex, _schema, tables) = sample();
        ex.set_children(tables, vec![node(obj("A"), 3), node(obj("B"), 3)]);
        let (a, b) = (ex.nodes[tables].children[0], ex.nodes[tables].children[1]);
        let drops = |ex: &mut Explorer| -> Vec<String> {
            ex.take_actions()
                .into_iter()
                .filter_map(|x| match x {
                    ExplorerAction::DropObject { owner, .. } => Some(owner.name),
                    _ => None,
                })
                .collect()
        };
        ex.take_actions();
        ex.selected = Some(a);
        ex.menu_mark_target();
        ex.reveal_select(b);
        ex.menu_chosen("drop");
        let acts = ex.take_actions();
        assert!(
            !acts
                .iter()
                .any(|x| matches!(x, ExplorerAction::DropObject { .. })),
            "선택이 옮겨졌는데 삭제가 나갔다"
        );
        assert!(
            acts.iter().any(|x| matches!(x, ExplorerAction::Status(_))),
            "안내 없음"
        );
        // 선택이 그대로면 그 대상으로.
        ex.selected = Some(a);
        ex.menu_mark_target();
        ex.menu_chosen("drop");
        assert_eq!(drops(&mut ex), vec!["A".to_string()]);
        // 같은 대상이 다시 읽혀 자리(인덱스)가 바뀌어도 값이 같으면 실행.
        ex.selected = Some(a);
        ex.menu_mark_target();
        ex.set_children(tables, vec![node(obj("A"), 3), node(obj("B"), 3)]);
        ex.selected = Some(ex.nodes[tables].children[0]);
        ex.menu_chosen("drop");
        assert_eq!(drops(&mut ex), vec!["A".to_string()]);
    }

    /// T-184 S3 K3: 압축을 막는 묵은 표식이 남지 않는다 — ⓐ 타임아웃을 꺼도(`explorer.timeout = 0`) 응답이 오면 그 노드의
    /// `loading_since` 를 걷는다 ⓑ 재결합은 폴더 완성 대기를 비운다 ⓒ 오프라인 전환은 조용한 다시 읽기 표식을 비운다
    /// ⓓ 트리를 새로 만들면 옛 인덱스를 든 보유처가 전부 빈다.
    #[test]
    fn stale_marks_do_not_outlive_their_requests() {
        // ⓐ
        let (mut ex, _schema, tables) = sample();
        let (tx, rx) = mpsc::channel::<Resp>();
        ex.rx = rx;
        ex.load_timeout_ms = 0;
        ex.nodes[tables].state = LoadState::Loading;
        ex.loading_since.insert(tables, 0);
        ex.node_reqs = 1;
        let _ = tx.send(Resp::Objects {
            gen: ex.gen,
            node: tables,
            r: Ok(vec![]),
        });
        ex.drain();
        ex.tick(1);
        assert!(
            ex.loading_since.is_empty(),
            "ⓐ 응답 뒤 loading_since 가 남았다"
        );
        assert_eq!(ex.node_reqs, 0);
        // ⓑ — 요청은 받는 쪽 없는 통로로(실제 접속 없음).
        let (mut ex, _schema, tables) = sample();
        let (dtx, _drx) = mpsc::channel::<Req>();
        ex.tx = dtx.clone();
        ex.tx_bg = dtx;
        ex.completing = Some(tables);
        ex.complete_q.push_back(tables);
        let spec = ConnectSpec::parse("sqlite:nsql-none.sqlite").unwrap();
        ex.rebind(&spec);
        assert!(
            ex.completing.is_none() && ex.complete_q.is_empty(),
            "ⓑ 재결합 뒤 폴더 완성 대기"
        );
        // ⓒ
        let (mut ex, _schema, tables) = sample();
        ex.soft.insert(tables);
        ex.soft_again.insert(tables);
        ex.soft_redo.insert(tables);
        ex.go_offline();
        assert!(
            ex.soft.is_empty() && ex.soft_again.is_empty() && ex.soft_redo.is_empty(),
            "ⓒ 오프라인 뒤 조용한 다시 읽기 표식"
        );
        // ⓓ
        let (mut ex, _schema, tables) = sample();
        ex.set_children(tables, vec![node(obj("A"), 3), node(obj("B"), 3)]);
        let b = ex.nodes[tables].children[1];
        ex.caret = Some(b);
        ex.last_click = Some((b, Instant::now()));
        ex.drag = Some(TreeDrag {
            node: b,
            press: Point { x: 0, y: 0 },
            cur: Point { x: 0, y: 0 },
            active: false,
        });
        ex.filter_keep = Some(HashSet::from([b]));
        ex.filter_expanded.insert(b);
        ex.rows_cache = vec![(Some(b), tables)];
        ex.loading_since.insert(b, 0);
        ex.menu_target = Some("x".into());
        ex.reset_tree();
        assert!(
            ex.caret.is_none()
                && ex.last_click.is_none()
                && ex.drag.is_none()
                && ex.filter_keep.is_none()
                && ex.filter_expanded.is_empty()
                && ex.rows_cache.is_empty()
                && ex.loading_since.is_empty()
                && ex.menu_target.is_none(),
            "ⓓ 새 트리에 옛 인덱스가 남았다"
        );
        assert_eq!(ex.dangling_refs(), 0);
    }

    fn mssql_sample() -> (Explorer, mpsc::Sender<Resp>) {
        let (mut ex, _schema, _tables) = sample();
        ex.dialect = Some(Dialect::Mssql);
        ex.current_db = Some("APPDB_A".into());
        let (tx, rx) = mpsc::channel::<Resp>();
        ex.rx = rx;
        (ex, tx)
    }

    fn tbl(db: &str, name: &str) -> ObjectInfo {
        ObjectInfo {
            db: db.into(),
            schema: "dbo".into(),
            name: name.into(),
            kind: ObjectKind::Table,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        }
    }

    fn has_obj(ex: &Explorer, name: &str) -> bool {
        ex.meta
            .snapshot()
            .lookup(&ex.meta.names, Some("dbo"), name)
            .is_some()
    }

    /// T-275 D1.a: DB 전환은 스키마 목록 · 급한 컬럼보다 먼저 돈다(종전 = 뒤 → 옛 DB 에서 먼저 돌았다).
    #[test]
    fn use_db_runs_before_catalog_requests() {
        let (ex, _tx) = mssql_sample();
        let use_db = Req::UseDb {
            gen: 0,
            db: "APPDB_B".into(),
            epoch: 1,
        };
        let schemas = Req::Schemas {
            gen: 0,
            node: 0,
            opts: ex.schema_opts,
        };
        assert!(req_prio(&use_db) < req_prio(&schemas));
        assert_eq!(req_prio(&use_db), req_prio(&Req::Close));
    }

    /// T-275 D1.b: 옛 DB 에서 돈 저장소 응답(같은 열쇠 `dbo`)은 전환 뒤의 저장소에 들어가지 않는다 · 새 DB 의 응답은 들어간다 ·
    /// 줄 선 저장소 요청은 전환 때 버릴 대상이다.
    #[test]
    fn late_meta_response_from_old_db_is_dropped() {
        let (mut ex, tx) = mssql_sample();
        let old = ex.db_epoch;
        ex.set_current_db("APPDB_B");
        let late = |name: &str, epoch: u32, gen: u64| {
            stamp_db(
                Resp::ObjectsMeta {
                    gen,
                    schema: "dbo".into(),
                    kind: ObjectKind::Table,
                    r: Ok(vec![tbl("", name)]),
                },
                epoch,
            )
        };
        let _ = tx.send(late("T_OLD", old, ex.gen));
        ex.drain();
        assert!(
            !has_obj(&ex, "T_OLD"),
            "옛 DB 의 늦은 응답이 새 DB 버킷에 들어갔다"
        );
        let _ = tx.send(late("T_NEW", ex.db_epoch, ex.gen));
        ex.drain();
        assert!(has_obj(&ex, "T_NEW"));
        assert!(is_store_req(&Req::DetailMeta {
            gen: 0,
            schema: "dbo".into(),
            table: "T1".into(),
        }));
        assert!(!is_store_req(&Req::Schemas {
            gen: 0,
            node: 0,
            opts: ex.schema_opts,
        }));
    }

    /// T-275 D1.c · D1.e · D4: 전환 때 옛 DB 의 워머 · 코멘트 · 컬럼 대기 표식이 걷히고(상한은 DB 마다 새로) 디스크 캐시 열쇠가
    /// 현재 DB 것으로 바뀐다(되돌아오면 접속 때 열쇠) · **같은 DB 로의 전환은 아무것도 하지 않는다**(대소문자만 달라도).
    #[test]
    fn db_switch_clears_old_db_marks_and_rekeys_disk_cache() {
        let (mut ex, _tx) = mssql_sample();
        ex.cache_id = "k".into();
        ex.cache_db = "APPDB_A".into();
        ex.cache_key = "k".into();
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T1")]);
        let id = ex
            .meta
            .snapshot()
            .lookup(&ex.meta.names, Some("dbo"), "T1")
            .unwrap();
        let mark = |ex: &mut Explorer| {
            ex.warm_q.push_back(id);
            ex.warm_inflight = Some(id);
            ex.warm_sent = 200;
            ex.comment_q.push_back("dbo".into());
            ex.comment_inflight = Some("dbo".into());
            ex.pending_cols.push(("dbo".into(), "T1".into(), true));
            ex.missing_cols.insert("dbo.T1".into());
            ex.watermarks.insert("dbo".into(), "1".into());
            ex.cache_saved = true;
        };
        // D4: 같은 DB = 무동작.
        mark(&mut ex);
        let epoch = ex.db_epoch;
        ex.set_current_db("appdb_a");
        assert!(has_obj(&ex, "T1"), "같은 DB 로의 전환이 메타를 비웠다");
        assert_eq!(
            (ex.db_epoch, ex.warm_sent, ex.cache_saved),
            (epoch, 200, true)
        );
        // 다른 DB.
        ex.set_current_db("APPDB_B");
        assert!(!has_obj(&ex, "T1"));
        assert_eq!(ex.db_epoch, epoch + 1);
        assert!(
            ex.warm_q.is_empty()
                && ex.warm_inflight.is_none()
                && ex.warm_sent == 0
                && ex.comment_q.is_empty()
                && ex.comment_inflight.is_none()
                && ex.pending_cols.is_empty()
                && ex.missing_cols.is_empty()
                && ex.watermarks.is_empty(),
            "옛 DB 의 표식이 남았다"
        );
        assert_ne!(ex.cache_key, "k", "디스크 캐시 열쇠가 접속 때 DB 그대로다");
        assert!(!ex.cache_saved);
        ex.set_current_db("APPDB_A");
        assert_eq!(ex.cache_key, "k");
        assert_ne!(
            disk_key("k", "APPDB_A", Some("APPDB_B")),
            disk_key("k", "APPDB_A", Some("APPDB_C"))
        );
    }

    /// T-275 D1.d: 상세 캐시 열쇠 — 두 DB 의 같은 `스키마.이름` 은 다른 열쇠(전환 없이도 Databases 층에서 난다) ·
    /// 무효화 판정은 그대로 맞는다.
    #[test]
    fn detail_key_separates_same_name_in_two_dbs() {
        let a = DetailTarget::Object(tbl("APPDB_A", "T1")).key();
        let b = DetailTarget::Object(tbl("APPDB_B", "T1")).key();
        assert_ne!(a, b);
        assert!(nsql_run::meta::l3_key_hit(&a, Some("dbo"), Some("T1")));
        assert!(!nsql_run::meta::l3_key_hit(&a, Some("dbo"), Some("T")));
        assert_eq!(DetailTarget::Object(tbl("", "T1")).key(), "o:dbo.T1:Table");
    }

    /// T-275: 다른 DB 의 노드에서 펼친 컬럼은 트리에만 붙고 현재 DB 의 메타(같은 `dbo.T`)를 덮지 않는다 · 현재 DB 의
    /// 노드 것은 들어간다(종전 = DB 를 보지 않고 넣었다).
    #[test]
    fn columns_of_other_db_node_do_not_overwrite_current_meta() {
        let (mut ex, tx) = mssql_sample();
        let col = |name: &str| ColumnInfo {
            name: name.into(),
            data_type: "int".into(),
            nullable: true,
            position: 1,
            default: String::new(),
        };
        let cached = |ex: &Explorer| -> Vec<String> {
            ex.columns_cached(Some("dbo"), "T")
                .unwrap_or_default()
                .into_iter()
                .map(|c| c.name)
                .collect()
        };
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T")]);
        ex.meta_set_columns("dbo", "T", &[col("A_COL")]);
        assert_eq!(cached(&ex), ["A_COL"]);
        let columns_node = |ex: &mut Explorer, db: &str| -> usize {
            ex.set_children(0, vec![node(NodeKind::Object(tbl(db, "T")), 1)]);
            let t = ex.nodes[0].children[0];
            let sub = sub_of(ex, t, SubKind::Columns);
            ex.set_children(t, vec![sub]);
            ex.nodes[t].children[0]
        };
        let b = columns_node(&mut ex, "APPDB_B");
        let _ = tx.send(Resp::Columns {
            gen: ex.gen,
            node: b,
            r: Ok(vec![col("B_COL")]),
        });
        ex.drain();
        assert_eq!(ex.nodes[b].children.len(), 1, "트리 노드에는 붙는다");
        assert_eq!(
            cached(&ex),
            ["A_COL"],
            "다른 DB 의 컬럼이 현재 DB 메타를 덮었다"
        );
        let a = columns_node(&mut ex, "appdb_a");
        let _ = tx.send(Resp::Columns {
            gen: ex.gen,
            node: a,
            r: Ok(vec![col("A_NEW")]),
        });
        ex.drain();
        assert_eq!(cached(&ex), ["A_NEW"]);
    }

    /// T-275: DB 를 모르는 노드(스키마 트리)의 **옛 전환 세대** 응답 — 트리에는 붙고 기다림 표식은 걷히지만 새 DB 의 저장소는
    /// 채우지 않는다(종전 = 옛 DB 의 컬럼 · 목록이 새 DB 의 같은 열쇠에 들어가 다시 읽지도 않았다). 지금 세대의 응답은 들어간다.
    #[test]
    fn late_node_response_from_old_db_does_not_fill_new_meta() {
        let (mut ex, tx) = mssql_sample();
        let col = |name: &str| ColumnInfo {
            name: name.into(),
            data_type: "int".into(),
            nullable: true,
            position: 1,
            default: String::new(),
        };
        let cached = |ex: &Explorer| -> Vec<String> {
            ex.columns_cached(Some("dbo"), "T")
                .unwrap_or_default()
                .into_iter()
                .map(|c| c.name)
                .collect()
        };
        let old = ex.db_epoch;
        ex.set_current_db("APPDB_B");
        assert_ne!(ex.db_epoch, old);
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T")]);
        ex.set_children(0, vec![node(NodeKind::Object(tbl("", "T")), 1)]);
        let t = ex.nodes[0].children[0];
        let sub = sub_of(&ex, t, SubKind::Columns);
        ex.set_children(t, vec![sub]);
        let n = ex.nodes[t].children[0];
        ex.node_reqs = 1;
        ex.loading_since.insert(n, 1);
        let _ = tx.send(stamp_db(
            Resp::Columns {
                gen: ex.gen,
                node: n,
                r: Ok(vec![col("A_COL")]),
            },
            old,
        ));
        ex.drain();
        assert_eq!(ex.nodes[n].children.len(), 1, "트리 노드에는 붙는다");
        assert!(
            cached(&ex).is_empty(),
            "옛 DB 의 컬럼이 새 DB 메타에 들어갔다"
        );
        assert_eq!(ex.node_reqs, 0, "기다림 표식은 걷힌다(압축이 막히지 않게)");
        assert!(!ex.loading_since.contains_key(&n));
        let _ = tx.send(stamp_db(
            Resp::Columns {
                gen: ex.gen,
                node: n,
                r: Ok(vec![col("B_COL")]),
            },
            ex.db_epoch,
        ));
        ex.drain();
        assert_eq!(cached(&ex), ["B_COL"]);

        // 이름 인덱스: 스키마 단위(DB 없음)의 옛 세대 응답은 버리고 · `db:<DB>` 단위는 내용이 맞으니 그대로 받는다.
        let index = |db: Option<&str>| Resp::Index {
            gen: 0,
            schema: String::new(),
            db: db.map(str::to_string),
            r: Ok((Vec::new(), false)),
        };
        assert_eq!(stale_pass(&index(None)), None);
        assert_eq!(stale_pass(&index(Some("APPDB_A"))), Some(false));
        assert!(matches!(
            stamp_db(index(None), 7),
            Resp::InDb { epoch: 7, .. }
        ));
        // 전환 때 스레드 사본: DB 단위는 남기고 스키마 단위는 버린다.
        assert!(keep_on_db_switch(&index_key("", Some("APPDB_A"))));
        assert!(!keep_on_db_switch(&index_key("dbo", None)));
    }

    /// T-264 S1: 재결합이 실패해도 표식이 남지 않는다(남으면 다음 접속 응답이 루트를 펼치지 않고 빠진다).
    #[test]
    fn failed_rebind_does_not_leave_its_mark() {
        let (mut ex, tx) = mssql_sample();
        ex.rebinding = true;
        let _ = tx.send(Resp::Opened {
            gen: ex.gen,
            r: Err("login failed".into()),
        });
        ex.drain();
        assert!(!ex.rebinding);
    }

    fn dbo_cov(ex: &Explorer, kind: ObjectKind) -> Option<nsql_run::meta::Coverage> {
        let dbo = ex.meta.names.find("dbo")?;
        Some(ex.meta.snapshot().coverage(dbo, kind))
    }

    /// T-275 D3: 떠난 DB 의 목록은 보관되고, 되돌아오면 **응답 없이** 바로 있다(낡음 표시 = 다음 요청이 다시 읽는다) ·
    /// 두 DB 의 객체는 섞이지 않는다 · 꺼낸 저장소는 그 뒤의 응답으로 갱신된다.
    #[test]
    fn db_switch_parks_the_store_and_restores_it_on_return() {
        use nsql_run::meta::Coverage;
        let (mut ex, tx) = mssql_sample();
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T_A")]);
        ex.server_schema = Some("dbo".into());
        ex.wm_inflight = true;
        ex.set_current_db("APPDB_B");
        assert!(!has_obj(&ex, "T_A"), "A 의 객체가 B 에 보인다");
        assert!(
            !ex.wm_inflight,
            "옛 DB 의 폴링 표식이 남아 새 폴링을 막는다"
        );
        assert_eq!((ex.db_park.len(), ex.db_trace.restored), (1, false));
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T_B")]);
        ex.set_current_db("appdb_a");
        assert!(has_obj(&ex, "T_A"), "되돌아온 DB 의 목록이 바로 없다");
        assert!(!has_obj(&ex, "T_B"), "B 의 객체가 A 에 섞였다");
        assert!(ex.db_trace.restored);
        assert_eq!(ex.server_schema.as_deref(), Some("dbo"));
        assert!(
            matches!(
                dbo_cov(&ex, ObjectKind::Table),
                Some(Coverage::Stale { n: 1, .. })
            ),
            "꺼낸 버킷은 낡음이어야 다시 읽힌다"
        );
        assert_eq!(
            ex.db_park.iter().map(|p| p.db.as_str()).collect::<Vec<_>>(),
            ["appdb_b"]
        );
        // 꺼낸 뒤의 응답(지금 세대)은 들어가고 낡음이 풀린다 · 옛 세대는 버려진다.
        let resp = |name: &str, epoch: u32, gen: u64| {
            stamp_db(
                Resp::ObjectsMeta {
                    gen,
                    schema: "dbo".into(),
                    kind: ObjectKind::Table,
                    r: Ok(vec![tbl("", name)]),
                },
                epoch,
            )
        };
        let _ = tx.send(resp("T_LATE_B", ex.db_epoch - 1, ex.gen));
        let _ = tx.send(resp("T_A2", ex.db_epoch, ex.gen));
        ex.drain();
        assert!(!has_obj(&ex, "T_LATE_B") && has_obj(&ex, "T_A2"));
        assert!(matches!(
            dbo_cov(&ex, ObjectKind::Table),
            Some(Coverage::Loaded { .. })
        ));
        // 늦은 워터마크 응답도 전환 세대로 가른다.
        assert!(is_store_req(&Req::Watermark {
            gen: 0,
            schemas: Vec::new(),
        }));
    }

    /// T-275 D3: 상한(`explorer.db_keep`) = 보관분 수 · 오래된 것부터 버린다 · 0 = 종전(비우고 다시) · 통째 비움 ·
    /// 재접속 · 자격 재결합은 보관분을 버린다 · 내용을 믿을 수 없는 저장소(루트를 읽는 중의 전환)는 보관하지 않는다.
    #[test]
    fn db_park_is_bounded_and_dropped_when_it_cannot_be_trusted() {
        let (mut ex, _tx) = mssql_sample();
        ex.set_db_keep(2);
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T_A")]);
        for db in ["APPDB_B", "APPDB_C", "APPDB_D"] {
            ex.set_current_db(db);
        }
        assert_eq!(
            ex.db_park.iter().map(|p| p.db.as_str()).collect::<Vec<_>>(),
            ["appdb_b", "appdb_c"],
            "가장 오래된 A 가 나가야 한다"
        );
        ex.set_current_db("APPDB_A");
        assert!(!has_obj(&ex, "T_A") && !ex.db_trace.restored);
        // 줄이면 바로 버린다 · 0 = 보관하지 않는다.
        ex.set_db_keep(0);
        assert!(ex.db_park.is_empty());
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T_A")]);
        ex.set_current_db("APPDB_B");
        ex.set_current_db("APPDB_A");
        assert!(!has_obj(&ex, "T_A") && ex.db_park.is_empty());
        // 루트를 읽는 중의 전환 = 이름만 바뀐다 → 그 저장소는 다음 전환 때 보관하지 않는다.
        ex.set_db_keep(4);
        ex.meta_load_objects("dbo", ObjectKind::Table, &[tbl("", "T_A")]);
        ex.nodes[0].state = LoadState::Loading;
        ex.set_current_db("APPDB_B");
        assert!(ex.meta_tainted && has_obj(&ex, "T_A"));
        ex.nodes[0].state = LoadState::Loaded;
        ex.set_current_db("APPDB_C");
        assert!(ex.db_park.is_empty() && !ex.meta_tainted && !has_obj(&ex, "T_A"));
        // 통째 비움 · 트리 초기화(재접속)는 보관분도 버린다.
        ex.set_current_db("APPDB_D");
        assert_eq!(ex.db_park.len(), 1);
        ex.shrink_meta(true);
        assert!(ex.db_park.is_empty());
        ex.set_current_db("APPDB_C");
        assert_eq!(ex.db_park.len(), 1);
        ex.reset_tree();
        assert!(ex.db_park.is_empty());
    }

    /// T-275 D3 난수 대조(300회 · 고정 씨앗): 임의의 전환 · 적재 · 상한 변경 뒤, 지금 저장소에 보이는 객체가 단순 모델
    /// (DB → 이름 목록 · 최근 순 보관)과 늘 같다 = 다른 DB 의 객체가 섞이지 않고 상한 밖의 것은 돌아오지 않는다.
    #[test]
    fn db_park_matches_simple_model_random() {
        let (mut ex, _tx) = mssql_sample();
        let dbs = [
            "APPDB_A", "APPDB_B", "APPDB_C", "APPDB_D", "APPDB_E", "APPDB_F",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut keep = 4usize;
        let mut cur = "APPDB_A".to_string();
        let mut store: Vec<String> = Vec::new();
        let mut parked: Vec<(String, Vec<String>)> = Vec::new();
        let mut all: Vec<String> = Vec::new();
        for step in 0..300 {
            match next(10) {
                0..=4 => {
                    let db = dbs[next(dbs.len())];
                    if db != cur {
                        ex.set_current_db(db);
                        let old = std::mem::take(&mut store);
                        if keep > 0 {
                            parked.retain(|(d, _)| *d != cur);
                            parked.push((cur.clone(), old));
                            if let Some(i) = parked.iter().position(|(d, _)| d == db) {
                                store = parked.remove(i).1;
                            }
                            let over = parked.len().saturating_sub(keep);
                            parked.drain(..over);
                        } else {
                            parked.clear();
                        }
                        cur = db.to_string();
                    }
                }
                5..=8 => {
                    let names: Vec<String> =
                        (0..=next(3)).map(|i| format!("T{step}_{i}")).collect();
                    let list: Vec<ObjectInfo> = names.iter().map(|n| tbl("", n)).collect();
                    ex.meta_load_objects("dbo", ObjectKind::Table, &list);
                    all.extend(names.iter().cloned());
                    store = names;
                }
                _ => {
                    keep = next(5);
                    ex.set_db_keep(keep);
                    let over = parked.len().saturating_sub(keep);
                    parked.drain(..over);
                }
            }
            for n in &all {
                assert_eq!(
                    has_obj(&ex, n),
                    store.contains(n),
                    "step {step}: {n} · 지금 DB {cur} · 보관 {:?}",
                    parked.iter().map(|(d, _)| d.as_str()).collect::<Vec<_>>()
                );
            }
            assert_eq!(
                ex.db_park.iter().map(|p| p.db.clone()).collect::<Vec<_>>(),
                parked
                    .iter()
                    .map(|(d, _)| d.to_lowercase())
                    .collect::<Vec<_>>(),
                "step {step}: 보관 순서"
            );
        }
    }

    /// ★ 필드 수 가드(T-184 S3): `Explorer` 에 필드를 더하면 이 시험이 깨진다 — 새 필드가 **노드 인덱스**를 들면 `remap_refs` 에
    /// 더하고(또는 압축 때 비우고 `reset_tree` 에서도 비운 뒤) 아래 수를 고친다. 인덱스를 들지 않으면 수만 고친다.
    #[test]
    fn explorer_field_count_guard() {
        let src = include_str!("explorer.rs");
        let body = src
            .split_once("pub(crate) struct Explorer {")
            .and_then(|(_, r)| r.split_once("\n}"))
            .map(|(b, _)| b)
            .unwrap_or_default();
        let n = body
            .lines()
            .filter(|l| {
                let Some(r) = l.strip_prefix("    ") else {
                    return false;
                };
                let r = r.strip_prefix("pub(crate) ").unwrap_or(r);
                let id: String = r
                    .chars()
                    .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_')
                    .collect();
                !id.is_empty() && r[id.len()..].starts_with(':')
            })
            .count();
        assert_eq!(
            n, 155,
            "Explorer 필드 수가 바뀌었다 — remap_refs 를 검토하고 수를 고친다"
        );
    }

    /// T-184 S3 난수 대조(1,000회 · 고정 씨앗): 임의의 붙이기 · 디프 · 떼기 · 하위 폴더 · 선택 · 펼침 · 보유처 등록 뒤 `compact_nodes` —
    /// 화면 행(경로) · 선택 경로 · 펼침 집합 · 보유처(경로)가 압축 전과 같다 · 떼어 낸 자리 0 · 매달린 인덱스 0 · 부모 링크 = 자식 목록.
    #[test]
    fn compact_keeps_rows_selection_and_holders_random() {
        fn path(ex: &Explorer, i: usize) -> String {
            let mut v = Vec::new();
            let mut c = Some(i);
            while let Some(n) = c {
                v.push(slot_key(&ex.nodes[n].kind));
                c = ex.parent_of(n);
            }
            v.reverse();
            v.join("/")
        }
        fn snap(ex: &Explorer) -> (Vec<String>, Option<String>, Vec<String>, Vec<String>) {
            let live = |i: &usize| !matches!(ex.nodes[*i].kind, Kind::Tomb);
            let rows = ex.visible_rows().iter().map(|&i| path(ex, i)).collect();
            let sel = ex.selected.map(|i| path(ex, i));
            let mut open: Vec<String> = (0..ex.nodes.len())
                .filter(|i| live(i) && ex.nodes[*i].expanded)
                .map(|i| path(ex, i))
                .collect();
            open.sort();
            let mut held: Vec<String> = Vec::new();
            for i in ex.soft.iter().filter(|i| live(i)) {
                held.push(format!("soft {}", path(ex, *i)));
            }
            for (i, _) in ex.fresh.iter().filter(|(i, _)| live(i)) {
                held.push(format!("fresh {}", path(ex, *i)));
            }
            for i in ex.missing_at.keys().filter(|i| live(i)) {
                held.push(format!("missing {}", path(ex, *i)));
            }
            for (i, e) in ex.err_text.iter().filter(|(i, _)| live(i)) {
                held.push(format!("err {} {e}", path(ex, *i)));
            }
            for (i, _) in ex.size_want.iter().filter(|(i, _)| live(i)) {
                held.push(format!("size {}", path(ex, *i)));
            }
            for i in ex.complete_q.iter().filter(|i| live(i)) {
                held.push(format!("cq {}", path(ex, *i)));
            }
            if let Some(i) = ex.hover.filter(|i| live(i)) {
                held.push(format!("hover {}", path(ex, i)));
            }
            if let Some(i) = ex.caret.filter(|i| live(i)) {
                held.push(format!("caret {}", path(ex, i)));
            }
            if let Some((i, _)) = ex.last_click.filter(|(i, _)| live(i)) {
                held.push(format!("click {}", path(ex, i)));
            }
            held.sort();
            (rows, sel, open, held)
        }
        let (mut ex, _schema, _tables) = sample();
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n.max(1) as u64) as usize
        };
        let mut compacted = 0usize;
        for round in 0..1000usize {
            let live: Vec<usize> = (0..ex.nodes.len())
                .filter(|&i| !matches!(ex.nodes[i].kind, Kind::Tomb))
                .collect();
            let parents: Vec<usize> = live
                .iter()
                .copied()
                .filter(|&i| matches!(ex.nodes[i].kind, Kind::Folder { .. } | Kind::Object(_)))
                .collect();
            let p = parents[rnd(parents.len())];
            let is_folder = matches!(ex.nodes[p].kind, Kind::Folder { .. });
            let depth = ex.depth_of(p) + 1;
            let mut names: Vec<String> = (0..rnd(6)).map(|_| format!("N{}", rnd(12))).collect();
            names.sort();
            names.dedup();
            let kids: Vec<Node> = names.iter().map(|n| node(obj(n), depth)).collect();
            match rnd(7) {
                0 | 1 if is_folder => ex.set_children(p, kids),
                2 | 3 if is_folder => ex.diff_children(p, kids),
                0..=3 => {
                    let sub = sub_of(&ex, p, SubKind::Columns);
                    ex.set_children(p, vec![sub]);
                }
                4 => {
                    let x = live[rnd(live.len())];
                    ex.selected = Some(x);
                    let y = live[rnd(live.len())];
                    ex.nodes[y].expanded = rnd(2) == 0;
                }
                _ => {
                    let x = live[rnd(live.len())];
                    match rnd(8) {
                        0 => {
                            ex.soft.insert(x);
                        }
                        1 => ex.fresh.push((x, 1)),
                        2 => {
                            ex.missing_at.insert(x, Instant::now());
                        }
                        3 => ex.set_err(x, format!("e{round}")),
                        4 => ex.size_want.push((x, "HR".into())),
                        5 => ex.complete_q.push_back(x),
                        6 if rnd(2) == 0 => ex.caret = Some(x),
                        6 => ex.last_click = Some((x, Instant::now())),
                        _ => ex.hover = Some(x),
                    }
                }
            }
            if round % 5 == 4 {
                let before = snap(&ex);
                let counted = ex
                    .nodes
                    .iter()
                    .skip(1)
                    .filter(|n| matches!(n.kind, Kind::Tomb))
                    .count();
                assert_eq!(ex.tombs, counted, "round {round}: 떼어 낸 자리 수");
                ex.rows_cache = ex.screen_rows();
                let gone = ex.compact_nodes();
                assert_eq!(gone, counted, "round {round}");
                if gone > 0 {
                    assert!(
                        ex.rows_cache.is_empty(),
                        "round {round}: 화면 행 사본이 남았다"
                    );
                    assert_eq!(
                        ex.hover_fade.current(),
                        ex.hover,
                        "round {round}: hover 페이드"
                    );
                }
                compacted += gone;
                assert_eq!(snap(&ex), before, "round {round}: 압축 전후가 다르다");
                assert_eq!(ex.dangling_refs(), 0, "round {round}");
                assert!(ex.nodes.iter().all(|n| !matches!(n.kind, Kind::Tomb)));
                for i in 0..ex.nodes.len() {
                    for &c in &ex.nodes[i].children {
                        assert_eq!(ex.parent_of(c), Some(i), "round {round}: 부모 링크");
                    }
                    if let Some(o) = ex.object_info(i) {
                        assert_eq!(o.schema, "HR", "round {round}: 조립한 스키마");
                    }
                }
            }
        }
        assert!(compacted > 100, "압축이 거의 일어나지 않았다({compacted})");
    }

    /// ★ 10-11 Linux 전수 E2: 현재 스키마 전환이 연달아 셋 와도 조용한 재읽기 요청은 겹치지 않는다(진행 중이면 "한 번 더"만 예약 ·
    ///   응답 뒤 한 번 더 · 그 응답 뒤엔 더 없음). 조건 2(진행 중? · 예약 있음?) = 독립 영향 쌍.
    #[test]
    fn schemas_soft_refresh_coalesces_to_at_most_one_more() {
        let (mut ex, _, _) = sample();
        ex.set_current_db("EDU01");
        assert!(ex.soft.contains(&0), "첫 전환 = 조용한 요청 1");
        assert!(ex.soft_again.is_empty());
        ex.set_current_db("APPDB_SB");
        ex.set_current_db("APPDB");
        assert!(ex.soft.contains(&0), "진행 중 표식은 그대로");
        assert_eq!(ex.soft_again.len(), 1, "둘째·셋째 = 한 번 더 예약 하나");
        // 첫 응답 처리(조용한 길이 표식을 소비) → 예약분이 새 요청으로.
        assert!(ex.soft.remove(&0));
        ex.schemas_resp_done(0);
        assert!(ex.soft.contains(&0), "예약된 한 번 더 = 다시 조용한 요청");
        assert!(ex.soft_again.is_empty());
        // 둘째 응답 처리 → 더는 없다.
        assert!(ex.soft.remove(&0));
        ex.schemas_resp_done(0);
        assert!(
            !ex.soft.contains(&0) && ex.soft_again.is_empty(),
            "요청 ≤ 2"
        );
        // 진행 중이 아닐 때의 전환 = 바로 요청(예약 아님).
        ex.set_current_db("EDU01");
        assert!(ex.soft.contains(&0) && ex.soft_again.is_empty());
    }

    /// ★ 10-11 119차: 기동 명령 `explorer.select:<라벨>`·`explorer.expand:<라벨>`의 라벨 → 행 풀이 한 벌(펼침은 toggle · 선택은 selected만 ·
    ///   없는 라벨 = false · 루트 라벨은 대상 아님 · `(수)` 꼬리 무시).
    #[test]
    fn label_path_selects_and_expands_visible_rows() {
        let (mut ex, schema, tables) = sample();
        assert!(
            ex.capture_select_label("hr"),
            "스키마 라벨(대소문자 무시) 선택"
        );
        assert_eq!(ex.selected, Some(schema));
        let before = ex.nodes[tables].expanded;
        assert!(ex.capture_select_label("Tables"));
        assert_eq!(ex.selected, Some(tables));
        assert_eq!(
            ex.nodes[tables].expanded, before,
            "선택은 펼침 상태를 바꾸지 않는다"
        );
        assert!(!ex.capture_select_label("Nope"), "없는 라벨 = false");
        assert_eq!(ex.selected, Some(tables), "실패해도 선택은 그대로");
        // 루트(연결 행)는 라벨 대상이 아니다 — 루트 라벨로는 루트가 선택되지 않는다.
        let (root_label, _) = ex.label(0);
        if !root_label.is_empty() {
            let _ = ex.capture_select_label(&root_label);
            assert_ne!(ex.selected, Some(0));
        }
        // 펼침은 같은 풀이 + 펼침(이미 펼쳐져 있으면 그대로 = 멱등).
        assert!(ex.capture_expand_label("Tables"));
        assert_eq!(ex.selected, Some(tables));
        assert!(ex.nodes[tables].expanded);
        assert!(!ex.capture_expand_label("Nope"));
    }

    /// ★ `size>1G`(사용자 09-30 "필터 확인"): 큰 객체만 남고 · 작은 객체는 숨김 · 스키마/폴더 행은 조상으로만 남는다(합계로 일치 아님).
    #[test]
    fn size_filter_keeps_only_big_objects() {
        let (mut ex, schema, tables) = sample();
        let g = 1u64 << 30;
        ex.sizes
            .insert(("HR".into(), ObjectKind::Table, "A".into()), 2 * g);
        ex.sizes
            .insert(("HR".into(), ObjectKind::Table, "B".into()), 64 * 1024);
        ex.sizes
            .insert(("HR".into(), ObjectKind::Table, "C".into()), 64 * 1024);
        ex.nodes[schema].state = LoadState::Loaded;
        ex.nodes[tables].state = LoadState::Loaded;
        let m = crate::filterbar::Matcher::plain("size>1G");
        assert!(
            m.query().is_some_and(|q| q.has_key("size")),
            "구조 질의여야 한다"
        );
        ex.apply_filter(Some(m));
        let keep = ex.filter_keep.clone().expect("keep-set");
        let kids = ex.nodes[tables].children.clone();
        let name = |i: usize| match &ex.full(i) {
            NodeKind::Object(o) => o.name.clone(),
            _ => String::new(),
        };
        let kept: Vec<String> = kids
            .iter()
            .filter(|c| keep.contains(c))
            .map(|&c| name(c))
            .collect();
        assert_eq!(
            kept,
            vec!["A".to_string()],
            "keep = {kept:?} · hits {}",
            ex.filter_hits
        );
        assert_eq!(ex.filter_hits, 1);
        assert!(
            keep.contains(&schema) && keep.contains(&tables),
            "조상은 남는다"
        );
    }

    /// 디프: 남는 노드는 인덱스·펼침·자식 그대로 · 새 노드는 새 목록 자리 + 강조 · 사라진 노드의 선택은 부모로.
    #[test]
    fn diff_keeps_state_adds_and_removes() {
        let (mut ex, _, tables) = sample();
        let (a, b, c) = (
            ex.nodes[tables].children[0],
            ex.nodes[tables].children[1],
            ex.nodes[tables].children[2],
        );
        // B를 펼쳐 컬럼 하나를 읽어 둔 상태 · C를 선택.
        ex.set_children(
            b,
            vec![node(
                NodeKind::Column(ColumnInfo {
                    name: "ID".into(),
                    data_type: "int".into(),
                    nullable: true,
                    position: 1,
                    default: String::new(),
                }),
                4,
            )],
        );
        ex.selected = Some(c);
        ex.now_hint = 1000;
        ex.diff_children(
            tables,
            vec![node(obj("A"), 3), node(obj("AB"), 3), node(obj("B"), 3)],
        );
        let kids = ex.nodes[tables].children.clone();
        assert_eq!(kids.len(), 3);
        assert_eq!((kids[0], kids[2]), (a, b), "남는 노드 = 같은 인덱스");
        assert!(
            ex.nodes[b].expanded && ex.nodes[b].children.len() == 1,
            "펼침·자식 보존"
        );
        assert!(matches!(&ex.full(kids[1]), NodeKind::Object(o) if o.name == "AB"));
        assert_eq!(ex.fresh, vec![(kids[1], 3000)], "새 노드만 강조");
        assert_eq!(ex.selected, Some(tables), "사라진 선택 = 부모로");
        // 강조는 시간이 지나면 걷힌다.
        ex.tick(3001);
        assert!(ex.fresh.is_empty());
    }

    /// ★ 기본(사용자 10-08 "셰브론을 자동 확장하지 않고 개수만") = 필터가 접힌 폴더를 펼치지 않는다 · 폴더 `일치/전체` ·
    /// 스키마 덧말 `일치 N`만 보이고 사용자가 직접 펼친다.
    #[test]
    fn filter_default_does_not_expand_and_counts_on_schema() {
        let (mut ex, schema, tables) = sample();
        ex.nodes[tables].expanded = false;
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("b")));
        assert!(!ex.nodes[tables].expanded, "자동 펼침 없음");
        assert_eq!(ex.label(tables).0, "Tables (1/3)", "폴더 개수 = 일치/전체");
        let suffix = ex.label(schema).1;
        assert!(suffix.contains('1'), "스키마 덧말 = 일치 1: {suffix:?}");
        let b = ex.nodes[tables].children[1];
        assert!(
            !ex.visible_rows().contains(&b),
            "접힌 폴더의 일치는 펼쳐야 보인다"
        );
        assert!(
            ex.filter_expanded.is_empty(),
            "필터가 펼친 노드 없음 = 해제 때 되돌릴 것도 없음"
        );
        // ★ T-209(사용자 12-31): 보이는 일치가 없으면 다음 일치로 가기는 **일치를 품은 첫 행**을 고른다(펼치지 않는다).
        assert!(!ex.select_next_hit(true), "보이는 일치 없음");
        assert!(ex.select_hit_holder());
        assert_eq!(ex.selected, Some(schema), "일치를 품은 첫 보이는 행");
        assert!(!ex.nodes[tables].expanded, "펼침 상태는 그대로");
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("zzz")));
        assert!(!ex.select_hit_holder(), "일치가 없으면 고르지 않는다");
    }

    /// 검색창 필터(docs/28 §7): 일치 노드 + 조상 + 안 읽은 폴더만 남고, 일치를 품은 읽어 둔 조상은 펼쳐진다 · 빈 글 = 해제 ·
    /// Enter = 다음 일치로 선택 이동(끝이면 처음).
    #[test]
    fn filter_keeps_matches_ancestors_and_unloaded_folders() {
        let (mut ex, schema, tables) = sample();
        ex.set_filter_expand(true); // 자동 펼침은 설정(기본 끔 · 사용자 10-08) — 이 시험은 켠 경우.
        let b = ex.nodes[tables].children[1];
        ex.nodes[tables].expanded = false;
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("b")));
        let rows = ex.visible_rows();
        assert!(rows.contains(&b), "일치 노드");
        assert_eq!(ex.label(tables).0, "Tables (1/3)", "폴더 개수 = 일치/전체");
        assert!(rows.contains(&tables) && rows.contains(&schema), "조상");
        assert!(ex.nodes[tables].expanded, "일치를 품은 폴더는 펼쳐진다");
        let a = ex.nodes[tables].children[0];
        assert!(!rows.contains(&a), "불일치 노드는 숨는다");
        let views = ex.nodes[schema].children[1];
        assert!(
            !rows.contains(&views),
            "일치가 있으면 안 읽은 다른 폴더는 숨는다(09-25 규칙)"
        );
        // 일치 노드 아래 자식은 전부 보인다(펼침) · 자식이 생기면 스스로 다시 거른다(⑩ 결함).
        ex.set_children(b, vec![sub_of(&ex, b, SubKind::Columns)]);
        let sub_b = ex.nodes[b].children[0];
        assert!(
            ex.visible_rows().contains(&sub_b),
            "일치 노드의 자손은 필터와 무관하게 보인다"
        );
        // 일치가 없는 트리 = 루트(연결 행)만 남는다(최소 표시 레벨 · 사용자 09-25).
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("zzz")));
        assert_eq!(ex.visible_rows(), vec![0]);
        assert_eq!(ex.filter_hits(), 0);
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("b")));
        assert_eq!(ex.filter_hits(), 1);
        assert!(ex.select_next_hit(true));
        assert_eq!(ex.selected, Some(b));
        ex.apply_filter(None);
        assert!(
            !ex.nodes[tables].expanded,
            "필터가 대신 펼친 폴더는 해제 때 다시 접힌다"
        );
        assert_eq!(ex.label(tables).0, "Tables (3)");
        ex.nodes[tables].expanded = true;
        assert!(ex.visible_rows().contains(&a), "빈 글 = 해제");
        assert_eq!(ex.filter_hits(), 0);
    }

    /// ★ 검색 인덱스(84 §3~4): 인덱스에 있는 **안 읽은 폴더**의 객체가 필터에 맞으면 부분 폴더("n/?")로 즉시 올라오고 완성 큐에 들어간다 ·
    /// 완성 응답(디프)은 있던 노드를 유지하며 전체 수로 · 이미 읽은 폴더의 항목은 건너뛴다 · 필터 해제 = 접힘 + 큐 비움.
    #[test]
    fn index_materializes_hits_into_unloaded_folders_and_completes() {
        let (mut ex, schema, tables) = sample();
        ex.set_filter_expand(true); // 자동 펼침은 설정(기본 끔 · 사용자 10-08) — 이 시험은 켠 경우.
        let views = ex.nodes[schema].children[1];
        assert_eq!(ex.nodes[views].state, LoadState::Idle);
        // L1 = MetaStore(85 §2): 이름 층으로 뷰 둘 · 테이블 하나(테이블 폴더는 트리에 이미 읽혔다).
        ex.meta.load_names(
            "HR",
            &[ObjectKind::Table, ObjectKind::View],
            &[
                (ObjectKind::View, "V_B1".into()),
                (ObjectKind::View, "V_A".into()),
                (ObjectKind::Table, "B".into()),
            ],
            1,
        );
        ex.index_done.insert("HR".into());
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("b")));
        // 판정은 스레드(85 §6) — 시험은 그 응답(일치)을 직접 넣는다.
        let _ = ex.materialize_hits(&[
            (String::new(), "HR".into(), ObjectKind::View, "V_B1".into()),
            (String::new(), "HR".into(), ObjectKind::Table, "B".into()),
        ]);
        ex.refilter();
        ex.pump_complete();
        assert_eq!(
            ex.nodes[views].state,
            LoadState::Partial,
            "안 읽은 폴더 = 부분"
        );
        // 완성 큐가 이 폴더를 읽는 중 = "?…"(T-220 · 84 §11).
        assert_eq!(ex.label(views).0, "Views (1/?…)", "전체 수는 아직 모른다");
        assert_eq!(
            ex.nodes[tables].children.len(),
            3,
            "이미 읽은 폴더에는 인덱스가 끼어들지 않는다"
        );
        let rows = ex.visible_rows();
        assert!(rows.contains(&views), "부분 폴더가 보인다");
        let vb = ex.nodes[views].children[0];
        assert!(rows.contains(&vb), "일치 객체가 펼쳐져 보인다");
        assert_eq!(ex.filter_hits(), 2, "B(테이블) + V_B1");
        assert!(ex.soft.contains(&views), "완성 요청은 조용히(디프)");
        assert_eq!(ex.completing, Some(views));
        // 완성 응답: 있던 노드 유지 · Loaded · 일치/전체.
        ex.soft.remove(&views);
        ex.completing = None;
        let v = |name: &str| {
            let mut n = node(obj(name), 3);
            if let NodeKind::Object(o) = &mut n.kind {
                o.kind = ObjectKind::View;
            }
            n
        };
        ex.diff_children(views, vec![v("V_A"), v("V_B1"), v("V_B2")]);
        assert_eq!(ex.nodes[views].state, LoadState::Loaded);
        assert_eq!(ex.label(views).0, "Views (2/3)");
        assert!(
            ex.nodes[views].children.contains(&vb),
            "부분 노드는 그대로 남는다"
        );
        // 해제 = 필터가 펼친 폴더 접힘 · 큐 비움.
        ex.apply_filter(None);
        assert!(!ex.nodes[views].expanded);
        assert!(ex.complete_q.is_empty());
        assert_eq!(ex.label(views).0, "Views (3)");
    }

    /// T-209 구멍 3: 검색을 보낸 뒤 답(`Resp::Hits`)이 오기 전까지는 "진행 중"이다 — 아니면 서버 헤더가 그 사이의 일치 0 을
    /// 확정으로 보고 접는다. 답이 오면 풀리고, 검색어가 바뀌면 옛 기다림은 세지 않는다.
    #[test]
    fn search_stays_busy_until_hits_arrive() {
        let (mut ex, _schema, _tables) = sample();
        let (tx, rx) = mpsc::channel();
        ex.rx = rx;
        ex.index_done.insert("HR".into());
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("v_b")));
        assert_eq!(ex.filter_hits(), 0);
        assert!(ex.search_busy(), "답을 기다리는 동안은 진행 중");
        // 옛 검색어의 답은 기다림을 풀지 않는다.
        tx.send(Resp::Hits {
            gen: ex.gen,
            rev: ex.filter_rev - 1,
            hits: Vec::new(),
        })
        .unwrap();
        ex.drain();
        assert!(ex.search_busy());
        tx.send(Resp::Hits {
            gen: ex.gen,
            rev: ex.filter_rev,
            hits: Vec::new(),
        })
        .unwrap();
        ex.drain();
        assert!(!ex.search_busy(), "답이 오면 끝");
        // 필터를 지우면 기다림도 없다.
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("zz")));
        assert!(ex.search_busy());
        ex.apply_filter(None);
        assert!(!ex.search_busy());
    }

    /// T-209 구멍 4: 인덱스 읽기가 실패한 단위는 "끝남 · 일치 0"과 구별된다 — 실패 수와 첫 오류가 남고, 인덱스를 다시 읽으면 지워진다.
    #[test]
    fn index_failure_is_reported_not_shown_as_no_match() {
        let (mut ex, _schema, _tables) = sample();
        let (tx, rx) = mpsc::channel();
        ex.rx = rx;
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("zzz")));
        for _ in 0..2 {
            tx.send(Resp::Index {
                gen: ex.gen,
                schema: "HR".into(),
                db: None,
                r: Err("ORA-00942: table or view\ndoes not exist".into()),
            })
            .unwrap();
        }
        ex.drain();
        assert!(ex.index_done.contains("HR"), "다시 묻지 않게 완료로는 센다");
        assert_eq!(ex.index_failed(), 1, "같은 단위는 한 번만");
        let s = ex.stat_line();
        assert!(
            s.contains("index_failed=1")
                && s.ends_with("index_err=HR: ORA-00942: table or view does not exist"),
            "{s}"
        );
        ex.index_invalidate();
        assert_eq!(ex.index_failed(), 0);
    }

    /// T-209 구멍 5: 일치 묶음이 상한(`explorer.index_hits_max`)을 채우면 잘렸다고 알린다 — 검색어를 바꾸면 다시 센다.
    #[test]
    fn hit_limit_is_flagged() {
        let (mut ex, _schema, _tables) = sample();
        let (tx, rx) = mpsc::channel();
        ex.rx = rx;
        ex.index_cfg.hits_max = 2;
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("t")));
        let hit = |n: &str| {
            (
                String::new(),
                "HR".to_string(),
                ObjectKind::Table,
                n.to_string(),
            )
        };
        tx.send(Resp::Hits {
            gen: ex.gen,
            rev: ex.filter_rev,
            hits: vec![hit("T_X1")],
        })
        .unwrap();
        ex.drain();
        assert!(!ex.hits_capped(), "상한 아래");
        tx.send(Resp::Hits {
            gen: ex.gen,
            rev: ex.filter_rev,
            hits: vec![hit("T_X2"), hit("T_X3")],
        })
        .unwrap();
        ex.drain();
        assert!(ex.hits_capped());
        assert!(ex.stat_line().contains("hits_capped=1"));
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("tx")));
        assert!(!ex.hits_capped(), "새 검색어는 처음부터");
    }

    /// T-209 구멍 2: 오프라인으로 가면 읽어 둔 이름(L1)을 새 스레드에 다시 심는다 — 스키마마다 한 묶음 · 검색 전용 표식이 먼저 ·
    /// 검색 중이면 같은 검색어를 다시 보낸다(접속 · 질의 0).
    #[test]
    fn going_offline_reseeds_the_names_that_were_read() {
        let (mut ex, _schema, _tables) = sample();
        ex.conn_desc = "hr@db".into();
        ex.meta.load_names(
            "HR",
            &[ObjectKind::Table, ObjectKind::View],
            &[(ObjectKind::View, "V_B1".into())],
            1,
        );
        ex.apply_filter(Some(crate::filterbar::Matcher::plain("v_b")));
        ex.go_offline();
        assert!(ex.is_offline());
        // 새 스레드 대신 받는 쪽을 끼워 보낸 것을 본다.
        let (tx, rx) = mpsc::channel();
        ex.tx_bg = tx;
        ex.seed_offline_names();
        let got: Vec<Req> = rx.try_iter().collect();
        assert!(matches!(got.first(), Some(Req::Offline { gen }) if *gen == ex.gen));
        let seeded: Vec<&String> = got
            .iter()
            .filter_map(|r| match r {
                Req::NamesSeed { schema, list, .. }
                    if list
                        .iter()
                        .any(|e| e.name == "V_B1" && e.kind == ObjectKind::View) =>
                {
                    Some(schema)
                }
                _ => None,
            })
            .collect();
        assert_eq!(seeded, [&"HR".to_string()]);
        assert!(
            matches!(got.last(), Some(Req::Search { gen, rev, .. }) if *gen == ex.gen && *rev == ex.filter_rev),
            "검색어를 다시 보낸다"
        );
        assert!(
            ex.search_busy(),
            "오프라인 칸도 답을 기다리는 동안은 진행 중"
        );
    }

    /// T-594: 완성이 청한 버킷 = 급한 세션 · 미리 읽기 = 배경 세션 · 배경에서 읽는 중인 버킷을 완성이 청하면 급한 세션으로 한 번만
    /// 더(승격) · 급한 세션이 실패하면 배경으로 한 번 넘기고 오류로 굳히지 않는다 · 배경까지 실패하면 오류.
    #[test]
    fn completion_bucket_requests_use_the_urgent_session() {
        let (mut ex, _schema, _tables) = sample();
        let (tx, rx) = mpsc::channel();
        let (tx_bg, rx_bg) = mpsc::channel();
        ex.tx = tx;
        ex.tx_bg = tx_bg;
        let kinds = |rx: &mpsc::Receiver<Req>| -> Vec<(String, ObjectKind)> {
            rx.try_iter()
                .filter_map(|r| match r {
                    Req::ObjectsMeta { key, kind, .. } => Some((key, kind)),
                    _ => None,
                })
                .collect()
        };
        // 미리 읽기 = 배경.
        ex.request_objects("HR");
        let bg = kinds(&rx_bg);
        assert!(bg.contains(&("HR".to_string(), ObjectKind::Table)));
        assert!(kinds(&rx).is_empty(), "미리 읽기는 급한 세션을 쓰지 않는다");
        // 같은 버킷을 완성이 청하면 급한 세션으로 한 번(승격) · 다시 청해도 0.
        ex.request_objects_urgent("HR");
        let fg = kinds(&rx);
        assert_eq!(fg.len(), bg.len(), "읽는 중인 버킷 전부를 승격");
        assert!(kinds(&rx_bg).is_empty());
        ex.request_objects_urgent("HR");
        assert!(kinds(&rx).is_empty() && kinds(&rx_bg).is_empty());
        // 처음부터 완성이 청한 스키마 = 급한 세션만.
        ex.request_objects_urgent("SCOTT");
        assert!(kinds(&rx).contains(&("SCOTT".to_string(), ObjectKind::Table)));
        assert!(kinds(&rx_bg).is_empty());
        // 급한 세션 실패 → 배경으로 한 번 · 읽는 중 유지.
        let gen = ex.gen;
        let fail = |ex: &mut Explorer| {
            let (rtx, rrx) = mpsc::channel();
            let _ = rtx.send(Resp::ObjectsMeta {
                gen,
                schema: "SCOTT".into(),
                kind: ObjectKind::Table,
                r: Err("call timeout".into()),
            });
            ex.rx = rrx;
            ex.drain();
        };
        fail(&mut ex);
        assert_eq!(
            kinds(&rx_bg),
            [("SCOTT".to_string(), ObjectKind::Table)],
            "배경 세션으로 넘긴다"
        );
        assert_eq!(
            ex.bucket_cov("SCOTT", ObjectKind::Table),
            nsql_run::meta::Coverage::Loading
        );
        // 배경까지 실패 = 오류(다시 묻지 않는다).
        fail(&mut ex);
        assert!(kinds(&rx_bg).is_empty());
        assert!(matches!(
            ex.bucket_cov("SCOTT", ObjectKind::Table),
            nsql_run::meta::Coverage::Error { .. }
        ));
        // 종류 지정 요청도 급한 세션.
        ex.request_object_kind("HR", ObjectKind::Type);
        assert_eq!(kinds(&rx), [("HR".to_string(), ObjectKind::Type)]);
        assert!(kinds(&rx_bg).is_empty());
    }

    /// T-594: 이름 인덱스 선적재(L1)가 도는 접속에서 미리 읽기가 보낸 사전은 L1 이 끝날 때까지 미룬다(표시도 0) ·
    /// 완성이 직접 청하면 바로(배경 세션) · L1 이 끝나면 미리 읽기도 보낸다.
    #[test]
    fn dictionary_preload_waits_for_the_name_index() {
        let (mut ex, _schema, _tables) = sample();
        let (tx, rx) = mpsc::channel();
        let (tx_bg, rx_bg) = mpsc::channel();
        ex.tx = tx;
        ex.tx_bg = tx_bg;
        ex.index_cfg.on = true;
        ex.index_cfg.prefetch = true;
        ex.index_done.clear();
        let dict = |rx: &mpsc::Receiver<Req>| {
            rx.try_iter()
                .filter(|r| {
                    matches!(
                        r,
                        Req::DictMeta {
                            part: nsql_catalog::DictPart::Views,
                            ..
                        }
                    )
                })
                .count()
        };
        assert!(ex.dict_hold());
        ex.request_objects(nsql_catalog::DICT_SCHEMA);
        assert_eq!(dict(&rx_bg), 0, "L1 전에는 미룬다");
        assert_eq!(
            ex.bucket_cov(nsql_catalog::DICT_SCHEMA, ObjectKind::View),
            nsql_run::meta::Coverage::Missing
        );
        // L1 완료 뒤 = 보낸다.
        for s in ex.schema_names() {
            ex.index_done.insert(s);
        }
        assert!(!ex.dict_hold());
        ex.request_objects(nsql_catalog::DICT_SCHEMA);
        assert_eq!(dict(&rx_bg), 1);
        assert_eq!(dict(&rx), 0, "사전은 늘 배경 세션");
        // 완성이 직접 청하면 L1 전에도 바로.
        let (mut ex2, _s, _t) = sample();
        let (tx2, rx2) = mpsc::channel();
        ex2.tx_bg = tx2;
        ex2.index_cfg.on = true;
        ex2.index_cfg.prefetch = true;
        ex2.index_done.clear();
        ex2.request_objects_urgent(nsql_catalog::DICT_SCHEMA);
        assert_eq!(dict(&rx2), 1);
    }

    /// T-598(12-30): SSMS 식 트리(SQL Server)에서도 DDL 뒤 그 종류 폴더를 다시 읽는다 — 현재 DB 노드 아래 · 묶음 안까지 ·
    /// 읽어 둔 폴더만 · 현재 DB 가 아닌 DB 의 폴더는 건드리지 않는다(종전 = 스키마 노드를 못 찾아 늘 0).
    #[test]
    fn apply_ddl_finds_folders_in_the_ssms_tree() {
        let mut ex = Explorer::new(Box::new(|| {}), true);
        ex.dialect = Some(Dialect::Mssql);
        ex.ssms = true;
        ex.current_db = Some("APPDB_A".into());
        ex.nodes[0].state = LoadState::Loaded;
        ex.nodes[0].expanded = true;
        ex.set_children(0, vec![super::group_node(None, GroupKind::Databases, 1)]);
        let dbs = ex.nodes[0].children[0];
        ex.set_children(
            dbs,
            vec![super::db_node("APPDB_A", 2), super::db_node("APPDB_B", 2)],
        );
        let (a, b) = (ex.nodes[dbs].children[0], ex.nodes[dbs].children[1]);
        for (dbn, name) in [(a, "APPDB_A"), (b, "APPDB_B")] {
            ex.set_children(dbn, super::ssms_db_children(name, 3));
            let prog = ex.nodes[dbn]
                .children
                .iter()
                .copied()
                .find(|&c| {
                    matches!(
                        ex.full(c),
                        NodeKind::Group {
                            group: GroupKind::Programmability,
                            ..
                        }
                    )
                })
                .expect("프로그래밍 기능 묶음");
            ex.set_children(
                prog,
                super::ssms_group_children(Some(name), GroupKind::Programmability, 4),
            );
        }
        let t = |verb, kind, name: &str| DdlTarget {
            verb,
            kind,
            schema: Some("dbo".into()),
            name: name.into(),
            member: None,
        };
        let tables_a = ex.folder_under(a, ObjectKind::Table).expect("Tables");
        let procs_a = ex
            .folder_under(a, ObjectKind::Procedure)
            .expect("묶음 안의 Stored Procedures");
        let tables_b = ex.folder_under(b, ObjectKind::Table).expect("Tables(B)");
        assert_ne!(tables_a, tables_b);
        // 안 읽은 폴더 = 0(펼칠 때 새로 읽는다).
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Drop, DdlKind::Table, "X"), None),
            0
        );
        ex.nodes[tables_a].state = LoadState::Loaded;
        ex.nodes[procs_a].state = LoadState::Loaded;
        ex.nodes[tables_b].state = LoadState::Loaded;
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Drop, DdlKind::Table, "X"), None),
            1
        );
        assert!(ex.soft.contains(&tables_a) && !ex.soft.contains(&tables_b));
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Create, DdlKind::Procedure, "P"), None),
            1,
            "묶음 안의 폴더"
        );
        assert!(ex.soft.contains(&procs_a));
        // 현재 DB 를 모르면 아무것도 하지 않는다.
        ex.current_db = None;
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Create, DdlKind::View, "V"), None),
            0
        );
    }

    /// 실행한 DDL → 그 폴더만: 읽어 둔 폴더 = 요청 1 · 안 읽은 폴더 = 0(펼칠 때 새로 읽는다) · ALTER = 읽어 둔 객체의 컬럼만 ·
    /// 같은 노드에 겹친 요청은 하나 · 오프라인 = 0.
    #[test]
    fn apply_ddl_targets_only_loaded_nodes() {
        let (mut ex, _, tables) = sample();
        let t = |verb, kind, schema: Option<&str>, name: &str| DdlTarget {
            verb,
            kind,
            schema: schema.map(String::from),
            name: name.into(),
            member: None,
        };
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Create, DdlKind::Table, None, "X"), None),
            1
        );
        assert!(ex.soft.contains(&tables));
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Create, DdlKind::Table, Some("hr"), "Y"), None),
            0,
            "진행 중인 조용한 갱신과 겹치면 다시 보내지 않는다"
        );
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Create, DdlKind::View, None, "V"), None),
            0
        );
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Create, DdlKind::Table, Some("NOPE"), "X"), None),
            0
        );
        // ALTER TABLE b: 컬럼을 읽어 둔 적 없으면 0 · 읽어 두었으면 1.
        let b = ex.nodes[tables].children[1];
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Alter, DdlKind::Table, None, "b"), None),
            0
        );
        ex.set_children(b, vec![sub_of(&ex, b, SubKind::Columns)]);
        let sub_b = ex.nodes[b].children[0];
        ex.set_children(sub_b, Vec::new());
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Alter, DdlKind::Table, None, "b"), None),
            1,
            "읽어 둔 하위 폴더(컬럼)만 다시"
        );
        // 스키마 생성 = 루트의 스키마 목록.
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Create, DdlKind::Schema, None, "APP"), None),
            1
        );
        ex.soft.clear();
        ex.offline = true;
        assert_eq!(
            ex.apply_ddl(&t(DdlVerb::Drop, DdlKind::Table, None, "A"), None),
            0
        );
    }

    /// 계층형 새로 고침(우클릭 · F5): 서버 = 읽어 둔 전부 · 종류 폴더 = 목록 + 그 아래 읽어 둔 객체 · 테이블 = 그 컬럼만 ·
    /// 컬럼 = 속한 테이블만 · 안 읽은 폴더 = 새로 읽기(Loading).
    #[test]
    fn manual_refresh_is_hierarchical() {
        let (mut ex, schema, tables) = sample();
        let (a, b) = (ex.nodes[tables].children[0], ex.nodes[tables].children[1]);
        let col = |n: &str| {
            node(
                NodeKind::Column(ColumnInfo {
                    name: n.into(),
                    data_type: "int".into(),
                    nullable: true,
                    position: 1,
                    default: String::new(),
                }),
                4,
            )
        };
        // 객체 → 하위 폴더(Columns) → 컬럼(83 §1).
        ex.set_children(a, vec![sub_of(&ex, a, SubKind::Columns)]);
        ex.set_children(b, vec![sub_of(&ex, b, SubKind::Columns)]);
        let (sub_a, sub_b) = (ex.nodes[a].children[0], ex.nodes[b].children[0]);
        ex.set_children(sub_a, vec![col("ID")]);
        ex.set_children(sub_b, vec![col("ID")]);
        let col_b = ex.nodes[sub_b].children[0];
        let views = ex.nodes[schema].children[1];
        let pick = |ex: &mut Explorer, i: usize| {
            ex.soft.clear();
            ex.selected = Some(i);
            ex.refresh_selected(false);
            let mut v: Vec<usize> = ex.soft.iter().copied().collect();
            v.sort_unstable();
            v
        };
        let mut all = vec![0, tables, sub_a, sub_b];
        all.sort_unstable();
        assert_eq!(
            pick(&mut ex, 0),
            all,
            "서버 = 스키마 목록 + 읽어 둔 폴더·하위 폴더 전부(객체 노드 자체는 요청 없음)"
        );
        let mut under = vec![tables, sub_a, sub_b];
        under.sort_unstable();
        assert_eq!(pick(&mut ex, schema), under, "스키마 = 그 아래 읽어 둔 것");
        assert_eq!(
            pick(&mut ex, tables),
            under,
            "종류 폴더 = 목록 + 읽어 둔 하위 폴더"
        );
        assert_eq!(
            pick(&mut ex, a),
            vec![sub_a],
            "테이블 = 그 테이블의 읽어 둔 하위 폴더만"
        );
        assert_eq!(
            pick(&mut ex, col_b),
            vec![sub_b],
            "컬럼 = 속한 폴더(Columns)만"
        );
        // 아직 안 읽은 **접힌** 폴더 = 펼치지 않는다(사용자 09-21) — 읽을 것이 없고, 다음에 펼칠 때 새로 읽는다.
        assert!(pick(&mut ex, views).is_empty());
        assert_eq!(ex.nodes[views].state, LoadState::Idle);
        assert!(
            !ex.nodes[views].expanded,
            "새로 고침이 접힌 노드를 펼치지 않는다"
        );
        // 펼쳐져 있는데 아직 못 읽은(오류) 폴더 = 새로 읽는다 · 펼침은 그대로.
        ex.nodes[views].expanded = true;
        ex.set_err(views, "x".into());
        assert!(pick(&mut ex, views).is_empty());
        assert_eq!(ex.nodes[views].state, LoadState::Loading);
        assert!(ex.nodes[views].expanded);
        // 강제(Shift+F5)도 접힌 노드는 펼치지 않는다 — 읽어 둔 것을 버리기만.
        ex.nodes[a].expanded = false;
        ex.selected = Some(a);
        ex.refresh_selected(true);
        assert!(!ex.nodes[a].expanded);
        assert!(ex.nodes[a].children.is_empty());
        assert_eq!(ex.nodes[a].state, LoadState::Idle);
        assert!(ex
            .take_actions()
            .iter()
            .any(|x| matches!(x, ExplorerAction::Status(_))));
    }

    /// 연결이 해제된 서버에서 새로 고침 = 읽어 둔 목록을 "접속 안 됨" 안내로 바꾸고 알린다 · 접힌 노드는 펼치지 않는다 · 요청은 0.
    #[test]
    fn refresh_on_offline_server_shows_the_disconnected_state() {
        let (mut ex, schema, tables) = sample();
        ex.offline = true;
        ex.nodes[tables].expanded = true;
        ex.selected = Some(tables);
        ex.soft.clear();
        ex.refresh_selected(false);
        assert!(ex.soft.is_empty(), "서버로 가는 요청 없음");
        assert!(ex.nodes[tables].children.is_empty());
        assert!(matches!(ex.nodes[tables].state, LoadState::Error));
        assert!(ex
            .take_actions()
            .iter()
            .any(|a| matches!(a, ExplorerAction::Notice(_))));
        // 접힌 폴더 = 펼치지 않는다(읽어 둔 것만 버린다) · 스키마를 고르면 그 아래 폴더들이 대상.
        let views = ex.nodes[schema].children[1];
        ex.nodes[views].state = LoadState::Loaded;
        ex.nodes[views].expanded = false;
        ex.selected = Some(schema);
        ex.refresh_selected(false);
        assert_eq!(ex.nodes[views].state, LoadState::Idle);
        assert!(!ex.nodes[views].expanded);
        assert!(
            !ex.nodes[schema].children.is_empty(),
            "스키마의 폴더 줄은 남는다"
        );
        // 오프라인 표시는 프로필 이름이 없는 접속에도 나온다.
        ex.conn_desc = "oracle://u@h:1521/s".into();
        ex.profile_name.clear();
        ex.endpoint = "h:1521".into();
        assert_eq!(
            ex.label(0),
            ("h:1521".to_string(), t(Msg::ExpOffline).to_string())
        );
    }

    /// 있음 신호(T-138): 성공한 문장의 테이블이 읽어 둔 폴더에 없을 때만 · 한 이름은 한 번만 · 안 읽은 폴더·모르는 스키마는 그대로.
    #[test]
    fn present_signal_refreshes_loaded_folders_once_per_name() {
        let (mut ex, _, tables) = sample();
        let t = |s: Option<&str>, n: &str| vec![(s.map(str::to_string), n.to_string())];
        // 트리에 있는 이름 = 낡지 않았다.
        assert_eq!(ex.note_present(&t(Some("HR"), "b"), None), 0);
        // 없는 이름 = 읽어 둔 폴더를 다시 읽는다.
        assert!(ex.note_present(&t(Some("hr"), "NEW_T"), None) >= 1);
        assert!(ex.soft.contains(&tables));
        // 60초 제한 안의 다른 새 이름 = 지금은 못 읽는다 — "시도함"으로 적지 않는다.
        assert_eq!(ex.note_present(&t(Some("HR"), "second_t"), None), 0);
        ex.soft.clear();
        ex.missing_at.clear();
        // 같은 이름은 다시 시도하지 않는다(제한을 풀어도) · 제한에 걸렸던 이름은 풀리면 갱신된다.
        assert_eq!(ex.note_present(&t(Some("HR"), "new_t"), None), 0);
        assert!(ex.note_present(&t(Some("HR"), "second_t"), None) >= 1);
        ex.soft.clear();
        ex.missing_at.clear();
        // 모르는 스키마 = 아무것도 안 한다.
        assert_eq!(ex.note_present(&t(Some("NOPE"), "x"), None), 0);
        // 읽어 둔 폴더가 없으면(안 펼친 스키마) 모름 = 그대로.
        ex.nodes[tables].state = LoadState::Idle;
        let views = ex.nodes.iter().position(
            |n| matches!(&n.kind, Kind::Folder { kind, .. } if *kind == ObjectKind::View),
        );
        if let Some(v) = views {
            ex.nodes[v].state = LoadState::Idle;
        }
        assert_eq!(ex.note_present(&t(Some("HR"), "other_t"), None), 0);
    }

    /// 못 찾음 신호: 이름이 트리에 있을 때만 그 폴더 · 폴더당 60초에 1회 · 이름을 모르면 현재 스키마의 읽어 둔 테이블·뷰 폴더.
    #[test]
    fn missing_signal_is_rate_limited() {
        let (mut ex, _, tables) = sample();
        assert_eq!(
            ex.note_missing(Some("hr.zzz"), None),
            0,
            "트리에 없는 이름 = 트리는 낡지 않았다"
        );
        assert_eq!(ex.note_missing(Some("HR.b"), None), 1);
        ex.soft.clear();
        assert_eq!(
            ex.note_missing(Some("b"), None),
            0,
            "60초 안 = 다시 읽지 않는다"
        );
        ex.missing_at.clear();
        assert_eq!(ex.note_missing(None, None), 1);
        assert!(ex.soft.contains(&tables));
        assert_eq!(
            missing_name("relation \"emp\" does not exist").as_deref(),
            Some("emp")
        );
        assert_eq!(
            missing_name("Invalid object name 'dbo.emp'.").as_deref(),
            Some("dbo.emp")
        );
        assert_eq!(missing_name("no such table: emp").as_deref(), Some("emp"));
        assert_eq!(
            missing_name("ORA-00942: table or view \"HR\".\"EMP\" does not exist").as_deref(),
            Some("EMP")
        );
        assert_eq!(
            missing_name("ORA-00942: table or view does not exist"),
            None
        );
    }

    fn pump(ex: &mut Explorer, mut done: impl FnMut(&Explorer) -> bool) {
        for _ in 0..200 {
            ex.drain();
            if done(ex) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("meta thread did not answer in 5s");
    }

    /// 실제 SQLite 파일로 전 경로: 접속 → Tables 펼침 → 다른 세션이 CREATE/DROP → `apply_ddl` → 디프(남는 노드 인덱스 유지 ·
    /// 새 노드 강조) → 워터마크(`PRAGMA schema_version`)가 바뀌면 같은 폴더를 조용히 다시 읽는다.
    #[test]
    fn sqlite_end_to_end_ddl_refresh() {
        // T-465(11-03): 가드가 끝날 때(메타 스레드 접속이 잠금을 풀 때까지 재시도) 파일·-journal을 지운다.
        let tp = nsql_core::testpath::TempPath::with_ext("t138", "db");
        let path = tp.to_path_buf();
        let spec = ConnectSpec::parse(&format!("sqlite:{}", path.display())).unwrap();
        let mut other = nsql_drivers::open(&spec, Dialect::Sqlite).unwrap();
        let mut run = |sql: &str| {
            other
                .execute(&nsql_core::ExecRequest {
                    sql: sql.into(),
                    params: vec![],
                })
                .unwrap();
        };
        run("CREATE TABLE a (id INTEGER)");
        let mut ex = Explorer::new(Box::new(|| {}), true);
        ex.connect(&spec, "t138", false);
        pump(&mut ex, |e| !e.nodes[0].children.is_empty());
        let schema = ex.nodes[0].children[0];
        if !ex.nodes[schema].expanded {
            ex.toggle(schema);
        }
        let tables = ex.folder_node(schema, ObjectKind::Table).unwrap();
        ex.toggle(tables);
        pump(&mut ex, |e| e.nodes[tables].state == LoadState::Loaded);
        let a = ex.nodes[tables].children[0];
        // 다른 세션이 테이블을 만든다 → 실행한 DDL 반영.
        run("CREATE TABLE b (id INTEGER)");
        let t = nsql_core::ddl_target("CREATE TABLE b (id INTEGER)", Dialect::Sqlite).unwrap();
        ex.now_hint = 10;
        assert_eq!(ex.apply_ddl(&t, None), 1);
        pump(&mut ex, |e| e.soft.is_empty());
        let kids = ex.nodes[tables].children.clone();
        assert_eq!(kids.len(), 2);
        assert_eq!(kids[0], a, "남는 노드는 그대로");
        assert_eq!(ex.fresh.len(), 1);
        // 워터마크: 첫 값 = 기준 · DROP 뒤 값이 달라지면 폴더를 다시 읽어 b가 사라진다.
        assert!(ex.watermark_poll(false));
        pump(&mut ex, |e| !e.wm_inflight);
        assert!(ex.soft.is_empty(), "첫 지문은 기준일 뿐");
        run("DROP TABLE b");
        assert!(ex.watermark_poll(false));
        pump(&mut ex, |e| !e.wm_inflight && e.soft.is_empty());
        assert_eq!(ex.nodes[tables].children, vec![a]);
        ex.disconnect();
        drop(other);
    }

    /// 워터마크: 읽어 둔 폴더가 있는 스키마만 묻는다 · 첫 값은 기준 · 달라지면 그 스키마의 읽어 둔 노드를 조용히 다시 · 유휴로 닫힌
    /// 메타 세션은 깨우지 않는다 · 방언별 질의(따옴표 이스케이프).
    #[test]
    fn watermark_rules() {
        let (mut ex, schema, tables) = sample();
        assert!(ex.watermark_poll(false));
        assert!(!ex.watermark_poll(false), "진행 중이면 다시 묻지 않는다");
        ex.wm_inflight = false;
        ex.suspended = true;
        assert!(
            !ex.watermark_poll(false),
            "유휴로 닫힌 메타 세션은 깨우지 않는다"
        );
        ex.suspended = false;
        assert!(ex.watermark_poll(true), "all = 지문 없이 읽어 둔 것 전부");
        assert!(ex.soft.contains(&tables) && ex.soft.contains(&0));
        let _ = schema;
        let q = watermark_sql(Dialect::Oracle, "O'X").unwrap();
        assert!(q.contains("OWNER = 'O''X'") && q.contains("LAST_DDL_TIME"));
        assert!(watermark_sql(Dialect::Mssql, "dbo")
            .unwrap()
            .contains("SCHEMA_ID('dbo')"));
        assert!(watermark_sql(Dialect::Postgres, "public")
            .unwrap()
            .contains("relnatts"));
        assert_eq!(
            watermark_sql(Dialect::Sqlite, "main").as_deref(),
            Some("PRAGMA schema_version")
        );
        assert!(watermark_sql(Dialect::Odbc, "x").is_none());
    }

    /// 현재 스키마 판정(09-23 사용자 "FROM 뒤 DMS_ 테이블이 안 보인다" — SQL Server는 계정 ≠ 스키마): 서버 값 → 계정 → 기본 → 단일.
    #[test]
    fn current_schema_prefers_server_then_user_then_default() {
        let l = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        let mssql = l(&["dbo", "sales", "hr"]);
        assert_eq!(
            pick_current_schema(&mssql, Some("dbo"), "plandb"),
            Some("dbo".into())
        );
        assert_eq!(
            pick_current_schema(&mssql, None, "plandb"),
            Some("dbo".into()),
            "계정이 스키마가 아니면 dbo"
        );
        assert_eq!(
            pick_current_schema(&mssql, Some("nope"), "SALES"),
            Some("sales".into()),
            "서버 값이 목록에 없으면 계정"
        );
        let ora = l(&["APPDB", "SYS", "HR"]);
        assert_eq!(
            pick_current_schema(&ora, Some("APPDB"), "appdb"),
            Some("APPDB".into())
        );
        assert_eq!(
            pick_current_schema(&ora, None, "hr"),
            Some("HR".into()),
            "목록 표기로 돌려준다"
        );
        let pg = l(&["public", "app"]);
        assert_eq!(
            pick_current_schema(&pg, Some("public"), "postgres"),
            Some("public".into())
        );
        assert_eq!(
            pick_current_schema(&l(&["only"]), None, "x"),
            Some("only".into()),
            "하나뿐이면 그것"
        );
        assert_eq!(pick_current_schema(&l(&["a", "b"]), None, "x"), None);
        assert_eq!(
            pick_current_schema(&l(&["a", "b"]), Some(""), ""),
            None,
            "빈 이름은 무시"
        );
    }
}

#[cfg(test)]
mod search_thread_tests {
    use super::*;
    use std::collections::HashMap;

    fn e(s: &str, k: ObjectKind, n: &str) -> nsql_catalog::NameEntry {
        nsql_catalog::NameEntry {
            schema: s.into(),
            kind: k,
            name: n.into(),
            extra: String::new(),
        }
    }
    fn plain(t: &str) -> crate::filterbar::Matcher {
        crate::filterbar::Matcher::plain(t)
    }

    /// 스레드 판정 = 순수 함수: 스키마 정렬 순 · 상한 · 대소문자 무시(plain 매처) · 범위(Some) = 단위 열쇠만.
    #[test]
    fn search_hits_matches_across_schemas_with_limit() {
        let names: HashMap<String, Vec<nsql_catalog::NameEntry>> = HashMap::from([
            (
                "HR".to_string(),
                vec![
                    e("HR", ObjectKind::Table, "EMP"),
                    e("HR", ObjectKind::View, "V_EMP"),
                ],
            ),
            ("B".to_string(), vec![e("B", ObjectKind::Table, "employee")]),
        ]);
        let none = HashMap::new();
        let m = plain("emp");
        let all = search_hits(&names, &none, &m, 10, false, None);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].1, "B", "스키마 이름순");
        assert!(all[0].0.is_empty(), "비SSMS = DB 없음");
        assert_eq!(
            search_hits(&names, &none, &m, 2, false, None).len(),
            2,
            "상한"
        );
        assert!(search_hits(&names, &none, &plain("zzz"), 10, false, None).is_empty());
        let sc = vec!["HR".to_string()];
        assert_eq!(
            search_hits(&names, &none, &m, 10, false, Some(&sc)).len(),
            2,
            "현재 스키마만"
        );
    }

    /// ★ 설명 포함(10-15): 이름이 안 맞아도 코멘트가 맞으면 일치 · 끄면 이름만 · 이름·설명 둘 다 맞아도 한 번 · 한글 설명 · 코멘트 없는 스키마 = 영향 0.
    #[test]
    fn search_hits_includes_descriptions_when_asked() {
        let names: HashMap<String, Vec<nsql_catalog::NameEntry>> = HashMap::from([
            (
                "HR".to_string(),
                vec![
                    e("HR", ObjectKind::Table, "EMP"),
                    e("HR", ObjectKind::Table, "DEPT"),
                    e("HR", ObjectKind::View, "V_DEPT"),
                ],
            ),
            ("B".to_string(), vec![e("B", ObjectKind::Table, "T1")]),
        ]);
        let comments: HashMap<String, HashMap<String, String>> = HashMap::from([(
            "HR".to_string(),
            HashMap::from([
                (
                    "dept".to_string(),
                    "부서 마스터 Department master".to_string(),
                ),
                ("v_dept".to_string(), "부서 뷰".to_string()),
            ]),
        )]);
        let m = plain("department");
        assert!(
            search_hits(&names, &comments, &m, 10, false, None).is_empty(),
            "끄면 이름만"
        );
        let on = search_hits(&names, &comments, &m, 10, true, None);
        assert_eq!(on.len(), 1);
        assert_eq!(on[0].3, "DEPT");
        // 이름과 설명이 둘 다 맞아도 한 번(DEPT) + 설명만 맞는 것(V_DEPT).
        assert_eq!(
            search_hits(&names, &comments, &plain("dept"), 10, true, None).len(),
            2
        );
        assert_eq!(
            search_hits(&names, &comments, &plain("부서"), 10, true, None).len(),
            2,
            "한글 설명"
        );
        // 구조 질의의 종류 술어는 설명 일치에도 같은 사실로.
        let v = search_hits(&names, &comments, &plain("type:view 부서"), 10, true, None);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].3, "V_DEPT");
        assert!(search_hits(&names, &comments, &plain("zzz"), 10, true, None).is_empty());
    }

    /// ★ T-351(10-15): SSMS DB 단위 열쇠 `db:<DB>` = 일치에 DB가 실리고 코멘트 열쇠는 `스키마.이름` · 범위(Some)는 단위 열쇠로 거른다.
    #[test]
    fn search_hits_db_units_and_scope() {
        let names: HashMap<String, Vec<nsql_catalog::NameEntry>> = HashMap::from([
            ("db:A".to_string(), vec![e("dbo", ObjectKind::Table, "T1")]),
            ("db:B".to_string(), vec![e("dbo", ObjectKind::Table, "T2")]),
        ]);
        let comments: HashMap<String, HashMap<String, String>> = HashMap::from([(
            "db:B".to_string(),
            HashMap::from([("dbo.t2".to_string(), "공급계획 기린".to_string())]),
        )]);
        assert_eq!(index_key("", Some("A")), "db:A");
        assert_eq!(index_key("dbo", None), "dbo");
        assert_eq!(unit_parts("db:A"), (String::new(), Some("A".to_string())));
        assert_eq!(unit_parts("HR"), ("HR".to_string(), None));
        let t = search_hits(&names, &comments, &plain("t"), 10, false, None);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].0.as_str(), t[0].3.as_str()), ("A", "T1"), "DB 실림");
        let ko = search_hits(&names, &comments, &plain("기린"), 10, true, None);
        assert_eq!(ko.len(), 1);
        assert_eq!(
            (ko[0].0.as_str(), ko[0].1.as_str(), ko[0].3.as_str()),
            ("B", "dbo", "T2")
        );
        let sc = vec!["db:A".to_string()];
        let scoped = search_hits(&names, &comments, &plain("t"), 10, false, Some(&sc));
        assert_eq!(scoped.len(), 1, "현재 범위 = 그 단위만");
        assert_eq!(scoped[0].0, "A");
    }
}

/// 서버 정보 한 줄(순수 · T-466): `DBMS 판 · 에디션 · 로그인 · 현재 DB` — 값이 없는 조각은 뺀다 · 판을 아직 못 읽었으면 빈 글
/// (DBMS 이름만으로는 접속 설명과 겹친다).
pub(crate) fn server_line(dbms: &str, info: &nsql_catalog::ServerInfo) -> String {
    if info.version.is_empty() {
        return String::new();
    }
    let head = if dbms.is_empty() {
        info.version.clone()
    } else {
        format!("{dbms} {}", info.version)
    };
    [
        head.as_str(),
        info.edition.as_str(),
        info.login.as_str(),
        info.current_db.as_str(),
    ]
    .iter()
    .filter(|p| !p.is_empty())
    .copied()
    .collect::<Vec<_>>()
    .join(" · ")
}

#[cfg(test)]
mod server_line_tests {
    use super::server_line;
    use nsql_catalog::ServerInfo;

    #[test]
    fn server_line_joins_known_parts_only() {
        let full = ServerInfo {
            version: "16.0.4135.4".into(),
            login: "app_user".into(),
            current_db: "APPDB_MS".into(),
            edition: "Developer Edition (64-bit)".into(),
        };
        assert_eq!(
            server_line("SQL Server", &full),
            "SQL Server 16.0.4135.4 · Developer Edition (64-bit) · app_user · APPDB_MS"
        );
        let partial = ServerInfo {
            version: "17.2".into(),
            login: "nexa".into(),
            ..Default::default()
        };
        assert_eq!(
            server_line("PostgreSQL", &partial),
            "PostgreSQL 17.2 · nexa"
        );
        assert_eq!(server_line("", &partial), "17.2 · nexa");
        // 판을 아직 못 읽었으면(오프라인 · 읽는 중) 줄을 내지 않는다.
        assert_eq!(server_line("Oracle", &ServerInfo::default()), "");
    }
}

#[cfg(test)]
mod detail_cache_tests {
    use nsql_run::meta::l3_key_hit as detail_key_hit;

    /// 상세 캐시 무효화 범위(09-26): 전부 · 스키마 · 객체(하위/컬럼 포함) — 이름이 접두사인 다른 객체는 건드리지 않는다.
    #[test]
    fn detail_cache_invalidation_scope() {
        let o = "o:APPDB.EMP:Table";
        let c = "c:APPDB.EMP.NAME";
        let i = "i:APPDB.EMP:Indexes:EMP_PK";
        let other = "o:APPDB.EMP2:Table";
        let other_schema = "o:HR.EMP:Table";
        for k in [o, c, i, other, other_schema] {
            assert!(detail_key_hit(k, None, None));
        }
        assert!(detail_key_hit(o, Some("APPDB"), None));
        assert!(!detail_key_hit(other_schema, Some("APPDB"), None));
        assert!(detail_key_hit(o, Some("APPDB"), Some("EMP")));
        assert!(detail_key_hit(c, Some("APPDB"), Some("EMP")));
        assert!(detail_key_hit(i, Some("APPDB"), Some("EMP")));
        assert!(
            !detail_key_hit(other, Some("APPDB"), Some("EMP")),
            "EMP2는 EMP가 아니다"
        );
        assert!(!detail_key_hit(other_schema, Some("APPDB"), Some("EMP")));
        assert!(!detail_key_hit("x", Some("A"), None));
    }

    /// ★ D-117: 탭 수는 2 이상 · 온라인일 때만 보인다(조건마다 하나씩 뒤집어 본다).
    #[test]
    fn tab_count_shown_mcdc() {
        assert_eq!(super::tab_count_shown(3, false), Some(3));
        assert_eq!(super::tab_count_shown(2, false), Some(2));
        assert_eq!(super::tab_count_shown(1, false), None);
        assert_eq!(super::tab_count_shown(0, false), None);
        assert_eq!(super::tab_count_shown(3, true), None);
    }

    /// ★ 101 §2: SSMS 골격 = DB 노드 자식 6(테이블 · 뷰 · 외부 리소스 · 동의어 · 프로그래밍 기능 · 보안) · 프로그래밍 기능 5 · 보안 3 ·
    /// 시스템 DB(`extra == SYSTEM`)는 따로 · 노드 열쇠에 DB 이름.
    #[test]
    fn ssms_tree_shapes() {
        let kids = super::ssms_db_children("APPDB_MS", 3);
        assert_eq!(kids.len(), 7);
        // ★ T-272: 스토리지 = 프로그래밍 기능과 보안 사이 · 파일 그룹 · 파티션 구성표 · 파티션 함수.
        assert!(matches!(
            kids[5].kind,
            super::NodeKind::Group { group: super::GroupKind::Storage, db: Some(ref d) } if d == "APPDB_MS"
        ));
        let storage = super::ssms_group_children(Some("APPDB_MS"), super::GroupKind::Storage, 4);
        assert_eq!(
            storage
                .iter()
                .filter_map(|n| match n.kind {
                    super::NodeKind::Folder { kind, .. } => Some(kind),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            vec![
                nsql_catalog::ObjectKind::Filegroup,
                nsql_catalog::ObjectKind::PartitionScheme,
                nsql_catalog::ObjectKind::PartitionFunction,
            ]
        );
        assert!(matches!(
            kids[0].kind,
            super::NodeKind::Folder {
                kind: nsql_catalog::ObjectKind::Table,
                ..
            }
        ));
        assert!(matches!(
            kids[4].kind,
            super::NodeKind::Group { group: super::GroupKind::Programmability, db: Some(ref d) } if d == "APPDB_MS"
        ));
        let prog =
            super::ssms_group_children(Some("APPDB_MS"), super::GroupKind::Programmability, 4);
        assert_eq!(prog.len(), 5);
        assert!(matches!(
            prog[2].kind,
            super::NodeKind::Folder {
                kind: nsql_catalog::ObjectKind::SchemaTrigger,
                ..
            }
        ));
        let sec = super::ssms_group_children(Some("APPDB_MS"), super::GroupKind::Security, 4);
        assert_eq!(sec.len(), 3);
        // ★ 서버 수준(10-01 ㉖): 보안 6(로그인 먼저) · 서버 개체 4(백업 디바이스 · 엔드포인트 · 연결된 서버 · 트리거).
        let ssec = super::ssms_group_children(None, super::GroupKind::ServerSecurity, 2);
        assert_eq!(ssec.len(), 6);
        assert!(matches!(
            ssec[0].kind,
            super::NodeKind::Folder {
                kind: nsql_catalog::ObjectKind::Login,
                ..
            }
        ));
        let sobj = super::ssms_group_children(None, super::GroupKind::ServerObjects, 2);
        assert_eq!(sobj.len(), 5);
        assert!(matches!(
            sobj[4].kind,
            super::NodeKind::Folder {
                kind: nsql_catalog::ObjectKind::DbSnapshot,
                ..
            }
        ));
        assert!(nsql_catalog::ObjectKind::DbSnapshot.is_server_level());
        assert!(matches!(
            sobj[2].kind,
            super::NodeKind::Folder {
                kind: nsql_catalog::ObjectKind::LinkedServer,
                ..
            }
        ));
        assert!(nsql_catalog::ObjectKind::Login.is_server_level());
        assert!(!nsql_catalog::ObjectKind::DbUser.is_server_level());
        let mk = |n: &str, extra: &str| nsql_catalog::ObjectInfo {
            db: String::new(),
            schema: String::new(),
            name: n.into(),
            kind: nsql_catalog::ObjectKind::Database,
            status: "ONLINE".into(),
            modified: String::new(),
            extra: extra.into(),
        };
        let (user, sys) = super::ssms_split_dbs(
            &[
                mk("master", "SYSTEM"),
                mk("APPDB_MS", ""),
                mk("tempdb", "SYSTEM"),
            ],
            2,
        );
        assert_eq!(user.len(), 1);
        assert_eq!(sys.len(), 2);
        assert_eq!(sys[0].depth, 3, "시스템 DB는 묶음 아래 한 단계 더");
        assert_eq!(super::node_key(&user[0].kind), "d:APPDB_MS");
        assert_eq!(
            super::node_key(&super::NodeKind::Group {
                db: Some("X".into()),
                group: super::GroupKind::Security
            }),
            "g:X:Security"
        );
    }
}
