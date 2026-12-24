//! OS 클립보드(텍스트) — 편집기 복사/잘라내기/붙여넣기(사용자 09-14 *"copy/paste가 SQL 창에서 동작하지 않아"*).
//!
//! 컨트롤(nexa-ctl `TextBox`)은 OS를 모른다 — 선택 텍스트를 돌려주고 붙여넣을 텍스트를 받을 뿐(DR-2). 잇는 것은 호스트 몫.
//! 외부 crate 0:
//! | OS | 읽기 | 쓰기 |
//! |---|---|---|
//! | Windows | `OpenClipboard` + `GetClipboardData(CF_UNICODETEXT)` (user32/kernel32 직접) | `EmptyClipboard` + `SetClipboardData` |
//! | macOS | `pbpaste` | `pbcopy` |
//! | Linux | `wl-paste` → `xclip -o` → `xsel -o` | `wl-copy` → `xclip -i` → `xsel -i` |
//!
//! nexa-clip(`nclip-plat/clipboard.rs`)의 다중 표현·HWND 배타 오픈은 클립보드 **관리자**용이라 여기서는 텍스트 한 표현만.
//! 실패는 `None`/`false` — 호출측이 상태줄에 알린다(조용히 삼키지 않는다).

/// 클립보드 텍스트(없거나 텍스트가 아니면 `None`).
pub(crate) fn read_text() -> Option<String> {
    imp::read()
}

/// 텍스트 게시. 실패 = `false`.
/// ★ 클립보드 이미지(docs/110 §14-4 · 11-11 · AI 첨부): Windows `CF_DIB`(24/32bpp 무압축)를 PNG 바이트로 · 다른 OS·형식은 `None`.
/// 12-25(T-581) = **압축 PNG**로 · API 용량 상한에 맞춰 필요하면 절반씩 줄인다(종전 = 저장 블록이라 화면 캡처가 15 MB).
#[must_use]
pub(crate) fn read_image_png() -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        imp::read_dib().map(|(w, h, px)| {
            crate::png::encode_fit(
                w,
                h,
                &px,
                crate::ai::IMAGE_OWN_MAX,
                crate::ai::IMAGE_SIDE_MAX,
            )
            .0
        })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub(crate) fn write_text(text: &str) -> bool {
    imp::write(text)
}

/// 텍스트 + HTML(서식 · 구문 색) 동시 게시(사용자 09-14 — PPT/Word에 같은 모양으로 붙여넣기).
/// Windows = `CF_UNICODETEXT` + 등록 형식 `HTML Format`(CF_HTML) · macOS = osascript(«class HTML» + 문자열) ·
/// Linux = X11 소유권에 `text/html`을 함께(10-24 · T-60 · `clipboard_x11::write_rich`) · CLI 도구 폴백은 텍스트만. 실패 = `false`.
pub(crate) fn write_rich(text: &str, html: &str) -> bool {
    imp::write_rich(text, html)
}

/// CF_HTML 컨테이너(헤더 오프셋은 UTF-8 바이트 · 10자리 고정). 부르는 쪽 = Windows `imp`뿐(macOS = «class HTML» · Linux = X11 `text/html` 원문).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn cf_html(fragment: &str) -> Vec<u8> {
    let head_len = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n".len();
    let pre = "<html><body><!--StartFragment-->";
    let post = "<!--EndFragment--></body></html>";
    let start_html = head_len;
    let start_frag = start_html + pre.len();
    let end_frag = start_frag + fragment.len();
    let end_html = end_frag + post.len();
    let header = format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_frag:010}\r\nEndFragment:{end_frag:010}\r\n"
    );
    let mut v = Vec::with_capacity(end_html + 1);
    v.extend_from_slice(header.as_bytes());
    v.extend_from_slice(pre.as_bytes());
    v.extend_from_slice(fragment.as_bytes());
    v.extend_from_slice(post.as_bytes());
    v
}

/// DIB 바이트(BITMAPINFOHEADER부터) → 픽셀(순수 함수 · 시험).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn decode_dib(b: &[u8]) -> Option<(u32, u32, Vec<u32>)> {
    let rd32 = |o: usize| -> Option<u32> {
        b.get(o..o + 4)
            .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
    };
    let rd16 =
        |o: usize| -> Option<u16> { b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]])) };
    let hdr = rd32(0)? as usize;
    if hdr < 40 {
        return None;
    }
    let w = rd32(4)? as i32;
    let h = rd32(8)? as i32;
    let bpp = rd16(14)? as usize;
    let comp = rd32(16)?;
    if w <= 0 || h == 0 || !(bpp == 24 || bpp == 32) || !(comp == 0 || comp == 3) {
        return None;
    }
    let colors = rd32(32)? as usize;
    let mut off = hdr;
    if comp == 3 && hdr == 40 {
        off += 12;
    }
    off += colors * 4;
    let (w, hh) = (w as usize, h.unsigned_abs() as usize);
    let stride = (w * bpp / 8).div_ceil(4) * 4;
    if b.len() < off + stride * hh {
        return None;
    }
    let mut px = Vec::with_capacity(w * hh);
    for y in 0..hh {
        // 양수 높이 = 아래→위 저장.
        let row = if h > 0 { hh - 1 - y } else { y };
        let base = off + row * stride;
        for x in 0..w {
            let i = base + x * bpp / 8;
            let (bl, g, r) = (b[i], b[i + 1], b[i + 2]);
            px.push((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(bl));
        }
    }
    Some((w as u32, hh as u32, px))
}

