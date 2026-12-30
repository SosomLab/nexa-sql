//! 편집기 탭(사용자 09-14) — nexa-ctl `TabBar`(dir2 이식 · U-2) + 탭마다 `TextBox` 버퍼.
//!
//! - 줄 수 = 설정 `tabs.rows`(**multi 기본** · single = ◀ ▶ 스크롤 + 드래그 이동).
//! - 툴팁 = 설정 `tabs.tooltip`(기본 켬) — 탭 위에 1초 머물면 카드(제목 · 문장 수 · 글자 수 · 접속). 내용은 호스트가 [`Editors::set_conn_desc`]로 준다.
//! - 세션 분리(`session.mode = per-editor`)는 T-54 — 지금은 모든 탭이 한 세션.

use crate::eol::Eol;
use crate::memstat::{Acc, Cat, MemSource};
use crate::syntax::SyntaxRegistry;
use nexa_ctl::controls::ctxmenu::{ContextMenu as CtxMenu, CtxItem};
use nexa_ctl::draw::{draw_tooltip_in_dir, DrawCtx};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::PreparedText;
use nexa_ctl::{
    Control, InputEvent, Invalidations, Key, SyntaxSpec, TabAction, TabBadge, TabBar, TextBox,
    WhitespaceStyle, Widget,
};
use nsql_i18n::{t, Msg};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

/// 탭 우클릭 메뉴 요청(호스트가 처리 · 09-17): 이름 바꾸기 · 닫기(왼쪽/오른쪽/전부) · 파일 위치 열기.
/// ★ 편집기 탭 유형(사용자 09-22) — 활성 상단 줄 색 · 우클릭 메뉴 구성/활성의 **기준 데이터**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabKind {
    /// 파일이 아닌 스크립트(이름만 · 미저장).
    Scratch = 0,
    /// 파일을 연 정식 탭.
    File = 1,
    /// 미리보기 탭(미리보기색 · 클릭마다 바뀜).
    Preview = 2,
}

/// 방금 닫힌 탭의 종류(사용자 10-07 "미리보기/확장 닫기 = 포커스 유지 · 편집기 닫기 = 이동") — 호스트가 닫힘 뒤 자동 선택된 탭의
/// 탐색기 동기 방식(`tabs.close_preview_focus` · `tabs.close_editor_focus`)을 고르는 기준.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClosedKind {
    /// 미리보기 탭 · 뷰 탭(확장 상세 · 정보 · 비교 등 본문 없는 탭).
    PreviewOrView,
    /// 정식 파일 탭 · 스크립트 탭.
    Editor,
}

/// 활성 탭을 닫은 뒤 다음 활성 index(순수 · 사용자 10-07): `from_hist` = 이동 기록의 최근 탭(닫힌 뒤 index · 설정이 켜져 있을 때만 `Some`) ·
/// 없으면 `prev`(이전 = 닫힌 자리 왼쪽 · 맨 왼쪽이면 0) / 다음(= 닫힌 자리 · 끝이면 마지막). `len` = 닫은 뒤 탭 수(≥ 1).
pub(crate) fn pick_after_close(
    closed: usize,
    len: usize,
    from_hist: Option<usize>,
    prev: bool,
) -> usize {
    let last = len.saturating_sub(1);
    if let Some(h) = from_hist {
        return h.min(last);
    }
    if prev {
        closed.saturating_sub(1).min(last)
    } else {
        closed.min(last)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TabMenuReq {
    Rename(usize),
    Close(usize),
    CloseLeft(usize),
    CloseRight(usize),
    CloseAll,
    Reveal(usize),
    /// 파일 이름(`name.ext`) · 전체 경로를 클립보드로(사용자 09-28).
    CopyName(usize),
    CopyPath(usize),
    /// 미리보기 탭을 정식 탭으로(탭 메뉴 · 미리보기 탭에서만 · 09-22).
    KeepOpen(usize),
    /// 프로젝트 탐색기에서 그 파일 보기(프로젝트 폴더 안 파일만 · 사용자 09-22).
    RevealProject(usize),
    /// 첫 실행 문장이 객체 DDL인 탭 → 그 객체를 객체 탐색기에서 보기(사용자 10-08 · `app/tabobj.rs`).
    RevealObject(usize),
}

/// ★ 편집기 묶음 조정값(T-66 · D-515 · 접속 창 `ConnTuning`과 같은 방식): 구현 상수를 한곳에 모아 비노출 설정 `editor.*`에서
/// 채운다(`main.rs::editor_tuning`). 기본값 = 종전 상수 그대로(값 불변 · 시험 `tuning_defaults_match_registry`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EditorTuning {
    /// 탭 툴팁 카드 지연(ms · 종전 `HOVER_MS`).
    pub tab_tip_ms: u128,
    /// 더러운 탭 2단 닫기의 유효 시간(ms · 종전 `CLOSE_CONFIRM` 3초 — 안내 문구의 "3초"와 짝).
    pub close_confirm_ms: u128,
    /// 섹션 헤더 재훑기 전 입력 멈춤 대기(ms · T-110 3-4 · 타이핑 중 전체 훑기 방지).
    pub sections_settle_ms: u128,
    /// 들여쓰기 감지가 보는 앞쪽 줄 수(큰 파일에서 전체를 훑지 않는다).
    pub detect_lines: usize,
    /// 탭 세션 표식 메뉴의 글 폭(논리 px).
    pub badge_menu_w: f32,
    /// 탭 우클릭 메뉴의 글 폭(논리 px).
    pub tab_menu_w: f32,
}

impl Default for EditorTuning {
    fn default() -> Self {
        EditorTuning {
            tab_tip_ms: 900,
            close_confirm_ms: 3000,
            sections_settle_ms: 400,
            detect_lines: 2000,
            badge_menu_w: 260.0,
            tab_menu_w: 200.0,
        }
    }
}

/// ★ T-325 2차: 방언 강조를 어느 탭에 적용할지(공유 세션 = 전용 탭 제외 전부 · 전용 세션 = 그 탭만).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SqlDialectScope {
    Shared { private_tabs: Vec<u64> },
    Only(Vec<u64>),
}

pub(crate) struct Editors {
    /// 조정값(T-66 · 비노출 설정 `editor.*`).
    tuning: EditorTuning,
    tabs: TabBar,
    /// 탭 우클릭 메뉴(결과 탭과 같은 부품 · 팝업 층에 그린다).
    menu: CtxMenu,
    menu_tab: Option<usize>,
    tab_menu_req: Option<TabMenuReq>,
    /// ★ 탭 제자리 이름 편집(T-160): (탭 id · 탭 위에 겹친 글 상자 · 시작할 때 본문 상자가 포커스였는가). 인덱스가 아니라
    /// **id** 로 묶는다 — 편집 중 탭이 닫히거나 옮겨져도 다른 탭의 이름을 바꾸지 않는다.
    rename: Option<(u64, TextBox, bool)>,
    /// 제자리 편집으로 이름이 바뀐 탭 id — 호스트가 가져가 뒷일(폴더 모드의 파일별 이름 기억)을 한다.
    renamed: Option<u64>,
    /// 프로젝트 루트 폴더(탭 메뉴 "프로젝트 탐색기에서 보기" 활성 판정 · 호스트가 `set_project_folders`로).
    project_folders: Vec<PathBuf>,
    /// 탭 유형별 활성 상단 줄 색([`TabKind`] 순서 · None = 테마 accent · 설정 `editor.tab_line_*` · 사용자 09-22).
    tab_line: [Option<nexa_ctl::Color>; 3],
    /// ★ 미저장 탭 이름 글자 색(사용자 09-28 · `editor.tab_unsaved_text`/`_color` · None = 미저장 줄 색).
    tab_unsaved_text: bool,
    /// ★ 확장 뷰 탭에 세션 표식을 그리나(설정 `extensions.tab_badge` · 기본 끔 = 제목만 · 사용자 10-07 "확장은 서버 연결이 필요 없다").
    view_tab_badge: bool,
    tab_unsaved_color: Option<nexa_ctl::Color>,
    /// ★ 전체 선택 뒤 화면 유지(설정 `editor.select_all_view` = keep · 기본 · 사용자 09-30).
    select_all_keep: bool,
    bufs: Vec<TextBox>,
    titles: Vec<String>,
    active: usize,
    counter: usize,
    /// 탭별 안정 id(닫혀도 재사용 없음) — 호스트가 결과 그리드를 탭과 짝지을 때 쓴다(사용자 09-16).
    ids: Vec<u64>,
    next_id: u64,
    bounds: Rect,
    scale: f32,
    /// 탭 줄과 본문 사이에 비워 둘 높이(물리 px) — 외부 변경 확인 띠 자리(docs/58).
    top_inset: i32,
    /// ★ 동시 편집(사용자 09-22): 나란히 보이는 탭 인덱스(2개 이상일 때만 · 비면 단일 모드). 각 칸은 완전히 독립한 편집기이고
    /// 미니맵만 끈다. 탭 바에서 Shift = 연속 · Ctrl(⌘) = 개별 · 수식키 없는 클릭 = 그 탭 단일 모드. 상한 `editor.split_max`.
    split: Vec<usize>,
    split_max: usize,
    /// ★ T-135: 칸을 놓는 방식(`editor.split_layout` · 기본 = 열).
    split_layout: SplitLayout,
    /// 본문 전체 영역(탭 줄·띠 아래) — 동시 편집 때 칸들의 합집합.
    body: Rect,
    /// ★ 본문 오른쪽 예약 폭(AI 분할 창 · 사용자 11-11 "탭 안쪽 우측") — 탭 줄은 전체 폭 · 본문만 그만큼 좁다.
    side_reserve: i32,
    /// **뷰 탭**(본문이 글 편집기가 아니라 호스트가 그리는 전용 뷰 — 확장 상세 등): 탭 id → 뷰 열쇠(예 `ext:<id>`).
    /// 탭 줄·전환·닫기는 보통 탭과 같고, 본문 그리기·입력만 호스트의 뷰가 맡는다.
    view_tabs: std::collections::HashMap<u64, String>,
    /// 적용하지 않은 변경이 있는 뷰 탭(테이블 구조 편집기 119 · 11-27) — 탭의 미저장 **점만** 켠다. 저장할 파일이 없으므로
    /// `is_unsaved`(저장 물음 · 종료 확인)에는 넣지 않는다.
    view_dirty: std::collections::HashSet<u64>,
    /// ★ T-167 B5(10-30 · 69 §4-2): 객체 소스 탭의 문서 열쇠(탭 id → `DocKey::Object`) — 북마크가 "어느 서버의 어느 객체"에 붙는지 ·
    ///   호스트가 소스 탭을 만들 때 넣고 탭이 닫히면 걷힌다(`reap_views`).
    doc_objects: std::collections::HashMap<u64, nsql_bookmarks::DocKey>,
    /// ★ 사용자가 이름을 바꾼 탭(id) — 저장해도 파일 이름으로 되돌리지 않는다 · 프로젝트/폴더 모드는 이 이름을 보존(사용자 09-28).
    custom_titles: std::collections::HashSet<u64>,
    /// **큰 파일 모드**(docs/59 §4 1단계): 탭 id → (단계 1·2, 사용자가 "기능 강제로 켜기"를 눌렀는가). 단계는 읽을 때·저장할 때 정한다.
    large: std::collections::HashMap<u64, (u8, bool)>,
    /// 단계 기준: [(바이트, 줄 수); L1, L2] — 둘 중 하나라도 넘으면 그 단계(설정 `file.large_*`).
    large_cfg: [(usize, usize); 2],
    /// 큰 파일 단계별 기능 제한(사용자 09-21 · 0 = 제한 안 함 · 1 = L1부터 · 2 = L2부터): (확장 효과, 구문 강조).
    /// 설정 `file.large_ext_level`(기본 L1) · `file.large_syntax_level`(기본 L2).
    large_feature_levels: (u8, u8),
    /// 읽기 전용 탭(큰 파일을 보기만 · 일부만 열기).
    read_only: std::collections::HashSet<u64>,
    /// **적재 중인 탭**(사용자 09-20): 큰 파일을 작업 스레드가 읽는 동안의 자리 탭 — 비어 있고 읽기 전용이며 경로가 없다
    /// (저장해도 원본을 덮지 않는다). 다 읽으면 [`Self::fill_loaded`]가 그 탭에 본문을 옮겨 넣는다. 다른 탭은 그대로 쓴다.
    loading: std::collections::HashSet<u64>,
    /// ★ **미리보기 탭**(Sublime 차용 · 사용자 09-22 · docs/67 §4): 프로젝트 탐색기에서 한 번 클릭한 파일이 들어오는 탭 —
    /// 한 개만 두고 다음 클릭은 그 탭의 본문을 **바꿔 넣는다**(앞 파일의 버퍼는 버린다) · 본문을 고치면 정식 탭으로 승격(표식 제거 ·
    /// 다음 클릭은 새 미리보기 탭). 표시 = 탭 색(줄·닫기 표시 · 제목 접두 없음 · 09-28). 닫히면 없는 것.
    preview: Option<u64>,
    line_numbers: bool,
    tooltip_on: bool,
    /// 툴팁의 "저장" 줄 캐시 = (탭 번호, 머무름 시작, (라벨, 글)) — hover당 파일 mtime을 한 번만 읽는다(10-07).
    tip_saved: std::cell::RefCell<Option<TipSaved>>,
    /// 미저장 탭의 "저장" 줄에 쓸 파일 = 프로젝트 파일(호스트가 넣는다 · 사용자 10-07).
    tip_saved_fallback: Option<PathBuf>,
    /// ★ 디스크에서 **삭제된** 파일의 탭(id) — 미저장으로 판정(닫을 때 묻는다) · 탭 줄·점 = 진빨강 · 저장/재등장 때 해제(사용자 10-07).
    deleted: std::collections::HashSet<u64>,
    /// (탭 index · 머문 시작) — 1초 뒤 카드.
    hover: Option<(usize, Instant)>,
    /// 툴팁 카드를 띄우려고 다시 그리기를 청한 hover(그 시작 시각) — 같은 hover에는 한 번만 청한다(T-578 C4).
    tip_shown_for: std::cell::Cell<Option<Instant>>,
    cursor: (i32, i32),
    conn_desc: String,
    /// 탭별 구문(기본 = 제목 확장자 · 사용자 변경 시 그 탭만).
    syntax: Vec<Rc<SyntaxSpec>>,
    registry: Rc<SyntaxRegistry>,
    /// ★ T-325 2차(11-04): 활성 세션의 방언(접속으로 확정) — "SQL" 구문은 이 방언의 예약어까지 칠한다(`SyntaxRegistry::sql_for`).
    sql_dialect: Option<nsql_core::Dialect>,
    rulers: Vec<usize>,
    /// 안내선 스타일·표시 · 동일 출현 외곽선(설정 · 새 탭에도 적용).
    rulers_show: bool,
    ruler_color: Option<nexa_ctl::theme::Color>,
    ruler_alpha: f32,
    occurrence_hl: bool,
    /// 동일 출현 바늘의 한도(글자 수 상한 · 여러 줄 선택 허용 · `editor.occurrence_max_chars` · `editor.highlight_selection`).
    occ_limits: (usize, bool),
    occ_style: nexa_ctl::OccurrenceStyle,
    /// 객체 링크 밑줄 스타일(정상, 미확인 · 설정 `objlink.line_*`/`bad_*` · 전 탭).
    link_style: (nexa_ctl::LinkStyle, nexa_ctl::LinkStyle),
    auto_indent: (nexa_ctl::AutoIndent, nexa_ctl::IndentRules),
    /// 첫 글자 앞 여백(설정 `editor.text_pad_left`).
    text_inset: i32,
    whitespace: WhitespaceStyle,
    /// 확장이 정한 괄호 옵션(Rainbow Pairs · 전 탭 공통 · 새 탭에도).
    bracket_opts: Option<nexa_ctl::BracketOpts>,
    /// 확장이 붙인 우클릭 메뉴 서브메뉴(전 탭 공통).
    menu_extras: Vec<nexa_ctl::controls::ctxmenu::CtxItem>,
    /// (탭 폭, 공백 들여쓰기) **기본값**(설정 `editor.tab_size`/`editor.indent_spaces`) — 새 탭의 시작값.
    indent: (u8, bool),
    /// 탭 정지점 방식(설정 `editor.tab_stops` · 09-16).
    tab_stops: bool,
    /// 보이지 않는 글자를 `<0xa0>` 꼴 코드로 그리는가(설정 `editor.invisible_codes` · 12-02).
    invisible_codes: bool,
    /// 휠 스크롤을 줄 경계에 맞추는가(설정 `editor.scroll` = row · 기본 pixel · 09-16).
    scroll_snap: bool,
    /// 미니맵(켬 · 폭 논리 px · T-97).
    minimap: (bool, i32),
    /// ★ 자동 줄 바꿈(사용자 11-10 · 설정 `editor.word_wrap`) — 모든 탭 공통 · 새 탭은 `make_box` · 큰 파일 탭은 `enforce_large`가 끈다.
    word_wrap: bool,
    /// ★ T-110 2-5(10-30): 좁은 창 자동 숨김 열 수(`editor.minimap_min_cols` · 0 = 규칙 없음) — 새 탭에도 같은 값.
    minimap_min_cols: usize,
    /// ★ T-110 3-2·3-3(10-31): 배율(0 = 자동 · 1~3) · 왼쪽 배치 — 새 탭에도 같은 값.
    minimap_layout: (u8, bool),
    /// ★ T-110 3-1(10-31): 자동 숨김(`editor.minimap_autohide`).
    minimap_autohide: bool,
    /// ★ T-78(11-05 · D-54): 선택 블록 투명도(1.0 = 불투명 · 새 탭은 `make_box`).
    sel_alpha: f32,
    /// ★ T-110 3-4(10-31): 섹션 헤더(`editor.minimap_sections`) · 탭별 마지막으로 훑은 본문 세대 · 바뀐 뒤 잠깐 멈춤을 기다리는 대기(탭 · 세대 · 시각).
    minimap_sections: bool,
    sections_rev: std::collections::HashMap<u64, u64>,
    sections_pending: Option<(u64, u64, std::time::Instant)>,
    /// ★ T-110 2-4(10-30): 저장 뒤 수정 줄을 미니맵에(`editor.minimap_dirty`).
    minimap_diff: bool,
    /// ★ T-110 2-3(10-30): git 변경 줄을 미니맵에(`editor.minimap_git` · HEAD 본문 = 둘째 기준선).
    minimap_git: bool,
    /// ★ git 변경 줄을 거터 띠에(`editor.git_gutter` · C-1 · 11-06).
    git_gutter: bool,
    /// ★ 줄 간격(설정 `editor.line_height_mode`/`editor.line_height` + 글꼴 px · 전 탭 + 새 탭 · 134차 · docs/118).
    line_spacing: (nexa_ctl::LineSpacing, f32),
    minimap_box: (Option<nexa_ctl::theme::Color>, Option<f32>, bool),
    /// 미니맵 동작(뷰포트 hover만 · 클릭 = 글로 · 찾기 띠).
    minimap_opts: (bool, bool, bool),
    /// 실행 중인 탭 id들(탭 제목 앞 ▶ · T-108) — 세션이 여럿이면 동시에 여러 탭이 실행 중일 수 있다(docs/52).
    running: Vec<u64>,
    /// 탭 바 [+]로 새 탭이 생겼다(호스트가 거둔다).
    new_tab_created: bool,
    /// 탭 본체 더블클릭 감지(미리보기 탭 승격 · 사용자 09-22): (탭 index · 첫 클릭 시각) · 시간 = `ui.dblclick_ms`.
    last_tab_click: Option<(usize, Instant)>,
    dblclick_ms: u128,
    /// 뒤에서 끝난 실행의 표시(docs/52 D-104): 탭 id → 성공 여부 — 제목 앞 ✓/✗ · 그 탭을 보거나 다시 실행하면 지운다.
    done_marks: HashMap<u64, bool>,
    /// 탭별 세션 표식(docs/52 §7): 탭 id → (표식, 접속 설명). 없는 탭 = 공유 세션(표식 없음 · 설명은 `conn_desc`).
    sess_info: HashMap<u64, (TabBadge, String)>,
    /// 표식 클릭/우클릭(1회성) — 호스트가 그 탭의 세션 메뉴를 만든다.
    badge_req: Option<usize>,
    /// 열린 메뉴가 표식 메뉴인가(고른 id를 호스트에 그대로 넘긴다).
    menu_is_badge: bool,
    badge_pick: Option<(u64, String)>,
    /// 줄 변경 표시(설정 `editor.diff_marks` · 향상 모드 off).
    diff_marks: bool,
    /// 되돌리기 깊이 상한(`editor.undo_max`).
    undo_max: usize,
    /// 되돌리기 바이트 예산(탭마다 · 설정 `editor.undo_budget_mb`).
    undo_budget: usize,
    /// 쉬었다 치면 새 묶음(ms · `editor.undo_group_ms`) · 거대 편집 확인 기준(바이트 · `editor.undo_giant_mb`).
    undo_group_ms: u64,
    undo_giant: usize,
    /// 다중 선택 구간 수 상한(`editor.max_occurrences` · docs/72 §2 · 0 = 없음).
    max_regions: usize,
    /// 탭별 미커밋 문장 수·오래됨(수동 커밋 · DR-30 T-77) — 제목 뒤 `●n`(오래되면 `⚠n`).
    tx_badges: HashMap<u64, (usize, bool)>,
    /// 배지 모양(설정 `tx.badge`: count · dot · off).
    tx_badge_mode: String,
    /// 미커밋 탭의 닫기 요청(탭 바 ×) — 호스트가 확인 뒤 처리.
    tx_close_req: Option<usize>,
    /// 저장하지 않은 탭을 닫으려 한다 — 호스트가 묻는다(저장하고 닫기 · 저장하지 않고 닫기 · 취소 · 사용자 09-21).
    save_close_req: Option<usize>,
    /// 다음 `close_tab` 한 번은 저장 여부를 묻지 않는다(호스트가 이미 물었다).
    close_forced: bool,
    /// 방금 실제로 닫힌 탭의 종류(1회성 · 호스트 `take_closed_kind`).
    closed_kind: Option<ClosedKind>,
    /// ★ 탭 이동 기록(사용자 10-07 · **메모리만** · 프로젝트 파일에 안 남김): 활성이 된 순서(뒤 = 최근) · `hist_max`까지 · 닫힌 탭은 지운다.
    hist: std::collections::VecDeque<u64>,
    hist_on: bool,
    hist_max: usize,
    /// 닫힘 뒤 선택에 기록을 쓰는가(`tabs.close_use_history`) · 기록이 없을 때(또는 안 쓸 때) 이전(true)/다음(false)(`tabs.close_select`).
    hist_close: bool,
    close_prev: bool,
    /// 탭별 들여쓰기 재정의(`None` = 기본값 따름) — 상태줄 팝업은 **그 탭만** 바꾼다(Sublime 관례 · 사용자 09-15).
    indents: Vec<Option<(u8, bool)>>,
    /// ★ T-69 문법 층(10-30 · 67 §8-3): `Packages/<pkg>/<Syntax>.nexa-settings`의 들여쓰기(구문 이름 소문자 → (탭 폭, 공백) 각각 있을 때만).
    syntax_defaults: std::collections::BTreeMap<String, (Option<u8>, Option<bool>)>,
    /// ★ T-39b 프로젝트 `[문법]` 층 — 문법 층 위 · 탭 재정의(`indents`) 아래.
    syntax_indent: std::collections::BTreeMap<String, (Option<u8>, Option<bool>)>,
    /// ★ T-69 잔여(10-30 · `editor.detect_indent`): 파일을 열 때 버퍼에서 감지해 그 탭 계층에 넣는다(디스크 설정은 그대로).
    detect_indent: bool,
    /// 탭별 파일 경로(T-74 · `None` = 제목 없는 새 스크립트).
    paths: Vec<Option<PathBuf>>,
    /// 마지막으로 열거나 저장한 본문(더러움 판정 근거 · 새 탭 = 빈 문자열).
    saved: Vec<String>,
    /// 탭 id → (본문 세대, 저장본과 다른가) — `is_dirty` 캐시.
    dirty_cache: std::cell::RefCell<HashMap<u64, (u64, bool)>>,
    /// 탭별 줄끝이 CRLF였나(저장 때 원래대로 되돌린다 · 새 탭 = OS 기본).
    eol: Vec<Eol>,
    /// 마지막 열기/저장 시점의 줄끝(줄끝만 바꿔도 더러움 표시 · 09-16).
    saved_eol: Vec<Eol>,
    /// 새 탭의 줄끝 기본(설정 `file.eol_new` · docs/38).
    default_eol: Eol,
    /// 탭별 인코딩(`utf8|utf8bom|utf16le|utf16be` · 열 때 감지/선택 · 저장 기본값).
    encs: Vec<String>,
    /// 탭 바에 마지막으로 보낸 표시 제목(더러움 `*` 포함) — 바뀔 때만 다시 보낸다.
    shown_titles: Vec<String>,
    /// 마지막으로 탭바에 올린 미저장 점(●) 상태 — `refresh_dirty`가 제목과 함께 비교(사용자 10-16 "글을 넣는 순간 점이 보여야" · 종전엔
    /// 제목 글자만 비교해 점 변화는 포커스가 움직여 `sync_tabs`가 불릴 때까지 반영되지 않았다 · 경로 없는 탭 = 늘 ●라 드러나지 않던 결함).
    shown_dirty: Vec<bool>,
    /// 탭 제목·구성 세대(`sync_tabs`마다 +1) — 탭 이름을 **id로 조회해 표시하는 쪽**(북마크 패널)이 바뀐 때만 다시 만들도록.
    titles_rev: u64,
    /// ★ 탭 메뉴 "객체 탐색기에서 보기"(탭 id → (라벨, 활성)) — 호스트가 판정해 넣는다(`App::tab_obj_tick` · 사용자 10-08).
    tab_obj: HashMap<u64, (String, bool)>,
    /// 더러운 탭 닫기 2단(같은 탭을 3초 안에 다시 닫으면 버림).
    pending_close: Option<(usize, Instant)>,
    /// 호스트 상태줄에 전할 1회성 안내.
    notice: Option<Msg>,
}

/// ▾ 탭 목록 메뉴 항목 id 접두(뒤 = 탭의 안정 id · T-96).
const TAB_LIST_PREFIX: &str = "tablist:";

/// ▾ 탭 목록의 항목(순수) — 탭 순서 그대로 · 지금 탭에 ✓ · 수정된 탭은 제목 뒤 ` *`.
fn tab_list_items<'a>(
    tabs: impl Iterator<Item = (u64, &'a str, bool)>,
    active: Option<u64>,
) -> Vec<CtxItem> {
    tabs.map(|(id, title, dirty)| {
        let label = if dirty {
            format!("{title} *")
        } else {
            title.to_string()
        };
        CtxItem::item(format!("{TAB_LIST_PREFIX}{id}"), label).with_mark(active == Some(id))
    })
    .collect()
}

