//! App — ★ 객체 삭제 흐름(10-01 · 사용자 "탐색기 우클릭 삭제 · 모달 확인 · 백업 후 삭제 · 운영은 백업 실패 시 삭제 금지"):
//!
//! 탐색기 ▸ Delete… → `DropReq`(객체 · 서버 · 프로필 · 유형 · DROP 문) → 모달 `DropWin`(정보 + 2단 타임아웃 삭제 버튼)
//!   → Proceed → [`backup.object_drop` 켬 · 114 §7-2] DDL 생성 요청(탐색기 메타 세션 · `GenWhat::Ddl` 전체) → 파일 백업(`backups::write_drop`)
//!       → 성공 = DROP 실행 · 실패 = 운영(Prod) 접속이면 Blocked(삭제 안 함) · 아니면 BackupFailed(백업 없이 삭제 = 다시 타임아웃 재확인)
//!   → DROP = 그 서버의 세션으로 `run_text_whole`(Output · 트랜잭션 로그 · DDL 감지 → 탐색기 갱신 = 보통 실행과 같은 길).
//! 결정(권장안 · 10-01): D-240 백업 폴더 `<설정>/backups/drop/`(10-15 D-302/305 = `backups/objects/` · `backup.object_days`·`_keep`) · D-241 DROP 문은 옵션 없는 보수형(CASCADE/PURGE
//! 없음 · 종속이 있으면 서버 오류를 그대로) · D-242 삭제 세션 = 그 서버의 공유 세션(없으면 전용) · D-245 타임아웃 = `login.delete_confirm_ms`.
use crate::drop_win::{DropAction, DropPhase};
use crate::*;

/// 삭제 요청(창이 열리기 전 · 흐름 내내 유지).
#[derive(Clone, Debug)]
pub(crate) struct DropReq {
    pub owner: nsql_catalog::ObjectInfo,
    pub server: Option<ConnectSpec>,
    pub profile: String,
    pub env: Option<nsql_script::ConnEnv>,
    pub dialect: Dialect,
    pub sql: String,
    /// 백업 파일(성공했을 때).
    pub backup: Option<PathBuf>,
}

impl App {
    /// 그 서버로 쓰기 문장을 보낼 세션의 (방언 · 현재 DB) — [`App::drop_execute`]와 같은 고르기. 세션이 없으면 `None`.
    pub(crate) fn exec_db(
        &self,
        server: Option<&ConnectSpec>,
    ) -> Option<(nsql_core::Dialect, Option<String>)> {
        let of = |s: &Sess| {
            (
                s.dialect,
                s.current_db.clone().or_else(|| s.default_unit.clone()),
            )
        };
        match server {
            Some(spec) => self
                .all_sess()
                .filter(|s| !s.closing && s.connected)
                .find(|s| {
                    s.spec
                        .as_ref()
                        .is_some_and(|have| worker::same_server(have, spec))
                })
                .map(of),
            None => Some(of(&self.sess)),
        }
    }

    /// ★ 다른 DB 의 객체인가(`sessions::other_db`) — 그렇다면 안내 글을 돌려준다(SQL Server · 사용자 12-30 "막고 안내").
    /// `obj_db` 가 빈 글이면 탐색기 칸의 현재 DB 로 본다(스키마 트리의 객체는 칸의 DB 것 — 같은 서버의 다른 세션이
    /// 다른 DB 에 서 있으면 여기서 걸린다). 실행할 세션이 없으면 `None`(뒤 단계가 "세션 없음"으로 알린다).
    pub(crate) fn other_db_msg(
        &self,
        label: &str,
        obj_db: &str,
        server: Option<&ConnectSpec>,
    ) -> Option<String> {
        let (dialect, sess_db) = self.exec_db(server)?;
        let obj_db = if obj_db.is_empty() {
            self.explorer.current_db(server).unwrap_or_default()
        } else {
            obj_db.to_string()
        };
        sessions::other_db(dialect, &obj_db, sess_db.as_deref()).then(|| {
            tf(
                nsql_i18n::area::ExplorerFilterMsg::StOtherDb.msg(),
                &[label, &obj_db],
            )
        })
    }

