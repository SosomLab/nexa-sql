//! 로그 창(별도 창 · 사용자 09-14) — 실행 단계(전송·실행/최초 응답·페치·완료·오류·접속)를 시각 첫 컬럼으로 보여 준다.
//!
//! 데이터는 [`nsql_log::LogBuffer`](링 · 상한) · 표현은 [`nsql_log::LogFormat`] 어댑터(설정 `log.format` = raw|markdown|grid).
//! 창은 메인 창과 같은 방식(winit + softbuffer + nexa-ctl 래스터) — 이 앱의 두 번째 창. `Ctrl/⌘+⇧G`로 열고 닫는다.
//! 스크롤은 **픽셀 단위 · 세로/가로**(휠 · Shift+휠/가로 휠 · 스크롤바 드래그 · 키보드), 스크롤바는 nexa-ctl `ScrollBars`
//! (필요할 때만 · 호버 두껍게 · 자동 숨김). **줄바꿈 스위치**(설정 `log.wrap` · 사용자 09-16)를 켜면 창 폭에 접고 가로 스크롤은 없다.
//! 파일 I/O는 없다(후속 — 파일 싱크는 같은 `LogFormat`을 쓰고 배치 flush로 속도 이슈를 피한다).

use nexa_ctl::controls::ctxmenu::{ContextMenu, CtxItem};
use nexa_ctl::controls::{LabelSide, Switch};
use nexa_ctl::draw::{draw_tooltip, DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::{FontPrefs, SlotFont, Theme};
use nexa_ctl::{Control, InputEvent, Invalidations, ScrollBars, Widget};
use nexa_gfx::{Font, Surface};
use nsql_i18n::{t, Msg};
use nsql_log::{Columns, LogBuffer, LogEntry, LogFormat, LogKind};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Instant;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// 창이 호스트에 요청하는 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LogWinAction {
    None,
    /// `RedrawRequested` — 호스트가 폰트·테마를 넘겨 [`LogWin::paint`]를 부른다.
    Paint,
    /// 푸터 스위치를 눌렀다(설정 키 · 값 — 호스트가 설정에 기억).
    Toggled(&'static str, bool),
    /// 메뉴로 바꾼 문자열 설정(`log.kinds` · `log.columns`).
    Setting(&'static str, String),
    /// 메뉴 ▸ 로그를 파일로 저장(호스트가 파일 대화상자).
    SaveAs,
    /// 메뉴 ▸ 보이는 줄 복사(클립보드는 호스트 몫).
    CopyText(String),
}

/// 항목 하나의 배치(형식 문자열 · 폭 · 줄바꿈 위치) — 페인트에서 지연 계산 · 링 버퍼와 나란히.
struct LineMeta {
    text: String,
    width: i32,
    /// 이어지는 행이 시작하는 문자 index(첫 행은 0부터 · 비면 한 행).
    breaks: Vec<usize>,
}

/// ★ 로그 창 조정값(T-66 · D-515 · 접속 창 `ConnTuning`과 같은 방식): 구현 상수를 한곳에 모아 비노출 설정 `log.*`에서
/// 채운다(`main.rs::log_tuning`). 기본값 = 종전 상수 그대로(값 불변 · 시험 `tuning_defaults_match_registry`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LogTuning {
    /// 스위치 툴팁까지 머무는 시간(ms).
    pub tip_ms: u128,
    /// 창 바깥 여백(논리 px).
    pub pad: f32,
    /// 줄 높이 = 글꼴 높이 + 이 값(논리 px · 본문·푸터 공통).
    pub row_extra: f32,
    /// 스위치 트랙 기본 폭(배율 `log.switch_scale` 적용 전 · 논리 px).
    pub switch_track_w: f32,
    /// 스위치마다 앞 여백(논리 px).
    pub switch_gap: f32,
    /// 스위치 라벨 뒤 여분(논리 px).
    pub switch_label_extra: f32,
    /// 휠 스크롤 양을 나누는 값.
    pub wheel_div: i32,
    /// 처음 열 때의 창 크기(논리 px).
    pub window_w: f64,
    pub window_h: f64,
    /// 우클릭 메뉴 글 폭의 하한(px).
    pub menu_min_w: i32,
}

impl Default for LogTuning {
    fn default() -> Self {
        LogTuning {
            tip_ms: 600,
            pad: 6.0,
            row_extra: 4.0,
            switch_track_w: 20.0,
            switch_gap: 3.0,
            switch_label_extra: 14.0,
            wheel_div: 3,
            window_w: 592.0,
            window_h: 320.0,
            menu_min_w: 160,
        }
    }
}

pub(crate) struct LogWin {
    /// 조정값(T-66 · 비노출 설정 `log.*`).
    tuning: LogTuning,
    window: Option<Rc<Window>>,
    /// 창 기하 기억(`wingeom::Memo`): 기록 위치·크기(같은 모니터일 때만 씀) · 마지막 닫힌 (위치, 크기).
    memo: crate::wingeom::Memo,
    last: Option<((i32, i32), (f64, f64))>,
    surface: Option<crate::present::Presenter>,
    buf: LogBuffer,
    fmt: Box<dyn LogFormat + Send>,
    /// 형식 이름 · 템플릿 · 컬럼(설정 `log.format`/`log.template`/`log.columns`).
    fmt_name: String,
    template: String,
    cols: Columns,
    /// ★ T-124(216차): 지금 활성 세션의 라벨(접속 설명) — 이후 `push`되는 줄에 찍힌다 · 본 라벨들(둘 이상 = 세션 열 자동).
    cur_session: Option<String>,
    sessions_seen: Vec<String>,
    /// ★ T-124 세션 필터(11-03 · D-446): 이 라벨의 줄만 보인다(`None` = 전부 · 설정 `log.session_filter` · 우클릭 메뉴 ▸ 세션 ·
    ///   세션 없는 줄(접속 전 메시지)은 필터가 켜지면 숨는다).
    session_filter: Option<String>,
    /// ★ T-54 검색(11-22 · 필터형): 메시지 글이 이 판정기에 맞는 줄만 보인다(`None` = 끔 · 공용 `filterbar::Matcher` = 다른 패널
    ///   필터와 같은 규칙 · 낱말 전부 포함 · 대소문자 무시). 판정 대상은 **메시지 글**(`LogEntry::message`) — 형식 문자열을 만들지
    ///   않으므로 링이 찬 뒤 새 줄마다 도는 `rebuild_vis`에서도 싸다.
    search: Option<crate::filterbar::Matcher>,
    /// 보이는 종류(설정 `log.kinds` · 비면 전부).
    kinds: Vec<LogKind>,
    /// 필터를 통과한 버퍼 index(표시 순서의 원천).
    vis: Vec<usize>,
    /// 우클릭 메뉴(종류·컬럼 토글 · 저장 · 복사 · 지우기).
    menu: ContextMenu,
    /// 푸터 스위치 위 hover(index · 시작 시각) — 머물면 툴팁.
    sw_hover: Option<(usize, Instant)>,
    /// 툴팁을 이미 그렸다(다음 tick에 다시 깨우지 않게).
    tip_shown: bool,
    /// 푸터 스위치 트랙 배율(설정 `log.switch_scale` %).
    switch_mult: f32,
    /// 항목마다 배치(버퍼와 같은 순서 · `None` = 아직 계산 전).
    meta: VecDeque<Option<LineMeta>>,
    /// 줄바꿈 켬일 때 항목별 누적 행 시작(len+1) — 스크롤 위치 ↔ 항목 변환.
    row_start: Vec<u32>,
    /// 배치를 계산한 조건(글꼴 px 비트 · 줄바꿈 · 접는 폭) — 바뀌면 전부 다시.
    layout_key: (u32, bool, i32),
    /// 세로/가로 스크롤(픽셀).
    scroll_y: i32,
    scroll_x: i32,
    scale: f32,
    bars: ScrollBars,
    row_h: i32,
    header_h: i32,
    /// 마지막 페인트의 창 폭·본문 높이(스크롤 범위 계산).
    view_w: i32,
    view_h: i32,
    /// 가장 넓은 줄(px · 여백 포함) — 가로 스크롤 범위.
    content_w: i32,
    cursor: (i32, i32),
    shift: bool,
    /// 주 조합키(Ctrl · macOS Cmd) — Ctrl+C/A.
    primary: bool,
    /// 텍스트 선택(표시 순서 index · 문자 index) — anchor는 누른 곳 · head는 끌린 곳. 필터·순서가 바뀌면 비운다.
    sel_anchor: Option<(usize, usize)>,
    sel_head: Option<(usize, usize)>,
    /// 왼쪽 버튼으로 본문을 끌고 있는 중.
    dragging: bool,
    /// 페인트에서 풀 히트 테스트 요청(창 좌표 · anchor도 새로 잡을지).
    drag_hit: Option<(i32, i32, bool)>,
    /// 설정 `grid.scroll` = row 이면 줄 경계에 맞춘다(기본 pixel).
    row_snap: bool,
    /// 줄바꿈(설정 `log.wrap` · 푸터 스위치).
    wrap: bool,
    wrap_switch: Switch,
    /// 최신 먼저(설정 `log.newest_first`) — 표시 순서만 뒤집는다(버퍼는 그대로).
    newest_first: bool,
    newest_switch: Switch,
    /// 자동 스크롤(설정 `log.autoscroll`) — 새 줄이 오면 최신 줄로.
    autoscroll: bool,
    auto_switch: Switch,
    /// 다음 페인트에서 최신 줄로 이동(push가 켠다).
    jump: bool,
    /// 항상 위(설정 `log.always_on_top` · 스위치) — 소유 창이라 메인 창보다 늘 위.
    on_top: bool,
    top_switch: Switch,
    /// 개발자 모드(설정 `log.dev_mode` · 스위치) — 꺼지면 상세 수준 줄은 숨긴다(생성 자체는 호스트 마스크가 막는다).
    dev: bool,
    dev_switch: Switch,
    /// 상세 층 마스크(메뉴 체크 표시용 · 설정 `log.dev_layers`).
    dev_mask: u64,
}

impl LogWin {
    /// 언어 전환 뒤 재라벨(사용자 10-13 "플레이스홀더·버튼·토글 다국어").
    pub(crate) fn relabel(&mut self) {
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &self.title());
        }
        self.wrap_switch.set_label(t(Msg::LblLogSwWrap));
        self.newest_switch.set_label(t(Msg::LblLogSwSort));
        self.auto_switch.set_label(t(Msg::LblLogSwScroll));
        self.top_switch.set_label(t(Msg::LblLogSwTop));
        self.dev_switch.set_label(t(Msg::LblLogSwDev));
    }

    pub(crate) fn new(format: &str) -> Self {
        LogWin {
            tuning: LogTuning::default(),
            window: None,
            memo: crate::wingeom::Memo::default(),

            last: None,
            surface: None,
            buf: LogBuffer::new(10_000),
            fmt: nsql_log::formatter_with(format, nsql_log::DEFAULT_TEMPLATE, Columns::default()),
            fmt_name: format.to_string(),
            template: nsql_log::DEFAULT_TEMPLATE.to_string(),
            cols: Columns::default(),
            cur_session: None,
            sessions_seen: Vec::new(),
            session_filter: None,
            search: None,
            kinds: Vec::new(),
            vis: Vec::new(),
            menu: ContextMenu::new(),
            sw_hover: None,
            tip_shown: false,
            switch_mult: 0.8,
            meta: VecDeque::new(),
            row_start: Vec::new(),
            layout_key: (0, false, 0),
            scroll_y: 0,
            scroll_x: 0,
            scale: 1.0,
            bars: ScrollBars::new(),
            row_h: 0,
            header_h: 0,
            view_w: 0,
            view_h: 0,
            content_w: 0,
            cursor: (0, 0),
            shift: false,
            primary: false,
            sel_anchor: None,
            sel_head: None,
            dragging: false,
            drag_hit: None,
            row_snap: false,
            wrap: false,
            wrap_switch: Switch::new(t(Msg::LblLogSwWrap), false).with_label_side(LabelSide::Right),
            newest_first: false,
            newest_switch: Switch::new(t(Msg::LblLogSwSort), false)
                .with_label_side(LabelSide::Right),
            autoscroll: true,
            auto_switch: Switch::new(t(Msg::LblLogSwScroll), true)
                .with_label_side(LabelSide::Right),
            jump: true,
            on_top: false,
            top_switch: Switch::new(t(Msg::LblLogSwTop), false).with_label_side(LabelSide::Right),
            dev: false,
            dev_switch: Switch::new(t(Msg::LblLogSwDev), false).with_label_side(LabelSide::Right),
            dev_mask: 0,
        }
    }

    /// 개발자 모드(설정 `log.dev_mode`).
    pub(crate) fn set_dev(&mut self, on: bool) {
        self.dev = on;
        self.dev_switch.set_on(on);
        self.rebuild_vis();
        self.row_start.clear();
        self.redraw();
    }

    /// 상세 층 마스크(메뉴 체크 표시).
    pub(crate) fn set_dev_mask(&mut self, mask: u64) {
        self.dev_mask = mask;
    }

    /// 스크롤 단위 — `true` = 줄 경계에 맞춤.
    pub(crate) fn set_row_snap(&mut self, on: bool) {
        self.row_snap = on;
        let y = self.scroll_y;
        self.set_scroll(y);
    }

    /// 형식 어댑터 교체(설정 `log.format` 즉시 반영) — 배치는 다시 계산.
    pub(crate) fn set_format(&mut self, format: &str) {
        self.fmt_name = format.to_string();
        self.rebuild_fmt();
    }

    /// 템플릿(설정 `log.template` · 형식이 template일 때).
    pub(crate) fn set_template(&mut self, tpl: &str) {
        self.template = tpl.to_string();
        self.rebuild_fmt();
    }

    /// 보이는 컬럼(설정 `log.columns`).
    pub(crate) fn set_columns(&mut self, cols: &str) {
        self.cols = Columns::parse(cols);
        self.rebuild_fmt();
    }

    /// 보이는 종류(설정 `log.kinds` · 쉼표 · 비면 전부).
    pub(crate) fn set_kinds(&mut self, kinds: &str) {
        self.kinds = kinds.split(',').filter_map(LogKind::parse).collect();
        self.rebuild_vis();
        self.row_start.clear();
        self.jump = self.autoscroll;
        self.redraw();
    }

    /// ★ T-124: 활성 세션 라벨 — `App`이 세션을 바꿀 때마다(탭 전환·접속·거둠) 부른다. 라벨이 둘 이상 보이면 세션 열을 저절로 켠다
    ///   (설정 `log.columns`에 `session`을 적으면 늘 켬).
    pub(crate) fn set_session(&mut self, label: &str) {
        let l = label.trim();
        self.cur_session = (!l.is_empty()).then(|| l.to_string());
        if !l.is_empty() && !self.sessions_seen.iter().any(|s| s == l) {
            self.sessions_seen.push(l.to_string());
            if self.sessions_seen.len() == 2 {
                self.rebuild_fmt();
            }
        }
    }

    /// ★ T-124 세션 필터(설정 `log.session_filter` · 메뉴) — 라벨(빈 글 = 전부). 표시 순서를 다시 만들고 선택은 비운다.
    pub(crate) fn set_session_filter(&mut self, label: &str) {
        let l = label.trim();
        let next = (!l.is_empty() && l != "*").then(|| l.to_string());
        if next == self.session_filter {
            return;
        }
        self.session_filter = next;
        self.rebuild_vis();
        self.row_start.clear();
        self.jump = self.autoscroll;
        self.apply_title();
        self.redraw();
    }

    /// ★ T-54 검색어(빈 글 = 끔) — 표시 순서를 다시 만들고 선택은 비운다(세션 필터와 같은 길).
    pub(crate) fn set_search(&mut self, text: &str) {
        let t = text.trim();
        if t == self.search.as_ref().map_or("", |m| m.text()) {
            return;
        }
        self.search = (!t.is_empty()).then(|| crate::filterbar::Matcher::plain(t));
        self.rebuild_vis();
        self.row_start.clear();
        self.jump = self.autoscroll;
        self.redraw();
    }

    /// 창 제목 = 기본 + 필터가 켜져 있으면 ` [라벨]`(어느 세션만 보는지 창 자체로 알 수 있게).
    fn title(&self) -> String {
        match &self.session_filter {
            Some(l) => format!("Nexa SQL - {} [{l}]", t(Msg::WinLog)),
            None => format!("Nexa SQL - {}", t(Msg::WinLog)),
        }
    }

    fn apply_title(&self) {
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &self.title());
        }
    }

    /// 실제 적용 컬럼 = 설정 + (라벨 둘 이상이면 세션 열).
    fn eff_cols(&self) -> Columns {
        let mut c = self.cols;
        c.session = c.session || self.sessions_seen.len() >= 2;
        c
    }

    fn rebuild_fmt(&mut self) {
        self.fmt = nsql_log::formatter_with(&self.fmt_name, &self.template, self.eff_cols());
        self.invalidate_layout();
        self.redraw();
    }

    fn shown(&self, k: LogKind) -> bool {
        self.kinds.is_empty() || self.kinds.contains(&k)
    }

    /// 줄 표시 여부 = 종류 필터 + (상세 수준은 개발자 모드일 때만) + 세션 필터(T-124 · 라벨 일치만).
    fn shown_entry(&self, e: &LogEntry) -> bool {
        self.shown(e.kind)
            && (self.dev || e.level == nsql_log::LogLevel::Basic)
            && self
                .session_filter
                .as_deref()
                .is_none_or(|f| e.session.as_deref() == Some(f))
            && self.search.as_ref().is_none_or(|m| m.matches(&e.message))
    }

    fn rebuild_vis(&mut self) {
        self.clear_selection();
        self.vis = (0..self.buf.len())
            .filter(|&i| self.buf.get(i).is_some_and(|e| self.shown_entry(e)))
            .collect();
    }

    /// 보이는 줄 전부를 현재 형식으로(헤더 포함 · 저장/복사).
    pub(crate) fn export_text(&self) -> String {
        let mut out = String::new();
        if let Some(h) = self.fmt.header() {
            out.push_str(&h);
            out.push('\n');
        }
        for i in 0..self.vis.len() {
            let bi = self.disp(i);
            if let Some(e) = self.buf.get(bi) {
                out.push_str(&self.fmt.line(e));
                out.push('\n');
            }
        }
        out
    }

    /// 보이는 줄 수.
    pub(crate) fn visible_len(&self) -> usize {
        self.vis.len()
    }

    fn open_menu(&mut self, x: i32, y: i32) {
        self.menu.set_scale(self.scale);
        let kinds: Vec<CtxItem> = LogKind::ALL
            .iter()
            .map(|k| {
                CtxItem::item(format!("kind:{}", k.label()), k.label()).with_checked(self.shown(*k))
            })
            .collect();
        let cols: Vec<CtxItem> = Columns::NAMES
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let on = match i {
                    0 => self.cols.ts,
                    1 => self.cols.kind,
                    2 => self.cols.rows,
                    3 => self.cols.elapsed,
                    _ => self.cols.session,
                };
                CtxItem::item(format!("col:{n}"), *n).with_checked(on)
            })
            .collect();
        let layers: Vec<CtxItem> = nsql_log::LogLayer::ALL
            .iter()
            .filter(|l| **l != nsql_log::LogLayer::App)
            .map(|l| {
                CtxItem::item(format!("layer:{}", l.label()), l.label())
                    .with_checked(nsql_log::layer_in_mask(self.dev_mask, *l))
            })
            .collect();
        // ★ T-124 세션 필터: 전부 + 본 라벨들(라디오처럼 하나만 체크 · 라벨을 본 적 없으면 "전부"만).
        let mut sess = vec![CtxItem::item("sess:*", t(Msg::MnLogSessionAll))
            .with_checked(self.session_filter.is_none())];
        sess.extend(self.sessions_seen.iter().map(|l| {
            CtxItem::item(format!("sess:{l}"), l.clone())
                .with_checked(self.session_filter.as_deref() == Some(l.as_str()))
        }));
        let items = vec![
            CtxItem::submenu("kinds", t(Msg::MnLogKinds), kinds),
            CtxItem::submenu("cols", t(Msg::MnLogColumns), cols),
            CtxItem::submenu("sess", t(Msg::MnLogSession), sess),
            CtxItem::submenu("layers", t(Msg::MnLogDevLayers), layers),
            CtxItem::Separator,
            // 선택이 있을 때만 활성(사용자 09-19) — Ctrl/⌘+C와 같은 글.
            CtxItem::maybe(
                "copy_sel",
                t(Msg::MnLogCopySel),
                self.selected_text().is_some(),
            ),
            CtxItem::item("copy", t(Msg::MnLogCopyAll)),
            CtxItem::item("save", t(Msg::MnLogSaveAs)),
            CtxItem::Separator,
            CtxItem::item("clear", t(Msg::MnLogClear)),
        ];
        let host = self.viewport();
        crate::menu_icons::open_at(
            &mut self.menu,
            x,
            y,
            items,
            host,
            (self.row_h * 10).max(self.tuning.menu_min_w),
            self.scale,
        );
        self.redraw();
    }

    /// 메뉴 항목 → 동작(설정에 남길 것은 액션으로 돌려준다).
    fn menu_pick(&mut self, id: &str) -> LogWinAction {
        if let Some(label) = id.strip_prefix("layer:") {
            // 층 토글(수준 3개 묶음) → 설정 문자열 재구성(`net,fetch,…` · 전부면 `*`).
            let Some(l) = nsql_log::LogLayer::parse(label) else {
                return LogWinAction::None;
            };
            let mut on: Vec<nsql_log::LogLayer> = nsql_log::LogLayer::ALL
                .iter()
                .copied()
                .filter(|x| *x != nsql_log::LogLayer::App)
                .filter(|x| nsql_log::layer_in_mask(self.dev_mask, *x))
                .collect();
            if let Some(i) = on.iter().position(|x| *x == l) {
                on.remove(i);
            } else {
                on.push(l);
            }
            let text = if on.len() == nsql_log::LogLayer::ALL.len() - 1 {
                "*".to_string()
            } else {
                on.iter().map(|x| x.label()).collect::<Vec<_>>().join(",")
            };
            self.dev_mask = nsql_log::parse_detail_layers(&text);
            return LogWinAction::Setting("log.dev_layers", text);
        }
        if let Some(label) = id.strip_prefix("kind:") {
            let Some(k) = LogKind::parse(label) else {
                return LogWinAction::None;
            };
            let mut set: Vec<LogKind> = if self.kinds.is_empty() {
                LogKind::ALL.to_vec()
            } else {
                self.kinds.clone()
            };
            if let Some(i) = set.iter().position(|x| *x == k) {
                set.remove(i);
            } else {
                set.push(k);
            }
            let text = if set.len() == LogKind::ALL.len() {
                String::new()
            } else {
                set.iter().map(|k| k.label()).collect::<Vec<_>>().join(",")
            };
            self.set_kinds(&text);
            return LogWinAction::Setting("log.kinds", text);
        }
        if let Some(label) = id.strip_prefix("sess:") {
            let text = if label == "*" {
                String::new()
            } else {
                label.to_string()
            };
            self.set_session_filter(&text);
            return LogWinAction::Setting("log.session_filter", text);
        }
        if let Some(name) = id.strip_prefix("col:") {
            let mut c = self.cols;
            c.toggle(name);
            let text = c.to_setting();
            self.set_columns(&text);
            return LogWinAction::Setting("log.columns", text);
        }
        match id {
            "save" => LogWinAction::SaveAs,
            "copy" => LogWinAction::CopyText(self.export_text()),
            "copy_sel" => match self.selected_text() {
                Some(t) => LogWinAction::CopyText(t),
                None => LogWinAction::None,
            },
            "clear" => {
                self.clear_selection();
                self.buf.clear();
                self.meta.clear();
                self.vis.clear();
                self.row_start.clear();
                self.scroll_y = 0;
                self.scroll_x = 0;
                self.redraw();
                LogWinAction::None
            }
            _ => LogWinAction::None,
        }
    }

    /// 조정값 주입(T-66 · 기동 때 한 번 · 비노출 설정 `log.*`).
    pub(crate) fn set_tuning(&mut self, t: LogTuning) {
        self.tuning = t;
    }

    /// 푸터 스위치 크기(설정 `log.switch_scale` % · 글자에 비례해 작게).
    pub(crate) fn set_switch_scale(&mut self, pct: i64) {
        self.switch_mult = (pct.clamp(50, 150) as f32) / 100.0;
        for sw in [
            &mut self.wrap_switch,
            &mut self.newest_switch,
            &mut self.auto_switch,
            &mut self.top_switch,
            &mut self.dev_switch,
        ] {
            sw.set_track_scale(self.switch_mult);
        }
        self.redraw();
    }

    /// 줄바꿈 켬/끔(설정 `log.wrap` · 스위치).
    pub(crate) fn set_wrap(&mut self, on: bool) {
        self.wrap = on;
        self.wrap_switch.set_on(on);
        self.scroll_x = 0;
        self.invalidate_layout();
        self.redraw();
    }

    /// 최신 먼저 켬/끔(설정 `log.newest_first` · 스위치) — 누적 행만 다시(배치는 그대로).
    pub(crate) fn set_newest_first(&mut self, on: bool) {
        self.clear_selection();
        self.newest_first = on;
        self.newest_switch.set_on(on);
        self.row_start.clear();
        self.jump = self.autoscroll;
        self.redraw();
    }

    /// 자동 스크롤 켬/끔(설정 `log.autoscroll` · 스위치).
    pub(crate) fn set_autoscroll(&mut self, on: bool) {
        self.autoscroll = on;
        self.auto_switch.set_on(on);
        self.jump = on;
        self.redraw();
    }

    /// 항상 위 켬/끔(설정 `log.always_on_top` · 스위치) — 열려 있으면 즉시 적용.
    pub(crate) fn set_on_top(&mut self, on: bool) {
        self.on_top = on;
        self.top_switch.set_on(on);
        self.apply_level();
    }

    fn apply_level(&self) {
        if let Some(w) = &self.window {
            w.set_window_level(if self.on_top {
                winit::window::WindowLevel::AlwaysOnTop
            } else {
                winit::window::WindowLevel::Normal
            });
        }
    }

    /// 표시 순서 → 버퍼 index(필터 통과 목록 위에서 · 최신 먼저면 뒤집음).
    fn disp(&self, i: usize) -> usize {
        let n = self.vis.len();
        let vi = if self.newest_first {
            n.saturating_sub(1 + i)
        } else {
            i
        };
        self.vis.get(vi).copied().unwrap_or(0)
    }

    fn invalidate_layout(&mut self) {
        for m in &mut self.meta {
            *m = None;
        }
        self.row_start.clear();
    }

    pub(crate) fn is(&self, id: WindowId) -> bool {
        self.window.as_ref().is_some_and(|w| w.id() == id)
    }

    /// 로그 버퍼·배치·필터 목록의 어림 바이트(메모리 맵 `Logs` · docs/80).
    pub(crate) fn approx_bytes(&self) -> u64 {
        (self.buf.len() * 192
            + self.meta.len() * 40
            + self.vis.len() * 8
            + self.row_start.len() * 4) as u64
    }

    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub(crate) fn window(&self) -> Option<&Window> {
        self.window.as_deref()
    }

    /// 스크롤바 페이드 틱 — 다시 그릴 것이 있으면 true.
    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        let bars = self.bars.tick(now_ms);
        bars || self.tooltip_due() || self.drag_edge_scroll()
    }

    /// 끌기 중 커서가 본문 밖이면 그쪽으로 한 행/한 걸음 스크롤하고 head를 다시 잡는다(사용자 09-16).
    fn drag_edge_scroll(&mut self) -> bool {
        if !self.dragging || self.row_h <= 0 {
            return false;
        }
        let (x, y) = self.cursor;
        let mut moved = false;
        if y < self.header_h {
            self.scroll_y = (self.scroll_y - self.row_h).max(0);
            moved = true;
        } else if y >= self.view_h {
            self.scroll_y = (self.scroll_y + self.row_h).min(self.max_scroll());
            moved = true;
        }
        if x < 0 {
            self.scroll_x = (self.scroll_x - self.row_h * 2).max(0);
            moved = true;
        } else if x >= self.view_w {
            self.scroll_x = (self.scroll_x + self.row_h * 2).min(self.max_scroll_x());
            moved = true;
        }
        if moved {
            self.drag_hit = Some((x, y, false));
        }
        moved
    }

    /// 호스트의 타이머 유지 조건 — 끌기 중(가장자리 자동 스크롤).
    pub(crate) fn drag_active(&self) -> bool {
        self.dragging
    }

    fn clear_selection(&mut self) {
        self.sel_anchor = None;
        self.sel_head = None;
        self.dragging = false;
        self.drag_hit = None;
    }

    /// 정규화한 선택 구간(앞 ≤ 뒤) — 비었으면 None.
    fn selection(&self) -> Option<((usize, usize), (usize, usize))> {
        let (a, h) = (self.sel_anchor?, self.sel_head?);
        if a == h {
            return None;
        }
        Some(if a <= h { (a, h) } else { (h, a) })
    }

    /// 표시 줄 `di`의 형식 문자열(배치가 아직 없으면 형식기로 바로).
    fn line_text(&self, di: usize) -> Option<String> {
        let bi = self.disp(di);
        if let Some(m) = self.meta.get(bi).and_then(|m| m.as_ref()) {
            return Some(m.text.clone());
        }
        self.buf.get(bi).map(|e| self.fmt.line(e))
    }

    /// 선택된 텍스트(줄 사이 `\n`).
    pub(crate) fn selected_text(&self) -> Option<String> {
        let ((a_di, a_ch), (b_di, b_ch)) = self.selection()?;
        let mut out = String::new();
        for di in a_di..=b_di.min(self.vis.len().saturating_sub(1)) {
            let Some(text) = self.line_text(di) else {
                break;
            };
            let chars: Vec<char> = text.chars().collect();
            let lo = if di == a_di { a_ch.min(chars.len()) } else { 0 };
            let hi = if di == b_di {
                b_ch.min(chars.len())
            } else {
                chars.len()
            };
            if di > a_di {
                out.push('\n');
            }
            out.extend(chars[lo..hi].iter());
        }
        Some(out)
    }

    fn select_all(&mut self) {
        if self.vis.is_empty() {
            return;
        }
        let last = self.vis.len() - 1;
        let len = self.line_text(last).map_or(0, |t| t.chars().count());
        self.sel_anchor = Some((0, 0));
        self.sel_head = Some((last, len));
        self.redraw();
    }

    /// 창 좌표 → (표시 줄, 문자 index) — 페인트 안(글꼴이 선택된 뒤)에서만.
    #[allow(clippy::too_many_arguments)]
    fn hit_text(
        &self,
        dc: &mut dyn DrawCtx,
        x: i32,
        y: i32,
        row_h: i32,
        pad: i32,
        indent: i32,
        widths: &mut Vec<i32>,
    ) -> Option<(usize, usize)> {
        if self.vis.is_empty() || row_h <= 0 {
            return None;
        }
        let row_abs = ((y - self.header_h + self.view_y()).max(0) / row_h) as usize;
        let (di, r) = if self.wrap {
            let i = match self.row_start.binary_search(&(row_abs as u32)) {
                Ok(i) => i,
                Err(i) => i.saturating_sub(1),
            };
            let i = i.min(self.vis.len() - 1);
            (
                i,
                row_abs.saturating_sub(self.row_start.get(i).copied().unwrap_or(0) as usize),
            )
        } else {
            (row_abs.min(self.vis.len() - 1), 0)
        };
        let text = self.line_text(di)?;
        let chars: Vec<char> = text.chars().collect();
        let bi = self.disp(di);
        let breaks: &[usize] = self
            .meta
            .get(bi)
            .and_then(|m| m.as_ref())
            .map_or(&[], |m| m.breaks.as_slice());
        let mut starts = vec![0usize];
        starts.extend(breaks.iter().copied());
        let r = r.min(starts.len() - 1);
        let st = starts[r];
        let en = starts.get(r + 1).copied().unwrap_or(chars.len());
        let seg: String = chars[st..en].iter().collect();
        let x_base = if self.wrap {
            if r == 0 {
                pad
            } else {
                pad + indent
            }
        } else {
            pad - self.scroll_x
        };
        dc.text_prefix_widths(&seg, widths);
        let rel = x - x_base;
        // 가장 가까운 문자 경계.
        let mut k = 0usize;
        for (i, w) in widths.iter().enumerate() {
            if *w <= rel {
                k = i;
            } else {
                // 경계 사이 중간을 넘었으면 다음 경계.
                let prev = widths[i.saturating_sub(1)];
                if rel - prev > (w - prev) / 2 {
                    k = i;
                }
                break;
            }
        }
        Some((di, st + k.min(en - st)))
    }

    /// 스위치 위에 머문 지 600ms가 됐고 아직 안 그렸다.
    fn tooltip_due(&self) -> bool {
        !self.tip_shown
            && self
                .sw_hover
                .is_some_and(|(_, since)| since.elapsed().as_millis() >= self.tuning.tip_ms)
    }

    /// 툴팁이 뜰 시각 — 아직 안 그렸고 그 시각이 앞에 있을 때만(T-578 C4 · 호스트는 그때 **한 번만** 깬다 · 지난 뒤에는
    /// `tick`의 `tooltip_due`가 다시 그리기를 청하므로 `None` = 지난 시각을 돌려줘 호스트가 쉬지 않고 도는 일이 없게).
    pub(crate) fn tooltip_deadline(&self) -> Option<Instant> {
        if self.tip_shown {
            return None;
        }
        let (_, since) = self.sw_hover?;
        let at = since + std::time::Duration::from_millis(self.tuning.tip_ms as u64);
        (at > Instant::now()).then_some(at)
    }

    fn switch_at(&self, p: Point) -> Option<usize> {
        [
            &self.wrap_switch,
            &self.newest_switch,
            &self.auto_switch,
            &self.top_switch,
        ]
        .iter()
        .position(|sw| sw.bounds().contains(p))
    }

    pub(crate) fn bars_visible(&self) -> bool {
        self.bars.is_visible()
    }

    /// 메인 창 오른쪽에 연다(`near` = 메인 창 바깥 좌표·폭). 이미 열려 있으면 앞으로.
    pub(crate) fn open(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        near: Option<(i32, i32, u32)>,
        owner: Option<&Window>,
    ) {
        if let Some(w) = &self.window {
            crate::winfocus::focus(w);
            return;
        }
        // 창 열기 꼬리 = 공통 호스트(T-247 · winhost).
        let Some(o) = crate::winhost::open_window(
            el,
            crate::winhost::OpenSpec {
                title: self.title(),
                theme,
                near,
                dy: 0,
                owner,
                memo: Some(&self.memo),
                default_size: (self.tuning.window_w, self.tuning.window_h),
                ime: false,
            },
        ) else {
            return;
        };
        self.scale = o.scale;
        self.surface = o.surface;
        self.window = Some(o.window);
        self.apply_level();
        self.redraw();
    }

    pub(crate) fn close(&mut self) {
        self.last = self.window.as_deref().and_then(crate::winhost::last_geom);
        self.surface = None;
        self.window = None;
    }

    /// 기억된 기하(설정 `window.<name>_pos`/`_size`) — 열 때 같은 모니터면 그대로 쓴다.
    pub(crate) fn set_memo(&mut self, m: crate::wingeom::Memo) {
        self.memo = m;
    }

    /// 마지막으로 닫힌 (위치, 크기)(1회성 · 호스트가 설정에 저장).
    pub(crate) fn take_last(&mut self) -> Option<((i32, i32), (f64, f64))> {
        self.last.take()
    }

    /// 로그 줄 상한(설정 `log.max_lines` · docs/39 §3-6 T-90d) — 줄이면 **앞(오래된 것)부터 즉시 버리고** 배치·필터 목록도 맞춘다.
    pub(crate) fn set_max_lines(&mut self, n: usize) {
        let dropped = self.buf.set_cap(n);
        if dropped > 0 {
            for _ in 0..dropped {
                self.meta.pop_front();
            }
            self.row_start.clear();
            self.rebuild_vis();
            self.scroll_y = 0;
            self.jump = self.autoscroll;
            self.redraw();
        }
    }

    /// 현재 줄 상한.
    #[cfg(test)]
    pub(crate) fn max_lines(&self) -> usize {
        self.buf.cap()
    }

    /// 자체 시험(`log.dump:<파일>` · 10-01 ㉗-k): 로그 본문 전부(한 줄 하나).
    /// 시각 붙은 덤프(`hh:mm:ss.mmm|종류|메시지` · 기동 명령 `log.dump_t` · 중지 지연 E2E 10-09) — `dump_text`는 메시지만(기존 스크립트 호환).
    pub(crate) fn dump_text_timed(&self) -> String {
        self.buf
            .iter()
            .map(|e| {
                format!(
                    "{:02}:{:02}:{:02}.{:03}|{:?}|{}",
                    e.ts.hour, e.ts.min, e.ts.sec, e.ts.ms, e.kind, e.message
                )
            })
            .collect::<Vec<_>>()
            .join(
                "
",
            )
    }

    /// 자체 시험 상태(142차 · `log.stat:<파일>`): 본 세션 라벨 수 · 세션 열이 실제로 켜졌는지(설정 또는 라벨 둘 이상 = 자동).
    pub(crate) fn stat(&self) -> String {
        format!(
            "sessions_seen={} session_col={} entries={} session_filter={} search={} visible={} sessions=[{}]\n",
            self.sessions_seen.len(),
            self.eff_cols().session,
            self.buf.len(),
            self.session_filter.as_deref().unwrap_or("-"),
            self.search.as_ref().map_or("-", |m| m.text()),
            self.vis.len(),
            self.sessions_seen.join("|")
        )
    }

    pub(crate) fn dump_text(&self) -> String {
        self.buf
            .iter()
            .map(|e| e.message.clone())
            .collect::<Vec<_>>()
            .join(
                "
",
            )
    }

    pub(crate) fn push(&mut self, mut e: LogEntry) {
        if e.session.is_none() {
            e.session.clone_from(&self.cur_session);
        }
        let before = self.buf.len();
        self.buf.push(e);
        self.meta.push_back(None);
        if self.buf.len() == before {
            // 링이 앞을 버렸다 — 배치·필터 목록도 같이.
            // ★ 선택·끌기 보존(사용자 11-12 "드래그 자체가 안 됨"): 로그가 최대 줄 수에 차면 **새 줄마다** 이 길을 타는데,
            //   `rebuild_vis`가 선택과 끌기 상태를 지워 끌기가 매번 끊겼다(줄이 자주 들어오는 동안은 선택 불가). 버려진 맨 앞 줄이
            //   보이던 줄이면 표시 줄 번호가 하나씩 당겨지므로(오래된 것 먼저일 때) 그만큼 옮겨 되살린다.
            let keep = (self.sel_anchor, self.sel_head, self.dragging, self.drag_hit);
            let shift = usize::from(self.vis.first() == Some(&0) && !self.newest_first);
            self.meta.pop_front();
            self.row_start.clear();
            self.rebuild_vis();
            let moved = |p: Option<(usize, usize)>| {
                p.map(|(l, c)| if l >= shift { (l - shift, c) } else { (0, 0) })
            };
            self.sel_anchor = moved(keep.0);
            self.sel_head = moved(keep.1);
            self.dragging = keep.2;
            self.drag_hit = keep.3;
        } else if self
            .buf
            .get(self.buf.len() - 1)
            // ★ T-124(11-03): 추가 줄도 전체 판정(`shown_entry` = 종류 + 개발자 수준 + 세션 필터)으로 — 종전 `shown(kind)`만 보아
            //   기동 때 설정으로 켠 세션 필터가 이후 줄에 적용되지 않았다(E2E b2·c1).
            .is_some_and(|e| self.shown_entry(e))
        {
            self.vis.push(self.buf.len() - 1);
        }
        if self.autoscroll {
            self.jump = true; // 페인트에서 최신 줄로(행 수는 배치 뒤에 안다).
        }
        self.redraw();
    }

    pub(crate) fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 전체 행 수(줄바꿈이면 접힌 행 합 · 아니면 항목 수).
    fn total_rows(&self) -> i32 {
        if self.wrap {
            self.row_start.last().copied().unwrap_or(0) as i32
        } else {
            self.vis.len() as i32
        }
    }

    fn content_h(&self) -> i32 {
        self.header_h + self.row_h * self.total_rows()
    }

    fn max_scroll(&self) -> i32 {
        (self.content_h() - self.view_h).max(0)
    }

    fn max_scroll_x(&self) -> i32 {
        if self.wrap {
            0
        } else {
            (self.content_w - self.view_w).max(0)
        }
    }

    fn set_scroll(&mut self, y: i32) {
        // 행 단위 모드는 표시 시점에만 맞춘다([`Self::view_y`] · 저장값은 px 누적 — 트랙패드 느린 스크롤 · 09-16).
        self.scroll_y = y.clamp(0, self.max_scroll());
        self.redraw();
    }

    /// 그릴 때 쓰는 세로 오프셋 — 행 단위 모드면 행 경계로 내림(맨 아래는 그대로).
    fn view_y(&self) -> i32 {
        let max = self.max_scroll();
        if self.row_snap && self.row_h > 0 && self.scroll_y < max {
            self.scroll_y - self.scroll_y % self.row_h
        } else {
            self.scroll_y
        }
    }

    fn set_scroll_x(&mut self, x: i32) {
        self.scroll_x = x.clamp(0, self.max_scroll_x());
        self.redraw();
    }

    fn viewport(&self) -> Rect {
        let (w, h) = self
            .window
            .as_ref()
            .map(|w| (w.inner_size().width as i32, w.inner_size().height as i32))
            .unwrap_or((0, 0));
        // 본문(푸터 제외) — 마지막 페인트가 잰 높이.
        Rect::new(0, 0, w, if self.view_h > 0 { self.view_h } else { h })
    }

    /// 스크롤바 뷰포트 = 본문에서 고정 헤더를 뺀 영역.
    fn bars_vp(&self) -> Rect {
        let v = self.viewport();
        Rect::new(v.x, v.y + self.header_h, v.w, (v.h - self.header_h).max(0))
    }

    /// 스크롤바에 마우스/휠을 먼저 준다(픽셀 스크롤 · 세로·가로). 소비되면 true.
    fn bars_event(&mut self, ev: &InputEvent) -> bool {
        if self.row_h <= 0 {
            return false;
        }
        // 바는 헤더 아래 데이터 영역에만(사용자 09-16).
        let vp = self.bars_vp();
        let ch = self.content_h() - self.header_h;
        let cw = self.content_w;
        let (nx, ny, consumed) = self.bars.on_event(
            ev,
            vp,
            cw.max(vp.w),
            ch.max(vp.h),
            self.scroll_x,
            self.view_y(),
            self.scale,
        );
        self.set_scroll(ny);
        self.set_scroll_x(nx);
        consumed
    }

    /// 이 창의 이벤트. `Paint`면 호스트가 [`LogWin::paint`]를 부른다.
    pub(crate) fn handle(&mut self, ev: &WindowEvent) -> LogWinAction {
        let row = self.row_h.max(1);
        match ev {
            WindowEvent::CloseRequested => self.close(),
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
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
            WindowEvent::MouseWheel { delta, .. } => {
                // 세로 휠 · Shift+휠/가로 휠 = 가로(방향 반전·macOS 부호는 공용 변환이 처리).
                let ev = crate::input::wheel_event(delta, self.shift);
                if !self.bars_event(&ev) {
                    match ev {
                        InputEvent::Wheel { delta: px } => {
                            let y = self.scroll_y - px / self.tuning.wheel_div.max(1);
                            self.set_scroll(y);
                        }
                        InputEvent::HWheel { delta: px } => {
                            let x = self.scroll_x + px / self.tuning.wheel_div.max(1);
                            self.set_scroll_x(x);
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as i32, position.y as i32);
                let (x, y) = self.cursor;
                if self.dragging {
                    self.drag_hit = Some((x, y, false));
                    self.redraw();
                } else if self.menu.is_open() {
                    if self.menu.on_event(&InputEvent::MouseMove { x, y }) {
                        self.redraw();
                    }
                } else if !self.bars_event(&InputEvent::MouseMove { x, y }) {
                    let over = self.switch_at(Point { x, y });
                    match (over, self.sw_hover) {
                        (Some(i), Some((j, _))) if i == j => {}
                        (Some(i), _) => {
                            self.sw_hover = Some((i, Instant::now()));
                            if std::mem::take(&mut self.tip_shown) {
                                self.redraw();
                            }
                        }
                        (None, Some(_)) => {
                            self.sw_hover = None;
                            if std::mem::take(&mut self.tip_shown) {
                                self.redraw();
                            }
                        }
                        (None, None) => {}
                    }
                    let mut inv = Invalidations::default();
                    let mv = InputEvent::MouseMove { x, y };
                    self.wrap_switch.on_event(&mv, &mut inv);
                    self.newest_switch.on_event(&mv, &mut inv);
                    self.auto_switch.on_event(&mv, &mut inv);
                    self.top_switch.on_event(&mv, &mut inv);
                    if !inv.is_empty() {
                        self.redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } if *button == MouseButton::Right => {
                if *state == ElementState::Pressed {
                    let (x, y) = self.cursor;
                    if self.menu.is_open() {
                        self.menu.on_event(&InputEvent::RightDown { x, y });
                    }
                    if !self.menu.is_open() {
                        self.open_menu(x, y);
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. }
                if *button == MouseButton::Left && self.menu.is_open() =>
            {
                let (x, y) = self.cursor;
                let ev = match state {
                    ElementState::Pressed => InputEvent::MouseDown {
                        x,
                        y,
                        shift: false,
                        primary: false,
                    },
                    ElementState::Released => InputEvent::MouseUp { x, y },
                };
                self.menu.on_event(&ev);
                self.redraw();
                if let Some(id) = self.menu.take_picked() {
                    return self.menu_pick(&id);
                }
            }
            WindowEvent::MouseInput { state, button, .. } if *button == MouseButton::Left => {
                let (x, y) = self.cursor;
                let ev = match state {
                    ElementState::Pressed => InputEvent::MouseDown {
                        x,
                        y,
                        shift: false,
                        primary: false,
                    },
                    ElementState::Released => InputEvent::MouseUp { x, y },
                };
                if !self.bars_event(&ev) {
                    // 스위치는 커서 아래일 때만(마우스 라우팅 규칙) · 놓기는 늘 전달(눌림 해제).
                    let p = Point { x, y };
                    let up = matches!(ev, InputEvent::MouseUp { .. });
                    // 본문 누르기 = 텍스트 선택 시작(Shift = anchor 유지) · 놓기 = 끌기 끝.
                    if up {
                        self.dragging = false;
                    } else if y >= self.header_h && y < self.view_h {
                        self.dragging = true;
                        self.drag_hit = Some((x, y, !self.shift || self.sel_anchor.is_none()));
                        self.redraw();
                    }
                    let mut inv = Invalidations::default();
                    if up || self.wrap_switch.bounds().contains(p) {
                        self.wrap_switch.on_event(&ev, &mut inv);
                    }
                    if up || self.newest_switch.bounds().contains(p) {
                        self.newest_switch.on_event(&ev, &mut inv);
                    }
                    if up || self.auto_switch.bounds().contains(p) {
                        self.auto_switch.on_event(&ev, &mut inv);
                    }
                    if up || self.top_switch.bounds().contains(p) {
                        self.top_switch.on_event(&ev, &mut inv);
                    }
                    if up || self.dev_switch.bounds().contains(p) {
                        self.dev_switch.on_event(&ev, &mut inv);
                    }
                    if !inv.is_empty() {
                        self.redraw();
                    }
                    if let Some(on) = self.wrap_switch.take_toggled() {
                        self.set_wrap(on);
                        return LogWinAction::Toggled("log.wrap", on);
                    }
                    if let Some(on) = self.newest_switch.take_toggled() {
                        self.set_newest_first(on);
                        return LogWinAction::Toggled("log.newest_first", on);
                    }
                    if let Some(on) = self.auto_switch.take_toggled() {
                        self.set_autoscroll(on);
                        return LogWinAction::Toggled("log.autoscroll", on);
                    }
                    if let Some(on) = self.top_switch.take_toggled() {
                        self.set_on_top(on);
                        return LogWinAction::Toggled("log.always_on_top", on);
                    }
                    if let Some(on) = self.dev_switch.take_toggled() {
                        self.set_dev(on);
                        return LogWinAction::Toggled("log.dev_mode", on);
                    }
                }
            }
            WindowEvent::KeyboardInput { event: kev, .. } if kev.state == ElementState::Pressed => {
                let page = (self.view_h - self.header_h).max(row);
                let step_x = row * 2;
                if self.menu.is_open() {
                    self.menu.close();
                    self.redraw();
                    return LogWinAction::None;
                }
                // ⌘/Ctrl+글자 = 입력 소스와 무관하게 물리 키로(한글 자판에서 ⌘C가 "ㅊ"으로 오던 결함 · 09-19).
                let letter = if self.primary {
                    crate::input::shortcut_letter(kev)
                } else {
                    None
                };
                match kev.logical_key.as_ref() {
                    _ if letter == Some('c') => {
                        if let Some(text) = self.selected_text() {
                            return LogWinAction::CopyText(text);
                        }
                    }
                    _ if letter == Some('a') => {
                        self.select_all();
                    }
                    Key::Named(NamedKey::Escape) if self.selection().is_some() => {
                        self.clear_selection();
                        self.redraw();
                    }
                    Key::Named(NamedKey::Escape) => self.close(),
                    Key::Named(NamedKey::End) => self.set_scroll(i32::MAX / 2),
                    Key::Named(NamedKey::Home) => self.set_scroll(0),
                    Key::Named(NamedKey::PageUp) => self.set_scroll(self.scroll_y - page),
                    Key::Named(NamedKey::PageDown) => self.set_scroll(self.scroll_y + page),
                    Key::Named(NamedKey::ArrowUp) => self.set_scroll(self.scroll_y - row),
                    Key::Named(NamedKey::ArrowDown) => self.set_scroll(self.scroll_y + row),
                    Key::Named(NamedKey::ArrowLeft) => self.set_scroll_x(self.scroll_x - step_x),
                    Key::Named(NamedKey::ArrowRight) => self.set_scroll_x(self.scroll_x + step_x),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => return LogWinAction::Paint,
            _ => {}
        }
        LogWinAction::None
    }

    /// 배치 계산 — 조건(글꼴·줄바꿈·폭)이 바뀌었으면 전부, 아니면 새 항목만. 줄바꿈이면 누적 행도 갱신.
    fn ensure_layout(&mut self, dc: &mut dyn DrawCtx, font_px: f32, avail_w: i32) {
        let key = (
            font_px.to_bits(),
            self.wrap,
            if self.wrap { avail_w } else { 0 },
        );
        if key != self.layout_key {
            self.layout_key = key;
            self.invalidate_layout();
        }
        let indent = dc.text_width("    ");
        let n = self.buf.len();
        while self.meta.len() < n {
            self.meta.push_back(None);
        }
        while self.meta.len() > n {
            self.meta.pop_front();
        }
        let mut changed = false;
        for i in 0..n {
            if self.meta[i].is_some() {
                continue;
            }
            let Some(e) = self.buf.get(i) else { break };
            let text = self.fmt.line(e);
            let width = dc.text_width(&text);
            let mut breaks = Vec::new();
            if self.wrap && width > avail_w && avail_w > indent + 20 {
                let chars: Vec<char> = text.chars().collect();
                let mut wpx = Vec::new();
                dc.text_prefix_widths(&text, &mut wpx);
                let mut start = 0usize;
                let mut limit = avail_w;
                while start < chars.len() {
                    let base = wpx[start];
                    let mut end = start + 1;
                    while end < chars.len() && wpx[end + 1] - base <= limit {
                        end += 1;
                    }
                    if end >= chars.len() {
                        break;
                    }
                    // 공백 경계 선호(줄머리 절반 이후에 공백이 있으면 거기서).
                    let mut brk = end;
                    if let Some(sp) = chars[start..end].iter().rposition(|c| *c == ' ') {
                        if sp > (end - start) / 2 {
                            brk = start + sp + 1;
                        }
                    }
                    breaks.push(brk);
                    start = brk;
                    limit = avail_w - indent;
                }
            }
            self.meta[i] = Some(LineMeta {
                text,
                width,
                breaks,
            });
            changed = true;
        }
        let nv = self.vis.len();
        if self.wrap && (changed || self.row_start.len() != nv + 1) {
            self.row_start.clear();
            self.row_start.reserve(nv + 1);
            let mut acc = 0u32;
            self.row_start.push(0);
            for di in 0..nv {
                let bi = self.disp(di);
                acc += self.meta[bi]
                    .as_ref()
                    .map_or(1, |m| m.breaks.len() as u32 + 1);
                self.row_start.push(acc);
            }
        }
        if !self.wrap {
            self.content_w = self
                .meta
                .iter()
                .filter_map(|m| m.as_ref().map(|m| m.width))
                .max()
                .unwrap_or(0);
        } else {
            self.content_w = 0;
        }
    }

    /// 그리기 — 헤더(포맷이 주면) + 픽셀 오프셋의 보이는 줄(줄바꿈이면 접힌 행). 고정폭 폰트 · 종류별 색.
    /// `font_px` = 본문 글자 크기(편집기 기본 크기) · `footer_px` = 푸터(메인 상태줄 크기) — 사용자 09-16.
    pub(crate) fn paint(&mut self, font: &Font, th: &Theme, font_px: f32, footer_px: f32) {
        // 표면을 잠시 꺼내 둔다 — 그리는 동안 배치 계산(`&mut self`)을 해야 한다.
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
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            // 글꼴 = 시스템 UI 글꼴(폴백 포함 · 사용자 09-16) · 본문 = 편집기 크기 · 푸터 = 상태줄 크기.
            let slot = |size: f32| SlotFont {
                size,
                bold: false,
                italic: false,
            };
            let prefs = FontPrefs {
                base: slot(font_px),
                status: slot(footer_px),
                ..FontPrefs::default()
            };
            let footer_prefs = FontPrefs {
                base: slot(footer_px),
                status: slot(footer_px),
                ..FontPrefs::default()
            };
            let mut dc = RasterCtx::new(&mut gfx, font, s).with_fonts(prefs);
            dc.fill_rect(Rect::new(0, 0, wi, hi), th.panel_bg);
            dc.select_font(FontSlot::Base, false);
            let tun = self.tuning;
            let pad = (tun.pad * s).round() as i32;
            let row_h = dc.text_height() + (tun.row_extra * s).round() as i32;
            self.row_h = row_h;
            self.view_w = wi;
            // 헤더(고정 · 스크롤과 무관)
            let mut y = pad;
            let hdr = self.fmt.header();
            if let Some(hdr) = &hdr {
                for line in hdr.lines() {
                    dc.text(pad, y, Rect::new(0, 0, wi, hi), line, th.text_dim);
                    y += row_h;
                }
                dc.fill_rect(Rect::new(0, y - 1, wi, 1), th.border);
                y += 2;
            }
            self.header_h = y;
            // 푸터(스위치 · 위치 표시) 한 줄은 본문에서 뺀다 — 높이는 푸터 글꼴 기준.
            dc.set_fonts(footer_prefs);
            let footer_row_h = dc.text_height() + (tun.row_extra * s).round() as i32;
            dc.set_fonts(prefs);
            dc.select_font(FontSlot::Base, false);
            self.view_h = hi - footer_row_h - pad;
            let avail_w = wi - pad * 2;
            self.ensure_layout(&mut dc, font_px, avail_w);
            // 가로 폭에 여백을 더해 마지막 글자가 잘리지 않게.
            if !self.wrap {
                self.content_w += pad * 2;
            }
            let content_h = self.content_h();
            let max = (content_h - self.view_h).max(0);
            if std::mem::take(&mut self.jump) {
                self.scroll_y = if self.newest_first { 0 } else { max };
            }
            self.scroll_y = self.scroll_y.clamp(0, max);
            self.scroll_x = self.scroll_x.clamp(0, self.max_scroll_x());
            let body = Rect::new(0, self.header_h, wi, (self.view_h - self.header_h).max(0));
            let vy = self.view_y();
            let first_row = (vy / row_h) as usize;
            let sub = vy % row_h;
            let indent = dc.text_width("    ");
            // 첫 항목과 그 안의 행 오프셋.
            let (first, mut row_in) = if self.wrap {
                let i = match self.row_start.binary_search(&(first_row as u32)) {
                    Ok(i) => i.min(self.vis.len().saturating_sub(1)),
                    Err(i) => i.saturating_sub(1),
                };
                (
                    i,
                    first_row.saturating_sub(self.row_start.get(i).copied().unwrap_or(0) as usize),
                )
            } else {
                (first_row, 0usize)
            };
            // 끌기 히트 테스트(글꼴이 선택된 지금) → anchor/head.
            let mut widths: Vec<i32> = Vec::new();
            if let Some((hx, hy, new_anchor)) = self.drag_hit.take() {
                if let Some(p) = self.hit_text(&mut dc, hx, hy, row_h, pad, indent, &mut widths) {
                    if new_anchor {
                        self.sel_anchor = Some(p);
                    }
                    self.sel_head = Some(p);
                }
            }
            let sel = self.selection();
            // 한 행 조각의 선택 배경 — 조각 [st, en) 과 선택 [lo, hi) 의 겹침만.
            let sel_bg = |dc: &mut dyn DrawCtx,
                          widths: &mut Vec<i32>,
                          di: usize,
                          st: usize,
                          seg: &str,
                          seg_len: usize,
                          x: i32,
                          yy: i32| {
                let Some(((a_di, a_ch), (b_di, b_ch))) = sel else {
                    return;
                };
                if di < a_di || di > b_di {
                    return;
                }
                let lo = if di == a_di { a_ch } else { 0 }.max(st);
                let hi = if di == b_di { b_ch } else { usize::MAX }.min(st + seg_len);
                if lo >= hi {
                    return;
                }
                dc.text_prefix_widths(seg, widths);
                let (wl, wh) = (widths[lo - st], widths[hi - st]);
                dc.fill_rect(Rect::new(x + wl, yy, wh - wl, row_h), th.sel_bg);
            };
            let mut yy = body.y - sub;
            let mut last = first;
            let x0 = pad - self.scroll_x;
            'outer: for i in first..self.vis.len() {
                if yy >= body.bottom() {
                    break;
                }
                let bi = self.disp(i);
                let Some(e) = self.buf.get(bi) else { break };
                last = i + 1;
                let color = match e.kind {
                    LogKind::Error => th.danger,
                    LogKind::Done | LogKind::Connect => th.ok,
                    LogKind::Execute | LogKind::Fetch | LogKind::Output | LogKind::Commit => {
                        th.text
                    }
                    // ★ 라이브 모니터 줄(T-71 · 종류 토글 "live") = 강조색으로 구분.
                    LogKind::Live => th.accent,
                    _ => th.text_dim,
                };
                let Some(m) = self.meta.get(bi).and_then(|m| m.as_ref()) else {
                    break;
                };
                if m.breaks.is_empty() {
                    if row_in == 0 {
                        sel_bg(
                            &mut dc,
                            &mut widths,
                            i,
                            0,
                            &m.text,
                            m.text.chars().count(),
                            x0,
                            yy,
                        );
                        dc.text(x0, yy, body, &m.text, color);
                        yy += row_h;
                    }
                    row_in = 0;
                    continue;
                }
                let chars: Vec<char> = m.text.chars().collect();
                let mut starts = vec![0usize];
                starts.extend(m.breaks.iter().copied());
                for (r, &st) in starts.iter().enumerate() {
                    if r < row_in {
                        continue;
                    }
                    if yy >= body.bottom() {
                        break 'outer;
                    }
                    let en = starts.get(r + 1).copied().unwrap_or(chars.len());
                    let seg: String = chars[st..en].iter().collect();
                    let x = if r == 0 { pad } else { pad + indent };
                    sel_bg(&mut dc, &mut widths, i, st, &seg, en - st, x, yy);
                    dc.text(x, yy, body, &seg, color);
                    yy += row_h;
                }
                row_in = 0;
            }
            // 푸터: [줄바꿈 스위치]                "120–160 / 4,321 · raw" — 푸터 글꼴 크기로 교체(스위치 라벨 = Base).
            dc.set_fonts(footer_prefs);
            dc.select_font(FontSlot::Base, false);
            let fy = self.view_h;
            dc.fill_rect(Rect::new(0, fy, wi, hi - fy), th.panel_bg);
            dc.fill_rect(Rect::new(0, fy, wi, 1), th.border);
            let mut inv = Invalidations::default();
            let mut x = pad / 2;
            let sep_gap = pad;
            let track_w = (tun.switch_track_w * self.switch_mult * s).round() as i32;
            for (i, (sw, msg)) in [
                (&mut self.wrap_switch, Msg::LblLogSwWrap),
                (&mut self.newest_switch, Msg::LblLogSwSort),
                (&mut self.auto_switch, Msg::LblLogSwScroll),
                (&mut self.top_switch, Msg::LblLogSwTop),
                (&mut self.dev_switch, Msg::LblLogSwDev),
            ]
            .into_iter()
            .enumerate()
            {
                if i > 0 {
                    // 구분선(사용자 09-16: 설정 사이를 눈으로 가르게).
                    dc.fill_rect(
                        Rect::new(x + sep_gap / 2, fy + 4, 1, hi - fy - 8),
                        th.border,
                    );
                    x += sep_gap;
                }
                // 스위치 앞 3px 여백(사용자 09-16).
                x += (tun.switch_gap * s).round() as i32;
                sw.set_scale(s);
                // 트랙(배율) + 간격 + 라벨 폭 + 여백 — Switch는 폭을 스스로 재지 않는다.
                let w =
                    track_w + dc.text_width(t(msg)) + (tun.switch_label_extra * s).round() as i32;
                sw.set_bounds(Rect::new(x, fy + 2, w, footer_row_h + pad - 2), &mut inv);
                sw.paint(&mut dc, th);
                x += w;
            }
            let info = format!(
                "{}–{} / {} · {}",
                if self.vis.is_empty() { 0 } else { first + 1 },
                last,
                self.vis.len(),
                self.fmt.name()
            );
            let iw = dc.text_width(&info);
            let ity = dc.text_center_y(fy, hi - fy);
            dc.text(
                wi - iw - pad,
                ity,
                Rect::new(0, fy, wi, hi - fy),
                &info,
                th.text_dim,
            );
            // 오버레이 스크롤바(필요할 때만 · 호버 두껍게 · 세로 + 가로)
            let vp = Rect::new(0, self.header_h, wi, (self.view_h - self.header_h).max(0));
            self.bars.paint(
                &mut dc,
                th,
                vp,
                self.content_w.max(vp.w),
                (content_h - self.header_h).max(vp.h),
                self.scroll_x,
                self.view_y(),
                s,
            );
            // 스위치 툴팁(600ms 머문 뒤 · 푸터 위쪽에 — 아래는 창 밖).
            if self.tooltip_due() {
                if let Some((i, _)) = self.sw_hover {
                    let (b, msg) = match i {
                        0 => (self.wrap_switch.bounds(), Msg::TipLogWrap),
                        1 => (self.newest_switch.bounds(), Msg::TipLogSort),
                        2 => (self.auto_switch.bounds(), Msg::TipLogScroll),
                        _ => (self.top_switch.bounds(), Msg::TipLogTop),
                    };
                    let text = t(msg);
                    // 앵커 = 스위치 사각형 그대로(공용 규칙이 "항목 위"로 · 종전 미리 올린 가짜 앵커 = 이중 올림 · 10-13).
                    let _ = fy;
                    draw_tooltip(&mut dc, th, b, wi, text, s);
                    self.tip_shown = true;
                }
            }
            // 우클릭 메뉴(맨 위 층).
            self.menu.paint(&mut dc, th);
        }
        let _ = buf.present();
        self.surface = Some(surface);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-90d(docs/39 §3-6 `log.max_lines`): 상한을 줄이면 버퍼·배치·표시 목록이 함께 앞에서 잘리고 · 그 뒤 push는 상한 안에서 돈다.
    #[test]
    fn selection_and_drag_survive_ring_eviction() {
        // ★ 11-12 회귀: 최대 줄 수에 찬 로그에 새 줄이 오면 선택·끌기가 지워졌다.
        let mut w = LogWin::new("raw");
        w.set_max_lines(100);
        for i in 0..100 {
            w.push(LogEntry::new(LogKind::Info, i.to_string()));
        }
        w.sel_anchor = Some((10, 1));
        w.sel_head = Some((12, 2));
        w.dragging = true;
        w.push(LogEntry::new(LogKind::Info, "new")); // 맨 앞 줄이 버려진다.
        assert!(w.dragging, "drag must continue");
        assert_eq!(w.sel_anchor, Some((9, 1)));
        assert_eq!(w.sel_head, Some((11, 2)));
        // 첫 줄에 걸린 선택은 0으로 눌린다.
        w.sel_anchor = Some((0, 3));
        w.push(LogEntry::new(LogKind::Info, "new2"));
        assert_eq!(w.sel_anchor, Some((0, 0)));
    }

    /// ★ T-54: 검색어 = 메시지 글이 맞는 줄만(낱말 전부 · 대소문자 무시) · 새 줄도 같은 판정 · 빈 글 = 끔 · 버퍼는 그대로.
    #[test]
    fn search_filters_visible_lines_by_message() {
        let mut w = LogWin::new("raw");
        for m in [
            "Connected to APPDB",
            "select 1 from dual",
            "ORA-00942: table missing",
            "Select 2",
        ] {
            w.push(LogEntry::new(LogKind::Info, m));
        }
        w.set_search("select");
        assert_eq!(w.visible_len(), 2);
        assert!(w.stat().contains("search=select visible=2"));
        w.push(LogEntry::new(LogKind::Info, "SELECT 3"));
        w.push(LogEntry::new(LogKind::Info, "commit"));
        assert_eq!(w.visible_len(), 3, "새 줄도 검색어로 거른다");
        w.set_search("select dual");
        assert_eq!(w.visible_len(), 1, "낱말 전부 포함");
        w.set_search("  ");
        assert_eq!(w.visible_len(), 6);
        assert!(w.stat().contains("search=- visible=6"));
        assert_eq!(w.buf.len(), 6);
    }

    #[test]
    fn max_lines_trims_buffer_meta_and_visible() {
        let mut w = LogWin::new("raw");
        assert_eq!(w.max_lines(), 10_000);
        for i in 0..8 {
            w.push(LogEntry::new(LogKind::Info, i.to_string()));
        }
        assert_eq!(w.visible_len(), 8);
        w.set_max_lines(3);
        assert_eq!(w.max_lines(), 3);
        assert_eq!(w.visible_len(), 3);
        assert_eq!(w.meta.len(), 3);
        assert_eq!(w.buf.get(0).map(|e| e.message.as_str()), Some("5"));
        w.push(LogEntry::new(LogKind::Info, "x"));
        assert_eq!(w.visible_len(), 3);
        assert_eq!(w.meta.len(), 3);
        assert_eq!(w.buf.get(2).map(|e| e.message.as_str()), Some("x"));
        w.set_max_lines(100);
        assert_eq!(w.visible_len(), 3, "늘리면 그대로");
    }
}
