//! 전역 패닉 기록(12-22 · Windows에서 저장 중 종료 = 원인 글이 어디에도 남지 않았다).
//!
//! GUI 판은 `windows_subsystem = "windows"`라 stderr가 없다 — 패닉 글 · 위치가 그대로 사라진다. 패닉 훅이 설정 폴더
//! `crash/panic-<시각>.txt`에 **버전 · 스레드 · 글 · 위치 · 역추적**을 남긴 뒤 종전 훅(stderr)을 그대로 부른다.
//! - 어느 스레드든 기록한다(`catch_unwind`로 가둔 워커 · 구조 편집기 탭의 패닉도 — 그쪽은 프로세스가 살아남는다).
//! - 서버로 보내지 않는다 · 사용자가 열어 보고 전달하는 파일(글은 영어 고정 = 로그 규칙).
//! - 훅 안에서 다시 패닉하면 프로세스가 abort한다 → 훅 본문은 표준 라이브러리만 쓰고 실패는 전부 삼킨다.
//! - 파일 수 상한 [`KEEP`](오래된 것부터 지운다 · docs/39 §3 디스크 부하원).

use std::path::{Path, PathBuf};

/// 남겨 두는 기록 수.
const KEEP: usize = 20;

/// 훅을 건다(기동 때 한 번 · `main` 맨 앞).
pub(crate) fn install() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        let th = std::thread::current();
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let body = report(secs, th.name().unwrap_or("(unnamed)"), &msg, &loc, &bt);
        if let Some(dir) = nsql_settings::config_dir() {
            let _ = write_in(&dir.join("crash"), secs, &body);
        }
        prev(info);
    }));
}

/// 기록 글(영어 고정). 순수.
pub(crate) fn report(unix_ms: u128, thread: &str, msg: &str, loc: &str, backtrace: &str) -> String {
    format!(
        "Nexa SQL - internal error (panic) report\nTime (unix ms): {unix_ms}\nVersion: {} ({} {})\nThread: {thread}\nMessage: {}\nLocation: {}\n\nNothing in this file was sent anywhere. Please attach it when reporting the problem.\n\n--- backtrace ---\n{backtrace}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if msg.is_empty() { "(no message)" } else { msg },
        if loc.is_empty() { "(unknown)" } else { loc },
    )
}

/// `<폴더>/panic-<unix ms>.txt`에 쓰고 오래된 기록을 [`KEEP`]개까지 줄인다 — 쓴 경로.
pub(crate) fn write_in(dir: &Path, unix_ms: u128, body: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let f = dir.join(format!("panic-{unix_ms}.txt"));
    std::fs::write(&f, body)?;
    let mut old: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("panic-") && n.ends_with(".txt"))
        })
        .collect();
    // 이름의 시각(자릿수가 같다) 순 = 오래된 것 먼저.
    old.sort();
    let drop = old.len().saturating_sub(KEEP);
    for p in old.into_iter().take(drop) {
        let _ = std::fs::remove_file(p);
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_has_message_location_and_version() {
        let r = report(
            1_700_000_000_000,
            "main",
            "byte index 6 is not a char boundary",
            "a.rs:1:2",
            "bt",
        );
        assert!(r.contains("Message: byte index 6 is not a char boundary"));
        assert!(r.contains("Location: a.rs:1:2"));
        assert!(r.contains(env!("CARGO_PKG_VERSION")));
        assert!(report(0, "t", "", "", "").contains("Message: (no message)"));
    }

    #[test]
    fn writes_and_keeps_only_the_newest() {
        let dir = std::env::temp_dir().join(format!("nsql-crashlog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for i in 0..(KEEP as u128 + 5) {
            let f = write_in(&dir, 1_700_000_000_000 + i, "x").expect("write");
            assert!(f.is_file());
        }
        // 다른 파일(구조 편집기 보고)은 건드리지 않는다.
        std::fs::write(dir.join("objedit-1.txt"), "y").expect("write");
        let _ = write_in(&dir, 1_700_000_000_100, "x").expect("write");
        let names: Vec<String> = std::fs::read_dir(&dir)
            .expect("read")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names.iter().filter(|n| n.starts_with("panic-")).count(),
            KEEP
        );
        assert!(
            names.iter().any(|n| n == "panic-1700000000100.txt"),
            "가장 새 것은 남는다"
        );
        assert!(
            !names.iter().any(|n| n == "panic-1700000000000.txt"),
            "가장 오래된 것은 지운다"
        );
        assert!(names.iter().any(|n| n == "objedit-1.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
