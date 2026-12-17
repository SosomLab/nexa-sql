//! App — 파일 열기/저장·인코딩·탭 닫기·종료 흐름(T-74 · docs/59).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;
use nexa_ctl::controls::ctxmenu::CtxItem;

/// 파일 적재 막의 다시 그리기 간격.
const LOAD_VEIL_STEP: Duration = Duration::from_millis(50);

impl App {
    /// 저장하지 않은 탭을 닫으려 한다(X · Ctrl+W · 탭 메뉴 · 모두 닫기) — 설정 `editor.close_unsaved`: `ask` = 탭 옆 메뉴로 묻는다 ·
    /// `twice` = 종전의 2단 닫기.
    pub(crate) fn ask_save_close(&mut self, i: usize) {
        if self.settings.get("editor.close_unsaved") == Some("twice") {
            self.editors.close_tab_two_step(i);
            return;
        }
        // 저장은 **활성 탭**에 하는 동작이다 → 닫으려는 탭을 앞으로.
        self.editors.switch(i);
        self.sync_grid_tab();
        let title = self
            .editors
            .tab_list()
            .into_iter()
            .nth(i)
            .map(|(_, t, _)| t)
            .unwrap_or_default();
        self.sess.status = tf(Msg::StUnsavedAsk, &[&title]);
        let mut items = vec![
            CtxItem::item("close.save", t(Msg::MnCloseSave)),
            CtxItem::item("close.discard", t(Msg::MnCloseDiscard)),
        ];
        // ★ 미저장 탭이 둘 이상이면 일괄 처리(사용자 09-26): 모두 저장 · 모두 취소(변경 버리고 닫기) · 닫기 = 그대로 진행 취소.
        let n_dirty = self.dirty_tabs().len();
        if n_dirty >= 2 {
            items.push(CtxItem::Separator);
            items.push(CtxItem::item(
                "close.save_all",
                tf(Msg::MnCloseSaveAll, &[&n_dirty.to_string()]),
            ));
            items.push(CtxItem::item(
                "close.discard_all",
                tf(Msg::MnCloseDiscardAll, &[&n_dirty.to_string()]),
            ));
        }
        items.push(CtxItem::Separator);
        items.push(CtxItem::item("close.cancel", t(Msg::MnCloseCancel)));
        let r = self
            .editors
            .tab_rect(i)
            .map_or(self.status_tx_rect, |r| Rect::new(r.x, r.bottom(), 0, 0));
        self.open_status_popup(r, items);
        self.redraw();
    }

    /// 닫기 확인 메뉴의 답.
    /// 모든 편집기 탭에 딸린 결과 탭 가운데 미적용 편집이 있는 것의 수(T-507 · 활성 패널은 `panels`에 없다 → 겹치지 않는다).
    pub(crate) fn result_dirty_total(&self) -> usize {
        std::iter::once(self.panel_editor)
            .chain(self.panels.keys().copied())
            .map(|ed| self.editor_result_dirty(ed))
            .sum()
    }

    /// ★ T-507 마무리(11-22): 결과 탭에 미적용 편집이 남은 채 **탭들이 통째로 사라지는 동작**(앱 종료 · 프로젝트 닫기 · 다른 프로젝트
    ///   열기)을 하려 한다 → 상태 팝업으로 묻는다(버리고 계속 / 취소). `then` = 버리기를 골랐을 때 다시 태울 동작. `true` = 물었다
    ///   (호출자는 그만둔다). 사용자가 직접 누른 진입점에서만 부른다 — `request_exit`는 질문마다 다시 들어오는 함수라 몸통에 두면
    ///   답할 때마다 또 막힌다.
    pub(crate) fn rdirty_ask(&mut self, then: &str) -> bool {
        if std::mem::take(&mut self.rdirty_ok) {
            return false;
        }
        let n = self.result_dirty_total();
        if n == 0 {
            return false;
        }
        self.rdirty_then = Some(then.to_string());
        self.sess.status = tf(Msg::StResultDirtyLeave, &[&n.to_string()]);
        let items = vec![
            CtxItem::item("close.rdirty_go", t(Msg::MnResultDirtyDiscard)),
            CtxItem::Separator,
            CtxItem::item("close.cancel", t(Msg::MnCloseCancel)),
        ];
        let r = self.status_tx_rect;
        self.open_status_popup(r, items);
        self.redraw();
        true
    }

    /// 사용자가 누른 종료(메뉴 · 단축키 · 창 ×) — 결과 탭 미적용 편집을 먼저 묻고 종료 흐름으로.
    pub(crate) fn request_exit_user(&mut self) {
        if self.rdirty_ask("file.exit") {
            return;
        }
        self.request_exit();
    }

    pub(crate) fn close_pick(&mut self, id: &str) {
        let tab = self.editors.active_id();
        match id {
            // 결과 탭 미적용 편집을 버리고 미뤄 둔 동작을 잇는다(`rdirty_ask`).
            "close.rdirty_go" => {
                let then = self.rdirty_then.take().unwrap_or_default();
                if then == "file.exit" {
                    self.request_exit();
                } else if then == "project.close" {
                    self.rdirty_ok = true;
                    self.project_cmd("project.close");
                } else if let Some(p) = then.strip_prefix("project.load:") {
                    self.rdirty_ok = true;
                    self.project_load_path(std::path::Path::new(p));
                }
                self.rdirty_ok = false;
            }
            "close.discard" => {
                if let Some(i) = self.editors.index_of_id(tab) {
                    if let Some(p) = self.editors.path_of(i) {
                        backups::remove(&p);
                    }
                    self.backup_forget(tab);
                    self.editors.close_tab_forced(i);
                    self.sync_grid_tab();
                }
                if self.exit_pending {
                    self.request_exit();
                }
            }
            "close.cancel" => {
                self.exit_pending = false;
                self.exit_project_asked = false;
                self.save_all_pending = false;
            }
            "close.save_all" => {
                self.save_all_pending = true;
                self.save_all_step();
            }
            // ★ 모두 취소 = 한 번 더 확인(사용자 10-16 "재확인 절차") — 같은 자리에 두 번째 팝업(예 / 취소).
            "close.discard_all" => {
                let n = self.dirty_tabs().len();
                let items = vec![
                    // ★ 두 번째 질문 = 경고 강조(굵게 + danger 색 · 사용자 10-16 "경고의 느낌으로 보완").
                    CtxItem::item(
                        "close.discard_all_go",
                        tf(Msg::MnCloseDiscardAllGo, &[&n.to_string()]),
                    )
                    .with_danger(true),
                    CtxItem::Separator,
                    CtxItem::item("close.cancel", t(Msg::MnCloseCancel)),
                ];
                let r = self
                    .editors
                    .index_of_id(tab)
                    .and_then(|i| self.editors.tab_rect(i))
                    .map_or(self.status_tx_rect, |r| Rect::new(r.x, r.bottom(), 0, 0));
                self.open_status_popup(r, items);
            }
            "close.discard_all_go" => {
                for i in self.dirty_tabs().into_iter().rev() {
                    if let Some(p) = self.editors.path_of(i) {
                        backups::remove(&p);
                    }
                    self.backup_forget(self.editors.tab_id(i));
                    self.editors.close_tab_forced(i);
                }
                self.sync_grid_tab();
                if self.exit_pending {
                    self.request_exit();
                }
            }
            "close.save" => {
                self.close_after_save = Some(tab);
                match self.editors.active_path() {
                    Some(p) => {
                        self.save_to(&p);
                        self.finish_close_after_save();
                    }
                    // 이름 없는 스크립트 = 저장 창(이미 있는 이름은 그 창이 타임아웃 버튼으로 다시 확인한다).
                    None => self.open_file_dlg = Some(PickerMode::Save),
                }
            }
            _ => {}
        }
        self.redraw();
    }

    /// "저장하고 닫기"의 뒷부분 — 저장이 실제로 끝나 그 탭에 바뀐 것이 없을 때만 닫는다(저장 실패 · 외부 변경 확인 대기 = 닫지 않는다).
    pub(crate) fn finish_close_after_save(&mut self) {
        let Some(tab) = self.close_after_save.take() else {
            return;
        };
        if self.save_all_pending {
            // 모두 저장: 저장이 끝난 탭은 그대로 두고(종료 중이면 종료 흐름이 닫는다) 다음 미저장 탭으로.
            self.save_all_step();
            return;
        }
        if let Some(i) = self.editors.index_of_id(tab) {
            if !self.editors.is_dirty(i) {
                self.editors.close_tab_forced(i);
                self.sync_grid_tab();
            }
        }
        if self.exit_pending {
            self.request_exit();
        }
    }

