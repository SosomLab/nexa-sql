//! ★ Claude 채팅 뷰 탭(docs/110 §14-2 · 사용자 11-11 "하단은 VS Code Claude Code 확장 화면처럼"): 편집기 자리에 그리는 대화 화면 —
//! 스트리밍 대본(글 · 코드 블록[복사·편집기에 넣기] · 도구 호출/결과 · 승인 카드[허용/거부] · 오류) · 아래 작성 상자(Enter = 보내기 ·
//! Shift+Enter = 줄 바꿈 · `/` 명령 팝업) · 첨부 칩(파일 · 클립보드 · 조회 결과) · [보내기]/[■]. 두 번째 페이지 = **프로필 관리**
//! (다중 API 프로필 · 키는 마스킹 입력 → 볼트 · [검증] = `/v1/models`).

use super::picker::{PickEvent, PickItem, Picker};
use super::wif::Wif;
use super::{ChatMsg, Kind, Mode, Profile, Provider, Session};
use nexa_ctl::controls::ctxmenu::MenuIcon;
use nexa_ctl::controls::{ContextMenu, CtxItem};
use nexa_ctl::draw::{draw_tooltip_in, DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::{Color, IconImage, Theme};
use nexa_ctl::{Control, InputEvent, Invalidations, Key as CtlKey, ScrollBars, TextBox, Widget};
use nsql_i18n::{t, tf, Msg};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Page {
    #[default]
    Chat,
    /// 프로필 **목록**(사용자 11-11 "목록과 편집 분리").
    Profiles,
    /// 프로필 **상세/편집**(목록에서 행·[편집]·[+]·[복제]로 들어오고 [←]로만 돌아간다 · 저장해도 머문다).
    ProfileEdit,
}

/// 대기 풀에 한 번에 보이는 줄 수(더 있으면 휠).
const QUEUE_ROWS: usize = 3;

/// 호스트가 그릴 때 주는 상태(세션 본문은 따로 `&Session`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ViewInfo {
    pub busy: bool,
    /// ★ 대기 풀(사용자 11-14): 답하는 중에 보낸 요청들(이 세션 것 · 보낼 순서) — 작성 상자 위에 한 줄씩 보이고 ×로 지운다.
    pub queued: Vec<String>,
    /// 승인 대기(id · 도구 · 요약).
    pub approval: Option<(String, String, String)>,
    /// ★ 처리 중인 승인 카드(카드 id · 누른 쪽 = 허용 여부 · 11-13 사용자 "누른 뒤 끝날 때까지 Disable + 진행 표시"): 이 카드의
    /// 버튼은 비활성으로 남고 누른 버튼에 진행 막대가 흐른다 — 호스트가 일이 끝나면 비운다([`AiView::paint_busy_button`]).
    pub approving: Option<(String, bool)>,
    /// ★ 장전된 허용 버튼(카드 id · 남은 ms · 전체 ms · 11-13 "두 번 눌러 허용"): 허용 버튼 글이 "한 번 더"로 바뀌고 남은 시간
    /// 막대가 줄어든다 — 시간이 지나면 호스트가 비워 원래 버튼으로 돌아간다.
    pub armed: Option<(String, u64, u64)>,
    pub profiles: Vec<Profile>,
    /// 볼트에 키가 있는 프로필 이름.
    pub keyed: Vec<String>,
    pub current_profile: String,
    /// 아래 줄 칩·스위치(모델 · 노력도 · Auto).
    pub model: String,
    pub effort: String,
    pub auto: bool,
    /// 프로필 페이지 안내 줄(검증 결과 · 저장됨 …).
    pub note: String,
    /// 상태 줄(스트리밍 중 "…" · 마지막 턴 소요·토큰).
    pub status: String,
    /// 분할 창 머리(세션 제목 · 제공자) · 세션 목록(id · 제목 · 제공자).
    pub title: String,
    pub provider: Provider,
    pub sessions: Vec<(String, String, Provider)>,
    /// 이 세션이 쓸 수 있는 모델 선택지(id · 설명) — 하단 칩 팝업.
    pub models: Vec<(String, String)>,
    /// ★ 진행 단계(0 없음 · 1 요청 보냄 · 2 응답 중 · 3 완료) · 지금(epoch ms · 경과 계산) — 11-12.
    pub stage: u8,
    pub now_ms: u64,
    /// 진행 중 활동 줄(마지막 도구 · 횟수 · 경과 · 빈 글 = 없음).
    pub activity: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ViewAction {
    Send(String),
    Stop,
    AttachFile,
    AttachClipboard,
    RemoveAttachment(usize),
    /// 대기 풀의 n번째 요청을 지운다.
    Unqueue(usize),
    Approve(String, bool),
    /// `/` 명령 한 줄(`/mode cli` …).
    Slash(String),
    CopyText(String),
    InsertEditor(String),
    ReplaceEditor(String),
    GotoLine(usize),
    /// 파일 링크(절대 경로) → 편집 탭으로 열기.
    OpenFile(String),
    /// 코드 블록 [실행](메시지 번호 · 블록 번호 · SQL) — 결과는 그 블록 아래에(사용자 11-11).
    RunCode {
        msg: usize,
        block: usize,
        sql: String,
    },
    /// 코드 블록 [그리드에서 결과 보기] — 보통 실행과 같이 하단 결과 그리드로(사용자 11-11).
    RunGrid(String),
    /// 분할 창 머리: 이전 세션 열기 · 새 세션(제공자).
    OpenSession(String),
    NewSession(Provider),
    ProfileUse(String),
    ProfileDelete(String),
    /// 저장(프로필 · 새 키 = Some · 비우면 기존 유지 · 편집 전 이름 = Some이면 이름이 바뀌었을 때 rename).
    ProfileSave(Profile, Option<String>, Option<String>),
    /// 복제(목록 인덱스).
    ProfileDup(String),
    /// WIF 프로필 브라우저 로그인(폼 내용으로).
    ProfileLogin(Profile),
    ShowPage(Page),
}

/// `/` 명령 표(이름 · 인자 유무 · 설명 키).
pub(crate) const SLASH: &[(&str, bool, Msg)] = &[
    ("/clear", false, Msg::AiSlashClear),
    ("/rename", true, Msg::AiSlashRename),
    ("/mode", true, Msg::AiSlashMode),
    ("/model", true, Msg::AiSlashModel),
    ("/effort", true, Msg::AiSlashEffort),
    ("/auto", true, Msg::AiSlashAuto),
    ("/query", true, Msg::AiSlashQuery),
    ("/attach", false, Msg::AiSlashAttach),
    ("/clip", false, Msg::AiSlashClip),
    ("/rows", true, Msg::AiSlashRows),
    ("/grid", false, Msg::AiSlashGrid),
    ("/profiles", false, Msg::AiSlashProfiles),
    ("/status", false, Msg::AiSlashStatus),
    ("/account", false, Msg::AiSlashAccount),
    ("/skills", true, Msg::AiSlashSkills),
    ("/agent", true, Msg::AiSlashAgent),
    ("/help", false, Msg::AiSlashHelp),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineKind {
    Text,
    /// 마크다운 제목(굵게 · 110 §6 2차 렌더 11-11).
    Head,
    Code,
    /// 코드 블록 첫 줄(언어 라벨 + 버튼 자리).
    CodeHead(usize),
    /// [실행] 결과 줄(코드 상자 안 · 흐리게) · 실패.
    Result,
    ResultErr,
    Dim,
    /// 파일 도구가 만들거나 고친 파일의 링크 줄(누르면 탭으로).
    File,
    Error,
    Role,
    Blank,
    /// ★ 마크다운 표(사용자 11-12 "표 형식으로 일목요연하게"): 머리 줄 · 본문 줄 — 글 = 칸을 탭으로 이은 것(복사하면 TSV).
    TableHead,
    TableRow,
    /// ★ 표 행의 **이어지는 줄**(11-19 · 칸 글이 열 폭을 넘어 접힌 둘째 줄부터 · 칸마다 그 줄의 조각을 탭으로 이음 · 머리의 이어지는
    /// 줄은 `TableHead` 그대로).
    TableCont,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    text: String,
    kind: LineKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Btn {
    Send,
    Profiles,
    RemoveAttachment(usize),
    Unqueue(usize),
    Approve(bool),
    CopyCode(usize),
    /// 코드 블록으로 편집기의 선택/커서 문장을 바꾼다.
    ReplaceCode(usize),
    /// 답 글의 줄 번호 → 편집기 그 줄로.
    GotoLine(usize),
    /// 파일 링크(`file_links` 번호) → 탭으로 열기.
    OpenFile(usize),
    /// 코드 상자 줄바꿈 토글(전체 코드 상자 공통 · 사용자 11-12).
    WrapCode,
    InsertCode(usize),
    RunCode(usize),
    GridCode(usize),
    /// 첨부 칩 본문(미리보기) · [+] 첨부 메뉴.
    PreviewAttachment(usize),
    AttachMenu,
    /// [/] 명령 · Auto 스위치.
    Commands,
    Auto,
    /// 분할 창 머리: [≡ 세션] [+ 새 세션].
    SideSessions,
    SideNew,
    /// 하단 [모델 · 노력도] 칩(큰 팝업 = 모델 + 노력도 점 + Auto).
    ModelChip,
    ProfileUse(usize),
    ProfileEdit(usize),
    ProfileDelete(usize),
    ProfileDup(usize),
    ProfileNew,
    ProfileSave,
    /// 목록 행(클릭 = 편집).
    ProfileRow(usize),
    /// 고급(기본 URL · 워크스페이스) 접기/펼치기.
    ProfileAdvanced,
    /// 모델 · 노력도 칩(큰 선택 팝업).
    ProfileModel,
    ProfileEffort,
    /// 인증 방식 토글(API 키 ↔ WIF).
    ProfileAuth,
    ProfileLogin,
    /// 상세 → 목록([←]) · 목록 → 대화.
    Back,
    BackChat,
}

/// 치워 둔 세션 하나의 줄 배치(폭·표시 레벨·코드 줄바꿈이 같을 때만 다시 쓴다).
struct LayoutStash {
    sid: String,
    w: i32,
    detail: bool,
    code_wrap: bool,
    lines: Vec<Vec<Line>>,
    lens: Vec<u64>,
    mcodes: Vec<Vec<String>>,
}

pub(crate) struct AiView {
    bounds: Rect,
    scale: f32,
    page: Page,
    composer: TextBox,
    actions: Vec<ViewAction>,
    /// 이번 그리기에서 나온 파일 링크의 절대 경로(`Btn::OpenFile` 번호 = 이 목록의 자리 · 그릴 때마다 `buttons`와 함께 다시 만든다).
    file_links: Vec<String>,
    hover: Option<usize>,
    pressed: Option<usize>,
    buttons: Vec<(Btn, Rect)>,
    /// 대본 줄 캐시(메시지별) + 그 메시지 글 길이·폭.
    lines: Vec<Vec<Line>>,
    lens: Vec<u64>,
    cache_w: i32,
    /// 메시지별 코드 블록 본문(줄 캐시와 같은 색인 · `code_blocks`는 이것을 이어 붙인 것).
    mcodes: Vec<Vec<String>>,
    /// 줄 캐시를 버렸거나 꺼내 왔다 — 다음 그리기에서 코드 블록 목록을 다시 만든다.
    lines_dirty: bool,
    /// 줄 캐시가 가리키는 세션 id · 다른 세션의 줄 캐시(최근 것이 뒤 · 상한 = 설정 `ai.layout_cache_sessions`).
    cache_sid: String,
    stash: Vec<LayoutStash>,
    stash_cap: usize,
    /// 코드 블록 본문(버튼 동작용) + 그 블록의 (메시지 번호 · 메시지 안 블록 번호).
    code_blocks: Vec<String>,
    code_owner: Vec<(usize, usize)>,
    /// [+] 첨부 메뉴 · 미리보기 중인 첨부 번호 · 미리보기 캐시(번호 · 이미지 · 안내 글).
    attach_menu: ContextMenu,
    preview: Option<usize>,
    preview_cache: Option<(usize, Option<Rc<IconImage>>, String)>,
    /// 마지막 그리기의 Auto 값(스위치 클릭 → 반대로).
    auto_now: bool,
    /// 분할 창 모드(머리 줄 = 세션 제목 + [≡][+]) · 마지막 그리기의 세션 목록(팝업 항목).
    side_mode: bool,
    side_sessions: Vec<(String, String, Provider)>,
    /// 프로필 목록 행의 전체 글(Alt 전체 보기 말풍선 · 11-11 "버튼에 가려 못 본다").
    p_rows: Vec<String>,
    /// ★ 표시 레벨(사용자 11-12): false = basic(도구 호출/성공 결과 줄 숨김) · true = 상세 · 깜빡임 위상 · 마지막 busy.
    detail: bool,
    /// 답 글의 줄 번호를 누를 수 있게(설정 `ai.line_links`).
    line_links: bool,
    /// 마지막으로 그린 대본 글 폭(표 열 폭 계산용).
    text_w: i32,
    /// 코드 상자의 긴 줄을 상자 폭에서 접는다(코드 상자 머리 버튼 · 꺼짐 = 상자 폭에서 자름).
    code_wrap: bool,
    blink: bool,
    busy_last: bool,
    /// 대기 풀 영역(휠 판정) · 첫 보이는 줄 · 전체 줄 수.
    queue_rect: Rect,
    queue_top: usize,
    queue_len: usize,
    /// 마지막 그리기의 모델 선택지 · 현재 모델 · 노력도(칩 팝업용).
    chip_models: Vec<(String, String)>,
    model_now: String,
    effort_now: String,
    /// ★ 대본 글자 단위 선택(드래그 · 사용자 11-11 "드래그로 선택·복사" · 11-11 저녁 결정 = 글자 단위): (평면 줄, 글자) 앵커·초점.
    ///   누른/끄는 점은 (줄, x px)로 두고 **다음 그리기**에서 글자 자리로 푼다(x → 글자는 글꼴 폭이 필요 · `resolve_col`).
    sel: Option<((usize, usize), (usize, usize))>,
    drag_from: Option<(usize, i32)>,
    drag_to: Option<(usize, i32)>,
    dragging: bool,
    /// ★ 더블클릭한 점(평면 줄 · x px · 사용자 11-13 "더블클릭시 선택"): 다음 그리기에서 그 자리의 **낱말**을 선택으로 푼다.
    word_pick: Option<(usize, i32)>,
    /// 대본에서 마지막으로 누른 때·점(더블클릭 판정 — 이 앱의 호스트는 `InputEvent::DoubleClick`을 만들지 않는다 · 컨트롤이 스스로
    /// `ui.dblclick_ms`로 판정하는 관례) · 간격(ms).
    last_down: Option<(std::time::Instant, Point)>,
    dblclick_ms: u128,
    /// ★ 보낸 프롬프트 기록(오래된 것부터 · 사용자 11-13): 작성 상자 1행 1열에서 ↑ = 앞 기록 · 끝에서 ↓ = 다음 기록.
    /// `hist_at` = 지금 보이는 기록 자리(없으면 새 글) · `hist_draft` = 기록을 보기 전에 쓰던 글(마지막 기록에서 ↓ = 되돌린다).
    /// 메모리에만 둔다(디스크에 쓰지 않는다 = 프롬프트에 든 민감한 글이 남지 않게).
    hist: Vec<String>,
    hist_at: Option<usize>,
    hist_draft: Option<String>,
    line_pos: Vec<(usize, i32, i32)>,
    /// 코드 블록 아이콘 버튼 틴트 캐시(종류 · 색).
    icon_cache: RefCell<Vec<(u8, Color, Rc<IconImage>)>>,
    transcript: Rect,
    composer_rect: Rect,
    scroll_y: i32,
    stick_bottom: bool,
    /// 작성 상자 최대 줄(설정 `ai.composer_max_lines` · 사용자 11-11).
    max_lines: i32,
    /// 마지막 마우스 위치(휠을 작성 상자/대본 중 어디로 보낼지 · 사용자 11-11).
    mouse: Point,
    bars: ScrollBars,
    content_h: i32,
    /// `/` 팝업(후보 인덱스 · 선택).
    slash: Vec<usize>,
    slash_sel: usize,
    slash_rect: Rect,
    // 프로필 페이지
    p_name: TextBox,
    p_url: TextBox,
    p_ws: TextBox,
    /// 모델 · 노력도(칩 → 큰 팝업 · 사용자 11-11 "콤보로") · 편집 중 프로필이 조회한 모델 목록.
    p_model: String,
    p_effort: String,
    p_models: Vec<String>,
    /// 모델별 노력도(프로필 `efforts` · 폼은 보여 주지 않고 그대로 들고 있다가 저장 때 되돌려 준다 · T-486).
    p_efforts: String,
    /// 고급(기본 URL · 워크스페이스) 펼침.
    p_adv: bool,
    provider: Provider,
    picker: Option<(Btn, Picker)>,
    lh: i32,
    /// 마지막 그리기의 표면(창) 크기 — 고르기 팝업은 뷰 영역이 아니라 **창 안**에 놓는다(11-16 · `picker_host`).
    surface: Option<(i32, i32)>,
    p_key: TextBox,
    /// 인증 = WIF(110 §14-5) · 아래 다섯 상자.
    p_wif: bool,
    p_issuer: TextBox,
    p_client: TextBox,
    p_rule: TextBox,
    p_org: TextBox,
    p_sa: TextBox,
    p_editing: Option<String>,
    p_has_key: bool,
    /// 필수값 점검 결과(비면 없음 · 버튼 아래 경고색).
    form_err: String,
}

impl Default for AiView {
    fn default() -> Self {
        let mut composer = TextBox::new(tf(Msg::AiComposerHint, &["Claude"])).with_multiline();
        composer.set_wrap(true);
        composer.set_line_numbers(false);
        composer.set_gutter_marks(false);
        composer.set_minimap(false);
        composer.set_popup_deferred(true);
        composer.set_idle_caret(true);
        let tb = |ph: &str| {
            let mut b = TextBox::new(ph);
            b.set_popup_deferred(true);
            b
        };
        let mut p_key = tb("sk-ant-…");
        p_key.set_masked(true);
        AiView {
            bounds: Rect::default(),
            scale: 1.0,
            page: Page::Chat,
            composer,
            actions: Vec::new(),
            hover: None,
            pressed: None,
            buttons: Vec::new(),
            file_links: Vec::new(),
            lines: Vec::new(),
            lens: Vec::new(),
            mcodes: Vec::new(),
            lines_dirty: true,
            cache_sid: String::new(),
            stash: Vec::new(),
            stash_cap: 6,
            cache_w: 0,
            code_blocks: Vec::new(),
            code_owner: Vec::new(),
            attach_menu: ContextMenu::new(),
            preview: None,
            preview_cache: None,
            auto_now: false,
            side_mode: false,
            side_sessions: Vec::new(),
            p_rows: Vec::new(),
            detail: false,
            code_wrap: false,
            line_links: true,
            text_w: 0,
            blink: true,
            busy_last: false,
            queue_rect: Rect::new(0, 0, 0, 0),
            queue_top: 0,
            queue_len: 0,
            chip_models: Vec::new(),
            model_now: String::new(),
            effort_now: String::new(),
            sel: None,
            drag_from: None,
            drag_to: None,
            dragging: false,
            word_pick: None,
            last_down: None,
            dblclick_ms: 400,
            hist: Vec::new(),
            hist_at: None,
            hist_draft: None,
            line_pos: Vec::new(),
            icon_cache: RefCell::new(Vec::new()),
            transcript: Rect::default(),
            composer_rect: Rect::default(),
            max_lines: 8,
            mouse: Point { x: 0, y: 0 },
            scroll_y: 0,
            stick_bottom: true,
            bars: ScrollBars::new(),
            content_h: 0,
            slash: Vec::new(),
            slash_sel: 0,
            slash_rect: Rect::default(),
            p_name: tb("name"),
            p_url: tb(super::DEFAULT_BASE_URL),
            p_ws: tb("wrkspc_… (optional)"),
            p_model: super::DEFAULT_MODEL.to_string(),
            p_effort: super::DEFAULT_EFFORT.to_string(),
            p_models: Vec::new(),
            p_efforts: String::new(),
            p_adv: false,
            provider: Provider::Claude,
            picker: None,
            lh: 16,
            surface: None,
            p_key,
            p_wif: false,
            p_issuer: tb("https://login.microsoftonline.com/<tenant>/v2.0"),
            p_client: tb("client id (public client, PKCE)"),
            p_rule: tb("fdrl_…"),
            p_org: tb("organization UUID"),
            p_sa: tb("svac_…"),
            p_editing: None,
            p_has_key: false,
            form_err: String::new(),
        }
    }
}

impl AiView {
    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        if (scale - self.scale).abs() > f32::EPSILON {
            for tb in self.boxes_mut() {
                tb.set_scale(scale);
            }
        }
        self.scale = scale;
        self.attach_menu.set_scale(scale);
    }

    fn boxes_mut(&mut self) -> Vec<&mut TextBox> {
        vec![
            &mut self.composer,
            &mut self.p_name,
            &mut self.p_url,
            &mut self.p_ws,
            &mut self.p_key,
            &mut self.p_issuer,
            &mut self.p_client,
            &mut self.p_rule,
            &mut self.p_org,
            &mut self.p_sa,
        ]
    }

    pub(crate) fn page(&self) -> Page {
        self.page
    }

    pub(crate) fn show_page(&mut self, p: Page) {
        self.page = p;
        self.hover = None;
        self.pressed = None;
        self.buttons.clear();
        self.file_links.clear();
        // ★ 포커스는 그 페이지의 상자 하나만(11-14 결함): 프로필 폼으로 갈 때 작성 상자의 포커스를 풀지 않아, 폼에서 친 글자
        //   (**API 키 포함**)가 포커스된 상자 전부 = 작성 상자에도 평문으로 들어갔다(협업 V1 관찰). 페이지를 바꾸면 전부 풀고
        //   대화 페이지만 작성 상자에 준다.
        for tb in self.boxes_mut() {
            tb.set_focused(false);
        }
        if p == Page::Chat {
            self.composer.set_focused(true);
        }
    }

    /// 워크스페이스 id 칸에 포커스(조직 범위 키 안내 · 11-11).
    pub(crate) fn focus_workspace(&mut self) {
        for (i, tb) in self.boxes_mut().into_iter().enumerate() {
            tb.set_focused(i == 3);
        }
    }

    /// [검증] 뒤 받은 모델별 노력도를 폼에 반영(보이지 않는 값 · 저장 때 프로필로 되돌아간다 · T-486).
    pub(crate) fn set_efforts(&mut self, line: &str) {
        self.p_efforts = line.to_string();
    }

    /// [검증] 뒤 조회한 모델 목록을 폼에 반영(모델 팝업 선택지).
    pub(crate) fn set_models(&mut self, models: Vec<String>) {
        self.p_models = models;
    }

    /// 워크스페이스 자동 보정 뒤 폼의 칸을 맞춘다.
    pub(crate) fn set_workspace(&mut self, ws: &str) {
        self.p_ws.set_text(ws);
        self.p_adv = true;
    }

    /// 편집 중인 기존 프로필 이름(새 프로필이면 None).
    pub(crate) fn editing_name(&self) -> Option<&str> {
        self.p_editing.as_deref()
    }

    /// 프로필 편집 폼 채우기(None = 새 프로필).
    pub(crate) fn edit_profile(&mut self, p: Option<&Profile>, has_key: bool) {
        if self.page != Page::ProfileEdit {
            self.show_page(Page::ProfileEdit);
        }
        let p = p.cloned().unwrap_or_else(|| Profile::new(""));
        self.p_editing = (!p.name.is_empty()).then(|| p.name.clone());
        self.p_name.set_text(&p.name);
        self.p_url.set_text(&p.base_url);
        self.p_ws.set_text(&p.workspace);
        self.p_model = p.model.clone();
        self.p_effort = p.effort.clone();
        self.p_models = p.models.clone();
        self.p_efforts = p.efforts.clone();
        // 고급은 기본값과 다를 때만 펼친다(보통 손댈 일 없음).
        self.p_adv = p.base_url != super::DEFAULT_BASE_URL || !p.workspace.is_empty();
        self.p_key.set_text("");
        // ★ 저장된 키가 있으면 칸에 ●●●●(저장됨)을 보여 "채워져 있음"을 알린다(사용자 11-11) — 비워 두면 그대로 유지.
        self.p_key.set_placeholder(if has_key {
            t(Msg::AiKeyStoredMask).to_string()
        } else {
            "sk-ant-…".to_string()
        });
        self.p_wif = p.wif.is_some();
        let w = p.wif.clone().unwrap_or_default();
        self.p_issuer.set_text(&w.issuer);
        self.p_client.set_text(&w.client_id);
        self.p_rule.set_text(&w.rule_id);
        self.p_org.set_text(&w.org_id);
        self.p_sa.set_text(&w.service_account);
        self.p_has_key = has_key;
        self.form_err.clear();
        for tb in self.boxes_mut() {
            tb.set_focused(false);
        }
        self.p_name.set_focused(true);
    }

    /// ★ 필수값·형식 점검(사용자 11-11) → 첫 문제 (상자 번호 = `boxes_mut` 순서 · 안내 글). 이름 규칙 = 볼트 비밀 이름 규칙.
    fn form_check(&self) -> Option<(usize, String)> {
        let name = self.p_name.text().trim().to_string();
        if name.is_empty() {
            return Some((1, tf(Msg::AiRequired, &[t(Msg::AiFieldName)])));
        }
        if !super::profile_name_ok(&name) {
            return Some((1, t(Msg::AiNameRule).to_string()));
        }
        let url = self.p_url.text().trim().to_string();
        if !(url.is_empty() || url.starts_with("https://") || url.starts_with("http://")) {
            return Some((2, t(Msg::AiUrlRule).to_string()));
        }
        let ws = self.p_ws.text().trim().to_string();
        if !(ws.is_empty() || ws == "default" || ws.starts_with("wrkspc_")) {
            return Some((3, t(Msg::AiWorkspaceRule).to_string()));
        }
        if self.p_wif {
            for (i, (tb, label)) in [
                (&self.p_issuer, Msg::AiFieldIssuer),
                (&self.p_client, Msg::AiFieldClientId),
                (&self.p_rule, Msg::AiFieldRule),
                (&self.p_org, Msg::AiFieldOrg),
                (&self.p_sa, Msg::AiFieldSa),
            ]
            .into_iter()
            .enumerate()
            {
                if tb.text().trim().is_empty() {
                    return Some((5 + i, tf(Msg::AiRequired, &[t(label)])));
                }
            }
        } else if !self.p_has_key && self.p_key.text().trim().is_empty() {
            return Some((4, tf(Msg::AiRequired, &[t(Msg::AiFieldKey)])));
        }
        None
    }

    /// 점검 통과면 `true` · 아니면 안내 글 + 문제 상자에 포커스(고급 칸이면 펼친다).
    fn form_ok(&mut self) -> bool {
        match self.form_check() {
            None => {
                self.form_err.clear();
                true
            }
            Some((i, msg)) => {
                self.form_err = msg;
                if i == 2 || i == 3 {
                    self.p_adv = true;
                }
                for (j, tb) in self.boxes_mut().into_iter().enumerate() {
                    tb.set_focused(j == i);
                }
                false
            }
        }
    }

    fn form_profile(&self) -> (Profile, Option<String>) {
        let mut p = Profile::new(self.p_name.text().trim());
        let url = self.p_url.text().trim().to_string();
        if !url.is_empty() {
            p.base_url = url;
        }
        p.workspace = self.p_ws.text().trim().to_string();
        if !self.p_model.trim().is_empty() {
            p.model = self.p_model.trim().to_string();
        }
        if !self.p_effort.trim().is_empty() {
            p.effort = self.p_effort.trim().to_string();
        }
        p.models = self.p_models.clone();
        p.efforts = self.p_efforts.clone();
        if self.p_wif {
            p.wif = Some(Wif {
                issuer: self.p_issuer.text().trim().to_string(),
                client_id: self.p_client.text().trim().to_string(),
                rule_id: self.p_rule.text().trim().to_string(),
                org_id: self.p_org.text().trim().to_string(),
                service_account: self.p_sa.text().trim().to_string(),
                scope: String::new(),
            });
            return (p, None);
        }
        let key = self.p_key.text().trim().to_string();
        (p, (!key.is_empty()).then_some(key))
    }

    /// 작성 상자 안내 글을 탭 제공자 이름으로(협업 V1 관찰 · 11-11).
    pub(crate) fn set_side_mode(&mut self, on: bool) {
        self.side_mode = on;
    }

    /// 선택한 대본 글(복사용 · 첫/끝 줄은 글자 경계까지 · 중간 줄은 통째) — 없으면 None.
    ///
    /// ★ 표(T-493 · 11-20): 선택이 **여러 화면 줄**에 걸치면 표는 **행 단위**로 낸다 — 걸친 행마다 한 줄 · 칸은 탭 · 접힌 칸 글은
    /// 다시 이어서(종전 = 화면 줄마다 한 줄이라 칸 글이 줄마다 끊겨 붙여넣은 표가 깨졌다). 행의 일부만 걸쳐도 그 행 전체.
    /// 한 화면 줄 안의 선택은 종전대로 글자 경계까지(칸 안의 낱말 복사).
    pub(crate) fn selection_text(&self) -> Option<String> {
        let (a, b) = self.sel_ordered()?;
        let flat: Vec<&Line> = self.lines.iter().flatten().collect();
        let last = flat.len().checked_sub(1)?;
        let (la, lb) = (a.0.min(last), b.0.min(last));
        let mut out = Vec::new();
        let mut skip_to = 0usize;
        for (f, l) in flat.iter().enumerate().take(lb + 1).skip(la) {
            if f < skip_to {
                continue;
            }
            if la != lb {
                if let Some((s0, e0)) = table_row_span(&flat, f) {
                    out.push(table_row_text(&flat[s0..e0]));
                    skip_to = e0;
                    continue;
                }
            }
            let n = l.text.chars().count();
            let c0 = if f == la { a.1.min(n) } else { 0 };
            let c1 = if f == lb { b.1.min(n) } else { n };
            out.push(
                l.text
                    .chars()
                    .skip(c0)
                    .take(c1.saturating_sub(c0))
                    .collect::<String>(),
            );
        }
        let s = out.join("\n");
        (!s.is_empty()).then_some(s)
    }

    /// 선택 범위를 (앞, 뒤) 순서로.
    fn sel_ordered(&self) -> Option<((usize, usize), (usize, usize))> {
        let (a, b) = self.sel?;
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    /// 줄 글 · 줄 x → 점 x에 가장 가까운 글자 경계(접두 폭 이진 탐색 · 글꼴은 호출자가 고른다).
    fn col_at(dc: &mut dyn DrawCtx, text: &str, lx: i32, px: i32) -> usize {
        let chars: Vec<char> = text.chars().collect();
        if px <= lx || chars.is_empty() {
            return 0;
        }
        let width =
            |dc: &mut dyn DrawCtx, k: usize| dc.text_width(&chars[..k].iter().collect::<String>());
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if lx + width(dc, mid) <= px {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo < chars.len() {
            let (w0, w1) = (width(dc, lo), width(dc, lo + 1));
            if px - (lx + w0) > (w1 - w0) / 2 {
                return lo + 1;
            }
        }
        lo
    }

    /// 표 블록(이어진 표 줄)의 범위 [시작, 끝) — `li`가 든 블록.
    fn table_block(ls: &[Line], li: usize) -> (usize, usize) {
        let is = |k: &LineKind| {
            matches!(
                k,
                LineKind::TableHead | LineKind::TableRow | LineKind::TableCont
            )
        };
        let mut s0 = li;
        while s0 > 0 && is(&ls[s0 - 1].kind) {
            s0 -= 1;
        }
        let mut e0 = li;
        while e0 < ls.len() && is(&ls[e0].kind) {
            e0 += 1;
        }
        (s0, e0)
    }

    /// 표 블록의 열 폭(칸 글 폭 + 간격의 최댓값 · 대본 폭 `w`보다 넓으면 넓은 열부터 줄인다) — 그리기·선택이 같이 쓴다.
    fn table_widths(&self, dc: &mut dyn DrawCtx, rows: &[Line], w: i32) -> Vec<i32> {
        let gap = self.s(14.0);
        let mut cols: Vec<i32> = Vec::new();
        for q in rows {
            let bold = q.kind == LineKind::TableHead;
            if bold {
                dc.select_font(FontSlot::Base, true);
            }
            for (ci, cell) in q.text.split('\t').enumerate() {
                // 접힌 조각 끝의 빈칸(다시 잇기용 · T-493)은 폭에 넣지 않는다.
                let cw = dc.text_width(cell.trim_end()) + gap;
                if ci < cols.len() {
                    cols[ci] = cols[ci].max(cw);
                } else {
                    cols.push(cw);
                }
            }
            if bold {
                dc.select_font(FontSlot::Base, false);
            }
        }
        let avail = (w - self.s(8.0)).max(self.s(60.0));
        let min_w = self.s(36.0);
        let mut guard = 0;
        while cols.iter().sum::<i32>() > avail && guard < 4000 {
            guard += 1;
            let Some((mi, mw)) = cols.iter().copied().enumerate().max_by_key(|x| x.1) else {
                break;
            };
            if mw <= min_w {
                break;
            }
            cols[mi] = (mw - self.s(4.0)).max(min_w);
        }
        cols
    }

    /// 표 줄(칸을 탭으로 이은 글)의 글자 번호 `c` → 화면 x(열 배치 기준 · 칸 안에서는 글 폭 · 칸 폭을 넘지 않는다).
    fn table_x_of(dc: &mut dyn DrawCtx, text: &str, cols: &[i32], lx: i32, c: usize) -> i32 {
        let mut cx = lx;
        let mut seen = 0usize;
        for (ci, cell) in text.split('\t').enumerate() {
            let n = cell.chars().count();
            let cw = cols.get(ci).copied().unwrap_or(0);
            if c <= seen + n {
                let pre: String = cell.chars().take(c - seen).collect();
                return cx + dc.text_width(&pre).min(cw.max(0));
            }
            // 탭 한 글자를 넘어간다.
            seen += n + 1;
            cx += cw;
        }
        cx
    }

    /// 표 줄에서 점 x → 글자 번호(그 칸 안의 가장 가까운 글자 경계).
    fn table_col_at(dc: &mut dyn DrawCtx, text: &str, cols: &[i32], lx: i32, px: i32) -> usize {
        let mut cx = lx;
        let mut seen = 0usize;
        let cells: Vec<&str> = text.split('\t').collect();
        for (ci, cell) in cells.iter().enumerate() {
            let n = cell.chars().count();
            let cw = cols.get(ci).copied().unwrap_or(0);
            if px < cx + cw || ci + 1 == cells.len() {
                return seen + Self::col_at(dc, cell, cx, px).min(n);
            }
            seen += n + 1;
            cx += cw;
        }
        seen
    }

    /// 줄 종류 → 글 시작 x · 굵은 글꼴 여부(그릴 때와 같은 규칙).
    fn line_x(kind: &LineKind, x: i32, code_x: i32) -> (i32, bool) {
        match kind {
            LineKind::Code | LineKind::Result | LineKind::ResultErr | LineKind::CodeHead(_) => {
                (code_x, false)
            }
            LineKind::Head | LineKind::Role => (x, true),
            _ => (x, false),
        }
    }

    /// 평면 줄 번호 · 점 x → 글자 자리(그릴 때만 · 글꼴 폭).
    fn resolve_col(
        &self,
        dc: &mut dyn DrawCtx,
        flat: usize,
        px: i32,
        x: i32,
        code_x: i32,
    ) -> usize {
        let Some(l) = self.lines.iter().flatten().nth(flat) else {
            return 0;
        };
        // 표 줄 = 열 배치 기준(그릴 때와 같은 열 폭).
        if matches!(
            l.kind,
            LineKind::TableHead | LineKind::TableRow | LineKind::TableCont
        ) {
            let mut base = 0usize;
            for ls in &self.lines {
                if flat < base + ls.len() {
                    let li = flat - base;
                    let (bs, be) = Self::table_block(ls, li);
                    let head = l.kind == LineKind::TableHead;
                    let cols = self.table_widths(dc, &ls[bs..be], self.text_w);
                    if head {
                        dc.select_font(FontSlot::Base, true);
                    }
                    let c = Self::table_col_at(dc, &l.text, &cols, x, px);
                    if head {
                        dc.select_font(FontSlot::Base, false);
                    }
                    return c;
                }
                base += ls.len();
            }
            return 0;
        }
        let (lx, bold) = Self::line_x(&l.kind, x, code_x);
        if bold {
            dc.select_font(FontSlot::Base, true);
        }
        let c = Self::col_at(dc, &l.text, lx, px);
        if bold {
            dc.select_font(FontSlot::Base, false);
        }
        c
    }

    /// 대본 안 점 → 평면 줄 번호(그린 줄 기준 · 위/아래 밖이면 첫/끝 줄).
    fn line_at(&self, p: Point) -> Option<usize> {
        if self.line_pos.is_empty() || !self.transcript.contains(p) {
            return None;
        }
        if let Some((i, _, _)) = self
            .line_pos
            .iter()
            .find(|(_, y, h)| p.y >= *y && p.y < y + h)
        {
            return Some(*i);
        }
        if p.y < self.line_pos[0].1 {
            return Some(self.line_pos[0].0);
        }
        self.line_pos.last().map(|(i, _, _)| *i)
    }

    /// 더블클릭 간격(설정 `ui.dblclick_ms`).
    pub(crate) fn set_dblclick_ms(&mut self, ms: u128) {
        self.dblclick_ms = ms.max(1);
    }

    pub(crate) fn set_max_lines(&mut self, n: i32) {
        self.max_lines = n.clamp(1, 60);
    }

    pub(crate) fn set_provider(&mut self, p: Provider) {
        self.provider = p;
        self.composer
            .set_placeholder(tf(Msg::AiComposerHint, &[p.title()]));
    }

    /// 줄 캐시를 버린다(다음 그리기에서 다시 배치).
    fn clear_lines(&mut self) {
        self.lines.clear();
        self.lens.clear();
        self.mcodes.clear();
        self.lines_dirty = true;
    }

    /// 지금 줄 캐시를 그 세션 이름으로 치워 둔다(상한을 넘으면 가장 오래된 것부터 버린다).
    fn stash_lines(&mut self) {
        if self.stash_cap == 0 || self.cache_sid.is_empty() || self.lines.is_empty() {
            return;
        }
        let sid = self.cache_sid.clone();
        self.stash.retain(|s| s.sid != sid);
        self.stash.push(LayoutStash {
            sid,
            w: self.cache_w,
            detail: self.detail,
            code_wrap: self.code_wrap,
            lines: std::mem::take(&mut self.lines),
            lens: std::mem::take(&mut self.lens),
            mcodes: std::mem::take(&mut self.mcodes),
        });
        while self.stash.len() > self.stash_cap {
            self.stash.remove(0);
        }
        self.lines_dirty = true;
    }

    /// 치워 둔 줄 캐시를 꺼낸다(배치 조건이 달라졌으면 버린다).
    fn unstash_lines(&mut self, sid: &str) {
        let Some(p) = self.stash.iter().position(|s| s.sid == sid) else {
            return;
        };
        let s = self.stash.remove(p);
        if s.w == self.cache_w && s.detail == self.detail && s.code_wrap == self.code_wrap {
            self.lines = s.lines;
            self.lens = s.lens;
            self.mcodes = s.mcodes;
            self.lines_dirty = true;
        }
    }

    /// 세션별 줄 배치 캐시 상한(설정 `ai.layout_cache_sessions` · 0 = 끔).
    pub(crate) fn set_layout_cache(&mut self, n: usize) {
        self.stash_cap = n.min(32);
        while self.stash.len() > self.stash_cap {
            self.stash.remove(0);
        }
    }

    pub(crate) fn reset(&mut self) {
        // 보던 세션의 줄은 치워 둔다(같은 세션으로 돌아오면 다시 배치하지 않는다 · 메시지별 열쇠로 다시 확인).
        self.stash_lines();
        self.clear_lines();
        self.scroll_y = 0;
        self.stick_bottom = true;
        self.hover = None;
        self.pressed = None;
    }

    /// ★ 시계 틱(이벤트 루프 · 사용자 11-11 "작성 상자 스크롤바가 항상 표시"): 작성 상자·프로필 상자·대본 스크롤바의 자동 숨김은
    ///   이 틱이 있어야 진행된다(nexa-ctl `ScrollBars::tick` · 전역 `ui.scrollbars`를 따른다).
    /// 표시 레벨(바뀌면 줄 캐시를 버린다).
    /// 대본 끌기 선택·스크롤바 끌기 중인가 — 호스트가 영역 밖의 이동·놓기도 이 뷰로 보낸다(사용자 11-12).
    /// ★ 11-19(사용자 "프롬프트 상자에서 누르고 영역 밖에서 놓으면 눌린 상태로 남는다"): **입력 상자의 끌기**(작성 상자 · 프로필 상자)도
    /// 센다 — 빠져 있어서 밖에서 놓은 MouseUp이 이 뷰에 오지 않았다(분할 창은 앱의 포인터 캡처 표 밖이라 여기가 유일한 길).
    pub(crate) fn drag_active(&self) -> bool {
        self.dragging
            || self.bars.is_dragging()
            || [
                &self.composer,
                &self.p_name,
                &self.p_url,
                &self.p_ws,
                &self.p_key,
                &self.p_issuer,
                &self.p_client,
                &self.p_rule,
                &self.p_org,
                &self.p_sa,
            ]
            .iter()
            .any(|b| b.is_dragging())
    }

    pub(crate) fn set_line_links(&mut self, on: bool) {
        self.line_links = on;
    }

    pub(crate) fn set_detail(&mut self, on: bool) {
        if self.detail != on {
            self.detail = on;
            self.clear_lines();
        }
    }

    pub(crate) fn tick(&mut self, now_ms: u64) -> bool {
        let mut r = false;
        for b in self.boxes_mut() {
            r |= b.tick(now_ms);
        }
        r |= self.bars.tick(now_ms);
        // ★ 진행 중 깜빡임(단계 ①②③ · 요청 줄 경과 시간 갱신 · 11-12): 500 ms 위상 · 턴이 돌 때만 다시 그린다.
        let b = (now_ms / 500).is_multiple_of(2);
        if b != self.blink {
            self.blink = b;
            if self.busy_last {
                r = true;
            }
        }
        // ★ 드래그 선택 자동 스크롤(사용자 11-11): 끄는 중 포인터가 대본 위/아래 밖이면 그쪽으로 조금씩 넘기고 끝 줄을 따라간다.
        if self.dragging && !self.transcript.is_empty() {
            let tr = self.transcript;
            let step = (self.lh.max(12) * 2).max(8);
            let max_scroll = (self.content_h - tr.h).max(0);
            let dy = if self.mouse.y < tr.y {
                -step
            } else if self.mouse.y >= tr.bottom() {
                step
            } else {
                0
            };
            if dy != 0 {
                let ny = (self.scroll_y + dy).clamp(0, max_scroll);
                if ny != self.scroll_y {
                    self.scroll_y = ny;
                    self.stick_bottom = false;
                    r = true;
                }
                let q = self.clamp_to_transcript(self.mouse);
                if let Some(to) = self.line_at(q) {
                    self.drag_to = Some((to, self.mouse.x));
                    r = true;
                }
            }
        }
        r
    }

    /// 점을 대본 사각형 안(세로)으로 — 밖으로 끌 때 가장자리 줄을 잡기 위해.
    fn clamp_to_transcript(&self, p: Point) -> Point {
        let tr = self.transcript;
        Point {
            x: p.x,
            y: p.y.clamp(tr.y, (tr.bottom() - 1).max(tr.y)),
        }
    }

    pub(crate) fn take_actions(&mut self) -> Vec<ViewAction> {
        std::mem::take(&mut self.actions)
    }

    pub(crate) fn reset_scroll_to_bottom(&mut self) {
        self.stick_bottom = true;
    }

    pub(crate) fn textbox_mut(&mut self) -> &mut TextBox {
        if self.page != Page::Chat {
            for tb in [
                &mut self.p_name,
                &mut self.p_url,
                &mut self.p_ws,
                &mut self.p_key,
                &mut self.p_issuer,
                &mut self.p_client,
                &mut self.p_rule,
                &mut self.p_org,
                &mut self.p_sa,
            ] {
                if tb.is_focused() {
                    return tb;
                }
            }
        }
        &mut self.composer
    }

    /// 고르기 팝업이 놓일 수 있는 영역 = 창 전체(표면 크기를 모르면 뷰 영역) — 팝업 층에 그리고 열려 있는 동안 사건도 뷰가 먼저
    /// 받으므로 뷰 밖으로 나가도 된다(활동 패널의 팝업과 같은 규칙 · 11-16 "편집기 옆 창은 낮아서 모델 팝업이 위·아래 어디에도
    /// 안 들어가 칩을 덮었다").
    fn picker_host(&self) -> Rect {
        match self.surface {
            Some((w, h)) if w > 0 && h > 0 => Rect::new(0, 0, w, h),
            _ => self.bounds,
        }
    }

    pub(crate) fn popup_open(&self) -> bool {
        self.composer.popup_open()
            || !self.slash.is_empty()
            || self.picker.is_some()
            || self.attach_menu.is_open()
            || self.preview.is_some()
    }

    pub(crate) fn set_focused(&mut self, on: bool) {
        if self.page == Page::Chat {
            self.composer.set_focused(on);
        } else if !on {
            for tb in self.boxes_mut() {
                tb.set_focused(false);
            }
        }
    }

    /// 작성 상자 글(세션별 초안 보존 · 11-12).
    pub(crate) fn composer_text(&self) -> String {
        self.composer.text()
    }
    pub(crate) fn set_composer_text(&mut self, s: &str) {
        self.composer.set_text(s);
        self.update_slash();
    }

    fn s(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn update_slash(&mut self) {
        let text = self.composer.text();
        self.slash.clear();
        if text.starts_with('/') && !text.contains('\n') && !text.contains(' ') {
            let q = text.to_lowercase();
            self.slash = SLASH
                .iter()
                .enumerate()
                .filter(|(_, (n, _, _))| n.starts_with(&q))
                .map(|(i, _)| i)
                .collect();
            if self.slash.len() == 1 && SLASH[self.slash[0]].0 == text {
                // 정확히 일치 — 팝업은 두되 Enter가 명령을 보낸다.
            }
            self.slash_sel = self.slash_sel.min(self.slash.len().saturating_sub(1));
        }
    }

    /// ★ 조합 중 음절을 보내기 앞에서 확정한다(사용자 11-15 "접속 정보 확인 → '인'이 빠진 채 전송되고 입력란에 남는다" · 맥·Windows):
    ///   이 뷰가 Enter를 가로채 작성 상자에는 키가 가지 않으므로 상자가 스스로 확정할 기회가 없었다. 앱 조합(맥 한글) =
    ///   조합기를 비워 본문에 넣는다 · 시스템 IME = 조합 글을 본문에 넣는다 — 뒤따라 오는 같은 확정은 상자가 한 번 버린다(nexa-ctl `TextBox::commit_preedit` · 11-16).
    fn settle_composition(&mut self) {
        let mut inv = Invalidations::default();
        if !self.composer.commit_composition(&mut inv) {
            let _ = self.composer.commit_preedit(&mut inv);
        }
    }

    fn submit(&mut self) {
        self.settle_composition();
        let text = self.composer.text();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.starts_with('/') {
            self.actions.push(ViewAction::Slash(trimmed.to_string()));
        } else {
            self.actions.push(ViewAction::Send(trimmed.to_string()));
        }
        // 기록(같은 글을 연달아 보내면 한 번만 · 상한 200).
        let sent = trimmed.to_string();
        if self.hist.last() != Some(&sent) {
            self.hist.push(sent);
            if self.hist.len() > 200 {
                self.hist.remove(0);
            }
        }
        self.hist_at = None;
        self.hist_draft = None;
        self.composer.set_text("");
        self.slash.clear();
        self.stick_bottom = true;
    }

    /// ★ 앞 기록으로(1행 1열에서 ↑): 처음 들어갈 때 쓰던 글을 임시로 보관한다 · 캐럿은 맨 앞(↑를 이어 누르면 계속 거슬러 간다).
    /// 기록이 없으면 false(키는 상자가 처리).
    fn hist_prev(&mut self) -> bool {
        let idx = match self.hist_at {
            None => {
                let Some(last) = self.hist.len().checked_sub(1) else {
                    return false;
                };
                self.hist_draft = Some(self.composer.text());
                last
            }
            // 가장 오래된 기록 = 더 갈 곳이 없다(그대로).
            Some(0) => return true,
            Some(i) => i - 1,
        };
        self.hist_at = Some(idx);
        let text = self.hist[idx].clone();
        self.composer.set_text(&text);
        let mut inv = Invalidations::default();
        self.composer.select_range(0, 0, &mut inv);
        self.update_slash();
        true
    }

    /// ★ 다음 기록으로(마지막 행 마지막 칸에서 ↓): 마지막 기록에서 한 번 더 = 보관해 둔 쓰던 글을 되돌린다(유실 없음).
    /// 기록을 보는 중이 아니면 false. 캐럿은 끝(↓를 이어 누르면 계속 내려간다).
    fn hist_next(&mut self) -> bool {
        let Some(i) = self.hist_at else {
            return false;
        };
        if i + 1 < self.hist.len() {
            self.hist_at = Some(i + 1);
            let text = self.hist[i + 1].clone();
            self.composer.set_text(&text);
        } else {
            self.hist_at = None;
            let draft = self.hist_draft.take().unwrap_or_default();
            self.composer.set_text(&draft);
        }
        self.update_slash();
        true
    }

    /// 글자 자리 `col`(경계) 둘레의 **낱말** 범위(글자 인덱스 · 반열림) — 낱말 = 글자·숫자·`_`가 이어진 것. 경계가 낱말 끝이면
    /// 그 앞 낱말 · 낱말이 아닌 글자 위면 그 글자 하나 · 빈 자리·공백이면 None.
    fn word_bounds(text: &str, col: usize) -> Option<(usize, usize)> {
        let ch: Vec<char> = text.chars().collect();
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let at = if col < ch.len() && word(ch[col]) {
            col
        } else if col > 0 && col <= ch.len() && word(ch[col - 1]) {
            col - 1
        } else if col < ch.len() && !ch[col].is_whitespace() {
            return Some((col, col + 1));
        } else {
            return None;
        };
        let mut a = at;
        while a > 0 && word(ch[a - 1]) {
            a -= 1;
        }
        let mut b = at + 1;
        while b < ch.len() && word(ch[b]) {
            b += 1;
        }
        Some((a, b))
    }

    fn complete_slash(&mut self) -> bool {
        let Some(&i) = self.slash.get(self.slash_sel) else {
            return false;
        };
        let (name, has_arg, _) = SLASH[i];
        if has_arg {
            self.composer.set_text(&format!("{name} "));
            self.slash.clear();
            // 캐럿은 set_text 뒤 끝으로 간다(상자 규칙).
        } else {
            self.composer.set_text(name);
            self.submit();
        }
        true
    }

    fn after_box(&mut self, tb_is_composer: bool) {
        let act = if tb_is_composer {
            self.composer.take_edit_ctx()
        } else {
            self.textbox_mut().take_edit_ctx()
        };
        if let Some(a) = act {
            match a {
                nexa_ctl::EditCtxAction::Copy => {
                    let tb = self.textbox_mut();
                    if let Some(s) = tb.copy_selection() {
                        let _ = crate::clipboard::write_text(&s);
                    }
                }
                nexa_ctl::EditCtxAction::Paste => {
                    if let Some(s) = crate::clipboard::read_text() {
                        let mut inv = Invalidations::default();
                        self.textbox_mut().paste(&s, &mut inv);
                    }
                }
                nexa_ctl::EditCtxAction::Cut => {
                    let tb = self.textbox_mut();
                    if let Some(s) = tb.copy_selection() {
                        let _ = crate::clipboard::write_text(&s);
                        let mut inv = Invalidations::default();
                        tb.paste("", &mut inv);
                    }
                }
                _ => {}
            }
        }
    }

    /// 사건 — 다시 그릴 일이 있으면 true(호스트: 포인터는 뷰 영역 안일 때 · 키는 편집기 포커스일 때).
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        let mut inv = Invalidations::default();
        if self.page != Page::Chat {
            return self.on_event_profiles(ev);
        }
        // 첨부 미리보기 오버레이 = 아무 클릭/Esc로 닫기.
        if self.preview.is_some() {
            if matches!(
                *ev,
                InputEvent::MouseDown { .. }
                    | InputEvent::RightDown { .. }
                    | InputEvent::Key {
                        key: CtlKey::Escape,
                        ..
                    }
            ) {
                self.preview = None;
                self.preview_cache = None;
                return true;
            }
            return !matches!(ev, InputEvent::MouseMove { .. });
        }
        // 세션 선택 팝업(분할 창 머리 [≡]).
        if let Some((kind, p)) = &mut self.picker {
            let kind = *kind;
            match p.on_event(ev) {
                PickEvent::None | PickEvent::Redraw => return true,
                PickEvent::Effort(i) => {
                    if let Some(e) = super::EFFORTS.get(i) {
                        self.effort_now = (*e).to_string();
                        if let Some((_, p)) = &mut self.picker {
                            p.set_extra(
                                0,
                                super::picker::Extra::Effort {
                                    label: tf(Msg::AiEffortLabel, &[e]),
                                    idx: i,
                                    n: super::EFFORTS.len(),
                                },
                            );
                        }
                        self.actions.push(ViewAction::Slash(format!("/effort {e}")));
                    }
                    return true;
                }
                PickEvent::Toggle(on) => {
                    self.auto_now = on;
                    if let Some((_, p)) = &mut self.picker {
                        p.set_extra(
                            1,
                            super::picker::Extra::Toggle {
                                label: t(Msg::AiAuto).to_string(),
                                on,
                            },
                        );
                    }
                    let cmd = if on { "/auto on" } else { "/auto off" };
                    self.actions.push(ViewAction::Slash(cmd.into()));
                    return true;
                }
                PickEvent::Pick(id) => {
                    self.picker = None;
                    if kind == Btn::ModelChip {
                        self.actions.push(ViewAction::Slash(format!("/model {id}")));
                    } else if let Some(rest) = id.strip_prefix("new:") {
                        self.actions
                            .push(ViewAction::NewSession(Provider::parse(rest)));
                    } else if let Some(sid) = id.strip_prefix("s:") {
                        self.actions.push(ViewAction::OpenSession(sid.to_string()));
                    }
                    return true;
                }
                PickEvent::Close => {
                    self.picker = None;
                    // ★ 팝업을 연 그 버튼을 다시 누른 것 = 닫기만(사용자 11-16 "세션 보기를 다시 누르면 목록이 닫히도록") — 종전에는
                    //   바깥 클릭으로 닫힌 뒤 같은 클릭이 버튼에 닿아 곧바로 다시 열렸다. 그 밖의 바깥 클릭은 닫고 그대로 진행.
                    let on_opener = matches!(*ev, InputEvent::MouseDown { x, y, .. }
                        if self.buttons.iter().any(|(k, r)| *k == kind && r.contains(Point { x, y })));
                    if on_opener || !matches!(ev, InputEvent::MouseDown { .. }) {
                        return true;
                    }
                }
            }
        }
        // [+] 첨부 메뉴.
        if self.attach_menu.is_open() {
            let outside = self.attach_menu.is_outside_click(ev);
            let consumed = self.attach_menu.on_event(ev) && !outside;
            if let Some(id) = self.attach_menu.take_picked() {
                match id.as_str() {
                    "file" => self.actions.push(ViewAction::AttachFile),
                    "clip" => self.actions.push(ViewAction::AttachClipboard),
                    "grid" => self.actions.push(ViewAction::Slash("/grid".into())),
                    _ => {}
                }
                return true;
            }
            if consumed {
                return true;
            }
            if matches!(ev, InputEvent::MouseMove { .. }) {
                return false;
            }
        }
        if self.composer.popup_open() {
            self.composer.on_event(ev, &mut inv);
            self.after_box(true);
            return true;
        }
        // `/` 팝업 키.
        if !self.slash.is_empty() {
            match *ev {
                InputEvent::Key {
                    key: CtlKey::Down, ..
                } => {
                    self.slash_sel = (self.slash_sel + 1).min(self.slash.len() - 1);
                    return true;
                }
                InputEvent::Key {
                    key: CtlKey::Up, ..
                } => {
                    self.slash_sel = self.slash_sel.saturating_sub(1);
                    return true;
                }
                InputEvent::Key {
                    key: CtlKey::Escape,
                    ..
                } => {
                    self.slash.clear();
                    return true;
                }
                InputEvent::Key {
                    key: CtlKey::Enter,
                    shift: false,
                    ..
                } => {
                    self.settle_composition();
                    let text = self.composer.text();
                    if self.slash.len() == 1 && SLASH[self.slash[0]].0 == text.trim() {
                        self.submit();
                    } else {
                        self.complete_slash();
                    }
                    return true;
                }
                InputEvent::Char { c: '\t', .. } => {
                    self.complete_slash();
                    return true;
                }
                InputEvent::MouseDown { x, y, .. } if self.slash_rect.contains(Point { x, y }) => {
                    let row_h = self.s(24.0);
                    let i = ((y - self.slash_rect.y - self.s(4.0)) / row_h.max(1)) as usize;
                    if i < self.slash.len() {
                        self.slash_sel = i;
                        self.complete_slash();
                    }
                    return true;
                }
                _ => {}
            }
        }
        match *ev {
            InputEvent::MouseMove { x, y } => {
                self.mouse = Point { x, y };
                let p = Point { x, y };
                let h = self.buttons.iter().position(|(_, r)| r.contains(p));
                let mut changed = h != self.hover;
                self.hover = h;
                if self.dragging {
                    // 대본 밖(위/아래)으로 끌어도 가장자리 줄로 잡는다 — 자동 스크롤은 `tick`(사용자 11-11).
                    let q = self.clamp_to_transcript(p);
                    if let Some(to) = self.line_at(q) {
                        // 글자 자리는 다음 그리기에서(`resolve_col`).
                        self.drag_to = Some((to, x));
                        changed = true;
                    }
                }
                self.composer.on_event(ev, &mut inv);
                let (_, ny, c) = self.bars.on_event(
                    ev,
                    self.transcript,
                    self.transcript.w,
                    self.content_h.max(self.transcript.h),
                    0,
                    self.scroll_y,
                    self.scale,
                );
                if ny != self.scroll_y {
                    // 스크롤바 끌기: 바닥에 닿으면 다시 붙는다(휠과 같은 규칙 · 11-14).
                    self.scroll_y = ny;
                    self.stick_bottom = ny >= (self.content_h - self.transcript.h).max(0);
                }
                changed || c || !inv.is_empty()
            }
            InputEvent::MouseDown { x, y, .. } => {
                let p = Point { x, y };
                self.pressed = self.buttons.iter().position(|(_, r)| r.contains(p));
                if self.pressed.is_none() {
                    let (_, ny, c) = self.bars.on_event(
                        ev,
                        self.transcript,
                        self.transcript.w,
                        self.content_h.max(self.transcript.h),
                        0,
                        self.scroll_y,
                        self.scale,
                    );
                    if c {
                        if ny != self.scroll_y {
                            self.scroll_y = ny;
                            self.stick_bottom = ny >= (self.content_h - self.transcript.h).max(0);
                        }
                        return true;
                    }
                    let in_c = self.composer.bounds().contains(p);
                    self.composer.set_focused(in_c);
                    if in_c {
                        self.composer.on_event(ev, &mut inv);
                    }
                    // 대본 안 = 글자 선택 시작(끌면 범위 · 그냥 클릭 = 선택 해제).
                    self.sel = None;
                    self.drag_from = if in_c {
                        None
                    } else {
                        self.line_at(p).map(|l| (l, p.x))
                    };
                    self.drag_to = None;
                    self.dragging = self.drag_from.is_some();
                    // ★ 대본 더블클릭 = 그 자리 낱말 선택(11-13): 같은 자리(±4 px)를 `ui.dblclick_ms` 안에 다시 눌렀을 때.
                    let now = std::time::Instant::now();
                    let dbl = !in_c
                        && self.last_down.is_some_and(|(t0, q)| {
                            now.duration_since(t0).as_millis() < self.dblclick_ms
                                && (q.x - p.x).abs() <= self.s(4.0)
                                && (q.y - p.y).abs() <= self.s(4.0)
                        });
                    self.last_down = (!dbl && !in_c).then_some((now, p));
                    if dbl {
                        if let Some(l) = self.line_at(p) {
                            self.dragging = false;
                            self.drag_from = None;
                            self.word_pick = Some((l, p.x));
                        }
                    }
                }
                true
            }
            InputEvent::RightDown { x, y } => {
                if self.composer.bounds().contains(Point { x, y }) {
                    self.composer.set_focused(true);
                    self.composer.on_event(ev, &mut inv);
                }
                true
            }
            // ★ 더블클릭(11-13): 버튼 = 한 번 더 누른 것 · 작성 상자 = 상자의 낱말 선택 · 대본 = 그 자리 낱말 선택(다음 그리기에서 푼다).
            InputEvent::DoubleClick { x, y, .. } => {
                let p = Point { x, y };
                self.pressed = self.buttons.iter().position(|(_, r)| r.contains(p));
                if self.pressed.is_none() {
                    if self.composer.bounds().contains(p) {
                        self.composer.set_focused(true);
                        self.composer.on_event(ev, &mut inv);
                    } else if let Some(l) = self.line_at(p) {
                        self.dragging = false;
                        self.drag_from = None;
                        self.drag_to = None;
                        self.word_pick = Some((l, x));
                    }
                }
                true
            }
            InputEvent::MouseUp { x, y } => {
                let p = Point { x, y };
                let (_, ny, c) = self.bars.on_event(
                    ev,
                    self.transcript,
                    self.transcript.w,
                    self.content_h.max(self.transcript.h),
                    0,
                    self.scroll_y,
                    self.scale,
                );
                if ny != self.scroll_y {
                    self.scroll_y = ny;
                }
                if self.dragging {
                    self.dragging = false;
                    let q = self.clamp_to_transcript(p);
                    if let Some(to) = self.line_at(q) {
                        self.drag_to = Some((to, p.x));
                    }
                }
                if let Some(i) = self.pressed.take() {
                    if let Some((b, r)) = self.buttons.get(i).cloned() {
                        if r.contains(p) {
                            self.click(b);
                        }
                    }
                    return true;
                }
                if !c {
                    self.composer.on_event(ev, &mut inv);
                    self.after_box(true);
                }
                true
            }
            InputEvent::Wheel { .. } | InputEvent::HWheel { .. } => {
                // 작성 상자 위면 상자 안 스크롤 · 아니면 대본(종전엔 늘 대본이 먼저 움직였다 · 사용자 11-11).
                if self.composer.bounds().contains(self.mouse) {
                    self.composer.on_event(ev, &mut inv);
                    return true;
                }
                // 대기 풀 위 = 풀을 한 줄씩 굴린다(보이는 줄은 최대 `QUEUE_ROWS`).
                if self.queue_rect.contains(self.mouse) {
                    if let InputEvent::Wheel { delta, .. } = ev {
                        let max = self.queue_len.saturating_sub(QUEUE_ROWS);
                        self.queue_top = if *delta > 0 {
                            self.queue_top.saturating_sub(1)
                        } else {
                            (self.queue_top + 1).min(max)
                        };
                    }
                    return true;
                }
                let (_, ny, c) = self.bars.on_event(
                    ev,
                    self.transcript,
                    self.transcript.w,
                    self.content_h.max(self.transcript.h),
                    0,
                    self.scroll_y,
                    self.scale,
                );
                if c || ny != self.scroll_y {
                    // 위로 움직였으면 바닥 붙임은 무조건 푼다(상한 어긋남과 무관하게) · 아래로는 바닥에 닿았을 때만 다시 붙는다.
                    let up = ny < self.scroll_y;
                    self.scroll_y = ny;
                    self.stick_bottom = !up && ny >= (self.content_h - self.transcript.h).max(0);
                    return true;
                }
                self.composer.on_event(ev, &mut inv);
                true
            }
            InputEvent::Key {
                key: CtlKey::Enter,
                shift: false,
                ..
            } if self.composer.is_focused() => {
                self.submit();
                true
            }
            // ★ 프롬프트 기록(11-13): 1행 1열의 ↑ = 앞 기록(쓰던 글은 임시 보관) · 맨 끝의 ↓ = 다음 기록 → 마지막 다음 = 쓰던 글.
            //   그 밖의 자리에서는 상자의 보통 이동(첫 줄 ↑ = 줄 맨 앞 · 마지막 줄 ↓ = 줄 끝).
            InputEvent::Key {
                key: CtlKey::Up,
                shift: false,
                primary: false,
            } if self.composer.is_focused()
                && self.composer.selection().is_none_or(|(a, b)| a == b)
                && self.composer.caret() == 0
                && self.hist_prev() =>
            {
                true
            }
            InputEvent::Key {
                key: CtlKey::Down,
                shift: false,
                primary: false,
            } if self.composer.is_focused()
                && self.hist_at.is_some()
                && self.composer.selection().is_none_or(|(a, b)| a == b)
                && self.composer.caret() == self.composer.text().chars().count()
                && self.hist_next() =>
            {
                true
            }
            InputEvent::Key {
                key: CtlKey::Escape,
                ..
            } => {
                self.sel = None;
                if !self.composer.text().is_empty() {
                    self.composer.set_text("");
                    self.slash.clear();
                }
                true
            }
            InputEvent::Key { .. }
            | InputEvent::Char { .. }
            | InputEvent::SelectAll
            | InputEvent::Undo
            | InputEvent::Redo => {
                self.composer.set_focused(true);
                self.composer.on_event(ev, &mut inv);
                self.after_box(true);
                self.update_slash();
                true
            }
            _ => false,
        }
    }

    fn click(&mut self, b: Btn) {
        match b {
            Btn::Send => {
                // busy면 ■.
                self.actions.push(ViewAction::Stop);
            }
            Btn::PreviewAttachment(i) => {
                self.preview = Some(i);
                self.preview_cache = None;
            }
            Btn::Commands => {
                self.composer.set_text("/");
                self.composer.set_focused(true);
                self.update_slash();
            }
            Btn::Auto => {
                let cmd = if self.auto_now {
                    "/auto off"
                } else {
                    "/auto on"
                };
                self.actions.push(ViewAction::Slash(cmd.into()));
            }
            Btn::SideNew => {
                let p = self.provider;
                self.actions.push(ViewAction::NewSession(p));
            }
            Btn::ModelChip => {
                let anchor = self
                    .buttons
                    .iter()
                    .find(|(k, _)| *k == Btn::ModelChip)
                    .map(|(_, r)| *r)
                    .unwrap_or_default();
                let items: Vec<PickItem> = self
                    .chip_models
                    .iter()
                    .map(|(id, desc)| PickItem {
                        id: id.clone(),
                        title: id.clone(),
                        desc: desc.clone(),
                    })
                    .collect();
                let sel = items.iter().position(|i| i.id == self.model_now);
                let eidx = super::EFFORTS
                    .iter()
                    .position(|e| *e == self.effort_now)
                    .unwrap_or(1);
                let extras = vec![
                    super::picker::Extra::Effort {
                        label: tf(Msg::AiEffortLabel, &[&self.effort_now]),
                        idx: eidx,
                        n: super::EFFORTS.len(),
                    },
                    super::picker::Extra::Toggle {
                        label: t(Msg::AiAuto).to_string(),
                        on: self.auto_now,
                    },
                ];
                let host = self.picker_host();
                let w = self.s(340.0).min(host.w);
                let anchor = Rect::new(anchor.right() - w, anchor.y, w, anchor.h);
                let p = Picker::new(
                    t(Msg::AiPickModel),
                    items,
                    sel,
                    extras,
                    anchor,
                    host,
                    self.lh,
                    self.scale,
                );
                self.picker = Some((Btn::ModelChip, p));
            }
            Btn::SideSessions => {
                let anchor = self
                    .buttons
                    .iter()
                    .find(|(k, _)| *k == Btn::SideSessions)
                    .map(|(_, r)| *r)
                    .unwrap_or_default();
                let mut items = vec![
                    PickItem {
                        id: "new:claude".into(),
                        title: tf(Msg::AiNewSessionFor, &["Claude"]),
                        desc: String::new(),
                    },
                    PickItem {
                        id: "new:codex".into(),
                        title: tf(Msg::AiNewSessionFor, &["Codex"]),
                        desc: String::new(),
                    },
                ];
                for (id, title, p) in &self.side_sessions {
                    items.push(PickItem {
                        id: format!("s:{id}"),
                        title: title.clone(),
                        desc: p.title().to_string(),
                    });
                }
                let host = self.picker_host();
                let anchor = Rect::new(
                    anchor.right() - self.s(320.0).min(host.w),
                    anchor.y,
                    self.s(320.0).min(host.w),
                    anchor.h,
                );
                let p = Picker::new(
                    t(Msg::AiPickSession),
                    items,
                    None,
                    Vec::new(),
                    anchor,
                    host,
                    self.lh,
                    self.scale,
                );
                self.picker = Some((Btn::SideSessions, p));
            }
            Btn::AttachMenu => {
                let anchor = self
                    .buttons
                    .iter()
                    .find(|(k, _)| *k == Btn::AttachMenu)
                    .map(|(_, r)| *r)
                    .unwrap_or_default();
                let items = vec![
                    CtxItem::item("file", t(Msg::AiAttachFile)),
                    CtxItem::item("clip", t(Msg::AiAttachClipboard)),
                    // 결과 그리드 첨부 = 편집기 탭의 그리드가 있어야 한다(독립 채팅 탭에서는 꺼짐).
                    CtxItem::maybe("grid", t(Msg::AiMenuGrid), self.side_mode),
                ];
                let host = Rect::new(0, 0, self.bounds.right(), i32::MAX / 4);
                let (ay, tw) = (anchor.y - self.s(4.0), self.s(200.0));
                crate::menu_icons::open_at(
                    &mut self.attach_menu,
                    anchor.x,
                    ay,
                    items,
                    host,
                    tw,
                    self.scale,
                );
            }
            Btn::Profiles => self.actions.push(ViewAction::ShowPage(Page::Profiles)),
            Btn::RemoveAttachment(i) => self.actions.push(ViewAction::RemoveAttachment(i)),
            Btn::Unqueue(i) => self.actions.push(ViewAction::Unqueue(i)),
            Btn::Approve(ok) => self.actions.push(ViewAction::Approve(String::new(), ok)),
            Btn::CopyCode(i) => {
                if let Some(c) = self.code_blocks.get(i) {
                    self.actions.push(ViewAction::CopyText(c.clone()));
                }
            }
            Btn::ReplaceCode(i) => {
                if let Some(c) = self.code_blocks.get(i) {
                    self.actions.push(ViewAction::ReplaceEditor(c.clone()));
                }
            }
            Btn::GotoLine(n) => self.actions.push(ViewAction::GotoLine(n)),
            Btn::OpenFile(i) => {
                if let Some(p) = self.file_links.get(i) {
                    self.actions.push(ViewAction::OpenFile(p.clone()));
                }
            }
            Btn::WrapCode => {
                self.code_wrap = !self.code_wrap;
                self.clear_lines();
            }
            Btn::InsertCode(i) => {
                if let Some(c) = self.code_blocks.get(i) {
                    self.actions.push(ViewAction::InsertEditor(c.clone()));
                }
            }
            Btn::RunCode(i) => {
                if let (Some(c), Some(&(msg, block))) =
                    (self.code_blocks.get(i), self.code_owner.get(i))
                {
                    self.actions.push(ViewAction::RunCode {
                        msg,
                        block,
                        sql: c.clone(),
                    });
                }
            }
            Btn::GridCode(i) => {
                if let Some(c) = self.code_blocks.get(i) {
                    self.actions.push(ViewAction::RunGrid(c.clone()));
                }
            }
            Btn::ProfileUse(i) => self.actions.push(ViewAction::ProfileUse(i.to_string())),
            Btn::ProfileEdit(i) => self
                .actions
                .push(ViewAction::ProfileUse(format!("edit:{i}"))),
            Btn::ProfileDelete(i) => self.actions.push(ViewAction::ProfileDelete(i.to_string())),
            Btn::ProfileDup(i) => self.actions.push(ViewAction::ProfileDup(i.to_string())),
            Btn::ProfileNew => self.edit_profile(None, false),
            Btn::ProfileSave => {
                if self.form_ok() {
                    let (p, key) = self.form_profile();
                    let prev = self.p_editing.clone();
                    self.actions.push(ViewAction::ProfileSave(p, key, prev));
                }
            }
            Btn::ProfileRow(i) => self
                .actions
                .push(ViewAction::ProfileUse(format!("edit:{i}"))),
            Btn::ProfileAdvanced => self.p_adv = !self.p_adv,
            Btn::ProfileModel | Btn::ProfileEffort => {
                let anchor = self
                    .buttons
                    .iter()
                    .find(|(k, _)| *k == b)
                    .map(|(_, r)| *r)
                    .unwrap_or_default();
                let (title, items, cur) = if b == Btn::ProfileModel {
                    (
                        t(Msg::AiPickModel),
                        super::model_items(self.provider, &self.p_models, &self.p_model),
                        self.p_model.clone(),
                    )
                } else {
                    (
                        t(Msg::AiPickEffort),
                        super::effort_items(),
                        self.p_effort.clone(),
                    )
                };
                let items: Vec<PickItem> = items
                    .into_iter()
                    .map(|(id, desc)| PickItem {
                        id: id.clone(),
                        title: id,
                        desc,
                    })
                    .collect();
                let sel = items.iter().position(|i| i.id == cur);
                let host = self.picker_host();
                let p = Picker::new(
                    title,
                    items,
                    sel,
                    Vec::new(),
                    anchor,
                    host,
                    self.lh,
                    self.scale,
                );
                self.picker = Some((b, p));
            }
            Btn::ProfileAuth => {
                self.p_wif = !self.p_wif;
                self.form_err.clear();
            }
            Btn::ProfileLogin => {
                if self.form_ok() {
                    let (p, _) = self.form_profile();
                    self.actions.push(ViewAction::ProfileLogin(p));
                }
            }
            Btn::Back => self.actions.push(ViewAction::ShowPage(Page::Profiles)),
            Btn::BackChat => self.actions.push(ViewAction::ShowPage(Page::Chat)),
        }
    }

    fn on_event_profiles(&mut self, ev: &InputEvent) -> bool {
        let mut inv = Invalidations::default();
        // 모델/노력도 큰 팝업이 열려 있으면 그것이 먼저(바깥 클릭 = 닫고 그대로 진행).
        if let Some((kind, p)) = &mut self.picker {
            let kind = *kind;
            match p.on_event(ev) {
                PickEvent::None | PickEvent::Redraw => return true,
                PickEvent::Pick(id) => {
                    if kind == Btn::ProfileModel {
                        self.p_model = id;
                    } else {
                        self.p_effort = id;
                    }
                    self.picker = None;
                    return true;
                }
                PickEvent::Effort(_) | PickEvent::Toggle(_) => return true,
                PickEvent::Close => {
                    self.picker = None;
                    // ★ 팝업을 연 그 버튼을 다시 누른 것 = 닫기만(사용자 11-16 "세션 보기를 다시 누르면 목록이 닫히도록") — 종전에는
                    //   바깥 클릭으로 닫힌 뒤 같은 클릭이 버튼에 닿아 곧바로 다시 열렸다. 그 밖의 바깥 클릭은 닫고 그대로 진행.
                    let on_opener = matches!(*ev, InputEvent::MouseDown { x, y, .. }
                        if self.buttons.iter().any(|(k, r)| *k == kind && r.contains(Point { x, y })));
                    if on_opener || !matches!(ev, InputEvent::MouseDown { .. }) {
                        return true;
                    }
                }
            }
        }
        // 팝업(편집 메뉴) 열린 상자가 먼저.
        for tb in self.boxes_mut() {
            if tb.popup_open() {
                tb.on_event(ev, &mut inv);
                break;
            }
        }
        match *ev {
            InputEvent::MouseMove { x, y } => {
                let p = Point { x, y };
                let h = self.buttons.iter().position(|(_, r)| r.contains(p));
                let changed = h != self.hover;
                self.hover = h;
                for tb in self.boxes_mut() {
                    tb.on_event(ev, &mut inv);
                }
                changed || !inv.is_empty()
            }
            InputEvent::MouseDown { x, y, .. } | InputEvent::RightDown { x, y } => {
                let p = Point { x, y };
                self.pressed = self.buttons.iter().position(|(_, r)| r.contains(p));
                if self.pressed.is_none() {
                    // 숨긴 상자(영역 0)는 제외 · 첫 적중에서 멈춤(종전 "마지막 적중"이 숨은 WIF 상자를 고르던 결함 · 11-11).
                    let mut hit = None;
                    for (i, tb) in self.boxes_mut().into_iter().enumerate().skip(1) {
                        let b = tb.bounds();
                        if b.w > 0 && b.h > 0 && b.contains(p) {
                            hit = Some(i);
                            break;
                        }
                    }
                    for (i, tb) in self.boxes_mut().into_iter().enumerate().skip(1) {
                        tb.set_focused(hit == Some(i));
                        if hit == Some(i) {
                            tb.on_event(ev, &mut inv);
                        }
                    }
                }
                true
            }
            InputEvent::MouseUp { x, y } => {
                let p = Point { x, y };
                if let Some(i) = self.pressed.take() {
                    if let Some((b, r)) = self.buttons.get(i).cloned() {
                        if r.contains(p) {
                            self.click(b);
                        }
                    }
                    return true;
                }
                for tb in self.boxes_mut() {
                    if tb.is_focused() {
                        tb.on_event(ev, &mut inv);
                    }
                }
                self.after_box(false);
                true
            }
            InputEvent::Char { c: '\t', .. } => {
                // Tab = 다음 보이는 칸(숨긴 상자 건너뜀).
                let boxes = self.boxes_mut();
                let visible: Vec<usize> = boxes
                    .iter()
                    .enumerate()
                    .skip(1)
                    .filter(|(_, b)| b.bounds().w > 0)
                    .map(|(i, _)| i)
                    .collect();
                let cur = boxes.iter().position(|b| b.is_focused());
                let next = match (cur, visible.first()) {
                    (_, None) => return true,
                    (Some(c), Some(_)) => visible
                        .iter()
                        .position(|&i| i == c)
                        .map(|k| visible[(k + 1) % visible.len()])
                        .unwrap_or(visible[0]),
                    (None, Some(&f)) => f,
                };
                for (i, tb) in self.boxes_mut().into_iter().enumerate() {
                    tb.set_focused(i == next);
                }
                true
            }
            InputEvent::Key {
                key: CtlKey::Escape,
                ..
            } => {
                let to = if self.page == Page::ProfileEdit {
                    Page::Profiles
                } else {
                    Page::Chat
                };
                self.actions.push(ViewAction::ShowPage(to));
                true
            }
            InputEvent::Key { .. }
            | InputEvent::Char { .. }
            | InputEvent::SelectAll
            | InputEvent::Undo
            | InputEvent::Redo => {
                // 작성 상자(0번)는 이 페이지의 상자가 아니다 — 포커스가 남아 있어도 글자를 주지 않는다(API 키 누출 방지).
                for tb in self.boxes_mut().into_iter().skip(1) {
                    if tb.is_focused() {
                        tb.on_event(ev, &mut inv);
                    }
                }
                self.after_box(false);
                true
            }
            InputEvent::Wheel { .. } | InputEvent::HWheel { .. } => false,
            _ => false,
        }
    }

    // ───────────────────────── 그리기 ─────────────────────────

    fn rebuild_lines(&mut self, dc: &mut dyn DrawCtx, sess: &Session, w: i32) {
        // ★ 세션별 배치 캐시(11-14 "다른 세션을 고를 때 잠시 멈춤"): 세션이 바뀌면 보던 세션의 줄을 치워 두고, 돌아오면 꺼내 쓴다
        //   (메시지마다 열쇠로 다시 확인하므로 그 사이 바뀐 메시지만 다시 배치).
        if self.cache_sid != sess.id {
            self.stash_lines();
            self.clear_lines();
            self.cache_sid = sess.id.clone();
        }
        if self.cache_w != w {
            self.clear_lines();
            self.cache_w = w;
        }
        if self.lines.is_empty() && !sess.messages.is_empty() {
            self.unstash_lines(&sess.id);
        }
        // ★ 바뀐 것이 없으면 아무것도 하지 않는다 — 종전에는 그릴 때마다(마우스 이동 포함) 모든 메시지 글을 다시 훑어 코드 블록을
        //   모았다(대화 길이에 비례).
        let n = sess.messages.len();
        let keys: Vec<u64> = sess.messages.iter().map(msg_key).collect();
        if !self.lines_dirty && self.lines.len() == n && self.lens == keys {
            return;
        }
        let t0 = std::time::Instant::now();
        let mut laid = 0usize;
        self.lines.truncate(n);
        self.lens.truncate(n);
        self.mcodes.truncate(n);
        self.code_blocks.clear();
        self.code_owner.clear();
        let mut code_i = 0usize;
        let who = match sess.provider {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
        };
        for (i, m) in sess.messages.iter().enumerate() {
            let key = keys[i];
            let need = i >= self.lines.len() || self.lens[i] != key;
            // ★ basic 표시(사용자 11-12 "알아보기 어려운 메시지가 너무 많다"): 도구 호출·성공한 도구 결과는 숨긴다(실패 결과·승인·오류·Note는 보임).
            // basic(사용자 11-12 "1분 넘도록 무슨 일인지 모른다" · CLI 모드는 턴 내내 도구만 오간다): 도구 호출은 **한 줄**(`⚙ 이름` · 인자 없음)로,
            //   성공한 도구 결과는 숨김 · detail = 전부.
            let hidden = !self.detail && matches!(m.kind, Kind::ToolResult { ok: true, .. });
            let brief = !self.detail && matches!(m.kind, Kind::ToolCall { .. });
            if need {
                laid += 1;
                // 이 메시지의 코드 블록 본문(코드 머리 줄 하나에 본문 하나 — 숨긴·한 줄 메시지는 머리 줄이 없으니 본문도 없다).
                let mut codes: Vec<String> = Vec::new();
                let lines = if hidden {
                    Vec::new()
                } else if let Kind::File { created } = m.kind {
                    // 파일 링크 한 줄(상세 · 기본 표시 공통) — 글 = 시각 + 만듦/고침 + 상대 경로.
                    let label = t(if created {
                        nsql_i18n::area::AiFilesMsg::FileCreated.msg()
                    } else {
                        nsql_i18n::area::AiFilesMsg::FileChanged.msg()
                    });
                    let shown = m.attachments.first().unwrap_or(&m.text);
                    vec![Line {
                        text: format!("{} {label}  {shown}", super::wall_time(m.at)),
                        kind: LineKind::File,
                    }]
                } else if brief {
                    let text = match &m.kind {
                        Kind::ToolCall { name, input } => tool_brief(name, input),
                        _ => String::new(),
                    };
                    vec![Line {
                        text: format!("{} ⚙ {text}", super::wall_time(m.at)),
                        kind: LineKind::Dim,
                    }]
                } else {
                    layout_msg(dc, m, w, &mut code_i, &mut codes, who, self.code_wrap)
                };
                if i < self.lines.len() {
                    self.lines[i] = lines;
                    self.lens[i] = key;
                    self.mcodes[i] = codes;
                } else {
                    self.lines.push(lines);
                    self.lens.push(key);
                    self.mcodes.push(codes);
                }
            } else {
                // 캐시된 메시지: 코드 블록 번호를 지금 순번으로 다시 매긴다(앞 메시지의 블록 수가 달라졌을 수 있다).
                for l in &mut self.lines[i] {
                    if let LineKind::CodeHead(ci) = &mut l.kind {
                        *ci = code_i;
                        code_i += 1;
                    }
                }
            }
            for k in 0..self.mcodes[i].len() {
                self.code_owner.push((i, k));
            }
            self.code_blocks.extend(self.mcodes[i].iter().cloned());
        }
        self.lines_dirty = false;
        if super::trace_on() {
            super::trace_ms(&format!("rebuild_lines msgs={n} laid={laid}"), t0);
        }
    }

    /// 코드 블록 아이콘(0 복사 · 1 편집기에 넣기 · 2 실행) — 색별 틴트 캐시.
    fn block_icon(&self, which: u8, fg: Color) -> Option<Rc<IconImage>> {
        if let Some((_, _, img)) = self
            .icon_cache
            .borrow()
            .iter()
            .find(|(k, c, _)| *k == which && *c == fg)
        {
            return Some(img.clone());
        }
        let ic: MenuIcon = match which {
            0 => crate::toolicons::mi_copy(),
            9 => crate::toolicons::mi_text(),
            10 => crate::toolicons::mi_swap(),
            1 => crate::toolicons::mi_edit(),
            3 => crate::toolicons::mi_add(),
            4 => crate::toolicons::mi_key(),
            5 => crate::toolicons::mi_check(),
            8 => crate::toolicons::mi_table(),
            _ => crate::toolicons::mi_run()?,
        };
        let (r, g, b) = fg.rgb();
        let img = Rc::new(IconImage::from_alpha_tinted(
            ic.w,
            ic.h,
            &ic.alpha,
            (r, g, b),
        ));
        self.icon_cache.borrow_mut().push((which, fg, img.clone()));
        Some(img)
    }

    pub(crate) fn paint(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        sess: &Session,
        info: &ViewInfo,
    ) {
        let b = self.bounds;
        if b.w <= 0 || b.h <= 0 {
            return;
        }
        dc.fill_rect(b, th.field_bg);
        self.buttons.clear();
        self.file_links.clear();
        self.surface = dc.surface_size();
        if self.page != Page::Chat {
            self.paint_profiles(dc, th, info);
            return;
        }
        let pad = self.s(12.0);
        let x = b.x + pad;
        let w = (b.w - pad * 2).max(self.s(80.0));
        self.text_w = w;
        dc.select_font(FontSlot::Base, false);
        let lh = dc.text_height();
        // ★ 고르기 팝업(모델 · 세션 목록 · 프로필)이 쓰는 글줄 높이 = 그릴 때마다 잰 값(11-16 "맥에서 세션 목록 간격이 좁다":
        //   종전에는 프로필 편집 화면을 그릴 때만 적어, 그 화면을 연 적이 없으면 처음 값 16에 머물렀다 — 배율이 큰 화면에서 두 줄이 겹침).
        self.lh = lh;
        let line_h = lh + self.s(4.0);
        // ── 머리 줄: 분할 창에서만(세션 제목 + [≡ 세션][+ 새 세션] · 사용자 11-11) · 탭에서는 없음.
        let mut head_h = 0;
        if self.side_mode {
            self.side_sessions = info.sessions.clone();
            let row_h = lh + self.s(8.0);
            let hy = b.y + self.s(4.0);
            let side = row_h;
            let mut bx = b.right() - pad;
            for (btn, glyph) in [(Btn::SideNew, "+"), (Btn::SideSessions, "≡")] {
                bx -= side;
                let r = Rect::new(bx, hy, side, row_h);
                let idx = self.buttons.len();
                let hot = self.hover == Some(idx);
                if hot {
                    dc.fill_round_rect(r, self.s(4.0), th.sel_bg);
                }
                let gw = dc.text_width(glyph);
                let ty = dc.text_center_y(r.y, r.h);
                dc.text(r.x + (r.w - gw) / 2, ty, r, glyph, th.text);
                self.buttons.push((btn, r));
                bx -= self.s(2.0);
            }
            dc.select_font(FontSlot::Base, true);
            let title =
                nexa_ctl::draw::ellipsize_middle(dc, &info.title, (bx - x - self.s(8.0)).max(20));
            let ty = dc.text_center_y(hy, row_h);
            dc.text(x, ty, b, &title, th.text);
            dc.select_font(FontSlot::Base, false);
            head_h = row_h + self.s(8.0);
            dc.fill_rect(Rect::new(b.x, b.y + head_h - 1, b.w, 1), th.border);
        }
        let agent = format!(
            "{}  ·  {}{}",
            match sess.provider {
                super::Provider::Claude => t(Msg::AiProviderClaude),
                super::Provider::Codex => t(Msg::AiProviderCodex),
            },
            match (sess.mode, sess.provider) {
                (Mode::Api, _) => t(Msg::AiModeApi),
                (Mode::Cli, super::Provider::Claude) => t(Msg::AiModeCliClaude),
                (Mode::Cli, super::Provider::Codex) => t(Msg::AiModeCliCodex),
            },
            if (sess.mode == Mode::Api || sess.provider == super::Provider::Codex)
                && !sess.profile.is_empty()
            {
                format!("  ·  {}", sess.profile)
            } else {
                String::new()
            }
        );
        let agent = if sess.agent.is_empty() || sess.agent == "assistant" {
            agent
        } else {
            format!("{agent}  ·  @{}", sess.agent)
        };
        let top = b.y + self.s(4.0) + head_h;
        // ── 작성 영역 높이(아래에서 위로 잡는다)
        // ★ 조합 중(IME preedit) 글자까지 넣어 센다(사용자 11-14): 한글 조합 글자가 다음 줄로 넘어가는 순간 본문 글만 세면 상자는
        //   한 줄 높이인데 캐럿은 둘째 줄이라 첫 줄이 가려졌다(조합이 확정되거나 포커스를 잃어야 두 줄로 늘었다).
        let text = self.composer.display_text();
        // ★ 줄바꿈으로 접힌 줄도 줄 수에 넣는다(사용자 11-14 "줄바꿈 표시에 대해 행수 증가가 되지 않아 전체 내용이 안 보임"):
        //   종전에는 Enter로 나눈 줄만 세어, 긴 한 줄이 접혀도 상자가 한 줄 높이였다. 낱말 단위로 폭을 재서 화면 줄 수를
        //   어림한다(상자 안쪽 여백만큼 좁게 = 모자라게 세지 않는다) · 상한(`ai.composer_max_lines`)에 닿으면 그만 센다.
        let avail = (w - self.s(28.0)).max(self.s(40.0));
        let space_w = dc.text_width(" ").max(1);
        let mut rows = 0i32;
        'count: for line in text.split('\n') {
            rows += 1;
            let mut cur = 0i32;
            for word in line.split(' ') {
                let ww = dc.text_width(word);
                if ww > avail {
                    // 띄어쓰기 없는 긴 덩어리 = 글자 단위로 접힌다.
                    let extra = (cur + ww) / avail;
                    rows += extra;
                    cur = (cur + ww) % avail + space_w;
                } else if cur > 0 && cur + ww > avail {
                    rows += 1;
                    cur = ww + space_w;
                } else {
                    cur += ww + space_w;
                }
                if rows >= self.max_lines {
                    break 'count;
                }
            }
        }
        let n_lines = rows.clamp(1, self.max_lines);
        let comp_h = n_lines * self.composer.line_h().max(lh) + self.s(14.0);
        let btn_h = lh + self.s(10.0);
        // ★ 첨부 칩 배치 = 여러 줄로 감쌈(사용자 11-11 "6개 첨부했는데 2개만 보임") — (번호 · 줄 · x · 본문 폭 · 라벨).
        let xw = dc.text_width("×") + self.s(12.0);
        let mut chips: Vec<(usize, i32, i32, i32, String)> = Vec::new();
        {
            let (mut cx, mut row) = (x, 0i32);
            for (i, a) in sess.attachments.iter().enumerate() {
                let label = nexa_ctl::draw::ellipsize_middle(dc, &a.chip_text(), self.s(220.0));
                let bw = dc.text_width(&label) + self.s(16.0);
                if cx > x && cx + bw + xw > x + w {
                    cx = x;
                    row += 1;
                }
                chips.push((i, row, cx, bw, label));
                cx += bw + xw + self.s(6.0);
            }
        }
        let chip_rows = chips.last().map_or(0, |c| c.1 + 1);
        let chips_h = chip_rows * (btn_h + self.s(6.0));
        let hint_h = 0;
        // ★ 대기 풀(사용자 11-14 "별도 스크롤 영역 · 삭제 가능 · 공간 최소"): 한 요청 = 한 줄(생략 표시) · 보이는 줄은 최대
        //   `QUEUE_ROWS` · 더 있으면 휠로 굴린다. 대기가 없으면 자리 0.
        self.queue_len = info.queued.len();
        self.queue_top = self
            .queue_top
            .min(self.queue_len.saturating_sub(QUEUE_ROWS));
        let queue_rows = self.queue_len.min(QUEUE_ROWS) as i32;
        let queue_row_h = lh + self.s(4.0);
        let queue_h = if queue_rows > 0 {
            queue_rows * queue_row_h + self.s(6.0)
        } else {
            0
        };
        let bottom_h = comp_h + btn_h + chips_h + hint_h + queue_h + self.s(24.0);
        let comp_top = b.bottom() - bottom_h;
        self.transcript = Rect::new(b.x, top, b.w, (comp_top - top).max(0));
        // ── 대본
        self.rebuild_lines(dc, sess, w - self.s(16.0));
        // 대기 중 승인 카드의 버튼 줄도 높이에 넣는다(종전엔 빠져 버튼이 아래로 잘림 · 사용자 11-11).
        let total: i32 = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, ls)| {
                if ls.is_empty() {
                    return 0;
                }
                let mut h = ls.len() as i32 * line_h + self.s(10.0);
                let pending = sess.messages.get(i).is_some_and(|m| {
                    matches!(m.kind, Kind::Approval { .. })
                        && info.approval.as_ref().is_some_and(|a| a.0 == m.id)
                });
                if pending {
                    h += btn_h + self.s(6.0);
                }
                h
            })
            .sum();
        self.content_h = total + self.s(8.0) + if info.busy { line_h } else { 0 };
        let max_scroll = (self.content_h - self.transcript.h).max(0);
        // ★ 바닥 따라가기는 `stick_bottom` 하나로만(사용자 11-14 "답하는 중 천천히 위로 굴리면 전혀 올라가지 않는다"): 종전에는
        //   답하는 중이면 바닥에서 두 줄 안쪽을 다시 바닥으로 끌어내려, 한 칸씩(두 줄 미만) 올리는 휠이 그릴 때마다 되돌려졌다
        //   (빠르게 굴리면 두 줄을 넘어 빠져나감). 휠·끌기로 바닥을 떠나면 붙임이 풀리고, 바닥까지 내려오면 다시 붙는다.
        if self.stick_bottom {
            self.scroll_y = max_scroll;
        }
        self.scroll_y = self.scroll_y.clamp(0, max_scroll);
        let tr = self.transcript;
        dc.push_clip(tr);
        let mut ly = tr.y + self.s(8.0) - self.scroll_y;
        let code_x = x + self.s(8.0);
        // 선택 점 → 글자 자리(끄는 중엔 매 그리기 · 놓으면 한 번 더 풀고 비운다).
        if let Some((la, xa)) = self.drag_from {
            let a = (la, self.resolve_col(dc, la, xa, x, code_x));
            if let Some((lf, xf)) = self.drag_to {
                let f = (lf, self.resolve_col(dc, lf, xf, x, code_x));
                self.sel = (a != f).then_some((a, f));
            }
            if !self.dragging {
                self.drag_from = None;
                self.drag_to = None;
            }
        }
        if let Some((l, px)) = self.word_pick.take() {
            let c = self.resolve_col(dc, l, px, x, code_x);
            let bounds = self
                .lines
                .iter()
                .flatten()
                .nth(l)
                .and_then(|line| Self::word_bounds(&line.text, c));
            self.sel = bounds.map(|(a, b)| ((l, a), (l, b)));
        }
        let lines = std::mem::take(&mut self.lines);
        self.line_pos.clear();
        let mut flat_base = 0usize;
        let sel = self.sel_ordered();
        self.busy_last = info.busy;
        let mut user_tops: Vec<(usize, i32)> = Vec::new();
        for (mi, ls) in lines.iter().enumerate() {
            let block_h = ls.len() as i32 * line_h;
            let msg = &sess.messages[mi];
            let my_base = flat_base;
            flat_base += ls.len();
            if ls.is_empty() {
                continue;
            }
            if msg.kind == Kind::User {
                user_tops.push((mi, ly));
            }
            if ly + block_h >= tr.y && ly <= tr.bottom() {
                for li in 0..ls.len() {
                    let yy = ly + li as i32 * line_h;
                    self.line_pos.push((my_base + li, yy, line_h));
                }
                let is_user = msg.kind == Kind::User;
                if is_user {
                    dc.fill_round_rect(
                        Rect::new(
                            x - self.s(4.0),
                            ly - self.s(3.0),
                            w + self.s(8.0),
                            block_h + self.s(6.0),
                        ),
                        self.s(6.0),
                        th.panel_bg_alt,
                    );
                }
                let mut in_code = false;
                // 코드 상자 안 글은 상자 폭에서 자른다(사용자 11-12 "글씨가 상자를 덮는다").
                let mut code_clip = tr;
                // 표 블록의 열 폭(블록 첫 줄에서 한 번 잰다 · 끝 색인까지 유효).
                let mut table: Option<(usize, Vec<i32>)> = None;
                // 그 블록에 접힌 행이 있는가(있으면 행마다 위에 가는 줄 = 행 경계).
                let mut table_wrapped = false;
                for (li, l) in ls.iter().enumerate() {
                    let yy = ly + li as i32 * line_h;
                    match &l.kind {
                        LineKind::CodeHead(ci) => {
                            in_code = true;
                            // 코드 블록 배경은 끝 줄까지 — 끝을 찾아 미리 칠한다.
                            let n = ls[li + 1..]
                                .iter()
                                .take_while(|q| {
                                    matches!(
                                        q.kind,
                                        LineKind::Code | LineKind::Result | LineKind::ResultErr
                                    )
                                })
                                .count() as i32;
                            let cr = Rect::new(
                                code_x - self.s(6.0),
                                yy,
                                w - self.s(10.0),
                                (n + 1) * line_h + self.s(4.0),
                            );
                            dc.fill_round_rect(cr, self.s(4.0), th.panel_bg);
                            dc.stroke_round_rect(cr, self.s(4.0), th.border, 1.0);
                            let inner =
                                Rect::new(cr.x + 1, cr.y, (cr.w - self.s(8.0)).max(0), cr.h);
                            code_clip = {
                                let (x0, y0) = (inner.x.max(tr.x), inner.y.max(tr.y));
                                let x1 = (inner.x + inner.w).min(tr.x + tr.w);
                                let y1 = (inner.y + inner.h).min(tr.y + tr.h);
                                Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
                            };
                            dc.text(code_x, yy + self.s(2.0), tr, &l.text, th.text_dim);
                            // 아이콘 버튼 [실행][편집기에 넣기][복사](오른쪽부터 · 툴팁은 paint_popup · 사용자 11-11 "공간 절약").
                            let side = line_h.max(self.s(18.0));
                            let mut bx = cr.right() - self.s(4.0);
                            for (btn, which) in [
                                (Btn::GridCode(*ci), 8u8),
                                (Btn::RunCode(*ci), 2u8),
                                (Btn::InsertCode(*ci), 1u8),
                                (Btn::ReplaceCode(*ci), 10u8),
                                (Btn::CopyCode(*ci), 0u8),
                                (Btn::WrapCode, 9u8),
                            ] {
                                bx -= side;
                                let r = Rect::new(bx, yy, side, side);
                                // ★ 독립 채팅 탭(사용자 11-14): 편집기 탭이 필요한 버튼(결과 그리드에서 보기 · 편집기에 넣기 ·
                                //   선택/문장 교체)은 **비활성** — 흐리게만 그리고 누름 대상에 넣지 않는다(분할 창에서는 그대로).
                                if !self.side_mode && matches!(which, 8 | 1 | 10) {
                                    if let Some(img) = self.block_icon(which, th.border) {
                                        let icon = self.s(14.0);
                                        let dst = Rect::new(
                                            r.x + (r.w - icon) / 2,
                                            r.y + (r.h - icon) / 2,
                                            icon,
                                            icon,
                                        );
                                        dc.image_scaled(dst, &img, tr);
                                    }
                                    bx -= self.s(2.0);
                                    continue;
                                }
                                let idx = self.buttons.len();
                                let hot = self.hover == Some(idx);
                                if hot {
                                    dc.fill_round_rect(r, self.s(3.0), th.sel_bg);
                                }
                                let fg = if which == 2 || (which == 9 && self.code_wrap) {
                                    th.accent
                                } else {
                                    th.text_dim
                                };
                                if let Some(img) = self.block_icon(which, fg) {
                                    let icon = self.s(14.0);
                                    let dst = Rect::new(
                                        r.x + (r.w - icon) / 2,
                                        r.y + (r.h - icon) / 2,
                                        icon,
                                        icon,
                                    );
                                    dc.image_scaled(dst, &img, tr);
                                }
                                self.buttons.push((btn, r));
                                bx -= self.s(2.0);
                            }
                        }
                        LineKind::Code => {
                            dc.text(code_x, yy + self.s(2.0), code_clip, &l.text, th.syn_string);
                        }
                        LineKind::Result => {
                            dc.text(code_x, yy + self.s(2.0), code_clip, &l.text, th.text_dim);
                        }
                        LineKind::ResultErr => {
                            dc.text(code_x, yy + self.s(2.0), code_clip, &l.text, th.warn);
                        }
                        LineKind::Text => {
                            in_code = false;
                            dc.text(x, yy, tr, &l.text, th.text);
                            // ★ 줄 번호 언급(263행 · line 12 …) = 누르면 편집기 그 줄로(밑줄 · 사용자 11-12).
                            if self.line_links && !is_user {
                                for (s0, s1, n) in super::diff::line_refs(&l.text) {
                                    let x0 = x + dc.text_width(&l.text[..s0]);
                                    let w0 = dc.text_width(&l.text[s0..s1]);
                                    let r = Rect::new(x0, yy, w0, line_h);
                                    // 줄 번호 → 편집기 그 줄 = 편집기 옆 분할 창에서만(독립 채팅 탭에는 대상 편집기가 없다).
                                    if self.side_mode && r.y >= tr.y && r.y + r.h <= tr.y + tr.h {
                                        dc.fill_rect(
                                            Rect::new(x0, yy + line_h - self.s(2.0), w0, 1),
                                            th.accent,
                                        );
                                        self.buttons.push((Btn::GotoLine(n), r));
                                    }
                                }
                            }
                        }
                        LineKind::Head => {
                            dc.select_font(FontSlot::Base, true);
                            dc.text(x, yy, tr, &l.text, th.text);
                            dc.select_font(FontSlot::Base, false);
                        }
                        LineKind::Dim => dc.text(x, yy, tr, &l.text, th.text_dim),
                        LineKind::File => {
                            // 앞머리(시각 · 만듦/고침)는 흐리게 · 경로만 강조색 밑줄 링크.
                            let shown = msg.attachments.first().unwrap_or(&msg.text);
                            let cut = l.text.len().saturating_sub(shown.len());
                            let (head, link) = if l.text.ends_with(shown.as_str()) {
                                l.text.split_at(cut)
                            } else {
                                ("", l.text.as_str())
                            };
                            dc.text(x, yy, tr, head, th.text_dim);
                            let x0 = x + dc.text_width(head);
                            let w0 = dc.text_width(link).min((tr.x + tr.w - x0).max(0));
                            dc.text(x0, yy, tr, link, th.accent);
                            let r = Rect::new(x0, yy, w0, line_h);
                            if r.y >= tr.y && r.y + r.h <= tr.y + tr.h {
                                dc.fill_rect(
                                    Rect::new(x0, yy + line_h - self.s(2.0), w0, 1),
                                    th.accent,
                                );
                                self.file_links.push(msg.text.clone());
                                self.buttons
                                    .push((Btn::OpenFile(self.file_links.len() - 1), r));
                            }
                        }
                        LineKind::Error => dc.text(x, yy, tr, &l.text, th.warn),
                        LineKind::Role => {
                            dc.select_font(FontSlot::Base, true);
                            dc.text(
                                x,
                                yy,
                                tr,
                                &l.text,
                                if is_user { th.accent } else { th.text },
                            );
                            dc.select_font(FontSlot::Base, false);
                            // ★ 시각·경과(사용자 11-12): 요청 줄 = 요청 시각 + 경과(완료 전엔 매 틱 갱신) · 응답 줄 = 시작 (· 완료 · 걸린 시간).
                            if li == 0 && msg.at > 0 {
                                let stamp = if is_user {
                                    let end = if msg.done_at > 0 {
                                        msg.done_at
                                    } else {
                                        info.now_ms
                                    };
                                    let secs = end.saturating_sub(msg.at) as f64 / 1000.0;
                                    tf(
                                        Msg::AiReqAt,
                                        &[&super::wall_stamp(msg.at), &format!("{secs:.1}")],
                                    )
                                } else if msg.done_at > 0 {
                                    let secs = msg.done_at.saturating_sub(msg.at) as f64 / 1000.0;
                                    tf(
                                        Msg::AiDoneAt,
                                        &[
                                            &super::wall_time(msg.at),
                                            &super::wall_time(msg.done_at),
                                            &format!("{secs:.1}"),
                                        ],
                                    )
                                } else {
                                    tf(Msg::AiRespAt, &[&super::wall_time(msg.at)])
                                };
                                dc.select_font(FontSlot::Status, false);
                                let sw = dc.text_width(&stamp);
                                let sx =
                                    (x + w - sw).max(x + dc.text_width(&l.text) + self.s(12.0));
                                dc.text(sx, yy + self.s(2.0), tr, &stamp, th.text_dim);
                                dc.select_font(FontSlot::Base, false);
                            }
                        }
                        LineKind::Blank => {}
                        LineKind::TableHead | LineKind::TableRow | LineKind::TableCont => {
                            in_code = false;
                            let is_tbl = |k: &LineKind| {
                                matches!(
                                    k,
                                    LineKind::TableHead | LineKind::TableRow | LineKind::TableCont
                                )
                            };
                            if table.as_ref().is_none_or(|(end, _)| li >= *end) {
                                let end =
                                    li + ls[li..].iter().take_while(|q| is_tbl(&q.kind)).count();
                                let cols = self.table_widths(dc, &ls[li..end], w);
                                table_wrapped =
                                    ls[li..end].iter().any(|q| q.kind == LineKind::TableCont);
                                table = Some((end, cols));
                            }
                            if let Some((_, cols)) = &table {
                                let head = l.kind == LineKind::TableHead;
                                if head {
                                    dc.select_font(FontSlot::Base, true);
                                }
                                let mut cx = x;
                                for (ci, cell) in l.text.split('\t').enumerate() {
                                    let cw = cols.get(ci).copied().unwrap_or(self.s(60.0));
                                    let clip = {
                                        let x0 = cx.max(tr.x);
                                        let x1 = (cx + cw - self.s(6.0)).min(tr.x + tr.w);
                                        Rect::new(x0, tr.y, (x1 - x0).max(0), tr.h)
                                    };
                                    dc.text(cx, yy, clip, cell, th.text);
                                    cx += cw;
                                }
                                if head {
                                    dc.select_font(FontSlot::Base, false);
                                }
                                // 머리 밑줄 = 머리의 **마지막** 줄 아래 · 접힌 행이 있는 표는 행 첫 줄 위에 가는 줄(행 경계 ·
                                //   머리 바로 다음 행은 밑줄이 이미 있다).
                                let last_head = head
                                    && ls.get(li + 1).is_none_or(|q| q.kind != LineKind::TableHead);
                                let row_top = table_wrapped
                                    && l.kind == LineKind::TableRow
                                    && li > 0
                                    && ls[li - 1].kind != LineKind::TableHead;
                                let rule_y = if last_head {
                                    Some(yy + line_h - 1)
                                } else if row_top {
                                    Some(yy)
                                } else {
                                    None
                                };
                                if let Some(ry) =
                                    rule_y.filter(|ry| *ry >= tr.y && *ry < tr.y + tr.h)
                                {
                                    let total: i32 = cols.iter().sum();
                                    dc.fill_rect(Rect::new(x, ry, total.min(tr.w), 1), th.border);
                                }
                            }
                        }
                    }
                    let _ = in_code;
                }
                // 글자 단위 선택 강조(글 위에 반투명 · 첫/끝 줄은 글자 경계 · 중간 줄은 끝까지 + 줄 바꿈 표시 여백).
                if let Some((a, b2)) = sel {
                    for (li, l) in ls.iter().enumerate() {
                        let f = my_base + li;
                        if f < a.0 || f > b2.0 {
                            continue;
                        }
                        let (lx, bold) = Self::line_x(&l.kind, x, code_x);
                        let n = l.text.chars().count();
                        let c0 = if f == a.0 { a.1.min(n) } else { 0 };
                        let c1 = if f == b2.0 { b2.1.min(n) } else { n };
                        if bold {
                            dc.select_font(FontSlot::Base, true);
                        }
                        let is_table = matches!(
                            l.kind,
                            LineKind::TableHead | LineKind::TableRow | LineKind::TableCont
                        );
                        let (x0, mut x1) = if is_table {
                            // ★ 표 줄은 열 배치로 그려진다 → 선택 자리도 열 배치 기준(사용자 11-13 "선택과 복사한 글이 다르다").
                            let (bs, be) = Self::table_block(ls, li);
                            let head = l.kind == LineKind::TableHead;
                            let cols = self.table_widths(dc, &ls[bs..be], w);
                            if head {
                                dc.select_font(FontSlot::Base, true);
                            }
                            let r = (
                                Self::table_x_of(dc, &l.text, &cols, lx, c0),
                                Self::table_x_of(dc, &l.text, &cols, lx, c1),
                            );
                            if head {
                                dc.select_font(FontSlot::Base, false);
                            }
                            r
                        } else {
                            (
                                lx + dc.text_width(&l.text.chars().take(c0).collect::<String>()),
                                lx + dc.text_width(&l.text.chars().take(c1).collect::<String>()),
                            )
                        };
                        if bold {
                            dc.select_font(FontSlot::Base, false);
                        }
                        if f < b2.0 {
                            x1 += self.s(6.0);
                        }
                        if x1 > x0 {
                            let yy = ly + li as i32 * line_h;
                            dc.fill_rect_alpha(Rect::new(x0, yy, x1 - x0, line_h), th.accent, 0.25);
                        }
                    }
                }
                // ★ 처리 중 카드(11-13): 누른 버튼 = 진행 막대 · 둘 다 비활성(클릭 대상 아님 = 중복 클릭 없음).
                if let (Kind::Approval { .. }, Some((aid, chosen))) = (&msg.kind, &info.approving) {
                    if *aid == msg.id {
                        let yy = ly + block_h + self.s(2.0);
                        let mut bx = x + self.s(8.0);
                        for (ok, label) in [(true, t(Msg::AiAllow)), (false, t(Msg::AiDeny))] {
                            let bw = dc.text_width(label) + self.s(24.0);
                            let r = Rect::new(bx, yy, bw, btn_h);
                            self.paint_busy_button(
                                dc,
                                th,
                                r,
                                label,
                                ok,
                                ok == *chosen,
                                info.now_ms,
                            );
                            bx += bw + self.s(8.0);
                        }
                    }
                }
                // 승인 카드 버튼(대기 중인 것만).
                if let (Kind::Approval { .. }, Some((aid, _, _))) = (&msg.kind, &info.approval) {
                    if *aid == msg.id {
                        let yy = ly + block_h + self.s(2.0);
                        let mut bx = x + self.s(8.0);
                        let armed = info.armed.as_ref().filter(|a| a.0 == msg.id);
                        // 장전 중 = 운영 Commit 카드의 [커밋 (N)]처럼 남은 초를 붙인다(사용자 11-13 "Allow 버튼도 (3) 같은 잔여 초").
                        let allow = match armed {
                            Some((_, left, _)) => {
                                format!("{} ({})", t(Msg::AiAllow), left.div_ceil(1000).max(1))
                            }
                            None => t(Msg::AiAllow).to_string(),
                        };
                        for (btn, label, primary) in [
                            (Btn::Approve(true), allow.as_str(), true),
                            (Btn::Approve(false), t(Msg::AiDeny), false),
                        ] {
                            let bw = dc.text_width(label) + self.s(24.0);
                            let r = Rect::new(bx, yy, bw, btn_h);
                            self.paint_button(dc, th, r, label, primary, btn);
                            // ★ 장전된 허용 버튼 = 운영 Commit 2단과 같은 모양(사용자 11-13 "숫자 방식이 아니라 Commit처럼"):
                            //   위험색 바탕 + 왼쪽부터 차오르는 흰 게이지(28 % · `sessions::arm_ratio`) · 글은 그대로 "Allow"(숫자·문구 변경 없음).
                            if let (true, Some((_, left, total))) = (primary, armed) {
                                let rad = self.s(4.0);
                                dc.fill_round_rect(r, rad, th.danger);
                                let total_d = std::time::Duration::from_millis(*total);
                                let gone =
                                    std::time::Duration::from_millis(total.saturating_sub(*left));
                                if let Some(ratio) = crate::sessions::arm_ratio(gone, total_d) {
                                    let gw = (r.w as f32 * ratio).round() as i32;
                                    if gw > 0 {
                                        dc.fill_round_rect_alpha(
                                            Rect::new(r.x, r.y, gw.min(r.w), r.h),
                                            rad,
                                            Color(0x00FF_FFFF),
                                            0.28,
                                        );
                                    }
                                }
                                let tw = dc.text_width(label);
                                let ty = dc.text_center_y(r.y, r.h);
                                dc.text(r.x + (r.w - tw) / 2, ty, r, label, Color(0x00FF_FFFF));
                            }
                            bx += bw + self.s(8.0);
                        }
                    }
                }
            }
            let extra = if matches!(msg.kind, Kind::Approval { .. })
                && (info.approval.as_ref().is_some_and(|a| a.0 == msg.id)
                    || info.approving.as_ref().is_some_and(|a| a.0 == msg.id))
            {
                btn_h + self.s(6.0)
            } else {
                0
            };
            ly += block_h + self.s(10.0) + extra;
        }
        // ★ 진행 중 활동 줄(사용자 11-12 "1분 넘도록 확인이 안 된다"): 대본 끝에 "진행: 마지막 도구 · 도구 N회 · 경과" — 글은 호스트가 매 틱 준다.
        if info.busy && !info.activity.is_empty() {
            let col = if self.blink { th.accent } else { th.text_dim };
            dc.text(x, ly, tr, &info.activity, col);
        }
        // ★ 요청 고정 머리글(사용자 11-12 "VS Code처럼 그 요청에 종속된 내용 위에 요청을 고정"): 화면 위로 넘어간 마지막 사용자 요청을
        //   대본 맨 위에 한 줄로 고정(다음 요청이 화면에 들어오면 밀려난다 · 객체 탐색기 서버 머리 고정과 같은 꼴).
        if let Some((mi, _)) = user_tops.iter().rev().find(|(_, top)| *top < tr.y) {
            let next_top = user_tops
                .iter()
                .find(|(m2, _)| m2 > mi)
                .map(|(_, t2)| *t2)
                .unwrap_or(i32::MAX);
            let band_h = line_h + self.s(6.0);
            if next_top > tr.y + band_h {
                let text = sess.messages[*mi]
                    .text
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .to_string();
                let band = Rect::new(tr.x, tr.y, tr.w, band_h);
                dc.fill_rect(band, th.panel_bg_alt);
                dc.fill_rect(Rect::new(tr.x, band.bottom() - 1, tr.w, 1), th.border);
                dc.select_font(FontSlot::Base, true);
                let role = t(Msg::AiRoleYou);
                dc.text(x, tr.y + self.s(3.0), band, role, th.accent);
                let rw = dc.text_width(role) + self.s(10.0);
                dc.select_font(FontSlot::Base, false);
                let shown = nexa_ctl::draw::ellipsize_middle(dc, &text, (w - rw).max(20));
                dc.text(x + rw, tr.y + self.s(3.0), band, &shown, th.text);
            }
        }
        self.lines = lines;
        if self.lines.is_empty() {
            // 좁은 분할 창에서도 잘리지 않게 줄 바꿈(협업 V1 관찰 11-11).
            let msg = t(Msg::AiEmptyHint);
            let mut hy = tr.y + self.s(16.0);
            for para in msg.split('\n') {
                for line in wrap(dc, para, w - self.s(16.0)) {
                    dc.text(x, hy, tr, &line, th.text_dim);
                    hy += line_h;
                }
            }
        }
        dc.pop_clip();
        // ★ 휠·끌기가 쓰는 높이는 **스크롤 상한을 잰 높이보다 작아지지 않게**(협업 V1 11-14 "답하는 중 10px 한 칸은 안 움직임"):
        //   위에서 상한(`max_scroll`)은 진행 줄까지 넣은 어림 높이로 쟀는데 여기서 실제 그린 높이로 덮어쓰면 휠 쪽 상한이 더
        //   작아져, 바닥에서 조금 올린 자리가 휠 쪽에서는 여전히 "바닥"으로 잘려 다시 붙었다.
        self.content_h = (ly + self.scroll_y - tr.y).max(0).max(max_scroll + tr.h);
        self.bars.paint(
            dc,
            th,
            tr,
            tr.w,
            self.content_h.max(tr.h),
            0,
            self.scroll_y,
            self.scale,
        );
        // ── 작성 영역
        let mut cy = comp_top;
        dc.fill_rect(Rect::new(b.x, cy, b.w, 1), th.border);
        cy += self.s(8.0);
        // 대기 풀: [순번/전체][글 한 줄 …][×] — 줄 높이만 쓴다.
        self.queue_rect = Rect::new(x, cy, w, (queue_h - self.s(6.0)).max(0));
        if queue_rows > 0 {
            let qr = self.queue_rect;
            dc.fill_round_rect(qr, self.s(4.0), th.panel_bg_alt);
            let xq = dc.text_width("×") + self.s(12.0);
            for k in 0..queue_rows as usize {
                let i = self.queue_top + k;
                let Some(q) = info.queued.get(i) else {
                    break;
                };
                let ry = qr.y + k as i32 * queue_row_h;
                let row = Rect::new(qr.x, ry, qr.w, queue_row_h);
                let ty = dc.text_center_y(row.y, row.h);
                let no = format!("{}/{}", i + 1, self.queue_len);
                let no_w = dc.text_width(&no);
                dc.text(row.x + self.s(6.0), ty, row, &no, th.text_dim);
                let tx = row.x + self.s(6.0) + no_w + self.s(8.0);
                let xr = Rect::new(row.right() - xq, ry, xq, queue_row_h);
                let flat: String = q.split_whitespace().collect::<Vec<_>>().join(" ");
                let label =
                    crate::ext_panel::ellipsize_end(dc, &flat, (xr.x - tx - self.s(4.0)).max(0));
                dc.text(
                    tx,
                    ty,
                    Rect::new(tx, ry, (xr.x - tx).max(0), queue_row_h),
                    &label,
                    th.text,
                );
                let hot = self.hover == Some(self.buttons.len());
                dc.text(
                    xr.x + self.s(4.0),
                    ty,
                    xr,
                    "×",
                    if hot { th.warn } else { th.text_dim },
                );
                self.buttons.push((Btn::Unqueue(i), xr));
            }
            cy += queue_h;
        }
        if !chips.is_empty() {
            // 칩 = [본문(클릭 = 미리보기)][×](사용자 11-11 · 이미지는 이름 W×H) · 줄은 위에서 계산한 배치대로.
            for (i, row, cx, bw, label) in &chips {
                let (i, cx, bw) = (*i, *cx, *bw);
                let ry = cy + row * (btn_h + self.s(6.0));
                let r = Rect::new(cx, ry, bw + xw, btn_h);
                let body = Rect::new(cx, ry, bw, btn_h);
                let xr = Rect::new(cx + bw, ry, xw, btn_h);
                let ib = self.buttons.len();
                let hot_body = self.hover == Some(ib);
                let hot_x = self.hover == Some(ib + 1);
                dc.fill_round_rect(r, btn_h / 2, th.panel_bg_alt);
                if hot_body {
                    dc.fill_round_rect(r, btn_h / 2, th.sel_bg);
                }
                dc.stroke_round_rect(r, btn_h / 2, th.border, 1.0);
                let ty = dc.text_center_y(r.y, r.h);
                dc.text(body.x + self.s(8.0), ty, body, label, th.text);
                dc.text(
                    xr.x + self.s(4.0),
                    ty,
                    xr,
                    "×",
                    if hot_x { th.warn } else { th.text_dim },
                );
                self.buttons.push((Btn::PreviewAttachment(i), body));
                self.buttons.push((Btn::RemoveAttachment(i), xr));
            }
            cy += chips_h;
        }
        // 미리보기 캐시(열린 첨부가 바뀌었을 때 한 번 디코드 · PNG만 그림 · 그 밖은 안내).
        if let Some(i) = self.preview {
            if self.preview_cache.as_ref().is_none_or(|c| c.0 != i) {
                let (img, info) = match sess.attachments.get(i) {
                    Some(a @ super::Attachment::Image { media, bytes, .. }) => {
                        let img = if media.contains("png") {
                            crate::png::decode(bytes)
                                .map(|(w, h, rgba)| Rc::new(IconImage::from_rgba(w, h, rgba)))
                        } else {
                            None
                        };
                        // 아래 줄 = 추가 정보(치수 · 형식 · 용량 · 사용자 11-11 "미리보기에서 크기 표현").
                        let dims = super::image_dims(media, bytes)
                            .map(|(w, h)| format!("{w}×{h} · "))
                            .unwrap_or_default();
                        let info = format!(
                            "{}
{dims}{media} · {} KB",
                            a.label(),
                            bytes.len() / 1024
                        );
                        (img, info)
                    }
                    Some(a @ super::Attachment::Text { body, .. }) => {
                        let head: String = body.lines().take(12).collect::<Vec<_>>().join("\n");
                        (None, format!("{}\n{head}", a.chip_text()))
                    }
                    Some(a) => (None, a.chip_text()),
                    None => (None, String::new()),
                };
                self.preview_cache = Some((i, img, info));
            }
        } else {
            self.preview_cache = None;
        }
        let cr = Rect::new(x, cy, w, comp_h);
        self.composer_rect = cr;
        let mut inv = Invalidations::default();
        self.composer.set_bounds(cr, &mut inv);
        dc.fill_round_rect(cr, self.s(6.0), th.panel_bg);
        self.composer.paint(dc, th);
        dc.stroke_round_rect(
            cr,
            self.s(6.0),
            if self.composer.is_focused() {
                th.accent
            } else {
                th.border
            },
            1.0,
        );
        cy += comp_h + self.s(6.0);
        // 버튼 줄: [+ 첨부 메뉴][🔑 프로필](아이콘 + 툴팁 · 사용자 11-11)  …  [보내기/■]
        let mut bx = x;
        for (btn, which) in [(Btn::AttachMenu, 3u8), (Btn::Profiles, 4u8)] {
            let r = Rect::new(bx, cy, btn_h, btn_h);
            let idx = self.buttons.len();
            let hot = self.hover == Some(idx);
            dc.fill_round_rect(r, self.s(4.0), th.panel_bg_alt);
            dc.stroke_round_rect(r, self.s(4.0), if hot { th.accent } else { th.border }, 1.0);
            if let Some(img) = self.block_icon(which, th.text) {
                let icon = self.s(16.0);
                let dst = Rect::new(r.x + (r.w - icon) / 2, r.y + (r.h - icon) / 2, icon, icon);
                dc.image_scaled(dst, &img, b);
            }
            self.buttons.push((btn, r));
            bx += btn_h + self.s(6.0);
        }
        // [/] 명령(네모 안 슬래시 · 툴팁 = 키 안내).
        {
            let r = Rect::new(bx, cy, btn_h, btn_h);
            let idx = self.buttons.len();
            let hot = self.hover == Some(idx);
            dc.fill_round_rect(r, self.s(4.0), th.panel_bg_alt);
            dc.stroke_round_rect(r, self.s(4.0), if hot { th.accent } else { th.border }, 1.0);
            let tw = dc.text_width("/");
            let ty = dc.text_center_y(r.y, r.h);
            dc.text(r.x + (r.w - tw) / 2, ty, r, "/", th.text);
            self.buttons.push((Btn::Commands, r));
            bx += btn_h + self.s(6.0);
        }
        {
            let label = if info.busy { "■" } else { "➤" };
            let bw = dc.text_width(label) + self.s(20.0);
            let r = Rect::new(x + w - bw, cy, bw, btn_h);
            // 오른쪽부터: [➤/■] [Auto] [모델 · 노력도] [에이전트](글만 · 바꾸기는 패널/`/` 명령) · 남는 자리 = 상태 글.
            self.auto_now = info.auto;
            self.chip_models = info.models.clone();
            self.model_now = info.model.clone();
            self.effort_now = info.effort.clone();
            let tyc = dc.text_center_y(cy, btn_h);
            let sw = self.s(34.0);
            let ar = Rect::new(r.x - sw - self.s(4.0), cy, sw, btn_h);
            let al = t(Msg::AiAuto);
            let alw = dc.text_width(al);
            dc.text(ar.x - alw - self.s(2.0), tyc, b, al, th.text_dim);
            self.paint_switch(dc, th, ar, info.auto, Btn::Auto);
            let mut right = ar.x - alw - self.s(10.0);
            for (k, chip) in [format!("{} · {}", info.model, info.effort), agent]
                .into_iter()
                .enumerate()
            {
                let cw = dc.text_width(&chip) + self.s(12.0);
                let cr = Rect::new(right - cw, cy, cw, btn_h);
                if cr.x < bx + self.s(8.0) {
                    break;
                }
                dc.fill_round_rect(cr, btn_h / 2, th.panel_bg_alt);
                if k == 0 {
                    // 모델 칩 = 버튼(누르면 큰 팝업).
                    let idx = self.buttons.len();
                    let hot = self.hover == Some(idx);
                    dc.stroke_round_rect(
                        cr,
                        btn_h / 2,
                        if hot { th.accent } else { th.border },
                        1.0,
                    );
                    dc.text(cr.x + self.s(6.0), tyc, cr, &chip, th.text);
                    self.buttons.push((Btn::ModelChip, cr));
                } else {
                    dc.text(cr.x + self.s(6.0), tyc, cr, &chip, th.text_dim);
                }
                right = cr.x - self.s(6.0);
            }
            let mut sx = bx;
            // ★ 진행 단계 ①②③(사용자 11-12): 현재 단계는 깜빡인다(tick 500 ms) · 완료(3)·없음(0)은 안 그린다.
            if info.stage > 0 && info.stage < 3 && right - sx > self.s(40.0) {
                // ★ 세 단계 모두 **직접 그린다**(사용자 11-14 "채움 문자의 높이가 맞지 않는다"): 종전에는 지금 단계만 도형(채운 원)이고
                //   나머지는 글꼴의 ①③ 글자라, 글자 쪽은 글꼴이 정한 크기·기준선에 놓여 원의 크기와 높이가 서로 달랐다.
                //   같은 지름·같은 자리의 원 셋 = 지금 단계는 채움(깜빡임 = 강조색 ↔ 흐린 색) · 나머지는 테두리.
                let h = dc.text_height();
                // 원은 줄 높이보다 작게(사용자 11-14 "원문자 크기는 조금 더 작게") · 숫자는 작은 글꼴(상태줄 슬롯)로 원 안에 맞춘다.
                let d = (h * 3 / 4).clamp(self.s(9.0), self.s(13.0));
                // 숫자는 원보다 확실히 작게(협업 V1 11-14: 같은 크기 글꼴이면 획이 테두리에 닿았다) — 기본 크기에서 3px 줄인다.
                dc.select_font_sized(FontSlot::Status, false, -3.0);
                for k in 0..3u8 {
                    let cur = k + 1 == info.stage;
                    let col = if cur && self.blink {
                        th.accent
                    } else {
                        th.text_dim
                    };
                    let circle = Rect::new(sx, tyc + (h - d) / 2, d, d);
                    if cur {
                        dc.fill_round_rect(circle, d / 2, col);
                    } else {
                        dc.stroke_round_rect(circle, d / 2, col, 1.0);
                    }
                    let num = (k + 1).to_string();
                    let nw = dc.text_width(&num);
                    let ny = dc.text_center_y(circle.y, circle.h);
                    dc.text(
                        sx + (d - nw) / 2,
                        ny,
                        b,
                        &num,
                        if cur { th.panel_bg } else { col },
                    );
                    sx += d + self.s(3.0);
                }
                dc.select_font(FontSlot::Base, false);
                sx += self.s(6.0);
            }
            if !info.status.is_empty() && right - sx > self.s(60.0) {
                let room = right - sx - self.s(8.0);
                let shown = nexa_ctl::draw::ellipsize_middle(dc, &info.status, room);
                // ★ 남는 자리 안에서만 그린다(사용자 11-16 스크린샷 "상태 글이 모델 칩 위에 겹침"): 줄임이 꺼져 있거나(전체 보기)
                //   폭 실측이 어긋나도 칩을 침범하지 않게 자르기 영역을 그 자리로 좁힌다(종전 = 뷰 전체).
                dc.text(sx, tyc, Rect::new(sx, cy, room, btn_h), &shown, th.text_dim);
            }
            if info.busy {
                self.paint_button(dc, th, r, label, false, Btn::Send);
            } else {
                // 보내기는 Enter와 같다 — 버튼은 submit.
                let idx = self.buttons.len();
                let hot = self.hover == Some(idx);
                let st = nexa_ctl::tokens::State::of(false, hot, self.pressed == Some(idx), true);
                dc.fill_round_rect(r, self.s(4.0), th.accent);
                dc.state_layer(r, th.text, st);
                let tw = dc.text_width(label);
                let ty = dc.text_center_y(r.y, r.h);
                dc.text(
                    r.x + (r.w - tw) / 2,
                    ty,
                    r,
                    label,
                    nexa_ctl::Color(0x00FF_FFFF),
                );
                self.buttons.push((Btn::Send, r));
            }
        }
        cy += btn_h + self.s(4.0);
        let _ = cy;
        // `/` 팝업 자리(위로).
        if !self.slash.is_empty() {
            let row_h = self.s(24.0);
            let h = row_h * self.slash.len() as i32 + self.s(8.0);
            let pw = (w / 2).max(self.s(240.0)).min(w);
            self.slash_rect = Rect::new(cr.x, (cr.y - h - self.s(4.0)).max(b.y), pw, h);
        } else {
            self.slash_rect = Rect::default();
        }
    }

    /// 스위치(Auto) — 버튼 적중 목록에 등록.
    fn paint_switch(&mut self, dc: &mut dyn DrawCtx, th: &Theme, r: Rect, on: bool, btn: Btn) {
        let tw = self.s(30.0);
        let thh = self.s(16.0);
        let tr = Rect::new(r.x + (r.w - tw) / 2, r.y + (r.h - thh) / 2, tw, thh);
        dc.fill_round_rect(tr, thh / 2, if on { th.accent } else { th.border });
        let kn = thh - self.s(4.0);
        let kx = if on {
            tr.right() - kn - self.s(2.0)
        } else {
            tr.x + self.s(2.0)
        };
        dc.fill_ellipse(
            Rect::new(kx, tr.y + self.s(2.0), kn, kn),
            nexa_ctl::Color(0x00FF_FFFF),
        );
        let idx = self.buttons.len();
        if self.hover == Some(idx) {
            dc.fill_round_rect_alpha(r, self.s(4.0), th.text, 0.05);
        }
        self.buttons.push((btn, r));
    }

    /// 폼 칩(값 + 셰브론 · 누르면 큰 팝업) — 버튼 적중 목록에 등록.
    fn paint_chip(&mut self, dc: &mut dyn DrawCtx, th: &Theme, r: Rect, value: &str, btn: Btn) {
        let rad = self.s(4.0);
        let idx = self.buttons.len();
        let hot = self.hover == Some(idx);
        dc.fill_round_rect(r, rad, th.field_bg);
        dc.stroke_round_rect(r, rad, if hot { th.accent } else { th.border }, 1.0);
        let cw = self.s(10.0);
        let inner = Rect::new(r.x + self.s(8.0), r.y, r.w - cw - self.s(20.0), r.h);
        let shown = nexa_ctl::draw::ellipsize_middle(dc, value, inner.w.max(10));
        let ty = dc.text_center_y(r.y, r.h);
        dc.text(inner.x, ty, inner, &shown, th.text);
        nexa_ctl::controls::draw_chevron_down(
            dc,
            Rect::new(r.right() - cw - self.s(6.0), r.y + (r.h - cw) / 2, cw, cw),
            th.text_dim,
        );
        self.buttons.push((btn, r));
    }

    fn paint_button(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        r: Rect,
        label: &str,
        primary: bool,
        btn: Btn,
    ) {
        let idx = self.buttons.len();
        let hot = self.hover == Some(idx);
        let down = self.pressed == Some(idx);
        let st = nexa_ctl::tokens::State::of(false, hot, down, true);
        if primary {
            dc.fill_round_rect(r, self.s(4.0), th.accent);
        } else {
            dc.fill_round_rect(r, self.s(4.0), th.panel_bg_alt);
            dc.stroke_round_rect(r, self.s(4.0), if hot { th.accent } else { th.border }, 1.0);
        }
        dc.state_layer(r, th.text, st);
        let tw = dc.text_width(label);
        let ty = dc.text_center_y(r.y, r.h);
        dc.text(
            r.x + (r.w - tw) / 2,
            ty,
            r,
            label,
            if primary {
                nexa_ctl::Color(0x00FF_FFFF)
            } else {
                th.text
            },
        );
        self.buttons.push((btn, r));
    }

    /// ★ 처리 중 버튼(11-13 · 공용 기법): 눌린 뒤 일이 끝날 때까지 남는 **비활성** 모양 — 클릭 대상(`buttons`)에 넣지 않으므로
    /// 다시 눌리지 않는다 · `active` = 사용자가 누른 버튼(아래에 진행 막대가 흐른다) · 나머지는 흐리게만. 다른 버튼도 호스트가
    /// "처리 중" 상태를 `ViewInfo`로 주면 이 함수로 그린다.
    #[allow(clippy::too_many_arguments)]
    fn paint_busy_button(
        &self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        r: Rect,
        label: &str,
        primary: bool,
        active: bool,
        now_ms: u64,
    ) {
        if primary {
            dc.fill_round_rect(r, self.s(4.0), th.accent);
        } else {
            dc.fill_round_rect(r, self.s(4.0), th.panel_bg_alt);
            dc.stroke_round_rect(r, self.s(4.0), th.border, 1.0);
        }
        // 비활성 = 바탕색을 덮어 흐리게(누른 쪽은 덜 흐리게 — 무엇을 눌렀는지 보인다).
        dc.fill_rect_alpha(r, th.panel_bg, if active { 0.35 } else { 0.65 });
        let tw = dc.text_width(label);
        let ty = dc.text_center_y(r.y, r.h);
        dc.text(r.x + (r.w - tw) / 2, ty, r, label, th.text_dim);
        if active {
            // 흐르는 진행 막대(끝을 모르는 일): 버튼 아래 가장자리 · 1.2초에 한 번 왼쪽→오른쪽.
            let h = self.s(2.0).max(2);
            let seg = (r.w / 3).max(self.s(8.0));
            let span = (r.w + seg).max(1) as u64;
            let off = ((now_ms % 1200) * span / 1200) as i32 - seg;
            let x0 = (r.x + off).max(r.x);
            let x1 = (r.x + off + seg).min(r.right());
            if x1 > x0 {
                let col = if primary {
                    nexa_ctl::Color(0x00FF_FFFF)
                } else {
                    th.accent
                };
                dc.fill_rect(Rect::new(x0, r.bottom() - h, x1 - x0, h), col);
            }
        }
    }

    fn paint_profiles(&mut self, dc: &mut dyn DrawCtx, th: &Theme, info: &ViewInfo) {
        let b = self.bounds;
        let pad = self.s(16.0);
        let x = b.x + pad;
        let w = (b.w - pad * 2).max(self.s(80.0));
        dc.select_font(FontSlot::Base, false);
        let lh = dc.text_height();
        self.lh = lh;
        let row_h = lh + self.s(12.0);
        // 안 보이는 상자는 영역을 비운다(클릭·Tab 대상에서 제외 · 11-11 키 상자 결함) — 목록 페이지는 전부.
        let mut inv = Invalidations::default();
        for tb in self.boxes_mut().into_iter().skip(1) {
            tb.set_bounds(Rect::default(), &mut inv);
        }
        if self.page == Page::ProfileEdit {
            self.paint_profile_form(dc, th, info, x, w, lh, row_h);
        } else {
            self.paint_profile_list(dc, th, info, x, w, lh, row_h);
        }
    }

    /// 작은 아이콘 버튼(hover 배경 · 틴트 아이콘 · 툴팁은 `paint_popup`): `which` = `block_icon` 번호 · 6 = ✕ · 7 = ← 글자.
    fn paint_icon_btn(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        r: Rect,
        which: u8,
        btn: Btn,
        accent: bool,
    ) {
        let idx = self.buttons.len();
        let hot = self.hover == Some(idx);
        if hot {
            dc.fill_round_rect(r, self.s(3.0), th.sel_bg);
        }
        let fg = if accent { th.accent } else { th.text_dim };
        match which {
            6 | 7 => {
                let g = if which == 6 { "✕" } else { "←" };
                let gw = dc.text_width(g);
                let ty = dc.text_center_y(r.y, r.h);
                dc.text(r.x + (r.w - gw) / 2, ty, r, g, fg);
            }
            _ => {
                if let Some(img) = self.block_icon(which, fg) {
                    let icon = self.s(14.0);
                    let dst = Rect::new(r.x + (r.w - icon) / 2, r.y + (r.h - icon) / 2, icon, icon);
                    dc.image_scaled(dst, &img, r);
                }
            }
        }
        self.buttons.push((btn, r));
    }

    /// ★ 목록 페이지(사용자 11-11 "목록과 편집 분리 · 추가 버튼 별도 · 아이콘 버튼"): 제목 + [+] · 행 = 이름 ✓ [WIF] · 모델 · 키 상태
    ///   (버튼 앞에서 자기 영역으로 클립 · Alt 전체 보기도 버튼을 덮지 않는다 · 전체 글 = Alt + hover 말풍선) · 행 오른쪽 아이콘 =
    ///   [✓ 사용][✎ 편집][⧉ 복제][✕ 삭제] · 행 클릭 = 상세.
    #[allow(clippy::too_many_arguments)]
    fn paint_profile_list(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        info: &ViewInfo,
        x: i32,
        w: i32,
        lh: i32,
        row_h: i32,
    ) {
        let b = self.bounds;
        let pad = self.s(16.0);
        let mut y = b.y + pad;
        dc.select_font(FontSlot::Message, true);
        let title_h = dc.text_height();
        dc.text(x, y, b, t(Msg::AiProfilesTitle), th.text);
        dc.select_font(FontSlot::Base, false);
        {
            let side = row_h;
            let r = Rect::new(x + w - side, y + (title_h - side).max(0) / 2, side, side);
            self.paint_icon_btn(dc, th, r, 3, Btn::ProfileNew, true);
        }
        y += title_h + self.s(6.0);
        for l in wrap(dc, t(Msg::AiProfilesHint), w) {
            dc.text(x, y, b, &l, th.text_dim);
            y += lh;
        }
        y += self.s(10.0);
        self.p_rows.clear();
        for (i, p) in info.profiles.iter().enumerate() {
            let r = Rect::new(x, y, w, row_h);
            let cur = p.name == info.current_profile;
            if cur {
                dc.fill_round_rect(r, self.s(4.0), th.sel_bg_inactive);
            }
            let keyed = info.keyed.contains(&p.name);
            let line = format!(
                "{}{}{}  ·  {}  ·  {}",
                p.name,
                if cur { " ✓" } else { "" },
                if p.wif.is_some() { " [WIF]" } else { "" },
                p.model,
                t(if keyed {
                    Msg::AiKeyStored
                } else {
                    Msg::AiKeyMissing
                })
            );
            let ty = dc.text_center_y(r.y, r.h);
            let side = row_h - self.s(4.0);
            let mut bx = r.right() - self.s(4.0);
            for (btn, which) in [
                (Btn::ProfileDelete(i), 6u8),
                (Btn::ProfileDup(i), 0),
                (Btn::ProfileEdit(i), 1),
                (Btn::ProfileUse(i), 5),
            ] {
                bx -= side;
                let br = Rect::new(bx, r.y + self.s(2.0), side, side);
                let accent = cur && matches!(btn, Btn::ProfileUse(_));
                self.paint_icon_btn(dc, th, br, which, btn, accent);
                bx -= self.s(2.0);
            }
            let text_r = Rect::new(r.x, r.y, (bx - r.x - self.s(8.0)).max(0), r.h);
            let shown =
                nexa_ctl::draw::ellipsize_middle(dc, &line, (text_r.w - self.s(16.0)).max(20));
            dc.text(r.x + self.s(8.0), ty, text_r, &shown, th.text);
            self.p_rows.push(format!("{line}  ·  {}", p.base_url));
            self.buttons.push((Btn::ProfileRow(i), text_r));
            y += row_h + self.s(2.0);
        }
        if info.profiles.is_empty() {
            dc.text(x, y, b, t(Msg::AiNoProfile), th.text_dim);
            y += lh + self.s(4.0);
        }
        y += self.s(10.0);
        if !info.note.is_empty() {
            for l in wrap(dc, &info.note, w) {
                dc.text(x, y, b, &l, th.accent);
                y += lh;
            }
            y += self.s(4.0);
        }
        let label = t(Msg::AiBack);
        let bw = dc.text_width(label) + self.s(24.0);
        self.paint_button(
            dc,
            th,
            Rect::new(x, y, bw, row_h),
            label,
            false,
            Btn::BackChat,
        );
    }

    /// ★ 상세/편집 페이지: [←](목록으로 · 저장 안 한 것은 버린다) + 제목 · 폼(이름 · 키/WIF · 모델/노력도 칩 · [고급 ▸]) ·
    ///   [저장 + 검증](저장해도 이 페이지에 머문다) · [로그인…](WIF).
    #[allow(clippy::too_many_arguments)]
    fn paint_profile_form(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        info: &ViewInfo,
        x: i32,
        w: i32,
        lh: i32,
        row_h: i32,
    ) {
        let b = self.bounds;
        let pad = self.s(16.0);
        let mut y = b.y + pad;
        let side = row_h;
        self.paint_icon_btn(dc, th, Rect::new(x, y, side, side), 7, Btn::Back, false);
        dc.select_font(FontSlot::Base, true);
        let title = match &self.p_editing {
            Some(n) => tf(Msg::AiProfileEditing, &[n]),
            None => t(Msg::AiProfileNewTitle).to_string(),
        };
        let ty = dc.text_center_y(y, side);
        dc.text(x + side + self.s(8.0), ty, b, &title, th.text);
        dc.select_font(FontSlot::Base, false);
        y += side + self.s(10.0);
        dc.fill_rect(Rect::new(x, y, w, 1), th.border);
        y += self.s(10.0);
        let _ = pad;
        let label_w = self.s(120.0);
        let fw = (w - label_w).min(self.s(520.0));
        let mut inv = Invalidations::default();
        let wif = self.p_wif;
        let adv = self.p_adv;
        self.lh = lh;
        // 인증 방식 토글(API 키 ↔ WIF · Claude 전용 · 110 §14-5).
        {
            let ty = dc.text_center_y(y, row_h);
            dc.text(x, ty, b, t(Msg::AiFieldAuth), th.text_dim);
            let label = t(if wif { Msg::AiAuthWif } else { Msg::AiAuthKey });
            let bw = dc.text_width(label) + self.s(24.0);
            let r = Rect::new(x + label_w, y, bw, row_h);
            self.paint_button(dc, th, r, label, false, Btn::ProfileAuth);
            y += row_h + self.s(6.0);
        }
        // 안 보이는 상자는 영역을 비운다(클릭·Tab 대상에서 제외 · 11-11 키 상자 결함).
        for tb in [
            &mut self.p_url,
            &mut self.p_ws,
            &mut self.p_key,
            &mut self.p_issuer,
            &mut self.p_client,
            &mut self.p_rule,
            &mut self.p_org,
            &mut self.p_sa,
        ] {
            tb.set_bounds(Rect::default(), &mut inv);
        }
        // ★ 간소화(사용자 11-11 "너무 불편"): 이름 · 키(또는 WIF) · 모델/노력도 칩 · [고급 ▸]에 기본 URL·워크스페이스.
        let mut fields: Vec<(Msg, &mut TextBox)> = vec![(Msg::AiFieldName, &mut self.p_name)];
        if wif {
            fields.push((Msg::AiFieldIssuer, &mut self.p_issuer));
            fields.push((Msg::AiFieldClientId, &mut self.p_client));
            fields.push((Msg::AiFieldRule, &mut self.p_rule));
            fields.push((Msg::AiFieldOrg, &mut self.p_org));
            fields.push((Msg::AiFieldSa, &mut self.p_sa));
        } else {
            fields.push((Msg::AiFieldKey, &mut self.p_key));
        }
        if adv {
            fields.push((Msg::AiFieldBaseUrl, &mut self.p_url));
            fields.push((Msg::AiFieldWorkspace, &mut self.p_ws));
        }
        let scale = self.scale;
        let px = |v: f32| (v * scale).round() as i32;
        for (label, tb) in fields {
            let ty = dc.text_center_y(y, row_h);
            dc.text(x, ty, b, t(label), th.text_dim);
            let r = Rect::new(x + label_w, y, fw, row_h);
            tb.set_bounds(r, &mut inv);
            tb.paint(dc, th);
            y += row_h + px(6.0);
        }
        // 모델 · 노력도 칩(큰 팝업) — 한 줄에 둘.
        {
            let ty = dc.text_center_y(y, row_h);
            dc.text(x, ty, b, t(Msg::AiModel), th.text_dim);
            let half = (fw - self.s(8.0)) / 2;
            let mr = Rect::new(x + label_w, y, half, row_h);
            let er = Rect::new(mr.right() + self.s(8.0), y, fw - half - self.s(8.0), row_h);
            let mv = self.p_model.clone();
            let ev = format!("{}: {}", t(Msg::AiEffort), self.p_effort);
            self.paint_chip(dc, th, mr, &mv, Btn::ProfileModel);
            self.paint_chip(dc, th, er, &ev, Btn::ProfileEffort);
            y += row_h + px(6.0);
        }
        // [고급 ▸/▾]
        {
            let label = t(if adv {
                Msg::AiAdvancedOpen
            } else {
                Msg::AiAdvanced
            });
            let bw = dc.text_width(label) + self.s(20.0);
            let r = Rect::new(x + label_w, y, bw, row_h);
            self.paint_button(dc, th, r, label, false, Btn::ProfileAdvanced);
            y += row_h + px(6.0);
        }
        y += self.s(4.0);
        let mut bx = x + label_w;
        let mut btns = vec![(Btn::ProfileSave, t(Msg::AiSaveValidate), true)];
        if wif {
            btns.push((Btn::ProfileLogin, t(Msg::AiLogin), false));
        }
        for (btn, label, primary) in btns {
            let bw = dc.text_width(label) + self.s(24.0);
            let r = Rect::new(bx, y, bw, row_h);
            self.paint_button(dc, th, r, label, primary, btn);
            bx += bw + self.s(8.0);
        }
        y += row_h + self.s(10.0);
        if !self.form_err.is_empty() {
            dc.text(x, y, b, &self.form_err, th.warn);
            y += lh + self.s(4.0);
        }
        if !info.note.is_empty() {
            // 긴 안내(검증 실패 원문)는 줄 바꿈(사용자 11-11 스크린샷 = 한 줄에 잘림).
            for l in wrap(dc, &info.note, w) {
                dc.text(x, y, b, &l, th.accent);
                y += lh;
            }
            y += self.s(4.0);
        }
        let note = t(if wif {
            Msg::AiWifStorageNote
        } else {
            Msg::AiKeyStorageNote
        });
        for l in wrap(dc, note, w) {
            dc.text(x, y, b, &l, th.text_dim);
            y += lh;
        }
    }

    /// 팝업 층(`/` 목록 · 상자 편집 메뉴).
    pub(crate) fn paint_popup(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        // 코드 블록 아이콘 버튼 툴팁(hover 즉시 · 도구줄 선례).
        if self.pressed.is_none() {
            if let Some((btn, r)) = self.hover.and_then(|i| self.buttons.get(i)) {
                let tip = match btn {
                    Btn::ProfileUse(_) => Some(Msg::AiUse),
                    Btn::ProfileEdit(_) => Some(Msg::AiEdit),
                    Btn::ProfileDup(_) => Some(Msg::AiDup),
                    Btn::ProfileDelete(_) => Some(Msg::AiSessDelete),
                    Btn::ProfileNew => Some(Msg::AiProfileNew),
                    Btn::Back => Some(Msg::AiBackToList),
                    Btn::CopyCode(_) => Some(Msg::AiCopy),
                    Btn::WrapCode => Some(Msg::AiWrapCode),
                    Btn::ReplaceCode(_) => Some(Msg::AiReplaceStmt),
                    Btn::GotoLine(_) => Some(Msg::AiGotoLineTip),
                    Btn::OpenFile(_) => Some(nsql_i18n::area::AiFilesMsg::FileOpenTip.msg()),
                    Btn::InsertCode(_) => Some(Msg::AiInsertEditor),
                    Btn::RunCode(_) => Some(Msg::AiRunCode),
                    Btn::GridCode(_) => Some(Msg::AiRunGrid),
                    Btn::AttachMenu => Some(Msg::AiAttachMenuTip),
                    Btn::Profiles => Some(Msg::AiProfiles),
                    Btn::PreviewAttachment(_) => Some(Msg::AiPreviewTip),
                    Btn::RemoveAttachment(_) => Some(Msg::AiRemoveTip),
                    Btn::Unqueue(_) => Some(Msg::AiUnqueueTip),
                    Btn::Commands => Some(Msg::AiComposerKeys),
                    Btn::Auto => Some(Msg::AiTipAuto),
                    Btn::Send => Some(Msg::AiSendTip),
                    Btn::SideSessions => Some(Msg::AiSideSessionsTip),
                    Btn::SideNew => Some(Msg::AiSideNewTip),
                    Btn::ModelChip => Some(Msg::AiPickModel),
                    _ => None,
                };
                if let Some(tip) = tip {
                    draw_tooltip_in(
                        dc,
                        th,
                        *r,
                        (self.bounds.x, self.bounds.right()),
                        t(tip),
                        self.scale,
                    );
                }
            }
        }
        // ★ Alt 전체 보기(nexa-ctl `show_full`)는 목록 행에서 버튼을 덮지 않고(행 글은 자기 영역으로 클립) hover 행의 전체 글을
        //   말풍선으로(사용자 11-11 "펼쳐도 버튼에 가려 못 본다").
        if self.page == Page::Profiles && nexa_ctl::draw::show_full() {
            let row = self
                .hover
                .and_then(|i| self.buttons.get(i))
                .and_then(|(b, r)| match b {
                    Btn::ProfileRow(i)
                    | Btn::ProfileUse(i)
                    | Btn::ProfileEdit(i)
                    | Btn::ProfileDup(i)
                    | Btn::ProfileDelete(i) => Some((*i, *r)),
                    _ => None,
                });
            if let Some((i, r)) = row {
                if let Some(full) = self.p_rows.get(i) {
                    dc.select_font(FontSlot::Base, false);
                    let lh = dc.text_height();
                    let pad = self.s(8.0);
                    let b = self.bounds;
                    let lines = wrap(dc, full, b.w - self.s(24.0) - pad * 2);
                    let tw = lines.iter().map(|l| dc.text_width(l)).max().unwrap_or(0);
                    let bw = tw + pad * 2;
                    let bh = lh * lines.len() as i32 + pad * 2;
                    let bx =
                        r.x.min(b.right() - bw - self.s(12.0))
                            .max(b.x + self.s(12.0));
                    let by = if r.bottom() + bh + self.s(4.0) <= b.bottom() {
                        r.bottom() + self.s(4.0)
                    } else {
                        r.y - bh - self.s(4.0)
                    };
                    let br = Rect::new(bx, by, bw, bh);
                    dc.shadow(br, th.text, nexa_ctl::tokens::Elevation::Mid, self.s(6.0));
                    dc.fill_round_rect(br, self.s(4.0), th.panel_bg);
                    dc.stroke_round_rect(br, self.s(4.0), th.border, 1.0);
                    let mut yy = by + pad;
                    for l in &lines {
                        dc.text(bx + pad, yy, br, l, th.text);
                        yy += lh;
                    }
                }
            }
        }
        if self.page == Page::Chat && self.attach_menu.is_open() {
            self.attach_menu.paint(dc, th);
        }
        if self.page == Page::Chat {
            if let Some((_, p)) = &self.picker {
                p.paint(dc, th);
            }
        }
        // 첨부 미리보기 오버레이(가운데 · 이미지는 비율 유지 · 안내 글).
        if let (Page::Chat, Some((_, img, info))) = (self.page, self.preview_cache.as_ref()) {
            let b = self.bounds;
            let pad = self.s(12.0);
            dc.select_font(FontSlot::Base, false);
            let lh = dc.text_height();
            let info_lines: Vec<&str> = info.lines().collect();
            let max_w = (b.w * 4 / 5).max(self.s(200.0));
            let max_h = (b.h * 3 / 4).max(self.s(120.0));
            let (iw, ih) = match img {
                Some(im) => {
                    let (w0, h0) = (im.w.max(1) as i32, im.h.max(1) as i32);
                    let avail_h =
                        (max_h - pad * 2 - lh * (info_lines.len() as i32 + 1)).max(self.s(40.0));
                    let avail_w = max_w - pad * 2;
                    let sc = (avail_w as f32 / w0 as f32)
                        .min(avail_h as f32 / h0 as f32)
                        .min(1.0);
                    (((w0 as f32) * sc) as i32, ((h0 as f32) * sc) as i32)
                }
                None => (0, 0),
            };
            let text_w = info_lines
                .iter()
                .map(|l| dc.text_width(l))
                .max()
                .unwrap_or(0)
                .min(max_w - pad * 2);
            let pw = iw.max(text_w).max(self.s(160.0)) + pad * 2;
            let ph = ih
                + lh * (info_lines.len() as i32 + 1)
                + pad * 2
                + if ih > 0 { self.s(6.0) } else { 0 };
            let r = Rect::new(b.x + (b.w - pw) / 2, b.y + (b.h - ph) / 2, pw, ph);
            dc.fill_rect_alpha(b, th.text, 0.25);
            dc.shadow(r, th.text, nexa_ctl::tokens::Elevation::Mid, self.s(8.0));
            dc.fill_round_rect(r, self.s(6.0), th.panel_bg);
            dc.stroke_round_rect(r, self.s(6.0), th.border, 1.0);
            let mut y = r.y + pad;
            if let Some(im) = img {
                dc.image_scaled(Rect::new(r.x + (r.w - iw) / 2, y, iw, ih), im, r);
                y += ih + self.s(6.0);
            }
            for l in &info_lines {
                let shown = nexa_ctl::draw::ellipsize_middle(dc, l, r.w - pad * 2);
                dc.text(r.x + pad, y, r, &shown, th.text);
                y += lh;
            }
            dc.text(r.x + pad, y, r, t(Msg::AiPreviewClose), th.text_dim);
        }
        if self.page == Page::Chat && !self.slash.is_empty() && self.slash_rect.w > 0 {
            let r = self.slash_rect;
            dc.shadow(r, th.text, nexa_ctl::tokens::Elevation::Mid, self.s(4.0));
            dc.fill_round_rect(r, self.s(4.0), th.panel_bg);
            dc.stroke_round_rect(r, self.s(4.0), th.border, 1.0);
            dc.select_font(FontSlot::Base, false);
            let row_h = self.s(24.0);
            let mut y = r.y + self.s(4.0);
            for (k, &i) in self.slash.iter().enumerate() {
                let (name, _, desc) = SLASH[i];
                let rr = Rect::new(r.x + 1, y, r.w - 2, row_h);
                if k == self.slash_sel {
                    dc.fill_rect(rr, th.sel_bg);
                }
                let ty = dc.text_center_y(y, row_h);
                dc.select_font(FontSlot::Base, true);
                dc.text(rr.x + self.s(8.0), ty, rr, name, th.text);
                let nw = dc.text_width(name);
                dc.select_font(FontSlot::Base, false);
                dc.text(rr.x + self.s(16.0) + nw, ty, rr, t(desc), th.text_dim);
                y += row_h;
            }
        }
        self.composer.paint_popup(dc, th);
        if self.page != Page::Chat {
            if let Some((_, p)) = &self.picker {
                p.paint(dc, th);
            }
            for tb in [
                &self.p_name,
                &self.p_url,
                &self.p_ws,
                &self.p_key,
                &self.p_issuer,
                &self.p_client,
                &self.p_rule,
                &self.p_org,
                &self.p_sa,
            ] {
                tb.paint_popup(dc, th);
            }
        }
    }

    /// 헤드리스 덤프(V1).
    pub(crate) fn dump_text(&self, sess: &Session, info: &ViewInfo) -> String {
        let mut s = format!(
            "page={:?} busy={} msgs={} attachments={} composer={:?} approval={} sel={:?}\n",
            self.page,
            info.busy,
            sess.messages.len(),
            sess.attachments.len(),
            self.composer.text(),
            info.approval.as_ref().map(|a| a.1.as_str()).unwrap_or(""),
            self.sel
        );
        for m in &sess.messages {
            let k = match &m.kind {
                Kind::User => "user".to_string(),
                Kind::Assistant => "assistant".to_string(),
                Kind::ToolCall { name, input } => format!("tool_call:{name} {input}"),
                Kind::ToolResult { name, ok } => format!("tool_result:{name}:{ok}"),
                Kind::Approval { tool } => format!("approval:{tool}"),
                Kind::Error => "error".to_string(),
                Kind::Note => "note".to_string(),
                Kind::File { created } => {
                    format!("file:{}", if *created { "created" } else { "changed" })
                }
            };
            let first = m.text.lines().next().unwrap_or("");
            s.push_str(&format!("  [{k}] {first}\n"));
        }
        s
    }
}

/// 메시지 하나 → 줄(역할 줄 · 본문 줄 바꿈 · 코드 블록 · 마크다운 한 줄 변환) · `who` = 어시스턴트 역할 이름(Claude/Codex).
fn layout_msg(
    dc: &mut dyn DrawCtx,
    m: &ChatMsg,
    w: i32,
    code_i: &mut usize,
    codes: &mut Vec<String>,
    who: &str,
    code_wrap: bool,
) -> Vec<Line> {
    let mut out = Vec::new();
    let (role, body_kind) = match &m.kind {
        Kind::User => (t(Msg::AiRoleYou).to_string(), LineKind::Text),
        Kind::Assistant => (who.to_string(), LineKind::Text),
        Kind::ToolCall { name, input } => {
            let short: String = input.chars().take(160).collect();
            (
                format!("{} ⚙ {name} {short}", super::wall_time(m.at)),
                LineKind::Dim,
            )
        }
        Kind::ToolResult { name, ok } => (
            format!(
                "{} {}",
                if *ok { "→" } else { "✗" },
                if name.is_empty() { "result" } else { name }
            ),
            LineKind::Dim,
        ),
        Kind::Approval { tool } => (tf(Msg::AiApprovalTitle, &[tool]), LineKind::Text),
        Kind::Error => (t(Msg::AiErrorTitle).to_string(), LineKind::Error),
        Kind::Note => (String::new(), LineKind::Dim),
        // 파일 링크 줄은 `rebuild_lines`가 따로 만든다(여기로 오지 않는다).
        Kind::File { .. } => (String::new(), LineKind::Dim),
    };
    if !role.is_empty() {
        let kind = if matches!(m.kind, Kind::User | Kind::Assistant | Kind::Approval { .. }) {
            LineKind::Role
        } else {
            body_kind
        };
        for l in wrap(dc, &role, w) {
            out.push(Line { text: l, kind });
        }
    }
    let text = if matches!(m.kind, Kind::ToolCall { .. }) {
        String::new()
    } else {
        m.text.clone()
    };
    if matches!(m.kind, Kind::ToolResult { .. }) {
        // 결과는 앞 6줄만.
        let short: Vec<&str> = text.lines().take(6).collect();
        for l in short {
            for w_ in wrap(dc, l, w) {
                out.push(Line {
                    text: w_,
                    kind: LineKind::Dim,
                });
            }
        }
        if text.lines().count() > 6 {
            out.push(Line {
                text: "…".into(),
                kind: LineKind::Dim,
            });
        }
        return out;
    }
    let mut in_code = false;
    let mut code_buf = String::new();
    let mut local = 0usize;
    // ★ 코드 상자는 마지막 줄 아래로 몇 px 더 내려온다 — 바로 다음 줄이 글이면 상자 테두리와 겹쳤다(사용자 11-12) → 빈 줄 하나를 둔다.
    let mut after_code = false;
    let raws: Vec<&str> = text.split('\n').collect();
    let mut ri = 0usize;
    while ri < raws.len() {
        let raw = raws[ri];
        ri += 1;
        if let Some(rest) = raw.trim_start().strip_prefix("```") {
            if in_code {
                codes.push(std::mem::take(&mut code_buf));
                *code_i += 1;
                push_block_result(&mut out, m, local);
                local += 1;
                in_code = false;
                after_code = true;
            } else {
                if std::mem::take(&mut after_code) {
                    out.push(Line {
                        text: String::new(),
                        kind: LineKind::Blank,
                    });
                }
                in_code = true;
                let lang = rest.trim();
                out.push(Line {
                    text: if lang.is_empty() {
                        "code".into()
                    } else {
                        lang.to_string()
                    },
                    kind: LineKind::CodeHead(*code_i),
                });
            }
            continue;
        }
        if in_code {
            if !code_buf.is_empty() {
                code_buf.push('\n');
            }
            code_buf.push_str(raw);
            // 코드 줄: 줄바꿈이 켜졌으면 상자 폭에서 접고(탭은 4칸으로 펴서 잰다) · 꺼졌으면 그대로(그릴 때 상자 폭에서 자른다 · 복사는 전체).
            if code_wrap && !raw.is_empty() {
                let flat = raw.replace('\t', "    ");
                for piece in wrap(dc, &flat, (w - w / 8).max(40)) {
                    out.push(Line {
                        text: piece,
                        kind: LineKind::Code,
                    });
                }
            } else {
                out.push(Line {
                    text: raw.to_string(),
                    kind: LineKind::Code,
                });
            }
        } else if matches!(m.kind, Kind::User | Kind::Assistant)
            && table_cells(raw).is_some()
            && raws.get(ri).is_some_and(|n| is_table_sep(n))
        {
            // ★ 마크다운 표: 머리 줄 + 구분 줄(건너뜀) + 본문 줄들 — 칸은 탭으로 이어 두고 그릴 때 열 폭을 맞춘다.
            if std::mem::take(&mut after_code) {
                out.push(Line {
                    text: String::new(),
                    kind: LineKind::Blank,
                });
            }
            let head = table_cells(raw).unwrap_or_default();
            ri += 1;
            let mut body: Vec<Vec<String>> = Vec::new();
            while ri < raws.len() {
                let Some(cells) = table_cells(raws[ri]) else {
                    break;
                };
                body.push(cells);
                ri += 1;
            }
            table_lines(dc, &head, &body, w, &mut out);
        } else if raw.trim().is_empty() {
            after_code = false;
            out.push(Line {
                text: String::new(),
                kind: LineKind::Blank,
            });
        } else {
            if std::mem::take(&mut after_code) {
                out.push(Line {
                    text: String::new(),
                    kind: LineKind::Blank,
                });
            }
            let (text, kind) = if matches!(m.kind, Kind::User | Kind::Assistant) {
                md_line(raw, body_kind)
            } else {
                (raw.to_string(), body_kind)
            };
            // 제목은 굵은 글꼴이 더 넓다 — 조금 좁게 접는다.
            let ww = if kind == LineKind::Head {
                w - w / 10
            } else {
                w
            };
            for l in wrap(dc, &text, ww) {
                out.push(Line { text: l, kind });
            }
        }
    }
    if in_code {
        // 스트리밍 중 닫히지 않은 블록.
        codes.push(code_buf);
        *code_i += 1;
        push_block_result(&mut out, m, local);
    }
    for a in &m.attachments {
        out.push(Line {
            text: format!("📎 {a}"),
            kind: LineKind::Dim,
        });
    }
    out
}

/// ★ 마크다운 한 줄 → 표시 글·종류(110 §6 "마크다운 렌더 = 2차" · 11-11): 제목(`#`) = 굵게 · 목록(`-`/`*`/`+` · `1.`) = `•`/번호 +
/// 들여쓰기(체크박스 ☐/☑) · 인용(`>`) = 흐리게 `│` · 구분선(`---`/`***`) = 선 · 굵게 표식 `**x**`는 벗긴다. 인라인 코드 백틱은
/// 그대로(고정폭 글꼴이 없으니 표식이 뜻을 전한다) · 표(`|`)도 그대로. 코드 블록 안·도구 결과에는 적용하지 않는다.
/// 마크다운 표의 한 줄(`| a | b |`) → 칸(굵게 표시 제거 · 탭은 공백으로). 표 줄이 아니면 None.
fn table_cells(raw: &str) -> Option<Vec<String>> {
    let t = raw.trim();
    if !t.starts_with('|') || t.len() < 2 {
        return None;
    }
    let inner = t.strip_prefix('|')?;
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    Some(
        inner
            .split('|')
            .map(|c| strip_bold(c.trim()).replace('\t', " ").replace('`', ""))
            .collect(),
    )
}

/// 표의 구분 줄(`|---|:--:|`)인가.
fn is_table_sep(raw: &str) -> bool {
    let t = raw.trim();
    t.starts_with('|') && t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn md_line(raw: &str, base: LineKind) -> (String, LineKind) {
    let trimmed = raw.trim_start();
    let pad = " ".repeat((raw.len() - trimmed.len()).min(8));
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
        return (strip_bold(trimmed[hashes..].trim()), LineKind::Head);
    }
    let marks = trimmed.chars().filter(|c| *c == '-' || *c == '*').count();
    if marks >= 3
        && (trimmed.chars().all(|c| c == '-' || c == ' ')
            || trimmed.chars().all(|c| c == '*' || c == ' '))
    {
        return ("────────────".into(), LineKind::Dim);
    }
    if trimmed == ">" {
        return (format!("{pad}│"), LineKind::Dim);
    }
    if let Some(rest) = trimmed.strip_prefix("> ") {
        return (format!("{pad}│ {}", strip_bold(rest)), LineKind::Dim);
    }
    for b in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(b) {
            let rest = if let Some(r) = rest.strip_prefix("[ ] ") {
                format!("☐ {r}")
            } else if let Some(r) = rest
                .strip_prefix("[x] ")
                .or_else(|| rest.strip_prefix("[X] "))
            {
                format!("☑ {r}")
            } else {
                rest.to_string()
            };
            return (format!("{pad}• {}", strip_bold(&rest)), base);
        }
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) && trimmed[digits..].starts_with(". ") {
        return (format!("{pad}{}", strip_bold(trimmed)), base);
    }
    (strip_bold(raw), base)
}

