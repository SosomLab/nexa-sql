//! App — `drain_events`의 큰 `RunEvent::*` 가지 본문(220차 T-248 · 11-01 · docs/93 §8) — 사건 하나 = 메서드 하나(`on_ev_*`) ·
//!   본문은 `events.rs`에서 **그대로 옮긴 것**(동작 불변 · 들여쓰기만) · 루프 제어가 필요한 가지(Error)는 bool을 돌려 호출부가 `continue`.
//!   새 사건 처리는 여기(또는 그 기능의 app/<기능>.rs)에 · `drain_events`는 분기와 공통 전후 처리만 남긴다.

use crate::*;

impl App {
    /// `drain_events`의 `RunEvent::Begin` 가지(220차 T-248 분해 · 동작 불변 · 11-01).
    /// `text` = 러너가 실어 준 문장 글(실행 끝의 수식 재계산처럼 **본 실행의 항목 목록 밖**에서 도는 문장 · 11-13) — 있으면 그 글을
    /// 쓰고, 본 실행의 묶음·진행 표시(항목 번호 매핑 · 실행 카드 "n / 전체")는 건드리지 않는다.
    pub(crate) fn on_ev_begin(
        &mut self,
        index: usize,
        server: bool,
        summary: &str,
        text: Option<String>,
    ) {
        // 접속 명령(`CONNECT`·`DISCONNECT`)은 문장이 아니다 — 트랜잭션 로그에 넣으면 `Done`이 없어 "실행 중"으로 남는다(139차 win).
        let conn_cmd = matches!(summary, "Connect" | "Disconnect");
        let extra = text.is_some();
        if index == 0 && !extra {
            self.txlog.select_session(self.sess.id).begin_batch();
        }
        if !extra {
            self.run_toast.set_phase(
                self.sess.run_card,
                runtoast::Phase::Running {
                    index,
                    total: self.sess.last_run_items.len(),
                },
            );
        }
        if server {
            self.tx_unsettle();
            self.sess.binds_index = None;
            // 문장이 새로 시작하면 앞 문장의 실행 요청을 버린다(변수 없는 문장의 결과에 옛 값이 붙지 않게 · T-582).
            self.sess.run_pin = None;
        }
        let stmt = text.unwrap_or_else(|| {
            self.sess
                .last_run_items
                .get(index)
                .cloned()
                .unwrap_or_default()
        });
        // 세션 상태를 바꾸는 문장이 서버로 나가면 이 세션은 유휴로 닫지 않고, 재접속 때 한 번 알린다(docs/52 §6-4 · D-103).
        // 표식은 문장이 실제로 도는 세션에 붙는다(`CONNECT` 뒤 문장 = 새 세션). 켜지는 순간 원인 문장을 로그에 남긴다.
        // ★ T-123(219차): Oracle GTT에 넣는 평범한 INSERT/MERGE도 세션 상태(적재된 메타의 TEMPORARY · 왕복 0).
        if server
            && !self.sess.stateful
            && (sessions::alters_session_state(&stmt) || self.inserts_into_temp(&stmt))
        {
            self.sess.stateful = true;
            let head: String = stmt.lines().next().unwrap_or("").chars().take(80).collect();
            self.log_win.push(LogEntry::new(
                LogKind::Info,
                tf(Msg::StSessStateful, &[head.trim()]),
            ));
        }
        // 전송 로그는 **서버로 가는 항목에만**(클라이언트 명령은 네트워크 0 · mac 09-21 `PRINT`/`VARIABLE`에 찍히던 것).
        if server {
            dlog!(self, LogLayer::Net, LogLevel::Timing, {
                let now = nsql_log::now_local().stamp();
                LogEntry::new(
                    LogKind::Send,
                    tf(Msg::LogDetSent, &[&now, &stmt.len().to_string()]),
                )
            });
        }
        let purpose = if stmt
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("SET AUTOCOMMIT")
        {
            TxPurpose::Util
        } else {
            TxPurpose::User
        };
        // 트랜잭션 로그 = **서버로 가는 문장만**(139차 win V1): 클라이언트 명령(`DEFINE`·`VARIABLE`·로컬 `EXEC :A := 5` …)과
        // 접속 명령은 `Done`이 오지 않아 "실행 중"으로 남았다.
        if server && !conn_cmd {
            self.txlog.select_session(self.sess.id).begin(
                nsql_log::now_local().stamp(),
                self.sess.run_editor,
                purpose,
                index,
                &stmt,
            );
            self.txlog_win.redraw();
        }
    }