    pub(crate) fn close_tab_guarded(&mut self, i: usize) {
        let id = self.editors.tab_id(i);
        // 실행 중인 탭은 닫지 않는다(결과가 갈 곳이 사라진다) — ■로 중지한 뒤(09-19 검토).
        if self.editors.is_running(id) {
            self.sess.status = t(Msg::StTabRunningClose).into();
            self.redraw();
            return;
        }
        // ★ T-172 (C)(D-496): 미저장 본문을 든 못 찾은 탭의 자리 탭 = 한 번 더 눌러야 닫힌다.
        if self.project_missing_close_blocked(i) {
            self.redraw();
            return;
        }
        // ★ T-507 잔여(11-22): 딸린 결과 탭에 미적용 편집이 있으면 첫 닫기는 막고 알린다 — 같은 탭을 한 번 더 닫으면 버리고 닫는다
        //   (종전에는 편집기 탭을 닫으면 결과 탭의 편집이 묻지 않고 사라졌다).
        let rdirty = self.editor_result_dirty(id);
        if rdirty > 0 && self.result_close_armed != Some(id) {
            self.result_close_armed = Some(id);
            self.sess.status = tf(Msg::StTabCloseResultDirty, &[&rdirty.to_string()]);
            self.redraw();
            return;
        }
        self.result_close_armed = None;
        // 그 탭이 쓰는 세션의 대기 문장(전용 세션이면 그 세션 전부 = 탭을 닫으면 세션도 닫힌다 · docs/52 §8).
        let sid = self.sess_id_for_tab(id);
        let n = self.sess_by_id(sid).map_or(0, |s| {
            if s.is_private() {
                s.tx_count()
            } else {
                s.tx_items().iter().filter(|t| t.editor == id).count()
            }
        });
        if n == 0 {
            self.editors.close_tab_confirmed(i);
            return;
        }
        match self.settings.get("tx.close_action").unwrap_or("ask") {
            act @ ("commit" | "rollback") => {
                let commit = act == "commit";
                // 그 세션이 실행 중이면 커밋/롤백을 줄 세우지 않는다(T-122) — 탭을 닫지 않고 상태줄에 알린다.
                let sent = self.with_sess(sid, |a| {
                    let Some(pass) = a.gate_pass() else {
                        return false;
                    };
                    a.sess.submit(
                        pass,
                        if commit {
                            worker::Cmd::Commit
                        } else {
                            worker::Cmd::Rollback
                        },
                    );
                    a.tx_close(if commit {
                        TxOutcome::Committed
                    } else {
                        TxOutcome::RolledBack
                    });
                    true
                });
                if sent != Some(false) {
                    self.editors.close_tab_confirmed(i);
                }
            }
            _ => {
                // 묻는 팝업은 지금 세션에 답을 보낸다 → 그 탭을 먼저 앞으로.
                if self.sess.id != sid {
                    self.editors.switch(i);
                    self.sync_grid_tab();
                }
                self.tx_after = Some(TxAfter::CloseTab(i));
                self.open_tx_guard(Msg::MnTxCommitClose, Msg::MnTxRollbackClose);
            }
        }
    }

    /// 종료 — 미커밋이 있으면 묻는다.
    /// 종료 마무리(저장 · 창 크기 · 워커 종료 · 루프 종료) — 창 이벤트 끝과 유휴 틱 **둘 다**에서 부른다(09-24: 기동 명령·타이머로
    /// 요청한 종료가 창 이벤트가 없으면 영영 처리되지 않았다 — `scripts/func-block-comment.sh`가 잡음).
    /// ★ 묻지 않는 종료 저장(11-30 · 맥 기능 점검): 종료 흐름(`request_exit` → `finish_exit`)을 **거치지 않고** 이벤트 루프가 끝날 때
    ///   (`ApplicationHandler::exiting`) 한 번 — macOS는 Dock 메뉴의 종료 · 로그아웃 · 시스템 종료가 `terminate:`로 와서 창에
    ///   `CloseRequested`가 오지 않는다. 물을 수 없으므로 **물어야 하는 것은 하지 않는다**: hot exit이 해당하면 미저장 탭 보존 ·
    ///   프로젝트는 자동 저장이 켜져 있을 때만(`flush_on_exit`) · 북마크 · 대기 중 스냅숏 · 창 크기 · 세션 Quit. hot exit 문서를 지우는
    ///   분기(`finish_exit`의 "묻기 경로를 거쳤다")는 여기 없다 — 묻지 않았으니 지난 보존분을 버릴 근거가 없다.
    pub(crate) fn exit_save_silent(&mut self) {
        if std::mem::replace(&mut self.exit_saved, true) {
            return;
        }
        if self.hot_exit_applies() {
            self.hot_exit_save();
        }
        self.flush_on_exit();
        self.persist_window_sizes(true);
        for s in self.all_sess() {
            s.control(worker::Cmd::Quit);
        }
    }

    pub(crate) fn finish_exit(&mut self, el: &ActiveEventLoop) {
        self.exit_saved = true;
        // ★ hot exit(파일 모드): 미저장 탭 보존 문서 쓰기(프로젝트 모드는 flush_on_exit의 프로젝트 저장이 한다).
        if self.hot_exit_applies() {
            self.hot_exit_save();
        } else if !self.project.is_open() {
            // 끔(묻기 경로를 거쳤다) = 지난 보존 문서가 남아 있으면 지운다(다음 기동에 옛 탭이 튀어나오지 않게).
            if let Some(p) = nsql_settings::config_dir()
                .map(|d| d.join("workspaces").join("hot-exit.nsql-project"))
            {
                let _ = std::fs::remove_file(p);
            }
        }
        self.flush_on_exit();
        self.persist_window_sizes(true);
        for s in self.all_sess() {
            s.control(worker::Cmd::Quit);
        }
        el.exit();
    }

    pub(crate) fn request_exit(&mut self) {
        // ★ 종료 흐름(사용자 09-23): ① 프로젝트 — 자동 저장이면 저장 · 아니면 묻기 ② 미저장 **파일** 탭마다 묻기(스크립트 탭은
        //   프로젝트에 본문이 보존되므로 프로젝트가 있으면 묻지 않는다 · 없으면 전부 묻는다) ③ 트랜잭션 확인 → 종료.
        if self.project.is_open() {
            if self.project_autosave_on() {
                let _ = self.project_save();
            } else if !self.exit_project_asked && self.project_unsaved() {
                // 🔧 저장할 것이 있을 때만 묻는다(사용자 09-28 "방금 저장했어도 창이 계속 뜬다") — 자동 저장 틱과 같은 비교(문서 = 마지막 저장본).
                self.exit_pending = true;
                self.ask_project_exit();
                return;
            }
        }
        // ★ T-165 P3 ② hot exit(D-181 · 기본 always): 프로젝트 없이 종료 = 미저장 탭을 묻지 않고 보존(`hot_exit_save` · 다음 기동에 복원) ·
        //   `off`이거나 상한을 넘는 탭이 있으면 종전처럼 탭마다 묻는다.
        // ★ 프로젝트 모드(자동 저장 on · hot_exit ≠ off · 상한 안)도 파일 탭을 묻지 않는다 — 본문은 `project_save`가 이미 담았다(70 §6 ⑥ · 28차).
        let hot_exit = self.hot_exit_applies() || self.hot_exit_project();
        let keep_scratch = self.project.is_open() || hot_exit;
        let dirty = (0..self.editors.tab_count()).find(|&i| {
            self.editors.is_dirty(i)
                && !(keep_scratch && (hot_exit || self.editors.path_of(i).is_none()))
        });
        if let Some(i) = dirty {
            self.exit_pending = true;
            self.ask_save_close(i);
            return;
        }
        self.exit_pending = false;
        self.exit_project_asked = false;
        if self.sess.tx_none() {
            // 잠든 세션에 미커밋이 있으면 그 탭을 앞으로 꺼내 거기서 묻는다(세션마다 한 번씩 · docs/52 §8).
            let tab = self
                .parked
                .iter()
                .find(|s| !s.tx_none())
                .map(|s| s.owner.unwrap_or(s.tx_items()[0].editor));
            if let Some(tab) = tab {
                self.editors.switch_to_id(tab);
                self.sync_grid_tab();
            }
            if self.sess.tx_none() {
                self.exit_requested = true;
                return;
            }
        }
        self.tx_after = Some(TxAfter::Exit);
        self.open_tx_guard(Msg::MnTxCommitExit, Msg::MnTxRollbackExit);
        self.redraw();
    }

    /// 물어야 할 미저장 탭(index · 종료 중이고 프로젝트가 열려 있으면 스크립트 탭은 프로젝트가 보존하므로 제외).
    fn dirty_tabs(&self) -> Vec<usize> {
        let keep_scratch = self.exit_pending && self.project.is_open();
        (0..self.editors.tab_count())
            .filter(|&i| {
                self.editors.is_dirty(i) && !(keep_scratch && self.editors.path_of(i).is_none())
            })
            .collect()
    }

