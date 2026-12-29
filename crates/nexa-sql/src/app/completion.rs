//! App — 코드 완성·시그니처·아웃라인·이동(docs/76).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// 캐럿 앞 식별자 길이(줄 안 · 트리거 판정용 · 본문 복사 0).
    fn intel_prefix_len(&self) -> usize {
        let ed = self.editors.cur();
        let buf = ed.buf();
        let caret = ed.caret();
        let l = buf.line_of(caret);
        let start = buf.line_start(l);
        let line = buf.line_text(l);
        let col = caret.saturating_sub(start);
        line.chars()
            .take(col)
            .collect::<Vec<char>>()
            .iter()
            .rev()
            .take_while(|c| c.is_alphanumeric() || **c == '_' || **c == '$' || **c == '#')
            .count()
    }

    /// 편집기가 사건을 처리한 뒤 — 글자면 트리거 규칙 · 열린 팝업은 이동/클릭에 닫힌다.
    pub(crate) fn intel_after_event(&mut self, ev: &InputEvent) {
        if !self.intel.cfg().enabled {
            return;
        }
        match ev {
            // Backspace = `Char('\u{8}')`: 열린 팝업은 접두가 남아 있으면 다시 거르고 없으면 닫는다.
            InputEvent::Char { c: '\u{8}', .. } => {
                if self.intel.is_open() {
                    if self.intel_prefix_len() == 0 {
                        self.intel.close();
                    } else {
                        self.intel_request(false);
                    }
                }
            }
            InputEvent::Char { c, .. } => {
                let n = self.intel_prefix_len();
                if self.intel.after_char(*c, n) {
                    self.intel_request(false);
                }
                // `(` = 시그니처 도움(내장 함수·DBMS_* 멤버 · 상태줄 + 카드 · T-178) · 카드가 떠 있으면 글자마다 다시 판정.
                if *c == '(' || self.sig_card.is_some() {
                    self.intel_signature_help();
                }
                // ★ 루틴 괄호 안의 `,` = 다음 인자 자리 → 이름 지정 인자 후보를 `(`처럼 바로 연다(사용자 10-08 "두 번째 전달인자도
                //   `이름 =>` 꼴로" — 종전엔 `,`가 트리거가 아니라 시그니처 카드만 떴다). 자동 완성이 켜져 있을 때만.
                if *c == ',' && self.intel.cfg().auto && self.intel_named_arg_site() {
                    self.intel_request(false);
                }
                // ★ Oracle `테이블@` = DB 링크 자리 → 링크 목록을 바로 연다(사용자 11-19 · `@`는 트리거 글자가 아니다 — 이 자리에서만).
                if *c == '@' && self.intel.cfg().auto && self.intel_site(false) {
                    self.intel_request(false);
                }
            }
            // Esc = 카드 숨김(완성 팝업과 같은 키) · 그 밖의 키·클릭 = 캐럿이 움직였으니 카드가 떠 있으면 다시 판정.
            InputEvent::Key {
                key: CtlKey::Escape,
                ..
            } if self.sig_card.is_some() => {
                self.sig_card = None;
                if self.intel.is_open() {
                    self.intel.close();
                }
                self.redraw();
            }
            InputEvent::Key { .. }
            | InputEvent::MouseDown { .. }
            | InputEvent::RightDown { .. } => {
                if self.intel.is_open() {
                    self.intel.close();
                }
                if self.sig_card.is_some() {
                    self.intel_signature_help();
                }
            }
            // ★ 되돌리기·다시 하기 = 본문이 팝업 밑에서 바뀐다 → 후보의 바꿀 구간이 묵으므로 닫는다(T-579).
            InputEvent::Undo | InputEvent::Redo if self.intel.is_open() => {
                self.intel.close();
                self.redraw();
            }
            _ => {}
        }
    }

    /// 시그니처 카드의 글과 캐럿 자리(팝업 층 그리기) — 활성 탭·편집기 포커스·설정이 맞을 때만.
    pub(crate) fn sig_card_tip(&self) -> Option<(String, Rect)> {
        let (text, tab) = self.sig_card.as_ref()?;
        if !self.intel.cfg().signature_card
            || self.focus != Focus::Editor
            || self.editors.active_id() != *tab
        {
            return None;
        }
        let tb = self.editors.cur();
        let p = tb.caret_point()?;
        // `point_at`의 y = 줄 바닥 → 캐럿 줄 사각형은 한 줄 위부터(카드가 캐럿 줄을 덮지 않게 · 10-06).
        let lh = tb.line_h();
        Some((text.clone(), Rect::new(p.x, p.y - lh, 1, lh)))
    }

    /// 코드 기능(아웃라인 · 완성 · Goto Symbol)을 이 탭에 써도 되는가 — 큰 파일 단계가 아니고 · **구문이 SQL**이고 · 본문이
    /// 이진스럽지 않아야(첫 8 KB에 NUL 없음 · U+FFFD 8개 미만). 아니면 `Some(안내)`를 돌려준다(사용자 09-23 "`.o` 파일 아웃라인 = 앱 종료 ·
    /// 적합하지 않은 파일은 아웃라인 무시"). 분석기 자체도 패닉하지 않게 고쳤지만(nsql-script fuzz 시험) 뜻 없는 심볼을 만들지 않는다.
    /// `light` = 가벼운 요청(수동 완성 · 시그니처 도움 — 창 방식이라 큰 파일 1단계에서도 된다) · 아니면(자동 팝업 · 아웃라인 · Goto Symbol)
    /// 1단계부터 끈다 · 2단계는 전부 끈다(09-24 §187 · 72).
    pub(crate) fn intel_unsuitable(&self, i: usize, light: bool) -> Option<Msg> {
        if self.editors.is_large(i) {
            let lvl = self.editors.large_level(i);
            if lvl >= 2 || !light {
                return Some(Msg::StLargeFileFeatureOff);
            }
        }
        if self.editors.syntax_name() != "SQL" {
            return Some(Msg::StIntelUnsuitable);
        }
        let buf = self.editors.cur().buf();
        let n = buf.line_count().min(64);
        let mut fffd = 0usize;
        for l in 0..n {
            let line = buf.line_text(l);
            if line.contains('\0') {
                return Some(Msg::StIntelUnsuitable);
            }
            fffd += line.matches('\u{fffd}').count();
            if fffd >= 8 {
                return Some(Msg::StIntelUnsuitable);
            }
        }
        None
    }

    /// 후보 조립 + 팝업(`manual` = Ctrl+Space · 자동 설정과 무관). 큰 파일 단계(L1+)·비SQL·이진 파일에서는 하지 않는다(72 §2).
    pub(crate) fn intel_request(&mut self, manual: bool) {
        if !self.intel.cfg().enabled || self.focus != Focus::Editor {
            return;
        }
        let i = self.editors.active();
        // ★ T-76 ②(10-30): 내장 편집기의 settings.json(JSON 구문 + 설정 파일 경로)이면 스키마 힌트 — SQL 완성은 건너뛴다.
        if self.editors.syntax_name() == "JSON"
            && self
                .editors
                .path_of(i)
                .is_some_and(|p| p == self.settings.json_path())
        {
            self.intel_request_settings(manual);
            return;
        }
        // ★ T-76 ③(10-31): `.sublime-keymap`(JSON 구문) = 키맵 힌트(바인딩 키 · 명령 id · 조합 글 · context 키/연산자).
        if self.editors.syntax_name() == "JSON"
            && self.editors.path_of(i).is_some_and(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().ends_with(".sublime-keymap"))
            })
        {
            self.intel_request_keymap(manual);
            return;
        }
        if let Some(why) = self.intel_unsuitable(i, manual) {
            if manual {
                self.sess.status = t(why).into();
            }
            return;
        }
        let tab = self.editors.tab_id(i);
        let (rev, text, caret_c, anchor) = {
            let ed = self.editors.cur();
            (ed.rev(), ed.text(), ed.caret(), ed.caret_point())
        };
        let caret_b = text
            .char_indices()
            .nth(caret_c)
            .map_or(text.len(), |(b, _)| b);
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or_default();
        let spec = self.sess.spec.clone();
        let dialect = Some(self.sess.dialect);
        let (names, snap) = self.explorer.meta_view(spec.as_ref());
        // ★ 이름을 풀 기준 = **이 탭 세션**의 현재 스키마(T-264 S2 · Ctrl 링크와 같은 규칙 `objlink_cur_schema`) — 저장소의 것은
        //   메타 세션(칸을 함께 쓰는 다른 계정일 수 있다)의 현재 스키마다.
        let cur = intel::MetaView::schema_sym(names, &snap, self.objlink_cur_schema().as_deref());
        let view = intel::MetaView { names, snap, cur };
        // 접두 시작 글자의 좌표(바이트 → 글자 인덱스 → 마지막 그리기의 줄 배치) — 팝업이 타이핑 중 제자리에 있게(09-23).
        // `*` 펼치기의 쉼표 뒤 글자 = 활성 탭의 들여쓰기 단위(설정 "편집기 설정 따름" · 기본).
        let (_, spaces) = self.editors.indent();
        self.intel.set_editor_tab(!spaces);
        // 이 탭이 보는 카탈로그를 다른 계정이 읽었는가(T-264 · D-612 ④) — 그렇다면 현재 스키마 · PUBLIC 밖의 객체는 미확인.
        self.intel.set_foreign(
            spec.as_ref()
                .is_some_and(|s| !self.explorer.meta_same_reader(s)),
        );
        let ed = self.editors.cur();
        let point_of = |b: usize| ed.point_at(text[..b.min(text.len())].chars().count());
        let opened = self.intel.request(
            tab,
            rev,
            &text,
            caret_b,
            dialect,
            Some(&view),
            anchor,
            host,
            self.scale,
            &point_of,
        );
        let needs = self.intel.take_needs();
        for n in needs {
            self.explorer
                .request_columns(spec.as_ref(), n.schema.as_deref(), &n.table, n.urgent);
        }
        // ★ 객체 목록 즉시 채움(`스키마.` · 현재 스키마 · 사전 — 09-23): 탐색기 메타 세션 1건씩 · 오면 아래 drain이 팝업을 다시 그린다.
        for s in self.intel.take_need_objects() {
            self.explorer.request_objects(spec.as_ref(), &s);
        }
        // ★ 종류 지정 채움(사용자 정의 타입 · 식 자리 함수·패키지 · 10-09) — `request_objects`가 안 읽는 종류.
        for (s, k) in self.intel.take_need_kinds() {
            self.explorer.request_object_kind(spec.as_ref(), &s, k);
        }
        // `JOIN … ON` 조건 조각이 기다리는 테이블 제약(T-178) — 백그라운드 메타 세션 · 오면 팝업을 다시 그린다.
        for id in self.intel.take_need_details() {
            self.explorer.request_detail(spec.as_ref(), id);
        }
        // 사용자 루틴 인자(T-317 · `EXEC proc |`) — 백그라운드 메타 세션 · 오면 팝업을 다시 그린다.
        for id in self.intel.take_need_args() {
            self.explorer.request_args(spec.as_ref(), id);
        }
        self.intel_card_settle();
        // 예산 초과 = 로그 창 한 줄(개발자 상세 · D-202의 근거).
        if let Some((n, ms)) = self.intel.take_over_budget() {
            self.log_win.push(LogEntry::new(
                LogKind::Info,
                format!(
                    "[intel] candidates={n} took {ms} ms (> intel.budget_ms {})",
                    self.intel.cfg().budget_ms
                ),
            ));
        }
        // 자기 감속(§187): 연속 초과로 이 탭의 문서 낱말이 꺼졌다 — 상태줄 한 번.
        if self.intel.take_degraded().is_some() {
            self.sess.status = t(Msg::StIntelDegraded).into();
        }
        if opened || manual {
            self.redraw();
        }
    }

    /// 상세 카드가 쓸 메타(테이블 상세·컬럼)를 미리 요청(강조 행이 바뀔 때 · 이미 있으면 0 · 09-24).
    /// ★ 인텔리센스 캐시 명시 갱신(79 §4 · T-188): 현재 스키마 / 이 서버 / 전 서버 — 버킷 `Stale`·컬럼 `Unknown` + 그 스키마(전부면
    /// 현재 스키마·사전) 즉시 다시 읽기 · 상태줄 · 열린 팝업은 닫는다(다음 요청이 새 것으로).
    pub(crate) fn intel_refresh(&mut self, id: &str) {
        let spec = self.sess.spec.clone();
        let (schema, all) = match id {
            "intel.refresh_all" => (None, true),
            "intel.refresh_server" => (None, false),
            _ => (self.explorer.current_schema(spec.as_ref()), false),
        };
        let (b, o) = self
            .explorer
            .refresh_meta(spec.as_ref(), schema.as_deref(), all);
        self.intel.close();
        self.sess.status = tf(Msg::StIntelRefreshed, &[&b.to_string(), &o.to_string()]);
        self.redraw();
    }

    /// 강조 행이 바뀐 뒤: 목표만 적고, 머문 대상이 넘어왔을 때만 선조회(빠른 스크롤 중 서버 상세 질의 0 · 09-24).
    pub(crate) fn intel_card_settle(&mut self) {
        let now = Instant::now();
        self.intel.note_hover(now);
        if self.intel.card_tick(now) {
            self.intel_card_prefetch();
        }
    }

    pub(crate) fn intel_card_prefetch(&mut self) {
        if !self.intel.cfg().detail_card {
            return;
        }
        if let Some(id) = self.intel.card_target().and_then(|t| t.needs()) {
            let spec = self.sess.spec.clone();
            self.explorer.request_detail(spec.as_ref(), id);
        }
    }

    /// 확정 글자를 편집기에(접두 구간 교체 · `caret_back` = `NAME()` 안으로).
    /// ★ T-76 ②(10-30 1차 · 10-31 2차): settings.json 스키마 힌트 — 캐럿 자리(키/값 · 둘러싼 객체 경로)를 읽어 레지스트리 후보를 **외부 모드**
    ///   팝업으로. 수동(Ctrl+Space) = 늘 · 자동(글자 입력 · `after_char` 규칙 = 자동 켬·최소 글자 수) = **접두가 있을 때만**(따옴표 안에서 글자를
    ///   치기 시작하면 뜨고, 빈 자리에서는 뜨지 않는다) · 자리가 아니면(배열 안 · 값 뒤) 아무것도 안 한다 · 후보마다 상세 카드(`Target::Setting`).
    fn intel_request_settings(&mut self, manual: bool) {
        let (text, caret_b) = self.intel_json_caret();
        let Some(site) = crate::settings_hint::site_at(&text, caret_b) else {
            return;
        };
        if !manual && site.prefix().is_empty() {
            return;
        }
        let cands = crate::settings_hint::candidates(&site);
        self.intel_show_json_hint(&text, site.replace(), site.prefix(), cands);
    }

    /// ★ T-76 ③(10-31): 키맵 파일 힌트 — 자리 판정 `keymap_site_at` · 후보 = 바인딩/컨텍스트 키 · 팔레트 명령 id(라벨 "메뉴: 항목") ·
    ///   조합 글(수식키 + 키 이름 · 접두 유지) · context 키/연산자. 자동 = 접두가 있을 때만(settings.json과 같은 규칙).
    fn intel_request_keymap(&mut self, manual: bool) {
        let (text, caret_b) = self.intel_json_caret();
        let Some(site) = crate::settings_hint::keymap_site_at(&text, caret_b) else {
            return;
        };
        if !manual && site.prefix().is_empty() {
            return;
        }
        let cmds: Vec<(String, String)> = super::commands::PALETTE
            .iter()
            .filter(|c| !matches!(c.kind, super::commands::PalKind::ExtDynamic))
            .map(|c| (c.id.to_string(), format!("{}: {}", t(c.menu), t(c.item))))
            .collect();
        let cands = crate::settings_hint::keymap_candidates(&site, &cmds);
        self.intel_show_json_hint(&text, site.replace(), site.prefix(), cands);
    }

    /// 활성 편집기의 본문과 캐럿 바이트 위치(JSON 힌트 공용).
    fn intel_json_caret(&self) -> (String, usize) {
        let ed = self.editors.cur();
        let text = ed.text();
        let caret_b = text
            .char_indices()
            .nth(ed.caret())
            .map_or(text.len(), |(b, _)| b);
        (text, caret_b)
    }

    /// JSON 힌트 후보를 외부 모드 팝업으로(settings.json · 키맵 공용).
    fn intel_show_json_hint(
        &mut self,
        text: &str,
        replace: std::ops::Range<usize>,
        prefix: &str,
        cands: Vec<nsql_script::intel::Cand>,
    ) {
        let tab = self.editors.tab_id(self.editors.active());
        let anchor = self.editors.cur().caret_point();
        let host = self
            .window
            .as_ref()
            .map(|w| {
                let sz = w.inner_size();
                Rect::new(0, 0, sz.width as i32, sz.height as i32)
            })
            .unwrap_or_default();
        let ed = self.editors.cur();
        let point_of = |b: usize| ed.point_at(text[..b.min(text.len())].chars().count());
        let opened = self.intel.request_external(
            tab, replace, prefix, cands, anchor, host, self.scale, &point_of,
        );
        if opened {
            self.redraw();
        }
    }

    pub(crate) fn intel_apply(&mut self) {
        let Some(a) = self.intel.take_accept() else {
            return;
        };
        let text = self.editors.cur().text();
        let caret_b = text
            .char_indices()
            .nth(self.editors.cur().caret())
            .map_or(text.len(), |(i, _)| i);
        // ★ 묵은 팝업 방어(T-579): 팝업이 뜬 뒤 본문이 바뀌면(되돌리기 · AI 편집) 바꿀 구간이 지금 본문과 맞지 않는다 —
        //   글자 중간이면 패닉, 아니어도 엉뚱한 자리를 바꾼다. 구간이 글자 경계에 있고 캐럿이 그 시작 뒤 같은 줄에 있을
        //   때만 확정하고, 아니면 버린다(팝업은 이미 닫혔다).
        if !stale_accept_ok(&text, &a.replace, caret_b) {
            self.intel.close();
            self.redraw();
            return;
        }
        let from = text[..a.replace.start].chars().count();
        // ★ 낱말 한가운데에서 확정 = 낱말 전체를 바꾼다(11-14 · 접두가 있을 때만 — 빈 자리에서 연 후보는 뒤 낱말을 건드리지 않는다).
        let end_b = a.replace.end;
        // ★ 후보를 만든 뒤 캐럿 앞에 낱말 글자가 더 붙었으면(11-16 — 조합 중 음절이 확정 키 앞에서 본문에 들어간 경우: 빈 접두로 연
        //   팝업은 바꿀 범위가 비어 있어 `T.품목코드품`처럼 음절이 후보 뒤에 남았다) 그 글자까지가 접두다.
        let end_b = if caret_b > end_b
            && text[end_b..caret_b]
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#'))
        {
            caret_b
        } else {
            end_b
        };
        let end_b = if a.replace.start < end_b {
            crate::intel::word_tail_end(&text, end_b)
        } else {
            end_b
        };
        let to = text[..end_b].chars().count();
        let mut inv = Invalidations::default();
        // ★ 다중 캐럿(사용자 12-01 "멀티커서 모드인 경우 여러 컬럼에 동시에"): 종전 = 주 캐럿 한 곳만 바꾸고 다중 캐럿이 풀렸다 →
        //   캐럿마다 같은 꼴의 구간(주 캐럿의 접두·꼬리 길이 · 글이 같을 때)을 잡아 한 번의 편집으로 모두 바꾼다(되돌리기 한 번).
        let regions = self.editors.cur().regions();
        let primary = self.editors.cur().caret();
        if regions.len() > 1 && (from..=to).contains(&primary) {
            let spans = {
                let buf = self.editors.cur().buf();
                let carets: Vec<usize> = regions.iter().map(|r| r.1).collect();
                let len = buf.len();
                multi_caret_spans(&carets, primary, from, to, len, |a, b| {
                    buf.slice_string(a, b)
                })
            };
            if let Some(spans) = spans {
                let back = a.caret_back;
                let ed = self.ed_mut();
                ed.set_regions_pub(&spans);
                ed.paste(&a.text, &mut inv);
                if back > 0 {
                    let moved: Vec<(usize, usize)> = ed
                        .regions()
                        .iter()
                        .map(|r| {
                            let at = r.1.saturating_sub(back);
                            (at, at)
                        })
                        .collect();
                    ed.set_regions_pub(&moved);
                }
                self.redraw();
                return;
            }
        }
        self.ed_mut().replace_range(from, to, &a.text, &mut inv);
        if a.caret_back > 0 {
            let at = (from + a.text.chars().count()).saturating_sub(a.caret_back);
            self.ed_mut().select_range(at, at, &mut inv);
            // 괄호 안에서 바로 시그니처(확정한 함수의).
            self.intel_signature_help();
        }
        self.redraw();
    }

    /// 캐럿이 루틴 괄호 안의 인자 시작 자리인가(활성 탭 · 편집기 포커스 · 큰 파일 제외).
    fn intel_named_arg_site(&mut self) -> bool {
        self.intel_site(true)
    }

    /// 캐럿 자리 판정 한 벌 — `named_arg` = 이름 지정 인자 자리 · 아니면 Oracle DB 링크 자리(활성 탭 · 편집기 포커스 · 큰 파일 제외).
    fn intel_site(&mut self, named_arg: bool) -> bool {
        if self.focus != Focus::Editor {
            return false;
        }
        let i = self.editors.active();
        if self.intel_unsuitable(i, true).is_some() {
            return false;
        }
        let (text, caret_c) = {
            let ed = self.editors.cur();
            (ed.text(), ed.caret())
        };
        let caret_b = text
            .char_indices()
            .nth(caret_c)
            .map_or(text.len(), |(b, _)| b);
        let dialect = Some(self.sess.dialect);
        if named_arg {
            self.intel.named_arg_site(&text, caret_b, dialect)
        } else {
            self.intel.dblink_site(&text, caret_b, dialect)
        }
    }

    /// 시그니처 도움(`intel.signature_help`): 캐럿을 감싸는 `(`의 주인이 내장 함수면 상태줄에 시그니처 한 줄.
    pub(crate) fn intel_signature_help(&mut self) {
        if !self.intel.cfg().signature_help || self.focus != Focus::Editor {
            return;
        }
        let i = self.editors.active();
        if self.intel_unsuitable(i, true).is_some() {
            return;
        }
        let (text, caret_c) = {
            let ed = self.editors.cur();
            (ed.text(), ed.caret())
        };
        let caret_b = text
            .char_indices()
            .nth(caret_c)
            .map_or(text.len(), |(b, _)| b);
        let tab = self.editors.active_id();
        match self
            .intel
            .signature_at(&text, caret_b, Some(self.sess.dialect))
        {
            Some(sig) => {
                self.sess.status = tf(Msg::StIntelSignature, &[&sig]);
                if self.intel.cfg().signature_card {
                    self.sig_card = Some((sig, tab));
                }
                self.redraw();
            }
            None if self.sig_card.is_some() => {
                // 괄호 밖으로 나갔다(또는 모르는 함수) = 카드 내림.
                self.sig_card = None;
                self.redraw();
            }
            None => {}
        }
    }

    /// Goto Symbol(Ctrl+R · Sublime): 문서 아웃라인 심볼 목록을 팔레트에 — 고르면 `sym:<byte>`.
    pub(crate) fn open_goto_symbol(&mut self) {
        let i = self.editors.active();
        if let Some(why) = self.intel_unsuitable(i, false) {
            self.sess.status = t(why).into();
            self.redraw();
            return;
        }
        // 항목 = Goto Anything `@`와 공용(goto.rs).
        let mut cmds = self.goto_symbol_items();
        if cmds.is_empty() {
            // ★ 심벌이 없어도 창은 띄운다(사용자 11-14 "심벌 유무와 무관하게 창은 띄워줘": 상태줄 한 줄만 바뀌어 Ctrl+R이
            //   안 먹는 것으로 보였다) — 안내 줄 + 문장(SELECT · DML · DDL · 그 밖)을 심벌로 켜는 줄(고르면 켜고 다시 연다).
            self.sess.status = t(Msg::OutlineEmpty).into();
            cmds.push(("sym:none".to_string(), t(Msg::OutlineEmpty).to_string()));
            cmds.push((
                "sym:statements".to_string(),
                t(Msg::OutlineShowStatements).to_string(),
            ));
        }
        self.palette.set_commands(cmds);
        self.palette.open("");
        self.ime_refresh();
        self.redraw();
    }

    /// 아웃라인 패널 동기 — 활성 탭·본문 세대가 바뀌었을 때만 심볼을 다시 준다(큰 파일 단계는 비움).
    pub(crate) fn outline_sync(&mut self) {
        if !self.outline_panel.is_visible() {
            return;
        }
        let i = self.editors.active();
        let tab = self.editors.tab_id(i);
        // ★ T-423 ②(DataGrip Structure): 마지막 포커스가 그리드면 그 결과의 컬럼 목록 · 편집기면 심볼(패널 자신에 포커스가 가도 유지).
        match self.focus {
            Focus::Grid => self.outline_grid = true,
            Focus::Editor => self.outline_grid = false,
            _ => {}
        }
        if self.outline_grid && self.outline_panel.cfg().grid_columns {
            let key = (
                tab | crate::outline_panel::GRID_KEY_BIT,
                self.grid.result_gen(),
            );
            if self.outline_panel.key() == Some(key) {
                return;
            }
            let cols = self.grid.column_list();
            self.outline_panel.set_grid_columns(key, &cols);
            return;
        }
        let rev = self.editors.cur().rev();
        if self.outline_panel.key() == Some((tab, rev)) {
            return;
        }
        if !self.intel.cfg().enabled || self.intel_unsuitable(i, false).is_some() {
            // 적합하지 않은 파일(큰 파일 · SQL 아님 · 이진) = 빈 아웃라인(사용자 09-23).
            self.outline_panel.set_symbols(
                (tab, rev),
                &nsql_script::outline::Outline::default(),
                "",
            );
            return;
        }
        let text = self.editors.cur().text();
        let dialect = Some(self.sess.dialect);
        let ol = self
            .intel
            .outline_for(tab, rev, &|| text.clone(), dialect)
            .clone();
        self.outline_panel.set_symbols((tab, rev), &ol, &text);
    }

    /// ★ 커서 추종(T-422 · `outline.follow_caret`) — 틱마다 캐럿(글자 색인)을 패널에 준다(같으면 패널이 바로 돌아온다 · 비용 0).
    pub(crate) fn outline_follow(&mut self) {
        if !self.outline_panel.is_visible() || !self.outline_panel.cfg().follow_caret {
            return;
        }
        let caret = self.editors.cur().caret();
        if self.outline_panel.set_caret(caret) {
            self.redraw();
        }
    }

    /// 아웃라인 패널의 열기 요청 → 그 자리로 · 문장 토글 클릭 → 설정 `outline.show_*`를 뒤집는다(변경 훅이 `set_cfg`로 되돌려 준다).
    pub(crate) fn outline_pump(&mut self) {
        if let Some(b) = self.outline_panel.take_open() {
            self.goto_byte(b);
        }
        // ★ 우클릭 메뉴(T-423): 이동 · 이 문장 실행(캐럿을 심볼로 옮긴 뒤 캐럿 문장 실행 = `run.statement`과 같은 길 · 문지기 통과) · 이름 복사.
        if let Some(cmd) = self.outline_panel.take_command() {
            if let Some(b) = cmd.strip_prefix("outline.goto:") {
                if let Ok(b) = b.parse::<usize>() {
                    self.goto_byte(b);
                }
            } else if let Some(b) = cmd.strip_prefix("outline.run:") {
                if let Ok(b) = b.parse::<usize>() {
                    // ★ 실행은 **목록이 지금 본문의 것일 때만**(T-579): 우클릭 메뉴를 연 사이 탭이 바뀌었거나 본문이 고쳐졌으면
                    //   이 바이트 자리는 다른 문장이다 — 엉뚱한 문장을 실행하지 않고 버린다(이동만 하는 명령은 경계 보정으로 충분).
                    let now = (
                        self.editors.tab_id(self.editors.active()),
                        self.editors.cur().rev(),
                    );
                    if self.outline_panel.key() == Some(now) {
                        self.goto_byte(b);
                        self.run_sql(false);
                    }
                }
            } else if let Some(rest) = cmd.strip_prefix("outline.gridshow:") {
                // ★ T-423 ② 그리드 컬럼 표시/숨김(DR-33 `col_order` 투영) — 세대가 올라 다음 틱에 목록이 새로 그려진다.
                if let Some((ci, on)) = rest.split_once(':') {
                    if let (Ok(ci), Ok(on)) = (ci.parse::<usize>(), on.parse::<u8>()) {
                        if self.grid.set_col_shown(ci, on != 0) {
                            self.redraw();
                        }
                    }
                }
            } else if cmd == "outline.gridshowall" {
                if self.grid.show_all_cols() {
                    self.redraw();
                }
            } else if let Some(ci) = cmd.strip_prefix("outline.gridcol:") {
                if let Ok(ci) = ci.parse::<usize>() {
                    if self.grid.focus_col(ci) {
                        self.redraw();
                    }
                }
            } else if let Some(name) = cmd.strip_prefix("outline.copy:") {
                self.sess.status = if crate::clipboard::write_text(name) {
                    tf(Msg::StCopiedText, &[name])
                } else {
                    t(Msg::ErrClipboard).into()
                };
                self.redraw();
            }
        }
        if let Some(key) = self
            .outline_panel
            .take_toggle()
            .and_then(crate::outline_panel::toggle_key)
        {
            let on = !self.settings.flag(key);
            let _ = self.settings.set(key, if on { "on" } else { "off" });
            let _ = self.apply_setting(key);
            self.persist_settings();
            self.redraw();
        }
    }

    /// 바이트 오프셋으로 캐럿 이동(심볼 이동).
    pub(crate) fn goto_byte(&mut self, byte: usize) {
        let text = self.editors.cur().text();
        // 경계로 내림 — 목록을 만든 본문과 지금 탭의 본문이 다르면 `byte`가 글자 중간일 수 있다(T-579).
        let idx = text[..crate::intel::floor_boundary(&text, byte)]
            .chars()
            .count();
        let mut inv = Invalidations::default();
        self.ed_mut().select_range(idx, idx, &mut inv);
        self.set_focus(Focus::Editor);
        self.redraw();
    }

    /// 인텔리센스 설정 + 라이선스(절별 완성·상세 카드 = Pro · 기본 완성은 무료).
    pub(crate) fn intel_cfg(&self) -> intel::IntelCfg {
        let mut c = intel::IntelCfg::from_settings(&self.settings);
        let ok = self.entitled(nsql_license::Feature::GrammarCompletion);
        c.grammar = ok;
        c.detail_card = c.detail_card && ok;
        c
    }
}

