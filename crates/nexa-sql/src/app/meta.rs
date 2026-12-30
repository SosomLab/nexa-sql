//! App — 메타·객체 상세·탐색기 동작(docs/85·86).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// 문장에 스키마가 없을 때 쓸 그 세션의 기본 스키마(`?schema=` · SQL Server는 그 값이 DB라 제외 → 탐색기가 `dbo`로).
    /// ★ 폴백(11-07 · 협업 V1 T-283: 프로필 `schema`가 비면 비교·북마크·백업이 ".이름"으로 "object not found") = 프로필 → 세션이 알아낸
    ///   현재 스키마(`cur_schema` · 접속·`SET search_path`/`ALTER SESSION` 추적) → 방언 기본(PG `public` · Oracle = 접속 계정 대문자).
    pub(crate) fn meta_default_schema(&self) -> Option<String> {
        if self.sess.dialect == Dialect::Mssql {
            return None;
        }
        let spec = self.sess.spec.as_ref();
        spec.and_then(|s| s.schema.clone())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                self.sess
                    .cur_schema
                    .clone()
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| match self.sess.dialect {
                Dialect::Postgres => Some("public".to_string()),
                Dialect::Oracle => spec
                    .and_then(|s| s.user.clone())
                    .map(|u| u.trim_matches('"').to_ascii_uppercase()),
                _ => None,
            })
    }

    /// 성공한 문장이 DDL이면 대상을 모은다(docs/57 T1) — 반영은 실행이 끝난 뒤(또는 커밋 때) 한 번에.
    /// ★ 성공한 문장의 테이블이 탐색기 트리에 없으면 그 폴더를 다시 읽는다(T-138 · docs/57 T4의 성공 쪽 · 설정은 오류 쪽과 같은
    /// `meta.refresh_on_missing`). 큰 문장(64 KB 초과 = 대량 INSERT 스크립트 등)은 분석하지 않는다.
    pub(crate) fn meta_on_ok(&mut self, stmt: &str) {
        if stmt.len() > 64 * 1024 || !self.settings.flag("meta.refresh_on_missing") {
            return;
        }
        let tables = nsql_script::intel::statement_tables(stmt);
        if tables.is_empty() {
            return;
        }
        let schema = self.meta_default_schema();
        self.explorer
            .note_present(self.sess.spec.as_ref(), &tables, schema.as_deref());
    }

    pub(crate) fn meta_on_done(&mut self, stmt: &str) {
        let Some(t) = nsql_core::ddl_target(stmt, self.sess.dialect) else {
            return;
        };
        // ★ T-167 B6: 소스 북마크의 ObjectMissing/되살림 신호(탐색기 갱신 설정과 무관).
        self.bm_on_ddl(&t);
        if !self.settings.flag("meta.refresh_on_ddl") {
            return;
        }
        let wait = sessions::ddl_waits_for_commit(
            self.sess.dialect.ddl_transactional(),
            self.settings.flag("session.autocommit"),
            self.settings.flag("meta.refresh_on_commit"),
        );
        if wait {
            self.sess.ddl_wait.push(t);
        } else {
            self.sess.ddl_now.push(t);
        }
    }

    /// 모아 둔 DDL 대상을 탐색기에 반영 — 같은 (동작 종류·객체 종류·스키마)는 폴더가 같으므로 탐색기가 겹친 요청을 하나로 접는다.
    pub(crate) fn meta_flush(&mut self, targets: Vec<nsql_core::DdlTarget>) {
        if targets.is_empty() {
            return;
        }
        let schema = self.meta_default_schema();
        let mut sent = 0;
        for t in &targets {
            sent += self
                .explorer
                .apply_ddl(self.sess.spec.as_ref(), t, schema.as_deref());
        }
        dlog!(self, LogLayer::Load, LogLevel::Timing, {
            LogEntry::new(
                LogKind::Info,
                format!(
                    "explorer refresh after DDL: {} target(s) → {sent} folder request(s)",
                    targets.len()
                ),
            )
        });
        if sent > 0 {
            self.redraw();
        }
    }

    /// 유휴 워터마크(docs/57 T2): `meta.refresh_secs`마다 · 입력이 `meta.refresh_idle_ms` 동안 없고 실행 중인 세션이 없을 때만.
    pub(crate) fn meta_refresh_tick(&mut self, now: Instant) -> Option<Instant> {
        let secs = self.settings.int("meta.refresh_secs").max(0) as u64;
        if secs == 0 || !self.explorer.is_visible() {
            return None;
        }
        let next = *self
            .meta_refresh_next
            .get_or_insert(now + Duration::from_secs(secs));
        if now < next {
            return Some(next);
        }
        let idle = Duration::from_millis(self.settings.int("meta.refresh_idle_ms").max(0) as u64);
        let busy = self.all_sess().any(|s| s.busy);
        if busy || now.duration_since(self.blink_origin) < idle {
            // 바쁘면 조금 뒤에 다시 본다(주기를 통째로 미루지 않는다).
            let retry = now + idle.max(Duration::from_secs(5));
            self.meta_refresh_next = Some(retry);
            return Some(retry);
        }
        let all = self.settings.get("meta.refresh_scope") == Some("all");
        self.explorer.watermark_poll(all);
        let next = now + Duration::from_secs(secs);
        self.meta_refresh_next = Some(next);
        Some(next)
    }

    /// 탐색기가 부탁한 동작(우클릭 메뉴 · 더블클릭 — SQL 열기 · 이름 복사 · 서버 연결/해제 · 새 탭)을 **바로** 처리한다.
    /// ★ 종전에는 워커 응답을 걷는 `drain_events` 안에서만 걷어서, 메뉴로 고른 연결 해제·이름 복사가 **다음 워커 응답이 올 때까지**
    ///   실행되지 않았다(응답이 없으면 끝내 안 됨 · 사용자 09-21). 입력을 탐색기에 준 직후에도 부른다.
    /// ★ 객체 상세 패널(docs/86): 탐색기 선택이 바뀌었으면 대상을 바꾸고 객체면 상세를 청한다(`force` = 켜는 순간).
    /// ★ 활성 편집기 탭을 **객체 탭**으로 삼는다(09-30 · 11-06 공용화): 출처 기억(F5 = 한 단위 실행 · 스키마 불일치 경고) · 그 객체의
    /// 서버 세션에 묶기 · 북마크 문서 열쇠 · 세션 표시 동기. 탐색기 소스 열기 · DDL 미리보기 "편집기에서 열기" · 상세 패널 더블클릭이 같은 길.
    pub(crate) fn adopt_object_tab(&mut self, o: explorer::ObjectOrigin) {
        let tab = self.editors.active_id();
        if let Some(spec) = o.server.clone() {
            self.bind_tab_to_server(tab, &spec);
        }
        self.editors
            .set_doc_object(tab, super::bookmarks::object_doc_key(&o));
        self.object_tabs.insert(tab, o);
        self.sync_sess();
        self.sync_sess_ui();
        self.bm_after_source_open();
    }

    pub(crate) fn sync_detail_target(&mut self, force: bool) {
        if !self.objdetail.is_visible() {
            if std::env::var_os("NSQL_TRACE_META").is_some() {
                eprintln!(
                    "[detail] sync skipped: panel hidden (explorer_visible={} flag={})",
                    self.explorer.is_visible(),
                    self.settings.flag("explorer.details")
                );
            }
            return;
        }
        // ★ 11-09: 열쇠 앞에 보이는 칸의 서버 태그 — DEV·PRD에서 같은 `스키마.테이블`을 고르면 다른 대상(종전 = 같다고 보고 동기화를 건너뛰어
        //   PRD 칸 메타에 코멘트가 끝내 안 들어갔다 = hover 카드 "(no description)" · 패널엔 DEV 코멘트).
        let tag = self.explorer.shown_tag();
        self.objdetail.set_conn_tag(&tag);
        let t = self.explorer.selected_target();
        let key = t
            .as_ref()
            .map(|t| format!("{tag}|{}", explorer::DetailTarget::key(t)));
        if std::env::var_os("NSQL_TRACE_META").is_some() {
            eprintln!(
                "[detail] sync force={force} key={key:?} prev={:?} collapsed={}",
                self.detail_key,
                self.objdetail.is_collapsed()
            );
        }
        if !force && key == self.detail_key {
            return;
        }
        self.detail_key = key;
        // ★ 상세 캐시(86 §5 · 사용자 09-26): 이미 본 대상은 깜빡임 없이 즉시 · 새로 고침 범위/TTL 지난 것만 다시 읽어 교체.
        let cached = match &t {
            Some(explorer::DetailTarget::Object(_)) => t
                .as_ref()
                .map(explorer::DetailTarget::key)
                .and_then(|k| self.explorer.cached_details(&k)),
            _ => None,
        };
        match &t {
            Some(explorer::DetailTarget::Object(o)) => {
                // ★ 지연 로딩(사용자 09-28 · 61 §1-8): 접힌 한 줄 모드는 **설명(코멘트)만** 필요하다 → 상세는 청하지 않는다.
                //   펼치는 순간 `detail_actions`가 `sync_detail_target(true)`로 다시 와서 캐시가 있으면 즉시 배정 · 없으면 그때 읽는다.
                if !self.objdetail.is_collapsed() && cached.as_ref().is_none_or(|(_, stale)| *stale)
                {
                    self.explorer.request_details(o.clone(), None);
                }
                // 테이블 코멘트 = 메타(스키마 단위 워머)에 있으면 즉시 · 없으면 테이블 단위로 한 번(그 컬럼들도 즉시 · 86 §4~5).
                if o.kind.is_relation() {
                    self.feed_comments(o);
                }
            }
            // 컬럼 = 탐색기 값은 즉시 · 코멘트는 메타/캐시 · 모르면 한 번 읽는다(상세 왕복 없음).
            Some(explorer::DetailTarget::Column { owner, .. }) => {
                let o = owner.clone();
                self.feed_comments(&o);
            }
            _ => {}
        }
        let schema = match &t {
            Some(explorer::DetailTarget::Schema(s)) => Some(s.clone()),
            _ => None,
        };
        self.objdetail
            .set_edit_enabled(self.settings.flag("tbledit.enabled"));
        self.objdetail.set_target(t.clone());
        if let (Some(explorer::DetailTarget::Object(o)), Some((secs, _))) = (&t, cached) {
            self.objdetail.set_sections(o, None, Ok(secs));
        }
        if let Some(sc) = schema {
            let counts = self.explorer.schema_kind_counts(&sc);
            self.objdetail.set_schema_counts(counts);
        }
        self.redraw();
    }

    /// 코멘트를 패널에: 메타(스키마 워머)에 있으면 즉시 · 패널 캐시에 없으면 테이블 단위로 요청(86 §4~5).
    fn feed_comments(&mut self, o: &nsql_catalog::ObjectInfo) {
        let tag = self.explorer.shown_tag();
        self.objdetail.set_conn_tag(&tag);
        if self.objdetail.knows_comments(o) {
            return;
        }
        if let Some((tc, cols)) = self.explorer.comments_of(o) {
            self.objdetail.set_comments(&tag, o, tc, cols);
        } else {
            self.explorer.request_comments(o.clone());
        }
    }

    /// ★ 명령 `obj.info`(Shift+F4 · 팔레트 · T-179 ②): 객체 상세 패널의 지금 내용을 **읽기 전용 탭**으로 — 비교·복사·검색이
    /// 패널보다 편하다. 대상이 없으면 상태줄 안내 · 접혀 있으면 펼친 것과 같이 섹션을 청한 뒤가 아니라 **지금 글**을 연다(지연 로딩).
    pub(crate) fn open_info_tab(&mut self) {
        let Some((title, text)) = self.objdetail.info_tab_text() else {
            self.sess.status = t(Msg::StObjInfoNone).into();
            self.redraw();
            return;
        };
        // 뷰 탭(확장 상세와 같은 부류 · 열쇠 `objinfo:<이름>`) = 같은 객체는 한 탭 · 저장 대상 아님(미저장 점·닫기 물음 없음 · 09-30 규칙) ·
        // 프로젝트 복원 대상 아님(열쇠가 `ext:`가 아니면 복원하지 않는다 = 일시 정보).
        let key = format!("objinfo:{}", title.trim_start_matches('ℹ').trim());
        if !self.editors.open_view_tab(&key, &title) && !self.tab_room() {
            return;
        }
        let i = self.editors.active();
        if let Some(tb) = self.editors.tab_box_mut(i) {
            tb.set_read_only(false);
            tb.set_text(&text);
            tb.goto_line(1);
            tb.mark_saved();
        }
        self.editors.set_read_only(i, true);
        self.set_focus(Focus::Editor);
        self.redraw();
    }

    /// ★ 명령 `obj.rows`(팔레트 "데이터 200행 보기" · T-179 ① 마지막 조각): 상세 패널의 대상(테이블·뷰 · 컬럼이면 그 주인)을
    /// `SELECT *` 200행 틀(탐색기 더블클릭과 같은 글 · `select_template`)로 **바로 실행**해 새 결과 탭에 — 편집기 탭을 거치지 않는다.
    /// 객체 탭 출처의 DB(T-600): 객체가 제 DB 를 알면 그것 · 빈 글(= 연결의 현재 DB 의 객체)이면 그 서버 탐색기 칸의 현재 DB ·
    /// 그것도 없으면 빈 글. 만들 때와 견줄 때 **같은 규칙**으로 채워야 같은 객체가 달라 보이지 않는다.
    pub(crate) fn origin_db(&self, obj_db: &str, server: Option<&ConnectSpec>) -> String {
        if obj_db.is_empty() {
            self.explorer.current_db(server).unwrap_or_default()
        } else {
            obj_db.to_string()
        }
    }

    pub(crate) fn open_rows_tab(&mut self) {
        let (sql, label, db) = match self.objdetail.owner_object() {
            Some(o) if o.kind.is_relation() => (
                crate::identq::select_template(
                    self.sess.dialect,
                    &o.schema,
                    &o.name,
                    self.quote_always(),
                ),
                format!("{}.{}", o.schema, o.name),
                o.db.clone(),
            ),
            _ => {
                self.sess.status = t(Msg::StObjRowsNone).into();
                self.redraw();
                return;
            }
        };
        // ★ 다른 DB 의 객체면 막고 안내(T-599 · D-613 ①): 글에 DB 가 없어 지금 세션의 현재 DB 에서 같은 이름의 **다른 표**를 읽게 된다.
        //   실행은 활성 세션으로 가므로 서버 인자는 `None`(활성 세션의 DB 와 견준다).
        if self.other_db_blocked("rows", &label, &db, None) {
            return;
        }
        self.run_in_fresh_tab(sql);
    }

    /// ★ `obj.*` 명령(T-180 ④): 탐색기가 보이고 선택이 있으면 그 노드에 메뉴 동작을(`None` = 메뉴 자체를 연다) · 아니면 상태줄.
    /// 동작 뒤 탐색기가 남긴 요청(`ExplorerAction`)을 바로 거둔다(우클릭과 같은 흐름).
    pub(crate) fn obj_act(&mut self, menu_id: Option<&str>) {
        if !self.explorer.is_visible() {
            self.menu_action("view.explorer");
        }
        let ok = match menu_id {
            None => self.explorer.open_menu_selected(),
            Some(id) => self.explorer.act_selected(id),
        };
        if !ok {
            self.sess.status = t(Msg::StObjNoSelection).into();
        } else if menu_id.is_some() {
            self.explorer_actions();
        }
        self.redraw();
    }

    /// 객체 상세 패널의 동작(복사 · 축소/확장).
    pub(crate) fn detail_actions(&mut self) {
        for a in self.objdetail.take_actions() {
            match a {
                objdetail::DetailAction::Copy(s) => {
                    if !clipboard::write_text(&s) {
                        self.sess.status = t(Msg::ErrClipboard).into();
                    }
                    self.redraw();
                }
                objdetail::DetailAction::OpenInEditor(title, text) if self.tab_room() => {
                    // ★ T-267(11-06): 상세 패널 머리 더블클릭으로 연 소스 탭도 **객체 탭**(출처 · 그 서버 세션 · 저장 지점) — 종전엔 제목·글만
                    //   넣어 F5가 활성 세션의 일반 분할 실행이 되고 스키마 불일치 경고도 없었다. DDL 미리보기 "편집기에서 열기"와 같은 길.
                    let server = self.explorer.shown_key();
                    let origin = self.explorer.selected_target().and_then(|t| match t {
                        explorer::DetailTarget::Object(o) if o.kind.has_source() => {
                            Some(explorer::ObjectOrigin {
                                schema: o.schema.clone(),
                                name: o.name.clone(),
                                kind: o.kind,
                                db: self.origin_db(&o.db, server.as_ref()),
                                server,
                            })
                        }
                        _ => None,
                    });
                    self.editors.new_tab(Some(title));
                    self.editors.cur_mut().set_text(&text);
                    let cur = self.editors.active();
                    self.editors.mark_clean(cur);
                    self.editors.cur_mut().goto_line(1);
                    self.set_focus(Focus::Editor);
                    if let Some(o) = origin {
                        self.adopt_object_tab(o);
                    }
                    self.redraw();
                }
                objdetail::DetailAction::OpenInEditor(..) => {}
                // 머리 줄 [구조 편집] = 탐색기 메뉴의 같은 동작(선택 = 상세 대상 · 서버 칸도 그 길이 정한다).
                objdetail::DetailAction::EditStructure => {
                    // 상세 패널이 아는 테이블로 바로 연다 — 컬럼·하위 항목을 고른 상태에서도 그 테이블(탐색기 메뉴의 동작은
                    // 테이블 노드를 골랐을 때만 반응한다 · 11-29 판정).
                    let owner = self
                        .objdetail
                        .owner_object()
                        .filter(|o| super::tbledit::edit_entry(o.kind))
                        .map(|o| (o.kind, o.db.clone(), o.schema.clone(), o.name.clone()));
                    if let Some((kind, db, schema, name)) = owner {
                        let server = self.explorer.shown_key();
                        self.tbledit_open_kind(kind, &db, &schema, &name, server);
                    }
                }
                objdetail::DetailAction::Collapsed(on) => {
                    let _ = self
                        .settings
                        .set("explorer.details_collapsed", if on { "on" } else { "off" });
                    self.persist_settings();
                    self.layout();
                    // ★ 펼치는 순간에 상세를 채운다(지연 로딩 · 캐시가 있으면 즉시 배정 · 없으면 그때 조회 · 사용자 09-28).
                    if !on {
                        self.sync_detail_target(true);
                    }
                    self.redraw();
                }
            }
        }
    }

    /// ★ 객체 탐색기에서 보기 = **한 길**(10-16 사용자 "객체 찾기 창의 보기가 왼쪽 패널을 안 바꿈"): 탐색기 패널이 안 보이면(프로젝트·북마크 등이
    ///   보이는 중) `view.explorer`로 전환 → 찾기 → 성공이면 탐색기 포커스 + 동작 수거. 호출 = Ctrl 링크 메뉴 · 열 머리 · 탭 메뉴 · 객체 찾기 창.
    pub(crate) fn explorer_reveal_show(
        &mut self,
        spec: Option<&nsql_script::ConnectSpec>,
        t: crate::explorer::RevealTarget,
    ) -> bool {
        if !self.explorer.is_visible() {
            self.menu_action("view.explorer");
        }
        let ok = self.explorer.reveal(spec, t);
        if ok {
            self.set_focus(Focus::Explorer);
            self.explorer_actions();
        }
        self.redraw();
        ok
    }

    pub(crate) fn explorer_actions(&mut self) -> bool {
        // 새로 고침 범위 → 상세 패널 코멘트 캐시도 같은 범위로 버리고 보이는 대상은 다시 채운다(T-227 후속 · 사용자 09-26 "변경 요청 누락 없이").
        let inv = self.explorer.take_detail_invalidations();
        if !inv.is_empty() {
            let mut n = 0;
            for (sc, nm) in &inv {
                n += self.objdetail.forget_comments(sc.as_deref(), nm.as_deref());
            }
            if n > 0 {
                self.sync_detail_target(true);
            }
        }
        self.sync_detail_target(false);
        let mut changed = false;
        for a in self.explorer.take_actions() {
            changed = true;
            match a {
                ExplorerAction::OpenSql {
                    title,
                    text,
                    origin,
                    db,
                    server,
                    took_ms,
                    token,
                } => {
                    // ★ T-513: 표식이 달린 응답 = 히스토리가 건 요청의 답(서버 변경 확인 · 컴파일 뒤 `server` 시점) — 탭을 열지 않고
                    //   그 요청의 주인에게(표식으로 찾는다 · 객체 이름·시간으로 추측하지 않는다). 보통 열기(표식 0)는 절대 가로채지 않는다.
                    if token != 0 {
                        self.history_response(token, &text);
                        continue;
                    }
                    // ★ AI 도구 `object_source`(11-14): 분석용으로 읽은 소스 = 도구 답으로만(탭을 열지 않는다).
                    if self.ai_source_take(origin.as_ref(), &text) {
                        continue;
                    }
                    // ★ 미리보기 요청이 더 새 객체로 바뀌었으면(↑/↓ 연타 · 10-16) 앞서 요청한 객체의 소스는 **버린다** — 뜻이 없어진 응답으로
                    //   미리보기 탭을 덮어쓰지 않게(최신 의도만 수행).
                    let stale_preview = self.findobj_goto.as_ref().is_some_and(|(n, d, _, p)| {
                        *p && origin.as_ref().is_some_and(|o| {
                            !(o.name.eq_ignore_ascii_case(n) && o.db.eq_ignore_ascii_case(d))
                        })
                    });
                    if stale_preview {
                        // 조용히 버리지 않는다(사용자 10-16 "검색 중 미리보기가 열리지 않음" 추적용) — 어느 길에서 빠졌는지 로그 1줄.
                        self.log_win.push(LogEntry::new(
                            LogKind::Info,
                            format!(
                                "[source] dropped stale preview: {}",
                                origin.as_ref().map_or("?", |o| o.name.as_str())
                            ),
                        ));
                        continue;
                    }
                    // ★ 객체 찾기 창에서 연 소스(113 §5 · 10-16 "미리보기" 스위치): 깃발 = (이름 · 일치 줄 · 미리보기) · 이 객체 것만 소비.
                    let fo = self.findobj_goto.take().filter(|(name, db, _, _)| {
                        origin.as_ref().is_some_and(|o| {
                            o.name.eq_ignore_ascii_case(name) && o.db.eq_ignore_ascii_case(db)
                        })
                    });
                    let preview = fo.as_ref().is_some_and(|f| f.3);
                    let reused = if preview {
                        // 미리보기 = 살아 있는 미리보기 탭을 재사용(없으면 새 탭을 미리보기로).
                        self.editors.reuse_preview_tab(&title)
                    } else {
                        // 정식 열기 = 같은 객체가 미리보기 탭에 떠 있으면 그 탭을 **승격**(새 탭을 또 열지 않는다).
                        let same = self
                            .editors
                            .preview_id()
                            .and_then(|id| self.object_tabs.get(&id))
                            .zip(origin.as_ref())
                            .is_some_and(|(a, b)| {
                                a.name.eq_ignore_ascii_case(&b.name)
                                    && a.db.eq_ignore_ascii_case(&b.db)
                            });
                        if same {
                            let i = self.editors.reuse_preview_tab(&title);
                            self.editors.set_preview_id(None);
                            i
                        } else {
                            None
                        }
                    };
                    if reused.is_none() {
                        // ★ 탭 상한(무료판 5탭 게이트)은 **새 탭이 실제로 필요할 때만**(종전 = 암 가드라 미리보기 탭 **재사용**도 막혀
                        //   소스가 조용히 버려졌다 · 10-16) · 막히면 로그 1줄 + 깃발 정리(다음 요청이 같은 객체를 다시 열 수 있게).
                        if !self.tab_room() {
                            self.log_win.push(LogEntry::new(
                                LogKind::Info,
                                format!(
                                    "[source] dropped: tab limit ({})",
                                    origin.as_ref().map_or("?", |o| o.name.as_str())
                                ),
                            ));
                            continue;
                        }
                        self.editors.new_tab(Some(title));
                        if preview {
                            let id = self.editors.active_id();
                            self.editors.set_preview_id(Some(id));
                        }
                    }
                    // 본문 적재 시간 계측(사용자 10-16 로그 분석: 조회·처리는 100 ms 안 → 남는 후보 = 편집기 적재 · Debug 빌드 영향 분리).
                    let t_open = Instant::now();
                    self.editors.cur_mut().set_text(&text);
                    // ★ 연 본문 = 저장 지점(`mark_clean` · 사용자 10-16): 수정 전엔 × · 편집하면 ●(미리보기면 승격) · 원복하면 다시 ×.
                    //   (종전 = 미리보기만 `mark_saved` → 정식 소스 탭은 늘 ●로 보였다.)
                    let cur = self.editors.active();
                    self.editors.mark_clean(cur);
                    // 캐럿 = 문서 처음(BOF · 사용자 09-26 "Open source 뒤 EOF가 아니라 BOF").
                    self.editors.cur_mut().goto_line(1);
                    if let Some((_, _, line, _)) = fo {
                        if line > 0 {
                            self.editors.cur_mut().goto_line(line as usize);
                        }
                    }
                    // 상태줄 "소스 읽는 중…"을 도착 때 바꾼다(종전 = 지워지지 않아 아직 읽는 중처럼 보임 · 사용자 캡처 10-16) — 괄호 안은
                    //   **서버 왕복**(협업 10-16 "open 0 ms를 왕복으로 읽을 수 있다") · 편집기 적재 ms는 로그에만.
                    let open_ms = t_open.elapsed().as_millis();
                    if let Some(o) = origin.as_ref() {
                        self.sess.status =
                            tf(Msg::StSourceOpened, &[&o.name, &took_ms.to_string()]);
                        self.log_win.push(LogEntry::new(
                            LogKind::Info,
                            format!("[source] tab {} · open {open_ms} ms", o.name),
                        ));
                    }
                    // 객체 찾기 미리보기 계측 사슬(사건 → 본문) — 새 객체 길.
                    self.findobj_trace_done("new object");
                    self.set_focus(Focus::Editor);
                    // ★ 객체 소스 탭(09-30): 출처를 기억하고(F5 = 한 단위 실행) 그 객체의 서버 세션에 묶는다 —
                    //   종전에는 활성 공유 세션(다른 서버일 수 있음)에 붙어 방언이 달라지면 분할이 어긋났다.
                    if let Some(o) = origin {
                        let tab = self.editors.active_id();
                        if let Some(spec) = o.server.clone() {
                            self.bind_tab_to_server(tab, &spec);
                        }
                        // ★ T-167 B5: 북마크 문서 열쇠(어느 서버의 어느 객체) + 대기 중인 북마크 이동.
                        self.editors
                            .set_doc_object(tab, super::bookmarks::object_doc_key(&o));
                        self.object_tabs.insert(tab, o);
                        self.sync_sess();
                        self.sync_sess_ui();
                        self.bm_after_source_open();
                        // ★ O-1(11-07 · 19 §3): 연 서버 원본 = `open` 시점(세션이 묶인 뒤 = 프로필 이름이 맞는 때).
                        if let Some(o) = self.object_tabs.get(&tab).cloned() {
                            self.history_object_store(&o, crate::history::Tag::Open, &text);
                        }
                    } else if let Some(spec) = server {
                        // SELECT 템플릿 탭도 그 표의 서버 세션에(활성 세션이 다른 서버 — 예: Oracle 탭에서 SQL Server 표 행 조회 · 사용자 10-08 캡처).
                        let tab = self.editors.active_id();
                        self.bind_tab_to_server(tab, &spec);
                        self.sync_sess();
                        self.sync_sess_ui();
                    }
                    // ★ 표가 속한 DB로 새 탭의 작업 단위를 바로(사용자 10-08): 접속 기본 DB(master)에 머물면 `SELECT TOP 200 * FROM [dbo].[T]`가
                    //   "개체 없음"으로 실패했다 → 탭별 작업 단위(⑯)에 심고 즉시 `USE`(툴바 전환과 같은 길 · 그 탭은 이후에도 그 DB를 기억).
                    if let Some(db) = db {
                        let tab = self.editors.active_id();
                        self.tab_unit.insert((tab, self.sess.id), db);
                        self.apply_tab_unit();
                    }
                }
                ExplorerAction::Status(s) => self.sess.status = s,
                ExplorerAction::Log(s) => self.log_win.push(LogEntry::new(LogKind::Info, s)),
                ExplorerAction::ServerInfo => self.sess_ui_dirty = true,
                // 상태줄은 놓치기 쉽다 → 경고 토스트도(예: 연결이 해제된 서버에서 새로 고침).
                ExplorerAction::Fail { title, body } => {
                    self.ai_source_fail(&body);
                    self.log_win
                        .push(LogEntry::new(LogKind::Error, format!("{title} - {body}")));
                    self.toasts
                        .push(toast::ToastKind::Error, title, body.clone());
                    self.sess.status = body;
                }
                // ★ 소스를 열려는 뜻(T-514 · D-510): 같은 서버·스키마·이름·종류의 탭이 이미 있으면 **그 탭으로 가기만** 한다
                //   (서버에 묻지 않고 본문도 건드리지 않는다 — 편집 중일 수 있다) · 없으면 요청을 탐색기로 되돌려 보낸다.
                //   종전 = 열 때마다 새 탭(답이 늦어 다시 더블클릭하면 같은 객체 탭이 2~3개 · 사용자 11-23).
                ExplorerAction::WantSource {
                    o,
                    kind,
                    title,
                    server,
                } => {
                    // ★ T-600: 같은 스키마 · 이름이라도 **다른 DB 의 객체**면 다른 탭(SQL Server · 두 DB 에 같은 이름).
                    let want_db = self.origin_db(&o.db, server.as_ref());
                    let open = self
                        .object_tabs
                        .iter()
                        .find(|(id, t)| {
                            t.kind == kind
                                && t.server == server
                                && t.db.eq_ignore_ascii_case(&want_db)
                                && t.name.eq_ignore_ascii_case(&o.name)
                                && t.schema.eq_ignore_ascii_case(&o.schema)
                                && self.editors.index_of_id(**id).is_some()
                        })
                        .map(|(id, _)| *id);
                    match open {
                        Some(id) => {
                            self.editors.switch_to_id(id);
                            self.set_focus(Focus::Editor);
                            self.redraw();
                        }
                        None => self
                            .explorer
                            .request_source(server.as_ref(), &o, kind, title),
                    }
                }
                // 표식이 달린 소스 요청이 실패로 끝났다(T-513) — 그 요청 기록만 지운다(0 = 보통 열기의 실패 · 할 일 없음).
                ExplorerAction::SourceError(token) => {
                    if token != 0 {
                        self.history_req_fail(token);
                    }
                }
                ExplorerAction::Health { alive, ep, reason } => {
                    self.health_changed(&ep, alive, &reason);
                }
                ExplorerAction::Notice(s) => {
                    self.toasts.push(
                        toast::ToastKind::Warn,
                        t(Msg::ExpNotConnected).to_string(),
                        s.clone(),
                    );
                    self.sess.status = s;
                }
                // ★ 필터 틀 "Include Description" 토글(10-15) = 설정 `explorer.search_desc`를 뒤집는다 → 변경 훅이 `set_index_cfg`로 되돌려 준다.
                ExplorerAction::ToggleDescSearch => {
                    let on = !self.settings.flag("explorer.search_desc");
                    let _ = self
                        .settings
                        .set("explorer.search_desc", if on { "on" } else { "off" });
                    let _ = self.apply_setting("explorer.search_desc");
                    self.redraw();
                }
                // 필터 틀 "보이는 서버만" 토글(T-209) = 설정 `explorer.filter_scope`를 all ↔ shown 으로 뒤집는다.
                ExplorerAction::ToggleFilterScope => {
                    let shown = self.settings.get("explorer.filter_scope") == Some("shown");
                    let _ = self
                        .settings
                        .set("explorer.filter_scope", if shown { "all" } else { "shown" });
                    self.persist_settings();
                    let _ = self.apply_setting("explorer.filter_scope");
                    self.redraw();
                }
                // (서버 제거는 `ExplorerSet::take_actions`가 안에서 처리한다.)
                ExplorerAction::RemoveServer => {}
                ExplorerAction::DisconnectServer(spec) => {
                    if let Some(spec) = spec {
                        self.disconnect_server(&spec);
                    }
                }
                ExplorerAction::ConnectServer(spec) => {
                    if let Some(spec) = spec {
                        self.connect_server(spec);
                    }
                }
                ExplorerAction::NewTabHere(spec) => {
                    if let Some(spec) = spec {
                        self.new_tab_on(&spec);
                    }
                }
                ExplorerAction::Copy(s) => {
                    if !clipboard::write_text(&s) {
                        self.sess.status = t(Msg::ErrClipboard).into();
                    }
                }
                ExplorerAction::Details { owner, col, r } => {
                    self.objdetail.set_sections(&owner, col.as_ref(), r);
                }
                ExplorerAction::Comments {
                    owner,
                    table,
                    cols,
                    server,
                } => {
                    // ★ 메타에도(10-21): hover 카드·완성 카드가 상세 패널과 같은 설명을 본다(종전 = 패널만) · 11-09 = **응답이 온 칸**에 쓰고
                    //   패널 캐시는 그 서버 태그로(보이는 칸이 다르면 저장만).
                    self.explorer.meta_set_object_comments(
                        server.as_ref(),
                        &owner,
                        table.as_deref(),
                        &cols,
                    );
                    let tag = crate::worker::server_tag(server.as_ref());
                    self.objdetail.set_comments(&tag, &owner, table, cols);
                }
                // 스키마 코멘트가 메타에 들어왔다 → 지금 대상이 그 스키마면 메타에서 채운다(패널 캐시 없을 때).
                ExplorerAction::CommentsLoaded { schema } => {
                    let owner = match self.explorer.selected_target() {
                        Some(explorer::DetailTarget::Object(o)) if o.schema == schema => Some(o),
                        Some(explorer::DetailTarget::Column { owner, .. })
                            if owner.schema == schema =>
                        {
                            Some(owner)
                        }
                        _ => None,
                    };
                    if let Some(o) = owner {
                        self.feed_comments(&o);
                    }
                }
                // Generate SQL 결과(83 §3) — 창은 `el`이 있는 자리에서 연다(이미 열려 있으면 바로 본문 교체).
                ExplorerAction::DropObject { owner, server } => {
                    self.drop_request(owner, server);
                    changed = true;
                }
                // ★ 테이블 구조 편집기(119 · 11-27).
                ExplorerAction::EditTable { owner, server } => {
                    self.tbledit_open_kind(
                        owner.kind,
                        &owner.db,
                        &owner.schema,
                        &owner.name,
                        server,
                    );
                    changed = true;
                }
                // ★ 다른 DB 의 폴더에서 연 "새 …"는 막는다(D-613 ① · CREATE 가 세션의 현재 DB 에 만들어지던 것 · 12-30).
                ExplorerAction::NewSequence { schema, db, server } => {
                    if !self.other_db_blocked(
                        "new-sequence",
                        "CREATE SEQUENCE",
                        &db,
                        server.as_ref(),
                    ) {
                        self.tbledit_new_seq(&schema, server);
                    }
                    changed = true;
                }
                ExplorerAction::NewTable { schema, db, server } => {
                    if !self.other_db_blocked("new-table", "CREATE TABLE", &db, server.as_ref()) {
                        self.tbledit_new(&schema, server);
                    }
                    changed = true;
                }
                ExplorerAction::TableEditData {
                    schema,
                    table,
                    r,
                    server,
                } => {
                    self.tbledit_data(&schema, &table, r, server.as_ref());
                    changed = true;
                }
                // DDL 결과가 삭제 백업용이면 미리보기 창 대신 백업 흐름으로(10-01) · 비교용이면 비교 탭으로(T-283).
                ExplorerAction::Preview { spec, r, server }
                    if self.drop_take_backup(&spec, &r, server.as_ref()) =>
                {
                    changed = true;
                }
                // ★ 객체 변경 전 백업(114 §7-2): 실행 앞에 청한 DDL이면 파일로 쓰고 다음 대상 또는 실행 재진입.
                ExplorerAction::Preview { spec, r, server }
                    if self.objbk_take(&spec, &r, server.as_ref()) =>
                {
                    changed = true;
                }
                ExplorerAction::Preview { spec, r, server }
                    if self.compare_take(&spec, &r, server.as_ref()) =>
                {
                    changed = true;
                }
                ExplorerAction::Preview { spec, r, server } => {
                    // ★ 사용자 기본 포맷터로 정리(`gen.format` · 문장류만 · 10-15).
                    let r = self.sqlprev_format(&spec, r);
                    if let Err(e) = &r {
                        self.sess.status = tf(Msg::StGenFailed, &[e]);
                    } else {
                        self.sess.status = spec.title();
                    }
                    if self.sqlprev_win.is_open() {
                        self.sqlprev_win.spec = Some(spec);
                        self.sqlprev_win.server = server;
                        self.sqlprev_win.set_result(r);
                    } else {
                        self.sqlprev_pending = Some((spec, r, server));
                    }
                    changed = true;
                }
                // ★ Import Data…(89 §3-3): 표 표기를 정하고 파일 창(열기) → 고르면 Import 창.
                ExplorerAction::Import { owner, server } => {
                    if !self.lic_gate(nsql_license::Feature::ImportGui) {
                        changed = true;
                        continue;
                    }
                    let dialect = server
                        .as_ref()
                        .and_then(|s| s.dialect)
                        .unwrap_or(self.sess.dialect);
                    let table = nsql_catalog::qualified(dialect, &owner.schema, &owner.name);
                    // ★ 다른 DB 의 표(D-613 ①): INSERT 가 세션의 현재 DB 의 같은 이름 표로 가던 것 — 창을 열기 전에 막는다.
                    if self.other_db_blocked("import", &table, &owner.db, server.as_ref()) {
                        changed = true;
                        continue;
                    }
                    self.import_ctx = Some(app::import::ImportCtx {
                        db: owner.db.clone(),
                        existing: Some(table),
                        schema: Some(owner.schema.clone()).filter(|s| !s.is_empty()),
                        name: Some(owner.name),
                        path: PathBuf::new(),
                        server,
                        dialect,
                        cols_wait: false,
                        created: false,
                    });
                    self.file_purpose = FilePurpose::Import;
                    self.open_file_dlg = Some(PickerMode::Open);
                    changed = true;
                }
                // ★ 127 §2-1 ②: 스키마 우클릭 ▸ Import Data(new table)… → 새 표.
                ExplorerAction::ImportNew { schema, server } => {
                    if !self.lic_gate(nsql_license::Feature::ImportGui) {
                        changed = true;
                        continue;
                    }
                    let dialect = server
                        .as_ref()
                        .and_then(|s| s.dialect)
                        .unwrap_or(self.sess.dialect);
                    if self.other_db_blocked("import-new", &schema, "", server.as_ref()) {
                        changed = true;
                        continue;
                    }
                    self.import_ctx = Some(app::import::ImportCtx {
                        db: String::new(),
                        existing: None,
                        schema: Some(schema).filter(|s| !s.is_empty()),
                        name: None,
                        path: PathBuf::new(),
                        server,
                        dialect,
                        cols_wait: false,
                        created: false,
                    });
                    self.file_purpose = FilePurpose::Import;
                    self.open_file_dlg = Some(PickerMode::Open);
                    changed = true;
                }
            }
        }
        changed
    }
}
