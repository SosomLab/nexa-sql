//! App — 기동 명령 구간(T-583 · 12-27): `startup_cmd_inner`의 갈래를 **원래 순서 그대로** 연속 구간으로 옮긴 것(순수 이동 ·
//!   `return;` → `return true;` · 끝 = `false` = 다음 구간으로). 구간 순서 = `mod.rs`의 호출 순서 · 갈래를 구간 사이로 옮기지 않는다
//!   (조건이 접두보다 좁아 뒤 갈래 · `menu_action`으로 흘러가는 자리가 있다).

use crate::*;

impl App {
    /// 자체 시험이 import 창에서 돌려받은 동작 — 창 안에서 끝나지 않는 둘(다시 살펴보기 · 표 변경)만 실행하고 이름을 남긴다
    /// (시작 · 닫기 · DDL 창은 실행하지 않는다 = 판정은 이름으로).
    fn import_test_action(&mut self, a: crate::import_win::ImportAction) -> &'static str {
        use crate::import_win::ImportAction as A;
        let n = match a {
            A::None => "none",
            A::Paint => "paint",
            A::Start(_) => "start",
            A::Cancel => "cancel",
            A::Close => "close",
            A::ShowDdl(_) => "ddl",
            A::Reinspect => {
                self.import_reinspect();
                "reinspect"
            }
            A::TableChanged(name) => {
                self.import_table_changed(name);
                "table"
            }
        };
        self.import_win.set_test_note(n);
        n
    }

    /// T-583 구간 `sc_findobj_2`(원래 1351~1473줄) — 명령 접두: findobj.clickrow: findobj.click: win.tab: win.focus: findobj.key: status.dump: statusbar.dump: tx.dump: ui.active: settings.export: settings.import: objbk.dump: findobj.filter: findobj.servers: findobj.pick:
    pub(super) fn sc_findobj_2(&mut self, id: &str) -> bool {
        if let Some(n) = id
            .strip_prefix("findobj.clickrow:")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            match self.findobj_win.test_row_point(n) {
                Some((x, y)) => {
                    self.findobj_synth_click(x, y);
                    self.sess.status = format!("findobj.clickrow {n} at {x}/{y}");
                }
                None => self.sess.status = format!("findobj.clickrow {n} = no such row"),
            }
            return true;
        }
        if let Some((x, y)) = id
            .strip_prefix("findobj.click:")
            .and_then(|xy| xy.split_once('/'))
            .and_then(|(x, y)| Some((x.trim().parse::<i32>().ok()?, y.trim().parse::<i32>().ok()?)))
        {
            self.findobj_synth_click(x, y);
            self.sess.status = format!("findobj.click {x}/{y}");
            return true;
        }
        // 자체 시험(T-239 · 12-10): 보조 창 Tab 이동 `win.tab:<창>[:back]`(키 처리와 같은 함수 · OS 입력 아님) ·
        //   포커스 한 줄 `win.focus:<창>:<파일>`(`focus=<칸> focused=<켜진 입력 칸 수>`) — 창 = conn | findobj | import | txlog | license.
        if let Some(rest) = id.strip_prefix("win.tab:") {
            let (win, back) = match rest.split_once(':') {
                Some((w, d)) => (w, d.trim().eq_ignore_ascii_case("back")),
                None => (rest, false),
            };
            match win.trim() {
                "conn" => {
                    // 창의 Tab 고리(키 처리와 같은 길 · 3단계부터 폼이 아니라 창이 먼저 받는다).
                    let _ = self.conn_win.test_tab(back);
                }
                "findobj" => self.findobj_win.test_tab(back),
                "import" => self.import_win.test_tab(back),
                "txlog" => self.txlog_win.test_tab(back),
                "license" => self.license_win.test_tab(back),
                "vars" => self.vars_win.test_tab(back),
                "keys" => self.keys_win.test_tab(back),
                "driver" => self.driver_win.test_tab(back),
                "colors" => self.colors_win.test_tab(back),
                "sqlprev" => self.sqlprev_win.test_tab(back),
                "order" => self.order_win.test_tab(back),
                "profvars" => self.profvars_win.test_tab(back),
                "pathvars" => self.pathvars_win.test_tab(back),
                other => self.sess.status = format!("win.tab: unknown window {other}"),
            }
            return true;
        }
        // 자체 시험(T-239 2단계 · 12-29): 보조 창 키 한 번 `win.key:<창>:<down|space|enter>`(키 처리와 같은 함수 · OS 입력 아님) —
        //   목록이 Tab 정지인 창의 "Tab 전 키 동작 불변 · 버튼 포커스 중 Space" 판정용. 창이 돌려준 동작은 실행하지 않고 상태줄에만 적는다.
        if let Some(rest) = id.strip_prefix("win.key:") {
            if let Some((win, key)) = rest.split_once(':') {
                self.sess.status = match win.trim() {
                    "driver" => {
                        let none = matches!(
                            self.driver_win.test_key(key.trim()),
                            crate::driver_win::DriverWinAction::None
                        );
                        format!("win.key driver {key} action={}", !none)
                    }
                    "order" => {
                        let a = self.order_win.test_key(key.trim());
                        let changed = matches!(a, crate::order_win::OrderWinAction::Changed { .. });
                        if let crate::order_win::OrderWinAction::Changed { key, value } = a {
                            self.order_changed(key, &value);
                        }
                        format!("win.key order {key} changed={changed}")
                    }
                    "import" => {
                        let a = self.import_win.test_key(key.trim());
                        let n = self.import_test_action(a);
                        format!("win.key import {key} action={n}")
                    }
                    "conn" => {
                        // 창이 돌려준 동작은 호스트의 같은 길로(창 사건 처리와 같은 함수).
                        let acts = self.conn_win.test_key(key.trim());
                        let n = acts.len();
                        for a in acts {
                            self.handle_conn_win_action(a);
                        }
                        format!("win.key conn {key} actions={n}")
                    }
                    "findobj" => {
                        // 창 안에서 끝나지 않는 동작은 호스트의 같은 길로(닫기만 실행하지 않고 이름만).
                        let n = match self.findobj_win.test_key(key.trim()) {
                            None => "unhandled",
                            Some(crate::findobj_win::FoAction::None) => "none",
                            Some(crate::findobj_win::FoAction::Close) => "close",
                            Some(a) => {
                                let n = match &a {
                                    crate::findobj_win::FoAction::Search(..) => "search",
                                    crate::findobj_win::FoAction::Stop => "stop",
                                    crate::findobj_win::FoAction::PreviewClick(_) => "previewclick",
                                    crate::findobj_win::FoAction::OpenSource { .. } => "open",
                                    crate::findobj_win::FoAction::Reveal { .. } => "reveal",
                                    _ => "other",
                                };
                                if matches!(n, "search" | "stop" | "previewclick") {
                                    self.findobj_action(a);
                                }
                                n
                            }
                        };
                        self.findobj_win.set_test_note(n);
                        format!("win.key findobj {key} action={n}")
                    }
                    other => format!("win.key: unknown window {other}"),
                };
            }
            return true;
        }
        // 자체 시험(T-239 3단계): 보조 창의 정지 하나를 클릭 `win.click:<창>:<정지 이름>`(마우스 처리와 같은 함수 · OS 입력 아님).
        if let Some(rest) = id.strip_prefix("win.click:") {
            if let Some((win, stop)) = rest.split_once(':') {
                self.sess.status = match win.trim() {
                    "import" => {
                        let a = self.import_win.test_click(stop.trim());
                        let n = self.import_test_action(a);
                        format!("win.click import {stop} action={n}")
                    }
                    "conn" => {
                        let acts = self.conn_win.test_click(stop.trim());
                        let n = acts.len();
                        for a in acts {
                            self.handle_conn_win_action(a);
                        }
                        format!("win.click conn {stop} actions={n}")
                    }
                    "findobj" => match self.findobj_win.test_stop_point(stop.trim()) {
                        Some((x, y)) => {
                            self.findobj_synth_click(x, y);
                            format!("win.click findobj {stop} at {x}/{y}")
                        }
                        None => format!("win.click findobj {stop} = no such stop"),
                    },
                    other => format!("win.click: unknown window {other}"),
                };
            }
            return true;
        }
        if let Some(rest) = id.strip_prefix("win.focus:") {
            if let Some((win, path)) = rest.split_once(':') {
                let text = match win.trim() {
                    "conn" => self.conn_win.focus_dump(),
                    "findobj" => self.findobj_win.focus_dump(),
                    "import" => self.import_win.focus_dump(),
                    "txlog" => self.txlog_win.focus_dump(),
                    "license" => self.license_win.focus_dump(),
                    "vars" => self.vars_win.focus_dump(),
                    "keys" => self.keys_win.focus_dump(),
                    "driver" => self.driver_win.focus_dump(),
                    "colors" => self.colors_win.focus_dump(),
                    "sqlprev" => self.sqlprev_win.focus_dump(),
                    "order" => self.order_win.focus_dump(),
                    "profvars" => self.profvars_win.focus_dump(),
                    "pathvars" => self.pathvars_win.focus_dump(),
                    other => format!("unknown window {other}\n"),
                };
                let _ = std::fs::write(path, text);
            }
            return true;
        }
        if let Some(d) = id.strip_prefix("findobj.key:") {
            let down = d.trim().eq_ignore_ascii_case("down");
            let no = self.findobj_synth_key(down);
            self.sess.status = format!("findobj.key {d} line={no:?}");
            return true;
        }
        // 자체 시험(10-15): 상태줄 글 덤프(`status.dump:<파일>` · 기동 명령들이 상태줄에만 남기는 판정 결과를 파일로).
        if let Some(path) = id.strip_prefix("status.dump:") {
            let _ = std::fs::write(path, &self.sess.status);
            return true;
        }
        // 자체 시험(11-22 · C-1 ahead/behind 판정): 상태줄 **오른쪽 세그먼트** 덤프(`statusbar.dump:<파일>` · `id<탭>글` 한 줄씩 · 없는
        //   세그먼트는 줄도 없다) — 세그먼트는 그릴 때 만들어지므로 다음 프레임이 쓴다(`status.dump`는 왼쪽 안내 글만).
        if let Some(path) = id.strip_prefix("statusbar.dump:") {
            self.status_segs_dump = Some(PathBuf::from(path));
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("tx.dump:") {
            let _ = std::fs::write(path, self.tx_dump());
            return true;
        }
        // 자체 시험(T-224 · 11-21): `ui.active:on|off` = 주 창을 **키 창인 것처럼** 표시한다 — 헤드리스(포커스를 뺏지 않는 시험)에는
        //   `WindowEvent::Focused`가 오지 않아 캐럿 깜빡임 틱(= 부분 프레임의 원천)이 돌지 않는다. 창 포커스 자체는 건드리지 않는다.
        if let Some(v) = id.strip_prefix("ui.active:") {
            self.main_active = v.trim() == "on";
            self.redraw();
            return true;
        }
        // 자체 시험(10-24): 설정 내보내기/가져오기 = 파일 창 없이 같은 길(`settings.export:<파일>` · `settings.import:<파일>`).
        if let Some(path) = id.strip_prefix("settings.export:") {
            self.settings_export_to(Path::new(path));
            return true;
        }
        if let Some(path) = id.strip_prefix("settings.import:") {
            self.settings_import_from(Path::new(path));
            return true;
        }
        if let Some(path) = id.strip_prefix("objbk.dump:") {
            let _ = std::fs::write(path, self.objbk_dump());
            return true;
        }
        if let Some(f) = id.strip_prefix("findobj.filter:") {
            self.findobj_win.test_filter(f);
            return true;
        }
        if let Some(f) = id.strip_prefix("findobj.servers:") {
            self.findobj_win.test_servers(f);
            return true;
        }
        if let Some(n) = id
            .strip_prefix("findobj.pick:")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            let act = self.findobj_win.test_pick(n);
            self.findobj_action(act);
            return true;
        }
        false
    }

    /// T-583 구간 `sc_ui_2`(원래 1474~1607줄) — 명령 접두: sqlprev.dump: objlink.reveal: toast.dump: drivers.check_updates ui.key: editor.inline_dump: config.set: toast.click:
    pub(super) fn sc_ui_2(&mut self, id: &str) -> bool {
        if let Some(path) = id.strip_prefix("sqlprev.dump:") {
            let text = if self.sqlprev_win.is_open() {
                // 적용 미리보기면 안내 줄 다음에 `apply=on|off` 한 줄([적용] 버튼 상태 · 11-28).
                let apply = self
                    .sqlprev_win
                    .apply_state()
                    .map_or_else(String::new, |s| format!("\napply={s}"));
                format!(
                    "{}{apply}\n---\n{}",
                    self.sqlprev_win.note_text(),
                    self.sqlprev_win.text()
                )
            } else {
                "closed".to_string()
            };
            let _ = std::fs::write(path, text);
            return true;
        }
        // ★ 자체 시험(10-01 ㉗): 링크 이름으로 "객체 탐색기에서 보기" · 선택 경로 덤프(`explorer.select`와 접두가 겹치지 않게 `selpath`).
        if let Some(name) = id.strip_prefix("objlink.reveal:") {
            let ok = self.objlink_reveal_named(name);
            self.sess.status = format!("objlink.reveal {name} ok={ok}");
            self.redraw();
            return true;
        }
        // ★ 자체 시험(㉗-k · 메뉴 경로): `objlink.menu:<이름>`(우클릭처럼 열기) · `objlink.resync`(열린 채 재분석 강제) · `objlink.pick:<id>`(항목 확정).
        // 자체 시험(10-12 ④ 재질의 확인): 토스트 덤프 · 버튼 누름(키 주입 없이 실제 동작 id 경로).
        if let Some(path) = id.strip_prefix("toast.dump:") {
            let _ = std::fs::write(path, self.toasts.dump_text());
            return true;
        }
        // ★ 자체 시험(10-27 드라이버 갱신 알림): 기동 갱신 확인을 나이·설치 여부와 무관하게 지금(네트워크 1 GET · 격리 홈에서만 쓴다).
        if id == "drivers.check_updates" {
            self.drivers_check_updates_now();
            return true;
        }
        // ★ 자체 시험(docs/111 · T-339): Ctrl 홀드 흉내(`ui.key:ctrl_down`/`ctrl_up` = 수식키 사건과 같은 길) · 줄 끝 라벨 덤프.
        if let Some(what) = id.strip_prefix("ui.key:") {
            match what {
                "ctrl_down" | "ctrl_up" => {
                    self.primary = what == "ctrl_down";
                    // 시험의 Ctrl 홀드는 지연 없이 켠다(`objlink.hold_ms`는 실제 키 사건에만).
                    self.primary_armed = self.primary;
                    self.primary_chord = false;
                    self.objlink_sync();
                    self.inline_key.clear();
                    self.inline_sync();
                    self.redraw();
                }
                // ★ 키 주입(10-13 · 메뉴 열린 채 키 우선권 V1): `ui.key:down|up|left|right|enter|escape|tab|home|end|pageup|pagedown|
                //   backspace|delete|space` · `ui.key:char:<글자>` · 접두 `shift+`(예 `shift+enter`) — OS 입력이 아니라 앱 안 `route`.
                _ => {
                    let (shift, name) = what
                        .strip_prefix("shift+")
                        .map_or((false, what), |n| (true, n));
                    let now_ms = self.started.elapsed().as_millis() as u64;
                    let key = |k: CtlKey| InputEvent::Key {
                        key: k,
                        shift,
                        primary: false,
                    };
                    let ev = match name {
                        "down" => Some(key(CtlKey::Down)),
                        "up" => Some(key(CtlKey::Up)),
                        "left" => Some(key(CtlKey::Left)),
                        "right" => Some(key(CtlKey::Right)),
                        "enter" => Some(key(CtlKey::Enter)),
                        "escape" | "esc" => Some(key(CtlKey::Escape)),
                        "home" => Some(key(CtlKey::Home)),
                        "end" => Some(key(CtlKey::End)),
                        "pageup" => Some(key(CtlKey::PageUp)),
                        "pagedown" => Some(key(CtlKey::PageDown)),
                        "delete" => Some(key(CtlKey::Delete)),
                        "space" => Some(key(CtlKey::Space)),
                        "tab" => Some(InputEvent::Char { c: '\t', now_ms }),
                        "backspace" => Some(InputEvent::Char { c: '\u{8}', now_ms }),
                        other => other
                            .strip_prefix("char:")
                            .and_then(|c| c.chars().next())
                            .map(|c| InputEvent::Char { c, now_ms }),
                    };
                    if let Some(ev) = ev {
                        self.route(ev);
                        self.redraw();
                    }
                }
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("editor.inline_dump:") {
            let _ = std::fs::write(path, self.inline_dump_text());
            return true;
        }
        // ★ 자체 시험(10-13 · Thin 실시간 전환 V1): `config.set:<키>=<값>` = 설정 창에서 값을 바꾼 것과 같은 길(저장 · `apply_setting` ·
        //   설정 창 갱신) — 설정 창은 별도 창이라 `ui.*` 좌표 명령이 못 닿는다. 빈 값 = 기본값으로.
        if let Some(kv) = id.strip_prefix("config.set:") {
            if let Some((k, v)) = kv.split_once('=') {
                let r = if v.is_empty() {
                    self.settings.reset(k).map(|_| ())
                } else {
                    self.settings.set(k, v).map(|_| ())
                };
                match r {
                    Ok(()) => {
                        self.persist_settings();
                        let _ = self.apply_setting(k);
                        self.prefs_win.refresh(&self.settings);
                        self.log_win.push(LogEntry::new(
                            LogKind::Info,
                            format!("[test] config.set {k} = {v}"),
                        ));
                    }
                    Err(e) => self.log_win.push(LogEntry::new(
                        LogKind::Info,
                        format!("[test] config.set {k} failed: {e}"),
                    )),
                }
            }
            self.redraw();
            return true;
        }
        // `toast.click:<n>` = n번째 카드 본문 클릭(버튼 없는 동작 카드 · 예: 서버 변경 알림 → 비교 탭).
        if let Some(n) = id.strip_prefix("toast.click:") {
            if let Some(a) = n
                .trim()
                .parse()
                .ok()
                .and_then(|i| self.toasts.test_click_card(i))
            {
                self.menu_action(&a);
            }
            self.redraw();
            return true;
        }
        false
    }

    /// T-583 구간 `sc_net`(원래 1608~1730줄) — 명령 접두: toast.action grid.export: log.stat: log.search: log.dump: log.dump_t: objlink.menu: objlink.resync objlink.pick: objlink.dump: net.break: net.break_sess ext.dev_reload run.stop_mute sess.kill net.changed net.suspect: net.heal: health.dump: explorer.selpath: macquit.test: keymap.dump:
    pub(super) fn sc_net(&mut self, id: &str) -> bool {
        if id == "toast.action" {
            if let Some(a) = self.toasts.test_press_button() {
                self.menu_action(&a);
            }
            self.redraw();
            return true;
        }
        // 자체 시험(142차 · 실기 후보 ⓛ″·ⓝ″ 자동 덮기): `grid.export:<파일>` = 결과 그리드 "파일로 내보내기…"를 파일 창 없이 같은 길로
        //   (`result_export_start` · 형식 = 확장자 · xlsx/parquet는 라이선스 게이트 `lic_gate` 그대로 → 게이트 켜짐 = 라이선스 창 · `license.dump`로 판정).
        if let Some(path) = id.strip_prefix("grid.export:") {
            self.result_export_start(Path::new(path));
            return true;
        }
        // 자체 시험(142차 · 실기 후보 ⓞ″): `log.stat:<파일>` = 로그 창 상태 한 줄(`sessions_seen=N session_col=bool` · 세션 열 자동 표시 판정).
        if let Some(path) = id.strip_prefix("log.stat:") {
            let _ = std::fs::write(path, self.log_win.stat());
            return true;
        }
        // 자체 시험(11-22 · T-54): `log.search:<글>` = 로그 창 검색어(빈 글 = 끔) → `log.stat`의 `search=`·`visible=`로 판정.
        if let Some(q) = id.strip_prefix("log.search:") {
            self.log_win.set_search(q);
            return true;
        }
        // 자체 시험용: 창 배율 한 줄(`1` · `1.5` …) — `ui.click:x/y` 의 좌표는 실제 픽셀이라, 고정 좌표 장면은 배율이 100 % 가
        // 아닌 화면(원격 접속 · 고배율 모니터)에서 과녁을 벗어난다(12-30: 새벽 100 % → 저녁 150 % 에서 탭 클릭이 전부 빗나감).
        // 장면이 이 값을 읽어 좌표에 곱한다.
        if let Some(path) = id.strip_prefix("ui.scale:") {
            let _ = std::fs::write(path, format!("{}\n", self.scale));
            return true;
        }
        if let Some(path) = id.strip_prefix("log.dump:") {
            let _ = std::fs::write(path, self.log_win.dump_text());
            return true;
        }
        // 시각 붙은 로그 덤프(중지 지연 측정 · 10-09).
        if let Some(path) = id.strip_prefix("log.dump_t:") {
            let _ = std::fs::write(path, self.log_win.dump_text_timed());
            return true;
        }
        if let Some(name) = id.strip_prefix("objlink.menu:") {
            let ok = self.objlink_menu_named(name);
            self.sess.status = format!("objlink.menu {name} ok={ok}");
            self.redraw();
            return true;
        }
        if id == "objlink.resync" {
            self.objlink_resync_forced();
            self.redraw();
            return true;
        }
        // 자체 시험(T-599 · T-275): `objlink.card:<버튼 id>` = 떠 있는 링크 카드의 버튼을 누른 것과 같은 길(예: `objlink.card:card.rows`).
        if let Some(name) = id.strip_prefix("objlink.card:") {
            let ok = self.objlink_card_named(name);
            if !ok {
                self.sess.status = format!("objlink.card {name} false");
            }
            self.redraw();
            return true;
        }
        if let Some(item) = id.strip_prefix("objlink.pick:") {
            if self.objlink_menu.is_open() {
                self.objlink_menu.close();
                self.objlink_menu_pick(item);
            }
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("objlink.dump:") {
            let text = self.objlink_dump_text();
            let _ = std::fs::write(path, text);
            return true;
        }
        // ★ 자체 시험(docs/107 ② · T-313): 끝점 끊김/복귀 주입 · 레지스트리 덤프(키 주입·네트워크 조작 없이 전파를 본다).
        if let Some(ep) = id.strip_prefix("net.break:") {
            self.health_event(ep, app::health::HealthEvent::Down("test".into()));
            return true;
        }
        // ★ 세션 층 끊김 주입(⑥ · 107 §9-2): 활성 탭 세션 하나만(워커 `Broken{endpoint:false}`와 같은 길 · 끝점·헤더는 그대로).
        if id == "net.break_sess" {
            self.conn_broken("test".into(), false);
            return true;
        }
        // ★ 개발 확장 핫 리로드 훅(T-166 · 11-05): 포커스 복귀와 같은 길(헤드리스 V1용).
        if id == "ext.dev_reload" {
            self.ext_dev_reload();
            return true;
        }
        // 시험 훅(Debug 전용): 다음 ■ 한 번은 드라이버 취소를 보내지 않는다(강제 중지 경로 · 협업 10-09).
        if id == "run.stop_mute" {
            if cfg!(debug_assertions) {
                self.sess.cancel_mute = self.sess.cancel_mute.saturating_add(1);
            }
            return true;
        }
        // `sess.kill` = 활성 탭 세션의 워커 접속을 실제로 떨어뜨림(Debug · 자동 재접속 경로 시험 · 10-09).
        if id == "sess.kill" {
            if cfg!(debug_assertions) {
                self.sess.control(crate::worker::Cmd::KillSession);
            }
            return true;
        }
        if id == "net.changed" {
            // L0 신호 모의 = 실제 처리 함수 그대로(끝점 전부 Suspect + 메타 NetChanged + 다음 실행 preflight).
            self.net_last = None;
            self.net_changed();
            return true;
        }
        if let Some(ep) = id.strip_prefix("net.suspect:") {
            // L0 OS 신호 모의(⑤ 전까지는 시험 훅만) — Alive → Suspect(알림 없음 · 다음 동작이 판정).
            self.health_event(ep, app::health::HealthEvent::NetChanged);
            return true;
        }
        if let Some(ep) = id.strip_prefix("net.heal:") {
            self.health_event(ep, app::health::HealthEvent::Up);
            return true;
        }
        if let Some(path) = id.strip_prefix("health.dump:") {
            let _ = std::fs::write(path, self.health_dump_text());
            return true;
        }
        if let Some(path) = id.strip_prefix("explorer.selpath:") {
            let _ = std::fs::write(path, self.explorer.selected_path());
            return true;
        }
        // ★ 174차 자체 시험(T-14 · 키 주입 0): `keymap.dump:<경로>` = 키맵 파일 요약 · context 행 · context 키의 지금 값 ·
        //   `keymap.try:<조합[;둘째]>@<경로>` = 그 조합이 지금 어느 명령에 걸리는지(실행 안 함 · 덧붙여 씀).
        // ★ 자체 시험(11-30 · 맥 ⌘Q): `macquit.test:menu` = 앱 메뉴 Quit 항목 실행 · `macquit.test:terminate` = `NSApp terminate:`
        //   (키 주입 0 · 다른 OS = fired=false).
        if let Some(kind) = id.strip_prefix("macquit.test:") {
            eprintln!(
                "[macquit] test {kind} fired={}",
                crate::macquit::test_fire(kind)
            );
            return true;
        }
        if let Some(path) = id.strip_prefix("keymap.dump:") {
            let _ = std::fs::write(path, self.keymap_dump());
            return true;
        }
        false
    }

    /// T-583 구간 `sc_focus`(원래 1731~1869줄) — 명령 접두: capture: windows.dump: keymap.try: git.popup: githunk.dump: githunk.revert gutter.menu: focus.dump: focus.type:
    pub(super) fn sc_focus(&mut self, id: &str) -> bool {
        // ★ 헤드리스 캡처(D-436 · T-459): `capture:<png>` = 다음 프레임의 주 창 프레임버퍼를 PNG로(창이 보이든 숨었든 같은 픽셀 ·
        //   OS 캡처 도구(PrintWindow·screencapture·import) 없이 3-OS 동일 · 키 주입 0).
        //   ★ 2차(217차): `capture:<png>@<창 제목 일부>` = 그 **보조 창**의 프레임버퍼(제목 부분 일치 · 대소문자 무시 · 첫 창 · 주 창 제외 ·
        //   Presenter가 present 직전에 떨군다 = `present::request_capture`) · 헤드리스면 `about_to_wait`가 보조 창도 직접 그린다.
        if let Some(spec) = id.strip_prefix("capture:") {
            match spec.rsplit_once('@') {
                Some((path, title)) if !title.trim().is_empty() => {
                    let needle = title.trim().to_ascii_lowercase();
                    let hit = self.capture_windows().into_iter().skip(1).find(|w| {
                        crate::winfocus::title_of(w)
                            .to_ascii_lowercase()
                            .contains(&needle)
                    });
                    match hit {
                        Some(w) => {
                            crate::present::request_capture(w.id(), std::path::PathBuf::from(path));
                            w.request_redraw();
                            self.redraw();
                        }
                        None => eprintln!("[capture] no window titled *{}*", title.trim()),
                    }
                }
                _ => {
                    self.capture_req = Some(std::path::PathBuf::from(spec));
                    self.redraw();
                }
            }
            return true;
        }
        // ★ T-459 2차(217차): 열린 창 목록 덤프 = 헤드리스 기능 점검의 "창 수" 판정(OS는 숨은 창을 못 본다) — `wins=N` 한 줄 +
        //   창마다 `제목\t가로x세로\tvisible|hidden`(주 창이 첫 줄).
        if let Some(path) = id.strip_prefix("windows.dump:") {
            let wins = self.capture_windows();
            let mut out = format!("wins={}\n", wins.len());
            for w in wins {
                let s = w.inner_size();
                let vis = if w.is_visible().unwrap_or(false) {
                    "visible"
                } else {
                    "hidden"
                };
                out.push_str(&format!(
                    "{}\t{}x{}\t{vis}\n",
                    crate::winfocus::title_of(w),
                    s.width,
                    s.height
                ));
            }
            let _ = std::fs::write(path, out);
            return true;
        }
        if let Some((chords, path)) = id
            .strip_prefix("keymap.try:")
            .and_then(|r| r.split_once('@'))
        {
            let line = self.keymap_try(chords);
            let prev = std::fs::read_to_string(path).unwrap_or_default();
            let _ = std::fs::write(path, prev + &line);
            return true;
        }
        // ★ 자체 시험(10-01 ㉗-j): 활성 탭에 파일 내용을 붙여 넣는다(사용자 재현 순서 "새 편집창 → 쿼리 붙여넣기" · 키 주입 0).
        // ★ 자체 시험(T-115 판정용 · 11-23): `editor.key:Enter` = 활성 편집기에 Enter 키 사건(자동 들여쓰기 길 — 붙여넣기는 그 길을
        //   타지 않는다). 주입이 아니라 컨트롤에 사건을 직접 준다(OS 입력 0).
        // ★ 자체 시험(T-516 판정용 · 11-23): `focus.dump:<파일>` = 키 포커스 상태 한 벌 · `focus.type:<글>` = **지금 키를 받는
        //   글 상자**(`focused_textbox` — IME 확정 글자와 같은 길)에 글자 사건을 준다(`editor.paste`·`editor.key`는 활성 편집기에
        //   바로 주므로 포커스가 엉뚱한 곳에 남은 결함을 못 본다). OS 입력 0.
        // ★ 자체 시험(D-520 판정용 · 11-23): `git.popup:<줄 1기준>` = 그 줄의 덩어리 팝업 · `githunk.dump:<파일>` = 팝업 상태 ·
        //   `githunk.revert` = 팝업 [되돌리기] 버튼을 누른 것과 같은 함수 · `gutter.menu:<줄 1기준>` = 거터 우클릭 메뉴(항목은
        //   `toolbar.menudump` · 고르기는 `toolbar.pick:bmg.git_revert`). 좌표 주입 없이 사용자 경로의 함수를 그대로 부른다.
        if let Some(n) = id.strip_prefix("git.popup:") {
            let line = n.trim().parse::<usize>().unwrap_or(1).saturating_sub(1);
            let ed = self.editors.editor_bounds();
            let lh = self.editors.cur().line_h().max(1);
            let p = Point {
                x: ed.x + 2,
                y: ed.y + lh * (line as i32) + lh / 2,
            };
            self.git_hunk_open(line, p);
            return true;
        }
        if let Some(path) = id.strip_prefix("githunk.dump:") {
            let _ = std::fs::write(path, self.githunk.dump());
            return true;
        }
        if id == "githunk.revert" {
            if self.githunk.is_open() {
                self.git_hunk_revert_click();
            }
            return true;
        }
        if let Some(n) = id.strip_prefix("gutter.menu:") {
            let line = n.trim().parse::<usize>().unwrap_or(1).saturating_sub(1);
            let ed = self.editors.editor_bounds();
            let lh = self.editors.cur().line_h().max(1);
            let p = Point {
                x: ed.x + 2,
                y: ed.y + lh * (line as i32) + lh / 2,
            };
            self.open_bm_gutter_menu_at(Some(line), p);
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("focus.dump:") {
            let target = match self.focus {
                Focus::Editor if self.ext_view_active() => "ext_view",
                Focus::Editor if self.ai_view_active() || self.ai.side_focus => "ai_view",
                Focus::Editor => "editor",
                _ => "other",
            };
            let out = format!(
                "focus={:?}
side_focus={}
side_on={}
ai_view_tab={}
editor_focused={}
key_target={}
tab={}
",
                self.focus,
                self.ai.side_focus,
                self.ai_side_on(),
                self.ai_view_active(),
                self.editors.cur().is_focused(),
                target,
                self.editors.active(),
            );
            let _ = std::fs::write(path, out);
            return true;
        }
        if let Some(text) = id.strip_prefix("focus.type:") {
            let mut inv = nexa_ctl::Invalidations::default();
            if let Some(tb) = self.focused_textbox() {
                for c in text.chars().filter(|c| !c.is_control()) {
                    tb.on_event(&nexa_ctl::InputEvent::Char { c, now_ms: 0 }, &mut inv);
                }
            }
            self.redraw();
            return true;
        }
        false
    }

    /// T-583 구간 `sc_explorer`(원래 1870~2005줄) — 명령 접두: editor.key: editor.deco.dump: editor.paste: session.bind: explorer.dbsizes explorer.menu explorer.rowpt: explorer.pick: search.run: search.dump: search.replace_all:
    pub(super) fn sc_explorer(&mut self, id: &str) -> bool {
        if id == "editor.key:Enter" {
            let mut inv = nexa_ctl::Invalidations::default();
            self.editors.cur_mut().on_event(
                &nexa_ctl::InputEvent::Key {
                    key: nexa_ctl::Key::Enter,
                    shift: false,
                    primary: false,
                },
                &mut inv,
            );
            self.redraw();
            return true;
        }
        // ★ 자체 시험(T-166 ② · docs/131): `editor.deco.dump:<파일>` = 활성 편집기의 장식 층을 파일에 — 머리 `layers=N spans=M` +
        //   층마다 `<열쇠>|<모양>|<색>|a-b,a-b,…`(본문의 지금 판 기준 = 편집을 따라 옮긴 뒤).
        if let Some(path) = id.strip_prefix("editor.deco.dump:") {
            let layers = self.editors.cur().decorations();
            let total: usize = layers.iter().map(|l| l.spans.len()).sum();
            let mut out = format!("layers={} spans={total}\n", layers.len());
            for l in &layers {
                let spans: Vec<String> = l.spans.iter().map(|(a, e)| format!("{a}-{e}")).collect();
                out.push_str(&format!(
                    "{}|{:?}|{}|{}\n",
                    l.key,
                    l.style.kind,
                    l.style.color.label(),
                    spans.join(",")
                ));
            }
            let _ = std::fs::write(path, out);
            return true;
        }
        // ★ 자체 시험(T-166 · docs/131 §7 지표 `deco.sync_5k_us` · `scripts/perf.sh` deco 단계): `editor.deco.bench:<N>:<파일>` =
        //   N번 { 캐럿 자리에 한 글자 넣기 → 장식을 본문의 지금 판에 맞추는 시간 } — `decoration_count("")`는 sync 뒤 범위 수를
        //   세므로 같은 호출을 바로 한 번 더 불러(sync 없음 = 세기만) 그 몫을 따로 적는다. 파일 한 줄 =
        //   `spans=<M> n=<N> min_us=<sync+세기> med_us=<…> count_only_min_us=<세기만>`.
        // ★ 자체 시험(T-166 · 위 bench의 재료): `editor.deco.seed:<M>` = 활성 편집기에 장식 범위 M개(세 글자마다 두 글자 `[3i, 3i+2)` ·
        //   층 `bench:seed`)를 직접 얹는다 — 확장을 거치지 않는다(예제 확장은 약 5,000줄 문서에서 사건 연료가 바닥나 범위를 못 만든다).
        //   본문이 3M 글자보다 짧으면 넘는 범위는 버려진다(bench의 `spans=`로 확인).
        if let Some(m) = id.strip_prefix("editor.deco.seed:") {
            let m = m.parse::<usize>().unwrap_or(0).min(100_000);
            let spans: Vec<(usize, usize)> = (0..m).map(|i| (3 * i, 3 * i + 2)).collect();
            let style = nexa_ctl::edit::DecoStyle {
                kind: nexa_ctl::edit::DecoKind::Fill,
                color: nexa_ctl::edit::DecoColor::Warn,
            };
            self.editors
                .cur_mut()
                .set_decorations("bench:seed", style, spans);
            self.redraw();
            return true;
        }
        if let Some(rest) = id.strip_prefix("editor.deco.bench:") {
            if let Some((n, path)) = rest.split_once(':') {
                let n = n.parse::<usize>().unwrap_or(1).clamp(1, 1000);
                let (mut sync_ns, mut count_ns) = (Vec::with_capacity(n), Vec::with_capacity(n));
                let mut spans = 0;
                for _ in 0..n {
                    let mut inv = nexa_ctl::Invalidations::default();
                    self.editors.cur_mut().paste("x", &mut inv);
                    let t = std::time::Instant::now();
                    spans = self.editors.cur().decoration_count("");
                    sync_ns.push(t.elapsed().as_nanos());
                    let t = std::time::Instant::now();
                    let _ = self.editors.cur().decoration_count("");
                    count_ns.push(t.elapsed().as_nanos());
                }
                sync_ns.sort_unstable();
                count_ns.sort_unstable();
                let us = |ns: u128| ns as f64 / 1000.0;
                let out = format!(
                    "spans={spans} n={n} min_us={:.1} med_us={:.1} count_only_min_us={:.1}\n",
                    us(sync_ns[0]),
                    us(sync_ns[n / 2]),
                    us(count_ns[0])
                );
                let _ = std::fs::write(path, out);
                self.redraw();
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("editor.paste:") {
            if let Ok(text) = std::fs::read_to_string(path) {
                let mut inv = nexa_ctl::Invalidations::default();
                self.editors.cur_mut().paste(&text, &mut inv);
                self.redraw();
            }
            return true;
        }
        // ★ 자체 시험(10-01 ㉗-h): 활성 탭을 이미 열린 공유 연결로 묶는다(탭 표식 메뉴에서 연결을 고른 것과 같은 길 `sess.use:<세션>`).
        if let Some(name) = id.strip_prefix("session.bind:") {
            let spec = Vault::open_default()
                .ok()
                .and_then(|v| v.get(name).ok().flatten());
            let sid = spec.as_ref().and_then(|sp| {
                self.all_sess()
                    .find(|s| {
                        !s.closing
                            && !s.is_private()
                            && s.spec
                                .as_ref()
                                .is_some_and(|h| crate::worker::same_server(h, sp))
                    })
                    .map(|s| s.id)
            });
            match sid {
                Some(sid) => {
                    let tab = self.editors.active_id();
                    self.badge_pick(tab, &format!("sess.use:{sid}"));
                    self.sess.status = format!("session.bind {name} → #{sid}");
                }
                None => self.sess.status = format!("session.bind {name}: no such shared session"),
            }
            self.redraw();
            return true;
        }
        // ★ 자체 시험(10-01 ㉕): DB 용량을 우클릭 없이 청한다(= 메뉴 "용량 확인"과 같은 길).
        if id == "explorer.dbsizes" {
            self.explorer.request_db_sizes();
            self.redraw();
            return true;
        }
        if let Some(rest) = id.strip_prefix("explorer.menu") {
            // 행 번호 또는 라벨 경로(`explorer.expand/select`와 같은 풀이 · 10-11 119차 성능 s11이 라벨을 쓴다).
            let arg = rest.trim_start_matches(':');
            let row = match arg.parse::<usize>() {
                Ok(r) => Some(r),
                Err(_) => self.explorer.visible_row_by_label(arg),
            };
            let ok = row.is_some_and(|r| self.explorer.capture_menu(r));
            self.sess.status = format!("explorer.menu row={arg} opened={ok}");
            self.redraw();
            return true;
        }
        // 자체 시험(10-15 노드 DnD): `explorer.rowpt:<라벨|행>:<파일>` = 그 줄의 창 좌표 `x y`(`ui.down/move/up`에 넣는다).
        if let Some(rest) = id.strip_prefix("explorer.rowpt:") {
            // 첫 `:`에서 가른다(경로에 `D:`가 있다).
            let (arg, path) = rest.split_once(':').unwrap_or((rest, ""));
            let row = match arg.parse::<usize>() {
                Ok(r) => Some(r),
                Err(_) => self.explorer.visible_row_by_label(arg),
            };
            let pt = row.and_then(|r| self.explorer.row_point(r));
            let text = pt.map_or("none".to_string(), |p| format!("{} {}", p.x, p.y));
            if path.is_empty() {
                self.sess.status = format!("explorer.rowpt {arg} = {text}");
            } else {
                let _ = std::fs::write(path, text);
            }
            return true;
        }
        if let Some(pick) = id.strip_prefix("explorer.pick:") {
            let ok = self.explorer.capture_pick(pick);
            if ok {
                // 메뉴 항목이 만든 동작(삭제 창 요청 · Generate SQL …)을 바로 거둔다 — 실제 클릭 길과 같게(10-15 · 삭제 창 E2E).
                self.explorer_actions();
                self.sess.status = format!("explorer.pick {pick}: ok");
            } else {
                self.sess.status = format!("explorer.pick {pick}: no menu and no selected row");
            }
            self.redraw();
            return true;
        }
        // 자체 시험용: 파일 검색 패널에 검색어를 넣고 실행(`search.run:<글>` · 제외 로그 캡처 09-23).
        if let Some(q) = id.strip_prefix("search.run:") {
            // `검색어|범위` — 범위 상자 글까지(쉼표는 명령 구분자라 범위 안에서는 `;`로 적고 여기서 콤마로 바꾼다).
            let (q, w) = match q.split_once('|') {
                Some((q, w)) => (q, Some(w.replace(';', ","))),
                None => (q, None),
            };
            self.search.run_query(q, w.as_deref());
            self.redraw();
            return true;
        }
        // ★ T-81d(10-30 · 자체 시험): 검색 결과·바꾸기 줄 덤프(`search.dump:<파일>`) · 바꾸기 줄 열고 포커스(`search.replace_focus`) ·
        //   상태줄 들여쓰기 팝업 열기(`indent.menu` · 캡처용).
        if let Some(path) = id.strip_prefix("search.dump:") {
            let _ = std::fs::write(path, self.search.dump_text());
            return true;
        }
        // 자체 시험(D-598): [모두 바꾸기]를 누른 것과 같다(`search.replace_all:<바꿀 글>` · 쓰기 전 원본은 격리 홈의 백업으로).
        if let Some(with) = id.strip_prefix("search.replace_all:") {
            self.search_replace_all(with);
            return true;
        }
        false
    }
}