    /// `drain_events`의 `RunEvent::ResultSet` 가지(220차 T-248 분해 · 동작 불변 · 11-01).
    pub(crate) fn on_ev_result_set(
        &mut self,
        index: usize,
        rs: nsql_core::ResultSet,
        elapsed: std::time::Duration,
        more: bool,
        label: Option<String>,
    ) {
        // ★ 조회 성공 = "있음" 신호(T-138): 결과셋이 있는 문장은 `Done`이 오지 않으므로(러너는 결과셋이 없거나 영향 행 수가
        //   있을 때만 Done을 낸다) 여기서 부른다 — 같은 이름은 한 번만 시도하므로 결과셋이 여럿이어도 겹치지 않는다.
        if let Some(stmt) = self.sess.last_run_items.get(index).cloned() {
            self.meta_on_ok(&stmt);
        }
        self.txlog
            .select_session(self.sess.id)
            .result(index, rs.rows.len() as u64, elapsed);
        self.run_toast.first_page(
            self.sess.run_card,
            rs.rows.len() as u64,
            rs.approx_bytes(),
            elapsed,
        );
        dlog!(self, LogLayer::Net, LogLevel::Timing, {
            let b = rs.approx_bytes();
            LogEntry::new(
                LogKind::Fetch,
                tf(
                    Msg::LogDetFirstSeg,
                    &[&nsql_core::fmt_bytes(b), &speed_of(b, elapsed)],
                ),
            )
            .rows(rs.rows.len() as u64)
            .elapsed(elapsed)
        });
        self.run_toast.set_phase(
            self.sess.run_card,
            runtoast::Phase::Done {
                rows: Some(rs.rows.len() as u64),
                secs: elapsed.as_secs_f64(),
                stages: String::new(),
            },
        );
        self.sess.last_rows = Some(rs.rows.len());
        self.sess.last_secs = Some(elapsed.as_secs_f64());
        let n = rs.rows.len().to_string();
        let secs = format!("{:.3}", elapsed.as_secs_f64());
        // 페치 상한에서 잘렸으면 "더 있음"을 알린다(DBeaver식 · 사용자 09-15).
        self.sess.status = if more {
            tf(Msg::StRowsMore, &[&n, &secs])
        } else {
            tf(Msg::StRows, &[&n, &secs])
        };
        // ★ AI 도구의 숨김 실행(11-12): 결과는 AI에게 줄 글로만 잡고 그리드·결과 탭·탭 제목은 건드리지 않는다.
        if self.ai.pending.as_ref().is_some_and(|p| p.silent) {
            self.ai_capture_result(&rs);
            return;
        }
        // 결과는 실행을 시작한 결과 탭의 그리드로(탭이 이미 닫혔으면 버림) · 탭 제목 갱신(T-93).
        // 이 결과를 만든 문장 하나를 그리드에 알린다 — 건수(Σ)·OFFSET 재질의·새로고침·SQL 복사가 스크립트 전체가
        // 아니라 **그 문장**을 쓴다 · 조회 문장이 아니면(EXEC/PRINT의 REF CURSOR 등) 건수 불가(09-19 규정).
        let stmt = self.sess.last_run_items.get(index).cloned();
        // 방언을 아는 분할(D-434): DuckDB·ClickHouse `FROM t` · PG `TABLE t`도 조회 = 건수·재질의 가능.
        let dialect = self.sess.dialect;
        let is_query = stmt.as_deref().is_some_and(|s| {
            nsql_script::split_script_in(s, Some(dialect))
                .first()
                .is_some_and(|it| {
                    matches!(
                        it.kind,
                        nsql_script::ItemKind::Sql(nsql_script::SqlKind::Query)
                    )
                })
        });
        // ★ 같은 문장이 결과를 둘 이상 냈으면(REF CURSOR 여러 개 · 암묵 결과 · 다중 결과 집합) 두 번째부터는
        //   딸린 결과 탭으로 — 종전에는 같은 그리드를 덮어써 마지막 것만 남았다(09-21).
        let same_stmt = self.sess.run_set_stmt == Some(index);
        let slot = sessions::extra_result_slot(
            self.sess.run_set_stmt,
            index,
            self.sess.run_children,
            self.settings.flag("grid.result_per_statement"),
        );
        self.sess.run_set_stmt = Some(index);
        let k = match slot {
            Some(ord) => {
                self.sess.run_children = ord + 1;
                self.child_result_tab(self.sess.run_tab, ord)
            }
            None => self.sess.run_tab,
        };
        // 이름 있는 결과(커서 변수)나 같은 문장의 추가 결과는 조회 문장 하나로 다시 만들 수 없다 → 건수·재질의 불가.
        let is_query = is_query && !(same_stmt && slot.is_some()) && label.is_none();
        // ★ 방언은 **그 결과를 만든 세션의 것**으로 같이 싣는다(사용자 09-26 Linux — 종전에는 접속 성공 시점에만
        //   일괄로 넣어, 뒤이어 다른 방언으로 `CONNECT`하면 옛 결과 그리드의 방언까지 덮어써졌다 → Oracle 결과에
        //   SQL Server 문법(`[열]`)으로 UPDATE를 만들어 ORA-00936. 결과의 방언은 결과의 속성이다 · DR-33).
        let dial = self.sess.dialect;
        // ★ 운영 여부도 같은 이유로 **그 결과를 만든 세션의 것**(10-15 사용자 실기: 전용 NON 세션을 쓰다 공유 PRD로
        //   돌아온 탭의 그리드가 옛 `prod=false`를 쥔 채 재실행돼 편집이 열렸다 · 서버 유형 게이트 `announce_env_change`의 짝).
        let prod =
            self.sess.spec.as_ref().and_then(|sp| sp.env) == Some(nsql_script::ConnEnv::Prod);
        // ★ 증분 표시(사용자 10-09): 탭의 행 수가 0(전체)이고 더 있으면 첫 세그먼트를 보인 채 **나머지를 자동으로 이어 받는다**
        //   (⇊와 같은 길 · 배치마다 `Batch` · ■/진행률/예산은 배치 경계) — `whole`이면 종전대로(드라이버가 전부 읽은 뒤 표시).
        let live = self.settings.get("grid.fetch_display") != Some("whole");
        // ★ D-463 "실행당 1회": 새 실행의 첫 결과가 이 탭에 붙는다 → 엄격 교체 경고 기록을 지운다(협업 V1 5d · 11-06).
        self.refetch_warned.remove(&k);
        // ★ AI 도구 `run_query`/`explain`/`/query`가 기다리면 글로 잡아 둔다(docs/110 · 11-11).
        self.ai_capture_result(&rs);
        let text_values = dial == Dialect::Postgres && self.sess.binds_index != Some(index);
        // ★ 결과 탭이 자기 실행 변수를 든다(T-582): 이 문장의 요청이 왔으면 그것 · 아니면 비운다(재실행 = 지우고 다시).
        let run_pin = self
            .sess
            .run_pin
            .as_ref()
            .filter(|(i, _)| *i == index)
            .map(|(_, p)| p.clone());
        // ★ 결과가 만들어진 DB(SQL Server · 12-30): 러너는 `USE` 가 성공한 뒤 `DbChanged` 를 먼저 보내므로 지금 값이 실행 때 값이다.
        let result_db = (dial == Dialect::Mssql)
            .then(|| {
                self.sess
                    .current_db
                    .clone()
                    .or_else(|| self.sess.default_unit.clone())
            })
            .flatten();
        if let Some(g) = self.grid_for(k) {
            g.set_result(rs);
            g.set_run_pin(run_pin);
            g.set_result_db(result_db);
            // ★ T-566: 바인드 없는 PostgreSQL 조회 = 값이 글로 온 결과(드라이버가 열 타입 이름을 채워도 값은 글이다) — 편집 뒤 재조회가
            //   같은 글로 받게 그리드에 알린다(종전 신호 = "타입 이름이 전부 빈 글"은 타입 이름이 채워지면 쓸 수 없다).
            g.set_text_values(text_values);
            g.set_dialect(dial);
            g.set_prod(prod);
            g.set_more(more);
            if let Some(s) = stmt.as_deref() {
                g.set_result_origin(s, is_query);
            }
            if live && more && g.page_rows() == 0 && is_query {
                // 세션이 아직 busy(Done 전)라 여기서 청하면 `session_blocked`에 막힌다 → 예약 · Done 뒤 거둔다(협업 bin119).
                g.arm_auto_fetch_all();
            }
        }
        // ★ T-93 ⓑ: "더 있음" = 서버 커서가 이 결과를 물고 있을 수 있다 → 이 탭이 커서의 주인.
        if more {
            self.sess.cursor_owner = Some(k);
        }
        // 외래 키 열 표시(T-180 ⑥) — 활성 그리드 기준(다른 탭의 결과면 탭 전환 때 drain이 다시 맞춘다).
        self.grid_fk_sync();
        // ★ Output 탭을 보던 중이라도 결과 셋이 오면 **그 결과 탭으로**(사용자 10-01 ㉘ · `output.activate = always`만 예외 ·
        //   포커스는 그대로 — 편집 중인 캐럿을 뺏지 않는다). 다른 편집기의 패널이면 그 패널의 활성만 바꾼다.
        let policy = self
            .settings
            .get("output.activate")
            .unwrap_or("no_results")
            .to_string();
        let ed = self.sess.run_editor;
        if ed == self.panel_editor {
            if crate::results::switch_to_result(self.panel.output_active(), &policy) {
                if let Some(i) = self.panel.index_of(k) {
                    let f = self.focus;
                    self.activate_result(i);
                    self.set_focus(f);
                }
            }
        } else if let Some(p) = self.panels.get_mut(&ed) {
            if crate::results::switch_to_result(p.output_active(), &policy) {
                if let Some(i) = p.index_of(k) {
                    p.active = i;
                    p.sync_bar();
                }
            }
        }
        // ★ 편집 준비(키 조회·열 명세)는 결과가 온 직후에(그리드 사건을 기다리지 않는다 · docs/87).
        if k == self.grid_tab {
            self.after_grid_event();
        }
        // ★ 행을 돌려주는 **쓰기**(`… RETURNING` · `OUTPUT` · `EXPLAIN ANALYZE <DML>` · 데이터를 바꾸는 CTE · T-567 12-10 PG 판정):
        //   결과가 왔다고 조회로 치면 대기 변경이 0으로 남아 탭 배지 · Commit 강조 · 닫을 때 확인이 이 변경을 모른다(러너는
        //   트랜잭션을 들고 있다). 분류가 DML · 트랜잭션 DDL이면 대기 목록에 올린다(영향 행 수는 모름 = DML이면 올림 · 같은 문장은 한 번).
        let write_class = stmt
            .as_deref()
            .map(|s| nsql_core::TxClass::of_sql_in(s, Some(dialect)))
            .filter(|c| {
                matches!(
                    c,
                    nsql_core::TxClass::Insert
                        | nsql_core::TxClass::Update
                        | nsql_core::TxClass::Delete
                ) || c.is_ddl()
            });
        match (write_class, stmt.as_deref()) {
            (Some(_), Some(s)) => self.tx_on_done(index, s, None),
            _ => self.tx_on_read(index),
        }
        self.retitle_result(k);
        if let Some(name) = label {
            self.title_result_as(k, &name);
        } else if let (Some(ord), true) = (slot, same_stmt) {
            // 같은 문장의 이름 없는 추가 결과(암묵 결과 · 다중 결과 집합) = "제목 (n)" · 다른 문장의 결과는 제 SQL에서 제목을 얻었다.
            let base = self.result_title(self.sess.run_tab);
            self.title_result_as(k, &format!("{base} ({})", ord + 2));
        }
    }