impl Editors {
    pub(crate) fn new(
        line_numbers: bool,
        multiline: bool,
        tooltip_on: bool,
        registry: Rc<SyntaxRegistry>,
    ) -> Self {
        let mut tabs = TabBar::new();
        tabs.set_multiline(multiline);
        tabs.set_show_new(true);
        // T-96: 한 줄 탭 바(`tabs.rows=single`)가 넘칠 때만 오른쪽 끝에 ▾ 탭 목록(여러 줄이면 넘침이 없어 안 보인다).
        tabs.set_list_button(true);
        let syntax_defaults_init = registry.indent_defaults();
        let mut e = Editors {
            tabs,
            menu: CtxMenu::new(),
            menu_tab: None,
            tab_menu_req: None,
            rename: None,
            renamed: None,
            project_folders: Vec::new(),
            tab_line: [None; 3],
            tab_unsaved_text: true,
            view_tab_badge: false,
            tab_unsaved_color: None,
            select_all_keep: true,
            bufs: Vec::new(),
            titles: Vec::new(),
            active: 0,
            counter: 0,
            bounds: Rect::new(0, 0, 0, 0),
            scale: 1.0,
            top_inset: 0,
            split: Vec::new(),
            split_max: 3,
            split_layout: SplitLayout::Columns,
            body: Rect::new(0, 0, 0, 0),
            side_reserve: 0,
            view_tabs: std::collections::HashMap::new(),
            view_dirty: std::collections::HashSet::new(),
            doc_objects: std::collections::HashMap::new(),
            custom_titles: std::collections::HashSet::new(),
            large: std::collections::HashMap::new(),
            large_cfg: [(5 << 20, 100_000), (20 << 20, 300_000)],
            large_feature_levels: (1, 2),
            read_only: std::collections::HashSet::new(),
            loading: std::collections::HashSet::new(),
            preview: None,
            line_numbers,
            tooltip_on,
            tip_saved: std::cell::RefCell::new(None),
            tip_saved_fallback: None,
            deleted: std::collections::HashSet::new(),
            hover: None,
            tip_shown_for: std::cell::Cell::new(None),
            cursor: (0, 0),
            conn_desc: String::new(),
            syntax: Vec::new(),
            registry,
            sql_dialect: None,
            rulers: Vec::new(),
            rulers_show: true,
            ruler_color: None,
            ruler_alpha: 0.25,
            occurrence_hl: true,
            occ_limits: (500, true),
            occ_style: nexa_ctl::OccurrenceStyle::default(),
            link_style: (
                nexa_ctl::LinkStyle::default(),
                nexa_ctl::LinkStyle::default(),
            ),
            auto_indent: (
                nexa_ctl::AutoIndent::default(),
                nexa_ctl::IndentRules::sql(),
            ),
            text_inset: 3,
            whitespace: WhitespaceStyle::default(),
            bracket_opts: None,
            menu_extras: Vec::new(),
            indent: (4, true),
            indents: Vec::new(),
            syntax_defaults: syntax_defaults_init,
            syntax_indent: std::collections::BTreeMap::new(),
            detect_indent: true,
            paths: Vec::new(),
            saved: Vec::new(),
            dirty_cache: std::cell::RefCell::new(HashMap::new()),
            eol: Vec::new(),
            saved_eol: Vec::new(),
            default_eol: Eol::os(),
            ids: Vec::new(),
            next_id: 1,
            tab_stops: true,
            invisible_codes: true,
            scroll_snap: false,
            minimap: (false, 160),
            word_wrap: false,
            minimap_min_cols: 0,
            minimap_layout: (2, false),
            minimap_autohide: false,
            sel_alpha: 1.0,
            minimap_sections: false,
            sections_rev: std::collections::HashMap::new(),
            sections_pending: None,
            minimap_diff: false,
            minimap_git: false,
            git_gutter: false,
            line_spacing: (nexa_ctl::LineSpacing::Auto, 0.0),
            minimap_box: (None, None, false),
            minimap_opts: (false, false, true),
            running: Vec::new(),
            done_marks: HashMap::new(),
            new_tab_created: false,
            last_tab_click: None,
            dblclick_ms: 400,
            tuning: EditorTuning::default(),
            sess_info: HashMap::new(),
            badge_req: None,
            menu_is_badge: false,
            badge_pick: None,
            diff_marks: true,
            undo_max: 1000,
            undo_budget: 64 << 20,
            undo_group_ms: 1500,
            undo_giant: 32 << 20,
            max_regions: 0,
            tx_badges: HashMap::new(),
            tx_badge_mode: "count".into(),
            tx_close_req: None,
            save_close_req: None,
            close_forced: false,
            closed_kind: None,
            hist: std::collections::VecDeque::new(),
            hist_on: true,
            hist_max: 20,
            hist_close: true,
            close_prev: false,
            encs: Vec::new(),
            shown_titles: Vec::new(),
            shown_dirty: Vec::new(),
            titles_rev: 0,
            tab_obj: HashMap::new(),
            pending_close: None,
            notice: None,
        };
        e.new_tab(None);
        e
    }

    /// 파일 이름(확장자)에 맞는 구문 스펙(SQL Preview 창 등 편집기 밖의 상자용).
    pub(crate) fn syntax_for_title(&self, title: &str) -> Rc<SyntaxSpec> {
        self.dialect_spec(self.registry.for_title(title))
    }

    /// "SQL" 구문이고 방언을 알면 방언 스펙으로(그 밖은 그대로).
    fn dialect_spec(&self, s: Rc<SyntaxSpec>) -> Rc<SyntaxSpec> {
        match self.sql_dialect {
            Some(d) if s.name == "SQL" => self.registry.sql_for(d),
            _ => s,
        }
    }

    /// ★ T-325 2차: 접속으로 방언이 확정됐다 — "SQL" 구문 탭의 강조기를 그 방언 스펙으로 바꾼다(강조가 꺼진 큰 파일 탭은 건드리지 않음).
    ///   `Shared` = 공유 세션(전용 세션이 소유한 탭은 제외 · 새 탭·`Set Syntax` 기본도 이 방언 · 같은 방언이면 비용 0) ·
    ///   `Only` = 전용 세션(`CONNECT` 탭)의 그 탭만(기본 방언은 건드리지 않음 · 52 DR-34 세션 = 통제의 단위).
    pub(crate) fn apply_sql_dialect(
        &mut self,
        dialect: nsql_core::Dialect,
        scope: SqlDialectScope,
    ) {
        let only: Option<Vec<u64>> = match &scope {
            SqlDialectScope::Shared { .. } => {
                if self.sql_dialect == Some(dialect) {
                    return;
                }
                self.sql_dialect = Some(dialect);
                None
            }
            SqlDialectScope::Only(ids) => Some(ids.clone()),
        };
        let skip: Vec<u64> = match &scope {
            SqlDialectScope::Shared { private_tabs } => private_tabs.clone(),
            SqlDialectScope::Only(_) => Vec::new(),
        };
        let spec = self.registry.sql_for(dialect);
        for i in 0..self.syntax.len() {
            let id = self.tab_id(i);
            let wanted = match &only {
                Some(ids) => ids.contains(&id),
                None => !skip.contains(&id),
            };
            if !wanted || self.syntax[i].name != "SQL" {
                continue;
            }
            self.syntax[i] = spec.clone();
            if let Some(b) = self.bufs.get_mut(i) {
                if b.highlighter().is_some() {
                    b.set_highlighter(Some(spec.clone()));
                }
            }
        }
    }

    /// ★ 미리보기용 편집 상자(SQL Preview · 사용자 09-25 "편집기 탭과 동일하게 · 미니맵·북마크 등은 제외"): 편집기 탭과 같은 설정
    /// (글꼴 크기는 호스트가 편집기 글꼴로 그린다) · 미니맵·거터 표식·우클릭 부가 항목만 끈다.
    pub(crate) fn preview_box(&self, text: &str, syntax: &Rc<SyntaxSpec>) -> TextBox {
        let mut tb = self.make_box(text, syntax);
        tb.set_minimap(false);
        tb.set_gutter_marks(false);
        tb.set_menu_extras(Vec::new());
        tb.set_popup_deferred(false);
        tb
    }

    fn make_box(&self, text: &str, syntax: &Rc<SyntaxSpec>) -> TextBox {
        // 기본 편집기 placeholder 없음(사용자 09-22).
        let mut tb = TextBox::new("").with_multiline().with_text(text);
        // 포커스가 다른 입력기(AI 작성 상자 등)에 있으면 고정 빔만(깜빡임은 실제 포커스만 · 사용자 11-11).
        tb.set_idle_caret(true);
        // 우클릭 편집 메뉴는 본문 패스가 아니라 팝업 층에서(`paint_popups` · 토스트 위 · UI 글꼴 · 사용자 09-22).
        tb.set_popup_deferred(true);
        tb.set_select_all_keep_view(self.select_all_keep);
        tb.set_line_numbers(self.line_numbers);
        // Golden식 표시 띠(줄번호 오른쪽 4px · 색 막대 자리) + 첫 글자 앞 2px(사용자 09-16).
        tb.set_gutter_marks(true);
        tb.set_scale(self.scale);
        tb.set_highlighter(Some(syntax.clone()));
        tb.set_rulers(self.rulers.clone());
        tb.set_rulers_visible(self.rulers_show);
        tb.set_ruler_style(self.ruler_color, self.ruler_alpha);
        tb.set_occurrence_highlight(self.occurrence_hl);
        tb.set_occurrence_limits(self.occ_limits.0, self.occ_limits.1);
        tb.set_occurrence_style(self.occ_style);
        tb.set_link_styles(self.link_style.0, self.link_style.1);
        tb.set_auto_indent(self.auto_indent.0, self.auto_indent.1.clone());
        tb.set_text_inset(self.text_inset);
        tb.set_whitespace(self.whitespace);
        if let Some(b) = &self.bracket_opts {
            tb.set_bracket_opts(b.clone());
        }
        tb.set_menu_extras(self.menu_extras.clone());
        let (ts, sp) = self.indent_for_syntax(&syntax.name);
        tb.set_indent(ts, sp);
        tb.set_tab_stops(self.tab_stops);
        tb.set_invisible_codes(self.invisible_codes);
        tb.set_scroll_snap(self.scroll_snap);
        tb.set_minimap(self.minimap.0);
        tb.set_minimap_width(self.minimap.1);
        tb.set_wrap(self.word_wrap);
        tb.set_minimap_min_cols(self.minimap_min_cols);
        tb.set_minimap_scale(self.minimap_layout.0);
        tb.set_minimap_left(self.minimap_layout.1);
        tb.set_minimap_autohide(self.minimap_autohide);
        tb.set_selection_alpha(self.sel_alpha);
        tb.set_minimap_diff(self.minimap_diff);
        tb.set_minimap_git(self.minimap_git);
        tb.set_git_gutter(self.git_gutter);
        tb.set_line_spacing(self.line_spacing.0, self.line_spacing.1);
        tb.set_minimap_box(self.minimap_box.0, self.minimap_box.1, self.minimap_box.2);
        tb.set_minimap_behavior(self.minimap_opts.0, self.minimap_opts.1);
        tb.set_minimap_find(self.minimap_opts.2);
        tb.set_history_max(self.undo_max);
        tb.set_history_budget(self.undo_budget);
        tb.set_undo_group_pause_ms(self.undo_group_ms);
        tb.set_giant_edit_limit(self.undo_giant);
        tb.set_max_regions(self.max_regions);
        // 방금 넣은 본문 = 저장된 상태(새 탭의 빈 글 · 파일에서 읽은 글) — O(1) 더러움 판정의 기준점.
        tb.mark_saved();
        tb.set_line_comment(syntax.line_comments.first().cloned());
        // 편집기는 거의 항상 포커스라 링이 늘 보여 거슬린다(사용자 09-16) — 캐럿만으로 충분.
        tb.set_focus_ring(false);
        tb
    }

    /// 안내선 표시·색·투명도 · 동일 출현 외곽선(설정 4종 · 전 탭).
    /// 자체 시험 `ext.effects:` — 편집기에 마지막으로 내려간 괄호 옵션(없으면 `none` = 컨트롤 기본값).
    pub(crate) fn bracket_opts_dump(&self) -> String {
        self.bracket_opts.as_ref().map_or("none".to_string(), |b| {
            format!(
                "rainbow={} unmatched={} match_mode={} colors={} auto_close={}",
                b.rainbow,
                b.unmatched,
                b.match_mode,
                b.colors.len(),
                b.auto_close
            )
        })
    }

    /// 확장 효과: 괄호 옵션을 전 탭에(새 탭에도).
    pub(crate) fn set_bracket_opts(&mut self, opts: nexa_ctl::BracketOpts) {
        for tb in &mut self.bufs {
            tb.set_bracket_opts(opts.clone());
        }
        self.bracket_opts = Some(opts);
        // 큰 파일 탭은 확장 효과를 받지 않는다(단계 기준 = `file.large_ext_level`).
        self.enforce_large();
    }

    /// 확장 효과: 우클릭 메뉴 추가 항목을 전 탭에(새 탭에도).
    pub(crate) fn set_menu_extras(&mut self, items: Vec<nexa_ctl::controls::ctxmenu::CtxItem>) {
        for tb in &mut self.bufs {
            tb.set_menu_extras(items.clone());
        }
        self.menu_extras = items;
    }

    /// 파일 탭 상단 강조 줄 색(None = 테마 accent).
    pub(crate) fn set_tab_accent(&mut self, c: Option<nexa_ctl::theme::Color>) {
        self.tabs.set_accent(c);
    }

    pub(crate) fn set_ruler_style(
        &mut self,
        show: bool,
        color: Option<nexa_ctl::theme::Color>,
        alpha: f32,
        occurrence: bool,
    ) {
        self.rulers_show = show;
        self.ruler_color = color;
        self.ruler_alpha = alpha;
        self.occurrence_hl = occurrence;
        for b in &mut self.bufs {
            b.set_rulers_visible(show);
            b.set_ruler_style(color, alpha);
            b.set_occurrence_highlight(occurrence);
        }
    }

    /// 첫 글자 앞 여백(설정 `editor.text_pad_left` · 전 탭).
    pub(crate) fn set_text_inset(&mut self, px: i32) {
        self.text_inset = px;
        for b in &mut self.bufs {
            b.set_text_inset(px);
        }
    }

    /// 세로 안내선 열 목록(설정 `editor.rulers`).
    pub(crate) fn set_rulers(&mut self, cols: Vec<usize>) {
        self.rulers = cols;
        for b in &mut self.bufs {
            b.set_rulers(self.rulers.clone());
        }
    }

    /// 공백 표시 스타일(설정 `editor.whitespace*`).
    /// Auto indent(설정 `editor.auto_indent`/… · 전 탭 · docs/49).
    pub(crate) fn set_auto_indent(
        &mut self,
        cfg: nexa_ctl::AutoIndent,
        rules: nexa_ctl::IndentRules,
    ) {
        for b in &mut self.bufs {
            b.set_auto_indent(cfg, rules.clone());
        }
        self.auto_indent = (cfg, rules);
    }

    /// 객체 링크 밑줄 스타일(정상, 미확인 · 전 탭) — 바뀐 탭이 하나라도 있으면 true.
    pub(crate) fn set_link_styles(
        &mut self,
        ok: nexa_ctl::LinkStyle,
        bad: nexa_ctl::LinkStyle,
    ) -> bool {
        self.link_style = (ok, bad);
        let mut changed = false;
        for b in &mut self.bufs {
            changed |= b.set_link_styles(ok, bad);
        }
        changed
    }

    /// 동일 출현 바늘의 한도를 전 버퍼에(큰 파일 · 성능 향상 모드에서 끄는 것은 `set_occurrence_highlight` 쪽 그대로).
    pub(crate) fn set_occurrence_limits(&mut self, max_chars: usize, multiline: bool) {
        self.occ_limits = (max_chars, multiline);
        for b in &mut self.bufs {
            b.set_occurrence_limits(max_chars, multiline);
        }
    }

    /// 동일 출현 상자 스타일(설정 `editor.occurrence_*` · 전 탭).
    pub(crate) fn set_occurrence_style(&mut self, st: nexa_ctl::OccurrenceStyle) {
        self.occ_style = st;
        for b in &mut self.bufs {
            b.set_occurrence_style(st);
        }
    }

    pub(crate) fn set_whitespace(&mut self, ws: WhitespaceStyle) {
        self.whitespace = ws;
        for b in &mut self.bufs {
            b.set_whitespace(ws);
        }
    }

    /// 탭 `i`의 구문 이름(없는 탭 = 빈 글).
    pub(crate) fn syntax_name_of(&self, i: usize) -> String {
        self.syntax
            .get(i)
            .map(|s| s.name.clone())
            .unwrap_or_default()
    }

    /// 활성 탭의 구문 이름.
    pub(crate) fn syntax_name(&self) -> String {
        self.syntax
            .get(self.active)
            .map(|s| s.name.clone())
            .unwrap_or_default()
    }

    /// 활성 탭 구문 변경(팔레트 `Set Syntax`). 모르는 이름이면 false.
    pub(crate) fn set_syntax(&mut self, name: &str) -> bool {
        let Some(spec) = self.registry.get(name).map(|s| self.dialect_spec(s)) else {
            return false;
        };
        if let Some(slot) = self.syntax.get_mut(self.active) {
            *slot = spec.clone();
        }
        let comment = spec.line_comments.first().cloned();
        self.cur_mut().set_highlighter(Some(spec));
        self.cur_mut().set_line_comment(comment);
        // 구문이 바뀌면 문법·프로젝트 층의 들여쓰기도 따라간다(탭 재정의가 없을 때만).
        if self.indents.get(self.active).copied().flatten().is_none() {
            let (ts, sp) = self.default_indent_for(self.active);
            self.cur_mut().set_indent(ts, sp);
        }
        true
    }

    /// 파일 검색용 탭 본문(id · 제목 · 본문 · 경로) — 저장 안 된 변경 포함(T-81a).
    pub(crate) fn tab_texts(&self) -> Vec<(u64, String, String, Option<PathBuf>)> {
        // 뷰 탭은 파일 본문이 아니다(못 찾은 탭의 자리 탭은 보관된 본문을 읽기 전용으로 보여 줄 뿐 · T-172 (C)).
        (0..self.bufs.len())
            .filter(|&i| !self.view_tabs.contains_key(&self.tab_id(i)))
            .map(|i| {
                (
                    self.tab_id(i),
                    self.titles[i].clone(),
                    self.bufs[i].text(),
                    self.paths.get(i).cloned().flatten(),
                )
            })
            .collect()
    }

    /// Goto Anything 항목(id · 제목 · 경로 · 더러움 · 활성) — 탭 순서대로(T-96).
    pub(crate) fn tab_entries(&self) -> Vec<(u64, String, Option<PathBuf>, bool, bool)> {
        (0..self.titles.len())
            .map(|i| {
                (
                    self.tab_id(i),
                    self.titles[i].clone(),
                    self.paths.get(i).cloned().flatten(),
                    self.is_dirty(i),
                    i == self.active,
                )
            })
            .collect()
    }

    /// 일반 선택(구간 1개)의 요약 — (걸친 줄 수, 문자 수). 없거나 비었으면 None(상태줄 Sublime식 · 사용자 09-16).
    pub(crate) fn selection_summary(&self) -> Option<(usize, usize)> {
        let tb = self.cur();
        let (a, b) = tb.selection()?;
        if a == b {
            return None;
        }
        // 줄 표에서 바로(선택이 아무리 커도 O(log 줄 수) — 종전 = 선택 구간을 글자마다 훑었다).
        let buf = tb.buf();
        let (a, b) = (a.min(buf.len()), b.min(buf.len()));
        Some((buf.line_of(b) - buf.line_of(a) + 1, b - a))
    }

    /// 캐럿 위치(1-기준 줄 · 열) — 버퍼의 줄 표에서 이분 탐색(종전 = 캐럿 앞까지 글자마다 훑었다 · 큰 파일 끝에서 느렸다).
    pub(crate) fn caret_line_col(&self) -> (usize, usize) {
        let tb = self.cur();
        let buf = tb.buf();
        let caret = tb.caret().min(buf.len());
        let line = buf.line_of(caret);
        // ★ 열 = **시각 열**(탭을 탭 정지까지 펼친 폭 · Sublime "Column"과 같다 · 사용자 10-13 "Tab 문자의 Width를 계산해서") —
        //   종전엔 글자 수라 탭이 1로 셌다(Sublime 42 ↔ 우리 33). 구간 조회만 쓴다(본문 전체를 뜨지 않는다 · 편집기 불변식).
        let col = visual_col(
            buf.slice(buf.line_start(line), caret).chars(),
            usize::from(tb.tab_size().max(1)),
        );
        (line + 1, col + 1)
    }

    /// 설정 화면(T-39)에서 바꿀 때 — 지금은 부팅 값만.
    pub(crate) fn set_line_numbers(&mut self, on: bool) {
        self.line_numbers = on;
        for b in &mut self.bufs {
            b.set_line_numbers(on);
        }
    }

    /// 들여쓰기 **기본값**(설정) — 재정의가 없는 탭에 적용하고 새 탭의 시작값이 된다.
    /// 보이지 않는 글자의 코드 표시(설정 `editor.invisible_codes` · 모든 탭 공통).
    pub(crate) fn set_invisible_codes(&mut self, on: bool) {
        self.invisible_codes = on;
        for b in &mut self.bufs {
            b.set_invisible_codes(on);
        }
    }

    /// 탭/공백 적용 방식(설정 `editor.tab_stops` · 모든 탭 공통).
    pub(crate) fn set_tab_stops(&mut self, on: bool) {
        self.tab_stops = on;
        for b in &mut self.bufs {
            b.set_tab_stops(on);
        }
    }

    /// 미니맵(설정 `editor.minimap`/`editor.minimap_width` · T-97) — 전 탭 + 새 탭.
    /// 전체 선택 뒤 화면 유지/끝 이동(전 탭 · 09-30).
    pub(crate) fn set_select_all_keep(&mut self, keep: bool) {
        self.select_all_keep = keep;
        for b in &mut self.bufs {
            b.set_select_all_keep_view(keep);
        }
    }

    /// ★ 줄 간격(전 탭 + 새 탭 · docs/118). 글꼴 px가 바뀌어도 다시 부른다(배수 계산).
    /// 편집기 줄 간격(모든 탭 공통 · hunk 팝업 뷰어가 같은 값을 쓴다 · 11-10).
    pub(crate) fn line_spacing(&self) -> (nexa_ctl::LineSpacing, f32) {
        self.line_spacing
    }

    pub(crate) fn set_line_spacing(&mut self, spacing: nexa_ctl::LineSpacing, font_px: f32) {
        self.line_spacing = (spacing, font_px);
        for b in &mut self.bufs {
            b.set_line_spacing(spacing, font_px);
        }
    }

    /// ★ 자동 줄 바꿈을 모든 탭에(사용자 11-10 · 새 탭은 `make_box`가 같은 값 · 큰 파일 탭은 그대로 끔).
    pub(crate) fn set_word_wrap(&mut self, on: bool) {
        self.word_wrap = on;
        for b in &mut self.bufs {
            b.set_wrap(on);
        }
        self.enforce_large();
    }

    pub(crate) fn set_minimap(&mut self, on: bool, width: i32) {
        self.minimap = (on, width);
        for b in &mut self.bufs {
            b.set_minimap(on);
            b.set_minimap_width(width);
        }
        self.enforce_large();
    }

    /// ★ T-110 2-5(10-30): 좁은 창 자동 숨김 열 수를 모든 탭에(새 탭은 `make_box`가 같은 값).
    pub(crate) fn set_minimap_min_cols(&mut self, cols: usize) {
        self.minimap_min_cols = cols;
        for b in &mut self.bufs {
            b.set_minimap_min_cols(cols);
        }
    }

    /// ★ T-110 3-4(10-31): 섹션 헤더 켜기/끄기 — 끄면 전 탭의 라벨을 비운다 · 켜면 다음 틱에 활성 탭부터(`minimap_sections_tick`).
    pub(crate) fn set_minimap_sections(&mut self, on: bool) {
        self.minimap_sections = on;
        self.sections_rev.clear();
        self.sections_pending = None;
        if !on {
            for b in &mut self.bufs {
                b.set_minimap_sections(Vec::new());
            }
        }
    }

    /// ★ T-110 3-4: 틱 — 활성 탭의 본문 세대가 바뀐 뒤 `tuning.sections_settle_ms` 동안 더 바뀌지 않으면 주석 구분선을 다시 훑어 미니맵 라벨로
    ///   (타이핑마다 전체를 훑지 않는다 · 큰 파일 L1+는 건너뜀 · 다른 탭은 전환 뒤 첫 틱에). 돌려주는 값 = 라벨이 바뀌어 다시 그려야 하는가.
    pub(crate) fn minimap_sections_tick(&mut self) -> bool {
        if !self.minimap_sections {
            return false;
        }
        let i = self.active();
        let id = self.tab_id(i);
        let Some(rev) = self.tab_box(i).map(nexa_ctl::TextBox::rev) else {
            return false;
        };
        if self.sections_rev.get(&id) == Some(&rev) {
            return false;
        }
        let now = std::time::Instant::now();
        match self.sections_pending {
            Some((t, r, at)) if t == id && r == rev => {
                if now.duration_since(at).as_millis() < self.tuning.sections_settle_ms {
                    return false;
                }
            }
            _ => {
                // 첫 틱(탭 전환 · 처음 켬)은 바로 · 그 뒤 변경은 멈춤을 기다린다.
                let first = !self.sections_rev.contains_key(&id);
                self.sections_pending = Some((id, rev, now));
                if !first {
                    return false;
                }
            }
        }
        self.sections_pending = None;
        let sections = match self.tab_box(i) {
            Some(tb) if self.large_level(i) == 0 => {
                let buf = tb.buf();
                let n = buf.line_count();
                let cows: Vec<std::borrow::Cow<'_, str>> =
                    (0..n).map(|l| buf.line_text(l)).collect();
                crate::sections::section_headers(cows.iter().map(|c| c.as_ref()))
            }
            _ => Vec::new(),
        };
        self.sections_rev.insert(id, rev);
        if let Some(tb) = self.tab_box_mut(i) {
            tb.set_minimap_sections(sections);
        }
        true
    }

    /// ★ T-110 3-1(10-31): 자동 숨김을 모든 탭에(새 탭은 `make_box`).
    pub(crate) fn set_minimap_autohide(&mut self, on: bool) {
        self.minimap_autohide = on;
        for b in &mut self.bufs {
            b.set_minimap_autohide(on);
        }
    }

    /// ★ T-78(11-05 · D-54): 선택 블록 투명도(0.1~1.0)를 모든 탭에(새 탭은 `make_box`).
    pub(crate) fn set_selection_alpha(&mut self, a: f32) {
        self.sel_alpha = a;
        for b in &mut self.bufs {
            b.set_selection_alpha(a);
        }
    }

    /// ★ T-110 3-2·3-3(10-31): 미니맵 배율(0 = 자동)·왼쪽 배치를 모든 탭에(새 탭은 `make_box`).
    pub(crate) fn set_minimap_layout(&mut self, scale: u8, left: bool) {
        self.minimap_layout = (scale, left);
        for b in &mut self.bufs {
            b.set_minimap_scale(scale);
            b.set_minimap_left(left);
        }
    }

    /// ★ T-110 2-4(10-30): 저장 뒤 수정 줄 미니맵 표식 켬/끔을 모든 탭에(새 탭은 `make_box`).
    pub(crate) fn set_minimap_diff(&mut self, on: bool) {
        self.minimap_diff = on;
        for b in &mut self.bufs {
            b.set_minimap_diff(on);
        }
    }

    /// ★ C-1(11-06): git 거터 띠 켬/끔을 모든 탭에(새 탭은 `make_box`) — 둘째 기준선은 미니맵 git과 공용이라 여기서 비우지 않는다.
    pub(crate) fn set_git_gutter(&mut self, on: bool) {
        self.git_gutter = on;
        for b in &mut self.bufs {
            b.set_git_gutter(on);
        }
    }

    /// 이 열쇠의 뷰 탭이 열려 있는가(비교 탭 diff 뷰어 보관의 생사 판정 · C-1).
    pub(crate) fn has_view_key(&self, key: &str) -> bool {
        self.view_tabs.values().any(|k| k == key)
    }

    /// ★ T-110 2-3(10-30): git 변경 줄 미니맵 표식 켬/끔을 모든 탭에(끄면 둘째 기준선도 비운다 · 새 탭은 `make_box`).
    pub(crate) fn set_minimap_git(&mut self, on: bool) {
        self.minimap_git = on;
        for b in &mut self.bufs {
            b.set_minimap_git(on);
            // 거터 띠도 꺼져 있을 때만 기준선을 비운다(11-10 C-1 후속).
            if !on && !self.git_gutter {
                b.set_git_baseline(None);
            }
        }
    }

