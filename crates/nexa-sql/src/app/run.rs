//! App — SQL 실행·설명 계획·입력 응답(docs/43).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// 실행할 스크립트를 보고 세션 배치를 정한다(§4). 반환 false = 실행하지 않는다(이미 처리했거나 거부).
    ///  - `CONNECT 대상`이 먼저 나오면: 이 탭의 전용 세션으로(없으면 만든다) — 스크립트 전체가 그 세션에서 돈다.
    ///  - `DISCONNECT`가 먼저 나오고 이 탭이 전용 세션이면: 그 세션을 닫는다(공유 모드 = 공유 세션 복귀 · 개별 모드 = 실행 불가 상태).
    ///    공유 세션 탭의 `DISCONNECT`는 종전대로 워커가 처리한다(공유 세션 해제).
    fn place_run(&mut self, src: &mut String) -> bool {
        let tab = self.editors.active_id();
        let intent = sessions::connect_intent(src);
        let plan = sessions::placement(
            intent.as_ref(),
            self.sess.is_private(),
            self.settings.flag("session.private_connect"),
            intent.is_some() && sessions::statements_before_connect(src),
        );
        match plan {
            sessions::Placement::Refuse => {
                // D-99: 새 전용 세션에는 아직 접속이 없다 — 앞 문장이 조용히 "not connected"로 실패하게 두지 않는다.
                self.sess.status = t(Msg::StSessConnectFirst).into();
                self.log_win
                    .push(LogEntry::new(LogKind::Error, self.sess.status.clone()));
                self.toasts.push(
                    toast::ToastKind::Error,
                    "CONNECT".to_string(),
                    self.sess.status.clone(),
                );
                self.redraw();
                false
            }
            sessions::Placement::NewPrivate | sessions::Placement::Retarget => {
                if plan == sessions::Placement::NewPrivate {
                    let Some(id) = self.new_private(tab) else {
                        self.redraw();
                        return false;
                    };
                    // 공유 세션의 결과는 새 세션에서 이어 받을 수 없다 → 이 탭의 옛 결과는 "더 있음"을 내린다.
                    self.freeze_tab_results();
                    self.sync_sess();
                    if self.sess.id != id {
                        return false;
                    }
                }
                if let Some(ConnectIntent::Connect(spec)) = intent {
                    // 전용 탭의 CONNECT가 **같은 서버·계정**이면(동일성 = `same_server`) 설정 `connect.reconnect_same`에 따라:
                    //   끔 = 기존 접속 유지(CONNECT 명령만 지우고 나머지 실행) · 켬 = 명시적 재접속(끊고 다시).
                    // ★ 프로필 이름(`CONNECT PLANDB`)은 저장소에서 **완성한 스펙으로 비교**한다 — 이름뿐인 스펙은 어떤 접속과도
                    //   같지 않아서 되풀이할 때마다 다시 접속했다(사용자 09-21). 세션의 스펙은 접속 뒤 이미 완성본이다(`explorer_attach`).
                    let target = sessions::bare_profile_name(&spec)
                        .and_then(|n| {
                            Vault::open_default()
                                .and_then(|v| v.resolve(n))
                                .ok()
                                .flatten()
                        })
                        .unwrap_or_else(|| (*spec).clone());
                    let same = plan == sessions::Placement::Retarget
                        && self.sess.connected
                        && !self.sess.broken
                        && self
                            .sess
                            .spec
                            .as_ref()
                            .is_some_and(|have| worker::same_server(have, &target));
                    //   ★ 단, **자격이 바뀐** CONNECT(`user:@host` · 다른 비밀번호)는 유지가 아니라 다시 접속이다(사용자 09-21).
                    let reconnect_setting = self.settings.flag("connect.reconnect_same");
                    let cred_changed = same && worker::credential_changed(&target, DEFAULT_DIALECT);
                    let keep = sessions::keep_same_session(same, reconnect_setting, cred_changed);
                    if keep {
                        *src = sessions::strip_first_connect(src);
                        self.log_win.push(LogEntry::new(
                            LogKind::Info,
                            tf(Msg::StSessSameKept, &[&self.sess.desc]),
                        ));
                    } else {
                        // ★ 왜 다시 접속하는지 한 줄(사용자 09-25 "이미 접속됐는데 다시 접속" 진단): 계정·서버 다름 / 자격 변경 /
                        //   설정 / 접속 안 됨.
                        let why = if !self.sess.connected || self.sess.broken {
                            Msg::RsnNotConnected
                        } else if !same {
                            Msg::RsnAccountDiffers
                        } else if cred_changed {
                            Msg::RsnCredChanged
                        } else {
                            Msg::RsnReconnectSetting
                        };
                        // ★ T-216(10-29 · D-208 권장안 = 모델 유지 + 안내): 살아 있는 전용 세션이 **다른** 서버·계정으로 바뀌면
                        //   "앞 연결 X를 닫고 Y로"를 명시(종전 한 줄은 새 대상만 보여 앞 연결이 왜 사라졌는지 알 수 없었다 · 54 §10-5).
                        let replacing = self.sess.connected
                            && !self.sess.broken
                            && !same
                            && !self.sess.desc.is_empty();
                        let line = if replacing {
                            tf(
                                Msg::StSessReplaced,
                                &[&self.sess.desc, &target.redacted(), t(why)],
                            )
                        } else {
                            tf(Msg::StSessRetarget, &[&target.redacted(), t(why)])
                        };
                        self.log_win.push(LogEntry::new(LogKind::Info, line));
                        self.sess.spec = Some(*spec);
                    }
                }
                self.sess.user_disconnected = false;
                self.sess.idle_closed = false;
                true
            }
            sessions::Placement::ClosePrivate => {
                // 스크립트의 `DISCONNECT`(139차 win): 경로를 먼저 표시해 로그가 "탭 표식 메뉴"가 아니라 "스크립트"로 남게.
                let private = self
                    .all_sess()
                    .find(|s| s.owner == Some(tab) && !s.closing)
                    .map(|s| s.id);
                if let Some(id) = private {
                    self.mark_disc(id, sessions::DiscPath::Script);
                }
                self.disconnect_private(tab);
                false
            }
            sessions::Placement::Run => {
                // 공유 연결이 여럿일 수 있다 → 탭은 **처음 실행한 연결에 묶인다**(활성 연결을 바꿔도 이 탭은 엉뚱한 서버로 가지 않는다).
                if !self.sess.is_private() && !self.tab_bind.contains_key(&tab) {
                    self.tab_bind.insert(tab, self.sess.id);
                    self.sess_ui_dirty = true;
                }
                // `session.private_connect = off`의 CONNECT = 이 세션이 대상을 바꾼다 → 탐색기·재접속이 새 대상을 알게.
                if let Some(ConnectIntent::Connect(spec)) = intent {
                    self.sess.spec = Some(*spec);
                    self.sess.profile.clear();
                    self.sess.env_temp = false;
                }
                true
            }
        }
    }

    pub(crate) fn run_sql(&mut self, all: bool) {
        if !self.gate_open() {
            return;
        }
        // 못 찾은 탭의 자리 탭 본문은 보여 주기만 한다(실행 대상 아님 · T-172 (C)).
        if self.missing_id_at(self.editors.active()).is_some() {
            return;
        }
        // 다중 커서/선택이면 "캐럿 문장"이 하나가 아니다 → 문장 실행은 막고 전체 실행(F5)만(사용자 09-17).
        if !all && self.editors.cur().has_multi() {
            self.sess.status = t(Msg::StMultiCaretRun).into();
            self.redraw();
            return;
        }
        // ★ 객체 소스 탭의 F5(09-30 · 사용자 "소스 열기 후 F5가 줄 단위로 돈다 → 객체 단위로"): 본문 전체를 **한 항목**으로
        //   (분할 없음 · `Runner::run_whole`) — 프로시저·함수·패키지·트리거·타입은 컴파일 한 번 · 뷰는 CREATE 한 번. 결과·컴파일
        //   메시지는 Output 탭으로.
        if all {
            let tab = self.editors.active_id();
            if let Some(o) = self.object_tabs.get(&tab).cloned() {
                let src = self.ed_mut().text();
                let (kind, name) = o.label();
                // ★ O-1(11-07 · 19 §3): 컴파일 직전 버퍼 = `compile` 시점(같은 내용이면 안 쓴다).
                self.history_object_store(&o, crate::history::Tag::Compile, &src);
                // ★ O-1 `server` 시점(11-10): 완료가 오류 없이 오면 서버 본을 다시 받아 히스토리에 넣는다(`events.rs` 완료 수신).
                self.sess.run_object = true;
                self.sess.run_had_rs = false;
                self.output_push(
                    tab,
                    crate::output::OutKind::Info,
                    &tf(Msg::OutRunObject, &[&kind, &name]),
                );
                // ★ 객체 스키마 ≠ 세션 현재 스키마(10-01 · T-267): 한정이 켜져 있으면 안내 · 꺼져 있으면 강한 경고(현재 스키마에 만들어진다).
                if let Some(cs) = self.sess.cur_schema.clone() {
                    if !cs.eq_ignore_ascii_case(&o.schema) {
                        let qualified = self.settings.flag("explorer.source_schema");
                        let msg = if qualified {
                            tf(Msg::OutSchemaMismatch, &[&o.schema, &cs])
                        } else {
                            tf(Msg::OutSchemaMismatchUnqualified, &[&o.schema, &cs])
                        };
                        self.output_push(tab, crate::output::OutKind::Warn, &msg);
                        self.toasts.push(
                            toast::ToastKind::Warn,
                            t(Msg::OutSchemaMismatchTitle).to_string(),
                            msg,
                        );
                    }
                }
                self.run_doc_hint = true;
                self.run_text_whole(src);
                self.run_doc_hint = false;
                // T-371: 객체 소스 탭 = 편집기 본문 전체가 한 단위(글자 0부터).
                self.sess.run_src_base = Some(0);
                if self.sess.busy {
                    self.sess.status = tf(Msg::StRunObject, &[&kind, &name]);
                }
                return;
            }
        }
        // Ctrl/⌘+Enter = 선택 영역 → 없으면 **캐럿 위치의 한 문장**(`;` 종결 · 사용자 09-14) → F5 = 전체.
        let mut line_base = 0usize;
        // T-371: `src`가 편집기 본문에서 시작하는 글자 인덱스(전체 = 0).
        let mut src_base = Some(0usize);
        let text = if all {
            None
        } else {
            // ★ 선택 판정은 **편집기 포커스와 무관**(사용자 10-13 "그리드 셀을 고른 뒤 Ctrl+Enter가 다른 문장을 실행"):
            //   `copy_selection()`은 클립보드 보호 때문에 포커스가 없으면 None이라 그리드 포커스에서는 선택이 무시되고
            //   캐럿(선택 끝 = 주석·빈 줄일 수 있음)의 문장이 돌았다 → 선택 구간을 직접 읽는다.
            //   구간은 `buf().slice_string`(글자 인덱스 · 본문 전체를 String으로 뜨지 않는다 · 61 §1 편집기 불변식 · 124차 리뷰).
            let sel = self.ed_mut().selection().and_then(|(a, b)| {
                let (a, b) = (a.min(b), a.max(b));
                let s = self.ed_mut().buf().slice_string(a, b);
                (!s.trim().is_empty()).then_some(s)
            });
            if sel.is_some() {
                // 선택 실행: 선택 시작 줄.
                if let Some((a, b)) = self.ed_mut().selection() {
                    line_base = self.ed_mut().buf().line_of(a.min(b));
                    src_base = Some(a.min(b));
                }
                sel
            } else {
                let full = self.ed_mut().text();
                let byte_pos = full
                    .char_indices()
                    .nth(self.ed_mut().caret())
                    .map_or(full.len(), |(b, _)| b);
                // ★ 원문 조각(`span`)을 넘긴다 — `it.text`는 정규화된 실행 텍스트라(홀로 선 `EXEC` 줄 + 본문 = `EXEC 본문`)
                //   다시 스크립트로 분할하면 다른 항목이 된다(mac 09-21: `EXEC` 블록 + `SELECT … INTO :V`가 현재 문 실행에서만
                //   Msg 102 · 선택 실행과 같은 길 = 원문 그대로).
                nsql_script::statement_at_in(&full, byte_pos, Some(self.sess.dialect)).map(|it| {
                    line_base = it.line.saturating_sub(1);
                    src_base = Some(full[..it.span.start].chars().count());
                    full[it.span].to_string()
                })
            }
        };
        let src = text.unwrap_or_else(|| self.ed_mut().text());
        self.run_doc_hint = true;
        self.run_text(src, line_base, all);
        self.run_doc_hint = false;
        // `run_text_in`이 `None`으로 되돌린 뒤 편집기 기준값을 적는다(디스크 실행 경로는 `None` 그대로).
        self.sess.run_src_base = src_base;
    }

    /// 본문 실행의 공통 경로 — 편집기 실행(`run_sql`)과 **디스크에서 바로 실행**(docs/59 §4 3단계 · 편집기에 싣지 않는다)이 같이 쓴다.
    /// ★ 실행이 서버에 보낼 세그먼트 크기 = **결과가 갈 결과 탭**의 그리드 값(탭마다 푸터 입력란 · 0 = 전체) · 탭이 없으면 활성 그리드.
    pub(crate) fn run_page_rows(&mut self, tab: u64) -> usize {
        let n = match self.grid_for(tab) {
            Some(g) => g.page_rows(),
            None => self.grid.page_rows(),
        };
        // ★ 증분 표시(사용자 10-09 · `grid.fetch_display = incremental` 기본): 행 수 0(전체)은 드라이버가 한 호출로 전부 읽는 대신
        //   **첫 세그먼트(`db.fetch_size`)만** 받아 바로 보이고, 나머지는 결과 도착 때 자동으로 이어 받는다(배치마다 append · ■/진행률/예산).
        if n == 0 && self.settings.get("grid.fetch_display") != Some("whole") {
            return self.settings.int("db.fetch_size").max(1) as usize;
        }
        n
    }

    pub(crate) fn run_text(&mut self, src: String, line_base: usize, all: bool) {
        self.run_text_in(src, line_base, all, false);
    }

    /// ★ 본문 전체를 한 항목으로(객체 소스 탭 F5 · 09-30).
    pub(crate) fn run_text_whole(&mut self, src: String) {
        self.run_text_in(src, 0, true, true);
    }

    pub(crate) fn run_text_in(
        &mut self,
        mut src: String,
        line_base: usize,
        all: bool,
        whole: bool,
    ) {
        // ★ 결과가 갈 패널은 **활성 편집기 탭**의 것이어야 한다 — 탭 전환(파일 열기) 뒤 첫 그리기 전에 실행이 오면(기동 명령 ·
        //   기동 직후 탐색기 paint 정지로 밀린 사건) 패널 동기화가 아직이라 결과가 **옛 탭의 패널**에 실려 화면은 "No Records"
        //   였다(10-05 · 협업 세션 자체 시험 13회 중 정지 ≥ 2.2 s면 전부). 동기화는 그리기마다 하는 것이라 여기서 한 번 더 해도 비용 0.
        self.sync_grid_tab();
        // ★ 세션 배치(docs/52 §4): `CONNECT`면 이 탭의 전용 세션으로 · 전용 탭의 `DISCONNECT`면 해제하고 끝.
        if !self.place_run(&mut src) {
            return;
        }
        // 문지기는 배치(전용 세션으로 옮김) **뒤** · 유휴 재접속(`busy`를 올린다) **앞**에서 — 실행은 그 접속 뒤에 줄 선다.
        let Some(pass) = self.gate_pass() else {
            return;
        };
        self.wake_if_idle();
        self.sess.touch();
        self.sess.run_line_base = line_base;
        self.sess.run_src_base = None;
        // T-542: 문서에서 온 실행인가 — `run_sql`이 부를 때만 선다(객체 백업으로 미뤄진 재진입은 그때의 값을 되살린다).
        self.sess.run_from_doc = self.run_doc_hint;
        let target = self.run_target_tab();
        // AI 도구의 숨김 실행(`PendingTool::silent`)은 보이는 그리드의 실행문 원문을 건드리지 않는다(새로고침·건수가 엉뚱한 문장을 쓰지 않게).
        let silent = self.ai.pending.as_ref().is_some_and(|p| p.silent);
        if !silent {
            if let Some(g) = self.grid_for(target) {
                g.set_source_sql(&src);
            }
        }
        self.sess.run_tab = target;
        self.sess.run_fresh_prev = None;
        self.sess.run_set_stmt = None;
        self.sess.run_children = 0;
        self.sess.run_tracking = true;
        self.sess.run_editor = self.editors.active_id();
        self.sess.run_had_rs = false;
        self.sess.run_had_err = false;
        if src.trim().is_empty() {
            self.sess.status = t(Msg::ErrNoSql).into();
            return;
        }
        // ★ 실행 필요 판단이 운영 판단보다 먼저(사용자 10-01): 지금 유형과 같은 `CONNTYPE`처럼 바꿀 것이 없는 항목만이면
        //   실행하지 않고 "변경 없음"만 알린다(운영 2단 확인도 뜨지 않는다).
        let cur_env = self.sess.spec.as_ref().and_then(|sp| sp.env);
        let needed = sessions::run_needed_items(&split_items(&src, self.sess.dialect), cur_env);
        if needed.is_empty() {
            let line = tf(
                Msg::OutSessEnvSame,
                &[&self.sess.desc, &super::drop::env_label(cur_env)],
            );
            self.sess.status = line.clone();
            self.output_push(
                self.editors.active_id(),
                crate::output::OutKind::Info,
                &line,
            );
            self.redraw();
            return;
        }
        // 운영 접속 + 변경 문장(서버로 가는 것) = 2단 실행(같은 본문을 3초 안에 다시 실행하면 진행 · 앱의 2단 확인 관례 · docs/56 §4).
        let prod = cur_env == Some(nsql_script::ConnEnv::Prod);
        // ★ 운영 보류 커밋(114 §5 · D-295~D-299 · 10-15): 운영 + `tx.prod_hold` → 이번 실행은 명시 트랜잭션 + 보류(러너 정책).
        // ★ 변수 대입·클라이언트 명령만의 실행(`EXEC :V := 식` · `VAR` · `DEFINE` …)은 데이터를 바꾸지 않는다 → 운영 2단 확인과
        //   보류 커밋을 건너뛴다(사용자 11-12 "탭에서 실행해도 권한 확인이 뜨고 변수도 바로 안 바뀐다").
        let assign_only = sessions::assign_only_items(&needed);
        let hold_skip = std::mem::take(&mut self.hold_skip_once);
        let hold_on = prod && self.settings.flag("tx.prod_hold") && !hold_skip && !assign_only;
        // ★ 보류 중 다른 탭의 변경·DDL(D-298) · 열린 트랜잭션 + 암묵 커밋 DDL(D-304 경계 가드)은 서버로 보내지 않는다.
        if let Some(msg) = self.run_tx_gate(&split_items(&src, self.sess.dialect)) {
            self.sess.status = msg.clone();
            self.toasts
                .push(toast::ToastKind::Error, t(Msg::TxWarnToastTitle), msg);
            self.redraw();
            return;
        }
        // ★ 삭제 창처럼 **이미 모달 2단을 거친** 호출 · 백업 뒤 재진입은 건너뛴다(한 번 · 114 G6 · 10-15).
        let pre_confirmed = std::mem::take(&mut self.prod_confirmed_once) || assign_only;
        // 114 §9-2 A(권장): 보류가 대신하는 DML은 2단 재실행을 생략 · DDL·블록은 유지(되돌릴 수 없는 것).
        let e3_items = sessions::e3_items(hold_on, &needed);
        let confirm_window = Duration::from_millis(
            self.settings.int("run.prod_confirm_ms").clamp(500, 30_000) as u64,
        );
        // ★ 응답이 유실된 프로시저·블록의 첫 재실행(D-595 · docs/134): 이미 커밋됐을 수 있어 운영 여부 · 설정과 무관하게 한 번 묻는다.
        let again = !pre_confirmed && self.sess.watch.repeats_lost(&needed, &src);
        if !pre_confirmed
            && (again
                || sessions::prod_confirm_needed(
                    prod,
                    self.settings.flag("run.prod_confirm"),
                    self.sess.dialect,
                    &e3_items,
                ))
        {
            // ★ 키 = 본문 + 실행 방식(11-14): 문장 실행으로 건 확인은 문장 실행으로만 · 전체 실행은 전체 실행으로만 통과한다.
            let key = sessions::prod_arm_key(nexa_fs::watch::content_hash(src.as_bytes()), all);
            let armed = self
                .sess
                .prod_armed
                .is_some_and(|(k, at)| k == key && at.elapsed() <= confirm_window);
            if !armed {
                self.sess.prod_armed = Some((key, Instant::now()));
                self.sess.prod_arm_win = confirm_window;
                self.sess.prod_arm_tool = true;
                self.sess.prod_arm_all = all;
                // ★ 툴바 = **무장을 건 쪽** Run 항목 하나만 빨간 무장 + 게이지(10-23 2단 통일 · 11-14 방식별 · 틱이 갱신·만료).
                self.prod_arm_ui();
                let secs = (confirm_window.as_millis() as f64 / 1000.0).to_string();
                let (title, body): (Msg, Msg) = if again {
                    let w = nsql_i18n::area::RunWatchMsg::AgainTitle;
                    (w.into(), nsql_i18n::area::RunWatchMsg::Again.into())
                } else {
                    (Msg::StProdConfirmTitle, Msg::StProdConfirm)
                };
                let body = tf(body, &[&secs]);
                self.sess.status = body.clone();
                self.toasts.push(toast::ToastKind::Error, t(title), body);
                self.redraw();
                return;
            }
            self.sess.prod_armed = None;
            self.prod_arm_ui();
            if again {
                self.sess.watch.lost_confirmed();
            }
        }
        // ★ 객체 변경 전 백업(114 §7-2 · 사용자 10-15): DROP · CREATE OR REPLACE/ALTER · TRUNCATE/RENAME 대상이 있으면 현재 DDL을
        //   먼저 파일로 받고(탐색기 메타 스레드 · 비동기) 끝나면 같은 인자로 재진입한다(건너뜀 깃발 = 재진입 · 삭제 창).
        let objbk_skip = std::mem::take(&mut self.objbk_skip_once);
        // ★ 백업이 도는 동안의 다른 변경 실행은 받지 않는다(11-13 데이터 보호): 종전에는 백업 중이면 이 게이트를 통째로 건너뛰어
        //   두 번째 DDL이 **백업 없이** 바로 실행됐고, 미뤄 둔 첫 실행과 순서도 뒤바뀌었다. 조회는 그대로 된다.
        if !objbk_skip && self.objbk.is_some() && !crate::app::ai::sql_is_readonly(&src) {
            let msg = t(Msg::StObjBackupBusy).to_string();
            self.toasts
                .push(toast::ToastKind::Info, t(Msg::ObjBackupTitle), msg.clone());
            self.sess.status = msg;
            self.redraw();
            return;
        }
        if !objbk_skip && self.objbk.is_none() && self.objbk_plan(&src, line_base, all, whole) {
            return;
        }
        self.sess.busy = true;
        self.sess.status = t(Msg::StRunning).into();
        self.run_toast_start(&src);
        // 신호등이 초록이 아닌 서버(빨강·파랑·확인 중·모름)에는 실행 전 빠른 포트 판정을 건다(사용자 09-14).
        let pol = *self.conn_win.policy();
        let light = self.conn_win.status_of(self.conn_win.active_name());
        // ★ 끝점이 Alive가 아니면(L0 의심 · 끊김) 신호등과 무관하게 판정부터(docs/107 §4 "판정 뒤").
        let ep_doubt = app::health::ep_text(self.sess.spec.as_ref())
            .is_some_and(|ep| self.health.state(&ep) != app::health::HealthState::Alive);
        let preflight = ((pol.enabled && light != Some(probe::ProbeStatus::Up)) || ep_doubt)
            .then_some(pol.timeout);
        self.sess.last_run_items = if whole {
            vec![src.clone()]
        } else {
            split_items(&src, self.sess.dialect)
        };
        // T-371: 한 단위 실행 = 다듬기 전 앞 공백만큼 · 보통 실행 = 분할 항목마다.
        self.sess.last_run_starts = if whole {
            vec![Some(src.chars().take_while(|c| c.is_whitespace()).count())]
        } else {
            split_item_starts(&src, self.sess.dialect)
        };
        // 세션 상태 표식(`stateful`)은 여기서 일괄로 켜지 않는다 — 문장이 **서버로 나가는 순간**(`RunEvent::Begin`) 그때의 세션에 켠다.
        // (실행 전 일괄이면 `CONNECT` 뒤 문장의 상태가 **앞** 세션에 붙어 재접속 직후 헛경고가 났다 · 사용자 09-30.)
        // ★ 행 수는 **결과가 갈 탭**의 그리드에서(사용자 10-09 "행 수 0 → 중지 → 재조회 = 200행" 결함): 종전 `self.grid`(활성 그리드)는
        //   중지 오류가 Output 탭을 활성화한 뒤엔 Output 자리표시 그리드(기본 200)라, 결과1에 0을 적어 두고도 200을 보냈다.
        let max_rows = self.run_page_rows(target);
        self.sess.single_run = !all;
        let hold = hold_on.then(|| nsql_run::HoldPolicy {
            rows: self.settings.int("tx.prod_hold_rows").max(0) as u64,
            blocks: self.settings.flag("tx.prod_hold_blocks"),
            no_where: self.settings.flag("tx.prod_hold_no_where"),
            commit_ok: std::mem::take(&mut self.hold_commit_ok_once),
        });
        self.sess.submit(
            pass,
            worker::Cmd::Run {
                src,
                preflight,
                max_rows,
                vars: self.run_vars(),
                defines: self.run_defines(),
                intrinsic: Some(self.run_intrinsic()),
                whole,
                hold,
                // ★ D-355: 변수 창이 열려 있으면 실행 끝에 stale 수식을 한 묶음으로 재계산(설정 `vars.refresh_on_run`).
                refresh_vars: self.vars_win.is_open() && self.settings.flag("vars.refresh_on_run"),
            },
        );
        self.sess
            .watch
            .start(&self.sess.last_run_items, Instant::now());
        self.live_start();
        self.redraw();
    }

    /// 실행 계획(사용자 09-15 기본 기능 · 10-23 검토 기능 = docs/122) — 캐럿 문장(또는 선택)을 워커 `Cmd::Explain`으로(트리 + 검토 탭).
    pub(crate) fn run_explain(&mut self) {
        self.run_explain_opts(false);
    }

    /// 실제 실행 계획 — 문장을 실제로 실행한다(DML이면 데이터가 바뀐다 → 상태줄 경고).
    pub(crate) fn run_explain_analyze(&mut self) {
        self.run_explain_opts(true);
    }

    fn run_explain_opts(&mut self, analyze: bool) {
        let Some(pass) = self.gate_pass() else {
            return;
        };
        let text = self
            .ed_mut()
            .copy_selection()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let full = self.ed_mut().text();
                let byte_pos = full
                    .char_indices()
                    .nth(self.ed_mut().caret())
                    .map_or(full.len(), |(b, _)| b);
                // 원문 조각(`span`) — 위 `run_sql`과 같은 이유(정규화된 `text`는 재분할하면 달라진다).
                nsql_script::statement_at_in(&full, byte_pos, Some(self.sess.dialect))
                    .map(|it| full[it.span].to_string())
            });
        let Some(stmt) = text.filter(|s| !s.trim().is_empty()) else {
            self.sess.status = t(Msg::ErrNoSql).into();
            return;
        };
        let src = nsql_script::plan::explain_script_opts(
            self.sess.dialect,
            &stmt,
            nsql_script::plan::PlanOptions { analyze },
        );
        self.wake_if_idle();
        self.sess.touch();
        self.sess.run_tab = self.run_target_tab();
        self.sess.run_set_stmt = None;
        self.sess.run_children = 0;
        self.sess.run_tracking = true;
        self.sess.run_editor = self.editors.active_id();
        self.sess.run_had_rs = false;
        self.sess.run_had_err = false;
        self.sess.busy = true;
        self.sess.status = if analyze {
            t(Msg::StExplainActualWarn).into()
        } else {
            t(Msg::StRunning).into()
        };
        self.run_toast_start(&src);
        self.sess.last_run_items = split_items(&src, self.sess.dialect);
        // 실행 계획 = 래핑한 스크립트라 편집기 좌표와 무관(T-371 폴백 = 줄).
        self.sess.last_run_starts = Vec::new();
        self.sess.run_src_base = None;
        // 실행 계획의 문장은 편집기 문서에서 온다(T-542 · 줄 폴백 유지).
        self.sess.run_from_doc = true;
        self.sess
            .submit(pass, worker::Cmd::Explain { stmt, analyze });
        self.sess
            .watch
            .start(&self.sess.last_run_items, Instant::now());
        self.live_start();
        self.redraw();
    }

    /// 마지막 실행 대상 결과 탭의 그리드(활성이면 `grid` · 아니면 잠든 것 · 닫혔으면 `None`).
    /// 입력 창의 답을 그 세션의 워커에 보내고 창을 닫는다(다중 세션: 물은 세션에게).
    /// 비밀번호 입력 창의 답을 **물은 세션의 워커**에 보내고 창을 닫는다. 값이면 둘째 사본을 잠깐 쥔다 — 같은 서버의 탐색기
    /// 메타 세션이 같은 자격으로 붙어야 트리가 보인다(`explorer_attach`가 소비 · 못 쓰면 20초 뒤 폐기).
    pub(crate) fn password_reply(&mut self, reply: worker::PwReply) {
        let sid = self.input_win.sess;
        self.input_win.close();
        self.key_guard = Some(Instant::now());
        self.pw_pending = None;
        // 세션 자격 금고가 켜져 있으면 탐색기 메타 세션은 금고에서 빌린다 → 둘째 사본을 쥘 필요가 없다.
        let lend = !worker::remember_session_password();
        self.pw_once = match &reply {
            worker::PwReply::Value(s) if lend => Some((
                sid,
                nsql_core::Secret::new(s.expose().to_string()),
                Instant::now(),
            )),
            _ => None,
        };
        if sid == self.sess.id {
            self.sess.worker.password(reply);
        } else {
            let mut reply = Some(reply);
            self.with_sess(sid, |a| {
                if let Some(r) = reply.take() {
                    a.sess.worker.password(r);
                }
            });
        }
        if let Some(w) = &self.window {
            crate::winfocus::focus(w);
        }
        self.redraw();
    }

    pub(crate) fn input_reply(&mut self, reply: worker::InputReply) {
        let sid = self.input_win.sess;
        self.input_win.close();
        self.key_guard = Some(Instant::now());
        self.input_pending = None;
        if sid == self.sess.id {
            self.sess.worker.input(reply);
        } else {
            let mut reply = Some(reply);
            self.with_sess(sid, |a| {
                if let Some(r) = reply.take() {
                    a.sess.worker.input(r);
                }
            });
        }
        if let Some(w) = &self.window {
            crate::winfocus::focus(w);
        }
        self.redraw();
    }

    /// 문장 실행 버튼 = 단일 커서일 때만(전체 실행은 늘 활성 · 사용자 09-17). 값이 바뀔 때만 툴바에 쓴다.
    pub(crate) fn sync_run_stmt_button(&mut self) {
        // ★ 로그 창 토글 버튼(맨 우측 `view.log`) = 열려 있으면 강조색(켜짐이 보이게 · 사용자 10-06).
        let log_on = self.log_win.is_open();
        if log_on != self.log_btn_on {
            self.log_btn_on = log_on;
            let mut inv = Invalidations::default();
            self.tool_dock.set_item_tone(
                "view.log",
                if log_on {
                    nexa_ctl::ToolTone::Accent
                } else {
                    nexa_ctl::ToolTone::Default
                },
                &mut inv,
            );
            self.redraw();
        }
        // ■ = 막힌 상태를 푸는 유일한 버튼 — 실행 중이거나 보조 요청(전체 조회 등)이 진행 중일 때 켠다.
        let gate = self.gate();
        let stop = gate.stop;
        if stop != self.run_stop_enabled {
            self.run_stop_enabled = stop;
            let mut inv = Invalidations::default();
            self.tool_dock.set_item_enabled("run.stop", stop, &mut inv);
            self.redraw();
        }
        let on = gate.run_statement;
        if on != self.run_stmt_enabled {
            self.run_stmt_enabled = on;
            let mut inv = Invalidations::default();
            self.tool_dock
                .set_item_enabled("run.statement", on, &mut inv);
            let tip = if on || !self.editors.cur().has_multi() {
                self.tool_tip("run.statement", Msg::TipRunStatement)
            } else {
                t(Msg::TipRunStatementMulti).to_string()
            };
            self.tool_dock.set_item_tip("run.statement", &tip);
            self.redraw();
        }
    }
}

