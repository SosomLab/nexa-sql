//! App — 기동 명령 구간(T-583 · 12-27): `startup_cmd_inner`의 갈래를 **원래 순서 그대로** 연속 구간으로 옮긴 것(순수 이동 ·
//!   `return;` → `return true;` · 끝 = `false` = 다음 구간으로). 구간 순서 = `mod.rs`의 호출 순서 · 갈래를 구간 사이로 옮기지 않는다
//!   (조건이 접두보다 좁아 뒤 갈래 · `menu_action`으로 흘러가는 자리가 있다).

use crate::*;

impl App {
    /// T-583 구간 `sc_editor`(원래 677~807줄) — 명령 접두: result.dump: drop.confirm drop.confirm_nobackup drop.dump: output.dump: output.goto_error: editor.caret: editor.caret_x: intel.probe intel.pick: intel.dump: editor.dump: txlog.dump:
    pub(super) fn sc_editor(&mut self, id: &str) -> bool {
        if let Some(path) = id.strip_prefix("result.dump:") {
            let mut out = format!(
                "active={}|output={}|rows={}\n",
                self.panel
                    .tabs
                    .get(self.panel.active)
                    .map(|t| t.title.as_str())
                    .unwrap_or(""),
                self.panel.output_active(),
                self.grid.row_count()
            );
            for t in &self.panel.tabs {
                out.push_str(&format!("{}|{}\n", t.title, t.is_output));
            }
            let _ = std::fs::write(path, out);
            return true;
        }
        // 자체 시험(10-01): 삭제 창 덤프(`drop.dump:<파일>` · 단계·무장·정보 줄·DROP 문·백업 경로).
        // 자체 시험(10-01): 삭제 창의 2단 확인을 거친 것과 같은 길(키·마우스 주입 없이 흐름 검증) — `drop.confirm` · `drop.confirm_nobackup`.
        if id == "drop.confirm" {
            self.drop_action(crate::drop_win::DropAction::Proceed);
            return true;
        }
        if id == "drop.confirm_nobackup" {
            self.drop_action(crate::drop_win::DropAction::ProceedNoBackup);
            return true;
        }
        if let Some(path) = id.strip_prefix("drop.dump:") {
            let _ = std::fs::write(path, self.drop_dump());
            return true;
        }
        // 자체 시험(09-30): 활성 편집기 탭의 Output 본문 덤프(`output.dump:<파일>` · 첫 줄 `보임|줄수`).
        if let Some(path) = id.strip_prefix("output.dump:") {
            let _ = std::fs::write(path, self.output_dump());
            return true;
        }
        // 자체 시험(11-19 · 키·마우스 주입 0): Output의 뒤에서 n번째 오류 줄을 두 번 클릭한 것과 같은 이동 → `editor.dump`의 `caret=줄:열`로 판정.
        if let Some(n) = id.strip_prefix("output.goto_error:") {
            self.output_goto_error(n.parse().unwrap_or(1));
            self.redraw();
            return true;
        }
        // 자체 시험(09-30): 활성 편집 탭 덤프 — 첫 줄 `제목|탭 종류|읽기 전용` · 둘째 줄부터 본문(소스 열기·DDL 열기 결과를 파일로 대조).
        // 자체 시험(10-01 ⑭ · 키 주입 0): 캐럿 이동(`editor.caret:<글자 인덱스|end>`) · 완성 호출(`intel.probe`) · 후보 덤프(`intel.dump:<파일>`).
        if let Some(n) = id.strip_prefix("editor.caret:") {
            let mut inv = Invalidations::default();
            let ed = self.editors.cur_mut();
            let idx = if n == "end" {
                ed.text().chars().count()
            } else {
                n.parse().unwrap_or(0)
            };
            ed.select_range(idx, idx, &mut inv);
            self.redraw();
            return true;
        }
        // ★ 자체 시험(보이지 않는 글자의 코드 표시 판정 · 12-02): `editor.caret_x:<파일>` = 마지막 페인트의 캐럿 x(화소)를 파일에.
        if let Some(path) = id.strip_prefix("editor.caret_x:") {
            let x = self.editors.cur().caret_point().map_or(-1, |p| p.x);
            let _ = std::fs::write(path, format!("x={x}\n"));
            return true;
        }
        if id == "intel.probe" {
            self.focus = Focus::Editor;
            self.intel_request(true);
            return true;
        }
        // 자체 시험(12-01 · 다중 캐럿 완성): `intel.pick:<n>` = 후보 n번(0부터)을 확정한다(팝업 클릭·Enter와 같은 길).
        if let Some(n) = id.strip_prefix("intel.pick:") {
            self.intel.pick_with(&format!("intel:{n}"), false);
            self.intel_apply();
            return true;
        }
        if let Some(path) = id.strip_prefix("intel.dump:") {
            let _ = std::fs::write(path, self.intel.dump_cands());
            return true;
        }
        if let Some(path) = id.strip_prefix("editor.dump:") {
            let i = self.editors.active();
            // 머리 = 제목|종류|읽기전용|구문|caret=줄:열(1부터 · 10-16 미리보기 줄 이동 판정 · 열 = 131차 T-371 오류 위치 판정 ·
            //   종전 `caret=N` 접두 매치와 호환)(10-07 · 모르는 확장자 = Plain Text 판정용).
            let (caret_line, caret_col, sel) = {
                let tb = self.editors.cur();
                let c = tb.caret();
                let l = tb.buf().line_of(c);
                // 선택 = `sel=시작-끝`(글자 인덱스 · 없으면 `-`) — 찾기 이동 뒤 일치가 선택돼 있는지 판정(131차 ⑪).
                let sel = tb
                    .selection()
                    .filter(|(a, b)| b > a)
                    .map_or("-".to_string(), |(a, b)| format!("{a}-{b}"));
                (l + 1, c - tb.buf().line_start(l) + 1, sel)
            };
            let head = format!(
                "{}|{:?}|{}|{}|caret={}:{}|sel={}
",
                self.editors.title_of(i),
                self.editors.tab_kind(i),
                self.editors.active_read_only(),
                self.editors.syntax_name(),
                caret_line,
                caret_col,
                sel
            );
            let _ = std::fs::write(path, head + &self.editors.cur().text());
            return true;
        }
        // 자체 시험(09-26): 트랜잭션 로그 덤프 — 전 세션 · 전 목적 · 닫힌 것 포함 · 한 줄 = `목적|본문|행|결과|tx` + 열린 트랜잭션 갱신 수.
        if let Some(path) = id.strip_prefix("txlog.dump:") {
            let f = nsql_run::txlog::TxFilter {
                all_purposes: true,
                previous: true,
                ..Default::default()
            };
            let mut out = String::new();
            for e in self.txlog.entries(&f) {
                out.push_str(&format!(
                    "{:?}|{}|{}|{:?}|{:?}\n",
                    e.purpose,
                    nsql_run::txlog::one_line(&e.text, 80),
                    e.rows.map_or("-".to_string(), |r| r.to_string()),
                    e.result,
                    self.txlog.outcome_of(e)
                ));
            }
            out.push_str(&format!(
                "open_updates={}\n",
                self.txlog.open_record().map_or(0, |r| r.updates)
            ));
            let _ = std::fs::write(path, out);
            return true;
        }
        false
    }

