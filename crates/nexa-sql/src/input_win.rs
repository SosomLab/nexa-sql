//! **변수 값 입력 창**(D-137 · docs/63 V3) — 실행 전에 값이 필요한 바인드(`:X`)와 치환 변수(`&v`)를 **실행당 한 번** 한 격자에서 받는다.
//! 워커는 답을 기다리며 멈춰 있고(세션 = 바쁨), 이 창이 닫히는 길은 셋: **Run**(값을 넣고 실행) · **Skip**(값 없이 그대로 = 종전
//! 동작) · **Cancel**/Esc/창 닫기(실행하지 않음). 값 해석은 러너 몫(빈 칸·`NULL` = NULL · 수 · `'글'` · 그 밖 = 글 그대로).
//!
//! 창 골격은 트랜잭션 로그 창과 같다(winit 창 + `Presenter` · 포커스 ≤ 1 · 마우스는 커서 아래 컨트롤에만 · Esc = 닫기).

use nexa_ctl::controls::{Combo, ComboControl, ComboItem};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::{FontPrefs, Theme};
use nexa_ctl::{Button, Control, InputEvent, Invalidations, TextBox, Widget};
use nexa_gfx::{Font, Surface};
use nsql_core::{Dialect, VarType};
use nsql_i18n::{t, Msg};
use nsql_script::{InputKind, InputNeed};
use std::rc::Rc;
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

pub(crate) enum InputWinAction {
    None,
    Paint,
    /// 값을 넣고 실행((종류, 이름, 친 글)).
    Run(Vec<(InputKind, String, String, Option<VarType>)>),
    /// 비밀번호 입력 창의 답 — 값은 [`nsql_core::Secret`](버려질 때 0으로 덮어쓴다) · 입력란은 이미 지웠다.
    Password(nsql_core::Secret),
    /// 값 없이 그대로 실행.
    Skip,
    /// 실행하지 않는다.
    Cancel,
}

struct Row {
    need: InputNeed,
    tb: TextBox,
    /// ★ T-153(사용자 10-26): 바인드 행의 타입 콤보(auto · NUMBER · VARCHAR2 · DATE · TIMESTAMP · BOOLEAN · CLOB) — 매크로 행은 없음.
    ty: Option<Combo>,
}

/// 타입 콤보 항목(값 = `VarType::parse`가 읽는 토큰 · `auto` = 리터럴 추정).
const TYPE_ITEMS: [&str; 7] = [
    "auto",
    "NUMBER",
    "VARCHAR2",
    "DATE",
    "TIMESTAMP",
    "BOOLEAN",
    "CLOB",
];

fn type_combo() -> Combo {
    Combo::new(
        TYPE_ITEMS.iter().map(|t| ComboItem::new(*t, *t)).collect(),
        0,
    )
}

impl Row {
    fn chosen_type(&self) -> Option<VarType> {
        self.ty.as_ref().map(|c| {
            let v = c.selected_value();
            if v == "auto" {
                VarType::Auto
            } else {
                VarType::parse(&v).unwrap_or(VarType::Auto)
            }
        })
    }
}

/// 비밀번호 물음의 내용(`open_password`).
pub(crate) struct PasswordAsk {
    /// 가린 접속 문자열(누구의 비밀번호인지).
    pub(crate) target: String,
    /// 앞서 입력한 것을 서버가 거부했다.
    pub(crate) rejected: bool,
    /// 세션 자격 금고(`connect.remember_session_password`)가 켜져 있다 — 안내 문구.
    pub(crate) remember: bool,
}

