//! App — 기동 명령 구간(T-583 · 12-27): `startup_cmd_inner`의 갈래를 **원래 순서 그대로** 연속 구간으로 옮긴 것(순수 이동 ·
//!   `return;` → `return true;` · 끝 = `false` = 다음 구간으로). 구간 순서 = `mod.rs`의 호출 순서 · 갈래를 구간 사이로 옮기지 않는다
//!   (조건이 접두보다 좁아 뒤 갈래 · `menu_action`으로 흘러가는 자리가 있다).

use crate::*;

impl App {
    /// T-583 구간 `sc_conn_1`(원래 2006~2143줄) — 명령 접두: search.replace_focus indent.menu tab.rename_to: tab.drag_demo tab.rename result.rename result.menu edit.prefs: conn.ime_hint: multi. tx. disc. close. rclose. file.open_many: conn.menu conn.quick: inputs.type: editor.regions: seq.open seq.open: seq.set: seq.commit
    pub(super) fn sc_conn_1(&mut self, id: &str) -> bool {
        if id == "search.replace_focus" {
            self.search.set_visible(true);
            self.search.focus_replace();
            self.redraw();
            return true;
        }
        if id == "indent.menu" {
            self.open_indent_menu();
            self.redraw();
            return true;
        }
        // 자체 시험용: 활성 탭 이름을 바로 바꾼다(`tab.rename_to:<이름>` — 팔레트 입력 없이 · 북마크 패널 문서 이름 추종 캡처 09-23).
        if let Some(name) = id.strip_prefix("tab.rename_to:") {
            let i = self.editors.active();
            self.editors.rename_tab(i, name);
            self.redraw();
            return true;
        }
        if id == "tab.drag_demo" {
            self.editors.capture_drag_demo();
            self.redraw();
            return true;
        }
        if id == "tab.rename" {
            self.tab_menu_request(editors::TabMenuReq::Rename(self.editors.active()));
            self.redraw();
            return true;
        }
        if id == "result.rename" {
            self.panel_action(ResultAction::Rename(self.panel.active));
            return true;
        }
        if id == "result.menu" {
            self.panel.open_menu_for_capture();
            self.redraw();
            return true;
        }
        if let Some(q) = id.strip_prefix("edit.prefs:") {
            self.prefs_query = Some(q.to_string());
            self.open_prefs = true;
            return true;
        }
        // 자체 캡처용: 로그인 목록의 우클릭 메뉴를 `row`번째 줄에서 연다(`conn.menu[:n]` · 창 밖으로 안 잘리는지 모서리 캡처 · 61 §2-2 ④).
        if let Some(xy) = id.strip_prefix("conn.ime_hint:") {
            let mut it = xy.split('/').map(|v| v.trim().parse::<i32>().unwrap_or(0));
            let at = (it.next().unwrap_or(0), it.next().unwrap_or(0));
            self.conn_win.capture_ime_hint(at);
            return true;
        }
        // (프로젝트 명령 `project.*`는 `menu_action` 앞머리에서 `project_cmd`로 — 메뉴바·팔레트와 같은 길.)
        // 자체 시험: 상태 팝업의 선택(`multi.open`/`multi.cancel` · `tx.*` · `disc.*` · `close.*`)은 팝업 픽 경로로(메뉴 동작이 아니다 ·
        //   09-22 기능 점검 S03 — `multi.open`이 `menu_action`으로 떨어져 아무 일도 안 했다).
        if ["multi.", "tx.", "disc.", "close.", "rclose."]
            .iter()
            .any(|p| id.starts_with(p))
        {
            self.indent_pick(id);
            self.redraw();
            return true;
        }
        // 자체 캡처: 파일 대화상자 없이 다중 열기 확인 팝업(`file.open_many:<a>;<b>;…` · 쉼표는 기동 명령 구분자라 `;`).
        if let Some(rest) = id.strip_prefix("file.open_many:") {
            let paths: Vec<PathBuf> = rest
                .split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect();
            self.multi_open_ask(paths, "auto".into());
            self.redraw();
            return true;
        }
        if let Some(rest) = id.strip_prefix("conn.menu") {
            let row = rest.trim_start_matches(':').parse().unwrap_or(0);
            let ok = self.conn_win.capture_menu(row);
            self.sess.status = format!("conn.menu row={row} opened={ok}");
            self.conn_win.redraw();
            return true;
        }
        // `conn.quick:<접속 문자열>` = 간략 접속 칸에 넣고 Enter와 같은 길(사용자 10-22 · 프로필 자동 저장 + 접속 · 자체 시험).
        if let Some(s) = id.strip_prefix("conn.quick:") {
            self.conn_win.panel.set_quick_text(s);
            if let Some(a) = self.conn_win.panel.quick_action() {
                self.handle_panel_action(a);
            }
            self.conn_win.redraw();
            return true;
        }
        // T-153 자체 시험: 입력 창 i행 타입 콤보 고르기(`inputs.type:<행>:<타입>`) → 덤프의 `type=`·`preview=`로 확인(키 주입 없이).
        if let Some(rest) = id.strip_prefix("inputs.type:") {
            if let Some((i, ty)) = rest.split_once(':') {
                if let Ok(i) = i.parse::<usize>() {
                    if self.input_win.pick_type_for_test(i, ty) {
                        self.input_win.redraw();
                    }
                }
            }
            return true;
        }
        // ★ Insert Sequence 자체 시험(docs/124 §3 ⑦ · 키 주입 0): `editor.regions:<a[-b];…>` = 다중 캐럿/구간 지정(구분 `;` · NSQL_STARTUP_CMD가 `,`로 쪼개므로 · ui.click:x/y 선례) · `seq.open` ·
        //   `seq.set:<식>`(입력란 글 = 식 · 미리보기 갱신) · `seq.commit` · `seq.cancel` · `seq.dump:<파일>`(질의 · 오류 · 값 · 본문).
        if let Some(spec) = id.strip_prefix("editor.regions:") {
            let regions: Vec<(usize, usize)> = spec
                .split(';')
                .filter_map(|r| {
                    let (a, b) = r.split_once('-').unwrap_or((r, r));
                    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
                })
                .collect();
            if !regions.is_empty() {
                self.ed_mut().set_regions_pub(&regions);
            }
            self.redraw();
            return true;
        }
        if id == "seq.open" {
            self.prompt_open(crate::extensions::insert_sequence::CMD);
            return true;
        }
        // `seq.open:<프롬프트 id>` = 확장(wasm)의 프롬프트(148차).
        if let Some(p) = id.strip_prefix("seq.open:") {
            self.prompt_open(p);
            return true;
        }
        if let Some(expr) = id.strip_prefix("seq.set:") {
            if self.insseq_active() {
                self.palette.set_query(expr);
                self.insseq_update(expr);
            }
            return true;
        }
        if id == "seq.commit" {
            let q = self.palette.query();
            let pick = self.palette.prompt_pick();
            self.palette.close();
            self.insseq_commit(&q, pick);
            return true;
        }
        false
    }