    /// `drain_events`의 `RunEvent::DriverLimits` 가지(220차 T-248 분해 · 동작 불변 · 11-01).
    pub(crate) fn on_ev_driver_limits(
        &mut self,
        driver: String,
        limits: Vec<nsql_core::DriverLimit>,
        at_connect: bool,
    ) {
        let title = tf(
            if at_connect {
                Msg::ToastDriverLimitsTitle
            } else {
                Msg::ToastDriverLimitsHit
            },
            &[&driver],
        );
        // ★ 토스트 = 핵심 낱말만 한 줄 + "자세한 내용은 로그 창"(사용자 10-13 "경고가 너무 길다") · 상세(• 줄 + 전환 안내)는 로그 창에.
        let short = limits
            .iter()
            .map(|l| t(crate::app::output::limit_short(*l)))
            .collect::<Vec<_>>()
            .join(" · ");
        // ★ 접속 직후 안내는 "다시 보지 않기"(사용자 10-21): `notice.oracle_thin`이 꺼져 있으면 토스트만 생략(로그 창 상세는 그대로) ·
        //   켜져 있으면 [다시 보지 않기] 버튼 = `notice.hide:oracle_thin` → 설정 ▸ 숨겨진 메시지에서 다시 켠다. 제약 기능을 실제로
        //   요청했을 때의 경고(`at_connect == false`)는 숨기지 않는다.
        if !at_connect {
            self.toasts.push(
                toast::ToastKind::Warn,
                title.clone(),
                tf(Msg::ToastLimitsShort, &[&short]),
            );
        } else if self.settings.flag("notice.oracle_thin") {
            self.toasts.push_button(
                toast::ToastKind::Warn,
                title.clone(),
                tf(Msg::ToastLimitsShort, &[&short]),
                t(Msg::BtnDontShowAgain),
                "notice.hide:oracle_thin",
            );
        }
        self.log_win.push(LogEntry::new(LogKind::Info, title));
        for l in &limits {
            self.log_win.push(LogEntry::new(
                LogKind::Info,
                format!("  • {}", t(crate::app::output::limit_msg(*l))),
            ));
        }
        self.log_win.push(LogEntry::new(
            LogKind::Info,
            format!("  {}", t(Msg::LimitHintOracle)),
        ));
    }