    /// ★ T-110 2-3(10-30): 활성 탭의 HEAD 본문(git 감시 스레드가 받은 것 · None = 미추적/없음)을 둘째 기준선으로 — 파일 탭만.
    pub(crate) fn set_git_head_active(&mut self, head: Option<&str>) {
        let i = self.active;
        let is_file = self.paths.get(i).is_some_and(|p| p.is_some());
        if let Some(b) = self.bufs.get_mut(i) {
            b.set_git_baseline(if is_file { head } else { None });
        }
    }

    /// 미니맵 동작(설정 `editor.minimap_viewport`/`minimap_click`/`minimap_find` · 전 탭).
    pub(crate) fn set_minimap_opts(&mut self, viewport_hover: bool, click_text: bool, find: bool) {
        self.minimap_opts = (viewport_hover, click_text, find);
        for b in &mut self.bufs {
            b.set_minimap_behavior(viewport_hover, click_text);
            b.set_minimap_find(find);
        }
    }

    /// 줄 변경 표시 켬/끔 — 켜면 저장된 탭마다 기준선을 다시 준다.
    pub(crate) fn set_diff_marks(&mut self, on: bool) {
        self.diff_marks = on;
        for i in 0..self.bufs.len() {
            let base = if on && self.paths.get(i).is_some_and(|p| p.is_some()) {
                self.saved.get(i).cloned()
            } else {
                None
            };
            self.bufs[i].set_baseline(base.as_deref());
        }
    }

    fn refresh_baseline(&mut self, i: usize) {
        let base = if self.diff_marks && self.paths.get(i).is_some_and(|p| p.is_some()) {
            self.saved.get(i).cloned()
        } else {
            None
        };
        if let Some(b) = self.bufs.get_mut(i) {
            b.set_baseline(base.as_deref());
        }
    }

    /// 실행 중 탭 표시(제목 앞 ▶ · None = 없음).
    /// 뒤에서 끝난 실행 표시(`None` = 지움).
    pub(crate) fn set_done_mark(&mut self, id: u64, ok: Option<bool>) {
        let changed = match ok {
            Some(v) => self.done_marks.insert(id, v) != Some(v),
            None => self.done_marks.remove(&id).is_some(),
        };
        if changed {
            self.sync_tabs();
        }
    }

    /// 그 탭에서 실행이 진행 중인가(탭 닫기 거부용 · 09-19).
    pub(crate) fn is_running(&self, id: u64) -> bool {
        self.running.contains(&id)
    }

    pub(crate) fn set_running(&mut self, id: u64, on: bool) {
        let had = self.running.contains(&id);
        if on {
            self.done_marks.remove(&id);
        }
        if on && !had {
            self.running.push(id);
            self.sync_tabs();
        } else if !on && had {
            self.running.retain(|r| *r != id);
            self.sync_tabs();
        }
    }

    /// 탭별 세션 표식·설명 교체(호스트가 세션 상태가 바뀔 때마다 통째로 준다 · 바뀔 때만 다시 그린다).
    pub(crate) fn set_sess_info(&mut self, info: HashMap<u64, (TabBadge, String)>) {
        if self.sess_info != info {
            self.sess_info = info;
            self.sync_badges();
        }
    }

    fn sync_badges(&mut self) {
        let badges: Vec<TabBadge> = self
            .ids
            .iter()
            // 호스트가 아직 알려 주지 않은 탭(방금 만든 탭)도 **처음부터 고정 자리**(미연결 사선) — 나중에 표식이 생기며 제목이 밀리지 않는다(사용자 09-18).
            .map(|id| {
                // 확장 뷰 탭 = 표식 없음(폭도 차지하지 않음 · 설정으로 켤 수 있다).
                // ★ AI 채팅 탭은 **독립 단위**(사용자 11-14 "채팅 탭을 독립 단위로 · 세션 아이콘을 탭에 동일하게"): 자기 연결을 가진
                //   탭이므로 편집기 탭과 똑같이 세션 표식을 단다(표식 메뉴로 연결을 고른다).
                let ai_chat = self
                    .view_tabs
                    .get(id)
                    .is_some_and(|k| k.starts_with("ai.chat") || k.starts_with("ai.codex"));
                if !self.view_tab_badge && self.view_tabs.contains_key(id) && !ai_chat {
                    return TabBadge::None;
                }
                self.sess_info
                    .get(id)
                    .map_or(TabBadge::LinkOff, |(b, _)| *b)
            })
            .collect();
        let mut inv = Invalidations::default();
        self.tabs.set_badges(badges, &mut inv);
        self.sync_tab_line();
        // 동시 편집 칸에 든 탭 = 탭 상단 줄(사용자 09-22).
        let group: Vec<bool> = (0..self.titles.len())
            .map(|i| self.split.len() > 1 && self.split.contains(&i))
            .collect();
        self.tabs.set_group(group, &mut inv);
        // 탭별 줄 색 = 구분별(미저장 · 저장된 파일 · 미리보기 · 묶인 탭도 자기 색 · 사용자 09-23/09-28).
        let colors: Vec<Option<nexa_ctl::Color>> = (0..self.titles.len())
            .map(|i| {
                // 못 찾은 탭의 자리 탭도 같은 색(T-172 (C) · `deleted`에 넣으면 미저장 취급이 되므로 색만).
                if self.deleted.contains(&self.tab_id(i))
                    || self
                        .view_tabs
                        .get(&self.tab_id(i))
                        .is_some_and(|k| k.starts_with("missing:"))
                {
                    Some(DELETED_TAB_COLOR)
                } else {
                    self.line_color_of(i)
                }
            })
            .collect();
        self.tabs.set_tab_colors(colors, &mut inv);
        // ★ 이름 글자 색: 미리보기 탭 = 미리보기색(제목 접두 ◦ 대신 · 사용자 09-28 "글자색도") · 미저장 탭 = 미저장 색(활성이
        //   아니어도 · 포커스가 없어도 · 사용자 09-28).
        let titles: Vec<Option<nexa_ctl::Color>> = (0..self.titles.len())
            .map(|i| {
                if self.tab_kind(i) == TabKind::Preview {
                    return self.tab_line[TabKind::Preview as usize];
                }
                (self.tab_unsaved_text && self.is_unsaved(i))
                    .then(|| {
                        self.tab_unsaved_color
                            .or(self.tab_line[TabKind::Scratch as usize])
                    })
                    .flatten()
            })
            .collect();
        self.tabs.set_title_colors(titles, &mut inv);
        // 닫기 상자 자리의 미저장 점(Sublime식 · 09-28) — 새 탭은 늘 · 파일 탭은 저장본과 다를 때.
        let dirty: Vec<bool> = (0..self.titles.len())
            .map(|i| self.is_unsaved(i) || self.view_dirty.contains(&self.tab_id(i)))
            .collect();
        self.shown_dirty = dirty.clone();
        self.tabs.set_dirty(dirty, &mut inv);
    }

    /// 미저장 탭인가 = 파일이 아닌 스크립트 탭 또는 저장본과 다른 파일 탭(미리보기 탭 제외 · ★ 뷰 탭(확장 상세)은 저장할
    /// 대상이 아니다 → 늘 false = 닫기 × · 사용자 09-30).
    pub(crate) fn is_unsaved(&self, i: usize) -> bool {
        if self.is_view_tab(i) {
            return false;
        }
        match self.tab_kind(i) {
            TabKind::Preview => false,
            // 읽기 전용 안내 탭(디스크 보기 · 객체 정보)은 고칠 수 없으니 저장할 것도 없다(협업 bin62 ①).
            // ★ 경로 없는 탭도 **내용 기준**(사용자 10-16 "새 탭·수정 없는 탭은 ×, 수정되면 ●, 원복되면 다시 ×"): 저장 지점(새 탭 = 빈 글 ·
            //   객체 소스 = 연 본문 `mark_clean`)과 다를 때만 ● — 종전 "경로 없는 탭 = 늘 ●"은 폐기. 원복(a 쳤다 지움)은 `is_dirty`의
            //   내용 비교가 잡는다(파일 탭과 같은 규칙).
            TabKind::Scratch => !self.read_only.contains(&self.tab_id(i)) && self.is_dirty(i),
            TabKind::File => self.is_dirty(i),
        }
    }

    /// 탭 `i`의 상단 줄 색(구분: 미저장 = `tab_line[0]` · 저장된 파일 = `[1]` · 미리보기 = `[2]`).
    pub(crate) fn line_color_of(&self, i: usize) -> Option<nexa_ctl::Color> {
        if self.is_view_tab(i) {
            // ★ 뷰 탭(확장 상세) = 저장된 파일 색(사용자 09-30).
            return self.tab_line[TabKind::File as usize];
        }
        match self.tab_kind(i) {
            TabKind::Preview => self.tab_line[TabKind::Preview as usize],
            _ if self.is_unsaved(i) => self.tab_line[TabKind::Scratch as usize],
            _ => self.tab_line[TabKind::File as usize],
        }
    }

    /// 자체 시험용 탭 상태 = (미저장, 디스크에서 삭제됨, 뷰 탭, 읽기 전용) — 기동 명령 `tabs.dump`.
    pub(crate) fn tab_flags(&self, i: usize) -> (bool, bool, bool, bool) {
        let id = self.tab_id(i);
        (
            self.is_unsaved(i),
            self.deleted.contains(&id),
            self.is_view_tab(i),
            self.read_only.contains(&id),
        )
    }

    /// 확장 뷰 탭의 세션 표식 켬/끔(설정 `extensions.tab_badge` · 사용자 10-07).
    pub(crate) fn set_view_tab_badge(&mut self, on: bool) {
        if self.view_tab_badge != on {
            self.view_tab_badge = on;
            self.sync_badges();
        }
    }

    /// 미저장 탭 이름 색 설정(호스트).
    pub(crate) fn set_tab_unsaved(&mut self, text_on: bool, color: Option<nexa_ctl::Color>) {
        self.tab_unsaved_text = text_on;
        self.tab_unsaved_color = color;
        self.sync_badges();
    }

    /// 표식 클릭/우클릭 요청(탭 index · 1회성).
    pub(crate) fn take_badge_request(&mut self) -> Option<usize> {
        self.badge_req.take()
    }