/// 완성 확정의 바꿀 구간(바이트)이 **지금 본문**에 맞는가(순수 · T-579): 구간이 본문 안 · 글자 경계에 있고, 캐럿이 구간
/// 시작 뒤에 있으며, 시작부터 구간 끝·캐럿까지가 한 줄이다. 팝업이 뜬 뒤 본문이 바뀐 경우(되돌리기 · AI 편집)를 거른다.
pub(crate) fn stale_accept_ok(
    text: &str,
    replace: &std::ops::Range<usize>,
    caret_b: usize,
) -> bool {
    let (a, b) = (replace.start, replace.end);
    a <= b
        && b <= text.len()
        && text.is_char_boundary(a)
        && text.is_char_boundary(b)
        && caret_b >= a
        && caret_b <= text.len()
        && text.is_char_boundary(caret_b)
        && !text.as_bytes()[a..b.max(caret_b)].contains(&b'\n')
}

#[cfg(test)]
mod stale_accept_tests {
    use super::stale_accept_ok;

    #[test]
    fn rejects_ranges_that_no_longer_fit_the_text() {
        // 평소: 접두 `SEL` 뒤 캐럿 · 빈 접두 · 조합 중 음절이 캐럿 앞에 더 붙은 경우.
        assert!(stale_accept_ok("SEL", &(0..3), 3));
        assert!(stale_accept_ok("T.", &(2..2), 2));
        assert!(stale_accept_ok("T.품", &(2..2), 5));
        // 되돌리기로 `SEL`이 사라진 뒤: 구간 끝이 한글 글자 중간 · 본문 밖 · 다음 줄에 걸침 · 캐럿이 구간 앞.
        assert!(!stale_accept_ok("\n한글한글", &(0..3), 0));
        assert!(!stale_accept_ok("ab", &(0..3), 2));
        assert!(!stale_accept_ok("a\nbc", &(0..3), 3));
        assert!(!stale_accept_ok("abc def", &(4..7), 2));
    }
}

