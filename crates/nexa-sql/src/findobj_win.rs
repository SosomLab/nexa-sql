//! ★ **객체 찾기 창**(docs/113 · 사용자 10-15): 모달리스 · 메인 소유 · 창 **전용 엔진**(`findobj_engine` · 탐색기 메타 스레드와 분리 · D-295 실시간 직접 조회)이
//! 서버 × 스키마 × 단계로 잘게 쪼갠 작업을 병렬로 돌리고, 이 창은 작업이 끝날 때마다 결과를 **합쳐**(객체 하나 = 한 행) 보여 준다.
//! 조건 1행(검색어 + 안쪽 토글 Aa · ab · (.*) = 필터 틀 `FindBtn` · 검색/중지) · 범위(서버 · ★ 전 DB(SQL Server) · 스키마) · 대상 4 · 종류 4 · ★ 진행 패널(혜성 링 + 서버/스키마/작업 · 조사 행 · 객체/일치 · 시작·종료·경과) ·
//! ★ 결과 거르기(글 + 일치 종류 4 · 뷰 투영) · 머리 클릭 정렬 · 미리보기(일치 줄 · 강조) · 더블클릭/Enter = 소스 탭 + 일치 줄 · 우클릭 = 탐색기 메뉴 부분집합.
use crate::exp_icons::{self, IconKind};
use crate::filterbar::FilterBar;
use crate::findbar::BtnKind;
use crate::findobj_engine::{EngineMsg, FindHit, FindQuery, FindWhat};
use nexa_ctl::controls::combo::ComboItem;
use nexa_ctl::controls::ctxmenu::{ContextMenu, CtxItem};
use nexa_ctl::controls::{
    Button, CheckCombo, Checkbox, ComboControl, SplitAxis, SplitBand, SplitEvent, Splitter, Switch,
};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::{FontPrefs, IconImage, Theme};
use nexa_ctl::tokens::{hover_alpha, IntentFade, LatestIntent};
use nexa_ctl::{
    BusyState, Control, EditCtxAction, InputEvent, Invalidations, ScrollBars, TextBox, Widget,
};
use nexa_gfx::{Font, Surface};
use nsql_catalog::find::FindPat;
use nsql_catalog::{ObjectInfo, ObjectKind};
use nsql_i18n::{t, tf, Msg};
use nsql_script::ConnectSpec;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Instant, SystemTime};
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// 호스트 동작.
#[derive(Clone, Debug)]
pub(crate) enum FoAction {
    None,
    Paint,
    Close,
    /// 검색 시작(조건 · 서버 하나 또는 전체) — 호스트가 엔진에 넘기고 `started(n)`으로 서버 수를 돌려준다.
    /// 검색 시작(질의 · 고른 서버들 = 빈 목록이면 전체).
    Search(Box<FindQuery>, Vec<ConnectSpec>),
    Stop,
    OpenSource {
        server: Option<ConnectSpec>,
        obj: ObjectInfo,
        line: u32,
        /// 미리보기 탭으로(줄 클릭 + "미리보기" 스위치 켬 · 10-16) · false = 정식 탭.
        preview: bool,
    },
    /// "미리보기" 스위치가 바뀌었다 → 호스트가 설정 `findobj.preview_click`에 즉시 저장.
    PreviewClick(bool),
    Reveal {
        server: Option<ConnectSpec>,
        obj: ObjectInfo,
        /// 선택한 미리보기 줄이 컬럼이면 그 컬럼까지(탐색기 `RevealTarget.member` · 10-16).
        member: Option<String>,
    },
    Copy(String),
    GenSelect {
        server: Option<ConnectSpec>,
        obj: ObjectInfo,
    },
}

/// 결과 한 행 = 객체 하나(여러 일치는 안에 모은다).
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub server: Option<ConnectSpec>,
    pub label: String,
    pub db: Option<String>,
    pub schema: String,
    pub name: String,
    pub kind: ObjectKind,
    pub name_hit: bool,
    pub comment: Option<String>,
    pub cols: Vec<(String, String)>,
    pub src: Vec<(u32, String)>,
}

type RowKey = (String, String, String, String, ObjectKind);

impl Row {
    fn key(&self) -> RowKey {
        (
            self.label.clone(),
            self.db.clone().unwrap_or_default(),
            self.schema.to_lowercase(),
            self.name.to_lowercase(),
            self.kind,
        )
    }

    fn obj(&self) -> ObjectInfo {
        ObjectInfo {
            db: self.db.clone().unwrap_or_default(),
            schema: self.schema.clone(),
            name: self.name.clone(),
            kind: self.kind,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        }
    }

    fn hit_count(&self) -> usize {
        usize::from(self.name_hit)
            + usize::from(self.comment.is_some())
            + self.cols.len()
            + self.src.len()
    }

    /// "일치" 열 글(이름 · 설명 · 컬럼 N · 소스 N줄).
    fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.name_hit {
            parts.push(t(Msg::FoMatchName).to_string());
        }
        if self.comment.is_some() {
            parts.push(t(Msg::FoMatchComment).to_string());
        }
        if !self.cols.is_empty() {
            parts.push(tf(Msg::FoMatchColumns, &[&self.cols.len().to_string()]));
        }
        if !self.src.is_empty() {
            parts.push(tf(Msg::FoMatchSource, &[&self.src.len().to_string()]));
        }
        parts.join(" · ")
    }

    /// ★ 거르기 건초(소문자 · 10-16 사용자 "거르기 동작 모호"): 화면의 모든 열 + 컬럼 이름 + 설명 — 종류 · DB · 스키마 · 이름 · 서버 · 일치 요약.
    fn hay_lower(&self) -> String {
        let cols: Vec<&str> = self.cols.iter().map(|(c, _)| c.as_str()).collect();
        format!(
            "{}
{}
{}
{}
{}
{}
{}
{}",
            self.kind.code(),
            self.db.as_deref().unwrap_or(""),
            self.schema,
            self.name,
            self.label,
            self.summary(),
            cols.join(
                "
"
            ),
            self.comment.as_deref().unwrap_or("")
        )
        .to_lowercase()
    }

    /// 전체 이름(인용 없음 · SQL Server `DB.스키마.이름`).
    fn full_name(&self) -> String {
        let mut v: Vec<&str> = Vec::new();
        if let Some(db) = self.db.as_deref().filter(|d| !d.is_empty()) {
            v.push(db);
        }
        if !self.schema.is_empty() {
            v.push(&self.schema);
        }
        v.push(&self.name);
        v.join(".")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Query,
    Schema,
    Filter,
    List,
    /// 미리보기 줄 목록(10-16 · 키보드 ↑/↓ = 미리보기 줄 · Enter = 정식 열기).
    Preview,
    // ── 입력 칸 · 목록이 아닌 Tab 정지(T-239 3단계 · 12-29) — 버튼 · 서버 콤보 · 체크 · 체크 묶음(정지 하나 + ←→) · 스위치.
    Run,
    Server,
    AllDbs,
    Targets,
    Kinds,
    Whats,
    PreviewSw,
    Open,
    Reveal,
    Close,
}

impl Focus {
    /// Tab 한 바퀴 = **화면 자리 순**(위 → 아래 · 같은 줄은 왼쪽 → 오른쪽). 옛 순서 Query → Schema → Filter → List → Preview 는 그 안에 그대로.
    const ORDER: [Focus; 15] = [
        Focus::Query,
        Focus::Run,
        Focus::Server,
        Focus::AllDbs,
        Focus::Schema,
        Focus::Targets,
        Focus::Kinds,
        Focus::Filter,
        Focus::Whats,
        Focus::List,
        Focus::PreviewSw,
        Focus::Preview,
        Focus::Open,
        Focus::Reveal,
        Focus::Close,
    ];

