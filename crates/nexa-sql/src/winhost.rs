//! ★ 보조 창 공통 호스트(T-247 · docs/30 T-65 · docs/93 §8 · 09-29): 로그·메모리·세션·트랜잭션 로그·변수 창이 저마다 들고 있던
//! **창 열기 꼬리**(속성 → 생성 → 기억 자리로 재배치 → 화면 안 → 표면·배율 · IME)와 **닫기 꼬리**(자리·크기 기억)를 한 곳에.
//!
//! 규칙(사용자 09-17): 같은 모니터면 기억한 위치·크기(`wingeom::Memo`) · 아니면 기본 크기로 메인 창 오른쪽(`near` + `dy`) ·
//! 기억 위치는 프레임 기준으로 다시 놓는다(macOS 제목 표시줄 드리프트 · `place_outer`) · 화면 밖으로 안 나감(`keep_on_screen`).

use std::rc::Rc;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

/// 열기 요청 — 창마다 다른 것만.
pub(crate) struct OpenSpec<'a> {
    pub title: String,
    pub theme: Option<winit::window::Theme>,
    /// 메인 창 (x, y, 폭) — 기억 자리가 없을 때 오른쪽(`x + w + 8`, `y + dy`)에.
    pub near: Option<(i32, i32, u32)>,
    pub dy: i32,
    pub owner: Option<&'a Window>,
    /// 기억 기하(`window.<name>_pos/_size`) — `None` = 기억 안 씀(변수 창).
    pub memo: Option<&'a crate::wingeom::Memo>,
    /// 기억이 없을 때의 논리 크기.
    pub default_size: (f64, f64),
    /// 한글 입력란이 있는 창 = IME 허용(앱 조합 모드면 안 붙임 · T-139).
    pub ime: bool,
}

/// 열린 창(호스트가 필드에 옮겨 담는다).
pub(crate) struct Opened {
    pub window: Rc<Window>,
    pub surface: Option<crate::present::Presenter>,
    pub scale: f32,
}

/// 창 열기 꼬리 — 생성 실패면 `None`(호출자는 조용히 돌아간다 · 종전과 같음).
pub(crate) fn open_window(el: &ActiveEventLoop, spec: OpenSpec<'_>) -> Option<Opened> {
    let same = spec.memo.and_then(|m| m.on_same_monitor(spec.owner));
    let (lw, lh) = same.and_then(|(_, s)| s).unwrap_or(spec.default_size);
    let mut attrs = Window::default_attributes()
        .with_title(spec.title)
        .with_theme(spec.theme)
        .with_inner_size(winit::dpi::LogicalSize::new(lw, lh));
    if let Some(((x, y), _)) = same {
        attrs = attrs.with_position(crate::wingeom::logical(x, y));
    } else if let Some((x, y, w)) = spec.near {
        attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(
            x + w as i32 + 8,
            y + spec.dy,
        ));
    }
    let attrs = crate::winfocus::owned_by(crate::icon::with_icon(attrs), spec.owner);
    let win = el
        .create_window(crate::winfocus::attrs_headless(attrs))
        .ok()?;
    if let Some(((x, y), _)) = same {
        crate::wingeom::place_outer(&win, Some((x, y)));
    }
    crate::wingeom::keep_on_screen(&win, spec.owner);
    // ★ 생성 직후 **활성화**(156차 · 사용자 10-28 "객체 찾기 창이 비활성으로 뜬다"): 창 생성의 `SW_SHOW`만으로는 OS 전경 규칙에 따라
    //   소유 창이 활성화되지 않은 채 뜰 수 있다 — 대화상자(about·sqlprev·input…)가 쓰는 같은 길(`winfocus::focus` = winit
    //   `force_window_active`)을 이 호스트로 여는 모든 보조 창(객체 찾기·변수·로그·메모리·세션…)에 적용. 자체 시험(`NSQL_NO_ACTIVATE`)은 건너뛴다.
    crate::winfocus::focus(&win);
    let win = Rc::new(win);
    let scale = win.scale_factor() as f32;
    let surface = crate::present::Presenter::new(win.clone()).ok();
    if spec.ime {
        win.set_ime_allowed(crate::input::system_ime());
    }
    Some(Opened {
        window: win,
        surface,
        scale,
    })
}

/// 닫기 꼬리 — 지금 (프레임 위치, 논리 크기) · 위치를 못 읽으면 `None`(호스트가 설정에 저장할 1회성 값).
pub(crate) fn last_geom(w: &Window) -> Option<((i32, i32), (f64, f64))> {
    crate::wingeom::outer_pos(w).map(|p| (p, crate::wingeom::logical_size(w)))
}