/// ★ 다중 캐럿 완성의 바꿀 구간(순수 · 12-01): 주 캐럿이 `[from, to)`를 바꿀 때 다른 캐럿은 **같은 길이의 접두**(캐럿 앞 `primary - from`
/// 글자)와 **같은 길이의 꼬리**(캐럿 뒤 `to - primary` 글자)를 바꾼다 — 그 글이 주 캐럿 것과 같을 때만(대소문자 무시). 접두가 다르면
/// 그 캐럿은 **끼워 넣기만**(앞 글을 지우지 않는다 · 엉뚱한 글을 지우지 않는 쪽이 보수적) · 꼬리가 다르면 꼬리는 건드리지 않는다.
/// 구간이 겹치면 `None`(호출자가 종전처럼 주 캐럿만 바꾼다). `slice(a, b)` = 글자 구간의 글 · `len` = 문서 글자 수.
pub(crate) fn multi_caret_spans(
    carets: &[usize],
    primary: usize,
    from: usize,
    to: usize,
    len: usize,
    slice: impl Fn(usize, usize) -> String,
) -> Option<Vec<(usize, usize)>> {
    let (pre, post) = (primary.checked_sub(from)?, to.checked_sub(primary)?);
    let (head, tail) = (slice(from, primary), slice(primary, to));
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(carets.len());
    for &c in carets {
        let c = c.min(len);
        let a = if c >= pre && same(&slice(c - pre, c), &head) {
            c - pre
        } else {
            c
        };
        let b = if post > 0 && c + post <= len && same(&slice(c, c + post), &tail) {
            c + post
        } else {
            c
        };
        out.push((a, b));
    }
    out.sort_unstable();
    out.dedup();
    out.windows(2).all(|w| w[0].1 <= w[1].0).then_some(out)
}