    /// 위 판정 + 알림(상태줄 · 경고 토스트 · 로그 한 줄 `[otherdb] blocked …`) — true = 막았다(호출한 쪽은 아무것도 보내지 않는다).
    pub(crate) fn other_db_blocked(
        &mut self,
        what: &str,
        label: &str,
        obj_db: &str,
        server: Option<&ConnectSpec>,
    ) -> bool {
        let Some(msg) = self.other_db_msg(label, obj_db, server) else {
            return false;
        };
        self.log_win.push(nsql_log::LogEntry::new(
            nsql_log::LogKind::Error,
            format!("[otherdb] blocked {what} {label} db={obj_db}"),
        ));
        self.toasts
            .push(toast::ToastKind::Warn, label.to_string(), msg.clone());
        self.sess.status = msg;
        self.redraw();
        true
    }

    /// 탐색기 메뉴 "Delete…" → 요청을 만들고 창 열기를 예약(창은 `about_to_wait`에서).
    pub(crate) fn drop_request(
        &mut self,
        owner: nsql_catalog::ObjectInfo,
        server: Option<ConnectSpec>,
    ) {
        // ★ 다른 DB 의 객체는 삭제하지 않는다 — 문장이 현재 DB 의 같은 이름 객체에 닿는다(창을 열기 전에 막는다).
        if self.other_db_blocked(
            "drop",
            &format!("{}.{}", owner.schema, owner.name),
            &owner.db,
            server.as_ref(),
        ) {
            return;
        }
        let dialect = server
            .as_ref()
            .and_then(|s| s.dialect)
            .unwrap_or(self.sess.dialect);
        let Some(sql) = nsql_catalog::drop_sql(dialect, &owner) else {
            self.sess.status = tf(Msg::DropUnsupported, &[owner.kind.code()]);
            self.log_win.push(nsql_log::LogEntry::new(
                nsql_log::LogKind::Info,
                format!(
                    "[drop] unsupported {}.{} ({})",
                    owner.schema,
                    owner.name,
                    owner.kind.code()
                ),
            ));
            self.redraw();
            return;
        };
        // 자체 시험·사고 추적용 한 줄(10-15 · 삭제 창 E2E).
        self.log_win.push(nsql_log::LogEntry::new(
            nsql_log::LogKind::Info,
            format!(
                "[drop] request {}.{} ({}) sql={sql}",
                owner.schema,
                owner.name,
                owner.kind.code()
            ),
        ));
        // 프로필 이름·유형 = 그 서버에 붙은 세션(공유 우선)에서 · 없으면 접속 창 목록의 같은 서버 프로필.
        let (profile, env) = self.server_profile_env(server.as_ref());
        self.drop_req = Some(DropReq {
            owner,
            server,
            profile,
            env,
            dialect,
            sql,
            backup: None,
        });
        self.open_drop = true;
        self.redraw();
    }

    /// 창 열기(`about_to_wait` · `open_drop` 깃발) — 메인 창의 자식 모달.
    pub(crate) fn open_drop_window(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        let Some(req) = self.drop_req.clone() else {
            return;
        };
        let lines = self.drop_lines(&req);
        let timeout = self
            .settings
            .int("login.delete_confirm_ms")
            .clamp(1000, 60_000) as u64;
        let owner = self.window.clone();
        let was_open = self.drop_win.is_open();
        self.drop_win.open(
            el,
            theme::window_theme(self.settings.theme_mode()),
            owner.as_deref(),
            lines,
            timeout,
        );
        if !was_open {
            if let (Some(o), Some(c)) = (owner.as_deref(), self.drop_win.window()) {
                winfocus::attach_child(o, c);
            }
        }
        self.sync_modal();
    }

    /// 그 서버에 붙은 세션의 프로필 이름 · 접속 유형(없으면 빈 값 · None).
    fn server_profile_env(
        &self,
        server: Option<&ConnectSpec>,
    ) -> (String, Option<nsql_script::ConnEnv>) {
        let Some(spec) = server else {
            return (
                self.sess.profile.clone(),
                self.sess.spec.as_ref().and_then(|s| s.env),
            );
        };
        let found = self
            .all_sess()
            .filter(|s| !s.closing)
            .find(|s| {
                s.spec
                    .as_ref()
                    .is_some_and(|have| worker::same_server(have, spec))
            })
            .map(|s| (s.profile.clone(), s.spec.as_ref().and_then(|x| x.env)));
        found.unwrap_or_else(|| (String::new(), spec.env))
    }

