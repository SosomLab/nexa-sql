//! **화면 내보내기 한 곳**(T-147 · D-133 ② · docs/62 §2) — 모든 창이 이 타입으로 픽셀을 낸다.
//!
//! - 기본 = `softbuffer`(3-OS 공통 · 종전 그대로).
//! - macOS이고 설정 `gfx.mac_present = iosurface`(선택 · 기본은 softbuffer)면 nexa-sys `LayerPresenter`(IOSurface 풀 · 할당 0 · 복사 0 ·
//!   색 맞춤은 합성기) — 만들기에 실패하면 조용히 `softbuffer`로 돌아간다.
//!
//! 모양은 `softbuffer::Surface`와 같다(`resize` → `buffer_mut` → 그리기 → `present`) — 창 코드가 뒷단을 모른다.
//! 방식은 **창을 만들 때** 정해진다(설정을 바꾸면 새로 여는 창부터 · 메인 창은 재시작 뒤).
//!
//! ★ **유휴 해제**(118차 mac · nexa-ui 193차 `LayerPresenter::trim_idle`): IOSurface 풀(≤4장 · 213차)은 레티나 메인 창에서 장당 ≈16 MB다.
//! 마지막 프레임 뒤 `gfx.mac_present_trim_ms`(1500 · 0 = 끔) 동안 프레임이 없으면 호스트 틱이 [`Presenter::trim_if_idle`]로 앞 장(+잠긴 장)만
//! 남긴다 — 다음 프레임은 새 장을 만든다(유휴 메모리 ↔ 첫 프레임 `IOSurfaceCreate` 1회의 거래). softbuffer = 할 일 없음(0).
//!
//! ★ **모든 창의 유휴 해제 · 표면 집계**(T-549 · 12-09): 종전에는 메인 창만 유휴 해제를 받아 보조 창(접속 창 등)의 풀이 닫힐 때까지
//! 남았다(로그인 화면 실측 = 표면 42 MB 가운데 접속 창 몫 23 MB). 이제 `Presenter`가 만들어질 때 **등록부**(메인 스레드 전용)에
//! 오르고 호스트 틱은 [`trim_idle_all`] · [`next_idle_deadline`] 둘만 부른다 — 창마다 틱 코드를 두지 않는다. 메모리 창의 "표면"도
//! 등록부 합계([`surfaces_bytes`])라 보조 창 몫이 빠지지 않는다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use winit::window::{Window, WindowId};

/// 설정 `gfx.mac_present`가 `iosurface`인가(기동·설정 변경 때 호스트가 맞춘다).
static MAC_LAYER: AtomicBool = AtomicBool::new(false);

/// 설정값을 알린다(`"iosurface"` = 켬 · 그 밖 = `softbuffer` = 기본).
pub(crate) fn set_mode(setting: &str) {
    MAC_LAYER.store(setting == "iosurface", Ordering::Relaxed);
}

/// IOSurface 경로를 쓸 것인가 — macOS **이고** 설정이 켜져 있을 때만(순수 판정 · MC/DC 테스트).
pub(crate) fn use_layer(macos: bool, setting_on: bool) -> bool {
    macos && setting_on
}

type Soft = softbuffer::Surface<Rc<Window>, Rc<Window>>;

thread_local! {
    /// ★ T-459 2차(217차 · 11-01): 창 id별 **다음 프레임 캡처** 요청 — 어느 창(보조 창 포함)이든 자기 Presenter가 present 직전에
    ///   프레임버퍼를 PNG로 떨군다(기동 명령 `capture:<png>@<창 제목>` · 창별 paint 코드는 건드리지 않는다).
    static CAPTURE: RefCell<HashMap<WindowId, PathBuf>> = RefCell::new(HashMap::new());
}

/// 다음 프레임의 프레임버퍼를 `path`에 PNG로(창 하나 · 한 번).
pub(crate) fn request_capture(id: WindowId, path: PathBuf) {
    CAPTURE.with(|m| {
        m.borrow_mut().insert(id, path);
    });
}

