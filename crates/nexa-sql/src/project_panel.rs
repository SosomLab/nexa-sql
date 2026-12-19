//! 프로젝트 탐색기 패널(docs/67 §4 · 사용자 09-22) — 활동 막대 `view.project`.
//!
//! ```text
//! [▣ my-project                 ]   ← 헤더(프로젝트 이름 · 없으면 "No project")
//! [🔍 filter                    ]   ← 이름 필터(Enter 없이 즉시 · 폴더 깊이와 무관)
//!  ▾ sql                             ← 루트 폴더(프로젝트 파일 기준) · 지연 열거(펼칠 때만 `nexa_fs::list_opts`)
//!      a.sql
//!    ▸ archive
//!  ▸ D:/other
//! ```
//! - 클릭 = **미리보기 탭**(Sublime 차용 · 편집기 `open_preview` · 한 개만 재사용) · 더블클릭·Enter = 정식 탭 · Space = 미리보기.
//! - 프로젝트가 없으면 전 기능은 쓸 수 없지만 **클릭은 된다**: 안내 + "Open Project…"/"New Project…" 링크 행이 명령을 낸다.
//! - 필터가 비어 있지 않으면 펼치지 않은 폴더도 상한(`project.scan_max`)까지 열거해 이름을 찾는다 · 일치 항목과 그 조상만 보인다.
//!
//! 호스트가 하는 것: 매 틱 `tick` · 클릭 → [`ProjectPanel::take_open`] · 링크 → [`ProjectPanel::take_command`].

use crate::filterbar::{FilterBar, FilterEvent, SideBtn, GAP_Y, INPUT_H};
use crate::findbar::BtnKind;
use crate::toolicons;
use nexa_ctl::controls::{ContextMenu, CtxItem};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::{IconImage, InputEvent, Invalidations, Key as CtlKey, ScrollBars, TextBox};
use nexa_fs::shell::{IconKey, IconService, Lookup};
use nsql_i18n::{t, tf, Msg};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

/// OPEN FILES 한 줄(편집기 탭 · 사용자 09-23 "파일 필터 위쪽에 열린 파일 목록").
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenFile {
    pub id: u64,
    pub title: String,
    pub dirty: bool,
    pub active: bool,
    /// 동시 편집 칸에 든 탭(다중 선택 표시).
    pub grouped: bool,
    /// 탭 구분색(줄 색과 같음 · 점 색 · 09-28).
    pub color: Option<nexa_ctl::Color>,
}

// (열린 파일은 목록의 앞부분으로 한 스크롤에 든다 — 사용자 09-28 "열린 파일부터 그 아래 모두 스크롤 대상".)
/// 아이콘 조회가 다 끝난 뒤 이만큼 유휴면 셸 아이콘 워커를 거둔다(ms).
const ICON_WORKER_IDLE_MS: u64 = 5_000;

/// 행을 열라는 요청(1회성).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenReq {
    /// 정규화된 경로(`.` 성분 제거 · `clean_path` · 10-13 협업 관찰 `proj\.\x.png`).
    pub path: PathBuf,
    /// 정식 탭으로(더블클릭 · Enter) · 아니면 미리보기.
    pub permanent: bool,
}

struct Node {
    path: PathBuf,
    name: String,
    is_dir: bool,
    depth: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    expanded: bool,
    /// 자식을 열거했는가(폴더).
    loaded: bool,
    /// 열거 실패(없는 폴더 · 권한).
    error: bool,
}

/// 색인 모드에서 트리에 만드는 일치 파일 상한(그 밖은 "…외 N개" 안내 · 더 입력해 좁히기).
pub(crate) const INDEX_HITS_MAX: usize = 2000;

/// ★ 필터 열거 워커(사용자 09-23 "폴더/파일이 많아도 멈추지 않게 · 별도 스레드 · 분할 병렬 · 로그 병합") — [`crate::parwalk`]가
///   아직 열거하지 않은 폴더들 아래를 병렬로 읽어 **폴더째** 보내고, 패널은 틱마다 시간 예산 안에서 트리에 합친다(메인 루프는 막히지 않는다).
///   필터 글이 바뀌면 이전 열거는 취소되고(수신자 버림) 이미 트리에 들어온 폴더는 `loaded`라 다시 읽지 않는다.
struct Scan {
    rx: std::sync::mpsc::Receiver<crate::parwalk::DirMsg>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// 받은 폴더 수(진행 표시).
    dirs: usize,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// 틱 하나가 트리 합치기에 쓰는 시간 예산(ms) — 그 뒤는 다음 틱(입력이 밀리지 않게).
pub(crate) const SCAN_APPLY_BUDGET_MS: u128 = 6;

pub(crate) struct ProjectPanel {
    visible: bool,
    bounds: Rect,
    scale: f32,
    filter: FilterBar,
    /// ★ 상단 플래시(파일 색인 다시 읽기 동작·이유 · 사용자 10-07) — 필터 바 아래 · 보이는 동안 다시 그린다.
    flash: nexa_ctl::Flash,
    flash_live: bool,
    /// 플래시 모양(`ui.flash_shape` rounded = 둥근 5px) · 즉시 모드(향상 모드 = 페이드 없음 · 프레임 0).
    flash_rounded: bool,
    flash_instant: bool,
    /// 프로젝트 이름(없으면 None = 빈 상태).
    name: Option<String>,
    nodes: Vec<Node>,
    roots: Vec<usize>,
    /// 보이는 행 = 노드 인덱스.
    rows: Vec<usize>,
    scroll_y: i32,
    /// 가로 스크롤(긴 이름 · 깊은 트리 · 사용자 09-22) — 내용 폭은 행이 바뀔 때 한 번 잰다(`rows_gen`/`measured_gen`).
    scroll_x: i32,
    content_w: i32,
    rows_gen: u64,
    measured_gen: u64,
    bars: ScrollBars,
    sel: Option<usize>,
    /// 선택이 없을 때의 **캐럿 행**(빈 곳 클릭으로 해제한 자리 · 테두리만 · 키보드 이동의 시작점 · 사용자 09-23).
    caret: Option<usize>,
    hover: Option<(usize, Instant)>,
    list_rect: Rect,
    header_rect: Rect,
    /// 빈 상태의 링크 행(명령 id · 영역).
    links: Vec<(&'static str, Rect)>,
    row_h: i32,
    open: Option<OpenReq>,
    /// 링크·헤더·우클릭 메뉴가 낸 명령 id(`project.*` · 접미 인자가 붙을 수 있어 String).
    command: Option<String>,
    /// ★ 확장이 붙이는 우클릭 메뉴(146차 · docs/97 §5 ① · 호스트가 `set_menu_extras`).
    menu_extras: Vec<CtxItem>,
    /// 우클릭 메뉴(루트 = 프로젝트에서 폴더 제거 · 어디서나 폴더 추가 · 팝업 배치 규칙 = `ContextMenu` · 사용자 09-22).
    menu: ContextMenu,
    /// 메뉴를 연 행(루트 노드면 그 폴더 순번 = `roots` 순번).
    menu_row: Option<usize>,
    /// 최근 프로젝트가 있는가(빈 상태에 "프로젝트 전환…" 링크를 보일지 · 09-22).
    has_recent: bool,
    last_click: Option<(usize, Instant)>,
    dblclick_ms: u128,
    tooltip_ms: u128,
    clamp_w: i32,
    show_hidden: bool,
    show_dot: bool,
    /// 필터 열거의 메모리 상한(트리 항목 수 · 설정 `project.scan_max` · **0 = 무제한**).
    scan_max: usize,
    /// 필터 열거가 상한에 걸렸다(안내 한 줄).
    scan_capped: bool,
    /// 진행 중인 필터 열거(워커 · 없으면 None).
    scan: Option<Scan>,
    /// 워커 스레드 수(설정 `project.scan_threads` · 0 = 코어 수/2).
    scan_threads: usize,
    /// ★ 색인 모드(사용자 10-07 "Ctrl+P와 같은 데이터 원천"): 필터 열거를 워커 대신 호스트의 파일 색인으로 — 패널은 일치 파일의 조상만 노드로.
    index_mode: bool,
    /// 호스트에 색인 전달을 요청(필터 글이 바뀜) · 필터 글 세대 · 상한 밖 일치 수 · 색인 읽는 중 · 제외 폴더 있음.
    index_req: bool,
    filter_rev: u64,
    /// 누적 일치 수(증분 전달 · `from` > 0이면 이어 센다) · 상한 밖 일치 수.
    index_hits: usize,
    index_more: usize,
    index_scanning: bool,
    index_excluded: bool,
    /// 시간 예산에서 멈춰 아직 거르지 않은 색인이 남았다(틱을 계속 돌린다 · docs/135).
    index_left: bool,
    /// 읽지 못한 폴더(경로 · 사유) — 도착 순 병합 · 호스트가 `take_scan_log`로 로그 창에 옮긴다.
    scan_log: Vec<(PathBuf, String)>,
    /// 이번 필터 열거에서 읽지 못한 폴더 수(안내 한 줄).
    scan_errors: usize,
    /// 경로 → 노드(워커가 보낸 폴더를 트리에서 찾는다 · 노드는 지워지지 않고 붙기만 한다).
    path_index: std::collections::HashMap<PathBuf, usize>,
    filter_text: String,
    /// 파일/폴더 아이콘(설정 `project.icons` · 파일 대화상자와 같은 OS 셸 아이콘 서비스 · 향상 모드 = 끔 · 사용자 09-22).
    icons_on: bool,
    /// 서비스 RGBA → 이 창의 `IconImage` 변환 캐시(키 = 종류) · 폴백 그림 둘.
    icons: HashMap<IconKey, Rc<IconImage>>,
    fallback_dir: Rc<IconImage>,
    fallback_file: Rc<IconImage>,
    /// 마지막으로 본 서비스 버전(바뀌면 = 조회 결과 도착 → 다시 그린다).
    icon_version: u64,
    /// 조회가 전부 끝난 시각(ms) · `None` = 조회 중이거나 이미 거뒀다. 이 시각에서 [`ICON_WORKER_IDLE_MS`] 지나면
    /// 아이콘 워커 스레드(COM 아파트먼트 · 셸 아이콘 캐시 핸들 +GDI)를 거둔다(파일 대화상자는 닫힐 때 거둠 · 패널은 늘 열려 있으니 유휴로 · 96차 성능 점검).
    icon_idle_since: Option<u64>,
    /// OPEN FILES(편집기 탭 목록 · 호스트가 틱마다 `set_open_files`) · 그 영역.
    open_files: Vec<OpenFile>,
    open_rect: Rect,
    open_rows: Vec<Rect>,
    /// OPEN FILES에서 머문 행(× 닫기 표시).
    open_hover: Option<usize>,

    /// 활성 탭과 맞춘 선택 경로(사용자 09-22 "탭을 고르면 탐색기에도 선택 표시") — 접혀 있으면 행이 없어 보이지 않다가
    /// 사용자가 직접 펼치면(`rebuild_rows`) 그 행이 선택된 채 나타난다. 자동 확장(`project.auto_reveal`)은 `reveal`.
    sel_path: Option<PathBuf>,
    /// ★ 타입어헤드(사용자 09-28 "프로젝트 탐색기에도 · 열린 파일 목록도 포함해 키보드 이동") — nexa-ctl 부품 · 설정 `explorer.typeahead*` 공유.
    typeahead: nexa_ctl::TypeAhead,
    ta_cfg: crate::explorer::TypeAheadCfg,
    now_hint: u64,
    /// OPEN FILES 안의 키보드 선택(있으면 트리 선택보다 앞 · ↓로 트리 첫 행에 이어진다).
    open_sel: Option<usize>,
}

const ROW_H: f32 = 22.0;
const PAD: f32 = 8.0;
const INDENT: f32 = 14.0;

impl ProjectPanel {
    /// 언어 전환 뒤 재라벨(사용자 10-13 "플레이스홀더·버튼·토글 다국어").
    pub(crate) fn relabel(&mut self) {
        self.filter.set_placeholder(t(Msg::PhProjectFilter));
    }

    pub(crate) fn new() -> Self {
        // 필터 틀(부품) + 오른쪽 부가 토글: 숨김 파일 · 점 파일(Windows만 · 사용자 09-22).
        let mut side: Vec<SideBtn> = vec![(BtnKind::Hidden, toolicons::mi_visibility)];
        if cfg!(windows) {
            side.push((BtnKind::DotFiles, toolicons::mi_dot_file));
        }
        let filter = FilterBar::new(t(Msg::PhProjectFilter), &side).with_path_toggle();
        ProjectPanel {
            visible: false,
            bounds: Rect::default(),
            scale: 1.0,
            filter,
            flash: nexa_ctl::Flash::new(),
            flash_live: false,
            flash_rounded: true,
            flash_instant: false,
            name: None,
            nodes: Vec::new(),
            roots: Vec::new(),
            rows: Vec::new(),
            scroll_y: 0,
            scroll_x: 0,
            content_w: 0,
            rows_gen: 0,
            measured_gen: u64::MAX,
            bars: ScrollBars::new(),
            sel: None,
            caret: None,
            hover: None,
            list_rect: Rect::default(),
            header_rect: Rect::default(),
            links: Vec::new(),
            row_h: 22,
            open: None,
            command: None,
            menu_extras: Vec::new(),
            menu: ContextMenu::new(),
            menu_row: None,
            has_recent: false,
            last_click: None,
            dblclick_ms: 400,
            tooltip_ms: 600,
            clamp_w: i32::MAX / 2,
            show_hidden: false,
            show_dot: true,
            scan_max: 0,
            scan_capped: false,
            scan: None,
            scan_threads: 4,
            index_mode: false,
            index_req: false,
            filter_rev: 0,
            index_hits: 0,
            index_more: 0,
            index_scanning: false,
            index_excluded: false,
            index_left: false,
            scan_log: Vec::new(),
            scan_errors: 0,
            path_index: std::collections::HashMap::new(),
            filter_text: String::new(),
            icons_on: true,
            icons: HashMap::new(),
            fallback_dir: Rc::new(nexa_ctl::controls::fallback_file_icon(true)),
            fallback_file: Rc::new(nexa_ctl::controls::fallback_file_icon(false)),
            icon_version: 0,
            icon_idle_since: None,
            sel_path: None,
            open_files: Vec::new(),
            open_rect: Rect::default(),
            open_rows: Vec::new(),
            open_hover: None,

            typeahead: nexa_ctl::TypeAhead::default(),
            ta_cfg: crate::explorer::TypeAheadCfg::default(),
            now_hint: 0,
            open_sel: None,
        }
    }

