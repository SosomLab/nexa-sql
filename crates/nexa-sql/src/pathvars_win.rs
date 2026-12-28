//! ★ 경로 변수 창(T-172 ① · D-583 ① · docs/73 §4-3): 프로젝트의 경로 변수를 **이 PC의 폴더**에 잇는다.
//!
//! - 열리는 때 = 프로젝트를 열었는데 자리 없는 변수를 쓰고 있을 때(설정 `project.ask_path_vars`) · 명령 `project.path_vars`.
//! - 표 = Name | Folder on this PC | Status — 줄은 그릴 때 호스트가 준다(`Project::var_rows`가 단일 원천 · 프로필 변수 창과 같은 꼴).
//! - 줄을 고르면 입력란에 그 변수의 지금 폴더 · [값 넣기]/Enter = `PathVarsAction::Set(이름, 폴더)` · [찾아보기…] = 폴더 고르기 창.
//!   적용은 호스트의 `project_set_var_pc` 한 길(설정 `project.pc_paths` · 프로젝트 파일의 `vars`는 그대로 · 즉시 반영).
//! - 모달이 아니다(주 창의 딸린 창) · 프로젝트를 닫아도 창은 남고 "열린 프로젝트 없음"을 보인다.

use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::{FontPrefs, Theme};
use nexa_ctl::{Button, Control, InputEvent, Invalidations, TextBox, Widget};
use nexa_gfx::{Font, Surface};
use nsql_i18n::area::PathVarsMsg as M;
use nsql_i18n::{t, tf, Msg};
use std::rc::Rc;
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

pub(crate) enum PathVarsAction {
    None,
    Paint,
    /// 변수의 이 PC 폴더를 정한다(이름, 적은 글) — 호스트 = `App::pathvars_set`.
    Set(String, String),
    /// 그 변수의 폴더를 고르는 창을 연다(이름).
    Browse(String),
    /// 프로젝트 파일의 정의를 넣는다(이름, 적은 글 · 없는 이름 = 새 정의) — 호스트 = `App::pathvars_set_shared`.
    SetShared(String, String),
    /// 프로젝트 파일의 정의를 지운다(이름).
    Remove(String),
}

/// 호스트가 주는 한 줄(이름, 지금 폴더 글, 상태 글, 자리 있음).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PathVarLine {
    pub name: String,
    /// 프로젝트 파일에 적힌 정의 글(없으면 빈 글).
    pub shared: String,
    pub folder: String,
    pub status: String,
    pub ok: bool,
}

/// 열 폭(논리 px · 0 = 남는 폭 전부).
const COL_NAME: i32 = 110;
const COL_SHARED: i32 = 200;
const COL_STATUS: i32 = 230;

pub(crate) struct PathVarsWin {
    window: Option<Rc<Window>>,
    surface: Option<crate::present::Presenter>,
    scale: f32,
    cursor: (i32, i32),
    shift: bool,
    primary: bool,
    edit: TextBox,
    set_btn: Button,
    shared_btn: Button,
    browse_btn: Button,
    remove_btn: Button,
    close_btn: Button,
    /// 마지막 페인트의 줄(히트 테스트·선택) · 고른 이름.
    rows: Vec<PathVarLine>,
    selected: Option<String>,
    hover: Option<usize>,
    scroll: i32,
    row_h: i32,
    table: Rect,
    /// 열 때 물은 변수 이름들(안내 줄 · 비면 기본 안내).
    asked: String,
    /// 안내 줄(이름 오류 등 · 비면 기본 안내).
    note: String,
    /// 창을 닫아 달라는 요청(닫기 버튼 · 호스트가 `close`).
    close_requested: bool,
}

