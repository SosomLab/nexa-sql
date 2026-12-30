//! Nexa SQL GUI — M2 최소 슬라이스(DR-18 · 사용자 "GUI 최소 기능을 병행").
//!
//! 창 하나: 왼쪽 **접속 패널**([`connect`] — DB 종류·호스트·포트·DB·사용자·비밀번호·프로필 · Test/Connect/Save · 상태) / 오른쪽 SQL 편집기(고정폭 · nexa-ctl TextBox 다중행 · IME) + 결과 그리드(자체 가상화) / 하단 상태줄.
//! 연결 프로필(T-16b): 접속 칸에 프로필 이름만 넣고 Connect · 이름 칸 + 접속 문자열 + Save로 저장(비밀번호는 `nsql-vault` 봉투 · CLI `nsql conn`과 같은 폴더).
//! 실행은 워커 스레드의 [`nsql_run::Runner`]가 하고, 결과는 채널 + `EventLoopProxy`로 UI에 온다(UI 스레드는 기다리지 않는다).
//! 폰트: UI = 한글 UI 본, 편집기·그리드 = 고정폭(D2Coding 우선) + 한글 폴백([docs/14](../../../docs/14-fonts-and-feature-modules.md)).
//!
//! 키: `Ctrl/⌘+Enter` = 선택 영역(없으면 전체) 실행 · `F5` = 전체 실행 · `Ctrl/⌘+L` = 접속 필드로 ·
//! `Ctrl/⌘+⇧T` = 테마 순환(System→Light→Dark) · `Ctrl/⌘+⇧L` = 언어 전환(en↔ko) — 둘 다 `settings.conf`에 저장(T-37/38).
//! 문자열은 전부 `nsql-i18n`(기본 영어) · 테마는 `ui.theme` + OS 판정([`theme`]) · 글꼴 크기는 `ui.font_size`/`editor.font_size`.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod activity;
mod backups;
mod bookmarks;
mod bookmarks_panel;
mod clipboard;
#[cfg(all(unix, not(target_os = "macos")))]
mod clipboard_x11;
mod identq;

/// 설정 `clipboard.x11_native`의 사본 — 클립보드 함수는 `&self` 없이 불리므로 전역에 둔다(input.rs `NATURAL`과 같은 꼴).
static CLIP_NATIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
// 읽는 쪽은 Linux X11 경로(`clipboard.rs`)뿐 — macOS·Windows에서는 dead_code(CI `-D warnings` · 09-27 102차).
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub(crate) fn settings_clip_native() -> bool {
    CLIP_NATIVE.load(std::sync::atomic::Ordering::Relaxed)
}
fn set_clip_native(on: bool) {
    CLIP_NATIVE.store(on, std::sync::atomic::Ordering::Relaxed);
}
mod about_win;
mod colors_win;
mod conn_win;
mod connect;
mod copybtn;
mod crashlog;
mod dbms_icons;
/// ★ 2-pane diff 뷰어(T-283 2단계 · 비교 탭).
mod ddldecl;
mod diff_view;
mod drop_win;
mod editable;
mod editors;
mod enc;
mod eol;
mod exp_icons;
mod explorer;
mod explorers;
mod ext_panel;
mod ext_view;
mod output;
mod tbledit_view;
// 09-17 레인보우 플러그인 모듈 · 배선(설정→편집기 · 키맵 · 메뉴)은 다음 세션(T-119)
mod ai;
mod condbar;
mod dragchip;
mod driver_win;
mod extensions;
mod extfile;
mod file_win;
mod fileload;
mod filterbar;
mod findbar;
mod findobj_engine;
mod findobj_win;
mod gitstat;
mod grid;
mod gridedit_sql;
mod history;
#[cfg(test)]
mod hostile_tests;
mod icon;
mod imehint;
mod imestate;
#[cfg(all(unix, not(target_os = "macos")))]
mod imewatch;
mod import_win;
mod input;
mod input_win;
mod intel;
mod intel_card;
mod keymap;
mod keymap_file;
mod keys_win;
mod license_win;
mod listhead;
mod log_win;
mod macquit;
mod mem_win;
mod memstat;
mod memtrim;
mod menu_icons;
mod metacache;
mod objdetail;
mod order_win;
mod outline_panel;
mod pace;
mod palette;
mod parwalk;
mod pathvars_win;
mod png;
mod prefs_win;
mod present;
mod probe;
mod profvars_win;
mod project;
mod project_panel;
mod projsync;
mod results;
mod runtoast;
mod rx;
mod search_history;
mod search_panel;
mod sections;
mod sessions;
mod sessions_win;
mod settings_hint;
mod sqlprev_win;
mod statusbar;
mod syntax;
mod theme;
mod toast;
mod toolfloat;
mod toolicons;
mod txlog_win;
mod txwarn;
mod undofile;
mod valuepick;
mod vars_win;
mod varsfile;
mod winfocus;
mod wingeom;
mod winhost;
mod worker;

use about_win::{AboutAction, AboutWin};
use activity::ActivityBar;
use colors_win::{ColorTarget, ColorsAction, ColorsWin};
use conn_win::{ConnWin, ConnWinAction, ConnectMark, TestMark};
use connect::{ConnState, ConnectPanel, PanelAction};
use editors::Editors;
use explorer::{ExplorerAction, LiveReq};
use ext_panel::{ExtPanel, ExtPanelAction, ExtRow};
use file_win::{FileWin, FileWinAction};
use findbar::{FindAction, FindBar};
use keymap::{Chord, Keymap};
use keys_win::{KeysAction, KeysWin};
use license_win::{LicAction, LicView, LicenseWin};
use log_win::{LogWin, LogWinAction};
use nexa_ctl::controls::{SplitAxis, SplitBand, SplitEvent, Splitter};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::{FontSet, RasterCtx};
use nexa_ctl::theme::{FontPrefs, SlotFont, Theme};
use nexa_ctl::{
    ComboItem, Control, DockAction, DockLayout, EditCommand, EditCtxAction, InputEvent,
    Invalidations, Key as CtlKey, MenuBar, MenuDef, MenuEntry, TextBox, ToolDock, ToolGroup,
    ToolItem, ToolTone, Widget,
};
use nexa_dlg::PickerMode;
use nexa_gfx::{Font, Surface};
use nsql_core::Dialect;
use nsql_i18n::{t, tf, Msg};
use nsql_log::{LogEntry, LogKind, LogLayer, LogLevel};
use nsql_run::txlog::{Purpose as TxPurpose, TxOutcome};
use nsql_run::RunEvent;
use nsql_script::ConnectSpec;
use nsql_settings::{Settings, ThemeMode};
use nsql_vault::Vault;
use palette::{Palette, PaletteAction};
use prefs_win::{PrefsAction, PrefsWin};
use results::{PanelAction as ResultAction, ResultPanel, ResultTab};
use search_panel::{SearchCtx, SearchPanel};
use sessions_win::{SessRow, SessWinAction, SessionsWin};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use syntax::SyntaxRegistry;
use toolfloat::{FloatAction, ToolFloatWin};
use txlog_win::{TxLogAction, TxLogWin};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, Ime, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};
use worker::ConnOutcome;

/// UI 스레드를 깨우는 사용자 이벤트(워커가 보냄).
#[derive(Debug)]
struct Wake;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Editor,
    Grid,
    Explorer,
    Find,
    /// 파일 검색 패널(T-81a).
    Search,
    /// 확장 패널(검색 상자 · 사용자 09-19).
    Ext,
    /// 프로젝트 탐색기(docs/67 · 사용자 09-22).
    Project,
    /// 북마크 패널(docs/69 · 사용자 09-22).
    Bookmarks,
    /// 객체 상세 패널(docs/86 · 09-25).
    Details,
    /// 아웃라인 패널(docs/76 · 사용자 09-23).
    Outline,
    /// ★ Claude 패널(docs/110 · 사용자 11-11).
    Ai,
}

/// 저장소 읽기 스레드의 결과 한 벌(원천 · index · 추적 줄).
type ExtFetch = Vec<(
    extensions::manager::Source,
    Result<extensions::manager::Index, String>,
    extensions::manager::Trace,
)>;

/// ★ T-374: 확장 상세 메타 조회 스레드의 결과 한 벌(열쇠 = (저장소, 폴더) · 메타(실패 = None) · 추적 줄).
type ExtMetaGot = (
    (String, String),
    Option<extensions::manager::Meta>,
    extensions::manager::Trace,
);

/// 잃는 순간의 확인(Commit/Rollback) 뒤 이어질 동작(DR-30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TxAfter {
    CloseTab(usize),
    Disconnect,
    Exit,
    SwitchAuto,
}

use sessions::{ConnectIntent, Sess, SessionMode, TxItem, SHARED};

