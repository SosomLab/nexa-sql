//! 테이블 구조 편집기 **뷰 탭**(docs/119 §4 · DataGrip식 Modify Table을 탭으로 · DBeaver의 섹션 구성 참고) — 편집기 자리에 그린다.
//!
//! 위 = 테이블 이름·코멘트 · 가운데 = 섹션(컬럼 · 키/제약 · 인덱스) 그리드와 행 버튼 · 아래 = **DDL 미리보기**(읽기 전용 · 실시간).
//! 모든 편집은 편집 모델([`nsql_ddl::Table`])만 바꾼다 — 서버에는 [적용…]을 거쳐야 닿는다(호스트 `app/tbledit.rs`가 미리보기·문지기·
//! 백업을 맡는다). 이 부품은 `App`을 모른다: 사건을 받고 [`TbAction`]을 내놓는다. 문장 생성 = `nsql-ddl`(순수).
//! 방언이 못 하는 변경(재생성 필요)은 문장이 되지 않고 경고 줄로 보인다(D-318 재생성 금지).

use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::{Control, InputEvent, Invalidations, Key, TextBox, Widget};
use nsql_ddl::{Column, Dialect, Index, KeyKind, Plan, Reason, Table};
use nsql_i18n::area::Tbe2Msg;
use nsql_i18n::{t, tf, Msg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Columns,
    Keys,
    Indexes,
    /// 테이블 수준 저장 옵션(132 §4 · 행 = 옵션 하나 · 속성 · 값 · 설명).
    Options,
    /// 파티션 목록(132 §7 · 이름 · 경계) — 파티션 테이블과 새 테이블에서만 보인다.
    Partitions,
    /// 이 탭에서 적용한 스크립트들(읽기 전용 · 119 F-15).
    History,
}

impl Section {
    pub(crate) fn from_id(s: &str) -> Option<Self> {
        match s {
            "columns" => Some(Self::Columns),
            "keys" => Some(Self::Keys),
            "indexes" => Some(Self::Indexes),
            "options" => Some(Self::Options),
            "partitions" => Some(Self::Partitions),
            "history" => Some(Self::History),
            _ => None,
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Columns => "columns",
            Self::Keys => "keys",
            Self::Indexes => "indexes",
            Self::Options => "options",
            Self::Partitions => "partitions",
            Self::History => "history",
        }
    }
    /// 그 종류의 객체를 열었을 때 보이는 섹션(132 §3-1 · 순서 = 탭 버튼 순서). 2단계 조각이 종류별 섹션을 여기에 더한다.
    pub(crate) fn of(kind: nsql_ddl::EditKind) -> &'static [Section] {
        match kind {
            nsql_ddl::EditKind::Table => &[
                Self::Columns,
                Self::Keys,
                Self::Indexes,
                Self::Options,
                Self::Partitions,
                Self::History,
            ],
            // 뷰 = 컬럼(코멘트만 고친다) · 옵션(읽기 전용 · 132 §6).
            nsql_ddl::EditKind::View => &[Self::Columns, Self::Options, Self::History],
            // 시퀀스 = 속성(옵션 섹션의 그리드 · 132 §5).
            nsql_ddl::EditKind::Sequence => &[Self::Options, Self::History],
        }
    }
    fn label(self) -> Msg {
        match self {
            Self::Columns => Msg::TbeSecColumns,
            Self::Keys => Msg::TbeSecKeys,
            Self::Indexes => Msg::TbeSecIndexes,
            Self::Options => Tbe2Msg::SecOptions.msg(),
            Self::Partitions => Tbe2Msg::SecPartitions.msg(),
            Self::History => Msg::TbeSecHistory,
        }
    }
}

/// 저장 옵션의 화면 이름.
fn opt_label(key: nsql_ddl::OptKey) -> Msg {
    use nsql_ddl::OptKey as K;
    match key {
        K::Tablespace => Tbe2Msg::OptTablespace.msg(),
        K::Compression => Tbe2Msg::OptCompression.msg(),
        K::Logging => Tbe2Msg::OptLogging.msg(),
        K::FillFactor => Tbe2Msg::OptFillFactor.msg(),
        K::AccessMethod => Tbe2Msg::OptAccessMethod.msg(),
        K::Engine => Tbe2Msg::OptEngine.msg(),
        K::RowFormat => Tbe2Msg::OptRowFormat.msg(),
        K::DefaultCharset => Tbe2Msg::OptDefaultCharset.msg(),
        K::DefaultCollation => Tbe2Msg::OptDefaultCollation.msg(),
        K::AutoIncrement => Tbe2Msg::OptAutoIncrement.msg(),
        K::Filegroup => Tbe2Msg::OptFilegroup.msg(),
        K::WithoutRowid => Tbe2Msg::OptWithoutRowid.msg(),
        K::Strict => Tbe2Msg::OptStrict.msg(),
        K::SeqIncrement => Tbe2Msg::SeqIncrement.msg(),
        K::SeqMin => Tbe2Msg::SeqMin.msg(),
        K::SeqMax => Tbe2Msg::SeqMax.msg(),
        K::SeqCache => Tbe2Msg::SeqCache.msg(),
        K::SeqCycle => Tbe2Msg::SeqCycle.msg(),
        K::SeqOrder => Tbe2Msg::SeqOrder.msg(),
        K::SeqType => Tbe2Msg::SeqType.msg(),
        K::SeqLast => Tbe2Msg::SeqLast.msg(),
        K::SeqRestart => Tbe2Msg::SeqRestart.msg(),
        K::ViewCheckOption => Tbe2Msg::OptCheckOption.msg(),
        K::PartitionBy => Tbe2Msg::OptPartitionBy.msg(),
    }
}

/// 그리드 열 하나(제목 · 폭 비중 · 체크 칸인가).
struct ColSpec {
    title: Msg,
    weight: i32,
    check: bool,
}

const COLS_COLUMNS: &[ColSpec] = &[
    ColSpec {
        title: Msg::TbeColName,
        weight: 22,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColType,
        weight: 18,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColNotNull,
        weight: 9,
        check: true,
    },
    ColSpec {
        title: Msg::TbeColDefault,
        weight: 16,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColComment,
        weight: 35,
        check: false,
    },
];
const COLS_KEYS: &[ColSpec] = &[
    ColSpec {
        title: Msg::TbeColName,
        weight: 22,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColKind,
        weight: 14,
        check: false,
    },
    ColSpec {
        title: Msg::TbeSecColumns,
        weight: 24,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColDefinition,
        weight: 40,
        check: false,
    },
];
const COLS_OPTIONS: &[ColSpec] = &[
    ColSpec {
        title: Tbe2Msg::ColProperty.msg(),
        weight: 26,
        check: false,
    },
    ColSpec {
        title: Tbe2Msg::ColValue.msg(),
        weight: 24,
        check: false,
    },
    ColSpec {
        title: Tbe2Msg::ColNote.msg(),
        weight: 50,
        check: false,
    },
];
const COLS_PARTITIONS: &[ColSpec] = &[
    ColSpec {
        title: Tbe2Msg::ColPartName.msg(),
        weight: 30,
        check: false,
    },
    ColSpec {
        title: Tbe2Msg::ColPartBound.msg(),
        weight: 70,
        check: false,
    },
];
const COLS_HISTORY: &[ColSpec] = &[
    ColSpec {
        title: Msg::TbeColWhen,
        weight: 22,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColResult,
        weight: 18,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColFile,
        weight: 60,
        check: false,
    },
];
const COLS_INDEXES: &[ColSpec] = &[
    ColSpec {
        title: Msg::TbeColName,
        weight: 30,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColUnique,
        weight: 10,
        check: true,
    },
    ColSpec {
        title: Msg::TbeSecColumns,
        weight: 60,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColComment,
        weight: 30,
        check: false,
    },
    ColSpec {
        title: Msg::TbeColIndexOptions,
        weight: 40,
        check: false,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    TableName,
    TableComment,
    Cell { row: usize, col: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Btn {
    Sec(Section),
    Add,
    Remove,
    Up,
    Down,
    /// 고른 컬럼으로 새 인덱스(컬럼 섹션 · DataGrip의 컬럼 ▸ New ▸ Index처럼 컬럼이 미리 채워진다).
    NewIndex,
    Refresh,
    Revert,
    Apply,
    /// 뷰의 [정의 열기] — 소스 탭으로(132 §6).
    OpenSource,
    NoticeOk,
    NoticeLicense,
}

/// 호스트가 처리할 일.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TbAction {
    /// [적용…] — 미리보기·확인을 거쳐 실행한다.
    Apply,
    /// [새로 고침] — 서버에서 다시 읽는다(미적용 변경은 버려진다 · 호스트가 묻는다).
    Refresh,
    /// 편집 모델이 바뀌었다(탭의 미저장 표식 갱신).
    Changed,
    /// 기록 섹션의 줄을 열었다(더블클릭 · Enter) — 그 스크립트 파일을 편집기 탭으로.
    OpenHistory(usize),
    /// 라이선스 안내의 [확인] — 이번 실행 동안 다시 묻지 않는다.
    NoticeAck,
    /// 라이선스 안내의 [라이선스…] — 라이선스 창을 연다(안내는 그대로).
    OpenLicense,
    /// 뷰의 [정의 열기] — 정의 SQL을 소스 탭으로 연다.
    OpenSource,
}

/// `A, B` → 이름 목록(빈 조각 제외 · 방언 접힘).
/// 인덱스 컬럼 목록 글 → 모델 항목들: 항목 끝의 `ASC`/`DESC`(대소문자 무시)는 정렬 꼬리 — 이름만 접고 `DESC`는 모델 꼴
/// (`이름 DESC`)로 다시 붙인다 · `ASC`는 기본이라 버린다. 이름 뒤의 `COLLATE <콜레이션>`(대소문자 무시 · 12-01)은 모델 꼴
/// (`이름 COLLATE 콜레이션`)로 — 콜레이션 이름은 친 그대로(감싼 따옴표만 뗀다 · 접지 않는다). 순수.
fn split_index_cols(d: Dialect, s: &str) -> Vec<String> {
    s.split(',')
        .filter_map(|p| {
            let p = p.trim();
            let (rest, desc) = match p.rsplit_once(char::is_whitespace) {
                Some((n, o)) if o.eq_ignore_ascii_case("desc") => (n.trim_end(), true),
                Some((n, o)) if o.eq_ignore_ascii_case("asc") => (n.trim_end(), false),
                _ => (p, false),
            };
            // `이름 COLLATE x` — 끝에서 둘째 낱말이 COLLATE일 때만(이름에 그 낱말이 든 컬럼을 건드리지 않게).
            let (name, coll) = match rest.rsplit_once(char::is_whitespace) {
                Some((head, c)) => match head.trim_end().rsplit_once(char::is_whitespace) {
                    Some((n, kw)) if kw.eq_ignore_ascii_case("collate") && !n.trim().is_empty() => {
                        let c = c.trim_matches(|ch| ch == '"' || ch == '\'' || ch == '`');
                        (n.trim_end(), (!c.is_empty()).then_some(c))
                    }
                    _ => (rest, None),
                },
                None => (rest, None),
            };
            let name = nsql_ddl::fold_new_name(d, name);
            (!name.is_empty()).then(|| nsql_ddl::index_col(&name, coll, desc))
        })
        .collect()
}

fn split_list(d: Dialect, s: &str) -> Vec<String> {
    s.split(',')
        .map(|p| nsql_ddl::fold_new_name(d, p))
        .filter(|p| !p.is_empty())
        .collect()
}

/// 외래 키 정의 글 `대상(컬럼, …) [ON DELETE 규칙] [ON UPDATE 규칙]` → (대상, 컬럼들, 삭제 규칙, 갱신 규칙). 순수.
pub(crate) fn parse_fk(d: Dialect, s: &str) -> (String, Vec<String>, String, String) {
    let s = s.trim();
    // ASCII만 대문자로(바이트 자리가 원문과 같다) → 두 규칙 낱말의 자리를 찾는다(순서 무관).
    let upper = s.to_ascii_uppercase();
    let (del, upd) = (upper.find(" ON DELETE "), upper.find(" ON UPDATE "));
    let head_end = [del, upd].into_iter().flatten().min().unwrap_or(s.len());
    let rule_at = |at: Option<usize>, other: Option<usize>| -> String {
        let Some(i) = at else {
            return String::new();
        };
        let from = i + " ON DELETE ".len();
        // 두 낱말이 공백 하나를 나눠 쓰면(`ON DELETE ON UPDATE …`) 끝이 시작보다 앞선다 → 빈 규칙(T-579).
        let to = other.filter(|o| *o > i).unwrap_or(s.len()).max(from);
        s[from..to].trim().to_ascii_uppercase()
    };
    let (on_delete, on_update) = (rule_at(del, upd), rule_at(upd, del));
    let head = &s[..head_end];
    let fold_name = |t: &str| {
        t.trim()
            .split('.')
            .map(|p| nsql_ddl::fold_new_name(d, p))
            .collect::<Vec<_>>()
            .join(".")
    };
    match head.split_once('(') {
        Some((tbl, rest)) => {
            let inside = rest.split(')').next().unwrap_or("");
            (fold_name(tbl), split_list(d, inside), on_delete, on_update)
        }
        None => (fold_name(head), Vec::new(), on_delete, on_update),
    }
}

fn kind_text(k: KeyKind) -> &'static str {
    match k {
        KeyKind::Primary => "PRIMARY KEY",
        KeyKind::Unique => "UNIQUE",
        KeyKind::Foreign => "FOREIGN KEY",
        KeyKind::Check => "CHECK",
    }
}

fn kind_suffix(k: KeyKind) -> &'static str {
    match k {
        KeyKind::Primary => "PK",
        KeyKind::Unique => "UK",
        KeyKind::Foreign => "FK",
        KeyKind::Check => "CK",
    }
}

/// ★ 라이선스 안내의 [확인]이 켜지기까지의 시간(초) — **코드 상수**(D-328: 설정 · 환경 변수 · 기동 명령 어디서도 바꿀 수 없다 ·
/// 자동 시험도 이만큼 기다린다).
pub(crate) const NOTICE_SECS: u64 = 3;

/// 되돌리기 단계 상한(모델 하나 = 수십 KB 이하 · 탭을 닫으면 함께 사라진다).
const UNDO_MAX: usize = 200;

/// 칸 안 글자의 왼쪽 여백(논리 px) — 보기 모드의 글과 편집 상자의 글이 **같은 자리**에서 시작하도록 한 값을 둘 다 쓴다.
const CELL_PAD: f32 = 6.0;

/// 완성 목록에 한 번에 보이는 줄 수.
const SUGG_MAX: usize = 10;

/// 타입 완성 후보: `typed`(소문자)로 시작하는 방언 타입들 — `show_all`이면 거르지 않는다 · 친 글이 후보와 똑같으면 빈 목록
/// (더 고를 것이 없다). 순수.
pub(crate) fn type_suggestions(d: Dialect, typed: &str, show_all: bool) -> Vec<&'static str> {
    let all = nsql_ddl::type_names(d);
    if show_all {
        return all.to_vec();
    }
    if typed.is_empty() || all.iter().any(|n| n.to_lowercase() == typed) {
        return Vec::new();
    }
    all.iter()
        .copied()
        .filter(|n| n.to_lowercase().starts_with(typed))
        .collect()
}

/// 세로 가운데에 글 한 줄(`y`·`h` = 칸의 위·높이).
fn text_mid(
    dc: &mut dyn DrawCtx,
    x: i32,
    y: i32,
    h: i32,
    clip: Rect,
    text: &str,
    fg: nexa_ctl::Color,
) {
    let ty = dc.text_center_y(y, h);
    dc.text(x, ty, clip, text, fg);
}

pub(crate) struct TableEditView {
    dialect: Dialect,
    /// 연 객체의 종류 — 섹션 집합을 정한다(132 §3-1).
    kind: nsql_ddl::EditKind,
    orig: Table,
    edit: Table,
    /// 새 테이블(원본 없음 · `CREATE TABLE`).
    is_new: bool,
    /// 서버에서 구조를 읽었는가(읽기 전에는 안내만 그린다).
    loaded: bool,
    /// 읽기 전용 사유(운영 금지 설정 · 지원하지 않는 방언) — 있으면 편집·적용 불가.
    read_only: Option<String>,
    /// ★ 서버 일이 도는 동안의 잠금(사용자 11-28 "서버 반영 전까지 클릭이 되지 않게"): 진행 문구 · 있으면 편집·버튼을 받지 않는다
    /// (보기 = 섹션 전환 · 스크롤 · DDL 상자 선택·복사만). 호스트가 상태에서 **파생**해 넣는다(스스로 풀 일이 없다).
    busy: Option<String>,
    /// 잠긴 동안에도 [새로 고침]을 받는가(문장 실행 중이 아니라 읽기만 기다릴 때 = 답이 유실됐을 때의 출구).
    busy_refresh: bool,
    section: Section,
    sel_row: usize,
    sel_col: usize,
    top: usize,
    editing: Option<Target>,
    cell: TextBox,
    ddl: TextBox,
    plan: Plan,
    bounds: Rect,
    scale: f32,
    focused: bool,
    hover: Option<Btn>,
    pressed: Option<Btn>,
    buttons: Vec<(Btn, Rect, bool)>,
    mouse: Point,
    // 마지막 그리기의 자리(사건 판정).
    grid_rect: Rect,
    row_h: i32,
    col_x: Vec<(i32, i32)>,
    name_rect: Rect,
    comment_rect: Rect,
    ddl_rect: Rect,
    /// 타입 완성 목록(타입 칸 편집 중 · 친 글자로 거른 방언 타입들) — 비면 닫힘.
    /// ★ 라이선스 안내(D-328 · 안내 게이트): 떠 있는 동안 편집기 대신 안내만 보인다 — 값 = 뜬 시각([확인]은 그로부터
    /// [`NOTICE_SECS`]초 뒤에 켜진다).
    notice: Option<std::time::Instant>,
    /// 서버에서 읽은 외래 키·체크 제약의 속성(삭제 규칙 · 식)을 **다 읽었는가** — 아니면 그 제약은 이름·삭제만(모르는 속성을
    /// 잃지 않게 · D-563).
    keys_complete: bool,
    /// Shift가 눌려 있는가(호스트가 사건 전에 알려 준다 — Tab은 문자 사건으로 와서 Shift 여부가 실려 있지 않다).
    shift: bool,
    /// 새로 적는 이름을 방언의 기본 대소문자로 접는가(설정 `tbledit.fold_names` · 끄면 적은 그대로).
    fold: bool,
    /// 행 추가 자리 = 선택 행 바로 아래(설정 `tbledit.add_row = after` · 기본 = 맨 끝).
    add_after: bool,
    /// 새 인덱스의 이름 틀(설정 `tbledit.index_name`).
    index_tpl: String,
    /// SQLite 테이블 재생성(132 §8): 설정 `tbledit.sqlite_rebuild` · 원본 정의(읽었을 때만) · 지금 계획이 재생성이면 그 문장
    /// 묶음 · 필요한데 거절됐으면 그 사유(막힘은 그대로 남는다).
    rebuild_on: bool,
    rebuild_src: Option<nsql_ddl::rebuild::RebuildSource>,
    rebuild: Option<nsql_ddl::rebuild::RebuildPlan>,
    rebuild_refused: Option<nsql_ddl::rebuild::RebuildRefusal>,
    /// 표현하지 못하는 속성이 있어 **잠긴** 제약들(서버에서의 이름) — 속성을 다 읽은 방언에서도 이름·삭제만.
    locked_keys: Vec<String>,
    /// 잠긴 제약의 사유 글자(이름 → `F`·`D`·`V`·`M`·`T`·`R`·`E`·`U` 묶음 · 안내 줄에 풀어 쓴다).
    key_reasons: Vec<(String, String)>,
    /// 인덱스의 덧붙은 속성을 읽었는가 · 잠긴 인덱스(이름 → 사유 글자 `X`·`I`·`W`·`K`·`P`·`U`) — 제약 잠금과 같은 규칙:
    /// 표현하지 못하는 속성이 있는 인덱스는 지우고 다시 만들면 그 속성을 잃으므로 이름·삭제만 허용한다.
    indexes_complete: bool,
    locked_indexes: Vec<(String, String)>,
    /// 인덱스 코멘트를 읽었는가(읽을 수 있는 방언이고 질의가 됐다) — 거짓이면 코멘트 칸을 잠근다(T-525 12-02).
    index_comments_read: bool,
    /// 일부 칸이 잠긴 컬럼(이름 → `I` 자동 증가 · `G` 생성 컬럼 · `M` MySQL 정의 다시 쓰기) — 고치면 그 속성을 잃는 칸만 막는다.
    locked_cols: Vec<(String, String)>,
    /// 이 탭에서 적용한 스크립트(시각 · 결과 글 · 파일 경로) — 새 것이 위.
    history: Vec<[String; 3]>,
    /// ★ 되돌리기(Ctrl+Z · 다시 실행): 편집 모델의 지난 상태들 — 변경 하나(칸 확정 · 행 추가/삭제 · 체크 · 순서 · Revert)가 한 단계.
    /// 서버에서 다시 읽으면(열기 · 새로 고침 · 적용 뒤) 비운다(지난 상태의 `origin`이 더는 맞지 않는다).
    undo: Vec<Table>,
    redo: Vec<Table>,
    /// 마지막으로 기록한 편집 모델(이것과 달라졌을 때만 한 단계를 쌓는다).
    last: Table,
    /// 판정용(시험 훅 env가 있을 때만 켜진다): 다음 그리기에서 일부러 패닉 — 오류 경계(D-329)가 탭만 걷는지 본다.
    test_panic: bool,
    sugg: Vec<String>,
    sugg_sel: Option<usize>,
    /// 목록 줄의 자리(그릴 때 잡는다 · 클릭 판정).
    sugg_rects: Vec<Rect>,
    actions: Vec<TbAction>,
}