/// `**굵게**` 표식 제거(짝이 있을 때만 — SQL `a**2` 같은 홑 표식은 보존).
fn strip_bold(s: &str) -> String {
    if s.matches("**").count() >= 2 {
        s.replace("**", "")
    } else {
        s.to_string()
    }
}

/// 메시지 배치 캐시 키 — 글 길이 + [실행] 결과 길이(결과가 붙으면 다시 배치).
/// 만든 시각도 섞는다(11-14): 치워 둔 배치를 다시 쓸 때 길이만 같은 다른 메시지를 같은 것으로 보지 않게.
fn msg_key(m: &ChatMsg) -> u64 {
    let n = m.text.len() + m.block_results.iter().map(|r| r.1.len() + 1).sum::<usize>();
    (n as u64) ^ m.at.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((m.attachments.len() as u64) << 56)
}

/// [실행] 결과를 코드 상자 안 꼬리 줄로(앞 12줄 · 한 줄 200자 · 실패는 경고색).
fn push_block_result(out: &mut Vec<Line>, m: &ChatMsg, local: usize) {
    let Some((_, text, ok)) = m.block_results.iter().find(|r| r.0 == local) else {
        return;
    };
    let kind = if *ok {
        LineKind::Result
    } else {
        LineKind::ResultErr
    };
    out.push(Line {
        text: format!("── {} ──", t(Msg::AiResultHead)),
        kind,
    });
    for (n, l) in text.lines().enumerate() {
        if n == 12 {
            out.push(Line {
                text: "…".into(),
                kind,
            });
            break;
        }
        out.push(Line {
            text: l.chars().take(200).collect(),
            kind,
        });
    }
}

