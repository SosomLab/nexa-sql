//! 결과 탭 패널(T-93 · docs/43 §4 · D-71·D-73~75 · 사용자 09-16) — **편집기 탭 하나 ↔ 결과 탭 여러 개**.
//!
//! 구조 규칙(성능): 활성 결과 탭의 그리드는 호스트의 `App.grid`가 들고 있고, 이 패널의 그 자리는 **자리표시자**다
//! (`tabs[active].grid` = 빈 그리드). 탭을 바꾸면 호스트가 `mem::swap`으로 그리드를 맞바꾼다 → 그리기·이벤트는 언제나
//! 활성 그리드 하나만 만진다. 잠든 탭은 rows·폭 캐시만 쥐고 있다가 닫히면 즉시 drop.
//!
//! 탭 바 = 편집기 탭과 같은 nexa-ctl `TabBar`(단일 행 고정 · 넘치면 ◀ ▶ · 드래그 재정렬 · 핀). 표시는 설정
//! `grid.result_tabbar_single`(끔 = 2개 이상일 때만 · 켬 = 1개여도). 우클릭 메뉴 = 닫기 · 다른 탭 닫기 · 오른쪽 탭 닫기 · 고정/해제 ·
//! 맨 앞/뒤로 · 첫/마지막 탭 활성.

use crate::grid::Grid;
use nexa_ctl::controls::ctxmenu::{ContextMenu as CtxMenu, CtxItem};
use nexa_ctl::draw::DrawCtx;
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::{Control, InputEvent, Invalidations, TabAction, TabBar, Widget};
use nsql_i18n::{t, Msg};

/// 결과 탭 하나.
pub(crate) struct ResultTab {
    /// 전역 고유 id(워커 요청의 키 · 편집기 탭 id와 다른 공간).
    pub id: u64,
    pub title: String,
    pub pinned: bool,
    /// 프로그램이 건 고정(Output 자리표시 탭 = 자동 회수 제외) — 표식은 **사용자가 고정한 탭에만**(사용자 10-06 "직접 고정하지
    /// 않으면 이름만"). 사용자가 고정을 토글하면 이 깃발은 내려가고 `pinned`가 사용자 뜻이 된다.
    pub sys_pinned: bool,
    /// 사용자가 이름을 붙였으면 실행 결과로 제목을 덮지 않는다.
    pub named: bool,
    /// ★ **이 결과를 만든 실행 쿼리**(사용자 09-21) — 결과가 도착할 때 보관하고 우클릭 ▸ "실행 쿼리 복사"가 클립보드에 담는다.
    /// 제목을 번호(`결과N`)로 바꾼 뒤에는 탭만 봐서는 어느 문장의 결과인지 알 수 없다. 바인드·치환이 적용되기 전의 **편집기 원문**.
    pub sql: String,
    /// 잠든 그리드(활성 탭이면 자리표시자).
    pub grid: Grid,
    /// 생성 순서(자동 정리 = 가장 오래된 비고정 탭).
    pub seq: u64,
    /// ★ 한 문장이 결과를 둘 이상 냈을 때(REF CURSOR 여러 개 · 암묵 결과 · 다중 결과 집합)의 **딸린 탭**:
    /// `(실행을 시작한 탭 id, 몇 번째 추가 결과인가)` — 다시 실행하면 같은 자리를 재사용하고, 이번 실행에서 안 쓰인 것은 걷는다.
    pub child_of: Option<(u64, u32)>,
    /// ★ Output 자리표시 탭(09-30): 그리드 대신 패널의 `output` 버퍼를 보여 준다.
    pub is_output: bool,
}

/// 호스트가 처리할 패널 동작.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PanelAction {
    Activate(usize),
    Close(usize),
    CloseOthers(usize),
    CloseRight(usize),
    TogglePin(usize),
    MoveFirst(usize),
    MoveLast(usize),
    /// 이름 바꾸기(호스트가 입력 프롬프트를 연다).
    Rename(usize),
    /// 이 결과를 만든 실행 쿼리를 클립보드에(호스트가 담는다 — 패널은 클립보드를 모른다).
    CopySql(usize),
    /// 드래그 재정렬.
    Move {
        from: usize,
        to: usize,
    },
}

/// 결과 탭 우클릭 메뉴의 글 폭(논리 px · T-66 · 비노출 설정 `grid.result_menu_w`) — 패널이 편집기 탭마다 생기므로 프로세스
/// 한 값으로 둔다(`nexa_ctl::tokens::set_intent_ms`와 같은 방식 · 기동 때 한 번).
static MENU_W: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(200);

pub(crate) fn set_menu_w(px: i32) {
    MENU_W.store(px.max(1), std::sync::atomic::Ordering::Relaxed);
}

fn menu_w() -> f32 {
    MENU_W.load(std::sync::atomic::Ordering::Relaxed) as f32
}

