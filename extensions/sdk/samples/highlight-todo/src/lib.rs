//! **Highlight TODO(WASM)** — 장식 데모(ABI v1.4 · docs/131): 본문에서 표식 낱말(`TODO` · `FIXME` · `XXX`)을 찾아 **표시를 얹는다**
//! (`editor.decorate` — 본문 · 파일 · 설정은 바꾸지 않는다).
//!
//! - 편집(`edit` · 디바운스 뒤) · 문서 전환(`doc` activate) 사건과 명령 "Highlight TODO: Refresh"에서 본문을 읽어 다시 계산한다.
//!   사건 사이의 편집은 앱이 범위를 따라 옮긴다(이 확장을 다시 부르지 않는다).
//! - `TODO` = 채움(`warn`) · `FIXME` · `XXX` = 물결 밑줄(`danger`) — 층 둘.
//! - 명령 "Highlight TODO: Clear" = 층을 지운다(다음 편집 사건에서 다시 생긴다 · 끄려면 확장을 끈다).
//! - 큰 문서(앱 설정 `extensions.view_chars` 이상)에서는 앱이 알려 주는 **보이는 범위만** 훑는다(`Editor::view` · `view` 사건 —
//!   전체를 훑다 실행 한도를 다 쓰지 않게 · T-587). 표시는 보이는 범위(위아래 여유 포함)에만 있고 스크롤하면 따라온다.
//! - 낱말 경계 = 앞뒤가 영숫자 · `_`가 아닐 것 · 1 MB 글자까지(넘는 문서에는 앱이 본문을 주지 않는다).
//!
//! 빌드: `scripts/ext-build.sh highlight-todo`.

use nexa_ext_sdk::{Command, Deco, Editor, Effect, Event, Extension, Label, Meta, Settings};

const ID: &str = "highlight-todo";
const CMD_REFRESH: &str = "ext.highlight_todo.refresh";
const CMD_CLEAR: &str = "ext.highlight_todo.clear";
/// 한 번에 읽는 조각(글자) — 호스트의 읽기 상한(1 MB) 안.
const CHUNK: usize = 200_000;

struct HighlightTodo;

/// `text`(문서의 `base` 글자 위치부터)에서 낱말 `word`의 자리들(글자 인덱스 `[from, to)` · 낱말 경계만). 순수.
pub fn find_word(text: &[char], base: usize, word: &str) -> Vec<(usize, usize)> {
    let w: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    if w.is_empty() || text.len() < w.len() {
        return out;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut i = 0;
    while i + w.len() <= text.len() {
        if text[i..i + w.len()] == w[..] {
            let before = i > 0 && is_word(text[i - 1]);
            let after = text.get(i + w.len()).copied().is_some_and(is_word);
            if !before && !after {
                out.push((base + i, base + i + w.len()));
                i += w.len();
                continue;
            }
        }
        i += 1;
    }
    out
}

/// 본문의 `[from, to)`를 조각으로 읽어 (TODO 자리, FIXME · XXX 자리)를 모은다 — 조각 경계에 걸친 낱말을 놓치지 않게 8글자씩 겹쳐 읽는다.
fn scan(ed: &Editor, from: usize, to: usize) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
    let len = to.min(ed.len());
    let (mut todo, mut fix) = (Vec::new(), Vec::new());
    let mut at = from;
    while at < len {
        let end = (at + CHUNK).min(len);
        let text: Vec<char> = ed.text(at, end).chars().collect();
        if text.is_empty() {
            break;
        }
        todo.extend(find_word(&text, at, "TODO"));
        fix.extend(find_word(&text, at, "FIXME"));
        fix.extend(find_word(&text, at, "XXX"));
        if end >= len {
            break;
        }
        at = end - 8;
    }
    todo.sort_unstable();
    todo.dedup();
    fix.sort_unstable();
    fix.dedup();
    (todo, fix)
}

fn refresh(ed: &mut Editor) -> (usize, usize) {
    // 앱이 보이는 범위를 알려 주면(큰 문서) 그 범위만 · 아니면 전체.
    let (from, to) = ed.view().unwrap_or((0, ed.len()));
    let (todo, fix) = scan(ed, from, to);
    ed.decorate("todo", Deco::Fill, "warn", &todo);
    ed.decorate("fixme", Deco::Squiggly, "danger", &fix);
    (todo.len(), fix.len())
}

impl Extension for HighlightTodo {
    fn meta() -> Meta {
        Meta {
            id: ID.into(),
            name: "Highlight TODO".into(),
            settings_prefix: "ext.highlight_todo.".into(),
            commands: vec![
                Command::new(
                    CMD_REFRESH,
                    Label::new("Highlight TODO: Refresh", "Highlight TODO: 다시 표시"),
                ),
                Command::new(
                    CMD_CLEAR,
                    Label::new("Highlight TODO: Clear", "Highlight TODO: 표시 지우기"),
                ),
            ],
            menus: vec![],
            formatter: None,
            settings: vec![],
            prompts: vec![],
            settings_read: vec![],
            settings_write: vec![],
            stateful: false,
            capabilities: vec![
                "editor.read".into(),
                "editor.decorate".into(),
                "events".into(),
            ],
            events: vec!["edit".into(), "doc".into(), "view".into()],
        }
    }

    fn on_settings(_s: &Settings) -> Effect {
        Effect::default()
    }

    fn run(cmd: &str, ed: &mut Editor) -> bool {
        match cmd {
            CMD_REFRESH => {
                let (t, f) = refresh(ed);
                ed.status(&format!("Highlight TODO: {t} TODO · {f} FIXME/XXX"));
                true
            }
            CMD_CLEAR => {
                ed.clear_decorations("todo");
                ed.clear_decorations("fixme");
                ed.status("Highlight TODO: cleared");
                true
            }
            _ => false,
        }
    }

    fn on_event(e: &Event) -> bool {
        // 편집(디바운스 뒤) · 문서 전환 · 보이는 범위 바뀜(큰 문서의 스크롤)에서 다시 계산한다 — 본문은 이 사건들에만 온다
        // (열기 · 닫기 사건에는 오지 않는다).
        if e.kind == "edit" || e.kind == "view" || (e.kind == "doc" && e.what == "activate") {
            let mut ed = Editor;
            refresh(&mut ed);
            return true;
        }
        false
    }
}

nexa_ext_sdk::export_extension!(HighlightTodo);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_whole_words_only() {
        let t: Vec<char> = "-- TODO x\nTODOS _TODO TODO: a한TODO".chars().collect();
        assert_eq!(find_word(&t, 0, "TODO"), vec![(3, 7), (22, 26)]);
        assert_eq!(find_word(&t, 100, "TODO")[0], (103, 107));
        assert!(find_word(&t, 0, "").is_empty());
        let s: Vec<char> = "XXX".chars().collect();
        assert_eq!(find_word(&s, 0, "XXX"), vec![(0, 3)]);
    }

    #[test]
    fn meta_declares_decorate() {
        let m = HighlightTodo::meta();
        assert!(m.capabilities.iter().any(|c| c == "editor.decorate"));
        assert!(m.capabilities.iter().any(|c| c == "editor.read"));
        assert!(!m.capabilities.iter().any(|c| c == "editor.write"));
        assert_eq!(
            m.events,
            vec!["edit".to_string(), "doc".to_string(), "view".to_string()]
        );
    }
}
