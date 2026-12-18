//! 창 포커스 정책(사용자 09-14) — 설정 `window.focus`.
//!
//! - `group`(기본): 창 하나를 선택하면 **모든 창이 함께 앞으로** — 현재 z-order는 유지하고 방금 선택된 창만 맨 위.
//! - `single`: 선택한 창만 활성화(다른 창은 그대로).
//!
//! Windows = `SetWindowPos(HWND_TOP, SWP_NOACTIVATE)`로 **포커스를 빼앗지 않고** 올린다(user32 FFI · DR-3 크레이트 0).
//! macOS는 **창 하나를 클릭하면 그 창만** 앞으로 온다(앱 활성화가 나머지를 올리지 않는다 · 사용자 09-24 메모리 창 실기) → `NSWindow
//! orderFront:`로 키를 옮기지 않고 순서대로 올린다. Linux는 WM 정책이라 no-op.

use winit::window::{Window, WindowAttributes};

/// ★ 보조 창(접속·로그)을 메인 창의 **소유(owned) 창**으로 — 작업표시줄 항목이 인스턴스당 **하나**(Golden과 동일 ·
/// 사용자 09-14) · 항상 메인 위 · 메인과 함께 최소화. 소유 관계는 프로세스 안에서만 맺어지므로 **다중 인스턴스**는
/// 그대로(인스턴스마다 항목 하나). Windows = `WS_EX` 없이 오너 HWND만(툴 윈도 스타일 아님 · 타이틀바 그대로).
/// macOS는 Dock 아이콘이 앱당 하나라 이미 같고, Linux는 WM 몫(no-op).
pub(crate) fn owned_by(attrs: WindowAttributes, owner: Option<&Window>) -> WindowAttributes {
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::WindowAttributesExtWindows as _;
        if let Some(h) = owner.and_then(hwnd) {
            return attrs.with_owner_window(h);
        }
        attrs
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // Linux(09-22): 창 종류 = 대화상자(X11 `_NET_WM_WINDOW_TYPE_DIALOG` · WM이 부모 위에 두고 작업 표시줄에 따로 안 낸다).
        // 부모 관계 자체는 창이 생긴 뒤 `attach_child`가 `WM_TRANSIENT_FOR`로 건다(winit의 `with_parent_window`는 X11에서 **삽입**이라 못 쓴다).
        use winit::platform::x11::{WindowAttributesExtX11 as _, WindowType};
        let _ = owner;
        attrs.with_x11_window_type(vec![WindowType::Dialog])
    }
    #[cfg(target_os = "macos")]
    {
        let _ = owner;
        attrs
    }
}