/// 창 하나의 프레임 상태 — `Presenter`와 등록부가 함께 본다.
struct Shared {
    /// 마지막으로 프레임 버퍼를 빌린 시각(유휴 판정의 기준).
    last_frame: Cell<Instant>,
    /// 마지막 프레임 뒤 유휴 해제를 이미 했는가(한 번만 · 다음 프레임이 되돌린다).
    trimmed: Cell<bool>,
    /// 프레임 버퍼를 빌려 준 동안(= 그리는 중) — 이 동안은 등록부가 풀을 건드리지 않는다.
    busy: Cell<bool>,
    /// 마지막 `resize` 크기(표면 집계).
    size: Cell<(u32, u32)>,
}

/// 등록부 한 줄. `layer` = IOSurface 뒷단의 풀(softbuffer = null).
struct Entry {
    shared: Rc<Shared>,
    layer: *mut nexa_sys::layer_present::LayerPresenter,
}

thread_local! {
    /// 살아 있는 `Presenter` 전부(창 코드는 전부 메인 스레드 = 이벤트 루프).
    static REGISTRY: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// ★ 모든 창의 유휴 해제(T-549): 마지막 프레임 뒤 `idle` 동안 프레임이 없던 창의 IOSurface 풀을 앞 장만 남긴다.
/// 돌려주는 값 = 놓은 장 수의 합(0 = 할 일 없음 · softbuffer · 끔 · 이미 함 · 아직 이르다).
pub(crate) fn trim_idle_all(now: Instant, idle: Duration) -> usize {
    REGISTRY.with(|r| {
        let mut dropped = 0;
        for e in r.borrow().iter() {
            let since = now
                .saturating_duration_since(e.shared.last_frame.get())
                .as_millis() as u64;
            if e.shared.busy.get()
                || !trim_due(
                    !e.layer.is_null(),
                    e.shared.trimmed.get(),
                    idle.as_millis() as u64,
                    since,
                )
            {
                continue;
            }
            e.shared.trimmed.set(true);
            // SAFETY: `layer`는 `Presenter`가 쥔 `Box<LayerPresenter>`의 주소다 — 상자라 `Presenter`가 옮겨져도 주소가 그대로이고,
            //         `Presenter`가 죽을 때 `Drop`이 이 줄을 등록부에서 먼저 지운다. 전부 메인 스레드에서만 돌고, 프레임 버퍼를
            //         빌려 준 동안(`busy`)은 위에서 건너뛰므로 이 풀을 가리키는 다른 `&mut`가 동시에 살아 있지 않다.
            dropped += unsafe { (*e.layer).trim_idle() };
        }
        dropped
    })
}

/// 유휴 해제가 **남아 있는** 창 가운데 가장 이른 시각(호스트가 다음 깨움을 여기에 맞춘다) · 없으면 `None`.
pub(crate) fn next_idle_deadline(idle: Duration) -> Option<Instant> {
    if idle.is_zero() {
        return None;
    }
    REGISTRY.with(|r| {
        r.borrow()
            .iter()
            .filter(|e| !e.layer.is_null() && !e.shared.trimmed.get())
            .map(|e| e.shared.last_frame.get() + idle)
            .min()
    })
}

/// 모든 창이 지금 쥔 표면(프레임 버퍼) 바이트 = 창마다 픽셀 × 4 × 쥔 장수(IOSurface = 풀 길이 · softbuffer = 1).
pub(crate) fn surfaces_bytes() -> u64 {
    REGISTRY.with(|r| {
        r.borrow()
            .iter()
            .map(|e| {
                let (w, h) = e.shared.size.get();
                let n = if e.layer.is_null() {
                    1
                } else {
                    // SAFETY: 위 `trim_idle_all`과 같다(읽기만 한다).
                    unsafe { (*e.layer).pool_len() as u64 }
                };
                u64::from(w) * u64::from(h) * 4 * n
            })
            .sum()
    })
}

enum Kind {
    Soft {
        surface: Soft,
        /// 컨텍스트는 표면보다 오래 살아야 한다.
        _ctx: softbuffer::Context<Rc<Window>>,
    },
    Layer {
        /// 상자 = 등록부가 주소를 쥔다(`Presenter`는 창 코드가 `take`로 옮긴다).
        p: Box<nexa_sys::layer_present::LayerPresenter>,
        win: Rc<Window>,
    },
}

/// 창 하나의 내보내기.
pub(crate) struct Presenter {
    kind: Kind,
    /// 이 창의 id(캡처 요청 조회) · 마지막 `resize` 크기(PNG 가로·세로).
    win_id: WindowId,
    size: (u32, u32),
    /// 프레임 상태(등록부와 함께 본다).
    shared: Rc<Shared>,
    /// ★ 숨긴 채 만든 창(모든 창 · `winfocus::attrs_headless`)을 **첫 present 직전에** 보이고 그 뒤 활성화(사용자 11-12 "모든 팝업
    ///   창이 첫 화면이 까맣다" · 설정 창 11-10의 길을 공통으로). 헤드리스면 영영 숨김.
    win: Rc<Window>,
    show_pending: bool,
}

/// 유휴 해제를 **지금** 할 것인가(순수 판정 · MC/DC 테스트): IOSurface 뒷단이고 · 아직 안 했고 · 끄지 않았고(0) · 마지막 프레임 뒤 `idle_ms`가 지났다.
pub(crate) fn trim_due(layer: bool, trimmed: bool, idle_ms: u64, since_frame_ms: u64) -> bool {
    layer && !trimmed && idle_ms > 0 && since_frame_ms >= idle_ms
}

/// 그릴 버퍼(`[u32]` = `0x00RRGGBB` · 폭 × 높이). 다 그린 뒤 [`Buffer::present`].
pub(crate) struct Buffer<'a> {
    inner: Inner<'a>,
    size: (u32, u32),
    /// present 직전에 PNG로 떨굴 경로(★ T-459 2차 · 창 id 요청에서 왔다).
    capture: Option<PathBuf>,
    /// 첫 present인 숨긴 창 — present 직전에 보이고 뒤에 활성화(Windows는 "present → 보이기" 순서면 픽셀을 버린다 · 11-10).
    show: Option<Rc<Window>>,
    /// 빌려 준 동안 `busy` — 화면에 내면 푼다(내지 않고 버린 버퍼는 다음 프레임이 푼다 = 그동안 유휴 해제만 미뤄진다).
    shared: Rc<Shared>,
}