    /// `drain_events`의 `RunEvent::Connected` 가지(220차 T-248 분해 · 동작 불변 · 11-01).
    pub(crate) fn on_ev_connected(
        &mut self,
        description: String,
        dialect: nsql_core::Dialect,
        schema: String,
        database: String,
        autocommit: bool,
    ) {
        // ★ 접속별 자동 커밋(T-77 잔여 · 10-30): 스펙/프로필 `autocommit=`이 러너 모드를 바꿨으면(설정과 다름) 로그 + 토스트로
        //   알린다 — 커밋/롤백 버튼·대기 표식은 여전히 전역 설정을 보므로 사용자가 차이를 알아야 한다.
        if autocommit != self.settings.flag("session.autocommit") {
            let m = tf(
                Msg::StProfileAutocommit,
                &[if autocommit { "on" } else { "off" }],
            );
            self.log_win.push(LogEntry::new(LogKind::Info, m.clone()));
            self.toasts
                .push(toast::ToastKind::Info, description.clone(), m);
        }
        // ★ 연결 기본 작업 단위(⑯): DB 전환 방언 = 접속 직후 DB · 그 밖 = 현재 스키마.
        self.sess.default_unit = if matches!(
            dialect,
            nsql_core::Dialect::Mssql | nsql_core::Dialect::Mysql
        ) {
            Some(database).filter(|d| !d.is_empty())
        } else {
            Some(schema.clone()).filter(|s| !s.is_empty())
        };
        self.sess.current_db = None;
        // 새 접속 = 이 세션에 대한 탭 기억은 전부 버린다(재접속 뒤 옛 스키마를 되밀지 않게 · ㉔).
        let sid = self.sess.id;
        self.tab_unit.retain(|(_, s), _| *s != sid);
        self.sess.disc_path = None;
        self.sess.disc_logged = false;
        self.sess.status = tf(
            Msg::StConnected,
            &[
                sessions::status_conn_desc(dialect.is_file_based(), &description),
                &dialect.to_string(),
            ],
        );
        self.startup_connected = true;
        if self.sess.skip_done == 0 {
            self.sess.busy = false;
        }
        self.sess.dialect = dialect;
        // ★ T-325 2차(11-04): 방언이 확정되면 SQL 구문 탭의 강조 키워드도 그 방언으로(예약어 표 · 108 §9) — 전용 세션은 그 탭만 ·
        //   공유 세션은 전용 세션이 소유한 탭을 뺀 전부.
        let scope = match self.sess.owner {
            Some(tab) => editors::SqlDialectScope::Only(vec![tab]),
            None => editors::SqlDialectScope::Shared {
                private_tabs: self
                    .all_sess()
                    .filter(|s| !s.closing)
                    .filter_map(|s| s.owner)
                    .collect(),
            },
        };
        self.editors.apply_sql_dialect(dialect, scope);
        self.sess.connected = true;
        self.sess.watch.autocommit = autocommit;
        self.sess.cur_schema = Some(schema).filter(|s| !s.is_empty());
        let was_broken = std::mem::take(&mut self.sess.broken);
        // ★ 전용 탭 복귀 안내(107 §9-4 · D-270): 전용 세션은 거의 늘 상태가 있다(CONNECT 자체 · ALTER SESSION) → 끊겼다 붙으면 알린다.
        if was_broken && self.sess.is_private() {
            let m = t(Msg::StPrivateSessReset).to_string();
            self.log_win.push(LogEntry::new(LogKind::Info, m.clone()));
            self.toasts
                .push(toast::ToastKind::Warn, description.clone(), m);
        }
        // 접속 성공 = 끝점이 살아 있다(107 §9-2) — 끊겼던 끝점이면 복귀 전파 · 131차: 레지스트리가 멀쩡해도 흘린다
        // (세션 0 → `health_gc`가 기록을 지운 뒤 다시 접속 = 탐색기 헤더 "끊김"만 남던 결함 · 사용자 10-19).
        if let Some(ep) = app::health::ep_text(self.sess.spec.as_ref()) {
            self.health_event(&ep, app::health::HealthEvent::Up);
        }
        self.sess.user_disconnected = false;
        self.sess.idle_closed = false;
        self.sess.desc = description.clone();
        self.sess.key_cache.clear();
        self.sess.touch();
        self.txlog.set_session_label(self.sess.id, &description);
        self.log_win.set_session(&description);
        // 새 접속 = 서버의 세션 상태는 처음부터 — 앞 세션에서 세션 설정·임시 데이터를 만들었으면 한 번 알린다.
        if std::mem::take(&mut self.sess.stateful) {
            let m = t(Msg::StSessStateLost).to_string();
            self.log_win.push(LogEntry::new(LogKind::Info, m.clone()));
            // 안내지 오류가 아니다(사용자 09-30 "에러처럼 뜨는 토스트") — 경고 종류로.
            self.toasts
                .push(toast::ToastKind::Warn, description.clone(), m);
        }
        // 방언은 **이 세션의 결과 그리드**에만(Copy SQL 방언): 공유 세션 = 전용 탭을 뺀 전부 · 전용 세션 = 주인 탭의 것.
        self.set_dialect_for_sess_grids(dialect);
        self.tx_close(TxOutcome::Lost);
        if self.sess.is_private() {
            self.log_win.push(LogEntry::new(
                LogKind::Connect,
                tf(Msg::StSessPrivateOpened, &[&description]),
            ));
        }
        if self.sess.attempt_inflight {
            self.primary_sess = self.sess.id;
        }
        // ★ 탐색기 = 서버별(docs/52 §2-2): **어떤 세션이든** 붙은 서버의 탐색기를 확보한다(이미 있으면 그대로 · 메타가
        //   인텔리센스·툴팁의 단일 원천이라 그 서버에 붙은 세션이 하나라도 있는 동안 유지된다). 활성 탭의 세션이면 앞으로.
        self.explorer_attach();
    }