/// 표 창(세션 · 트랜잭션 로그 · 변수)의 **표 틀** — 입력 바탕 채움 + 1px 테두리 넷(T-247 · 세 창의 같은 여덟 줄을 한 곳으로 ·
/// 그리는 순서 · 사각형 · 색 그대로).
pub(crate) fn table_frame(
    dc: &mut dyn nexa_ctl::draw::DrawCtx,
    table: nexa_ctl::geom::Rect,
    th: &nexa_ctl::theme::Theme,
) {
    use nexa_ctl::geom::Rect;
    dc.fill_rect(table, th.field_bg);
    dc.fill_rect(Rect::new(table.x, table.y, table.w, 1), th.border);
    dc.fill_rect(
        Rect::new(table.x, table.bottom() - 1, table.w, 1),
        th.border,
    );
    dc.fill_rect(Rect::new(table.x, table.y, 1, table.h), th.border);
    dc.fill_rect(Rect::new(table.right() - 1, table.y, 1, table.h), th.border);
}

/// 보조 창의 Tab 이동(T-239) — `stops`(화면 순서 · 입력 칸과 버튼) 가운데 **보이고 활성인 칸**만 돌아 다음 칸 하나에만
/// 포커스를 준다(포커스 링은 창에 하나). 돌려주는 값 = 포커스를 받은 칸의 `stops` 인덱스 · 옮길 칸이 없으면 `None`(그대로).
/// 떠나는 입력 칸의 조합 글자 걷기 · 옮겨 간 칸의 전체 선택 같은 창별 뒷일은 부른 쪽이 한다.
pub(crate) fn tab_cycle(stops: &mut [&mut dyn TabStop], back: bool) -> Option<usize> {
    let live: Vec<usize> = stops
        .iter()
        .enumerate()
        .filter(|(_, c)| c.tab_live())
        .map(|(i, _)| i)
        .collect();
    let cur = live.iter().position(|&i| stops[i].tab_on());
    let next = live[nexa_ctl::focus::tab_next(cur, live.len(), back)?];
    for (i, c) in stops.iter_mut().enumerate() {
        c.tab_set(i == next);
    }
    Some(next)
}

/// [`tab_cycle`]이 보는 칸 — nexa-ctl 컨트롤이면 전부 된다(`Control`은 `dyn`으로 못 써서 세 가지만 뽑은 얇은 포트).
pub(crate) trait TabStop {
    /// 지금 Tab 으로 갈 수 있는가(활성 + 자리를 받음).
    fn tab_live(&self) -> bool;
    fn tab_on(&self) -> bool;
    fn tab_set(&mut self, on: bool);
}

impl<T: nexa_ctl::Control> TabStop for T {
    fn tab_live(&self) -> bool {
        let b = self.bounds();
        self.is_enabled() && b.x >= 0 && b.w > 0 && b.h > 0
    }
    fn tab_on(&self) -> bool {
        self.is_focused()
    }
    fn tab_set(&mut self, on: bool) {
        self.set_focused(on);
    }
}

/// 포커스된 버튼이 있으면 Enter/Space 를 그 버튼에 준다(T-239 · 버튼이 스스로 클릭으로 바꾼다 → 창은 `take_clicked` 로 읽는다).
/// 돌려주는 값 = 버튼이 받았는가(거짓이면 창의 기본 Enter 등 종전 처리로).
pub(crate) fn focused_button_key(
    buttons: &mut [&mut nexa_ctl::Button],
    key: nexa_ctl::Key,
) -> bool {
    use nexa_ctl::{Control, Widget};
    let mut inv = nexa_ctl::Invalidations::default();
    for b in buttons.iter_mut() {
        if b.is_focused() && b.is_enabled() {
            b.on_event(
                &nexa_ctl::InputEvent::Key {
                    key,
                    shift: false,
                    primary: false,
                },
                &mut inv,
            );
            return true;
        }
    }
    false
}

/// 목록(표)처럼 nexa-ctl 컨트롤이 아닌 Tab 정지 — 켜짐만 든다(표시는 창의 커서 줄 그대로 · 링을 그리지 않는다 = 창에 링 하나 이하).
/// 목록이 키(↑↓ · Space)를 받는 창은 이것을 **첫 정지 · 처음 포커스**로 둔다: 켜져 있으면 창 수준 목록 키가 종전대로 · 꺼져 있으면
/// (= 버튼에 포커스) Enter/Space 가 그 버튼으로 간다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ListStop(pub bool);

impl TabStop for ListStop {
    fn tab_live(&self) -> bool {
        true
    }
    fn tab_on(&self) -> bool {
        self.0
    }
    fn tab_set(&mut self, on: bool) {
        self.0 = on;
    }
}

/// 조건부 Tab 정지(T-239 3단계) — [`ListStop`]과 같되 **지금 갈 수 있는가**를 창이 정한다(줄이 없는 표 · 숨긴 묶음은 건너뜀).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CondStop {
    pub on: bool,
    pub live: bool,
}

impl TabStop for CondStop {
    fn tab_live(&self) -> bool {
        self.live
    }
    fn tab_on(&self) -> bool {
        self.on
    }
    fn tab_set(&mut self, on: bool) {
        self.on = on;
    }
}

