//! 환경 설정 창(T-39 · 사용자 09-15) — VS Code/DBeaver식: **검색** · 왼쪽 **트리**(그룹 ▸ 카테고리 = `CATEGORY_TREE`) ·
//! 오른쪽 **설정 카드 목록**(스크롤) — 종류별 컨트롤: Bool = 스위치 · Choice/Lang = 콤보 · Int/Text = 입력란(즉시 검증) ·
//! 색(`ui.*_color`) = 입력란 + [선택…](색 설정 창) · 단축키(`key.*`) = 입력란 + [캡처…](단축키 창).
//! 기본값과 다른 카드는 왼쪽 강조 막대 + [초기화]. 값은 바꾸는 즉시 호스트가 저장·반영(`PrefsAction::Changed`).
//! 이 창은 레지스트리 스냅샷(`refresh`)만 가진다 — 설정 파일·적용은 호스트 몫.

use nexa_ctl::controls::{PositionDropdown, Switch};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::raster::RasterCtx;
use nexa_ctl::theme::{FontPrefs, Theme};
use nexa_ctl::tokens::{hover_alpha, FadeSpeed, IntentFade};
use nexa_ctl::HudPos;
use nexa_ctl::{
    Button, Combo, ComboControl, ComboItem, Control, EditCtxAction, InputEvent, Invalidations,
    Key as CtlKey, LabelSide, ScrollBars, TextBox, TreeControl, TreeModel, TreeNode, TreeView,
    Widget,
};
use nexa_gfx::{Font, Surface};
use nsql_i18n::{t, tf, Lang, Msg};
use nsql_settings::{Entry, SettingKind, Settings, CATEGORY_TREE};
use std::num::NonZeroU32;
use std::rc::Rc;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// 창이 호스트에 요청하는 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PrefsAction {
    None,
    Paint,
    /// 값 변경(호스트가 정규화·저장·반영).
    Changed {
        key: String,
        value: String,
    },
    /// 기본값으로.
    Reset(String),
    /// ★ T-39b 범위 탭 "프로젝트"(67 §8-4): 값을 **프로젝트 파일 settings 절**에(호스트가 절 갱신 · 적용 · 자동 저장) · 절에서 제거.
    ProjectChanged {
        key: String,
        value: String,
    },
    ProjectReset(String),
    /// 색 창 열기(어느 색 키를 고르는가).
    OpenColors(String),
    OpenKeys,
    /// ★ 드라이버 관리자 창 열기(DBMS ▸ 드라이버 ▸ 설치된 드라이버 카드의 버튼 · D-350).
    OpenDrivers,
    /// 순서/표시 편집 창 열기(어느 설정 키인가 · 사용자 10-04).
    OpenOrder(String),
    /// 경로 변수 창을 연다(T-172 ②).
    OpenPathVars,
    /// `format.default` 카드의 "설정" 바로가기 — 그 확장(id)의 설정 분류로(사용자 09-30).
    OpenExtSettings(String),
    /// 트리에서 분류를 바꿨다 — 호스트가 미리보기 엔진(확장 분류 = 그 확장)을 다시 정한다(사용자 09-29).
    Category,
    /// 읽기 전용 정보(`INFO_KEYS` — 파일 있음/없음 · 별칭 수)를 다시 계산해 달라 — 이 창이 **다시 활성화될 때**(다른 프로그램에서
    /// `tnsnames.ora`를 고치고 돌아왔을 때). 갱신 버튼을 두지 않는 대신 돌아오는 순간 스스로 맞춘다(사용자 09-21).
    RefreshInfo,
    /// 폴더 고르기 대화상자 열기(어느 설정 키의 경로인가 · 지금 값 = 시작 폴더) — 직접 입력도 그대로 된다(사용자 09-21).
    BrowseFolder {
        key: String,
        current: String,
    },
    /// settings.json으로 편집(호스트가 내보내고 열고 감시한다).
    EditJson,
    /// ★ 설정 내보내기(파일 저장 창 → Portable JSON) · 가져오기(파일 열기 창 → `import_json` 적용)(사용자 10-24).
    ExportSettings,
    ImportSettings,
}

const PAD: f32 = 12.0;
const TREE_W: f32 = 230.0;
/// 스플리터 손잡이 폭(논리 px) — 왼쪽(검색+트리)과 카드 사이 · 드래그로 폭 조절 · hover 시 서서히 진해짐(clip과 같은 부품 `IntentFade`).
const SPLIT_W: f32 = 6.0;
const LEFT_MIN: f32 = 160.0;
const RIGHT_MIN: f32 = 320.0;
const SEARCH_H: f32 = 30.0;
const CTL_H: f32 = 28.0;
const CARD_GAP: f32 = 10.0;

enum CardCtl {
    Bool(Switch),
    Choice(Box<Combo>),
    Text(Box<TextBox>),
    /// 3×3 위치 — 이미지 드롭다운(선택 타일 + ▾ · 팝업 = 그리드 · 사용자 09-19). 값은 긴 이름(`bottom_left`) ↔ 컨트롤 코드(`bl`).
    Pos(Box<PositionDropdown>),
}

struct Card {
    entry: &'static Entry,
    value: String,
    modified: bool,
    /// ★ T-39 잔여(10-30 · 사용자 결정): 기본값과 다른 카드의 왼쪽 강조선을 **페이드**로(09-16 "그리지 않음" 결정을 뒤집음 ·
    ///   초기화 버튼과 같은 뜻이지만 바뀐 순간 짧게 번지는 전이가 어디가 바뀌었는지 알려 준다). `modified`가 바뀔 때 목표만 바꾼다.
    mod_fade: nexa_ctl::tokens::Fade,
    ctl: CardCtl,
    reset: Button,
    /// 색·단축키 보조 버튼(선택…/캡처…).
    aux: Option<Button>,
    /// 마지막 페인트에서 정해진 카드 사각형(히트 테스트).
    /// 종속 조건 불충족으로 잠김(부모 설정을 먼저 바꿔야 한다 · `DEPENDS`).
    locked: bool,
    /// ★ T-186: 종속으로 잠겼을 때의 사유 한 줄("○○ 설정 때문에 잠김" · ○○ = 막은 부모의 라벨) — `apply_deps`가 잠금이 바뀔 때만
    ///   만든다(그리기는 글자만 찍는다 · 매 프레임 `format!` 없음). 향상 모드 강제값 안내가 있는 카드는 그 줄이 먼저다.
    lock_hint: Option<String>,
    /// ★ T-186: 종속 깊이(같은 분류 안의 부모 아래 몇 단 · `nsql_settings::depend_depth`) — 제목을 그만큼 들여 쓴다(검색 결과는 0).
    depth: u8,
    rect: Rect,
    /// 검색 모드에서 카테고리 표시.
    show_cat: bool,
    /// ★ T-39 키맵 그리드(가벼운 판 · 10-30): `key.<명령>` 카드의 명령 그룹 라벨(`파일`·`편집` … · 단축키 창과 같은 그룹 함수) — 제목 앞에 `그룹 › 라벨`.
    group: Option<String>,
    error: Option<String>,
    /// 기본값 글자가 컨트롤 줄에 안 들어가면(긴 URL) 설명 아래 한 줄로(사용자 09-17).
    default_below: bool,
    /// ★ 키 이름 옆 복사 버튼(사용자 09-28 · 글꼴 높이 크기 · 클릭 = 키 복사 → ✓ → 원복 · Shift/Ctrl+클릭 = 보이는 설정 전부 복사).
    copy: crate::copybtn::CopyBtn,
}

/// ★ 카드 그리기 캐시(11-10 T-473 · 설정 키별 · **창 수준**): 설명 줄바꿈(글 폭 · 언어 · 덧말이 같으면 재사용 · `Rc`라 프레임마다
///   복제 없음)과 기본값 글자 폭(배율 · 언어). 종전엔 카드 안에 두어 검색마다 카드가 재생성되며 비워졌다(협업 재측정 11-10: 새
///   검색어의 첫 그리기 20~30 ms 중 75%가 줄바꿈 · 적중 때도 337장 줄 목록 복제 5~8 ms).
struct CardCache {
    text_w: i32,
    lang: nsql_i18n::Lang,
    note: Option<String>,
    lines: Rc<Vec<String>>,
    note_at: usize,
    /// (배율 · 언어 · 폭).
    default_w: Option<(f32, nsql_i18n::Lang, i32)>,
}

/// 스냅샷 한 줄.
/// 입력란을 카드 폭만큼 넓힐 글자 설정 — 읽기 전용 정보(탐지 결과·파생 경로)와 폴더 경로.
fn wide_text(key: &str) -> bool {
    nsql_settings::is_info(key) || matches!(key, "oracle.client_dir" | "oracle.tns_admin")
}

#[derive(Clone)]
struct Snap {
    entry: &'static Entry,
    value: String,
    modified: bool,
}

pub(crate) struct PrefsWin {
    window: Option<Rc<Window>>,
    /// 창 기하 기억(`wingeom::Memo`): 기록 위치·크기(같은 모니터일 때만 씀) · 마지막 닫힌 (위치, 크기).
    memo: crate::wingeom::Memo,
    last: Option<((i32, i32), (f64, f64))>,
    surface: Option<crate::present::Presenter>,
    scale: f32,
    cursor: (i32, i32),
    shift: bool,
    /// 주 조합키(Ctrl · macOS ⌘) — 클립보드 단축키.
    primary: bool,
    search: TextBox,
    /// 검색어 이력(전역 · `prefs.search` · ↑/↓ 되부르기 · Enter = 기록 · 사용자 09-23).
    history: Option<(
        crate::search_history::SharedHistory,
        crate::search_history::Recall,
    )>,
    tree: TreeView,
    /// 숨긴 분류(끈/미설치 확장) · 그로부터 만든 보이는 트리(선택 index의 기준).
    hidden: Vec<Msg>,
    /// ★ 동적 후보(키 → (값, 라벨)) — `Text` 항목을 콤보로(예: `format.default` = 설치된 포맷터 · 사용자 09-29). 호스트가 넣는다.
    dyn_choices: std::collections::HashMap<&'static str, Vec<(String, String)>>,
    /// 읽기 전용 정보 키의 값(`nsql_settings::INFO_KEYS` — 호스트가 채운다 · 저장되지 않는 계산 값 · 카드는 늘 잠긴다).
    info: std::collections::HashMap<String, String>,
    /// ★ 카드 덧말(키 → 한 줄 · 강조색 · 호스트가 상황값을 넣는다 — 예: 활성 탭의 들여쓰기 · 사용자 09-29). `info`의 `#note`와 합친다.
    notes: std::collections::HashMap<String, String>,
    vtree: Vec<(Msg, Vec<Msg>)>,
    /// 동적 분류(확장 이름 · 호스트가 넣는다).
    extra_cats: Vec<Msg>,
    /// ★ 다음 그리기에서 보이게 스크롤할 트리 행(`select_category` · 배치 전에는 뷰포트가 없어 그때 못 한다 · 사용자 10-07).
    reveal_row: Option<usize>,
    /// 트리 라벨을 만든 언어 — 바뀌면(View ▸ 언어 · 설정) 다음 그리기에서 트리·카드를 다시 만든다(사용자 10-06).
    model_lang: nsql_i18n::Lang,
    /// ★ 11-10(사용자 "열면 까만 화면이 먼저"): 창을 **숨긴 채** 만들고 첫 그리기 뒤에 보인다 — 첫 present까지 OS 기본(검정)이
    ///   노출되던 것. `open`에서 거짓 · 첫 `paint` 끝에서 참(헤드리스는 계속 숨김).
    shown: bool,
    /// ★ 카드 그리기 캐시(설정 키별 · T-473 · `CardCache`).
    card_cache: std::collections::HashMap<&'static str, CardCache>,
    /// ★ 검색 판정 문자열 캐시(설정 키별 · T-473 2차): (언어 · 소문자 "키 라벨" · 소문자 "설명 범주") — 글자마다 ≈810개 항목의
    ///   `format!`·`to_lowercase`·번역 호출을 다시 하지 않는다(협업 재측정: rebuild "e" Release 4~7 ms).
    hay_cache: std::collections::HashMap<&'static str, (nsql_i18n::Lang, String, String)>,
    /// ★ 여는 중(11-13 "첫 로딩"): 호스트의 열기 준비(`refresh`)가 카드를 만들고 `open`이 또 만들던 것을 한 번으로 —
    /// [`PrefsWin::begin_open`]이 세우고 `open`이 내린다(창이 없을 때만 뜻이 있다).
    opening: bool,
    /// 호스트의 열기 준비 시간(µs · 창을 만들기 전 = 정보 값·스냅샷·충돌 메모) — `[prefs] open` 계측 줄에 싣는다.
    prep_us: u128,
    /// 정보 값(`set_info`)을 마지막으로 받은 때 — 창이 뜬 직후의 포커스 재읽기를 건너뛰는 데 쓴다.
    info_at: Option<std::time::Instant>,
    /// ★ 11-10 계측(docs/71 측정 먼저 · `prefs.dump`에 `perf …` 줄 · `NSQL_TRACE_FRAMES`면 stderr `[prefs]`): 열기 시작 시각 ·
    ///   창 생성 ms · 첫 그리기 ms · 마지막 `rebuild_cards` µs · 마지막 `paint` µs(그중 설명 줄바꿈 µs) · 그린 카드 수.
    perf: PrefsPerf,
    advanced: Switch,
    /// ★ "변경"(사용자 10-11): 켜면 **기본값에서 바뀐 설정만**(고급 여부·트리 선택과 무관 · 검색어와는 AND) · 창을 열 때마다 꺼짐(점검용 보기 · 비영속).
    changed: Switch,
    /// "변경"을 켠 시점의 바뀐 키 집합 — 켠 동안 카드가 기본값으로 돌아가도 **사라지지 않게**(되돌리기 다음 동작이 끊기지 않게) 고정 · 껐다 켜면 다시 셈.
    changed_keys: Option<std::collections::HashSet<&'static str>>,
    /// ★ T-39b 범위 탭(67 §8-4 · 사용자 10-30 "프로젝트 파일 하나만"): 프로젝트가 열려 있을 때만 보이는 "프로젝트" 스위치 — 켜면 카드 =
    ///   `project_allowed` 키만 · 값 = 프로젝트 절의 값(없으면 실효값) · 강조선 = 절에 있는 키 · 변경/초기화 = `ProjectChanged`/`ProjectReset`.
    project: Switch,
    /// 프로젝트 절의 평키 값(호스트가 넣는다 · `None` = 프로젝트 없음 = 스위치 숨김).
    project_vals: Option<Vec<(String, String)>>,
    /// ★ D-428(10-31): 스위치의 기억된 상태(설정 `ui.prefs_project` · 호스트가 열 때 넣는다 · 토글하면 호스트가 저장).
    project_want: bool,
    /// 카드 덧말 "프로젝트에서 덮어씀: 값"(호스트 덧말 `notes`와 합쳐 그린다 · 범위 스위치와 무관하게 늘).
    project_notes: std::collections::HashMap<String, String>,
    /// 목록 위 안내 한 줄(고급 숨김 수 · 바뀐 설정 없음 · 숨은 키 변경 수).
    note: Option<String>,
    json_btn: Button,
    export_btn: Button,
    import_btn: Button,
    close_btn: Button,
    cards: Vec<Card>,
    /// 카드 영역·스크롤.
    list: Rect,
    /// ★ 포맷 미리보기(사용자 09-29): Format 분류를 볼 때 카드 아래에 기본 포맷터 결과(읽기 전용 SQL 상자 · 호스트가 만들어 줌) ·
    ///   `format.*`/`ext.sqlfmt_kiros33.*`가 바뀌면 호스트가 `set_preview`로 새 글을 넣는다 → 변경점 = 설정 창 한 곳.
    preview: Option<TextBox>,
    preview_title: String,
    /// 미리보기 제목 줄의 복사 버튼(전체 글 · 사용자 09-30) — 카드의 키 복사와 같은 부품.
    preview_copy: crate::copybtn::CopyBtn,
    /// ★ 미리보기 토글(사용자 09-30): B = Basic 설정 적용 · 확장 토글 = 그 확장 적용(**확장 분류를 볼 때만** 보인다 · 글자 = 호스트가
    ///   정한 이니셜 · `None` = 켬) · 둘 다 끔 = 원본 · Basic 분류에서는 B만.
    preview_b: bool,
    preview_k: Option<bool>,
    preview_k_letter: char,
    preview_btn_b: Rect,
    preview_btn_k: Rect,
    preview_btn_hover: (bool, bool),
    preview_rect: Rect,
    preview_on: bool,
    /// 미리보기 상자 안에서 누른 뒤(드래그 선택) — 놓을 때까지 MouseMove/Up은 밖에서도 상자에(사용자 09-29 "밖에서 놓아도 릴리즈").
    preview_drag: bool,
    scroll: i32,
    content_h: i32,
    /// ★ T-278(10-30 · 기동 명령 `prefs.goto:<키>` · 캡처 자동화): 다음 그리기에서 이 키의 카드를 목록 맨 위로 스크롤한다(배치 뒤에만 좌표를 안다).
    pending_focus: Option<&'static str>,
    bars: ScrollBars,
    /// 스냅샷(전체 · 비노출 포함) — `refresh`로 갱신.
    snap: Vec<Snap>,
    /// 지금 선택/검색에서 Advanced가 꺼져 숨긴 고급 설정 수(목록 위 한 줄 안내).
    adv_hidden: usize,
    /// 복사 버튼 ✓ 유지 시간(설정 `ui.copy_feedback_ms`).
    copy_feedback_ms: i64,
    /// 현재 선택(그룹 index, 카테고리 index) · 검색어.
    sel: (usize, Option<usize>),
    last_tree_row: usize,
    query: String,
    /// 왼쪽 열 폭(논리 px) · 드래그 중(시작 x, 시작 폭) · 손잡이 hover 페이드 · 손잡이 사각형.
    left_w: f32,
    split_drag: Option<(i32, f32)>,
    split_fade: IntentFade,
    split_rect: Rect,
}

fn is_color_key(k: &str) -> bool {
    k.ends_with("_color")
}

