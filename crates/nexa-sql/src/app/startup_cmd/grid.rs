//! App — 기동 명령 구간(T-583 · 12-27): `startup_cmd_inner`의 갈래를 **원래 순서 그대로** 연속 구간으로 옮긴 것(순수 이동 ·
//!   `return;` → `return true;` · 끝 = `false` = 다음 구간으로). 구간 순서 = `mod.rs`의 호출 순서 · 갈래를 구간 사이로 옮기지 않는다
//!   (조건이 접두보다 좁아 뒤 갈래 · `menu_action`으로 흘러가는 자리가 있다).

use crate::*;

impl App {
    /// T-583 구간 `sc_prefs`(원래 48~134줄) — 명령 접두: prefs.filter: ext.effects: colors.open: colors.op: colors.dump: prefs.dump: prefs.paint prefs.query: prefs.goto: prefs.browse:
    pub(super) fn sc_prefs(&mut self, id: &str) -> bool {
        // `conn.edit:<프로필>` = 로그인 창의 상세 폼을 그 프로필로 열고 두 칸을 바꾼 상태로(필수·바뀜 표식 캡처).
        // 자체 캡처용: 이름 바꾸기 입력 상자를 키 없이 연다(`tab.rename` = 편집기 탭 · `result.rename` = 결과 탭).
        // 자체 캡처용: 설정의 "찾아보기…"를 키·마우스 없이 누른다(`prefs.browse:<폴더 설정 키>`).
        // 자체 시험(10-11): 설정 창 "변경" 보기 켜기/끄기 · 카드 키 덤프(`prefs.filter:changed|all` · `prefs.dump:<파일>`).
        if let Some(mode) = id.strip_prefix("prefs.filter:") {
            self.prefs_win.set_changed_only(mode == "changed");
            self.prefs_win.redraw();
            return true;
        }
        // 자체 시험(11-22 · 무지개 괄호 색 조사): `ext.effects:<파일>` = 활성 확장별 괄호 효과(없으면 none)·WASM 응답 요약 +
        //   편집기에 마지막으로 내려간 괄호 옵션 한 줄(`editors bracket=[…]`).
        if let Some(path) = id.strip_prefix("ext.effects:") {
            let off = self.ext_disabled();
            let mut out = self.extensions.effects_dump(&self.settings, &off);
            out.push_str(&format!(
                "editors bracket=[{}]
",
                self.editors.bracket_opts_dump()
            ));
            let _ = std::fs::write(path, out);
            return true;
        }
        // 자체 시험(11-22 · T-119): 색 창 — `colors.open:<설정 키>`(설정 창 [선택…]과 같은 길 · 색 목록 키면 목록 모드) ·
        //   `colors.op:<add|del|up|down|sel:N|set:#hex>`(목록 버튼·패널과 같은 길 → 설정 저장·적용) · `colors.dump:<파일>`.
        if let Some(key) = id.strip_prefix("colors.open:") {
            self.colors_open_for(key);
            return true;
        }
        if let Some(op) = id.strip_prefix("colors.op:") {
            let act = self.colors_win.list_op(op, &self.theme);
            self.colors_apply(act);
            return true;
        }
        if let Some(path) = id.strip_prefix("colors.dump:") {
            let _ = std::fs::write(path, self.colors_win.dump());
            return true;
        }
        if let Some(path) = id.strip_prefix("prefs.dump:") {
            let _ = std::fs::write(path, self.prefs_win.dump_text());
            return true;
        }
        // ★ 11-10 계측: `prefs.paint` = 설정 창을 지금 한 번 그린다(헤드리스 창은 다시 그리기 사건이 안 와 `[prefs] paint` 줄이 안 찍힘).
        if id == "prefs.paint" {
            if self.prefs_win.window().is_some() {
                let ui_px = self.settings.font_px("ui.font_size");
                let mono_px = self.settings.font_px("editor.font_size");
                self.prefs_win
                    .paint(&self.ui_font, &self.theme, ui_px, &self.mono_font, mono_px);
            }
            return true;
        }
        // ★ 11-10 계측: `prefs.query:<q>` = 열린 설정 창에 검색어를 넣어 `rebuild_cards`를 한 번 돌린다(닫혀 있으면 열며) · 뒤에
        //   `prefs.dump:`로 `perf rebuild_us=…`를 읽는다.
        if let Some(q) = id.strip_prefix("prefs.query:") {
            if self.prefs_win.window().is_some() {
                self.prefs_win.preset_query(q);
                self.prefs_win.redraw();
            } else {
                self.prefs_query = Some(q.to_string());
                self.open_prefs = true;
            }
            return true;
        }
        // ★ T-278(10-30 · 캡처 자동화): `prefs.goto:<키>` = 설정 창을 그 키의 분류로 열고 카드를 맨 위로 스크롤(이미 열려 있으면 바로).
        if let Some(key) = id.strip_prefix("prefs.goto:") {
            if let Some(e) = nsql_settings::entry(key) {
                if self.prefs_win.window().is_some() {
                    self.prefs_win.focus_key(e.key, e.cat);
                } else {
                    self.prefs_focus = Some((e.key, e.cat));
                    self.open_prefs = true;
                }
            }
            return true;
        }
        if let Some(key) = id.strip_prefix("prefs.browse:") {
            if let Some(k) = nsql_settings::entry(key).map(|e| e.key) {
                self.file_purpose = FilePurpose::SettingFolder(k);
                self.folder_start = self
                    .settings
                    .get(k)
                    .map(PathBuf::from)
                    .filter(|p| p.is_dir());
                self.open_file_dlg = Some(PickerMode::Folder);
            }
            return true;
        }
        false
    }