pub(crate) struct InputWin {
    window: Option<Rc<Window>>,
    surface: Option<crate::present::Presenter>,
    scale: f32,
    cursor: (i32, i32),
    /// 가린 칸에 라틴이 아닌 입력 언어로 글자가 들어올 때의 안내(사용자 09-22).
    ime_hint: crate::imehint::ImeHint,
    shift: bool,
    primary: bool,
    rows: Vec<Row>,
    focus: usize,
    run_btn: Button,
    skip_btn: Button,
    cancel_btn: Button,
    /// 답을 받을 세션(호스트가 기억해 둔다 · 다중 세션에서 섞이지 않게).
    pub sess: u64,
    /// **비밀번호 모드**(사용자 09-21 — 비밀번호 자리가 없는 접속 문자열): 물을 대상의 표시(가린 접속 문자열). 입력란 하나 ·
    /// 가림 · 복사 불가 · "건너뛰기" 없음 · 답은 `Password(Secret)` · 닫을 때 입력란을 0으로 덮어쓴다.
    password_for: Option<String>,
    /// 들고 있던 비밀번호가 거부돼 다시 묻는 것이다(안내 글이 달라진다).
    password_rejected: bool,
    /// 세션 자격 금고(`connect.remember_session_password`)가 켜져 있는가 — 안내 문구가 달라진다(사용자 09-22 "설명이 부적합").
    password_remember: bool,
    /// 미리보기 열의 리터럴 꼴을 정하는 방언(열 때 세션에서 받음 · T-153).
    dialect: Dialect,
}

impl InputWin {
    pub(crate) fn new() -> Self {
        InputWin {
            window: None,
            surface: None,
            scale: 1.0,
            cursor: (0, 0),
            ime_hint: crate::imehint::ImeHint::new(),
            shift: false,
            primary: false,
            rows: Vec::new(),
            focus: 0,
            run_btn: Button::new(t(Msg::BtnRunInputs)),
            skip_btn: Button::new(t(Msg::BtnSkipInputs)),
            cancel_btn: Button::new(t(Msg::BtnCancel)),
            sess: 0,
            password_for: None,
            password_rejected: false,
            password_remember: true,
            dialect: Dialect::Oracle,
        }
    }