enum Inner<'a> {
    Soft(softbuffer::Buffer<'a, Rc<Window>, Rc<Window>>),
    Layer(nexa_sys::layer_present::Frame<'a>),
}

impl Presenter {
    /// 창에 붙인다. 실패 = `Err(사유)`.
    pub(crate) fn new(win: Rc<Window>) -> Result<Presenter, String> {
        let win_id = win.id();
        crate::winfocus::adopt_title(win_id);
        let show_pending = win.is_visible() == Some(false) && !crate::winfocus::headless();
        let shared = Rc::new(Shared {
            last_frame: Cell::new(Instant::now()),
            trimmed: Cell::new(false),
            busy: Cell::new(false),
            size: Cell::new((0, 0)),
        });
        if use_layer(cfg!(target_os = "macos"), MAC_LAYER.load(Ordering::Relaxed)) {
            if let Some(p) = layer_for(&win) {
                let mut p = Box::new(p);
                let layer: *mut nexa_sys::layer_present::LayerPresenter = &mut *p;
                REGISTRY.with(|r| {
                    r.borrow_mut().push(Entry {
                        shared: shared.clone(),
                        layer,
                    });
                });
                return Ok(Presenter {
                    kind: Kind::Layer {
                        p,
                        win: win.clone(),
                    },
                    win_id,
                    size: (0, 0),
                    shared,
                    win,
                    show_pending,
                });
            }
        }
        let ctx = softbuffer::Context::new(win.clone())
            .map_err(|e| format!("softbuffer context failed: {e}"))?;
        let surface = softbuffer::Surface::new(&ctx, win.clone())
            .map_err(|e| format!("softbuffer surface failed: {e}"))?;
        REGISTRY.with(|r| {
            r.borrow_mut().push(Entry {
                shared: shared.clone(),
                layer: std::ptr::null_mut(),
            });
        });
        Ok(Presenter {
            kind: Kind::Soft { surface, _ctx: ctx },
            win_id,
            size: (0, 0),
            shared,
            win,
            show_pending,
        })
    }

    /// 픽셀 크기를 맞춘다.
    pub(crate) fn resize(&mut self, w: NonZeroU32, h: NonZeroU32) -> Result<(), ()> {
        self.size = (w.get(), h.get());
        self.shared.size.set(self.size);
        match &mut self.kind {
            Kind::Soft { surface, .. } => surface.resize(w, h).map_err(|_| ()),
            Kind::Layer { p, win } => {
                if p.resize(w.get(), h.get(), win.scale_factor()) {
                    Ok(())
                } else {
                    Err(())
                }
            }
        }
    }

    /// 이번 프레임의 버퍼(= 프레임 시각 갱신 · 유휴 해제 상태 초기화).
    pub(crate) fn buffer_mut(&mut self) -> Result<Buffer<'_>, ()> {
        self.shared.last_frame.set(Instant::now());
        self.shared.trimmed.set(false);
        self.shared.busy.set(false);
        let capture = CAPTURE.with(|m| m.borrow_mut().remove(&self.win_id));
        let inner = match &mut self.kind {
            Kind::Soft { surface, .. } => surface.buffer_mut().map(Inner::Soft).map_err(|_| ())?,
            Kind::Layer { p, .. } => p.frame().map(Inner::Layer).ok_or(())?,
        };
        let show = if self.show_pending {
            self.show_pending = false;
            Some(self.win.clone())
        } else {
            None
        };
        self.shared.busy.set(true);
        Ok(Buffer {
            inner,
            size: self.size,
            capture,
            show,
            shared: self.shared.clone(),
        })
    }

    /// 이번 프레임 버퍼 — 창 크기에 표면을 맞춘 뒤 준다. 크기 0(최소화)·실패 = `None`(docs/93 §4: 보조 창 11곳의
    /// "크기 확인 → resize → buffer_mut" 상용구를 한 곳으로).
    pub(crate) fn frame(&mut self, size: winit::dpi::PhysicalSize<u32>) -> Option<Buffer<'_>> {
        let (w, h) = (NonZeroU32::new(size.width)?, NonZeroU32::new(size.height)?);
        self.resize(w, h).ok()?;
        self.buffer_mut().ok()
    }

    /// 지금 쥔 표면(프레임 버퍼) 장수 — IOSurface = 풀 길이(0~4 · 213차부터 상한 4 · 유휴 해제 뒤 1) · softbuffer = 1. 메모리 창 "표면" = 창 픽셀 × 4 × 이 값.
    pub(crate) fn surface_count(&self) -> u64 {
        match &self.kind {
            Kind::Soft { .. } => 1,
            Kind::Layer { p, .. } => p.pool_len() as u64,
        }
    }

    /// ★ 진단(nexa-ui 213차 · 130차 mac 깜빡임): 세 장이 다 바빠 **프레임을 건너뛴** 횟수(IOSurface만 · 합성기가 쥔 장엔 그리지 않는다 · softbuffer = 0).
    pub(crate) fn busy_reuse(&self) -> u64 {
        match &self.kind {
            Kind::Soft { .. } => 0,
            Kind::Layer { p, .. } => p.busy_reuse(),
        }
    }

    /// ★ 진단: 연속 건너뛰기 상한을 넘어 바쁜 장에 강제로 그린 횟수(0이어야 정상 · 이때만 빈 프레임 가능).
    pub(crate) fn forced(&self) -> u64 {
        match &self.kind {
            Kind::Soft { .. } => 0,
            Kind::Layer { p, .. } => p.forced(),
        }
    }

    /// 진단용 이름(`NSQL_TRACE_FRAMES`).
    pub(crate) fn backend(&self) -> &'static str {
        match self.kind {
            Kind::Soft { .. } => "softbuffer",
            Kind::Layer { .. } => "iosurface",
        }
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        // 등록부에서 먼저 뺀다(뒤에 `kind`가 풀을 놓는다 — 등록부가 죽은 주소를 보지 않게).
        REGISTRY.with(|r| {
            r.borrow_mut()
                .retain(|e| !Rc::ptr_eq(&e.shared, &self.shared));
        });
    }
}