    /// T-583 구간 `sc_ui_1`(원래 135~271줄) — 명령 접두: ui. explorer.expand explorer.filter: explorer.desc: explorer.dump: explorer.header: explorer.select details.dump: palette.query: palette.dump: file.save_as:
    pub(super) fn sc_ui_1(&mut self, id: &str) -> bool {
        // 자체 캡처용: 탐색기 우클릭 메뉴(`explorer.menu[:n]` = n번째 보이는 줄) · 항목 고르기(`explorer.pick:<id>`).
        // 자체 시험용: **앱 안에서** 마우스 사건을 만든다(`ui.move:x/y` · `ui.click:x/y` · `ui.rclick:x/y` — 창 좌표 · 장치 픽셀 · 쉼표는 명령 구분자라 못 쓴다).
        //   OS 입력 주입이 아니다 — 사용자의 커서·포커스·전경 창을 건드리지 않고, 실제 입력과 같은 `route` 경로를 그대로 탄다.
        if let Some((kind, xy)) = id
            .strip_prefix("ui.")
            .and_then(|r| r.split_once(':'))
            .filter(|(k, _)| {
                matches!(
                    *k,
                    "move"
                        | "click"
                        | "dclick"
                        | "sclick"
                        | "cclick"
                        | "rclick"
                        | "wheel"
                        | "hwheel"
                        | "down"
                        | "up"
                )
            })
        {
            let mut it = xy
                .split(['/', 'x'])
                .map(|v| v.trim().parse::<i32>().unwrap_or(0));
            let (x, y) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
            // `ui.wheel:x/y/delta` · `ui.hwheel:x/y/delta` = 커서 아래로 휠 사건(가로 스크롤 결함 재현 · 09-22).
            let delta = it.next().unwrap_or(120);
            self.cursor = (x, y);
            self.route(InputEvent::MouseMove { x, y });
            match kind {
                "wheel" => self.route(InputEvent::Wheel { delta }),
                "hwheel" => self.route(InputEvent::HWheel { delta }),
                "click" | "dclick" | "sclick" | "cclick" => {
                    // `sclick` = Shift+클릭 · `cclick` = Ctrl/⌘+클릭(동시 편집 탭 선택 캡처 · 09-22) ·
                    // `dclick` = 더블클릭(같은 자리 두 번 · 프로젝트 탐색기의 정식 탭 열기 캡처).
                    let times = if kind == "dclick" { 2 } else { 1 };
                    for _ in 0..times {
                        self.route(InputEvent::MouseDown {
                            x,
                            y,
                            shift: kind == "sclick",
                            primary: kind == "cclick",
                        });
                        self.route(InputEvent::MouseUp { x, y });
                    }
                }
                "rclick" => self.route(InputEvent::RightDown { x, y }),
                // `ui.down:x/y` · `ui.up:x/y` = 누름/놓음 분리(드래그 선택 = down → move ×n → up · 조건 바 캡처 시험 · 10-06).
                "down" => self.route(InputEvent::MouseDown {
                    x,
                    y,
                    shift: false,
                    primary: false,
                }),
                "up" => self.route(InputEvent::MouseUp { x, y }),
                _ => {}
            }
            self.redraw();
            return true;
        }
        // 자체 시험용(83 · 09-25): 줄 펼치기 · 트리 덤프 · SQL Preview 덤프(키 주입 없이 구조·생성 결과를 파일로 확인).
        if let Some(rest) = id.strip_prefix("explorer.expand") {
            let arg = rest.trim_start_matches(':');
            // 행 번호 또는 라벨 경로(`DB/Tables` · `Tables` · 101 E2E) — 보이는 행 기준.
            let ok = match arg.parse::<usize>() {
                Ok(row) => self.explorer.capture_expand(row),
                Err(_) => self.explorer.capture_expand_label(arg),
            };
            let row = arg;
            self.sess.status = format!("explorer.expand row={row} ok={ok}");
            self.redraw();
            return true;
        }
        if let Some(q) = id.strip_prefix("explorer.filter:") {
            self.explorer.set_filter_text(q);
            self.redraw();
            return true;
        }
        // 설명 포함 토글(10-15 · E2E): `explorer.desc:on|off` = 설정 `explorer.search_desc`를 그 값으로(필터 틀 토글과 같은 길).
        if let Some(v) = id.strip_prefix("explorer.desc:") {
            let on = matches!(v.trim(), "on" | "true" | "1");
            let _ = self
                .settings
                .set("explorer.search_desc", if on { "on" } else { "off" });
            let _ = self.apply_setting("explorer.search_desc");
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("explorer.dump:") {
            let _ = std::fs::write(path, self.explorer.dump_rows());
            return true;
        }
        // 서버 헤더 덤프(`explorer.header:<파일>` · `라벨|연결 N개 · 전용 M` 한 줄씩 · 10-13 전용 세션 E2E).
        if let Some(path) = id.strip_prefix("explorer.header:") {
            let _ = std::fs::write(path, self.explorer.dump_headers());
            return true;
        }
        if let Some(rest) = id.strip_prefix("explorer.select") {
            // 행 번호 또는 라벨 경로(`explorer.expand`와 같은 풀이 · 10-11: 콜론 꼴 `explorer.select:3`이 조용히 무시되던 결함).
            let arg = rest.trim_start_matches(':');
            let ok = match arg.parse::<usize>() {
                Ok(row) => self.explorer.capture_select(row),
                Err(_) => self.explorer.capture_select_label(arg),
            };
            if std::env::var_os("NSQL_TRACE_META").is_some() {
                eprintln!(
                    "[detail] explorer.select {arg} ok={ok} target={:?}",
                    self.explorer.selected_target().map(|t| t.key())
                );
            }
            if ok {
                self.explorer_actions();
                self.redraw();
            }
            self.sess.status = format!("explorer.select row={arg} ok={ok}");
            return true;
        }
        if let Some(path) = id.strip_prefix("details.dump:") {
            let _ = std::fs::write(path, self.objdetail.text());
            return true;
        }
        // 자체 시험(Goto Anything 10-07): 팔레트 입력란 글 넣기 · 목록 덤프(`mode query rows sel` + 보이는 행 id\t라벨).
        if let Some(q) = id.strip_prefix("palette.query:") {
            self.palette.set_query(q);
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("palette.dump:") {
            let _ = std::fs::write(path, self.palette.dump());
            return true;
        }
        // 활성 탭을 그 경로로 저장(자체 시험 · T-299 ① 색인 즉시 반영 확인 · 10-07).
        if let Some(p) = id.strip_prefix("file.save_as:") {
            self.save_to(std::path::Path::new(p));
            return true;
        }
        false
    }

    /// T-583 구간 `sc_grid_1`(원래 272~405줄) — 명령 접두: editor.tabhist: palette.pick: compare.dump: explorer.stat: grid.edit.set: grid.copy: grid.edit.cmd: grid.edit.load: cellview.open: cellview.mode: cellview.null: cellview.dump: cellview.save: grid.select:
    pub(super) fn sc_grid_1(&mut self, id: &str) -> bool {
        // 탭 이동 기록 덤프(10-07 · 오래된 것 → 최근 · `id\t제목` 줄).
        if let Some(path) = id.strip_prefix("editor.tabhist:") {
            let out: String = self
                .editors
                .tab_history()
                .iter()
                .map(|(id, t)| format!("{id}\t{t}\n"))
                .collect();
            let _ = std::fs::write(path, out);
            return true;
        }
        // 결과 n번째 행을 Enter처럼 고른다(협업 V1 "Ctrl+P 결과를 여는 기동 명령" · 키 주입 0).
        if let Some(n) = id.strip_prefix("palette.pick:") {
            let i = n.trim().parse::<usize>().unwrap_or(0);
            if let Some(pid) = self.palette.pick_row(i) {
                self.palette.close();
                self.ime_refresh();
                self.menu_action(&pid);
                self.redraw();
            }
            return true;
        }
        // 자체 시험(T-283): 마지막 비교 결과 `same=… hunks=… name=…`.
        if let Some(path) = id.strip_prefix("compare.dump:") {
            self.compare_dump(path);
            return true;
        }
        if let Some(path) = id.strip_prefix("explorer.stat:") {
            let _ = std::fs::write(path, self.explorer.stat_text());
            return true;
        }
        // ★ 자체 시험(그리드 편집 · docs/87 §9 E-3 · 키 주입 0): `grid.edit.set:<행>,<열>,<글>` · `grid.edit.cmd:<id>` · `grid.dump:<파일>`.
        if let Some(rest) = id.strip_prefix("grid.edit.set:") {
            // 기동 명령 목록이 쉼표로 나뉘므로 여기 구분자는 `;` — `grid.edit.set:<행>;<열>;<글>`.
            let mut it = rest.splitn(3, ';');
            let r = it.next().and_then(|v| v.trim().parse::<usize>().ok());
            let c = it.next().and_then(|v| v.trim().parse::<usize>().ok());
            let text = it.next().unwrap_or("");
            if let (Some(r), Some(c)) = (r, c) {
                let ok = self.grid.set_cell_for_test(r, c, text);
                self.sess.status = format!("grid.edit.set {r},{c} ok={ok}");
                self.after_grid_event();
                self.redraw();
            }
            return true;
        }
        // ★ 144차 자체 시험(10-27 · 클립보드를 덮지 않는다): `grid.copy:<메뉴 id>:<파일>` = 우클릭 메뉴 항목(`copy_h_tab` · `copy_hdr_comma` …)을
        //   고른 것과 같은 길로 복사 글을 만들어 **파일에** 쓴다(OS 클립보드 ✗ · 61 §2-4).
        if let Some(rest) = id.strip_prefix("grid.copy:") {
            if let Some((mid, path)) = rest.split_once(':') {
                self.grid.menu_pick(mid);
                let (text, n) = self.grid.take_copy().unwrap_or_default();
                let _ = std::fs::write(
                    path,
                    format!(
                        "id={mid}
cells={n}
{text}"
                    ),
                );
                self.sess.status = format!("grid.copy {mid} cells={n}");
            }
            self.redraw();
            return true;
        }
        if let Some(cmd) = id.strip_prefix("grid.edit.cmd:") {
            let ok = self.grid.edit_command(cmd);
            self.sess.status = format!("grid.edit.cmd {cmd} ok={ok}");
            self.after_grid_event();
            self.redraw();
            return true;
        }
        // 자체 시험(87 §5): 파일에서 셀에 넣기 `grid.edit.load:<행>;<열>;<파일>` · 값 창 `cellview.open:<행>;<열>` ·
        //   `cellview.mode:<text|hex|image>` · `cellview.dump:<파일>` · `cellview.save:<파일>`.
        if let Some(rest) = id.strip_prefix("grid.edit.load:") {
            let parts: Vec<&str> = rest.splitn(3, ';').collect();
            if let (Some(r), Some(c), Some(f)) = (
                parts.first().and_then(|s| s.parse::<usize>().ok()),
                parts.get(1).and_then(|s| s.parse::<usize>().ok()),
                parts.get(2),
            ) {
                self.grid.select_cell_for_test(r, c);
                self.cell_load_file_at(r, c, std::path::Path::new(f));
                self.after_grid_event();
                self.redraw();
            }
            return true;
        }
        if let Some(rest) = id.strip_prefix("cellview.open:") {
            let mut it = rest.split(';').filter_map(|s| s.parse::<usize>().ok());
            if let (Some(r), Some(c)) = (it.next(), it.next()) {
                self.grid.select_cell_for_test(r, c);
                self.grid.edit_command("grid.edit.view_value");
                self.after_grid_event();
                self.redraw();
            }
            return true;
        }
        if let Some(m) = id.strip_prefix("cellview.mode:") {
            let mode = match m {
                "hex" => sqlprev_win::ValueMode::Hex,
                "image" => sqlprev_win::ValueMode::Image,
                _ => sqlprev_win::ValueMode::Text,
            };
            self.sqlprev_win.set_mode(mode);
            return true;
        }
        // ★ 값 상태 3택(설계 B · 10-12): `cellview.null:<null|empty|value>` — 버튼과 같은 길 · `cellview.apply` = [셀에 반영].
        if let Some(k) = id.strip_prefix("cellview.null:") {
            let k = match k {
                "null" => sqlprev_win::Nullness::Null,
                "empty" => sqlprev_win::Nullness::Empty,
                _ => sqlprev_win::Nullness::Value,
            };
            self.sqlprev_win.set_nullness(k);
            return true;
        }
        if let Some(path) = id.strip_prefix("cellview.dump:") {
            let _ = std::fs::write(path, self.sqlprev_win.dump_value());
            return true;
        }
        if let Some(path) = id.strip_prefix("cellview.save:") {
            let _ = std::fs::write(path, self.sqlprev_win.value_bytes());
            return true;
        }
        if let Some(rest) = id.strip_prefix("grid.select:") {
            if let Some((r, c)) = rest.split_once(';') {
                if let (Ok(r), Ok(c)) = (r.trim().parse::<usize>(), c.trim().parse::<usize>()) {
                    self.grid.select_cell_for_test(r, c);
                    self.redraw();
                }
            }
            return true;
        }
        false
    }

    /// T-583 구간 `sc_grid_2`(원래 406~544줄) — 명령 접두: grid.addfilter: grid.rmfilter: grid.fetch_all grid.sort: grid.page: grid.funnel: grid.vpick: grid.vpick.toggle: grid.cond: grid.cond.run grid.cond.dump: grid.cond.pick: grid.vpick.all grid.vpick.add grid.vpick.apply grid.vpick.server grid.vpick.dump: grid.reveal:
    pub(super) fn sc_grid_2(&mut self, id: &str) -> bool {
        // 자체 시험(T-181 필터 줄): `grid.addfilter:<열 번호>;<연산 코드>;<값>` = 키·마우스 없이 술어 추가 ·
        // `grid.rmfilter:<열 번호>` = 칩의 ×와 같은 길 · `grid.chips:<파일>` = 필터 줄 칩 글 덤프(줄이 없으면 빈 파일).
        if let Some(rest) = id.strip_prefix("grid.addfilter:") {
            let mut it = rest.splitn(3, ';');
            if let (Some(c), Some(op)) = (it.next(), it.next()) {
                if let (Ok(c), Some(op)) =
                    (c.trim().parse::<usize>(), grid::FilterOp::parse(op.trim()))
                {
                    self.grid
                        .add_filter(c, op, it.next().unwrap_or_default().to_string());
                    // 칩 ×·메뉴 길과 같게 요청(채움 페치 · 승격)을 바로 걷는다.
                    self.after_grid_event();
                    self.redraw();
                }
            }
            return true;
        }
        if let Some(c) = id
            .strip_prefix("grid.rmfilter:")
            .and_then(|c| c.trim().parse::<usize>().ok())
        {
            self.grid.remove_filter(c);
            self.after_grid_event();
            self.redraw();
            return true;
        }
        // 자체 시험(T-181 후속 · 값 목록 팝업): `grid.funnel:<열 번호>` = 깔때기 클릭 · `grid.vpick:<글>` = 검색 상자 글 ·
        // `grid.vpick.toggle:<n>` = 보이는 n번째 값 토글 · `grid.vpick.apply` = [적용] · `grid.vpick.dump:<파일>` = 팝업 상태 덤프.
        // `grid.fetch_all` = 도구줄 ⇊(나머지 이어 받기) · `grid.sort:<열>` = 열 머리 클릭 정렬 토글 — 자체 시험(증분 표시 V1 · 10-09).
        if id == "grid.fetch_all" {
            self.grid.request_fetch_all();
            self.redraw();
            return true;
        }
        if let Some(c) = id
            .strip_prefix("grid.sort:")
            .and_then(|c| c.trim().parse::<usize>().ok())
        {
            self.grid.sort_by_col_cmd(c);
            self.redraw();
            return true;
        }
        // `grid.page:<n>` = 활성 결과 탭의 세그먼트 크기(푸터 입력란과 같은 탭별 값 · 0 = 전체) — 자체 시험(10-09 "행 수 0 → 중지 → 재조회 200행").
        if let Some(n) = id
            .strip_prefix("grid.page:")
            .and_then(|c| c.trim().parse::<usize>().ok())
        {
            // ★ 첫 그리기 전에 들어온 훅은 옛 탭 그리드에 쓰인다(127차 V3 · Debug 첫 그리기 1.57 s > 1500 ms) → run_text_in과
            //   같은 규칙으로 활성 탭의 그리드를 먼저 맞춘다(10-15).
            self.sync_grid_tab();
            self.grid.set_page_rows(n);
            self.redraw();
            return true;
        }
        if let Some(c) = id
            .strip_prefix("grid.funnel:")
            .and_then(|c| c.trim().parse::<usize>().ok())
        {
            self.set_focus(Focus::Grid);
            self.grid.open_value_pick(c);
            self.ime_refresh();
            self.redraw();
            return true;
        }
        if let Some(text) = id.strip_prefix("grid.vpick:") {
            self.grid.value_pick_mut().set_search(text);
            self.redraw();
            return true;
        }
        if let Some(n) = id
            .strip_prefix("grid.vpick.toggle:")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            self.grid.value_pick_mut().toggle(n);
            self.redraw();
            return true;
        }
        // 자체 시험(인라인 조건 입력란): `grid.cond:<글>` = 상자 글 · `grid.cond.run` = Enter · `grid.cond.dump:<파일>`.
        if let Some(text) = id.strip_prefix("grid.cond:") {
            self.grid.cond_set_text(text);
            self.redraw();
            return true;
        }
        if id == "grid.cond.run" {
            self.grid.cond_run_now();
            self.after_grid_event();
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("grid.cond.dump:") {
            let _ = std::fs::write(path, self.grid.cond_dump());
            return true;
        }
        // 자체 시험(T-325 · 11-04): `grid.cond.pick:<행>;<열>;<what>` = 그 셀 우클릭 ▸ 조건 ▸ 항목(열 이름 인용 정책 판정 · 키 주입 0).
        if let Some(rest) = id.strip_prefix("grid.cond.pick:") {
            let mut it = rest.splitn(3, ';');
            let row = it.next().and_then(|s| s.trim().parse::<usize>().ok());
            let col = it.next().and_then(|s| s.trim().parse::<usize>().ok());
            if let (Some(row), Some(col), Some(what)) = (row, col, it.next()) {
                self.grid.cond_pick_at(row, col, what.trim());
                self.redraw();
            }
            return true;
        }
        if id == "grid.vpick.all" {
            self.grid.value_pick_mut().toggle_all_visible();
            self.redraw();
            return true;
        }
        if id == "grid.vpick.add" {
            self.grid.value_pick_mut().toggle_add_to_filter();
            self.redraw();
            return true;
        }
        if id == "grid.vpick.apply" {
            self.grid.value_pick_apply();
            self.after_grid_event();
            self.redraw();
            return true;
        }
        // 자체 시험(T-284): 값 목록 아래 안내 줄을 누른 것과 같은 길 = 서버에서 값 읽기(결과는 `grid.vpick.dump`의 `src=`).
        if id == "grid.vpick.server" {
            let ok = self.grid.value_pick_read_server();
            self.sess.status = format!("grid.vpick.server {ok}");
            self.after_grid_event();
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("grid.vpick.dump:") {
            let _ = std::fs::write(path, self.grid.value_pick_mut().dump());
            return true;
        }
        // 자체 시험(T-180 ⑤): `grid.reveal:<열 이름>` = 열 머리 메뉴 "객체 탐색기에서 보기"와 같은 길(출처 테이블 + 열).
        if let Some(col) = id.strip_prefix("grid.reveal:") {
            if let Some(table) = self.grid.reveal_table() {
                self.reveal_table_member(&table, Some(col.trim().to_string()));
            }
            return true;
        }
        false
    }

    /// T-583 구간 `sc_grid_3`(원래 545~676줄) — 명령 접두: intel.sighelp intel.sigcard: grid.filteror: grid.requery grid.fksync grid.follow: grid.chips: grid.col: grid.thumbs: ui. wheel hwheel grid.dump: grid.vdrag: input.dump:
    pub(super) fn sc_grid_3(&mut self, id: &str) -> bool {
        // 자체 시험(T-178 시그니처 카드): `intel.sigcard:<파일>` = 카드 글(없으면 빈 파일) · `intel.sighelp` = 지금 캐럿에서 판정.
        if id == "intel.sighelp" {
            self.intel_signature_help();
            return true;
        }
        if let Some(path) = id.strip_prefix("intel.sigcard:") {
            let _ = std::fs::write(
                path,
                self.sig_card_tip().map(|(t, _)| t).unwrap_or_default(),
            );
            return true;
        }
        // 자체 시험(T-181): `grid.filteror:on|off` = 필터 결합 AND/OR.
        if let Some(v) = id.strip_prefix("grid.filteror:") {
            self.grid
                .set_filter_or(!matches!(v.trim(), "off" | "0" | "false"));
            self.redraw();
            return true;
        }
        // 자체 시험(T-181): `grid.requery` = 필터 메뉴 "필터로 서버 재조회"와 같은 길.
        if id == "grid.requery" {
            if let Some(sql) = self.grid.filter_query() {
                self.run_in_fresh_tab(sql);
            }
            return true;
        }
        // 자체 시험(T-180 ⑥): `grid.fksync` = 외래 키 열 맞춤 · `grid.follow:<원본 행>;<열>` = 참조 행 보기.
        if id == "grid.fksync" {
            self.grid_fk_sync();
            return true;
        }
        if let Some(rest) = id.strip_prefix("grid.follow:") {
            if let Some((r, c)) = rest.split_once(';') {
                if let Ok(r) = r.trim().parse::<usize>() {
                    self.grid_fk_sync();
                    self.follow_fk(r, c.trim());
                }
            }
            return true;
        }
        if let Some(path) = id.strip_prefix("grid.chips:") {
            let _ = std::fs::write(path, self.grid.dump_chips());
            return true;
        }
        // 자체 시험(10-11 페치 일관성 E2E): 원본 세트의 한 열 값 전부 → 파일(`grid.col:<파일>|<열 이름>`).
        if let Some(rest) = id.strip_prefix("grid.col:") {
            if let Some((path, col)) = rest.split_once('|') {
                let _ = std::fs::write(path, self.grid.dump_column(col).unwrap_or_default());
            }
            return true;
        }
        // 자체 시험(10-12 스크롤 점검): 썸 중심 좌표 `grid.thumbs:<파일>`(`v=x,y` · `h=x,y` · 없으면 `-`) · 휠 사건 주입
        //   `ui.wheel:x/y/delta` · `ui.hwheel:x/y/delta`(창 좌표 · 커서를 그 자리로 옮긴 뒤 휠 = 커서 아래 영역 라우팅 그대로).
        if let Some(path) = id.strip_prefix("grid.thumbs:") {
            let scale = self.scale;
            let v = self.grid.test_vthumb_center(scale);
            let h = self.grid.test_hthumb_center(scale);
            let f = |p: Option<(i32, i32)>| p.map_or("-".to_string(), |(x, y)| format!("{x},{y}"));
            let b = self.grid.outer_bounds();
            let _ = std::fs::write(
                path,
                format!(
                    "v={}\nh={}\nbounds={},{},{},{}\nscroll_x={}\n",
                    f(v),
                    f(h),
                    b.x,
                    b.y,
                    b.w,
                    b.h,
                    self.grid.scroll_x_for_test()
                ),
            );
            return true;
        }
        // T-583: 앞 갈래(`sc_ui_1`의 `ui.<kind>:` 열 종 · wheel · hwheel 포함)가 먼저 받아 닿지 않음 — 행동 보존으로 남김.
        if let Some((kind, rest)) = id
            .strip_prefix("ui.")
            .and_then(|r| r.split_once(':'))
            .filter(|(k, _)| matches!(*k, "wheel" | "hwheel"))
        {
            let mut it = rest.split('/');
            let x: i32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let y: i32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let d: i32 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            self.route(InputEvent::MouseMove { x, y });
            let ev = if kind == "wheel" {
                InputEvent::Wheel { delta: d }
            } else {
                InputEvent::HWheel { delta: d }
            };
            self.route(ev);
            self.redraw();
            return true;
        }
        if let Some(path) = id.strip_prefix("grid.dump:") {
            let _ = std::fs::write(path, self.grid.dump_edit());
            return true;
        }
        // ★ 자체 시험(10-10 118차 mac 크래시 회귀 · 기능 점검 S95): `grid.vdrag:<dy>` = 활성 그리드 세로 스크롤바 **썸을 잡고** dy(장치 px ·
        //   음수 = 위)만큼 끌어 놓는다 — 좌표는 그리드가 셈하므로 OS·배율·창 크기와 무관 · 사건은 `ui.*`와 같은 `route` 경로(OS 입력 주입 아님).
        //   내용 높이가 수천만 px(수십만 행)이면 종전 nexa-ctl `scroll.rs`의 i32 곱이 넘쳐 Debug = abort · Release = 감김이었다 →
        //   뒤이은 `grid.dump`의 `scroll_end=true`로 판정한다.
        if let Some(dy) = id
            .strip_prefix("grid.vdrag:")
            .and_then(|v| v.trim().parse::<i32>().ok())
        {
            let scale = self.scale;
            if let Some((x, y)) = self.grid.test_vthumb_center(scale) {
                self.cursor = (x, y);
                self.route(InputEvent::MouseMove { x, y });
                self.route(InputEvent::MouseDown {
                    x,
                    y,
                    shift: false,
                    primary: false,
                });
                self.route(InputEvent::MouseMove { x, y: y + dy });
                self.route(InputEvent::MouseUp { x, y: y + dy });
                self.redraw();
            } else {
                self.log_win.push(LogEntry::new(
                    LogKind::Info,
                    "[test] grid.vdrag: no result grid or no vertical scrollbar".to_string(),
                ));
            }
            return true;
        }
        // 자체 시험(10-01 ㉘): 활성 패널의 결과 탭 상태 — 첫 줄 `active=<제목>|output=<Output 탭인가>|rows=<활성 그리드 행 수>` · 둘째 줄부터 탭 제목.
        // 자체 시험(10-10 · D-272 E2E `scripts/define-e2e.sh`): 변수 입력 창 상태 — 열렸는가 · 묻는 이름들.
        if let Some(path) = id.strip_prefix("input.dump:") {
            let _ = std::fs::write(path, self.input_win.dump_text());
            return true;
        }
        false
    }
}