    /// ★ 모두 저장(사용자 09-26): 미저장 탭을 앞에서부터 하나씩 — 경로가 있으면 바로 저장 · 이름 없는 탭은 저장 창(끝나면
    /// `finish_close_after_save`가 여기로 돌아온다) · 전부 저장되면 종료 중이면 종료 흐름을 잇는다 · 저장 실패/취소 = 멈춤.
    fn save_all_step(&mut self) {
        loop {
            let Some(i) = self.dirty_tabs().first().copied() else {
                self.save_all_pending = false;
                self.sess.status = t(Msg::StSavedAll).into();
                if self.exit_pending {
                    self.request_exit();
                }
                self.redraw();
                return;
            };
            self.editors.switch(i);
            self.sync_grid_tab();
            let tab = self.editors.active_id();
            match self.editors.active_path() {
                Some(p) => {
                    self.save_to(&p);
                    if self.editors.is_dirty(i) {
                        // 저장 실패(오류·외부 변경 확인 대기) — 멈추고 사용자에게(상태줄은 save_to가 썼다).
                        self.save_all_pending = false;
                        self.exit_pending = false;
                        self.redraw();
                        return;
                    }
                }
                None => {
                    self.close_after_save = Some(tab);
                    self.open_file_dlg = Some(PickerMode::Save);
                    self.redraw();
                    return;
                }
            }
        }
    }

    /// 최근 파일(설정 `file.recent` · `|` 구분 · 최신 먼저 · 존재하는 것만).
    pub(crate) fn recent_files(&self) -> Vec<PathBuf> {
        self.settings
            .get("file.recent")
            .unwrap_or("")
            .split('|')
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .take(8)
            .collect()
    }

    pub(crate) fn push_recent(&mut self, path: &Path) {
        // ★ 늘 절대 경로로 저장(기동 명령·CLI가 준 상대 경로가 그대로 남아 Goto Anything 최근 라벨의 폴더가 비던 결함 · 10-07).
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let path = abs.as_path();
        let mut v = self.recent_files();
        v.retain(|p| p != path);
        v.insert(0, path.to_path_buf());
        v.truncate(8);
        let joined = v
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("|");
        let _ = self.settings.set("file.recent", &joined);
        self.persist_settings();
        let tabs = self.editors.tab_list_dirty();
        self.menubar.set_menus(App::build_menus_with(
            &v,
            &tabs,
            self.demo_ready,
            self.gate_shown.unwrap_or(false),
            self.project_menu_entries(),
            (self.theme_menu_entries(), self.lang_menu_entries()),
            self.settings.flag("editor.word_wrap"),
        ));
    }

    /// 대화상자를 닫을 때 마지막 폴더·숨김 표시를 기억한다.
    pub(crate) fn remember_file_dialog(&mut self, dir: Option<&Path>) {
        let dir = dir
            .map(Path::to_path_buf)
            .or_else(|| self.file_win.current_dir());
        if let Some(d) = dir {
            let _ = self.settings.set("file.last_dir", &d.to_string_lossy());
        }
        if let Some(h) = self.file_win.show_hidden() {
            let _ = self
                .settings
                .set("file.show_hidden", if h { "on" } else { "off" });
        }
        if let Some(d) = self.file_win.show_dot() {
            let _ = self
                .settings
                .set("file.show_dot", if d { "on" } else { "off" });
        }
        self.persist_settings();
    }