    /// 타입어헤드 설정(호스트 · 객체 탐색기와 같은 한 벌).
    pub(crate) fn set_typeahead(&mut self, cfg: crate::explorer::TypeAheadCfg) {
        self.ta_cfg = cfg;
        self.typeahead.set_timeout(cfg.timeout_ms);
        if !cfg.enabled {
            self.typeahead.clear();
        }
    }

    /// 키보드 목록 = OPEN FILES(보이는 줄) + 트리 행 — 가상 순번 `k`의 라벨(접두 매치용).
    fn ta_len(&self) -> usize {
        self.open_files.len() + self.rows.len()
    }

    fn ta_label(&self, k: usize) -> String {
        let on = self.open_files.len();
        if k < on {
            self.open_files[k].title.clone()
        } else {
            self.rows
                .get(k - on)
                .map(|&n| self.nodes[n].name.clone())
                .unwrap_or_default()
        }
    }

    /// 지금 키보드 위치(가상 순번).
    fn ta_pos(&self) -> Option<usize> {
        let on = self.open_files.len();
        match (self.open_sel, self.sel.or(self.caret)) {
            (Some(k), _) => Some(k),
            (None, Some(r)) => Some(on + r),
            (None, None) => None,
        }
    }

    /// 가상 순번 → 선택 반영(OPEN FILES 또는 트리 행).
    fn ta_select(&mut self, k: usize) {
        let on = self.open_files.len();
        if k < on {
            self.open_sel = Some(k);
            self.open_ensure_visible(k);
        } else {
            self.open_sel = None;
            let r = k - on;
            if r < self.rows.len() {
                self.sel = Some(r);
                self.ensure_visible(r);
            }
        }
    }

    /// 타입어헤드 글자(접두 확장 = 지금 자리부터 · 새 접두 = 다음 자리부터 · 객체 탐색기와 같은 규칙).
    fn typeahead_char(&mut self, c: char) -> bool {
        if !self.ta_cfg.enabled || !self.ta_cfg.filter.accepts(c) {
            return false;
        }
        let q = self.typeahead.push(c, self.now_hint);
        let n = self.ta_len();
        if n == 0 {
            return true;
        }
        let from = self
            .ta_pos()
            .map_or(0, |p| if q.include_caret { p } else { (p + 1) % n });
        if let Some(k) = nexa_ctl::typeahead::find_prefix(n, from, &q.prefix, |k| self.ta_label(k))
        {
            self.ta_select(k);
        }
        true
    }

    /// ↑/↓ — 타입어헤드 활성이면 접두 매치 안에서 순환 · 아니면 OPEN FILES ↔ 트리를 한 목록처럼.
    fn ta_step(&mut self, down: bool) -> bool {
        let n = self.ta_len();
        if n == 0 {
            return false;
        }
        let ta = self.typeahead.composing();
        let pos = self.ta_pos();
        if !ta.is_empty() {
            self.typeahead.touch(self.now_hint);
            let from = pos.map_or(0, |p| if down { (p + 1) % n } else { (p + n - 1) % n });
            let hit = if down {
                nexa_ctl::typeahead::find_prefix(n, from, &ta, |k| self.ta_label(k))
            } else {
                nexa_ctl::typeahead::find_prefix_rev(n, from, &ta, |k| self.ta_label(k))
            };
            if let Some(k) = hit {
                self.ta_select(k);
            }
            return true;
        }
        let next = match pos {
            None => 0,
            Some(p) if down => (p + 1).min(n - 1),
            Some(p) => p.saturating_sub(1),
        };
        self.ta_select(next);
        true
    }

    /// 입력 중인 접두(HUD) · 위치.
    fn typeahead_text(&self) -> String {
        self.typeahead.composing()
    }

    /// OPEN FILES 갱신(바뀔 때만 · 줄 수가 바뀌면 다시 배치).
    /// ★ 줄 수가 바뀌면 **트리 행이 제자리에 있게 스크롤을 보정**한다(사용자 10-07: 미열림 파일을 클릭하면 미리보기 탭이 열려 OPEN FILES가
    ///   한 줄 늘고 트리가 한 칸 밀려 더블클릭의 둘째 클릭이 다른 행에 떨어졌다 · 닫혀서 줄어들 때도 같은 보정 · 상한에 걸리면 그만큼만).
    pub(crate) fn set_open_files(&mut self, v: Vec<OpenFile>) -> bool {
        if v == self.open_files {
            return false;
        }
        let before = self.open_block_rows() as i32;
        self.open_files = v;
        let after = self.open_block_rows() as i32;
        if before != after {
            let (b, s) = (self.bounds, self.scale);
            self.set_bounds(b, s);
            if self.name.is_some() && !self.rows.is_empty() {
                self.scroll_y += (after - before) * self.row_h.max(1);
                self.clamp_scroll();
            }
        }
        true
    }

    /// OPEN FILES 행의 × 닫기 영역(오른쪽 끝).
    fn open_close_rect(&self, r: Rect) -> Rect {
        let w = (r.h as f32 * 0.9).round() as i32;
        Rect::new(
            r.right() - w - (4.0 * self.scale).round() as i32,
            r.y,
            w,
            r.h,
        )
    }

    /// 열린 파일 블록의 행 수(제목 1 + 항목 · 없으면 0) — 목록 스크롤의 **앞부분**(사용자 09-28 "열린 파일부터 아래 전부 한 스크롤").
    fn open_block_rows(&self) -> usize {
        if self.open_files.is_empty() {
            0
        } else {
            1 + self.open_files.len()
        }
    }

    /// "프로젝트 폴더" 머리글 행(프로젝트가 열려 있으면 1 · 사용자 09-28 "열린 파일과 같은 스타일의 영역 머리글").
    fn tree_header_rows(&self) -> usize {
        usize::from(self.name.is_some())
    }

    /// 트리 행 앞에 오는 행 수 = 열린 파일 블록 + 폴더 머리글.
    fn prefix_rows(&self) -> usize {
        self.open_block_rows() + self.tree_header_rows()
    }

    /// ★ 고정 머리글(사용자 09-28 · 객체 탐색기의 서버 헤더와 같은 규칙): 스크롤로 머리글이 위로 나간 영역의 내용이 아직 보이면
    ///   그 머리글을 목록 맨 위에 붙이고, 다음 영역 머리글이 올라오면 그만큼 밀려 나간다. (행 영역, 글)
    fn pinned_header(&self) -> Option<(Rect, Msg)> {
        let lr = self.list_rect;
        let rh = self.row_h.max(1);
        let y0 = lr.y - self.scroll_y;
        let ob = self.open_block_rows() as i32;
        let extra = i32::from(self.scan_capped);
        let mut spans: Vec<(i32, i32, Msg)> = Vec::new();
        if ob > 0 {
            spans.push((y0, y0 + ob * rh, Msg::ProjOpenFiles));
        }
        if self.tree_header_rows() > 0 {
            let hy = y0 + ob * rh;
            let rows = 1 + self.rows.len() as i32 + extra;
            spans.push((hy, hy + rows * rh, Msg::ProjFolders));
        }
        let k = spans
            .iter()
            .position(|(hy, end, _)| *hy < lr.y && *end > lr.y)?;
        let (_, _, m) = spans[k];
        let mut y = lr.y;
        if let Some((nhy, _, _)) = spans.get(k + 1) {
            y = y.min(nhy - rh);
        }
        let r = Rect::new(lr.x, y, lr.w, rh);
        (r.bottom() > lr.y).then_some((r, m))
    }

    /// 영역 머리글 한 줄(열린 파일 · 프로젝트 폴더 공통 모양 — 굵은 흐린 글 · 바탕 = 패널색 · 고정이면 아래 구분선).
    fn paint_section_header(
        &self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        r: Rect,
        clip: Rect,
        text: &str,
        pinned: bool,
    ) {
        if clip.h <= 0 {
            return;
        }
        let pad = (PAD * self.scale).round() as i32;
        dc.fill_rect(clip, th.panel_bg);
        dc.select_font(FontSlot::Base, true);
        let hy = dc.text_center_y(r.y, r.h);
        dc.text(r.x + pad, hy, clip, text, th.text_dim);
        dc.select_font(FontSlot::Base, false);
        if pinned {
            dc.fill_rect(Rect::new(clip.x, clip.bottom() - 1, clip.w, 1), th.border);
        }
    }

    /// 목록 좌표(위에서 `top` px)가 보이게 스크롤 — 위로 갈 때는 고정 머리글 한 줄 아래에 오게.
    fn scroll_to_show(&mut self, top: i32) {
        let rh = self.row_h;
        if top - rh < self.scroll_y {
            self.scroll_y = (top - rh).max(0);
        } else if top + rh > self.scroll_y + self.list_rect.h {
            self.scroll_y = top + rh - self.list_rect.h;
        }
        self.clamp_scroll();
        self.relayout_open_rows();
        // 포인터가 멈춘 채 목록이 움직였다 → 옛 행 hover·툴팁은 지운다(다음 이동에서 다시 판정 · 협업 V1 bin40 ②).
        self.hover = None;
    }

    /// 열린 파일 항목 `k`가 보이게(제목 줄 다음이 0번).
    fn open_ensure_visible(&mut self, k: usize) {
        self.scroll_to_show((1 + k as i32) * self.row_h);
    }

    /// 스크롤이 반영된 열린 파일 rect(제목 줄 영역 `open_rect` · 항목 줄 `open_rows` · 목록 밖 = 빈 rect · 히트 없음).
    fn relayout_open_rows(&mut self) {
        let lr = self.list_rect;
        let rh = self.row_h;
        let n = self.open_files.len();
        let y0 = lr.y - self.scroll_y;
        self.open_rect = if n == 0 {
            Rect::new(0, 0, 0, 0)
        } else {
            Rect::new(lr.x, y0, lr.w, rh * (1 + n as i32))
        };
        self.open_rows = (0..n)
            .map(|i| {
                let r = Rect::new(lr.x, y0 + rh * (1 + i as i32), lr.w, rh);
                if r.bottom() <= lr.y || r.y >= lr.bottom() {
                    Rect::new(0, 0, 0, 0)
                } else {
                    r
                }
            })
            .collect();
    }

    /// 파일/폴더 아이콘 켬/끔(설정 `project.icons` · 끄면 캐시도 비운다 = 상주 0).
    pub(crate) fn set_icons(&mut self, on: bool) {
        self.icons_on = on;
        if !on {
            self.icons.clear();
        }
    }

    /// 종류 아이콘 — 캐시 적중/도착이면 OS 아이콘, 아니면(조회 중·없음) 자체 그림(파일 대화상자와 같은 규칙 · 절대 막지 않는다).
    fn icon_for(&mut self, is_dir: bool, ext: &str) -> Rc<IconImage> {
        let key = IconKey::Kind {
            ext: ext.to_string(),
            is_dir,
        };
        if let Some(img) = self.icons.get(&key) {
            return img.clone();
        }
        let look = IconService::global().icon(&key, false);
        match look {
            Lookup::Ready(Some(ic)) => {
                let rc = Rc::new(IconImage::from_rgba(ic.w, ic.h, ic.rgba.clone()));
                self.icons.insert(key, rc.clone());
                rc
            }
            Lookup::Pending | Lookup::Ready(None) => {
                if matches!(look, Lookup::Pending) {
                    // 새 조회가 나갔다 → 유휴 시계는 결과가 다 도착한 뒤 `tick`에서 다시 시작.
                    self.icon_idle_since = None;
                }
                if is_dir {
                    self.fallback_dir.clone()
                } else {
                    self.fallback_file.clone()
                }
            }
        }
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.visible
    }

    /// 끌어 놓기 대상 = 파일 필터 상자(10-12 · 보일 때만).
    pub(crate) fn drop_box_at(&self, p: Point) -> Option<Rect> {
        self.visible.then(|| self.filter.drop_box_at(p)).flatten()
    }

    pub(crate) fn drop_insert(&mut self, p: Point, text: &str) -> bool {
        self.visible && self.filter.drop_insert(p, text)
    }

    pub(crate) fn set_visible(&mut self, on: bool) {
        self.visible = on;
        if !on {
            self.set_focused(false);
        }
    }

    pub(crate) fn bounds(&self) -> Rect {
        if self.visible {
            self.bounds
        } else {
            Rect::default()
        }
    }

    pub(crate) fn set_tooltip_delay(&mut self, ms: u128) {
        self.tooltip_ms = ms;
        self.filter.set_tooltip_delay(ms);
    }

    /// 필터 검색어 이력 잇기(전역 · `filter.project` · 사용자 09-23).
    pub(crate) fn set_history(&mut self, h: crate::search_history::SharedHistory) {
        self.filter.set_history(h, "filter.project");
    }

    pub(crate) fn set_dblclick_ms(&mut self, ms: u128) {
        self.dblclick_ms = ms;
    }

    pub(crate) fn set_clamp_width(&mut self, w: i32) {
        self.clamp_w = w;
        self.filter.set_clamp_width(w);
    }

    pub(crate) fn set_list_opts(
        &mut self,
        show_hidden: bool,
        show_dot: bool,
        scan_max: usize,
        scan_threads: usize,
    ) {
        let changed = self.show_hidden != show_hidden || self.show_dot != show_dot;
        self.show_hidden = show_hidden;
        self.show_dot = show_dot;
        // 0 = 무제한 · 그 밖은 최소 100(사용자 09-23 설계 변경 = 워커 열거라 상한은 메모리 보호용).
        self.scan_max = if scan_max == 0 { 0 } else { scan_max.max(100) };
        self.scan_threads = scan_threads.min(crate::parwalk::MAX_THREADS);
        self.filter.set_checked(BtnKind::Hidden, show_hidden);
        self.filter.set_checked(BtnKind::DotFiles, show_dot);
        // 표시 규칙이 바뀌면 펼친 폴더를 다시 열거(토글 · 설정 창 · 파일 대화상자 어디서 바꿔도).
        if changed && self.name.is_some() {
            self.refresh();
        }
    }

    #[cfg(test)]
    pub(crate) fn has_project(&self) -> bool {
        self.name.is_some()
    }

