//! App — 그리기(프레임 합성).
//!
//! main.rs의 `impl App`에서 기능별로 옮긴 조각(docs/93 §4). 상태는 `App` 한 곳 · 여기는 동작만.

use crate::app::damage::{ClipExt, FramePlan};
use crate::*;

/// `paint`가 표면을 빌리기 **전에** 셈해 둔 값과 프레임 공통 수치(221차 T-248 ④) — 세그먼트 메서드 `paint_seg_*`가 함께 본다(읽기 전용).
struct PaintEnv {
    mem_txt: Option<String>,
    autosave_dirty: bool,
    view_mode: bool,
    objlink_tip: Option<(String, Rect)>,
    objlink_buttons: Vec<(&'static str, String, bool)>,
    objlink_hot: usize,
    sig_tip: Option<(String, Rect)>,
    diff_tab: bool,
    ed_rect: Rect,
    zoom_style: nexa_ctl::HudStyle,
    define_txt: String,
    define_on: bool,
    win: Rc<Window>,
    size: winit::dpi::PhysicalSize<u32>,
    s: f32,
    wi: i32,
    hi: i32,
    caret_on: bool,
    th: Theme,
    ui_px: f32,
    mono_px: f32,
    grid_px: f32,
}

impl App {
    pub(crate) fn paint(&mut self) {
        // ★ 221차(T-248 ④): 표면을 잠시 꺼내 지역으로 넘긴다 — 프레임 버퍼 빌림이 `self`를 잡지 않아 세그먼트를 `&mut self` 메서드로 나눌 수 있다
        //   (종전 = `self.surface.as_mut()` 빌림 동안 한 함수 793줄). 그리는 중 `self.surface`는 None(아무도 읽지 않는다 · 끝나면 되돌림).
        let Some(mut surface) = self.surface.take() else {
            return;
        };
        self.paint_on(&mut surface);
        self.surface = Some(surface);
    }

    fn paint_on(&mut self, surface: &mut present::Presenter) {
        // 상태줄 메모리 글은 그리기 빌림 전에(5 s에 한 번 OS 조회 · docs/80).
        let mem_txt = self.mem_status_text();
        // 프로젝트 변경 표식(`*자동 저장` · 세대 비교 · 그리기 빌림 전에 · 사용자 09-28).
        let autosave_dirty = self.project_autosave_dirty();
        // 찾기가 열린 동안 본문이 바뀌면 일치 표시도 따라간다(전체 스캔 · 열려 있을 때만 · T-73).
        if self.find.is_visible() {
            self.sync_find_marks();
        }
        let t_frame = Instant::now();
        self.tmark("paint begin");
        let mut marks: [u32; 6] = [0; 6];
        let mut mark_i = 0usize;
        let mut mark = |t: &mut Instant, marks: &mut [u32; 6]| {
            if mark_i < marks.len() {
                marks[mark_i] = t.elapsed().as_micros() as u32;
                mark_i += 1;
            }
            *t = Instant::now();
        };
        let mut t_sec = Instant::now();
        self.sync_grid_tab();
        // 뷰 탭(확장 상세) ↔ 편집기 탭 전환 = 결과 영역 유무가 바뀐다 → 배치 다시(09-28).
        if self.editors.active_view().is_some() != self.view_layout {
            self.layout();
        }
        let view_mode = self.view_layout;
        // ★ Ctrl 객체 링크 설명 툴팁(T-256) — 표면을 빌리기 전에 본문·자리를 셈해 둔다.
        let objlink_tip = self.objlink_tip();
        let objlink_buttons = self.objlink_card_buttons();
        let objlink_hot = self.objlinks.hot.unwrap_or_default();
        let sig_tip = self.sig_card_tip();
        // ★ 비교 탭(2-pane diff 뷰어)인가 — 표면을 빌리기 전에 셈한다(borrow).
        let diff_tab = self.compare_is_diff_tab();
        // 카드·툴팁의 위/아래 뒤집기 판정 영역 = 편집기 사각형(툴바·탭 위로 올라가지 않게 · 10-06).
        let ed_rect = self.editors.cur().bounds();
        // 글꼴 크기 HUD 모양 — 표면 버퍼를 빌리기 전에 셈한다(borrow).
        let zoom_style = self.zoom_hud_style();
        // `&` 치환 세그먼트 글은 surface를 빌리기 전에(불변 빌림 충돌 · D-141).
        let (define_txt, define_on) = self.define_seg_text();
        let Some(win) = self.window.clone() else {
            return;
        };
        let size = win.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else {
            return;
        };
        let s = self.scale;
        let (wi, hi) = (size.width as i32, size.height as i32);
        // ★ 더티 영역 present(T-224 · `gfx.partial_redraw`): 이 프레임의 이유가 사각형 요청뿐이면 그 사각형으로 클립해 그리고 그것만 낸다.
        let win_rect = Rect::new(0, 0, wi, hi);
        let (plan, own, content_full) = self.frame_plan_now(buf.age(), win_rect);
        self.frame_clip = match &plan {
            FramePlan::Full => None,
            FramePlan::Partial(r) => r.iter().copied().reduce(|a, b| a.union(&b)),
        };
        // ★ 탭별 분할 창(11-11): 활성 탭이 바뀌어 켬/끔이 달라졌으면 그리기 전에 배치를 다시 잡는다.
        if self.ai_enabled() {
            let want = self.ai_side_on() && self.editors.active_view().is_none();
            if (self.ai.side_rect.w > 0) != want {
                self.layout();
            }
            // 툴바 `ai.side` 켜짐 표시도 같은 자리에서(11-15 · 협업 V1: `tab.next`로 돌아온 탭에서 꺼짐으로 그려짐) — 활성 탭이
            //   바뀌는 길(탭 클릭 · tab.next/prev · 새 파일 · 열기)이 여럿이라 그리기 직전에 지금 탭의 상태로 맞춘다(같으면 일 없음).
            let on = self.ai_side_on();
            let mut inv = Invalidations::default();
            if self.tool_dock.set_item_checked("ai.side", on, &mut inv) {
                for f in &self.tool_floats {
                    f.redraw();
                }
            }
        }
        let caret_on = !self.settings.flag("editor.caret_blink")
            || !self.main_active
            || !nexa_sys::layer_present::app_active().unwrap_or(true)
            || (self.blink_origin.elapsed().as_millis() / 500).is_multiple_of(2);
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let th = self.theme;
            let ui_px = self.settings.font_px("ui.font_size");
            let mono_px = self.settings.font_px("editor.font_size");
            let grid_px = self.settings.font_px("grid.font_size");
            // ★ 221차(T-248 ④): 세그먼트 메서드가 함께 보는 값(표면 빌림 전 계산분 + 프레임 수치).
            let env = PaintEnv {
                mem_txt,
                autosave_dirty,
                view_mode,
                objlink_tip,
                objlink_buttons,
                objlink_hot,
                sig_tip,
                diff_tab,
                ed_rect,
                zoom_style,
                define_txt,
                define_on,
                win,
                size,
                s,
                wi,
                hi,
                caret_on,
                th,
                ui_px,
                mono_px,
                grid_px,
            };
            self.paint_seg_chrome(&mut gfx, &env);
            mark(&mut t_sec, &mut marks); // 0 = 크롬(탭·툴바·상태줄)
            self.paint_seg_editor(&mut gfx, &env);
            mark(&mut t_sec, &mut marks); // 1 = 편집기
            self.paint_seg_grid(&mut gfx, &env);
            mark(&mut t_sec, &mut marks); // 2 = 그리드
            if let Some((lines, dur)) = self.grid.take_text_report() {
                dlog!(self, LogLayer::Load, LogLevel::Timing, {
                    LogEntry::new(
                        LogKind::Info,
                        tf(Msg::LogDetTextView, &[&lines.to_string()]),
                    )
                    .elapsed(dur)
                });
            }
            if let Some((render, load, bytes, at)) = self.grid.take_perf_report() {
                self.log_win.push(LogEntry::new(
                    LogKind::Info,
                    tf(
                        Msg::LogRenderPerf,
                        &[
                            &nsql_core::fmt_dur(render),
                            &nsql_core::fmt_dur(load),
                            &nsql_core::fmt_bytes(bytes),
                        ],
                    ),
                ));
                dlog!(self, LogLayer::Load, LogLevel::Timing, {
                    LogEntry::new(
                        LogKind::Info,
                        tf(
                            Msg::LogDetLoad,
                            &[&nsql_core::fmt_dur(load), &nsql_core::fmt_bytes(bytes)],
                        ),
                    )
                    .elapsed(load)
                });
                dlog!(self, LogLayer::Render, LogLevel::Timing, {
                    let (a, b) = at.unwrap_or_default();
                    LogEntry::new(
                        LogKind::Info,
                        tf(Msg::LogDetRender, &[&a, &b, &nsql_core::fmt_dur(render)]),
                    )
                    .elapsed(render)
                });
            }
            self.paint_seg_cards_explorer(&mut gfx, &env);
            mark(&mut t_sec, &mut marks); // 3 = 탐색기(+카드)
            self.paint_seg_overlays(&mut gfx, &env);
        }
        mark(&mut t_sec, &mut marks); // 4 = 스플리터·툴팁·메뉴바
                                      // ★ 헤드리스 캡처(D-436 · 기동 명령 `capture:<png>`): 그린 프레임버퍼를 present 전에 PNG로(보이지 않는 창도 같은 픽셀).
        if let Some(path) = self.capture_req.take() {
            let png = crate::png::encode(size.width, size.height, &buf);
            if let Err(e) = std::fs::write(&path, png) {
                eprintln!("[capture] {}: {e}", path.display());
            }
        }
        let clip = self.frame_clip.take();
        let _ = match clip {
            Some(c) => buf.present_damage(&[c]),
            None => buf.present(),
        };
        self.paint_count += 1;
        self.frame_note(&own, win_rect, content_full);
        mark(&mut t_sec, &mut marks); // 5 = present
        if let (Some(c), true) = (clip, self.frame_trace.is_some()) {
            eprintln!("[frames] partial {}x{}+{}+{}", c.w, c.h, c.x, c.y);
        }
        if let Some(tr) = &mut self.frame_trace {
            tr.add(t_frame.elapsed().as_micros() as u32, &marks);
            if let Some(t0) = self.input_at.take() {
                let path: Vec<String> = self
                    .trace_marks
                    .borrow_mut()
                    .drain(..)
                    .map(|(w, t)| format!("{w} +{:.2}", (t - t0).as_secs_f64() * 1000.0))
                    .collect();
                eprintln!(
                    "[frames] input→present {:.2}ms (paint {:.2}ms) · {}",
                    t0.elapsed().as_secs_f64() * 1000.0,
                    t_frame.elapsed().as_secs_f64() * 1000.0,
                    path.join(" · ")
                );
            }
        }
    }

