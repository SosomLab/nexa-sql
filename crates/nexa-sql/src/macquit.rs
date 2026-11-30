//! macOS ⌘Q · 앱 메뉴 "Quit" → 앱의 종료 흐름(사용자 11-30 맥 기능 점검).
//!
//! winit(0.30)의 기본 앱 메뉴 Quit 항목은 `terminate:`를 부른다 → AppKit이 `applicationWillTerminate:`만 알리고 프로세스를 끝낸다 =
//! 창에 `CloseRequested`가 오지 않아 `request_exit_user`(결과 탭 미적용 편집 · 프로젝트 저장/물음 · 미저장 파일 탭 물음 ·
//! 미커밋 트랜잭션 확인)를 통째로 건너뛰었다. 여기서는 그 항목의 수신자·동작만 앱 쪽으로 바꾼다 = ⌘Q와 메뉴 클릭이 창 ×와
//! 같은 흐름을 탄다. Dock 메뉴의 종료 · 로그아웃 · 시스템 종료는 여전히 `terminate:`로 온다(가로챌 수 없다) → 그 경로는
//! `App::exiting`의 묻지 않는 저장(`exit_save_silent`)이 받는다.
//!
//! 다른 OS = 아무것도 하지 않는다(`install` = false · `take_requested` = 늘 false).

use std::sync::atomic::{AtomicBool, Ordering};

/// 사용자가 Quit을 골랐다(메뉴 동작 → UI 루프가 한 번 집어 간다).
static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Quit 요청이 있었으면 참(한 번만) — UI 루프가 깨어날 때마다 본다.
pub(crate) fn take_requested() -> bool {
    REQUESTED.swap(false, Ordering::AcqRel)
}

/// 앱 메뉴의 Quit 항목을 앱 쪽 수신자로 바꾼다. `wake` = 이벤트 루프를 깨우는 함수(메뉴 동작에서 부른다).
/// **메인 스레드 · 기동이 끝난 뒤**(winit이 기본 메뉴를 만든 뒤 = 첫 `resumed`). 메뉴가 없으면(자체 시험의 Accessory 정책 ·
/// 헤드리스) 거짓 = 종전 동작 그대로. 두 번 불러도 한 번만 바꾼다.
pub(crate) fn install(wake: impl Fn() + Send + Sync + 'static) -> bool {
    imp::install(Box::new(wake))
}

/// 자체 시험(기동 명령 `macquit.test:<menu|terminate>` · 키 주입 0 · 접근성 권한 불필요):
/// `menu` = 바꿔 둔 Quit 항목의 동작을 AppKit으로 실행(= ⌘Q · 메뉴 클릭과 같은 수신자 경로) ·
/// `terminate` = 다음 런루프 차례에 `NSApp terminate:`(= Dock 종료 · 로그아웃이 타는 경로 · 지금 처리 중인 사건 밖에서 돌게 미룬다).
/// 참 = 걸었다. 다른 OS · 메뉴 없음 = 거짓.
pub(crate) fn test_fire(kind: &str) -> bool {
    imp::test_fire(kind)
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub(super) fn install(_wake: Box<dyn Fn() + Send + Sync>) -> bool {
        false
    }
    pub(super) fn test_fire(_kind: &str) -> bool {
        false
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::REQUESTED;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{declare_class, msg_send, msg_send_id, mutability, sel, ClassType, DeclaredClass};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::MainThreadMarker;
    use std::cell::RefCell;
    use std::sync::atomic::Ordering;
    use std::sync::OnceLock;

    static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    thread_local! {
        /// `NSMenuItem.target`은 약한 참조다 → 수신자를 프로세스가 끝날 때까지 붙든다(메인 스레드 전용).
        static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
    }

    declare_class!(
        /// Quit 메뉴 동작 수신자 — 표식을 세우고 루프를 깨우는 것 외에 아무것도 모른다(nexa-clip `nclip-plat` 트레이 선례).
        struct Target;

        unsafe impl ClassType for Target {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "NsqlQuitTarget";
        }

        impl DeclaredClass for Target {
            type Ivars = ();
        }

        unsafe impl Target {
            #[method(nsqlQuit:)]
            fn quit(&self, _sender: Option<&AnyObject>) {
                REQUESTED.store(true, Ordering::Release);
                if let Some(w) = WAKE.get() {
                    w();
                }
            }
        }
    );

    pub(super) fn install(wake: Box<dyn Fn() + Send + Sync>) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false; // AppKit 규약 — 메인 스레드가 아니면 하지 않는다(fail-soft)
        };
        if TARGET.with(|t| t.borrow().is_some()) {
            return true;
        }
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: 메인 스레드 · NSApp 생성 뒤. 아래 호출은 전부 살아 있는 메뉴 객체의 읽기 + Quit 항목의 수신자·동작 대입뿐이다.
        unsafe {
            let Some(menu) = app.mainMenu() else {
                return false;
            };
            for i in 0..menu.numberOfItems() {
                let Some(sub) = menu.itemAtIndex(i).and_then(|top| top.submenu()) else {
                    continue;
                };
                for j in 0..sub.numberOfItems() {
                    let Some(item) = sub.itemAtIndex(j) else {
                        continue;
                    };
                    if item.action() != Some(sel!(terminate:)) {
                        continue;
                    }
                    let target: Retained<Target> = msg_send_id![Target::alloc(), init];
                    let _ = WAKE.set(wake);
                    item.setTarget(Some(&target));
                    item.setAction(Some(sel!(nsqlQuit:)));
                    TARGET.with(|t| *t.borrow_mut() = Some(target));
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn test_fire(kind: &str) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: 메인 스레드 · 살아 있는 NSApp·메뉴 객체 · `terminate:`는 인자 nil을 받는 표준 동작.
        unsafe {
            if kind == "terminate" {
                let nil: Option<&AnyObject> = None;
                let _: () = msg_send![&*app, performSelector: sel!(terminate:), withObject: nil, afterDelay: 0.0f64];
                return true;
            }
            let Some(menu) = app.mainMenu() else {
                return false;
            };
            for i in 0..menu.numberOfItems() {
                let Some(sub) = menu.itemAtIndex(i).and_then(|top| top.submenu()) else {
                    continue;
                };
                for j in 0..sub.numberOfItems() {
                    if sub.itemAtIndex(j).and_then(|it| it.action()) == Some(sel!(nsqlQuit:)) {
                        sub.performActionForItemAtIndex(j);
                        return true;
                    }
                }
            }
        }
        false
    }
}
