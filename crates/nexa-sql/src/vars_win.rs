//! **변수 창**(docs/63 V2 · 사용자 09-21) — 지금 편집기 탭이 보는 변수 표(탭 층 + 연결 공유 층)를 보고 고치는 모덜리스 창.
//! PL/SQL Developer의 변수 격자 · SQL Workbench/J의 `WbVarList`(편집 가능한 목록)에 해당한다.
//!
//! - 표: 이름 · 타입 · 값 · 층(tab/shared). 이번 실행에서 **바뀐 줄은 강조**(바뀐 값이 눈에 들어오게) · 비밀 값은 `******`.
//! - 줄을 고르면 아래 입력란에 값이 들어온다 → **Set**(Enter) = 값 넣기(빈 칸·`NULL` = NULL · 수 · `'글'` · 그 밖 = 글 그대로) ·
//!   **NULL** · **Share/Local**(연결 공유 층으로 올리기/내리기 · D-135) · **Delete** · **Script**(실행 가능한 스크립트로 새 편집기 탭에).
//! - 입력란에 `이름 = 값`을 쓰면 **새 변수**를 만든다.
//!
//! 데이터는 호스트가 갖고(`App.tab_vars` · `Sess.shared_vars`) 창은 그릴 때 받은 줄만 본다. 다시 그리기는 변수 사건·탭 전환·
//! 이 창의 입력이 있을 때만(매 프레임 0 · docs/63 §4).

use crate::listhead::{ListHead, Routed, SortVal};
use nexa_ctl::controls::ctxmenu::{ContextMenu, CtxItem};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::{FontPrefs, IconImage, Theme};
use nexa_ctl::{Button, Control, InputEvent, Invalidations, Key as CtlKey, TextBox, Widget};
use nexa_gfx::{Font, Surface};
use nsql_i18n::{t, Msg};
use std::rc::Rc;
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// 표의 한 줄(호스트가 만든다).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VarRow {
    pub name: String,
    pub ty: String,
    /// 보여 줄 값(비밀이면 가린 글).
    pub value: String,
    /// 입력란에 넣을 값(비밀이면 빈 글).
    pub edit: String,
    /// 사는 층(tab · shared · global · profile).
    pub layer: nsql_script::Layer,
    pub changed: bool,
    /// ★ 앞 층에 같은 이름이 있어 **가려진** 줄(글로벌·공유) — 흐리게 그린다(사용자 10-07 "같은 이름의 글로벌·탭을 함께 · 글로벌은 흐릿하게").
    pub shadowed: bool,
    /// ★ D-355: 사용 시 모드에서 의존이 바뀐 뒤 재계산 전 — 값 칸 흐리게 + `⟳`(수식은 Formula 열).
    pub stale: bool,
    /// ★ 수식(사용 시 모드 · `:A + 10`) — 없으면 빈 글(Formula 열 · 사용자 10-25).
    pub formula: String,
    /// ★ 비밀 변수(이름 규칙 `vars.secret_names` 또는 `ACCEPT … HIDE` · 11-11): 값 열에 👁 버튼을 둔다.
    pub secret: bool,
    /// 👁를 누르고 있는 동안 보일 원문(설정 `vars.reveal_secret`이 켜져 있을 때만 · 메모리에만 · `Debug`에는 안 찍힘).
    pub reveal: Option<Hidden>,
}

/// 원문을 담되 `{:?}`에는 `<hidden>`으로만 찍히는 상자(로그·덤프로 새지 않게).
#[derive(Clone, PartialEq)]
pub(crate) struct Hidden(pub String);

impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

pub(crate) enum VarsWinAction {
    None,
    Paint,
    /// 값 넣기(이름, 친 글) — 없는 이름이면 새 변수.
    Set(String, String),
    SetNull(String),
    /// 층 바꾸기(이름, 공유로 올리는가).
    /// 층 옮기기(탭 → 공유 → 글로벌 → 탭 순환 버튼 · docs/63 §11).
    Layer(String, nsql_script::Layer),
    Delete(String),
    Script,
    /// ★ D-355: ⟳ = stale 수식 지금 재계산(호스트가 러너 `refresh_stale_vars`로).
    Refresh,
    /// ★ T-420: 암묵(auto) 변수의 타입을 지금 값에서 추론해 고정(선언 변수로).
    FixType(String),
    /// ★ 우클릭 메뉴 복사(사용자 11-13): 글 그대로 클립보드로(호스트가 실패를 상태줄에 알린다).
    Copy(String),
    /// 우클릭 "스크립트로 복사"(이름) — 호스트가 변수 상태에서 `VAR`/`EXEC` 줄을 만든다(`vars_to_script` · 비밀 생략 규칙 그대로).
    CopyScript(String),
}

/// 행의 열 글(그리기 · 값 필터 · 정렬 · 행 복사가 같은 글을 쓴다 · 값 = 보여 주는 글 = 비밀이면 가린 글).
fn row_cell(r: &VarRow, col: usize) -> String {
    match col {
        // 바인드 = `:이름` · 치환 변수 = `&이름` 그대로(139차 win V1 ④ `:&X` 표기 정리).
        0 if r.name.starts_with('&') => r.name.clone(),
        0 => format!(":{}", r.name),
        1 => r.ty.clone(),
        2 => r.value.clone(),
        3 => r.formula.clone(),
        _ => r.layer.word().to_string(),
    }
}