    /// 로그 내보내기 파일의 확장자(`log.format`).
    fn log_export_ext(&self) -> &'static str {
        match self.settings.get("log.format").unwrap_or("raw") {
            "markdown" => "md",
            "jsonl" => "jsonl",
            "csv" => "csv",
            "tsv" => "tsv",
            _ => "log",
        }
    }

    /// ★ 작업 루트(AI `list_files`/`open_file` · 11-11) = 파일 창 모드와 같은 규칙(프로젝트 파일 폴더 > 폴더 인자 > 파일 인자 > 홈).
    pub(crate) fn work_root(&self) -> Option<PathBuf> {
        DialogBase::resolve(
            self.project.path.as_deref(),
            self.arg_folder.as_deref(),
            &self.arg_files,
            nexa_fs::home_dir().as_deref(),
        )
        .map(|b| b.dir().to_path_buf())
    }

    pub(crate) fn open_file_window(&mut self, el: &ActiveEventLoop, mode: PickerMode) {
        let over = self.window.as_ref().and_then(|w| {
            let p = w.outer_position().ok()?;
            let sz = w.outer_size();
            Some((p.x, p.y, sz.width, sz.height))
        });
        let owner = self.window.clone();
        // ★ 시작 폴더(사용자 10-22): 기동 뒤 **첫 열기** = 프로젝트 파일의 폴더(프로젝트 모드) / 작업 폴더(폴더 모드) ·
        //   그 뒤 = 마지막 위치(`file.last_dir` · 창을 닫을 때 기록). 폴더 고르기(설정)는 이 규칙 밖(`folder_start`).
        //   ★ 파일 창 모드([`DialogBase`] · 사용자 10-22 3차) = 프로젝트 파일의 폴더 > 폴더 인자 > 파일 인자(첫 파일의 폴더) >
        //   **홈 폴더 모드**(지정 없이 실행) — 기동 인자 기준이라 프로젝트를 닫으면 이전 모드로 돌아간다 · 모드 열쇠가 바뀌면
        //   다음 열기가 다시 "첫 열기"(새 모드의 위치).
        let base = DialogBase::resolve(
            self.project.path.as_deref(),
            self.arg_folder.as_deref(),
            &self.arg_files,
            nexa_fs::home_dir().as_deref(),
        );
        let mode_key = base.as_ref().map(DialogBase::key).unwrap_or_default();
        let first = mode != PickerMode::Folder
            && self.file_dialog_mode.as_deref() != Some(mode_key.as_str());
        let base_dir = base.as_ref().map(|b| b.dir().to_path_buf());
        let active_dir = self
            .editors
            .active_path()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let last_dir = self
            .settings
            .get("file.last_dir")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let start = file_dialog_start(
            first,
            base_dir.as_deref(),
            last_dir.as_deref(),
            active_dir.as_deref(),
        );
        // ★ 사이드바 "최근 폴더" 맨 위 = 현재 모드의 위치("프로젝트 위치 - ~/…" · "폴더 위치 - ~" · "파일 위치 - …" · 사용자 10-22 ·
        //   홈 폴더 모드까지 늘 하나는 보인다).
        let pinned: Vec<(String, PathBuf)> = base
            .as_ref()
            .map(|b| {
                let dir = b.dir().to_path_buf();
                (tf(b.label(), &[&nexa_fs::path::display(&dir)]), dir)
            })
            .into_iter()
            .collect();
        if mode != PickerMode::Folder {
            self.file_dialog_mode = Some(mode_key);
        }
        let default_name = match (mode, self.file_purpose) {
            (PickerMode::Save, FilePurpose::LogExport) => {
                format!("nexa-sql.{}", self.log_export_ext())
            }
            (
                PickerMode::Save,
                FilePurpose::Editor | FilePurpose::RunFile | FilePurpose::SettingFolder(_),
            ) => {
                let t = self.editors.active_title();
                if t.contains('.') {
                    t
                } else {
                    format!("{t}.sql")
                }
            }
            (PickerMode::Save, FilePurpose::Project) => format!(
                "{}.{}",
                self.project.name().unwrap_or_else(|| "untitled".into()),
                project::EXT
            ),
            (PickerMode::Save, FilePurpose::SqlPreview | FilePurpose::CellValue) => {
                self.sqlprev_win.file_name()
            }
            // 설정 내보내기 기본 이름(10-24).
            (PickerMode::Save, FilePurpose::SettingsFile) => "nexa-sql-settings.json".into(),
            // ★ T-31b: 접속 프로필 내보내기 기본 이름(비밀번호 없음 · `.conf` = nexa-conf key=value 블록).
            (PickerMode::Save, FilePurpose::ProfilesFile) => "nexa-sql-profiles.conf".into(),
            // ★ T-8 GUI 2차 · D-448: 결과 내보내기 기본 이름 = `export.name_pattern` 토큰 치환 + 하위 메뉴에서 고른 형식의 확장자.
            (PickerMode::Save, FilePurpose::ResultExport) => super::export::default_name(
                self.settings
                    .get("export.name_pattern")
                    .unwrap_or("report_{stamp}"),
                &nsql_log::now_local(),
                self.grid.source_table().as_deref(),
                &self.export_ext,
            ),
            (PickerMode::Open | PickerMode::Folder, _)
            | (
                PickerMode::Save,
                FilePurpose::Import
                | FilePurpose::License
                | FilePurpose::DriverPackage
                | FilePurpose::AiAttach,
            ) => String::new(),
        };
        // ★ 파일 창의 호스트 창(그 위에 뜨고 · 닫히면 **그 창으로** 포커스가 돌아간다): 설정 폴더 = 설정 창 · 라이선스 = 라이선스 창.
        //   메인으로 돌아가면 z-order가 바뀌어 호스트 창이 메인 뒤로 숨는다(사용자 09-27 "라이선스 파일을 고르면 창이 뒤로").
        let host: Option<Rc<Window>> = match (mode, self.file_purpose) {
            // 경로 변수 창의 [찾아보기…](T-172 ①) = 그 창 위에 · 닫히면 그 창으로.
            (PickerMode::Folder, _) if self.pathvar_pick.is_some() => self.pathvars_win.window_rc(),
            (PickerMode::Folder, _) | (_, FilePurpose::SettingsFile) => self.prefs_win.window_rc(),
            (_, FilePurpose::License) => self.license_win.window_rc(),
            _ => None,
        };
        let over2 = host.as_ref().and_then(|w| {
            let p = w.outer_position().ok()?;
            let sz = w.outer_size();
            Some((p.x, p.y, sz.width, sz.height))
        });
        self.picker_return = host.as_ref().map(|w| w.id());
        // 폴더 고르기: 시작 = 그 설정의 지금 값.
        let start = if mode == PickerMode::Folder {
            self.folder_start.take().or(start)
        } else {
            start
        };
        let owner = host.or(owner);
        let over = over2.or(over);
        let recent_dirs: Vec<PathBuf> = self
            .recent_files()
            .iter()
            .filter_map(|p| p.parent().map(Path::to_path_buf))
            .fold(Vec::new(), |mut acc, d| {
                if !acc.contains(&d) {
                    acc.push(d);
                }
                acc
            });
        let show_hidden = self.settings.flag("file.show_hidden");
        let show_dot = self.settings.flag("file.show_dot");
        let encoding = match mode {
            PickerMode::Open | PickerMode::Folder => "auto".to_string(),
            PickerMode::Save => self.editors.active_encoding(),
        };
        // ★ 용도별 필터(사용자 10-23): 대상 확장자 기본 + 다른 유형 + 전체 — `file_win::filters_for`.
        let log_ext = self.log_export_ext();
        self.file_win
            .set_next_filters(Some(file_win::filters_for(self.file_purpose, log_ext)));
        self.file_win
            .set_overwrite_confirm_ms(self.settings.int("file.overwrite_confirm_ms").max(0) as u64);
        self.file_win.set_ctxmenu_policy(
            self.settings.flag("ui.ctxmenu_exclusive"),
            self.settings.flag("ui.ctxmenu_passthrough"),
        );
        self.file_win.open(
            el,
            theme::window_theme(self.settings.theme_mode()),
            over,
            owner.as_deref(),
            mode,
            start.as_deref(),
            &default_name,
            recent_dirs,
            pinned,
            show_hidden,
            show_dot,
            &encoding,
            // 편집기 파일 열기만 다중 · 프로젝트/실행 파일/내보내기/설정 폴더는 하나(사용자 09-22).
            !matches!(self.file_purpose, FilePurpose::Editor),
            // ★ T-79: 편집기 저장 창에만 줄끝 콤보(초기 = 활성 탭의 줄끝).
            (mode == PickerMode::Save
                && matches!(
                    self.file_purpose,
                    FilePurpose::Editor | FilePurpose::RunFile
                ))
            .then(|| match self.editors.active_eol() {
                crate::eol::Eol::Lf => "lf",
                crate::eol::Eol::Crlf => "crlf",
                crate::eol::Eol::Cr => "cr",
            }),
        );
    }

    /// 파일 → 탭(자동 감지: BOM으로 UTF-8/UTF-16 판별 · 없으면 UTF-8).
    /// ★ OS가 건네는 경로 한 길(10-15 드롭 규칙 · T-352): `.nsql-project` = 프로젝트로 · 그 밖 = 파일 모드로 연다 — 끌어다 놓기(winit `DroppedFile`) ·
    ///   macOS Finder/Dock/`open -a`(Apple Event · nexa-sys `open_files`) · 자체 시험 훅 `os.open:<경로>`가 모두 이 함수로 온다.
    pub(crate) fn open_os_path(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e == crate::project::EXT) {
            self.project_load_path(path);
        } else {
            self.open_file(path);
        }
    }

    /// ★ T-352: OS 파일 열기 큐를 비워 연다(`resumed` 끝 + `about_to_wait` · 비어 있으면 비용 = 잠금 한 번).
    pub(crate) fn pump_os_open_files(&mut self) {
        for p in nexa_sys::open_files::take() {
            self.open_os_path(&p);
        }
    }

    pub(crate) fn open_file(&mut self, path: &Path) {
        // ★ 218차(CI S36 · 협업 진단): 기동 명령 `open:`·인자·OS 열기로 받은 **상대 경로**를 그대로 문서 키로 쓰면 CLI `bookmark add`
        //   (canonicalize 절대 경로)·프로젝트 키와 표기가 갈려 북마크가 0으로 보였다 → 진입에서 절대 경로로(`push_recent`와 같은 정규화).
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.open_file_enc(&abs, "auto");
        self.folder_title_apply(&abs);
    }

    /// 바이트 → 문자열(인코딩 지정 · `auto` = BOM 감지). 돌려주는 값 = (본문, 대체 문자 발생, 실제 인코딩).
    pub(crate) fn decode_bytes(bytes: &[u8], enc: &str) -> (String, bool, &'static str) {
        enc::decode(bytes, enc)
    }

    fn encode_text(text: &str, enc: &str) -> Vec<u8> {
        enc::encode(text, enc)
    }

    /// 파일 → 탭(인코딩 지정). 깨진 바이트는 대체 문자 + 안내 · `\r\n`은 `\n`으로(저장 때 되돌린다).
    /// ★ T-512(11-23 · 협업 V1 발견): 상태줄 인코딩 ▸ "다시 열기" = **활성 파일 탭의 본문을 고른 인코딩으로 디스크에서 다시 읽는다**.
    ///   종전에는 `open_file_enc` → `load_file`이 "이미 열린 파일이면 그 탭으로"에서 돌아가 아무 일도 하지 않았다(09-28 전부터).
    ///   미저장 편집이 있으면 다시 읽지 않는다(본문을 조용히 버리지 않는다 · 저장하거나 되돌린 뒤) · 큰 파일 모드·비동기 적재
    ///   크기의 파일은 주 스레드에서 통째로 읽지 않는다(닫고 그 인코딩으로 다시 열라고 안내). 버퍼 교체는 되돌리기 한 단계.
    pub(crate) fn enc_reopen(&mut self, enc: &str) {
        let Some(path) = self.editors.active_path() else {
            return;
        };
        let i = self.editors.active();
        if self.editors.active_loading() {
            self.sess.status = t(Msg::StLoadTabBusy).into();
            return;
        }
        // 실행 중인 탭의 본문은 바꾸지 않는다(실행 범위·오류 줄이 어긋난다 — 외부 변경 반영과 같은 규칙).
        if self.editors.is_running(self.editors.active_id()) {
            self.sess.status = t(Msg::StLoadTabBusy).into();
            return;
        }
        if self.editors.is_dirty(i) {
            self.sess.status = t(Msg::StEncReopenDirty).into();
            return;
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let async_at = (self.settings.int("file.async_load_mb").max(0) as u64) << 20;
        if self.editors.large_level(i) > 0 || (async_at > 0 && size >= async_at) {
            self.sess.status = t(Msg::StEncReopenLarge).into();
            return;
        }
        match std::fs::read(&path) {
            Ok(bytes) => {
                let (text, lossy, used) = enc::decode_owned(bytes, enc);
                let (eol, body) = eol::detect_owned(text);
                self.editors
                    .apply_external(i, Some(&body), &body, Some(eol), Some(used));
                // 방금 디스크를 읽었다 = 외부 변경 추적의 서명을 맞추고 대기 중이던 띠(옛 인코딩으로 풀어 둔 본문)를 지운다.
                self.ext_track_active();
                let label = enc::label(used);
                self.sess.status = tf(
                    if lossy {
                        Msg::StEncReopenedLossy
                    } else {
                        Msg::StEncReopened
                    },
                    &[&label],
                );
            }
            Err(e) => self.sess.status = format!("{}: {e}", nexa_fs::path::display(&path)),
        }
        self.redraw();
    }

    pub(crate) fn open_file_enc(&mut self, path: &Path, enc: &str) {
        // ★ 이진 파일은 큰 파일 질문·라이선스 게이트 없이 바로 안내 탭으로(협업 V1 10-13 "10 MB 이미지에 큰 파일 선택 목록이 뜸") —
        //   적재기가 첫 조각에서 이진이면 끊고 안내로 바꾼다.
        if fileload::sniff_binary(path) {
            self.load_file(path, enc, LoadMode::Open);
            return;
        }
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        // ★ 무료판 편집 용량(D-46 · 25 §13-3): 2 MB 이상은 **읽기 전용**으로 연다(실행·조회는 그대로 · 큰 파일 모드 L2와 같은 길).
        if !self.entitled(nsql_license::Feature::LargeEdit) && size >= (2u64 << 20) {
            self.license_limit_note(nsql_license::Feature::LargeEdit);
            self.load_file(path, enc, LoadMode::ReadOnly);
            return;
        }
        let ask = (self.settings.int("file.large_ask_mb").max(0) as u64) << 20;
        // ★ 큰 파일(docs/59 §4 3단계): 기준을 넘으면 **먼저 묻는다** — 열기 / 읽기 전용 / 앞부분만 / 열지 않고 실행.
        if ask > 0 && size >= ask {
            self.big_pending = Some((path.to_path_buf(), enc.to_string(), size));
            let mb = format!("{:.0}", size as f64 / 1048576.0);
            let head = self.settings.int("file.large_head_mb").max(1).to_string();
            self.palette.set_commands(vec![
                ("bigfile.open".into(), tf(Msg::BigOpen, &[&mb])),
                ("bigfile.readonly".into(), t(Msg::BigReadOnly).into()),
                ("bigfile.head".into(), tf(Msg::BigHead, &[&head])),
                ("bigfile.run".into(), t(Msg::BigRun).into()),
            ]);
            self.palette.open("");
            self.ime_refresh();
            self.redraw();
            return;
        }
        self.load_file(path, enc, LoadMode::Open);
    }

    /// 파일을 읽어 `mode`대로 쓴다. 큰 파일(`file.async_load_mb` 이상)은 **자리 탭**을 먼저 만들고 작업 스레드가 읽기·풀기·
    /// 편집기 본문 준비까지 끝낸다 — 그동안 진행 막은 그 탭 안에만 보이고 다른 탭은 그대로 쓴다(`fileload.rs`).
    pub(crate) fn load_file(&mut self, path: &Path, enc: &str, mode: LoadMode) {
        // 모든 적재 길(미리보기 탭 · 큰 파일 선택 뒤 · 실행용 읽기)도 같은 절대 경로 표기(218차 · 위 `open_file` 참고).
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let path = abs.as_path();
        let to_tab = mode != LoadMode::Run;
        if matches!(mode, LoadMode::Open | LoadMode::ReadOnly) {
            // 이미 열려 있으면 읽지 않고 그 탭으로 · 같은 파일을 읽는 중이면 그 자리 탭으로.
            if let Some(i) = self.editors.path_tab(path) {
                self.editors.switch(i);
                self.set_focus(Focus::Editor);
                self.layout();
                self.redraw();
                return;
            }
            let dup = self
                .file_loads
                .iter()
                .find(|j| j.path == path)
                .and_then(|j| j.tab);
            if let Some(i) = dup.and_then(|id| self.editors.index_of_id(id)) {
                self.editors.switch(i);
                self.redraw();
                return;
            }
        }
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let limit = match mode {
            LoadMode::Head(n) => Some(n),
            _ => None,
        };
        let origin = self.editors.active_id();
        let async_at = (self.settings.int("file.async_load_mb").max(1) as u64) << 20;
        if size < async_at {
            let result = fileload::load(path, enc, limit, to_tab, None);
            self.file_loaded(FileLoaded {
                path: path.to_path_buf(),
                mode,
                tab: None,
                origin,
                result,
            });
            return;
        }
        let name = editors::file_title(path);
        let (tx, rx) = std::sync::mpsc::channel();
        let (p, e) = (path.to_path_buf(), enc.to_string());
        let proxy = std::sync::Mutex::new(self.wake_proxy.clone());
        let prog = std::sync::Arc::new(fileload::Progress::default());
        let prog_t = prog.clone();
        let spawned = std::thread::Builder::new()
            .name("file-load".into())
            .spawn(move || {
                let result = fileload::load(&p, &e, limit, to_tab, Some(&prog_t));
                let _ = tx.send(result);
                if let Ok(px) = proxy.lock() {
                    let _ = px.send_event(Wake);
                }
            });
        if spawned.is_err() {
            let result = fileload::load(path, enc, limit, to_tab, None);
            self.file_loaded(FileLoaded {
                path: path.to_path_buf(),
                mode,
                tab: None,
                origin,
                result,
            });
            return;
        }
        // 자리 탭(편집기에 실을 때만) — 비어 있고 읽기 전용 · 경로 없음. "앞부분만"은 읽을거리라 No connection.
        let tab = to_tab.then(|| {
            let id = self.editors.begin_load_tab(&name);
            if matches!(mode, LoadMode::Head(_)) {
                self.make_unconnected(id);
            }
            id
        });
        self.file_loads.push(LoadJob {
            rx,
            path: path.to_path_buf(),
            mode,
            tab,
            origin,
            name,
            total: limit.map_or(size, |n| n.min(size)),
            started: Instant::now(),
            pace: pace::Pace::default(),
            prog,
            ready: None,
            shown_full: false,
        });
        self.sess.status = tf(
            Msg::StFileLoading,
            &[&nexa_fs::path::display(path), &nsql_core::fmt_bytes(size)],
        );
        if to_tab {
            self.set_focus(Focus::Editor);
        }
        self.layout();
        self.redraw();
    }

    /// 적재 스레드의 결과 수거(틱). 자리 탭이 닫혔으면 그 적재를 취소한다. 진행 막이 보이는 중(자리 탭이 활성 + 지연 지남)이면
    /// **100% 프레임을 한 번 그린 뒤에** 옮겨 넣는다 — 사용자가 본 마지막 값이 100%가 되게.
    pub(crate) fn file_loads_poll(&mut self) {
        if self.file_loads.is_empty() {
            return;
        }
        let delay = Duration::from_millis(self.settings.int("file.load_progress_ms").max(0) as u64);
        let active = self.editors.active_id();
        let mut done = Vec::new();
        let mut k = 0;
        while k < self.file_loads.len() {
            // 자리 탭을 닫았다 = 그 적재 취소(스레드는 다음 덩어리에서 멈춘다).
            let closed = self.file_loads[k]
                .tab
                .is_some_and(|id| self.editors.index_of_id(id).is_none());
            if closed {
                let job = self.file_loads.remove(k);
                job.prog.cancel();
                self.sess.status = tf(Msg::StLoadCancelled, &[&job.name]);
                self.mem_released();
                continue;
            }
            let job = &mut self.file_loads[k];
            if job.ready.is_none() {
                match job.rx.try_recv() {
                    Ok(r) => job.ready = Some(r),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        job.ready = Some(Err("file-load thread ended".into()));
                    }
                }
            }
            let visible =
                job.tab == Some(active) && fileload::overlay_due(job.started.elapsed(), delay);
            if job.ready.is_some() && (!visible || job.shown_full) {
                let job = self.file_loads.remove(k);
                if let Some(result) = job.ready {
                    done.push(FileLoaded {
                        path: job.path,
                        mode: job.mode,
                        tab: job.tab,
                        origin: job.origin,
                        result,
                    });
                }
                continue;
            }
            k += 1;
        }
        for l in done {
            self.file_loaded(l);
        }
        // 막이 보이는 동안만 · 정한 박자로(T-576) 다시 그린다(다른 탭에서 일하는 중에는 프레임을 만들지 않는다) ·
        // 다 받았으면 100% 프레임을 바로.
        let now = Instant::now();
        let due = self
            .file_loads
            .iter_mut()
            .find(|j| j.tab == Some(active))
            .is_some_and(|j| j.ready.is_some() || j.pace.due(now, LOAD_VEIL_STEP));
        if due {
            self.redraw();
        }
    }

    /// 활성 탭의 적재 취소(Esc · `file.load_cancel`): 스레드에 알리고 자리 탭을 닫는다. 돌려주는 값 = 취소했는가.
    pub(crate) fn file_load_cancel_active(&mut self) -> bool {
        let active = self.editors.active_id();
        let Some(k) = self.file_loads.iter().position(|j| j.tab == Some(active)) else {
            return false;
        };
        let job = self.file_loads.remove(k);
        job.prog.cancel();
        if let Some(i) = self.editors.index_of_id(active) {
            self.editors.close_tab_confirmed(i);
            self.editors.reap_views();
        }
        self.sess.status = tf(Msg::StLoadCancelled, &[&job.name]);
        self.mem_released();
        self.layout();
        self.redraw();
        true
    }

    /// 진행 막 그리기(편집 영역 가운데) — **활성 탭이 적재 중인 탭일 때만** · 지연이 지난 뒤. 100%를 그렸으면 표시해 둔다
    /// (수거가 그걸 보고 옮겨 넣는다). 그리는 동안 `surface`가 `self`를 잡고 있어 필드만 받는 연관 함수로 둔다.
    pub(crate) fn paint_file_load(
        jobs: &mut [LoadJob],
        active: u64,
        delay: Duration,
        area: Rect,
        dc: &mut dyn nexa_ctl::draw::DrawCtx,
        th: &nexa_ctl::theme::Theme,
        s: f32,
    ) {
        let more = jobs.len().saturating_sub(1);
        let Some(job) = jobs.iter_mut().find(|j| j.tab == Some(active)) else {
            return;
        };
        if !fileload::overlay_due(job.started.elapsed(), delay) {
            return;
        }
        let stage = if job.ready.is_some() {
            fileload::Stage::Opening
        } else {
            // 스레드는 끝났어도 아직 받지 않았으면 그 앞 단계에 둔다 — 100%는 "받았다"는 뜻으로만 쓴다.
            match job.prog.stage() {
                fileload::Stage::Opening => fileload::Stage::Preparing,
                st => st,
            }
        };
        fileload::paint(
            dc,
            th,
            area,
            s,
            &fileload::View {
                name: &job.name,
                stage,
                read: job.prog.read(),
                total: job.total,
                started: job.started,
                more,
            },
        );
        if stage == fileload::Stage::Opening {
            job.shown_full = true;
        }
    }

    /// 읽은 결과를 쓴다 — 편집기에 실을 것은 자리 탭(없으면 지금 만든다 = 작은 파일의 동기 경로)에 **옮겨 넣고**,
    /// 실행만 할 것은 돌린다. 활성 탭은 바꾸지 않는다(사용자가 다른 탭에서 일하고 있을 수 있다).
    pub(crate) fn file_loaded(&mut self, l: FileLoaded) {
        let path = l.path;
        let name = editors::file_title(&path);
        let loaded = match l.result {
            Ok(v) => v,
            Err(e) if e == fileload::BINARY => {
                // ★ 이진 파일(사용자 10-13): 본문 대신 안내 탭(읽기 전용 · Plain Text · 경로 없음 = 저장 불가) · 실행 모드는 거부.
                if l.mode == LoadMode::Run {
                    self.sess.status = tf(Msg::StBinaryFile, &[&name]);
                } else {
                    let tab = l.tab.unwrap_or_else(|| self.editors.begin_load_tab(&name));
                    self.open_binary_notice(tab, &path, &name);
                }
                self.mem_released();
                self.layout();
                self.redraw();
                return;
            }
            Err(e) => {
                // 자리 탭은 걷는다(빈 탭이 남지 않게).
                if let Some(i) = l.tab.and_then(|id| self.editors.index_of_id(id)) {
                    self.editors.close_tab_confirmed(i);
                    self.editors.reap_views();
                }
                self.sess.status = if e == fileload::CANCELLED {
                    tf(Msg::StLoadCancelled, &[&name])
                } else {
                    tf(Msg::StFileReadError, &[&path.display().to_string(), &e])
                };
                self.layout();
                self.redraw();
                return;
            }
        };
        let (eol, used, lossy, truncated) =
            (loaded.eol, loaded.used, loaded.lossy, loaded.truncated);
        match (l.mode, loaded.body) {
            (LoadMode::Run, fileload::Body::Text(text)) => {
                // ★ 읽는 사이 활성 탭이 바뀌었으면 실행하지 않는다 — 실행은 활성 탭의 세션으로 가므로, 사용자가 고른 것과
                //   **다른 접속**(운영일 수도 있다)에서 큰 스크립트가 돌 뻔한 경우다.
                if self.editors.active_id() != l.origin {
                    let msg = tf(Msg::StRunFileTabChanged, &[&name]);
                    self.log_win
                        .push(LogEntry::new(LogKind::Error, msg.clone()));
                    self.sess.status = msg;
                } else if self.gate_open() {
                    let n = nsql_script::split_script(&text).len();
                    self.log_win.push(LogEntry::new(
                        LogKind::Info,
                        tf(Msg::StRunFile, &[&name, &n.to_string()]),
                    ));
                    self.run_text(text, 0, true);
                }
            }
            (mode, fileload::Body::Prepared(prep)) => {
                let head = matches!(mode, LoadMode::Head(_));
                let tab = match l.tab {
                    Some(id) => id,
                    None => {
                        let id = self.editors.begin_load_tab(&name);
                        if head {
                            self.make_unconnected(id);
                        }
                        id
                    }
                };
                // "앞부분만" = 경로 없는 읽기 전용 읽을거리(저장해도 원본을 덮지 않는다) · 원래 파일의 구문.
                let title = if head && truncated {
                    tf(Msg::BigHeadTitle, &[&name])
                } else {
                    name.clone()
                };
                let keep_path = (!head).then_some(path.as_path());
                let t_fill = Instant::now();
                let filled = self
                    .editors
                    .fill_loaded(tab, keep_path, &title, &name, prep, eol);
                if self.frame_trace.is_some() {
                    // 계측(`NSQL_TRACE_FRAMES`): UI 스레드가 옮겨 넣느라 멎은 시간 — 다른 탭에서 타이핑 중이면 이만큼 끊긴다.
                    eprintln!(
                        "[load] fill {name}: {:.1} ms on the UI thread",
                        t_fill.elapsed().as_secs_f64() * 1000.0
                    );
                }
                let Some(i) = filled else {
                    self.mem_released();
                    return; // 자리 탭이 그사이 닫혔다 — 버린다.
                };
                self.editors.set_encoding(i, used);
                if head || mode == LoadMode::ReadOnly {
                    self.editors.set_read_only(i, true);
                }
                let mut restored = 0;
                if !head {
                    self.ext_track(tab);
                    self.push_recent(&path);
                    if mode == LoadMode::Open {
                        restored = self.undo_persist_load(i, &path);
                        self.vars_persist_load(tab, &path);
                        // ★ T-167 B6 이동 제안(D-163): 같은 내용의 파일 없음 북마크가 있으면 편집기 위 띠(자동 갈아끼움 없음).
                        if let Some(s) = self.bookmarks.on_opened(&self.editors, i) {
                            if self.settings.flag("bookmark.move_suggest") {
                                self.bm_suggest = Some(s);
                                self.ext_banner_sync();
                            }
                        }
                        self.bm_refresh_tab(i);
                    }
                }
                if self.editors.active_id() == tab {
                    self.set_focus(Focus::Editor);
                }
                let level = self.editors.large_level(i);
                self.sess.status = if lossy {
                    tf(Msg::StFileDecodedLossy, &[&name])
                } else if level > 0 {
                    tf(Msg::StLargeMode, &[&name, &level.to_string()])
                } else if restored > 0 {
                    tf(Msg::StUndoRestored, &[&title, &restored.to_string()])
                } else {
                    tf(Msg::StFileOpened, &[&title])
                };
            }
            // 짝이 맞지 않는 조합은 만들지 않는다(실행 = 문자열 · 그 밖 = 준비본).
            (_, fileload::Body::Text(_)) => {}
        }
        // 읽느라 쓴 임시 버퍼를 놓았다 → 힙 정리 예약.
        self.mem_released();
        self.layout();
        self.redraw();
    }

    /// 변수 표 보존(D-136 · `varsfile`) — 실행이 그 탭의 변수를 바꿨을 때 · 파일이 있는 탭만.
    /// 이진 파일 안내 탭(10-13): 제목 `이름 (binary)` · 본문 = 경로·크기·안내 · 읽기 전용 · Plain Text + No connection · 경로 없음.
    pub(crate) fn open_binary_notice(&mut self, tab: u64, path: &Path, name: &str) {
        self.open_binary_notice_in(tab, path, name, false);
    }

    /// 같은 안내를 **미리보기 탭**(슬롯 재사용)에 — 프로젝트 탐색기 한 번 클릭(사용자 10-13 "더블클릭이 아니면 미리보기에").
    pub(crate) fn open_binary_preview(&mut self, path: &Path, name: &str) {
        let id = self.editors.preview_slot(name);
        self.open_binary_notice_in(id, path, name, true);
    }

    /// 이 파일의 이진 안내 탭(미리보기든 정식이든)이 열려 있으면 그 탭 번호.
    pub(crate) fn binary_notice_tab(&self, path: &Path) -> Option<usize> {
        self.binary_notice
            .iter()
            .filter(|(_, p)| p.as_path() == path)
            .find_map(|(id, _)| self.binary_notice_live_idx(*id))
    }

    /// 표의 탭이 **아직 이진 안내**인가(탭 번호) — 미리보기 슬롯은 같은 탭 id를 다른 파일로 재사용하므로 표만 믿지 않는다
    /// (124차 리뷰: a.png 미리보기 → readme.txt 미리보기 뒤 a.png 클릭이 readme 탭으로 갔다): 탭이 있고 · 경로 없음 · 읽기 전용 · 뷰 탭 아님.
    fn binary_notice_live_idx(&self, id: u64) -> Option<usize> {
        let i = self.editors.index_of_id(id)?;
        (self.editors.path_of(i).is_none()
            && self.editors.is_read_only(i)
            && self.editors.view_key_of(i).is_none())
        .then_some(i)
    }

    /// 탭 id의 이진 안내 원본 경로 — 탭이 아직 이진 안내일 때만(프로젝트 저장이 쓴다).
    pub(crate) fn binary_notice_live(&self, id: u64) -> Option<PathBuf> {
        let p = self.binary_notice.get(&id)?;
        self.binary_notice_live_idx(id).map(|_| p.clone())
    }

    /// 닫혔거나 다른 파일로 바뀐 탭의 표 항목을 걷는다(열기·저장 길에서 한 번씩 · 비용 = 표 크기).
    pub(crate) fn prune_binary_notice(&mut self) {
        let dead: Vec<u64> = self
            .binary_notice
            .keys()
            .copied()
            .filter(|id| self.binary_notice_live_idx(*id).is_none())
            .collect();
        for id in dead {
            self.binary_notice.remove(&id);
        }
    }

    fn open_binary_notice_in(&mut self, tab: u64, path: &Path, name: &str, preview: bool) {
        self.prune_binary_notice();
        self.binary_notice.insert(tab, path.to_path_buf());
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let body = tf(
            Msg::BinaryFileNotice,
            &[&path.display().to_string(), &nsql_core::fmt_bytes(size)],
        );
        let title = tf(Msg::BinaryTabTitle, &[name]);
        self.make_unconnected(tab);
        if let Some(i) = self.editors.fill_loaded(
            tab,
            None,
            &title,
            "notice.txt",
            nexa_ctl::PreparedText::new(body),
            crate::eol::Eol::Lf,
        ) {
            self.editors.set_read_only(i, true);
            if preview {
                self.editors.switch(i);
            }
            if self.editors.active_id() == tab {
                self.set_focus(Focus::Editor);
            }
        }
        self.sess.status = tf(Msg::StBinaryFile, &[name]);
    }

    pub(crate) fn vars_persist_save(&mut self, tab: u64, vars: &[nsql_script::VarState]) {
        if !self.settings.flag("vars.persist") {
            return;
        }
        let Some(path) = self
            .editors
            .index_of_id(tab)
            .and_then(|i| self.editors.path_of(i))
        else {
            return;
        };
        let Some(dir) = varsfile::dir() else { return };
        if !self.vars_pruned {
            self.vars_pruned = true;
            varsfile::prune_in(&dir, self.settings.int("vars.persist_days").max(0) as u64);
        }
        varsfile::store_in(&dir, &path, vars);
    }

    /// 방금 연 파일의 변수 표를 되살린다(그 탭에 아직 표가 없을 때만).
    fn vars_persist_load(&mut self, tab: u64, path: &Path) {
        if !self.settings.flag("vars.persist") || self.tab_vars.contains_key(&tab) {
            return;
        }
        let Some(dir) = varsfile::dir() else { return };
        let vars = varsfile::load_in(&dir, path);
        if !vars.is_empty() {
            self.tab_vars.insert(tab, vars);
        }
    }

    /// 되돌리기 기록 파일 쓰기(docs/60 D-129 · 저장 직후 · 활성 탭) — 기록이 없으면 옛 파일을 지운다. 큰 파일 탭은 건너뛴다.
    fn undo_persist_save(&mut self, path: &Path) {
        if !self.settings.flag("editor.undo_persist") {
            return;
        }
        let Some(dir) = undofile::dir() else { return };
        if !self.undo_pruned {
            self.undo_pruned = true;
            undofile::prune_in(
                &dir,
                self.settings.int("editor.undo_persist_days").max(0) as u64,
            );
        }
        let i = self.editors.active();
        if self.editors.large_level(i) > 0 {
            undofile::store_in(&dir, path, None);
            return;
        }
        let cap = (self.settings.int("editor.undo_persist_mb").max(1) as usize) << 20;
        let bytes = self.editors.cur().export_history(cap);
        undofile::store_in(&dir, path, bytes.as_deref());
    }

    /// 방금 읽은 탭에 되돌리기 기록을 되살린다(본문이 기록의 것과 같을 때만) — 되살린 단계 수.
    fn undo_persist_load(&mut self, i: usize, path: &Path) -> usize {
        if !self.settings.flag("editor.undo_persist") || self.editors.large_level(i) > 0 {
            return 0;
        }
        let cap = (self.settings.int("editor.undo_persist_mb").max(1) as u64) << 20;
        let Some(bytes) = undofile::dir().and_then(|d| undofile::load_in(&d, path, cap)) else {
            return 0;
        };
        self.editors.import_history(i, &bytes)
    }

    /// 활성 탭 → 파일(UTF-8 · BOM 없음 · 원래 줄끝 유지).
    pub(crate) fn save_to(&mut self, path: &Path) {
        // 저장 직전 확인(docs/58 — 어떤 감지도 놓칠 수 있다 · 마지막 안전망): 디스크가 읽어 온 것과 다르면 2단 저장.
        if !self.ext_save_guard(path) {
            return;
        }
        // 저장 줄끝 = 설정 `file.eol_save`(keep = 탭 줄끝) · docs/38.
        let eol = eol::save_eol(
            self.settings.get("file.eol_save").unwrap_or("keep"),
            self.editors.active_eol(),
        );
        let text = eol::apply(&self.editors.cur().text(), eol);
        let enc = self.editors.active_encoding();
        let text = Self::encode_text(&text, &enc);
        let tmp = path.with_extension(format!(
            "{}.nsql-tmp",
            path.extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
        let res = std::fs::write(&tmp, &text).and_then(|()| std::fs::rename(&tmp, path));
        match res {
            Ok(()) => {
                let old_path = self.editors.path_of(self.editors.active());
                let was_untitled = old_path.is_none();
                // ★ 다른 이름으로 저장(D-195 · 74 §4-4 · 11-25): 파일 탭을 **다른 경로**로 저장했다.
                let saved_as_other = old_path.as_deref().is_some_and(|p| p != path);
                let obj_key = self.editors.doc_object(self.editors.active_id()).cloned();
                self.editors.mark_saved(path);
                // ★ 로컬 히스토리(C-1 · 19 §3): 저장 시점 스냅샷(같은 내용이면 건너뜀 · 설정 `history.*`).
                self.history_on_save(path);
                // ★ T-167 B5 복사본(D-167 · 69 §2-4): 객체 소스 탭을 파일로 저장 = 그 문서의 북마크를 파일 열쇠로 **복사**(출처 기억 ·
                //   원본 유지) · 탭은 이제 파일이므로 객체 열쇠를 뗀다(다음 북마크는 파일 열쇠로).
                if let Some(k) = obj_key {
                    let tab = self.editors.active_id();
                    if self.settings.flag("bookmark.save_copy_on_save") {
                        let n = self.bookmarks.object_saved_as(&k, path);
                        if n > 0 {
                            self.log_win.push(LogEntry::new(
                                LogKind::Info,
                                format!("bookmarks: {n} copied to {}", path.display()),
                            ));
                        }
                    }
                    self.editors.set_doc_object(tab, None);
                    self.bm_sync_ui();
                }
                backups::remove(path);
                self.backup_forget(self.editors.active_id());
                // ★ T-153 ③: 무제 탭이 파일이 되면 변수 표를 **그 파일 기준**(경로 해시 파일)으로 인수인계 — 프로젝트의 무제 탭 항목은
                //   다음 프로젝트 저장 때 경로 탭이 되어 빠진다(사용자 10-26 "저장된 파일 기준에 변수가 인수인계").
                // ★ D-195: 다른 이름으로 저장 = 변수 표를 새 경로 기록으로 **복사**(옛 경로의 기록은 그대로 둔다 = 원본 유지).
                //   종전에는 새 경로 기록이 다음 실행이 변수를 바꿀 때에야 생겨, 그 전에 닫았다가 새 파일을 열면 표가 비어 있었다.
                if was_untitled || saved_as_other {
                    let tab = self.editors.active_id();
                    if let Some(list) = self.tab_vars.get(&tab).cloned().filter(|l| !l.is_empty()) {
                        self.vars_persist_save(tab, &list);
                    }
                }
                self.undo_persist_save(path);
                self.ext_track_active();
                self.git.refresh(true);
                self.push_recent(path);
                // 새 파일이 생겼을 수 있다 — 프로젝트 탐색기의 펼친 폴더를 다시 열거 · Ctrl+P/필터 **파일 색인**도 낡음(색인에 없는 경로일 때 ·
                //   T-299 ① · 사용자 10-07 "색인을 써도 최근 변경이 보여야").
                // 트리는 그 폴더의 **자식 목록이 달라졌을 때만**(새 파일) 다시 만든다 — 기존 파일 저장은 그대로(사용자 10-07 "깜빡임").
                if self.project_panel.is_visible() {
                    let sh = self.settings.flag("file.show_hidden");
                    let sd = self.settings.flag("file.show_dot");
                    if let Some(dir) = path
                        .parent()
                        .filter(|d| self.project_panel.dir_children_differ(d, sh, sd))
                    {
                        self.project_panel.refresh();
                        // 앱 안 저장으로 생긴 구조 변화도 "폴더 변경 반영: <폴더>"(감시 사건 경로와 같은 글 · 협업 연기 S90).
                        let name = dir
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let hold = self.settings.int("ui.flash_hold_ms").clamp(0, 30_000) as u64;
                        let fade = self.settings.int("ui.flash_ms").clamp(200, 30_000) as u64;
                        self.project_panel
                            .flash(tf(Msg::ProjReidxApplied, &[&name]), hold, fade);
                    }
                }
                if !self.goto_files.iter().any(|p| p == path) {
                    let nm = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.goto_index_invalidate_because(tf(Msg::ProjReidxReasonNewFile, &[&nm]));
                }
                // 삭제됐던 파일을 다시 저장하면 "삭제됨" 표시 해제(사용자 10-07).
                let ai = self.editors.active();
                self.editors.set_deleted(ai, false);
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.sess.status = tf(Msg::StFileSaved, &[&name]);
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                self.sess.status = tf(
                    Msg::StFileWriteError,
                    &[&path.display().to_string(), &e.to_string()],
                );
            }
        }
        self.redraw();
    }
}

/// ★ 파일 창의 작업 모드(사용자 10-22 3차 · 북마크 저장 위치를 정하는 [`project::WorkMode`]와 **별개** · 67 §6 불변):
/// 프로젝트(프로젝트 파일의 폴더) > 폴더 인자 > 파일 인자(첫 파일의 폴더 = "파일 위치") > **홈 폴더 모드**(지정 없이 실행).
/// 기동 인자 기준이라 프로젝트를 닫으면 이전 모드로 돌아간다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DialogBase {
    Project(PathBuf),
    Folder(PathBuf),
    File(PathBuf),
}