impl Buffer<'_> {
    /// 버퍼 나이(T-224): 0 = 내용 미정(새 표면 · 크기 변경 뒤) · 1 = 바로 지난 프레임 · n = n프레임 전 내용(IOSurface 삼중 회전 3).
    pub(crate) fn age(&self) -> u8 {
        match &self.inner {
            Inner::Soft(b) => b.age(),
            Inner::Layer(f) => f.age(),
        }
    }

    /// 화면에 낸다.
    pub(crate) fn present(self) -> Result<(), ()> {
        self.finish(None)
    }

    /// 이 사각형들만 낸다(T-224 · softbuffer `present_with_damage` · IOSurface = 그 사각형만 알파 채움) — 쓸 사각형이 없으면 전체.
    pub(crate) fn present_damage(self, rects: &[nexa_ctl::geom::Rect]) -> Result<(), ()> {
        self.finish(Some(rects))
    }

    fn finish(self, damage: Option<&[nexa_ctl::geom::Rect]>) -> Result<(), ()> {
        // ★ T-459 2차: 요청된 창이면 present 직전 픽셀을 PNG로(보이든 숨었든 같은 픽셀 · 주 창은 `paint.rs`의 `capture_req` 길).
        if let Some(path) = &self.capture {
            let png = crate::png::encode(self.size.0, self.size.1, &self);
            if let Err(e) = std::fs::write(path, png) {
                eprintln!("[capture] {}: {e}", path.display());
            }
        }
        // 숨긴 채 만든 창의 첫 present: 보이기 → present → 활성화(순서가 바뀌면 Windows가 첫 픽셀을 버려 까맣게 보인다).
        if let Some(w) = &self.show {
            w.set_visible(true);
        }
        self.shared.busy.set(false);
        let r = match (self.inner, damage) {
            (Inner::Soft(b), None) => b.present().map_err(|_| ()),
            (Inner::Soft(b), Some(rects)) => {
                let dmg: Vec<softbuffer::Rect> = rects
                    .iter()
                    .filter_map(|r| {
                        Some(softbuffer::Rect {
                            x: u32::try_from(r.x.max(0)).ok()?,
                            y: u32::try_from(r.y.max(0)).ok()?,
                            width: NonZeroU32::new(u32::try_from(r.w).ok()?)?,
                            height: NonZeroU32::new(u32::try_from(r.h).ok()?)?,
                        })
                    })
                    .collect();
                if dmg.is_empty() {
                    b.present().map_err(|_| ())
                } else {
                    b.present_with_damage(&dmg).map_err(|_| ())
                }
            }
            (Inner::Layer(f), None) => {
                f.present();
                Ok(())
            }
            (Inner::Layer(f), Some(rects)) => {
                let dmg: Vec<(i32, i32, i32, i32)> =
                    rects.iter().map(|r| (r.x, r.y, r.w, r.h)).collect();
                f.present_damage(&dmg);
                Ok(())
            }
        };
        if let Some(w) = &self.show {
            crate::winfocus::focus(w);
        }
        r
    }
}