    /// 입력 칸 · 목록이 아닌 정지인가(Enter/Space 가 그 컨트롤의 동작).
    fn is_ctl(self) -> bool {
        !matches!(
            self,
            Focus::Query | Focus::Schema | Focus::Filter | Focus::List | Focus::Preview
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SortKey {
    Kind,
    Name,
    Schema,
    Server,
    Hits,
}

/// 미리보기 한 줄 = (줄 번호 · 글 · 강조 구간들(바이트)).
struct PreLine {
    no: Option<u32>,
    text: String,
    spans: Vec<(usize, usize)>,
    /// 컬럼 일치 줄이면 그 컬럼 이름(탐색기에서 보기 = 컬럼까지 · 10-16).
    col: Option<String>,
}

/// 진행(작업 단위 · 113 §3 진행 패널).
#[derive(Default)]
struct Progress {
    servers_total: usize,
    servers_planned: usize,
    servers_done: usize,
    schemas: usize,
    tasks_total: usize,
    tasks_done: usize,
    scanned: usize,
    hits: usize,
    started_at: Option<SystemTime>,
    ended_at: Option<SystemTime>,
    started: Option<Instant>,
    elapsed_ms: u128,
    notes: Vec<String>,
    errors: Vec<String>,
    /// 서버마다 계획/완료 표식(메시지 중복 방어 · 차례 = 엔진 `server`).
    planned: Vec<bool>,
    done: Vec<bool>,
    /// 마지막으로 끝난 작업(서버 · 스키마 · 단계 · ms) — 진행 둘째 줄.
    last_task: Option<String>,
}

pub(crate) struct FindObjWin {
    window: Option<Rc<Window>>,
    surface: Option<crate::present::Presenter>,
    scale: f32,
    cursor: (i32, i32),
    shift: bool,
    primary: bool,
    memo: crate::wingeom::Memo,
    last: Option<((i32, i32), (f64, f64))>,
    epoch: Instant,
    // 조건
    /// ★ 검색어 = 객체 탐색기와 **같은 필터 틀**(사용자 10-16 · `FilterBar` = × 지우기 · 토글 Aa·ab·(.*) 틀 안 · 혜성 링 틀 둘레).
    qbar: FilterBar,
    schema: TextBox,
    /// ★ SQL Server 전 DB 검색(설정 `findobj.all_dbs` · 탐색기 검색 설정과 독립 · 사용자 10-15).
    all_dbs: Checkbox,
    run_btn: Button,
    /// ★ 서버 = 체크박스 다중 선택(10-16 사용자 · nexa-ctl `CheckCombo` 208차 · 전부 체크 = 전체).
    server: CheckCombo,
    /// 서버 목록 열린 채 바깥 클릭 = 닫고 통과(`ui.ctxmenu_passthrough` · 호스트가 넣음).
    passthrough: bool,
    servers: Vec<(Option<ConnectSpec>, String)>,
    /// 이번 검색이 엔진에 넘긴 서버(엔진 `server` 번호 = 이 차례).
    run_specs: Vec<ConnectSpec>,
    targets: Vec<Checkbox>,
    target_labels: Vec<String>,
    kinds: Vec<Checkbox>,
    kind_labels: Vec<String>,
    // 결과(마스터) + 보기(거름·정렬)
    rows: Vec<Row>,
    index: HashMap<RowKey, usize>,
    view: Vec<usize>,
    filter: TextBox,
    whats: Vec<Checkbox>,
    what_labels: Vec<String>,
    sort: (SortKey, bool),
    hdr_rects: Vec<(SortKey, Rect)>,
    sel: Option<usize>,
    hover: Option<usize>,
    scroll_y: i32,
    bars: ScrollBars,
    list_rect: Rect,
    row_h: i32,
    focus: Focus,
    /// 마지막 입력 칸 · 목록 포커스 — 마우스 뒤에는 입력 칸 아닌 정지의 포커스를 걷고 여기로 돌아온다(T-239 R7).
    last_box: Focus,
    /// 체크 묶음(대상 · 종류 · 일치)의 커서(묶음 = 정지 하나 · ←→ 로 옮긴다).
    grp_cur: [usize; 3],
    /// 서버 목록을 마우스로 열었다(닫히면 `last_box` 로 · 키보드로 연 것은 서버 정지에 남는다).
    server_by_mouse: bool,
    /// 자체 시험(`win.key:` · `win.click:`)이 돌려받은 마지막 동작 이름.
    test_note: &'static str,
    last_click: Option<(usize, Instant)>,
    // 미리보기
    split: f32,
    /// 목록 ↔ 미리보기 스플리터 = 메인 창과 같은 부품(nexa-ctl `Splitter` · 사용자 10-16).
    splitter: Splitter,
    pre_rect: Rect,
    pre_lines: Vec<PreLine>,
    pre_scroll: i32,
    pre_head: String,
    /// ★ 미리보기 줄 선택(인덱스 · 10-16 "줄 단위 선택·강조") · hover 페이드(행 속도 · 지나가는 줄은 효과에 닿지 않음).
    pre_sel: Option<usize>,
    pre_hover: IntentFade,
    /// 결과 목록 행 hover 페이드(사용자 10-16 "서서히 밝아짐을 상단 목록에도") — `hover`(즉시 판정)와 별개로 그리기만 페이드.
    list_hover: IntentFade,
    /// ★ 미리보기 열기 **의도**(결과 행 · 줄 번호 · 10-16 "밀린 요청은 버리고 최신만" · docs/99 `LatestIntent`): 클릭·↑/↓는 목표만 덮어쓰고,
    ///   `tick`이 120 ms 머문 마지막 목표만 `pending`으로 올린다(연타 중간 줄은 요청조차 안 나간다).
    preview_intent: LatestIntent<(usize, u32)>,
    /// 확정된 의도 → 호스트가 `take_pending`으로 수거해 연다. (등록 시각 · 입력 종류 = 지연 계측 `[preview]` 로그 · 10-16)
    pending: Option<(FoAction, Instant, &'static str)>,
    /// 마지막 의도의 입력 종류("key"/"click") — 의도 확정 때 로그에 붙인다.
    intent_src: &'static str,
    /// 마지막 왼쪽 **누름**을 누가 먹었나(`findobj.dump` `consumed=` · 사용자 10-16 "다른 컨트롤이 먼저 마우스 사건을 처리하는지"):
    /// 창의 마우스 경로는 스위치 → 팝업 → 서버 목록 → 스플리터 → 머리 → 상자들 → 체크·버튼 → 목록 → 미리보기 순으로 보는데,
    /// 미리보기 줄에 닿기 전 어느 분기가 돌려보냈는지 이름으로 남긴다(`none` = 아무 데도 안 닿음).
    consumed: &'static str,
    /// 마지막으로 미리보기를 연 (결과 행 · 줄): 같은 행의 **다른 줄** = 지연 없이 즉시(호스트가 재조회 없이 줄만 옮긴다) ·
    /// **같은 줄** = 요청 자체를 안 낸다(마지막 줄에서 ↓ 연타 → 중복 요청 → 1행 정식 탭이 열리던 결함 · 사용자 10-16).
    last_opened: Option<(usize, u32)>,
    /// "미리보기" 스위치(미리보기 머리글 왼쪽 · 설정 `findobj.preview_click`과 같은 값).
    preview_sw: Switch,
    // 진행
    rev: u64,
    running: bool,
    prog: Progress,
    // 버튼·메뉴
    open_btn: Button,
    reveal_btn: Button,
    close_btn: Button,
    menu: ContextMenu,
    menu_row: Option<usize>,
    icons: HashMap<(IconKind, i32), Rc<IconImage>>,
    max_hits: usize,
    lines_per_object: usize,
}

/// 시각 → 로컬 `HH:MM:SS`(없으면 `-`).
fn fmt_clock(t: Option<SystemTime>) -> String {
    match t {
        None => "-".to_string(),
        Some(t) => {
            let l = nsql_log::local_at(t);
            format!("{:02}:{:02}:{:02}", l.hour, l.min, l.sec)
        }
    }
}

impl crate::memstat::MemSource for FindObjWin {
    fn mem_report(&self, acc: &mut crate::memstat::Acc) {
        acc.add(crate::memstat::Cat::FindObj, self.approx_bytes());
    }
}

impl FindObjWin {
    pub(crate) fn new() -> Self {
        let tmsgs = [
            Msg::FoTargetName,
            Msg::FoTargetComment,
            Msg::FoTargetColumn,
            Msg::FoTargetSource,
        ];
        let kmsgs = [
            Msg::FoKindRelations,
            Msg::FoKindRoutines,
            Msg::FoKindTriggers,
            Msg::FoKindOthers,
        ];
        let targets = tmsgs.iter().map(|m| Checkbox::new(t(*m), true)).collect();
        let target_labels: Vec<String> = tmsgs.iter().map(|m| t(*m).to_string()).collect();
        let kinds = kmsgs.iter().map(|m| Checkbox::new(t(*m), true)).collect();
        let kind_labels = kmsgs.iter().map(|m| t(*m).to_string()).collect();
        let whats = tmsgs.iter().map(|m| Checkbox::new(t(*m), true)).collect();
        let what_labels = target_labels.clone();
        Self {
            window: None,
            surface: None,
            scale: 1.0,
            cursor: (0, 0),
            shift: false,
            primary: false,
            memo: crate::wingeom::Memo::default(),
            last: None,
            epoch: Instant::now(),
            qbar: FilterBar::new(t(Msg::FoQueryHint), &[]),
            // × 지우기 = 글이 있을 때만(검색어 상자와 같은 규칙 · 사용자 10-16 "거르기에도 × 표시·동작").
            schema: TextBox::new(t(Msg::FoSchemaHint)).with_clearable(),
            all_dbs: Checkbox::new(t(Msg::FoAllDbs), true),
            run_btn: Button::new(t(Msg::FoSearch)),
            server: CheckCombo::new(
                Vec::new(),
                None,
                t(Msg::FoServerAll),
                t(Msg::FoServerNone),
                t(Msg::FoServerMany),
            ),
            passthrough: false,
            servers: Vec::new(),
            run_specs: Vec::new(),
            targets,
            target_labels,
            kinds,
            kind_labels,
            rows: Vec::new(),
            index: HashMap::new(),
            view: Vec::new(),
            filter: TextBox::new(t(Msg::FoFilterHint)).with_clearable(),
            whats,
            what_labels,
            sort: (SortKey::Name, true),
            hdr_rects: Vec::new(),
            sel: None,
            hover: None,
            scroll_y: 0,
            bars: ScrollBars::new(),
            list_rect: Rect::default(),
            row_h: 0,
            focus: Focus::Query,
            last_box: Focus::Query,
            grp_cur: [0; 3],
            server_by_mouse: false,
            test_note: "-",
            last_click: None,
            split: 0.6,
            splitter: Splitter::new(SplitAxis::Horizontal),
            pre_rect: Rect::default(),
            pre_lines: Vec::new(),
            pre_scroll: 0,
            pre_head: String::new(),
            pre_sel: None,
            pre_hover: IntentFade::rows(),
            list_hover: IntentFade::rows(),
            preview_intent: LatestIntent::new(120),
            pending: None,
            intent_src: "",
            consumed: "",
            last_opened: None,
            preview_sw: Switch::new(t(Msg::FoPreviewSwitch), true),
            rev: 0,
            running: false,
            prog: Progress::default(),
            open_btn: Button::new(t(Msg::FoOpenEditor)),
            reveal_btn: Button::new(t(Msg::FoReveal)),
            close_btn: Button::new(t(Msg::SpBtnClose)),
            menu: ContextMenu::new(),
            menu_row: None,
            icons: HashMap::new(),
            max_hits: 2000,
            lines_per_object: 10,
        }
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    fn opt(&self, k: BtnKind) -> bool {
        self.qbar.is_on(k)
    }

    fn set_opt(&mut self, k: BtnKind, on: bool) {
        self.qbar.set_checked(k, on);
    }

    /// 설정 `findobj.all_dbs` → 창 토글(열 때 · 설정 변경 때).
    pub(crate) fn set_all_dbs(&mut self, on: bool) {
        self.all_dbs.set_checked(on);
    }

    pub(crate) fn all_dbs(&self) -> bool {
        self.all_dbs.is_checked()
    }

    pub(crate) fn set_limits(&mut self, max_hits: usize, lines_per_object: usize) {
        self.max_hits = max_hits;
        self.lines_per_object = lines_per_object;
    }

    /// `ui.ctxmenu_passthrough`(사용자 10-16): 서버 목록이 열린 채 바깥을 누르면 닫고 **그 클릭을 바로 진행**할지.
    pub(crate) fn set_passthrough(&mut self, on: bool) {
        self.passthrough = on;
    }

    pub(crate) fn set_remembered(&mut self, targets: &str, kinds: &str) {
        let on = |list: &str, key: &str| list.split(',').any(|s| s.trim() == key);
        if !targets.trim().is_empty() {
            for (cb, key) in self
                .targets
                .iter_mut()
                .zip(["name", "comment", "column", "source"])
            {
                cb.set_checked(on(targets, key));
            }
        }
        if !kinds.trim().is_empty() {
            for (cb, key) in
                self.kinds
                    .iter_mut()
                    .zip(["relations", "routines", "triggers", "others"])
            {
                cb.set_checked(on(kinds, key));
            }
        }
    }

    pub(crate) fn remembered(&self) -> (String, String) {
        let pick = |cbs: &[Checkbox], keys: [&str; 4]| -> String {
            cbs.iter()
                .zip(keys)
                .filter(|(cb, _)| cb.is_checked())
                .map(|(_, k)| k)
                .collect::<Vec<_>>()
                .join(",")
        };
        (
            pick(&self.targets, ["name", "comment", "column", "source"]),
            pick(&self.kinds, ["relations", "routines", "triggers", "others"]),
        )
    }

    pub(crate) fn set_servers(&mut self, servers: Vec<(Option<ConnectSpec>, String)>) {
        // 체크 상태는 **라벨(끝점)** 값으로 이어받는다(목록이 바뀌어도 고른 서버 유지 · 새 서버 = 켬).
        let items: Vec<ComboItem> = servers
            .iter()
            .map(|(_, label)| ComboItem::new(label.clone(), label.clone()))
            .collect();
        self.server.set_items(items);
        self.servers = servers;
    }

    /// 검색 시작 때 창이 아는 서버 목록(엔진 `server` 번호 = 이 목록 차례).
    pub(crate) fn servers(&self) -> &[(Option<ConnectSpec>, String)] {
        &self.servers
    }

    pub(crate) fn open(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        near: Option<(i32, i32, u32)>,
        owner: Option<&Window>,
        preset: Option<&str>,
    ) {
        if let Some(q) = preset.filter(|q| !q.trim().is_empty()) {
            self.qbar.set_text(q);
        }
        if let Some(w) = &self.window {
            crate::winfocus::focus(w);
            self.own_focus(Focus::Query);
            self.redraw();
            return;
        }
        let Some(o) = crate::winhost::open_window(
            el,
            crate::winhost::OpenSpec {
                title: format!("Nexa SQL - {}", t(Msg::WinFindObjects)),
                theme,
                near,
                dy: 40,
                owner,
                memo: Some(&self.memo),
                default_size: (1000.0, 720.0),
                ime: true,
            },
        ) else {
            return;
        };
        self.scale = o.scale;
        self.surface = o.surface;
        self.window = Some(o.window);
        self.own_focus(Focus::Query);
        self.redraw();
    }

    pub(crate) fn close(&mut self) {
        self.last = self.window.as_deref().and_then(crate::winhost::last_geom);
        self.surface = None;
        self.window = None;
        self.menu.close();
        self.running = false;
        self.qbar.set_search_state(BusyState::Idle);
        self.run_btn.set_label(t(Msg::FoSearch));
        // ★ 닫히면 결과를 **전부 놓는다**(사용자 10-16 "닫으면 메모리 회수") — 검색어·옵션은 남는다. 다시 열면 빈 창.
        self.release_results();
    }

    /// ★ 결과 메모리 어림(바이트 · 원장 `Cat::FindObj`): 행(글자열·컬럼·소스 줄) + 색인 열쇠 + 보기 + 미리보기 줄 + 아이콘 비트맵.
    pub(crate) fn approx_bytes(&self) -> u64 {
        let rows: u64 = self
            .rows
            .iter()
            .map(|r| {
                let strs = r.label.len()
                    + r.schema.len()
                    + r.name.len()
                    + r.db.as_ref().map_or(0, String::len)
                    + r.comment.as_ref().map_or(0, String::len)
                    + r.cols
                        .iter()
                        .map(|(a, b)| a.len() + b.len() + 48)
                        .sum::<usize>()
                    + r.src.iter().map(|(_, t)| t.len() + 32).sum::<usize>();
                (std::mem::size_of::<Row>() + strs) as u64
            })
            .sum();
        let index: u64 = self
            .index
            .keys()
            .map(|(a, b, c, d, _)| (a.len() + b.len() + c.len() + d.len() + 64) as u64)
            .sum();
        let view = (self.view.len() * std::mem::size_of::<usize>()) as u64;
        let pre: u64 = self
            .pre_lines
            .iter()
            .map(|l| {
                (std::mem::size_of::<PreLine>()
                    + l.text.len()
                    + l.spans.len() * 16
                    + l.col.as_ref().map_or(0, String::len)) as u64
            })
            .sum();
        let icons: u64 = self
            .icons
            .keys()
            .map(|(_, px)| (*px as u64) * (*px as u64) * 4)
            .sum();
        rows + index + view + pre + icons
    }

    /// 결과를 쥐고 있나(주기 정리의 놓친 대상 판정).
    pub(crate) fn holds_results(&self) -> bool {
        !self.rows.is_empty() || !self.pre_lines.is_empty() || !self.icons.is_empty()
    }

    /// ★ 결과 전부 해제 + 용량 반납(닫힘 · 주기 정리 안전망). 돌려주는 값 = 놓은 바이트 어림.
    pub(crate) fn release_results(&mut self) -> u64 {
        let before = self.approx_bytes();
        self.reset_results();
        self.rows.shrink_to_fit();
        self.index.shrink_to_fit();
        self.view.shrink_to_fit();
        self.pre_lines.shrink_to_fit();
        self.icons.clear();
        self.last_opened = None;
        before
    }

    pub(crate) fn set_memo(&mut self, m: crate::wingeom::Memo) {
        self.memo = m;
    }

    pub(crate) fn take_last(&mut self) -> Option<((i32, i32), (f64, f64))> {
        self.last.take()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub(crate) fn window(&self) -> Option<&Window> {
        self.window.as_deref()
    }

    pub(crate) fn is(&self, id: WindowId) -> bool {
        self.window.as_ref().is_some_and(|w| w.id() == id)
    }

    pub(crate) fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    pub(crate) fn rev(&self) -> u64 {
        self.rev
    }

    pub(crate) fn is_running(&self) -> bool {
        self.running
    }

    // ── 검색 ───────────────────────────────────────────────────────────────────────────────────────

    fn build_query(&self) -> Option<FindQuery> {
        let text = self.qbar.display_text().trim().to_string();
        if text.is_empty() {
            return None;
        }
        let tg: Vec<bool> = self.targets.iter().map(Checkbox::is_checked).collect();
        let kd: Vec<bool> = self.kinds.iter().map(Checkbox::is_checked).collect();
        let mut kinds: Vec<ObjectKind> = Vec::new();
        if kd[0] {
            kinds.extend([
                ObjectKind::Table,
                ObjectKind::View,
                ObjectKind::MaterializedView,
                ObjectKind::ExternalTable,
                ObjectKind::ForeignTable,
            ]);
        }
        if kd[1] {
            kinds.extend([
                ObjectKind::Procedure,
                ObjectKind::Function,
                ObjectKind::Package,
                ObjectKind::PackageBody,
                ObjectKind::Type,
                ObjectKind::Aggregate,
            ]);
        }
        if kd[2] {
            kinds.extend([
                ObjectKind::Trigger,
                ObjectKind::SchemaTrigger,
                ObjectKind::EventTrigger,
            ]);
        }
        if kd[3] {
            kinds.extend([
                ObjectKind::Sequence,
                ObjectKind::Synonym,
                ObjectKind::Index,
                ObjectKind::Queue,
                ObjectKind::DbLink,
                ObjectKind::JavaClass,
                ObjectKind::Job,
                ObjectKind::SchedulerJob,
                ObjectKind::SchedulerProgram,
                ObjectKind::Extension,
            ]);
        }
        let kinds_all = kd.iter().all(|k| *k);
        let schemas: Vec<String> = self
            .schema
            .display_text()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Some(FindQuery {
            pat: FindPat {
                text,
                case_sensitive: self.opt(BtnKind::Case),
                whole_word: self.opt(BtnKind::Word),
            },
            regex: self.opt(BtnKind::Regex),
            names: tg[0],
            comments: tg[1],
            columns: tg[2],
            source: tg[3],
            kinds,
            kinds_all,
            schemas,
            max_hits: self.max_hits,
            lines_per_object: self.lines_per_object,
            all_dbs: self.all_dbs.is_checked(),
        })
    }

    /// 고른 서버들(빈 목록 = 전체 · 전부 체크도 전체).
    fn selected_servers(&self) -> Vec<ConnectSpec> {
        if self.server.all_checked() {
            return Vec::new();
        }
        let on = self.server.checked_values();
        self.servers
            .iter()
            .filter(|(_, label)| on.iter().any(|v| v == label))
            .filter_map(|(k, _)| k.clone())
            .collect()
    }

    /// 결과·보기·미리보기·진행을 비운다(새 검색 시작 · 검색 거부 때).
    fn reset_results(&mut self) {
        self.rows.clear();
        self.index.clear();
        self.view.clear();
        self.sel = None;
        self.hover = None;
        self.scroll_y = 0;
        self.pre_lines.clear();
        self.pre_head.clear();
        self.prog = Progress::default();
    }

    fn start(&mut self) -> FoAction {
        let Some(q) = self.build_query() else {
            self.prog.notes = vec![t(Msg::FoStatusNeedQuery).to_string()];
            self.redraw();
            return FoAction::None;
        };
        // 서버를 하나도 안 골랐으면 검색하지 않고 안내(빈 목록 = "전체"와 구분 · T-358) — 이전 결과도 비운다(협업 V1 ② "옛 결과가 남음").
        if !self.server.is_empty() && self.server.checked_values().is_empty() {
            self.reset_results();
            self.prog.notes = vec![t(Msg::FoServerNone).to_string()];
            self.redraw();
            return FoAction::None;
        }
        self.rev += 1;
        self.reset_results();
        self.prog.started_at = Some(SystemTime::now());
        self.prog.started = Some(Instant::now());
        self.running = true;
        self.qbar.set_search_state(BusyState::Running);
        self.run_btn.set_label(t(Msg::FoStop));
        self.redraw();
        FoAction::Search(Box::new(q), self.selected_servers())
    }

    /// 호스트가 엔진에 넘긴 서버들(차례 = 엔진 `server` 번호).
    pub(crate) fn started(&mut self, specs: Vec<ConnectSpec>) {
        self.prog.servers_total = specs.len();
        self.prog.planned = vec![false; specs.len()];
        self.prog.done = vec![false; specs.len()];
        self.run_specs = specs;
        if self.prog.servers_total == 0 {
            self.finish();
            self.prog.notes.push(t(Msg::FoNoServers).to_string());
        }
        self.redraw();
    }

    fn finish(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        self.prog.ended_at = Some(SystemTime::now());
        self.prog.elapsed_ms = self.prog.started.map_or(0, |s| s.elapsed().as_millis());
        self.qbar.set_search_state(BusyState::Done);
        self.run_btn.set_label(t(Msg::FoSearch));
    }

    fn stop(&mut self) -> FoAction {
        if !self.running {
            return FoAction::None;
        }
        self.finish();
        self.prog.notes.push(t(Msg::FoStopped).to_string());
        self.redraw();
        FoAction::Stop
    }

    /// 엔진 메시지를 합친다(rev가 다르면 버림).
    pub(crate) fn push_msg(&mut self, m: EngineMsg) {
        match m {
            EngineMsg::Planned {
                rev,
                server,
                schemas,
                tasks,
                note,
                label,
            } => {
                if rev != self.rev || !self.running {
                    return;
                }
                if self.prog.planned.get(server).copied().unwrap_or(true) {
                    return;
                }
                self.prog.planned[server] = true;
                self.prog.servers_planned += 1;
                self.prog.schemas += schemas;
                self.prog.tasks_total += tasks;
                if let Some(n) = note {
                    self.note(format!("{label}: {n}"));
                }
            }
            EngineMsg::Task {
                rev,
                server,
                label,
                stage,
                schema,
                hits,
                scanned,
                note,
                ms,
            } => {
                if rev != self.rev || !self.running {
                    return;
                }
                self.prog.tasks_done += 1;
                self.prog.scanned += scanned;
                self.prog.last_task = Some(format!("{label} · {schema} · {stage:?} · {ms} ms"));
                let spec = self.run_specs.get(server).cloned();
                for h in hits {
                    self.merge(spec.clone(), &label, h);
                }
                if let Some(n) = note {
                    self.note(format!("{label}: {n}"));
                }
                self.apply_view();
            }
            EngineMsg::ServerDone {
                rev,
                server,
                label,
                err,
            } => {
                if rev != self.rev || !self.running {
                    return;
                }
                if self.prog.done.get(server).copied().unwrap_or(true) {
                    return;
                }
                self.prog.done[server] = true;
                self.prog.servers_done += 1;
                if let Some(e) = err {
                    self.prog.errors.push(format!("{label}: {e}"));
                }
                if self.prog.servers_done >= self.prog.servers_total {
                    self.finish();
                }
            }
        }
        self.redraw();
    }

    fn note(&mut self, n: String) {
        if !self.prog.notes.contains(&n) {
            self.prog.notes.push(n);
        }
    }

    fn merge(&mut self, server: Option<ConnectSpec>, label: &str, h: FindHit) {
        let probe = Row {
            server,
            label: label.to_string(),
            db: h.db.clone(),
            schema: h.schema.clone(),
            name: h.name.clone(),
            kind: h.kind,
            name_hit: false,
            comment: None,
            cols: Vec::new(),
            src: Vec::new(),
        };
        let key = probe.key();
        let i = match self.index.get(&key) {
            Some(&i) => i,
            None => {
                self.rows.push(probe);
                let i = self.rows.len() - 1;
                self.index.insert(key, i);
                i
            }
        };
        let row = &mut self.rows[i];
        match h.what {
            FindWhat::Name => row.name_hit = true,
            FindWhat::Comment(c) => row.comment = Some(c),
            FindWhat::Column { column, data_type } => row.cols.push((column, data_type)),
            FindWhat::Source { line, text } => row.src.push((line, text)),
        }
        self.prog.hits += 1;
    }

    // ── 보기(거름 · 정렬) ───────────────────────────────────────────────────────────────────────────

    /// 결과 거르기 + 정렬 → `view`. 선택 행은 유지.
    /// ★ 규칙(10-16 사용자 "거르기 동작 모호 · 필요하면 퍼지"): 띄어쓰기로 나눈 **낱말마다 AND** · 낱말은 화면의 모든 열(종류·DB·스키마·이름·서버·일치)
    ///   그리고 컬럼 이름 · 설명의 **부분 문자열**이거나, **이름의 퍼지 부분열**(`spplan` → `SP_DMP_PLAN_…` · Ctrl+P와 같은 점수 함수)이면 일치.
    ///   거른 뒤 스크롤을 새 길이 안으로 당긴다(종전 = 내려 둔 스크롤이 남아 **빈 화면** = "1433 입력 시 아무것도 안 보임"의 원인).
    fn apply_view(&mut self) {
        let keep = self.sel.and_then(|v| self.view.get(v).copied());
        let f = self.filter.display_text().trim().to_lowercase();
        let words: Vec<String> = f.split_whitespace().map(String::from).collect();
        let wq: Vec<Vec<char>> = words.iter().map(|w| w.chars().collect()).collect();
        let w: Vec<bool> = self.whats.iter().map(Checkbox::is_checked).collect();
        let all_w = w.iter().all(|x| *x);
        let mut v: Vec<usize> = (0..self.rows.len())
            .filter(|&i| {
                let r = &self.rows[i];
                if !all_w {
                    let ok = (w[0] && r.name_hit)
                        || (w[1] && r.comment.is_some())
                        || (w[2] && !r.cols.is_empty())
                        || (w[3] && !r.src.is_empty());
                    if !ok {
                        return false;
                    }
                }
                if words.is_empty() {
                    return true;
                }
                let hay = r.hay_lower();
                let name_l = r.name.to_lowercase();
                words.iter().zip(&wq).all(|(w, q)| {
                    hay.contains(w.as_str())
                        || crate::palette::fuzzy_score_lower(q, &name_l).is_some()
                })
            })
            .collect();
        let (key, asc) = self.sort;
        let rows = &self.rows;
        let nat = nexa_ctl::natural::cmp_names;
        v.sort_by(|&a, &b| {
            let (ra, rb) = (&rows[a], &rows[b]);
            let o = match key {
                SortKey::Kind => ra
                    .kind
                    .code()
                    .cmp(rb.kind.code())
                    .then_with(|| nat(&ra.name, &rb.name)),
                SortKey::Name => nat(&ra.name, &rb.name).then_with(|| nat(&ra.schema, &rb.schema)),
                SortKey::Schema => {
                    nat(&ra.schema, &rb.schema).then_with(|| nat(&ra.name, &rb.name))
                }
                SortKey::Server => nat(&ra.label, &rb.label)
                    .then_with(|| nat(&ra.schema, &rb.schema))
                    .then_with(|| nat(&ra.name, &rb.name)),
                SortKey::Hits => rb
                    .hit_count()
                    .cmp(&ra.hit_count())
                    .then_with(|| nat(&ra.name, &rb.name)),
            };
            if asc {
                o
            } else {
                o.reverse()
            }
        });
        // ★ 선택 행의 화면 y를 기억 → 검색 중 새 결과가 이름순으로 위에 끼어들어도 **선택한 행은 같은 자리에**(사용자 10-16 "검색 중
        //   행 클릭 → 버튼 클릭이 안 됨" = 그 사이 목록이 밀려 다른 행이 선택되던 가설 · 협업 재현 = 기동 명령은 정상).
        let anchor_y = self
            .sel
            .map(|v| v as i32 * self.row_h.max(1) - self.scroll_y);
        self.view = v;
        self.sel = keep.and_then(|k| self.view.iter().position(|&i| i == k));
        if self.sel.is_none() {
            self.pre_lines.clear();
            self.pre_head.clear();
        }
        if let (Some(v), Some(ay)) = (self.sel, anchor_y) {
            self.scroll_y = v as i32 * self.row_h.max(1) - ay;
        }
        // 스크롤을 새 내용 길이 안으로(빈 화면 방지) · 선택 행이 남았으면 보이게.
        let content_h = self.view.len() as i32 * self.row_h.max(1);
        self.scroll_y = self
            .scroll_y
            .clamp(0, (content_h - self.list_rect.h).max(0));
        if let Some(v) = self.sel {
            self.ensure_visible(v);
        }
    }

    fn set_sort(&mut self, key: SortKey) {
        self.sort = if self.sort.0 == key {
            (key, !self.sort.1)
        } else {
            (key, true)
        };
        self.apply_view();
    }

    // ── 미리보기 ───────────────────────────────────────────────────────────────────────────────────

    fn select(&mut self, v: Option<usize>) {
        if self.sel != v {
            self.sel = v;
            self.pre_scroll = 0;
            self.rebuild_preview();
        }
    }

    fn sel_row(&self) -> Option<usize> {
        self.sel.and_then(|v| self.view.get(v).copied())
    }

    fn spans(&self, text: &str) -> Vec<(usize, usize)> {
        let needle = self.qbar.text().trim().to_string();
        if needle.is_empty() || self.opt(BtnKind::Regex) {
            return Vec::new();
        }
        let (hay, nd) = if self.opt(BtnKind::Case) {
            (text.to_string(), needle)
        } else {
            (text.to_lowercase(), needle.to_lowercase())
        };
        if hay.len() != text.len() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(i) = hay[from..].find(&nd) {
            // 소문자 사본의 자리 → 원문의 글자 경계일 때만 강조(전체 길이가 같아도 글자별 길이는 다를 수 있다 · T-579).
            let (a, b) = (from + i, from + i + nd.len());
            if text.is_char_boundary(a) && text.is_char_boundary(b) {
                out.push((a, b));
            }
            from += i + nd.len();
            if from >= hay.len() {
                break;
            }
        }
        out
    }

    fn rebuild_preview(&mut self) {
        self.pre_lines.clear();
        let Some(i) = self.sel_row() else {
            self.pre_head.clear();
            return;
        };
        let r = self.rows[i].clone();
        let kind = format!("{:?}", r.kind).to_uppercase();
        self.pre_head = format!("{} ({} · {})", r.full_name(), kind, r.label);
        let mut lines = Vec::new();
        if r.name_hit {
            let text = r.name.clone();
            let spans = self.spans(&text);
            lines.push(PreLine {
                no: None,
                text,
                spans,
                col: None,
            });
        }
        if let Some(c) = &r.comment {
            let text = format!("» {c}");
            let spans = self.spans(&text);
            lines.push(PreLine {
                no: None,
                text,
                spans,
                col: None,
            });
        }
        for (c, ty) in &r.cols {
            let text = format!("{c}  {ty}");
            let spans = self.spans(&text);
            lines.push(PreLine {
                no: None,
                text,
                spans,
                col: Some(c.clone()),
            });
        }
        for (ln, text) in &r.src {
            let spans = self.spans(text);
            lines.push(PreLine {
                no: Some(*ln),
                text: text.clone(),
                spans,
                col: None,
            });
        }
        self.pre_lines = lines;
        self.pre_sel = None;
        self.pre_hover.jump(None);
        self.preview_intent.clear();
        // 결과 집합이 비면(새 검색) 행 번호의 뜻이 달라진다 → 빠른 길 해제.
        if self.rows.is_empty() {
            self.last_opened = None;
        }
    }

    // ── 동작 ───────────────────────────────────────────────────────────────────────────────────────

    /// 정식 열기(더블클릭 · [편집기에서 열기]).
    fn activate(&self, i: usize, line: u32) -> FoAction {
        self.open_at(i, line, false)
    }

    /// 소스 있는 객체 = 그 줄로 열기(미리보기/정식) · 없는 객체 = 탐색기에서 보기.
    fn open_at(&self, i: usize, line: u32, preview: bool) -> FoAction {
        let r = &self.rows[i];
        if r.kind.has_source() {
            FoAction::OpenSource {
                server: r.server.clone(),
                obj: r.obj(),
                line,
                preview,
            }
        } else {
            FoAction::Reveal {
                server: r.server.clone(),
                obj: r.obj(),
                member: self.sel_member(),
            }
        }
    }

    /// 선택한 미리보기 줄의 컬럼 이름(컬럼 일치 줄일 때만).
    fn sel_member(&self) -> Option<String> {
        self.pre_sel
            .and_then(|k| self.pre_lines.get(k))
            .and_then(|l| l.col.clone())
    }

    fn first_line(&self, i: usize) -> u32 {
        self.rows[i].src.first().map_or(0, |(l, _)| *l)
    }

    fn open_menu(&mut self, i: usize) {
        let (x, y) = self.cursor;
        let r = &self.rows[i];
        let mut items = Vec::new();
        if r.kind.has_source() {
            items.push(CtxItem::item("open", t(Msg::ExpOpenSource)));
        }
        items.push(CtxItem::item("reveal", t(Msg::FoReveal)));
        if r.kind.is_relation() {
            items.push(CtxItem::item("select", t(Msg::ExpSelectRows)));
        }
        items.push(CtxItem::Separator);
        items.push(CtxItem::item("copy", t(Msg::ExpCopyName)));
        items.push(CtxItem::item("copyfull", t(Msg::ExpCopyFullName)));
        self.menu_row = Some(i);
        self.menu.set_scale(self.scale);
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let s = w.inner_size();
                Rect::new(0, 0, s.width as i32, s.height as i32)
            })
            .unwrap_or(self.list_rect);
        crate::menu_icons::open_at(
            &mut self.menu,
            x,
            y,
            items,
            host,
            (220.0 * self.scale) as i32,
            self.scale,
        );
        self.redraw();
    }

    /// ★ 닫기 요청(제목줄 X · [닫기] 버튼 · 자체 시험 `findobj.closereq`) — **검색 중이면 한 번 더 묻는다**(사용자 10-16 "양쪽 다 검색 중임을
    ///   확인"): 메뉴 2항목(검색을 중지하고 닫기 = 경고 강조 · 취소) · 검색이 아니면 바로 닫기. Esc는 종전대로(검색 중 = 중지만).
    pub(crate) fn close_requested(&mut self) -> FoAction {
        if !self.running {
            return FoAction::Close;
        }
        let items = vec![
            CtxItem::item("close.stop", t(Msg::FoCloseStop)).with_danger(true),
            CtxItem::Separator,
            // id가 `close`로 시작하면 × 아이콘이 붙는다(menu_icons) → 취소는 다른 접두(협업 20차 V1 관찰).
            CtxItem::item("fo.keep", t(Msg::MnCloseCancel)),
        ];
        self.menu_row = None;
        self.menu.set_scale(self.scale);
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let s = w.inner_size();
                Rect::new(0, 0, s.width as i32, s.height as i32)
            })
            .unwrap_or(self.list_rect);
        // 자리 = [닫기] 버튼 아래(X로 닫을 때도 같은 자리 — 두 길이 한 메뉴).
        let b = self.close_btn.bounds();
        crate::menu_icons::open_at(
            &mut self.menu,
            b.x,
            b.bottom(),
            items,
            host,
            (240.0 * self.scale) as i32,
            self.scale,
        );
        self.redraw();
        FoAction::None
    }

    /// 닫기 확인 메뉴가 떠 있나(자체 시험).
    pub(crate) fn close_confirm_open(&self) -> bool {
        self.menu.is_open() && self.menu_row.is_none()
    }

    /// 미리보기 줄 우클릭 메뉴(줄 복사).
    fn open_preview_menu(&mut self) {
        let (x, y) = self.cursor;
        let items = vec![CtxItem::item("copyline", t(Msg::FoCopyLine))];
        self.menu_row = None;
        self.menu.set_scale(self.scale);
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let s = w.inner_size();
                Rect::new(0, 0, s.width as i32, s.height as i32)
            })
            .unwrap_or(self.list_rect);
        crate::menu_icons::open_at(
            &mut self.menu,
            x,
            y,
            items,
            host,
            (220.0 * self.scale) as i32,
            self.scale,
        );
        self.redraw();
    }