/// 단어 단위 줄 바꿈(한 단어가 폭을 넘으면 글자 단위).
///
/// ★ 표 열 폭 배분(순수 · 11-19): 자연 폭(`natural` = 열마다 가장 넓은 칸 글)의 합이 `avail` 안이면 그대로 · 넘으면 **좁은 열부터
/// 자연 폭을 주고 남은 폭을 남은 열에 고르게** 나눈다(짧은 열 = 줄, 코드 같은 것은 안 접히고 긴 설명 열만 접힌다) · 열 하한 `min_w`
/// (자연 폭이 그보다 좁으면 자연 폭).
pub(crate) fn table_fit(natural: &[i32], avail: i32, min_w: i32) -> Vec<i32> {
    let n = natural.len();
    if natural.iter().sum::<i32>() <= avail {
        return natural.to_vec();
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| natural[i]);
    let mut out = vec![0i32; n];
    let mut left = avail.max(0);
    for (k, &i) in order.iter().enumerate() {
        let share = left / (n - k) as i32;
        let w = natural[i].min(share).max(min_w.min(natural[i]));
        out[i] = w;
        left = (left - w).max(0);
    }
    out
}

/// ★ 마크다운 표 → 화면 줄(사용자 11-19 "표처럼 내용을 전달하는 것은 자동으로 줄바꿈" · 코드 블록의 줄바꿈 토글과 무관하게 **항상**):
/// 열 폭을 대본 폭 `w` 안으로 배분([`table_fit`])하고 칸 글을 그 폭에서 접는다([`wrap`]) → 한 행 = 가장 많이 접힌 칸의 줄 수만큼의
/// 줄(첫 줄 `TableRow` · 이어지는 줄 `TableCont` · 머리는 전부 `TableHead`) · 줄마다 칸의 그 줄 조각을 탭으로 잇는다(그리기·선택은
/// 종전 "표 줄 = 탭으로 이은 칸" 그대로 · 줄 높이 고정 유지).
fn table_lines(
    dc: &mut dyn DrawCtx,
    head: &[String],
    body: &[Vec<String>],
    w: i32,
    out: &mut Vec<Line>,
) {
    let n = body
        .iter()
        .map(Vec::len)
        .chain([head.len()])
        .max()
        .unwrap_or(0);
    // 열 간격 어림 — 그릴 때의 간격(`s(14)`)보다 작지 않게(글꼴과 함께 커진다) → 접은 뒤의 열 합이 그릴 때 폭을 넘지 않는다.
    let gap = dc.text_width("MM").max(14);
    let min_w = dc.text_width("MMM").max(24);
    let mut natural = vec![0i32; n];
    dc.select_font(FontSlot::Base, true);
    for (ci, c) in head.iter().enumerate() {
        natural[ci] = natural[ci].max(dc.text_width(c));
    }
    dc.select_font(FontSlot::Base, false);
    for r in body {
        for (ci, c) in r.iter().enumerate() {
            natural[ci] = natural[ci].max(dc.text_width(c));
        }
    }
    let cols = table_fit(&natural, w - gap * n as i32, min_w);
    let emit = |dc: &mut dyn DrawCtx,
                cells: &[String],
                first: LineKind,
                rest: LineKind,
                out: &mut Vec<Line>| {
        let parts: Vec<Vec<String>> = cells
            .iter()
            .enumerate()
            .map(|(ci, c)| {
                if dc.text_width(c) <= cols[ci] {
                    vec![c.clone()]
                } else {
                    let mut pieces = wrap(dc, c, cols[ci]);
                    keep_break_spaces(c, &mut pieces);
                    pieces
                }
            })
            .collect();
        let k = parts.iter().map(Vec::len).max().unwrap_or(1).max(1);
        for j in 0..k {
            let text = parts
                .iter()
                .map(|c| c.get(j).map_or("", String::as_str))
                .collect::<Vec<_>>()
                .join("\t");
            out.push(Line {
                text,
                kind: if j == 0 { first } else { rest },
            });
        }
    };
    dc.select_font(FontSlot::Base, true);
    emit(dc, head, LineKind::TableHead, LineKind::TableHead, out);
    dc.select_font(FontSlot::Base, false);
    for r in body {
        emit(dc, r, LineKind::TableRow, LineKind::TableCont, out);
    }
}

