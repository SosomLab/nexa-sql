//! ★ **SQL Preview 모달 창**(docs/83 §4 · 09-25 · 사용자 "선택된 내용을 모달 방식으로 별도 팝업 · 미니맵 없는 편집 모드 · 하단에
//! 새로고침 · 파일로 저장 · 편집기에서 열기 · 복사 · 닫기"). 탐색기 ▸ Generate SQL의 결과를 보여 준다.
//!
//! 창 골격은 변수 입력 창(`input_win.rs`)과 같다(winit 창 + `Presenter` · 포커스 ≤ 1 · 마우스는 커서 아래 컨트롤에만 · Esc = 닫기).
//! 본문 = nexa-ctl `TextBox`(다중 줄 · SQL 하이라이트 · 줄 번호 · **미니맵 끔** · 편집 가능). "새로고침"은 호스트가 같은 `GenSpec`을
//! 메타 세션에 다시 보내 본문을 바꾼다 · 파일로 저장은 파일 창(`FilePurpose::SqlPreview`) · 편집기에서 열기 = 새 탭 + 이 창 닫기.

use crate::grid::ValueReq;
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::gridedit::RowRef;
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::IconImage;
use nexa_ctl::theme::{FontPrefs, Theme};
use nexa_ctl::{
    Button, Checkbox, Control, InputEvent, Invalidations, RadioGroup, RadioOption, TextBox, Widget,
};
use nexa_gfx::image::{self as gfx_image, ImageKind};
use nexa_gfx::{Font, Surface};
use nsql_catalog::{GenOpts, GenSpec};
use nsql_i18n::{t, tf, Msg};
use nsql_script::ConnectSpec;
use std::rc::Rc;
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SqlPrevAction {
    None,
    Paint,
    /// 값 모드: 본문(글)을 그 셀에 반영(87 §5 · CLOB 편집 → 커밋은 그리드 적용). `null` = NULL 상태로 반영(글 무시 · 설계 B).
    ApplyCell {
        row: RowRef,
        col: usize,
        text: String,
        null: bool,
    },
    /// 값 모드: 파일에서 넣기(호스트가 열기 창 · `FilePurpose::CellValue`).
    LoadFile,
    /// 값 모드: 파일로 저장(바이트 그대로 · `FilePurpose::CellValue`).
    SaveValue,
    /// 값 모드 보기 전환(창 안에서 처리).
    Mode(ValueMode),
    /// 같은 spec으로 다시 생성(호스트 → 탐색기 → 메타 세션).
    Refresh,
    /// ★ 적용 미리보기(테이블 구조 편집기 119 · 11-27): [적용] — 호스트가 본 스크립트 그대로 실행하고 창을 닫는다.
    Execute,
    /// 파일 창(저장)을 연다.
    Save,
    /// 본문을 새 편집기 탭으로(제목 = 파일 이름) · 창은 닫는다.
    OpenEditor,
    /// 선택(없으면 전부)을 클립보드로.
    Copy,
    Close,
}

/// 값 모드의 보기.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueMode {
    Text,
    Hex,
    Image,
}

/// ★ 값 창의 값 상태 3택(사용자 10-12 설계 B): NULL · 빈 문자열(길이 0 · NULL과 다름) · 값(본문 글).
/// 글자 "NULL"을 본문에 쓰지 않는다 — 상태로 보이고 상태로 저장한다(Oracle = 빈 문자열 상태 없음).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nullness {
    Null,
    Empty,
    Value,
}

/// 값 모드 상태(87 §5): 셀 하나 · 보기 · 풀어 둔 이미지.
struct ValueState {
    v: ValueReq,
    mode: ValueMode,
    /// 값 상태 3택(설계 B).
    nullness: Nullness,
    kind: ImageKind,
    img: Option<IconImage>,
    img_err: Option<String>,
    /// 표시 상한(`grid.lob_view_max_mb`) — 넘으면 앞부분만 16진수로.
    max_bytes: usize,
    image_on: bool,
    /// 값의 글을 지금 본문(`tb`)이 들고 있다 = `v.text`는 비어 있다(T-555 · 긴 값의 사본을 둘 들지 않는다).
    /// 본문을 다른 것(16진수 · 빈 상태)으로 바꾸기 전에 [`SqlPrevWin::stash_value_text`]로 되찾는다.
    tb_holds: bool,
}

const CB_MSGS: [Msg; 5] = [
    Msg::GenOptQualified,
    Msg::GenOptCompact,
    Msg::GenOptFull,
    Msg::GenOptSepFk,
    Msg::GenOptFormat,
];
const BTN_MSGS: [Msg; 5] = [
    Msg::SpBtnRefresh,
    Msg::SpBtnSave,
    Msg::SpBtnOpen,
    Msg::SpBtnCopy,
    Msg::SpBtnClose,
];
const BTN_ACTS: [SqlPrevAction; 5] = [
    SqlPrevAction::Refresh,
    SqlPrevAction::Save,
    SqlPrevAction::OpenEditor,
    SqlPrevAction::Copy,
    SqlPrevAction::Close,
];

pub(crate) struct SqlPrevWin {
    window: Option<Rc<Window>>,
    surface: Option<crate::present::Presenter>,
    scale: f32,
    cursor: (i32, i32),
    shift: bool,
    primary: bool,
    tb: TextBox,
    /// 새로고침 · 파일로 저장 · 편집기에서 열기 · 복사 · 닫기(사용자 순서) — 값 모드는 다른 묶음(`set_buttons`).
    btns: Vec<Button>,
    labels: Vec<String>,
    /// 버튼마다 동작(라벨과 나란히).
    acts: Vec<SqlPrevAction>,
    /// 값 모드(없으면 SQL 미리보기/일반 글).
    value: Option<ValueState>,
    /// ★ 생성 옵션 체크박스(DBeaver "Settings" · 사용자 09-25): 정규화 이름 · 간결 · 전체 DDL · FK 분리 — 바꾸면 다시 생성.
    cbs: Vec<Checkbox>,
    cb_labels: Vec<String>,
    /// ★ 값 모드 상태 3택 라디오(사용자 10-12: "NULL · 빈 문자열 · 값은 하나만 고르는 라디오 · 버튼 줄 위") — 편집 가능한 글 셀일 때만.
    radio: Option<RadioGroup>,
    /// 지금 보이는 문장의 생성 사양(새로고침용) · 어느 서버 칸에서 왔는가.
    pub(crate) spec: Option<GenSpec>,
    pub(crate) server: Option<ConnectSpec>,
    title: String,
    /// 본문 위 한 줄 안내(오류 · 생성 중 …).
    note: (String, bool),
    /// ★ 적용 미리보기가 서버 확인을 기다리는 중(사용자 11-28): 창은 먼저 뜨고 [적용]은 확인이 끝나야 켜진다.
    apply_wait: bool,
}