impl std::fmt::Debug for TableEditView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableEditView")
            .field("table", &self.edit.name)
            .field("section", &self.section)
            .field("stmts", &self.plan.stmts.len())
            .finish()
    }
}

impl TableEditView {
    /// `schema`·`name` = 대상(새 테이블이면 `name`이 비어 있을 수 있다). 구조는 [`Self::load`]로 채운다.
    pub(crate) fn new(dialect: Dialect, schema: &str, name: &str, is_new: bool) -> Self {
        let mut cell = TextBox::new("");
        cell.set_focus_ring(false);
        let mut ddl = TextBox::new("").with_multiline();
        ddl.set_read_only(true);
        ddl.set_line_numbers(false);
        ddl.set_gutter_marks(false);
        ddl.set_minimap(false);
        ddl.set_focus_ring(false);
        ddl.set_popup_deferred(true);
        let orig = Table {
            schema: schema.to_string(),
            name: name.to_string(),
            ..Table::default()
        };
        let mut v = Self {
            dialect,
            kind: nsql_ddl::EditKind::Table,
            edit: orig.editable(),
            orig,
            is_new,
            loaded: is_new,
            read_only: None,
            busy: None,
            busy_refresh: false,
            section: Section::Columns,
            sel_row: 0,
            sel_col: 0,
            top: 0,
            editing: None,
            cell,
            ddl,
            plan: Plan::default(),
            bounds: Rect::default(),
            scale: 1.0,
            focused: false,
            hover: None,
            pressed: None,
            buttons: Vec::new(),
            mouse: Point { x: 0, y: 0 },
            grid_rect: Rect::default(),
            row_h: 1,
            col_x: Vec::new(),
            name_rect: Rect::default(),
            comment_rect: Rect::default(),
            ddl_rect: Rect::default(),
            notice: None,
            keys_complete: false,
            shift: false,
            fold: true,
            add_after: false,
            index_tpl: nsql_ddl::INDEX_NAME_TEMPLATE.to_string(),
            rebuild_on: false,
            rebuild_src: None,
            rebuild: None,
            rebuild_refused: None,
            locked_keys: Vec::new(),
            key_reasons: Vec::new(),
            indexes_complete: true,
            index_comments_read: false,
            locked_indexes: Vec::new(),
            locked_cols: Vec::new(),
            history: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            last: Table::default(),
            test_panic: false,
            sugg: Vec::new(),
            sugg_sel: None,
            sugg_rects: Vec::new(),
            actions: Vec::new(),
        };
        v.recalc();
        v
    }

    /// 서버에서 읽은 구조로 채운다(처음 · 새로 고침 · 적용 뒤) — 편집 모델도 처음으로.
    pub(crate) fn load(&mut self, orig: Table) {
        self.edit = orig.editable();
        self.orig = orig;
        self.is_new = false;
        self.loaded = true;
        self.editing = None;
        self.sel_row = 0;
        self.sel_col = 0;
        self.top = 0;
        self.forget_history();
        self.recalc();
    }

    /// 적용이 중간에 멈춘 뒤: 원본만 방금 읽은 것으로 바꾸고 **편집은 남긴다** — 이미 적용된 변경은 차이에서 사라지고 남은
    /// 변경만 다시 문장이 된다. 항목의 `origin`을 새 원본에 맞춘다(이름 바꾸기·추가가 이미 적용됐으면 지금 이름이 원본이다).
    pub(crate) fn rebase(&mut self, orig: Table) {
        fn fix(origin: &mut Option<String>, name: &str, has: impl Fn(&str) -> bool) {
            let keep = origin.as_deref().is_some_and(&has);
            if !keep && has(name) {
                *origin = Some(name.to_string());
            }
        }
        for c in &mut self.edit.columns {
            fix(&mut c.origin, &c.name, |n| {
                orig.columns.iter().any(|o| o.name == n)
            });
        }
        for k in &mut self.edit.keys {
            fix(&mut k.origin, &k.name, |n| {
                orig.keys.iter().any(|o| o.name == n)
            });
        }
        for i in &mut self.edit.indexes {
            fix(&mut i.origin, &i.name, |n| {
                orig.indexes.iter().any(|o| o.name == n)
            });
        }
        // ★ 서버에 **새로 생긴** 항목(지난 원본에 없고 편집 모델도 모르는 것 — 고친 스크립트로 더했거나 다른 세션이 더한 것)은
        //   편집 모델에 그대로 들인다. 들이지 않으면 다음 차이가 그것을 "지울 것"으로 잡는다(데이터 보호: 사용자가 지우라고 한 적이 없다).
        for c in &orig.columns {
            let known = self.orig.columns.iter().any(|o| o.name == c.name)
                || self
                    .edit
                    .columns
                    .iter()
                    .any(|e| e.name == c.name || e.origin.as_deref() == Some(c.name.as_str()));
            if !known {
                let mut c = c.clone();
                c.origin = Some(c.name.clone());
                self.edit.columns.push(c);
            }
        }
        for k in &orig.keys {
            let known = self.orig.keys.iter().any(|o| o.name == k.name)
                || self
                    .edit
                    .keys
                    .iter()
                    .any(|e| e.name == k.name || e.origin.as_deref() == Some(k.name.as_str()));
            if !known {
                let mut k = k.clone();
                k.origin = Some(k.name.clone());
                self.edit.keys.push(k);
            }
        }
        for x in &orig.indexes {
            let known = self.orig.indexes.iter().any(|o| o.name == x.name)
                || self
                    .edit
                    .indexes
                    .iter()
                    .any(|e| e.name == x.name || e.origin.as_deref() == Some(x.name.as_str()));
            if !known {
                let mut x = x.clone();
                x.origin = Some(x.name.clone());
                self.edit.indexes.push(x);
            }
        }
        self.orig = orig;
        self.is_new = false;
        self.loaded = true;
        self.editing = None;
        self.forget_history();
        self.recalc();
    }

    /// 새 테이블의 `CREATE`가 실행됐다 — 이제 그 이름의 기존 테이블이다(구조는 호스트가 곧 다시 읽어 준다).
    pub(crate) fn created(&mut self) {
        self.is_new = false;
        self.orig = Table {
            schema: self.orig.schema.clone(),
            name: self.edit.name.clone(),
            ..Table::default()
        };
    }

    /// 서버의 이름이 바뀌었다(이름 변경을 적용한 뒤 · 다시 읽기 직전) — 원본의 이름만 고친다.
    pub(crate) fn rename_orig(&mut self, name: &str) {
        self.orig.name = name.to_string();
    }

    /// 편집할 수 없는 상태(읽기 전용 · 아직 안 읽힘 · 라이선스 안내가 떠 있음).
    fn locked(&self) -> bool {
        self.read_only.is_some() || !self.loaded || self.notice.is_some() || self.busy.is_some()
    }

    /// 서버 일이 도는 동안의 잠금을 걸거나 푼다(`refresh_ok` = 잠긴 동안에도 [새로 고침]은 받는다). 바뀌었으면 true.
    pub(crate) fn set_busy(&mut self, text: Option<String>, refresh_ok: bool) -> bool {
        if self.busy == text && self.busy_refresh == refresh_ok {
            return false;
        }
        if text.is_some() && self.busy.is_none() {
            // 잠기는 순간 열려 있던 편집 상자는 버린다(적용·새로 고침 버튼은 누를 때 이미 확정했다).
            self.cancel_edit();
            self.pressed = None;
        }
        self.busy = text;
        self.busy_refresh = refresh_ok;
        true
    }

    #[cfg(test)]
    pub(crate) fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// 잠긴 동안 받는 사건: 포인터 이동 · 휠 · 섹션 탭과 (허용된) [새로 고침] 누름 · DDL 상자 안의 선택·복사.
    fn busy_allows(&self, ev: &InputEvent) -> bool {
        match *ev {
            InputEvent::MouseMove { .. }
            | InputEvent::MouseUp { .. }
            | InputEvent::Wheel { .. }
            | InputEvent::HWheel { .. } => true,
            InputEvent::MouseDown { x, y, .. } | InputEvent::DoubleClick { x, y, .. } => {
                let p = Point { x, y };
                self.ddl_rect.contains(p)
                    || self.buttons.iter().any(|(b, r, on)| {
                        *on && r.contains(p) && matches!(b, Btn::Sec(_) | Btn::Refresh)
                    })
            }
            InputEvent::RightDown { x, y } => self.ddl_rect.contains(Point { x, y }),
            InputEvent::Key { .. } | InputEvent::SelectAll => self.ddl_focused(),
            _ => false,
        }
    }

    /// 라이선스 안내를 띄우거나(이미 떠 있으면 시각 유지) 걷는다.
    pub(crate) fn set_notice(&mut self, on: bool) {
        if !on {
            self.notice = None;
        } else if self.notice.is_none() {
            self.notice = Some(std::time::Instant::now());
        }
    }

    /// [확인]이 켜지기까지 남은 초(0 = 켜짐 · 안내가 없으면 None).
    pub(crate) fn notice_left(&self) -> Option<u64> {
        self.notice
            .map(|t0| NOTICE_SECS.saturating_sub(t0.elapsed().as_secs()))
    }

    /// [확인](판정용 기동 명령도 이 길) — 시간이 지났을 때만 받아들인다.
    pub(crate) fn notice_ok(&mut self) -> bool {
        if self.notice_left() == Some(0) {
            self.notice = None;
            self.actions.push(TbAction::NoticeAck);
            true
        } else {
            false
        }
    }

    pub(crate) fn set_shift(&mut self, on: bool) {
        self.shift = on;
    }

    /// 사용자 설정 반영(이름 접기 · 행 추가 자리).
    pub(crate) fn set_prefs(&mut self, fold: bool, add_after: bool, index_tpl: &str) {
        self.fold = fold;
        self.add_after = add_after;
        self.index_tpl = if index_tpl.trim().is_empty() {
            nsql_ddl::INDEX_NAME_TEMPLATE.to_string()
        } else {
            index_tpl.trim().to_string()
        };
    }

    /// 새 인덱스의 자동 이름(틀 → 방언 접기 → 다른 인덱스와 겹치면 숫자 꼬리). `skip` = 자기 줄(겹침 검사에서 뺀다).
    fn index_auto(&self, skip: Option<usize>, cols: &[String], unique: bool) -> String {
        let base = nsql_ddl::fold_new_name(
            self.fold_dialect(),
            &nsql_ddl::index_name(
                &self.index_tpl,
                &self.edit.name,
                // 이름에는 컬럼 이름만(정렬 꼬리 `DESC`는 뺀다).
                &cols
                    .iter()
                    .map(|c| nsql_ddl::split_index_col(c).0.to_string())
                    .collect::<Vec<_>>(),
                unique,
            ),
        );
        let taken = |n: &str| {
            self.edit
                .indexes
                .iter()
                .enumerate()
                .any(|(i, x)| Some(i) != skip && x.name.eq_ignore_ascii_case(n))
        };
        if !taken(&base) {
            return base;
        }
        (2..)
            .map(|k| format!("{base}{k}"))
            .find(|n| !taken(n))
            .unwrap_or(base)
    }

    /// 인덱스 줄의 컬럼·유니크를 바꾼다 — **새 인덱스의 이름이 아직 자동 이름이면** 바뀐 내용으로 이름도 다시 짓는다
    /// (사용자가 이름을 직접 고친 뒤 · 서버에서 읽은 인덱스는 건드리지 않는다).
    fn index_change(
        &mut self,
        row: usize,
        cols: Option<Vec<String>>,
        unique: Option<bool>,
    ) -> bool {
        let Some(cur) = self.edit.indexes.get(row).cloned() else {
            return false;
        };
        let auto =
            cur.origin.is_none() && cur.name == self.index_auto(Some(row), &cur.cols, cur.unique);
        let (cols, unique) = (cols.unwrap_or(cur.cols), unique.unwrap_or(cur.unique));
        let name = if auto {
            self.index_auto(Some(row), &cols, unique)
        } else {
            cur.name
        };
        if let Some(i) = self.edit.indexes.get_mut(row) {
            i.name = name;
            i.cols = cols;
            i.unique = unique;
        }
        true
    }

    /// ★ 고른 컬럼으로 새 인덱스를 만든다(컬럼 섹션의 [인덱스 추가] · 사용자 11-28 "DataGrip의 인덱스 추가 방법 반영"):
    /// 인덱스 섹션으로 옮겨 가고 새 줄에 그 컬럼과 자동 이름이 채워져 있다. 만들었으면 true.
    pub(crate) fn new_index_from_column(&mut self) -> bool {
        if self.locked() || self.section != Section::Columns {
            return false;
        }
        self.commit_edit();
        let Some(col) = self
            .edit
            .columns
            .get(self.sel_row)
            .map(|c| c.name.clone())
            .filter(|n| !n.is_empty())
        else {
            return false;
        };
        let cols = vec![col];
        let name = self.index_auto(None, &cols, false);
        self.edit.indexes.push(Index {
            name,
            cols,
            ..Index::default()
        });
        self.set_section(Section::Indexes);
        self.sel_row = self.edit.indexes.len() - 1;
        self.sel_col = 0;
        self.recalc();
        self.ensure_visible();
        true
    }

    /// 컬럼 목록 칸(인덱스 · 제약의 컬럼들)을 편집 중인가 — 테이블의 컬럼 이름을 완성 목록으로 댄다.
    fn editing_cols(&self) -> bool {
        matches!(self.section, Section::Indexes | Section::Keys)
            && matches!(self.editing, Some(Target::Cell { col: 2, .. }))
    }

    /// 컬럼 목록 칸의 글을 (마지막 쉼표까지 · 그 뒤 낱말)로 가른다.
    fn cols_token(text: &str) -> (&str, &str) {
        match text.rfind(',') {
            Some(i) => (&text[..=i], &text[i + 1..]),
            None => ("", text),
        }
    }

    /// 이름 접기에 쓸 방언 — 접기를 껐으면 접지 않는 방언 규칙(앞뒤 공백·큰따옴표만 벗긴다)으로.
    fn fold_dialect(&self) -> Dialect {
        if self.fold {
            self.dialect
        } else {
            Dialect::Sqlite
        }
    }

    /// `complete` = 제약의 덧붙은 속성(규칙 · 식)을 읽었다 · `locked` = 그래도 고치면 안 되는 제약들(지연 검사 · 비활성 등).
    pub(crate) fn set_key_lock(&mut self, complete: bool, locked: Vec<String>) {
        self.keys_complete = complete;
        self.locked_keys = locked;
    }

    /// 잠긴 제약의 사유(이름, 글자 묶음)를 넣는다 — 안내 줄이 "무엇을 지키지 못하는지"를 속성별로 말한다.
    pub(crate) fn set_key_reasons(&mut self, reasons: Vec<(String, String)>) {
        self.key_reasons = reasons;
    }

    /// 인덱스 코멘트를 읽었는가 — 참일 때만 코멘트 칸을 고칠 수 있다.
    pub(crate) fn set_index_comments(&mut self, read: bool) {
        self.index_comments_read = read;
    }

    /// 인덱스 코멘트 칸을 고칠 수 있는가: 새 테이블이면 방언이 받는가만 · 기존 테이블이면 코멘트를 읽었고, 읽지 못한 인덱스(`U`)가
    /// 아니고, MySQL 계열의 잠긴 인덱스가 아니다(거기서는 코멘트 변경 = 다시 만들기라 표현 못 하는 속성을 잃는다).
    fn index_comment_editable(&self, row: usize) -> bool {
        use nsql_ddl::Dialect as D;
        let d = self.dialect();
        if !matches!(d, D::Postgres | D::Mssql | D::Mysql) {
            return false;
        }
        let is_new = self
            .edit
            .indexes
            .get(row)
            .is_some_and(|i| i.origin.is_none());
        if is_new {
            return true;
        }
        match self.index_lock(row) {
            None => self.index_comments_read,
            Some("U") => false,
            Some(_) => self.index_comments_read && d != D::Mysql,
        }
    }

    /// `complete` = 인덱스의 덧붙은 속성을 읽었다(또는 그 방언에는 읽을 것이 없다) · `locked` = 고치면 안 되는 인덱스와 사유.
    pub(crate) fn set_index_lock(&mut self, complete: bool, locked: Vec<(String, String)>) {
        self.indexes_complete = complete;
        self.locked_indexes = locked;
    }

    /// 일부 칸을 잠글 컬럼과 사유(서버에서 읽은 자동 증가 · 생성 컬럼 · MySQL 속성).
    pub(crate) fn set_col_lock(&mut self, locked: Vec<(String, String)>) {
        self.locked_cols = locked;
    }

    /// 그 컬럼 줄의 잠금 사유 글자(서버에서 읽은 컬럼만 · 없으면 빈 글).
    fn col_lock(&self, row: usize) -> &str {
        self.edit
            .columns
            .get(row)
            .and_then(|c| c.origin.as_deref())
            .and_then(|o| self.locked_cols.iter().find(|(n, _)| n == o))
            .map_or("", |(_, w)| w.as_str())
    }

    /// 그 컬럼 칸이 속성 때문에 잠겼는가: `M`(MySQL) = 타입·NULL·기본값·코멘트(어느 것이든 정의 전체를 다시 쓴다) · `G`(생성
    /// 컬럼) = 타입·NULL·기본값 · `I`(자동 증가) = NULL·기본값(자동 증가 컬럼은 NOT NULL이고 기본값을 가질 수 없다). 이름 칸은 늘 열림.
    fn col_cell_locked(&self, row: usize, col: usize) -> bool {
        let why = self.col_lock(row);
        if why.is_empty() || col == 0 {
            return false;
        }
        if why.contains('M') {
            return true;
        }
        (why.contains('G') && col <= 3) || (why.contains('I') && (col == 2 || col == 3))
    }

    /// 그 인덱스 줄의 잠금 사유(서버에서 읽은 인덱스만 · 잠기지 않았으면 None · 속성을 못 읽었으면 `U`).
    fn index_lock(&self, row: usize) -> Option<&str> {
        let o = self.edit.indexes.get(row)?.origin.as_deref()?;
        match self.locked_indexes.iter().find(|(n, _)| n == o) {
            Some((_, why)) => Some(why.as_str()),
            None if !self.indexes_complete => Some("U"),
            None => None,
        }
    }

    /// 그 제약 줄의 잠금 사유 글자(없으면 빈 글).
    fn key_reason(&self, row: usize) -> &str {
        self.edit
            .keys
            .get(row)
            .and_then(|k| k.origin.as_deref())
            .and_then(|o| self.key_reasons.iter().find(|(n, _)| n == o))
            .map_or("", |(_, w)| w.as_str())
    }

    /// 읽기 전용 탭인가(운영 금지 · 지원하지 않는 방언) — 상태줄의 `Read-only` 칸이 본다.
    pub(crate) fn is_read_only(&self) -> bool {
        self.read_only.is_some()
    }