pub(crate) struct ResultPanel {
    pub tabs: Vec<ResultTab>,
    pub active: usize,
    /// ★ 이 편집기 탭의 Output 버퍼(탭을 닫아도 남는다 · `app/output.rs`).
    pub output: Option<crate::output::OutputView>,
    bar: TabBar,
    menu: CtxMenu,
    /// 탭 바 영역(보이지 않으면 높이 0).
    bar_rect: Rect,
    scale: f32,
    /// 마지막으로 탭 바에 보낸 제목 목록(바뀔 때만 다시 보낸다).
    shown: Vec<String>,
    /// 마지막으로 탭바에 준 고정 표식(바뀔 때만 다시 준다).
    shown_pins: Vec<bool>,
    /// 우클릭한 탭(메뉴 항목 선택 때 대상).
    menu_tab: Option<usize>,
    /// 탭 수가 1↔2를 넘어 탭 바 표시가 바뀌었다(호스트 재배치 1회성).
    bar_changed: bool,
    /// 설정 `grid.result_tabbar_single = on`.
    always_bar: bool,
    /// 설정 `grid.result_tab_title = number`(기본).
    numbered: bool,
    /// 설정 `grid.result_tabs`(끄면 탭 1개만 · 바 없음).
    enabled: bool,
}

impl ResultPanel {
    pub(crate) fn new(first: ResultTab, enabled: bool, always_bar: bool) -> Self {
        let mut bar = TabBar::new();
        bar.set_multiline(false);
        bar.set_show_new(false);
        bar.set_close_last(true);
        ResultPanel {
            tabs: vec![first],
            active: 0,
            output: None,
            bar,
            menu: CtxMenu::new(),
            bar_rect: Rect::default(),
            scale: 1.0,
            shown: Vec::new(),
            shown_pins: Vec::new(),
            menu_tab: None,
            bar_changed: false,
            always_bar,
            enabled,
            numbered: true,
        }
        .with_first_numbered()
    }

    fn with_first_numbered(mut self) -> Self {
        self.number_if_default(0);
        self
    }

    /// 제목 규칙(설정 `grid.result_tab_title`): 참 = `결과1` `결과2` …(기본 · 사용자 09-21) · 거짓 = 테이블 이름/첫 낱말(종전).
    pub(crate) fn set_numbered(&mut self, on: bool) {
        self.numbered = on;
    }

    pub(crate) fn numbered(&self) -> bool {
        self.numbered
    }

    /// 다음 번호 제목 — **지금 있는 번호 제목의 가장 큰 수 + 1**(`결과3`·`결과6`이 있으면 `결과7` · 빈 번호를 메우지 않는다 —
    /// 닫은 탭의 번호가 다른 결과에 다시 붙으면 헷갈린다). 사용자가 같은 꼴로 직접 붙인 이름도 센다(겹치지 않게).
    pub(crate) fn next_numbered_title(&self) -> String {
        let max = self
            .tabs
            .iter()
            .filter_map(|t| numbered_index(&t.title))
            .max()
            .unwrap_or(0);
        nsql_i18n::tf(Msg::ResultTabN, &[&(max + 1).to_string()])
    }

    /// 번호 규칙일 때: 아직 기본 문구("결과")인 탭에 번호 제목을 준다(이름 붙인 탭 · 이미 번호가 있는 탭은 그대로).
    pub(crate) fn number_if_default(&mut self, i: usize) {
        if !self.numbered {
            return;
        }
        let Some(tab) = self.tabs.get(i) else { return };
        if tab.named || numbered_index(&tab.title).is_some() {
            return;
        }
        if tab.title == t(Msg::ResultTabDefault) || tab.title.is_empty() {
            let title = self.next_numbered_title();
            self.tabs[i].title = title;
        }
    }

    /// 결과가 도착한 탭의 제목을 번호 규칙으로 — 번호가 없으면(종전 규칙의 이름 · 기본 문구) 새 번호 · 있으면 그대로.
    pub(crate) fn ensure_numbered(&mut self, i: usize) {
        let Some(tab) = self.tabs.get(i) else { return };
        if tab.named || tab.pinned || numbered_index(&tab.title).is_some() {
            return;
        }
        let title = self.next_numbered_title();
        self.tabs[i].title = title;
    }

    /// 이름 바꾸기 — 빈 이름은 무시 · 붙인 이름은 실행 결과가 덮지 않는다(`named`).
    pub(crate) fn rename(&mut self, id: u64, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let Some(i) = self.index_of(id) else {
            return false;
        };
        self.tabs[i].title = name.to_string();
        self.tabs[i].named = true;
        self.sync_bar();
        true
    }

    pub(crate) fn set_options(&mut self, enabled: bool, always_bar: bool) {
        if self.enabled != enabled || self.always_bar != always_bar {
            self.bar_changed = true;
        }
        self.enabled = enabled;
        self.always_bar = always_bar;
    }