    fn menu_pick(&mut self, id: &str) -> FoAction {
        if id == "copyline" {
            return self
                .pre_sel
                .and_then(|k| self.pre_lines.get(k))
                .map(|l| FoAction::Copy(l.text.clone()))
                .unwrap_or(FoAction::None);
        }
        // 닫기 확인 메뉴(행 없음) — 호스트의 Close가 검색을 취소하고 닫는다.
        match id {
            "close.stop" => return FoAction::Close,
            "fo.keep" => return FoAction::None,
            _ => {}
        }
        let Some(i) = self.menu_row.take() else {
            return FoAction::None;
        };
        if i >= self.rows.len() {
            return FoAction::None;
        }
        let r = &self.rows[i];
        match id {
            // 우클릭 ▸ 소스 열기 = 정식 탭(첫 일치 줄).
            "open" => FoAction::OpenSource {
                server: r.server.clone(),
                obj: r.obj(),
                line: self.first_line(i),
                preview: false,
            },
            "reveal" => FoAction::Reveal {
                server: r.server.clone(),
                obj: r.obj(),
                member: self.sel_member(),
            },
            "select" => FoAction::GenSelect {
                server: r.server.clone(),
                obj: r.obj(),
            },
            "copy" => FoAction::Copy(r.name.clone()),
            "copyfull" => FoAction::Copy(r.full_name()),
            _ => FoAction::None,
        }
    }