    /// 프로젝트를 바꾼다(없으면 `None`) — 트리를 다시 만든다(루트만 · 펼침은 사용자가).
    pub(crate) fn set_project(
        &mut self,
        name: Option<String>,
        folders: &[PathBuf],
        selected: Option<&Path>,
    ) {
        self.name = name;
        self.scan = None;
        self.scan_capped = false;
        self.scan_errors = 0;
        self.nodes.clear();
        self.roots.clear();
        self.path_index.clear();
        self.sel = None;
        self.scroll_y = 0;
        self.scroll_x = 0;
        self.hover = None;
        for f in folders {
            let label = f
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| nexa_fs::path::display(f));
            let i = self.nodes.len();
            self.nodes.push(Node {
                // 루트 경로의 `.` 성분 제거(프로젝트 폴더 "." → 자식 경로가 `proj\\.\\x`로 보이던 관찰 · 10-13) — 자식은 이 경로를 잇는다.
                path: clean_dots(f),
                name: label,
                is_dir: true,
                depth: 0,
                parent: None,
                children: Vec::new(),
                expanded: false,
                loaded: false,
                error: false,
            });
            self.path_index.insert(f.clone(), i);
            self.roots.push(i);
        }
        // 루트가 하나면 바로 펼친다(한 번 더 누르지 않게).
        if self.roots.len() == 1 {
            self.expand(self.roots[0]);
        }
        self.rebuild_rows();
        // 마지막 클릭 위치 복원(프로젝트 파일 `selected` · 사용자 09-22) — 조상 펼치고 선택 · 없는 경로면 무시.
        if let Some(p) = selected {
            self.reveal(p);
        }
    }

    /// 지금 보이는 줄 수(필터 뒤 · AI 도구 `filter_project`의 답).
    pub(crate) fn shown_rows(&self) -> usize {
        self.rows.len()
    }

    /// 필터 글을 넣고 바로 거른다(자체 시험 `project.filter:` · 키 주입 없이).
    pub(crate) fn set_filter_text(&mut self, text: &str) {
        self.filter.set_text(text);
        // 입력 경로(`apply_filter`)와 **같은 길** — 색인 모드면 워커 대신 색인 요청(10-07).
        self.apply_filter(text.to_string());
    }

    /// 활성 탭의 파일을 선택 표시(펼치지 않는다 · 스크롤 안 함) — 보이는 행이면 지금 선택 · 접혀 있으면 펼칠 때 선택돼 나타난다.
    pub(crate) fn mark_path(&mut self, p: &Path) {
        self.sel_path = Some(p.to_path_buf());
        self.sel = self.rows.iter().position(|&n| self.nodes[n].path == p);
    }

    /// 활성 탭이 트리 밖 파일(또는 파일 아님)이면 선택 표시를 지운다 — 닫힌 파일의 선택이 남지 않게(협업 V1 bin42 관찰 · 10-07).
    pub(crate) fn clear_mark(&mut self) {
        self.sel_path = None;
        self.sel = None;
    }

    /// 지금 선택된 항목의 경로(프로젝트 파일 `selected`에 저장).
    pub(crate) fn selected_path(&self) -> Option<PathBuf> {
        self.sel
            .and_then(|r| self.rows.get(r))
            .map(|&n| self.nodes[n].path.clone())
    }

    /// 디스크가 바뀌었을 수 있다 — 펼친 폴더를 다시 열거(호스트: 파일 저장·새 파일 뒤).
    /// ★ 폴더 `dir`의 **자식 이름 집합**이 트리의 것과 다른가(사용자 10-07 "저장하면 폴더 부분이 깜빡임" = 구조 변화가 없는데도 `refresh()`로
    /// 전체 트리를 다시 만들던 것) — 트리에 없거나 아직 안 읽은 폴더 = 거짓(다시 만들 것도 없다) · 폴더가 사라졌으면 참.
    pub(crate) fn dir_children_differ(
        &self,
        dir: &Path,
        show_hidden: bool,
        show_dot: bool,
    ) -> bool {
        let Some(node) = self
            .nodes
            .iter()
            .find(|n| n.is_dir && n.loaded && n.path == dir)
        else {
            return false;
        };
        let Ok(entries) = nexa_fs::list_opts(dir, show_hidden, show_dot) else {
            return true;
        };
        let now: std::collections::BTreeSet<&str> =
            entries.iter().map(|e| e.name.as_str()).collect();
        let have: std::collections::BTreeSet<&str> = node
            .children
            .iter()
            .filter_map(|&c| self.nodes.get(c))
            .map(|n| n.name.as_str())
            .collect();
        now != have
    }

    pub(crate) fn refresh(&mut self) {
        // ★ 색인 모드(필터 글 있음)에서 트리를 다시 만들면 일치 노드가 사라진다 → 호스트에 **전체 재적용**을 요청(사용자 10-07 "결과가 있다가
        //   폴더 감시 갱신 뒤 '일치 없음'").
        if self.index_wanted().is_some() {
            self.index_req = true;
        }
        let expanded: Vec<PathBuf> = self
            .nodes
            .iter()
            .filter(|n| n.is_dir && n.expanded)
            .map(|n| n.path.clone())
            .collect();
        let name = self.name.clone();
        let folders: Vec<PathBuf> = self
            .roots
            .iter()
            .map(|&r| self.nodes[r].path.clone())
            .collect();
        let sel_path = self
            .sel
            .and_then(|r| self.rows.get(r))
            .map(|&n| self.nodes[n].path.clone());
        let scroll = self.scroll_y;
        self.set_project(name, &folders, None);
        for p in expanded {
            if let Some(i) = self.nodes.iter().position(|n| n.path == p) {
                self.expand(i);
            }
        }
        self.rebuild_rows();
        if let Some(p) = sel_path {
            self.sel = self.rows.iter().position(|&n| self.nodes[n].path == p);
        }
        self.scroll_y = scroll;
        self.clamp_scroll();
    }

    /// 활성 탭의 파일을 트리에서 골라 보인다(있으면 · 조상을 펼친다). 호스트 배선 = T-165 P4 잔여(`project.reveal_active`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn reveal(&mut self, path: &Path) -> bool {
        self.reveal_inner(path, true)
    }

    /// 조상을 펼치고 트리 행을 **선택만**(스크롤·포커스 이동 없음) — 탭 전환 동기(사용자 10-07 "탐색기에 표시 가능하면 선택 상태만 ·
    /// 포커스는 열린 파일로"). 트리로 스크롤하는 것은 사용자가 "프로젝트 탐색기에서 보기"를 눌렀을 때(`reveal`)뿐.
    pub(crate) fn reveal_quiet(&mut self, path: &Path) -> bool {
        self.reveal_inner(path, false)
    }

    /// 열린 파일(OPEN FILES) 중 **활성 탭 행**이 보이게 스크롤 — 탭 전환의 기본 포커스 자리(사용자 10-07).
    pub(crate) fn focus_open_active(&mut self) {
        if let Some(k) = self.open_files.iter().position(|f| f.active) {
            let top = (1 + k) as i32 * self.row_h.max(1);
            self.scroll_to_show(top);
        }
    }

    fn reveal_inner(&mut self, path: &Path, scroll: bool) -> bool {
        // 조상 루트를 찾아 경로를 따라 펼친다.
        let root = self
            .roots
            .iter()
            .copied()
            .find(|&r| path.starts_with(&self.nodes[r].path));
        let Some(mut cur) = root else {
            return false;
        };
        loop {
            if self.nodes[cur].path == path {
                break;
            }
            self.expand(cur);
            let next = self.nodes[cur]
                .children
                .iter()
                .copied()
                .find(|&c| path.starts_with(&self.nodes[c].path));
            match next {
                Some(c) => cur = c,
                None => return false,
            }
        }
        self.rebuild_rows();
        if let Some(r) = self.rows.iter().position(|&n| n == cur) {
            self.sel = Some(r);
            self.sel_path = Some(path.to_path_buf());
            if scroll {
                self.ensure_visible(r);
            }
            return true;
        }
        false
    }

    /// 지금 펼쳐진 폴더들(루트 포함 · 트리 순서) — 프로젝트 파일에 저장(사용자 09-23 "좌측 기능별 복원").
    pub(crate) fn expanded_dirs(&self) -> Vec<PathBuf> {
        self.nodes
            .iter()
            .filter(|n| n.is_dir && n.expanded && n.loaded && !n.error)
            .map(|n| n.path.clone())
            .collect()
    }

    /// 저장된 펼침 상태를 되살린다 — 각 폴더까지 조상을 따라 펼친다(선택·스크롤은 건드리지 않음 · 없는 폴더는 건너뜀).
    pub(crate) fn expand_dirs(&mut self, dirs: &[PathBuf]) {
        for path in dirs {
            let root = self
                .roots
                .iter()
                .copied()
                .find(|&r| path.starts_with(&self.nodes[r].path));
            let Some(mut cur) = root else { continue };
            loop {
                self.expand(cur);
                if self.nodes[cur].path == *path {
                    break;
                }
                let next = self.nodes[cur]
                    .children
                    .iter()
                    .copied()
                    .find(|&c| self.nodes[c].is_dir && path.starts_with(&self.nodes[c].path));
                match next {
                    Some(c) => cur = c,
                    None => break,
                }
            }
        }
        self.rebuild_rows();
    }

    pub(crate) fn set_focused(&mut self, on: bool) {
        if !on {
            self.filter.set_focused(false);
        } else if self.sel.is_none() && self.name.is_some() {
            self.filter.set_focused(true);
        }
    }

    pub(crate) fn focus_filter(&mut self) {
        if self.name.is_some() {
            self.filter.set_focused(true);
        }
    }

    /// 글 입력 상자(필터)가 포커스인가 — 호스트의 IME 허용 판정(아니면 패널 = 타입어헤드 대상 · IME 끊음 · 09-28).
    pub(crate) fn wants_ime(&self) -> bool {
        self.filter.is_focused()
    }

    pub(crate) fn focused_textbox(&mut self) -> Option<&mut TextBox> {
        if self.filter.is_focused() {
            Some(self.filter.tb_mut())
        } else {
            None
        }
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        self.scale = scale;
        self.menu.set_scale(scale);
        let px = |v: f32| (v * scale).round() as i32;
        let pad = px(PAD);
        let ih = px(INPUT_H);
        self.row_h = px(ROW_H);
        self.header_rect = Rect::new(b.x, b.y + px(4.0), b.w, self.row_h);
        // ★ 배치(사용자 09-28): 프로젝트 이름 → **파일 필터** → 목록[열린 파일 + 항목 · 폴더들 + 항목] 한 스크롤.
        // 필터 위·아래 여백 = 부품 상수(네 패널 공통 · 사용자 09-22).
        let y1 = self.header_rect.bottom() + px(GAP_Y);
        self.filter.set_bounds(
            Rect::new(b.x + pad, y1, (b.w - pad * 2).max(px(80.0)), ih),
            scale,
        );
        let list_top = y1 + ih + px(GAP_Y);
        // 오른쪽 테두리 한 줄(`b.right() - 1`)은 목록 밖 — 구역 머리·선택 행 배경이 스플리터 선을 덮었다(사용자 10-13 · 확장 패널과 같다).
        self.list_rect = Rect::new(
            b.x,
            list_top,
            (b.w - 1).max(0),
            (b.bottom() - list_top).max(0),
        );
        self.clamp_scroll();
        self.relayout_open_rows();
    }

    pub(crate) fn take_open(&mut self) -> Option<OpenReq> {
        self.open.take()
    }

    pub(crate) fn set_has_recent(&mut self, on: bool) {
        self.has_recent = on;
    }

    /// ★ 확장 우클릭 메뉴 항목(146차 · 호스트가 확장 적용 때마다).
    pub(crate) fn set_menu_extras(&mut self, items: Vec<CtxItem>) {
        self.menu_extras = items;
    }

    pub(crate) fn take_command(&mut self) -> Option<String> {
        self.command.take()
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_open() || self.filter.popup_open()
    }

    /// 열린 우클릭 메뉴 영역(필터 상자 팝업 포함 · 10-13 배타 규칙 전수).
    pub(crate) fn menu_bounds(&self) -> Rect {
        if self.menu.is_open() {
            return self.menu.bounds();
        }
        self.filter.popup_bounds()
    }

    pub(crate) fn close_menu(&mut self) {
        self.menu.close();
        self.filter.close_popups();
    }

    /// 메뉴(팝업 층 · 창의 맨 마지막에).
    pub(crate) fn paint_popup(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        if self.visible && self.menu.is_open() {
            self.menu.paint(dc, th);
        }
    }

    /// 우클릭 메뉴 열기 — **루트 노드에서만** "프로젝트에서 폴더 제거"(폴더 추가는 Project 풀다운에 · 사용자 09-22 "추가 메뉴는 필요 없다").
    fn open_menu(&mut self, p: Point) {
        let row = self.row_at(p);
        if let Some(r) = row {
            self.sel = Some(r);
        }
        self.menu_row = row;
        let Some(node) = row.and_then(|r| self.rows.get(r)).copied() else {
            return;
        };
        let is_root = self.nodes[node].parent.is_none();
        // 폴더·파일 공통(사용자 09-28): 이름 복사 · 경로 복사 · 파일 위치 열기 · (루트) 프로젝트에서 폴더 제거.
        let mut items = vec![
            CtxItem::item("copy_name", t(Msg::MnCopyName)),
            CtxItem::item("copy_path", t(Msg::MnCopyPath)),
            CtxItem::Separator,
            CtxItem::item("reveal", t(Msg::MnRevealFile)),
        ];
        if is_root {
            items.push(CtxItem::Separator);
            // ★ T-172 (B): 못 찾은 루트 폴더 = 이 PC에서의 자리를 다시 지정.
            if !self.nodes[node].path.is_dir() {
                items.push(CtxItem::item(
                    "relocate_folder",
                    t(Msg::MnProjectRelocateFolder),
                ));
            }
            items.push(CtxItem::item(
                "remove_folder",
                t(Msg::MnProjectRemoveFolder),
            ));
        }
        // ★ 확장 메뉴(target = project_explorer · 146차): 파일 행에만.
        if !self.menu_extras.is_empty() && !self.nodes[node].is_dir {
            items.push(CtxItem::Separator);
            items.extend(self.menu_extras.iter().cloned());
        }
        let text_w = (self.row_h * 10).max(180);
        // host = 아는 한 창 전체(팝업 배치 규칙 ③) — 패널은 창 높이를 모르므로 폭만 clamp · 세로는 그리는 시점의 표면 크기 안전망.
        let host = Rect::new(0, 0, self.clamp_w, i32::MAX / 4);
        crate::menu_icons::open_at(&mut self.menu, p.x, p.y, items, host, text_w, self.scale);
    }