#[cfg(test)]
mod multi_caret_tests {
    use super::multi_caret_spans;

    fn spans(
        text: &str,
        carets: &[usize],
        primary: usize,
        from: usize,
        to: usize,
    ) -> Option<Vec<(usize, usize)>> {
        let cs: Vec<char> = text.chars().collect();
        multi_caret_spans(carets, primary, from, to, cs.len(), |a, b| {
            cs[a..b].iter().collect()
        })
    }

    #[test]
    fn same_prefix_on_every_line_is_replaced_everywhere() {
        // 세 줄 `AND A.Z = 1` — 캐럿은 각 줄의 `Z` 뒤 · 주 캐럿 = 마지막 줄 · 접두 `Z`.
        let text = "AND A.Z = 1
AND A.Z = 2
AND A.z = 3";
        let carets = [7, 19, 31];
        assert_eq!(
            spans(text, &carets, 31, 30, 31),
            Some(vec![(6, 7), (18, 19), (30, 31)])
        );
    }

    #[test]
    fn different_prefix_only_inserts_and_tail_is_matched_separately() {
        // 둘째 줄은 접두가 다르다(`Q`) → 끼워 넣기만 · 꼬리(`OLD`)는 같은 줄에서만 바꾼다.
        let text = "A.ZOLD
A.Q
A.ZOLD";
        // 주 캐럿 = 첫 줄 `Z` 뒤(3) · 바꿀 구간 2..6(`ZOLD`).
        assert_eq!(
            spans(text, &[3, 10, 14], 3, 2, 6),
            Some(vec![(2, 6), (10, 10), (13, 17)])
        );
    }

    #[test]
    fn overlapping_spans_fall_back() {
        // 캐럿 둘이 붙어 있어 구간이 겹친다 → None(주 캐럿만 바꾸는 종전 길).
        assert_eq!(spans("ZZ", &[1, 2], 2, 1, 2), Some(vec![(0, 1), (1, 2)]));
        assert_eq!(spans("ZZZ", &[2, 3], 3, 1, 3), None);
    }
}