/// ★ T-371: 분할 항목의 **실행 텍스트 시작**이 `src`에서 몇 번째 글자인지 — 원문 조각(`span`)을 다듬은 것(앞뒤 공백 · 끝 `;`/`/`)이
/// 실행 텍스트(`text`)와 같을 때만(그때 드라이버 오류 위치 = 시작 + 위치) · `EXEC` 정규화 등으로 다르면 `None`.
pub(crate) fn item_start_char(
    src: &str,
    span: &std::ops::Range<usize>,
    text: &str,
) -> Option<usize> {
    let raw = src.get(span.clone())?;
    let lead = raw.len() - raw.trim_start().len();
    // ★ 11-19(실서버 E2E T11): 끝 처리는 문장 종류마다 다르다 — SQL = 끝 `;` 제거 · **PL/SQL 블록 = `END;`의 `;`는 남기고 종결 `/`만
    //   제거**. 종전에는 `;`·`/`를 한꺼번에 벗겨 블록(`…END;` ≠ `…END`)이 늘 "다르다"가 되어 블록 오류의 위치를 버렸다.
    let whole = raw.trim();
    let no_slash = whole.strip_suffix('/').map_or(whole, str::trim_end);
    let bare = whole.trim_end_matches([';', '/']).trim_end();
    (whole == text || no_slash == text || bare == text)
        .then(|| src[..span.start + lead].chars().count())
}