struct App {
    window: Option<Rc<Window>>,
    surface: Option<present::Presenter>,
    /// ★ 편집기 탭별 변수 표(탭 층 · D-135 · docs/63) — 실행마다 워커에 넘기고 `RunEvent::Vars`로 돌려받는다. 탭을 닫으면 버린다.
    tab_vars: std::collections::HashMap<u64, Vec<nsql_script::VarState>>,
    /// ★ 글로벌 변수 층(docs/63 §11 · 앱 전역 · `vars/global.sql` 보존 · 모든 세션에 전파) — 단일 원천.
    global_vars: Vec<nsql_script::VarState>,
    /// ★ 치환 변수 앱 전역 층(`DEFINE x GLOBAL` · T-153 후속 10-26 · 앱 수명 · 파일 보존은 후속) — 원천 · 모든 세션 러너에 전파.
    global_macros: Vec<(String, String, String)>,
    /// 오래된 변수 보존 파일 정리를 이번 실행에서 했는가(처음 쓸 때 1회).
    vars_pruned: bool,
    ui_font: Font,
    mono_font: Font,
    /// 결과 그리드·텍스트 보기 글꼴(설정 `grid.font_face` · None = UI 글꼴 · 사용자 09-16 Golden 참고).
    grid_font: Option<Font>,
    /// ★ 플래시 메시지 글꼴(설정 `ui.flash_font_face` · None = UI 글꼴 = 시스템 기본 · 사용자 10-07).
    flash_font: Option<Font>,
    theme: Theme,
    /// 앱 설정(언어·테마 모드·글꼴 크기) — 단축키로 바꾸면 즉시 저장.
    settings: Settings,
    scale: f32,
    /// 로그 창(별도 창 · `Ctrl/⌘+⇧G`).
    log_win: LogWin,
    txlog_win: TxLogWin,
    /// 세션 창(서버별 전체 세션 · 사용자 09-18) — 트랜잭션 로그 창과 같은 골격.
    sessions_win: SessionsWin,
    /// ★ 라이선스 창(docs/23 §4-4 · T-34) + 판정 문맥(단일 원천 · `check(Feature)`는 여기만).
    license_win: LicenseWin,
    licensing: nsql_license::Licensing,
    open_license: bool,
    /// ★ About 창(Help ▸ About · 09-27).
    about_win: AboutWin,
    /// ★ 객체 삭제 확인 창(모달 · 10-01 · `app/drop.rs`).
    drop_win: drop_win::DropWin,
    drop_req: Option<app::drop::DropReq>,
    open_drop: bool,
    drop_backup_wait: Option<explorers::GenWait>,
    /// ★ 객체 변경 전 백업 진행(114 §7-2 · 10-15) + 미뤄 둔 실행.
    objbk: Option<app::objbackup::ObjBackupRun>,
    /// 백업 게이트 한 번 건너뜀(재진입 · 삭제 창).
    objbk_skip_once: bool,
    /// ★ T-542: 지금 부르는 `run_text_in`의 본문이 활성 편집기 문서에서 왔다(`run_sql`만 세운다 → `Sess::run_from_doc`).
    run_doc_hint: bool,
    /// 주기 정리 다음 시각(`backup.prune_interval_min`).
    objbk_prune_next: Option<Instant>,
    /// ★ 운영 2단 확인을 **이미 거친** 실행 한 번(삭제 창 모달 2단 · 백업 뒤 재진입 · 114 G6 · 10-15): `run_text_in`이 소비한다.
    prod_confirmed_once: bool,
    /// ★ 보류 카드/토스트 [커밋] 뒤 "COMMIT + 남은 문장" 재진입 한 번(러너 `HoldPolicy.commit_ok`).
    hold_commit_ok_once: bool,
    /// ★ 삭제 창(모달 2단 뒤)의 DROP 한 번은 운영 보류를 건너뛴다(확인이 넷이 되지 않게 · 114 §10-1).
    hold_skip_once: bool,
    /// ★ CREATE 문 ↔ 실제 객체 비교(T-283): 서버 DDL을 기다리는 대상 · 마지막 비교(이름 · 서버 DDL · 차이 수 = "서버 DDL 열기"·덤프).
    compare_wait: Option<(app::compare::CompareTarget, explorers::GenWait)>,
    compare_last: Option<(String, String, usize)>,
    /// diff 뷰어로 연 비교 탭의 뷰 키(`compare:<객체>` · 다른 비교 탭은 1단계 꼴).
    compare_diff_key: String,
    /// ★ 글꼴 크기 HUD(사용자 10-07): 바뀐 영역 위 캡슐 `얼굴 · N px` · 영역 = 편집기 본문/그리드 · 얼굴 이름 = 적재된 글꼴 사슬의 첫 이름.
    zoom_hud: nexa_ctl::TextHud,
    zoom_hud_area: Rect,
    ui_face: String,
    mono_face: String,
    /// ★ Goto Anything(10-07): 프로젝트 폴더 파일 캐시(열거 중 = `goto_walk` · 열쇠 = 폴더 목록 · 시각 = 완료 때).
    goto_files: Vec<PathBuf>,
    /// ★ 파일 캐시의 세대(T-559): `goto_files`의 내용이나 폴더 구성(`goto_files_key`)이 **덧붙이기 말고** 바뀔 때마다 오른다 —
    ///   준비해 둔 팔레트 목록(`goto_proj_cache`)이 아직 맞는지의 열쇠(세대 + 길이).
    goto_gen: u64,
    /// 팔레트용으로 준비한 프로젝트 파일 목록(세대 · 길이 · 목록 · 마지막 쓴 시각) — 설정 `project.goto_cache_secs` 동안 다시 쓴다.
    goto_proj_cache: Option<(u64, usize, std::rc::Rc<palette::Src>, Instant)>,
    goto_files_key: Vec<PathBuf>,
    goto_files_at: Option<Instant>,
    /// 팔레트에 이미 보낸 파일 수 · 마지막 보낸 시각(100ms 스로틀).
    goto_sent: usize,
    goto_last_push: Instant,
    /// 재열거용 새 버퍼(옛 목록은 끝날 때까지 유지) · 새 버퍼로 모으는 중인가 · 상한(`project.scan_max`)에 닿았나.
    goto_files_new: Vec<PathBuf>,
    /// 파일 이름 소문자 캐시(`goto_files`와 같은 길이 · 프로젝트 탐색기 색인 모드) · 재열거용 새 버퍼.
    goto_lower: Vec<String>,
    goto_lower_new: Vec<String>,
    goto_into_new: bool,
    goto_capped: bool,
    goto_walk: Option<(
        std::sync::mpsc::Receiver<parwalk::DirMsg>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    )>,
    open_about: bool,
    status_lic_rect: Rect,
    /// 상태줄 자동 저장 표식(클릭 = 자동 저장 폴더 · `statusbar.autosave` · 09-28).
    status_autosave_rect: Rect,
    /// 메모리 맵 창(docs/80 · 모델리스 · 닫혀 있으면 비용 0).
    mem_win: mem_win::MemWin,
    /// ★ 객체 찾기 창(docs/113 · 모델리스).
    findobj_win: findobj_win::FindObjWin,
    /// ★ 객체 찾기 전용 엔진(113 §4 v2 · 서버 × 스키마 × 단계 작업 · 탐색기 스레드와 분리 · D-295).
    findobj_engine: findobj_engine::Engine,
    /// 열기 깃발(메뉴·팔레트·키 → 다음 `about_to_wait`) + 미리 넣을 검색어.
    open_findobj: Option<Option<String>>,
    /// 소스 탭이 열리면 이 줄로(객체 이름, 줄).
    /// 객체 찾기 창에서 연 소스 = (객체 이름 · 일치 줄 · 미리보기 탭인가) · 소스 도착 때 소비(113 §5 · 10-16).
    findobj_goto: Option<(String, String, u32, bool)>,
    /// ★ 객체 찾기 미리보기 **반응 계측 사슬**(10-16 사용자 "클릭·키 반응 차이 · 컨트롤이 받는 사건만 재면 맹점"): ① OS 사건이 창 처리기에
    ///   닿은 순간(`findobj_window_event` · OS 큐 대기 ms 포함) → ② 의도 확정 → ③ 호스트 수거·처리 → ④ 본문 도착(같은 탭 = 동기 · 새 객체 =
    ///   `[source]` 뒤) → ⑤ 메인 창 첫 그리기. 세 칸 = 단계 사이에 들고 다니는 시작점.
    fo_trace: Option<app::findobj::FoTrace>,
    fo_open_trace: Option<(Instant, &'static str)>,
    fo_paint: Option<(Instant, &'static str)>,
    /// 지금 처리 중인 객체 찾기 창 사건이 자체 시험 **합성**인가(OS 큐 대기 값을 찍지 않는다).
    fo_synth: bool,
    /// 객체 찾기 창 애니메이션 프레임의 다음 요청 시각(16 ms 간격 · 메인 창 WM_PAINT 굶김 방지 · 10-16).
    findobj_next_frame: Instant,
    /// 변수 값 입력 창(D-137) · 열기를 기다리는 요청(세션 id, 빠진 입력) — 창은 이벤트 루프가 있을 때(`about_to_wait`) 만든다.
    input_win: input_win::InputWin,
    /// SQL Preview 모달(탐색기 ▸ Generate SQL · docs/83 §4).
    sqlprev_win: sqlprev_win::SqlPrevWin,
    /// 열 차례인 미리보기(사건 루프 밖에서 온 탐색기 응답 → `el`이 있는 자리에서 연다).
    sqlprev_pending: Option<(
        nsql_catalog::GenSpec,
        Result<String, String>,
        Option<ConnectSpec>,
    )>,
    /// ★ 읽기 전용 글 창 요청(그리드 편집 SQL 미리보기 · 셀 값 보기 · docs/87): (제목, 본문).
    sqlprev_plain: Option<(String, String)>,
    /// ★ 테이블 구조 편집기(119 · 11-27): 적용 미리보기 요청(제목 · 스크립트) — 창은 이벤트 루프에서 연다.
    sqlprev_apply: Option<(String, String, bool)>,
    /// 열린 구조 편집기 탭(뷰 열쇠 `tbl:…` → 상태) — 탭을 닫으면 즉시 버린다(지연 생성 · 닫으면 0).
    tbledits: std::collections::HashMap<String, app::tbledit::TbTab>,
    /// 미리보기 창이 떠 있는 탭의 열쇠([적용]이 누구 것인지).
    tbledit_apply_key: Option<String>,
    /// 미리보기 창에 처음 보인 글 — [적용] 때 창의 글과 견줘 사용자가 고쳤는지 본다.
    tbledit_apply_shown: Option<String>,
    /// 적용 중인 문장 열(한 번에 하나).
    tbledit_run: Option<app::tbledit::TbRun>,
    /// 새 테이블 탭 번호.
    tbledit_seq: u32,
    /// 적용 마무리 안내 — 완료 처리의 끝에서 상태줄에 쓴다(실행 요약에 덮이지 않게).
    tbledit_note: Option<String>,
    /// 라이선스 안내(D-328)를 이번 실행에서 이미 확인했다.
    tbledit_notice_done: bool,
    /// 그리기 중 패닉이 난 편집기 탭(오류 경계 D-329) — 다음 동기화에서 걷는다.
    tbledit_panicked: Option<(String, String)>,
    /// ★ Import 창(89 §3-3 · T-236 B-3): 대상 (표 표기 · 파일 · 탐색기 칸의 서버) · 열 차례 · 취소 깃발 · 요청 번호.
    import_win: import_win::ImportWin,
    import_ctx: Option<app::import::ImportCtx>,
    import_pending: bool,
    /// ★ 127 §2-2: 살펴보기 스레드 · 순번(뒤늦은 응답 버림).
    import_inspect: Option<app::import::InspectJob>,
    import_seq: u64,
    import_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    import_key: u64,
    /// ★ T-8 GUI 2차: 진행 중인 결과 내보내기(취소 깃발 · 요청 번호 · 저장 창 열기 요청).
    export_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    export_key: u64,
    export_pick_pending: Option<String>,
    /// ★ D-448: 이번 저장 창의 형식(확장자 · 하위 메뉴에서 고른 것 · 기본 이름에 붙인다).
    export_ext: String,
    /// ★ D-448 원천 "조회된 행만" 백그라운드 쓰기(스레드 결과 수신 · 한가할 때 폴링).
    export_bg: Option<app::export::ExportJob>,
    /// 값 보기 창 열기 요청(그리드 → 다음 틱에 값 모드로 · 87 §5).
    sqlprev_value: Option<grid::ValueReq>,
    input_pending: Option<(u64, Vec<nsql_script::InputNeed>)>,
    /// 워커가 비밀번호를 묻는다(세션 id · 가린 접속 문자열) — 입력 창은 이벤트 루프에서 연다.
    pw_pending: Option<(u64, String, bool)>,
    /// "저장하고 닫기"를 고른 탭(id) — 저장이 끝나(저장 창 포함) 더는 바뀐 것이 없으면 닫는다 · 저장을 취소·실패하면 닫지 않는다.
    close_after_save: Option<u64>,
    /// ★ **닫힌 창의 키가 메인 창으로 새지 않게**(사용자 09-21 — 비밀번호 창의 Enter가 편집기에 줄바꿈을 넣었다): 입력 창을
    /// 키로 닫은 시각. 그 키가 **떼어질 때까지** 메인 창에 오는 자동 반복 누름을 버린다([`key_guard_step`]).
    key_guard: Option<Instant>,
    /// **일회성 비밀번호의 둘째 사본**(세션 id · 값 · 받은 시각): 같은 서버의 탐색기 메타 세션을 붙일 때 한 번 쓰고 지운다.
    /// 접속이 끝나 탐색기를 붙이는 순간 소비되고, 그러지 못했으면 20초 뒤에 버린다(버려지면서 0으로 덮어쓴다).
    pw_once: Option<(u64, nsql_core::Secret, Instant)>,
    /// 변수 창(docs/63 V2) · 마지막 실행에서 바뀐 이름(탭 id, 대문자 이름들 — 그 탭의 줄을 강조).
    vars_win: vars_win::VarsWin,
    /// ★ 결과 탭의 로컬 변수 창(T-582 · 변수 창의 읽기 전용 모드 · 줄 = 지금 결과 그리드의 `local_var_rows`).
    local_vars_win: vars_win::VarsWin,
    /// ★ 개발 폴더 wasm 모듈의 id 캐시(146차 · `extensions.dev_dir` · 경로 → (수정 시각, id)).
    ext_dev_ids: std::collections::HashMap<PathBuf, (Option<std::time::SystemTime>, String)>,
    /// ★ 핫 리로드(T-166 · 11-05): 수정 시각이 바뀐 개발 모듈 id(다음 `apply_extensions`가 내렸다 올린다).
    ext_dev_changed: Vec<String>,
    /// ★ Insert Sequence 세션(docs/124 · 다중 캐럿 일괄 생성 · 열려 있는 동안 본문에 미리보기).
    seq: Option<app::insseq::SeqSession>,
    /// ★ 확장 설정 덮어쓰기 적용의 재귀 깊이(148차 · on_settings → 덮어쓰기 → 재적용 → on_settings 고리 차단).
    ext_overlay_depth: u32,
    /// ★ 프로필 변수 창(접속 폼 [프로필 변수 (n)…] · T-153 후속 10-27).
    profvars_win: profvars_win::ProfVarsWin,
    open_profvars: bool,
    /// ★ 경로 변수 창(T-172 ①) · 열기 깃발 · 열 때 물은 이름들(안내 줄) · 폴더 고르기 창이 어느 변수의 것인지.
    pathvars_win: pathvars_win::PathVarsWin,
    open_pathvars: bool,
    pathvars_asked: String,
    pathvar_pick: Option<String>,
    /// ★ 드라이버 관리자 창(docs/22 §5-2 · T-29 2차) + 워커 상태.
    driver_win: driver_win::DriverWin,
    driver_task: app::drivers::DriverTask,
    open_drivers: bool,
    vars_changed: (u64, std::collections::HashSet<String>),
    open_sessions: bool,
    open_mem: bool,
    /// 변수 창을 다음 틱에 연다(메뉴·팔레트·기동 명령은 이벤트 루프 핸들이 없다).
    open_vars: bool,
    open_local_vars: bool,
    open_txlog: bool,
    /// 우측 하단 토스트(오류 분류 · docs/42).
    toasts: toast::Toasts,
    /// ★ 저장된 운영 프로필의 유형 내리기 무장(T-357 G8 · 키 = 프로필 이름 + 새 유형 · 3초) — `app/connwin.rs::set_profile_env_step`.
    /// ★ 접속 창 확인 띠의 [변경]으로 확인된 폼 저장 한 번(T-570 · 저장 가지가 가져가며 끈다).
    profile_env_ok: bool,
    /// ★ 서버 건강 레지스트리(docs/107 · T-313 ② · 끝점 단위 · `app/health.rs`).
    health: app::health::ServerHealth,
    /// ★ L0 네트워크 신호 감시(⑤ · `net.watch` · Windows iphlpapi · macOS SystemConfiguration · Linux = 없음) — 깃발은 `about_to_wait`에서 읽는다 · 없음 = 미지원 OS/끔.
    netwatch: Option<nexa_sys::netwatch::NetWatch>,
    /// ★ T-352(130차 mac): OS 파일 열기 사건 받기(macOS Finder Apple Event `odoc` → nexa-sys `open_files`)가 설치됐는가 — 그 밖 OS = false(argv 경로).
    os_open_files: bool,
    /// 마지막 네트워크 신호 처리 시각(1초 합치기).
    net_last: Option<Instant>,
    /// 유휴 미커밋 경고 카드(docs/56 L2) — 세션 하나를 가리킨다(가장 급한 것).
    tx_warn: txwarn::TxWarn,
    /// 다음 미커밋 점검 시각(about_to_wait 깨움).
    tx_guard_next: Instant,
    run_toast_next: Option<Instant>,
    /// 문장 실행 버튼 활성 상태 캐시(다중 커서면 비활성 · 사용자 09-17).
    run_stmt_enabled: bool,
    /// 툴바 ■(실행 중지) 활성 캐시(= busy · 시작값 true = 첫 동기화에서 비활성으로).
    run_stop_enabled: bool,
    /// 툴바 로그 버튼(`view.log`)의 켜짐 표시(로그 창 열림 = 강조색 · 사용자 10-06 "토글 버튼") — 바뀔 때만 다시 그린다.
    log_btn_on: bool,
    /// 파일 싱크 허브(설정 `log.file` · 배경 스레드 · 비면 None).
    log_hub: Option<nsql_log::LogHub>,
    /// 파일 대화상자의 용도(편집기 열기/저장 · 로그 내보내기).
    file_purpose: FilePurpose,
    /// 메뉴에서 요청한 종료·로그 창 토글(이벤트 루프 핸들이 필요해 window_event 끝에서 처리).
    exit_requested: bool,
    /// 종료 저장(hot exit · 프로젝트 자동 저장 · 북마크 · 창 크기 · 세션 Quit)을 이미 했다 — 정상 종료 흐름이 세우고, 흐름을 거치지 않은
    /// 종료(macOS `terminate:` = Dock 종료 · 로그아웃)에서는 `exiting`이 `exit_save_silent`로 한 번 한다.
    exit_saved: bool,
    palette: Palette,
    syntax: Rc<SyntaxRegistry>,
    /// 상태줄 구문 이름 영역(클릭 → 팔레트 `Set Syntax`).
    status_syntax_rect: Rect,
    /// 상태줄 들여쓰기 세그먼트(`Tab Size: 4`/`Spaces: 4` · 클릭 = 팝업 · T-69 1차).
    status_tab_rect: Rect,
    /// 상태줄 줄끝 세그먼트(`LF`/`CRLF` · 클릭 = 팝업 · docs/38).
    status_eol_rect: Rect,
    /// 상태줄 인코딩 세그먼트(클릭 = 인코딩 팝업).
    status_enc_rect: Rect,
    /// 상태줄 git 세그먼트(활성 파일 폴더 · 배경 조회).
    git: gitstat::GitWatch,
    status_menu: nexa_ctl::controls::ctxmenu::ContextMenu,
    /// `status_menu`를 연 띠(0 = 없음 · 1 = 툴바 · 2 = 상태바) — 같은 띠 우클릭 = 토글 닫기(사용자 10-09).
    status_menu_band: u8,
    /// 상태바 **항목 좌클릭**으로 연 메뉴의 항목 번호(같은 항목을 다시 누르면 토글 닫기 · 사용자 10-09).
    status_menu_item: Option<u8>,
    /// 토글로 닫은 누름의 놓음을 삼킨다(놓을 때 동작이 다시 열지 않게).
    menu_toggle_swallow_up: bool,
    /// 툴바 ▾ 항목(`sess.tab` 서버 · `sess.db` DB/스키마)으로 연 배지 메뉴의 주인 — 같은 항목을 다시 누르면 토글 닫기(사용자 10-09).
    badge_menu_tool: Option<&'static str>,
    /// ★ Ctrl 객체 하이퍼링크(T-256 · 사용자 09-29): 링크 목록·hover 상태 + 우클릭 메뉴("설명 복사").
    objlinks: app::objlink::ObjLinks,
    objlink_menu: nexa_ctl::controls::ctxmenu::ContextMenu,
    /// ★ git 덩어리 diff 팝업(C-1 후속 · 11-10 · 거터 git 띠 클릭 · 팝업 비트 512).
    githunk: app::githunk::GitHunkPopup,
    /// ★ 시그니처 카드(T-178): 캐럿이 아는 함수의 괄호 안에 있는 동안 (시그니처 글, 탭 id) — 팝업 층에 캐럿 위로 그린다.
    sig_card: Option<(String, u64)>,
    /// ★ 놓을 때 동작하는 겹침 요소(토스트·띠·실행 카드·상태줄 항목·Ctrl 링크)의 누름 기억(사용자 10-09 "클릭은 Release에서").
    click_arm: Option<app::input::OverlayZone>,
    /// 거터(북마크/니모닉 영역) 우클릭 메뉴의 대상 — (탭 index, 논리 줄, 그 줄의 북마크 id) · `status_menu`를 빌려 쓴다(사용자 09-23).
    bm_gutter: Option<(usize, usize, Option<u64>)>,
    /// 창 z-order(맨 뒤 → 맨 앞) — `window.focus = group`일 때 함께 올리는 순서.
    z_order: Vec<WindowId>,
    toggle_log: bool,
    /// 색 설정 창 열기 요청(메뉴/팔레트 → 다음 이벤트 루프 턴에 `el`로 연다).
    open_colors: bool,
    /// 순서/표시 편집 창 열기 요청(설정 창 [편집…] · 기동 명령 `order.open:<키>`).
    open_order: bool,
    order_win: order_win::OrderWin,
    colors_win: ColorsWin,
    /// ★ 단축키 표(사용자 09-15 · Sublime 기본 + `key.*` 설정) · 캡처 창.
    keymap: Keymap,
    /// 2단 단축키의 첫 조합(`Ctrl+K` 뒤 다음 키 대기 · 09-16).
    pending_chord: Option<Chord>,
    /// Windows 탐색기 타입어헤드 한/영 상태(앱 소유 · nexa-beep docs/27 §8): 탐색기는 IME를 끊어 OS 한/영이 무력하므로
    /// 한/영 키를 앱이 받아 토글하고 라틴 키를 두벌식 자모로 번역한다. mac은 레이아웃이 자모를 주므로 안 쓴다.
    hangul_mode: bool,
    open_keys: bool,
    keys_win: KeysWin,
    /// 환경 설정 창(T-39 · 사용자 09-15).
    open_prefs: bool,
    /// 기동 명령 `edit.prefs:<검색어>` — 설정 창을 열면서 넣을 검색어(자체 캡처용).
    prefs_query: Option<String>,
    /// 설정 창을 이 분류로 열기(확장 "설정" 버튼 · 사용자 09-30).
    prefs_category: Option<Msg>,
    /// ★ T-278(10-30): 기동 명령 `prefs.goto:<키>` — 설정 창을 열(거나 이미 열려 있으면 바로) 그 카드로 스크롤.
    prefs_focus: Option<(&'static str, Msg)>,
    prefs_win: PrefsWin,
    /// 좌측 활동 막대(VS Code식 · 사용자 09-15) — 패널 토글 + 동작 버튼.
    act_bar: ActivityBar,
    /// 파일 열기/저장 창(T-74 · 모달) + 열 요청(모드).
    file_win: FileWin,
    open_file_dlg: Option<PickerMode>,
    /// 파일 창을 띄운 보조 창(라이선스 창 · 설정 창) — 닫히면 **그 창으로** 포커스를 돌린다(없으면 메인 · 09-27).
    picker_return: Option<WindowId>,
    /// 탭별 치환 변수(`DEFINE` · 이름 · 원문 · 표시값) — 변수 창 행 + 다음 실행에 전달(09-23).
    tab_defines: HashMap<u64, Vec<(String, String, String)>>,
    /// 프로젝트 자동 저장(사용자 09-23): 마지막 저장 시각 · 마지막으로 쓴 JSON(같으면 안 쓴다).
    project_autosave_at: Instant,
    /// 마지막으로 쓴/읽은 프로젝트 **문서 전체**(헤더 JSON + 탭 payload 블록 · `Project::to_document`) — 바뀜 비교용.
    project_last_json: Vec<u8>,
    /// ★ 다중 인스턴스 동기화(67 §9 · 11-19): `project_last_json`을 읽거나 쓴 직후의 프로젝트 파일 서명 — 달라졌을 때만 파일을 읽는다.
    project_sig: Option<nexa_fs::watch::FileSig>,
    /// 우리 상태를 마지막으로 **쓰거나 맞춘** 시점의 문서 지문 — 자동 저장은 지금 문서가 이것과 다를 때만 쓴다. 디스크 문서와 비교하면
    /// 화면 상태(활성 탭·캐럿)만 다른 두 유휴 인스턴스가 서로의 문서를 끝없이 번갈아 덮어쓴다.
    project_ours_mark: u64,
    /// ★ T-172 (D-188): 마지막으로 알린 "절대로 남는 경로" 수 — 자동 저장·닫기 길은 수가 달라졌을 때만 다시 알린다(반복 방지).
    project_abs_warned: usize,
    /// 자체 시험 `statusbar.dump:<파일>` 요청(다음 프레임이 상태줄 세그먼트를 그 파일에 쓰고 비운다).
    status_segs_dump: Option<PathBuf>,
    /// 탭 id(이 인스턴스 안에서만 유일) → **문서 id**(프로젝트 파일에 적는 탭 `id` · 인스턴스가 달라도 같은 탭이면 같은 값 · 병합 열쇠).
    tab_doc_ids: std::collections::HashMap<u64, u64>,
    /// 다른 인스턴스가 고친 탭 본문 중 우리 편집과 겹쳐 확인을 기다리는 것(탭 id → 저쪽 본문 · 겹친 곳 수) — 탭 띠로 묻는다.
    project_pending: std::collections::HashMap<u64, (String, usize)>,
    /// 자동 저장 캡처의 탭별 기억(탭 id → 앵커·스냅숏·디스크 해시 · 사용자 09-30).
    capture_cache: std::collections::HashMap<u64, backups::CaptureMark>,
    /// ★ T-165 P3 ①(70 §3~4 · 10-31): 파일 탭 스냅숏 저장 큐(열쇠 = 탭 id · 페이로드 = 경로) · 탭별 마지막으로 큐에 넣은 본문 세대 ·
    ///   쓰기 스레드(`backup-writer` · 첫 쓰기 때 만든다).
    backup_queue: nsql_core::SaveQueue<u64, PathBuf>,
    backup_rev: HashMap<u64, u64>,
    backup_writer: Option<backups::Writer>,
    /// 사건(탭 열기/닫기/전환 · 폴더 변경) 뒤 2초 디바운스 저장(09-23).
    project_touch_at: Option<Instant>,
    /// ★ 프로젝트 변경 추적(사용자 09-28 · 상태줄 `*자동 저장`): 구조 변경(탭 열기/닫기/이동 · 폴더) 카운터 + 마지막 저장 때의 세대.
    project_touch_seq: u64,
    project_gen_saved: u64,
    /// 종료 흐름(사용자 09-23): 프로젝트 저장 물음 → 미저장 파일 탭마다 물음 → 종료.
    exit_pending: bool,
    /// "모두 저장"(닫기/종료 물음) 진행 중 — 이름 없는 탭의 저장 창이 끝나면 다음 미저장 탭으로 이어 간다(사용자 09-26).
    save_all_pending: bool,
    exit_project_asked: bool,
    /// 마지막으로 탐색기와 맞춘 활성 탭(바뀌면 `project_sync_active` · 사용자 09-22).
    last_synced_tab: u64,
    /// ★ 다음 탭 동기는 **조용히**(열린 파일 행으로 스크롤하지 않음 · 선택만) — 전환이 프로젝트 패널(열린 파일 행 · 트리 클릭)에서
    /// 비롯됐을 때(사용자 10-07 매트릭스: 패널에서 클릭한 자리에 포커스가 머물러 아래 파일을 이어 고를 수 있게).
    project_sync_quiet: bool,
    /// ★ 결과 열 머리를 편집 탭 위로 끌 때 놓을 자리(글자 인덱스 · 사용자 10-12) — 캐럿 선으로 보이고 놓으면 그 자리에 열 이름.
    col_drop_hint: Option<usize>,
    /// 열 머리를 **글 상자**(패널 필터·찾기 바) 위로 끌 때 놓을 상자(강조 테두리 · 10-12).
    col_drop_box: Option<Rect>,
    /// 프로젝트 탐색기 색인 펌프의 마지막 전달 열쇠(필터 글 세대 · 파일 수 · 읽는 중 · **열거 세대** `goto_files_at`) — 바뀔 때만 다시 민다(10-07 ·
    /// 세대가 바뀌면 = 재열거로 목록이 교체됨 → 길이가 같아도 전체 재적용).
    project_index_key: (u64, usize, bool, Option<Instant>),
    /// 다음 색인 재열거의 이유(탐색기 상단 플래시 · 사용자 10-07) — 무효화한 쪽이 적는다.
    goto_reidx_reason: Option<String>,
    /// 마지막 증분 전달 시각(열거 중 250 ms 스로틀).
    project_index_last: Instant,
    /// ★ 프로젝트 폴더 변경 감시(T-293 · D-263 · nexa-fs `dirwatch`) · 시작 열쇠(루트 · 제외 · 디바운스) · 폴백 안내 1회.
    dir_watch: Option<nexa_fs::dirwatch::DirWatch>,
    dir_watch_key: (Vec<PathBuf>, Vec<String>, u64),
    dir_watch_told: bool,
    /// ★ 다중 열기(사용자 09-22): 확인 팝업이 기다리는 (파일들 · 인코딩) · 진행 중인 순차 적재.
    multi_pending: Option<(Vec<PathBuf>, String)>,
    multi_load: Option<MultiLoad>,
    /// 시작 인자(사용자 09-22): 프로젝트 파일 · 열 파일들 · 첫 인스턴스인가 · 인스턴스 잠금(살아 있는 동안 쥔다).
    arg_project: Option<PathBuf>,
    arg_files: Vec<PathBuf>,
    /// 실행 인자의 작업 폴더(`nexa-sql .` · 사용자 09-23) — 파일 모드의 로컬 상태(북마크)를 `<폴더>/.nsql/`에.
    arg_folder: Option<PathBuf>,
    first_instance: bool,
    _instance_lock: Option<std::fs::File>,
    /// 폴더 고르기의 시작 폴더(설정의 지금 값).
    folder_start: Option<PathBuf>,
    /// 폴더 고르기 창이 "프로젝트 폴더 다시 지정"으로 열렸으면 그 폴더 순번(T-172 (B)) — 확정 때 꺼내 쓴다 · 폴더 추가는 비운다.
    relocate_idx: Option<usize>,
    /// 파일 열기 창이 못 찾은 탭의 [찾아보기…]로 열렸으면 그 탭의 문서 id(T-172 (C)) · 미저장 본문을 든 자리 탭의 닫기 확인 대기.
    missing_browse: Option<u64>,
    missing_close_armed: Option<u64>,
    /// 딸린 결과 탭에 미적용 편집이 있어 첫 닫기를 막은 편집기 탭(T-507 잔여) — 같은 탭을 다시 닫으면 닫는다.
    result_close_armed: Option<u64>,
    /// 결과 탭 미적용 편집 확인(`rdirty_ask`)이 미뤄 둔 동작(`file.exit` · `project.close` · `project.load:<경로>`) · 확인을 한 번 건너뛸 표식.
    rdirty_then: Option<String>,
    rdirty_ok: bool,
    /// ★ 파일 열기/저장 창을 마지막으로 연 **작업 모드 열쇠**(사용자 10-22 · `project:<파일>` / `folder:<폴더>` / `file`):
    /// 모드가 같으면 마지막 위치 · 다르면(기동 직후 · 모드 전환 뒤) 그 모드의 위치에서 연다.
    file_dialog_mode: Option<String>,
    // 컨트롤
    menubar: MenuBar,
    /// 탭 메뉴를 마지막으로 만든 근거(id·제목·활성) — 바뀌면 메뉴를 다시 만든다.
    tabs_menu_sig: String,
    /// ★ 툴바 = 목적별 그룹 도크(nexa-ctl `ToolDock` · 사용자 09-17): 그립 드래그로 순서 이동 · 세로로 끌면 플로팅 창 ·
    ///   배치는 설정 `toolbar.layout`에 자동 저장 · 우클릭/View 메뉴에서 초기화.
    tool_dock: ToolDock,
    /// 플로팅 툴바 창(그룹당 1) — 툴바 컨트롤은 도크가 소유하고 창은 표면만.
    tool_floats: Vec<ToolFloatWin>,
    /// 떼어 내기 요청(그룹 id · 클라이언트 좌표) — 창 생성은 이벤트 루프 핸들(`about_to_wait`)에서.
    pending_float: Vec<(String, Option<(i32, i32)>)>,
    /// 배치가 바뀌어 저장할 것이 있다(플로팅 창 이동은 잦으므로 틱에서 한 번에).
    tool_layout_dirty: bool,
    /// 데모(사용자 09-17): 'Demo' 프로필 + `demo.sqlite`가 있는가(메뉴 비활성 근거 · 시작 때·생성 뒤 갱신).
    demo_ready: bool,
    /// 데모 생성 스레드의 결과 채널(Ok = 파일 경로 · Err = 메시지).
    demo_job: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// 최초 실행 1회 팝업 예약(창이 뜬 뒤 about_to_wait에서 연다).
    pending_demo_prompt: bool,
    /// ★ 큰 선택 복사/잘라내기 확인(`editor.copy_confirm_mb` · docs/72 ②-3): 첫 누름 안내 뒤 3초 안 되풀이 = 실행.
    copy_armed_until: Option<Instant>,
    /// "새 프로젝트 저장"으로 연 저장 창인가 — 지금 프로젝트를 복사하지 않고 **빈 프로젝트 + 저장 폴더**로(사용자 09-22).
    project_new_fresh: bool,
    /// 접속 창(별도 창 · 폼 + 로그인 목록). 폼 상태의 단일 원천 = `conn_win.panel`.
    conn_win: ConnWin,
    /// 메뉴/툴바에서 접속 창 열기 요청(창 생성은 이벤트 루프 핸들에서).
    open_conn: bool,
    /// 찾기/바꾸기 바(편집기 위 · T-73).
    find: FindBar,
    /// 선택 범위에서 찾기 — 켤 때의 선택(문자 인덱스 · 편집으로 길이가 바뀌면 그대로 둔다).
    find_scope: Option<(usize, usize)>,
    /// ★ 찾기를 **열 때** 있던 편집기 선택(131차 · 사용자 10-19 이관 · VS Code): 여러 줄 선택은 열어도 옮기지 않고 지키며,
    ///   그 뒤 일치 이동으로 선택이 바뀌어도 ≡(Alt+L)을 켤 때 이 구간을 범위로 쓴다 · 닫으면 비움.
    find_pending_scope: Option<(usize, usize)>,
    /// ★ 찾기를 **열 때**의 캐럿·선택(131차 · 사용자 10-20): Esc(취소)가 여기로 되돌린다 · × 닫기·열려 있는 동안 재진입은 그대로.
    find_origin: Option<(usize, Option<(usize, usize)>)>,
    /// ★ T-266 Output 안 찾기(10-30): 찾기 막대를 Output 탭에 포커스가 있을 때 열었는가 — 대상 상자가 Output 본문(app/find.rs `find_box`).
    find_on_output: bool,
    /// ★ 이번에 연 뒤 찾기가 캐럿을 일치로 **옮긴 적이 있는가**(131차 ⑩ · 사용자 10-20): 없으면 Esc = 원래 자리 · 있으면 Esc = 그 자리 유지.
    find_moved: bool,
    editors: Editors,
    /// **활성 결과 탭**의 그리드(활성 편집기 탭의 결과 패널 중 활성 탭). 그리기·이벤트는 이것 하나만 만진다(D-71 · T-93).
    grid: grid::Grid,
    /// 활성 편집기 탭의 결과 패널(결과 탭 여러 개 · 활성 탭 자리는 자리표시자 · `grid`가 실제).
    panel: ResultPanel,
    /// `panel`이 속한 편집기 탭 id(0 = 아직 없음).
    panel_editor: u64,
    /// 잠든 편집기 탭들의 결과 패널(편집기 탭 id → 패널 · 편집기 탭이 닫히면 통째로 drop = rows 즉시 해제).
    panels: HashMap<u64, ResultPanel>,
    /// 결과 탭 id 발급(전역 고유 · 워커 요청 키).
    next_result_id: u64,
    /// 결과 영역(탭 바 + 그리드) — 재배치 근거.
    result_area: Rect,
    /// ★ 뷰 탭(확장 상세) 배치였는가 — 뷰 탭은 결과 영역이 없다(사용자 09-28 "Extension 보기에서는 결과 탭 보기가 필요 없음") · 활성 탭이
    /// 바뀌어 상태가 달라지면 `paint`가 `layout`을 다시 부른다.
    view_layout: bool,
    /// 프레임 계측(`NSQL_TRACE_FRAMES=1` · docs/39 §6 `--trace-frames`) — 60프레임마다 stderr에 구간별 평균/최대(ms).
    frame_trace: Option<FrameTrace>,
    /// ★ 헤드리스(D-436): 숨은 창에는 OS 재그리기 사건이 오지 않는다 → `redraw()`가 표식을 세우고 `about_to_wait`가 직접 그린다.
    headless_dirty: std::cell::Cell<bool>,
    /// 주 창을 끝까지 그린 횟수 · `about_to_wait` 깨움 횟수(자체 시험 `perf.counts:` — 구간 전후의 차로 유휴 깨움 · 다시 그리기를 잰다 ·
    /// T-578 C4 · C5 · 헤드리스는 그리기 요청마다 깨움이 한 번 더 붙는다).
    paint_count: u64,
    wake_count: u64,
    /// ★ 헤드리스 캡처(기동 명령 `capture:<png>`): 다음 프레임을 그린 뒤 present 전에 PNG로 쓴다(한 번).
    capture_req: Option<std::path::PathBuf>,
    /// ★ 더티 영역 present(T-224 · `app/damage.rs`): 전체 요청 · 사각형 요청(합집합) · 지난 프레임 사각형 이력(최신 먼저) ·
    ///   이번 프레임의 클립(부분 프레임을 그리는 동안만 `Some`).
    dmg_full: std::cell::Cell<bool>,
    dmg_rect: std::cell::Cell<Option<Rect>>,
    dmg_prev: std::collections::VecDeque<Vec<Rect>>,
    frame_clip: Option<Rect>,
    /// ★ 미적용 편집이 있는 결과 탭을 닫으려 할 때 미뤄 둔 동작(종류 0 = 닫기 · 1 = 다른 탭 · 2 = 오른쪽 탭, 기준 탭 자리) —
    ///   확인 팝업(`rclose.*`)의 답을 기다린다(`app/grid_results.rs` · 사용자 11-21).
    rclose_pending: Option<(u8, usize)>,
    /// ★ 프로젝트를 열 때 **원본 파일을 찾지 못한 탭**(T-172 P1 · 11-22) — 열지는 못했지만 상태(경로 · 미저장 본문 · 캐럿)를 들고
    ///   있다가 저장할 때 프로젝트 파일에 그대로 다시 적는다. 종전에는 조용히 건너뛰어 다음 저장 때 프로젝트 파일에서 사라졌다
    ///   (다른 PC에서 열거나 폴더를 옮기면 탭과 미저장 본문을 영영 잃었다).
    proj_missing: Vec<project::TabState>,
    /// 확인을 받은 재진입(한 번 쓰고 내린다).
    rclose_ok: bool,
    /// `NSQL_TRACE_IME=1` — 키·IME 사건을 stderr로(T-139 진단).
    trace_ime: bool,
    /// 지금 한글을 앱이 조합하는가(`sync_hangul_mode` · None = 아직 안 맞춤).
    hangul_app: Option<bool>,
    /// 계측용: 마지막 입력(키·글자·클릭)이 들어온 시각 — 다음 present 뒤 "입력→화면" 지연을 찍는다.
    input_at: Option<Instant>,
    /// 계측용: 입력 뒤 경로의 지점들(이름 · 시각) — present 뒤 한 줄로 찍는다(출력 자체가 지연을 만들지 않게).
    trace_marks: std::cell::RefCell<Vec<(&'static str, Instant)>>,
    /// 캐럿 깜빡임 위상 원점 — 입력마다 지금으로 되돌려 캐럿이 **움직인 직후엔 항상 켜져** 보이게(Sublime·VS Code · 09-19).
    blink_origin: Instant,
    /// ORDER BY 없는 재질의 경고를 낸 결과 탭(탭당 1회).
    offset_warned: std::collections::HashSet<u64>,
    /// ★ 엄격 교체 경고 토스트를 낸 결과 탭(D-463 · 실행당 1회 · 첫 페이지가 오면 지운다).
    refetch_warned: std::collections::HashSet<u64>,
    /// `grid`가 속한 **결과 탭** id.
    /// 확장 레지스트리(in-process · docs/50 §4) + 매니저 팔레트가 고른 후보(설치 목록 · 저장소 목록).
    extensions: extensions::Registry,
    ext_catalog: Vec<(extensions::manager::Source, extensions::manager::Summary)>,
    /// ★ 승인 대기 중인 스테이지 설치(D-90 · 152차): (카탈로그 번호, 내려받아 검증한 패키지).
    ext_staged: Vec<(usize, extensions::manager::Staged)>,
    /// ★ 첫 사용 확인 전 보류된 위험 요청(설정 덮어쓰기 · 파일 동작): (확장 id, 요청).
    ext_held: Vec<(String, extensions::HeldOp)>,
    /// ★ 확장 사건 배달 상태(154차-b).
    ext_ev: extensions::ExtEvents,
    /// ★ 첫 사용 요청이 나온 편집기 탭(허용/거부 뒤 복귀 · 154차 관찰 ②).
    ext_return_tab: Option<u64>,
    /// 저장소 메타 캐시((저장소, 폴더) → 메타 · 실패도 None으로) — 같은 확장 설명을 다시 열 때 원격 GET 0 · ⟳ 새로 고침 때 비움(협업 지적 10-20).
    ext_meta_cache: std::collections::HashMap<(String, String), Option<extensions::manager::Meta>>,
    grid_tab: u64,
    /// ★ 오브젝트 탐색기(사용자 09-15 · docs/28) — 메타 세션은 자기 스레드.
    explorer: explorers::ExplorerSet,
    /// ★ 객체 상세 패널(docs/86 · T-223) — 탐색기 아래 독립 영역 · 스플리터 `split_d`.
    objdetail: objdetail::DetailPanel,
    split_d: Splitter,
    detail_key: Option<String>,
    /// 파일 검색 패널(활동 막대 두 번째 · T-81a · docs/36).
    search: SearchPanel,
    /// ★ AI 도구 `search_files` 전용 검색기(11-25 사용자 결정 D-559 "분리 — 패널을 건드리지 않음"): 그리지 않는 패널 객체 하나 —
    ///   검색·수신·결과 글은 사용자 패널과 같은 코드, 화면·검색어 칸·프로젝트 저장은 사용자 패널(`search`)만.
    ai_search: SearchPanel,
    /// 프로젝트 탐색기(docs/67 §4) · 열린 프로젝트(없으면 기본 워크스페이스).
    project_panel: project_panel::ProjectPanel,
    /// 북마크(docs/69 · T-167).
    bookmarks: bookmarks::Bookmarks,
    bm_panel: bookmarks_panel::BookmarksPanel,
    /// 북마크 패널에 마지막으로 준 탭 제목 세대(`Editors::titles_rev`) — 바뀐 틱에만 id → 제목 표를 다시 준다(사용자 09-23).
    bm_titles_rev: u64,
    /// 전용 세션 탭 이름 목록(탐색기 툴팁)이 본 탭 제목 세대(10-13).
    priv_titles_rev: u64,
    /// ★ 줄 끝 라벨 합성(docs/111): 마지막으로 넣은 라벨(탭 덤프·변화 비교) · 다시 합성 열쇠 · 코멘트 선적재를 한 (탭, 객체).
    inline_last: Vec<(usize, String)>,
    inline_key: String,
    inline_prefetched: std::collections::HashSet<(u64, String)>,
    /// 검색어 이력(전역 한 파일 · 상자 이름별 · `search.history_max` · 사용자 09-23) — 찾기/파일 검색/필터/설정 검색이 공유.
    search_history: search_history::SharedHistory,
    /// 코드 완성(docs/76 · 팝업 · 문서 아웃라인 캐시 · MRU).
    intel: intel::Intel,
    /// 아웃라인 패널(docs/76).
    outline_panel: outline_panel::OutlinePanel,
    /// ★ AI 어시스턴트(docs/110 · 11-11): 좌측 패널 · 채팅 뷰 탭 · 상태(세션·호스트·프로필).
    ai_panel: ai::panel::AiPanel,
    ai_view: ai::view::AiView,
    ai: app::ai::AiState,
    /// ★ T-423 ②: 아웃라인이 그리드 컬럼 목록을 보일 차례인가 — 마지막으로 포커스가 간 곳이 그리드(true)인가 편집기(false)인가(패널 자신·그 밖 포커스는 유지).
    outline_grid: bool,
    project: project::Project,
    /// 확장 패널(활동 막대 "확장" · 확장 관리자가 켜져 있을 때만 · 사용자 09-19).
    ext_panel: ExtPanel,
    /// 저장소 읽기 스레드의 결과(패널을 열거나 ⟳ · 사용자 동작으로만 · 26 §8).
    ext_fetch_rx: Option<std::sync::mpsc::Receiver<ExtFetch>>,
    /// ★ T-374(10-21): 설치 안 된 확장의 상세 메타(`extension.json`) 첫 조회 스레드 채널(열쇠 · 결과 · 추적) — 종전 = UI 스레드 동기
    /// curl ≤30 s. 읽는 중인 열쇠 목록(같은 열쇠는 한 번만) · 기다리는 행 = **최신 의도만**(99 · 늦은 답은 캐시에만).
    ext_meta_ch: (
        std::sync::mpsc::Sender<ExtMetaGot>,
        std::sync::mpsc::Receiver<ExtMetaGot>,
    ),
    ext_meta_inflight: Vec<(String, String)>,
    ext_meta_wait: Option<((String, String), ExtRow)>,
    /// 확장 상세 뷰(편집기 자리에 그리는 전용 페이지) · 뷰 열쇠(`ext:<id>`)별 내용 · 마지막으로 그린 열쇠(바뀌면 스크롤 초기화).
    ext_view: ext_view::ExtView,
    /// ★ 비교 탭(`compare:*` 뷰 탭)의 2-pane diff 뷰어(T-283 2단계 · `compare.view = diff`) — **활성 비교 탭**의 것(키 = `compare_diff_key`).
    diff_view: diff_view::DiffView,
    /// ★ 비활성 비교 탭의 diff 뷰어 보관(C-1 · 11-06 · 두 버퍼·히스토리·객체 비교 탭이 함께 열려도 각자 내용 유지 · 결과 그리드의
    /// `panels` 교체와 같은 꼴) — 탭 전환 때 `diff_views_sync`가 바꿔 끼우고 닫힌 탭의 것은 버린다.
    diff_views: HashMap<String, diff_view::DiffView>,
    ext_details: HashMap<String, ext_view::ExtDetail>,
    ext_view_key: String,
    /// ★ 포인터 캡처(사용자 09-30 "드래그 컨트롤은 영역 밖에서 놓아도 기본 처리"): 누른 영역 — MouseUp까지 그 영역이 이동·놓임을 받는다.
    press_capture: Option<Focus>,
    /// 재질의 확인 토스트 [계속] 뒤 **한 번**은 확인 없이 보낸다(10-12 ④ · `send_fetch`가 소비).
    refetch_force: bool,
    /// ★ hover 이탈 통지(사용자 09-30 "마우스가 없는데 탐색기 툴팁이 남는다"): 커서가 마지막으로 든 영역 — 떠나면 그 영역에
    ///   영역 밖 MouseMove(-1,-1)를 한 번 보내 hover·툴팁을 걷는다(커서 아래 라우팅은 떠남을 알리지 못한다).
    hover_area: Option<Focus>,
    /// ★ SQL 포맷 미리보기(엔진 id, 원본) — 미리보기 탭이 열려 있는 동안 설정 변경마다 다시 그린다(docs/95).
    format_preview: Option<(String, String)>,
    /// ★ 포맷 프리셋(D-431): 적용 직전의 스타일 키 값(JSON · [되돌리기] 토스트 5초가 소비) · 적용 중 표시(프리셋 키 재적용 루프 방지).
    format_preset_undo: Option<String>,
    format_preset_applying: bool,
    /// 탐색기 유휴 워터마크의 다음 시각(docs/57 T2).
    meta_refresh_next: Option<Instant>,
    /// 외부 파일 변경(docs/58): 감시 스레드(처음 쓸 때 만든다) · 탭별 상태 · 확인 띠 · 다음 폴링 · 메인 창 활성 여부 ·
    /// 마지막으로 확인한 활성 탭 · 저장 2단 확인(탭, 시각).
    ext_watch: Option<nexa_fs::watch::StatWatch>,
    ext_files: HashMap<u64, extfile::ExtInfo>,
    ext_banner: extfile::Banner,
    /// ★ T-167 B6 이동 제안(D-163): 방금 연 파일에 붙일 수 있는 파일 없음 북마크(띠가 소비 · 한 번에 하나).
    bm_suggest: Option<bookmarks::MoveSuggest>,
    /// ★ B4d `bookmark.confirm_clear`: 문서 전체 지우기 2단 확인 무장(탭 · 시각 · 5초).
    bm_clear_armed: Option<(u64, Instant)>,
    /// ★ T-165 P3 ④(70 §4): 미저장 본문이 `project.unsaved_max_mb`를 넘어 자동 백업·프로젝트 보존에 담기지 않는 탭 · 띠를 닫은 탭.
    backup_over: std::collections::HashSet<u64>,
    backup_over_dismissed: std::collections::HashSet<u64>,
    ext_poll_next: Option<Instant>,
    main_active: bool,
    /// ★ 창 투명도(11-06 · nexa-dir3 반영): 포커스 없을 때 값을 적용할 시각(유예 `window.blur_grace_ms` · None = 대기 없음).
    blur_at: Option<Instant>,
    /// 투명도를 건 창 id(창 생성 지점 16곳을 고치지 않고 유휴 틱에서 **아직 안 건 창**에만 건다 · 닫힌 창은 틱에서 정리).
    opacity_applied: std::collections::HashSet<winit::window::WindowId>,
    ext_last_tab: u64,
    ext_save_armed: Option<(u64, Instant)>,
    /// 자체 캡처용: 첫 접속 뒤에 실행할 기동 명령(`NSQL_STARTUP_CMD`의 `@connected:` 항목).
    startup_after_connect: Vec<String>,
    startup_connected: bool,
    /// 자체 캡처·측정용: 시각이 되면 실행할 기동 명령(`@after:<ms>:<명령>`).
    startup_timed: Vec<(Instant, String)>,
    /// 파일 적재 스레드의 결과(큰 파일 = 비동기 · docs/59) · 열기 선택을 기다리는 큰 파일(경로, 인코딩, 크기).
    /// 스레드 적재 중인 파일들(앞 = 막에 보이는 것) — 하나라도 있으면 메인 창 입력을 받지 않는다(`fileload.rs`).
    file_loads: Vec<LoadJob>,
    big_pending: Option<(PathBuf, String, u64)>,
    /// 이진 파일 안내 탭(경로 없음 · 읽기 전용) id → 원본 파일 경로(10-13): 더블클릭 = 미리보기 승격 · 같은 파일 탭 중복 방지.
    binary_notice: std::collections::HashMap<u64, PathBuf>,
    /// 이 실행에서 오래된 되돌리기 기록 파일을 이미 치웠는가(처음 저장할 때 한 번).
    undo_pruned: bool,
    /// 메모리 회수(`memtrim.rs`): 큰 것을 놓은 뒤의 1회 회수 예정 시각 · 다음 주기 회수 · 직전 틱의 탭 수(닫힘 감지).
    mem_trim_due: Option<Instant>,
    mem_trim_next: Option<Instant>,
    mem_last_tabs: usize,
    /// 스플리터 ① 탐색기|편집기(세로선) · ② 편집기|결과(가로선) — 사용자 09-16.
    split_v: Splitter,
    split_h: Splitter,
    /// ★ 스플리터 ③ 편집기 본문|AI 분할 창(세로선 · 사용자 11-11 결정) — 끌면 `ai.side_width`(자동 기억).
    split_ai: Splitter,
    /// 확인 뒤 이어질 동작.
    tx_after: Option<TxAfter>,
    status_tx_rect: Rect,
    /// `&` 치환 모드 세그먼트(D-141 · 클릭 = 팝업).
    status_define_rect: Rect,
    /// ★ T-90 잔여(10-30): 향상 모드 ⚡ 세그먼트(`perf.boost` 켜짐일 때만 · 클릭 = 설정 창).
    status_perf_rect: Rect,
    /// 마지막 페인트의 상태바 칸 사각형(id별 · 우클릭 메뉴의 "영역" 판정 · 사용자 10-04).
    status_seg_rects: Vec<(&'static str, Rect)>,
    /// 상태바 띠 전체(우클릭 = 상태바 메뉴).
    status_bar_rect: Rect,
    /// 상태줄 메모리 세그먼트(클릭 = 메모리 맵 창 토글 · docs/80).
    status_mem_rect: Rect,
    /// 상태줄 총량(바이트 · 마지막 조회 시각) — 그릴 때 `mem.status_refresh_ms`보다 오래됐으면 OS 한 번.
    mem_status: (u64, Option<Instant>),
    /// 세그먼트 눌림 표시(MouseDown~MouseUp).
    mem_pressed: bool,
    /// 상태줄 자동 저장 세그먼트 눌림(클릭 효과 · 09-28).
    autosave_pressed: bool,
    /// 커서가 클릭되는 상태줄 항목 위에 있는가(들어오고 나갈 때 다시 그림 · hover 선택색 · 09-28).
    status_hover: bool,
    /// 메인 창에 마지막으로 쓴 IME 허용 값(`ime_apply` · 바뀔 때만 OS 호출).
    ime_last: Option<bool>,
    /// ★ T-350(10-15): 지금 바라는 IME 허용 값 — `ime_refresh`가 적고 `ime_apply`(사건 처리 끝)가 OS에 쓴다(켜기는 즉시).
    ime_want: Option<bool>,
    /// ★ T-350(Windows): IME를 끄기 직전 읽어 둔 변환 모드(한/영 · `IMC_GETCONVERSIONMODE`) — 다시 켤 때 되돌린다.
    #[cfg_attr(not(windows), allow(dead_code))]
    ime_conv_saved: Option<isize>,
    /// 창이 열려 있을 때 다음 표본 시각.
    mem_next: Instant,
    /// ★ 탭 메뉴 "객체 탐색기에서 보기" 판정 열쇠(탭 id → (본문 세대, 세션 id, 연결 여부)) — 바뀐 탭만 다시 판정(`app/tabobj.rs`).
    tab_obj_cache: app::tabobj::TabObjCache,
    /// 탭 id → 메타에서 풀린 대상(항목이 보이는 탭만 · `app/tabobj.rs`).
    tab_obj_target: HashMap<u64, app::tabobj::TabObj>,
    /// 마지막으로 **새로 잰** 힙 통계(사용 · 여유)와 그 시각 — `mem.heap_refresh_ms` 안이면 표본이 이 값을 재사용(T-310).
    mem_heap: Option<((u64, u64), Instant)>,
    /// settings.json 감시(경로 · 마지막 수정 시각 · 다음 확인 시각) — JSON 편집을 연 뒤부터 1초 폴링(사용자 09-15).
    json_watch: Option<(std::path::PathBuf, Option<std::time::SystemTime>)>,
    /// 편집 뷰의 기준 글 = 마지막으로 써 냈거나 읽은 settings.json — 저장을 들일 때 이 글과 달라진 키만 적용한다(12-31 "되돌림").
    json_base: Option<String>,
    /// 접속 창이 열려 메인 창을 모달로 막고 있는가(사용자 09-15) — 열림/닫힘 전환 때 OS 활성 상태를 맞춘다.
    conn_modal: bool,
    json_next: Instant,
    focus: Focus,
    /// 트랜잭션 로그 — **전 세션 합본**(세션 열 · docs/52 D-105): 기록할 때마다 `select_session(지금 세션)`으로 고른다.
    txlog: nsql_run::txlog::TxLog,
    // ★ 세션 컨텍스트(docs/52): `sess` = **활성 편집기 탭이 쓰는 세션**(워커 + 실행·트랜잭션 상태 전부) · `parked` = 나머지.
    //   활성 탭이 바뀌면 `sync_sess`가 통째로 맞바꾼다. 통제 판정은 `Sess::blocked` 하나.
    sess: Sess,
    parked: Vec<Sess>,
    /// ★ 실행 카드 스택(앱에 하나 · 전 탭·세션 공유 · 사용자 09-22).
    run_toast: runtoast::RunToast,
    next_sess_id: u64,
    /// 탭 → 공유 세션 선택(없으면 `default_shared`). 전용 세션은 `Sess::owner`가 우선한다.
    tab_bind: HashMap<u64, u64>,
    /// ★ T-121 (e)(10-30): 프로젝트 복원 때 그 프로필의 공유 세션이 아직 없던 탭들(프로필 → 탭 id) — 그 프로필이 접속되면 묶는다(자동 재접속 없음).
    pending_bind: HashMap<String, Vec<u64>>,
    /// ★ 마지막으로 탐색기를 맞춘 (탭, 세션)(10-01 ㉗-j · 탭의 연결이 바뀌면 그 서버 칸의 현재 스키마로 한 번 이동).
    explorer_focus_key: Option<(u64, u64)>,
    /// 자체 시험(㉗-k): 메뉴가 열린 채 재분석을 강제할 때만 true.
    objlink_menu_force_closed_for_resync: bool,
    /// ★ 탭별 작업 단위(10-01 ⑯ · **(탭 id, 세션 id)** → 그 탭이 그 세션에서 마지막으로 쓴 DB/스키마 · 없으면 연결 기본값).
    ///   세션을 키에 넣는 까닭(10-01 ㉔): 탭의 연결을 다른 세션으로 바꾸면 전 세션의 스키마를 새 세션에 밀어 넣어
    ///   `ALTER SESSION SET CURRENT_SCHEMA = <남의 스키마>`가 나갔다 — 다른 세션 = 기억 없음 = 그 연결의 기본값.
    tab_unit: HashMap<(u64, u64), String>,
    /// 묶이지 않은 탭이 쓰는 공유 세션.
    default_shared: u64,
    /// ★ 객체 소스 탭의 출처(편집기 탭 id → 서버·스키마·객체·종류 · 09-30): F5 = 본문 전체를 한 단위로 · 세션 = 그 서버.
    object_tabs: HashMap<u64, explorer::ObjectOrigin>,
    /// ★ O-1 `server` 시점(11-10): 컴파일 성공 뒤 다시 요청한 소스의 출처 — 같은 출처의 `OpenSql` 응답을 히스토리에만 넣고 소비.
    history_reqs: Vec<history::HistReq>,
    /// 다음 요청 표식(1부터 · 0 = 보통 열기).
    history_token: u64,
    /// 자동 확인: 마지막으로 본 활성 탭 · 탭별 마지막 확인 시각(오브젝트 탭만 · 닫힌 탭은 걷는다).
    history_auto_tab: u64,
    history_auto_seen: Vec<(u64, Instant)>,
    /// ★ T-167 B5: 객체 북마크 재개 — 소스 조회를 보내 두고 탭이 열리면 이어서 이동할 (북마크 id, 정식 탭 여부).
    bm_goto_pending: Option<(u64, bool)>,
    /// `output.show=always` 갖춤을 탭 전환마다 한 번만(09-30).
    output_last_editor: u64,
    /// 개별 모드에서 새 탭이 붙을 기본 접속 정보(접속 창에서 마지막으로 성공한 스펙 = 1 인스턴스 · 1 서버 · 1 계정).
    default_spec: Option<ConnectSpec>,
    /// 탐색기·접속 창 표시가 따라가는 세션(접속 창으로 마지막에 붙은 세션).
    primary_sess: u64,
    /// 통제 상태를 마지막으로 툴바에 쓴 값(바뀔 때만 쓴다).
    gate_shown: Option<bool>,
    /// 탭 표식 메뉴가 가리키는 탭 id.
    badge_menu_tab: Option<u64>,
    /// 마지막으로 표식을 맞춘 시점의 탭 목록(바뀌면 즉시 다시 맞춘다).
    badge_tabs: Vec<u64>,
    /// 탭↔세션 묶임이 바뀌었으니 표식·해제 버튼 배지를 다시 맞춰야 함(`sync_sess`가 새 탭을 묶는 순간 · 09-19).
    sess_ui_dirty: bool,
    /// 유휴 세션 점검 다음 시각(§6 · 30초 간격).
    idle_next: Instant,
    /// 접속 테스트 결과(요청당 스레드 · 워커와 별개).
    tests_tx: mpsc::Sender<worker::TestResult>,
    tests_rx: mpsc::Receiver<worker::TestResult>,
    /// 테스트 스레드가 UI를 깨우는 프록시(clone해서 스레드에 넘긴다).
    wake_proxy: EventLoopProxy<Wake>,
    /// ★ Test·Connect 시도 큐(사용자 09-14) — 동시 `attempts_max`(설정 `connect.max_concurrent` · 기본 4)까지 진행,
    /// 초과분은 FIFO로 대기했다가 앞의 시도가 끝나면 시작. 진행 중 수는 결과(테스트 결과 · 접속 성공/실패)가 올 때 줄어든다.
    attempt_queue: std::collections::VecDeque<Attempt>,
    attempts_inflight: usize,
    attempts_max: usize,
    // 입력 상태
    cursor: (i32, i32),
    shift: bool,
    primary: bool,
    /// ★ Ctrl 홀드(객체 링크 · 11-25): 누른 시각 · 이번 홀드에 다른 키가 눌렸는가(= 단축키) · 링크 분석을 켰는가.
    ///   분석은 `armed`일 때만(`link_primary`) — Ctrl+C·V가 문서 전체 분석을 일으키지 않게.
    primary_since: Option<Instant>,
    primary_chord: bool,
    primary_armed: bool,
    alt: bool,
    /// 마지막 마우스 위치(창 좌표 · 휠의 안/밖 판정 — 휠 사건에는 좌표가 없다 · 09-24).
    pointer: Option<Point>,
    /// Linux(Sublime) Shift+우클릭 드래그 열 선택이 진행 중 — 우클릭을 좌드래그로 바꿔 보내고 놓으면 끝(메뉴 안 뜸).
    col_right_drag: bool,
    /// 원시 Control 키(mac에서 ⌘=primary와 구분 · 서브워드 이동).
    ctrl_raw: bool,
    /// macOS Control 눌림(⌘와 별개 · 키맵 `ctrl+cmd+…`).
    ctrl_mac: bool,
    started: Instant,
    /// 다음 캐럿 깜빡임 시각 — about_to_wait의 재그리기 게이트.
    next_blink: Instant,
    /// 접속 패널 작업(진행/결과) — 한 번에 하나 · 프로필 이름에 묶임(사용자 09-14).
    panel_op: Option<(String, ConnState)>,
    /// ★ 프로필별 **마지막 완료 결과**(TestOk/Failed/Connected · 사용자 09-16): 상세 폼이 닫힌 채 행 Test가 실패해도,
    /// 그 뒤 다른 프로필로 접속해 `panel_op`가 바뀌어도, 나중에 Details로 그 프로필을 열면 결과가 그대로 보인다.
    /// 진행 중(Testing/Connecting)은 넣지 않는다 · 삭제/이름 변경 시 제거 · 접속 해제 시 Connected 항목 제거.
    panel_results: HashMap<String, ConnState>,
}

/// 스플리터 잡히는 띠 두께(논리 px).
const SPLIT_GRIP: f32 = 6.0;

/// 프로필을 폼에 불러올 때 보일 상태(사용자 09-16): 진행 중/직전 작업(`op`)이 그 프로필 것이면 그것 → 아니면 프로필별
/// 마지막 완료 결과(`results`) → 없으면 Idle. 다른 프로필로 접속해 `op`가 바뀌어도 앞선 테스트 실패가 사라지지 않는다.
fn resolve_panel_state(
    op: Option<&(String, ConnState)>,
    results: &HashMap<String, ConnState>,
    name: &str,
) -> ConnState {
    match op {
        Some((n, st)) if n.trim() == name.trim() => st.clone(),
        _ => results.get(name.trim()).cloned().unwrap_or(ConnState::Idle),
    }
}

/// 방언별 암묵 커밋(DDL이 트랜잭션을 끝내는 서버 · docs/34 §2-3): Oracle · MySQL. MSSQL·PG·SQLite는 DDL도 트랜잭션 안.
fn implicit_commit(dialect: Dialect, stmt: &str) -> bool {
    dialect.implicit_commit(stmt)
}

/// ★ 상세 로그(docs/48): 게이트가 꺼져 있으면 `$make`는 **평가되지 않는다**(문자열·시각 0) — 인라인 원자 load + 분기 1.
macro_rules! dlog {
    ($self:ident, $layer:expr, $level:expr, $make:expr) => {
        if nsql_log::wants($layer, $level) {
            let __e = $make;
            detail_push(
                &mut $self.log_win,
                $self.log_hub.as_ref(),
                $layer,
                $level,
                __e,
            );
        }
    };
}

/// `App`의 기능별 `impl` 조각(docs/93 §4 — main.rs 거대 객체 분할).
mod app;

/// 상세 로그 한 줄(느린 경로 · 호출 자체가 드물다 · `#[cold]`로 뜨거운 경로 코드 배치에서 떨어뜨린다).
/// 필드 둘만 받아 다른 필드가 빌려진 자리(페인트 중)에서도 부를 수 있다.
#[cold]
#[inline(never)]
fn detail_push(
    log_win: &mut LogWin,
    hub: Option<&nsql_log::LogHub>,
    layer: LogLayer,
    level: LogLevel,
    e: LogEntry,
) {
    let e = e.at(layer, level);
    if let Some(h) = hub {
        h.push(e.clone());
    }
    log_win.push(e);
}

/// 전송 속도 문구(`1.2 MB/s` · 0이면 빈 문자열).
/// 변수 타입의 표시 글자(변수 창).
fn var_type_text(ty: &nsql_core::VarType) -> String {
    ty.sql_name()
}

/// 바뀐 변수의 로그 한 줄(`A = 1, B = 'x'`) — 비밀 값은 가리고(D-140) 긴 값은 앞부분만 · 사라진 이름은 `(removed)`.
fn vars_log_line(
    changed: &[String],
    local: &[nsql_script::VarState],
    shared: &[nsql_script::VarState],
    global: &[nsql_script::VarState],
) -> String {
    const MAX: usize = 80;
    let mut parts = Vec::new();
    for name in changed {
        let found = local
            .iter()
            .chain(shared)
            .chain(global)
            .find(|v| v.name.eq_ignore_ascii_case(name));
        let text = match found {
            None => "(removed)".to_string(),
            Some(v) if v.secret => "******".to_string(),
            Some(v) => {
                let d = match &v.value {
                    nsql_core::Value::Str(s) => format!("'{s}'"),
                    other => other.display(),
                };
                if d.chars().count() > MAX {
                    format!("{}…", d.chars().take(MAX).collect::<String>())
                } else {
                    d
                }
            }
        };
        parts.push(format!(":{name} = {text}"));
    }
    parts.join(", ")
}

fn speed_of(bytes: u64, dur: Duration) -> String {
    let secs = dur.as_secs_f64();
    if secs <= 0.0 || bytes == 0 {
        return String::new();
    }
    format!("{}/s", nsql_core::fmt_bytes((bytes as f64 / secs) as u64))
}

fn first_word(stmt: &str) -> String {
    stmt.split(|c: char| !c.is_alphanumeric() && c != '_')
        .find(|w| !w.is_empty())
        .map(|w| w.to_ascii_uppercase())
        .unwrap_or_default()
}

/// 한 줄 요약(공백 접기 · `max` 글자).
fn one_line(s: &str, max: usize) -> String {
    let joined: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = joined.chars().take(max).collect();
    if joined.chars().count() > max {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tx_tests {
    use super::*;

    #[test]
    fn implicit_commit_only_for_oracle_mysql_ddl() {
        assert!(implicit_commit(Dialect::Oracle, "create table t (a int)"));
        assert!(implicit_commit(Dialect::Oracle, "  TRUNCATE TABLE t"));
        assert!(!implicit_commit(Dialect::Oracle, "update t set a = 1"));
        assert!(!implicit_commit(Dialect::Sqlite, "create table t (a int)"));
        assert_eq!(one_line("update  t\n set a = 1", 8), "update t…");
    }
}

/// 대소문자 보존 치환(VS Code Preserve Case · Sublime Alt+A): 일치가 전부 대문자 → 대문자 · 첫 글자만 대문자 → 첫 글자만 ·
/// 그 밖(전부 소문자 · 혼합)은 입력 그대로.
fn preserve_case(matched: &str, repl: &str) -> String {
    let letters: Vec<char> = matched.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return repl.to_string();
    }
    if letters.iter().all(|c| c.is_uppercase()) && letters.len() > 1 {
        return repl.to_uppercase();
    }
    let first_upper = letters[0].is_uppercase();
    let rest_lower = letters.iter().skip(1).all(|c| c.is_lowercase());
    if first_upper && rest_lower {
        let mut out = String::new();
        let mut done = false;
        for c in repl.chars() {
            if !done && c.is_alphabetic() {
                out.extend(c.to_uppercase());
                done = true;
            } else {
                out.extend(c.to_lowercase());
            }
        }
        return out;
    }
    if letters.iter().all(|c| c.is_lowercase()) {
        return repl.to_lowercase();
    }
    repl.to_string()
}

#[cfg(test)]
mod key_guard_tests {
    use super::key_guard_step;
    use std::time::Duration;

    /// 닫힌 창의 키 문지기 — 조건마다 하나씩 뒤집어 본다(문지기 있음 · 누름 · 반복 · 3초 안).
    #[test]
    fn key_guard_drops_only_repeats_until_release() {
        let fresh = Some(Duration::from_millis(50));
        assert_eq!(
            key_guard_step(fresh, true, true),
            (true, true),
            "자동 반복 = 버림"
        );
        assert_eq!(
            key_guard_step(None, true, true),
            (false, false),
            "문지기 없음"
        );
        assert_eq!(
            key_guard_step(fresh, false, false),
            (false, false),
            "뗌 = 통과 · 끝"
        );
        assert_eq!(
            key_guard_step(fresh, true, false),
            (false, false),
            "새로 누름 = 통과 · 끝"
        );
        let old = Some(Duration::from_secs(4));
        assert_eq!(
            key_guard_step(old, true, true),
            (false, false),
            "3초 뒤에는 끝"
        );
    }
}

#[cfg(test)]
mod find_case_tests {
    use super::{find_in_chars, preserve_case};

    /// 줄마다 찾기(T-142 — 본문을 통째로 뜨지 않는다) = 본문 전체에서 찾기와 **같은 답**(질의에 줄바꿈이 없을 때):
    /// 대소문자 · 단어 단위 · 줄 처음/끝의 경계 · 한글 · 겹치는 후보 · 빈 줄.
    #[test]
    fn per_line_find_equals_whole_text_find() {
        let text = "select a, A_b from tab;\nSELECT a\n\n값 = a; aaa a\ntab tabtab tab\nab";
        let all: Vec<char> = text.chars().collect();
        for q in ["a", "A", "tab", "aa", "select", "값", "b", "ab"] {
            let q: Vec<char> = q.chars().collect();
            for cs in [false, true] {
                for ww in [false, true] {
                    let mut whole = Vec::new();
                    find_in_chars(&all, 0, &q, cs, ww, &mut whole);
                    let mut per_line = Vec::new();
                    let mut base = 0usize;
                    for line in text.split('\n') {
                        let lc: Vec<char> = line.chars().collect();
                        find_in_chars(&lc, base, &q, cs, ww, &mut per_line);
                        base += lc.len() + 1;
                    }
                    assert_eq!(per_line, whole, "{q:?} cs={cs} ww={ww}");
                }
            }
        }
        // 단어 단위: `tab`은 `tabtab` 안에서는 일치가 아니다.
        let mut out = Vec::new();
        find_in_chars(&all, 0, &['t', 'a', 'b'], true, true, &mut out);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn preserve_case_follows_match_shape() {
        assert_eq!(preserve_case("HELLO", "world"), "WORLD");
        assert_eq!(preserve_case("Hello", "wORLD"), "World");
        assert_eq!(preserve_case("hello", "World"), "world");
        assert_eq!(preserve_case("hELLo", "World"), "World", "혼합은 그대로");
        assert_eq!(preserve_case("123", "abc"), "abc", "글자가 없으면 그대로");
    }
}

#[cfg(test)]
mod panel_state_tests {
    use super::*;

    #[test]
    fn last_result_survives_other_profile_ops() {
        let mut results = HashMap::new();
        results.insert("B".to_string(), ConnState::Failed("ORA-12541".into()));
        // 진행 중 작업이 A(다른 프로필)여도 B의 실패는 남는다.
        let op = ("A".to_string(), ConnState::Connected("A@db".into()));
        assert_eq!(
            resolve_panel_state(Some(&op), &results, "B"),
            ConnState::Failed("ORA-12541".into())
        );
        // 진행 중 작업이 B 자신이면 그것이 우선(Testing).
        let op = ("B".to_string(), ConnState::Testing);
        assert_eq!(
            resolve_panel_state(Some(&op), &results, "B"),
            ConnState::Testing
        );
        // 결과가 없는 프로필은 Idle · 이름 앞뒤 공백 무시.
        assert_eq!(resolve_panel_state(None, &results, "C"), ConnState::Idle);
        assert_eq!(
            resolve_panel_state(None, &results, " B "),
            ConnState::Failed("ORA-12541".into())
        );
    }
}

/// ★ 스플리터 띠 모양(사용자 10-16 "VS Code처럼" = 평상시 가는 선 · hover/드래그 = 틈을 채우는 **accent 띠** 4 논리 px · 서서히) — 메인 창
/// 스플리터 3 + 객체 찾기 창이 같은 값(nexa-ctl `SplitBand`).
fn split_band(s: f32) -> SplitBand {
    SplitBand {
        thickness: px(4.0, s),
        dim_rest: false,
        hover_alpha: 1.0,
    }
}

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

impl App {
    fn ed_mut(&mut self) -> &mut TextBox {
        self.editors.cur_mut()
    }

    fn layout(&mut self) {
        let Some(win) = &self.window else { return };
        let size = win.inner_size();
        let (w, h) = (size.width as i32, size.height as i32);
        let s = self.scale;
        let mut inv = Invalidations::default();
        let pad = px(8.0, s);
        let status_h = px(24.0, s);
        let panel_w = px(300.0, s);
        let btn_w = px(84.0, s);
        // 메뉴바 · 툴바(창 전폭)
        let menu_px = self.settings.font_px("ui.menu_font_size");
        let menu_h = px(menu_px + 11.0, s);
        self.menubar.set_scale(s);
        self.tool_dock.set_scale(s);
        self.menubar
            .set_bounds(Rect::new(0, 0, w, menu_h), &mut inv);
        // `preferred_height`는 논리 px(nexa-ctl 규약) → 물리 px로. 그대로 쓰면 HiDPI에서 툴바가 1/배율로 납작해진다
        // (맥 2x 실기 09-16: Windows 100% 32px vs 맥 16px).
        let tool_h = px(self.tool_dock.preferred_height() as f32, s);
        self.tool_dock
            .set_bounds(Rect::new(0, menu_h, w, tool_h), &mut inv);
        let chrome_h = menu_h + tool_h;
        // ★ 툴바 옆 띠(T-105 세로 도크 · D-497): 그룹이 붙은 쪽만 폭이 생긴다(없으면 0 = 종전 배치 그대로) · 크롬 아래 ~ 상태줄 위.
        //   끌어 붙일 가장자리 영역은 띠가 비어 있어도 잡히게 28 px.
        let side_l = px(
            self.tool_dock.side_width(nexa_ctl::DockSide::Left) as f32,
            s,
        );
        let side_r = px(
            self.tool_dock.side_width(nexa_ctl::DockSide::Right) as f32,
            s,
        );
        {
            let (sy, sh) = (chrome_h, (h - chrome_h - status_h).max(0));
            self.tool_dock.set_side_bounds(
                Rect::new(0, sy, side_l, sh),
                Rect::new(w - side_r, sy, side_r, sh),
                &mut inv,
            );
            let zone = px(28.0, s);
            let (zl, zr) = (side_l.max(zone), side_r.max(zone));
            self.tool_dock
                .set_side_zones(Rect::new(0, sy, zl, sh), Rect::new(w - zr, sy, zr, sh));
        }
        // Run 버튼 줄은 제거(사용자 09-15 — 툴바·단축키로 충분) · 접속 패널은 별도 창(conn_win) — 본문은 창 전폭.
        let _ = (panel_w, btn_w);
        let rx = pad;
        let rw = w - rx - pad - side_r;
        let body_top = chrome_h + px(4.0, s);
        let body_h = h - body_top - status_h;
        let _ = chrome_h;
        // 좌측 활동 막대(VS Code 48px) → 그 오른쪽에 패널(오브젝트 탐색기 · 보이면 본문을 그만큼 오른쪽으로).
        let act_w = px(activity::BAR_W, s);
        self.act_bar
            .set_bounds(Rect::new(side_l, body_top, act_w, body_h), s);
        // 아래의 `act_w`는 전부 "활동 막대 오른쪽 끝의 x"로 쓰인다 → 왼쪽 띠 폭을 더해 둔다(패널·편집기가 그만큼 들어간다).
        let act_w = act_w + side_l;
        // 확장 아이콘·패널 = 확장 관리자가 켜져 있을 때만(꺼지면 아이콘이 사라지고 패널도 닫힌다 · 사용자 09-19).
        let ext_on = self.settings.flag("extensions.enabled");
        self.act_bar.set_item_visible("view.extensions", ext_on);
        self.act_bar
            .set_item_visible("view.ai", self.settings.flag("ai.enabled"));
        self.act_bar
            .set_item_visible("view.ai_codex", self.settings.flag("ai.enabled"));
        if !ext_on && self.ext_panel.is_visible() {
            self.ext_panel.set_visible(false);
            if self.focus == Focus::Ext {
                self.set_focus(Focus::Editor);
            }
        }
        self.act_bar.set_active(if self.explorer.is_visible() {
            Some("view.explorer")
        } else if self.search.is_visible() {
            Some("view.search")
        } else if self.ext_panel.is_visible() {
            Some("view.extensions")
        } else if self.project_panel.is_visible() {
            Some("view.project")
        } else if self.bm_panel.is_visible() {
            Some("view.bookmarks")
        } else if self.outline_panel.is_visible() {
            Some("view.outline")
        } else if self.ai_panel.is_visible() {
            Some(self.ai.panel_tab.act_id())
        } else {
            None
        });
        let exp_w = if self.explorer.is_visible()
            || self.search.is_visible()
            || self.ext_panel.is_visible()
            || self.project_panel.is_visible()
            || self.bm_panel.is_visible()
            || self.outline_panel.is_visible()
            || self.ai_panel.is_visible()
        {
            px(self.settings.int("explorer.width") as f32, s)
        } else {
            0
        };
        // ★ 객체 상세(docs/86): 탐색기 아래 독립 영역 — 탐색기 높이를 그만큼 줄인다(스크롤 영역이 겹치지 않게).
        let details_on = self.explorer.is_visible() && self.settings.flag("explorer.details");
        if std::env::var_os("NSQL_TRACE_META").is_some()
            && self.objdetail.is_visible() != details_on
        {
            eprintln!(
                "[detail] layout: details {} → {} (explorer_visible={} flag={})",
                self.objdetail.is_visible(),
                details_on,
                self.explorer.is_visible(),
                self.settings.flag("explorer.details")
            );
        }
        self.objdetail.set_visible(details_on);
        // 스플리터 띠 = 확장 상태에만(축소 = 머리 줄이 바닥에 붙고 띠 없음 · 사용자 09-26) · 최소 = 머리 줄 + 4줄(`min_h`).
        let collapsed = self.objdetail.is_collapsed();
        let grip = if details_on && !collapsed {
            px(SPLIT_GRIP, s)
        } else {
            0
        };
        let dh = if details_on {
            if collapsed {
                objdetail::DetailPanel::head_h(s)
            } else {
                let min_h = self.objdetail.min_h();
                px(self.settings.int("explorer.details_h") as f32, s)
                    .clamp(min_h, (body_h * 3 / 4).max(min_h))
            }
        } else {
            0
        };
        let exp_h = if details_on {
            (body_h - dh - grip).max(0)
        } else {
            body_h
        };
        self.explorer.set_bounds(
            Rect::new(
                act_w,
                body_top,
                if self.explorer.is_visible() { exp_w } else { 0 },
                exp_h,
            ),
            s,
        );
        if details_on {
            self.split_d.set_rect(if collapsed {
                Rect::default()
            } else {
                Rect::new(act_w, body_top + exp_h, exp_w, grip)
            });
            self.split_d.set_band(Some(split_band(s)));
            self.objdetail
                .set_bounds(Rect::new(act_w, body_top + exp_h + grip, exp_w, dh), s);
        } else {
            self.split_d.set_rect(Rect::default());
            self.objdetail.set_bounds(Rect::default(), s);
        }
        self.explorer.set_menu_area(Rect::new(0, 0, w, h));
        // 결과 그리드 우클릭 메뉴도 창 전체에 펼친다(사용자 09-29 "프로그램 영역을 넘어가도 창은 안 넘게").
        self.all_grids()
            .for_each(|g| g.set_menu_area(Rect::new(0, 0, w, h)));
        self.search.set_bounds(
            Rect::new(
                act_w,
                body_top,
                if self.search.is_visible() { exp_w } else { 0 },
                body_h,
            ),
            s,
        );
        self.search.set_clamp_width(w);
        self.project_panel.set_bounds(
            Rect::new(
                act_w,
                body_top,
                if self.project_panel.is_visible() {
                    exp_w
                } else {
                    0
                },
                body_h,
            ),
            s,
        );
        self.project_panel.set_clamp_width(w);
        self.bm_panel.set_bounds(
            Rect::new(
                act_w,
                body_top,
                if self.bm_panel.is_visible() { exp_w } else { 0 },
                body_h,
            ),
            s,
        );
        self.bm_panel.set_clamp_width(w);
        self.outline_panel.set_bounds(
            Rect::new(
                act_w,
                body_top,
                if self.outline_panel.is_visible() {
                    exp_w
                } else {
                    0
                },
                body_h,
            ),
            s,
        );
        self.outline_panel.set_clamp_width(w);
        self.ai_panel.set_bounds(
            Rect::new(
                act_w,
                body_top,
                if self.ai_panel.is_visible() { exp_w } else { 0 },
                body_h,
            ),
            s,
        );
        self.ai_panel.set_clamp_width(w);
        self.ext_panel.set_bounds(
            Rect::new(
                act_w,
                body_top,
                if self.ext_panel.is_visible() {
                    exp_w
                } else {
                    0
                },
                body_h,
            ),
            s,
        );
        let rx = rx + act_w + exp_w;
        let rw = rw - act_w - exp_w;
        // 스플리터 ① 탐색기|편집기 — 잡히는 띠 = 탐색기 오른쪽 경계 ±3 논리 px(탐색기 보일 때만 · 사용자 09-16).
        let grip = px(SPLIT_GRIP, s);
        self.split_v.set_rect(if exp_w > 0 {
            Rect::new(act_w + exp_w - grip / 2, body_top, grip, body_h)
        } else {
            Rect::new(0, 0, 0, 0)
        });
        self.split_v.set_band(Some(split_band(s)));
        // 편집기/결과 상하 비율 = `layout.editor_split_pct`(스플리터 ② 드래그가 갱신 · 자동 기억).
        // ★ 뷰 탭(확장 상세)이 활성이면 결과 영역 없이 편집기 자리가 전체 높이(09-28).
        let view_mode = self.editors.active_view().is_some();
        self.view_layout = view_mode;
        let pct = self.settings.int("layout.editor_split_pct").clamp(10, 90) as f32 / 100.0;
        let editor_h = if view_mode {
            body_h
        } else {
            // ★ 최소 높이 둘(사용자 10-09 · `layout.editor_min_px` · `layout.result_min_px` · 논리 px × 배율).
            app::split::clamp_editor_h(
                (body_h as f32 * pct) as i32,
                body_h,
                pad,
                px(self.settings.int("layout.editor_min_px") as f32, s),
                px(self.settings.int("layout.result_min_px") as f32, s),
            )
        };
        // ★ 편집기 옆 AI 분할 창(사용자 11-11 "탭 안쪽 우측 · 미니맵 옆") — 탭 줄은 전체 폭 · 본문만 좁혀 그 오른쪽에.
        //   뷰 탭이 활성이면(편집기 자리 전체) 숨긴다.
        let side_w = if self.ai_side_on() && !view_mode && self.settings.flag("ai.enabled") {
            px(self.settings.int("ai.side_width") as f32, s).min(rw / 2)
        } else {
            0
        };
        self.editors
            .set_side_reserve(if side_w > 0 { side_w + grip } else { 0 });
        self.editors
            .set_bounds(Rect::new(rx, body_top, rw, editor_h - pad), s);
        self.ai.side_rect = if side_w > 0 {
            let eb = self.editors.body_rect();
            Rect::new(eb.right() + grip, eb.y, side_w, eb.h)
        } else {
            Rect::default()
        };
        // 스플리터 ③ 편집기 본문|AI 분할 창 — 띠 = 본문과 분할 창 사이 틈(grip) · 분할 창이 보일 때만.
        self.split_ai.set_rect(if side_w > 0 {
            let r = self.ai.side_rect;
            Rect::new(r.x - grip, r.y, grip, r.h)
        } else {
            Rect::default()
        });
        self.split_ai.set_band(Some(split_band(s)));
        // 찾기/바꾸기는 편집기 위에 떠 있는 패널(VS Code식 · 사용자 09-15) — 본문 배치 뒤에 그 위치를 잡는다.
        self.find.set_bounds(self.editors.editor_bounds(), s);
        self.find.set_clamp_width(w);
        // 스플리터 ② 편집기|결과 — 띠 = 편집기 아래 여백(pad) 자리.
        self.split_h.set_rect(if view_mode {
            Rect::new(0, 0, 0, 0)
        } else {
            Rect::new(rx, body_top + editor_h - pad, rw, pad.max(grip))
        });
        self.split_h.set_band(Some(split_band(s)));
        let gb = if view_mode {
            Rect::new(0, 0, 0, 0)
        } else {
            Rect::new(rx, body_top + editor_h, rw, body_h - editor_h - pad)
        };
        // 결과 영역 = 결과 탭 바(보일 때만) + 그리드(T-93).
        self.result_area = gb;
        let grid_rect = self.panel.set_bounds(gb, s);
        self.all_grids().for_each(|g| g.set_bounds(grid_rect));
        self.palette.set_bounds(w, chrome_h, s);
        self.palette.set_window(w, h);
    }

    /// 계측 지점(`NSQL_TRACE_FRAMES=1`일 때만 · 메모리에 쌓고 present 뒤 한 줄).
    fn tmark(&self, what: &'static str) {
        if self.frame_trace.is_some() && self.input_at.is_some() {
            self.trace_marks.borrow_mut().push((what, Instant::now()));
        }
    }

    /// 창 **전체**를 다시 그려 달라(기본 길 · 영역을 아는 요청은 `redraw_rect` — `app/damage.rs`).
    fn redraw(&self) {
        self.dmg_full.set(true);
        self.request_frame();
    }

    /// 프레임 요청만(전체 표시는 건드리지 않는다 — `redraw` · `redraw_rect`가 함께 쓴다).
    fn request_frame(&self) {
        if let Some(w) = &self.window {
            self.tmark("request_redraw");
            // 헤드리스 = 표식만(주 창은 `about_to_wait`가 직접 그린다 · OS 사건까지 부르면 두 번 그려진다 · 12-20).
            if crate::winfocus::headless() {
                self.headless_dirty.set(true);
            } else {
                w.request_redraw();
            }
        }
    }

    // ── 툴바 그룹 도크 · 플로팅(사용자 09-17)

    // ───────────────────────── 다중 열기(사용자 09-22) ──────────

    // ───────────────────────── 프로젝트(docs/67 · T-165 · 사용자 09-22) ──────────

    /// 옆 패널은 한 번에 하나 — `keep`만 남기고 닫는다(탐색기·파일 검색·확장·프로젝트).
    fn side_panel_close_others(&mut self, keep: &str) {
        if std::env::var_os("NSQL_TRACE_META").is_some() {
            eprintln!("[detail] side_panel_close_others keep={keep}");
        }
        if keep != "view.explorer" && self.explorer.is_visible() {
            self.explorer.set_visible(false);
            let _ = self.settings.set("explorer.visible", "off");
            let _ = self.settings.save();
        }
        if keep != "view.search" && self.search.is_visible() {
            self.search.set_visible(false);
        }
        if keep != "view.extensions" && self.ext_panel.is_visible() {
            self.ext_panel.set_visible(false);
        }
        if keep != "view.project" && self.project_panel.is_visible() {
            self.project_panel.set_visible(false);
        }
        if keep != "view.bookmarks" && self.bm_panel.is_visible() {
            self.bm_panel.set_visible(false);
        }
        if keep != "view.outline" && self.outline_panel.is_visible() {
            self.outline_panel.set_visible(false);
        }
        if keep != "view.ai" && keep != "view.ai_codex" && self.ai_panel.is_visible() {
            self.ai_panel.set_visible(false);
        }
        if matches!(
            self.focus,
            Focus::Explorer
                | Focus::Search
                | Focus::Ext
                | Focus::Project
                | Focus::Outline
                | Focus::Ai
        ) {
            self.set_focus(Focus::Editor);
        }
    }

    // ───────────────────────── 세션 컨텍스트(docs/52) ─────────────────────────

    // ───────────────────────── 파일 검색(T-81a · docs/36) ─────────────────────────

    // ───────────────────────── 트랜잭션 UX(DR-30 · T-77 · docs/34) ─────────────────────────

    // ───────────────────────── 메모리 회수(사용자 09-19) ─────────────────────────

    // ───────────────────────── 외부 파일 변경(docs/58 · T-140) ─────────────────────────

    // ───────────────────────── 코드 완성 · 아웃라인(docs/76) ─────────────────────────

    // ───────────────────────── 파일 열기/저장(T-74) ─────────────────────────

    // ── ★ 라이선스 게이트(docs/23 §4-2 · 25 §13-3 · T-36 · D-41/D-43/D-46 권장안 확정 09-27)
    //   규칙: 기능당 **정확히 한 곳**(UI 행위 진입점) · 깊은 곳 중복 검사 없음 · 기본 끔(D-145 개인 사용 = 전 기능) · 숨은 `license.gates`를 켤 때만 적용.

    // ── 데모 프로필·샘플 데이터(사용자 09-17 · docs/21 §5)

    // ───────────── 북마크(docs/69 · T-167) ─────────────
}

/// OS 연결 프로그램으로 파일·폴더 열기(외부 crate 0 · 3-OS).
/// Windows = `explorer.exe <경로>`(GUI 프로세스 · 폴더 = 탐색기 · 파일 = 연결 프로그램) — 종전 `cmd /C start`는 콘솔 창이
/// 잠깐 떠서 거슬렸다(사용자 10-15 "자동 저장 폴더 열기 = 중간 명령창 없이").
fn open_external(path: &std::path::Path) -> Result<(), String> {
    let p = path.display().to_string();
    let r = if cfg!(target_os = "windows") {
        // console-ok: explorer.exe는 GUI 앱(콘솔 없음 · 10-15 `cmd /C start` 대체)
        std::process::Command::new("explorer.exe").arg(&p).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&p).spawn() // console-ok: macOS
    } else {
        std::process::Command::new("xdg-open").arg(&p).spawn() // console-ok: Linux
    };
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// 닫힌 창의 키 문지기 — `(이 사건을 버리는가, 문지기를 유지하는가)`. `age` = 창을 닫은 뒤 지난 시간(`None` = 문지기 없음).
/// 자동 반복 누름 = 버림 · 뗌 = 통과시키고 끝 · **새로 누른 키**(반복 아님) = 사용자의 다음 입력이므로 통과시키고 끝 ·
/// 3초가 지나면(뗌 사건을 다른 창이 받아 놓친 경우) 스스로 끝난다.
fn key_guard_step(age: Option<Duration>, pressed: bool, repeat: bool) -> (bool, bool) {
    match age {
        None => (false, false),
        Some(a) if a > Duration::from_secs(3) => (false, false),
        Some(_) if pressed && repeat => (true, true),
        Some(_) => (false, false),
    }
}

fn is_wheel_ev(ev: &InputEvent) -> bool {
    matches!(ev, InputEvent::Wheel { .. } | InputEvent::HWheel { .. })
}

/// 설정의 색 값 → (색, 알파) — `#RRGGBB` = (색, None) · `#RRGGBBAA` = (색, Some(AA/255)) · 빈 값/오류 = (None, None).
fn color_alpha_setting(settings: &Settings, key: &str) -> (Option<nexa_ctl::Color>, Option<f32>) {
    let v = settings.get(key).unwrap_or("").trim();
    let Some(rgba) = nexa_ctl::rgba_from_hex(v) else {
        return (None, None);
    };
    let color = Some(nexa_ctl::Color(rgba >> 8));
    let alpha = (v.trim_start_matches('#').len() == 8).then(|| f32::from(rgba as u8) / 255.0);
    (color, alpha)
}

/// 설정의 색 값(`#RRGGBB[AA]` · 형식 오류/빈 값 = None).
fn color_setting(settings: &Settings, key: &str) -> Option<String> {
    let v = settings.get(key)?.trim().to_string();
    (!v.is_empty() && nexa_ctl::rgba_from_hex(&v).is_some()).then_some(v)
}

/// 설정의 최근 색 목록(쉼표 구분 `#RRGGBBAA`).
fn recent_colors(settings: &Settings) -> Vec<u32> {
    settings
        .get("ui.color_recent")
        .unwrap_or("")
        .split(',')
        .filter_map(|s| nexa_ctl::rgba_from_hex(s.trim()))
        .take(8)
        .collect()
}

/// nexa-ctl 토큰에 색 적용(전 컨트롤 즉시).
fn apply_color(target: ColorTarget, hex: Option<&str>) {
    let rgba = hex.and_then(nexa_ctl::rgba_from_hex);
    match target {
        ColorTarget::Hover => nexa_ctl::tokens::set_hover_color(rgba),
        ColorTarget::Pressed => nexa_ctl::tokens::set_pressed_color(rgba),
        ColorTarget::Key(_) => {} // 설정 키는 호스트의 apply_setting이 반영
    }
}

/// 큐에 대기하는 시도(Test 또는 Connect).
enum Attempt {
    Test {
        name: String,
        spec: ConnectSpec,
    },
    Connect {
        name: String,
        spec: ConnectSpec,
        reconnect_same: bool,
    },
}

/// 접속 문자열에 방언이 없을 때의 기본(워커 · 테스트 스레드 공통).
const DEFAULT_DIALECT: Dialect = Dialect::Oracle;

fn main() {
    // ★ 패닉 글 · 위치를 설정 폴더 `crash/`에 남긴다(GUI 판은 stderr가 없다 · 12-22).
    crashlog::install();
    // 기동 구간 계측(`NSQL_TRACE_FRAMES=1` · docs/39 S-14 · Linux 09-22): 표시는 `[startup]` 한 줄(누적 ms) — 창이 보이기까지 어디에 쓰였는가.
    let boot = Instant::now();
    // ★ 빌드 변형(`SHOW VERSION` · 10-29): 내장 드라이버 전부 = full · Oracle OCI만 = lite(D-350).
    nsql_run::set_build_variant(if cfg!(feature = "drivers-builtin") {
        "full"
    } else {
        "lite"
    });
    let mut marks: Vec<(&'static str, Duration)> = Vec::new();
    let mark =
        |m: &mut Vec<(&'static str, Duration)>, name: &'static str| m.push((name, boot.elapsed()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    // 설정(언어 · 테마 모드 · 글꼴 크기) — 폴더를 모르면 임시 경로의 기본값(저장은 실패해도 앱은 뜬다).
    let settings = Settings::open_default().unwrap_or_else(|_| {
        Settings::open(
            std::env::temp_dir()
                .join("nexa-sql")
                .join(nsql_settings::FILE_NAME),
        )
    });
    nsql_i18n::set_lang(settings.lang());
    // ★ T-369: 스크립트 엔진 메시지도 화면 언어를 따른다(영어 기본 · nsql-script는 의존 0이라 코드로 전달).
    nsql_script::set_lang(nsql_script::Lang::from_code(settings.lang().code()));
    // nexa-ctl 내장 메뉴(우클릭 편집) 라벨을 앱 i18n에 잇는다 — 미주입 기본은 영어.
    nexa_ctl::controls::set_ctl_labels(|m| {
        use nexa_ctl::controls::CtlMsg as C;
        match m {
            C::CtxSelectAll => t(Msg::CtxSelectAll),
            C::CtxCopy => t(Msg::CtxCopy),
            C::CtxCut => t(Msg::CtxCut),
            C::CtxPaste => t(Msg::CtxPaste),
        }
    });
    // UI 글꼴 = 설정 `ui.font_face`(비면 OS 사슬 · 못 찾으면 사슬로 fail-over · 사용자 09-17 비레티나 모니터 비교용).
    mark(&mut marks, "settings");
    // ★ 아이콘 마스크 선굽기(09-25 §203 · T-430 10-26 139차 win): 첫 표시 때 UI 스레드가 래스터화로 멎지 않게(Debug 1.26 s) — 별 스레드 ·
    //   결과는 전역 캐시(`toolicons::memo` = 칸마다 OnceLock · 굽는 중이면 UI 스레드가 기다림). 설정을 읽은 직후 = 글꼴·창·워커보다 앞
    //   (종전 탐색기 직전 = 활동 막대까지 80줄뿐이라 Release 84 ms / Debug 1.2 s가 `act_bar` 구간에 남았다).
    //   부하원 = 스레드 1(일회성 · 39 §3) · `ui.icon_prewarm`으로 끔(끄면 각 아이콘을 첫 표시 때 UI 스레드가 굽는다).
    if settings.flag("ui.icon_prewarm") {
        let _ = std::thread::Builder::new()
            .name("nsql-icons".into())
            .spawn(|| {
                toolicons::prewarm();
                exp_icons::prewarm();
            });
    }
    let ui_pref = settings.get("ui.font_face").map(str::to_string);
    let ui = nexa_font::ui_font(ui_pref.as_deref()).or_else(|| nexa_font::ui_font(None));
    // 고정폭 = 설정 `editor.font_face`(비면 OS 기본 사슬 · 없는 이름은 fail-over · 사용자 09-17).
    let mono_pref = settings.get("editor.font_face").map(str::to_string);
    let mono = nexa_font::mono_font(mono_pref.as_deref());
    mark(&mut marks, "fonts");
    let (Some(ui), Some(mono)) = (ui, mono) else {
        eprintln!("{}", t(Msg::ErrNoFont));
        std::process::exit(1);
    };
    println!(
        "UI font: {} · mono: {} · Hangul {} · lang {} · theme {}",
        ui.chain.join(" → "),
        mono.chain.join(" → "),
        mono.font.covers('가'),
        settings.lang().code(),
        settings.theme_mode().as_str()
    );
    if args.first().map(String::as_str) == Some("--smoke") {
        println!("smoke ok - 드라이버: {:?}", nsql_drivers::available());
        return;
    }
    if matches!(
        args.first().map(String::as_str),
        Some("--help" | "-h" | "/?")
    ) {
        println!("{}", t(Msg::GuiUsage));
        return;
    }
    // 실행 인자(사용자 09-17): `-c <대상>`/`--connect <대상>`/`<대상>` = 프로필 이름이든 접속 문자열이든 **시작하면서 접속** ·
    //   `--fill <프로필>` = 폼만 채움(종전 동작). 모르는 옵션은 무시.
    // ★ 시작 모드(사용자 09-22 · 다중 인스턴스): 인자 중 파일은 갈라낸다 — `.nsql-project` = 프로젝트 모드로 진입 ·
    //   그 밖 존재하는 파일 = 파일 모드로 연다 · 나머지 = 종전 접속 인자. 인스턴스 잠금(설정 폴더 `instance.lock`)은
    //   "이미 열린 인스턴스가 있는가"만 판단한다(마지막 프로젝트 복원은 첫 인스턴스 + 설정이 켜졌을 때만).
    let (arg_project, arg_files, arg_folder, args) = split_file_args(&args);
    let instance_lock = instance_lock();
    let first_instance = instance_lock.is_some();
    let (arg_target, arg_fill_only) = parse_gui_args(&args);
    // Linux(09-22): 창 백엔드 = 설정 `gfx.linux_backend`(기본 X11 — 모달 창을 메인의 transient로 붙이려면 · Wayland 경로는 winit 0.30이
    // 부모 창·활성화를 지원하지 않는다). 고른 백엔드로 못 만들면(예: XWayland 없음) winit 기본으로 한 번 더.
    let built = {
        let mut b = EventLoop::<Wake>::with_user_event();
        // ★ macOS 자체 시험(`NSQL_NO_ACTIVATE` · 10-24 사용자 "윈도우처럼 백그라운드로"): winit은 기동 때 앱을 활성화한다
        //   (`NSApp.activate(ignoringOtherApps:)` + Regular 정책) → 창 속성 `with_active(false)`만으로는 앱이 전경이 되며 창이 올라왔다.
        //   Accessory 정책(Dock·메뉴 없음 · 스스로 활성화되지 않음) + 다른 앱 무시 활성화 끔 = Windows의 "뒤에서 띄움"과 같은 동작.
        //   `startup`(재시작 스크립트 · 사용자 실기용)은 Dock·메뉴가 있어야 하므로 Accessory로 가지 않는다 — 자체 시험(`1`)만(163차).
        #[cfg(target_os = "macos")]
        if crate::winfocus::no_activate_all() {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS as _};
            b.with_activation_policy(ActivationPolicy::Accessory)
                .with_activate_ignoring_other_apps(false);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::wayland::EventLoopBuilderExtWayland as _;
            use winit::platform::x11::EventLoopBuilderExtX11 as _;
            match settings.get("gfx.linux_backend").unwrap_or("x11") {
                "x11" if std::env::var_os("DISPLAY").is_some() => {
                    b.with_x11();
                }
                "wayland" if std::env::var_os("WAYLAND_DISPLAY").is_some() => {
                    b.with_wayland();
                }
                _ => {}
            }
        }
        b.build()
            .or_else(|_| EventLoop::<Wake>::with_user_event().build())
    };
    let Ok(el) = built else {
        eprintln!("event loop creation failed");
        std::process::exit(1);
    };
    mark(&mut marks, "event_loop");
    let proxy: EventLoopProxy<Wake> = el.create_proxy();
    let max_rows = settings.int("grid.max_rows").max(0) as usize;
    let autocommit = settings.flag("session.autocommit");
    let (worker, events) = worker::spawn(
        DEFAULT_DIALECT,
        max_rows,
        autocommit,
        Box::new(move || {
            let _ = proxy.send_event(Wake);
        }),
    );
    let probe_proxy: EventLoopProxy<Wake> = el.create_proxy();
    let probe_hub = probe::ProbeHub::spawn(
        Box::new(move || {
            let _ = probe_proxy.send_event(Wake);
        }),
        settings.int("probe.max_inflight").clamp(1, 64) as usize,
    );
    let (tests_tx, tests_rx) = mpsc::channel::<worker::TestResult>();
    let wake_proxy: EventLoopProxy<Wake> = el.create_proxy();
    let initial_target = arg_target;
    mark(&mut marks, "worker+probe");
    let profiles = worker::profile_names();
    mark(&mut marks, "profiles");
    let mut panel = ConnectPanel::new(nsql_drivers::available());
    mark(&mut marks, "connect_panel");
    // 실행 인자가 프로필 이름이면 폼도 채운다(접속은 아래에서 · `--fill`이면 채우기만).
    if let Some(name) = initial_target
        .as_deref()
        .filter(|n| nsql_vault::is_profile_name(n))
    {
        if let Ok(Some(spec)) = Vault::open_default().and_then(|v| v.get(name)) {
            let vars = connect::profile_vars(name);
            panel.fill(name, &spec, vars);
        }
    }
    let status = if profiles.is_empty() {
        t(Msg::StInitial).to_string()
    } else {
        tf(Msg::StProfiles, &[&profiles.join(", ")])
    };
    // 창이 없는 동안의 팔레트 — OS 조회(창이 생기면 winit 판정으로 다시 고른다).
    let initial_theme = theme::resolve_with_preset(
        settings.theme_mode(),
        None,
        settings.get("editor.color_preset"),
        &|k| settings.get(k).map(str::to_string),
    );
    let log_format = settings.get("log.format").unwrap_or("raw").to_string();
    let ed_line_numbers = settings.flag("editor.line_numbers");
    let ed_multi = settings.get("tabs.rows") != Some("single");
    let ed_tooltip = settings.flag("tabs.tooltip");
    let row_snap = settings.get("grid.scroll") == Some("row");
    mark(&mut marks, "theme");
    let syntax_reg = Rc::new(SyntaxRegistry::load());
    mark(&mut marks, "syntax");
    let rulers = parse_rulers(settings.get("editor.rulers").unwrap_or("80"));
    let ws_style = whitespace_style(&settings);
    let attempts_max = settings.int("connect.max_concurrent").clamp(1, 16) as usize;
    let keymap = Keymap::from_settings(&settings);
    mark(&mut marks, "keymap");
    let explorer = {
        let proxy = std::sync::Mutex::new(wake_proxy.clone());
        let mut e = explorers::ExplorerSet::new(
            std::sync::Arc::new(move || {
                if let Ok(p) = proxy.lock() {
                    let _ = p.send_event(Wake);
                }
            }),
            settings.flag("explorer.visible"),
        );
        e.set_icons(settings.flag("explorer.icons"));
        e.set_sizes(settings.flag("explorer.sizes"));
        e.set_size_zero_hide(settings.get("explorer.size_zero") == Some("hide"));
        e.set_tooltip(settings.flag("explorer.tooltip"));
        e.set_load_timeout(settings.int("explorer.timeout").clamp(0, 600) as u64);
        e.set_filter_expand(settings.flag("explorer.filter_expand"));
        e.set_typeahead(typeahead_cfg(&settings));
        e.set_preload(settings.flag("intel.preload"));
        e.set_routines(settings.flag("intel.from_routines"));
        e.set_disconnect_pick(settings.get("explorer.disconnect_pick").unwrap_or("auto"));
        e.set_keep_offline(settings.flag("explorer.keep_offline"));
        e.set_filter_scope(settings.get("explorer.filter_scope").unwrap_or("all"));
        e.set_gen_opts(gen_opts_from(&settings));
        e.set_source_qualify(settings.flag("explorer.source_schema"));
        e.set_quote_always(settings.get("editor.quote_idents") == Some("always"));
        e.set_schema_opts(schema_opts_from(&settings));
        e.set_mssql_tree(
            settings.get("explorer.mssql_tree") != Some("schema"),
            settings.flag("explorer.mssql_system_dbs"),
        );
        e.set_index_cfg(index_cfg_from(&settings));
        e.set_db_keep(settings.int("explorer.db_keep").clamp(0, 16) as usize);
        e.set_share_catalog(settings.flag("explorer.share_catalog"));
        e.set_tooltip_delay(settings.int("ui.tooltip_delay_ms").max(0) as u128);
        // ★ 문법 참조 플러그인(nsql-script `grammar` · 09-24): 설정 폴더 `grammar/*.sqlg`가 내장 방언을 대신하거나 새 방언을 더한다.
        if let Some(dir) = nsql_settings::config_dir() {
            for (f, r) in nsql_script::grammar::load_dir(&dir.join("grammar")) {
                if let Err(err) = r {
                    eprintln!("[grammar] {f}: {err}");
                }
            }
        }
        e
    };
    mark(&mut marks, "explorer");
    let colors_win = ColorsWin::new(
        color_setting(&settings, "ui.hover_color"),
        color_setting(&settings, "ui.pressed_color"),
        &recent_colors(&settings),
    );
    let txlog_cap = settings.int("txlog.max_entries").max(16) as usize;
    mark(&mut marks, "colors_win");
    let mut sess = Sess::new(SHARED, None, worker, events, DEFAULT_DIALECT);
    sess.status = status;
    mark(&mut marks, "sess");
    // 창 부품의 생성 비용을 `[startup]`에 낱개로 보이게(09-22 Linux: `App { … }` 한 덩어리가 300 ms였다).
    let log_win = LogWin::new(&log_format);
    mark(&mut marks, "log_win");
    let txlog_win = TxLogWin::new();
    mark(&mut marks, "txlog_win");
    let sessions_win = SessionsWin::new();
    mark(&mut marks, "sessions_win");
    let input_win = input_win::InputWin::new();
    mark(&mut marks, "input_win");
    let vars_win = vars_win::VarsWin::new();
    let profvars_win = profvars_win::ProfVarsWin::new();
    mark(&mut marks, "vars_win");
    let driver_win = driver_win::DriverWin::new();
    let git = gitstat::GitWatch::new();
    mark(&mut marks, "git");
    let keys_win = KeysWin::new();
    mark(&mut marks, "keys_win");
    let prefs_win = PrefsWin::new();
    mark(&mut marks, "prefs_win");
    let act_bar = ActivityBar::new();
    mark(&mut marks, "act_bar");
    let file_win = FileWin::new();
    mark(&mut marks, "file_win");
    let menubar = MenuBar::new(App::build_menus());
    mark(&mut marks, "menubar");
    let conn_win = ConnWin::new(panel);
    mark(&mut marks, "conn_win");
    let find = FindBar::new();
    mark(&mut marks, "find");
    let editors = Editors::new(ed_line_numbers, ed_multi, ed_tooltip, syntax_reg.clone());
    mark(&mut marks, "editors");
    let search = SearchPanel::new();
    let ai_search = SearchPanel::new();
    mark(&mut marks, "search");
    let project_panel = project_panel::ProjectPanel::new();
    let bm_panel = bookmarks_panel::BookmarksPanel::new();
    let intel = intel::Intel::new(intel::IntelCfg::from_settings(&settings));
    let outline_panel = outline_panel::OutlinePanel::new();
    let ai_panel = ai::panel::AiPanel::new();
    let ext_panel = ExtPanel::new();
    mark(&mut marks, "ext_panel");
    let palette = Palette::new();
    mark(&mut marks, "palette");
    let toasts = toast::Toasts::new();
    mark(&mut marks, "toasts");
    let search_history = {
        let mut h = search_history::SearchHistory::load_in(
            nsql_settings::config_dir().as_deref(),
            settings.int("search.history_max").max(0) as usize,
        );
        h.set_view(search_history::HistoryView::parse(
            settings.get("search.history_view").unwrap_or("dropdown"),
        ));
        h.set_rows(settings.int("search.history_rows").max(1) as usize);
        h.shared()
    };
    let mut app = App {
        window: None,
        surface: None,
        tab_vars: std::collections::HashMap::new(),
        global_vars: varsfile::dir()
            .map(|d| varsfile::load_global(&d))
            .unwrap_or_default(),
        // 치환 변수 글로벌 층 = 같은 파일의 `DEFINE` 줄(표시값 = 원문 · 러너가 실행 때 펼친 값을 돌려준다 · T-153 후속 10-27).
        global_macros: varsfile::dir()
            .map(|d| varsfile::load_global_macros(&d))
            .unwrap_or_default()
            .into_iter()
            .map(|(n, raw)| (n, raw.clone(), raw))
            .collect(),
        vars_pruned: false,
        ui_font: ui.font,
        mono_font: mono.font,
        flash_font: None,
        grid_font: load_grid_font(
            settings.get("grid.font_face").unwrap_or(""),
            settings.get("editor.font_face"),
        ),
        theme: initial_theme,
        settings,
        scale: 1.0,
        log_win,
        txlog_win,
        sessions_win,
        license_win: LicenseWin::new(),
        about_win: AboutWin::new(),
        drop_win: drop_win::DropWin::new(),
        drop_req: None,
        open_drop: false,
        drop_backup_wait: None,
        objbk: None,
        objbk_skip_once: false,
        run_doc_hint: false,
        objbk_prune_next: None,
        prod_confirmed_once: false,
        hold_commit_ok_once: false,
        hold_skip_once: false,
        compare_wait: None,
        compare_last: None,
        compare_diff_key: String::new(),
        zoom_hud: nexa_ctl::TextHud::default(),
        zoom_hud_area: Rect::default(),
        goto_files: Vec::new(),
        goto_gen: 0,
        goto_proj_cache: None,
        goto_files_key: Vec::new(),
        goto_files_at: None,
        goto_sent: 0,
        goto_last_push: Instant::now(),
        goto_files_new: Vec::new(),
        goto_lower: Vec::new(),
        goto_lower_new: Vec::new(),
        goto_into_new: false,
        goto_capped: false,
        goto_walk: None,
        ui_face: ui.chain.first().cloned().unwrap_or_default(),
        mono_face: mono.chain.first().cloned().unwrap_or_default(),
        open_about: false,
        licensing: nsql_license::Licensing::open_default(),
        open_license: false,
        status_lic_rect: Rect::new(0, 0, 0, 0),
        status_autosave_rect: Rect::new(0, 0, 0, 0),
        mem_win: mem_win::MemWin::new(),
        findobj_win: findobj_win::FindObjWin::new(),
        findobj_engine: findobj_engine::Engine::new(explorer.wake()),
        open_findobj: None,
        findobj_goto: None,
        fo_trace: None,
        fo_open_trace: None,
        fo_paint: None,
        fo_synth: false,
        findobj_next_frame: Instant::now(),
        sqlprev_win: sqlprev_win::SqlPrevWin::new(),
        sqlprev_pending: None,
        sqlprev_plain: None,
        sqlprev_apply: None,
        tbledits: std::collections::HashMap::new(),
        tbledit_apply_key: None,
        tbledit_apply_shown: None,
        tbledit_run: None,
        tbledit_seq: 0,
        tbledit_note: None,
        tbledit_notice_done: false,
        tbledit_panicked: None,
        import_win: import_win::ImportWin::new(),
        import_ctx: None,
        import_pending: false,
        import_inspect: None,
        import_seq: 0,
        import_cancel: None,
        import_key: 0,
        export_cancel: None,
        export_key: 0,
        export_pick_pending: None,
        export_ext: String::new(),
        export_bg: None,
        sqlprev_value: None,
        input_win,
        input_pending: None,
        pw_pending: None,
        close_after_save: None,
        save_all_pending: false,
        key_guard: None,
        pw_once: None,
        vars_win,
        local_vars_win: vars_win::VarsWin::new_read_only(),
        seq: None,
        ext_overlay_depth: 0,
        ext_dev_ids: std::collections::HashMap::new(),
        ext_dev_changed: Vec::new(),
        profvars_win,
        open_profvars: false,
        pathvars_win: pathvars_win::PathVarsWin::new(),
        open_pathvars: false,
        pathvars_asked: String::new(),
        pathvar_pick: None,
        driver_win,
        driver_task: app::drivers::DriverTask::default(),
        open_drivers: false,
        vars_changed: (0, std::collections::HashSet::new()),
        open_sessions: false,
        open_mem: false,
        open_vars: false,
        open_local_vars: false,
        open_txlog: false,
        profile_env_ok: false,
        toasts,
        tx_warn: txwarn::TxWarn::default(),
        tx_guard_next: Instant::now(),
        run_toast_next: None,
        run_stmt_enabled: true,
        run_stop_enabled: true,
        log_btn_on: false,
        log_hub: None,
        file_purpose: FilePurpose::Editor,
        exit_requested: false,
        exit_saved: false,
        z_order: Vec::new(),
        palette,
        syntax: syntax_reg,
        status_syntax_rect: Rect::new(0, 0, 0, 0),
        status_eol_rect: Rect::new(0, 0, 0, 0),
        status_enc_rect: Rect::new(0, 0, 0, 0),
        git,
        status_tab_rect: Rect::new(0, 0, 0, 0),
        status_menu: nexa_ctl::controls::ctxmenu::ContextMenu::new(),
        status_menu_band: 0,
        status_menu_item: None,
        menu_toggle_swallow_up: false,
        badge_menu_tool: None,
        objlinks: Default::default(),
        objlink_menu: nexa_ctl::controls::ctxmenu::ContextMenu::new(),
        githunk: app::githunk::GitHunkPopup::default(),
        sig_card: None,
        click_arm: None,
        health: Default::default(),
        netwatch: None,
        os_open_files: false,
        net_last: None,
        bm_gutter: None,
        toggle_log: false,
        open_colors: false,
        open_order: false,
        order_win: order_win::OrderWin::new(),
        colors_win,
        keymap,
        pending_chord: None,
        hangul_mode: false,
        open_keys: false,
        keys_win,
        open_prefs: false,
        prefs_query: None,
        prefs_category: None,
        prefs_focus: None,
        prefs_win,
        act_bar,
        file_win,
        open_file_dlg: None,
        picker_return: None,
        tab_defines: HashMap::new(),
        project_autosave_at: Instant::now(),
        project_last_json: Vec::new(),
        project_sig: None,
        project_ours_mark: 0,
        project_abs_warned: 0,
        status_segs_dump: None,
        tab_doc_ids: std::collections::HashMap::new(),
        project_pending: std::collections::HashMap::new(),
        capture_cache: std::collections::HashMap::new(),
        backup_queue: nsql_core::SaveQueue::new(),
        backup_rev: HashMap::new(),
        backup_writer: None,
        project_touch_at: None,
        project_touch_seq: 0,
        project_gen_saved: 0,
        exit_pending: false,
        exit_project_asked: false,
        last_synced_tab: u64::MAX,
        project_sync_quiet: false,
        col_drop_hint: None,
        col_drop_box: None,
        project_index_key: (0, 0, false, None),
        goto_reidx_reason: None,
        project_index_last: Instant::now(),
        dir_watch: None,
        dir_watch_key: (Vec::new(), Vec::new(), 0),
        dir_watch_told: false,
        multi_pending: None,
        multi_load: None,
        arg_project,
        arg_files,
        arg_folder,
        first_instance,
        _instance_lock: instance_lock,
        folder_start: None,
        relocate_idx: None,
        missing_browse: None,
        missing_close_armed: None,
        result_close_armed: None,
        rdirty_then: None,
        rdirty_ok: false,
        file_dialog_mode: None,
        menubar,
        tabs_menu_sig: String::new(),
        tool_dock: App::build_tool_dock(),
        tool_floats: Vec::new(),
        pending_float: Vec::new(),
        tool_layout_dirty: false,
        demo_ready: false,
        demo_job: None,
        pending_demo_prompt: false,
        copy_armed_until: None,
        project_new_fresh: false,
        conn_win,
        // 시작 시 로그인 창 — 인자로 접속 대상을 줬으면 띄우지 않는다.
        open_conn: initial_target.is_none() || arg_fill_only,
        find,
        find_scope: None,
        find_pending_scope: None,
        find_origin: None,
        find_on_output: false,
        find_moved: false,
        editors,
        grid: grid::Grid::default(),
        panel: ResultPanel::new(
            ResultTab {
                id: 0,
                title: String::new(),
                pinned: false,
                sys_pinned: false,
                named: false,
                sql: String::new(),
                grid: grid::Grid::default(),
                seq: 0,
                child_of: None,
                is_output: false,
            },
            true,
            false,
        ),
        panel_editor: 0,
        panels: HashMap::new(),
        next_result_id: 1,
        result_area: Rect::new(0, 0, 0, 0),
        offset_warned: std::collections::HashSet::new(),
        refetch_warned: std::collections::HashSet::new(),
        frame_trace: std::env::var_os("NSQL_TRACE_FRAMES").map(|_| FrameTrace::new(boot)),
        headless_dirty: std::cell::Cell::new(false),
        paint_count: 0,
        wake_count: 0,
        capture_req: None,
        dmg_full: std::cell::Cell::new(true),
        dmg_rect: std::cell::Cell::new(None),
        dmg_prev: std::collections::VecDeque::new(),
        frame_clip: None,
        rclose_pending: None,
        proj_missing: Vec::new(),
        rclose_ok: false,
        trace_ime: std::env::var_os("NSQL_TRACE_IME").is_some(),
        hangul_app: None,
        input_at: None,
        trace_marks: std::cell::RefCell::new(Vec::new()),
        blink_origin: Instant::now(),
        extensions: extensions::Registry::builtin(),
        ext_catalog: Vec::new(),
        ext_staged: Vec::new(),
        ext_held: Vec::new(),
        ext_ev: extensions::ExtEvents::default(),
        ext_return_tab: None,
        ext_meta_cache: std::collections::HashMap::new(),
        grid_tab: 0,
        explorer,
        search,
        ai_search,
        project_panel,
        bookmarks: bookmarks::Bookmarks::new(),
        bm_panel,
        bm_titles_rev: u64::MAX,
        priv_titles_rev: u64::MAX,
        inline_last: Vec::new(),
        inline_key: String::new(),
        inline_prefetched: std::collections::HashSet::new(),
        search_history,
        intel,
        outline_panel,
        ai_panel,
        ai_view: ai::view::AiView::default(),
        ai: app::ai::AiState::default(),
        project: project::Project::default(),
        ext_panel,
        ext_fetch_rx: None,
        ext_meta_ch: std::sync::mpsc::channel(),
        ext_meta_inflight: Vec::new(),
        ext_meta_wait: None,
        ext_view: ext_view::ExtView::default(),
        diff_view: diff_view::DiffView::default(),
        diff_views: HashMap::new(),
        ext_details: HashMap::new(),
        ext_view_key: String::new(),
        press_capture: None,
        refetch_force: false,
        hover_area: None,
        format_preview: None,
        format_preset_undo: None,
        format_preset_applying: false,
        meta_refresh_next: None,
        ext_watch: None,
        ext_files: HashMap::new(),
        ext_banner: extfile::Banner::default(),
        bm_suggest: None,
        bm_clear_armed: None,
        backup_over: std::collections::HashSet::new(),
        backup_over_dismissed: std::collections::HashSet::new(),
        ext_poll_next: None,
        // 포커스 사건이 오기 전에는 비활성(09-24: 한 번도 활성화되지 않은 창(`NSQL_NO_ACTIVATE` 시험 · 뒤에서 띄운 창)이
        //   계속 깜빡이며 다시 그렸다) — 정상 기동은 첫 `Focused(true)`로 바로 활성이 된다.
        main_active: false,
        blur_at: None,
        opacity_applied: std::collections::HashSet::new(),
        ext_last_tab: 0,
        ext_save_armed: None,
        startup_after_connect: Vec::new(),
        startup_connected: false,
        startup_timed: Vec::new(),
        file_loads: Vec::new(),
        big_pending: None,
        binary_notice: std::collections::HashMap::new(),
        undo_pruned: false,
        mem_trim_due: None,
        mem_trim_next: None,
        mem_last_tabs: 0,
        split_v: Splitter::new(SplitAxis::Vertical),
        split_h: Splitter::new(SplitAxis::Horizontal),
        split_ai: Splitter::new(SplitAxis::Vertical),
        objdetail: objdetail::DetailPanel::new(),
        split_d: Splitter::new(SplitAxis::Horizontal),
        detail_key: None,
        tx_after: None,
        status_tx_rect: Rect::new(0, 0, 0, 0),
        status_define_rect: Rect::new(0, 0, 0, 0),
        status_perf_rect: Rect::new(0, 0, 0, 0),
        status_seg_rects: Vec::new(),
        status_bar_rect: Rect::new(0, 0, 0, 0),
        json_watch: None,
        json_base: None,
        conn_modal: false,
        json_next: Instant::now(),
        focus: Focus::Editor,
        outline_grid: false,
        txlog: nsql_run::txlog::TxLog::new(txlog_cap),
        sess,
        run_toast: runtoast::RunToast::new(),
        parked: Vec::new(),
        next_sess_id: 1,
        tab_bind: HashMap::new(),
        pending_bind: HashMap::new(),
        tab_unit: HashMap::new(),
        explorer_focus_key: None,
        objlink_menu_force_closed_for_resync: false,
        object_tabs: HashMap::new(),
        history_reqs: Vec::new(),
        history_token: 0,
        history_auto_tab: 0,
        history_auto_seen: Vec::new(),
        bm_goto_pending: None,
        output_last_editor: 0,
        default_shared: SHARED,
        default_spec: None,
        primary_sess: SHARED,
        gate_shown: None,
        badge_menu_tab: None,
        badge_tabs: Vec::new(),
        sess_ui_dirty: false,
        idle_next: Instant::now(),
        tests_tx,
        tests_rx,
        wake_proxy,
        attempt_queue: std::collections::VecDeque::new(),
        attempts_inflight: 0,
        attempts_max,
        cursor: (0, 0),
        shift: false,
        primary: false,
        alt: false,
        pointer: None,
        status_mem_rect: Rect::new(0, 0, 0, 0),
        mem_status: (0, None),
        mem_pressed: false,
        autosave_pressed: false,
        status_hover: false,
        ime_last: None,
        ime_want: None,
        ime_conv_saved: None,
        view_layout: false,
        mem_next: Instant::now(),
        tab_obj_cache: HashMap::new(),
        tab_obj_target: HashMap::new(),
        mem_heap: None,
        col_right_drag: false,
        primary_since: None,
        primary_chord: false,
        primary_armed: false,
        ctrl_raw: false,
        ctrl_mac: false,
        started: Instant::now(),
        next_blink: Instant::now(),
        panel_op: None,
        panel_results: HashMap::new(),
    };
    // ★ 221차(T-248 ③): App 뒤 초기화 = `app/init.rs`(설정 적용 1회 · 실행 인자 접속) — 순서 종전과 같음.
    app.init_apply_settings(
        probe_hub,
        max_rows,
        el.create_proxy(),
        row_snap,
        rulers,
        ws_style,
    );
    app.init_startup_target(initial_target, arg_fill_only);
    mark(&mut marks, "app");
    if app.frame_trace.is_some() {
        // 누적 ms — 구간 = 앞 표시와의 차. 창 자체는 `resumed`에서 만들어지므로 `[frames] … first paint … at +N ms`가 그 다음 표시다.
        let line: Vec<String> = marks
            .iter()
            .map(|(n, d)| format!("{n} {:.0}", d.as_secs_f64() * 1000.0))
            .collect();
        eprintln!("[startup] {} (ms, cumulative)", line.join(" · "));
    }
    if let Err(e) = el.run_app(&mut app) {
        eprintln!("{}", tf(Msg::ErrEventLoop, &[&e.to_string()]));
        std::process::exit(1);
    }
}

/// 프레임 계측 누적(`NSQL_TRACE_FRAMES=1`) — 60프레임마다 한 줄: 평균/최대 총 ms · 구간별 평균 ms.
struct FrameTrace {
    /// `main()` 시작 시각 — 첫 페인트가 기동 뒤 몇 ms인지(`[startup]`과 같은 기준).
    boot: Instant,
    announced: bool,
    n: u32,
    total_us: u64,
    max_us: u32,
    secs_us: [u64; 6],
}

impl FrameTrace {
    fn new(boot: Instant) -> Self {
        FrameTrace {
            boot,
            announced: false,
            n: 0,
            total_us: 0,
            max_us: 0,
            secs_us: [0; 6],
        }
    }

    fn add(&mut self, total: u32, secs: &[u32; 6]) {
        self.n += 1;
        if !self.announced {
            self.announced = true;
            eprintln!(
                "[frames] tracing on · first paint {:.2}ms at +{:.0}ms",
                f64::from(total) / 1000.0,
                self.boot.elapsed().as_secs_f64() * 1000.0
            );
        }
        self.total_us += u64::from(total);
        self.max_us = self.max_us.max(total);
        for (acc, v) in self.secs_us.iter_mut().zip(secs) {
            *acc += u64::from(*v);
        }
        if self.n >= 60 {
            let n = f64::from(self.n);
            let ms = |us: u64| us as f64 / n / 1000.0;
            eprintln!(
                "[frames] n={} avg {:.2}ms max {:.2}ms · chrome {:.2} editor {:.2} grid {:.2} explorer {:.2} top {:.2} present {:.2}",
                self.n,
                ms(self.total_us),
                f64::from(self.max_us) / 1000.0,
                ms(self.secs_us[0]),
                ms(self.secs_us[1]),
                ms(self.secs_us[2]),
                ms(self.secs_us[3]),
                ms(self.secs_us[4]),
                ms(self.secs_us[5]),
            );
            *self = Self {
                announced: true,
                ..Self::new(self.boot)
            };
        }
    }
}

/// 탐색기 타입어헤드 설정 한 벌(`explorer.typeahead*`).
/// 스키마 목록 옵션(설정 → `SchemaOpts` · 시스템 스키마 기본 숨김 · DBeaver 대조 09-25).
fn schema_opts_from(settings: &Settings) -> nsql_catalog::SchemaOpts {
    nsql_catalog::SchemaOpts {
        show_system: settings.flag("explorer.show_system_schemas"),
        hide_empty: settings.flag("explorer.hide_empty_schemas"),
    }
}

/// 검색 인덱스 설정(`explorer.search_index` · `index_max` · `index_hits_max` · `index_prefetch` · `index_idle_ms` · docs/84 §5).
fn index_cfg_from(settings: &Settings) -> explorer::IndexCfg {
    explorer::IndexCfg {
        on: settings.flag("explorer.search_index"),
        max: settings.int("explorer.index_max").max(0) as usize,
        hits_max: settings.int("explorer.index_hits_max").max(1) as usize,
        prefetch: settings.flag("explorer.index_prefetch"),
        idle_ms: settings.int("explorer.index_idle_ms").max(0) as u64,
        warm_columns_max: settings.int("meta.warm_columns_max").max(0) as usize,
        warm_idle_ms: settings.int("meta.warm_idle_ms").max(0) as u64,
        detail_max: settings.int("meta.detail_max").max(0) as usize,
        detail_ttl_secs: settings.int("meta.detail_ttl_secs").max(0) as u64,
        cols_ttl_secs: settings.int("meta.cols_ttl_secs").max(0) as u64,
        disk_cache: settings.flag("meta.disk_cache"),
        warm_comments: settings.flag("meta.warm_comments"),
        search_desc: settings.flag("explorer.search_desc"),
        scope_current: settings.get("explorer.search_scope") == Some("current"),
    }
}

/// Generate SQL 옵션(설정 `gen.*` → `GenOpts` · docs/83 §3-1).
pub(crate) fn gen_opts_from(settings: &Settings) -> nsql_catalog::GenOpts {
    nsql_catalog::GenOpts {
        qualified: settings.flag("gen.qualified"),
        compact: settings.flag("gen.compact"),
        full_ddl: settings.flag("gen.full_ddl"),
        separate_fk: settings.flag("gen.separate_fk"),
        bind_note: nsql_catalog::BindNote::parse(settings.get("gen.bind_note").unwrap_or("both")),
        // 별칭 = 인텔리센스와 같은 두 설정(사용자 10-15).
        alias_letters: settings.get("intel.alias_style") == Some("letters"),
        alias_upper: settings.flag("intel.alias_upper"),
        format: settings.flag("gen.format"),
    }
}

fn typeahead_cfg(s: &Settings) -> explorer::TypeAheadCfg {
    explorer::TypeAheadCfg {
        enabled: s.flag("explorer.typeahead"),
        timeout_ms: s.int("explorer.typeahead_timeout_ms").clamp(200, 60_000) as u64,
        filter: nexa_ctl::TypeAheadFilter {
            space: s.flag("explorer.typeahead_space"),
            special: s.flag("explorer.typeahead_special"),
        },
        pos: nexa_ctl::HudPos::parse(s.get("explorer.typeahead_pos").unwrap_or("bottom_left")),
    }
}

/// 결과 글꼴(설정 `grid.font_face`): 비면 None(= UI 글꼴) · `mono` = 편집기 고정폭 · 그 외 = 글꼴 이름(못 찾으면 시스템 UI 본이 첫 폴백).
fn load_grid_font(face: &str, mono_pref: Option<&str>) -> Option<Font> {
    let face = face.trim();
    if face.is_empty() {
        // Windows: 시스템 UI 체인은 맑은 고딕이 먼저라(x-높이 작고 획이 가늘다) 작고 연하게 보였다(사용자 09-16) →
        // 결과 글꼴 기본 = **Calibri 10pt(13px)**(사용자 확인 09-16 · Golden 결과 그리드) · 없으면 Segoe UI · 한글은 맑은 고딕 폴백.
        if cfg!(target_os = "windows") {
            return nexa_font::ui_font(Some("Calibri"))
                .or_else(|| nexa_font::ui_font(Some("Segoe UI")))
                .map(|l| l.font);
        }
        return None;
    }
    if face.eq_ignore_ascii_case("mono") {
        return nexa_font::mono_font(mono_pref).map(|l| l.font);
    }
    nexa_font::ui_font(Some(face)).map(|l| l.font)
}

/// 툴바 버튼(id · 라벨 = 툴팁 문구) — 표시 여부 메뉴·설정 `toolbar.hidden`의 원천(순서는 `build_toolbar`와 같다).
const TOOLBAR_ITEMS: &[(&str, Msg)] = &[
    ("file.new", Msg::TipNew),
    ("file.open", Msg::TipOpen),
    ("file.save", Msg::TipSave),
    ("file.save_as", Msg::TipSaveAs),
    ("edit.undo", Msg::MnUndo),
    ("edit.redo", Msg::MnRedo),
    ("run.statement", Msg::TipRunStatement),
    ("run.stop", Msg::TipRunStop),
    ("run.all", Msg::TipRunAll),
    ("run.commit", Msg::TipCommit),
    ("run.rollback", Msg::TipRollback),
    ("tx.log", Msg::TipTxLog),
    ("conn.toggle", Msg::TipConnect),
    ("conn.disconnect", Msg::TipDisconnect),
    ("conn.sessions", Msg::TipSessions),
    // 툴바 [객체 찾기](56 · 10-16) — `TOOLBAR_BLOCKS`와 짝(시험 `toolbar_blocks_cover_every_hideable_item_once`가 둘을 대조).
    // 툴바 [변수](사용자 10-23 · 객체 찾기 왼쪽 · 열기만).
    ("view.variables", Msg::TipVariables),
    ("view.find_objects", Msg::TipFindObjects),
    ("view.log", Msg::TipLog),
    // ★ AI 그룹(11-11): [대화 탭] [편집기 옆에].
    ("ai.side", Msg::TipAiSide),
];

/// 파일 대화상자의 용도 — 같은 대화상자를 편집기 열기/저장과 로그 내보내기가 나눠 쓴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilePurpose {
    Editor,
    LogExport,
    /// 설정의 폴더 경로 고르기(설정 키) — 고른 폴더를 그 설정에 넣는다.
    SettingFolder(&'static str),
    /// 디스크에서 바로 실행할 SQL 파일 고르기(docs/59 §4 3단계).
    RunFile,
    /// 프로젝트 파일 열기/저장 · 프로젝트 폴더 추가(docs/67).
    Project,
    /// SQL Preview 본문을 파일로(docs/83 §4).
    SqlPreview,
    /// 값 보기 창: 셀 값을 파일로 저장 / 파일에서 넣기(docs/87 §5).
    CellValue,
    /// ★ Import 창의 원료 파일 고르기(docs/89 §3-3).
    Import,
    /// ★ 설정 내보내기(Save = Portable JSON)/가져오기(Open = `import_json`)(사용자 10-24 · docs/24 §5).
    SettingsFile,
    /// ★ 라이선스 파일 열기(docs/23 §1-3 · 라이선스 창).
    License,
    /// ★ 드라이버 패키지/오프라인 번들 zip(드라이버 관리자 [파일에서 설치…] · D-350).
    DriverPackage,
    /// ★ AI 채팅 첨부 파일(docs/110 · 11-11).
    AiAttach,
    /// ★ T-8 GUI 2차(10-31): 결과 그리드 → 파일 스트리밍 내보내기(Save · 형식 = 확장자 csv/tsv/json/jsonl/sql).
    ResultExport,
    /// ★ T-31b(11-04 · D-459): 접속 프로필 내보내기(Save · 비밀번호 제외)/가져오기(Open · 같은 이름은 건너뜀).
    ProfilesFile,
}

/// 파일에서 셀에 넣은 결과 = (이진 바이트, 글, 바이트 수).
type CellLoad = (Option<Vec<u8>>, Option<String>, usize);

/// 읽은 파일을 어떻게 쓸 것인가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadMode {
    Open,
    ReadOnly,
    /// 앞부분 이만큼(바이트)만 — 읽기 전용 안내 탭.
    Head(u64),
    /// 편집기에 싣지 않고 실행.
    Run,
}

struct FileLoaded {
    path: PathBuf,
    mode: LoadMode,
    /// 자리 탭(스레드 적재) · None = 동기 경로(지금 만든다) 또는 실행.
    tab: Option<u64>,
    /// 적재를 시작할 때의 활성 탭(실행 = 그 탭의 세션으로만).
    origin: u64,
    result: Result<fileload::Loaded, String>,
}

/// 스레드 적재 한 건(진행 상태 + 받을 곳).
/// ★ **다중 열기 순차 적재**(사용자 09-22): 파일 대화상자에서 여러 파일을 고르면 자리 탭을 **먼저 전부** 만들고,
/// 작업 스레드 **하나**가 고른 순서대로 읽어 탭마다 결과를 보낸다(파일별 독립 · 동시 스레드 N개의 경합 없음).
/// 그동안 이미 채워진 탭은 바로 편집할 수 있다(자리 탭만 읽기 전용 · 탭 격리 적재 규칙 docs/59 §5).
struct MultiLoad {
    rx: std::sync::mpsc::Receiver<(PathBuf, u64, Result<fileload::Loaded, String>)>,
    /// 아직 안 온 결과 수.
    remaining: usize,
    total: usize,
    origin: u64,
    started: Instant,
}

struct LoadJob {
    rx: std::sync::mpsc::Receiver<Result<fileload::Loaded, String>>,
    path: PathBuf,
    mode: LoadMode,
    tab: Option<u64>,
    origin: u64,
    name: String,
    /// 읽을 양(바이트 · "앞부분만"이면 그만큼).
    total: u64,
    started: Instant,
    /// 진행 막을 다시 그리는 박자(T-576).
    pace: pace::Pace,
    prog: std::sync::Arc<fileload::Progress>,
    /// 받았지만 아직 옮겨 넣지 않은 결과(100% 프레임을 기다린다).
    ready: Option<Result<fileload::Loaded, String>>,
    /// 100% 프레임을 그렸는가.
    shown_full: bool,
}

/// 되돌리기 규칙(설정 → (쉬었다 치면 새 묶음 ms, 거대 편집 확인 바이트)).
fn undo_rules(s: &Settings) -> (u64, usize) {
    (
        s.int("editor.undo_group_ms").max(0) as u64,
        (s.int("editor.undo_giant_mb").max(0) as usize) << 20,
    )
}

/// 큰 파일 단계 기준(설정 → [(바이트, 줄 수); L1, L2]).
/// 설정 `oracle.client_*` → Oracle 드라이버(첫 Oracle 접속 전에 넘긴 값이 이번 실행에 쓰인다).
fn apply_oracle_client(s: &Settings) {
    // 경로 설정의 내장 변수(`${nsqlHome}` · `${userHome}` · `${env:…}` — 프로젝트·파일은 앱 문맥이라 여기서는 없음 · 사용자 09-23).
    let m = nsql_script::intrinsic::build(&nsql_script::intrinsic::Context {
        user_home: std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from),
        app_home: nsql_settings::config_dir(),
        exec: std::env::current_exe().ok(),
        cwd: std::env::current_dir().ok(),
        ..Default::default()
    });
    nsql_drivers::set_oracle_client(
        s.get("oracle.client_mode") == Some("manual"),
        &nsql_script::intrinsic::expand(s.get("oracle.client_dir").unwrap_or(""), &m),
        &nsql_script::intrinsic::expand(s.get("oracle.tns_admin").unwrap_or(""), &m),
    );
    // ★ Oracle 드라이버 선택(docs/110 · `oracle.driver` · D-277): 접속마다 레지스트리가 읽는다 → 재시작 없이 다음 접속부터.
    nsql_drivers::set_oracle_driver(nsql_drivers::OracleDriver::parse(
        s.get("oracle.driver").unwrap_or("thin"),
    ));
}

/// 설정 창 DBMS 그룹의 **읽기 전용 정보 값**(`nsql_settings::INFO_KEYS`) — 파일 시스템만 읽는다(네트워크 0 · 라이브러리 로드 0).
fn dbms_info_values() -> Vec<(String, String)> {
    let o = nsql_drivers::oracle_client_info();
    // 없는 경로 = **공백**(사용자 09-21).
    let none = String::new;
    let path =
        |p: &Option<std::path::PathBuf>| p.as_ref().map_or_else(none, |x| x.display().to_string());
    let search_var = if cfg!(target_os = "windows") {
        "PATH"
    } else if cfg!(target_os = "macos") {
        "DYLD_LIBRARY_PATH"
    } else {
        "LD_LIBRARY_PATH"
    };
    let source = if !o.included {
        t(Msg::ValDbmsNotIncluded).to_string()
    } else {
        match o.source {
            "setting" => t(Msg::ValOraSrcSetting).to_string(),
            "env" => t(Msg::ValOraSrcEnv).to_string(),
            "oracle_home" => t(Msg::ValOraSrcHome).to_string(),
            "search_path" => tf(Msg::ValOraSrcPath, &[search_var]),
            "well_known" => t(Msg::ValOraSrcWellKnown).to_string(),
            _ => t(Msg::ValOraSrcNotFound).to_string(),
        }
    };
    // TNS_ADMIN이 정해진 방법 — 경로 자체는 위의 TNS_ADMIN 칸에 나온다(중복 표시 제거 · 사용자 09-21).
    let tns_how = match o.tns_source {
        "setting" => t(Msg::ValOraTnsSetting),
        "env" => t(Msg::ValOraTnsEnv),
        "client_dir" => t(Msg::ValOraTnsClientDir),
        "oracle_home" => t(Msg::ValOraTnsHome),
        _ => t(Msg::ValOraTnsNone),
    };
    // ★ 정해진 자리에 **있는가**만 말한다(사용자 09-21 — 자동이든 직접 지정이든 같다): 있음 — 경로 / 없음 — 어디에 무엇이 없는지.
    let found = |p: &std::path::PathBuf| tf(Msg::ValOraFound, &[&p.display().to_string()]);
    let missing_in = |file: &str, dir: &Option<std::path::PathBuf>| match dir {
        Some(d) => tf(Msg::ValOraMissingIn, &[file, &d.display().to_string()]),
        None => t(Msg::ValOraMissing).to_string(),
    };
    let tnsnames = match &o.tnsnames {
        Some(p) => {
            let head: Vec<&str> = o.aliases.iter().take(8).map(String::as_str).collect();
            let more = if o.aliases.len() > head.len() {
                ", …"
            } else {
                ""
            };
            tf(
                Msg::ValOraAliases,
                &[
                    &p.display().to_string(),
                    &o.aliases.len().to_string(),
                    &format!("{}{more}", head.join(", ")),
                ],
            )
        }
        None => missing_in("tnsnames.ora", &o.tns_admin),
    };
    // ★ D-350(사용자 10-23 "다운로드 전/후 상태"): 내장 / 확장 설치됨(id·버전) / 미설치(자동 설치 안내) — 설정 창을 다시 활성화하거나 설치·삭제 뒤 갱신.
    let included = |d: Dialect, yes: Msg| match nsql_drivers::driver_status(d) {
        nsql_drivers::DriverStatus::Builtin => t(yes).to_string(),
        nsql_drivers::DriverStatus::Extension { id, version } => {
            tf(Msg::ValDriverExtInstalled, &[&id, &version])
        }
        nsql_drivers::DriverStatus::Missing { ids } => {
            tf(Msg::ValDriverMissing, &[ids.first().unwrap_or(&"?")])
        }
    };
    let drv_root = nsql_drivers::ext::driver_dir();
    let drv_folder = drv_root
        .as_ref()
        .map_or_else(String::new, |p| p.display().to_string());
    let drv_index = drv_root.as_ref().map_or_else(
        || t(Msg::ValDriverIndexNone).to_string(),
        |r| match (
            nsql_drivers::ext::install::cached_index(r),
            nsql_drivers::ext::install::cached_index_age(r),
        ) {
            (Some(idx), Some(age)) => tf(
                Msg::ValDriverIndexAge,
                &[
                    &idx.drivers.len().to_string(),
                    &(age.as_secs() / 60).to_string(),
                ],
            ),
            _ => t(Msg::ValDriverIndexNone).to_string(),
        },
    );
    let drv_installed = {
        let list: Vec<String> = drv_root
            .as_ref()
            .map(|r| nsql_drivers::ext::list_extensions_in(r))
            .unwrap_or_default()
            .into_iter()
            .map(|e| format!("{} {}", e.id, e.version))
            .collect();
        if list.is_empty() {
            t(Msg::ValDriverNoneInstalled).to_string()
        } else {
            list.join(" · ")
        }
    };
    // ★ Oracle 드라이버 정보(docs/110 §4-2): 지금 쓰일 드라이버 + 못 하는 것 · 빌드에 한쪽만 있으면 "선택지 없음" 안내.
    //   Thin이 쓰일 때 Instant Client 칸(라이브러리·버전·sqlnet)은 "쓰지 않음"(tnsnames는 Thin도 읽는다).
    let thin = o.driver == "thin";
    let driver_info = {
        let chosen_thin = o.chosen == "thin";
        match (o.included, o.thin_included) {
            (false, false) => t(Msg::ValDbmsNotIncluded).to_string(),
            (true, true) => t(if thin {
                Msg::ValOraDrvThin
            } else {
                Msg::ValOraDrvOci
            })
            .to_string(),
            (false, true) if chosen_thin => t(Msg::ValOraDrvThin).to_string(),
            (false, true) => tf(Msg::ValOraDrvOnlyThin, &[t(Msg::ValOraDrvThin)]),
            (true, false) if chosen_thin => tf(Msg::ValOraDrvOnlyOci, &[t(Msg::ValOraDrvOci)]),
            (true, false) => t(Msg::ValOraDrvOci).to_string(),
        }
    };
    let unused = || t(Msg::ValOraThinUnused).to_string();
    vec![
        (
            "oracle.info_driver".into(),
            if nsql_drivers::is_builtin(Dialect::Oracle) {
                driver_info
            } else {
                included(Dialect::Oracle, Msg::ValDbmsNotIncluded)
            },
        ),
        // 자동 탐지 방식에서 **잠긴 입력 칸**에 보여 줄 값(탐지된 폴더 · 없으면 공백) — 설정 창이 종속 조건이 안 맞을 때만 쓴다.
        ("oracle.client_dir".into(), path(&o.dir)),
        ("oracle.tns_admin".into(), path(&o.tns_admin)),
        // 판단 근거 한 줄 — 각 폴더 항목의 설명 아래에(별도 항목 "폴더가 정해진 방법"은 없앴다 · 사용자 09-21).
        (
            "oracle.client_dir#note".into(),
            tf(Msg::ValOraBasis, &[&source]),
        ),
        (
            "oracle.tns_admin#note".into(),
            tf(Msg::ValOraBasis, &[tns_how]),
        ),
        (
            "oracle.info_library".into(),
            if thin {
                unused()
            } else {
                match &o.library {
                    Some(p) => found(p),
                    None if o.included => missing_in(o.library_name, &o.dir),
                    None => String::new(),
                }
            },
        ),
        (
            "oracle.info_version".into(),
            if thin {
                unused()
            } else {
                o.version
                    .clone()
                    .unwrap_or_else(|| t(Msg::ValOraNotLoaded).to_string())
            },
        ),
        ("oracle.info_tnsnames".into(), tnsnames),
        (
            "oracle.info_sqlnet".into(),
            if thin {
                unused()
            } else {
                match &o.sqlnet {
                    Some(p) => found(p),
                    None => missing_in("sqlnet.ora", &o.tns_admin),
                }
            },
        ),
        (
            "mssql.info_driver".into(),
            included(Dialect::Mssql, Msg::ValDbmsBuiltinMssql),
        ),
        (
            "pg.info_driver".into(),
            included(Dialect::Postgres, Msg::ValDbmsBuiltinPg),
        ),
        (
            "sqlite.info_driver".into(),
            included(Dialect::Sqlite, Msg::ValDbmsBuiltinSqlite),
        ),
        (
            "mysql.info_driver".into(),
            included(Dialect::Mysql, Msg::ValDbmsBuiltinMysql),
        ),
        ("driver.info_folder".into(), drv_folder),
        ("driver.info_index".into(), drv_index),
        ("driver.info_installed".into(), drv_installed),
        (
            "driver.info_odbc".into(),
            included(Dialect::Odbc, Msg::ValDbmsBuiltinOdbc),
        ),
        (
            "driver.info_duckdb".into(),
            included(Dialect::Duckdb, Msg::ValDbmsBuiltinDuckdb),
        ),
        (
            "driver.info_clickhouse".into(),
            included(Dialect::Clickhouse, Msg::ValDbmsBuiltinClickhouse),
        ),
        // Db2 · Access = ODBC 어댑터 위 방언(D-359 · D-360): 어댑터가 있으면 안내문(벤더 런타임은 사용자 설치).
        (
            "driver.info_db2".into(),
            included(Dialect::Db2, Msg::ValDbmsOdbcDb2),
        ),
        (
            "driver.info_access".into(),
            included(Dialect::Access, Msg::ValDbmsOdbcAccess),
        ),
    ]
}

/// 큰 파일 단계별 기능 제한 기준(설정 `file.large_ext_level` · `file.large_syntax_level` — off = 0 · l1 = 1 · l2 = 2).
fn large_feature_levels(s: &Settings) -> (u8, u8) {
    let lv = |k: &str, d: u8| match s.get(k) {
        Some("off") => 0,
        Some("l1") => 1,
        Some("l2") => 2,
        _ => d,
    };
    (
        lv("file.large_ext_level", 1),
        lv("file.large_syntax_level", 2),
    )
}

fn large_cfg(s: &Settings) -> [(usize, usize); 2] {
    let mb = |k: &str| (s.int(k).max(0) as usize) << 20;
    let n = |k: &str| s.int(k).max(0) as usize;
    [
        (mb("file.large_l1_mb"), n("file.large_l1_lines")),
        (mb("file.large_l2_mb"), n("file.large_l2_lines")),
    ]
}

/// `text` 안의 `q` 일치를 `out`에 더한다(겹치지 않게 · `base` = `text[0]`의 본문 글자 인덱스). 대소문자·단어 단위 옵션.
/// 단어 단위: 일치의 앞뒤가 단어 글자면 일치가 아니다(줄의 처음·끝은 경계다 — 그 밖은 줄바꿈이니까).
fn find_in_chars(
    text: &[char],
    base: usize,
    q: &[char],
    case_sensitive: bool,
    whole_word: bool,
    out: &mut Vec<(usize, usize)>,
) {
    let eq = |a: char, b: char| {
        if case_sensitive {
            a == b
        } else {
            a.to_lowercase().eq(b.to_lowercase())
        }
    };
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    // 한글이 든 질의 = 자모열 검색(조합 중 "ㄴ"·"내"도 "내용"에 걸린다 · nsql-core `hangul` · 사용자 09-23).
    if nsql_core::hangul::has_hangul_chars(q) {
        let qj = nsql_core::hangul::decompose_chars(q, !case_sensitive);
        let mut found = Vec::new();
        nsql_core::hangul::find_jamo(text, &qj, !case_sensitive, &mut found);
        for (s, e) in found {
            let boundary_ok = !whole_word
                || ((s == 0 || !is_word(text[s - 1])) && (e >= text.len() || !is_word(text[e])));
            if boundary_ok {
                out.push((base + s, base + e));
            }
        }
        return;
    }
    let mut i = 0;
    while i + q.len() <= text.len() {
        if text[i..i + q.len()].iter().zip(q).all(|(a, b)| eq(*a, *b)) {
            let boundary_ok = !whole_word
                || ((i == 0 || !is_word(text[i - 1]))
                    && (i + q.len() >= text.len() || !is_word(text[i + q.len()])));
            if boundary_ok {
                out.push((base + i, base + i + q.len()));
                i += q.len();
                continue;
            }
        }
        i += 1;
    }
}

/// 실행 스크립트의 문장 본문 목록(오류 이벤트의 index로 찾는다).
/// 분할은 **러너와 같은 방언 규칙**이어야 한다(index가 어긋나면 오류·결과가 다른 문장에 붙는다) — `split_script_in`.
fn split_items(src: &str, dialect: Dialect) -> Vec<String> {
    nsql_script::split_script_in(src, Some(dialect))
        .into_iter()
        .map(|i| i.text)
        .collect()
}

/// ★ T-371: [`split_items`]와 같은 분할의 **실행 텍스트 시작 글자 인덱스**(`src` 기준) — 원문 조각을 다듬은 것(`trim` · 끝 `;`)이
/// 실행 텍스트와 같을 때만 `Some`(그때 드라이버 오류 위치 = 시작 + 위치) · `EXEC` 정규화 등으로 다르면 `None`.
fn split_item_starts(src: &str, dialect: Dialect) -> Vec<Option<usize>> {
    nsql_script::split_script_in(src, Some(dialect))
        .into_iter()
        .map(|i| app::run::item_start_char(src, &i.span, &i.text))
        .collect()
}

/// `editor.rulers` = "80, 120" → 열 목록(0·비정상 값 제외).
fn parse_rulers(v: &str) -> Vec<usize> {
    v.split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|t| t.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .collect()
}

/// `editor.whitespace*` 4키 → [`nexa_ctl::WhitespaceStyle`].
fn whitespace_style(settings: &Settings) -> nexa_ctl::WhitespaceStyle {
    use nexa_ctl::{WhitespaceMode, WhitespaceStyle};
    let mode = match settings.get("editor.whitespace") {
        Some("none") => WhitespaceMode::None,
        Some("all") => WhitespaceMode::All,
        _ => WhitespaceMode::Selection,
    };
    let chars: Vec<char> = settings
        .get("editor.whitespace_chars")
        .unwrap_or("·→$")
        .chars()
        .collect();
    let pick = |i: usize, d: char| match chars.get(i) {
        Some('_') | None => d,
        Some(c) => *c,
    };
    let (color, hex_alpha) = color_alpha_setting(settings, "editor.whitespace_color");
    WhitespaceStyle {
        mode,
        space: pick(0, '\0'),
        tab: pick(1, '\0'),
        eol: pick(2, '\0'),
        color,
        // `#RRGGBBAA`의 AA가 있으면 `editor.whitespace_alpha`보다 우선(09-17).
        alpha: hex_alpha
            .unwrap_or((settings.int("editor.whitespace_alpha") as f32 / 100.0).clamp(0.0, 1.0)),
    }
}

/// 페이드·슬라이드 ms — 애니메이션 마스터(`ui.animations` · auto = OS 동작 줄이기)가 꺼져 있으면 0.
fn fade_ms(settings: &Settings, key: &str, max: i64) -> u32 {
    if settings.animations_enabled() {
        settings.int(key).clamp(0, max) as u32
    } else {
        0
    }
}

/// 신호등 정책(설정 `probe.*` · 실효 값 = 향상 모드 반영).
fn probe_policy(settings: &Settings) -> probe::ProbePolicy {
    let secs = |k: &str, min: i64| Duration::from_secs(settings.int(k).max(min) as u64);
    let ms = |k: &str, min: i64| Duration::from_millis(settings.int(k).max(min) as u64);
    probe::ProbePolicy {
        enabled: settings.flag("probe.enabled"),
        max_retries: settings.int("probe.max_retries").max(0) as u32,
        // 09-30 ms 단위(하한 = 레지스트리 · 재시도 대기 5초는 26 §8 부하 규칙).
        timeout: ms("probe.timeout_ms", 100),
        retry_delay: ms("probe.retry_delay_ms", 5000),
        interval: secs("probe.interval", 5),
        icmp: settings.flag("probe.icmp"),
        dns_cache: std::time::Duration::from_secs(
            settings.int("probe.dns_cache_secs").clamp(0, 86_400) as u64,
        ),
    }
}

/// 거터 우클릭 메뉴 항목(순수 함수 · 사용자 09-23 정정 둘):
/// 맨 위 `bmg.view`(늘 · 좌측 북마크 패널 열기) → 줄 위에서만(`line = Some((북마크 있음, 니모닉))`)
/// `bmg.toggle`(늘 활성 · 있으면 ✓ · "제거" 항목 없음) · `bmg.mn:1..9`(없으면 만들어 지정 · 지금 것은 ✓ · 같은 번호 다시 = 해제) ·
/// `bmg.mn:clear`(니모닉이 있을 때만 · ★ 하위 메뉴가 아니라 "니모닉 ▸" **바로 밑** 최상위 항목 · 사용자 10-22).
/// 마지막 줄 아래 빈 영역(`line = None`)에서는 "북마크 보기"만. `used` = 이 문서에서 쓰는 (니모닉, 줄 0기준) — 다른 북마크 것은
/// "사용 중: N줄" 보조 글(사용자 10-22 · 고르면 호스트가 가져오기 확인).
/// ★ `git`(D-520 · 11-23) = 그 줄의 git 변경 되돌리기 항목: None = 두지 않음 · Some(활성) = 맨 아래 구분선 뒤 `bmg.git_revert`.
///   `bookmarks = false`(북마크 기능 꺼짐)면 북마크 항목 없이 git 항목만.
fn bm_gutter_items(
    line: Option<(bool, Option<u8>)>,
    used: &[(u8, usize)],
    bookmarks: bool,
    git: Option<bool>,
) -> Vec<nexa_ctl::controls::ctxmenu::CtxItem> {
    use nexa_ctl::controls::ctxmenu::CtxItem;
    let git_item = git.map(|en| CtxItem::maybe("bmg.git_revert", t(Msg::MnGitRevertHunkHere), en));
    if !bookmarks {
        return git_item.into_iter().collect();
    }
    let mut out = vec![CtxItem::item("bmg.view", t(Msg::MnBookmarksPanel))];
    let Some((has_bm, mnemonic)) = line else {
        return out;
    };
    let mn: Vec<CtxItem> = (1..=9u8)
        .map(|n| {
            // 사용 중(자기 것 포함) = ✓ + 줄 번호만(사용자 10-22 "사용중 글씨는 제외 · 00줄만").
            let line = used.iter().find(|(m, _)| *m == n).map(|(_, l)| *l);
            CtxItem::item(format!("bmg.mn:{n}"), format!("{n}  (Ctrl+{n})"))
                .with_checked(mnemonic == Some(n) || line.is_some())
                .with_sub(line.map_or(String::new(), |l| {
                    format!("  {}", tf(Msg::MnBmMnemonicInUse, &[&(l + 1).to_string()]))
                }))
        })
        .collect();
    // 토글 하나가 추가/제거를 다 하므로 "제거" 항목은 두지 않는다(사용자 09-23 정정) — 상태는 ✓로만 보인다.
    out.extend([
        CtxItem::Separator,
        CtxItem::item("bmg.toggle", t(Msg::MnBmToggle)).with_checked(has_bm),
        CtxItem::submenu("bmg.mn", t(Msg::MnBmMnemonic), mn),
        CtxItem::maybe(
            "bmg.mn:clear",
            t(Msg::MnBmMnemonicClear),
            mnemonic.is_some(),
        ),
    ]);
    if let Some(it) = git_item {
        out.extend([CtxItem::Separator, it]);
    }
    out
}

#[cfg(test)]
mod bm_gutter_tests {
    use super::*;
    use nexa_ctl::controls::ctxmenu::CtxItem;

    fn enabled(items: &[CtxItem], id: &str) -> Option<bool> {
        items.iter().find_map(|it| match it {
            CtxItem::Item { id: i, enabled, .. } if i == id => Some(*enabled),
            _ => None,
        })
    }

    /// 맨 위 "북마크 보기"는 늘 · 토글 하나(늘 활성 · 있으면 ✓ · "제거" 항목 없음 · 사용자 09-23 정정) ·
    /// 니모닉 해제는 니모닉이 있을 때만 · 빈 영역(None) = 보기만.
    #[test]
    fn gutter_menu_enables_by_line_state() {
        let checked = |items: &[CtxItem], id: &str| -> Option<bool> {
            items.iter().find_map(|it| match it {
                CtxItem::Item { id: i, checked, .. } if i == id => *checked,
                _ => None,
            })
        };
        let blank = bm_gutter_items(None, &[], true, None);
        assert_eq!(blank.len(), 1, "below text: view only");
        assert_eq!(enabled(&blank, "bmg.view"), Some(true));
        let none = bm_gutter_items(Some((false, None)), &[], true, None);
        assert_eq!(enabled(&none, "bmg.view"), Some(true));
        assert_eq!(enabled(&none, "bmg.toggle"), Some(true));
        assert_eq!(checked(&none, "bmg.toggle"), Some(false));
        assert_eq!(enabled(&none, "bmg.remove"), None, "no remove item");
        let bm = bm_gutter_items(Some((true, None)), &[], true, None);
        assert_eq!(enabled(&bm, "bmg.toggle"), Some(true));
        assert_eq!(checked(&bm, "bmg.toggle"), Some(true));
        let sub = |items: &[CtxItem]| -> Vec<CtxItem> {
            items
                .iter()
                .find_map(|it| match it {
                    CtxItem::Item { children, .. } if !children.is_empty() => {
                        Some(children.clone())
                    }
                    _ => None,
                })
                .expect("mnemonic submenu")
        };
        // ★ "니모닉 지우기"는 하위 메뉴가 아니라 "니모닉 ▸" 바로 밑(사용자 10-22).
        assert_eq!(enabled(&bm, "bmg.mn:clear"), Some(false));
        assert_eq!(
            enabled(&sub(&bm), "bmg.mn:clear"),
            None,
            "not inside submenu"
        );
        let with_mn = bm_gutter_items(Some((true, Some(3))), &[], true, None);
        assert_eq!(enabled(&with_mn, "bmg.mn:clear"), Some(true));
        assert_eq!(sub(&with_mn).len(), 9, "1..9 only");
        let ids: Vec<&str> = with_mn
            .iter()
            .filter_map(|it| match it {
                CtxItem::Item { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            ids,
            ["bmg.view", "bmg.toggle", "bmg.mn", "bmg.mn:clear"],
            "clear right below the mnemonic submenu"
        );
        // 사용 중 보조 글(사용자 10-22): 다른 북마크의 번호에만 · 자기 것(✓)에는 없음.
        // ★ git 변경 되돌리기(D-520): 맨 아래 · 덩어리 줄에서만 활성 · 북마크가 꺼져 있으면 그 항목만 · git 정보가 없으면 없음.
        let ids_of = |items: &[CtxItem]| -> Vec<String> {
            items
                .iter()
                .filter_map(|it| match it {
                    CtxItem::Item { id, .. } => Some(id.clone()),
                    _ => None,
                })
                .collect()
        };
        let g = bm_gutter_items(Some((false, None)), &[], true, Some(true));
        assert_eq!(
            ids_of(&g).last().map(String::as_str),
            Some("bmg.git_revert")
        );
        assert_eq!(enabled(&g, "bmg.git_revert"), Some(true));
        let g_off = bm_gutter_items(Some((false, None)), &[], true, Some(false));
        assert_eq!(enabled(&g_off, "bmg.git_revert"), Some(false));
        let only = bm_gutter_items(Some((false, None)), &[], false, Some(true));
        assert_eq!(ids_of(&only), ["bmg.git_revert"]);
        assert!(bm_gutter_items(Some((false, None)), &[], false, None).is_empty());
        assert_eq!(enabled(&none, "bmg.git_revert"), None);
        let used = bm_gutter_items(Some((true, Some(3))), &[(3, 10), (5, 41)], true, None);
        let sub_of = |items: &[CtxItem], id: &str| -> Option<String> {
            items.iter().find_map(|it| match it {
                CtxItem::Item { id: i, sub, .. } if i == id => sub.clone(),
                _ => None,
            })
        };
        let line = |n: &str| format!("  {}", tf(Msg::MnBmMnemonicInUse, &[n]));
        assert_eq!(
            sub_of(&sub(&used), "bmg.mn:3").as_deref(),
            Some(line("11").as_str()),
            "자기 니모닉도 줄 번호"
        );
        assert_eq!(
            sub_of(&sub(&used), "bmg.mn:5").as_deref(),
            Some(line("42").as_str())
        );
        assert_eq!(
            checked(&sub(&used), "bmg.mn:5"),
            Some(true),
            "다른 북마크가 써도 ✓"
        );
        assert_eq!(checked(&sub(&used), "bmg.mn:7"), Some(false));
        assert_eq!(sub_of(&sub(&used), "bmg.mn:7"), None);
    }
}

/// 편집기 묶음 조정값(T-66 · 비노출 설정 `editor.*` → [`editors::EditorTuning`]).
fn editor_tuning(settings: &Settings) -> editors::EditorTuning {
    let i = |k: &str| settings.int(k);
    editors::EditorTuning {
        tab_tip_ms: i("editor.tab_tip_ms").max(0) as u128,
        close_confirm_ms: i("editor.close_confirm_ms").max(0) as u128,
        sections_settle_ms: i("editor.sections_settle_ms").max(0) as u128,
        detect_lines: i("editor.detect_indent_lines").max(1) as usize,
        badge_menu_w: i("editor.badge_menu_w").max(1) as f32,
        tab_menu_w: i("editor.tab_menu_w").max(1) as f32,
    }
}

/// 결과 그리드 조정값(T-66 · 비노출 설정 `grid.*` → [`grid::GridTuning`]).
fn grid_tuning(settings: &Settings) -> grid::GridTuning {
    let i = |k: &str| settings.int(k);
    grid::GridTuning {
        cell_pad: i("grid.cell_pad").max(0) as f32,
        chip_strip_h: i("grid.chip_strip_h").max(1) as f32,
        page_box_w: i("grid.page_box_w").max(1) as f32,
        insert_band_w: i("grid.insert_band_w").max(1) as f32,
        autosize_rows: i("grid.autosize_rows").max(1) as usize,
        autofit_rows: i("grid.autofit_rows").max(1) as usize,
        type_sample_rows: i("grid.type_sample_rows").max(1) as usize,
        dblclick_ms: i("grid.dblclick_ms").max(1) as u128,
        mark_tip_ms: i("grid.mark_tip_ms").max(0) as u64,
    }
}

/// 로그 창 조정값(T-66 · 비노출 설정 `log.*` → [`log_win::LogTuning`]) — 순수 변환(범위는 레지스트리가 지킨다).
fn log_tuning(settings: &Settings) -> log_win::LogTuning {
    let i = |k: &str| settings.int(k);
    log_win::LogTuning {
        tip_ms: i("log.tip_ms").max(0) as u128,
        pad: i("log.pad").max(0) as f32,
        row_extra: i("log.row_extra").max(0) as f32,
        switch_track_w: i("log.switch_track_w").max(1) as f32,
        switch_gap: i("log.switch_gap").max(0) as f32,
        switch_label_extra: i("log.switch_label_extra").max(0) as f32,
        wheel_div: i("log.wheel_div").max(1) as i32,
        window_w: i("log.window_w").max(200) as f64,
        window_h: i("log.window_h").max(120) as f64,
        menu_min_w: i("log.menu_min_w").max(0) as i32,
    }
}

#[cfg(test)]
mod tuning_tests {
    use super::*;

    /// ★ T-66 값 불변: 조정값 구조체의 기본값 = 레지스트리 기본값(설정 파일이 없을 때의 변환 결과) — 둘이 어긋나면
    /// 기동 뒤 동작이 코드 기본값과 달라진다(접속 창 `port_w` 58 ↔ 72의 전례).
    #[test]
    fn tuning_defaults_match_registry() {
        // 없는 파일 = 레지스트리 기본값만(실제 설정 폴더를 읽지 않는다).
        let s = Settings::open(std::path::PathBuf::from("__tuning_test_nonexistent__.conf"));
        assert_eq!(log_tuning(&s), log_win::LogTuning::default());
        assert_eq!(editor_tuning(&s), editors::EditorTuning::default());
        assert_eq!(grid_tuning(&s), grid::GridTuning::default());
        assert_eq!(s.int("grid.result_menu_w"), 200);
    }
}

fn conn_tuning(settings: &Settings) -> conn_win::ConnTuning {
    let i = |k: &str| settings.int(k);
    conn_win::ConnTuning {
        delete_confirm_ms: i("login.delete_confirm_ms").max(0) as u64,
        close_after_ms: i("login.close_after_connect_ms").max(0) as u64,
        tooltip_ms: i("ui.tooltip_delay_ms").max(0) as u128,
        dblclick_ms: i("ui.dblclick_ms").max(0) as u128,
        copy_feedback_ms: i("ui.copy_feedback_ms"),
        slide_ms: fade_ms(settings, "ui.slide_ms", 1000) as f32,
        window_w: i("login.window_w").max(400) as f32,
        window_h: i("login.window_h").max(300) as f32,
        panel_w: i("login.panel_w").max(200) as f32,
        button_scale: i("login.button_scale_pct").clamp(100, 250) as f32 / 100.0,
        port_w: i("login.port_w").max(40) as f32,
    }
}

/// 내장 데모 스크립트(`examples/demo.sql` · SQLite · dept/emp + sales 5,000행) — 배포본에 파일을 따로 두지 않는다(DR-27).
const DEMO_SQL: &str = include_str!("../../../examples/demo.sql");

/// `path`에 데모 DB를 만든다(파일이 이미 있으면 스크립트를 건너뛰고 그대로 쓴다). 실패하면 만들다 만 파일을 지운다.
fn create_demo_db(path: &Path) -> Result<String, String> {
    let shown = path.display().to_string();
    if path.exists() {
        return Ok(shown);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let target = format!("sqlite:{shown}");
    let spec = nsql_drivers::parse_target(&target, Dialect::Sqlite)?;
    let session = nsql_drivers::open(&spec, Dialect::Sqlite).map_err(|e| e.message)?;
    let opener: nsql_run::Opener = Box::new(|_| {
        Err(nsql_core::DbError {
            code: None,
            message: "demo: no reconnect".into(),
            position: None,
        })
    });
    let mut runner = nsql_run::Runner::new(Dialect::Sqlite, opener).with_session(session, "demo");
    let mut errors: Vec<String> = Vec::new();
    let mut prompt = |_: &str| Some(String::new());
    let n = runner.run_script(DEMO_SQL, &mut prompt, &mut |e: nsql_run::RunEvent| {
        if let nsql_run::RunEvent::Error { error, line, .. } = e {
            errors.push(format!("line {line}: {}", error.message));
        }
    });
    drop(runner);
    if n > 0 {
        let _ = std::fs::remove_file(path);
        return Err(errors.join(" · "));
    }
    Ok(shown)
}

/// GUI 실행 인자 → (접속 대상, 폼만 채우기). `-c/--connect <대상>` · `--fill <프로필>` · 맨 앞 맨 인자 = 대상.
/// 인자 중 **파일**을 갈라낸다(사용자 09-22): `.nsql-project` = 프로젝트(첫 것) · 존재하는 파일 = 열 파일 ·
/// 나머지(옵션과 그 값 · 프로필 이름 · 접속 문자열)는 그대로 돌려준다. `-c`/`--connect`/`--fill` 다음 값은 파일이어도
/// 접속 대상으로 남긴다(SQLite 파일 경로일 수 있다).
/// 인자 갈라내기 → (프로젝트 파일, 파일들, **폴더**, 나머지). 폴더(`nexa-sql .` · `nexa-sql c:\…\project` · 사용자 09-23) =
/// 파일 모드의 **작업 폴더**: 북마크 등 로컬 상태를 `<폴더>/.nsql/`에 둔다(없으면 `%APPDATA%` 전역). 첫 폴더만 · 절대 경로로.
fn split_file_args(
    args: &[String],
) -> (Option<PathBuf>, Vec<PathBuf>, Option<PathBuf>, Vec<String>) {
    let mut project = None;
    let mut files = Vec::new();
    let mut folder: Option<PathBuf> = None;
    let mut rest = Vec::new();
    let mut keep_next = false;
    for a in args {
        if keep_next {
            rest.push(a.clone());
            keep_next = false;
            continue;
        }
        if matches!(a.as_str(), "-c" | "--connect" | "--fill") {
            keep_next = true;
            rest.push(a.clone());
            continue;
        }
        if a.starts_with('-') {
            rest.push(a.clone());
            continue;
        }
        let p = PathBuf::from(a);
        if p.extension().is_some_and(|e| e == project::EXT) {
            if project.is_none() {
                project = Some(p);
            }
        } else if p.is_file() {
            files.push(p);
        } else if p.is_dir() {
            if folder.is_none() {
                folder = Some(std::path::absolute(&p).unwrap_or(p));
            }
        } else {
            rest.push(a.clone());
        }
    }
    (project, files, folder, rest)
}

/// 시작 때 열 프로젝트 — `(경로, 인자로 받았는가)`. 규칙(사용자 09-22): ① 인자 프로젝트가 있으면 그것 ② 아니면
/// `restore_last`가 켜져 있고 **첫 인스턴스**이고 **파일 인자가 없을 때만** `last` ③ 그 밖 = 파일 모드(None).
fn startup_project_plan(
    arg_project: Option<&Path>,
    has_files: bool,
    first_instance: bool,
    restore_last: bool,
    last: &str,
) -> Option<(PathBuf, bool)> {
    if let Some(p) = arg_project {
        return Some((p.to_path_buf(), true));
    }
    if restore_last && first_instance && !has_files && !last.trim().is_empty() {
        return Some((PathBuf::from(last.trim()), false));
    }
    None
}

/// 인스턴스 잠금 — 설정 폴더의 `instance.lock`을 배타 잠금(`File::try_lock` · 3-OS 표준 라이브러리). 잡히면 첫 인스턴스
/// (파일을 살아 있는 동안 쥔다 · 프로세스가 끝나면 OS가 푼다) · 못 잡으면 이미 다른 인스턴스가 있다. 폴더를 모르면 첫 것으로.
fn instance_lock() -> Option<std::fs::File> {
    let dir = nsql_settings::config_dir()?;
    let _ = std::fs::create_dir_all(&dir);
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("instance.lock"))
        .ok()?;
    match f.try_lock() {
        Ok(()) => Some(f),
        Err(_) => None,
    }
}

fn parse_gui_args(args: &[String]) -> (Option<String>, bool) {
    let mut target: Option<String> = None;
    let mut fill_only = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-c" | "--connect" => {
                target = args.get(i + 1).cloned();
                i += 1;
            }
            "--fill" => {
                target = args.get(i + 1).cloned();
                fill_only = true;
                i += 1;
            }
            a if a.starts_with('-') => {}
            a => {
                if target.is_none() {
                    target = Some(a.to_string());
                }
            }
        }
        i += 1;
    }
    (target, fill_only)
}

#[cfg(test)]
mod arg_tests {
    use super::*;

    #[test]
    fn gui_args_pick_target_and_fill_mode() {
        let a = |v: &[&str]| parse_gui_args(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(a(&[]), (None, false));
        assert_eq!(a(&["Demo"]), (Some("Demo".into()), false));
        assert_eq!(a(&["-c", "Demo"]), (Some("Demo".into()), false));
        assert_eq!(
            a(&["--connect", "sqlite:x.db"]),
            (Some("sqlite:x.db".into()), false)
        );
        assert_eq!(a(&["--fill", "Demo"]), (Some("Demo".into()), true));
        assert_eq!(a(&["--unknown", "Demo"]), (Some("Demo".into()), false));
    }

    /// 파일 인자 분류(09-22): 프로젝트 파일 · 존재하는 파일 · 접속 인자(`-c` 뒤는 파일이어도 접속 대상).
    #[test]
    fn file_args_are_split_from_connect_args() {
        let dir = std::env::temp_dir().join(format!("nsql-args-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("a.sql");
        std::fs::write(&f, "x").unwrap_or(());
        let fs = f.to_string_lossy().into_owned();
        let pj = dir.join("p.nsql-project").to_string_lossy().into_owned();
        let v: Vec<String> = vec![
            fs.clone(),
            "-c".into(),
            fs.clone(),
            pj.clone(),
            "Demo".into(),
            "--x".into(),
        ];
        let (p, files, folder, rest) = split_file_args(&v);
        assert_eq!(p, Some(PathBuf::from(&pj)));
        assert_eq!(files, vec![f]);
        assert_eq!(folder, None, "파일·프로젝트 인자만 = 폴더 없음");
        // 폴더 인자(사용자 09-23 `nexa-sql .`) = 첫 폴더 · 절대 경로 · 나머지 인자에는 안 남는다.
        let (_, _, folder2, rest2) =
            split_file_args(&[dir.to_string_lossy().into_owned(), "Demo".into()]);
        assert_eq!(folder2.as_deref(), Some(dir.as_path()));
        assert_eq!(rest2, vec!["Demo".to_string()]);
        assert_eq!(
            rest,
            vec!["-c".to_string(), fs, "Demo".into(), "--x".into()]
        );
        let (p2, files2, folder3, rest3) = split_file_args(&[]);
        assert!(p2.is_none() && files2.is_empty() && folder3.is_none() && rest3.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 시작 모드 MC/DC(사용자 09-22): 인자 프로젝트 > (복원 켬 · 첫 인스턴스 · 파일 인자 없음 · last 있음) > 파일 모드.
    #[test]
    fn startup_project_plan_rules() {
        let pj = Path::new("x.nsql-project");
        // 인자 프로젝트 = 다른 조건과 무관하게 그것.
        assert_eq!(
            startup_project_plan(Some(pj), true, false, false, ""),
            Some((pj.to_path_buf(), true))
        );
        // 복원 조건 전부 참 = last.
        assert_eq!(
            startup_project_plan(None, false, true, true, "last.nsql-project"),
            Some((PathBuf::from("last.nsql-project"), false))
        );
        // 조건 하나씩 거짓 = 파일 모드.
        assert_eq!(
            startup_project_plan(None, true, true, true, "last.nsql-project"),
            None,
            "파일 인자"
        );
        assert_eq!(
            startup_project_plan(None, false, false, true, "last.nsql-project"),
            None,
            "이후 인스턴스"
        );
        assert_eq!(
            startup_project_plan(None, false, true, false, "last.nsql-project"),
            None,
            "복원 끔(기본)"
        );
        assert_eq!(
            startup_project_plan(None, false, true, true, "  "),
            None,
            "last 없음"
        );
    }

    /// 설정 `editor.whitespace = all`이 편집기 스타일 All로 풀린다(사용자 09-17 "전체로 바꿔도 안 바뀜" 진단).
    #[test]
    fn whitespace_style_follows_setting() {
        let dir = std::env::temp_dir().join(format!("nsql-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Settings::open(dir.join("settings.conf"));
        assert_eq!(
            whitespace_style(&s).mode,
            nexa_ctl::WhitespaceMode::Selection
        );
        s.set("editor.whitespace", "all").expect("set");
        let ws = whitespace_style(&s);
        assert_eq!(ws.mode, nexa_ctl::WhitespaceMode::All);
        assert_eq!((ws.space, ws.tab, ws.eol), ('·', '→', '$'));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
