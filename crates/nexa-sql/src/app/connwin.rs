//! App — 접속 창(로그인 목록·시험·프로필 관리 · docs/22).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// 접속 패널의 요청 → 워커/저장소.
    pub(crate) fn handle_conn_win_action(&mut self, a: ConnWinAction) {
        match a {
            ConnWinAction::Paint => {
                let ui_px = self.settings.font_px("ui.font_size");
                self.conn_win.paint(&self.ui_font, &self.theme, ui_px);
            }
            ConnWinAction::Panel(a) => self.handle_panel_action(a),
            ConnWinAction::Login(name) => self.login_profile(&name),
            ConnWinAction::TestProfile(name) => self.test_profile(&name),
            ConnWinAction::Delete(name) => self.delete_profile(&name),
            ConnWinAction::Duplicate(name) => self.duplicate_profile(&name),
            ConnWinAction::SetEnv(name, env) => self.set_profile_env_step(&name, env, false),
            ConnWinAction::CopyText(text) => {
                if !clipboard::write_text(&text) {
                    self.sess.status = t(Msg::ErrClipboard).into();
                }
            }
        }
    }

    /// 토스트 [되돌리기](`profile.undo:<이름>`) — `.deleted/`에서 제자리로(같은 이름이 다시 생겼으면 안내만).
    pub(crate) fn undo_delete_profile(&mut self, name: &str) {
        match Vault::open_default().and_then(|v| v.restore(name)) {
            Ok(true) => {
                self.sess.status = tf(Msg::StProfileRestored, &[name]);
                self.conn_win.refresh_profiles(Some(name));
            }
            Ok(false) => self.sess.status = tf(Msg::StArgProfileMissing, &[name]),
            Err(e) => self.sess.status = e.to_string(),
        }
        self.conn_win.redraw();
        self.redraw();
    }

    /// ★ 프로필 내보내기/가져오기(T-31b · D-459): File 메뉴 → 파일 창(`FilePurpose::ProfilesFile` · Save = 내보내기 · Open = 가져오기).
    pub(crate) fn profiles_export_dialog(&mut self) {
        self.file_purpose = FilePurpose::ProfilesFile;
        self.open_file_dlg = Some(PickerMode::Save);
    }

    pub(crate) fn profiles_import_dialog(&mut self) {
        self.file_purpose = FilePurpose::ProfilesFile;
        self.open_file_dlg = Some(PickerMode::Open);
    }

    /// 전부 내보내기(비밀번호 제외 · 볼트 `export_text`) — 결과는 상태줄 + 토스트.
    pub(crate) fn profiles_export_to(&mut self, path: &Path) {
        let r = Vault::open_default()
            .and_then(|v| v.export_text(&[]))
            .and_then(|text| {
                let n = text.matches("\nname=").count();
                std::fs::write(path, text).map(|()| n)
            });
        self.sess.status = match r {
            Ok(n) => tf(
                Msg::StProfilesExported,
                &[&n.to_string(), &nexa_fs::path::display(path)],
            ),
            Err(e) => tf(Msg::ErrProfilesFile, &[&e.to_string()]),
        };
        self.toasts.push(
            toast::ToastKind::Info,
            t(Msg::MnProfilesExport),
            self.sess.status.clone(),
        );
        self.redraw();
    }

    /// 가져오기(같은 이름은 건너뜀 · 덮어쓰기는 CLI `--overwrite`) — 결과는 상태줄 + 토스트 + 접속 창 목록 갱신.
    pub(crate) fn profiles_import_from(&mut self, path: &Path) {
        let r = std::fs::read_to_string(path)
            .and_then(|text| Vault::open_default().and_then(|v| v.import_text(&text, false)));
        self.sess.status = match r {
            Ok(rep) => tf(
                Msg::StProfilesImported,
                &[
                    &rep.added.to_string(),
                    &rep.replaced.to_string(),
                    &rep.skipped.len().to_string(),
                ],
            ),
            Err(e) => tf(Msg::ErrProfilesFile, &[&e.to_string()]),
        };
        self.toasts.push(
            toast::ToastKind::Info,
            t(Msg::MnProfilesImport),
            self.sess.status.clone(),
        );
        self.conn_win.refresh_profiles(None);
        self.conn_win.redraw();
        self.redraw();
    }

    pub(crate) fn open_conn_window(&mut self, el: &ActiveEventLoop) {
        // ★ 지운 프로필 보관 정리(T-31b · 설정 `connect.deleted_keep_days` · 창을 열 때 1회 · 비용 = 폴더 하나 나열).
        let keep = self.settings.int("connect.deleted_keep_days").max(0) as u64;
        let _ = Vault::open_default().and_then(|v| v.purge_deleted(keep));
        let over = self.window.as_ref().and_then(|w| {
            let p = w.outer_position().ok()?;
            let sz = w.outer_size();
            Some((p.x, p.y, sz.width, sz.height))
        });
        let owner = self.window.clone();
        self.conn_win.open(
            el,
            theme::window_theme(self.settings.theme_mode()),
            over,
            owner.as_deref(),
        );
        if let (Some(o), Some(c)) = (owner.as_deref(), self.conn_win.window()) {
            winfocus::attach_child(o, c);
        }
    }

    /// 로그인 목록 더블클릭/Enter — 저장소에서 읽어 폼에 채우고 바로 접속.
    /// 행 테스트 버튼 — 폼을 건드리지 않고 저장소 스펙으로 접속만 해 본다. 결과는 행 버튼 표시로.
    /// ★ 접속 테스트 시작 — 요청당 스레드(순차 워커·`busy`와 무관 · 실패 서버 타임아웃이 다른 테스트를 막지 않는다 · 사용자 09-14).
    /// 같은 프로필이 이미 테스트 중이면 무시.
    pub(crate) fn start_test(&mut self, name: &str, spec: ConnectSpec) {
        if self.conn_win.test_mark(name) == Some(TestMark::Testing) {
            return;
        }
        self.sess.status = t(Msg::StTesting).into();
        self.conn_win.set_test_mark(name, TestMark::Testing);
        self.panel_op = Some((name.to_string(), ConnState::Testing));
        if self.conn_win.panel.profile_name() == name {
            self.conn_win.panel.set_state(ConnState::Testing);
        }
        // 동시 상한·큐를 거친다(초과분은 대기 · 표시는 진행 중과 같은 노란 고리).
        self.attempt_queue.push_back(Attempt::Test {
            name: name.to_string(),
            spec,
        });
        self.dispatch_attempts();
        self.conn_win.redraw();
    }

    /// 큐에서 시도를 꺼내 상한까지 시작한다 — 결과가 올 때마다 다시 부른다.
    pub(crate) fn dispatch_attempts(&mut self) {
        while self.attempts_inflight < self.attempts_max {
            let Some(a) = self.attempt_queue.pop_front() else {
                break;
            };
            self.attempts_inflight += 1;
            // 시도 자체를 신호등 대상으로 기록(성공 여부 무관 · 사용자 09-16).
            match &a {
                Attempt::Test { name, .. } | Attempt::Connect { name, .. } => {
                    self.conn_win.mark_attempted(name);
                }
            }
            match a {
                Attempt::Test { name, spec } => {
                    let proxy = self.wake_proxy.clone();
                    worker::spawn_test(
                        name,
                        spec,
                        DEFAULT_DIALECT,
                        self.tests_tx.clone(),
                        Box::new(move || {
                            let _ = proxy.send_event(Wake);
                        }),
                    );
                }
                Attempt::Connect {
                    name: a_name,
                    spec,
                    reconnect_same,
                } => {
                    // 접속 창의 대상 세션(docs/52 §2): 공유 모드 = 기본 공유 세션(활성 탭이 전용이어도) · 개별 모드 = 활성 탭의 세션.
                    let Some(target) = self.login_place(&spec) else {
                        self.attempts_inflight = self.attempts_inflight.saturating_sub(1);
                        // 자리를 못 잡았다(세션 바쁨·상한) — 막을 걷는다(사유는 login_place가 상태줄에).
                        self.conn_win.veil_end(&a_name);
                        continue;
                    };
                    self.conn_win.veil_phase(&a_name, t(Msg::VeilConnecting));
                    let profile = a_name.clone();
                    self.with_sess(target, |a| {
                        a.sess.profile = profile;
                        a.sess.busy = true;
                        a.sess.attempt_inflight = true;
                        a.sess.user_disconnected = false;
                        a.sess.idle_closed = false;
                        a.sess.status = tf(Msg::StConnecting, &[&spec.redacted()]);
                        a.sess.last_spec = Some(spec.clone());
                        a.sess.spec = Some(spec.clone());
                        // 접속 창으로 새로 붙는다 = 유형은 프로필(폼)의 값 — 임시 표식 해제.
                        a.sess.env_temp = false;
                        a.sess.touch();
                        // 자리는 `login_place`가 확인했다(바쁜 세션·상한이면 위에서 돌아갔다).
                        let pass = a.sess.pass_queued("login_place");
                        a.sess.submit(
                            pass,
                            worker::Cmd::ConnectSpec {
                                spec,
                                reconnect_same,
                            },
                        );
                    });
                }
            }
        }
    }

    /// 시도 하나가 끝났다(테스트 결과 · 접속 성공/실패) — 슬롯을 비우고 큐를 이어 간다.
    pub(crate) fn attempt_done(&mut self) {
        self.attempts_inflight = self.attempts_inflight.saturating_sub(1);
        self.dispatch_attempts();
    }

    fn test_profile(&mut self, name: &str) {
        match Vault::open_default().and_then(|v| v.get(name)) {
            Ok(Some(spec)) => {
                let spec = self.conn_win.with_session_pw(name, spec);
                // 행 Test = 행 선택 + (폼이 펼쳐져 있으면) 폼에 채움 + 폼 Test와 동일 경로(사용자 09-14 "두 행위 동일").
                self.conn_win.select_by_name(name);
                if self.conn_win.is_detail_open() && self.conn_win.panel.profile_name() != name {
                    self.handle_panel_action(PanelAction::LoadProfile(name.to_string()));
                }
                self.start_test(name, spec);
            }
            Ok(None) => self.sess.status = tf(Msg::StTestFailed, &[name]),
            Err(e) => self.sess.status = tf(Msg::StTestFailed, &[&e.to_string()]),
        }
        self.conn_win.redraw();
    }

    pub(crate) fn login_profile(&mut self, name: &str) {
        // (바쁜 세션 판정은 시도를 보낼 때 `login_place`가 한다 — 공유 연결이 여럿이라 대상은 스펙을 봐야 정해진다.)
        if self.conn_win.is_testing(name) {
            self.sess.status = t(Msg::StTesting).into();
            return;
        }
        match Vault::open_default().and_then(|v| v.get(name)) {
            Ok(Some(spec)) => {
                let spec = self.conn_win.with_session_pw(name, spec);
                let vars = crate::connect::profile_vars(name);
                self.conn_win.panel.fill(name, &spec, vars);
                self.conn_win.panel.set_state(ConnState::Idle);
                if let Some(a) = self.conn_win.panel.connect_action() {
                    self.handle_panel_action(a);
                }
            }
            Ok(None) => self
                .conn_win
                .panel
                .set_state(ConnState::Failed(name.to_string())),
            Err(e) => self
                .conn_win
                .panel
                .set_state(ConnState::Failed(e.to_string())),
        }
        self.conn_win.redraw();
    }

    /// 우클릭 Duplicate — `<이름>_Copied`(있으면 `_Copied2`…)로 저장(비밀번호 봉투 포함).
    /// 목록 우클릭 메뉴의 접속 유형 — 저장소의 그 프로필만 고친다(비밀번호 봉투 포함 그대로 다시 쓴다). 지금 붙어 있는 세션이
    /// 그 프로필이면 세션의 표식도 바로 바꾼다(다시 접속할 필요 없음).
    /// 프로필 유형(영속)이 바뀌었다 — 그 프로필로 붙은 세션의 표식도 바로 맞춘다. 단 세션에서 **임시로** 바꾼 유형은
    /// 사용자가 그 세션에 명시한 값이므로 덮지 않는다(사용자 10-01).
    pub(crate) fn apply_profile_env(&mut self, name: &str, env: Option<nsql_script::ConnEnv>) {
        let ids: Vec<u64> = self
            .all_sess()
            .filter(|s| s.profile == name && !s.env_temp)
            .map(|s| s.id)
            .collect();
        for id in ids {
            self.with_sess(id, |a| {
                if let Some(sp) = a.sess.spec.as_mut() {
                    sp.env = env;
                }
                if let Some(sp) = a.sess.last_spec.as_mut() {
                    sp.env = env;
                }
                // ★ 서버 유형 변경 게이트(10-15): 그 세션의 그리드까지(프로필 편집도 한 통로).
                a.announce_env_change();
            });
        }
        self.sess_ui_dirty = true;
    }

    /// ★ 저장된 프로필의 유형 변경(목록 우클릭 메뉴 · T-357 G8): **운영을 다른 유형으로 내릴 때**는 2단 — 첫 선택은 무장만
    /// (상태줄 + 토스트 [실행] 3초 · 폼의 유형 칸은 저장본으로 되돌림) · 3초 안에 같은 항목을 다시 고르거나 토스트 [실행]
    /// (`profile.env_force:<유형>:<이름>` = `forced`)이면 저장. 판정 = `sessions::profile_env_step`(세션 유형 해제 E4와 같은 설정 `run.prod_confirm`).
    pub(crate) fn set_profile_env_step(
        &mut self,
        name: &str,
        env: Option<nsql_script::ConnEnv>,
        forced: bool,
    ) {
        use crate::sessions::ProfileEnvStep;
        const WINDOW: Duration = Duration::from_secs(3);
        let cur = match Vault::open_default().and_then(|v| v.get(name)) {
            Ok(Some(spec)) => spec.env,
            Ok(None) => return,
            Err(e) => {
                self.sess.status = e.to_string();
                self.redraw();
                return;
            }
        };
        let env_name = env.map_or("none", nsql_script::ConnEnv::as_str);
        let key = nexa_fs::watch::content_hash(format!("profile.env:{env_name}:{name}").as_bytes());
        let armed_same = self
            .profile_env_arm
            .is_some_and(|(k, at)| k == key && at.elapsed() <= WINDOW);
        let step = crate::sessions::profile_env_step(
            cur,
            env,
            self.settings.flag("run.prod_confirm"),
            armed_same,
            forced,
        );
        match step {
            ProfileEnvStep::Noop => {
                self.profile_env_arm = None;
            }
            ProfileEnvStep::Arm => {
                self.profile_env_arm = Some((key, Instant::now()));
                // 메뉴가 폼의 유형 칸을 먼저 새 값으로 맞춰 두었다 → 아직 저장하지 않았으니 저장본으로 되돌린다.
                self.conn_win.panel.set_env_if_loaded(name, cur);
                let line = tf(
                    Msg::StProdEnvConfirm,
                    &[&super::drop::env_label(cur), &super::drop::env_label(env)],
                );
                self.sess.status = line.clone();
                self.toasts.push_button_timed(
                    toast::ToastKind::Error,
                    t(Msg::StProdConfirmTitle),
                    line,
                    t(Msg::MnRun),
                    &format!("profile.env_force:{env_name}:{name}"),
                    WINDOW,
                );
                self.conn_win.redraw();
                self.redraw();
            }
            ProfileEnvStep::Apply => {
                self.profile_env_arm = None;
                // 강제(토스트) 길은 메뉴를 거치지 않았다 → 폼의 유형 칸을 여기서 맞춘다.
                self.conn_win.panel.set_env_if_loaded(name, env);
                self.set_profile_env(name, env);
            }
        }
    }

    fn set_profile_env(&mut self, name: &str, env: Option<nsql_script::ConnEnv>) {
        let r = Vault::open_default().and_then(|v| {
            let Some(mut spec) = v.get(name)? else {
                return Ok(false);
            };
            spec.env = env;
            v.save(name, &spec)?;
            Ok(true)
        });
        match r {
            Ok(true) => {
                self.sess.status = tf(Msg::StEnvSet, &[name, t(super::drop::env_menu_msg(env))]);
                self.conn_win.refresh_profiles(Some(name));
                self.apply_profile_env(name, env);
            }
            Ok(false) => {}
            Err(e) => self.sess.status = e.to_string(),
        }
        self.conn_win.redraw();
        self.redraw();
    }

    fn duplicate_profile(&mut self, name: &str) {
        let r = Vault::open_default().and_then(|v| {
            let Some(spec) = v.get(name)? else {
                return Ok(None);
            };
            let names: Vec<String> = v.list()?.into_iter().map(|p| p.name).collect();
            let mut new = format!("{name}_Copied");
            let mut n = 2;
            while names.contains(&new) {
                new = format!("{name}_Copied{n}");
                n += 1;
            }
            if !nsql_vault::is_profile_name(&new) {
                return Ok(None);
            }
            v.save(&new, &spec)?;
            // 프로필 변수도 함께 복제(T-153 후속 10-27).
            let vars = v.vars(name).unwrap_or_default();
            if !vars.is_empty() {
                v.set_vars(&new, &vars)?;
            }
            Ok(Some(new))
        });
        match r {
            Ok(Some(new)) => {
                self.sess.status = tf(Msg::WkProfileSaved, &[&new, ""]);
                self.conn_win.refresh_profiles(Some(&new));
            }
            Ok(None) => self.sess.status = t(Msg::ErrProfileName).into(),
            Err(e) => self.sess.status = e.to_string(),
        }
        self.conn_win.redraw();
    }

    fn delete_profile(&mut self, name: &str) {
        // ★ T-31b(11-04): 삭제 = `profiles/.deleted/`로 이동(설정 `connect.deleted_keep_days` 보관) + 토스트 [되돌리기](북마크 되돌리기와 같은 꼴 · 10초).
        let days = self.settings.int("connect.deleted_keep_days").max(0) as u64;
        match Vault::open_default().and_then(|v| v.remove(name)) {
            Ok(_) => {
                self.sess.status = tf(Msg::StProfileDeletedUndo, &[name, &days.to_string()]);
                self.panel_results.remove(name.trim());
                self.toasts.push_button_timed(
                    toast::ToastKind::Info,
                    tf(Msg::StProfileDeleted, &[name]),
                    self.sess.status.clone(),
                    t(Msg::BtnUndo),
                    &format!("profile.undo:{name}"),
                    Duration::from_secs(10),
                );
            }
            Err(e) => self.sess.status = e.to_string(),
        }
        // 인접 항목 자동 선택 · 폼이 펼쳐져 있으면 그 항목으로 갱신(비면 New 상태).
        if let Some(next) = self.conn_win.after_delete() {
            self.handle_panel_action(PanelAction::LoadProfile(next));
        }
        self.redraw();
    }
}