    /// `drain_events`의 `RunEvent::Timing` 가지(220차 T-248 분해 · 동작 불변 · 11-01).
    pub(crate) fn on_ev_timing(&mut self, index: usize, timeline: nsql_core::Timeline) {
        // 상태줄 = 결과 요약 + 단계별 소요(docs/26). 렌더 시간은 그리드 푸터가 자체 표시.
        self.txlog
            .select_session(self.sess.id)
            .timing(index, timeline.total());
        self.run_toast.timing(
            self.sess.run_card,
            timeline.total().as_secs_f64(),
            timeline.summary(),
        );
        for sp in &timeline.spans {
            let (layer, msg) = match sp.stage {
                nsql_core::Stage::Send => (LogLayer::Net, Msg::LogDetStageSend),
                nsql_core::Stage::Execute => (LogLayer::Exec, Msg::LogDetStageExec),
                nsql_core::Stage::Fetch | nsql_core::Stage::Receive => {
                    (LogLayer::Fetch, Msg::LogDetStageFetch)
                }
                nsql_core::Stage::Load => (LogLayer::Load, Msg::LogDetStageLoad),
                _ => (LogLayer::App, Msg::LogDetStageOther),
            };
            if layer == LogLayer::App {
                continue;
            }
            dlog!(self, layer, LogLevel::Timing, {
                let b = sp.bytes.unwrap_or(0);
                LogEntry::new(
                    LogKind::Info,
                    tf(
                        msg,
                        &[
                            sp.stage.label(),
                            &nsql_core::fmt_dur(sp.dur),
                            &nsql_core::fmt_bytes(b),
                            &speed_of(b, sp.dur),
                            sp.note.as_deref().unwrap_or(""),
                        ],
                    ),
                )
                .rows(sp.rows)
                .elapsed(sp.dur)
            });
        }
        self.sess.status = format!("{} · ⏱ {}", self.sess.status, timeline.summary());
    }