    /// 표식 메뉴 열기 — 항목은 호스트가 만든다(세션 상태를 아는 쪽) · 표식 상자 바로 아래에.
    pub(crate) fn open_badge_menu(&mut self, i: usize, items: Vec<CtxItem>) {
        let (x, y) = match self.tabs.badge_rect_of(i) {
            Some(r) => (r.x, r.bottom()),
            None => self.cursor,
        };
        self.menu_tab = Some(i);
        self.menu_is_badge = true;
        let host = Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2);
        let text_w = (self.tuning.badge_menu_w * self.scale) as i32;
        crate::menu_icons::open_at(&mut self.menu, x, y, items, host, text_w, self.scale);
    }

    /// 표식 메뉴를 **다른 자리**(툴바 탭 연결정보 항목 아래)에 연다 — 고르기·닫기 흐름은 탭 표식 메뉴와 같다(09-28).
    pub(crate) fn open_badge_menu_at(&mut self, i: usize, items: Vec<CtxItem>, anchor: Rect) {
        self.menu_tab = Some(i);
        self.menu_is_badge = true;
        let host = Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2);
        let text_w = (self.tuning.badge_menu_w * self.scale) as i32;
        crate::menu_icons::open_at(
            &mut self.menu,
            anchor.x,
            anchor.bottom(),
            items,
            host,
            text_w,
            self.scale,
        );
    }

    /// ★ T-96 ▾ 탭 목록 — 열린 탭 전부를 탭 순서대로(지금 탭 = ✓ · 수정된 탭 = 제목 뒤 `*`). 버튼 바로 아래에 열되 **창 안**에
    ///   놓인다(`ContextMenu` 공용 배치 + 첫 paint 안전망 · 팝업 규칙 61 §2-2-a).
    ///   고르기 = `route_tabs`의 메뉴 갈래(항목 id = `tablist:<안정 id>`) · 바깥 클릭 = 닫고 그 클릭 그대로(같은 갈래).
    fn open_tab_list(&mut self, anchor: Rect) {
        let items = tab_list_items(
            (0..self.ids.len()).map(|i| (self.ids[i], self.titles[i].as_str(), self.is_dirty(i))),
            self.ids.get(self.active).copied(),
        );
        self.menu_tab = None;
        self.menu_is_badge = false;
        // 호스트 = 끝없는 영역(이 묶음은 창 크기를 모른다 — 탭 메뉴 · 표식 메뉴와 같다): 창 안으로 넣는 일은 `ContextMenu`의
        //   첫 paint 안전망(`surface_size` → `nudge_into`)에 기댄다 · 창보다 긴 목록은 메뉴가 스스로 스크롤한다(61 §2-2-a ③ ⑤).
        let host = Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2);
        let text_w = (self.tuning.badge_menu_w * self.scale) as i32;
        crate::menu_icons::open_at(
            &mut self.menu,
            anchor.x,
            anchor.bottom(),
            items,
            host,
            text_w,
            self.scale,
        );
    }

    /// 시험 · 덤프: ▾ 버튼 자리(없으면 None)와, 탭 목록 메뉴가 열려 있으면 그 항목 id 들.
    pub(crate) fn tab_list_state(&self) -> (Option<Rect>, Option<Vec<String>>) {
        let ids: Vec<String> = if self.menu.is_open() {
            self.menu
                .item_ids()
                .into_iter()
                .filter(|s| s.starts_with(TAB_LIST_PREFIX))
                .map(str::to_string)
                .collect()
        } else {
            Vec::new()
        };
        (
            self.tabs.list_button_rect(),
            (!ids.is_empty()).then_some(ids),
        )
    }

    /// 표식 메뉴에서 고른 항목(탭 id, 항목 id · 1회성).
    pub(crate) fn take_badge_pick(&mut self) -> Option<(u64, String)> {
        self.badge_pick.take()
    }

    /// 오류 줄 마크(논리 줄 0 기준 · 그 탭의 미니맵) — `None` = 지움.
    pub(crate) fn set_error_line(&mut self, id: u64, line: Option<usize>) {
        for i in 0..self.bufs.len() {
            if self.tab_id(i) == id {
                self.bufs[i].set_minimap_errors(line.into_iter().collect());
            }
        }
    }

    /// 미니맵 뷰포트 상자(색 · 알파 · 테두리 · 전 탭).
    pub(crate) fn set_minimap_box(
        &mut self,
        color: Option<nexa_ctl::theme::Color>,
        alpha: Option<f32>,
        border: bool,
    ) {
        self.minimap_box = (color, alpha, border);
        for b in &mut self.bufs {
            b.set_minimap_box(color, alpha, border);
        }
    }

    /// 되돌리기 깊이 상한(설정 `editor.undo_max` · T-90d) — 전 탭 + 새 탭.
    pub(crate) fn set_undo_max(&mut self, n: usize) {
        self.undo_max = n;
        for b in &mut self.bufs {
            b.set_history_max(n);
        }
    }

    /// 휠 스크롤 단위(설정 `editor.scroll` · row = 줄 경계에 맞춤 · pixel = 부드럽게) — 전 탭 + 새 탭.
    pub(crate) fn set_scroll_snap(&mut self, on: bool) {
        self.scroll_snap = on;
        for b in &mut self.bufs {
            b.set_scroll_snap(on);
        }
    }

    pub(crate) fn set_indent(&mut self, tab_size: u8, spaces: bool) {
        self.indent = (tab_size, spaces);
        self.reapply_layer_indents();
    }

    /// ★ T-69 문법 층 교체(`Packages/User/<문법>.nexa-settings` 저장 뒤 재스캔) → 재정의 없는 탭에 즉시 반영.
    pub(crate) fn set_syntax_defaults(
        &mut self,
        map: std::collections::BTreeMap<String, (Option<u8>, Option<bool>)>,
    ) {
        self.syntax_defaults = map;
        self.reapply_layer_indents();
    }

    /// ★ T-39b 프로젝트 `[문법]` 층 교체(프로젝트 열기·닫기·전환) → 재정의 없는 탭에 즉시 반영.
    pub(crate) fn set_syntax_indent(
        &mut self,
        map: std::collections::BTreeMap<String, (Option<u8>, Option<bool>)>,
    ) {
        self.syntax_indent = map;
        self.reapply_layer_indents();
    }

    /// 전역 → 문법 층 → 프로젝트 `[문법]` 층 순으로 덮은 들여쓰기(67 §8-3 · 가까운 층이 이긴다).
    fn indent_for_syntax(&self, name: &str) -> (u8, bool) {
        let key = name.to_lowercase();
        let mut v = self.indent;
        for layer in [&self.syntax_defaults, &self.syntax_indent] {
            if let Some((ts, sp)) = layer.get(&key) {
                if let Some(t) = ts {
                    v.0 = *t;
                }
                if let Some(s) = sp {
                    v.1 = *s;
                }
            }
        }
        v
    }

    /// 탭 i의 재정의 없는 기본(그 탭 구문 기준).
    fn default_indent_for(&self, i: usize) -> (u8, bool) {
        self.syntax
            .get(i)
            .map_or(self.indent, |s| self.indent_for_syntax(&s.name))
    }

    fn reapply_layer_indents(&mut self) {
        for i in 0..self.bufs.len() {
            if self.indents.get(i).copied().flatten().is_none() {
                let (ts, sp) = self.default_indent_for(i);
                self.bufs[i].set_indent(ts, sp);
            }
        }
    }

    /// 활성 탭만 들여쓰기 재정의(상태줄 팝업) — 붙여넣기의 탭→공백 변환도 탭마다 따로 간다.
    pub(crate) fn set_tab_indent(&mut self, tab_size: u8, spaces: bool) {
        let i = self.active;
        if let Some(slot) = self.indents.get_mut(i) {
            *slot = Some((tab_size, spaces));
        }
        self.cur_mut().set_indent(tab_size, spaces);
    }

    /// 탭 i의 들여쓰기 재정의(None = 설정 기본값) — 프로젝트 저장(사용자 09-29).
    pub(crate) fn indent_of(&self, i: usize) -> Option<(u8, bool)> {
        self.indents.get(i).copied().flatten()
    }

    /// 탭 i의 들여쓰기 재정의를 넣고 상자에도 적용(프로젝트 복원) — None = 기본값으로.
    pub(crate) fn set_indent_of(&mut self, i: usize, v: Option<(u8, bool)>) {
        if let Some(slot) = self.indents.get_mut(i) {
            *slot = v;
        }
        let (ts, sp) = v.unwrap_or_else(|| self.default_indent_for(i));
        if let Some(b) = self.bufs.get_mut(i) {
            b.set_indent(ts, sp);
        }
    }

    /// 열(블록) 선택 모드 — 수식키 상태를 전 탭에 전달(활성 탭이 바뀌어도 일관).
    pub(crate) fn set_column_mode(&mut self, on: bool) {
        for b in &mut self.bufs {
            b.set_column_mode(on);
        }
    }

    /// 활성 탭의 선택 구간 수(다중 선택 표시).
    pub(crate) fn selection_count(&self) -> usize {
        self.cur().selection_count()
    }

    /// ★ T-69 잔여(10-30): 열 때 감지 켜기/끄기(설정 `editor.detect_indent`).
    pub(crate) fn set_detect_indent(&mut self, on: bool) {
        self.detect_indent = on;
    }

    /// ★ T-69 잔여(10-30): 활성 탭 버퍼에서 들여쓰기를 감지해 그 탭 계층에 넣는다(팝업 "버퍼에서 감지") — 돌려주는 값 = 감지 결과.
    pub(crate) fn guess_indent_from_buffer(&mut self) -> Option<(u8, bool)> {
        let buf = self.cur().buf();
        let n = buf.line_count().min(self.tuning.detect_lines);
        let lines: Vec<String> = (0..n)
            .map(|l| buf.slice_string(buf.line_start(l), buf.line_end(l)))
            .collect();
        let d = detect_indent_in(lines.iter().map(String::as_str))?;
        self.set_tab_indent(d.0, d.1);
        Some(d)
    }

    /// 활성 탭의 실제 들여쓰기(탭 폭 · 공백 여부) — 상태줄 세그먼트·팝업 표시 근거.
    pub(crate) fn indent(&self) -> (u8, bool) {
        self.indents
            .get(self.active)
            .copied()
            .flatten()
            .unwrap_or_else(|| self.default_indent_for(self.active))
    }

    /// 활성 탭 본문의 줄머리 들여쓰기 변환.
    pub(crate) fn convert_indent(&mut self, to_spaces: bool) {
        self.cur_mut().convert_indent(to_spaces);
    }

    /// 설정 `tabs.rows`(single/multi) 즉시 반영(사용자 09-16: 바꿔도 반영이 안 됐다 — 시작 때만 읽었다).
    pub(crate) fn set_multiline_tabs(&mut self, on: bool) {
        self.tabs.set_multiline(on);
    }

    /// ★ 탭 `i`의 파일이 디스크에서 삭제됐다/다시 생겼다(사용자 10-07): 삭제 = 미저장 판정 + 진빨강 + **미리보기 탭이면 편집기 탭으로 승격**
    /// (다른 파일을 클릭해도 사라지지 않게) · 해제 = 저장·파일 재등장.
    pub(crate) fn set_deleted(&mut self, i: usize, on: bool) {
        if i >= self.bufs.len() {
            return;
        }
        let id = self.tab_id(i);
        let changed = if on {
            self.deleted.insert(id)
        } else {
            self.deleted.remove(&id)
        };
        if !changed {
            return;
        }
        if on && self.preview == Some(id) {
            self.preview = None;
        }
        self.dirty_cache.borrow_mut().remove(&id);
        self.sync_tabs();
    }

    /// 미저장 탭의 툴팁 "저장:" 줄에 쓸 파일 = 열린 프로젝트 파일(없으면 `-` = 파일 모드) — 호스트가 그릴 때마다 넣는다(값 비교 · 바뀔 때만 캐시 비움).
    pub(crate) fn set_tip_saved_fallback(&mut self, p: Option<PathBuf>) {
        if self.tip_saved_fallback != p {
            self.tip_saved_fallback = p;
            *self.tip_saved.borrow_mut() = None;
        }
    }

    pub(crate) fn set_tooltip(&mut self, on: bool) {
        self.tooltip_on = on;
    }

    pub(crate) fn set_conn_desc(&mut self, d: impl Into<String>) {
        self.conn_desc = d.into();
    }

    /// 탭이 하나도 없으면 새 탭을 만든다(접속 성공을 활성 탭에 적용할 때 · 사용자 09-14).
    pub(crate) fn ensure_tab(&mut self) {
        if self.bufs.is_empty() {
            self.new_tab(None);
        }
    }

    /// i번째 탭의 편집 상자(북마크 거터·줄 변경 기록 소비).
    pub(crate) fn tab_box(&self, i: usize) -> Option<&TextBox> {
        self.bufs.get(i)
    }

    pub(crate) fn tab_box_mut(&mut self, i: usize) -> Option<&mut TextBox> {
        self.bufs.get_mut(i)
    }

    pub(crate) fn cur(&self) -> &TextBox {
        &self.bufs[self.active]
    }

    pub(crate) fn cur_mut(&mut self) -> &mut TextBox {
        &mut self.bufs[self.active]
    }

    /// 탭 id의 편집기(없으면 None) — 활성이 아닌 탭에 남긴 표시를 걷을 때(객체 링크 T-256).
    pub(crate) fn buf_mut_by_id(&mut self, id: u64) -> Option<&mut TextBox> {
        let i = self.index_of_id(id)?;
        self.bufs.get_mut(i)
    }

    pub(crate) fn editor_bounds(&self) -> Rect {
        if self.is_split() {
            self.body
        } else {
            self.cur().bounds()
        }
    }

    /// 새 탭(제목 없으면 `Script_N`). 활성으로.
    pub(crate) fn active(&self) -> usize {
        self.active
    }

    pub(crate) fn len(&self) -> usize {
        self.bufs.len()
    }

    /// 탭 바 [+]로 새 탭이 생겼다(1회성) — 호스트가 새 탭 규칙(docs/52 §7-2)을 적용한다.
    pub(crate) fn take_new_tab_created(&mut self) -> bool {
        std::mem::take(&mut self.new_tab_created)
    }

    /// 새 무제 탭의 제목 — 번호는 계속 늘고(닫은 번호를 다시 쓰지 않는다) **이미 열린 탭의 제목은 건너뛴다**(T-498 · 11-20:
    /// 프로젝트에서 `Script_2`를 복원한 뒤의 새 탭이 또 `Script_2`였다 · 이름을 바꿔 `Script_9`를 만든 경우도 같다).
    fn next_script_title(&mut self) -> String {
        loop {
            self.counter += 1;
            let t = format!("Script_{}", self.counter);
            if !self.titles.contains(&t) {
                return t;
            }
        }
    }

    pub(crate) fn new_tab(&mut self, title: Option<String>) {
        let title = match title {
            Some(t) => {
                // 복원·지정 제목이 `Script_<n>`이면 번호를 거기까지 올린다(다음 새 탭이 그 번호를 다시 쓰지 않게 · T-498).
                if let Some(n) = t
                    .strip_prefix("Script_")
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    self.counter = self.counter.max(n);
                }
                t
            }
            None => self.next_script_title(),
        };
        let syntax = self.syntax_for_title(&title);
        let mut tb = self.make_box("", &syntax);
        // ★ 입력 포커스를 새 탭으로 넘긴다(T-498 · 11-20 · [`Self::switch`]와 같은 방식): 종전에는 이전 탭에 포커스가 남고 새 탭은
        //   포커스 없이 활성이 돼, 클릭하기 전까지 타이핑·붙여넣기가 조용히 버려졌다(프로젝트 복원의 마지막 무제 탭 · 다중 인스턴스
        //   동기화가 연 탭에서 돌아온 탭 · AI의 "새 탭에 넣기"). 포커스가 편집기에 없었으면(그리드 등) 넘길 것도 없다.
        if let Some(prev) = self.bufs.get_mut(self.active) {
            let focused = prev.is_focused();
            prev.set_focused(false);
            tb.set_focused(focused);
        }
        self.bufs.push(tb);
        self.indents.push(None);
        self.paths.push(None);
        self.saved.push(String::new());
        self.eol.push(self.default_eol);
        self.saved_eol.push(self.default_eol);
        self.encs.push("utf8".into());
        self.syntax.push(syntax);
        self.titles.push(title);
        self.ids.push(self.next_id);
        self.next_id += 1;
        self.active = self.bufs.len() - 1;
        self.sync_tabs();
    }

    /// 탭의 안정 id.
    pub(crate) fn tab_id(&self, i: usize) -> u64 {
        self.ids.get(i).copied().unwrap_or(0)
    }

    /// 활성 탭의 안정 id.
    pub(crate) fn active_id(&self) -> u64 {
        self.tab_id(self.active)
    }

    /// 살아 있는 탭 id 전부(닫힌 탭의 결과 그리드 회수용).
    pub(crate) fn tab_ids(&self) -> Vec<u64> {
        self.ids.clone()
    }

    // ───────────────────────── 파일(T-74) ─────────────────────────

    /// 탭 `i`가 마지막 열기/저장 뒤 바뀌었나 — 본문 비교는 **세대가 바뀌었을 때만**(09-19 성능: 종전엔 이벤트 루프마다
    /// 모든 탭의 본문을 String으로 만들어 비교했다 · `dirty_cache` = (세대, 결과)).
    pub(crate) fn is_dirty(&self, i: usize) -> bool {
        // 디스크에서 삭제된 파일 = 저장 확인 대상(사용자 10-07).
        if self.deleted.contains(&self.tab_id(i)) {
            return true;
        }
        let (Some(b), Some(s)) = (self.bufs.get(i), self.saved.get(i)) else {
            return false;
        };
        let eol_changed = self.eol.get(i) != self.saved_eol.get(i);
        // ★ 저장 지점과 같은 상태 = 본문 비교 없이 깨끗(O(1) · docs/60). 아니면 종전대로 세대별 1회 비교
        //   (손으로 되돌려 친 경우까지 "깨끗"으로 알아보려고).
        if b.is_saved() {
            return eol_changed;
        }
        // 큰 파일 탭 = 저장본 사본이 없다 → 저장 지점과 다르면 더러움(본문 비교 없음 · docs/59).
        if self.is_large(i) {
            return true;
        }
        let rev = b.text_rev();
        let cache = self.dirty_cache.borrow();
        if let Some(&(r, d)) = cache.get(&self.tab_id(i)) {
            if r == rev {
                return d || eol_changed;
            }
        }
        drop(cache);
        // 세대가 바뀌었다 — 버퍼의 바이트와 바로 비교(String 생성 없음).
        let differs = !b.buf().eq_str(s);
        self.dirty_cache
            .borrow_mut()
            .insert(self.tab_id(i), (rev, differs));
        differs || eol_changed
    }

    /// ★ 지금 본문을 **저장 지점**으로(경로 없는 탭 · 10-16): 객체 소스 탭을 열 때 = "연 상태와 같으면 ×" · 편집하면 ● · 원복하면 다시 ×.
    pub(crate) fn mark_clean(&mut self, i: usize) {
        let Some(b) = self.bufs.get_mut(i) else {
            return;
        };
        let text = b.text();
        b.mark_saved();
        if let Some(s) = self.saved.get_mut(i) {
            *s = text;
        }
        if let (Some(e), Some(se)) = (self.eol.get(i).copied(), self.saved_eol.get_mut(i)) {
            *se = e;
        }
        self.dirty_cache.borrow_mut().remove(&self.tab_id(i));
        self.sync_tabs();
    }

    /// 활성 탭의 파일 경로.
    pub(crate) fn active_path(&self) -> Option<PathBuf> {
        self.paths.get(self.active).cloned().flatten()
    }

    /// 활성 탭 제목(저장 대화상자 기본 이름).
    pub(crate) fn active_title(&self) -> String {
        self.titles.get(self.active).cloned().unwrap_or_default()
    }

    /// 활성 탭의 인코딩.
    pub(crate) fn active_encoding(&self) -> String {
        self.encs
            .get(self.active)
            .cloned()
            .unwrap_or_else(|| "utf8".into())
    }

    /// 탭의 인코딩 지정(뒤에서 적재가 끝난 탭 — 활성이 아닐 수 있다).
    pub(crate) fn set_encoding(&mut self, i: usize, enc: &str) {
        if let Some(e) = self.encs.get_mut(i) {
            *e = enc.to_string();
        }
    }

    /// 탭의 큰 파일 단계(0 = 보통).
    pub(crate) fn large_level(&self, i: usize) -> u8 {
        self.large.get(&self.tab_id(i)).map_or(0, |x| x.0)
    }

    /// 활성 탭 인코딩 지정(열기 감지 · 저장 선택).
    pub(crate) fn set_active_encoding(&mut self, enc: &str) {
        if let Some(e) = self.encs.get_mut(self.active) {
            *e = enc.to_string();
        }
    }

    /// 새 탭의 줄끝 기본(설정 `file.eol_new`).
    pub(crate) fn set_default_eol(&mut self, eol: Eol) {
        self.default_eol = eol;
    }

    /// 활성 탭의 줄끝 변경(상태줄 세그먼트 · 저장 때 반영 · 저장 시점과 다르면 더러움).
    pub(crate) fn set_active_eol(&mut self, eol: Eol) {
        if let Some(c) = self.eol.get_mut(self.active) {
            *c = eol;
        }
    }

    /// 활성 탭의 줄끝.
    pub(crate) fn active_eol(&self) -> Eol {
        self.eol.get(self.active).copied().unwrap_or(Eol::os())
    }

    /// 파일 본문을 새 탭으로 연다(같은 경로가 열려 있으면 그 탭으로) — 작은 파일의 동기 경로. 큰 파일은 호스트가
    /// [`Self::begin_load_tab`] → (스레드) → [`Self::fill_loaded`]로 나눠 부른다. 두 길은 같은 코드다.
    #[cfg(test)]
    pub(crate) fn open_file(&mut self, path: &Path, text: String, eol: Eol) {
        if let Some(i) = self.path_tab(path) {
            self.switch(i);
            return;
        }
        let name = file_title(path);
        // ★ T-69 잔여(10-30): 열 때 감지(`editor.detect_indent`) — 앞 2000줄만 · 그 탭 계층에만(Sublime `detect_indentation` 관례).
        let detected = if self.detect_indent {
            detect_indent_in(text.lines().take(self.tuning.detect_lines))
        } else {
            None
        };
        let id = self.begin_load_tab(&name);
        self.fill_loaded(id, Some(path), &name, &name, PreparedText::new(text), eol);
        if let (Some(d), Some(i)) = (detected, self.index_of_id(id)) {
            self.set_indent_of(i, Some(d));
        }
    }

    // ───────────────────────── 미리보기 탭(docs/67 §4 · 사용자 09-22) ──────────────────

    /// 살아 있는 미리보기 탭 id(닫혔거나 새 스크립트로 바뀌었으면 None).
    pub(crate) fn preview_id(&self) -> Option<u64> {
        self.preview.filter(|id| self.index_of_id(*id).is_some())
    }

    /// 탭 `i`가 미리보기 탭인가(테스트 · 탭 메뉴 "미리보기 유지"가 붙으면 호스트도).
    #[cfg(test)]
    pub(crate) fn is_preview(&self, i: usize) -> bool {
        self.preview_id() == Some(self.tab_id(i))
    }

    /// 파일을 **미리보기 탭**에 연다 — 이미 연 탭이 있으면 그 탭으로 · 미리보기 탭이 살아 있고 바뀌지 않았으면 그 본문을
    /// 바꿔 넣는다(앞 파일의 `TextBox`는 여기서 버려진다 = 메모리 회수) · 없거나 바뀌었으면(승격) 새 미리보기 탭.
    /// 돌려주는 값 = 탭 인덱스(활성으로 만든다).
    pub(crate) fn open_preview(&mut self, path: &Path, prep: PreparedText, eol: Eol) -> usize {
        if let Some(i) = self.path_tab(path) {
            self.switch(i);
            return i;
        }
        self.poll_preview();
        let name = file_title(path);
        let id = match self.preview_id() {
            Some(id) => id,
            None => {
                let id = self.begin_load_tab(&name);
                self.preview = Some(id);
                id
            }
        };
        let i = self
            .fill_loaded(id, Some(path), &name, &name, prep, eol)
            .unwrap_or(self.active);
        self.switch(i);
        i
    }

    /// 미리보기 탭의 본문이 바뀌었으면 **정식 탭으로 승격**(표식 제거 · 다음 미리보기는 새 탭) — 바뀌었으면 true.
    /// 호스트의 틱에서 부른다(세대 비교라 값싸다).
    /// 미리보기 슬롯의 탭 id(있으면 재사용 · 없으면 새 자리 탭을 미리보기로) — 경로 없는 안내 탭(이진 파일 · 10-13)도 미리보기
    /// 규칙을 따르게(클릭 = 미리보기 · 더블클릭 = 정식).
    pub(crate) fn preview_slot(&mut self, name: &str) -> u64 {
        self.poll_preview();
        match self.preview_id() {
            Some(id) => id,
            None => {
                let id = self.begin_load_tab(name);
                self.preview = Some(id);
                id
            }
        }
    }

    /// 미리보기 탭 id를 지정/해제(객체 소스 탭을 미리보기로 열거나 승격 · 객체 찾기 창 10-16).
    pub(crate) fn set_preview_id(&mut self, id: Option<u64>) {
        self.preview = id;
        self.sync_tabs();
    }

    /// 살아 있고 안 바뀐 미리보기 탭을 **재사용**(활성 + 제목 바꿈) — 없으면 None(호출자가 새 탭을 만든다).
    pub(crate) fn reuse_preview_tab(&mut self, title: &str) -> Option<usize> {
        self.poll_preview();
        let i = self.index_of_id(self.preview_id()?)?;
        self.switch(i);
        self.rename_tab(i, title);
        Some(i)
    }

    pub(crate) fn poll_preview(&mut self) -> bool {
        let Some(id) = self.preview else {
            return false;
        };
        let Some(i) = self.index_of_id(id) else {
            self.preview = None;
            return true;
        };
        if self.is_dirty(i) {
            self.preview = None;
            self.sync_tabs();
            return true;
        }
        false
    }

    /// 탭 본체 클릭 기록 — 같은 탭을 `dblclick_ms` 안에 다시 클릭했으면 true(그러면 기록을 비운다 = 세 번째는 새 시작).
    fn note_tab_click(&mut self, i: usize, now: Instant) -> bool {
        let dbl = matches!(self.last_tab_click, Some((j, t0)) if j == i && now.duration_since(t0).as_millis() < self.dblclick_ms);
        self.last_tab_click = if dbl { None } else { Some((i, now)) };
        dbl
    }

    /// 조정값 주입(T-66 · 기동 때 한 번 · 비노출 설정 `editor.*`).
    pub(crate) fn set_tuning(&mut self, t: EditorTuning) {
        self.tuning = t;
    }

    pub(crate) fn set_dblclick_ms(&mut self, ms: u128) {
        self.dblclick_ms = ms.max(1);
    }

    /// 탭 `i`가 미리보기 탭이면 정식 탭으로 승격(표식 제거) — 승격했으면 true.
    pub(crate) fn promote_tab(&mut self, i: usize) -> bool {
        if self.preview_id() == Some(self.tab_id(i)) {
            self.preview = None;
            self.sync_tabs();
            return true;
        }
        false
    }

    /// 이 경로를 연 탭이 있으면 정식 탭으로(미리보기였으면 승격) 전환 — 있었으면 true(더블클릭 · Enter).
    pub(crate) fn promote_path(&mut self, path: &Path) -> bool {
        let Some(i) = self.path_tab(path) else {
            return false;
        };
        if self.preview == Some(self.tab_id(i)) {
            self.preview = None;
        }
        self.switch(i);
        true
    }

    /// 이 경로를 연 탭.
    pub(crate) fn path_tab(&self, path: &Path) -> Option<usize> {
        self.paths.iter().position(|p| p.as_deref() == Some(path))
    }

    /// **적재 자리 탭**을 만들고 활성으로 한다 — 비어 있음 · 읽기 전용 · 경로 없음. 돌려주는 값 = 탭 id.
    pub(crate) fn begin_load_tab(&mut self, name: &str) -> u64 {
        self.new_tab(Some(name.to_string()));
        let i = self.active;
        let id = self.ids[i];
        self.bufs[i].set_read_only(true);
        self.loading.insert(id);
        self.sync_tabs();
        id
    }

    /// 적재 중인 탭인가.
    #[cfg(test)]
    pub(crate) fn is_loading_id(&self, id: u64) -> bool {
        self.loading.contains(&id)
    }

    /// 활성 탭이 적재 중인가(호스트: 진행 막을 그릴지 · Esc = 취소).
    pub(crate) fn active_loading(&self) -> bool {
        self.loading.contains(&self.active_id())
    }

    /// 적재가 끝난 본문을 자리 탭에 **옮겨 넣는다**(활성 탭을 바꾸지 않는다 — 사용자가 다른 탭에서 일하고 있을 수 있다).
    /// `path` = None이면 경로 없는 읽을거리("앞부분만") · `like` = 구문을 고를 파일 이름. 탭이 이미 닫혔으면 `None`.
    pub(crate) fn fill_loaded(
        &mut self,
        id: u64,
        path: Option<&Path>,
        title: &str,
        like: &str,
        prep: PreparedText,
        eol: Eol,
    ) -> Option<usize> {
        self.loading.remove(&id);
        let i = self.index_of_id(id)?;
        let syntax = self.syntax_for_title(like);
        let (focused, bounds) = (self.bufs[i].is_focused(), self.bufs[i].bounds());
        // 단계를 **먼저** 정한다(글자 수·줄 수는 준비본이 이미 안다 — 다시 세지 않는다). 큰 파일이면 저장본 사본(파일 크기)과
        //   줄 변경 기준선을 아예 만들지 않는다(적재 피크 메모리).
        let level = self.level_for(prep.len_bytes(), prep.lines());
        let saved = if level == 0 {
            prep.text().into_owned()
        } else {
            String::new()
        };
        let mut tb = self.make_box("", &syntax);
        tb.set_prepared(prep);
        tb.mark_saved();
        tb.set_focused(focused);
        if let Some((ts, sp)) = self.indents.get(i).copied().flatten() {
            tb.set_indent(ts, sp);
        }
        let mut inv = Invalidations::default();
        tb.set_bounds(bounds, &mut inv);
        self.bufs[i] = tb;
        self.read_only.remove(&id);
        self.syntax[i] = syntax;
        self.titles[i] = title.to_string();
        self.paths[i] = path.map(Path::to_path_buf);
        self.saved[i] = saved;
        self.dirty_cache.borrow_mut().remove(&id);
        self.eol[i] = eol;
        self.saved_eol[i] = eol;
        if level == 0 {
            self.large.remove(&id);
            self.refresh_baseline(i);
        } else {
            self.large.insert(id, (level, false));
        }
        self.enforce_large();
        self.sync_tabs();
        Some(i)
    }

    /// **안내 탭**(파일 없는 읽을거리 · 확장 상세 등) — 같은 제목의 경로 없는 탭이 있으면 그 탭의 내용을 바꾸고, 없으면
    /// 새 탭. 내용은 "저장된 상태"로 둔다(닫을 때 저장을 묻지 않게 · 사용자 09-19 확장 패널 "선택하면 상세").
    /// 돌려주는 값 = 새 탭을 만들었는가(호스트가 그 탭을 **No connection**으로 둔다 — 읽을거리에 DB 연결은 필요 없다).
    /// `like` = 구문을 고를 파일 이름(디스크 내용 보기 = 원래 파일의 구문) · `None` = Plain Text.
    pub(crate) fn open_info_tab_like(
        &mut self,
        title: &str,
        text: &str,
        like: Option<&str>,
    ) -> bool {
        let found =
            (0..self.titles.len()).find(|&i| self.titles[i] == title && self.paths[i].is_none());
        match found {
            Some(i) => self.switch(i),
            None => self.new_tab(Some(title.to_string())),
        }
        let i = self.active;
        // 읽을거리는 SQL이 아니다 — **Plain Text** 구문으로(키워드 색·괄호 규칙 없음 · 사용자 09-19 "and/in/to가 칠해진다").
        let syntax = match like {
            Some(name) => self.syntax_for_title(name),
            None => self
                .registry
                .get("Plain Text")
                .unwrap_or_else(|| Rc::new(SyntaxSpec::plain())),
        };
        let focused = self.cur().is_focused();
        let mut tb = self.make_box(text, &syntax);
        tb.set_focused(focused);
        let mut inv = Invalidations::default();
        tb.set_bounds(self.editor_bounds(), &mut inv);
        // 읽을거리는 **1행 1열**에서 시작(사용자 10-07 "디스크 보기가 맨 뒤로 가 있다" · 객체 소스 BOF 처방 09-26과 같음).
        tb.goto_line(1);
        self.bufs[i] = tb;
        self.syntax[i] = syntax;
        self.saved[i] = text.to_string();
        // 저장 상태의 줄끝도 지금 것으로(종전엔 `is_dirty`의 줄끝 비교에 걸려 정보 탭이 ●를 달았다 · 협업 bin61 관찰).
        if let (Some(e), Some(se)) = (self.eol.get(i).copied(), self.saved_eol.get_mut(i)) {
            *se = e;
        }
        self.dirty_cache.borrow_mut().remove(&self.tab_id(i));
        self.refresh_baseline(i);
        self.sync_tabs();
        found.is_none()
    }

    /// 방금 읽은 탭에 되돌리기 기록을 들인다(docs/60 D-129) — 들인 단계 수(본문이 기록과 다르면 0).
    pub(crate) fn import_history(&mut self, i: usize, bytes: &[u8]) -> usize {
        let Some(b) = self.bufs.get_mut(i) else {
            return 0;
        };
        if !b.import_history(bytes) {
            return 0;
        }
        self.dirty_cache.borrow_mut().remove(&self.ids[i]);
        b.history_stats().0
    }

    /// 되돌리기 묶음의 정지 기준(ms)과 거대 편집 확인 기준(바이트) — 전 탭 + 새 탭(docs/60 D-130·131).
    /// 다중 선택 구간 수 상한 → 전 탭(docs/72 §2).
    pub(crate) fn set_max_regions(&mut self, n: usize) {
        self.max_regions = n;
        for b in &mut self.bufs {
            b.set_max_regions(n);
        }
    }

    pub(crate) fn set_undo_rules(&mut self, group_ms: u64, giant_bytes: usize) {
        self.undo_group_ms = group_ms;
        self.undo_giant = giant_bytes;
        for b in &mut self.bufs {
            b.set_undo_group_pause_ms(group_ms);
            b.set_giant_edit_limit(giant_bytes);
        }
    }

    /// 되돌리기 바이트 예산(설정 `editor.undo_budget_mb`) — 전 탭 + 새 탭.
    pub(crate) fn set_undo_budget(&mut self, bytes: usize) {
        self.undo_budget = bytes;
        for b in &mut self.bufs {
            b.set_history_budget(bytes);
        }
    }

    /// 메모리 회수: **보이지 않는 탭**의 그리기 캐시(본문 문자열·줄 표·행 폭·구문 상태·미니맵 픽셀)를 놓는다 — 다시 보면
    /// 다시 만들어진다. 돌려주는 값 = 놓은 탭 수.
    pub(crate) fn release_inactive_caches(&mut self) -> usize {
        let active = self.active;
        let mut n = 0;
        for (i, b) in self.bufs.iter().enumerate() {
            if i != active {
                b.release_caches();
                n += 1;
            }
        }
        n
    }

    // ───────────── 큰 파일 모드 · 읽기 전용(docs/59 §4) ─────────────

    /// 자체 캡처용(기동 명령 `tab.drag_demo`): 활성 탭을 잡아 오른쪽으로 조금 끈 **상태로 둔다** — 드래그 고스트·자리 표시를
    /// OS 입력 주입 없이 찍으려고(컨트롤에 직접 사건을 준다 · 격리 실행에서만 쓴다).
    pub(crate) fn capture_drag_demo(&mut self) {
        let i = self.active;
        let Some(r) = self.tabs.tab_rect(i) else {
            return;
        };
        let mut inv = Invalidations::default();
        self.tabs.begin_drag(i, r.x + 12, r.y + r.h / 2);
        self.tabs.on_event(
            &InputEvent::MouseMove {
                // 마지막 탭은 왼쪽으로(오른쪽은 띠 끝에 막혀 고스트가 제자리와 겹친다).
                x: if i + 1 == self.bufs.len() {
                    r.x + 12 - r.w / 3
                } else {
                    r.x + 12 + r.w / 3
                },
                y: r.y + r.h / 2,
            },
            &mut inv,
        );
    }

    /// 편집기 탭의 rect(탭 줄 · 보이지 않으면 None) — 이름 바꾸기 상자가 그 탭에 붙는다.
    pub(crate) fn tab_rect(&self, i: usize) -> Option<nexa_ctl::geom::Rect> {
        self.tabs.tab_rect(i)
    }

    /// 단계 기준(설정 `file.large_l1_mb`/`_lines` · `file.large_l2_mb`/`_lines` · 0 = 그 기준 끔).
    pub(crate) fn set_large_cfg(&mut self, cfg: [(usize, usize); 2]) {
        self.large_cfg = cfg;
    }

    /// 단계별 기능 제한 기준(설정 `file.large_ext_level` · `file.large_syntax_level`) — 바뀌면 전 탭에 다시 맞춘다.
    pub(crate) fn set_large_feature_levels(&mut self, ext: u8, syntax: u8) {
        if self.large_feature_levels == (ext, syntax) {
            return;
        }
        self.large_feature_levels = (ext, syntax);
        // 기준이 느슨해졌을 수 있다 → 큰 탭의 기능을 전역 설정대로 되돌린 뒤 새 기준으로 다시 줄인다.
        for i in 0..self.bufs.len() {
            if self.large.contains_key(&self.ids[i]) {
                self.restore_large_features(i);
            }
        }
        self.enforce_large();
    }

    /// 큰 파일 모드가 줄였던 **확장 효과 · 구문 강조**를 전역 설정대로 되돌린다(강제로 켜기 · 기준 변경 · 단계가 내려갔을 때).
    fn restore_large_features(&mut self, i: usize) {
        let syntax = self.syntax[i].clone();
        let opts = self.bracket_opts.clone();
        let b = &mut self.bufs[i];
        b.set_highlighter(Some(syntax));
        if let Some(o) = opts {
            b.set_bracket_opts(o);
        }
    }

    /// 본문 크기로 단계를 정한다(0 = 보통 · 1 = L1 · 2 = L2).
    fn level_for(&self, bytes: usize, lines: usize) -> u8 {
        let over = |(b, l): (usize, usize)| (b > 0 && bytes >= b) || (l > 0 && lines >= l);
        if over(self.large_cfg[1]) {
            2
        } else if over(self.large_cfg[0]) {
            1
        } else {
            0
        }
    }

    /// 탭의 단계를 지금 본문으로 다시 정하고 기능을 맞춘다(읽은 직후 · 저장 직후). 돌려주는 값 = 새 단계.
    pub(crate) fn reclassify(&mut self, i: usize) -> u8 {
        let Some(b) = self.bufs.get(i) else { return 0 };
        // 버퍼가 아는 값 그대로(UTF-8 바이트 · 줄 수) — 다시 세지 않는다.
        let level = self.level_for(b.buf().len_bytes(), b.buf().line_count());
        let id = self.tab_id(i);
        let before = self.large.get(&id).map_or(0, |x| x.0);
        let forced = self.large.get(&id).is_some_and(|x| x.1);
        if level == 0 {
            self.large.remove(&id);
        } else {
            self.large.insert(id, (level, forced));
        }
        // 저장 뒤 파일이 작아져 단계가 내려갔으면 줄였던 확장 효과·구문 강조를 되돌린다(종전에는 닫았다 열어야 돌아왔다).
        if level < before {
            self.restore_large_features(i);
        }
        self.enforce_large();
        level
    }

    /// 활성 탭의 (단계, 강제로 켬).
    pub(crate) fn active_large(&self) -> (u8, bool) {
        self.large
            .get(&self.active_id())
            .copied()
            .unwrap_or((0, false))
    }

    /// 탭이 큰 파일 모드로 **동작 중**인가(단계 ≥ 1 이고 강제로 켜지 않음) — 호스트가 자동 병합·저장본 비교를 건너뛸 때 본다.
    pub(crate) fn is_large(&self, i: usize) -> bool {
        self.large
            .get(&self.tab_id(i))
            .is_some_and(|&(l, forced)| l > 0 && !forced)
    }

    /// "기능 강제로 켜기" 토글(활성 탭) — 돌려주는 값 = 켠 뒤의 상태(단계 0이면 None).
    pub(crate) fn toggle_large_force(&mut self) -> Option<bool> {
        let id = self.active_id();
        let e = self.large.get_mut(&id)?;
        e.1 = !e.1;
        let on = e.1;
        // 강제로 켜면 전역 설정대로 되돌린다(상자를 다시 꾸미는 대신 설정값을 다시 넣는다).
        let i = self.active;
        let (mm, occ) = (self.minimap.0, self.occurrence_hl);
        let syntax = self.syntax[i].clone();
        if on {
            let b = &mut self.bufs[i];
            b.set_minimap(mm);
            b.set_occurrence_highlight(occ);
            b.set_highlighter(Some(syntax));
            if let Some(o) = self.bracket_opts.clone() {
                self.bufs[i].set_bracket_opts(o);
            }
            self.refresh_baseline(i);
        }
        self.enforce_large();
        Some(on)
    }

    /// 큰 파일 탭의 기능 축소를 적용한다 — 전역 설정이 바뀌어 전 탭에 다시 들어간 뒤에도 부른다.
    /// L1: 미니맵 · 선택어 강조 · 줄 변경 기준선 끔(+ 저장본 사본을 버린다 — 더러움은 저장 지점으로 O(1)).
    /// L2: + 구문 강조 끔(Plain). **확장 효과**(괄호 색·짝 표·짝 없음 표시 — Rainbow Pairs 등)와 **구문 강조**를 끄는 단계는 설정이
    /// 정한다(`file.large_ext_level` 기본 L1 · `file.large_syntax_level` 기본 L2 · 사용자 09-21).
    fn enforce_large(&mut self) {
        let (ext_at, syntax_at) = self.large_feature_levels;
        for i in 0..self.bufs.len() {
            let Some(&(level, forced)) = self.large.get(&self.ids[i]) else {
                continue;
            };
            if level == 0 || forced {
                continue;
            }
            let b = &mut self.bufs[i];
            b.set_minimap(false);
            // 접기(wrap)는 전 줄 폭 측정이라 큰 파일은 끈다(미니맵과 같은 이유 · 11-10).
            b.set_wrap(false);
            b.set_occurrence_highlight(false);
            b.set_baseline(None);
            if feature_limited(level, syntax_at) {
                b.set_highlighter(None);
            }
            if feature_limited(level, ext_at) {
                let base = self.bracket_opts.clone().unwrap_or_default();
                self.bufs[i].set_bracket_opts(large_bracket_opts(&base));
            }
            // 저장본 사본(파일 크기만큼)을 놓는다 — `is_dirty`는 큰 탭에서 저장 지점만 본다.
            if !self.saved[i].is_empty() {
                self.saved[i] = String::new();
                self.dirty_cache.borrow_mut().remove(&self.ids[i]);
            }
        }
    }

    /// 읽기 전용 지정/해제.
    pub(crate) fn set_read_only(&mut self, i: usize, on: bool) {
        let Some(b) = self.bufs.get_mut(i) else {
            return;
        };
        b.set_read_only(on);
        let id = self.ids[i];
        if on {
            self.read_only.insert(id);
        } else {
            self.read_only.remove(&id);
        }
        self.sync_tabs();
    }

    pub(crate) fn active_read_only(&self) -> bool {
        self.read_only.contains(&self.active_id())
    }

    /// 그 탭이 읽기 전용인가(안내 탭 · 앞부분 탭 · 읽기 전용 열기).
    pub(crate) fn is_read_only(&self, i: usize) -> bool {
        self.ids
            .get(i)
            .is_some_and(|id| self.read_only.contains(id))
    }

    /// **뷰 탭 열기** — 같은 열쇠의 탭이 있으면 그 탭으로, 없으면 새 탭(본문은 빈 글 · 저장된 상태라 닫을 때 묻지 않는다).
    /// 돌려주는 값 = 새로 만들었는가.
    pub(crate) fn open_view_tab(&mut self, key: &str, title: &str) -> bool {
        let found = self
            .view_tabs
            .iter()
            .find(|(_, k)| k.as_str() == key)
            .and_then(|(id, _)| self.index_of_id(*id));
        let created = match found {
            Some(i) => {
                self.switch(i);
                if self.titles[i] != title {
                    self.titles[i] = title.to_string();
                    self.sync_tabs();
                }
                false
            }
            None => {
                self.new_tab(Some(title.to_string()));
                let id = self.active_id();
                self.view_tabs.insert(id, key.to_string());
                true
            }
        };
        // ★ 뷰 탭 본문은 늘 비어 있고 **읽기 전용**(사용자 10-07 "확장 탭에 SQL이 저장돼 있음" = 상세 데이터가 없는 순간 일반 편집기로
        //   그려져 붙여 넣기가 들어갔다) — 들어온 글은 비우고 저장 상태로(닫을 때 묻지 않게).
        let i = self.active;
        if let Some(tb) = self.bufs.get_mut(i) {
            tb.set_read_only(false);
            if !tb.text().is_empty() {
                tb.set_text("");
            }
            tb.mark_saved();
        }
        self.set_read_only(i, true);
        // 뷰 열쇠는 탭을 만든 뒤에 붙는다 → 열쇠에 따라 갈리는 탭 줄 색·배지를 다시 맞춘다.
        self.sync_badges();
        created
    }

    /// 뷰 탭 본문에 **보여 주기만 하는** 글을 넣는다(읽기 전용 · 저장된 상태 유지 — 닫을 때 묻지 않는다). 못 찾은 탭의 자리 탭이
    /// 프로젝트 파일에 보관된 미저장 본문을 보일 때(T-172 (C) · D-189). 같은 열쇠로 `open_view_tab`을 다시 부르면 비워진다.
    pub(crate) fn set_view_text(&mut self, i: usize, text: &str) {
        if !self.is_view_tab(i) {
            return;
        }
        if let Some(tb) = self.bufs.get_mut(i) {
            tb.set_read_only(false);
            tb.set_text(text);
            tb.mark_saved();
        }
        self.set_read_only(i, true);
    }

    /// ★ AI 세션 탭(사용자 11-12 "편집기 탭과 같은 기준" = 1클릭 미리보기 · 더블클릭 고정): 뷰 탭을 **미리보기/고정**으로 연다 —
    ///   이미 열려 있으면 그 탭으로(고정 요청이면 승격) · 미리보기 요청이면 살아 있는 미리보기 탭을 **재사용**(파일 미리보기였어도
    ///   이 뷰로 바꾼다) · 없으면 새 탭(미리보기면 미리보기 슬롯으로).
    pub(crate) fn open_view_tab_preview(&mut self, key: &str, title: &str, pinned: bool) {
        let found = self
            .view_tabs
            .iter()
            .find(|(_, k)| k.as_str() == key)
            .and_then(|(id, _)| self.index_of_id(*id));
        if let Some(i) = found {
            self.switch(i);
            if self.titles[i] != title {
                self.rename_tab(i, title);
            }
            if pinned {
                self.promote_tab(i);
            }
            return;
        }
        if !pinned {
            if let Some(i) = self.reuse_preview_tab(title) {
                let id = self.tab_id(i);
                self.paths[i] = None;
                self.set_doc_object(id, None);
                self.view_tabs.insert(id, key.to_string());
                if let Some(tb) = self.bufs.get_mut(i) {
                    tb.set_read_only(false);
                    if !tb.text().is_empty() {
                        tb.set_text("");
                    }
                    tb.mark_saved();
                }
                self.set_read_only(i, true);
                self.sync_tabs();
                return;
            }
        }
        self.open_view_tab(key, title);
        let id = self.active_id();
        if pinned {
            let i = self.active;
            self.promote_tab(i);
        } else {
            self.set_preview_id(Some(id));
        }
    }

    /// ★ 지금 앞에 있는 뷰 탭의 열쇠를 바꾼다(11-15 · AI 채팅 탭에서 `/clear`·새 대화 = 그 탭이 새 세션을 가리키게 —
    /// 종전에는 열쇠가 옛 세션으로 남아 그리기마다 옛 세션으로 되돌아갔다). 같은 열쇠의 탭이 따로 있으면 그 탭으로 간다
    /// (열쇠 중복 금지). 지금 탭이 뷰 탭이 아니면 아무것도 하지 않는다.
    pub(crate) fn rekey_active_view(&mut self, key: &str, title: &str) {
        let id = self.active_id();
        if !self.view_tabs.contains_key(&id) {
            return;
        }
        if self
            .view_tabs
            .iter()
            .any(|(other, k)| *other != id && k.as_str() == key)
        {
            self.open_view_tab(key, title);
            return;
        }
        self.view_tabs.insert(id, key.to_string());
        let i = self.active;
        if self.titles[i] != title {
            self.rename_tab(i, title);
        }
    }

    /// 열쇠가 맞는 뷰 탭의 제목 갱신(세션 제목이 첫 메시지로 정해질 때 · 이름 바꾸기).
    pub(crate) fn set_view_title(&mut self, key: &str, title: &str) {
        let found = self
            .view_tabs
            .iter()
            .find(|(_, k)| k.as_str() == key)
            .and_then(|(id, _)| self.index_of_id(*id));
        if let Some(i) = found {
            if self.titles[i] != title {
                self.rename_tab(i, title);
            }
        }
    }

    /// 열쇠가 맞는 뷰 탭의 미저장 점(적용 안 한 변경이 있다)을 켜고 끈다 — 탭 줄은 `refresh_dirty`가 다음 틱에 맞춘다.
    pub(crate) fn set_view_dirty(&mut self, key: &str, on: bool) {
        let id = self
            .view_tabs
            .iter()
            .find(|(_, k)| k.as_str() == key)
            .map(|(id, _)| *id);
        if let Some(id) = id {
            if on {
                self.view_dirty.insert(id);
            } else {
                self.view_dirty.remove(&id);
            }
            self.refresh_dirty();
        }
    }

    /// 탭 `i`가 뷰 탭이면 그 열쇠(`ext:<id>` …) — 프로젝트 파일에 저장해 다시 열 때 같은 뷰로 복원(사용자 09-30).
    pub(crate) fn view_key_of(&self, i: usize) -> Option<String> {
        self.view_tabs.get(&self.tab_id(i)).cloned()
    }

    /// 활성 탭이 뷰 탭(확장 상세 등 · 본문 없음)인가.
    pub(crate) fn is_view_tab_active(&self) -> bool {
        self.view_tabs.contains_key(&self.active_id())
    }

    /// 이 제목의 안내 탭(경로 없음)이 열려 있는가(포맷 미리보기 갱신 판정 · docs/95).
    pub(crate) fn has_info_tab(&self, title: &str) -> bool {
        (0..self.titles.len()).any(|i| self.titles[i] == title && self.paths[i].is_none())
    }

    /// 활성 탭이 뷰 탭이면 그 열쇠.
    /// ★ 열쇠 접두가 맞는 뷰 탭 전부 **강제** 닫기(사용자 09-28 "확장 관리자를 끄면 확장 관련 탭 모두 닫기") — 뷰 탭은 본문이 없어 물을 것이 없다.
    /// 반환 = 닫은 수.
    pub(crate) fn close_view_tabs(&mut self, key_prefix: &str) -> usize {
        let ids: Vec<u64> = self
            .view_tabs
            .iter()
            .filter(|(_, k)| k.starts_with(key_prefix))
            .map(|(id, _)| *id)
            .collect();
        let mut n = 0;
        for id in ids {
            if let Some(i) = self.index_of_id(id) {
                self.close_tab_forced(i);
                n += 1;
            }
            self.view_tabs.remove(&id);
        }
        n
    }

    pub(crate) fn active_view(&self) -> Option<&str> {
        self.view_tabs.get(&self.active_id()).map(String::as_str)
    }

    /// ★ T-167 B5: 객체 소스 탭의 문서 열쇠 등록/해제.
    pub(crate) fn set_doc_object(&mut self, id: u64, key: Option<nsql_bookmarks::DocKey>) {
        match key {
            Some(k) => {
                self.doc_objects.insert(id, k);
            }
            None => {
                self.doc_objects.remove(&id);
            }
        }
    }

    pub(crate) fn doc_object(&self, id: u64) -> Option<&nsql_bookmarks::DocKey> {
        self.doc_objects.get(&id)
    }

    /// 닫힌 탭의 뷰 등록을 정리한다(호스트 틱).
    pub(crate) fn reap_views(&mut self) {
        let alive = &self.ids;
        self.view_tabs.retain(|id, _| alive.contains(id));
        self.view_dirty.retain(|id| alive.contains(id));
        self.doc_objects.retain(|id, _| alive.contains(id));
        self.large.retain(|id, _| alive.contains(id));
        self.read_only.retain(|id| alive.contains(id));
        self.loading.retain(|id| alive.contains(id));
    }

    // ───────────── 외부 파일 변경(docs/58 · T-140) ─────────────

    /// 확인 띠 자리(물리 px) — 바뀌었으면 다시 배치하고 true.
    pub(crate) fn set_top_inset(&mut self, px: i32) -> bool {
        if self.top_inset == px {
            return false;
        }
        self.top_inset = px;
        let mut inv = Invalidations::default();
        self.layout(&mut inv);
        true
    }

    /// 확인 띠가 놓일 자리(탭 줄 바로 아래 · 본문 위).
    pub(crate) fn banner_rect(&self) -> Rect {
        let ed = self.editor_bounds();
        Rect::new(ed.x, ed.y - self.top_inset, ed.w, self.top_inset)
    }

    pub(crate) fn index_of_id(&self, id: u64) -> Option<usize> {
        self.ids.iter().position(|x| *x == id)
    }

    /// 파일에 묶인 탭들 — (탭 id, 경로).
    pub(crate) fn files(&self) -> Vec<(u64, PathBuf)> {
        (0..self.ids.len())
            .filter_map(|i| Some((self.ids[i], self.paths[i].clone()?)))
            .collect()
    }

    /// 탭의 (버퍼 본문, 기준 = 마지막으로 읽거나 저장한 본문, 인코딩, 줄끝).
    pub(crate) fn snapshot(&self, i: usize) -> Option<(String, &str, &str, Eol)> {
        Some((
            self.bufs.get(i)?.text(),
            self.saved.get(i)?.as_str(),
            self.encs.get(i)?.as_str(),
            *self.eol.get(i)?,
        ))
    }

    /// 외부 내용 반영: `buf` = 버퍼에 넣을 본문(`None` = 버퍼는 그대로 · 기준만) · `base` = 새 기준(디스크 본문).
    /// 버퍼 교체는 **되돌리기 한 단계**(달라진 가운데만 · 캐럿 유지). 줄끝·인코딩이 주어지면 저장 기준까지 맞춘다.
    pub(crate) fn apply_external(
        &mut self,
        i: usize,
        buf: Option<&str>,
        base: &str,
        eol: Option<Eol>,
        enc: Option<&str>,
    ) {
        if i >= self.bufs.len() {
            return;
        }
        if let Some(text) = buf {
            let mut inv = Invalidations::default();
            self.bufs[i].replace_all_undoable(text, &mut inv);
        }
        self.saved[i] = base.to_string();
        // 버퍼가 새 기준과 같아졌으면(다시 읽기 · 같은 수정) 그 상태가 저장 지점이다 — 병합은 더러운 채로 남는다.
        if self.bufs[i].buf().eq_str(base) {
            self.bufs[i].mark_saved();
        }
        if let Some(eol) = eol {
            self.eol[i] = eol;
            self.saved_eol[i] = eol;
        }
        if let Some(enc) = enc {
            self.encs[i] = enc.to_string();
        }
        self.dirty_cache.borrow_mut().remove(&self.tab_id(i));
        self.refresh_baseline(i);
        self.sync_tabs();
    }

    /// ★ 다른 인스턴스의 본문 반영(프로젝트 동기화 · 67 §9): 버퍼만 **되돌리기 한 단계**로 바꾼다(캐럿 유지) — 저장 기준(디스크 본문)은
    ///   그대로라 파일 탭은 "디스크 대비 미저장"으로 남는다(저쪽에서도 미저장이던 편집). 바뀌었으면 true.
    pub(crate) fn apply_synced(&mut self, i: usize, text: &str) -> bool {
        if i >= self.bufs.len() {
            return false;
        }
        let mut inv = Invalidations::default();
        let changed = self.bufs[i].replace_all_undoable(text, &mut inv);
        self.dirty_cache.borrow_mut().remove(&self.tab_id(i));
        self.sync_tabs();
        changed
    }

    /// 활성 탭을 `path`에 저장한 뒤 — 경로·제목·스냅샷 갱신(구문은 새 확장자 기준).
    pub(crate) fn mark_saved(&mut self, path: &Path) {
        let i = self.active;
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        // 사용자가 바꾼 이름은 저장해도 유지(구문은 파일 이름으로 다시 판정 · 09-28).
        let keep = self.custom_titles.contains(&self.tab_id(i));
        if self.titles[i] != name {
            if !keep {
                self.titles[i] = name.clone();
            }
            let syntax = self.syntax_for_title(&name);
            self.cur_mut().set_highlighter(Some(syntax.clone()));
            self.syntax[i] = syntax;
        }
        self.paths[i] = Some(path.to_path_buf());
        self.cur_mut().mark_saved();
        self.dirty_cache.borrow_mut().remove(&self.tab_id(i));
        self.saved_eol[i] = self.eol[i];
        // 단계를 먼저 정한다 — 큰 파일이면 저장본 사본(파일 크기)을 만들었다 버리지 않고 아예 안 만든다.
        if self.reclassify(i) == 0 || !self.is_large(i) {
            self.saved[i] = self.cur().text();
            self.refresh_baseline(i);
        }
        self.sync_tabs();
    }

    /// 표시 제목(더러우면 `*` 접두) — 탭 바에 바뀐 것만 보낸다. 바뀌었으면 true(호스트가 다시 그린다).
    pub(crate) fn refresh_dirty(&mut self) -> bool {
        let shown: Vec<String> = (0..self.titles.len())
            .map(|i| self.shown_title(i))
            .collect();
        // 점(●)도 비교 — `is_unsaved`는 저장 지점이면 O(1) · 편집 뒤엔 세대당 1회 본문 비교(캐시).
        let dirty: Vec<bool> = (0..self.titles.len())
            .map(|i| self.is_unsaved(i) || self.view_dirty.contains(&self.tab_id(i)))
            .collect();
        if shown == self.shown_titles && dirty == self.shown_dirty {
            return false;
        }
        self.sync_tabs();
        // 더러움이 바뀌면 줄 색·이름 색도(미저장 ↔ 저장됨 · 09-28).
        self.sync_badges();
        true
    }

    fn shown_title(&self, i: usize) -> String {
        // 미저장 표시는 닫기 자리의 **점**(Sublime식 · 09-28) — 제목 앞 `*`는 더 붙이지 않는다(사용자 09-28).
        // 미리보기 탭도 제목은 그대로 — 표시는 **색**(상단 줄·닫기 표시 = 미리보기색 · 09-28 사용자 "색으로 대체했으니 앞 표시 제거").
        let base = self.titles[i].clone();
        // 읽기 전용 탭 표식(큰 파일 보기 · 일부만 열기) — ★ 확장 보기 탭(`ext:`)은 늘 읽기 전용이라 표식 없음(사용자 10-20) · 구조 편집기 탭(`tbl:`)은 본문 상자만 읽기 전용이고 탭은 편집 화면이다.
        let ext_view = self.view_tabs.get(&self.tab_id(i)).is_some_and(|k| {
            k.starts_with("ext:") || k.starts_with("ai.") || k.starts_with("tbl:")
        });
        let base = if self.loading.contains(&self.tab_id(i)) {
            format!("{base} …")
        } else if self.read_only.contains(&self.tab_id(i)) && !ext_view {
            format!("{base} [RO]")
        } else {
            base
        };
        // 실행 중 탭 = 제목 앞 ▶(T-108 · 사용자 09-17).
        let base = if self.running.contains(&self.tab_id(i)) {
            format!("▶ {base}")
        } else {
            match self.done_marks.get(&self.tab_id(i)) {
                Some(true) => format!("✓ {base}"),
                Some(false) => format!("✗ {base}"),
                None => base,
            }
        };
        // 미커밋 배지(수동 커밋 · n>0일 때만 · DR-30): count `●3` · dot `●` · 오래되면 `⚠`.
        match self.tx_badges.get(&self.tab_id(i)) {
            Some(&(n, stale)) if n > 0 && self.tx_badge_mode != "off" => {
                let mark = if stale { '⚠' } else { '●' };
                if self.tx_badge_mode == "dot" {
                    format!("{base} {mark}")
                } else {
                    format!("{base} {mark}{n}")
                }
            }
            _ => base,
        }
    }

    /// 미커밋 배지 갱신(호스트 · 탭 id → (문장 수, 오래됨)).
    pub(crate) fn set_tx_badges(&mut self, badges: HashMap<u64, (usize, bool)>, mode: &str) {
        self.tx_badges = badges;
        self.tx_badge_mode = mode.to_string();
    }

    /// 미커밋 탭 닫기 요청(탭 바 × · 1회성) — 호스트가 Commit/Rollback을 물은 뒤 닫는다.
    pub(crate) fn take_tx_close_request(&mut self) -> Option<usize> {
        self.tx_close_req.take()
    }

    /// 방금 닫힌 탭의 종류(1회성) — 틱마다 호스트가 꺼낸다(닫힘이 활성 탭을 바꾸지 않았으면 그냥 버려진다).
    pub(crate) fn take_closed_kind(&mut self) -> Option<ClosedKind> {
        self.closed_kind.take()
    }

    /// 탭 이동 기록 설정(설정 ▸ 탭 동작): 끄면 기록을 비운다 · 상한을 줄이면 오래된 것부터 버린다.
    pub(crate) fn set_tab_history_cfg(
        &mut self,
        on: bool,
        max: usize,
        use_on_close: bool,
        prev: bool,
    ) {
        self.hist_on = on;
        self.hist_max = max.max(1);
        self.hist_close = use_on_close;
        self.close_prev = prev;
        if !on {
            self.hist.clear();
        }
        while self.hist.len() > self.hist_max {
            self.hist.pop_front();
        }
        // 켜는 순간의 활성 탭부터 기록.
        self.note_active();
    }

    /// 지금 활성 탭을 기록 끝으로(이미 끝이면 그대로 · 상한 초과 = 앞에서 버림).
    fn note_active(&mut self) {
        if !self.hist_on || self.bufs.is_empty() {
            return;
        }
        let id = self.active_id();
        if self.hist.back() == Some(&id) {
            return;
        }
        self.hist.retain(|x| *x != id);
        self.hist.push_back(id);
        while self.hist.len() > self.hist_max {
            self.hist.pop_front();
        }
    }

    /// 이동 기록(오래된 것 → 최근 · 자체 시험 `editor.tabhist:`): (id, 제목).
    pub(crate) fn tab_history(&self) -> Vec<(u64, String)> {
        self.hist
            .iter()
            .filter_map(|id| self.index_of_id(*id).map(|i| (*id, self.titles[i].clone())))
            .collect()
    }

    /// 탭 닫기(확인 없이 · 미커밋 확인을 이미 거친 뒤).
    pub(crate) fn close_tab_confirmed(&mut self, i: usize) {
        self.tx_badges.remove(&self.tab_id(i));
        self.close_tab(i);
    }

    /// 저장하지 않은 탭을 닫으려 했다(탭 번호) — 호스트가 꺼내 묻는다.
    pub(crate) fn take_save_close_request(&mut self) -> Option<usize> {
        self.save_close_req.take()
    }

    /// ★ 처음 실행 상태로(프로젝트 닫기 · 사용자 09-23 "전체 상태를 저장하고 닫은 뒤 기본 편집 탭 1개만"): 동시 편집 해제 →
    /// 탭 전부 **강제** 닫기(상태는 호스트가 프로젝트 파일·스냅숏에 이미 담았다) → 남은 마지막 탭은 빈 `Script_1`(번호 1부터) ·
    /// 미리보기 없음. 미커밋 트랜잭션이 있는 탭은 닫지 않고 남긴다(그건 트랜잭션 확인 흐름의 몫).
    pub(crate) fn reset_to_initial(&mut self) {
        self.end_split();
        self.close_forced = true;
        for i in (0..self.bufs.len()).rev() {
            if self.bufs.len() > 1 {
                self.close_tab(i);
            }
        }
        self.counter = 0;
        if self.bufs.len() == 1 {
            self.close_tab(0); // 마지막 탭 = 비우기 + `Script_1`
        }
        self.close_forced = false;
        self.tx_close_req = None;
        self.save_close_req = None;
        self.preview = None;
        self.hist.clear();
    }

    /// 저장 여부를 **이미 물은 뒤** 닫는다(저장했거나 · 버리기로 했다).
    pub(crate) fn close_tab_forced(&mut self, i: usize) {
        self.close_forced = true;
        self.close_tab(i);
        self.close_forced = false;
    }

    /// 종전의 2단 닫기(설정 `editor.close_unsaved = twice`): 같은 탭을 3초 안에 다시 닫으면 버린다.
    pub(crate) fn close_tab_two_step(&mut self, i: usize) {
        let again = matches!(self.pending_close, Some((j, t)) if j == i && t.elapsed().as_millis() <= self.tuning.close_confirm_ms);
        if again {
            self.close_tab_forced(i);
        } else {
            self.pending_close = Some((i, Instant::now()));
            self.notice = Some(Msg::StUnsavedCloseAgain);
        }
    }

    /// 1회성 안내(상태줄).
    pub(crate) fn take_notice(&mut self) -> Option<Msg> {
        self.notice.take()
    }

    pub(crate) fn close_tab(&mut self, i: usize) {
        if i >= self.bufs.len() {
            return;
        }
        // 미커밋 문장이 있는 탭은 호스트에 넘긴다(잃는 순간만 묻는다 · DR-30).
        if self
            .tx_badges
            .get(&self.tab_id(i))
            .is_some_and(|(n, _)| *n > 0)
        {
            self.tx_close_req = Some(i);
            return;
        }
        // ★ 적용하지 않은 변경이 있는 뷰 탭(테이블 구조 편집기 119 · 11-27): 저장할 파일이 없으니 저장 물음 대신 **한 번 더 닫기**로
        //   확인한다(상태줄 안내 · 같은 탭을 제한 시간 안에 다시 닫으면 버리고 닫는다 · 서버에는 아무것도 가지 않았다).
        if !self.close_forced && self.view_dirty.contains(&self.tab_id(i)) {
            let again = matches!(self.pending_close, Some((j, t)) if j == i && t.elapsed().as_millis() <= self.tuning.close_confirm_ms);
            if !again {
                self.pending_close = Some((i, Instant::now()));
                self.notice = Some(Msg::StTbeCloseAgain);
                return;
            }
        }
        // ★ 저장하지 않은 변경 = **호스트가 묻는다**(사용자 09-21 — 종전의 "3초 안에 한 번 더 닫기"는 상태줄 한 줄이라 놓치기 쉽고
        //   저장할 길을 주지 않았다). 호스트는 설정 `editor.close_unsaved`에 따라 메뉴로 묻거나(`ask`) 종전 2단 닫기(`twice`)를 한다.
        if self.is_dirty(i) && !self.close_forced {
            self.save_close_req = Some(i);
            return;
        }
        self.pending_close = None;
        // ★ 닫힌 탭의 종류(미리보기/뷰 vs 편집기) — 호스트가 닫힘 뒤 자동 선택된 탭의 탐색기 동기 방식을 정한다
        //   (설정 `tabs.close_preview_focus`/`tabs.close_editor_focus` · 사용자 10-07). 뷰 탭 열쇠는 호스트가 닫은 **뒤** 지우므로 여기선 아직 있다.
        let closing_id = self.tab_id(i);
        self.closed_kind = Some(
            if self.preview == Some(closing_id) || self.view_tabs.contains_key(&closing_id) {
                ClosedKind::PreviewOrView
            } else {
                ClosedKind::Editor
            },
        );
        if self.bufs.len() <= 1 {
            // 마지막 탭은 비우기만(제목 없는 새 스크립트로).
            if let Some(b) = self.bufs.get_mut(i) {
                b.set_text("");
            }
            self.paths[i] = None;
            self.saved[i] = String::new();
            self.dirty_cache.borrow_mut().remove(&self.tab_id(i));
            self.eol[i] = self.default_eol;
            self.saved_eol[i] = self.default_eol;
            // 자기 옛 제목은 겹침 판정에서 뺀다(비우는 탭 자신 · 처음 상태로 되돌리면 다시 `Script_1`).
            self.titles[i].clear();
            self.titles[i] = self.next_script_title();
            // 새 스크립트가 됐으니 id도 새로(짝 결과 그리드 비움).
            self.ids[i] = self.next_id;
            self.next_id += 1;
            self.sync_tabs();
            return;
        }
        if self.preview == Some(self.tab_id(i)) {
            self.preview = None;
        }
        let was_active = i == self.active;
        self.hist.retain(|x| *x != closing_id);
        self.bufs.remove(i);
        self.titles.remove(i);
        self.syntax.remove(i);
        self.paths.remove(i);
        self.saved.remove(i);
        self.eol.remove(i);
        self.saved_eol.remove(i);
        self.encs.remove(i);
        self.ids.remove(i);
        if i < self.indents.len() {
            self.indents.remove(i);
        }
        if was_active {
            // ★ 닫힌 탭이 활성이었다 → 다음 활성 = 이동 기록의 가장 최근 탭(설정) · 없으면 이전/다음(설정 · 종전 = 다음).
            let from_hist = if self.hist_on && self.hist_close {
                self.hist.iter().rev().find_map(|id| self.index_of_id(*id))
            } else {
                None
            };
            self.active = pick_after_close(i, self.bufs.len(), from_hist, self.close_prev);
        } else if i < self.active {
            self.active -= 1;
        }
        self.sync_tabs();
    }

    /// 탭 메뉴용 목록 — (id · 제목 · 활성) 탭 순서대로.
    pub(crate) fn tab_list(&self) -> Vec<(u64, String, bool)> {
        self.titles
            .iter()
            .enumerate()
            .map(|(i, t)| (self.tab_id(i), t.clone(), i == self.active))
            .collect()
    }

    /// (id, 제목, 활성, **미저장**) — 탭 메뉴가 미저장 탭을 강조색으로 그린다(사용자 09-26).
    pub(crate) fn tab_list_dirty(&self) -> Vec<(u64, String, bool, bool)> {
        self.titles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                (
                    self.tab_id(i),
                    t.clone(),
                    i == self.active,
                    self.is_dirty(i),
                )
            })
            .collect()
    }

    /// 안정 id로 탭 전환(탭 메뉴 · 없으면 무시).
    pub(crate) fn switch_to_id(&mut self, id: u64) {
        if let Some(i) = self.ids.iter().position(|x| *x == id) {
            self.switch(i);
        }
    }

    pub(crate) fn switch(&mut self, i: usize) {
        if i < self.bufs.len() {
            // 동시 편집 밖의 탭으로 가면 단일 모드로(호스트의 전환·팔레트도 같은 길).
            if !self.split.is_empty() && !self.split.contains(&i) {
                self.end_split();
            }
            let focused = self.cur().is_focused();
            self.cur_mut().set_focused(false);
            self.active = i;
            self.cur_mut().set_focused(focused);
            // 이 탭을 봤다 → 뒤에서 끝난 실행 표시는 지운다.
            let id = self.tab_id(i);
            self.done_marks.remove(&id);
            self.sync_tabs();
        }
    }

    fn sync_tabs(&mut self) {
        // 활성이 바뀌는 모든 길(열기 · 전환 · 닫기 · 끌어 옮김)이 여기를 지난다 → 이동 기록은 여기서 한 번.
        self.note_active();
        let mut inv = Invalidations::default();
        let shown: Vec<String> = (0..self.titles.len())
            .map(|i| self.shown_title(i))
            .collect();
        self.tabs.set_tabs(shown.clone(), self.active, &mut inv);
        self.shown_titles = shown;
        self.titles_rev = self.titles_rev.wrapping_add(1);
        self.sync_badges();
        self.layout(&mut inv);
    }

    /// 탭 제목·구성 세대(이름 바꾸기 · 열기 · 닫기 · 저장으로 제목이 바뀔 때마다 +1).
    pub(crate) fn titles_rev(&self) -> u64 {
        self.titles_rev
    }

    /// (탭 id, 지금 제목) — 이름 없는 탭의 북마크를 id로 묶고 표시할 때 이름을 찾는 표(사용자 09-23).
    pub(crate) fn tab_titles(&self) -> Vec<(u64, String)> {
        (0..self.titles.len())
            .map(|i| (self.tab_id(i), self.titles[i].clone()))
            .collect()
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        self.scale = scale;
        self.tabs.set_scale(scale);
        // 탭·표식 메뉴도 배율을 받아야 한다 — 빠져 있어 맥 2x에서 행 높이가 1x로 계산돼 항목이 겹쳐 보였다(mac 09-21).
        self.menu.set_scale(scale);
        for tb in &mut self.bufs {
            tb.set_scale(scale);
        }
        let mut inv = Invalidations::default();
        self.layout(&mut inv);
    }

    fn layout(&mut self, inv: &mut Invalidations) {
        let b = self.bounds;
        // 논리 px(nexa-ctl 규약) → 물리 px(맥 2x 실기 09-16: 탭 줄이 Windows의 절반 높이였다).
        let th = (self.tabs.preferred_height() as f32 * self.scale)
            .round()
            .max(1.0) as i32;
        self.tabs.set_bounds(Rect::new(b.x, b.y, b.w, th), inv);
        let top = th + self.top_inset;
        let ed = Rect::new(
            b.x,
            b.y + top,
            (b.w - self.side_reserve).max(0),
            (b.h - top).max(0),
        );
        self.body = ed;
        // 닫힘·이동으로 어긋난 동시 편집 집합은 버린다(2개 미만 = 단일).
        let len = self.bufs.len();
        self.split.retain(|&i| i < len);
        if self.split.len() < 2 {
            self.split.clear();
        }
        let split = &self.split;
        let n = split.len();
        let gap = (self.scale.round() as i32).max(1);
        for (i, tb) in self.bufs.iter_mut().enumerate() {
            let r = match split.iter().position(|&s| s == i) {
                Some(k) if n >= 2 => split_cell(ed, k, n, gap, self.split_layout),
                _ => ed,
            };
            tb.set_bounds(r, inv);
        }
    }

    /// 본문 오른쪽 예약 폭(AI 분할 창) — 바뀌면 다시 배치.
    pub(crate) fn set_side_reserve(&mut self, w: i32) {
        if self.side_reserve != w {
            self.side_reserve = w;
            let mut inv = Invalidations::default();
            self.layout(&mut inv);
        }
    }

    /// 본문 영역(탭 줄 아래 · 예약 폭 뺀 것).
    pub(crate) fn body_rect(&self) -> Rect {
        self.body
    }

    /// 자체 시험(`tabs.dump`)용: 동시 편집 중이면 (배치 이름, 칸마다 (탭 인덱스, 영역)) — 단일이면 None.
    pub(crate) fn split_state(&self) -> Option<(&'static str, Vec<(usize, Rect)>)> {
        if !self.is_split() {
            return None;
        }
        let name = match self.split_layout {
            SplitLayout::Columns => "columns",
            SplitLayout::Rows => "rows",
            SplitLayout::Grid => "grid",
        };
        Some((
            name,
            self.split
                .iter()
                .filter_map(|&i| self.bufs.get(i).map(|tb| (i, tb.bounds())))
                .collect(),
        ))
    }

    /// 동시 편집 중인가(칸 2개 이상).
    pub(crate) fn is_split(&self) -> bool {
        self.split.len() >= 2
    }

    /// 칸 배치(`editor.split_layout` = columns | rows | grid · 모르는 값 = 열) — 바뀌면 다시 배치.
    pub(crate) fn set_split_layout(&mut self, v: &str) {
        let l = SplitLayout::parse(v);
        if self.split_layout != l {
            self.split_layout = l;
            let mut inv = Invalidations::default();
            self.layout(&mut inv);
        }
    }

    pub(crate) fn set_split_max(&mut self, n: i64) {
        self.split_max = n.clamp(1, 4) as usize;
        if self.split.len() > self.split_max {
            self.split.truncate(self.split_max);
            if !self.split.contains(&self.active) {
                self.end_split();
            } else {
                let mut inv = Invalidations::default();
                self.layout(&mut inv);
            }
        }
    }

    /// 동시 편집을 끝낸다(단일 모드 · 미니맵 복원 · 재배치). 이미 단일이면 아무 일도 없다.
    fn end_split(&mut self) {
        if self.split.is_empty() {
            return;
        }
        self.split.clear();
        let on = self.minimap.0;
        for tb in &mut self.bufs {
            tb.set_minimap(on);
        }
        self.sync_tabs();
        let mut inv = Invalidations::default();
        self.layout(&mut inv);
    }

    /// 탭 본체 클릭(수식키 포함) — 뷰 탭은 늘 단일 · 수식키 없음 = 단일 전환 · Shift/Ctrl = [`split_plan`].
    fn tab_click(&mut self, i: usize, shift: bool, primary: bool) {
        let is_view = |this: &Self, k: usize| {
            k < this.bufs.len() && this.view_tabs.contains_key(&this.tab_id(k))
        };
        if (!shift && !primary) || is_view(self, i) || is_view(self, self.active) {
            self.end_split();
            self.switch(i);
            return;
        }
        let (set, act) = split_plan(
            self.active,
            &self.split,
            i,
            shift,
            primary,
            self.split_max,
            self.bufs.len(),
        );
        self.apply_split(set, act);
    }

    fn apply_split(&mut self, set: Vec<usize>, act: usize) {
        self.split = set;
        let on = self.minimap.0;
        let split = &self.split;
        for (k, tb) in self.bufs.iter_mut().enumerate() {
            tb.set_minimap(if split.contains(&k) { false } else { on });
        }
        self.switch(act);
        let mut inv = Invalidations::default();
        self.layout(&mut inv);
    }

    /// 본문 그리기 — 단일이면 활성 탭, 동시 편집이면 칸마다 그 탭 + 칸 사이 구분선.
    pub(crate) fn paint_bodies(&mut self, dc: &mut dyn DrawCtx, th: &Theme) {
        if !self.is_split() {
            self.cur_mut().paint(dc, th);
            return;
        }
        let body = self.body;
        let gap = (self.scale.round() as i32).max(1);
        let idxs = self.split.clone();
        for &i in &idxs {
            if let Some(tb) = self.bufs.get_mut(i) {
                tb.paint(dc, th);
                // 칸 사이 구분선: 본문 안쪽에 있는 오른쪽 · 아래쪽 가장자리에만(배치 방식과 무관 · T-135).
                let r = tb.bounds();
                if r.right() < body.right() {
                    dc.fill_rect(Rect::new(r.right(), r.y, gap, r.h), th.border);
                }
                if r.y + r.h < body.y + body.h {
                    dc.fill_rect(Rect::new(r.x, r.y + r.h, r.w + gap, gap), th.border);
                }
            }
        }
    }

    /// 커서 아래 칸의 편집기(동시 편집) · 아니면 활성 탭 — 휠·hover는 포커스가 아니라 커서 아래로 간다.
    pub(crate) fn box_at_or_cur_mut(&mut self, p: Point) -> &mut TextBox {
        if self.is_split() {
            if let Some(&i) = self
                .split
                .iter()
                .find(|&&i| self.bufs.get(i).is_some_and(|tb| tb.bounds().contains(p)))
            {
                return &mut self.bufs[i];
            }
        }
        self.cur_mut()
    }

    /// 동시 편집에서 다른 칸을 누르면 그 탭이 활성(키 입력·실행 대상)이 된다 — 집합은 그대로. 바뀌었으면 true.
    pub(crate) fn activate_pane_at(&mut self, p: Point) -> bool {
        if !self.is_split() {
            return false;
        }
        let hit = self
            .split
            .iter()
            .copied()
            .find(|&i| self.bufs.get(i).is_some_and(|tb| tb.bounds().contains(p)));
        match hit {
            Some(i) if i != self.active => {
                self.switch(i);
                true
            }
            _ => false,
        }
    }

    /// 탭 줄 수가 페인트에서 바뀌면(멀티라인 접힘) 다시 배치.
    pub(crate) fn relayout_if_needed(&mut self) -> bool {
        if self.tabs.take_lines_changed() {
            let mut inv = Invalidations::default();
            self.layout(&mut inv);
            return true;
        }
        false
    }

    /// 탭 바 이벤트(마우스가 탭 영역에 있거나 드래그 중). 소비했으면 true.
    /// 탭 메뉴·표식 메뉴가 열려 있는가.
    /// 본문의 우클릭 편집 메뉴가 열려 있는가(어느 칸이든).
    pub(crate) fn edit_menu_open(&self) -> bool {
        self.bufs.iter().any(|tb| tb.popup_open())
    }

    /// 열린 본문 편집 메뉴의 영역(합집합 · 닫혀 있으면 빈 Rect) — 호스트의 "다른 영역 클릭" 판정(사용자 10-08).
    pub(crate) fn edit_menu_bounds(&self) -> Rect {
        self.bufs
            .iter()
            .filter(|tb| tb.popup_open())
            .map(|tb| tb.popup_bounds())
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default()
    }

    /// 본문 편집 메뉴만 닫기.
    pub(crate) fn close_edit_menus(&mut self) {
        for tb in &mut self.bufs {
            tb.close_menu();
        }
    }

    /// 뷰 탭(확장 상세 등 · 글 본문이 없는 읽을거리)인가.
    pub(crate) fn is_view_tab(&self, i: usize) -> bool {
        self.ids
            .get(i)
            .is_some_and(|id| self.view_tabs.contains_key(id))
    }

    /// 탭 유형(미리보기 > 파일 > 스크립트).
    pub(crate) fn tab_kind(&self, i: usize) -> TabKind {
        if self.preview_id() == Some(self.tab_id(i)) {
            TabKind::Preview
        } else if self.paths.get(i).is_some_and(Option::is_some) {
            TabKind::File
        } else {
            TabKind::Scratch
        }
    }

    /// 유형별 활성 줄 색(호스트가 설정·테마로 계산해 준다).
    /// 닫기 상자 표시 규칙(설정 `editor.tab_close_show` · 09-28).
    pub(crate) fn set_close_always(&mut self, on: bool) {
        let mut inv = Invalidations::default();
        self.tabs.set_close_always(on, &mut inv);
    }

    pub(crate) fn set_tab_line_colors(&mut self, c: [Option<nexa_ctl::Color>; 3]) {
        self.tab_line = c;
        // 바 공통 색만이 아니라 **탭별 색 벡터**도 같이(설정·테마가 바뀌면 묶인 탭의 줄도 바로 따라가야 한다).
        self.sync_badges();
    }

    /// 활성 탭의 유형에 맞는 줄 색을 탭 바에 반영(전환·동기화·설정 변경 때).
    fn sync_tab_line(&mut self) {
        let c = self.line_color_of(self.active());
        self.tabs.set_accent(c);
    }

    /// 동시 편집 칸에 든 탭 index들(OPEN FILES 표시용).
    pub(crate) fn split_tabs(&self) -> &[usize] {
        &self.split
    }

    /// 점이 보이는 편집기의 미니맵 띠 위인가 — 마우스 커서 모양 판정용(미니맵 = 화살표 · 본문 = I-빔 · 사용자 12-06).
    /// 동시 편집이면 칸마다 본다 · 미니맵이 꺼졌거나 자동 숨김이면 띠가 빈 사각형이라 거짓.
    pub(crate) fn over_minimap(&self, p: Point) -> bool {
        if self.is_split() {
            self.split
                .iter()
                .filter_map(|&i| self.bufs.get(i))
                .any(|b| b.minimap_rect().contains(p))
        } else {
            self.cur().minimap_rect().contains(p)
        }
    }

    pub(crate) fn set_project_folders(&mut self, folders: Vec<PathBuf>) {
        self.project_folders = folders;
    }

    /// 경로가 프로젝트 폴더 아래인가(탐색기에서 보일 수 있는 파일).
    pub(crate) fn in_project(&self, path: &std::path::Path) -> bool {
        self.project_folders.iter().any(|f| path.starts_with(f))
    }

    /// 탭 메뉴 "객체 탐색기에서 보기" 라벨·활성(없음 = 항목 없음) — 호스트 판정(`App::tab_obj_tick`).
    pub(crate) fn set_tab_obj(&mut self, id: u64, v: Option<(String, bool)>) {
        match v {
            Some(v) => {
                self.tab_obj.insert(id, v);
            }
            None => {
                self.tab_obj.remove(&id);
            }
        }
    }

    pub(crate) fn tab_menu_open(&self) -> bool {
        self.menu.is_open()
    }

    /// 열린 탭 메뉴 영역(호스트의 "안/밖" 판정).
    pub(crate) fn tab_menu_bounds(&self) -> Rect {
        self.menu.bounds()
    }

    /// 탭 메뉴·표식 메뉴를 닫는다(다른 영역에서 새 메뉴가 열릴 때 — **한 창에 열린 메뉴는 하나**).
    pub(crate) fn close_tab_menu(&mut self) {
        if self.menu.is_open() {
            self.menu.close();
            self.menu_tab = None;
            self.menu_is_badge = false;
        }
    }

    pub(crate) fn route_tabs(&mut self, ev: &InputEvent, inv: &mut Invalidations) -> bool {
        // 열린 탭 메뉴 = 모달(바깥 좌/우클릭은 닫고 그 클릭을 그대로 진행 · 팝업 UX 규칙).
        if self.menu.is_open() {
            // ★ `on_event`는 바깥 클릭도 "소비"로 보고한다 → 먼저 바깥인지 재 둔다(사용자 09-22: 다시 눌러야 했다).
            let outside = self.menu.is_outside_click(ev);
            let consumed = self.menu.on_event(ev) && !outside;
            if let Some(id) = self.menu.take_picked() {
                // T-96 ▾ 탭 목록에서 고름 = 그 탭으로(안정 id · 그 사이 닫혔으면 무시).
                if let Some(tab) = id.strip_prefix(TAB_LIST_PREFIX) {
                    self.menu_tab = None;
                    self.menu_is_badge = false;
                    if let Ok(tid) = tab.parse::<u64>() {
                        self.switch_to_id(tid);
                    }
                    inv.push(self.bounds);
                    return true;
                }
                let i = self.menu_tab.take().unwrap_or(self.active);
                if std::mem::take(&mut self.menu_is_badge) {
                    if i < self.ids.len() {
                        self.badge_pick = Some((self.ids[i], id));
                    }
                    inv.push(self.bounds);
                    return true;
                }
                self.tab_menu_req = match id.as_str() {
                    "rename" => Some(TabMenuReq::Rename(i)),
                    "close" => Some(TabMenuReq::Close(i)),
                    "close_left" => Some(TabMenuReq::CloseLeft(i)),
                    "close_right" => Some(TabMenuReq::CloseRight(i)),
                    "close_all" => Some(TabMenuReq::CloseAll),
                    "reveal" => Some(TabMenuReq::Reveal(i)),
                    "reveal_project" => Some(TabMenuReq::RevealProject(i)),
                    "reveal_object" => Some(TabMenuReq::RevealObject(i)),
                    "copy_name" => Some(TabMenuReq::CopyName(i)),
                    "copy_path" => Some(TabMenuReq::CopyPath(i)),
                    "keep_open" => Some(TabMenuReq::KeepOpen(i)),
                    _ => None,
                };
                inv.push(self.bounds);
                return true;
            }
            if consumed
                || !matches!(
                    ev,
                    InputEvent::MouseDown { .. } | InputEvent::RightDown { .. }
                )
            {
                inv.push(self.bounds);
                return true;
            }
        }
        let p = match *ev {
            InputEvent::MouseMove { x, y }
            | InputEvent::MouseDown { x, y, .. }
            | InputEvent::MouseUp { x, y }
            | InputEvent::RightDown { x, y } => Some(Point { x, y }),
            _ => None,
        };
        if let Some(p) = p {
            self.cursor = (p.x, p.y);
            let over = self.tabs.bounds().contains(p);
            // 툴팁 호버 추적
            let idx = if over && self.tooltip_on {
                self.tabs.tab_index_at(p.x, p.y)
            } else {
                None
            };
            match (idx, self.hover) {
                (Some(i), Some((h, _))) if h == i => {}
                (Some(i), _) => self.hover = Some((i, Instant::now())),
                (None, _) => self.hover = None,
            }
            if !over && self.tabs.dragging().is_none() {
                return false;
            }
            if !matches!(ev, InputEvent::MouseMove { .. }) {
                self.hover = None;
            }
        } else {
            let is_wheel = matches!(ev, InputEvent::Wheel { .. } | InputEvent::HWheel { .. });
            let over = self.tabs.bounds().contains(Point {
                x: self.cursor.0,
                y: self.cursor.1,
            });
            if !is_wheel || !over {
                return false;
            }
        }
        self.tabs.on_event(ev, inv);
        if let Some(anchor) = self.tabs.take_list_request() {
            self.open_tab_list(anchor);
            inv.push(self.bounds);
            return true;
        }
        if let Some(a) = self.tabs.take_action() {
            match a {
                TabAction::Switch(i) => {
                    let (shift, primary) = self.tabs.last_click_mods();
                    // 같은 탭을 곧바로 다시 클릭 = 더블클릭 → 미리보기 탭이면 승격(Sublime · 사용자 09-22).
                    let dbl = !shift && !primary && self.note_tab_click(i, Instant::now());
                    self.tab_click(i, shift, primary);
                    // 미리보기 탭이면 승격이 먼저 · 이미 정식 탭이면 제자리 이름 편집(T-160 · 사용자 12-30 "메뉴 + 더블클릭").
                    if dbl && !self.promote_tab(i) {
                        self.begin_rename(i);
                    }
                }
                TabAction::Close(i) => {
                    self.end_split();
                    // ★ 탭 ×도 호스트의 닫기 문지기(`close_tab_guarded`)를 거친다(11-22) — 종전에는 바로 닫아 실행 중 확인 ·
                    //   못 찾은 탭의 자리 탭 확인(T-172) · 딸린 결과 탭의 미적용 편집 확인(T-507)이 ×에서만 빠졌다.
                    self.tx_close_req = Some(i);
                }
                TabAction::New => {
                    self.end_split();
                    self.new_tab(None);
                    self.new_tab_created = true;
                }
                TabAction::Move { from, to } => {
                    self.end_split();
                    if from < self.bufs.len() && to < self.bufs.len() {
                        let b = self.bufs.remove(from);
                        let t = self.titles.remove(from);
                        let sy = self.syntax.remove(from);
                        let id = self.indents.remove(from);
                        let pa = self.paths.remove(from);
                        let sv = self.saved.remove(from);
                        let cr = self.eol.remove(from);
                        let scr = self.saved_eol.remove(from);
                        let en = self.encs.remove(from);
                        self.bufs.insert(to, b);
                        self.titles.insert(to, t);
                        self.syntax.insert(to, sy);
                        self.indents.insert(to, id);
                        self.paths.insert(to, pa);
                        self.saved.insert(to, sv);
                        self.eol.insert(to, cr);
                        self.saved_eol.insert(to, scr);
                        self.encs.insert(to, en);
                        self.active = to;
                        self.sync_tabs();
                    }
                }
                TabAction::Context(i) => {
                    let (x, y) = self.cursor;
                    self.open_tab_menu(i, Point { x, y });
                }
                // 세션 표식 — 좌클릭·우클릭 모두 그 탭의 세션 메뉴(호스트가 만든다 · docs/52 §7).
                TabAction::Badge(i) | TabAction::BadgeContext(i) => self.badge_req = Some(i),
            }
        }
        inv.push(self.bounds);
        true
    }

    /// 탭 우클릭 메뉴(사용자 09-17): 이름 바꾸기 · 닫기 · 왼쪽/오른쪽 닫기 · 모두 닫기 · 파일 위치 열기(파일이 디스크에 있을 때만).
    fn open_tab_menu(&mut self, i: usize, p: Point) {
        self.menu_tab = Some(i);
        self.menu_is_badge = false;
        let n = self.bufs.len();
        let has_file = self
            .paths
            .get(i)
            .and_then(|p| p.as_ref())
            .is_some_and(|p| p.exists());
        // 파일이 아닌 탭(이름 없는 스크립트)·프로젝트 폴더 밖 파일 = 비활성(사용자 09-22).
        let in_project = self
            .paths
            .get(i)
            .and_then(|p| p.as_ref())
            .is_some_and(|p| self.in_project(p));
        // ★ 탭 유형이 메뉴의 기준 데이터(사용자 09-22): 미리보기 = "계속 열어 두기" · 이름 바꾸기 = 편집기 탭 전부(미리보기·확장 보기 제외 ·
        //   사용자 09-28 — 종전엔 스크립트만).
        let kind = self.tab_kind(i);
        let is_view = self.view_tabs.contains_key(&self.tab_id(i));
        let has_path = self.paths.get(i).and_then(|p| p.as_ref()).is_some();
        // ★ 첫 실행 문장이 객체 DDL이면 그 객체(사용자 10-08) — 라벨·활성(연결 여부)은 호스트가 틱마다 넣는다(`set_tab_obj`) ·
        //   대상이 아니면 항목 자체가 없다.
        let obj = self.tab_obj.get(&self.tab_id(i)).cloned();
        let mut items = vec![
            CtxItem::maybe("keep_open", t(Msg::MnTabKeepOpen), kind == TabKind::Preview),
            CtxItem::maybe(
                "rename",
                t(Msg::MnTabRename),
                kind != TabKind::Preview && !is_view,
            ),
            CtxItem::Separator,
            CtxItem::item("close", t(Msg::MnCloseTab)),
            CtxItem::maybe("close_left", t(Msg::MnTabCloseLeft), i > 0),
            CtxItem::maybe("close_right", t(Msg::MnTabCloseRight), i + 1 < n),
            CtxItem::item("close_all", t(Msg::MnTabCloseAll)),
            CtxItem::Separator,
            CtxItem::maybe("copy_name", t(Msg::MnCopyFileName), has_path),
            CtxItem::maybe("copy_path", t(Msg::MnCopyFilePath), has_path),
            CtxItem::Separator,
            // 위치 열기는 복사 아래(사용자 09-28 "모든 팝업에서 위치 열기가 이름/경로 복사 아래로").
            CtxItem::maybe("reveal", t(Msg::MnTabReveal), has_file),
            CtxItem::maybe("reveal_project", t(Msg::MnTabRevealProject), in_project),
        ];
        if let Some((label, on)) = obj {
            items.push(CtxItem::maybe("reveal_object", label, on));
        }
        let host = Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2);
        let text_w = (self.tuning.tab_menu_w * self.scale) as i32;
        crate::menu_icons::open_at(&mut self.menu, p.x, p.y, items, host, text_w, self.scale);
    }

    /// 우클릭 메뉴(팝업 층 · 호스트가 맨 마지막에).
    /// 열린 메뉴 전부 닫기(탭 메뉴 · 본문 편집 메뉴) — 풀다운과 배타(사용자 09-22).
    pub(crate) fn close_menus(&mut self) {
        self.menu.close();
        for tb in &mut self.bufs {
            tb.close_menu();
        }
    }

    pub(crate) fn paint_popups(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        // 편집기 본문의 우클릭 편집 메뉴(동시 편집이면 칸마다) — 팝업 층 = 토스트·카드 위.
        if self.is_split() {
            for &i in &self.split {
                if let Some(tb) = self.bufs.get(i) {
                    tb.paint_popup(dc, th);
                }
            }
        } else {
            self.cur().paint_popup(dc, th);
        }
        self.menu.paint(dc, th);
    }

    /// 메뉴 선택(1회성).
    pub(crate) fn take_tab_menu_request(&mut self) -> Option<TabMenuReq> {
        self.tab_menu_req.take()
    }

    /// 이름을 바꿀 수 있는 탭인가 — 메뉴의 "이름 바꾸기"와 같은 조건(미리보기 · 뷰 탭 제외).
    pub(crate) fn can_rename(&self, i: usize) -> bool {
        i < self.titles.len()
            && self.tab_kind(i) != TabKind::Preview
            && !self.view_tabs.contains_key(&self.tab_id(i))
    }

    /// ★ 탭 제자리 이름 편집 시작(T-160) — 탭 자리에 글 상자를 겹쳐 띄우고 지금 이름을 전부 선택한다. 바꿀 수 없는 탭이거나
    /// 탭이 탭 바에서 가려져 있으면 false(호스트가 종전 프롬프트로 간다). 포커스 표시는 하나만: 본문 상자의 것은 편집 동안 끈다.
    pub(crate) fn begin_rename(&mut self, i: usize) -> bool {
        if !self.can_rename(i) {
            return false;
        }
        let Some(r) = self.tabs.tab_rect(i) else {
            return false;
        };
        self.rename_finish(true);
        let mut inv = Invalidations::default();
        let mut tb = TextBox::new("");
        tb.set_scale(self.scale);
        tb.set_text(&self.titles[i]);
        tb.set_focused(true);
        tb.set_bounds(r, &mut inv);
        tb.on_event(&InputEvent::SelectAll, &mut inv);
        let was = self.cur().is_focused();
        self.cur_mut().set_focused(false);
        self.hover = None;
        self.last_tab_click = None;
        self.rename = Some((self.tab_id(i), tb, was));
        true
    }

    pub(crate) fn renaming(&self) -> bool {
        self.rename.is_some()
    }

    /// 편집 중인 글 상자(IME · 클립보드 동작의 대상).
    pub(crate) fn rename_textbox(&mut self) -> Option<&mut TextBox> {
        self.rename.as_mut().map(|(_, tb, _)| tb)
    }

    /// 자체 시험(`tabs.dump`)용: 편집 중이면 (탭 인덱스 · 상자의 글).
    pub(crate) fn rename_state(&self) -> Option<(usize, String)> {
        let (id, tb, _) = self.rename.as_ref()?;
        Some((self.index_of_id(*id)?, tb.text()))
    }

    /// 편집 끝 — `commit` 이면 상자의 글을 이름으로(빈 글 · 같은 글은 그대로 둔다) · 본문 상자의 포커스 표시를 되돌린다.
    pub(crate) fn rename_finish(&mut self, commit: bool) {
        let Some((id, tb, was)) = self.rename.take() else {
            return;
        };
        if commit {
            if let Some(i) = self.index_of_id(id) {
                let before = self.titles[i].clone();
                self.rename_tab(i, &tb.text());
                if self.titles[i] != before {
                    self.renamed = Some(id);
                }
            }
        }
        if was {
            self.cur_mut().set_focused(true);
        }
    }

    /// 제자리 편집이 이름을 바꾼 탭의 인덱스(한 번만).
    pub(crate) fn take_renamed(&mut self) -> Option<usize> {
        let id = self.renamed.take()?;
        self.index_of_id(id)
    }

    /// 편집 상자를 그 탭의 지금 자리에 맞춘다(탭 바 스크롤 · 창 크기 · 탭 이동) — 탭이 사라졌으면 편집을 버린다.
    fn rename_reposition(&mut self) {
        let Some(id) = self.rename.as_ref().map(|(id, _, _)| *id) else {
            return;
        };
        let Some(i) = self.index_of_id(id) else {
            self.rename_finish(false);
            return;
        };
        if let (Some(r), Some((_, tb, _))) = (self.tabs.tab_rect(i), self.rename.as_mut()) {
            if tb.bounds() != r {
                let mut inv = Invalidations::default();
                tb.set_bounds(r, &mut inv);
            }
        }
    }

    pub(crate) fn rename_tick(&mut self, now_ms: u64) -> bool {
        self.rename_reposition();
        self.rename
            .as_mut()
            .is_some_and(|(_, tb, _)| tb.tick(now_ms))
    }

    /// ★ 편집 중의 사건(T-160 · 호스트가 다른 길보다 먼저 부른다) — true = 여기서 끝(삼킴).
    /// Enter = 확정 · Esc = 취소 · **상자 바깥 누름 = 확정하고 그 클릭은 그대로 진행**(false · 사용자 12-30) · 그 밖의 키 ·
    /// 글자 · 조합 · 상자 안 마우스는 상자로. 휠은 건드리지 않는다.
    pub(crate) fn rename_event(&mut self, ev: &InputEvent, inv: &mut Invalidations) -> bool {
        self.rename_reposition();
        let Some((_, tb, _)) = self.rename.as_mut() else {
            return false;
        };
        let inside = |tb: &TextBox, x: i32, y: i32| tb.bounds().contains(Point { x, y });
        let done = match ev {
            InputEvent::Key {
                key: Key::Enter, ..
            } => Some(true),
            InputEvent::Key {
                key: Key::Escape, ..
            } => Some(false),
            InputEvent::MouseDown { x, y, .. } | InputEvent::RightDown { x, y }
                if !inside(tb, *x, *y) =>
            {
                self.rename_finish(true);
                inv.push(self.bounds);
                return false;
            }
            InputEvent::Wheel { .. } | InputEvent::HWheel { .. } => return false,
            InputEvent::MouseMove { x, y } => {
                let over = inside(tb, *x, *y);
                tb.on_event(ev, inv);
                inv.push(self.bounds);
                return over;
            }
            _ => {
                tb.on_event(ev, inv);
                None
            }
        };
        if let Some(commit) = done {
            self.rename_finish(commit);
        }
        inv.push(self.bounds);
        true
    }

    /// 탭 이름 바꾸기(빈 이름은 무시 · 저장/열기 때 파일 이름으로 다시 덮인다).
    pub(crate) fn rename_tab(&mut self, i: usize, name: &str) {
        let name = name.trim();
        if name.is_empty() || i >= self.titles.len() {
            return;
        }
        self.titles[i] = name.to_string();
        let id = self.tab_id(i);
        // 파일 이름과 같게 되돌렸으면 사용자 이름 표시를 뗀다.
        let file_name = self
            .paths
            .get(i)
            .and_then(|p| p.as_ref())
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        if file_name.as_deref() == Some(name) {
            self.custom_titles.remove(&id);
        } else {
            self.custom_titles.insert(id);
        }
        self.sync_tabs();
    }

    /// 사용자가 이름을 바꾼 탭인가.
    pub(crate) fn is_custom_title(&self, i: usize) -> bool {
        self.custom_titles.contains(&self.tab_id(i))
    }

    pub(crate) fn tab_count(&self) -> usize {
        self.bufs.len()
    }

    pub(crate) fn title_of(&self, i: usize) -> String {
        self.titles.get(i).cloned().unwrap_or_default()
    }

    pub(crate) fn path_of(&self, i: usize) -> Option<PathBuf> {
        self.paths.get(i).and_then(|p| p.clone())
    }

    /// 툴팁 타이머 — 카드가 뜰 시각이 되면 true(호스트가 다시 그린다).
    /// 같은 hover에는 **한 번만** 참(T-578 C4 · 종전의 "뜰 시각 뒤 40 ms 창"은 그 사이에 깨지 못하면 놓쳤고, 그래서 호스트가
    /// 머무는 내내 프레임 간격으로 깨웠다) — 호스트는 [`Self::tooltip_deadline`]에 한 번 깨면 된다.
    pub(crate) fn tick(&self) -> bool {
        match self.hover {
            Some((_, t))
                if self.tooltip_on
                    && self.tip_shown_for.get() != Some(t)
                    && t.elapsed().as_millis() >= self.tuning.tab_tip_ms =>
            {
                self.tip_shown_for.set(Some(t));
                true
            }
            _ => false,
        }
    }

    /// 툴팁 카드가 뜰 시각 — 아직 띄우지 않은 hover가 있을 때만(띄운 뒤 · 툴팁 끔 = `None` → 호스트는 깨지 않는다).
    pub(crate) fn tooltip_deadline(&self) -> Option<Instant> {
        let (_, t) = self.hover?;
        (self.tooltip_on && self.tip_shown_for.get() != Some(t))
            .then(|| t + std::time::Duration::from_millis(self.tuning.tab_tip_ms as u64))
    }

    pub(crate) fn paint_tabs(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        self.tabs.paint(dc, th);
        if let Some((_, tb, _)) = &self.rename {
            tb.paint(dc, th);
        }
    }

    /// 자체 시험(`tabs.dump`)용: 포인터가 머무는 탭과 그 툴팁을 띄웠는가 — 띄움 = 뜰 시각이 지났고 이 hover에 다시 그리기를
    /// 청했다(`tip_shown_for` · T-578 C4). 포인터가 탭 위에 없으면 `None`.
    pub(crate) fn tooltip_state(&self) -> Option<(usize, bool)> {
        let (i, since) = self.hover?;
        let shown = self.tooltip_on
            && self.tip_shown_for.get() == Some(since)
            && since.elapsed().as_millis() >= self.tuning.tab_tip_ms;
        Some((i, shown))
    }

    /// 툴팁 카드(최상위 — 호스트가 맨 마지막에 부른다).
    pub(crate) fn paint_tooltip(&self, dc: &mut dyn DrawCtx, th: &Theme, clamp_w: i32) {
        let Some((i, since)) = self.hover else { return };
        if !self.tooltip_on || since.elapsed().as_millis() < self.tuning.tab_tip_ms {
            return;
        }
        let Some(r) = self.tabs.tab_rect(i) else {
            return;
        };
        let text = self.bufs[i].text();
        let stmts = nsql_script::split_script(&text).len();
        let lines = text.split('\n').count();
        let head = match self.paths.get(i).and_then(|p| p.as_ref()) {
            Some(p) => format!("{}\n{}", self.titles[i], p.display()),
            None => self.titles[i].clone(),
        };
        let mut card = format!(
            "{}\n{}: {} · {}: {} · {}: {}",
            head,
            t(Msg::TipStatements),
            stmts,
            t(Msg::TipLines),
            lines,
            t(Msg::TipChars),
            text.chars().count()
        );
        card.push_str(&format!(
            "\n{}: {}",
            t(Msg::PalSetSyntax),
            self.syntax.get(i).map(|s| s.name.as_str()).unwrap_or("")
        ));
        // 접속: 전용 세션 탭은 자기 세션 설명(끊겼으면 빈 글) · 그 외는 공유 세션.
        let conn = match self.ids.get(i).and_then(|id| self.sess_info.get(id)) {
            Some((_, d)) => d.as_str(),
            None => self.conn_desc.as_str(),
        };
        if !conn.is_empty() {
            card.push('\n');
            card.push_str(t(Msg::TipConnection));
            card.push_str(": ");
            card.push_str(conn);
        }
        // ★ 최근 저장 일시(ms까지 · 사용자 10-07) = **맨 아래 줄** · 라벨은 늘 "저장:" · 파일 탭 = 그 파일 mtime(앱 저장·외부 저장 모두) ·
        //   미저장 탭 = **열린 프로젝트 파일**의 수정 시각(탭 본문이 거기 보존된다 · 호스트가 그릴 때마다 경로를 넣는다) · 파일 모드 = `-` ·
        //   hover당 한 번만 읽는다.
        let (label, saved) = {
            let mut cache = self.tip_saved.borrow_mut();
            match cache.as_ref() {
                Some((ci, cs, s)) if *ci == i && *cs == since => s.clone(),
                _ => {
                    let mtime = |p: &Path| {
                        std::fs::metadata(p)
                            .ok()
                            .and_then(|m| m.modified().ok())
                            .map(|t| nsql_log::local_at(t).stamp())
                    };
                    let own = self.paths.get(i).and_then(|p| p.as_ref());
                    let s = match own {
                        Some(p) => (Msg::TipSaved, mtime(p).unwrap_or_else(|| "-".to_string())),
                        None => (
                            Msg::TipSaved,
                            self.tip_saved_fallback
                                .as_deref()
                                .and_then(mtime)
                                .unwrap_or_else(|| "-".to_string()),
                        ),
                    };
                    *cache = Some((i, since, s.clone()));
                    s
                }
            }
        };
        card.push_str(&format!("\n{}: {}", t(label), saved));
        // ★ 가로 클램프는 창 왼쪽이 아니라 **편집기 영역의 x부터**(사용자 09-18 캡처): 첫 탭의 카드가 탭 가운데에 맞춰지며
        //   왼쪽으로 나가 탐색기 밑에 깔렸다(탐색기가 나중에 그려진다) — 결과 도구줄 툴팁(09-16)과 같은 처방.
        // ★ 세로 = **아래**(사용자 10-07 캡처): 탭 바 위는 툴바라 전역 기본(위)으로 두면 반투명 캡슐이 툴바 위에 떠 아이콘이 비친다(nexa-ui 175).
        draw_tooltip_in_dir(
            dc,
            th,
            r,
            (self.bounds.x, clamp_w),
            &card,
            self.scale,
            false,
        );
    }
}

