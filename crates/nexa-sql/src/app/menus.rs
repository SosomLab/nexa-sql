//! App — 메뉴·팔레트·명령 분배(풀다운·우클릭·키 명령).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// 들여쓰기 팝업(Sublime 상태바 클릭과 같은 항목 · docs/31 §2 1차): 공백/탭 · 탭 폭 1~8 · 변환.
    /// ★ 고른 값은 **활성 탭에만** 적용한다(탭마다 다를 수 있다 · 설정은 새 탭의 기본값 · 사용자 09-15).
    pub(crate) fn open_indent_menu(&mut self) {
        use nexa_ctl::controls::ctxmenu::CtxItem;
        let (tsz, spaces) = self.editors.indent();
        let ts = i64::from(tsz);
        let mark = |on: bool, s: String| {
            if on {
                format!("✓ {s}")
            } else {
                format!("   {s}")
            }
        };
        let mut items = vec![
            CtxItem::item(
                "indent.spaces",
                mark(spaces, t(Msg::MnIndentSpaces).to_string()),
            ),
            CtxItem::item(
                "indent.tabs",
                mark(!spaces, t(Msg::MnIndentTabs).to_string()),
            ),
        ];
        for n in 1..=8 {
            items.push(CtxItem::item(
                format!("indent.size:{n}"),
                mark(n == ts, tf(Msg::MnTabWidth, &[&n.to_string()])),
            ));
        }
        items.push(CtxItem::item(
            "indent.to_spaces",
            format!("   {}", t(Msg::MnConvertToSpaces)),
        ));
        items.push(CtxItem::item(
            "indent.to_tabs",
            format!("   {}", t(Msg::MnConvertToTabs)),
        ));
        // ★ T-69 잔여(10-30 · docs/31 §50 ③): 버퍼에서 감지 → 현재 탭 계층에.
        items.push(CtxItem::Separator);
        items.push(CtxItem::item(
            "indent.guess",
            format!("   {}", t(Msg::MnIndentGuess)),
        ));
        // ★ T-39b/T-69(10-30 · 67 §8-4): 지금 탭의 들여쓰기를 어느 층에 저장할지 — 전역 · 이 문법(Packages/User/<문법>.nexa-settings) ·
        //   프로젝트(`[문법]` 묶음 · 프로젝트 모드일 때만).
        items.push(CtxItem::Separator);
        items.push(CtxItem::item(
            "indent.save_global",
            format!("   {}", t(Msg::MnIndentSaveGlobal)),
        ));
        let syn = self.editors.syntax_name();
        items.push(CtxItem::item(
            "indent.save_syntax",
            format!("   {}", tf(Msg::MnIndentSaveSyntax, &[&syn])),
        ));
        if self.project.is_open() {
            items.push(CtxItem::item(
                "indent.save_project",
                format!(
                    "   {}",
                    tf(Msg::MnIndentSaveProject, &[&syn.to_lowercase()])
                ),
            ));
        }
        let r = self.status_tab_rect;
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or(r);
        // 상태줄 위로 열리도록 세그먼트 상단 기준(팝업 부품이 화면 안에 맞춘다).
        // 배율 전달(빠져 있어 맥 2x에서 항목 간격이 절반이었다 · 09-16).
        self.status_menu.set_scale(self.scale);
        crate::menu_icons::open_at(
            &mut self.status_menu,
            r.x,
            r.y,
            items,
            host,
            px(80.0, self.scale),
            self.scale,
        );
    }

    /// 상태줄 줄끝 팝업(LF/CRLF · 현재 = ✓) — 고르면 활성 탭 줄끝 변경(저장 때 반영 · docs/38).
    /// ★ 상태줄 자동 저장 항목 클릭 = 메뉴(사용자 09-28): 프로젝트 폴더 열기(프로젝트 파일 선택 · 프로젝트일 때) · 일반 파일 자동 저장
    /// 위치 열기(이 탭의 최신 스냅숏 선택) · 자동 저장 설정(설정 창을 `project.autosave`로).
    pub(crate) fn open_autosave_menu(&mut self) {
        use nexa_ctl::controls::ctxmenu::CtxItem;
        let mut items = Vec::new();
        if self.project.is_open() {
            items.push(CtxItem::item("autosave.project", t(Msg::MnAutosaveProject)));
        }
        items.push(CtxItem::item("autosave.backups", t(Msg::MnAutosaveBackups)));
        items.push(CtxItem::Separator);
        items.push(CtxItem::item(
            "autosave.settings",
            t(Msg::MnAutosaveSettings),
        ));
        // ★ 객체 백업 바로가기(D-303 · 10-15): 위치 열기 · 설정(`backup.object_*`).
        items.push(CtxItem::Separator);
        items.push(CtxItem::item("autosave.objbackup", t(Msg::MnObjBackupOpen)));
        items.push(CtxItem::item(
            "autosave.objbackup.settings",
            t(Msg::MnObjBackupSettings),
        ));
        // ★ 프로젝트 저장(사용자 09-30) — 풀다운 Project ▸ 저장과 같은 길(`project.save`).
        if self.project.is_open() {
            items.push(CtxItem::Separator);
            items.push(CtxItem::item(
                "autosave.save_project",
                t(Msg::MnProjectSave),
            ));
        }
        let r = self.status_autosave_rect;
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or(r);
        self.status_menu.set_scale(self.scale);
        // 폭 인자 = **최소 폭**(그릴 때 실측 글 폭이 더 크면 늘어난다) → 작게 주어 언어별 문구 길이에 맞춘다(사용자 09-28).
        crate::menu_icons::open_at(
            &mut self.status_menu,
            r.x,
            r.y,
            items,
            host,
            px(80.0, self.scale),
            self.scale,
        );
    }

    pub(crate) fn open_eol_menu(&mut self) {
        use nexa_ctl::controls::ctxmenu::CtxItem;
        // Sublime식 3종(사용자 09-16 캡처): Windows CRLF · Unix LF · Mac OS 9 CR · 현재 = ✓ + 강조색.
        let cur = self.editors.active_eol();
        let mark = |on: bool, s: &str| {
            if on {
                format!("✓ {s}")
            } else {
                format!("   {s}")
            }
        };
        let it = |id: &str, m: Msg, e: eol::Eol| {
            CtxItem::item(id, mark(cur == e, t(m))).with_active(cur == e)
        };
        let items = vec![
            it("eol.crlf", Msg::MnEolCrlf, eol::Eol::Crlf),
            it("eol.lf", Msg::MnEolLf, eol::Eol::Lf),
            it("eol.cr", Msg::MnEolCr, eol::Eol::Cr),
        ];
        let r = self.status_eol_rect;
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or(r);
        self.status_menu.set_scale(self.scale);
        crate::menu_icons::open_at(
            &mut self.status_menu,
            r.x,
            r.y,
            items,
            host,
            px(80.0, self.scale),
            self.scale,
        );
    }

    /// 상태줄 인코딩 팝업(사용자 09-16 · Sublime 두 메뉴를 한 팝업에): 위 = "다른 인코딩으로 다시 열기 ▸"(파일 탭일 때만 ·
    /// 파일을 그 인코딩으로 다시 디코드) · 아래 = 저장 인코딩 목록(현재 = ✓ 강조). 유니코드 4종 뒤 구분선.
    pub(crate) fn open_enc_menu(&mut self) {
        use nexa_ctl::controls::ctxmenu::CtxItem;
        let cur = self.editors.active_encoding();
        let mark = |on: bool, s: &str| {
            if on {
                format!("✓ {s}")
            } else {
                format!("   {s}")
            }
        };
        let list = |prefix: &str, with_mark: bool| -> Vec<CtxItem> {
            let mut v: Vec<CtxItem> = Vec::new();
            for (i, e) in enc::LIST.iter().enumerate() {
                if i == enc::UNICODE_COUNT {
                    v.push(CtxItem::Separator);
                }
                let label = if with_mark {
                    mark(cur == e.id, t(e.label))
                } else {
                    t(e.label).to_string()
                };
                let item = CtxItem::item(format!("{prefix}{}", e.id), label);
                v.push(if with_mark {
                    item.with_active(cur == e.id)
                } else {
                    item
                });
            }
            v
        };
        let mut items: Vec<CtxItem> = Vec::new();
        if self.editors.active_path().is_some() {
            items.push(CtxItem::submenu(
                "enc.reopen",
                t(Msg::MnReopenEnc),
                list("enc.reopen:", false),
            ));
            items.push(CtxItem::Separator);
        }
        items.extend(list("enc.set:", true));
        let r = self.status_enc_rect;
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or(r);
        self.status_menu.set_scale(self.scale);
        crate::menu_icons::open_at(
            &mut self.status_menu,
            r.x,
            r.y,
            items,
            host,
            px(80.0, self.scale),
            self.scale,
        );
    }

    pub(crate) fn indent_pick(&mut self, id: &str) {
        if id.starts_with("rclose.") {
            self.rclose_pick(id);
            return;
        }
        if id.starts_with("close.") {
            self.close_pick(id);
            return;
        }
        // 상태줄 자동 저장 메뉴의 답(사용자 09-28).
        if let Some(rest) = id.strip_prefix("autosave.") {
            self.autosave_pick(rest);
            return;
        }
        // 거터(북마크/니모닉 영역) 우클릭 메뉴의 답(사용자 09-23).
        if let Some(rest) = id.strip_prefix("bmg.") {
            self.bm_gutter_pick(rest);
            return;
        }
        // 종료 전 프로젝트 저장 물음의 답(사용자 09-23).
        if id == "project.exit_save" || id == "project.exit_skip" {
            if id == "project.exit_save" {
                if let Err(e) = self.project_save() {
                    self.sess.status = tf(Msg::ErrProjectFile, &[&e]);
                }
            }
            self.exit_project_asked = true;
            self.request_exit();
            self.redraw();
            return;
        }
        // 툴바 Disconnect 드롭다운(공유 연결 목록 · docs/52 §7).
        if id.starts_with("conn.drop")
            || id.starts_with("conn.use:")
            || id.starts_with("conn.again:")
        {
            self.disconnect_pick(id);
            return;
        }
        // ★ T-69 잔여(10-30): 버퍼에서 감지 → 그 탭 계층에 · 결과는 상태줄 한 줄.
        if id == "indent.guess" {
            self.sess.status = match self.editors.guess_indent_from_buffer() {
                Some((w, true)) => tf(
                    Msg::StIndentGuessed,
                    &[&tf(Msg::StSpaces, &[&w.to_string()])],
                ),
                Some((w, false)) => tf(
                    Msg::StIndentGuessed,
                    &[&tf(Msg::StTabSize, &[&w.to_string()])],
                ),
                None => t(Msg::StIndentGuessNone).to_string(),
            };
            self.redraw();
            return;
        }
        let (ts, spaces) = self.editors.indent();
        if let Some(e) = id.strip_prefix("enc.set:") {
            self.editors.set_active_encoding(e);
            self.sess.status = tf(Msg::StEncSet, &[&enc::label(e)]);
            return;
        }
        if let Some(e) = id.strip_prefix("enc.reopen:") {
            let e = e.to_string();
            self.enc_reopen(&e);
            return;
        }
        if id == "demo.create" {
            self.start_demo_create();
            return;
        }
        if id == "demo.later" || id == "demo.ask" {
            return;
        }
        // ★ T-105: `tbs:<그룹>=left|right|top` = 옆 띠에 붙이기 / 위 도크로.
        if let Some(rest) = id.strip_prefix("tbs:") {
            if let Some((gid, code)) = rest.split_once('=') {
                let side = match code {
                    "left" => Some(nexa_ctl::DockSide::Left),
                    "right" => Some(nexa_ctl::DockSide::Right),
                    _ => None,
                };
                self.dock_group_side(gid, side);
            }
            return;
        }
        if let Some(gid) = id.strip_prefix("tbg:") {
            if self.tool_dock.is_floating(gid) {
                self.dock_group(gid);
            } else {
                // 커서 자리에 띄운다(창은 이벤트 루프 핸들에서).
                let at = Some(self.cursor);
                self.pending_float.push((gid.to_string(), at));
            }
            return;
        }
        if id == "tb.reset" {
            self.reset_toolbar();
            return;
        }
        // 상태바 우클릭(사용자 10-04): 설정 창 · 기본값 · 이 항목 숨기기.
        if id == "sb.settings" {
            self.open_order_editor(crate::statusbar::KEY);
            return;
        }
        if id == "sb.reset" {
            self.order_changed(crate::statusbar::KEY, "");
            return;
        }
        if let Some(seg) = id.strip_prefix("sb.hide:") {
            let cur = self
                .settings
                .get(crate::statusbar::KEY)
                .unwrap_or("")
                .to_string();
            if let Some(v) = crate::statusbar::hide(&cur, seg) {
                self.order_changed(crate::statusbar::KEY, &v);
            }
            return;
        }
        // 툴바 우클릭 공통 메뉴 "툴바 설정…" = 보기·순서 편집 창으로 바로(사용자 10-04).
        if id == "tb.settings" {
            self.open_order_editor(super::toolbar::TOOLBAR_ORDER_KEY);
            return;
        }
        // 툴바 우클릭의 영역 메뉴 = 일반 명령.
        if let Some(cmd) = id.strip_prefix("tbcmd:") {
            self.menu_action(cmd);
            return;
        }
        if let Some(tid) = id.strip_prefix("tb:") {
            let mut hidden = self.hidden_toolbar_ids();
            if let Some(i) = hidden.iter().position(|h| h == tid) {
                hidden.remove(i);
            } else {
                hidden.push(tid.to_string());
            }
            let _ = self.settings.set("toolbar.hidden", &hidden.join(","));
            self.persist_settings();
            self.apply_toolbar_visibility();
            self.layout();
            return;
        }
        if let Some(rest) = id.strip_prefix("multi.") {
            self.multi_pick(rest);
            self.redraw();
            return;
        }
        // ★ 상태줄 `&` 치환 팝업의 답(D-141 · 10-30).
        if let Some(rest) = id.strip_prefix("define.") {
            self.define_pick(rest);
            return;
        }
        if let Some(rest) = id.strip_prefix("tx.") {
            self.tx_pick(rest);
            self.redraw();
            return;
        }
        if let Some(rest) = id.strip_prefix("disc.") {
            self.disc_pick(rest);
            self.redraw();
            return;
        }
        match id {
            "eol.lf" => self.editors.set_active_eol(eol::Eol::Lf),
            "eol.crlf" => self.editors.set_active_eol(eol::Eol::Crlf),
            "eol.cr" => self.editors.set_active_eol(eol::Eol::Cr),
            "indent.spaces" | "indent.tabs" => {
                self.editors.set_tab_indent(ts, id == "indent.spaces");
            }
            "indent.to_spaces" => self.editors.convert_indent(true),
            "indent.to_tabs" => self.editors.convert_indent(false),
            // ★ T-39b/T-69: 층에 저장(전역 · 문법 · 프로젝트).
            "indent.save_global" => {
                let _ = self.settings.set("editor.tab_size", &ts.to_string());
                let _ = self
                    .settings
                    .set("editor.indent_spaces", if spaces { "on" } else { "off" });
                self.persist_settings();
                self.apply_setting("editor.tab_size");
                self.sess.status = t(Msg::StIndentSavedGlobal).into();
            }
            "indent.save_syntax" => self.indent_save_syntax(ts, spaces),
            "indent.save_project" => self.indent_save_project(ts, spaces),
            s if s.starts_with("indent.size:") => {
                let n = s["indent.size:".len()..]
                    .parse::<u8>()
                    .unwrap_or(4)
                    .clamp(1, 8);
                self.editors.set_tab_indent(n, spaces);
            }
            _ => return,
        }
        self.redraw();
    }

    /// 우클릭 메뉴 전부 닫기(풀다운과 배타 · 사용자 09-22).
    pub(crate) fn close_context_menus(&mut self) {
        self.editors.close_menus();
        self.status_menu.close();
        self.explorer.close_menu();
        self.grid.close_menu();
        self.panel.close_menu();
    }

    /// 설정 `sql.key_mode`.
    pub(crate) fn key_mode(&self) -> nsql_io::KeyMode {
        self.settings
            .get("grid.key_mode")
            .and_then(nsql_io::KeyMode::parse)
            .unwrap_or(nsql_io::KeyMode::Pk)
    }

    /// 단축키로 온 명령 — 팔레트 토글·로그 창·접속 창처럼 이벤트 루프 핸들이 필요한 것만 여기서, 나머지는 [`Self::menu_action`].
    pub(crate) fn key_command(&mut self, id: &str, el: &ActiveEventLoop) {
        // ★ 팔레트(프롬프트 포함)가 열려 있으면 편집 단축키는 그 입력란의 것(사용자 09-29 — Ctrl+A가 그리드 전체 선택으로 갔다).
        if self.palette.is_open() && self.palette_edit_command(id) {
            return;
        }
        match id {
            "view.palette" => {
                if self.palette.is_open() {
                    self.palette.close();
                    self.redraw();
                } else {
                    self.open_palette("");
                }
            }
            "view.log" => self.toggle_log_window(el),
            "view.txlog" | "tx.log" => self.open_txlog_window(el),
            "view.sessions" => self.open_sessions_window(el),
            "view.find_objects" => {
                let preset = self.explorer.filter_text();
                self.open_findobj_window(el, preset.as_deref());
            }
            "view.memory" => {
                if self.mem_win.is_open() {
                    self.mem_win.close();
                    self.persist_window_sizes(false);
                } else {
                    self.open_mem_window(el);
                }
            }
            "view.variables" => self.open_vars_window(el),
            "view.drivers" => self.open_drivers_window(el),
            "view.on_top" => {
                let on = !self.settings.flag("window.always_on_top");
                let _ = self
                    .settings
                    .set("window.always_on_top", if on { "on" } else { "off" });
                let _ = self.settings.save();
                self.apply_on_top();
                self.sess.status = tf(Msg::StOnTop, &[if on { "on" } else { "off" }]);
                self.redraw();
            }
            "conn.toggle" => self.open_conn_window(el),
            _ => self.menu_action(id),
        }
    }

    /// 메뉴·툴바 액션(id = 메뉴 항목 값 · 툴바 항목 id — 같은 어휘).
    pub(crate) fn menu_action(&mut self, id: &str) {
        // ★ 한글 앱 조합 중이면 명령 앞에서 음절을 확정한다(09-27 IME 전수 조사 — 종전에는 ⌘S/⌘R이 조합 중 음절을 빼고
        //   저장·실행했다). 조합 중이 아니면 비용 0 · 시스템 IME(Windows·Linux)는 OS가 같은 일을 한다.
        if let Some(tb) = self.focused_textbox() {
            let mut inv = Invalidations::default();
            if tb.commit_composition(&mut inv) {
                self.redraw();
            }
        }
        // ★ 안내 토스트의 [다시 보지 않기](사용자 10-21 · 토스트 버튼 → `menu_action` · 1차에 `indent_pick`에 넣어 무동작 = 협업 V1): `notice.<안내>` = off로 적고 되돌리는 자리를 한 줄 알린다.
        // 니모닉 가져오기 안내 토스트의 [복원하기](사용자 10-22).
        if id == "bookmark.restore_mn" {
            self.bm_restore_pending();
            return;
        }
        // ★ 드라이버 갱신 알림의 [갱신](사용자 10-27): 설치된 드라이버 중 새 버전만 차례로 설치.
        if id == crate::app::drivers::UPDATE_INSTALLED_ACTION {
            self.drivers_update_installed();
            return;
        }
        // ★ 변수 수식 알림의 [켜고 수식으로](app/vars.rs · 11-12): "사용 시" 계산 모드를 켜고 같은 수식을 다시 지정한다.
        if let Some(rest) = id.strip_prefix("vars.formula_on:") {
            if let Some((name, expr)) = rest.split_once('\t') {
                let _ = self.settings.set("vars.expand_at", "use");
                self.persist_settings();
                let (name, expr) = (name.to_string(), expr.to_string());
                self.vars_set_formula(&name, &expr);
            }
            self.redraw();
            return;
        }
        if let Some(rest) = id.strip_prefix("notice.hide:") {
            let key = format!("notice.{rest}");
            if self.settings.set(&key, "off").is_ok() {
                self.persist_settings();
                self.toasts.push(
                    toast::ToastKind::Info,
                    t(Msg::CatHiddenMessages),
                    t(Msg::ToastNoticeHidden),
                );
            }
            self.redraw();
            return;
        }
        // 적재 취소(Esc와 같은 길 · 팔레트/자동화용) — 활성 탭의 적재만.
        if id == "file.load_cancel" {
            self.file_load_cancel_active();
            return;
        }
        // ★ 적재 중인 탭(사용자 09-20): 그 탭의 본문을 쓰는 명령(편집·찾기·실행·저장)만 막는다 — 새 탭·열기·보기·접속은 그대로.
        if self.editors.active_loading() && fileload::blocked_while_loading(id) {
            self.sess.status = t(Msg::StLoadTabBusy).into();
            self.redraw();
            return;
        }
        // ★ 프로젝트 명령(docs/67 §2-2 · `project.*` 전부 — 접미 인자가 붙는 것도) — 메뉴바·팔레트·툴바·패널 링크·기동 명령이
        //   전부 이 한 길로(🔧 09-22 사용자: 풀다운 "새 프로젝트 저장…"이 무반응 — 패널 링크만 `project_cmd`로 갔다).
        // ★ 끊김 토스트 클릭 = 그 끝점 다시 연결(docs/107 ③ · `app/health.rs`).
        if let Some(ep) = id.strip_prefix("net.reconnect:") {
            self.reconnect_endpoint(ep);
            return;
        }
        // ★ 세션 층 토스트 클릭 = 그 세션만 다시 연결(107 §9-3 · ⑥).
        if let Some(sid) = id.strip_prefix("net.reconnect_sess:") {
            if let Ok(sid) = sid.trim().parse::<u64>() {
                self.reconnect_session(sid);
            }
            return;
        }
        // ★ 재질의 확인 토스트 [계속](10-12 ④) = `grid.refetch:<탭>:<offset>:<limit>`.
        if let Some(rest) = id.strip_prefix("grid.refetch:") {
            let mut it = rest
                .split(':')
                .map(|v| v.trim().parse::<usize>().unwrap_or(0));
            let key = it.next().unwrap_or(0) as u64;
            let offset = it.next().unwrap_or(0);
            let limit = it.next().unwrap_or(0);
            self.refetch_confirmed(key, offset, limit);
            return;
        }
        if id.starts_with("project.") {
            self.project_cmd(id);
            return;
        }
        match id {
            "file.new" => {
                if self.tab_room() {
                    self.editors.new_tab(None);
                    self.set_focus(Focus::Editor);
                    self.on_new_tab();
                }
            }
            "file.exit" => self.request_exit_user(),
            // ★ 파일 열기/저장(T-74) — 자체 대화상자(nexa-dlg) · 네이티브 0.
            "file.open" => self.open_file_dlg = Some(PickerMode::Open),
            // 읽기 전용 탭(이진 안내 · 앞부분 · 읽기 전용 열기)은 저장 없음(사용자 10-13 "바이너리로 열린 파일은 저장 기능을 막아") —
            //   상태줄 안내만.
            "file.save" | "file.save_as" if self.editors.active_read_only() => {
                let title = self.editors.title_of(self.editors.active());
                self.sess.status = tf(Msg::StGeReadOnly, &[&title]);
                self.redraw();
            }
            "file.save" => match self.editors.active_path() {
                Some(p) => self.save_to(&p),
                None => self.open_file_dlg = Some(PickerMode::Save),
            },
            "file.save_as" => self.open_file_dlg = Some(PickerMode::Save),
            "file.follow" => self.ext_toggle_follow(),
            // 큰 파일 열기 선택(팔레트 목록 · docs/59 §4 3단계).
            "bigfile.open" | "bigfile.readonly" | "bigfile.head" | "bigfile.run" => {
                // 팔레트 밖(기동 명령 · 단축키)에서 와도 선택 목록은 닫는다.
                self.palette.close();
                if let Some((path, enc, _)) = self.big_pending.take() {
                    let mode = match id {
                        "bigfile.readonly" => LoadMode::ReadOnly,
                        "bigfile.head" => LoadMode::Head(
                            (self.settings.int("file.large_head_mb").max(1) as u64) << 20,
                        ),
                        "bigfile.run" => LoadMode::Run,
                        _ => LoadMode::Open,
                    };
                    self.load_file(&path, &enc, mode);
                }
            }
            // 디스크에서 바로 실행 — 파일 대화상자로 고른 뒤 편집기에 싣지 않고 돌린다.
            "file.run_file" => {
                self.file_purpose = FilePurpose::RunFile;
                self.open_file_dlg = Some(PickerMode::Open);
            }
            // 큰 파일 모드의 기능 축소를 이 탭에서만 풀거나 다시 건다.
            "file.large_force" => {
                self.sess.status = match self.editors.toggle_large_force() {
                    Some(true) => t(Msg::StLargeForced).into(),
                    Some(false) => t(Msg::StLargeRestored).into(),
                    None => t(Msg::StLargeNotLarge).into(),
                };
                self.layout();
                self.redraw();
            }
            // 메모리 지금 정리(팔레트) — 보이지 않는 탭의 그리기 캐시 + 힙 → OS. 결과·본문은 건드리지 않는다.
            "mem.trim_now" => {
                let (before, _) = memtrim::usage();
                self.mem_trim("manual");
                let (after, _) = memtrim::usage();
                self.sess.status = tf(
                    Msg::StMemTrimmed,
                    &[&nsql_core::fmt_bytes(before), &nsql_core::fmt_bytes(after)],
                );
                self.redraw();
            }
            // ★ Goto Anything(10-07): `…#L<n>` · `file.path:<i>` · `help:<접두>`.
            id if id.contains("#L")
                || id.starts_with("file.path:")
                || id.starts_with("help:")
                || id.starts_with("info:") =>
            {
                let id = id.to_string();
                self.goto_pick(&id);
            }
            id if id.starts_with("tab:") => {
                if let Ok(tid) = id["tab:".len()..].parse::<u64>() {
                    self.editors.switch_to_id(tid);
                    self.set_focus(Focus::Editor);
                    self.layout();
                }
            }
            // ★ C-1 팔레트 선택: 비교 상대 탭(`cmpw:<탭 id>`) · 히스토리 시점(`hist:<파일 경로>`).
            id if id.starts_with("cmpw:") => {
                let id = id.to_string();
                self.compare_with_tab(&id);
            }
            // 구조 편집기 오류 보고 파일(토스트 [보고 파일 열기]) = 편집기 탭으로 연다.
            id if id.starts_with("tbreport:") => {
                let f = std::path::PathBuf::from(&id["tbreport:".len()..]);
                self.open_file(&f);
            }
            id if id.starts_with("hist:") => {
                let id = id.to_string();
                self.history_open(&id);
            }
            // ★ O-1 서버 변경 알림 카드: `histobj:<탭 id>|<시점 경로>` = 그 오브젝트 탭으로 간 뒤 시점 ↔ 편집기 비교.
            id if id.starts_with("histobj:") => {
                if let Some((tab, path)) = id["histobj:".len()..].split_once('|') {
                    let path = path.to_string();
                    if let Ok(tab) = tab.parse::<u64>() {
                        if self.editors.index_of_id(tab).is_some() {
                            self.editors.switch_to_id(tab);
                            self.sync_grid_tab();
                            self.history_open(&format!("hist:{path}"));
                        }
                    }
                }
            }
            id if id.starts_with("hrst:") => {
                let id = id.to_string();
                self.history_restore(&id);
            }
            id if id.starts_with("hpin:") => {
                let id = id.to_string();
                self.history_pin(&id);
            }
            id if id.starts_with("file.recent:") => {
                let i: usize = id["file.recent:".len()..].parse().unwrap_or(usize::MAX);
                if let Some(p) = self.recent_files().get(i).cloned() {
                    self.open_file(&p);
                }
            }
            "edit.cut" => self.clip_action(EditCtxAction::Cut),
            // ★ 객체 상세 패널에 포커스 = 선택 글 복사(docs/86).
            "edit.copy" if self.focus == Focus::Details => {
                if let Some(sel) = self.objdetail.copy_selection() {
                    if !clipboard::write_text(&sel) {
                        self.sess.status = t(Msg::ErrClipboard).into();
                    }
                }
            }
            // ★ Output 탭이 활성이고 결과 영역에 포커스면 복사·전체 선택은 Output의 글에(종전엔 숨은 자리표시 그리드로 갔다 · 11-12).
            "edit.copy" if self.focus == Focus::Grid && self.panel.output_active() => {
                let text = self
                    .panel
                    .output_active_mut()
                    .map(|o| o.copy_text())
                    .unwrap_or_default();
                if !text.is_empty() && !clipboard::write_text(&text) {
                    self.sess.status = t(Msg::ErrClipboard).into();
                }
            }
            "edit.select_all" if self.focus == Focus::Grid && self.panel.output_active() => {
                if let Some(o) = self.panel.output_active_mut() {
                    o.select_all();
                }
                self.redraw();
            }
            "edit.copy" => self.clip_action(EditCtxAction::Copy),
            "edit.paste" => self.clip_action(EditCtxAction::Paste),
            "edit.select_all" => {
                if self.focus == Focus::Grid && self.grid.editing_cell() {
                    self.grid.live_select_all();
                    self.redraw();
                } else if self.focus == Focus::Grid && !self.grid.text_input_active() {
                    self.grid.select_all();
                } else {
                    // 그리드 안 글 상자(조건 바·값 목록 검색)가 포커스면 그 상자의 전체 선택(그리드 전체 선택 아님 · 사용자 10-06 재지적).
                    self.route(InputEvent::SelectAll);
                }
            }
            // ★ 탐색기에 포커스가 있으면 ⌘F/Ctrl+F = 객체 필터 상자(docs/28 §7 · 사용자 09-25).
            "edit.find" if self.focus == Focus::Explorer => {
                self.explorer.focus_filter();
                self.redraw();
            }
            "edit.find" | "edit.replace" => {
                if id == "edit.replace" && self.find.is_visible() && self.focus == Focus::Find {
                    // 열린 채 Ctrl+H = 바꾸기 줄 펼침/접기(VS Code).
                    self.find.toggle_replace();
                    self.layout();
                    self.redraw();
                } else {
                    // ★ T-266 Output 안 찾기(10-30): Output 탭에 포커스가 있는 채 Ctrl+F = Output 본문을 대상으로(막대는 같은 것).
                    if !self.find.is_visible() {
                        self.find_on_output =
                            self.panel.output_active() && self.focus == Focus::Grid;
                    }
                    let seed = self.find_box().copy_selection();
                    // ★ 131차(사용자 10-19 이관 · VS Code): 열 때의 선택을 보관(`find_pending_scope`) · 여러 줄 선택이면 캐럿·선택을
                    //   옮기지 않고 일치 표식·개수만 갱신(`find_refresh`) → "선택 범위에서 찾기"가 그 선택을 범위로 쓸 수 있다.
                    // ★ 10-20: 선택 없이 열면(지난 검색어가 상자에 남은 경우) **캐럿을 옮기지 않는다** — 다음 찾기(Enter·F3)를 눌러야
                    //   이동 · Esc = 열 때 자리로 복귀(`find_origin`). 한 줄 선택 = 씨앗 → 그 일치를 고른다(종전).
                    let keep = self.find_note_open_selection();
                    let seeded = seed
                        .as_deref()
                        .is_some_and(|s| !s.is_empty() && !s.contains('\n'));
                    if !self.find.is_visible() {
                        let ed = self.find_box();
                        self.find_origin =
                            Some((ed.caret(), ed.selection().filter(|(a, b)| b > a)));
                        self.find_moved = false;
                    }
                    self.find.open(id == "edit.replace", seed);
                    self.find
                        .set_tooltip_delay(self.settings.int("ui.tooltip_delay_ms").max(0) as u128);
                    self.layout();
                    self.set_focus(Focus::Find);
                    if app::find::open_moves_caret(keep, seeded) {
                        self.find_step(true, false);
                    } else {
                        self.find_refresh();
                    }
                    self.find_auto_scope();
                }
            }
            // ★ Sublime Ctrl+D — 캐럿 밑 단어 → 다음 출현을 추가 선택(다중 커서 · 09-15).
            // 코드 완성 수동 트리거(Ctrl+Space · docs/76) · Goto Symbol(Ctrl+R) · 심볼 이동.
            "edit.complete" => self.intel_request(true),
            "goto.symbol" => self.open_goto_symbol(),
            // 심벌이 없는 문서의 Goto Symbol 창에서 "문장도 심벌로"를 골랐다 → 문장 종류를 켜고 다시 연다(11-14).
            "sym:statements" => {
                for key in [
                    "outline.show_select",
                    "outline.show_dml",
                    "outline.show_ddl",
                    "outline.show_other",
                ] {
                    if self.settings.set(key, "on").is_ok() {
                        self.apply_setting(key);
                    }
                }
                self.persist_settings();
                self.prefs_win.refresh(&self.settings);
                self.open_goto_symbol();
            }
            // ★ T-286: `#` 심볼 = 다른 탭의 심볼로(탭 전환 + 그 자리).
            id if id.starts_with("wsym:") => self.goto_workspace_symbol(&id["wsym:".len()..]),
            id if id.starts_with("sym:") => {
                if let Ok(b) = id[4..].parse::<usize>() {
                    self.goto_byte(b);
                }
            }
            "edit.goto_bracket" => {
                if self.editors.cur_mut().goto_bracket(false) {
                    self.redraw();
                }
            }
            "edit.bracket_prev"
            | "edit.bracket_next"
            | "edit.bracket_parent"
            | "edit.bracket_child" => self.run_extension_cmd(id),
            "ext.enable_mgr" | "ext.disable_mgr" | "ext.install" | "ext.update" | "ext.remove"
            | "ext.list" | "ext.enable" | "ext.disable" | "ext.repo_add" | "ext.repo_list"
            | "ext.repo_remove" => self.ext_command(id),
            // ★ 확장 프롬프트(148차 · docs/124 §7): wasm 메타 `prompts[].id`면 라이브 프롬프트 세션(값은 확장이 제안 · 적용은 호스트).
            x if self.extensions.has_prompt(x) => self.prompt_open(x),
            // ★ 확장 명령(146차 · 협업 발견 결함): 어느 확장이 소유한 id면 실행 · 아니면 관리자 목록 선택(`ext.<verb>:<key>`).
            x if x.starts_with("ext.") => {
                if self.extensions.owner_of(x).is_some() {
                    self.run_extension_cmd(x);
                } else {
                    self.ext_pick(x);
                }
            }
            "edit.expand_brackets" => {
                if self.editors.cur_mut().expand_to_brackets() {
                    self.redraw();
                }
            }
            "edit.expand_selection" => {
                // ★ 다중 선택 구간 수 상한 `editor.max_occurrences`(docs/72 §2 · 09-22 전까지 키만 있고 미배선).
                let cap = self.occurrence_cap();
                let n0 = self.editors.selection_count();
                if n0 >= cap {
                    self.sess.status = tf(Msg::StOccurrenceCap, &[&n0.to_string()]);
                } else if self.editors.cur_mut().select_next_occurrence() {
                    let n = self.editors.selection_count();
                    if n > 1 {
                        self.sess.status = tf(Msg::StSelections, &[&n.to_string()]);
                    }
                }
                self.set_focus(Focus::Editor);
            }
            // ★ Quick Skip Next(Ctrl+K,Ctrl+D · 사용자 09-22): 마지막 출현을 버리고 다음 출현으로.
            "edit.skip_occurrence" => {
                if self.editors.cur_mut().skip_next_occurrence() {
                    let n = self.editors.selection_count();
                    self.sess.status = tf(Msg::StSelections, &[&n.to_string()]);
                }
                self.set_focus(Focus::Editor);
            }
            // 같은 문자열 전부 선택(Sublime Ctrl+⇧D 계열 · 상한 = 더 못 찾을 때까지).
            "edit.select_all_occurrences" => {
                let cap = self.occurrence_cap();
                let ed = self.editors.cur_mut();
                let mut capped = false;
                if ed.select_next_occurrence() {
                    // 상한(`editor.max_occurrences`)에서 멈춘다 — 구간마다 캐럿·편집이 곱해진다(docs/72 §2).
                    while ed.selection_count() < cap && ed.select_next_occurrence() {}
                    capped = ed.selection_count() >= cap;
                }
                let n = self.editors.selection_count();
                self.sess.status = if capped {
                    tf(Msg::StOccurrenceCap, &[&n.to_string()])
                } else {
                    tf(Msg::StSelections, &[&n.to_string()])
                };
                self.set_focus(Focus::Editor);
            }
            // ★ Sublime 줄·선택 편집(T-98 · 09-16) — 편집기에 포커스일 때만.
            "edit.duplicate_line" => self.editor_cmd(EditCommand::DuplicateLines),
            "edit.delete_line" => self.editor_cmd(EditCommand::DeleteLines),
            "edit.join_lines" => self.editor_cmd(EditCommand::JoinLines),
            // ★ 줄 정렬·순서 바꾸기(팔레트 · 11-14): 선택한 줄들(없으면 문서 전체).
            "edit.sort_lines" => self.editor_lines_op("sort_asc"),
            "edit.sort_lines_case" => self.editor_lines_op("sort_case"),
            "edit.permute_reverse" => self.editor_lines_op("reverse"),
            "edit.permute_shuffle" => self.editor_lines_op("shuffle"),
            "edit.permute_unique" => self.editor_lines_op("unique"),
            // ★ Convert Case(팔레트 · 11-14): 선택(없으면 캐럿의 낱말)마다.
            "edit.case_upper" => self.editor_convert_case("upper"),
            "edit.case_lower" => self.editor_convert_case("lower"),
            "edit.case_title" => self.editor_convert_case("title"),
            "edit.case_swap" => self.editor_convert_case("swapcase"),
            "edit.case_snake" => self.editor_convert_case("snake"),
            "edit.case_kebab" => self.editor_convert_case("kebab"),
            "edit.case_upper_camel" => self.editor_convert_case("upper_camel"),
            "edit.case_lower_camel" => self.editor_convert_case("lower_camel"),
            "edit.swap_line_up" => self.editor_cmd(EditCommand::SwapLinesUp),
            "edit.swap_line_down" => self.editor_cmd(EditCommand::SwapLinesDown),
            "edit.toggle_comment" => self.editor_cmd(EditCommand::ToggleComment),
            "edit.toggle_block_comment" => self.editor_cmd(EditCommand::ToggleBlockComment),
            // ★ SQL 포맷(docs/95 · 사용자 09-28): 기본 포맷터 / 고르기 / 미리보기 · 팔레트 항목 `format.<동사>:<엔진>`.
            "edit.format" => self.format_sql_cmd(),
            "edit.format_with" => self.format_with_cmd(),
            "edit.format_preview" => self.format_preview_cmd(),
            // ★ 포맷 프리셋(D-431): 팔레트 목록 · 토스트 [되돌리기].
            "edit.format_preset" => self.format_preset_cmd(),
            "format.preset_undo" => self.format_preset_undo_cmd(),
            // ★ 부분 결과 + 필터 묻기 카드(T-285): [서버에서 조회] = 승격(대기 실행은 `after_grid_event`가 걷는다) · [가져온 행만] = 닫기만.
            "grid.filter_ask_server" => {
                self.toasts.dismiss_action("grid.filter_ask_server");
                self.grid.filter_ask_server();
                self.after_grid_event();
                self.redraw();
            }
            "grid.filter_ask_local" => {
                self.toasts.dismiss_action("grid.filter_ask_server");
                self.redraw();
            }
            x if x.starts_with("format.") => self.format_pick(x),
            "intel.refresh" | "intel.refresh_server" | "intel.refresh_all" => {
                self.intel_refresh(id)
            }
            "edit.indent" => self.editor_cmd(EditCommand::Indent),
            "edit.unindent" => self.editor_cmd(EditCommand::Unindent),
            "edit.select_line" => self.editor_cmd(EditCommand::SelectLines),
            "edit.split_lines" => self.editor_cmd(EditCommand::SplitIntoLines),
            "edit.add_caret_up" => self.editor_cmd(EditCommand::AddCaretUp),
            "edit.add_caret_down" => self.editor_cmd(EditCommand::AddCaretDown),
            "edit.upper_case" => self.editor_cmd(EditCommand::UpperCase),
            "edit.lower_case" => self.editor_cmd(EditCommand::LowerCase),
            // ★ Insert Sequence(docs/124 · 148차 = 내장 확장의 프롬프트 · 같은 id의 wasm이 설치돼 있으면 그쪽): 세션 시작 + 라이브 프롬프트.
            "edit.insert_sequence" => self.prompt_open(id),
            // ★ 지금 넣기(T-331): 방언별 리터럴을 캐럿마다.
            "edit.insert_now_date" => self.editor_insert_now("date"),
            "edit.insert_now_time" => self.editor_insert_now("time"),
            "edit.insert_now_datetime" => self.editor_insert_now("datetime"),
            "edit.insert_now_ts" => self.editor_insert_now("ts"),
            // Goto Anything(T-96): 탭 · 최근 파일 · `:줄`.
            "view.goto_anything" | "tab.find" => self.open_goto_anything(""),
            "edit.goto_line" => self.open_goto_anything(":"),
            id if id.starts_with("goto.line:") => {
                if let Ok(n) = id["goto.line:".len()..].parse::<usize>() {
                    self.ed_mut().goto_line(n);
                    self.set_focus(Focus::Editor);
                }
            }
            // 줄끝 변환 메뉴(T-89 잔여) — 상태줄 팝업과 같은 경로.
            id if id.starts_with("eol.") => self.indent_pick(id),
            "edit.find_next" => self.find_step(true, true),
            "edit.find_prev" => self.find_step(false, true),
            "edit.next_statement" => self.goto_statement(true),
            "edit.prev_statement" => self.goto_statement(false),
            "edit.undo" => self.route(InputEvent::Undo),
            "edit.redo" => self.route(InputEvent::Redo),
            // ★ 선택 되돌리기(Sublime soft undo · 사용자 09-22) — 편집기에서만.
            "edit.soft_undo" | "edit.soft_redo" => {
                let ed = self.editors.cur_mut();
                let ok = if id == "edit.soft_undo" {
                    ed.soft_undo()
                } else {
                    ed.soft_redo()
                };
                if ok {
                    let n = self.editors.selection_count();
                    if n > 1 {
                        self.sess.status = tf(Msg::StSelections, &[&n.to_string()]);
                    }
                }
                self.set_focus(Focus::Editor);
            }
            "view.log" => self.toggle_log = true,
            "run.import" => self.import_from_menu(),
            "view.toolbar_reset" => self.reset_toolbar(),
            "view.layout_reset" => self.reset_layout(),
            "view.colors" => self.open_colors = true,
            "view.keys" => self.open_keys = true,
            "view.extensions" => {
                if !self.settings.flag("extensions.enabled") {
                    self.sess.status = t(Msg::StExtManagerOff).into();
                    self.redraw();
                    return;
                }
                let on = !self.ext_panel.is_visible();
                if on {
                    self.side_panel_close_others("view.extensions");
                }
                self.ext_panel.set_visible(on);
                if on {
                    self.ext_panel.focus_query();
                    self.set_focus(Focus::Ext);
                    self.ext_panel_sync();
                    self.ext_fetch_start();
                } else if self.focus == Focus::Ext {
                    self.set_focus(Focus::Editor);
                }
                self.layout();
            }
            "view.bookmarks" => {
                let on = !self.bm_panel.is_visible();
                if on {
                    self.side_panel_close_others("view.bookmarks");
                    self.bm_panel.sync(&self.bookmarks.store);
                }
                self.bm_panel.set_visible(on);
                if on {
                    self.bm_panel.focus_filter();
                    self.set_focus(Focus::Bookmarks);
                } else if self.focus == Focus::Bookmarks {
                    self.set_focus(Focus::Editor);
                }
                self.layout();
                self.redraw();
            }
            x if x.starts_with("bookmark.") => self.bookmark_cmd(x),
            // 아웃라인 패널(docs/76): 켜면 활성 탭 심볼 동기 + 필터 포커스 · 다른 좌측 패널은 닫힌다.
            // ★ Output 탭 토글(09-30 · 활성 편집기 탭의 결과 패널).
            "view.output" => self.output_toggle(),
            "view.object_details" => {
                let on = !self.settings.flag("explorer.details");
                let _ = self
                    .settings
                    .set("explorer.details", if on { "on" } else { "off" });
                self.persist_settings();
                if on && !self.explorer.is_visible() {
                    self.side_panel_close_others("view.explorer");
                    self.explorer.set_visible(true);
                }
                self.layout();
                self.sync_detail_target(true);
                self.redraw();
            }
            // ★ Claude 탭(docs/110 · 11-11): 패널 토글 · 채팅 탭 · 켜기/끄기(확장 관리자처럼 팔레트 Switch).
            "view.ai" => self.ai_toggle_panel(crate::ai::Provider::Claude),
            "view.ai_codex" => self.ai_toggle_panel(crate::ai::Provider::Codex),
            "ai.chat" => self.ai_open_chat(),
            // ★ AI 툴바(11-11): 대화 탭(현재 탭 제공자) · 편집기 옆 분할 토글.
            "ai.tab" => {
                self.ai_init();
                self.ai_open_chat();
            }
            "ai.side" => self.ai_toggle_side(),
            "ai.detail" => self.ai_toggle_detail(),
            // ★ 편집기 ↔ AI 연동(app/ai_editor.rs · 11-12).
            "ai.explain_selection" => self.ai_editor_request("explain"),
            "ai.fix_statement" => self.ai_editor_request("fix"),
            "ai.optimize_statement" => self.ai_editor_request("optimize"),
            "ai.attach_selection" => self.ai_editor_request("attach"),
            "ai.fix_error" => self.ai_fix_last_error(),
            // 추천 알림의 [켜기] — 실행 오류에 "AI에게 수정 요청" 알림을 켠다.
            "ai.error_offer_on" => {
                let _ = self.settings.set("ai.error_offer", "on");
                self.persist_settings();
                self.run_toast.configure_ai(self.ai_enabled());
                self.run_toast.configure_ai_hint("");
                self.sess.status = t(Msg::AiErrOfferEnabled).into();
                self.redraw();
            }
            "ai.enabled" => {
                let on = !self.settings.flag("ai.enabled");
                let _ = self
                    .settings
                    .set("ai.enabled", if on { "on" } else { "off" });
                self.persist_settings();
                self.ai_apply_enabled();
                if on {
                    let p = crate::ai::Provider::parse(
                        self.settings.get("ai.provider").unwrap_or("claude"),
                    );
                    self.ai_toggle_panel(p);
                }
            }
            "view.outline" => {
                let on = !self.outline_panel.is_visible();
                if on {
                    self.side_panel_close_others("view.outline");
                }
                self.outline_panel.set_visible(on);
                if on {
                    self.outline_sync();
                    self.outline_panel.focus_filter();
                    self.set_focus(Focus::Outline);
                } else if self.focus == Focus::Outline {
                    self.set_focus(Focus::Editor);
                }
                self.layout();
                self.redraw();
            }
            "view.project" => {
                let on = !self.project_panel.is_visible();
                if on {
                    self.side_panel_close_others("view.project");
                    self.sync_project_panel_opts();
                }
                self.project_panel.set_visible(on);
                if on {
                    self.project_panel.focus_filter();
                    self.set_focus(Focus::Project);
                } else if self.focus == Focus::Project {
                    self.set_focus(Focus::Editor);
                }
                self.layout();
            }
            "view.search" => {
                let on = !self.search.is_visible();
                if on {
                    self.side_panel_close_others("view.search");
                }
                if on && self.explorer.is_visible() {
                    self.explorer.set_visible(false);
                    let _ = self.settings.set("explorer.visible", "off");
                    let _ = self.settings.save();
                }
                self.search.set_visible(on);
                if on {
                    let seed = self.editors.cur().copy_selection();
                    self.search.focus_query(seed);
                    self.search
                        .set_tooltip_delay(self.settings.int("ui.tooltip_delay_ms").max(0) as u128);
                    self.set_focus(Focus::Search);
                } else if self.focus == Focus::Search {
                    self.set_focus(Focus::Editor);
                }
                self.layout();
            }
            // ★ T-110 2-1(10-30): 미니맵 토글 = 설정 `editor.minimap` 하나(창별 아님) → 저장 + 즉시 적용.
            "view.minimap" => {
                let on = !self.settings.flag("editor.minimap");
                let _ = self
                    .settings
                    .set("editor.minimap", if on { "on" } else { "off" });
                let _ = self.settings.save();
                self.apply_minimap();
                self.redraw();
            }
            // ★ 자동 줄 바꿈 토글(사용자 11-10) = 설정 `editor.word_wrap` 하나 → 저장 + 모든 탭 적용 + 메뉴 ✓ 갱신.
            "view.word_wrap" => {
                let on = !self.settings.flag("editor.word_wrap");
                let _ = self
                    .settings
                    .set("editor.word_wrap", if on { "on" } else { "off" });
                let _ = self.settings.save();
                self.apply_word_wrap();
            }
            "view.explorer" => {
                let on = !self.explorer.is_visible();
                if on {
                    self.side_panel_close_others("view.explorer");
                }
                if on && self.search.is_visible() {
                    self.search.set_visible(false);
                    if self.focus == Focus::Search {
                        self.set_focus(Focus::Editor);
                    }
                }
                self.explorer.set_visible(on);
                let _ = self
                    .settings
                    .set("explorer.visible", if on { "on" } else { "off" });
                let _ = self.settings.save();
                // ★ 켜면 포커스도 탐색기로(163차 · 사용자 10-29 "객체 탐색기를 선택했을 때 포커스가 안 됨") — 프로젝트·북마크·아웃라인·검색
                //   패널과 같은 규칙(켜기 = 그 패널에 포커스 · 끄기 = 편집기로). 종전엔 끄기만 처리해 사이드바 아이콘·메뉴로 켠 뒤 키보드가 편집기에 남았다.
                if on {
                    self.set_focus(Focus::Explorer);
                } else if self.focus == Focus::Explorer {
                    self.set_focus(Focus::Editor);
                }
                self.layout();
            }
            "file.close_tab" => {
                let i = self.editors.active();
                self.close_tab_guarded(i);
                // 마지막 탭은 닫히지 않고 비워진다(탭 수가 그대로라 틱이 못 본다) → 여기서 회수를 예약.
                self.mem_released();
                self.set_focus(Focus::Editor);
            }
            "tab.next" | "tab.prev" => {
                let n = self.editors.len();
                if n > 1 {
                    let i = self.editors.active();
                    let j = if id == "tab.next" {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    };
                    self.editors.switch(j);
                    // 탭을 옮겼다 = 키는 그 탭의 편집기로(종전엔 포커스를 옮기지 않아 AI 패널·찾기 막대에 남았다 · 사용자 11-23).
                    self.set_focus(Focus::Editor);
                }
            }
            "view.theme" => self.cycle_theme(),
            "view.lang" => self.toggle_lang(),
            id if id.starts_with("view.theme:") => self.set_theme_code(&id["view.theme:".len()..]),
            id if id.starts_with("view.lang:") => self.set_lang_code(&id["view.lang:".len()..]),
            "view.palette" => self.open_palette(""),
            id if id.starts_with("syntax.set:") => {
                let name = &id["syntax.set:".len()..];
                if self.editors.set_syntax(name) {
                    self.sess.status = tf(Msg::StSyntaxSet, &[name]);
                }
            }
            "run.statement" => self.run_sql(false),
            // Ctrl+\ = 새 결과 탭에 실행(T-93 · 끄면 Ctrl+Enter와 같다 · D-73).
            // 이 탭의 변수(탭 층 + 연결 공유 층)를 **실행할 수 있는 스크립트**로 새 편집기 탭에(내보내기 = 저장 · 가져오기 = 실행 · D-136).
            // ★ 변수 창 ⟳와 같은 동작(stale 수식 재계산 · 11-13 — 팔레트·기동 명령으로도 부를 수 있게: 협업 V1이 없는 명령
            //   `vars.refresh`를 보내 재계산 판정을 못 했다).
            "vars.refresh" => self.vars_refresh_now(),
            "vars.script" => {
                let mut all = self
                    .tab_vars
                    .get(&self.editors.active_id())
                    .cloned()
                    .unwrap_or_default();
                all.extend(self.sess.shared_vars.iter().cloned());
                all.extend(self.global_vars.iter().cloned());
                let text = nsql_script::vars_to_script(&all);
                if self.tab_room() {
                    self.editors.new_tab(None);
                    self.editors.cur_mut().set_text(&text);
                    self.set_focus(Focus::Editor);
                    self.redraw();
                }
            }
            // 이 탭의 변수 표를 새 결과 탭으로(`SHOW VARIABLES` — 러너가 탭 층 + 공유 층 + 프로필 층을 한 표로 낸다 · docs/63 V2).
            "vars.show" => {
                if !self.sess.busy && self.gate_open() {
                    let prev = self.fresh_result_tab_for_run();
                    self.run_text("SHOW VARIABLES".to_string(), 0, true);
                    self.mark_fresh_run_tab(prev);
                }
            }
            "run.statement_new_tab" => {
                let prev = if self.sess.busy {
                    None
                } else {
                    self.fresh_result_tab_for_run()
                };
                self.run_sql(false);
                self.mark_fresh_run_tab(prev);
            }
            "result.tab.close" => {
                let i = self.panel.active;
                self.panel_action(ResultAction::Close(i));
            }
            "result.tab.next" | "result.tab.prev" => {
                let n = self.panel.tabs.len();
                if n > 1 {
                    let i = self.panel.active;
                    let j = if id == "result.tab.next" {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    };
                    self.panel_action(ResultAction::Activate(j));
                }
            }
            "run.all" => self.run_sql(true),
            "run.stop" => self.stop_run(),
            "run.explain" => self.run_explain(),
            "run.explain_analyze" => self.run_explain_analyze(),
            "obj.reveal" => self.objlink_reveal_at_caret(),
            "obj.info" => self.open_info_tab(),
            "obj.rows" => self.open_rows_tab(),
            // ★ 글꼴 크기(사용자 10-07 · 포커스 영역 = 편집기/결과 그리드).
            "view.zoom_in" => {
                self.zoom_step(1, false);
            }
            "view.zoom_out" => {
                self.zoom_step(-1, false);
            }
            "view.zoom_reset" => {
                self.zoom_step(0, false);
            }
            // ★ CREATE 문 ↔ 실제 객체 비교(T-283 · 19 §6).
            "obj.compare" => self.obj_compare(),
            "obj.compare_server" => self.open_compare_server(),
            "compare.next" => self.compare_step(true),
            "compare.prev" => self.compare_step(false),
            // ★ C-1(19 §1·§2·§3 · 11-06): 두 버퍼 비교 · 로컬 히스토리 · git 거터 변경 이동.
            "edit.compare_with" => self.compare_with_pick(),
            "edit.history" => self.history_pick(),
            "edit.history_restore" => self.history_restore_pick(),
            "edit.history_pin" => self.history_pin_pick(),
            "edit.history_check" => self.history_check(),
            "git.next_hunk" => self.git_hunk_step(true),
            "git.prev_hunk" => self.git_hunk_step(false),
            "git.revert_hunk" => self.git_revert_hunk(),
            // ★ `obj.*` = 탐색기 선택 노드의 메뉴 동작을 팔레트·키로(T-180 ④ · 묻는 동작(삭제·서버 해제)은 메뉴에서만).
            "obj.menu" => self.obj_act(None),
            "obj.select_rows" => self.obj_act(Some("select")),
            "obj.source" => self.obj_act(Some("source")),
            "obj.edit_structure" => self.obj_act(Some("tbledit")),
            "obj.copy_name" => self.obj_act(Some("copy")),
            "obj.refresh" => self.obj_act(Some("refresh")),
            "obj.refresh_meta" => self.obj_act(Some("refresh_meta")),
            "obj.sizes" => self.obj_act(Some("sizes")),
            // ★ 운영 Commit = 빨간 2단(D-300): 보류가 있거나 운영 접속에 대기 문장이 있으면 확인 길로.
            "run.commit"
                if self.sess.prod_held.is_some()
                    || (!self.sess.tx_none()
                        && self.sess.spec.as_ref().and_then(|sp| sp.env)
                            == Some(nsql_script::ConnEnv::Prod)) =>
            {
                self.tx_hold_commit();
            }
            "hold.commit" => self.tx_hold_commit(),
            "hold.commit_go" => self.tx_hold_commit_go(),
            "hold.rollback" => self.tx_hold_rollback(),
            x if x.starts_with(super::runwatch::KILL_ACT) => self.open_kill_script(x),
            // ★ T-31b: 프로필 삭제 되돌리기(토스트) · 접속 프로필 내보내기/가져오기(File 메뉴 · 팔레트).
            x if x.starts_with("profile.undo:") => {
                let name = x["profile.undo:".len()..].to_string();
                self.undo_delete_profile(&name);
            }
            "conn.export" => self.profiles_export_dialog(),
            "conn.import" => self.profiles_import_dialog(),
            "run.commit" | "run.rollback" => {
                if let Some(pass) = self.gate_pass() {
                    self.sess.busy = true;
                    self.sess.touch();
                    self.sess.submit(
                        pass,
                        if id == "run.commit" {
                            worker::Cmd::Commit
                        } else {
                            worker::Cmd::Rollback
                        },
                    );
                    self.sync_gate();
                }
            }
            // 트랜잭션 로그 창(T-107)이 오기 전까지는 상태줄 트랜잭션 팝업(모드 전환 · Commit(n) · Rollback(n) · 대기 목록).
            "tx.log" | "view.txlog" => self.open_txlog = true,
            // 접속 창 열기 — 연결 중이어도 끊지 않고 그냥 연다(사용자 09-14). 끊기는 폼의 Disconnect 버튼.
            "conn.toggle" => self.open_conn = true,
            // 툴바 Disconnect = **지금 탭의 연결 해제**(종전과 같음 · 사용자 09-18 원복) · 세션 목록 버튼/View = 세션 창.
            "session.info" => self.output_conn_info(),
            x if x.starts_with("session.env:") => {
                self.set_session_env_guarded(nsql_script::ConnEnv::from_name(
                    &x["session.env:".len()..],
                ));
            }
            // ★ 운영 해제 토스트의 [실행] 버튼(사용자 10-08) = 2단 확인을 지금 통과시킨다.
            x if x.starts_with("sess.env_force:") => {
                self.sess.prod_armed = None;
                self.prod_arm_ui();
                self.set_session_env(nsql_script::ConnEnv::from_name(
                    &x["sess.env_force:".len()..],
                ));
            }
            "conn.disconnect" => {
                self.sess.disc_path = Some(sessions::DiscPath::Toolbar);
                self.disconnect_now();
            }
            // 세션 목록 = 토글(사용자 09-19): 열려 있으면 닫고 · 아니면 연다.
            // ★ 드라이버 관리자(docs/22 §5-2): 열기만(열려 있으면 앞으로) — 창은 다음 `about_to_wait`에서.
            "view.drivers" => {
                if let Some(w) = self.driver_win.window() {
                    crate::winfocus::focus(w);
                } else {
                    self.open_drivers = true;
                    self.redraw();
                }
            }
            "view.variables" => {
                if self.vars_win.is_open() {
                    self.vars_win.close();
                } else {
                    self.open_vars = true;
                    // 창은 다음 `about_to_wait`에서 만든다 — 이벤트가 없으면 그 틱이 오지 않으므로 깨운다.
                    self.redraw();
                }
            }
            "view.memory" => self.toggle_mem_window(),
            "view.find_objects" => {
                let preset = self.explorer.filter_text();
                self.request_findobj(preset);
            }
            "help.license" => {
                if self.license_win.is_open() {
                    self.license_win.close();
                    self.sync_modal();
                } else {
                    self.open_license = true;
                    self.redraw();
                }
            }
            "sess.tab" | "sess.tab#drop" => {
                self.open_tab_conn_menu();
                self.badge_menu_tool = self.editors.tab_menu_open().then_some("sess.tab");
            }
            "sess.db" | "sess.db#drop" => {
                self.open_tab_db_menu();
                self.badge_menu_tool = self.editors.tab_menu_open().then_some("sess.db");
            }
            "conn.sessions" | "view.sessions" => {
                if self.sessions_win.is_open() {
                    self.sessions_win.close();
                    self.persist_window_sizes(false);
                } else {
                    self.open_sessions = true;
                }
            }
            id if id.starts_with("conn.drop")
                || id.starts_with("conn.use:")
                || id.starts_with("conn.again:") =>
            {
                self.disconnect_pick(id);
            }
            "edit.prefs" => self.open_prefs = true,
            "edit.settings_json" => self.edit_settings_json(),
            "settings.export" => self.settings_export_dialog(),
            "settings.import" => self.settings_import_dialog(),
            "help.demo" => self.start_demo_create(),
            "help.about" => {
                // About 창(종전 = 상태줄 한 줄뿐이라 "미동작"으로 보였다 · 사용자 09-27).
                if self.about_win.is_open() {
                    self.about_win.close();
                    self.sync_modal();
                } else {
                    self.open_about = true;
                    self.redraw();
                }
            }
            _ => {}
        }
        self.redraw();
    }

    pub(crate) fn open_status_popup(
        &mut self,
        r: Rect,
        items: Vec<nexa_ctl::controls::ctxmenu::CtxItem>,
    ) {
        self.open_status_popup_w(r, items, 80.0);
    }

    /// 폭을 지정하는 판 — 거터 북마크 메뉴처럼 짧은 항목만 있는 팝업은 좁게(사용자 09-23 "메뉴 폭이 너무 넓어").
    pub(crate) fn open_status_popup_w(
        &mut self,
        r: Rect,
        items: Vec<nexa_ctl::controls::ctxmenu::CtxItem>,
        width: f32,
    ) {
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or(r);
        self.status_menu.set_scale(self.scale);
        crate::menu_icons::open_at(
            &mut self.status_menu,
            r.x,
            r.y,
            items,
            host,
            px(width, self.scale),
            self.scale,
        );
    }

    /// 미커밋 탭 닫기(설정 `tx.close_action`: ask / commit / rollback).
    /// 탭 우클릭 메뉴(09-17): 이름 바꾸기(팔레트 프롬프트) · 닫기 계열(높은 index부터 · 미커밋/미저장 가드는 탭마다) · 파일 위치 열기.
    /// 탭 제자리 이름 편집이 이름을 바꿨으면 뒷일(폴더 모드의 파일별 이름 기억 · 프롬프트 확정과 같은 것).
    pub(crate) fn tab_rename_flush(&mut self) {
        if let Some(i) = self.editors.take_renamed() {
            self.folder_title_remember(i);
            self.redraw();
        }
    }

    pub(crate) fn tab_menu_request(&mut self, req: editors::TabMenuReq) {
        use editors::TabMenuReq;
        let n = self.editors.tab_count();
        match req {
            TabMenuReq::Rename(i) => {
                // ★ 탭 안에서 바로 고친다(T-160) — 탭이 가려져 자리가 없을 때만 종전 프롬프트.
                self.set_focus(Focus::Editor);
                if self.editors.begin_rename(i) {
                    self.redraw();
                    return;
                }
                let title = self.editors.title_of(i);
                // 이름을 바꾸는 탭 바로 아래에 붙이고 그 탭을 강조한다(사용자 09-21).
                let anchor = self.editors.tab_rect(i);
                self.palette.open_prompt_at(
                    &format!("tab.rename:{i}"),
                    t(Msg::PhTabRename),
                    &title,
                    anchor,
                );
            }
            TabMenuReq::Close(i) => self.close_tab_guarded(i),
            TabMenuReq::CloseLeft(i) => {
                for j in (0..i.min(n)).rev() {
                    self.close_tab_guarded(j);
                }
            }
            TabMenuReq::CloseRight(i) => {
                for j in ((i + 1)..n).rev() {
                    self.close_tab_guarded(j);
                }
            }
            TabMenuReq::CloseAll => {
                for j in (0..n).rev() {
                    self.close_tab_guarded(j);
                }
            }
            TabMenuReq::Reveal(i) => {
                if let Some(path) = self.editors.path_of(i) {
                    if let Err(e) = nexa_fs::shell::reveal_in_file_manager(&path) {
                        self.sess.status = tf(Msg::StRevealFailed, &[&e.to_string()]);
                    }
                }
            }
            TabMenuReq::CopyName(i) | TabMenuReq::CopyPath(i) => {
                if let Some(path) = self.editors.path_of(i) {
                    let full = matches!(req, TabMenuReq::CopyPath(_));
                    self.copy_path_text(&path, full);
                }
            }
            TabMenuReq::KeepOpen(i) => {
                self.editors.promote_tab(i);
            }
            TabMenuReq::RevealProject(i) => {
                if let Some(path) = self.editors.path_of(i) {
                    self.reveal_in_project(&path);
                }
            }
            TabMenuReq::RevealObject(i) => self.tab_reveal_object(i),
        }
    }

    /// 편집기 편집 명령 — 편집기 포커스일 때만 · 바뀌면 찾기 표시 갱신 + 상태줄 선택 수.
    fn editor_cmd(&mut self, cmd: EditCommand) {
        if self.focus != Focus::Editor {
            return;
        }
        if self.ed_mut().edit_command(cmd) {
            let n = self.editors.selection_count();
            if n > 1 {
                self.sess.status = tf(Msg::StSelections, &[&n.to_string()]);
            }
        }
    }

    pub(crate) fn build_menus() -> Vec<MenuDef> {
        Self::build_menus_with(
            &[],
            &[],
            false,
            false,
            Vec::new(),
            (Vec::new(), Vec::new()),
            false,
        )
    }

    /// 메뉴 정의 — File 메뉴 아래쪽에 최근 파일(최대 8 · Eclipse/DBeaver 관례).
    /// `blocked` = 지금 탭의 세션이 작업 중(docs/52 §3 통제) — Run 메뉴의 실행 계열은 비활성으로(툴바와 같은 판정 · 09-19).
    pub(crate) fn build_menus_with(
        recent: &[PathBuf],
        tabs: &[(u64, String, bool, bool)],
        demo_ready: bool,
        blocked: bool,
        project: Vec<MenuEntry>,
        view_subs: (Vec<MenuEntry>, Vec<MenuEntry>),
        word_wrap: bool,
    ) -> Vec<MenuDef> {
        let (theme_entries, lang_entries) = view_subs;
        let item = |id: &str, m: Msg| MenuEntry::Item(ComboItem::new(id, t(m)));
        // ★ 자동 줄 바꿈(사용자 11-10) = 켜져 있으면 ✓ 접두(테마·언어 하위 메뉴와 같은 관례 · 토글 때 `rebuild_menus`).
        let word_wrap_item = MenuEntry::Item(ComboItem::new(
            "view.word_wrap",
            format!(
                "{}{}",
                if word_wrap { "✓ " } else { "" },
                t(Msg::MnWordWrap)
            ),
        ));
        let gated = |id: &str, m: Msg| {
            if blocked {
                MenuEntry::Disabled(ComboItem::new(id, t(m)))
            } else {
                MenuEntry::Item(ComboItem::new(id, t(m)))
            }
        };
        let mut file = vec![
            item("file.new", Msg::MnNew),
            item("file.open", Msg::MnOpen),
            item("file.save", Msg::MnSave),
            item("file.save_as", Msg::MnSaveAs),
            MenuEntry::Separator,
            item("file.run_file", Msg::MnRunFile),
            MenuEntry::Separator,
            item("file.close_tab", Msg::MnCloseTab),
            MenuEntry::Separator,
            item("conn.export", Msg::MnProfilesExport),
            item("conn.import", Msg::MnProfilesImport),
        ];
        if !recent.is_empty() {
            file.push(MenuEntry::Separator);
            for (i, p) in recent.iter().take(8).enumerate() {
                let name = p
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let label = format!("{}  {}", name, nexa_fs::path::display(p));
                file.push(MenuEntry::Item(ComboItem::new(
                    format!("file.recent:{i}"),
                    label,
                )));
            }
        }
        file.push(MenuEntry::Separator);
        file.push(item("file.exit", Msg::MnExit));
        vec![
            MenuDef::new(t(Msg::MnFile), file),
            MenuDef::new(t(Msg::MnProject), project),
            // ★ Edit 메뉴 = 그룹(하위 메뉴 · 사용자 09-22 "1레벨로 너무 길다 — Sublime/VS Code/IntelliJ 참고"):
            //   Sublime의 Edit(Line ▸ · Comment ▸ · Convert Case ▸) + Selection 메뉴 + Find 메뉴를 한 메뉴 안 그룹으로 접었다 ·
            //   자주 쓰는 Undo/Redo · Cut/Copy/Paste · Select All · Toggle Comment · Go to Line · Preferences는 1레벨 유지
            //   (VS Code Edit 메뉴와 같은 자리) · 설정 = 맨 아래(IntelliJ/Sublime Preferences 자리).
            MenuDef::new(
                t(Msg::MnEdit),
                vec![
                    item("edit.undo", Msg::MnUndo),
                    item("edit.redo", Msg::MnRedo),
                    // Sublime Edit ▸ Undo Selection ▸ Soft Undo / Soft Redo.
                    MenuEntry::sub(
                        t(Msg::MnGrpUndoSelection),
                        vec![
                            item("edit.soft_undo", Msg::MnSoftUndo),
                            item("edit.soft_redo", Msg::MnSoftRedo),
                        ],
                    ),
                    MenuEntry::Separator,
                    item("edit.cut", Msg::MnCut),
                    item("edit.copy", Msg::MnCopy),
                    item("edit.paste", Msg::MnPaste),
                    MenuEntry::Separator,
                    item("edit.select_all", Msg::MnSelectAll),
                    MenuEntry::sub(
                        t(Msg::MnGrpSelection),
                        vec![
                            item("edit.expand_selection", Msg::MnExpandSelection),
                            item("edit.skip_occurrence", Msg::MnSkipOccurrence),
                            item("edit.select_all_occurrences", Msg::MnSelectAllOccurrences),
                            MenuEntry::Separator,
                            item("edit.select_line", Msg::MnSelectLine),
                            item("edit.split_lines", Msg::MnSplitLines),
                            item("edit.add_caret_up", Msg::MnAddCaretUp),
                            item("edit.add_caret_down", Msg::MnAddCaretDown),
                            MenuEntry::Separator,
                            item("edit.expand_brackets", Msg::MnExpandBrackets),
                        ],
                    ),
                    MenuEntry::sub(
                        t(Msg::MnGrpBrackets),
                        vec![
                            item("edit.complete", Msg::MnComplete),
                            item("goto.symbol", Msg::MnGotoSymbol),
                            MenuEntry::Separator,
                            item("edit.goto_bracket", Msg::MnGotoBracket),
                            item("edit.bracket_prev", Msg::MnBracketPrev),
                            item("edit.bracket_next", Msg::MnBracketNext),
                            item("edit.bracket_parent", Msg::MnBracketParent),
                            item("edit.bracket_child", Msg::MnBracketChild),
                        ],
                    ),
                    MenuEntry::sub(
                        t(Msg::MnGrpLine),
                        vec![
                            item("edit.indent", Msg::MnIndent),
                            item("edit.unindent", Msg::MnUnindent),
                            MenuEntry::Separator,
                            item("edit.swap_line_up", Msg::MnSwapLineUp),
                            item("edit.swap_line_down", Msg::MnSwapLineDown),
                            MenuEntry::Separator,
                            item("edit.duplicate_line", Msg::MnDuplicateLine),
                            item("edit.delete_line", Msg::MnDeleteLine),
                            item("edit.join_lines", Msg::MnJoinLines),
                        ],
                    ),
                    MenuEntry::sub(
                        t(Msg::MnGrpConvertCase),
                        vec![
                            item("edit.upper_case", Msg::MnUpperCase),
                            item("edit.lower_case", Msg::MnLowerCase),
                        ],
                    ),
                    item("edit.insert_sequence", Msg::MnInsertSequence),
                    MenuEntry::sub(
                        t(nsql_i18n::area::EditNowMsg::MnInsertNow.msg()),
                        vec![
                            item(
                                "edit.insert_now_date",
                                nsql_i18n::area::EditNowMsg::MnDate.msg(),
                            ),
                            item(
                                "edit.insert_now_time",
                                nsql_i18n::area::EditNowMsg::MnTime.msg(),
                            ),
                            item(
                                "edit.insert_now_datetime",
                                nsql_i18n::area::EditNowMsg::MnDateTime.msg(),
                            ),
                            item(
                                "edit.insert_now_ts",
                                nsql_i18n::area::EditNowMsg::MnTs.msg(),
                            ),
                        ],
                    ),
                    item("edit.toggle_comment", Msg::MnToggleComment),
                    item("edit.toggle_block_comment", Msg::MnToggleBlockComment),
                    MenuEntry::Separator,
                    item("edit.format", Msg::MnFormatSql),
                    item("edit.format_with", Msg::MnFormatWith),
                    item("edit.format_preview", Msg::MnFormatPreview),
                    item("edit.format_preset", Msg::MnFormatPreset),
                    MenuEntry::Separator,
                    // 인텔리센스 캐시 새로 고침(79 §4 · 현재 스키마 · 이 서버 · 전 서버).
                    item("intel.refresh", Msg::MnIntelRefresh),
                    item("intel.refresh_server", Msg::MnIntelRefreshServer),
                    item("intel.refresh_all", Msg::MnIntelRefreshAll),
                    MenuEntry::Separator,
                    // 북마크(docs/69 §6-1).
                    MenuEntry::sub(
                        t(Msg::MnBookmarks),
                        vec![
                            item("bookmark.toggle", Msg::MnBmToggle),
                            item("bookmark.next", Msg::MnBmNext),
                            item("bookmark.prev", Msg::MnBmPrev),
                            MenuEntry::Separator,
                            item("bookmark.select_all", Msg::MnBmSelectAll),
                            item("bookmark.label", Msg::MnBmLabel),
                            item("bookmark.clear_doc", Msg::MnBmClearDoc),
                            MenuEntry::Separator,
                            item("view.bookmarks", Msg::MnBookmarksPanel),
                        ],
                    ),
                    MenuEntry::sub(
                        t(Msg::MnGrpFind),
                        vec![
                            item("edit.find", Msg::MnFind),
                            item("edit.replace", Msg::MnReplace),
                            MenuEntry::Separator,
                            item("edit.find_next", Msg::MnFindNext),
                            item("edit.find_prev", Msg::MnFindPrev),
                        ],
                    ),
                    item("edit.goto_line", Msg::MnGotoLine),
                    MenuEntry::Separator,
                    MenuEntry::sub(
                        t(Msg::MnGrpLineEndings),
                        vec![
                            item("eol.crlf", Msg::MnEolCrlf),
                            item("eol.lf", Msg::MnEolLf),
                            item("eol.cr", Msg::MnEolCr),
                        ],
                    ),
                    MenuEntry::Separator,
                    item("edit.prefs", Msg::MnPreferences),
                ],
            ),
            MenuDef::new(
                t(Msg::MnView),
                vec![
                    item("view.palette", Msg::MnCommandPalette),
                    item("view.goto_anything", Msg::MnGotoAnything),
                    item("view.explorer", Msg::MnExplorer),
                    item("view.object_details", Msg::MnObjectDetails),
                    item("view.output", Msg::MnOutput),
                    item("view.search", Msg::MnSearchPanel),
                    item("view.find_objects", Msg::MnFindObjects),
                    item("view.project", Msg::MnProjectPanel),
                    item("view.log", Msg::MnLogWindow),
                    item("view.txlog", Msg::MnTxLogWindow),
                    item("view.sessions", Msg::MnSessManager),
                    item("view.memory", Msg::MnMemoryWindow),
                    item("view.variables", Msg::MnVariables),
                    item("view.drivers", Msg::MnDrivers),
                    item("vars.show", Msg::MnShowVariables),
                    item("vars.script", Msg::MnVariablesScript),
                    word_wrap_item,
                    item("view.on_top", Msg::MnAlwaysOnTop),
                    item("view.toolbar_reset", Msg::MnResetToolbar),
                    item("view.layout_reset", Msg::MnResetLayout),
                    MenuEntry::Separator,
                    item("view.colors", Msg::MnColors),
                    item("view.keys", Msg::MnKeys),
                    // ★ 환경 설정은 Edit에도 있지만 View에서도(사용자 11-10 "팔레트에서 설정창을 열 수 있도록 View 메뉴 추가") — 같은 id
                    //   `edit.prefs`(팔레트 "Edit: Preferences" 한 줄 · 단축키 Ctrl+,).
                    item("edit.prefs", Msg::MnPreferences),
                    // ★ 테마·언어 = 하위 메뉴에서 고르기(현재 값 ✓ · 사용자 10-06) — 순환 명령 `view.theme`/`view.lang`은 키맵·팔레트용으로 남긴다.
                    MenuEntry::sub(t(Msg::MnThemeMenu), theme_entries),
                    MenuEntry::sub(t(Msg::MnLanguageMenu), lang_entries),
                ],
            ),
            MenuDef::new(
                t(Msg::MnRun),
                vec![
                    gated("run.statement", Msg::MnRunStatement),
                    gated("run.statement_new_tab", Msg::MnRunStatementNewTab),
                    gated("run.all", Msg::MnRunAll),
                    gated("run.explain", Msg::MnExplain),
                    gated("run.explain_analyze", Msg::MnExplainAnalyze),
                    MenuEntry::Separator,
                    gated("run.commit", Msg::MnCommit),
                    gated("run.rollback", Msg::MnRollback),
                    MenuEntry::Separator,
                    item("conn.toggle", Msg::MnConnect),
                    item("conn.disconnect", Msg::MnDisconnect),
                    item("session.info", Msg::MnSessInfo),
                    MenuEntry::Separator,
                    // ★ 127 §2-1 ③: 메뉴에서 파일 → 새 표(현재 세션 · 기본 스키마).
                    gated("run.import", Msg::MnImportDataMenu),
                ],
            ),
            // ★ 탭 메뉴(Golden Tabs · 사용자 09-16): 열린 탭 순서대로 · 활성 탭은 ✓ · 고르면 전환.
            MenuDef::new(t(Msg::MnTabs), {
                let mut v: Vec<MenuEntry> = tabs
                    .iter()
                    .map(|(id, title, active, dirty)| {
                        let mut ci = ComboItem::new(format!("tab:{id}"), title.clone());
                        if *active {
                            ci.icon = Some("✓".into());
                        }
                        // ★ 미저장 탭 = 강조색(사용자 09-26 "저장되지 않은 탭의 메뉴 색을 더 강조").
                        if *dirty {
                            MenuEntry::Emph(ci)
                        } else {
                            MenuEntry::Item(ci)
                        }
                    })
                    .collect();
                // 탭 찾기(Goto Anything · T-96 추천안 A).
                v.push(MenuEntry::Separator);
                v.push(item("tab.find", Msg::MnFindTab));
                v
            }),
            MenuDef::new(
                t(Msg::MnHelp),
                vec![
                    // 샘플 데이터(사용자 09-17): 이미 있으면 비활성.
                    if demo_ready {
                        MenuEntry::Disabled(ComboItem::new("help.demo", t(Msg::MnDemoCreate)))
                    } else {
                        item("help.demo", Msg::MnDemoCreate)
                    },
                    MenuEntry::Separator,
                    item("help.license", Msg::MnLicense),
                    item("help.about", Msg::MnAbout),
                ],
            ),
        ]
    }

    /// 탭 목록이 바뀌었으면(열기·닫기·이름·활성) 메뉴를 다시 만든다 — 드롭다운이 열려 있는 동안은 미룬다.
    pub(crate) fn sync_tabs_menu(&mut self) {
        if self.menubar.is_open() {
            return;
        }
        let tabs = self.editors.tab_list_dirty();
        let sig = tabs
            .iter()
            .map(|(id, t, a, d)| format!("{id}:{t}:{a}:{d}"))
            .collect::<Vec<_>>()
            .join("|");
        if sig != self.tabs_menu_sig {
            self.tabs_menu_sig = sig;
            let recent = self.recent_files();
            self.menubar.set_menus(App::build_menus_with(
                &recent,
                &tabs,
                self.demo_ready,
                self.gate_shown.unwrap_or(false),
                self.project_menu_entries(),
                (self.theme_menu_entries(), self.lang_menu_entries()),
                self.settings.flag("editor.word_wrap"),
            ));
        }
    }

    /// 복사·잘라내기·붙여넣기·전체 선택 — 포커스 텍스트박스 ↔ OS 클립보드([`clipboard`]). 실패는 상태줄에.
    /// 팔레트 입력란의 편집 명령(키맵 `edit.*` → 입력란) · 다른 명령이면 false.
    fn palette_edit_command(&mut self, id: &str) -> bool {
        let mut inv = Invalidations::default();
        let ev = match id {
            "edit.select_all" => InputEvent::SelectAll,
            "edit.undo" => InputEvent::Undo,
            "edit.redo" => InputEvent::Redo,
            "edit.copy" | "edit.cut" | "edit.paste" => {
                let act = match id {
                    "edit.copy" => EditCtxAction::Copy,
                    "edit.cut" => EditCtxAction::Cut,
                    _ => EditCtxAction::Paste,
                };
                self.palette.clip(act, &mut inv);
                self.redraw();
                return true;
            }
            _ => return false,
        };
        let _ = self.palette.on_event(&ev, &mut inv);
        self.redraw();
        true
    }

    pub(crate) fn clip_action(&mut self, act: EditCtxAction) {
        let mut inv = Invalidations::default();
        let mut failed = false;
        // ★ 잘라내기·붙여넣기 = 본문이 완성 팝업 밑에서 바뀐다 → 후보의 바꿀 구간이 묵으므로 닫는다(T-579 · 되돌리기와 같은 이유).
        if matches!(act, EditCtxAction::Cut | EditCtxAction::Paste) && self.intel.is_open() {
            self.intel.close();
        }
        match act {
            // ★ 값 목록 팝업(T-181 후속)의 검색 상자가 떠 있으면 클립보드 동작은 그 상자에(그리드 셀 복사/붙여넣기보다 먼저 ·
            //   사용자 10-06 "필터 입력란 Ctrl+V 미동작") · 글이 바뀌면 바로 다시 거른다.
            EditCtxAction::Copy | EditCtxAction::Cut | EditCtxAction::Paste
                if self.focus == Focus::Grid && self.grid.text_input_active() =>
            {
                match act {
                    EditCtxAction::Copy => {
                        if let Some(t) = self
                            .grid
                            .text_input_textbox()
                            .and_then(|tb| tb.copy_selection())
                        {
                            failed = !clipboard::write_text(&t);
                        }
                    }
                    EditCtxAction::Cut => {
                        if let Some(t) = self
                            .grid
                            .text_input_textbox()
                            .and_then(|tb| tb.copy_selection())
                        {
                            if clipboard::write_text(&t) {
                                if let Some(tb) = self.grid.text_input_textbox() {
                                    tb.cut_selection(&mut inv);
                                }
                            } else {
                                failed = true;
                            }
                        }
                    }
                    _ => match clipboard::read_text() {
                        Some(text) => {
                            if let Some(tb) = self.grid.text_input_textbox() {
                                tb.paste(&text, &mut inv);
                            }
                        }
                        None => failed = true,
                    },
                }
                self.grid.text_input_query_changed();
                self.redraw();
            }
            // ★ 셀 편집 중 = 클립보드 동작은 편집 상자에 한정(사용자 09-26 ⌘X/⌘A 지적).
            EditCtxAction::Copy if self.focus == Focus::Grid && self.grid.editing_cell() => {
                if let Some(t) = self.grid.live_copy() {
                    failed = !clipboard::write_text(&t);
                }
            }
            EditCtxAction::Cut if self.focus == Focus::Grid && self.grid.editing_cell() => {
                // 셀 편집도 같은 순서 — 클립보드가 받아 준 뒤에만 지운다(09-26).
                if let Some(t) = self.grid.live_copy() {
                    if clipboard::write_text(&t) {
                        self.grid.live_cut();
                    } else {
                        failed = true;
                    }
                }
            }
            EditCtxAction::Paste if self.focus == Focus::Grid && self.grid.editing_cell() => {
                match clipboard::read_text() {
                    Some(text) => self.grid.live_paste(&text),
                    None => failed = true,
                }
            }
            EditCtxAction::Copy if self.focus == Focus::Grid => {
                if let Some((text, n)) = self.grid.copy_selection(grid::CopyKind::Tsv) {
                    failed = !clipboard::write_text(&text);
                    if !failed {
                        self.sess.status = tf(Msg::StCopied, &[&n.to_string()]);
                    }
                }
            }
            // ★ 큰 선택 복사/잘라내기 확인(사용자 09-22 · docs/72 §2): 문자열을 만들기 전에 바이트 수로 판정 — 첫 누름은 안내,
            //   3초 안에 같은 동작 = 실행(거대 편집 확인과 같은 꼴).
            EditCtxAction::Copy | EditCtxAction::Cut
                if self.focus == Focus::Editor && self.copy_confirm_pending() => {}
            EditCtxAction::Copy => {
                let mut sel = self.focused_textbox().and_then(|tb| tb.copy_selection());
                // ★ AI 대본에서 드래그로 고른 줄(작성 상자 선택이 없을 때 · 사용자 11-11).
                if sel.is_none() && (self.ai_view_active() || self.ai.side_focus) {
                    sel = self.ai_view.selection_text();
                }
                // ★ 찾기 막대에 포커스가 있는데 그 상자에 선택이 없으면 **편집기의 선택**을 복사한다(사용자 11-23 — Enter/F3으로
                //   일치를 고르면 편집기에 선택이 보이지만 포커스는 찾기 막대에 남아 Ctrl+C가 조용히 아무것도 하지 않았다).
                if sel.is_none() && self.focus == Focus::Find {
                    let ed = self.editors.cur_mut();
                    let was = ed.is_focused();
                    ed.set_focused(true);
                    sel = ed.copy_selection();
                    ed.set_focused(was);
                }
                if std::env::var_os("NSQL_TRACE_CLIP").is_some() {
                    eprintln!(
                        "[clip] copy: focus={:?} selection={}",
                        self.focus,
                        sel.as_ref()
                            .map_or("None".into(), |t| format!("{} bytes", t.len()))
                    );
                }
                if let Some(text) = sel {
                    let want = self.settings.flag("editor.copy_rich");
                    failed = !self.clip_write_editor_text(&text, want);
                }
            }
            EditCtxAction::Cut => {
                // ★ 클립보드에 **올라간 것을 확인한 뒤에만** 지운다(사용자 09-26 Linux — 클립보드 도구가 없는 환경에서
                //   종전에는 글자가 먼저 사라지고 클립보드는 비어 있었다: 어디에도 없는 상태 · 데이터 보호 불변식 61 §1-7).
                //   ★ T-60(a)(11-04 · D-446): 설정 `editor.cut_rich`면 복사와 같은 서식(HTML)도 함께 올린다.
                if let Some(text) = self.focused_textbox().and_then(|tb| tb.copy_selection()) {
                    let want = self.settings.flag("editor.cut_rich");
                    if self.clip_write_editor_text(&text, want) {
                        if let Some(tb) = self.focused_textbox() {
                            tb.cut_selection(&mut inv);
                        }
                    } else {
                        failed = true;
                    }
                }
            }
            // ★ 그리드 붙여넣기(docs/87 §6): 앵커 셀부터 행렬 · 아래로 부족하면 행 자동 추가.
            EditCtxAction::Paste if self.focus == Focus::Grid && !self.grid.editing_cell() => {
                match clipboard::read_text() {
                    Some(text) => {
                        self.grid.paste_text(&text);
                        self.after_grid_event();
                    }
                    None => failed = true,
                }
            }
            EditCtxAction::Paste => match clipboard::read_text() {
                Some(text) => {
                    // ★ AI 작성 상자의 긴 글은 본문 대신 첨부 칩(설정 `ai.paste_chip_chars` · 110 §14-4 · 11-11).
                    if !self.ai_paste_as_chip(&text) {
                        if let Some(tb) = self.focused_textbox() {
                            tb.paste(&text, &mut inv);
                        }
                    }
                }
                // ★ 글이 없으면 AI 작성 상자에 한해 클립보드 이미지를 첨부(Ctrl+V · 사용자 11-11).
                None => {
                    if !self.ai_paste_image() {
                        failed = true;
                    }
                }
            },
            // 플러그인 메뉴 기여(우클릭 서브메뉴 항목) → 명령 id 그대로 메뉴 경로로(09-17 · extensions).
            EditCtxAction::Custom(id) => self.menu_action(&id),
        }
        if failed {
            self.sess.status = t(Msg::ErrClipboard).into();
        }
        self.redraw();
    }

    /// 큰 선택 복사/잘라내기 확인이 필요한가 — `editor.copy_confirm_mb`(0 = 안 물음) 이상이면 첫 누름은 안내(3초 무장) · 무장 중 되풀이 = 통과.
    fn copy_confirm_pending(&mut self) -> bool {
        let limit = (self.settings.int("editor.copy_confirm_mb").max(0) as usize) << 20;
        if limit == 0 {
            return false;
        }
        let bytes = self.ed_mut().selected_bytes();
        if bytes < limit {
            return false;
        }
        let now = Instant::now();
        if self.copy_armed_until.is_some_and(|t| now <= t) {
            self.copy_armed_until = None;
            return false;
        }
        self.copy_armed_until = Some(now + Duration::from_secs(3));
        self.sess.status = tf(Msg::StCopyConfirm, &[&nsql_core::fmt_bytes(bytes as u64)]);
        true
    }

    /// ★ 풀다운 메뉴의 단축키 글(사용자 10-07 "단축키가 있는 메뉴는 표시"): 키맵의 모든 명령에 대해 `MenuBar::set_shortcut`(없으면 지움).
    /// 메뉴 항목 id = 명령 id이므로 표만 맞추면 된다 · 시작 때 + 키맵이 바뀔 때(프리셋·개별 키) 다시.
    pub(crate) fn sync_menu_shortcuts(&mut self) {
        for c in keymap::COMMANDS {
            let text = self.keymap.display_of(c.id);
            self.menubar.set_shortcut(c.id, &text);
        }
        // ★ 동적(확장) 명령도(149차 V1 결함 C · 협업): 정적 표에서 뺀 `edit.insert_sequence`처럼 메뉴에 있는 확장 명령의 단축키 글 — `apply_extensions`가
        //   동적 키맵을 조립한 뒤 다시 부른다(기동 순서 = sync → apply_extensions라 처음 호출 때는 동적 표가 비어 있다).
        for (id, _, _, _) in keymap::dynamic_commands() {
            let text = self.keymap.display_of(id);
            self.menubar.set_shortcut(id, &text);
        }
    }

    /// 명령 팔레트의 항목 전부(메뉴: 항목 · 구문 · 확장 …) — 명령 팔레트와 Goto Anything `>`가 같이 쓴다(10-07).
    /// (id, 표시 라벨 = 현재 언어, 숨은 검색 키 = **모든 언어**의 `메뉴: 항목` · 사용자 10-13 "영어 이름·기능명으로도 · 영어 화면에서 한글로도").
    /// i18n 표는 정적(바이너리 안)이라 추가 적재 없음 · 명령 ≈ 120개 × 언어 수 = 수십 KB.
    /// 보기 토글 항목의 **지금 상태**(팔레트 "보이기/숨기기" 라벨용) — `commands::PALETTE`의 `Toggle` 행과 짝.
    /// 팔레트의 토글·스위치 명령이면 지금 상태(켜짐/열림) — 아니면 None(AI 도구 `run_command`가 상태를 먼저 본다 · 11-12).
    pub(crate) fn ai_toggle_state(&self, id: &str) -> Option<bool> {
        let toggle = crate::app::commands::PALETTE.iter().any(|c| {
            c.id == id
                && matches!(
                    c.kind,
                    crate::app::commands::PalKind::Toggle | crate::app::commands::PalKind::Switch
                )
        });
        toggle.then(|| self.view_toggle_state(id))
    }

    /// 이미 열린 도구 창을 앞으로(토글 명령을 다시 누르지 않고).
    pub(crate) fn ai_raise_window(&self, id: &str) {
        let w = match id {
            "view.variables" => self.vars_win.window(),
            "view.log" => self.log_win.window(),
            _ => None,
        };
        if let Some(w) = w {
            winfocus::focus(w);
        }
    }

    fn view_toggle_state(&self, id: &str) -> bool {
        match id {
            "view.explorer" => self.explorer.is_visible(),
            "view.minimap" => self.settings.flag("editor.minimap"),
            "view.word_wrap" => self.settings.flag("editor.word_wrap"),
            "view.object_details" => self.settings.flag("explorer.details"),
            "view.output" => self.panel.output_index().is_some(),
            "view.search" => self.search.is_visible(),
            "view.project" => self.project_panel.is_visible(),
            "view.bookmarks" => self.bm_panel.is_visible(),
            "view.outline" => self.outline_panel.is_visible(),
            "view.ai" => {
                self.ai_panel.is_visible() && self.ai.panel_tab == crate::ai::Provider::Claude
            }
            "view.ai_codex" => {
                self.ai_panel.is_visible() && self.ai.panel_tab == crate::ai::Provider::Codex
            }
            "ai.enabled" => self.settings.flag("ai.enabled"),
            "ai.side" => self.ai_side_on(),
            "ai.detail" => self.settings.get("ai.verbosity") == Some("detail"),
            "view.log" => self.log_win.is_open(),
            "view.txlog" => self.txlog_win.is_open(),
            "view.sessions" => self.sessions_win.is_open(),
            "view.memory" => self.mem_win.is_open(),
            "view.find_objects" => self.findobj_win.is_open(),
            "view.variables" => self.vars_win.is_open(),
            "view.on_top" => self.settings.flag("window.always_on_top"),
            _ => false,
        }
    }

    pub(crate) fn palette_commands(&self) -> Vec<(String, String, String)> {
        let mut cmds: Vec<(String, String, String)> = Vec::new();
        let m = |id: &str, menu: Msg, item: Msg| {
            let key = nsql_i18n::Lang::ALL
                .iter()
                .map(|&lang| {
                    format!(
                        "{}: {}",
                        nsql_i18n::tr(lang, menu),
                        nsql_i18n::tr(lang, item)
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            (id.to_string(), format!("{}: {}", t(menu), t(item)), key)
        };
        // ★ T-14 1단계(10-29): 정적 항목은 `commands::PALETTE` 표 한 곳 — 종류별로 조건·라벨만 여기서 정한다.
        // ★ 보기 메뉴의 켜고 끄는 항목은 **지금 상태 기준 한 줄**(사용자 09-27 "켜져 있으면 숨기기, 꺼져 있으면 보이기 —
        //   2줄씩 보이지 않게"): 팔레트를 여는 순간 상태를 읽어 라벨만 정한다(평소 비용 0 · 열 때 한 번).
        let tv = |id: &str, item: Msg, on: bool, verbs: (Msg, Msg)| {
            let label = t(item).to_string();
            let (hide, show) = verbs;
            let verb_msg = if on { hide } else { show };
            let verb = tf(verb_msg, &[&label]);
            // 숨은 검색 키 = 모든 언어의 "보기: 보이기/숨기기 항목"(둘 다 = 상태와 무관하게 이름으로 찾히게).
            let key = nsql_i18n::Lang::ALL
                .iter()
                .map(|&lang| {
                    let item_l = nsql_i18n::tr(lang, item);
                    format!(
                        "{}: {} {}",
                        nsql_i18n::tr(lang, Msg::MnView),
                        nsql_i18n::tr(lang, hide).replace("{0}", item_l),
                        nsql_i18n::tr(lang, show).replace("{0}", item_l)
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            (id.to_string(), format!("{}: {}", t(Msg::MnView), verb), key)
        };
        // Extension Manager(Sublime "Package Control: …" 표기 · docs/50 §10) — 관리자 상태에 맞는 명령만(사용자 09-19):
        // 꺼짐 = "켜기" 하나 · 켜짐 = "끄기" + 나머지(두 번째 "켜기"는 없다).
        let ext_on = self.settings.flag("extensions.enabled");
        for c in crate::app::commands::PALETTE {
            match c.kind {
                crate::app::commands::PalKind::Plain => cmds.push(m(c.id, c.menu, c.item)),
                crate::app::commands::PalKind::Toggle => cmds.push(tv(
                    c.id,
                    c.item,
                    self.view_toggle_state(c.id),
                    (Msg::PalHide, Msg::PalShow),
                )),
                crate::app::commands::PalKind::Switch => cmds.push(tv(
                    c.id,
                    c.item,
                    self.view_toggle_state(c.id),
                    (Msg::PalTurnOff, Msg::PalTurnOn),
                )),
                crate::app::commands::PalKind::ExtOn if ext_on => {
                    cmds.push(m(c.id, c.menu, c.item))
                }
                crate::app::commands::PalKind::ExtOff if !ext_on => {
                    cmds.push(m(c.id, c.menu, c.item))
                }
                crate::app::commands::PalKind::ExtDynamic if ext_on => {
                    // ★ 확장 명령(146차 · docs/75 §9 ②): 라벨 = "<확장 이름>: <명령>" · 검색 키 = 라벨(두 언어는 메타가 준 것뿐).
                    let off = self.ext_disabled();
                    for (_, ext_name, c) in self.extensions.commands_all(&off) {
                        // 메타 라벨이 이미 "<이름>: …" 꼴이면 그대로(SDK 샘플 관례) · 아니면 확장 이름을 앞에.
                        let text = c.label.text();
                        let label = if text.contains(':') {
                            text
                        } else {
                            format!("{ext_name}: {text}")
                        };
                        cmds.push((c.id, label.clone(), label.to_lowercase()));
                    }
                }
                _ => {}
            }
        }
        for name in self.syntax.names() {
            let key = nsql_i18n::Lang::ALL
                .iter()
                .map(|&lang| format!("{}: {name}", nsql_i18n::tr(lang, Msg::PalSetSyntax)))
                .collect::<Vec<_>>()
                .join(" ");
            cmds.push((
                format!("syntax.set:{name}"),
                format!("{}: {name}", t(Msg::PalSetSyntax)),
                key,
            ));
        }
        cmds
    }

    /// 명령 팔레트 열기(prefill = 초기 질의 · 예 "Set Syntax: ").
    pub(crate) fn open_palette(&mut self, prefill: &str) {
        let cmds = self.palette_commands();
        self.palette.set_commands_keyed(cmds);
        self.palette.open(prefill);
        self.ime_refresh();
        self.redraw();
    }

    /// 접속 창 열기(메인 창 위 가운데) — 이미 열려 있으면 앞으로.
    /// 우클릭 편집 메뉴(nexa-ctl 내장)의 아이콘·단축키 + 그리드 메뉴 단축키 — 부팅·키맵 변경 때(사용자 09-15 "기본 기능에도 이미지").
    pub(crate) fn apply_menu_decor(&mut self) {
        // 단축키가 바뀌면 툴바 툴팁의 표기도 맞춘다 · 찾기 막대류 툴팁이 읽는 표시 표도(T-508).
        self.sync_toolbar_tips();
        self.keymap.publish_shown();
        nexa_ctl::controls::set_edit_menu_decor(nexa_ctl::controls::EditMenuDecor {
            icons: [
                Some(toolicons::mi_copy()),
                Some(toolicons::mi_cut()),
                Some(toolicons::mi_paste()),
                Some(toolicons::mi_select_all()),
            ],
            shortcuts: [
                self.keymap.display_of("edit.copy"),
                self.keymap.display_of("edit.cut"),
                self.keymap.display_of("edit.paste"),
                self.keymap.display_of("edit.select_all"),
            ],
        });
        let (sc_copy, sc_all) = (
            self.keymap.display_of("edit.copy"),
            self.keymap.display_of("edit.select_all"),
        );
        self.all_grids()
            .for_each(|g| g.set_shortcuts(sc_copy.clone(), sc_all.clone()));
    }

    /// 메뉴바를 현재 상태(최근 파일 · 탭 · 데모 준비 여부)로 다시 만든다.
    pub(crate) fn rebuild_menus(&mut self) {
        self.menubar
            .set_max_label_width(self.settings.int("ui.menu_max_width") as i32);
        let tabs = self.editors.tab_list_dirty();
        self.menubar.set_menus(App::build_menus_with(
            &self.recent_files(),
            &tabs,
            self.demo_ready,
            self.gate_shown.unwrap_or(false),
            self.project_menu_entries(),
            (self.theme_menu_entries(), self.lang_menu_entries()),
            self.settings.flag("editor.word_wrap"),
        ));
    }

    /// 열린 팝업 메뉴의 비트 집합(배타 규칙의 입력 · 09-22): 1 풀다운 · 2 편집기 탭 메뉴 · 4 편집기 본문 편집 메뉴 · 8 상태줄/툴바 팝업 ·
    /// 16 오브젝트 탐색기 · 32 결과 그리드 · 64 결과 탭 줄 · 128 북마크 · 256 프로젝트 · ★ 512 git 덩어리 diff 팝업(11-10) · 1024 완성 ·
    /// 2048 객체 상세 · 4096 Ctrl 링크 ·
    /// 8192 diff · ★ 입력창 팝업(10-13 "입력창의 우클릭은 반영이 안 됨") = 16384 그리드 입력(행수·조건 바·셀 편집기·값 고르기) ·
    /// 32768 아웃라인 필터 · 65536 확장 검색 · 131072 파일 검색 · 262144 찾기 바 · 524288 AI 패널(선택 팝업·우클릭 · 종전 131072와 겹쳐 파일 검색과 함께 닫히던 충돌 수정 11-11). 팔레트·툴팁·하위 메뉴(같은 메뉴 안)는 메뉴가 아니다.
    pub(crate) fn open_menus(&self) -> u32 {
        let mut m = 0;
        if self.menubar.is_open() {
            m |= 1;
        }
        if self.editors.tab_menu_open() {
            m |= 2;
        }
        if self.editors.edit_menu_open() {
            m |= 4;
        }
        if self.status_menu.is_open() {
            m |= 8;
        }
        if self.explorer.menu_open() {
            m |= 16;
        }
        if self.intel.is_open() {
            m |= 1024;
        }
        if self.grid.menu_open() {
            m |= 32;
        }
        if self.panel.menu_open() {
            m |= 64;
        }
        if self.bm_panel.menu_open() {
            m |= 128;
        }
        if self.project_panel.menu_open() {
            m |= 256;
        }
        if self.objdetail.menu_open() {
            m |= 2048;
        }
        if self.githunk.is_open() {
            m |= 512;
        }
        if self.objlink_menu.is_open() {
            m |= 4096;
        }
        if self.diff_view.popup_open() {
            m |= 8192;
        }
        if self.grid.popups_open() {
            m |= 16384;
        }
        if self.outline_panel.menu_open() {
            m |= 32768;
        }
        if self.ext_panel.menu_open() {
            m |= 65536;
        }
        if self.ai_panel.menu_open() {
            m |= 524_288;
        }
        if self.search.popup_open() {
            m |= 131_072;
        }
        if self.find.popup_open() {
            m |= 262_144;
        }
        m
    }

    /// ★ 우클릭 메뉴 배타 규칙(사용자 10-08 "각 영역의 우클릭 메뉴는 다른 영역의 우클릭·좌클릭·키 입력이 있으면 숨김"):
    /// 좌/우 MouseDown 좌표가 **안에** 든 열린 메뉴의 비트(하위 메뉴 포함 · 메뉴바·완성 팝업은 제 규칙이라 제외).
    pub(crate) fn menu_hit_bits(&self, p: nexa_ctl::geom::Point) -> u32 {
        let mut m = 0;
        if self.editors.tab_menu_open() && self.editors.tab_menu_bounds().contains(p) {
            m |= 2;
        }
        if self.editors.edit_menu_open() && self.editors.edit_menu_bounds().contains(p) {
            m |= 4;
        }
        if self.status_menu.is_open() && self.status_menu.bounds().contains(p) {
            m |= 8;
        }
        if self.explorer.menu_open() && self.explorer.menu_bounds().contains(p) {
            m |= 16;
        }
        if self.grid.menu_open() && self.grid.menu_bounds().contains(p) {
            m |= 32;
        }
        if self.panel.menu_open() && self.panel.menu_bounds().contains(p) {
            m |= 64;
        }
        if self.bm_panel.menu_open() && self.bm_panel.menu_bounds().contains(p) {
            m |= 128;
        }
        if self.project_panel.menu_open() && self.project_panel.menu_bounds().contains(p) {
            m |= 256;
        }
        if self.objdetail.menu_open() && self.objdetail.menu_bounds().contains(p) {
            m |= 2048;
        }
        if self.githunk.is_open() && self.githunk.bounds().contains(p) {
            m |= 512;
        }
        if self.objlink_menu.is_open() && self.objlink_menu.bounds().contains(p) {
            m |= 4096;
        }
        if self.diff_view.popup_open() && self.diff_view.popup_bounds().contains(p) {
            m |= 8192;
        }
        if self.grid.popups_open() && self.grid.popups_bounds().contains(p) {
            m |= 16384;
        }
        if self.outline_panel.menu_open() && self.outline_panel.menu_bounds().contains(p) {
            m |= 32768;
        }
        if self.ext_panel.menu_open() && self.ext_panel.menu_bounds().contains(p) {
            m |= 65536;
        }
        if self.ai_panel.menu_open() && self.ai_panel.menu_bounds().contains(p) {
            m |= 524_288;
        }
        if self.search.popup_open() && self.search.popup_bounds().contains(p) {
            m |= 131_072;
        }
        if self.find.popup_open() && self.find.popup_bounds().contains(p) {
            m |= 262_144;
        }
        m
    }

    pub(crate) fn close_menu_bits(&mut self, bits: u32) {
        if bits & 1 != 0 {
            self.menubar.dismiss();
        }
        if bits & 2 != 0 {
            self.editors.close_tab_menu();
        }
        if bits & 4 != 0 {
            self.editors.close_edit_menus();
        }
        if bits & 8 != 0 {
            self.status_menu.close();
        }
        if bits & 16 != 0 {
            self.explorer.close_menu();
        }
        if bits & 32 != 0 {
            self.grid.close_menu();
        }
        if bits & 2048 != 0 {
            self.objdetail.close_menu();
        }
        if bits & 512 != 0 {
            self.githunk.close();
        }
        if bits & 4096 != 0 {
            self.objlink_menu.close();
        }
        if bits & 8192 != 0 {
            self.diff_view.close_popup();
        }
        if bits & 128 != 0 {
            self.bm_panel.close_menu();
        }
        if bits & 256 != 0 {
            self.project_panel.close_menu();
        }
        if bits & 64 != 0 {
            self.panel.close_menu();
        }
        if bits & 16384 != 0 {
            self.grid.close_popups();
        }
        if bits & 32768 != 0 {
            self.outline_panel.close_menu();
        }
        if bits & 65536 != 0 {
            self.ext_panel.close_menu();
        }
        if bits & 524_288 != 0 {
            self.ai_panel.close_menu();
        }
        if bits & 131_072 != 0 {
            self.search.close_popups();
        }
        if bits & 262_144 != 0 {
            self.find.close_popups();
        }
    }
}

impl App {
    /// ★ 편집기 글을 클립보드에(복사·잘라내기 공용 · T-60): `want_rich`(설정 `editor.copy_rich` / `editor.cut_rich`) + 권한(`RichCopy`)이면
    ///   강조 HTML도 함께 · 권한이 없으면 텍스트만 + 상태줄 안내(흐름을 창으로 끊지 않음) · 편집기 포커스가 아니면 늘 텍스트. 성공 = true.
    fn clip_write_editor_text(&mut self, text: &str, want_rich: bool) -> bool {
        let rich_wanted = self.focus == Focus::Editor && want_rich;
        let rich = rich_wanted && self.entitled(nsql_license::Feature::RichCopy);
        if rich_wanted && !rich {
            self.sess.status = self.license_denied_text(nsql_license::Feature::RichCopy);
        }
        let hl = self.editors.cur().highlighter().cloned();
        match (rich, hl) {
            (true, Some(h)) => {
                let px = self.settings.font_px("editor.font_size").round() as i32;
                let html = nexa_ctl::to_html(
                    text,
                    h.as_ref(),
                    &self.theme,
                    "Consolas, 'Cascadia Mono', 'D2Coding', Menlo",
                    px,
                );
                clipboard::write_rich(text, &html)
            }
            _ => clipboard::write_text(text),
        }
    }
}
