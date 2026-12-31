//! App — 결과 그리드·결과 탭·페치·그리드 편집 적용(docs/43·87).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// 활성 편집기 탭의 결과 그리드 전부에서 "더 있음"을 내린다(세션이 바뀌어 이어 받기가 뜻을 잃을 때).
    pub(crate) fn freeze_tab_results(&mut self) {
        let tab = self.editors.active_id();
        self.freeze_results_of(tab);
    }

    pub(crate) fn freeze_results_of(&mut self, tab: u64) {
        if tab == self.panel_editor {
            self.grid.set_more(false);
            for t in &mut self.panel.tabs {
                t.grid.set_more(false);
            }
        } else if let Some(p) = self.panels.get_mut(&tab) {
            for t in &mut p.tabs {
                t.grid.set_more(false);
            }
        }
    }

    /// 그리드가 메뉴로 만든 복사 텍스트를 OS 클립보드로.
    pub(crate) fn after_grid_event(&mut self) {
        // 사건 없이 그림만 바뀐 것(hover 모드 깔때기 · 10-06) → 다시 그리기.
        if self.grid.take_dirty() {
            self.redraw();
        }
        // ★ 인라인 조건 입력란 Enter(사용자 10-06): 감싼 SQL을 **같은 탭**에서 다시 실행(실행 오류는 그대로 토스트) · 게이트가
        //   닫혀 있으면 상태줄만.
        // 그리드 안 글 상자(조건 바·값 목록 검색)의 우클릭 메뉴 = 복사·잘라내기·붙여넣기(10-06).
        if let Some(a) = self.grid.take_text_edit_ctx() {
            self.clip_action(a);
        }
        // ★ 부분 결과 + 필터 + `grid.filter_server = ask`(T-285): 묻기 카드 — [서버에서 조회] / [가져온 행만] · 그동안 가져온 행에는
        //   필터가 그대로 걸려 있다(막지 않는다) · 같은 카드는 하나만.
        if self.grid.take_filter_ask() {
            use nsql_i18n::area::GridFilterMsg as F;
            self.toasts.dismiss_action("grid.filter_ask_server");
            self.toasts.push_button(
                toast::ToastKind::Info,
                t(F::AskTitle.msg()).to_string(),
                t(F::AskBody.msg()).to_string(),
                t(F::BtnServer.msg()).to_string(),
                "grid.filter_ask_server",
            );
            self.toasts.set_button2_for_action(
                "grid.filter_ask_server",
                t(F::BtnLocal.msg()).to_string(),
                "grid.filter_ask_local",
            );
            self.redraw();
        }
        // ★ 값 목록의 서버 읽기(T-284): 그 탭의 세션으로 고유 값 질의 한 번 — 건수 세기와 같은 통제(문지기 · 곁가지 수 · 실행 카드).
        //   세션이 다른 작업 중이면 보내지 않고 팝업을 가져온 행 기준으로 되돌린다(상태줄 안내 = 문지기).
        if let Some((col, sql, max)) = self.grid.take_distinct_run() {
            // ★ 다른 DB 차단이면 "읽지 못했습니다" 오류로 돌리지 않는다 — 그 문구가 방금 쓴 차단 안내를 덮고(이유가 틀려 보임)
            //   상태줄이 바뀌어 누를 때마다 토스트가 되풀이됐다. 팝업만 가져온 행 기준으로 되돌린다.
            let other = self.requery_other_db("values");
            let pass = if other { None } else { self.gate_pass() };
            match pass {
                Some(pass) => {
                    self.wake_if_idle();
                    let key = self.grid_tab;
                    self.fetch_card_start(
                        key,
                        nsql_i18n::area::GridFilterMsg::CardValues.msg(),
                        &sql,
                    );
                    let pin = self.grid.run_pin();
                    self.sess.submit(
                        pass,
                        worker::Cmd::Distinct {
                            key,
                            col,
                            sql,
                            max,
                            pin,
                        },
                    );
                    self.sess.aux += 1;
                    self.sess.touch();
                    self.sync_gate();
                }
                None if other => self.grid.value_pick_mut().server_failed(),
                None => self
                    .grid
                    .distinct_done(col, Err(t(Msg::StRunning).to_string())),
            }
            self.redraw();
        }
        if let Some(sql) = self.grid.take_cond_run() {
            if self.gate_open() {
                self.log_win.push(LogEntry::new(LogKind::Info, sql.clone()));
                self.grid.set_source_sql(&sql);
                self.refresh_result();
            } else {
                self.sess.status = t(Msg::StGeRequeryBusy).into();
                self.redraw();
            }
        }
        // 값 목록의 서버 읽기 실패 = 필터 실패와 다른 문구(필터는 그대로 · 팝업은 직전 목록 유지 · T-284).
        if let Some(e) = self.grid.take_values_error() {
            self.sess.status = tf(nsql_i18n::area::GridFilterMsg::StValuesError.into(), &[&e]);
            self.log_win
                .push(LogEntry::new(LogKind::Error, self.sess.status.clone()));
            self.redraw();
        }
        if let Some(e) = self.grid.take_error() {
            self.sess.status = tf(Msg::StFilterError, &[&e]);
            self.log_win
                .push(LogEntry::new(LogKind::Error, self.sess.status.clone()));
        }
        if let Some(text) = self.grid.take_ai_attach() {
            self.ai_attach_grid(&text);
        }
        if let Some((text, n)) = self.grid.take_copy() {
            if clipboard::write_text(&text) {
                self.sess.status = tf(Msg::StCopied, &[&n.to_string()]);
            } else {
                self.sess.status = t(Msg::ErrClipboard).into();
            }
        }
        if let Some(kind) = self.grid.take_pending_sql() {
            self.begin_sql_copy(kind);
        }
        // 필터 메뉴 "필터로 서버 재조회"(T-181): 조회용 Query를 새 결과 탭으로(문지기 · 세션 바쁘면 보내지 않음).
        if let Some(sql) = self.grid.take_requery() {
            self.run_in_fresh_tab(sql);
        }
        // 셀 메뉴 "참조 행 보기"(T-180 ⑥): 외래 키 → 부모 테이블을 기본 키로 조회(새 결과 탭 · 문지기).
        if let Some((row, col)) = self.grid.take_follow() {
            self.follow_fk(row, &col);
        }
        // 열 머리 "객체 탐색기에서 보기"(T-180 ⑤): 출처 테이블 + 그 열 → 탐색기 찾기(편집기 링크·F4와 같은 길).
        if let Some(col) = self.grid.take_reveal() {
            if let Some(table) = self.grid.reveal_table() {
                self.reveal_table_member(&table, Some(col));
            }
        }
        // ★ 그리드 필터 "포함…"(T-181): 팔레트 입력 → `grid.filter:<열>` → `Grid::add_filter`.
        if let Some((col, op, initial)) = self.grid.take_filter_prompt() {
            let anchor = Some(self.grid.bounds);
            let placeholder = match op {
                crate::grid::FilterOp::StartsWith => Msg::PalFilterStarts,
                crate::grid::FilterOp::Gt | crate::grid::FilterOp::Ge => Msg::PalFilterGt,
                crate::grid::FilterOp::Lt | crate::grid::FilterOp::Le => Msg::PalFilterLt,
                crate::grid::FilterOp::Between => Msg::PalFilterBetween,
                crate::grid::FilterOp::Regex => Msg::PalFilterRegex,
                crate::grid::FilterOp::In => Msg::PalFilterIn,
                _ => Msg::PalFilterContains,
            };
            self.palette.open_prompt_at(
                &format!("grid.filter:{col}:{}", op.code()),
                t(placeholder),
                &initial,
                anchor,
            );
            self.ime_refresh();
            self.redraw();
        }
        // 결과 도구줄(docs/43 §4-2): 추가/전체/건수 · 새로고침 · SQL 보기.
        if let Some(req) = self.grid.take_fetch_request() {
            self.send_fetch(req);
        }
        if self.grid.take_cancel_request() {
            self.sess.worker.cancel_fetch();
            // ★ T-8 GUI 2차: 내보내기 중이면 ■ = 내보내기 취소(배치 경계에서 멈춤).
            if let Some(c) = &self.export_cancel {
                c.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.sess.status = t(Msg::StFetchCancelling).into();
        }
        // ★ D-448(사용자 11-04): 하위 메뉴 라디오 → 설정 `export.source`(저장 + 모든 그리드 반영).
        if let Some(src) = self.grid.take_export_source_change() {
            let _ = self.settings.set("export.source", &src);
            let _ = self.settings.save();
            self.apply_setting("export.source");
        }
        if let Some(code) = self.grid.take_export_request() {
            let fetched = self.settings.get("export.source") == Some("fetched");
            if !fetched && self.grid.source_sql().trim().is_empty() {
                self.sess.status = t(Msg::StExportNoSql).into();
            } else {
                self.export_pick_pending = Some(code);
            }
        }
        if self.grid.take_refresh() {
            self.refresh_result();
        }
        if let Some(kind) = self.grid.take_pending_view() {
            self.begin_view_sql(kind);
        }
        // ★ 그리드 편집(docs/87): 키 조회 · 적용 · 미리보기 · 상태.
        for req in self.grid.take_edit_requests() {
            match req {
                grid::EditRequest::Status(s) => {
                    self.sess.status = s;
                    self.redraw();
                }
                grid::EditRequest::Preview { title, text } => {
                    self.sqlprev_plain = Some((title, text));
                }
                grid::EditRequest::LocalVars => {
                    self.open_local_vars = true;
                    self.redraw();
                }
                grid::EditRequest::ViewCell(v) => {
                    self.sqlprev_value = Some(v);
                }
                grid::EditRequest::ClipboardPaste => {
                    if let Some(text) = clipboard::read_text() {
                        self.grid.live_paste(&text);
                    } else {
                        self.sess.status = t(Msg::ErrClipboard).into();
                    }
                    self.redraw();
                }
                grid::EditRequest::NeedKeys { table } => self.grid_edit_keys(table),
                grid::EditRequest::Requery { sql } => {
                    // ★ 숨은 열 주입 재조회(87 §13 · T-231): 출처 문장을 바꿔 같은 탭에서 다시 실행 — 게이트가 닫혀 있으면 주입 없이 판정.
                    if self.gate_open() {
                        self.log_win.push(LogEntry::new(LogKind::Info, sql.clone()));
                        self.grid.set_source_sql(&sql);
                        self.refresh_result();
                    } else {
                        // 🔧 보내지 못한 것은 실패가 아니다(09-28): 표식 없이 되돌려 버튼이 다시 켜지게.
                        self.grid.requery_aborted();
                    }
                }
                grid::EditRequest::Apply {
                    table,
                    stmts,
                    preview,
                    refetch,
                    refetch_batches,
                    pre,
                } => self.grid_edit_apply(&table, stmts, pre, &preview, refetch, refetch_batches),
            }
        }
    }

    /// 편집 열 명세 = 메타 저장소(카탈로그 컬럼 · 길이·NOT NULL·기본값 · 79 단일 원천)에서 즉시 — 없으면 결과 타입 이름만으로(그리드가 이미 넣음).
    fn grid_edit_specs(&mut self, table: &str) {
        let dialect = self.sess.dialect;
        let (schema, name) = nsql_io::split_table(dialect, table);
        let specs: Vec<nexa_ctl::gridedit::CellSpec> = {
            let (names, snap) = self.explorer.meta_view(self.sess.spec.as_ref());
            let Some(id) = snap.lookup(names, schema.as_deref(), &name) else {
                return;
            };
            match snap.columns(id) {
                nsql_run::meta::ColState::Loaded { cols, .. } => cols
                    .iter()
                    .map(|c| {
                        let ty = names.get(c.data_type);
                        let mut kind = nexa_ctl::gridedit::CellKind::from_type_name(ty);
                        if dialect == Dialect::Oracle && kind == nexa_ctl::gridedit::CellKind::Date
                        {
                            kind = nexa_ctl::gridedit::CellKind::DateTime; // Oracle DATE = 시각 포함
                        }
                        let mut sp =
                            nexa_ctl::gridedit::CellSpec::new(names.get(c.name).to_string(), kind);
                        sp.max_len = nexa_ctl::gridedit::CellSpec::max_len_from_type_name(ty);
                        sp.tz = nexa_ctl::gridedit::CellSpec::tz_from_type_name(ty);
                        sp.nullable = c.nullable.unwrap_or(true);
                        sp.default = c
                            .default
                            .map(|d| names.get(d).to_string())
                            .filter(|d| !d.trim().is_empty());
                        sp
                    })
                    .collect(),
                _ => return,
            }
        };
        self.grid.set_col_specs(&specs);
    }

    /// 편집 키(PK/UK): 키 캐시 → 없으면 `Cmd::Keys`(SQL 복사와 같은 길 · 41 D-66).
    fn grid_edit_keys(&mut self, table: String) {
        self.grid_edit_specs(&table);
        if let Some(info) = self.sess.key_cache.get(&table) {
            let info = info.clone();
            self.grid.set_keys(info.as_ref());
            return;
        }
        let pass = match self.sess.pass() {
            Some(p) if self.sess.edit_wait.is_none() => p,
            _ => {
                // 세션이 바쁘면(실행이 막 끝나는 중) 요청을 되돌려 두고 다음 깨어남에 다시(`about_to_wait`).
                self.grid.requeue_keys(table);
                return;
            }
        };
        let (schema, tname) = nsql_io::split_table(self.sess.dialect, &table);
        self.sess.edit_wait = Some(self.grid_tab);
        self.sess.aux += 1;
        self.sess.submit(
            pass,
            worker::Cmd::Keys {
                key: table,
                schema,
                table: tname,
            },
        );
    }

    /// ★ 재질의 차단(T-601 · 12-31 실서버 재현 3/3 · D-613 ①): 결과를 만든 DB 와 세션의 지금 DB 가 다르면 이어 받기 · 건수 · 값 목록 ·
    /// 내보내기를 **보내지 않는다** — 같은 SQL 을 지금 DB 로 다시 돌리면 다른 DB 의 같은 이름 표의 행이 그리드 · 파일에 들어간다
    /// (안내 없이 통째로 바뀌었다). 문장이 DB 를 적었는지는 가리지 않는다(읽기 한 번을 덜 하는 쪽이 안전).
    /// 알림은 같은 글이 이미 상태줄에 있으면 되풀이하지 않는다(스크롤이 이어 받기를 계속 청한다) — 내보내기는 사용자가 직접 누른
    /// 동작이라 늘 알린다(이어 받기가 먼저 막힌 뒤면 로그도 토스트도 없이 아무 일도 안 일어났다). true = 막았다.
    fn requery_other_db(&mut self, what: &str) -> bool {
        let Some(db) = self.grid.result_db().map(str::to_string) else {
            return false;
        };
        let sess_db = self
            .sess
            .current_db
            .as_deref()
            .or(self.sess.default_unit.as_deref());
        if !sessions::other_db(self.sess.dialect, &db, sess_db) {
            return false;
        }
        let msg = tf(
            nsql_i18n::area::ExplorerFilterMsg::StOtherDbResult.msg(),
            &[&db],
        );
        if self.sess.status != msg || what == "export" {
            self.log_win.push(LogEntry::new(
                LogKind::Error,
                format!("[otherdb] blocked requery-{what} db={db}"),
            ));
            self.toasts.push(toast::ToastKind::Warn, db, msg.clone());
            self.sess.status = msg;
            self.redraw();
        }
        true
    }

    /// ★ 이 그리드의 결과가 세션의 지금 DB 가 아닌 DB 에서 만들어졌는가(`sessions::grid_other_db` · SQL Server).
    fn grid_other_db(&self, table: &str) -> bool {
        let sess_db = self
            .sess
            .current_db
            .as_deref()
            .or(self.sess.default_unit.as_deref());
        sessions::grid_other_db(self.sess.dialect, table, self.grid.result_db(), sess_db)
    }

    /// 변경 적용 → 워커 `Cmd::Apply`(gate · 한 트랜잭션 · 결과는 `ConnOutcome::Applied`).
    fn grid_edit_apply(
        &mut self,
        table: &str,
        stmts: Vec<nsql_run::ApplyStmt>,
        pre: Vec<nsql_run::ApplyPre>,
        preview: &str,
        refetch: Vec<nsql_core::ExecRequest>,
        refetch_batches: Vec<(nsql_core::ExecRequest, usize)>,
    ) {
        // ★ 데이터 보호(61 §1-7 · D-613 ①): 결과를 만든 DB 와 세션의 지금 DB 가 다르면 **아무것도 보내지 않는다** —
        //   2부 이름으로 만든 UPDATE/DELETE 가 지금 DB 의 같은 이름 표에 닿는다. 변경 집합은 그대로 둔다(되돌아가서 다시 적용).
        if self.grid_other_db(table) {
            let db = self.grid.result_db().unwrap_or_default().to_string();
            self.other_db_blocked("grid-apply", table, &db, None);
            let msg = self.sess.status.clone();
            self.grid.apply_done(0, Some((0, msg)));
            return;
        }
        let Some(pass) = self.gate_pass() else {
            self.grid
                .apply_done(0, Some((0, t(Msg::StRunning).to_string())));
            return;
        };
        self.log_win.push(LogEntry::new(
            LogKind::Info,
            format!("{} {} · {}", t(Msg::MnGeApply), table, stmts.len()),
        ));
        self.log_win
            .push(LogEntry::new(LogKind::Send, preview.to_string()));
        self.sess.edit_apply = Some(self.grid_tab);
        self.sess.aux += 1;
        self.sess.status = t(Msg::StRunning).into();
        // 행 단위 재조회는 설정이 rows일 때만 보낸다(requery/local = 전체 재조회/그대로).
        let (refetch, refetch_batches) = if self.settings.get("grid.edit_refresh") == Some("rows") {
            (refetch, refetch_batches)
        } else {
            (Vec::new(), Vec::new())
        };
        self.sess.submit(
            pass,
            worker::Cmd::Apply {
                key: self.grid_tab,
                stmts,
                pre,
                refetch,
                refetch_batches,
            },
        );
        self.redraw();
    }

    /// ★ T-8 GUI 2차(10-31 · D-411): 결과 그리드 → 파일 **스트리밍** 내보내기 — 그리드에 있는 행이 아니라 **원본 질의를 다시 실행**해 배치마다
    ///   쓴다(수백만 행도 메모리 일정 · CLI와 같은 `Runner::export_stream` + `nsql_io::StreamWriter`) · 형식 = 확장자(csv · tsv/txt · json ·
    ///   jsonl/ndjson · sql = INSERT) · 세션 문지기(`gate_pass`) 통과 · 진행은 상태줄 · ■ = 취소 · 끝 = 토스트 + 로그.
    pub(crate) fn result_export_start(&mut self, path: &std::path::Path) {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let format = match ext.as_str() {
            "tsv" | "txt" => nsql_io::Format::Tsv,
            "json" => nsql_io::Format::Json,
            "jsonl" | "ndjson" => nsql_io::Format::JsonLines,
            // ★ T-8(11-01 215차): 표 이름 = 그리드가 원본 질의 `FROM`에서 추정한 이름(`guess_table` · 없으면 `T`) — CLI export와 같은 규칙.
            "sql" => nsql_io::Format::Insert {
                table: self.grid.source_table().unwrap_or_else(|| "T".into()),
            },
            // ★ D-432(11-01): 이진 형식 2(xlsx = Excel · parquet) — 라이선스 게이트 `export-xlsx` 한 곳(25 §13-3 · 기본 끔 D-145 · T-36).
            "xlsx" => nsql_io::Format::Xlsx,
            "parquet" => nsql_io::Format::Parquet,
            _ => nsql_io::Format::Csv,
        };
        if matches!(format, nsql_io::Format::Xlsx | nsql_io::Format::Parquet) {
            if !nsql_io::StreamWriter::supports(&format) {
                self.sess.status = tf(Msg::StExportFormatUnavailable, &[&format.name()]);
                self.redraw();
                return;
            }
            if !self.lic_gate(nsql_license::Feature::ExportXlsx) {
                return;
            }
        }
        // ★ D-448(사용자 11-04): 원천 "조회된 행만" = 그리드 스냅숏을 백그라운드 스레드가 쓴다(질의·세션 없음).
        if self.settings.get("export.source") == Some("fetched") {
            self.result_export_fetched(path, format);
            return;
        }
        let sql = self.grid.source_sql().trim().to_string();
        if sql.is_empty() {
            self.sess.status = t(Msg::StExportNoSql).into();
            self.redraw();
            return;
        }
        if self.requery_other_db("export") {
            return;
        }
        let Some(pass) = self.gate_pass() else {
            return;
        };
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.export_cancel = Some(cancel.clone());
        self.export_key += 1;
        self.sess.aux += 1;
        let shown = nexa_fs::path::display(path);
        self.sess.status = tf(Msg::StExportStarted, &[&shown]);
        self.log_win
            .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
        self.log_win.push(LogEntry::new(LogKind::Send, sql.clone()));
        let null = self
            .settings
            .get("grid.null_text")
            .unwrap_or("")
            .to_string();
        self.sess.submit(
            pass,
            worker::Cmd::ExportStream {
                key: self.export_key,
                sql,
                path: path.to_path_buf(),
                format,
                null,
                cancel,
                pin: self.grid.run_pin(),
            },
        );
        self.redraw();
    }

    /// ★ D-448 원천 "조회된 행만": 지금 보이는 뷰 스냅숏(`Grid::export_snapshot` · 복사 0) → 스레드 `result-export`가 청크로 쓴다 ·
    ///   진행 폴링 = `export_bg_poll`(한가할 때) · ■ = 같은 `export_cancel` 깃발(청크 경계) · 끝 = `result_export_done` 같은 길.
    pub(crate) fn result_export_fetched(
        &mut self,
        path: &std::path::Path,
        format: nsql_io::Format,
    ) {
        if self.export_bg.is_some() {
            self.sess.status = t(Msg::StRunning).into();
            self.redraw();
            return;
        }
        let Some((data, rows, cols)) = self.grid.export_snapshot() else {
            return;
        };
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let null = self
            .settings
            .get("grid.null_text")
            .unwrap_or("")
            .to_string();
        let shown = nexa_fs::path::display(path);
        let Some(job) = super::export::spawn_fetched_export(
            path.to_path_buf(),
            format,
            self.sess.dialect,
            null,
            data,
            rows,
            cols,
            cancel.clone(),
            self.wake_proxy.clone(),
        ) else {
            self.sess.status = tf(Msg::StExportFailed, &["thread"]);
            self.redraw();
            return;
        };
        self.export_cancel = Some(cancel);
        self.export_bg = Some(job);
        self.sess.status = tf(Msg::StExportStarted, &[&shown]);
        self.log_win
            .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
        self.redraw();
    }

    /// 백그라운드 내보내기 폴링(한가할 때 · `file_loads_poll` 옆).
    pub(crate) fn export_bg_poll(&mut self) {
        let Some(job) = self.export_bg.as_ref() else {
            return;
        };
        let got = match job.rx.try_recv() {
            Ok(r) => Some(r),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Some(Err("export thread ended".to_string()))
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        };
        if let Some(result) = got {
            let path = job.path.clone();
            self.export_bg = None;
            self.export_cancel = None;
            self.result_export_done(&path, result);
        }
    }

    /// 내보내기 끝(워커 `ConnOutcome::ExportDone` 또는 백그라운드 스레드): 성공 = 토스트 + 상태줄 + 로그 · 실패 = 오류 토스트 + 로그.
    pub(crate) fn result_export_done(
        &mut self,
        path: &std::path::Path,
        result: Result<(u64, f64), String>,
    ) {
        let shown = nexa_fs::path::display(path);
        match result {
            Ok((rows, secs)) => {
                let msg = tf(
                    Msg::StExportDone,
                    &[&rows.to_string(), &shown, &format!("{secs:.2}")],
                );
                self.log_win.push(LogEntry::new(LogKind::Info, msg.clone()));
                self.sess.status = msg.clone();
                self.toasts
                    .push(toast::ToastKind::Info, t(Msg::ToastExportTitle), msg);
            }
            Err(e) => {
                let msg = tf(Msg::StExportFailed, &[&e]);
                self.log_win.push(LogEntry::new(LogKind::Info, msg.clone()));
                self.sess.status = msg.clone();
                self.toasts
                    .push(toast::ToastKind::Error, t(Msg::ToastExportTitle), msg);
            }
        }
        self.redraw();
    }

    /// 값 보기 창의 "파일에서 넣기"(87 §5): 이진 열이거나 UTF-8이 아니면 바이트 · 아니면 글 — 그리드 셀 + 창 둘 다 갱신.
    pub(crate) fn cell_load_file(&mut self, path: &std::path::Path) {
        if !self.lic_gate(nsql_license::Feature::LobImage) {
            return;
        }
        let Some((row, col, binary)) = self.sqlprev_win.value_cell() else {
            return;
        };
        match self.cell_load_into(row, col, binary, path) {
            Ok((bytes, text, n)) => {
                self.sqlprev_win.replace_value(bytes, text);
                self.sess.status = tf(
                    Msg::StCellLoaded,
                    &[&path.to_string_lossy(), &n.to_string()],
                );
                self.sqlprev_win.set_note(self.sess.status.clone());
                self.after_grid_event();
            }
            Err(m) => self.sqlprev_win.set_note(m),
        }
        self.redraw();
    }

    /// 자체 시험 길: 표시 좌표의 셀에 파일을 넣는다(값 창 없이).
    pub(crate) fn cell_load_file_at(&mut self, di: usize, pos: usize, path: &std::path::Path) {
        let Some((row, col, binary)) = self.grid.cell_at_for_test(di, pos) else {
            return;
        };
        match self.cell_load_into(row, col, binary, path) {
            Ok((_, _, n)) => {
                self.sess.status = tf(
                    Msg::StCellLoaded,
                    &[&path.to_string_lossy(), &n.to_string()],
                );
            }
            Err(m) => self.sess.status = m,
        }
    }

    /// 파일 → 셀(공통): (이진, 글, 바이트 수).
    fn cell_load_into(
        &mut self,
        row: nexa_ctl::gridedit::RowRef,
        col: usize,
        binary: bool,
        path: &std::path::Path,
    ) -> Result<CellLoad, String> {
        let data = std::fs::read(path).map_err(|e| tf(Msg::ErrLogFile, &[&e.to_string()]))?;
        let n = data.len();
        let label = path
            .file_name()
            .map_or_else(|| "file".to_string(), |f| f.to_string_lossy().into_owned());
        if !binary {
            if let Ok(text) = String::from_utf8(data.clone()) {
                self.grid.set_cell_value(row, col, Some(text.clone()))?;
                return Ok((None, Some(text), n));
            }
        }
        self.grid.set_cell_bytes(row, col, data.clone(), &label)?;
        Ok((Some(data), None, n))
    }

    /// 연속 클릭 정책 → nexa-ctl 전역(편집기·셀 편집기·패널 상자 공통 · 사용자 09-26).
    pub(crate) fn apply_click_policy(&mut self) {
        let dbl =
            nexa_ctl::ClickAction::parse(self.settings.get("editor.dblclick").unwrap_or("word"))
                .unwrap_or(nexa_ctl::ClickAction::Word);
        let triple = nexa_ctl::ClickAction::parse(
            self.settings.get("editor.triple_click").unwrap_or("line"),
        )
        .unwrap_or(nexa_ctl::ClickAction::Line);
        nexa_ctl::set_click_policy(
            dbl,
            triple,
            self.settings.flag("editor.dblclick_underscore"),
        );
    }

    /// 편집 설정 → 전 그리드(docs/87 §8).
    /// 설정 `editor.quote_idents` = `always`인가(조건 바 열 이름 · SELECT 템플릿 스키마·테이블 = 한 값 · `identq`).
    pub(crate) fn quote_always(&self) -> bool {
        self.settings.get("editor.quote_idents") == Some("always")
    }

    pub(crate) fn apply_grid_edit_cfg(&mut self) {
        let cfg = grid::EditCfg {
            on: self.settings.flag("grid.edit"),
            empty_as_null: self.settings.get("grid.edit_empty") != Some("empty"),
            paste_max: self.settings.int("grid.paste_max_rows").max(1) as usize,
            hidden_keys: self.settings.flag("grid.edit_hidden_keys"),
            rowid: self.settings.flag("grid.edit_rowid"),
            all_cols: self.settings.flag("grid.edit_all_cols"),
            concurrency: match self.settings.get("grid.edit_concurrency") {
                Some("key_old") => gridedit_sql::Concurrency::KeyOld,
                Some("all_old") => gridedit_sql::Concurrency::AllOld,
                _ => gridedit_sql::Concurrency::Key,
            },
            key_check: self.settings.flag("grid.edit_key_check"),
            refetch_batch: self.settings.int("grid.edit_refetch_batch").clamp(1, 200) as usize,
        };
        self.all_grids().for_each(|g| g.set_edit_cfg(cfg.clone()));
        // ★ 조정값(T-66 · 비노출 설정 `grid.*`) — 모든 그리드(잠든 탭 포함)에 · 새 탭은 `fresh_like`가 복사한다.
        let tun = grid_tuning(&self.settings);
        self.all_grids().for_each(|g| g.set_tuning(tun));
        crate::results::set_menu_w(self.settings.int("grid.result_menu_w").max(1) as i32);
        // 정규식 필터 값 목록 상한(사용자 09-30 · `grid.filter_list_max`) — 같은 적용 길에 얹는다(시작 · grid 편집 키 변경).
        let list_max = self.settings.int("grid.filter_list_max").max(1) as usize;
        self.all_grids()
            .for_each(|g| g.set_filter_list_max(list_max));
        let pick_max = self.settings.int("grid.filter_pick_max").clamp(5, 200) as usize;
        self.all_grids()
            .for_each(|g| g.set_filter_pick_max(pick_max));
        let strip = self.settings.flag("grid.filter_strip");
        self.all_grids().for_each(|g| g.set_filter_strip(strip));
        // ★ 결과 필터 사용 여부 · 깔때기 표시 방법 · 값 목록 상한(T-181 후속 · 10-06).
        let enabled = self.settings.flag("grid.filter_enabled");
        self.all_grids().for_each(|g| g.set_filter_enabled(enabled));
        let funnel = self
            .settings
            .get("grid.filter_funnel")
            .unwrap_or("always")
            .to_string();
        self.all_grids().for_each(|g| g.set_filter_funnel(&funnel));
        // 필터 중 자동 페치(T-285 · D-257/258): 서버 승격 방식 · 채움 상한.
        let fsv = self
            .settings
            .get("grid.filter_server")
            .unwrap_or("auto")
            .to_string();
        self.all_grids().for_each(|g| g.set_filter_server(&fsv));
        let svmax = self
            .settings
            .int("grid.filter_server_values_max")
            .clamp(10, 100_000) as usize;
        self.all_grids()
            .for_each(|g| g.set_filter_server_values_max(svmax));
        let vbudget = self
            .settings
            .int("grid.filter_values_budget_ms")
            .clamp(1, 1000) as u64;
        self.all_grids()
            .for_each(|g| g.set_filter_values_budget_ms(vbudget));
        let fill = self.settings.int("grid.filter_fill_pages").clamp(0, 20) as usize;
        self.all_grids().for_each(|g| g.set_fill_pages(fill));
        // 열 머리 유형 아이콘(사용자 10-07 · 성능 향상 모드 = BOOST off).
        let ticons = self.settings.flag("grid.col_type_icons");
        self.all_grids().for_each(|g| g.set_type_icons(ticons));
        let kicons = self.settings.flag("grid.col_key_icons");
        self.all_grids().for_each(|g| g.set_key_icons(kicons));
        let popup_rows = self.settings.int("grid.filter_popup_rows").clamp(3, 40) as usize;
        self.all_grids()
            .for_each(|g| g.set_filter_popup_rows(popup_rows));
        let scope = self
            .settings
            .get("grid.filter_values_scope")
            .unwrap_or("others")
            .to_string();
        self.all_grids()
            .for_each(|g| g.set_filter_values_scope(&scope));
        let cond = self.settings.flag("grid.condition_bar");
        self.all_grids().for_each(|g| g.set_condition_bar(cond));
        let tpl = self.settings.flag("grid.cond_drop_template");
        self.all_grids().for_each(|g| g.set_cond_drop_template(tpl));
        // 열 이름 인용 정책(사용자 10-07 · DnD·조건 메뉴 공통) — SELECT 템플릿의 스키마·테이블도 같은 값(탐색기 칸 · 10-08).
        let qa = self.quote_always();
        self.all_grids().for_each(|g| g.set_cond_quote_always(qa));
        self.explorer.set_quote_always(qa);
        let lines = self.settings.int("grid.cond_max_lines").clamp(2, 12) as usize;
        self.all_grids().for_each(|g| g.set_cond_max_lines(lines));
        // 조건 바 완성 = 편집기 인텔리센스와 같은 기준(사용자 10-07).
        let pass = self.settings.flag("intel.key_passthrough");
        let min_chars = self.settings.int("intel.min_chars").clamp(1, 10) as usize;
        self.all_grids()
            .for_each(|g| g.set_cond_intel(pass, min_chars));
    }

    /// 캐럿을 다음/이전 문장(`;` 분리 · [`nsql_script::split_script`]) 시작으로(Alt+↓/↑ · 실행 뒤 자동 이동).
    pub(crate) fn goto_statement(&mut self, forward: bool) {
        let full = self.ed_mut().text();
        let caret = self.ed_mut().caret();
        let byte = full
            .char_indices()
            .nth(caret)
            .map_or(full.len(), |(b, _)| b);
        let items = nsql_script::split_script_in(&full, Some(self.sess.dialect));
        let cur = items
            .iter()
            .position(|it| it.span.start <= byte && byte <= it.span.end);
        let idx = if forward {
            match cur {
                Some(c) => Some(c + 1),
                None => items.iter().position(|it| it.span.start > byte),
            }
        } else {
            match cur {
                Some(c) => c.checked_sub(1),
                None => items.iter().rposition(|it| it.span.end < byte),
            }
        };
        let Some(it) = idx.and_then(|i| items.get(i)) else {
            return;
        };
        let ci = full[..it.span.start.min(full.len())].chars().count();
        let mut inv = Invalidations::default();
        self.ed_mut().select_range(ci, ci, &mut inv);
        self.redraw();
    }

    /// 결과 탭 id로 그리드 찾기 — 활성이면 `grid` · 아니면 잠든 것(활성 패널의 다른 탭 · 잠든 패널의 탭).
    pub(crate) fn grid_for(&mut self, key: u64) -> Option<&mut grid::Grid> {
        if key == self.grid_tab {
            return Some(&mut self.grid);
        }
        if let Some(t) = self.panel.tabs.iter_mut().find(|t| t.id == key) {
            return Some(&mut t.grid);
        }
        self.panels
            .values_mut()
            .flat_map(|p| p.tabs.iter_mut())
            .find(|t| t.id == key)
            .map(|t| &mut t.grid)
    }

    /// 잠든 그리드 전부(활성 패널의 비활성 탭 + 잠든 패널의 탭 · 활성 자리표시자 포함 — 빈 그리드라 무해).
    pub(crate) fn sleeping_grids(&self) -> impl Iterator<Item = &grid::Grid> {
        self.panel.tabs.iter().map(|t| &t.grid).chain(
            self.panels
                .values()
                .flat_map(|p| p.tabs.iter().map(|t| &t.grid)),
        )
    }

    pub(crate) fn sleeping_grids_mut(&mut self) -> impl Iterator<Item = &mut grid::Grid> {
        self.panel.tabs.iter_mut().map(|t| &mut t.grid).chain(
            self.panels
                .values_mut()
                .flat_map(|p| p.tabs.iter_mut().map(|t| &mut t.grid)),
        )
    }

    /// 설정 `grid.result_tabs`/`grid.result_tabbar_single` → 모든 패널. 끄면 활성 탭 외 전부 즉시 해제(D-73 "강제로 메모리 줄이기").
    pub(crate) fn apply_result_tab_opts(&mut self) {
        let enabled = self.settings.flag("grid.result_tabs");
        let always = self.settings.flag("grid.result_tabbar_single");
        let numbered = self.settings.get("grid.result_tab_title") != Some("table");
        self.panel.set_options(enabled, always);
        self.panel.set_numbered(numbered);
        for p in self.panels.values_mut() {
            p.set_options(enabled, always);
            p.set_numbered(numbered);
        }
        if !enabled {
            let keep = self.panel.active_id();
            self.panel.tabs.retain(|t| t.id == keep);
            self.panel.active = 0;
            for p in self.panels.values_mut() {
                let keep = p.active_id();
                p.tabs.retain(|t| t.id == keep);
                p.active = 0;
            }
        }
        self.panel.sync_bar();
        self.layout();
        self.redraw();
    }

    /// 결과 탭 전체의 행 바이트 합이 예산(`grid.memory_budget_mb`)을 넘는가(D-72).
    /// 활성 패널의 결과 탭 `i`를 활성으로(그리드 맞바꾸기 · D-71 "그리기는 활성 탭만").
    pub(crate) fn activate_result(&mut self, i: usize) {
        if i >= self.panel.tabs.len() || i == self.panel.active {
            return;
        }
        let a = self.panel.active;
        std::mem::swap(&mut self.grid, &mut self.panel.tabs[a].grid);
        self.panel.active = i;
        std::mem::swap(&mut self.grid, &mut self.panel.tabs[i].grid);
        self.grid_tab = self.panel.tabs[i].id;
        let b = self.panel.tabs[a].grid.outer_bounds();
        self.grid.set_bounds(b);
        self.panel.sync_bar();
        self.set_focus(Focus::Grid);
        // Output 탭을 보면 미읽음 배지를 거둔다(10-01).
        self.output_sync_badge();
    }

    /// 실행용 새 결과 탭(설정 `grid.result_tabs`일 때만) — 만들었으면 그 전 활성 탭 id.
    /// 조회 하나를 **새 결과 탭**으로 실행(SHOW VARIABLES · 참조 행 보기 · 필터 재조회가 같이 쓴다) — 문지기를 지난다.
    pub(crate) fn run_in_fresh_tab(&mut self, sql: String) {
        if self.sess.busy || !self.gate_open() {
            return;
        }
        let prev = self.fresh_result_tab_for_run();
        self.run_text(sql, 0, true);
        self.mark_fresh_run_tab(prev);
    }

    pub(crate) fn fresh_result_tab_for_run(&mut self) -> Option<u64> {
        if !self.settings.flag("grid.result_tabs") {
            return None;
        }
        let prev = self.panel.tabs.get(self.panel.active).map(|t| t.id);
        self.new_result_tab();
        prev
    }

    /// 실행이 실제로 시작됐으면 "새 탭으로 시작함"을 세션에 적는다(시작 못 했으면 = 막힘 · 곧바로 걷는다).
    pub(crate) fn mark_fresh_run_tab(&mut self, prev: Option<u64>) {
        let Some(prev) = prev else { return };
        if self.sess.run_tracking {
            self.sess.run_fresh_prev = Some(prev);
        } else {
            let fresh = self.panel.tabs.get(self.panel.active).map(|t| t.id);
            self.drop_fresh_result_tab(fresh, prev);
        }
    }

    /// ★ 결과 없이 끝난 실행의 새 결과 탭을 거두고 그 전 탭으로(사용자 09-28 "실행 오류면 결과 탭을 추가할 필요 없다").
    pub(crate) fn drop_fresh_result_tab(&mut self, fresh: Option<u64>, prev: u64) {
        if let Some(i) = fresh.and_then(|id| self.panel.index_of(id)) {
            self.close_result_tab(i);
        }
        if let Some(j) = self.panel.index_of(prev) {
            self.activate_result(j);
        }
    }

    /// ★ 실행 결과가 갈 탭(10-01 ㉘-b · 사용자 "2행 가져옴인데 결과 탭이 비어 있다"): 활성 탭이 Output이면 결과는 **가장 최근 결과 탭**
    ///   (없으면 새 결과 탭)으로 — 종전에는 `grid_tab`(= Output 자리표시 그리드)에 써서 아무 데도 보이지 않았다.
    pub(crate) fn run_target_tab(&mut self) -> u64 {
        if !self.panel.output_active() {
            return self.grid_tab;
        }
        // 최근 **뿌리** 결과 탭(딸린 탭은 부모가 되지 않는다 · 협업 V1 bin95 · 10-08).
        if let Some(id) = self.panel.latest_root_tab() {
            return id;
        }
        self.new_result_tab();
        self.grid_tab
    }

    /// 새 결과 탭(Ctrl+\ · D-71): 현재 설정을 물려받은 빈 그리드 · 상한을 넘으면 가장 오래된 비고정 탭 정리.
    pub(crate) fn new_result_tab(&mut self) {
        let a = self.panel.active;
        // 실제 그리드를 제자리에 돌려놓고 그 설정을 물려받는다.
        std::mem::swap(&mut self.grid, &mut self.panel.tabs[a].grid);
        let fresh = self.panel.tabs[a].grid.fresh_like();
        let id = self.next_result_id;
        self.next_result_id += 1;
        let tab = ResultTab {
            id,
            title: t(Msg::ResultTabDefault).to_string(),
            pinned: false,
            sys_pinned: false,
            named: false,
            sql: String::new(),
            grid: fresh,
            seq: id,
            child_of: None,
            is_output: false,
        };
        self.panel.push(tab);
        let max = self.cap(
            nsql_license::Feature::ResultTabs,
            self.settings.int("grid.result_tabs_max").clamp(1, 64) as usize,
            2,
        );
        if self.panel.tabs.len() > max && self.settings.flag("grid.result_tab_evict") {
            if let Some(v) = self.panel.evict_candidate() {
                let removed = self.panel.remove(v);
                if let Some(id) = removed.as_ref().map(|t| t.id) {
                    self.result_tabs_closed(&[id]);
                }
                let gone = removed.map(|t| t.title).unwrap_or_default();
                self.sess.status = tf(Msg::StResultTabEvicted, &[&gone]);
                self.log_win
                    .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
            }
        }
        let i = self.panel.index_of(id).unwrap_or(0);
        self.panel.active = i;
        std::mem::swap(&mut self.grid, &mut self.panel.tabs[i].grid);
        self.grid_tab = id;
        self.panel.sync_bar();
        if self.panel.take_bar_changed() {
            self.layout();
        }
    }

    /// `parent` 탭에 딸린 `ord`번째 결과 탭의 id — 있으면 재사용, 없으면 같은 패널 끝에 만든다(활성 탭은 바꾸지 않는다 ·
    /// 상한 `grid.result_tabs_max`를 넘으면 가장 오래된 비고정 탭을 걷는다). 패널을 못 찾으면 `parent`(덮어쓰기 = 종전).
    pub(crate) fn child_result_tab(&mut self, parent: u64, ord: u32) -> u64 {
        let max = self.cap(
            nsql_license::Feature::ResultTabs,
            self.settings.int("grid.result_tabs_max").clamp(1, 64) as usize,
            2,
        );
        let evict = self.settings.flag("grid.result_tab_evict");
        let Some(fresh) = self.grid_for(parent).map(|g| g.fresh_like()) else {
            return parent;
        };
        let in_active = self.panel.index_of(parent).is_some();
        let panel = if in_active {
            &mut self.panel
        } else {
            match self
                .panels
                .values_mut()
                .find(|p| p.index_of(parent).is_some())
            {
                Some(p) => p,
                None => return parent,
            }
        };
        if let Some(t) = panel
            .tabs
            .iter()
            .find(|t| t.child_of == Some((parent, ord)))
        {
            return t.id;
        }
        let id = self.next_result_id;
        self.next_result_id += 1;
        // 딸린 탭 = 부모 바로 뒤(Output 탭 앞 · 협업 V1 bin94 (b)).
        panel.insert_child(
            parent,
            ResultTab {
                id,
                title: t(Msg::ResultTabDefault).to_string(),
                pinned: false,
                sys_pinned: false,
                named: false,
                sql: String::new(),
                grid: fresh,
                seq: id,
                child_of: Some((parent, ord)),
                is_output: false,
            },
        );
        let mut evicted: Option<u64> = None;
        if panel.tabs.len() > max && evict {
            // 방금 만든 탭·부모·활성 탭은 걷지 않는다.
            let active = panel.active;
            let victim = panel
                .tabs
                .iter()
                .enumerate()
                // 미적용 편집이 있는 탭은 걷지 않는다(T-507).
                .filter(|(i, t)| {
                    !t.pinned
                        && *i != active
                        && t.id != id
                        && t.id != parent
                        && !t.grid.edit_dirty()
                })
                .min_by_key(|(_, t)| t.seq)
                .map(|(i, _)| i);
            if let Some(v) = victim {
                evicted = panel.remove(v).map(|t| t.id);
            }
        }
        panel.sync_bar();
        if in_active && self.panel.take_bar_changed() {
            self.layout();
        }
        // ★ T-93 ⓑ: 걷힌 탭이 서버 커서의 주인이면 닫는다(패널 빌림이 끝난 뒤).
        if let Some(gone) = evicted {
            self.result_tabs_closed(&[gone]);
        }
        id
    }

    /// 실행이 끝났다 — `parent`에 딸린 탭 가운데 이번 실행에서 쓰이지 않은 것(`ord >= used`)을 걷는다(고정·활성 탭은 둔다).
    pub(crate) fn prune_child_results(&mut self, parent: u64, used: u32) {
        let in_active = self.panel.index_of(parent).is_some();
        let panel = if in_active {
            &mut self.panel
        } else {
            match self
                .panels
                .values_mut()
                .find(|p| p.index_of(parent).is_some())
            {
                Some(p) => p,
                None => return,
            }
        };
        let active_id = panel.tabs.get(panel.active).map(|t| t.id);
        let gone: Vec<u64> = panel
            .tabs
            .iter()
            .filter(|t| {
                matches!(t.child_of, Some((p, o)) if p == parent && o >= used)
                    && !t.pinned
                    && Some(t.id) != active_id
            })
            .map(|t| t.id)
            .collect();
        if gone.is_empty() {
            return;
        }
        for id in &gone {
            if let Some(i) = panel.index_of(*id) {
                panel.remove(i);
            }
        }
        panel.sync_bar();
        if in_active && self.panel.take_bar_changed() {
            self.layout();
        }
        // ★ T-93 ⓑ: 걷힌 딸린 탭이 서버 커서의 주인이면 닫는다.
        self.result_tabs_closed(&gone);
        self.mem_released();
    }

    /// 결과 탭의 지금 제목.
    pub(crate) fn result_title(&self, key: u64) -> String {
        self.panel
            .tabs
            .iter()
            .chain(self.panels.values().flat_map(|p| p.tabs.iter()))
            .find(|t| t.id == key)
            .map(|t| t.title.clone())
            .unwrap_or_default()
    }

    /// 딸린 결과 탭의 제목(커서 변수 이름 · 같은 문장의 둘째 결과) — 규칙은 `ResultPanel::title_extra` 한 자리(번호 규칙이면
    /// 제안 이름 대신 `결과N` · 사용자 10-08) · 이름 붙였거나 고정한 탭은 그대로.
    pub(crate) fn title_result_as(&mut self, key: u64, title: &str) {
        let panel = if self.panel.index_of(key).is_some() {
            Some(&mut self.panel)
        } else {
            self.panels.values_mut().find(|p| p.index_of(key).is_some())
        };
        if let Some(p) = panel {
            if let Some(i) = p.index_of(key) {
                p.title_extra(i, title);
            }
            p.sync_bar();
        }
    }

    /// 결과가 도착한 탭의 제목(사용자가 이름 붙이거나 고정한 탭은 그대로).
    pub(crate) fn retitle_result(&mut self, key: u64) {
        let (base, sql) = match self.grid_for(key) {
            Some(g) => (
                results::title_from_sql(g.source_table().as_deref(), g.source_sql()),
                g.source_sql().to_string(),
            ),
            None => return,
        };
        let cur_editor = self.panel_editor;
        let panel = if self.panel.index_of(key).is_some() {
            Some(&mut self.panel)
        } else {
            self.panels.values_mut().find(|p| p.index_of(key).is_some())
        };
        let _ = cur_editor;
        if let Some(p) = panel {
            if let Some(i) = p.index_of(key) {
                // 이 결과를 만든 실행 쿼리를 탭에 보관한다(우클릭 ▸ 실행 쿼리 복사).
                p.tabs[i].sql.clone_from(&sql);
                if p.numbered() {
                    // 번호 규칙(`결과N` · 기본): 번호가 있으면 그대로 · 없으면 새 번호(이름 붙인·고정한 탭은 그대로).
                    p.ensure_numbered(i);
                } else if !p.tabs[i].named && !p.tabs[i].pinned {
                    let title = p.unique_title(&base, i);
                    p.tabs[i].title = title;
                }
            }
            p.sync_bar();
        }
    }

    /// 결과 탭 패널 동작(탭 바 클릭 · 우클릭 메뉴 · 단축키).
    pub(crate) fn panel_action(&mut self, a: ResultAction) {
        let n = self.panel.tabs.len();
        match a {
            ResultAction::Activate(i) => self.activate_result(i),
            ResultAction::Close(i) => {
                let ids: Vec<u64> = self.panel.tabs.get(i).map(|t| t.id).into_iter().collect();
                if self.rclose_ask(&ids, (0, i)) {
                    return;
                }
                self.close_result_tab(i);
            }
            ResultAction::CloseOthers(i) => {
                let keep_id = self.panel.tabs.get(i).map(|t| t.id);
                let ask: Vec<u64> = self
                    .panel
                    .tabs
                    .iter()
                    .filter(|t| Some(t.id) != keep_id && !t.pinned)
                    .map(|t| t.id)
                    .collect();
                if self.rclose_ask(&ask, (1, i)) {
                    return;
                }
                self.activate_result(i);
                let keep = self.grid_tab;
                let ids: Vec<u64> = self
                    .panel
                    .tabs
                    .iter()
                    .filter(|t| t.id != keep && !t.pinned)
                    .map(|t| t.id)
                    .collect();
                for id in ids {
                    if let Some(j) = self.panel.index_of(id) {
                        self.close_result_tab(j);
                    }
                }
            }
            ResultAction::CloseRight(i) => {
                let ask: Vec<u64> = self
                    .panel
                    .tabs
                    .iter()
                    .skip(i + 1)
                    .filter(|t| !t.pinned)
                    .map(|t| t.id)
                    .collect();
                if self.rclose_ask(&ask, (2, i)) {
                    return;
                }
                let ids: Vec<u64> = self
                    .panel
                    .tabs
                    .iter()
                    .skip(i + 1)
                    .filter(|t| !t.pinned)
                    .map(|t| t.id)
                    .collect();
                for id in ids {
                    if let Some(j) = self.panel.index_of(id) {
                        self.close_result_tab(j);
                    }
                }
            }
            ResultAction::TogglePin(i) => {
                if let Some(t) = self.panel.tabs.get_mut(i) {
                    // 자동 고정(Output) 탭의 첫 토글 = 사용자 고정으로(표식이 생긴다) · 그다음부터 보통 토글.
                    if t.sys_pinned {
                        t.sys_pinned = false;
                        t.pinned = true;
                    } else {
                        t.pinned = !t.pinned;
                    }
                }
            }
            ResultAction::CopySql(i) => {
                // 탭에 보관한 실행 쿼리(없으면 그 탭 그리드의 출처 문장)를 클립보드에.
                let sql = self
                    .panel
                    .tabs
                    .get(i)
                    .map(|t| t.sql.clone())
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        let id = self.panel.tabs.get(i)?.id;
                        self.grid_for(id).map(|g| g.source_sql().to_string())
                    })
                    .unwrap_or_default();
                // ★ T-255: `grid.copy_sql_format`이면 기본 포맷터로 정돈해 복사(실패하면 원문).
                let sql = if self.settings.flag("grid.copy_sql_format") && !sql.trim().is_empty() {
                    let engine = self.format_default_engine();
                    self.format_run(&engine, &sql, false).unwrap_or(sql)
                } else {
                    sql
                };
                if sql.trim().is_empty() {
                    self.sess.status = t(Msg::StResultNoSql).to_string();
                } else if clipboard::write_text(&sql) {
                    self.sess.status =
                        tf(Msg::StResultSqlCopied, &[&sql.lines().count().to_string()]);
                }
            }
            ResultAction::Rename(i) => {
                if let Some(tab) = self.panel.tabs.get(i) {
                    let (id, title) = (tab.id, tab.title.clone());
                    let anchor = self.panel.tab_rect(i);
                    self.palette.open_prompt_at(
                        &format!("result.rename:{id}"),
                        t(Msg::PhResultRename),
                        &title,
                        anchor,
                    );
                }
            }
            ResultAction::MoveFirst(i) if i < n => self.move_result_tab(i, 0),
            ResultAction::MoveLast(i) if i < n => self.move_result_tab(i, n - 1),
            ResultAction::Move { from, to } if from < n && to < n => self.move_result_tab(from, to),
            _ => {}
        }
        self.panel.sync_bar();
        if self.panel.take_bar_changed() {
            self.layout();
        }
        self.redraw();
    }

    fn move_result_tab(&mut self, from: usize, to: usize) {
        let active_id = self.grid_tab;
        let t = self.panel.tabs.remove(from);
        self.panel.tabs.insert(to, t);
        self.panel.active = self.panel.index_of(active_id).unwrap_or(0);
    }

    /// 그 결과 탭에 미적용 편집이 있는가 — 활성 탭의 그리드는 `self.grid`에 나와 있다(탭 자리에는 빈 그리드).
    fn result_tab_dirty(&self, id: u64) -> bool {
        if id == self.grid_tab {
            return self.grid.edit_dirty();
        }
        self.panel
            .tabs
            .iter()
            .find(|t| t.id == id)
            .is_some_and(|t| t.grid.edit_dirty())
    }

    /// 편집기 탭 `ed`에 딸린 결과 탭 가운데 미적용 편집이 있는 것의 수(T-507 · 활성 패널 = `self.panel` · 잠든 패널 = `panels`).
    pub(crate) fn editor_result_dirty(&self, ed: u64) -> usize {
        if ed == self.panel_editor {
            self.panel
                .tabs
                .iter()
                .filter(|t| self.result_tab_dirty(t.id))
                .count()
        } else {
            self.panels
                .get(&ed)
                .map_or(0, |p| p.tabs.iter().filter(|t| t.grid.edit_dirty()).count())
        }
    }

    /// ★ 닫으려는 결과 탭에 **미적용 편집**이 있으면 묻는다(사용자 11-21 · 종전에는 묻지 않고 닫혀 편집이 사라졌다) → `true` =
    ///   물었다(동작을 미뤄 두고 호출자는 그만둔다). 확인(`rclose.discard`)이면 같은 동작을 다시 태운다 · 편집기 탭 닫기 확인과
    ///   같은 부품(상태 팝업). `what` = (종류, 기준 탭 자리).
    fn rclose_ask(&mut self, ids: &[u64], what: (u8, usize)) -> bool {
        if std::mem::take(&mut self.rclose_ok) {
            return false;
        }
        let dirty = ids.iter().filter(|&&id| self.result_tab_dirty(id)).count();
        if dirty == 0 {
            return false;
        }
        use nexa_ctl::controls::ctxmenu::CtxItem;
        self.sess.status = tf(Msg::StResultCloseDirty, &[&dirty.to_string()]);
        let items = vec![
            CtxItem::item("rclose.discard", t(Msg::MnResultCloseDiscard)).with_danger(true),
            CtxItem::Separator,
            CtxItem::item("rclose.cancel", t(Msg::MnCloseCancel)),
        ];
        let r = self
            .panel
            .tab_rect(what.1)
            .map_or(self.status_tx_rect, |r| Rect::new(r.x, r.bottom(), 0, 0));
        self.rclose_pending = Some(what);
        self.open_status_popup(r, items);
        self.redraw();
        true
    }

    /// 확인 팝업의 답(`rclose.*`) — 버리기 = 미뤄 둔 닫기를 그대로 다시 · 그 밖(취소 · 바깥 클릭)은 아무것도 하지 않는다.
    pub(crate) fn rclose_pick(&mut self, id: &str) {
        let Some((kind, i)) = self.rclose_pending.take() else {
            return;
        };
        if id != "rclose.discard" {
            return;
        }
        self.rclose_ok = true;
        self.panel_action(match kind {
            0 => ResultAction::Close(i),
            1 => ResultAction::CloseOthers(i),
            _ => ResultAction::CloseRight(i),
        });
        self.rclose_ok = false;
    }

    /// 결과 탭 닫기 = rows·커서 즉시 해제(D-72). 활성 탭이면 이웃을 활성으로 · 마지막 하나면 빈 탭으로 교체.
    pub(crate) fn close_result_tab(&mut self, i: usize) {
        if i >= self.panel.tabs.len() {
            return;
        }
        let closed = self.panel.tabs[i].id;
        if i == self.panel.active {
            // 실제 그리드를 자리에 돌려놓은 뒤 제거 → 이웃 탭의 그리드를 꺼낸다.
            std::mem::swap(&mut self.grid, &mut self.panel.tabs[i].grid);
            let bounds = self.grid.outer_bounds();
            drop(self.panel.remove(i));
            if self.panel.tabs.is_empty() {
                let id = self.next_result_id;
                self.next_result_id += 1;
                let fresh = self.grid.fresh_like();
                self.panel.push(ResultTab {
                    id,
                    title: t(Msg::ResultTabDefault).to_string(),
                    pinned: false,
                    sys_pinned: false,
                    named: false,
                    sql: String::new(),
                    grid: fresh,
                    seq: id,
                    child_of: None,
                    is_output: false,
                });
                self.panel.active = 0;
            }
            let a = self.panel.active;
            std::mem::swap(&mut self.grid, &mut self.panel.tabs[a].grid);
            self.grid_tab = self.panel.tabs[a].id;
            self.grid.set_bounds(bounds);
        } else {
            drop(self.panel.remove(i));
            self.panel.active = self.panel.index_of(self.grid_tab).unwrap_or(0);
        }
        self.offset_warned.remove(&self.grid_tab);
        self.result_tabs_closed(&[closed]);
    }

    /// ★ T-93 ⓑ(docs/43 ③ · 사용자 11-21 "닫게 고친다"): 결과 탭들이 사라졌다 → 그 가운데 **서버 커서의 주인**이 있으면
    ///   그 세션에 커서 닫기를 보낸다(종전에는 다음 실행·커밋·해제 때까지 서버에 열려 있었다). 주인이 아닌 탭은 아무 일도
    ///   없다 — 세션의 커서는 하나뿐이라 다른 탭의 커서를 잘못 닫지 않는다. 세션이 바쁘면 표식만 달고 한가해질 때 보낸다
    ///   (새 실행이 먼저 오면 러너가 스스로 닫는다). 탭 닫기는 실행이 아니므로 `gate_pass`(상태줄 "실행 중")가 아니라 `pass`.
    pub(crate) fn result_tabs_closed(&mut self, ids: &[u64]) {
        for s in std::iter::once(&mut self.sess).chain(self.parked.iter_mut()) {
            let Some(owner) = s.cursor_owner else {
                continue;
            };
            if !ids.contains(&owner) {
                continue;
            }
            s.cursor_owner = None;
            if !s.connected {
                continue;
            }
            match s.pass() {
                Some(p) => s.submit(p, crate::worker::Cmd::CloseCursor),
                None => s.cursor_close_wait = true,
            }
        }
    }

    /// 미뤄 둔 커서 닫기(활성 세션) — 그사이 새 결과가 커서를 다시 잡았으면(`cursor_owner`) 닫지 않는다.
    pub(crate) fn cursor_close_flush(&mut self) {
        if !self.sess.cursor_close_wait {
            return;
        }
        let Some(p) = self.sess.pass() else {
            return;
        };
        self.sess.cursor_close_wait = false;
        if self.sess.connected && self.sess.cursor_owner.is_none() {
            self.sess.submit(p, crate::worker::Cmd::CloseCursor);
        }
    }

    /// 재질의 확인 토스트의 [계속](10-12 ④): 같은 요청을 **확인 없이** 다시 보낸다 — 평소 경로(요청 → 펌프 → `send_fetch` = 문지기·
    /// 예산·카드) 그대로 · 그 결과 탭이 더는 활성이 아니면 보내지 않는다(상태줄 안내).
    pub(crate) fn refetch_confirmed(&mut self, key: u64, offset: usize, limit: usize) {
        if self.grid_tab != key {
            self.sess.status = t(Msg::StRefetchTabGone).into();
            self.redraw();
            return;
        }
        self.refetch_force = true;
        if limit == 0 {
            self.grid.request_fetch_all_force();
        } else {
            self.grid.request_next(offset, limit);
        }
        self.redraw();
    }

    /// 추가 페치·전체 조회·건수를 워커에(같은 세션 · docs/43 §3-4 OFFSET 폴백).
    fn send_fetch(&mut self, req: grid::FetchReq) {
        // ★ 재질의 확인(10-12 ④): 설정이 켜져 있으면 워커가 엄격 교체 직전에 멈춰 묻는다 · 토스트 [계속]의 재전송 1회만 확인 없이.
        let confirm =
            self.settings.flag("grid.refetch_confirm") && !std::mem::take(&mut self.refetch_force);
        let sql = self.grid.source_sql().to_string();
        if sql.trim().is_empty() {
            self.grid.fetch_failed();
            return;
        }
        // ★ 통제(docs/52 §3): 이 탭의 세션이 다른 작업 중이면 추가 페치·전체 조회·건수도 보내지 않는다(요청 상태만 푼다 —
        //   풀린 뒤 스크롤·버튼으로 다시 요청된다). 워커는 순차라 보내도 안전하지만, 언제 끝날지 모르는 대기를 만들지 않는다.
        if self.requery_other_db("fetch") {
            self.grid.fetch_failed();
            return;
        }
        let Some(pass) = self.gate_pass() else {
            self.grid.fetch_failed();
            return;
        };
        self.wake_if_idle();
        let key = self.grid_tab;
        // 메모리 예산(D-72 · 09-17 탭별 독립): **이 탭**의 행이 예산을 넘으면 추가 페치만 거부(전체 조회는 교체라 허용).
        //   다른 탭의 크기는 보지 않는다 — 사용자 09-17 "탭은 서로 영향을 미치지 않아야".
        let budget = (self.settings.int("grid.memory_budget_mb").max(1) as u64) * 1024 * 1024;
        if matches!(req, grid::FetchReq::Next { .. }) && self.grid.approx_bytes() > budget {
            self.grid.fetch_failed();
            self.sess.status = tf(
                Msg::StBudgetExceeded,
                &[&self.settings.int("grid.memory_budget_mb").to_string()],
            );
            self.log_win
                .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
            self.redraw();
            return;
        }
        match req {
            grid::FetchReq::Next { offset, limit } => {
                // (`grid.offset_warn` 안내는 워커 결과가 실제로 OFFSET 재질의였을 때만 — `on_conn_page` · T-433 10-27.)
                self.sess.submit(
                    pass,
                    worker::Cmd::FetchPage {
                        key,
                        sql,
                        offset,
                        limit,
                        budget_bytes: 0,
                        strict: self.settings.get("grid.refetch_mode") != Some("offset"),
                        strict_all: self.settings.get("grid.refetch_mode") == Some("strict_all"),
                        confirm,
                        pin: self.grid.run_pin(),
                    },
                );
            }
            grid::FetchReq::All => {
                // 실행 Facade(docs/43 §11): 전체 조회는 길 수 있어 커서 경로여도 카드.
                self.fetch_card_start(key, Msg::CardFetchAll, &sql);
                // 전체 조회 = **나머지 이어 받기**(09-17 위치 유지): offset = 이미 든 행 수 · 예산 = 이 탭 예산에서 든 만큼을 뺀 나머지
                // (탭별 독립 · 다른 탭을 빼지 않는다 · 이미 넘었으면 1 = 첫 배치 뒤 예산 정지).
                let remain = budget.saturating_sub(self.grid.approx_bytes()).max(1);
                self.sess.submit(
                    pass,
                    worker::Cmd::FetchPage {
                        key,
                        sql,
                        offset: self.grid.row_count(),
                        limit: 0,
                        budget_bytes: remain,
                        strict: self.settings.get("grid.refetch_mode") != Some("offset"),
                        strict_all: self.settings.get("grid.refetch_mode") == Some("strict_all"),
                        confirm,
                        pin: self.grid.run_pin(),
                    },
                );
            }
            grid::FetchReq::Count => {
                // 건수 = 새 SQL(`SELECT COUNT(*) …`) → 카드.
                self.fetch_card_start(key, Msg::CardCount, &sql);
                let pin = self.grid.run_pin();
                self.sess.submit(pass, worker::Cmd::Count { key, sql, pin });
            }
        }
        self.sess.aux += 1;
        self.sess.touch();
        self.sync_gate();
        self.sess.status = t(Msg::StFetching).into();
        self.redraw();
    }

    /// ★ 페치/건수의 실행 상태 카드 시작(docs/43 §11 실행 Facade): 직접 실행과 같은 카드 · 결과(`Page`/`Count`)가 오면 끝난다.
    pub(crate) fn fetch_card_start(&mut self, key: u64, kind: Msg, sql: &str) {
        let text = format!("{} - {}", t(kind), nsql_run::txlog::one_line(sql, 200));
        self.sess.fetch_card = Some((key, Instant::now()));
        self.sess.run_card = self
            .run_toast
            .start(&text, nsql_log::now_local().stamp(), 1);
        self.run_toast
            .set_phase(self.sess.run_card, runtoast::Phase::Fetching);
    }

    /// 새로고침 — 같은 문장을 이 탭의 세그먼트 크기로 다시 실행.
    pub(crate) fn refresh_result(&mut self) {
        let src = self.grid.source_sql().to_string();
        if src.trim().is_empty() {
            return;
        }
        let Some(pass) = self.gate_pass() else {
            return;
        };
        self.wake_if_idle();
        self.sess.touch();
        self.sess.run_tab = self.grid_tab;
        self.sess.run_set_stmt = None;
        self.sess.run_children = 0;
        // 결과 새로고침은 **그 탭의 문장 하나**만 다시 돈다 → 딸린 결과 탭을 걷지 않는다(첫 결과 탭을 새로 고쳤다고
        // 다른 문장의 결과 탭이 닫히면 안 된다) · 변수 표는 지금 편집기 탭의 것.
        self.sess.run_tracking = false;
        self.sess.run_editor = self.editors.active_id();
        self.sess.busy = true;
        self.sess.status = t(Msg::StRunning).into();
        self.run_toast_start(&src);
        self.sess.last_run_items = split_items(&src, self.sess.dialect);
        // 실행 계획 = 래핑한 스크립트라 편집기 좌표와 무관(T-371 폴백 = 줄).
        self.sess.last_run_starts = Vec::new();
        self.sess.run_src_base = None;
        // 결과 새로고침의 문장은 그리드가 든 원문이다 — 문서 줄과 무관(T-542 · 오류가 나도 캐럿을 옮기지 않는다).
        self.sess.run_from_doc = false;
        let max_rows = self.grid.page_rows();
        self.sess.submit(
            pass,
            worker::Cmd::Run {
                src,
                preflight: None,
                max_rows,
                vars: self.run_vars(),
                defines: self.run_defines(),
                intrinsic: Some(self.run_intrinsic()),
                whole: false,
                hold: None,
                refresh_vars: false,
            },
        );
        self.live_start();
        self.redraw();
    }

    /// SQL 보기(결과 도구줄) — 키 규칙은 Copy SQL과 같다(docs/41 · 캐시 → 워커 1회).
    fn begin_view_sql(&mut self, kind: nsql_io::SqlKind) {
        if self.key_mode() == nsql_io::KeyMode::All {
            self.finish_view_sql(kind, None);
            return;
        }
        let Some(guess) = self.grid.source_table() else {
            self.finish_view_sql(kind, None);
            return;
        };
        if let Some(info) = self.sess.key_cache.get(&guess) {
            let info = info.clone();
            self.finish_view_sql(kind, info.as_ref());
            return;
        }
        let Some(pass) = self.gate_pass() else {
            return;
        };
        let (schema, table) = nsql_io::split_table(self.sess.dialect, &guess);
        self.sess.view_wait = Some(kind);
        self.sess.aux += 1;
        self.sess.submit(
            pass,
            worker::Cmd::Keys {
                key: guess,
                schema,
                table,
            },
        );
    }

    pub(crate) fn finish_view_sql(
        &mut self,
        kind: nsql_io::SqlKind,
        info: Option<&nsql_core::KeyInfo>,
    ) {
        let names = self.grid.all_col_names();
        let key = nsql_io::choose_key(self.key_mode(), info, &names);
        if key.needs_warning() && kind != nsql_io::SqlKind::Insert {
            let table = self.grid.source_table();
            let w = tf(
                Msg::SqlKeyWarnFirstN,
                &[
                    table.as_deref().unwrap_or("T"),
                    &key.cols.len().to_string(),
                    &key.cols.join(", "),
                ],
            );
            self.sess.status = w.clone();
            self.log_win.push(LogEntry::new(LogKind::Error, w));
        }
        self.grid.finish_view_sql(kind, &key);
        self.redraw();
    }

    /// ★ Copy SQL(docs/41): 키 = 설정(pk: 카탈로그 PK → 유니크 → 앞 3컬럼 + 경고 1회 · all: 전체 컬럼). 카탈로그는 워커에
    ///   1회 묻고(테이블당 캐시) 답이 오면 완성한다 — UI 스레드는 디스크·네트워크를 만지지 않는다.
    fn begin_sql_copy(&mut self, kind: nsql_io::SqlKind) {
        if self.key_mode() == nsql_io::KeyMode::All {
            self.finish_sql_copy(kind, None);
            return;
        }
        let Some(guess) = self.grid.source_table() else {
            self.finish_sql_copy(kind, None);
            return;
        };
        if let Some(info) = self.sess.key_cache.get(&guess) {
            let info = info.clone();
            self.finish_sql_copy(kind, info.as_ref());
            return;
        }
        let Some(pass) = self.gate_pass() else {
            return;
        };
        let (schema, table) = nsql_io::split_table(self.sess.dialect, &guess);
        self.sess.sql_wait = Some(kind);
        self.sess.aux += 1;
        self.sess.submit(
            pass,
            worker::Cmd::Keys {
                key: guess,
                schema,
                table,
            },
        );
    }

    /// 키 정보로 문장을 만들어 클립보드에 · 대체 키/테이블 미추정은 상태줄 + 로그에 1회 경고.
    pub(crate) fn finish_sql_copy(
        &mut self,
        kind: nsql_io::SqlKind,
        info: Option<&nsql_core::KeyInfo>,
    ) {
        let names = self.grid.selected_col_names();
        let key = nsql_io::choose_key(self.key_mode(), info, &names);
        let Some((text, n)) = self.grid.copy_sql(kind, &key) else {
            return;
        };
        if !clipboard::write_text(&text) {
            self.sess.status = t(Msg::ErrClipboard).into();
            return;
        }
        self.sess.status = tf(Msg::StCopied, &[&n.to_string()]);
        let table = self.grid.source_table();
        let mut warns: Vec<String> = Vec::new();
        if table.is_none() {
            warns.push(t(Msg::SqlKeyWarnNoTable).to_string());
        }
        if key.needs_warning() && kind != nsql_io::SqlKind::Insert {
            warns.push(tf(
                Msg::SqlKeyWarnFirstN,
                &[
                    table.as_deref().unwrap_or("T"),
                    &key.cols.len().to_string(),
                    &key.cols.join(", "),
                ],
            ));
        }
        for w in warns {
            self.sess.status = w.clone();
            self.log_win.push(LogEntry::new(LogKind::Error, w));
        }
        self.redraw();
    }

    /// 지금 세션(`self.sess`)의 결과 그리드 전부에 — 전용 세션 = 주인 탭의 패널 · 공유 세션 = 전용 탭이 아닌 패널 전부.
    fn for_sess_grids(&mut self, mut f: impl FnMut(&mut crate::grid::Grid)) {
        // 탭의 세션 = `sess_id_for_tab`(전용 주인 · 공유 묶음 `tab_bind` · 기본 공유) 한 자리 — 종전 "전용 탭이 아니면 전부"는
        //   공유 연결이 여럿일 때 다른 공유 세션의 탭까지 덮었다(10-15).
        let me = self.sess.id;
        let mut tabs: Vec<u64> = self.panels.keys().copied().collect();
        tabs.push(self.panel_editor);
        let mine: std::collections::HashSet<u64> = tabs
            .into_iter()
            .filter(|&t| self.sess_id_for_tab(t) == me)
            .collect();
        let mine = |tab: u64| mine.contains(&tab);
        if mine(self.panel_editor) {
            f(&mut self.grid);
            for t in &mut self.panel.tabs {
                f(&mut t.grid);
            }
        }
        for (tab, p) in &mut self.panels {
            if mine(*tab) {
                for t in &mut p.tabs {
                    f(&mut t.grid);
                }
            }
        }
    }

    /// 지금 세션의 결과 그리드에 방언을 알린다(접속 직후) — 유형은 게이트 하나로(`announce_env_change`).
    pub(crate) fn set_dialect_for_sess_grids(&mut self, dialect: Dialect) {
        self.for_sess_grids(|g| g.set_dialect(dialect));
        self.announce_env_change();
    }

    /// ★ 서버 유형 변경 게이트(사용자 10-15 "서버 타입 변경은 관련 기능 전체에 Announce"): 지금 세션의 유형(`spec.env`)이 바뀌는
    ///   **모든 진입점**(접속 `events.rs` · 세션 메뉴/팔레트·편집기 `CONNTYPE` = `set_session_env` · 프로필 편집 반영 `apply_profile_env`)은
    ///   이 함수를 지난다. 유형을 **캐시해 두는** 소비자는 여기서 갱신한다(지금 = 결과 그리드의 운영 읽기 전용 → `Grid::set_prod` 재판정) ·
    ///   그때그때 세션 값을 읽는 소비자(실행 확인 `run.rs` · 트랜잭션 보호 `tx.rs` · 삭제 백업 `drop.rs` · 상태줄 칩 `paint.rs` ·
    ///   세션 창·탐색기 헤더)는 `sess_ui_dirty` + 다시 그리기로 · 도구줄·메뉴 활성은 `sync_gate`. **새 소비자가 유형을 캐시하면 여기에 한 줄**
    ///   (61 §1-12 실행 통제 규칙의 "유형" 항).
    pub(crate) fn announce_env_change(&mut self) {
        let prod =
            self.sess.spec.as_ref().and_then(|sp| sp.env) == Some(nsql_script::ConnEnv::Prod);
        self.for_sess_grids(|g| g.set_prod(prod));
        self.sess_ui_dirty = true;
        self.sync_gate();
        self.redraw();
    }

    /// 행 포커스 배경 설정 → 전 그리드(사용자 09-22).
    pub(crate) fn apply_grid_row_focus(&mut self) {
        let on = self.settings.flag("grid.row_focus");
        let (c, a) = color_alpha_setting(&self.settings, "grid.row_focus_color");
        self.all_grids().for_each(|g| g.set_row_focus(on, c, a));
    }

    /// 활성 그리드 + 잠든 그리드 전부(설정 전파용).
    pub(crate) fn all_grids(&mut self) -> impl Iterator<Item = &mut grid::Grid> {
        let (grid, panel, panels) = (&mut self.grid, &mut self.panel, &mut self.panels);
        std::iter::once(grid)
            .chain(panel.tabs.iter_mut().map(|t| &mut t.grid))
            .chain(
                panels
                    .values_mut()
                    .flat_map(|p| p.tabs.iter_mut().map(|t| &mut t.grid)),
            )
    }

    pub(crate) fn run_grid(&mut self) -> Option<&mut grid::Grid> {
        let k = self.sess.run_tab;
        self.grid_for(k)
    }

    /// ★ 편집기 탭 ↔ 결과 패널 쌍 동기화(사용자 09-16 · T-93): 활성 편집기 탭이 바뀌었으면 그 탭의 패널을 꺼내 오고
    /// (없으면 설정만 물려받은 빈 탭 하나) 지금 패널은 잠재운다 · 닫힌 편집기 탭의 패널은 통째로 버린다(rows 즉시 해제).
    /// 페인트 직전과 이벤트 뒤에 부른다.
    pub(crate) fn sync_grid_tab(&mut self) {
        self.sync_tabs_menu();
        // 탭을 바꿨다 = 그 파일을 확인하고(오래 안 본 탭) 확인 띠를 그 탭의 것으로.
        let tab = self.editors.active_id();
        if tab != self.ext_last_tab {
            self.ext_last_tab = tab;
            // ★ 활성 탭이 바뀌었다 = 키 포커스를 새 탭 기준으로 다시 맞춘다(사용자 11-23): AI 분할 창의 키 포커스는 탭을 넘어
            //   따라가지 않고(새 탭에서는 편집기 본문이 받는다), 새 탭 글 상자의 포커스 여부도 앞 탭 것을 물려받지 않고
            //   `set_focus` 한 곳의 판정을 따른다.
            if self.ai.side_focus {
                self.ai.side_focus = false;
                if !self.ai_view_active() {
                    self.ai_view.set_focused(false);
                }
            }
            self.set_focus(self.focus);
            self.vars_win_context();
            self.ext_check(false);
            self.ext_banner_sync();
        }
        // 활성 탭의 세션도 같은 시점에 맞춘다(docs/52) — 표식 클릭·메뉴 선택도 여기서 거둔다.
        if let Some(i) = self.editors.take_badge_request() {
            self.open_badge_menu(i);
        }
        if let Some((tab, id)) = self.editors.take_badge_pick() {
            self.badge_pick(tab, &id);
        }
        // 탭 바 [+]로 만든 새 탭(메뉴 New와 같은 규칙).
        if self.editors.take_new_tab_created() {
            self.on_new_tab();
        }
        // ★ 순서(09-19): 거두기 → 활성 탭 세션 맞추기(새 탭을 공유 연결에 **묶는다**) → 표식·배지. 종전엔 표식을 먼저 맞춰
        //   새 탭이 아직 안 묶인 상태로 배지(함께 쓰는 탭 수)를 계산했고, 다음 탭 전환 때에야 숫자가 늘었다.
        self.reap_sessions();
        self.sync_sess();
        // 탭 목록(새 탭·닫기)이나 묶임이 바뀌었으면 표식·해제 버튼 배지를 바로 맞춘다 — 이벤트를 기다리지 않는다(바뀔 때만 · 페인트마다 아님).
        let ids = self.editors.tab_ids();
        if ids != self.badge_tabs || self.sess_ui_dirty {
            self.badge_tabs = ids;
            self.sess_ui_dirty = false;
            self.sync_sess_ui();
        }
        self.sync_gate();
        let cur = self.editors.active_id();
        if cur != self.panel_editor {
            let b = self.grid.outer_bounds();
            // 실제 그리드를 활성 자리에 돌려놓고 패널을 잠재운다.
            let a = self
                .panel
                .active
                .min(self.panel.tabs.len().saturating_sub(1));
            if let Some(slot) = self.panel.tabs.get_mut(a) {
                std::mem::swap(&mut self.grid, &mut slot.grid);
            }
            let enabled = self.settings.flag("grid.result_tabs");
            let always = self.settings.flag("grid.result_tabbar_single");
            let next = self.panels.remove(&cur).unwrap_or_else(|| {
                let id = self.next_result_id;
                self.next_result_id += 1;
                let fresh = self
                    .panel
                    .tabs
                    .get(a)
                    .map_or_else(grid::Grid::default, |t| t.grid.fresh_like());
                ResultPanel::new(
                    ResultTab {
                        id,
                        title: t(Msg::ResultTabDefault).to_string(),
                        pinned: false,
                        sys_pinned: false,
                        named: false,
                        sql: String::new(),
                        grid: fresh,
                        seq: id,
                        child_of: None,
                        is_output: false,
                    },
                    enabled,
                    always,
                )
            });
            let mut next = next;
            next.set_numbered(self.settings.get("grid.result_tab_title") != Some("table"));
            // 닫기 상자 표시 규칙도 새 결과 탭 바에(설정 `editor.tab_close_show` · 09-28).
            next.set_close_always(self.settings.get("editor.tab_close_show") != Some("hover"));
            let old = std::mem::replace(&mut self.panel, next);
            if self.panel_editor != 0 {
                self.panels.insert(self.panel_editor, old);
            }
            self.panel_editor = cur;
            // ★ 탭이 바뀌었다 → 세션 작업 단위를 이 탭의 것으로(⑯ · 조용히).
            self.apply_tab_unit();
            let a = self
                .panel
                .active
                .min(self.panel.tabs.len().saturating_sub(1));
            self.panel.active = a;
            std::mem::swap(&mut self.grid, &mut self.panel.tabs[a].grid);
            self.grid_tab = self.panel.tabs[a].id;
            self.grid.set_bounds(b);
            self.panel.sync_bar();
            self.layout();
        }
        let alive = self.editors.tab_ids();
        // ★ T-93 ⓑ: 편집기 탭이 닫혀 결과 패널이 통째로 사라진다 → 그 안의 결과 탭이 물던 커서를 닫는다.
        let gone: Vec<u64> = self
            .panels
            .iter()
            .filter(|(id, _)| !alive.contains(id))
            .flat_map(|(_, p)| p.tabs.iter().map(|t| t.id))
            .collect();
        self.panels.retain(|id, _| alive.contains(id));
        if !gone.is_empty() {
            self.result_tabs_closed(&gone);
        }
        self.tab_vars.retain(|id, _| alive.contains(id));
        self.object_tabs.retain(|id, _| alive.contains(id));
        // ★ T-276(11-22): 닫힌 탭의 작업 단위 기억도 걷는다(종전 = 세션이 끊길 때만 — 탭을 열고 닫는 동안 항목이 쌓였다).
        self.tab_unit.retain(|(tab, _), _| alive.contains(tab));
        self.diff_views_sync();
        self.tbledit_sync();
        if cur != self.output_last_editor {
            self.output_last_editor = cur;
            self.output_on_tab_switch();
        }
    }
}
