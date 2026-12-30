//! App — 설정 반영·테마·언어(설정 키 → 화면 · docs/24).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::*;

impl App {
    /// settings.json으로 편집(사용자 09-15) — 내보내고 외부 프로그램(.json 연결)으로 연 뒤 저장을 감시한다.
    /// `settings.json_editor`: external = OS 연결 프로그램 · builtin = 편집기 탭(T-76 1차 · 09-16). 둘 다 저장 감시로 반영.
    pub(crate) fn edit_settings_json(&mut self) {
        let path = match self.settings.export_json() {
            Ok(p) => p,
            Err(e) => {
                self.sess.status = tf(Msg::StJsonError, &[&e.to_string()]);
                return;
            }
        };
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        self.json_watch = Some((path.clone(), mtime));
        self.json_base = std::fs::read_to_string(&path).ok();
        self.json_next = Instant::now() + Duration::from_millis(1000);
        let builtin = self.settings.get("settings.json_editor") == Some("builtin");
        if builtin {
            // T-76 1차(09-16): 편집기 탭으로 연다 — Ctrl+S 저장은 파일 쓰기(T-74) → 위의 1초 감시가 바뀐 키를 반영한다
            // (외부 편집기와 같은 경로 · 별도 훅 없음).
            self.open_file_enc(&path, "utf8");
            self.sess.status = tf(Msg::StJsonOpened, &[&path.display().to_string()]);
            self.redraw();
            return;
        }
        match open_external(&path) {
            Ok(()) => self.sess.status = tf(Msg::StJsonOpened, &[&path.display().to_string()]),
            Err(e) => self.sess.status = tf(Msg::StJsonError, &[&e]),
        }
        self.redraw();
    }