impl SqlPrevWin {
    pub(crate) fn new() -> Self {
        let mut tb = TextBox::new("").with_multiline();
        tb.set_line_numbers(true);
        tb.set_minimap(false);
        SqlPrevWin {
            window: None,
            surface: None,
            scale: 1.0,
            cursor: (0, 0),
            shift: false,
            primary: false,
            tb,
            btns: BTN_MSGS.iter().map(|m| Button::new(t(*m))).collect(),
            labels: BTN_MSGS.iter().map(|m| t(*m).to_string()).collect(),
            acts: BTN_ACTS.to_vec(),
            value: None,
            cbs: CB_MSGS
                .iter()
                .map(|m| Checkbox::new(t(*m), false))
                .collect(),
            cb_labels: CB_MSGS.iter().map(|m| t(*m).to_string()).collect(),
            radio: None,
            spec: None,
            server: None,
            title: String::new(),
            note: (String::new(), false),
            apply_wait: false,
        }
    }

    fn desired_size(&self) -> winit::dpi::LogicalSize<f64> {
        winit::dpi::LogicalSize::new(820.0, 560.0)
    }

    /// 체크박스 ↔ 옵션.
    fn cbs_from_opts(&mut self, o: GenOpts) {
        let vals = [o.qualified, o.compact, o.full_ddl, o.separate_fk, o.format];
        for (cb, v) in self.cbs.iter_mut().zip(vals) {
            cb.set_checked(v);
        }
    }

    pub(crate) fn opts(&self) -> GenOpts {
        self.spec.as_ref().map_or_else(GenOpts::default, |s| s.opts)
    }