    /// 탭 바를 그릴 것인가(D-74).
    pub(crate) fn bar_visible(&self) -> bool {
        self.enabled && (self.always_bar || self.tabs.len() >= 2)
    }

    /// 탭 바 높이(물리 px · 보이지 않으면 0).
    pub(crate) fn bar_height(&self, scale: f32) -> i32 {
        if self.bar_visible() {
            (self.bar.preferred_height() as f32 * scale)
                .round()
                .max(1.0) as i32
        } else {
            0
        }
    }

    /// 배치 — 호스트가 결과 영역 전체를 주면 위에 탭 바(보일 때만).
    pub(crate) fn set_bounds(&mut self, area: Rect, scale: f32) -> Rect {
        self.scale = scale;
        self.bar.set_scale(scale);
        self.menu.set_scale(scale);
        let bh = self.bar_height(scale);
        let mut inv = Invalidations::default();
        self.bar_rect = Rect::new(area.x, area.y, area.w, bh);
        self.bar.set_bounds(self.bar_rect, &mut inv);
        self.bar_changed = false;
        Rect::new(area.x, area.y + bh, area.w, (area.h - bh).max(0))
    }

    /// 탭 수 변화로 바 표시가 바뀌었는가(1회성 · 호스트가 `layout`).
    pub(crate) fn take_bar_changed(&mut self) -> bool {
        std::mem::take(&mut self.bar_changed)
    }

    /// 탭 제목·활성·핀을 탭 바에 반영(바뀔 때만).
    pub(crate) fn sync_bar(&mut self) {
        let titles: Vec<String> = self.tabs.iter().map(|t| t.title.clone()).collect();
        // 고정 표식(탭바가 제목 뒤에 압정으로 그린다) = 사용자가 고정한 탭만.
        let pins: Vec<bool> = self
            .tabs
            .iter()
            .map(|t| t.pinned && !t.sys_pinned)
            .collect();
        let mut inv = Invalidations::default();
        if titles != self.shown || self.bar.active() != self.active || pins != self.shown_pins {
            self.shown = titles.clone();
            self.shown_pins = pins.clone();
            self.bar.set_tabs(titles, self.active, &mut inv);
            self.bar.set_pinned(pins, &mut inv);
        }
    }

    pub(crate) fn active_id(&self) -> u64 {
        self.tabs.get(self.active).map_or(0, |t| t.id)
    }