/// 접힌 칸 조각에 **원문의 띄어쓰기를 되돌려 붙인다**(T-493): [`wrap`]은 빈칸에서 접으며 그 빈칸을 버리고, 긴 낱말은 글자 사이에서
/// 접는다 — 조각만으로는 다시 이을 때 빈칸이 있었는지 알 수 없다 → 빈칸에서 접힌 조각 끝에 그 빈칸을 남겨 두면 **그대로 이어 붙인
/// 것 = 원문**이다(줄 끝 빈칸은 보이지 않고 폭 계산에서도 뺀다). 조각이 원문과 어긋나면(있을 수 없지만) 거기서 그만둔다.
fn keep_break_spaces(src: &str, pieces: &mut [String]) {
    let last = pieces.len().saturating_sub(1);
    let mut pos = 0usize;
    for (j, p) in pieces.iter_mut().enumerate() {
        if !src[pos..].starts_with(p.as_str()) {
            return;
        }
        pos += p.len();
        if j < last && src[pos..].starts_with(' ') {
            p.push(' ');
            pos += 1;
        }
    }
}

/// `f`가 표 줄이면 그 줄이 든 **행**의 화면 줄 범위 [시작, 끝) — 본문 행 = `TableRow` + 이어지는 `TableCont` · 머리 행 = 이어진
/// `TableHead`(표마다 머리는 한 행). 표 줄이 아니면 `None`.
fn table_row_span(flat: &[&Line], f: usize) -> Option<(usize, usize)> {
    let kind = flat.get(f)?.kind;
    let (mut s0, mut e0) = (f, f + 1);
    match kind {
        LineKind::TableHead => {
            while s0 > 0 && flat[s0 - 1].kind == LineKind::TableHead {
                s0 -= 1;
            }
            while e0 < flat.len() && flat[e0].kind == LineKind::TableHead {
                e0 += 1;
            }
        }
        LineKind::TableRow | LineKind::TableCont => {
            while s0 > 0 && flat[s0].kind == LineKind::TableCont {
                s0 -= 1;
            }
            while e0 < flat.len() && flat[e0].kind == LineKind::TableCont {
                e0 += 1;
            }
        }
        _ => return None,
    }
    Some((s0, e0))
}