    /// T-583 구간 `sc_conn_2`(원래 2144~2266줄) — 명령 접두: seq.pick: seq.cancel seq.dump: conn.edit: conn.env_confirm conn.env_cancel conn.save_env: conn.env_dump: conn.env: conn.var: conn.vars: define. auto on off tx. manual os.open:
    pub(super) fn sc_conn_2(&mut self, id: &str) -> bool {
        // `seq.pick:<id>` = 라이브 프롬프트의 고를 수 있는 행을 id로 고른다(T-447 · 자체 시험).
        if let Some(p) = id.strip_prefix("seq.pick:") {
            if !self.palette.set_prompt_pick(p) {
                self.sess.status = format!("seq.pick: no such row {p}");
            }
            self.redraw();
            return true;
        }
        if id == "seq.cancel" {
            self.palette.close();
            self.insseq_cancel();
            return true;
        }
        if let Some(path) = id.strip_prefix("seq.dump:") {
            self.insseq_dump(path);
            return true;
        }
        if let Some(name) = id.strip_prefix("conn.edit:") {
            if let Ok(Some(spec)) = Vault::open_default().and_then(|v| v.get(name)) {
                self.conn_win.capture_open_detail(name);
                let vars = crate::connect::profile_vars(name);
                self.conn_win.panel.fill(name, &spec, vars);
                self.conn_win.panel.capture_touch();
                self.conn_win.redraw();
            }
            return true;
        }
        // ★ T-357 G8 자체 시험(12-04): `conn.env:<프로필>:<유형>` = 접속 창 목록 우클릭 메뉴의 유형 선택과 같은 길(운영을 내릴 때 2단) —
        //   결과는 프로필 파일의 `env=` 줄로 확인(V1 `conn-env-confirm`).
        // ★ T-570 자체 시험: 접속 창 확인 띠 — `conn.env_confirm` = [변경] · `conn.env_cancel` = [취소] · `conn.env_dump:<파일>` = 띠 상태 한 줄.
        if id == "conn.env_confirm" {
            let mut out = Vec::new();
            self.conn_win.env_arm_confirm(&mut out);
            for a in out {
                self.handle_conn_win_action(a);
            }
            return true;
        }
        if id == "conn.env_cancel" {
            self.conn_win.disarm_env();
            return true;
        }
        // `conn.save_env:<프로필>:<유형>` = 프로필을 폼에 불러와 유형 칸만 바꾸고 [저장]과 같은 길(운영을 내리면 확인 띠).
        if let Some(rest) = id.strip_prefix("conn.save_env:") {
            if let Some((name, env)) = rest.split_once(':') {
                if let Ok(Some(spec)) = Vault::open_default().and_then(|v| v.get(name)) {
                    let vars = crate::connect::profile_vars(name);
                    self.conn_win.capture_open_detail(name);
                    self.conn_win.panel.fill(name, &spec, vars);
                    self.conn_win
                        .panel
                        .set_env_if_loaded(name, nsql_script::ConnEnv::from_name(env));
                    if let Some(a) = self.conn_win.panel.save_action() {
                        self.handle_panel_action(a);
                    }
                    self.conn_win.redraw();
                }
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("conn.env_dump:") {
            let _ = std::fs::write(path, self.conn_win.env_arm_dump());
            return true;
        }
        if let Some(rest) = id.strip_prefix("conn.env:") {
            if let Some((name, env)) = rest.split_once(':') {
                self.set_profile_env_step(name, nsql_script::ConnEnv::from_name(env), false);
            }
            return true;
        }
        // ★ T-153 후속 자체 시험(10-27): `conn.var:<프로필>:<이름>=<값>` = 프로필을 폼에 불러와 변수를 넣고(빈 값 = 삭제) [저장]과 같은 길 —
        //   결과는 CLI `nsql conn var <프로필>` 또는 프로필 파일의 `var.` 줄로 확인. `conn.vars:<프로필>` = 불러오기 + 프로필 변수 창 열기(캡처).
        if let Some(rest) = id.strip_prefix("conn.var:") {
            if let Some((name, kv)) = rest.split_once(':') {
                if let Ok(Some(spec)) = Vault::open_default().and_then(|v| v.get(name)) {
                    self.conn_win.capture_open_detail(name);
                    let vars = crate::connect::profile_vars(name);
                    self.conn_win.panel.fill(name, &spec, vars);
                    let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                    if !self.conn_win.panel.set_var(k, v) {
                        self.sess.status = crate::profvars_win::bad_name_note(k);
                    } else if let Some(a) = self.conn_win.panel.save_action() {
                        self.handle_panel_action(a);
                    }
                    self.conn_win.redraw();
                }
            }
            return true;
        }
        if let Some(name) = id.strip_prefix("conn.vars:") {
            if let Ok(Some(spec)) = Vault::open_default().and_then(|v| v.get(name)) {
                self.conn_win.capture_open_detail(name);
                let vars = crate::connect::profile_vars(name);
                self.conn_win.panel.fill(name, &spec, vars);
                self.open_profvars = true;
                self.conn_win.redraw();
            }
            return true;
        }
        // `define.auto|on|off` = 상태줄 `&` 치환 팝업의 선택과 같은 길(D-141 · 10-30 · 입력 주입 없이).
        if let Some(rest) = id
            .strip_prefix("define.")
            .filter(|r| matches!(*r, "auto" | "on" | "off"))
        {
            self.define_pick(rest);
            self.redraw();
            return true;
        }
        // `tx.manual`/`tx.auto` = 상태줄 Auto-commit 팝업의 선택과 같은 길(수동 커밋 실기를 입력 주입 없이 · `tx.log`는 창이라 아래로).
        // T-583: 앞 갈래(`sc_conn_1`의 `multi.`·`tx.`·`disc.`·`close.`·`rclose.` 묶음)가 먼저 받아 닿지 않음 — 행동 보존으로 남김.
        if let Some(rest) = id
            .strip_prefix("tx.")
            .filter(|r| matches!(*r, "manual" | "auto"))
        {
            self.tx_pick(rest);
            self.redraw();
            return true;
        }
        // ★ T-352 자체 시험 훅: OS 파일 열기 사건 흉내(모든 OS · `about_to_wait`에서 `pump_os_open_files`가 연다 = 실제 경로와 같은 길).
        if let Some(path) = id.strip_prefix("os.open:") {
            nexa_sys::open_files::simulate([std::path::PathBuf::from(path)]);
            self.redraw();
            return true;
        }
        false
    }
}