    /// `paint`의 세그먼트 — 크롬(탭 바 · 패널 바 · 툴바 도크 · 상태줄 · UI 글꼴)(221차 T-248 ④ 분해 · 본문 그대로 · 공통 값 = [`PaintEnv`]).
    /// `paint`의 세그먼트 — 크롬(창 바탕 · 탭 · 패널 바 · 툴바 · 메뉴바 바탕 · 상태줄)(221차 T-248 ④ · 잔여 세분화 = 틀 → 왼쪽 문구 →
    /// 세그먼트 구성 → 상태줄 그리기 · 본문 그대로 · `RasterCtx`가 `self.ui_font`를 빌리므로 `&mut self` 단계는 dc 밖에서).
    fn paint_seg_chrome(&mut self, gfx: &mut Surface<'_>, env: &PaintEnv) {
        self.paint_chrome_frame(gfx, env);
        let left_text = self.status_left_text();
        let segs = self.status_segments(env);
        // 자체 시험 `statusbar.dump:<파일>`(11-22): 이번 프레임의 오른쪽 세그먼트를 `id<탭>글` 한 줄씩(요청이 있을 때만 · 평소 비용 0).
        //   뒤에 배치 결과(T-590): `#win_w` · `#win_h`(창 크기 · 논리 px) · `#need_w`(칩 + 칸 전부가 겹치지 않는 최소 폭) · `#dropped`(자리가 없어
        //   뺀 칸 수) · `#overlap`(칩 자리를 침범한 칸 수 = 늘 0이어야 한다) · `#left`(실제로 그린 왼쪽 안내 = 말줄임 뒤).
        let dump = self.status_segs_dump.take().map(|path| {
            let body: String = segs
                .iter()
                .map(|(id, (text, _))| {
                    format!(
                        "{id}	{text}
"
                    )
                })
                .collect();
            (path, body)
        });
        let laid = self.paint_statusbar(gfx, env, &left_text, segs);
        if let Some((path, mut body)) = dump {
            let lg = |v: i32| (f64::from(v) / f64::from(env.s)).round() as i32;
            let overlap = self
                .status_seg_rects
                .iter()
                .filter(|(_, r)| r.x < laid.min_x)
                .count();
            body.push_str(&format!(
                "#win_w\t{}\n#win_h\t{}\n#need_w\t{}\n#dropped\t{}\n#overlap\t{overlap}\n#left\t{}\n",
                lg(env.wi),
                lg(env.hi),
                lg(laid.need),
                laid.dropped,
                laid.left
            ));
            let _ = std::fs::write(path, body);
        }
    }

    /// 크롬 틀 — 창 바탕 · 편집기 탭 · 패널 바 · 툴바 도크 · 메뉴바 바탕 · 상태줄 바탕(T-248 잔여 세분화 · 본문 그대로).
    fn paint_chrome_frame(&mut self, gfx: &mut Surface<'_>, env: &PaintEnv) {
        let PaintEnv {
            s,
            wi,
            hi,
            caret_on,
            th,
            ui_px,
            view_mode,
            ..
        } = *env;
        let prefs = FontPrefs::with_base(ui_px);
        let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
            .clipped(self.frame_clip)
            .with_fonts(prefs)
            .with_caret_on(caret_on);
        dc.fill_rect(Rect::new(0, 0, wi, hi), th.window_bg);
        self.editors.paint_tabs(&mut dc, &th);
        if !view_mode {
            self.panel.paint_bar(&mut dc, &th);
        }
        // 메뉴바·툴바(창 전폭) — 메뉴 드롭다운은 최상위라 맨 뒤에.
        dc.fill_rect(self.tool_dock.bounds(), th.chrome_bg);
        self.tool_dock.paint(&mut dc, &th);
        // ★ 글자 항목(탭 연결·작업 단위)의 폭이 바뀌어 그룹 사각형이 낡았으면 다시 배치하고 한 번 더 그린다(⑲).
        let mut dock_inv = Invalidations::default();
        if self.tool_dock.relayout_if_stale(&mut dock_inv) {
            env.win.request_redraw();
        }
        // 툴바 툴팁은 탐색기·편집기가 덮지 못하게 최상위 층(메뉴바 직전)에서 그린다(09-16 사용자 캡처: 툴바 아래 검은 띠).
        dc.fill_rect(self.menubar.bounds(), th.chrome_bg);
        dc.fill_rect(
            Rect::new(0, self.tool_dock.bounds().bottom() - 1, wi, 1),
            th.border,
        );
        // 메뉴바(드롭다운 포함)는 편집기·그리드·탐색기 뒤인 최상위 패스에서 그린다(09-15 사용자 캡처: 풀다운이 뒤로 가림).
        // 상태줄
        let sy = hi - px(24.0, s);
        dc.fill_rect(Rect::new(0, sy, wi, px(24.0, s)), th.chrome_bg);
        dc.fill_rect(Rect::new(0, sy, wi, 1), th.border);
    }

    /// 상태줄 왼쪽 문구 — ⏳ 바쁨 · [끊김] · 전용 세션 접두 + 세션 상태(T-248 잔여 세분화 · 본문 그대로).
    fn status_left_text(&self) -> String {
        let busy = if self.sess.blocked() { "⏳ " } else { "" };
        // 전용 세션 탭 = 상태줄 앞에 "전용: 접속 설명"(Golden의 Private Session 줄 · docs/52 §7).
        let broken = if self.sess.broken {
            format!("[{}] ", t(Msg::StSessBrokenTag))
        } else {
            String::new()
        };
        // ★ 접속 설명이 없는 전용 세션(연결 없는 안내 탭 · "(앞부분)" · 개별 모드 접속 전)은 접두를 붙이지 않는다(사용자 10-13 A안 ·
        //   종전 "[전용: -]" = 정보 없음).
        let left_text = if self.sess.is_private() && !self.sess.desc.is_empty() {
            format!(
                "{busy}{broken}[{}: {}] {}",
                t(Msg::StSessPrivate),
                self.sess.desc.as_str(),
                self.sess.status
            )
        } else {
            format!("{busy}{broken}{}", self.sess.status)
        };
        left_text
    }