/// 카드에 [선택…] 버튼을 두는 키 — 색 하나(`*_color`) 또는 색 목록(T-119 · `colors_win::is_color_list_key`). 스와치는 색 하나만.
fn has_pick_button(k: &str) -> bool {
    is_color_key(k) || crate::colors_win::is_color_list_key(k)
}

fn is_key_key(k: &str) -> bool {
    k.starts_with("key.")
}

/// 기본 포맷터 키(값이 확장 id면 "설정" 바로가기 · 사용자 09-30).
fn is_default_formatter_key(k: &str) -> bool {
    k == "format.default"
}

/// 값이 **폴더 경로**인 설정 — 입력란 옆에 "찾아보기…"(폴더 전용 대화상자 · 파일은 보이지 않는다)를 둔다.
/// 별도 편집 창으로 고치는 순서/표시 값(사용자 10-04 · 상태바 항목) — 카드에 [편집…] 버튼.
fn is_order_key(k: &str) -> bool {
    // 툴바의 두 카드(표시 · 배치)도 같은 편집 창으로(사용자 10-04 "보기와 순서를 바꾸는 설정으로 바로") ·
    // 제외 폴더 목록(자유 항목 모드 · 사용자 10-07 "설정에서 추가/삭제").
    k == crate::statusbar::KEY
        || matches!(k, "toolbar.hidden" | "toolbar.layout" | "project.exclude")
}

fn is_folder_key(k: &str) -> bool {
    matches!(k, "oracle.client_dir" | "oracle.tns_admin")
}

/// 경로 변수 창을 여는 카드(T-172 ② · 설정 Project ▸ Path Variables) — 옆에 [경로 변수…].
fn is_pathvars_key(k: &str) -> bool {
    k == "project.ask_path_vars"
}

/// 설치된 드라이버 카드(읽기 전용) — 옆에 [드라이버 관리자…](D-350 · 사용자 10-23).
fn is_drivers_key(k: &str) -> bool {
    k == "driver.info_installed"
}

impl PrefsWin {
    /// 언어 전환 뒤 재라벨(사용자 10-13 "플레이스홀더·버튼·토글 다국어").
    pub(crate) fn relabel(&mut self) {
        if let Some(w) = &self.window {
            crate::winfocus::set_title(w, &format!("Nexa SQL - {}", t(Msg::WinPreferences)));
        }
        self.search.set_placeholder(t(Msg::PhSearchSettings));
        self.advanced.set_label(t(Msg::LblAdvanced));
        self.changed.set_label(t(Msg::LblChangedOnly));
        self.project.set_label(t(Msg::LblPrefsProject));
        self.json_btn.set_label(t(Msg::BtnEditJson));
        self.export_btn.set_label(t(Msg::BtnExportSettings));
        self.import_btn.set_label(t(Msg::BtnImportSettings));
        self.close_btn.set_label(t(Msg::BtnClose));
        for c in &mut self.cards {
            c.reset.set_label(t(Msg::BtnReset));
            if let Some(b) = &mut c.aux {
                let k = c.entry.key;
                b.set_label(if has_pick_button(k) {
                    t(Msg::BtnPick)
                } else if is_key_key(k) {
                    t(Msg::BtnCapture)
                } else if is_folder_key(k) {
                    t(Msg::BtnBrowseFolder)
                } else if is_order_key(k) {
                    t(Msg::BtnEditOrder)
                } else if is_drivers_key(k) {
                    t(Msg::BtnOpenDrivers)
                } else if is_pathvars_key(k) {
                    t(nsql_i18n::area::PathVarsMsg::MnPathVars.into())
                } else {
                    t(Msg::BtnExtSettings)
                });
            }
        }
    }

    /// 보이는 트리(그룹 ▸ 분류) — `CATEGORY_TREE`에서 숨긴 분류(끈/미설치 확장)를 뺀 것.
    /// 트리 = 레지스트리 분류 − 숨긴 분류 − 내부 분류(`INTERNAL_CATEGORIES` · 사용자 10-07) + 확장 그룹 끝에 동적 분류(`extra` ·
    /// 자기 분류가 없는 설치 확장 = 이름 분류 · 사용자 10-07).
    fn visible_tree(hidden: &[Msg], extra: &[Msg]) -> Vec<(Msg, Vec<Msg>)> {
        CATEGORY_TREE
            .iter()
            .map(|(g, cats)| {
                let mut kept: Vec<Msg> = cats
                    .iter()
                    .copied()
                    .filter(|c| {
                        !hidden.contains(c) && !nsql_settings::INTERNAL_CATEGORIES.contains(c)
                    })
                    .collect();
                if *g == Msg::GrpExtensions {
                    kept.extend(extra.iter().copied().filter(|c| !hidden.contains(c)));
                }
                (*g, kept)
            })
            .filter(|(_, cats)| !cats.is_empty())
            .collect()
    }

    fn build_model(tree: &[(Msg, Vec<Msg>)]) -> TreeModel {
        let mut roots: Vec<TreeNode> = Vec::new();
        for (g, cats) in tree {
            let kids: Vec<TreeNode> = cats.iter().map(|c| TreeNode::leaf(t(*c))).collect();
            roots.push(TreeNode::branch(t(*g), kids));
        }
        let mut model = TreeModel::new(roots);
        for gi in 0..tree.len() {
            model.set_expanded(&[gi], true);
        }
        model
    }

    /// ★ T-39 키맵 그리드(10-30): `key.<명령 id>` 설정의 명령 그룹 라벨(`key.preset`처럼 명령이 아닌 키 = None).
    fn key_group(key: &str) -> Option<String> {
        let id = key.strip_prefix("key.")?;
        if !id.contains('.') {
            return None;
        }
        Some(crate::keys_win::group_label(crate::keys_win::group_key(id)))
    }

    /// 카드 덧말(강조색 한 줄 · `None` = 지움) — 바뀌면 다시 그린다.
    pub(crate) fn set_note(&mut self, key: &str, note: Option<String>) {
        let changed = match &note {
            Some(n) => self.notes.get(key) != Some(n),
            None => self.notes.contains_key(key),
        };
        match note {
            Some(n) => {
                self.notes.insert(key.to_string(), n);
            }
            None => {
                self.notes.remove(key);
            }
        }
        if changed {
            self.redraw();
        }
    }

    /// ★ T-39b: 프로젝트 절의 평키 값(호스트 · 프로젝트 열기/닫기/절 변경마다) — `None` = 프로젝트 없음(스위치 숨김·꺼짐). 카드 덧말
    ///   "프로젝트에서 덮어씀"도 여기서 갈아 끼운다(호스트 덧말과 따로 보관 → 들여쓰기 덧말 같은 호스트 덧말을 지우지 않는다).
    pub(crate) fn set_project_scope(&mut self, vals: Option<Vec<(String, String)>>) {
        self.project_notes.clear();
        if let Some(v) = &vals {
            for (k, raw) in v {
                self.project_notes
                    .insert(k.clone(), tf(Msg::PrefsOverriddenByProject, &[raw]));
            }
        }
        // 프로젝트 없음 = 꺼짐 · 있음 = 기억된 상태(D-428).
        self.project.set_on(vals.is_some() && self.project_want);
        self.project_vals = vals;
        if !self.cards.is_empty() {
            self.rebuild_cards();
        }
        self.redraw();
    }

    /// ★ D-428: 기억된 스위치 상태(설정 `ui.prefs_project`) — 열기 전에 호스트가 넣는다 · 프로젝트가 있을 때만 켜진다.
    pub(crate) fn set_project_switch(&mut self, on: bool) {
        self.project_want = on;
        if self.project_vals.is_some() && self.project.is_on() != on {
            self.project.set_on(on);
            if !self.cards.is_empty() {
                self.rebuild_cards();
            }
        }
    }

    /// 범위 스위치 "프로젝트"가 켜져 있고 프로젝트가 있는가.
    fn project_on(&self) -> bool {
        self.project_vals.is_some() && self.project.is_on()
    }

    /// 미리보기 상자(호스트가 SQL 구문 강조가 붙은 읽기 전용 상자를 만들어 준다 · 기동 때 한 번).
    pub(crate) fn set_preview_box(&mut self, mut tb: TextBox) {
        tb.set_read_only(true);
        self.preview = Some(tb);
    }

    /// 미리보기 글 갱신(제목 = 엔진 이름 · 글 = 포맷 결과) — 바뀐 것만 다시 그린다.
    pub(crate) fn set_preview(&mut self, title: String, text: &str, tab_size: u8, spaces: bool) {
        let mut changed = self.preview_title != title;
        self.preview_title = title;
        if let Some(tb) = self.preview.as_mut() {
            // 상자의 탭 폭·공백 모드 = 포맷 설정(`format.indent_width`/`format.indent`) — 탭 들여쓰기가 설정 폭으로 보이게(사용자 09-29).
            tb.set_indent(tab_size, spaces);
            if tb.text() != text {
                // 캐럿 줄·스크롤 유지(사용자 09-29 "옵션 바꿀 때마다 맨 뒤로 가서 불편").
                tb.set_text_keep_view(text);
            }
            changed = true;
        }
        if changed {
            self.redraw();
        }
    }