    /// 어림 바이트(메모리 원장 `Cat::TableEdit`): 모델 둘 + 되돌리기 기록 + 계획 문장 + 기록 섹션.
    pub(crate) fn approx_bytes(&self) -> u64 {
        fn table(t: &Table) -> usize {
            t.schema.len()
                + t.name.len()
                + t.comment.len()
                + t.columns
                    .iter()
                    .map(|c| {
                        c.name.len() + c.data_type.len() + c.default.len() + c.comment.len() + 96
                    })
                    .sum::<usize>()
                + t.keys
                    .iter()
                    .map(|k| {
                        k.name.len()
                            + k.check.len()
                            + k.ref_table.len()
                            + k.cols
                                .iter()
                                .chain(&k.ref_cols)
                                .map(|c| c.len() + 24)
                                .sum::<usize>()
                            + 160
                    })
                    .sum::<usize>()
                + t.indexes
                    .iter()
                    .map(|i| i.name.len() + i.cols.iter().map(|c| c.len() + 24).sum::<usize>() + 72)
                    .sum::<usize>()
        }
        let hist: usize = self.undo.iter().chain(&self.redo).map(table).sum();
        let plan: usize = self.plan.stmts.iter().map(|s| s.sql.len() + 32).sum();
        let log: usize = self.history.iter().flatten().map(|s| s.len() + 24).sum();
        (table(&self.orig)
            + table(&self.edit)
            + table(&self.last)
            + hist
            + plan
            + log
            + self.ddl.text().len()) as u64
    }

    /// 적용 하나를 기록 섹션 맨 위에(시각 · 결과 글 · 보관한 스크립트 파일).
    pub(crate) fn push_history(&mut self, when: String, result: String, file: String) {
        self.history.insert(0, [when, result, file]);
    }

    /// 기록 `i`번째의 스크립트 파일 경로.
    pub(crate) fn history_file(&self, i: usize) -> Option<&str> {
        self.history
            .get(i)
            .map(|h| h[2].as_str())
            .filter(|f| !f.is_empty())
    }

    /// 판정용(기동 명령 `tbledit.test_panic` · 호스트가 시험 훅 env를 확인한 뒤에만 부른다).
    pub(crate) fn arm_test_panic(&mut self) {
        self.test_panic = true;
    }

    pub(crate) fn set_read_only(&mut self, reason: Option<String>) {
        self.read_only = reason;
    }

    pub(crate) fn dialect(&self) -> Dialect {
        self.dialect
    }

    pub(crate) fn is_new(&self) -> bool {
        self.is_new
    }

    pub(crate) fn loaded(&self) -> bool {
        self.loaded
    }

    /// 적용 전 테이블(스키마 · 이름).
    pub(crate) fn orig(&self) -> &Table {
        &self.orig
    }

    pub(crate) fn edited(&self) -> &Table {
        &self.edit
    }

    pub(crate) fn plan(&self) -> &Plan {
        &self.plan
    }

    /// 지금 계획이 SQLite 테이블 재생성이면 그 문장 묶음(호스트는 문장을 하나씩 보내지 않고 이것을 실행기에 통째로 넘긴다).
    pub(crate) fn rebuild(&self) -> Option<&nsql_ddl::rebuild::RebuildPlan> {
        self.rebuild.as_ref()
    }

    /// 설정 `tbledit.sqlite_rebuild` 반영(바뀌었으면 계획을 다시 세운다).
    pub(crate) fn set_rebuild_on(&mut self, on: bool) {
        if self.rebuild_on != on {
            self.rebuild_on = on;
            if self.loaded {
                self.recalc();
            }
        }
    }

    /// 서버에서 읽은 재생성 원천(SQLite `main`만 · 못 읽었으면 `None` = 재생성하지 않는다).
    pub(crate) fn set_rebuild_src(&mut self, src: Option<nsql_ddl::rebuild::RebuildSource>) {
        self.rebuild_src = src;
    }

    /// 재생성 판정을 계획에 입힌다(132 §8): 재생성이 필요한 막힘이 있고 설정이 켜져 있으면 계획기를 돌려, 통과하면 문장 목록을
    /// 재생성 문장으로 **갈아 끼우고**(편집 모델 전체가 새 테이블에 담긴다 = 낱개 ALTER는 필요 없다) 그 막힘을 걷는다.
    /// 거절이면 종전 그대로(막힘 유지) + 사유.
    fn resolve_rebuild(&mut self) {
        self.rebuild = None;
        self.rebuild_refused = None;
        if self.kind == nsql_ddl::EditKind::Sequence
            || self.is_new
            || self.dialect != Dialect::Sqlite
        {
            return;
        }
        let needs = self
            .plan
            .blocked
            .iter()
            .any(|b| b.reason == Reason::NeedsRebuild);
        // 뷰(132 §6): 막힘 = 이름 변경뿐 → 지우고 새 이름으로 다시 만든다(원본 글의 이름 자리만 바꾼다).
        if self.kind == nsql_ddl::EditKind::View {
            match nsql_ddl::rebuild::decide_view(
                self.rebuild_on,
                needs,
                self.rebuild_src.as_ref(),
                &self.orig.name,
                &self.edit.name,
            ) {
                None => {}
                Some(Err(why)) => self.rebuild_refused = Some(why),
                Some(Ok(rp)) => {
                    self.plan.stmts = rp
                        .statements()
                        .into_iter()
                        .map(|sql| nsql_ddl::Stmt {
                            sql,
                            risk: nsql_ddl::Risk::Warn,
                        })
                        .collect();
                    self.plan
                        .blocked
                        .retain(|b| b.reason != Reason::NeedsRebuild);
                    self.rebuild = Some(rp);
                }
            }
            return;
        }
        match nsql_ddl::rebuild::decide(
            self.rebuild_on,
            needs,
            self.rebuild_src.as_ref(),
            &self.orig,
            &self.edit,
        ) {
            None => {}
            Some(Err(why)) => self.rebuild_refused = Some(why),
            Some(Ok(rp)) => {
                // 원본 컬럼을 지웠으면 그 값이 사라진다 = Danger · 그 밖은 Warn(전체를 다시 쓴다 · 실패할 수 있다).
                let dropped = self.orig.columns.iter().any(|o| {
                    !self
                        .edit
                        .columns
                        .iter()
                        .any(|c| c.origin.as_deref() == Some(o.name.as_str()))
                });
                let risk = if dropped {
                    nsql_ddl::Risk::Danger
                } else {
                    nsql_ddl::Risk::Warn
                };
                self.plan.stmts = rp
                    .statements()
                    .into_iter()
                    .map(|sql| nsql_ddl::Stmt { sql, risk })
                    .collect();
                self.plan
                    .blocked
                    .retain(|b| b.reason != Reason::NeedsRebuild);
                self.rebuild = Some(rp);
            }
        }
    }

    /// 재생성 거절 사유의 안내 글.
    fn rebuild_refusal_text(why: nsql_ddl::rebuild::RebuildRefusal) -> String {
        use nsql_ddl::rebuild::RebuildRefusal as R;
        match why {
            R::NoSource => t(Tbe2Msg::RebuildNoSource.msg()).to_string(),
            R::Feature(w) => tf(Tbe2Msg::RebuildFeature.msg(), &[w]),
            R::Mismatch(w) => tf(Tbe2Msg::RebuildMismatch.msg(), &[w]),
            R::NoColumns => t(Tbe2Msg::RebuildNoColumns.msg()).to_string(),
            R::Renamed => t(Tbe2Msg::RebuildRenamed.msg()).to_string(),
        }
    }

    /// 적용할 것이 있는가(탭의 미저장 표식).
    pub(crate) fn is_dirty(&self) -> bool {
        if self.is_new {
            !self.edit.name.is_empty() || !self.edit.columns.is_empty()
        } else {
            !self.plan.stmts.is_empty() || !self.plan.blocked.is_empty()
        }
    }

    /// 적용할 수 있는가: 문장이 있고 · 읽기 전용이 아니고 · 이름·타입이 빈 컬럼이 없다(새 테이블은 이름과 컬럼 하나 이상).
    pub(crate) fn can_apply(&self) -> bool {
        self.read_only.is_none()
            && self.busy.is_none()
            && self.notice.is_none()
            && self.loaded
            && !self.plan.stmts.is_empty()
            && !self.edit.name.trim().is_empty()
            && (self.kind != nsql_ddl::EditKind::Table || !self.edit.columns.is_empty())
            && self
                .edit
                .columns
                .iter()
                .all(|c| !c.name.trim().is_empty() && !c.data_type.trim().is_empty())
    }

    /// 지금의 스크립트(미리보기 · 적용 창).
    pub(crate) fn script(&self) -> String {
        nsql_ddl::script(self.dialect, &self.plan.stmts)
    }

    pub(crate) fn set_bounds(&mut self, b: Rect, scale: f32) {
        self.bounds = b;
        if (scale - self.scale).abs() > f32::EPSILON {
            self.cell.set_scale(scale);
            self.ddl.set_scale(scale);
        }
        self.scale = scale;
    }

    pub(crate) fn set_focused(&mut self, on: bool) {
        self.focused = on;
        if !on {
            self.ddl.set_focused(false);
        }
    }

    pub(crate) fn take_actions(&mut self) -> Vec<TbAction> {
        std::mem::take(&mut self.actions)
    }

    /// 클립보드·IME의 대상 상자: 셀 편집 중이면 그 상자 · 아니면 DDL 미리보기.
    pub(crate) fn textbox_mut(&mut self) -> &mut TextBox {
        if self.editing.is_some() {
            &mut self.cell
        } else {
            &mut self.ddl
        }
    }

    pub(crate) fn popup_open(&self) -> bool {
        self.ddl.popup_open() || !self.sugg.is_empty()
    }

    /// 지금 편집 중인 칸이 컬럼 섹션의 타입 칸인가.
    fn editing_type(&self) -> bool {
        self.section == Section::Columns
            && matches!(self.editing, Some(Target::Cell { col: 1, .. }))
    }

    /// 타입 완성 목록을 지금 친 글로 다시 거른다(앞머리 일치 · 대소문자 무시 · 이미 목록의 글과 같으면 닫는다).
    fn refresh_sugg(&mut self, show_all: bool) {
        self.sugg.clear();
        self.sugg_sel = None;
        if self.editing_cols() {
            // 컬럼 이름 완성: 마지막 쉼표 뒤 낱말의 앞머리 일치(대소문자 무시) · 이미 적은 컬럼과 다 친 이름은 뺀다.
            let text = self.cell.text();
            let (head, tok) = Self::cols_token(&text);
            let tok = tok.trim().trim_matches('"').to_lowercase();
            let used: Vec<String> = head
                .split(',')
                .map(|p| {
                    let l = p.trim().to_lowercase();
                    let l = l
                        .strip_suffix(" desc")
                        .or_else(|| l.strip_suffix(" asc"))
                        .unwrap_or(&l);
                    l.trim().trim_matches('"').to_string()
                })
                .collect();
            self.sugg = self
                .edit
                .columns
                .iter()
                .map(|c| c.name.clone())
                .filter(|n| {
                    let l = n.to_lowercase();
                    !n.is_empty() && l.starts_with(&tok) && l != tok && !used.contains(&l)
                })
                .collect();
            return;
        }
        if !self.editing_type() {
            return;
        }
        let typed = self.cell.text().trim().to_lowercase();
        self.sugg = type_suggestions(self.dialect, &typed, show_all)
            .into_iter()
            .map(str::to_string)
            .collect();
    }

    /// 완성 목록의 `i`번째를 타입 칸에 넣고 확정한다.
    fn accept_sugg(&mut self, i: usize) {
        let Some(choice) = self.sugg.get(i).cloned() else {
            return;
        };
        if self.editing_cols() {
            // 컬럼 목록: 마지막 낱말만 고른 이름으로 바꾸고 편집을 잇는다(쉼표를 치면 남은 컬럼이 다시 뜬다).
            let text = self.cell.text();
            let (head, _) = Self::cols_token(&text);
            let joined = if head.is_empty() {
                choice
            } else {
                format!("{} {choice}", head.trim_end())
            };
            self.cell.set_text(&joined);
            let mut inv = Invalidations::default();
            self.cell.on_event(
                &InputEvent::Key {
                    key: Key::End,
                    shift: false,
                    primary: false,
                },
                &mut inv,
            );
            self.refresh_sugg(false);
            return;
        }
        self.cell.set_text(&choice);
        self.commit_edit();
    }

    fn s(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    fn specs(&self) -> &'static [ColSpec] {
        match self.section {
            Section::Columns => COLS_COLUMNS,
            Section::Keys => COLS_KEYS,
            Section::Indexes => COLS_INDEXES,
            Section::Options => COLS_OPTIONS,
            Section::Partitions => COLS_PARTITIONS,
            Section::History => COLS_HISTORY,
        }
    }

    fn rows(&self) -> usize {
        match self.section {
            Section::Columns => self.edit.columns.len(),
            Section::Keys => self.edit.keys.len(),
            Section::Indexes => self.edit.indexes.len(),
            Section::Options => self.opt_specs().len(),
            Section::Partitions => self.edit.partitions.len(),
            Section::History => self.history.len(),
        }
    }

    /// 지금 보이는 섹션들: 종류의 섹션 가운데 파티션 섹션은 그 방언에 파티션이 있고 · 새 테이블이거나 파티션 테이블일 때만.
    pub(crate) fn sections(&self) -> Vec<Section> {
        let part = nsql_ddl::caps(self.dialect()).partition != nsql_ddl::PartCaps::None
            && (self.is_new
                || !self
                    .orig
                    .option(nsql_ddl::OptKey::PartitionBy)
                    .trim()
                    .is_empty());
        Section::of(self.kind)
            .iter()
            .copied()
            .filter(|s| *s != Section::Partitions || part)
            .collect()
    }

    /// 파티션을 고칠 수 있는 방언인가(추가 · 삭제) · 이름을 바꿀 수 있는가.
    fn part_caps(&self) -> (bool, bool) {
        match nsql_ddl::caps(self.dialect()).partition {
            nsql_ddl::PartCaps::Edit { rename } => (true, rename),
            _ => (false, false),
        }
    }