impl DialogBase {
    pub(crate) fn resolve(
        project: Option<&Path>,
        folder: Option<&Path>,
        files: &[PathBuf],
        home: Option<&Path>,
    ) -> Option<DialogBase> {
        if let Some(p) = project {
            return p.parent().map(|d| DialogBase::Project(d.to_path_buf()));
        }
        if let Some(d) = folder {
            return Some(DialogBase::Folder(d.to_path_buf()));
        }
        let file_dir = files.iter().find_map(|f| {
            let abs = std::path::absolute(f).unwrap_or_else(|_| f.clone());
            abs.parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map(Path::to_path_buf)
        });
        if let Some(d) = file_dir {
            return Some(DialogBase::File(d));
        }
        home.map(|h| DialogBase::Folder(h.to_path_buf()))
    }

    pub(crate) fn dir(&self) -> &Path {
        match self {
            DialogBase::Project(d) | DialogBase::Folder(d) | DialogBase::File(d) => d,
        }
    }

    /// 모드 열쇠(같으면 "그 뒤 열기" · 다르면 "첫 열기").
    pub(crate) fn key(&self) -> String {
        match self {
            DialogBase::Project(d) => format!("project:{}", d.display()),
            DialogBase::Folder(d) => format!("folder:{}", d.display()),
            DialogBase::File(d) => format!("file:{}", d.display()),
        }
    }