    /// 창에 보일 정보 줄.
    pub(crate) fn drop_lines(&self, r: &DropReq) -> Vec<(String, String)> {
        let o = &r.owner;
        let env = env_label(r.env);
        let server = r
            .server
            .as_ref()
            .map(ConnectSpec::connection_string)
            .unwrap_or_else(|| self.sess.desc.clone());
        let mut v = vec![
            (
                t(Msg::DropRowServer).to_string(),
                format!("{} · {}", r.profile, server),
            ),
            (t(Msg::DropRowEnv).to_string(), env),
            (
                t(Msg::DropRowObject).to_string(),
                format!("{}.{}", o.schema, o.name),
            ),
            (
                t(Msg::DropRowKind).to_string(),
                o.kind.code().to_ascii_uppercase(),
            ),
        ];
        if !o.status.is_empty() {
            v.push((t(Msg::DropRowStatus).to_string(), o.status.clone()));
        }
        if !o.modified.is_empty() {
            v.push((t(Msg::DropRowModified).to_string(), o.modified.clone()));
        }
        if !o.extra.is_empty() {
            v.push((t(Msg::DropRowExtra).to_string(), o.extra.clone()));
        }
        v.push((t(Msg::DropRowStatement).to_string(), r.sql.clone()));
        let backup = if self.settings.flag("backup.object_drop") {
            tf(
                Msg::DropRowBackupOn,
                &[&self.settings.int("backup.object_days").to_string()],
            )
        } else {
            t(Msg::DropRowBackupOff).to_string()
        };
        v.push((t(Msg::DropRowBackup).to_string(), backup));
        v
    }

    /// 창 사건 처리(이벤트 루프에서).
    pub(crate) fn drop_action(&mut self, a: DropAction) {
        match a {
            DropAction::Paint => {
                let ui_px = self.settings.font_px("ui.font_size");
                self.drop_win.paint(&self.ui_font, &self.theme, ui_px);
            }
            DropAction::Close => {
                self.drop_win.close();
                self.drop_req = None;
                self.drop_backup_wait = None;
                self.sync_modal();
                self.redraw();
            }
            DropAction::Proceed => self.drop_proceed(),
            DropAction::ProceedNoBackup => {
                self.output_push(
                    self.editors.active_id(),
                    crate::output::OutKind::Warn,
                    t(Msg::DropNoBackupWarn),
                );
                self.drop_execute();
            }
            DropAction::None => {}
        }
    }

    /// 삭제 재확인 발화: 백업 켬 = DDL 요청 · 끔 = 바로 실행.
    fn drop_proceed(&mut self) {
        let Some(req) = self.drop_req.clone() else {
            return;
        };
        if !self.settings.flag("backup.object_drop") {
            self.drop_execute();
            return;
        }
        self.drop_win.set_phase(DropPhase::Backing);
        let Some(server) = req.server.clone() else {
            self.drop_backup_failed(t(Msg::DropBackupNoServer).to_string());
            return;
        };
        let mut opts = gen_opts_from(&self.settings);
        opts.full_ddl = true;
        opts.qualified = true;
        self.drop_backup_wait =
            self.explorer
                .gen_object_on(&server, req.owner, nsql_catalog::GenWhat::Ddl, opts);
        if self.drop_backup_wait.is_none() {
            self.drop_backup_failed(t(Msg::DropBackupNoServer).to_string());
        }
    }

    /// DDL 생성 결과가 삭제 백업용이면 가로챈다(`ExplorerAction::Preview`) — true = 가로챘다.
    pub(crate) fn drop_take_backup(
        &mut self,
        spec: &nsql_catalog::GenSpec,
        r: &Result<String, String>,
        server: Option<&ConnectSpec>,
    ) -> bool {
        // 보낸 요청 · 보낸 칸과 그대로 같은 응답만(T-592 · `GenWait`).
        if !self
            .drop_backup_wait
            .as_ref()
            .is_some_and(|w| w.matches(spec, server))
        {
            return false;
        }
        self.drop_backup_wait = None;
        match r {
            Ok(text) => {
                let Some(req) = self.drop_req.clone() else {
                    return true;
                };
                match backups::write_object(
                    &req.profile,
                    &req.owner,
                    &req.dialect.to_string(),
                    "drop",
                    text,
                ) {
                    Ok(path) => {
                        self.drop_win
                            .push_line(t(Msg::DropRowBackupFile), path.display().to_string());
                        if let Some(r) = self.drop_req.as_mut() {
                            r.backup = Some(path.clone());
                        }
                        self.output_push(
                            self.editors.active_id(),
                            crate::output::OutKind::Info,
                            &tf(Msg::DropBackupOk, &[&path.display().to_string()]),
                        );
                        self.objbk_prune(false);
                        self.drop_execute();
                    }
                    Err(e) => self.drop_backup_failed(e),
                }
            }
            Err(e) => self.drop_backup_failed(e.clone()),
        }
        true
    }