    fn menu_pick(&mut self, id: &str) {
        let path = self
            .menu_row
            .and_then(|r| self.rows.get(r).copied())
            .map(|n| self.nodes[n].path.to_string_lossy().into_owned());
        let prefix = match id {
            "copy_name" => Some("path.copy_name:"),
            "copy_path" => Some("path.copy_full:"),
            "reveal" => Some("path.reveal:"),
            _ => None,
        };
        if let (Some(pre), Some(p)) = (prefix, path.clone()) {
            self.command = Some(format!("{pre}{p}"));
            return;
        }
        // ★ 확장 명령(146차): `ext.run:<명령 id>:<경로>` — 호스트가 그 경로를 상황으로 실행.
        if id.starts_with("ext.") {
            if let Some(p) = path {
                self.command = Some(format!("ext.run:{id}:{p}"));
            }
            return;
        }
        if id != "remove_folder" && id != "relocate_folder" {
            return;
        }
        // 루트 노드의 순번 = 프로젝트 폴더 순번(`set_project`가 `folders` 순서대로 루트를 만든다).
        let idx = self
            .menu_row
            .and_then(|r| self.rows.get(r).copied())
            .and_then(|n| self.roots.iter().position(|&x| x == n));
        if let Some(i) = idx {
            self.command = Some(format!("project.{id}:{i}"));
        }
    }

    // ───────────────────────── 트리 ──────────────────

    fn list_children(&mut self, i: usize) {
        if self.nodes[i].loaded || !self.nodes[i].is_dir {
            return;
        }
        let path = self.nodes[i].path.clone();
        let listed = nexa_fs::list_opts(&path, self.show_hidden, self.show_dot);
        self.fill_children(i, listed.map_err(|e| e.to_string()));
    }