    /// Output 자리표시 탭의 자리(없으면 `None`).
    pub(crate) fn output_index(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.is_output)
    }

    /// 활성 탭이 Output인가.
    pub(crate) fn output_active(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.is_output)
    }

    /// 활성 탭이 Output이면 그 버퍼(읽기 · T-266 찾기 대상 판정).
    pub(crate) fn output_active_ref(&self) -> Option<&crate::output::OutputView> {
        if self.output_active() {
            self.output.as_ref()
        } else {
            None
        }
    }

    /// 활성 탭이 Output이면 그 버퍼(그리기·입력의 대상).
    pub(crate) fn output_active_mut(&mut self) -> Option<&mut crate::output::OutputView> {
        if self.output_active() {
            self.output.as_mut()
        } else {
            None
        }
    }

    pub(crate) fn output_paint_popup(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        if self.output_active() {
            if let Some(o) = self.output.as_ref() {
                o.paint_popup(dc, th);
            }
        }
    }

    /// 닫기 상자 표시 규칙(설정 `editor.tab_close_show` · 편집기 탭과 같이 · 09-28).
    pub(crate) fn set_close_always(&mut self, on: bool) {
        let mut inv = Invalidations::default();
        self.bar.set_close_always(on, &mut inv);
    }

    pub(crate) fn index_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// 우클릭 메뉴 닫기(풀다운과 배타 · 09-22).
    pub(crate) fn close_menu(&mut self) {
        self.menu.close();
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_open()
    }

    /// 열린 결과 탭 메뉴 영역(닫혀 있으면 빈 Rect).
    pub(crate) fn menu_bounds(&self) -> Rect {
        self.menu.bounds()
    }

    /// 탭 바·메뉴 이벤트. 소비했으면 `Some(동작 또는 None)` · 바 밖이면 `None`.
    pub(crate) fn route(&mut self, ev: &InputEvent, cursor: Point) -> Option<Option<PanelAction>> {
        if self.menu.is_open() {
            // ★ 바깥 클릭은 닫고 **통과**(사용자 09-22 — `on_event`는 바깥 클릭도 소비로 보고하므로 먼저 잰다).
            let outside = self.menu.is_outside_click(ev);
            let consumed = self.menu.on_event(ev) && !outside;
            if let Some(id) = self.menu.take_picked() {
                let i = self.menu_tab.take().unwrap_or(self.active);
                let act = match id.as_str() {
                    "rename" => Some(PanelAction::Rename(i)),
                    "copy_sql" => Some(PanelAction::CopySql(i)),
                    "close" => Some(PanelAction::Close(i)),
                    "close_others" => Some(PanelAction::CloseOthers(i)),
                    "close_right" => Some(PanelAction::CloseRight(i)),
                    "pin" => Some(PanelAction::TogglePin(i)),
                    "first" => Some(PanelAction::MoveFirst(i)),
                    "last" => Some(PanelAction::MoveLast(i)),
                    "go_first" => Some(PanelAction::Activate(0)),
                    "go_last" => Some(PanelAction::Activate(self.tabs.len().saturating_sub(1))),
                    _ => None,
                };
                return Some(act);
            }
            if consumed
                || !matches!(
                    ev,
                    InputEvent::MouseDown { .. } | InputEvent::RightDown { .. }
                )
            {
                return Some(None);
            }
            // 바깥 클릭 = 닫고 그 클릭을 그대로 진행(팝업 UX 규칙).
        }
        if !self.bar_visible() {
            return None;
        }
        let p = match *ev {
            InputEvent::MouseMove { x, y }
            | InputEvent::MouseDown { x, y, .. }
            | InputEvent::MouseUp { x, y }
            | InputEvent::RightDown { x, y } => Point { x, y },
            InputEvent::Wheel { .. } | InputEvent::HWheel { .. } => cursor,
            _ => return None,
        };
        if !self.bar_rect.contains(p) && self.bar.dragging().is_none() {
            return None;
        }
        let mut inv = Invalidations::default();
        self.bar.on_event(ev, &mut inv);
        let act = match self.bar.take_action() {
            Some(TabAction::Switch(i)) => Some(PanelAction::Activate(i)),
            Some(TabAction::Close(i)) => Some(PanelAction::Close(i)),
            Some(TabAction::Move { from, to }) => Some(PanelAction::Move { from, to }),
            Some(TabAction::Context(i)) => {
                self.open_menu(i, p);
                None
            }
            Some(TabAction::New | TabAction::Badge(_) | TabAction::BadgeContext(_)) | None => None,
        };
        Some(act)
    }

    /// 결과 탭의 rect(탭 줄이 보일 때만) — 이름 바꾸기 상자가 그 탭에 붙는다.
    pub(crate) fn tab_rect(&self, i: usize) -> Option<Rect> {
        self.bar_visible().then(|| self.bar.tab_rect(i)).flatten()
    }

    /// 자체 캡처용(기동 명령 `result.menu`): 활성 탭의 메뉴를 탭 줄 자리에 연다 — 결과 영역이 창 아래쪽이라 메뉴가 아래로
    /// 넘치는 자리다(잘림 확인 · 입력 주입 없음).
    pub(crate) fn open_menu_for_capture(&mut self) {
        let p = Point {
            x: self.bar_rect.x + (24.0 * self.scale) as i32,
            y: self.bar_rect.y + self.bar_rect.h / 2,
        };
        self.open_menu(self.active, p);
    }

    fn open_menu(&mut self, i: usize, p: Point) {
        self.menu_tab = Some(i);
        let pinned = self.tabs.get(i).is_some_and(|t| t.pinned);
        // 실행한 적이 없는 탭(쿼리 없음)은 복사 항목을 흐리게.
        let has_sql = self.tabs.get(i).is_some_and(|t| !t.sql.trim().is_empty());
        // Output 탭은 단일 개념(이름을 바꿔도 `Output`으로 돌아온다) → 이름 바꾸기 비활성(사용자 10-13).
        let is_output = self.tabs.get(i).is_some_and(|t| t.is_output);
        let items = vec![
            CtxItem::maybe("rename", t(Msg::MnResultRename), !is_output),
            CtxItem::maybe("copy_sql", t(Msg::MnResultCopySql), has_sql),
            CtxItem::Separator,
            CtxItem::item("close", t(Msg::MnResultCloseTab)),
            CtxItem::item("close_others", t(Msg::MnResultCloseOthers)),
            CtxItem::item("close_right", t(Msg::MnResultCloseRight)),
            CtxItem::Separator,
            CtxItem::item(
                "pin",
                t(if pinned {
                    Msg::MnResultUnpin
                } else {
                    Msg::MnResultPin
                }),
            ),
            CtxItem::Separator,
            CtxItem::item("first", t(Msg::MnResultMoveFirst)),
            CtxItem::item("last", t(Msg::MnResultMoveLast)),
            CtxItem::Separator,
            CtxItem::item("go_first", t(Msg::MnResultFirstTab)),
            CtxItem::item("go_last", t(Msg::MnResultLastTab)),
        ];
        // 창 크기를 모르는 자리 — 메뉴 부품이 그리는 시점에 표면 안으로 스스로 들어온다(nexa-ctl `place_popup` · 61 §2-2 팝업 규칙).
        let host = Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2);
        let text_w = (menu_w() * self.scale) as i32;
        crate::menu_icons::open_at(&mut self.menu, p.x, p.y, items, host, text_w, self.scale);
    }

    pub(crate) fn paint_bar(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        if self.bar_visible() {
            self.bar.paint(dc, th);
        }
    }

    /// 우클릭 메뉴(팝업 층 · 맨 마지막에).
    pub(crate) fn paint_popups(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        self.menu.paint(dc, th);
    }

    /// 탭 하나 추가(맨 뒤 · 활성으로 만들지는 않는다 — 호스트가 그리드 교환과 함께 활성화).
    pub(crate) fn push(&mut self, tab: ResultTab) -> usize {
        let was = self.bar_visible();
        self.tabs.push(tab);
        self.number_if_default(self.tabs.len() - 1);
        if self.bar_visible() != was {
            self.bar_changed = true;
        }
        self.tabs.len() - 1
    }

    /// ★ 딸린 결과 탭은 **부모(와 앞선 딸린 탭) 바로 뒤**에 끼운다 — `push`로 끝에 붙이면 Output 탭 뒤로 가서
    ///   `결과1 | Output | 결과2`가 됐다(협업 V1 bin94 관찰 (b) · 10-08). 부모가 없으면 끝에.
    pub(crate) fn insert_child(&mut self, parent: u64, tab: ResultTab) -> usize {
        let at = match self.index_of(parent) {
            Some(pi) => {
                let mut at = pi + 1;
                while self
                    .tabs
                    .get(at)
                    .is_some_and(|t| t.child_of.is_some_and(|(p, _)| p == parent))
                {
                    at += 1;
                }
                at
            }
            None => self.tabs.len(),
        };
        self.insert_at(at, tab)
    }

    /// 자리 지정 추가(활성 인덱스 보정 · 번호 규칙 적용 · 막대 변화 신호).
    pub(crate) fn insert_at(&mut self, at: usize, tab: ResultTab) -> usize {
        let at = at.min(self.tabs.len());
        if at == self.tabs.len() {
            return self.push(tab);
        }
        let was = self.bar_visible();
        self.tabs.insert(at, tab);
        if at <= self.active {
            self.active += 1;
        }
        self.number_if_default(at);
        if self.bar_visible() != was {
            self.bar_changed = true;
        }
        at
    }

    /// 탭 제거(활성 탭이면 호스트가 먼저 그리드를 돌려놓고 부른다) — 남은 탭이 없으면 `None`.
    pub(crate) fn remove(&mut self, i: usize) -> Option<ResultTab> {
        if i >= self.tabs.len() {
            return None;
        }
        let was = self.bar_visible();
        let tab = self.tabs.remove(i);
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len().saturating_sub(1);
        } else if i < self.active {
            self.active -= 1;
        }
        if self.bar_visible() != was {
            self.bar_changed = true;
        }
        Some(tab)
    }

    /// ★ Output을 보던 중 실행의 대상(㉘ 10-01) = **가장 최근의 뿌리 결과 탭**(딸린 탭 제외) — 딸린 탭(`결과2`)을 부모로 삼으면
    ///   같은 문장의 둘째 결과가 `결과3`으로 늘어나고 옛 `결과1`이 남는다(협업 V1 bin95 관찰 · 10-08). 뿌리가 없으면 최근 비Output 탭.
    pub(crate) fn latest_root_tab(&self) -> Option<u64> {
        let pick = |root_only: bool| {
            self.tabs
                .iter()
                .filter(|t| !t.is_output && (!root_only || t.child_of.is_none()))
                .max_by_key(|t| t.seq)
                .map(|t| t.id)
        };
        pick(true).or_else(|| pick(false))
    }

    /// 자동 정리 후보 = 가장 오래된 **비고정·비활성** 탭(D-75 `grid.result_tab_evict`).
    pub(crate) fn evict_candidate(&self) -> Option<usize> {
        self.tabs
            .iter()
            .enumerate()
            // 미적용 편집이 있는 탭은 걷지 않는다(T-507 · 묻지 않고 사라지면 편집을 잃는다).
            .filter(|(i, t)| !t.pinned && *i != self.active && !t.grid.edit_dirty())
            .min_by_key(|(_, t)| t.seq)
            .map(|(i, _)| i)
    }

    /// 딸린 결과(커서 변수 · 같은 문장의 둘째 결과 집합)의 제목 — **번호 규칙이면 제안 이름을 쓰지 않고 늘 `결과N`**(사용자 10-08
    /// "결과가 둘이면 결과1 · 결과2 · Oracle RETURN 변수 이름도 같은 방식" — 종전 = 변수 이름 · `결과1 (2)`) · 종전 규칙이면 제안
    /// 이름에 겹침 접미 · 이름 붙인·고정한 탭은 그대로.
    pub(crate) fn title_extra(&mut self, i: usize, suggested: &str) {
        let Some(tab) = self.tabs.get(i) else { return };
        if tab.named || tab.pinned {
            return;
        }
        if self.numbered {
            self.ensure_numbered(i);
        } else {
            let title = self.unique_title(suggested, i);
            self.tabs[i].title = title;
        }
    }

    /// 제목 자동 부여(같은 이름이면 ` 2` `3`… 접미) — **`except` 탭에 딸린 탭(`결과 (2)`)은 겹침으로 세지 않는다**(종전 규칙에서
    /// 재실행마다 부모가 `EXEC 2` · 딸린 탭이 `EXEC 2 (2)`로 밀리던 결함 · 협업 V1 bin94 관찰 (a) · 10-08).
    pub(crate) fn unique_title(&self, base: &str, except: usize) -> String {
        let me = self.tabs.get(except).map(|t| t.id);
        let n = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                *i != except
                    && !t.child_of.is_some_and(|(p, _)| Some(p) == me)
                    && (t.title == base || t.title.starts_with(&format!("{base} ")))
            })
            .count();
        if n == 0 {
            base.to_string()
        } else {
            format!("{base} {}", n + 1)
        }
    }
}