    /// 백업 실패: 운영 접속 = 삭제 금지(Blocked) · 그 밖 = 백업 없이 삭제 재확인(BackupFailed).
    fn drop_backup_failed(&mut self, e: String) {
        let prod = self
            .drop_req
            .as_ref()
            .is_some_and(|r| r.env == Some(nsql_script::ConnEnv::Prod));
        self.output_push(
            self.editors.active_id(),
            crate::output::OutKind::Error,
            &tf(Msg::DropBackupFailed, &[&e]),
        );
        if prod {
            self.drop_win
                .set_phase(DropPhase::Blocked(t(Msg::DropProdBlocked).to_string()));
            self.toasts.push(
                toast::ToastKind::Error,
                t(Msg::DropWinTitle).to_string(),
                t(Msg::DropProdBlocked).to_string(),
            );
        } else {
            self.drop_win.set_phase(DropPhase::BackupFailed(e));
        }
        self.redraw();
    }

    /// DROP 문을 그 서버의 세션으로 보낸다(보통 실행과 같은 길 = Output · 트랜잭션 로그 · DDL 감지).
    fn drop_execute(&mut self) {
        let Some(req) = self.drop_req.clone() else {
            return;
        };
        let sid = match req.server.as_ref() {
            Some(spec) => self
                .all_sess()
                .filter(|s| !s.closing && s.connected)
                .find(|s| {
                    s.spec
                        .as_ref()
                        .is_some_and(|have| worker::same_server(have, spec))
                })
                .map(|s| s.id),
            None => Some(self.sess.id),
        };
        let Some(sid) = sid else {
            self.drop_win
                .set_phase(DropPhase::Blocked(t(Msg::DropNoSession).to_string()));
            return;
        };
        // ★ 창이 떠 있는 동안 세션의 DB 가 바뀌었을 수 있다(다른 탭의 `USE`) — 보내기 직전에 한 번 더 본다.
        if let Some(msg) = self.other_db_msg(
            &format!("{}.{}", req.owner.schema, req.owner.name),
            &req.owner.db,
            req.server.as_ref(),
        ) {
            self.log_win.push(nsql_log::LogEntry::new(
                nsql_log::LogKind::Error,
                format!(
                    "[otherdb] blocked drop-execute {}.{} db={}",
                    req.owner.schema, req.owner.name, req.owner.db
                ),
            ));
            self.drop_win.set_phase(DropPhase::Blocked(msg));
            return;
        }
        let sql = req.sql.clone();
        let (kind, name) = (
            req.owner.kind.code().to_ascii_uppercase(),
            format!("{}.{}", req.owner.schema, req.owner.name),
        );
        let ed = self.editors.active_id();
        self.output_push(
            ed,
            crate::output::OutKind::Warn,
            &tf(Msg::DropRunning, &[&kind, &name, &sql]),
        );
        // ★ 114 G6(10-15): 운영 접속이면 `run_text_in`의 2단 확인이 첫 호출을 **무장만** 하고 돌려보내는데 종전 코드는 늘 true →
        //   창은 "전송됨"인데 DROP은 안 갔다. 삭제 창의 모달 2단이 이미 확인이므로 한 번짜리 깃발로 건너뛰고(백업도 이 창이 이미
        //   했으므로 백업 게이트도 건너뜀), 실제 시작 여부는 세션 `busy`로 본다. 깃발은 어느 길이든 여기서 지운다.
        let sent = self
            .with_sess(sid, |a| {
                if !a.gate_open() {
                    return false;
                }
                a.prod_confirmed_once = true;
                a.objbk_skip_once = true;
                a.hold_skip_once = true;
                a.run_text_whole(sql.clone());
                a.prod_confirmed_once = false;
                a.objbk_skip_once = false;
                a.hold_skip_once = false;
                a.sess.busy
            })
            .unwrap_or(false);
        if sent {
            self.sess_ui_dirty = true;
            self.drop_win
                .set_phase(DropPhase::Done(tf(Msg::DropSent, &[&kind, &name])));
            self.sess.status = tf(Msg::DropSent, &[&kind, &name]);
        } else {
            self.drop_win
                .set_phase(DropPhase::Blocked(t(Msg::DropSessionBusy).to_string()));
        }
        self.redraw();
    }