    /// 상태줄 오른쪽 세그먼트 구성(id · 글 · 구문 계열 여부) — 설정 `statusbar.layout`으로 정렬까지(T-248 잔여 세분화 · 본문 그대로 ·
    /// git 세그먼트가 `self.git`을 갱신하므로 `&mut self`).
    fn status_segments(&mut self, env: &PaintEnv) -> Vec<(&'static str, (String, bool))> {
        let PaintEnv {
            autosave_dirty,
            define_on,
            ..
        } = *env;
        let (ln, col) = self.editors.caret_line_col();
        let mut segs: Vec<(&'static str, (String, bool))> = Vec::new();
        // 트랜잭션 모드(자동/수동 · 수동에 미커밋 변경이 있으면 ●).
        // 트랜잭션 세그먼트(DR-30): Auto / Manual / "Manual ● n pending · since hh:mm" · 클릭 = 팝업.
        // ★ 자동 커밋 모드라도 운영 보류(D-295)로 대기가 있으면 건수·시각을 보인다(10-16 사용자 "자동 모드에서 카운트가 안 보임").
        let tx = self.status_seg_tx();
        segs.push(("tx", (tx, false)));
        // ★ `&` 치환 모드 세그먼트(D-141 상태줄 토글 · 10-30): `& auto|on|off` · off = 흐림 · 클릭 = 팝업.
        segs.push(("define", (env.define_txt.clone(), define_on)));
        // ★ T-90 잔여(10-30): 향상 모드 ⚡ — 켜져 있을 때만(클릭 = 설정 창 · 39 §4-6).
        if self.settings.boost_on() {
            segs.push(("perf", ("⚡".to_string(), false)));
        }
        // 메모리 총량 세그먼트(docs/80 · `mem.statusbar` · 클릭 = 메모리 맵 창) — 조회는 5 s에 한 번, 그릴 때만.
        if let Some(txt) = env.mem_txt.clone() {
            segs.push(("mem", (txt, false)));
        }
        // (접속 이름 세그먼트는 09-28 사용자 요청으로 뺐다 — 접속은 툴바 플러그 배지·탭 표식·세션 창이 보여 준다.)
        // 큰 파일 모드 · 읽기 전용 표식(docs/59) — 이 탭에서 일부 기능이 꺼져 있음을 늘 보이게.
        let (large_level, large_forced) = self.editors.active_large();
        if large_level > 0 && !large_forced {
            segs.push((
                "large",
                (tf(Msg::StLargeSeg, &[&large_level.to_string()]), false),
            ));
        }
        // 구조 편집기 탭은 편집 화면이다(본문 상자만 읽기 전용) — 탭 자체가 읽기 전용(운영 금지 · 미지원 방언)일 때만 칸을 낸다.
        let tbl_ro = self
            .tbledit_key()
            .and_then(|k| self.tbledits.get(&k))
            .map(|tab| tab.view.is_read_only());
        if tbl_ro.unwrap_or_else(|| self.editors.active_read_only()) {
            segs.push(("readonly", (t(Msg::StReadOnlySeg).to_string(), false)));
        }
        // 북마크 `이 문서/전체`(docs/69 §6-2 · `bookmark.statusbar`).
        if self.bookmarks.enabled && self.settings.flag("bookmark.statusbar") {
            let (here, all) = self
                .bookmarks
                .counts_for(&self.editors, self.editors.active());
            if all > 0 {
                segs.push((
                    "bookmark",
                    (
                        tf(Msg::StBookmarkSeg, &[&here.to_string(), &all.to_string()]),
                        false,
                    ),
                ));
            }
        }
        segs.push(("pos", (self.status_seg_pos(ln, col), false)));
        // 필터가 있으면 "n / N행"(T-181) · 아니면 마지막 실행 행 수.
        if let Some((shown, total)) = self.grid.filter_summary() {
            segs.push((
                "rows",
                (
                    tf(
                        Msg::StRowsFiltered,
                        &[&shown.to_string(), &total.to_string()],
                    ),
                    false,
                ),
            ));
        } else if let Some(n) = self.sess.last_rows {
            segs.push(("rows", (tf(Msg::StRowsShort, &[&n.to_string()]), false)));
        }
        if let Some(secs) = self.sess.last_secs {
            segs.push(("time", (format!("{secs:.3}s"), false)));
        }
        // 들여쓰기 세그먼트(Sublime "Tab Size: 4"/"Spaces: 4" · 구문 왼쪽 · 클릭 = 팝업 · 사용자 09-15).
        let (tsz, ispaces) = self.editors.indent();
        let ts = tsz.to_string();
        let indent_seg = if ispaces {
            tf(Msg::StSpaces, &[&ts])
        } else {
            tf(Msg::StTabSize, &[&ts])
        };
        // ★ 라이선스 배지(docs/23 §4-4 · D-44: 무료 = "non-commercial use only" 상시) — 클릭 = 라이선스 창.
        // (라이선스 배지는 맨 오른쪽 — 아래 구문 뒤에 넣는다 · 사용자 09-28.)
        // ★ 프로젝트 자동 저장 표식(사용자 09-28 · `statusbar.autosave`): 켜짐(주기) / 꺼짐 · 클릭 = 자동 저장 폴더.
        if let Some(txt) = self.status_seg_autosave(autosave_dirty) {
            segs.push(("autosave", (txt, false)));
        }
        if let Some(txt) = self.status_seg_git() {
            segs.push(("git", (txt, false)));
        }
        // 인코딩 세그먼트(클릭 = 저장 인코딩 / 다시 열기 팝업 · 사용자 09-16).
        segs.push(("enc", (enc::short(&self.editors.active_encoding()), true)));
        // 줄끝 세그먼트(VS Code/Sublime식 · 클릭 = LF/CRLF 팝업 · docs/38 · 사용자 09-16).
        segs.push(("eol", (self.editors.active_eol().label().to_string(), true)));
        segs.push(("indent", (indent_seg, true)));
        segs.push(("syntax", (self.editors.syntax_name(), true)));
        segs.push(("license", (Self::license_badge_of(&self.licensing), false)));
        // ★ 순서·표시 = 설정 `statusbar.layout`(사용자 10-04 · 빈 값 = 위에서 만든 순서 그대로 · 라이선스 배지는 숨김 잠금).
        crate::statusbar::arrange(self.settings.get(crate::statusbar::KEY).unwrap_or(""), segs)
    }

    /// 트랜잭션 세그먼트 글(DR-30 · Auto / Manual / 대기 n건 · 막음 n).
    fn status_seg_tx(&self) -> String {
        // 트랜잭션 모드(자동/수동 · 수동에 미커밋 변경이 있으면 ●).
        // 트랜잭션 세그먼트(DR-30): Auto / Manual / "Manual ● n pending · since hh:mm" · 클릭 = 팝업.
        // ★ 자동 커밋 모드라도 운영 보류(D-295)로 대기가 있으면 건수·시각을 보인다(10-16 사용자 "자동 모드에서 카운트가 안 보임").
        let auto = self.settings.flag("session.autocommit");
        let tx = if auto && self.sess.tx_none() {
            t(Msg::StTxAuto).to_string()
        } else if let Some(first) = self.sess.tx_first() {
            let base = tf(
                if auto {
                    Msg::StTxPendingAuto
                } else {
                    Msg::StTxPending
                },
                &[&self.sess.tx_count().to_string(), &first.when],
            );
            // 내 미커밋이 남을 막고 있으면 상태줄에도(docs/56 L3).
            if self.sess.tx_blockers > 0 {
                format!(
                    "{base} · {}",
                    tf(Msg::StatusTxBlocking, &[&self.sess.tx_blockers.to_string()])
                )
            } else {
                base
            }
        } else {
            t(Msg::StTxManual).to_string()
        };
        tx
    }

    /// 위치 세그먼트 글 — 그리드 선택 r×c / 선택 영역 수 / 줄·문자 수 / Ln,Col.
    fn status_seg_pos(&self, ln: usize, col: usize) -> String {
        let nsel = self.editors.selection_count();
        if self.focus == Focus::Grid
            && self
                .grid
                .selection_summary()
                .is_some_and(|(r, c, _)| r * c > 1)
        {
            let (r, c, _) = self.grid.selection_summary().unwrap_or((0, 0, 0));
            tf(Msg::StGridSel, &[&r.to_string(), &c.to_string()])
        } else if nsel > 1 {
            // 열 모드·다중 커서 = 선택 영역 수(Sublime "5 selection regions").
            tf(Msg::StSelections, &[&nsel.to_string()])
        } else if let Some((l, c)) = self.editors.selection_summary() {
            // 일반 선택 = 줄 수·문자 수(Sublime "6 lines, 90 characters selected").
            tf(Msg::StSelected, &[&l.to_string(), &c.to_string()])
        } else {
            tf(Msg::StPos, &[&ln.to_string(), &col.to_string()])
        }
    }

    /// 자동 저장 세그먼트 글(`statusbar.autosave` · 변경 = `*` 접두) — 끔이면 None.
    fn status_seg_autosave(&self, autosave_dirty: bool) -> Option<String> {
        let autosave_seg = self.settings.flag("statusbar.autosave");
        // (`project_autosave_on`과 같은 판정 — 여기서는 `surface` 차용 때문에 필드 단위로 푼다.)
        // 표시 = **설정 값**(프로젝트가 없어도 · 사용자 09-28 "30초 설정인데 끔으로 보인다").
        let autosave_on = self.settings.flag("project.autosave")
            && (!self.settings.flag("license.gates")
                || self
                    .licensing
                    .check(nsql_license::Feature::ProjectRestore)
                    .is_allowed());
        let autosave_secs = self
            .settings
            .int("project.autosave_secs")
            .max(5)
            .to_string();
        // ★ 변경이 있으면 `*` 접두(저장되면 사라짐) — 폭은 늘 `*` 포함으로 재어 들락거리지 않는다(사용자 09-28).
        let autosave_base = if autosave_on {
            tf(Msg::StAutosaveOn, &[&autosave_secs])
        } else {
            t(Msg::StAutosaveOff).to_string()
        };
        if autosave_seg {
            Some(if autosave_dirty {
                format!("*{autosave_base}")
            } else {
                autosave_base
            })
        } else {
            None
        }
    }

    /// git 세그먼트 글(`statusbar.git` · 활성 파일 폴더 · 배경 조회) — 끔·정보 없음이면 None.
    fn status_seg_git(&mut self) -> Option<String> {
        // git 세그먼트(Sublime `main ⑥` · 활성 파일 폴더 · 설정 `statusbar.git` · 배경 조회).
        // 🔧 11-22(협업 발견): 감시(폴더·파일·갱신)는 상태줄 글과 따로다 — `statusbar.git`을 끄면 여기서 바로 돌아가 git 거터·hunk
        //   팝업·미니맵 git 줄까지 HEAD를 못 받던 결함. 셋 중 하나라도 켜져 있으면 감시하고, 글은 `statusbar.git`일 때만 낸다.
        let seg = self.settings.flag("statusbar.git");
        let marks =
            self.settings.flag("editor.minimap_git") || self.settings.flag("editor.git_gutter");
        if !seg && !marks {
            return None;
        }
        let path = self.editors.active_path();
        let dir = path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        self.git.set_dir(dir);
        // ★ T-110 2-3(10-30): 감시 파일 = 활성 탭(HEAD 본문 → 미니맵 git 변경 줄 · 켜져 있을 때만 받는다).
        self.git
            // ★ 11-10 C-1 후속(협업 V1 ❌1): git 거터·hunk 팝업도 HEAD 본문이 필요 — 미니맵 git **또는** 거터가 켜져 있으면 감시.
            .set_file(if marks { path } else { None });
        self.git.refresh(false);
        if !seg {
            return None;
        }
        self.git.info().map(crate::gitstat::segment_text)
    }

    /// 서버 유형 칩(약어 · 색) — 접속 중이고 `statusbar.env_badge`가 켜져 있을 때만.
    fn status_env_chip(&self, th: &Theme) -> Option<(&'static str, nexa_gfx::Color)> {
        let env_chip =
            (self.sess.connected && self.settings.flag("statusbar.env_badge")).then(|| {
                let env = self.sess.spec.as_ref().and_then(|sp| sp.env);
                // ★ 읽기 전용 프로필(T-31b · D-458): 유형 없음 = `RO` 칩(경고색) · 유형 있음 = 유형 칩 그대로(연결 글에 `readonly=on`이 보인다).
                let ro = self.sess.spec.as_ref().and_then(|sp| sp.read_only) == Some(true);
                match env {
                    Some(e @ nsql_script::ConnEnv::Prod) => (e.abbr(), th.danger),
                    Some(e @ nsql_script::ConnEnv::Test) => (e.abbr(), th.warn),
                    Some(e @ nsql_script::ConnEnv::Dev) => (e.abbr(), th.accent),
                    None if ro => ("RO", th.warn),
                    None => (nsql_script::connect::ENV_NONE_ABBR, th.text_dim),
                }
            });
        env_chip
    }

    /// 상태줄 그리기 — 세그먼트 배치(오른쪽부터 · 클릭 사각형 기록) + 서버 유형 칩 + 왼쪽 문구(T-248 잔여 세분화 · 본문 그대로).
    fn paint_statusbar(
        &mut self,
        gfx: &mut Surface<'_>,
        env: &PaintEnv,
        left_text: &str,
        segs: Vec<(&'static str, (String, bool))>,
    ) -> StatusLaid {
        let PaintEnv {
            s,
            wi,
            hi,
            caret_on,
            th,
            ui_px,
            autosave_dirty,
            ..
        } = *env;
        let prefs = FontPrefs::with_base(ui_px);
        let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
            .clipped(self.frame_clip)
            .with_fonts(prefs)
            .with_caret_on(caret_on);
        let sy = hi - px(24.0, s);
        dc.select_font(FontSlot::Base, false);
        let ty = dc.text_center_y(sy, px(24.0, s));
        let gap = px(12.0, s);
        let mut xr = wi - px(8.0, s);
        self.status_syntax_rect = Rect::new(0, 0, 0, 0);
        self.status_tab_rect = Rect::new(0, 0, 0, 0);
        self.status_eol_rect = Rect::new(0, 0, 0, 0);
        self.status_enc_rect = Rect::new(0, 0, 0, 0);
        self.status_tx_rect = Rect::new(0, 0, 0, 0);
        self.status_define_rect = Rect::new(0, 0, 0, 0);
        self.status_perf_rect = Rect::new(0, 0, 0, 0);
        self.status_mem_rect = Rect::new(0, 0, 0, 0);
        self.status_lic_rect = Rect::new(0, 0, 0, 0);
        self.status_autosave_rect = Rect::new(0, 0, 0, 0);
        self.status_seg_rects.clear();
        self.status_bar_rect = Rect::new(0, sy, wi, px(24.0, s));
        let star_w = dc.text_width("*");
        // ★ 좁은 창(T-590 · D-611 ⑧): 칸은 맨 앞 칩 자리를 침범하지 않는다 — 자리가 모자라면 **왼쪽 칸부터** 뺀다(맨 오른쪽 우선 ·
        //   nexa-ctl `StatusBar`와 같은 규칙). 종전 = 창 왼쪽 밖까지 그려 칩 · 안내와 겹쳤다(12-28 실기 폭 550).
        let env_chip = self.status_env_chip(&th);
        let chip_w = env_chip.map_or(0, |(label, _)| {
            dc.text_width(label) + px(12.0, s) + px(6.0, s)
        });
        let min_x = px(8.0, s) + chip_w;
        let mut need = min_x + px(8.0, s);
        let mut dropped = 0usize;
        for (id, (text, is_syntax)) in segs.iter().rev() {
            // 자동 저장 항목은 `*` 자리를 늘 확보(글이 없으면 그만큼 오른쪽에 붙여 그린다).
            let reserve = if *id == "autosave" && !autosave_dirty {
                star_w
            } else {
                0
            };
            let tw = dc.text_width(text) + reserve;
            need += tw + gap;
            if xr - tw - gap < min_x {
                dropped += 1;
                continue;
            }
            xr -= tw;
            let r = Rect::new(xr - gap / 2, sy, tw + gap, px(24.0, s));
            self.status_seg_rects.push((*id, r));
            if *id == "tx" {
                self.status_tx_rect = r;
            }
            if *id == "define" {
                self.status_define_rect = r;
            }
            if *id == "perf" {
                self.status_perf_rect = r;
            }
            if *id == "license" {
                self.status_lic_rect = r;
            }
            if *id == "autosave" {
                self.status_autosave_rect = r;
            }
            if *id == "mem" {
                self.status_mem_rect = r;
            }
            // ★ 클릭되는 항목 전부 = 버튼처럼(사용자 09-28): hover = 선택색 · 누름 = 상태 레이어.
            let clickable = *is_syntax
                || matches!(
                    *id,
                    "tx" | "define" | "perf" | "license" | "mem" | "autosave"
                );
            if clickable {
                let pressed = (*id == "mem" && self.mem_pressed)
                    || (*id == "autosave" && self.autosave_pressed);
                if pressed {
                    dc.state_layer(r, th.text, nexa_ctl::tokens::State::Pressed);
                } else if self.pointer.is_some_and(|p| r.contains(p)) {
                    dc.fill_rect_alpha(r, th.sel_bg, 0.6);
                }
            }
            let ty = dc.text_center_y(sy, px(24.0, s));
            dc.text(
                xr + reserve,
                ty,
                r,
                text,
                if *is_syntax { th.text } else { th.text_dim },
            );
            // 클릭 가능한 구문 계열 4개(구문 · 들여쓰기 · 줄끝 · 인코딩) — 순서가 바뀌어도 id로 맞춘다.
            match *id {
                "syntax" => self.status_syntax_rect = r,
                "indent" => self.status_tab_rect = r,
                "eol" => self.status_eol_rect = r,
                "enc" => self.status_enc_rect = r,
                _ => {}
            }
            xr -= gap;
            dc.fill_rect(
                Rect::new(xr + gap / 2, sy + px(5.0, s), 1, px(14.0, s)),
                th.border,
            );
        }
        // 왼쪽 상태 문구는 세그먼트 앞에서 잘라 겹치지 않게(09-16 캡처: 긴 타이밍 문구가 세그먼트 위로 지나갔다).
        dc.select_font(FontSlot::Base, false);
        let left_w = (xr - px(8.0, s) - px(4.0, s)).max(0);
        // 서버 유형 칩(상태줄 맨 앞 · 3자리 약어 · 운영 = 위험색 · 테스트 = 경고색 · 개발 = 강조색 · 없음 = 흐림) — 지금 탭의
        //   세션이 붙어 있을 때만. 설정 `statusbar.env_badge`(사용자 10-08) = 켬이면 **유형과 무관하게 늘** · 끔이면 늘 숨김
        let mut lx = px(8.0, s);
        if let Some((label, color)) = env_chip {
            let cw = dc.text_width(label) + px(12.0, s);
            let chip = Rect::new(lx, sy + px(4.0, s), cw, px(16.0, s));
            let cy = dc.text_center_y(chip.y, chip.h);
            if self.sess.env_temp {
                dc.stroke_round_rect(chip, px(3.0, s), color, 1.0);
                dc.text(chip.x + px(6.0, s), cy, chip, label, color);
            } else {
                dc.fill_round_rect(chip, px(3.0, s), color);
                dc.text(chip.x + px(6.0, s), cy, chip, label, th.panel_bg);
            }
            lx += cw + px(6.0, s);
        }
        // 왼쪽 안내는 남은 폭에 맞춰 끝을 줄인다(종전 = 잘라내기만 해서 글이 중간에서 끊겨 보였다 · T-590). 말줄임표도 못 들어가면 비운다.
        let avail = px(8.0, s) + left_w - lx;
        let left = if avail < dc.text_width("…") {
            String::new()
        } else {
            crate::ext_panel::ellipsize_end(&mut dc, left_text, avail)
        };
        dc.text(
            lx,
            ty,
            Rect::new(0, sy, px(8.0, s) + left_w, px(24.0, s)),
            &left,
            th.text_dim,
        );
        StatusLaid {
            left,
            need,
            dropped,
            min_x,
        }
    }

    /// `paint`의 세그먼트 — 편집기(고정폭 · 뷰 탭 · 객체 상세 본문)(221차 T-248 ④ 분해 · 본문 그대로 · 공통 값 = [`PaintEnv`]).
    fn paint_seg_editor(&mut self, gfx: &mut Surface<'_>, env: &PaintEnv) {
        let PaintEnv {
            s,
            caret_on,
            th,
            ui_px,
            mono_px,
            diff_tab,
            ..
        } = *env;
        // ── 고정폭 층(편집기·그리드)
        {
            let prefs = FontPrefs::with_base(mono_px);
            let view_key = self.editors.active_view().map(str::to_string);
            match view_key
                .as_ref()
                .and_then(|k| self.ext_details.get(k).cloned())
            {
                // ★ 뷰 탭(확장 상세) = 편집기 자리에 전용 페이지를 UI 글꼴로 그린다(글 편집기는 그리지 않는다).
                Some(detail) => {
                    let vprefs = FontPrefs {
                        base: SlotFont {
                            size: ui_px,
                            bold: false,
                            italic: false,
                        },
                        message: SlotFont {
                            size: ui_px * 1.7,
                            bold: true,
                            italic: false,
                        },
                        ..FontPrefs::default()
                    };
                    let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                        .clipped(self.frame_clip)
                        .with_fonts(vprefs)
                        .with_caret_on(caret_on);
                    if view_key.as_deref() != Some(self.ext_view_key.as_str()) {
                        self.ext_view_key = view_key.unwrap_or_default();
                        self.ext_view.reset();
                    }
                    self.ext_view.set_bounds(self.editors.editor_bounds(), s);
                    self.ext_view.paint(&mut dc, &th, &detail);
                }
                // ★ Claude 채팅 뷰 탭(docs/110 · 11-11) = UI 글꼴 · 편집기 자리 전체.
                None if self.ai_view_active() => {
                    self.ai_follow_view();
                    self.ai_chat_prepare();
                    let vprefs = FontPrefs {
                        base: SlotFont {
                            size: ui_px,
                            bold: false,
                            italic: false,
                        },
                        message: SlotFont {
                            size: ui_px * 1.4,
                            bold: true,
                            italic: false,
                        },
                        ..FontPrefs::default()
                    };
                    let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                        .clipped(self.frame_clip)
                        .with_fonts(vprefs)
                        .with_caret_on(caret_on);
                    let info = self.ai_view_info();
                    self.ai_view.set_bounds(self.editors.editor_bounds(), s);
                    match self.ai.cur.and_then(|i| self.ai.sessions.get(i)) {
                        Some(sess) => self.ai_view.paint(&mut dc, &th, sess, &info),
                        None => {
                            let empty = crate::ai::Session::new(crate::ai::Mode::Api, "", "", "");
                            self.ai_view.paint(&mut dc, &th, &empty, &info);
                        }
                    }
                }
                // ★ 테이블 구조 편집기(119 · 11-27) = UI 글꼴 · 편집기 자리 전체.
                None if self.tbledit_active() => {
                    // 잠금은 그리기 전에 지금 상태로 맞춘다(파생 · `tbledit_busy_sync`).
                    if let Some(key) = self.tbledit_key() {
                        self.tbledit_busy_sync(&key);
                    }
                    let vprefs = FontPrefs {
                        base: SlotFont {
                            size: ui_px,
                            bold: false,
                            italic: false,
                        },
                        ..FontPrefs::default()
                    };
                    let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                        .clipped(self.frame_clip)
                        .with_fonts(vprefs)
                        .with_caret_on(caret_on);
                    let bounds = self.editors.editor_bounds();
                    if let Some(key) = self.tbledit_key() {
                        if let Some(tab) = self.tbledits.get_mut(&key) {
                            tab.view.set_bounds(bounds, s);
                            // 오류 경계(D-329): 그리기 중 패닉 = 이 프레임의 편집기 자리만 비고, 탭은 다음 동기화에서 걷는다.
                            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                tab.view.paint(&mut dc, &th);
                            }));
                            if let Err(p) = r {
                                self.tbledit_panicked =
                                    Some((key, crate::app::tbledit::panic_text(p.as_ref())));
                            }
                        }
                    }
                }
                // ★ 비교 탭(T-283 2단계) = 2-pane diff 뷰어(고정폭 글꼴 · 편집기 자리 전체).
                None if diff_tab => {
                    let mut dc = RasterCtx::new(&mut *gfx, &self.mono_font, s)
                        .clipped(self.frame_clip)
                        .with_fonts(prefs)
                        .with_caret_on(caret_on);
                    self.diff_view.set_bounds(self.editors.editor_bounds(), s);
                    self.diff_view.paint(&mut dc, &th);
                }
                None => {
                    let mut dc = RasterCtx::new(&mut *gfx, &self.mono_font, s)
                        .clipped(self.frame_clip)
                        .with_fonts(prefs)
                        .with_caret_on(caret_on);
                    self.editors.paint_bodies(&mut dc, &th);
                }
            }
            // 채팅 탭이 앞에 없다 = 다음에 (같은 탭이라도) 앞으로 오면 패널이 다시 따라간다(T-488).
            if self.ai.follow_key.is_some() && !self.ai_view_active() {
                self.ai.follow_key = None;
            }
            // ★ 편집기 옆 AI 분할 창(사용자 11-11) = UI 글꼴 · 편집기 오른쪽.
            if self.ai.side_rect.w > 0 && !self.ai_view_active() {
                self.ai_side_prepare();
                let vprefs = FontPrefs {
                    base: SlotFont {
                        size: ui_px,
                        bold: false,
                        italic: false,
                    },
                    message: SlotFont {
                        size: ui_px * 1.4,
                        bold: true,
                        italic: false,
                    },
                    ..FontPrefs::default()
                };
                let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                    .clipped(self.frame_clip)
                    .with_fonts(vprefs)
                    .with_caret_on(caret_on);
                let r = self.ai.side_rect;
                dc.fill_rect(Rect::new(r.x - 1, r.y, 1, r.h), th.border);
                let info = self.ai_view_info();
                self.ai_view.set_bounds(r, s);
                match self.ai.cur.and_then(|i| self.ai.sessions.get(i)) {
                    Some(sess) => self.ai_view.paint(&mut dc, &th, sess, &info),
                    None => {
                        let empty = crate::ai::Session::new(crate::ai::Mode::Api, "", "", "");
                        self.ai_view.paint(&mut dc, &th, &empty, &info);
                    }
                }
            }
        }
        // ★ 객체 상세 본문(읽기 전용 텍스트박스 · docs/86) — 글꼴·크기 = **객체 탐색기와 같게**(UI 글꼴 · `explorer.font_size` ·
        //   사용자 09-28 "객체 상세 패널의 글꼴/크기를 객체 탐색기와 일치시켜" · 종전 = 편집기 고정폭).
        if self.objdetail.is_visible() && !self.objdetail.is_collapsed() {
            let exp_px = match self.settings.font_px("explorer.font_size") {
                e if e <= 0.0 => self.settings.font_px("ui.menu_font_size"),
                e => e,
            };
            let prefs = FontPrefs::with_base(exp_px);
            let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                .clipped(self.frame_clip)
                .with_fonts(prefs);
            self.objdetail.paint_body(&mut dc, &th);
        }
    }

    /// `paint`의 세그먼트 — 결과 그리드(자체 글꼴 크기)(221차 T-248 ④ 분해 · 본문 그대로 · 공통 값 = [`PaintEnv`]).
    fn paint_seg_grid(&mut self, gfx: &mut Surface<'_>, env: &PaintEnv) {
        let PaintEnv {
            s,
            th,
            grid_px,
            view_mode,
            ..
        } = *env;
        // ── 결과 그리드(고정폭 · 자체 글꼴 크기 `grid.font_size`)
        {
            let prefs = FontPrefs::with_base(grid_px);
            let gf: &Font = self.grid_font.as_ref().unwrap_or(&self.ui_font);
            // 행번호는 고정폭 슬롯(편집기 고정폭 얼굴 · 사용자 09-17) — 자릿수 폭이 흔들리지 않게.
            let fonts = FontSet {
                mono: Some(&self.mono_font),
                ..FontSet::single(gf)
            };
            let mut dc = RasterCtx::with_font_set(&mut *gfx, fonts, s).with_fonts(prefs);
            // 결과 탭 줄이 바로 위면 그리드의 위 경계선을 끈다(탭 줄 아래선 1px만 · 사용자 09-22).
            let bar = self.panel.bar_visible();
            self.grid.set_top_border(!bar);
            self.grid.set_focused(self.focus == Focus::Grid);
            if !view_mode {
                // ★ Output 탭이 활성이면 그 자리에 Output(그리드·결과 도구줄은 그리지 않는다 · 09-30).
                let gb = self.grid.bounds;
                let focused = self.focus == Focus::Grid;
                if let Some(o) = self.panel.output_active_mut() {
                    o.set_bounds(gb, s);
                    o.set_focused(focused);
                    o.paint(&mut dc, &th);
                } else {
                    self.grid.set_cond_host_paint(true);
                    self.grid.paint(&mut dc, &th, s);
                    drop(dc);
                    // ★ 조건 바 = 편집기와 같은 **고정폭 얼굴**이되 크기는 **그리드 결과와 같게**(`grid.font_size` · 사용자 10-07
                    //   "폰트가 커졌어 · 그리드 결과와 동일한 크기로" = 앞선 "편집기 줄 간격 일치"는 얼굴·줄 높이(20×배율 공통)만 따른다).
                    let prefs = FontPrefs::with_base(grid_px);
                    let fonts = FontSet {
                        mono: Some(&self.mono_font),
                        ..FontSet::single(&self.mono_font)
                    };
                    let mut dc = RasterCtx::with_font_set(&mut *gfx, fonts, s).with_fonts(prefs);
                    self.grid.paint_cond(&mut dc, &th, s);
                }
            }
        }
    }

    /// `paint`의 세그먼트 — 최상위 카드(탭 툴팁) + 오브젝트 탐색기(221차 T-248 ④ 분해 · 본문 그대로 · 공통 값 = [`PaintEnv`]).
    fn paint_seg_cards_explorer(&mut self, gfx: &mut Surface<'_>, env: &PaintEnv) {
        let PaintEnv {
            s,
            th,
            ui_px,
            view_mode,
            ..
        } = *env;
        // ── 최상위 카드(탭 툴팁 · UI 글꼴)
        {
            let prefs = FontPrefs::with_base(ui_px);
            // In selection 토글 = 편집기에 선택이 있거나 이미 범위가 잡혀 있을 때만(사용자 09-17).
            let sel_ok = self.find_scope.is_some() || self.editors.selection_summary().is_some();
            self.find.set_selection_available(sel_ok);
            let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                .clipped(self.frame_clip)
                .with_fonts(prefs);
            self.find.paint(&mut dc, &th);
            // 결과 도구줄 상태 글자 = 상태줄과 같은 UI 글꼴·크기(사용자 09-16).
            if !view_mode {
                self.grid.paint_footer_text(&mut dc, &th);
            }
        }
        // ── 오브젝트 탐색기(자체 글꼴 크기 `explorer.font_size` · 기본 = 메뉴 글꼴 · 사용자 09-15)
        {
            let exp_px = match self.settings.font_px("explorer.font_size") {
                e if e <= 0.0 => self.settings.font_px("ui.menu_font_size"),
                e => e,
            };
            let prefs = FontPrefs::with_base(exp_px);
            let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                .clipped(self.frame_clip)
                .with_fonts(prefs);
            self.act_bar.paint(&mut dc, &th);
            self.explorer.set_font_px(exp_px);
            self.explorer.paint(&mut dc, &th);
            if self.objdetail.is_visible() {
                if !self.objdetail.is_collapsed() {
                    self.split_d.paint(&mut dc, &th);
                }
                self.objdetail.paint_header(&mut dc, &th, Instant::now());
            }
            self.search.paint(&mut dc, &th);
            self.project_panel.paint(&mut dc, &th);
            self.bm_panel.paint(&mut dc, &th);
            self.outline_panel.paint(&mut dc, &th);
            self.ai_panel.paint(&mut dc, &th);
            self.ext_panel.paint(&mut dc, &th);
        }
        // ★ 프로젝트 탐색기 플래시(사용자 10-07) — 자체 글꼴(`ui.flash_font_face` 비면 UI 글꼴 = 시스템 기본 · 크기
        //   `ui.flash_font_size` 12pt) · 패널 다음 층 · 팝업 아래.
        if self.project_panel.flash_active() {
            // 모양·즉시 모드는 그리기 직전에 설정에서(향상 모드 토글·모양 변경이 바로 반영 · 비용 = 문자열 조회 2).
            self.project_panel.set_flash_style(
                self.settings.get("ui.flash_shape").unwrap_or("rounded"),
                self.settings.boost_on(),
            );
            let fpx = self.settings.font_px("ui.flash_font_size");
            let prefs = FontPrefs::with_base(if fpx > 0.0 { fpx } else { ui_px });
            let font = self.flash_font.as_ref().unwrap_or(&self.ui_font);
            let mut dc = RasterCtx::new(&mut *gfx, font, s)
                .clipped(self.frame_clip)
                .with_fonts(prefs);
            self.project_panel.paint_flash(&mut dc, &th);
        }
    }

    /// `paint`의 세그먼트 — 스플리터 · 툴팁·카드 · HUD · 메뉴바(최상위)(221차 T-248 ④ 분해 · 본문 그대로 · 공통 값 = [`PaintEnv`]).
    fn paint_seg_overlays(&mut self, gfx: &mut Surface<'_>, env: &PaintEnv) {
        let PaintEnv {
            s,
            wi,
            hi,
            th,
            ui_px,
            view_mode,
            diff_tab,
            size,
            ed_rect,
            objlink_hot,
            ..
        } = *env;
        // ── 스플리터(탐색기|편집기 · 편집기|결과) — 본문 위 · hover 시 1초에 걸쳐 진해지는 손잡이(사용자 09-16)
        {
            let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s).clipped(self.frame_clip);
            self.split_v.paint(&mut dc, &th);
            if !view_mode {
                self.split_h.paint(&mut dc, &th);
            }
            if self.ai.side_rect.w > 0 && !view_mode {
                self.split_ai.paint(&mut dc, &th);
            }
        }
        // ── 툴바 툴팁(UI 글꼴) — 툴바 패스에서 그리면 그 뒤에 칠하는 탐색기·편집기가 덮어 툴바 아래 2~3px 띠만
        //    남았다(09-16 Windows 캡처). nexa-ctl `Toolbar::paint_tooltip` 규약대로 팝업 층에서.
        {
            let prefs = FontPrefs::with_base(ui_px);
            let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                .clipped(self.frame_clip)
                .with_fonts(prefs);
            // (툴바 버튼 툴팁은 메뉴바 뒤 최상위에서 — 아래 메뉴바 블록 · 11-11.)
            // 툴바 그룹 드래그 고스트 — 편집기 위까지 나가므로 팝업 층에.
            self.tool_dock.paint_drag_overlay(&mut dc, &th);
            self.find.paint_tooltip(&mut dc, &th);
            self.search.paint_tooltip(&mut dc, &th);
            self.project_panel.paint_tooltip(&mut dc, &th);
            self.project_panel.paint_popup(&mut dc, &th);
            self.bm_panel.paint_popup(&mut dc, &th);
            self.outline_panel.paint_popup(&mut dc, &th);
            self.ai_panel.paint_popup(&mut dc, &th);
            self.ext_panel.paint_popup(&mut dc, &th);
            self.objdetail.paint_popup(&mut dc, &th);
            // ★ 팝업(상태줄 메뉴 · 결과 도구줄 툴팁/메뉴 · 팔레트)은 스플리터 **뒤**에 — 앞 층에서 그리면 편집기|결과
            //   구분선이 팝업 위로 지나갔다(09-16 캡처 · 팝업 = 맨 마지막 층 규칙). 상태 메뉴(탭 닫기 확인 등)는 더 뒤 —
            //   여기서 그리면 외부 변경 띠·토스트가 메뉴를 덮었다(사용자 10-07 캡처) → 팔레트 직전으로.
            // ★ Ctrl/머무름 객체 링크 설명 카드(툴팁 + 동작 버튼 · T-256/T-179) + 메뉴(팝업 층).
            self.objlinks.card = app::objlink::paint_hover_card(
                &mut dc,
                &th,
                env.objlink_tip.as_ref(),
                objlink_hot,
                &env.objlink_buttons,
                self.pointer,
                self.objlinks.card_pressed,
                self.settings
                    .get("objlink.tooltip_pos")
                    .unwrap_or("top_right"),
                self.scale,
                Rect::new(0, 0, size.width as i32, size.height as i32),
                ed_rect,
            );
            self.objlink_menu.paint(&mut dc, &th);
            // ★ 시그니처 카드(T-178): 캐럿 **위**(완성 팝업은 아래라 겹치지 않는다) · 같은 툴팁 부품 · 표면 안으로.
            app::objlink::paint_tip(
                &mut dc,
                &th,
                env.sig_tip.as_ref(),
                "above",
                self.scale,
                Rect::new(0, 0, size.width as i32, size.height as i32),
                ed_rect,
            );
            // 자동 완성 팝업(캐럿 아래 · 팝업 층 · docs/76) + 상세 카드(옆 · 같은 높이 · 09-24).
            self.intel.menu.paint(&mut dc, &th);
            if self.intel.is_open() && self.intel.cfg().detail_card {
                if let Some(target) = self.intel.card_target() {
                    let spec = self.sess.spec.clone();
                    let (names, snap) = self.explorer.meta_view(spec.as_ref());
                    if let Some(card) =
                        intel_card::build(&target, names, &snap, Some(self.sess.dialect))
                    {
                        intel_card::paint(
                            &mut dc,
                            &th,
                            self.intel.menu.bounds(),
                            &card,
                            self.intel.cfg(),
                            s,
                            (wi, hi),
                        );
                    }
                }
            }
            // ★ 토스트·실행 카드는 팝업(우클릭 메뉴·팔레트) **아래 층**(팝업 = 맨 마지막 규칙 · 사용자 09-22 "우클릭 메뉴가 뒤로 숨음").
            // 토스트 = 편집기 영역의 우하단(결과 그리드를 가리지 않게 · 사용자 09-16 · docs/42).
            let eb = self.editors.editor_bounds();
            let (top, tx, ty) = if eb.w > 0 && eb.h > 0 {
                (eb.y, eb.right(), eb.bottom())
            } else {
                (0, wi, hi - px(24.0, s))
            };
            // 실행 카드 누적(아래→위 · 편집기 영역을 넘으면 휠 스크롤 · 사용자 09-22).
            let ty = self.run_toast.paint(&mut dc, &th, top, tx, ty, s);
            let ty = self.tx_warn.paint(&mut dc, &th, tx, ty, s);
            self.ext_banner.set_bounds(self.editors.banner_rect());
            self.ext_banner.paint(&mut dc, &th, s);
            self.toasts.paint(&mut dc, &th, tx, ty, s);
            // 토스트·카드가 바꾼 글꼴 슬롯(Status·굵게)을 되돌린다 — 팝업은 호출자의 글꼴을 쓴다(09-22 메뉴 글자 커짐).
            dc.select_font(FontSlot::Base, false);
            // ★ 편집기 탭 툴팁(T-563 · 사용자 12-07 캡처): 종전에는 패널들(탐색기 · 검색 · 프로젝트 · AI · 확장 …)보다 **앞**에서 그려
            //   카드가 편집기 밖으로 걸치면 뒤에 칠하는 패널의 글자가 카드 위에 덮였다 → 팝업 층에서 그린다.
            //   자리 = 외부 변경 띠 · 토스트 **뒤**(띠는 편집기 맨 위 = 탭 바로 아래라 카드와 겹친다 · 12-08) · 메뉴 · 팔레트 앞.
            // 미저장 탭의 "저장:" 줄 = 지금 열린 프로젝트 파일(복원·자동 저장 경로에서도 맞게 · 값 비교라 비용 0 · 사용자 10-07).
            self.editors
                .set_tip_saved_fallback(self.project.path.clone());
            self.editors.paint_tooltip(&mut dc, &th, wi);
            // ★ 글꼴 크기 HUD(사용자 10-07) — 바뀐 영역 안 캡슐 · 팝업 아래 층.
            if self.zoom_hud.visible() {
                self.zoom_hud
                    .paint(&mut dc, self.zoom_hud_area, s, &env.zoom_style);
            }
            if !view_mode {
                // ★ 열 끌기 → 편집 탭 놓을 자리(사용자 10-12): 글자 인덱스의 캐럿 선(강조색 · 줄 높이) — 칩은 그리드 overlays.
                // 글 상자(패널 필터·찾기 바) 위 = 상자 테두리를 강조색으로(10-12).
                if let Some(r) = self.col_drop_box {
                    dc.stroke_round_rect(r, 3, th.accent, 2.0);
                }
                if let Some(idx) = self.col_drop_hint {
                    let tb = self.editors.cur();
                    if let Some(p) = tb.point_at(idx) {
                        // `point_at`의 y = 줄 **바닥**(top + line_h · 카드 앵커 규칙) → 선은 그 위로 한 줄(협업 V1 ⓑ 관찰).
                        let lh = tb.line_h().max(2);
                        dc.fill_rect(Rect::new(p.x - 1, p.y - lh, 2, lh), th.accent);
                    }
                }
                self.grid.paint_overlays(&mut dc, &th);
                self.panel.paint_popups(&mut dc, &th);
            }
            // 탐색기 노드 끌기 칩(팝업 층 · 10-15).
            self.explorer.paint_drag_chip(&mut dc, &th);
            self.editors.paint_popups(&mut dc, &th);
            // ★ git 덩어리 diff 팝업(C-1 후속 · 11-10) — 편집기 팝업 층.
            self.githunk.paint(&mut dc, &th);
            self.ext_view.paint_popup(&mut dc, &th);
            if let Some(tab) = self.tbledit_key().and_then(|k| self.tbledits.get(&k)) {
                tab.view.paint_popup(&mut dc, &th);
            }
            if self.ai_view_active() || self.ai.side_rect.w > 0 {
                self.ai_view.paint_popup(&mut dc, &th);
            }
            if diff_tab {
                self.diff_view.paint_popup(&mut dc, &th);
            }
            self.panel.output_paint_popup(&mut dc, &th);
            self.explorer.paint_popups(&mut dc, &th);
            // 상태 메뉴(탭 닫기 확인 · 상태줄 칸 메뉴) = 팝업 층 맨 뒤(외부 변경 띠·토스트·카드 위 · 사용자 10-07).
            self.status_menu.paint(&mut dc, &th);
            self.palette.paint(&mut dc, &th);
            let eb = self.editors.editor_bounds();
            // ★ 파일 적재 진행 막 — 편집 영역 가운데 · 맨 위 층(적재 중에는 입력도 받지 않는다).
            let delay =
                Duration::from_millis(self.settings.int("file.load_progress_ms").max(0) as u64);
            let active_tab = self.editors.active_id();
            Self::paint_file_load(&mut self.file_loads, active_tab, delay, eb, &mut dc, &th, s);
        }
        // ── 메뉴바 + 열린 드롭다운(별도 글꼴 크기 `ui.menu_font_size` · 팝업 규칙대로 맨 마지막 층 · 사용자 09-15)
        {
            let prefs = FontPrefs {
                base: SlotFont {
                    size: self.settings.font_px("ui.menu_font_size"),
                    bold: false,
                    italic: false,
                },
                ..FontPrefs::default()
            };
            let mut dc = RasterCtx::new(&mut *gfx, &self.ui_font, s)
                .clipped(self.frame_clip)
                .with_fonts(prefs);
            self.menubar.paint(&mut dc, &th);
            // ★ 툴바 버튼 툴팁 = 메뉴바 **뒤**(진짜 최상위 · 사용자 11-11 결정 A): 전역 툴팁 방향이 "위"(10-07 `ui.tooltip_above`)라
            //   맨 위 툴바의 툴팁은 메뉴바 띠에 놓이는데, 종전엔 메뉴바 패스가 그 뒤에 와서 덮어 **툴바 툴팁이 전부 안 보였다**.
            //   메뉴가 열린 동안(모달 · 툴바 hover가 낡아 있을 수 있다)은 그리지 않는다. 글꼴은 Status 슬롯(기본값)이라 메뉴 글꼴과 무관.
            if !self.menubar.is_open() {
                self.tool_dock.paint_tooltip(&mut dc, &th);
                // ★ 활동 막대 툴팁(사용자 11-11) — 아이콘 오른쪽 · 글 = 팔레트 명령 라벨(단축키 괄호는 뗀다).
                if let Some(id) = self.act_bar.hover_id() {
                    let label = super::commands::PALETTE
                        .iter()
                        .find(|c| c.id == id)
                        .map(|c| {
                            crate::order_win::without_shortcut(nsql_i18n::t(c.item)).to_string()
                        })
                        .unwrap_or_default();
                    self.act_bar.paint_tooltip(&mut dc, &th, &label);
                }
            }
        }
    }

    /// 열(블록) 선택 마우스 규칙(설정 `editor.column_select` · auto = OS별 · 사용자 09-17).
    pub(crate) fn column_rule(&self) -> &'static str {
        match self.settings.get("editor.column_select").unwrap_or("auto") {
            "auto" => {
                if cfg!(target_os = "windows") {
                    "alt_shift"
                } else if cfg!(target_os = "macos") {
                    "alt"
                } else {
                    "shift_right"
                }
            }
            "alt" => "alt",
            "shift_right" => "shift_right",
            _ => "alt_shift",
        }
    }
}