/// 입력 칸이 아닌 정지에 줄 키(T-239 R3) — 글자 사건으로 오는 Space(`Char(' ')`)를 `Key::Space` 로 맞춘다 · 그 밖의 글자는 `None`.
pub(crate) fn stop_key(ev: &nexa_ctl::InputEvent) -> Option<nexa_ctl::Key> {
    match *ev {
        nexa_ctl::InputEvent::Key { key, .. } => Some(key),
        nexa_ctl::InputEvent::Char { c: ' ', .. } => Some(nexa_ctl::Key::Space),
        _ => None,
    }
}

#[cfg(test)]
mod tab_tests {
    #![allow(clippy::unwrap_used)]
    use super::{focused_button_key, tab_cycle};
    use nexa_ctl::geom::Rect;
    use nexa_ctl::{Button, Control, Invalidations, Key, TextBox, Widget};

    fn three() -> (TextBox, Button, Button) {
        let mut inv = Invalidations::default();
        let mut tb = TextBox::new("");
        let mut a = Button::new("A");
        let mut b = Button::new("B");
        tb.set_bounds(Rect::new(0, 0, 100, 20), &mut inv);
        a.set_bounds(Rect::new(0, 30, 40, 20), &mut inv);
        b.set_bounds(Rect::new(50, 30, 40, 20), &mut inv);
        (tb, a, b)
    }

    fn on(tb: &TextBox, a: &Button, b: &Button) -> [bool; 3] {
        [tb.is_focused(), a.is_focused(), b.is_focused()]
    }

    #[test]
    fn tab_cycle_moves_one_ring_and_wraps_both_ways() {
        let (mut tb, mut a, mut b) = three();
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(tab_cycle(&mut [&mut tb, &mut a, &mut b], false));
            assert_eq!(on(&tb, &a, &b).iter().filter(|f| **f).count(), 1);
        }
        assert_eq!(seen, [Some(0), Some(1), Some(2), Some(0)]);
        assert_eq!(tab_cycle(&mut [&mut tb, &mut a, &mut b], true), Some(2));
        assert_eq!(on(&tb, &a, &b), [false, false, true]);
    }

    #[test]
    fn tab_cycle_skips_disabled_and_unplaced_stops() {
        let (mut tb, mut a, mut b) = three();
        a.set_enabled(false);
        tb.set_focused(true);
        assert_eq!(tab_cycle(&mut [&mut tb, &mut a, &mut b], false), Some(2));
        // 자리를 못 받은 칸(폭 0)은 건너뛴다 · 남은 칸이 없으면 그대로.
        let mut c = Button::new("C");
        assert_eq!(tab_cycle(&mut [&mut c], false), None);
        assert!(!c.is_focused());
    }

    #[test]
    fn list_stop_is_first_stop_and_comes_back_around() {
        let (_tb, mut a, mut b) = three();
        let mut list = super::ListStop(true);
        let mut seq = Vec::new();
        for _ in 0..3 {
            seq.push(tab_cycle(&mut [&mut list, &mut a, &mut b], false));
        }
        assert_eq!(seq, [Some(1), Some(2), Some(0)]);
        assert!(list.0 && !a.is_focused() && !b.is_focused());
        assert_eq!(tab_cycle(&mut [&mut list, &mut a, &mut b], true), Some(2));
        assert!(!list.0);
    }

    #[test]
    fn stop_key_maps_both_spaces_and_drops_other_chars() {
        use nexa_ctl::InputEvent;
        let k = |key| InputEvent::Key {
            key,
            shift: false,
            primary: false,
        };
        assert_eq!(super::stop_key(&k(Key::Space)), Some(Key::Space));
        assert_eq!(
            super::stop_key(&InputEvent::Char { c: ' ', now_ms: 0 }),
            Some(Key::Space)
        );
        assert_eq!(
            super::stop_key(&InputEvent::Char { c: 'a', now_ms: 0 }),
            None
        );
        assert_eq!(super::stop_key(&k(Key::Down)), Some(Key::Down));
    }

    #[test]
    fn cond_stop_is_skipped_while_not_live() {
        let (mut tb, mut a, _b) = three();
        let mut c = super::CondStop {
            on: false,
            live: false,
        };
        tb.set_focused(true);
        assert_eq!(tab_cycle(&mut [&mut tb, &mut c, &mut a], false), Some(2));
        c.live = true;
        assert_eq!(tab_cycle(&mut [&mut tb, &mut c, &mut a], true), Some(1));
        assert!(c.on && !a.is_focused());
    }

    #[test]
    fn focused_button_takes_enter_and_space_only_when_focused() {
        let (_tb, mut a, mut b) = three();
        assert!(!focused_button_key(&mut [&mut a, &mut b], Key::Enter));
        b.set_focused(true);
        assert!(focused_button_key(&mut [&mut a, &mut b], Key::Space));
        assert!(b.take_clicked());
        assert!(!a.take_clicked());
    }
}