    /// 사이드바 라벨(호스트가 "{모드} 위치 - ~/…"로 채운다).
    pub(crate) fn label(&self) -> Msg {
        match self {
            DialogBase::Project(_) => Msg::PlaceProjectDir,
            DialogBase::Folder(_) => Msg::PlaceFolderDir,
            DialogBase::File(_) => Msg::PlaceFileDir,
        }
    }
}

/// ★ 파일 창 시작 폴더(순수 · 사용자 10-22): `first` = 기동 뒤(또는 모드 전환 뒤) 첫 열기 → 모드의 위치([`DialogBase`]) →
/// (없으면) 활성 탭 파일의 폴더 → 마지막 위치 · 그 뒤 = **마지막 위치** → 활성 탭 파일의 폴더 · `None` = 창 기본(홈).
pub(crate) fn file_dialog_start(
    first: bool,
    base_dir: Option<&Path>,
    last_dir: Option<&Path>,
    active_dir: Option<&Path>,
) -> Option<PathBuf> {
    let pick = if first {
        base_dir.or(active_dir).or(last_dir)
    } else {
        last_dir.or(active_dir)
    };
    pick.map(Path::to_path_buf)
}

#[cfg(test)]
mod file_start_tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// ★ 파일 창 모드(사용자 10-22 3차): 프로젝트 > 폴더 인자 > 파일 인자(첫 파일 폴더) > 홈 폴더 모드 · 프로젝트 닫으면 이전 모드.
    #[test]
    fn dialog_base_prefers_project_then_folder_then_file_then_home() {
        let proj = Path::new("D:/w/proj/x.nsql-project");
        let folder = Path::new("D:/w/folder");
        // 파일 인자는 절대화되므로 그 OS에서 절대인 경로로(CI mac/linux에서 `D:/…`가 상대 경로로 cwd가 붙던 결함 · 10-22).
        let scripts = std::env::temp_dir().join("w").join("scripts");
        let files = vec![scripts.join("a.sql")];
        let home = Path::new("C:/Users/me");
        assert_eq!(
            DialogBase::resolve(Some(proj), Some(folder), &files, Some(home)),
            Some(DialogBase::Project(PathBuf::from("D:/w/proj")))
        );
        // 프로젝트를 닫으면 = 기동 인자 기준으로 이전 모드.
        assert_eq!(
            DialogBase::resolve(None, Some(folder), &files, Some(home)),
            Some(DialogBase::Folder(PathBuf::from(folder)))
        );
        assert_eq!(
            DialogBase::resolve(None, None, &files, Some(home)),
            Some(DialogBase::File(scripts))
        );
        // 지정 없이 실행 = 홈 폴더 모드(사용자 10-22).
        assert_eq!(
            DialogBase::resolve(None, None, &[], Some(home)),
            Some(DialogBase::Folder(PathBuf::from(home)))
        );
        assert_eq!(DialogBase::resolve(None, None, &[], None), None);
        let b = DialogBase::Folder(PathBuf::from(home));
        assert!(matches!(b.label(), Msg::PlaceFolderDir));
        assert_eq!(b.key(), format!("folder:{}", home.display()));
        assert_ne!(
            DialogBase::Project(PathBuf::from("D:/w/proj")).key(),
            DialogBase::Folder(PathBuf::from("D:/w/proj")).key(),
            "같은 폴더라도 모드가 다르면 다른 열쇠"
        );
    }

    /// 조건별 독립 영향(첫 열기 · 모드 위치 · 마지막 위치 · 활성 탭 폴더).
    #[test]
    fn first_open_uses_mode_dir_then_last_dir_wins() {
        let b = Path::new("D:/w/base");
        let l = Path::new("D:/w/last");
        let a = Path::new("D:/w/active");
        let s = |first, bd: Option<&Path>, ld: Option<&Path>, ad: Option<&Path>| {
            file_dialog_start(first, bd, ld, ad)
        };
        // 첫 열기: 모드 위치 > 활성 탭 > 마지막 위치.
        assert_eq!(s(true, Some(b), Some(l), Some(a)), Some(PathBuf::from(b)));
        assert_eq!(s(true, None, Some(l), Some(a)), Some(PathBuf::from(a)));
        assert_eq!(s(true, None, Some(l), None), Some(PathBuf::from(l)));
        assert_eq!(s(true, None, None, None), None, "창 기본(홈)");
        // 그 뒤: 마지막 위치 > 활성 탭 — 모드 위치는 더 보지 않는다.
        assert_eq!(s(false, Some(b), Some(l), Some(a)), Some(PathBuf::from(l)));
        assert_eq!(s(false, Some(b), None, Some(a)), Some(PathBuf::from(a)));
        assert_eq!(s(false, Some(b), None, None), None);
    }
}