    /// 열거 결과를 노드 `i`의 자식으로 붙인다(동기 펼침과 워커 열거가 같은 길 · 폴더 먼저 · 이름순 대소문자 무시).
    fn fill_children(&mut self, i: usize, listed: Result<Vec<nexa_fs::Entry>, String>) {
        self.nodes[i].loaded = true;
        let depth = self.nodes[i].depth + 1;
        match listed {
            Ok(mut entries) => {
                entries.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then_with(|| nexa_ctl::natural::cmp_names(&a.name, &b.name))
                });
                let mut kids = Vec::with_capacity(entries.len());
                for e in entries {
                    let k = self.nodes.len();
                    self.path_index.insert(e.path.clone(), k);
                    self.nodes.push(Node {
                        path: e.path,
                        name: e.name,
                        is_dir: e.is_dir,
                        depth,
                        parent: Some(i),
                        children: Vec::new(),
                        expanded: false,
                        loaded: false,
                        error: false,
                    });
                    kids.push(k);
                }
                self.nodes[i].children = kids;
                self.nodes[i].error = false;
            }
            Err(_) => self.nodes[i].error = true,
        }
    }

    fn expand(&mut self, i: usize) {
        if !self.nodes[i].is_dir {
            return;
        }
        self.list_children(i);
        self.nodes[i].expanded = true;
    }

    fn toggle(&mut self, i: usize) {
        if !self.nodes[i].is_dir {
            return;
        }
        if self.nodes[i].expanded {
            self.nodes[i].expanded = false;
        } else {
            self.expand(i);
        }
        self.rebuild_rows();
    }

    /// 필터용 열거 — 아직 열거하지 않은 폴더를 **워커가 뒤에서** 병렬로 읽는다(사용자 09-23 설계 변경 · 종전 = 동기 BFS + 5,000 상한).
    /// 여기서는 열거할 폴더(트리에 있지만 `loaded`가 아닌 것)를 모아 열거를 시작만 하고, 결과는 [`Self::tick`]이 합친다.
    /// 상한(`scan_max` > 0)은 메모리 보호용 — 이미 넘겼으면 시작하지 않고 "멈춤"만 표시(새로 열거할 폴더가 없으면 표시하지 않는다 ·
    /// 사용자 09-22 "5000개 열거가 안 된 것 같은데 왜 표시되지").
    fn scan_for_filter(&mut self) {
        self.scan_capped = false;
        let mut pending: Vec<PathBuf> = Vec::new();
        let mut queue: Vec<usize> = self.roots.clone();
        let mut qi = 0;
        while qi < queue.len() {
            let i = queue[qi];
            qi += 1;
            if !self.nodes[i].loaded {
                if !self.nodes[i].error {
                    pending.push(self.nodes[i].path.clone());
                }
                continue;
            }
            for &c in &self.nodes[i].children {
                if self.nodes[c].is_dir {
                    queue.push(c);
                }
            }
        }
        if pending.is_empty() {
            self.scan = None;
            return;
        }
        if self.scan_max > 0 && self.nodes.len() >= self.scan_max {
            self.scan = None;
            self.scan_capped = true;
            return;
        }
        // 이전 열거는 버린다(Drop = 취소) · 새 열거 시작.
        self.scan = None;
        self.scan_errors = 0;
        let (rx, cancel) = crate::parwalk::spawn(
            pending,
            crate::parwalk::ListOpts {
                show_hidden: self.show_hidden,
                show_dot: self.show_dot,
                // 프로젝트 탐색기 트리는 전부 보인다(제외 규칙은 Goto Anything 색인에만 · D-260 공용화는 다음 단계).
                skip_dirs: Vec::new(),
                // ★ T-290(216차): `.gitignore`도 색인에만 — 트리에는 무시 파일도 그대로 보인다(VS Code 탐색기와 같음).
                gitignore: false,
            },
            self.scan_threads,
        );
        self.scan = Some(Scan {
            rx,
            cancel,
            dirs: 0,
        });
    }

    /// 워커가 보낸 폴더를 트리에 합친다(틱 · 시간 예산 안에서) — 합친 것이 있으면 true(행 다시 만들기).
    fn scan_pump(&mut self) -> bool {
        // 진행 중 열거를 잠시 꺼내 든다(트리를 고치는 동안 self를 둘로 빌리지 않게) · 끝나지 않았으면 되돌려 놓는다.
        let Some(mut scan) = self.scan.take() else {
            return false;
        };
        let t0 = std::time::Instant::now();
        let mut applied = false;
        let mut finished = false;
        let mut capped = false;
        loop {
            if t0.elapsed().as_millis() >= SCAN_APPLY_BUDGET_MS {
                break;
            }
            let msg = match scan.rx.try_recv() {
                Ok(m) => m,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            };
            match msg {
                crate::parwalk::DirMsg::Dir { path, entries } => {
                    scan.dirs += 1;
                    let Some(&i) = self.path_index.get(&path) else {
                        continue; // 트리에 없는 폴더(취소된 옛 열거의 잔여)
                    };
                    if self.nodes[i].loaded {
                        continue;
                    }
                    if let Err(e) = &entries {
                        self.scan_errors += 1;
                        self.scan_log.push((path, e.clone()));
                    }
                    self.fill_children(i, entries);
                    applied = true;
                    if self.scan_max > 0 && self.nodes.len() >= self.scan_max {
                        capped = true;
                        break;
                    }
                }
                crate::parwalk::DirMsg::Done { dirs } => {
                    scan.dirs = scan.dirs.max(dirs);
                    finished = true;
                    break;
                }
            }
        }
        if capped {
            self.scan_capped = true; // scan은 여기서 버려진다(Drop = 취소)
        } else if !finished {
            self.scan = Some(scan);
        }
        applied || finished || capped
    }

    /// 필터 열거가 진행 중인가(호스트는 `animating()`으로 틱을 계속 돌린다 · 시험용).
    #[cfg(test)]
    fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    /// 읽지 못한 폴더(경로 · 사유)를 거둔다 — 호스트가 로그 창에 쓴다(도착 순 = 병합 순).
    pub(crate) fn take_scan_log(&mut self) -> Vec<(PathBuf, String)> {
        std::mem::take(&mut self.scan_log)
    }

    /// 시험용: 열거가 끝날 때까지 틱을 돌린다(최대 10초).
    #[cfg(test)]
    fn scan_wait(&mut self) {
        let t0 = std::time::Instant::now();
        while self.scan.is_some() && t0.elapsed().as_secs() < 10 {
            if self.scan_pump() {
                self.rebuild_rows();
            } else {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    }

    /// 색인 모드 켬/끔(호스트 · 앱은 늘 켬 · 시험 기본 끔 = 워커 열거).
    pub(crate) fn set_index_mode(&mut self, on: bool) {
        self.index_mode = on;
    }

    /// 색인이 필요한가 — 색인 모드이고 필터 글이 있으면 그 글의 세대(호스트는 세대·파일 수·읽는 중이 바뀌면 다시 민다).
    pub(crate) fn index_wanted(&self) -> Option<u64> {
        (self.index_mode && self.name.is_some() && !self.filter_text.trim().is_empty())
            .then_some(self.filter_rev)
    }

    /// 필터 글이 바뀌어 색인을 새로 받아야 하는가(1회성).
    pub(crate) fn take_index_request(&mut self) -> bool {
        std::mem::take(&mut self.index_req)
    }

    /// ★ 호스트가 파일 색인을 민다(Ctrl+P와 같은 원천): `files`·`lower`(파일 이름 소문자 · 같은 길이) · `from` = 이번에 새로 볼 시작 번호
    /// (**증분** · 0 = 처음부터 = 일치 수 초기화 · 열거가 자라는 동안 새 파일만 판정 · 협업 bin45 "틱마다 전체를 다시 거름 = CPU 1코어") ·
    /// `scanning` = 아직 읽는 중 · `excluded` = 제외 폴더 규칙이 있다(안내). 일치 파일만 **조상 노드와 함께** 트리에 만들고 행을 다시 짠다 ·
    /// 상한 [`INDEX_HITS_MAX`](누적) · `budget_ms`를 넘기면 거기서 멈추고 **다음에 볼 번호**를 돌려준다(다 봤으면 `files.len()` · docs/135).
    pub(crate) fn apply_index(
        &mut self,
        files: &[PathBuf],
        lower: &[String],
        from: usize,
        scanning: bool,
        excluded: bool,
        budget_ms: u128,
    ) -> usize {
        self.index_scanning = scanning;
        self.index_excluded = excluded;
        if from == 0 {
            self.index_hits = 0;
            self.index_more = 0;
        }
        let needle = self.filter_text.trim().to_string();
        if needle.is_empty() {
            return files.len();
        }
        let t0 = Instant::now();
        // 빠른 길 = 옵션·구조 질의 없는 단순 포함(대소문자 무시) → 소문자 캐시 `contains`(할당 0) · 그 밖 = 노드 판정과 같은 술어.
        let simple = !self.filter.is_on(BtnKind::Word)
            && !self.filter.is_on(BtnKind::Regex)
            && !self.filter.is_on(BtnKind::PathMatch)
            && !self.filter.has_structured_query();
        let case = self.filter.is_on(BtnKind::Case);
        let needle_lower = needle.to_lowercase();
        let mut done = files.len();
        let mut touched: Vec<usize> = Vec::new(); // 자식이 늘어난 폴더 — 정렬은 끝에 폴더마다 한 번
        for (k, p) in files.iter().enumerate().skip(from) {
            if (k - from) % 64 == 63 && t0.elapsed().as_millis() >= budget_ms {
                done = k;
                break;
            }
            let hit = if simple {
                if case {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().contains(&needle))
                } else {
                    lower.get(k).is_some_and(|l| l.contains(&needle_lower))
                }
            } else {
                self.index_hit_full(p)
            };
            if !hit {
                continue;
            }
            self.index_hits += 1;
            if self.index_hits > INDEX_HITS_MAX {
                self.index_more += 1;
                continue;
            }
            self.ensure_node(p, &mut touched);
        }
        touched.sort_unstable();
        touched.dedup();
        for i in touched {
            self.sort_children(i);
        }
        self.index_left = done < files.len();
        self.filter
            .set_search_state(if scanning || self.index_left {
                crate::filterbar::SearchState::Running
            } else {
                crate::filterbar::SearchState::Done
            });
        let t_rows = Instant::now();
        self.rebuild_rows();
        if crate::search_panel::trace_search() {
            eprintln!(
                "[search] filter us={} rows_us={} files={} hits={} nodes={}",
                t0.elapsed().as_micros(),
                t_rows.elapsed().as_micros(),
                done - from.min(done),
                self.index_hits,
                self.nodes.len()
            );
        }
        done
    }

    /// 자식 순서 = 정식 열거와 같게(폴더 먼저 · 이름 대소문자 무시).
    fn sort_children(&mut self, i: usize) {
        let mut kids = std::mem::take(&mut self.nodes[i].children);
        kids.sort_by(|&a, &b| {
            self.nodes[b]
                .is_dir
                .cmp(&self.nodes[a].is_dir)
                .then_with(|| {
                    nexa_ctl::natural::cmp_names(&self.nodes[a].name, &self.nodes[b].name)
                })
        });
        self.nodes[i].children = kids;
    }

    /// 색인 파일 하나를 노드 판정과 **같은 술어**로(옵션·경로·구조 질의) — 노드를 만들기 전이라 사실을 경로에서 만든다.
    fn index_hit_full(&self, p: &Path) -> bool {
        let name = p
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rel = self.rel_path_of(p).unwrap_or_else(|| name.clone());
        let text = if self.filter.is_on(BtnKind::PathMatch) {
            rel.clone()
        } else {
            name
        };
        let size = self
            .filter
            .query_has("size")
            .then(|| std::fs::metadata(p).ok().map(|m| m.len()))
            .flatten();
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let fields = [("ext", ext), ("path", rel)];
        self.filter.matches_facts(&crate::filterbar::NodeFacts {
            text: &text,
            kind: Some("file"),
            size,
            fields: &fields,
        })
    }

    /// 루트 폴더 이름부터의 상대 경로(`root/a/b.sql`) — 경로만으로(노드 없이).
    fn rel_path_of(&self, p: &Path) -> Option<String> {
        let r = self
            .roots
            .iter()
            .copied()
            .find(|&r| p.starts_with(&self.nodes[r].path))?;
        let rel = p.strip_prefix(&self.nodes[r].path).ok()?;
        let rel = rel.to_string_lossy().replace('\\', "/");
        Some(if rel.is_empty() {
            self.nodes[r].name.clone()
        } else {
            format!("{}/{}", self.nodes[r].name, rel)
        })
    }

    /// 경로의 노드를 보장한다 — 루트에서 내려가며 없는 조상 폴더·파일 노드를 만든다(폴더는 `loaded = false` 그대로 = 펼치면 정식 열거가
    /// 자식을 다시 채운다). 돌려주는 값 = 그 노드.
    /// 자식이 늘어난 폴더는 `touched`에 넣는다 — 정렬은 호출자가 끝에 폴더마다 한 번(하나 넣을 때마다 형제 전체를 정렬하면 제곱).
    fn ensure_node(&mut self, p: &Path, touched: &mut Vec<usize>) -> Option<usize> {
        if let Some(&k) = self.path_index.get(p) {
            return Some(k);
        }
        let r = self
            .roots
            .iter()
            .copied()
            .find(|&r| p.starts_with(&self.nodes[r].path))?;
        let rel = p.strip_prefix(&self.nodes[r].path).ok()?;
        let comps: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let mut cur = r;
        let mut cur_path = self.nodes[r].path.clone();
        let n = comps.len();
        for (ci, name) in comps.into_iter().enumerate() {
            cur_path.push(&name);
            if let Some(&k) = self.path_index.get(&cur_path) {
                cur = k;
                continue;
            }
            let is_dir = ci + 1 < n;
            let k = self.nodes.len();
            let depth = self.nodes[cur].depth + 1;
            self.nodes.push(Node {
                path: cur_path.clone(),
                name,
                is_dir,
                depth,
                parent: Some(cur),
                children: Vec::new(),
                expanded: false,
                loaded: false,
                error: false,
            });
            self.path_index.insert(cur_path.clone(), k);
            self.nodes[cur].children.push(k);
            touched.push(cur);
            cur = k;
        }
        Some(cur)
    }

    /// 이름이 필터에 걸리는가 — 옵션(Aa·ab·(.*))은 부품이 본다(`needle`은 종전 호출자 호환용 · 안 쓴다).
    fn matches(&self, i: usize, _needle: &str) -> bool {
        let n = &self.nodes[i];
        let text = if self.filter.is_on(BtnKind::PathMatch) {
            // 경로까지 검색(기본 끔): 루트 폴더 이름부터의 상대 경로(`/` 구분)에 일반/정규식 매칭.
            self.rel_path(i)
        } else {
            n.name.clone()
        };
        // ★ 구조 질의(docs/98 · 사용자 09-30): `size>1M`(파일 크기 · 필요할 때만 metadata · 폴더 = 미상) · `type:file|folder` ·
        //   `ext:sql` · `path:...`.
        let size = (!n.is_dir && self.filter.query_has("size"))
            .then(|| std::fs::metadata(&n.path).ok().map(|m| m.len()))
            .flatten();
        let ext = n
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let fields = [("ext", ext), ("path", self.rel_path(i))];
        let facts = crate::filterbar::NodeFacts {
            text: &text,
            kind: Some(if n.is_dir { "folder" } else { "file" }),
            size,
            fields: &fields,
        };
        self.filter.matches_facts(&facts)
    }

    /// 루트 폴더 이름부터의 상대 경로(`root/a/b.sql`).
    fn rel_path(&self, i: usize) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let mut cur = Some(i);
        while let Some(n) = cur {
            parts.push(&self.nodes[n].name);
            cur = self.nodes[n].parent;
        }
        parts.reverse();
        parts.join("/")
    }

    /// 자체 시험: 필터 옵션 켜기/끄기(`project.filter:<flags>:<글>` · c/w/r/p).
    pub(crate) fn set_filter_opts(&mut self, case: bool, word: bool, regex: bool, path: bool) {
        self.filter.set_checked(BtnKind::Case, case);
        self.filter.set_checked(BtnKind::Word, word);
        self.filter.set_checked(BtnKind::Regex, regex);
        self.filter.set_checked(BtnKind::PathMatch, path);
        self.filter.refresh();
    }

    /// 일치하는 자손이 있는가(필터).
    fn has_match(&self, i: usize, needle: &str, memo: &mut Vec<Option<bool>>) -> bool {
        if let Some(v) = memo[i] {
            return v;
        }
        let mut v = self.matches(i, needle);
        if !v {
            for &c in &self.nodes[i].children {
                if self.has_match(c, needle, memo) {
                    v = true;
                    break;
                }
            }
        }
        memo[i] = Some(v);
        v
    }

    fn rebuild_rows(&mut self) {
        self.rows_gen = self.rows_gen.wrapping_add(1);
        self.caret = None;
        self.rows.clear();
        let needle = self.filter_text.trim().to_lowercase();
        if needle.is_empty() {
            let mut stack: Vec<usize> = self.roots.iter().rev().copied().collect();
            while let Some(i) = stack.pop() {
                self.rows.push(i);
                if self.nodes[i].expanded {
                    for &c in self.nodes[i].children.iter().rev() {
                        stack.push(c);
                    }
                }
            }
        } else {
            let mut memo = vec![None; self.nodes.len()];
            let mut stack: Vec<usize> = self.roots.iter().rev().copied().collect();
            while let Some(i) = stack.pop() {
                if !self.has_match(i, &needle, &mut memo) {
                    continue;
                }
                self.rows.push(i);
                for &c in self.nodes[i].children.iter().rev() {
                    stack.push(c);
                }
            }
        }
        if let Some(s) = self.sel {
            if s >= self.rows.len() {
                self.sel = None;
            }
        }
        self.clamp_scroll();
        // 활성 탭과 맞춘 선택 경로(`mark_path`)가 이제 보이면 그 행을 선택한다(사용자 선택이 없을 때만).
        if self.sel.is_none() {
            if let Some(p) = self.sel_path.clone() {
                self.sel = self.rows.iter().position(|&n| self.nodes[n].path == p);
            }
        }
    }

    fn clamp_scroll(&mut self) {
        let max = (self.content_h() - self.list_rect.h).max(0);
        self.scroll_y = self.scroll_y.clamp(0, max);
    }

    fn content_h(&self) -> i32 {
        let mut extra = if self.scan_capped { 1 } else { 0 };
        if self.index_mode && !self.filter_text.trim().is_empty() {
            extra += i32::from(self.index_scanning)
                + i32::from(self.index_more > 0)
                + i32::from(self.index_excluded);
        }
        (self.prefix_rows() as i32 + self.rows.len() as i32 + extra) * self.row_h
    }

    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        if !self.visible {
            return false;
        }
        self.now_hint = now_ms;
        let mut changed =
            self.filter.tick(now_ms) | self.bars.tick(now_ms) | self.typeahead.tick(now_ms);
        // ★ 플래시 페이드 구간 = 틱마다 다시 그린다(종전엔 빠져 있어 틱만 촘촘하고 그림은 안 바뀌었다 · 사용자 10-07 "유지만 길어진 듯") ·
        //   즉시 모드 = 유지가 끝난 순간 한 번(지우는 그리기).
        changed |= self.flash_animating() || self.flash_due_hide();
        // 필터 열거 워커의 결과 합치기(시간 예산 안 · 남은 것은 다음 틱).
        if self.scan_pump() {
            self.rebuild_rows();
            changed = true;
        }
        // 셸 아이콘 조회 결과가 도착했다(서비스 버전 변화) → 다시 그린다(파일 대화상자 `apply_icon_updates`와 같은 규칙).
        if self.icons_on {
            let svc = IconService::global();
            let v = svc.version();
            if v != self.icon_version {
                self.icon_version = v;
                changed = true;
            }
            // 조회가 다 끝난 뒤 유휴 5초 = 워커(COM 아파트먼트·셸 캐시 핸들) 회수 · 캐시(`icons`)는 남아 다시 그리는 데 조회 0.
            // 워커 스스로의 30초 회수보다 앞당긴다(패널이 열린 채 오래 머무는 동안 핸들 +80 · GDI +37을 들고 있지 않게).
            if svc.pending() == 0 {
                match self.icon_idle_since {
                    None => self.icon_idle_since = Some(now_ms),
                    Some(t) if t != u64::MAX && now_ms.saturating_sub(t) >= ICON_WORKER_IDLE_MS => {
                        svc.release_worker();
                        self.icon_idle_since = Some(u64::MAX); // 거둠 표식 — 다음 조회(`icon_for` Pending)가 `None`으로 되돌린다.
                    }
                    Some(_) => {}
                }
            }
        }
        changed
    }

    pub(crate) fn animating(&self) -> bool {
        self.visible
            && (self.filter.is_animating()
                || self.scan.is_some()
                || (self.index_left && self.index_wanted().is_some())
                || self.flash_animating())
    }

    /// 플래시가 **페이드 프레임**을 요구하는가 = 보이는 중 + 페이드 구간(유지 중·즉시 모드 = 거짓 → 호스트는 [`Self::flash_deadline`]에 한 번만 깬다).
    pub(crate) fn flash_animating(&self) -> bool {
        self.visible && self.flash_live && self.flash.fading(Instant::now())
    }

    /// 호스트가 다음에 깨어야 할 시각: 유지 중 = 페이드 시작(그때부터 프레임 틱) · 즉시 모드 = 유지 끝(한 번 깨어 지운다) · 페이드 중 = `None`(틱이 맡음).
    pub(crate) fn flash_deadline(&self) -> Option<Instant> {
        if !self.visible || !self.flash.active() {
            return None;
        }
        if self.flash_instant {
            return self.flash.deadline();
        }
        let start = self.flash.fade_start()?;
        (Instant::now() < start).then_some(start)
    }

    /// 즉시 모드에서 유지가 끝났는데 아직 그려져 있다 = 지우는 그리기가 한 번 필요하다.
    fn flash_due_hide(&self) -> bool {
        self.visible
            && self.flash_instant
            && self.flash.active()
            && self.flash.deadline().is_some_and(|t| Instant::now() >= t)
    }

    /// 자체 시험(기동 명령 `flash.dump:<파일>`): 모양·즉시 모드·상태 한 줄.
    pub(crate) fn flash_dump(&self) -> String {
        format!(
            "rounded={} instant={} background_active={} fading={} text={}",
            self.flash_rounded,
            self.flash_instant,
            self.flash.active(),
            self.flash.fading(Instant::now()),
            self.flash.text()
        )
    }

    /// 플래시 모양·즉시 모드(사용자 10-07): `shape` = rect | rounded | none · `instant` = 성능 향상 모드.
    pub(crate) fn set_flash_style(&mut self, shape: &str, instant: bool) {
        self.flash.set_background(shape != "none");
        self.flash_rounded = shape == "rounded";
        self.flash_instant = instant;
        self.flash.set_instant(instant);
    }

    /// 플래시가 보이는 중인가(호스트가 전용 글꼴 dc를 만들지 판단).
    pub(crate) fn flash_active(&self) -> bool {
        self.visible && self.flash.active()
    }

    /// ★ 플래시 그리기(호스트가 자체 글꼴 dc로 부른다 · 사용자 10-07): 자리 = 공용 `Flash` 규칙(필터 바 위 오른쪽 · 패널 이름 줄) ·
    /// 오른쪽 끝 = 패널 경계에서 **8px 안쪽**(사용자 10-07 "3px 안쪽" → 실기 뒤 "조금 더 왼쪽" = 8). 돌려주는 값은 `flash_live`에.
    pub(crate) fn paint_flash(&mut self, dc: &mut dyn DrawCtx, th: &Theme) {
        if !self.visible {
            self.flash_live = false;
            return;
        }
        let inset = (8.0 * self.scale).round() as i32;
        let b = self.bounds;
        let host = Rect::new(b.x, b.y, (b.w - inset).max(1), b.h);
        // 앵커(필터 바)를 3px 올려 넘긴다 = 상자가 3px 위로(사용자 10-07 "위로 3px").
        let lift = (3.0 * self.scale).round() as i32;
        let fb = self.filter.bounds();
        let anchor = Rect::new(fb.x, fb.y - lift, fb.w, fb.h);
        // 둥근 모서리 = 5(논리 px · 사용자 10-07) · 직사각형/없음 = 0.
        self.flash.set_radius(if self.flash_rounded {
            (5.0 * self.scale).round() as i32
        } else {
            0
        });
        // ★ 테두리 없이 배경만 · 색 = 머티리얼 스낵바 **역상 표면**(사용자 10-07 "촌스럽다 · 예쁘게"): 밝은 테마 = 진회색 상자 + 흰 글 ·
        //   어두운 테마 = 밝은 표면 + 진한 글(테마 바탕과 대비가 확실한 쪽).
        self.flash.set_border(false);
        self.flash.set_colors(Some(if th.is_dark {
            (nexa_ctl::Color(0x00E8_EAED), nexa_ctl::Color(0x0020_2124))
        } else {
            (nexa_ctl::Color(0x0032_3232), nexa_ctl::Color(0x00FF_FFFF))
        }));
        self.flash_live = self.flash.paint(dc, th, anchor, host);
    }

    /// ★ 상단 플래시(사용자 10-07): 파일 색인을 다시 읽거나 폴더 변경을 반영할 때 "동작 - 이유" 한 줄(정보 색 · 유지·페이드 = 설정).
    pub(crate) fn flash(&mut self, text: String, hold_ms: u64, fade_ms: u64) {
        self.flash
            .show(text, nexa_ctl::FlashTone::Info, hold_ms, fade_ms);
        self.flash_live = true;
    }

    fn row_at(&self, p: Point) -> Option<usize> {
        if !self.list_rect.contains(p) || self.row_h <= 0 {
            return None;
        }
        // 고정 머리글이 덮는 자리는 행이 아니다.
        if self.pinned_header().is_some_and(|(r, _)| r.contains(p)) {
            return None;
        }
        let i = ((p.y - self.list_rect.y + self.scroll_y) / self.row_h) as usize;
        // 앞부분 = 열린 파일 블록(따로 `open_rows`로 판정) + 폴더 머리글.
        let ob = self.prefix_rows();
        if i < ob {
            return None;
        }
        let i = i - ob;
        (i < self.rows.len()).then_some(i)
    }

    /// 행의 셰브론 x 범위.
    fn chevron_x(&self, node: usize) -> (i32, i32) {
        let px = |v: f32| (v * self.scale).round() as i32;
        let x0 = self.list_rect.x + px(PAD) + self.nodes[node].depth as i32 * px(INDENT);
        (x0, x0 + px(16.0))
    }

    fn activate_row(&mut self, r: usize, permanent: bool) {
        let Some(&n) = self.rows.get(r) else { return };
        if self.nodes[n].is_dir {
            self.toggle(n);
        } else {
            self.open = Some(OpenReq {
                // `.` 성분 제거(프로젝트 폴더 "."가 결합돼 `Downloads\\.\\x.jpg`로 보이던 관찰 · 같은 파일 탭 판정·안내 본문 경로 일관).
                path: clean_dots(&self.nodes[n].path),
                permanent,
            });
        }
    }

    fn ensure_visible(&mut self, r: usize) {
        let top = (self.prefix_rows() + r) as i32 * self.row_h;
        self.scroll_to_show(top);
    }

    /// 이벤트(마우스 = 패널 안 · 키 = 포커스일 때) — 다시 그려야 하면 `true`.
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        if !self.visible {
            return false;
        }
        let mut inv = Invalidations::default();
        if self.menu.is_open() {
            let outside = self.menu.is_outside_click(ev);
            let consumed = self.menu.on_event(ev) && !outside;
            if let Some(id) = self.menu.take_picked() {
                self.menu_pick(&id);
                return true;
            }
            if consumed {
                return true;
            }
            // 메뉴가 열려 있는 동안 마우스 이동은 메뉴 몫(뒤 목록 hover 0 · 10-01 · 탐색기와 같은 규칙).
            if matches!(ev, InputEvent::MouseMove { .. }) {
                return false;
            }
        }
        // ★ 필터 틀의 팝업(이력 드롭다운 · 편집 메뉴)이 떠 있으면 마우스는 틀이 먼저(목록 행 위에 겹쳐 그려짐 · 사용자 10-07 "클릭으로
        //   검색어가 안 들어감") · 바깥 누름은 닫고 아래로 통과(팝업 UX 규칙 · 객체 탐색기와 같은 규칙).
        // ★ 상자 팝업(편집 메뉴·이력)이 떠 있으면 키는 **그 상자(메뉴)가 먼저**(팝업 최상위 · 사용자 10-13 "모든 패널에서 다른 컨트롤이 먼저 수신").
        if self.name.is_some()
            && self.filter.popup_open()
            && matches!(ev, InputEvent::Key { .. } | InputEvent::Char { .. })
        {
            let fe = self.filter.on_event(ev, &mut inv);
            self.on_filter_event(fe);
            return true;
        }
        if self.name.is_some() && self.filter.popup_takes(ev) {
            let fe = self.filter.on_event(ev, &mut inv);
            self.on_filter_event(fe);
            if self.filter.popup_keeps(ev) {
                return true;
            }
        }
        // 열린 파일 rect = 지금 스크롤 기준(목록과 한 스크롤).
        self.relayout_open_rows();
        if self.name.is_some() {
            let (nx, ny, consumed) = self.bars.on_event(
                ev,
                self.list_rect,
                self.content_w.max(self.list_rect.w),
                self.content_h().max(self.list_rect.h),
                self.scroll_x,
                self.scroll_y,
                self.scale,
            );
            if ny != self.scroll_y || nx != self.scroll_x {
                self.scroll_y = ny;
                self.scroll_x = nx;
                return true;
            }
            if consumed {
                return true;
            }
        }
        match *ev {
            InputEvent::Key { key, .. } => {
                if self.filter.is_focused() {
                    // 필터에 포커스: 이력(드롭다운/Flat)이 먼저 · 끝에서 ↓/Tab = 폴더 목록 첫 행으로(사용자 09-23).
                    let fe = self.filter.on_event(ev, &mut inv);
                    self.on_filter_event(fe);
                    return true;
                }
                // ★ ↑/↓ = OPEN FILES + 트리를 한 목록으로(타입어헤드 활성이면 매치 안에서 순환 · 사용자 09-28).
                if matches!(key, CtlKey::Down | CtlKey::Up) {
                    return self.ta_step(key == CtlKey::Down);
                }
                if matches!(key, CtlKey::Escape) && self.typeahead.is_active() {
                    self.typeahead.clear();
                    return true;
                }
                if let Some(k) = self.open_sel {
                    // OPEN FILES 안: Enter/Space = 그 탭으로 · 그 밖 키는 트리 쪽 처리 없음.
                    if matches!(key, CtlKey::Enter | CtlKey::Space) {
                        if let Some(f) = self.open_files.get(k) {
                            self.command = Some(format!("editor.switch:{}", f.id));
                        }
                        return true;
                    }
                    return false;
                }
                if let Some(cur) = self.sel.or(self.caret) {
                    match key {
                        CtlKey::Right => {
                            if let Some(&node) = self.rows.get(cur) {
                                if self.nodes[node].is_dir && !self.nodes[node].expanded {
                                    self.expand(node);
                                    self.rebuild_rows();
                                }
                            }
                            return true;
                        }
                        CtlKey::Left => {
                            if let Some(&node) = self.rows.get(cur) {
                                if self.nodes[node].is_dir && self.nodes[node].expanded {
                                    self.nodes[node].expanded = false;
                                    self.rebuild_rows();
                                } else if let Some(p) = self.nodes[node].parent {
                                    if let Some(r) = self.rows.iter().position(|&x| x == p) {
                                        self.sel = Some(r);
                                        self.ensure_visible(r);
                                    }
                                }
                            }
                            return true;
                        }
                        CtlKey::Enter => {
                            self.activate_row(cur, true);
                            return true;
                        }
                        CtlKey::Space => {
                            self.activate_row(cur, false);
                            return true;
                        }
                        CtlKey::Up => {}
                        _ => {}
                    }
                }
            }
            InputEvent::Char { c, .. } if !self.filter.is_focused() => {
                if c == '\u{8}' {
                    if self.typeahead.is_active() {
                        if let Some(q) = self.typeahead.backspace(self.now_hint) {
                            let n = self.ta_len();
                            let from = self.ta_pos().unwrap_or(0);
                            if let Some(k) =
                                nexa_ctl::typeahead::find_prefix(n, from, &q.prefix, |k| {
                                    self.ta_label(k)
                                })
                            {
                                self.ta_select(k);
                            }
                        }
                        return true;
                    }
                    return false;
                }
                if c == '\t' || c == '\n' || c == '\r' {
                    return false;
                }
                return self.typeahead_char(c);
            }
            InputEvent::MouseDown { x, y, .. } => {
                let p = Point { x, y };
                self.open_sel = None;
                self.typeahead.clear();
                // 고정 머리글 위 클릭 = 아무것도 안 함(그 아래 가려진 행에 닿지 않게).
                if self.pinned_header().is_some_and(|(r, _)| r.contains(p)) {
                    return true;
                }
                // OPEN FILES 항목 클릭 = 그 탭으로(사용자 09-23) — 프로젝트가 없어도(빈 상태 분기보다 먼저).
                if let Some(k) = self.open_rows.iter().position(|r| r.contains(p)) {
                    if let Some(f) = self.open_files.get(k) {
                        // × = 그 탭 닫기(미저장이면 호스트가 묻는다) · 그 밖 = 그 탭으로.
                        let close = self.open_close_rect(self.open_rows[k]).contains(p);
                        self.command = Some(if close {
                            format!("editor.close:{}", f.id)
                        } else {
                            format!("editor.switch:{}", f.id)
                        });
                        return true;
                    }
                }
                if self.name.is_none() {
                    // 빈 상태: 링크 행만 반응.
                    if let Some((id, _)) = self.links.iter().find(|(_, r)| r.contains(p)) {
                        self.command = Some((*id).into());
                        return true;
                    }
                    return false;
                }
                // 헤더(프로젝트 이름) 클릭 = 프로젝트 전환(최근 목록 팔레트 · 사용자 09-22).
                if self.header_rect.contains(p) {
                    self.command = Some("project.switch".into());
                    return true;
                }
                let in_f = self.filter.bounds().contains(p);
                self.filter.set_focused(in_f);
                if let Some(r) = self.row_at(p) {
                    self.sel = Some(r);
                    let node = self.rows[r];
                    let (cx0, cx1) = self.chevron_x(node);
                    let now = Instant::now();
                    let dbl = matches!(self.last_click, Some((j, t0)) if j == r && now.duration_since(t0).as_millis() < self.dblclick_ms);
                    self.last_click = Some((r, now));
                    if self.nodes[node].is_dir {
                        let xs = x + self.scroll_x;
                        if dbl || (xs >= cx0 && xs < cx1) {
                            self.last_click = None;
                            self.toggle(node);
                        }
                    } else if dbl {
                        self.last_click = None;
                        self.activate_row(r, true);
                    } else {
                        self.activate_row(r, false);
                    }
                    return true;
                }
                // 빈 영역(행 아래) 클릭 = 선택 해제(사용자 09-22) — 활성 탭 동기 표시도 함께 지운다.
                if self.list_rect.contains(p) && !in_f && !self.filter.bounds().contains(p) {
                    // 배경은 지우고 테두리(캐럿)만 남긴다 — 키보드 이동의 기준점(사용자 09-23).
                    self.caret = self.sel.or(self.caret);
                    self.sel = None;
                    self.sel_path = None;
                    return true;
                }
            }
            InputEvent::RightDown { x, y } if self.name.is_some() => {
                let p = Point { x, y };
                if self.list_rect.contains(p) {
                    self.open_menu(p);
                    return true;
                }
            }
            InputEvent::MouseMove { x, y } => {
                let over_pin = self
                    .pinned_header()
                    .is_some_and(|(r, _)| r.contains(Point { x, y }));
                let oh = if over_pin {
                    None
                } else {
                    self.open_rows
                        .iter()
                        .position(|r| r.contains(Point { x, y }))
                };
                if oh != self.open_hover {
                    self.open_hover = oh;
                }
                let h = self.row_at(Point { x, y });
                match (h, self.hover) {
                    (Some(a), Some((b, _))) if a == b => {}
                    (Some(a), _) => self.hover = Some((a, Instant::now())),
                    (None, _) => self.hover = None,
                }
            }
            _ => {}
        }
        if self.name.is_some() {
            let evt = self.filter.on_event(ev, &mut inv);
            self.on_filter_event(evt);
        }
        true
    }

    /// 필터 틀의 결과 처리 — 부가 토글 = 설정을 뒤집는 명령(호스트가 `set_list_opts`로 되돌려 준다) · 글 변경 = 다시 거름 ·
    /// 이력 끝 ↓/Tab = 폴더 목록 첫 행으로 포커스(사용자 09-23).
    fn on_filter_event(&mut self, evt: FilterEvent) {
        match evt {
            FilterEvent::Side(BtnKind::Hidden) => {
                self.command = Some("project.toggle_hidden".into());
            }
            FilterEvent::Side(BtnKind::DotFiles) => {
                self.command = Some("project.toggle_dot".into());
            }
            FilterEvent::Changed => self.apply_filter(self.filter.display_text()),
            FilterEvent::LeaveDown => {
                if !self.rows.is_empty() {
                    self.filter.set_focused(false);
                    self.sel = Some(0);
                    self.ensure_visible(0);
                }
            }
            FilterEvent::Consumed | FilterEvent::None | FilterEvent::Side(_) => {}
        }
    }

    /// 필터 글이 바뀌었다(조합 중 글자 포함) — 열거·행 재구성.
    fn apply_filter(&mut self, text: String) {
        self.filter_text = text;
        self.filter_rev = self.filter_rev.wrapping_add(1);
        if !self.filter_text.trim().is_empty() {
            if self.index_mode {
                // ★ 색인 모드: 워커 열거 대신 호스트의 파일 색인을 받아 거른다(`apply_index` · 사용자 10-07 "Ctrl+P와 같은 원천 · 속도").
                self.scan = None;
                self.scan_capped = false;
                self.index_req = true;
            } else {
                self.scan_for_filter();
            }
        } else {
            self.scan = None; // 필터를 비우면 진행 중 열거도 취소
            self.scan_capped = false;
            self.index_more = 0;
            self.index_req = false;
            self.filter
                .set_search_state(crate::filterbar::SearchState::Idle);
        }
        self.sel = None;
        self.scroll_y = 0;
        self.scroll_x = 0;
        self.rebuild_rows();
    }

    /// IME 조합·확정 뒤 호스트가 부른다 — 조합 중 글자("기")까지 바로 거른다(확장 패널과 같은 규칙 · 사용자 09-23).
    pub(crate) fn query_changed(&mut self) {
        if self.name.is_none() || !self.filter.is_focused() {
            return;
        }
        self.filter.refresh();
        let now = self.filter.display_text();
        if now != self.filter_text {
            self.apply_filter(now);
        }
    }

    pub(crate) fn paint(&mut self, dc: &mut dyn DrawCtx, th: &Theme) {
        if !self.visible {
            return;
        }
        let s = self.scale;
        let px = |v: f32| (v * s).round() as i32;
        let b = self.bounds;
        let pad = px(PAD);
        dc.fill_rect(b, th.panel_bg);
        dc.fill_rect(Rect::new(b.right() - 1, b.y, 1, b.h), th.border);
        // 헤더.
        dc.select_font(FontSlot::Base, true);
        let hr = self.header_rect;
        let hy = dc.text_center_y(hr.y, hr.h);
        match &self.name {
            Some(n) => dc.text(hr.x + pad, hy, hr, n, th.text),
            None => dc.text(hr.x + pad, hy, hr, t(Msg::ProjNone), th.text_dim),
        }
        dc.select_font(FontSlot::Base, false);
        // 필터 틀(부품 · 프로젝트 없으면 흐린 자리 표시).
        self.filter.paint(dc, th, self.name.is_some());
        let lr = self.list_rect;
        let rh = self.row_h.max(1);
        self.links.clear();
        self.relayout_open_rows();
        // ── 열린 파일 블록(목록 앞부분 · 스크롤에 따라 위로 밀린다 · 목록 영역으로 클립 · 사용자 09-23/09-28).
        let base = self.open_block_rows() as i32 * rh;
        if base > 0 {
            let hr = Rect::new(lr.x, lr.y - self.scroll_y, lr.w, rh);
            self.paint_section_header(
                dc,
                th,
                hr,
                hr.intersection(&lr),
                t(Msg::ProjOpenFiles),
                false,
            );
            for (k, f) in self.open_files.iter().enumerate() {
                let Some(rr) = self.open_rows.get(k).copied().filter(|r| r.h > 0) else {
                    continue;
                };
                let clip = rr.intersection(&lr);
                if clip.h <= 0 {
                    continue;
                }
                let whole = clip == rr;
                if f.active {
                    dc.fill_rect(clip, th.sel_bg);
                } else if f.grouped && whole {
                    dc.stroke_round_rect(rr, 0, th.accent, 1.0);
                }
                // 키보드 선택(타입어헤드·↑/↓) = 테두리(캐럿 행과 같은 표시).
                if self.open_sel == Some(k) {
                    if whole {
                        dc.stroke_round_rect(rr, 0, th.accent, 1.0);
                    }
                    dc.fill_rect_alpha(clip, th.accent, 0.10);
                }
                let ty = dc.text_center_y(rr.y, rr.h);
                // 미저장 표시: 점 자리를 예약(머리글 글자와 같은 시작 x) · 점 색 = 탭 구분색(09-28).
                let dot_x = lr.x + pad;
                let dot_d = px(5.0);
                let dot_w = dot_d + px(6.0);
                if f.dirty && whole {
                    dc.fill_ellipse(
                        Rect::new(dot_x, rr.y + (rr.h - dot_d) / 2, dot_d, dot_d),
                        f.color.unwrap_or(th.text),
                    );
                }
                let cr = self.open_close_rect(rr);
                let tx = dot_x + dot_w;
                let tclip = Rect::new(tx, rr.y, (cr.x - tx).max(0), rr.h).intersection(&lr);
                dc.text(tx, ty, tclip, &f.title, th.text);
                // 머문 행 = × 닫기(오른쪽).
                if self.open_hover == Some(k) && whole {
                    let xw = dc.text_width("\u{00d7}");
                    dc.text(cr.x + (cr.w - xw) / 2, ty, cr, "\u{00d7}", th.text_dim);
                }
            }
        }
        if self.name.is_none() {
            // 빈 상태: 안내 두 줄 + 링크 행 둘(클릭 = 명령) — 열린 파일 블록 아래.
            let mut y = lr.y + base - self.scroll_y + px(6.0);
            dc.select_font(FontSlot::Status, false);
            for line in t(Msg::ProjEmptyHint).split('\n') {
                let ty = dc.text_center_y(y, rh);
                dc.text(
                    lr.x + pad,
                    ty,
                    Rect::new(lr.x, y, lr.w, rh),
                    line,
                    th.text_dim,
                );
                y += rh;
            }
            dc.select_font(FontSlot::Base, false);
            y += px(4.0);
            let mut rows: Vec<(&'static str, Msg)> = vec![
                ("project.new", Msg::MnProjectNew),
                ("project.open", Msg::MnProjectOpen),
            ];
            if self.has_recent {
                rows.push(("project.switch", Msg::MnProjectSwitch));
            }
            for (id, m) in rows {
                let rr = Rect::new(lr.x, y, lr.w, rh);
                let ty = dc.text_center_y(y, rh);
                dc.text(lr.x + pad, ty, rr, t(m), th.accent);
                self.links.push((id, rr));
                y += rh;
            }
            return;
        }
        // "프로젝트 폴더" 머리글(열린 파일 블록 다음 · 같은 모양 · 사용자 09-28).
        if self.tree_header_rows() > 0 {
            let hr = Rect::new(lr.x, lr.y + base - self.scroll_y, lr.w, rh);
            self.paint_section_header(dc, th, hr, hr.intersection(&lr), t(Msg::ProjFolders), false);
        }
        // 트리 행은 열린 파일 블록 + 폴더 머리글(`base`) 다음부터 — 같은 스크롤.
        let base = self.prefix_rows() as i32 * rh;
        let rel = (self.scroll_y - base).max(0);
        let first = (rel / rh) as usize;
        let mut y = lr.y + base - self.scroll_y + first as i32 * rh;
        let hover_row = self.hover.map(|(r, _)| r);
        // 셰브론·아이콘 = 글꼴 높이(객체 탐색기와 같은 규칙 · 사용자 09-22 "객체 탐색기와 동일하게").
        let cw = dc.text_height().max(10);
        let icon_sz = dc.text_height().max(12);
        // 내용 폭 = 가장 긴 행(셰브론 + 아이콘 + 이름 + 여백) — 행 집합이 바뀐 뒤 첫 그리기에서 한 번 잰다.
        if self.measured_gen != self.rows_gen {
            let lead = if self.icons_on {
                icon_sz + px(5.0)
            } else {
                px(2.0)
            };
            let mut w = 0;
            for &node in &self.rows {
                let (_, cx1) = self.chevron_x(node);
                let tw = dc.text_width(&self.nodes[node].name);
                w = w.max(cx1 - lr.x + lead + tw + pad);
            }
            self.content_w = w;
            self.measured_gen = self.rows_gen;
            let max_x = (self.content_w - lr.w).max(0);
            self.scroll_x = self.scroll_x.clamp(0, max_x);
        }
        let sx = self.scroll_x;
        for r in first..self.rows.len() {
            if y >= lr.bottom() {
                break;
            }
            let node = self.rows[r];
            let (is_dir, expanded, empty_loaded, error, name) = {
                let n = &self.nodes[node];
                (
                    n.is_dir,
                    n.expanded,
                    n.loaded && n.children.is_empty(),
                    n.error,
                    n.name.clone(),
                )
            };
            // ★ 행은 목록 영역으로 클립(스크롤로 반쯤 올라간 첫 행이 필터 상자를 덮던 결함 · 사용자 09-22).
            let row_rect = Rect::new(lr.x, y, lr.w, rh).intersection(&lr);
            if row_rect.is_empty() {
                y += rh;
                continue;
            }
            if self.sel == Some(r) {
                dc.fill_rect(row_rect, th.sel_bg);
            } else if hover_row == Some(r) {
                dc.fill_rect_alpha(row_rect, th.text, 0.06);
            }
            if self.sel.is_none() && self.caret == Some(r) {
                dc.stroke_round_rect(row_rect, 0, th.text_dim, 1.0);
            }
            let ty = dc.text_center_y(y, rh);
            let (cx0, cx1) = self.chevron_x(node);
            let (cx0, cx1) = (cx0 - sx, cx1 - sx);
            let mut tx = cx1;
            // 셰브론 — 객체 탐색기와 같은 부품(`draw_chevron_90_in` · 읽어서 빈 폴더는 안 그림 · 접힘 = 흐림 · 펼침/호버 = 본문색).
            if is_dir && !empty_loaded {
                let chev = Rect::new(cx0, y + (rh - cw) / 2, cw, cw);
                let color = if expanded || hover_row == Some(r) {
                    th.text
                } else {
                    th.text_dim
                };
                nexa_ctl::controls::draw_chevron_90_in(dc, chev, color, expanded, Some(row_rect));
            }
            // 파일/폴더 아이콘(설정 `project.icons` · 파일 대화상자와 같은 OS 셸 아이콘 · 없으면 자체 그림).
            if self.icons_on {
                let ext = if is_dir {
                    String::new()
                } else {
                    Path::new(&name)
                        .extension()
                        .map(|e| e.to_string_lossy().to_lowercase())
                        .unwrap_or_default()
                };
                let img = self.icon_for(is_dir, &ext);
                let dst = Rect::new(tx, y + (rh - icon_sz) / 2, icon_sz, icon_sz);
                dc.image_scaled(dst, &img, row_rect);
                tx += icon_sz + px(5.0);
            } else {
                tx += px(2.0);
            }
            let color = if error { th.danger } else { th.text };
            let clip = Rect::new(tx, y, (lr.right() - tx).max(0), rh).intersection(&lr);
            if !clip.is_empty() {
                dc.text(tx, ty, clip, &name, color);
            }
            y += rh;
        }
        // 안내 글은 위에서부터 한 줄씩(겹치지 않게 · 사용자 09-22): 행이 없으면 "일치 없음"/"폴더 없음" 먼저, 그 아래 상한 안내.
        // 🔧 행이 없을 때도 **열린 파일 블록·폴더 머리글 아래**부터(종전 `lr.y + 4` = 이력 선택 직후 결과가 비는 순간 "일치 없음/읽는 중"이
        //   열린 파일 글 위에 겹쳐 보였다 · 사용자 10-07). 이 안내는 상태 표시라 인라인이 맞다(플래시는 사라져 부적합).
        let mut my = if self.rows.is_empty() {
            (lr.y + base - self.scroll_y).max(lr.y) + px(4.0)
        } else {
            y
        };
        if self.rows.is_empty() {
            let msg = if self.filter_text.trim().is_empty() {
                t(Msg::ProjNoFolders)
            } else {
                t(Msg::ProjNoMatch)
            };
            let ty = dc.text_center_y(my, rh);
            dc.text(lr.x + pad, ty, lr, msg, th.text_dim);
            my += rh;
        }
        // 상태 줄들(작은 글꼴 · 위에서부터): 열거 중 → 상한 → 읽지 못한 폴더.
        let mut notes: Vec<(String, nexa_ctl::theme::Color)> = Vec::new();
        if let Some(sc) = &self.scan {
            notes.push((tf(Msg::ProjScanning, &[&sc.dirs.to_string()]), th.text_dim));
        }
        // 색인 모드 안내(10-07): 읽는 중 · 상한 밖 일치 · 제외 폴더.
        if self.index_mode && !self.filter_text.trim().is_empty() {
            if self.index_scanning {
                notes.push((t(Msg::ProjIndexScanning).to_string(), th.text_dim));
            }
            if self.index_more > 0 {
                notes.push((
                    tf(Msg::ProjIndexMore, &[&self.index_more.to_string()]),
                    th.text_dim,
                ));
            }
            if self.index_excluded {
                notes.push((t(Msg::ProjIndexExcluded).to_string(), th.text_dim));
            }
        }
        if self.scan_capped {
            notes.push((
                tf(Msg::ProjScanCapped, &[&self.scan_max.to_string()]),
                th.warn,
            ));
        }
        if self.scan_errors > 0 {
            notes.push((
                tf(Msg::ProjScanErrors, &[&self.scan_errors.to_string()]),
                th.warn,
            ));
        }
        if !notes.is_empty() {
            dc.select_font(FontSlot::Status, false);
            for (text, color) in &notes {
                if my >= lr.bottom() {
                    break;
                }
                let ty = dc.text_center_y(my, rh);
                dc.text(lr.x + pad, ty, Rect::new(lr.x, my, lr.w, rh), text, *color);
                my += rh;
            }
            dc.select_font(FontSlot::Base, false);
        }
        // ★ 고정 머리글(사용자 09-28 · 객체 탐색기와 같은 규칙) — 행·안내 글 위에 맨 나중에.
        if let Some((r, m)) = self.pinned_header() {
            self.paint_section_header(dc, th, r, r.intersection(&lr), t(m), true);
        }
        // ★ 상단 플래시는 호스트가 **자체 글꼴 dc**로 이 다음에 그린다(`paint_flash` · 사용자 10-07 "글꼴 설정").
        // 타입어헤드 HUD(입력 중 접두 · 패널 영역 기준 3×3 위치 · 객체 탐색기와 같은 부품).
        let ta_text = self.typeahead_text();
        if !ta_text.is_empty() {
            nexa_ctl::typeahead::paint_hud(dc, b, s, self.ta_cfg.pos, &ta_text, th);
        }
        self.bars.paint(
            dc,
            th,
            lr,
            self.content_w.max(lr.w),
            self.content_h().max(lr.h),
            self.scroll_x,
            self.scroll_y,
            s,
        );
    }

    /// 머문 행의 전체 경로 툴팁(팝업 층).
    pub(crate) fn paint_tooltip(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        if !self.visible {
            return;
        }
        if self.name.is_some() {
            self.filter.paint_popup(dc, th);
        }
        let Some((r, t0)) = self.hover else { return };
        if t0.elapsed().as_millis() < self.tooltip_ms {
            return;
        }
        let Some(&node) = self.rows.get(r) else {
            return;
        };
        let text = nexa_fs::path::display(&self.nodes[node].path);
        // 🔧 행 y = 목록 위 + (앞부분 행 = 열린 파일 블록 + 폴더 머리글 + 트리 행 번호) × 행 높이 − 스크롤 — `row_at`의 역산
        //   (종전엔 앞부분 행을 빼먹어 열린 파일이 있으면 그만큼 위에 찍혔다 · 사용자 10-07).
        let y = self.list_rect.y - self.scroll_y + (r + self.prefix_rows()) as i32 * self.row_h;
        // 앵커 = 행 사각형(공용 규칙이 "항목 위"로 · 종전 행 아래 점 앵커는 행을 덮었다 · 10-13).
        let anchor = Rect::new(
            self.list_rect.x + (8.0 * self.scale).round() as i32,
            y,
            0,
            self.row_h,
        );
        nexa_ctl::draw::draw_tooltip_in(dc, th, anchor, (0, self.clamp_w), &text, self.scale);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn fixture(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nsql-ppanel-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/one.sql"), "x").unwrap();
        std::fs::write(dir.join("a/b/two.sql"), "y").unwrap();
        std::fs::write(dir.join("top.txt"), "z").unwrap();
        dir
    }

    /// 이력 드롭다운(사용자 09-23): 필터 상자를 클릭하면 최근 검색어 목록이 열리고 · 마지막 항목에서 ↓ 한 번 더 = 폴더 목록 첫 행으로 포커스 ·
    /// Flat 모드면 클릭해도 안 열리고 치던 글에서 ↓ = 목록으로.
    #[test]
    fn filter_history_dropdown_opens_on_click_and_leaves_to_list() {
        let dir = fixture("hist");
        let mut p = ProjectPanel::new();
        p.set_visible(true);
        p.set_project(Some("t".into()), std::slice::from_ref(&dir), None);
        p.set_bounds(Rect::new(0, 0, 300, 600), 1.0);
        let mut hist = crate::search_history::SearchHistory::new(20);
        for e in ["one", "two"] {
            hist.push("filter.project", e);
        }
        let h = hist.shared();
        p.set_history(h.clone());
        let tb = p.filter.text_bounds();
        assert!(tb.w > 0 && tb.h > 0, "상자 배치 {tb:?}");
        let (x, y) = (tb.x + 10, tb.y + tb.h / 2);
        p.set_focused(true);
        let down = InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        };
        p.on_event(&down);
        p.on_event(&InputEvent::MouseUp { x, y });
        assert!(p.filter.is_focused(), "클릭 = 필터 포커스");
        assert!(p.filter.popup_open(), "클릭 = 드롭다운 열림");
        assert!(p.menu_open());
        let key = |k: CtlKey| InputEvent::Key {
            key: k,
            shift: false,
            primary: false,
        };
        // ↓ ×2 = 두 항목 · 한 번 더 = 닫고 목록 첫 행으로.
        p.on_event(&key(CtlKey::Down));
        p.on_event(&key(CtlKey::Down));
        assert!(p.filter.popup_open());
        p.on_event(&key(CtlKey::Down));
        assert!(!p.filter.popup_open(), "마지막에서 ↓ = 닫힘");
        assert!(!p.filter.is_focused(), "필터 포커스 해제");
        assert_eq!(p.sel, Some(0), "폴더 목록 첫 행");
        // Flat: 클릭해도 안 열림 · 치던 글(비어 있음)에서 ↓ = 목록으로.
        h.borrow_mut()
            .set_view(crate::search_history::HistoryView::Flat);
        p.on_event(&down);
        p.on_event(&InputEvent::MouseUp { x, y });
        assert!(p.filter.is_focused() && !p.filter.popup_open());
        p.on_event(&key(CtlKey::Up));
        assert_eq!(p.filter.text(), "two", "Flat ↑ = 최근");
        p.on_event(&key(CtlKey::Down));
        assert_eq!(p.filter.text(), "", "↓ = 치던 글 복귀");
        p.on_event(&key(CtlKey::Down));
        assert!(
            !p.filter.is_focused() && p.sel == Some(0),
            "한 번 더 ↓ = 목록"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn single_root_expands_and_filter_finds_deep_files() {
        let dir = fixture("t1");
        let mut p = ProjectPanel::new();
        p.set_project(Some("t".into()), std::slice::from_ref(&dir), None);
        // 루트 하나 = 자동 펼침 · 폴더 먼저.
        let names: Vec<&str> = p.rows.iter().map(|&n| p.nodes[n].name.as_str()).collect();
        assert_eq!(
            names,
            vec![dir.file_name().unwrap().to_str().unwrap(), "a", "top.txt"]
        );
        // 필터 = 깊이와 무관하게 찾고 조상만 보인다.
        p.filter.set_text("two");
        p.filter_text = "two".into();
        p.scan_for_filter();
        p.scan_wait(); // 워커 열거가 끝날 때까지(사용자 09-23 설계 변경)
        p.rebuild_rows();
        let names: Vec<&str> = p.rows.iter().map(|&n| p.nodes[n].name.as_str()).collect();
        assert_eq!(names[1..], ["a", "b", "two.sql"]);
        // 필터를 지우면 펼침 상태 그대로(a는 열거만 됐지 펼치지 않았다).
        p.filter.set_text("");
        p.filter_text.clear();
        p.rebuild_rows();
        assert_eq!(p.rows.len(), 3);
        // reveal = 조상을 펼치고 선택.
        assert!(p.reveal(&dir.join("a/b/two.sql")));
        let sel = p.sel.unwrap();
        assert_eq!(p.nodes[p.rows[sel]].name, "two.sql");
        assert!(!p.reveal(Path::new("/nowhere/x.sql")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_project_restores_last_selected_path() {
        let dir = fixture("t2");
        let mut p = ProjectPanel::new();
        let target = dir.join("a/b/two.sql");
        p.set_project(Some("t".into()), std::slice::from_ref(&dir), Some(&target));
        assert_eq!(p.selected_path().as_deref(), Some(target.as_path()));
        // 없는 경로 = 선택 없음(오류 없이).
        p.set_project(
            Some("t".into()),
            std::slice::from_ref(&dir),
            Some(Path::new("/nowhere/x.sql")),
        );
        assert!(p.selected_path().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 색인 모드(10-07): 워커 없이 호스트 색인으로 — 일치 파일의 조상만 노드 · 상한 밖은 안내 수 · 경로 토글은 노드 판정과 같은 술어.
    #[test]
    fn index_mode_builds_only_matching_ancestors() {
        let dir = fixture("index");
        let mut p = ProjectPanel::new();
        p.set_project(Some("t".into()), std::slice::from_ref(&dir), None);
        p.set_index_mode(true);
        p.set_filter_text("two");
        assert!(!p.scanning(), "색인 모드 = 워커 없음");
        assert!(p.take_index_request());
        let files = vec![
            dir.join("a/b/two.sql"),
            dir.join("one.sql"),
            dir.join("c/twofold.txt"),
        ];
        let lower: Vec<String> = files
            .iter()
            .map(|f| f.file_name().unwrap().to_string_lossy().to_lowercase())
            .collect();
        p.apply_index(&files, &lower, 0, false, true, u128::MAX);
        let names: Vec<&str> = p.rows.iter().map(|&n| p.nodes[n].name.as_str()).collect();
        // 루트 다음 = 일치 파일과 그 조상만(폴더 먼저 · 이름순) · `one.sql`은 없다 · 노드도 일치분만.
        assert_eq!(
            names[1..],
            ["a", "b", "two.sql", "c", "twofold.txt"],
            "{names:?}"
        );
        assert!(!p.nodes.iter().any(|n| n.name == "one.sql"));
        // 상한 밖 일치 수 안내.
        let many: Vec<PathBuf> = (0..INDEX_HITS_MAX + 5)
            .map(|i| dir.join(format!("m/two_{i}.sql")))
            .collect();
        let many_lower: Vec<String> = many
            .iter()
            .map(|f| f.file_name().unwrap().to_string_lossy().to_lowercase())
            .collect();
        p.apply_index(&many, &many_lower, 0, true, false, u128::MAX);
        assert_eq!(p.index_more, 5);
        assert!(p.index_scanning);
        // 증분: 뒤에 붙은 새 파일만 판정 · 일치 수는 이어 센다(상한 밖 +2).
        let mut grown = many.clone();
        grown.push(dir.join("m/two_extra_a.sql"));
        grown.push(dir.join("m/two_extra_b.sql"));
        let mut grown_lower = many_lower.clone();
        grown_lower.push("two_extra_a.sql".into());
        grown_lower.push("two_extra_b.sql".into());
        p.apply_index(&grown, &grown_lower, many.len(), false, false, u128::MAX);
        assert_eq!(p.index_more, 7);
        assert!(!p.index_scanning);
        // 시간 예산 0 = 64개씩 끊겨도 이어 부르면 한 번에 한 것과 같다(행 순서까지).
        let want: Vec<PathBuf> = p.rows.iter().map(|&n| p.nodes[n].path.clone()).collect();
        let mut q = ProjectPanel::new();
        q.set_project(Some("t".into()), std::slice::from_ref(&dir), None);
        q.set_index_mode(true);
        q.set_filter_text("two");
        let (mut at, mut calls) = (0, 0);
        while at < grown.len() {
            let next = q.apply_index(&grown, &grown_lower, at, false, false, 0);
            assert!(next > at, "한 번에 조금은 나아간다");
            at = next;
            calls += 1;
        }
        assert!(calls > 10, "{calls}");
        let got: Vec<PathBuf> = q
            .rows
            .iter()
            .map(|&n| q.nodes[n].path.clone())
            .filter(|p| !p.ends_with("two.sql") && !p.ends_with("twofold.txt"))
            .collect();
        let want: Vec<PathBuf> = want.into_iter().filter(|p| got.contains(p)).collect();
        assert_eq!(got, want);
        assert_eq!((q.index_hits, q.index_more), (INDEX_HITS_MAX + 7, 7));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_toggle_matches_relative_path_and_cap_only_when_pending() {
        let dir = fixture("path");
        let mut p = ProjectPanel::new();
        p.set_project(Some("t".into()), std::slice::from_ref(&dir), None);
        // 이름만: "a/b"는 어떤 이름에도 없다.
        p.set_filter_text("a/b");
        p.scan_wait();
        assert!(p.rows.is_empty());
        // 경로까지: root/a/b/two.sql 에 걸린다(조상 a·b가 함께 보인다).
        p.set_filter_opts(false, false, false, true);
        p.set_filter_text("a/b");
        p.scan_wait();
        let names: Vec<&str> = p.rows.iter().map(|&n| p.nodes[n].name.as_str()).collect();
        assert_eq!(names[1..], ["a", "b", "two.sql"]);
        // 정규식 + 경로.
        p.set_filter_opts(false, false, true, true);
        p.set_filter_text(r"^t\d*/a/b/.*\.sql$");
        p.scan_wait();
        assert!(
            p.rows.is_empty(),
            "루트 이름은 임시 폴더 이름이라 ^t로 시작하지 않는다"
        );
        p.set_filter_text(r"/a/b/.*\.sql$");
        p.scan_wait();
        assert_eq!(p.rows.len(), 4);
        // 상한: 트리가 상한을 넘겨도 열거할 폴더가 남지 않았으면 "멈춤"이 아니다.
        p.scan_max = 100;
        p.set_filter_opts(false, false, false, false);
        p.set_filter_text("two");
        p.scan_wait();
        assert!(!p.scan_capped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_cap_flags_only_when_folders_remain() {
        let dir = std::env::temp_dir().join(format!("nsql-ppanel-{}-cap", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in 0..30 {
            let sub = dir.join(format!("d{d:02}"));
            std::fs::create_dir_all(&sub).unwrap();
            for f in 0..5 {
                std::fs::write(sub.join(format!("f{f}.sql")), "x").unwrap();
            }
        }
        let mut p = ProjectPanel::new();
        p.set_project(Some("t".into()), std::slice::from_ref(&dir), None);
        p.scan_max = 100;
        p.set_filter_text("zzqq");
        assert!(p.scanning(), "워커 열거가 시작된다");
        p.scan_wait();
        assert!(p.scan_capped, "30개 폴더 중 일부는 못 열었다");
        assert!(p.rows.is_empty());
        // 상한을 넉넉히 → 전부 열거 → 멈춤 아님.
        p.scan_max = 100_000;
        p.set_filter_text("f3");
        p.scan_wait();
        assert!(!p.scan_capped);
        assert!(!p.rows.is_empty());
        assert_eq!(p.rows.len(), 1 + 30 * 2, "루트 + 폴더 30 + f3 30");
        // 다시 낮춰도 이미 다 열거했으면 멈춤이 아니다(사용자 09-22) — 열거할 폴더가 없어 워커도 뜨지 않는다.
        p.scan_max = 100;
        p.set_filter_text("f4");
        assert!(!p.scanning());
        assert!(!p.scan_capped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ★ 무제한(0) + 워커 열거: 큰 트리(200 폴더 · 1,000 파일)를 상한 없이 전부 열거 · 읽지 못한 폴더는 로그(경로 · 사유) ·
    /// 필터를 바꾸면 이전 열거는 취소되고 새 열거로(사용자 09-23 설계 변경).
    #[test]
    fn unlimited_worker_scan_lists_everything_and_logs_failures() {
        let dir = std::env::temp_dir().join(format!("nsql-ppanel-{}-big", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in 0..200 {
            let sub = dir.join(format!("g{}/d{d:03}", d % 10));
            std::fs::create_dir_all(&sub).unwrap();
            for f in 0..5 {
                std::fs::write(sub.join(format!("f{f}.sql")), "x").unwrap();
            }
        }
        let mut p = ProjectPanel::new();
        p.set_project(
            Some("t".into()),
            &[dir.clone(), dir.join("missing-root")],
            None,
        );
        p.set_list_opts(false, true, 0, 3);
        p.set_filter_text("f4");
        p.scan_wait();
        assert!(!p.scan_capped);
        // 루트 2 + g 10 + d 200 + f4 200 = 412 행(missing-root는 오류 노드로 행에 남지 않는다 — 일치 없음).
        assert_eq!(p.rows.len(), 1 + 10 + 200 + 200);
        assert_eq!(p.scan_errors, 1, "없는 루트 = 읽기 실패 1");
        let log = p.take_scan_log();
        assert_eq!(log.len(), 1);
        assert!(log[0].0.ends_with("missing-root"));
        assert!(p.take_scan_log().is_empty(), "거두면 비운다");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mark_path_selects_only_when_visible() {
        let dir = fixture("mark");
        let mut p = ProjectPanel::new();
        p.set_project(Some("t".into()), std::slice::from_ref(&dir), None);
        let target = dir.join("a/b/two.sql");
        p.mark_path(&target);
        // 접혀 있다 → 선택 없음 · 펼치지 않았다.
        assert!(p.sel.is_none());
        assert_eq!(p.rows.len(), 3);
        // 사용자가 a → b를 펼치면 그 행이 선택된 채 나타난다.
        let a = p.rows[1];
        p.toggle(a);
        let b = p.nodes[a]
            .children
            .iter()
            .copied()
            .find(|&c| p.nodes[c].is_dir)
            .unwrap();
        p.toggle(b);
        assert_eq!(p.selected_path().as_deref(), Some(target.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_state_has_links_and_no_rows() {
        let mut p = ProjectPanel::new();
        p.set_project(None, &[], None);
        assert!(!p.has_project());
        assert!(p.rows.is_empty());
        // 프로젝트 없는 상태에서 행 활성화는 아무것도 내지 않는다.
        p.activate_row(0, true);
        assert!(p.take_open().is_none());
    }
}

/// 경로의 `.` 성분만 걷는다(순수 · `..`·심링크는 손대지 않는다 — 디스크 조회 없음 · 10-13).
pub(crate) fn clean_dots(p: &std::path::Path) -> std::path::PathBuf {
    let out: std::path::PathBuf = p
        .components()
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .collect();
    // 루트가 글자 그대로 `.`이면 성분이 하나도 안 남아 빈 경로(= `read_dir("")` 실패)가 된다 → 원본 그대로(124차 리뷰).
    if out.as_os_str().is_empty() {
        p.to_path_buf()
    } else {
        out
    }
}

#[cfg(test)]
mod clean_dots_tests {
    use super::clean_dots;

    #[test]
    fn removes_only_curdir_components() {
        // OS 구분자로 조립(백슬래시 리터럴은 Unix·mac에서 한 이름이라 `.` 성분이 안 생긴다 — CI 38406037649 ubuntu/macos ✗).
        let p = std::path::Path::new("Users")
            .join("k")
            .join("Downloads")
            .join(".")
            .join("x.jpg");
        let want = std::path::Path::new("Users")
            .join("k")
            .join("Downloads")
            .join("x.jpg");
        assert_eq!(clean_dots(&p), want);
        let q = std::path::Path::new("a/./b/../c");
        assert_eq!(clean_dots(q), std::path::PathBuf::from("a/b/../c"));
    }
}