    /// settings.json 저장 감시 — 바뀌었으면 다시 읽어 바뀐 키만 반영·저장(1초 폴링 · 열어 둔 뒤에만).
    pub(crate) fn json_tick(&mut self, now: Instant) -> Option<Instant> {
        let (path, last) = self.json_watch.clone()?;
        if now < self.json_next {
            return Some(self.json_next);
        }
        self.json_next = now + Duration::from_millis(1000);
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if mtime.is_some() && mtime != last {
            self.json_watch = Some((path.clone(), mtime));
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    // ★ 기준 글과 달라진 키만(12-31): 열어 둔 사이 설정 창에서 바꾼 값을 옛 파일 값으로 되돌리지 않는다.
                    let base = self.json_base.take();
                    if let Some((changed, note)) =
                        self.apply_settings_json_since(&text, base.as_deref())
                    {
                        self.sess.status = tf(Msg::StJsonReloaded, &[&changed.to_string(), &note]);
                        self.log_win
                            .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
                        self.json_base = Some(text);
                    } else {
                        // JSON 이 틀렸다(편집 중 저장) — 기준은 그대로 두고 다음 저장을 기다린다.
                        self.json_base = base;
                    }
                }
                Err(e) => self.sess.status = tf(Msg::StJsonError, &[&e.to_string()]),
            }
            self.redraw();
        }
        Some(self.json_next)
    }

    /// ★ JSON 글을 설정에 적용하는 한 길(settings.json 저장 감시 · [가져오기…] · 기동 명령 `settings.import:` 공용 · 10-24):
    ///   있는 키만 · 바뀐 키만 `apply_setting` · 저장 · 설정 창 갱신. 반환 = (바뀐 키 수, 꼬리말 = 모르는 키·틀린 값·재시작 필요) ·
    ///   JSON 자체가 틀리면 상태줄·로그에 적고 None.
    pub(crate) fn apply_settings_json_text(&mut self, text: &str) -> Option<(usize, String)> {
        self.apply_settings_json_since(text, None)
    }

    /// 위와 같되 `base`(편집 뷰의 기준 글)가 있으면 그 글과 달라진 키만 들인다(`Settings::import_json_since`).
    pub(crate) fn apply_settings_json_since(
        &mut self,
        text: &str,
        base: Option<&str>,
    ) -> Option<(usize, String)> {
        match self.settings.import_json_since(text, base) {
            Ok(r) => {
                self.persist_settings();
                let mut restart = false;
                for k in &r.changed {
                    if !self.apply_setting(k) {
                        restart = true;
                    }
                }
                let mut note = String::new();
                if !r.unknown.is_empty() {
                    note.push_str(&tf(Msg::StUnknownKeys, &[&r.unknown.join(",")]));
                }
                if !r.invalid.is_empty() {
                    note.push_str(&format!(
                        " · invalid {}",
                        r.invalid
                            .iter()
                            .map(|(k, _)| k.as_str())
                            .collect::<Vec<_>>()
                            .join(",")
                    ));
                }
                if restart {
                    note.push_str(" · ");
                    note.push_str(t(Msg::StNeedsRestart));
                }
                self.prefs_win.refresh(&self.settings);
                self.prefs_win.redraw();
                Some((r.changed.len(), note))
            }
            Err(e) => {
                self.sess.status = tf(Msg::StJsonError, &[&e]);
                self.log_win
                    .push(LogEntry::new(LogKind::Error, self.sess.status.clone()));
                None
            }
        }
    }

    /// 설정 내보내기 = 파일 저장 창(기본 이름 `nexa-sql-settings.json` · 사용자 10-24).
    pub(crate) fn settings_export_dialog(&mut self) {
        self.file_purpose = FilePurpose::SettingsFile;
        self.open_file_dlg = Some(PickerMode::Save);
    }

    /// 설정 가져오기 = 파일 열기 창(JSON).
    pub(crate) fn settings_import_dialog(&mut self) {
        self.file_purpose = FilePurpose::SettingsFile;
        self.open_file_dlg = Some(PickerMode::Open);
    }

    /// ★ 설정을 파일로(Portable 범위 = 창 상태·이 PC 정보·최근 목록 제외 · docs/24 §5).
    pub(crate) fn settings_export_to(&mut self, path: &Path) {
        let n = nsql_settings::REGISTRY
            .iter()
            .filter(|e| nsql_settings::portable_key(e))
            .count();
        self.sess.status = match self
            .settings
            .export_json_to(path, nsql_settings::ExportScope::Portable)
        {
            Ok(()) => tf(
                Msg::StSettingsExported,
                &[&path.to_string_lossy(), &n.to_string()],
            ),
            Err(e) => tf(Msg::StJsonError, &[&e.to_string()]),
        };
        self.log_win
            .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
        self.redraw();
    }

    /// ★ 파일에서 설정 가져오기 — 있는 키만 · 바뀐 키만 반영(`apply_settings_json_text` 한 길).
    pub(crate) fn settings_import_from(&mut self, path: &Path) {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                if let Some((changed, note)) = self.apply_settings_json_text(&text) {
                    self.sess.status = tf(
                        Msg::StSettingsImported,
                        &[&path.to_string_lossy(), &changed.to_string(), &note],
                    );
                    self.log_win
                        .push(LogEntry::new(LogKind::Info, self.sess.status.clone()));
                }
            }
            Err(e) => self.sess.status = tf(Msg::StJsonError, &[&e.to_string()]),
        }
        self.redraw();
    }

    /// 코드가 설정을 바꾼 뒤(확장 켜기/끄기 · 저장소 추가 · 관리자 활성화) 열려 있는 설정 창의 스냅샷을 다시 읽는다
    /// (사용자 09-17 "팔레트에서 켜도 설정 창은 꺼진 채").
    pub(crate) fn prefs_sync(&mut self) {
        self.prefs_win.refresh(&self.settings);
        self.prefs_win.redraw();
    }

    /// 파일 탭 강조색(`editor.tab_accent` · 비면 테마 accent = 결과 탭과 같음).
    pub(crate) fn apply_tab_accent(&mut self) {
        let c = self
            .settings
            .get("editor.tab_accent_color")
            .and_then(nexa_ctl::theme::color_from_hex);
        self.editors.set_tab_accent(c);
    }

    pub(crate) fn apply_ruler_style(&mut self) {
        let show = self.settings.flag("editor.rulers_show");
        let (color, hex_alpha) = color_alpha_setting(&self.settings, "editor.ruler_color");
        // `#RRGGBBAA`의 AA가 있으면 별도 불투명도 설정보다 우선(색 창이 알파를 함께 저장 · 09-17).
        let alpha = hex_alpha
            .unwrap_or(self.settings.int("editor.ruler_alpha").clamp(5, 100) as f32 / 100.0);
        // 동일 출현 강조(T-593): off · line(한 줄 선택만) · multiline — 실효 값(성능 향상 모드는 off).
        let mode = self
            .settings
            .effective("editor.highlight_selection")
            .unwrap_or("multiline");
        let occ = mode != "off";
        let max = self
            .settings
            .int("editor.occurrence_max_chars")
            .clamp(1, 5000) as usize;
        self.editors.set_occurrence_limits(max, mode == "multiline");
        self.editors.set_ruler_style(show, color, alpha, occ);
    }

    /// 동일 출현 상자 스타일(`editor.occurrence_*` · 사용자 09-17): 모양 · 선 색+알파 · 두께 · 배경 색+알파.
    pub(crate) fn apply_occurrence_style(&mut self) {
        let (line, la) = color_alpha_setting(&self.settings, "editor.occurrence_line_color");
        let (fill, fa) = color_alpha_setting(&self.settings, "editor.occurrence_fill_color");
        let st = nexa_ctl::OccurrenceStyle {
            round: self.settings.get("editor.occurrence_shape") == Some("round"),
            line,
            line_alpha: la.unwrap_or(0.7),
            width: self
                .settings
                .int("editor.occurrence_line_width")
                .clamp(0, 4) as i32,
            fill,
            fill_alpha: fa.unwrap_or(if fill.is_some() { 1.0 } else { 0.0 }),
        };
        self.editors.set_occurrence_style(st);
    }

    /// 설정 → nexa-gfx 텍스트 렌더(대비 감마 · 정수 스냅) — 전 창 공통(글리프 캐시 키에 감마가 들어 있어 비울 필요 없음).
    pub(crate) fn apply_text_render(&self) {
        let pct = self.settings.int("ui.text_contrast").clamp(100, 250) as f32;
        nexa_gfx::text::set_text_contrast(pct / 100.0);
        nexa_gfx::text::set_text_snap(self.settings.flag("ui.text_snap"));
        nexa_gfx::text::set_text_hint(self.settings.flag("ui.text_hint"));
        nexa_gfx::text::set_text_gdi(self.settings.flag("ui.text_gdi"));
        // ★ T-11 셰이핑 스파이크(10-29): UI 텍스트 한정 · 라벨 폭이 바뀌므로 호출자가 다시 배치·그린다.
        nexa_gfx::text::set_text_shaping(self.settings.flag("ui.text_shaping"));
        nexa_gfx::text::set_text_weight(
            self.settings.int("ui.text_weight").clamp(0, 60) as f32 / 100.0,
        );
    }

    /// ★ 설정 → 줄 간격(134차 · docs/118): 방식·값·글꼴 px를 한 벌로 전 탭에(글꼴 크기가 바뀔 때도 = 배수 계산).
    pub(crate) fn apply_line_height(&mut self) {
        let mode = self
            .settings
            .get("editor.line_height_mode")
            .unwrap_or("multiple")
            .to_string();
        let value = self
            .settings
            .get("editor.line_height")
            .unwrap_or("1.2")
            .to_string();
        let font_px = self.settings.font_px("editor.font_size");
        self.editors
            .set_line_spacing(line_spacing_from(&mode, &value), font_px);
    }

    /// 설정 → 미니맵(T-97).
    /// ★ 자동 줄 바꿈(사용자 11-10): 설정 `editor.word_wrap` 하나(창별 아님) → 모든 탭 + View 메뉴 ✓ + 다시 그리기.
    pub(crate) fn apply_word_wrap(&mut self) {
        self.editors
            .set_word_wrap(self.settings.flag("editor.word_wrap"));
        self.rebuild_menus();
        self.redraw();
    }

    pub(crate) fn apply_minimap(&mut self) {
        // 전체 선택 뒤 화면(09-30 · 기동 때 미니맵과 함께 적용).
        self.editors
            .set_select_all_keep(self.settings.get("editor.select_all_view") != Some("end"));
        let on = self.settings.flag("editor.minimap");
        let w = self.settings.int("editor.minimap_width").clamp(20, 400) as i32;
        self.editors.set_minimap(on, w);
        // ★ T-110 2-5(10-30): 좁은 창 자동 숨김 열 수(0 = 규칙 없음).
        self.editors.set_minimap_min_cols(
            self.settings.int("editor.minimap_min_cols").clamp(0, 300) as usize,
        );
        // ★ T-110 3-2·3-3(10-31): 배율(auto/1/2/3) · 왼쪽 배치.
        let scale = match self.settings.get("editor.minimap_scale").unwrap_or("2") {
            "auto" => 0,
            "1" => 1,
            "3" => 3,
            _ => 2,
        };
        self.editors.set_minimap_layout(
            scale,
            self.settings.get("editor.minimap_side") == Some("left"),
        );
        // ★ T-110 3-1: 자동 숨김(마우스 이동·휠 뒤 1.2초 · 자리는 유지).
        self.editors
            .set_minimap_autohide(self.settings.flag("editor.minimap_autohide"));
        // ★ T-78(11-05 · D-54): 선택 불투명도(100 = 종전 불투명).
        self.editors.set_selection_alpha(
            self.settings.int("editor.selection_opacity").clamp(10, 100) as f32 / 100.0,
        );
        // ★ T-110 3-4: 섹션 헤더(주석 구분선 라벨 · 활성 탭 · 멈춤 뒤 훑기).
        self.editors
            .set_minimap_sections(self.settings.flag("editor.minimap_sections"));
        // ★ T-110 2-4(10-30): 저장 뒤 수정 줄 표식(기준선 = 저장본 · 파일 탭만).
        self.editors
            .set_minimap_diff(self.settings.flag("editor.minimap_dirty"));
        // ★ T-110 2-3(10-30): git HEAD 대비 변경 줄(둘째 기준선 = 상태줄 git 부품이 받는 HEAD 본문 · 끄면 기준선 비움 · 다음 git 갱신 때 다시 채움).
        self.editors
            .set_minimap_git(self.settings.flag("editor.minimap_git"));
        self.editors
            .set_split_max(self.settings.int("editor.split_max"));
        self.editors.set_split_layout(
            self.settings
                .get("editor.split_layout")
                .unwrap_or("columns"),
        );
        let (color, alpha) = color_alpha_setting(&self.settings, "editor.minimap_box_color");
        self.editors
            .set_minimap_box(color, alpha, self.settings.flag("editor.minimap_border"));
        self.editors.set_minimap_opts(
            self.settings.get("editor.minimap_viewport") == Some("hover"),
            self.settings.get("editor.minimap_click") == Some("text"),
            self.settings.flag("editor.minimap_find"),
        );
        self.redraw();
    }

    /// ★ T-39 키맵 그리드(가벼운 판 · 10-30): 설정 창 `key.<명령>` 카드마다 **충돌 메모** — 같은 조합을 쓰는 다른 명령이 있으면
    ///   덧말(`set_note` · 단축키 창의 충돌 열과 같은 판정 `Keymap::conflict`) · 없으면 지움. 설정 창을 열 때와 `key.*`가 바뀔 때.
    pub(crate) fn prefs_key_conflicts(&mut self) {
        use crate::keymap::{self, Chord};
        let entries: Vec<&'static str> = nsql_settings::REGISTRY
            .iter()
            .map(|e| e.key)
            .filter(|k| {
                k.starts_with("key.") && k.strip_prefix("key.").is_some_and(|id| id.contains('.'))
            })
            .collect();
        for key in entries {
            let id = &key[4..];
            let code = self.keymap.code_of(id);
            let other = code
                .split('|')
                .filter_map(Chord::parse)
                .find_map(|ch| self.keymap.conflict(&ch, id));
            let note = other.map(|o| tf(Msg::KeysConflict, &[&keymap::label_of(o)]));
            self.prefs_win.set_note(key, note);
        }
    }

    /// 설정 → nexa-gfx 탭 폭 + 편집기 들여쓰기.
    pub(crate) fn apply_indent(&mut self) {
        let ts = self.settings.int("editor.tab_size").clamp(1, 8);
        nexa_gfx::text::set_tab_cols(ts as u32);
        let stops = self.settings.get("editor.tab_stops") != Some("fixed");
        nexa_gfx::text::set_tab_stops(stops);
        self.editors.set_tab_stops(stops);
        self.editors
            .set_invisible_codes(self.settings.flag("editor.invisible_codes"));
        self.editors
            .set_indent(ts as u8, self.settings.flag("editor.indent_spaces"));
        // ★ T-69 잔여(10-30): 파일 열 때 감지 스위치.
        self.editors
            .set_detect_indent(self.settings.flag("editor.detect_indent"));
        // Auto indent(docs/49): 변수 4 + 규칙 세트.
        let cfg = nexa_ctl::AutoIndent {
            enabled: self.settings.flag("editor.auto_indent"),
            smart: self.settings.flag("editor.smart_indent"),
            to_bracket: self.settings.flag("editor.indent_to_bracket"),
            trim: self.settings.flag("editor.trim_auto_whitespace"),
        };
        let rules = match self.settings.get("editor.indent_rules").unwrap_or("sql") {
            "brackets" => nexa_ctl::IndentRules::brackets(),
            "none" => nexa_ctl::IndentRules::none(),
            _ => nexa_ctl::IndentRules::sql(),
        };
        self.editors.set_auto_indent(cfg, rules);
        self.redraw();
    }

    /// 파일 싱크 허브(설정 `log.file` · 형식 `log.file_format`(same = 창과 같게) · 회전 `log.file_max_kb`) — 설정이 바뀌면 새로.
    pub(crate) fn rebuild_log_hub(&mut self) {
        self.log_hub = None;
        // 경로 설정도 내장 변수를 받는다(`${nsqlHome}/log.txt` · `${workspaceFolder}/…` · 사용자 09-23).
        let file = nsql_script::intrinsic::expand(
            self.settings.get("log.file").unwrap_or("").trim(),
            &self.run_intrinsic(),
        );
        if file.is_empty() {
            return;
        }
        let name = self.settings.get("log.format").unwrap_or("raw").to_string();
        let ff = self
            .settings
            .get("log.file_format")
            .unwrap_or("same")
            .to_string();
        let ff = if ff == "same" { name } else { ff };
        let tpl = self.settings.get("log.template").unwrap_or("").to_string();
        let cols = nsql_log::Columns::parse(self.settings.get("log.columns").unwrap_or(""));
        let max = self.settings.int("log.file_max_kb").max(64) as u64 * 1024;
        match nsql_log::FileSink::open(&file, nsql_log::formatter_with(&ff, &tpl, cols), max) {
            Ok(sink) => self.log_hub = Some(nsql_log::LogHub::spawn(vec![Box::new(sink)], 4096)),
            Err(e) => {
                self.sess.status = tf(Msg::ErrLogFile, &[&e.to_string()]);
                self.log_win.push(LogEntry::new(
                    LogKind::Error,
                    tf(Msg::ErrLogFile, &[&e.to_string()]),
                ));
            }
        }
    }

    /// 환경 설정 창에서 바뀐 값을 **즉시** 반영(가능한 것만 · 나머지는 다음 시작). 키를 도메인 조각 다섯으로 나눠 차례로 묻는다
    /// (T-248 · 09-29 · 순서 = 종전 match 그대로라 행동 보존) — 어느 조각도 모르면 `false`.
    pub(crate) fn apply_setting(&mut self, key: &str) -> bool {
        let hit = self.apply_setting_ui(key)
            || self.apply_setting_conn(key)
            || self.apply_setting_explorer(key)
            || self.apply_setting_grid(key)
            || self.apply_setting_editor(key)
            || self.apply_setting_misc(key);
        // ★ 어느 확장이 이 기본 설정을 읽는다고 선언했으면(메타 `settings_read` · 148차) 그 확장에 다시 묻는다(`ext.*`는 아래 조각이 이미 처리).
        if !key.starts_with("ext.") && self.extensions.reads_key(key) {
            self.apply_extensions(Some(key));
        }
        if !hit {
            return false;
        }
        self.layout();
        self.redraw();
        self.conn_win.redraw();
        true
    }

    /// 설정 즉시 반영 — 테마·언어·글꼴 래스터·애니메이션·입력·포맷·객체 링크(`ui.` · `input.` · `format.` · `objlink.`). 맞는 키가 없으면 `false`.
    fn apply_setting_ui(&mut self, key: &str) -> bool {
        match key {
            "ui.theme" | "editor.color_preset" => self.apply_theme(),
            // ★ T-78 ⓑ(11-22): 구문 색 개별 덮어쓰기 → 테마를 다시 만든다(프리셋 위에 덮음).
            k if theme::is_syntax_color_key(k) => self.apply_theme(),
            // ★ T-78(11-05 · D-54): 선택 불투명도 → 모든 탭.
            "editor.selection_opacity" => self.editors.set_selection_alpha(
                self.settings.int("editor.selection_opacity").clamp(10, 100) as f32 / 100.0,
            ),
            // 설정 창 스위치 상태(고급 · 프로젝트) = 저장만(창이 스스로 반영) — "재시작 필요" 안내가 뜨지 않게 적용된 것으로 센다.
            "ui.prefs_advanced" | "ui.prefs_project" => {}
            // ★ 포맷 프리셋(D-431): 설정 창 드롭다운·settings.json·CLI config set으로 이름이 바뀌면 그 프리셋을 복사(적용 중 재진입 없음).
            "format.preset" => {
                if !self.format_preset_applying {
                    let v = self
                        .settings
                        .get("format.preset")
                        .unwrap_or("default")
                        .to_string();
                    self.format_preset_apply(&v);
                }
                self.format_preview_refresh();
            }
            // ★ 포맷 옵션(공통 `format.*` · 확장 `ext.sqlfmt_kiros33.*`) = 열려 있는 미리보기 탭을 다시 그린다(docs/95) · 스타일 키면 일치
            //   프리셋 이름을 `format.preset`에(D-431).
            k if k.starts_with("format.") || k.starts_with("ext.sqlfmt_kiros33.") => {
                self.format_preview_refresh();
                if nsql_settings::is_format_style_key(k) {
                    self.format_preset_sync();
                }
            }
            // ★ Ctrl 객체 링크(T-256): 밑줄 스타일을 다시 적용하고 켜고 끔·표시 방식·상한을 다시 판정.
            k if k.starts_with("objlink.") => {
                self.apply_objlink_style();
                self.objlink_sync();
            }
            // 끄는 순간 들고 있던 비밀번호 봉투를 전부 버린다(세션 자격 금고 · 켜는 것은 다음 입력부터).
            "connect.remember_session_password" => {
                if !self.settings.flag("connect.remember_session_password") {
                    nsql_vault::session::clear();
                }
            }
            "ui.lang" => {
                nsql_i18n::set_lang(self.settings.lang());
                nsql_script::set_lang(nsql_script::Lang::from_code(self.settings.lang().code()));
                self.relabel();
            }
            "ui.hover_color" | "ui.pressed_color" => {
                for tg in ColorTarget::ALL {
                    if tg.key() == key {
                        apply_color(tg, color_setting(&self.settings, key).as_deref());
                    }
                }
            }
            "ui.click_guard_ms" => {
                nexa_ctl::set_default_click_guard_ms(self.settings.int(key).clamp(0, 2000) as u64)
            }
            // Linux gsettings 테마 조회 캐시(10-12 ②) — 다른 OS는 값만 보관.
            "ui.theme_cache_ms" => {
                crate::theme::set_cache_ms(self.settings.int(key).clamp(0, 60_000) as u64)
            }
            // ★ Linux 시스템 테마 변경 감시(10-24 · dconf 폴더 inotify) — 다른 OS no-op.
            "ui.theme_watch" => crate::theme::set_watch(self.settings.flag(key)),
            "ui.fade_fast_ms" => nexa_ctl::tokens::set_fade_ms(
                nexa_ctl::tokens::FadeSpeed::Fast,
                fade_ms(&self.settings, key, 5000),
            ),
            "ui.fade_slow_ms" => nexa_ctl::tokens::set_fade_ms(
                nexa_ctl::tokens::FadeSpeed::Slow,
                fade_ms(&self.settings, key, 5000),
            ),
            // 애니메이션 마스터(auto/on/off · 향상 모드 off) = 페이드·슬라이드 전부 0으로/복귀.
            "ui.animations" => {
                for k in [
                    "ui.fade_fast_ms",
                    "ui.fade_slow_ms",
                    "ui.fade_out_ms",
                    "ui.slide_ms",
                ] {
                    self.apply_setting(k);
                }
            }
            // 프레임 상한·캐럿 깜빡임은 about_to_wait가 매번 설정을 읽는다(즉시 반영).
            "ui.max_fps" | "editor.caret_blink" => self.redraw(),
            "ui.slide_ms" | "ui.tooltip_delay_ms" | "ui.dblclick_ms" => {
                self.conn_win.set_tuning(conn_tuning(&self.settings));
                self.sync_project_panel_opts();
            }
            // 복사 버튼 체크 표시 시간 — 접속 창(튜닝) + 실행 카드 둘 다.
            "ui.copy_feedback_ms" => {
                self.conn_win.set_tuning(conn_tuning(&self.settings));
                self.apply_run_toast();
            }
            "ui.menu_max_width" => self.rebuild_menus(),
            "input.ime_hint_watch" => {
                #[cfg(all(unix, not(target_os = "macos")))]
                imewatch::set_enabled(self.settings.flag("input.ime_hint_watch"));
            }
            "input.ime_hint" => {
                let on = self.settings.flag("input.ime_hint");
                self.conn_win.set_ime_hint(on);
                self.input_win.set_ime_hint(on);
            }
            _ => return false,
        }
        true
    }

    /// 설정 즉시 반영 — 접속·서버 상태·파일·프로젝트 아이콘·토스트·실행 카드·DBMS 클라이언트(`probe.` · `net.` · `mssql.` · `oracle.` · `gfx.`). 맞는 키가 없으면 `false`.
    fn apply_setting_conn(&mut self, key: &str) -> bool {
        let i = |s: &Settings, k: &str| s.int(k);
        match key {
            "probe.interval"
            | "probe.max_retries"
            | "probe.max_inflight"
            | "probe.icmp"
            | "probe.timeout_ms"
            | "probe.retry_delay_ms"
            | "probe.enabled"
            | "probe.dns_cache_secs" => {
                let n = self.settings.int("probe.max_inflight").clamp(1, 64) as usize;
                self.conn_win.set_policy(probe_policy(&self.settings), n);
            }
            "file.os_icons" => nexa_fs::shell::set_os_icons(self.settings.flag(key)),
            "project.icons" => self.project_panel.set_icons(self.settings.flag(key)),
            "editor.tab_line_unsaved"
            | "editor.tab_line_file"
            | "editor.tab_line_preview"
            | "editor.tab_unsaved_text"
            | "editor.tab_unsaved_color"
            | "editor.tab_close_show" => self.apply_tab_line_colors(),
            "tabs.history"
            | "tabs.history_max"
            | "tabs.close_use_history"
            | "tabs.close_select" => self.apply_tab_history_cfg(),
            "ui.busy_ring"
            | "ui.busy_ring_width"
            | "ui.busy_ring_color"
            | "ui.busy_ring_lap_ms"
            | "ui.busy_ring_hold_ms"
            | "ui.busy_ring_done_ms" => self.apply_busy_style(),
            "ui.tooltip_above" => nexa_ctl::set_tooltip_above(self.settings.flag(key)),
            // ★ 자연 정렬 전역 스위치(10-09): 걸린 그리드 정렬은 바로 다시 · 트리·목록은 다음 읽기 때.
            "ui.sort_natural" => {
                nexa_ctl::natural::set_enabled(self.settings.flag(key));
                self.all_grids().for_each(|g| g.resort());
                self.project_panel.refresh();
            }
            "file.probe_chevrons" => nexa_dlg::set_probe_chevrons(self.settings.flag(key)),
            "ui.toast_ms" | "ui.toast_alpha" | "ui.toast_button_secs" => {
                self.toasts.configure(
                    self.settings.int("ui.toast_ms"),
                    self.settings.int("ui.toast_alpha"),
                );
                self.toasts
                    .set_button_ttl(self.settings.int("ui.toast_button_secs"));
                self.apply_run_toast();
            }
            "ui.toast_progress" | "ui.toast_fade_to" | "ui.toast_bar_spent" => {
                self.toasts.configure_progress(
                    self.settings.flag("ui.toast_progress"),
                    self.settings.int("ui.toast_fade_to"),
                    self.settings.int("ui.toast_bar_spent"),
                );
                self.apply_run_toast();
            }
            "output.max_lines" | "output.timestamps" | "output.show" => {
                self.output_apply_settings();
            }
            "run.toast" | "run.toast_hide_ms" | "run.toast_tick_ms" | "run.toast_follow"
            | "run.toast_max" => self.apply_run_toast(),
            "net.keepalive_secs" | "session.call_timeout_secs" => self.apply_net_options(),
            "mssql.encrypt" => {
                nsql_drivers::set_mssql_encryption(self.settings.get(key) == Some("login"))
            }
            // ★ TLS 설정은 재시작 없이 다음 접속부터(155차 · 종전 MySQL은 기동 때만 읽혀 설정 창 변경이 재시작 전엔 안 먹었다).
            "mssql.tls" | "mssql.tls_ca" => nsql_drivers::set_mssql_tls(
                self.settings.get("mssql.tls").unwrap_or("trust"),
                self.settings.get("mssql.tls_ca").unwrap_or(""),
            ),
            "pg.tls" | "pg.tls_ca" => nsql_drivers::set_pg_tls(
                self.settings.get("pg.tls").unwrap_or("preferred"),
                self.settings.get("pg.tls_ca").unwrap_or(""),
            ),
            "mysql.tls" | "mysql.tls_ca" => nsql_drivers::set_mysql_tls(
                self.settings.get("mysql.tls").unwrap_or("preferred"),
                self.settings.get("mysql.tls_ca").unwrap_or(""),
            ),
            "ssh.command" | "ssh.connect_timeout_secs" => nsql_drivers::set_ssh(
                self.settings.get("ssh.command").unwrap_or("ssh"),
                self.settings.int("ssh.connect_timeout_secs").max(1) as u64,
            ),
            // Oracle 클라이언트(자동/직접 지정) — 드라이버에 넘기고 설정 창의 읽기 전용 탐지 결과를 다시 계산한다.
            "oracle.driver" | "oracle.client_mode" | "oracle.client_dir" | "oracle.tns_admin" => {
                apply_oracle_client(&self.settings);
                self.prefs_win.set_info(dbms_info_values());
                self.prefs_win.refresh(&self.settings);
            }
            "odbc.cancel" => {
                nsql_drivers::set_odbc_cancel(self.settings.get(key).unwrap_or("auto"))
            }
            "mssql.cancel" => {
                nsql_drivers::set_mssql_cancel_socket(self.settings.get(key) == Some("socket"))
            }
            "ui.hover_intent_ms" => {
                nexa_ctl::tokens::set_intent_ms(i(&self.settings, key).clamp(0, 500) as u64)
            }
            "ui.fade_out_ms" => {
                nexa_ctl::tokens::set_fade_out_ms(fade_ms(&self.settings, key, 2000))
            }
            "input.scroll_natural" => {
                input::set_natural_scroll(self.settings.flag(key));
            }
            "clipboard.x11_native" => {
                set_clip_native(self.settings.flag(key));
            }
            "input.hangul_compose" => {
                self.hangul_app = None;
                self.sync_hangul_mode();
            }
            // 새로 여는 창부터(메인 창은 재시작 뒤) — 열려 있는 창의 뒷단은 바꾸지 않는다.
            "gfx.mac_present" => {
                present::set_mode(self.settings.get(key).unwrap_or("softbuffer"));
            }
            _ => return false,
        }
        true
    }

    /// 설정 즉시 반영 — 탐색기·메타·외부 파일 감시·글자 래스터·툴바·상태줄(`explorer.` · `gen.` · `meta.` · `file.external_*` · `toolbar.` · `statusbar.`). 맞는 키가 없으면 `false`.
    fn apply_setting_explorer(&mut self, key: &str) -> bool {
        match key {
            "explorer.visible" => {
                self.explorer.set_visible(self.settings.flag(key));
                self.layout();
            }
            "explorer.icons" => self.explorer.set_icons(self.settings.flag(key)),
            "explorer.sizes" => self.explorer.set_sizes(self.settings.flag(key)),
            "explorer.size_zero" => self
                .explorer
                .set_size_zero_hide(self.settings.get(key) == Some("hide")),
            "tbledit.fold_names" | "tbledit.add_row" | "tbledit.index_name" => {
                self.tbledit_apply_prefs()
            }
            // 읽을 때마다 설정을 본다(적용할 화면 상태 없음).
            "tbledit.enabled" | "tbledit.on_failure" | "tbledit.risk_check" | "tbledit.prod" => {}
            "explorer.tooltip" => self.explorer.set_tooltip(self.settings.flag(key)),
            "explorer.timeout" => self
                .explorer
                .set_load_timeout(self.settings.int(key).clamp(0, 600) as u64),
            "explorer.filter_expand" => self.explorer.set_filter_expand(self.settings.flag(key)),
            "explorer.disconnect_pick" => self
                .explorer
                .set_disconnect_pick(self.settings.get(key).unwrap_or("auto")),
            "explorer.keep_offline" => self.explorer.set_keep_offline(self.settings.flag(key)),
            "explorer.filter_scope" => self
                .explorer
                .set_filter_scope(self.settings.get(key).unwrap_or("all")),
            "explorer.share_catalog" => self.explorer.set_share_catalog(self.settings.flag(key)),
            "explorer.details" | "explorer.details_h" | "explorer.details_collapsed" => {
                self.objdetail
                    .set_collapsed(self.settings.flag("explorer.details_collapsed"));
                self.layout();
            }
            "explorer.show_system_schemas" | "explorer.hide_empty_schemas" => {
                self.explorer
                    .set_schema_opts(schema_opts_from(&self.settings));
            }
            "explorer.mssql_tree" | "explorer.mssql_system_dbs" => {
                self.explorer.set_mssql_tree(
                    self.settings.get("explorer.mssql_tree") != Some("schema"),
                    self.settings.flag("explorer.mssql_system_dbs"),
                );
            }
            "explorer.db_keep" => self
                .explorer
                .set_db_keep(self.settings.int("explorer.db_keep").clamp(0, 16) as usize),
            "explorer.search_index"
            | "explorer.search_desc"
            | "explorer.search_scope"
            | "explorer.index_max"
            | "explorer.index_hits_max"
            | "explorer.index_prefetch"
            | "explorer.index_idle_ms"
            | "meta.warm_columns_max"
            | "meta.warm_idle_ms"
            | "meta.detail_max"
            | "meta.detail_ttl_secs"
            | "meta.cols_ttl_secs"
            | "meta.disk_cache"
            | "meta.warm_comments" => {
                self.explorer.set_index_cfg(index_cfg_from(&self.settings));
            }
            "explorer.source_schema" => self
                .explorer
                .set_source_qualify(self.settings.flag("explorer.source_schema")),
            "editor.select_all_view" => self
                .editors
                .set_select_all_keep(self.settings.get("editor.select_all_view") != Some("end")),
            "gen.qualified" | "gen.compact" | "gen.full_ddl" | "gen.separate_fk"
            | "gen.bind_note" | "gen.format" => {
                let o = gen_opts_from(&self.settings);
                self.explorer.set_gen_opts(o);
            }
            "findobj.max_hits"
            | "findobj.lines_per_object"
            | "findobj.all_dbs"
            | "findobj.preview_click" => self.findobj_apply_settings(),
            "backup.prune_interval_min" => self.objbk_prune_next = None,
            "project.backup_days" => self.objbk_prefs_note(),
            "meta.refresh_highlight_ms" => self
                .explorer
                .set_highlight_ms(self.settings.int(key).max(0) as u64),
            "meta.refresh_secs" => self.meta_refresh_next = None,
            "file.external_poll_ms" | "file.external_check" | "file.external_change" => {
                self.ext_poll_next = None;
            }
            // 안정 대기·크기 상한은 감시 스레드를 만들 때 넣는 값 → 다음 확인 때 새로 만든다.
            "file.external_settle_ms" | "file.external_merge_max_kb" => self.ext_watch = None,
            "explorer.typeahead"
            | "explorer.typeahead_timeout_ms"
            | "explorer.typeahead_space"
            | "explorer.typeahead_special"
            | "explorer.typeahead_pos" => {
                let cfg = typeahead_cfg(&self.settings);
                self.explorer.set_typeahead(cfg);
                self.project_panel.set_typeahead(cfg);
                self.bm_panel.set_typeahead(cfg);
                self.outline_panel.set_typeahead(cfg);
            }
            "ui.text_contrast" | "ui.text_snap" | "ui.text_hint" | "ui.text_weight"
            | "ui.text_shaping" => {
                self.apply_text_render();
                self.log_win.redraw();
            }
            "toolbar.hidden" | "toolbar.items" => {
                self.apply_toolbar_visibility();
                self.layout();
            }
            "toolbar.layout" => {
                // 설정 창에서 직접 바꿨을 때(비우면 초기 배치). 앱이 저장한 값과 같으면 아무 일도 없다.
                if self.settings.get(key).unwrap_or("") != self.tool_dock.layout().serialize() {
                    self.apply_tool_layout_setting();
                }
            }
            // 상태바 항목 순서·표시 = 다음 그리기부터(그릴 때 설정을 읽는다) · 편집 창이 열려 있으면 내용도 맞춘다.
            "statusbar.layout" => {
                if self.order_win.is_open() {
                    if let Some(spec) = Self::order_spec_for(key) {
                        let v = self.settings.get(key).unwrap_or("").to_string();
                        self.order_win.set(spec, &v);
                    }
                }
                self.redraw();
            }
            "statusbar.git" | "statusbar.git_secs" => {
                self.git
                    .set_interval(self.settings.int("statusbar.git_secs").max(2) as u64);
                self.git.refresh(true);
            }
            _ => return false,
        }
        true
    }

    /// 설정 즉시 반영 — 결과 그리드·편집기 클릭·북마크(`grid.` · `editor.dblclick*` · `bookmark.`). 맞는 키가 없으면 `false`.
    fn apply_setting_grid(&mut self, key: &str) -> bool {
        match key {
            "grid.font_face" => {
                let pref = self.settings.get("editor.font_face").map(str::to_string);
                self.grid_font =
                    load_grid_font(self.settings.get(key).unwrap_or(""), pref.as_deref());
            }
            "editor.font_face" => {
                // 고정폭 얼굴 교체(편집기 · 행번호 · 그리드 'mono') — 못 찾으면 사슬 fail-over라 항상 Some.
                let pref = self.settings.get(key).map(str::to_string);
                if let Some(l) = nexa_font::mono_font(pref.as_deref()) {
                    self.mono_font = l.font;
                }
                let gf = self
                    .settings
                    .get("grid.font_face")
                    .unwrap_or("")
                    .to_string();
                self.grid_font = load_grid_font(&gf, pref.as_deref());
                self.layout();
            }
            "grid.col_min_width" | "grid.col_max_mode" | "grid.col_max_chars" => {
                let (lo, chars) = (
                    self.settings.int("grid.col_min_width") as i32,
                    self.settings.grid_col_max_chars() as i32,
                );
                self.all_grids().for_each(|g| g.set_col_limits(lo, chars));
                self.redraw();
            }
            "grid.row_numbers" => {
                let on = self.settings.flag(key);
                self.all_grids().for_each(|g| g.set_row_numbers(on));
            }
            "grid.row_height_pct" => {
                let pct = self.settings.int(key).clamp(110, 300) as i32;
                self.all_grids().for_each(|g| g.set_row_pct(pct));
            }
            // ★ D-448: 내보내기 기본 형식 → 모든 그리드의 하위 메뉴 순서(기본 = 맨 위 ●).
            "export.format" => {
                let v = self.settings.get(key).unwrap_or("xlsx").to_string();
                self.all_grids().for_each(|g| g.set_export_default(&v));
            }
            "export.source" => {
                let v = self.settings.get(key).unwrap_or("requery").to_string();
                self.all_grids().for_each(|g| g.set_export_source(&v));
            }
            "grid.null_text" => {
                let text = self.settings.get(key).unwrap_or("NULL").to_string();
                self.all_grids().for_each(|g| g.set_null_text(&text));
            }
            "grid.copy_null" => {
                let mode = self.settings.get(key).unwrap_or("blank").to_string();
                self.all_grids().for_each(|g| g.set_copy_null(&mode));
            }
            "grid.empty_text" => {
                let text = self.settings.get(key).unwrap_or("''").to_string();
                self.all_grids().for_each(|g| g.set_empty_text(&text));
            }
            "grid.row_focus" | "grid.row_focus_color" => self.apply_grid_row_focus(),
            "grid.edit"
            | "grid.edit_empty"
            | "grid.edit_strict"
            | "grid.edit_refresh"
            | "grid.edit_refetch_batch"
            | "grid.paste_max_rows"
            | "grid.filter_list_max"
            | "grid.filter_pick_max"
            | "grid.filter_strip"
            | "grid.col_type_icons"
            | "grid.col_key_icons"
            | "grid.filter_server"
            | "grid.filter_fill_pages"
            | "grid.filter_server_values_max"
            | "grid.filter_values_budget_ms"
            | "editor.quote_idents" => self.apply_grid_edit_cfg(),
            "grid.fk_follow" => self.grid_fk_sync(),
            "editor.dblclick" | "editor.triple_click" | "editor.dblclick_underscore" => {
                self.apply_click_policy();
            }
            // 줄 끝 설명·Ctrl 홀드 라벨(docs/111 · Ctrl 키 분류 D-313) = 활성 탭 다시 합성.
            "editor.desc_inline"
            | "editor.desc_inline_what"
            | "editor.desc_inline_chars"
            | "ctrl.desc_inline"
            | "ctrl.desc_scope"
            | "ctrl.full_kb"
            | "ctrl.off_kb"
            | "ctrl.bookmark_label"
            | "ctrl.bookmark_scope" => {
                self.inline_key.clear();
                self.inline_sync();
            }
            k if k.starts_with("bookmark.") => {
                self.bookmarks.apply_settings(&self.settings);
                let on = self.bookmarks.enabled;
                self.act_bar.set_item_visible("view.bookmarks", on);
                if !on && self.bm_panel.is_visible() {
                    self.bm_panel.set_visible(false);
                    self.layout();
                }
                self.bm_sync_ui();
            }
            _ => return false,
        }
        true
    }

    /// 설정 즉시 반영 — 창 최상위·로그·메모리·스크롤·줄 번호·인텔리센스(`window.` · `log.` · `mem.` · `editor.scroll` · `intel.`). 맞는 키가 없으면 `false`.
    fn apply_setting_editor(&mut self, key: &str) -> bool {
        match key {
            // ★ 아웃라인 표시(T-422 · `outline.*`) — 패널 토글·트리·추종이 설정 한 벌을 본다.
            k if k.starts_with("outline.") => self
                .outline_panel
                .set_cfg(crate::outline_panel::outline_cfg(&self.settings)),
            "window.always_on_top" => self.apply_on_top(),
            "window.transparency"
            | "window.transparency_blur"
            | "window.dialog_keeps_active"
            | "window.blur_grace_ms" => self.apply_transparency(),
            "log.always_on_top" => self.log_win.set_on_top(self.settings.flag(key)),
            "mem.always_on_top" => self.mem_win.set_on_top(self.settings.flag(key)),
            "mem.detail" => self.mem_win.set_detail(self.settings.flag(key)),
            "mem.statusbar" | "mem.status_refresh_ms" => {
                self.mem_status = (0, None);
                self.redraw();
            }
            "grid.scroll" => {
                let on = self.settings.get(key) == Some("row");
                self.grid.set_row_snap(on);
                self.log_win.set_row_snap(on);
            }
            k if k.starts_with("scroll.fast") => self.apply_fast_scroll(),
            "editor.scroll" => self
                .editors
                .set_scroll_snap(self.settings.get(key) == Some("row")),
            "ui.scrollbars" => self.apply_scrollbars(),
            "editor.line_numbers" => self.editors.set_line_numbers(self.settings.flag(key)),
            k if k.starts_with("intel.") => {
                self.intel.set_cfg(self.intel_cfg());
                // 별칭 두 설정은 Generate SQL도 쓴다(10-15).
                if matches!(k, "intel.alias_style" | "intel.alias_upper") {
                    let o = gen_opts_from(&self.settings);
                    self.explorer.set_gen_opts(o);
                }
                self.explorer
                    .set_preload(self.settings.flag("intel.preload"));
                self.explorer
                    .set_routines(self.settings.flag("intel.from_routines"));
                // 조건 바 완성도 같은 기준을 따른다(`intel.key_passthrough` · `intel.min_chars` · 10-07).
                self.apply_grid_edit_cfg();
            }
            _ => return false,
        }
        true
    }

    /// 설정 즉시 반영 — 편집기 표시·짝·큰 파일·되돌리기·프로젝트·검색·배치(`editor.` 나머지 · `file.large_*` · `project.` · `search.` · `layout.`). 맞는 키가 없으면 `false`.
    /// ★ 고속 스크롤 설정 → nexa-ctl 전역 [`nexa_ctl::set_fast_scroll`](8영역의 `ScrollBars`·가속기·HUD가 그때그때 읽는다) +
    ///   결과 그리드 override(`scroll.fast_grid_extra` = 한 번 먼저 오르고 상한 두 배). 시작 때와 `scroll.*` 변경 때.
    /// ★ 스크롤바 표시 방식(`ui.scrollbars` · 사용자 11-11): nexa-ctl 전역 자동 숨김 지연 한 곳(0 = 항상 표시 · 그 밖 = 기본 2초).
    ///   모든 `ScrollBars`가 그때그때 읽으므로 영역별로 값을 들고 다니지 않는다(핫스왑).
    pub(crate) fn apply_scrollbars(&mut self) {
        use nexa_ctl::controls::scroll::{set_hide_delay_ms, DEFAULT_HIDE_MS};
        let always = self.settings.get("ui.scrollbars") == Some("always");
        set_hide_delay_ms(if always { 0 } else { DEFAULT_HIDE_MS });
        self.redraw();
    }

    pub(crate) fn apply_fast_scroll(&mut self) {
        let (step, max) = nsql_settings::scroll_speed_params(
            self.settings.get("scroll.fast_speed").unwrap_or("fast"),
        );
        let cfg = nexa_ctl::FastScroll {
            enabled: self.settings.flag("scroll.fast"),
            step,
            max,
            window_ms: self.settings.int("scroll.fast_window_ms").clamp(20, 2000) as u64,
            hud: self.settings.flag("scroll.fast_hud"),
            hud_pos: nexa_ctl::HudPos::parse(
                self.settings
                    .get("scroll.fast_hud_pos")
                    .unwrap_or("top_right"),
            ),
            hud_hold_ms: self
                .settings
                .int("scroll.fast_hud_hold_ms")
                .clamp(0, 10_000) as u64,
            hud_fade_ms: self
                .settings
                .int("scroll.fast_hud_fade_ms")
                .clamp(50, 10_000) as u64,
        };
        nexa_ctl::set_fast_scroll(cfg);
        let grid = self
            .settings
            .flag("scroll.fast_grid_extra")
            .then(|| nexa_ctl::FastScroll {
                step: step.saturating_sub(1).max(1),
                max: max.saturating_mul(2),
                ..cfg
            });
        // 모든 결과 탭 그리드에(활성 그리드 하나만 바꾸면 다른 탭·새 탭은 전역 ×16에 머문다 · 사용자 10-06).
        self.all_grids().for_each(|g| g.set_fast_override(grid));
        self.redraw();
    }

    fn apply_setting_misc(&mut self, key: &str) -> bool {
        match key {
            "editor.diff_marks" => self.editors.set_diff_marks(self.settings.flag(key)),
            "editor.git_gutter" => self.editors.set_git_gutter(self.settings.flag(key)),
            // ★ `&` 치환 모드(D-141 · 10-30): 설정 화면에서 바꿔도 열린 세션의 러너에 바로(상태줄 팝업과 같은 길).
            "script.define" => self.define_apply_live(),
            // 자동 닫기(코어 설정) = 편집기 옵션 한 벌을 다시 계산해 적용(키 접두가 확장 것이 아니라 None으로).
            "editor.auto_close_pairs"
            | "editor.pair_kinds"
            | "editor.pair_in_strings"
            | "editor.pair_match" => self.apply_extensions(None),
            "file.large_l1_mb"
            | "file.large_l1_lines"
            | "file.large_l2_mb"
            | "file.large_l2_lines" => {
                self.editors.set_large_cfg(large_cfg(&self.settings));
            }
            "file.large_ext_level" | "file.large_syntax_level" => {
                let (ext, syn) = large_feature_levels(&self.settings);
                self.editors.set_large_feature_levels(ext, syn);
                self.redraw();
            }
            "editor.undo_group_ms" | "editor.undo_giant_mb" => {
                let (ms, giant) = undo_rules(&self.settings);
                self.editors.set_undo_rules(ms, giant);
            }
            "editor.max_occurrences" => {
                let cap = self.occurrence_cap();
                self.editors.set_max_regions(cap);
            }
            "editor.undo_budget_mb" => self
                .editors
                .set_undo_budget(self.settings.int(key).max(1) as usize * 1024 * 1024),
            // 확장 관리자 켬/끔(설정 창에서 바꿔도) = 확장 효과 전체 재적용 + 활동 막대 아이콘.
            "project.preview_tab"
            | "project.scan_max"
            | "project.scan_threads"
            | "file.show_hidden"
            | "file.show_dot" => self.sync_project_panel_opts(),
            // 제외 폴더(카드에서 직접 고친 경우) = Ctrl+P 캐시 낡음.
            "project.exclude" | "project.gitignore" => self.goto_files_at = None,
            "search.history_max" => self
                .search_history
                .borrow_mut()
                .set_max(self.settings.int(key).max(0) as usize),
            "search.history_view" => {
                self.search_history
                    .borrow_mut()
                    .set_view(search_history::HistoryView::parse(
                        self.settings.get(key).unwrap_or("dropdown"),
                    ))
            }
            "search.history_rows" => self
                .search_history
                .borrow_mut()
                .set_rows(self.settings.int(key).max(1) as usize),
            "extensions.enabled" => {
                self.apply_extensions(None);
                self.layout();
            }
            // ★ AI 어시스턴트(docs/110 · 11-11).
            "ai.enabled" => self.ai_apply_enabled(),
            "ai.provider" => self.ai_apply_provider_default(),
            "ai.mode"
            | "ai.model"
            | "ai.effort"
            | "ai.auto"
            | "ai.cli_path"
            | "ai.permission_mode"
            | "ai.bare"
            | "ai.max_rows"
            | "ai.timeout_secs"
            | "ai.stall_secs"
            | "ai.max_tokens"
            | "ai.layout_cache_sessions"
            | "ai.history_keep_days"
            | "ai.mcp_port"
            | "ai.codex_path"
            | "ai.side"
            | "ai.side_width"
            | "ai.codex_mode"
            | "ai.codex_effort"
            | "ai.codex_auto"
            | "ai.composer_max_lines"
            | "ai.verbosity"
            | "ai.result_tabs"
            | "ai.mcp_timeout_secs"
            | "ai.codex_model" => self.ai_sync_panel(),
            "editor.line_height_mode" | "editor.line_height" => {
                self.apply_line_height();
                self.layout();
            }
            "editor.minimap"
            | "editor.split_max"
            | "editor.split_layout"
            | "editor.minimap_width"
            | "editor.minimap_min_cols"
            | "editor.minimap_scale"
            | "editor.minimap_side"
            | "editor.minimap_autohide"
            | "editor.minimap_sections"
            | "editor.minimap_dirty"
            | "editor.minimap_git"
            | "editor.minimap_box_color"
            | "editor.minimap_border"
            | "editor.minimap_viewport"
            | "editor.minimap_click"
            | "editor.minimap_find"
            | "editor.minimap_errors" => self.apply_minimap(),
            "editor.word_wrap" => self.apply_word_wrap(),
            "vars.secret_names" => {
                nsql_script::set_secret_keywords(
                    self.settings
                        .get(key)
                        .unwrap_or(nsql_script::SECRET_NAMES_DEFAULT),
                );
                self.redraw();
            }
            // 자원 거버너(T-90a/d · docs/39): 상한 세터 4종 · 모드가 바뀌면 원장 키 전부 재적용(실효 값이 바뀌므로).
            "log.max_lines" => self
                .log_win
                .set_max_lines(self.settings.int(key).max(100) as usize),
            "editor.undo_max" => self
                .editors
                .set_undo_max(self.settings.int(key).max(1) as usize),
            "ui.glyph_cache" => {
                nexa_gfx::text::set_glyph_cache_max(self.settings.int(key).max(256) as usize);
            }
            "file.icon_cache" => {
                nexa_fs::shell::set_icon_cache_max(self.settings.int(key).max(16) as usize);
            }
            "txlog.max_entries" => {
                let n = self.settings.int("txlog.max_entries").max(16) as usize;
                self.txlog.set_cap(n);
            }
            "perf.boost" => {
                // 향상 모드 켬/끔 = 강제 대상 키를 전부 다시 적용(실효 값이 바뀐다 · 저장값은 그대로).
                let keys: Vec<&'static str> =
                    nsql_settings::perf::BOOST.iter().map(|(k, _)| *k).collect();
                for k in keys {
                    self.apply_setting(k);
                }
                let on = self.settings.flag(key);
                self.sess.status = t(if on {
                    Msg::StPerfBoostOn
                } else {
                    Msg::StPerfBoostOff
                })
                .into();
                self.layout();
            }
            "ui.menu_icons" => nexa_ctl::controls::set_menu_icons(self.settings.flag(key)),
            "ui.clipboard_probe" => {}
            "perf.mode" => {
                let keys: Vec<&'static str> = nsql_settings::PERF.iter().map(|(k, _)| *k).collect();
                for k in keys {
                    self.apply_setting(k);
                }
                self.sess.status = tf(
                    Msg::StPerfMode,
                    &[t(self.settings.perf_mode_display().label())],
                );
            }
            "editor.tab_size"
            | "editor.indent_spaces"
            | "editor.detect_indent"
            | "editor.tab_stops"
            | "editor.auto_indent"
            | "editor.smart_indent"
            | "editor.indent_to_bracket"
            | "editor.trim_auto_whitespace"
            | "editor.invisible_codes"
            | "editor.indent_rules" => self.apply_indent(),
            "file.eol_new" => self
                .editors
                .set_default_eol(eol::default_eol(self.settings.get(key).unwrap_or("auto"))),
            "editor.rulers" => self
                .editors
                .set_rulers(parse_rulers(self.settings.get(key).unwrap_or("80"))),
            "editor.rulers_show"
            | "editor.ruler_color"
            | "editor.ruler_alpha"
            | "editor.highlight_selection"
            | "editor.occurrence_max_chars" => self.apply_ruler_style(),
            k if k.starts_with("editor.occurrence_") => self.apply_occurrence_style(),
            "editor.tab_accent_color" => self.apply_tab_accent(),
            "ui.font_face" => {
                let pref = self.settings.get(key).map(str::to_string);
                if let Some(l) =
                    nexa_font::ui_font(pref.as_deref()).or_else(|| nexa_font::ui_font(None))
                {
                    self.ui_font = l.font;
                }
                self.layout();
            }
            "ui.flash_font_face" => self.apply_flash_font(),
            "extensions.tab_badge" => self.editors.set_view_tab_badge(self.settings.flag(key)),
            "extensions.disabled" => self.apply_extensions(None),
            // 확장 공통 "확장 사용"(사용자 10-07) — 목록으로 되돌려 적용.
            k if k.starts_with("ext.") && k.ends_with(".use") => self.ext_use_changed(k),
            // 확장 설정(정적 `ext.rainbow_pairs.*` · 동적 메타 `settings` · 146차) = 그 접두의 확장에만 재적용.
            k if k.starts_with("ext.") => self.apply_extensions(Some(k)),
            "editor.text_pad_left" => self
                .editors
                .set_text_inset(self.settings.int(key).clamp(0, 32) as i32),
            "tabs.tooltip" => self.editors.set_tooltip(self.settings.flag(key)),
            "log.template" => self
                .log_win
                .set_template(self.settings.get(key).unwrap_or("")),
            "log.columns" => self
                .log_win
                .set_columns(self.settings.get(key).unwrap_or("")),
            "log.kinds" => self.log_win.set_kinds(self.settings.get(key).unwrap_or("")),
            "log.session_filter" => self
                .log_win
                .set_session_filter(self.settings.get(key).unwrap_or("")),
            "log.file" | "log.file_format" | "log.file_max_kb" => self.rebuild_log_hub(),
            "log.switch_scale" => self.log_win.set_switch_scale(self.settings.int(key)),
            "grid.max_rows" => {
                let n = self.settings.int(key).max(0) as usize;
                self.all_grids().for_each(|g| g.set_default_page_rows(n));
            }
            "grid.auto_fetch" => {
                let on = self.settings.flag(key);
                self.all_grids().for_each(|g| g.set_auto_fetch(on));
            }
            "grid.result_tabs" | "grid.result_tabbar_single" | "grid.result_tab_title" => {
                self.apply_result_tab_opts();
            }
            "tabs.rows" => {
                let multi = self.settings.get(key) != Some("single");
                self.editors.set_multiline_tabs(multi);
                self.layout();
            }
            "log.wrap" => self.log_win.set_wrap(self.settings.flag(key)),
            "log.dev_mode" | "log.dev_layers" => self.apply_detail_mask(),
            "log.newest_first" => self.log_win.set_newest_first(self.settings.flag(key)),
            "log.autoscroll" => self.log_win.set_autoscroll(self.settings.flag(key)),
            "log.format" => self
                .log_win
                .set_format(self.settings.get(key).unwrap_or("raw")),
            k if k.starts_with("key.") => {
                self.keymap = Keymap::from_settings(&self.settings);
                self.sync_menu_shortcuts();
                self.apply_menu_decor();
                self.keys_win.refresh(&self.keymap);
                // ★ T-39 키맵 그리드: 설정 창 단축키 카드의 충돌 메모도 다시.
                self.prefs_key_conflicts();
            }
            k if k.starts_with("editor.whitespace") || k.starts_with("editor.show_") => {
                let ws = whitespace_style(&self.settings);
                self.editors.set_whitespace(ws);
                // 설정 창에서 바꾼 직후 편집기에 바로 보여야 한다(사용자 09-17) · 로그 창에 적용 사실을 남긴다(진단).
                self.log_win.push(LogEntry::new(
                    LogKind::Info,
                    tf(
                        Msg::StWhitespaceApplied,
                        &[
                            self.settings
                                .get("editor.whitespace")
                                .unwrap_or("selection"),
                            self.settings.get("editor.whitespace_chars").unwrap_or(""),
                        ],
                    ),
                ));
                self.redraw();
            }
            "editor.font_size" => {
                // 글꼴 px가 바뀌면 배수 줄 간격도 다시(docs/118).
                self.apply_line_height();
                self.layout();
            }
            "ui.font_size"
            | "ui.menu_font_size"
            | "grid.font_size"
            | "explorer.width"
            | "explorer.font_size"
            | "layout.editor_split_pct"
            | "layout.editor_min_px"
            | "layout.result_min_px" => {
                self.layout();
            }
            _ => return false,
        }
        true
    }

    /// 편집기 탭 유형별 활성 줄 색(사용자 09-22): 설정 `editor.tab_line_{scratch,file,preview}`(`#RRGGBB` · 빈 값 = 기본) —
    /// 기본 = 스크립트 warn(미저장 주의) · 파일 accent · 미리보기 text_dim(임시). 테마·설정이 바뀔 때 다시 계산.
    /// ★ 플래시 메시지 글꼴(사용자 10-07): `ui.flash_font_face` 비면 UI 글꼴(시스템 기본) = `None` · 이름이면 그 얼굴(못 찾으면 UI 글꼴).
    pub(crate) fn apply_flash_font(&mut self) {
        let face = self
            .settings
            .get("ui.flash_font_face")
            .unwrap_or("")
            .trim()
            .to_string();
        self.flash_font = if face.is_empty() {
            None
        } else {
            nexa_font::ui_font(Some(&face)).map(|l| l.font)
        };
    }

    pub(crate) fn apply_tab_line_colors(&mut self) {
        let pick = |s: &Settings, key: &str, dflt: Option<nexa_ctl::Color>| {
            color_alpha_setting(s, key).0.or(dflt)
        };
        let c = [
            pick(
                &self.settings,
                "editor.tab_line_unsaved",
                Some(self.theme.warn),
            ),
            // ★ 파일 탭 색은 **명시**한다 — `None`은 탭 바에서 "바 공통 accent"(= 활성 탭의 유형 색)로 떨어져 미저장 탭이 활성인
            //   채 파일 탭을 묶으면 파일 탭 줄까지 주황이 됐다(사용자 09-23 "각 탭의 색을 유지"). 기본 = **진한 회색**(사용자 09-28
            //   "일반 파일은 진한 회색으로 구분선·닫음/수정 표시" · 다크 테마는 배경에 묻히지 않게 밝은 회색).
            pick(
                &self.settings,
                "editor.tab_line_file",
                Some(if self.theme.is_dark {
                    nexa_ctl::Color(0x009A_9A9A)
                } else {
                    nexa_ctl::Color(0x005A_5A5A)
                }),
            ),
            pick(
                &self.settings,
                "editor.tab_line_preview",
                // 미리보기 = 보라 계열(사용자 09-28 "흐린 색은 식별이 안 된다" → 추천색 #9B6BD6 · 라이트/다크 둘 다 보임).
                Some(nexa_ctl::Color(0x009B_6BD6)),
            ),
        ];
        self.editors.set_tab_line_colors(c);
        // 닫기 상자 표시(09-28): always(기본) / hover — 편집기 탭 + 지금·잠든 결과 탭 바 전부.
        let close_always = self.settings.get("editor.tab_close_show") != Some("hover");
        self.editors.set_close_always(close_always);
        self.panel.set_close_always(close_always);
        for p in self.panels.values_mut() {
            p.set_close_always(close_always);
        }
        // ★ 미저장 탭 이름 색(사용자 09-28): 켬/끔 + 색(빈 값 = 미저장 줄 색).
        self.editors.set_tab_unsaved(
            self.settings.flag("editor.tab_unsaved_text"),
            color_alpha_setting(&self.settings, "editor.tab_unsaved_color").0,
        );
    }

    /// 개발자 모드 마스크(`log.dev_mode` × `log.dev_layers` · 향상 모드는 dev_mode를 끈다) → nsql-log 전역 게이트.
    pub(crate) fn apply_detail_mask(&mut self) {
        let on = self.settings.flag("log.dev_mode");
        let mask = if on {
            nsql_log::parse_detail_layers(self.settings.get("log.dev_layers").unwrap_or(""))
        } else {
            0
        };
        nsql_log::set_detail_mask(mask);
        self.log_win.set_dev(on);
        self.log_win.set_dev_mask(nsql_log::parse_detail_layers(
            self.settings.get("log.dev_layers").unwrap_or(""),
        ));
    }

    /// 실행 상태 카드 설정(`run.toast` · `run.toast_hide_ms` · 불투명도는 토스트와 공용 `ui.toast_alpha`).
    pub(crate) fn apply_run_toast(&mut self) {
        let (on, hide, alpha) = (
            self.settings.flag("run.toast"),
            self.settings.int("run.toast_hide_ms"),
            self.settings.int("ui.toast_alpha"),
        );
        let (prog, fade_to, spent) = (
            self.settings.flag("ui.toast_progress"),
            self.settings.int("ui.toast_fade_to"),
            self.settings.int("ui.toast_bar_spent"),
        );
        let tick = self.settings.int("run.toast_tick_ms");
        self.run_toast.configure(on, hide, alpha);
        self.run_toast
            .configure_ai(self.ai_enabled() && self.settings.flag("ai.error_offer"));
        let hint = if self.ai_enabled() && !self.settings.flag("ai.error_offer") {
            t(Msg::AiErrOfferCardOn).to_string()
        } else {
            String::new()
        };
        self.run_toast.configure_ai_hint(&hint);
        self.run_toast
            .configure_copy(self.settings.int("ui.copy_feedback_ms"));
        self.run_toast.configure_progress(prog, fade_to, spent);
        self.run_toast.configure_tick(tick);
        self.run_toast.configure_stack(
            self.settings.flag("run.toast_follow"),
            self.settings.int("run.toast_max"),
        );
    }

    /// `ui.theme` + OS 판정으로 팔레트를 다시 고르고 전체를 다시 그린다.
    pub(crate) fn apply_theme(&mut self) {
        let wt = self.window.as_ref().and_then(|w| w.theme());
        self.theme = theme::resolve_with_preset(
            self.settings.theme_mode(),
            wt,
            self.settings.get("editor.color_preset"),
            &|k| self.settings.get(k).map(str::to_string),
        );
        self.apply_tab_line_colors();
        self.log_win.redraw();
        if let Some(w) = &self.window {
            w.set_theme(theme::window_theme(self.settings.theme_mode()));
        }
        self.redraw();
    }

    /// Ctrl/⌘+⇧T — System → Light → Dark 순환 · 저장.
    pub(crate) fn cycle_theme(&mut self) {
        let next = self.settings.theme_mode().next();
        let _ = self.settings.set("ui.theme", next.as_str());
        self.persist_settings();
        self.apply_theme();
        self.relabel();
        self.sess.status = tf(Msg::StThemeChanged, &[t(next.label())]);
    }

    /// 보기 ▸ 테마 하위 메뉴 항목(시스템 · 라이트 · 다크 · 현재 값 ✓) — 시스템 항목은 **지금 OS가 고른 쪽**을 함께(`시스템 (다크)` · 언어 메뉴처럼
    /// 현재 상태 표시 · 사용자 10-07). 상태는 [`Self::refresh_theme_state`]가 메뉴를 열 때마다 새로 읽는다.
    pub(crate) fn theme_menu_entries(&self) -> Vec<nexa_ctl::MenuEntry> {
        let cur = self.settings.theme_mode();
        // ★ "시스템 (다크)"의 괄호 = **OS의 설정값**(언어 메뉴 "System (한국어)"와 같은 기준 · 사용자 10-13) — 지금 적용된 테마가 아니라
        //   OS 조회(Windows 레지스트리 우선 · 그 밖 창 판정 · `theme::system_dark` 순서) · 모르면 지금 테마.
        let os = theme::system_prefers_dark();
        let wt = self
            .window
            .as_ref()
            .and_then(|w| w.theme())
            .map(|t| matches!(t, winit::window::Theme::Dark));
        let sys_dark = theme::system_dark(os, wt, cfg!(windows)).unwrap_or(self.theme.is_dark);
        let resolved = if sys_dark {
            nsql_settings::ThemeMode::Dark
        } else {
            nsql_settings::ThemeMode::Light
        };
        nsql_settings::ThemeMode::ALL
            .iter()
            .map(|m| {
                let mark = if *m == cur { "✓ " } else { "   " };
                let label = if *m == nsql_settings::ThemeMode::System {
                    format!("{mark}{} ({})", t(m.label()), t(resolved.label()))
                } else {
                    format!("{mark}{}", t(m.label()))
                };
                nexa_ctl::MenuEntry::Item(nexa_ctl::ComboItem::new(
                    format!("view.theme:{}", m.as_str()),
                    label,
                ))
            })
            .collect()
    }

    /// ★ 풀다운을 열기 직전(사용자 10-07 "메뉴가 새로 그려질 때마다 현재 상태를 읽어 최신 정보로 · 모든 OS"): OS 테마를 다시 읽어
    /// System 모드면 바뀐 쪽으로 즉시 적용(Windows 레지스트리 · mac `defaults` · Linux `gsettings` = `theme::resolve`) · 메뉴 라벨(`시스템 (다크)`) 갱신.
    /// 비용 = 메뉴바 클릭마다 OS 조회 1 + 메뉴 재구성 1(mac/Linux는 외부 명령 한 번 · 사용자 동작에만 묶임).
    pub(crate) fn refresh_theme_state(&mut self) {
        let wt = self.window.as_ref().and_then(|w| w.theme());
        let fresh = theme::resolve(self.settings.theme_mode(), wt);
        if fresh.is_dark != self.theme.is_dark {
            self.apply_theme();
        }
        self.rebuild_menus();
    }

    /// 보기 ▸ 언어 하위 메뉴 항목(시스템 + 지원 언어 endonym · 현재 설정 값 ✓).
    pub(crate) fn lang_menu_entries(&self) -> Vec<nexa_ctl::MenuEntry> {
        let cur = self
            .settings
            .get("ui.lang")
            .unwrap_or(nsql_settings::LANG_SYSTEM)
            .to_string();
        let mut v = vec![(
            nsql_settings::LANG_SYSTEM.to_string(),
            format!(
                "{} ({})",
                t(Msg::ValSystem),
                nsql_i18n::system_lang().endonym()
            ),
        )];
        v.extend(
            nsql_i18n::Lang::ALL
                .iter()
                .map(|l| (l.code().to_string(), l.endonym().to_string())),
        );
        v.into_iter()
            .map(|(code, label)| {
                let mark = if code == cur { "✓ " } else { "   " };
                nexa_ctl::MenuEntry::Item(nexa_ctl::ComboItem::new(
                    format!("view.lang:{code}"),
                    format!("{mark}{label}"),
                ))
            })
            .collect()
    }

    /// 테마를 값으로 지정(메뉴 하위 항목 · `system`/`light`/`dark`) · 저장 · 적용 · 라벨(✓) 다시.
    pub(crate) fn set_theme_code(&mut self, code: &str) {
        let Some(mode) = nsql_settings::ThemeMode::parse(code) else {
            return;
        };
        let _ = self.settings.set("ui.theme", mode.as_str());
        self.persist_settings();
        self.apply_theme();
        self.relabel();
        self.sess.status = tf(Msg::StThemeChanged, &[t(mode.label())]);
        self.redraw();
    }

    /// 언어를 코드로 지정(메뉴 하위 항목 · `system`/`en`/`ko`) · 저장 · 전환 · 라벨 다시.
    pub(crate) fn set_lang_code(&mut self, code: &str) {
        let valid =
            code == nsql_settings::LANG_SYSTEM || nsql_i18n::Lang::from_code(code).is_some();
        if !valid {
            return;
        }
        let _ = self.settings.set("ui.lang", code);
        self.persist_settings();
        let next = self.settings.lang();
        nsql_i18n::set_lang(next);
        nsql_script::set_lang(nsql_script::Lang::from_code(next.code()));
        self.relabel();
        let shown = if code == nsql_settings::LANG_SYSTEM {
            format!("{} ({})", t(Msg::ValSystem), next.endonym())
        } else {
            next.endonym().to_string()
        };
        self.sess.status = tf(Msg::StLangChanged, &[&shown]);
        self.redraw();
    }

    /// Ctrl/⌘+⇧L — 언어 전환 · 저장 · 라벨 다시 만들기.
    pub(crate) fn toggle_lang(&mut self) {
        // 순환 = 시스템 → 언어들 → 시스템(설정 값 기준 · 사용자 10-04 "언어에도 시스템").
        let cur = self
            .settings
            .get("ui.lang")
            .unwrap_or(nsql_settings::LANG_SYSTEM);
        let next_code = match nsql_i18n::Lang::ALL.iter().position(|l| l.code() == cur) {
            None => nsql_i18n::Lang::ALL[0].code(),
            Some(i) => nsql_i18n::Lang::ALL
                .get(i + 1)
                .map_or(nsql_settings::LANG_SYSTEM, |l| l.code()),
        };
        let _ = self.settings.set("ui.lang", next_code);
        self.persist_settings();
        let next = self.settings.lang();
        nsql_i18n::set_lang(next);
        nsql_script::set_lang(nsql_script::Lang::from_code(next.code()));
        self.relabel();
        let shown = if next_code == nsql_settings::LANG_SYSTEM {
            format!("{} ({})", t(Msg::ValSystem), next.endonym())
        } else {
            next.endonym().to_string()
        };
        self.sess.status = tf(Msg::StLangChanged, &[&shown]);
        self.redraw();
    }

    /// 설정 키 → 순서/표시 편집 창 어댑터(지금 = 상태바 항목 하나).
    pub(crate) fn order_spec_for(key: &str) -> Option<crate::order_win::OrderSpec> {
        if key == super::toolbar::TOOLBAR_ORDER_KEY {
            return Some(crate::order_win::OrderSpec {
                key: super::toolbar::TOOLBAR_ORDER_KEY,
                title: Msg::WinToolbarOrder,
                blocks: super::toolbar::toolbar_order_blocks,
                to_setting: super::toolbar::toolbar_order_setting,
                label: super::toolbar::toolbar_order_label,
                // ★ T-278(10-30): 그룹 숨김 허용(잠금 없음) · 그룹 안 버튼 순서 이동 허용.
                locked: &[],
                child_move: true,
                free: false,
            });
        }
        // 제외 폴더(Goto Anything 색인 · 사용자 10-07 "설정에서 추가/삭제") = 자유 항목 모드.
        if key == super::goto::EXCLUDE_KEY {
            return Some(super::goto::exclude_spec());
        }
        (key == crate::statusbar::KEY).then_some(crate::order_win::OrderSpec {
            key: crate::statusbar::KEY,
            title: Msg::WinStatusLayout,
            blocks: crate::statusbar::blocks,
            to_setting: crate::statusbar::to_setting,
            label: crate::statusbar::label,
            locked: crate::statusbar::LOCKED,
            child_move: true,
            free: false,
        })
    }

    /// 순서/표시 편집 창 열기 요청(설정 창 [편집…] · 기동 명령 `order.open:<키>`) — 모르는 키 = 무시. 실제 열기는 이벤트 루프에서.
    pub(crate) fn open_order_editor(&mut self, key: &str) {
        // 툴바의 표시(`toolbar.hidden`)·배치(`toolbar.layout`) 카드 = 둘을 함께 고치는 툴바 편집으로.
        let key = if matches!(key, "toolbar.hidden" | "toolbar.layout" | "toolbar.items") {
            super::toolbar::TOOLBAR_ORDER_KEY
        } else {
            key
        };
        let Some(spec) = Self::order_spec_for(key) else {
            return;
        };
        let v = if key == super::toolbar::TOOLBAR_ORDER_KEY {
            self.toolbar_order_value()
        } else {
            self.settings.get(key).unwrap_or("").to_string()
        };
        self.order_win.set(spec, &v);
        self.open_order = true;
    }

    /// 편집 창 열기 — 설정 창이 열려 있으면 그 위에(소유자 = 설정 창 · 메인 소유면 설정 창 뒤로 숨는다).
    pub(crate) fn open_order_window(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        let owner = self.prefs_win.window().or(self.window.as_deref());
        let near = owner.and_then(|w| {
            w.outer_position()
                .ok()
                .map(|p| (p.x, p.y, w.outer_size().width))
        });
        self.order_win.open(
            el,
            crate::theme::window_theme(self.settings.theme_mode()),
            near,
            owner,
        );
    }

    /// ★ 진행 표시 링(혜성) 전역 스타일(사용자 10-07) → nexa-ctl(모든 TextBox가 상속 · 성능 향상 모드 = `ui.busy_ring` 강제 off).
    ///   툴팁 기본 자리(`ui.tooltip_above`)도 여기서 같이 전역에(시작 때 한 번).
    pub(crate) fn apply_busy_style(&mut self) {
        nexa_ctl::set_tooltip_above(self.settings.flag("ui.tooltip_above"));
        nexa_ctl::natural::set_enabled(self.settings.flag("ui.sort_natural"));
        let color = self
            .settings
            .get("ui.busy_ring_color")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .and_then(|v| nexa_ctl::color_from_hex(v.trim_start_matches('#')));
        nexa_ctl::set_busy_style(nexa_ctl::BusyStyle {
            enabled: self.settings.flag("ui.busy_ring"),
            width: self.settings.int("ui.busy_ring_width").clamp(1, 8) as f32,
            color,
            lap_ms: self.settings.int("ui.busy_ring_lap_ms").clamp(300, 5000) as u32,
            hold_ms: self.settings.int("ui.busy_ring_hold_ms").clamp(0, 5000) as u32,
            done_ms: self.settings.int("ui.busy_ring_done_ms").clamp(0, 10000) as u32,
        });
    }

    /// 탭 이동 기록 설정(사용자 10-07 · 설정 ▸ 탭 동작) → `Editors`에(메모리 기록 · 닫힘 뒤 선택 규칙).
    pub(crate) fn apply_tab_history_cfg(&mut self) {
        let on = self.settings.flag("tabs.history");
        let max = self.settings.int("tabs.history_max").clamp(1, 1000) as usize;
        let use_hist = on && self.settings.flag("tabs.close_use_history");
        let prev = self.settings.get("tabs.close_select") == Some("prev");
        self.editors.set_tab_history_cfg(on, max, use_hist, prev);
    }

    /// 편집 창의 변경 통지 — 저장 → 즉시 반영(빈 값 = 기본 = 줄을 지운다) · 설정 창 카드도 새 값으로.
    pub(crate) fn order_changed(&mut self, key: &str, value: &str) {
        if key == super::toolbar::TOOLBAR_ORDER_KEY {
            self.apply_toolbar_order(value);
            self.prefs_win.refresh(&self.settings);
            self.prefs_win.redraw();
            return;
        }
        let r = if value.is_empty() {
            self.settings.reset(key).map(|_| ())
        } else {
            self.settings.set(key, value).map(|_| ())
        };
        if r.is_ok() {
            if key == super::goto::EXCLUDE_KEY {
                // 제외 규칙이 바뀌면 Ctrl+P 파일 캐시는 낡은 것(다음 열기 때 다시 열거).
                self.goto_files_at = None;
            }
            self.persist_settings();
            self.redraw();
            self.prefs_win.refresh(&self.settings);
            self.prefs_win.redraw();
        }
    }

    pub(crate) fn persist_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.sess.status = tf(Msg::CfgSaveFailed, &[&e.to_string()]);
        }
    }

    /// 언어가 바뀌면 컨트롤 문자열을 다시 만든다. TextBox는 placeholder 교체 API가 없어 본문을 보존해 재생성.
    pub(crate) fn relabel(&mut self) {
        let tabs = self.editors.tab_list_dirty();
        self.menubar.set_menus(App::build_menus_with(
            &self.recent_files(),
            &tabs,
            self.demo_ready,
            self.gate_shown.unwrap_or(false),
            self.project_menu_entries(),
            (self.theme_menu_entries(), self.lang_menu_entries()),
            self.settings.flag("editor.word_wrap"),
        ));
        let layout = self.tool_dock.layout();
        self.tool_dock = App::build_tool_dock();
        self.tool_dock.apply_layout(&layout);
        let _ = self.tool_dock.take_actions();
        self.apply_toolbar_visibility();
        self.conn_win.relabel();
        // ★ 생성 때 굳힌 글(플레이스홀더 · 버튼 · 스위치)도 전부(사용자 10-13 영어 화면 실기: 패널 필터 · 설정 창 · 로그 창 · 라이선스 창).
        self.explorer.relabel();
        self.search.relabel();
        self.project_panel.relabel();
        self.bm_panel.relabel();
        self.outline_panel.relabel();
        self.ext_panel.relabel();
        self.prefs_win.relabel();
        self.log_win.relabel();
        self.license_win.relabel();
        self.sessions_win.relabel();
        self.txlog_win.relabel();
        self.mem_win.relabel();
        self.findobj_win.relabel();
        // 편집기 탭은 건드리지 않는다(사용자 10-07 "언어를 바꾸는 행위가 편집기 탭에 변경을 할 필요가 없다") — 종전 `rebuild_boxes`가
        //   TextBox를 새로 만들어 캐럿·스크롤·선택·되돌리기 기록을 잃었다. 편집기 placeholder는 비어 있어 언어에 걸린 글이 없다.
        self.layout();
        self.set_focus(self.focus);
    }

    /// 다중 선택 구간 수 상한(`editor.max_occurrences` · 최소 100 · docs/72 §2).
    pub(crate) fn occurrence_cap(&self) -> usize {
        self.settings.int("editor.max_occurrences").max(100) as usize
    }
}