/// ★ T-371: 오류 사건 → 편집기 캐럿 자리(글자 인덱스) — `base`(실행 `src`의 편집기 시작) + `start`(문장 시작) + `pos`(문장 안 위치 ·
/// 문장 길이를 넘으면 문장 시작). 셋 중 기준이 없으면 `None`(호출자 = 문장 시작 줄로 폴백).
pub(crate) fn error_caret(
    base: Option<usize>,
    start: Option<usize>,
    pos: Option<usize>,
    stmt_len: usize,
) -> Option<usize> {
    let b = base?;
    let s = start?;
    let p = pos.filter(|p| *p <= stmt_len).unwrap_or(0);
    Some(b + s + p)
}

#[cfg(test)]
mod errpos_tests {
    use super::*;

    #[test]
    fn item_start_counts_chars_before_trimmed_text() {
        let src = "가나;\n  SELECT 1;\n";
        let items = nsql_script::split_script_in(src, None);
        let s: Vec<Option<usize>> = items
            .iter()
            .map(|i| item_start_char(src, &i.span, &i.text))
            .collect();
        assert_eq!(s[0], Some(0));
        assert_eq!(s[1], Some(6), "개행 + 공백 2 뒤 = 글자 6(한글은 1글자)");
    }

    /// ★ 11-19: PL/SQL 블록(실행 텍스트가 `END;`로 끝난다)도 시작 위치를 준다 — `/` 종결이 있든 없든 · 앞에 다른 문장이 있어도.
    #[test]
    fn item_start_for_plsql_blocks_with_and_without_slash() {
        let o = Some(nsql_core::Dialect::Oracle);
        for src in [
            "SELECT 1 FROM dual;\n\nBEGIN\n  NULL;\nEND;\n/\nSELECT 2 FROM dual;\n",
            "SELECT 1 FROM dual;\n\nBEGIN\n  NULL;\nEND;\n",
        ] {
            let items = nsql_script::split_script_in(src, o);
            let blk = items
                .iter()
                .find(|i| i.text.starts_with("BEGIN"))
                .expect("block");
            assert!(blk.text.ends_with("END;"), "{:?}", blk.text);
            let start = item_start_char(src, &blk.span, &blk.text).expect("start");
            assert_eq!(
                src.chars().skip(start).take(5).collect::<String>(),
                "BEGIN",
                "{src:?}"
            );
        }
    }