/// 툴팁 "저장" 줄 캐시 항목 = (탭 번호, 머무름 시작, (라벨, 글)).
type TipSaved = (usize, Instant, (Msg, String));

/// 디스크에서 삭제된 파일 탭의 줄·점 색 = 진빨강(사용자 10-07).
const DELETED_TAB_COLOR: nexa_ctl::Color = nexa_ctl::Color(0x00A5_1C1C);

/// 경로 → 탭 제목(파일 이름 · 없으면 경로 전체).
/// ★ T-69 잔여(10-30 · docs/31 §17 세 제품 공통 `detect_indentation`): 줄들의 **앞 공백**에서 (탭 폭, 공백 여부)를 추정한다.
/// 규칙 = 들여쓴 줄(공백/탭으로 시작 · 빈 줄 제외)이 3개 미만이면 `None` · 탭으로 시작하는 줄이 공백 줄보다 많으면 탭 ·
/// 공백이면 이웃 줄과의 들여쓰기 **차이**(1~8)의 최빈값이 폭(차이가 하나도 없으면 공백 수의 최빈값 · 그래도 없으면 `None`).
/// 순수 함수 — 파일 열기(`text.lines()`)와 버퍼(줄 조각)가 같은 함수를 쓴다.
pub(crate) fn detect_indent_in<'a>(lines: impl Iterator<Item = &'a str>) -> Option<(u8, bool)> {
    let mut tabs = 0usize;
    let mut spaces_lines = 0usize;
    let mut deltas = [0usize; 9];
    let mut widths = [0usize; 9];
    let mut prev: Option<usize> = None;
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('\t') {
            tabs += 1;
            prev = None;
            continue;
        }
        let n = line.bytes().take_while(|b| *b == b' ').count();
        if n > 0 {
            spaces_lines += 1;
            if n <= 8 {
                widths[n] += 1;
            }
        }
        if let Some(p) = prev {
            let d = n.abs_diff(p);
            if (1..=8).contains(&d) {
                deltas[d] += 1;
            }
        }
        prev = Some(n);
    }
    if tabs + spaces_lines < 3 {
        return None;
    }
    if tabs > spaces_lines {
        return Some((4, false));
    }
    let best = |hist: &[usize; 9]| -> Option<u8> {
        (1..=8)
            .filter(|&w| hist[w] > 0)
            .max_by_key(|&w| (hist[w], usize::MAX - w))
            .map(|w| w as u8)
    };
    best(&deltas).or_else(|| best(&widths)).map(|w| (w, true))
}

