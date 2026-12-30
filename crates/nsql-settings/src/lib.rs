//! `nsql-settings` — 앱 설정(T-37·T-38 · 사용자 09-14 *"i18n 기본 영어 · 테마 System/Light/Dark 기본 System"*).
//!
//! ```text
//! <사용자 설정 폴더>/nexa-sql/settings.conf     config_dir() = NSQL_HOME | user_config_dir("nexa-sql")
//!   _schema=1
//!   ui.lang=en                                    ← 레지스트리 기본값과 같으면 줄을 쓰지 않는다(파일 = 사용자 변경분만)
//!   ui.theme=system
//! ```
//!
//! 설계(VS Code 설정 방식 차용 · [docs/24](../../../docs/24-settings-and-vscode-analysis.md)):
//! - **레지스트리가 단일 원천** — 키·종류·기본값·라벨/설명(i18n 키)·카테고리를 [`REGISTRY`] 한 곳에 적는다.
//!   CLI `nsql config`·GUI 설정 화면·검색이 전부 이 표를 읽으므로 "화면엔 있는데 검색 안 되는 설정"이 구조적으로 없다
//!   (nexa-clip `settings_registry.rs` 선례).
//! - **파일에는 기본값과 다른 값만** 쓴다(VS Code `settings.json`과 같은 "변경분" 모델) — 기본값을 바꿔도 사용자가 손대지 않은 항목은 따라온다.
//! - **모르는 키는 보존**(nexa-conf F-1 계약) — 구판이 저장해도 신판 키가 살아남는다.
//! - 값 검증은 저장 전에(`set`) — 손상된 파일 값은 읽을 때 기본값으로 대체하되 파일은 건드리지 않는다(fail-soft).
//! - 이 크레이트는 UI를 모른다 — 테마는 `ThemeMode`(모드)만 다루고 팔레트(`nexa_ctl::Theme`)는 GUI가 고른다.

use nsql_i18n::{Lang, Msg};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// 앱 폴더 이름(`%APPDATA%\nexa-sql` · `~/.config/nexa-sql` · `~/Library/Application Support/nexa-sql`).
pub const APP_DIR: &str = "nexa-sql";
/// 설정 파일 이름.
pub const FILE_NAME: &str = "settings.conf";

/// 기본값이 바뀐 키의 **옛 기본값** — 설정 창이 저장해 둔 옛 기본값은 사용자가 고른 값이 아니므로 새 기본값을 따른다.
/// (미니맵 폭 80 → 160 · 사용자 09-17 "지금의 2배")
const OLD_DEFAULTS: &[(&str, &str)] = &[
    ("editor.minimap_width", "80"),
    // 09-28(사용자): 서버 노드 연결 해제 = 항상 고르기 · 파일 검색 상한 = SSD 기준 8 MB(docs/72 §4-1).
    ("explorer.disconnect_pick", "auto"),
    ("search.max_file_kb", "1024"),
];

/// ★ **키 이름 바꿈 표**(09-28 · docs/94 §6): `(옛 키, 새 키)`. 파일의 옛 줄은 읽을 때 새 키로 옮기고(새 키를 이미 정했으면 옛 값은
/// 버린다) 다음 저장 때 사라진다. `nsql config get/set 옛키`도 새 키로 통한다([`canonical_key`]). 새 키의 접두 = 설정 창 카테고리
/// (키 이름만 보고 어디 있는지 알게 · 사용자 09-28 "변수 이름이 설정 위치와 연결되지 않아 찾기 어렵다").
pub const RENAMED: &[(&str, &str)] = &[
    // 149차(10-28 · 사용자 "Insert Sequence 설정은 확장 영역으로"): 기본 표현식 키 = 확장 설정(내장·wasm 공용 · 동적 등재 = 로드 때는 unknown에 보관 → adopt).
    ("editor.seq_default", "ext.insert_sequence.default"),
    // Ctrl 키 분류(10-20 · D-313 · 사용자 "Ctrl 관련 기능을 별도 설정으로 분리해서 관리"): Ctrl+클릭 동작 + Ctrl 홀드 라벨 키 6.
    ("objlink.click", "ctrl.click"),
    ("editor.desc_inline_ctrl", "ctrl.desc_inline"),
    ("editor.inline_ctrl_scope", "ctrl.desc_scope"),
    ("editor.inline_ctrl_full_kb", "ctrl.full_kb"),
    ("editor.inline_ctrl_off_kb", "ctrl.off_kb"),
    ("bookmark.inline_label_ctrl", "ctrl.bookmark_label"),
    ("bookmark.inline_label_ctrl_scope", "ctrl.bookmark_scope"),
    // 객체 백업 그룹(10-15 · 114 §7-2): 삭제 전 백업 스위치가 `backup.*`로.
    ("explorer.drop_backup", "backup.object_drop"),
    // 3차(09-30 · 94 §6-4): 확장 설정 키 = `ext.<확장>.<키>`(사용자 "모든 확장 프로그램에 규칙 적용").
    ("grid.fast_scroll", "scroll.fast"),
    ("sqlfmt.strict", "ext.sqlfmt_kiros33.strict"),
    ("sqlfmt.align_as", "ext.sqlfmt_kiros33.align_as"),
    ("sqlfmt.align_ops", "ext.sqlfmt_kiros33.align_ops"),
    ("sqlfmt.align_order", "ext.sqlfmt_kiros33.align_order"),
    ("sqlfmt.outlier_chars", "ext.sqlfmt_kiros33.outlier_chars"),
    ("sqlfmt.force_as", "ext.sqlfmt_kiros33.force_as"),
    ("sqlfmt.and_same_level", "ext.sqlfmt_kiros33.and_same_level"),
    ("sqlfmt.set_op_dashes", "ext.sqlfmt_kiros33.set_op_dashes"),
    ("rainbowpair.enabled", "ext.rainbow_pairs.enabled"),
    ("rainbowpair.colors", "ext.rainbow_pairs.colors"),
    (
        "rainbowpair.contrast_order",
        "ext.rainbow_pairs.contrast_order",
    ),
    ("rainbowpair.unmatched", "ext.rainbow_pairs.unmatched"),
    ("rainbowpair.max_kb", "ext.rainbow_pairs.max_kb"),
    ("license.gates_dev", "license.gates"),
    ("ui.ime_hint", "input.ime_hint"),
    ("ui.ime_hint_watch", "input.ime_hint_watch"),
    ("editor.tab_line_scratch", "editor.tab_line_unsaved"),
    // 2차(09-29 · T-250 · 94 §6-2): 로그인 창 UI = login.* · 그리드 키 규칙은 grid. · 단위/색 접미.
    ("conn.delete_confirm_ms", "login.delete_confirm_ms"),
    (
        "conn.close_after_connect_ms",
        "login.close_after_connect_ms",
    ),
    ("conn.window_w", "login.window_w"),
    ("conn.window_h", "login.window_h"),
    ("conn.panel_w", "login.panel_w"),
    ("conn.port_w", "login.port_w"),
    ("conn.button_scale_pct", "login.button_scale_pct"),
    ("sql.key_mode", "grid.key_mode"),
    ("ui.fade_fast", "ui.fade_fast_ms"),
    ("ui.fade_slow", "ui.fade_slow_ms"),
    ("editor.tab_accent", "editor.tab_accent_color"),
    // 4차(09-30 · 94 §6-5): 이미 ms인데 단위 접미가 없던 키 — 값은 그대로.
    (
        "explorer.typeahead_timeout",
        "explorer.typeahead_timeout_ms",
    ),
];

/// ★ **단위 변환 표**(09-30 · 사용자 "10초를 넘는 시간 설정은 초, 그 이하는 ms" · docs/94 §6-5): `(옛 키, 새 키, 배수)` —
/// **새 값 = 옛 값 × 배수**. 읽을 때 옛 줄을 새 키로 옮기며 곱하고(새 키를 이미 정했으면 옛 값은 버림) · `nsql config get/set 옛키`는
/// **옛 단위 그대로** 통한다([`Settings::get_as`] = 나누기 · [`Settings::set`] = 곱하기 · 소수 허용 `set ui.toast_secs 2.5`).
/// 기준 = 기본값이 10초 이하인 시간 설정(0 = 끔인 타임아웃류는 제외 · 보통 값이 수십 초 이상).
pub const RESCALED: &[(&str, &str, i64)] = &[
    ("meta.refresh_idle_secs", "meta.refresh_idle_ms", 1000),
    ("probe.timeout", "probe.timeout_ms", 1000),
    ("probe.retry_delay", "probe.retry_delay_ms", 1000),
    ("ui.toast_secs", "ui.toast_ms", 1000),
    ("run.toast_hide_secs", "run.toast_hide_ms", 1000),
    (
        "project.autosave_change_secs",
        "project.autosave_change_ms",
        1000,
    ),
];

/// 옛 키면 새 키를, 아니면 그대로([`RENAMED`] + [`RESCALED`]).
#[must_use]
pub fn canonical_key(key: &str) -> &str {
    if let Some((_, new)) = RENAMED.iter().find(|(old, _)| *old == key) {
        return new;
    }
    RESCALED
        .iter()
        .find(|(old, _, _)| *old == key)
        .map_or(key, |(_, new, _)| *new)
}

/// 단위가 바뀐 옛 키면 `(새 키, 배수)` — 옛 단위 값 × 배수 = 새 단위 값.
#[must_use]
pub fn alias_scale(key: &str) -> Option<(&'static str, i64)> {
    RESCALED
        .iter()
        .find(|(old, _, _)| *old == key)
        .map(|(_, new, k)| (*new, *k))
}

/// 옛 단위의 문자열(소수 허용 · `"2.5"`)을 새 단위 정수 문자열로(`"2500"`). 숫자가 아니면 그대로(검증은 `normalize`가 한다).
fn scale_raw(raw: &str, k: i64) -> String {
    let t = raw.trim();
    match t.parse::<f64>() {
        Ok(v) if v.is_finite() => format!("{}", (v * k as f64).round() as i64),
        _ => t.to_string(),
    }
}

/// 새 단위 정수 문자열을 옛 단위로(`"2500"` → `"2.5"` · 나누어떨어지면 `"3"`).
fn unscale_value(v: &str, k: i64) -> String {
    match v.trim().parse::<i64>() {
        Ok(n) if k > 0 => {
            if n % k == 0 {
                (n / k).to_string()
            } else {
                let s = format!("{:.3}", n as f64 / k as f64);
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
        _ => v.to_string(),
    }
}

pub mod json;
pub mod projfile;
pub mod projvars;
pub use json::{
    portable_key, to_json, to_json_scoped, ExportScope, Import as JsonImport, Json, STATE_KEYS,
};
pub mod perf;
pub use perf::{binding as perf_binding, Domain, PerfBinding, PerfMode, PerfRow, PerfSource, PERF};

/// 설정 폴더 — `NSQL_HOME`이 있으면 그것(테스트·개발용 재지정), 아니면 OS 사용자 설정 폴더. `nsql-vault`도 같은 규칙을 쓴다.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("NSQL_HOME") {
        return Some(PathBuf::from(h));
    }
    nexa_conf::user_config_dir(APP_DIR)
}

// ────────────────────────────────────────────────────────────── 테마 모드

/// 테마 모드 — 기본 **System**(사용자 09-14).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    /// 설정 값 순서 = 순환 순서.
    pub const ALL: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<ThemeMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "system" | "auto" => Some(ThemeMode::System),
            "light" => Some(ThemeMode::Light),
            "dark" => Some(ThemeMode::Dark),
            _ => None,
        }
    }

    /// 표시 라벨 키.
    #[must_use]
    pub const fn label(self) -> Msg {
        match self {
            ThemeMode::System => Msg::ValSystem,
            ThemeMode::Light => Msg::ValLight,
            ThemeMode::Dark => Msg::ValDark,
        }
    }

    /// 다음 모드(단축키 순환 System → Light → Dark → System).
    #[must_use]
    pub const fn next(self) -> ThemeMode {
        match self {
            ThemeMode::System => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::System,
        }
    }

    /// 모드 + OS 판정 → 다크 여부. `System`에서 OS가 무선호/판정 불가면 **다크**(제품 기본 룩 · nexa-clip 선례).
    #[must_use]
    pub const fn is_dark(self, system_dark: Option<bool>) -> bool {
        match self {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => match system_dark {
                Some(d) => d,
                None => true,
            },
        }
    }
}

// ────────────────────────────────────────────────────────────── 레지스트리

/// 설정 항목 종류(컨트롤 형태 + 검증 규칙). VS Code `IConfigurationPropertySchema.type`에 해당.
#[derive(Clone, Copy, Debug)]
pub enum SettingKind {
    /// 후보 중 택일(값, 라벨 키) — 드롭다운.
    Choice(&'static [(&'static str, Msg)]),
    /// 언어 — 후보는 [`Lang::ALL`], 라벨은 endonym(번역하지 않음).
    Lang,
    /// 정수 범위.
    Int { min: i64, max: i64 },
    /// 글꼴 크기 — `13` · `13px` · `10pt`(1pt = 96/72 px · 사용자 09-16). 범위는 px 기준. 저장은 입력한 단위 그대로.
    Size { min: i64, max: i64 },
    /// on/off.
    Bool,
    /// 자유 텍스트(목록·색 등 — 앱이 해석).
    Text,
    /// 화면 안 위치(3×3) — 설정 창은 이미지 드롭다운(미니 화면 타일)으로 고른다(사용자 09-19). 값 = [`POSITIONS`].
    Position,
}

/// [`SettingKind::Position`] 값(행우선 · 왼쪽 위 → 오른쪽 아래).
/// ★ AI 모드 · 노력도 · CLI 권한 모드 선택지(docs/110 · 11-11).
pub const AI_MODE_OPTS: &[(&str, Msg)] = &[("api", Msg::AiModeApi), ("cli", Msg::AiModeCli)];
pub const AI_PROVIDER_OPTS: &[(&str, Msg)] = &[
    ("claude", Msg::AiProviderClaude),
    ("codex", Msg::AiProviderCodex),
];
/// ★ AI 비용 표 기본값(`ai.prices` · 110 §13-2 · §15-5): `<모델 부분 문자열>=<입력>/<출력>` USD/1M · `;` 구분 · 앞에서부터 첫 일치 ·
/// `*` = 그 밖. 요율이 바뀌면 사용자가 설정에서 고친다(구현 상수 금지 · 30 §1-2).
pub const AI_PRICES_DEFAULT: &str = "fable=10/50;mythos=10/50;gpt-6.1-sol-mini=0.5/2.5;gpt-6=2/10;opus-5-5=4/20;opus=5/25;sonnet-4=3/15;sonnet=2/10;haiku-4=1/5;haiku=0.1/0.5;*=4/20";
pub const AI_EFFORT_OPTS: &[(&str, Msg)] = &[
    ("low", Msg::OptAiEffortLow),
    ("medium", Msg::OptAiEffortMedium),
    ("high", Msg::OptAiEffortHigh),
    ("xhigh", Msg::OptAiEffortXhigh),
    ("max", Msg::OptAiEffortMax),
];
pub const AI_CLI_KEY_OPTS: &[(&str, Msg)] = &[
    ("login", Msg::OptAiCliKeyLogin),
    ("profile", Msg::OptAiCliKeyProfile),
];
pub const AI_PERM_OPTS: &[(&str, Msg)] = &[
    ("default", Msg::OptAiPermDefault),
    ("acceptEdits", Msg::OptAiPermAcceptEdits),
    ("plan", Msg::OptAiPermPlan),
];

pub const POSITIONS: [&str; 9] = [
    "top_left",
    "top_center",
    "top_right",
    "mid_left",
    "center",
    "mid_right",
    "bottom_left",
    "bottom_center",
    "bottom_right",
];

/// 설정 항목 — 레지스트리 한 줄. VS Code `IConfigurationNode.properties[key]` + TOC 카테고리에 해당.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    /// 값 키(안정 계약 — rename 시 마이그레이션 표). `<category>.<name>` 소문자·`_`.
    pub key: &'static str,
    /// 카테고리(사이드바·검색 대상).
    pub cat: Msg,
    /// 제목(검색 대상).
    pub label: Msg,
    /// 설명 한 줄(검색 대상).
    pub desc: Msg,
    pub kind: SettingKind,
    /// 기본값(문자열 표현 — 파일 표현과 동일).
    pub default: &'static str,
}

/// 줄끝(docs/38 · DBeaver/Eclipse "New text file line delimiter" 대응 · 09-16).
/// 플래시 메시지 상자 모양(사용자 10-07): 직사각형 · 둥근 모서리(기본) · 없음(글만).
const FLASH_SHAPE_OPTS: &[(&str, Msg)] = &[
    ("rect", Msg::ValFlashShapeRect),
    ("rounded", Msg::ValFlashShapeRounded),
    ("none", Msg::ValFlashShapeNone),
];
const TAB_STOPS_OPTS: &[(&str, Msg)] = &[
    ("stop", Msg::ValTabStopsStop),
    ("fixed", Msg::ValTabStopsFixed),
];
const CLI_FORMAT_OPTS: &[(&str, Msg)] = &[
    ("grid", Msg::ValFmtGrid),
    ("markdown", Msg::ValFmtMarkdown),
    ("csv", Msg::ValFmtCsv),
    ("tsv", Msg::ValFmtTsv),
    ("json", Msg::ValFmtJson),
    ("jsonl", Msg::ValFmtJsonl),
];
const KEY_MODE_OPTS: &[(&str, Msg)] = &[("pk", Msg::ValKeyModePk), ("all", Msg::ValKeyModeAll)];
/// 그리드 컬럼 최대 폭 — 자동(= [`COL_MAX_AUTO_CHARS`]자) · 직접(`grid.col_max_chars`) (사용자 09-17 "폰트 기준 24자 수준").
const COL_MAX_MODE_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValColMaxAuto),
    ("manual", Msg::ValColMaxManual),
];
/// 자동 모드의 컬럼 최대 글자 수(영문 숫자 폭 기준 · 한글 등 전각은 2자로 셈). `grid.col_max_chars`의 기본값과 같다.
pub const COL_MAX_AUTO_CHARS: i64 = 24;
const OVERFLOW_OPTS: &[(&str, Msg)] = &[
    ("wrap", Msg::ValOverflowWrap),
    ("truncate", Msg::ValOverflowTruncate),
    ("expanded", Msg::ValOverflowExpanded),
    ("none", Msg::ValOverflowNone),
];
const EOL_NEW_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValEolAuto),
    ("lf", Msg::ValEolLf),
    ("crlf", Msg::ValEolCrlf),
];
const EOL_SAVE_OPTS: &[(&str, Msg)] = &[
    ("keep", Msg::ValEolKeep),
    ("lf", Msg::ValEolLf),
    ("crlf", Msg::ValEolCrlf),
    ("os", Msg::ValEolAuto),
];

const SESSION_MODE_OPTS: &[(&str, Msg)] = &[
    ("shared", Msg::ValSessionShared),
    ("per-editor", Msg::ValSessionPerEditor),
];

const TAB_ROWS_OPTS: &[(&str, Msg)] =
    &[("single", Msg::ValTabsSingle), ("multi", Msg::ValTabsMulti)];

const SCROLL_OPTS: &[(&str, Msg)] = &[("pixel", Msg::ValScrollPixel), ("row", Msg::ValScrollRow)];
/// ★ 스크롤바 표시 방식(사용자 11-11 "기본 = 스크롤 동작 때만 · 모든 스크롤이 이 기본을 따른다") — nexa-ctl 전역 자동 숨김.
/// ★ AI 표시 레벨(사용자 11-12): basic = 도구 호출/성공 결과 숨김 · detail = 전부.
const AI_VERBOSITY_OPTS: &[(&str, Msg)] = &[
    ("basic", Msg::ValAiVerbosityBasic),
    ("detail", Msg::ValAiVerbosityDetail),
];
const AI_SEND_TARGET_OPTS: &[(&str, Msg)] =
    &[("side", Msg::ValAiTargetSide), ("tab", Msg::ValAiTargetTab)];
const AI_REPLACE_OPTS: &[(&str, Msg)] = &[
    ("selection", Msg::ValAiReplaceSel),
    ("statement", Msg::ValAiReplaceStmt),
];
const AI_APPROVAL_OPTS: &[(&str, Msg)] = &[
    ("changes", nsql_i18n::area::AiApprovalMsg::ValChanges.msg()),
    ("app", nsql_i18n::area::AiApprovalMsg::ValApp.msg()),
    ("all", nsql_i18n::area::AiApprovalMsg::ValAll.msg()),
];
const AI_GUARD_AUTO_OPTS: &[(&str, Msg)] =
    &[("off", Msg::ValAiGuardOff), ("dml", Msg::ValAiGuardDml)];
const AI_SHOW_RESULT_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValAiShowAuto),
    ("manual", Msg::ValAiShowManual),
];
const SCROLLBAR_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValScrollbarAuto),
    ("always", Msg::ValScrollbarAlways),
];
/// 미커밋 탭 닫기(DR-30).
const TX_READ_END_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValTxReadEndAuto),
    ("strict", Msg::ValTxReadEndStrict),
    ("off", Msg::ValTxReadEndOff),
];
const TX_IDLE_ACTION_OPTS: &[(&str, Msg)] = &[
    ("warn", Msg::ValTxIdleWarn),
    ("rollback", Msg::ValTxIdleRollback),
    ("commit", Msg::ValTxIdleCommit),
];
/// 저장하지 않은 탭을 닫을 때.
/// 부분 결과에 필터를 걸 때(T-285 · D-257): auto = 서버에서 걸러 같은 탭 재조회 · local = 가져온 행만(채움 상한) · ask = 안내.
const FILTER_SERVER_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValFilterServerAuto),
    ("local", Msg::ValFilterServerLocal),
    ("ask", Msg::ValFilterServerAsk),
];
/// 조건 바 열 이름 인용(사용자 10-07): needed = 필요할 때만(특수문자·숫자 시작·예약어·대소문자 접힘 규칙 위반) · always = 늘.
const QUOTE_IDENTS_OPTS: &[(&str, Msg)] = &[
    ("needed", Msg::ValQuoteNeeded),
    ("always", Msg::ValQuoteAlways),
];
const CLOSE_UNSAVED_OPTS: &[(&str, Msg)] =
    &[("ask", Msg::ValCloseAsk), ("twice", Msg::ValCloseTwice)];
const SELECT_ALL_OPTS: &[(&str, Msg)] = &[
    ("keep", Msg::ValSelectAllKeep),
    ("end", Msg::ValSelectAllEnd),
];
/// 찾기를 열 때 "선택 범위에서 찾기" 자동 켬(VS Code `editor.find.autoFindInSelection` · 131차 · 사용자 10-19 이관).
const FIND_AUTO_SCOPE_OPTS: &[(&str, Msg)] = &[
    ("never", Msg::ValFindAutoScopeNever),
    ("multiline", Msg::ValFindAutoScopeMultiline),
    ("always", Msg::ValFindAutoScopeAlways),
];
const TX_CLOSE_OPTS: &[(&str, Msg)] = &[
    ("ask", Msg::ValTxAsk),
    ("commit", Msg::ValTxCommit),
    ("rollback", Msg::ValTxRollback),
];
/// 탭 배지 모양(DR-30).
const TX_BADGE_OPTS: &[(&str, Msg)] = &[
    ("count", Msg::ValBadgeCount),
    ("dot", Msg::ValBadgeDot),
    ("off", Msg::ValBadgeOff),
];

const MSSQL_ENCRYPT_OPTS: &[(&str, Msg)] = &[
    ("required", Msg::ValMssqlEncryptRequired),
    ("login", Msg::ValMssqlEncryptLogin),
];

// ★ MySQL/MariaDB TLS 모드(T-388 · `mysql` crate SslOpts · 접속 문자열 `?tls=`가 이긴다).
/// SQL Server 인증서 검증(T-157 · `mssql.tls`): 신뢰(종전 동작) · 검증.
const MSSQL_TLS_OPTS: &[(&str, Msg)] = &[
    ("trust", nsql_i18n::area::SetMssqlMsg::ValTlsTrust.msg()),
    ("verify", nsql_i18n::area::SetMssqlMsg::ValTlsVerify.msg()),
];

const MYSQL_TLS_OPTS: &[(&str, Msg)] = &[
    ("preferred", Msg::ValMysqlTlsPreferred),
    ("disabled", Msg::ValMysqlTlsDisabled),
    ("required", Msg::ValMysqlTlsRequired),
    ("verify_ca", Msg::ValMysqlTlsVerifyCa),
    ("verify_identity", Msg::ValMysqlTlsVerifyIdentity),
];

const MINIMAP_VIEWPORT_OPTS: &[(&str, Msg)] = &[
    ("always", Msg::ValMinimapVpAlways),
    ("hover", Msg::ValMinimapVpHover),
];

const MINIMAP_CLICK_OPTS: &[(&str, Msg)] = &[
    ("center", Msg::ValMinimapClickCenter),
    ("text", Msg::ValMinimapClickText),
];

const CLICK_DBL_OPTS: &[(&str, Msg)] = &[
    ("word", Msg::OptClickWord),
    ("line", Msg::OptClickLine),
    ("none", Msg::OptClickNone),
];
const CLICK_TRIPLE_OPTS: &[(&str, Msg)] = &[
    ("line", Msg::OptClickLine),
    ("all", Msg::OptClickAll),
    ("none", Msg::OptClickNone),
];
const GE_EMPTY_OPTS: &[(&str, Msg)] = &[("null", Msg::OptGeNull), ("empty", Msg::OptGeEmpty)];
const BULK_MODE_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::OptBulkAuto),
    ("driver", Msg::OptBulkDriver),
    ("multirow", Msg::OptBulkMultiRow),
    ("single", Msg::OptBulkSingle),
];
const GE_CONC_OPTS: &[(&str, Msg)] = &[
    ("key", Msg::OptGeConcKey),
    ("key_old", Msg::OptGeConcKeyOld),
    ("all_old", Msg::OptGeConcAllOld),
];
/// 값 목록 범위(`grid.filter_values_scope` · 사용자 10-06).
const VALUES_SCOPE_OPTS: &[(&str, Msg)] = &[
    ("others", Msg::OptValuesScopeOthers),
    ("all", Msg::OptValuesScopeAll),
];
/// 열 머리 깔때기 표시 방법(`grid.filter_funnel` · 사용자 10-06).
const FUNNEL_OPTS: &[(&str, Msg)] = &[
    ("always", Msg::OptFunnelAlways),
    ("hover", Msg::OptFunnelHover),
    ("none", Msg::OptFunnelNone),
];
const GE_REFRESH_OPTS: &[(&str, Msg)] = &[
    ("rows", Msg::OptGeRows),
    ("requery", Msg::OptGeRequery),
    ("local", Msg::OptGeLocal),
];
const REFETCH_OPTS: &[(&str, Msg)] = &[
    ("strict", Msg::ValRefetchStrict),
    ("strict_all", Msg::ValRefetchStrictAll),
    ("offset", Msg::ValRefetchOffset),
];

const FILTER_SCOPE_OPTS: &[(&str, Msg)] =
    &[("all", Msg::ValFilterAll), ("shown", Msg::ValFilterShown)];
/// 객체 필터 검색 범위(`explorer.search_scope` · 사용자 10-15 · T-351): 전체 DBMS(기본) · 현재 스키마/데이터베이스.
const SEARCH_SCOPE_OPTS: &[(&str, Msg)] = &[
    ("all", Msg::ValSearchScopeAll),
    ("current", Msg::ValSearchScopeCurrent),
];

/// 탭 닫기 상자 표시(`editor.tab_close_show`).
/// 탭 닫힘 뒤 자동 선택된 탭이 탐색기에 미치는 동작(사용자 10-07): keep = 선택만(지금 자리 유지) · move = 탭을 클릭한 것처럼 이동.
const TAB_CLOSE_FOCUS_OPTS: &[(&str, Msg)] = &[
    ("keep", Msg::ValTabFocusKeep),
    ("move", Msg::ValTabFocusMove),
];
/// 닫힘 뒤 다음 활성(기록을 안 쓸 때): next = 닫힌 자리(종전 동작) · prev = 왼쪽.
const TAB_CLOSE_SELECT_OPTS: &[(&str, Msg)] = &[
    ("next", Msg::ValTabCloseSelectNext),
    ("prev", Msg::ValTabCloseSelectPrev),
];
const TAB_CLOSE_SHOW_OPTS: &[(&str, Msg)] = &[
    ("always", Msg::ValTabCloseAlways),
    ("hover", Msg::ValTabCloseHover),
];
// ★ SQL 포맷 공통 옵션(docs/95 · nsql-format `Options::from_pairs`와 같은 값 어휘).
/// 고속 스크롤 속도(사용자 09-30): (연속 N번마다 +1, 상한) = slow (6, ×4) · normal (5, ×8) · fast (3, ×16) · turbo (2, ×32).
pub const SCROLL_SPEED_OPTS: &[(&str, Msg)] = &[
    ("slow", Msg::ValScrollSpeedSlow),
    ("normal", Msg::ValScrollSpeedNormal),
    ("fast", Msg::ValScrollSpeedFast),
    ("turbo", Msg::ValScrollSpeedTurbo),
];

/// 속도 이름 → (연속 N번마다 배수 +1, 배수 상한). 순수.
#[must_use]
pub fn scroll_speed_params(name: &str) -> (u32, i32) {
    match name.trim() {
        "slow" => (6, 4),
        "normal" => (5, 8),
        "turbo" => (2, 32),
        _ => (3, 16),
    }
}

/// kiros33 중복 별칭 처리(사용자 09-30).
const SQLFMT_DUP_OPTS: &[(&str, Msg)] = &[
    ("numbered", Msg::ValSqlfmtDupNumbered),
    ("qualified", Msg::ValSqlfmtDupQualified),
    ("keep", Msg::ValSqlfmtDupKeep),
];
const FMT_INDENT_OPTS: &[(&str, Msg)] = &[
    ("editor", Msg::ValActiveTab),
    ("tab", Msg::ValFmtTab),
    ("space", Msg::ValFmtSpace),
];
/// 들여쓰기 폭 = 활성 탭 설정 또는 고정 칸 수(사용자 09-29 "두 설정 모두 활성 탭 설정이 기본").
const FMT_WIDTH_OPTS: &[(&str, Msg)] = &[
    ("editor", Msg::ValActiveTab),
    ("2", Msg::ValNum2),
    ("3", Msg::ValNum3),
    ("4", Msg::ValNum4),
    ("6", Msg::ValNum6),
    ("8", Msg::ValNum8),
];
const FMT_CASE_OPTS: &[(&str, Msg)] = &[
    ("keep", Msg::ValFmtKeep),
    ("upper", Msg::ValFmtUpper),
    ("lower", Msg::ValFmtLower),
];
const FMT_COMMA_OPTS: &[(&str, Msg)] = &[
    ("leading", Msg::ValFmtLeading),
    ("trailing", Msg::ValFmtTrailing),
];
const FMT_GAP_OPTS: &[(&str, Msg)] = &[("space", Msg::ValFmtSpace), ("tab", Msg::ValFmtTab)];
const MINIMAP_SCALE_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValAuto),
    ("1", Msg::ValMinimapScale1),
    ("2", Msg::ValMinimapScale2),
    ("3", Msg::ValMinimapScale3),
];
const MINIMAP_SIDE_OPTS: &[(&str, Msg)] =
    &[("right", Msg::ValSideRight), ("left", Msg::ValSideLeft)];
const HOT_EXIT_OPTS: &[(&str, Msg)] = &[
    ("always", Msg::ValHotExitAlways),
    ("off", Msg::ValHotExitOff),
];
// ★ T-255(10-31): 절 배치 standard / river(95 §10).
const FMT_INDENT_STYLE_OPTS: &[(&str, Msg)] = &[
    ("standard", Msg::ValFmtStandard),
    ("river", Msg::ValFmtRiver),
];
// ★ T-255 2단계(10-31): PL/SQL 블록 처리 off / indent(95 §11 · full은 v2).
const FMT_PLSQL_OPTS: &[(&str, Msg)] = &[
    ("off", Msg::ValFmtPlsqlOff),
    ("indent", Msg::ValFmtPlsqlIndent),
    ("full", Msg::ValFmtPlsqlFull),
];
/// ★ D-433(11-01): T-SQL `BEGIN` 없는 IF/ELSE/WHILE 본문 범위.
const FMT_TSQL_IF_BODY_OPTS: &[(&str, Msg)] = &[
    ("next", Msg::ValFmtTsqlIfBodyNext),
    ("block", Msg::ValFmtTsqlIfBodyBlock),
];
/// ★ 포맷 프리셋(사용자 10-31 · D-431): 내장 3 + `custom`(어느 프리셋과도 다름 · 표시용).
const FMT_PRESET_OPTS: &[(&str, Msg)] = &[
    ("default", Msg::ValFmtPresetDefault),
    ("kiros33", Msg::ValFmtPresetKiros33),
    ("river", Msg::ValFmtPresetRiver),
    ("custom", Msg::ValFmtPresetCustom),
];
/// 간격 3택 = 활성 탭 설정 / 공백 / 탭(사용자 09-30 · 인라인 주석 앞).
const FMT_GAP3_OPTS: &[(&str, Msg)] = &[
    ("editor", Msg::ValActiveTab),
    ("space", Msg::ValFmtSpace),
    ("tab", Msg::ValFmtTab),
];
/// 조건 줄(AND/OR) 위치(사용자 09-29): 한 단계 안 / WHERE와 같은 열.
const FMT_COND_INDENT_OPTS: &[(&str, Msg)] = &[
    ("indent", Msg::ValFmtCondIndent),
    ("same", Msg::ValFmtCondSame),
];
/// 포맷 방언 치환 대상(T-255 · 스킬 §22).
const FMT_DIALECT_OPTS: &[(&str, Msg)] = &[
    ("none", Msg::ValFmtDialectNone),
    ("ansi", Msg::ValFmtDialectAnsi),
    ("oracle", Msg::ValFmtDialectOracle),
    ("tsql", Msg::ValFmtDialectTsql),
];
/// Ctrl 객체 링크 밑줄 표시 방식(사용자 09-29 2차): 전부 · 마우스 아래만(기본) · 표시 안 함(동작만).
const OBJLINK_DISPLAY_OPTS: &[(&str, Msg)] = &[
    ("all", Msg::ValObjLinkAll),
    ("hover", Msg::ValObjLinkHover),
    ("none", Msg::ValObjLinkNone),
];
/// 밑줄 모양(정상/미확인 공용).
const OBJLINK_LINE_OPTS: &[(&str, Msg)] = &[
    ("solid", Msg::ValLineSolid),
    ("dashed", Msg::ValLineDashed),
    ("dotted", Msg::ValLineDotted),
    ("wavy", Msg::ValLineWavy),
    ("wavy_dashed", Msg::ValLineWavyDashed),
];
/// Ctrl 객체 링크 툴팁 위치(T-256 · 기본 = 대상의 우상단).
/// Ctrl+클릭 동작(`ctrl.click` · 종전 `objlink.click` T-180 ② · 10-20 D-312/D-313 = 기본 캐럿 추가).
const CTRL_CLICK_OPTS: &[(&str, Msg)] = &[
    ("caret", Msg::ValCtrlClickCaret),
    ("copy", Msg::ValObjLinkClickCopy),
    ("reveal", Msg::ValObjLinkClickReveal),
];
/// Ctrl+우클릭(`ctrl.right_click`): 편집기 메뉴(기본) | 링크 메뉴.
const CTRL_RCLICK_OPTS: &[(&str, Msg)] = &[
    ("editor", Msg::ValCtrlRClickEditor),
    ("link_menu", Msg::ValCtrlRClickLinkMenu),
];
/// Ctrl+Shift+클릭(`ctrl.shift_click`): 이름 - 설명 복사(기본) | 설명만 | 편집기.
const CTRL_SHIFT_OPTS: &[(&str, Msg)] = &[
    ("name_desc", Msg::ValCtrlShiftNameDesc),
    ("desc", Msg::ValCtrlShiftDesc),
    ("editor", Msg::ValCtrlShiftEditor),
];
const OBJLINK_POS_OPTS: &[(&str, Msg)] = &[
    ("top_right", Msg::ValPosTopRight),
    ("top_left", Msg::ValPosTopLeft),
    ("bottom_right", Msg::ValPosBottomRight),
    ("bottom_left", Msg::ValPosBottomLeft),
];
const FMT_LOGICAL_OPTS: &[(&str, Msg)] =
    &[("before", Msg::ValFmtBefore), ("after", Msg::ValFmtAfter)];
const FMT_LIST_OPTS: &[(&str, Msg)] = &[
    ("multi", Msg::ValFmtMulti),
    ("single", Msg::ValFmtSingle),
    ("auto", Msg::ValFmtAuto),
];
const FMT_ALIAS_AS_OPTS: &[(&str, Msg)] = &[
    ("keep", Msg::ValFmtKeep),
    ("add", Msg::ValFmtAdd),
    ("remove", Msg::ValFmtRemove),
];
const FMT_NEWLINE_OPTS: &[(&str, Msg)] = &[
    ("keep", Msg::ValFmtKeep),
    ("lf", Msg::ValFmtLf),
    ("crlf", Msg::ValFmtCrLf),
];
/// 생성 SQL 바인드 목록 주석 위치(`gen.bind_note`).
const BIND_NOTE_OPTS: &[(&str, Msg)] = &[
    ("both", Msg::ValBindNoteBoth),
    ("header", Msg::ValBindNoteHeader),
    ("tail", Msg::ValBindNoteTail),
    ("off", Msg::ValBindNoteOff),
];
const DISC_PICK_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValDiscAuto),
    ("always", Msg::ValDiscAlways),
    ("all", Msg::ValDiscAll),
];

const MSSQL_CANCEL_OPTS: &[(&str, Msg)] = &[
    ("attention", Msg::ValMssqlCancelAttention),
    ("socket", Msg::ValMssqlCancelSocket),
];
// ★ ODBC 취소 방식(10-24 · 138차 Linux): auto = unix Microsoft SQL Server ODBC 드라이버만 끔(msodbcsql18 `SQLCancel` 다른 스레드 경합 SIGSEGV).
const ODBC_CANCEL_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValOdbcCancelAuto),
    ("on", Msg::ValOdbcCancelOn),
    ("off", Msg::ValOdbcCancelOff),
];

const INDENT_RULES_OPTS: &[(&str, Msg)] = &[
    ("sql", Msg::ValIndentSql),
    ("brackets", Msg::ValIndentBrackets),
    ("none", Msg::ValIndentNone),
];

/// 동시 편집 칸 배치(T-135): 열(종전) · 행(위아래) · 격자(두 행).
const SPLIT_LAYOUT_OPTS: &[(&str, Msg)] = &[
    (
        "columns",
        nsql_i18n::area::SetEditorMsg::ValSplitColumns.msg(),
    ),
    ("rows", nsql_i18n::area::SetEditorMsg::ValSplitRows.msg()),
    ("grid", nsql_i18n::area::SetEditorMsg::ValSplitGrid.msg()),
];
/// 동일 출현 강조의 범위(T-593): 끔 · 한 줄 선택만 · 여러 줄 선택까지.
const HL_SEL_OPTS: &[(&str, Msg)] = &[
    ("off", nsql_i18n::area::SetEditorMsg::ValHlOff.msg()),
    ("line", nsql_i18n::area::SetEditorMsg::ValHlLine.msg()),
    ("multiline", nsql_i18n::area::SetEditorMsg::ValHlMulti.msg()),
];
const OCC_SHAPES: &[(&str, Msg)] = &[("rect", Msg::ValOccRect), ("round", Msg::ValOccRound)];
/// 열(블록) 선택 마우스 조합(사용자 09-17): auto = OS 규칙(Windows Alt+Shift+좌드래그 · macOS Option+좌드래그 · Linux Sublime = Shift+우드래그).
const COLUMN_SELECT: &[(&str, Msg)] = &[
    ("auto", Msg::ValColumnAuto),
    ("alt_shift", Msg::ValColumnAltShift),
    ("alt", Msg::ValColumnAlt),
    ("shift_right", Msg::ValColumnShiftRight),
];

/// 권한을 확인하지 못한 객체의 완성 후보(T-264 · D-612 ④): 숨김(기본) · 미확인 표시와 함께 보임.
const INTEL_UNVERIFIED: &[(&str, Msg)] = &[
    (
        "hide",
        nsql_i18n::area::SetIntelMsg::ValUnverifiedHide.msg(),
    ),
    ("dim", nsql_i18n::area::SetIntelMsg::ValUnverifiedDim.msg()),
];
const INTEL_STAR_LAYOUT: &[(&str, Msg)] = &[
    ("inline", Msg::ValIntelStarInline),
    ("lines", Msg::ValIntelStarLines),
];
/// 테이블 alias 삽입 방식(사용자 09-29): 약어(단어 첫 글자 · `sales_customer` → `sc`) 또는 A, B, C 순서.
const INTEL_ALIAS_STYLE: &[(&str, Msg)] = &[
    ("abbr", Msg::ValIntelAliasAbbr),
    ("letters", Msg::ValIntelAliasLetters),
];
const INTEL_STAR_SPACE: &[(&str, Msg)] = &[
    ("editor", Msg::ValIntelStarEditor),
    ("space", Msg::ValIntelStarSpace),
    ("tab", Msg::ValIntelStarTab),
];
const INTEL_MATCH: &[(&str, Msg)] = &[
    ("prefix", Msg::ValIntelMatchPrefix),
    ("contains", Msg::ValIntelMatchContains),
    ("fuzzy", Msg::ValIntelMatchFuzzy),
];

const INTEL_CASE: &[(&str, Msg)] = &[
    ("default", Msg::ValIntelCaseDefault),
    ("upper", Msg::ValIntelCaseUpper),
    ("lower", Msg::ValIntelCaseLower),
    ("match", Msg::ValIntelCaseMatch),
];

/// 검색어 이력 보기 방식(사용자 09-23 "Dropdown 기본 · Flat은 상자 안 ↑/↓").
const HISTORY_VIEW: &[(&str, Msg)] = &[
    ("dropdown", Msg::ValHistoryViewDropdown),
    ("flat", Msg::ValHistoryViewFlat),
];

const RAINBOW_MATCH: &[(&str, Msg)] = &[
    ("off", Msg::ValRainbowMatchOff),
    ("near", Msg::ValRainbowMatchNear),
    ("always", Msg::ValRainbowMatchAlways),
];

const WS_OPTS: &[(&str, Msg)] = &[
    ("none", Msg::ValWsNone),
    ("selection", Msg::ValWsSelection),
    ("all", Msg::ValWsAll),
];

const WINDOW_FOCUS_OPTS: &[(&str, Msg)] = &[
    ("group", Msg::ValFocusGroup),
    ("single", Msg::ValFocusSingle),
];

const RUN_AFTER_OPTS: &[(&str, Msg)] = &[
    ("stay", Msg::ValRunStay),
    ("next_ok", Msg::ValRunNextOk),
    ("next_always", Msg::ValRunNextAlways),
];
const KEY_PRESET_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValKeyAuto),
    ("windows", Msg::ValKeyWindows),
    ("macos", Msg::ValKeyMacos),
    ("linux", Msg::ValKeyLinux),
];
const LOG_FORMAT_OPTS: &[(&str, Msg)] = &[
    ("raw", Msg::ValRaw),
    ("markdown", Msg::ValMarkdown),
    ("grid", Msg::ValGrid),
    ("compact", Msg::ValLogCompact),
    ("jsonl", Msg::ValLogJsonl),
    ("csv", Msg::ValFmtCsv),
    ("tsv", Msg::ValFmtTsv),
    ("template", Msg::ValLogTemplate),
];
/// `grid.copy_null`(사용자 11-19): 그리드 복사 때 null 셀 — 공백 · 보이는 대로(`grid.null_text`) · 글자 NULL.
const COPY_NULL_OPTS: &[(&str, Msg)] = &[
    ("blank", Msg::ValCopyNullBlank),
    ("shown", Msg::ValCopyNullShown),
    ("null", Msg::ValCopyNullNull),
];
const EXT_CHANGE_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValExtAuto),
    ("ask", Msg::ValExtAsk),
    ("off", Msg::ValExtOff),
];
const EXT_CHECK_OPTS: &[(&str, Msg)] = &[
    ("focus_poll", Msg::ValExtCheckPoll),
    ("focus", Msg::ValExtCheckFocus),
];
const META_SCOPE_OPTS: &[(&str, Msg)] = &[
    ("changed", Msg::ValMetaScopeChanged),
    ("all", Msg::ValMetaScopeAll),
];
const LOG_FILE_FORMAT_OPTS: &[(&str, Msg)] = &[
    ("same", Msg::ValLogSame),
    ("raw", Msg::ValRaw),
    ("markdown", Msg::ValMarkdown),
    ("grid", Msg::ValGrid),
    ("compact", Msg::ValLogCompact),
    ("jsonl", Msg::ValLogJsonl),
    ("csv", Msg::ValFmtCsv),
    ("tsv", Msg::ValFmtTsv),
    ("template", Msg::ValLogTemplate),
];

/// Oracle 실행 중 로그 소스(T-71 · docs/32 §2).
const LIVE_SOURCE_OPTS: &[(&str, Msg)] = &[
    ("off", Msg::ValLiveOff),
    ("session", Msg::ValLiveSession),
    ("table", Msg::ValLiveTable),
    ("pipe", Msg::ValLivePipe),
];

/// `settings.json` 편집기(외부 = OS의 .json 연결 프로그램 · 내장 = 편집기 탭 · T-76).
const JSON_EDITOR_OPTS: &[(&str, Msg)] = &[
    ("external", Msg::ValJsonExternal),
    ("builtin", Msg::ValJsonBuiltin),
];

/// `ui.animations`(docs/39 §3-4) — auto = OS "동작 줄이기"를 따른다.
const ANIM_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValAnimAuto),
    ("on", Msg::ValAnimOn),
    ("off", Msg::ValAnimOff),
];

/// 한글 조합 방식(T-139 · 09-20): auto = macOS + 한글 입력 소스면 앱 조합 · 그 밖은 시스템 IME.
const HANGUL_COMPOSE_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::OptHangulAuto),
    ("system", Msg::OptHangulSystem),
    ("app", Msg::OptHangulApp),
];

/// `SELECT … INTO` 행 수 정책(D-139).
/// 변수 안의 변수 확장 시점(docs/63 §9 · 09-22): 대입 시(기본 · SQL*Plus) / 사용 시(재귀 · SQL Workbench/J).
const VARS_EXPAND_OPTS: &[(&str, Msg)] =
    &[("assign", Msg::OptExpandAssign), ("use", Msg::OptExpandUse)];

const SCRIPT_DEFINE_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::OptDefineAuto),
    ("on", Msg::OptDefineOn),
    ("off", Msg::OptDefineOff),
];

const VARS_INTO_OPTS: &[(&str, Msg)] =
    &[("oracle", Msg::OptIntoOracle), ("first", Msg::OptIntoFirst)];

/// 값 없는 바인드·미정의 치환 변수(D-137 · docs/63 V3).
const VARS_UNDECLARED_OPTS: &[(&str, Msg)] = &[
    ("prompt", Msg::OptVarsPrompt),
    ("auto", Msg::OptVarsAuto),
    ("error", Msg::OptVarsError),
];

/// macOS 화면 내보내기(T-147 · docs/62 §2).
const LINUX_BACKEND_OPTS: &[(&str, Msg)] = &[
    ("x11", Msg::OptLinuxBackendX11),
    ("wayland", Msg::OptLinuxBackendWayland),
    ("auto", Msg::OptLinuxBackendAuto),
];

const MAC_PRESENT_OPTS: &[(&str, Msg)] = &[
    ("iosurface", Msg::OptMacPresentLayer),
    ("softbuffer", Msg::OptMacPresentSoft),
];

/// 아웃라인 정렬(T-423 · 10-25): 파일 순 · 이름순(형제끼리) · 종류별(종류 순 묶음 → 이름 · DataGrip "Group by type"에 해당).
const OUTLINE_SORT_OPTS: &[(&str, Msg)] = &[
    ("position", Msg::ValOutlineSortPosition),
    ("name", Msg::ValOutlineSortName),
    ("kind", Msg::ValOutlineSortKind),
];

/// ★ D-448(11-03 · 사용자): 결과 내보내기 형식 — 코드 = 파일 확장자(그리드 우클릭 ▸ 파일로 내보내기 하위 메뉴 · 저장 창 형식 콤보 · 설정
///   `export.format` 선택지가 **이 표 하나**). 라벨은 셋이 같이 쓴다.
pub const EXPORT_FORMAT_OPTS: &[(&str, Msg)] = &[
    ("xlsx", Msg::ExpFmtXlsx),
    ("csv", Msg::ExpFmtCsv),
    ("tsv", Msg::ExpFmtTsv),
    ("json", Msg::ExpFmtJson),
    ("jsonl", Msg::ExpFmtJsonl),
    ("sql", Msg::ExpFmtSql),
    ("parquet", Msg::ExpFmtParquet),
];

/// ★ D-448(11-04 · 사용자): 결과 내보내기 원천 — `requery` = 원본 질의 재실행 스트리밍(기본 · 완전) · `fetched` = 그리드에 있는 행을 화면 그대로.
const EXPORT_SOURCE_OPTS: &[(&str, Msg)] = &[
    ("requery", Msg::ValExportRequery),
    ("fetched", Msg::ValExportFetched),
];

/// ★ D-452(11-04 · T-8 가져오기): 변환·적재 실패 처리.
const IMPORT_ON_ERROR_OPTS: &[(&str, Msg)] =
    &[("stop", Msg::ValImportStop), ("skip", Msg::ValImportSkip)];

const THEME_OPTS: &[(&str, Msg)] = &[
    ("system", Msg::ValSystem),
    ("light", Msg::ValLight),
    ("dark", Msg::ValDark),
];

/// ★ T-78(11-05 · D-380 · docs/35 §4): 구문 색 프리셋.
const COLOR_PRESET_OPTS: &[(&str, Msg)] = &[
    ("nexa", Msg::ValPresetNexa),
    ("dbeaver", Msg::ValPresetDbeaver),
    ("golden", Msg::ValPresetGolden),
];

/// 추가 페치 방식(docs/43 D-70 · T-48a).
const FETCH_MODE_OPTS: &[(&str, Msg)] = &[
    ("cursor", Msg::ValFetchCursor),
    ("offset", Msg::ValFetchOffset),
    ("off", Msg::ValFetchOff),
];

/// 화면 언어 값 "OS 표시 언어를 따른다"(사용자 10-04 · nexa-dir3과 같은 값) — 기본값. 실제 언어는 [`Settings::lang`]이 푼다.
pub const LANG_SYSTEM: &str = "system";

/// ★ 설정 레지스트리 — 단일 원천. 새 설정 = 여기 한 줄 + `Msg` 라벨/설명 2줄.
pub const REGISTRY: &[Entry] = &[
    Entry {
        key: "ui.lang",
        cat: Msg::CatAppearance,
        label: Msg::LblLang,
        desc: Msg::DescLang,
        kind: SettingKind::Lang,
        default: LANG_SYSTEM,
    },
    Entry {
        key: "ui.theme",
        cat: Msg::CatAppearance,
        label: Msg::LblTheme,
        desc: Msg::DescTheme,
        kind: SettingKind::Choice(THEME_OPTS),
        default: "system",
    },
    Entry {
        key: "ui.scrollbars",
        cat: Msg::CatAppearance,
        label: Msg::LblScrollbars,
        desc: Msg::DescScrollbars,
        kind: SettingKind::Choice(SCROLLBAR_OPTS),
        default: "auto",
    },
    Entry {
        key: "ui.menu_font_size",
        cat: Msg::CatAppearance,
        label: Msg::LblMenuFontSize,
        desc: Msg::DescMenuFontSize,
        kind: SettingKind::Size { min: 10, max: 32 },
        default: "17",
    },
    Entry {
        key: "ui.font_face",
        cat: Msg::CatAppearance,
        label: Msg::LblUiFontFace,
        desc: Msg::DescUiFontFace,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ui.text_contrast",
        cat: Msg::CatAppearance,
        label: Msg::LblTextContrast,
        desc: Msg::DescTextContrast,
        kind: SettingKind::Int { min: 100, max: 250 },
        default: "140",
    },
    Entry {
        key: "ui.text_weight",
        cat: Msg::CatAppearance,
        label: Msg::LblTextWeight,
        desc: Msg::DescTextWeight,
        kind: SettingKind::Int { min: 0, max: 60 },
        default: "25",
    },
    Entry {
        key: "ui.text_gdi",
        cat: Msg::CatAppearance,
        label: Msg::LblTextGdi,
        desc: Msg::DescTextGdi,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.text_hint",
        cat: Msg::CatAppearance,
        label: Msg::LblTextHint,
        desc: Msg::DescTextHint,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.text_snap",
        cat: Msg::CatAppearance,
        label: Msg::LblTextSnap,
        desc: Msg::DescTextSnap,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-11 셰이핑 스파이크(D-383 · 10-29): UI 텍스트(라벨·메뉴·대화상자)만 rustybuzz 배치 · 기본 끔 · A/B 측정용.
    Entry {
        key: "ui.text_shaping",
        cat: Msg::CatAppearance,
        label: Msg::LblTextShaping,
        desc: Msg::DescTextShaping,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ui.font_size",
        // 기본 14 → 15 · 편집기 14 → 16 · 그리드 15 신설 — Golden 기준 가독성(사용자 09-15 "폰트가 너무 작다").
        cat: Msg::CatAppearance,
        label: Msg::LblUiFontSize,
        desc: Msg::DescUiFontSize,
        kind: SettingKind::Size { min: 8, max: 40 },
        default: "15",
    },
    Entry {
        key: "editor.line_numbers",
        cat: Msg::CatEditor,
        label: Msg::LblEditorLineNumbers,
        desc: Msg::DescEditorLineNumbers,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.copy_rich",
        cat: Msg::CatEditor,
        label: Msg::LblCopyRich,
        desc: Msg::DescCopyRich,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-60(a)(11-04 · D-446): 잘라내기도 서식을 함께(기본 끔 · 잘라내기는 보통 편집기 안에서 옮기는 일이라 텍스트가 안전).
    Entry {
        key: "editor.cut_rich",
        cat: Msg::CatEditor,
        label: Msg::LblCutRich,
        desc: Msg::DescCutRich,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "editor.tab_size",
        cat: Msg::CatEditor,
        label: Msg::LblTabSize,
        desc: Msg::DescTabSize,
        kind: SettingKind::Int { min: 1, max: 8 },
        default: "4",
    },
    Entry {
        key: "editor.indent_spaces",
        cat: Msg::CatEditor,
        label: Msg::LblIndentSpaces,
        desc: Msg::DescIndentSpaces,
        kind: SettingKind::Bool,
        // 기본 off = Tab 키가 **탭 문자**(폭 4 = `editor.tab_size`) — 사용자 확정 09-16(이전 on = 공백).
        default: "off",
    },
    // ★ T-69 잔여(10-30 · docs/31 §40): 파일을 열 때 버퍼에서 들여쓰기를 감지해 **현재 탭 계층**에만 넣는다(디스크 설정은 그대로).
    Entry {
        key: "editor.detect_indent",
        cat: Msg::CatEditor,
        label: Msg::LblDetectIndent,
        desc: Msg::DescDetectIndent,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.tab_stops",
        cat: Msg::CatEditor,
        label: Msg::LblTabStops,
        desc: Msg::DescTabStops,
        kind: SettingKind::Choice(TAB_STOPS_OPTS),
        // 기본 = 정지점(Golden/Sublime/VS Code 관례 · 사용자 09-16) · fixed = 종전 절대 4칸.
        default: "stop",
    },
    // ── Auto indent(docs/49 · 사용자 09-17): Sublime 변수 4 + 규칙 세트.
    Entry {
        key: "editor.auto_indent",
        cat: Msg::CatEditor,
        label: Msg::LblAutoIndent,
        desc: Msg::DescAutoIndent,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.smart_indent",
        cat: Msg::CatEditor,
        label: Msg::LblSmartIndent,
        desc: Msg::DescSmartIndent,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.indent_rules",
        cat: Msg::CatEditor,
        label: Msg::LblIndentRules,
        desc: Msg::DescIndentRules,
        kind: SettingKind::Choice(INDENT_RULES_OPTS),
        default: "sql",
    },
    Entry {
        key: "editor.indent_to_bracket",
        cat: Msg::CatEditor,
        label: Msg::LblIndentToBracket,
        desc: Msg::DescIndentToBracket,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "editor.trim_auto_whitespace",
        cat: Msg::CatEditor,
        label: Msg::LblTrimAutoWs,
        desc: Msg::DescTrimAutoWs,
        kind: SettingKind::Bool,
        default: "on",
    },
    // 괄호·인용부호 자동 닫기(사용자 09-19): **편집 코어 기능**이지 Rainbow Pairs 확장 기능이 아니다 — 확장 분류의 옛 키
    //   `ext.rainbow_pairs.auto_close`는 없앴다(그 분류는 확장이 꺼지면 숨고, 꺼진 상태 기본값이 켜짐이라 끌 방법이 없었다).
    Entry {
        key: "editor.auto_close_pairs",
        cat: Msg::CatEditor,
        label: Msg::LblAutoClosePairs,
        desc: Msg::DescAutoClosePairs,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ── 쌍 강조(편집 코어 · 사용자 09-23 "Rainbow 확장이 아니라 기본 기능 설정으로 · 강조 대상을 지정해서"): 종류 목록 ·
    //    문자열 안 · 현재 쌍 강조. Rainbow Pairs 확장은 색만 든다(`ext.rainbow_pairs.*`). 자동 닫기도 같은 종류 목록을 따른다.
    Entry {
        key: "editor.pair_kinds",
        cat: Msg::CatEditor,
        label: Msg::LblPairKinds,
        desc: Msg::DescPairKinds,
        kind: SettingKind::Text,
        default: "() [] {} \"\" '' ``",
    },
    Entry {
        key: "editor.pair_in_strings",
        cat: Msg::CatEditor,
        label: Msg::LblPairInStrings,
        desc: Msg::DescPairInStrings,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.pair_match",
        cat: Msg::CatEditor,
        label: Msg::LblRainbowMatch,
        desc: Msg::DescRainbowMatch,
        kind: SettingKind::Choice(RAINBOW_MATCH),
        default: "near",
    },
    // ── CLI 표 출력(사용자 09-16 · 터미널 폭에서 표가 접혀 깨짐) — `nsql config set cli.width 160` · 1회성은 `--width`.
    Entry {
        key: "cli.width",
        cat: Msg::CatCli,
        label: Msg::LblCliWidth,
        desc: Msg::DescCliWidth,
        kind: SettingKind::Int { min: 0, max: 10000 },
        default: "0",
    },
    Entry {
        key: "cli.max_col_width",
        cat: Msg::CatCli,
        label: Msg::LblCliMaxColWidth,
        desc: Msg::DescCliMaxColWidth,
        kind: SettingKind::Int { min: 0, max: 10000 },
        default: "60",
    },
    Entry {
        key: "cli.overflow",
        cat: Msg::CatCli,
        label: Msg::LblCliOverflow,
        desc: Msg::DescCliOverflow,
        kind: SettingKind::Choice(OVERFLOW_OPTS),
        // 기본 none(사용자 09-16 확정: 종전처럼 한 줄 · 편집기에 붙여 넣으면 정렬) · wrap은 선택.
        default: "none",
    },
    // ── 생성 SQL(UPDATE/DELETE/MERGE 등)의 유일성 기준(docs/41 · 사용자 09-16) — GUI Copy SQL · CLI -f sql:* 공통.
    Entry {
        key: "grid.key_mode",
        cat: Msg::CatGrid,
        label: Msg::LblSqlKeyMode,
        desc: Msg::DescSqlKeyMode,
        kind: SettingKind::Choice(KEY_MODE_OPTS),
        default: "pk",
    },
    Entry {
        key: "cli.format",
        cat: Msg::CatCli,
        label: Msg::LblCliFormat,
        desc: Msg::DescCliFormat,
        kind: SettingKind::Choice(CLI_FORMAT_OPTS),
        default: "grid",
    },
    Entry {
        key: "cli.null_text",
        cat: Msg::CatCli,
        label: Msg::LblCliNullText,
        desc: Msg::DescCliNullText,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.rulers",
        cat: Msg::CatEditor,
        label: Msg::LblRulers,
        desc: Msg::DescRulers,
        kind: SettingKind::Text,
        default: "80",
    },
    Entry {
        key: "editor.rulers_show",
        cat: Msg::CatEditor,
        label: Msg::LblRulersShow,
        desc: Msg::DescRulersShow,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.ruler_color",
        cat: Msg::CatEditor,
        label: Msg::LblRulerColor,
        desc: Msg::DescRulerColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.tab_accent_color",
        cat: Msg::CatTabs,
        label: Msg::LblEditorTabAccent,
        desc: Msg::DescEditorTabAccent,
        kind: SettingKind::Text,
        default: "#E8962E",
    },
    Entry {
        key: "editor.ruler_alpha",
        cat: Msg::CatEditor,
        label: Msg::LblRulerAlpha,
        desc: Msg::DescRulerAlpha,
        kind: SettingKind::Int { min: 5, max: 100 },
        default: "45",
    },
    Entry {
        key: "editor.text_pad_left",
        cat: Msg::CatEditor,
        label: Msg::LblTextPadLeft,
        desc: Msg::DescTextPadLeft,
        kind: SettingKind::Int { min: 0, max: 32 },
        default: "3",
    },
    Entry {
        key: "editor.column_select",
        cat: Msg::CatEditor,
        label: Msg::LblColumnSelect,
        desc: Msg::DescColumnSelect,
        kind: SettingKind::Choice(COLUMN_SELECT),
        default: "auto",
    },
    Entry {
        key: "editor.highlight_selection",
        cat: Msg::CatEditor,
        label: Msg::LblHighlightSel,
        desc: Msg::DescHighlightSel,
        // 종전 Bool(on/off) → 범위 선택(T-593): 옛 값 on = multiline([`VALUE_ALIASES`] · 파일은 다시 쓰지 않는다).
        kind: SettingKind::Choice(HL_SEL_OPTS),
        default: "multiline",
    },
    // 줄 변경 표시(사용자 09-17): 저장 기준선 대비 수정(warn)·추가(ok)·삭제 쐐기(danger)를 줄번호 오른쪽 띠에. 향상 모드는 끈다.
    Entry {
        key: "editor.diff_marks",
        cat: Msg::CatEditor,
        label: Msg::LblDiffMarks,
        desc: Msg::DescDiffMarks,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ git 거터 띠(docs/19 §2 M3 일부 · C-1 · 11-06): HEAD 본문(`gitstat`) 대비 변경 줄을 저장 띠 오른쪽 둘째 띠에 · `git.next_hunk`/`prev`.
    Entry {
        key: "editor.git_gutter",
        cat: Msg::CatEditor,
        label: Msg::LblGitGutter,
        desc: Msg::DescGitGutter,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ git 덩어리 diff 팝업(C-1 후속 · 11-10): 거터 git 띠 클릭 → HEAD ↔ 작업본 2-pane 팝업 · 문맥 줄 수.
    Entry {
        key: "editor.git_popup",
        cat: Msg::CatEditor,
        label: Msg::LblGitPopup,
        desc: Msg::DescGitPopup,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.git_context",
        cat: Msg::CatEditor,
        label: Msg::LblGitContext,
        desc: Msg::DescGitContext,
        kind: SettingKind::Int { min: 0, max: 10 },
        default: "3",
    },
    // 확장 매니저(사용자 09-17 · docs/50 §10 · Sublime Package Control 방식): 저장소 목록 · 끈 확장 목록.
    Entry {
        key: "extensions.enabled",
        cat: Msg::CatExtManager,
        label: Msg::LblExtEnabled,
        desc: Msg::DescExtEnabled,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "extensions.default_repository",
        cat: Msg::CatExtManager,
        label: Msg::LblExtDefaultRepo,
        desc: Msg::DescExtDefaultRepo,
        kind: SettingKind::Text,
        default: "https://raw.githubusercontent.com/SosomLab/nexa-sql/main/extensions",
    },
    Entry {
        key: "extensions.repositories",
        cat: Msg::CatExtManager,
        label: Msg::LblExtRepositories,
        desc: Msg::DescExtRepositories,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 개발 폴더(146차 10-27 · docs/75 §9 ③): 이 폴더의 `*.wasm`을 설치 없이 로드(매니저 설치본과 같은 id면 개발 판이 앞선다).
    Entry {
        key: "extensions.dev_dir",
        cat: Msg::CatExtManager,
        label: Msg::LblExtDevDir,
        desc: Msg::DescExtDevDir,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 개발 폴더 핫 리로드(T-166 · 11-05 · 39 §3): 메인 창으로 돌아올 때 dev_dir의 *.wasm 수정 시각을 보고 바뀐 것만 다시 올린다(배경 감시 없음).
    Entry {
        key: "extensions.dev_reload",
        cat: Msg::CatExtManager,
        label: Msg::LblExtDevReload,
        desc: Msg::DescExtDevReload,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 상태 있는 확장(길 A · 154차 · 39 §3): 보존 인스턴스 유휴 회수 초(0 = 안 버림) · 기본 300 · HIDDEN.
    Entry {
        key: "extensions.stateful_idle_secs",
        cat: Msg::CatExtManager,
        label: Msg::LblExtStatefulIdle,
        desc: Msg::DescExtStatefulIdle,
        kind: SettingKind::Int {
            min: 0,
            max: 86_400,
        },
        default: "300",
    },
    // ★ 확장 사건 배달(154차-b · 39 §3): 마스터 스위치 · 편집 사건 디바운스(ms · 10초 이하 = ms 규칙).
    Entry {
        key: "extensions.events",
        cat: Msg::CatExtManager,
        label: Msg::LblExtEvents,
        desc: Msg::DescExtEvents,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "extensions.event_debounce_ms",
        cat: Msg::CatExtManager,
        label: Msg::LblExtEventDebounce,
        desc: Msg::DescExtEventDebounce,
        kind: SettingKind::Int { min: 0, max: 5_000 },
        default: "100",
    },
    // ★ 확장 장식(T-166 ② · docs/131 · 39 §3): 끄기 · 확장 하나가 한 문서에 둘 수 있는 범위 수.
    Entry {
        key: "extensions.decorations",
        cat: Msg::CatExtManager,
        label: nsql_i18n::area::SetExtMsg::LblExtDecorations.msg(),
        desc: nsql_i18n::area::SetExtMsg::DescExtDecorations.msg(),
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "extensions.decoration_max",
        cat: Msg::CatExtManager,
        label: nsql_i18n::area::SetExtMsg::LblExtDecorationMax.msg(),
        desc: nsql_i18n::area::SetExtMsg::DescExtDecorationMax.msg(),
        kind: SettingKind::Int {
            min: 0,
            max: 20_000,
        },
        default: "5000",
    },
    // ★ 확장 사건 처리기 한 번의 실행 한도(T-587 · D-611 ④ · 39 §3): 큰 문서에서 장식이 건너뛰어질 때 올린다.
    Entry {
        key: "extensions.event_fuel",
        cat: Msg::CatExtManager,
        label: nsql_i18n::area::SetExtMsg::LblExtEventFuel.msg(),
        desc: nsql_i18n::area::SetExtMsg::DescExtEventFuel.msg(),
        kind: SettingKind::Int {
            min: 1_000_000,
            max: 200_000_000,
        },
        default: "20000000",
    },
    // ★ 큰 문서에서는 확장에 보이는 범위만 알려 준다(T-587 · 39 §3): 이 글자 수 이상이면 범위 + `view` 사건 · 0 = 끔.
    Entry {
        key: "extensions.view_chars",
        cat: Msg::CatExtManager,
        label: nsql_i18n::area::SetExtMsg::LblExtViewChars.msg(),
        desc: nsql_i18n::area::SetExtMsg::DescExtViewChars.msg(),
        kind: SettingKind::Int {
            min: 0,
            max: 1_048_576,
        },
        default: "30000",
    },
    Entry {
        key: "extensions.disabled",
        cat: Msg::CatExtManager,
        label: Msg::LblExtDisabled,
        desc: Msg::DescExtDisabled,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 확장 뷰 탭의 세션 표식(사용자 10-07 "확장은 서버 연결이 필요 없다") — 기본 숨김 · 고급.
    Entry {
        key: "extensions.tab_badge",
        cat: Msg::CatExtManager,
        label: Msg::LblExtTabBadge,
        desc: Msg::DescExtTabBadge,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 포맷 프리셋(사용자 10-31 · D-431 · 95 §24): Basic 옵션 묶음을 한 번에 — 값 = 지금 `format.*` 스타일 키와 전부 일치하는 내장 프리셋
    //   이름(없으면 `custom`) · 고르면 호스트가 그 프리셋의 키 값을 **복사**(되돌리기 토스트 5초) · 내장 = default(레지스트리 기본값) · kiros33 · river.
    Entry {
        key: "format.preset",
        cat: Msg::CatFormat,
        label: Msg::LblFmtPreset,
        desc: Msg::DescFmtPreset,
        kind: SettingKind::Choice(FMT_PRESET_OPTS),
        default: "default",
    },
    // ★ SQL 포맷(docs/95 · 사용자 09-28): 기본 포맷터 + Basic·확장 공용 옵션(`format.*`).
    Entry {
        key: "format.default",
        cat: Msg::CatFormat,
        label: Msg::LblFmtDefault,
        desc: Msg::DescFmtDefault,
        kind: SettingKind::Text,
        default: "basic",
    },
    // 문서 전체 포맷 상한(사용자 09-30 · 72 §2): 넘거나 큰 파일 모드 = 선택·캐럿 문장(앞뒤 256 KB 창)만 · 0 = 무제한.
    Entry {
        key: "format.max_kb",
        cat: Msg::CatFormat,
        label: Msg::LblFmtMaxKb,
        desc: Msg::DescFmtMaxKb,
        kind: SettingKind::Int {
            min: 0,
            max: 1_048_576,
        },
        default: "1024",
    },
    Entry {
        key: "format.indent",
        cat: Msg::CatFormat,
        label: Msg::LblFmtIndent,
        desc: Msg::DescFmtIndent,
        kind: SettingKind::Choice(FMT_INDENT_OPTS),
        // ★ 기본 = 활성 탭 설정(상태줄 탭 크기/공백 · 사용자 09-29 · 옛 `format.indent_from_tab`은 이주로 흡수).
        default: "editor",
    },
    Entry {
        key: "format.indent_width",
        cat: Msg::CatFormat,
        label: Msg::LblFmtIndentWidth,
        desc: Msg::DescFmtIndentWidth,
        kind: SettingKind::Choice(FMT_WIDTH_OPTS),
        default: "editor",
    },
    Entry {
        key: "format.keyword_case",
        cat: Msg::CatFormat,
        label: Msg::LblFmtKeywordCase,
        desc: Msg::DescFmtKeywordCase,
        kind: SettingKind::Choice(FMT_CASE_OPTS),
        default: "upper",
    },
    Entry {
        key: "format.identifier_case",
        cat: Msg::CatFormat,
        label: Msg::LblFmtIdentifierCase,
        desc: Msg::DescFmtIdentifierCase,
        kind: SettingKind::Choice(FMT_CASE_OPTS),
        default: "keep",
    },
    Entry {
        key: "format.table_alias_case",
        cat: Msg::CatFormat,
        label: Msg::LblFmtTableAliasCase,
        desc: Msg::DescFmtTableAliasCase,
        kind: SettingKind::Choice(FMT_CASE_OPTS),
        default: "keep",
    },
    Entry {
        key: "format.function_case",
        cat: Msg::CatFormat,
        label: Msg::LblFmtFunctionCase,
        desc: Msg::DescFmtFunctionCase,
        kind: SettingKind::Choice(FMT_CASE_OPTS),
        default: "keep",
    },
    // ★ T-255(10-30 사용자 "Basic 옵션으로" · 10-31 구현 · 95 §10): 절 배치 — standard(지금) / river(절 키워드 오른쪽 맞춤 · 첫 항목 같은 줄 ·
    //   AND/OR·JOIN·ON 강 맞춤 · 서브쿼리는 자기 강 · INSERT/MERGE는 standard 그대로 · 강 줄은 공백 들여쓰기).
    Entry {
        key: "format.indent_style",
        cat: Msg::CatFormat,
        label: Msg::LblFmtIndentStyle,
        desc: Msg::DescFmtIndentStyle,
        kind: SettingKind::Choice(FMT_INDENT_STYLE_OPTS),
        default: "standard",
    },
    // ★ T-255 2단계(95 §11): PL/SQL 블록(DECLARE/BEGIN · CREATE PROCEDURE/FUNCTION/PACKAGE/TRIGGER/TYPE) — off = 원문 통과(기본 · 소스를
    //   망가뜨리면 안 되는 영역) · indent = 줄바꿈은 두고 줄 앞 공백만 구조 깊이로(판정 실패 = 원문).
    Entry {
        key: "format.plsql",
        cat: Msg::CatFormat,
        label: Msg::LblFmtPlsql,
        desc: Msg::DescFmtPlsql,
        kind: SettingKind::Choice(FMT_PLSQL_OPTS),
        default: "off",
    },
    // ★ D-433(11-01 · T-255): T-SQL BEGIN 없는 IF 본문 범위 — next = 다음 한 문장(의미 보존) · block = 원문 들여쓰기를 따라.
    Entry {
        key: "format.tsql_if_body",
        cat: Msg::CatFormat,
        label: Msg::LblFmtTsqlIfBody,
        desc: Msg::DescFmtTsqlIfBody,
        kind: SettingKind::Choice(FMT_TSQL_IF_BODY_OPTS),
        default: "next",
    },
    Entry {
        key: "format.comma",
        cat: Msg::CatFormat,
        label: Msg::LblFmtComma,
        desc: Msg::DescFmtComma,
        kind: SettingKind::Choice(FMT_COMMA_OPTS),
        // ★ Basic 기본 = DBeaver 일반형(콤마 뒤 · 사용자 09-29 "내 기준은 kiros33 포맷터에서").
        default: "trailing",
    },
    Entry {
        key: "format.comma_gap",
        cat: Msg::CatFormat,
        label: Msg::LblFmtCommaGap,
        desc: Msg::DescFmtCommaGap,
        kind: SettingKind::Choice(FMT_GAP_OPTS),
        default: "space",
    },
    Entry {
        key: "format.logical_newline",
        cat: Msg::CatFormat,
        label: Msg::LblFmtLogicalNewline,
        desc: Msg::DescFmtLogicalNewline,
        kind: SettingKind::Choice(FMT_LOGICAL_OPTS),
        default: "before",
    },
    Entry {
        key: "format.logical_gap",
        cat: Msg::CatFormat,
        label: Msg::LblFmtLogicalGap,
        desc: Msg::DescFmtLogicalGap,
        kind: SettingKind::Choice(FMT_GAP_OPTS),
        default: "space",
    },
    Entry {
        key: "format.where_seed",
        cat: Msg::CatFormat,
        label: Msg::LblFmtWhereSeed,
        desc: Msg::DescFmtWhereSeed,
        kind: SettingKind::Bool,
        default: "off",
    },
    // 사용자 09-29: 시드 구분(공백/탭) · 조건 줄 위치(한 단계 안 / 같은 열).
    Entry {
        key: "format.seed_gap",
        cat: Msg::CatFormat,
        label: Msg::LblFmtSeedGap,
        desc: Msg::DescFmtSeedGap,
        kind: SettingKind::Choice(FMT_GAP_OPTS),
        default: "space",
    },
    Entry {
        key: "format.cond_indent",
        cat: Msg::CatFormat,
        label: Msg::LblFmtCondIndent,
        desc: Msg::DescFmtCondIndent,
        kind: SettingKind::Choice(FMT_COND_INDENT_OPTS),
        default: "indent",
    },
    Entry {
        key: "format.list_style",
        cat: Msg::CatFormat,
        label: Msg::LblFmtListStyle,
        desc: Msg::DescFmtListStyle,
        kind: SettingKind::Choice(FMT_LIST_OPTS),
        default: "multi",
    },
    Entry {
        key: "format.line_width",
        cat: Msg::CatFormat,
        label: Msg::LblFmtLineWidth,
        desc: Msg::DescFmtLineWidth,
        kind: SettingKind::Int { min: 40, max: 400 },
        default: "120",
    },
    Entry {
        key: "format.case_inline_max",
        cat: Msg::CatFormat,
        label: Msg::LblFmtCaseInlineMax,
        desc: Msg::DescFmtCaseInlineMax,
        kind: SettingKind::Int { min: 20, max: 400 },
        default: "120",
    },
    Entry {
        key: "format.operator_spaces",
        cat: Msg::CatFormat,
        label: Msg::LblFmtOperatorSpaces,
        desc: Msg::DescFmtOperatorSpaces,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "format.operator_gap",
        cat: Msg::CatFormat,
        label: Msg::LblFmtOperatorGap,
        desc: Msg::DescFmtOperatorGap,
        kind: SettingKind::Choice(FMT_GAP_OPTS),
        default: "space",
    },
    Entry {
        key: "format.operator_long_space",
        cat: Msg::CatFormat,
        label: Msg::LblFmtOperatorLongSpace,
        desc: Msg::DescFmtOperatorLongSpace,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "format.column_alias_all",
        cat: Msg::CatFormat,
        label: Msg::LblFmtColumnAliasAll,
        desc: Msg::DescFmtColumnAliasAll,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "format.as_gap",
        cat: Msg::CatFormat,
        label: Msg::LblFmtAsGap,
        desc: Msg::DescFmtAsGap,
        kind: SettingKind::Choice(FMT_GAP_OPTS),
        default: "space",
    },
    Entry {
        key: "format.window_break",
        cat: Msg::CatFormat,
        label: Msg::LblFmtWindowBreak,
        desc: Msg::DescFmtWindowBreak,
        kind: SettingKind::Int { min: 0, max: 400 },
        default: "0",
    },
    Entry {
        key: "format.comment_space",
        cat: Msg::CatFormat,
        label: Msg::LblFmtCommentSpace,
        desc: Msg::DescFmtCommentSpace,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "format.comment_gap",
        cat: Msg::CatFormat,
        label: Msg::LblFmtCommentGap,
        desc: Msg::DescFmtCommentGap,
        kind: SettingKind::Choice(FMT_GAP3_OPTS),
        default: "editor",
    },
    Entry {
        key: "format.column_as",
        cat: Msg::CatFormat,
        label: Msg::LblFmtColumnAs,
        desc: Msg::DescFmtColumnAs,
        kind: SettingKind::Choice(FMT_ALIAS_AS_OPTS),
        default: "keep",
    },
    Entry {
        key: "format.table_as",
        cat: Msg::CatFormat,
        label: Msg::LblFmtTableAs,
        desc: Msg::DescFmtTableAs,
        kind: SettingKind::Choice(FMT_ALIAS_AS_OPTS),
        default: "keep",
    },
    Entry {
        key: "format.join_indent",
        cat: Msg::CatFormat,
        label: Msg::LblFmtJoinIndent,
        desc: Msg::DescFmtJoinIndent,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "format.keep_oneliners",
        cat: Msg::CatFormat,
        label: Msg::LblFmtKeepOneliners,
        desc: Msg::DescFmtKeepOneliners,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "format.stmt_blank_lines",
        cat: Msg::CatFormat,
        label: Msg::LblFmtStmtBlankLines,
        desc: Msg::DescFmtStmtBlankLines,
        kind: SettingKind::Int { min: 0, max: 5 },
        default: "1",
    },
    Entry {
        key: "format.max_blank_lines",
        cat: Msg::CatFormat,
        label: Msg::LblFmtMaxBlankLines,
        desc: Msg::DescFmtMaxBlankLines,
        kind: SettingKind::Int { min: 0, max: 10 },
        default: "2",
    },
    Entry {
        key: "format.newline",
        cat: Msg::CatFormat,
        label: Msg::LblFmtNewline,
        desc: Msg::DescFmtNewline,
        kind: SettingKind::Choice(FMT_NEWLINE_OPTS),
        default: "keep",
    },
    Entry {
        key: "format.final_newline",
        cat: Msg::CatFormat,
        label: Msg::LblFmtFinalNewline,
        desc: Msg::DescFmtFinalNewline,
        kind: SettingKind::Bool,
        default: "on",
    },
    // T-255(09-29): 괄호 그룹 시드 · 별칭 자동 부여 · 방언 치환.
    Entry {
        key: "format.paren_seed",
        cat: Msg::CatFormat,
        label: Msg::LblFmtParenSeed,
        desc: Msg::DescFmtParenSeed,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "format.auto_alias",
        cat: Msg::CatFormat,
        label: Msg::LblFmtAutoAlias,
        desc: Msg::DescFmtAutoAlias,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "format.dialect_target",
        cat: Msg::CatFormat,
        label: Msg::LblFmtDialectTarget,
        desc: Msg::DescFmtDialectTarget,
        kind: SettingKind::Choice(FMT_DIALECT_OPTS),
        default: "none",
    },
    Entry {
        key: "format.semicolon_newline",
        cat: Msg::CatFormat,
        label: Msg::LblFmtSemicolonNewline,
        desc: Msg::DescFmtSemicolonNewline,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ Ctrl 객체 하이퍼링크 + 설명 툴팁(`objlink.*` · docs/96 · T-256 · 사용자 09-29): Ctrl(⌘)을 누르는 동안 SQL의
    //   테이블·컬럼·루틴 참조를 링크로 · 커서 아래 링크의 코멘트 툴팁 · 좌클릭 = 설명 복사 · 우클릭 = 메뉴.
    //   향상 모드(`perf::BOOST`)는 `objlink.enabled`를 끈다 · 큰 파일 모드(L1+)와 `objlink.max_kb` 초과는 자동 끔.
    // ★ Ctrl 키 분류(10-20 · D-313 · 사용자 "Ctrl 관련 기능을 별도 설정으로 분리해서 관리"): Ctrl(macOS ⌘)을 누른 상태의 클릭 셋 +
    //   Ctrl 홀드 줄 끝 라벨 6키(종전 editor.*/bookmark.* · RENAMED). 링크 자체(판정·밑줄·툴팁·카드)는 그대로 "객체 링크" 분류.
    Entry {
        key: "ctrl.click",
        cat: Msg::CatCtrl,
        label: Msg::LblCtrlClick,
        desc: Msg::DescCtrlClick,
        kind: SettingKind::Choice(CTRL_CLICK_OPTS),
        default: "caret",
    },
    Entry {
        key: "ctrl.right_click",
        cat: Msg::CatCtrl,
        label: Msg::LblCtrlRightClick,
        desc: Msg::DescCtrlRightClick,
        kind: SettingKind::Choice(CTRL_RCLICK_OPTS),
        default: "editor",
    },
    Entry {
        key: "ctrl.shift_click",
        cat: Msg::CatCtrl,
        label: Msg::LblCtrlShiftClick,
        desc: Msg::DescCtrlShiftClick,
        kind: SettingKind::Choice(CTRL_SHIFT_OPTS),
        default: "name_desc",
    },
    Entry {
        key: "objlink.enabled",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkEnabled,
        desc: Msg::DescObjLinkEnabled,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "objlink.display",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkDisplay,
        desc: Msg::DescObjLinkDisplay,
        kind: SettingKind::Choice(OBJLINK_DISPLAY_OPTS),
        default: "hover",
    },
    Entry {
        key: "objlink.tooltip",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkTooltip,
        desc: Msg::DescObjLinkTooltip,
        kind: SettingKind::Bool,
        default: "on",
    },
    // hover 카드 동작 버튼(T-179 ③ · 77 §1-3 "요약 + 동작 버튼 두어 개").
    Entry {
        key: "objlink.card_buttons",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkCardButtons,
        desc: Msg::DescObjLinkCardButtons,
        kind: SettingKind::Bool,
        default: "on",
    },
    // 머무름 툴팁(T-179 ③ 첫 걸음 · 77의 `intel.hover_ms` 자리 · 10초 이하 = ms 규칙 94 §6-5).
    Entry {
        key: "objlink.hover_ms",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkHoverMs,
        desc: Msg::DescObjLinkHoverMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "700",
    },
    Entry {
        key: "objlink.tooltip_pos",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkTooltipPos,
        desc: Msg::DescObjLinkTooltipPos,
        kind: SettingKind::Choice(OBJLINK_POS_OPTS),
        default: "top_right",
    },
    Entry {
        key: "objlink.show_schema",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkShowSchema,
        desc: Msg::DescObjLinkShowSchema,
        kind: SettingKind::Bool,
        default: "off",
    },
    // 밑줄 스타일(정상 = 카탈로그에서 확인된 객체 · 미확인 = 현재 연결 메타에 없는 객체 · 사용자 09-29 "밝은 벽돌색").
    Entry {
        key: "objlink.line_color",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkLineColor,
        desc: Msg::DescObjLinkLineColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "objlink.line_width",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkLineWidth,
        desc: Msg::DescObjLinkLineWidth,
        kind: SettingKind::Int { min: 0, max: 4 },
        default: "1",
    },
    Entry {
        key: "objlink.line_style",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkLineStyle,
        desc: Msg::DescObjLinkLineStyle,
        kind: SettingKind::Choice(OBJLINK_LINE_OPTS),
        default: "solid",
    },
    Entry {
        key: "objlink.bad_color",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkBadColor,
        desc: Msg::DescObjLinkBadColor,
        kind: SettingKind::Text,
        default: "#B7472A",
    },
    Entry {
        key: "objlink.bad_width",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkBadWidth,
        desc: Msg::DescObjLinkBadWidth,
        kind: SettingKind::Int { min: 0, max: 4 },
        default: "1",
    },
    Entry {
        key: "objlink.bad_style",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkBadStyle,
        desc: Msg::DescObjLinkBadStyle,
        kind: SettingKind::Choice(OBJLINK_LINE_OPTS),
        default: "wavy",
    },
    Entry {
        key: "objlink.max_kb",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkMaxKb,
        desc: Msg::DescObjLinkMaxKb,
        kind: SettingKind::Int { min: 0, max: 65536 },
        default: "512",
    },
    // ★ Ctrl 홀드 지연(사용자 11-25 "클립보드 복사/붙여넣기 지연이 너무 크다"): Ctrl을 누르는 순간마다 문서 전체를 분석하던 것을
    //   "다른 키 없이 이만큼 누르고 있을 때 · 마우스가 움직이거나 눌릴 때"로 — 단축키(Ctrl+C·V·S…)는 분석을 시작하지 않는다.
    Entry {
        key: "objlink.hold_ms",
        cat: Msg::CatObjLink,
        label: Msg::LblObjLinkHoldMs,
        desc: Msg::DescObjLinkHoldMs,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "150",
    },
    // ★ 확장 "SQL Formatter for kiros33"(`ext.sqlfmt_kiros33.*` · docs/95 §4): Basic이 못 다루는 규칙만.
    Entry {
        key: "ext.sqlfmt_kiros33.strict",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtStrict,
        desc: Msg::DescSqlfmtStrict,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.align_as",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtAlignAs,
        desc: Msg::DescSqlfmtAlignAs,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.align_ops",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtAlignOps,
        desc: Msg::DescSqlfmtAlignOps,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.align_order",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtAlignOrder,
        desc: Msg::DescSqlfmtAlignOrder,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.outlier_chars",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtOutlierChars,
        desc: Msg::DescSqlfmtOutlierChars,
        kind: SettingKind::Int { min: 16, max: 400 },
        default: "40",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.force_as",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtForceAs,
        desc: Msg::DescSqlfmtForceAs,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.window_break",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtWindowBreak,
        desc: Msg::DescSqlfmtWindowBreak,
        kind: SettingKind::Int { min: 0, max: 400 },
        default: "40",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.dup_alias",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtDupAlias,
        desc: Msg::DescSqlfmtDupAlias,
        kind: SettingKind::Choice(SQLFMT_DUP_OPTS),
        default: "numbered",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.and_same_level",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtAndSameLevel,
        desc: Msg::DescSqlfmtAndSameLevel,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.sqlfmt_kiros33.set_op_dashes",
        cat: Msg::CatExtSqlFormatter,
        label: Msg::LblSqlfmtSetOpDashes,
        desc: Msg::DescSqlfmtSetOpDashes,
        kind: SettingKind::Bool,
        default: "on",
    },
    // 레인보우 괄호 플러그인(사용자 09-17 · docs/51 · D-92~95): 첫 in-process 확장 `extensions/rainbow_pairs.rs`(Rainbow Pairs)가 읽는다. 향상 모드는 색을 끈다.
    Entry {
        key: "ext.rainbow_pairs.enabled",
        cat: Msg::CatExtRainbowPairs,
        label: Msg::LblRainbow,
        desc: Msg::DescRainbow,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.rainbow_pairs.unmatched",
        cat: Msg::CatExtRainbowPairs,
        label: Msg::LblRainbowUnmatched,
        desc: Msg::DescRainbowUnmatched,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.rainbow_pairs.colors",
        cat: Msg::CatExtRainbowPairs,
        label: Msg::LblRainbowColors,
        desc: Msg::DescRainbowColors,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ext.rainbow_pairs.contrast_order",
        cat: Msg::CatExtRainbowPairs,
        label: Msg::LblRainbowContrast,
        desc: Msg::DescRainbowContrast,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ext.rainbow_pairs.max_kb",
        cat: Msg::CatExtRainbowPairs,
        label: Msg::LblRainbowMaxKb,
        desc: Msg::DescRainbowMaxKb,
        kind: SettingKind::Int { min: 0, max: 65536 },
        default: "0",
    },
    // 동일 출현 상자 스타일(사용자 09-17): 모양 · 선 색(+알파) · 선 두께 · 배경 색(+알파). 색은 `#RRGGBB[AA]`.
    Entry {
        key: "editor.occurrence_shape",
        cat: Msg::CatEditor,
        label: Msg::LblOccShape,
        desc: Msg::DescOccShape,
        kind: SettingKind::Choice(OCC_SHAPES),
        default: "rect",
    },
    Entry {
        key: "editor.occurrence_line_color",
        cat: Msg::CatEditor,
        label: Msg::LblOccLineColor,
        desc: Msg::DescOccLineColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.occurrence_line_width",
        cat: Msg::CatEditor,
        label: Msg::LblOccLineWidth,
        desc: Msg::DescOccLineWidth,
        kind: SettingKind::Int { min: 0, max: 4 },
        default: "1",
    },
    Entry {
        key: "editor.occurrence_fill_color",
        cat: Msg::CatEditor,
        label: Msg::LblOccFillColor,
        desc: Msg::DescOccFillColor,
        kind: SettingKind::Text,
        default: "",
    },
    // 동일 출현 바늘의 상한(T-593 · 종전 고정 200자): 선택이 이 글자 수 이하일 때만 찾는다(매 프레임 비용의 상한 · 39 §3).
    Entry {
        key: "editor.occurrence_max_chars",
        cat: Msg::CatEditor,
        label: nsql_i18n::area::SetEditorMsg::LblOccMaxChars.msg(),
        desc: nsql_i18n::area::SetEditorMsg::DescOccMaxChars.msg(),
        kind: SettingKind::Int { min: 1, max: 5000 },
        default: "500",
    },
    Entry {
        key: "editor.whitespace",
        cat: Msg::CatEditor,
        label: Msg::LblWhitespace,
        desc: Msg::DescWhitespace,
        kind: SettingKind::Choice(WS_OPTS),
        default: "selection",
    },
    Entry {
        key: "editor.whitespace_chars",
        cat: Msg::CatEditor,
        label: Msg::LblWsChars,
        desc: Msg::DescWsChars,
        kind: SettingKind::Text,
        default: "·→$",
    },
    Entry {
        key: "editor.whitespace_color",
        cat: Msg::CatEditor,
        label: Msg::LblWsColor,
        desc: Msg::DescWsColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.whitespace_alpha",
        cat: Msg::CatEditor,
        label: Msg::LblWsAlpha,
        desc: Msg::DescWsAlpha,
        kind: SettingKind::Int { min: 0, max: 100 },
        default: "40",
    },
    Entry {
        key: "editor.invisible_codes",
        cat: Msg::CatEditor,
        label: Msg::LblInvisibleCodes,
        desc: Msg::DescInvisibleCodes,
        // on(사용자 12-02 · Sublime Text): 보이지 않는 글자(U+00A0 등)를 `<0xa0>` 꼴로 — 문서에서 복사해 온 SQL이 깨지는 원인이 보인다.
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.auto_fetch",
        cat: Msg::CatFetch,
        label: Msg::LblGridAutoFetch,
        desc: Msg::DescGridAutoFetch,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.offset_warn",
        cat: Msg::CatGrid,
        label: Msg::LblGridOffsetWarn,
        desc: Msg::DescGridOffsetWarn,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 데이터 일관성(사용자 09-17 · docs/43 §9): 커서가 없고 ORDER BY도 없으면 이어 붙이지 않고 처음부터 다시 받아 교체.
    Entry {
        key: "grid.refetch_mode",
        cat: Msg::CatGrid,
        label: Msg::LblRefetchMode,
        desc: Msg::DescRefetchMode,
        kind: SettingKind::Choice(REFETCH_OPTS),
        default: "strict",
    },
    // ★ 재질의 확인(10-12 사용자 결정 ④): 엄격 교체가 될 참이면 서버에 가기 전에 토스트로 묻는다([계속] = 보냄 · 닫음 = 유지).
    //   ★ 기본 끔(D-463 · 사용자 11-06 "버튼 없이 바로 동작 · 경고 문구만 토스트"): 묻지 않고 바로 다시 받고, 교체했을 때
    //   `grid.refetch_warn`이 실행당 1회 경고 토스트를 낸다.
    Entry {
        key: "grid.refetch_confirm",
        cat: Msg::CatGrid,
        label: Msg::LblRefetchConfirm,
        desc: Msg::DescRefetchConfirm,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 교체 경고(D-463 · 11-06): 엄격 교체가 실제로 일어났을 때 경고 토스트(버튼 없음) · 결과 탭의 실행당 1회.
    Entry {
        key: "grid.refetch_warn",
        cat: Msg::CatGrid,
        label: Msg::LblRefetchWarn,
        desc: Msg::DescRefetchWarn,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-116 겹침 검사(10-29 · 43 §9-3): OFFSET 재질의 페이지의 `offset-1`행을 직전 꼬리와 대조 — 다르면 거절(누락·중복 방지).
    Entry {
        key: "grid.overlap_check",
        cat: Msg::CatGrid,
        label: Msg::LblOverlapCheck,
        desc: Msg::DescOverlapCheck,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 결과 표시 방식(사용자 10-09 "최초 조회 건수 표시 후 전체 / 증분 — 증분 기본"): incremental = 첫 세그먼트를 바로 보이고 나머지는
    //   배치마다 이어 붙임(■·진행률·예산 = 배치 경계 · 열 너비 = 첫 세그먼트) · whole = 종전(전부 받은 뒤 표시).
    Entry {
        key: "grid.fetch_display",
        cat: Msg::CatFetch,
        label: Msg::LblGridFetchDisplay,
        desc: Msg::DescGridFetchDisplay,
        kind: SettingKind::Choice(FETCH_DISPLAY_OPTS),
        default: "incremental",
    },
    Entry {
        key: "grid.max_rows",
        cat: Msg::CatFetch,
        label: Msg::LblGridMaxRows,
        desc: Msg::DescGridMaxRows,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000_000,
        },
        default: "200",
    },
    // ── 결과 탭(T-93 · docs/43 §4-3a · D-71~75)
    Entry {
        key: "grid.result_tabs",
        cat: Msg::CatGrid,
        label: Msg::LblGridResultTabs,
        desc: Msg::DescGridResultTabs,
        kind: SettingKind::Bool,
        default: "on",
    },
    // 결과 탭(다중) 바로 밑: **결과가 1개일 때도 탭 영역을 보일지**(사용자 09-21) — 결과 탭을 쓸 때만 바꿀 수 있다(`DEPENDS` ·
    // 부모가 꺼지면 설정 창에서 잠긴다). 옛 키 `grid.result_tabbar`(auto|always)는 읽을 때 옮긴다(`migrate_result_tabbar`).
    Entry {
        key: "grid.result_tabbar_single",
        cat: Msg::CatGrid,
        label: Msg::LblGridResultTabbar,
        desc: Msg::DescGridResultTabbar,
        kind: SettingKind::Bool,
        default: "off",
    },
    // 결과 탭 이름 규칙(사용자 09-21): 번호(결과1·결과2… · 가장 큰 번호 + 1) | 테이블 이름(종전).
    Entry {
        key: "grid.result_tab_title",
        cat: Msg::CatGrid,
        label: Msg::LblGridResultTabTitle,
        desc: Msg::DescGridResultTabTitle,
        kind: SettingKind::Choice(RESULT_TITLE_OPTS),
        default: "number",
    },
    Entry {
        key: "grid.result_tabs_max",
        cat: Msg::CatGrid,
        label: Msg::LblGridResultTabsMax,
        desc: Msg::DescGridResultTabsMax,
        kind: SettingKind::Int { min: 1, max: 64 },
        default: "8",
    },
    // D-138(09-21): 스크립트 전체 실행의 조회가 여럿이면 문장마다 결과 탭(상한 `grid.result_tabs_max` 안 · 재실행 = 같은 자리 재사용).
    // 끄면 종전처럼 마지막 결과가 시작 탭을 덮는다(같은 문장의 커서 여러 개는 늘 탭으로 나뉜다).
    Entry {
        key: "grid.result_per_statement",
        cat: Msg::CatGrid,
        label: Msg::LblGridResultPerStatement,
        desc: Msg::DescGridResultPerStatement,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.result_tab_evict",
        cat: Msg::CatGrid,
        label: Msg::LblGridResultTabEvict,
        desc: Msg::DescGridResultTabEvict,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.memory_budget_mb",
        cat: Msg::CatFetch,
        label: Msg::LblGridMemoryBudget,
        desc: Msg::DescGridMemoryBudget,
        kind: SettingKind::Int {
            min: 16,
            max: 65536,
        },
        default: "1024",
    },
    Entry {
        key: "grid.row_height_pct",
        cat: Msg::CatGrid,
        label: Msg::LblGridRowHeight,
        desc: Msg::DescGridRowHeight,
        kind: SettingKind::Int { min: 110, max: 300 },
        default: "150",
    },
    Entry {
        key: "grid.null_text",
        cat: Msg::CatGrid,
        label: Msg::LblNullText,
        desc: Msg::DescNullText,
        kind: SettingKind::Text,
        default: "NULL",
    },
    // ★ D-448(11-03 · 사용자): 결과 내보내기 = 형식을 말로 고르는 하위 메뉴(기본 형식이 맨 위 ●) + 기본 이름 `report_{stamp}`(년월일시분초).
    Entry {
        key: "export.format",
        cat: Msg::CatGrid,
        label: Msg::LblExportFormat,
        desc: Msg::DescExportFormat,
        kind: SettingKind::Choice(EXPORT_FORMAT_OPTS),
        default: "xlsx",
    },
    Entry {
        key: "export.name_pattern",
        cat: Msg::CatGrid,
        label: Msg::LblExportNamePattern,
        desc: Msg::DescExportNamePattern,
        kind: SettingKind::Text,
        default: "report_{stamp}",
    },
    Entry {
        key: "export.source",
        cat: Msg::CatGrid,
        label: Msg::LblExportSource,
        desc: Msg::DescExportSource,
        kind: SettingKind::Choice(EXPORT_SOURCE_OPTS),
        default: "requery",
    },
    // ★ 빈 문자열 표식(사용자 10-12 · 설계 B): 그리드에서만 흐리게 `''` — NULL(위 글자)과 구분 · 복사·텍스트 보기는 빈 채로.
    Entry {
        key: "grid.empty_text",
        cat: Msg::CatGrid,
        label: Msg::LblEmptyText,
        desc: Msg::DescEmptyText,
        kind: SettingKind::Text,
        default: "''",
    },
    // ★ 연속 클릭 정책(사용자 09-26 · nexa-ctl `set_click_policy` · 편집기·셀 편집기·패널 공통 · CatEditor).
    Entry {
        key: "editor.dblclick",
        cat: Msg::CatEditor,
        label: Msg::LblEditorDblClick,
        desc: Msg::DescEditorDblClick,
        kind: SettingKind::Choice(CLICK_DBL_OPTS),
        default: "word",
    },
    Entry {
        key: "editor.triple_click",
        cat: Msg::CatEditor,
        label: Msg::LblEditorTripleClick,
        desc: Msg::DescEditorTripleClick,
        kind: SettingKind::Choice(CLICK_TRIPLE_OPTS),
        default: "line",
    },
    Entry {
        key: "editor.dblclick_underscore",
        cat: Msg::CatEditor,
        label: Msg::LblEditorDblUnderscore,
        desc: Msg::DescEditorDblUnderscore,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 그리드 데이터 편집(docs/87 · T-182 · 사용자 09-26): 편집 허용 · 빈 값 = NULL/빈 문자열(D-210) · 문장당 1행 검사 · 적용 뒤 재조회(D-212) · 붙여넣기 상한.
    Entry {
        key: "grid.edit",
        cat: Msg::CatGrid,
        label: Msg::LblGridEdit,
        desc: Msg::DescGridEdit,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.edit_empty",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditEmpty,
        desc: Msg::DescGridEditEmpty,
        kind: SettingKind::Choice(GE_EMPTY_OPTS),
        default: "null",
    },
    Entry {
        key: "grid.edit_refresh",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditRefresh,
        desc: Msg::DescGridEditRefresh,
        kind: SettingKind::Choice(GE_REFRESH_OPTS),
        default: "rows",
    },
    Entry {
        key: "grid.edit_refetch_batch",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditRefetchBatch,
        desc: Msg::DescGridEditRefetchBatch,
        kind: SettingKind::Int { min: 1, max: 200 },
        default: "50",
    },
    Entry {
        key: "grid.edit_hidden_keys",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditHiddenKeys,
        desc: Msg::DescGridEditHiddenKeys,
        kind: SettingKind::Bool,
        // 09-27 사용자 결정(D-225 · 성능 우선): 재조회는 기본 안 함 — 편집 툴바 ⚿ 행 식별 열 가져오기(`grid.edit.identify`)로 그 결과에만.
        default: "off",
    },
    Entry {
        key: "grid.edit_rowid",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditRowid,
        desc: Msg::DescGridEditRowid,
        kind: SettingKind::Bool,
        // 09-27 사용자 결정(D-225 · 성능 우선): 재조회는 기본 안 함 — 편집 툴바 ⚿ 행 식별 열 가져오기(`grid.edit.identify`)로 그 결과에만.
        default: "off",
    },
    Entry {
        key: "grid.edit_all_cols",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditAllCols,
        desc: Msg::DescGridEditAllCols,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.edit_concurrency",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditConcurrency,
        desc: Msg::DescGridEditConcurrency,
        kind: SettingKind::Choice(GE_CONC_OPTS),
        default: "key",
    },
    // ★ 서버 키 사전 검사(T-231 ④ · 87 §13-2 ① · 11-07): 바꾼/추가한 키 값이 서버에 이미 있으면 적용 전 거절(왕복 1 · 1급 키만).
    Entry {
        key: "grid.edit_key_check",
        cat: Msg::CatGrid,
        label: Msg::LblGridEditKeyCheck,
        desc: Msg::DescGridEditKeyCheck,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.lob_view_max_mb",
        cat: Msg::CatGrid,
        label: Msg::LblGridLobMax,
        desc: Msg::DescGridLobMax,
        kind: SettingKind::Int { min: 1, max: 1024 },
        default: "16",
    },
    Entry {
        key: "grid.lob_image_preview",
        cat: Msg::CatGrid,
        label: Msg::LblGridLobImage,
        desc: Msg::DescGridLobImage,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bulk.batch_rows",
        cat: Msg::CatCli,
        label: Msg::LblBulkBatch,
        desc: Msg::DescBulkBatch,
        kind: SettingKind::Int {
            min: 1,
            max: 100_000,
        },
        default: "1000",
    },
    Entry {
        key: "bulk.commit_every",
        cat: Msg::CatCli,
        label: Msg::LblBulkCommit,
        desc: Msg::DescBulkCommit,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000_000,
        },
        default: "10000",
    },
    Entry {
        key: "bulk.mode",
        cat: Msg::CatCli,
        label: Msg::LblBulkMode,
        desc: Msg::DescBulkMode,
        kind: SettingKind::Choice(BULK_MODE_OPTS),
        default: "auto",
    },
    Entry {
        key: "bulk.empty_null",
        cat: Msg::CatCli,
        label: Msg::LblBulkEmptyNull,
        desc: Msg::DescBulkEmptyNull,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bulk.check_constraints",
        cat: Msg::CatCli,
        label: Msg::LblBulkCheck,
        desc: Msg::DescBulkCheck,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bulk.fire_triggers",
        cat: Msg::CatCli,
        label: Msg::LblBulkTriggers,
        desc: Msg::DescBulkTriggers,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "bulk.append_hint",
        cat: Msg::CatCli,
        label: Msg::LblBulkAppend,
        desc: Msg::DescBulkAppend,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ T-8 가져오기(11-04 · docs/127 §2-2 · D-452·D-454): 표본 · 미리보기 · 인코딩 · 실패 처리 · 문자열 길이 여유 · JSON 상한.
    Entry {
        key: "import.sample_rows",
        cat: Msg::CatCli,
        label: Msg::LblImportSampleRows,
        desc: Msg::DescImportSampleRows,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000_000,
        },
        default: "1000",
    },
    Entry {
        key: "import.preview_rows",
        cat: Msg::CatCli,
        label: Msg::LblImportPreviewRows,
        desc: Msg::DescImportPreviewRows,
        kind: SettingKind::Int {
            min: 1,
            max: 10_000,
        },
        default: "100",
    },
    Entry {
        key: "import.encoding",
        cat: Msg::CatCli,
        label: Msg::LblImportEncoding,
        desc: Msg::DescImportEncoding,
        kind: SettingKind::Text,
        default: "auto",
    },
    Entry {
        key: "import.on_error",
        cat: Msg::CatCli,
        label: Msg::LblImportOnError,
        desc: Msg::DescImportOnError,
        kind: SettingKind::Choice(IMPORT_ON_ERROR_OPTS),
        default: "stop",
    },
    Entry {
        key: "import.text_margin_pct",
        cat: Msg::CatCli,
        label: Msg::LblImportTextMargin,
        desc: Msg::DescImportTextMargin,
        kind: SettingKind::Int { min: 0, max: 500 },
        default: "50",
    },
    Entry {
        key: "import.json_max_mb",
        cat: Msg::CatCli,
        label: Msg::LblImportJsonMax,
        desc: Msg::DescImportJsonMax,
        kind: SettingKind::Int { min: 1, max: 4096 },
        default: "256",
    },
    Entry {
        key: "grid.paste_max_rows",
        cat: Msg::CatGrid,
        label: Msg::LblGridPasteMax,
        desc: Msg::DescGridPasteMax,
        kind: SettingKind::Int {
            min: 1,
            max: 1_000_000,
        },
        default: "10000",
    },
    // 외래 키 따라가기(T-180 ⑥) — 결과가 오면 그 테이블의 제약을 한 번 읽는다(끄면 읽지 않는다 · 39 §3).
    Entry {
        key: "grid.fk_follow",
        cat: Msg::CatGrid,
        label: Msg::LblGridFkFollow,
        desc: Msg::DescGridFkFollow,
        kind: SettingKind::Bool,
        default: "on",
    },
    // 필터 줄(칩 · × · 77 §2-2 · T-181) — 필터가 있을 때만 한 줄을 차지한다.
    // ★ 필터 중 자동 페치(T-285 · 사용자 결정 D-257/D-258 10-07 · docs/103 §4).
    Entry {
        key: "grid.filter_server",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterServer,
        desc: Msg::DescGridFilterServer,
        kind: SettingKind::Choice(FILTER_SERVER_OPTS),
        default: "auto",
    },
    Entry {
        key: "grid.filter_server_values_max",
        cat: Msg::CatGridFilter,
        label: nsql_i18n::area::GridFilterMsg::LblServerValuesMax.msg(),
        desc: nsql_i18n::area::GridFilterMsg::DescServerValuesMax.msg(),
        kind: SettingKind::Int {
            min: 10,
            max: 100_000,
        },
        default: "1000",
    },
    Entry {
        key: "grid.filter_values_budget_ms",
        cat: Msg::CatGridFilter,
        label: nsql_i18n::area::GridFilterMsg::LblValuesBudget.msg(),
        desc: nsql_i18n::area::GridFilterMsg::DescValuesBudget.msg(),
        kind: SettingKind::Int { min: 1, max: 1000 },
        default: "30",
    },
    Entry {
        key: "grid.filter_fill_pages",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterFillPages,
        desc: Msg::DescGridFilterFillPages,
        kind: SettingKind::Int { min: 0, max: 20 },
        default: "3",
    },
    Entry {
        key: "grid.filter_strip",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterStrip,
        desc: Msg::DescGridFilterStrip,
        kind: SettingKind::Bool,
        // D-255(사용자 10-06): 기본 숨김 — 조건 바가 기본이고 개별 제거는 열 머리 메뉴·값 팝업·깔때기로 대체된다 · 켜면 조건 바 아래 둘째 줄.
        default: "off",
    },
    // 값 고르기 하위 메뉴(T-181 · 77 §2-2 "열 머리 깔때기 → 값 목록") — 메뉴 항목 수(72 §3 상한 원장).
    Entry {
        key: "grid.filter_pick_max",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterPickMax,
        desc: Msg::DescGridFilterPickMax,
        kind: SettingKind::Int { min: 5, max: 200 },
        default: "30",
    },
    // ★ 결과 필터 사용 여부(사용자 10-06) — 끄면 필터 메뉴·깔때기·값 목록이 없고 걸려 있던 필터도 푼다.
    Entry {
        key: "grid.filter_enabled",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterEnabled,
        desc: Msg::DescGridFilterEnabled,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 열 머리 깔때기 표시 방법(T-181 후속 · 10-06 · 77 §2-2): 항상 · 머리 위 마우스 오버 · 없음(우클릭 메뉴로만).
    // ★ 열 머리 유형 아이콘(사용자 10-07): 글/숫자/날짜/참거짓 · 깔때기 크기 · 성능 향상 모드 = 끔(헤더 그리기 비용).
    Entry {
        key: "grid.col_type_icons",
        cat: Msg::CatGrid,
        label: Msg::LblGridColTypeIcons,
        desc: Msg::DescGridColTypeIcons,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 행 식별 배지(T-231 ③ · 87 §13-7 · 11-07): 1급 키 열 `KEY` · 2급 모서리 `RID` · 3급 모서리 `ALL`.
    Entry {
        key: "grid.col_key_icons",
        cat: Msg::CatGrid,
        label: Msg::LblGridColKeyIcons,
        desc: Msg::DescGridColKeyIcons,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.filter_funnel",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterFunnel,
        desc: Msg::DescGridFilterFunnel,
        kind: SettingKind::Choice(FUNNEL_OPTS),
        default: "always",
    },
    // 값 목록 팝업의 고유값 상한(72 §3 상한 원장 · 넘치면 "값이 더 있음").
    Entry {
        key: "grid.filter_values_max",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterValuesMax,
        desc: Msg::DescGridFilterValuesMax,
        kind: SettingKind::Int { min: 20, max: 5000 },
        default: "500",
    },
    // ★ 인라인 조건 입력란(DBeaver 조건 바 · 사용자 10-06): 그리드 위 한 줄 · Enter = 출처를 감싸 같은 탭 재실행 · 기본 보임.
    Entry {
        key: "grid.condition_bar",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridConditionBar,
        desc: Msg::DescGridConditionBar,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 글꼴 크기 HUD(사용자 10-07 "고속 스크롤처럼 글꼴 이름·크기를 정해진 시간 보이고 서서히") — 항목·값 = scroll.fast_hud_* 그대로.
    Entry {
        key: "zoom.hud",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHud,
        desc: Msg::DescZoomHud,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "zoom.hud_pos",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHudPos,
        desc: Msg::DescZoomHudPos,
        kind: SettingKind::Position,
        default: "top_right",
    },
    Entry {
        key: "zoom.hud_hold_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHudHoldMs,
        desc: Msg::DescZoomHudHoldMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "250",
    },
    Entry {
        key: "zoom.hud_fade_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHudFadeMs,
        desc: Msg::DescZoomHudFadeMs,
        kind: SettingKind::Int { min: 50, max: 5000 },
        default: "600",
    },
    Entry {
        key: "zoom.hud_bg",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHudBg,
        desc: Msg::DescZoomHudBg,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "zoom.hud_bg_alpha",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHudBgAlpha,
        desc: Msg::DescZoomHudBgAlpha,
        kind: SettingKind::Int { min: 0, max: 100 },
        default: "40",
    },
    Entry {
        key: "zoom.hud_fg",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHudFg,
        desc: Msg::DescZoomHudFg,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "zoom.hud_fg_alpha",
        cat: Msg::CatAppearance,
        label: Msg::LblZoomHudFgAlpha,
        desc: Msg::DescZoomHudFgAlpha,
        kind: SettingKind::Int { min: 0, max: 100 },
        default: "100",
    },
    // ★ 비교 보기 방식(T-283 2단계 · 10-09): diff = 2-pane 뷰어(기본) · inline = 1단계 거터 표식.
    Entry {
        key: "compare.view",
        cat: Msg::CatEditor,
        label: Msg::LblCompareView,
        desc: Msg::DescCompareView,
        kind: SettingKind::Choice(COMPARE_VIEW_OPTS),
        default: "diff",
    },
    // ★ 테이블 구조 편집기 손잡이(사용자 11-28 "설정으로 가능한 부분은 모두"): 켜기 · 새 이름 접기 · 새 행 자리 · 멈춘 뒤 남은 편집 · 적용 전 검사.
    Entry {
        key: "tbledit.enabled",
        cat: Msg::CatExplorer,
        label: Msg::LblTbeditEnabled,
        desc: Msg::DescTbeditEnabled,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tbledit.fold_names",
        cat: Msg::CatExplorer,
        label: Msg::LblTbeditFoldNames,
        desc: Msg::DescTbeditFoldNames,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tbledit.add_row",
        cat: Msg::CatExplorer,
        label: Msg::LblTbeditAddRow,
        desc: Msg::DescTbeditAddRow,
        kind: SettingKind::Choice(TBEDIT_ROW_OPTS),
        default: "end",
    },
    Entry {
        key: "tbledit.index_name",
        cat: Msg::CatExplorer,
        label: Msg::LblTbeditIndexName,
        desc: Msg::DescTbeditIndexName,
        kind: SettingKind::Text,
        default: "{table}_{columns}_{unique?u:}index",
    },
    Entry {
        key: "tbledit.on_failure",
        cat: Msg::CatExplorer,
        label: Msg::LblTbeditOnFailure,
        desc: Msg::DescTbeditOnFailure,
        kind: SettingKind::Choice(TBEDIT_FAIL_OPTS),
        default: "keep",
    },
    Entry {
        key: "tbledit.risk_check",
        cat: Msg::CatExplorer,
        label: Msg::LblTbeditRiskCheck,
        desc: Msg::DescTbeditRiskCheck,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ SQLite 테이블 재생성(132 §8 · D-586 h): 기본 꺼짐 = 종전처럼 "재생성 필요"로 막는다.
    Entry {
        key: "tbledit.sqlite_rebuild",
        cat: Msg::CatExplorer,
        label: nsql_i18n::area::Tbe2Msg::LblSqliteRebuild.msg(),
        desc: nsql_i18n::area::Tbe2Msg::DescSqliteRebuild.msg(),
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 저장 공간이 없는 객체의 용량 칸(D-562 · 사용자 11-28): show = 0B(기본) / hide = 빈 칸.
    Entry {
        key: "explorer.size_zero",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerSizeZero,
        desc: Msg::DescExplorerSizeZero,
        kind: SettingKind::Choice(SIZE_ZERO_OPTS),
        default: "show",
    },
    // ★ 테이블 구조 편집기(119 · D-322 · 11-27): 운영 접속 = allow(운영 가드와 함께 편집 · 기본) / deny(읽기 전용).
    Entry {
        key: "tbledit.prod",
        cat: Msg::CatExplorer,
        label: Msg::LblTbeditProd,
        desc: Msg::DescTbeditProd,
        kind: SettingKind::Choice(TBEDIT_PROD_OPTS),
        default: "allow",
    },
    // ★ CREATE 문 ↔ 실제 객체 비교(T-283 · 19 §6-3): 줄 안 공백 차이 무시.
    Entry {
        key: "compare.ignore_ws",
        cat: Msg::CatEditor,
        label: Msg::LblCompareIgnoreWs,
        desc: Msg::DescCompareIgnoreWs,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 서버 DDL 꾸밈 무시(협업 V1 bin111 (a) · 10-09): Oracle `EDITIONABLE`/`NONEDITIONABLE` · 따옴표 식별자 `"A"."B"` → `A.B`.
    Entry {
        key: "compare.canon",
        cat: Msg::CatEditor,
        label: Msg::LblCompareCanon,
        desc: Msg::DescCompareCanon,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 조건 바 펼침 최대 줄 수(사용자 10-06 "SHIFT+ENTER를 누르면 최대 3줄(설정)까지 확장").
    Entry {
        key: "grid.cond_max_lines",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridCondMaxLines,
        desc: Msg::DescGridCondMaxLines,
        kind: SettingKind::Int { min: 2, max: 12 },
        default: "3",
    },
    // ★ 열 머리 DnD → 조건 바(사용자 10-06): 연결어 AND + 타입별 기본값(`= ''`/`= 0`)을 붙일지 · 기본 켬.
    Entry {
        key: "grid.cond_drop_template",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridCondDropTemplate,
        desc: Msg::DescGridCondDropTemplate,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 값 목록 범위(사용자 10-06): 다른 열의 필터를 통과한 행의 값만(종속 · 기본) · 받은 행 전체.
    Entry {
        key: "grid.filter_values_scope",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterValuesScope,
        desc: Msg::DescGridFilterValuesScope,
        kind: SettingKind::Choice(VALUES_SCOPE_OPTS),
        default: "others",
    },
    // ★ 값 목록 팝업의 표시 행 수(사용자 10-06 "표시 데이터 행수를 고정") — 팝업 크기는 이 수로 늘 같다(값이 적어도 · 검색으로 줄어도).
    Entry {
        key: "grid.filter_popup_rows",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterPopupRows,
        desc: Msg::DescGridFilterPopupRows,
        kind: SettingKind::Int { min: 3, max: 40 },
        default: "12",
    },
    // 정규식 필터 조회 SQL ③단계 값 목록 상한(사용자 09-30 · 72 §3 · 고유값 cap+1개에서 모으기 멈춤).
    Entry {
        key: "grid.filter_list_max",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridFilterListMax,
        desc: Msg::DescGridFilterListMax,
        kind: SettingKind::Int {
            min: 1,
            max: 100_000,
        },
        default: "1000",
    },
    // ★ 행 포커스 배경(사용자 09-22): 셀을 골라도 그 행 전체에 연한 배경 · 색은 `#RRGGBB[AA]`(비면 선택색 35 %).
    Entry {
        key: "grid.row_focus",
        cat: Msg::CatGrid,
        label: Msg::LblGridRowFocus,
        desc: Msg::DescGridRowFocus,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "grid.row_focus_color",
        cat: Msg::CatGrid,
        label: Msg::LblGridRowFocusColor,
        desc: Msg::DescGridRowFocusColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "grid.col_min_width",
        cat: Msg::CatGrid,
        label: Msg::LblGridColMin,
        desc: Msg::DescGridColMin,
        kind: SettingKind::Int { min: 16, max: 2000 },
        default: "40",
    },
    Entry {
        key: "grid.col_max_mode",
        cat: Msg::CatGrid,
        label: Msg::LblGridColMaxMode,
        desc: Msg::DescGridColMaxMode,
        kind: SettingKind::Choice(COL_MAX_MODE_OPTS),
        default: "auto",
    },
    Entry {
        key: "grid.col_max_chars",
        cat: Msg::CatGrid,
        label: Msg::LblGridColMax,
        desc: Msg::DescGridColMax,
        kind: SettingKind::Int { min: 4, max: 400 },
        default: "24",
    },
    Entry {
        key: "grid.row_numbers",
        cat: Msg::CatGrid,
        label: Msg::LblGridRowNumbers,
        desc: Msg::DescGridRowNumbers,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.hover_color",
        cat: Msg::CatAppearance,
        label: Msg::LblColorHover,
        desc: Msg::DescColorHover,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ui.pressed_color",
        cat: Msg::CatAppearance,
        label: Msg::LblColorPressed,
        desc: Msg::DescColorPressed,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ui.color_recent",
        cat: Msg::CatAppearance,
        label: Msg::LblColorRecent,
        desc: Msg::DescColorRecent,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ui.fade_fast_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblFadeFast,
        desc: Msg::DescFadeFast,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "500",
    },
    // ★ 플래시 메시지(클릭 복사 "복사됨" 등 · nexa-ctl `Flash`): 유지 시간 뒤 페이드아웃(사용자 09-27 · 기본 유지 2초 · 페이드 3초).
    Entry {
        key: "ui.flash_hold_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblFlashHoldMs,
        desc: Msg::DescFlashHoldMs,
        kind: SettingKind::Int {
            min: 0,
            max: 30_000,
        },
        default: "2000",
    },
    // ★ 설정 창 "고급" 스위치의 상태(사용자 09-29 "고급 보기 여부도 설정으로") — 창의 스위치가 바꾸고 다음에 열 때 복원 · HIDDEN.
    Entry {
        key: "ui.prefs_advanced",
        cat: Msg::CatAppearance,
        label: Msg::LblPrefsAdvanced,
        desc: Msg::DescPrefsAdvanced,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 설정 창 "프로젝트" 범위 스위치의 마지막 상태(사용자 10-31 D-428 · 고급 스위치와 같은 규칙 · HIDDEN) — 프로젝트가 열려 있을 때만 적용.
    Entry {
        key: "ui.prefs_project",
        cat: Msg::CatAppearance,
        label: Msg::LblPrefsProjectRemember,
        desc: Msg::DescPrefsProject,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ Linux 시스템 테마 조회(gsettings 외부 프로세스) 캐시(10-12 사용자 결정 ② · HIDDEN): 0 = 매번.
    Entry {
        key: "ui.theme_cache_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblThemeCacheMs,
        desc: Msg::DescThemeCacheMs,
        kind: SettingKind::Int {
            min: 0,
            max: 60_000,
        },
        default: "1500",
    },
    // ★ Linux 시스템 테마 변경 감시(10-24 · 138차 · T-38 Linux 잔여): dconf 폴더 inotify(nexa-fs dirwatch) → System 모드 즉시 추종.
    //   부하원 = 스레드 1 + inotify watch 1(39 §3) · 끄면 종전처럼 다음 조회(메뉴 열기 · 재시작) 때 반영. 다른 OS = 값만 보관(winit ThemeChanged).
    Entry {
        key: "ui.theme_watch",
        cat: Msg::CatAppearance,
        label: Msg::LblThemeWatch,
        desc: Msg::DescThemeWatch,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 아이콘 마스크 선굽기 스레드(T-430 · 10-26 139차 win): 설정을 읽은 직후 별 스레드가 활동 막대·툴바·메뉴·탐색기 아이콘을 미리 굽는다
    //   (일회성 스레드 1 · 39 §3 부하원). 끄면 각 아이콘을 첫 표시 때 UI 스레드가 굽는다(Release 84 ms · Debug 1.2 s 정지).
    Entry {
        key: "ui.icon_prewarm",
        cat: Msg::CatAppearance,
        label: Msg::LblIconPrewarm,
        desc: Msg::DescIconPrewarm,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.flash_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblFlashMs,
        desc: Msg::DescFlashMs,
        kind: SettingKind::Int {
            min: 200,
            max: 30_000,
        },
        default: "3000",
    },
    // ★ 플래시 메시지 글꼴(사용자 10-07): 얼굴 비면 시스템 기본(UI 글꼴) · 크기 10pt(프로젝트 탐색기 "색인 다시 읽기" 알림 등).
    Entry {
        key: "ui.flash_font_face",
        cat: Msg::CatAppearance,
        label: Msg::LblFlashFontFace,
        desc: Msg::DescFlashFontFace,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ui.flash_font_size",
        cat: Msg::CatAppearance,
        label: Msg::LblFlashFontSize,
        desc: Msg::DescFlashFontSize,
        kind: SettingKind::Size { min: 6, max: 40 },
        // 12pt → 9pt → 10pt(사용자 10-07 실기 "9pt로" → "1pt 키워줘").
        default: "10pt",
    },
    Entry {
        key: "ui.flash_shape",
        cat: Msg::CatAppearance,
        label: Msg::LblFlashShape,
        desc: Msg::DescFlashShape,
        kind: SettingKind::Choice(FLASH_SHAPE_OPTS),
        default: "rounded",
    },
    Entry {
        key: "ui.fade_slow_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblFadeSlow,
        desc: Msg::DescFadeSlow,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "1000",
    },
    Entry {
        key: "toolbar.hidden",
        cat: Msg::CatAppearance,
        label: Msg::LblToolbarHidden,
        desc: Msg::DescToolbarHidden,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "toolbar.layout",
        cat: Msg::CatAppearance,
        label: Msg::LblToolbarLayout,
        desc: Msg::DescToolbarLayout,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ T-278(10-30): 그룹 안 버튼 순서 + 그룹 표시(`order` 문법 · 그룹 순서는 `toolbar.layout` · 버튼 표시는 `toolbar.hidden`이 따로 들고
    //   이 값에서는 무시) — 툴바 편집 창이 쓴다 · 기본과 같으면 빈 값.
    Entry {
        key: "toolbar.items",
        cat: Msg::CatAppearance,
        label: Msg::LblToolbarItems,
        desc: Msg::DescToolbarItems,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 진행 표시 링(혜성 · 사용자 10-07 "모든 검색에 · 컨트롤 속성 · 사용/두께/색/유지시간 설정 · 성능 향상 모드에서 끔"): 전역 스타일 → nexa-ctl.
    // ★ 툴팁 자리(사용자 10-07): 기본 = 항목 위(읽는 방향 · 다음 줄을 가리지 않게) · 끄면 아래.
    // ★ 우클릭 메뉴 영역 간 배타(사용자 10-08): 다른 영역 클릭·키 = 닫기 · 닫은 클릭을 바로 진행할지.
    Entry {
        key: "ui.ctxmenu_exclusive",
        cat: Msg::CatAppearance,
        label: Msg::LblCtxmenuExclusive,
        desc: Msg::DescCtxmenuExclusive,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.ctxmenu_passthrough",
        cat: Msg::CatAppearance,
        label: Msg::LblCtxmenuPassthrough,
        desc: Msg::DescCtxmenuPassthrough,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 다른 창(모달리스 객체 찾기 등)으로 포커스가 가면 메인 창의 열린 메뉴를 전부 닫는다(사용자 10-16 · 기본 켬 · 유지를 원하면 끔).
    Entry {
        key: "ui.menus_close_on_blur",
        cat: Msg::CatAppearance,
        label: Msg::LblMenusCloseOnBlur,
        desc: Msg::DescMenusCloseOnBlur,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.tooltip_above",
        cat: Msg::CatAppearance,
        label: Msg::LblTooltipAbove,
        desc: Msg::DescTooltipAbove,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 자연 정렬(사용자 10-09 · 전역 하나 = 그리드 글자 열 · 객체/프로젝트/북마크 트리 · 접속 창 · 팔레트 동점 · nexa-ctl `natural`).
    Entry {
        key: "ui.sort_natural",
        cat: Msg::CatAppearance,
        label: Msg::LblSortNatural,
        desc: Msg::DescSortNatural,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.busy_ring",
        cat: Msg::CatAppearance,
        label: Msg::LblBusyRing,
        desc: Msg::DescBusyRing,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.busy_ring_width",
        cat: Msg::CatAppearance,
        label: Msg::LblBusyRingWidth,
        desc: Msg::DescBusyRingWidth,
        kind: SettingKind::Int { min: 1, max: 8 },
        default: "3",
    },
    Entry {
        key: "ui.busy_ring_color",
        cat: Msg::CatAppearance,
        label: Msg::LblBusyRingColor,
        desc: Msg::DescBusyRingColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ui.busy_ring_lap_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblBusyRingLapMs,
        desc: Msg::DescBusyRingLapMs,
        kind: SettingKind::Int {
            min: 300,
            max: 5000,
        },
        default: "1200",
    },
    Entry {
        key: "ui.busy_ring_hold_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblBusyRingHoldMs,
        desc: Msg::DescBusyRingHoldMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "600",
    },
    Entry {
        key: "ui.busy_ring_done_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblBusyRingDoneMs,
        desc: Msg::DescBusyRingDoneMs,
        kind: SettingKind::Int { min: 0, max: 10000 },
        default: "0",
    },
    Entry {
        key: "tabs.rows",
        cat: Msg::CatTabs,
        label: Msg::LblTabsRows,
        desc: Msg::DescTabsRows,
        kind: SettingKind::Choice(TAB_ROWS_OPTS),
        default: "multi",
    },
    Entry {
        key: "tabs.tooltip",
        cat: Msg::CatTabs,
        label: Msg::LblTabsTooltip,
        desc: Msg::DescTabsTooltip,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ── 객체 탐색기 갱신(docs/57 · T-138 · 47 §8의 `meta.*`와 한 벌 — 인텔리센스 메타 저장소가 들어와도 같은 키).
    Entry {
        key: "meta.refresh_on_ddl",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerAutoRefresh,
        desc: Msg::DescExplorerAutoRefresh,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "meta.refresh_on_commit",
        cat: Msg::CatExplorer,
        label: Msg::LblMetaRefreshOnCommit,
        desc: Msg::DescMetaRefreshOnCommit,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "meta.refresh_on_missing",
        cat: Msg::CatExplorer,
        label: Msg::LblMetaRefreshOnMissing,
        desc: Msg::DescMetaRefreshOnMissing,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "meta.refresh_secs",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerRefreshSecs,
        desc: Msg::DescExplorerRefreshSecs,
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "300",
    },
    Entry {
        key: "meta.refresh_scope",
        cat: Msg::CatExplorer,
        label: Msg::LblMetaRefreshScope,
        desc: Msg::DescMetaRefreshScope,
        kind: SettingKind::Choice(META_SCOPE_OPTS),
        default: "changed",
    },
    Entry {
        key: "meta.refresh_idle_ms",
        cat: Msg::CatExplorer,
        label: Msg::LblMetaRefreshIdle,
        desc: Msg::DescMetaRefreshIdle,
        kind: SettingKind::Int {
            min: 0,
            max: 600_000,
        },
        default: "5000",
    },
    Entry {
        key: "meta.refresh_highlight_ms",
        cat: Msg::CatExplorer,
        label: Msg::LblMetaRefreshHighlight,
        desc: Msg::DescMetaRefreshHighlight,
        kind: SettingKind::Int { min: 0, max: 10000 },
        default: "2000",
    },
    Entry {
        key: "explorer.font_size",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerFontSize,
        desc: Msg::DescExplorerFontSize,
        // 0 = 메뉴 글꼴 크기를 그대로 따른다(DBeaver처럼 풀다운·탐색기 동일 · 사용자 09-15).
        kind: SettingKind::Size { min: 0, max: 40 },
        default: "0",
    },
    Entry {
        key: "explorer.visible",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerVisible,
        desc: Msg::DescExplorerVisible,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "explorer.icons",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerIcons,
        desc: Msg::DescExplorerIcons,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 용량 표시(사용자 09-30 · DBeaver식): 테이블·MV·인덱스 폴더가 읽힐 때 스키마·종류당 질의 1 · 향상 모드 끔(perf::BOOST).
    Entry {
        key: "explorer.sizes",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerSizes,
        desc: Msg::DescExplorerSizes,
        kind: SettingKind::Bool,
        default: "on",
    },
    // T-249(09-29 · 93 §6에서 뺐던 4키 중 둘 — 기능과 함께 재등록): 노드 툴팁 · 노드 로드 타임아웃.
    Entry {
        key: "explorer.tooltip",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerTooltip,
        desc: Msg::DescExplorerTooltip,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "explorer.timeout",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerTimeout,
        desc: Msg::DescExplorerTimeout,
        kind: SettingKind::Int { min: 0, max: 600 },
        default: "15",
    },
    // ★ 메타 세션 호출 상한(docs/107 D-265 · HIDDEN): 0 = `explorer.timeout`을 따른다.
    Entry {
        key: "meta.call_timeout_secs",
        cat: Msg::CatExplorer,
        label: Msg::LblMetaCallTimeout,
        desc: Msg::DescMetaCallTimeout,
        kind: SettingKind::Int { min: 0, max: 600 },
        default: "0",
    },
    // ★ 검색 일치 폴더 자동 펼침(사용자 10-08 "자동 확장하지 않고 개수만" → 기본 끔 · 옛 동작은 켜면).
    Entry {
        key: "explorer.filter_expand",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerFilterExpand,
        desc: Msg::DescExplorerFilterExpand,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "explorer.disconnect_pick",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerDisconnectPick,
        desc: Msg::DescExplorerDisconnectPick,
        kind: SettingKind::Choice(DISC_PICK_OPTS),
        // 기본 = 항상 고르기(사용자 09-28 · D-144) — 연결이 하나여도 "모두/이 연결"을 확인하고 끊는다.
        default: "always",
    },
    Entry {
        key: "explorer.filter_scope",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerFilterScope,
        desc: Msg::DescExplorerFilterScope,
        kind: SettingKind::Choice(FILTER_SCOPE_OPTS),
        default: "all",
    },
    Entry {
        key: "explorer.share_catalog",
        cat: Msg::CatExplorer,
        label: Msg::LblShareCatalog,
        desc: Msg::DescShareCatalog,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "explorer.show_system_schemas",
        cat: Msg::CatExplorer,
        label: Msg::LblShowSystemSchemas,
        desc: Msg::DescShowSystemSchemas,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "explorer.hide_empty_schemas",
        cat: Msg::CatExplorer,
        label: Msg::LblHideEmptySchemas,
        desc: Msg::DescHideEmptySchemas,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 검색 인덱스(docs/84 · 09-25): 필터 = 서버 전체 객체 대상(스키마 순차 인덱스 · 부분 폴더 · 순차 완성 · 유휴 선적재).
    Entry {
        key: "explorer.search_index",
        cat: Msg::CatExplorer,
        label: Msg::LblSearchIndex,
        desc: Msg::DescSearchIndex,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 설명 포함 검색(10-15 · 127차 · 사용자): 객체 필터가 이름뿐 아니라 객체 설명(코멘트)도 본다 — 필터 틀 오른쪽 "Include Description" 토글과 같은 값.
    Entry {
        key: "explorer.search_desc",
        cat: Msg::CatExplorer,
        label: Msg::LblSearchDesc,
        desc: Msg::DescSearchDesc,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 검색 범위(10-15 · 사용자 · T-351): 전체 DBMS(모든 스키마 · SQL Server = 모든 DB · 기본) · 현재 스키마/DB만.
    Entry {
        key: "explorer.search_scope",
        cat: Msg::CatExplorer,
        label: Msg::LblSearchScope,
        desc: Msg::DescSearchScope,
        kind: SettingKind::Choice(SEARCH_SCOPE_OPTS),
        default: "all",
    },
    Entry {
        key: "explorer.index_max",
        cat: Msg::CatExplorer,
        label: Msg::LblIndexMax,
        desc: Msg::DescIndexMax,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000_000,
        },
        default: "200000",
    },
    Entry {
        key: "explorer.index_hits_max",
        cat: Msg::CatExplorer,
        label: Msg::LblIndexHitsMax,
        desc: Msg::DescIndexHitsMax,
        kind: SettingKind::Int {
            min: 1,
            max: 100_000,
        },
        default: "2000",
    },
    Entry {
        key: "explorer.index_prefetch",
        cat: Msg::CatExplorer,
        label: Msg::LblIndexPrefetch,
        desc: Msg::DescIndexPrefetch,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "explorer.index_idle_ms",
        cat: Msg::CatExplorer,
        label: Msg::LblIndexIdleMs,
        desc: Msg::DescIndexIdleMs,
        kind: SettingKind::Int {
            min: 0,
            max: 600_000,
        },
        default: "250",
    },
    // ★ 메타 3층(docs/85 · 09-25): L2 워머(현재 스키마 컬럼 미리 읽기) · L3 회수(상세·컬럼 TTL/상한).
    Entry {
        key: "meta.warm_columns_max",
        cat: Msg::CatExplorer,
        label: Msg::LblWarmColumnsMax,
        desc: Msg::DescWarmColumnsMax,
        kind: SettingKind::Int {
            min: 0,
            max: 100_000,
        },
        default: "200",
    },
    Entry {
        key: "meta.warm_idle_ms",
        cat: Msg::CatExplorer,
        label: Msg::LblWarmIdleMs,
        desc: Msg::DescWarmIdleMs,
        kind: SettingKind::Int {
            min: 0,
            max: 600_000,
        },
        default: "300",
    },
    Entry {
        key: "meta.detail_max",
        cat: Msg::CatExplorer,
        label: Msg::LblDetailMax,
        desc: Msg::DescDetailMax,
        kind: SettingKind::Int {
            min: 0,
            max: 100_000,
        },
        default: "64",
    },
    Entry {
        key: "meta.detail_ttl_secs",
        cat: Msg::CatExplorer,
        label: Msg::LblDetailTtl,
        desc: Msg::DescDetailTtl,
        kind: SettingKind::Int {
            min: 0,
            max: 86_400,
        },
        default: "300",
    },
    Entry {
        key: "meta.cols_ttl_secs",
        cat: Msg::CatExplorer,
        label: Msg::LblColsTtl,
        desc: Msg::DescColsTtl,
        kind: SettingKind::Int {
            min: 0,
            max: 86_400,
        },
        default: "600",
    },
    Entry {
        key: "meta.disk_cache",
        cat: Msg::CatExplorer,
        label: Msg::LblMetaDiskCache,
        desc: Msg::DescMetaDiskCache,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "meta.warm_comments",
        cat: Msg::CatExplorer,
        label: Msg::LblWarmComments,
        desc: Msg::DescWarmComments,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "gen.qualified",
        cat: Msg::CatExplorer,
        label: Msg::GenOptQualified,
        desc: Msg::DescGenQualified,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 객체 백업(docs/114 §7 · §7-2 · 10-15 · 사용자 "별도 그룹 · 변경 동작 전체 각각 · 기본 켬 · 전 서버 일괄"): 전역 하나 · 서버 유형 무관.
    //   종전 `explorer.drop_backup`(10-01) → `backup.object_drop`(RENAMED).
    Entry {
        key: "backup.object_drop",
        cat: Msg::CatObjectBackup,
        label: Msg::LblBackupObjectDrop,
        desc: Msg::DescBackupObjectDrop,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "backup.object_replace",
        cat: Msg::CatObjectBackup,
        label: Msg::LblBackupObjectReplace,
        desc: Msg::DescBackupObjectReplace,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "backup.object_truncate",
        cat: Msg::CatObjectBackup,
        label: Msg::LblBackupObjectTruncate,
        desc: Msg::DescBackupObjectTruncate,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "backup.object_days",
        cat: Msg::CatObjectBackup,
        label: Msg::LblBackupObjectDays,
        desc: Msg::DescBackupObjectDays,
        kind: SettingKind::Int { min: 1, max: 3650 },
        default: "30",
    },
    Entry {
        key: "backup.object_keep",
        cat: Msg::CatObjectBackup,
        label: Msg::LblBackupObjectKeep,
        desc: Msg::DescBackupObjectKeep,
        kind: SettingKind::Int { min: 0, max: 1000 },
        default: "0",
    },
    Entry {
        key: "backup.prune_interval_min",
        cat: Msg::CatObjectBackup,
        label: Msg::LblBackupPruneInterval,
        desc: Msg::DescBackupPruneInterval,
        kind: SettingKind::Int { min: 0, max: 1440 },
        default: "60",
    },
    // ★ 소스 열기 머리 줄에 소유 스키마(09-30 · 사용자 "원본의 스키마를 붙여서 생성하는 걸 기본값으로").
    Entry {
        key: "explorer.source_schema",
        cat: Msg::CatExplorer,
        label: Msg::LblSourceSchema,
        desc: Msg::DescSourceSchema,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 101(10-01): SQL Server 탐색기 골격 = SSMS(Databases 층) · 시스템 DB 폴더.
    Entry {
        key: "explorer.mssql_tree",
        cat: Msg::CatExplorer,
        label: Msg::LblMssqlTree,
        desc: Msg::DescMssqlTree,
        kind: SettingKind::Choice(MSSQL_TREE_OPTS),
        default: "ssms",
    },
    Entry {
        key: "explorer.mssql_system_dbs",
        cat: Msg::CatExplorer,
        label: Msg::LblMssqlSystemDbs,
        desc: Msg::DescMssqlSystemDbs,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-275 D3(D-612): SQL Server 에서 떠난 DB 의 객체 목록을 보관해 되돌아왔을 때 즉시 쓴다(0 = 보관하지 않음).
    Entry {
        key: "explorer.db_keep",
        cat: Msg::CatExplorer,
        label: nsql_i18n::area::SetMssqlMsg::LblDbKeep.msg(),
        desc: nsql_i18n::area::SetMssqlMsg::DescDbKeep.msg(),
        kind: SettingKind::Int { min: 0, max: 16 },
        default: "4",
    },
    Entry {
        key: "gen.compact",
        cat: Msg::CatExplorer,
        label: Msg::GenOptCompact,
        desc: Msg::DescGenCompact,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "gen.full_ddl",
        cat: Msg::CatExplorer,
        label: Msg::GenOptFull,
        desc: Msg::DescGenFull,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "gen.separate_fk",
        cat: Msg::CatExplorer,
        label: Msg::GenOptSepFk,
        desc: Msg::DescGenSepFk,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 생성 문장을 기본 포맷터로(사용자 10-15 "사용자가 설정한 Format에 맞춰서") — 문장류만 · DDL은 만든 그대로(100 §5).
    Entry {
        key: "gen.format",
        cat: Msg::CatExplorer,
        label: Msg::GenOptFormat,
        desc: Msg::DescGenFormat,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 생성 SQL의 바인드 변수 목록을 머리/꼬리 주석으로(사용자 09-28 "변수들을 직관적으로 식별 가능하게 header/tail에 표시").
    Entry {
        key: "gen.bind_note",
        cat: Msg::CatExplorer,
        label: Msg::LblGenBindNote,
        desc: Msg::DescGenBindNote,
        kind: SettingKind::Choice(BIND_NOTE_OPTS),
        default: "both",
    },
    // ★ 객체 찾기 창(docs/113 §6 · 10-15).
    Entry {
        key: "findobj.max_hits",
        cat: Msg::CatExplorer,
        label: Msg::LblFoMaxHits,
        desc: Msg::DescFoMaxHits,
        kind: SettingKind::Int {
            min: 0,
            max: 100000,
        },
        default: "2000",
    },
    Entry {
        key: "findobj.lines_per_object",
        cat: Msg::CatExplorer,
        label: Msg::LblFoLinesPerObject,
        desc: Msg::DescFoLinesPerObject,
        kind: SettingKind::Int { min: 0, max: 1000 },
        default: "10",
    },
    Entry {
        key: "findobj.targets",
        cat: Msg::CatExplorer,
        label: Msg::LblFoTargets,
        desc: Msg::DescFoTargets,
        kind: SettingKind::Text,
        default: "name,comment,column,source",
    },
    Entry {
        key: "findobj.kinds",
        cat: Msg::CatExplorer,
        label: Msg::LblFoKinds,
        desc: Msg::DescFoKinds,
        kind: SettingKind::Text,
        default: "relations,routines,triggers,others",
    },
    Entry {
        key: "findobj.workers",
        cat: Msg::CatExplorer,
        label: Msg::LblFoWorkers,
        desc: Msg::DescFoWorkers,
        kind: SettingKind::Int { min: 1, max: 8 },
        default: "2",
    },
    // ★ 객체 찾기 창 전 DB 스위치(10-15 · 사용자 "객체 탐색기 검색 설정과 무관하게 전체를 대상으로 하는 스위치").
    Entry {
        key: "findobj.all_dbs",
        cat: Msg::CatExplorer,
        label: Msg::LblFoAllDbs,
        desc: Msg::DescFoAllDbs,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 객체 찾기 미리보기 줄 클릭 = 미리보기 탭(사용자 10-16 · 창의 "미리보기" 스위치와 같은 값 · 어느 쪽을 바꿔도 함께).
    Entry {
        key: "findobj.preview_click",
        cat: Msg::CatExplorer,
        label: Msg::LblFoPreviewClick,
        desc: Msg::DescFoPreviewClick,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "explorer.keep_offline",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerKeepOffline,
        desc: Msg::DescExplorerKeepOffline,
        kind: SettingKind::Bool,
        default: "off",
    },
    // 탐색기 타입어헤드(nexa-beep 이식 · 사용자 09-19): 글자를 치면 접두 항목으로 · 한글 직접 조합 · ↑/↓ 매치 순환 · HUD.
    Entry {
        key: "explorer.typeahead",
        cat: Msg::CatExplorer,
        label: Msg::LblTypeahead,
        desc: Msg::DescTypeahead,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "explorer.typeahead_timeout_ms",
        cat: Msg::CatExplorer,
        label: Msg::LblTypeaheadTimeout,
        desc: Msg::DescTypeaheadTimeout,
        kind: SettingKind::Int {
            min: 200,
            max: 60000,
        },
        default: "2000",
    },
    Entry {
        key: "explorer.typeahead_space",
        cat: Msg::CatExplorer,
        label: Msg::LblTypeaheadSpace,
        desc: Msg::DescTypeaheadSpace,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "explorer.typeahead_special",
        cat: Msg::CatExplorer,
        label: Msg::LblTypeaheadSpecial,
        desc: Msg::DescTypeaheadSpecial,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "explorer.typeahead_pos",
        cat: Msg::CatExplorer,
        label: Msg::LblTypeaheadPos,
        desc: Msg::DescTypeaheadPos,
        kind: SettingKind::Position,
        default: "bottom_left",
    },
    Entry {
        key: "grid.scroll",
        cat: Msg::CatGrid,
        label: Msg::LblGridScroll,
        desc: Msg::DescGridScroll,
        kind: SettingKind::Choice(SCROLL_OPTS),
        default: "pixel",
    },
    // ★ 고속 스크롤(사용자 09-30 · 8영역 공통 = 편집기·결과·객체 탐색기·검색 결과·프로젝트·북마크·아웃라인·확장): 같은 방향의
    //   ↑/↓ 자동 반복·휠 틱이 짧은 간격으로 이어지면 이동량 배수(nexa-ctl `FastScroll` 전역 + `ScrollAccel`/`SpeedHud` · 관성 없음).
    Entry {
        key: "scroll.fast",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFast,
        desc: Msg::DescScrollFast,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "scroll.fast_speed",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFastSpeed,
        desc: Msg::DescScrollFastSpeed,
        kind: SettingKind::Choice(SCROLL_SPEED_OPTS),
        default: "fast",
    },
    Entry {
        key: "scroll.fast_grid_extra",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFastGridExtra,
        desc: Msg::DescScrollFastGridExtra,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "scroll.fast_hud",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFastHud,
        desc: Msg::DescScrollFastHud,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "scroll.fast_hud_pos",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFastHudPos,
        desc: Msg::DescScrollFastHudPos,
        kind: SettingKind::Position,
        default: "top_right",
    },
    Entry {
        key: "scroll.fast_hud_fade_ms",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFastHudFadeMs,
        desc: Msg::DescScrollFastHudFadeMs,
        kind: SettingKind::Int {
            min: 50,
            max: 10_000,
        },
        default: "600",
    },
    // 비노출(HIDDEN · 구현 상수): HUD 유지 시간 · 연속 판정 간격.
    Entry {
        key: "scroll.fast_hud_hold_ms",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFastHudHoldMs,
        desc: Msg::DescScrollFastHudHoldMs,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000,
        },
        default: "250",
    },
    Entry {
        key: "scroll.fast_window_ms",
        cat: Msg::CatScroll,
        label: Msg::LblScrollFastWindowMs,
        desc: Msg::DescScrollFastWindowMs,
        kind: SettingKind::Int { min: 20, max: 2000 },
        default: "160",
    },
    // 미니맵(Sublime · T-97 · 09-16).
    Entry {
        key: "editor.minimap",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimap,
        desc: Msg::DescEditorMinimap,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 자동 줄 바꿈(사용자 11-10 · View ▸ Word Wrap · 팔레트 `view.word_wrap`) — 모든 탭 공통 · 큰 파일 탭은 강제 끔.
    Entry {
        key: "editor.word_wrap",
        cat: Msg::CatEditor,
        label: Msg::LblEditorWordWrap,
        desc: Msg::DescEditorWordWrap,
        kind: SettingKind::Bool,
        default: "off",
    },
    // 탭 구분별 활성 상단 줄 색(09-22 · 09-28 사용자 "저장된/미저장/미리보기 구분별 식별선" · 빈 값 = 기본: 미저장 warn · 저장된 파일
    //   accent · 미리보기 text_dim). 미저장 = 파일이 아닌 스크립트 탭 + 저장 뒤 바뀐 파일 탭.
    Entry {
        key: "editor.tab_line_unsaved",
        cat: Msg::CatTabs,
        label: Msg::LblEditorTabLineUnsaved,
        desc: Msg::DescEditorTabLineUnsaved,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.tab_line_file",
        cat: Msg::CatTabs,
        label: Msg::LblEditorTabLineFile,
        desc: Msg::DescEditorTabLineFile,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.tab_line_preview",
        cat: Msg::CatTabs,
        label: Msg::LblEditorTabLinePreview,
        desc: Msg::DescEditorTabLinePreview,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 미저장 탭 = 탭 **이름 글자**에도 색(사용자 09-28 "포커스가 없을 때는 상단 줄로 구분이 안 된다") · 기본 켬 · 색은 빈 값 = 줄 색.
    Entry {
        key: "editor.tab_unsaved_text",
        cat: Msg::CatTabs,
        label: Msg::LblEditorTabUnsavedText,
        desc: Msg::DescEditorTabUnsavedText,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 탭 닫기 상자 표시(사용자 09-28): 기본 = 늘 보임 · hover = 탭 클릭(활성)·마우스 오버·미저장 탭에서만. 편집기 탭·결과 탭 공통.
    Entry {
        key: "editor.tab_close_show",
        cat: Msg::CatTabs,
        label: Msg::LblEditorTabCloseShow,
        desc: Msg::DescEditorTabCloseShow,
        kind: SettingKind::Choice(TAB_CLOSE_SHOW_OPTS),
        default: "always",
    },
    // ★ 탭 닫힘 뒤 포커스(사용자 10-07): 미리보기/확장(뷰) 탭 닫기 = 유지 기본(탐색을 이어 가는 뜻) · 편집기 탭 닫기 = 이동 기본.
    Entry {
        key: "tabs.close_preview_focus",
        cat: Msg::CatTabs,
        label: Msg::LblTabsClosePreviewFocus,
        desc: Msg::DescTabsClosePreviewFocus,
        kind: SettingKind::Choice(TAB_CLOSE_FOCUS_OPTS),
        default: "keep",
    },
    Entry {
        key: "tabs.close_editor_focus",
        cat: Msg::CatTabs,
        label: Msg::LblTabsCloseEditorFocus,
        desc: Msg::DescTabsCloseEditorFocus,
        kind: SettingKind::Choice(TAB_CLOSE_FOCUS_OPTS),
        default: "move",
    },
    // ★ 탭 이동 기록(사용자 10-07 · 메모리만): 켬 · 상한 · 닫힘 뒤 선택에 적용 · (안 쓸 때) 이전/다음 — `DEPENDS`로 잠금.
    Entry {
        key: "tabs.history",
        cat: Msg::CatTabs,
        label: Msg::LblTabsHistory,
        desc: Msg::DescTabsHistory,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tabs.history_max",
        cat: Msg::CatTabs,
        label: Msg::LblTabsHistoryMax,
        desc: Msg::DescTabsHistoryMax,
        kind: SettingKind::Int { min: 2, max: 200 },
        default: "20",
    },
    Entry {
        key: "tabs.close_use_history",
        cat: Msg::CatTabs,
        label: Msg::LblTabsCloseUseHistory,
        desc: Msg::DescTabsCloseUseHistory,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tabs.close_select",
        cat: Msg::CatTabs,
        label: Msg::LblTabsCloseSelect,
        desc: Msg::DescTabsCloseSelect,
        kind: SettingKind::Choice(TAB_CLOSE_SELECT_OPTS),
        default: "next",
    },
    Entry {
        key: "editor.tab_unsaved_color",
        cat: Msg::CatTabs,
        label: Msg::LblEditorTabUnsavedColor,
        desc: Msg::DescEditorTabUnsavedColor,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 동시 편집(사용자 09-22): 탭 바에서 Shift/Ctrl+클릭으로 나란히 보이는 탭 수 상한.
    Entry {
        key: "editor.split_max",
        cat: Msg::CatEditor,
        label: Msg::LblEditorSplitMax,
        desc: Msg::DescEditorSplitMax,
        kind: SettingKind::Int { min: 1, max: 4 },
        default: "3",
    },
    // ★ T-135: 동시 편집 칸을 놓는 방식 — 기본 = 열(종전 동작 그대로).
    Entry {
        key: "editor.split_layout",
        cat: Msg::CatEditor,
        label: nsql_i18n::area::SetEditorMsg::LblSplitLayout.msg(),
        desc: nsql_i18n::area::SetEditorMsg::DescSplitLayout.msg(),
        kind: SettingKind::Choice(SPLIT_LAYOUT_OPTS),
        default: "columns",
    },
    Entry {
        key: "editor.minimap_width",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapWidth,
        desc: Msg::DescEditorMinimapWidth,
        kind: SettingKind::Int { min: 20, max: 400 },
        // 09-24 사용자: 160 → 120.
        default: "120",
    },
    // ★ T-110 2-5(10-30 · docs/46): 본문이 이 열 수보다 좁으면 미니맵을 숨긴다(설정은 유지) · 0 = 늘 표시.
    Entry {
        key: "editor.minimap_min_cols",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapMinCols,
        desc: Msg::DescEditorMinimapMinCols,
        kind: SettingKind::Int { min: 0, max: 300 },
        default: "60",
    },
    // ★ T-110 3-2·3-3(10-31 · docs/46 3순위): 배율(행당 px · auto = 문서가 띠에 다 들어가는 가장 큰 값) · 배치(오른쪽/왼쪽 = 거터 옆).
    Entry {
        key: "editor.minimap_scale",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapScale,
        desc: Msg::DescEditorMinimapScale,
        kind: SettingKind::Choice(MINIMAP_SCALE_OPTS),
        default: "2",
    },
    Entry {
        key: "editor.minimap_side",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapSide,
        desc: Msg::DescEditorMinimapSide,
        kind: SettingKind::Choice(MINIMAP_SIDE_OPTS),
        default: "right",
    },
    // ★ T-110 3-1(10-31 · docs/46 3순위): 자동 숨김 — 마우스 이동·휠 뒤 1.2초만 띠를 그린다(자리는 유지 · 본문 안 흔들림 · 기본 끔).
    Entry {
        key: "editor.minimap_autohide",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapAutohide,
        desc: Msg::DescEditorMinimapAutohide,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ T-78(11-05 · D-380 · docs/35 §4): 구문 색 프리셋 — nexa(기본 팔레트) · dbeaver · golden(설치본 실측값 · 라이트/다크 각각).
    Entry {
        key: "editor.color_preset",
        cat: Msg::CatEditor,
        label: Msg::LblEditorColorPreset,
        desc: Msg::DescEditorColorPreset,
        kind: SettingKind::Choice(COLOR_PRESET_OPTS),
        default: "nexa",
    },
    // ★ T-78 ⓑ(11-22): 구문 색 개별 덮어쓰기(`#RRGGBB` · 빈 값 = 위 프리셋의 값 · 라이트·다크 공용 한 벌 · 색 창 [고르기]).
    Entry {
        key: "editor.syntax_keyword_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxKeywordColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_string_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxStringColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_comment_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxCommentColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_number_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxNumberColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_datatype_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxDatatypeColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_function_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxFunctionColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_bind_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxBindColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_delimiter_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxDelimiterColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.syntax_command_color",
        cat: Msg::CatEditor,
        label: Msg::LblSyntaxCommandColor,
        desc: Msg::DescSyntaxColor,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ T-78(11-05 · D-54/D-380): 선택 블록 불투명도 %(100 = 불투명 종전 · 낮추면 Golden식 반투명 워시 · 글자 색 유지 · nexa-ctl `set_selection_alpha`).
    Entry {
        key: "editor.selection_opacity",
        cat: Msg::CatEditor,
        label: Msg::LblEditorSelectionOpacity,
        desc: Msg::DescEditorSelectionOpacity,
        kind: SettingKind::Int { min: 10, max: 100 },
        default: "100",
    },
    // ★ T-110 3-4(10-31 · docs/46 3순위): 섹션 헤더 — 주석 구분선(`-- ====` · `#region` · `MARK:`)의 라벨을 미니맵에 작은 글자로(기본 끔).
    Entry {
        key: "editor.minimap_sections",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapSections,
        desc: Msg::DescEditorMinimapSections,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ T-110 2-4(10-30 · docs/46): 저장 이후 바뀐 줄을 미니맵 왼쪽 가장자리에(거터 diff 띠와 같은 원천 · 기본 끔).
    Entry {
        key: "editor.minimap_dirty",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapDirty,
        desc: Msg::DescEditorMinimapDirty,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ T-110 2-3(10-30 · docs/46): git HEAD 대비 바뀐 줄을 미니맵 왼쪽 안쪽 열에(상태줄 git 부품이 HEAD 본문을 받는다 · 기본 켬 · 파일 탭만).
    Entry {
        key: "editor.minimap_git",
        cat: Msg::CatEditor,
        label: Msg::LblEditorMinimapGit,
        desc: Msg::DescEditorMinimapGit,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.minimap_box_color",
        cat: Msg::CatEditor,
        label: Msg::LblMinimapBoxColor,
        desc: Msg::DescMinimapBoxColor,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.minimap_border",
        cat: Msg::CatEditor,
        label: Msg::LblMinimapBorder,
        desc: Msg::DescMinimapBorder,
        kind: SettingKind::Bool,
        default: "off",
    },
    // 미니맵 1순위(docs/46 §2 · T-110): 뷰포트 표시 · 클릭 동작 · 찾기 띠 · 오류 줄.
    Entry {
        key: "editor.minimap_viewport",
        cat: Msg::CatEditor,
        label: Msg::LblMinimapViewport,
        desc: Msg::DescMinimapViewport,
        kind: SettingKind::Choice(MINIMAP_VIEWPORT_OPTS),
        default: "always",
    },
    Entry {
        key: "editor.minimap_click",
        cat: Msg::CatEditor,
        label: Msg::LblMinimapClick,
        desc: Msg::DescMinimapClick,
        kind: SettingKind::Choice(MINIMAP_CLICK_OPTS),
        default: "center",
    },
    Entry {
        key: "editor.minimap_find",
        cat: Msg::CatEditor,
        label: Msg::LblMinimapFind,
        desc: Msg::DescMinimapFind,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.minimap_errors",
        cat: Msg::CatEditor,
        label: Msg::LblMinimapErrors,
        desc: Msg::DescMinimapErrors,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-371(131차 win · 사용자 10-19): 실행 오류 위치로 캐럿 이동.
    Entry {
        key: "editor.error_goto",
        cat: Msg::CatEditor,
        label: Msg::LblErrorGoto,
        desc: Msg::DescErrorGoto,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-372(132차 win · 사용자 10-20): 구문 오류의 서버 위치(파서가 포기한 지점) **앞 구간**에서 키워드 오타를 찾아 첫 후보로 캐럿.
    //   별도 부품(nsql-script `errsuspect` · 메타는 캐시만 · 왕복 0) · 향상 모드 = 강제 끔(`perf::BOOST` 한 곳에서 일괄 · 별도 키 없음).
    Entry {
        key: "editor.error_analyze",
        cat: Msg::CatEditor,
        label: Msg::LblErrorAnalyze,
        desc: Msg::DescErrorAnalyze,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.error_analyze_budget_ms",
        cat: Msg::CatEditor,
        label: Msg::LblErrorAnalyzeBudgetMs,
        desc: Msg::DescErrorAnalyzeBudgetMs,
        kind: SettingKind::Int { min: 1, max: 500 },
        default: "20",
    },
    // 편집기 휠 단위(사용자 09-16 · 픽셀 스크롤 도입과 함께 그리드와 같은 선택지).
    Entry {
        key: "editor.scroll",
        cat: Msg::CatEditor,
        label: Msg::LblEditorScroll,
        desc: Msg::DescEditorScroll,
        kind: SettingKind::Choice(SCROLL_OPTS),
        default: "pixel",
    },
    // ★ 단축키(사용자 09-15) — 값 문법은 `nexa-sql::keymap`(Sublime Text 기본 · 비우면 플랫폼 기본).
    Entry {
        key: "key.preset",
        cat: Msg::CatKeys,
        label: Msg::LblKeyPreset,
        desc: Msg::DescKeyPreset,
        kind: SettingKind::Choice(KEY_PRESET_OPTS),
        default: "auto",
    },
    Entry {
        key: "key.view.palette",
        cat: Msg::CatKeys,
        label: Msg::MnCommandPalette,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.file.new",
        cat: Msg::CatKeys,
        label: Msg::MnNew,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.file.close_tab",
        cat: Msg::CatKeys,
        label: Msg::MnCloseTab,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.tab.next",
        cat: Msg::CatKeys,
        label: Msg::MnNextTab,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.tab.prev",
        cat: Msg::CatKeys,
        label: Msg::MnPrevTab,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.run.statement",
        cat: Msg::CatKeys,
        label: Msg::MnRunStatement,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.run.all",
        cat: Msg::CatKeys,
        label: Msg::MnRunAll,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.run.commit",
        cat: Msg::CatKeys,
        label: Msg::MnCommit,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.run.rollback",
        cat: Msg::CatKeys,
        label: Msg::MnRollback,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.run.explain",
        cat: Msg::CatKeys,
        label: Msg::MnExplain,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.conn.toggle",
        cat: Msg::CatKeys,
        label: Msg::MnConnect,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.view.log",
        cat: Msg::CatKeys,
        label: Msg::MnLogWindow,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.view.theme",
        cat: Msg::CatKeys,
        label: Msg::MnTheme,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.view.lang",
        cat: Msg::CatKeys,
        label: Msg::MnLanguage,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.view.colors",
        cat: Msg::CatKeys,
        label: Msg::MnColors,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 객체 상세 패널(docs/86 · T-223 · 09-25): View ▸ Object Details · 높이(스플리터 자동 기억) · 축소 상태.
    Entry {
        key: "explorer.details",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerDetails,
        desc: Msg::DescExplorerDetails,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "explorer.details_h",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerDetailsH,
        desc: Msg::DescExplorerDetailsH,
        kind: SettingKind::Int { min: 80, max: 1200 },
        default: "240",
    },
    Entry {
        key: "explorer.details_collapsed",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerDetailsCollapsed,
        desc: Msg::DescExplorerDetailsCollapsed,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "explorer.width",
        cat: Msg::CatExplorer,
        label: Msg::LblExplorerWidth,
        desc: Msg::DescExplorerWidth,
        // 최소 200(사용자 10-13 · 종전 160 = 확장 패널 버튼 행이 밖으로 나갔다).
        kind: SettingKind::Int { min: 200, max: 800 },
        default: "260",
    },
    // ★ 편집기 · 결과 영역 최소 높이(사용자 10-09): 분할 비율·스플리터가 이 아래로 내려가지 않는다(논리 px · 창이 더 작으면 비례).
    Entry {
        key: "layout.editor_min_px",
        cat: Msg::CatWindow,
        label: Msg::LblLayoutEditorMin,
        desc: Msg::DescLayoutEditorMin,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "120",
    },
    Entry {
        key: "layout.result_min_px",
        cat: Msg::CatWindow,
        label: Msg::LblLayoutResultMin,
        desc: Msg::DescLayoutResultMin,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "120",
    },
    // 편집기/결과 상하 분할 비율 — 스플리터 드래그로 바뀌고 자동 기억(HIDDEN · 사용자 09-16).
    Entry {
        key: "layout.editor_split_pct",
        cat: Msg::CatEditor,
        label: Msg::LblEditorSplit,
        desc: Msg::DescEditorSplit,
        kind: SettingKind::Int { min: 10, max: 90 },
        default: "50",
    },
    Entry {
        key: "key.view.explorer",
        cat: Msg::CatKeys,
        label: Msg::MnExplorer,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.view.keys",
        cat: Msg::CatKeys,
        label: Msg::MnKeys,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 파일 대화상자(T-74) — 마지막 폴더·최근 파일·숨김 표시(자동 기억 · HIDDEN).
    Entry {
        key: "file.last_dir",
        cat: Msg::CatFiles,
        label: Msg::LblFileLastDir,
        desc: Msg::DescFileLastDir,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "file.recent",
        cat: Msg::CatFiles,
        label: Msg::LblFileRecent,
        desc: Msg::DescFileRecent,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 프로젝트(docs/67 · 사용자 09-22): 마지막/최근 프로젝트 파일 · 미리보기 탭 · 필터 열거 상한.
    Entry {
        key: "project.last",
        cat: Msg::CatProject,
        label: Msg::LblProjectLast,
        desc: Msg::DescProjectLast,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "project.recent",
        cat: Msg::CatProject,
        label: Msg::LblProjectRecent,
        desc: Msg::DescProjectRecent,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ T-172 (A)(D-494): 못 찾은 프로젝트 폴더의 이 PC 자리(고유 번호|폴더 열쇠|경로 · 화면 비노출 · 프로젝트 파일 밖 = PC마다 다른 값).
    Entry {
        key: "project.pc_paths",
        cat: Msg::CatProject,
        label: Msg::LblProjectPcPaths,
        desc: Msg::DescProjectPcPaths,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ T-172 (D-188 · 사용자 확정 11-21): 저장할 때 절대 경로로 남는 것이 있으면 로그 한 줄(저장은 막지 않는다).
    Entry {
        key: "project.warn_absolute",
        cat: Msg::CatProject,
        label: Msg::LblProjectWarnAbsolute,
        desc: Msg::DescProjectWarnAbsolute,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "project.restore_last",
        cat: Msg::CatProject,
        label: Msg::LblProjectRestoreLast,
        desc: Msg::DescProjectRestoreLast,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ T-165 P3 ②(10-30 D-181 · 10-31 구현): 파일 모드(프로젝트 없음)에서도 종료 때 미저장 탭을 묻지 않고 보존 → 다음 기동에 복원
    //   (Sublime hot_exit · 원천 = `<설정 폴더>/workspaces/hot-exit.nsql-project` · 프로젝트 모드는 프로젝트 파일이 이미 보존). `off` = 탭마다 묻기.
    Entry {
        key: "project.hot_exit",
        cat: Msg::CatProject,
        label: Msg::LblProjectHotExit,
        desc: Msg::DescProjectHotExit,
        kind: SettingKind::Choice(HOT_EXIT_OPTS),
        default: "always",
    },
    Entry {
        key: "project.preview_tab",
        cat: Msg::CatProject,
        label: Msg::LblProjectPreviewTab,
        desc: Msg::DescProjectPreviewTab,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "project.icons",
        cat: Msg::CatProject,
        label: Msg::LblProjectIcons,
        desc: Msg::DescProjectIcons,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "project.auto_reveal",
        cat: Msg::CatProject,
        label: Msg::LblProjectAutoReveal,
        desc: Msg::DescProjectAutoReveal,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 프로젝트 자동 저장(사용자 09-23): 기본 켬 · 30초(작업 환경 JSON은 작고 바뀔 때만 쓴다 — 손실 창 ≤ 30초 · 디스크 부하 0에 가깝다).
    Entry {
        key: "project.autosave",
        cat: Msg::CatProject,
        label: Msg::LblProjectAutosave,
        desc: Msg::DescProjectAutosave,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "project.backup_days",
        cat: Msg::CatProject,
        label: Msg::LblProjectBackupDays,
        desc: Msg::DescProjectBackupDays,
        kind: SettingKind::Int { min: 1, max: 365 },
        default: "7",
    },
    // ★ T-165 P3 ①(70 §4 · 10-31 · HIDDEN): 한 틱에 쓰기 스레드로 보내는 스냅숏 수 상한(프레임 예산 · 39 §2).
    Entry {
        key: "project.backup_batch",
        cat: Msg::CatProject,
        label: Msg::LblProjectBackupBatch,
        desc: Msg::DescProjectBackupBatch,
        kind: SettingKind::Int { min: 1, max: 64 },
        default: "8",
    },
    Entry {
        key: "project.autosave_secs",
        cat: Msg::CatProject,
        label: Msg::LblProjectAutosaveSecs,
        desc: Msg::DescProjectAutosaveSecs,
        kind: SettingKind::Int { min: 5, max: 3600 },
        default: "30",
    },
    // ★ 감시된 변경(탭·본문·활성 탭·폴더·선택)은 최초 변경 + 이 시간에 1회 저장(사용자 09-28 · 70 §7 · 09-30 ms 단위).
    Entry {
        key: "project.autosave_change_ms",
        cat: Msg::CatProject,
        label: Msg::LblProjectAutosaveChangeMs,
        desc: Msg::DescProjectAutosaveChangeMs,
        kind: SettingKind::Int {
            min: 100,
            max: 3_600_000,
        },
        default: "10000",
    },
    // 미저장 본문 보관 상한 = 탭 하나 기준(사용자 09-30 · 프로젝트 파일 본문 + 백업 스냅숏 공통 · 종전 상수 1 MB/8 MB) · 0 = 무제한.
    Entry {
        key: "project.unsaved_max_mb",
        cat: Msg::CatProject,
        label: Msg::LblProjectUnsavedMaxMb,
        desc: Msg::DescProjectUnsavedMaxMb,
        kind: SettingKind::Int { min: 0, max: 4096 },
        default: "8",
    },
    Entry {
        key: "project.scan_max",
        cat: Msg::CatProject,
        label: Msg::LblProjectScanMax,
        desc: Msg::DescProjectScanMax,
        kind: SettingKind::Int {
            min: 0,
            max: 2_000_000,
        },
        default: "0",
    },
    // 필터 열거 워커 스레드 수(사용자 09-23 "별도 스레드 · 분할 병렬" · 39 §3 부하원) — 0 = 코어 수/2.
    // ★ D-259/260(10-07 · 105 §3): 색인·검색에서 건너뛸 폴더 이름(쉼표) — 빌드 산출물·VCS가 열거의 대부분(협업 실측 target/ 수십만).
    // ★ 파일 색인 TTL(T-299 ③ · 10-07): 이 시간 안에 다시 열면 재열거 생략 · 0 = 열 때마다 · 앱이 아는 변경(새 파일 저장 · 제외 변경)은 즉시 낡음.
    Entry {
        key: "project.index_ttl_secs",
        cat: Msg::CatProject,
        label: Msg::LblProjectIndexTtl,
        desc: Msg::DescProjectIndexTtl,
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "60",
    },
    // ★ Go to Anything 파일 목록 재사용(T-559 · 12-05 · 39 §3 부하원 = 메모리): 준비한 목록(라벨 · 소문자)을 열기 사이에 다시 쓴다 ·
    //   이 시간 동안 안 쓰면 놓는다 · 0 = 끔(열 때마다 새로).
    Entry {
        key: "project.goto_cache_secs",
        cat: Msg::CatProject,
        label: nsql_i18n::area::SetProjectMsg::LblGotoCacheSecs.msg(),
        desc: nsql_i18n::area::SetProjectMsg::DescGotoCacheSecs.msg(),
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "300",
    },
    // ★ T-172 ①(D-583 ①): 열 때 자리 없는 경로 변수가 있으면 경로 변수 창을 연다(끔 = 로그 한 줄만 · 자동 시험은 끄고 돈다).
    Entry {
        key: "project.ask_path_vars",
        cat: Msg::CatProject,
        label: nsql_i18n::area::SetProjectMsg::LblAskPathVars.msg(),
        desc: nsql_i18n::area::SetProjectMsg::DescAskPathVars.msg(),
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 폴더 변경 감시(T-293 · D-263 · 10-07): 켬 · 묶음 시간 · 성능 프로필 low = 끔(39 §3 부하원 = 스레드 루트+1 · 유휴 CPU 0).
    // ★ 다중 인스턴스 동기화(docs/67 §9 · 사용자 11-19): 다른 인스턴스가 프로젝트 파일을 바꿨을 때 — 파일의 `file.external_change`와 같은 꼴.
    Entry {
        key: "project.external_change",
        cat: Msg::CatProject,
        label: Msg::LblProjExtChange,
        desc: Msg::DescProjExtChange,
        kind: SettingKind::Choice(EXT_CHANGE_OPTS),
        default: "auto",
    },
    Entry {
        key: "project.watch",
        cat: Msg::CatProject,
        label: Msg::LblProjectWatch,
        desc: Msg::DescProjectWatch,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "project.watch_debounce_ms",
        cat: Msg::CatProject,
        label: Msg::LblProjectWatchDebounce,
        desc: Msg::DescProjectWatchDebounce,
        kind: SettingKind::Int { min: 50, max: 5000 },
        default: "400",
    },
    Entry {
        key: "project.exclude",
        cat: Msg::CatProject,
        label: Msg::LblProjectExclude,
        desc: Msg::DescProjectExclude,
        kind: SettingKind::Text,
        default: ".git,.svn,.hg,node_modules,target,.nsql",
    },
    // ★ T-290(216차 · 11-01): Goto Anything 색인이 각 루트의 최상위 `.gitignore`를 간이 해석(깊은 .gitignore는 안 봄 · 탐색기 트리·파일 검색은 별도).
    Entry {
        key: "project.gitignore",
        cat: Msg::CatProject,
        label: Msg::LblProjectGitignore,
        desc: Msg::DescProjectGitignore,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "project.scan_threads",
        cat: Msg::CatProject,
        label: Msg::LblProjectScanThreads,
        desc: Msg::DescProjectScanThreads,
        kind: SettingKind::Int { min: 0, max: 16 },
        default: "4",
    },
    Entry {
        key: "file.show_hidden",
        cat: Msg::CatFiles,
        label: Msg::LblFileShowHidden,
        desc: Msg::DescFileShowHidden,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "file.show_dot",
        cat: Msg::CatFiles,
        label: Msg::LblFileShowDot,
        desc: Msg::DescFileShowDot,
        kind: SettingKind::Bool,
        default: "on",
    },
    // 줄끝(docs/38 · 사용자 09-16 · DBeaver ▸ General ▸ Workspace "New text file line delimiter" 분류 = Files).
    Entry {
        key: "file.eol_new",
        cat: Msg::CatFiles,
        label: Msg::LblEolNew,
        desc: Msg::DescEolNew,
        kind: SettingKind::Choice(EOL_NEW_OPTS),
        default: "auto",
    },
    // ── 큰 파일(docs/59 §4 · T-141 · T-143).
    Entry {
        key: "file.large_l1_mb",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeL1Mb,
        desc: Msg::DescLargeL1,
        kind: SettingKind::Int { min: 0, max: 4096 },
        default: "5",
    },
    Entry {
        key: "file.large_l1_lines",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeL1Lines,
        desc: Msg::DescLargeL1,
        kind: SettingKind::Int {
            min: 0,
            max: 100_000_000,
        },
        default: "100000",
    },
    Entry {
        key: "file.large_l2_mb",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeL2Mb,
        desc: Msg::DescLargeL2,
        kind: SettingKind::Int { min: 0, max: 4096 },
        default: "20",
    },
    Entry {
        key: "file.large_l2_lines",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeL2Lines,
        desc: Msg::DescLargeL2,
        kind: SettingKind::Int {
            min: 0,
            max: 100_000_000,
        },
        default: "300000",
    },
    // 큰 파일 단계별 기능 제한(사용자 09-21): 확장 효과(괄호 색·짝 표 등 — Rainbow Pairs)와 구문 강조를 끄기 시작하는 단계.
    Entry {
        key: "file.large_ext_level",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeExtLevel,
        desc: Msg::DescLargeExtLevel,
        kind: SettingKind::Choice(LARGE_LEVEL_OPTS),
        default: "l1",
    },
    Entry {
        key: "file.large_syntax_level",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeSyntaxLevel,
        desc: Msg::DescLargeSyntaxLevel,
        kind: SettingKind::Choice(LARGE_LEVEL_OPTS),
        default: "l2",
    },
    Entry {
        key: "file.large_ask_mb",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeAskMb,
        desc: Msg::DescLargeAskMb,
        kind: SettingKind::Int { min: 0, max: 65536 },
        default: "50",
    },
    Entry {
        key: "file.large_head_mb",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLargeHeadMb,
        desc: Msg::DescLargeHeadMb,
        kind: SettingKind::Int { min: 1, max: 1024 },
        default: "8",
    },
    // ★ 다중 열기 상한(사용자 09-22): 대화상자에서 여러 파일을 골라도 이 개수까지만(고른 순서).
    Entry {
        key: "file.open_max",
        cat: Msg::CatFiles,
        label: Msg::LblFileOpenMax,
        desc: Msg::DescFileOpenMax,
        kind: SettingKind::Int { min: 1, max: 50 },
        default: "10",
    },
    Entry {
        key: "file.async_load_mb",
        cat: Msg::CatLargeFiles,
        label: Msg::LblAsyncLoadMb,
        desc: Msg::DescAsyncLoadMb,
        kind: SettingKind::Int { min: 1, max: 4096 },
        default: "8",
    },
    Entry {
        key: "file.load_progress_ms",
        cat: Msg::CatLargeFiles,
        label: Msg::LblLoadProgressMs,
        desc: Msg::DescLoadProgressMs,
        kind: SettingKind::Int { min: 0, max: 10000 },
        default: "300",
    },
    // ── 외부 파일 변경(docs/58 · T-140).
    Entry {
        key: "file.external_change",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtChange,
        desc: Msg::DescExtChange,
        kind: SettingKind::Choice(EXT_CHANGE_OPTS),
        default: "auto",
    },
    Entry {
        key: "file.external_merge",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtMerge,
        desc: Msg::DescExtMerge,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "file.external_check",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtCheck,
        desc: Msg::DescExtCheck,
        kind: SettingKind::Choice(EXT_CHECK_OPTS),
        default: "focus_poll",
    },
    Entry {
        key: "file.external_poll_ms",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtPollMs,
        desc: Msg::DescExtPollMs,
        kind: SettingKind::Int { min: 0, max: 60000 },
        default: "2000",
    },
    // ★ T-300(사용자 10-07): 외부 변경이 본문에 반영될 때 토스트로 알린다(변경 없는 탭 자동 채택 · 다시 읽기 · 자동 병합).
    Entry {
        key: "file.external_notify",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtNotify,
        desc: Msg::DescExtNotify,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "file.external_merge_max_kb",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtMergeMaxKb,
        desc: Msg::DescExtMergeMaxKb,
        kind: SettingKind::Int {
            min: 16,
            max: 65536,
        },
        default: "2048",
    },
    Entry {
        key: "file.external_settle_ms",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtSettleMs,
        desc: Msg::DescExtSettleMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "300",
    },
    Entry {
        key: "file.external_backup_keep",
        cat: Msg::CatExternalChanges,
        label: Msg::LblExtBackupKeep,
        desc: Msg::DescExtBackupKeep,
        kind: SettingKind::Int { min: 0, max: 200 },
        default: "10",
    },
    Entry {
        key: "file.overwrite_confirm_ms",
        cat: Msg::CatFiles,
        label: Msg::LblOverwriteConfirmMs,
        desc: Msg::DescOverwriteConfirmMs,
        kind: SettingKind::Int { min: 0, max: 60000 },
        default: "5000",
    },
    Entry {
        key: "file.eol_save",
        cat: Msg::CatFiles,
        label: Msg::LblEolSave,
        desc: Msg::DescEolSave,
        kind: SettingKind::Choice(EOL_SAVE_OPTS),
        default: "keep",
    },
    Entry {
        key: "key.file.open",
        cat: Msg::CatKeys,
        label: Msg::MnOpen,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.file.save",
        cat: Msg::CatKeys,
        label: Msg::MnSave,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.file.save_as",
        cat: Msg::CatKeys,
        label: Msg::MnSaveAs,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.expand_selection",
        cat: Msg::CatKeys,
        label: Msg::MnExpandSelection,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.select_all_occurrences",
        cat: Msg::CatKeys,
        label: Msg::MnSelectAllOccurrences,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.skip_occurrence",
        cat: Msg::CatKeys,
        label: Msg::MnSkipOccurrence,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.prefs",
        cat: Msg::CatKeys,
        label: Msg::MnPreferences,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.conn.disconnect",
        cat: Msg::CatKeys,
        label: Msg::TipDisconnect,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.find",
        cat: Msg::CatKeys,
        label: Msg::MnFind,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.replace",
        cat: Msg::CatKeys,
        label: Msg::MnReplace,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.find_next",
        cat: Msg::CatKeys,
        label: Msg::MnFindNext,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.find_prev",
        cat: Msg::CatKeys,
        label: Msg::MnFindPrev,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.undo",
        cat: Msg::CatKeys,
        label: Msg::MnUndo,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.redo",
        cat: Msg::CatKeys,
        label: Msg::MnRedo,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.soft_undo",
        cat: Msg::CatKeys,
        label: Msg::MnSoftUndo,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.soft_redo",
        cat: Msg::CatKeys,
        label: Msg::MnSoftRedo,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.cut",
        cat: Msg::CatKeys,
        label: Msg::MnCut,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.copy",
        cat: Msg::CatKeys,
        label: Msg::MnCopy,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.paste",
        cat: Msg::CatKeys,
        label: Msg::MnPaste,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.edit.select_all",
        cat: Msg::CatKeys,
        label: Msg::MnSelectAll,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 가린 입력란(비밀번호) 입력 언어 안내(3-OS · `imehint.rs`) + Linux 전용 종속 = ibus 패널 구독(`imewatch.rs` · 09-27).
    //   Windows/macOS는 OS 키보드 레이아웃 API로 바로 판정하므로 구독 설정이 없다(사용자 09-28 "이름과 설명 확인").
    Entry {
        key: "input.ime_hint",
        cat: Msg::CatInput,
        label: Msg::LblImeHint,
        desc: Msg::DescImeHint,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "input.ime_hint_watch",
        cat: Msg::CatInput,
        label: Msg::LblImeHintWatch,
        desc: Msg::DescImeHintWatch,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "input.scroll_natural",
        cat: Msg::CatInput,
        label: Msg::LblScrollNatural,
        desc: Msg::DescScrollNatural,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "input.hangul_compose",
        cat: Msg::CatInput,
        label: Msg::LblHangulCompose,
        desc: Msg::DescHangulCompose,
        kind: SettingKind::Choice(HANGUL_COMPOSE_OPTS),
        default: "auto",
    },
    Entry {
        key: "statusbar.git",
        cat: Msg::CatWindow,
        label: Msg::LblStatusGit,
        desc: Msg::DescStatusGit,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 프로젝트 자동 저장 표식(사용자 09-28): 켜짐/꺼짐 · 클릭 = 자동 저장 폴더(프로젝트 파일 폴더 · 폴더 모드 = `.nsql`)를 OS 탐색기로.
    Entry {
        key: "statusbar.autosave",
        cat: Msg::CatWindow,
        label: Msg::LblStatusAutosave,
        desc: Msg::DescStatusAutosave,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 상태바 오른쪽 항목의 순서·표시(사용자 10-04 · nexa-ctl `order` 문법 `tx:1|mem:0|…` · 빈 값 = 기본 · 편집 = 설정 창 [편집…] → 조정 창).
    // ★ 서버 유형 배지(사용자 10-08): 켬 = 접속된 탭이면 늘 3자리 약어(NON · DEV · TST · PRD) · 끔 = 늘 숨김(종전 = PRD·TST만).
    Entry {
        key: "statusbar.env_badge",
        cat: Msg::CatWindow,
        label: Msg::LblStatusEnvBadge,
        desc: Msg::DescStatusEnvBadge,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "statusbar.layout",
        cat: Msg::CatWindow,
        label: Msg::LblStatusLayout,
        desc: Msg::DescStatusLayout,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "statusbar.git_secs",
        cat: Msg::CatWindow,
        label: Msg::LblStatusGitSecs,
        desc: Msg::DescStatusGitSecs,
        kind: SettingKind::Int { min: 2, max: 600 },
        default: "15",
    },
    // ★ 주 창 최소 크기(T-590 · D-611 ⑧ · 논리 px · 다음 실행부터): 이보다 좁히면 상태줄 칸이 빠지기 시작한다.
    Entry {
        key: "window.min_width",
        cat: Msg::CatWindow,
        label: nsql_i18n::area::SetWindowMsg::LblWindowMinWidth.msg(),
        desc: nsql_i18n::area::SetWindowMsg::DescWindowMinWidth.msg(),
        kind: SettingKind::Int {
            min: 320,
            max: 3000,
        },
        default: "720",
    },
    Entry {
        key: "window.min_height",
        cat: Msg::CatWindow,
        label: nsql_i18n::area::SetWindowMsg::LblWindowMinHeight.msg(),
        desc: nsql_i18n::area::SetWindowMsg::DescWindowMinHeight.msg(),
        kind: SettingKind::Int {
            min: 240,
            max: 2000,
        },
        default: "400",
    },
    // 창 크기 기억(사용자 09-17 · 숨김 · "w,h" 논리 px · 닫힐 때 앱이 쓴다).
    Entry {
        key: "window.main_size",
        cat: Msg::CatWindow,
        label: Msg::LblWindowSizeMemo,
        desc: Msg::DescWindowSizeMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.login_size",
        cat: Msg::CatWindow,
        label: Msg::LblWindowSizeMemo,
        desc: Msg::DescWindowSizeMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.log_size",
        cat: Msg::CatWindow,
        label: Msg::LblWindowSizeMemo,
        desc: Msg::DescWindowSizeMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.sessions_size",
        cat: Msg::CatWindow,
        label: Msg::LblWindowSizeMemo,
        desc: Msg::DescWindowSizeMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.findobj_size",
        cat: Msg::CatWindow,
        label: Msg::LblWindowSizeMemo,
        desc: Msg::DescWindowSizeMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.txlog_size",
        cat: Msg::CatWindow,
        label: Msg::LblWindowSizeMemo,
        desc: Msg::DescWindowSizeMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.prefs_size",
        cat: Msg::CatWindow,
        label: Msg::LblWindowSizeMemo,
        desc: Msg::DescWindowSizeMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.main_pos",
        cat: Msg::CatWindow,
        label: Msg::LblWindowPosMemo,
        desc: Msg::DescWindowPosMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.findobj_pos",
        cat: Msg::CatWindow,
        label: Msg::LblWindowPosMemo,
        desc: Msg::DescWindowPosMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.login_pos",
        cat: Msg::CatWindow,
        label: Msg::LblWindowPosMemo,
        desc: Msg::DescWindowPosMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.log_pos",
        cat: Msg::CatWindow,
        label: Msg::LblWindowPosMemo,
        desc: Msg::DescWindowPosMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.sessions_pos",
        cat: Msg::CatWindow,
        label: Msg::LblWindowPosMemo,
        desc: Msg::DescWindowPosMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.txlog_pos",
        cat: Msg::CatWindow,
        label: Msg::LblWindowPosMemo,
        desc: Msg::DescWindowPosMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.prefs_pos",
        cat: Msg::CatWindow,
        label: Msg::LblWindowPosMemo,
        desc: Msg::DescWindowPosMemo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "window.monitor",
        cat: Msg::CatWindow,
        label: Msg::LblWindowMonitor,
        desc: Msg::DescWindowMonitor,
        kind: SettingKind::Int { min: 0, max: 8 },
        default: "0",
    },
    Entry {
        key: "window.always_on_top",
        cat: Msg::CatWindow,
        label: Msg::LblWindowOnTop,
        desc: Msg::DescWindowOnTop,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 창 투명도(nexa-dir3 DR-22·T-199·GAP-039 반영 · 사용자 11-06): 값 = **투명도 %**(0 = 불투명 · 상한 90 · dir3와 같은 방향) ·
    //   포커스 있을 때 / 없을 때 둘 · 대화상자가 포커스를 가져도 메인을 활성으로 봄 · 비활성 적용 유예(ms · 숨김) · 성능 향상 모드 = 0 강제(perf.rs).
    Entry {
        key: "window.transparency",
        cat: Msg::CatWindow,
        label: Msg::LblWindowTransparency,
        desc: Msg::DescWindowTransparency,
        kind: SettingKind::Int { min: 0, max: 90 },
        default: "5",
    },
    Entry {
        key: "window.transparency_blur",
        cat: Msg::CatWindow,
        label: Msg::LblWindowTransparencyBlur,
        desc: Msg::DescWindowTransparencyBlur,
        kind: SettingKind::Int { min: 0, max: 90 },
        default: "10",
    },
    Entry {
        key: "window.dialog_keeps_active",
        cat: Msg::CatWindow,
        label: Msg::LblWindowDialogKeepsActive,
        desc: Msg::DescWindowDialogKeepsActive,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "window.blur_grace_ms",
        cat: Msg::CatWindow,
        label: Msg::LblWindowBlurGraceMs,
        desc: Msg::DescWindowBlurGraceMs,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "150",
    },
    Entry {
        key: "window.focus",
        cat: Msg::CatWindow,
        label: Msg::LblWindowFocus,
        desc: Msg::DescWindowFocus,
        kind: SettingKind::Choice(WINDOW_FOCUS_OPTS),
        default: "group",
    },
    Entry {
        key: "probe.enabled",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeEnabled,
        desc: Msg::DescProbeEnabled,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "probe.max_retries",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeMaxRetries,
        desc: Msg::DescProbeMaxRetries,
        kind: SettingKind::Int { min: 0, max: 20 },
        default: "5",
    },
    Entry {
        key: "probe.timeout_ms",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeTimeout,
        desc: Msg::DescProbeTimeout,
        kind: SettingKind::Int {
            min: 100,
            max: 30_000,
        },
        default: "2000",
    },
    // T-249: 이름 풀이 캐시(HIDDEN · 39 §DNS 재풀이).
    Entry {
        key: "probe.dns_cache_secs",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeDnsCache,
        desc: Msg::DescProbeDnsCache,
        kind: SettingKind::Int {
            min: 0,
            max: 86_400,
        },
        default: "300",
    },
    Entry {
        key: "probe.interval",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeInterval,
        desc: Msg::DescProbeInterval,
        kind: SettingKind::Int { min: 5, max: 3600 },
        default: "60",
    },
    Entry {
        key: "probe.retry_delay_ms",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeRetryDelay,
        desc: Msg::DescProbeRetryDelay,
        // 하한 5초 유지 = 네트워크 부하 규칙(26 §8 · 빠른 재시도 없음).
        kind: SettingKind::Int {
            min: 5000,
            max: 3_600_000,
        },
        default: "10000",
    },
    // ── 비노출 설정(사용자 09-14 "자주 바꾸지 않을 값은 비노출 설정으로") — 구현 상수의 설정화. `nsql config list all`로만 보인다.
    Entry {
        key: "login.delete_confirm_ms",
        cat: Msg::CatConnection,
        label: Msg::LblDeleteConfirmMs,
        desc: Msg::DescDeleteConfirmMs,
        kind: SettingKind::Int {
            min: 1000,
            max: 60000,
        },
        default: "5000",
    },
    Entry {
        key: "login.close_after_connect_ms",
        cat: Msg::CatConnection,
        label: Msg::LblCloseAfterConnectMs,
        desc: Msg::DescCloseAfterConnectMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "450",
    },
    Entry {
        key: "login.window_w",
        cat: Msg::CatConnection,
        label: Msg::LblConnWindowW,
        desc: Msg::DescConnWindowW,
        kind: SettingKind::Int {
            min: 400,
            max: 2000,
        },
        default: "748",
    },
    Entry {
        key: "login.window_h",
        cat: Msg::CatConnection,
        label: Msg::LblConnWindowH,
        desc: Msg::DescConnWindowH,
        kind: SettingKind::Int {
            min: 300,
            max: 1600,
        },
        default: "648",
    },
    Entry {
        key: "login.panel_w",
        cat: Msg::CatConnection,
        label: Msg::LblConnPanelW,
        desc: Msg::DescConnPanelW,
        kind: SettingKind::Int { min: 200, max: 800 },
        default: "292",
    },
    Entry {
        key: "login.port_w",
        cat: Msg::CatConnection,
        label: Msg::LblConnPortW,
        desc: Msg::DescConnPortW,
        kind: SettingKind::Int { min: 40, max: 160 },
        default: "72",
    },
    Entry {
        key: "login.button_scale_pct",
        cat: Msg::CatConnection,
        label: Msg::LblConnButtonScale,
        desc: Msg::DescConnButtonScale,
        kind: SettingKind::Int { min: 100, max: 250 },
        default: "132",
    },
    Entry {
        key: "ui.toast_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblToastMs,
        desc: Msg::DescToastMs,
        kind: SettingKind::Int {
            min: 100,
            max: 60_000,
        },
        default: "3000",
    },
    // ★ T-380(11-06): 버튼 있는 토스트([계속]·[다시 보지 않기]·[되돌리기])는 읽고 누를 시간이 필요 → 따로 긴 수명(초 · 94 §6-5 = 10초 초과는 초 단위).
    Entry {
        key: "ui.toast_button_secs",
        cat: Msg::CatAppearance,
        label: Msg::LblToastButtonSecs,
        desc: Msg::DescToastButtonSecs,
        kind: SettingKind::Int { min: 1, max: 600 },
        default: "15",
    },
    Entry {
        key: "ui.toast_alpha",
        cat: Msg::CatAppearance,
        label: Msg::LblToastAlpha,
        desc: Msg::DescToastAlpha,
        kind: SettingKind::Int { min: 30, max: 100 },
        default: "85",
    },
    // ★ 토스트 남은 시간 표시(사용자 09-22): 오른쪽 끝 세로 막대 + 진척에 따라 투명해짐. `ui.toast_fade_to` = 수명 끝의 불투명도 비율(HIDDEN).
    Entry {
        key: "ui.toast_progress",
        cat: Msg::CatAppearance,
        label: Msg::LblToastProgress,
        desc: Msg::DescToastProgress,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.toast_fade_to",
        cat: Msg::CatAppearance,
        label: Msg::LblToastFadeTo,
        desc: Msg::DescToastFadeTo,
        kind: SettingKind::Int { min: 0, max: 100 },
        default: "35",
    },
    Entry {
        key: "ui.toast_bar_spent",
        cat: Msg::CatAppearance,
        label: Msg::LblToastBarSpent,
        desc: Msg::DescToastBarSpent,
        kind: SettingKind::Int { min: 0, max: 100 },
        default: "30",
    },
    // 가린 입력란 IME 안내(사용자 09-22): 비밀번호 칸에 글자가 들어올 때 입력 언어가 라틴이 아니면 마우스 옆에 N초(0 = 끔).
    // ★ 메뉴 항목 폭 상한(사용자 09-22): 최근 파일·프로젝트 경로가 길면 가운데 …로 줄인다(Alt = 전체 경로).
    Entry {
        key: "ui.menu_max_width",
        cat: Msg::CatAppearance,
        label: Msg::LblMenuMaxWidth,
        desc: Msg::DescMenuMaxWidth,
        kind: SettingKind::Int {
            min: 200,
            max: 2000,
        },
        default: "480",
    },
    Entry {
        key: "ui.copy_feedback_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblCopyFeedbackMs,
        desc: Msg::DescCopyFeedbackMs,
        kind: SettingKind::Int {
            min: 300,
            max: 10000,
        },
        default: "2000",
    },
    Entry {
        key: "ui.tooltip_delay_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblTooltipDelayMs,
        desc: Msg::DescTooltipDelayMs,
        kind: SettingKind::Int {
            min: 100,
            max: 5000,
        },
        default: "600",
    },
    // ★ 버튼 빠른 두 번 누름 차단(09-30 · 사용자): 같은 버튼·툴바 항목이 이 시간 안에 두 번 눌리면 한 번만. 0 = 끔.
    Entry {
        key: "ui.click_guard_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblClickGuardMs,
        desc: Msg::DescClickGuardMs,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "350",
    },
    // ★ T-98(11-22): 단축키 창에서 첫 조합 뒤 둘째 조합(2단 코드 `ctrl+k,ctrl+u`)을 기다리는 시간. 0 = 기다리지 않음(한 조합만).
    Entry {
        key: "ui.key_capture_chord_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblKeyCaptureChordMs,
        desc: Msg::DescKeyCaptureChordMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "1200",
    },
    Entry {
        key: "ui.dblclick_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblDblclickMs,
        desc: Msg::DescDblclickMs,
        kind: SettingKind::Int {
            min: 100,
            max: 1000,
        },
        // 500 = Windows 기본 더블클릭 간격(종전 400 = 보통 속도의 더블클릭이 버려졌다 · 사용자 11-23).
        default: "500",
    },
    Entry {
        key: "ui.slide_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblSlideMs,
        desc: Msg::DescSlideMs,
        kind: SettingKind::Int { min: 0, max: 1000 },
        default: "200",
    },
    Entry {
        key: "ui.hover_intent_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblHoverIntentMs,
        desc: Msg::DescHoverIntentMs,
        kind: SettingKind::Int { min: 0, max: 500 },
        default: "70",
    },
    Entry {
        key: "ui.fade_out_ms",
        cat: Msg::CatAppearance,
        label: Msg::LblFadeOutMs,
        desc: Msg::DescFadeOutMs,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "220",
    },
    Entry {
        key: "probe.max_inflight",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeMaxInflight,
        desc: Msg::DescProbeMaxInflight,
        kind: SettingKind::Int { min: 1, max: 64 },
        default: "16",
    },
    Entry {
        key: "connect.max_concurrent",
        cat: Msg::CatConnection,
        label: Msg::LblMaxConcurrent,
        desc: Msg::DescMaxConcurrent,
        kind: SettingKind::Int { min: 1, max: 16 },
        default: "4",
    },
    // ★ Oracle 클라이언트(Instant Client · 사용자 09-21): 자동 = 지금 환경에서 찾아 **읽기 전용**으로 보여 준다 · 직접 지정 = 폴더와
    //   TNS_ADMIN만 바꿀 수 있고(`DEPENDS`) 거기서 나오는 파일 경로들은 읽기 전용(`INFO_KEYS` — 저장하지 않는 계산 값).
    // ★ Oracle 드라이버(docs/110 · D-277/D-278 · 10-13): 고르기 = `oracle.driver`(기본 **thin** = 사용자 10-13 결정 · 설치 없이 바로) ·
    //   지금 쓰일 드라이버와 못 하는 것 =
    //   `oracle.info_driver`(읽기 전용). Instant Client 설정(`client_mode` 이하)은 OCI를 골랐을 때만 열린다(`DEPENDS` 연쇄 · `locked_by_chain`).
    Entry {
        key: "oracle.driver",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraDriver,
        desc: Msg::DescOraDriver,
        kind: SettingKind::Choice(ORA_DRIVER_OPTS),
        default: "thin",
    },
    Entry {
        key: "oracle.info_driver",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraInfoDriver,
        desc: Msg::DescOraInfoDriver,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.client_mode",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraClientMode,
        desc: Msg::DescOraClientMode,
        kind: SettingKind::Choice(ORA_CLIENT_OPTS),
        default: "auto",
    },
    Entry {
        key: "oracle.client_dir",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraClientDir,
        desc: Msg::DescOraClientDir,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.tns_admin",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraTnsAdmin,
        desc: Msg::DescOraTnsAdmin,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.info_library",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraInfoLibrary,
        desc: Msg::DescOraInfoLibrary,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.info_version",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraInfoVersion,
        desc: Msg::DescOraInfoVersion,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.info_tnsnames",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraInfoTnsnames,
        desc: Msg::DescOraInfoTnsnames,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.info_sqlnet",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblOraInfoSqlnet,
        desc: Msg::DescOraInfoSqlnet,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "mssql.info_driver",
        cat: Msg::CatDbmsMssql,
        label: Msg::LblDbmsInfoDriver,
        desc: Msg::DescDbmsInfo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "pg.info_driver",
        cat: Msg::CatDbmsPostgres,
        label: Msg::LblDbmsInfoDriver,
        desc: Msg::DescDbmsInfo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "sqlite.info_driver",
        cat: Msg::CatDbmsSqlite,
        label: Msg::LblDbmsInfoDriver,
        desc: Msg::DescDbmsInfo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "mysql.info_driver",
        cat: Msg::CatDbmsMysql,
        label: Msg::LblDbmsInfoDriver,
        desc: Msg::DescDbmsInfo,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ DBMS ▸ 드라이버 정보(D-350 · 읽기 전용 · 다운로드 전/후 상태): 폴더 · 색인(개수·나이) · 설치본 목록(+ [드라이버 관리자…] 버튼).
    // ★ 하루 1회 갱신 확인(docs/22 §3 · 39 §3 부하원 · 끄는 키 = 이것): 기동 때 색인 캐시가 24시간보다 오래됐고 확장을 쓰는 빌드/설치일 때만 색인 1회 GET ·
    //   새 버전이 있으면 상태줄·로그 안내(자동 교체 없음 · 사용자가 드라이버 관리자에서 갱신).
    Entry {
        key: "driver.check_updates",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverCheckUpdates,
        desc: Msg::DescDriverCheckUpdates,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "driver.info_folder",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoFolder,
        desc: Msg::DescDbmsInfo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "driver.info_index",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoIndex,
        desc: Msg::DescDbmsInfo,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "driver.info_installed",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoInstalled,
        desc: Msg::DescDriverInfoInstalled,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 설정 항목이 없는 방언(ODBC · DuckDB)의 드라이버 상태 행(사용자 10-23 "DBMS 정보 행에 DuckDB/ODBC 없음") — 다른 DBMS의 `*.info_driver`와 같은 3상태.
    Entry {
        key: "driver.info_odbc",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoOdbc,
        desc: Msg::DescDriverInfoDialect,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "driver.info_duckdb",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoDuckdb,
        desc: Msg::DescDriverInfoDialect,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ ClickHouse(10-24 · D-354 · 확장 전용 · HTTP).
    Entry {
        key: "driver.info_clickhouse",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoClickhouse,
        desc: Msg::DescDriverInfoDialect,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ Db2 · Access(10-25 · D-359 · D-360 · ODBC 어댑터 위 방언): 정보 행(런타임 = IBM clidriver / ACE·MDBTools 사용자 설치).
    Entry {
        key: "driver.info_db2",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoDb2,
        desc: Msg::DescDriverInfoDialect,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "driver.info_access",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverInfoAccess,
        desc: Msg::DescDriverInfoDialect,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ MySQL/MariaDB(T-388 · 136차): TLS 모드 + CA 파일 — 접속 문자열 `?tls=`가 이긴다 · 새 접속부터.
    // ★ PostgreSQL TLS(T-70 · 155차): MySQL(T-388)과 같은 다섯 모드 · 접속 문자열 `?tls=`/`sslrootcert=`가 우선 · 다음 접속부터.
    Entry {
        key: "pg.tls",
        cat: Msg::CatDbmsPostgres,
        label: Msg::LblPgTls,
        desc: Msg::DescPgTls,
        kind: SettingKind::Choice(MYSQL_TLS_OPTS),
        default: "preferred",
    },
    Entry {
        key: "pg.tls_ca",
        cat: Msg::CatDbmsPostgres,
        label: Msg::LblPgTlsCa,
        desc: Msg::DescPgTlsCa,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ SSH 터널(T-3 · D-382 · 159차): 시스템 ssh 프로세스 포워딩 — 명령(빈 값 = 비활성) · 포워딩 포트가 열릴 때까지 상한.
    Entry {
        key: "ssh.command",
        cat: Msg::CatConnection,
        label: Msg::LblSshCommand,
        desc: Msg::DescSshCommand,
        kind: SettingKind::Text,
        default: "ssh",
    },
    Entry {
        key: "ssh.connect_timeout_secs",
        cat: Msg::CatConnection,
        label: Msg::LblSshConnectTimeout,
        desc: Msg::DescSshConnectTimeout,
        kind: SettingKind::Int { min: 1, max: 120 },
        default: "15",
    },
    Entry {
        key: "mysql.tls",
        cat: Msg::CatDbmsMysql,
        label: Msg::LblMysqlTls,
        desc: Msg::DescMysqlTls,
        kind: SettingKind::Choice(MYSQL_TLS_OPTS),
        default: "preferred",
    },
    Entry {
        key: "mysql.tls_ca",
        cat: Msg::CatDbmsMysql,
        label: Msg::LblMysqlTlsCa,
        desc: Msg::DescMysqlTlsCa,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.live.source",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblLiveSource,
        desc: Msg::DescLiveSource,
        kind: SettingKind::Choice(LIVE_SOURCE_OPTS),
        default: "session",
    },
    Entry {
        key: "oracle.live.interval_ms",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblLiveInterval,
        desc: Msg::DescLiveInterval,
        kind: SettingKind::Int {
            min: 250,
            max: 60_000,
        },
        default: "1000",
    },
    Entry {
        key: "oracle.live.table",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblLiveTable,
        desc: Msg::DescLiveTable,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.live.ts_col",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblLiveTsCol,
        desc: Msg::DescLiveTsCol,
        kind: SettingKind::Text,
        default: "LOG_TIME",
    },
    Entry {
        key: "oracle.live.text_col",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblLiveTextCol,
        desc: Msg::DescLiveTextCol,
        kind: SettingKind::Text,
        default: "LOG_TEXT",
    },
    // ★ T-71 2차(11-04 · 32 §2): DBMS_PIPE 파이프 이름(비면 `nsql_<sid>`) · V$SESSION_LONGOPS 진행률 병행(어느 소스와도 · 부하원 39 §3).
    Entry {
        key: "oracle.live.pipe",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblLivePipe,
        desc: Msg::DescLivePipe,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "oracle.live.longops",
        cat: Msg::CatDbmsOracle,
        label: Msg::LblLiveLongops,
        desc: Msg::DescLiveLongops,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "connect.auto_reconnect",
        cat: Msg::CatConnection,
        label: Msg::LblAutoReconnect,
        desc: Msg::DescAutoReconnect,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-31b(11-04): 지운 프로필 보관 기간(`profiles/.deleted` · 접속 창을 열 때 정리 · 0 = 즉시).
    Entry {
        key: "connect.deleted_keep_days",
        cat: Msg::CatConnection,
        label: Msg::LblDeletedKeepDays,
        desc: Msg::DescDeletedKeepDays,
        kind: SettingKind::Int { min: 0, max: 3650 },
        default: "30",
    },
    // SQL Server 암호화 범위(T-108 · docs/44 §4): 로그인만 암호화하면 실행 취소(TDS Attention)가 접속을 유지한 채 된다.
    Entry {
        key: "mssql.encrypt",
        cat: Msg::CatDbmsMssql,
        label: Msg::LblMssqlEncrypt,
        desc: Msg::DescMssqlEncrypt,
        kind: SettingKind::Choice(MSSQL_ENCRYPT_OPTS),
        default: "required",
    },
    // ★ SQL Server 서버 인증서 검증(T-157 · 12-05): 기본 = 종전처럼 신뢰(자체 서명 서버 접속을 깨지 않는다) · 접속 문자열 `?tls=`/`?tls_ca=`가 우선 · 다음 접속부터.
    Entry {
        key: "mssql.tls",
        cat: Msg::CatDbmsMssql,
        label: nsql_i18n::area::SetMssqlMsg::LblTls.msg(),
        desc: nsql_i18n::area::SetMssqlMsg::DescTls.msg(),
        kind: SettingKind::Choice(MSSQL_TLS_OPTS),
        default: "trust",
    },
    Entry {
        key: "mssql.tls_ca",
        cat: Msg::CatDbmsMssql,
        label: nsql_i18n::area::SetMssqlMsg::LblTlsCa.msg(),
        desc: nsql_i18n::area::SetMssqlMsg::DescTlsCa.msg(),
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "mssql.cancel",
        cat: Msg::CatDbmsMssql,
        label: Msg::LblMssqlCancel,
        desc: Msg::DescMssqlCancel,
        kind: SettingKind::Choice(MSSQL_CANCEL_OPTS),
        default: "attention",
    },
    // ★ ODBC 취소(10-24 · HIDDEN · 구현 상수 → 설정): auto = unix MS 드라이버 끔 · on = 늘 SQLCancel · off = 늘 배치 경계 정지.
    Entry {
        key: "odbc.cancel",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblOdbcCancel,
        desc: Msg::DescOdbcCancel,
        kind: SettingKind::Choice(ODBC_CANCEL_OPTS),
        default: "auto",
    },
    // ★ D-350(10-23): 접속할 때 드라이버가 없으면(이 빌드에 없고 확장도 없음) GitHub Releases에서 내려받아 설치하고 연다.
    //   끄면 "드라이버 없음" 오류 + `nsql driver install` 안내. 네트워크는 사용자의 접속 동작 안에서만(26 §8).
    Entry {
        key: "driver.auto_install",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverAutoInstall,
        desc: Msg::DescDriverAutoInstall,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 사용자 10-30 "연결을 시도하면 해당 드라이버는 자동으로 업그레이드": 접속 전에 **캐시된 색인**(하루 1회 갱신 확인이 받아 둔 것)과
    //   설치본을 비교해 새 판이 있으면 설치하고 그 판으로 연다. 네트워크는 사용자의 접속 동작 안에서만(26 §8) · 끄면 안내(토스트)와
    //   [모두 갱신]만. 설치 실패 = 설치된 판으로 접속(접속을 막지 않는다).
    Entry {
        key: "driver.auto_upgrade",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverAutoUpgrade,
        desc: Msg::DescDriverAutoUpgrade,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "connect.remember_session_password",
        cat: Msg::CatConnection,
        label: Msg::LblRememberSessionPw,
        desc: Msg::DescRememberSessionPw,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "connect.reconnect_same",
        cat: Msg::CatConnection,
        label: Msg::LblReconnectSame,
        desc: Msg::DescReconnectSame,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "run.toast",
        cat: Msg::CatRunCards,
        label: Msg::LblRunToast,
        desc: Msg::DescRunToast,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "run.toast_hide_ms",
        cat: Msg::CatRunCards,
        label: Msg::LblRunToastHide,
        desc: Msg::DescRunToastHide,
        kind: SettingKind::Int {
            min: 0,
            max: 600_000,
        },
        default: "5000",
    },
    // ★ 실행 카드 갱신 주기(사용자 09-22): 경과 시간 `HH:MM:SS.mmm`·카운트다운을 이 주기로만 다시 그린다(향상 모드 = 1000).
    Entry {
        key: "run.toast_tick_ms",
        cat: Msg::CatRunCards,
        label: Msg::LblRunToastTick,
        desc: Msg::DescRunToastTick,
        kind: SettingKind::Int { min: 30, max: 5000 },
        default: "100",
    },
    Entry {
        key: "run.toast_follow",
        cat: Msg::CatRunCards,
        label: Msg::LblRunToastFollow,
        desc: Msg::DescRunToastFollow,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "run.toast_max",
        cat: Msg::CatRunCards,
        label: Msg::LblRunToastMax,
        desc: Msg::DescRunToastMax,
        kind: SettingKind::Int { min: 1, max: 500 },
        default: "30",
    },
    // ── ★ Output 탭(09-30 · 사용자 "Output 탭 개념 · 처음엔 없고 · 보기 설정 · 메시지 오면 자동"): 결과 영역의 메시지 탭.
    //    서버 메시지(DBMS_OUTPUT · T-SQL PRINT · RAISE NOTICE) · SQL*Plus PRINT · 컴파일 결과 · 경고 · 오류 · 문장 완료 줄.
    Entry {
        key: "output.show",
        cat: Msg::CatOutput,
        label: Msg::LblOutputShow,
        desc: Msg::DescOutputShow,
        kind: SettingKind::Choice(OUTPUT_SHOW_OPTS),
        default: "auto",
    },
    Entry {
        key: "output.activate",
        cat: Msg::CatOutput,
        label: Msg::LblOutputActivate,
        desc: Msg::DescOutputActivate,
        kind: SettingKind::Choice(OUTPUT_ACT_OPTS),
        default: "no_results",
    },
    Entry {
        key: "output.done_lines",
        cat: Msg::CatOutput,
        label: Msg::LblOutputDoneLines,
        desc: Msg::DescOutputDoneLines,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "output.timestamps",
        cat: Msg::CatOutput,
        label: Msg::LblOutputTimestamps,
        desc: Msg::DescOutputTimestamps,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "output.max_lines",
        cat: Msg::CatOutput,
        label: Msg::LblOutputMaxLines,
        desc: Msg::DescOutputMaxLines,
        kind: SettingKind::Int {
            min: 100,
            max: 100_000,
        },
        default: "5000",
    },
    // D-239(09-30 · 권장안 적용 · 한 줄 고지): Oracle DBMS_OUTPUT은 접속 때 켠다(실행마다 GET_LINES 1회 · 39 §3 부하원 · 끌 수 있다).
    Entry {
        key: "output.serveroutput",
        cat: Msg::CatOutput,
        label: Msg::LblOutputServerOutput,
        desc: Msg::DescOutputServerOutput,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "run.after_statement",
        cat: Msg::CatRunCards,
        label: Msg::LblRunAfter,
        desc: Msg::DescRunAfter,
        kind: SettingKind::Choice(RUN_AFTER_OPTS),
        default: "stay",
    },
    Entry {
        key: "session.autocommit",
        cat: Msg::CatSession,
        label: Msg::LblAutocommit,
        desc: Msg::DescAutocommit,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ── 세션 컨텍스트(docs/52) — 전용 세션·유휴 닫기. 기본 사상 = 1 인스턴스 · 1 서버 · 1 계정(전용 세션은 예외라 상한을 둔다).
    Entry {
        key: "session.private_connect",
        cat: Msg::CatSession,
        label: Msg::LblSessPrivateConnect,
        desc: Msg::DescSessPrivateConnect,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "session.max_shared",
        cat: Msg::CatSession,
        label: Msg::LblSessMaxShared,
        desc: Msg::DescSessMaxShared,
        kind: SettingKind::Int { min: 1, max: 32 },
        default: "8",
    },
    Entry {
        key: "session.max_private",
        cat: Msg::CatSession,
        label: Msg::LblSessMaxPrivate,
        desc: Msg::DescSessMaxPrivate,
        kind: SettingKind::Int { min: 0, max: 64 },
        default: "8",
    },
    Entry {
        key: "session.idle_secs",
        cat: Msg::CatSession,
        label: Msg::LblSessIdleSecs,
        desc: Msg::DescSessIdleSecs,
        kind: SettingKind::Int { min: 0, max: 86400 },
        default: "1800",
    },
    Entry {
        key: "session.idle_shared",
        cat: Msg::CatSession,
        label: Msg::LblSessIdleShared,
        desc: Msg::DescSessIdleShared,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ── 접속 생존(docs/53): 동작 직전 빠른 판정 기준 · TCP keepalive · Oracle 호출 상한.
    Entry {
        key: "probe.stale_secs",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeStale,
        desc: Msg::DescProbeStale,
        kind: SettingKind::Int { min: 0, max: 86400 },
        default: "60",
    },
    // ★ L0 네트워크 신호(docs/107 §3-2 · T-313 ⑤): OS가 경로 변경을 알리면 모든 끝점을 "의심"으로(다음 동작이 판정 · 알림 없음).
    Entry {
        key: "net.watch",
        cat: Msg::CatServerStatus,
        label: Msg::LblNetWatch,
        desc: Msg::DescNetWatch,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 강제 중지(사용자 10-09): 취소 요청 뒤 이 시간이 지나도 서버가 안 멈추면 두 번째 ■ = 접속을 끊는다(0 = 끔).
    Entry {
        key: "run.force_stop_secs",
        cat: Msg::CatServerStatus,
        label: Msg::LblRunForceStop,
        desc: Msg::DescRunForceStop,
        kind: SettingKind::Int { min: 0, max: 600 },
        default: "3",
    },
    // ★ 실행 감시(docs/134): 응답 없는 실행이 서버에서 아직 도는지 메타 세션으로 확인(0 = 끔).
    Entry {
        key: "run.watch_secs",
        cat: Msg::CatServerStatus,
        label: nsql_i18n::area::RunWatchMsg::LblWatch.msg(),
        desc: nsql_i18n::area::RunWatchMsg::DescWatch.msg(),
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "30",
    },
    // ★ 끊김 토스트 억제 창(docs/107 D-266): 같은 끝점 재알림은 이 시간에 한 번.
    Entry {
        key: "net.notify_quiet_secs",
        cat: Msg::CatServerStatus,
        label: Msg::LblNetNotifyQuiet,
        desc: Msg::DescNetNotifyQuiet,
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "60",
    },
    Entry {
        key: "net.keepalive_secs",
        cat: Msg::CatServerStatus,
        label: Msg::LblNetKeepalive,
        desc: Msg::DescNetKeepalive,
        kind: SettingKind::Int { min: 0, max: 7200 },
        default: "60",
    },
    Entry {
        key: "session.call_timeout_secs",
        cat: Msg::CatSession,
        label: Msg::LblCallTimeout,
        desc: Msg::DescCallTimeout,
        kind: SettingKind::Int { min: 0, max: 86400 },
        default: "0",
    },
    // ── 파일 검색(T-81a · docs/36 §2 · D-55)
    Entry {
        key: "search.max_file_kb",
        cat: Msg::CatFindInFiles,
        label: Msg::LblSearchMaxFileKb,
        desc: Msg::DescSearchMaxFileKb,
        kind: SettingKind::Int {
            min: 0,
            max: 1_048_576,
        },
        // 기본 = SSD 기준 8 MB(한 파일 읽기 ≈ 16 ms @ 500 MB/s) · 향상 모드 = HDD 기준 2 MB(≈ 17 ms @ 120 MB/s + 탐색) — docs/72 §4-1(09-28).
        default: "8192",
    },
    // ★ 결과 상한(D-598 · docs/135 §6): 넘으면 검색을 멈추고 "더 있음"을 알린다 · [모두 바꾸기]는 막는다 · 0 = 제한 없음.
    Entry {
        key: "search.max_matches",
        cat: Msg::CatFindInFiles,
        label: nsql_i18n::area::SearchCapMsg::LblMax.msg(),
        desc: nsql_i18n::area::SearchCapMsg::DescMax.msg(),
        kind: SettingKind::Int {
            min: 0,
            max: 10_000_000,
        },
        default: "100000",
    },
    Entry {
        key: "search.threads",
        cat: Msg::CatFindInFiles,
        label: Msg::LblSearchThreads,
        desc: Msg::DescSearchThreads,
        kind: SettingKind::Int { min: 0, max: 16 },
        default: "0",
    },
    Entry {
        key: "search.gitignore",
        cat: Msg::CatFindInFiles,
        label: Msg::LblSearchGitignore,
        desc: Msg::DescSearchGitignore,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "search.excludes",
        cat: Msg::CatFindInFiles,
        label: Msg::LblSearchExcludes,
        desc: Msg::DescSearchExcludes,
        kind: SettingKind::Text,
        default: "",
    },
    // ── 검색어 이력(사용자 09-23 "검색 상자마다 최대 20개(설정) · 프로그램 전역") — 찾기/바꾸기 · 파일 검색 · 필터 · 설정 검색 공통 상한.
    Entry {
        key: "search.history_max",
        cat: Msg::CatFindInFiles,
        label: Msg::LblSearchHistoryMax,
        desc: Msg::DescSearchHistoryMax,
        kind: SettingKind::Int { min: 0, max: 500 },
        default: "20",
    },
    Entry {
        key: "search.history_view",
        cat: Msg::CatFindInFiles,
        label: Msg::LblSearchHistoryView,
        desc: Msg::DescSearchHistoryView,
        kind: SettingKind::Choice(HISTORY_VIEW),
        default: "dropdown",
    },
    Entry {
        key: "search.history_rows",
        cat: Msg::CatFindInFiles,
        label: Msg::LblSearchHistoryRows,
        desc: Msg::DescSearchHistoryRows,
        kind: SettingKind::Int { min: 1, max: 50 },
        default: "5",
    },
    // ── 트랜잭션 UX(DR-30 · T-77 · docs/34 §2-5)
    Entry {
        key: "tx.stale_min",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxStaleMin,
        desc: Msg::DescTxStaleMin,
        kind: SettingKind::Int { min: 1, max: 1440 },
        default: "10",
    },
    // 수동 커밋 잠금 방지(docs/56 · 사용자 09-19 "자동 처리의 값·조건은 전부 설정으로"): L1 읽기 트랜잭션 자동 종료 ·
    //   L2 유휴 미커밋 경고/재알림/자동 동작/카운트다운 · L3 막힘 감지 주기 · L4 서버 안전망 세션 파라미터.
    Entry {
        key: "tx.read_end",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxReadEnd,
        desc: Msg::DescTxReadEnd,
        kind: SettingKind::Choice(TX_READ_END_OPTS),
        default: "auto",
    },
    // 호출 뒤 미커밋 확인(11-15 · 사용자 "안에서 커밋됨 안내 + Rollback 비활성"): 수동 모드 CALL·EXEC·블록 뒤 왕복 1회.
    Entry {
        key: "tx.call_probe",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxCallProbe,
        desc: Msg::DescTxCallProbe,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tx.remind_min",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxRemind,
        desc: Msg::DescTxRemind,
        kind: SettingKind::Int { min: 0, max: 1440 },
        default: "10",
    },
    Entry {
        key: "tx.idle_action",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxIdleAction,
        desc: Msg::DescTxIdleAction,
        kind: SettingKind::Choice(TX_IDLE_ACTION_OPTS),
        default: "rollback",
    },
    Entry {
        key: "tx.idle_limit_min",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxIdleLimit,
        desc: Msg::DescTxIdleLimit,
        kind: SettingKind::Int { min: 1, max: 1440 },
        default: "30",
    },
    Entry {
        key: "tx.idle_countdown_secs",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxIdleCountdown,
        desc: Msg::DescTxIdleCountdown,
        kind: SettingKind::Int { min: 5, max: 600 },
        default: "60",
    },
    // ── 접속 유형(운영) 기준(docs/56 §4 2차) — 전역 값과 비교해 더 엄격한 쪽이 적용된다.
    Entry {
        key: "tx.prod_stale_min",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxProdStale,
        desc: Msg::DescTxProdStale,
        kind: SettingKind::Int { min: 1, max: 240 },
        default: "5",
    },
    Entry {
        key: "tx.prod_idle_limit_min",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxProdLimit,
        desc: Msg::DescTxProdLimit,
        kind: SettingKind::Int { min: 1, max: 600 },
        default: "10",
    },
    Entry {
        key: "run.prod_confirm",
        cat: Msg::CatTxSafety,
        label: Msg::LblRunProdConfirm,
        desc: Msg::DescRunProdConfirm,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 운영 보류 커밋(docs/114 §5 · §8-2 · D-295~D-301 · D-304 · 10-15).
    Entry {
        key: "run.prod_confirm_ms",
        cat: Msg::CatTxSafety,
        label: Msg::LblRunProdConfirmMs,
        desc: Msg::DescRunProdConfirmMs,
        kind: SettingKind::Int {
            min: 500,
            max: 30000,
        },
        default: "3000",
    },
    Entry {
        key: "tx.prod_hold",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxProdHold,
        desc: Msg::DescTxProdHold,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tx.prod_hold_rows",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxProdHoldRows,
        desc: Msg::DescTxProdHoldRows,
        kind: SettingKind::Int {
            min: 0,
            max: 100000000,
        },
        default: "0",
    },
    Entry {
        key: "tx.prod_hold_blocks",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxProdHoldBlocks,
        desc: Msg::DescTxProdHoldBlocks,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tx.prod_hold_no_where",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxProdHoldNoWhere,
        desc: Msg::DescTxProdHoldNoWhere,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tx.prod_commit_confirm_ms",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxProdCommitConfirmMs,
        desc: Msg::DescTxProdCommitConfirmMs,
        kind: SettingKind::Int {
            min: 1000,
            max: 60000,
        },
        default: "5000",
    },
    Entry {
        key: "tx.ddl_commit_guard",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxDdlCommitGuard,
        desc: Msg::DescTxDdlCommitGuard,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "tx.block_poll_secs",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxBlockPoll,
        desc: Msg::DescTxBlockPoll,
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "30",
    },
    Entry {
        key: "tx.server_idle_timeout_secs",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxServerIdle,
        desc: Msg::DescTxServerIdle,
        kind: SettingKind::Int { min: 0, max: 86400 },
        default: "0",
    },
    Entry {
        key: "tx.lock_wait_timeout_secs",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxLockWait,
        desc: Msg::DescTxLockWait,
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "0",
    },
    // ★ 식별자 인용 정책(사용자 10-07 "항상 감쌀지 필요할 때만인지 편집기 설정에 · 두 경로 동일 기준 · DBMS별 표현").
    Entry {
        key: "editor.quote_idents",
        cat: Msg::CatEditor,
        label: Msg::LblQuoteIdents,
        desc: Msg::DescQuoteIdents,
        kind: SettingKind::Choice(QUOTE_IDENTS_OPTS),
        default: "needed",
    },
    // ★ 줄 끝 객체 설명(docs/111 · T-338 · D-281~D-284 · 사용자 10-13): 상시 / Ctrl 홀드 · 대상 · 길이 · Ctrl 범위(북마크 라벨과 공유).
    Entry {
        key: "editor.desc_inline",
        cat: Msg::CatEditor,
        label: Msg::LblDescInline,
        desc: Msg::DescDescInline,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ctrl.desc_inline",
        cat: Msg::CatCtrl,
        label: Msg::LblDescInlineCtrl,
        desc: Msg::DescDescInlineCtrl,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.desc_inline_what",
        cat: Msg::CatEditor,
        label: Msg::LblDescInlineWhat,
        desc: Msg::DescDescInlineWhat,
        kind: SettingKind::Choice(DESC_WHAT_OPTS),
        default: "both",
    },
    Entry {
        key: "editor.desc_inline_chars",
        cat: Msg::CatEditor,
        label: Msg::LblDescInlineChars,
        desc: Msg::DescDescInlineChars,
        kind: SettingKind::Int { min: 8, max: 200 },
        default: "40",
    },
    Entry {
        key: "ctrl.desc_scope",
        cat: Msg::CatCtrl,
        label: Msg::LblInlineCtrlScope,
        desc: Msg::DescInlineCtrlScope,
        kind: SettingKind::Choice(INLINE_SCOPE_OPTS),
        default: "statement",
    },
    // ★ 문서 용량 단계(사용자 10-13 "문서 전체 범위는 용량이 크면 문제 → 용량별 차등"): ≤ full = 설정대로 · full < 용량 ≤ off = `document` → 보이는
    //   영역 · > off(또는 큰 파일 모드) = Ctrl 표시 끔. 북마크 라벨·객체 설명 공통.
    Entry {
        key: "ctrl.full_kb",
        cat: Msg::CatCtrl,
        label: Msg::LblInlineCtrlFullKb,
        desc: Msg::DescInlineCtrlFullKb,
        kind: SettingKind::Int { min: 0, max: 65536 },
        default: "256",
    },
    Entry {
        key: "ctrl.off_kb",
        cat: Msg::CatCtrl,
        label: Msg::LblInlineCtrlOffKb,
        desc: Msg::DescInlineCtrlOffKb,
        kind: SettingKind::Int { min: 0, max: 65536 },
        default: "2048",
    },
    Entry {
        key: "editor.close_unsaved",
        cat: Msg::CatTabs,
        label: Msg::LblCloseUnsaved,
        desc: Msg::DescCloseUnsaved,
        kind: SettingKind::Choice(CLOSE_UNSAVED_OPTS),
        default: "ask",
    },
    // ★ 전체 선택 뒤 화면 위치(09-30 · 사용자 "기본은 현재 위치 유지").
    Entry {
        key: "editor.select_all_view",
        cat: Msg::CatEditor,
        label: Msg::LblSelectAllView,
        desc: Msg::DescSelectAllView,
        kind: SettingKind::Choice(SELECT_ALL_OPTS),
        default: "keep",
    },
    // ★ 찾기를 열 때 선택 범위 자동(131차 win · 사용자 10-19 이관 "VS Code처럼") — 기본 never = VS Code 기본.
    Entry {
        key: "editor.find_auto_scope",
        cat: Msg::CatEditor,
        label: Msg::LblFindAutoScope,
        desc: Msg::DescFindAutoScope,
        kind: SettingKind::Choice(FIND_AUTO_SCOPE_OPTS),
        default: "never",
    },
    // ★ 입력 중 일치가 사라졌을 때 마지막 일치 선택 유지(사용자 11-10 "dd → ddd로 결과 없음이면 이전 선택은 맞지 않다") — 기본 off = 선택 접기.
    Entry {
        key: "editor.find_keep_last_match",
        cat: Msg::CatEditor,
        label: Msg::LblFindKeepLastMatch,
        desc: Msg::DescFindKeepLastMatch,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "tx.close_action",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxCloseAction,
        desc: Msg::DescTxCloseAction,
        kind: SettingKind::Choice(TX_CLOSE_OPTS),
        default: "ask",
    },
    Entry {
        key: "tx.badge",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxBadge,
        desc: Msg::DescTxBadge,
        kind: SettingKind::Choice(TX_BADGE_OPTS),
        default: "count",
    },
    Entry {
        key: "tx.smart_commit",
        cat: Msg::CatTxSafety,
        label: Msg::LblTxSmartCommit,
        desc: Msg::DescTxSmartCommit,
        kind: SettingKind::Bool,
        default: "off",
    },
    // D-139: OUT 바인드가 없는 DBMS의 `EXEC SELECT … INTO` — 0행·여러 행 = 오류(oracle) / 첫 행(first).
    Entry {
        key: "vars.into_policy",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsIntoPolicy,
        desc: Msg::DescVarsIntoPolicy,
        kind: SettingKind::Choice(VARS_INTO_OPTS),
        default: "oracle",
    },
    // 부하원 스위치(39 §3 · 09-21): 호출 서명 조회(루틴당 카탈로그 질의 1회) · PG 커서 이름 풀기(결과마다 확인 왕복 1회).
    // 둘 다 **결과에 영향을 주므로** 향상 모드(`perf::BOOST`)에는 넣지 않는다 — 끄는 것은 사용자의 선택.
    Entry {
        key: "vars.signature_lookup",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsSignatureLookup,
        desc: Msg::DescVarsSignatureLookup,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "pg.refcursor_expand",
        cat: Msg::CatDbmsPostgres,
        label: Msg::LblPgRefcursorExpand,
        desc: Msg::DescPgRefcursorExpand,
        kind: SettingKind::Bool,
        default: "on",
    },
    // T-566: 단순 질의 결과의 열 타입을 커서에서 한 번 묻는다(왕복 1 · 부하원 스위치 39 §3).
    Entry {
        key: "pg.describe_types",
        cat: Msg::CatDbmsPostgres,
        label: nsql_i18n::area::SetPgMsg::LblDescribeTypes.msg(),
        desc: nsql_i18n::area::SetPgMsg::DescDescribeTypes.msg(),
        kind: SettingKind::Bool,
        default: "on",
    },
    // T-153: `${이름:형식}` 치환 · 돌아온 값의 크기 상한(기본 1 MB — SQL*Plus VARCHAR2 32 KB · CLOB는 무제한 · DBeaver 상한 없음의 사이).
    Entry {
        key: "vars.brace_subst",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsBraceSubst,
        desc: Msg::DescVarsBraceSubst,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "vars.env_subst",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsEnvSubst,
        desc: Msg::DescVarsEnvSubst,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 비밀 이름 키워드(D-140 → 설정 · 사용자 11-11): 이름에 이 조각이 들어간 변수(바인드·치환)는 값을 `******`로 가리고 기록·저장하지
    //   않는다 · 쉼표 구분 · 대소문자 무시 · 빈 값 = 이름 규칙 없음(`ACCEPT … HIDE`만 비밀).
    Entry {
        key: "vars.secret_names",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsSecretNames,
        desc: Msg::DescVarsSecretNames,
        kind: SettingKind::Text,
        default: "PASS,PWD,SECRET,TOKEN",
    },
    // ★ AI 어시스턴트(docs/110 · 사용자 11-11 "Claude 탭 — API · 다중 API · CLI"): 켜기(팔레트 Switch) · 모드 · 모델 · 노력도 · Auto ·
    //   CLI 경로/권한/bare · 행 상한 · 시간 · 출력 토큰 · 이력 보존 · MCP 포트. API 키는 여기 없다(볼트 `ai.<프로필>`).
    Entry {
        key: "ai.enabled",
        cat: Msg::CatAi,
        label: Msg::LblAiEnabled,
        desc: Msg::DescAiEnabled,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ai.mode",
        cat: Msg::CatAi,
        label: Msg::LblAiMode,
        desc: Msg::DescAiMode,
        kind: SettingKind::Choice(AI_MODE_OPTS),
        default: "api",
    },
    Entry {
        key: "ai.model",
        cat: Msg::CatAi,
        label: Msg::LblAiModel,
        desc: Msg::DescAiModel,
        kind: SettingKind::Text,
        default: "opus",
    },
    Entry {
        key: "ai.effort",
        cat: Msg::CatAi,
        label: Msg::LblAiEffort,
        desc: Msg::DescAiEffort,
        kind: SettingKind::Choice(AI_EFFORT_OPTS),
        default: "medium",
    },
    Entry {
        key: "ai.auto",
        cat: Msg::CatAi,
        label: Msg::LblAiAuto,
        desc: Msg::DescAiAuto,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ai.max_rows",
        cat: Msg::CatAi,
        label: Msg::LblAiMaxRows,
        desc: Msg::DescAiMaxRows,
        kind: SettingKind::Int { min: 1, max: 10000 },
        default: "200",
    },
    Entry {
        key: "ai.timeout_secs",
        cat: Msg::CatAi,
        label: Msg::LblAiTimeout,
        desc: Msg::DescAiTimeout,
        kind: SettingKind::Int { min: 10, max: 3600 },
        default: "300",
    },
    Entry {
        key: "ai.stall_secs",
        cat: Msg::CatAi,
        label: Msg::LblAiStall,
        desc: Msg::DescAiStall,
        // 60(T-541 · 12-01): 서버는 응답 중에 ping을 주기적으로 보낸다 → 그동안 한 바이트도 없으면 끊긴 회선. 0 = `ai.timeout_secs`만.
        kind: SettingKind::Int { min: 0, max: 3600 },
        default: "60",
    },
    Entry {
        key: "ai.max_tokens",
        cat: Msg::CatAi,
        label: Msg::LblAiMaxTokens,
        desc: Msg::DescAiMaxTokens,
        kind: SettingKind::Int {
            min: 256,
            max: 128000,
        },
        // 32000(사용자 11-14): 8192에서는 긴 프로시저 본문을 쓰는 도구 호출이 잘려 실행되지 않았다(생각 토큰도 이 한도에 든다).
        default: "32000",
    },
    Entry {
        key: "ai.layout_cache_sessions",
        cat: Msg::CatAi,
        label: Msg::LblAiLayoutCache,
        desc: Msg::DescAiLayoutCache,
        kind: SettingKind::Int { min: 0, max: 32 },
        default: "6",
    },
    Entry {
        key: "ai.history_keep_days",
        cat: Msg::CatAi,
        label: Msg::LblAiHistoryKeep,
        desc: Msg::DescAiHistoryKeep,
        kind: SettingKind::Int { min: 0, max: 3650 },
        default: "90",
    },
    Entry {
        key: "ai.cli_key",
        cat: Msg::CatAi,
        label: Msg::LblAiCliKey,
        desc: Msg::DescAiCliKey,
        kind: SettingKind::Choice(AI_CLI_KEY_OPTS),
        default: "login",
    },
    Entry {
        key: "ai.cli_path",
        cat: Msg::CatAi,
        label: Msg::LblAiCliPath,
        desc: Msg::DescAiCliPath,
        kind: SettingKind::Text,
        default: "claude",
    },
    Entry {
        key: "ai.permission_mode",
        cat: Msg::CatAi,
        label: Msg::LblAiPermissionMode,
        desc: Msg::DescAiPermissionMode,
        kind: SettingKind::Choice(AI_PERM_OPTS),
        default: "default",
    },
    Entry {
        key: "ai.bare",
        cat: Msg::CatAi,
        label: Msg::LblAiBare,
        desc: Msg::DescAiBare,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ai.provider",
        cat: Msg::CatAi,
        label: Msg::LblAiProvider,
        desc: Msg::DescAiProvider,
        kind: SettingKind::Choice(AI_PROVIDER_OPTS),
        default: "claude",
    },
    Entry {
        key: "ai.codex_path",
        cat: Msg::CatAi,
        label: Msg::LblAiCodexPath,
        desc: Msg::DescAiCodexPath,
        kind: SettingKind::Text,
        default: "codex",
    },
    Entry {
        key: "ai.codex_model",
        cat: Msg::CatAi,
        label: Msg::LblAiCodexModel,
        desc: Msg::DescAiCodexModel,
        kind: SettingKind::Text,
        default: "sol",
    },
    // ★ Codex 탭 전용 기본값(사용자 11-11 "Claude · Codex 설정을 따로") — Claude는 ai.mode/effort/auto.
    Entry {
        key: "ai.codex_mode",
        cat: Msg::CatAi,
        label: Msg::LblAiCodexMode,
        desc: Msg::DescAiCodexMode,
        kind: SettingKind::Choice(AI_MODE_OPTS),
        default: "api",
    },
    Entry {
        key: "ai.codex_effort",
        cat: Msg::CatAi,
        label: Msg::LblAiCodexEffort,
        desc: Msg::DescAiCodexEffort,
        kind: SettingKind::Choice(AI_EFFORT_OPTS),
        default: "medium",
    },
    Entry {
        key: "ai.codex_auto",
        cat: Msg::CatAi,
        label: Msg::LblAiCodexAuto,
        desc: Msg::DescAiCodexAuto,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ai.composer_max_lines",
        cat: Msg::CatAi,
        label: Msg::LblAiComposerMaxLines,
        desc: Msg::DescAiComposerMaxLines,
        kind: SettingKind::Int { min: 2, max: 40 },
        default: "8",
    },
    Entry {
        key: "ai.prices",
        cat: Msg::CatAi,
        label: Msg::LblAiPrices,
        desc: Msg::DescAiPrices,
        kind: SettingKind::Text,
        default: AI_PRICES_DEFAULT,
    },
    // ★ 표시 레벨 · 결과 탭 · MCP 시작 제한(사용자 11-12).
    Entry {
        key: "ai.verbosity",
        cat: Msg::CatAi,
        label: Msg::LblAiVerbosity,
        desc: Msg::DescAiVerbosity,
        kind: SettingKind::Choice(AI_VERBOSITY_OPTS),
        default: "basic",
    },
    // ★ 최종 조회문을 결과 그리드에 보이는 방법(사용자 11-12): auto = 턴이 끝나면 마지막 ```sql 조회문을 자동 실행 · manual = ▦ 버튼.
    Entry {
        key: "ai.show_result",
        cat: Msg::CatAi,
        label: Msg::LblAiShowResult,
        desc: Msg::DescAiShowResult,
        kind: SettingKind::Choice(AI_SHOW_RESULT_OPTS),
        default: "auto",
    },
    // ★ AI ↔ 편집기 연동(app/ai_editor.rs · 사용자 11-12 "설정으로 변경할 수 있도록").
    Entry {
        key: "ai.send_target",
        cat: Msg::CatAi,
        label: Msg::LblAiSendTarget,
        desc: Msg::DescAiSendTarget,
        kind: SettingKind::Choice(AI_SEND_TARGET_OPTS),
        default: "side",
    },
    Entry {
        key: "ai.error_offer",
        cat: Msg::CatAi,
        label: Msg::LblAiErrorOffer,
        desc: Msg::DescAiErrorOffer,
        kind: SettingKind::Bool,
        // 기본 끔(사용자 11-12) — AI를 한 번 써 본 뒤 추천 알림(`notice.ai_error_offer`)의 [켜기]로 켠다.
        default: "off",
    },
    Entry {
        key: "ai.replace_target",
        cat: Msg::CatAi,
        label: Msg::LblAiReplaceTarget,
        desc: Msg::DescAiReplaceTarget,
        kind: SettingKind::Choice(AI_REPLACE_OPTS),
        default: "selection",
    },
    Entry {
        key: "ai.diff_context",
        cat: Msg::CatAi,
        label: Msg::LblAiDiffContext,
        desc: Msg::DescAiDiffContext,
        kind: SettingKind::Int { min: 0, max: 20 },
        default: "3",
    },
    Entry {
        key: "ai.line_links",
        cat: Msg::CatAi,
        label: Msg::LblAiLineLinks,
        desc: Msg::DescAiLineLinks,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ AI 파일 작업 = 기본은 탭을 거치지 않는 백그라운드 파일 I/O + 바뀐 파일 링크(사용자 12-06 "편집 탭을 사용하느라 탭 이동 ·
    //   포커스 이동 등 SQL 편집 도구로서 본질적인 불편") · 켬 = 종전처럼 탭으로 열어 고친다.
    Entry {
        key: "ai.edit_in_tabs",
        cat: Msg::CatAi,
        label: nsql_i18n::area::AiFilesMsg::LblEditInTabs.msg(),
        desc: nsql_i18n::area::AiFilesMsg::DescEditInTabs.msg(),
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ai.steer",
        cat: Msg::CatAi,
        label: Msg::LblAiSteer,
        desc: Msg::DescAiSteer,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ai.prompt_explain",
        cat: Msg::CatAi,
        label: Msg::LblAiPromptExplain,
        desc: Msg::DescAiPromptExplain,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ai.prompt_fix",
        cat: Msg::CatAi,
        label: Msg::LblAiPromptFix,
        desc: Msg::DescAiPromptFix,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "ai.prompt_optimize",
        cat: Msg::CatAi,
        label: Msg::LblAiPromptOptimize,
        desc: Msg::DescAiPromptOptimize,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ 데이터 보호 하네스(guard.rs · 사용자 11-12): 비운영 세션의 일반 변경 자동 승인 · 대량 기준 행 수. 운영 세션에는 닿지 않는다.
    // ★ 승인 수준(사용자 12-24 · D-602): 기본 = DB 데이터 · 스키마 변경만 묻는다 · app = 앱 쓰기도 · all = 행 데이터 동의도.
    Entry {
        key: "ai.approval",
        cat: Msg::CatAi,
        label: nsql_i18n::area::AiApprovalMsg::LblApproval.msg(),
        desc: nsql_i18n::area::AiApprovalMsg::DescApproval.msg(),
        kind: SettingKind::Choice(AI_APPROVAL_OPTS),
        default: "changes",
    },
    Entry {
        key: "ai.guard_auto_write",
        cat: Msg::CatAi,
        label: Msg::LblAiGuardAutoWrite,
        desc: Msg::DescAiGuardAutoWrite,
        kind: SettingKind::Choice(AI_GUARD_AUTO_OPTS),
        default: "off",
    },
    // ★ 카탈로그(메타) 조회 = 행 데이터 동의 없이(사용자 11-14 · 기본 켬): 데이터 사전만 읽는 조회문에 한한다.
    // ★ 메타 우선 하네스(사용자 11-14 · 기본 켬): 사전 SQL 전에 앱이 적재해 둔 메타(이름·코멘트·컬럼)를 먼저 쓰게 한다.
    Entry {
        key: "ai.meta_first",
        cat: Msg::CatAi,
        label: Msg::LblAiMetaFirst,
        desc: Msg::DescAiMetaFirst,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ai.meta_auto",
        cat: Msg::CatAi,
        label: Msg::LblAiMetaAuto,
        desc: Msg::DescAiMetaAuto,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ai.guard_bulk_rows",
        cat: Msg::CatAi,
        label: Msg::LblAiGuardBulkRows,
        desc: Msg::DescAiGuardBulkRows,
        kind: SettingKind::Int {
            min: 1,
            max: 100_000_000,
        },
        default: "1000",
    },
    Entry {
        key: "ai.result_tabs",
        cat: Msg::CatAi,
        label: Msg::LblAiResultTabs,
        desc: Msg::DescAiResultTabs,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ai.mcp_timeout_secs",
        cat: Msg::CatAi,
        label: Msg::LblAiMcpTimeout,
        desc: Msg::DescAiMcpTimeout,
        kind: SettingKind::Int { min: 10, max: 600 },
        default: "120",
    },
    // ★ hooks(docs/110 §16 · 11-11): 턴 끝 후처리 — ```sql 블록 앱 포맷 · 빈 줄 정리.
    Entry {
        key: "ai.hook_format_sql",
        cat: Msg::CatAi,
        label: Msg::LblAiHookFormatSql,
        desc: Msg::DescAiHookFormatSql,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ai.hook_tidy",
        cat: Msg::CatAi,
        label: Msg::LblAiHookTidy,
        desc: Msg::DescAiHookTidy,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ CLI 미리 띄우기(사용자 11-12 "첫 응답속도를 최소화"): 글을 치기 시작하면 CLI 프로세스를 먼저 띄운다(요청은 안 보냄).
    Entry {
        key: "ai.prewarm",
        cat: Msg::CatAi,
        label: Msg::LblAiPrewarm,
        desc: Msg::DescAiPrewarm,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 첨부의 비밀 가림 안내(사용자 11-11 "경고는 하되 첨부는 되게 · 경고 끄기 가능 · 기본 = 경고") — 가림 자체는 끌 수 없다.
    Entry {
        key: "ai.secret_warn",
        cat: Msg::CatAi,
        label: Msg::LblAiSecretWarn,
        desc: Msg::DescAiSecretWarn,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ai.paste_chip_chars",
        cat: Msg::CatAi,
        label: Msg::LblAiPasteChipChars,
        desc: Msg::DescAiPasteChipChars,
        kind: SettingKind::Int {
            min: 0,
            max: 1_000_000,
        },
        default: "2000",
    },
    Entry {
        key: "ai.wif_login_timeout_secs",
        cat: Msg::CatAi,
        label: Msg::LblAiWifLoginTimeoutSecs,
        desc: Msg::DescAiWifLoginTimeoutSecs,
        kind: SettingKind::Int { min: 30, max: 3600 },
        default: "180",
    },
    Entry {
        key: "ai.side",
        cat: Msg::CatAi,
        label: Msg::LblAiSide,
        desc: Msg::DescAiSide,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ai.side_width",
        cat: Msg::CatAi,
        label: Msg::LblAiSideWidth,
        desc: Msg::DescAiSideWidth,
        kind: SettingKind::Int {
            min: 240,
            max: 1200,
        },
        default: "420",
    },
    Entry {
        key: "ai.mcp_port",
        cat: Msg::CatAi,
        label: Msg::LblAiMcpPort,
        desc: Msg::DescAiMcpPort,
        kind: SettingKind::Int { min: 0, max: 65535 },
        default: "0",
    },
    // ★ 변수 창 👁 보기(사용자 11-11 "원문은 어떻게 확인?"): 비밀 행의 값 열 오른쪽 끝 눈 버튼을 **누르고 있는 동안만** 원문 ·
    //   로그·저장·덤프에는 안 남는다.
    Entry {
        key: "vars.reveal_secret",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsRevealSecret,
        desc: Msg::DescVarsRevealSecret,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "vars.intrinsic",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsIntrinsic,
        desc: Msg::DescVarsIntrinsic,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "vars.expand_at",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsExpandAt,
        desc: Msg::DescVarsExpandAt,
        kind: SettingKind::Choice(VARS_EXPAND_OPTS),
        default: "assign",
    },
    // ★ D-355(10-24): 변수 창이 열려 있을 때 실행 끝에 stale 수식(사용 시 모드)을 한 묶음으로 재계산 · 끔 = 표시만 + ⟳ 수동.
    Entry {
        key: "vars.refresh_on_run",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsRefreshOnRun,
        desc: Msg::DescVarsRefreshOnRun,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "vars.max_value_kb",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsMaxValueKb,
        desc: Msg::DescVarsMaxValueKb,
        kind: SettingKind::Int {
            min: 0,
            max: 1_048_576,
        },
        default: "1024",
    },
    // D-136: 파일별 변수 보존(`<설정 폴더>/vars/<경로 해시>.sql` — 실행 가능한 VAR/EXEC 스크립트 · 비밀·커서·여러 줄 제외).
    Entry {
        key: "vars.global_persist",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsGlobalPersist,
        desc: Msg::DescVarsGlobalPersist,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-307(사용자 10-07): CLI `nsql run`도 글로벌 층 파일을 쓸 것인가 — 기본 끔 · 실행 시작 때 읽고 끝날 때 쓴다(설정은 실행마다 새로 읽힘).
    Entry {
        key: "vars.cli_global",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsCliGlobal,
        desc: Msg::DescVarsCliGlobal,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "vars.persist",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsPersist,
        desc: Msg::DescVarsPersist,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "vars.persist_days",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsPersistDays,
        desc: Msg::DescVarsPersistDays,
        kind: SettingKind::Int { min: 0, max: 3650 },
        default: "90",
    },
    // D-137: 값이 없는 채로 읽히는 바인드·미정의 `&` = 실행당 한 번 묻기(prompt) / 말없이 NULL·빈 글(auto · 종전) / 오류(error).
    Entry {
        key: "vars.undeclared",
        cat: Msg::CatScriptVars,
        label: Msg::LblVarsUndeclared,
        desc: Msg::DescVarsUndeclared,
        kind: SettingKind::Choice(VARS_UNDECLARED_OPTS),
        default: "prompt",
    },
    // REF CURSOR 자동 표시(09-21): `VAR rc REFCURSOR` + `EXEC proc(:rc)` 뒤 커서를 바로 결과 탭으로(둘 이상이면 각각) · 끄면 `PRINT rc`.
    Entry {
        key: "run.cursor_autoshow",
        cat: Msg::CatScriptVars,
        label: Msg::LblCursorAutoshow,
        desc: Msg::DescCursorAutoshow,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ── 스크립트 엔진 엄격 모드(T-9 · 09-16) — 배치에서 미정의 &var·암묵 :bind를 오류로. 자주 안 바꾸므로 HIDDEN(`nsql config list all`).
    // ★ 라이선스 게이트(docs/23 §4-2 · T-36 · 09-27 · ★ D-145 09-28): **기본 끔** — 개인 사용은 라이선스 없이 전 기능(사용자 09-28
    //   "개인 사용인 경우 모든 기능 오픈 · 차후 일부 제한으로 바뀔 수 있다"). 켜면 Debug·Release 모두 Pro/Org 게이트 12곳 적용(게이트 시험 =
    //   격리 홈에서 on). 종전 `license.gates_dev`(Debug 전용 · Release 늘 켬)에서 이름·뜻이 바뀌었다(RENAMED). HIDDEN.
    // ★ 확장 드라이버 다운로드(T-29 · docs/22 §3 · 사용자 10-22 = 별도 저장소 없이 nexa-sql 저장소 · 10-23 = DBMS ▸ 드라이버 분류로): 저장소(owner/name · 색인 = `drivers/index.json` ·
    //   자산 = Releases `drivers-v<ver>` 프리릴리스 하나에 전 드라이버 · D-349) · HTTPS 요청 하나의 상한(초 · 10초 초과 = `_secs` 규칙 94 §6-5).
    //   네트워크는 `nsql driver search/install/update`(사용자 동작)에서만 · 토큰은 `NSQL_GITHUB_TOKEN` 환경 변수(설정 파일에 안 적는다).
    Entry {
        key: "driver.repo",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverRepo,
        desc: Msg::DescDriverRepo,
        kind: SettingKind::Text,
        default: "SosomLab/nexa-sql",
    },
    Entry {
        key: "driver.http_timeout_secs",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverHttpTimeout,
        desc: Msg::DescDriverHttpTimeout,
        kind: SettingKind::Int { min: 5, max: 600 },
        default: "30",
    },
    // ★ 사용자 11-10 "네트워크 접속 확인을 다운로드 직전에 게이트로 · 최대한 짧게 · 다운로드 행위별 1회": 닿지 않으면 다운로드를 시도하지
    //   않고 오프라인 번들 안내(-1352). DNS + TCP 접속 1회 · 데이터 없음 · 0 = 끔(94 §6-5: 10초 이하 = ms).
    Entry {
        key: "driver.net_check_ms",
        cat: Msg::CatDbmsDrivers,
        label: Msg::LblDriverNetCheck,
        desc: Msg::DescDriverNetCheck,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000,
        },
        default: "1500",
    },
    Entry {
        key: "license.gates",
        // ★ 고급 ▸ 내부(사용자 10-07 "개발자/사용자가 볼 수 없어야") — 설정 창에는 고급을 켜도 안 보인다(`INTERNAL_CATEGORIES`).
        cat: Msg::CatInternal,
        label: Msg::LblLicenseGatesDev,
        desc: Msg::DescLicenseGatesDev,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "script.strict",
        cat: Msg::CatScriptVars,
        label: Msg::LblScriptStrict,
        desc: Msg::DescScriptStrict,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ D-272(10-10): `&이름` 치환 = 전 방언 · auto = Oracle만 미정의면 묻기 · 다른 방언은 정의된 이름만(미정의 = 글자 그대로 `'R&D'`) ·
    //   on = 전 방언 묻기 고정 · off = 치환 없음.
    Entry {
        key: "script.define",
        cat: Msg::CatScriptVars,
        label: Msg::LblScriptDefine,
        desc: Msg::DescScriptDefine,
        kind: SettingKind::Choice(SCRIPT_DEFINE_OPTS),
        default: "auto",
    },
    // ★ T-149 잔여(10-30 · 63a §10): 문자열 리터럴 안의 `&이름`도 바꾸는가 — 기본 켬(SQL*Plus 그대로) · 끄면 'R&D' 보존.
    Entry {
        key: "script.define_in_strings",
        cat: Msg::CatScriptVars,
        label: Msg::LblScriptDefineInStrings,
        desc: Msg::DescScriptDefineInStrings,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "settings.json_editor",
        cat: Msg::CatSession,
        label: Msg::LblJsonEditor,
        desc: Msg::DescJsonEditor,
        kind: SettingKind::Choice(JSON_EDITOR_OPTS),
        default: "external",
    },
    Entry {
        key: "session.mode",
        cat: Msg::CatSession,
        label: Msg::LblSessionMode,
        desc: Msg::DescSessionMode,
        kind: SettingKind::Choice(SESSION_MODE_OPTS),
        default: "shared",
    },
    // 데모(사용자 09-17): 최초 실행 1회 "샘플 데이터(Demo) 만들까요?" 팝업을 띄웠는가(자동 기억 · HIDDEN).
    Entry {
        key: "demo.prompted",
        // ★ 고급 ▸ 기억된 상태(사용자 10-07 "별도 그룹으로") — 앱이 스스로 적는 값.
        cat: Msg::CatRemembered,
        label: Msg::LblDemoPrompted,
        desc: Msg::DescDemoPrompted,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 숨겨진 메시지(사용자 10-21 "다시 보지 않기 + 설정에서 다시 켜기"): 안내의 [다시 보지 않기] 버튼이 `off`로 적고, 이 분류에서 `on`으로
    //   되돌린다. 키 이름 = `notice.<안내>` · 새 "다시 보지 않기" 안내는 같은 접두로 여기에 등재한다.
    // ★ AI 첫 사용 뒤 한 번 보이는 추천("실행 오류에 AI 수정 요청 알림 켜기" · 사용자 11-12) — 보인 뒤 off로 바뀐다.
    Entry {
        key: "notice.ai_error_offer",
        cat: Msg::CatHiddenMessages,
        label: Msg::LblNoticeAiErrOffer,
        desc: Msg::DescNoticeAiErrOffer,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "notice.oracle_thin",
        cat: Msg::CatHiddenMessages,
        label: Msg::LblNoticeOraThin,
        desc: Msg::DescNoticeOraThin,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "log.open_at_start",
        cat: Msg::CatLog,
        label: Msg::LblLogOpenAtStart,
        desc: Msg::DescLogOpenAtStart,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "log.format",
        cat: Msg::CatLog,
        label: Msg::LblLogFormat,
        desc: Msg::DescLogFormat,
        kind: SettingKind::Choice(LOG_FORMAT_OPTS),
        default: "raw",
    },
    // ── 로그 형식 어댑터 확장(사용자 09-16 · 4종 전부): 템플릿 · 파일 싱크 · 필터/컬럼.
    Entry {
        key: "log.template",
        cat: Msg::CatLog,
        label: Msg::LblLogTemplate,
        desc: Msg::DescLogTemplate,
        kind: SettingKind::Text,
        default: "{time} {kind:<8} {msg}",
    },
    Entry {
        key: "log.file",
        cat: Msg::CatLog,
        label: Msg::LblLogFile,
        desc: Msg::DescLogFile,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "log.file_format",
        cat: Msg::CatLog,
        label: Msg::LblLogFileFormat,
        desc: Msg::DescLogFileFormat,
        kind: SettingKind::Choice(LOG_FILE_FORMAT_OPTS),
        default: "same",
    },
    Entry {
        key: "log.file_max_kb",
        cat: Msg::CatLog,
        label: Msg::LblLogFileMaxKb,
        desc: Msg::DescLogFileMaxKb,
        kind: SettingKind::Int {
            min: 64,
            max: 1_048_576,
        },
        default: "5120",
    },
    Entry {
        key: "log.kinds",
        cat: Msg::CatLog,
        label: Msg::LblLogKinds,
        desc: Msg::DescLogKinds,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "log.columns",
        cat: Msg::CatLog,
        label: Msg::LblLogColumns,
        desc: Msg::DescLogColumns,
        kind: SettingKind::Text,
        default: "",
    },
    // ★ T-124 세션 필터(11-03 · D-446): 로그 창 우클릭 ▸ 세션이 고른 라벨(마지막 선택 기억 · 비면 전부).
    Entry {
        key: "log.session_filter",
        cat: Msg::CatLog,
        label: Msg::LblLogSessionFilter,
        desc: Msg::DescLogSessionFilter,
        kind: SettingKind::Text,
        default: "",
    },
    // ── 로그 창 스위치 3종(사용자 09-16) — 창 아래 스위치와 같은 값(자동 기억).
    Entry {
        key: "log.wrap",
        cat: Msg::CatLog,
        label: Msg::LblLogWrap,
        desc: Msg::DescLogWrap,
        kind: SettingKind::Bool,
        default: "off",
    },
    // 개발자 모드(사용자 09-17 · docs/48): 상세 로그는 이 두 키가 만드는 마스크가 켜져 있을 때만 **생성**된다.
    Entry {
        key: "log.dev_mode",
        cat: Msg::CatLog,
        label: Msg::LblLogDevMode,
        desc: Msg::DescLogDevMode,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "log.dev_layers",
        cat: Msg::CatLog,
        label: Msg::LblLogDevLayers,
        desc: Msg::DescLogDevLayers,
        kind: SettingKind::Text,
        default: "net,exec,fetch,load,render,ext",
    },
    Entry {
        key: "log.newest_first",
        cat: Msg::CatLog,
        label: Msg::LblLogNewestFirst,
        desc: Msg::DescLogNewestFirst,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "log.switch_scale",
        cat: Msg::CatLog,
        label: Msg::LblLogSwitchScale,
        desc: Msg::DescLogSwitchScale,
        kind: SettingKind::Int { min: 50, max: 150 },
        default: "80",
    },
    // ★ T-66(11-24 · D-515): 편집기·그리드·로그 창의 구현 상수 → 비노출 설정(`HIDDEN`) — 기본값 = 종전 상수 그대로(값 불변).
    Entry {
        key: "log.tip_ms",
        cat: Msg::CatLog,
        label: Msg::LblLogTipMs,
        desc: Msg::DescLogTipMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "600",
    },
    Entry {
        key: "log.pad",
        cat: Msg::CatLog,
        label: Msg::LblLogPad,
        desc: Msg::DescLogPad,
        kind: SettingKind::Int { min: 0, max: 40 },
        default: "6",
    },
    Entry {
        key: "log.row_extra",
        cat: Msg::CatLog,
        label: Msg::LblLogRowExtra,
        desc: Msg::DescLogRowExtra,
        kind: SettingKind::Int { min: 0, max: 40 },
        default: "4",
    },
    Entry {
        key: "log.switch_track_w",
        cat: Msg::CatLog,
        label: Msg::LblLogSwitchTrackW,
        desc: Msg::DescLogSwitchTrackW,
        kind: SettingKind::Int { min: 8, max: 80 },
        default: "20",
    },
    Entry {
        key: "log.switch_gap",
        cat: Msg::CatLog,
        label: Msg::LblLogSwitchGap,
        desc: Msg::DescLogSwitchGap,
        kind: SettingKind::Int { min: 0, max: 40 },
        default: "3",
    },
    Entry {
        key: "log.switch_label_extra",
        cat: Msg::CatLog,
        label: Msg::LblLogSwitchLabelExtra,
        desc: Msg::DescLogSwitchLabelExtra,
        kind: SettingKind::Int { min: 0, max: 80 },
        default: "14",
    },
    Entry {
        key: "log.wheel_div",
        cat: Msg::CatLog,
        label: Msg::LblLogWheelDiv,
        desc: Msg::DescLogWheelDiv,
        kind: SettingKind::Int { min: 1, max: 20 },
        default: "3",
    },
    Entry {
        key: "log.window_w",
        cat: Msg::CatLog,
        label: Msg::LblLogWindowW,
        desc: Msg::DescLogWindowW,
        kind: SettingKind::Int {
            min: 200,
            max: 4000,
        },
        default: "592",
    },
    Entry {
        key: "log.window_h",
        cat: Msg::CatLog,
        label: Msg::LblLogWindowH,
        desc: Msg::DescLogWindowH,
        kind: SettingKind::Int {
            min: 120,
            max: 4000,
        },
        default: "320",
    },
    Entry {
        key: "log.menu_min_w",
        cat: Msg::CatLog,
        label: Msg::LblLogMenuMinW,
        desc: Msg::DescLogMenuMinW,
        kind: SettingKind::Int { min: 60, max: 600 },
        default: "160",
    },
    Entry {
        key: "editor.tab_tip_ms",
        cat: Msg::CatTabs,
        label: Msg::LblEdTabTipMs,
        desc: Msg::DescEdTabTipMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "900",
    },
    Entry {
        key: "editor.close_confirm_ms",
        cat: Msg::CatTabs,
        label: Msg::LblEdCloseConfirmMs,
        desc: Msg::DescEdCloseConfirmMs,
        kind: SettingKind::Int {
            min: 500,
            max: 10000,
        },
        default: "3000",
    },
    Entry {
        key: "editor.sections_settle_ms",
        cat: Msg::CatEditor,
        label: Msg::LblEdSectionsSettleMs,
        desc: Msg::DescEdSectionsSettleMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "400",
    },
    Entry {
        key: "editor.detect_indent_lines",
        cat: Msg::CatEditor,
        label: Msg::LblEdDetectIndentLines,
        desc: Msg::DescEdDetectIndentLines,
        kind: SettingKind::Int {
            min: 10,
            max: 100000,
        },
        default: "2000",
    },
    Entry {
        key: "editor.badge_menu_w",
        cat: Msg::CatTabs,
        label: Msg::LblEdBadgeMenuW,
        desc: Msg::DescEdBadgeMenuW,
        kind: SettingKind::Int { min: 80, max: 800 },
        default: "260",
    },
    Entry {
        key: "editor.tab_menu_w",
        cat: Msg::CatTabs,
        label: Msg::LblEdTabMenuW,
        desc: Msg::DescEdTabMenuW,
        kind: SettingKind::Int { min: 80, max: 800 },
        default: "200",
    },
    Entry {
        key: "grid.cell_pad",
        cat: Msg::CatGrid,
        label: Msg::LblGridCellPad,
        desc: Msg::DescGridCellPad,
        kind: SettingKind::Int { min: 0, max: 40 },
        default: "6",
    },
    Entry {
        key: "grid.chip_strip_h",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridChipStripH,
        desc: Msg::DescGridChipStripH,
        kind: SettingKind::Int { min: 12, max: 80 },
        default: "26",
    },
    Entry {
        key: "grid.page_box_w",
        cat: Msg::CatGrid,
        label: Msg::LblGridPageBoxW,
        desc: Msg::DescGridPageBoxW,
        kind: SettingKind::Int { min: 30, max: 300 },
        default: "64",
    },
    Entry {
        key: "grid.insert_band_w",
        cat: Msg::CatGrid,
        label: Msg::LblGridInsertBandW,
        desc: Msg::DescGridInsertBandW,
        kind: SettingKind::Int { min: 1, max: 20 },
        default: "3",
    },
    Entry {
        key: "grid.autosize_rows",
        cat: Msg::CatGrid,
        label: Msg::LblGridAutosizeRows,
        desc: Msg::DescGridAutosizeRows,
        kind: SettingKind::Int {
            min: 1,
            max: 100000,
        },
        default: "200",
    },
    Entry {
        key: "grid.autofit_rows",
        cat: Msg::CatGrid,
        label: Msg::LblGridAutofitRows,
        desc: Msg::DescGridAutofitRows,
        kind: SettingKind::Int {
            min: 1,
            max: 1000000,
        },
        default: "5000",
    },
    Entry {
        key: "grid.type_sample_rows",
        cat: Msg::CatGrid,
        label: Msg::LblGridTypeSampleRows,
        desc: Msg::DescGridTypeSampleRows,
        kind: SettingKind::Int {
            min: 1,
            max: 100000,
        },
        default: "200",
    },
    Entry {
        key: "grid.dblclick_ms",
        cat: Msg::CatGrid,
        label: Msg::LblGridDblclickMs,
        desc: Msg::DescGridDblclickMs,
        kind: SettingKind::Int {
            min: 100,
            max: 1000,
        },
        // 500 = `ui.dblclick_ms`와 같은 값(사용자 결정 D-529 · 11-24 · 종전 400).
        default: "500",
    },
    Entry {
        key: "grid.mark_tip_ms",
        cat: Msg::CatGridFilter,
        label: Msg::LblGridMarkTipMs,
        desc: Msg::DescGridMarkTipMs,
        kind: SettingKind::Int { min: 0, max: 5000 },
        default: "450",
    },
    Entry {
        key: "grid.result_menu_w",
        cat: Msg::CatGrid,
        label: Msg::LblGridResultMenuW,
        desc: Msg::DescGridResultMenuW,
        kind: SettingKind::Int { min: 80, max: 800 },
        default: "200",
    },
    Entry {
        key: "log.always_on_top",
        cat: Msg::CatLog,
        label: Msg::LblLogOnTop,
        desc: Msg::DescLogOnTop,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "log.autoscroll",
        cat: Msg::CatLog,
        label: Msg::LblLogAutoscroll,
        desc: Msg::DescLogAutoscroll,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.font_size",
        cat: Msg::CatEditor,
        label: Msg::LblEditorFontSize,
        desc: Msg::DescEditorFontSize,
        kind: SettingKind::Size { min: 8, max: 40 },
        default: "16",
    },
    // ★ 줄 간격(134차 win 10-21 · 사용자 "16 px 기준 비율 · Word/PPT·Sublime·VS Code·IntelliJ 조사" · docs/118): 방식 = Word/PPT의 셋(배수 ·
    //   고정 · 최소) · 값 = 방식에 따라 배수(IntelliJ 1.2 · VS Code < 8)나 px. 기본 배수 1.2 = 16 px 글꼴에서 19 px(종전 24의 80 %).
    Entry {
        key: "editor.line_height_mode",
        cat: Msg::CatEditor,
        label: Msg::LblEditorLineHeightMode,
        desc: Msg::DescEditorLineHeightMode,
        kind: SettingKind::Choice(LINE_HEIGHT_MODE_OPTS),
        default: "multiple",
    },
    Entry {
        key: "editor.line_height",
        cat: Msg::CatEditor,
        label: Msg::LblEditorLineHeight,
        desc: Msg::DescEditorLineHeight,
        kind: SettingKind::Text,
        default: "1.2",
    },
    // 편집기 고정폭 글꼴(사용자 09-17): 비면 OS별 기본 사슬(D2Coding → Sarasa → Nanum Gothic Coding → OS 고정폭 → 한글 UI 본) ·
    // 이름을 주면 먼저 시도하고 못 찾으면 같은 사슬로 fail-over(nexa-font `mono_font`).
    Entry {
        key: "editor.font_face",
        cat: Msg::CatEditor,
        label: Msg::LblEditorFontFace,
        desc: Msg::DescEditorFontFace,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "grid.font_face",
        cat: Msg::CatGrid,
        label: Msg::LblGridFontFace,
        desc: Msg::DescGridFontFace,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "grid.font_size",
        cat: Msg::CatGrid,
        label: Msg::LblGridFontSize,
        desc: Msg::DescGridFontSize,
        kind: SettingKind::Size { min: 8, max: 40 },
        default: "13",
    },
    // ── ★ 성능 거버너(docs/39 T-90a/T-90d · 09-16) — 마스터 `perf.mode` + 신설 부하원 키(모드별 값은 `perf::PERF`).
    Entry {
        key: "perf.mode",
        cat: Msg::CatPerformance,
        label: Msg::LblPerfMode,
        desc: Msg::DescPerfMode,
        kind: SettingKind::Choice(perf::PERF_MODE_OPTS),
        // 기본 full = 지금 동작 그대로(D-58) · 배터리/원격이면 상태줄 안내만.
        default: "full",
    },
    // ★ 실행 속도 향상(사용자 09-17): UI 구성·부가 표시·폴링·I/O 키(`perf::BOOST`)를 최적값으로 강제 + 설정 창 잠금 · 동작 영향 0.
    // macOS 화면 내보내기(T-147 · D-133 ②) — IOSurface 풀(할당·복사 0 · 색 맞춤 = 합성기) / 종전 softbuffer. 다른 OS는 무시.
    // ★ T-121 (b)(10-30): 세션이 0인(오프라인) 탐색기 칸들의 메타 합계 상한(MB) — 넘으면 오래 안 쓴 칸부터 컬럼 층 → 전체 순으로 비운다 · 0 = 없음.
    Entry {
        key: "meta.cache_mb",
        cat: Msg::CatPerformance,
        label: Msg::LblMetaCacheMb,
        desc: Msg::DescMetaCacheMb,
        kind: SettingKind::Int { min: 0, max: 4096 },
        default: "256",
    },
    Entry {
        key: "gfx.linux_backend",
        cat: Msg::CatPerformance,
        label: Msg::LblLinuxBackend,
        desc: Msg::DescLinuxBackend,
        kind: SettingKind::Choice(LINUX_BACKEND_OPTS),
        // 기본 = X11(XWayland): winit 0.30의 Wayland 경로는 부모 창·창 활성화를 지원하지 않아 모달(접속·파일·비밀번호 창)이
        // 메인 뒤로 숨는다(사용자 09-22). Wayland 네이티브는 선택.
        default: "x11",
    },
    Entry {
        key: "clipboard.x11_native",
        cat: Msg::CatPerformance,
        label: Msg::LblClipX11Native,
        desc: Msg::DescClipX11Native,
        kind: SettingKind::Bool,
        // 기본 = 켬: Linux 클립보드를 X11 selection으로 **앱이 직접**(외부 wl-copy/xclip 없이 · 09-26). 끄면 종전 CLI 경로.
        default: "on",
    },
    Entry {
        key: "gfx.mac_present",
        cat: Msg::CatPerformance,
        label: Msg::LblMacPresent,
        desc: Msg::DescMacPresent,
        kind: SettingKind::Choice(MAC_PRESENT_OPTS),
        // ★ 09-24 기본 = IOSurface(D-133 ② 전환 · 100차 실측: Debug(의존 최적화) 프레임 48 → 13.9 ms · present 36 → 3.1 ms). 만들기에
        //   실패하면 `present.rs`가 조용히 softbuffer로 돌아간다 · 빈 창이 보이면 `softbuffer`로 되돌린다(86차 Intel+AMD 사례는 87차에 수정).
        default: "iosurface",
    },
    // ★ IOSurface 유휴 해제(118차 mac · nexa-ui 193차 `LayerPresenter::trim_idle` · HIDDEN): 마지막 프레임 뒤 이 시간(ms) 프레임이 없으면
    //   메인 창 표면 풀을 앞 장만 남긴다(0 = 끔). 10초 이하 기본값 = ms 단위 규칙(94 §6-5).
    // ★ 더티 영역 present(T-224 · D-375 · 11-21): 캐럿 깜빡임 같은 "영역을 아는" 프레임은 그 사각형만 그리고 낸다. 기본 끔 =
    //   화면 일부가 옛 그림으로 남는 결함이 숨어 있을 수 있어 실기 확인 뒤 켠다(사용자 11-21).
    Entry {
        key: "gfx.partial_redraw",
        cat: Msg::CatPerformance,
        label: Msg::LblPartialRedraw,
        desc: Msg::DescPartialRedraw,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "gfx.mac_present_trim_ms",
        cat: Msg::CatPerformance,
        label: Msg::LblMacPresentTrim,
        desc: Msg::DescMacPresentTrim,
        kind: SettingKind::Int {
            min: 0,
            max: 600_000,
        },
        default: "1500",
    },
    Entry {
        key: "perf.boost",
        cat: Msg::CatPerformance,
        label: Msg::LblPerfBoost,
        desc: Msg::DescPerfBoost,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "ui.menu_icons",
        cat: Msg::CatAppearance,
        label: Msg::LblMenuIcons,
        desc: Msg::DescMenuIcons,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "ui.clipboard_probe",
        cat: Msg::CatAppearance,
        label: Msg::LblClipboardProbe,
        desc: Msg::DescClipboardProbe,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "log.max_lines",
        cat: Msg::CatLog,
        label: Msg::LblLogMaxLines,
        desc: Msg::DescLogMaxLines,
        kind: SettingKind::Int {
            min: 100,
            max: 1_000_000,
        },
        default: "10000",
    },
    Entry {
        key: "txlog.max_entries",
        cat: Msg::CatLog,
        label: Msg::LblTxLogMax,
        desc: Msg::DescTxLogMax,
        kind: SettingKind::Int {
            min: 16,
            max: 1_000_000,
        },
        default: "10000",
    },
    Entry {
        key: "editor.undo_budget_mb",
        cat: Msg::CatUndo,
        label: Msg::LblUndoBudget,
        desc: Msg::DescUndoBudget,
        kind: SettingKind::Int { min: 1, max: 4096 },
        default: "64",
    },
    Entry {
        key: "editor.undo_group_ms",
        cat: Msg::CatUndo,
        label: Msg::LblUndoGroupMs,
        desc: Msg::DescUndoGroupMs,
        kind: SettingKind::Int { min: 0, max: 60000 },
        default: "1500",
    },
    Entry {
        key: "editor.undo_persist",
        cat: Msg::CatUndo,
        label: Msg::LblUndoPersist,
        desc: Msg::DescUndoPersist,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "editor.undo_persist_mb",
        cat: Msg::CatUndo,
        label: Msg::LblUndoPersistMb,
        desc: Msg::DescUndoPersistMb,
        kind: SettingKind::Int { min: 1, max: 64 },
        default: "4",
    },
    Entry {
        key: "editor.undo_persist_days",
        cat: Msg::CatUndo,
        label: Msg::LblUndoPersistDays,
        desc: Msg::DescUndoPersistDays,
        kind: SettingKind::Int { min: 0, max: 3650 },
        default: "30",
    },
    // ★ 로컬 히스토리(docs/19 §3 · C-1 11-06 · O-1 공용): 파일 저장(·객체 열기/컴파일/서버 본) 시점 스냅샷 = `NSQL_HOME/history/` ·
    //   항목당 수(오래된 것부터 · 고정 보존) · 전체 MB(오래된 것부터).
    Entry {
        key: "history.enabled",
        cat: Msg::CatUndo,
        label: Msg::LblHistoryEnabled,
        desc: Msg::DescHistoryEnabled,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ O-1 서버 변경 자동 확인(D-499 · 사용자 11-23): 오브젝트 탭이 활성화될 때 마지막 확인에서 이 초가 지났으면 한 번 확인 ·
    //   0 = 끔(기본 · 수동 명령 `edit.history_check`만) · 주기 폴링 아님(26 §8 · 39 §3 원장 등재).
    Entry {
        key: "history.server_check_secs",
        cat: Msg::CatUndo,
        label: Msg::LblHistoryServerCheck,
        desc: Msg::DescHistoryServerCheck,
        kind: SettingKind::Int { min: 0, max: 86400 },
        default: "0",
    },
    Entry {
        key: "history.max_per_item",
        cat: Msg::CatUndo,
        label: Msg::LblHistoryMaxPerItem,
        desc: Msg::DescHistoryMaxPerItem,
        kind: SettingKind::Int { min: 1, max: 1000 },
        default: "50",
    },
    Entry {
        key: "history.max_mb",
        cat: Msg::CatUndo,
        label: Msg::LblHistoryMaxMb,
        desc: Msg::DescHistoryMaxMb,
        kind: SettingKind::Int { min: 1, max: 10000 },
        default: "200",
    },
    Entry {
        key: "editor.undo_giant_mb",
        cat: Msg::CatUndo,
        label: Msg::LblUndoGiantMb,
        desc: Msg::DescUndoGiantMb,
        kind: SettingKind::Int { min: 0, max: 4096 },
        default: "32",
    },
    // ── 메모리 회수(`memtrim.rs` · docs/26 §7-4).
    Entry {
        key: "mem.trim_on_release",
        cat: Msg::CatPerformance,
        label: Msg::LblMemTrimOnRelease,
        desc: Msg::DescMemTrimOnRelease,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "mem.release_results_on_disconnect",
        cat: Msg::CatPerformance,
        label: Msg::LblMemReleaseOnDisc,
        desc: Msg::DescMemReleaseOnDisc,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "mem.trim_secs",
        cat: Msg::CatPerformance,
        label: Msg::LblMemTrimSecs,
        desc: Msg::DescMemTrimSecs,
        kind: SettingKind::Int { min: 0, max: 86400 },
        default: "300",
    },
    // ★ 큰 선택 복사/잘라내기 확인(사용자 09-22 · docs/72 §2): 이보다 큰 선택은 3초 안에 다시 눌러야 복사/잘라내기(0 = 안 물음).
    Entry {
        key: "editor.copy_confirm_mb",
        cat: Msg::CatEditor,
        label: Msg::LblCopyConfirmMb,
        desc: Msg::DescCopyConfirmMb,
        kind: SettingKind::Int { min: 0, max: 4096 },
        default: "32",
    },
    // ★ 코드 완성(docs/47 §8-1 · docs/76 · 사용자 09-23): 트리거 · 일치 · 표시 · 삽입 — 값은 전부 여기(하드코딩 0).
    Entry {
        key: "intel.enabled",
        cat: Msg::CatIntel,
        label: Msg::LblIntelEnabled,
        desc: Msg::DescIntelEnabled,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.auto_activation",
        cat: Msg::CatIntel,
        label: Msg::LblIntelAutoActivation,
        desc: Msg::DescIntelAutoActivation,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.delay_ms",
        cat: Msg::CatIntel,
        label: Msg::LblIntelDelayMs,
        desc: Msg::DescIntelDelayMs,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "250",
    },
    // ★ DB 링크 너머 원격 메타 조회(사용자 11-19): **자리만** — 구현 보류 · 기본 미사용 · 구현 전에는 바꿀 수 없다(`PENDING_KEYS`).
    Entry {
        key: "intel.dblink_remote_meta",
        cat: Msg::CatIntel,
        label: Msg::LblIntelDblinkRemote,
        desc: Msg::DescIntelDblinkRemote,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "intel.trigger_chars",
        cat: Msg::CatIntel,
        label: Msg::LblIntelTriggerChars,
        desc: Msg::DescIntelTriggerChars,
        kind: SettingKind::Text,
        default: ".",
    },
    Entry {
        key: "intel.min_chars",
        cat: Msg::CatIntel,
        label: Msg::LblIntelMinChars,
        desc: Msg::DescIntelMinChars,
        kind: SettingKind::Int { min: 1, max: 5 },
        default: "2",
    },
    Entry {
        key: "intel.match",
        cat: Msg::CatIntel,
        label: Msg::LblIntelMatch,
        desc: Msg::DescIntelMatch,
        kind: SettingKind::Choice(INTEL_MATCH),
        default: "fuzzy",
    },
    Entry {
        key: "intel.recent_boost",
        cat: Msg::CatIntel,
        label: Msg::LblIntelRecentBoost,
        desc: Msg::DescIntelRecentBoost,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.max_items",
        cat: Msg::CatIntel,
        label: Msg::LblIntelMaxItems,
        desc: Msg::DescIntelMaxItems,
        // 09-24: 200 = **페이지**(사용자) — 끝까지 스크롤하면 이만큼씩 이어 붙는다(76 §13 · T-196) · 한 세트 상한은 `intel.max_total`.
        kind: SettingKind::Int { min: 50, max: 5000 },
        default: "200",
    },
    // 한 세트로 드는 후보 상한(HIDDEN · 그 위는 잘림 — "더 좁혀 주세요").
    Entry {
        key: "intel.max_total",
        cat: Msg::CatIntel,
        label: Msg::LblIntelMaxTotal,
        desc: Msg::DescIntelMaxTotal,
        kind: SettingKind::Int {
            min: 500,
            max: 20_000,
        },
        default: "5000",
    },
    Entry {
        key: "intel.popup_rows",
        cat: Msg::CatIntel,
        label: Msg::LblIntelPopupRows,
        desc: Msg::DescIntelPopupRows,
        kind: SettingKind::Int { min: 6, max: 30 },
        default: "10",
    },
    // ★ 09-23(사용자 "긴 이름 · 가로 스크롤"): 팝업 폭 상한 — 넘치는 이름은 가운데 …(앞뒤 보존) + Shift+휠 가로 스크롤 · 강조 행은 상태줄에 전체.
    Entry {
        key: "intel.popup_max_width",
        cat: Msg::CatIntel,
        label: Msg::LblIntelPopupMaxWidth,
        desc: Msg::DescIntelPopupMaxWidth,
        kind: SettingKind::Int {
            min: 240,
            max: 2000,
        },
        default: "560",
    },
    // ★ 09-24(사용자 "팝업 상태에서 키 입력이 관통 · 기본 = 바로 입력 · 옵션 = 두 번"): 고른 항목이 없을 때 Enter/Tab.
    // ★ 09-24(사용자 "같은 높이의 추가 설명란 · 배경 80% 투명 · 글씨 50%"): 상세 카드(컬럼·테이블·함수 …).
    Entry {
        key: "intel.detail_card",
        cat: Msg::CatIntel,
        label: Msg::LblIntelDetailCard,
        desc: Msg::DescIntelDetailCard,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.detail_bg_alpha",
        cat: Msg::CatIntel,
        label: Msg::LblIntelDetailBgAlpha,
        desc: Msg::DescIntelDetailBgAlpha,
        kind: SettingKind::Int { min: 0, max: 100 },
        // 09-24: 20 → 0(사용자 "투명도 0으로 완전하게" · 값 = **투명도 %** · 0 = 불투명).
        default: "0",
    },
    Entry {
        key: "intel.detail_text_alpha",
        cat: Msg::CatIntel,
        label: Msg::LblIntelDetailTextAlpha,
        desc: Msg::DescIntelDetailTextAlpha,
        kind: SettingKind::Int { min: 0, max: 100 },
        default: "0",
    },
    // ★ 09-24(사용자 "JOIN에서 alias 없이 완성 → 전 테이블 컬럼 · 기본 A.컬럼 · Alt = 컬럼만").
    Entry {
        key: "intel.qualify_columns",
        cat: Msg::CatIntel,
        label: Msg::LblIntelQualifyColumns,
        desc: Msg::DescIntelQualifyColumns,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 09-24(사용자 "FROM 자리에 뷰·함수 등 테이블 역할 대상 — 뷰는 테이블과 같은 레이어 · 함수·프로시저는 낮은 레이어").
    Entry {
        key: "intel.from_routines",
        cat: Msg::CatIntel,
        label: Msg::LblIntelFromRoutines,
        desc: Msg::DescIntelFromRoutines,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.icons",
        cat: Msg::CatIntel,
        label: Msg::LblIntelIcons,
        desc: Msg::DescIntelIcons,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ `*` 조각의 구분(사용자 09-24): 한 줄 `A, B, C`(기본) / 여러 줄 `A` ↵ `, B` ↵ `, C`(들여쓰기 없음) · 쉼표 뒤 Space(기본)/Tab.
    // ★ T-264(D-612 ④): 다른 계정이 읽은 카탈로그에서 현재 스키마 · PUBLIC 밖의 객체 = 이 계정으로는 미확인.
    Entry {
        key: "intel.unverified_objects",
        cat: Msg::CatIntel,
        label: nsql_i18n::area::SetIntelMsg::LblUnverified.msg(),
        desc: nsql_i18n::area::SetIntelMsg::DescUnverified.msg(),
        kind: SettingKind::Choice(INTEL_UNVERIFIED),
        default: "hide",
    },
    Entry {
        key: "intel.star_layout",
        cat: Msg::CatIntel,
        label: Msg::LblIntelStarLayout,
        desc: Msg::DescIntelStarLayout,
        kind: SettingKind::Choice(INTEL_STAR_LAYOUT),
        default: "inline",
    },
    Entry {
        key: "intel.star_comma_space",
        cat: Msg::CatIntel,
        label: Msg::LblIntelStarSpace,
        desc: Msg::DescIntelStarSpace,
        kind: SettingKind::Choice(INTEL_STAR_SPACE),
        // ★ 기본 = 편집기(활성 탭)의 들여쓰기 단위를 그대로(사용자 09-29).
        default: "editor",
    },
    // ★ 창 방식 문턱(09-24 §187): 이 크기(KB)를 넘는 문서는 완성 문맥을 캐럿 앞뒤 256 KB 창에서만 구하고 문서 낱말·아웃라인 캐시를 끈다.
    Entry {
        key: "intel.max_doc_kb",
        cat: Msg::CatIntel,
        label: Msg::LblIntelMaxDocKb,
        desc: Msg::DescIntelMaxDocKb,
        kind: SettingKind::Int {
            min: 64,
            max: 65_536,
        },
        default: "1024",
    },
    Entry {
        key: "intel.card_settle_ms",
        cat: Msg::CatIntel,
        label: Msg::LblIntelCardSettle,
        desc: Msg::DescIntelCardSettle,
        kind: SettingKind::Int { min: 0, max: 2000 },
        default: "150",
    },
    // ★ 메모리 모니터(docs/80 · 사용자 09-24): 상태줄 총량 · 메모리 맵 창(모델리스 · 최상위) · 창이 닫혀 있으면 비용 0.
    Entry {
        key: "mem.statusbar",
        cat: Msg::CatPerformance,
        label: Msg::LblMemStatusbar,
        desc: Msg::DescMemStatusbar,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "mem.refresh_ms",
        cat: Msg::CatPerformance,
        label: Msg::LblMemRefresh,
        desc: Msg::DescMemRefresh,
        kind: SettingKind::Int {
            min: 250,
            max: 10_000,
        },
        default: "1000",
    },
    // 상태줄 숫자의 조회 간격(HIDDEN) — 그릴 때만 OS 한 번.
    Entry {
        key: "mem.status_refresh_ms",
        cat: Msg::CatPerformance,
        label: Msg::LblMemStatusRefresh,
        desc: Msg::DescMemStatusRefresh,
        kind: SettingKind::Int {
            min: 1000,
            max: 60_000,
        },
        default: "5000",
    },
    // ★ T-310(10-08): 힙 통계(`HeapSummary`/`mallinfo2`/`mstats`)는 힙을 걷는다(10만 행 결과 = 10~20 ms) → 표본마다가 아니라 이 간격으로.
    Entry {
        key: "mem.heap_refresh_ms",
        cat: Msg::CatPerformance,
        label: Msg::LblMemHeapRefresh,
        desc: Msg::DescMemHeapRefresh,
        kind: SettingKind::Int {
            min: 1000,
            max: 60_000,
        },
        default: "5000",
    },
    Entry {
        key: "mem.always_on_top",
        cat: Msg::CatPerformance,
        label: Msg::LblMemOnTop,
        desc: Msg::DescMemOnTop,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ 메모리 창 "상세" 스위치(사용자 10-16 "종류가 너무 많고 복잡" → 기본 = 묶음마다 한 줄 · 켜면 분류·시스템 줄 전부) · HIDDEN.
    Entry {
        key: "mem.detail",
        cat: Msg::CatPerformance,
        label: Msg::LblMemDetail,
        desc: Msg::DescMemDetail,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "intel.key_passthrough",
        cat: Msg::CatIntel,
        label: Msg::LblIntelKeyPassthrough,
        desc: Msg::DescIntelKeyPassthrough,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.keywords",
        cat: Msg::CatIntel,
        label: Msg::LblIntelKeywords,
        desc: Msg::DescIntelKeywords,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.document_words",
        cat: Msg::CatIntel,
        label: Msg::LblIntelDocumentWords,
        desc: Msg::DescIntelDocumentWords,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.insert_case",
        cat: Msg::CatIntel,
        label: Msg::LblIntelInsertCase,
        desc: Msg::DescIntelInsertCase,
        kind: SettingKind::Choice(INTEL_CASE),
        default: "default",
    },
    Entry {
        key: "intel.show_types",
        cat: Msg::CatIntel,
        label: Msg::LblIntelShowTypes,
        desc: Msg::DescIntelShowTypes,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ T-178(사용자 09-23 인텔리센스 재검토): 내장 함수·시스템 패키지·사전 객체(정적 표 nsql-script builtins) · 삽입 옵션 · 시그니처 도움 · 예산.
    Entry {
        key: "intel.functions",
        cat: Msg::CatIntel,
        label: Msg::LblIntelFunctions,
        desc: Msg::DescIntelFunctions,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 자료형 자리의 내장 자료형(사용자 10-09 "기본 변수형 자동완성") — 사용자 정의 타입은 메타(늘).
    Entry {
        key: "intel.types",
        cat: Msg::CatIntel,
        label: Msg::LblIntelTypes,
        desc: Msg::DescIntelTypes,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 09-23(사용자 "기본 스키마는 접속 시 바로 메모리에 · 특정 `스키마.` 입력 시 그 시점에 캐싱"): 접속 직후 현재 스키마의
    //   테이블·뷰·시노님 + 권한 반영 사전 뷰를 메타 세션으로 한 번 읽는다(26 §8 · 39 §3). 끄면 처음 완성을 요청할 때 읽는다.
    Entry {
        key: "intel.preload",
        cat: Msg::CatIntel,
        label: Msg::LblIntelPreload,
        desc: Msg::DescIntelPreload,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.insert_parens",
        cat: Msg::CatIntel,
        label: Msg::LblIntelInsertParens,
        desc: Msg::DescIntelInsertParens,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.insert_alias",
        cat: Msg::CatIntel,
        label: Msg::LblIntelInsertAlias,
        desc: Msg::DescIntelInsertAlias,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "intel.alias_style",
        cat: Msg::CatIntel,
        label: Msg::LblIntelAliasStyle,
        desc: Msg::DescIntelAliasStyle,
        kind: SettingKind::Choice(INTEL_ALIAS_STYLE),
        default: "abbr",
    },
    // ★ 별칭 대문자 여부(사용자 10-15 "alias 대문자 사용 여부 · 기본은 사용") — 완성 · Generate SQL 공통.
    Entry {
        key: "intel.alias_upper",
        cat: Msg::CatIntel,
        label: Msg::LblIntelAliasUpper,
        desc: Msg::DescIntelAliasUpper,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.insert_space",
        cat: Msg::CatIntel,
        label: Msg::LblIntelInsertSpace,
        desc: Msg::DescIntelInsertSpace,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "intel.insert_columns",
        cat: Msg::CatIntel,
        label: Msg::LblIntelInsertColumns,
        desc: Msg::DescIntelInsertColumns,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.join_fk",
        cat: Msg::CatIntel,
        label: Msg::LblIntelJoinFk,
        desc: Msg::DescIntelJoinFk,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.signature_help",
        cat: Msg::CatIntel,
        label: Msg::LblIntelSignatureHelp,
        desc: Msg::DescIntelSignatureHelp,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.signature_card",
        cat: Msg::CatIntel,
        label: Msg::LblIntelSignatureCard,
        desc: Msg::DescIntelSignatureCard,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "intel.budget_ms",
        cat: Msg::CatIntel,
        label: Msg::LblIntelBudgetMs,
        desc: Msg::DescIntelBudgetMs,
        kind: SettingKind::Int { min: 5, max: 500 },
        default: "30",
    },
    // ★ 아웃라인(docs/76 §20 · T-422 · D-357 · 사용자 10-24 "너무 많이 보임"): 문장 행 토글 4(기본 끔 · 패널 토글과 같은 값) ·
    //   선언 변수 · 기본 펼침 깊이 · 커서 추종.
    Entry {
        key: "outline.show_select",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineShowSelect,
        desc: Msg::DescOutlineShowSelect,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "outline.show_dml",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineShowDml,
        desc: Msg::DescOutlineShowDml,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "outline.show_ddl",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineShowDdl,
        desc: Msg::DescOutlineShowDdl,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "outline.show_other",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineShowOther,
        desc: Msg::DescOutlineShowOther,
        kind: SettingKind::Bool,
        default: "off",
    },
    Entry {
        key: "outline.show_declared",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineShowDeclared,
        desc: Msg::DescOutlineShowDeclared,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "outline.expand_depth",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineExpandDepth,
        desc: Msg::DescOutlineExpandDepth,
        kind: SettingKind::Int { min: 0, max: 8 },
        default: "1",
    },
    Entry {
        key: "outline.follow_caret",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineFollowCaret,
        desc: Msg::DescOutlineFollowCaret,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "outline.grid_columns",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineGridColumns,
        desc: Msg::DescOutlineGridColumns,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "outline.sort",
        cat: Msg::CatOutline,
        label: Msg::LblOutlineSort,
        desc: Msg::DescOutlineSort,
        kind: SettingKind::Choice(OUTLINE_SORT_OPTS),
        default: "position",
    },
    // ★ 북마크(docs/69 §9 · 독립 그룹 `Bookmarks` · 1차 = 동작·저장/표시/위치 추적 핵심 키 · 나머지는 B4b~).
    Entry {
        key: "bookmark.enabled",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmEnabled,
        desc: Msg::DescBmEnabled,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 사용 중인 니모닉을 고르면 바로 가져오고 [복원하기] 안내(사용자 10-22 · 69 §C-10) — 끄면 조용히 가져온다.
    Entry {
        key: "bookmark.mnemonic_notice",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmMnemonicNotice,
        desc: Msg::DescBmMnemonicNotice,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.persist",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmPersist,
        desc: Msg::DescBmPersist,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.stale_days",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmStaleDays,
        desc: Msg::DescBmStaleDays,
        kind: SettingKind::Int { min: 0, max: 3650 },
        default: "30",
    },
    // ★ T-167 B6·B5(10-31 · 69 §9): 파일 이동 제안 띠(D-163) · 객체 DDL 탭 저장 시 복사본(D-167).
    Entry {
        key: "bookmark.move_suggest",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmMoveSuggest,
        desc: Msg::DescBmMoveSuggest,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.save_copy_on_save",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmSaveCopy,
        desc: Msg::DescBmSaveCopy,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ B4d(10-31 · 69 §9-5): 되돌리기 토스트 초(0 = 없음) · 문서 전체 지우기 2단 확인 · 그룹 수 상한(HIDDEN · 39 부하원 상한 규칙).
    Entry {
        key: "bookmark.undo_secs",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmUndoSecs,
        desc: Msg::DescBmUndoSecs,
        kind: SettingKind::Int { min: 0, max: 60 },
        default: "5",
    },
    Entry {
        key: "bookmark.confirm_clear",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmConfirmClear,
        desc: Msg::DescBmConfirmClear,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.max_groups",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmMaxGroups,
        desc: Msg::DescBmMaxGroups,
        kind: SettingKind::Int { min: 0, max: 500 },
        default: "50",
    },
    Entry {
        key: "bookmark.max_per_doc",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmMaxPerDoc,
        desc: Msg::DescBmMaxPerDoc,
        kind: SettingKind::Int {
            min: 0,
            max: 100_000,
        },
        default: "500",
    },
    Entry {
        key: "bookmark.max_total",
        cat: Msg::CatBookmarkGeneral,
        label: Msg::LblBmMaxTotal,
        desc: Msg::DescBmMaxTotal,
        kind: SettingKind::Int {
            min: 0,
            max: 1_000_000,
        },
        default: "5000",
    },
    Entry {
        key: "bookmark.gutter",
        cat: Msg::CatBookmarkDisplay,
        label: Msg::LblBmGutter,
        desc: Msg::DescBmGutter,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.minimap",
        cat: Msg::CatBookmarkDisplay,
        label: Msg::LblBmMinimap,
        desc: Msg::DescBmMinimap,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.inline_label",
        cat: Msg::CatBookmarkDisplay,
        label: Msg::LblBmInline,
        desc: Msg::DescBmInline,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.inline_label_chars",
        cat: Msg::CatBookmarkDisplay,
        label: Msg::LblBmInlineChars,
        desc: Msg::DescBmInlineChars,
        kind: SettingKind::Int { min: 8, max: 200 },
        default: "40",
    },
    // ★ Ctrl을 누른 동안 줄 끝 라벨(docs/111 · T-337 · D-281 · 사용자 10-13): 상시(`inline_label`)가 꺼져 있어도 · 범위 = `editor.inline_ctrl_scope` ·
    //   향상 모드 = FORCED off.
    Entry {
        key: "ctrl.bookmark_label",
        cat: Msg::CatCtrl,
        label: Msg::LblBmInlineCtrl,
        desc: Msg::DescBmInlineCtrl,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ★ 북마크 Ctrl 범위는 **따로**(사용자 10-13 · D-282 뒤집음) · 기본 = 보이는 영역 · 현재 문장은 딸린 주석 줄까지(111 §3-1).
    Entry {
        key: "ctrl.bookmark_scope",
        cat: Msg::CatCtrl,
        label: Msg::LblBmInlineCtrlScope,
        desc: Msg::DescBmInlineCtrlScope,
        kind: SettingKind::Choice(INLINE_SCOPE_OPTS),
        default: "visible",
    },
    Entry {
        key: "bookmark.statusbar",
        cat: Msg::CatBookmarkDisplay,
        label: Msg::LblBmStatusbar,
        desc: Msg::DescBmStatusbar,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.anchor_context",
        cat: Msg::CatBookmarkAnchor,
        label: Msg::LblBmAnchorContext,
        desc: Msg::DescBmAnchorContext,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.anchor_chars",
        cat: Msg::CatBookmarkAnchor,
        label: Msg::LblBmAnchorChars,
        desc: Msg::DescBmAnchorChars,
        kind: SettingKind::Int { min: 8, max: 4000 },
        default: "200",
    },
    Entry {
        key: "bookmark.anchor_trim",
        cat: Msg::CatBookmarkAnchor,
        label: Msg::LblBmAnchorTrim,
        desc: Msg::DescBmAnchorTrim,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.search_lines",
        cat: Msg::CatBookmarkAnchor,
        label: Msg::LblBmSearchLines,
        desc: Msg::DescBmSearchLines,
        kind: SettingKind::Int {
            min: 0,
            max: 100_000,
        },
        default: "400",
    },
    Entry {
        key: "bookmark.similarity",
        cat: Msg::CatBookmarkAnchor,
        label: Msg::LblBmSimilarity,
        desc: Msg::DescBmSimilarity,
        kind: SettingKind::Text,
        default: "0.6",
    },
    Entry {
        key: "bookmark.relocate_unique",
        cat: Msg::CatBookmarkAnchor,
        label: Msg::LblBmRelocateUnique,
        desc: Msg::DescBmRelocateUnique,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "bookmark.relocate_max_lines",
        cat: Msg::CatBookmarkAnchor,
        label: Msg::LblBmRelocateMaxLines,
        desc: Msg::DescBmRelocateMaxLines,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000_000,
        },
        default: "200000",
    },
    Entry {
        key: "key.bookmark.toggle",
        cat: Msg::CatKeys,
        label: Msg::MnBmToggle,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.next",
        cat: Msg::CatKeys,
        label: Msg::MnBmNext,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.prev",
        cat: Msg::CatKeys,
        label: Msg::MnBmPrev,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.clear_doc",
        cat: Msg::CatKeys,
        label: Msg::MnBmClearDoc,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.select_all",
        cat: Msg::CatKeys,
        label: Msg::MnBmSelectAll,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.label",
        cat: Msg::CatKeys,
        label: Msg::MnBmLabel,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.view.bookmarks",
        cat: Msg::CatKeys,
        label: Msg::MnBookmarksPanel,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_0",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_1",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_2",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_3",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_4",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_5",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_6",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_7",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_8",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.set_9",
        cat: Msg::CatKeys,
        label: Msg::MnBmSetMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_0",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_1",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_2",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_3",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_4",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_5",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_6",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_7",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_8",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "key.bookmark.goto_9",
        cat: Msg::CatKeys,
        label: Msg::MnBmGotoMnemonic,
        desc: Msg::DescKey,
        kind: SettingKind::Text,
        default: "",
    },
    Entry {
        key: "editor.undo_max",
        cat: Msg::CatUndo,
        label: Msg::LblUndoMax,
        desc: Msg::DescUndoMax,
        kind: SettingKind::Int {
            min: 10,
            max: 100_000,
        },
        default: "1000",
    },
    Entry {
        key: "ui.glyph_cache",
        cat: Msg::CatAppearance,
        label: Msg::LblGlyphCache,
        desc: Msg::DescGlyphCache,
        kind: SettingKind::Int {
            min: 256,
            max: 1_000_000,
        },
        default: "8192",
    },
    Entry {
        key: "file.icon_cache",
        cat: Msg::CatFiles,
        label: Msg::LblIconCache,
        desc: Msg::DescIconCache,
        kind: SettingKind::Int {
            min: 16,
            max: 100_000,
        },
        default: "512",
    },
    Entry {
        key: "editor.max_occurrences",
        cat: Msg::CatEditor,
        label: Msg::LblMaxOccurrences,
        desc: Msg::DescMaxOccurrences,
        kind: SettingKind::Int {
            min: 100,
            max: 10_000_000,
        },
        default: "10000",
    },
    Entry {
        key: "ui.max_fps",
        cat: Msg::CatAppearance,
        label: Msg::LblMaxFps,
        desc: Msg::DescMaxFps,
        kind: SettingKind::Int { min: 5, max: 240 },
        default: "60",
    },
    Entry {
        key: "ui.animations",
        cat: Msg::CatAppearance,
        label: Msg::LblAnimations,
        desc: Msg::DescAnimations,
        kind: SettingKind::Choice(ANIM_OPTS),
        default: "auto",
    },
    Entry {
        key: "editor.caret_blink",
        cat: Msg::CatEditor,
        label: Msg::LblCaretBlink,
        desc: Msg::DescCaretBlink,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "file.os_icons",
        cat: Msg::CatFiles,
        label: Msg::LblOsIcons,
        desc: Msg::DescOsIcons,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "file.probe_chevrons",
        cat: Msg::CatFiles,
        label: Msg::LblProbeChevrons,
        desc: Msg::DescProbeChevrons,
        kind: SettingKind::Bool,
        default: "on",
    },
    Entry {
        key: "probe.icmp",
        cat: Msg::CatServerStatus,
        label: Msg::LblProbeIcmp,
        desc: Msg::DescProbeIcmp,
        kind: SettingKind::Bool,
        default: "on",
    },
    // ── T-48a/T-48d 페치 모델(docs/43 §3·§5 · 09-17): 왕복당 행수 · 추가 페치 방식 · 커서 유휴 상한 · 셸 상한/자동 이어 보기.
    Entry {
        key: "db.fetch_size",
        cat: Msg::CatFetch,
        label: Msg::LblFetchSize,
        desc: Msg::DescFetchSize,
        kind: SettingKind::Int {
            min: 1,
            max: 100_000,
        },
        default: "200",
    },
    Entry {
        key: "db.fetch_all_size",
        cat: Msg::CatFetch,
        label: Msg::LblFetchAllSize,
        desc: Msg::DescFetchAllSize,
        kind: SettingKind::Int {
            min: 100,
            max: 100_000,
        },
        default: "5000",
    },
    Entry {
        key: "grid.fetch_mode",
        cat: Msg::CatFetch,
        label: Msg::LblFetchMode,
        desc: Msg::DescFetchMode,
        kind: SettingKind::Choice(FETCH_MODE_OPTS),
        default: "cursor",
    },
    // ★ 그리드 복사 때 null 셀(사용자 11-19 "NULL을 공백으로 복사 · 기본 = 공백 · 보이는 대로 · NULL 세 가지") — 화면 표시
    //   (`grid.null_text`)와 따로 고른다(09-17 "한 설정 공통"에서 복사만 분리).
    Entry {
        key: "grid.copy_null",
        cat: Msg::CatGrid,
        label: Msg::LblGridCopyNull,
        desc: Msg::DescGridCopyNull,
        kind: SettingKind::Choice(COPY_NULL_OPTS),
        default: "blank",
    },
    // T-255(09-29): 결과 탭 "Copy SQL"을 기본 포맷터로 정돈해 복사.
    Entry {
        key: "grid.copy_sql_format",
        cat: Msg::CatGrid,
        label: Msg::LblGridCopySqlFormat,
        desc: Msg::DescGridCopySqlFormat,
        kind: SettingKind::Bool,
        default: "off",
    },
    // T-249 / T-90b: 문장 타임아웃(D-61 기본 0 = 없음 · DBeaver 동일).
    Entry {
        key: "db.statement_timeout",
        cat: Msg::CatSession,
        label: Msg::LblStmtTimeout,
        desc: Msg::DescStmtTimeout,
        kind: SettingKind::Int {
            min: 0,
            max: 86_400,
        },
        default: "0",
    },
    Entry {
        key: "db.cursor_idle_secs",
        cat: Msg::CatSession,
        label: Msg::LblCursorIdle,
        desc: Msg::DescCursorIdle,
        kind: SettingKind::Int {
            min: 0,
            max: 86_400,
        },
        default: "0",
    },
    Entry {
        key: "cli.max_rows",
        cat: Msg::CatCli,
        label: Msg::LblCliMaxRows,
        desc: Msg::DescCliMaxRows,
        kind: SettingKind::Int {
            min: 0,
            max: 10_000_000,
        },
        default: "200",
    },
    Entry {
        key: "cli.auto_more",
        cat: Msg::CatCli,
        label: Msg::LblCliAutoMore,
        desc: Msg::DescCliAutoMore,
        kind: SettingKind::Bool,
        default: "off",
    },
    // ★ T-453(10-29): `nsql shell` 줄 편집기 기록 상한(0 = 기록 안 함 · 파일 = 설정 폴더 `shell_history`).
    Entry {
        key: "cli.history_max",
        cat: Msg::CatCli,
        label: Msg::LblCliHistoryMax,
        desc: Msg::DescCliHistoryMax,
        kind: SettingKind::Int {
            min: 0,
            max: 100_000,
        },
        default: "500",
    },
];

/// 키로 항목 찾기.
#[must_use]
pub fn entry(key: &str) -> Option<&'static Entry> {
    registry_pos(key)
        .map(|i| &REGISTRY[i])
        .or_else(|| dynamic_entries().into_iter().find(|e| e.key == key))
}

/// ★ 레지스트리 색인(키 → 등재 순번 · 11-13 "설정 창 첫 로딩"): [`entry`]·[`default_of`]·[`display_order`]가 키마다 표를 처음부터
/// 훑어 목록 한 번(`Settings::list`)이 항목 수의 제곱이었다 — 첫 조회 때 한 번 만들고 끝까지 쓴다(같은 키가 둘이면 앞의 것).
fn registry_pos(key: &str) -> Option<usize> {
    static INDEX: std::sync::OnceLock<std::collections::HashMap<&'static str, usize>> =
        std::sync::OnceLock::new();
    INDEX
        .get_or_init(|| {
            let mut m = std::collections::HashMap::with_capacity(REGISTRY.len());
            for (i, e) in REGISTRY.iter().enumerate() {
                m.entry(e.key).or_insert(i);
            }
            m
        })
        .get(key)
        .copied()
}

/// ★ 동적 항목(사용자 10-07 "모든 확장 = 설정에 사용 여부"): 컴파일 때 모르는 키(설치된 확장마다 `ext.<id>.use`)를 런타임에 등재한다.
/// 한 번 등재한 항목은 프로세스가 끝날 때까지 산다(같은 키 재등재 = 교체 · 누수 상한 = 서로 다른 키 수).
static DYNAMIC: std::sync::Mutex<Vec<&'static Entry>> = std::sync::Mutex::new(Vec::new());

/// 동적 항목 등재(같은 키는 교체). `Entry.key`는 [`ext_use_key`]처럼 interned `&'static str`이어야 한다.
pub fn register_dynamic(entries: Vec<Entry>) {
    let mut v = DYNAMIC
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for e in entries {
        if let Some(slot) = v.iter_mut().find(|x| x.key == e.key) {
            *slot = Box::leak(Box::new(e));
        } else {
            v.push(Box::leak(Box::new(e)));
        }
    }
}

/// 지금 등재된 동적 항목 전부(등재 순).
#[must_use]
pub fn dynamic_entries() -> Vec<&'static Entry> {
    DYNAMIC
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// 확장 id → 공통 설정 키 `ext.<id>.use`(`-` → `_` · interned · 같은 id = 같은 포인터).
#[must_use]
pub fn ext_use_key(id: &str) -> &'static str {
    intern_key(&format!("ext.{}.use", id.replace('-', "_")))
}

/// ★ T-39b 프로젝트 스코프(10-30 · docs/67 §8-2 · D-407): 프로젝트 파일의 `settings` 절이 덮어쓸 수 있는 키인가 — 프로젝트 파일은 VCS로
/// 남에게서 받는 파일이라 **동작·경로·네트워크·비밀·창/테마**는 전역 전용(무시 + 로그). 허용 = 편집기 모양·들여쓰기 규칙(`editor.*` 중
/// 글꼴·미니맵 폭 같은 화면 취향 제외) · 포맷터 `format.*` · 스크립트 치환 `script.define*` · 완성 `intel.*` 일부 · 그리드 NULL 글자.
#[must_use]
pub fn project_allowed(key: &str) -> bool {
    const DENY_EDITOR: &[&str] = &[
        "editor.font_face",
        "editor.font_size",
        "editor.minimap_width",
        "editor.minimap_box_color",
        "editor.minimap_min_cols",
    ];
    const ALLOW_EXACT: &[&str] = &["grid.null_text", "intel.insert_case", "intel.insert_alias"];
    // ★ D-431: `format.preset`은 "고르면 다른 키를 복사하는" 동작 키라 프로젝트 겹침 값으로 두지 않는다(전역에서만).
    if DENY_EDITOR.contains(&key) || key == "format.preset" {
        return false;
    }
    key.starts_with("editor.")
        || key.starts_with("format.")
        || key.starts_with("script.define")
        || ALLOW_EXACT.contains(&key)
}

#[cfg(test)]
mod value_alias_tests {
    #![allow(clippy::unwrap_used)]
    use super::{entry, normalize_entry, Dep, DEPENDS};

    /// T-593: `editor.highlight_selection` 이 Bool → 선택형이 된 뒤에도 옛 파일의 on/off(true/false)가 읽힌다 · 새 값 셋 ·
    /// 모르는 값은 거절 · 종속 항목은 off 일 때만 잠긴다.
    #[test]
    fn highlight_selection_reads_old_bool_values() {
        let e = entry("editor.highlight_selection").unwrap();
        for (old, new) in [
            ("on", "multiline"),
            ("TRUE", "multiline"),
            ("off", "off"),
            ("false", "off"),
        ] {
            assert_eq!(normalize_entry(e, old).as_deref(), Some(new), "{old}");
        }
        for v in ["off", "line", "multiline"] {
            assert_eq!(normalize_entry(e, v).as_deref(), Some(v));
        }
        assert_eq!(normalize_entry(e, "maybe"), None);
        assert_eq!(e.default, "multiline");
        let deps: Vec<Dep> = DEPENDS
            .iter()
            .filter(|(_, parent, _)| *parent == "editor.highlight_selection")
            .map(|(_, _, d)| *d)
            .collect();
        assert!(deps.len() >= 6);
        assert!(deps
            .iter()
            .all(|d| d.satisfied("line") && d.satisfied("multiline") && !d.satisfied("off")));
        let m = entry("editor.occurrence_max_chars").unwrap();
        assert_eq!(normalize_entry(m, "500").as_deref(), Some("500"));
        assert_eq!(normalize_entry(m, "5001"), None);
    }
}

#[cfg(test)]
mod format_preset_tests {
    use super::*;

    /// ★ D-431: 내장 프리셋 3 · 차이 키는 전부 레지스트리에 있고 값은 그 종류에 맞음 · `default` = 전부 기본값 · pairs = 스타일 키 전부 ·
    /// 일치 판정(프리셋 값 그대로 = 이름 · 한 키만 달라도 custom · 빈 설정 = default) · 모르는 이름 = None · 스타일 키 거름.
    #[test]
    fn presets_valid_and_match() {
        let style: Vec<&str> = REGISTRY
            .iter()
            .filter(|e| is_format_style_key(e.key))
            .map(|e| e.key)
            .collect();
        assert!(style.len() >= 30, "{}", style.len());
        assert!(!style.contains(&"format.default") && !style.contains(&"format.preset"));
        for (name, diffs) in FORMAT_PRESETS {
            for (k, v) in *diffs {
                let e = REGISTRY
                    .iter()
                    .find(|e| e.key == *k)
                    .unwrap_or_else(|| panic!("{name}: {k} not in REGISTRY"));
                match e.kind {
                    SettingKind::Bool => assert!(matches!(*v, "on" | "off"), "{name} {k}={v}"),
                    SettingKind::Choice(list) => {
                        assert!(list.iter().any(|(o, _)| o == v), "{name} {k}={v}")
                    }
                    _ => {}
                }
                assert_ne!(*v, e.default, "{name} {k}: 차이 목록에 기본값과 같은 값");
            }
            let pairs = format_preset_pairs(name).expect("pairs");
            assert_eq!(pairs.len(), style.len(), "{name}");
            // 프리셋 값 그대로면 그 이름.
            let m =
                format_preset_match(&|k| pairs.iter().find(|(kk, _)| *kk == k).map(|(_, v)| *v));
            assert_eq!(m, *name);
        }
        assert_eq!(
            format_preset_match(&|_| None),
            "default",
            "빈 설정 = 기본값"
        );
        let river = format_preset_pairs("River").expect("대소문자 무시");
        assert!(river
            .iter()
            .any(|(k, v)| *k == "format.indent_style" && *v == "river"));
        let m = format_preset_match(&|k| {
            if k == "format.indent_style" {
                Some("river")
            } else {
                None
            }
        });
        assert_eq!(m, "custom", "comma는 기본 trailing이라 river와 다름");
        assert!(format_preset_pairs("nope").is_none());
    }
}

#[cfg(test)]
mod project_scope_tests {
    use super::project_allowed;

    /// 허용 = editor(취향 제외) · format · script.define* · 명시 목록 · 거부 = 드라이버·세션·perf·ui·ssh·확장·라이선스.
    #[test]
    fn project_scope_allow_and_deny() {
        for k in [
            "editor.tab_size",
            "editor.indent_spaces",
            "editor.detect_indent",
            "format.keyword_case",
            "script.define",
            "script.define_in_strings",
            "grid.null_text",
            "intel.insert_case",
        ] {
            assert!(project_allowed(k), "{k}");
        }
        for k in [
            "editor.font_face",
            "editor.font_size",
            "editor.minimap_width",
            "oracle.driver",
            "driver.auto_install",
            "session.autocommit",
            "perf.mode",
            "ui.theme",
            "ssh.command",
            "statusbar.git",
            "meta.cache_mb",
        ] {
            assert!(!project_allowed(k), "{k}");
        }
    }
}

/// ★ 임의 키 interning(146차 10-27 · 확장 메타 `settings`의 키): 같은 글 = 같은 `&'static` 포인터 · 누수 상한 = 서로 다른 키 수.
#[must_use]
pub fn intern_key(key: &str) -> &'static str {
    static KEYS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut v = KEYS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(k) = v.iter().find(|k| **k == key) {
        return k;
    }
    let k: &'static str = Box::leak(key.to_string().into_boxed_str());
    v.push(k);
    k
}

/// 정적 레지스트리 + 동적 항목 전부(확장 게스트에 넘길 접두 키 조회 · 146차).
#[must_use]
pub fn entries_all() -> Vec<&'static Entry> {
    REGISTRY.iter().chain(dynamic_entries()).collect()
}

/// 동적 확장 분류(확장 이름 분류 · [`Msg::Dyn`]) ↔ 확장 id — [`EXTENSION_CATEGORIES`]와 합쳐 [`extension_categories`]로 본다.
static DYN_EXT_CATS: std::sync::Mutex<Vec<(Msg, &'static str)>> = std::sync::Mutex::new(Vec::new());

/// 동적 확장 분류 등재(같은 id = 분류 교체).
pub fn register_extension_category(cat: Msg, id: &str) {
    let mut v = DYN_EXT_CATS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(slot) = v.iter_mut().find(|(_, i)| *i == id) {
        slot.0 = cat;
    } else {
        v.push((cat, Box::leak(id.to_string().into_boxed_str())));
    }
}

/// 확장이 소유한 분류 전부 = 정적([`EXTENSION_CATEGORIES`]) + 동적.
#[must_use]
pub fn extension_categories() -> Vec<(Msg, &'static str)> {
    let mut out: Vec<(Msg, &'static str)> = EXTENSION_CATEGORIES.to_vec();
    out.extend(
        DYN_EXT_CATS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .copied(),
    );
    out
}

/// ★ 설정 트리(DBeaver Preferences 차용 · 사용자 09-15) — 그룹 → 카테고리 순서. 설정 화면(T-39) 사이드바·`config list` 머리글의 단일 원천.
/// DBeaver: General / User Interface(Appearance·Navigator·Keys) / Editors(SQL Editor) / Connections / Data Editor(Result Sets).
pub const CATEGORY_TREE: &[(Msg, &[Msg])] = &[
    (
        Msg::GrpGeneral,
        &[
            Msg::CatLog,
            Msg::CatSession,
            // 실행 카드(알림) — 78 §3-4 쪼갬(T-250 · 09-29).
            Msg::CatRunCards,
            // 숨겨진 메시지(사용자 10-21).
            Msg::CatHiddenMessages,
            // Output 탭(09-30).
            Msg::CatOutput,
            Msg::CatPerformance,
        ],
    ),
    (
        Msg::GrpUserInterface,
        &[
            Msg::CatAppearance,
            Msg::CatInput,
            // 고속 스크롤(8영역 공통 · 결과 셋에서 분리 · 사용자 10-06).
            Msg::CatScroll,
            Msg::CatKeys,
            Msg::CatWindow,
            Msg::CatExplorer,
            // 객체 백업(10-15 · 114 §7-2 · 사용자 "별도 그룹").
            Msg::CatObjectBackup,
        ],
    ),
    (
        Msg::GrpEditors,
        &[
            Msg::CatEditor,
            // 탭 동작(사용자 10-07 "탭 동작 관련 설정을 모아") — 줄·툴팁·닫기 버튼·미저장 표시·줄 색·닫기 확인·닫힘 뒤 포커스.
            Msg::CatTabs,
            // 되돌리기(78 · T-250): 예산·묶음·기록 파일 — 종전 Performance/Editor에 흩어져 있던 `editor.undo_*`.
            Msg::CatUndo,
            Msg::CatIntel,
            // 아웃라인(T-422 · 10-24): 문장 토글 · 선언 변수 · 펼침 깊이 · 커서 추종.
            Msg::CatOutline,
            Msg::CatFiles,
            // 큰 파일 처리(docs/59 · 사용자 09-28 "별도 설정 그룹으로") — 단계 L1/L2 · 열기 선택 · 부분 보기 · 비동기 적재.
            Msg::CatLargeFiles,
            // 78 §3-3(T-250 · D-488 · 사용자 11-21): '파일'에 섞여 있던 외부 변경 8 · 파일 검색 7을 따로.
            Msg::CatExternalChanges,
            Msg::CatFindInFiles,
            Msg::CatFormat,
            Msg::CatObjLink,
            // Ctrl 키(10-20 · D-313): Ctrl+클릭·우클릭·Shift+클릭 동작 + Ctrl 홀드 줄 끝 라벨·설명.
            Msg::CatCtrl,
            Msg::CatProject,
        ],
    ),
    // 접속 · 서버 상태(probe/net) · 트랜잭션 보호(tx) · 스크립트·변수(vars/script) · CLI — 78 §3-4(T-250 · 09-29).
    (
        Msg::GrpConnections,
        &[
            Msg::CatConnection,
            Msg::CatServerStatus,
            Msg::CatTxSafety,
            Msg::CatScriptVars,
            Msg::CatCli,
        ],
    ),
    // ★ 결과 조회(`CatFetch` · 10-09 신설)는 트리에 빠져 있어 설정 창 트리로는 닿지 않고 CLI 목록에서는 그룹 없이 맨 끝에 나왔다
    //   (T-186 · 12-29) → 결과 그리드 그룹 끝에. 시험 `every_category_is_in_the_tree`가 다시 빠지는 것을 막는다.
    (
        Msg::GrpDataEditor,
        &[Msg::CatGrid, Msg::CatGridFilter, Msg::CatFetch],
    ),
    // ★ AI 어시스턴트(docs/110 · 사용자 11-12 "트리 어디에 모여 있나" → 트리에 없었다 · 검색으로만 닿던 것).
    (Msg::GrpAi, &[Msg::CatAi]),
    // DBMS별 종속 설정(사용자 09-21): 클라이언트 자동 탐지/직접 지정 + 읽기 전용 파생 정보 · 그 DBMS에만 뜻이 있는 키.
    (
        Msg::GrpDbms,
        &[
            // ★ D-350(사용자 10-23 "DBMS 메인 하위에 Driver 관련 설정"): 드라이버 공통(자동 설치 · 저장소 · 폴더 · 색인 · 설치본 · 관리자).
            Msg::CatDbmsDrivers,
            Msg::CatDbmsOracle,
            Msg::CatDbmsMssql,
            Msg::CatDbmsPostgres,
            Msg::CatDbmsMysql,
            Msg::CatDbmsSqlite,
        ],
    ),
    // 확장(사용자 09-17 "Extensions 설정은 별도 그룹 밑에"): 관리자 + 확장별 분류(확장 하나 = 분류 하나).
    (
        Msg::GrpBookmarks,
        &[
            Msg::CatBookmarkGeneral,
            Msg::CatBookmarkDisplay,
            Msg::CatBookmarkAnchor,
        ],
    ),
    (
        Msg::GrpExtensions,
        &[
            Msg::CatExtManager,
            Msg::CatExtRainbowPairs,
            Msg::CatExtSqlFormatter,
        ],
    ),
    // ★ 고급(사용자 10-07): 기억된 상태(앱이 스스로 적는 값 · 고급 켜면 보임) · 내부(설정 창에 **절대 안 보임** · `config list all`만).
    (Msg::GrpAdvanced, &[Msg::CatRemembered, Msg::CatInternal]),
];

/// ★ 설정 창에 **보이지 않는** 분류(사용자 10-07 `license.gates`) — 고급 스위치와 무관하게 트리·검색에서 뺀다. CLI `config list all`에는 나온다.
pub const INTERNAL_CATEGORIES: &[Msg] = &[Msg::CatInternal];

/// 내부 분류의 키인가([`INTERNAL_CATEGORIES`]).
#[must_use]
pub fn is_internal(key: &str) -> bool {
    entry(key).is_some_and(|e| INTERNAL_CATEGORIES.contains(&e.cat))
}

/// ★ OS별 기본값(사용자 09-17 "OS별 차이를 잘 분석해 기능·UI/UX를 관리"): (키, macOS, Linux). Windows = 레지스트리 `default`.
/// 텍스트 래스터 5키는 Windows GDI ClearType을 흉내내려 넣은 것(42~44차)이라 macOS에서는 **전부 끈다** — Apple 텍스트는
/// 힌팅·줄기 스냅 없이 부드러운 AA(1x 모니터에서 특히 차이 · 사용자 09-17 "왼쪽/오른쪽 모니터 차이").
/// ★ Linux도 macOS 값(사용자 10-20 "윈도우/맥에 비해 폰트가 너무 깨져 보여" → "변경"): 종전 "FreeType 관례라 Windows 값"은 틀린 가정 —
///   이 앱은 Linux에서 FreeType이 아니라 내장 ab_glyph 흑백 AA라, GDI 흉내 보정이 그대로 얹혀 힌트 근사(줄기 모으기 + x-높이 크기 보정)가
///   m·o·0을 뭉개고, 정수 스냅이 자간을 들쭉날쭉하게, 획 보강이 한글 획을 번지게 했다(격리 홈 비교 캡처 · 125차 Linux).
pub const OS_DEFAULTS: &[(&str, &str, &str)] = &[
    ("ui.text_hint", "off", "off"),
    ("ui.text_snap", "off", "off"),
    ("ui.text_weight", "0", "0"),
    ("ui.text_contrast", "100", "100"),
    // macOS = CoreText 글리프(T-100 · 파인더와 같은 픽셀) · Linux = 내장 래스터.
    ("ui.text_gdi", "on", "off"),
];

/// 이 OS의 기본값 — [`OS_DEFAULTS`]에 있으면 그것 · 아니면 레지스트리 `default`.
#[must_use]
pub fn default_of(key: &str) -> Option<&'static str> {
    let e = entry(key)?;
    let os = OS_DEFAULTS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, mac, linux)| {
            if cfg!(target_os = "macos") {
                *mac
            } else if cfg!(target_os = "windows") {
                e.default
            } else {
                *linux
            }
        });
    Some(os.unwrap_or(e.default))
}

/// 확장이 소유한 설정 분류 ↔ 확장 id(사용자 09-17 "설치되면 보이고 끄거나 제거하면 사라진다") — 설정 창이 끈/미설치
/// 확장의 분류를 숨긴다. 새 확장은 여기 한 줄 + `CATEGORY_TREE`의 Extensions 그룹에 분류 하나.
pub const EXTENSION_CATEGORIES: &[(Msg, &str)] = &[
    (Msg::CatExtRainbowPairs, "rainbow-pairs"),
    (Msg::CatExtSqlFormatter, "sql-formatter-kiros33"),
];

/// 카테고리의 트리 순서(그룹 index, 카테고리 index) — 없으면 맨 뒤.
#[must_use]
pub fn tree_order(cat: Msg) -> (usize, usize) {
    for (gi, (_, cats)) in CATEGORY_TREE.iter().enumerate() {
        if let Some(ci) = cats.iter().position(|c| *c == cat) {
            return (gi, ci);
        }
    }
    (usize::MAX, usize::MAX)
}

/// 카테고리가 속한 그룹(없으면 None).
#[must_use]
pub fn group_of(cat: Msg) -> Option<Msg> {
    CATEGORY_TREE
        .iter()
        .find(|(_, cats)| cats.contains(&cat))
        .map(|(g, _)| *g)
}

/// 비노출 설정(자주 바꾸지 않는 구현 값 · 사용자 09-14) — 레지스트리에는 있어 `set/get/reset`은 되지만 목록·설정 화면엔 기본 숨김.
/// 종속 조건(설정 화면 잠금용 · 사용자 09-16 "종속 메뉴는 수정이 불가능하도록").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dep {
    /// 부모가 `on`.
    On,
    /// 부모가 비어 있지 않음.
    NotEmpty,
    /// 부모가 이 값.
    Eq(&'static str),
    /// 부모가 이 값이 **아님**(끄기 값이 따로 있는 선택형 · 145차 10-27 · `editor.whitespace=none` · `file.external_change=off`).
    Ne(&'static str),
}

impl Dep {
    /// 부모 값이 조건을 만족하는가.
    #[must_use]
    pub fn satisfied(self, parent_value: &str) -> bool {
        match self {
            Dep::On => parent_value == "on",
            Dep::NotEmpty => !parent_value.trim().is_empty(),
            Dep::Eq(v) => parent_value == v,
            Dep::Ne(v) => parent_value != v,
        }
    }
}

/// (자식, 부모, 조건) — 부모가 조건을 만족하지 않으면 자식은 설정 화면에서 잠긴다(값은 유지 · CLI `config set`은 그대로).
/// Oracle 클라이언트를 정하는 방식.
const ORA_CLIENT_OPTS: &[(&str, Msg)] = &[
    ("auto", Msg::ValOraClientAuto),
    ("manual", Msg::ValOraClientManual),
];
/// 줄 끝 설명 대상(docs/111).
const DESC_WHAT_OPTS: &[(&str, Msg)] = &[
    ("table", Msg::ValDescWhatTable),
    ("column", Msg::ValDescWhatColumn),
    ("both", Msg::ValDescWhatBoth),
];
/// Ctrl 표시 범위(docs/111 §3 · 북마크 라벨·설명 공유).
/// 줄 간격 방식(`editor.line_height_mode` · docs/118).
const LINE_HEIGHT_MODE_OPTS: &[(&str, Msg)] = &[
    ("multiple", Msg::ValLineHeightMultiple),
    ("exact", Msg::ValLineHeightExact),
    ("at_least", Msg::ValLineHeightAtLeast),
];

const INLINE_SCOPE_OPTS: &[(&str, Msg)] = &[
    ("statement", Msg::ValInlineScopeStatement),
    ("visible", Msg::ValInlineScopeVisible),
    ("document", Msg::ValInlineScopeDocument),
];
/// Oracle 드라이버(docs/110 · D-277): OCI(Instant Client) | Thin(순수 Rust).
const ORA_DRIVER_OPTS: &[(&str, Msg)] = &[
    ("oci", Msg::ValOraDriverOci),
    ("thin", Msg::ValOraDriverThin),
];

/// ★ **읽기 전용 정보 키**(사용자 09-21): 저장하지 않는 계산 값 — 호스트가 그때그때 채워 설정 창에 잠긴 칸으로 보여 준다
/// (자동 탐지 결과 · 설정에서 파생된 파일 경로 · 내장 드라이버 안내). `set`은 거부한다 · 설정 파일에 적히지 않는다.
pub const INFO_KEYS: &[&str] = &[
    "oracle.info_driver",
    "oracle.info_library",
    "oracle.info_version",
    "oracle.info_tnsnames",
    "oracle.info_sqlnet",
    "mssql.info_driver",
    "pg.info_driver",
    "sqlite.info_driver",
    "mysql.info_driver",
    "driver.info_folder",
    "driver.info_index",
    "driver.info_installed",
    "driver.info_odbc",
    "driver.info_duckdb",
    "driver.info_clickhouse",
    "driver.info_db2",
    "driver.info_access",
];

/// 읽기 전용 정보 키인가.
#[must_use]
pub fn is_info(key: &str) -> bool {
    INFO_KEYS.contains(&key)
}

/// 결과 탭 이름 규칙.
/// Output 탭 표시 시점(09-30).
const MSSQL_TREE_OPTS: &[(&str, Msg)] = &[
    ("ssms", Msg::ValMssqlTreeSsms),
    ("schema", Msg::ValMssqlTreeSchema),
];

const OUTPUT_SHOW_OPTS: &[(&str, Msg)] = &[
    ("off", Msg::ValOutputShowOff),
    ("auto", Msg::ValOutputShowAuto),
    ("errors", Msg::ValOutputShowErrors),
    ("always", Msg::ValOutputShowAlways),
];
/// 메시지가 왔을 때 Output 탭으로 전환하는 규칙(09-30).
const OUTPUT_ACT_OPTS: &[(&str, Msg)] = &[
    ("never", Msg::ValOutputActNever),
    ("no_results", Msg::ValOutputActNoResults),
    ("always", Msg::ValOutputActAlways),
];
const FETCH_DISPLAY_OPTS: &[(&str, Msg)] = &[
    ("incremental", Msg::ValFetchDisplayIncremental),
    ("whole", Msg::ValFetchDisplayWhole),
];

const TBEDIT_ROW_OPTS: &[(&str, Msg)] =
    &[("end", Msg::OptTbeRowEnd), ("after", Msg::OptTbeRowAfter)];
const TBEDIT_FAIL_OPTS: &[(&str, Msg)] =
    &[("keep", Msg::OptTbeKeep), ("discard", Msg::OptTbeDiscard)];
const SIZE_ZERO_OPTS: &[(&str, Msg)] = &[
    ("show", Msg::OptSizeZeroShow),
    ("hide", Msg::OptSizeZeroHide),
];
const TBEDIT_PROD_OPTS: &[(&str, Msg)] = &[("allow", Msg::OptTbeAllow), ("deny", Msg::OptTbeDeny)];
const COMPARE_VIEW_OPTS: &[(&str, Msg)] = &[
    ("diff", Msg::ValCompareViewDiff),
    ("inline", Msg::ValCompareViewInline),
];

const RESULT_TITLE_OPTS: &[(&str, Msg)] = &[
    ("number", Msg::ValResultTitleNumber),
    ("table", Msg::ValResultTitleTable),
];

/// 큰 파일 모드가 어떤 기능을 끄기 시작하는 단계.
const LARGE_LEVEL_OPTS: &[(&str, Msg)] = &[
    ("off", Msg::ValLargeLevelOff),
    ("l1", Msg::ValLargeLevelL1),
    ("l2", Msg::ValLargeLevelL2),
];

pub const DEPENDS: &[(&str, &str, Dep)] = &[
    // 탭 이동 기록(10-07): 상한·적용은 기록이 켜져 있을 때 · 이전/다음은 **기록 적용이 꺼져 있을 때만**(사용자 "적용이 체크되면 설정 못 하게").
    ("ui.busy_ring_width", "ui.busy_ring", Dep::On),
    ("ui.busy_ring_color", "ui.busy_ring", Dep::On),
    ("ui.busy_ring_lap_ms", "ui.busy_ring", Dep::On),
    ("ui.busy_ring_hold_ms", "ui.busy_ring", Dep::On),
    ("ui.busy_ring_done_ms", "ui.busy_ring", Dep::On),
    ("project.watch_debounce_ms", "project.watch", Dep::On),
    ("tabs.history_max", "tabs.history", Dep::On),
    ("tabs.close_use_history", "tabs.history", Dep::On),
    (
        "tabs.close_select",
        "tabs.close_use_history",
        Dep::Eq("off"),
    ),
    ("scroll.fast_speed", "scroll.fast", Dep::On),
    ("scroll.fast_grid_extra", "scroll.fast", Dep::On),
    ("scroll.fast_hud", "scroll.fast", Dep::On),
    ("scroll.fast_hud_pos", "scroll.fast_hud", Dep::On),
    ("scroll.fast_hud_fade_ms", "scroll.fast_hud", Dep::On),
    ("meta.refresh_on_commit", "meta.refresh_on_ddl", Dep::On),
    ("input.ime_hint_watch", "input.ime_hint", Dep::On),
    (
        "editor.tab_unsaved_color",
        "editor.tab_unsaved_text",
        Dep::On,
    ),
    (
        "file.external_merge",
        "file.external_change",
        Dep::Eq("auto"),
    ),
    (
        "explorer.typeahead_timeout_ms",
        "explorer.typeahead",
        Dep::On,
    ),
    ("explorer.typeahead_space", "explorer.typeahead", Dep::On),
    ("explorer.typeahead_special", "explorer.typeahead", Dep::On),
    ("explorer.typeahead_pos", "explorer.typeahead", Dep::On),
    ("run.toast_hide_ms", "run.toast", Dep::On),
    ("run.toast_tick_ms", "run.toast", Dep::On),
    ("run.toast_follow", "run.toast", Dep::On),
    ("run.toast_max", "run.toast", Dep::On),
    // 결과가 1개일 때도 탭 줄을 둘지 — 결과 탭(다중)을 쓸 때만 뜻이 있다(`ResultPanel::bar_visible` = enabled && …).
    ("grid.result_tabbar_single", "grid.result_tabs", Dep::On),
    ("vars.env_subst", "vars.brace_subst", Dep::On),
    // Oracle 클라이언트: 직접 지정일 때만 폴더·TNS_ADMIN을 바꿀 수 있다(자동이면 탐지 결과가 읽기 전용으로 보인다).
    // Oracle 드라이버 트리(docs/110 §4-3): driver = oci → client_mode → (manual) → client_dir · tns_admin. 연쇄 = `locked_by_chain`.
    ("oracle.client_mode", "oracle.driver", Dep::Eq("oci")),
    ("oracle.client_dir", "oracle.client_mode", Dep::Eq("manual")),
    ("oracle.tns_admin", "oracle.client_mode", Dep::Eq("manual")),
    ("vars.persist_days", "vars.persist", Dep::On),
    ("log.dev_layers", "log.dev_mode", Dep::On),
    ("editor.smart_indent", "editor.auto_indent", Dep::On),
    ("editor.indent_rules", "editor.smart_indent", Dep::On),
    ("editor.indent_to_bracket", "editor.auto_indent", Dep::On),
    ("editor.trim_auto_whitespace", "editor.auto_indent", Dep::On),
    ("editor.minimap_width", "editor.minimap", Dep::On),
    ("editor.minimap_box_color", "editor.minimap", Dep::On),
    ("grid.row_focus_color", "grid.row_focus", Dep::On),
    ("bookmark.persist", "bookmark.enabled", Dep::On),
    ("bookmark.stale_days", "bookmark.enabled", Dep::On),
    ("bookmark.move_suggest", "bookmark.enabled", Dep::On),
    ("bookmark.save_copy_on_save", "bookmark.enabled", Dep::On),
    ("bookmark.undo_secs", "bookmark.enabled", Dep::On),
    ("bookmark.confirm_clear", "bookmark.enabled", Dep::On),
    ("bookmark.max_groups", "bookmark.enabled", Dep::On),
    ("bookmark.max_per_doc", "bookmark.enabled", Dep::On),
    ("bookmark.max_total", "bookmark.enabled", Dep::On),
    ("bookmark.gutter", "bookmark.enabled", Dep::On),
    ("bookmark.minimap", "bookmark.enabled", Dep::On),
    ("bookmark.inline_label", "bookmark.enabled", Dep::On),
    (
        "bookmark.inline_label_chars",
        "bookmark.inline_label",
        Dep::On,
    ),
    ("bookmark.statusbar", "bookmark.enabled", Dep::On),
    ("bookmark.anchor_context", "bookmark.enabled", Dep::On),
    ("bookmark.anchor_chars", "bookmark.enabled", Dep::On),
    ("bookmark.anchor_trim", "bookmark.enabled", Dep::On),
    ("bookmark.search_lines", "bookmark.enabled", Dep::On),
    ("bookmark.similarity", "bookmark.enabled", Dep::On),
    ("bookmark.relocate_unique", "bookmark.enabled", Dep::On),
    ("bookmark.relocate_max_lines", "bookmark.enabled", Dep::On),
    ("editor.minimap_border", "editor.minimap", Dep::On),
    ("editor.minimap_viewport", "editor.minimap", Dep::On),
    ("editor.minimap_click", "editor.minimap", Dep::On),
    ("editor.minimap_find", "editor.minimap", Dep::On),
    ("editor.minimap_errors", "editor.minimap", Dep::On),
    ("statusbar.git_secs", "statusbar.git", Dep::On),
    ("editor.rulers", "editor.rulers_show", Dep::On),
    ("editor.ruler_color", "editor.rulers_show", Dep::On),
    ("editor.ruler_alpha", "editor.rulers_show", Dep::On),
    ("probe.max_retries", "probe.enabled", Dep::On),
    ("probe.interval", "probe.enabled", Dep::On),
    ("probe.retry_delay_ms", "probe.enabled", Dep::On),
    ("probe.max_inflight", "probe.enabled", Dep::On),
    ("log.file_format", "log.file", Dep::NotEmpty),
    ("log.file_max_kb", "log.file", Dep::NotEmpty),
    ("log.template", "log.format", Dep::Eq("template")),
    (
        "oracle.live.interval_ms",
        "oracle.live.source",
        Dep::Ne("off"),
    ),
    ("oracle.live.table", "oracle.live.source", Dep::Eq("table")),
    ("oracle.live.ts_col", "oracle.live.source", Dep::Eq("table")),
    (
        "oracle.live.text_col",
        "oracle.live.source",
        Dep::Eq("table"),
    ),
    ("oracle.live.pipe", "oracle.live.source", Dep::Eq("pipe")),
    ("ui.toast_alpha", "ui.toast_ms", Dep::Ne("0")),
    ("ui.toast_fade_to", "ui.toast_progress", Dep::On),
    ("ui.toast_bar_spent", "ui.toast_progress", Dep::On),
    ("grid.col_max_chars", "grid.col_max_mode", Dep::Eq("manual")),
    ("intel.detail_bg_alpha", "intel.detail_card", Dep::On),
    ("intel.detail_text_alpha", "intel.detail_card", Dep::On),
    ("intel.card_settle_ms", "intel.detail_card", Dep::On),
    ("format.seed_gap", "format.where_seed", Dep::On),
    (
        "format.logical_gap",
        "format.logical_newline",
        Dep::Eq("before"),
    ),
    ("format.operator_gap", "format.operator_spaces", Dep::On),
    ("format.comment_gap", "format.comment_space", Dep::On),
    (
        "ext.sqlfmt_kiros33.dup_alias",
        "ext.sqlfmt_kiros33.force_as",
        Dep::On,
    ),
    (
        "format.operator_long_space",
        "format.operator_spaces",
        Dep::On,
    ),
    ("objlink.display", "objlink.enabled", Dep::On),
    ("objlink.tooltip", "objlink.enabled", Dep::On),
    ("objlink.tooltip_pos", "objlink.tooltip", Dep::On),
    ("objlink.show_schema", "objlink.enabled", Dep::On),
    ("objlink.line_color", "objlink.enabled", Dep::On),
    ("objlink.line_width", "objlink.enabled", Dep::On),
    ("objlink.line_style", "objlink.enabled", Dep::On),
    ("objlink.bad_color", "objlink.enabled", Dep::On),
    ("objlink.bad_width", "objlink.enabled", Dep::On),
    ("objlink.bad_style", "objlink.enabled", Dep::On),
    ("objlink.max_kb", "objlink.enabled", Dep::On),
    ("objlink.hold_ms", "objlink.enabled", Dep::On),
    ("intel.star_layout", "intel.insert_columns", Dep::On),
    ("intel.unverified_objects", "intel.enabled", Dep::On),
    ("intel.star_comma_space", "intel.insert_columns", Dep::On),
    // ★ 145차(사용자 10-27 "intel.insert_alias가 꺼지면 intel.alias_style을 못 바꾸게 · 선후/종속/상하 관계로 Enable 종속") — 마스터가 꺼지면
    //   아무 효과도 없는 키를 전수 등재(docs/94 §8 종속 규칙 · 공용 키(`intel.alias_*` = Generate SQL도 씀)는 등재 안 함 · 사용자 10-27). 인텔리센스 = `intel.enabled` 아래 전부(세부 마스터는 사슬 · `locked_by_chain`).
    ("intel.delay_ms", "intel.auto_activation", Dep::On),
    ("intel.trigger_chars", "intel.auto_activation", Dep::On),
    ("intel.signature_card", "intel.signature_help", Dep::On),
    ("intel.auto_activation", "intel.enabled", Dep::On),
    ("intel.match", "intel.enabled", Dep::On),
    ("intel.recent_boost", "intel.enabled", Dep::On),
    ("intel.max_items", "intel.enabled", Dep::On),
    ("intel.max_total", "intel.enabled", Dep::On),
    ("intel.popup_rows", "intel.enabled", Dep::On),
    ("intel.popup_max_width", "intel.enabled", Dep::On),
    ("intel.detail_card", "intel.enabled", Dep::On),
    ("intel.qualify_columns", "intel.enabled", Dep::On),
    ("intel.from_routines", "intel.enabled", Dep::On),
    ("intel.icons", "intel.enabled", Dep::On),
    ("intel.max_doc_kb", "intel.enabled", Dep::On),
    ("intel.keywords", "intel.enabled", Dep::On),
    ("intel.document_words", "intel.enabled", Dep::On),
    ("intel.insert_case", "intel.enabled", Dep::On),
    ("intel.show_types", "intel.enabled", Dep::On),
    ("intel.functions", "intel.enabled", Dep::On),
    ("intel.types", "intel.enabled", Dep::On),
    ("intel.preload", "intel.enabled", Dep::On),
    ("intel.insert_parens", "intel.enabled", Dep::On),
    ("intel.insert_alias", "intel.enabled", Dep::On),
    ("intel.insert_space", "intel.enabled", Dep::On),
    ("intel.insert_columns", "intel.enabled", Dep::On),
    ("intel.join_fk", "intel.enabled", Dep::On),
    ("intel.signature_help", "intel.enabled", Dep::On),
    ("intel.budget_ms", "intel.enabled", Dep::On),
    // 아웃라인 패널은 `intel.enabled`가 꺼지면 숨는다(activity.rs).
    ("outline.show_select", "intel.enabled", Dep::On),
    ("outline.show_dml", "intel.enabled", Dep::On),
    ("outline.show_ddl", "intel.enabled", Dep::On),
    ("outline.show_other", "intel.enabled", Dep::On),
    ("outline.show_declared", "intel.enabled", Dep::On),
    ("outline.expand_depth", "intel.enabled", Dep::On),
    ("outline.follow_caret", "intel.enabled", Dep::On),
    ("outline.grid_columns", "intel.enabled", Dep::On),
    ("outline.sort", "intel.enabled", Dep::On),
    // 편집기.
    (
        "editor.occurrence_shape",
        "editor.highlight_selection",
        Dep::Ne("off"),
    ),
    (
        "editor.occurrence_line_color",
        "editor.highlight_selection",
        Dep::Ne("off"),
    ),
    (
        "editor.occurrence_line_width",
        "editor.highlight_selection",
        Dep::Ne("off"),
    ),
    (
        "editor.occurrence_fill_color",
        "editor.highlight_selection",
        Dep::Ne("off"),
    ),
    (
        "editor.occurrence_max_chars",
        "editor.highlight_selection",
        Dep::Ne("off"),
    ),
    (
        "editor.max_occurrences",
        "editor.highlight_selection",
        Dep::Ne("off"),
    ),
    (
        "editor.whitespace_chars",
        "editor.whitespace",
        Dep::Ne("none"),
    ),
    (
        "editor.whitespace_color",
        "editor.whitespace",
        Dep::Ne("none"),
    ),
    (
        "editor.whitespace_alpha",
        "editor.whitespace",
        Dep::Ne("none"),
    ),
    ("editor.undo_persist_mb", "editor.undo_persist", Dep::On),
    ("editor.undo_persist_days", "editor.undo_persist", Dep::On),
    (
        "editor.error_analyze_budget_ms",
        "editor.error_analyze",
        Dep::On,
    ),
    // 결과 그리드.
    ("grid.filter_server", "grid.filter_enabled", Dep::On),
    ("grid.filter_fill_pages", "grid.filter_enabled", Dep::On),
    (
        "grid.filter_values_budget_ms",
        "grid.filter_enabled",
        Dep::On,
    ),
    (
        "grid.filter_server_values_max",
        "grid.filter_enabled",
        Dep::On,
    ),
    ("grid.filter_strip", "grid.filter_enabled", Dep::On),
    ("grid.filter_pick_max", "grid.filter_enabled", Dep::On),
    ("grid.filter_funnel", "grid.filter_enabled", Dep::On),
    ("grid.filter_values_scope", "grid.filter_enabled", Dep::On),
    ("grid.filter_popup_rows", "grid.filter_enabled", Dep::On),
    ("grid.filter_list_max", "grid.filter_enabled", Dep::On),
    ("grid.cond_max_lines", "grid.condition_bar", Dep::On),
    ("grid.cond_drop_template", "grid.condition_bar", Dep::On),
    ("grid.edit_empty", "grid.edit", Dep::On),
    ("grid.edit_refresh", "grid.edit", Dep::On),
    ("grid.edit_hidden_keys", "grid.edit", Dep::On),
    ("grid.edit_rowid", "grid.edit", Dep::On),
    ("grid.edit_all_cols", "grid.edit", Dep::On),
    ("grid.edit_concurrency", "grid.edit", Dep::On),
    ("grid.paste_max_rows", "grid.edit", Dep::On),
    (
        "grid.refetch_confirm",
        "grid.refetch_mode",
        Dep::Ne("offset"),
    ),
    // 확장 · 탐색기 · 프로젝트 · 파일 · 실행 · 트랜잭션 · 메모리 · 북마크 · 객체 링크 · 프로브 · 접속.
    (
        "extensions.default_repository",
        "extensions.enabled",
        Dep::On,
    ),
    ("extensions.repositories", "extensions.enabled", Dep::On),
    ("extensions.disabled", "extensions.enabled", Dep::On),
    ("extensions.tab_badge", "extensions.enabled", Dep::On),
    ("explorer.index_max", "explorer.search_index", Dep::On),
    ("explorer.index_hits_max", "explorer.search_index", Dep::On),
    ("explorer.index_prefetch", "explorer.search_index", Dep::On),
    ("explorer.index_idle_ms", "explorer.search_index", Dep::On),
    ("explorer.details_h", "explorer.details", Dep::On),
    ("explorer.details_collapsed", "explorer.details", Dep::On),
    (
        "explorer.mssql_system_dbs",
        "explorer.mssql_tree",
        Dep::Eq("ssms"),
    ),
    ("project.autosave_secs", "project.autosave", Dep::On),
    ("project.autosave_change_ms", "project.autosave", Dep::On),
    ("project.unsaved_max_mb", "project.autosave", Dep::On),
    (
        "file.external_check",
        "file.external_change",
        Dep::Ne("off"),
    ),
    (
        "file.external_poll_ms",
        "file.external_check",
        Dep::Eq("focus_poll"),
    ),
    (
        "file.external_notify",
        "file.external_change",
        Dep::Ne("off"),
    ),
    (
        "file.external_merge_max_kb",
        "file.external_change",
        Dep::Ne("off"),
    ),
    (
        "file.external_settle_ms",
        "file.external_change",
        Dep::Ne("off"),
    ),
    (
        "file.external_backup_keep",
        "file.external_change",
        Dep::Ne("off"),
    ),
    ("run.prod_confirm_ms", "run.prod_confirm", Dep::On),
    ("tx.prod_hold_rows", "tx.prod_hold", Dep::On),
    ("tx.prod_hold_blocks", "tx.prod_hold", Dep::On),
    ("tx.prod_hold_no_where", "tx.prod_hold", Dep::On),
    ("mem.status_refresh_ms", "mem.statusbar", Dep::On),
    ("bookmark.mnemonic_notice", "bookmark.enabled", Dep::On),
    ("objlink.card_buttons", "objlink.tooltip", Dep::On),
    ("objlink.hover_ms", "objlink.tooltip", Dep::On),
    ("probe.icmp", "probe.enabled", Dep::On),
    ("probe.dns_cache_secs", "probe.enabled", Dep::On),
    // 145차 보완(협업 분석 10-27 · 값 조건 · 확장 · 줌 HUD · 스크롤 · 커서 · 메타 · 세션 · 트랜잭션).
    ("zoom.hud_pos", "zoom.hud", Dep::On),
    ("zoom.hud_hold_ms", "zoom.hud", Dep::On),
    ("zoom.hud_fade_ms", "zoom.hud", Dep::On),
    ("zoom.hud_bg", "zoom.hud", Dep::On),
    ("zoom.hud_bg_alpha", "zoom.hud", Dep::On),
    ("zoom.hud_fg", "zoom.hud", Dep::On),
    ("zoom.hud_fg_alpha", "zoom.hud", Dep::On),
    ("scroll.fast_window_ms", "scroll.fast", Dep::On),
    ("scroll.fast_hud_hold_ms", "scroll.fast_hud", Dep::On),
    ("db.cursor_idle_secs", "grid.fetch_mode", Dep::Eq("cursor")),
    ("meta.refresh_scope", "meta.refresh_secs", Dep::Ne("0")),
    ("meta.refresh_idle_ms", "meta.refresh_secs", Dep::Ne("0")),
    ("session.idle_shared", "session.idle_secs", Dep::Ne("0")),
    ("tx.idle_countdown_secs", "tx.idle_action", Dep::Ne("warn")),
    ("ctrl.bookmark_label", "bookmark.enabled", Dep::On),
    ("vars.refresh_on_run", "vars.expand_at", Dep::Eq("use")),
    (
        "gfx.mac_present_trim_ms",
        "gfx.mac_present",
        Dep::Eq("iosurface"),
    ),
    (
        "search.history_rows",
        "search.history_view",
        Dep::Eq("dropdown"),
    ),
    ("ext.rainbow_pairs.enabled", "extensions.enabled", Dep::On),
    (
        "ext.rainbow_pairs.unmatched",
        "ext.rainbow_pairs.enabled",
        Dep::On,
    ),
    (
        "ext.rainbow_pairs.colors",
        "ext.rainbow_pairs.enabled",
        Dep::On,
    ),
    (
        "ext.rainbow_pairs.contrast_order",
        "ext.rainbow_pairs.enabled",
        Dep::On,
    ),
    (
        "ext.rainbow_pairs.max_kb",
        "ext.rainbow_pairs.enabled",
        Dep::On,
    ),
    ("ext.sqlfmt_kiros33.strict", "extensions.enabled", Dep::On),
    ("ext.sqlfmt_kiros33.align_as", "extensions.enabled", Dep::On),
    (
        "ext.sqlfmt_kiros33.align_ops",
        "extensions.enabled",
        Dep::On,
    ),
    (
        "ext.sqlfmt_kiros33.align_order",
        "extensions.enabled",
        Dep::On,
    ),
    (
        "ext.sqlfmt_kiros33.outlier_chars",
        "extensions.enabled",
        Dep::On,
    ),
    ("ext.sqlfmt_kiros33.force_as", "extensions.enabled", Dep::On),
    (
        "ext.sqlfmt_kiros33.window_break",
        "extensions.enabled",
        Dep::On,
    ),
    (
        "ext.sqlfmt_kiros33.and_same_level",
        "extensions.enabled",
        Dep::On,
    ),
    (
        "ext.sqlfmt_kiros33.set_op_dashes",
        "extensions.enabled",
        Dep::On,
    ),
];

/// ★ **구현 전 설정**(사용자 11-19 "설정은 추가하되 미사용 상태에서 변경할 수 없도록"): 자리만 잡아 둔 키 — 설정 화면에서 늘 잠기고
///   ([`locked_by_chain`]) `set`은 거부한다(기본값 그대로). 기능을 구현하면 여기서 뺀다.
pub const PENDING_KEYS: &[&str] = &["intel.dblink_remote_meta"];

/// 구현 전이라 바꿀 수 없는 키인가([`PENDING_KEYS`]).
#[must_use]
pub fn is_pending(key: &str) -> bool {
    PENDING_KEYS.contains(&key)
}

/// 자식 키의 (부모, 조건).
#[must_use]
pub fn dependency(child: &str) -> Option<(&'static str, Dep)> {
    DEPENDS
        .iter()
        .find(|(c, _, _)| *c == child)
        .map(|(_, p, d)| (*p, *d))
}

/// ★ 연쇄 잠금(docs/110 §4-3 · 10-13): 자식은 **조상 중 하나라도** 조건을 못 채우면 잠긴다 — `oracle.driver = thin`이면 `client_mode`가
/// 잠기고 그 아래 `client_dir`·`tns_admin`도 함께(종전 = 부모 **값**만 봐서 잠긴 부모 밑의 손자가 열려 있었다 · 3단 `scroll.fast_hud_pos`도
/// 같은 결함). 순수 함수(설정 창 `apply_deps`·`refresh` 둘 다 이것 하나) · 깊이 상한 8 = 순환 방어.
#[must_use]
pub fn locked_by_chain(key: &str, value_of: &dyn Fn(&str) -> String) -> bool {
    // 구현 전 설정은 종속과 무관하게 늘 잠긴다.
    is_pending(key) || locked_by(key, value_of).is_some()
}

/// ★ 잠근 **부모 키**(T-186 · 12-29 · 설정 창의 "○○ 때문에 잠김" 한 줄): [`locked_by_chain`]과 같은 사슬을 걸어 조건을 못 채운
/// 첫 조상을 돌려준다 — 종속으로 잠기지 않았으면(구현 전 잠금 포함) None. 순수 함수.
#[must_use]
pub fn locked_by(key: &str, value_of: &dyn Fn(&str) -> String) -> Option<&'static str> {
    let mut cur = key;
    for _ in 0..8 {
        let (parent, dep) = dependency(cur)?;
        if !dep.satisfied(&value_of(parent)) {
            return Some(parent);
        }
        // ★ 부정 조건(`Eq("off")` · `Ne`)은 "부모가 꺼졌을 때 쓰이는" 자식 — 부모 자신의 잠김을 물려받지 않는다(145차 10-27 ·
        //   종전엔 `tabs.close_select`가 `tabs.history=off`일 때 사슬로 잠겨 정작 쓰이는 때 못 바꿨다).
        if matches!(dep, Dep::Ne(_) | Dep::Eq("off")) {
            return None;
        }
        cur = parent;
    }
    None
}

pub const HIDDEN: &[&str] = &[
    // 창 투명도 비활성 적용 유예(nexa-dir3 GAP-039 · 느린 창 관리자용 손잡이 · 11-06).
    "window.blur_grace_ms",
    // D-256(10-07): 값 목록 상한 폐지 — 키는 옛 설정 파일 호환으로만 남긴다(효과 없음).
    "grid.filter_values_max",
    // T-165 P3 ①(10-31): 스냅숏 틱당 전송 상한(구현 상수).
    "project.backup_batch",
    // T-167 B4d(10-31): 북마크 그룹 수 상한(구현 상수 · 69 §9).
    "bookmark.max_groups",
    "ui.prefs_advanced",
    "ui.prefs_project",
    "mem.detail",
    "ui.theme_cache_ms",
    "odbc.cancel",
    "probe.dns_cache_secs",
    "license.gates",
    "ui.toast_fade_to",
    "ui.toast_bar_spent",
    "window.main_size",
    "window.login_size",
    "window.log_size",
    "window.txlog_size",
    "window.sessions_size",
    "window.sessions_pos",
    "window.prefs_size",
    "window.main_pos",
    "window.login_pos",
    "window.log_pos",
    "window.txlog_pos",
    "window.prefs_pos",
    "ext.rainbow_pairs.max_kb",
    "meta.refresh_idle_ms",
    "file.external_merge_max_kb",
    "file.external_settle_ms",
    "file.external_backup_keep",
    "file.overwrite_confirm_ms",
    "file.async_load_mb",
    "file.load_progress_ms",
    "editor.undo_group_ms",
    "editor.undo_giant_mb",
    "editor.undo_persist_mb",
    "editor.undo_persist_days",
    "meta.refresh_highlight_ms",
    "demo.prompted",
    "log.kinds",
    "statusbar.git_secs",
    "log.switch_scale",
    "log.columns",
    "login.delete_confirm_ms",
    "login.close_after_connect_ms",
    "login.window_w",
    "login.window_h",
    "login.panel_w",
    "login.port_w",
    // T-66(11-24): 편집기·그리드·로그 창 조정값.
    "log.tip_ms",
    "log.pad",
    "log.row_extra",
    "log.switch_track_w",
    "log.switch_gap",
    "log.switch_label_extra",
    "log.wheel_div",
    "log.window_w",
    "log.window_h",
    "log.menu_min_w",
    "editor.tab_tip_ms",
    "editor.close_confirm_ms",
    "editor.sections_settle_ms",
    "editor.detect_indent_lines",
    "editor.badge_menu_w",
    "editor.tab_menu_w",
    "grid.cell_pad",
    "grid.chip_strip_h",
    "grid.page_box_w",
    "grid.insert_band_w",
    "grid.autosize_rows",
    "grid.autofit_rows",
    "grid.type_sample_rows",
    "grid.dblclick_ms",
    "grid.mark_tip_ms",
    "grid.result_menu_w",
    "login.button_scale_pct",
    "ui.tooltip_delay_ms",
    "explorer.width",
    "layout.editor_split_pct",
    "ui.dblclick_ms",
    "ui.slide_ms",
    "ui.hover_intent_ms",
    "ui.fade_out_ms",
    "probe.max_inflight",
    "ui.color_recent",
    "file.last_dir",
    "file.recent",
    "project.last",
    "project.recent",
    "project.pc_paths",
    "file.show_hidden",
    "file.show_dot",
    "script.strict",
    // ── 성능 거버너 비노출(docs/39 §3 "HIDDEN") — `nsql config list perf`에는 나온다.
    "editor.undo_max",
    "ui.glyph_cache",
    "file.icon_cache",
    "editor.max_occurrences",
    "probe.icmp",
    "db.fetch_size",
    "db.cursor_idle_secs",
    "scroll.fast_hud_hold_ms",
    "meta.call_timeout_secs",
    "scroll.fast_window_ms",
    "gfx.mac_present_trim_ms",
];

/// 비노출 설정인가.
#[must_use]
pub fn is_hidden(key: &str) -> bool {
    HIDDEN.contains(&key)
}

/// ★ 포맷 프리셋(사용자 10-31 · D-431 · 95 §24): 내장 3개 — (이름, 레지스트리 기본값과 **다른 키만**) · `default` = 전부 기본값 · 값은
/// 설정 문자열 꼴. 사용자 프리셋은 두지 않는다(결정). 출처 = 협업 10-31 JSON(kiros33 12 · river 2).
pub const FORMAT_PRESETS: &[(&str, &[(&str, &str)])] = &[
    ("default", &[]),
    (
        "kiros33",
        &[
            ("format.as_gap", "tab"),
            ("format.auto_alias", "on"),
            ("format.column_alias_all", "on"),
            ("format.comma", "leading"),
            ("format.comma_gap", "tab"),
            ("format.cond_indent", "same"),
            ("format.function_case", "upper"),
            ("format.logical_gap", "tab"),
            ("format.operator_gap", "tab"),
            ("format.paren_seed", "on"),
            ("format.semicolon_newline", "on"),
            ("format.where_seed", "on"),
        ],
    ),
    (
        "river",
        &[
            ("format.comma", "leading"),
            ("format.indent_style", "river"),
        ],
    ),
];

/// 프리셋이 다루는 **스타일 키**인가 = `format.*` 중 엔진 선택(`format.default`) · 상한(`format.max_kb`) · 프리셋 자체를 뺀 것.
#[must_use]
pub fn is_format_style_key(key: &str) -> bool {
    key.starts_with("format.")
        && !matches!(key, "format.default" | "format.max_kb" | "format.preset")
}

/// 프리셋 이름 → 스타일 키 **전부**의 값(기본값 위에 차이를 덮음 · 레지스트리 순) · 모르는 이름 = None.
#[must_use]
pub fn format_preset_pairs(name: &str) -> Option<Vec<(&'static str, &'static str)>> {
    let (_, diffs) = FORMAT_PRESETS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))?;
    Some(
        REGISTRY
            .iter()
            .filter(|e| is_format_style_key(e.key))
            .map(|e| {
                let v = diffs
                    .iter()
                    .find(|(k, _)| *k == e.key)
                    .map_or(e.default, |(_, v)| *v);
                (e.key, v)
            })
            .collect(),
    )
}

/// 지금 값(`get(key)` · None = 기본값)과 스타일 키가 **전부** 같은 내장 프리셋 이름 · 없으면 `"custom"`.
#[must_use]
pub fn format_preset_match<'a>(get: &dyn Fn(&str) -> Option<&'a str>) -> &'static str {
    for (name, _) in FORMAT_PRESETS {
        let Some(pairs) = format_preset_pairs(name) else {
            continue;
        };
        let all = pairs.iter().all(|(k, v)| {
            let def = REGISTRY
                .iter()
                .find(|e| e.key == *k)
                .map_or("", |e| e.default);
            get(k).unwrap_or(def) == *v
        });
        if all {
            return name;
        }
    }
    "custom"
}

/// ★ **고급 설정**(사용자 09-28 "자주 수정할 만한 설정만 기본 표시 · DBMS 종속·드물게 바꾸는 설정은 Advanced로") — 설정 창의
/// Advanced 토글이 꺼져 있으면 숨기고, 켜면 키 이름을 다른 글자색으로 보인다. `nsql config list`에는 늘 나온다(비노출 [`HIDDEN`]과 다르다).
/// 판정 = ① [`HIDDEN`] ② DBMS 그룹의 카테고리 전부 ③ 이 표. 표의 기준 = 구현 상수(ms · 예산 · 상한 · 스레드 수 · 캐시 · 폴링 주기 · 재시도)와
/// 한 번 정하면 거의 손대지 않는 값. 글꼴·색·모드·켜기/끄기·초 단위 습관값(자동 저장 주기 · 유휴 초)은 기본 표시로 남긴다.
/// 표에 없는 키를 적으면 시험 `advanced_keys_exist`가 잡는다.
pub const ADVANCED: &[&str] = &[
    // 확장 뷰 탭 세션 표식(사용자 10-07 "고급 설정으로")
    "extensions.tab_badge",
    // Linux 시스템 테마 변경 감시(10-24 · 부하원 스위치)
    "ui.theme_watch",
    // 아이콘 선굽기 스레드(10-26 · 부하원 스위치 · T-430)
    "ui.icon_prewarm",
    // 시간 상수(ms)
    "ui.fade_slow_ms",
    "ui.fade_fast_ms",
    "ui.flash_ms",
    "ui.flash_hold_ms",
    "ui.copy_feedback_ms",
    "run.toast_tick_ms",
    "run.toast_hide_ms",
    "meta.warm_idle_ms",
    "explorer.index_idle_ms",
    "explorer.typeahead_timeout_ms",
    "intel.delay_ms",
    "intel.budget_ms",
    "intel.card_settle_ms",
    "editor.error_analyze_budget_ms",
    "file.external_poll_ms",
    "tx.idle_countdown_secs",
    "tx.block_poll_secs",
    "run.watch_secs",
    "probe.retry_delay_ms",
    "probe.timeout_ms",
    "probe.stale_secs",
    "session.call_timeout_secs",
    "net.keepalive_secs",
    "mem.trim_secs",
    "meta.detail_ttl_secs",
    "meta.cols_ttl_secs",
    // 예산·상한·개수
    "grid.memory_budget_mb",
    "grid.result_tabs_max",
    "grid.col_min_width",
    "editor.undo_budget_mb",
    "editor.split_max",
    "editor.copy_confirm_mb",
    "run.toast_max",
    "log.max_lines",
    "log.file_max_kb",
    "txlog.max_entries",
    "vars.max_value_kb",
    "vars.persist_days",
    "intel.max_items",
    "intel.max_doc_kb",
    "intel.popup_rows",
    "intel.popup_max_width",
    "explorer.index_max",
    "explorer.index_hits_max",
    "meta.warm_columns_max",
    "meta.detail_max",
    "search.history_max",
    "search.history_rows",
    "file.open_max",
    "file.external_backup_keep",
    "project.backup_days",
    "project.scan_max",
    "session.max_shared",
    "session.max_private",
    "probe.max_retries",
    "connect.max_concurrent",
    "ssh.command",
    // 스레드·캐시·프로세스
    "search.max_matches",
    "search.threads",
    "project.scan_threads",
    "search.gitignore",
    "search.excludes",
    "input.ime_hint_watch",
    "ui.clipboard_probe",
    "meta.disk_cache",
    "meta.warm_comments",
    "explorer.index_prefetch",
    "intel.preload",
    "ui.text_hint",
    "ui.text_snap",
    "ui.text_weight",
    "ui.text_contrast",
    "ui.text_gdi",
    // 자체 계측·개발·드물게 손대는 동작 규칙
    "log.dev_layers",
    "log.switch_scale",
    "log.template",
    "log.file_format",
    "gen.bind_note",
    "grid.edit_concurrency",
    "grid.edit_hidden_keys",
    "grid.edit_rowid",
    "grid.edit_all_cols",
    "grid.offset_warn",
    "grid.result_tab_evict",
    "grid.row_height_pct",
    "grid.col_max_chars",
    "grid.lob_view_max_mb",
    "db.fetch_all_size",
    "vars.expand_at",
    "vars.intrinsic",
    "vars.env_subst",
    "vars.signature_lookup",
    "bookmark.anchor_context",
    "explorer.search_index",
    "meta.refresh_idle_ms",
    "meta.refresh_on_missing",
    "tx.lock_wait_timeout_secs",
    "tx.server_idle_timeout_secs",
    "file.large_ext_level",
    "file.large_syntax_level",
    "file.large_head_mb",
    "file.async_load_mb",
    "file.load_progress_ms",
    "file.external_settle_ms",
    "file.external_merge_max_kb",
    "editor.undo_group_ms",
    "editor.undo_giant_mb",
    "editor.undo_persist_mb",
    "editor.undo_persist_days",
    "editor.max_occurrences",
    "editor.minimap_width",
    "ui.glyph_cache",
    "file.icon_cache",
    "cli.width",
];

/// 고급 설정인가(설정 창 Advanced 토글 대상) — 비노출 · DBMS 종속 카테고리 · [`ADVANCED`].
#[must_use]
pub fn is_advanced(key: &str) -> bool {
    if is_hidden(key) || ADVANCED.contains(&key) {
        return true;
    }
    entry(key).is_some_and(|e| group_of(e.cat) == Some(Msg::GrpDbms))
}

/// 분류 안 순서 표(T-186) — 등재 순번마다 (순위, 종속 깊이). 한 번만 계산한다.
/// 규칙: ① 뿌리(같은 분류 안에 부모가 없는 키)는 종전 순서 = 키 접두의 첫 등재 순 → 등재 순 ② **종속 설정은 같은 분류에 있는
/// 부모 바로 아래**(형제끼리는 종전 순서 · 손자는 그 자식 아래) ③ 부모가 다른 분류에 있으면 뿌리로 본다.
/// 부모 = [`DEPENDS`]의 첫 줄(= [`dependency`]) · 8단을 넘는 사슬(순환)은 끊어 뿌리로.
fn order_table() -> &'static (Vec<usize>, Vec<u8>) {
    static TABLE: std::sync::OnceLock<(Vec<usize>, Vec<u8>)> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let n = REGISTRY.len();
        let prefix = |k: &'static str| k.split('.').next().unwrap_or(k);
        // 종전 순서 열쇠 = (같은 분류 · 같은 접두의 첫 등재, 등재 순).
        let old: Vec<(usize, usize)> = (0..n)
            .map(|i| {
                let e = &REGISTRY[i];
                let p = prefix(e.key);
                let first = REGISTRY
                    .iter()
                    .position(|x| x.cat == e.cat && prefix(x.key) == p)
                    .unwrap_or(i);
                (first, i)
            })
            .collect();
        let parent: Vec<Option<usize>> = (0..n)
            .map(|i| {
                let e = &REGISTRY[i];
                dependency(e.key)
                    .and_then(|(p, _)| registry_pos(p))
                    .filter(|&pi| pi != i && REGISTRY[pi].cat == e.cat)
            })
            .collect();
        let mut depth = vec![0u8; n];
        let mut cut = vec![false; n];
        for i in 0..n {
            let (mut d, mut cur) = (0u8, i);
            while let Some(p) = parent[cur] {
                d += 1;
                cur = p;
                if d > 8 {
                    break;
                }
            }
            if d > 8 {
                cut[i] = true;
            } else {
                depth[i] = d;
            }
        }
        let mut by_old: Vec<usize> = (0..n).collect();
        by_old.sort_by_key(|&i| old[i]);
        let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut roots = Vec::new();
        for &i in &by_old {
            match parent[i].filter(|_| !cut[i]) {
                Some(p) => kids[p].push(i),
                None => roots.push(i),
            }
        }
        // 순위는 1부터(0 = 동적 항목이 분류 맨 앞에 오게).
        let mut rank = vec![usize::MAX; n];
        let mut next = 1usize;
        let mut stack = Vec::new();
        for r in roots {
            stack.push(r);
            while let Some(x) = stack.pop() {
                if rank[x] != usize::MAX {
                    continue;
                }
                rank[x] = next;
                next += 1;
                stack.extend(kids[x].iter().rev().copied());
            }
        }
        (rank, depth)
    })
}

/// ★ 종속 깊이(T-186): 같은 분류 안의 부모 아래 몇 단인가(0 = 뿌리 · 부모가 다른 분류면 0) — 설정 창이 종속 카드를 들여 쓴다.
#[must_use]
pub fn depend_depth(key: &str) -> usize {
    registry_pos(key).map_or(0, |i| usize::from(order_table().1[i]))
}

/// ★ 카테고리 안 표시 순서(사용자 09-28 "그룹별 · 항목별 순서로 · 세션 관련 설정이 흩어지지 않게" · T-186): (그룹, 분류, 분류 안 순위, 등재 순).
/// 분류 안 순위 = 뿌리는 키 접두끼리 모이고(접두 묶음의 순서 = 그 접두가 처음 나온 자리 · 묶음 안은 등재 순) · **종속 설정은 같은
/// 분류에 있는 부모 바로 아래**([`order_table`]). 설정 창과 `nsql config list` 가 이 함수 하나를 쓴다(두 곳의 순서가 같다).
#[must_use]
pub fn display_order(key: &str) -> (usize, usize, usize, usize) {
    let Some(idx) = registry_pos(key) else {
        // 동적 항목(확장 "사용")은 그 분류의 **맨 앞**.
        if let Some(e) = dynamic_entries().into_iter().find(|e| e.key == key) {
            let (g, c) = tree_order(e.cat);
            return (g, c, 0, 0);
        }
        return (usize::MAX, usize::MAX, usize::MAX, usize::MAX);
    };
    let e = &REGISTRY[idx];
    let (g, c) = tree_order(e.cat);
    (g, c, order_table().0[idx], idx)
}

/// 허용 값 설명(오류 메시지·`config list`용).
#[must_use]
pub fn allowed(kind: SettingKind) -> String {
    match kind {
        SettingKind::Choice(opts) => opts.iter().map(|(v, _)| *v).collect::<Vec<_>>().join(" | "),
        SettingKind::Lang => std::iter::once(LANG_SYSTEM)
            .chain(Lang::ALL.iter().map(|l| l.code()))
            .collect::<Vec<_>>()
            .join(" | "),
        SettingKind::Int { min, max } => format!("{min}..{max}"),
        SettingKind::Size { min, max } => format!("{min}..{max}px | Npt"),
        SettingKind::Bool => "on | off".into(),
        SettingKind::Text => "text".into(),
        SettingKind::Position => POSITIONS.join(" | "),
    }
}

/// 값 별칭(키 · 옛 값 · 새 값) — 항목의 종류가 바뀌어 옛 파일의 값이 새 선택지에 없을 때 읽는 쪽에서 받아 준다(파일은 그대로).
pub const VALUE_ALIASES: &[(&str, &str, &str)] = &[
    ("editor.highlight_selection", "on", "multiline"),
    ("editor.highlight_selection", "true", "multiline"),
    ("editor.highlight_selection", "yes", "multiline"),
    ("editor.highlight_selection", "1", "multiline"),
    ("editor.highlight_selection", "false", "off"),
    ("editor.highlight_selection", "no", "off"),
    ("editor.highlight_selection", "0", "off"),
];

/// [`normalize`] + 값 별칭([`VALUE_ALIASES`]) — 키를 아는 자리(파일 읽기 · 설정 쓰기)는 이것을 쓴다.
#[must_use]
pub fn normalize_entry(e: &Entry, raw: &str) -> Option<String> {
    let v = raw.trim();
    let aliased = VALUE_ALIASES
        .iter()
        .find(|(k, old, _)| *k == e.key && old.eq_ignore_ascii_case(v))
        .map_or(v, |(_, _, new)| *new);
    normalize(e.kind, aliased)
}

/// 값 검증 → 정규화된 저장 표현. 실패 = `None`.
#[must_use]
pub fn normalize(kind: SettingKind, raw: &str) -> Option<String> {
    let v = raw.trim();
    match kind {
        SettingKind::Choice(opts) => {
            let lower = v.to_ascii_lowercase();
            opts.iter()
                .find(|(o, _)| *o == lower)
                .map(|(o, _)| (*o).to_string())
        }
        SettingKind::Lang => {
            if v.trim().eq_ignore_ascii_case(LANG_SYSTEM) {
                Some(LANG_SYSTEM.to_string())
            } else {
                Lang::from_code(v).map(|l| l.code().to_string())
            }
        }
        SettingKind::Int { min, max } => {
            let n: i64 = v.parse().ok()?;
            (min..=max).contains(&n).then(|| n.to_string())
        }
        SettingKind::Size { min, max } => {
            let (n, unit) = parse_size(v)?;
            let px = if unit == "pt" { n * 96.0 / 72.0 } else { n };
            if !(min as f32..=max as f32).contains(&px) {
                return None;
            }
            let num = if (n.fract()).abs() < 1e-6 {
                format!("{}", n as i64)
            } else {
                format!("{n}")
            };
            Some(if unit == "pt" {
                format!("{num}pt")
            } else {
                num
            })
        }
        SettingKind::Bool => match v.to_ascii_lowercase().as_str() {
            "on" | "true" | "1" | "yes" => Some("on".into()),
            "off" | "false" | "0" | "no" => Some("off".into()),
            _ => None,
        },
        SettingKind::Text => Some(v.to_string()),
        SettingKind::Position => {
            let lower = v.to_ascii_lowercase();
            POSITIONS
                .iter()
                .find(|p| **p == lower)
                .map(|p| (*p).to_string())
        }
    }
}

/// `13` · `13px` · `10pt` → (수치, 단위 `px`|`pt`). 모르는 형식 = None.
#[must_use]
pub fn parse_size(v: &str) -> Option<(f32, &'static str)> {
    let t = v.trim().to_ascii_lowercase();
    let (num, unit) = if let Some(n) = t.strip_suffix("pt") {
        (n.trim(), "pt")
    } else if let Some(n) = t.strip_suffix("px") {
        (n.trim(), "px")
    } else {
        (t.as_str(), "px")
    };
    let n: f32 = num.parse().ok()?;
    (n.is_finite() && n >= 0.0).then_some((n, unit))
}

/// 글꼴 크기 값 → px(`10pt` = 13.33px). 형식이 틀리면 None.
#[must_use]
pub fn size_px(v: &str) -> Option<f32> {
    let (n, unit) = parse_size(v)?;
    Some(if unit == "pt" { n * 96.0 / 72.0 } else { n })
}

// ────────────────────────────────────────────────────────────── 설정 값

/// `set` 실패 사유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetError {
    UnknownKey(String),
    /// (키, 입력값, 허용 값 설명)
    InvalidValue(String, String, String),
}

impl std::fmt::Display for SetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SetError::UnknownKey(k) => write!(f, "{}", nsql_i18n::tf(Msg::CfgUnknownKey, &[k])),
            SetError::InvalidValue(k, v, a) => {
                write!(f, "{}", nsql_i18n::tf(Msg::CfgInvalidValue, &[k, v, a]))
            }
        }
    }
}

impl std::error::Error for SetError {}

/// 설정 값 집합 + 파일. **파일에는 기본값과 다른 값만** 쓴다.
#[derive(Debug)]
pub struct Settings {
    path: PathBuf,
    /// 사용자가 바꾼 값(정규화 완료 · 기본값과 다른 것만).
    values: BTreeMap<String, String>,
    /// 레지스트리에 없는 키(보존 재방출).
    unknown: Vec<(String, String)>,
    /// ★ 런타임 덮어쓰기 층(148차 · 확장 · 사용자 10-27 "기본 설정을 바꿀 수 있되 본 프로그램에 영향 X"): 키 → (소유자 = 확장 id, 정규화 값).
    ///   [`Settings::get`]이 먼저 보고, 파일에는 저장되지 않으며 소유자가 꺼지면 [`Settings::clear_overlay`]로 통째로 사라진다(자동 원복).
    overlay: BTreeMap<String, (String, String)>,
}

impl Settings {
    /// 그리드 컬럼 최대 폭(글자 수) — 자동이면 [`COL_MAX_AUTO_CHARS`] · 직접이면 `grid.col_max_chars`.
    #[must_use]
    pub fn grid_col_max_chars(&self) -> i64 {
        if self.get("grid.col_max_mode") == Some("manual") {
            self.int("grid.col_max_chars").max(1)
        } else {
            COL_MAX_AUTO_CHARS
        }
    }

    /// 기본 폴더의 `settings.conf`. 폴더를 알 수 없으면 오류(파일이 없는 것은 오류가 아니다 — 전부 기본값).
    pub fn open_default() -> io::Result<Settings> {
        let dir =
            config_dir().ok_or_else(|| io::Error::other(nsql_i18n::t(Msg::CfgNoConfigDir)))?;
        Ok(Self::open(dir.join(FILE_NAME)))
    }

    /// 지정 파일. 없거나 손상이어도 실패하지 않는다(손상 값은 기본값으로 · 파일은 건드리지 않음).
    #[must_use]
    pub fn open(path: PathBuf) -> Settings {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        Self::from_text(path, &text)
    }

    /// 파일 없이 본문으로(시험 · 격리 인스턴스 — 저장은 `path`로).
    #[must_use]
    pub fn from_text(path: PathBuf, text: &str) -> Settings {
        let doc = nexa_conf::parse(text);
        let mut s = Settings {
            path,
            values: BTreeMap::new(),
            unknown: Vec::new(),
            overlay: BTreeMap::new(),
        };
        let mut seen: Vec<String> = Vec::new();
        for (k, v) in doc.pairs {
            match entry(&k) {
                Some(e) => {
                    seen.push(k.clone());
                    if let Some(n) = normalize_entry(e, &v) {
                        // 옛 기본값 그대로 저장돼 있던 값은 "기본값 유지"로 본다(기본값이 바뀌면 따라간다).
                        let old_default =
                            OLD_DEFAULTS.iter().any(|(key, old)| *key == k && *old == n);
                        let def = default_of(e.key).unwrap_or(e.default);
                        if n != def && !old_default {
                            s.values.insert(k, n);
                        }
                    }
                    // 손상 값 = 기본값(fail-soft) · 저장 시 그 줄은 사라진다.
                }
                None => s.unknown.push((k, v)),
            }
        }
        s.migrate_explorer_refresh();
        s.migrate_result_tabbar();
        s.migrate_indent_from_tab();
        s.migrate_renamed(&seen);
        s
    }

    /// 옛 `format.indent_from_tab`(09-29 폐기): **꺼져** 있었으면 설정값을 쓰던 사용자 — 단위·폭이 저장돼 있지 않으면 옛 기본
    /// (`tab`·`4`)을 명시해 동작을 지킨다. 켜짐/없음 = 새 기본(활성 탭 설정)과 같다. 옛 줄은 다음 저장 때 사라진다.
    fn migrate_indent_from_tab(&mut self) {
        let old = self
            .unknown
            .iter()
            .find(|(k, _)| k == "format.indent_from_tab")
            .map(|(_, v)| v.clone());
        self.unknown.retain(|(k, _)| k != "format.indent_from_tab");
        if old.as_deref().is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "off" | "false" | "0"
            )
        }) {
            self.values
                .entry("format.indent".into())
                .or_insert_with(|| "tab".into());
            self.values
                .entry("format.indent_width".into())
                .or_insert_with(|| "4".into());
        }
    }

    /// [`RENAMED`] 표대로 옛 키의 값을 새 키로 옮긴다(새 키를 이미 정했으면 옛 값은 버림 · 옛 줄은 다음 저장 때 사라진다).
    /// [`RESCALED`] 표의 키는 **배수를 곱해**(초 → ms) 옮긴다 — 옛 기본값(예 `ui.toast_secs=3`)은 새 기본값(`3000`)과 같아 줄이 남지 않는다.
    fn migrate_renamed(&mut self, seen: &[String]) {
        let renamed = RENAMED.iter().map(|(o, n)| (*o, *n, 1));
        let rescaled = RESCALED.iter().copied();
        for (old, new, k) in renamed.chain(rescaled) {
            let Some(pos) = self.unknown.iter().position(|(key, _)| key == old) else {
                continue;
            };
            let (_, v) = self.unknown.remove(pos);
            // ★ 새 키가 아직 등재되지 않은 동적 키(확장 설정 · 149차)면 새 이름으로 `unknown`에 보관 → 등재 뒤 `adopt_unknown`이 올린다(종전엔 버렸다).
            let Some(e) = entry(new) else {
                self.unknown.push((new.to_string(), v));
                continue;
            };
            // 새 키가 파일에 있으면(기본값과 같아 values에 없어도) 사용자가 이미 정한 것 — 옛 값은 버린다.
            if self.values.contains_key(new) || seen.iter().any(|key| key == new) {
                continue;
            }
            let v = if k == 1 { v } else { scale_raw(&v, k) };
            if let Some(n) = normalize_entry(e, &v) {
                let def = default_of(e.key).unwrap_or(e.default);
                if n != def {
                    self.values.insert(new.to_string(), n);
                }
            }
        }
    }

    /// 옛 `grid.result_tabbar = always`(선택 상자) → `grid.result_tabbar_single = on`(스위치 · 사용자 09-21). `auto`는 새 기본값(off)과
    /// 같아 옮길 것이 없다. 옛 줄은 다음 저장 때 사라진다 · 새 키를 이미 정했으면 건드리지 않는다.
    fn migrate_result_tabbar(&mut self) {
        let old = self
            .unknown
            .iter()
            .find(|(k, _)| k == "grid.result_tabbar")
            .map(|(_, v)| v.clone());
        self.unknown.retain(|(k, _)| k != "grid.result_tabbar");
        if old
            .as_deref()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("always"))
            && !self.values.contains_key("grid.result_tabbar_single")
        {
            self.values
                .insert("grid.result_tabbar_single".into(), "on".into());
        }
    }

    /// 옛 `explorer.auto_refresh`/`explorer.refresh_secs`(배선된 적 없는 키) → `meta.refresh_secs`(docs/57 §2-5): 자동 갱신을
    /// **켜 둔** 사용자만 그 주기를 옮긴다(꺼짐은 옛 기본값이라 저장돼 있지 않다 → 새 기본 300초). 옛 줄은 다음 저장 때 사라진다.
    fn migrate_explorer_refresh(&mut self) {
        let take = |u: &mut Vec<(String, String)>, key: &str| {
            let v = u.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
            u.retain(|(k, _)| k != key);
            v
        };
        let on = take(&mut self.unknown, "explorer.auto_refresh");
        let secs = take(&mut self.unknown, "explorer.refresh_secs");
        if on.as_deref().is_some_and(|v| v.eq_ignore_ascii_case("on"))
            && !self.values.contains_key("meta.refresh_secs")
        {
            if let Some(n) = secs.and_then(|v| v.trim().parse::<u32>().ok()) {
                if n != 300 {
                    self.values
                        .insert("meta.refresh_secs".into(), n.clamp(0, 3600).to_string());
                }
            }
        }
    }

    /// 파일 경로.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 현재 값(사용자 값 → 기본값). 모르는 키는 `None`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        let key = canonical_key(key);
        let e = entry(key)?;
        if let Some((_, v)) = self.overlay.get(key) {
            return Some(v.as_str());
        }
        let def = default_of(e.key).unwrap_or(e.default);
        Some(self.values.get(key).map_or(def, String::as_str))
    }

    /// ★ 덮어쓰기 층에 넣는다(148차 · 확장 `nx_setting_set`): [`Settings::set`]과 같은 검증(모르는 키 · 읽기 전용 · 값 형식) · 저장하지 않는다 ·
    ///   반환 = 실효 값이 바뀌었는가(같으면 false · 호스트는 그때만 재적용).
    pub fn set_overlay(&mut self, key: &str, raw: &str, owner: &str) -> Result<bool, SetError> {
        let key = canonical_key(key);
        let e = entry(key).ok_or_else(|| SetError::UnknownKey(key.to_string()))?;
        if is_info(key) {
            return Err(SetError::InvalidValue(
                key.to_string(),
                raw.to_string(),
                "read-only".to_string(),
            ));
        }
        let n = normalize_entry(e, raw).ok_or_else(|| {
            SetError::InvalidValue(key.to_string(), raw.to_string(), allowed(e.kind))
        })?;
        let before = self.get(key).map(str::to_string);
        self.overlay
            .insert(key.to_string(), (owner.to_string(), n.clone()));
        Ok(before.as_deref() != Some(n.as_str()))
    }

    /// ★ 동적 등재 뒤 호출(확장 메타 `settings` · 146차 · 148차 V1 결함 A): 파일을 읽을 때 미등록이라 `unknown`에 머물던 키가 지금은 등재돼
    ///   있으면 검증해 값으로 승격(기본값과 같으면 생략 · 손상 값은 버림) → 승격한 키 목록. 종전엔 재기동 때 동적 키 값이 기본값으로 보였다.
    pub fn adopt_unknown(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        let mut keep = Vec::new();
        for (k, v) in std::mem::take(&mut self.unknown) {
            let ck = canonical_key(&k);
            match entry(ck) {
                Some(e) => {
                    if let Some(n) = normalize_entry(e, &v) {
                        if n != default_of(e.key).unwrap_or(e.default) {
                            self.values.insert(e.key.to_string(), n);
                        }
                        out.push(e.key.to_string());
                    }
                }
                None => keep.push((k, v)),
            }
        }
        self.unknown = keep;
        out
    }

    /// 소유자의 덮어쓰기를 전부 걷는다 → 걷힌 키 목록(호스트가 그 키들을 재적용).
    pub fn clear_overlay(&mut self, owner: &str) -> Vec<String> {
        let keys: Vec<String> = self
            .overlay
            .iter()
            .filter(|(_, (o, _))| o == owner)
            .map(|(k, _)| k.clone())
            .collect();
        for k in &keys {
            self.overlay.remove(k);
        }
        keys
    }

    /// 덮어쓰기 소유자 목록(중복 없이).
    #[must_use]
    pub fn overlay_owners(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (o, _) in self.overlay.values() {
            if !out.contains(o) {
                out.push(o.clone());
            }
        }
        out
    }

    /// 소유자의 덮어쓰기 (키, 값) 목록.
    #[must_use]
    pub fn overlay_of(&self, owner: &str) -> Vec<(String, String)> {
        self.overlay
            .iter()
            .filter(|(_, (o, _))| o == owner)
            .map(|(k, (_, v))| (k.clone(), v.clone()))
            .collect()
    }

    /// 현재 값을 **물은 키의 단위로**: 단위가 바뀐 옛 키([`RESCALED`] · `ui.toast_secs`)면 새 값을 배수로 나눈 문자열(`"3000"` → `"3"` ·
    /// `"2500"` → `"2.5"`) · 그 밖에는 [`Settings::get`]과 같다. CLI `config get`이 쓴다(옛 스크립트가 옛 단위로 읽어도 뜻이 같게).
    #[must_use]
    pub fn get_as(&self, key: &str) -> Option<String> {
        let v = self.get(key)?;
        Some(match alias_scale(key) {
            Some((_, k)) => unscale_value(v, k),
            None => v.to_string(),
        })
    }

    /// 사용자가 바꾼 값인가(기본값과 다른가) — VS Code의 "Modified" 표시에 해당.
    #[must_use]
    pub fn is_modified(&self, key: &str) -> bool {
        let key = canonical_key(key);
        self.values.contains_key(key)
    }

    /// 검증 후 설정(메모리). 기본값과 같으면 사용자 값을 지운다. 단위가 바뀐 옛 키([`RESCALED`])로 오면 **옛 단위로 해석**해
    /// 배수를 곱한다(`set ui.toast_secs 2.5` = `ui.toast_ms 2500`).
    pub fn set(&mut self, key: &str, raw: &str) -> Result<String, SetError> {
        let scaled;
        let raw = match alias_scale(key) {
            Some((_, k)) => {
                scaled = scale_raw(raw, k);
                scaled.as_str()
            }
            None => raw,
        };
        let key = canonical_key(key);
        let e = entry(key).ok_or_else(|| SetError::UnknownKey(key.to_string()))?;
        if is_info(key) {
            // 읽기 전용 정보 — 저장하지 않는다.
            return Err(SetError::InvalidValue(
                key.to_string(),
                raw.to_string(),
                "read-only".to_string(),
            ));
        }
        if is_pending(key) {
            // 구현 전 설정 — 기본값에서 바꿀 수 없다(설정 파일·CLI `config set`도).
            return Err(SetError::InvalidValue(
                key.to_string(),
                raw.to_string(),
                "not available yet".to_string(),
            ));
        }
        let n = normalize_entry(e, raw).ok_or_else(|| {
            SetError::InvalidValue(key.to_string(), raw.to_string(), allowed(e.kind))
        })?;
        // 기본값과 같으면 줄을 지운다. 화면 언어는 기본값이 `system`(OS를 따름)이라 `ko`·`en`을 고르면 OS 언어와 같아도
        // 저장된다 — 나중에 OS 언어를 바꿔도 앱은 고른 언어로 남는다(`system`을 고르거나 `reset` = 다시 OS를 따름).
        if n == default_of(e.key).unwrap_or(e.default) {
            self.values.remove(key);
        } else {
            self.values.insert(key.to_string(), n.clone());
        }
        Ok(n)
    }

    /// 기본값으로(메모리).
    pub fn reset(&mut self, key: &str) -> Result<&'static str, SetError> {
        let key = canonical_key(key);
        let e = entry(key).ok_or_else(|| SetError::UnknownKey(key.to_string()))?;
        self.values.remove(key);
        Ok(default_of(e.key).unwrap_or(e.default))
    }

    /// 원자적 저장(폴더가 없으면 만든다). 내용 = 변경분 + 모르는 키.
    pub fn save(&self) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let known: Vec<(&str, &str)> = self
            .values
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        nexa_conf::write_atomic(&self.path, &nexa_conf::serialize(&known, &self.unknown))
    }

    // ── 타입 있는 접근자(자주 쓰는 키)

    #[must_use]
    pub fn lang(&self) -> Lang {
        // `system`(기본) = OS 표시 언어(지원 언어일 때 · 그 밖은 영어) · 그 밖 = 고른 언어.
        match self.get("ui.lang") {
            Some(v) if v != LANG_SYSTEM => Lang::from_code(v).unwrap_or_default(),
            _ => nsql_i18n::system_lang(),
        }
    }

    #[must_use]
    pub fn theme_mode(&self) -> ThemeMode {
        self.get("ui.theme")
            .and_then(ThemeMode::parse)
            .unwrap_or_default()
    }

    /// on/off 설정 — **실효 값**([`Settings::effective`] · 부하원 키는 `perf.mode` 프리셋을 따른다 · 09-16 T-90a).
    /// 파일 값(사용자/기본)만 보려면 [`Settings::get`].
    #[must_use]
    pub fn flag(&self, key: &str) -> bool {
        self.effective_flag(key)
    }

    /// 글꼴 크기(px) — `Size` 항목(`13` · `13px` · `10pt`) · 틀리면 레지스트리 기본.
    #[must_use]
    pub fn font_px(&self, key: &str) -> f32 {
        self.get(key)
            .and_then(size_px)
            .or_else(|| entry(key).and_then(|e| size_px(e.default)))
            .unwrap_or(0.0)
    }

    /// 정수 설정(레지스트리 기본값 보장 → 실패 없음) — **실효 값**([`Settings::effective`] · 부하원 키는 `perf.mode` 프리셋을 따른다).
    #[must_use]
    pub fn int(&self, key: &str) -> i64 {
        self.effective_int(key)
    }

    /// 전 항목 (키, 현재 값, 변경 여부) — `config list`·설정 화면.
    #[must_use]
    pub fn list(&self) -> Vec<(&'static Entry, &str, bool)> {
        REGISTRY
            .iter()
            .chain(dynamic_entries())
            .map(|e| {
                (
                    e,
                    self.values
                        .get(e.key)
                        .map_or(default_of(e.key).unwrap_or(e.default), String::as_str),
                    self.values.contains_key(e.key),
                )
            })
            .collect()
    }

    /// 노출 항목만(설정 화면 · `config list`) — 비노출([`is_hidden`])은 `config list all`로만.
    pub fn list_visible(&self) -> Vec<(&'static Entry, &str, bool)> {
        self.list()
            .into_iter()
            .filter(|(e, _, _)| !is_hidden(e.key))
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    /// T-186(12-29): 레지스트리의 **모든 분류**가 `CATEGORY_TREE`에 있다 — 빠지면 설정 창 트리로는 닿지 않고(검색으로만)
    /// `config list`에서 그룹 없이 맨 끝에 나온다(`CatFetch`가 10-09 신설 뒤 그렇게 남아 있었다).
    #[test]
    fn every_category_is_in_the_tree() {
        let mut missing: Vec<String> = Vec::new();
        for e in REGISTRY {
            if group_of(e.cat).is_none() {
                let name = format!("{:?}", e.cat);
                if !missing.contains(&name) {
                    missing.push(name);
                }
            }
        }
        assert!(missing.is_empty(), "트리에 없는 분류: {missing:?}");
        assert_eq!(group_of(Msg::CatFetch), Some(Msg::GrpDataEditor));
        // 한 분류는 트리에 한 번만.
        let mut seen: Vec<Msg> = Vec::new();
        for (_, cats) in CATEGORY_TREE {
            for c in *cats {
                assert!(!seen.contains(c), "트리에 두 번: {c:?}");
                seen.push(*c);
            }
        }
    }

    /// T-186(12-29): `locked_by` = 조건을 못 채운 첫 조상 키 · `locked_by_chain`과 늘 같은 판정(구현 전 잠금만 예외 = None).
    #[test]
    fn locked_by_names_the_blocking_parent() {
        let vals = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| -> String {
                pairs
                    .iter()
                    .find(|(pk, _)| *pk == k)
                    .map(|(_, v)| (*v).to_string())
                    .unwrap_or_else(|| entry(k).map(|e| e.default.to_string()).unwrap_or_default())
            }
        };
        // 직접 부모가 막음.
        let v = vals(&[("oracle.driver", "oci"), ("oracle.client_mode", "auto")]);
        assert_eq!(
            locked_by("oracle.client_dir", &v),
            Some("oracle.client_mode")
        );
        // 부모는 조건을 채웠지만 조상이 막음 = 조상 키.
        let v = vals(&[("oracle.driver", "thin"), ("oracle.client_mode", "manual")]);
        assert_eq!(locked_by("oracle.client_dir", &v), Some("oracle.driver"));
        // 안 잠김 · 종속 없는 키.
        let v = vals(&[("oracle.driver", "oci"), ("oracle.client_mode", "manual")]);
        assert_eq!(locked_by("oracle.client_dir", &v), None);
        assert_eq!(locked_by("ui.lang", &v), None);
        // 표 전체: 두 함수의 판정이 같다(기본값 · 전부 off 두 벌).
        for all_off in [false, true] {
            let v = move |k: &str| -> String {
                if all_off {
                    "off".to_string()
                } else {
                    entry(k).map(|e| e.default.to_string()).unwrap_or_default()
                }
            };
            for (child, _, _) in DEPENDS {
                if is_pending(child) {
                    continue;
                }
                assert_eq!(
                    locked_by(child, &v).is_some(),
                    locked_by_chain(child, &v),
                    "{child} (all_off={all_off})"
                );
            }
        }
    }

    /// ★ 145차(10-27): 종속 표 건전성 — 자식·부모 키가 레지스트리에 있다 · 자식은 한 번만 · 자기 자신/순환 없음(깊이 8 안에 끝) ·
    /// `intel.alias_style`은 `intel.insert_alias`가 꺼지면 잠기고 `intel.enabled`가 꺼지면 사슬로도 잠긴다 · `Ne` 조건.
    #[test]
    fn depends_table_is_sound_and_locks_alias_style() {
        use std::collections::HashSet;
        let keys: HashSet<&str> = super::REGISTRY.iter().map(|e| e.key).collect();
        let mut seen: HashSet<&str> = HashSet::new();
        for (child, parent, _) in super::DEPENDS {
            assert!(keys.contains(child), "없는 자식 키 {child}");
            assert!(keys.contains(parent), "없는 부모 키 {parent}");
            assert_ne!(child, parent, "자기 자신 {child}");
            assert!(seen.insert(child), "자식 중복 {child}");
            // 순환 없음: 부모를 8번 안에 끝까지 따라간다.
            let mut cur = *child;
            let mut n = 0;
            while let Some((p, _)) = super::dependency(cur) {
                n += 1;
                assert!(n <= 8, "순환 또는 너무 깊은 사슬 {child}");
                cur = p;
            }
        }
        let locked = |key: &str, vals: &[(&str, &str)]| {
            super::locked_by_chain(key, &|k| {
                vals.iter()
                    .find(|(n, _)| *n == k)
                    .map_or("on".to_string(), |(_, v)| (*v).to_string())
            })
        };
        // 사용자 결정(10-27): `intel.alias_style`·`alias_upper`는 Generate SQL·CLI도 쓰는 공용 키 → 종속 등재 안 함.
        assert!(super::dependency("intel.alias_style").is_none());
        assert!(super::dependency("intel.alias_upper").is_none());
        assert!(locked("intel.insert_alias", &[("intel.enabled", "off")]));
        assert!(
            locked("intel.delay_ms", &[("intel.enabled", "off")]),
            "사슬 잠금"
        );
        assert!(locked(
            "intel.delay_ms",
            &[("intel.auto_activation", "off")]
        ));
        // 부정 조건은 사슬을 끊는다: 기록 자체가 꺼졌을 때 쓰이는 `tabs.close_select`는 열려 있다.
        assert!(!locked(
            "tabs.close_select",
            &[("tabs.history", "off"), ("tabs.close_use_history", "off")]
        ));
        assert!(locked(
            "tabs.close_select",
            &[("tabs.close_use_history", "on")]
        ));
        assert!(locked("ui.toast_alpha", &[("ui.toast_ms", "0")]));
        assert!(!locked("ui.toast_alpha", &[("ui.toast_ms", "3000")]));
        assert!(locked(
            "explorer.mssql_system_dbs",
            &[("explorer.mssql_tree", "schema")]
        ));
        assert!(
            locked(
                "ext.sqlfmt_kiros33.dup_alias",
                &[("extensions.enabled", "off")]
            ),
            "사슬"
        );
        assert!(locked(
            "editor.whitespace_color",
            &[("editor.whitespace", "none")]
        ));
        assert!(!locked(
            "editor.whitespace_color",
            &[("editor.whitespace", "all")]
        ));
        assert!(locked(
            "grid.refetch_confirm",
            &[("grid.refetch_mode", "offset")]
        ));
        assert!(locked("outline.sort", &[("intel.enabled", "off")]));
    }

    use super::*;

    /// 옛 `format.indent_from_tab` 폐기(09-29): 꺼져 있던 사용자는 옛 기본(tab·4)을 명시 · 켜짐/없음 = 새 기본(활성 탭 설정) · 옛 줄은 사라진다.
    #[test]
    fn indent_from_tab_is_retired_with_migration() {
        let _t = tmp("ift-off");
        let s = Settings::from_text(_t.file(), "format.indent_from_tab=off\n");
        assert_eq!(s.get("format.indent"), Some("tab"));
        assert_eq!(s.get("format.indent_width"), Some("4"));
        assert!(s.unknown.is_empty(), "{:?}", s.unknown);
        let _t = tmp("ift-off2");
        let s = Settings::from_text(
            _t.file(),
            "format.indent_from_tab=off\nformat.indent=space\nformat.indent_width=2\n",
        );
        assert_eq!(s.get("format.indent"), Some("space"));
        assert_eq!(s.get("format.indent_width"), Some("2"));
        let _t = tmp("ift-on");
        let s = Settings::from_text(_t.file(), "format.indent_from_tab=on\n");
        assert_eq!(s.get("format.indent"), Some("editor"));
        assert_eq!(s.get("format.indent_width"), Some("editor"));
        assert!(s.unknown.is_empty(), "{:?}", s.unknown);
    }

    /// 키 이름 바꿈(09-28 · docs/94 §6): 옛 줄 → 새 키(기본값이면 값 없음) · 새 키가 있으면 옛 값은 버림 · 옛 줄은 unknown에 남지 않는다 · `canonical_key`.
    #[test]
    fn renamed_keys_migrate_from_old_lines() {
        let _t = tmp("renamed");
        let s = Settings::from_text(
            _t.file(),
            "ui.ime_hint=off\nui.ime_hint_watch=off\neditor.tab_line_scratch=#112233\nlicense.gates_dev=on\n",
        );
        assert_eq!(s.get("input.ime_hint"), Some("off"));
        assert_eq!(s.get("input.ime_hint_watch"), Some("off"));
        assert_eq!(s.get("editor.tab_line_unsaved"), Some("#112233"));
        assert_eq!(s.get("license.gates"), Some("on"));
        assert!(
            s.unknown.is_empty(),
            "옛 줄은 옮기고 지운다: {:?}",
            s.unknown
        );
        // 새 키를 이미 정했으면 옛 값은 버린다.
        let _t = tmp("renamed2");
        let s = Settings::from_text(_t.file(), "ui.ime_hint=off\ninput.ime_hint=on\n");
        assert_eq!(s.get("input.ime_hint"), Some("on"));
        assert_eq!(canonical_key("ui.ime_hint"), "input.ime_hint");
        assert_eq!(
            s.get("ui.ime_hint"),
            Some("on"),
            "옛 키로 읽어도 새 키(CLI 호환)"
        );
        assert!(
            !s.is_modified("ui.ime_hint"),
            "기본값과 같으면 변경 아님(옛 키도 새 키로 판정)"
        );
        assert_eq!(canonical_key("ui.lang"), "ui.lang");
        let pairs = RENAMED
            .iter()
            .map(|(o, n)| (*o, *n))
            .chain(RESCALED.iter().map(|(o, n, _)| (*o, *n)));
        for (old, new) in pairs {
            assert!(
                entry(old).is_none(),
                "옛 키가 레지스트리에 남아 있다: {old}"
            );
            // 149차: 새 키가 확장의 동적 설정(`ext.*` · 런타임 등재)이면 컴파일 때는 없다 — 로드 때 unknown에 보관 → adopt_unknown.
            assert!(
                entry(new).is_some() || new.starts_with("ext."),
                "새 키가 레지스트리에 없다: {new}"
            );
            assert_eq!(canonical_key(old), new);
        }
    }

    /// ★ 단위 변환 이주(09-30 · docs/94 §6-5): 옛 초 줄 → 새 ms 키(×배수) · 옛 기본값은 새 기본값과 같아 줄이 없어짐 · 새 키가 있으면
    /// 옛 값 버림 · 소수 옛 값 · `get_as`/`set`은 옛 키를 옛 단위로 · 표의 배수는 새 기본값 = 옛 기본값 × 배수와 맞는지(회귀 방지).
    #[test]
    fn rescaled_keys_migrate_with_unit() {
        let _t = tmp("rescaled1");
        let s = Settings::from_text(
            _t.file(),
            "ui.toast_secs=5\nprobe.timeout=2.5\nrun.toast_hide_secs=5\nproject.autosave_change_secs=30\nmeta.refresh_idle_secs=0\nexplorer.typeahead_timeout=1500\n",
        );
        assert_eq!(s.get("ui.toast_ms"), Some("5000"));
        assert_eq!(s.get("probe.timeout_ms"), Some("2500"), "소수 초도 ms로");
        assert!(
            !s.is_modified("run.toast_hide_ms"),
            "옛 기본값 5초 = 새 기본값 5000 → 변경 아님"
        );
        assert_eq!(s.get("project.autosave_change_ms"), Some("30000"));
        assert_eq!(s.get("meta.refresh_idle_ms"), Some("0"));
        assert_eq!(
            s.get("explorer.typeahead_timeout_ms"),
            Some("1500"),
            "접미만 붙은 키는 값 그대로"
        );
        assert!(
            s.unknown.is_empty(),
            "옛 줄은 옮기고 지운다: {:?}",
            s.unknown
        );
        // 옛 키로 읽기 = 옛 단위 · 새 키로 읽기 = 새 단위.
        assert_eq!(s.get_as("ui.toast_secs").as_deref(), Some("5"));
        assert_eq!(s.get_as("probe.timeout").as_deref(), Some("2.5"));
        assert_eq!(s.get_as("ui.toast_ms").as_deref(), Some("5000"));
        assert_eq!(
            s.get("ui.toast_secs"),
            Some("5000"),
            "`get`은 늘 새 단위(옛 키 = 별칭)"
        );
        // 새 키를 이미 정했으면 옛 값은 버린다.
        let _t = tmp("rescaled2");
        let s = Settings::from_text(_t.file(), "ui.toast_secs=5\nui.toast_ms=1200\n");
        assert_eq!(s.get("ui.toast_ms"), Some("1200"));
        // 옛 키로 set = 옛 단위 해석 · 범위 검증은 새 단위로.
        let _t = tmp("rescaled3");
        let mut s = Settings::from_text(_t.file(), "");
        assert_eq!(s.set("ui.toast_secs", "2.5").unwrap(), "2500");
        assert_eq!(s.get("ui.toast_ms"), Some("2500"));
        assert_eq!(s.set("ui.toast_secs", "3").unwrap(), "3000");
        assert!(
            !s.is_modified("ui.toast_ms"),
            "기본값(3초)으로 돌아오면 줄 없음"
        );
        assert!(s.set("ui.toast_secs", "0.01").is_err(), "10 ms < 하한 100");
        assert_eq!(s.reset("probe.retry_delay").unwrap(), "10000");
        // 표의 배수 = 새 기본값 / 옛 기본값 검산(옛 기본값은 문서 기준: 5·2·10·3·5·10초).
        let old_defaults = [
            ("meta.refresh_idle_secs", 5),
            ("probe.timeout", 2),
            ("probe.retry_delay", 10),
            ("ui.toast_secs", 3),
            ("run.toast_hide_secs", 5),
            ("project.autosave_change_secs", 10),
        ];
        for (old, new, k) in RESCALED {
            let od = old_defaults
                .iter()
                .find(|(o, _)| o == old)
                .map(|(_, d)| *d)
                .unwrap_or_else(|| panic!("RESCALED에 옛 기본값 표가 없는 키: {old}"));
            let nd: i64 = entry(new).unwrap().default.parse().unwrap();
            assert_eq!(nd, od * k, "{new} 기본값 = 옛 기본값 × 배수");
            assert!(new.ends_with("_ms"), "새 키는 단위 접미: {new}");
        }
        assert_eq!(alias_scale("ui.toast_ms"), None);
        assert_eq!(unscale_value("2500", 1000), "2.5");
        assert_eq!(unscale_value("2", 1000), "0.002");
        assert_eq!(scale_raw(" 1.2345 ", 1000), "1235");
        assert_eq!(scale_raw("abc", 1000), "abc");
    }

    /// 고급 설정 표(09-28): 전부 존재하는 키 · 중복 없음 · DBMS 그룹은 표 없이도 고급 · 자주 쓰는 키는 기본 표시.
    #[test]
    fn advanced_keys_exist() {
        for k in ADVANCED {
            assert!(entry(k).is_some(), "ADVANCED에 없는 키: {k}");
        }
        let mut seen = std::collections::HashSet::new();
        for k in ADVANCED {
            assert!(seen.insert(*k), "ADVANCED 중복: {k}");
        }
        assert!(is_advanced("oracle.client_mode"), "DBMS 종속 = 고급");
        assert!(is_advanced("window.main_size"), "HIDDEN = 고급");
        assert!(is_advanced("search.threads"));
        for k in [
            "ui.lang",
            "ui.theme",
            "editor.font_size",
            "grid.max_rows",
            "project.autosave",
            "project.autosave_secs",
            "session.autocommit",
            "session.idle_secs",
            "explorer.typeahead",
        ] {
            assert!(!is_advanced(k), "기본 표시여야 한다: {k}");
        }
    }

    /// 표시 순서(09-28 "세션 관련 설정이 흩어지지 않게"): 같은 카테고리 안에서 키 접두끼리 모이고 · 카테고리는 트리 순 · 모르는 키는 맨 뒤.
    /// ★ T-250(78 §3-3 · D-488): 외부 변경 8 · 파일 검색 7은 자기 분류에 · 트리에서 큰 파일 바로 뒤 · '파일'에는 남지 않는다.
    #[test]
    fn external_changes_and_find_in_files_have_their_own_categories() {
        let cat = |k: &str| entry(k).map(|e| e.cat);
        for k in REGISTRY.iter().map(|e| e.key) {
            if k.starts_with("file.external_") {
                assert_eq!(cat(k), Some(Msg::CatExternalChanges), "{k}");
            }
            if k.starts_with("search.") {
                assert_eq!(cat(k), Some(Msg::CatFindInFiles), "{k}");
            }
        }
        assert_eq!(cat("file.last_dir"), Some(Msg::CatFiles));
        let cats: Vec<Msg> = CATEGORY_TREE
            .iter()
            .flat_map(|(_, c)| c.iter().copied())
            .collect();
        let at = |m: Msg| cats.iter().position(|c| *c == m);
        let large = at(Msg::CatLargeFiles).expect("large files");
        assert_eq!(at(Msg::CatExternalChanges), Some(large + 1));
        assert_eq!(at(Msg::CatFindInFiles), Some(large + 2));
    }

    #[test]
    fn display_order_groups_by_category_then_prefix() {
        let mut keys: Vec<&str> = REGISTRY
            .iter()
            .filter(|e| e.cat == Msg::CatSession)
            .map(|e| e.key)
            .collect();
        keys.sort_by_key(|k| display_order(k));
        // 접두가 한 번 바뀌면 다시 돌아오지 않는다(= 접두 묶음이 연속) — 뿌리끼리(종속 설정은 부모 아래로 간다 · T-186).
        let mut seen: Vec<&str> = Vec::new();
        for k in keys.iter().filter(|k| depend_depth(k) == 0) {
            let p = k.split('.').next().unwrap_or(k);
            if seen.last() != Some(&p) {
                assert!(!seen.contains(&p), "접두 {p}가 흩어졌다: {keys:?}");
                seen.push(p);
            }
        }
        assert!(
            display_order("log.max_lines") < display_order("session.autocommit"),
            "General 그룹 안 트리 순"
        );
        assert!(
            display_order("session.autocommit") < display_order("editor.font_size"),
            "그룹 순"
        );
        assert_eq!(display_order("nope").0, usize::MAX);
    }

    /// T-186: 분류마다 — 종속 설정은 같은 분류에 있는 부모 **바로 아래**(사이에 남의 키 0 · 부모보다 앞 0) · 순위는 겹치지 않는다 ·
    /// 부모가 다른 분류면 깊이 0. 판정 = 정렬한 목록에서 깊이 d 인 키의 바로 앞쪽 "깊이 d-1" 키가 그 부모.
    #[test]
    fn dependents_sit_right_under_their_parent() {
        let mut keys: Vec<&str> = REGISTRY.iter().map(|e| e.key).collect();
        keys.sort_by_key(|k| display_order(k));
        let mut uniq: Vec<_> = keys.iter().map(|k| display_order(k)).collect();
        uniq.dedup();
        assert_eq!(uniq.len(), keys.len(), "순서 열쇠가 겹친다");
        let mut nested = 0;
        for (i, k) in keys.iter().enumerate() {
            let cat = entry(k).map(|e| e.cat);
            let d = depend_depth(k);
            let parent = dependency(k)
                .map(|(p, _)| p)
                .filter(|p| *p != *k && entry(p).map(|e| e.cat) == cat);
            let Some(p) = parent else {
                assert_eq!(d, 0, "{k}: 같은 분류에 부모가 없으면 뿌리");
                continue;
            };
            assert!(d > 0, "{k}: 부모 {p} 아래여야 한다");
            nested += 1;
            // 앞으로 거슬러 가며 처음 만나는 "깊이 d-1" = 부모 · 그 사이는 전부 깊이 ≥ d(형제 · 그 자손).
            let above = keys[..i]
                .iter()
                .rev()
                .find(|x| depend_depth(x) < d)
                .copied();
            assert_eq!(above, Some(p), "{k}: 부모 {p} 바로 아래가 아니다");
            assert_eq!(depend_depth(p) + 1, d, "{k}");
        }
        assert!(
            nested > 100,
            "종속 설정이 거의 없다({nested}) — 표를 못 읽었다"
        );
    }

    /// 09-28 기본값: 서버 노드 연결 해제 = 항상 고르기(D-144) · 파일 검색 상한 = SSD 8 MB · 향상 모드 = HDD 2 MB · 옛 기본값이 파일에 있으면 새 기본값.
    #[test]
    fn defaults_disconnect_pick_and_search_limit() {
        let _t = tmp("d0928");
        let s = Settings::from_text(
            _t.file(),
            "explorer.disconnect_pick=auto\nsearch.max_file_kb=1024\n",
        );
        assert_eq!(s.get("explorer.disconnect_pick"), Some("always"));
        assert_eq!(s.get("search.max_file_kb"), Some("8192"));
        assert!(!s.is_modified("search.max_file_kb"));
        assert_eq!(perf::boost_value("search.max_file_kb"), Some("2048"));
        assert_eq!(
            default_of("license.gates"),
            Some("off"),
            "D-145 개인 사용 = 전 기능"
        );
        assert!(dependency("input.ime_hint_watch").is_some_and(|(p, _)| p == "input.ime_hint"));
        assert!(CATEGORY_TREE
            .iter()
            .any(|(_, cats)| cats.contains(&Msg::CatLargeFiles)));
        // T-250(09-29): 2차 rename은 옛 키로 읽어도 새 키로 통한다 · 새 분류에 접두가 옮겨 갔다.
        assert_eq!(canonical_key("conn.window_w"), "login.window_w");
        assert_eq!(canonical_key("sql.key_mode"), "grid.key_mode");
        assert_eq!(canonical_key("ui.fade_fast"), "ui.fade_fast_ms");
        assert_eq!(
            canonical_key("editor.tab_accent"),
            "editor.tab_accent_color"
        );
        assert!(entry("conn.window_w").is_none() && entry("login.window_w").is_some());
        assert_eq!(entry("tx.stale_min").map(|e| e.cat), Some(Msg::CatTxSafety));
        assert_eq!(
            entry("vars.persist").map(|e| e.cat),
            Some(Msg::CatScriptVars)
        );
        assert_eq!(
            entry("probe.enabled").map(|e| e.cat),
            Some(Msg::CatServerStatus)
        );
        assert_eq!(entry("run.toast").map(|e| e.cat), Some(Msg::CatRunCards));
        assert_eq!(
            entry("editor.undo_budget_mb").map(|e| e.cat),
            Some(Msg::CatUndo)
        );
        assert!(CATEGORY_TREE.iter().any(|(_, c)| c.contains(&Msg::CatUndo)));
        assert_eq!(
            entry("file.large_l1_mb").map(|e| e.cat),
            Some(Msg::CatLargeFiles)
        );
    }

    #[test]
    fn size_units() {
        assert_eq!(size_px("13"), Some(13.0));
        assert_eq!(size_px("13px"), Some(13.0));
        assert!((size_px("10pt").unwrap_or(0.0) - 13.333_333).abs() < 1e-3);
        assert_eq!(size_px("abc"), None);
        let k = SettingKind::Size { min: 8, max: 40 };
        assert_eq!(normalize(k, "10pt"), Some("10pt".into()));
        assert_eq!(normalize(k, "13px"), Some("13".into()));
        assert_eq!(normalize(k, "10.5pt"), Some("10.5pt".into()));
        assert_eq!(normalize(k, "99"), None);
    }

    /// 시험용 설정 폴더 가드(T-465 · 11-03): 만들 때 앞선 찌꺼기를 지우고 **끝날 때(패닉 포함) 폴더째 지운다**.
    struct Tmp(PathBuf);
    impl Tmp {
        fn file(&self) -> PathBuf {
            self.0.join(FILE_NAME)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("nsql-settings-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&d);
        Tmp(d)
    }

    #[test]
    fn defaults_english_and_system() {
        let _t = tmp("defaults");
        let s = Settings::open(_t.file());
        // 언어 기본값 = `system` → OS 표시 언어(지원 언어일 때) · 그 밖은 영어 — 시험 기기에 따라 en/ko.
        assert_eq!(s.lang(), nsql_i18n::system_lang());
        assert_eq!(s.get("ui.lang"), Some(LANG_SYSTEM));
        assert_eq!(s.theme_mode(), ThemeMode::System);
        assert_eq!(s.int("ui.font_size"), 15);
        assert!(!s.is_modified("ui.lang"));
        assert_eq!(s.get("nope"), None);
    }

    #[test]
    fn set_validates_and_saves_only_changes() {
        let _t = tmp("set");
        let p = _t.file();
        let mut s = Settings::open(p.clone());
        assert_eq!(s.set("ui.lang", "KO").unwrap(), "ko");
        assert_eq!(s.set("ui.theme", "Dark").unwrap(), "dark");
        assert!(matches!(
            s.set("ui.theme", "blue"),
            Err(SetError::InvalidValue(..))
        ));
        assert!(matches!(s.set("x.y", "1"), Err(SetError::UnknownKey(_))));
        assert!(matches!(
            s.set("ui.font_size", "99"),
            Err(SetError::InvalidValue(..))
        ));
        // 기본값으로 되돌리면 줄이 사라진다.
        s.set("ui.theme", "system").unwrap();
        s.save().unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("ui.lang=ko"), "{text}");
        assert!(!text.contains("ui.theme"), "{text}");
        let r = Settings::open(p);
        assert_eq!(r.lang(), Lang::Ko);
        assert_eq!(r.theme_mode(), ThemeMode::System);
        assert!(r.is_modified("ui.lang"));
    }

    /// 언어 기본값 = `system`(OS를 따름 · 10-04) — 사용자가 언어를 고르면(OS와 같아도) 저장돼 이긴다 · `system`/reset = 다시 OS를 따름.
    #[test]
    fn lang_follows_os_until_user_picks() {
        let _t = tmp("lang_os");
        let p = _t.file();
        let mut s = Settings::open(p.clone());
        let os = nsql_i18n::system_lang();
        assert!(
            !s.is_modified("ui.lang"),
            "처음 = OS를 따른다(저장된 값 없음)"
        );
        assert_eq!(s.set("ui.lang", os.code()).unwrap(), os.code());
        assert!(
            s.is_modified("ui.lang"),
            "OS와 같은 언어라도 고른 값은 저장"
        );
        s.save().unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains(&format!("ui.lang={}", os.code())), "{text}");
        assert_eq!(Settings::open(p).lang(), os, "저장된 언어를 그대로 읽는다");
        // `system`을 고르면 줄이 사라지고(기본값) 다시 OS를 따른다 · 대소문자 무관.
        assert_eq!(s.set("ui.lang", "System").unwrap(), LANG_SYSTEM);
        assert!(!s.is_modified("ui.lang"));
        assert_eq!(s.lang(), os);
        s.set("ui.lang", "ko").unwrap();
        assert_eq!(s.lang(), Lang::Ko);
        assert_eq!(s.reset("ui.lang").unwrap(), LANG_SYSTEM);
        assert!(!s.is_modified("ui.lang"), "reset = 다시 OS를 따른다");
        assert!(s.set("ui.lang", "xx").is_err());
        assert!(allowed(SettingKind::Lang).starts_with("system | "));
    }

    #[test]
    fn corrupt_value_falls_back_and_unknown_keys_survive() {
        let _t = tmp("corrupt");
        let p = _t.file();
        let s = Settings::from_text(
            p.clone(),
            "_schema=1\nui.theme=purple\nui.font_size=abc\nfuture.key=42\n",
        );
        assert_eq!(s.theme_mode(), ThemeMode::System);
        assert_eq!(s.int("ui.font_size"), 15);
        s.save().unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("future.key=42"), "{text}");
        assert!(!text.contains("purple"), "{text}");
    }

    #[test]
    fn theme_mode_resolution() {
        assert!(ThemeMode::System.is_dark(Some(true)));
        assert!(!ThemeMode::System.is_dark(Some(false)));
        assert!(ThemeMode::System.is_dark(None), "무선호 = 다크(기본 룩)");
        assert!(!ThemeMode::Light.is_dark(Some(true)));
        assert!(ThemeMode::Dark.is_dark(Some(false)));
        assert_eq!(ThemeMode::parse("AUTO"), Some(ThemeMode::System));
        assert_eq!(ThemeMode::System.next().next().next(), ThemeMode::System);
    }

    /// OS별 기본값도 자기 검증을 통과하고, 이 OS에서 `get`이 그 값을 돌려준다.
    #[test]
    fn os_defaults_are_valid_and_applied() {
        for (k, mac, linux) in OS_DEFAULTS {
            let e = entry(k).expect("OS 기본값 키는 레지스트리에 있어야 한다");
            for v in [*mac, *linux] {
                assert_eq!(normalize(e.kind, v).as_deref(), Some(v), "{k}: {v}");
            }
        }
        let s = Settings::open(std::env::temp_dir().join("nexa-os-defaults-none.conf"));
        assert_eq!(s.get("ui.text_hint"), default_of("ui.text_hint"));
        // ★ 앱이 읽는 길(`flag`/`int` = 실효값)도 OS 기본값이어야 한다 — 종전엔 `get`만 OS 값이고 실효값은 레지스트리 값이었다(10-20).
        for (k, _, _) in OS_DEFAULTS {
            assert_eq!(s.effective(k), default_of(k), "{k}: 실효값 = 이 OS 기본값");
        }
        // macOS·Linux = 보정 전부 끔(내장/CoreText 래스터 · Windows만 GDI 흉내 값 · 10-20).
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            assert_eq!(s.get("ui.text_hint"), Some("off"));
            assert_eq!(s.get("ui.text_snap"), Some("off"));
            assert_eq!(s.get("ui.text_weight"), Some("0"));
            assert_eq!(s.get("ui.text_contrast"), Some("100"));
        }
    }

    /// T-185: 설정 라벨 · 설명 길이의 **래칫** — 지금 값에서 더 길어지지 못하게 묶는다(글자 수 · 영/한 따로).
    /// 줄이면 상수를 낮춘다(올리지 않는다). 긴 설명의 수(`DESC_LONG` 글자 초과)도 같이 묶어 새 키가 긴 설명을 달고 들어오지 못하게 한다.
    #[test]
    fn label_and_desc_lengths_do_not_grow() {
        use nsql_i18n::{tr, Lang};
        const DESC_LONG: usize = 200;
        // 라벨 최대 · 설명 최대 · DESC_LONG 넘는 설명 수 — [영어, 한국어] · 2026-12-30 실측(영어 라벨 최대 = tx.idle_limit_min · 영어 설명 최대 = ai.approval).
        const LABEL_MAX: [usize; 2] = [78, 51];
        const DESC_MAX: [usize; 2] = [658, 376];
        const DESC_LONG_COUNT: [usize; 2] = [171, 12];
        for (col, lang) in [Lang::En, Lang::Ko].into_iter().enumerate() {
            let len = |m| tr(lang, m).chars().count();
            let label = REGISTRY.iter().map(|e| (len(e.label), e.key)).max();
            let desc = REGISTRY.iter().map(|e| (len(e.desc), e.key)).max();
            let long = REGISTRY.iter().filter(|e| len(e.desc) > DESC_LONG).count();
            let (label, desc) = (label.unwrap_or_default(), desc.unwrap_or_default());
            assert!(
                label.0 <= LABEL_MAX[col],
                "{lang:?} 라벨이 상한을 넘음: {} = {} > {}",
                label.1,
                label.0,
                LABEL_MAX[col]
            );
            assert!(
                desc.0 <= DESC_MAX[col],
                "{lang:?} 설명이 상한을 넘음: {} = {} > {}",
                desc.1,
                desc.0,
                DESC_MAX[col]
            );
            assert!(
                long <= DESC_LONG_COUNT[col],
                "{lang:?} {DESC_LONG}자 넘는 설명이 늘었음: {long} > {} — 새 설명은 한 문장으로",
                DESC_LONG_COUNT[col]
            );
        }
    }

    #[test]
    fn registry_defaults_are_valid_and_keys_unique() {
        for e in REGISTRY {
            assert_eq!(
                normalize(e.kind, e.default).as_deref(),
                Some(e.default),
                "{}: 기본값이 자기 검증을 통과해야 한다",
                e.key
            );
            assert_eq!(REGISTRY.iter().filter(|x| x.key == e.key).count(), 1);
        }
    }

    /// DBMS 그룹(사용자 09-21): 읽기 전용 정보 키는 저장되지 않고 `set`을 거부한다 · Oracle 폴더·TNS_ADMIN은 직접 지정일 때만 ·
    /// 정보 키는 전부 레지스트리에 있고 DBMS 분류에 속한다.
    /// 사용자 11-19: 구현 전 설정은 기본값에 잠긴다 — `set` 거부 · 설정 화면 잠금 · 값은 기본(off).
    #[test]
    fn pending_keys_are_locked_at_default() {
        let mut s = Settings::from_text(std::path::PathBuf::from("x"), "");
        for k in PENDING_KEYS {
            let e = entry(k).expect(k);
            assert_eq!(s.get(k), Some(e.default), "{k}");
            assert!(s.set(k, "on").is_err(), "{k}");
            assert!(s.set(k, e.default).is_err(), "{k}");
            assert_eq!(s.get(k), Some(e.default), "{k}");
            assert!(locked_by_chain(k, &|_| "on".to_string()), "{k}");
        }
        assert!(!is_pending("intel.trigger_chars"));
    }

    #[test]
    fn dbms_info_keys_are_read_only_and_client_paths_need_manual_mode() {
        let mut s = Settings::from_text(std::path::PathBuf::from("x"), "");
        for k in INFO_KEYS {
            let e = entry(k).expect(k);
            assert!(group_of(e.cat) == Some(Msg::GrpDbms), "{k}");
            assert!(s.set(k, "anything").is_err(), "{k}");
        }
        for k in ["oracle.client_dir", "oracle.tns_admin"] {
            let (parent, dep) = dependency(k).expect(k);
            assert_eq!(parent, "oracle.client_mode");
            assert!(dep.satisfied("manual") && !dep.satisfied("auto"));
        }
        assert_eq!(s.get("oracle.client_mode"), Some("auto"));
        assert!(s.set("oracle.client_mode", "manual").is_ok());
        assert!(s
            .set("oracle.client_dir", "C:/oracle/instantclient_19_20")
            .is_ok());
    }

    /// ★ 연쇄 잠금 MC/DC(docs/110 §4-3 · 10-13): (driver, client_mode) 두 조건이 각각 **독립적으로** 결과를 뒤집는다.
    #[test]
    fn oracle_driver_chain_locks_instant_client_settings() {
        let v = |driver: &str, mode: &str| {
            let (d, m) = (driver.to_string(), mode.to_string());
            move |k: &str| -> String {
                match k {
                    "oracle.driver" => d.clone(),
                    "oracle.client_mode" => m.clone(),
                    _ => String::new(),
                }
            }
        };
        // 기준: oci + manual = 전부 열림.
        let f = v("oci", "manual");
        assert!(!locked_by_chain("oracle.client_mode", &f));
        assert!(!locked_by_chain("oracle.client_dir", &f));
        // driver만 뒤집음 → client_mode 잠김 · 손자도 잠김(값은 manual 그대로인데도 = 연쇄).
        let f = v("thin", "manual");
        assert!(locked_by_chain("oracle.client_mode", &f));
        assert!(locked_by_chain("oracle.client_dir", &f));
        assert!(locked_by_chain("oracle.tns_admin", &f));
        // mode만 뒤집음 → client_mode는 열림 · 손자만 잠김.
        let f = v("oci", "auto");
        assert!(!locked_by_chain("oracle.client_mode", &f));
        assert!(locked_by_chain("oracle.client_dir", &f));
        // 맨 위 키·종속 없는 키 = 안 잠김 · info 키는 종속이 아니라 `INFO_KEYS`로 잠긴다 · 기본값 = thin(D-278 · 사용자 10-13).
        assert!(!locked_by_chain("oracle.driver", &f));
        assert!(is_info("oracle.info_driver"));
        assert_eq!(
            dependency("oracle.client_mode").map(|(p, _)| p),
            Some("oracle.driver")
        );
        let mut s = Settings::from_text(std::path::PathBuf::from("x"), "_schema=1\n");
        assert_eq!(s.get("oracle.driver"), Some("thin"));
        assert!(s.set("oracle.driver", "oci").is_ok());
        assert!(s.set("oracle.driver", "fat").is_err());
    }

    /// 결과가 1개일 때의 탭 줄 설정은 결과 탭(다중) **바로 밑**에 있고 그 설정에 종속된다(사용자 09-21).
    #[test]
    fn single_result_tabbar_sits_under_result_tabs_and_depends_on_it() {
        let pos = |k: &str| REGISTRY.iter().position(|e| e.key == k).expect(k);
        assert_eq!(
            pos("grid.result_tabbar_single"),
            pos("grid.result_tabs") + 1
        );
        let (parent, dep) = dependency("grid.result_tabbar_single").expect("dep");
        assert_eq!(parent, "grid.result_tabs");
        assert!(dep.satisfied("on") && !dep.satisfied("off"));
        // 옛 선택 상자 값의 이관: always → on · auto → 기본(off) · 새 키가 이미 있으면 그대로 · 옛 줄은 남지 않는다.
        let load = |body: &str| Settings::from_text(std::path::PathBuf::from("x"), body);
        let a = load("_schema=1\ngrid.result_tabbar=always\n");
        assert_eq!(a.get("grid.result_tabbar_single"), Some("on"));
        assert!(!a.unknown.iter().any(|(k, _)| k == "grid.result_tabbar"));
        let b = load("_schema=1\ngrid.result_tabbar=auto\n");
        assert_eq!(b.get("grid.result_tabbar_single"), Some("off"));
        // 새 키를 켜 둔 파일에 옛 줄(auto)이 남아 있어도 끄지 않는다. (옛 줄은 첫 저장 때 사라지고 기본값은 파일에 적히지 않으므로,
        // 새 키의 "끔"과 옛 "always"가 함께 있는 파일은 생기지 않는다.)
        let c = load("_schema=1\ngrid.result_tabbar=auto\ngrid.result_tabbar_single=on\n");
        assert_eq!(c.get("grid.result_tabbar_single"), Some("on"));
    }

    /// 실행 속도 향상(09-17): 켜면 BOOST 키는 사용자 값·모드와 무관하게 강제값 · 잠금 · 출처 boost · 끄면 저장값 그대로 복귀.
    /// BOOST 키는 전부 레지스트리에 있고 값이 자기 검증을 통과해야 한다.
    #[test]
    fn boost_forces_values_and_locks_without_touching_stored() {
        for (k, v) in perf::BOOST {
            let e = entry(k).unwrap_or_else(|| panic!("{k}: 레지스트리에 없음"));
            assert_eq!(
                normalize(e.kind, v).as_deref(),
                Some(*v),
                "{k}: 강제값이 검증을 통과해야 한다"
            );
        }
        let _t = tmp("boost");
        let mut s = Settings::open(_t.file());
        s.set("ui.fade_fast_ms", "900").unwrap();
        s.set("statusbar.git", "on").unwrap();
        assert_eq!(s.effective("ui.fade_fast_ms"), Some("900"));
        assert!(!s.boost_locked("ui.fade_fast_ms"));
        s.set("perf.boost", "on").unwrap();
        assert_eq!(s.effective("ui.fade_fast_ms"), Some("0"), "강제값");
        assert_eq!(s.int("ui.fade_fast_ms"), 0);
        assert!(!s.flag("statusbar.git"));
        assert_eq!(s.get("ui.fade_fast_ms"), Some("900"), "저장값은 그대로");
        assert!(s.boost_locked("ui.fade_fast_ms"));
        assert!(
            !s.boost_locked("grid.max_rows"),
            "동작에 영향 있는 키는 강제하지 않는다"
        );
        assert_eq!(s.perf_source("probe.interval"), Some(PerfSource::Boost));
        assert_eq!(
            s.perf_mode_display(),
            PerfMode::Full,
            "향상 모드는 custom 표시와 무관"
        );
        s.set("perf.boost", "off").unwrap();
        assert_eq!(s.effective("ui.fade_fast_ms"), Some("900"));
        assert!(s.flag("statusbar.git"));
    }

    /// T-90a(docs/39 §4): 실효 값 우선순위 — 개별 > 모드 프리셋 > 기본 · full = 기본과 동일 · reset하면 다시 모드.
    #[test]
    fn perf_effective_priority() {
        let _t = tmp("perf-eff");
        let mut s = Settings::open(_t.file());
        assert_eq!(s.perf_mode(), PerfMode::Full);
        assert_eq!(s.effective("grid.max_rows"), Some("200"));
        assert_eq!(s.perf_source("grid.max_rows"), Some(PerfSource::Default));
        s.set("perf.mode", "low").unwrap();
        assert_eq!(s.effective("grid.max_rows"), Some("100"));
        assert_eq!(s.int("grid.max_rows"), 100, "int()는 실효 값");
        assert!(!s.flag("probe.enabled"), "flag()는 실효 값");
        assert_eq!(
            s.perf_source("grid.max_rows"),
            Some(PerfSource::Mode(PerfMode::Low))
        );
        // 개별 값이 모드보다 우선.
        s.set("grid.max_rows", "150").unwrap();
        assert_eq!(s.effective("grid.max_rows"), Some("150"));
        assert_eq!(s.perf_source("grid.max_rows"), Some(PerfSource::User));
        s.reset("grid.max_rows").unwrap();
        assert_eq!(
            s.effective("grid.max_rows"),
            Some("100"),
            "지우면 다시 모드"
        );
        // custom = 프리셋 없음.
        s.set("perf.mode", "custom").unwrap();
        assert_eq!(s.effective("grid.max_rows"), Some("200"));
        // 부하원이 아닌 키는 get과 같다.
        assert_eq!(s.effective("ui.font_size"), s.get("ui.font_size"));
        assert_eq!(s.effective("nope"), None);
    }

    /// D-59: 부하원 키를 직접 바꾸면 표시 모드 = custom(설정된 모드는 그대로 남는다).
    #[test]
    fn perf_mode_display_is_custom_when_overridden() {
        let _t = tmp("perf-custom");
        let mut s = Settings::open(_t.file());
        s.set("perf.mode", "balanced").unwrap();
        assert_eq!(s.perf_mode_display(), PerfMode::Balanced);
        s.set("probe.interval", "30").unwrap();
        assert_eq!(s.perf_mode_display(), PerfMode::Custom);
        assert_eq!(s.perf_mode(), PerfMode::Balanced, "설정 값은 유지");
        assert_eq!(
            s.effective("grid.max_rows"),
            Some("200"),
            "다른 키는 여전히 모드"
        );
        s.set("ui.font_size", "16").unwrap();
        s.reset("probe.interval").unwrap();
        assert_eq!(
            s.perf_mode_display(),
            PerfMode::Balanced,
            "부하원 아닌 키는 custom을 만들지 않는다"
        );
    }

    /// auto = OS 신호(배터리·원격 → balanced · 그 외 full) · 안내(D-58)는 full일 때만.
    #[test]
    fn perf_auto_follows_signals() {
        let _t = tmp("perf-auto");
        let mut s = Settings::open(_t.file());
        s.set("perf.mode", "auto").unwrap();
        let mut sig = nexa_sys::Signals::default();
        perf::set_signals_override(Some(sig));
        assert_eq!(s.perf_mode_resolved(), PerfMode::Full);
        sig.on_battery = Some(true);
        perf::set_signals_override(Some(sig));
        assert_eq!(s.perf_mode_resolved(), PerfMode::Balanced);
        assert_eq!(s.effective("probe.interval"), Some("120"));
        assert_eq!(s.perf_hint(), None, "auto면 안내 없음");
        s.set("perf.mode", "full").unwrap();
        assert_eq!(s.perf_hint(), Some(Msg::StPerfBatteryHint));
        sig.on_battery = Some(false);
        sig.remote_session = Some(true);
        perf::set_signals_override(Some(sig));
        assert_eq!(s.perf_hint(), Some(Msg::StPerfRemoteHint));
        // 동작 줄이기 → ui.animations=auto만 꺼진다(모드는 그대로).
        sig.remote_session = None;
        sig.reduce_motion = Some(true);
        perf::set_signals_override(Some(sig));
        assert!(!s.animations_enabled());
        s.set("ui.animations", "on").unwrap();
        assert!(s.animations_enabled());
        perf::set_signals_override(None);
    }

    /// 원장 무결성: PERF의 키는 전부 레지스트리에 있고 · full 열 = 기본값(기본 모드 = 지금 동작) · 세 값 모두 자기 검증 통과.
    /// ★ 결함 A(148차 V1): 파일의 동적 키 값은 등재 전 `unknown` → `adopt_unknown`으로 승격(검증 · 모르는 키는 남김 · 두 번째는 빈 목록).
    #[test]
    fn adopt_unknown_promotes_dynamic_keys_after_register() {
        let mut s = Settings::from_text(
            PathBuf::from("x"),
            "ext.demo_adopt.default=5+5\nno.such.key=1\neditor.seq_default=7+7\n",
        );
        assert_eq!(s.get("ext.demo_adopt.default"), None);
        // 149차: 이름 바뀐 옛 키의 새 이름이 아직 미등록이면 새 이름으로 unknown에 남는다(버리지 않는다).
        assert!(s
            .unknown
            .iter()
            .any(|(k, v)| k == "ext.insert_sequence.default" && v == "7+7"));
        register_dynamic(vec![Entry {
            key: intern_key("ext.demo_adopt.default"),
            cat: Msg::LblExtUse,
            label: Msg::LblExtUse,
            desc: Msg::DescExtUse,
            kind: SettingKind::Text,
            default: "1+1",
        }]);
        assert_eq!(
            s.adopt_unknown(),
            vec!["ext.demo_adopt.default".to_string()]
        );
        assert_eq!(s.get("ext.demo_adopt.default"), Some("5+5"));
        assert!(s.is_modified("ext.demo_adopt.default"));
        assert!(s.adopt_unknown().is_empty());
        assert!(
            s.unknown.iter().any(|(k, _)| k == "no.such.key"),
            "모르는 키는 남는다"
        );
    }

    /// ★ 덮어쓰기 층(148차): get이 먼저 본다 · 파일 값(`is_modified`)은 그대로 · 걷으면 원복 · 모르는 키·잘못된 값·읽기 전용은 거절.
    #[test]
    fn overlay_layer_is_runtime_only_and_restores() {
        let mut s = Settings::from_text(PathBuf::from("x"), "");
        let key = "editor.auto_close_pairs";
        let def = s.get(key).expect("key").to_string();
        let other = if def == "on" { "off" } else { "on" };
        assert!(s.set_overlay(key, other, "hello-ext").expect("overlay"));
        assert!(
            !s.set_overlay(key, other, "hello-ext").expect("overlay"),
            "같은 값 = 변화 없음"
        );
        assert_eq!(s.get(key), Some(other));
        assert_eq!(s.flag(key), other == "on");
        assert!(!s.is_modified(key), "파일 값은 그대로");
        assert_eq!(s.overlay_owners(), vec!["hello-ext".to_string()]);
        assert_eq!(
            s.overlay_of("hello-ext"),
            vec![(key.to_string(), other.to_string())]
        );
        assert!(s.set_overlay(key, "maybe", "hello-ext").is_err());
        assert!(s.set_overlay("no.such.key", "on", "hello-ext").is_err());
        assert_eq!(s.clear_overlay("hello-ext"), vec![key.to_string()]);
        assert_eq!(s.get(key), Some(def.as_str()));
        assert!(s.overlay_owners().is_empty());
    }

    #[test]
    fn perf_ledger_matches_registry() {
        for (k, b) in PERF {
            let e = entry(k).unwrap_or_else(|| panic!("{k}: 레지스트리에 없다"));
            assert_eq!(b.full, e.default, "{k}: full 열은 기본값과 같아야 한다");
            for v in [b.full, b.balanced, b.low] {
                assert_eq!(
                    normalize(e.kind, v).as_deref(),
                    Some(v),
                    "{k}: 프리셋 값 {v}가 검증을 통과해야 한다"
                );
            }
            assert_eq!(PERF.iter().filter(|(x, _)| x == k).count(), 1, "{k} 중복");
            assert_eq!(e.perf().map(|x| x.domain), Some(b.domain));
        }
        let _t = tmp("perf-rows");
        let s = Settings::open(_t.file());
        let rows = s.perf_rows();
        assert_eq!(rows.len(), PERF.len());
        assert!(
            rows.windows(2)
                .all(|w| w[0].binding.domain <= w[1].binding.domain),
            "도메인 순"
        );
        assert!(perf_binding("ui.font_size").is_none());
        assert_eq!(PerfMode::parse("LOW"), Some(PerfMode::Low));
        assert_eq!(
            tree_order(Msg::CatPerformance).0,
            0,
            "Performance는 General 그룹"
        );
    }
}
