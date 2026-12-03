//! 빈 창 바닥 측정(T-546 · docs/129 R1) — 이 OS에서 "창 하나를 띄워 첫 프레임을 내기까지"가 최소 얼마인가.
//!
//! 앱과 같은 판의 winit · softbuffer로 **아무것도 없는 창**을 앱과 같은 순서(숨긴 채 만들고 → 보이고 → 첫 프레임 제출)로 띄운 뒤
//! 누적 ms 한 줄을 stderr에 내고 끝난다. `scripts/perf.sh`가 이 값(`start.floor.*`)을 앱의 `[startup]` · `[startup:resumed]`와 견준다
//! — 앱 값에서 바닥을 뺀 것이 우리가 줄일 수 있는 몫이다.
//!
//! 사용: `cargo run --release -p nexa-sql --example bare_window`(창 크기 = 환경 변수 `NSQL_FLOOR_SIZE=1400,900` · 기본 그 값).
//! 창은 포커스를 가져가지 않는다(`with_active(false)` · macOS는 Accessory 정책 + 활성화 끔 = Dock · 전경 0) · 첫 프레임 뒤 바로 닫는다.
//! `NSQL_HEADLESS=1`이면 앱의 헤드리스(D-436)와 같게 **창을 끝까지 보이지 않고** 첫 프레임을 스스로 그린다(`perf.sh` 기본).

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

struct Floor {
    boot: Instant,
    marks: Vec<(&'static str, u128)>,
    size: (f64, f64),
    win: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    done: bool,
    headless: bool,
}

impl Floor {
    fn mark(&mut self, what: &'static str) {
        self.marks.push((what, self.boot.elapsed().as_millis()));
    }
}

impl Floor {
    /// 첫 프레임: 표면 크기 맞춤 → 단색 채움 → 제출 → 누적 ms 한 줄 → 종료.
    fn paint(&mut self, el: &ActiveEventLoop) {
        let (Some(win), Some(surface)) = (self.win.as_ref(), self.surface.as_mut()) else {
            return;
        };
        let sz = win.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(sz.width), NonZeroU32::new(sz.height)) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            el.exit();
            return;
        }
        if let Ok(mut buf) = surface.buffer_mut() {
            buf.fill(0x0020_2428);
            let _ = buf.present();
        }
        self.done = true;
        self.marks.push(("paint", self.boot.elapsed().as_millis()));
        let line: Vec<String> = self.marks.iter().map(|(k, v)| format!("{k} {v}")).collect();
        eprintln!(
            "[floor] {} (ms since main) · {}x{} px{}",
            line.join(" · "),
            sz.width,
            sz.height,
            if self.headless { " · headless" } else { "" }
        );
        el.exit();
    }
}

impl ApplicationHandler for Floor {
    /// 헤드리스: 숨은 창에는 OS 재그리기 사건이 오지 않는다 → 유휴 틱에서 스스로 그린다(앱의 `about_to_wait`와 같은 길).
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.headless && !self.done && self.surface.is_some() {
            self.paint(el);
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        self.mark("resumed");
        let attrs = Window::default_attributes()
            .with_title("Nexa SQL floor probe")
            .with_visible(false)
            .with_active(false)
            .with_inner_size(winit::dpi::LogicalSize::new(self.size.0, self.size.1));
        let Ok(win) = el.create_window(attrs) else {
            eprintln!("[floor] create_window failed");
            el.exit();
            return;
        };
        let win = Rc::new(win);
        self.mark("created");
        if !self.headless {
            win.set_visible(true);
        }
        self.mark("visible");
        let surface = softbuffer::Context::new(win.clone())
            .and_then(|ctx| softbuffer::Surface::new(&ctx, win.clone()));
        match surface {
            Ok(s) => self.surface = Some(s),
            Err(e) => {
                eprintln!("[floor] surface failed: {e}");
                el.exit();
                return;
            }
        }
        self.mark("surface");
        win.request_redraw();
        self.win = Some(win);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested if !self.done => self.paint(el),
            _ => {}
        }
    }
}

fn main() {
    let boot = Instant::now();
    let size = std::env::var("NSQL_FLOOR_SIZE")
        .ok()
        .and_then(|s| {
            let (w, h) = s.split_once(',')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        })
        .unwrap_or((1400.0, 900.0));
    let headless = std::env::var_os("NSQL_HEADLESS").is_some_and(|v| v != "0");
    let mut app = Floor {
        boot,
        marks: Vec::new(),
        size,
        win: None,
        surface: None,
        done: false,
        headless,
    };
    let mut b = EventLoop::builder();
    // macOS: winit은 기동 때 앱을 활성화한다(전경을 가져간다) → 측정 프로그램은 늘 Accessory + 활성화 끔(앱의 `NSQL_NO_ACTIVATE`와 같은 길).
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS as _};
        b.with_activation_policy(ActivationPolicy::Accessory)
            .with_activate_ignoring_other_apps(false);
    }
    let Ok(el) = b.build() else {
        eprintln!("[floor] event loop failed");
        return;
    };
    app.mark("event_loop");
    let _ = el.run_app(&mut app);
}
