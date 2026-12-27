//! App — 기동 명령(`NSQL_STARTUP_CMD` · 자체 시험·자동 점검 경로 · docs/61 §4).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

mod conn;
mod focus;
mod grid;
mod toolbar;

/// 기동 명령 줄을 명령들로 가른다: 쉼표로 가르되 `\\,` = 글자 쉼표(T-524 ⑤ · 쉼표가 든 값 = 두 컬럼 인덱스
/// `tbledit.set:0:2=a\\, b`를 헤드리스 시나리오로 넣을 수 있게) · 그 밖의 역슬래시는 그대로(Windows 경로). 앞뒤 공백을 벗기고 빈 것은 버린다. 순수.
pub(crate) fn split_cmds(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' if it.peek() == Some(&',') => {
                it.next();
                cur.push(',');
            }
            ',' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

impl App {
    /// 자체 캡처용 기동 명령 하나 — `open:<경로>` = 파일을 탭으로 · 나머지 = 명령 id.
    pub(crate) fn startup_cmd(&mut self, id: &str) {
        // 기동 명령이 만든 합성 입력은 OS 큐를 지나지 않았다 — 사건 시각 보정(탐색기 더블클릭 · T-517)을 끈다.
        crate::explorer::SYNTH_INPUT.store(true, std::sync::atomic::Ordering::Relaxed);
        self.startup_cmd_inner(id);
        crate::explorer::SYNTH_INPUT.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    fn startup_cmd_inner(&mut self, id: &str) {
        // ★ AI 탭(docs/110 · 11-11): `ai.open` · `ai.panel` · `ai.send:<글>` · `ai.approve:<yes|no>` · `ai.dump:<파일>`.
        if self.ai_startup_cmd(id) {
            return;
        }
        // ★ 테이블 구조 편집기(119 · 11-27): `tbledit.open:<스키마.테이블>` · `tbledit.set:…` · `tbledit.dump:<파일>` …(app/tbledit.rs).
        if self.tbledit_cmd(id) {
            return;
        }
        // T-583: 갈래 구간을 원래 순서대로 — 구간이 받았으면(true) 끝 · 아니면 다음 구간 · 끝까지 없으면 아래 `open:` · `menu_action`.
        if self.sc_prefs(id) {
            return;
        }
        if self.sc_ui_1(id) {
            return;
        }
        if self.sc_grid_1(id) {
            return;
        }
        if self.sc_grid_2(id) {
            return;
        }
        if self.sc_grid_3(id) {
            return;
        }
        if self.sc_editor(id) {
            return;
        }
        if self.sc_toolbar(id) {
            return;
        }
        if self.sc_order(id) {
            return;
        }
        if self.sc_bm(id) {
            return;
        }
        if self.sc_findobj_1(id) {
            return;
        }
        if self.sc_findobj_2(id) {
            return;
        }
        if self.sc_ui_2(id) {
            return;
        }
        if self.sc_net(id) {
            return;
        }
        if self.sc_focus(id) {
            return;
        }
        if self.sc_explorer(id) {
            return;
        }
        if self.sc_conn_1(id) {
            return;
        }
        if self.sc_conn_2(id) {
            return;
        }
        match id.strip_prefix("open:") {
            Some(path) => self.open_file(Path::new(path)),
            None => self.menu_action(id),
        }
    }
}

#[cfg(test)]
mod split_tests {
    use super::split_cmds;

    #[test]
    fn commas_split_and_backslash_comma_is_literal() {
        assert_eq!(split_cmds("a, b ,,c"), ["a", "b", "c"]);
        assert_eq!(
            split_cmds(r"tbledit.set:0:2=id\, name,tbledit.dump:C:\tmp\d.txt"),
            ["tbledit.set:0:2=id, name", r"tbledit.dump:C:\tmp\d.txt"]
        );
        assert!(split_cmds(" , ").is_empty());
    }
}