#[cfg(test)]
mod detect_indent_tests {
    use super::detect_indent_in;

    /// 공백 2 · 공백 4 · 탭 · 섞임(다수결) · 줄 부족 = None · 빈 줄 무시.
    #[test]
    fn detects_width_and_kind() {
        let two = "a\n  b\n    c\n  d\n\n    e\n";
        assert_eq!(detect_indent_in(two.lines()), Some((2, true)));
        let four = "SELECT 1\n    FROM t\n        WHERE x\n    AND y\n";
        assert_eq!(detect_indent_in(four.lines()), Some((4, true)));
        let tabs = "a\n\tb\n\t\tc\n\td\n";
        assert_eq!(detect_indent_in(tabs.lines()), Some((4, false)));
        let mixed = "a\n\tb\n  c\n  d\n    e\n";
        assert_eq!(
            detect_indent_in(mixed.lines()),
            Some((2, true)),
            "공백 줄이 더 많다"
        );
        assert_eq!(detect_indent_in("a\n  b\n".lines()), None, "들여쓴 줄 1개");
        assert_eq!(detect_indent_in("a\nb\nc\n".lines()), None);
        // 모든 들여쓴 줄이 같은 깊이(차이 0) = 공백 수 최빈값으로.
        let flat = "a\n    b\n    c\n    d\n";
        assert_eq!(detect_indent_in(flat.lines()), Some((4, true)));
    }
}