/// 열(폭 0 = 남는 폭을 나눠 쓰는 유동 열 · Value 60 % · Formula 40 % · 각 최소 폭) — ★ Formula(사용자 10-25) = 사용 시 모드 수식(D-355 · `:A + 10`) ·
/// 값 칸에 섞지 않고 따로 보인다. 고정 폭을 늘리면 기본 창 폭(640)에서 Layer가 잘린다(V1 10-25) → Formula는 유동.
const COLS: [(Msg, i32); 5] = [
    (Msg::VarsColName, 170),
    (Msg::VarsColType, 100),
    (Msg::VarsColValue, 0),
    (Msg::VarsColFormula, 0),
    (Msg::VarsColLayer, 70),
];
/// 유동 열 최소 폭(논리 px) — 값 · 수식.
const FLEX_MIN: [f32; 2] = [120.0, 90.0];

pub(crate) struct VarsWin {
    window: Option<Rc<Window>>,
    surface: Option<crate::present::Presenter>,
    scale: f32,
    cursor: (i32, i32),
    shift: bool,
    primary: bool,
    edit: TextBox,
    set_btn: Button,
    null_btn: Button,
    share_btn: Button,
    del_btn: Button,
    script_btn: Button,
    refresh_btn: Button,
    /// ★ T-420 타입 고정(선택 행이 auto일 때만 활성).
    fix_btn: Button,
    /// 마지막 페인트의 줄(히트 테스트·선택) · 고른 이름.
    rows: Vec<VarRow>,
    /// ★ 👁를 누르고 있는 행(원문 표시 중 · 놓거나 포커스를 잃거나 다른 행으로 옮기면 None · 11-11).
    peek: Option<usize>,
    /// 마지막 그리기의 값 열 안 👁 x 범위(히트 테스트).
    eye_x: (i32, i32),
    selected: Option<String>,
    hover: Option<usize>,
    scroll: i32,
    row_h: i32,
    table: Rect,
    title_ctx: String,
    /// 지금 보이는 표의 주인 탭(제목이 같은 탭끼리 옮겨도 갈아 그리게 · 11-14).
    ctx_tab: u64,
    /// ★ 행 우클릭 메뉴(복사 · 11-13) · 그 행의 이름.
    menu: ContextMenu,
    menu_row: Option<String>,
    /// ★ 머리 줄 정렬·값 필터(공용 부품 · 11-13) · 보이는 줄 → `rows` 자리(필터·정렬 뒤 · `hover`는 보이는 줄 번호).
    head: ListHead,
    view: Vec<usize>,
    /// ★ 읽기 전용 모드(사용자 12-25 "이미 있는 variables를 읽기 전용으로") = 결과 탭의 **로컬 변수** 창: 이름 · 타입 · 값 세 열만 ·
    ///   입력란·버튼 없음(아래는 안내 글) · 줄은 호스트가 그릴 때 결과 그리드에서 받는다 · 우클릭 = 복사만.
    read_only: bool,
    /// 읽기 전용 창이 지금 보이는 결과의 열쇠(결과가 바뀌면 호스트가 다시 그리게 · `sync_key`).
    shown_key: usize,
}

impl VarsWin {
    pub(crate) fn new() -> Self {
        VarsWin {
            window: None,
            surface: None,
            scale: 1.0,
            cursor: (0, 0),
            shift: false,
            primary: false,
            edit: TextBox::new(t(Msg::VarsEditHint)),
            set_btn: Button::new(t(Msg::BtnVarsSet)),
            null_btn: Button::new("NULL"),
            share_btn: Button::new(t(Msg::BtnVarsShare)),
            del_btn: Button::new(t(Msg::BtnDelete)),
            script_btn: Button::new(t(Msg::BtnVarsScript)),
            refresh_btn: Button::new(t(Msg::BtnVarsRefresh)),
            fix_btn: Button::new(t(Msg::BtnVarsFixType)),
            rows: Vec::new(),
            selected: None,
            hover: None,
            peek: None,
            eye_x: (0, 0),
            scroll: 0,
            row_h: 0,
            table: Rect::default(),
            title_ctx: String::new(),
            ctx_tab: 0,
            menu: ContextMenu::new(),
            menu_row: None,
            head: ListHead::default(),
            view: Vec::new(),
            read_only: false,
            shown_key: 0,
        }
    }

    /// 읽기 전용 창(결과 탭의 로컬 변수 · T-582).
    pub(crate) fn new_read_only() -> Self {
        VarsWin {
            read_only: true,
            ..Self::new()
        }
    }