/// ★ 줄 간격 설정 → `LineSpacing`(순수 · docs/118): 방식 `multiple`(값 0.8~3.0 · 기본 1.2) · `exact`/`at_least`(값 px 6~80 · `19` · `19px`) ·
/// 잘못된 값·범위 밖·모르는 방식 = 기본(배수 1.2). 글꼴 px는 호출자가 따로 준다(배수 계산 = nexa-ctl `line_h_for`).
pub(crate) fn line_spacing_from(mode: &str, value: &str) -> nexa_ctl::LineSpacing {
    use nexa_ctl::LineSpacing as L;
    let v = value.trim();
    match mode {
        "exact" | "at_least" => {
            let px = v
                .trim_end_matches("px")
                .trim()
                .parse::<f32>()
                .ok()
                .map(|f| f.round() as i32)
                .filter(|p| (6..=80).contains(p));
            match (mode, px) {
                ("exact", Some(p)) => L::Exact(p),
                ("at_least", Some(p)) => L::AtLeast(p),
                _ => L::Multiple(1.2),
            }
        }
        _ => {
            let k = v.parse::<f32>().ok().filter(|k| (0.8..=3.0).contains(k));
            L::Multiple(k.unwrap_or(1.2))
        }
    }
}

#[cfg(test)]
mod line_height_tests {
    use super::line_spacing_from;
    use nexa_ctl::LineSpacing as L;

    /// 방식 셋 + 단위 `px` + 범위 밖·잘못된 값·모르는 방식 = 기본 배수 1.2.
    #[test]
    fn parses_modes_and_falls_back() {
        assert_eq!(line_spacing_from("multiple", "1.2"), L::Multiple(1.2));
        assert_eq!(line_spacing_from("multiple", " 1.5 "), L::Multiple(1.5));
        assert_eq!(
            line_spacing_from("multiple", "9"),
            L::Multiple(1.2),
            "범위 밖"
        );
        assert_eq!(line_spacing_from("multiple", "abc"), L::Multiple(1.2));
        assert_eq!(line_spacing_from("exact", "19"), L::Exact(19));
        assert_eq!(line_spacing_from("exact", "19px"), L::Exact(19));
        assert_eq!(
            line_spacing_from("exact", "3"),
            L::Multiple(1.2),
            "px 범위 밖 = 기본"
        );
        assert_eq!(line_spacing_from("at_least", "24"), L::AtLeast(24));
        assert_eq!(line_spacing_from("at_least", "x"), L::Multiple(1.2));
        assert_eq!(
            line_spacing_from("weird", "1.2"),
            L::Multiple(1.2),
            "모르는 방식 = 배수"
        );
    }
}