pub(crate) fn file_title(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// 이 단계에서 그 기능을 줄이는가 — `at` = 줄이기 시작하는 단계(0 = 줄이지 않음).
fn feature_limited(level: u8, at: u8) -> bool {
    at > 0 && level >= at
}

/// 큰 파일 탭의 괄호 옵션 — **확장 효과**(깊이 색 · 현재 쌍 강조 · 짝 없음 표시 · 본문 전체 쌍 표 스캔)는 끄고, 편집 코어인
/// 자동 닫기(`editor.auto_close_pairs`)는 그대로 둔다. `max_chars = 0` = 쌍 표를 만들지 않는다(편집마다 본문 전체를 훑는 비용 0).
fn large_bracket_opts(base: &nexa_ctl::BracketOpts) -> nexa_ctl::BracketOpts {
    nexa_ctl::BracketOpts {
        rainbow: false,
        unmatched: false,
        match_mode: 0,
        max_chars: 0,
        ..base.clone()
    }
}

#[cfg(test)]
mod load_tab_tests {
    use super::*;

    /// T-96 ▾ 탭 목록 항목(순수): 탭 순서 그대로 · id = `tablist:<안정 id>` · 지금 탭만 ✓ · 수정된 탭은 제목 뒤 ` *`.
    #[test]
    fn tab_list_items_keep_order_mark_active_and_dirty() {
        let items = tab_list_items(
            [
                (7u64, "a.sql", false),
                (3, "b.sql", true),
                (9, "c.sql", false),
            ]
            .into_iter(),
            Some(3),
        );
        let got: Vec<(String, String, bool)> = items
            .iter()
            .map(|it| match it {
                CtxItem::Item {
                    id, label, mark, ..
                } => (id.clone(), label.clone(), *mark == Some(true)),
                _ => unreachable!("항목만"),
            })
            .collect();
        assert_eq!(
            got,
            [
                ("tablist:7".to_string(), "a.sql".to_string(), false),
                ("tablist:3".to_string(), "b.sql *".to_string(), true),
                ("tablist:9".to_string(), "c.sql".to_string(), false),
            ]
        );
        assert!(tab_list_items(std::iter::empty(), None).is_empty());
    }

    /// 확장 보기 탭(`ext:`)은 읽기 전용이어도 제목에 `[RO]`를 붙이지 않는다(사용자 10-20) · 그 밖의 읽기 전용 탭은 그대로.
    #[test]
    fn ext_view_tab_has_no_ro_mark() {
        let mut ed = editors();
        ed.open_view_tab("ext:hello", "Extension: Hello");
        let i = ed.active();
        ed.set_read_only(i, true);
        assert_eq!(ed.shown_title(i), "Extension: Hello");
        ed.open_view_tab("info:x", "Info: X");
        let j = ed.active();
        ed.set_read_only(j, true);
        assert_eq!(ed.shown_title(j), "Info: X [RO]");
    }

    /// 지금 뷰 탭의 열쇠 바꾸기(11-15 · AI 채팅 탭 `/clear`): 탭 수는 그대로 · 열쇠·제목만 바뀐다 · 같은 열쇠의 탭이 따로
    /// 있으면 그 탭으로 가고 열쇠는 겹치지 않는다 · 보통 편집기 탭에서는 아무 일도 없다.
    #[test]
    fn rekey_active_view_rebinds_without_duplicating_keys() {
        let mut ed = editors();
        ed.open_view_tab("ai.chat:old", "Old");
        let (n, i) = (ed.len(), ed.active());
        ed.rekey_active_view("ai.chat:new", "(new)");
        assert_eq!((ed.len(), ed.active()), (n, i));
        assert_eq!(ed.view_key_of(i).as_deref(), Some("ai.chat:new"));
        assert_eq!(ed.shown_title(i), "(new)");
        // 같은 열쇠의 탭이 따로 있으면 그 탭으로(열쇠 중복 없음).
        ed.open_view_tab("ai.chat:other", "Other");
        let j = ed.active();
        ed.rekey_active_view("ai.chat:new", "(new)");
        assert_eq!(ed.active(), i);
        assert_eq!(ed.view_key_of(j).as_deref(), Some("ai.chat:other"));
        // 뷰 탭이 아닌 탭 = 그대로.
        ed.switch(0);
        ed.rekey_active_view("ai.chat:zzz", "Z");
        assert_eq!(ed.view_key_of(0), None);
    }

    /// 큰 파일 단계별 제한(사용자 09-21): 기준 단계 이상에서만 · 0 = 제한 없음 · 확장 효과만 끄고 자동 닫기는 남긴다 ·
    /// 구문 강조는 기본 L2부터 · 기준을 L1로 당기면 L1 탭도 꺼지고, 풀면(0) 돌아온다 · "강제로 켜기"는 되돌린다.
    #[test]
    fn preview_tab_is_reused_then_promoted_when_edited() {
        let mut ed = editors();
        let dir = std::env::temp_dir().join(format!("nsql-preview-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (a, b, c) = (dir.join("a.sql"), dir.join("b.sql"), dir.join("c.sql"));
        let base = ed.len();
        // 1번 클릭 = 미리보기 탭 생성.
        let i = ed.open_preview(&a, PreparedText::new("A".into()), Eol::Lf);
        assert_eq!(ed.len(), base + 1);
        assert!(ed.is_preview(i));
        let id_a = ed.tab_id(i);
        // 2번 클릭 = 같은 탭에 교체(탭 수 그대로 · id 그대로 · 경로 바뀜).
        let j = ed.open_preview(&b, PreparedText::new("B".into()), Eol::Lf);
        assert_eq!(ed.len(), base + 1);
        assert_eq!(ed.tab_id(j), id_a);
        assert_eq!(ed.path_of(j), Some(b.clone()));
        assert!(
            ed.is_preview(j),
            "미리보기 표시 = 색(제목 접두 없음 · 09-28)"
        );
        assert_eq!(ed.shown_title(j), "b.sql");
        // 편집 → 승격(표식 사라짐).
        ed.cur_mut().set_text("B changed");
        assert!(ed.poll_preview());
        assert!(!ed.is_preview(j));
        assert!(ed.preview_id().is_none());
        // 3번 클릭 = 새 미리보기 탭(승격된 탭은 그대로).
        let k = ed.open_preview(&c, PreparedText::new("C".into()), Eol::Lf);
        assert_eq!(ed.len(), base + 2);
        assert!(ed.is_preview(k));
        assert_ne!(ed.tab_id(k), id_a);
        // 이미 연 파일을 다시 클릭 = 그 탭으로(새로 만들지 않는다).
        let j2 = ed.open_preview(&b, PreparedText::new("B".into()), Eol::Lf);
        assert_eq!(j2, j);
        assert_eq!(ed.len(), base + 2);
        // 더블클릭 = 승격.
        assert!(ed.promote_path(&c));
        assert!(!ed.is_preview(k));
        assert!(!ed.promote_path(&dir.join("none.sql")));
        // 탭 본체 더블클릭 = 승격(첫 클릭은 아님 · 두 번째가 시간 안이면).
        let p = ed.open_preview(&a, PreparedText::new("A".into()), Eol::Lf);
        let t0 = std::time::Instant::now();
        assert!(!ed.note_tab_click(p, t0));
        assert!(ed.is_preview(p));
        assert!(ed.note_tab_click(p, t0 + std::time::Duration::from_millis(100)));
        assert!(ed.promote_tab(p) && !ed.is_preview(p));
        assert!(!ed.promote_tab(p), "이미 정식");
        ed.close_tab_forced(p);
        // 닫으면 미리보기 없음.
        let m = ed.open_preview(&a, PreparedText::new("A".into()), Eol::Lf);
        ed.close_tab_forced(m);
        assert!(ed.preview_id().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn large_levels_limit_extensions_and_syntax() {
        assert!(!feature_limited(0, 1) && feature_limited(1, 1) && feature_limited(2, 1));
        assert!(!feature_limited(1, 2) && feature_limited(2, 2));
        assert!(!feature_limited(2, 0), "0 = 제한하지 않는다");
        let base = nexa_ctl::BracketOpts::default();
        let q = large_bracket_opts(&base);
        assert!(!q.rainbow && !q.unmatched && q.match_mode == 0 && q.max_chars == 0);
        assert_eq!(
            q.auto_close, base.auto_close,
            "자동 닫기 = 편집 코어 · 그대로"
        );

        let mut ed = editors();
        ed.set_large_cfg([(0, 1000), (0, 3000)]);
        let l1 = "select 1;".to_string() + &String::from(char::from(10));
        ed.open_file(
            Path::new("/tmp/nsql-test/lv1.sql"),
            l1.repeat(1500),
            Eol::Lf,
        );
        let i = ed.active();
        assert_eq!(ed.active_large().0, 1);
        assert!(
            ed.bufs[i].highlighter().is_some(),
            "L1 = 구문 강조 유지(기본 기준 L2)"
        );
        ed.set_large_feature_levels(1, 1);
        assert!(
            ed.bufs[i].highlighter().is_none(),
            "기준을 L1로 = L1 탭도 끈다"
        );
        ed.set_large_feature_levels(1, 0);
        assert!(
            ed.bufs[i].highlighter().is_some(),
            "0 = 제한 없음 → 되돌린다"
        );
        ed.set_large_feature_levels(1, 2);
        ed.open_file(
            Path::new("/tmp/nsql-test/lv2.sql"),
            l1.repeat(3500),
            Eol::Lf,
        );
        let j = ed.active();
        assert_eq!(ed.active_large().0, 2);
        assert!(ed.bufs[j].highlighter().is_none(), "L2 = 구문 강조 끔");
        assert_eq!(ed.toggle_large_force(), Some(true));
        assert!(ed.bufs[j].highlighter().is_some(), "강제로 켜기 = 되돌린다");
    }

    fn editors() -> Editors {
        Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()))
    }

    /// 적재 자리 탭: 만들면 활성 · 비어 있고 편집되지 않으며 경로가 없다 · 그동안 **다른 탭은 그대로 편집된다** ·
    /// 채우면 활성 탭을 바꾸지 않고 본문·경로·줄끝이 들어가며 편집이 풀리고 더러움이 아니다.
    #[test]
    fn placeholder_tab_isolates_loading() {
        let mut ed = editors();
        let first = ed.active_id();
        let id = ed.begin_load_tab("big.sql");
        assert!(ed.active_loading() && ed.is_loading_id(id));
        assert!(
            ed.active_path().is_none(),
            "저장해도 원본을 덮지 않게 경로가 없다"
        );
        assert!(ed.cur().is_read_only());
        assert_eq!(ed.cur().text(), "");
        assert!(!ed.is_dirty(ed.active()));
        // 다른 탭으로 가서 편집한다 — 적재 중에도 된다.
        let i0 = ed.index_of_id(first).expect("first tab");
        ed.switch(i0);
        assert!(!ed.active_loading());
        ed.cur_mut().set_text("select 1;");
        // 뒤에서 적재가 끝난다: 활성 탭은 그대로.
        let p = Path::new("/tmp/nsql-test/big.sql");
        let at = ed.fill_loaded(
            id,
            Some(p),
            "big.sql",
            "big.sql",
            PreparedText::new("select 2;\nselect 3;\n".into()),
            Eol::Crlf,
        );
        let at = at.expect("tab alive");
        assert_eq!(
            ed.active_id(),
            first,
            "채워도 사용자가 있던 탭을 빼앗지 않는다"
        );
        assert_eq!(ed.cur().text(), "select 1;");
        assert!(!ed.is_loading_id(id));
        ed.switch(at);
        assert_eq!(ed.cur().text(), "select 2;\nselect 3;\n");
        assert_eq!(ed.active_path().as_deref(), Some(p));
        assert_eq!(ed.active_eol(), Eol::Crlf);
        assert!(!ed.cur().is_read_only() && !ed.is_dirty(at));
        assert_eq!(ed.path_tab(p), Some(at));
    }

    /// 적재 중에 자리 탭을 닫으면 채우기는 조용히 버려진다(호스트가 그 적재를 취소한다).
    #[test]
    fn fill_after_close_is_dropped() {
        let mut ed = editors();
        let id = ed.begin_load_tab("gone.sql");
        let i = ed.index_of_id(id).expect("tab");
        ed.close_tab(i);
        ed.reap_views();
        assert!(ed.index_of_id(id).is_none());
        let r = ed.fill_loaded(
            id,
            None,
            "gone.sql",
            "gone.sql",
            PreparedText::new("x".into()),
            Eol::Lf,
        );
        assert!(r.is_none() && !ed.is_loading_id(id));
    }

    /// 큰 본문은 채울 때 단계가 정해지고 저장본 사본을 만들지 않는다 · 제목 있는 탭은 Script_N 번호를 쓰지 않는다.
    #[test]
    fn large_fill_skips_saved_copy_and_counter_is_stable() {
        let mut ed = editors();
        ed.set_large_cfg([(0, 1000), (0, 0)]);
        let body = "select 1;\n".repeat(1500);
        ed.open_file(Path::new("/tmp/nsql-test/l1.sql"), body.clone(), Eol::Lf);
        let i = ed.active();
        assert_eq!(ed.active_large(), (1, false));
        assert!(ed.saved[i].is_empty(), "큰 파일 = 저장본 사본 없음");
        assert!(!ed.is_dirty(i));
        assert_eq!(ed.cur().text(), body);
        // 같은 경로를 다시 열면 새 탭이 아니라 그 탭.
        let n = ed.len();
        ed.open_file(Path::new("/tmp/nsql-test/l1.sql"), "other".into(), Eol::Lf);
        assert_eq!((ed.len(), ed.active()), (n, i));
        ed.new_tab(None);
        assert_eq!(
            ed.titles[ed.active()],
            "Script_2",
            "파일 탭은 번호를 먹지 않는다"
        );
    }
}

/// 동시 편집 칸을 놓는 방식(T-135 · `editor.split_layout`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SplitLayout {
    /// 열 — 좌우로 나란히(종전).
    Columns,
    /// 행 — 위에서 아래로.
    Rows,
    /// 격자 — 두 행(앞 절반이 윗줄 · 나머지가 아랫줄 · 줄마다 폭을 고르게).
    Grid,
}

impl SplitLayout {
    fn parse(v: &str) -> Self {
        match v {
            "rows" => SplitLayout::Rows,
            "grid" => SplitLayout::Grid,
            _ => SplitLayout::Columns,
        }
    }
}

/// 동시 편집 칸 `k`(0..n)의 영역(순수) — 배치 방식에 따라 [`split_column`] · [`split_row`]를 조합한다.
/// 격자 = 윗줄 `ceil(n/2)` 칸 · 아랫줄 나머지(n = 2 → 위아래 · 3 → 위 둘 + 아래 하나(전체 폭) · 4 → 2×2).
fn split_cell(body: Rect, k: usize, n: usize, gap: i32, layout: SplitLayout) -> Rect {
    match layout {
        SplitLayout::Columns => split_column(body, k, n, gap),
        SplitLayout::Rows => split_row(body, k, n, gap),
        SplitLayout::Grid => {
            if n < 2 {
                return body;
            }
            let top = n.div_ceil(2);
            let (row, col, cols) = if k < top {
                (0, k, top)
            } else {
                (1, k - top, n - top)
            };
            split_column(split_row(body, row, 2, gap), col, cols, gap)
        }
    }
}

/// 칸 `k`(0..n)의 영역 — 높이를 n등분(마지막 칸이 나머지) · 칸 사이 `gap` px 구분선.
fn split_row(body: Rect, k: usize, n: usize, gap: i32) -> Rect {
    let n = n.max(1) as i32;
    let k = k as i32;
    let h = (body.h - gap * (n - 1)) / n;
    let y = body.y + k * (h + gap);
    let height = if k == n - 1 { body.y + body.h - y } else { h };
    Rect::new(body.x, y, body.w, height.max(0))
}

/// 동시 편집 칸 `k`(0..n)의 영역 — 폭을 n등분(마지막 칸이 나머지) · 칸 사이 `gap` px 구분선.
fn split_column(body: Rect, k: usize, n: usize, gap: i32) -> Rect {
    let n = n.max(1) as i32;
    let k = k as i32;
    let w = (body.w - gap * (n - 1)) / n;
    let x = body.x + k * (w + gap);
    let width = if k == n - 1 { body.right() - x } else { w };
    Rect::new(x, body.y, width.max(0), body.h)
}

/// ★ 탭 바 클릭 → 동시 편집 집합(순수 · MC/DC 테스트) — 사용자 09-22: Shift(연속) 또는 Ctrl(개별) + 좌클릭으로 최대 `max`개.
/// 돌려주는 값 = (집합 · 새 활성 탭). 집합이 2개 미만이면 빈 집합(단일 모드).
/// - 수식키 없음 = `([], i)` · Ctrl = 토글(상한이면 무시 · 활성을 빼면 남은 첫 칸이 활성) · Shift = 활성~i 연속(활성 쪽부터 `max`개).
pub(crate) fn split_plan(
    active: usize,
    split: &[usize],
    i: usize,
    shift: bool,
    primary: bool,
    max: usize,
    len: usize,
) -> (Vec<usize>, usize) {
    let max = max.max(1);
    if i >= len {
        return (split.to_vec(), active);
    }
    if !shift && !primary {
        return (Vec::new(), i);
    }
    let base: Vec<usize> = if split.is_empty() {
        vec![active]
    } else {
        split.to_vec()
    };
    let (mut set, act) = if primary {
        let mut set = base;
        if let Some(pos) = set.iter().position(|&s| s == i) {
            set.remove(pos);
            let act = if i == active {
                set.first().copied().unwrap_or(i)
            } else {
                active
            };
            (set, act)
        } else if set.len() >= max {
            return (if set.len() >= 2 { set } else { Vec::new() }, active);
        } else {
            set.push(i);
            set.sort_unstable();
            (set, i)
        }
    } else {
        // Shift = 활성에서 i 쪽으로 연속 · 활성 쪽부터 max개.
        let (lo, hi) = if i >= active {
            (active, i.min(active + max - 1))
        } else {
            (i.max((active + 1).saturating_sub(max)), active)
        };
        let set: Vec<usize> = (lo..=hi).collect();
        let act = if set.contains(&i) {
            i
        } else if i > active {
            hi
        } else {
            lo
        };
        (set, act)
    };
    if set.len() < 2 {
        set.clear();
    }
    (set, act)
}

#[cfg(test)]
mod split_tests {
    use super::*;

    /// 칸에 든 탭 = 탭 줄의 묶임 표식(상단 줄 · 사용자 09-22) · 단일 복귀 = 전부 해제.
    /// ★ T-39b/T-69(10-30 · 67 §8-3·§8-5): 층 조합 — 전역만 · +프로젝트 `[sql]`(탭 폭만) · 다른 구문 탭은 영향 없음 · 탭 재정의가 이김 ·
    /// 층을 비우면 전역으로 복귀 · 구문 전환이 층을 따라간다.
    #[test]
    fn syntax_indent_layers_resolve_nearest_first() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        ed.syntax_defaults.clear();
        ed.set_indent(4, true);
        ed.new_tab(Some("a.sql".into()));
        ed.new_tab(Some("b.txt".into()));
        let (sql, txt) = (ed.len() - 2, ed.len() - 1);
        assert_eq!(ed.indent(), (4, true));
        let mut m = std::collections::BTreeMap::new();
        m.insert("sql".to_string(), (Some(2), None));
        ed.set_syntax_indent(m);
        assert_eq!(ed.indent(), (4, true), "Plain Text 탭은 그대로");
        ed.tab_click(sql, false, false);
        assert_eq!(ed.indent(), (2, true), "SQL 탭 = 프로젝트 [sql] 층");
        ed.set_tab_indent(8, false);
        assert_eq!(ed.indent(), (8, false), "탭 재정의가 이긴다");
        ed.set_indent_of(sql, None);
        assert_eq!(ed.indent(), (2, true));
        ed.set_syntax_indent(std::collections::BTreeMap::new());
        assert_eq!(ed.indent(), (4, true), "층을 비우면 전역");
        ed.tab_click(txt, false, false);
        let mut m = std::collections::BTreeMap::new();
        m.insert("sql".to_string(), (None, Some(false)));
        ed.set_syntax_indent(m);
        assert!(ed.set_syntax("SQL"));
        assert_eq!(ed.indent(), (4, false), "구문 전환이 층을 따라간다");
        // 문법 층(Packages) 아래 · 프로젝트 층이 위: 문법 층 탭 폭 2 + 프로젝트 층 공백 끔 → (2, false) · 프로젝트 층을 비우면 (2, true).
        let mut d = std::collections::BTreeMap::new();
        d.insert("sql".to_string(), (Some(2), Some(true)));
        ed.set_syntax_defaults(d);
        assert_eq!(ed.indent(), (2, false), "문법 층 위에 프로젝트 층");
        ed.set_syntax_indent(std::collections::BTreeMap::new());
        assert_eq!(ed.indent(), (2, true), "프로젝트 층 없음 = 문법 층");
    }

    /// T-160 탭 제자리 이름 편집: Enter = 확정 · Esc = 취소 · 바깥 누름 = 확정하고 그 클릭은 삼키지 않는다 · 편집 중 닫힌 탭은
    /// 버린다(다른 탭 이름을 바꾸지 않는다) · 포커스 표시는 편집 동안 상자 하나뿐.
    #[test]
    fn inline_tab_rename_commits_cancels_and_follows_the_tab_id() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        ed.set_bounds(Rect::new(0, 0, 1200, 600), 1.0);
        ed.new_tab(Some("one".into()));
        ed.new_tab(Some("two".into()));
        let (a, b) = (ed.len() - 2, ed.len() - 1);
        assert!(
            !ed.begin_rename(b),
            "탭 자리는 마지막 그리기 기준 — 그리기 전이면 프롬프트로"
        );
        // 탭 자리는 탭 바를 한 번 그려야 나온다(측정 전용 그리기 문맥).
        ed.paint_tabs(&mut nexa_ctl::controls::ProbeCtx, &Theme::dark());
        ed.cur_mut().set_focused(true);
        let mut inv = Invalidations::default();
        let key = |k: Key| InputEvent::Key {
            key: k,
            shift: false,
            primary: false,
        };
        let type_in = |ed: &mut Editors, text: &str| {
            let mut inv = Invalidations::default();
            for c in text.chars() {
                assert!(ed.rename_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv));
            }
        };

        // 탭 바의 보통 누름은 그대로 탭을 바꾼다(이름 편집 배선이 클릭을 삼키지 않는다).
        let ra = ed.tab_rect(a).expect("탭 자리");
        let click = |ed: &mut Editors, x: i32, y: i32| {
            let mut inv = Invalidations::default();
            let d = ed.route_tabs(
                &InputEvent::MouseDown {
                    x,
                    y,
                    shift: false,
                    primary: false,
                },
                &mut inv,
            );
            let u = ed.route_tabs(&InputEvent::MouseUp { x, y }, &mut inv);
            (d, u)
        };
        assert_eq!(ed.active(), b);
        click(&mut ed, ra.x + ra.w / 2, ra.y + ra.h / 2);
        assert_eq!(ed.active(), a, "탭 누름 = 전환");
        assert!(!ed.renaming(), "한 번 누름은 편집을 시작하지 않는다");
        ed.switch(b);

        // 확정: 전체 선택 상태에서 친 글이 이름을 바꾼다.
        assert!(ed.begin_rename(b), "보이는 탭이면 시작된다");
        assert_eq!(ed.rename_state(), Some((b, "two".to_string())));
        assert!(
            !ed.cur().is_focused(),
            "편집 동안 본문 상자의 포커스 표시는 끈다"
        );
        type_in(&mut ed, "report");
        assert_eq!(ed.rename_state(), Some((b, "report".to_string())));
        assert!(ed.rename_event(&key(Key::Enter), &mut inv));
        assert!(!ed.renaming());
        assert_eq!(ed.title_of(b), "report");
        assert_eq!(ed.take_renamed(), Some(b));
        assert_eq!(ed.take_renamed(), None, "한 번만");
        assert!(ed.cur().is_focused(), "끝나면 본문 포커스 표시를 되돌린다");

        // 취소: 이름 그대로.
        assert!(ed.begin_rename(b));
        type_in(&mut ed, "zzz");
        assert!(ed.rename_event(&key(Key::Escape), &mut inv));
        assert_eq!(ed.title_of(b), "report");
        assert_eq!(ed.take_renamed(), None);

        // 바깥 누름: 확정하되 그 클릭은 삼키지 않는다 · 상자 안 누름은 삼킨다.
        assert!(ed.begin_rename(b));
        type_in(&mut ed, "final");
        let r = ed.tab_rect(b).expect("탭 자리");
        let down = |x: i32, y: i32| InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        };
        assert!(ed.rename_event(&down(r.x + r.w / 2, r.y + r.h / 2), &mut inv));
        assert!(ed.renaming(), "상자 안 누름 = 편집 계속");
        assert!(!ed.rename_event(&down(600, 400), &mut inv));
        assert!(!ed.renaming());
        assert_eq!(ed.title_of(b), "final");
        assert_eq!(ed.take_renamed(), Some(b));

        // 빈 글 확정 = 그대로 · 같은 글 = 바뀐 것으로 치지 않는다.
        assert!(ed.begin_rename(a));
        assert!(ed.rename_event(&key(Key::Enter), &mut inv));
        assert_eq!(ed.take_renamed(), None);

        // 편집 중 그 탭이 닫히면 버린다 — 남은 탭의 이름은 그대로.
        let _ = ed.take_renamed();
        assert!(ed.begin_rename(a));
        type_in(&mut ed, "ghost");
        ed.close_tab(a);
        assert!(
            !ed.rename_event(&key(Key::Enter), &mut inv),
            "편집이 사라졌다"
        );
        assert!((0..ed.len()).all(|i| ed.title_of(i) != "ghost"));
    }

    #[test]
    fn grouped_tabs_follow_split_set() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        let base = ed.len() - 1;
        ed.new_tab(None);
        ed.new_tab(None);
        ed.tab_click(base + 1, true, false);
        assert!(ed.tabs.is_grouped(base + 1) && ed.tabs.is_grouped(base + 2));
        assert!(!ed.tabs.is_grouped(base));
        ed.tab_click(base, false, false);
        assert!((0..ed.len()).all(|i| !ed.tabs.is_grouped(i)));
    }

    /// ★ T-498(11-20): ① 새 탭은 입력 포커스를 이어받는다 — 복원처럼 `new_tab(Some)`만 잇달아 부른 뒤에도 활성 탭에 타이핑·붙여넣기가
    ///   들어간다(종전 = 포커스가 처음 탭에 남아 `paste`가 조용히 버려짐) · 포커스는 한 탭에만. ② 새 무제 탭 제목은 열린 탭과 겹치지
    ///   않는다(복원된 `Script_2` 뒤의 새 탭 = `Script_3`).
    #[test]
    fn new_tab_takes_focus_and_never_reuses_an_open_title() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        ed.cur_mut().set_focused(true);
        // 프로젝트 복원과 같은 순서: 제목 있는 탭 둘 → 활성 탭 고르기 → 옛 첫 탭 닫기.
        ed.new_tab(Some("Script_1".into()));
        ed.cur_mut().set_text("SELECT 'base' FROM dual");
        ed.new_tab(Some("Script_2".into()));
        let focused: Vec<bool> = (0..ed.len())
            .map(|i| ed.tab_box(i).is_some_and(TextBox::is_focused))
            .collect();
        assert_eq!(focused.iter().filter(|f| **f).count(), 1, "{focused:?}");
        assert!(ed.cur().is_focused(), "새 탭이 포커스를 이어받는다");
        let first = ed.tab_id(0);
        ed.switch_to_id(ed.tab_id(1));
        if let Some(i) = ed.index_of_id(first) {
            ed.close_tab_forced(i);
        }
        assert!(ed.cur().is_focused(), "돌아온 탭에도 포커스");
        let mut inv = Invalidations::default();
        let end = ed.cur().buf().len();
        ed.cur_mut().select_range(end, end, &mut inv);
        ed.cur_mut().paste(" -- pasted", &mut inv);
        assert_eq!(ed.cur().text(), "SELECT 'base' FROM dual -- pasted");
        // 새 무제 탭 = 열린 제목과 겹치지 않는 다음 번호.
        ed.new_tab(None);
        assert_eq!(ed.title_of(ed.active()), "Script_3");
        let mut titles: Vec<String> = (0..ed.len()).map(|i| ed.title_of(i)).collect();
        titles.sort();
        titles.dedup();
        assert_eq!(titles.len(), ed.len(), "{titles:?}");
        // 포커스가 편집기에 없으면(그리드 등) 새 탭도 포커스 없이.
        ed.cur_mut().set_focused(false);
        ed.new_tab(None);
        assert!(!ed.cur().is_focused());
    }

    /// 프로젝트 닫기 = 처음 실행 상태(사용자 09-23): 탭 전부(파일 · 미저장 스크립트 · 묶음) → 빈 `Script_1` 하나 · 번호 1부터.
    #[test]
    fn reset_to_initial_leaves_one_blank_script() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        let base = ed.len() - 1;
        ed.new_tab(None);
        ed.cur_mut().set_text("dirty scratch");
        ed.open_file(Path::new("C:/x/a.sql"), "-- a".into(), Eol::Lf);
        ed.cur_mut().set_text("-- a edited");
        ed.tab_click(base, true, false); // 묶음
        assert!(ed.len() >= 3 && ed.is_split());
        ed.reset_to_initial();
        assert_eq!(ed.len(), 1);
        assert_eq!(ed.title_of(0), "Script_1");
        assert!(ed.path_of(0).is_none());
        assert_eq!(ed.cur().text(), "");
        assert!(!ed.is_dirty(0) && !ed.is_split() && ed.preview_id().is_none());
    }

    /// ★ 경로 없는 탭 표식 = 내용 기준(사용자 10-16): 새 탭 × · 글 넣음 ● · 원복(비움) × · `mark_clean` 뒤 그 본문이 저장 지점.
    #[test]
    fn scratch_tab_unsaved_follows_content() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        let i = ed.active();
        assert!(!ed.is_unsaved(i), "new empty tab is clean");
        ed.cur_mut().set_text("a");
        assert!(ed.is_unsaved(i), "typed = unsaved");
        ed.cur_mut().set_text("");
        assert!(!ed.is_unsaved(i), "reverted to saved point = clean again");
        ed.cur_mut().set_text("CREATE VIEW v AS SELECT 1");
        ed.mark_clean(i);
        assert!(
            !ed.is_unsaved(i),
            "mark_clean = opened source is the saved point"
        );
        ed.cur_mut().set_text("CREATE VIEW v AS SELECT 2");
        assert!(ed.is_unsaved(i));
        ed.cur_mut().set_text("CREATE VIEW v AS SELECT 1");
        assert!(!ed.is_unsaved(i), "back to opened text = clean");
    }

    /// ★ 점(●)은 글을 넣은 **다음 틱**에 바로(사용자 10-16 "포커스가 움직여야 반영됨" 결함): 제목이 그대로여도 `refresh_dirty`가 참.
    #[test]
    fn refresh_dirty_sees_dot_change_without_title_change() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        let i = ed.active();
        assert!(!ed.refresh_dirty(), "nothing changed yet");
        ed.cur_mut().set_text("a");
        assert!(ed.refresh_dirty(), "typed → dot appears this tick");
        assert_eq!(ed.shown_dirty.get(i), Some(&true));
        assert!(!ed.refresh_dirty(), "steady");
        ed.cur_mut().set_text("");
        assert!(ed.refresh_dirty(), "reverted → dot gone this tick");
        assert_eq!(ed.shown_dirty.get(i), Some(&false));
    }

    /// 묶인 탭의 상단 줄 = **각 탭 자기 유형 색**(미저장 = 경고색 · 파일 = 강조색 · 사용자 09-23 "각 탭의 색을 유지").
    #[test]
    fn grouped_tabs_keep_their_own_kind_color() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        let base = ed.len() - 1;
        // ★ 10-16: 경로 없는 탭도 **내용 기준**(새 빈 탭 = 깨끗 = 파일 색 · 사용자 "수정 없는 탭은 ×") → 미저장(경고) 색을 보려면 글을 넣는다.
        ed.cur_mut().set_text("select 1");
        assert!(ed.is_unsaved(base), "scratch with text is unsaved");
        let (warn, accent, dim) = (
            nexa_ctl::Color(0xFF8000),
            nexa_ctl::Color(0x0064FF),
            nexa_ctl::Color(0x5A5A5A),
        );
        ed.set_tab_line_colors([Some(warn), Some(accent), Some(dim)]);
        ed.open_file(Path::new("C:/x/a.sql"), "-- a".into(), Eol::Lf);
        let file = ed.active();
        ed.tab_click(base, true, false); // Shift+클릭 = 둘을 묶는다.
        assert!(ed.tabs.is_grouped(base) && ed.tabs.is_grouped(file));
        assert_eq!(ed.tabs.tab_color(base), Some(warn), "scratch keeps warn");
        assert_eq!(ed.tabs.tab_color(file), Some(accent), "file keeps accent");
        // 색 설정이 뒤에 바뀌어도 탭별 색이 같이 따라온다.
        let warn2 = nexa_ctl::Color(0xC80000);
        ed.set_tab_line_colors([Some(warn2), Some(accent), Some(dim)]);
        assert_eq!(ed.tabs.tab_color(base), Some(warn2));
    }

    /// T-135 칸 배치: 어느 방식이든 칸들이 서로 겹치지 않고 · 본문 안에 있고 · 넓이의 합 + 구분선 = 본문(빈 구멍 0) ·
    /// 열 = 종전 함수와 같다 · 행 = 전체 폭 · 격자 = n 2 → 위아래 · 3 → 위 둘 + 아래 전체 폭 · 4 → 2×2.
    #[test]
    fn split_cell_layouts_tile_the_body() {
        let body = Rect::new(10, 20, 1003, 701);
        let gap = 2;
        for layout in [SplitLayout::Columns, SplitLayout::Rows, SplitLayout::Grid] {
            for n in 2..=4usize {
                let cells: Vec<Rect> = (0..n)
                    .map(|k| split_cell(body, k, n, gap, layout))
                    .collect();
                for (a, ra) in cells.iter().enumerate() {
                    assert!(ra.w > 0 && ra.h > 0, "{layout:?} {n} {a}");
                    assert!(
                        ra.x >= body.x
                            && ra.y >= body.y
                            && ra.right() <= body.right()
                            && ra.y + ra.h <= body.y + body.h,
                        "{layout:?} {n} {a}: 본문 밖"
                    );
                    for rb in cells.iter().skip(a + 1) {
                        let apart = ra.right() + gap <= rb.x
                            || rb.right() + gap <= ra.x
                            || ra.y + ra.h + gap <= rb.y
                            || rb.y + rb.h + gap <= ra.y;
                        assert!(apart, "{layout:?} {n}: 칸이 겹치거나 구분선 자리가 없다");
                    }
                }
                // 구분선 넓이 = 그리기 규칙과 같게(안쪽 오른쪽 가장자리 · 안쪽 아래 가장자리(+ 모서리)).
                let mut area: i64 = 0;
                for r in &cells {
                    area += i64::from(r.w) * i64::from(r.h);
                    if r.right() < body.right() {
                        area += i64::from(gap) * i64::from(r.h);
                    }
                    if r.y + r.h < body.y + body.h {
                        let w = (r.w + gap).min(body.right() - r.x);
                        area += i64::from(w) * i64::from(gap);
                    }
                }
                assert_eq!(
                    area,
                    i64::from(body.w) * i64::from(body.h),
                    "{layout:?} {n}: 빈 구멍이나 겹침"
                );
            }
        }
        for n in 2..=4 {
            for k in 0..n {
                assert_eq!(
                    split_cell(body, k, n, gap, SplitLayout::Columns),
                    split_column(body, k, n, gap)
                );
                assert_eq!(split_cell(body, k, n, gap, SplitLayout::Rows).w, body.w);
            }
        }
        let g = |k, n| split_cell(body, k, n, gap, SplitLayout::Grid);
        assert_eq!(g(0, 2).w, body.w);
        assert!(g(1, 2).y > g(0, 2).y, "둘 = 위아래");
        assert_eq!((g(0, 3).y, g(1, 3).y), (body.y, body.y));
        assert_eq!(g(2, 3).w, body.w, "셋째 = 아랫줄 전체 폭");
        assert_eq!((g(2, 4).x, g(3, 4).y), (g(0, 4).x, g(2, 4).y), "넷 = 2×2");
        assert_eq!(SplitLayout::parse("rows"), SplitLayout::Rows);
        assert_eq!(SplitLayout::parse("grid"), SplitLayout::Grid);
        assert_eq!(SplitLayout::parse("?"), SplitLayout::Columns);
    }

    /// MC/DC — 수식키 없음 · Ctrl 추가/제거/상한/활성 제거 · Shift 앞·뒤·상한 · 범위 밖.
    #[test]
    fn split_plan_rules() {
        // 수식키 없음 = 단일 전환.
        assert_eq!(split_plan(0, &[0, 1], 2, false, false, 3, 5), (vec![], 2));
        // Ctrl: 단일에서 하나 더 = 둘 · 새 탭이 활성.
        assert_eq!(split_plan(0, &[], 2, false, true, 3, 5), (vec![0, 2], 2));
        // Ctrl: 이미 있는 것 = 제거 → 하나 남으면 단일.
        assert_eq!(split_plan(2, &[0, 2], 2, false, true, 3, 5), (vec![], 0));
        assert_eq!(
            split_plan(0, &[0, 2, 4], 2, false, true, 3, 5),
            (vec![0, 4], 0)
        );
        // Ctrl: 상한이면 무시(집합·활성 그대로).
        assert_eq!(
            split_plan(0, &[0, 1, 2], 3, false, true, 3, 5),
            (vec![0, 1, 2], 0)
        );
        // Shift: 앞으로 연속 · 상한만큼.
        assert_eq!(split_plan(0, &[], 2, true, false, 3, 5), (vec![0, 1, 2], 2));
        assert_eq!(split_plan(0, &[], 4, true, false, 3, 5), (vec![0, 1, 2], 2));
        // Shift: 뒤로 연속.
        assert_eq!(split_plan(4, &[], 1, true, false, 3, 5), (vec![2, 3, 4], 2));
        // Shift: 같은 탭 = 단일.
        assert_eq!(split_plan(1, &[], 1, true, false, 3, 5), (vec![], 1));
        // 범위 밖 = 불변.
        assert_eq!(
            split_plan(0, &[0, 1], 9, true, false, 3, 5),
            (vec![0, 1], 0)
        );
        // 칸 폭: 3칸 · 1px 구분선 · 마지막 칸이 나머지.
        let b = Rect::new(10, 0, 302, 100);
        assert_eq!(split_column(b, 0, 3, 1), Rect::new(10, 0, 100, 100));
        assert_eq!(split_column(b, 1, 3, 1), Rect::new(111, 0, 100, 100));
        assert_eq!(split_column(b, 2, 3, 1), Rect::new(212, 0, 100, 100));
    }
}