    /// 이 창의 열(읽기 전용 = 이름 · 타입 · 값).
    fn cols(&self) -> &'static [(Msg, i32)] {
        if self.read_only {
            &COLS[..3]
        } else {
            &COLS
        }
    }

    /// 읽기 전용 창: 보이는 결과가 바뀌었는가(열려 있을 때만 · 바뀌었으면 선택·스크롤을 풀고 true = 호스트가 다시 그린다).
    pub(crate) fn sync_key(&mut self, key: usize) -> bool {
        if self.window.is_none() || self.shown_key == key {
            return false;
        }
        self.shown_key = key;
        self.selected = None;
        self.scroll = 0;
        true
    }

    /// 창 전체(팝업 배치의 host).
    fn win_rect(&self) -> Rect {
        self.window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or_default()
    }

    /// 보이는 줄 번호 → 줄.
    fn shown(&self, i: usize) -> Option<&VarRow> {
        self.view.get(i).and_then(|&ri| self.rows.get(ri))
    }

    /// 필터·정렬을 적용한 보이는 줄 목록을 다시 만든다.
    fn rebuild_view(&mut self) {
        let mut idx: Vec<usize> = (0..self.rows.len())
            .filter(|&i| self.head.passes(|c| row_cell(&self.rows[i], c)))
            .collect();
        idx = self
            .head
            .sort_rows(idx, |&i, c| SortVal::text(&row_cell(&self.rows[i], c)));
        self.view = idx;
    }

    /// 우클릭 메뉴에서 고른 항목 → 호스트 동작.
    fn menu_action(&self, id: &str, name: &str) -> VarsWinAction {
        let Some(r) = self.rows.iter().find(|r| r.name == name) else {
            return VarsWinAction::None;
        };
        match id {
            "copy_name" => VarsWinAction::Copy(row_cell(r, 0)),
            // 값 = 원문(잘림·⟳ 표시 없는 글) · 비밀 값은 메뉴에서 꺼져 있다.
            "copy_value" if !r.secret => VarsWinAction::Copy(r.edit.clone()),
            "copy_formula" => {
                VarsWinAction::Copy(r.formula.trim().trim_start_matches(":=").trim().to_string())
            }
            "copy_row" => VarsWinAction::Copy(
                (0..self.cols().len())
                    .map(|c| row_cell(r, c))
                    .collect::<Vec<_>>()
                    .join("\t"),
            ),
            // 치환 변수(`&이름`)는 DEFINE 한 줄 · 바인드는 호스트가 변수 상태에서 만든다.
            "copy_script" if r.name.starts_with('&') && !r.secret => VarsWinAction::Copy(format!(
                "DEFINE {} = {}",
                r.name.trim_start_matches('&'),
                r.edit
            )),
            "copy_script" => VarsWinAction::CopyScript(r.name.clone()),
            _ => VarsWinAction::None,
        }
    }

    pub(crate) fn open(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        near: Option<(i32, i32, u32)>,
        owner: Option<&Window>,
    ) {
        if let Some(w) = &self.window {
            crate::winfocus::focus(w);
            self.redraw();
            return;
        }
        // 창 열기 꼬리 = 공통 호스트(T-247 · winhost · 기억 자리 없음 · IME 허용).
        let Some(o) = crate::winhost::open_window(
            el,
            crate::winhost::OpenSpec {
                title: self.title(),
                theme,
                near,
                dy: 120,
                owner,
                memo: None,
                default_size: if self.read_only {
                    (520.0, 300.0)
                } else {
                    (640.0, 360.0)
                },
                ime: !self.read_only,
            },
        ) else {
            return;
        };
        self.scale = o.scale;
        self.surface = o.surface;
        self.window = Some(o.window);
        self.edit.set_focused(!self.read_only);
        self.redraw();
    }

    fn title(&self) -> String {
        let name = if self.read_only {
            t(nsql_i18n::area::RunVarsMsg::Title.msg())
        } else {
            t(Msg::MnVariables)
        };
        if self.title_ctx.is_empty() {
            format!("Nexa SQL - {name}")
        } else {
            format!("Nexa SQL - {name} [{}]", self.title_ctx)
        }
    }

    /// 제목의 탭 이름 · 탭 id(호스트가 탭 전환 때).
    /// ★ 탭이 바뀌었으면 **제목이 같아도** 다시 그린다(사용자 11-14: 이름이 같은 탭(`Script_2` 여럿)끼리 옮기면 제목 비교만으로는
    ///   바뀐 줄 몰라, 변수가 없는 탭으로 옮겨도 앞 탭의 목록이 남아 있었다).
    pub(crate) fn set_context(&mut self, ctx: &str, tab: u64) {
        if self.title_ctx != ctx || self.ctx_tab != tab {
            self.title_ctx = ctx.to_string();
            self.ctx_tab = tab;
            self.selected = None;
            self.scroll = 0;
            if let Some(w) = &self.window {
                crate::winfocus::set_title(w, &self.title());
            }
            self.redraw();
        }
    }

    pub(crate) fn close(&mut self) {
        self.surface = None;
        self.window = None;
        self.edit.set_focused(false);
        for b in self.buttons() {
            b.clear_transient();
        }
    }

    pub(crate) fn window(&self) -> Option<&Window> {
        self.window.as_deref()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    /// ★ 버튼 hover 페이드 틱(사용자 11-12 "변수 창 버튼에 hover 표시가 없다"): 버튼의 hover는 페이드 애니메이션이라 틱이
    /// 있어야 밝기가 바뀐다 — 이 창은 틱을 받지 않아 hover가 보이지 않았다. 바뀌었으면 true(호스트가 다시 그린다).
    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        if self.window.is_none() {
            return false;
        }
        let mut changed = false;
        for b in self.buttons() {
            changed |= b.tick(now_ms);
        }
        changed
    }

    /// hover 페이드가 도는 중(호스트가 다음 프레임을 예약).
    pub(crate) fn hover_animating(&mut self) -> bool {
        self.window.is_some() && self.buttons().iter().any(|b| b.is_animating())
    }

    pub(crate) fn is(&self, id: WindowId) -> bool {
        self.window.as_ref().is_some_and(|w| w.id() == id)
    }

    pub(crate) fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn buttons(&mut self) -> [&mut Button; 7] {
        [
            &mut self.set_btn,
            &mut self.null_btn,
            &mut self.share_btn,
            &mut self.fix_btn,
            &mut self.del_btn,
            &mut self.script_btn,
            &mut self.refresh_btn,
        ]
    }

    fn selected_row(&self) -> Option<&VarRow> {
        let name = self.selected.as_deref()?;
        self.rows.iter().find(|r| r.name.eq_ignore_ascii_case(name))
    }

    /// 입력란의 글 → (이름, 값): `이름 = 값`이면 그 이름 · 아니면 고른 줄의 이름.
    fn edit_target(&self) -> Option<(String, String)> {
        let text = self.edit.display_text();
        // ★ 수식(사용자 11-12 "변수 창에서 수식으로 지정"): `이름 := 수식`은 고른 줄이 있어도 그 이름의 수식 지정 — 값 앞에 `=`를
        //   붙여 호스트에 넘긴다(호스트가 `EXEC :이름 := 수식`으로 실행). 고른 줄에 `= 수식`만 쳐도 같다.
        if let Some((l, r)) = text.split_once(":=") {
            let name = l.trim().trim_start_matches(':');
            let ident = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#'))
                && !name.starts_with(|c: char| c.is_ascii_digit());
            if ident && !r.trim().is_empty() {
                return Some((name.to_string(), format!("={}", r.trim())));
            }
        }
        if let Some((l, r)) = text.split_once('=') {
            let name = l.trim().trim_start_matches(':');
            let ident = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#'))
                && !name.starts_with(|c: char| c.is_ascii_digit());
            // 고른 줄이 없을 때만 `이름 = 값`으로 읽는다(값에 `=`가 들어갈 수 있다).
            if ident && self.selected.is_none() {
                return Some((name.to_string(), r.trim().to_string()));
            }
        }
        self.selected.clone().map(|n| (n, text))
    }

    /// 보이는 줄 `i`를 고른다.
    fn select(&mut self, i: usize) {
        let Some((name, text)) = self.shown(i).map(|r| (r.name.clone(), r.edit.clone())) else {
            return;
        };
        self.selected = Some(name);
        if !self.read_only {
            self.edit.set_text(&text);
            self.edit.set_focused(true);
        }
    }

    pub(crate) fn handle(&mut self, ev: &WindowEvent) -> VarsWinAction {
        let mut inv = Invalidations::default();
        // ★ 머리 줄 값 목록 팝업이 먼저(11-13 · 바깥 클릭 = 닫고 통과).
        if self.head.is_open() && !matches!(ev, WindowEvent::RedrawRequested) {
            let r = self
                .head
                .route(ev, &mut self.cursor, self.shift, self.primary);
            self.scroll = 0;
            self.rebuild_view();
            self.redraw();
            if r == Routed::Consumed {
                return VarsWinAction::None;
            }
        }
        // ★ 행 우클릭 메뉴가 열려 있으면 모달(항목 선택·Esc = 닫기 · 바깥 클릭 = 닫고 그 클릭을 그대로 진행).
        if self.menu.is_open() {
            let (x, y) = self.cursor;
            let me = match ev {
                WindowEvent::CursorMoved { position, .. } => {
                    self.cursor = (position.x as i32, position.y as i32);
                    Some(InputEvent::MouseMove {
                        x: self.cursor.0,
                        y: self.cursor.1,
                    })
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => Some(InputEvent::MouseDown {
                    x,
                    y,
                    shift: false,
                    primary: false,
                }),
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => Some(InputEvent::MouseUp { x, y }),
                WindowEvent::KeyboardInput { event: kev, .. }
                    if kev.state == ElementState::Pressed
                        && matches!(kev.logical_key.as_ref(), Key::Named(NamedKey::Escape)) =>
                {
                    Some(InputEvent::Key {
                        key: CtlKey::Escape,
                        shift: false,
                        primary: false,
                    })
                }
                _ => None,
            };
            if let Some(e) = me {
                let outside = self.menu.is_outside_click(&e);
                let consumed = self.menu.on_event(&e);
                self.redraw();
                if let Some(id) = self.menu.take_picked() {
                    return match self.menu_row.take() {
                        Some(name) => self.menu_action(&id, &name),
                        None => VarsWinAction::None,
                    };
                }
                if consumed && !outside {
                    return VarsWinAction::None;
                }
            }
        }
        match ev {
            // ★ 행 우클릭 = 그 줄을 고르고 복사 메뉴(이름 · 값 · 수식 · 행 · 스크립트 · 사용자 11-13).
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let (x, y) = self.cursor;
                if let Some(i) = self.hover.filter(|_| self.table.contains(Point { x, y })) {
                    self.select(i);
                    if let Some(r) = self.shown(i).cloned() {
                        self.menu_row = Some(r.name.clone());
                        let host = self.win_rect();
                        self.menu.set_scale(self.scale);
                        crate::menu_icons::open_at(
                            &mut self.menu,
                            x,
                            y,
                            if self.read_only {
                                // 읽기 전용 = 이름 · 값 · 행 복사만(수식·스크립트는 이 창의 줄이 아니다).
                                vec![
                                    CtxItem::item("copy_name", t(Msg::MnCopyName)),
                                    CtxItem::maybe("copy_value", t(Msg::VarsCopyValue), !r.secret),
                                    CtxItem::item("copy_row", t(Msg::MnCopyRow)),
                                ]
                            } else {
                                vec![
                                    CtxItem::item("copy_name", t(Msg::MnCopyName)),
                                    CtxItem::maybe("copy_value", t(Msg::VarsCopyValue), !r.secret),
                                    CtxItem::maybe(
                                        "copy_formula",
                                        t(Msg::VarsCopyFormula),
                                        !r.formula.is_empty(),
                                    ),
                                    CtxItem::item("copy_row", t(Msg::MnCopyRow)),
                                    CtxItem::maybe(
                                        "copy_script",
                                        t(Msg::VarsCopyScript),
                                        !r.secret,
                                    ),
                                ]
                            },
                            host,
                            (200.0 * self.scale) as i32,
                            self.scale,
                        );
                    }
                    self.redraw();
                }
            }
            WindowEvent::CloseRequested => self.close(),
            WindowEvent::RedrawRequested => return VarsWinAction::Paint,
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
                self.redraw();
            }
            WindowEvent::Focused(false) => {
                for b in self.buttons() {
                    b.clear_transient();
                }
                self.peek = None;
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
                let e = crate::input::wheel_event(delta, self.shift);
                if let InputEvent::Wheel { delta: px } = e {
                    self.scroll = (self.scroll - px / 3).max(0);
                    self.redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as i32, position.y as i32);
                let (x, y) = self.cursor;
                let mv = InputEvent::MouseMove { x, y };
                self.edit.on_event(&mv, &mut inv);
                for b in self.buttons() {
                    b.on_event(&mv, &mut inv);
                }
                let over = if self.table.contains(Point { x, y }) && self.row_h > 0 {
                    let r = ((y - self.table.y + self.scroll) / self.row_h) as usize;
                    (r < self.view.len()).then_some(r)
                } else {
                    None
                };
                if over != self.hover {
                    self.hover = over;
                    // 다른 행으로 옮기면 원문 표시를 끝낸다(누른 채 끌어도 그 행에서만).
                    if self.peek.is_some() && self.peek != over {
                        self.peek = None;
                    }
                    self.redraw();
                }
                if !inv.is_empty() {
                    self.redraw();
                }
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
                if up && self.peek.take().is_some() {
                    self.redraw();
                }
                if !up && self.head.click(p, self.shift) {
                    // ★ 머리 줄 = 정렬(클릭 · Shift = 결합) · 깔때기 = 값 필터(11-13).
                    self.scroll = 0;
                    self.rebuild_view();
                    self.redraw();
                    return VarsWinAction::None;
                }
                if !up {
                    if let Some(i) = self.hover.filter(|_| self.table.contains(p)) {
                        // ★ 비밀 행의 👁(값 열 오른쪽 끝)을 누르면 **누르고 있는 동안만** 원문(11-11 · 선택·입력란은 건드리지 않음).
                        let eye = self
                            .shown(i)
                            .is_some_and(|r| r.secret && r.reveal.is_some())
                            && x >= self.eye_x.0
                            && x < self.eye_x.1;
                        if eye {
                            self.peek = Some(i);
                            self.redraw();
                            return VarsWinAction::None;
                        }
                        self.select(i);
                    } else if self.table.contains(p) {
                        // 빈 자리 = 선택 풀기(새 변수 입력 `이름 = 값`).
                        self.selected = None;
                        self.edit.set_text("");
                    }
                }
                if self.read_only {
                    // 읽기 전용 = 줄 고르기뿐(입력란·버튼 없음).
                    self.redraw();
                    return VarsWinAction::None;
                }
                // 편집 메뉴가 떠 있으면(상자 밖) 항목 클릭도 상자로(10-13).
                if up || self.edit.bounds().contains(p) || self.edit.popup_open() {
                    self.edit.on_event(&e, &mut inv);
                }
                for b in self.buttons() {
                    if up || b.bounds().contains(p) {
                        b.on_event(&e, &mut inv);
                    }
                    // 포커스 링은 하나: 마우스를 쓰면 입력란으로 돌아간다(버튼 포커스는 Tab 으로만 · T-239).
                    b.set_focused(false);
                }
                self.edit.set_focused(!self.read_only);
                self.redraw();
                return self.button_action();
            }
            WindowEvent::Ime(_) if self.read_only => {}
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.edit.set_preedit("", &mut inv);
                for c in text.chars().filter(|c| !c.is_control()) {
                    self.edit
                        .on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
                }
                self.redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                self.edit.set_preedit(text, &mut inv);
                self.redraw();
            }
            WindowEvent::KeyboardInput { event: kev, .. } if kev.state == ElementState::Pressed => {
                // Tab · Shift+Tab = 입력란 → 버튼(화면 순서) · 포커스된 버튼의 Enter/Space = 그 버튼(T-239).
                let bkey = match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Tab) => {
                        self.tab_focus(self.shift);
                        self.redraw();
                        return VarsWinAction::None;
                    }
                    Key::Named(NamedKey::Enter) => Some(nexa_ctl::Key::Enter),
                    Key::Named(NamedKey::Space) => Some(nexa_ctl::Key::Space),
                    _ => None,
                };
                if bkey.is_some_and(|k| crate::winhost::focused_button_key(&mut self.buttons(), k))
                {
                    self.redraw();
                    return self.button_action();
                }
                match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => {
                        self.close();
                        return VarsWinAction::None;
                    }
                    Key::Named(NamedKey::Enter) if self.read_only => {
                        return VarsWinAction::None;
                    }
                    Key::Named(NamedKey::Enter) => {
                        return match self.edit_target() {
                            Some((n, v)) => VarsWinAction::Set(n, v),
                            None => VarsWinAction::None,
                        };
                    }
                    Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp)
                        if !self.view.is_empty() =>
                    {
                        // 보이는 순서(필터·정렬 뒤)로 옮긴다.
                        let n = self.view.len();
                        let cur = self.selected.as_deref().and_then(|s| {
                            self.view
                                .iter()
                                .position(|&ri| self.rows.get(ri).is_some_and(|r| r.name == s))
                        });
                        let down =
                            matches!(kev.logical_key.as_ref(), Key::Named(NamedKey::ArrowDown));
                        let next = match (cur, down) {
                            (None, true) => 0,
                            (None, false) => n - 1,
                            (Some(i), true) => (i + 1) % n,
                            (Some(i), false) => (i + n - 1) % n,
                        };
                        self.select(next);
                        self.redraw();
                        return VarsWinAction::None;
                    }
                    Key::Character(_)
                        if !self.read_only
                            && self.primary
                            && crate::input::shortcut_letter(kev) == Some('v') =>
                    {
                        if let Some(text) = crate::clipboard::read_text() {
                            let line = text.lines().next().unwrap_or("").to_string();
                            self.edit.paste(&line, &mut inv);
                        }
                        self.redraw();
                        return VarsWinAction::None;
                    }
                    _ => {}
                }
                if self.read_only {
                    return VarsWinAction::None;
                }
                if let Some(e) = crate::input::text_key_event(
                    kev,
                    self.shift,
                    self.primary,
                    crate::input::TextKeys::Line,
                ) {
                    self.edit.on_event(&e, &mut inv);
                    self.redraw();
                }
            }
            _ => {}
        }
        VarsWinAction::None
    }

    /// Tab 이동(T-239 · 12-29): 입력란 → 버튼(화면 순서 · 왼→오른) · 꺼진 버튼 · 자리 없는 칸은 건너뛴다 · 포커스 링은 하나.
    /// 입력란으로 돌아오면 전체 선택 · 떠날 때는 조합 글자를 걷는다.
    fn tab_focus(&mut self, back: bool) {
        let mut inv = Invalidations::default();
        let next = crate::winhost::tab_cycle(
            &mut [
                &mut self.edit as &mut dyn crate::winhost::TabStop,
                &mut self.set_btn,
                &mut self.null_btn,
                &mut self.share_btn,
                &mut self.fix_btn,
                &mut self.del_btn,
                &mut self.script_btn,
                &mut self.refresh_btn,
            ],
            back,
        );
        match next {
            Some(0) => self.edit.on_event(&InputEvent::SelectAll, &mut inv),
            Some(_) => self.edit.set_preedit("", &mut inv),
            None => {}
        }
    }

    /// 자체 시험(T-239): Tab 한 번(키 처리와 같은 함수) · 포커스 한 줄.
    pub(crate) fn test_tab(&mut self, back: bool) {
        self.tab_focus(back);
    }

    pub(crate) fn focus_dump(&self) -> String {
        crate::input::focus_line(&[
            ("edit", self.edit.is_focused()),
            ("set", self.set_btn.is_focused()),
            ("null", self.null_btn.is_focused()),
            ("share", self.share_btn.is_focused()),
            ("fix", self.fix_btn.is_focused()),
            ("delete", self.del_btn.is_focused()),
            ("script", self.script_btn.is_focused()),
            ("refresh", self.refresh_btn.is_focused()),
        ])
    }

    fn button_action(&mut self) -> VarsWinAction {
        if self.set_btn.take_clicked() {
            if let Some((n, v)) = self.edit_target() {
                return VarsWinAction::Set(n, v);
            }
        }
        let sel = self.selected_row().cloned();
        if self.null_btn.take_clicked() {
            if let Some(r) = &sel {
                return VarsWinAction::SetNull(r.name.clone());
            }
        }
        if self.share_btn.take_clicked() {
            if let Some(r) = &sel {
                let next = match r.layer {
                    nsql_script::Layer::Local => nsql_script::Layer::Shared,
                    nsql_script::Layer::Shared => nsql_script::Layer::Global,
                    _ => nsql_script::Layer::Local,
                };
                return VarsWinAction::Layer(r.name.clone(), next);
            }
        }
        if self.del_btn.take_clicked() {
            if let Some(r) = &sel {
                self.selected = None;
                self.edit.set_text("");
                return VarsWinAction::Delete(r.name.clone());
            }
        }
        if self.script_btn.take_clicked() {
            return VarsWinAction::Script;
        }
        if self.refresh_btn.take_clicked() {
            return VarsWinAction::Refresh;
        }
        if self.fix_btn.take_clicked() {
            if let Some(r) = &sel {
                return VarsWinAction::FixType(r.name.clone());
            }
        }
        VarsWinAction::None
    }

    pub(crate) fn paint(&mut self, rows_in: &[VarRow], font: &Font, th: &Theme, ui_px: f32) {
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
        if self.rows != rows_in {
            self.rows = rows_in.to_vec();
        }
        self.rebuild_view();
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
            let pad = px(8.0);
            let edit_h = th_txt + px(10.0);
            let btn_h = th_txt + px(12.0);
            // 읽기 전용 = 입력란·버튼 대신 안내 글(창 폭에 맞춰 접는다).
            let note_gap = px(2.0);
            let note_lines = if self.read_only {
                nexa_ctl::controls::wrap_text(
                    &mut dc,
                    t(nsql_i18n::area::RunVarsMsg::Note.msg()),
                    wi - pad * 2,
                )
            } else {
                Vec::new()
            };
            let foot = if self.read_only {
                note_lines.len() as i32 * (th_txt + note_gap)
            } else {
                edit_h + pad + btn_h
            };
            let cols = self.cols();
            let table = Rect::new(pad, pad, wi - pad * 2, (hi - pad * 3 - foot).max(0));
            crate::winhost::table_frame(&mut dc, table, th);
            self.row_h = th_txt + px(6.0);
            let row_h = self.row_h;
            let fixed: i32 = cols.iter().map(|(_, w)| px(*w as f32)).sum();
            // 유동 열이 하나(읽기 전용 = 값)면 남는 폭을 전부 준다.
            let one_flex = cols.iter().filter(|(_, w)| *w == 0).count() == 1;
            let flex_min = if one_flex {
                px(FLEX_MIN[0])
            } else {
                px(FLEX_MIN[0] + FLEX_MIN[1])
            };
            let flex = (table.w - fixed - px(2.0)).max(flex_min);
            let value_w = if one_flex {
                flex
            } else {
                (flex * 3 / 5).max(px(FLEX_MIN[0]))
            };
            let formula_w = (flex - value_w).max(px(FLEX_MIN[1]));
            let mut flex_i = 0;
            let widths: Vec<i32> = cols
                .iter()
                .map(|(_, w)| {
                    if *w == 0 {
                        let fw = if flex_i == 0 { value_w } else { formula_w };
                        flex_i += 1;
                        fw
                    } else {
                        px(*w as f32)
                    }
                })
                .collect();
            let hdr = Rect::new(table.x + 1, table.y + 1, table.w - 2, row_h);
            dc.fill_rect(hdr, th.chrome_bg);
            let mut cx = hdr.x;
            self.head.begin_paint();
            for (ci, ((m, _), w)) in cols.iter().zip(widths.iter()).enumerate() {
                let cell = Rect::new(cx, hdr.y, *w, row_h);
                // 정렬 삼각형 · 깔때기(오른쪽) — 머리 글은 그만큼 잘라 그린다.
                let used = self.head.paint_cell(&mut dc, th, ci, cell, s);
                dc.text(
                    cx + px(6.0),
                    hdr.y + (row_h - th_txt) / 2,
                    Rect::new(cx, hdr.y, (*w - used).max(0), row_h),
                    t(*m),
                    th.text,
                );
                dc.fill_rect(Rect::new(cx + w - 1, hdr.y, 1, row_h), th.border);
                cx += w;
            }
            // 깔때기를 눌렀으면 그 열의 값 목록을 연다(전체 줄 기준).
            if self.head.wants_values() {
                let rows = &self.rows;
                self.head.open_pending(
                    |col| rows.iter().map(|r| row_cell(r, col)).collect(),
                    Rect::new(0, 0, wi, hi),
                    s,
                    row_h,
                );
            }
            let body = Rect::new(
                table.x + 1,
                hdr.bottom() + 1,
                table.w - 2,
                (table.bottom() - 1 - hdr.bottom() - 1).max(0),
            );
            self.table = body;
            let max_scroll = (self.view.len() as i32 * row_h - body.h).max(0);
            self.scroll = self.scroll.clamp(0, max_scroll);
            let first = (self.scroll / row_h.max(1)) as usize;
            let mut y = body.y - (self.scroll % row_h.max(1));
            if self.rows.is_empty() {
                dc.text(
                    body.x + px(8.0),
                    body.y + px(8.0),
                    body,
                    if self.read_only {
                        t(nsql_i18n::area::RunVarsMsg::NoVars.msg())
                    } else {
                        t(Msg::VarsEmpty)
                    },
                    th.text_dim,
                );
            }
            let mut eye_x = self.eye_x;
            for (ri, r) in self
                .view
                .iter()
                .filter_map(|&i| self.rows.get(i))
                .enumerate()
                .skip(first)
            {
                if y >= body.bottom() {
                    break;
                }
                let top = y.max(body.y);
                let clip = Rect::new(body.x, top, body.w, (y + row_h).min(body.bottom()) - top);
                let selected = self
                    .selected
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&r.name));
                if selected {
                    dc.fill_rect_alpha(clip, th.accent, 0.16);
                } else if self.hover == Some(ri) {
                    dc.fill_rect_alpha(clip, th.text, 0.06);
                }
                if r.changed {
                    // 이번 실행에서 바뀐 줄 — 왼쪽 강조 띠.
                    dc.fill_rect(Rect::new(clip.x, clip.y, px(3.0), clip.h), th.accent);
                }
                let ty = y + (row_h - th_txt) / 2;
                // 👁를 누르고 있는 행은 원문을(메모리에만 있던 값 · 그리기에만 쓴다).
                let peeking = self.peek == Some(ri);
                let value_text = match (&r.reveal, peeking) {
                    (Some(h), true) => h.0.clone(),
                    _ => r.value.clone(),
                };
                let cells = [
                    row_cell(r, 0),
                    row_cell(r, 1),
                    value_text,
                    row_cell(r, 3),
                    row_cell(r, 4),
                ];
                let mut cx = body.x;
                for (i, w) in widths.iter().enumerate() {
                    let mut cell = Rect::new(cx, clip.y, *w - px(4.0), clip.h);
                    if i == 2 {
                        // ★ 비밀 행의 값 열 오른쪽 끝 = 👁(누르고 있는 동안 원문 · 11-11) — 아이콘 폭만큼 글 칸을 줄인다.
                        let sz = (row_h - px(4.0)).max(px(10.0));
                        let ex = cx + *w - sz - px(6.0);
                        eye_x = (ex, cx + *w);
                        if r.secret && r.reveal.is_some() {
                            let ic = crate::toolicons::mi_visibility();
                            let (cr, cg, cb) = if peeking { th.accent } else { th.text_dim }.rgb();
                            let img =
                                IconImage::from_alpha_tinted(ic.w, ic.h, &ic.alpha, (cr, cg, cb));
                            let ir = Rect::new(ex, clip.y + (clip.h - sz) / 2, sz, sz);
                            dc.image_scaled(ir, &img, clip);
                            cell.w = (ex - cx - px(4.0)).max(0);
                        }
                    }
                    // 가려진 줄(앞 층에 같은 이름)은 전부 흐리게.
                    let color = if r.shadowed || (r.stale && i == 2) || !(i == 0 || i == 2) {
                        th.text_dim
                    } else {
                        th.text
                    };
                    dc.text(cx + px(6.0), ty, cell, &cells[i], color);
                    cx += w;
                }
                y += row_h;
            }
            self.eye_x = eye_x;
            if self.read_only {
                // 안내 글 + 팝업(입력란·버튼 없음).
                let mut ny = table.bottom() + pad;
                for line in &note_lines {
                    dc.text(
                        pad,
                        ny,
                        Rect::new(pad, ny, wi - pad * 2, th_txt + note_gap),
                        line,
                        th.text_dim,
                    );
                    ny += th_txt + note_gap;
                }
            } else {
                // 입력란 + 버튼.
                let inv = &mut Invalidations::default();
                let ey = table.bottom() + pad;
                self.edit.set_scale(s);
                self.edit
                    .set_bounds(Rect::new(pad, ey, wi - pad * 2, edit_h), inv);
                self.edit.paint(&mut dc, th);
                let layer_sel = self.selected_row().map(|r| r.layer);
                // 순환 버튼: 다음 층의 이름(탭 → 공유 · 공유 → 글로벌 · 글로벌 → 탭으로).
                self.share_btn.set_label(match layer_sel {
                    Some(nsql_script::Layer::Shared) => t(Msg::BtnVarsGlobal),
                    Some(nsql_script::Layer::Global) => t(Msg::BtnVarsLocal),
                    _ => t(Msg::BtnVarsShare),
                });
                // 타입 고정(T-420) = 선택 행이 auto 타입이고 프로필 층이 아닐 때만.
                let fixable = self
                    .selected_row()
                    .is_some_and(|r| r.ty == "auto" && r.layer != nsql_script::Layer::Fixed);
                self.fix_btn.set_enabled(fixable);
                let by = ey + edit_h + pad;
                let bw = ((wi - pad * 2 - px(8.0) * 6) / 7).max(px(52.0));
                let mut bx = pad;
                for b in self.buttons() {
                    b.set_scale(s);
                    b.set_bounds(Rect::new(bx, by, bw, btn_h), inv);
                    b.paint(&mut dc, th);
                    bx += bw + px(8.0);
                }
            }
            // 팝업 = 맨 마지막 층(머리 줄 값 목록 · 행 우클릭 메뉴).
            self.head.paint_popup(&mut dc, th);
            self.menu.paint(&mut dc, th);
        }
        let _ = buf.present();
        self.surface = Some(surface);
    }
}