    /// T-583 구간 `sc_toolbar`(원래 808~946줄) — 명령 접두: pw.answer_from_profile: ime.fake: ime.dump: about.dump: license.dump: license.flash: license.install: toolbar.menu: statusbar.menu: toolbar.pick: toolbar.side: toolbar.dump: toolbar.menudump: pathvars.set: pathvars.dump:
    pub(super) fn sc_toolbar(&mut self, id: &str) -> bool {
        // 자체 시험(09-26 성능 전수): 메모리 계측 표본을 파일로 — 총량·anon·부품 원장(L1 Meta · L2 MetaCols · L3 MetaDetail …).
        // 자체 시험(T-34): 라이선스 창 상태 덤프 · 파일 설치(파일 창과 같은 길).
        // 자체 시험(09-27 · 세션 자격 금고 재현): 열려 있는 비밀번호 창에 **저장된 프로필의 비밀번호**로 답한다(키 주입 없이 프롬프트 경로를
        //   그대로 지난다 · 값은 로그에 남지 않는다). `pw.answer_from_profile:<프로필>` · 창이 없으면 아무것도 안 함.
        if let Some(name) = id.strip_prefix("pw.answer_from_profile:") {
            if self.input_win.is_password() {
                let pw = Vault::open_default()
                    .ok()
                    .and_then(|v| v.resolve(name).ok().flatten())
                    .and_then(|spec| spec.password);
                match pw {
                    Some(p) => {
                        self.password_reply(worker::PwReply::Value(nsql_core::Secret::new(p)))
                    }
                    None => {
                        self.sess.status = format!("pw.answer_from_profile: no password in {name}")
                    }
                }
            }
            return true;
        }
        // 자체 시험(09-27 · Linux IME 안내): `ime.fake:native|latin` = 감시가 준 것처럼 상태를 넣고 즉시 재판정 · `ime.dump:<파일>` = 안내 보임 여부.
        if let Some(mode) = id.strip_prefix("ime.fake:") {
            imestate::set_from_watch(mode == "native");
            self.input_win.ime_repoll();
            return true;
        }
        if let Some(path) = id.strip_prefix("ime.dump:") {
            self.input_win.ime_repoll();
            let _ = std::fs::write(
                path,
                format!(
                    "visible={} state={:?}\n",
                    self.input_win.ime_hint_visible(),
                    imestate::current(None)
                ),
            );
            return true;
        }
        if let Some(path) = id.strip_prefix("about.dump:") {
            let _ = std::fs::write(path, self.about_win.dump());
            return true;
        }
        if let Some(path) = id.strip_prefix("license.dump:") {
            let view = self.license_view();
            let mut out = format!("badge={} warn={}\n", view.state, view.warn);
            for (k, v) in &view.rows {
                out.push_str(&format!("{k}={v}\n"));
            }
            out.push_str(&self.license_win.dump());
            let _ = std::fs::write(path, out);
            return true;
        }
        // 자체 시험(T-578 C2): 라이선스 창 플래시만 띄운다 — 글 복사와 같은 표시이되 **클립보드는 건드리지 않는다**.
        if let Some(text) = id.strip_prefix("license.flash:") {
            let hold = self.settings.int("ui.flash_hold_ms").clamp(0, 30_000) as u64;
            let fade = self.settings.int("ui.flash_ms").clamp(200, 30_000) as u64;
            self.license_win
                .set_flash(text.to_string(), false, hold, fade);
            return true;
        }
        if let Some(path) = id.strip_prefix("license.install:") {
            self.license_install(Path::new(path));
            return true;
        }
        // 툴바 우클릭 메뉴(사용자 10-04 · 자체 시험): `toolbar.menu:<버튼 id>` = 그 버튼 가운데에서 메뉴 열기 ·
        //   `toolbar.menudump:<경로>` = 열린 메뉴의 항목 id(구분선 = 빈 줄).
        if let Some(item) = id.strip_prefix("toolbar.menu:") {
            if let Some(r) = self.tool_dock.item_rect(item) {
                self.open_toolbar_menu(r.x + r.w / 2, r.y + r.h / 2);
                self.redraw();
            }
            return true;
        }
        // 상태바 우클릭 메뉴(자체 시험): `statusbar.menu:<칸 id>` = 그 칸 가운데에서(없는 id = 띠 왼쪽 빈 자리) · 덤프는 `toolbar.menudump`.
        if let Some(seg) = id.strip_prefix("statusbar.menu:") {
            let b = self.status_bar_rect;
            let (x, y) = self
                .status_seg_rects
                .iter()
                .find(|(i, _)| *i == seg)
                .map_or((b.x + 4, b.y + b.h / 2), |(_, r)| {
                    (r.x + r.w / 2, r.y + r.h / 2)
                });
            self.open_statusbar_menu(x, y);
            self.redraw();
            return true;
        }
        // 열린 툴바/상태바 메뉴의 항목 확정(사용자 경로와 같은 함수 · 자체 시험) — `toolbar.pick:<항목 id>`.
        if let Some(item) = id.strip_prefix("toolbar.pick:") {
            self.status_menu.close();
            self.indent_pick(item);
            self.redraw();
            return true;
        }
        // ★ T-105 세로 도크(자체 시험): `toolbar.side:<그룹>=left|right|top` · `toolbar.dump:<경로>` = 그룹별 자리·사각형.
        if let Some(rest) = id.strip_prefix("toolbar.side:") {
            if let Some((gid, code)) = rest.split_once('=') {
                let side = match code.trim() {
                    "left" => Some(nexa_ctl::DockSide::Left),
                    "right" => Some(nexa_ctl::DockSide::Right),
                    _ => None,
                };
                self.dock_group_side(gid.trim(), side);
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("toolbar.dump:") {
            let _ = std::fs::write(path, self.toolbar_dump());
            return true;
        }
        if let Some(path) = id.strip_prefix("toolbar.menudump:") {
            let _ = std::fs::write(path, self.status_menu.item_ids().join("\n") + "\n");
            return true;
        }
        // ★ 경로 변수 창(T-172 ① · 자체 시험): `pathvars.set:이름=폴더` = 줄을 고르고 [값 넣기]와 같은 길 · `pathvars.dump:<파일>` ·
        //   `pathvars.close`(여는 것은 명령 `project.path_vars` 또는 프로젝트를 열 때 저절로).
        if let Some(rest) = id.strip_prefix("pathvars.set:") {
            if let Some((name, dir)) = rest.split_once('=') {
                self.pathvars_win.select_name(name.trim(), Some(dir.trim()));
                self.pathvars_set(name.trim(), dir.trim());
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("pathvars.dump:") {
            // 줄은 그릴 때 받으므로(헤드리스는 그리지 않을 수 있다) 덤프 직전에 지금 줄을 붙여 낸다.
            let lines: String = self
                .pathvar_lines()
                .iter()
                .map(|r| {
                    format!(
                        "row {}|{}|{}|ok={}|def={}\n",
                        r.name, r.folder, r.status, r.ok, r.shared
                    )
                })
                .collect();
            let _ = std::fs::write(path, format!("{}{lines}", self.pathvars_win.dump_text()));
            return true;
        }
        false
    }

    /// T-583 구간 `sc_order`(원래 947~1083줄) — 명령 접두: pathvars.define: pathvars.remove: pathvars.close order.open: order.cmd: order.dump: fs.write: fs.delete: perf.counts: mem.trim find.cancel find.close editor.tokens: tabs.dump:
    pub(super) fn sc_order(&mut self, id: &str) -> bool {
        // `pathvars.define:이름=글` = [프로젝트 파일에 넣기] · `pathvars.remove:이름` = [정의 지우기](T-172 ②).
        if let Some(rest) = id.strip_prefix("pathvars.define:") {
            if let Some((name, text)) = rest.split_once('=') {
                self.pathvars_set_shared(name.trim(), text.trim());
            }
            return true;
        }
        if let Some(name) = id.strip_prefix("pathvars.remove:") {
            self.pathvars_remove(name.trim());
            return true;
        }
        if id == "pathvars.close" {
            self.pathvars_win.close();
            return true;
        }
        // 순서/표시 편집 창(사용자 10-04 · 자체 시험): 열기 · 선택 · 이동 · 표시 전환 · 기본값 · 덤프.
        if let Some(key) = id.strip_prefix("order.open:") {
            self.open_order_editor(key);
            return true;
        }
        if let Some(arg) = id.strip_prefix("order.cmd:") {
            let a = if let Some(n) = arg.strip_prefix("select=") {
                self.order_win.select(n.parse().unwrap_or(0));
                crate::order_win::OrderWinAction::None
            } else if let Some(name) = arg.strip_prefix("add=") {
                // 자유 항목 모드(제외 폴더): 이름 추가 · `del` = 선택 행 삭제.
                self.order_win.add_item(name)
            } else {
                match arg {
                    "del" => self.order_win.remove_sel(),
                    "up" => self.order_win.move_sel(false),
                    "down" => self.order_win.move_sel(true),
                    "toggle" => {
                        let i = self.order_win.selected();
                        self.order_win.toggle(i)
                    }
                    "reset" => self.order_win.reset_all(),
                    _ => crate::order_win::OrderWinAction::None,
                }
            };
            if let crate::order_win::OrderWinAction::Changed { key, value } = a {
                self.order_changed(key, &value);
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("order.dump:") {
            // `setting` 줄 = 지금 편집 중인 키의 값(툴바는 가상 키라 지금 상태에서 만든다).
            let cur = match self.order_win.key() {
                Some(k) if k == crate::app::toolbar::TOOLBAR_ORDER_KEY => {
                    self.toolbar_order_value()
                }
                Some(k) => self.settings.get(k).unwrap_or("").to_string(),
                None => String::new(),
            };
            let out = format!("{}setting {cur}\n", self.order_win.dump());
            let _ = std::fs::write(path, out);
            return true;
        }
        // ★ 자체 시험 훅(10-07 · 전체 시험 시나리오 S80~): 외부 변경·삭제 흉내 · 힙 정리 · 탭 상태 덤프 · 확장 뷰 탭 · 외부 변경 띠 버튼.
        if let Some(rest) = id.strip_prefix("fs.write:") {
            // `fs.write:<경로>|<글>` — `\n`은 줄 바꿈(기동 명령은 한 줄).
            if let Some((path, text)) = rest.split_once('|') {
                let _ = std::fs::write(path, text.replace("\\n", "\n"));
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("fs.delete:") {
            let _ = std::fs::remove_file(path);
            return true;
        }
        // 자체 시험(T-578 C4 · C5): 주 창 그리기 · 깨움 누적 횟수 — 구간 전후 두 번 찍어 차를 본다.
        if let Some(path) = id.strip_prefix("perf.counts:") {
            let out = format!("paints={} wakes={}\n", self.paint_count, self.wake_count);
            let _ = std::fs::write(path, out);
            return true;
        }
        if id == "mem.trim" {
            self.mem_trim_now();
            return true;
        }
        // 찾기 틀 Esc(취소 = 열 때 자리 복귀)·×(닫기) 길(131차 · E2E `win-find-origin-e2e.sh` · 키 주입 없이).
        if id == "find.cancel" {
            self.find_action(crate::findbar::FindAction::Cancel);
            return true;
        }
        if id == "find.close" {
            self.find_action(crate::findbar::FindAction::Close);
            return true;
        }
        // 자체 시험(11-22 · T-78 ⓐ 판정): `editor.tokens:<파일>` = 활성 편집기 본문의 구문 토큰을 `글<탭>종류` 한 줄씩(Plain·공백뿐인
        //   스팬 제외 · 종류 = nexa-ctl `TokenKind` 이름) — 그 탭의 강조 스펙(접속 방언이 있으면 방언 스펙)이 낸 그대로.
        if let Some(path) = id.strip_prefix("editor.tokens:") {
            let tb = self.editors.cur();
            let mut out = String::new();
            if let Some(h) = tb.highlighter() {
                let (mut state, mut spans) = (0u32, Vec::new());
                for line in tb.text().lines() {
                    spans.clear();
                    h.line_spans(line, &mut state, &mut spans);
                    let cs: Vec<char> = line.chars().collect();
                    let mut i = 0usize;
                    for (n, kind) in &spans {
                        let end = (i + n).min(cs.len());
                        let word: String = cs[i.min(end)..end].iter().collect();
                        i = end;
                        if *kind != nexa_ctl::highlight::TokenKind::Plain && !word.trim().is_empty()
                        {
                            out.push_str(&format!(
                                "{}	{kind:?}
",
                                word.trim()
                            ));
                        }
                    }
                }
            }
            let _ = std::fs::write(path, out);
            return true;
        }
        if let Some(path) = id.strip_prefix("tabs.dump:") {
            // 한 줄 = 제목|종류|미저장|삭제됨|뷰 탭|읽기 전용 · 활성 탭은 머리에 `*`.
            let mut out = String::new();
            let active = self.editors.active();
            for i in 0..self.editors.tab_count() {
                let (unsaved, deleted, view, ro) = self.editors.tab_flags(i);
                out.push_str(&format!(
                    "{}{}|{:?}|unsaved={unsaved}|deleted={deleted}|view={view}|ro={ro}\n",
                    if i == active { "*" } else { "" },
                    self.editors.title_of(i),
                    self.editors.tab_kind(i)
                ));
            }
            // 포인터가 탭 위에 머물 때만 한 줄 더(없으면 줄 자체가 없다 — 기존 시나리오의 줄 수 판정을 건드리지 않는다 · T-578).
            if let Some((i, shown)) = self.editors.tooltip_state() {
                out.push_str(&format!("tab.tooltip={} idx={i}\n", u8::from(shown)));
            }
            // T-96: 한 줄 탭 바가 넘쳐 ▾ 가 있을 때만 그 자리 한 줄 · 탭 목록 메뉴가 열려 있을 때만 항목 한 줄(줄 수 판정 불변).
            let (list_btn, list_open) = self.editors.tab_list_state();
            if let Some(r) = list_btn {
                out.push_str(&format!("tab.list.btn={},{},{},{}\n", r.x, r.y, r.w, r.h));
            }
            if let Some(ids) = list_open {
                out.push_str(&format!("tab.list.menu={}\n", ids.join(",")));
            }
            // T-135: 동시 편집 중일 때만 한 줄 — 배치와 칸마다 `탭 인덱스:x,y,w,h`(줄 수 판정 불변).
            if let Some((layout, panes)) = self.editors.split_state() {
                let cells: Vec<String> = panes
                    .iter()
                    .map(|(i, r)| format!("{i}:{},{},{},{}", r.x, r.y, r.w, r.h))
                    .collect();
                out.push_str(&format!("split={layout} {}\n", cells.join(" ")));
            }
            // T-160: 탭 제자리 이름 편집 중일 때만 한 줄 — `rename=<탭 인덱스> <상자의 글>`.
            if let Some((i, text)) = self.editors.rename_state() {
                out.push_str(&format!("rename={i} {text}\n"));
            }
            let _ = std::fs::write(path, out);
            return true;
        }
        false
    }

    /// T-583 구간 `sc_bm`(원래 1084~1221줄) — 명령 접두: ext.view: ext.banner: flash.dump: mem.dump: connect: bm.rows: bm.open: bm.stat:
    pub(super) fn sc_bm(&mut self, id: &str) -> bool {
        if let Some(ext_id) = id.strip_prefix("ext.view:") {
            if !self.ext_reopen_view(ext_id) {
                self.sess.status = format!("ext.view: {ext_id} not installed");
            }
            self.redraw();
            return true;
        }
        if let Some(which) = id.strip_prefix("ext.banner:") {
            let hit = match which.trim() {
                "diff" => extfile::BannerHit::Diff,
                "reload" => extfile::BannerHit::Reload,
                "keep" => extfile::BannerHit::Keep,
                "follow" => extfile::BannerHit::Follow,
                "dismiss" => extfile::BannerHit::Dismiss,
                "overwrite" => extfile::BannerHit::Overwrite,
                "bm_attach" => extfile::BannerHit::BmAttach,
                "bm_dismiss" => extfile::BannerHit::BmDismiss,
                "save" => extfile::BannerHit::SaveNow,
                "backup_dismiss" => extfile::BannerHit::BackupDismiss,
                _ => extfile::BannerHit::None,
            };
            self.ext_banner_pick(hit);
            self.redraw();
            return true;
        }
        // 자체 시험(10-07): 프로젝트 탐색기 플래시 상태 + 향상 모드 판정(`perf.boost` 원값) — 협업 bin64 ⓒ 진단.
        if let Some(path) = id.strip_prefix("flash.dump:") {
            let out = format!(
                "{} boost_on={} perf.boost={:?}\n",
                self.project_panel.flash_dump(),
                self.settings.boost_on(),
                self.settings.get("perf.boost")
            );
            let _ = std::fs::write(path, out);
            return true;
        }
        if let Some(path) = id.strip_prefix("mem.dump:") {
            let smp = self.mem_sample();
            let mut out = format!(
                "footprint={} resident={} anon={} private_ws={} sum={} other={}\n",
                smp.sys.footprint,
                smp.sys.resident,
                smp.sys.anon,
                smp.sys.private_ws,
                smp.data.sum(),
                smp.other()
            );
            for g in memstat::Group::ALL {
                // 런타임 묶음 = 기타(총량 − 집계 합) — 화면 소계와 같은 값(협업 bin63 관찰).
                let sum = if g == memstat::Group::Runtime {
                    smp.other()
                } else {
                    smp.data.group_sum(g)
                };
                out.push_str(&format!("group {g:?}={sum}\n"));
            }
            for c in memstat::Cat::ALL {
                out.push_str(&format!("{c:?}={}\n", smp.data.get(c)));
            }
            // 글꼴 캐시 진단(T-578 B7 · 위 분류에는 "기타"로 섞여 있다 — 따로 본다).
            let (glyph_bytes, adv_len) = self.font_cache_stat();
            out.push_str(&format!(
                "font.glyph_bytes={glyph_bytes}\nfont.adv_len={adv_len}\n"
            ));
            // 탐색기 트리 진단(T-184 S0 · 위 분류에는 없다 = "기타"에 섞여 있다).
            out.push_str(&self.explorer.tree_stat().dump());
            let _ = std::fs::write(path, out);
            return true;
        }
        // 자체 시험(09-25): 서버 하나 더 접속(접속 창 Connect와 같은 길 = 공유 연결 추가) — `connect:<프로필|접속 문자열>`.
        if let Some(target) = id.strip_prefix("connect:") {
            let spec = if nsql_vault::is_profile_name(target) {
                Vault::open_default()
                    .ok()
                    .and_then(|v| v.get(target).ok().flatten())
            } else {
                nsql_drivers::parse_target(target, DEFAULT_DIALECT).ok()
            };
            if let Some(spec) = spec {
                self.attempt_queue.push_back(Attempt::Connect {
                    name: target.to_string(),
                    spec,
                    reconnect_same: false,
                });
                self.dispatch_attempts();
            }
            return true;
        }
        // 자체 시험 덤프(142차): `bm.rows:<파일>` = 북마크 패널의 보이는 행(번호 · 종류 · 라벨) — `bm.open` 인자를 정할 때·실패 원인을 볼 때.
        if let Some(path) = id.strip_prefix("bm.rows:") {
            let _ = std::fs::write(path, self.bm_panel.rows_debug());
            return true;
        }
        // 자체 시험(T-154 · 142차 · S54/S55): `bm.open:<행|라벨>[:perm]` = 북마크 패널 행 활성화 — 클릭 경로 그대로(`activate` → `Goto` →
        //   `bm_goto`) · `perm` = 더블클릭(정식 탭) · 없으면 한 번 클릭(미리보기) · 좌표·배율 무관(종전 `ui.(d)click:<물리 좌표>` + 배율 탐침 대체).
        if let Some(rest) = id.strip_prefix("bm.open:") {
            let (arg, perm) = match rest.rsplit_once(':') {
                Some((a, "perm")) => (a, true),
                _ => (rest, false),
            };
            self.sess.status = match self.bm_panel.activate_by(arg, perm) {
                Some(r) => {
                    self.bm_pump();
                    format!(
                        "bm.open {arg}: row {r}{}",
                        if perm { " (perm)" } else { "" }
                    )
                }
                None => format!("bm.open {arg}: no such row"),
            };
            self.redraw();
            return true;
        }
        // 진단(09-25 "북마크 니모닉 표시가 안 된다"): 탭마다 문서 열쇠 · 저장소 표식/라벨 수 · 텍스트박스에 걸린 수 · 설정.
        if let Some(path) = id.strip_prefix("bm.stat:") {
            let mut out = format!(
                "enabled={} gutter={} tabs={} store_docs={}\n",
                self.bookmarks.enabled,
                self.settings.flag("bookmark.gutter"),
                self.editors.len(),
                self.bookmarks.store.doc_keys_debug()
            );
            let (c, d) = (self.theme.accent, self.theme.text_dim);
            for i in 0..self.editors.len() {
                let key = bookmarks::Bookmarks::doc_key(&self.editors, i);
                let marks = self.bookmarks.marks_for(&self.editors, i, c, d).len();
                let labels = self.bookmarks.labels_for(&self.editors, i).len();
                let tb = self
                    .editors
                    .tab_box(i)
                    .map(|t| t.gutter_stat())
                    .unwrap_or((0, 0, false));
                out.push_str(&format!(
                    "{i}: title={:?} key={key:?} marks={marks} labels={labels} tb={tb:?}\n",
                    self.editors.tab_titles().get(i)
                ));
            }
            let _ = std::fs::write(path, out);
            return true;
        }
        false
    }

    /// T-583 구간 `sc_findobj_1`(원래 1222~1350줄) — 명령 접두: import.open: import.pick: import.set: import.start import.cancel import.dump: findobj.open findobj.close findobj.closereq findobj.query: findobj.dump: findobj.sel: findobj.selkind: findobj.clickpre:
    pub(super) fn sc_findobj_1(&mut self, id: &str) -> bool {
        // 자체 시험(89 §3-3): Import 창 `import.open:<표>;<파일>` · `import.start` · `import.cancel` · `import.dump:<파일>`.
        //   ★ 2차(127): `import.open:<표>;<파일>`(기존 표) · `import.open:new;<파일>`(새 표) · `import.set:<키>=<값>`(header·delim·encoding·sheet·
        //   format·trim·null_text·target·table·on_error·batch·commit·empty_null·skip·include·type:<열>=<형>·map:<열>=<대상>).
        if let Some(rest) = id.strip_prefix("import.open:") {
            if let Some((table, file)) = rest.split_once(';') {
                let existing = (!table.is_empty() && table != "new").then(|| table.to_string());
                let name = existing.as_ref().map(|t| {
                    t.rsplit('.')
                        .next()
                        .unwrap_or(t)
                        .trim_matches(|c| matches!(c, '"' | '`' | '[' | ']'))
                        .to_string()
                });
                self.import_ctx = Some(app::import::ImportCtx {
                    db: String::new(),
                    existing,
                    schema: None,
                    name,
                    path: PathBuf::from(file),
                    server: None,
                    dialect: self.sess.dialect,
                    cols_wait: false,
                    created: false,
                });
                self.import_pending = true;
            }
            return true;
        }
        // 자체 시험(T-275 · 12-31): `import.pick:<파일>` = 탐색기 ▸ Import 가 띄운 파일 창에서 그 파일을 고른 것과 같은 길
        //   (문맥 = 탐색기가 만든 것 그대로 · 서버 · DB 포함 → 가져오기 창). 문맥이 없거나 파일 창이 Import 용이 아니면 아무 일도 없다.
        if let Some(file) = id.strip_prefix("import.pick:") {
            if matches!(self.file_purpose, FilePurpose::Import) {
                if let Some(c) = self.import_ctx.as_mut() {
                    c.path = PathBuf::from(file);
                    self.file_purpose = FilePurpose::Editor;
                    self.open_file_dlg = None;
                    self.file_win.close();
                    self.import_pending = true;
                }
            }
            return true;
        }
        if let Some(rest) = id.strip_prefix("import.set:") {
            if let Some((k, v)) = rest.split_once('=') {
                if self.import_win.set_option(k, v) {
                    self.import_reinspect();
                }
                if let Some(name) = self.import_win.take_table_request() {
                    self.import_table_changed(name);
                }
            }
            return true;
        }
        if id == "import.start" {
            let spec = self.import_win.start_spec();
            self.import_start(spec);
            return true;
        }
        if id == "import.cancel" {
            self.import_cancel();
            return true;
        }
        if let Some(path) = id.strip_prefix("import.dump:") {
            let text = if self.import_win.is_open() {
                self.import_win.dump()
            } else {
                "closed\n".to_string()
            };
            let _ = std::fs::write(path, text);
            return true;
        }
        // ★ 객체 찾기 창 자체 시험(113 §7): `findobj.open` · `findobj.query:[cwr:]<글>` · `findobj.dump:<파일>` · `findobj.pick:<n>` · `findobj.close`.
        if id == "findobj.open" {
            self.request_findobj(None);
            return true;
        }
        if id == "findobj.close" {
            self.findobj_action(crate::findobj_win::FoAction::Close);
            return true;
        }
        // 닫기 **요청**(X·[닫기]와 같은 길 · 검색 중 = 확인 메뉴 · 10-16) · 상태줄 `confirm=<열림>`.
        if id == "findobj.closereq" {
            let a = self.findobj_win.close_requested();
            self.findobj_action(a);
            let open = self.findobj_win.close_confirm_open();
            self.sess.status = format!(
                "findobj.closereq confirm={open} open={}",
                self.findobj_win.is_open()
            );
            return true;
        }
        if let Some(q) = id.strip_prefix("findobj.query:") {
            if !self.findobj_win.is_open() {
                self.sess.status = "findobj.query: window not open".into();
                return true;
            }
            let act = self.findobj_win.test_query(q);
            self.findobj_action(act);
            return true;
        }
        if let Some(path) = id.strip_prefix("findobj.dump:") {
            // 끝 줄 = 메모리·스레드(10-16): `mem=<바이트>|threads=<엔진 스레드 수>|open=<창>`.
            let text = format!(
                "{}mem={}|threads={}|open={}\n",
                self.findobj_win.dump(),
                self.findobj_win.approx_bytes(),
                self.findobj_engine.threads_alive(),
                self.findobj_win.is_open()
            );
            let _ = std::fs::write(path, text);
            return true;
        }
        // ★ 미리보기 반응 계측(10-16 사용자 "컨트롤이 받는 사건만 재면 맹점"): 클릭은 **OS 사건과 같은 길**(`findobj_window_event` =
        //   CursorMoved + Pressed + Released)로 합성해 창 안 모든 분기(스위치·팝업·서버 목록·스플리터·머리·목록)를 지나고(`consumed=`로 누가
        //   먹었는지 판정) · 키는 ↑/↓ 분기 함수(KeyEvent는 밖에서 못 만든다) · 선택만 `findobj.sel:<n>` · 소스 있는 첫 행 `findobj.selkind:<종류>`.
        //   좌표 구분자는 `/`(쉼표 = 명령 구분자). 계측 로그 = `[preview] …`(`log.dump`).
        if let Some(n) = id
            .strip_prefix("findobj.sel:")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            let ok = self.findobj_win.test_select(n);
            self.sess.status = format!("findobj.sel {n} ok={ok}");
            return true;
        }
        if let Some(k) = id.strip_prefix("findobj.selkind:") {
            // `종류[:최소 소스 줄 수]` — ↓ 연타 판정에는 일치 줄이 넉넉한 행이 필요(협업 16차: 일치 2줄 뷰 = 두 번째 ↓가 못 움직임).
            let (kind, min_src) = match k.split_once(':') {
                Some((a, n)) => (a.trim(), n.trim().parse::<usize>().unwrap_or(1)),
                None => (k.trim(), 1),
            };
            let r = self.findobj_win.test_select_kind(kind, min_src);
            self.sess.status = format!("findobj.selkind {k} row={r:?}");
            return true;
        }
        if let Some(k) = id.strip_prefix("findobj.clickpre:") {
            match self.findobj_win.test_pre_line_point(k) {
                Some((x, y, no)) => {
                    self.findobj_synth_click(x, y);
                    self.sess.status = format!("findobj.clickpre {k} at {x}/{y} line={no}");
                }
                None => self.sess.status = format!("findobj.clickpre {k} = no such line"),
            }
            return true;
        }
        false
    }
}