#[cfg(test)]
mod dib_tests {
    #[test]
    fn decodes_24bpp_bottom_up() {
        // 2×2 · 24bpp · 행 stride 8(2*3 → 8) · 아래 행이 먼저.
        let mut b = vec![0u8; 40];
        b[0] = 40;
        b[4] = 2;
        b[8] = 2;
        b[12] = 1;
        b[14] = 24;
        // 아래 행: (B,G,R) = 파랑, 초록 · 위 행: 빨강, 흰색.
        b.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0]);
        b.extend_from_slice(&[0, 0, 255, 255, 255, 255, 0, 0]);
        let (w, h, px) = super::decode_dib(&b).expect("dib");
        assert_eq!((w, h), (2, 2));
        assert_eq!(px, vec![0x00FF_0000, 0x00FF_FFFF, 0x0000_00FF, 0x0000_FF00]);
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: isize) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> Handle;
        fn SetClipboardData(format: u32, mem: Handle) -> Handle;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn RegisterClipboardFormatW(name: *const u16) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
        fn GlobalLock(h: Handle) -> *mut c_void;
        fn GlobalUnlock(h: Handle) -> i32;
        fn GlobalFree(h: Handle) -> Handle;
        fn GlobalSize(h: Handle) -> usize;
    }
    const CF_UNICODETEXT: u32 = 13;
    const CF_DIB: u32 = 8;
    const GMEM_MOVEABLE: u32 = 0x0002;

    /// 다른 앱이 잠깐 열어 둔 경우를 위해 짧게 재시도(관리자 앱 관례 · 최대 ~50ms).
    fn open() -> bool {
        for _ in 0..5 {
            // SAFETY: 인자 없는 Win32 호출.
            if unsafe { OpenClipboard(0) } != 0 {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    pub(super) fn read() -> Option<String> {
        // SAFETY: 형식 질의는 부작용 없음.
        if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0 || !open() {
            return None;
        }
        let out = (|| {
            // SAFETY: 클립보드를 열었다. 핸들은 시스템 소유 — 잠그고 읽고 풀 뿐 해제하지 않는다.
            unsafe {
                let h = GetClipboardData(CF_UNICODETEXT);
                if h.is_null() {
                    return None;
                }
                let p = GlobalLock(h) as *const u16;
                if p.is_null() {
                    return None;
                }
                let max = GlobalSize(h) / 2;
                let mut n = 0usize;
                while n < max && *p.add(n) != 0 {
                    n += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                GlobalUnlock(h);
                Some(s)
            }
        })();
        // SAFETY: 위에서 열었다.
        unsafe {
            CloseClipboard();
        }
        out
    }

    /// ★ `CF_DIB` → (폭, 높이, `0x00RRGGBB` 행우선 위→아래). BITMAPINFOHEADER · 24/32bpp · BI_RGB(0)/BI_BITFIELDS(3 · 표준 마스크)만.
    pub(super) fn read_dib() -> Option<(u32, u32, Vec<u32>)> {
        // SAFETY: 형식 질의는 부작용 없음.
        if unsafe { IsClipboardFormatAvailable(CF_DIB) } == 0 || !open() {
            return None;
        }
        let out = (|| {
            // SAFETY: 클립보드를 열었다 · 핸들은 시스템 소유(잠그고 읽고 풀 뿐).
            unsafe {
                let h = GetClipboardData(CF_DIB);
                if h.is_null() {
                    return None;
                }
                let p = GlobalLock(h) as *const u8;
                if p.is_null() {
                    return None;
                }
                let bytes = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
                GlobalUnlock(h);
                super::decode_dib(&bytes)
            }
        })();
        // SAFETY: 위에서 열었다.
        unsafe {
            CloseClipboard();
        }
        out
    }

    /// 바이트 블록을 GMEM_MOVEABLE로 복사해 시스템에 넘긴다(성공 시 소유권 이전).
    unsafe fn put(format: u32, bytes: &[u8]) -> bool {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(h);
        if SetClipboardData(format, h).is_null() {
            GlobalFree(h);
            return false;
        }
        true
    }

    pub(super) fn write_rich(text: &str, html: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let name: Vec<u16> = "HTML Format"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut cf = super::cf_html(html);
        cf.push(0);
        if !open() {
            return false;
        }
        // SAFETY: 위에서 열었다 · 블록은 put()이 소유권을 넘긴다.
        let ok = unsafe {
            let fmt = RegisterClipboardFormatW(name.as_ptr());
            EmptyClipboard() != 0
                && put(
                    CF_UNICODETEXT,
                    std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2),
                )
                && (fmt == 0 || put(fmt, &cf))
        };
        // SAFETY: 위에서 열었다.
        unsafe {
            CloseClipboard();
        }
        ok
    }

    pub(super) fn write(text: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        if !open() {
            return false;
        }
        let ok = (|| {
            // SAFETY: GMEM_MOVEABLE 블록을 채워 SetClipboardData에 넘기면 소유권이 시스템으로 간다(성공 시 해제 금지).
            unsafe {
                let h = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
                if h.is_null() {
                    return false;
                }
                let p = GlobalLock(h) as *mut u16;
                if p.is_null() {
                    GlobalFree(h);
                    return false;
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
                GlobalUnlock(h);
                if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT, h).is_null() {
                    GlobalFree(h);
                    return false;
                }
                true
            }
        })();
        // SAFETY: 위에서 열었다.
        unsafe {
            CloseClipboard();
        }
        ok
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    /// ★ 외부 클립보드 명령은 **UTF-8 로캘을 고정**해 띄운다(130차 mac · 10-17 · 사용자 "VS Code에서 복사한 한글이 `?`로 붙음"):
    ///   macOS `pbpaste`/`pbcopy`는 현재 로캘로 변환하는데 Finder·`open`·Dock으로 뜬 GUI 앱은 셸의 `LANG`을 물려받지 않아 C 로캘 =
    ///   비ASCII가 전부 `?`(읽기) · 바이트 깨짐(쓰기)이 된다(재현 = `env -i pbpaste -pboard find` → `?? ???`). 직접 입력은 멀쩡하고
    ///   붙여넣기만 깨지는 이유. `en_US.UTF-8`은 macOS 기본 내장 · Linux에 없으면 C로 돌아가지만 xclip/xsel/wl-*은 변환하지 않는다.
    fn cmd(name: &str) -> Command {
        let mut c = Command::new(name); // console-ok: cfg(not(windows)) 모듈
        c.env("LC_ALL", "en_US.UTF-8");
        c
    }

    #[cfg(target_os = "macos")]
    const READERS: &[(&str, &[&str])] = &[("pbpaste", &[])];
    #[cfg(target_os = "macos")]
    const WRITERS: &[(&str, &[&str])] = &[("pbcopy", &[])];
    #[cfg(not(target_os = "macos"))]
    const READERS: &[(&str, &[&str])] = &[
        ("wl-paste", &["--no-newline"]),
        ("xclip", &["-selection", "clipboard", "-o"]),
        ("xsel", &["--clipboard", "--output"]),
    ];
    #[cfg(not(target_os = "macos"))]
    const WRITERS: &[(&str, &[&str])] = &[
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard", "-i"]),
        ("xsel", &["--clipboard", "--input"]),
    ];

    pub(super) fn read() -> Option<String> {
        // ★ Linux = X11 selection **직접**(외부 프로그램 없이 · 09-26). 실패하면 아래 CLI 경로로 폴백.
        #[cfg(all(unix, not(target_os = "macos")))]
        if crate::settings_clip_native() {
            if let Some(s) = crate::clipboard_x11::read() {
                return Some(s);
            }
        }
        for (cmd, args) in READERS {
            if let Ok(out) = self::cmd(cmd).args(*args).output() {
                if out.status.success() {
                    return Some(String::from_utf8_lossy(&out.stdout).into_owned());
                }
            }
        }
        None
    }

    /// macOS: AppleScript로 HTML + 문자열을 함께 올린다 · Linux: X11 `text/html` 대상(10-24) · 실패/그 밖 = 텍스트만.
    pub(super) fn write_rich(text: &str, html: &str) -> bool {
        #[cfg(target_os = "macos")]
        {
            let hex: String = html.bytes().map(|b| format!("{b:02X}")).collect();
            let esc = text.replace('\\', "\\\\").replace('"', "\\\"");
            let script =
                format!("set the clipboard to {{«class HTML»:«data HTML{hex}», string:\"{esc}\"}}");
            if cmd("osascript")
                .args(["-e", &script])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                return true;
            }
        }
        // ★ Linux(10-24 · T-60): X11 소유권에 `text/html`을 함께 올린다 · 끄거나 실패하면 텍스트만(CLI 경로).
        #[cfg(all(unix, not(target_os = "macos")))]
        if crate::settings_clip_native() && crate::clipboard_x11::write_rich(text, html) {
            return true;
        }
        let _ = html;
        write(text)
    }

    pub(super) fn write(text: &str) -> bool {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let native = crate::settings_clip_native();
            if std::env::var_os("NSQL_TRACE_CLIP").is_some() {
                eprintln!("[clip] write: {} bytes · x11_native={native}", text.len());
            }
            if native && crate::clipboard_x11::write(text) {
                return true;
            }
        }
        for (cmd, args) in WRITERS {
            let Ok(mut child) = self::cmd(cmd)
                .args(*args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                continue;
            };
            let written = child
                .stdin
                .take()
                .map(|mut s| s.write_all(text.as_bytes()).is_ok())
                .unwrap_or(false);
            if written && child.wait().map(|s| s.success()).unwrap_or(false) {
                return true;
            }
        }
        false
    }
}