    /// **비밀번호 한 번 묻기** — 같은 창·같은 배선을 쓴다(`ask` = 누구의 · 거부됐는지 · 금고 켜짐).
    pub(crate) fn open_password(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        owner: Option<&Window>,
        ask: PasswordAsk,
        sess: u64,
    ) {
        let need = InputNeed {
            kind: InputKind::Macro,
            name: "password".into(),
            line: 0,
            prompt: None,
            default: None,
            hide: true,
        };
        self.open(el, theme, owner, vec![need], sess, Dialect::Oracle);
        self.password_for = Some(ask.target);
        self.password_rejected = ask.rejected;
        self.password_remember = ask.remember;
        self.run_btn.set_label(t(Msg::BtnConnect));
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &format!("Nexa SQL - {}", t(Msg::WinPassword)));
            // 비밀번호 창은 폭이 좁고 안내가 두 줄 — `open`이 잡은 입력 창 크기를 바꾼다.
            let _ = w.request_inner_size(self.desired_size());
        }
        self.redraw();
    }

    /// 창 크기(논리 px) = 안내 줄 수 + 입력 줄 수로 **내용만큼**(사용자 09-22 "입력란과 버튼 사이 공간이 너무 넓다" — 종전은
    /// `120 + n×34` 고정이라 한 줄짜리 비밀번호 창에 빈 띠가 남았다). 비밀번호 창은 폭 440(접속 문자열 한 줄 · 종전 520은 과했다).
    /// 항목 = 위 여백 12 + 안내 20×L + 10 + 줄 (32+6)×n + 버튼 34 + 아래 여백 12(`paint`의 배치와 같은 수).
    fn desired_size(&self) -> winit::dpi::LogicalSize<f64> {
        let n = self.rows.len().clamp(1, 12) as f64;
        // 입력 창 = 이름 · 타입 콤보 · 값 · 미리보기 네 칸(T-153) → 종전 520보다 넓게.
        let (w, hint_lines) = if self.password_for.is_some() {
            (440.0, 2.0)
        } else {
            (760.0, 1.0)
        };
        winit::dpi::LogicalSize::new(w, 68.0 + 20.0 * hint_lines + 38.0 * n)
    }

    pub(crate) fn is_password(&self) -> bool {
        self.password_for.is_some()
    }

    /// ★ 모달인가(사용자 mac 09-21 "비밀번호 창은 최상위 모달 — Enter/버튼 전에는 다른 기능을 쓸 수 없게"): 비밀번호 모드일 때.
    /// 접속 창·파일 창과 같은 길(`App::sync_modal` + 사건 가드 + 맥 자식 창). 변수 입력 창까지 넓히려면 이 판정만 바꾼다.
    pub(crate) fn is_modal(&self) -> bool {
        self.is_open() && self.password_for.is_some()
    }

    /// 입력 격자를 연다(이미 열려 있으면 내용을 바꾼다).
    pub(crate) fn open(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        owner: Option<&Window>,
        needs: Vec<InputNeed>,
        sess: u64,
        dialect: Dialect,
    ) {
        self.wipe_if_password();
        self.run_btn.set_label(t(Msg::BtnRunInputs));
        self.sess = sess;
        self.dialect = dialect;
        self.rows = needs
            .into_iter()
            .map(|need| {
                let mut tb = TextBox::new(match need.kind {
                    InputKind::Bind => "NULL",
                    InputKind::Macro => "",
                });
                // `ACCEPT`(T-153): DEFAULT = 미리 채운다 · HIDE = 가린다.
                if let Some(d) = &need.default {
                    tb.set_text(d);
                }
                tb.set_masked(need.hide);
                let ty = (need.kind == InputKind::Bind).then(type_combo);
                Row { tb, need, ty }
            })
            .collect();
        self.focus = 0;
        self.sync_focus();
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &format!("Nexa SQL - {}", t(Msg::WinInputs)));
            let _ = w.request_inner_size(self.desired_size());
            crate::winfocus::focus(w);
            self.redraw();
            return;
        }
        let size = self.desired_size();
        let attrs = Window::default_attributes()
            .with_title(format!("Nexa SQL - {}", t(Msg::WinInputs)))
            .with_theme(theme)
            .with_resizable(true)
            .with_inner_size(size);
        let mut attrs = crate::winfocus::owned_by(crate::icon::with_icon(attrs), owner);
        // 메인 창 가운데쯤(실행한 자리에서 눈이 멀리 가지 않게).
        attrs = crate::wingeom::centered_over(attrs, owner, size.width, 3);
        // 가린 칸이 있으면 Linux IME 감시를 창보다 먼저(첫 포커스의 모드 통지를 받아 초기값으로).
        if self.rows.iter().any(|r| r.need.hide) {
            self.ime_hint.window_opened();
        }
        let Ok(win) = el.create_window(crate::winfocus::attrs_headless(attrs)) else {
            self.ime_hint.window_closed();
            return;
        };
        let win = Rc::new(win);
        self.scale = win.scale_factor() as f32;
        self.surface = crate::present::Presenter::new(win.clone()).ok();
        // 앱 조합 모드(T-139)면 IME를 붙이지 않는다 — raw 자모를 받아 상자가 직접 조합한다.
        win.set_ime_allowed(crate::input::system_ime());
        crate::winfocus::focus(&win);
        self.window = Some(win);
        self.redraw();
    }

    /// 비밀번호 모드였으면 입력란(본문·되돌리기 기록·조합 글)을 0으로 덮어쓰고 모드를 끝낸다.
    fn wipe_if_password(&mut self) {
        if self.password_for.take().is_some() {
            for r in &mut self.rows {
                r.tb.wipe();
            }
        }
    }

    /// Enter·실행 버튼 — 보통은 값 목록 · 비밀번호 모드는 `Secret`(입력란은 꺼내는 즉시 지운다).
    fn submit(&mut self) -> InputWinAction {
        if self.password_for.is_some() {
            let s = self
                .rows
                .first_mut()
                .map(|r| r.tb.take_secret_text())
                .unwrap_or_default();
            return InputWinAction::Password(nsql_core::Secret::new(s));
        }
        InputWinAction::Run(self.values())
    }

    pub(crate) fn close(&mut self) {
        self.wipe_if_password();
        self.ime_hint.window_closed();
        self.surface = None;
        self.window = None;
        for r in &mut self.rows {
            r.tb.set_focused(false);
        }
        self.rows.clear();
        for b in [&mut self.run_btn, &mut self.skip_btn, &mut self.cancel_btn] {
            b.clear_transient();
        }
    }

    pub(crate) fn window(&self) -> Option<&Window> {
        self.window.as_deref()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    /// 자체 시험 덤프(기동 명령 `input.dump:<파일>` · 10-10 D-272 E2E): 첫 줄 `open=<열림>|password=<비밀번호 모드>` · 둘째 줄부터
    /// `bind|이름` / `macro|이름`(스크립트 표기 · 줄 번호).
    pub(crate) fn dump_text(&self) -> String {
        let mut out = format!(
            "open={}|password={}\n",
            self.is_open(),
            self.password_for.is_some()
        );
        for r in &self.rows {
            let kind = match r.need.kind {
                InputKind::Bind => "bind",
                InputKind::Macro => "macro",
            };
            let ty = r.chosen_type().unwrap_or(VarType::Auto);
            let preview = nsql_script::input_preview(r.need.kind, &r.tb.text(), &ty, self.dialect);
            out.push_str(&format!(
                "{kind}|{}|line={}|type={}|preview={preview}\n",
                r.need.name,
                r.need.line,
                ty.sql_name()
            ));
        }
        out
    }

    pub(crate) fn is(&self, id: WindowId) -> bool {
        self.window.as_ref().is_some_and(|w| w.id() == id)
    }

    pub(crate) fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 포커스는 입력란 하나에만(포커스 규칙: 한 창에 링 ≤ 1).
    fn sync_focus(&mut self) {
        let f = self.focus;
        for (i, r) in self.rows.iter_mut().enumerate() {
            r.tb.set_focused(i == f);
        }
    }

    fn values(&self) -> Vec<(InputKind, String, String, Option<VarType>)> {
        self.rows
            .iter()
            .map(|r| {
                (
                    r.need.kind,
                    r.need.name.clone(),
                    r.tb.display_text(),
                    r.chosen_type(),
                )
            })
            .collect()
    }

    /// 어떤 타입 콤보가 열려 있는가(열린 콤보가 사건을 먼저 받는다 · 접속 창과 같은 규칙).
    fn open_combo(&mut self) -> Option<&mut Combo> {
        self.rows
            .iter_mut()
            .filter_map(|r| r.ty.as_mut())
            .find(|c| c.is_open())
    }

    /// 자체 시험용: 행 i의 타입 콤보 값을 고른다(기동 명령 · 키 주입 없이).
    pub(crate) fn pick_type_for_test(&mut self, i: usize, ty: &str) -> bool {
        match self.rows.get_mut(i).and_then(|r| r.ty.as_mut()) {
            Some(c) => {
                c.select_value(ty);
                true
            }
            None => false,
        }
    }

    pub(crate) fn set_ime_hint(&mut self, on: bool) {
        self.ime_hint.set_enabled(on);
        self.redraw();
    }

    /// 포커스인 가린 칸(비밀번호 · `ACCEPT … HIDE`) — IME 안내가 붙을 자리.
    fn hidden_box(&self) -> Option<Rect> {
        self.rows
            .get(self.focus)
            .filter(|r| r.need.hide)
            .map(|r| r.tb.bounds())
    }

    /// IME 안내(가린 칸 포커스 동안 주기 조회 · 라틴이면 즉시 숨김) → 다시 그림 · 다음 깨울 시각.
    pub(crate) fn tick(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        let bx = self.hidden_box();
        let hwnd = self.window.as_deref().and_then(crate::winfocus::hwnd);
        let (changed, next) = self.ime_hint.tick(hwnd, bx, now);
        if changed {
            self.redraw();
        }
        next
    }

    /// 자체 시험(09-27): IME 안내가 지금 보이는가(`ime.dump`).
    pub(crate) fn ime_hint_visible(&self) -> bool {
        self.ime_hint.is_shown()
    }

    /// 자체 시험: 안내를 즉시 다시 판정(`ime.fake` 뒤).
    pub(crate) fn ime_repoll(&mut self) {
        self.note_hidden_input();
    }

    /// 가린 칸에 글자가 들어왔다 → IME 안내 즉시 갱신.
    fn note_hidden_input(&mut self) {
        let bx = self.hidden_box();
        let hwnd = self.window.as_deref().and_then(crate::winfocus::hwnd);
        if self
            .ime_hint
            .poll(hwnd, bx, std::time::Instant::now(), true)
        {
            self.redraw();
        }
    }

    pub(crate) fn handle(&mut self, ev: &WindowEvent) -> InputWinAction {
        let mut inv = Invalidations::default();
        match ev {
            WindowEvent::CloseRequested => return InputWinAction::Cancel,
            WindowEvent::RedrawRequested => return InputWinAction::Paint,
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
                self.redraw();
            }
            WindowEvent::Focused(false) => {
                for b in [&mut self.run_btn, &mut self.skip_btn, &mut self.cancel_btn] {
                    b.clear_transient();
                }
                self.redraw();
            }
            WindowEvent::ModifiersChanged(m) => {
                if nexa_ctl::draw::set_show_full(m.state().alt_key()) {
                    self.redraw();
                }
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
                for r in &mut self.rows {
                    r.tb.on_event(&mv, &mut inv);
                    if let Some(c) = r.ty.as_mut() {
                        c.on_event(&mv, &mut inv);
                    }
                }
                for b in [&mut self.run_btn, &mut self.skip_btn, &mut self.cancel_btn] {
                    b.on_event(&mv, &mut inv);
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
                // ★ 열린 타입 콤보가 있으면 그것이 먼저(모달 · 바깥 클릭 = 닫고 그대로).
                if let Some(c) = self.open_combo() {
                    c.on_event(&e, &mut inv);
                    self.redraw();
                    return InputWinAction::None;
                }
                if !up {
                    for r in &mut self.rows {
                        if let Some(c) = r.ty.as_mut() {
                            if c.bounds().contains(p) {
                                c.on_event(&e, &mut inv);
                                self.redraw();
                                return InputWinAction::None;
                            }
                        }
                    }
                }
                let menu_row = self.rows.iter().position(|r| r.tb.popup_open());
                if !up && menu_row.is_none() {
                    if let Some(i) = self.rows.iter().position(|r| r.tb.bounds().contains(p)) {
                        self.focus = i;
                        self.sync_focus();
                    }
                }
                // 마우스 라우팅 규칙: 누름은 커서 아래 컨트롤에만 · 뗌은 전부(눌림 상태 해제) · 편집 메뉴가 뜬 상자는 메뉴 클릭도(10-13).
                for (i, r) in self.rows.iter_mut().enumerate() {
                    if up || r.tb.bounds().contains(p) || menu_row == Some(i) {
                        r.tb.on_event(&e, &mut inv);
                    }
                }
                for b in [&mut self.run_btn, &mut self.skip_btn, &mut self.cancel_btn] {
                    if up || b.bounds().contains(p) {
                        b.on_event(&e, &mut inv);
                    }
                    // 버튼은 누르면 스스로 포커스를 켠다 — 이 창의 포커스는 입력란 것이다.
                    b.set_focused(false);
                }
                self.redraw();
                if self.run_btn.take_clicked() {
                    return self.submit();
                }
                if self.skip_btn.take_clicked() {
                    return InputWinAction::Skip;
                }
                if self.cancel_btn.take_clicked() {
                    return InputWinAction::Cancel;
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if let Some(r) = self.rows.get_mut(self.focus) {
                    r.tb.set_preedit("", &mut inv);
                    for c in text.chars().filter(|c| !c.is_control()) {
                        r.tb.on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
                    }
                }
                if !text.is_empty() {
                    crate::imestate::note_input(false);
                }
                self.note_hidden_input();
                self.redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                if crate::input::trace_ime() {
                    eprintln!("[ime] pw-win preedit={text:?}");
                }
                if let Some(r) = self.rows.get_mut(self.focus) {
                    r.tb.set_preedit(text, &mut inv);
                }
                if !text.is_empty() {
                    crate::imestate::note_input(false);
                    self.note_hidden_input();
                }
                self.redraw();
            }
            WindowEvent::KeyboardInput { event: kev, .. } if kev.state == ElementState::Pressed => {
                // 진단(`NSQL_TRACE_IME=1` · 09-27 Linux 한/영 토글 키가 이 창에 오는지): 논리 키·물리 키·글자.
                if crate::input::trace_ime() {
                    eprintln!(
                        "[ime] pw-win key logical={:?} physical={:?} text={:?}",
                        kev.logical_key, kev.physical_key, kev.text
                    );
                }
                // Linux 한/영 토글 키(입력기가 삼키지 않고 넘겨준 경우): 즉시 안내를 뒤집는다(사용자 09-27 "전환 즉시").
                // ibus-hangul `switch-keys` = Hangul(이 자판에서는 물리 AltRight · 논리 Alt) · Shift+space(실측 09-27).
                let toggle = matches!(kev.logical_key.as_ref(), Key::Named(NamedKey::HangulMode))
                    || matches!(kev.physical_key, PhysicalKey::Code(KeyCode::AltRight))
                    || (self.shift
                        && matches!(kev.logical_key.as_ref(), Key::Named(NamedKey::Space)));
                if toggle && cfg!(all(unix, not(target_os = "macos"))) {
                    // 감시(ibus 패널 엿듣기)가 돌면 그것이 원천 — 키로 뒤집으면 두 번 뒤집혀 원상복구된다(09-27 실기).
                    #[cfg(all(unix, not(target_os = "macos")))]
                    if !crate::imewatch::running() {
                        let latin_now = crate::imestate::current(None).is_none_or(|s| s.latin);
                        crate::imestate::note_toggle(latin_now);
                    }
                    self.note_hidden_input();
                    self.redraw();
                    return InputWinAction::None;
                }
                // 열린 타입 콤보 = 키도 그쪽(↑↓ · Enter 확정 · Esc 닫기).
                if self.open_combo().is_some() {
                    let ke = match kev.logical_key.as_ref() {
                        Key::Named(NamedKey::ArrowDown) => Some(nexa_ctl::Key::Down),
                        Key::Named(NamedKey::ArrowUp) => Some(nexa_ctl::Key::Up),
                        Key::Named(NamedKey::Enter) => Some(nexa_ctl::Key::Enter),
                        Key::Named(NamedKey::Escape) => Some(nexa_ctl::Key::Escape),
                        _ => None,
                    };
                    if let (Some(key), Some(c)) = (ke, self.open_combo()) {
                        c.on_event(
                            &InputEvent::Key {
                                key,
                                shift: false,
                                primary: false,
                            },
                            &mut inv,
                        );
                    }
                    self.redraw();
                    return InputWinAction::None;
                }
                match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => return InputWinAction::Cancel,
                    Key::Named(NamedKey::Enter) => return self.submit(),
                    Key::Named(NamedKey::Tab) | Key::Named(NamedKey::ArrowDown)
                        if !self.rows.is_empty() =>
                    {
                        let n = self.rows.len();
                        self.focus = if self.shift
                            && !matches!(kev.logical_key.as_ref(), Key::Named(NamedKey::ArrowDown))
                        {
                            (self.focus + n - 1) % n
                        } else {
                            (self.focus + 1) % n
                        };
                        self.sync_focus();
                        self.redraw();
                        return InputWinAction::None;
                    }
                    Key::Named(NamedKey::ArrowUp) if !self.rows.is_empty() => {
                        let n = self.rows.len();
                        self.focus = (self.focus + n - 1) % n;
                        self.sync_focus();
                        self.redraw();
                        return InputWinAction::None;
                    }
                    Key::Character(_)
                        if self.primary && crate::input::shortcut_letter(kev) == Some('v') =>
                    {
                        let secret = self.password_for.is_some();
                        if let (Some(mut text), Some(r)) =
                            (crate::clipboard::read_text(), self.rows.get_mut(self.focus))
                        {
                            // 한 줄 입력란 — 첫 줄만.
                            let mut line = text.lines().next().unwrap_or("").to_string();
                            r.tb.paste(&line, &mut inv);
                            // 비밀번호를 붙여 넣었으면 우리가 뜬 사본은 바로 지운다(클립보드 자체는 사용자의 것 — 건드리지 않는다).
                            if secret {
                                nsql_core::secret::wipe_string(&mut line);
                                nsql_core::secret::wipe_string(&mut text);
                            }
                        }
                        self.redraw();
                        return InputWinAction::None;
                    }
                    _ => {}
                }
                if let Some(e) = crate::input::text_key_event(
                    kev,
                    self.shift,
                    self.primary,
                    crate::input::TextKeys::Line,
                ) {
                    let typed = matches!(e, InputEvent::Char { c, .. } if !c.is_control());
                    if let Some(r) = self.rows.get_mut(self.focus) {
                        r.tb.on_event(&e, &mut inv);
                    }
                    if typed {
                        // 일반 키 글자 = 영문 모드(엔진 안 한/영 토글 보정 · Linux).
                        crate::imestate::note_input(true);
                        self.note_hidden_input();
                    }
                    self.redraw();
                }
            }
            _ => {}
        }
        InputWinAction::None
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
            // 안내 — 비밀번호 모드 = 두 줄(1 = 누구의 비밀번호인지 · 2 = 짧은 보관 문구: 금고가 켜져 있으면 "종료할 때까지 암호화해
            // 기억" · 꺼져 있으면 "이번 접속에만" · 거부됐으면 그 사실) · 입력 창 = 한 줄.
            let hint_lines: Vec<(String, nexa_gfx::Color)> = match &self.password_for {
                Some(target) => {
                    let note = if self.password_rejected {
                        Msg::PasswordHintRejected
                    } else if self.password_remember {
                        Msg::PasswordHintSession
                    } else {
                        Msg::PasswordHintOnce
                    };
                    vec![
                        (target.clone(), th.text),
                        (t(note).to_string(), th.text_dim),
                    ]
                }
                None => vec![(t(Msg::InputsHint).to_string(), th.text_dim)],
            };
            let clip = Rect::new(0, 0, wi, hi);
            for (i, (line, color)) in hint_lines.iter().enumerate() {
                dc.text(pad, pad + th_txt * i as i32, clip, line, *color);
            }
            let row_h = th_txt + px(12.0);
            let gap = px(6.0);
            // 이름 열 폭 = 가장 긴 "접두 + 이름" · 종류 표시는 이름 뒤 흐린 글.
            // `ACCEPT … PROMPT 글`이면 그 글을(끝의 `:`·공백은 떼고) 이름 뒤에 붙인다.
            let pw_mode = self.password_for.is_some();
            let label = |r: &Row| {
                if pw_mode {
                    return t(Msg::LblPassword).to_string();
                }
                let base = match r.need.kind {
                    InputKind::Bind => format!(":{}", r.need.name),
                    InputKind::Macro => format!("&{}", r.need.name),
                };
                match r
                    .need
                    .prompt
                    .as_deref()
                    .map(|p| p.trim().trim_end_matches(':').trim())
                {
                    Some(p) if !p.is_empty() => format!("{base}  {p}"),
                    _ => base,
                }
            };
            let name_w = self
                .rows
                .iter()
                .map(|r| dc.text_width(&label(r)))
                .max()
                .unwrap_or(0)
                // `clamp(lo, hi)`는 lo > hi면 패닉한다 — 창을 160 px(배율 1)보다 좁히면 `wi / 2 < px(80)`(크기 조절 창 · 최소 크기 없음).
                .max(px(80.0))
                .min((wi / 2).max(0));
            let btn_h = th_txt + px(14.0);
            let btn_y = hi - pad - btn_h;
            let mut y = pad + th_txt * hint_lines.len() as i32 + px(10.0);
            let inv = &mut Invalidations::default();
            for r in &mut self.rows {
                if y + row_h > btn_y - gap {
                    break; // 창보다 많은 줄은 그리지 않는다(창을 키우면 보인다 · 12줄까지는 열 때 맞춘다).
                }
                let text = label(r);
                dc.text(
                    pad,
                    y + (row_h - th_txt) / 2,
                    Rect::new(0, 0, wi, hi),
                    &text,
                    th.text,
                );
                let mut x = pad + name_w + px(10.0);
                // 타입 콤보(바인드 행만 · T-153) → 값 → 미리보기(흐린 글 · 서버에 가는 모양).
                let combo_w = px(120.0);
                let preview_w = if pw_mode { 0 } else { px(190.0) };
                if let Some(c) = r.ty.as_mut() {
                    c.set_scale(s);
                    c.set_bounds(Rect::new(x, y, combo_w, row_h), inv);
                    c.paint(&mut dc, th);
                    x += combo_w + px(6.0);
                }
                r.tb.set_scale(s);
                let tb_w = (wi - x - pad - preview_w - if preview_w > 0 { px(8.0) } else { 0 })
                    .max(px(80.0));
                r.tb.set_bounds(Rect::new(x, y, tb_w, row_h), inv);
                r.tb.paint(&mut dc, th);
                if preview_w > 0 {
                    let ty = r.chosen_type().unwrap_or(VarType::Auto);
                    let preview =
                        nsql_script::input_preview(r.need.kind, &r.tb.text(), &ty, self.dialect);
                    dc.select_font(FontSlot::Status, false);
                    let px0 = x + tb_w + px(8.0);
                    let clip = Rect::new(px0, y, (wi - pad - px0).max(0), row_h);
                    let shown = nexa_ctl::draw::ellipsize_middle(&mut dc, &preview, clip.w);
                    dc.text(px0, y + (row_h - th_txt) / 2, clip, &shown, th.text_dim);
                    dc.select_font(FontSlot::Base, false);
                }
                y += row_h + gap;
            }
            // 열린 콤보의 드롭다운은 맨 위에(다른 행을 덮는다).
            for r in &mut self.rows {
                if let Some(c) = r.ty.as_ref().filter(|c| c.is_open()) {
                    c.paint(&mut dc, th);
                }
            }
            // 버튼(오른쪽 정렬: Cancel · Skip · Run).
            let bw = px(96.0);
            let mut bx = wi - pad - bw;
            for (k, b) in [&mut self.run_btn, &mut self.skip_btn, &mut self.cancel_btn]
                .into_iter()
                .enumerate()
            {
                b.set_scale(s);
                // 비밀번호에는 "건너뛰기"가 없다(빈 비밀번호는 접속 문자열의 `user:@host`로 명시한다).
                if pw_mode && k == 1 {
                    b.set_bounds(Rect::default(), inv);
                    continue;
                }
                b.set_bounds(Rect::new(bx, btn_y, bw, btn_h), inv);
                b.paint(&mut dc, th);
                bx -= bw + px(8.0);
            }
            // IME 안내(맨 위 · 팝업 층).
            self.ime_hint.paint(&mut dc, th, Rect::new(0, 0, wi, hi), s);
        }
        let _ = buf.present();
        self.surface = Some(surface);
    }
}