    /// 자체 시험 덤프(`drop.dump:`).
    pub(crate) fn drop_dump(&self) -> String {
        let mut s = self.drop_win.dump();
        if let Some(r) = &self.drop_req {
            s.push_str(&format!("sql={}\nbackup={:?}\n", r.sql, r.backup));
        }
        s
    }

    // ── 서버 유형 · 접속 정보(10-01 · 사용자 "CONNECT 한 경우 유형 지정 불가 → 접속 중 유형 지정 명령 · 접속 정보 Output 출력")

    /// 지금 탭 세션의 서버 유형을 **임시로** 바꾼다(사용자 10-01 — 영속 = 프로필 편집뿐 · 세션 연결 뒤 변경과 편집기 탭
    /// `CONNTYPE`은 임시 · D-243 정정). 세션 스펙과 재접속용 `last_spec`만 바꾸고 저장소는 건드리지 않는다.
    pub(crate) fn set_session_env(&mut self, env: Option<nsql_script::ConnEnv>) {
        let Some(spec) = self.sess.spec.as_mut() else {
            self.sess.status = t(Msg::ExpNotConnected).into();
            self.redraw();
            return;
        };
        // 같은 값 = 변경 없음(임시 표식도 건드리지 않는다 · 사용자 10-01).
        if spec.env == env {
            let line = tf(Msg::OutSessEnvSame, &[&self.sess.desc, &env_label(env)]);
            self.sess.status = line.clone();
            self.output_push(
                self.editors.active_id(),
                crate::output::OutKind::Info,
                &line,
            );
            self.redraw();
            return;
        }
        spec.env = env;
        if let Some(ls) = self.sess.last_spec.as_mut() {
            ls.env = env;
        }
        self.sess.env_temp = true;
        // ★ 서버 유형 변경 게이트(10-15): 그리드 읽기 전용 재판정 · 상태 표시 · 도구줄 — 한 통로.
        self.announce_env_change();
        let label = env_label(env);
        let line = tf(Msg::OutSessEnvSet, &[&self.sess.desc, &label]);
        self.sess.status = line.clone();
        self.output_push(
            self.editors.active_id(),
            crate::output::OutKind::Info,
            &line,
        );
        self.sess_ui_dirty = true;
        self.redraw();
    }

    /// ★ 팔레트·세션 메뉴에서 유형 변경(10-01 · 사용자): **운영 → 다른 유형**은 2단(3초 안에 같은 항목을 다시 고르면 진행 ·
    /// 편집기 실행의 2단 확인 관례 · 토스트 + 상태줄 + Output 한 줄) · 그 밖은 바로. 판정 = `sessions::env_change_needs_confirm`.
    pub(crate) fn set_session_env_guarded(&mut self, env: Option<nsql_script::ConnEnv>) {
        let cur = self.sess.spec.as_ref().and_then(|sp| sp.env);
        if crate::sessions::env_change_needs_confirm(
            cur,
            env,
            self.settings.flag("run.prod_confirm"),
        ) {
            let key =
                nexa_fs::watch::content_hash(format!("sess.env:{}", env_label(env)).as_bytes());
            let armed = self
                .sess
                .prod_armed
                .is_some_and(|(k, at)| k == key && at.elapsed() <= Duration::from_secs(3));
            if !armed {
                self.sess.prod_armed = Some((key, Instant::now()));
                self.sess.prod_arm_win = Duration::from_secs(3);
                self.sess.prod_arm_tool = false;
                self.prod_arm_ui();
                let line = tf(Msg::StProdEnvConfirm, &[&env_label(cur), &env_label(env)]);
                self.sess.status = line.clone();
                // ★ 토스트 안 빨간 [실행] 버튼(사용자 10-08) = 3초 안에 다시 고르는 대신 한 번에 진행(`sess.env_force:<유형>`).
                // ★ [실행] 버튼 = 3초 마감 게이지(10-23 2단 통일 · 로그인 Delete 모양).
                self.toasts.push_button_timed(
                    crate::toast::ToastKind::Error,
                    t(Msg::StProdConfirmTitle),
                    line.clone(),
                    t(Msg::MnRun),
                    &format!(
                        "sess.env_force:{}",
                        env.map_or("none", nsql_script::ConnEnv::as_str)
                    ),
                    Duration::from_secs(3),
                );
                self.output_push(
                    self.editors.active_id(),
                    crate::output::OutKind::Info,
                    &line,
                );
                self.redraw();
                return;
            }
            self.sess.prod_armed = None;
            self.prod_arm_ui();
        }
        self.set_session_env(env);
    }