impl PathVarsWin {
    pub(crate) fn new() -> Self {
        PathVarsWin {
            window: None,
            surface: None,
            scale: 1.0,
            cursor: (0, 0),
            shift: false,
            primary: false,
            edit: TextBox::new(t(M::EditHint.into())),
            set_btn: Button::new(t(M::BtnSetPc.into())),
            shared_btn: Button::new(t(M::BtnSetShared.into())),
            browse_btn: Button::new(t(Msg::BtnBrowseFolder)),
            remove_btn: Button::new(t(M::BtnRemove.into())),
            close_btn: Button::new(t(Msg::BtnClose)),
            rows: Vec::new(),
            selected: None,
            hover: None,
            scroll: 0,
            row_h: 0,
            table: Rect::default(),
            asked: String::new(),
            note: String::new(),
            close_requested: false,
        }
    }

    /// 연다 — `asked` = 열 때 물을 변수 이름들(쉼표 · 빈 글 = 직접 연 것) · `first` = 처음 고를 줄.
    pub(crate) fn open(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        near: Option<(i32, i32, u32)>,
        owner: Option<&Window>,
        asked: &str,
    ) {
        self.asked = asked.to_string();
        self.note.clear();
        if let Some(w) = &self.window {
            crate::winfocus::focus(w);
            self.redraw();
            return;
        }
        let Some(o) = crate::winhost::open_window(
            el,
            crate::winhost::OpenSpec {
                title: format!("Nexa SQL - {}", t(M::Win.into())),
                theme,
                near,
                dy: 80,
                owner,
                memo: None,
                default_size: (900.0, 360.0),
                ime: true,
            },
        ) else {
            return;
        };
        self.scale = o.scale;
        self.surface = o.surface;
        self.window = Some(o.window);
        self.selected = None;
        self.edit.set_text("");
        self.edit.set_focused(true);
        self.redraw();
    }

    pub(crate) fn window_rc(&self) -> Option<Rc<Window>> {
        self.window.clone()
    }

    /// 줄 `name`을 고르고 입력란에 `text`를 넣는다(폴더 고르기 창의 결과 · 기동 명령).
    pub(crate) fn select_name(&mut self, name: &str, text: Option<&str>) {
        self.selected = Some(name.to_string());
        if let Some(t) = text {
            self.edit.set_text(t);
        } else if let Some(r) = self.rows.iter().find(|r| r.name == name) {
            let v = r.folder.clone();
            self.edit.set_text(&v);
        }
        self.edit.set_focused(true);
        self.note.clear();
        self.redraw();
    }

    /// 자체 시험용 덤프: 줄마다 `이름|폴더|상태|ok` + `selected=` · `edit=` · `note=`.
    pub(crate) fn dump_text(&self) -> String {
        let mut out = format!("open={} rows={}\n", self.is_open(), self.rows.len());
        for r in &self.rows {
            out.push_str(&format!(
                "{}|{}|{}|ok={}|def={}\n",
                r.name, r.folder, r.status, r.ok, r.shared
            ));
        }
        out.push_str(&format!(
            "selected={}\nedit={}\nnote={}\nasked={}\n",
            self.selected.as_deref().unwrap_or(""),
            self.edit.display_text(),
            self.note,
            self.asked
        ));
        out
    }

    pub(crate) fn close(&mut self) {
        self.surface = None;
        self.window = None;
        self.edit.set_focused(false);
        for b in self.buttons() {
            b.clear_transient();
        }
        self.close_requested = false;
    }

    pub(crate) fn take_close_requested(&mut self) -> bool {
        std::mem::take(&mut self.close_requested)
    }