    fn view_at(&self, p: Point) -> Option<usize> {
        if !self.list_rect.contains(p) || self.row_h <= 0 {
            return None;
        }
        let i = ((p.y - self.list_rect.y + self.scroll_y) / self.row_h) as usize;
        (i < self.view.len()).then_some(i)
    }

    fn ensure_visible(&mut self, v: usize) {
        let top = v as i32 * self.row_h;
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if top + self.row_h > self.scroll_y + self.list_rect.h {
            self.scroll_y = top + self.row_h - self.list_rect.h;
        }
        self.scroll_y = self.scroll_y.max(0);
    }

    fn own_focus(&mut self, f: Focus) {
        self.focus = f;
        if !f.is_ctl() {
            self.last_box = f;
        }
        self.qbar.set_focused(f == Focus::Query);
        self.schema.set_focused(f == Focus::Schema);
        self.filter.set_focused(f == Focus::Filter);
        // 입력 칸 아닌 정지 — 포커스 링은 창에 하나(묶음은 커서 체크 하나에만).
        self.run_btn.set_focused(f == Focus::Run);
        self.open_btn.set_focused(f == Focus::Open);
        self.reveal_btn.set_focused(f == Focus::Reveal);
        self.close_btn.set_focused(f == Focus::Close);
        self.all_dbs.set_focused(f == Focus::AllDbs);
        self.preview_sw.set_focused(f == Focus::PreviewSw);
        let cur = self.grp_cur;
        for (g, (grp, which)) in [
            (&mut self.targets, Focus::Targets),
            (&mut self.kinds, Focus::Kinds),
            (&mut self.whats, Focus::Whats),
        ]
        .into_iter()
        .enumerate()
        {
            for (i, cb) in grp.iter_mut().enumerate() {
                cb.set_focused(f == which && i == cur[g]);
            }
        }
        if f != Focus::Server && self.server.is_open() {
            let mut inv = Invalidations::default();
            self.server.close(&mut inv);
            self.server.take_changed();
        }
        self.server.set_focused(f == Focus::Server);
        if f != Focus::Server {
            self.server_by_mouse = false;
        }
    }

    /// 지금 Tab 으로 갈 수 있는 정지인가 — 입력 칸 · 목록은 늘(종전 그대로) · 미리보기는 줄이 있을 때 · 그 밖은 보이고 활성일 때.
    fn stop_live(&self, f: Focus) -> bool {
        use crate::winhost::TabStop;
        let any = |g: &[Checkbox]| g.iter().any(|c| c.tab_live());
        match f {
            Focus::Query | Focus::Schema | Focus::Filter | Focus::List => true,
            Focus::Preview => !self.pre_lines.is_empty(),
            Focus::Run => self.run_btn.tab_live(),
            Focus::Server => self.server.tab_live(),
            Focus::AllDbs => self.all_dbs.tab_live(),
            Focus::Targets => any(&self.targets),
            Focus::Kinds => any(&self.kinds),
            Focus::Whats => any(&self.whats),
            Focus::PreviewSw => self.preview_sw.tab_live(),
            Focus::Open => self.open_btn.tab_live(),
            Focus::Reveal => self.reveal_btn.tab_live(),
            Focus::Close => self.close_btn.tab_live(),
        }
    }

    /// 마우스 뒤 정리(T-239 R7) — 입력 칸 아닌 정지에 있던 포커스는 마지막 입력 칸 · 목록으로(마우스로 연 서버 목록이 열려 있는 동안만 예외).
    fn mouse_sweep(&mut self) {
        let keep = self.focus == Focus::Server && self.server.is_open();
        let f = if self.focus.is_ctl() && !keep {
            self.last_box
        } else {
            self.focus
        };
        self.own_focus(f);
        if keep {
            self.server_by_mouse = true;
        }
    }

    /// 묶음 번호(대상 0 · 종류 1 · 일치 2).
    fn group_of(f: Focus) -> Option<usize> {
        match f {
            Focus::Targets => Some(0),
            Focus::Kinds => Some(1),
            Focus::Whats => Some(2),
            _ => None,
        }
    }

    /// 버튼이 눌린 뒤의 동작 — **마우스 · 키 공용**(T-239 R6). 번호 = `buttons()` 차례(검색/중지 · 편집기에서 열기 · 탐색기에서 보기 · 닫기).
    fn clicked_action(&mut self, clicked: Option<usize>) -> Option<FoAction> {
        match clicked {
            Some(0) => Some(if self.running {
                self.stop()
            } else {
                self.start()
            }),
            Some(1) => {
                // [편집기에서 열기] = 정식 탭 · 선택한 미리보기 줄로 · 없으면 1행(사용자 10-16).
                let i = self.sel_row()?;
                let line = self
                    .pre_sel
                    .and_then(|k| self.pre_lines.get(k))
                    .and_then(|l| l.no)
                    .unwrap_or(1);
                Some(self.activate(i, line))
            }
            Some(2) => {
                let i = self.sel_row()?;
                let member = self.sel_member();
                let r = &self.rows[i];
                Some(FoAction::Reveal {
                    server: r.server.clone(),
                    obj: r.obj(),
                    member,
                })
            }
            Some(3) => Some(self.close_requested()),
            _ => None,
        }
    }

    /// 입력 칸 아닌 정지(또는 열린 서버 목록)가 받는 키(T-239 R3 · R4 · R5) — 받았으면 `Some(동작)` · 아니면 `None`(종전 처리로).
    /// Esc = 열린 서버 목록만 닫는다(Esc 사슬의 맨 앞) · 버튼 · 체크 · 스위치 = Enter/Space · 묶음 = ←→(↑↓) 로 커서 · Enter/Space 로 토글 ·
    /// 서버 = Enter/Space/↓ 로 열고 열린 동안 ↑↓ · Enter/Space(토글).
    fn stop_key(&mut self, key: nexa_ctl::Key) -> Option<FoAction> {
        use nexa_ctl::Key as K;
        let mut inv = Invalidations::default();
        let ke = InputEvent::Key {
            key,
            shift: false,
            primary: false,
        };
        if self.server.is_open() {
            if !matches!(key, K::Escape | K::Enter | K::Space | K::Up | K::Down) {
                return None;
            }
            self.server.set_focused(true);
            self.server.on_event(&ke, &mut inv);
            self.server.take_changed();
            if !self.server.is_open() && self.server_by_mouse {
                self.own_focus(self.last_box);
            } else if self.focus != Focus::Server {
                self.server.set_focused(false);
            }
            self.redraw();
            return Some(FoAction::None);
        }
        if !self.focus.is_ctl() {
            return None;
        }
        let act = matches!(key, K::Enter | K::Space);
        let out = match self.focus {
            Focus::Run | Focus::Open | Focus::Reveal | Focus::Close if act => {
                let mut clicked = None;
                for (k, b) in self.buttons().into_iter().enumerate() {
                    if b.is_focused() {
                        b.on_event(&ke, &mut inv);
                    }
                    if b.take_clicked() {
                        clicked = Some(k);
                    }
                }
                self.clicked_action(clicked).unwrap_or(FoAction::None)
            }
            Focus::Server if matches!(key, K::Enter | K::Space | K::Down) => {
                self.server.on_event(&ke, &mut inv);
                self.server.take_changed();
                FoAction::None
            }
            Focus::AllDbs if act => {
                self.all_dbs.on_event(&ke, &mut inv);
                let _ = self.all_dbs.take_toggled();
                FoAction::None
            }
            Focus::PreviewSw if act => {
                self.preview_sw.on_event(&ke, &mut inv);
                match self.preview_sw.take_toggled() {
                    Some(on) => FoAction::PreviewClick(on),
                    None => FoAction::None,
                }
            }
            f @ (Focus::Targets | Focus::Kinds | Focus::Whats) => {
                let g = Self::group_of(f).unwrap_or(0);
                let n = match g {
                    0 => self.targets.len(),
                    1 => self.kinds.len(),
                    _ => self.whats.len(),
                };
                if n == 0 {
                    return None;
                }
                match key {
                    K::Left | K::Up => {
                        self.grp_cur[g] = self.grp_cur[g].min(n - 1).saturating_sub(1)
                    }
                    K::Right | K::Down => self.grp_cur[g] = (self.grp_cur[g] + 1).min(n - 1),
                    K::Enter | K::Space => {
                        let i = self.grp_cur[g].min(n - 1);
                        let cb = match g {
                            0 => &mut self.targets[i],
                            1 => &mut self.kinds[i],
                            _ => &mut self.whats[i],
                        };
                        cb.set_focused(true);
                        cb.on_event(&ke, &mut inv);
                        let toggled = cb.take_toggled().is_some();
                        if toggled && g == 2 {
                            self.apply_view();
                        }
                    }
                    _ => return None,
                }
                self.own_focus(f);
                FoAction::None
            }
            _ => return None,
        };
        self.redraw();
        Some(out)
    }

    fn focused_box(&mut self) -> Option<&mut TextBox> {
        match self.focus {
            Focus::Query => Some(self.qbar.tb_mut()),
            Focus::Schema => Some(&mut self.schema),
            Focus::Filter => Some(&mut self.filter),
            _ => None,
        }
    }

    /// ★ 클립보드 동작(Ctrl/⌘+C·X·V · 입력란 우클릭 메뉴 · 사용자 10-16 "검색어·스키마·거르기 단축키·우클릭 메뉴 미동작"):
    ///   TextBox는 클립보드를 직접 만지지 않고 호스트에 맡긴다(`take_edit_ctx`) — 종전 이 창은 그 요청을 아무도 읽지 않았다.
    ///   접속 창 `clip`과 같은 규칙 · 거르기 상자가 바뀌면 보기를 즉시 다시.
    fn clip(&mut self, act: EditCtxAction) {
        let mut inv = Invalidations::default();
        let was_filter = self.focus == Focus::Filter;
        match act {
            EditCtxAction::Copy => {
                if let Some(text) = self.focused_box().and_then(|tb| tb.copy_selection()) {
                    let _ = crate::clipboard::write_text(&text);
                }
            }
            EditCtxAction::Cut => {
                if let Some(text) = self.focused_box().and_then(|tb| tb.cut_selection(&mut inv)) {
                    let _ = crate::clipboard::write_text(&text);
                }
            }
            EditCtxAction::Paste => {
                if let Some(text) = crate::clipboard::read_text() {
                    if let Some(tb) = self.focused_box() {
                        tb.paste(&text, &mut inv);
                    }
                }
            }
            EditCtxAction::Custom(_) => {}
        }
        if was_filter {
            self.apply_view();
        }
        self.redraw();
    }

    /// 입력란 편집 메뉴에서 고른 동작(있으면 1개) — 메뉴는 그 상자가 포커스일 때 열리므로 포커스 상자 기준으로 실행한다.
    fn take_box_edit_ctx(&mut self) -> Option<EditCtxAction> {
        if let Some(a) = self.qbar.tb_mut().take_edit_ctx() {
            self.own_focus(Focus::Query);
            return Some(a);
        }
        if let Some(a) = self.schema.take_edit_ctx() {
            self.own_focus(Focus::Schema);
            return Some(a);
        }
        if let Some(a) = self.filter.take_edit_ctx() {
            self.own_focus(Focus::Filter);
            return Some(a);
        }
        None
    }

    /// 체크박스 전부(전 DB 1 + 대상 4 + 종류 4 + 일치 종류 4 — 마지막 넷은 보기 갱신).
    fn all_checks(&mut self) -> Vec<&mut Checkbox> {
        let mut v: Vec<&mut Checkbox> = vec![&mut self.all_dbs];
        v.extend(self.targets.iter_mut());
        v.extend(self.kinds.iter_mut());
        v.extend(self.whats.iter_mut());
        v
    }

    fn buttons(&mut self) -> [&mut Button; 4] {
        [
            &mut self.run_btn,
            &mut self.open_btn,
            &mut self.reveal_btn,
            &mut self.close_btn,
        ]
    }

    /// 미리보기 머리글 높이(줄 높이 + 6px).
    fn pre_head_h(&self) -> i32 {
        self.row_h.max(1) + (6.0 * self.scale) as i32
    }

    /// 미리보기 스크롤 상한 = 머리글 + 줄 전부 − 영역 높이(마지막 줄까지 보이게 · 사용자 10-16 "끝 부분이 잘림").
    fn pre_scroll_max(&self) -> i32 {
        (self.pre_head_h() + self.pre_lines.len() as i32 * self.row_h.max(1) - self.pre_rect.h)
            .max(0)
    }

    /// 미리보기 선택 줄이 보이게 스크롤(키보드 이동).
    fn ensure_pre_visible(&mut self, k: usize) {
        let lh = self.row_h.max(1);
        let view_h = (self.pre_rect.h - self.pre_head_h()).max(lh);
        let top = k as i32 * lh;
        if top < self.pre_scroll {
            self.pre_scroll = top;
        } else if top + lh > self.pre_scroll + view_h {
            self.pre_scroll = top + lh - view_h;
        }
        self.pre_scroll = self.pre_scroll.clamp(0, self.pre_scroll_max());
    }