    #[test]
    fn item_start_is_none_when_text_was_normalized() {
        let src = "EXEC\n  BEGIN NULL; END;";
        let items = nsql_script::split_script_in(src, Some(nsql_core::Dialect::Oracle));
        let it = &items[0];
        assert!(
            it.text != src.trim(),
            "EXEC 정규화 = 실행 텍스트가 원문과 다르다"
        );
        assert_eq!(item_start_char(src, &it.span, &it.text), None);
    }

    /// MC/DC: base · start · pos(있음/범위 밖) 각각이 결과를 독립적으로 바꾼다.
    #[test]
    fn error_caret_mc_dc() {
        assert_eq!(error_caret(Some(10), Some(5), Some(3), 20), Some(18));
        assert_eq!(
            error_caret(None, Some(5), Some(3), 20),
            None,
            "편집기 기준 없음"
        );
        assert_eq!(
            error_caret(Some(10), None, Some(3), 20),
            None,
            "문장 시작 모름"
        );
        assert_eq!(
            error_caret(Some(10), Some(5), None, 20),
            Some(15),
            "위치 없음 = 문장 시작"
        );
        assert_eq!(
            error_caret(Some(10), Some(5), Some(99), 20),
            Some(15),
            "범위 밖 = 문장 시작"
        );
        assert_eq!(error_caret(Some(0), Some(0), Some(0), 0), Some(0));
    }
}
