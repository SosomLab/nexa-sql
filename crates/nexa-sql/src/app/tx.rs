//! App — 트랜잭션 UX · 수동 커밋 잠금 방지(docs/34·56).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// DML/DDL 완료 → 대기 목록 갱신. 수동 모드의 DML(영향 행 > 0) = 대기 +1 · 방언별 암묵 커밋 DDL = 비움 ·
    /// 자동 모드 + `tx.smart_commit` = 첫 DML 뒤 수동으로 전환.
    pub(crate) fn tx_on_done(&mut self, index: usize, stmt: &str, rows_affected: Option<u64>) {
        let auto = self.settings.flag("session.autocommit");
        // ★ 사용자가 직접 실행한 COMMIT/ROLLBACK(09-27 사용자 실기): 서버는 끝냈는데 툴바·"N pending"·트랜잭션 로그는
        //   툴바 버튼 경로(`tx_close`)만 알아 그대로 남았다 → 같은 경로로 닫는다(러너의 `TxControl::End`와 같은 판정).
        if let Some(commit) = sessions::user_tx_end(stmt) {
            let open = !self.sess.tx_none() || self.sess.tx_dirty || self.sess.tx_read;
            if open {
                self.tx_close(if commit {
                    TxOutcome::Committed
                } else {
                    TxOutcome::RolledBack
                });
                self.sync_tx_ui();
            }
            return;
        }
        if implicit_commit(self.sess.dialect, stmt) {
            if !self.sess.tx_none() {
                let w = first_word(stmt);
                self.log_win
                    .push(LogEntry::new(LogKind::Info, tf(Msg::StTxImplicit, &[&w])));
                self.tx_close(TxOutcome::ImplicitCommit(w));
            }
            return;
        }
        let class = nsql_core::TxClass::of_sql_in(stmt, Some(self.sess.dialect));
        // 대기 대상: 영향 행 > 0인 DML · 트랜잭션 DDL 방언(PG·SQL Server·SQLite)의 DDL/TRUNCATE(docs/44 §5).
        let ddl_pending = class.is_ddl() && self.sess.dialect.ddl_transactional();
        let dml = matches!(
            class,
            nsql_core::TxClass::Insert | nsql_core::TxClass::Update | nsql_core::TxClass::Delete
        );
        if !sessions::tx_pending_due(ddl_pending, dml, rows_affected) {
            return;
        }
        if auto {
            if self.settings.flag("tx.smart_commit") {
                self.set_autocommit_now(false);
                self.sess.status = t(Msg::StTxSmartSwitched).into();
            }
            return;
        }
        // 같은 문장을 이미 올렸으면 그대로(행을 돌려주는 쓰기는 결과 사건과 완료 사건이 둘 다 올 수 있다).
        if self.sess.tx_done_index == Some(index) {
            return;
        }
        self.tx_push_pending(index, stmt, class);
    }

    /// 대기 목록에 문장 하나(트랜잭션 로그 연결 · 배지·툴바 동기화).
    fn tx_push_pending(&mut self, index: usize, stmt: &str, class: nsql_core::TxClass) {
        let stamp = nsql_log::now_local().stamp();
        let when = stamp.get(11..16).unwrap_or("").to_string();
        self.txlog
            .select_session(self.sess.id)
            .attach_tx(index, stamp, true);
        self.txlog_win.redraw();
        self.sess.tx_add(TxItem {
            editor: self.sess.run_editor,
            at: Instant::now(),
            when,
            summary: one_line(stmt, 60),
            class,
        });
        self.sess.tx_done_index = Some(index);
        self.sess.tx_dirty = true;
        self.sess.tx_stale_logged = false;
        self.sync_tx_ui();
    }

    /// ★ 호출 뒤 확인이 "미커밋 변경이 남았다"로 나왔다(11-15 실서버 판정 · `RunEvent::CallTxDirty`): CALL·EXEC·블록은 영향 행
    /// 수를 알리지 않아 `tx_on_done`의 대기 등재에서 빠진다 — 서버에는 열린 트랜잭션과 미커밋 행이 있는데 화면은 대기 0 ·
    /// Commit/Rollback 꺼짐이었다. 서버가 확인해 준 문장을 대기 목록에 올린다(같은 문장을 이미 올렸으면 그대로).
    pub(crate) fn tx_on_call_dirty(&mut self, index: usize) {
        if self.sess.tx_done_index == Some(index) {
            return;
        }
        let stmt = self
            .sess
            .last_run_items
            .get(index)
            .cloned()
            .unwrap_or_default();
        let class = nsql_core::TxClass::of_sql_in(&stmt, Some(self.sess.dialect));
        self.tx_push_pending(index, &stmt, class);
    }

    /// 대기 목록 비우기(커밋 · 롤백 · 해제 · 암묵 커밋).
    /// ★ 운영 보류 사건(114 §5 A10~A11 · `RunEvent::Held`): 대기 목록에 문장 등재(배지·툴바·L2 가드가 본다) + 보류 정보 + 카드(토스트 ·
    /// [커밋] = 상단 Commit과 같은 2단) + Output·로그·상태줄. `at_commit` = 사용자 `COMMIT` 직전에 멈춤(그 뒤 원문 = `remaining`).
    pub(crate) fn tx_on_held(
        &mut self,
        stmts: Vec<nsql_run::HeldStmt>,
        total_rows: u64,
        at_commit: bool,
        remaining: Option<String>,
    ) {
        let stamp = nsql_log::now_local().stamp();
        let when = stamp.get(11..16).unwrap_or("").to_string();
        let ed = self.sess.run_editor;
        // ★ 새 변경 없이 사용자 `COMMIT`만 가로챘다(10-16 사용자 "실행된 것처럼 보이는데 트랜잭션은 그대로 → 처리 불가 경고") —
        //   GUI에서는 COMMIT 문으로 보류를 풀 수 없다(상단 Commit 2단 · 카드 [커밋]만) · 서버로 보내지 않았다 · 보류는 그대로.
        //   CLI(`nsql`)는 보류 정책 자체를 쓰지 않으므로 COMMIT 문이 그대로 동작한다.
        if stmts.is_empty() && at_commit {
            let msg = t(Msg::StHoldCommitStmtRefused).to_string();
            self.output_push(ed, crate::output::OutKind::Error, &msg);
            self.log_win
                .push(LogEntry::new(LogKind::Error, msg.clone()));
            self.toasts
                .push(toast::ToastKind::Error, t(Msg::HoldCardTitle), msg.clone());
            self.sess.status = msg;
            self.sync_tx_ui();
            return;
        }
        // 🔧 수동 커밋 모드(10-16 · 사용자 "트랜잭션이 6"): 미커밋 문장은 `tx_on_done`이 이미 등재했다 → 여기서는 자동 모드일 때만 등재(이중 셈 방지).
        if self.settings.flag("session.autocommit") {
            for h in &stmts {
                self.txlog
                    .select_session(self.sess.id)
                    .attach_tx(h.index, stamp.clone(), true);
                self.sess.tx_add(TxItem {
                    editor: ed,
                    at: Instant::now(),
                    when: when.clone(),
                    summary: h.summary.clone(),
                    class: nsql_core::TxClass::of_sql_in(&h.summary, Some(self.sess.dialect)),
                });
            }
        }
        self.sess.tx_dirty = true;
        self.sess.tx_stale_logged = false;
        self.sess.last_exec = Instant::now();
        // 같은 탭의 두 번째 실행 = 앞 보류에 **누적**(문장 수·행 수 · 러너는 실행마다 새 목록만 보낸다).
        let (prev_n, prev_rows) = self
            .sess
            .prod_held
            .as_ref()
            .map_or((0, 0), |h| (h.stmts, h.total_rows));
        let n = prev_n + stmts.len();
        self.sess.prod_held = Some(sessions::HeldInfo {
            editor: ed,
            total_rows: prev_rows + total_rows,
            stmts: n,
            remaining,
            at_commit,
        });
        let body = self.tx_hold_card_show();
        self.output_push(ed, crate::output::OutKind::Warn, &body);
        self.log_win
            .push(LogEntry::new(LogKind::Info, body.clone()));
        self.sess.status = body;
        self.txlog_win.redraw();
        self.sync_tx_ui();
    }

    /// 보류 카드(주황 · 고정 · [커밋])를 띄운다 — 처음 보류될 때 · 무장이 만료돼 빨간 카드가 사라질 때 되살림. 돌려주는 값 = 본문.
    fn tx_hold_card_show(&mut self) -> String {
        let (n, rows, at_commit) = self
            .sess
            .prod_held
            .as_ref()
            .map_or((0, 0, false), |h| (h.stmts, h.total_rows, h.at_commit));
        let body = tf(Msg::HoldCardBody, &[&n.to_string(), &rows.to_string()]);
        let title = t(if at_commit {
            Msg::HoldCardTitleCommit
        } else {
            Msg::HoldCardTitle
        });
        // ★ 보류 카드 전용 부품(T-356 마감 · D-447 · 11-04): [커밋] / COMMIT 문 직전 멈춤이면 [커밋 후 계속] + 둘째 버튼 [롤백](상단 Rollback과 같은 길).
        let primary = t(if at_commit {
            Msg::HoldBtnCommitContinue
        } else {
            Msg::HoldBtnCommit
        });
        self.toasts.push_button_sticky(
            toast::ToastKind::Warn,
            title,
            body.clone(),
            primary,
            "hold.commit",
        );
        self.toasts
            .set_button2_for_action("hold.commit", t(Msg::HoldBtnRollback), "hold.rollback");
        body
    }

    /// 보류 카드 [롤백](T-356 마감): 상단 Rollback과 같은 길 — 확인 없음(되돌리는 쪽 · D-300) · 무장 중이었으면 해제 · 세션이 한가할 때만.
    pub(crate) fn tx_hold_rollback(&mut self) {
        self.sess.commit_armed = None;
        self.toasts.dismiss_action("hold.commit_go");
        if let Some(pass) = self.gate_pass() {
            self.sess.busy = true;
            self.sess.touch();
            self.sess.submit(pass, worker::Cmd::Rollback);
            self.sync_gate();
        }
        self.sync_tx_ui();
    }

    /// 무장 뒤 남은 초(올림 · 최소 1) — 카드 본문·[커밋 (N)] 버튼·툴바 Commit 배지가 같은 값을 쓴다.
    fn tx_hold_arm_left_secs(&self) -> u64 {
        let confirm_ms = self
            .settings
            .int("tx.prod_commit_confirm_ms")
            .clamp(1000, 60_000) as u64;
        let left = self.sess.commit_armed.map_or(confirm_ms, |t0| {
            confirm_ms.saturating_sub(t0.elapsed().as_millis() as u64)
        });
        left.div_ceil(1000).max(1)
    }

    /// 무장 카드 버튼 글 "커밋 (N)".
    fn tx_hold_btn_label(&self) -> String {
        format!(
            "{} ({})",
            t(Msg::HoldBtnCommit),
            self.tx_hold_arm_left_secs()
        )
    }

    fn tx_hold_arm_body(&self, confirm_ms: u64) -> String {
        let (n, rows) = self
            .sess
            .prod_held
            .as_ref()
            .map_or((self.sess.tx_count(), 0), |h| (h.stmts, h.total_rows));
        let left = self.sess.commit_armed.map_or(confirm_ms, |t0| {
            confirm_ms.saturating_sub(t0.elapsed().as_millis() as u64)
        });
        tf(
            Msg::HoldCommitArmBody,
            &[
                &n.to_string(),
                &rows.to_string(),
                &left.div_ceil(1000).to_string(),
            ],
        )
    }

    /// ★ 실행 전 트랜잭션 게이트(D-298 · D-304 · 순수 판정 + MC/DC): 막으면 상태줄 글.
    pub(crate) fn run_tx_gate(&self, items: &[String]) -> Option<String> {
        // ★ 읽기 전용 프로필(T-31b · D-458): 조회가 아닌 문장이 하나라도 있으면 상태줄 안내 + 아무것도 보내지 않음(러너도 같은 판정 = 이중 안전).
        let ro = self.sess.spec.as_ref().and_then(|sp| sp.read_only) == Some(true);
        let ro_dialect = self.sess.dialect;
        if sessions::read_only_blocks(
            ro,
            items
                .iter()
                .any(|s| !sessions::read_only_ok(s, Some(ro_dialect))),
        ) {
            return Some(t(Msg::StReadOnlyBlocked).to_string());
        }
        let held = self.sess.prod_held.is_some();
        let tx_open = held || !self.sess.tx_none() || self.sess.tx_dirty;
        let dialect = self.sess.dialect;
        let has_change = items
            .iter()
            .any(|s| sessions::is_change_sql(s, Some(dialect)));
        let has_ddl = items
            .iter()
            .any(|s| nsql_core::TxClass::of_sql_in(s, Some(dialect)).is_ddl());
        let implicit = items.iter().any(|s| self.sess.dialect.implicit_commit(s));
        let same_tab = self
            .sess
            .prod_held
            .as_ref()
            .is_none_or(|h| h.editor == self.editors.active_id());
        if sessions::hold_blocks_run(held, same_tab, has_change, has_ddl) {
            return Some(t(Msg::StHoldBlocksRun).to_string());
        }
        let prod =
            self.sess.spec.as_ref().and_then(|sp| sp.env) == Some(nsql_script::ConnEnv::Prod);
        let guard_on = prod || self.settings.flag("tx.ddl_commit_guard");
        if sessions::ddl_guard_blocks(guard_on, tx_open, implicit) {
            return Some(t(Msg::StDdlGuardBlocked).to_string());
        }
        None
    }

    /// ★ 운영 Commit 2단(D-300 · 상단 Commit · 보류 카드 [커밋] · 상태줄): 첫 클릭 = 무장(빨강 + 토스트 "다시 누르면 반영 · N초") ·
    /// `tx.prod_commit_confirm_ms` 안 두 번째 클릭 또는 토스트 [커밋] = 커밋. 시간이 지나면 해제(자동 커밋 금지).
    pub(crate) fn tx_hold_commit(&mut self) {
        let confirm_ms = self
            .settings
            .int("tx.prod_commit_confirm_ms")
            .clamp(1000, 60_000) as u64;
        let armed_for = self.sess.commit_armed.map(|t0| t0.elapsed());
        if sessions::commit_armed_ok(armed_for, confirm_ms) {
            self.tx_hold_commit_go();
            return;
        }
        self.sess.commit_armed = Some(Instant::now());
        // 무장 중에는 주황 카드를 치워 [커밋] 버튼이 하나만 보이게(협업 V1 ② · 만료되면 되살린다).
        self.toasts.dismiss_action("hold.commit");
        let body = self.tx_hold_arm_body(confirm_ms);
        self.toasts.push_button_sticky(
            toast::ToastKind::Error,
            t(Msg::HoldCommitArmTitle),
            body,
            self.tx_hold_btn_label(),
            "hold.commit_go",
        );
        // ★ 카드 [커밋 (N)]에도 같은 마감 게이지(10-23 2단 통일).
        if let Some(at) = self.sess.commit_armed {
            self.toasts.set_button_deadline_for_action(
                "hold.commit_go",
                at,
                Duration::from_millis(confirm_ms),
            );
        }
        self.sess.status = t(Msg::HoldCommitArmTitle).to_string();
        self.sync_tx_ui();
    }

    /// 확인된 운영 커밋: 사용자 `COMMIT` 직전에 멈춘 것이면 "COMMIT + 남은 문장"으로 같은 탭에서 재진입(러너 `commit_ok` 한 번) ·
    /// 아니면 수동 커밋과 같은 길(`Cmd::Commit`).
    pub(crate) fn tx_hold_commit_go(&mut self) {
        self.sess.commit_armed = None;
        let remaining = self
            .sess
            .prod_held
            .as_ref()
            .and_then(|h| h.remaining.clone());
        if let Some(rest) = remaining {
            self.hold_commit_ok_once = true;
            self.prod_confirmed_once = true;
            self.run_text_in(format!("COMMIT;\n{rest}"), 0, true, false);
            // ★ 한 번짜리 깃발은 이 호출에서만(11-14): 실행이 문지기·DDL 가드에서 일찍 돌아가면 소비되지 않고 남아 **다음**
            //   실행의 운영 2단 확인을 건너뛰게 했다. 객체 백업으로 미뤄졌으면 재진입이 쓰므로 커밋 허용만 남긴다.
            self.prod_confirmed_once = false;
            if self.objbk.is_none() {
                self.hold_commit_ok_once = false;
            }
            self.sync_tx_ui();
            return;
        }
        if let Some(pass) = self.gate_pass() {
            self.sess.busy = true;
            self.sess.touch();
            self.sess.submit(pass, worker::Cmd::Commit);
            self.sync_gate();
        } else {
            // 문지기에 막혔다(실행 중) = 커밋을 보내지 못했다 — 말없이 끝나지 않게 알린다(11-13).
            let msg = t(Msg::HoldCommitBlocked).to_string();
            self.log_win.push(LogEntry::new(LogKind::Info, msg.clone()));
            self.sess.status = msg;
        }
        self.sync_tx_ui();
    }

    /// 무장 해제 틱(D-300 "만료 = 해제 · 자동 커밋 금지") — 깨울 시각.
    pub(crate) fn tx_hold_tick(&mut self, now: Instant) -> Option<Instant> {
        let confirm_ms = self
            .settings
            .int("tx.prod_commit_confirm_ms")
            .clamp(1000, 60_000) as u64;
        let armed = self.sess.commit_armed?;
        let due = armed + Duration::from_millis(confirm_ms);
        if now >= due {
            self.sess.commit_armed = None;
            self.toasts.dismiss_action("hold.commit_go");
            if self.sess.prod_held.is_some() {
                self.tx_hold_card_show();
            }
            // ★ 만료를 알린다(사용자 11-13 "Commit을 2중으로 클릭했는데 처리되지 않았다": 빠른 둘째 클릭은 툴바 연타 차단에
            //   버려지고, 시간이 지나면 말없이 풀려 상태줄에는 "다시 누르면 반영"이 남아 있었다).
            let msg = t(Msg::HoldCommitExpired).to_string();
            self.log_win.push(LogEntry::new(LogKind::Info, msg.clone()));
            self.sess.status = msg;
            self.sync_tx_ui();
            None
        } else {
            // 남은 초를 매초 갱신(협업 V1 ① "초가 줄지 않음") — 본문 · [커밋 (N)] 버튼 · 툴바 Commit 배지.
            let body = self.tx_hold_arm_body(confirm_ms);
            let label = self.tx_hold_btn_label();
            let a = self.toasts.set_body_for_action("hold.commit_go", body);
            let b = self
                .toasts
                .set_button_label_for_action("hold.commit_go", label);
            if a || b {
                let left = self.tx_hold_arm_left_secs();
                let mut inv = Invalidations::default();
                self.tool_dock
                    .set_item_badge("run.commit", Some(&left.to_string()), &mut inv);
                for f in &self.tool_floats {
                    f.redraw();
                }
                self.redraw();
            }
            // ★ 툴바 Commit 게이지(10-23 2단 통일 · 로그인 Delete 모양) = 100 ms마다 진척률.
            let ratio =
                sessions::arm_ratio(now.duration_since(armed), Duration::from_millis(confirm_ms));
            let mut inv = Invalidations::default();
            if self.tool_dock.set_item_armed("run.commit", ratio, &mut inv) {
                for f in &self.tool_floats {
                    f.redraw();
                }
                self.redraw();
            }
            Some(due.min(now + Duration::from_millis(100)))
        }
    }

    /// ★ 운영 실행 2단(`prod_armed`)의 툴바 표시(10-23 2단 통일): 실행 확인이면 무장을 건 쪽 Run 항목(문장/전체 · 11-14)을 빨간 무장 + 게이지 · 아니면(유형 해제 ·
    ///   무장 없음) 원래대로. 호출 = 무장·해제 직후 + `prod_arm_tick`.
    pub(crate) fn prod_arm_ui(&mut self) {
        let ratio = self
            .sess
            .prod_armed
            .filter(|_| self.sess.prod_arm_tool)
            .and_then(|(_, at)| sessions::arm_ratio(at.elapsed(), self.sess.prod_arm_win));
        let mut inv = Invalidations::default();
        let mut hit = false;
        // 무장을 건 쪽 하나만(11-14) — 다른 쪽은 (앞선 무장이 남겼을 수 있는) 표시를 지운다.
        let (stmt, all) =
            sessions::prod_arm_targets(self.sess.prod_arm_tool, self.sess.prod_arm_all);
        for (id, on) in [("run.statement", stmt), ("run.all", all)] {
            hit |= self
                .tool_dock
                .set_item_armed(id, ratio.filter(|_| on), &mut inv);
        }
        if hit {
            for f in &self.tool_floats {
                f.redraw();
            }
            self.redraw();
        }
    }

    /// 운영 실행·유형 해제 2단 무장의 틱: 만료 = 해제 + 원복 · 아니면 게이지 갱신(툴바 · 토스트 버튼) · 100 ms 뒤 다시.
    pub(crate) fn prod_arm_tick(&mut self, now: Instant) -> Option<Instant> {
        let (_, at) = self.sess.prod_armed?;
        if now.duration_since(at) >= self.sess.prod_arm_win {
            self.sess.prod_armed = None;
            self.prod_arm_ui();
            self.redraw();
            return None;
        }
        self.prod_arm_ui();
        self.redraw();
        Some(now + Duration::from_millis(100))
    }

    /// 자체 시험 덤프(`tx.dump:<파일>`): 대기 수 · 보류 · 무장 · 자동 커밋 설정.
    pub(crate) fn tx_dump(&self) -> String {
        let held = self
            .sess
            .prod_held
            .as_ref()
            .map_or("none".to_string(), |h| {
                format!(
                    "stmts={} rows={} at_commit={} remaining={}",
                    h.stmts,
                    h.total_rows,
                    h.at_commit,
                    h.remaining.as_ref().map_or(0, |r| r.len())
                )
            });
        // 툴바 무장 게이지(10-23 2단 통일): 진척률 % 또는 none — E2E가 "빨간 무장 + 게이지"를 모델에서 판정.
        let arm = |id: &str| {
            self.tool_dock
                .item_armed(id)
                .map_or("none".to_string(), |r| {
                    format!("{}%", (r * 100.0).round() as i32)
                })
        };
        format!(
            "pending={}|held={}|armed={}|autocommit={}|tool_arm={}|run_arm={}|txlog_updates={}\n",
            self.sess.tx_count(),
            held,
            self.sess.commit_armed.is_some(),
            self.settings.flag("session.autocommit"),
            arm("run.commit"),
            arm("run.all"),
            // ★ T-107b 준비(11-22): 끝 칸 `txlog_updates` = TxLog의 열린 구간이 센 변경 문장 수 — 원천을 `tx_pending`에서 TxLog로
            //   옮기기 전에 두 수가 같은지 덤프로 대조한다(앞 칸은 그대로 = 기존 스크립트의 접두 판정 유지).
            self.txlog.open_record().map_or(0, |r| r.updates),
        )
    }

    fn tx_clear(&mut self) {
        self.tx_guard_reset();
        self.sess.prod_held = None;
        self.sess.commit_armed = None;
        self.toasts.dismiss_action("hold.commit");
        self.toasts.dismiss_action("hold.commit_go");
        self.sess.tx_blockers = 0;
        self.sess.tx_blocker_who.clear();
        self.sess.tx_items_clear();
        self.sess.tx_read = false;
        self.sess.tx_settled = false;
        self.sess.tx_dirty = false;
        self.sess.tx_stale_logged = false;
        self.sync_tx_ui();
    }

    /// ★ 호출 뒤 확인이 "미커밋 변경 없음"으로 나왔다(11-15 · `RunEvent::CallTxClean` · 설정 `tx.call_probe`) — 루틴이 안에서
    /// COMMIT/ROLLBACK했거나 바꾼 것이 없다. 앞서 대기 중이던 문장도 서버에서는 이미 끝났으므로 대기 표시를 걷고(트랜잭션 로그 =
    /// "호출 안에서 끝남"), 상태줄·로그로 알리고, 다음 서버 문장까지 Rollback을 비활성으로 둔다. 운영 보류 중에는 오지 않는다(러너).
    pub(crate) fn tx_on_call_clean(&mut self, index: usize) {
        let _ = index;
        if self.settings.flag("session.autocommit") && self.sess.tx_none() {
            return;
        }
        let open = !self.sess.tx_none() || self.sess.tx_dirty || self.sess.tx_read;
        if open {
            self.tx_close(TxOutcome::EndedInCall);
        }
        self.sess.tx_settled = true;
        let msg = t(Msg::StTxCallClean).to_string();
        self.log_win.push(LogEntry::new(LogKind::Info, msg.clone()));
        self.sess.run_note = Some(msg.clone());
        self.sess.status = msg;
        self.sync_tx_ui();
    }

    /// 서버로 문장이 나간다 — "미커밋 변경 없음" 확인은 여기까지만 유효하다(Rollback 다시 활성).
    pub(crate) fn tx_unsettle(&mut self) {
        self.sess.tx_done_index = None;
        if std::mem::take(&mut self.sess.tx_settled) {
            self.sync_tx_ui();
        }
    }

    /// 수동 모드의 조회 — 읽기 트랜잭션 표시(배지 없음 · 초록 · docs/44 §5).
    pub(crate) fn tx_on_read(&mut self, index: usize) {
        if self.settings.flag("session.autocommit") {
            return;
        }
        // 수동 모드의 조회는 열린 트랜잭션에 속한다(롤백/커밋 시점 표시 · docs/44 §3).
        self.txlog.select_session(self.sess.id).attach_tx(
            index,
            nsql_log::now_local().stamp(),
            false,
        );
        self.txlog_win.redraw();
        if self.sess.tx_read {
            return;
        }
        self.sess.tx_read = true;
        self.sync_tx_ui();
    }

    /// docs/56 L3 — 미커밋 변경이 있는 세션마다 주기적으로 "나 때문에 기다리는 세션"을 메타 세션에 묻는다.
    /// 조건: 설정 주기 > 0 · 세션 식별자를 앎 · 그 서버의 탐색기(메타 세션)가 온라인 · 이 서버에서 꺼지지 않음 · 한가함.
    pub(crate) fn tx_block_tick(&mut self, now: Instant) -> Option<Instant> {
        let poll = self.settings.int("tx.block_poll_secs").max(0) as u64;
        if poll == 0 {
            return None;
        }
        let due: Vec<(u64, String, Option<ConnectSpec>)> = self
            .all_sess()
            .filter(|s| {
                !s.tx_none()
                    && !s.closing
                    && !s.tx_block_off
                    && s.connected
                    && !s.blocked()
                    && now >= s.tx_block_next
            })
            .filter_map(|s| s.live_sid.clone().map(|sid| (s.id, sid, s.spec.clone())))
            .collect();
        for (id, sid, spec) in due {
            if self.explorer.blockers_poll(spec.as_ref(), &sid) {
                self.with_sess(id, |a| {
                    a.sess.tx_block_next = now + Duration::from_secs(poll)
                });
            }
        }
        self.all_sess()
            .filter(|s| !s.tx_none() && !s.tx_block_off && s.live_sid.is_some())
            .map(|s| s.tx_block_next)
            .min()
    }

    /// 트랜잭션 로그 창의 "차단 중" 띠를 전 세션의 현재 상태로 맞춘다(세션마다 "연결 — 기다리는 세션").
    fn tx_block_band_sync(&mut self) {
        let lines: Vec<String> = self
            .all_sess()
            .filter(|s| !s.tx_none())
            .flat_map(|s| {
                let name = if s.profile.is_empty() {
                    s.desc.clone()
                } else {
                    s.profile.clone()
                };
                s.tx_blocker_who
                    .iter()
                    .map(move |w| format!("{name} - {w}"))
                    .collect::<Vec<_>>()
            })
            .collect();
        if self.txlog_win.set_blocking(lines) {
            self.txlog_win.redraw();
        }
    }

    /// 막힘 감지 응답 반영 — 0 → n이면 위험 토스트·로그·상태줄 · n → 0이면 해소 로그 · 오류(권한 없음)면 그 세션에서 기능을 끈다.
    pub(crate) fn tx_block_drain(&mut self) -> bool {
        let mut changed = false;
        for (sid, r) in self.explorer.take_blockers() {
            let Some(id) = self
                .all_sess()
                .find(|s| s.live_sid.as_deref() == Some(sid.as_str()))
                .map(|s| s.id)
            else {
                continue;
            };
            match r {
                Ok(list) => {
                    let prev = self.sess_by_id(id).map_or(0, |s| s.tx_blockers);
                    let pending = self.sess_by_id(id).is_some_and(|s| !s.tx_none());
                    let n = if pending { list.len() } else { 0 };
                    // 띠의 내용(누가 기다리는가)은 개수가 같아도 바뀔 수 있다 → 먼저 저장.
                    let who: Vec<String> = if pending { list.clone() } else { Vec::new() };
                    self.with_sess(id, |a| a.sess.tx_blocker_who = who);
                    self.tx_block_band_sync();
                    if n == prev {
                        continue;
                    }
                    self.with_sess(id, |a| a.sess.tx_blockers = n);
                    changed = true;
                    if n > 0 {
                        let who = list.iter().take(5).cloned().collect::<Vec<_>>().join(" | ");
                        let text = tf(Msg::StTxBlocking, &[&n.to_string(), &who]);
                        self.log_win
                            .push(LogEntry::new(LogKind::Error, text.clone()));
                        self.toasts.push(
                            toast::ToastKind::Error,
                            t(Msg::TxWarnToastTitle),
                            text.clone(),
                        );
                        self.sess.status = text;
                        if let Some(w) = &self.window {
                            w.request_user_attention(Some(
                                winit::window::UserAttentionType::Informational,
                            ));
                        }
                    } else {
                        self.log_win.push(LogEntry::new(
                            LogKind::Info,
                            t(Msg::StTxBlockingCleared).to_string(),
                        ));
                    }
                }
                Err(e) => {
                    self.with_sess(id, |a| {
                        a.sess.tx_block_off = true;
                        a.sess.tx_blockers = 0;
                    });
                    self.log_win.push(LogEntry::new(
                        LogKind::Info,
                        tf(Msg::StTxBlockPollOff, &[&e]),
                    ));
                    changed = true;
                }
            }
        }
        changed
    }

    /// 활동·정리 시 유휴 미커밋 상태를 되돌린다(이 세션 · 카드가 이 세션 것이면 걷는다).
    pub(crate) fn tx_guard_reset(&mut self) {
        self.sess.last_exec = Instant::now();
        self.sess.tx_warned_at = None;
        self.sess.tx_snooze_until = None;
        self.sess.tx_countdown = None;
        if self.tx_warn.sess_id() == Some(self.sess.id) {
            self.tx_warn.hide();
        }
    }

    /// docs/56 L2 — 모든 세션의 유휴 미커밋을 점검한다(판정 = `sessions::tx_guard_step`). 돌려주는 값 = 다음에 깰 시각.
    pub(crate) fn tx_guard_tick(&mut self, now: Instant) -> Option<Instant> {
        if now < self.tx_guard_next {
            return Some(self.tx_guard_next);
        }
        let ids: Vec<u64> = self
            .all_sess()
            .filter(|s| !s.tx_none() && !s.closing)
            .map(|s| s.id)
            .collect();
        if ids.is_empty() {
            if self.tx_warn.sess_id().is_some() {
                self.tx_warn.hide();
                self.redraw();
            }
            self.tx_guard_next = now + Duration::from_secs(3600);
            return None;
        }
        let stale_min = self.settings.int("tx.stale_min").max(1) as u64;
        let remind_min = self.settings.int("tx.remind_min").max(0) as u64;
        let limit_min = self.settings.int("tx.idle_limit_min").max(1) as u64;
        let countdown =
            Duration::from_secs(self.settings.int("tx.idle_countdown_secs").clamp(5, 600) as u64);
        let action = sessions::TxIdleAction::parse(
            self.settings.get("tx.idle_action").unwrap_or("rollback"),
        );
        for id in ids {
            let Some(s) = self.sess_by_id(id) else {
                continue;
            };
            // 운영 접속 = 더 엄격한 기준(`tx.prod_*` · 전역 값보다 느슨해지지는 않는다 · docs/56 §4).
            let prod = s.spec.as_ref().and_then(|sp| sp.env) == Some(nsql_script::ConnEnv::Prod);
            let (stale_min, limit_min) = sessions::tx_limits_for(
                prod,
                (stale_min, limit_min),
                (
                    self.settings.int("tx.prod_stale_min").max(1) as u64,
                    self.settings.int("tx.prod_idle_limit_min").max(1) as u64,
                ),
            );
            let input = sessions::TxGuardIn {
                pending: true,
                blocked: s.blocked(),
                // ★ 기준 = 가장 오래된 미커밋 문장(10-16 사용자) · 없으면 마지막 실행.
                idle: s
                    .tx_first()
                    .map_or(now.saturating_duration_since(s.last_exec), |f| {
                        now.saturating_duration_since(f.at)
                    }),
                stale_min,
                remind_min,
                action,
                limit_min,
                since_warn: s.tx_warned_at.map(|t| now.saturating_duration_since(t)),
                snoozed: s.tx_snooze_until.is_some_and(|t| now < t),
                counting: s.tx_countdown.map(|t| t.saturating_duration_since(now)),
            };
            match sessions::tx_guard_step(input) {
                sessions::TxGuardStep::None => {}
                sessions::TxGuardStep::Counting => self.redraw(),
                sessions::TxGuardStep::Warn => {
                    self.with_sess(id, |a| a.sess.tx_warned_at = Some(now));
                    // 카운트다운 카드가 떠 있으면 그것이 우선.
                    if !self.tx_warn.counting() {
                        self.tx_warn_show(id, None);
                    }
                }
                sessions::TxGuardStep::StartCountdown => {
                    let deadline = now + countdown;
                    self.with_sess(id, |a| {
                        a.sess.tx_countdown = Some(deadline);
                        a.sess.tx_warned_at = Some(now);
                    });
                    self.tx_warn_show(id, Some((deadline, action)));
                }
                sessions::TxGuardStep::Fire => self.tx_guard_fire(id, action),
            }
            // 떠 있는 카드의 "경과 N분"을 제자리에서 갱신(10-16 사용자 "첫 트랜잭션 뒤 경과 시간").
            if self.tx_warn.sess_id() == Some(id) {
                if let Some((title, n)) = self.sess_by_id(id).map(tx_warn_title) {
                    if self.tx_warn.set_title(id, &title, n) {
                        self.redraw();
                    }
                }
            }
        }
        self.tx_guard_next = now
            + if self.tx_warn.counting() {
                Duration::from_secs(1)
            } else {
                Duration::from_secs(5)
            };
        Some(self.tx_guard_next)
    }

    /// 경고/카운트다운 카드를 띄운다(+ 창이 비활성이면 작업 표시줄 깜빡임 · 로그 1줄).
    fn tx_warn_show(&mut self, id: u64, countdown: Option<(Instant, sessions::TxIdleAction)>) {
        let Some(s) = self.sess_by_id(id) else { return };
        let (title, n) = tx_warn_title(s);
        let first = s.tx_first().map(|i| i.summary.clone()).unwrap_or_default();
        let note = t(Msg::TxWarnOldestNote);
        let detail = if s.desc.is_empty() {
            format!("{first} · {note}")
        } else {
            format!("{} · {} · {}", s.desc, first, note)
        };
        let (countdown, buttons) = match countdown {
            Some((deadline, act)) => {
                let commit = act == sessions::TxIdleAction::Commit;
                let word = t(if commit {
                    Msg::TxWarnCommitWord
                } else {
                    Msg::TxWarnRollbackWord
                })
                .to_string();
                (
                    Some((deadline, word)),
                    vec![
                        (
                            txwarn::TxWarnHit::Rollback,
                            t(Msg::BtnTxRollbackNow).to_string(),
                        ),
                        (txwarn::TxWarnHit::Commit, t(Msg::BtnTxCommit).to_string()),
                        (txwarn::TxWarnHit::Later, t(Msg::BtnTxExtend).to_string()),
                    ],
                )
            }
            None => (
                None,
                vec![
                    (txwarn::TxWarnHit::Commit, t(Msg::BtnTxCommit).to_string()),
                    (
                        txwarn::TxWarnHit::Rollback,
                        t(Msg::BtnTxRollback).to_string(),
                    ),
                    (txwarn::TxWarnHit::Later, t(Msg::BtnTxLater).to_string()),
                ],
            ),
        };
        self.log_win
            .push(LogEntry::new(LogKind::Error, format!("{title} - {detail}")));
        self.tx_warn.show(txwarn::TxWarnView {
            sess_id: id,
            title,
            detail,
            countdown,
            buttons,
            count: n,
        });
        if let Some(w) = &self.window {
            w.request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }
        self.redraw();
    }

    /// 카드 버튼 — 커밋/롤백은 그 세션에(작업 중이면 무시) · 나중에/연장 = 재알림 간격(0이면 경고 간격)만큼 미룸.
    pub(crate) fn tx_warn_pick(&mut self, hit: txwarn::TxWarnHit) {
        let Some(id) = self.tx_warn.sess_id() else {
            return;
        };
        match hit {
            txwarn::TxWarnHit::Commit | txwarn::TxWarnHit::Rollback => {
                let commit = hit == txwarn::TxWarnHit::Commit;
                self.with_sess(id, |a| {
                    let Some(pass) = a.sess.pass() else {
                        return;
                    };
                    if a.sess.tx_none() {
                        return;
                    }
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
                });
                self.tx_warn.hide();
            }
            txwarn::TxWarnHit::Later => {
                let mins = match self.settings.int("tx.remind_min") {
                    m if m > 0 => m,
                    _ => self.settings.int("tx.stale_min").max(1),
                } as u64;
                let until = Instant::now() + Duration::from_secs(mins * 60);
                self.with_sess(id, |a| {
                    a.sess.tx_snooze_until = Some(until);
                    a.sess.tx_countdown = None;
                });
                self.tx_warn.hide();
            }
            txwarn::TxWarnHit::Card | txwarn::TxWarnHit::None => {}
        }
        self.tx_guard_next = Instant::now();
    }

    /// 카운트다운 만료 — 자동 처리(롤백/커밋) + 트랜잭션 로그·로그 창·토스트·상태줄 기록.
    fn tx_guard_fire(&mut self, id: u64, action: sessions::TxIdleAction) {
        // ★ 운영 보류(D-301): 한도가 지나면 설정과 무관하게 **롤백**(커밋 자동 처리 금지).
        let held = self.sess_by_id(id).is_some_and(|s| s.prod_held.is_some());
        let commit = action == sessions::TxIdleAction::Commit && !held;
        let done = self.with_sess(id, |a| {
            if a.sess.blocked() || a.sess.tx_none() {
                a.sess.tx_countdown = None;
                return None;
            }
            let n = a.sess.tx_count();
            // 기록되는 분 = 가장 오래된 문장 뒤 경과(10-16).
            let idle_min = a
                .sess
                .tx_first()
                .map_or(a.sess.last_exec.elapsed(), |f| f.at.elapsed())
                .as_secs()
                / 60;
            let pass = a.sess.pass()?;
            a.sess.submit(
                pass,
                if commit {
                    worker::Cmd::Commit
                } else {
                    worker::Cmd::Rollback
                },
            );
            a.tx_close(if commit {
                TxOutcome::AutoCommitted(idle_min)
            } else {
                TxOutcome::AutoRolledBack(idle_min)
            });
            Some((n, idle_min))
        });
        if self.tx_warn.sess_id() == Some(id) {
            self.tx_warn.hide();
        }
        if let Some(Some((n, idle_min))) = done {
            let text = tf(
                if commit {
                    Msg::StTxAutoCommitted
                } else {
                    Msg::StTxAutoRolledBack
                },
                &[&n.to_string(), &idle_min.to_string()],
            );
            self.log_win
                .push(LogEntry::new(LogKind::Error, text.clone()));
            self.toasts.push(
                toast::ToastKind::Warn,
                t(Msg::TxWarnToastTitle),
                text.clone(),
            );
            self.sess.status = text;
        }
        self.redraw();
    }

    /// 러너가 변경 없는 읽기 트랜잭션을 끝냈다(docs/56 L1) — 읽기 표시를 걷고 트랜잭션 로그의 열린 기록을 닫는다.
    /// `deferred` = 열린 커서가 닫힐 때 끝난다(표시는 지금 걷는다 — 잠금은 커서 유휴 상한·다음 실행에서 풀린다).
    pub(crate) fn tx_on_read_ended(&mut self, index: usize, deferred: bool) {
        let _ = index;
        dlog!(self, LogLayer::Tx, LogLevel::Basic, {
            LogEntry::new(
                LogKind::Info,
                tf(
                    Msg::LogTxReadEnded,
                    &[if deferred {
                        " · deferred to cursor close"
                    } else {
                        ""
                    }],
                ),
            )
        });
        if !self.sess.tx_none() {
            return;
        }
        self.sess.tx_read = false;
        self.sess.tx_dirty = false;
        let stamp = nsql_log::now_local().stamp();
        self.txlog
            .select_session(self.sess.id)
            .close_tx(TxOutcome::ReadEnded, stamp);
        self.txlog_win.redraw();
        self.sync_tx_ui();
    }

    /// 트랜잭션 버튼 색·배지·툴팁(docs/44 §5): 자동 커밋 = 기본색·배지 없음 · 수동 = 가장 심각한 문장 종류의 색 + 대기 수.
    fn sync_tx_button(&mut self) {
        use nsql_core::TxClass;
        let n = self.sess.tx_count();
        // ★ 자동 커밋 모드라도 운영 보류로 대기가 있으면 배지·색·툴팁을 수동 모드처럼(10-16 사용자).
        let auto = self.settings.flag("session.autocommit") && n == 0;
        let mut inv = Invalidations::default();
        let top = self
            .sess
            .tx_items()
            .iter()
            .map(|i| i.class)
            .max_by_key(|c| c.severity())
            .unwrap_or(if self.sess.tx_read {
                TxClass::Read
            } else {
                TxClass::None
            });
        let stale = self.tx_is_stale();
        let tone = if auto || top == TxClass::None {
            ToolTone::Default
        } else if stale {
            ToolTone::Danger
        } else {
            match top {
                TxClass::Read => ToolTone::Ok,
                TxClass::DdlCreate => ToolTone::Custom(nexa_ctl::Color(0x8E5BD6FF)),
                TxClass::Insert | TxClass::Other => ToolTone::Accent,
                TxClass::Update => ToolTone::Custom(nexa_ctl::Color(0xE0A020FF)),
                TxClass::Delete | TxClass::Truncate | TxClass::DdlDrop => ToolTone::Danger,
                TxClass::None => ToolTone::Default,
            }
        };
        let badge = if auto || n == 0 {
            None
        } else if stale {
            Some(format!("!{n}"))
        } else {
            Some(n.to_string())
        };
        let tip = if auto {
            t(Msg::TipTxLogAuto).to_string()
        } else if n == 0 && !self.sess.tx_read {
            t(Msg::TipTxLog).to_string()
        } else {
            let mut kinds: Vec<Msg> = Vec::new();
            let mut seen: Vec<TxClass> = self.sess.tx_items().iter().map(|i| i.class).collect();
            if self.sess.tx_read && seen.is_empty() {
                seen.push(TxClass::Read);
            }
            seen.sort_by_key(|c| std::cmp::Reverse(c.severity()));
            seen.dedup();
            for c in seen {
                kinds.push(match c {
                    TxClass::Read => Msg::TxClsRead,
                    TxClass::Insert => Msg::TxClsInsert,
                    TxClass::Update => Msg::TxClsUpdate,
                    TxClass::Delete => Msg::TxClsDelete,
                    TxClass::Truncate => Msg::TxClsTruncate,
                    TxClass::DdlCreate => Msg::TxClsDdlCreate,
                    TxClass::DdlDrop => Msg::TxClsDdlDrop,
                    TxClass::Other | TxClass::None => Msg::TxClsOther,
                });
            }
            let list = kinds.iter().map(|m| t(*m)).collect::<Vec<_>>().join(" · ");
            let since = self
                .sess
                .tx_first()
                .map_or(String::new(), |f| f.when.clone());
            tf(Msg::TipTxState, &[&n.to_string(), &since, &list])
        };
        self.tool_dock.set_item_tone("tx.log", tone, &mut inv);
        self.tool_dock
            .set_item_badge("tx.log", badge.as_deref(), &mut inv);
        if let Some(gid) = self.tool_dock.group_of("tx.log").map(str::to_string) {
            if let Some(bar) = self.tool_dock.bar_mut(&gid) {
                bar.set_item_tip("tx.log", &tip);
            }
        }
        for f in &self.tool_floats {
            f.redraw();
        }
    }

    /// 탭 배지 · 툴바 Commit/Rollback 활성·색 — 세 층이 같은 사실을 말한다.
    /// ★ T-107b 대조 기간(D-551 · 11-25): 미커밋 수의 원천을 거래 기록(TxLog)으로 바꾸기 전에, 두 기록의 수가 **다른 순간**을
    /// 로그 창에 한 줄 남긴다 — 화면 동작(배지 · 확인 · 버튼)은 그대로 옛 목록 기준이고 여기서는 견주기만 한다.
    /// 대기 목록이 바뀌는 길은 전부 `sync_tx_ui`를 지나므로 거기서 부른다 · 같은 쌍은 한 번만 적는다.
    fn tx_crosscheck(&mut self) {
        let pending = self.sess.tx_count();
        let logged = self.txlog.open_updates_of(self.sess.id);
        if pending == logged {
            self.sess.tx_diff_logged = None;
            return;
        }
        if self.sess.tx_diff_logged == Some((pending, logged)) {
            return;
        }
        self.sess.tx_diff_logged = Some((pending, logged));
        self.log_win.push(LogEntry::new(
            LogKind::Info,
            format!(
                "[tx-check] pending {pending} != txlog {logged} (session {})",
                self.sess.id
            ),
        ));
    }

    pub(crate) fn sync_tx_ui(&mut self) {
        // ★ 🔧 L2 가드 깨우기(10-15 · 운영 보류 한도 E2E가 찾은 기존 결함): 대기 문장이 없을 때 `tx_guard_tick`이 다음 점검을 **1시간 뒤**로
        //   미루는데, 그 뒤 대기 문장이 생겨도 아무도 그 시각을 당기지 않아 경고·카운트다운·한도 롤백이 한 시간 동안 멈췄다(수동 모드도 같음).
        //   대기 목록이 바뀌는 길은 전부 여기를 지나므로 여기서 5 s 안으로 당긴다.
        if self.all_sess().any(|s| !s.tx_none()) {
            let soon = Instant::now() + Duration::from_secs(5);
            if self.tx_guard_next > soon {
                self.tx_guard_next = soon;
            }
        }
        self.sync_tx_button();
        self.tx_crosscheck();
        let stale = self.tx_is_stale();
        // 탭 배지는 **모든 세션**의 대기 문장을 모은다(전용 세션 탭도 자기 배지) · 오래됨은 세션별 첫 문장 기준.
        let min = self.settings.int("tx.stale_min").max(1) as u64;
        let mut map: HashMap<u64, (usize, bool)> = HashMap::new();
        for s in self.all_sess() {
            let st = s
                .tx_first()
                .is_some_and(|f| f.at.elapsed().as_secs() >= min * 60);
            for it in s.tx_items() {
                let e = map.entry(it.editor).or_insert((0, st));
                e.0 += 1;
                e.1 = st;
            }
        }
        let mode = self.settings.get("tx.badge").unwrap_or("count").to_string();
        self.editors.set_tx_badges(map, &mode);
        let has = !self.sess.tx_none();
        // 툴바 Commit/Rollback = 지금 세션에 대기 문장이 있고 **세션이 한가할 때만**(통제 · docs/52 §3) · 색은 대기 여부 그대로.
        let open = self.gate().commit;
        let mut inv = Invalidations::default();
        // ★ Rollback = 서버가 "미커밋 변경 없음"을 확인해 준 동안은 비활성(11-15 · 호출 안에서 끝난 트랜잭션 · 순수 판정).
        let settled = self.sess.tx_settled;
        let rollback_on = sessions::rollback_enabled(open, settled, self.sess.tx_count());
        if let Some(gid) = self.tool_dock.group_of("run.rollback").map(str::to_string) {
            let tip = if open && !rollback_on {
                t(Msg::TipTxRollbackNone).to_string()
            } else {
                self.tool_tip("run.rollback", Msg::TipRollback)
            };
            if let Some(bar) = self.tool_dock.bar_mut(&gid) {
                bar.set_item_tip("run.rollback", &tip);
            }
        }
        for id in ["run.commit", "run.rollback"] {
            let on = if id == "run.rollback" {
                rollback_on
            } else {
                open
            };
            self.tool_dock.set_item_enabled(id, on, &mut inv);
            self.tool_dock.set_item_tone(
                id,
                if !has {
                    ToolTone::Default
                } else if stale {
                    ToolTone::Danger
                } else {
                    ToolTone::Accent
                },
                &mut inv,
            );
        }
        // ★ 운영 Commit 무장(D-300) = 빨강 + **남은 초 배지**(두 번째 클릭 = 커밋 · 시간 지나면 원래대로 · 10-16 사용자 "상단에 시간 제한 표시").
        if let Some(at) = self.sess.commit_armed {
            self.tool_dock
                .set_item_tone("run.commit", ToolTone::Danger, &mut inv);
            let left = self.tx_hold_arm_left_secs();
            self.tool_dock
                .set_item_badge("run.commit", Some(&left.to_string()), &mut inv);
            // ★ 빨간 무장 + 게이지(10-23 2단 통일 · 로그인 Delete 모양).
            let confirm_ms = self
                .settings
                .int("tx.prod_commit_confirm_ms")
                .clamp(1000, 60_000) as u64;
            let ratio = sessions::arm_ratio(at.elapsed(), Duration::from_millis(confirm_ms));
            self.tool_dock.set_item_armed("run.commit", ratio, &mut inv);
        } else {
            self.tool_dock.set_item_badge("run.commit", None, &mut inv);
            self.tool_dock.set_item_armed("run.commit", None, &mut inv);
        }
        self.redraw();
    }

    fn tx_is_stale(&self) -> bool {
        let min = self.settings.int("tx.stale_min").max(1) as u64;
        self.sess
            .tx_first()
            .is_some_and(|f| f.at.elapsed().as_secs() >= min * 60)
    }

    /// 오래된 미커밋 감시(about_to_wait · 1회 로그 + 배지 ⚠).
    pub(crate) fn tx_tick(&mut self) {
        if self.sess.tx_none() || self.sess.tx_stale_logged || !self.tx_is_stale() {
            return;
        }
        self.sess.tx_stale_logged = true;
        let min = self.settings.int("tx.stale_min").max(1).to_string();
        self.log_win
            .push(LogEntry::new(LogKind::Error, tf(Msg::StTxStale, &[&min])));
        self.sess.status = tf(Msg::StTxStale, &[&min]);
        self.sync_tx_ui();
    }

    /// 상태줄 트랜잭션 팝업: 모드 전환 · Commit(n) · Rollback(n) · 대기 문장 목록.
    pub(crate) fn open_tx_menu(&mut self) {
        use nexa_ctl::controls::ctxmenu::CtxItem;
        let auto = self.settings.flag("session.autocommit");
        let n = self.sess.tx_count();
        let mark = |on: bool, s: &str| {
            if on {
                format!("✓ {s}")
            } else {
                format!("   {s}")
            }
        };
        let mut items = vec![
            CtxItem::item("tx.auto", mark(auto, t(Msg::MnTxAuto))).with_active(auto),
            CtxItem::item("tx.manual", mark(!auto, t(Msg::MnTxManual))).with_active(!auto),
            CtxItem::Separator,
            CtxItem::item("tx.commit", tf(Msg::MnTxCommitN, &[&n.to_string()]))
                .with_shortcut(self.keymap.display_of("run.commit")),
            CtxItem::item("tx.rollback", tf(Msg::MnTxRollbackN, &[&n.to_string()]))
                .with_shortcut(self.keymap.display_of("run.rollback")),
        ];
        if n > 0 {
            items.push(CtxItem::Separator);
            for it in self.sess.tx_items().iter().take(12) {
                items.push(CtxItem::item(
                    "tx.noop",
                    format!("{}  {}", it.when, it.summary),
                ));
            }
        }
        self.open_status_popup(self.status_tx_rect, items);
    }

    /// 잃는 순간의 확인 팝업(Commit / Rollback / Cancel) — 상태줄 트랜잭션 세그먼트 자리(없으면 창 가운데).
    pub(crate) fn open_tx_guard(&mut self, commit: Msg, rollback: Msg) {
        use nexa_ctl::controls::ctxmenu::CtxItem;
        let n = self.sess.tx_count().to_string();
        self.sess.status = tf(Msg::StTxGuard, &[&n]);
        let items = vec![
            CtxItem::item("tx.commit_then", t(commit)),
            CtxItem::item("tx.rollback_then", t(rollback)),
            CtxItem::Separator,
            CtxItem::item("tx.cancel", t(Msg::MnTxCancel)),
        ];
        let mut r = self.status_tx_rect;
        if r.w == 0 {
            if let Some(w) = &self.window {
                let sz = w.inner_size();
                r = Rect::new(
                    sz.width as i32 / 2 - px(120.0, self.scale),
                    sz.height as i32 / 2,
                    0,
                    0,
                );
            }
        }
        self.open_status_popup(r, items);
    }

    /// 팝업 항목(`tx.*`).
    pub(crate) fn tx_pick(&mut self, id: &str) {
        match id {
            "auto" => self.set_autocommit(true),
            "manual" => self.set_autocommit(false),
            // 상태줄 팝업의 Commit/Rollback도 메뉴·툴바와 같은 문지기를 지난다(docs/52 §3).
            "commit" => self.menu_action("run.commit"),
            "rollback" => self.menu_action("run.rollback"),
            // 팝업의 "커밋/롤백하고 계속"도 문지기를 지난다(T-122 — 종전엔 바쁜 세션에도 줄을 세웠다).
            "commit_then" => {
                let Some(pass) = self.gate_pass() else {
                    return;
                };
                self.sess.submit(pass, worker::Cmd::Commit);
                self.tx_close(TxOutcome::Committed);
                self.run_tx_after();
            }
            "rollback_then" => {
                let Some(pass) = self.gate_pass() else {
                    return;
                };
                self.sess.submit(pass, worker::Cmd::Rollback);
                self.tx_close(TxOutcome::RolledBack);
                self.run_tx_after();
            }
            "cancel" => self.tx_after = None,
            _ => {}
        }
    }

    fn run_tx_after(&mut self) {
        match self.tx_after.take() {
            Some(TxAfter::CloseTab(i)) => {
                self.editors.close_tab_confirmed(i);
                self.set_focus(Focus::Editor);
            }
            Some(TxAfter::Disconnect) => self.disconnect_force(),
            // 다른 세션에도 미커밋이 남아 있을 수 있다 → 다시 점검(전부 답해야 종료).
            Some(TxAfter::Exit) => self.request_exit(),
            Some(TxAfter::SwitchAuto) => self.set_autocommit_now(true),
            None => {}
        }
    }

    /// 모드 전환 — 수동 → 자동인데 대기 문장이 있으면 먼저 묻는다.
    fn set_autocommit(&mut self, on: bool) {
        if on && !self.sess.tx_none() {
            self.tx_after = Some(TxAfter::SwitchAuto);
            self.open_tx_guard(Msg::MnTxCommitSwitch, Msg::MnTxRollbackSwitch);
            return;
        }
        self.set_autocommit_now(on);
    }

    /// 설정 + **살아 있는 모든 세션**(워커 명령 `Cmd::Autocommit` · 큐 순서 보장 · 09-28). 세션이 작업 중이면 문지기가 거부(설정도
    /// 그대로 — 설정과 세션이 어긋나지 않게 · 09-19 검토).
    /// 🔧 09-28(사용자 실기 "자동 커밋인데 커밋/롤백 버튼 활성"): 종전엔 `SET AUTOCOMMIT` 스크립트를 **활성 세션 하나**에만, 그것도
    ///   한가할 때만 보냈다 → 다른 연결·탭 전용 세션·잠든 세션의 러너는 옛 모드로 남아 그리드 적용이 `tx_left_open`을 보고했다.
    fn set_autocommit_now(&mut self, on: bool) {
        if !self.gate_open() {
            return;
        }
        let _ = self
            .settings
            .set("session.autocommit", if on { "on" } else { "off" });
        self.persist_settings();
        for s in self.all_sess() {
            s.control(worker::Cmd::Autocommit(on));
        }
        self.log_win.push(LogEntry::new(
            LogKind::Info,
            if on {
                "SET AUTOCOMMIT ON".to_string()
            } else {
                "SET AUTOCOMMIT OFF".to_string()
            },
        ));
        if on {
            self.tx_close(TxOutcome::Switched);
        }
        self.sync_tx_ui();
    }

    /// 열린 수동 트랜잭션을 결과와 함께 닫고 대기 목록을 비운다(커밋·롤백·암묵·전환·끊김 — docs/44 §3).
    pub(crate) fn tx_close(&mut self, outcome: TxOutcome) {
        // (세션이 끊기는 경로도 여기를 지난다 — Lost) 큰 결과·메타를 놓았을 수 있다.
        if matches!(outcome, TxOutcome::Lost) {
            self.mem_released();
        }
        // 커밋을 기다리던 DDL(docs/57 D-107): 커밋 계열 = 이제 다른 세션(메타 세션)도 본다 → 반영 · 롤백·소실 = 버림 ·
        // 읽기 트랜잭션 종료는 변경이 없던 것이라 대기열과 무관.
        match &outcome {
            TxOutcome::Committed
            | TxOutcome::ImplicitCommit(_)
            | TxOutcome::Switched
            | TxOutcome::AutoCommitted(_) => {
                let ddl = std::mem::take(&mut self.sess.ddl_wait);
                self.meta_flush(ddl);
            }
            TxOutcome::RolledBack | TxOutcome::Lost | TxOutcome::AutoRolledBack(_) => {
                self.sess.ddl_wait.clear();
            }
            _ => {}
        }
        let stamp = nsql_log::now_local().stamp();
        self.txlog
            .select_session(self.sess.id)
            .close_tx(outcome, stamp);
        self.tx_clear();
        self.txlog_win.redraw();
    }
}

/// 경고 카드 제목(10-16 사용자 "첫 트랜잭션 뒤 경과 시간") = "미커밋 N문장 · 첫 문장(HH:MM) 뒤 M분 경과" + 문장 수.
fn tx_warn_title(s: &sessions::Sess) -> (String, usize) {
    let n = s.tx_count();
    let (age_min, when) = s.tx_first().map_or_else(
        || (s.last_exec.elapsed().as_secs() / 60, String::new()),
        |f| (f.at.elapsed().as_secs() / 60, f.when.clone()),
    );
    (
        tf(
            Msg::TxWarnTitle,
            &[&n.to_string(), &age_min.to_string(), &when],
        ),
        n,
    )
}