    /// 미리보기 줄 인덱스(머리글 아래 · 스크롤 반영).
    fn preview_index_at(&self, p: Point) -> Option<usize> {
        if !self.pre_rect.contains(p) {
            return None;
        }
        let lh = self.row_h.max(1);
        let head_h = lh + (6.0 * self.scale) as i32;
        let y = p.y - self.pre_rect.y - head_h + self.pre_scroll;
        if y < 0 {
            return None;
        }
        let k = (y / lh) as usize;
        (k < self.pre_lines.len()).then_some(k)
    }

    /// ★ 언어 전환 재라벨(사용자 10-16 "영어로 바꿨는데 다국어 처리가 안 된 대상이 많음"): 만들 때 글을 박은 컨트롤 전부 —
    ///   체크박스(라벨 setter가 없어 **체크 상태를 지키며 다시 만든다**) · 버튼 · 자리 표시 글 · 스위치 · 서버 콤보 라벨 셋(체크 집합 유지).
    ///   머리글·열 이름·진행 줄처럼 그릴 때 `t()`를 부르는 글은 저절로 바뀐다.
    pub(crate) fn relabel(&mut self) {
        let tmsgs = [
            Msg::FoTargetName,
            Msg::FoTargetComment,
            Msg::FoTargetColumn,
            Msg::FoTargetSource,
        ];
        let kmsgs = [
            Msg::FoKindRelations,
            Msg::FoKindRoutines,
            Msg::FoKindTriggers,
            Msg::FoKindOthers,
        ];
        fn remake(cbs: &mut [Checkbox], msgs: &[Msg]) {
            for (cb, m) in cbs.iter_mut().zip(msgs) {
                let on = cb.is_checked();
                *cb = Checkbox::new(t(*m), on);
            }
        }
        remake(&mut self.targets, &tmsgs);
        remake(&mut self.kinds, &kmsgs);
        remake(&mut self.whats, &tmsgs);
        self.target_labels = tmsgs.iter().map(|m| t(*m).to_string()).collect();
        self.kind_labels = kmsgs.iter().map(|m| t(*m).to_string()).collect();
        self.what_labels = self.target_labels.clone();
        let adb = self.all_dbs.is_checked();
        self.all_dbs = Checkbox::new(t(Msg::FoAllDbs), adb);
        self.run_btn.set_label(t(if self.running {
            Msg::FoStop
        } else {
            Msg::FoSearch
        }));
        self.open_btn.set_label(t(Msg::FoOpenEditor));
        self.reveal_btn.set_label(t(Msg::FoReveal));
        self.close_btn.set_label(t(Msg::SpBtnClose));
        self.qbar.set_placeholder(t(Msg::FoQueryHint));
        self.schema.set_placeholder(t(Msg::FoSchemaHint));
        self.filter.set_placeholder(t(Msg::FoFilterHint));
        self.preview_sw.set_label(t(Msg::FoPreviewSwitch));
        // 서버 콤보 = 라벨 셋만 바꾸고 체크 집합은 그대로.
        let on = self.server.checked_values();
        let checked: Vec<bool> = self.servers.iter().map(|(_, l)| on.contains(l)).collect();
        let items: Vec<ComboItem> = self
            .servers
            .iter()
            .map(|(_, l)| ComboItem::new(l.clone(), l.clone()))
            .collect();
        self.server = CheckCombo::new(
            items,
            Some(checked),
            t(Msg::FoServerAll),
            t(Msg::FoServerNone),
            t(Msg::FoServerMany),
        );
        // 이미 열린 창의 제목도 즉시(다른 모달리스 창과 같은 길 · 사용자 10-16 "열린 창 제목도 바뀌나").
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &format!("Nexa SQL - {}", t(Msg::WinFindObjects)));
        }
        self.redraw();
    }

    /// 선택된 미리보기 줄을 "열기 의도"로 등록(스위치 켬 · 줄 번호 있는 줄만) — 클릭과 ↑/↓가 같은 길(사용자 10-16 "선택 = 클릭과 같은 효과").
    fn preview_want(&mut self, src: &'static str) {
        self.intent_src = src;
        let want = if self.preview_sw.is_on() {
            match (
                self.sel_row(),
                self.pre_sel
                    .and_then(|k| self.pre_lines.get(k))
                    .and_then(|l| l.no),
            ) {
                (Some(i), Some(ln)) => Some((i, ln)),
                _ => None,
            }
        } else {
            None
        };
        if let Some((i, ln)) = want {
            match self.last_opened {
                // 같은 줄 = 이미 열려 있다 → 아무 요청도 안 낸다.
                Some((li, lln)) if li == i && lln == ln => {
                    self.preview_intent.clear();
                    return;
                }
                // 같은 행(이미 열린 객체)의 다른 줄 = 서버 왕복이 없으니 **즉시**(연타 걸러 낼 비용이 없다).
                Some((li, _)) if li == i => {
                    self.preview_intent.clear();
                    self.pending = Some((self.open_at(i, ln, true), Instant::now(), src));
                    self.last_opened = Some((i, ln));
                    return;
                }
                _ => {}
            }
        }
        // ★ 클릭 = **즉시**(사용자 10-16 "좌클릭은 지연·중복 방지 목적으로 제한할 이유가 없다"): 120 ms 머무름은 ↑/↓ **연타**를 거르는
        //   장치라 한 번의 클릭엔 뜻이 없다 → 의도 단계 없이 바로 pending(같은 틱에 호스트가 수거). 키보드는 종전대로 마지막 목표만.
        if src == "click" {
            self.preview_intent.clear();
            if let Some((i, ln)) = want {
                self.pending = Some((self.open_at(i, ln, true), Instant::now(), src));
                self.last_opened = Some((i, ln));
            }
            return;
        }
        self.preview_intent.set(want);
    }

    /// 미리보기 포커스의 ↑/↓ 한 번 = 줄 이동 + 클릭과 같은 효과(스위치 켬 = 미리보기 · 연타는 마지막 줄만 · 사용자 10-16).
    fn preview_arrow(&mut self, down: bool) {
        let n = self.pre_lines.len();
        if n == 0 {
            return;
        }
        let k = match self.pre_sel {
            None => 0,
            Some(k) if down => (k + 1).min(n - 1),
            Some(k) => k.saturating_sub(1),
        };
        self.pre_sel = Some(k);
        self.ensure_pre_visible(k);
        self.preview_want("key");
        self.redraw();
    }

    /// 호스트가 틱마다 수거하는 확정 동작(미리보기 열기).
    pub(crate) fn take_pending(&mut self) -> Option<(FoAction, Instant, &'static str)> {
        self.pending.take()
    }

    /// 설정 `findobj.preview_click` → 스위치(호스트가 설정 변화 때 부른다).
    pub(crate) fn set_preview_click(&mut self, on: bool) {
        self.preview_sw.set_on(on);
        self.redraw();
    }

    fn icon(&mut self, kind: ObjectKind, size: i32) -> Rc<IconImage> {
        let k = exp_icons::object_icon(kind);
        self.icons
            .entry((k, size))
            .or_insert_with(|| {
                let base = exp_icons::image(k, k.color());
                Rc::new(base.resized(size.max(1) as u32, size.max(1) as u32))
            })
            .clone()
    }

    /// 호스트 틱 — 진행 중이면 경과·혜성이 움직인다(돌려주는 값 = 다시 그릴 것).
    pub(crate) fn tick(&mut self) -> bool {
        if self.window.is_none() {
            return false;
        }
        let now = self.now_ms();
        let mut anim = self.qbar.tick(now) || self.qbar.is_animating();
        anim |= self.splitter.tick(now);
        anim |= self.pre_hover.tick(now);
        anim |= self.list_hover.tick(now);
        // 미리보기 의도: 120 ms 머문 마지막 목표만 확정 → pending(그 사이 바뀐 목표는 버려진다).
        if self.preview_intent.tick(now) {
            if let Some(&(i, ln)) = self.preview_intent.settled() {
                self.pending = Some((self.open_at(i, ln, true), Instant::now(), self.intent_src));
                self.last_opened = Some((i, ln));
            }
            self.preview_intent.clear();
        }
        anim |= self.preview_intent.target().is_some();
        // 버튼 hover 페이드(nexa-ctl `Button::tick` · 종전엔 안 돌려 hover 하이라이트가 멈춰 있었다 · 사용자 10-16).
        for b in self.buttons() {
            anim |= b.tick(now) || b.is_animating();
        }
        self.running || anim
    }

    // ── 사건 ───────────────────────────────────────────────────────────────────────────────────────

    pub(crate) fn handle(&mut self, ev: &WindowEvent) -> FoAction {
        let mut inv = Invalidations::default();
        if self.menu.is_open() {
            let me = match ev {
                WindowEvent::CursorMoved { position, .. } => {
                    self.cursor = (position.x as i32, position.y as i32);
                    Some(InputEvent::MouseMove {
                        x: self.cursor.0,
                        y: self.cursor.1,
                    })
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    let (x, y) = self.cursor;
                    Some(match (state, button) {
                        (ElementState::Pressed, MouseButton::Left) => InputEvent::MouseDown {
                            x,
                            y,
                            shift: self.shift,
                            primary: self.primary,
                        },
                        (ElementState::Released, MouseButton::Left) => InputEvent::MouseUp { x, y },
                        (ElementState::Pressed, MouseButton::Right) => {
                            InputEvent::RightDown { x, y }
                        }
                        _ => InputEvent::MouseMove { x, y },
                    })
                }
                WindowEvent::KeyboardInput { event: kev, .. }
                    if kev.state == ElementState::Pressed
                        && kev.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    self.menu.close();
                    self.redraw();
                    return FoAction::None;
                }
                WindowEvent::RedrawRequested => return FoAction::Paint,
                WindowEvent::CloseRequested => return self.close_requested(),
                _ => None,
            };
            if let Some(me) = me {
                let outside = self.menu.is_outside_click(&me);
                let consumed = self.menu.on_event(&me) && !outside;
                if let Some(id) = self.menu.take_picked() {
                    self.redraw();
                    return self.menu_pick(&id);
                }
                if consumed || !outside {
                    self.redraw();
                    return FoAction::None;
                }
            }
        }
        match ev {
            WindowEvent::CloseRequested => return self.close_requested(),
            WindowEvent::RedrawRequested => return FoAction::Paint,
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
                self.redraw();
            }
            WindowEvent::Focused(false) => {
                for b in self.buttons() {
                    b.clear_transient();
                }
                self.pre_hover.jump(None);
                self.list_hover.jump(None);
                // 다른 창으로 가면 서버 드롭다운도 닫는다(메인 창 `ui.menus_close_on_blur`와 같은 규칙 · 10-16).
                self.server.close(&mut inv);
                self.hover = None;
                self.redraw();
            }
            WindowEvent::ModifiersChanged(m) => {
                self.shift = m.state().shift_key();
                self.primary = if cfg!(target_os = "macos") {
                    m.state().super_key()
                } else {
                    m.state().control_key()
                };
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as i32, position.y as i32);
                let (x, y) = self.cursor;
                let mv = InputEvent::MouseMove { x, y };
                match self.splitter.on_event(&mv) {
                    SplitEvent::Drag(top) => {
                        let total = (self.pre_rect.bottom() - self.list_rect.y).max(1) as f32;
                        self.split = ((top - self.list_rect.y) as f32 / total).clamp(0.2, 0.9);
                        self.redraw();
                        return FoAction::None;
                    }
                    SplitEvent::Hover => self.redraw(),
                    _ => {}
                }
                if let Some(w) = &self.window {
                    w.set_cursor(if self.splitter.is_dragging() || self.splitter.is_hover() {
                        winit::window::CursorIcon::RowResize
                    } else {
                        winit::window::CursorIcon::Default
                    });
                }
                let p = Point { x, y };
                let _ = self.qbar.on_event(&mv, &mut inv);
                self.schema.on_event(&mv, &mut inv);
                self.filter.on_event(&mv, &mut inv);
                if self.qbar.popup_open() || self.schema.popup_open() || self.filter.popup_open() {
                    self.redraw();
                    return FoAction::None;
                }
                self.server.on_event(&mv, &mut inv);
                for cb in self.all_checks() {
                    cb.on_event(&mv, &mut inv);
                }
                for b in self.buttons() {
                    b.on_event(&mv, &mut inv);
                }
                self.preview_sw.on_event(&mv, &mut inv);
                // 미리보기 줄 hover = 목표만 덮어쓰기(의도 코얼레싱 · 70 ms 머문 마지막 줄만 페이드 · 09-14 규칙).
                self.pre_hover.set(self.preview_index_at(p));
                let h = self.view_at(p);
                let hover_changed = h != self.hover;
                self.list_hover.set(h);
                self.hover = h;
                if hover_changed || !inv.is_empty() {
                    self.redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = self.cursor;
                let p = Point { x, y };
                let e = crate::input::wheel_event(delta, self.shift);
                if self.server.is_open() {
                    self.server.on_event(&e, &mut inv);
                } else if self.list_rect.contains(p) {
                    let content_h = (self.view.len() as i32 * self.row_h).max(self.list_rect.h);
                    let (_, ny, _) = self.bars.on_event(
                        &e,
                        self.list_rect,
                        self.list_rect.w,
                        content_h,
                        0,
                        self.scroll_y,
                        self.scale,
                    );
                    self.scroll_y = ny.clamp(0, (content_h - self.list_rect.h).max(0));
                } else if self.pre_rect.contains(p) {
                    if let InputEvent::Wheel { delta } = e {
                        let lh = self.row_h.max(1);
                        let max = self.pre_scroll_max();
                        self.pre_scroll = (self.pre_scroll - delta.signum() * lh * 3).clamp(0, max);
                    }
                }
                self.redraw();
            }
            WindowEvent::MouseInput { state, button, .. } if *button == MouseButton::Left => {
                let (x, y) = self.cursor;
                let p = Point { x, y };
                let e = match state {
                    ElementState::Pressed => InputEvent::MouseDown {
                        x,
                        y,
                        shift: self.shift,
                        primary: self.primary,
                    },
                    ElementState::Released => InputEvent::MouseUp { x, y },
                };
                let up = matches!(e, InputEvent::MouseUp { .. });
                if !up {
                    self.consumed = "none";
                    // 마우스를 쓰면 입력 칸 아닌 정지의 포커스(키보드로 준 것)는 걷는다(T-239 R7).
                    self.mouse_sweep();
                }
                // "미리보기" 스위치(머리글 왼쪽) — 토글되면 호스트에 알려 설정에 즉시 저장.
                if up || self.preview_sw.bounds().contains(p) {
                    self.preview_sw.on_event(&e, &mut inv);
                    if let Some(on) = self.preview_sw.take_toggled() {
                        self.consumed = "switch";
                        self.redraw();
                        return FoAction::PreviewClick(on);
                    }
                    if !up && self.preview_sw.bounds().contains(p) {
                        self.consumed = "switch";
                        self.redraw();
                        return FoAction::None;
                    }
                }
                let mut popup_took = false;
                if self.qbar.popup_open() {
                    let _ = self.qbar.on_event(&e, &mut inv);
                    popup_took = true;
                }
                for tb in [&mut self.schema, &mut self.filter] {
                    if tb.popup_open() {
                        tb.on_event(&e, &mut inv);
                        popup_took = true;
                    }
                }
                if popup_took {
                    if !up {
                        self.consumed = "popup";
                    }
                    // 편집 메뉴에서 고른 복사·잘라내기·붙여넣기(메뉴 확정 = MouseUp) — 종전엔 여기서 버려져 "우클릭 메뉴 미동작".
                    if let Some(act) = self.take_box_edit_ctx() {
                        self.clip(act);
                    }
                    self.redraw();
                    return FoAction::None;
                }
                if self.server.is_open() {
                    // 목록/박스 안 = 목록 몫 · 바깥 누름 = 닫기 → `ui.ctxmenu_passthrough` 켬이면 같은 클릭을 아래 컨트롤로 **통과**
                    //   (검색 버튼이 바로 반응 · 사용자 10-16) · 끔이면 닫기만.
                    let inside =
                        self.server.popup_rect().contains(p) || self.server.bounds().contains(p);
                    self.server.on_event(&e, &mut inv);
                    self.server.take_changed();
                    self.mouse_sweep();
                    if inside || up || !self.passthrough {
                        if !up {
                            self.consumed = "server";
                        }
                        self.redraw();
                        return FoAction::None;
                    }
                }
                match self.splitter.on_event(&e) {
                    SplitEvent::Start => {
                        self.consumed = "splitter";
                        return FoAction::None;
                    }
                    SplitEvent::End => self.redraw(),
                    _ => {}
                }
                // 머리 클릭 = 정렬.
                if !up {
                    if let Some((k, _)) = self.hdr_rects.iter().find(|(_, r)| r.contains(p)) {
                        let k = *k;
                        self.consumed = "header";
                        self.set_sort(k);
                        self.redraw();
                        return FoAction::None;
                    }
                }
                if up || self.qbar.bounds().contains(p) {
                    let _ = self.qbar.on_event(&e, &mut inv);
                    if !up {
                        self.consumed = "query";
                        self.own_focus(Focus::Query);
                    }
                }
                if up || self.schema.bounds().contains(p) {
                    self.schema.on_event(&e, &mut inv);
                    if !up {
                        self.consumed = "schema";
                        self.own_focus(Focus::Schema);
                    }
                }
                if up || self.filter.bounds().contains(p) {
                    // × 클릭 = 상자가 글을 비우고 `changed`를 세운다(MouseDown) → 글이 달라졌으면 보기를 바로 다시(키 입력과 같은 길).
                    let before = self.filter.text();
                    self.filter.on_event(&e, &mut inv);
                    if !up {
                        self.consumed = "filter";
                        self.own_focus(Focus::Filter);
                        if self.filter.text() != before {
                            self.apply_view();
                        }
                    }
                }
                if up || self.server.bounds().contains(p) {
                    self.server.on_event(&e, &mut inv);
                    self.server.take_changed();
                    // 마우스로 연 서버 목록 = 열린 동안만 그쪽이 포커스(링 하나) · 닫히면 마지막 입력 칸으로.
                    if self.server.is_open() && self.focus != Focus::Server {
                        self.own_focus(Focus::Server);
                        self.server_by_mouse = true;
                    }
                }
                let mut what_toggled = false;
                let n_front = 1 + self.targets.len() + self.kinds.len();
                for (k, cb) in self.all_checks().into_iter().enumerate() {
                    if up || cb.bounds().contains(p) {
                        cb.on_event(&e, &mut inv);
                    }
                    cb.set_focused(false);
                    if cb.take_toggled().is_some() && k >= n_front {
                        what_toggled = true;
                    }
                }
                if what_toggled {
                    self.apply_view();
                }
                let mut clicked: Option<usize> = None;
                for (k, b) in self.buttons().into_iter().enumerate() {
                    if up || b.bounds().contains(p) {
                        b.on_event(&e, &mut inv);
                    }
                    b.set_focused(false);
                    if b.take_clicked() {
                        clicked = Some(k);
                    }
                }
                if !up {
                    if let Some(v) = self.view_at(p) {
                        self.consumed = "list";
                        self.own_focus(Focus::List);
                        let now = Instant::now();
                        let dbl = matches!(self.last_click, Some((j, t)) if j == v && now.duration_since(t).as_millis() < 450);
                        self.last_click = Some((v, now));
                        self.select(Some(v));
                        if dbl {
                            self.last_click = None;
                            self.redraw();
                            if let Some(i) = self.sel_row() {
                                return self.activate(i, self.first_line(i));
                            }
                        }
                    } else if self.list_rect.contains(p) {
                        // 행이 없는 빈 자리 클릭 = **선택 취소**(사용자 10-16 61: 대상 객체가 없어지면 버튼 둘 다 비활성).
                        self.consumed = "list-empty";
                        self.own_focus(Focus::List);
                        self.select(None);
                    }
                    // ★ 미리보기 줄 = **한 번 클릭**으로 편집기 그 줄(사용자 10-16 · 종전 더블클릭 450 ms는 "열리지 않는다"로 보임).
                    // ★ 미리보기 줄 = 줄 단위 선택·강조(사용자 10-16) · "미리보기" 스위치 켬 = 그 줄로 **미리보기 탭** ·
                    //   정식 열기는 [편집기에서 열기](선택 줄 · 없으면 1행) 또는 결과 행 더블클릭.
                    if self.pre_rect.contains(p) {
                        if let Some(k) = self.preview_index_at(p) {
                            self.consumed = "preview";
                            self.pre_sel = Some(k);
                            self.own_focus(Focus::Preview);
                            self.last_click = None;
                            // 열기는 즉시가 아니라 **의도**로(클릭·키보드 한 길 · 최신만).
                            self.preview_want("click");
                            self.redraw();
                            return FoAction::None;
                        }
                    }
                }
                self.mouse_sweep();
                self.redraw();
                if let Some(a) = self.clicked_action(clicked) {
                    return a;
                }
            }
            WindowEvent::MouseInput { state, button, .. }
                if *button == MouseButton::Right && *state == ElementState::Pressed =>
            {
                let (x, y) = self.cursor;
                let p = Point { x, y };
                let rd = InputEvent::RightDown { x, y };
                // 우클릭 직전 = "붙여넣기" 활성 근거(클립보드 글 유무 · 접속 창과 같은 규칙) · 메뉴는 포커스 상자 기준이라 포커스도 옮긴다.
                let in_box = self.qbar.bounds().contains(p)
                    || self.schema.bounds().contains(p)
                    || self.filter.bounds().contains(p);
                if in_box {
                    let has = crate::clipboard::read_text().is_some_and(|t| !t.is_empty());
                    self.qbar.tb_mut().set_clipboard_has_text(has);
                    self.schema.set_clipboard_has_text(has);
                    self.filter.set_clipboard_has_text(has);
                }
                if self.qbar.bounds().contains(p) {
                    self.own_focus(Focus::Query);
                    let _ = self.qbar.on_event(&rd, &mut inv);
                } else if self.schema.bounds().contains(p) {
                    self.own_focus(Focus::Schema);
                    self.schema.on_event(&rd, &mut inv);
                } else if self.filter.bounds().contains(p) {
                    self.own_focus(Focus::Filter);
                    self.filter.on_event(&rd, &mut inv);
                } else if let Some(k) = self.preview_index_at(p) {
                    // ★ 미리보기 줄 우클릭 = [줄 복사] 메뉴(사용자 11-12).
                    self.pre_sel = Some(k);
                    self.own_focus(Focus::Preview);
                    self.open_preview_menu();
                } else if let Some(v) = self.view_at(p) {
                    self.select(Some(v));
                    self.own_focus(Focus::List);
                    if let Some(i) = self.sel_row() {
                        self.open_menu(i);
                    }
                }
                self.redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                let is_filter = self.focus == Focus::Filter;
                if let Some(tb) = self.focused_box() {
                    tb.set_preedit("", &mut inv);
                    for c in text.chars().filter(|c| !c.is_control()) {
                        tb.on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
                    }
                }
                if is_filter {
                    self.apply_view();
                }
                self.redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                if let Some(tb) = self.focused_box() {
                    tb.set_preedit(text, &mut inv);
                }
                self.redraw();
            }
            WindowEvent::KeyboardInput { event: kev, .. } if kev.state == ElementState::Pressed => {
                // ★ Ctrl/⌘+C·X·V = 입력란 클립보드(물리 키 · 한글 자판 ⌘C = "ㅊ" 결함 규칙 · 09-19) — 종전 = 상자가 무시해 미동작.
                if self.primary && self.focused_box().is_some() {
                    let act = match crate::input::shortcut_letter(kev) {
                        Some('c') => Some(EditCtxAction::Copy),
                        Some('x') => Some(EditCtxAction::Cut),
                        Some('v') => Some(EditCtxAction::Paste),
                        _ => None,
                    };
                    if let Some(act) = act {
                        self.clip(act);
                        return FoAction::None;
                    }
                }
                // 입력 칸 아닌 정지 · 열린 서버 목록이 먼저 받는다(T-239 · Esc 사슬의 맨 앞 = 열린 목록 닫기).
                let sk = match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => Some(nexa_ctl::Key::Escape),
                    Key::Named(NamedKey::Enter) => Some(nexa_ctl::Key::Enter),
                    Key::Named(NamedKey::Space) => Some(nexa_ctl::Key::Space),
                    Key::Character(" ") => Some(nexa_ctl::Key::Space),
                    Key::Named(NamedKey::ArrowLeft) => Some(nexa_ctl::Key::Left),
                    Key::Named(NamedKey::ArrowRight) => Some(nexa_ctl::Key::Right),
                    Key::Named(NamedKey::ArrowUp) => Some(nexa_ctl::Key::Up),
                    Key::Named(NamedKey::ArrowDown) => Some(nexa_ctl::Key::Down),
                    _ => None,
                };
                if let Some(a) = sk.and_then(|k| self.stop_key(k)) {
                    return a;
                }
                match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => {
                        return if self.running {
                            self.stop()
                        } else {
                            FoAction::Close
                        };
                    }
                    Key::Named(NamedKey::Enter) => {
                        if self.focus == Focus::List {
                            if let Some(i) = self.sel_row() {
                                return self.activate(i, self.first_line(i));
                            }
                        } else if self.focus == Focus::Preview {
                            // 미리보기 줄에서 Enter = 정식 열기(선택 줄 · [편집기에서 열기]와 같음).
                            if let Some(i) = self.sel_row() {
                                let line = self
                                    .pre_sel
                                    .and_then(|k| self.pre_lines.get(k))
                                    .and_then(|l| l.no)
                                    .unwrap_or(1);
                                return self.activate(i, line);
                            }
                        } else if self.focus == Focus::Filter {
                            self.apply_view();
                            self.redraw();
                            return FoAction::None;
                        } else {
                            return self.start();
                        }
                    }
                    Key::Named(NamedKey::Tab) => {
                        self.tab_focus(self.shift);
                        self.redraw();
                        return FoAction::None;
                    }
                    // ★ 미리보기 포커스의 ↑/↓ = 미리보기 줄 이동(사용자 10-16 "하단에서 키보드가 상단 목록을 움직임" → 상·하단 분리).
                    Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp)
                        if self.focus == Focus::Preview && !self.pre_lines.is_empty() =>
                    {
                        let down = kev.logical_key == Key::Named(NamedKey::ArrowDown);
                        self.preview_arrow(down);
                        return FoAction::None;
                    }
                    Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp)
                        if self.focus == Focus::List
                            || (!self.view.is_empty() && self.focus == Focus::Query) =>
                    {
                        if self.view.is_empty() {
                            return FoAction::None;
                        }
                        let down = kev.logical_key == Key::Named(NamedKey::ArrowDown);
                        let v = match self.sel {
                            None => 0,
                            Some(v) if down => (v + 1).min(self.view.len() - 1),
                            Some(v) => v.saturating_sub(1),
                        };
                        self.own_focus(Focus::List);
                        self.select(Some(v));
                        self.ensure_visible(v);
                        self.redraw();
                        return FoAction::None;
                    }
                    // ★ 미리보기 줄 Ctrl+C = 그 줄 복사(사용자 11-12 "하단 결과 1줄 복사").
                    Key::Character(c) if self.primary && self.focus == Focus::Preview => {
                        let lower = crate::input::shortcut_letter(kev)
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| c.to_lowercase());
                        if lower == "c" {
                            if let Some(l) = self.pre_sel.and_then(|k| self.pre_lines.get(k)) {
                                return FoAction::Copy(l.text.clone());
                            }
                        }
                    }
                    Key::Character(c) if self.primary && self.focus == Focus::List => {
                        let lower = crate::input::shortcut_letter(kev)
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| c.to_lowercase());
                        if lower == "c" {
                            if let Some(i) = self.sel_row() {
                                let r = &self.rows[i];
                                return FoAction::Copy(if self.shift {
                                    r.full_name()
                                } else {
                                    r.name.clone()
                                });
                            }
                        }
                    }
                    _ => {}
                }
                if let Some(e) = crate::input::text_key_event(
                    kev,
                    self.shift,
                    self.primary,
                    crate::input::TextKeys::Line,
                ) {
                    let is_filter = self.focus == Focus::Filter;
                    if let Some(tb) = self.focused_box() {
                        tb.on_event(&e, &mut inv);
                    }
                    if is_filter {
                        self.apply_view();
                    }
                    self.redraw();
                }
            }
            _ => {}
        }
        FoAction::None
    }

    // ── 그리기 ─────────────────────────────────────────────────────────────────────────────────────

    /// 진행 패널 두 줄(①: 상태 · 서버 d/T · 스키마 · 작업 d/T · 조사 행 · 객체 · 일치 / ②: 시작 · 종료 · 경과 · 보임 · 안내).
    fn progress_lines(&self) -> (String, String) {
        let p = &self.prog;
        let elapsed = if self.running {
            p.started.map_or(0, |s| s.elapsed().as_millis())
        } else {
            p.elapsed_ms
        } as f64
            / 1000.0;
        let head = if self.running {
            t(Msg::FoStatusRunningHead).to_string()
        } else if p.started.is_none() {
            t(Msg::FoStatusIdle).to_string()
        } else {
            t(Msg::FoStatusDoneHead).to_string()
        };
        let l1 = tf(
            Msg::FoProgressLine1,
            &[
                &head,
                &p.servers_done.to_string(),
                &p.servers_total.to_string(),
                &p.schemas.to_string(),
                &p.tasks_done.to_string(),
                &p.tasks_total.to_string(),
                &p.scanned.to_string(),
                &self.rows.len().to_string(),
                &p.hits.to_string(),
            ],
        );
        let mut l2 = tf(
            Msg::FoProgressLine2,
            &[
                &fmt_clock(p.started_at),
                &fmt_clock(p.ended_at),
                &format!("{elapsed:.1}"),
            ],
        );
        if self.view.len() != self.rows.len() {
            l2.push_str(" · ");
            l2.push_str(&tf(
                Msg::FoShownOf,
                &[&self.view.len().to_string(), &self.rows.len().to_string()],
            ));
        }
        if let Some(n) = p.errors.first().or(p.notes.first()) {
            l2.push_str(" · ");
            l2.push_str(n);
        } else if let Some(lt) = p.last_task.as_deref().filter(|_| self.running) {
            l2.push_str(" · ");
            l2.push_str(lt);
        }
        (l1, l2)
    }

    pub(crate) fn paint(&mut self, font: &Font, th: &Theme, ui_px: f32) {
        let Some(win) = self.window.clone() else {
            return;
        };
        let Some(mut surface) = self.surface.take() else {
            return;
        };
        let size = win.inner_size();
        let Some(mut buf) = surface.frame(size) else {
            self.surface = Some(surface);
            return;
        };
        let s = self.scale;
        let (wi, hi) = (size.width as i32, size.height as i32);
        let px = |v: f32| (v * s).round() as i32;
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let prefs = FontPrefs::with_base_status(ui_px);
            let mut dc = RasterCtx::new(&mut gfx, font, s).with_fonts(prefs);
            dc.fill_rect(Rect::new(0, 0, wi, hi), th.panel_bg);
            dc.select_font(FontSlot::Base, false);
            let th_txt = dc.text_height();
            let pad = px(12.0);
            let gap = px(8.0);
            let box_h = th_txt + px(10.0);
            let clip = Rect::new(0, 0, wi, hi);
            let inv = &mut Invalidations::default();
            // ── 1행: 검색어 · Aa ab (.*) · 검색/중지
            let btn_w = px(96.0);
            let x = wi - pad - btn_w;
            self.run_btn.set_scale(s);
            self.run_btn
                .set_bounds(Rect::new(x, pad, btn_w, box_h), inv);
            // 검색어 상자 + 안쪽 토글 Aa · ab · (.*)(필터 틀과 같은 20px · 간격 2 · 오른쪽 끝에서 거꾸로).
            // 검색어 = 필터 틀(× · 토글 틀 안 · 링 둘레) — 객체 탐색기와 같은 부품(사용자 10-16).
            self.qbar
                .set_bounds(Rect::new(pad, pad, x - gap - pad, box_h), s);
            self.qbar.set_clamp_width(wi);
            // ── 2행: 서버 · 스키마
            let y2 = pad + box_h + gap;
            let ly2 = dc.text_center_y(y2, box_h);
            // "서버" 라벨(사용자 10-16) — 스키마 라벨과 같은 모양.
            let slab = t(Msg::FoServerLabel);
            dc.text(pad, ly2, clip, slab, th.text_dim);
            let cx0 = pad + dc.text_width(slab) + gap;
            let combo_w = px(260.0);
            self.server.set_scale(s);
            self.server
                .set_bounds(Rect::new(cx0, y2, combo_w, box_h), inv);
            // 전 DB 토글(SQL Server) — 서버 콤보 오른쪽.
            let adb_w = px(24.0) + dc.text_width(t(Msg::FoAllDbs)) + px(10.0);
            self.all_dbs.set_scale(s);
            self.all_dbs
                .set_bounds(Rect::new(cx0 + combo_w + gap, y2, adb_w, box_h), inv);
            let lab = t(Msg::FoSchemaLabel);
            let lab_w = dc.text_width(lab);
            let lx = cx0 + combo_w + gap + adb_w + gap;
            dc.text(lx, ly2, clip, lab, th.text_dim);
            let sx = lx + lab_w + gap;
            self.schema.set_scale(s);
            self.schema
                .set_bounds(Rect::new(sx, y2, wi - pad - sx, box_h), inv);
            // ── 3행: 대상 · 종류
            let y3 = y2 + box_h + gap;
            let mut cx = pad;
            let tl = t(Msg::FoTargets);
            let ly3 = dc.text_center_y(y3, box_h);
            dc.text(cx, ly3, clip, tl, th.text_dim);
            cx += dc.text_width(tl) + gap;
            for (cb, label) in self.targets.iter_mut().zip(self.target_labels.iter()) {
                cb.set_scale(s);
                let w = px(24.0) + dc.text_width(label) + px(10.0);
                cb.set_bounds(Rect::new(cx, y3, w, box_h), inv);
                cx += w + px(6.0);
            }
            cx += px(14.0);
            let kl = t(Msg::FoKinds);
            dc.text(cx, ly3, clip, kl, th.text_dim);
            cx += dc.text_width(kl) + gap;
            for (cb, label) in self.kinds.iter_mut().zip(self.kind_labels.iter()) {
                cb.set_scale(s);
                let w = px(24.0) + dc.text_width(label) + px(10.0);
                cb.set_bounds(Rect::new(cx, y3, w, box_h), inv);
                cx += w + px(6.0);
            }
            // ── 4행: 진행 패널(두 줄 · 혜성 링은 검색어 상자 둘레)
            let y4 = y3 + box_h + gap;
            let prog_h = th_txt * 2 + px(10.0);
            let prog_rect = Rect::new(pad, y4, wi - pad * 2, prog_h);
            dc.fill_round_rect(prog_rect, px(4.0), th.chrome_bg);
            let (l1, l2) = self.progress_lines();
            let c1 = if self.running { th.text } else { th.text_dim };
            dc.text(
                prog_rect.x + px(8.0),
                prog_rect.y + px(4.0),
                prog_rect,
                &l1,
                c1,
            );
            dc.text(
                prog_rect.x + px(8.0),
                prog_rect.y + px(6.0) + th_txt,
                prog_rect,
                &l2,
                th.text_dim,
            );
            // ── 5행: 결과 거르기(글 + 일치 종류 4)
            let y5 = y4 + prog_h + gap;
            let fl = t(Msg::FoFilterLabel);
            let ly5 = dc.text_center_y(y5, box_h);
            dc.text(pad, ly5, clip, fl, th.text_dim);
            let fx = pad + dc.text_width(fl) + gap;
            let mut wx = wi - pad;
            let mut what_w = Vec::new();
            for label in self.what_labels.iter().rev() {
                let w = px(24.0) + dc.text_width(label) + px(10.0);
                wx -= w + px(6.0);
                what_w.push((wx, w));
            }
            what_w.reverse();
            for (cb, (bx, w)) in self.whats.iter_mut().zip(what_w) {
                cb.set_scale(s);
                cb.set_bounds(Rect::new(bx, y5, w, box_h), inv);
            }
            let fw = (wx - gap - fx).max(px(80.0));
            self.filter.set_scale(s);
            self.filter.set_bounds(Rect::new(fx, y5, fw, box_h), inv);
            // ── 바닥: 버튼
            let btn_h = th_txt + px(14.0);
            let by = hi - pad - btn_h;
            let mut bx = wi - pad;
            for b in [
                &mut self.close_btn,
                &mut self.reveal_btn,
                &mut self.open_btn,
            ] {
                b.set_scale(s);
                let w = dc.text_width(b.label()) + px(28.0);
                bx -= w;
                b.set_bounds(Rect::new(bx, by, w, btn_h), inv);
                bx -= gap;
            }
            // ── 결과 목록 + 미리보기(스플리터)
            let top = y5 + box_h + gap;
            let bottom = by - gap;
            let total_h = (bottom - top).max(px(80.0));
            let band_h = px(6.0);
            let list_h = ((total_h - band_h) as f32 * self.split) as i32;
            let hdr_h = th_txt + px(8.0);
            self.row_h = th_txt + px(8.0);
            let list_outer = Rect::new(pad, top, wi - pad * 2, list_h);
            self.list_rect = Rect::new(
                list_outer.x,
                list_outer.y + hdr_h,
                list_outer.w,
                (list_outer.h - hdr_h).max(0),
            );
            self.splitter
                .set_rect(Rect::new(pad, list_outer.bottom(), wi - pad * 2, band_h));
            // 띠 모양 = 메인 창 스플리터와 같은 값(hover/드래그 = accent 띠 4px · 사용자 10-16).
            self.splitter.set_band(Some(SplitBand {
                thickness: px(4.0),
                dim_rest: false,
                hover_alpha: 1.0,
            }));
            let band_bottom = list_outer.bottom() + band_h;
            self.pre_rect = Rect::new(
                pad,
                band_bottom,
                wi - pad * 2,
                (bottom - band_bottom).max(0),
            );
            dc.fill_rect(list_outer, th.field_bg);
            dc.fill_rect(
                Rect::new(list_outer.x, list_outer.y, list_outer.w, hdr_h),
                th.chrome_bg,
            );
            let col_icon = px(24.0);
            let w_kind = px(96.0);
            let w_name = (list_outer.w as f32 * 0.27) as i32;
            let w_schema = (list_outer.w as f32 * 0.14) as i32;
            let w_server = (list_outer.w as f32 * 0.18) as i32;
            let hy = dc.text_center_y(list_outer.y, hdr_h);
            let arrow = if self.sort.1 { " ▲" } else { " ▼" };
            let mut hx = list_outer.x + col_icon;
            let w_match = list_outer.right() - hx - w_kind - w_name - w_schema - w_server;
            self.hdr_rects.clear();
            for (key, msg, w) in [
                (SortKey::Kind, Msg::FoColKind, w_kind),
                (SortKey::Name, Msg::FoColName, w_name),
                (SortKey::Schema, Msg::FoColSchema, w_schema),
                (SortKey::Server, Msg::FoColServer, w_server),
                (SortKey::Hits, Msg::FoColMatch, w_match),
            ] {
                let mut label = t(msg).to_string();
                if self.sort.0 == key {
                    label.push_str(arrow);
                }
                let r = Rect::new(hx, list_outer.y, w.max(px(40.0)), hdr_h);
                dc.text(hx, hy, r, &label, th.text_dim);
                self.hdr_rects.push((key, r));
                hx += w;
            }
            // 행(보기 순서)
            let lr = self.list_rect;
            dc.push_clip(lr);
            let first = (self.scroll_y / self.row_h.max(1)).max(0) as usize;
            let icon_px = px(16.0);
            let mut y = lr.y - (self.scroll_y % self.row_h.max(1));
            let mut v = first;
            let n_view = self.view.len();
            while v < n_view && y < lr.bottom() {
                let i = self.view[v];
                let r = Rect::new(lr.x, y, lr.w, self.row_h);
                if self.sel == Some(v) {
                    let c = if self.focus == Focus::List {
                        th.sel_bg
                    } else {
                        th.sel_bg_inactive
                    };
                    dc.fill_rect(r, c);
                } else {
                    // hover = 객체 탐색기와 같은 회색 계열 · 서서히(행 페이드 · 10-16).
                    let ha = hover_alpha(false, self.list_hover.value(v));
                    if ha > 0.0 {
                        dc.fill_rect_alpha(r, th.text, ha);
                    }
                }
                let (name, schema, label, summary, kind) = {
                    let row = &self.rows[i];
                    // SQL Server 전 DB 검색 = 스키마 칸에 `DB.스키마`(어느 DB인지 보이게 · 협업 V1 10-15).
                    let schema = match row.db.as_deref().filter(|d| !d.is_empty()) {
                        Some(db) => format!("{db}.{}", row.schema),
                        None => row.schema.clone(),
                    };
                    (
                        row.name.clone(),
                        schema,
                        row.label.clone(),
                        row.summary(),
                        row.kind,
                    )
                };
                let img = self.icon(kind, icon_px);
                dc.image(lr.x + px(4.0), y + (self.row_h - icon_px) / 2, &img, lr);
                let ty = dc.text_center_y(y, self.row_h);
                let mut tx = lr.x + col_icon;
                dc.text(
                    tx,
                    ty,
                    Rect::new(tx, y, w_kind - px(6.0), self.row_h),
                    &kind.code().to_ascii_uppercase().replace('_', " "),
                    th.text_dim,
                );
                tx += w_kind;
                dc.text(
                    tx,
                    ty,
                    Rect::new(tx, y, w_name - px(6.0), self.row_h),
                    &name,
                    th.text,
                );
                tx += w_name;
                dc.text(
                    tx,
                    ty,
                    Rect::new(tx, y, w_schema - px(6.0), self.row_h),
                    &schema,
                    th.text_dim,
                );
                tx += w_schema;
                dc.text(
                    tx,
                    ty,
                    Rect::new(tx, y, w_server - px(6.0), self.row_h),
                    &label,
                    th.text_dim,
                );
                tx += w_server;
                dc.text(
                    tx,
                    ty,
                    Rect::new(tx, y, (lr.right() - tx).max(0), self.row_h),
                    &summary,
                    th.text,
                );
                y += self.row_h;
                v += 1;
            }
            dc.pop_clip();
            let content_h = (n_view as i32 * self.row_h).max(lr.h);
            self.bars
                .paint(&mut dc, th, lr, lr.w, content_h, 0, self.scroll_y, s);
            self.splitter.paint(&mut dc, th);
            // 미리보기
            let pr = self.pre_rect;
            dc.fill_rect(pr, th.field_bg);
            dc.push_clip(pr);
            let head_h = self.row_h + px(6.0);
            dc.fill_rect(Rect::new(pr.x, pr.y, pr.w, head_h), th.chrome_bg);
            let head = if self.pre_head.is_empty() {
                t(Msg::FoPreviewNone).to_string()
            } else {
                self.pre_head.clone()
            };
            let hy2 = dc.text_center_y(pr.y, head_h);
            // "미리보기" 스위치 = 머리글 왼쪽(사용자 10-16) · 머리글 글은 그 오른쪽.
            let sw_w = dc.text_width(t(Msg::FoPreviewSwitch)) + px(44.0);
            self.preview_sw.set_scale(s);
            self.preview_sw.set_bounds(
                Rect::new(pr.x + px(6.0), pr.y + px(3.0), sw_w, head_h - px(6.0)),
                inv,
            );
            dc.text(pr.x + px(6.0) + sw_w + px(8.0), hy2, pr, &head, th.text);
            // ★ 줄은 머리글 **아래 본문**에만 클립(사용자 10-16 "스크롤하면 줄이 머리글(스위치·객체 이름) 위에 그려짐" — 종전 클립 = 머리글 포함 영역).
            dc.pop_clip();
            let body = Rect::new(pr.x, pr.y + head_h, pr.w, (pr.h - head_h).max(0));
            dc.push_clip(body);
            let lh = self.row_h;
            let gutter = px(52.0);
            let mut ly = pr.y + head_h - self.pre_scroll;
            for (k, l) in self.pre_lines.iter().enumerate() {
                if ly + lh >= pr.y + head_h && ly < pr.bottom() {
                    let ty = dc.text_center_y(ly, lh);
                    // 선택 줄 = 결과 목록 선택 행과 **같은 색**(`sel_bg` 채움) · hover = 객체 탐색기와 같은 **회색 계열**
                    //   (글자색을 `hover_alpha`만큼 서서히 · 사용자 10-16).
                    let row = Rect::new(pr.x, ly, pr.w, lh);
                    if self.pre_sel == Some(k) {
                        dc.fill_rect(row, th.sel_bg);
                    }
                    let ha = hover_alpha(false, self.pre_hover.value(k));
                    if ha > 0.0 {
                        dc.fill_rect_alpha(row, th.text, ha);
                    }
                    if let Some(n) = l.no {
                        let ns = n.to_string();
                        let nw = dc.text_width(&ns);
                        dc.text(pr.x + gutter - nw - px(8.0), ty, pr, &ns, th.text_dim);
                        dc.fill_rect(Rect::new(pr.x + gutter - px(4.0), ly, 1, lh), th.border);
                    }
                    let tx = pr.x + gutter + px(4.0);
                    for (a, b) in &l.spans {
                        let before = dc.text_width(&l.text[..*a]);
                        let w = dc.text_width(&l.text[*a..*b]);
                        dc.fill_rect_alpha(
                            Rect::new(tx + before, ly + px(2.0), w, lh - px(4.0)),
                            th.warn,
                            0.45,
                        );
                    }
                    dc.text(
                        tx,
                        ty,
                        Rect::new(tx, ly, (pr.right() - tx).max(0), lh),
                        &l.text,
                        th.text,
                    );
                }
                ly += lh;
            }
            dc.pop_clip();
            // 컨트롤(팝업은 맨 뒤) · 혜성 링 = 검색어 상자 둘레(진행 중 계속 · 끝나면 완료 깜빡임)
            self.qbar.paint(&mut dc, th, true);
            self.schema.paint(&mut dc, th);
            self.filter.paint(&mut dc, th);
            for cb in self.all_checks() {
                cb.paint(&mut dc, th);
            }
            // ★ 버튼 활성 = 선택 상태의 함수(사용자 10-16 61): 대상 객체가 없으면 둘 다 비활성 · 선택되면 종류별(편집기 = 소스 있는
            //   객체만 · 탐색기 = 모든 객체) · 선택 취소(빈 자리 클릭 · 새 검색)면 다시 둘 다 비활성 — 그릴 때마다 한 자리에서 맞춘다.
            let sel = self.sel_row();
            let can_open = sel.is_some_and(|i| self.rows[i].kind.has_source());
            self.open_btn.set_enabled(can_open);
            self.reveal_btn.set_enabled(sel.is_some());
            for b in self.buttons() {
                b.paint(&mut dc, th);
            }
            self.server.paint(&mut dc, th);
            self.preview_sw.paint(&mut dc, th);
            self.qbar.paint_popup(&mut dc, th);
            self.schema.paint_popup(&mut dc, th);
            self.filter.paint_popup(&mut dc, th);
            if self.menu.is_open() {
                self.menu.paint(&mut dc, th);
            }
        }
        let _ = buf.present();
        self.surface = Some(surface);
    }

    // ── 자체 시험(키 주입 0 · 113 §7) ──────────────────────────────────────────────────────────────

    /// Tab 이동(T-239 · 12-10): 순서 = 검색어 → 스키마 → 결과 필터 → 목록 → (미리보기가 있으면) 미리보기 · `back` = Shift+Tab(거꾸로).
    fn tab_focus(&mut self, back: bool) {
        let order: Vec<Focus> = Focus::ORDER
            .into_iter()
            .filter(|f| self.stop_live(*f))
            .collect();
        let cur = order.iter().position(|f| *f == self.focus);
        let next =
            nexa_ctl::focus::tab_next(cur, order.len(), back).map_or(Focus::Query, |i| order[i]);
        self.own_focus(next);
    }

    /// 자체 시험(T-239): Tab 한 번(키 처리와 같은 함수) · 포커스 한 줄(`focus=<칸>` + 켜진 입력 칸 수).
    pub(crate) fn test_tab(&mut self, back: bool) {
        self.tab_focus(back);
    }

    pub(crate) fn focus_dump(&self) -> String {
        let bits = |g: &[Checkbox]| -> String {
            g.iter()
                .map(|c| if c.is_checked() { '1' } else { '0' })
                .collect()
        };
        // 켜진 링 수 = 입력 칸 셋 + 버튼 넷 + 서버 + 체크 전부 + 스위치(창에 하나 이하여야 한다).
        let mut n = [
            self.qbar.is_focused(),
            self.schema.is_focused(),
            self.filter.is_focused(),
            self.run_btn.is_focused(),
            self.open_btn.is_focused(),
            self.reveal_btn.is_focused(),
            self.close_btn.is_focused(),
            self.server.is_focused(),
            self.all_dbs.is_focused(),
            self.preview_sw.is_focused(),
        ]
        .iter()
        .filter(|f| **f)
        .count();
        n += self
            .targets
            .iter()
            .chain(&self.kinds)
            .chain(&self.whats)
            .filter(|c| c.is_focused())
            .count();
        format!(
            "{}state grp={},{},{} targets={} kinds={} whats={} alldbs={} server_open={} sw={} running={} note={}\n",
            format!("focus={:?} focused={n}\n", self.focus).to_lowercase(),
            self.grp_cur[0],
            self.grp_cur[1],
            self.grp_cur[2],
            bits(&self.targets),
            bits(&self.kinds),
            bits(&self.whats),
            self.all_dbs.is_checked(),
            self.server.is_open(),
            self.preview_sw.is_on(),
            self.running,
            self.test_note,
        )
    }

    /// 자체 시험(T-239 3단계): 키 한 번 `left|right|up|down|enter|space|esc`(입력 칸 아닌 정지의 키 처리와 같은 함수 · OS 입력 아님).
    /// 그 함수가 받지 않은 키는 `None`(종전 처리 몫 — 여기서는 흉내 내지 않는다).
    pub(crate) fn test_key(&mut self, key: &str) -> Option<FoAction> {
        let k = match key {
            "left" => nexa_ctl::Key::Left,
            "right" => nexa_ctl::Key::Right,
            "up" => nexa_ctl::Key::Up,
            "down" => nexa_ctl::Key::Down,
            "enter" => nexa_ctl::Key::Enter,
            "space" => nexa_ctl::Key::Space,
            "esc" => nexa_ctl::Key::Escape,
            _ => return None,
        };
        self.stop_key(k)
    }

    /// 자체 시험: 정지 이름(`focus=` 에 나오는 이름)의 클릭 자리(가운데 · 묶음 = 커서 체크).
    pub(crate) fn test_stop_point(&self, stop: &str) -> Option<(i32, i32)> {
        let grp = |g: usize, v: &[Checkbox]| {
            v.get(self.grp_cur[g].min(v.len().saturating_sub(1)))
                .map(|c| c.bounds())
        };
        let r = match stop {
            "query" => self.qbar.bounds(),
            "run" => self.run_btn.bounds(),
            "server" => self.server.bounds(),
            "alldbs" => self.all_dbs.bounds(),
            "schema" => self.schema.bounds(),
            "targets" => grp(0, &self.targets)?,
            "kinds" => grp(1, &self.kinds)?,
            "filter" => self.filter.bounds(),
            "whats" => grp(2, &self.whats)?,
            "list" => self.list_rect,
            "previewsw" => self.preview_sw.bounds(),
            "open" => self.open_btn.bounds(),
            "reveal" => self.reveal_btn.bounds(),
            "close" => self.close_btn.bounds(),
            _ => return None,
        };
        (r.w > 0 && r.h > 0).then_some((r.x + r.w.min(40) / 2 + 4, r.y + r.h / 2))
    }

    pub(crate) fn set_test_note(&mut self, note: &'static str) {
        self.test_note = note;
    }

    pub(crate) fn test_query(&mut self, spec: &str) -> FoAction {
        let (flags, text) = match spec.split_once(':') {
            Some((f, t)) if !f.is_empty() && f.chars().all(|c| matches!(c, 'c' | 'w' | 'r')) => {
                (f, t)
            }
            _ => ("", spec),
        };
        self.set_opt(BtnKind::Case, flags.contains('c'));
        self.set_opt(BtnKind::Word, flags.contains('w'));
        self.set_opt(BtnKind::Regex, flags.contains('r'));
        self.qbar.set_text(text);
        self.start()
    }

    /// 서버 체크 집합(자체 시험 · T-358): `all` · `none` · `라벨;라벨`(그것만 켬).
    pub(crate) fn test_servers(&mut self, spec: &str) {
        match spec.trim() {
            "all" => self.server.set_all(true),
            "none" => self.server.set_all(false),
            list => {
                self.server.set_all(false);
                for l in list.split(';').map(str::trim).filter(|l| !l.is_empty()) {
                    self.server.set_checked(l, true);
                }
            }
        }
        self.redraw();
    }

    /// 결과 거르기 글을 넣는다(자체 시험).
    pub(crate) fn test_filter(&mut self, text: &str) {
        self.filter.set_text(text);
        self.apply_view();
        self.redraw();
    }

    /// 상태 + 진행 두 줄 + 결과 행(보기 순서 · `종류|스키마|이름|서버|일치`) + 선택 행 미리보기 줄.
    pub(crate) fn dump(&self) -> String {
        let (l1, l2) = self.progress_lines();
        let p = &self.prog;
        let mut s = format!(
            "running={}|rows={}|view={}|servers={}/{}|schemas={}|tasks={}/{}|scanned={}|hits={}|notes={}|errors={}|opts={}{}{}|all_dbs={}|servers_sel={}\n{}\n{}\n",
            self.running,
            self.rows.len(),
            self.view.len(),
            p.servers_done,
            p.servers_total,
            p.schemas,
            p.tasks_done,
            p.tasks_total,
            p.scanned,
            p.hits,
            p.notes.join(";"),
            p.errors.join(";"),
            if self.opt(BtnKind::Case) { 'c' } else { '-' },
            if self.opt(BtnKind::Word) { 'w' } else { '-' },
            if self.opt(BtnKind::Regex) { 'r' } else { '-' },
            self.all_dbs.is_checked(),
            if self.server.all_checked() {
                "all".to_string()
            } else {
                self.server.checked_values().len().to_string()
            },
            l1,
            l2
        );
        // ★ 화면 내보내기 진단(130차 mac · 검색 중 깜빡임): 뒷단 이름 · 표면 수 · 세 장이 다 바빠 건너뛴 프레임 수(많으면 합성기가 못 따라옴).
        if let Some(sf) = &self.surface {
            s.push_str(&format!(
                "present={}|surfaces={}|busy_reuse={}|forced={}\n",
                sf.backend(),
                sf.surface_count(),
                sf.busy_reuse(),
                sf.forced()
            ));
        }
        // 반응 계측·소비자 판정 줄(10-16): 마지막 누름을 먹은 분기 · 미리보기 영역 기하 · 선택 줄 · 마지막으로 연 (행 · 줄).
        s.push_str(&format!(
            "consumed={}|pre_rect={},{},{},{}|pre_scroll={}|row_h={}|pre_sel={:?}|last_opened={:?}|sel={:?}|btn_open={}|btn_reveal={}\n",
            self.consumed,
            self.pre_rect.x,
            self.pre_rect.y,
            self.pre_rect.w,
            self.pre_rect.h,
            self.pre_scroll,
            self.row_h,
            self.pre_sel,
            self.last_opened,
            self.sel,
            self.open_btn.is_enabled(),
            self.reveal_btn.is_enabled()
        ));
        for &i in &self.view {
            let r = &self.rows[i];
            s.push_str(&format!(
                "{:?}|{}|{}|{}|{}\n",
                r.kind,
                r.schema,
                r.name,
                r.label,
                r.summary()
            ));
        }
        for l in &self.pre_lines {
            s.push_str(&format!(
                "pre|{}|{}|{}\n",
                l.no.unwrap_or(0),
                l.text,
                l.spans.len()
            ));
        }
        s
    }

    /// 보기 n번째 행을 고르고 더블클릭과 같은 동작.
    pub(crate) fn test_pick(&mut self, n: usize) -> FoAction {
        if n >= self.view.len() {
            return FoAction::None;
        }
        self.own_focus(Focus::List);
        self.select(Some(n));
        match self.sel_row() {
            Some(i) => self.activate(i, self.first_line(i)),
            None => FoAction::None,
        }
    }

    // ── 자체 시험(미리보기 반응 계측 · 10-16 사용자 "컨트롤이 받는 사건만 재면 맹점") ─────────────────────────────────────────
    /// 보기 n번째 행 **선택만**(활성화 없음 · 미리보기 줄 목록이 채워진다) — `findobj.sel:<n>`.
    pub(crate) fn test_select(&mut self, n: usize) -> bool {
        if n >= self.view.len() {
            return false;
        }
        self.own_focus(Focus::List);
        self.select(Some(n));
        self.redraw();
        true
    }

    /// 종류 이름(`View`·`Procedure`…)이 같고 **소스 일치 줄이 `min_src` 이상**인 첫 보기 행을 선택 — `findobj.selkind:<종류>[:<n>]`
    ///   (검색 중에도 지금 보기 기준 · ↓ 연타 판정은 줄이 넉넉해야 한다).
    pub(crate) fn test_select_kind(&mut self, kind: &str, min_src: usize) -> Option<usize> {
        let n = self.view.iter().position(|&i| {
            let r = &self.rows[i];
            format!("{:?}", r.kind).eq_ignore_ascii_case(kind) && r.src.len() >= min_src.max(1)
        })?;
        self.test_select(n).then_some(n)
    }

    /// 미리보기 줄 k(`src+N` = N번째 **소스** 줄 · 숫자 = 줄 인덱스)의 **창 좌표**(가운데) — 호스트가 OS 사건과 같은 길로 클릭을 합성한다
    ///   (`findobj.clickpre:<k>`). 보이게 스크롤한 뒤 `preview_index_at`의 역산(머리글 높이 + k·줄높이 − 스크롤).
    pub(crate) fn test_pre_line_point(&mut self, k: &str) -> Option<(i32, i32, u32)> {
        let k = if let Some(n) = k.strip_prefix("src") {
            let n: usize = n.trim_start_matches('+').trim().parse().unwrap_or(0);
            self.pre_lines
                .iter()
                .enumerate()
                .filter(|(_, l)| l.no.is_some())
                .nth(n)
                .map(|(i, _)| i)?
        } else {
            k.trim().parse::<usize>().ok()?
        };
        if k >= self.pre_lines.len() {
            return None;
        }
        self.ensure_pre_visible(k);
        let lh = self.row_h.max(1);
        let y = self.pre_rect.y + self.pre_head_h() + k as i32 * lh - self.pre_scroll + lh / 2;
        let x = self.pre_rect.x + (self.pre_rect.w / 2).max(8);
        let p = Point { x, y };
        // 역산 검증 = 같은 점을 되돌려 같은 줄이어야 한다(기하가 바뀌면 시험이 먼저 알도록).
        (self.preview_index_at(p) == Some(k)).then_some((x, y, self.pre_lines[k].no.unwrap_or(0)))
    }

    /// 보기 n번째 행의 창 좌표(가운데) — `findobj.clickrow:<n>`(목록 클릭도 합성 사건으로).
    pub(crate) fn test_row_point(&mut self, n: usize) -> Option<(i32, i32)> {
        if n >= self.view.len() || self.row_h <= 0 {
            return None;
        }
        self.ensure_visible(n);
        let y = self.list_rect.y + n as i32 * self.row_h - self.scroll_y + self.row_h / 2;
        let x = self.list_rect.x + (self.list_rect.w / 2).max(8);
        (self.view_at(Point { x, y }) == Some(n)).then_some((x, y))
    }

    /// 미리보기 ↑/↓ 한 번(키 사건은 밖에서 만들 수 없어 분기 함수를 직접 · 창 안 경로는 실제 키와 같다) — `findobj.key:<down|up>`.
    pub(crate) fn test_preview_key(&mut self, down: bool) -> Option<u32> {
        self.own_focus(Focus::Preview);
        self.preview_arrow(down);
        self.pre_sel
            .and_then(|k| self.pre_lines.get(k))
            .and_then(|l| l.no)
    }
}