    /// 지금 보고 있는 분류가 **확장의 분류**이면 그 확장 id(`EXTENSION_CATEGORIES`) — 미리보기 엔진 선택(사용자 09-29
    /// "kiros33 분류를 보고 있으면 그 포맷터로").
    pub(crate) fn selected_extension(&self) -> Option<&'static str> {
        let cat = self
            .vtree
            .get(self.sel.0)
            .and_then(|(_, cats)| self.sel.1.and_then(|ci| cats.get(ci)))
            .copied()?;
        nsql_settings::extension_categories()
            .into_iter()
            .find(|(c, _)| *c == cat)
            .map(|(_, id)| id)
    }

    /// 지금 선택한 분류가 포맷 분류(내장 옵션 · 확장 포맷터)인가 — 미리보기를 보이는 조건.
    fn preview_wanted(&self) -> bool {
        if self.preview.is_none() || !self.query.trim().is_empty() {
            return false;
        }
        let cat = self
            .vtree
            .get(self.sel.0)
            .and_then(|(_, cats)| self.sel.1.and_then(|ci| cats.get(ci)))
            .copied();
        matches!(cat, Some(Msg::CatFormat | Msg::CatExtSqlFormatter))
    }

    /// 동적 후보 갱신(값, 라벨) — 바뀌었으면 카드를 다시 만든다(열려 있을 때 확장을 켜고 끄면 콤보 목록이 따라온다).
    pub(crate) fn set_dyn_choices(&mut self, key: &'static str, items: Vec<(String, String)>) {
        if self.dyn_choices.get(key) == Some(&items) {
            return;
        }
        self.dyn_choices.insert(key, items);
        if !self.cards.is_empty() {
            self.rebuild_cards();
        }
    }

    /// 확장 분류 숨김 갱신(호스트가 확장 켜기/끄기/설치/제거 때) — 트리를 다시 만들고 선택을 보정한다.
    pub(crate) fn set_hidden_categories(&mut self, hidden: Vec<Msg>) {
        if self.hidden == hidden {
            return;
        }
        self.hidden = hidden;
        self.rebuild_tree();
    }

    /// ★ 동적 분류(확장 그룹 끝 · 사용자 10-07 "모든 확장은 설정에 사용 여부") — 바뀌면 트리를 다시 만든다.
    pub(crate) fn set_extra_categories(&mut self, extra: Vec<Msg>) {
        if self.extra_cats == extra {
            return;
        }
        self.extra_cats = extra;
        self.rebuild_tree();
    }

    fn rebuild_tree(&mut self) {
        self.vtree = Self::visible_tree(&self.hidden, &self.extra_cats);
        self.tree = TreeView::new(Self::build_model(&self.vtree));
        if self.sel.0 >= self.vtree.len() {
            self.sel = (0, None);
        } else if let Some(ci) = self.sel.1 {
            if ci >= self.vtree[self.sel.0].1.len() {
                self.sel = (self.sel.0, None);
            }
        }
        if self.window.is_some() {
            self.rebuild_cards();
            self.layout();
            self.redraw();
        }
    }

    pub(crate) fn new() -> Self {
        let vtree = Self::visible_tree(&[], &[]);
        let model = Self::build_model(&vtree);
        PrefsWin {
            hidden: Vec::new(),
            dyn_choices: std::collections::HashMap::new(),
            info: std::collections::HashMap::new(),
            notes: std::collections::HashMap::new(),
            vtree,
            extra_cats: Vec::new(),
            reveal_row: None,
            model_lang: nsql_i18n::current_lang(),
            shown: false,
            card_cache: std::collections::HashMap::new(),
            hay_cache: std::collections::HashMap::new(),
            opening: false,
            prep_us: 0,
            info_at: None,
            perf: PrefsPerf::default(),
            window: None,
            memo: crate::wingeom::Memo::default(),

            last: None,
            surface: None,
            scale: 1.0,
            cursor: (0, 0),
            shift: false,
            primary: false,
            search: TextBox::new(t(Msg::PhSearchSettings)).with_clearable(),
            history: None,
            tree: TreeView::new(model),
            // 라벨은 스위치 **오른쪽**(사용자 09-28).
            advanced: Switch::new(t(Msg::LblAdvanced), false).with_label_side(LabelSide::Right),
            changed: Switch::new(t(Msg::LblChangedOnly), false).with_label_side(LabelSide::Right),
            changed_keys: None,
            project: Switch::new(t(Msg::LblPrefsProject), false).with_label_side(LabelSide::Right),
            project_vals: None,
            project_want: false,
            project_notes: std::collections::HashMap::new(),
            note: None,
            json_btn: Button::new(t(Msg::BtnEditJson)),
            export_btn: Button::new(t(Msg::BtnExportSettings)),
            import_btn: Button::new(t(Msg::BtnImportSettings)),
            close_btn: Button::new(t(Msg::BtnClose)),
            cards: Vec::new(),
            list: Rect::default(),
            preview: None,
            preview_title: String::new(),
            preview_copy: crate::copybtn::CopyBtn::new(),
            preview_b: true,
            preview_k: None,
            preview_k_letter: 'K',
            preview_btn_b: Rect::default(),
            preview_btn_k: Rect::default(),
            preview_btn_hover: (false, false),
            preview_rect: Rect::default(),
            preview_on: false,
            preview_drag: false,
            scroll: 0,
            content_h: 0,
            pending_focus: None,
            bars: ScrollBars::new(),
            snap: Vec::new(),
            adv_hidden: 0,
            copy_feedback_ms: crate::copybtn::DEFAULT_FEEDBACK_MS as i64,
            sel: (0, Some(0)),
            last_tree_row: 1,
            query: String::new(),
            left_w: TREE_W,
            split_drag: None,
            split_fade: IntentFade::with_speed(FadeSpeed::Fast),
            split_rect: Rect::default(),
        }
    }

    /// 검색어 이력 잇기(호스트 · 상자 이름 `prefs.search`).
    pub(crate) fn set_history(&mut self, h: crate::search_history::SharedHistory) {
        self.history = Some((h, crate::search_history::Recall::new("prefs.search")));
    }

    /// 읽기 전용 정보 값(자동 탐지 결과 · 파생 경로) — [`Self::refresh`] 앞에 부른다.
    pub(crate) fn set_info(&mut self, values: Vec<(String, String)>) {
        self.info = values.into_iter().collect();
        self.info_at = Some(std::time::Instant::now());
    }

    /// 정보 값을 방금(`within` 안에) 받았나 — 창이 뜬 직후의 포커스 사건이 같은 파일 시스템 훑기를 또 하지 않게(11-13).
    pub(crate) fn info_fresh(&self, within: std::time::Duration) -> bool {
        self.info_at.is_some_and(|t| t.elapsed() < within)
    }

    /// ★ 열기 준비 시작(호스트 `open_prefs_now` 맨 앞 · 11-13): 창이 아직 없으면 준비 단계의 `refresh`는 스냅샷만 갱신하고
    /// 카드는 `open`이 한 번만 만든다(종전 = 두 번).
    pub(crate) fn begin_open(&mut self) {
        self.opening = self.window.is_none();
    }

    /// 열기 준비에 든 시간(µs) — 계측 줄용.
    pub(crate) fn set_prep_us(&mut self, us: u128) {
        self.prep_us = us;
    }

    /// 레지스트리 스냅샷 갱신(열 때 · 값이 바뀔 때). 카드는 값만 갱신(입력 중인 상자는 건드리지 않음).
    pub(crate) fn refresh(&mut self, s: &Settings) {
        // ★ 실행 속도 향상이 켜져 있으면 강제 대상 카드는 **강제값**을 보여 준다(저장값은 그대로 · 카드는 잠김 · 사용자 09-17
        //   "설정된 값이 아니라 성능 향상 값으로").
        let boost = s.boost_on();
        self.snap = s
            .list()
            .into_iter()
            .map(|(e, v, m)| Snap {
                entry: e,
                value: if nsql_settings::is_info(e.key) {
                    self.info.get(e.key).cloned().unwrap_or_default()
                } else if let Some(shown) = self.info.get(e.key).filter(|_| {
                    // ★ 종속 조건을 못 채워 **잠긴 칸**에 호스트가 보여 줄 값을 줬으면 그것을(사용자 09-21: 자동 탐지 방식일 때
                    //   "클라이언트 폴더"·"TNS_ADMIN" 칸에 **탐지된 경로를 수정 불가로** · 없으면 공백). 저장값은 그대로다 —
                    //   직접 지정으로 바꾸면 저장해 둔 값이 다시 보인다.
                    nsql_settings::locked_by_chain(e.key, &|k| s.get(k).unwrap_or("").to_string())
                }) {
                    shown.clone()
                } else if boost {
                    nsql_settings::perf::boost_value(e.key)
                        .unwrap_or(v)
                        .to_string()
                } else {
                    v.to_string()
                },
                modified: m,
            })
            .collect();
        if let Some(ms) = self
            .snap
            .iter()
            .find(|x| x.entry.key == "ui.copy_feedback_ms")
            .and_then(|x| x.value.trim().parse::<i64>().ok())
        {
            self.copy_feedback_ms = ms;
        }
        if self.cards.is_empty() {
            if !self.opening {
                self.rebuild_cards();
            }
            return;
        }
        let proj = self
            .project_on()
            .then(|| self.project_vals.clone().unwrap_or_default());
        for c in &mut self.cards {
            let Some(sn) = self.snap.iter().find(|x| x.entry.key == c.entry.key) else {
                continue;
            };
            let (sv, sm) = view_of(proj.as_deref(), sn);
            c.modified = sm;
            c.mod_fade.set(sm);
            if c.value != sv {
                c.value = sv.clone();
                c.error = None;
                if is_default_formatter_key(c.entry.key) {
                    let want = c.value != "basic";
                    if want != c.aux.is_some() {
                        c.aux = want.then(|| Button::new(t(Msg::BtnExtSettings)));
                    }
                }
                match &mut c.ctl {
                    CardCtl::Bool(sw) => sw.set_on(sv == "on"),
                    CardCtl::Choice(cb) => cb.select_value(&sv),
                    CardCtl::Pos(pd) => pd.select_value(HudPos::parse(&sv).code()),
                    CardCtl::Text(tb) => {
                        // 입력 중인 칸은 건드리지 않는다 — 단 **읽기 전용(잠긴) 칸**은 포커스가 있어도 갱신한다: 자동 → 직접 지정으로
                        // 바꿀 때 보이던 탐지 경로가 남으면 그것을 고쳐 저장하게 된다(사용자가 넣은 적 없는 값).
                        if !tb.is_focused() || tb.is_read_only() {
                            tb.set_text(&sv);
                            let mut inv = Invalidations::default();
                            tb.select_range(0, 0, &mut inv);
                        }
                    }
                }
            }
        }
        // ★ 값이 바뀌면 잠금도 다시 계산한다(부모 설정이 바뀌었을 수 있다 — 종전에는 카드를 새로 만들 때만 계산해, 방식을
        //   자동 ↔ 직접 지정으로 바꿔도 창을 다시 열기 전에는 잠금이 그대로였다).
        self.apply_deps();
    }

    pub(crate) fn set_error(&mut self, key: &str, e: String) {
        if let Some(c) = self.cards.iter_mut().find(|c| c.entry.key == key) {
            c.error = Some(e);
        }
    }

    /// 지금 선택/검색에 맞는 카드 목록을 만든다.
    fn rebuild_cards(&mut self) {
        let t0 = std::time::Instant::now();
        self.rebuild_cards_in();
        self.perf.rebuild_us = t0.elapsed().as_micros();
        if trace_prefs() {
            eprintln!(
                "[prefs] rebuild_cards query={:?} cards={} us={}",
                self.query,
                self.cards.len(),
                self.perf.rebuild_us
            );
        }
    }

    fn rebuild_cards_in(&mut self) {
        let adv = self.advanced.is_on();
        let changed_on = self.changed_keys.is_some();
        let in_set = |key: &str| self.changed_keys.as_ref().is_some_and(|k| k.contains(key));
        let q = self.query.trim().to_lowercase();
        // ★ 퍼지 검색(사용자 11-10 "edi fin"이 빈 화면): 공백 낱말 AND · 판정은 `query_hit`(한글 자모 비교 09-23 규칙 유지).
        let tokens = crate::palette::query_tokens(&q);
        let mut chosen: Vec<Snap> = Vec::new();
        let mut adv_hidden = 0usize;
        if !q.is_empty() {
            for sn in &self.snap {
                if self.hidden.contains(&sn.entry.cat) || nsql_settings::is_internal(sn.entry.key) {
                    continue;
                }
                let lang = nsql_i18n::current_lang();
                let (short, long) = match self.hay_cache.get(sn.entry.key) {
                    Some((l, sh, lg)) if *l == lang => (sh.as_str(), lg.as_str()),
                    _ => {
                        let sh = format!("{} {}", sn.entry.key, t(sn.entry.label)).to_lowercase();
                        let lg = format!("{} {}", t(sn.entry.desc), t(sn.entry.cat)).to_lowercase();
                        self.hay_cache.insert(sn.entry.key, (lang, sh, lg));
                        let e = &self.hay_cache[sn.entry.key];
                        (e.1.as_str(), e.2.as_str())
                    }
                };
                if query_hit(short, long, &tokens) {
                    match card_pass(
                        changed_on,
                        in_set(sn.entry.key),
                        adv,
                        nsql_settings::is_advanced(sn.entry.key),
                    ) {
                        Pass::Show => chosen.push(sn.clone()),
                        Pass::HiddenAdvanced => adv_hidden += 1,
                        Pass::HiddenUnchanged => {}
                    }
                }
            }
        } else if changed_on {
            // "변경" = 트리 선택과 무관하게 전부(바뀐 것만 · 카테고리 머리글로 묶인다).
            for sn in &self.snap {
                if self.hidden.contains(&sn.entry.cat) || nsql_settings::is_internal(sn.entry.key) {
                    continue;
                }
                if in_set(sn.entry.key) {
                    chosen.push(sn.clone());
                }
            }
        } else {
            let (gi, ci) = self.sel;
            let cats: Vec<Msg> = match self.vtree.get(gi) {
                Some((_, cats)) => match ci {
                    Some(c) => cats.get(c).copied().into_iter().collect(),
                    None => cats.clone(),
                },
                None => Vec::new(),
            };
            for sn in &self.snap {
                if !cats.contains(&sn.entry.cat) {
                    continue;
                }
                if !adv && nsql_settings::is_advanced(sn.entry.key) {
                    adv_hidden += 1;
                    continue;
                }
                chosen.push(sn.clone());
            }
        }
        // ★ 표시 순서 = 그룹 → 카테고리 → 키 접두 묶음 → 등재 순(사용자 09-28 "세션 관련 설정이 흩어지지 않게") — 검색 결과도 같은 순.
        // 순서 열쇠는 항목마다 한 번만 계산(11-13 · 비교 때마다 레지스트리를 찾지 않게).
        chosen.sort_by_cached_key(|s| nsql_settings::display_order(s.entry.key));
        // ★ T-39b 범위 "프로젝트"(67 §8-4): 허용 키만 · 값 = 프로젝트 절의 값(없으면 실효값) · 강조선 = 절에 있는 키.
        let project_on = self.project_on();
        if project_on {
            chosen.retain(|s| nsql_settings::project_allowed(s.entry.key));
            let proj = self.project_vals.as_deref();
            for s in &mut chosen {
                let (v, m) = view_of(proj, s);
                s.value = v;
                s.modified = m;
            }
        }
        self.adv_hidden = adv_hidden;
        // 안내 한 줄: 고급 숨김 수(변경 꺼짐) · 변경 켬 = 없음 안내 / 창에 카드가 없는 숨은 키(내부 분류)의 변경 수.
        self.note = if project_on {
            Some(t(Msg::PrefsProjectScopeNote).into())
        } else if changed_on {
            let hidden_changed = self
                .snap
                .iter()
                .filter(|sn| {
                    sn.modified
                        && (self.hidden.contains(&sn.entry.cat)
                            || nsql_settings::is_internal(sn.entry.key))
                })
                .count();
            if chosen.is_empty() {
                Some(t(Msg::PrefsNoChanged).into())
            } else if hidden_changed > 0 {
                Some(tf(Msg::PrefsHiddenChanged, &[&hidden_changed.to_string()]))
            } else {
                None
            }
        } else if adv_hidden > 0 {
            Some(tf(Msg::PrefsAdvancedHidden, &[&adv_hidden.to_string()]))
        } else if !q.is_empty() && chosen.is_empty() {
            // ★ 0건 안내(사용자 11-10 · 종전 = 빈 화면).
            Some(tf(
                Msg::PrefsNoMatch,
                &[&format!("'{}'", self.query.trim())],
            ))
        } else {
            None
        };
        let show_cat = !q.is_empty() || self.sel.1.is_none() || changed_on;
        let dyn_choices = &self.dyn_choices;
        self.cards = chosen
            .into_iter()
            .map(|sn| {
                let dyn_opts = dyn_choices.get(sn.entry.key);
                let ctl = match sn.entry.kind {
                    // ★ 호스트가 후보를 준 `Text` 항목 = 콤보(값이 후보에 없으면 첫 항목 · 저장값은 그대로).
                    SettingKind::Text if dyn_opts.is_some_and(|o| !o.is_empty()) => {
                        let opts = dyn_opts.expect("dyn");
                        let items: Vec<ComboItem> = opts
                            .iter()
                            .map(|(v, l)| ComboItem::new(v.clone(), l.clone()))
                            .collect();
                        let idx = opts.iter().position(|(v, _)| *v == sn.value).unwrap_or(0);
                        CardCtl::Choice(Box::new(Combo::new(items, idx)))
                    }
                    SettingKind::Bool => CardCtl::Bool(
                        Switch::new("", sn.value == "on").with_label_side(LabelSide::None),
                    ),
                    SettingKind::Choice(opts) => {
                        // ★ 테마 "시스템" = 지금 OS가 고른 쪽을 괄호로(`시스템 (다크)` · 풀다운 메뉴와 같은 표기 · 사용자 10-08) — 언어 콤보의
                        //   `시스템 (한국어)`와 같은 규칙 · 상태는 카드를 만들 때(열 때·값 바뀔 때) 풀다운과 같은 함수로 새로 읽는다.
                        let theme_now = (sn.entry.key == "ui.theme").then(|| {
                            let dark =
                                crate::theme::resolve(nsql_settings::ThemeMode::System, None)
                                    .is_dark;
                            if dark {
                                nsql_settings::ThemeMode::Dark
                            } else {
                                nsql_settings::ThemeMode::Light
                            }
                        });
                        let items: Vec<ComboItem> = opts
                            .iter()
                            .map(|(v, m)| match theme_now {
                                Some(now) if *v == "system" => {
                                    ComboItem::new(*v, format!("{} ({})", t(*m), t(now.label())))
                                }
                                _ => ComboItem::new(*v, t(*m)),
                            })
                            .collect();
                        let idx = opts.iter().position(|(v, _)| *v == sn.value).unwrap_or(0);
                        CardCtl::Choice(Box::new(Combo::new(items, idx)))
                    }
                    SettingKind::Lang => {
                        // 첫 항목 = 시스템(OS 표시 언어를 따름 · 기본값 · 지금 풀린 언어를 괄호로 · 사용자 10-04).
                        let sys = format!(
                            "{} ({})",
                            t(Msg::ValSystem),
                            nsql_i18n::system_lang().endonym()
                        );
                        let items: Vec<ComboItem> =
                            std::iter::once(ComboItem::new(nsql_settings::LANG_SYSTEM, &sys))
                                .chain(
                                    Lang::ALL
                                        .iter()
                                        .map(|l| ComboItem::new(l.code(), l.endonym())),
                                )
                                .collect();
                        let idx = Lang::ALL
                            .iter()
                            .position(|l| l.code() == sn.value)
                            .map_or(0, |i| i + 1);
                        CardCtl::Choice(Box::new(Combo::new(items, idx)))
                    }
                    SettingKind::Position => CardCtl::Pos(Box::new(PositionDropdown::new(
                        HudPos::parse(&sn.value).code(),
                    ))),
                    SettingKind::Int { .. } | SettingKind::Size { .. } | SettingKind::Text => {
                        // 긴 값은 **앞부터** 보이게(캐럿을 0으로 · 사용자 09-17).
                        let mut tb = TextBox::new("").with_text(&sn.value);
                        let mut inv = Invalidations::default();
                        tb.select_range(0, 0, &mut inv);
                        CardCtl::Text(Box::new(tb))
                    }
                };
                let aux = if has_pick_button(sn.entry.key) {
                    Some(Button::new(t(Msg::BtnPick)))
                } else if is_key_key(sn.entry.key) {
                    Some(Button::new(t(Msg::BtnCapture)))
                } else if is_folder_key(sn.entry.key) {
                    Some(Button::new(t(Msg::BtnBrowseFolder)))
                } else if is_order_key(sn.entry.key) {
                    Some(Button::new(t(Msg::BtnEditOrder)))
                } else if is_drivers_key(sn.entry.key) {
                    Some(Button::new(t(Msg::BtnOpenDrivers)))
                } else if is_pathvars_key(sn.entry.key) {
                    Some(Button::new(t(
                        nsql_i18n::area::PathVarsMsg::MnPathVars.into()
                    )))
                } else if is_default_formatter_key(sn.entry.key) && sn.value != "basic" {
                    // 기본 포맷터가 확장이면 그 확장의 설정으로 가는 바로가기(사용자 09-30 · "확장 설정").
                    Some(Button::new(t(Msg::BtnExtSettings)))
                } else {
                    None
                };
                Card {
                    entry: sn.entry,
                    value: sn.value,
                    modified: sn.modified,
                    // 열 때·카드 재생성 때는 깜빡이지 않게 목표 값으로 점프.
                    mod_fade: {
                        let mut f = nexa_ctl::tokens::Fade::hover();
                        f.jump(sn.modified);
                        f
                    },
                    ctl,
                    reset: Button::new(t(Msg::BtnReset)),
                    aux,
                    rect: Rect::default(),
                    show_cat,
                    group: Self::key_group(sn.entry.key),
                    error: None,
                    locked: false,
                    lock_hint: None,
                    depth: if show_cat {
                        0
                    } else {
                        nsql_settings::depend_depth(sn.entry.key).min(4) as u8
                    },
                    default_below: false,
                    copy: crate::copybtn::CopyBtn::new(),
                }
            })
            .collect();
        self.scroll = 0;
        self.content_h = 0;
        self.apply_deps();
    }

    /// 종속 잠금 계산 — 부모 값은 스냅샷(현재 설정)에서.
    fn apply_deps(&mut self) {
        let snap = self.snap.clone();
        let parent_val = |key: &str| -> String {
            snap.iter()
                .find(|s| s.entry.key == key)
                .map(|s| s.value.clone())
                .unwrap_or_default()
        };
        // ★ 실행 속도 향상(`perf.boost` 켬)이 강제하는 키도 잠근다(값은 강제값 · 저장값은 유지 · 09-17).
        let boost = parent_val("perf.boost") == "on";
        for c in &mut self.cards {
            // ★ 연쇄 잠금(docs/110 §4-3): 조상 중 하나라도 조건을 못 채우면 잠김(`refresh`와 같은 함수 하나).
            let by = nsql_settings::locked_by(c.entry.key, &parent_val);
            let boosted = boost && nsql_settings::perf::boost_value(c.entry.key).is_some();
            // 사유 줄: 종속으로 잠긴 카드만(향상 모드 강제값 안내가 있으면 그쪽이 먼저 · 읽기 전용 정보는 사유가 없다).
            let hint = by
                .filter(|_| !boosted && !nsql_settings::is_info(c.entry.key))
                .and_then(nsql_settings::entry)
                .map(|p| tf(nsql_i18n::area::PrefsMsg::LockedBy.into(), &[t(p.label)]));
            if c.lock_hint != hint {
                c.lock_hint = hint;
            }
            c.locked = nsql_settings::locked_by_chain(c.entry.key, &parent_val)
                || boosted
                // 읽기 전용 정보(자동 탐지 결과 · 파생 경로)는 늘 잠근다.
                || nsql_settings::is_info(c.entry.key);
            // ★ 잠금을 **컨트롤에도** 건다(사용자 09-21: 자동 탐지 방식인데 폴더 칸에 글자가 들어갔다 — 잠금이 마우스 사건만
            //   막았고, 포커스와 키·IME·붙여넣기 경로(`focused_textbox`)는 그대로 열려 있었다). 글자 칸 = **읽기 전용**(선택·복사는
            //   되고 편집은 안 된다 · 프로그램적 값 갱신 `set_text`는 그대로) · 그 밖(콤보·스위치·위치) = 포커스를 뺀다.
            match &mut c.ctl {
                CardCtl::Text(tb) => tb.set_read_only(c.locked),
                CardCtl::Choice(cb) if c.locked => cb.set_focused(false),
                CardCtl::Pos(pd) if c.locked => pd.set_focused(false),
                _ => {}
            }
            // ★ 잠긴 카드는 [초기화]도 잠근다(협업 V1 관찰 · 10-13): 잠김 = 이 값은 지금 쓰이지 않는다 → 되돌릴 것도 없다.
            nexa_ctl::controls::Control::set_enabled(&mut c.reset, !c.locked);
        }
    }

    /// 창 핸들(공유) — 이 창 위에 뜨는 대화상자의 주인으로 넘긴다.
    pub(crate) fn window_rc(&self) -> Option<Rc<Window>> {
        self.window.clone()
    }

    pub(crate) fn window(&self) -> Option<&Window> {
        self.window.as_deref()
    }

    pub(crate) fn is(&self, id: WindowId) -> bool {
        self.window.as_ref().is_some_and(|w| w.id() == id)
    }

    pub(crate) fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        if self.window.is_none() {
            return false;
        }
        let mut any = self.bars.tick(now_ms)
            | self.split_fade.tick(now_ms)
            | self.tree.tick(now_ms)
            | self.search.tick(now_ms)
            | self.close_btn.tick(now_ms)
            | self.json_btn.tick(now_ms)
            | self.export_btn.tick(now_ms)
            | self.import_btn.tick(now_ms);
        // 분류 선택이 바뀌어 미리보기 표시 여부가 달라졌으면 배치를 다시.
        if self.preview_on != self.preview_wanted() {
            self.layout();
            any = true;
        }
        if let Some(tb) = self.preview.as_mut() {
            any |= tb.tick(now_ms);
        }
        let now = std::time::Instant::now();
        any |= self.preview_copy.next_tick(now).is_some();
        for c in &mut self.cards {
            any |= c.reset.tick(now_ms);
            any |= c.mod_fade.tick(now_ms);
            any |= c.copy.next_tick(now).is_some();
            if let Some(b) = &mut c.aux {
                any |= b.tick(now_ms);
            }
            match &mut c.ctl {
                CardCtl::Bool(_) => {}
                CardCtl::Choice(cb) => any |= cb.tick_hover(now_ms),
                CardCtl::Pos(_) => {}
                CardCtl::Text(tb) => any |= tb.tick(now_ms),
            }
        }
        any
    }

    pub(crate) fn animating(&self) -> bool {
        self.window.is_some()
            && (self.bars.is_visible()
                || self.split_fade.is_animating()
                || self.search.is_animating()
                || self.close_btn.is_animating()
                || self.json_btn.is_animating()
                || self.export_btn.is_animating()
                || self.import_btn.is_animating()
                || self
                    .preview_copy
                    .next_tick(std::time::Instant::now())
                    .is_some()
                || self.cards.iter().any(|c| {
                    c.reset.is_animating()
                        || c.mod_fade.is_animating()
                        || c.copy.next_tick(std::time::Instant::now()).is_some()
                        || c.aux.as_ref().is_some_and(|b| b.is_animating())
                        || match &c.ctl {
                            CardCtl::Bool(_) => false,
                            CardCtl::Choice(cb) => cb.hover_animating(),
                            CardCtl::Pos(_) => false,
                            CardCtl::Text(tb) => tb.is_animating(),
                        }
                }))
    }

    /// 검색어를 미리 넣는다(기동 명령 `edit.prefs:<검색어>` — 자체 캡처용 · 키 입력 주입 없이 그 설정 카드만 보이게).
    pub(crate) fn preset_query(&mut self, q: &str) {
        self.search.set_text(q);
        let _ = self.search.take_changed();
        self.query = q.to_string();
        // 열린 직후의 "트리 선택이 바뀌었다" 판정이 검색어를 지우지 않게 지금 선택을 기억해 둔다.
        self.last_tree_row = self.tree.selected_row();
        self.rebuild_cards();
    }

    /// ★ T-278(10-30): 설정 키의 카드로 간다(기동 명령 `prefs.goto:<키>`) — 그 분류를 고르고(검색어 비움) 다음 그리기에서 카드를 맨 위로 스크롤.
    pub(crate) fn focus_key(&mut self, key: &'static str, cat: Msg) {
        self.select_category(cat);
        self.pending_focus = Some(key);
        self.redraw();
    }

    /// ★ 분류 하나를 골라 연다(확장 "설정" 버튼 · 사용자 09-30): 그룹을 펼치고 트리 행을 선택 · 검색어는 비운다.
    pub(crate) fn select_category(&mut self, cat: Msg) {
        let Some((gi, ci)) = self
            .vtree
            .iter()
            .enumerate()
            .find_map(|(gi, (_, cats))| cats.iter().position(|c| *c == cat).map(|ci| (gi, ci)))
        else {
            return;
        };
        self.tree.model_mut().set_expanded(&[gi], true);
        let rows = self.tree.model().flatten();
        if let Some(row) = rows
            .iter()
            .position(|r| r.path.first() == Some(&gi) && r.path.get(1) == Some(&ci))
        {
            self.tree.set_selected_row(row);
            self.last_tree_row = row;
            // ★ 선택 행이 트리 뷰포트 밖이면 스크롤(사용자 10-07 "좌측에는 위치가 보이지 않는 상태") — 지금 배치가 있으면 바로 ·
            //   창이 아직 안 열렸으면 다음 그리기에서(`reveal_row`).
            self.tree.reveal_row(row);
            self.reveal_row = Some(row);
        }
        self.sel = (gi, Some(ci));
        self.preview_k = None;
        self.query.clear();
        self.search.set_text("");
        let _ = self.search.take_changed();
        self.rebuild_cards();
        self.layout();
    }

    /// 미리보기 B/K 상태(B = Basic 설정 적용 · K = kiros33 적용 · K의 기본 = 확장 분류를 보고 있는가).
    pub(crate) fn preview_flags(&self) -> (bool, bool) {
        // 확장 토글은 확장 분류를 볼 때만 있다 — Basic 분류에서는 늘 끔(B만 · 사용자 09-30).
        let k = self.selected_extension().is_some() && self.preview_k.unwrap_or(true);
        (self.preview_b, k)
    }

    /// 확장 토글의 글자(호스트가 포맷터 이름에서 정한 이니셜 · B와 겹치지 않음).
    pub(crate) fn set_preview_k_letter(&mut self, c: char) {
        if self.preview_k_letter != c {
            self.preview_k_letter = c;
            self.redraw();
        }
    }

    pub(crate) fn preview_k_letter(&self) -> char {
        self.preview_k_letter
    }

    /// ★ "변경" 보기 켜기/끄기(사용자 10-11): 켜는 순간의 바뀐 키 집합을 고정하고 카드를 다시 만든다(자체 시험 `prefs.filter:changed`도 이 길).
    pub(crate) fn set_changed_only(&mut self, on: bool) {
        self.changed.set_on(on);
        self.changed_keys = on.then(|| {
            self.snap
                .iter()
                .filter(|sn| sn.modified)
                .map(|sn| sn.entry.key)
                .collect()
        });
        self.rebuild_cards();
    }

    /// 자체 시험용(`prefs.dump:<파일>`): 지금 카드의 키 목록(한 줄 하나) + 안내 줄.
    pub(crate) fn dump_text(&self) -> String {
        let mut out: String = self
            .cards
            .iter()
            .map(|c| format!("{}\n", c.entry.key))
            .collect();
        // T-186: 종속으로 잠긴 카드의 사유 줄(있는 카드만 · 키 줄은 종전 그대로라 줄 대조 판정은 불변).
        for c in &self.cards {
            if let Some(h) = &c.lock_hint {
                out.push_str(&format!("lock {} by={h}\n", c.entry.key));
            }
        }
        // T-186: 들여 쓴 카드(깊이 > 0 만 · 키 줄은 그대로).
        for c in self.cards.iter().filter(|c| c.depth > 0) {
            out.push_str(&format!("indent {} {}\n", c.entry.key, c.depth));
        }
        if let Some(n) = &self.note {
            out.push_str(&format!("note={n}\n"));
        }
        // ★ T-278(10-30): `prefs.goto:` 검증용 — 스크롤 위치와 맨 위에 보이는 카드.
        let top_card = self
            .cards
            .iter()
            .filter(|c| c.rect.h > 0)
            .min_by_key(|c| c.rect.y)
            .map_or("-", |c| c.entry.key);
        out.push_str(&format!("scroll={} top_card={top_card}\n", self.scroll));
        out.push_str(&format!(
            "perf create_ms={} first_paint_ms={} rebuild_us={} paint_us={} wrap_us={} painted={}\n",
            self.perf.create_ms,
            self.perf.first_paint_ms,
            self.perf.rebuild_us,
            self.perf.paint_us,
            self.perf.wrap_us,
            self.perf.painted
        ));
        out.push_str(&format!(
            "changed_only={} advanced={} cards={}\n",
            self.changed.is_on(),
            self.advanced.is_on(),
            self.cards.len()
        ));
        // ★ T-39b 범위 스위치(`-` = 프로젝트 없음 · 숨김).
        out.push_str(&format!(
            "project={}\n",
            match self.project_vals {
                None => "-",
                Some(_) if self.project.is_on() => "on",
                Some(_) => "off",
            }
        ));
        out
    }

    /// "고급" 스위치 상태(설정 `ui.prefs_advanced`) — 열기 전에 호스트가 넣는다 · 바뀌면 카드를 다시 만든다.
    pub(crate) fn set_advanced(&mut self, on: bool) {
        if self.advanced.is_on() != on {
            self.advanced.set_on(on);
            if !self.cards.is_empty() {
                self.rebuild_cards();
            }
        }
    }

    pub(crate) fn open(
        &mut self,
        el: &ActiveEventLoop,
        theme: Option<winit::window::Theme>,
        over: Option<(i32, i32, u32, u32)>,
        owner: Option<&Window>,
    ) {
        self.opening = false;
        if let Some(w) = &self.window {
            crate::winfocus::focus(w);
            return;
        }
        // "변경" 보기는 열 때마다 꺼짐(비영속).
        self.changed.set_on(false);
        self.changed_keys = None;
        // 창 규칙(사용자 09-17): 같은 모니터면 기록 위치·크기 · 아니면 기본 크기로 메인 창 가운데.
        let same = self.memo.on_same_monitor(owner);
        let (lw, lh) = same.and_then(|(_, s)| s).unwrap_or((920.0, 640.0));
        self.perf = PrefsPerf {
            open_at: Some(std::time::Instant::now()),
            ..PrefsPerf::default()
        };
        self.shown = false;
        // ★ 숨긴 채 만든다(11-10 "까만 화면") — 첫 `paint`가 present한 뒤 `set_visible(true)`(주 창과 같은 규칙 · event_loop 27/91행).
        let mut attrs = Window::default_attributes()
            .with_title(format!("Nexa SQL - {}", t(Msg::WinPreferences)))
            .with_theme(theme)
            .with_resizable(true)
            .with_visible(false)
            .with_inner_size(winit::dpi::LogicalSize::new(lw, lh));
        if let Some(((x, y), _)) = same {
            attrs = attrs.with_position(crate::wingeom::logical(x, y));
        } else if let Some((x, y, w, h)) = over {
            let cx = x + (w as i32 - lw as i32) / 2;
            let cy = y + (h as i32 - lh as i32) / 2;
            attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(cx.max(0), cy.max(0)));
        }
        let attrs = crate::winfocus::owned_by(crate::icon::with_icon(attrs), owner);
        let Ok(win) = el.create_window(crate::winfocus::attrs_headless(attrs)) else {
            return;
        };
        self.perf.create_ms = self.perf.open_at.map_or(0, |t| t.elapsed().as_millis());
        // 기억한 위치는 프레임 기준으로 다시 놓는다(macOS 제목 표시줄 드리프트 방지 · wingeom::place_outer).
        if let Some(((x, y), _)) = same {
            crate::wingeom::place_outer(&win, Some((x, y)));
        }
        let win = Rc::new(win);
        self.scale = win.scale_factor() as f32;
        self.surface = crate::present::Presenter::new(win.clone()).ok();
        // ★ IME 허용 — 이 창에도 한글 입력란(검색·값)이 있다. winit 창은 기본으로 IME가 붙지 않아(Windows) 한글 조합이
        //   안 됐다(사용자 09-19 "설정 검색에 한글 입력이 안 된다" · 접속 창·파일 창은 이미 켜 둔 것과 같은 규칙).
        // 앱 조합 모드(T-139)면 IME를 붙이지 않는다 — raw 자모를 받아 상자가 직접 조합한다.
        win.set_ime_allowed(crate::input::system_ime());
        self.window = Some(win);
        self.rebuild_cards();
        self.layout();
        self.redraw();
    }

    pub(crate) fn close(&mut self) {
        if let Some(w) = &self.window {
            if let Some(p) = crate::wingeom::outer_pos(w) {
                self.last = Some((p, crate::wingeom::logical_size(w)));
            }
        }
        self.surface = None;
        self.window = None;
        self.cards.clear();
    }

    /// 기억된 기하(설정 `window.<name>_pos`/`_size`) — 열 때 같은 모니터면 그대로 쓴다.
    pub(crate) fn set_memo(&mut self, m: crate::wingeom::Memo) {
        self.memo = m;
    }

    /// 마지막으로 닫힌 (위치, 크기)(1회성 · 호스트가 설정에 저장).
    pub(crate) fn take_last(&mut self) -> Option<((i32, i32), (f64, f64))> {
        self.last.take()
    }

    fn s(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn layout(&mut self) {
        let Some(win) = &self.window else { return };
        let size = win.inner_size();
        let (w, h) = (size.width as i32, size.height as i32);
        let s = self.scale;
        let pad = self.s(PAD);
        let mut inv = Invalidations::default();
        let bottom_h = self.s(CTL_H);
        let by = h - pad - bottom_h;
        // 세로 우선 분할(사용자 09-15): 왼쪽 열 = 검색(위) + 트리(아래) · 스플리터 · 오른쪽 = 카드(맨 위부터).
        let max_left = ((w - pad * 2 - self.s(SPLIT_W)) as f32 / s - RIGHT_MIN).max(LEFT_MIN);
        self.left_w = self.left_w.clamp(LEFT_MIN, max_left.max(LEFT_MIN));
        let lw = self.s(self.left_w);
        let top = pad;
        self.search.set_scale(s);
        self.search
            .set_bounds(Rect::new(pad, top, lw, self.s(SEARCH_H)), &mut inv);
        let tree_top = top + self.s(SEARCH_H) + self.s(8.0);
        self.tree.set_scale(s);
        self.tree
            .set_bounds(Rect::new(pad, tree_top, lw, by - pad - tree_top), &mut inv);
        self.split_rect = Rect::new(pad + lw, top, self.s(SPLIT_W), by - pad - top);
        let lx = self.split_rect.right() + pad / 2;
        self.list = Rect::new(lx, top, w - lx - pad, by - pad - top);
        // ★ 포맷 분류 = 카드(위 55 %) + 미리보기(아래 · 제목 한 줄 + 읽기 전용 SQL 상자).
        self.preview_on = self.preview_wanted();
        if self.preview_on {
            let total = self.list.h;
            let cards_h = (total as f32 * 0.55).round() as i32;
            // 제목 줄 = 버튼(18) + 위 2px + 아래 4px 여백 — B/K·복사 버튼 아래가 상자에 붙지 않게(사용자 09-30 "2px 더").
            let head_h = (self.s(18.0) + self.s(6.0)).max(self.s(22.0));
            self.list.h = cards_h;
            let py = top + cards_h + self.s(6.0);
            self.preview_rect = Rect::new(lx, py, self.list.w, (by - pad - py).max(0));
            let bs = self.s(18.0);
            let by = self.preview_rect.y + self.s(2.0);
            let cx = self.preview_rect.right() - bs - self.s(4.0);
            self.preview_copy.set_rect(Rect::new(cx, by, bs, bs));
            // B/K 토글 = 복사 버튼 왼쪽(K · B 순 · 사용자 09-30).
            // 확장 토글은 확장 분류를 볼 때만 · Basic 분류는 B 하나가 복사 버튼 바로 왼쪽(사용자 09-30).
            if self.selected_extension().is_some() {
                self.preview_btn_k = Rect::new(cx - self.s(6.0) - bs, by, bs, bs);
                self.preview_btn_b = Rect::new(self.preview_btn_k.x - self.s(4.0) - bs, by, bs, bs);
            } else {
                self.preview_btn_k = Rect::default();
                self.preview_btn_b = Rect::new(cx - self.s(6.0) - bs, by, bs, bs);
            }
            if let Some(tb) = self.preview.as_mut() {
                tb.set_scale(s);
                tb.set_bounds(
                    Rect::new(
                        self.preview_rect.x,
                        self.preview_rect.y + head_h,
                        self.preview_rect.w,
                        (self.preview_rect.h - head_h).max(0),
                    ),
                    &mut inv,
                );
            }
        } else {
            self.preview_rect = Rect::default();
            self.preview_copy.set_rect(Rect::default());
            self.preview_btn_b = Rect::default();
            self.preview_btn_k = Rect::default();
        }
        // 아래 줄: 고급 · 변경 스위치(자리·높이만 — 폭과 x는 그리기에서 라벨 폭으로 다시 정한다) · 닫기
        self.advanced.set_scale(s);
        self.advanced
            .set_bounds(Rect::new(pad, by, self.s(160.0), bottom_h), &mut inv);
        self.changed.set_scale(s);
        self.changed.set_bounds(
            Rect::new(
                pad + self.s(160.0) + self.s(8.0),
                by,
                self.s(120.0),
                bottom_h,
            ),
            &mut inv,
        );
        self.project.set_scale(s);
        self.project.set_bounds(
            Rect::new(
                pad + self.s(160.0) + self.s(8.0) + self.s(120.0) + self.s(8.0),
                by,
                self.s(120.0),
                bottom_h,
            ),
            &mut inv,
        );
        // 오른쪽부터 [닫기] [JSON 편집] [가져오기…] [내보내기…](10-24 · 같은 폭 96 · 틈 8).
        let bw = self.s(96.0);
        let gap = self.s(8.0);
        self.json_btn.set_scale(s);
        self.json_btn.set_bounds(
            Rect::new(w - pad - bw * 2 - gap, by, bw, bottom_h),
            &mut inv,
        );
        self.import_btn.set_scale(s);
        self.import_btn.set_bounds(
            Rect::new(w - pad - bw * 3 - gap * 2, by, bw, bottom_h),
            &mut inv,
        );
        self.export_btn.set_scale(s);
        self.export_btn.set_bounds(
            Rect::new(w - pad - bw * 4 - gap * 3, by, bw, bottom_h),
            &mut inv,
        );
        self.close_btn.set_scale(s);
        self.close_btn.set_bounds(
            Rect::new(w - pad - self.s(96.0), by, self.s(96.0), bottom_h),
            &mut inv,
        );
        self.clamp_scroll();
    }

    fn clamp_scroll(&mut self) {
        let max = (self.content_h - self.list.h).max(0);
        self.scroll = self.scroll.clamp(0, max);
    }

    fn to_input(&self, ev: &WindowEvent) -> Option<InputEvent> {
        let (x, y) = self.cursor;
        let key = |k: CtlKey| InputEvent::Key {
            key: k,
            shift: self.shift,
            primary: false,
        };
        Some(match ev {
            WindowEvent::CursorMoved { position, .. } => InputEvent::MouseMove {
                x: position.x as i32,
                y: position.y as i32,
            },
            WindowEvent::MouseInput { state, button, .. } => match (state, button) {
                (ElementState::Pressed, MouseButton::Left) => InputEvent::MouseDown {
                    x,
                    y,
                    shift: self.shift,
                    primary: false,
                },
                (ElementState::Released, MouseButton::Left) => InputEvent::MouseUp { x, y },
                (ElementState::Pressed, MouseButton::Right) => InputEvent::RightDown { x, y },
                _ => return None,
            },
            WindowEvent::MouseWheel { delta, .. } => crate::input::wheel_event(delta, self.shift),
            WindowEvent::KeyboardInput { event: kev, .. } if kev.state == ElementState::Pressed => {
                match kev.logical_key.as_ref() {
                    Key::Named(NamedKey::Enter) => key(CtlKey::Enter),
                    Key::Named(NamedKey::ArrowLeft) => key(CtlKey::Left),
                    Key::Named(NamedKey::ArrowRight) => key(CtlKey::Right),
                    Key::Named(NamedKey::ArrowUp) => key(CtlKey::Up),
                    Key::Named(NamedKey::ArrowDown) => key(CtlKey::Down),
                    Key::Named(NamedKey::Home) => key(CtlKey::Home),
                    Key::Named(NamedKey::End) => key(CtlKey::End),
                    Key::Named(NamedKey::Delete) => key(CtlKey::Delete),
                    Key::Named(NamedKey::Backspace) => InputEvent::Char {
                        c: '\u{8}',
                        now_ms: 0,
                    },
                    Key::Named(NamedKey::Space) => InputEvent::Char { c: ' ', now_ms: 0 },
                    Key::Character(t) => {
                        // 조합키가 눌린 글자는 타이핑이 아니다(단축키 · 위에서 처리).
                        if self.primary {
                            return None;
                        }
                        let c = t.chars().next()?;
                        if c.is_control() {
                            return None;
                        }
                        InputEvent::Char { c, now_ms: 0 }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    /// 포커스 텍스트박스(IME).
    fn focused_textbox(&mut self) -> Option<&mut TextBox> {
        if self.search.is_focused() {
            return Some(&mut self.search);
        }
        if self.preview_on {
            if let Some(tb) = self.preview.as_mut() {
                if tb.is_focused() {
                    return Some(tb);
                }
            }
        }
        for c in &mut self.cards {
            if let CardCtl::Text(tb) = &mut c.ctl {
                if tb.is_focused() {
                    return Some(&mut **tb);
                }
            }
        }
        None
    }

    fn any_combo_open(&self) -> bool {
        self.cards.iter().any(|c| match &c.ctl {
            CardCtl::Choice(cb) => cb.is_open(),
            CardCtl::Pos(pd) => pd.is_open(),
            _ => false,
        })
    }

    pub(crate) fn handle(&mut self, ev: &WindowEvent) -> PrefsAction {
        match ev {
            WindowEvent::CloseRequested => {
                self.close();
                return PrefsAction::None;
            }
            WindowEvent::Resized(_) => {
                self.layout();
                self.redraw();
                return PrefsAction::None;
            }
            WindowEvent::Focused(true) => return PrefsAction::RefreshInfo,
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
                self.layout();
                self.redraw();
                return PrefsAction::None;
            }
            WindowEvent::ModifiersChanged(m) => {
                self.shift = m.state().shift_key();
                self.primary = if cfg!(target_os = "macos") {
                    m.state().super_key()
                } else {
                    m.state().control_key()
                };
                return PrefsAction::None;
            }
            // ★ 클립보드·되돌리기(Ctrl/⌘ + C/X/V/A/Z/Y) — 포커스 텍스트박스(검색 · 카드 입력란). 종전엔 Ctrl+V가 글자
            //   `v`로 들어갔다(사용자 09-16 "폰트명에 붙여넣기가 되지 않음"). 접속 창의 `clip`과 같은 OS 클립보드 모듈.
            WindowEvent::KeyboardInput { event: kev, .. }
                if kev.state == ElementState::Pressed
                    && self.primary
                    && matches!(kev.logical_key.as_ref(), Key::Character(_)) =>
            {
                // IME 한글(⌘+자모)에도 물리 키로 맞춘다(09-27).
                let c = crate::input::shortcut_letter(kev)
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                let mut inv = Invalidations::default();
                match c.as_str() {
                    "c" => return self.clip(EditCtxAction::Copy),
                    "x" => return self.clip(EditCtxAction::Cut),
                    "v" => return self.clip(EditCtxAction::Paste),
                    "a" => {
                        if let Some(tb) = self.focused_textbox() {
                            tb.on_event(&InputEvent::SelectAll, &mut inv);
                        }
                        self.redraw();
                        return PrefsAction::None;
                    }
                    "z" if !self.shift => {
                        if let Some(tb) = self.focused_textbox() {
                            tb.on_event(&InputEvent::Undo, &mut inv);
                        }
                        return self.after_edit();
                    }
                    "z" | "y" => {
                        if let Some(tb) = self.focused_textbox() {
                            tb.on_event(&InputEvent::Redo, &mut inv);
                        }
                        return self.after_edit();
                    }
                    _ => return PrefsAction::None,
                }
            }
            WindowEvent::Ime(ime) => {
                let mut inv = Invalidations::default();
                if let Some(tb) = self.focused_textbox() {
                    match ime {
                        winit::event::Ime::Preedit(t, _) => tb.set_preedit(t, &mut inv),
                        winit::event::Ime::Commit(t) => {
                            tb.set_preedit("", &mut inv);
                            for c in t.chars().filter(|c| !c.is_control()) {
                                tb.on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
                            }
                        }
                        _ => {}
                    }
                    self.redraw();
                }
                // ★ 검색 상자는 IME 경로에서도 **바로** 거른다 — 조합 중 글자까지 포함(`display_text`)해 한 글자씩 반응.
                //   종전엔 `take_changed` 수거가 일반 사건 경로에만 있어 한글을 쳐도 다음 키/클릭 때에야 목록이 바뀌었다(사용자 09-19).
                let _ = self.search.take_changed();
                if self.search.is_focused() {
                    let q = self.search.display_text();
                    if q != self.query {
                        self.query = q;
                        self.rebuild_cards();
                        self.redraw();
                    }
                }
                return self.after_edit();
            }
            WindowEvent::KeyboardInput { event: kev, .. }
                if kev.state == ElementState::Pressed
                    && matches!(kev.logical_key.as_ref(), Key::Named(NamedKey::Escape)) =>
            {
                if self.any_combo_open() {
                    // 콤보가 열려 있으면 Esc는 콤보가 받는다.
                } else {
                    self.close();
                    return PrefsAction::None;
                }
            }
            WindowEvent::RedrawRequested => return PrefsAction::Paint,
            _ => {}
        }
        if let WindowEvent::CursorMoved { position, .. } = ev {
            self.cursor = (position.x as i32, position.y as i32);
        }
        let Some(ie) = self.to_input(ev) else {
            return PrefsAction::None;
        };
        let mut inv = Invalidations::default();
        // 우클릭 직전 — 편집 메뉴의 "붙여넣기" 활성 여부(접속 창과 같은 규약).
        if matches!(ie, InputEvent::RightDown { .. }) {
            let has = crate::clipboard::read_text().is_some_and(|s| !s.is_empty());
            for c in &mut self.cards {
                if let CardCtl::Text(tb) = &mut c.ctl {
                    tb.set_clipboard_has_text(has);
                }
            }
            self.search.set_clipboard_has_text(has);
        }
        // ★ 열린 편집 메뉴 = 모달 · 바깥 좌/우클릭은 닫고 그 클릭을 그대로 진행(팝업 UX 규칙 · 사용자 09-16 "우클릭 메뉴도").
        let outside_click = matches!(
            ie,
            InputEvent::MouseDown { .. } | InputEvent::RightDown { .. }
        );
        if let Some(tb) = self.popup_textbox() {
            tb.on_event(&ie, &mut inv);
            let act = tb.take_edit_ctx();
            let still_open = tb.popup_open();
            if let Some(act) = act {
                return self.clip(act);
            }
            if still_open || !outside_click {
                self.redraw();
                return PrefsAction::None;
            }
        }
        // 스플리터: hover = 서서히 진해짐(IntentFade · 마지막 위치만) · 드래그 = 왼쪽 열 폭.
        match ie {
            InputEvent::MouseMove { x, y } => {
                if let Some((x0, w0)) = self.split_drag {
                    self.left_w = w0 + (x - x0) as f32 / self.scale;
                    self.layout();
                    self.redraw();
                    return PrefsAction::None;
                }
                let over = self.split_rect.contains(Point { x, y }) && !self.any_combo_open();
                self.split_fade.set(over.then_some(0));
                if let Some(w) = &self.window {
                    w.set_cursor(if over {
                        winit::window::CursorIcon::ColResize
                    } else {
                        winit::window::CursorIcon::Default
                    });
                }
            }
            InputEvent::MouseDown { x, y, .. }
                if self.split_rect.contains(Point { x, y }) && !self.any_combo_open() =>
            {
                self.split_drag = Some((x, self.left_w));
                self.split_fade.jump(Some(0));
                return PrefsAction::None;
            }
            InputEvent::MouseUp { .. } if self.split_drag.is_some() => {
                self.split_drag = None;
                self.redraw();
                return PrefsAction::None;
            }
            _ => {}
        }
        // 열린 콤보 = 모달(바깥 클릭은 닫고 통과 — 콤보 자체가 처리). ★ 콤보 **머리**(확장 버튼) 재클릭은 접기만 —
        //   통과시키면 같은 클릭이 다시 열었다(사용자 09-16).
        if self.any_combo_open() {
            let mut on_head = false;
            for c in &mut self.cards {
                match &mut c.ctl {
                    CardCtl::Choice(cb) if cb.is_open() => {
                        if let InputEvent::MouseDown { x, y, .. } = ie {
                            on_head |= cb.bounds().contains(Point { x, y });
                        }
                        cb.on_event(&ie, &mut inv);
                    }
                    CardCtl::Pos(pd) if pd.is_open() => {
                        if let InputEvent::MouseDown { x, y, .. } = ie {
                            on_head |= pd.bounds().contains(Point { x, y });
                        }
                        pd.on_event(&ie, &mut inv);
                    }
                    _ => {}
                }
            }
            let a = self.collect_changes();
            self.redraw();
            // ★ 항목을 골라 콤보가 닫힌 클릭은 여기서 끝(변경 보고를 들고 돌아간다). 종전엔 "바깥 클릭 통과" 규칙에
            //   걸려 같은 클릭이 일반 경로로 이어지며 방금 수거한 `Changed`를 버렸다 → 콤보 설정(공백 표시·성능 모드…)이
            //   화면엔 바뀐 듯 보여도 저장되지 않았다(사용자 09-17 "전체로 바꿔도 다시 선택 영역").
            if !matches!(a, PrefsAction::None)
                || !matches!(ie, InputEvent::MouseDown { .. })
                || self.any_combo_open()
                || on_head
            {
                return a;
            }
        }
        let p = Point {
            x: self.cursor.0,
            y: self.cursor.1,
        };
        let is_mouse = matches!(
            ie,
            InputEvent::MouseDown { .. }
                | InputEvent::MouseUp { .. }
                | InputEvent::MouseMove { .. }
        );
        // 포커스 규칙: MouseDown마다 누른 곳 하나만.
        if let InputEvent::MouseDown { .. } = ie {
            let in_search = self.search.bounds().contains(p);
            self.search.set_focused(in_search);
            self.tree.set_focused(self.tree.bounds().contains(p));
            self.close_btn
                .set_focused(self.close_btn.bounds().contains(p));
            self.json_btn
                .set_focused(self.json_btn.bounds().contains(p));
            for c in &mut self.cards {
                // 잠긴 콤보·위치 상자는 포커스도 받지 않는다(키로 값이 바뀐다) · 잠긴 글자 칸은 읽기 전용이라 포커스는 받는다(선택·복사).
                let open = !c.locked;
                match &mut c.ctl {
                    CardCtl::Text(tb) => tb.set_focused(tb.bounds().contains(p)),
                    CardCtl::Choice(cb) => cb.set_focused(open && cb.bounds().contains(p)),
                    CardCtl::Pos(pd) => pd.set_focused(open && pd.bounds().contains(p)),
                    CardCtl::Bool(sw) => sw.set_focused(false),
                }
                c.reset.set_focused(c.reset.bounds().contains(p));
                if let Some(b) = &mut c.aux {
                    b.set_focused(b.bounds().contains(p));
                }
            }
        }
        // ★ 미리보기 B/K 토글(사용자 09-30): 누르면 뒤집고 호스트가 미리보기를 다시 만든다.
        if self.preview_on && matches!(ie, InputEvent::MouseDown { .. }) {
            if self.preview_btn_b.contains(p) {
                self.preview_b = !self.preview_b;
                self.redraw();
                return PrefsAction::Category;
            }
            if self.preview_btn_k.contains(p) {
                let cur = self.preview_k.unwrap_or(true);
                self.preview_k = Some(!cur);
                self.redraw();
                return PrefsAction::Category;
            }
        }
        // ★ 미리보기 복사 버튼(사용자 09-30): 전체 글을 클립보드로 · 카드 키 복사와 같은 되먹임(눌림 → ✓ → 복귀).
        if self.preview_on && matches!(ie, InputEvent::MouseDown { .. }) && self.preview_copy.hit(p)
        {
            if let Some(text) = self.preview.as_ref().map(|tb| tb.text()) {
                if crate::clipboard::write_text(&text) {
                    let ms = self.copy_feedback_ms;
                    self.preview_copy.set_feedback_ms(ms);
                    self.preview_copy.press(std::time::Instant::now());
                }
            }
            self.redraw();
            return PrefsAction::None;
        }
        // ★ 포맷 미리보기 상자(읽기 전용 · 선택·복사·스크롤 · 우클릭 = 편집 메뉴(복사·전체 선택)). 안에서 누른 드래그는
        //   **밖에서 놓아도** 상자가 받아 끝난다.
        let is_wheel = matches!(ie, InputEvent::Wheel { .. } | InputEvent::HWheel { .. });
        let is_right = matches!(ie, InputEvent::RightDown { .. });
        let captured = self.preview_drag
            && matches!(
                ie,
                InputEvent::MouseMove { .. } | InputEvent::MouseUp { .. }
            );
        if self.preview_on
            && (captured || ((is_mouse || is_wheel || is_right) && self.preview_rect.contains(p)))
        {
            if let Some(tb) = self.preview.as_mut() {
                match ie {
                    InputEvent::MouseDown { .. } => {
                        self.preview_drag = true;
                        tb.set_focused(true);
                    }
                    InputEvent::MouseUp { .. } => self.preview_drag = false,
                    _ => {}
                }
                tb.on_event(&ie, &mut inv);
                self.redraw();
                return PrefsAction::Paint;
            }
        }
        // 카드 영역 스크롤(휠 · 바)
        if self.list.contains(p) || (!is_mouse && !is_wheel) {
            let (_, ny, consumed) = self.bars.on_event(
                &ie,
                self.list,
                self.list.w,
                self.content_h.max(self.list.h),
                0,
                self.scroll,
                self.scale,
            );
            if ny != self.scroll {
                self.scroll = ny;
                self.clamp_scroll();
            }
            if consumed || is_wheel {
                self.redraw();
                return PrefsAction::None;
            }
        }
        // 검색·트리·하단
        // ★ 마우스 사건은 커서 아래 컨트롤에만(CLAUDE.md §3 라우팅 규칙) · 키는 포커스 컨트롤에만.
        let route = |r: Rect, focused: bool| -> bool {
            if is_mouse || is_wheel {
                r.contains(p)
            } else {
                focused
            }
        };
        if route(self.search.bounds(), self.search.is_focused()) {
            // 검색어 이력(드롭다운/Flat)이 먼저 → 그 글로 다시 거른다 · 끝에서 ↓/Tab = 분류 트리로 포커스(사용자 09-23).
            if let Some((h, r)) = &mut self.history {
                if self.search.is_focused() || r.is_open() {
                    match r.on_event(&ie, &mut self.search, h, &mut inv) {
                        crate::search_history::RecallEvent::Consumed => {
                            self.redraw();
                            return PrefsAction::None;
                        }
                        crate::search_history::RecallEvent::Changed => {
                            let _ = self.search.take_changed();
                            self.query = self.search.text();
                            self.rebuild_cards();
                            self.redraw();
                            return PrefsAction::None;
                        }
                        crate::search_history::RecallEvent::LeaveDown => {
                            self.search.set_focused(false);
                            self.tree.set_focused(true);
                            self.redraw();
                            return PrefsAction::None;
                        }
                        crate::search_history::RecallEvent::Pass => {}
                    }
                }
            }
            self.search.on_event(&ie, &mut inv);
            if is_mouse
                && matches!(ie, InputEvent::MouseDown { .. })
                && self.search.bounds().contains(p)
            {
                if let Some((h, r)) = &mut self.history {
                    r.on_click(
                        &self.search,
                        h,
                        Rect::new(0, 0, i32::MAX / 2, i32::MAX / 4),
                        self.scale,
                    );
                }
            }
            if self.search.take_committed().is_some() {
                if let Some((h, r)) = &mut self.history {
                    r.commit(&self.search, h);
                }
            }
        }
        if route(self.tree.bounds(), self.tree.is_focused()) {
            self.tree.on_event(&ie, &mut inv);
        }
        if route(self.advanced.bounds(), false) {
            self.advanced.on_event(&ie, &mut inv);
        }
        if route(self.changed.bounds(), false) {
            self.changed.on_event(&ie, &mut inv);
        }
        if self.project_vals.is_some() && route(self.project.bounds(), false) {
            self.project.on_event(&ie, &mut inv);
        }
        if route(self.close_btn.bounds(), self.close_btn.is_focused())
            || matches!(ie, InputEvent::MouseMove { .. })
        {
            self.close_btn.on_event(&ie, &mut inv);
        }
        if route(self.json_btn.bounds(), self.json_btn.is_focused())
            || matches!(ie, InputEvent::MouseMove { .. })
        {
            self.json_btn.on_event(&ie, &mut inv);
        }
        for b in [&mut self.export_btn, &mut self.import_btn] {
            if route(b.bounds(), b.is_focused()) || matches!(ie, InputEvent::MouseMove { .. }) {
                b.on_event(&ie, &mut inv);
            }
        }
        if let Some(q) = self.search.take_changed() {
            if let Some((h, r)) = &mut self.history {
                r.after_edit(&self.search, h);
            }
            self.query = q;
            self.rebuild_cards();
            self.redraw();
            return PrefsAction::None;
        }
        if self.changed.take_toggled().is_some() {
            self.set_changed_only(self.changed.is_on());
            self.redraw();
            return PrefsAction::None;
        }
        if self.project.take_toggled().is_some() {
            self.project_want = self.project.is_on();
            self.rebuild_cards();
            self.redraw();
            // ★ D-428: 상태는 설정 `ui.prefs_project`로(고급 스위치와 같은 규칙) — 호스트가 저장한다.
            return PrefsAction::Changed {
                key: "ui.prefs_project".into(),
                value: if self.project.is_on() { "on" } else { "off" }.into(),
            };
        }
        if self.advanced.take_toggled().is_some() {
            self.rebuild_cards();
            self.redraw();
            // 상태는 설정 `ui.prefs_advanced`로(사용자 09-29) — 호스트가 저장한다.
            return PrefsAction::Changed {
                key: "ui.prefs_advanced".into(),
                value: if self.advanced.is_on() { "on" } else { "off" }.into(),
            };
        }
        if self.close_btn.take_clicked() {
            self.close();
            return PrefsAction::None;
        }
        if self.json_btn.take_clicked() {
            return PrefsAction::EditJson;
        }
        if self.export_btn.take_clicked() {
            return PrefsAction::ExportSettings;
        }
        if self.import_btn.take_clicked() {
            return PrefsAction::ImportSettings;
        }
        // 트리 선택 변화 → 카테고리 전환(검색 중이면 검색어를 비운다).
        let row = self.tree.selected_row();
        if row != self.last_tree_row {
            self.last_tree_row = row;
            let rows = self.tree.model().flatten();
            if let Some(r) = rows.get(row) {
                let gi = r.path.first().copied().unwrap_or(0);
                let ci = r.path.get(1).copied();
                self.sel = (gi, ci);
                self.preview_k = None;
                if !self.query.is_empty() {
                    self.query.clear();
                    self.search.set_text("");
                }
                self.rebuild_cards();
                // 토글 자리(B만 / B+확장)는 분류에 달렸다 — 다시 배치(사용자 09-30 "K가 사라짐").
                self.layout();
                self.redraw();
                return PrefsAction::Category;
            }
        }
        // 카드 컨트롤(보이는 것만) — 포커스 텍스트박스는 목록 밖으로 끌어도 MouseMove/MouseUp을 받는다(드래그 선택 · 09-16).
        let drag_follow = matches!(
            ie,
            InputEvent::MouseMove { .. } | InputEvent::MouseUp { .. }
        ) && self
            .cards
            .iter()
            .any(|c| matches!(&c.ctl, CardCtl::Text(tb) if tb.is_focused()));
        if self.list.contains(p) || !is_mouse || drag_follow {
            for c in &mut self.cards {
                if c.rect.h == 0 {
                    continue;
                }
                // 종속 잠금(부모 조건 불충족) — 컨트롤은 입력을 받지 않는다(초기화 버튼은 허용). 글자 칸만 예외: **읽기 전용**으로
                // 사건을 받는다(캐럿 이동·선택·복사 — 긴 경로를 복사할 수 있어야 한다 · 편집은 편집 코어가 거부한다).
                if !c.locked {
                    match &mut c.ctl {
                        CardCtl::Bool(sw) => sw.on_event(&ie, &mut inv),
                        CardCtl::Choice(cb) => cb.on_event(&ie, &mut inv),
                        CardCtl::Pos(pd) => pd.on_event(&ie, &mut inv),
                        CardCtl::Text(tb) => tb.on_event(&ie, &mut inv),
                    }
                } else if let CardCtl::Text(tb) = &mut c.ctl {
                    tb.on_event(&ie, &mut inv);
                }
                c.reset.on_event(&ie, &mut inv);
                if let Some(b) = &mut c.aux {
                    b.on_event(&ie, &mut inv);
                }
            }
        }
        // ★ 키 복사 버튼(사용자 09-28): hover 갱신 · 클릭 = 키 이름 복사 · Shift/Ctrl(⌘)+클릭 = 보이는 설정 전부.
        match ie {
            InputEvent::MouseMove { .. } => {
                for c in &mut self.cards {
                    c.copy.set_hover(c.rect.h > 0 && c.copy.hit(p));
                }
                if self
                    .preview_copy
                    .set_hover(self.preview_on && self.preview_copy.hit(p))
                {
                    self.redraw();
                }
                let hv = (
                    self.preview_on && self.preview_btn_b.contains(p),
                    self.preview_on && self.preview_btn_k.contains(p),
                );
                if hv != self.preview_btn_hover {
                    self.preview_btn_hover = hv;
                    self.redraw();
                }
            }
            InputEvent::MouseDown { shift, .. } if self.list.contains(p) => {
                let all = shift || self.primary;
                if let Some(i) = self
                    .cards
                    .iter()
                    .position(|c| c.rect.h > 0 && c.copy.hit(p))
                {
                    let text = if all {
                        self.shown_as_text()
                    } else {
                        self.cards[i].entry.key.to_string()
                    };
                    if crate::clipboard::write_text(&text) {
                        let ms = self.copy_feedback_ms;
                        let b = &mut self.cards[i].copy;
                        b.set_feedback_ms(ms);
                        b.press(std::time::Instant::now());
                    }
                    self.redraw();
                    return PrefsAction::None;
                }
            }
            _ => {}
        }
        let a = self.collect_changes();
        self.redraw();
        a
    }

    /// 지금 보이는 설정 전부를 글로(`# 카테고리 › 라벨` 줄 + `키=값` 줄 · settings.conf와 같은 형식이라 그대로 붙여 넣을 수 있다).
    fn shown_as_text(&self) -> String {
        let mut out = String::new();
        for c in &self.cards {
            out.push_str(&format!(
                "# {} › {}\n{}={}\n",
                t(c.entry.cat),
                t(c.entry.label),
                c.entry.key,
                c.value
            ));
        }
        out
    }

    fn after_edit(&mut self) -> PrefsAction {
        self.collect_changes()
    }

    /// 클립보드 행동(Ctrl+C/X/V · 입력란 우클릭 편집 메뉴) — 접속 창 `clip`과 같은 OS 클립보드 모듈.
    fn clip(&mut self, act: EditCtxAction) -> PrefsAction {
        let mut inv = Invalidations::default();
        match act {
            EditCtxAction::Copy => {
                if let Some(text) = self.focused_textbox().and_then(|tb| tb.copy_selection()) {
                    let _ = crate::clipboard::write_text(&text);
                }
                self.redraw();
                PrefsAction::None
            }
            EditCtxAction::Cut => {
                if let Some(text) = self
                    .focused_textbox()
                    .and_then(|tb| tb.cut_selection(&mut inv))
                {
                    let _ = crate::clipboard::write_text(&text);
                }
                self.redraw();
                self.after_edit()
            }
            EditCtxAction::Paste => {
                if let Some(text) = crate::clipboard::read_text() {
                    if let Some(tb) = self.focused_textbox() {
                        tb.paste(&text, &mut inv);
                    }
                }
                self.redraw();
                self.after_edit()
            }
            EditCtxAction::Custom(_) => PrefsAction::None,
        }
    }

    /// 편집 메뉴(우클릭)가 열린 텍스트박스(검색 · 카드 입력란).
    fn popup_textbox(&mut self) -> Option<&mut TextBox> {
        if self.search.popup_open() {
            return Some(&mut self.search);
        }
        if self.preview_on {
            if let Some(tb) = self.preview.as_mut() {
                if tb.popup_open() {
                    return Some(tb);
                }
            }
        }
        for c in &mut self.cards {
            if let CardCtl::Text(tb) = &mut c.ctl {
                if tb.popup_open() {
                    return Some(&mut **tb);
                }
            }
        }
        None
    }

    /// 컨트롤 변화 수거 → 첫 변경만 보고(한 이벤트에 하나). 범위 "프로젝트"가 켜져 있으면 값 변경·초기화는 프로젝트 절로 간다.
    fn collect_changes(&mut self) -> PrefsAction {
        let a = self.collect_changes_raw();
        if !self.project_on() {
            return a;
        }
        match a {
            PrefsAction::Changed { key, value } => PrefsAction::ProjectChanged { key, value },
            PrefsAction::Reset(key) => PrefsAction::ProjectReset(key),
            other => other,
        }
    }

    fn collect_changes_raw(&mut self) -> PrefsAction {
        for c in &mut self.cards {
            let key = c.entry.key.to_string();
            if c.reset.take_clicked() {
                if c.locked {
                    continue;
                }
                return PrefsAction::Reset(key);
            }
            if let Some(b) = &mut c.aux {
                if b.take_clicked() {
                    return if has_pick_button(&key) {
                        PrefsAction::OpenColors(key)
                    } else if is_default_formatter_key(&key) {
                        PrefsAction::OpenExtSettings(c.value.clone())
                    } else if is_order_key(&key) {
                        PrefsAction::OpenOrder(key)
                    } else if is_drivers_key(&key) {
                        PrefsAction::OpenDrivers
                    } else if is_pathvars_key(&key) {
                        PrefsAction::OpenPathVars
                    } else if is_folder_key(&key) {
                        // 잠긴 카드(자동 탐지 방식)는 찾아보기도 막는다 — 값이 바뀌어도 쓰이지 않는다.
                        if c.locked {
                            continue;
                        }
                        PrefsAction::BrowseFolder {
                            current: c.value.clone(),
                            key,
                        }
                    } else {
                        PrefsAction::OpenKeys
                    };
                }
            }
            // 잠긴 카드의 값은 **절대 저장하지 않는다** — 밀린 변경 신호는 버린다(자동 탐지 방식에서 화면에 보이는 탐지 경로가
            // 설정값으로 저장되면 직접 지정으로 바꿨을 때 사용자가 넣은 적 없는 값이 남는다).
            if c.locked {
                match &mut c.ctl {
                    CardCtl::Bool(sw) => {
                        let _ = sw.take_toggled();
                    }
                    CardCtl::Choice(cb) => {
                        let _ = cb.take_changed();
                    }
                    CardCtl::Pos(pd) => {
                        let _ = pd.take_changed();
                    }
                    CardCtl::Text(tb) => {
                        let _ = tb.take_changed();
                    }
                }
                continue;
            }
            match &mut c.ctl {
                CardCtl::Bool(sw) => {
                    if let Some(on) = sw.take_toggled() {
                        return PrefsAction::Changed {
                            key,
                            value: if on { "on".into() } else { "off".into() },
                        };
                    }
                }
                CardCtl::Choice(cb) => {
                    if let Some(v) = cb.take_changed() {
                        return PrefsAction::Changed { key, value: v };
                    }
                }
                CardCtl::Pos(pd) => {
                    if let Some(code) = pd.take_changed() {
                        return PrefsAction::Changed {
                            key,
                            value: HudPos::from_code(&code).as_str().to_string(),
                        };
                    }
                }
                CardCtl::Text(tb) => {
                    if let Some(v) = tb.take_changed() {
                        // 즉시 검증 — 틀리면 카드에 표시만(저장 안 함).
                        if nsql_settings::normalize(c.entry.kind, &v).is_some()
                            || (v.trim().is_empty() && c.entry.default.is_empty())
                        {
                            c.error = None;
                            return PrefsAction::Changed { key, value: v };
                        }
                        c.error = Some(nsql_settings::allowed(c.entry.kind));
                    }
                }
            }
        }
        PrefsAction::None
    }

    /// 단어 단위 줄바꿈(설명) — ★ 낱말 폭을 **한 번씩만** 재고 누적한다(11-10 T-473 · 종전 = 낱말을 붙일 때마다 늘어난 줄 전체를
    ///   다시 재서 설명 길이의 제곱). 커닝 차이는 무시(1px 안팎).
    fn wrap(dc: &mut dyn DrawCtx, text: &str, w: i32) -> Vec<String> {
        let mut lines = Vec::new();
        let space = dc.text_width(" ").max(1);
        for para in text.split('\n') {
            let mut cur = String::new();
            let mut cur_w = 0;
            for word in para.split_whitespace() {
                let ww = dc.text_width(word);
                if cur.is_empty() {
                    cur.push_str(word);
                    cur_w = ww;
                } else if cur_w + space + ww <= w {
                    cur.push(' ');
                    cur.push_str(word);
                    cur_w += space + ww;
                } else {
                    lines.push(std::mem::replace(&mut cur, word.to_string()));
                    cur_w = ww;
                }
            }
            lines.push(cur);
        }
        lines
    }

    /// 그리기 — `ui`/`font_px` = UI 글꼴 · `mono`/`mono_px` = **편집기 고정폭 글꼴·크기**(포맷 미리보기 본문 · 포맷터의 칸 정렬은
    /// 고정폭 전제라 UI 글꼴로 그리면 열이 어긋난다 · 사용자 09-30 "모든 OS에서 동일하게").
    pub(crate) fn paint(&mut self, ui: &Font, th: &Theme, font_px: f32, mono: &Font, mono_px: f32) {
        // ★ 언어가 바뀌었으면(View ▸ 언어 순환 · `ui.lang`) 트리·카드 라벨을 다시 만든다 — 트리는 열 때의 글이라 왼쪽만 옛 언어로
        //   남던 것(사용자 10-06).
        if self.model_lang != nsql_i18n::current_lang() {
            self.model_lang = nsql_i18n::current_lang();
            self.tree = TreeView::new(Self::build_model(&self.vtree));
            self.rebuild_cards();
            self.layout();
        }
        let paint_t0 = std::time::Instant::now();
        let mut wrap_us: u128 = 0;
        // B/K 토글 상태는 표면을 빌리기 전에(불변 빌림 충돌).
        let bk = self.preview_flags();
        let (Some(win), Some(surface)) = (self.window.clone(), self.surface.as_mut()) else {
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
        let pad = (PAD * s).round() as i32;
        let list = self.list;
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let prefs = FontPrefs::with_base(font_px);
            let mut dc = RasterCtx::new(&mut gfx, ui, s).with_fonts(prefs);
            dc.fill_rect(Rect::new(0, 0, wi, hi), th.window_bg);
            dc.select_font(FontSlot::Base, false);
            let th_txt = dc.text_height();
            // ── 카드 레이아웃(텍스트 폭 실측 · 스크롤 반영) → 컨트롤 bounds
            let card_w = list.w - (18.0 * s).round() as i32;
            let inner_pad = (10.0 * s).round() as i32;
            let ctl_h = (CTL_H * s).round() as i32;
            let gap = (CARD_GAP * s).round() as i32;
            let text_w = card_w - inner_pad * 2 - (120.0 * s).round() as i32;
            let mut y = list.y + gap - self.scroll;
            // 고급 설정 숨김 안내 한 줄(Advanced 꺼짐 · 숨긴 것이 있을 때) — 카드 위.
            let note_y = y;
            if self.note.is_some() {
                y += th_txt + gap;
            }
            let mut inv = Invalidations::default();
            // (설명 줄들, 덧말이 시작하는 줄 index) — 덧말은 강조색으로 그린다.
            let mut desc_lines: Vec<(Rc<Vec<String>>, usize)> =
                Vec::with_capacity(self.cards.len());
            let boost_on = self
                .snap
                .iter()
                .any(|s| s.entry.key == "perf.boost" && s.value == "on");
            // 호스트 덧말(`<키>#note`)이 하나도 없으면 카드마다 `format!` 할당을 하지 않는다(T-473 2차 · 337장 × 프레임).
            let any_info_note = self.info.keys().any(|k| k.ends_with("#note"));
            for c in &mut self.cards {
                // 설명 + (있으면) 호스트가 준 **한 줄 덧말**(`<키>#note` — 예: 이 값이 무엇으로 정해졌는지 · 사용자 09-21).
                let host_note = self
                    .notes
                    .get(c.entry.key)
                    .or_else(|| {
                        if any_info_note {
                            self.info.get(&format!("{}#note", c.entry.key))
                        } else {
                            None
                        }
                    })
                    .filter(|n| !n.is_empty());
                // ★ T-39b: "프로젝트에서 덮어씀" 덧말은 호스트 덧말 앞에(둘 다 있으면 ` · `로 잇는다).
                let note: Option<String> = match (self.project_notes.get(c.entry.key), host_note) {
                    (Some(p), Some(h)) => Some(format!("{p} · {h}")),
                    (Some(p), None) => Some(p.clone()),
                    (None, Some(h)) => Some(h.clone()),
                    (None, None) => None,
                };
                let tw = std::time::Instant::now();
                let lang = nsql_i18n::current_lang();
                let hit = self
                    .card_cache
                    .get(c.entry.key)
                    .filter(|e| e.text_w == text_w && e.lang == lang && e.note == note)
                    .map(|e| (e.lines.clone(), e.note_at));
                let (lines, note_at) = match hit {
                    Some(h) => h,
                    None => {
                        let mut v = Self::wrap(&mut dc, t(c.entry.desc), text_w);
                        let note_at = v.len();
                        if let Some(n) = note.as_deref() {
                            v.extend(Self::wrap(&mut dc, n, text_w));
                        }
                        let lines = Rc::new(v);
                        let default_w = self.card_cache.get(c.entry.key).and_then(|e| e.default_w);
                        self.card_cache.insert(
                            c.entry.key,
                            CardCache {
                                text_w,
                                lang,
                                note: note.clone(),
                                lines: lines.clone(),
                                note_at,
                                default_w,
                            },
                        );
                        (lines, note_at)
                    }
                };
                wrap_us += tw.elapsed().as_micros();
                let boost_hint =
                    c.locked && boost_on && nsql_settings::perf::boost_value(c.entry.key).is_some();
                let mut extra = if c.error.is_some() || boost_hint || c.lock_hint.is_some() {
                    th_txt
                } else {
                    0
                };
                // 기본값 글자("Default: …")가 컨트롤 줄의 빈 자리에 안 들어가면 설명 아래 줄로 내린다(긴 URL · 사용자 09-17).
                // ★ 기본값 글자("Default: …") 폭은 배율·언어가 같으면 재사용(T-473).
                let dw = match self.card_cache.get(c.entry.key).and_then(|e| e.default_w) {
                    Some((sc, lg, w)) if sc == s && lg == lang => w,
                    _ => {
                        let w = dc.text_width(&tf(Msg::LblDefaultValue, &[c.entry.default]));
                        if let Some(e) = self.card_cache.get_mut(c.entry.key) {
                            e.default_w = Some((s, lang, w));
                        }
                        w
                    }
                };
                let row_used = {
                    let ctl_w = match &c.ctl {
                        CardCtl::Bool(_) => (56.0 * s).round() as i32,
                        CardCtl::Choice(_) => (260.0 * s).round() as i32,
                        CardCtl::Pos(_) => (64.0 * s).round() as i32,
                        CardCtl::Text(_) if wide_text(c.entry.key) => {
                            card_w
                                - inner_pad * 2
                                - (98.0 * s).round() as i32
                                - if c.aux.is_some() {
                                    (98.0 * s).round() as i32
                                } else {
                                    0
                                }
                        }
                        CardCtl::Text(_) => (320.0 * s).round() as i32,
                    };
                    let aux_w = if c.aux.is_some() {
                        (90.0 * s).round() as i32 + (8.0 * s).round() as i32
                    } else {
                        0
                    };
                    inner_pad * 2
                        + ctl_w
                        + (8.0 * s).round() as i32
                        + aux_w
                        + (90.0 * s).round() as i32
                };
                c.default_below = !c.entry.default.is_empty()
                    && dw + (16.0 * s).round() as i32 > card_w - row_used;
                if c.default_below {
                    extra += th_txt;
                }
                let ch = inner_pad * 2
                    + th_txt
                    + (4.0 * s).round() as i32
                    + th_txt * lines.len() as i32
                    + (8.0 * s).round() as i32
                    + ctl_h
                    + extra;
                c.rect = Rect::new(list.x, y, card_w, ch);
                // 키 이름 옆 복사 버튼 = 글꼴 높이 정사각형(카드 오른쪽 위 · 목록 안에 온전히 보일 때만 히트).
                let cb = Rect::new(
                    list.x + card_w - inner_pad - th_txt,
                    y + inner_pad,
                    th_txt,
                    th_txt,
                );
                c.copy
                    .set_rect(if y + inner_pad >= list.y && cb.bottom() <= list.bottom() {
                        cb
                    } else {
                        Rect::default()
                    });
                // 컨트롤 줄(카드 아래쪽): [컨트롤][보조][초기화]
                let cy = y + ch - inner_pad - ctl_h;
                let mut cx = list.x + inner_pad;
                let ctl_w = match &c.ctl {
                    CardCtl::Bool(_) => (56.0 * s).round() as i32,
                    CardCtl::Choice(_) => (260.0 * s).round() as i32,
                    CardCtl::Pos(_) => (64.0 * s).round() as i32,
                    // 경로·읽기 전용 정보는 길다 → 카드 폭만큼(초기화 버튼 자리는 남긴다).
                    CardCtl::Text(_) if wide_text(c.entry.key) => {
                        // 초기화 버튼 + (있으면) 보조 버튼("찾아보기…") 자리를 남긴다.
                        let side = (98.0 * s).round() as i32
                            + if c.aux.is_some() {
                                (98.0 * s).round() as i32
                            } else {
                                0
                            };
                        (card_w - inner_pad * 2 - side).max((320.0 * s).round() as i32)
                    }
                    CardCtl::Text(_) => (320.0 * s).round() as i32,
                };
                let visible = y + ch > list.y && y < list.bottom();
                // ★ 컨트롤 줄은 **목록 안에 온전히 들어올 때만** 배치한다(카드 글자는 클립되지만 컨트롤은 자기 bounds를
                //   그대로 그려 하단 줄 위로 삐져나왔다 · 사용자 09-15) — 밖이면 빈 rect(그리지도 클릭받지도 않음).
                let ctl_visible = visible && cy >= list.y && cy + ctl_h <= list.bottom();
                let hidden = Rect::default();
                let r = if ctl_visible {
                    Rect::new(cx, cy, ctl_w, ctl_h)
                } else {
                    hidden
                };
                match &mut c.ctl {
                    CardCtl::Bool(sw) => {
                        sw.set_scale(s);
                        sw.set_bounds(r, &mut inv);
                    }
                    CardCtl::Choice(cb) => {
                        cb.set_scale(s);
                        cb.set_bounds(r, &mut inv);
                    }
                    CardCtl::Pos(pd) => {
                        pd.set_scale(s);
                        pd.set_max_bottom(list.bottom());
                        pd.set_bounds(r, &mut inv);
                    }
                    CardCtl::Text(tb) => {
                        tb.set_scale(s);
                        tb.set_bounds(r, &mut inv);
                    }
                }
                cx += ctl_w + (8.0 * s).round() as i32;
                if let Some(b) = &mut c.aux {
                    b.set_scale(s);
                    let bw = (90.0 * s).round() as i32;
                    b.set_bounds(
                        if ctl_visible {
                            Rect::new(cx, cy, bw, ctl_h)
                        } else {
                            hidden
                        },
                        &mut inv,
                    );
                    cx += bw + (8.0 * s).round() as i32;
                    if is_color_key(c.entry.key) {
                        cx += ctl_h + (8.0 * s).round() as i32; // 스와치 자리
                    }
                }
                c.reset.set_scale(s);
                let rw = (90.0 * s).round() as i32;
                c.reset.set_bounds(
                    if ctl_visible && c.modified {
                        Rect::new(cx, cy, rw, ctl_h)
                    } else {
                        hidden
                    },
                    &mut inv,
                );
                if !visible {
                    c.rect.h = 0;
                }
                desc_lines.push((lines, note_at));
                y += ch + gap;
            }
            self.content_h = y + self.scroll - list.y;
            // ★ T-278(10-30): `prefs.goto:<키>` — 배치가 끝나 좌표를 아는 지금 그 카드를 목록 맨 위로(카드가 없으면 무시) · 다음 그리기 요청. 화면 밖 카드는 위에서 높이를 0 으로 적지만 y 는 그대로라 높이로 거르지 않는다(12-30 · 거르면 첫 화면 밖의 카드로 가지 못했다).
            if let Some(k) = self.pending_focus.take() {
                if let Some(top) = self
                    .cards
                    .iter()
                    .find(|c| c.entry.key == k)
                    .map(|c| c.rect.y)
                {
                    // 메서드 호출은 그리기 중 빌린 `surface`와 겹치므로 필드로 직접(클램프 = `clamp_scroll`과 같은 식).
                    let max = (self.content_h - list.h).max(0);
                    self.scroll = (self.scroll + top - list.y).clamp(0, max);
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            // ── 그리기: 검색 · 트리 · 카드(클립) · 하단
            self.search.paint(&mut dc, th);
            if let Some(r) = self.reveal_row.take() {
                self.tree.reveal_row(r);
            }
            self.tree.paint(&mut dc, th);
            // 스플리터 — 가는 선 + hover/드래그 시 진해지는 손잡이.
            let sr = self.split_rect;
            let cx = sr.x + sr.w / 2;
            dc.fill_rect(Rect::new(cx, sr.y, 1, sr.h), th.border);
            let a = hover_alpha(self.split_drag.is_some(), self.split_fade.value(0));
            if a > 0.0 {
                dc.fill_rect_alpha(Rect::new(cx - 1, sr.y, 3, sr.h), th.accent, a.max(0.15));
            }
            dc.fill_rect(list, th.window_bg);
            if let Some(note) = &self.note {
                let nr = Rect::new(list.x, note_y, card_w, th_txt).intersection(&list);
                if nr.h > 0 {
                    dc.text(list.x + inner_pad, note_y, nr, note, th.text_dim);
                }
            }
            let now = std::time::Instant::now();
            for (c, (lines, note_at)) in self.cards.iter().zip(desc_lines.iter()) {
                if c.rect.h == 0 {
                    continue;
                }
                let r = c.rect;
                let clip = r.intersection(&list);
                if clip.h <= 0 {
                    continue;
                }
                dc.fill_round_rect(clip, (6.0 * s).round() as i32, th.panel_bg);
                // ★ T-39 잔여(10-30 · 사용자 결정 = 09-16 "그리지 않음"을 뒤집음): 기본값과 다른 카드의 왼쪽 강조선을 **페이드**로 —
                //   값이 바뀐 순간 번지고 초기화하면 사라진다(`mod_fade` · 열 때는 점프라 깜빡임 없음).
                let bar_a = c.mod_fade.value();
                if bar_a > 0.0 {
                    dc.fill_rect_alpha(
                        Rect::new(r.x, r.y, (3.0 * s).round() as i32, r.h).intersection(&list),
                        th.accent,
                        bar_a,
                    );
                }
                let tx = r.x + inner_pad;
                let mut ty = r.y + inner_pad;
                dc.select_font(FontSlot::Base, true);
                // ★ T-39 키맵 그리드: 단축키 카드는 `그룹 › 라벨`(검색 모드면 `분류 › 그룹 › 라벨`).
                let label = match (c.show_cat, c.group.as_deref()) {
                    (true, Some(g)) => format!("{} › {g} › {}", t(c.entry.cat), t(c.entry.label)),
                    (true, None) => format!("{} › {}", t(c.entry.cat), t(c.entry.label)),
                    (false, Some(g)) => format!("{g} › {}", t(c.entry.label)),
                    (false, None) => t(c.entry.label).to_string(),
                };
                // ★ T-186: 종속 설정은 부모 바로 아래에 오고 제목을 깊이만큼 들여 쓴다(컨트롤 · 설명 자리는 그대로).
                let indent = (14.0 * s).round() as i32 * i32::from(c.depth);
                dc.text(tx + indent, ty, clip, &label, th.text);
                dc.select_font(FontSlot::Base, false);
                // 키 이름: 고급 설정은 다른 글자색(강조색 · 사용자 09-28) · 오른쪽에 복사 버튼.
                let key_w = dc.text_width(c.entry.key);
                let key_color = if nsql_settings::is_advanced(c.entry.key) {
                    th.accent
                } else {
                    th.text_dim
                };
                let kx = r.right() - inner_pad - th_txt - (6.0 * s).round() as i32 - key_w;
                dc.text(kx, ty, clip, c.entry.key, key_color);
                c.copy.paint(&mut dc, th, 1.0, s, now);
                ty += th_txt + (4.0 * s).round() as i32;
                for (li, l) in lines.iter().enumerate() {
                    // 덧말(호스트 상황값 · "▶ 미리보기 n행")은 **테마의 ok 색** — 고급 키 이름의 강조색과 같아 구별이 안 됐다
                    //   (사용자 09-30) · 테마가 바뀌어도 그 테마의 토큰이라 늘 보인다.
                    let col = if li >= *note_at { th.ok } else { th.text_dim };
                    dc.text(tx, ty, clip, l, col);
                    ty += th_txt;
                }
                if let Some(e) = &c.error {
                    dc.text(tx, ty, clip, e, th.danger);
                }
                // 향상 모드 강제값 안내(잠긴 카드 · 설명 아래 한 줄).
                if c.locked && boost_on {
                    if let Some(v) = nsql_settings::perf::boost_value(c.entry.key) {
                        dc.text(tx, ty, clip, &tf(Msg::PrefsBoostLocked, &[v]), th.accent);
                    }
                }
                // 종속 잠금의 사유(T-186 · 잠긴 카드 · 설명 아래 한 줄 · 흐린 글자).
                if let Some(h) = &c.lock_hint {
                    dc.text(tx, ty, clip, h, th.text_dim);
                }
                // 기본값 표시 — 컨트롤 오른쪽 끝 · 안 들어가면 설명 아래 한 줄(사용자 09-17 "is used instead 줄 밑에").
                let dv = tf(Msg::LblDefaultValue, &[c.entry.default]);
                let dw = dc.text_width(&dv);
                let cy = r.bottom() - inner_pad - ctl_h;
                if c.entry.default.is_empty() {
                    // 기본값이 빈 글(경로 · 읽기 전용 정보)이면 "default:"만 덩그러니 남는다 → 그리지 않는다.
                } else if c.default_below {
                    let ty2 = ty + if c.error.is_some() { th_txt } else { 0 };
                    dc.text(tx, ty2, clip, &dv, th.text_dim);
                } else {
                    dc.text(
                        r.right() - inner_pad - dw,
                        cy + (ctl_h - th_txt) / 2,
                        clip,
                        &dv,
                        th.text_dim,
                    );
                }
                match &c.ctl {
                    CardCtl::Bool(sw) => sw.paint(&mut dc, th),
                    CardCtl::Choice(_) => {}
                    CardCtl::Pos(pd) => pd.paint(&mut dc, th),
                    CardCtl::Text(tb) => tb.paint(&mut dc, th),
                }
                if c.locked {
                    // 잠긴 종속 항목은 흐리게(콤보는 팝업 층에서 따로 흐림 처리 없이 잠금만).
                    let cr = match &c.ctl {
                        CardCtl::Bool(sw) => sw.bounds(),
                        CardCtl::Choice(cb) => cb.bounds(),
                        CardCtl::Pos(pd) => pd.bounds(),
                        CardCtl::Text(tb) => tb.bounds(),
                    };
                    dc.fill_rect_alpha(cr, th.panel_bg, 0.6);
                }
                if let Some(b) = &c.aux {
                    b.paint(&mut dc, th);
                    // 잠긴 카드의 폴더 "찾아보기…"는 눌러도 아무 일도 없다 → 버튼도 흐리게(활성처럼 보이지 않게).
                    if c.locked && is_folder_key(c.entry.key) {
                        dc.fill_rect_alpha(b.bounds(), th.panel_bg, 0.6);
                    }
                    // ★ 색 미리보기 스와치(사용자 09-15) — 값이 비면 테마 선택색(= 실제 적용값) · 알파는 바탕 위에 섞어 보인다.
                    if is_color_key(c.entry.key) && b.bounds().h > 0 {
                        let bb = b.bounds();
                        let sz = ctl_h;
                        let sw = Rect::new(bb.right() + (8.0 * s).round() as i32, bb.y, sz, sz);
                        let rgba = nexa_ctl::rgba_from_hex(&c.value);
                        let (col, alpha) = match rgba {
                            Some(v) => (
                                nexa_ctl::Color::from_rgb(
                                    (v >> 24) as u8,
                                    (v >> 16) as u8,
                                    (v >> 8) as u8,
                                ),
                                (v & 0xFF) as f32 / 255.0,
                            ),
                            None => (th.sel_bg, 1.0),
                        };
                        dc.fill_round_rect(sw, 4, th.window_bg);
                        dc.fill_round_rect_alpha(sw, 4, col, alpha);
                        dc.stroke_round_rect(sw, 4, th.border, 1.0);
                    }
                }
                if c.modified {
                    c.reset.paint(&mut dc, th);
                }
            }
            // 콤보는 드롭다운이 아래 카드를 덮어야 하므로 맨 뒤에 — 그리고 **열린 콤보는 그중에서도 맨 마지막**(닫힌 다음 카드의 콤보 상자가
            //   열린 드롭다운 위에 그려지던 결함 · 사용자 09-29 캡처).
            //   열린 콤보(드롭다운)는 **미리보기·하단 버튼 뒤**에 그린다(미리보기 영역 위로 펼쳐지면 가려지던 결함 · 사용자 09-29).
            for c in &self.cards {
                if c.rect.h == 0 {
                    continue;
                }
                match &c.ctl {
                    CardCtl::Choice(cb) if !cb.is_open() => {
                        cb.paint(&mut dc, th);
                        // 잠긴 콤보도 흐리게 — 콤보는 이 층에서 그려져 앞의 흐림이 덮였다(잠긴 것은 열리지 않으므로 드롭다운을 가리지 않는다).
                        if c.locked {
                            dc.fill_rect_alpha(cb.bounds(), th.panel_bg, 0.6);
                        }
                    }
                    CardCtl::Pos(pd) => pd.paint_popup(&mut dc, th),
                    _ => {}
                }
            }
            self.bars.paint(
                &mut dc,
                th,
                list,
                list.w,
                self.content_h.max(list.h),
                0,
                self.scroll,
                s,
            );
            // ★ 포맷 미리보기(제목 = "미리보기 — 엔진" · 상자).
            if self.preview_on {
                let pr = self.preview_rect;
                dc.fill_rect(
                    Rect::new(pr.x, pr.y - (3.0 * s).round() as i32, pr.w, 1),
                    th.border,
                );
                dc.select_font(FontSlot::Status, false);
                let hy = dc.text_center_y(pr.y, (22.0 * s).round() as i32);
                dc.text(
                    pr.x + (4.0 * s).round() as i32,
                    hy,
                    pr,
                    &self.preview_title,
                    th.text_dim,
                );
                dc.select_font(FontSlot::Base, false);
            }
            let _ = pad;
        }
        // ★ 미리보기 본문 = 편집기와 같은 고정폭 문맥(글꼴·크기 · 탭 정지점이 칸 단위로 맞는다) — 3-OS 동일.
        if self.preview_on {
            if let Some(tb) = self.preview.as_ref() {
                let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
                let mut dc = RasterCtx::new(&mut gfx, mono, s)
                    .with_fonts(FontPrefs::with_base(mono_px))
                    .with_caret_on(false);
                tb.paint(&mut dc, th);
            }
        }
        // 다시 UI 문맥: 미리보기 복사 버튼 · 하단 · 팝업 층.
        {
            let mut gfx = Surface::new(&mut buf, size.width as usize, size.height as usize);
            let prefs = FontPrefs::with_base(font_px);
            let mut dc = RasterCtx::new(&mut gfx, ui, s).with_fonts(prefs);
            let now = std::time::Instant::now();
            if self.preview_on {
                self.preview_copy.paint(&mut dc, th, 1.0, s, now);
                // B/K 토글 = 켬은 강조색 채움 + 밝은 글자 · 끔은 테두리 + 흐린 글자(사용자 09-30).
                let (b_on, k_on) = bk;
                let rr = (3.0 * s).round() as i32;
                let k_label = self.preview_k_letter.to_string();
                dc.select_font(FontSlot::Status, true);
                for (r, on, hot, label) in [
                    (self.preview_btn_b, b_on, self.preview_btn_hover.0, "B"),
                    (
                        self.preview_btn_k,
                        k_on,
                        self.preview_btn_hover.1,
                        k_label.as_str(),
                    ),
                ] {
                    if r.w <= 0 {
                        continue;
                    }
                    if on {
                        dc.fill_round_rect(r, rr, th.accent);
                    } else {
                        dc.fill_round_rect_alpha(r, rr, th.text, if hot { 0.16 } else { 0.06 });
                    }
                    dc.stroke_round_rect(r, rr, if on || hot { th.accent } else { th.border }, 1.0);
                    let tw = dc.text_width(label);
                    let ty = dc.text_center_y(r.y, r.h);
                    dc.text(
                        r.x + (r.w - tw) / 2,
                        ty,
                        r,
                        label,
                        if on { th.panel_bg } else { th.text_dim },
                    );
                }
                dc.select_font(FontSlot::Base, false);
            }
            // 하단: 고급 · 변경 스위치 = **라벨 폭에 맞춘 가변 폭**(i18n · 사용자 10-11 "로그 창 옵션처럼 바짝") — 폭은 글자를 재야 하므로
            //   로그 창 푸터와 같이 그리기 시점에 정한다(트랙 + 간격 + 라벨 + 여백 · 사건 라우팅도 같은 bounds를 쓴다).
            {
                let sc = self.scale;
                let mut inv = Invalidations::default();
                let b = self.advanced.bounds();
                let track_w = (20.0 * sc).round() as i32;
                let gap_in = (14.0 * sc).round() as i32;
                let gap_between = (6.0 * sc).round() as i32;
                let mut x = (PAD * sc).round() as i32;
                let mut sws: Vec<(&mut Switch, Msg)> = vec![
                    (&mut self.advanced, Msg::LblAdvanced),
                    (&mut self.changed, Msg::LblChangedOnly),
                ];
                // ★ T-39b 범위 스위치는 프로젝트가 열려 있을 때만(없으면 자리도 비운다 = 사건 라우팅 0).
                if self.project_vals.is_some() {
                    sws.push((&mut self.project, Msg::LblPrefsProject));
                } else {
                    self.project.set_bounds(Rect::default(), &mut inv);
                }
                for (sw, msg) in sws {
                    let w = track_w + dc.text_width(t(msg)) + gap_in;
                    sw.set_bounds(Rect::new(x, b.y, w, b.h), &mut inv);
                    sw.paint(&mut dc, th);
                    x += w + gap_between;
                }
            }
            self.close_btn.paint(&mut dc, th);
            self.json_btn.paint(&mut dc, th);
            self.export_btn.paint(&mut dc, th);
            self.import_btn.paint(&mut dc, th);
            // 열린 콤보 = 팝업 층(미리보기 위).
            for c in &self.cards {
                if let CardCtl::Choice(cb) = &c.ctl {
                    if c.rect.h != 0 && cb.is_open() {
                        cb.paint(&mut dc, th);
                    }
                }
            }
            self.search.paint_popup(&mut dc, th);
            if let Some((_, r)) = &self.history {
                r.paint_popup(&mut dc, th);
            }
            for c in &self.cards {
                if let CardCtl::Text(tb) = &c.ctl {
                    tb.paint_popup(&mut dc, th);
                }
            }
            if self.preview_on {
                if let Some(tb) = self.preview.as_ref() {
                    tb.paint_popup(&mut dc, th);
                }
            }
        }
        // ★ 첫 프레임 = 다 그린 버퍼를 들고 **보인 뒤 바로 present**(사용자 11-10 "까만 창은 사라졌는데 깜빡임"): 숨긴 창에 present한
        //   픽셀은 OS가 버리므로 "present → 보이기" 순서면 보이는 순간부터 다음 그리기까지 빈 프레임이 노출됐다. 준비(카드·배치·
        //   미리보기)는 이 함수에 오기 전에 모두 끝나 있다(`open_prefs_now`가 동기로 돈다).
        let first = !self.shown;
        if first && !crate::winfocus::headless() {
            win.set_visible(true);
        }
        let _ = buf.present();
        self.perf.paint_us = paint_t0.elapsed().as_micros();
        self.perf.wrap_us = wrap_us;
        self.perf.painted = self.cards.len();
        if first {
            self.shown = true;
            self.perf.first_paint_ms = self.perf.open_at.map_or(0, |t| t.elapsed().as_millis());
            if !crate::winfocus::headless() {
                crate::winfocus::focus(&win);
                // 보인 직후 OS가 한 번 더 그리기를 요구할 수 있다 — 같은 내용을 바로 다시 present(캐시 적중이라 싸다).
                win.request_redraw();
            }
            if trace_prefs() {
                eprintln!(
                    "[prefs] open prep_us={} create_ms={} first_paint_ms={} paint_us={} wrap_us={} cards={}",
                    self.prep_us,
                    self.perf.create_ms,
                    self.perf.first_paint_ms,
                    self.perf.paint_us,
                    self.perf.wrap_us,
                    self.perf.painted
                );
            }
        } else if trace_prefs() {
            eprintln!(
                "[prefs] paint us={} wrap_us={} cards={}",
                self.perf.paint_us, self.perf.wrap_us, self.perf.painted
            );
        }
    }
}

/// ★ 설정 창 계측(11-10 · docs/71) — 값은 `dump_text`의 `perf …` 줄과 `NSQL_TRACE_FRAMES` stderr로 낸다.
#[derive(Default, Clone, Copy)]
struct PrefsPerf {
    open_at: Option<std::time::Instant>,
    create_ms: u128,
    first_paint_ms: u128,
    rebuild_us: u128,
    paint_us: u128,
    wrap_us: u128,
    painted: usize,
}

fn trace_prefs() -> bool {
    std::env::var_os("NSQL_TRACE_FRAMES").is_some()
}

/// 카드 표시 판정(순수 · MC/DC): "변경" 켬 = 바뀐 키만(고급 무관) · 꺼짐 = 고급은 Advanced가 켜져 있을 때만.
#[derive(Debug, PartialEq, Eq)]
enum Pass {
    Show,
    HiddenAdvanced,
    HiddenUnchanged,
}

/// ★ 설정 검색 일치(사용자 11-10 "퍼지 검색"): 공백으로 나눈 낱말 **전부**(AND) · 영문·숫자 낱말은 키·라벨(`short`)에서 팔레트와 같은
///   순서 유지 부분열(`palette::fuzzy_score_lower` · "edi" → **edi**tor) 또는 설명·범주(`long`)의 부분 문자열(긴 설명에 부분열을 쓰면
///   거의 다 걸려 쓸모가 없다) · 한글 낱말은 자모열 연속 일치(조합 중 "ㄱ"·"기" · 09-23 규칙 유지). 표시 순서는 종전대로 레이아웃 순.
fn query_hit(short: &str, long: &str, tokens: &[Vec<char>]) -> bool {
    tokens.iter().all(|tok| {
        let word: String = tok.iter().collect();
        if nsql_core::hangul::has_hangul(&word) {
            let j = nsql_core::hangul::decompose(&word, true);
            nsql_core::hangul::contains_jamo(short, &j, true)
                || nsql_core::hangul::contains_jamo(long, &j, true)
        } else {
            head_subseq(tok, short) || long.contains(&word)
        }
    })
}

/// 순서 유지 부분열인데 **첫 글자는 낱말 머리**(문자열 처음 · 또는 앞 글자가 영숫자가 아님 — `.`·`_`·공백 뒤)에서만 시작한다:
/// "edi" → **edi**tor.find ○ · r**e**n**d**er**i**ng ×(협업 V1 11-10 "gfx.linux_backend가 edi fin에 걸림" · 팔레트
/// `fuzzy_score_lower`는 어디서든 시작해 긴 라벨에서 과다 일치).
fn head_subseq(tok: &[char], hay: &str) -> bool {
    let Some(&first) = tok.first() else {
        return true;
    };
    let chars: Vec<char> = hay.chars().collect();
    (0..chars.len()).any(|i| {
        if chars[i] != first || (i > 0 && chars[i - 1].is_alphanumeric()) {
            return false;
        }
        let mut rest = tok[1..].iter();
        let mut need = rest.next();
        for &c in &chars[i + 1..] {
            match need {
                Some(&n) if n == c => need = rest.next(),
                Some(_) => {}
                None => break,
            }
        }
        need.is_none()
    })
}

fn card_pass(changed_on: bool, in_changed_set: bool, adv_on: bool, is_adv: bool) -> Pass {
    if changed_on {
        if in_changed_set {
            Pass::Show
        } else {
            Pass::HiddenUnchanged
        }
    } else if is_adv && !adv_on {
        Pass::HiddenAdvanced
    } else {
        Pass::Show
    }
}

/// ★ T-39b 범위 "프로젝트"의 카드 값(순수): 절에 키가 있으면 (절 값, 강조) · 없으면 (실효값, 강조 없음) · 범위 꺼짐(`None`) = 그대로.
fn view_of(proj: Option<&[(String, String)]>, sn: &Snap) -> (String, bool) {
    match proj {
        None => (sn.value.clone(), sn.modified),
        Some(vals) => match vals.iter().find(|(k, _)| k == sn.entry.key) {
            Some((_, v)) => (v.clone(), true),
            None => (sn.value.clone(), false),
        },
    }
}

#[cfg(test)]
mod tests {
    /// ★ "변경" 보기(사용자 10-11) 판정 — 조건 4의 독립 영향 쌍.
    #[test]
    fn card_pass_changed_only_ignores_advanced() {
        use super::{card_pass, Pass};
        // 변경 켬: 집합 안 = 표시(고급이고 Advanced 꺼져 있어도) · 집합 밖 = 숨김.
        assert_eq!(card_pass(true, true, false, true), Pass::Show);
        assert_eq!(card_pass(true, false, false, true), Pass::HiddenUnchanged);
        assert_eq!(card_pass(true, false, true, false), Pass::HiddenUnchanged);
        // 변경 꺼짐: 고급은 Advanced를 따른다 · 일반은 늘 표시.
        assert_eq!(card_pass(false, false, false, true), Pass::HiddenAdvanced);
        assert_eq!(card_pass(false, false, true, true), Pass::Show);
        assert_eq!(card_pass(false, false, false, false), Pass::Show);
        // 변경 켬/꺼짐만 다른 쌍(집합 밖 · 일반 키): 켬 = 숨김 · 꺼짐 = 표시.
        assert_eq!(card_pass(true, false, true, false), Pass::HiddenUnchanged);
        assert_eq!(card_pass(false, false, true, false), Pass::Show);
    }

    use super::*;

    /// 분류 이동(확장 "설정" 바로가기 · 사용자 09-30): 그룹 펼침 + 트리 행 선택 + 카드 = 그 분류만.
    #[test]
    fn select_category_moves_tree_and_cards() {
        let path =
            std::env::temp_dir().join(format!("nsql-prefs-selcat-{}.conf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = Settings::open(path);
        let mut w = PrefsWin::new();
        w.refresh(&s);
        w.select_category(Msg::CatExtSqlFormatter);
        let (gi, ci) = w
            .vtree
            .iter()
            .enumerate()
            .find_map(|(gi, (_, cats))| {
                cats.iter()
                    .position(|c| *c == Msg::CatExtSqlFormatter)
                    .map(|ci| (gi, ci))
            })
            .expect("category in tree");
        assert_eq!(w.sel, (gi, Some(ci)));
        let rows = w.tree.model().flatten();
        let r = &rows[w.tree.selected_row()];
        assert_eq!((r.path.first(), r.path.get(1)), (Some(&gi), Some(&ci)));
        assert!(!w.cards.is_empty());
        assert!(
            w.cards
                .iter()
                .all(|c| c.entry.cat == Msg::CatExtSqlFormatter),
            "{:?}",
            w.cards.iter().map(|c| c.entry.key).collect::<Vec<_>>()
        );
        assert_eq!(w.selected_extension(), Some("sql-formatter-kiros33"));
    }

    /// 잠금은 컨트롤에도 걸린다(사용자 09-21): 자동 탐지 방식 = 폴더·TNS_ADMIN 칸이 **읽기 전용** + 탐지 경로 표시(없으면 공백) ·
    /// 읽기 전용 정보 칸도 읽기 전용 · 직접 지정으로 바꾸면 **바로** 풀리고 저장값이 보인다 · 다시 자동이면 다시 잠긴다.
    #[test]
    fn locked_text_cards_are_read_only_and_follow_the_parent_setting() {
        let path =
            std::env::temp_dir().join(format!("nsql-prefs-lock-{}.conf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = Settings::open(path);
        let mut w = PrefsWin::new();
        w.set_info(vec![
            (
                "oracle.client_dir".into(),
                "C:/detected/instantclient".into(),
            ),
            ("oracle.tns_admin".into(), String::new()),
            (
                "oracle.info_library".into(),
                "C:/detected/instantclient/oci.dll".into(),
            ),
        ]);
        // DBMS 종속 키는 고급(09-28) — Advanced를 켜야 카드가 보인다.
        w.advanced.set_on(true);
        w.refresh(&s);
        w.preset_query("oracle.");
        let ro = |w: &PrefsWin, key: &str| -> (bool, String) {
            let c = w.cards.iter().find(|c| c.entry.key == key).expect(key);
            match &c.ctl {
                CardCtl::Text(tb) => (tb.is_read_only(), tb.text()),
                _ => panic!("{key}: 글자 칸이 아니다"),
            }
        };
        assert_eq!(
            ro(&w, "oracle.client_dir"),
            (true, "C:/detected/instantclient".into())
        );
        assert_eq!(
            ro(&w, "oracle.tns_admin"),
            (true, String::new()),
            "없으면 공백"
        );
        assert!(ro(&w, "oracle.info_library").0, "정보 칸은 늘 읽기 전용");
        // ★ 기본 드라이버 = Thin(D-278 · 10-13)이면 Instant Client 칸은 연쇄 잠금(docs/111 §4-3)이라 manual로 바꿔도 잠긴 채다.
        s.set("oracle.client_mode", "manual").expect("set");
        s.set("oracle.client_dir", "D:/mine").expect("set");
        w.refresh(&s);
        assert!(ro(&w, "oracle.client_dir").0, "Thin이면 손자도 잠김(연쇄)");
        // OCI를 고르면 직접 지정 = 바로 풀린다 · 저장값이 보인다.
        s.set("oracle.driver", "oci").expect("set");
        w.refresh(&s);
        assert_eq!(ro(&w, "oracle.client_dir"), (false, "D:/mine".into()));
        assert!(ro(&w, "oracle.info_library").0);
        // 다시 자동 = 다시 잠기고 탐지 경로로.
        s.set("oracle.client_mode", "auto").expect("set");
        w.refresh(&s);
        assert_eq!(
            ro(&w, "oracle.client_dir"),
            (true, "C:/detected/instantclient".into())
        );
    }

    /// ★ 퍼지 검색(사용자 11-10): 공백 낱말 AND · 낱말마다 키·라벨은 순서 유지 부분열("edi fin" → editor.find_…) · 설명·범주는
    ///   부분 문자열 · 한글은 자모열 · 0건이면 안내문.
    #[test]
    fn fuzzy_query_matches_split_words_and_notes_no_match() {
        let path =
            std::env::temp_dir().join(format!("nsql-prefs-fuzzy-{}.conf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let s = Settings::open(path.clone());
        let mut w = PrefsWin::new();
        w.advanced.set_on(true); // 고급 키(minimap_width 등)도 카드로
        w.refresh(&s);
        w.preset_query("edi fin");
        assert!(
            w.cards
                .iter()
                .any(|c| c.entry.key == "editor.find_auto_scope"),
            "낱말 AND + 부분열: {:?}",
            w.cards.iter().map(|c| c.entry.key).collect::<Vec<_>>()
        );
        assert!(
            !w.note.as_deref().is_some_and(|n| n.contains("edi fin")),
            "일치가 있으면 0건 안내 없음(고급 숨김 안내는 될 수 있다): {:?}",
            w.note
        );
        w.preset_query("minimap width");
        assert!(w
            .cards
            .iter()
            .any(|c| c.entry.key == "editor.minimap_width"));
        // 한글 낱말은 자모열 비교(`query_hit`) — 라벨·설명은 UI 언어(시험 = 영어)라 여기서는 키에만 있는 영문으로 본다.
        assert!(
            !w.cards.iter().any(|c| c.entry.key == "gfx.linux_backend"),
            "낱말 머리가 아닌 부분열(r-e-n-d-e-r-i-n-g)은 안 걸린다"
        );
        w.preset_query("zzqqxx");
        assert!(w.cards.is_empty());
        assert!(
            w.note.as_deref().is_some_and(|n| n.contains("zzqqxx")),
            "0건 안내: {:?}",
            w.note
        );
        let _ = std::fs::remove_file(&path);
    }

    /// ★ T-39b 범위 "프로젝트"(67 §8-4): 켜면 허용 키만 · 절 값이 카드 값 + 강조 · 절에 없는 허용 키 = 실효값 + 강조 없음 ·
    /// 프로젝트 없음(`None`) = 스위치 꺼짐·카드 원복 · 덧말은 범위와 무관하게 붙는다 · 덤프 `project=` 세 상태.
    #[test]
    fn project_scope_filters_allowed_keys_and_shows_project_values() {
        let path =
            std::env::temp_dir().join(format!("nsql-prefs-proj-{}.conf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = Settings::open(path);
        s.set("editor.tab_size", "3").expect("set");
        let mut w = PrefsWin::new();
        w.refresh(&s);
        w.preset_query("editor");
        assert!(w.dump_text().contains("project=-\n"));
        w.set_project_scope(Some(vec![("editor.tab_size".into(), "2".into())]));
        assert!(w.dump_text().contains("project=off\n"));
        assert!(
            w.cards.iter().any(|c| c.entry.key == "editor.font_size"),
            "범위 꺼짐 = 글꼴 크기(불허 키)도 보인다"
        );
        let tab = w
            .cards
            .iter()
            .find(|c| c.entry.key == "editor.tab_size")
            .expect("card");
        assert_eq!(
            (tab.value.as_str(), tab.modified),
            ("3", true),
            "범위 꺼짐 = 실효값(전역 3 · 기본과 다름)"
        );
        assert!(w.project_notes.contains_key("editor.tab_size"));
        // D-428: 스위치 = 기억된 상태(호스트가 넣는다) — 직접 켜는 대신 같은 길로.
        w.set_project_switch(true);
        assert!(w.dump_text().contains("project=on\n"));
        assert!(w
            .cards
            .iter()
            .all(|c| nsql_settings::project_allowed(c.entry.key)));
        let tab = w
            .cards
            .iter()
            .find(|c| c.entry.key == "editor.tab_size")
            .expect("card");
        assert_eq!((tab.value.as_str(), tab.modified), ("2", true));
        let detect = w
            .cards
            .iter()
            .find(|c| c.entry.key == "editor.detect_indent")
            .expect("card");
        assert!(!detect.modified, "절에 없는 허용 키 = 강조 없음");
        assert!(w.note.as_deref() == Some(t(Msg::PrefsProjectScopeNote)));
        // 호스트가 절을 바꾸면(값 제거) 카드도 따라간다.
        w.set_project_scope(Some(Vec::new()));
        let tab = w
            .cards
            .iter()
            .find(|c| c.entry.key == "editor.tab_size")
            .expect("card");
        assert_eq!((tab.value.as_str(), tab.modified), ("3", false));
        assert!(w.project_notes.is_empty());
        // 프로젝트 닫힘 = 스위치 꺼짐 + 불허 키 복귀.
        w.set_project_scope(None);
        assert!(!w.project.is_on());
        assert!(w.dump_text().contains("project=-\n"));
        assert!(w.cards.iter().any(|c| c.entry.key == "editor.font_size"));
    }
}