/// 메모리 맵 보고(docs/80): 탭마다 본문·되돌리기 기록·그리기 캐시(nexa-ctl `TextBox::mem_parts`).
impl MemSource for Editors {
    fn mem_report(&self, acc: &mut Acc) {
        for i in 0..self.len() {
            if let Some(b) = self.tab_box(i) {
                let (text, hist, cache) = b.mem_parts();
                acc.add(Cat::EditorText, text as u64);
                acc.add(Cat::EditorHistory, hist as u64);
                acc.add(Cat::EditorCache, cache as u64);
            }
        }
    }
}

#[cfg(test)]
mod tab_history_tests {
    use super::*;

    /// 기록 우선 · 기록 없으면 이전/다음 · 경계(맨 끝 · 맨 앞)(MC/DC).
    #[test]
    fn pick_after_close_rules() {
        assert_eq!(
            pick_after_close(2, 4, Some(0), false),
            0,
            "기록이 있으면 그 탭"
        );
        assert_eq!(
            pick_after_close(2, 4, Some(9), true),
            3,
            "기록 index는 상한으로"
        );
        assert_eq!(pick_after_close(2, 4, None, false), 2, "다음 = 닫힌 자리");
        assert_eq!(pick_after_close(2, 4, None, true), 1, "이전 = 왼쪽");
        assert_eq!(pick_after_close(4, 4, None, false), 3, "끝을 닫으면 마지막");
        assert_eq!(pick_after_close(0, 3, None, true), 0, "맨 앞의 이전 = 0");
    }

    /// 기록은 메모리에서 활성 순서를 따라가고 · 닫힌 탭은 빠지며 · 상한을 넘기면 오래된 것부터 · 끄면 비운다.
    #[test]
    fn history_follows_active_and_drives_close() {
        let mut ed = Editors::new(true, true, false, Rc::new(SyntaxRegistry::load()));
        ed.set_tab_history_cfg(true, 3, true, false);
        let base = ed.len();
        ed.new_tab(None); // A
        ed.new_tab(None); // B
        ed.new_tab(None); // C
        let (a, b, c) = (base, base + 1, base + 2);
        ed.switch(a);
        ed.switch(c);
        let ids: Vec<u64> = ed.tab_history().iter().map(|(id, _)| *id).collect();
        assert_eq!(ids.len(), 3, "상한 3");
        assert_eq!(*ids.last().expect("last"), ed.tab_id(c));
        // C(활성)를 닫으면 → 기록의 최근 = A(그 자리의 다음 탭이 아니라).
        ed.close_tab_forced(c);
        assert_eq!(ed.active(), a, "기록 우선");
        // 기록 끔 + 다음 = 닫힌 자리(B가 A 자리로 온다).
        ed.set_tab_history_cfg(false, 3, true, false);
        assert!(ed.tab_history().is_empty());
        ed.switch(a);
        ed.close_tab_forced(a);
        assert_eq!(ed.active(), a.min(ed.len() - 1), "다음 = 그 자리");
        assert_eq!(ed.tab_id(ed.active()), ed.tab_id(b.min(ed.len() - 1)));
    }
}

/// 줄 시작부터 캐럿 앞까지의 글자열 → 시각 열(0 기준): 탭은 다음 탭 정지(`tab`의 배수)까지 · 그 밖 글자는 1(순수 함수 · 시험).
pub(crate) fn visual_col(chars: impl Iterator<Item = char>, tab: usize) -> usize {
    let mut col = 0usize;
    for c in chars {
        if c == '\t' {
            col = (col / tab + 1) * tab;
        } else {
            col += 1;
        }
    }
    col
}

#[cfg(test)]
mod visual_col_tests {
    use super::visual_col;

    #[test]
    fn tabs_expand_to_stops_like_sublime() {
        // 사용자 10-13 캡처: `\t,\tISNULL(T2.ZE_CD,'')\tAS\t\tZE_CD` = Sublime Column 42(탭 4).
        let line = "\t,\tISNULL(T2.ZE_CD,'')\tAS\t\tZE_CD";
        assert_eq!(visual_col(line.chars(), 4) + 1, 42);
        assert_eq!(visual_col("".chars(), 4), 0);
        assert_eq!(visual_col("abc".chars(), 4), 3);
        assert_eq!(visual_col("a\tb".chars(), 4), 5);
        assert_eq!(visual_col("abcd\t".chars(), 4), 8);
        assert_eq!(visual_col("\t".chars(), 2), 2);
    }
}