    pub(crate) fn window(&self) -> Option<&Window> {
        self.window.as_deref()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub(crate) fn is(&self, id: WindowId) -> bool {
        self.window.as_ref().is_some_and(|w| w.id() == id)
    }

    pub(crate) fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 안내 줄(호스트 = 이름 오류).
    pub(crate) fn set_note(&mut self, note: String) {
        self.note = note;
        self.redraw();
    }

    fn buttons(&mut self) -> [&mut Button; 5] {
        [
            &mut self.set_btn,
            &mut self.shared_btn,
            &mut self.browse_btn,
            &mut self.remove_btn,
            &mut self.close_btn,
        ]
    }

    /// 입력란의 글 → (고른 이름, 폴더 글) — 고른 줄이 없으면 없음.
    fn edit_target(&self) -> Option<(String, String)> {
        let sel = self.selected.clone()?;
        Some((sel, self.edit.display_text().trim().to_string()))
    }

    /// 프로젝트 파일 정의의 대상: 고른 줄이 있으면 (그 이름, 글 전부) · 없으면 `이름 = 값`(새 정의).
    fn shared_target(&self) -> Option<(String, String)> {
        if let Some(t) = self.edit_target() {
            return Some(t);
        }
        let text = self.edit.display_text();
        let (l, r) = text.split_once('=')?;
        let name = l.trim();
        (!name.is_empty()).then(|| (name.to_string(), r.trim().to_string()))
    }

    /// 선택을 풀고 입력란을 비운다(새 정의를 적을 준비 · 정의를 넣거나 지운 뒤).
    pub(crate) fn clear_selection(&mut self) {
        self.selected = None;
        self.edit.set_text("");
        self.redraw();
    }

    fn select(&mut self, i: usize) {
        let Some(r) = self.rows.get(i) else {
            return;
        };
        self.selected = Some(r.name.clone());
        let v = r.folder.clone();
        self.edit.set_text(&v);
        self.edit.set_focused(true);
        self.note.clear();
    }

    pub(crate) fn handle(&mut self, ev: &WindowEvent) -> PathVarsAction {
        let mut inv = Invalidations::default();
        match ev {
            WindowEvent::CloseRequested => self.close_requested = true,
            WindowEvent::RedrawRequested => return PathVarsAction::Paint,
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
                self.redraw();
            }
            WindowEvent::Focused(false) => {
                for b in self.buttons() {
                    b.clear_transient();
                }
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
                    (r < self.rows.len()).then_some(r)
                } else {
                    None
                };
                if over != self.hover {
                    self.hover = over;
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
                if !up {
                    if let Some(i) = self.hover.filter(|_| self.table.contains(p)) {
                        self.select(i);
                    } else if self.table.contains(p) {
                        // 빈 자리 = 선택 풀기(새 정의 `이름 = 값`을 적는다).
                        self.selected = None;
                        self.edit.set_text("");
                    }
                }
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
                self.edit.set_focused(true);
                self.redraw();
                return self.button_action();
            }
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
                        return PathVarsAction::None;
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
                        self.close_requested = true;
                        return PathVarsAction::None;
                    }
                    Key::Named(NamedKey::Enter) => {
                        // 고른 줄 = 이 PC의 폴더 · 고른 줄 없음 = 새 정의(`이름 = 값`).
                        return if self.selected.is_some() {
                            self.set_action()
                        } else {
                            self.shared_action()
                        };
                    }
                    Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp)
                        if !self.rows.is_empty() =>
                    {
                        let n = self.rows.len();
                        let cur = self
                            .selected
                            .as_deref()
                            .and_then(|s| self.rows.iter().position(|r| r.name == s));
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
                        return PathVarsAction::None;
                    }
                    Key::Character(_)
                        if self.primary && crate::input::shortcut_letter(kev) == Some('v') =>
                    {
                        if let Some(text) = crate::clipboard::read_text() {
                            let line = text.lines().next().unwrap_or("").to_string();
                            self.edit.paste(&line, &mut inv);
                        }
                        self.redraw();
                        return PathVarsAction::None;
                    }
                    _ => {}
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
        PathVarsAction::None
    }

    /// [값 넣기]·Enter: 고른 줄 + 입력란 → Set(이름, 폴더 글). 고른 줄이 없으면 안내만.
    fn set_action(&mut self) -> PathVarsAction {
        match self.edit_target() {
            Some((n, v)) if !v.is_empty() => PathVarsAction::Set(n, v),
            Some(_) => PathVarsAction::None,
            None => {
                self.note = t(M::ErrPick.into()).to_string();
                self.redraw();
                PathVarsAction::None
            }
        }
    }

    /// [프로젝트 파일에 넣기]: 고른 줄의 정의를 고치거나, 고른 줄이 없으면 `이름 = 값`으로 새로 정의한다.
    fn shared_action(&mut self) -> PathVarsAction {
        match self.shared_target() {
            Some((n, v)) if !v.is_empty() => PathVarsAction::SetShared(n, v),
            _ => {
                self.note = t(M::ErrNewSyntax.into()).to_string();
                self.redraw();
                PathVarsAction::None
            }
        }
    }

    /// Tab 이동(T-239 · 12-29): 입력란 → 버튼(화면 순서 · 왼→오른) · 꺼진 버튼 · 자리 없는 칸은 건너뛴다 · 포커스 링은 하나.
    /// 입력란으로 돌아오면 전체 선택 · 떠날 때는 조합 글자를 걷는다.
    fn tab_focus(&mut self, back: bool) {
        let mut inv = Invalidations::default();
        let next = crate::winhost::tab_cycle(
            &mut [
                &mut self.edit as &mut dyn crate::winhost::TabStop,
                &mut self.set_btn,
                &mut self.shared_btn,
                &mut self.browse_btn,
                &mut self.remove_btn,
                &mut self.close_btn,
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
            ("shared", self.shared_btn.is_focused()),
            ("browse", self.browse_btn.is_focused()),
            ("remove", self.remove_btn.is_focused()),
            ("close", self.close_btn.is_focused()),
        ])
    }

    fn button_action(&mut self) -> PathVarsAction {
        if self.set_btn.take_clicked() {
            return self.set_action();
        }
        if self.shared_btn.take_clicked() {
            return self.shared_action();
        }
        if self.remove_btn.take_clicked() {
            if let Some(n) = self.selected.clone() {
                return PathVarsAction::Remove(n);
            }
        }
        if self.browse_btn.take_clicked() {
            return match self.selected.clone() {
                Some(n) => PathVarsAction::Browse(n),
                None => {
                    self.note = t(M::ErrPick.into()).to_string();
                    PathVarsAction::None
                }
            };
        }
        if self.close_btn.take_clicked() {
            self.close_requested = true;
        }
        PathVarsAction::None
    }

    /// 그린다 — 줄은 호스트가 준다(단일 원천) · `has_project` = 프로젝트가 열려 있다(빈 표의 안내 글).
    pub(crate) fn paint(
        &mut self,
        rows_in: &[PathVarLine],
        has_project: bool,
        font: &Font,
        th: &Theme,
        ui_px: f32,
    ) {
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
            if let Some(sel) = &self.selected {
                if !self.rows.iter().any(|r| r.name == *sel) {
                    self.selected = None;
                }
            }
        }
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
            let note_h = th_txt + px(4.0);
            let btn_h = th_txt + px(12.0);
            let foot = edit_h + pad + note_h + pad + btn_h;
            let table = Rect::new(pad, pad, wi - pad * 2, (hi - pad * 3 - foot).max(0));
            dc.fill_rect(table, th.field_bg);
            dc.fill_rect(Rect::new(table.x, table.y, table.w, 1), th.border);
            dc.fill_rect(
                Rect::new(table.x, table.bottom() - 1, table.w, 1),
                th.border,
            );
            dc.fill_rect(Rect::new(table.x, table.y, 1, table.h), th.border);
            dc.fill_rect(Rect::new(table.right() - 1, table.y, 1, table.h), th.border);
            self.row_h = th_txt + px(6.0);
            let row_h = self.row_h;
            let (name_w, sh_w, st_w) = (
                px(COL_NAME as f32),
                px(COL_SHARED as f32),
                px(COL_STATUS as f32),
            );
            let widths = [
                name_w,
                sh_w,
                (table.w - px(2.0) - name_w - sh_w - st_w).max(px(120.0)),
                st_w,
            ];
            let heads: [Msg; 4] = [
                M::ColName.into(),
                M::ColShared.into(),
                M::ColFolder.into(),
                M::ColStatus.into(),
            ];
            let hdr = Rect::new(table.x + 1, table.y + 1, table.w - 2, row_h);
            dc.fill_rect(hdr, th.chrome_bg);
            let mut cx = hdr.x;
            for (m, w) in heads.iter().zip(widths.iter()) {
                let cell = Rect::new(cx, hdr.y, *w, row_h);
                dc.text(
                    cx + px(6.0),
                    hdr.y + (row_h - th_txt) / 2,
                    cell,
                    t(*m),
                    th.text,
                );
                dc.fill_rect(Rect::new(cx + w - 1, hdr.y, 1, row_h), th.border);
                cx += w;
            }
            let body = Rect::new(
                table.x + 1,
                hdr.bottom() + 1,
                table.w - 2,
                (table.bottom() - 1 - hdr.bottom() - 1).max(0),
            );
            self.table = body;
            let max_scroll = (self.rows.len() as i32 * row_h - body.h).max(0);
            self.scroll = self.scroll.clamp(0, max_scroll);
            let first = (self.scroll / row_h.max(1)) as usize;
            let mut y = body.y - (self.scroll % row_h.max(1));
            if self.rows.is_empty() {
                dc.text(
                    body.x + px(8.0),
                    body.y + px(8.0),
                    body,
                    t(if has_project {
                        M::Empty.into()
                    } else {
                        M::NoProject.into()
                    }),
                    th.text_dim,
                );
            }
            for (ri, r) in self.rows.iter().enumerate().skip(first) {
                if y >= body.bottom() {
                    break;
                }
                let top = y.max(body.y);
                let clip = Rect::new(body.x, top, body.w, (y + row_h).min(body.bottom()) - top);
                let selected = self.selected.as_deref() == Some(r.name.as_str());
                if selected {
                    dc.fill_rect_alpha(clip, th.accent, 0.16);
                } else if self.hover == Some(ri) {
                    dc.fill_rect_alpha(clip, th.text, 0.06);
                }
                let ty = y + (row_h - th_txt) / 2;
                let cells = [
                    r.name.as_str(),
                    r.shared.as_str(),
                    r.folder.as_str(),
                    r.status.as_str(),
                ];
                let mut cx = body.x;
                for (i, w) in widths.iter().enumerate() {
                    let cell = Rect::new(cx, clip.y, *w - px(4.0), clip.h);
                    // 자리 없는 줄은 상태 칸을 경고색으로.
                    let color = if i == 3 && !r.ok { th.warn } else { th.text };
                    dc.text(cx + px(6.0), ty, cell, cells[i], color);
                    cx += w;
                }
                y += row_h;
            }
            // 입력란 · 안내 줄 · 버튼.
            let inv = &mut Invalidations::default();
            let ey = table.bottom() + pad;
            self.edit.set_scale(s);
            self.edit
                .set_bounds(Rect::new(pad, ey, wi - pad * 2, edit_h), inv);
            self.edit.paint(&mut dc, th);
            let ny = ey + edit_h + pad;
            let (note, color) = if !self.note.is_empty() {
                (self.note.clone(), th.warn)
            } else if !self.asked.is_empty() && self.rows.iter().any(|r| !r.ok) {
                (tf(M::NoteAsk.into(), &[&self.asked]), th.text_dim)
            } else {
                (t(M::Note.into()).to_string(), th.text_dim)
            };
            dc.text(
                pad,
                ny + (note_h - th_txt) / 2,
                Rect::new(pad, ny, wi - pad * 2, note_h),
                &note,
                color,
            );
            let picked = self.selected.is_some();
            self.browse_btn.set_enabled(picked);
            self.set_btn.set_enabled(picked);
            // 지울 수 있는 것 = 프로젝트 파일에 정의가 있는 줄.
            let has_def = self
                .selected
                .as_ref()
                .and_then(|s| self.rows.iter().find(|r| r.name == *s))
                .is_some_and(|r| !r.shared.is_empty());
            self.remove_btn.set_enabled(has_def);
            let by = ny + note_h + pad;
            let bw = ((wi - pad * 2 - px(8.0) * 4) / 5).max(px(60.0));
            let mut bx = pad;
            for b in self.buttons() {
                b.set_scale(s);
                b.set_bounds(Rect::new(bx, by, bw, btn_h), inv);
                b.paint(&mut dc, th);
                bx += bw + px(8.0);
            }
        }
        let _ = buf.present();
        self.surface = Some(surface);
    }
}