/// 번호 제목(`결과7` · `Result 7`)의 번호 — 지금 언어의 틀과 **다른 언어의 틀** 둘 다 읽는다(언어를 바꾼 뒤에도 번호가 이어지게).
pub(crate) fn numbered_index(title: &str) -> Option<u32> {
    let title = title.trim();
    for lang in nsql_i18n::Lang::ALL {
        let Some((pre, post)) = nsql_i18n::tr(lang, Msg::ResultTabN).split_once("{0}") else {
            continue;
        };
        if let Some(mid) = title
            .strip_prefix(pre)
            .and_then(|rest| rest.strip_suffix(post))
        {
            let mid = mid.trim();
            if !mid.is_empty() && mid.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(n) = mid.parse::<u32>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

/// 실행문에서 탭 제목 후보 — 테이블 이름 → 첫 단어(대문자) → 기본 문구.
pub(crate) fn title_from_sql(table: Option<&str>, sql: &str) -> String {
    if let Some(t) = table.filter(|s| !s.trim().is_empty()) {
        return t.trim().trim_matches('"').to_string();
    }
    let word = sql
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .find(|w| !w.is_empty())
        .map(|w| w.to_ascii_uppercase())
        .unwrap_or_default();
    if word.is_empty() {
        t(Msg::ResultTabDefault).to_string()
    } else {
        word
    }
}

/// ★ 결과 셋이 왔을 때 Output 탭에서 결과 탭으로 옮길까(10-01 ㉘ · 순수): Output을 보던 중이고 `output.activate`가 `always`가 아닐 때.
///   `always` = 사용자가 메시지를 늘 앞에 두겠다는 뜻이라 결과가 와도 그대로(메시지가 오면 다시 Output으로 가므로 깜빡이지 않게).
pub(crate) fn switch_to_result(output_active: bool, activate_policy: &str) -> bool {
    output_active && activate_policy != "always"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64, seq: u64, pinned: bool) -> ResultTab {
        ResultTab {
            id,
            title: format!("T{id}"),
            pinned,
            sys_pinned: false,
            named: false,
            sql: String::new(),
            grid: Grid::default(),
            seq,
            child_of: None,
            is_output: false,
        }
    }

    #[test]
    fn bar_visibility_follows_tab_count_and_setting() {
        let mut p = ResultPanel::new(tab(1, 1, false), true, false);
        assert!(!p.bar_visible(), "탭 1개 = auto에서 숨김");
        p.push(tab(2, 2, false));
        assert!(p.bar_visible());
        assert!(p.take_bar_changed(), "1→2에서 재배치 신호");
        assert!(!p.take_bar_changed(), "1회성");
        p.set_options(true, true);
        p.remove(1);
        assert!(p.bar_visible(), "always면 1개여도 표시");
        p.set_options(false, true);
        assert!(!p.bar_visible(), "끄면 표시 없음");
    }

    #[test]
    fn remove_keeps_active_sane_and_evicts_oldest_unpinned() {
        let mut p = ResultPanel::new(tab(1, 1, false), true, false);
        p.push(tab(2, 2, true));
        p.push(tab(3, 3, false));
        p.active = 2;
        assert_eq!(p.evict_candidate(), Some(0), "가장 오래된 비고정·비활성");
        p.remove(0);
        assert_eq!(p.active, 1, "앞 탭이 빠지면 활성 인덱스가 당겨진다");
        p.remove(1);
        assert_eq!(p.active, 0, "활성 탭 제거 = 마지막 남은 탭");
        assert_eq!(p.tabs.len(), 1);
        assert_eq!(p.evict_candidate(), None, "고정·활성뿐이면 없음");
    }

    fn tab_default(id: u64) -> ResultTab {
        ResultTab {
            title: t(Msg::ResultTabDefault).to_string(),
            ..tab(id, id, false)
        }
    }

    fn panel_of(id: u64) -> ResultPanel {
        ResultPanel::new(tab_default(id), true, false)
    }

    /// 실행 쿼리 복사(사용자 09-21): 쿼리가 있는 탭만 메뉴 항목이 켜지고 · 고르면 `CopySql(그 탭)`이 나온다(클립보드는 호스트 몫 —
    /// 테스트는 클립보드를 건드리지 않는다).
    #[test]
    fn copy_sql_menu_item_follows_the_tab() {
        let mut p = panel_of(1);
        p.push(tab_default(2));
        p.tabs[1].sql = "select * from emp".into();
        let enabled = |p: &mut ResultPanel, i: usize| {
            p.open_menu(i, Point { x: 5, y: 5 });
            let on = p.menu.items_for_test().iter().any(
                |it| matches!(it, CtxItem::Item { id, enabled: true, .. } if id == "copy_sql"),
            );
            p.menu.close();
            on
        };
        assert!(!enabled(&mut p, 0), "실행한 적 없는 탭 = 흐림");
        assert!(enabled(&mut p, 1));
    }

    /// 번호 제목(사용자 09-21): 새 탭 = 가장 큰 번호 + 1(`결과3`·`결과6` → `결과7` · 빈 번호를 메우지 않는다) · 두 언어의 틀 ·
    /// 이름 붙인 탭은 그대로 · 같은 꼴로 직접 붙인 이름도 센다 · 이름 바꾸기 = `named`(빈 이름 무시).
    #[test]
    fn numbered_titles_and_rename() {
        assert_eq!(numbered_index("결과7"), Some(7));
        assert_eq!(numbered_index("Result 12"), Some(12));
        assert_eq!(numbered_index("결과"), None);
        assert_eq!(numbered_index("결과 x"), None);
        assert_eq!(numbered_index("EMP 2"), None);
        let mut p = panel_of(1);
        assert_eq!(numbered_index(&p.tabs[0].title), Some(1), "첫 탭 = 1번");
        for _ in 0..5 {
            p.push(tab_default(99));
        }
        let nums: Vec<u32> = p
            .tabs
            .iter()
            .filter_map(|t| numbered_index(&t.title))
            .collect();
        assert_eq!(nums, vec![1, 2, 3, 4, 5, 6]);
        // 3번·6번만 남긴다 → 다음은 7번.
        p.tabs
            .retain(|t| matches!(numbered_index(&t.title), Some(3 | 6)));
        let i = p.push(tab_default(100));
        assert_eq!(numbered_index(&p.tabs[i].title), Some(7));
        // 이름 바꾸기.
        let id = p.tabs[i].id;
        assert!(!p.rename(id, "   "));
        assert!(p.rename(id, " 월말 집계 "));
        assert_eq!(
            (p.tabs[i].title.as_str(), p.tabs[i].named),
            ("월말 집계", true)
        );
        p.ensure_numbered(i);
        assert_eq!(p.tabs[i].title, "월말 집계", "붙인 이름은 덮지 않는다");
        // 종전 규칙(테이블 이름)이면 번호를 붙이지 않는다.
        p.set_numbered(false);
        let j = p.push(tab_default(101));
        assert_eq!(numbered_index(&p.tabs[j].title), None);
    }

    #[test]
    fn titles_from_sql_and_unique_suffix() {
        assert_eq!(
            title_from_sql(Some("DMS_I002040"), "select * from x"),
            "DMS_I002040"
        );
        assert_eq!(title_from_sql(None, "  select 1"), "SELECT");
        let mut p = ResultPanel::new(tab(1, 1, false), true, false);
        p.tabs[0].title = "EMP".into();
        p.push(tab(2, 2, false));
        assert_eq!(p.unique_title("EMP", 1), "EMP 2");
        assert_eq!(p.unique_title("DEPT", 1), "DEPT");
    }

    /// 딸린 결과 제목(사용자 10-08): 번호 규칙 = 커서 변수 이름·`(2)` 대신 `결과N` · 종전 규칙 = 제안 이름 + 겹침 접미 ·
    /// 이름 붙인 탭은 그대로.
    #[test]
    fn extra_result_titles_follow_numbering() {
        let mut p = panel_of(1);
        let i = p.push(tab_default(2));
        p.tabs[i].title = t(Msg::ResultTabDefault).to_string();
        p.title_extra(i, "RET");
        assert_eq!(
            numbered_index(&p.tabs[i].title),
            Some(2),
            "커서 변수 이름 대신 번호"
        );
        let j = p.push(tab_default(3));
        p.tabs[j].title = t(Msg::ResultTabDefault).to_string();
        p.title_extra(j, "결과1 (2)");
        assert_eq!(
            numbered_index(&p.tabs[j].title),
            Some(3),
            "`결과1 (2)` 대신 번호"
        );
        p.title_extra(j, "RET");
        assert_eq!(
            numbered_index(&p.tabs[j].title),
            Some(3),
            "이미 번호가 있으면 그대로"
        );
        let id = p.tabs[j].id;
        assert!(p.rename(id, "커서"));
        p.title_extra(j, "RET");
        assert_eq!(p.tabs[j].title, "커서", "이름 붙인 탭은 그대로");
        // 종전 규칙(테이블 이름): 제안 이름 + 겹침 접미.
        p.set_numbered(false);
        let k = p.push(tab_default(4));
        p.title_extra(k, "RET");
        assert_eq!(p.tabs[k].title, "RET");
        let l = p.push(tab_default(5));
        p.title_extra(l, "RET");
        assert_eq!(p.tabs[l].title, "RET 2");
    }

    /// 협업 V1 bin94 관찰 둘(10-08): (a) table 규칙 재실행 = 부모가 제 딸린 탭(`EXEC (2)`)을 겹침으로 세어 `EXEC 2`로 밀리지 않는다 ·
    /// (b) 딸린 탭은 Output 탭 뒤가 아니라 부모 바로 뒤(앞선 딸린 탭 다음) · 활성 인덱스 보정.
    #[test]
    fn child_tabs_sit_after_parent_and_do_not_bump_parent_title() {
        let mut p = ResultPanel::new(tab(1, 1, false), true, false);
        p.set_numbered(false);
        p.tabs[0].title = "EXEC".into();
        let mut out = tab(9, 9, true);
        out.is_output = true;
        out.named = true;
        out.title = "Output".into();
        p.push(out);
        p.active = 1;
        let mut c0 = tab(2, 2, false);
        c0.child_of = Some((1, 0));
        let i0 = p.insert_child(1, c0);
        assert_eq!(i0, 1, "첫 딸린 탭 = 부모 바로 뒤");
        assert_eq!(p.active, 2, "Output이 활성이었으면 인덱스가 밀린다");
        p.tabs[i0].title = p.unique_title("EXEC (2)", i0);
        assert_eq!(p.tabs[i0].title, "EXEC (2)");
        let mut c1 = tab(3, 3, false);
        c1.child_of = Some((1, 1));
        let i1 = p.insert_child(1, c1);
        assert_eq!(i1, 2, "둘째 딸린 탭 = 첫 딸린 탭 다음");
        let order: Vec<u64> = p.tabs.iter().map(|t| t.id).collect();
        assert_eq!(order, vec![1, 2, 3, 9], "Output은 늘 뒤");
        // 재실행: 부모 제목을 다시 매겨도 딸린 탭은 겹침이 아니다.
        assert_eq!(p.unique_title("EXEC", 0), "EXEC");
        // 남의 탭이 같은 이름이면 그때는 접미.
        p.push(tab(4, 4, false));
        p.tabs[4].title = "EXEC".into();
        assert_eq!(p.unique_title("EXEC", 0), "EXEC 2");
        // 부모가 없으면 끝에.
        let mut orphan = tab(5, 5, false);
        orphan.child_of = Some((77, 0));
        assert_eq!(p.insert_child(77, orphan), 5);
    }

    /// Output 보던 중 실행 대상 = 최근 **뿌리** 탭(딸린 탭 아님 · Output 아님) · 뿌리가 없으면 최근 비Output.
    #[test]
    fn output_run_target_is_latest_root_tab() {
        let mut p = ResultPanel::new(tab(1, 1, false), true, false);
        let mut c = tab(2, 2, false);
        c.child_of = Some((1, 0));
        p.insert_child(1, c);
        let mut out = tab(9, 9, true);
        out.is_output = true;
        p.push(out);
        assert_eq!(
            p.latest_root_tab(),
            Some(1),
            "딸린 탭(2)·Output(9)보다 뿌리 1"
        );
        p.push(tab(3, 3, false));
        assert_eq!(p.latest_root_tab(), Some(3), "새 뿌리가 더 최근");
        p.tabs.retain(|t| t.id == 2 || t.id == 9);
        assert_eq!(p.latest_root_tab(), Some(2), "뿌리가 없으면 최근 비Output");
        p.tabs.retain(|t| t.id == 9);
        assert_eq!(p.latest_root_tab(), None);
    }

    /// ㉘ Output에서 결과 탭으로: Output 활성 × 정책(MC/DC — 조건 둘).
    #[test]
    fn switch_to_result_rules() {
        assert!(super::switch_to_result(true, "no_results"));
        assert!(super::switch_to_result(true, "never"));
        assert!(!super::switch_to_result(true, "always"));
        assert!(!super::switch_to_result(false, "no_results"));
    }
}