    /// `drain_events`의 `RunEvent::Error` 가지(220차 T-248 분해 · 동작 불변 · 11-01). 돌려주는 값 = 바깥 루프 `continue`(이 사건의 뒤 처리를 건너뜀).
    pub(crate) fn on_ev_error(
        &mut self,
        index: usize,
        line: usize,
        error: nsql_core::DbError,
    ) -> bool {
        // 주입 재조회가 실패했으면 그리드를 원문으로 되돌리고 주입 없이 다시 판정(87 §13 · WITHOUT ROWID 표 등).
        // 🔧 09-28: **재조회가 나가 있을 때만** — 사용자의 다른 문장(예: 자동 커밋 모드의 COMMIT/ROLLBACK 오류)이
        //   같은 탭에서 실패하면 성공해 둔 주입 계획을 "실패"로 지우고 버튼을 영영 껐다.
        if let Some(g) = self.run_grid() {
            if g.inject_pending() {
                g.requery_failed();
            }
        }
        self.txlog
            .select_session(self.sess.id)
            .error(index, error.code, &error.message);
        self.txlog_win.redraw();
        if std::mem::take(&mut self.sess.run_cancel_requested) {
            // 사용자가 ■를 눌러 드라이버가 끊은 실행 — 오류 토스트 대신 "중지됨"(T-108).
            if std::mem::take(&mut self.sess.run_cancel_drops) {
                // 소켓을 끊은 취소(SQL Server): 열린 트랜잭션은 서버가 롤백 · 다음 실행 때 자동 재접속.
                self.tx_close(TxOutcome::Lost);
                self.sess.status = t(Msg::StRunCancelledDrop).into();
                self.log_win
                    .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
            } else {
                self.sess.status = t(Msg::StRunCancelled).into();
            }
            self.run_toast
                .set_phase(self.sess.run_card, runtoast::Phase::Stopped { rows: 0 });
            if let Some(g) = self.run_grid() {
                g.clear_result();
            }
            self.sess.busy = false;
            self.sync_run_stmt_button();
            self.editors.set_running(self.sess.run_editor, false);
            self.redraw();
            return true;
        }
        // 공통 분류 + 코드 부각(docs/42): 상태줄 · 결과 메시지 · 로그 창 · 토스트(분류된 오류만).
        let stmt = self
            .sess
            .last_run_items
            .get(index)
            .cloned()
            .unwrap_or_default();
        let err_dialect = sessions::error_dialect(
            self.sess.connected,
            self.sess.dialect,
            self.sess.last_spec.as_ref().and_then(|s| s.dialect),
        );
        let (cls, summary) = toast::summarize(err_dialect, error.code, &error.message, &stmt);
        // ★ 11-19: 줄 번호 = 문서 기준(실행한 조각의 시작 줄을 더한다 · Output 줄과 같은 기준).
        let doc_line = self.sess.run_line_base + line.max(1);
        self.sess.status = tf(Msg::StErrorLine, &[&doc_line.to_string(), &summary]);
        // "테이블/뷰 없음"인데 탐색기에는 그 이름이 있다 = 트리가 낡았다 → 그 폴더만 다시(docs/57 T4).
        if cls.class == nsql_core::ErrorClass::NoTable
            && self.settings.flag("meta.refresh_on_missing")
        {
            let name = explorer::missing_name(&error.message);
            let schema = self.meta_default_schema();
            self.explorer
                .note_missing(self.sess.spec.as_ref(), name.as_deref(), schema.as_deref());
        }
        // ★ T-542(사용자 12-01 "AI가 조회한 뒤 편집기가 1줄로 간다"): 문서 밖에서 온 실행(AI 도구 · 디스크 실행 · 메뉴가 만든 문장)의
        //   줄 번호는 그 문장 안의 줄이다 — 문서 줄로 읽으면 미니맵 표식과 캐럿이 엉뚱한 줄(대개 1줄)로 간다.
        let from_doc = self.sess.run_from_doc;
        if from_doc && self.settings.flag("editor.minimap_errors") && line > 0 {
            let ed_line = self.sess.run_line_base + line - 1;
            self.editors
                .set_error_line(self.sess.run_editor, Some(ed_line));
        }
        // ★ T-371(사용자 10-19): 오류 위치로 캐럿 — 드라이버 위치(문장 안 글자)가 있으면 그 자리 · 없으면 문장 시작 줄.
        //   실행한 편집기 탭이 지금 활성일 때만(다른 탭·Output 보는 중엔 옮기지 않는다) · 선택은 만들지 않는다.
        if from_doc
            && self.settings.flag("editor.error_goto")
            && self.editors.active_id() == self.sess.run_editor
        {
            let start = self.sess.last_run_starts.get(index).copied().flatten();
            let stmt_len = stmt.chars().count();
            let by_pos =
                app::run::error_caret(self.sess.run_src_base, start, error.position, stmt_len);
            // ★ T-372(사용자 10-20): 구문 오류면 서버 위치 **앞 구간**에서 키워드 오타 후보를 찾아 **첫 번째**로 캐럿 ·
            //   Output에 후보 + 서버 위치 한 줄. 별도 부품(`app/errsuspect.rs` → nsql-script `errsuspect`) · 향상 모드 = 설정 강제 끔.
            let by_suspect = if app::errsuspect::analyze_wanted(
                self.settings.flag("editor.error_analyze"),
                cls.class,
                start,
            ) {
                let t0 = std::time::Instant::now();
                let suspects =
                    self.error_suspects(err_dialect, &stmt, error.position, &error.message);
                if std::env::var_os("NSQL_TRACE_ERRPOS").is_some() {
                    self.log_win.push(LogEntry::new(
                        LogKind::Info,
                        format!(
                            "[errpos] suspects={} {:.2} ms pos={:?} {:?}",
                            suspects.len(),
                            t0.elapsed().as_secs_f64() * 1000.0,
                            error.position,
                            suspects.iter().map(|s| &s.text).collect::<Vec<_>>()
                        ),
                    ));
                }
                if let Some(text) = self.error_suspects_text(
                    &suspects,
                    self.sess.run_src_base,
                    start,
                    error.position,
                    stmt_len,
                ) {
                    let ed = self.sess.run_editor;
                    self.output_push(ed, crate::output::OutKind::Warn, &text);
                }
                suspects.first().and_then(|s| {
                    app::run::error_caret(self.sess.run_src_base, start, Some(s.start), stmt_len)
                })
            } else {
                None
            };
            let target = by_suspect.or(by_pos).or_else(|| {
                (line > 0).then(|| {
                    let buf = self.editors.cur().buf();
                    let l = (self.sess.run_line_base + line - 1)
                        .min(buf.line_count().saturating_sub(1));
                    buf.line_start(l)
                })
            });
            if let Some(ch) = target {
                let mut inv = Invalidations::default();
                self.ed_mut().select_range(ch, ch, &mut inv);
            }
        }
        self.run_toast
            .set_phase(self.sess.run_card, runtoast::Phase::Error(summary.clone()));
        // 오류가 나도 결과 영역은 기본 형태(빈 그리드)로 — 본문은 로그 창·상태줄·토스트(사용자 09-17).
        if let Some(g) = self.run_grid() {
            // 조건 바 실행(T-181 후속)의 오류면 결과를 비우지 않고 조건 상자 테두리를 빨갛게(토스트·카드와 함께 ·
            //   사용자 10-06 "오류가 나면 조건 바에 경고 표시").
            if g.cond_run_failed() {
                g.cond_server_error(&summary);
            } else {
                g.clear_result();
            }
        }
        // ★ 같은 오류를 두 번 보이지 않는다(사용자 09-19 "오류가 왜 2번 출력되나"): 실행 상태 카드(`run.toast`)가
        //   이미 분류된 오류 요약을 빨간 카드로 보여 주므로, 카드가 켜져 있으면 오류 토스트는 띄우지 않는다
        //   (카드를 끈 사용자에게만 토스트 · 로그 창에는 종전대로 한 줄).
        // ★ 오류 → AI(app/ai_editor.rs): 문장·메시지·편집기 줄을 기억하고 설정대로 "AI에게 수정 요청" 알림 버튼.
        {
            let ed_line = self.sess.run_line_base + line.max(1);
            let msg = match &error.code {
                Some(c) if !error.message.contains(&c.to_string()) => {
                    format!("{c}: {}", error.message)
                }
                _ => error.message.clone(),
            };
            self.ai_note_error(&stmt, &msg, ed_line);
        }
        let card_shows = self.settings.flag("run.toast");
        if let Some(label) = toast::class_label(cls.class).filter(|_| !card_shows) {
            let title = match &cls.code {
                Some(c) => format!("{c} · {label}"),
                None => label.to_string(),
            };
            let body = cls
                .object
                .unwrap_or_else(|| error.message.lines().next().unwrap_or("").to_string());
            self.toasts.push(toast::ToastKind::Error, title, body);
            self.redraw();
        }
        self.sess.busy = false;
        // 실행 중 접속성 오류 확인 → 활성 서버 신호등 즉시 갱신(사용자 09-14).
        if probe::is_connection_error(error.code, &error.message) {
            if self.sess.id == self.primary_sess {
                let name = self.conn_win.active_name().to_string();
                self.conn_win.note_failure(&name);
            }
            if !self.sess.broken {
                self.sess.broken = true;
                self.sync_sess_ui();
            }
        }
        false
    }