/// 상태줄 배치 결과(`App::paint_statusbar` · 자체 시험 덤프 `statusbar.dump`가 쓴다 · T-590).
struct StatusLaid {
    /// 실제로 그린 왼쪽 안내(말줄임 뒤).
    left: String,
    /// 칩 + 칸 전부가 겹치지 않고 들어가는 최소 폭(물리 px).
    need: i32,
    /// 자리가 없어 뺀 칸 수.
    dropped: usize,
    /// 칸이 넘어오면 안 되는 왼쪽 경계(칩 끝 · 물리 px).
    min_x: i32,
}

#[cfg(test)]
mod layer_order_tests {
    /// T-563(12-07): 편집기 탭 툴팁은 패널들 뒤 — 팝업 층(`paint_seg_overlays`)에서 그린다. 패널 그리기보다 앞에 두면
    /// 카드가 편집기 밖으로 걸칠 때 패널 글자가 카드를 덮는다(사용자 캡처). 그리기 순서 = 소스 순서라 글자 위치로 지킨다.
    #[test]
    fn tab_tooltip_is_painted_after_every_side_panel() {
        let src = include_str!("paint.rs");
        // 이 시험 본문(아래 낱말들)이 걸리지 않게 시험 모듈 앞까지만 본다.
        let src = &src[..src.find("mod layer_order_tests").unwrap_or(src.len())];
        let at = |needle: &str| {
            src.find(needle)
                .unwrap_or_else(|| panic!("missing: {needle}"))
        };
        let tip = at("self.editors.paint_tooltip(");
        assert_eq!(src.matches("self.editors.paint_tooltip(").count(), 1);
        assert!(
            tip > at("fn paint_seg_overlays"),
            "tab tooltip must be in the popup layer"
        );
        for panel in [
            "self.explorer.paint(",
            "self.search.paint(",
            "self.project_panel.paint(",
            "self.bm_panel.paint(",
            "self.outline_panel.paint(",
            "self.ai_panel.paint(",
            "self.ext_panel.paint(",
            "self.split_v.paint(",
            "self.ext_banner.paint(",
            "self.toasts.paint(",
        ] {
            assert!(tip > at(panel), "tab tooltip painted before {panel}");
        }
    }
}