    /// 열기(이미 열려 있으면 본문·제목만 바꾼다).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        owner: Option<&Window>,
        spec: GenSpec,
        server: Option<ConnectSpec>,
        text: Result<String, String>,
        tb: TextBox,
    ) {
        self.title = format!("{} - {}", t(Msg::WinSqlPreview), spec.title());
        self.cbs_from_opts(spec.opts);
        self.spec = Some(spec);
        self.server = server;
        // ★ 편집기 탭과 같은 상자(`Editors::preview_box` · 미니맵·거터 표식만 끔 · 사용자 09-25).
        self.tb = tb;
        // 미리보기 = 읽기 전용(사용자 09-26): 선택·복사·스크롤만 · 잘라내기·붙여넣기·실행 취소는 막는다(메뉴도 비활성 = nexa-ctl `EditMenuCaps.read_only`).
        self.tb.set_read_only(true);
        self.tb.set_popup_deferred(true);
        self.tb.goto_line(1);
        self.tb.set_minimap(false);
        self.set_result(text);
        self.tb.set_focused(true);
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &format!("Nexa SQL - {}", self.title));
            crate::winfocus::focus(w);
            self.redraw();
            return;
        }
        let size = self.desired_size();
        let attrs = Window::default_attributes()
            .with_title(format!("Nexa SQL - {}", self.title))
            .with_theme(theme)
            .with_resizable(true)
            .with_inner_size(size);
        let mut attrs = crate::winfocus::owned_by(crate::icon::with_icon(attrs), owner);
        attrs = crate::wingeom::centered_over(attrs, owner, size.width, 4);
        let Ok(win) = el.create_window(crate::winfocus::attrs_headless(attrs)) else {
            return;
        };
        let win = Rc::new(win);
        self.scale = win.scale_factor() as f32;
        self.surface = crate::present::Presenter::new(win.clone()).ok();
        win.set_ime_allowed(crate::input::system_ime());
        crate::winfocus::focus(&win);
        self.window = Some(win);
        self.redraw();
    }

    /// ★ 생성 사양 없는 **읽기 전용 글 창**(그리드 편집 SQL 미리보기 · 셀 값 보기 · docs/87) — 새로고침은 아무것도 안 한다.
    pub(crate) fn open_plain(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        owner: Option<&Window>,
        title: String,
        text: String,
        tb: TextBox,
    ) {
        self.title = title;
        self.spec = None;
        self.server = None;
        self.value = None;
        self.set_buttons(&BTN_MSGS, &BTN_ACTS);
        self.tb = tb;
        self.tb.set_read_only(true);
        self.tb.set_popup_deferred(true);
        self.tb.set_minimap(false);
        self.set_result(Ok(text));
        self.tb.goto_line(1);
        self.tb.set_focused(true);
        self.ensure_window(el, theme, owner);
    }

    /// ★ **적용 미리보기**(119 F-9 ③ "미리보기 없이 적용 없음"): 읽기 전용 글 창 + [적용][복사][닫기] — 사용자가 본 스크립트가
    /// 곧 실행되는 스크립트다([`SqlPrevAction::Execute`]).
    pub(crate) fn open_apply(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        owner: Option<&Window>,
        title: String,
        text: String,
        tb: TextBox,
    ) {
        self.open_plain(el, theme, owner, title, text, tb);
        // 적용 미리보기는 고칠 수 있다(D-317): [적용]은 창에 남은 글을 실행한다 — 서버 확인을 기다리는 동안은 읽기 전용
        // (확인이 끝나면 머리 주석이 채워진 글로 바뀌므로 그 전에 고친 것은 잃는다).
        self.tb.set_read_only(false);
        self.set_buttons(
            &[Msg::SpBtnApply, Msg::SpBtnCopy, Msg::SpBtnClose],
            &[
                SqlPrevAction::Execute,
                SqlPrevAction::Copy,
                SqlPrevAction::Close,
            ],
        );
        self.redraw();
    }

    /// ★ 방금 띄운 적용 미리보기를 **서버 확인 대기**로 둔다(사용자 11-28): [적용] 끔 · 읽기 전용 · 안내 줄.
    pub(crate) fn apply_hold(&mut self) {
        self.apply_wait = true;
        self.tb.set_read_only(true);
        if let Some(b) = self.btns.first_mut() {
            b.set_enabled(false);
        }
        self.note = (t(Msg::TbeApplyChecking).to_string(), false);
        self.redraw();
    }

    /// 적용 미리보기의 [적용] 상태(자체 시험 덤프용): 적용 미리보기가 아니면 None · 서버 확인 대기·막힘 = `off` · 켜짐 = `on`.
    pub(crate) fn apply_state(&self) -> Option<&'static str> {
        (self.acts.first() == Some(&SqlPrevAction::Execute)).then_some(if self.apply_wait {
            "off"
        } else {
            "on"
        })
    }

    /// 적용 미리보기가 서버 확인을 기다리는가.
    pub(crate) fn apply_waiting(&self) -> bool {
        self.window.is_some() && self.apply_wait
    }

    /// 서버 확인이 끝났다 — 검사 결과가 든 글로 바꾸고 [적용]을 켠다.
    pub(crate) fn apply_ready(&mut self, text: String) {
        if !self.apply_waiting() {
            return;
        }
        self.apply_wait = false;
        self.set_result(Ok(text));
        self.tb.set_read_only(false);
        if let Some(b) = self.btns.first_mut() {
            b.set_enabled(true);
        }
        self.redraw();
    }

    /// 서버 확인이 적용을 막았다(연 뒤 서버에서 바뀜 · 읽기 실패) — 까닭을 안내 줄에 빨갛게 · [적용]은 끝내 켜지 않는다.
    pub(crate) fn apply_blocked(&mut self, why: String) {
        if !self.apply_waiting() {
            return;
        }
        self.note = (why, true);
        self.redraw();
    }

    /// 버튼 묶음 교체(라벨 + 동작 나란히).
    fn set_buttons(&mut self, msgs: &[Msg], acts: &[SqlPrevAction]) {
        self.btns = msgs.iter().map(|m| Button::new(t(*m))).collect();
        self.labels = msgs.iter().map(|m| t(*m).to_string()).collect();
        self.acts = acts.to_vec();
        self.apply_wait = false;
    }

    /// ★ 값 보기 창(87 §5 · LOB): 글은 편집 가능(편집 가능 셀) · 이진은 16진수/이미지(PNG·BMP·GIF 미리보기) · 파일로 저장/넣기.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_value(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        owner: Option<&Window>,
        tb: TextBox,
        v: ValueReq,
        max_mb: usize,
        image_on: bool,
    ) {
        self.title = format!("{} - {}", t(Msg::WinGeValue), v.name);
        self.spec = None;
        self.server = None;
        self.tb = tb;
        self.tb.set_popup_deferred(true);
        self.tb.set_minimap(false);
        self.tb.set_line_numbers(true);
        let max_bytes = max_mb.max(1).saturating_mul(1024 * 1024);
        let kind = v
            .bytes
            .as_deref()
            .map_or(ImageKind::Unknown, gfx_image::sniff);
        let mode = if v.bytes.is_some() {
            if image_on && kind.decodable() {
                ValueMode::Image
            } else {
                ValueMode::Hex
            }
        } else {
            ValueMode::Text
        };
        // 처음 상태 = 셀의 지금 값(NULL → NULL · 빈 글 → 빈 문자열 · 그 밖 → 값).
        let nullness = if v.is_null {
            Nullness::Null
        } else if v.text.is_empty() && v.bytes.is_none() {
            Nullness::Empty
        } else {
            Nullness::Value
        };
        self.value = Some(ValueState {
            v,
            mode,
            nullness,
            kind,
            img: None,
            img_err: None,
            max_bytes,
            image_on,
            tb_holds: false,
        });
        self.decode_image();
        self.refresh_value_view();
        self.tb.goto_line(1);
        self.tb.set_focused(true);
        self.ensure_window(el, theme, owner);
    }

    /// 창 만들기/올리기(일반·값 모드 공통).
    fn ensure_window(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        owner: Option<&Window>,
    ) {
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &format!("Nexa SQL - {}", self.title));
            crate::winfocus::focus(w);
            self.redraw();
            return;
        }
        let size = self.desired_size();
        let attrs = Window::default_attributes()
            .with_title(format!("Nexa SQL - {}", self.title))
            .with_theme(theme)
            .with_resizable(true)
            .with_inner_size(size);
        let mut attrs = crate::winfocus::owned_by(crate::icon::with_icon(attrs), owner);
        attrs = crate::wingeom::centered_over(attrs, owner, size.width, 4);
        let Ok(win) = el.create_window(crate::winfocus::attrs_headless(attrs)) else {
            return;
        };
        let win = Rc::new(win);
        self.scale = win.scale_factor() as f32;
        self.surface = crate::present::Presenter::new(win.clone()).ok();
        win.set_ime_allowed(crate::input::system_ime());
        crate::winfocus::focus(&win);
        self.window = Some(win);
        self.redraw();
    }

    /// 생성 결과 반영(새로고침 응답도 여기로) — 오류면 본문은 두고 안내 줄에 빨갛게.
    pub(crate) fn set_result(&mut self, r: Result<String, String>) {
        match r {
            Ok(text) => {
                self.tb.set_text(&text);
                // 열리면 캐럿 1행 1열(사용자 09-30 "DDL 생성 · 소스 열기 · 바디 열기 등 열리고 나면 1:1").
                self.tb.goto_line(1);
                self.note = (String::new(), false);
            }
            Err(e) => self.note = (e, true),
        }
        self.redraw();
    }

    pub(crate) fn set_note(&mut self, note: String) {
        self.note = (note, false);
        self.redraw();
    }

    pub(crate) fn text(&self) -> String {
        self.tb.text()
    }

    /// 안내 줄(자체 시험 덤프용).
    pub(crate) fn note_text(&self) -> &str {
        &self.note.0
    }

    /// 저장·탭 기본 이름(`OBJ_select.sql`).
    pub(crate) fn file_name(&self) -> String {
        if let Some(s) = &self.value {
            let ext = if s.v.bytes.is_some() {
                s.kind.ext()
            } else {
                "txt"
            };
            let row = match s.v.row {
                RowRef::Existing(r) => format!("{}", r + 1),
                RowRef::Inserted(k) => format!("new{}", k + 1),
            };
            return format!("{}_{row}.{ext}", s.v.name);
        }
        match &self.spec {
            Some(sp) => format!("{}.sql", sp.title()),
            None => "preview.sql".into(),
        }
    }

    /// 복사할 글 — 선택이 있으면 그것, 없으면 전부.
    pub(crate) fn copy_text(&self) -> String {
        let all = self.tb.text();
        match self.tb.selection() {
            Some((a, b)) if a != b => {
                let (a, b) = (a.min(b), a.max(b));
                all.chars().skip(a).take(b - a).collect()
            }
            _ => all,
        }
    }

    pub(crate) fn close(&mut self) {
        self.surface = None;
        self.window = None;
        self.value = None;
        self.apply_wait = false;
        self.tb.set_focused(false);
        for b in &mut self.btns {
            b.clear_transient();
        }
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

    /// 값 모드의 셀(호스트가 파일에서 넣기 결과를 돌려줄 때).
    pub(crate) fn value_cell(&self) -> Option<(RowRef, usize, bool)> {
        self.value.as_ref().map(|s| (s.v.row, s.v.col, s.v.binary))
    }

    /// 파일로 저장할 바이트(이진이면 그대로 · 글이면 UTF-8).
    pub(crate) fn value_bytes(&self) -> Vec<u8> {
        match self.value.as_ref() {
            Some(s) => match &s.v.bytes {
                Some(b) => b.clone(),
                None => self.tb.text().into_bytes(),
            },
            None => self.tb.text().into_bytes(),
        }
    }

    /// 파일에서 넣은 값을 창에도 반영(그리드는 호스트가 따로).
    pub(crate) fn replace_value(&mut self, bytes: Option<Vec<u8>>, text: Option<String>) {
        let Some(s) = self.value.as_mut() else { return };
        s.v.bytes = bytes;
        if let Some(t) = text {
            s.v.text = t;
            s.tb_holds = false;
        }
        s.kind =
            s.v.bytes
                .as_deref()
                .map_or(ImageKind::Unknown, gfx_image::sniff);
        s.mode = if s.v.bytes.is_some() {
            if s.image_on && s.kind.decodable() {
                ValueMode::Image
            } else {
                ValueMode::Hex
            }
        } else {
            ValueMode::Text
        };
        self.decode_image();
        self.refresh_value_view();
    }

    fn decode_image(&mut self) {
        let Some(s) = self.value.as_mut() else { return };
        s.img = None;
        s.img_err = None;
        if let Some(b) = &s.v.bytes {
            if s.image_on && s.kind.decodable() {
                if b.len() > s.max_bytes {
                    s.img_err = Some(tf(
                        Msg::LobTooBig,
                        &[&b.len().to_string(), &s.max_bytes.to_string()],
                    ));
                } else {
                    match gfx_image::decode(b, 64 * 1024 * 1024) {
                        Ok(i) => s.img = Some(i),
                        Err(e) => s.img_err = Some(e),
                    }
                }
            }
        }
    }

    /// 본문이 들고 있는 값의 글을 `v.text`로 되찾는다(편집분 포함) — 본문을 바꾸기 전에 부른다.
    fn stash_value_text(&mut self) {
        if let Some(s) = self.value.as_mut() {
            if s.tb_holds {
                s.v.text = self.tb.text();
                s.tb_holds = false;
            }
        }
    }

    /// 보기(글/16진수/이미지)에 맞춰 본문·버튼·안내 줄을 다시 놓는다.
    fn refresh_value_view(&mut self) {
        self.stash_value_text();
        let Some(s) = self.value.as_mut() else { return };
        let nullness = s.nullness;
        let empty_is_null = s.v.empty_is_null;
        let now_kind = s.v.now_kind;
        // 글 편집은 **값** 상태에서만(NULL·빈 문자열 상태는 본문이 비고 읽기 전용 · 안내 줄이 상태를 말한다 · 설계 B).
        let editable_text =
            s.v.editable && !s.v.binary && s.mode == ValueMode::Text && nullness == Nullness::Value;
        let (text, note) = match s.mode {
            ValueMode::Text => match nullness {
                Nullness::Null => (String::new(), t(Msg::SpNoteNull).to_string()),
                Nullness::Empty => (String::new(), t(Msg::SpNoteEmpty).to_string()),
                Nullness::Value => {
                    // 본문으로 옮긴다(복사하지 않는다) — 되찾는 것은 `stash_value_text`.
                    s.tb_holds = true;
                    (std::mem::take(&mut s.v.text), String::new())
                }
            },
            ValueMode::Hex => {
                let b = s.v.bytes.as_deref().unwrap_or(&[]);
                let shown = &b[..b.len().min(s.max_bytes)];
                let mut t = crate::grid::hex_dump(shown);
                let note = if b.len() > s.max_bytes {
                    t.push_str("…\n");
                    tf(
                        Msg::LobTruncated,
                        &[&s.max_bytes.to_string(), &b.len().to_string()],
                    )
                } else {
                    String::new()
                };
                (t, note)
            }
            ValueMode::Image => (
                String::new(),
                match (&s.img, &s.img_err) {
                    (Some(i), _) => tf(
                        Msg::LobImageInfo,
                        &[
                            s.kind.name(),
                            &i.w.to_string(),
                            &i.h.to_string(),
                            &s.v.bytes.as_ref().map_or(0, Vec::len).to_string(),
                        ],
                    ),
                    (None, Some(e)) => e.clone(),
                    _ => String::new(),
                },
            ),
        };
        let has_bytes = s.v.bytes.is_some();
        let can_image = has_bytes && s.image_on && s.kind.decodable();
        let editable = s.v.editable;
        let mode = s.mode;
        let mut msgs: Vec<Msg> = Vec::new();
        let mut acts: Vec<SqlPrevAction> = Vec::new();
        if has_bytes {
            msgs.push(Msg::SpBtnHex);
            acts.push(SqlPrevAction::Mode(ValueMode::Hex));
            if can_image {
                msgs.push(Msg::SpBtnImage);
                acts.push(SqlPrevAction::Mode(ValueMode::Image));
            }
        }
        // ★ 상태 3택(설계 B · 사용자 10-12 "하나만 고르는 라디오 · 버튼 줄 위"): 편집 가능한 글 셀에서만 · "빈 문자열"은 그 방언에
        //   그 상태가 있을 때만(Oracle 제외 + 안내). 라디오는 그릴 때 버튼 줄 위에 가로로 놓인다.
        let can_pick = editable && !s.v.binary && mode == ValueMode::Text;
        let note = if can_pick && empty_is_null && note.is_empty() {
            t(Msg::SpNoteEmptyIsNull).to_string()
        } else {
            note
        };
        let (row, col) = (s.v.row, s.v.col);
        self.radio = can_pick.then(|| {
            let mut opts = vec![RadioOption::new("null", t(Msg::SpBtnNull))];
            if !empty_is_null {
                opts.push(RadioOption::new("empty", t(Msg::SpBtnEmpty)));
            }
            opts.push(RadioOption::new("value", t(Msg::SpBtnValue)));
            let sel = match nullness {
                Nullness::Null => 0,
                Nullness::Empty => usize::from(!empty_is_null),
                Nullness::Value => opts.len() - 1,
            };
            let mut g = RadioGroup::new(opts, sel);
            g.set_horizontal(Some(96)); // 폭은 그릴 때 라벨로 다시 잰다.
            g
        });
        // 버튼 순서(사용자 10-12) = 파일에서 넣기 · 파일로 저장 · 복사 · 셀에 반영 · 닫기.
        if editable {
            msgs.push(Msg::SpBtnLoadFile);
            acts.push(SqlPrevAction::LoadFile);
        }
        msgs.push(Msg::SpBtnSaveFile);
        acts.push(SqlPrevAction::SaveValue);
        msgs.push(Msg::SpBtnCopy);
        acts.push(SqlPrevAction::Copy);
        if can_pick {
            // 반영 = 라디오 상태대로(NULL · '' · 본문 글) — 누를 때 채운다.
            msgs.push(Msg::SpBtnApplyCell);
            acts.push(SqlPrevAction::ApplyCell {
                row,
                col,
                text: String::new(),
                null: false,
            });
        }
        msgs.push(Msg::SpBtnClose);
        acts.push(SqlPrevAction::Close);
        self.set_buttons(&msgs, &acts);
        self.cbs.clear();
        // ★ 우클릭 "지금으로 ▸"(사용자 10-13): 값 상태 + 글 편집 가능 + 날짜류 열에서만 본문 메뉴에 덧붙인다(그리드 메뉴와 같은 5항목).
        let date_like = matches!(
            now_kind,
            nexa_ctl::gridedit::CellKind::Date
                | nexa_ctl::gridedit::CellKind::Time
                | nexa_ctl::gridedit::CellKind::DateTime
        );
        if editable_text && date_like {
            use nexa_ctl::controls::ctxmenu::CtxItem;
            self.tb.set_menu_extras(vec![CtxItem::submenu(
                "now",
                t(Msg::MnGeNow),
                vec![
                    CtxItem::item("now:date", t(Msg::MnGeNowDate)),
                    CtxItem::item("now:time", t(Msg::MnGeNowTime)),
                    CtxItem::item("now:datetime", t(Msg::MnGeNowDateTime)),
                    CtxItem::item("now:ts", t(Msg::MnGeNowTs)),
                    CtxItem::item("now:server", t(Msg::MnGeNowServer)),
                ],
            )]);
        } else {
            self.tb.set_menu_extras(Vec::new());
        }
        self.tb.set_read_only(!editable_text);
        self.tb.set_text(&text);
        self.tb.goto_line(1);
        self.note = (note, false);
        let _ = mode;
        self.redraw();
    }

    /// 값 모드 자체 시험 덤프: `mode=… kind=… bytes=… image=WxH|err editable=… note=…`.
    pub(crate) fn dump_value(&self) -> String {
        match self.value.as_ref() {
            Some(s) => format!(
                "mode={:?} null={:?} kind={} bytes={} image={} editable={} binary={} note={}\n",
                s.mode,
                s.nullness,
                s.kind.name(),
                s.v.bytes.as_ref().map_or(0, Vec::len),
                match (&s.img, &s.img_err) {
                    (Some(i), _) => format!("{}x{}", i.w, i.h),
                    (None, Some(e)) => format!("err:{e}"),
                    _ => "-".into(),
                },
                s.v.editable,
                s.v.binary,
                self.note.0
            ),
            None => "mode=none\n".into(),
        }
    }

    /// ★ 값 상태 3택 전환(설계 B · 버튼 · 기동 명령 `cellview.null:`): 값 상태를 떠날 때 본문 편집분은 보관(돌아오면 그대로).
    pub(crate) fn set_nullness(&mut self, k: Nullness) {
        if self.value.as_ref().is_some_and(|s| s.nullness == k) {
            return;
        }
        self.stash_value_text();
        if let Some(s) = self.value.as_mut() {
            if s.nullness == k {
                return;
            }
            s.nullness = k;
            self.refresh_value_view();
        }
    }

    /// 값 모드 보기 전환(기동 명령 `cellview.mode:`).
    pub(crate) fn set_mode(&mut self, m: ValueMode) {
        if let Some(s) = self.value.as_mut() {
            s.mode = m;
            self.refresh_value_view();
        }
    }

    /// 선택 글(없으면 전체)을 클립보드로 + 안내 줄.
    fn copy_selection_or_all(&mut self) {
        let text = self.tb.copy_selection().unwrap_or_else(|| self.copy_text());
        let n = text.chars().count();
        if crate::clipboard::write_text(&text) {
            self.set_note(tf(Msg::SpCopied, &[&n.to_string()]));
        } else {
            self.set_note(t(Msg::ErrClipboard).to_string());
        }
    }

    /// 우클릭 편집 메뉴가 남긴 요청 처리 — 복사만(읽기 전용 · 잘라내기·붙여넣기는 메뉴에 없다).
    fn apply_edit_ctx(&mut self) {
        if let Some(a) = self.tb.take_edit_ctx() {
            match a {
                nexa_ctl::EditCtxAction::Copy => self.copy_selection_or_all(),
                // ★ 우클릭 "지금으로 ▸"(사용자 10-13 · 값 창에서도): 호스트 항목 id `now:<what>`.
                nexa_ctl::EditCtxAction::Custom(id) => {
                    if let Some(what) = id.strip_prefix("now:") {
                        if self.insert_now(what) {
                            self.redraw();
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// ★ 값 창에 "지금"(사용자 10-13): 값 상태이고 글 편집이 가능할 때만 · 본문 전체를 그 시각 글로(그리드와 같은 규칙 ·
    /// `time_or_append`는 지금 본문의 날짜를 살린다). 돌려주는 값 = 넣었는가.
    fn insert_now(&mut self, what: &str) -> bool {
        let Some(s) = self.value.as_ref() else {
            return false;
        };
        if s.nullness != Nullness::Value || self.tb.is_read_only() {
            return false;
        }
        let (kind, prec) = (s.v.now_kind, s.v.now_prec);
        let text = crate::grid::now_text(
            what,
            kind,
            prec,
            &nsql_log::now_local(),
            Some(self.tb.text()),
        );
        self.tb.set_text(&text);
        true
    }

    pub(crate) fn handle(&mut self, ev: &WindowEvent) -> SqlPrevAction {
        let mut inv = Invalidations::default();
        match ev {
            WindowEvent::CloseRequested => return SqlPrevAction::Close,
            WindowEvent::RedrawRequested => return SqlPrevAction::Paint,
            WindowEvent::Resized(_) => self.redraw(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
                self.redraw();
            }
            WindowEvent::Focused(false) => {
                for b in &mut self.btns {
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
                self.tb.on_event(&mv, &mut inv);
                if self.tb.popup_open() {
                    // 편집 메뉴가 열려 있으면 이동도 메뉴만(버튼 hover 안 바뀜).
                    self.redraw();
                    return SqlPrevAction::None;
                }
                for b in &mut self.btns {
                    b.on_event(&mv, &mut inv);
                }
                for cb in &mut self.cbs {
                    cb.on_event(&mv, &mut inv);
                }
                if let Some(g) = self.radio.as_mut() {
                    g.on_event(&mv, &mut inv);
                }
                if !inv.is_empty() {
                    self.redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = self.cursor;
                if self.tb.bounds().contains(Point { x, y }) {
                    let e = crate::input::wheel_event(delta, self.shift);
                    self.tb.on_event(&e, &mut inv);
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
                // ★ 편집 메뉴가 열려 있으면 그 클릭은 **메뉴(텍스트박스)에만**(사용자 09-26 "메뉴 클릭이 미리보기 창으로도 전달") ·
                //   고른 항목은 클립보드로(복사 · 전체 선택은 상자가 스스로 · 잘라내기·붙여넣기는 읽기 전용이라 없음).
                if self.tb.popup_open() {
                    self.tb.on_event(&e, &mut inv);
                    self.apply_edit_ctx();
                    self.redraw();
                    return SqlPrevAction::None;
                }
                // 마우스 라우팅 규칙: 누름은 커서 아래 컨트롤에만 · 뗌은 전부.
                if up || self.tb.bounds().contains(p) {
                    self.tb.on_event(&e, &mut inv);
                    self.apply_edit_ctx();
                }
                for b in &mut self.btns {
                    if up || b.bounds().contains(p) {
                        b.on_event(&e, &mut inv);
                    }
                    // 포커스 링은 본문 하나(포커스 규칙).
                    b.set_focused(false);
                }
                for cb in &mut self.cbs {
                    if up || cb.bounds().contains(p) {
                        cb.on_event(&e, &mut inv);
                    }
                    cb.set_focused(false);
                }
                // ★ 값 상태 라디오(설계 B): 고르면 상태 전환(본문·안내·반영 내용이 따라간다).
                if let Some(g) = self.radio.as_mut() {
                    if up || g.bounds().contains(p) {
                        g.on_event(&e, &mut inv);
                    }
                    g.set_focused(false);
                }
                self.tb.set_focused(true);
                self.redraw();
                return self.after_controls();
            }
            WindowEvent::MouseInput { state, button, .. }
                if *button == MouseButton::Right && *state == ElementState::Pressed =>
            {
                let (x, y) = self.cursor;
                if self.tb.bounds().contains(Point { x, y }) {
                    self.tb.on_event(&InputEvent::RightDown { x, y }, &mut inv);
                    self.redraw();
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.tb.set_preedit("", &mut inv);
                for c in text.chars().filter(|c| !c.is_control()) {
                    self.tb
                        .on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
                }
                self.redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                self.tb.set_preedit(text, &mut inv);
                self.redraw();
            }
            WindowEvent::KeyboardInput { event: kev, .. } if kev.state == ElementState::Pressed => {
                // Tab 순환은 읽기 전용 모드에서만(편집 모드 = 본문 입력 그대로) · 포커스된 체크 · 라디오 · 버튼의 Enter/Space = 그 컨트롤(T-239).
                match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Tab) if self.tb.is_read_only() => {
                        self.tab_focus(self.shift);
                        self.redraw();
                        return SqlPrevAction::None;
                    }
                    Key::Named(NamedKey::Enter) if self.control_key(nexa_ctl::Key::Enter) => {
                        self.redraw();
                        return self.after_controls();
                    }
                    Key::Named(NamedKey::Space) if self.control_key(nexa_ctl::Key::Space) => {
                        self.redraw();
                        return self.after_controls();
                    }
                    _ => {}
                }
                match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => return SqlPrevAction::Close,
                    // ★ 값 창에서도 지금 날짜/시간(사용자 10-13): Ctrl+; = 열 종류대로 · Ctrl+Shift+;(= `:`) = 지금 시간(날짜 뒤 붙임).
                    Key::Character(c) if self.primary && (c == ";" || c == ":") => {
                        let what = if self.shift || c == ":" {
                            "time_or_append"
                        } else {
                            "auto"
                        };
                        if self.insert_now(what) {
                            self.redraw();
                        }
                        return SqlPrevAction::None;
                    }
                    Key::Character(_) if self.primary => {
                        // IME 한글(⌘+자모)에도 물리 키로 맞춘다(09-27).
                        let lower = crate::input::shortcut_letter(kev)
                            .map(|c| c.to_string())
                            .unwrap_or_default();
                        match lower.as_str() {
                            // ⌘/Ctrl+C = 선택 복사 · 선택이 없으면 전체(사용자 09-26).
                            "c" => {
                                self.copy_selection_or_all();
                                self.redraw();
                                return SqlPrevAction::None;
                            }
                            "a" => {
                                self.tb.on_event(&InputEvent::SelectAll, &mut inv);
                                self.redraw();
                                return SqlPrevAction::None;
                            }
                            // 읽기 전용: 잘라내기·붙여넣기·실행 취소는 없음(값 모드의 편집 가능한 글은 상자에 맡긴다).
                            "x" | "v" | "z" | "y" if self.tb.is_read_only() => {
                                return SqlPrevAction::None
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                if let Some(e) = crate::input::text_key_event(
                    kev,
                    self.shift,
                    self.primary,
                    crate::input::TextKeys::MultiTab,
                ) {
                    self.tb.on_event(&e, &mut inv);
                    self.redraw();
                }
            }
            _ => {}
        }
        SqlPrevAction::None
    }

    /// 체크 · 라디오 · 버튼이 바뀐 뒤의 동작(마우스 · 포커스된 컨트롤의 Enter/Space 공용 · T-239).
    fn after_controls(&mut self) -> SqlPrevAction {
        let mut toggled = false;
        for cb in &mut self.cbs {
            if cb.take_toggled().is_some() {
                toggled = true;
            }
        }
        let picked: Option<String> = self.radio.as_mut().and_then(|g| g.take_changed());
        if let Some(v) = picked {
            self.set_nullness(match v.as_str() {
                "null" => Nullness::Null,
                "empty" => Nullness::Empty,
                _ => Nullness::Value,
            });
            return SqlPrevAction::None;
        }
        if toggled {
            // 옵션 → 사양에 반영하고 다시 생성.
            let vals: Vec<bool> = self.cbs.iter().map(|c| c.is_checked()).collect();
            if let Some(sp) = self.spec.as_mut() {
                sp.opts = GenOpts {
                    qualified: vals[0],
                    compact: vals[1],
                    full_ddl: vals[2],
                    separate_fk: vals[3],
                    format: vals[4],
                    ..sp.opts
                };
            }
            return SqlPrevAction::Refresh;
        }
        let clicked = (0..self.btns.len()).find(|&i| self.btns[i].take_clicked());
        if let Some(i) = clicked {
            match self.acts.get(i).cloned() {
                Some(SqlPrevAction::Mode(m)) => {
                    self.set_mode(m);
                    return SqlPrevAction::None;
                }
                Some(SqlPrevAction::ApplyCell { row, col, .. }) => {
                    // 상태대로 반영(설계 B): NULL = 글 무시 · 빈 문자열 = '' · 값 = 본문.
                    let k = self.value.as_ref().map_or(Nullness::Value, |s| s.nullness);
                    return SqlPrevAction::ApplyCell {
                        row,
                        col,
                        text: if k == Nullness::Value {
                            self.tb.text()
                        } else {
                            String::new()
                        },
                        null: k == Nullness::Null,
                    };
                }
                Some(a) => return a,
                None => {}
            }
        }
        SqlPrevAction::None
    }

    /// Tab 이동(T-239 · 12-29 · **읽기 전용 모드만** — 편집 모드의 Tab 은 본문 입력 그대로): 본문 → 체크 줄/값 상태 라디오 → 버튼(왼→오른).
    fn tab_focus(&mut self, back: bool) {
        let mut stops: Vec<&mut dyn crate::winhost::TabStop> = vec![&mut self.tb];
        for cb in &mut self.cbs {
            stops.push(cb);
        }
        if let Some(g) = self.radio.as_mut() {
            stops.push(g);
        }
        for b in &mut self.btns {
            stops.push(b);
        }
        crate::winhost::tab_cycle(&mut stops, back);
    }

    /// 포커스된 체크 · 라디오 · 버튼에 Enter/Space — 받았으면 참(본문에 포커스면 거짓 = 종전 처리).
    fn control_key(&mut self, key: nexa_ctl::Key) -> bool {
        let mut inv = Invalidations::default();
        let ev = InputEvent::Key {
            key,
            shift: false,
            primary: false,
        };
        let mut hit = false;
        for cb in &mut self.cbs {
            if cb.is_focused() {
                cb.on_event(&ev, &mut inv);
                hit = true;
            }
        }
        if let Some(g) = self.radio.as_mut().filter(|g| g.is_focused()) {
            g.on_event(&ev, &mut inv);
            hit = true;
        }
        for b in &mut self.btns {
            if b.is_focused() && b.is_enabled() {
                b.on_event(&ev, &mut inv);
                hit = true;
            }
        }
        hit
    }

    /// 자체 시험(T-239): Tab 한 번(읽기 전용일 때만 · 키 처리와 같은 조건) · 포커스 한 줄(칸 = body · cb<n> · radio · btn<n>).
    pub(crate) fn test_tab(&mut self, back: bool) {
        if self.tb.is_read_only() {
            self.tab_focus(back);
        }
    }

    pub(crate) fn focus_dump(&self) -> String {
        let mut names: Vec<(String, bool)> = vec![("body".into(), self.tb.is_focused())];
        for (i, cb) in self.cbs.iter().enumerate() {
            names.push((format!("cb{i}"), cb.is_focused()));
        }
        if let Some(g) = &self.radio {
            names.push(("radio".into(), g.is_focused()));
        }
        for (i, b) in self.btns.iter().enumerate() {
            names.push((format!("btn{i}"), b.is_focused()));
        }
        let on: Vec<(&str, bool)> = names.iter().map(|(n, f)| (n.as_str(), *f)).collect();
        crate::input::focus_line(&on)
    }

    pub(crate) fn paint(
        &mut self,
        font: &Font,
        mono_font: &Font,
        th: &Theme,
        ui_px: f32,
        mono_px: f32,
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
            let clip = Rect::new(0, 0, wi, hi);
            // 안내 줄(제목 · 오류는 빨갛게).
            let (note, bad) = &self.note;
            let head = if note.is_empty() {
                self.title.clone()
            } else {
                note.clone()
            };
            dc.text(
                pad,
                pad,
                clip,
                &head,
                if *bad { th.danger } else { th.text_dim },
            );
            let btn_h = th_txt + px(14.0);
            let btn_y = hi - pad - btn_h;
            let cb_h = th_txt + px(8.0);
            let cb_y = btn_y - px(8.0) - cb_h;
            let top = pad + th_txt + px(8.0);
            let inv = &mut Invalidations::default();
            let tb_rect = Rect::new(
                pad,
                top,
                wi - pad * 2,
                (cb_y - px(10.0) - top).max(px(40.0)),
            );
            self.tb.set_scale(s);
            self.tb.set_bounds(tb_rect, inv);
            // 체크박스 행(왼쪽 정렬 · DBeaver "Settings").
            let mut cx = pad;
            for (cb, label) in self.cbs.iter_mut().zip(self.cb_labels.iter()) {
                cb.set_scale(s);
                let w = px(24.0) + dc.text_width(label) + px(12.0);
                cb.set_bounds(Rect::new(cx, cb_y, w, cb_h), inv);
                cb.paint(&mut dc, th);
                cx += w + px(10.0);
            }
            // ★ 값 상태 라디오(설계 B · 사용자 10-12): 체크박스 줄 자리(버튼 줄 위)에 가로 한 줄 — 항목 폭 = 가장 긴 라벨 기준.
            if let Some(g) = self.radio.as_mut() {
                g.set_scale(s);
                // 항목별 폭 = 글리프(12) + 간격(8) + **그 라벨** + 여백(16) → 논리 px(배율로 나눔) — 같은 폭이면 간격이
                //   불균일해 보였다(협업 관찰 · "NULL"↔"빈 문자열"은 넓고 "빈 문자열"↔"값"은 좁음).
                let labels: Vec<&str> = {
                    let mut v = vec![t(Msg::SpBtnNull)];
                    if self.value.as_ref().is_some_and(|s| !s.v.empty_is_null) {
                        v.push(t(Msg::SpBtnEmpty));
                    }
                    v.push(t(Msg::SpBtnValue));
                    v
                };
                let widths: Vec<i32> = labels
                    .iter()
                    .map(|l| ((px(36.0) + dc.text_width(l)) as f32 / s).ceil() as i32)
                    .collect();
                g.set_horizontal_widths(&widths);
                g.set_bounds(Rect::new(pad, cb_y, wi - pad * 2, cb_h), inv);
                g.paint(&mut dc, th);
            }
            // 버튼(왼쪽 정렬 · 사용자 순서 = 새로고침 · 파일로 저장 · 편집기에서 열기 · 복사 · 닫기).
            let mut bx = pad;
            for (b, label) in self.btns.iter_mut().zip(self.labels.iter()) {
                b.set_scale(s);
                let bw = (dc.text_width(label) + px(28.0)).max(px(84.0));
                b.set_bounds(Rect::new(bx, btn_y, bw, btn_h), inv);
                b.paint(&mut dc, th);
                bx += bw + px(8.0);
            }
        }
        let image_mode = self
            .value
            .as_ref()
            .is_some_and(|s| s.mode == ValueMode::Image);
        if image_mode {
            // ★ 이미지 보기(87 §5): 본문 자리에 비율 유지로 맞춰 그린다(작으면 원본 크기 · 크면 축소) · 실패는 안내 줄.
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let mut dc = RasterCtx::new(&mut gfx, font, s);
            let r = self.tb.bounds();
            dc.fill_rect(r, th.field_bg);
            if let Some(img) = self.value.as_ref().and_then(|v| v.img.as_ref()) {
                let (iw, ih) = (img.w as i32, img.h as i32);
                let scale_fit = (f64::from(r.w) / f64::from(iw.max(1)))
                    .min(f64::from(r.h) / f64::from(ih.max(1)))
                    .min(1.0);
                let dw = ((f64::from(iw) * scale_fit) as i32).max(1);
                let dh = ((f64::from(ih) * scale_fit) as i32).max(1);
                let dst = Rect::new(r.x + (r.w - dw) / 2, r.y + (r.h - dh) / 2, dw, dh);
                dc.image_scaled(dst, img, r);
            }
        } else {
            // ★ 본문 = 편집기와 같은 글꼴·크기(`mono_font` · `editor.font_size`)로 따로 그린다(사용자 09-25 "편집기 탭과 동일하게").
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let prefs = FontPrefs::with_base(mono_px);
            let mut dc = RasterCtx::new(&mut gfx, mono_font, s).with_fonts(prefs);
            self.tb.paint(&mut dc, th);
        }
        if self.tb.popup_open() {
            // 우클릭 편집 메뉴 = 맨 마지막 층 · UI 글꼴(09-26).
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let prefs = FontPrefs::with_base(ui_px);
            let mut dc = RasterCtx::new(&mut gfx, font, s).with_fonts(prefs);
            self.tb.paint_popup(&mut dc, th);
        }
        let _ = buf.present();
        self.surface = Some(surface);
    }
}