    /// `drain_events`의 `RunEvent::Done` 가지(T-583 분해 · 동작 불변 · 12-27).
    pub(super) fn on_ev_done(
        &mut self,
        index: usize,
        rows_affected: Option<u64>,
        elapsed: Duration,
        delivery: String,
    ) {
        let secs = format!("{:.3}", elapsed.as_secs_f64());
        self.sess.status = match rows_affected {
            Some(n) => tf(Msg::StRowsAffected, &[&n.to_string(), &secs]),
            None => tf(Msg::StOk, &[&secs]),
        };
        let stmt = self
            .sess
            .last_run_items
            .get(index)
            .cloned()
            .unwrap_or_default();
        self.txlog
            .select_session(self.sess.id)
            .done(index, rows_affected, elapsed, &delivery);
        self.run_toast.set_phase(
            self.sess.run_card,
            runtoast::Phase::Done {
                rows: rows_affected,
                secs: elapsed.as_secs_f64(),
                stages: String::new(),
            },
        );
        self.tx_on_done(index, &stmt, rows_affected);
        self.meta_on_done(&stmt);
        self.meta_on_ok(&stmt);
    }

    /// `drain_events`의 `RunEvent::InputNeeded` 가지(T-583 분해 · 동작 불변 · 12-27).
    pub(super) fn on_ev_input_needed(&mut self, needs: Vec<nsql_script::InputNeed>) {
        // ★ AI 도구의 숨김 실행(11-12 협업 V1): 값 입력 창을 띄우면 사용자는 영문을 모르고 도구는 답 없이 멈춘다 →
        //   실행을 취소하고 **없는 변수 이름**을 오류로 돌려준다(어시스턴트가 set_var로 먼저 만들거나 사용자에게 묻는다).
        if self.ai.pending.as_ref().is_some_and(|p| p.silent) {
            let names: Vec<String> = needs.iter().map(|n| n.name.clone()).collect();
            self.sess.worker.input(worker::InputReply::Cancel);
            self.ai.impact_wait = None;
            if let Some(mut p) = self.ai.pending.take() {
                if let Some(r) = p.reply.take() {
                    let _ = r.send(crate::ai::ToolReply {
                        output: format!(
                            "not executed: these variables have no value yet: {} - set them first with set_var, or ask the user for the values",
                            names.join(", ")
                        ),
                        ok: false,
                    });
                }
            }
        } else if self.ai.auto_run.is_some() {
            // ★ 턴 끝 자동 표시(어시스턴트의 마지막 조회문 · 사용자 12-24): 사용자가 누른 실행이 아니므로 값 입력 창을
            //   띄우지 않는다 — 실행을 거두고 대화에 없는 변수 이름을 알린다(블록 ▦로 직접 실행하면 창이 뜬다).
            let names: Vec<String> = needs.iter().map(|n| n.name.clone()).collect();
            self.sess.worker.input(worker::InputReply::Cancel);
            self.ai.auto_run = None;
            self.ai.fmt_orig = None;
            self.ai_push(crate::ai::ChatMsg::new(
                crate::ai::Kind::Note,
                tf(
                    nsql_i18n::area::AiApprovalMsg::AutoShowVarsMissing.msg(),
                    &[&names.join(", ")],
                ),
            ));
        } else {
            self.sess.status = t(Msg::WinInputs).into();
            self.input_pending = Some((self.sess.id, needs));
        }
    }