    /// 이 방언이 아는 저장 옵션(능력표 순서 = 옵션 섹션의 행).
    fn opt_specs(&self) -> &'static [nsql_ddl::OptSpec] {
        nsql_ddl::caps(self.dialect()).options_of(self.kind)
    }

    pub(crate) fn kind(&self) -> nsql_ddl::EditKind {
        self.kind
    }

    /// 연 객체의 종류를 정한다(탭을 만들 때 한 번) — 첫 섹션 = 그 종류의 첫 섹션.
    pub(crate) fn set_kind(&mut self, kind: nsql_ddl::EditKind) {
        self.kind = kind;
        if let Some(first) = Section::of(kind).first() {
            self.section = *first;
        }
        self.recalc();
    }

    /// 섹션 탭의 이름 — 시퀀스의 옵션 섹션은 "속성".
    fn sec_label(&self, s: Section) -> Msg {
        match (self.kind, s) {
            (nsql_ddl::EditKind::Sequence, Section::Options) => Tbe2Msg::SecProperties.msg(),
            _ => s.label(),
        }
    }

    /// 옵션 값을 서버에서 읽었는가(새 테이블은 읽을 것이 없다 = 고칠 수 있다). 읽지 못했으면 섹션 전체를 잠근다 —
    /// 모르는 값을 덮어쓰지 않는다.
    fn opts_known(&self) -> bool {
        self.is_new || !self.orig.options.is_empty()
    }

    /// 옵션 행의 값 칸을 고칠 수 있는가: 읽기 전용 옵션은 늘 잠금 · 새 테이블 전용 옵션은 새 테이블에서만.
    fn opt_editable(&self, row: usize) -> bool {
        let Some(spec) = self.opt_specs().get(row) else {
            return false;
        };
        self.opts_known()
            && match spec.change {
                nsql_ddl::OptChange::ReadOnly => false,
                nsql_ddl::OptChange::CreateOnly => self.is_new,
                nsql_ddl::OptChange::Cheap | nsql_ddl::OptChange::Rewrites => true,
            }
    }

    fn opt_note(&self, spec: &nsql_ddl::OptSpec) -> Msg {
        if !self.opts_known() {
            return Tbe2Msg::NoteUnread.msg();
        }
        match (spec.key, spec.change) {
            (nsql_ddl::OptKey::DefaultCharset | nsql_ddl::OptKey::DefaultCollation, _) => {
                Tbe2Msg::NoteCharset.msg()
            }
            (nsql_ddl::OptKey::ViewCheckOption, _) => Tbe2Msg::NoteViewOption.msg(),
            (nsql_ddl::OptKey::PartitionBy, nsql_ddl::OptChange::CreateOnly) => {
                Tbe2Msg::NotePartitionBy.msg()
            }
            (nsql_ddl::OptKey::SeqLast, _) => Tbe2Msg::NoteSeqLast.msg(),
            (nsql_ddl::OptKey::SeqRestart, _) => Tbe2Msg::NoteSeqRestart.msg(),
            (_, nsql_ddl::OptChange::Cheap) if self.kind == nsql_ddl::EditKind::Sequence => {
                Tbe2Msg::NoteSeqNext.msg()
            }
            (_, nsql_ddl::OptChange::CreateOnly) if self.kind == nsql_ddl::EditKind::Sequence => {
                Tbe2Msg::NoteSeqCreateOnly.msg()
            }
            (_, nsql_ddl::OptChange::Cheap) => Tbe2Msg::NoteCheap.msg(),
            (_, nsql_ddl::OptChange::Rewrites) => Tbe2Msg::NoteRewrites.msg(),
            (_, nsql_ddl::OptChange::CreateOnly) => Tbe2Msg::NoteCreateOnly.msg(),
            (_, nsql_ddl::OptChange::ReadOnly) => Tbe2Msg::NoteReadOnly.msg(),
        }
    }

    fn cell_text(&self, row: usize, col: usize) -> String {
        match self.section {
            Section::Columns => {
                self.edit
                    .columns
                    .get(row)
                    .map_or_else(String::new, |c| match col {
                        0 => c.name.clone(),
                        1 => c.data_type.clone(),
                        2 => String::new(),
                        3 => c.default.clone(),
                        _ => c.comment.clone(),
                    })
            }
            Section::Keys => self
                .edit
                .keys
                .get(row)
                .map_or_else(String::new, |k| match col {
                    0 => k.name.clone(),
                    1 => kind_text(k.kind).to_string(),
                    2 => k.cols.join(", "),
                    _ => match k.kind {
                        KeyKind::Foreign => {
                            let mut s = k.ref_table.clone();
                            if !k.ref_cols.is_empty() {
                                s.push_str(&format!("({})", k.ref_cols.join(", ")));
                            }
                            if !k.on_delete.is_empty() {
                                s.push_str(&format!(" ON DELETE {}", k.on_delete));
                            }
                            if !k.on_update.is_empty() {
                                s.push_str(&format!(" ON UPDATE {}", k.on_update));
                            }
                            s
                        }
                        KeyKind::Check => k.check.clone(),
                        _ => String::new(),
                    },
                }),
            Section::History => self
                .history
                .get(row)
                .and_then(|h| h.get(col))
                .cloned()
                .unwrap_or_default(),
            Section::Partitions => {
                self.edit
                    .partitions
                    .get(row)
                    .map_or_else(String::new, |p| match col {
                        0 => p.name.clone(),
                        _ => p.bound.clone(),
                    })
            }
            Section::Options => {
                self.opt_specs()
                    .get(row)
                    .map_or_else(String::new, |spec| match col {
                        0 => t(opt_label(spec.key)).to_string(),
                        1 => self.edit.option(spec.key).to_string(),
                        _ => t(self.opt_note(spec)).to_string(),
                    })
            }
            Section::Indexes => {
                self.edit
                    .indexes
                    .get(row)
                    .map_or_else(String::new, |i| match col {
                        0 => i.name.clone(),
                        1 => String::new(),
                        3 => i.comment.clone(),
                        4 => i.options.clone(),
                        _ => i.cols.join(", "),
                    })
            }
        }
    }

    fn cell_checked(&self, row: usize, col: usize) -> bool {
        match (self.section, col) {
            (Section::Columns, 2) => self.edit.columns.get(row).is_some_and(|c| !c.nullable),
            (Section::Indexes, 1) => self.edit.indexes.get(row).is_some_and(|i| i.unique),
            _ => false,
        }
    }

    /// 그 칸을 고칠 수 있는가. 서버에서 읽은 외래 키·체크 제약은 이름만(식·삭제 규칙을 읽지 않았으므로 고치면 잃는다 → 지우고
    /// 새로 만드는 길만) · 종류는 새 제약만 바꾼다 · 기본 키/유니크의 정의 칸은 없다.
    fn cell_editable(&self, row: usize, col: usize) -> bool {
        if self.locked() {
            return false;
        }
        match self.section {
            // 뷰의 컬럼은 정의가 정한다 — 코멘트 칸만(그 방언이 뷰 컬럼 코멘트를 받을 때).
            Section::Columns if self.kind == nsql_ddl::EditKind::View => {
                col == 4 && nsql_ddl::caps(self.dialect()).view.column_comment
            }
            Section::Columns => !self.col_cell_locked(row, col),
            // 잠긴 인덱스(표현 못 하는 속성) = 이름만.
            Section::Indexes => match col {
                0 => true,
                3 => self.index_comment_editable(row),
                // 옵션 = 그 방언이 받는 것이 있을 때만(PostgreSQL · SQL Server) · 잠긴 인덱스는 다른 칸과 같이 막는다.
                4 => {
                    matches!(
                        self.dialect(),
                        nsql_ddl::Dialect::Postgres | nsql_ddl::Dialect::Mssql
                    ) && self.index_lock(row).is_none()
                }
                _ => self.index_lock(row).is_none(),
            },
            Section::History => false,
            Section::Options => col == 1 && self.opt_editable(row),
            // 파티션: 새 줄은 이름 · 경계 · 서버에 있는 줄은 이름만(그 방언이 이름 변경을 받을 때) — 경계는 못 바꾼다.
            Section::Partitions => {
                let (edit, rename) = self.part_caps();
                match self.edit.partitions.get(row) {
                    Some(p) if edit && p.origin.is_none() => true,
                    Some(_) => edit && rename && col == 0,
                    None => false,
                }
            }
            Section::Keys => {
                let Some(k) = self.edit.keys.get(row) else {
                    return false;
                };
                let fixed = self.key_fixed(row);
                match col {
                    0 => true,
                    1 => k.origin.is_none(),
                    2 => !fixed && k.kind != KeyKind::Check,
                    _ => !fixed && matches!(k.kind, KeyKind::Foreign | KeyKind::Check),
                }
            }
        }
    }

    /// 서버에서 읽은 외래 키·체크 제약 가운데 **이름·삭제만** 되는 줄인가: 덧붙은 속성(규칙 · 식)을 읽지 못한 방언이거나, 표현하지
    /// 못하는 속성(지연 검사 · 비활성 등)이 있어 잠긴 제약이다(D-563).
    fn key_fixed(&self, row: usize) -> bool {
        let Some(k) = self.edit.keys.get(row) else {
            return false;
        };
        let locked = k
            .origin
            .as_deref()
            .is_some_and(|o| self.locked_keys.iter().any(|l| l == o));
        k.origin.is_some()
            && matches!(k.kind, KeyKind::Foreign | KeyKind::Check)
            && (!self.keys_complete || locked)
    }

    /// 칸에 글을 넣는다(편집 확정 · 시험 명령 공용). 바뀌었으면 true.
    pub(crate) fn set_cell(&mut self, row: usize, col: usize, text: &str) -> bool {
        if !self.cell_editable(row, col) || self.cell_text(row, col) == text {
            return false;
        }
        let d = self.fold_dialect();
        match self.section {
            Section::Columns => {
                let Some(c) = self.edit.columns.get_mut(row) else {
                    return false;
                };
                match col {
                    0 => {
                        // 이름이 바뀌면 그 이름을 쓰는 제약·인덱스의 컬럼 목록도 따라간다(이름만 바뀐 것 = 제약 변경 아님).
                        let old = std::mem::replace(&mut c.name, nsql_ddl::fold_new_name(d, text));
                        let new = c.name.clone();
                        if !old.is_empty() {
                            for k in &mut self.edit.keys {
                                for kc in k.cols.iter_mut().filter(|kc| **kc == old) {
                                    kc.clone_from(&new);
                                }
                                // 체크 제약의 식 안의 이름도 따라간다(12-05 · `diff`가 같은 함수로 견준다).
                                if k.kind == KeyKind::Check && !k.check.is_empty() {
                                    k.check = nsql_ddl::rename_expr_columns(&k.check, &|c| {
                                        (c == old).then(|| new.clone())
                                    });
                                }
                            }
                            for i in &mut self.edit.indexes {
                                // 항목은 `이름 [COLLATE 콜레이션] [DESC]`일 수 있다 — 이름만 옮기고 꼬리는 그대로(12-04).
                                for ic in &mut i.cols {
                                    let (n, coll, desc) = nsql_ddl::split_index_col(ic);
                                    if n == old {
                                        *ic = nsql_ddl::index_col(&new, coll, desc);
                                    }
                                }
                                // 옵션 글(포함 컬럼 · 조건) 안의 이름도 따라간다(12-04 · `diff`가 같은 함수로 견준다).
                                if !i.options.is_empty() {
                                    i.options =
                                        nsql_ddl::rename_index_option_columns(&i.options, &|c| {
                                            (c == old).then(|| new.clone())
                                        });
                                }
                            }
                        }
                    }
                    1 => c.data_type = text.trim().to_string(),
                    3 => c.default = text.trim().to_string(),
                    4 => c.comment = text.to_string(),
                    _ => return false,
                }
            }
            Section::Keys => {
                let Some(k) = self.edit.keys.get_mut(row) else {
                    return false;
                };
                match col {
                    0 => k.name = nsql_ddl::fold_new_name(d, text),
                    2 => k.cols = split_list(d, text),
                    3 if k.kind == KeyKind::Foreign => {
                        let (tbl, cols, rule, upd) = parse_fk(d, text);
                        k.ref_table = tbl;
                        k.ref_cols = cols;
                        k.on_delete = rule;
                        k.on_update = upd;
                    }
                    3 if k.kind == KeyKind::Check => k.check = text.trim().to_string(),
                    _ => return false,
                }
            }
            Section::History => return false,
            Section::Partitions => {
                let Some(p) = self.edit.partitions.get_mut(row) else {
                    return false;
                };
                match col {
                    0 => p.name = nsql_ddl::fold_new_name(d, text),
                    _ => p.bound = text.trim().to_string(),
                }
            }
            Section::Options => {
                let Some(spec) = self.opt_specs().get(row) else {
                    return false;
                };
                if col != 1 || !self.opt_editable(row) {
                    return false;
                }
                self.edit.set_option(spec.key, text.trim());
            }
            Section::Indexes => match col {
                0 => {
                    let Some(i) = self.edit.indexes.get_mut(row) else {
                        return false;
                    };
                    i.name = nsql_ddl::fold_new_name(d, text);
                }
                2 => {
                    let cols = split_index_cols(d, text);
                    if !self.index_change(row, Some(cols), None) {
                        return false;
                    }
                }
                3 => {
                    if !self.index_comment_editable(row) {
                        return false;
                    }
                    let Some(i) = self.edit.indexes.get_mut(row) else {
                        return false;
                    };
                    i.comment = text.trim().to_string();
                }
                4 => {
                    if !self.cell_editable(row, 4) {
                        return false;
                    }
                    // 방언이 받지 않는 절 · 풀 수 없는 글 = 거절(칸은 그대로) · 받으면 정규 꼴로.
                    let Some(norm) = nsql_ddl::normalize_index_options(d, text) else {
                        return false;
                    };
                    let Some(i) = self.edit.indexes.get_mut(row) else {
                        return false;
                    };
                    i.options = norm;
                }
                _ => return false,
            },
        }
        self.recalc();
        true
    }

    /// 체크 칸 뒤집기 · 새 제약의 종류 돌리기.
    pub(crate) fn toggle(&mut self, row: usize, col: usize) -> bool {
        if self.locked() {
            return false;
        }
        match (self.section, col) {
            (Section::Columns, 2) => {
                if self.col_cell_locked(row, 2) || self.kind == nsql_ddl::EditKind::View {
                    return false;
                }
                match self.edit.columns.get_mut(row) {
                    Some(c) => c.nullable = !c.nullable,
                    None => return false,
                }
            }
            // 켬/끔 옵션은 Space · 클릭으로 뒤집는다(값 글 = true / false).
            (Section::Options, 1) => {
                let Some(spec) = self.opt_specs().get(row) else {
                    return false;
                };
                if spec.input != nsql_ddl::OptInput::Bool || !self.opt_editable(row) {
                    return false;
                }
                let now = self.edit.option(spec.key).eq_ignore_ascii_case("true");
                self.edit
                    .set_option(spec.key, if now { "false" } else { "true" });
            }
            (Section::Indexes, 1) => {
                let Some(now) = self.edit.indexes.get(row).map(|i| i.unique) else {
                    return false;
                };
                if self.index_lock(row).is_some() {
                    return false;
                }
                self.index_change(row, None, Some(!now));
            }
            (Section::Keys, 1) => {
                let table = self.edit.name.clone();
                let Some(k) = self.edit.keys.get_mut(row) else {
                    return false;
                };
                if k.origin.is_some() {
                    return false;
                }
                let next = match k.kind {
                    KeyKind::Primary => KeyKind::Unique,
                    KeyKind::Unique => KeyKind::Foreign,
                    KeyKind::Foreign => KeyKind::Check,
                    KeyKind::Check => KeyKind::Primary,
                };
                // 자동으로 붙인 이름이면 종류 꼬리도 따라 바꾼다.
                let auto = format!("{table}_{}", kind_suffix(k.kind));
                if k.name.starts_with(&auto) {
                    k.name = format!("{table}_{}{}", kind_suffix(next), &k.name[auto.len()..]);
                }
                k.kind = next;
            }
            _ => return false,
        }
        self.recalc();
        true
    }

    pub(crate) fn set_section(&mut self, s: Section) {
        // 이 종류에 없는 섹션으로는 가지 않는다(기동 명령 `tbledit.section:<id>`도 이 길).
        if !self.sections().contains(&s) {
            return;
        }
        if self.section != s {
            self.commit_edit();
            self.section = s;
            self.sel_row = 0;
            self.sel_col = 0;
            self.top = 0;
        }
    }

    /// 새 행을 맨 끝에 더한다. 새 행으로 선택이 옮겨 간다.
    pub(crate) fn add_row(&mut self) -> bool {
        if self.locked() || self.kind == nsql_ddl::EditKind::View {
            return false;
        }
        self.commit_edit();
        // 기본 = 맨 끝(가운데 자리 지정은 MySQL만 문장이 된다) · 설정 `tbledit.add_row = after`면 선택 행 바로 아래.
        let at = if self.add_after && self.rows() > 0 {
            (self.sel_row + 1).min(self.rows())
        } else {
            self.rows()
        };
        let table = self.edit.name.clone();
        match self.section {
            Section::Columns => self.edit.columns.insert(
                at,
                Column {
                    nullable: true,
                    ..Column::default()
                },
            ),
            Section::Keys => {
                let kind = if self.edit.keys.iter().any(|k| k.kind == KeyKind::Primary) {
                    KeyKind::Unique
                } else {
                    KeyKind::Primary
                };
                let n = self.edit.keys.iter().filter(|k| k.kind == kind).count();
                let name = if kind == KeyKind::Primary {
                    format!("{table}_PK")
                } else {
                    format!("{table}_{}{}", kind_suffix(kind), n + 1)
                };
                self.edit.keys.insert(
                    at,
                    nsql_ddl::Key {
                        name: nsql_ddl::fold_new_name(self.fold_dialect(), &name),
                        kind,
                        ..nsql_ddl::Key::default()
                    },
                );
            }
            Section::History | Section::Options => return false,
            Section::Partitions => {
                if !self.part_caps().0 {
                    return false;
                }
                // 파티션은 늘 맨 끝에(범위 파티션은 경계 순서가 뜻이다 · 가운데에 끼우는 것은 분할 = 범위 밖).
                let at = self.edit.partitions.len();
                self.edit.partitions.push(nsql_ddl::Partition::default());
                self.sel_row = at;
                self.sel_col = 0;
                self.recalc();
                return true;
            }
            Section::Indexes => {
                // 이름 = 틀에서(설정 `tbledit.index_name`) — 컬럼을 적으면 따라 바뀐다(직접 고치기 전까지).
                let name = self.index_auto(None, &[], false);
                self.edit.indexes.insert(
                    at,
                    Index {
                        name,
                        ..Index::default()
                    },
                );
            }
        }
        self.sel_row = at;
        self.sel_col = 0;
        self.recalc();
        true
    }

    pub(crate) fn remove_row(&mut self, row: usize) -> bool {
        if self.locked() || row >= self.rows() || self.kind == nsql_ddl::EditKind::View {
            return false;
        }
        self.editing = None;
        match self.section {
            Section::Columns => {
                self.edit.columns.remove(row);
            }
            Section::Keys => {
                self.edit.keys.remove(row);
            }
            Section::History | Section::Options => return false,
            Section::Partitions => {
                if !self.part_caps().0 {
                    return false;
                }
                self.edit.partitions.remove(row);
            }
            Section::Indexes => {
                self.edit.indexes.remove(row);
            }
        }
        self.sel_row = self.sel_row.min(self.rows().saturating_sub(1));
        self.recalc();
        true
    }

    /// 컬럼 순서(위 = −1 · 아래 = +1) — 컬럼 섹션만. 방언이 못 옮기면 문장이 아니라 경고 줄이 된다.
    pub(crate) fn move_row(&mut self, row: usize, delta: i32) -> bool {
        if self.locked()
            || self.section != Section::Columns
            || self.kind == nsql_ddl::EditKind::View
        {
            return false;
        }
        let Some(to) = row.checked_add_signed(delta as isize) else {
            return false;
        };
        if row >= self.edit.columns.len() || to >= self.edit.columns.len() {
            return false;
        }
        self.commit_edit();
        self.edit.columns.swap(row, to);
        self.sel_row = to;
        self.recalc();
        true
    }

    pub(crate) fn set_table_name(&mut self, text: &str) -> bool {
        let n = nsql_ddl::fold_new_name(self.fold_dialect(), text);
        if self.locked() || n == self.edit.name {
            return false;
        }
        self.edit.name = n;
        self.recalc();
        true
    }

    pub(crate) fn set_table_comment(&mut self, text: &str) -> bool {
        if self.locked() || text == self.edit.comment {
            return false;
        }
        self.edit.comment = text.to_string();
        self.recalc();
        true
    }

    /// 모든 변경을 버린다(원본으로).
    pub(crate) fn revert(&mut self) {
        if self.busy.is_some() {
            return;
        }
        self.editing = None;
        self.edit = self.orig.editable();
        self.sel_row = 0;
        self.top = 0;
        self.recalc();
    }

    /// 되돌리기 기록을 비우고 지금 모델을 기준으로 삼는다.
    fn forget_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last = self.edit.clone();
    }

    /// 한 단계 되돌리기 — 되돌렸으면 true.
    pub(crate) fn undo(&mut self) -> bool {
        if self.busy.is_some() {
            return false;
        }
        self.cancel_edit();
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.edit, prev));
        self.last = self.edit.clone();
        self.after_history();
        true
    }

    /// 되돌린 것을 다시 — 했으면 true.
    pub(crate) fn redo(&mut self) -> bool {
        if self.busy.is_some() {
            return false;
        }
        self.cancel_edit();
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.edit, next));
        self.last = self.edit.clone();
        self.after_history();
        true
    }

    fn after_history(&mut self) {
        self.sel_row = self.sel_row.min(self.rows().saturating_sub(1));
        self.recalc();
    }

    fn recalc(&mut self) {
        // 모델이 달라졌으면 지난 상태를 한 단계 쌓는다(되돌리기·다시 실행 자신은 `last`를 먼저 맞춰 두어 쌓이지 않는다).
        if self.edit != self.last {
            self.undo
                .push(std::mem::replace(&mut self.last, self.edit.clone()));
            if self.undo.len() > UNDO_MAX {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        self.plan = if self.kind == nsql_ddl::EditKind::Sequence {
            // 시퀀스(132 §5): 그릇의 이름 · 코멘트 · 속성만 본다.
            if self.is_new {
                Plan {
                    stmts: if self.edit.name.trim().is_empty() {
                        Vec::new()
                    } else {
                        nsql_ddl::create_sequence(self.dialect, &self.edit)
                    },
                    blocked: Vec::new(),
                }
            } else {
                nsql_ddl::sequence_plan(self.dialect, &self.orig, &self.edit)
            }
        } else if self.kind == nsql_ddl::EditKind::View {
            nsql_ddl::view_plan(self.dialect, &self.orig, &self.edit)
        } else if self.is_new {
            Plan {
                stmts: if self.edit.columns.is_empty() {
                    Vec::new()
                } else {
                    nsql_ddl::create_table(self.dialect, &self.edit)
                },
                blocked: Vec::new(),
            }
        } else {
            // 잠근 제약(편집기가 속성을 보존하지 못하는 것)은 이름 변경 때문에라도 자동으로 다시 만들지 않는다.
            nsql_ddl::plan_keeping(
                self.dialect,
                &self.orig,
                &nsql_ddl::diff(&self.orig, &self.edit),
                &self.locked_keys,
            )
        };
        self.resolve_rebuild();
        self.ddl.set_text(&self.script());
        self.actions.push(TbAction::Changed);
    }

    /// 행의 상태 표식: `+` 새 것 · `*` 바뀐 것 · 빈 글 = 그대로.
    fn row_mark(&self, row: usize) -> &'static str {
        match self.section {
            Section::Columns => match self.edit.columns.get(row) {
                Some(c) => match c
                    .origin
                    .as_deref()
                    .and_then(|o| self.orig.columns.iter().find(|x| x.name == o))
                {
                    None => "+",
                    Some(o) => {
                        // 타입은 뜻으로 견준다(`varchar` = `character varying` · 문장 생성과 같은 잣대 — 글자만 다르면 바뀜이 아니다).
                        let same = o.name == c.name
                            && nsql_ddl::norm_type(&o.data_type)
                                == nsql_ddl::norm_type(&c.data_type)
                            && o.nullable == c.nullable
                            && o.default.trim() == c.default.trim()
                            && o.comment == c.comment;
                        if same {
                            ""
                        } else {
                            "*"
                        }
                    }
                },
                None => "",
            },
            Section::Keys => match self.edit.keys.get(row) {
                Some(k) => match k
                    .origin
                    .as_deref()
                    .and_then(|o| self.orig.keys.iter().find(|x| x.name == o))
                {
                    None => "+",
                    Some(o) => {
                        let mut same = k.clone();
                        same.origin = None;
                        if *o == same {
                            ""
                        } else {
                            "*"
                        }
                    }
                },
                None => "",
            },
            Section::History => "",
            Section::Partitions => match self.edit.partitions.get(row) {
                Some(p) => match p.origin.as_deref() {
                    None => "+",
                    Some(o) if o != p.name => "*",
                    Some(_) => "",
                },
                None => "",
            },
            Section::Options => match self.opt_specs().get(row) {
                Some(spec)
                    if !self.is_new
                        && !self
                            .orig
                            .option(spec.key)
                            .trim()
                            .eq_ignore_ascii_case(self.edit.option(spec.key).trim()) =>
                {
                    "*"
                }
                _ => "",
            },
            Section::Indexes => match self.edit.indexes.get(row) {
                Some(i) => match i
                    .origin
                    .as_deref()
                    .and_then(|o| self.orig.indexes.iter().find(|x| x.name == o))
                {
                    None => "+",
                    Some(o) => {
                        let mut same = i.clone();
                        same.origin = None;
                        if *o == same {
                            ""
                        } else {
                            "*"
                        }
                    }
                },
                None => "",
            },
        }
    }

    // ───────────────────────────── 편집

    fn target_rect(&self, tg: Target) -> Rect {
        match tg {
            Target::TableName => self.name_rect,
            Target::TableComment => self.comment_rect,
            Target::Cell { row, col } => {
                let (x, w) = self
                    .col_x
                    .get(col)
                    .copied()
                    .unwrap_or((self.grid_rect.x, 0));
                let y = self.grid_rect.y + self.row_h * (1 + row.saturating_sub(self.top) as i32);
                Rect::new(x, y, w, self.row_h)
            }
        }
    }

    fn begin_edit(&mut self, tg: Target, replace: Option<char>) {
        let text = match tg {
            Target::TableName => {
                if self.read_only.is_some() || self.busy.is_some() {
                    return;
                }
                self.edit.name.clone()
            }
            Target::TableComment => {
                if self.read_only.is_some() || self.busy.is_some() {
                    return;
                }
                self.edit.comment.clone()
            }
            Target::Cell { row, col } => {
                if !self.cell_editable(row, col) || self.specs().get(col).is_none_or(|s| s.check) {
                    return;
                }
                if self.section == Section::Keys && col == 1 {
                    return;
                }
                self.cell_text(row, col)
            }
        };
        self.editing = Some(tg);
        // ★ 편집 상자의 글자 시작 자리를 보기 모드(칸 왼쪽 + 6)와 같게(사용자 11-28 "보기 모드와 편집 모드의 글자 위치가 다르다" ·
        //   결과 그리드 셀 편집과 같은 방법 = TextBox 셀 여백) — 지정하지 않으면 보통 상자 여백(10)이라 오른쪽으로 밀린다.
        self.cell.set_cell_pad(Some(self.s(CELL_PAD)));
        let mut inv = Invalidations::default();
        match replace {
            Some(c) => {
                self.cell.set_text("");
                self.cell.set_focused(true);
                self.cell
                    .on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
            }
            None => {
                self.cell.set_text(&text);
                self.cell.set_focused(true);
                self.cell.on_event(&InputEvent::SelectAll, &mut inv);
            }
        }
        self.ddl.set_focused(false);
        // 타입 칸 = 완성 목록(전체 선택으로 열었으면 목록 전부 · 글자로 열었으면 그 글자로 거른 것).
        self.refresh_sugg(replace.is_none());
    }

    /// ★ IME 조합이 시작됐다(한글 등 · 사용자 11-28 "영문은 바로 고쳐지는데 한글은 반영되지 않는다"): 편집 중이 아니면 고른 칸의
    /// 편집을 **빈 글로** 연다 — 영문 글자를 쳤을 때(그 글자로 바꿔 쓰기)와 같은 뜻. 조합·확정 글자는 호스트가 이어서 편집
    /// 상자에 넣는다. 종전에는 편집 상자가 없어 조합이 읽기 전용 DDL 상자로 새어 사라졌다. 편집이 열려 있으면 true.
    pub(crate) fn ime_begin(&mut self) -> bool {
        if self.editing.is_some() {
            return true;
        }
        if self.ddl_focused() || self.locked() {
            return false;
        }
        self.begin_edit(
            Target::Cell {
                row: self.sel_row,
                col: self.sel_col,
            },
            None,
        );
        if self.editing.is_none() {
            return false;
        }
        self.cell.set_text("");
        self.refresh_sugg(false);
        true
    }

    /// 그 칸의 편집을 연다(판정용 기동 명령 `tbledit.edit:` — 마우스·키 없이 편집 상태와 완성 목록을 본다).
    pub(crate) fn edit_cell(&mut self, row: usize, col: usize) {
        if row < self.rows() {
            self.sel_row = row;
            self.sel_col = col;
            self.begin_edit(Target::Cell { row, col }, None);
        }
    }

    fn commit_edit(&mut self) {
        let Some(tg) = self.editing.take() else {
            return;
        };
        self.sugg.clear();
        self.sugg_sel = None;
        let text = self.cell.text();
        self.cell.set_focused(false);
        match tg {
            Target::TableName => {
                self.set_table_name(&text);
            }
            Target::TableComment => {
                self.set_table_comment(&text);
            }
            Target::Cell { row, col } => {
                self.set_cell(row, col, &text);
            }
        }
    }

    fn cancel_edit(&mut self) {
        self.sugg.clear();
        self.sugg_sel = None;
        self.editing = None;
        self.cell.set_focused(false);
    }

    fn visible_rows(&self) -> usize {
        ((self.grid_rect.h / self.row_h.max(1)) - 1).max(1) as usize
    }

    fn ensure_visible(&mut self) {
        let vis = self.visible_rows();
        if self.sel_row < self.top {
            self.top = self.sel_row;
        } else if self.sel_row >= self.top + vis {
            self.top = self.sel_row + 1 - vis;
        }
    }

    fn cell_at(&self, p: Point) -> Option<(usize, usize)> {
        if !self.grid_rect.contains(p) || p.y < self.grid_rect.y + self.row_h {
            return None;
        }
        let row = self.top + ((p.y - self.grid_rect.y) / self.row_h.max(1) - 1) as usize;
        let col = self
            .col_x
            .iter()
            .position(|&(x, w)| p.x >= x && p.x < x + w)?;
        (row < self.rows()).then_some((row, col))
    }

    fn press(&mut self, b: Btn) {
        if self.busy.is_some()
            && !(matches!(b, Btn::Sec(_)) || (b == Btn::Refresh && self.busy_refresh))
        {
            return;
        }
        match b {
            Btn::Sec(s) => self.set_section(s),
            Btn::Add => {
                if self.add_row() {
                    self.ensure_visible();
                    self.begin_edit(
                        Target::Cell {
                            row: self.sel_row,
                            col: 0,
                        },
                        None,
                    );
                }
            }
            Btn::Remove => {
                self.remove_row(self.sel_row);
            }
            Btn::Up => {
                self.move_row(self.sel_row, -1);
            }
            Btn::Down => {
                self.move_row(self.sel_row, 1);
            }
            Btn::NewIndex => {
                self.new_index_from_column();
            }
            Btn::Refresh => {
                self.commit_edit();
                self.actions.push(TbAction::Refresh);
            }
            Btn::Revert => self.revert(),
            Btn::OpenSource => self.actions.push(TbAction::OpenSource),
            Btn::Apply => {
                self.commit_edit();
                if self.can_apply() {
                    self.actions.push(TbAction::Apply);
                }
            }
            Btn::NoticeOk => {
                self.notice_ok();
            }
            Btn::NoticeLicense => self.actions.push(TbAction::OpenLicense),
        }
        self.ensure_visible();
    }

    /// 사건 처리 — 다시 그릴 일이 있으면 true(호스트 규칙 = 확장 상세 뷰와 같다).
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        // ★ 이 앱에서 Tab은 **문자 사건**(`'\t'`)으로 온다(app/input.rs) — 키 사건의 Tab과 같은 동작으로 받는다(사용자 11-28 "탭 동작 안 함").
        let tab_ev;
        let ev = if matches!(ev, InputEvent::Char { c: '\t', .. }) {
            tab_ev = InputEvent::Key {
                key: Key::Tab,
                shift: self.shift,
                primary: false,
            };
            &tab_ev
        } else {
            ev
        };
        // ★ 라이선스 안내가 떠 있는 동안 = 안내의 두 버튼만(키·휠·다른 클릭은 삼킨다 · Esc/Enter로 닫히지 않는다).
        if self.notice.is_some() {
            match *ev {
                InputEvent::MouseMove { x, y } => {
                    let p = Point { x, y };
                    self.hover = self
                        .buttons
                        .iter()
                        .find(|(_, r, on)| *on && r.contains(p))
                        .map(|(b, ..)| *b);
                }
                InputEvent::MouseDown { x, y, .. } => {
                    let p = Point { x, y };
                    self.pressed = self
                        .buttons
                        .iter()
                        .find(|(_, r, on)| *on && r.contains(p))
                        .map(|(b, ..)| *b);
                }
                InputEvent::MouseUp { x, y } => {
                    let p = Point { x, y };
                    if let Some(b) = self.pressed.take() {
                        if self
                            .buttons
                            .iter()
                            .any(|(bb, r, on)| *bb == b && *on && r.contains(p))
                        {
                            self.press(b);
                        }
                    }
                }
                _ => {}
            }
            return true;
        }
        let mut inv = Invalidations::default();
        if self.ddl.popup_open() {
            self.ddl.on_event(ev, &mut inv);
            self.after_ddl();
            return true;
        }
        // ★ 서버 일이 도는 동안 = 보기만(편집·버튼 사건은 삼킨다 — 답이 오는 순간 사라지거나 섞일 편집을 받지 않는다).
        if self.busy.is_some() && !self.busy_allows(ev) {
            return true;
        }
        // ── 셀 편집 중: Enter/Tab = 확정 · Esc = 취소 · 상자 밖 클릭 = 확정 뒤 그 클릭을 이어서 처리.
        if let Some(tg) = self.editing {
            // 타입 완성 목록이 열려 있으면: ↑↓ = 고르기 · Enter = 고른 것 넣기 · Esc = 목록만 닫기 · 줄 클릭 = 넣기.
            if !self.sugg.is_empty() {
                match *ev {
                    InputEvent::Key { key: Key::Down, .. } => {
                        let n = self.sugg.len();
                        self.sugg_sel = Some(self.sugg_sel.map_or(0, |i| (i + 1) % n));
                        return true;
                    }
                    InputEvent::Key { key: Key::Up, .. } => {
                        let n = self.sugg.len();
                        self.sugg_sel = Some(self.sugg_sel.map_or(n - 1, |i| (i + n - 1) % n));
                        return true;
                    }
                    InputEvent::Key {
                        key: Key::Enter, ..
                    } if self.sugg_sel.is_some() => {
                        self.accept_sugg(self.sugg_sel.unwrap_or(0));
                        return true;
                    }
                    InputEvent::Key {
                        key: Key::Escape, ..
                    } => {
                        self.sugg.clear();
                        self.sugg_sel = None;
                        return true;
                    }
                    InputEvent::MouseDown { x, y, .. } => {
                        let p = Point { x, y };
                        if let Some(i) = self.sugg_rects.iter().position(|r| r.contains(p)) {
                            self.accept_sugg(i);
                            return true;
                        }
                    }
                    InputEvent::MouseMove { x, y } => {
                        let p = Point { x, y };
                        if let Some(i) = self.sugg_rects.iter().position(|r| r.contains(p)) {
                            self.sugg_sel = Some(i);
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            match *ev {
                InputEvent::Key {
                    key: Key::Enter, ..
                } => {
                    self.commit_edit();
                    return true;
                }
                InputEvent::Key {
                    key: Key::Escape, ..
                } => {
                    self.cancel_edit();
                    return true;
                }
                InputEvent::Key {
                    key: Key::Tab,
                    shift,
                    ..
                } => {
                    self.commit_edit();
                    if let Target::Cell { row, col } = tg {
                        self.sel_row = row.min(self.rows().saturating_sub(1));
                        // 끝 칸에서 Tab = 다음 줄의 첫 칸 · 첫 칸에서 Shift+Tab = 앞 줄의 끝 칸(엑셀식 · 줄이 없으면 그 자리).
                        let last = self.specs().len().saturating_sub(1);
                        if !shift && col == last && self.sel_row + 1 < self.rows() {
                            self.sel_row += 1;
                            self.sel_col = 0;
                        } else if shift && col == 0 && self.sel_row > 0 {
                            self.sel_row -= 1;
                            self.sel_col = last;
                        } else {
                            self.step_col(col, !shift);
                        }
                        // 글로 편집하지 않는 칸(체크 칸 · 제약 종류 칸)은 건너뛴다 — Tab으로 글 칸에서 글 칸으로 이어 적는다.
                        let skip = self.specs().get(self.sel_col).is_some_and(|c| c.check)
                            || (self.section == Section::Keys && self.sel_col == 1);
                        if skip {
                            let c = self.sel_col;
                            self.step_col(c, !shift);
                        }
                        self.ensure_visible();
                        self.begin_edit(
                            Target::Cell {
                                row: self.sel_row,
                                col: self.sel_col,
                            },
                            None,
                        );
                    }
                    return true;
                }
                InputEvent::MouseDown { x, y, .. } | InputEvent::DoubleClick { x, y, .. }
                    if !self.target_rect(tg).contains(Point { x, y }) =>
                {
                    self.commit_edit();
                }
                InputEvent::RightDown { .. } => {
                    self.commit_edit();
                }
                InputEvent::Wheel { .. } => {
                    self.commit_edit();
                }
                _ => {
                    self.cell.on_event(ev, &mut inv);
                    // 글이 바뀌었으면 완성 목록을 다시 거른다(키·문자 입력 뒤).
                    if matches!(ev, InputEvent::Char { .. } | InputEvent::Key { .. }) {
                        self.refresh_sugg(false);
                    }
                    return true;
                }
            }
        }
        match *ev {
            InputEvent::MouseMove { x, y } => {
                let p = Point { x, y };
                self.mouse = p;
                let h = self
                    .buttons
                    .iter()
                    .find(|(_, r, on)| *on && r.contains(p))
                    .map(|(b, ..)| *b);
                let changed = h != self.hover;
                self.hover = h;
                self.ddl.on_event(ev, &mut inv);
                changed || !inv.is_empty()
            }
            InputEvent::MouseDown { x, y, .. } => {
                let p = Point { x, y };
                self.pressed = self
                    .buttons
                    .iter()
                    .find(|(_, r, on)| *on && r.contains(p))
                    .map(|(b, ..)| *b);
                if self.pressed.is_some() {
                    return true;
                }
                if self.name_rect.contains(p) {
                    self.begin_edit(Target::TableName, None);
                } else if self.comment_rect.contains(p) {
                    self.begin_edit(Target::TableComment, None);
                } else if let Some((row, col)) = self.cell_at(p) {
                    let again = self.sel_row == row && self.sel_col == col;
                    self.sel_row = row;
                    self.sel_col = col;
                    self.ddl.set_focused(false);
                    let check = self.specs().get(col).is_some_and(|s| s.check);
                    if check || (self.section == Section::Keys && col == 1) {
                        self.toggle(row, col);
                    } else if again {
                        // 이미 선택된 칸을 다시 누르면 편집(DataGrip · 엑셀식 두 번째 클릭).
                        self.begin_edit(Target::Cell { row, col }, None);
                    }
                } else if self.ddl_rect.contains(p) {
                    self.ddl.set_focused(true);
                    self.ddl.on_event(ev, &mut inv);
                }
                true
            }
            InputEvent::DoubleClick { x, y, .. } => {
                let p = Point { x, y };
                if let Some((row, col)) = self.cell_at(p) {
                    self.sel_row = row;
                    self.sel_col = col;
                    if self.section == Section::History {
                        self.actions.push(TbAction::OpenHistory(row));
                    } else {
                        self.begin_edit(Target::Cell { row, col }, None);
                    }
                } else if self.ddl_rect.contains(p) {
                    self.ddl.on_event(ev, &mut inv);
                }
                true
            }
            InputEvent::MouseUp { x, y } => {
                if let Some(b) = self.pressed.take() {
                    let p = Point { x, y };
                    if self
                        .buttons
                        .iter()
                        .any(|(bb, r, on)| *bb == b && *on && r.contains(p))
                    {
                        self.press(b);
                    }
                    return true;
                }
                self.ddl.on_event(ev, &mut inv);
                self.after_ddl();
                true
            }
            InputEvent::RightDown { x, y } => {
                if self.ddl_rect.contains(Point { x, y }) {
                    self.ddl.set_focused(true);
                    self.ddl.on_event(ev, &mut inv);
                }
                true
            }
            InputEvent::Wheel { delta } => {
                if self.ddl_rect.contains(self.mouse) {
                    self.ddl.on_event(ev, &mut inv);
                } else {
                    let max_top = self.rows().saturating_sub(self.visible_rows());
                    let step = 3usize;
                    self.top = if delta > 0 {
                        self.top.saturating_sub(step)
                    } else {
                        (self.top + step).min(max_top)
                    };
                }
                true
            }
            InputEvent::HWheel { .. } => {
                self.ddl.on_event(ev, &mut inv);
                true
            }
            InputEvent::Key { .. } | InputEvent::SelectAll if self.ddl_focused() => {
                self.ddl.on_event(ev, &mut inv);
                self.after_ddl();
                true
            }
            InputEvent::Key { key, shift, .. } => {
                let rows = self.rows();
                match key {
                    Key::Up => self.sel_row = self.sel_row.saturating_sub(1),
                    Key::Down => self.sel_row = (self.sel_row + 1).min(rows.saturating_sub(1)),
                    Key::PageUp => self.sel_row = self.sel_row.saturating_sub(self.visible_rows()),
                    Key::PageDown => {
                        self.sel_row =
                            (self.sel_row + self.visible_rows()).min(rows.saturating_sub(1));
                    }
                    Key::Home => self.sel_row = 0,
                    Key::End => self.sel_row = rows.saturating_sub(1),
                    Key::Left => self.step_col(self.sel_col, false),
                    Key::Right => self.step_col(self.sel_col, true),
                    Key::Tab => self.step_col(self.sel_col, !shift),
                    Key::Enter if self.section == Section::History => {
                        if self.sel_row < self.history.len() {
                            self.actions.push(TbAction::OpenHistory(self.sel_row));
                        }
                    }
                    Key::Enter => self.begin_edit(
                        Target::Cell {
                            row: self.sel_row,
                            col: self.sel_col,
                        },
                        None,
                    ),
                    Key::Space => {
                        self.toggle(self.sel_row, self.sel_col);
                    }
                    Key::Delete => {
                        self.remove_row(self.sel_row);
                    }
                    _ => return false,
                }
                self.ensure_visible();
                true
            }
            InputEvent::Undo => {
                self.undo();
                true
            }
            InputEvent::Redo => {
                self.redo();
                true
            }
            // 글자를 치면 그 글자로 편집 시작(엑셀식).
            InputEvent::Char { c, .. } if !c.is_control() && !self.ddl_focused() => {
                self.begin_edit(
                    Target::Cell {
                        row: self.sel_row,
                        col: self.sel_col,
                    },
                    Some(c),
                );
                true
            }
            _ => false,
        }
    }

    fn ddl_focused(&self) -> bool {
        self.ddl.is_focused()
    }

    fn step_col(&mut self, from: usize, forward: bool) {
        let n = self.specs().len();
        self.sel_col = if forward {
            (from + 1).min(n - 1)
        } else {
            from.saturating_sub(1)
        };
    }

    /// DDL 상자의 우클릭 메뉴 — 읽기 전용이라 복사만(선택 없으면 전체).
    fn after_ddl(&mut self) {
        if let Some(a) = self.ddl.take_edit_ctx() {
            if matches!(a, nexa_ctl::EditCtxAction::Copy) {
                let text = self.ddl.copy_selection().unwrap_or_else(|| self.ddl.text());
                let _ = crate::clipboard::write_text(&text);
            }
        }
    }

    // ───────────────────────────── 그리기

    #[allow(clippy::too_many_lines)]
    pub(crate) fn paint(&mut self, dc: &mut dyn DrawCtx, th: &Theme) {
        assert!(
            !self.test_panic,
            "tbledit.test_panic (injected by a startup command)"
        );
        let b = self.bounds;
        if b.w <= 0 || b.h <= 0 {
            return;
        }
        dc.fill_rect(b, th.field_bg);
        dc.select_font(FontSlot::Base, false);
        let lh = dc.text_height();
        let pad = self.s(12.0);
        let x0 = b.x + pad;
        let w = (b.w - pad * 2).max(self.s(120.0));
        let field_h = lh + self.s(8.0);
        let mut y = b.y + pad;
        self.buttons.clear();
        if !self.loaded {
            dc.text(x0, y, b, t(Msg::TbeLoading), th.text_dim);
            self.grid_rect = Rect::default();
            self.ddl_rect = Rect::default();
            return;
        }
        // ★ 라이선스 안내(D-328): 편집기 대신 안내 판 + [확인(남은 초)] [라이선스…].
        if self.notice.is_some() {
            self.grid_rect = Rect::default();
            self.ddl_rect = Rect::default();
            self.name_rect = Rect::default();
            self.comment_rect = Rect::default();
            dc.select_font(FontSlot::Base, true);
            dc.text(x0, y, b, t(Msg::TbeLicTitle), th.text);
            dc.select_font(FontSlot::Base, false);
            y += lh + self.s(10.0);
            dc.text(x0, y, b, t(Msg::TbeLicBody), th.text);
            y += lh + self.s(4.0);
            dc.text(x0, y, b, t(Msg::TbeLicBody2), th.text_dim);
            y += lh + self.s(16.0);
            let left = self.notice_left().unwrap_or(0);
            let ok = if left == 0 {
                t(Msg::TbeLicOk).to_string()
            } else {
                tf(Msg::TbeLicOkIn, &[&left.to_string()])
            };
            let btn_h = lh + self.s(12.0);
            let bw = dc.text_width(&ok) + self.s(36.0);
            self.button(
                dc,
                th,
                Btn::NoticeOk,
                Rect::new(x0, y, bw, btn_h),
                &ok,
                left == 0,
                false,
                true,
            );
            let lic = t(Msg::TbeLicBtn);
            let lw = dc.text_width(lic) + self.s(28.0);
            self.button(
                dc,
                th,
                Btn::NoticeLicense,
                Rect::new(x0 + bw + self.s(8.0), y, lw, btn_h),
                lic,
                true,
                false,
                false,
            );
            return;
        }
        // ── 머리: 테이블 이름 · 코멘트(누르면 편집).
        let lab = t(Msg::TbeTableName);
        let lab_w = dc.text_width(lab) + self.s(8.0);
        text_mid(dc, x0, y, field_h, b, lab, th.text_dim);
        let name_w = (w * 30 / 100).max(self.s(120.0));
        self.name_rect = Rect::new(x0 + lab_w, y, name_w, field_h);
        let lab2 = t(Msg::TbeColComment);
        let lab2_x = self.name_rect.right() + self.s(16.0);
        let lab2_w = dc.text_width(lab2) + self.s(8.0);
        text_mid(dc, lab2_x, y, field_h, b, lab2, th.text_dim);
        self.comment_rect = Rect::new(
            lab2_x + lab2_w,
            y,
            (x0 + w - lab2_x - lab2_w).max(self.s(60.0)),
            field_h,
        );
        let schema_name = if self.orig.schema.is_empty() {
            self.edit.name.clone()
        } else {
            format!("{}.{}", self.orig.schema, self.edit.name)
        };
        for (r, text, tg) in [
            (self.name_rect, schema_name, Target::TableName),
            (
                self.comment_rect,
                self.edit.comment.clone(),
                Target::TableComment,
            ),
        ] {
            dc.fill_round_rect(r, self.s(3.0), th.panel_bg_alt);
            dc.stroke_round_rect(r, self.s(3.0), th.border, 1.0);
            if self.editing != Some(tg) {
                text_mid(dc, r.x + self.s(CELL_PAD), r.y, r.h, r, &text, th.text);
            }
        }
        y += field_h + self.s(10.0);
        // ── 섹션 탭 · 행 버튼 · 오른쪽 동작 버튼.
        let btn_h = lh + self.s(10.0);
        let mut bx = x0;
        let busy = self.busy.is_some();
        let ro = self.read_only.is_some() || busy;
        let mut left: Vec<(Btn, String, bool, bool)> = self
            .sections()
            .into_iter()
            .map(|s| {
                let n = match s {
                    Section::Columns => self.edit.columns.len(),
                    Section::Keys => self.edit.keys.len(),
                    Section::Indexes => self.edit.indexes.len(),
                    Section::Options => self.opt_specs().len(),
                    Section::Partitions => self.edit.partitions.len(),
                    Section::History => self.history.len(),
                };
                (
                    Btn::Sec(s),
                    format!("{} ({n})", t(self.sec_label(s))),
                    true,
                    self.section == s,
                )
            })
            .collect();
        let has_row = self.sel_row < self.rows();
        let cols_sec = self.section == Section::Columns;
        // 기록 섹션은 읽기 전용(행 추가·삭제 없음).
        let ro = ro || matches!(self.section, Section::History | Section::Options);
        left.push((Btn::Add, t(Msg::TbeBtnAdd).to_string(), !ro, false));
        left.push((
            Btn::Remove,
            t(Msg::TbeBtnRemove).to_string(),
            !ro && has_row,
            false,
        ));
        left.push((
            Btn::Up,
            t(Msg::TbeBtnUp).to_string(),
            !ro && cols_sec && has_row && self.sel_row > 0,
            false,
        ));
        left.push((
            Btn::Down,
            t(Msg::TbeBtnDown).to_string(),
            !ro && cols_sec && self.sel_row + 1 < self.rows(),
            false,
        ));
        // 컬럼 섹션: 고른 컬럼으로 새 인덱스(이름 있는 컬럼일 때).
        if cols_sec {
            let named = self
                .edit
                .columns
                .get(self.sel_row)
                .is_some_and(|c| !c.name.is_empty());
            left.push((
                Btn::NewIndex,
                t(Msg::TbeBtnNewIndex).to_string(),
                !ro && named,
                false,
            ));
        }
        for (i, (btn, label, on, active)) in left.into_iter().enumerate() {
            if i == 3 {
                bx += self.s(14.0);
            }
            let bw = dc.text_width(&label) + self.s(20.0);
            self.button(
                dc,
                th,
                btn,
                Rect::new(bx, y, bw, btn_h),
                &label,
                on,
                active,
                false,
            );
            bx += bw + self.s(6.0);
        }
        let right: [(Btn, String, bool, bool); 3] = [
            (
                Btn::Apply,
                t(Msg::TbeBtnApply).to_string(),
                self.can_apply(),
                true,
            ),
            (
                Btn::Revert,
                t(Msg::TbeBtnRevert).to_string(),
                !ro && self.is_dirty(),
                false,
            ),
            (
                Btn::Refresh,
                t(Msg::TbeBtnRefresh).to_string(),
                !self.is_new && (!busy || self.busy_refresh),
                false,
            ),
        ];
        let mut right = right.to_vec();
        if self.kind == nsql_ddl::EditKind::View {
            right.push((
                Btn::OpenSource,
                t(Tbe2Msg::BtnOpenSource.msg()).to_string(),
                self.loaded && !busy,
                false,
            ));
        }
        let mut rx = x0 + w;
        for (btn, label, on, primary) in right {
            let bw = dc.text_width(&label) + self.s(24.0);
            rx -= bw;
            self.button(
                dc,
                th,
                btn,
                Rect::new(rx, y, bw, btn_h),
                &label,
                on,
                false,
                primary,
            );
            rx -= self.s(6.0);
        }
        let status = if self.plan.stmts.is_empty() {
            t(Msg::TbeNoChanges).to_string()
        } else {
            tf(Msg::TbeChanges, &[&self.plan.stmts.len().to_string()])
        };
        // 잠긴 동안에는 변경 수 대신 진행 문구("적용 중 2/5…")를 또렷한 색으로.
        let (status, status_color) = match &self.busy {
            Some(text) => (text.clone(), th.accent),
            None => (status, th.text_dim),
        };
        let sw = dc.text_width(&status);
        if rx - sw - self.s(8.0) > bx {
            text_mid(
                dc,
                rx - sw - self.s(8.0),
                y,
                btn_h,
                b,
                &status,
                status_color,
            );
        }
        y += btn_h + self.s(8.0);
        // ── 아래 영역 높이: 경고 줄 + DDL 미리보기(전체의 1/3 · 최소 4줄).
        let mut notes: Vec<(String, bool)> = Vec::new();
        if let Some(r) = &self.read_only {
            notes.push((r.clone(), true));
        }
        for bl in &self.plan.blocked {
            let m = match bl.reason {
                Reason::NeedsRebuild => Msg::TbeBlockedRebuild,
                Reason::NotSupported => Msg::TbeBlockedUnsupported,
            };
            notes.push((tf(m, &[&bl.what]), true));
        }
        if let Some(why) = self.rebuild_refused {
            notes.push((Self::rebuild_refusal_text(why), true));
        }
        if self.rebuild.is_some() {
            let m = if self.kind == nsql_ddl::EditKind::View {
                Tbe2Msg::RebuildViewNote
            } else {
                Tbe2Msg::NoteRebuild
            };
            notes.push((t(m.msg()).to_string(), true));
        }
        // 잠긴 제약 줄을 고르고 있으면 까닭을 알린다(편집이 먹지 않는 이유 — 11-28 협업 소견).
        if self.section == Section::Keys && self.key_fixed(self.sel_row) {
            // 사유를 알면 속성별로("지연 검사 · 비활성") · 모르면 일반 안내.
            let why: Vec<&str> = self
                .key_reason(self.sel_row)
                .chars()
                .filter_map(|c| {
                    Some(t(match c {
                        'F' => Msg::TbeLockDeferrable,
                        'D' => Msg::TbeLockDisabled,
                        'V' => Msg::TbeLockNotValidated,
                        'M' => Msg::TbeLockMatchFull,
                        'T' => Msg::TbeLockNotTrusted,
                        'R' => Msg::TbeLockNotForRepl,
                        'E' => Msg::TbeLockNotEnforced,
                        'U' => Msg::TbeLockUnread,
                        _ => return None,
                    }))
                })
                .collect();
            let text = if why.is_empty() {
                t(Msg::TbeKeyLocked).to_string()
            } else {
                tf(Msg::TbeKeyLockedWhy, &[&why.join(" · ")])
            };
            notes.insert(0, (text, false));
        }
        // 일부 칸이 잠긴 컬럼 줄(자동 증가 · 생성 컬럼 · MySQL 속성)도 까닭을 알린다.
        if self.section == Section::Columns {
            let why = self.col_lock(self.sel_row);
            if !why.is_empty() {
                let words: Vec<&str> = why
                    .chars()
                    .filter_map(|c| {
                        Some(t(match c {
                            'I' => Msg::TbeColIdentity,
                            'G' => Msg::TbeColGenerated,
                            'M' => Msg::TbeColMysqlAttr,
                            _ => return None,
                        }))
                    })
                    .collect();
                notes.insert(0, (tf(Msg::TbeColLockedWhy, &[&words.join(" · ")]), false));
            }
        }
        // 잠긴 인덱스 줄도 같은 방식으로 까닭을 알린다.
        if self.section == Section::Indexes {
            if let Some(why) = self.index_lock(self.sel_row) {
                let words: Vec<&str> = why
                    .chars()
                    .filter_map(|c| {
                        Some(t(match c {
                            'X' => Msg::TbeIxExpr,
                            'I' => Msg::TbeIxInclude,
                            'W' => Msg::TbeIxFilter,
                            'K' => Msg::TbeIxKind,
                            'P' => Msg::TbeIxPrefix,
                            'N' => Msg::TbeIxNulls,
                            'O' => Msg::TbeIxOpclass,
                            'C' => Msg::TbeIxCollation,
                            'A' => Msg::TbeIxOther,
                            'U' => Msg::TbeIxUnread,
                            _ => return None,
                        }))
                    })
                    .collect();
                notes.insert(
                    0,
                    (tf(Msg::TbeIndexLockedWhy, &[&words.join(" · ")]), false),
                );
            }
        }
        notes.truncate(4);
        let notes_h = notes.len() as i32 * (lh + self.s(2.0));
        let ddl_h = ((b.bottom() - y) / 3).max(lh * 4);
        let ddl_label_h = lh + self.s(6.0);
        let grid_h = (b.bottom() - y - notes_h - ddl_h - ddl_label_h - pad).max(lh * 3);
        // ── 그리드.
        self.row_h = lh + self.s(8.0);
        self.grid_rect = Rect::new(x0, y, w, grid_h);
        let g = self.grid_rect;
        dc.stroke_round_rect(g, 0, th.border, 1.0);
        let specs = self.specs();
        let mark_w = self.s(18.0);
        let total: i32 = specs.iter().map(|c| c.weight).sum();
        self.col_x.clear();
        let mut cx = g.x + mark_w;
        for (i, c) in specs.iter().enumerate() {
            let cw = if i + 1 == specs.len() {
                g.x + g.w - cx
            } else {
                (g.w - mark_w) * c.weight / total.max(1)
            };
            self.col_x.push((cx, cw));
            cx += cw;
        }
        let head = Rect::new(g.x, g.y, g.w, self.row_h);
        dc.fill_rect(head, th.panel_bg_alt);
        for (c, &(x, cw)) in specs.iter().zip(&self.col_x) {
            let cell = Rect::new(x, g.y, cw, self.row_h);
            text_mid(
                dc,
                x + self.s(6.0),
                g.y,
                self.row_h,
                cell,
                t(c.title),
                th.text_dim,
            );
        }
        let vis = self.visible_rows();
        self.top = self.top.min(self.rows().saturating_sub(1));
        for vi in 0..vis {
            let row = self.top + vi;
            if row >= self.rows() {
                break;
            }
            let ry = g.y + self.row_h * (1 + vi as i32);
            let rr = Rect::new(g.x + 1, ry, g.w - 2, self.row_h);
            if row == self.sel_row {
                dc.fill_rect(
                    rr,
                    if self.focused {
                        th.sel_bg
                    } else {
                        th.sel_bg_inactive
                    },
                );
            }
            let mark = self.row_mark(row);
            if !mark.is_empty() {
                text_mid(
                    dc,
                    g.x + self.s(5.0),
                    ry,
                    self.row_h,
                    rr,
                    mark,
                    if mark == "+" { th.ok } else { th.warn },
                );
            }
            for (ci, (c, &(x, cw))) in specs.iter().zip(&self.col_x).enumerate() {
                let cell = Rect::new(x, ry, cw, self.row_h);
                if self.editing == Some(Target::Cell { row, col: ci }) {
                    continue;
                }
                if c.check {
                    let sz = self.s(13.0);
                    let cb = Rect::new(x + self.s(8.0), ry + (self.row_h - sz) / 2, sz, sz);
                    dc.stroke_round_rect(cb, self.s(2.0), th.border, 1.0);
                    if self.cell_checked(row, ci) {
                        let inner = Rect::new(
                            cb.x + self.s(3.0),
                            cb.y + self.s(3.0),
                            sz - self.s(6.0),
                            sz - self.s(6.0),
                        );
                        dc.fill_round_rect(inner, self.s(1.0), th.accent);
                    }
                } else {
                    let text = self.cell_text(row, ci);
                    let fg = if self.cell_editable(row, ci) {
                        th.text
                    } else {
                        th.text_dim
                    };
                    text_mid(dc, x + self.s(CELL_PAD), ry, self.row_h, cell, &text, fg);
                }
                if row == self.sel_row && ci == self.sel_col && self.focused {
                    dc.stroke_round_rect(cell, 0, th.accent, 1.0);
                }
            }
        }
        y += grid_h + self.s(4.0);
        // ── 경고 줄.
        for (line, warn) in &notes {
            dc.text(x0, y, b, line, if *warn { th.warn } else { th.text_dim });
            y += lh + self.s(2.0);
        }
        // ── DDL 미리보기.
        dc.text(x0, y + self.s(2.0), b, t(Msg::TbeDdlPreview), th.text_dim);
        y += ddl_label_h;
        self.ddl_rect = Rect::new(x0, y, w, (b.bottom() - y - self.s(6.0)).max(lh));
        dc.stroke_round_rect(self.ddl_rect, 0, th.border, 1.0);
        let mut inv = Invalidations::default();
        self.ddl.set_bounds(self.ddl_rect, &mut inv);
        self.ddl.paint(dc, th);
        // ── 셀 편집 상자(맨 위).
        if let Some(tg) = self.editing {
            let r = self.target_rect(tg);
            dc.fill_rect(r, th.field_bg);
            self.cell.set_bounds(r, &mut inv);
            self.cell.paint(dc, th);
            dc.stroke_round_rect(r, 0, th.accent, 1.0);
        }
        // ── 타입 완성 목록의 자리(그리기는 팝업 층 `paint_popup`): 칸 아래 · 모자라면 위 · 뷰 영역 밖으로 나가지 않는다.
        self.sugg_rects.clear();
        if let (false, Some(tg)) = (self.sugg.is_empty(), self.editing) {
            let cell = self.target_rect(tg);
            let line_h = lh + self.s(6.0);
            let n = self.sugg.len().min(SUGG_MAX) as i32;
            let mut w0 = cell.w.max(self.s(180.0));
            for name in &self.sugg {
                w0 = w0.max(dc.text_width(name) + self.s(20.0));
            }
            let w0 = w0.min(b.w - pad);
            let x = cell
                .x
                .min(b.right() - w0 - self.s(4.0))
                .max(b.x + self.s(4.0));
            let below = cell.bottom() + n * line_h <= b.bottom() - self.s(4.0);
            let y0 = if below {
                cell.bottom()
            } else {
                (cell.y - n * line_h).max(b.y)
            };
            for i in 0..n {
                self.sugg_rects
                    .push(Rect::new(x, y0 + i * line_h, w0, line_h));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn button(
        &mut self,
        dc: &mut dyn DrawCtx,
        th: &Theme,
        btn: Btn,
        r: Rect,
        label: &str,
        on: bool,
        active: bool,
        primary: bool,
    ) {
        let hot = on && self.hover == Some(btn);
        let down = on && self.pressed == Some(btn);
        let st = nexa_ctl::tokens::State::of(false, hot, down, true);
        let ty = dc.text_center_y(r.y, r.h) + if down { self.s(1.0) } else { 0 };
        let tx = r.x + (r.w - dc.text_width(label)) / 2;
        if primary && on {
            dc.fill_round_rect(r, self.s(4.0), th.accent);
            dc.state_layer(r, th.text, st);
            dc.text(tx, ty, r, label, nexa_ctl::Color(0x00FF_FFFF));
        } else {
            dc.fill_round_rect(
                r,
                self.s(4.0),
                if active {
                    th.sel_bg_inactive
                } else {
                    th.panel_bg_alt
                },
            );
            if on {
                dc.state_layer(r, th.text, st);
            }
            dc.stroke_round_rect(
                r,
                self.s(4.0),
                if active || hot { th.accent } else { th.border },
                1.0,
            );
            dc.text(tx, ty, r, label, if on { th.text } else { th.text_dim });
        }
        self.buttons.push((btn, r, on));
        // 잠긴 동안 그리드를 흐리게(읽을 수는 있다).
        if self.busy.is_some() {
            dc.fill_rect_alpha(self.grid_rect, th.field_bg, 0.5);
        }
    }

    pub(crate) fn paint_popup(&self, dc: &mut dyn DrawCtx, th: &Theme) {
        if self.ddl.popup_open() {
            self.ddl.paint_popup(dc, th);
        }
        if let (Some(first), Some(last)) = (self.sugg_rects.first(), self.sugg_rects.last()) {
            dc.select_font(FontSlot::Base, false);
            let frame = Rect::new(first.x, first.y, first.w, last.bottom() - first.y);
            dc.fill_rect(frame, th.panel_bg);
            dc.stroke_round_rect(frame, 0, th.border, 1.0);
            for (i, (r, name)) in self.sugg_rects.iter().zip(&self.sugg).enumerate() {
                if self.sugg_sel == Some(i) {
                    dc.fill_rect(Rect::new(r.x + 1, r.y, r.w - 2, r.h), th.sel_bg);
                }
                text_mid(dc, r.x + self.s(8.0), r.y, r.h, *r, name, th.text);
            }
        }
    }

    /// 판정용 덤프(기동 명령 `tbledit.dump:` · 시험): 섹션 · 행 · 문장 · 막힌 변경.
    pub(crate) fn dump(&self) -> String {
        let mut s = format!(
            "table={}.{} new={} loaded={} dirty={} can_apply={} section={} rows={}{}\n",
            self.orig.schema,
            self.edit.name,
            self.is_new,
            self.loaded,
            self.is_dirty(),
            self.can_apply(),
            self.section.id(),
            self.rows(),
            if self.notice.is_some() {
                " notice=on"
            } else if self.busy.is_some() {
                " busy=on"
            } else {
                ""
            }
        );
        for r in 0..self.rows() {
            let cells: Vec<String> = (0..self.specs().len())
                .map(|c| {
                    if self.specs()[c].check {
                        if self.cell_checked(r, c) { "Y" } else { "N" }.to_string()
                    } else {
                        self.cell_text(r, c)
                    }
                })
                .collect();
            s.push_str(&format!(
                "row|{}|{}|{}\n",
                r,
                self.row_mark(r),
                cells.join("|")
            ));
            if self.section == Section::Columns && !self.col_lock(r).is_empty() {
                s.push_str(&format!("clocked|{r}|{}\n", self.col_lock(r)));
            }
            if self.section == Section::Indexes {
                if let Some(why) = self.index_lock(r) {
                    s.push_str(&format!("ilocked|{r}|{why}\n"));
                }
            }
            if self.section == Section::Keys && self.key_fixed(r) {
                // `locked|<행>` · 사유 글자를 알면 `locked|<행>|<글자>`.
                let why = self.key_reason(r);
                if why.is_empty() {
                    s.push_str(&format!("locked|{r}\n"));
                } else {
                    s.push_str(&format!("locked|{r}|{why}\n"));
                }
            }
        }
        if !self.undo.is_empty() || !self.redo.is_empty() {
            s.push_str(&format!("hist|{}|{}\n", self.undo.len(), self.redo.len()));
        }
        if !self.sugg.is_empty() {
            s.push_str(&format!(
                "sugg|{}|{}\n",
                self.sugg.len(),
                self.sugg.join("|")
            ));
        }
        for st in &self.plan.stmts {
            s.push_str(&format!(
                "stmt|{:?}|{}\n",
                st.risk,
                st.sql.replace('\n', " ")
            ));
        }
        for bl in &self.plan.blocked {
            s.push_str(&format!("blocked|{:?}|{}\n", bl.reason, bl.what));
        }
        if self.rebuild.is_some() {
            s.push_str("rebuild|on\n");
        }
        if let Some(why) = self.rebuild_refused {
            s.push_str(&format!("rebuild|refused|{why:?}\n"));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SQLite 재생성(132 §8): 설정이 꺼져 있으면 종전처럼 막힘 · 켜면 문장 목록이 재생성으로 바뀌고 막힘이 걷힌다 ·
    /// 원본에 모델이 못 담는 기능이 있으면 거절(막힘 유지 + 사유) · 변경을 되돌리면 재생성도 사라진다.
    #[test]
    fn sqlite_rebuild_replaces_blocked_plan() {
        let table = |sql: &str| {
            let mut v = TableEditView::new(Dialect::Sqlite, "main", "t", false);
            v.set_rebuild_src(Some(nsql_ddl::rebuild::RebuildSource {
                create_sql: sql.into(),
                ..Default::default()
            }));
            v.load(Table {
                schema: "main".into(),
                name: "t".into(),
                columns: vec![
                    Column {
                        name: "id".into(),
                        data_type: "INTEGER".into(),
                        nullable: true,
                        ..Column::default()
                    },
                    Column {
                        name: "a".into(),
                        data_type: "TEXT".into(),
                        nullable: true,
                        ..Column::default()
                    },
                ],
                ..Table::default()
            });
            v
        };
        let mut v = table("CREATE TABLE t (id INTEGER, a TEXT)");
        assert!(v.set_cell(1, 1, "INTEGER"));
        assert!(v.rebuild().is_none());
        assert!(v
            .plan()
            .blocked
            .iter()
            .any(|b| b.reason == Reason::NeedsRebuild));
        assert!(!v.can_apply());
        v.set_rebuild_on(true);
        assert!(v.rebuild().is_some());
        assert!(v.plan().blocked.is_empty());
        assert!(v.plan().stmts[0]
            .sql
            .starts_with("CREATE TABLE t__nsql_new ("));
        assert_eq!(v.plan().risk(), nsql_ddl::Risk::Warn);
        assert!(v.can_apply());
        assert!(v.dump().contains("rebuild|on"));
        // 되돌리면 재생성도 없다.
        assert!(v.set_cell(1, 1, "TEXT"));
        assert!(v.rebuild().is_none() && v.plan().stmts.is_empty());
        // 모델이 못 담는 기능 = 거절.
        let mut v = table("CREATE TABLE t (id INTEGER, a TEXT COLLATE NOCASE)");
        v.set_rebuild_on(true);
        assert!(v.set_cell(1, 1, "INTEGER"));
        assert!(v.rebuild().is_none());
        assert!(v
            .plan()
            .blocked
            .iter()
            .any(|b| b.reason == Reason::NeedsRebuild));
        assert!(v.dump().contains("rebuild|refused|Feature(\"COLLATE\")"));
    }

    fn sample() -> TableEditView {
        let mut v = TableEditView::new(Dialect::Oracle, "APP", "ITEM", false);
        v.load(Table {
            schema: "APP".into(),
            name: "ITEM".into(),
            comment: String::new(),
            columns: vec![
                Column {
                    name: "ID".into(),
                    data_type: "NUMBER(10)".into(),
                    nullable: false,
                    ..Column::default()
                },
                Column {
                    name: "NAME".into(),
                    data_type: "VARCHAR2(50)".into(),
                    nullable: true,
                    ..Column::default()
                },
            ],
            keys: vec![nsql_ddl::Key {
                name: "ITEM_FK".into(),
                kind: KeyKind::Foreign,
                cols: vec!["NAME".into()],
                ref_table: "UNIT".into(),
                ..nsql_ddl::Key::default()
            }],
            indexes: vec![Index {
                name: "ITEM_IX1".into(),
                unique: false,
                cols: vec!["NAME".into()],
                origin: None,
                comment: String::new(),
                options: String::new(),
            }],
            options: Vec::new(),
            partitions: Vec::new(),
        });
        v
    }

    #[test]
    fn edits_build_statements_and_revert_clears() {
        let mut v = sample();
        assert!(!v.is_dirty());
        assert!(!v.can_apply());
        assert!(v.add_row());
        assert!(v.set_cell(2, 0, "flag"));
        assert!(v.set_cell(2, 1, "CHAR(1)"));
        assert!(v.toggle(2, 2));
        assert!(v.is_dirty());
        assert!(v.can_apply());
        // 새 이름은 방언 접힘(Oracle 대문자) · 새 행은 맨 끝 = 자리 경고 없음.
        assert_eq!(
            v.plan().stmts[0].sql,
            "ALTER TABLE APP.ITEM ADD (FLAG CHAR(1) NOT NULL)"
        );
        assert!(v.plan().blocked.is_empty());
        v.revert();
        assert!(!v.is_dirty());
        assert_eq!(v.edited().columns.len(), 2);
    }

    #[test]
    fn column_rename_follows_into_keys_and_indexes() {
        let mut v = sample();
        assert!(v.set_cell(1, 0, "title"));
        assert_eq!(v.edited().keys[0].cols, ["TITLE"]);
        assert_eq!(v.edited().indexes[0].cols, ["TITLE"]);
        let sqls: Vec<&str> = v.plan().stmts.iter().map(|s| s.sql.as_str()).collect();
        assert_eq!(sqls, ["ALTER TABLE APP.ITEM RENAME COLUMN NAME TO TITLE"]);
    }

    #[test]
    fn server_read_fk_is_name_only_but_new_key_is_free() {
        let mut v = sample();
        v.set_section(Section::Keys);
        assert!(v.cell_editable(0, 0));
        assert!(!v.cell_editable(0, 2));
        assert!(!v.cell_editable(0, 3));
        assert!(!v.toggle(0, 1));
        assert!(v.add_row());
        // 기본 키가 없으니 새 제약 = PRIMARY KEY · 종류 돌리기 = 이름 꼬리도 따라간다.
        assert_eq!(v.edited().keys[1].name, "ITEM_PK");
        assert!(v.toggle(1, 1));
        assert_eq!(v.edited().keys[1].kind, KeyKind::Unique);
        assert_eq!(v.edited().keys[1].name, "ITEM_UK");
        assert!(v.toggle(1, 1));
        assert!(v.set_cell(1, 2, "id"));
        assert!(v.set_cell(1, 3, "app.unit(id) on delete cascade"));
        let k = &v.edited().keys[1];
        assert_eq!(
            (k.ref_table.as_str(), k.on_delete.as_str()),
            ("APP.UNIT", "CASCADE")
        );
        assert_eq!(k.ref_cols, ["ID"]);
        assert_eq!(
            v.plan().stmts[0].sql,
            "ALTER TABLE APP.ITEM ADD CONSTRAINT ITEM_FK FOREIGN KEY (ID) REFERENCES APP.UNIT (ID) ON DELETE CASCADE"
        );
    }

    #[test]
    fn busy_blocks_edits_and_buttons_until_released() {
        let mut v = sample();
        // 읽어 들일 때 나온 동작(Changed)은 먼저 거둔다 — 아래는 잠긴 동안 새 동작이 없음을 본다.
        v.take_actions();
        assert!(v.set_busy(Some("Applying 1 of 2…".into()), false));
        assert!(!v.set_busy(Some("Applying 1 of 2…".into()), false));
        assert!(v.is_busy());
        assert!(!v.add_row());
        assert!(!v.set_cell(0, 0, "X"));
        assert!(!v.toggle(0, 2));
        assert!(!v.remove_row(0));
        assert!(!v.set_table_name("X"));
        assert!(!v.undo());
        assert!(!v.can_apply());
        // 글자·키·Undo 사건은 삼킨다(편집이 열리지 않는다) · 동작도 나오지 않는다.
        let before = v.dump();
        assert!(v.on_event(&InputEvent::Char { c: 'a', now_ms: 0 }));
        assert!(v.on_event(&InputEvent::Key {
            key: Key::Delete,
            shift: false,
            primary: false,
        }));
        assert!(v.on_event(&InputEvent::Undo));
        v.press(Btn::Apply);
        v.press(Btn::Refresh);
        assert!(v.take_actions().is_empty());
        assert_eq!(v.dump(), before);
        assert!(before
            .lines()
            .next()
            .is_some_and(|l| l.ends_with("busy=on")));
        // 읽기만 기다리는 잠금 = [새로 고침]은 받는다(답이 유실됐을 때의 출구) · 섹션 전환은 늘.
        v.set_busy(Some("Reading…".into()), true);
        v.press(Btn::Refresh);
        assert_eq!(v.take_actions(), vec![TbAction::Refresh]);
        v.press(Btn::Sec(Section::Keys));
        assert!(v.dump().contains("section=keys"));
        // 풀리면 다시 편집된다.
        assert!(v.set_busy(None, false));
        v.press(Btn::Sec(Section::Columns));
        assert!(v.set_cell(0, 0, "X"));
    }

    #[test]
    fn ime_composition_starts_a_replacing_edit_on_the_selected_cell() {
        let mut v = sample();
        v.sel_row = 0;
        v.sel_col = 0;
        assert!(v.editing.is_none());
        // 조합 시작 = 빈 글로 편집이 열린다(영문 글자를 친 것과 같은 바꿔 쓰기).
        assert!(v.ime_begin());
        assert!(v.editing.is_some());
        assert_eq!(v.textbox_mut().text(), "");
        let mut inv = Invalidations::default();
        for c in "한글".chars() {
            v.textbox_mut()
                .on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
        }
        v.commit_edit();
        assert_eq!(v.cell_text(0, 0), "한글");
        // 체크 칸 · 잠긴 동안에는 열리지 않는다.
        v.sel_col = 2;
        assert!(!v.ime_begin());
        v.sel_col = 0;
        v.set_busy(Some("x".into()), false);
        assert!(!v.ime_begin());
    }

    #[test]
    fn new_index_gets_a_template_name_that_follows_its_columns() {
        let mut v = sample();
        // 컬럼 섹션의 [인덱스 추가]: 고른 컬럼이 채워진 새 줄 + 틀 이름(Oracle = 대문자로 접힘) · 인덱스 섹션으로 옮겨 간다.
        v.sel_row = 0;
        assert!(v.new_index_from_column());
        assert!(v.dump().contains("section=indexes"));
        let row = v.rows() - 1;
        assert_eq!(v.cell_text(row, 0), "ITEM_ID_INDEX");
        assert_eq!(v.cell_text(row, 2), "ID");
        // 컬럼·유니크를 바꾸면 자동 이름이 따라 바뀐다.
        assert!(v.set_cell(row, 2, "id, name"));
        assert_eq!(v.cell_text(row, 0), "ITEM_ID_NAME_INDEX");
        assert!(v.toggle(row, 1));
        assert_eq!(v.cell_text(row, 0), "ITEM_ID_NAME_UINDEX");
        // 이름을 직접 고친 뒤에는 그대로 둔다 · 서버에서 읽은 인덱스(ITEM_IX1)도 건드리지 않는다.
        assert!(v.set_cell(row, 0, "MY_IX"));
        assert!(v.set_cell(row, 2, "id"));
        assert_eq!(v.cell_text(row, 0), "MY_IX");
        assert!(v.set_cell(0, 2, "id"));
        assert_eq!(v.cell_text(0, 0), "ITEM_IX1");
        // [추가]로 만든 빈 줄 = 컬럼 없는 틀 이름 · 같은 이름이 있으면 숫자 꼬리.
        assert!(v.add_row());
        let a = v.rows() - 1;
        assert_eq!(v.cell_text(a, 0), "ITEM_INDEX");
        assert!(v.add_row());
        assert_eq!(v.cell_text(v.rows() - 1, 0), "ITEM_INDEX2");
    }

    #[test]
    fn column_list_cell_completes_table_columns_per_token() {
        let mut v = sample();
        v.set_section(Section::Indexes);
        assert!(v.add_row());
        let row = v.rows() - 1;
        // 빈 칸을 열면 테이블 컬럼이 전부 뜬다 → 고르면 넣고 편집을 잇는다.
        v.edit_cell(row, 2);
        assert_eq!(v.sugg, vec!["ID".to_string(), "NAME".to_string()]);
        v.accept_sugg(1);
        assert!(v.editing.is_some());
        assert_eq!(v.textbox_mut().text(), "NAME");
        // 쉼표 뒤 낱말만 거른다 · 이미 적은 컬럼은 빠진다.
        let mut inv = Invalidations::default();
        for c in ", i".chars() {
            v.textbox_mut()
                .on_event(&InputEvent::Char { c, now_ms: 0 }, &mut inv);
        }
        v.refresh_sugg(false);
        assert_eq!(v.sugg, vec!["ID".to_string()]);
        v.accept_sugg(0);
        assert_eq!(v.textbox_mut().text(), "NAME, ID");
        v.commit_edit();
        assert_eq!(v.cell_text(row, 2), "NAME, ID");
        assert_eq!(v.cell_text(row, 0), "ITEM_NAME_ID_INDEX");
    }

    /// 12-01 콜레이션: `이름 COLLATE x [ASC|DESC]`(대소문자 무시) → 모델 꼴 · 콜레이션 이름은 접지 않는다.
    #[test]
    fn index_columns_accept_collation() {
        assert_eq!(
            split_index_cols(
                Dialect::Sqlite,
                "name collate NOCASE desc, id, code COLLATE \"C\" asc"
            ),
            vec![
                "name COLLATE NOCASE DESC".to_string(),
                "id".to_string(),
                "code COLLATE C".to_string()
            ]
        );
        // 이름만 COLLATE인 컬럼 · 꼬리가 모자란 글은 건드리지 않는다.
        assert_eq!(
            split_index_cols(Dialect::Sqlite, "collate, a collate"),
            vec!["collate".to_string(), "a collate".to_string()]
        );
        assert_eq!(
            split_index_cols(Dialect::Oracle, "name collate binary_ci"),
            vec!["NAME COLLATE binary_ci".to_string()]
        );
    }

    #[test]
    fn index_columns_keep_order_and_locked_indexes_allow_only_rename() {
        assert_eq!(
            split_index_cols(Dialect::Oracle, "id desc, name ASC,  code  "),
            vec![
                "ID DESC".to_string(),
                "NAME".to_string(),
                "CODE".to_string()
            ]
        );
        let mut v = sample();
        v.set_section(Section::Indexes);
        // 정렬 꼬리는 칸 글 ↔ 모델을 오간다 · 새 인덱스의 자동 이름에는 컬럼 이름만 든다.
        assert!(v.add_row());
        let row = v.rows() - 1;
        assert!(v.set_cell(row, 2, "id desc, name"));
        assert_eq!(v.cell_text(row, 2), "ID DESC, NAME");
        assert_eq!(v.cell_text(row, 0), "ITEM_ID_NAME_INDEX");
        assert!(
            v.plan()
                .stmts
                .iter()
                .any(|s| s.sql.ends_with("(ID DESC, NAME)")),
            "{:?}",
            v.plan().stmts
        );
        // 잠긴 인덱스(서버에서 읽은 ITEM_IX1 = 함수 기반): 컬럼·유니크는 못 고치고 이름만 · 삭제는 된다.
        v.set_index_lock(true, vec![("ITEM_IX1".to_string(), "X".to_string())]);
        assert!(v.dump().contains("ilocked|0|X\n"));
        assert!(!v.cell_editable(0, 2));
        assert!(v.cell_editable(0, 0));
        assert!(!v.toggle(0, 1));
        assert!(v.cell_editable(row, 2));
        // 속성을 읽지 못했으면 서버에서 읽은 인덱스는 전부 잠근다(새 인덱스는 그대로).
        v.set_index_lock(false, Vec::new());
        assert!(v.dump().contains("ilocked|0|U\n"));
        assert!(v.cell_editable(row, 2));
        assert!(v.remove_row(0));
    }

    /// T-525(12-04): 컬럼 이름을 바꾸면 인덱스의 `이름 DESC` 항목과 옵션 글(포함 컬럼 · 조건)도 따라가고, 이름만 바뀐 인덱스는
    /// 다시 만들지 않는다(문장 = 컬럼 이름 바꾸기 하나).
    #[test]
    fn column_rename_carries_index_order_and_options() {
        let mut v = TableEditView::new(Dialect::Postgres, "app", "item", false);
        let c = |n: &str| Column {
            name: n.into(),
            data_type: "integer".into(),
            nullable: true,
            ..Column::default()
        };
        v.load(Table {
            schema: "app".into(),
            name: "item".into(),
            columns: vec![c("id"), c("qty")],
            indexes: vec![nsql_ddl::Index {
                name: "item_ix".into(),
                cols: vec!["qty DESC".into()],
                options: "INCLUDE (qty) WHERE qty > 0".into(),
                ..nsql_ddl::Index::default()
            }],
            ..Table::default()
        });
        v.set_index_lock(true, Vec::new());
        v.set_section(Section::Columns);
        assert!(v.set_cell(1, 0, "amount"));
        let ix = &v.edited().indexes[0];
        assert_eq!(ix.cols, ["amount DESC"]);
        assert_eq!(ix.options, "INCLUDE (amount) WHERE amount > 0");
        let stmts = &v.plan().stmts;
        assert_eq!(stmts.len(), 1, "{stmts:?}");
        assert!(stmts[0].sql.contains("RENAME COLUMN"), "{stmts:?}");
    }

    #[test]
    fn identity_and_generated_columns_lock_only_the_cells_that_would_lose_them() {
        let mut v = sample();
        v.set_col_lock(vec![
            ("ID".to_string(), "I".to_string()),
            ("NAME".to_string(), "G".to_string()),
        ]);
        assert!(v.dump().contains("clocked|0|I\n"));
        // 자동 증가: 이름·타입·코멘트는 되고 NULL·기본값은 막는다.
        assert!(v.cell_editable(0, 0) && v.cell_editable(0, 1) && v.cell_editable(0, 4));
        assert!(!v.cell_editable(0, 3));
        assert!(!v.toggle(0, 2));
        // 생성 컬럼: 타입·NULL·기본값 막고 이름·코멘트만.
        assert!(!v.cell_editable(1, 1) && !v.cell_editable(1, 3));
        assert!(v.cell_editable(1, 0) && v.cell_editable(1, 4));
        // MySQL 속성: 이름만.
        v.set_col_lock(vec![("ID".to_string(), "IM".to_string())]);
        assert!(v.cell_editable(0, 0));
        assert!((1..=4).all(|c| !v.cell_editable(0, c)));
        // 새로 더한 컬럼과 사유 없는 컬럼은 그대로 · 잠긴 컬럼도 지울 수 있다.
        assert!(v.cell_editable(1, 1));
        assert!(v.add_row());
        let n = v.rows() - 1;
        assert!((0..=4).all(|c| c == 2 || v.cell_editable(n, c)));
        assert!(v.remove_row(0));
    }

    #[test]
    fn read_only_blocks_every_edit() {
        let mut v = sample();
        v.set_read_only(Some("prod".into()));
        assert!(!v.add_row());
        assert!(!v.set_cell(0, 0, "X"));
        assert!(!v.toggle(0, 2));
        assert!(!v.remove_row(0));
        assert!(!v.set_table_name("X"));
        assert!(!v.can_apply());
    }

    #[test]
    fn new_table_needs_name_and_typed_columns() {
        let mut v = TableEditView::new(Dialect::Postgres, "public", "", true);
        assert!(!v.can_apply());
        assert!(v.set_table_name("Orders"));
        assert!(v.add_row());
        assert!(v.set_cell(0, 0, "Id"));
        assert!(!v.can_apply()); // 타입 없음
        assert!(v.set_cell(0, 1, "integer"));
        assert!(v.can_apply());
        assert_eq!(
            v.plan().stmts[0].sql,
            "CREATE TABLE public.orders (\n    id integer\n)"
        );
    }

    #[test]
    fn type_suggestions_filter_by_prefix() {
        let all = type_suggestions(Dialect::Oracle, "", true);
        assert!(all.contains(&"VARCHAR2(100)"));
        assert_eq!(
            type_suggestions(Dialect::Oracle, "var", false),
            ["VARCHAR2(100)"]
        );
        assert!(type_suggestions(Dialect::Oracle, "num", false).len() >= 3);
        assert!(type_suggestions(Dialect::Oracle, "", false).is_empty());
        assert!(type_suggestions(Dialect::Oracle, "date", false).is_empty()); // 똑같은 글 = 닫힘
        assert!(type_suggestions(Dialect::Postgres, "zzz", false).is_empty());
    }

    #[test]
    fn undo_redo_walk_edit_steps_and_reload_forgets() {
        let mut v = sample();
        assert!(!v.undo());
        assert!(v.set_cell(1, 0, "title"));
        assert!(v.add_row());
        assert!(v.toggle(0, 2));
        assert_eq!(v.plan().stmts.len(), 3 - 1 + 1); // 이름 · NULL 허용 · (빈 새 행은 문장이 되지만 적용 불가)
        assert!(v.undo()); // 체크 되돌림
        assert!(!v.edited().columns[0].nullable);
        assert!(v.undo()); // 행 추가 되돌림
        assert_eq!(v.edited().columns.len(), 2);
        assert!(v.undo()); // 이름 되돌림 — 딸린 제약·인덱스의 컬럼 이름도 함께 돌아온다
        assert_eq!(v.edited().columns[1].name, "NAME");
        assert_eq!(v.edited().indexes[0].cols, ["NAME"]);
        assert!(!v.is_dirty());
        assert!(!v.undo());
        assert!(v.redo());
        assert_eq!(v.edited().columns[1].name, "TITLE");
        // 새 편집은 다시 실행 기록을 버린다.
        assert!(v.set_cell(0, 4, "key"));
        assert!(!v.redo());
        // Revert도 한 단계 = 되돌릴 수 있다.
        v.revert();
        assert!(!v.is_dirty());
        assert!(v.undo());
        assert!(v.is_dirty());
        // 서버에서 다시 읽으면 기록을 비운다.
        let orig = v.orig().clone();
        v.load(orig);
        assert!(!v.undo());
        assert!(!v.redo());
    }

    #[test]
    fn rebase_adopts_server_side_additions_and_keeps_pending_edits() {
        let mut v = sample();
        assert!(v.set_cell(1, 0, "title")); // 아직 적용 안 한 편집
        let mut server = v.orig().clone();
        server.columns.push(Column {
            name: "EXTRA".into(),
            data_type: "VARCHAR2(10)".into(),
            nullable: true,
            ..Column::default()
        });
        server.indexes.push(Index {
            name: "ITEM_IX9".into(),
            unique: false,
            cols: vec!["EXTRA".into()],
            origin: None,
            comment: String::new(),
            options: String::new(),
        });
        v.rebase(server);
        // 서버에 새로 생긴 컬럼·인덱스를 "지울 것"으로 잡지 않는다 · 남은 편집은 그대로.
        let sqls: Vec<&str> = v.plan().stmts.iter().map(|s| s.sql.as_str()).collect();
        assert_eq!(sqls, ["ALTER TABLE APP.ITEM RENAME COLUMN NAME TO TITLE"]);
        assert_eq!(v.edited().columns.len(), 3);
        assert_eq!(v.edited().indexes.len(), 2);
        // 사용자가 지운 것은 여전히 지울 것이다(들여오지 않는다).
        let mut v = sample();
        assert!(v.remove_row(1));
        let server = v.orig().clone();
        v.rebase(server);
        assert!(v
            .plan()
            .stmts
            .iter()
            .any(|s| s.sql == "ALTER TABLE APP.ITEM DROP COLUMN NAME"));
    }

    #[test]
    fn server_read_fk_is_editable_once_its_attributes_were_read() {
        let mut v = sample();
        v.set_key_lock(true, Vec::new());
        v.set_section(Section::Keys);
        assert!(v.cell_editable(0, 2));
        assert!(v.cell_editable(0, 3));
        assert!(v.set_cell(0, 3, "UNIT(ID) ON DELETE CASCADE"));
        // 바뀐 제약 = 지우고 다시 만든다(외래 키 삭제가 먼저 · 추가가 마지막).
        let sqls: Vec<&str> = v.plan().stmts.iter().map(|s| s.sql.as_str()).collect();
        assert_eq!(
            sqls,
            [
                "ALTER TABLE APP.ITEM DROP CONSTRAINT ITEM_FK",
                "ALTER TABLE APP.ITEM ADD CONSTRAINT ITEM_FK FOREIGN KEY (NAME) REFERENCES UNIT (ID) ON DELETE CASCADE"
            ]
        );
    }

    #[test]
    fn prefs_turn_off_folding_and_place_new_rows_after_selection() {
        let mut v = sample();
        v.set_prefs(false, true, "");
        // 접기 끔 = 적은 그대로(Oracle이라도 소문자 유지 → 문장에서는 인용된다).
        assert!(v.set_cell(1, 0, "title"));
        assert_eq!(v.edited().columns[1].name, "title");
        assert_eq!(
            v.plan().stmts[0].sql,
            "ALTER TABLE APP.ITEM RENAME COLUMN NAME TO \"title\""
        );
        // 행 추가 = 선택 행(0) 바로 아래.
        v.revert();
        assert!(v.add_row());
        assert_eq!(v.edited().columns.len(), 3);
        assert!(v.edited().columns[1].name.is_empty());
        // 기본값으로 되돌리면 맨 끝 · 대문자.
        let mut v = sample();
        assert!(v.add_row());
        assert!(v.edited().columns[2].name.is_empty());
        assert!(v.set_cell(2, 0, "flag"));
        assert_eq!(v.edited().columns[2].name, "FLAG");
    }

    #[test]
    fn tab_arrives_as_a_char_event_and_moves_to_the_next_cell() {
        let mut v = sample();
        v.edit_cell(1, 0);
        assert!(v.on_event(&InputEvent::Char { c: '\t', now_ms: 0 }));
        // 이름 칸 → 타입 칸(편집 상태 유지 = 타입 목록이 뜬다).
        assert_eq!((v.sel_row, v.sel_col), (1, 1));
        assert!(v.editing.is_some());
        assert!(!v.sugg.is_empty());
        // Shift+Tab = 앞 칸.
        v.set_shift(true);
        assert!(v.on_event(&InputEvent::Char { c: '\t', now_ms: 0 }));
        assert_eq!((v.sel_row, v.sel_col), (1, 0));
        // 타입 칸에서 Tab = 체크 칸(NOT NULL)을 건너뛰고 기본값 칸으로.
        v.set_shift(false);
        v.edit_cell(1, 1);
        assert!(v.on_event(&InputEvent::Char { c: '\t', now_ms: 0 }));
        assert_eq!((v.sel_row, v.sel_col), (1, 3));
        assert!(v.editing.is_some());
        // 끝 칸에서 Tab = 다음 줄 첫 칸.
        v.set_shift(false);
        v.edit_cell(0, 4);
        assert!(v.on_event(&InputEvent::Char { c: '\t', now_ms: 0 }));
        assert_eq!((v.sel_row, v.sel_col), (1, 0));
        // 편집 중이 아니면 선택만 옮긴다(글자로 편집이 열리지 않는다).
        let mut v = sample();
        assert!(v.on_event(&InputEvent::Char { c: '\t', now_ms: 0 }));
        assert_eq!(v.sel_col, 1);
        assert!(v.editing.is_none());
    }

    #[test]
    fn parse_fk_forms() {
        // 두 규칙 낱말이 공백 하나를 나눠 쓰는 글 = 패닉 없이 빈 삭제 규칙(T-579).
        let (t, _, del, upd) = parse_fk(Dialect::Oracle, "t(a) ON DELETE ON UPDATE CASCADE");
        assert_eq!(
            (t.as_str(), del.as_str(), upd.as_str()),
            ("T", "", "CASCADE")
        );
        assert_eq!(
            parse_fk(Dialect::Oracle, "unit"),
            ("UNIT".to_string(), vec![], String::new(), String::new())
        );
        assert_eq!(
            parse_fk(Dialect::Mssql, "dbo.Unit(Id, Code) on delete set null"),
            (
                "dbo.Unit".to_string(),
                vec!["Id".to_string(), "Code".to_string()],
                "SET NULL".to_string(),
                String::new()
            )
        );
        // 두 규칙 · 순서 무관.
        let a = parse_fk(
            Dialect::Postgres,
            "unit(id) ON DELETE CASCADE ON UPDATE SET NULL",
        );
        let b = parse_fk(
            Dialect::Postgres,
            "unit(id) on update set null on delete cascade",
        );
        assert_eq!(a, b);
        assert_eq!((a.2.as_str(), a.3.as_str()), ("CASCADE", "SET NULL"));
    }

    #[test]
    fn locked_server_constraint_stays_name_only_even_when_attributes_were_read() {
        // 덤프에 잠금 줄이 찍힌다(판정용).
        let mut d = sample();
        d.set_key_lock(true, vec!["ITEM_FK".to_string()]);
        d.set_section(Section::Keys);
        assert!(d.dump().contains("locked|0\n"));

        let mut v = sample();
        v.set_key_lock(true, vec!["ITEM_FK".to_string()]);
        v.set_section(Section::Keys);
        assert!(v.cell_editable(0, 0));
        assert!(!v.cell_editable(0, 2));
        assert!(!v.cell_editable(0, 3));
        assert!(!v.set_cell(0, 3, "UNIT(ID) ON DELETE CASCADE"));
        assert!(v.plan().stmts.is_empty());
        // 새로 더한 제약은 잠금과 무관.
        assert!(v.add_row());
        assert!(v.cell_editable(1, 2));
    }
    /// 옵션 섹션(132 §4): 읽은 값을 보이고 · 값 칸만 고치고 · 새 테이블 전용 옵션은 잠그고 · 못 읽었으면 전부 잠근다.
    #[test]
    fn options_section_edits_values_only() {
        use nsql_ddl::OptKey as K;
        let mut v = TableEditView::new(Dialect::Postgres, "public", "t", false);
        let mut orig = Table {
            schema: "public".into(),
            name: "t".into(),
            ..Table::default()
        };
        orig.columns.push(Column {
            name: "id".into(),
            data_type: "integer".into(),
            ..Column::default()
        });
        for (k, val) in [
            (K::Tablespace, ""),
            (K::FillFactor, ""),
            (K::Logging, "true"),
            (K::AccessMethod, "heap"),
        ] {
            orig.set_option(k, val);
        }
        v.load(orig.clone());
        v.set_section(Section::Options);
        // 능력표의 다섯 줄(테이블스페이스 · fillfactor · 로깅 · 접근 방식 · 파티션 방식).
        assert_eq!(v.rows(), 5);
        // 파티션 테이블이 아니면 파티션 섹션이 없다.
        assert!(!v.sections().contains(&Section::Partitions));
        assert_eq!(v.cell_text(3, 1), "heap");
        // 속성 · 설명 칸은 못 고친다 · 접근 방식은 새 테이블 전용.
        assert!(!v.cell_editable(1, 0));
        assert!(!v.cell_editable(1, 2));
        assert!(v.cell_editable(1, 1));
        assert!(!v.cell_editable(3, 1));
        assert!(!v.set_cell(3, 1, "columnar"));
        // 행 추가 · 삭제 없음.
        assert!(!v.add_row());
        assert!(!v.remove_row(0));
        // fillfactor = 80 → 문장 하나 · 바뀐 줄 표식.
        assert!(v.set_cell(1, 1, " 80 "));
        assert_eq!(v.row_mark(1), "*");
        assert_eq!(v.row_mark(0), "");
        let sqls: Vec<&str> = v.plan().stmts.iter().map(|s| s.sql.as_str()).collect();
        assert_eq!(sqls, ["ALTER TABLE public.t SET (fillfactor = 80)"]);
        // 켬/끔 옵션은 토글 · 글 옵션은 토글 안 됨.
        assert!(v.toggle(2, 1));
        assert_eq!(v.cell_text(2, 1), "false");
        assert!(!v.toggle(1, 1));
        assert!(v
            .plan()
            .stmts
            .iter()
            .any(|s| s.sql.ends_with("SET UNLOGGED")));
        // 옵션을 읽지 못한 테이블 = 전부 잠금.
        let mut bare = orig;
        bare.options.clear();
        v.load(bare);
        v.set_section(Section::Options);
        assert!(!v.cell_editable(1, 1));
        assert!(!v.set_cell(1, 1, "80"));
        // 새 테이블 = 새 테이블 전용 옵션도 연다.
        let mut n = TableEditView::new(Dialect::Postgres, "public", "", true);
        n.set_section(Section::Options);
        assert!(n.cell_editable(3, 1));
    }
    /// 시퀀스(132 §5): 속성 섹션 하나 · 바뀐 속성만 한 문장 · 마지막 값은 읽기 전용 · 새 시퀀스는 이름만 있어도 적용된다.
    #[test]
    fn sequence_kind_edits_properties() {
        use nsql_ddl::OptKey as K;
        let mut v = TableEditView::new(Dialect::Postgres, "public", "q", false);
        v.set_kind(nsql_ddl::EditKind::Sequence);
        let mut orig = Table {
            schema: "public".into(),
            name: "q".into(),
            ..Table::default()
        };
        for (k, val) in [
            (K::SeqType, "bigint"),
            (K::SeqIncrement, "1"),
            (K::SeqMin, "1"),
            (K::SeqMax, "9223372036854775807"),
            (K::SeqCache, "1"),
            (K::SeqCycle, "false"),
            (K::SeqLast, "41"),
            (K::SeqRestart, ""),
        ] {
            orig.set_option(k, val);
        }
        v.load(orig);
        assert_eq!(v.section, Section::Options);
        assert_eq!(v.rows(), 8);
        assert!(!v.is_dirty());
        // 컬럼 섹션으로는 가지 않는다.
        v.set_section(Section::Columns);
        assert_eq!(v.section, Section::Options);
        // 마지막 값(6행)은 읽기 전용.
        assert!(!v.cell_editable(6, 1));
        assert!(v.set_cell(1, 1, "5"));
        assert!(v.toggle(5, 1));
        let sqls: Vec<&str> = v.plan().stmts.iter().map(|s| s.sql.as_str()).collect();
        assert_eq!(sqls, ["ALTER SEQUENCE public.q INCREMENT BY 5 CYCLE"]);
        assert!(v.can_apply());
        // 다시 잡기 = 경고.
        assert!(v.set_cell(7, 1, "100"));
        assert_eq!(v.plan().risk(), nsql_ddl::Risk::Warn);
        // 새 시퀀스: 이름을 적기 전에는 문장이 없다.
        let mut n = TableEditView::new(Dialect::Postgres, "public", "", true);
        n.set_kind(nsql_ddl::EditKind::Sequence);
        assert!(n.plan().stmts.is_empty());
        assert!(n.set_cell(1, 1, "10"));
        assert!(n.plan().stmts.is_empty());
    }
    /// 뷰(132 §6): 컬럼은 코멘트 칸만 · 행 추가/삭제/이동 없음 · 옵션은 읽기 전용 · [정의 열기] 동작.
    #[test]
    fn view_kind_edits_comments_only() {
        let mut v = TableEditView::new(Dialect::Postgres, "public", "v1", false);
        v.set_kind(nsql_ddl::EditKind::View);
        let mut orig = Table {
            schema: "public".into(),
            name: "v1".into(),
            ..Table::default()
        };
        for n in ["id", "name"] {
            orig.columns.push(Column {
                name: n.into(),
                data_type: "integer".into(),
                nullable: true,
                ..Column::default()
            });
        }
        orig.set_option(nsql_ddl::OptKey::ViewCheckOption, "NONE");
        v.load(orig);
        assert_eq!(v.section, Section::Columns);
        for c in 0..4 {
            assert!(!v.cell_editable(0, c), "col {c}");
        }
        assert!(v.cell_editable(0, 4));
        assert!(!v.set_cell(0, 0, "id2"));
        assert!(!v.toggle(0, 2));
        assert!(!v.add_row());
        assert!(!v.remove_row(0));
        assert!(!v.move_row(0, 1));
        assert!(v.set_cell(1, 4, "display name"));
        let sqls: Vec<&str> = v.plan().stmts.iter().map(|s| s.sql.as_str()).collect();
        assert_eq!(sqls, ["COMMENT ON COLUMN public.v1.name IS 'display name'"]);
        // 옵션 = 읽기 전용.
        v.set_section(Section::Options);
        assert_eq!(v.rows(), 1);
        assert_eq!(v.cell_text(0, 1), "NONE");
        assert!(!v.cell_editable(0, 1));
        // 키 · 인덱스 섹션은 없다.
        v.set_section(Section::Keys);
        assert_eq!(v.section, Section::Options);
        // MySQL 뷰 = 컬럼 코멘트도 잠금.
        let mut m = TableEditView::new(Dialect::Mysql, "db", "v1", false);
        m.set_kind(nsql_ddl::EditKind::View);
        let mut o = Table {
            schema: "db".into(),
            name: "v1".into(),
            ..Table::default()
        };
        o.columns.push(Column {
            name: "id".into(),
            data_type: "int".into(),
            ..Column::default()
        });
        m.load(o);
        assert!(!m.cell_editable(0, 4));
    }
    /// 파티션(132 §7): 파티션 테이블에서만 섹션이 보인다 · 서버의 줄은 이름만 · 새 줄은 이름 · 경계 · 삭제 = 위험 ·
    /// SQL Server = 읽기만 · 새 테이블 = 방식을 옵션에 적고 파티션 줄을 더한다.
    #[test]
    fn partitions_section_adds_drops_and_renames() {
        use nsql_ddl::OptKey as K;
        let part = |n: &str, b: &str| nsql_ddl::Partition {
            name: n.into(),
            bound: b.into(),
            origin: None,
        };
        let mk = |by: &str| {
            let mut t = Table {
                schema: "public".into(),
                name: "sales".into(),
                ..Table::default()
            };
            t.columns.push(Column {
                name: "yr".into(),
                data_type: "integer".into(),
                ..Column::default()
            });
            t.set_option(K::PartitionBy, by);
            t.partitions
                .push(part("sales_a", "FOR VALUES FROM (2000) TO (2010)"));
            t
        };
        let mut v = TableEditView::new(Dialect::Postgres, "public", "sales", false);
        v.load(mk("RANGE (yr)"));
        assert!(v.sections().contains(&Section::Partitions));
        v.set_section(Section::Partitions);
        assert_eq!(v.rows(), 1);
        // 서버의 파티션: 이름은 고치고 경계는 못 고친다.
        assert!(v.cell_editable(0, 0));
        assert!(!v.cell_editable(0, 1));
        // 새 파티션.
        assert!(v.add_row());
        assert!(v.set_cell(1, 0, "sales_b"));
        assert!(v.set_cell(1, 1, "FOR VALUES FROM (2010) TO (2020)"));
        assert_eq!(v.row_mark(1), "+");
        let sqls: Vec<&str> = v.plan().stmts.iter().map(|s| s.sql.as_str()).collect();
        assert_eq!(
            sqls,
            ["CREATE TABLE public.sales_b PARTITION OF public.sales FOR VALUES FROM (2010) TO (2020)"]
        );
        // 삭제 = 위험 등급.
        assert!(v.remove_row(0));
        assert_eq!(v.plan().risk(), nsql_ddl::Risk::Danger);
        // 방식은 기존 테이블에서 잠금.
        v.set_section(Section::Options);
        assert!(!v.cell_editable(4, 1));
        // SQL Server = 읽기만(추가 · 삭제 · 이름 전부 거절).
        let mut m = TableEditView::new(Dialect::Mssql, "dbo", "sales", false);
        m.load(mk("RANGE RIGHT (yr) · scheme ps · function pf"));
        m.set_section(Section::Partitions);
        assert_eq!(m.section, Section::Partitions);
        assert!(!m.cell_editable(0, 0));
        assert!(!m.add_row());
        assert!(!m.remove_row(0));
        // SQLite = 섹션 자체가 없다.
        let mut l = TableEditView::new(Dialect::Sqlite, "main", "", true);
        assert!(!l.sections().contains(&Section::Partitions));
        l.set_section(Section::Partitions);
        assert_eq!(l.section, Section::Columns);
        // 새 테이블: 방식을 적고 파티션 줄을 더하면 CREATE에 실린다.
        let mut n = TableEditView::new(Dialect::Mysql, "db", "", true);
        assert!(n.sections().contains(&Section::Partitions));
        n.edit.name = "sales".into();
        assert!(n.add_row());
        assert!(n.set_cell(0, 0, "yr"));
        assert!(n.set_cell(0, 1, "int"));
        n.set_section(Section::Options);
        assert!(n.set_cell(5, 1, "RANGE (yr)"));
        n.set_section(Section::Partitions);
        assert!(n.add_row());
        assert!(n.set_cell(0, 0, "p0"));
        assert!(n.set_cell(0, 1, "VALUES LESS THAN (2020)"));
        let sql = &n.plan().stmts[0].sql;
        assert!(
            sql.ends_with(
                ") PARTITION BY RANGE (yr) (\n    PARTITION p0 VALUES LESS THAN (2020)\n)"
            ),
            "{sql}"
        );
    }
}