/// 한 행의 화면 줄들 → 복사할 한 줄(칸 = 탭 · 칸마다 조각을 그대로 이어 붙이고 끝 빈칸은 뗀다 · [`keep_break_spaces`]).
fn table_row_text(rows: &[&Line]) -> String {
    let mut cells: Vec<String> = Vec::new();
    for l in rows {
        for (ci, piece) in l.text.split('\t').enumerate() {
            if ci == cells.len() {
                cells.push(String::new());
            }
            cells[ci].push_str(piece);
        }
    }
    cells
        .iter()
        .map(|c| c.trim_end())
        .collect::<Vec<_>>()
        .join("\t")
}

/// ★ 폭은 **단어마다 한 번** 재서 더한다(11-14 · 종전 = 단어를 붙일 때마다 후보 줄 전체를 다시 재서 줄 길이의 제곱에 비례 —
/// 긴 대화를 처음 배치할 때의 멈춤). 더한 값은 커닝·반올림 때문에 실제 폭과 조금 다를 수 있으므로, 한도에서 여유(`slack`) 안에
/// 들 때만 후보 줄을 실제로 잰다(그 밖에는 더한 값으로 판정).
pub(crate) fn wrap(dc: &mut dyn DrawCtx, text: &str, max_w: i32) -> Vec<String> {
    const SLACK: i32 = 4;
    let space_w = dc.text_width(" ");
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0i32;
    // 지금 줄에 든 단어 수(더한 값의 오차 여유를 단어 수만큼 넓힌다).
    let mut cur_n = 0i32;
    for word in text.split(' ') {
        let ww = dc.text_width(word);
        if cur.is_empty() {
            if ww <= max_w {
                cur.push_str(word);
                cur_w = ww;
                cur_n = 1;
                continue;
            }
        } else {
            let est = cur_w + space_w + ww;
            let slack = SLACK + cur_n;
            let mut exact = None;
            let fits = if est + slack <= max_w {
                true
            } else if est - slack > max_w {
                false
            } else {
                let real = dc.text_width(&format!("{cur} {word}"));
                exact = Some(real);
                real <= max_w
            };
            if fits {
                cur.push(' ');
                cur.push_str(word);
                cur_w = exact.unwrap_or(est);
                cur_n += 1;
                continue;
            }
            lines.push(std::mem::take(&mut cur));
            if ww <= max_w {
                cur.push_str(word);
                cur_w = ww;
                cur_n = 1;
                continue;
            }
        }
        // 긴 단어는 글자 단위.
        let mut piece = String::new();
        let mut piece_w = 0i32;
        let mut piece_n = 0i32;
        let mut buf = [0u8; 4];
        for ch in word.chars() {
            let cw = dc.text_width(ch.encode_utf8(&mut buf));
            if !piece.is_empty() {
                let est = piece_w + cw;
                let slack = SLACK + piece_n / 4;
                let over = if est - slack > max_w {
                    true
                } else if est + slack <= max_w {
                    false
                } else {
                    piece.push(ch);
                    let real = dc.text_width(&piece);
                    piece.pop();
                    // 실제 폭으로 맞춰 둔다(오차가 쌓이지 않게).
                    piece_w = real - cw;
                    real > max_w
                };
                if over {
                    lines.push(std::mem::take(&mut piece));
                    piece_w = 0;
                    piece_n = 0;
                }
            }
            piece.push(ch);
            piece_w += cw;
            piece_n += 1;
        }
        cur = piece;
        cur_w = piece_w;
        cur_n = 1;
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

/// ★ 기본 레벨의 도구 한 줄(사용자 11-12 "어떤 행위가 진행 중인지 1줄 로그"): 짧은 도구 이름 + 핵심 인자 요약(한 줄 · 70자).
pub(crate) fn tool_brief(name: &str, input: &str) -> String {
    let short = super::bridge::tool_short_name(name);
    let arg = nsql_settings::json::parse(input)
        .ok()
        .and_then(|v| {
            [
                "sql", "query", "name", "id", "key", "path", "profile", "text",
            ]
            .iter()
            .map(|k| super::jstr(&v, k))
            .find(|s| !s.trim().is_empty())
        })
        .unwrap_or_default();
    let flat = arg.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return short.to_string();
    }
    let mut cut: String = flat.chars().take(70).collect();
    if flat.chars().count() > 70 {
        cut.push('…');
    }
    format!("{short} · {cut}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn markdown_table_lines_are_detected() {
        assert_eq!(
            super::table_cells("| a | **b** |").expect("row"),
            vec!["a".to_string(), "b".to_string()]
        );
        assert!(super::table_cells("plain text").is_none());
        assert!(super::is_table_sep("|---|:--:|"));
        assert!(!super::is_table_sep("| a | b |"));
    }

    #[test]
    fn tool_brief_shows_short_name_and_flat_argument() {
        assert_eq!(
            super::tool_brief(
                "mcp__nexa-sql__run_query",
                "{\"sql\":\"SELECT  1\\nFROM dual\"}"
            ),
            "run_query · SELECT 1 FROM dual"
        );
        assert_eq!(super::tool_brief("session_info", "{}"), "session_info");
        let long = format!("{{\"query\":\"{}\"}}", "x".repeat(100));
        assert!(super::tool_brief("search_objects", &long).ends_with('…'));
    }

    use super::*;

    struct W;
    impl DrawCtx for W {
        fn fill_rect(&mut self, _r: Rect, _c: nexa_ctl::Color) {}
        fn text_opaque(
            &mut self,
            _x: i32,
            _y: i32,
            _c: Rect,
            _t: &str,
            _f: nexa_ctl::Color,
            _b: nexa_ctl::Color,
        ) {
        }
        fn text(&mut self, _x: i32, _y: i32, _c: Rect, _t: &str, _f: nexa_ctl::Color) {}
        fn text_width(&mut self, text: &str) -> i32 {
            text.chars().count() as i32 * 8
        }
    }

    /// ★ 11-19: 표 열 배분 — 폭 안이면 자연 폭 · 넘으면 좁은 열은 그대로 두고 넓은 열만 줄인다 · 합은 폭 안.
    #[test]
    fn table_fit_keeps_narrow_columns_and_shares_the_rest() {
        assert_eq!(table_fit(&[40, 80, 120], 300, 24), vec![40, 80, 120]);
        let got = table_fit(&[16, 400, 300], 316, 24);
        assert_eq!(got[0], 16, "좁은 열(줄 번호)은 그대로");
        assert_eq!(got.iter().sum::<i32>(), 316, "{got:?}");
        assert_eq!(got[1], got[2], "넓은 두 열은 고르게");
        // 한 열만 넓다 = 그 열이 남은 폭을 다 쓴다.
        assert_eq!(table_fit(&[16, 1000, 40], 256, 24), vec![16, 200, 40]);
        // 폭이 터무니없이 좁아도 하한(자연 폭이 더 좁으면 자연 폭).
        assert_eq!(table_fit(&[16, 400], 20, 24), vec![16, 24]);
        assert_eq!(table_fit(&[], 100, 24), Vec::<i32>::new());
    }

    /// ★ 11-19(사용자 "표는 자동으로 줄바꿈"): 좁은 폭에서 긴 칸이 접히고(행 = 여러 줄 · 첫 줄 TableRow · 나머지 TableCont), 어느 줄도
    /// 그 열 폭을 넘지 않으며, 줄들을 다시 이으면 원문 칸이 된다 · 넓은 폭에서는 종전과 같은 한 줄씩.
    #[test]
    fn table_rows_wrap_to_the_transcript_width() {
        let mut dc = W;
        let m = ChatMsg::new(
            Kind::Assistant,
            "| 줄 | 문제 | 조치 |\n|---|---|---|\n\
             | 80 | AND A.STR 가 중간에 끊겨 문법 오류 입니다 | 삭제하거나 조건을 완성 하세요 |\n\
             | 67 | 함수 없음 | 변경 |",
        );
        let lay = |dc: &mut W, w: i32| {
            let mut ci = 0usize;
            let mut codes = Vec::new();
            layout_msg(dc, &m, w, &mut ci, &mut codes, "", false)
        };
        let table = |ls: &[Line]| -> Vec<(LineKind, Vec<String>)> {
            ls.iter()
                .filter(|l| {
                    matches!(
                        l.kind,
                        LineKind::TableHead | LineKind::TableRow | LineKind::TableCont
                    )
                })
                .map(|l| (l.kind, l.text.split('\t').map(str::to_string).collect()))
                .collect()
        };
        // 넓다 = 접힘 없음.
        let wide = table(&lay(&mut dc, 2000));
        assert_eq!(wide.len(), 3);
        assert!(wide.iter().all(|(k, _)| *k != LineKind::TableCont));
        // 좁다(글자 8px · 폭 320) = 첫 본문 행이 여러 줄.
        let narrow = table(&lay(&mut dc, 320));
        let kinds: Vec<LineKind> = narrow.iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds[0], LineKind::TableHead);
        assert_eq!(kinds[1], LineKind::TableRow);
        assert!(kinds.contains(&LineKind::TableCont), "{kinds:?}");
        assert_eq!(
            kinds.iter().filter(|k| **k == LineKind::TableRow).count(),
            2,
            "행은 둘"
        );
        assert_eq!(
            *kinds.last().expect("last"),
            LineKind::TableRow,
            "짧은 행은 한 줄"
        );
        // 모든 줄이 세 칸 · 열마다 폭 합이 대본 폭 안(간격 14px 포함).
        assert!(narrow.iter().all(|(_, c)| c.len() == 3));
        let col_w = |ci: usize| {
            narrow
                .iter()
                .map(|(_, c)| c[ci].trim_end().chars().count() as i32 * 8)
                .max()
                .unwrap_or(0)
        };
        let total: i32 = (0..3).map(|ci| col_w(ci) + 14).sum();
        assert!(total <= 320, "열 합 {total} ≤ 320");
        // 첫 행의 둘째 칸을 다시 이으면 원문.
        let end = kinds
            .iter()
            .enumerate()
            .skip(2)
            .find(|(_, k)| **k == LineKind::TableRow)
            .map_or(kinds.len(), |(i, _)| i);
        // (T-493: 빈칸에서 접힌 조각은 끝에 그 빈칸을 남긴다 → 그대로 이어 붙이면 원문.)
        let joined: Vec<&str> = narrow[1..end].iter().map(|(_, c)| c[1].as_str()).collect();
        assert_eq!(
            joined.concat().trim_end(),
            "AND A.STR 가 중간에 끊겨 문법 오류 입니다"
        );
        // ★ T-493: 여러 줄에 걸친 선택 = 표는 행 단위(칸 = 탭 · 접힌 칸은 다시 이어서) · 행의 일부만 걸쳐도 그 행 전체.
        let lines = lay(&mut dc, 320);
        let first_table = lines
            .iter()
            .position(|l| l.kind == LineKind::TableHead)
            .expect("표 머리");
        let cont = lines
            .iter()
            .position(|l| l.kind == LineKind::TableCont)
            .expect("이어지는 줄");
        let n = lines.len();
        let mut v = AiView {
            lines: vec![lines],
            ..Default::default()
        };
        v.sel = Some(((first_table, 0), (n - 1, 999)));
        assert_eq!(
            v.selection_text().as_deref(),
            Some(
                "줄\t문제\t조치\n\
                 80\tAND A.STR 가 중간에 끊겨 문법 오류 입니다\t삭제하거나 조건을 완성 하세요\n\
                 67\t함수 없음\t변경"
            )
        );
        // 이어지는 줄 한가운데서 시작해 다음 행 중간까지 = 두 행 전체.
        v.sel = Some(((cont, 2), (n - 1, 1)));
        assert_eq!(
            v.selection_text().as_deref(),
            Some(
                "80\tAND A.STR 가 중간에 끊겨 문법 오류 입니다\t삭제하거나 조건을 완성 하세요\n\
                 67\t함수 없음\t변경"
            )
        );
        // 한 화면 줄 안의 선택 = 종전대로 글자 경계까지.
        v.sel = Some(((n - 1, 0), (n - 1, 2)));
        assert_eq!(v.selection_text().as_deref(), Some("67"));
        // 긴 낱말이 글자 사이에서 접히면 빈칸 없이 이어진다 · 빈칸에서 접히면 빈칸이 돌아온다.
        let mut pieces = vec!["abc".to_string(), "def".to_string(), "gh".to_string()];
        keep_break_spaces("abcdef gh", &mut pieces);
        assert_eq!(pieces.concat(), "abcdef gh");
        assert_eq!(pieces, vec!["abc", "def ", "gh"]);
    }

    /// ★ 11-19(사용자 "프롬프트 상자에서 누르고 영역 밖에서 놓으면 눌린 상태 유지"): 작성 상자 끌기 = `drag_active`(호스트가 영역 밖의
    /// 이동·놓기를 이 뷰로 보내는 조건) · 밖 좌표의 MouseUp으로 풀린다.
    /// ★ T-485 (d) 고르기 팝업의 바깥 클릭(11-16): 팝업을 연 그 버튼을 다시 누르면 **닫기만**(같은 클릭이 버튼에 닿아 다시 열리지
    /// 않는다 = 삼킨다) · 그 밖의 바깥 클릭은 닫고 그대로 진행한다.
    #[test]
    fn picker_reclick_on_its_opener_only_closes() {
        use super::*;
        use crate::ai::picker::{PickItem, Picker};
        let opener = Rect::new(10, 10, 80, 20);
        let host = Rect::new(0, 0, 400, 300);
        let open = |v: &mut AiView| {
            let items = vec![PickItem {
                id: "a".into(),
                title: "A".into(),
                desc: String::new(),
            }];
            v.buttons = vec![(Btn::SideSessions, opener)];
            v.picker = Some((
                Btn::SideSessions,
                Picker::new("t", items, None, Vec::new(), opener, host, 16, 1.0),
            ));
        };
        let down = |x: i32, y: i32| InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        };
        let mut v = AiView::default();
        open(&mut v);
        let _ = v.take_actions();
        assert!(v.on_event(&down(opener.x + 5, opener.y + 5)), "삼킨다");
        assert!(v.picker.is_none(), "닫혔다");
        assert!(
            v.take_actions().is_empty(),
            "다시 열거나 다른 동작을 내지 않는다"
        );
        // 그 밖의 바깥 클릭 = 닫고 그대로 진행(삼키는지는 그 자리의 컨트롤이 정한다).
        open(&mut v);
        let _ = v.on_event(&down(host.w - 3, host.h - 3));
        assert!(v.picker.is_none());
    }

    #[test]
    fn composer_drag_counts_as_drag_and_releases_outside() {
        let mut v = AiView::default();
        v.set_composer_text("hello world");
        assert!(!v.drag_active());
        let b = v.composer.bounds();
        let mut inv = Invalidations::default();
        v.composer.on_event(
            &InputEvent::MouseDown {
                x: b.x + 4,
                y: b.y + 4,
                shift: false,
                primary: false,
            },
            &mut inv,
        );
        if v.composer.is_dragging() {
            assert!(v.drag_active(), "작성 상자 끌기도 끌기");
            v.on_event(&InputEvent::MouseUp { x: -500, y: -500 });
            assert!(!v.composer.is_dragging() && !v.drag_active());
        }
    }

    /// 종전 줄 바꿈(후보 줄 전체를 매번 잰다) — 새 구현의 대조 기준.
    fn wrap_naive(dc: &mut dyn DrawCtx, text: &str, max_w: i32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut cur = String::new();
        for word in text.split(' ') {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if dc.text_width(&cand) <= max_w || cur.is_empty() && dc.text_width(word) <= max_w {
                cur = cand;
                continue;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            let mut piece = String::new();
            for ch in word.chars() {
                let mut p2 = piece.clone();
                p2.push(ch);
                if dc.text_width(&p2) > max_w && !piece.is_empty() {
                    lines.push(std::mem::take(&mut piece));
                }
                piece.push(ch);
            }
            cur = piece;
        }
        if !cur.is_empty() || lines.is_empty() {
            lines.push(cur);
        }
        lines
    }

    /// 줄 바꿈을 단어별 폭 합산으로 바꿨다(11-14) — 난수 글·여러 폭에서 종전 구현과 결과가 같아야 한다.
    #[test]
    fn wrap_matches_naive_reference_on_random_text() {
        let mut dc = W;
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let alphabet = ['a', 'b', '한', '글', 'x', '.', ','];
        for _ in 0..400 {
            let words = (next() % 30) as usize;
            let mut text = String::new();
            for wi in 0..words {
                if wi > 0 {
                    // 가끔 공백 두 칸(빈 단어).
                    text.push_str(if next() % 9 == 0 { "  " } else { " " });
                }
                for _ in 0..(next() % 14) {
                    text.push(alphabet[(next() % alphabet.len() as u64) as usize]);
                }
            }
            for max_w in [8, 24, 40, 64, 120, 400] {
                assert_eq!(
                    wrap(&mut dc, &text, max_w),
                    wrap_naive(&mut dc, &text, max_w),
                    "text={text:?} max_w={max_w}"
                );
            }
        }
    }

    #[test]
    fn wraps_and_lays_out_code_blocks() {
        let mut dc = W;
        assert_eq!(wrap(&mut dc, "aaa bbb ccc", 60), vec!["aaa bbb", "ccc"]);
        assert_eq!(wrap(&mut dc, "abcdefghij", 40), vec!["abcde", "fghij"]);
        let m = ChatMsg::new(
            Kind::Assistant,
            "Try:\n```sql\nselect 1\nfrom dual\n```\ndone",
        );
        let mut ci = 0;
        let mut codes = Vec::new();
        let lines = layout_msg(&mut dc, &m, 400, &mut ci, &mut codes, "Claude", false);
        assert_eq!(codes, vec!["select 1\nfrom dual".to_string()]);
        assert!(matches!(lines[0].kind, LineKind::Role));
        assert!(lines
            .iter()
            .any(|l| matches!(l.kind, LineKind::CodeHead(0))));
        assert_eq!(lines.iter().filter(|l| l.kind == LineKind::Code).count(), 2);
        assert_eq!(ci, 1);
    }

    #[test]
    fn word_bounds_picks_the_word_under_the_point() {
        let w = AiView::word_bounds;
        let t = "ID 8 행('샘플 8')을 COL_FLAG";
        assert_eq!(w(t, 0), Some((0, 2)), "낱말 안");
        assert_eq!(w(t, 2), Some((0, 2)), "낱말 끝 경계 = 그 앞 낱말");
        assert_eq!(w(t, 3), Some((3, 4)));
        assert_eq!(w(t, 6), Some((5, 6)), "경계 앞이 낱말이면 그 낱말");
        assert_eq!(w(t, 7), Some((7, 8)), "낱말이 아닌 글자 = 그 글자 하나");
        let n = t.chars().count();
        assert_eq!(w(t, n - 3), Some((n - 8, n)), "밑줄은 낱말에 든다");
        assert_eq!(w(t, n), Some((n - 8, n)), "줄 끝 = 마지막 낱말");
        assert_eq!(w("a  b", 2), None, "공백 사이");
        assert_eq!(w("", 0), None);
    }

    #[test]
    fn profile_form_typing_never_reaches_the_composer() {
        // ★ 11-14 결함: 프로필 폼에서 친 API 키가 대화 작성 상자에도 평문으로 들어갔다(작성 상자 포커스가 남아 있었다).
        let mut v = AiView::default();
        v.composer.set_focused(true);
        v.set_composer_text("draft");
        v.edit_profile(None, false);
        assert!(
            !v.composer.is_focused(),
            "폼으로 가면 작성 상자 포커스를 푼다"
        );
        assert_eq!(v.boxes_mut().iter().filter(|b| b.is_focused()).count(), 1);
        for tb in v.boxes_mut() {
            tb.set_focused(false);
        }
        v.p_key.set_focused(true);
        // 포커스가 (다른 경로로) 작성 상자에 남아 있어도 글자는 가지 않는다.
        v.composer.set_focused(true);
        for c in "sk-test".chars() {
            v.on_event(&InputEvent::Char { c, now_ms: 0 });
        }
        assert_eq!(v.p_key.text(), "sk-test");
        assert_eq!(
            v.composer_text(),
            "draft",
            "폼의 글자가 작성 상자에 들어가면 안 된다"
        );
        // 대화로 돌아오면 작성 상자만.
        v.show_page(Page::Chat);
        assert!(v.composer.is_focused() && !v.p_key.is_focused());
    }

    /// 사용자 11-15(맥·Windows): 조합 중인 마지막 음절까지 보내고 입력란에 남기지 않는다 — 앱 조합(맥 한글) · 시스템 IME 둘 다.
    #[test]
    fn enter_sends_the_syllable_still_being_composed() {
        let enter = InputEvent::Key {
            key: CtlKey::Enter,
            shift: false,
            primary: false,
        };
        let sent = |v: &mut AiView| {
            v.take_actions()
                .into_iter()
                .find_map(|a| match a {
                    ViewAction::Send(s) => Some(s),
                    _ => None,
                })
                .unwrap_or_default()
        };
        // 앱 조합(맥 한글) 경로 = `TextBox::commit_composition`(nexa-ctl 시험 `commit_composition_before_host_command`) — 스위치가
        //   프로세스 전역이라 병렬 시험에서 켜지 않는다(실기로 확인).
        // 시스템 IME: preedit "인"인 채 Enter → 보낸 글에 들어가고, 뒤늦은 같은 확정은 한 번만 버린다.
        let mut v = AiView::default();
        v.composer.set_focused(true);
        v.set_composer_text("접속 정보 확");
        let mut inv = Invalidations::default();
        v.composer.set_preedit("인", &mut inv);
        v.on_event(&enter);
        assert_eq!(sent(&mut v), "접속 정보 확인");
        assert_eq!(v.composer.display_text(), "");
        // 호스트가 넘기는 뒤늦은 확정(`set_preedit("")` + 글자) = 한 번만 버린다.
        let late = |v: &mut AiView| {
            let mut inv = Invalidations::default();
            v.composer.set_preedit("", &mut inv);
            v.composer.on_event(
                &InputEvent::Char {
                    c: '인', now_ms: 0
                },
                &mut inv,
            );
            v.composer.text()
        };
        assert_eq!(late(&mut v), "", "뒤늦은 확정 = 버린다");
        assert_eq!(late(&mut v), "인", "한 번만");
    }

    #[test]
    fn prompt_history_walks_and_keeps_the_draft() {
        let key = |k| InputEvent::Key {
            key: k,
            shift: false,
            primary: false,
        };
        let mut v = AiView::default();
        v.composer.set_focused(true);
        for q in ["first", "second"] {
            v.set_composer_text(q);
            v.on_event(&key(CtlKey::Enter));
        }
        v.take_actions();
        // 쓰던 글이 있는 채로: 끝(캐럿 5) ↑ = 줄 맨 앞(상자 기본) → 1행 1열 ↑ = 앞 기록.
        v.set_composer_text("draft");
        v.on_event(&key(CtlKey::Up));
        assert_eq!(v.composer_text(), "draft", "첫 ↑는 줄 맨 앞으로만");
        v.on_event(&key(CtlKey::Up));
        assert_eq!(v.composer_text(), "second");
        v.on_event(&key(CtlKey::Up));
        assert_eq!(v.composer_text(), "first");
        v.on_event(&key(CtlKey::Up));
        assert_eq!(v.composer_text(), "first", "가장 오래된 기록에서 멈춘다");
        // 맨 앞(캐럿 0) ↓ = 줄 끝(상자 기본) → 끝 ↓ = 다음 기록 → 마지막 다음 = 쓰던 글.
        v.on_event(&key(CtlKey::Down));
        assert_eq!(v.composer_text(), "first");
        v.on_event(&key(CtlKey::Down));
        assert_eq!(v.composer_text(), "second");
        v.on_event(&key(CtlKey::Down));
        assert_eq!(v.composer_text(), "draft", "쓰던 글이 돌아온다");
        v.on_event(&key(CtlKey::Down));
        assert_eq!(v.composer_text(), "draft", "기록 밖에서는 아무 일도 없다");
        // 기록에서 고른 글을 보내면 기록에 남고 자리는 새 글로.
        v.on_event(&key(CtlKey::Up));
        v.on_event(&key(CtlKey::Up));
        assert_eq!(v.composer_text(), "second");
        v.on_event(&key(CtlKey::Enter));
        assert_eq!(v.take_actions(), vec![ViewAction::Send("second".into())]);
        assert_eq!(v.hist, vec!["first".to_string(), "second".to_string()]);
        assert!(v.hist_at.is_none() && v.hist_draft.is_none());
    }

    #[test]
    fn char_selection_resolves_and_copies() {
        let mut dc = W;
        // 글자 폭 8: x=10 → 0 · 10+8*3+3 → 3(반 못 미침) · 10+8*3+5 → 4(반 넘음) · 끝 너머 → 길이.
        assert_eq!(AiView::col_at(&mut dc, "abcdef", 10, 0), 0);
        assert_eq!(AiView::col_at(&mut dc, "abcdef", 10, 10 + 24 + 3), 3);
        assert_eq!(AiView::col_at(&mut dc, "abcdef", 10, 10 + 24 + 5), 4);
        assert_eq!(AiView::col_at(&mut dc, "abcdef", 10, 999), 6);
        assert_eq!(AiView::col_at(&mut dc, "", 10, 50), 0);
        let mut v = AiView {
            lines: vec![
                vec![
                    Line {
                        text: "hello world".into(),
                        kind: LineKind::Text,
                    },
                    Line {
                        text: "second line".into(),
                        kind: LineKind::Text,
                    },
                ],
                vec![Line {
                    text: "third".into(),
                    kind: LineKind::Code,
                }],
            ],
            ..Default::default()
        };
        assert_eq!(v.selection_text(), None);
        v.sel = Some(((0, 6), (0, 11)));
        assert_eq!(v.selection_text().as_deref(), Some("world"));
        // 거꾸로 끌어도 같은 범위 · 여러 줄 = 첫 줄 꼬리 + 중간 통째 + 끝 줄 머리.
        v.sel = Some(((2, 3), (0, 6)));
        assert_eq!(
            v.selection_text().as_deref(),
            Some("world\nsecond line\nthi")
        );
        v.sel = Some(((0, 3), (0, 3)));
        assert_eq!(v.selection_text(), None);
    }

    #[test]
    fn profile_form_required_checks() {
        let mut v = AiView::default();
        v.edit_profile(None, false);
        assert_eq!(v.form_check().map(|e| e.0), Some(1), "name required");
        v.p_name.set_text("api#12");
        assert_eq!(v.form_check().map(|e| e.0), Some(1), "name rule");
        v.p_name.set_text("api1");
        assert_eq!(
            v.form_check().map(|e| e.0),
            Some(4),
            "key required for a new profile"
        );
        v.p_key.set_text("sk-ant-x");
        assert!(v.form_check().is_none());
        v.p_url.set_text("api.anthropic.com");
        assert_eq!(v.form_check().map(|e| e.0), Some(2), "url scheme");
        v.p_url.set_text("https://api.anthropic.com");
        v.p_ws.set_text("Default");
        assert_eq!(v.form_check().map(|e| e.0), Some(3), "workspace id format");
        v.p_ws.set_text("wrkspc_0123");
        assert!(v.form_check().is_none());
        v.p_wif = true;
        assert_eq!(v.form_check().map(|e| e.0), Some(5), "wif issuer required");
        assert!(!v.form_ok() && !v.form_err.is_empty());
        assert!(v.p_issuer.is_focused());
    }

    #[test]
    fn markdown_lines() {
        assert_eq!(
            md_line("## Title", LineKind::Text),
            ("Title".into(), LineKind::Head)
        );
        assert_eq!(
            md_line("- [x] done **now**", LineKind::Text),
            ("• ☑ done now".into(), LineKind::Text)
        );
        assert_eq!(md_line("  * sub", LineKind::Text).0, "  • sub");
        assert_eq!(md_line("2. two", LineKind::Text).0, "2. two");
        assert_eq!(
            md_line("> quoted", LineKind::Text),
            ("│ quoted".into(), LineKind::Dim)
        );
        assert_eq!(md_line("---", LineKind::Text).1, LineKind::Dim);
        // 홑 `**`·제목 아닌 `#`·표는 그대로.
        assert_eq!(
            md_line("select a**2 from t", LineKind::Text).0,
            "select a**2 from t"
        );
        assert_eq!(md_line("#tag", LineKind::Text).0, "#tag");
        assert_eq!(md_line("| a | b |", LineKind::Text).0, "| a | b |");
        let m = ChatMsg::new(Kind::Assistant, "# H\n- one\n```sql\n- not a list\n```");
        let mut dc = W;
        let (mut ci, mut codes) = (0, Vec::new());
        let lines = layout_msg(&mut dc, &m, 400, &mut ci, &mut codes, "Codex", false);
        assert_eq!(lines[0].text, "Codex");
        assert_eq!(lines[1].kind, LineKind::Head);
        assert_eq!(lines[2].text, "• one");
        assert!(lines
            .iter()
            .any(|l| l.kind == LineKind::Code && l.text == "- not a list"));
    }

    #[test]
    fn slash_popup_and_submit() {
        let mut v = AiView::default();
        v.set_composer_text("/mo");
        assert_eq!(v.slash.len(), 2, "mode · model");
        v.on_event(&InputEvent::Key {
            key: CtlKey::Enter,
            shift: false,
            primary: false,
        });
        assert_eq!(v.composer_text(), "/mode ");
        v.set_composer_text("/clear");
        v.on_event(&InputEvent::Key {
            key: CtlKey::Enter,
            shift: false,
            primary: false,
        });
        assert_eq!(v.take_actions(), vec![ViewAction::Slash("/clear".into())]);
        v.set_composer_text("hello");
        v.composer.set_focused(true);
        v.on_event(&InputEvent::Key {
            key: CtlKey::Enter,
            shift: false,
            primary: false,
        });
        assert_eq!(v.take_actions(), vec![ViewAction::Send("hello".into())]);
        assert!(v.composer_text().is_empty());
    }
}