impl Deref for Buffer<'_> {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        match &self.inner {
            Inner::Soft(b) => b,
            Inner::Layer(f) => f.pixels(),
        }
    }
}

impl DerefMut for Buffer<'_> {
    fn deref_mut(&mut self) -> &mut [u32] {
        match &mut self.inner {
            Inner::Soft(b) => b,
            Inner::Layer(f) => f.pixels_mut(),
        }
    }
}

/// 창의 `NSView`에 IOSurface 레이어를 단다(macOS만 · 그 밖 = `None`).
fn layer_for(win: &Rc<Window>) -> Option<nexa_sys::layer_present::LayerPresenter> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = win.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(h) => {
            // SAFETY: winit이 준 살아 있는 NSView · `Presenter`가 창(`Rc<Window>`)을 함께 쥐어 뷰가 먼저 죽지 않는다 ·
            //         창 코드는 전부 메인 스레드(이벤트 루프)에서 돈다.
            unsafe { nexa_sys::layer_present::LayerPresenter::new(h.ns_view.as_ptr()) }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    /// MC/DC — 조건 둘이 각각 혼자 결과를 바꾼다.
    #[test]
    fn use_layer_mcdc() {
        use super::use_layer as f;
        assert!(f(true, true));
        assert!(!f(false, true), "macOS가 아니면 끔");
        assert!(!f(true, false), "설정이 softbuffer면 끔");
    }

    /// MC/DC — 네 조건이 각각 혼자 결과를 바꾼다(유휴 해제 판정).
    #[test]
    fn trim_due_mcdc() {
        use super::trim_due as f;
        assert!(f(true, false, 1500, 1500), "기준");
        assert!(!f(false, false, 1500, 1500), "softbuffer = 할 일 없음");
        assert!(!f(true, true, 1500, 1500), "이미 했다");
        assert!(!f(true, false, 0, 1500), "0 = 끔");
        assert!(!f(true, false, 1500, 1499), "아직 이르다");
        assert!(f(true, false, 1500, 99_999), "오래 지났어도 한 번");
    }
}