/// Win32 창 핸들(`HWND`) — 다른 OS에서는 `None`(`imestate`가 IME 상태를 이 창 기준으로 읽는다).
#[cfg(target_os = "windows")]
pub(crate) fn hwnd(w: &Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// ★ 모달(사용자 09-15 "연결 창은 모달로"): 소유 창이 열려 있는 동안 **메인 창 입력을 OS 수준에서 막는다**.
/// Windows = `EnableWindow(FALSE)`(클릭하면 모달 창이 깜빡이며 앞으로 · 표준 모달 대화상자 동작). macOS/Linux는
/// 호스트가 이벤트를 걸러 같은 효과(`App::window_event` 모달 가드).
pub(crate) fn set_enabled(w: &Window, on: bool) {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        extern "system" {
            fn EnableWindow(hwnd: isize, enable: i32) -> i32;
        }
        if let Some(h) = hwnd(w) {
            // SAFETY: 유효한 HWND · 단순 상태 전환.
            unsafe {
                EnableWindow(h, i32::from(on));
            }
        }
    }
    // macOS: 소유 창이 열려 있는 동안 메인 창 **이동 잠금**(`setMovable:`) — 입력은 호스트 가드가 막고, 창 이동은 OS 몫이라
    //   여기서(사용자 09-17 "로그인 창이 떠 있는데 메인 창 옮기기가 동작"). Windows의 EnableWindow와 짝.
    #[cfg(target_os = "macos")]
    {
        if let Some(nsw) = ns_window(w) {
            nsw.setMovable(on);
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (w, on);
    }
}

/// 창 투명도 상한(%) — nexa-dir3와 같다(완전 투명 금지).
pub(crate) const OPACITY_MAX_PCT: u8 = 90;

/// 투명도 %(0 = 불투명) → OS 알파(255 = 불투명 · 순수).
pub(crate) fn opacity_alpha(pct: u8) -> u8 {
    // nexa-dir3와 같은 식(5 % = 242 · 90 % = 25 · 협업 V1 11-07 반올림 차이 정렬).
    let pct = u32::from(pct.min(OPACITY_MAX_PCT));
    (255 * (100 - pct) / 100) as u8
}

/// ★ 창 전체 OS 합성 투명도(nexa-dir3 DR-22 반영 · 사용자 11-06 · 설정 `window.transparency`/`window.transparency_blur` = 투명도 %):
/// Windows = `WS_EX_LAYERED` + `SetLayeredWindowAttributes(LWA_ALPHA)`(0 %면 레이어드 스타일 해제 = 종전 그대로 · user32 FFI · DR-3) ·
/// macOS = 창 틀 뷰 알파(창 알파는 1.0 유지 = 캡처 도구가 창으로 인식 · 12-19) · X11 = `_NET_WM_WINDOW_OPACITY`(쓰고 `check`로 왕복 = dir3 GAP-028 쓰기 유실 대비) · Wayland = 미지원(조용히).
pub(crate) fn set_window_opacity_pct(w: &Window, pct: u8) {
    let pct = pct.min(OPACITY_MAX_PCT);
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        extern "system" {
            fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
            fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
            fn SetLayeredWindowAttributes(hwnd: isize, key: u32, alpha: u8, flags: u32) -> i32;
        }
        const GWL_EXSTYLE: i32 = -20;
        const WS_EX_LAYERED: isize = 0x0008_0000;
        const LWA_ALPHA: u32 = 0x2;
        if let Some(h) = hwnd(w) {
            // SAFETY: 유효한 HWND · 확장 스타일 비트 하나와 알파만 바꾼다.
            unsafe {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                if pct == 0 {
                    if ex & WS_EX_LAYERED != 0 {
                        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !WS_EX_LAYERED);
                    }
                } else {
                    if ex & WS_EX_LAYERED == 0 {
                        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED);
                    }
                    SetLayeredWindowAttributes(h, 0, opacity_alpha(pct), LWA_ALPHA);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // ★ 창 알파(`NSWindow alphaValue`)가 아니라 **창 틀 뷰(NSThemeFrame)의 알파**로 건다(12-19 · 사용자 Shottr 실측 · 선례 = nexa-clip
        //   `nclip-plat/src/opacity.rs` 12-12): 창 알파가 1 미만이면 창 서버의 `kCGWindowAlpha`가 1 미만으로 보고돼 캡처 도구의 창 모드가
        //   이 창을 후보에서 뺀다(투명도 5 % = 전체 화면처럼 찍힘 · 0 % = 정상). 틀 뷰 알파는 창 안 합성이라 창 서버가 보는 알파는 1.0 그대로 ·
        //   창은 비불투명 + 투명 배경으로 바꿔 뒤가 비치게 한다(0 %면 원복).
        if let Some(nsw) = ns_window(w) {
            use objc2::runtime::{AnyObject, Bool};
            use objc2::{class, msg_send};
            let alpha = f64::from(opacity_alpha(pct)) / 255.0;
            let opaque = pct == 0;
            // SAFETY: 메인 스레드(winit 사건 루프) · winit이 준 살아 있는 NSWindow · `contentView`/`superview`는 객체 또는 nil ·
            //   `setAlphaValue:`는 CGFloat(f64) · `setOpaque:`는 BOOL · `setBackgroundColor:`는 NSColor(자동 해제 객체).
            unsafe {
                let win: *const objc2_app_kit::NSWindow = &*nsw;
                let win = win.cast_mut().cast::<AnyObject>();
                let content: *mut AnyObject = msg_send![win, contentView];
                let frame: *mut AnyObject = if content.is_null() {
                    core::ptr::null_mut()
                } else {
                    msg_send![content, superview]
                };
                if frame.is_null() {
                    // 틀 뷰를 못 찾으면 종전 방식(창 알파)으로라도 건다 — 투명도 자체는 유지.
                    nsw.setAlphaValue(alpha);
                } else {
                    nsw.setAlphaValue(1.0); // 종전 방식의 잔여 값 제거
                    let color: *mut AnyObject = if opaque {
                        msg_send![class!(NSColor), windowBackgroundColor]
                    } else {
                        msg_send![class!(NSColor), clearColor]
                    };
                    let _: () = msg_send![win, setOpaque: Bool::new(opaque)];
                    let _: () = msg_send![win, setBackgroundColor: color];
                    let _: () = msg_send![frame, setAlphaValue: alpha];
                    let _: () = msg_send![win, invalidateShadow];
                }
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(x) = x11_window(w) {
            let _ = x11_set_opacity(x, pct);
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    {
        let _ = (w, pct);
    }
}

/// `_NET_WM_WINDOW_OPACITY`(CARDINAL · 0xFFFFFFFF = 불투명) 쓰기 — 0 %면 속성 삭제. 자체 연결 한 번 · 왕복(`check`) 뒤 닫는다.
#[cfg(all(unix, not(target_os = "macos")))]
fn x11_set_opacity(win: u32, pct: u8) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
    use x11rb::wrapper::ConnectionExt as _;
    let (conn, _screen) = x11rb::connect(None)?;
    let atom = conn
        .intern_atom(false, b"_NET_WM_WINDOW_OPACITY")?
        .reply()?
        .atom;
    if pct == 0 {
        conn.delete_property(win, atom)?.check()?;
    } else {
        let v = (u64::from(opacity_alpha(pct)) * 0xFFFF_FFFF / 255) as u32;
        conn.change_property32(PropMode::REPLACE, win, atom, AtomEnum::CARDINAL, &[v])?
            .check()?;
    }
    conn.flush()?;
    Ok(())
}

/// macOS NSWindow 핸들(winit raw handle → NSView → window).
#[cfg(target_os = "macos")]
fn ns_window(w: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(h) => {
            // SAFETY: winit이 준 유효한 NSView 포인터(창이 살아 있는 동안).
            let view: &objc2_app_kit::NSView = unsafe { h.ns_view.cast().as_ref() };
            view.window()
        }
        _ => None,
    }
}

/// ★ macOS 소유 관계(사용자 09-17 "Windows처럼 모달"): 보조 창을 메인의 **자식 창**으로 — 항상 메인 위 · 메인과 함께 이동/최소화.
/// Windows는 `owned_by`(오너 HWND)가 같은 일을 창 생성 때 한다 · Linux no-op.
pub(crate) fn attach_child(owner: &Window, child: &Window) {
    #[cfg(target_os = "macos")]
    {
        if let (Some(o), Some(c)) = (ns_window(owner), ns_window(child)) {
            // SAFETY: 두 창 모두 살아 있는 winit 창의 NSWindow · 메인 스레드.
            unsafe {
                o.addChildWindow_ordered(&c, objc2_app_kit::NSWindowOrderingMode::NSWindowAbove);
            }
        }
    }
    // Linux(09-22 · 사용자 "메인을 눌러도 모달이 위에 · 두 창이 하나의 포커스"): X11(XWayland)에서 `WM_TRANSIENT_FOR` = 메인 +
    // `_NET_WM_STATE_MODAL` → GNOME/KDE가 **부모에 붙은 모달**로 다룬다(부모를 누르면 둘이 함께 올라오고 모달이 위 · 부모와 함께 최소화).
    // Wayland 네이티브(설정 `gfx.linux_backend = wayland`)에서는 winit 0.30이 부모 창 API가 없어 no-op(호스트 가드만).
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let (Some(o), Some(c)) = (x11_window(owner), x11_window(child)) {
            // 실패(연결 불가 등)는 조용히 — 호스트 가드가 모달을 지킨다.
            let _ = x11_set_transient_modal(o, c);
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (owner, child);
    }
}

/// `bottom_to_top` 순서대로(맨 뒤 → 맨 앞) 활성화 없이 맨 위로 올린다 — 마지막 창이 맨 위가 된다.
pub(crate) fn raise_group(bottom_to_top: &[&Window]) {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        extern "system" {
            fn SetWindowPos(
                hwnd: isize,
                after: isize,
                x: i32,
                y: i32,
                cx: i32,
                cy: i32,
                flags: u32,
            ) -> i32;
        }
        const HWND_TOP: isize = 0;
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_NOACTIVATE: u32 = 0x0010;
        for w in bottom_to_top {
            if let Some(h) = hwnd(w) {
                // SAFETY: 유효한 HWND · 크기/위치 변경 없음 · 활성화 없음.
                unsafe {
                    SetWindowPos(
                        h,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // `orderFront:`는 키 창을 바꾸지 않는다 — 마지막(맨 앞) 창이 이미 키 창이면 그대로 맨 위에 남는다(항상 위 레벨도 그대로).
        for w in bottom_to_top {
            if let Some(ns) = ns_window(w) {
                ns.orderFront(None);
            }
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = bottom_to_top;
    }
}

/// ★ `NSQL_NO_ACTIVATE`의 두 뜻(163차 · 사용자 10-29 "객체 찾기 창이 다시 비활성으로 뜬다"):
/// - `1`(자체 시험 · docs/61 §2) = **모든** 활성화 금지 — 기동 창도, 사용자 동작으로 여는 보조 창·대화상자도 앞으로 오지 않는다.
/// - `startup`(재시작 스크립트 · 사용자 실기용 인스턴스) = **기동 때 주 창만** 비활성(작업 중인 사용자의 포커스를 빼앗지 않게) ·
///   그 뒤 사용자가 여는 객체 찾기·변수·로그 창과 대화상자는 평소처럼 활성화. 종전엔 한 뜻뿐이라 재시작 스크립트로 띄운
///   실기 인스턴스에서 156차의 보조 창 활성화가 무효였다.
pub(crate) fn no_activate_all() -> bool {
    headless() || std::env::var_os("NSQL_NO_ACTIVATE").is_some_and(|v| v != "startup")
}

pub(crate) fn no_activate_startup() -> bool {
    headless() || std::env::var_os("NSQL_NO_ACTIVATE").is_some()
}

/// ★ 헤드리스(D-436 · T-459 · 사용자 11-01 "맥·윈도우도 xvfb와 같은 기법"): `NSQL_HEADLESS=1`(0이 아니면) = **모든 창을 보이지 않게**
/// 만든다(OS 화면·포커스·입력·클립보드와 분리 = 3-OS 공통 · Linux는 그래도 X 서버가 필요하므로 Xvfb 위에서) · 주 창은 OS 재그리기 사건
/// (숨은 창에는 오지 않는다)에 기대지 않고 `about_to_wait`에서 스스로 그린다 · 기동 명령 `capture:<png>`가 프레임버퍼를 떨군다 ·
/// `NSQL_NO_ACTIVATE=1`을 함께 뜻한다(활성화·전경 0).
pub(crate) fn headless() -> bool {
    std::env::var_os("NSQL_HEADLESS").is_some_and(|v| v != "0")
}

/// ★ 모든 창은 **숨긴 채** 만든다(사용자 11-12 "변수·객체 찾기·로그 등 모든 팝업이 첫 화면이 까맣다"): 첫 present 직전에
///   `Presenter`가 보이고 활성화한다(설정 창 11-10의 길을 공통으로). 헤드리스는 영영 숨김.
/// 창 속성에 헤드리스를 입힌다(보이지 않게) — 모든 `create_window` 자리가 이 한 곳을 지난다.
pub(crate) fn attrs_headless(
    attrs: winit::window::WindowAttributes,
) -> winit::window::WindowAttributes {
    let _ = headless();
    if titles_on() {
        PENDING_TITLE.with(|p| *p.borrow_mut() = Some(attrs.title.clone()));
    }
    attrs.with_visible(false)
}

// ★ 창 제목 장부(T-524 ① · 11-29): winit `Window::title()`은 X11·Wayland에서 늘 빈 글이라 `capture:<png>@<제목>` ·
//   `windows.dump`가 Linux에서 창을 못 찾았다 → 앱이 정한 제목을 창 id로 적어 둔다. **기동 명령이 있을 때만**(자체 시험 ·
//   평소 비용 0). 만들 때 = `attrs_headless`가 제목을 맡아 두고 `Presenter::new`가 그 창 id로 옮긴다 · 바꿀 때 = [`set_title`].
thread_local! {
    static PENDING_TITLE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static TITLES: std::cell::RefCell<std::collections::HashMap<winit::window::WindowId, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn titles_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NSQL_STARTUP_CMD").is_some())
}

/// 방금 만든 창에 맡아 둔 제목을 붙인다(`Presenter::new`).
pub(crate) fn adopt_title(id: winit::window::WindowId) {
    if !titles_on() {
        return;
    }
    if let Some(t) = PENDING_TITLE.with(|p| p.borrow_mut().take()) {
        TITLES.with(|m| m.borrow_mut().insert(id, t));
    }
}

/// 창 제목을 바꾼다(장부도 함께) — 보조 창의 `set_title`은 이 길로.
pub(crate) fn set_title(w: &Window, title: &str) {
    w.set_title(title);
    if titles_on() {
        TITLES.with(|m| m.borrow_mut().insert(w.id(), title.to_string()));
    }
}

/// 창 제목: OS가 주면 그것 · 빈 글이면(X11·Wayland) 장부의 것.
pub(crate) fn title_of(w: &Window) -> String {
    let t = w.title();
    if !t.is_empty() {
        return t;
    }
    TITLES.with(|m| m.borrow().get(&w.id()).cloned().unwrap_or_default())
}

/// 창을 앞으로 — 자체 시험(`NSQL_NO_ACTIVATE=1`)에서는 **하지 않는다**(시험 인스턴스가 사용자의 전경 창·키 입력을 빼앗지 않게 ·
/// docs/61 §2). 새로 만드는 창의 기동 활성화는 `icon::with_icon`이 `no_activate_startup`으로 막는다.
pub(crate) fn focus(w: &winit::window::Window) {
    if !no_activate_all() {
        w.focus_window();
    }
}

#[cfg(not(windows))]
pub(crate) fn hwnd(_w: &Window) -> Option<isize> {
    None
}

/// X11 창 id(XWayland 포함) — Wayland 네이티브 창이면 `None`.
#[cfg(all(unix, not(target_os = "macos")))]
fn x11_window(w: &Window) -> Option<u32> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok(),
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        _ => None,
    }
}

/// `WM_TRANSIENT_FOR` + `_NET_WM_STATE_MODAL`(EWMH 클라이언트 메시지 · 이미 매핑된 창에도 유효). 자체 연결(`DISPLAY`) 한 번 · 짧게 쓰고 닫는다.
#[cfg(all(unix, not(target_os = "macos")))]
fn x11_set_transient_modal(owner: u32, child: u32) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, PropMode,
    };
    use x11rb::wrapper::ConnectionExt as _;
    let (conn, screen) = x11rb::connect(None)?;
    conn.change_property32(
        PropMode::REPLACE,
        child,
        AtomEnum::WM_TRANSIENT_FOR,
        AtomEnum::WINDOW,
        &[owner],
    )?;
    let state = conn.intern_atom(false, b"_NET_WM_STATE")?.reply()?.atom;
    let modal = conn
        .intern_atom(false, b"_NET_WM_STATE_MODAL")?
        .reply()?
        .atom;
    // 아직 매핑되지 않은 창은 WM이 매핑 때 **속성**을 읽는다(클라이언트 메시지는 버린다) → 속성에도 덧붙인다.
    conn.change_property32(PropMode::APPEND, child, state, AtomEnum::ATOM, &[modal])?;
    let root = conn.setup().roots[screen].root;
    // 이미 매핑된 창(재사용)은 EWMH 클라이언트 메시지로: data = [_NET_WM_STATE_ADD(1), 상태 원자, 0, 출처 = 응용(1), 0]
    let ev = ClientMessageEvent::new(32, child, state, [1u32, modal, 0, 1, 0]);
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        ev,
    )?;
    conn.flush()?;
    Ok(())
}