    /// 현재 탭의 접속 정보를 Output에 쓴다.
    pub(crate) fn output_conn_info(&mut self) {
        let ed = self.editors.active_id();
        let s = &self.sess;
        let mut lines = vec![t(Msg::OutConnInfoTitle).to_string()];
        if !s.connected {
            lines.push(format!("  {}", t(Msg::ExpNotConnected)));
        } else {
            let spec = s.spec.as_ref();
            let kind = if s.is_private() {
                t(Msg::OutConnPrivate)
            } else {
                t(Msg::OutConnShared)
            };
            lines.push(format!("  {}: {}", t(Msg::OutConnDesc), s.desc));
            lines.push(format!(
                "  {}: {}",
                t(Msg::OutConnProfile),
                if s.profile.trim().is_empty() {
                    "-"
                } else {
                    s.profile.trim()
                }
            ));
            lines.push(format!("  {}: {:?}", t(Msg::OutConnDialect), s.dialect));
            // 임시로 바꾼 유형이면 프로필의 값을 곁에(영속 값과 지금 값이 다를 수 있다 · 저장소는 여기서만 읽는다).
            let mut env_line = env_label(spec.and_then(|x| x.env));
            if s.env_temp {
                let profile = s.profile.trim();
                let saved = (!profile.is_empty() && nsql_vault::is_profile_name(profile))
                    .then(|| {
                        Vault::open_default()
                            .and_then(|v| v.get(profile))
                            .ok()
                            .flatten()
                    })
                    .flatten();
                let base = saved.map_or_else(|| "-".to_string(), |sp| env_label(sp.env));
                env_line = format!("{env_line} ({})", tf(Msg::OutConnEnvTemp, &[&base]));
            }
            lines.push(format!("  {}: {}", t(Msg::OutConnEnv), env_line));
            // 현재 DB(SQL Server·MySQL · `USE` 뒤). Oracle·PG의 스키마 전환(⑮)은 아래 "현재 스키마" 줄이 `cur_schema`로 보인다.
            if let (Some(db), nsql_core::Dialect::Mssql | nsql_core::Dialect::Mysql) =
                (&s.current_db, s.dialect)
            {
                lines.push(format!("  {}: {}", t(Msg::OutConnCurrentDb), db));
            }
            lines.push(format!(
                "  {}: {}",
                t(Msg::OutConnSchema),
                s.cur_schema.as_deref().unwrap_or("-")
            ));
            lines.push(format!("  {}: {} #{}", t(Msg::OutConnSession), kind, s.id));
            lines.push(format!(
                "  {}: {}",
                t(Msg::OutConnTx),
                if s.tx_none() {
                    t(Msg::OutConnTxNone).to_string()
                } else {
                    s.tx_count().to_string()
                }
            ));
            if s.broken {
                lines.push(format!("  ⚠ {}", t(Msg::StSessBrokenTag)));
            }
        }
        let text = lines.join("\n");
        self.output_push(ed, crate::output::OutKind::Info, &text);
        self.redraw();
    }
}

/// 서버 유형 표시 = 정식 용어 + 3자리 약어(사용자 10-01 · 예 `운영 (PRD)`) — 메뉴 문구 `서버 유형: 운영 (PRD)`에서 값만.
pub(crate) fn env_label(env: Option<nsql_script::ConnEnv>) -> String {
    let s = t(env_menu_msg(env));
    s.split_once(": ").map_or(s, |(_, v)| v).to_string()
}

/// 유형별 메뉴 문구(목록 우클릭 · 세션 메뉴 · 팔레트 · 프로필 폼 콤보가 같은 문구를 쓴다).
pub(crate) fn env_menu_msg(env: Option<nsql_script::ConnEnv>) -> Msg {
    match env {
        Some(nsql_script::ConnEnv::Prod) => Msg::MnEnvProd,
        Some(nsql_script::ConnEnv::Test) => Msg::MnEnvTest,
        Some(nsql_script::ConnEnv::Dev) => Msg::MnEnvDev,
        None => Msg::MnEnvNone,
    }
}