    /// `drain_events`의 `RunEvent::Vars` 가지(T-583 분해 · 동작 불변 · 12-27).
    // T-583: 사건의 필드 일곱을 그대로 받는다(묶으면 순수 이동을 넘는다 · 선례 = `on_conn_page`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn on_ev_vars(
        &mut self,
        local: Vec<nsql_script::VarState>,
        shared: Vec<nsql_script::VarState>,
        global: Vec<nsql_script::VarState>,
        changed: Vec<String>,
        defines: Vec<(String, String, String)>,
        defines_shared: Vec<(String, String, String)>,
        defines_global: Vec<(String, String, String)>,
    ) {
        // 변수 표의 주인 탭(뷰 탭에서 시작한 실행 = 짝 편집기 탭 · 11-13 `vars_tab`).
        let ved = self.vars_tab(self.sess.run_editor);
        self.tab_defines.insert(ved, defines);
        self.sess.shared_macros = defines_shared;
        // 스크립트가 치환 변수 글로벌 층을 바꿨으면(`DEFINE x GLOBAL`) 원천 갱신 + 모든 세션 러너에 전파(T-153 후속 10-26).
        if defines_global != self.global_macros {
            self.global_macros = defines_global;
            self.global_macros_changed();
        }
        let line = vars_log_line(&changed, &local, &shared, &global);
        // 스크립트가 글로벌 층을 바꿨으면(`VAR x GLOBAL` · 대입) 단일 원천 갱신 + 저장 + 다른 세션에 전파.
        if global != self.global_vars {
            self.global_vars = global;
            self.global_vars_changed();
        }
        self.vars_changed = (
            ved,
            changed.iter().map(|n| n.to_ascii_uppercase()).collect(),
        );
        self.vars_win.redraw();
        self.vars_persist_save(ved, &local);
        // ★ 변수 표가 바뀌었으면 프로젝트 자동 저장 대상(사용자 11-12 "변수가 다음 실행 때 없어진다"): 무제 탭의 변수는
        //   프로젝트 파일에 담기는데(T-153 ③), 변경 감시(`project_change_gen`)가 변수를 보지 않아 변수만 바꾸면 저장되지
        //   않았다 — 앱이 정상 종료되지 않으면(강제 종료·재빌드 재시작) 사라졌다.
        if self.tab_vars.get(&ved) != Some(&local) {
            self.project_touch();
        }
        self.tab_vars.insert(ved, local);
        self.sess.shared_vars = shared;
        if !line.is_empty() {
            self.log_win.push(LogEntry::new(
                LogKind::Info,
                tf(Msg::LogVarsChanged, &[&line]),
            ));
        }
    }

    /// `drain_events`의 `RunEvent::Binds` 가지(T-583 분해 · 동작 불변 · 12-27).
    pub(super) fn on_ev_binds(&mut self, index: usize, binds: Vec<nsql_run::txlog::TxBind>) {
        self.sess.binds_index = Some(index);
        // 실행 직전의 바인드 매핑 → 그 문장 행(3계층 · docs/44 §9).
        self.txlog
            .select_session(self.sess.id)
            .set_binds(index, binds);
        self.txlog_win.redraw();
    }

    /// `drain_events`의 `RunEvent::ConnType` 가지(T-583 분해 · 동작 불변 · 12-27).
    pub(super) fn on_ev_conn_type(&mut self, v: String) {
        let env = if v == "none" {
            None
        } else {
            nsql_script::ConnEnv::from_name(&v)
        };
        self.set_session_env(env);
    }

    /// `drain_events`의 `RunEvent::DbChanged` 가지(T-583 분해 · 동작 불변 · 12-27).
    pub(super) fn on_ev_db_changed(&mut self, db: String) {
        // ★ 편집 키 캐시는 표 이름만으로 찾는다 — DB 가 실제로 바뀌면 비운다(옛 DB 의 `dbo.T` 키가 새 DB 의 `dbo.T` 에 쓰이지 않게 · 12-30).
        if !self
            .sess
            .current_db
            .as_deref()
            .is_some_and(|d| d.eq_ignore_ascii_case(&db))
        {
            self.sess.key_cache.clear();
        }
        self.sess.current_db = Some(db.clone());
        // ★ 탭이 기억(⑯): 이 탭에서 바꾼 값 = 돌아올 때 다시 맞춘다.
        self.tab_unit
            .insert((self.editors.active_id(), self.sess.id), db.clone());
        // Oracle `ALTER SESSION SET CURRENT_SCHEMA` · PG `SET search_path` = 현재 스키마가 바뀐 것(⑮).
        if matches!(
            self.sess.dialect,
            nsql_core::Dialect::Oracle | nsql_core::Dialect::Postgres
        ) {
            self.sess.cur_schema = Some(db.clone());
        }
        if let Some(spec) = self.sess.spec.clone() {
            let before = self.explorer.meta_epoch(Some(&spec));
            self.explorer.set_current_db(&spec, &db);
            // 메타 저장소가 통째로 바뀌었다(T-275 D3) — 열려 있는 완성 팝업의 후보는 옛 저장소의 객체 id 를 든다 → 닫는다.
            if self.explorer.meta_epoch(Some(&spec)) != before {
                self.intel.close();
                // Ctrl 링크의 후보 메뉴도 같다(T-275) — 고르면 옛 id 를 새 저장소에서 풀어 엉뚱한 객체로 간다.
                self.objlink_menu.close();
                self.objlinks.menu_link = None;
            }
        }
        self.sess_ui_dirty = true;
    }

    /// `drain_events`의 `RunEvent::Message` 가지(T-583 분해 · 동작 불변 · 12-27).
    pub(super) fn on_ev_message(&mut self, m: String) {
        if m == t(Msg::StCommitted) {
            self.tx_close(TxOutcome::Committed);
            self.sess.status = m;
        } else if m == t(Msg::StRolledBack) {
            self.tx_close(TxOutcome::RolledBack);
            self.sess.status = m;
        }
    }

    /// `drain_events`의 `RunEvent::Disconnected` · `ConnectionClosed` 가지(T-583 분해 · 동작 불변 · 12-27).
    pub(super) fn on_ev_disconnected(&mut self, lost_by_connect: bool) {
        // 접속이 끊겼다: 결과는 기본으로 **보기용으로 남긴다**(09-18 결정) — `mem.release_results_on_disconnect`를
        //   켜면 그 세션으로 받은 결과 그리드를 비워 메모리를 바로 돌려준다.
        if self.settings.flag("mem.release_results_on_disconnect") {
            self.grid.clear_result();
            for g in self.sleeping_grids_mut() {
                g.clear_result();
            }
        }
        self.mem_released();
        self.sess.status = t(Msg::StDisconnected).into();
        self.sess.connected = false;
        // (탐색기는 `sync_sess_ui`의 참조 수 맞춤이 처리한다 — 이 서버에 붙은 세션이 남아 있으면 유지.)
        self.tx_close(TxOutcome::Lost);
        // 공유 모드의 전용 세션이 스크립트 안의 DISCONNECT로 끊겼다 → 세션을 거두고 공유 세션으로 복귀(유휴 닫기는 제외).
        // ★ 사용자가 배지 메뉴 "No connection"으로 **명시적으로** 끊은 세션(`user_disconnected`)은 거두지 않는다 —
        //   공유로 되돌리면 사용자의 선택을 무시하는 것(09-19). 툴바 Disconnect(keep=false)는 종전대로 공유 복귀.
        // ★ `CONNECT`가 실패해 접속을 잃은 경우(`lost_by_connect`)는 **거두지 않는다**(사용자 09-21 "첫 번째에는 오류
        //   토스트가 안 뜬다"): 거두면 ① 이 세션의 실행 상태 카드·상태줄에 실릴 접속 오류가 세션과 함께 사라지고
        //   ② 탭이 공유 연결(다른 서버일 수 있다)로 조용히 돌아간다. 탭은 "연결 없음"인 전용 세션으로 남는다 —
        //   처음부터 접속에 실패한 전용 세션과 같은 모습이다.
        if sessions::reap_on_disconnect(
            self.sess.is_private(),
            self.sess.idle_closed,
            self.sess.user_disconnected,
            self.session_mode() == SessionMode::Shared,
            lost_by_connect,
        ) {
            self.sess.closing = true;
        }
    }
}
