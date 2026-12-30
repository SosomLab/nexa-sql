//! 세션 컨텍스트(docs/52) — **실행 통제의 단위 = 세션**.
//!
//! 기본 사상(사용자 09-18): *1 인스턴스 = 1 서버 · 1 계정*. 그래서 기본은 **공유 세션**(id 0) 하나이고,
//! 탭 전용(Private) 세션은 명시적 예외다 — 편집기에서 `CONNECT …`를 실행한 탭 · 또는 `session.mode = per-editor`.
//!
//! 구조: [`Sess`] 하나 = 워커 스레드 하나(= Runner · DB 세션 하나) + 그 세션에 딸린 **모든 실행 상태**(busy · 트랜잭션 대기 ·
//! 실행 중 문장 · 토스트 · 트랜잭션 로그 · 키 캐시 · 상태줄 글). 호스트(`App`)는 `sess`(지금 보이는 탭의 세션)와 `parked`(나머지)를
//! 들고, 활성 탭이 바뀌면 통째로 맞바꾼다(`mem::swap` 1회) — 기존 코드는 늘 `self.sess.*`만 보면 된다.
//!
//! 통제 규칙(§3): 한 세션에는 **한 번에 한 작업**. 실행·Explain·새로고침·추가 페치·전체 조회·건수·키 조회·Commit/Rollback·접속은
//! 전부 [`Sess::blocked`] 하나로 막힌다. 공유 세션이면 그 세션을 쓰는 **모든 탭**이 함께 막히고, 탭 전용 세션이면 그 탭만 막힌다.
//! 중지(■)·접속 해제만 예외(막힌 상태를 푸는 동작).

use crate::worker;
use nsql_core::Dialect;
use nsql_i18n::Msg;
use nsql_run::RunEvent;
use nsql_script::{Command, ConnectSpec, ItemKind};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// 수동 커밋 대기 문장 하나(T-77) — 편집기 탭 · 시각 · 시:분 · 요약.
#[derive(Clone, Debug)]
pub(crate) struct TxItem {
    pub editor: u64,
    pub at: Instant,
    pub when: String,
    pub summary: String,
    /// 문장 종류(docs/44 §5 · 버튼 색·툴팁·로그 Tx 열).
    pub class: nsql_core::TxClass,
}

/// 설정 `session.mode`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SessionMode {
    /// 모든 탭이 공유 세션 하나(기본) — `CONNECT`를 실행한 탭만 전용 세션.
    Shared,
    /// 탭마다 자기 세션(처음 활성화될 때 기본 접속 정보로 연결 · 해제하면 그 탭은 실행 불가).
    PerEditor,
}

impl SessionMode {
    pub(crate) fn parse(v: Option<&str>) -> Self {
        match v {
            Some("per-editor" | "per-tab") => SessionMode::PerEditor,
            _ => SessionMode::Shared,
        }
    }
}

/// 공유 세션 id.
pub(crate) const SHARED: u64 = 0;

/// 세션 하나의 컨텍스트 — 워커 + 그 세션에 딸린 실행 상태 전부.
pub(crate) struct Sess {
    pub id: u64,
    /// 전용 세션의 주인 편집기 탭 id(`None` = 공유 세션).
    pub owner: Option<u64>,
    pub worker: worker::Handle,
    pub events: mpsc::Receiver<RunEvent>,
    /// 실행·접속·Commit/Rollback이 진행 중(워커 `done` 신호로 풀린다).
    pub busy: bool,
    /// 진행 중인 보조 요청 수(추가 페치 · 전체 조회 · 건수 · 키 조회 — 각자의 응답으로 줄어든다).
    pub aux: u32,
    /// ★ 서버가 답한 현재 스키마(접속 직후 · `RunEvent::Connected.schema` · 빈 값 = 모름) — Ctrl 링크 등 이름 풀이의 기준.
    pub cur_schema: Option<String>,
    pub connected: bool,
    /// 접속 설명(비밀번호 가림) — 탭 툴팁·상태줄.
    pub desc: String,
    /// 접속 창에서 붙인 프로필 이름(공유 연결 목록·탐색기 루트 이름 · 없으면 빈 글).
    pub profile: String,
    /// 다시 붙을 때 쓸 스펙(유휴 해제 뒤 재접속 · 스크립트 `CONNECT`면 프로필 이름만 든 스펙일 수 있다 = 워커가 저장소에서 푼다).
    pub spec: Option<ConnectSpec>,
    /// 접속 창이 시도한 스펙(성공하면 탐색기 메타 세션이 같은 스펙으로 붙는다).
    pub last_spec: Option<ConnectSpec>,
    /// 접속 창의 시도가 진행 중(결과가 오면 시도 큐를 잇는다) — 자동 접속·재접속의 결과와 구별.
    pub attempt_inflight: bool,
    /// 사용자가 명시적으로 끊었다(개별 모드: 자동 접속하지 않는다 · 아이콘 = 끊김).
    pub user_disconnected: bool,
    /// 이 세션의 해제를 시작한 경로(로그 한 줄에 "어느 경로로 어떤 서버를" · 사용자 09-19). 접속되면 비운다.
    pub disc_path: Option<DiscPath>,
    /// ★ 이 접속의 해제 로그를 이미 남겼다(139차 win · 10-26): typed `DISCONNECT`가 `disconnect_private_as`(1줄) + 거둘 때 `sync_sess`(1줄)로
    /// 두 번 찍히던 것 → 접속당 한 번. 재접속(`Connected`)에서 `disc_path`와 함께 초기화.
    pub disc_logged: bool,
    /// 유휴로 끊었다(다음 실행 때 `spec`으로 조용히 다시 붙는다 · §6).
    pub idle_closed: bool,
    /// ★ 끊김을 **확인**했다(docs/53 §3 Broken): 동작 직전 빠른 판정 실패 · 접속성 오류 · 드라이버가 끊김을 앎. 세션 객체·스펙은 그대로 —
    ///   다음 동작 때 판정 → 살아 있으면 재접속(설정) · 사용자가 VPN을 다시 켜면 그 자리에서 이어진다. 표식 = 끊김 · 플러그 = 빨강.
    pub broken: bool,
    /// ★ 서버 유형을 이 세션에서 **임시로** 바꿨다(사용자 10-01 · 세션 메뉴·팔레트·편집기 `CONNTYPE`) — 프로필에는 저장하지 않는다.
    ///   새 대상으로 접속하면 풀린다 · 표시 = 칩 외곽선 + 접속 정보 "임시" · 프로필 편집의 변경은 이 세션을 덮지 않는다.
    ///   ★ 유형(`spec.env`)을 바꾸는 코드는 어디서든 `App::announce_env_change`를 지난다(10-15 게이트 · 캐시 소비자 = 그리드 운영 읽기 전용).
    pub env_temp: bool,
    /// ★ 이 세션의 현재 DB(101 §3 · SQL Server/MySQL `USE` 뒤 · 러너 `RunEvent::DbChanged`) — 상태줄·`SHOW CONN`·탐색기 현재 DB.
    pub current_db: Option<String>,
    /// ★ 연결 기본 작업 단위(10-01 ⑯ · 접속 직후 값 = SQL Server/MySQL 현재 DB · Oracle/PG 현재 스키마) — 새 탭은 이 값으로 시작.
    pub default_unit: Option<String>,
    /// 닫는 중(공유 모드의 전용 세션이 해제됨) — 호스트가 다음 틱에 거둔다.
    pub closing: bool,
    /// 실행 앞에 끼워 보낸 재접속의 `done` 신호 수 — 그만큼은 busy를 풀지 않고 넘긴다(뒤따르는 실행이 아직 돈다).
    pub skip_done: u32,
    /// 마지막 사용 시각(유휴 판정).
    pub last_used: Instant,
    pub dialect: Dialect,
    pub status: String,
    // 트랜잭션(DR-30 · T-77) — 세션 단위.
    pub tx_dirty: bool,
    /// ★ 미커밋 문장 목록 — **이 모듈 밖에서는 접근 함수로만**(T-107b 1단계 · D-517 · 11-24): `tx_none` · `tx_count` ·
    ///   `tx_first` · `tx_items` · `tx_add` · `tx_items_clear`. 원천을 거래 기록(TxLog)으로 바꾸는 다음 단계가 이 여섯 함수만
    ///   고치면 되게 하려는 것 — 이번 단계는 감싸기만(값·동작 불변).
    tx_pending: Vec<TxItem>,
    pub tx_read: bool,
    /// ★ 서버가 "미커밋 변경 없음"을 확인해 줬다(11-15 · 호출 뒤 확인 `RunEvent::CallTxClean`) — 다음 서버 문장이 나가거나
    /// 트랜잭션 상태가 정리될 때까지 Rollback을 비활성으로 둔다(되돌릴 것이 없다는 것을 버튼이 말한다).
    pub tx_settled: bool,
    /// 방금 끝난 문장을 대기 목록에 올렸으면 그 항목 번호(`tx_on_done`) — 호출 뒤 확인(`CallTxDirty`)이 같은 문장을 두 번
    /// 올리지 않게. 다음 서버 문장이 시작되면 비운다.
    pub tx_done_index: Option<usize>,
    /// ★ 바인드가 실린 문장의 번호(T-566 · `RunEvent::Binds`) — PostgreSQL은 바인드가 있으면 바이너리(값이 종류별로 온다) ·
    ///   없으면 글로 온다. 결과 그리드가 "글로 온 결과"인지 아는 근거(문장이 서버로 나갈 때 비운다).
    pub binds_index: Option<usize>,
    /// ★ 방금 실행한 문장의 실행 요청(T-582 · `RunEvent::Requery` · 문장 번호와 함께) — 그 문장의 결과가 도착하면 결과 탭이
    /// 가져간다(변수 없는 문장은 오지 않으므로 번호가 다르면 그 결과의 것이 아니다).
    pub run_pin: Option<(usize, std::sync::Arc<nsql_run::RequeryPin>)>,
    /// 이번 실행이 끝날 때 상태줄 오류 요약 뒤에 이어 붙일 안내(호출 뒤 "미커밋 변경 없음" · 실행 끝에서 한 번 쓰고 비운다).
    pub run_note: Option<String>,
    pub tx_stale_logged: bool,
    /// ★ T-107b 대조(D-551 · 11-25): 미커밋 목록 수 ↔ 거래 기록(TxLog)의 열린 구간 수가 **다를 때** 마지막으로 로그에 적은 쌍
    ///   (같은 어긋남을 되풀이해 적지 않게 · 다시 같아지면 None).
    pub tx_diff_logged: Option<(usize, usize)>,
    /// 이 세션에서 마지막으로 문장을 실행한 시각 — 유휴 미커밋 판정의 시계(docs/56 L2 · "그 세션의 문장 실행만" = 활동).
    pub last_exec: Instant,
    /// 마지막 미커밋 경고 시각(재알림 간격 `tx.remind_min`).
    pub tx_warned_at: Option<Instant>,
    /// "나중에/연장"으로 미룬 끝 시각.
    pub tx_snooze_until: Option<Instant>,
    /// 자동 처리 카운트다운 마감.
    pub tx_countdown: Option<Instant>,
    /// 내 미커밋 때문에 기다리는 세션 수(docs/56 L3 · 마지막 폴링 결과) · 다음 폴링 시각 · 이 서버에서 기능이 꺼졌는가(권한 없음).
    pub tx_blockers: usize,
    pub tx_block_next: Instant,
    pub tx_block_off: bool,
    /// 지금 이 세션 때문에 기다리는 세션들의 설명(트랜잭션 로그 창 "차단 중" 띠 · `tx_blockers`와 함께 갱신).
    pub tx_blocker_who: Vec<String>,
    /// 운영 접속의 변경 문장 실행 2단 확인(같은 본문을 3초 안에 다시 실행하면 진행 · docs/56 §4).
    pub prod_armed: Option<(u64, std::time::Instant)>,
    /// `prod_armed`의 확인 창(실행 = `run.prod_confirm_ms` · 유형 해제 = 3 s) — 툴바 게이지·만료 틱이 쓴다(10-23 2단 통일).
    pub prod_arm_win: Duration,
    /// `prod_armed`가 툴바 Run 항목(run.statement · run.all)을 무장시키는 종류인가(실행 확인 = true · 유형 해제 = false).
    pub prod_arm_tool: bool,
    /// 무장을 건 실행이 전체 실행(F5 · Run all)인가 — 툴바는 **그 버튼 하나만** 무장한다(사용자 11-14).
    pub prod_arm_all: bool,
    /// ★ 운영 보류(114 §5 · 10-15): 커밋되지 않고 열린 변경(카드 · 상단 Commit 확인 · 다른 탭 차단 · 한도 = 롤백).
    pub prod_held: Option<HeldInfo>,
    /// 상단 Commit 빨간 2단(D-300): 첫 클릭 시각 — `tx.prod_commit_confirm_ms` 안 두 번째 클릭 = 커밋.
    pub commit_armed: Option<Instant>,
    /// ★ 열린 서버 커서의 주인(결과 탭 id · T-93 ⓑ) — "더 있음"으로 온 마지막 결과가 들어간 탭. 그 탭이 사라지면 커서를 닫는다.
    ///   러너의 커서는 세션당 하나뿐이라 값도 하나다 · 낡은 값이 남아도 닫기 명령은 커서가 없으면 아무 일도 하지 않는다.
    pub cursor_owner: Option<u64>,
    /// 주인 탭이 사라졌는데 세션이 바빠 닫기를 못 보냈다 — 한가해지면 보낸다(`cursor_close_flush`).
    pub cursor_close_wait: bool,
    /// 이번 실행에서 성공한 DDL의 대상(docs/57 T1) — 실행이 끝나면 폴더별로 한 번 탐색기에 반영한다.
    pub ddl_now: Vec<nsql_core::DdlTarget>,
    /// 트랜잭션 DDL 방언의 수동 커밋에서 **커밋을 기다리는** DDL 대상(커밋 = 반영 · 롤백·세션 소실 = 버림 · D-107).
    pub ddl_wait: Vec<nsql_core::DdlTarget>,
    /// 이 세션에서 **세션 상태를 바꾸는 문장**이 실행됐다(`ALTER SESSION`·`SET`·임시 테이블·PL/SQL 블록 …) — 닫으면 그 상태를
    /// 잃으므로 유휴 닫기 대상에서 뺀다(§6-4). 새로 접속하면 거짓.
    pub stateful: bool,
    // 실행 하나의 상태.
    pub run_editor: u64,
    pub run_tab: u64,
    /// 이 세션의 **연결 공유 층** 변수(보여 주기용 사본 · 원본은 워커의 러너 · D-135).
    pub shared_vars: Vec<nsql_script::VarState>,
    /// ★ 치환 변수 연결 공유 층(`DEFINE x SHARE` · 보여 주기용 사본 · 원본은 워커의 `MacroStore` · T-153 후속 10-26).
    pub shared_macros: Vec<(String, String, String)>,
    /// ★ 프로필 층 변수(읽기 전용 · 접속 프로필 `var.*` · T-153) — 접속 뒤 저장소에서 읽어 워커(`Cmd::FixedVars`)와 창에 같이 준다.
    pub fixed_vars: Vec<nsql_script::VarState>,
    /// 이번 실행에서 마지막으로 결과를 낸 문장 번호 — 같은 문장이 결과를 또 내면 딸린 결과 탭으로 보낸다([`extra_result_slot`]).
    pub run_set_stmt: Option<usize>,
    /// 이번 실행에서 쓴 딸린 결과 탭 수(실행이 끝나면 이보다 뒤의 것은 걷는다).
    pub run_children: u32,
    /// 지금 끝나기를 기다리는 작업이 **스크립트 실행**인가(접속·커밋의 완료 신호와 구별).
    pub run_tracking: bool,
    /// ★ 이번 실행을 위해 **새로 만든** 결과 탭이면 그 전 활성 탭의 id — 결과 없이 오류로 끝나면 새 탭을 거두고 그 탭으로 돌아간다
    ///   (사용자 09-28 "실행 오류면 결과 탭을 추가할 필요 없다").
    pub run_fresh_prev: Option<u64>,
    pub last_run_items: Vec<String>,
    /// ★ T-371: `last_run_items`와 나란히 — 각 문장 **실행 텍스트의 시작**이 `src` 안에서 몇 번째 글자인지(원문 조각을 다듬은 것과
    ///   실행 텍스트가 같을 때만 `Some` · `EXEC` 정규화 등으로 다르면 `None` = 문장 시작 줄로 폴백).
    pub last_run_starts: Vec<Option<usize>>,
    /// ★ T-371: 이번 실행의 `src`가 편집기 본문에서 시작하는 글자 인덱스(전체 = 0 · 선택 = 선택 시작 · 캐럿 문장 = 그 문장 시작) ·
    ///   편집기 본문이 아니면(디스크 실행 · 실행 계획 래핑) `None`.
    pub run_src_base: Option<usize>,
    pub run_line_base: usize,
    /// ★ T-542: 이번 실행의 본문이 **실행한 편집기 탭의 문서에서** 왔나(F5 · Ctrl+Enter · 객체 소스 탭) — AI 도구 · 디스크 실행 ·
    ///   메뉴·패널이 만든 문장처럼 문서 밖에서 온 실행은 줄 번호가 문서의 줄이 아니므로 오류 위치로 캐럿을 옮기지 않는다.
    pub run_from_doc: bool,
    pub single_run: bool,
    /// 이번 실행에 결과 셋이 하나라도 왔나(Output 탭 전환 정책 `no_results` · 09-30).
    pub run_had_rs: bool,
    /// ★ O-1 `server` 시점(19 §3 (c) · 11-10): 이번 실행에 `RunEvent::Error`가 하나라도 왔나(컴파일 오류 포함) — 실행 시작에 거짓.
    pub run_had_err: bool,
    /// ★ O-1: 이번 실행이 오브젝트 소스 탭의 **객체 단위 F5**(컴파일)였나 — 완료 때 소비(`take`) · 오류 없이 끝나면 서버 본을 다시 받는다.
    pub run_object: bool,
    pub run_cancel_requested: bool,
    pub run_cancel_drops: bool,
    /// ★ 취소를 요청한 시각(사용자 10-09 "중지가 5~10초 뒤에야" — 서버가 break를 늦게 받는 경우의 탈출구): 요청 뒤 `run.force_stop_secs`가
    ///   지나서 다시 ■ = 접속을 끊어 강제 중지(`abandon_worker` · 트랜잭션 Lost · 다음 실행 때 재접속).
    pub run_cancel_at: Option<Instant>,
    /// 시험 훅(Debug · 기동 명령 `run.stop_mute` · 넣은 횟수만큼): 다음 ■ N번은 드라이버 취소를 **보내지 않는다**(서버가 break를 못 받는
    ///   상황 모의 → 강제 중지 경로 시험 · 협업 10-09). Release에서는 켜지지 않는다.
    pub cancel_mute: u8,
    pub last_rows: Option<usize>,
    pub last_secs: Option<f64>,
    /// ★ 이 세션의 실행 카드 id(앱 공용 스택 `App.run_toast` 안 · docs/43 §11 · 09-22) — 진행 갱신은 이 id로.
    pub run_card: Option<u64>,
    /// ★ 실행 카드가 지금 **페치/건수**의 것(결과 탭 키 · 시작 시각 · docs/43 §11) — 그 결과가 오면 카드를 끝낸다.
    pub fetch_card: Option<(u64, std::time::Instant)>,
    // Oracle 라이브 로그(T-71) — 공유(탐색기와 짝인) 세션만 쓴다 · 워터마크·중복 제거 = `nsql_run::live::LiveState`(11-04 2차 · CLI와 공용).
    pub live_sid: Option<String>,
    /// ★ 실행 감시(docs/134) — 응답 없는 실행이 서버에서 아직 도는가.
    pub watch: crate::app::runwatch::RunWatch,
    pub live_next: Instant,
    pub live: nsql_run::live::LiveState,
    pub live_final: bool,
    // Copy SQL 키 캐시(접속당 · docs/41).
    pub key_cache: HashMap<String, Option<nsql_core::KeyInfo>>,
    pub sql_wait: Option<nsql_io::SqlKind>,
    pub view_wait: Option<nsql_io::SqlKind>,
    /// ★ 그리드 편집(docs/87): 키 조회를 기다리는 결과 탭 · 적용 중인 결과 탭.
    pub edit_wait: Option<u64>,
    pub edit_apply: Option<u64>,
}

impl Sess {
    /// 미커밋 문장이 **없다**(종전 `tx_pending.is_empty()`).
    pub(crate) fn tx_none(&self) -> bool {
        self.tx_pending.is_empty()
    }

    /// 미커밋 문장 수(종전 `tx_pending.len()` · 배지·확인 문구의 n).
    pub(crate) fn tx_count(&self) -> usize {
        self.tx_pending.len()
    }

    /// 가장 오래된 미커밋 문장(종전 `tx_pending.first()` · "since hh:mm" · 오래됨 판정의 기준).
    pub(crate) fn tx_first(&self) -> Option<&TxItem> {
        self.tx_pending.first()
    }

    /// 미커밋 문장 목록(등재 순 · 읽기 전용).
    pub(crate) fn tx_items(&self) -> &[TxItem] {
        &self.tx_pending
    }

    /// 미커밋 문장 한 건 등재(종전 `tx_pending.push`).
    pub(crate) fn tx_add(&mut self, item: TxItem) {
        self.tx_pending.push(item);
    }

    /// 미커밋 목록 비움(커밋·롤백·해제 뒤 — 호스트의 `App::tx_clear`가 부른다).
    pub(crate) fn tx_items_clear(&mut self) {
        self.tx_pending.clear();
    }

    pub(crate) fn new(
        id: u64,
        owner: Option<u64>,
        worker: worker::Handle,
        events: mpsc::Receiver<RunEvent>,
        dialect: Dialect,
    ) -> Self {
        let now = Instant::now();
        Sess {
            id,
            owner,
            worker,
            events,
            busy: false,
            aux: 0,
            cur_schema: None,
            connected: false,
            desc: String::new(),
            profile: String::new(),
            spec: None,
            last_spec: None,
            attempt_inflight: false,
            user_disconnected: false,
            disc_path: None,
            disc_logged: false,
            idle_closed: false,
            broken: false,
            env_temp: false,
            current_db: None,
            default_unit: None,
            closing: false,
            skip_done: 0,
            last_used: now,
            dialect,
            status: String::new(),
            tx_dirty: false,
            tx_pending: Vec::new(),
            tx_read: false,
            tx_settled: false,
            tx_done_index: None,
            binds_index: None,
            run_pin: None,
            run_note: None,
            tx_stale_logged: false,
            tx_diff_logged: None,
            last_exec: Instant::now(),
            tx_warned_at: None,
            tx_snooze_until: None,
            tx_countdown: None,
            prod_held: None,
            commit_armed: None,
            cursor_owner: None,
            cursor_close_wait: false,
            tx_blockers: 0,
            tx_block_next: Instant::now(),
            tx_block_off: false,
            tx_blocker_who: Vec::new(),
            prod_armed: None,
            prod_arm_win: Duration::from_secs(3),
            prod_arm_tool: false,
            prod_arm_all: false,
            ddl_now: Vec::new(),
            ddl_wait: Vec::new(),
            stateful: false,
            run_editor: 0,
            run_tab: 0,
            shared_vars: Vec::new(),
            shared_macros: Vec::new(),
            fixed_vars: Vec::new(),
            run_set_stmt: None,
            run_fresh_prev: None,
            run_children: 0,
            run_tracking: false,
            last_run_items: Vec::new(),
            last_run_starts: Vec::new(),
            run_src_base: None,
            run_line_base: 0,
            run_from_doc: false,
            single_run: false,
            run_had_rs: false,
            run_had_err: false,
            run_object: false,
            run_cancel_requested: false,
            run_cancel_drops: false,
            run_cancel_at: None,
            cancel_mute: 0,
            last_rows: None,
            last_secs: None,
            run_card: None,
            fetch_card: None,
            live_sid: None,
            watch: crate::app::runwatch::RunWatch::new(now),
            live_next: now,
            live: nsql_run::live::LiveState::default(),
            live_final: false,
            key_cache: HashMap::new(),
            sql_wait: None,
            view_wait: None,
            edit_wait: None,
            edit_apply: None,
        }
    }

    /// ★ 통제의 단일 판정(§3): 이 세션에 새 작업을 보낼 수 없는가.
    pub(crate) fn blocked(&self) -> bool {
        self.busy || self.aux > 0
    }

    pub(crate) fn is_private(&self) -> bool {
        self.owner.is_some()
    }

    pub(crate) fn touch(&mut self) {
        self.last_used = Instant::now();
    }

    /// 보조 요청 하나가 끝났다.
    pub(crate) fn aux_done(&mut self) {
        self.aux = self.aux.saturating_sub(1);
        self.touch();
    }

    /// ★ 문지기(T-122): 막히지 않았으면 증표를 준다 — DB 작업은 이 증표가 있어야 보낼 수 있다(`submit`).
    /// 증표를 받은 **뒤에** `busy`·`aux`를 올리고 보낸다(순서가 바뀌면 스스로 막힌다).
    pub(crate) fn pass(&self) -> Option<GatePass> {
        (!self.blocked()).then_some(GatePass(()))
    }

    /// 문지기를 **일부러** 지나지 않는 보냄 — 접속 명령처럼 다른 판정(`login_place` · 기동 직후 · 실행 경로의 재접속)이
    /// 이미 자리를 확인했거나 줄 세우기가 뜻인 자리만. 쓰는 곳 수는 아래 소스 훑기 시험이 고정한다(늘리려면 시험을 고친다).
    pub(crate) fn pass_queued(&self, _why: &'static str) -> GatePass {
        GatePass(())
    }

    /// DB 작업 명령을 보낸다 — 증표 필수.
    pub(crate) fn submit(&self, _pass: GatePass, cmd: worker::Cmd) {
        debug_assert!(!cmd.is_control(), "통제 명령은 control()로");
        self.worker.dispatch(cmd);
    }

    /// 통제 명령(해제 · 종료 · 커밋 모드 · 변수 층 전파)을 보낸다 — 문지기 없음(막힌 상태를 푸는 길이어야 한다).
    pub(crate) fn control(&self, cmd: worker::Cmd) {
        debug_assert!(cmd.is_control(), "DB 작업은 submit(증표)로");
        self.worker.dispatch(cmd);
    }
}

/// ★ 문지기 증표(T-122 · docs/52 §3) — "이 세션에 새 작업을 보내도 된다"는 판정을 **지났다는 표**. 만들 수 있는 곳은
/// [`Sess::pass`](막히지 않았을 때만)와 [`Sess::pass_queued`](이유를 적는 예외)뿐이라, 새 DB 진입점이 문지기를 잊으면
/// 컴파일되지 않는다(`worker.dispatch` 직접 호출은 소스 훑기 시험이 막는다).
#[derive(Clone, Copy, Debug)]
pub(crate) struct GatePass(());

/// 스크립트의 **첫** 접속 명령 — 호스트가 실행 전에 세션 배치를 정할 때 본다(워커로 보내기 전 · 파싱만).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ConnectIntent {
    /// `CONNECT 대상` — 이 탭에 전용 세션을 만든다(이미 있으면 그 세션이 대상을 바꾼다). Box = 스펙이 커서(155차 tls_ca · clippy).
    Connect(Box<ConnectSpec>),
    /// `DISCONNECT`가 `CONNECT`보다 먼저 나온다.
    Disconnect,
}

pub(crate) fn connect_intent(src: &str) -> Option<ConnectIntent> {
    nsql_script::split_script(src)
        .into_iter()
        .find_map(|it| match it.kind {
            ItemKind::Command(Command::Connect(spec)) => Some(ConnectIntent::Connect(spec)),
            ItemKind::Command(Command::Disconnect) => Some(ConnectIntent::Disconnect),
            _ => None,
        })
}

// ───────────────────────── 순수 판정(docs/52 §12 MC/DC 표의 대상) ─────────────────────────
// 화면·워커를 모르는 함수들 — 호스트는 사실만 모아 넘기고 결과대로 움직인다. 조건 하나하나가 결과를 **단독으로** 뒤집는지
// 아래 테스트가 쌍으로 보인다(MC/DC). 새 조건을 넣으면 그 쌍도 같이 넣는다.

/// D1 탭 → 세션: ① 그 탭의 전용 세션 ② 탭이 묶인 공유 세션(살아 있을 때) ③ 활성 공유 세션.
pub(crate) fn route_tab(
    private: Option<u64>,
    bound: Option<u64>,
    bound_alive: bool,
    default: u64,
) -> u64 {
    if let Some(id) = private {
        return id;
    }
    match bound {
        Some(id) if bound_alive => id,
        _ => default,
    }
}

/// 접속 창이 본 공유 세션 하나의 사실.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SharedView {
    pub id: u64,
    /// 새로 붙으려는 대상과 같은 서버·DB·계정인가.
    pub same_server: bool,
    pub connected: bool,
    pub blocked: bool,
    pub idle_closed: bool,
    /// 이 세션에 묶인 탭 수.
    pub bound_tabs: usize,
}

/// D2 접속 창 Connect의 배치.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum LoginPlan {
    /// 같은 서버에 이미 붙은(또는 유휴로 닫힌) 공유 세션 — 중복 접속하지 않고 그 세션을 쓴다(활성화 · 필요하면 재접속).
    Use(u64),
    /// 그 세션이 다른 작업 중 — 지금은 못 한다.
    Busy(u64),
    /// 끊긴 채 놀고 있는 공유 세션 객체를 다시 쓴다(워커 재사용).
    Recycle(u64),
    /// 새 공유 세션을 추가한다(기존 연결은 그대로).
    New,
    /// 상한(`session.max_shared`).
    Limit,
}

pub(crate) fn login_plan(shared: &[SharedView], max_shared: usize) -> LoginPlan {
    if let Some(s) = shared
        .iter()
        .find(|s| s.same_server && (s.connected || s.idle_closed || s.blocked))
    {
        return if s.blocked {
            LoginPlan::Busy(s.id)
        } else {
            LoginPlan::Use(s.id)
        };
    }
    // 묶인 탭이 있는 끊긴 세션은 건드리지 않는다(그 탭들이 말없이 다른 서버로 넘어간다) — 세션이 하나뿐일 때만 예외(종전 동작).
    let only = shared.len() == 1;
    if let Some(s) = shared
        .iter()
        .find(|s| !s.connected && !s.blocked && !s.idle_closed && (s.bound_tabs == 0 || only))
    {
        return LoginPlan::Recycle(s.id);
    }
    if shared.len() < max_shared {
        LoginPlan::New
    } else {
        LoginPlan::Limit
    }
}

/// 첫 `CONNECT` 명령을 스크립트에서 지운다(같은 서버에 이미 붙어 있고 `connect.reconnect_same`이 꺼져 있을 때 — 줄 번호가
/// 흔들리지 않게 그 자리를 공백으로 채운다 · 나머지 문장은 그대로 실행).
pub(crate) fn strip_first_connect(src: &str) -> String {
    let Some(it) = nsql_script::split_script(src)
        .into_iter()
        .find(|it| matches!(it.kind, ItemKind::Command(Command::Connect(_))))
    else {
        return src.to_string();
    };
    let mut out = String::with_capacity(src.len());
    out.push_str(&src[..it.span.start]);
    for ch in src[it.span.start..it.span.end].chars() {
        out.push(if ch == '\n' { '\n' } else { ' ' });
    }
    out.push_str(&src[it.span.end..]);
    out
}

/// 첫 접속 명령 **앞에** 서버로 갈 문장이 있는가(D-99) — 새 전용 세션에는 아직 접속이 없어 그 문장은 돌 수 없다.
pub(crate) fn statements_before_connect(src: &str) -> bool {
    for it in nsql_script::split_script(src) {
        match it.kind {
            ItemKind::Command(Command::Connect(_) | Command::Disconnect) => return false,
            ItemKind::Sql(_) | ItemKind::Command(Command::Exec { .. }) => return true,
            _ => {}
        }
    }
    false
}

/// ★ 세션 상태를 바꾸는 문장인가(§6-4 · D-103) — 접속을 닫으면 사라지는 것들: 세션 설정(`ALTER SESSION`·`SET`·`USE`·`PRAGMA`) ·
/// 임시 객체(`#temp`·`TEMPORARY`) · 준비된 문장/커서/`LISTEN`/`ATTACH`/잠금 · **PL/SQL·프로시저 호출**(패키지 전역 변수·애플리케이션
/// 컨텍스트를 바꿀 수 있다 — 문장만 봐서는 알 수 없으므로 보수적으로 전부) · 세션 변수/컨텍스트 함수(MySQL `@v :=` · PG `set_config` ·
/// SQL Server `sp_set_session_context` · 권고 잠금). 판정은 보수적이다: 의심스러우면 참(= 닫지 않는다).
/// ⚠️ 글만 봐서는 모르는 것: Oracle 전역 임시 테이블(`ON COMMIT PRESERVE ROWS`)에 대한 평범한 INSERT · 함수 안에서 바뀌는 패키지 상태.
pub(crate) fn alters_session_state(stmt: &str) -> bool {
    let up = stmt.trim_start().to_ascii_uppercase();
    let mut words = up.split_whitespace();
    let first = words.next().unwrap_or("");
    let second = words.next().unwrap_or("");
    // 접속 명령은 클라이언트 지시다 — 접속 문자열(비밀번호에 `#`·`:=`가 들어갈 수 있다)을 문장으로 보지 않는다(사용자 09-30 `Pw#Demo2026`).
    if matches!(first, "CONNECT" | "DISCONNECT") {
        return false;
    }
    // ★ 계산만 하는 변수 대입(`EXEC :V := 식` · 수식 재계산)은 서버 세션에 아무것도 남기지 않는다(변수는 클라이언트에 산다 · DR-8) —
    //   `EXEC`라는 이유로 세션 상태로 보면 유휴 닫기가 꺼지고 재접속 안내가 뜬다(협업 V1 관찰 11-13).
    if nsql_script::bind::is_plain_bind_assign(stmt) {
        return false;
    }
    let by_verb = match first {
        "SET" | "USE" | "PRAGMA" | "ATTACH" | "DETACH" | "PREPARE" | "DEALLOCATE" | "LISTEN"
        | "UNLISTEN" | "LOCK" | "EXEC" | "EXECUTE" | "CALL" | "BEGIN" | "DECLARE" | "DO"
        | "LOAD" | "RESET" | "DISCARD" => true,
        "ALTER" => second == "SESSION",
        "CREATE" | "DROP" => {
            matches!(second, "TEMP" | "TEMPORARY" | "LOCAL" | "PRIVATE")
                || up.contains(" TEMPORARY ")
                || up.contains(" TEMP ")
        }
        _ => false,
    };
    by_verb
        || temp_table_hash(&up)
        || up.contains(":=")
        || [
            "SET_CONFIG(",
            "PG_ADVISORY_LOCK",
            "GET_LOCK(",
            "SP_SET_SESSION_CONTEXT",
            "SP_GETAPPLOCK",
            "DBMS_SESSION.",
            "DBMS_APPLICATION_INFO.",
            "DBMS_LOCK.",
            "DBMS_OUTPUT.ENABLE",
        ]
        .iter()
        .any(|k| up.contains(k))
}

/// ★ T-123(219차 · 11-01): `INSERT INTO [스키마.]표` · `MERGE INTO [스키마.]표`의 대상 — (스키마, 이름) · 따옴표는 벗김 · 둘째 낱말이
///   `INTO`가 아니면(`INSERT ALL/FIRST` · 힌트) None(단순 판정 · 호스트는 Oracle GTT 판정에만 쓴다 · 52 §6-4).
pub(crate) fn insert_target(stmt: &str) -> Option<(Option<String>, String)> {
    let mut w = stmt
        .split(|c: char| c.is_whitespace() || c == '(')
        .filter(|t| !t.is_empty());
    let first = w.next()?.to_ascii_uppercase();
    if first != "INSERT" && first != "MERGE" {
        return None;
    }
    if !w.next()?.eq_ignore_ascii_case("INTO") {
        return None;
    }
    let raw = w.next()?.trim_end_matches([',', ';']);
    let unq = |s: &str| s.trim_matches('"').to_string();
    Some(match raw.split_once('.') {
        Some((s, t)) => (Some(unq(s)), unq(t)),
        None => (None, unq(raw)),
    })
}

/// SQL Server 임시 테이블 표기(`#t` · `##g`)가 **이름 자리**에 있는가 — `#`이 낱말 첫 글자일 때만(앞 = 시작·공백·구분 문자).
/// `EMP#` 같은 컬럼 이름 · `Pw#Demo` 같은 문자열 안 글자는 아니다.
fn temp_table_hash(up: &str) -> bool {
    let b = up.as_bytes();
    (0..b.len()).any(|i| {
        b[i] == b'#'
            && (i == 0
                || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'#'))
            && b.get(i + 1)
                .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_' || *c == b'#')
    })
}

/// D3 실행 배치(§4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Placement {
    /// 공유 탭에서 `CONNECT` 앞에 서버로 갈 문장이 있다 — 실행하지 않고 안내한다(D-99).
    Refuse,
    /// 지금 세션에서 그대로 실행.
    Run,
    /// 이 탭에 전용 세션을 새로 만든다.
    NewPrivate,
    /// 이미 전용 세션 — 그 세션이 대상을 바꾼다.
    Retarget,
    /// 전용 세션을 닫는다(실행하지 않음).
    ClosePrivate,
}

pub(crate) fn placement(
    intent: Option<&ConnectIntent>,
    is_private: bool,
    private_connect: bool,
    preceded: bool,
) -> Placement {
    match intent {
        Some(ConnectIntent::Connect(_)) if private_connect => {
            if is_private {
                // 전용 탭 = 앞 문장은 지금 세션에서 돌고 CONNECT에서 대상을 바꾼다(정상).
                Placement::Retarget
            } else if preceded {
                Placement::Refuse
            } else {
                Placement::NewPrivate
            }
        }
        Some(ConnectIntent::Disconnect) if is_private => Placement::ClosePrivate,
        _ => Placement::Run,
    }
}

/// `CONNECT <프로필 이름>`의 스펙인가 — 해석기는 이름 하나를 `user`에만 담는다(호스트·DB·방언·비밀번호 없음). 그 이름을 돌려준다.
/// 같은 서버 판정·탐색기 붙이기는 이 이름을 저장소에서 **완성한 스펙**으로 해야 한다(사용자 09-21: `CONNECT PLANDB`을 되풀이하면
/// 이름뿐인 스펙은 어떤 접속과도 "같은 서버"가 아니라서 매번 다시 접속했다).
/// ★ 탭 연결정보 툴바 글(사용자 09-28): 저장된 **프로필 이름** 우선 · 없으면 `계정@호스트`(포트·DB 없이 최대한 짧게) · 호스트도 없으면 DB · 그것도 없으면 설명 원문.
#[must_use]
pub(crate) fn tab_conn_label(profile: &str, spec: Option<&ConnectSpec>, desc: &str) -> String {
    let p = profile.trim();
    if !p.is_empty() {
        return p.to_string();
    }
    if let Some(sp) = spec {
        let user = sp.user.as_deref().filter(|u| !u.is_empty());
        let host = sp.host.as_deref().filter(|h| !h.is_empty());
        match (user, host) {
            (Some(u), Some(h)) => return format!("{u}@{h}"),
            (None, Some(h)) => return h.to_string(),
            (Some(u), None) => return u.to_string(),
            (None, None) => {}
        }
        if let Some(db) = sp.database.as_deref().filter(|d| !d.is_empty()) {
            // 호스트 없는 접속 = 파일 기반 DB(SQLite 등)의 직접 연결 → 전체 경로 대신 파일 이름만(사용자 10-04 · 전체 경로 = 툴팁).
            return path_file_name(db).to_string();
        }
    }
    desc.to_string()
}

/// 경로의 마지막 조각(파일 이름) — `/`·`\` 둘 다 구분자로 본다(다른 OS에서 만든 접속 문자열도). 구분자가 없으면 그대로.
#[must_use]
pub(crate) fn path_file_name(path: &str) -> &str {
    let t = path.trim_end_matches(['/', '\\']);
    t.rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(path)
}

/// 폴더 경로를 **대폭 줄인** 표시 글(사용자 10-04 "파일 기반 DB 연결 정보가 전체 경로로 너무 길다"): 홈 아래면 `~`로 시작 ·
/// 조각이 `keep_tail + 1`개를 넘으면 `첫 조각/…/마지막 keep_tail개`. 전체 경로는 툴팁·접속 창·상세에서 본다.
#[must_use]
pub(crate) fn short_dir(dir: &str, home: Option<&str>, keep_tail: usize) -> String {
    let sep = if dir.contains('\\') && !dir.contains('/') {
        '\\'
    } else {
        '/'
    };
    let (head, rest) = match home.filter(|h| !h.is_empty() && dir.starts_with(*h)) {
        Some(h) if dir.len() == h.len() || dir[h.len()..].starts_with(['/', '\\']) => {
            ("~".to_string(), &dir[h.len()..])
        }
        _ => (String::new(), dir),
    };
    let parts: Vec<&str> = rest.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let keep_tail = keep_tail.max(1);
    let lead = if head.is_empty() && rest.starts_with(['/', '\\']) {
        sep.to_string()
    } else {
        String::new()
    };
    let join = |ps: &[&str]| ps.join(&sep.to_string());
    if head.is_empty() {
        // 홈 밖: 첫 조각(드라이브·루트 폴더)은 남긴다.
        if parts.len() <= keep_tail + 1 {
            return format!("{lead}{}", join(&parts));
        }
        let tail = &parts[parts.len() - keep_tail..];
        format!("{lead}{}{sep}…{sep}{}", parts[0], join(tail))
    } else {
        if parts.is_empty() {
            return head;
        }
        if parts.len() <= keep_tail {
            return format!("{head}{sep}{}", join(&parts));
        }
        let tail = &parts[parts.len() - keep_tail..];
        format!("{head}{sep}…{sep}{}", join(tail))
    }
}

/// 사용자 홈 폴더(표시 줄임용 · 없으면 `None`).
#[must_use]
pub(crate) fn home_dir_str() -> Option<String> {
    std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok())
        .filter(|h| !h.is_empty())
}

/// 상태줄 "접속: …"에 넣을 접속 설명 — 파일 기반 방언은 `sqlite:///긴/경로/a.db` 대신 파일 이름만(사용자 10-04).
#[must_use]
pub(crate) fn status_conn_desc(file_based: bool, description: &str) -> &str {
    if file_based {
        path_file_name(description)
    } else {
        description
    }
}

pub(crate) fn bare_profile_name(spec: &nsql_script::ConnectSpec) -> Option<&str> {
    let bare = spec.host.is_none()
        && spec.password.is_none()
        && spec.database.is_none()
        && spec.dialect.is_none();
    spec.user
        .as_deref()
        .filter(|n| bare && nsql_vault::is_profile_name(n))
}

/// 전용 탭의 `CONNECT`가 지금 세션과 **같은 서버**일 때 기존 접속을 그대로 둘 것인가(= `CONNECT` 줄만 지우고 나머지를 실행).
/// 같은 서버이고 · 명시적 재접속 설정(`connect.reconnect_same`)이 꺼져 있고 · **자격이 바뀌지 않았을 때만** 유지한다 —
/// `user:@host`처럼 다른 비밀번호를 들고 온 `CONNECT`는 다시 접속한다(사용자 09-21: 아무 동작도 하지 않던 결함).
pub(crate) fn keep_same_session(
    same_server: bool,
    reconnect_same: bool,
    cred_changed: bool,
) -> bool {
    same_server && !reconnect_same && !cred_changed
}

/// 스크립트 쪽에서 접속이 끊겼을 때 전용 세션을 거두고 탭을 공유 연결로 돌려보낼 것인가 — 공유 모드의 전용 세션이 스크립트
/// `DISCONNECT`로 끊겼을 때만. 유휴로 닫힌 것 · 사용자가 "미연결"로 고른 것 · **`CONNECT`가 실패해 접속을 잃은 것**은 남긴다.
pub(crate) fn reap_on_disconnect(
    is_private: bool,
    idle_closed: bool,
    user_disconnected: bool,
    shared_mode: bool,
    lost_by_connect: bool,
) -> bool {
    is_private && !idle_closed && !user_disconnected && shared_mode && !lost_by_connect
}

/// 전용 세션 해제(표식 메뉴 · `DISCONNECT`)의 첫 판정(docs/52 §12 ④ · T-122) — 미커밋이 없으면 바로 해제 ·
/// 있으면 **지금 보고 있는 세션**만 묻고(답할 팝업이 그 세션에 붙는다) 다른 세션은 거부한다(조용히 잃지 않게).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PrivateDisc {
    /// 바로 해제.
    Proceed,
    /// 미커밋 확인 팝업(커밋/롤백/취소).
    Ask,
    /// 거부 — 그 탭으로 가서 먼저 커밋/롤백하라고 알린다.
    Refuse,
}

pub(crate) fn private_disconnect_step(is_current: bool, has_pending: bool) -> PrivateDisc {
    match (has_pending, is_current) {
        (false, _) => PrivateDisc::Proceed,
        (true, true) => PrivateDisc::Ask,
        (true, false) => PrivateDisc::Refuse,
    }
}

/// D4 끊긴 공유 세션 객체를 거둘 것인가 — 아무도 안 쓰고(묶인 탭 0 · 활성 아님) 되살릴 것도 아닐 때만.
pub(crate) fn reap_shared(
    connected: bool,
    blocked: bool,
    idle_closed: bool,
    is_default: bool,
    bound_tabs: usize,
) -> bool {
    !connected && !blocked && !idle_closed && !is_default && bound_tabs == 0
}

/// D5 탭 표식.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BadgeKind {
    Private,
    Shared,
    Off,
}

/// 표식은 **항상** 보인다(사용자 09-18 "항상 보여지도록") — 공유 = 중립 플러그 · 전용 = 강조 플러그 · 미연결/끊김 = 사선.
/// `multi_shared`는 더 이상 표시를 가르지 않는다(메뉴에서 고를 수 있는 것은 같다).
pub(crate) fn badge_kind(private: bool, multi_shared: bool, connected: bool) -> BadgeKind {
    let _ = multi_shared;
    match (connected, private) {
        (false, _) => BadgeKind::Off,
        (true, true) => BadgeKind::Private,
        (true, false) => BadgeKind::Shared,
    }
}

/// D6 통제가 화면에 내는 값 — (문장 실행, 전체 실행·Explain·페치·건수·새로고침, Commit/Rollback, 중지).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct GateView {
    pub run_statement: bool,
    pub run_other: bool,
    pub commit: bool,
    pub stop: bool,
}

pub(crate) fn gate_view(busy: bool, aux: u32, multi_caret: bool, has_pending: bool) -> GateView {
    let blocked = busy || aux > 0;
    GateView {
        run_statement: !blocked && !multi_caret,
        run_other: !blocked,
        commit: !blocked && has_pending,
        stop: blocked,
    }
}

/// 접속 해제를 시작한 경로(로그용 · docs/54 §5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DiscPath {
    Toolbar,
    ConnWin,
    Badge,
    Explorer,
    SessionsWin,
    Script,
    /// 같은 서버에 다른 자격으로 `CONNECT` → 기존 접속을 먼저 닫았고 새 접속은 실패했다.
    Reconnect,
    Idle,
    TabClose,
    Stop,
    /// 두 번째 ■ 강제 중지(취소가 서버에 안 닿아 접속을 끊음 · 10-09).
    ForceStop,
    /// 실행 감시가 서버에서 세션이 사라졌거나 응답이 유실됐음을 확인(docs/134).
    ServerLost,
    Switch,
}

impl DiscPath {
    pub(crate) fn msg(self) -> Msg {
        match self {
            DiscPath::Toolbar => Msg::DiscPathToolbar,
            DiscPath::ConnWin => Msg::DiscPathConnWin,
            DiscPath::Badge => Msg::DiscPathBadge,
            DiscPath::Explorer => Msg::DiscPathExplorer,
            DiscPath::SessionsWin => Msg::DiscPathSessionsWin,
            DiscPath::Script => Msg::DiscPathScript,
            DiscPath::Reconnect => Msg::DiscPathReconnect,
            DiscPath::Idle => Msg::DiscPathIdle,
            DiscPath::TabClose => Msg::DiscPathTabClose,
            DiscPath::Stop => Msg::DiscPathStop,
            DiscPath::ForceStop => Msg::DiscPathForceStop,
            DiscPath::ServerLost => nsql_i18n::area::RunWatchMsg::DiscLost.into(),
            DiscPath::Switch => Msg::DiscPathSwitch,
        }
    }
}

/// D16 툴바 Disconnect의 뜻(docs/54 · 사용자 09-19) — 지금 탭이 쥔 연결의 종류와 그 연결을 함께 쓰는 탭 수로 정한다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DisconnectPlan {
    /// 전용 세션 = 이 탭만의 것 → 바로 해제.
    Private,
    /// 공유 연결인데 이 탭만 쓴다 → 바로 해제.
    SharedAlone,
    /// 공유 연결을 다른 탭도 쓴다 → "모두 해제 / 이 탭만 떼기 / 취소"를 묻는다.
    SharedAsk,
}

/// 한 실행 안에서 도착한 결과 집합을 어느 결과 탭에 둘 것인가.
/// `None` = 실행을 시작한 탭(종전) · `Some(n)` = n번째 딸린 탭(0부터).
///
/// 규칙: 이번 실행의 **첫 결과**는 늘 시작 탭 · 그 뒤로는 ① **같은 문장이 또 낸 결과**(REF CURSOR 여러 개 · 암묵 결과 · 다중
/// 결과 집합)는 늘 딸린 탭 ② **다른 문장의 결과**는 `per_statement`(설정 `grid.result_per_statement` · D-138)일 때만 딸린 탭,
/// 아니면 종전처럼 시작 탭을 덮는다. `children` = 이번 실행에서 이미 쓴 딸린 탭 수.
pub(crate) fn extra_result_slot(
    last_stmt: Option<usize>,
    stmt: usize,
    children: u32,
    per_statement: bool,
) -> Option<u32> {
    match last_stmt {
        None => None,
        Some(last) => (last == stmt || per_statement).then_some(children),
    }
}

/// 오류 코드 표기에 쓸 방언 — 접속돼 있으면 세션의 방언 · **아직 아니면 붙으려던 대상의 방언**.
/// 접속 실패는 `Connected`보다 먼저 오므로 세션 방언(기본 Oracle · 또는 직전 서버)으로 분류하면 SQLite 실패가
/// 사용자가 편집기에서 **직접 실행한** 트랜잭션 종료문인가(09-27 사용자 실기 "ROLLBACK을 쿼리로 실행하면 툴바·pending·로그가 안 바뀐다").
/// `Some(true)` = 커밋 계열(`COMMIT` · `END`) · `Some(false)` = 되돌림 계열(`ROLLBACK` · `ABORT`) · `None` = 종료문 아님
/// (`ROLLBACK TO SAVEPOINT …`는 트랜잭션을 끝내지 않으므로 None — `TxControl::of_sql`이 가른다).
/// ★ 운영 보류 정보(114 §5 A10~A12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldInfo {
    /// 보류를 만든 편집기 탭(같은 탭의 변경은 이어서 허용 · 다른 탭은 차단 · D-298).
    pub editor: u64,
    pub total_rows: u64,
    pub stmts: usize,
    /// 사용자 `COMMIT` 직전에 멈췄으면 그 뒤 남은 원문(확인 뒤 "COMMIT + 남은 문장" 재진입).
    pub remaining: Option<String>,
    pub at_commit: bool,
}

/// ★ 보류 중 실행 차단 판정(순수 · D-298): 보류가 있고(held) · DDL이면 어느 탭이든 · 변경이면 다른 탭만 막는다 · 조회는 허용.
pub(crate) fn hold_blocks_run(held: bool, same_tab: bool, has_change: bool, has_ddl: bool) -> bool {
    held && (has_ddl || (!same_tab && has_change))
}

/// ★ 트랜잭션 경계 가드(순수 · D-304 · `tx.ddl_commit_guard` · 운영은 늘 켬): 열린 변경 트랜잭션 + 암묵 커밋 문장 = 실행 전 차단.
pub(crate) fn ddl_guard_blocks(guard_on: bool, tx_open: bool, implicit: bool) -> bool {
    guard_on && tx_open && implicit
}

/// ★ 끝난 문장을 대기 목록에 올릴 것인가(순수 · MC/DC 시험 `tx_pending_due_mcdc`): 트랜잭션 DDL · 영향 행 > 0 ·
///   **DML인데 영향 행 수를 모름**(11-15 실서버 · T-483: SQL Server `SET NOCOUNT ON` 뒤에는 INSERT도 행 수가 오지 않아
///   "0행 · 대기 0"으로 보였는데 서버에는 미커밋 행이 있었다 — 모르면 변경으로 본다). 영향 0행으로 **확인된** DML은 올리지 않는다.
#[must_use]
pub(crate) fn tx_pending_due(ddl_pending: bool, dml: bool, rows: Option<u64>) -> bool {
    ddl_pending || rows.is_some_and(|n| n > 0) || (dml && rows.is_none())
}

/// ★ 툴바 Rollback 활성(순수 · 11-15 · MC/DC 시험 `rollback_enabled_mcdc`): 문지기가 커밋 계열을 허용하고(`gate_commit`),
///   "서버에 미커밋 변경 없음"이 확인된 상태(`settled`)가 아니거나 그 뒤에 대기 문장이 다시 생겼을 때(`pending > 0`).
#[must_use]
pub(crate) const fn rollback_enabled(gate_commit: bool, settled: bool, pending: usize) -> bool {
    gate_commit && (!settled || pending > 0)
}

/// ★ 상단 Commit 빨간 2단(순수 · D-300): 무장 뒤 경과가 확인 시간 안이면 두 번째 클릭 = 커밋.
/// ★ 2단 무장 게이지 진척률(순수 · 10-23 "이중 확인 버튼 = 로그인 Delete처럼"): 경과/총 = 0..1 · 만료(경과 ≥ 총) 또는 총 0 = None.
#[must_use]
pub(crate) fn arm_ratio(elapsed: Duration, total: Duration) -> Option<f32> {
    if total.is_zero() || elapsed >= total {
        return None;
    }
    Some((elapsed.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0))
}

/// ★ 운영 실행 2단의 무장 키(순수 · 사용자 11-14 "문장 실행으로 건 확인에 Run all까지 빨갛게 보인다"): 본문 해시에 실행
///   방식(문장/전체)을 섞는다 — 문장 실행으로 건 무장은 문장 실행으로만, 전체 실행으로 건 무장은 전체 실행으로만 확인된다
///   (본문이 한 문장뿐이라 두 방식의 본문이 같아도 서로를 확인해 주지 않는다).
#[must_use]
pub(crate) fn prod_arm_key(src_hash: u64, all: bool) -> u64 {
    src_hash.rotate_left(1) ^ u64::from(all)
}

/// ★ 무장 표시를 받을 툴바 항목(순수): (`run.statement`, `run.all`) — 실행 확인(`tool`)일 때 무장을 건 쪽 하나만.
#[must_use]
pub(crate) fn prod_arm_targets(tool: bool, all: bool) -> (bool, bool) {
    (tool && !all, tool && all)
}

pub(crate) fn commit_armed_ok(armed_for: Option<Duration>, confirm_ms: u64) -> bool {
    armed_for.is_some_and(|d| d.as_millis() <= u128::from(confirm_ms))
}

/// DML(INSERT/UPDATE/DELETE)인가 — 보류가 대신하는 문장(114 §9-2 A).
pub(crate) fn is_dml_sql(sql: &str) -> bool {
    matches!(
        nsql_core::TxClass::of_sql(sql),
        nsql_core::TxClass::Insert | nsql_core::TxClass::Update | nsql_core::TxClass::Delete
    )
}

/// 서버 상태를 바꾸는 문장인가(조회·클라이언트 명령·COMMIT/ROLLBACK 제외 · D-298 "변경") · 방언을 알면 그 방언의 추가 조회 머리도
/// 조회(D-434 · DuckDB `FROM t` · PG `TABLE t`).
/// ★ 읽기 전용 프로필이 보내도 되는 문장인가(T-31b · D-458 · 러너 `read_only_allows`와 같은 기준): 조회 분류(`Read`/`None`)만.
pub(crate) fn read_only_ok(sql: &str, dialect: Option<nsql_core::Dialect>) -> bool {
    matches!(
        nsql_core::TxClass::of_sql_in(sql, dialect),
        nsql_core::TxClass::Read | nsql_core::TxClass::None
    )
}

/// 읽기 전용 게이트(순수 · MC/DC): 프로필이 읽기 전용이고 조회 아닌 문장이 있을 때만 막는다.
pub(crate) fn read_only_blocks(read_only: bool, has_non_read: bool) -> bool {
    read_only && has_non_read
}

pub(crate) fn is_change_sql(sql: &str, dialect: Option<nsql_core::Dialect>) -> bool {
    if is_client_only(sql) || nsql_core::TxControl::of_sql(sql) == nsql_core::TxControl::End {
        return false;
    }
    !matches!(
        nsql_core::TxClass::of_sql_in(sql, dialect),
        nsql_core::TxClass::None | nsql_core::TxClass::Read
    )
}

/// 운영 2단 재실행(E3)에 셀 문장(순수 · 114 §9-2 A): 보류가 켜져 있으면 DML(보류가 대신)과 트랜잭션 통제문(`COMMIT`/`ROLLBACK`/`BEGIN` ·
/// COMMIT은 D-299 보류 흐름이 따로 확인한다)은 빼고 DDL·블록만 남긴다.
pub(crate) fn e3_items(hold_on: bool, items: &[String]) -> Vec<String> {
    if !hold_on {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|s| !is_dml_sql(s) && nsql_core::TxControl::of_sql(s) == nsql_core::TxControl::None)
        .cloned()
        .collect()
}

pub(crate) fn user_tx_end(stmt: &str) -> Option<bool> {
    if nsql_core::TxControl::of_sql(stmt) != nsql_core::TxControl::End {
        return None;
    }
    let first = stmt
        .split(|c: char| c.is_whitespace() || c == ';')
        .find(|w| !w.is_empty())
        .unwrap_or("")
        .to_ascii_uppercase();
    Some(!matches!(first.as_str(), "ROLLBACK" | "ABORT"))
}

/// `[ORA-00014]`로 보인다(86차 mac 점검 · T-148).
pub(crate) fn error_dialect(connected: bool, session: Dialect, target: Option<Dialect>) -> Dialect {
    match target {
        Some(d) if !connected => d,
        _ => session,
    }
}

/// `private` = 지금 세션이 전용 · `bound_tabs` = 지금(공유) 세션에 묶인 탭 수(전용이면 무시).
pub(crate) fn disconnect_plan(private: bool, bound_tabs: usize) -> DisconnectPlan {
    if private {
        DisconnectPlan::Private
    } else if bound_tabs > 1 {
        DisconnectPlan::SharedAsk
    } else {
        DisconnectPlan::SharedAlone
    }
}

/// D15 동작 직전 생존 판정(docs/53 §3): (빠른 판정을 할 것인가, 판정 뒤 재접속을 시도할 것인가).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct LivePlan {
    pub probe: bool,
    pub reconnect: bool,
}

/// `preflight` = UI 요청(신호등 ≠ 초록) · `suspect` = 직전 접속성 오류 · `dead_hint` = 드라이버가 끊김을 앎 · `stale` = 마지막 성공이 오래됨 ·
/// `allow` = 이 명령은 재접속해도 되는가(커밋/롤백 = 아니오) · `auto` = 설정 `connect.auto_reconnect`.
pub(crate) fn live_plan(
    preflight: bool,
    suspect: bool,
    dead_hint: bool,
    stale: bool,
    allow: bool,
    auto: bool,
) -> LivePlan {
    LivePlan {
        probe: preflight || suspect || dead_hint || stale,
        reconnect: (suspect || dead_hint) && allow && auto,
    }
}

/// 유휴 세션에 할 일(§6) — 순수 판정(시계·설정은 호출자가 준다).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum IdleAction {
    Keep,
    /// 세션을 닫는다(스펙은 남겨 다음 실행 때 조용히 재접속).
    Close,
}

/// 유휴 정책 입력.
#[derive(Clone, Copy, Debug)]
pub(crate) struct IdleInput {
    pub dialect: Dialect,
    pub private: bool,
    pub connected: bool,
    pub blocked: bool,
    /// 미커밋 문장·읽기 트랜잭션이 열려 있다 — 닫으면 잃는다.
    pub tx_open: bool,
    /// 세션 상태를 바꾸는 문장이 실행됐다([`alters_session_state`]) — 닫으면 그 설정·임시 데이터를 잃는다.
    pub stateful: bool,
    pub idle: Duration,
    /// `session.idle_secs`(0 = 끔).
    pub limit_secs: u64,
    /// `session.idle_shared`(공유 세션도 대상인가).
    pub include_shared: bool,
}

/// 유휴 미커밋 처리 방식(설정 `tx.idle_action` · docs/56 L2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TxIdleAction {
    Warn,
    Rollback,
    Commit,
}

impl TxIdleAction {
    pub(crate) fn parse(s: &str) -> Self {
        match s.trim() {
            "warn" => Self::Warn,
            "commit" => Self::Commit,
            _ => Self::Rollback,
        }
    }
}

/// 유휴 미커밋 판정의 입력(세션 하나 · 한 틱).
#[derive(Clone, Copy, Debug)]
pub(crate) struct TxGuardIn {
    /// 대기 중인 변경이 있는가.
    pub pending: bool,
    /// 세션이 실행·보조 작업 중인가(통제 · docs/52 §3) — 그동안은 아무것도 하지 않는다.
    pub blocked: bool,
    /// ★ 가장 오래된 미커밋 문장 뒤 흐른 시간(10-16 사용자 "한도는 미처리 트랜잭션 중 가장 이른 것 기준" · 종전 = 마지막 실행 뒤 유휴).
    ///   최근 문장도 가장 오래된 문장과 **함께** 롤백/커밋된다.
    pub idle: Duration,
    pub stale_min: u64,
    /// 0 = 한 번만.
    pub remind_min: u64,
    pub action: TxIdleAction,
    pub limit_min: u64,
    /// 마지막 경고 뒤 흐른 시간(없으면 아직 경고 전).
    pub since_warn: Option<Duration>,
    /// "나중에/연장"으로 미룬 중인가.
    pub snoozed: bool,
    /// 카운트다운 중이면 남은 시간(0 = 만료).
    pub counting: Option<Duration>,
}

/// 이번 틱에 할 일.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TxGuardStep {
    None,
    /// 경고 카드를 띄운다(첫 경고 또는 재알림).
    Warn,
    /// 자동 처리 카운트다운을 시작한다.
    StartCountdown,
    /// 카운트다운 진행 중(카드 갱신만).
    Counting,
    /// 카운트다운 만료 — 자동 처리(`action`)를 실행한다.
    Fire,
}

/// docs/56 L2 판정(순수 · MC/DC): 대기 변경 없음·작업 중 = 아무것도 안 함 → 카운트다운 중이면 그 흐름 → 미룸이면 쉼 →
/// 자동 처리 방식이고 한도를 넘겼으면 카운트다운 시작 → 경고 시점(첫 경고 = `stale_min` · 재알림 = `remind_min`)이면 경고.
pub(crate) fn tx_guard_step(i: TxGuardIn) -> TxGuardStep {
    if !i.pending || i.blocked {
        return TxGuardStep::None;
    }
    if let Some(left) = i.counting {
        return if left.is_zero() {
            TxGuardStep::Fire
        } else {
            TxGuardStep::Counting
        };
    }
    if i.snoozed {
        return TxGuardStep::None;
    }
    let idle_min = i.idle.as_secs() / 60;
    if i.action != TxIdleAction::Warn && idle_min >= i.limit_min {
        return TxGuardStep::StartCountdown;
    }
    if idle_min >= i.stale_min {
        let due = match i.since_warn {
            None => true,
            Some(d) => i.remind_min > 0 && d.as_secs() / 60 >= i.remind_min,
        };
        if due {
            return TxGuardStep::Warn;
        }
    }
    TxGuardStep::None
}

/// 닫아도 되는가: 접속돼 있고 · 한가하고 · 열린 트랜잭션이 없고 · 한도를 넘겼을 때만.
/// SQLite는 서버가 없다(파일 핸들 하나) — 닫아서 얻는 것이 없고 `:memory:`는 닫으면 데이터가 사라지므로 **항상 유지**.
pub(crate) fn idle_action(i: IdleInput) -> IdleAction {
    if i.limit_secs == 0
        || !i.connected
        || i.blocked
        || i.tx_open
        || i.stateful
        || i.dialect == Dialect::Sqlite
        || (!i.private && !i.include_shared)
        || i.idle.as_secs() < i.limit_secs
    {
        return IdleAction::Keep;
    }
    IdleAction::Close
}

/// 접속 유형에 따른 미커밋 기준(docs/56 §4 2차): **운영**이면 (첫 경고 분, 자동 처리 한도 분) 각각 전역 값과 운영 값 중
/// **작은 쪽** — 운영 접속이 전역 설정보다 느슨해지는 일은 없다. 그 외 유형은 전역 값 그대로.
pub(crate) fn tx_limits_for(prod: bool, global: (u64, u64), prod_vals: (u64, u64)) -> (u64, u64) {
    if prod {
        (
            global.0.min(prod_vals.0).max(1),
            global.1.min(prod_vals.1).max(1),
        )
    } else {
        global
    }
}

/// ★ 서버에 **아무것도 보내지 않는** 클라이언트 명령인가(10-01 · 운영 2단 확인에서 제외): `SET`(`CONNTYPE` 포함) · `SHOW` ·
/// `DEFINE`/`UNDEFINE` · `COLUMN` · `ACCEPT` · `PROMPT` · `SPOOL` · `PRINT` · `VARIABLE` · `DESCRIBE` · `REMARK`.
/// `EXEC` · `@파일` · `CONNECT`는 **아니다**(서버로 간다). 순수 판정.
pub(crate) fn is_client_only(sql: &str) -> bool {
    matches!(
        nsql_script::command::parse_command(sql),
        Ok(Some(
            Command::Set(_)
                | Command::Show { .. }
                | Command::Define { .. }
                | Command::Undefine { .. }
                | Command::Column { .. }
                | Command::Accept { .. }
                | Command::Prompt { .. }
                | Command::Spool { .. }
                | Command::Print { .. }
                | Command::Variable { .. }
                | Command::VarScope { .. }
                | Command::VarDrop { .. }
                | Command::VarClear { .. }
                | Command::VarDeclareIn { .. }
                | Command::Describe { .. }
                | Command::Remark
        ))
    )
}

/// ★ `EXEC :이름 := 식` 꼴의 **바인드 변수 대입**인가(리터럴이면 클라이언트가 처리 · 식이면 DB가 식만 계산 — 어느 쪽도
/// 데이터를 바꾸지 않고 트랜잭션이 없다 · 사용자 11-12 "변수 설정은 운영에서도 SELECT 수준 점검"). 프로시저 호출 · 여러 문장은 아니다.
pub(crate) fn is_bind_assign_exec(sql: &str) -> bool {
    let Ok(Some(Command::Exec { body })) = nsql_script::command::parse_command(sql) else {
        return false;
    };
    let body = body.trim().trim_end_matches(';').trim();
    if body.contains(';') {
        return false;
    }
    let Some((lhs, rhs)) = body.split_once(":=") else {
        return false;
    };
    let lhs = lhs.trim();
    lhs.starts_with(':')
        && lhs.len() > 1
        && lhs[1..]
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#'))
        && !rhs.trim().is_empty()
        // ★ 식 안의 사용자 루틴 호출은 DML을 할 수 있다 → 운영 2단 확인·보류 커밋을 건너뛰지 않는다(11-13).
        && nsql_script::bind::expr_is_plain(rhs)
}

/// ★ 실행할 항목이 **전부** 변수 대입·클라이언트 명령인가 — 그러면 운영 2단 확인·보류 커밋을 건너뛴다(조회와 같은 등급).
/// ★ **`CONNTYPE`는 제외**(11-14 회귀 수정 · 협업 V1 관찰): 여기까지 온 `CONNTYPE`는 운영 유형을 **해제**하는 것 = 보호를 내리는
///   변경이라 2단 확인을 거쳐야 한다(`prod_confirm_needed` 주석 · 사용자 10-01). 11-12에 이 판정을 넣으면서 클라이언트 명령
///   전부를 건너뛰게 해 편집기의 `CONNTYPE tst` F5가 확인 없이 운영을 풀었다.
pub(crate) fn assign_only_items(items: &[String]) -> bool {
    !items.is_empty()
        && items
            .iter()
            .all(|i| (is_client_only(i) && !is_conntype_cmd(i)) || is_bind_assign_exec(i))
}

/// ★ 실행이 **필요 없는** 항목인가(10-01 · 사용자 "운영 여부보다 실행 필요 판단이 먼저"): `CONNTYPE x`/`SET CONNTYPE x`의
/// 값이 지금 유형과 같으면 바꿀 것이 없다(모르는 값·다른 값은 실행해서 오류/변경을 낸다). 순수 판정.
pub(crate) fn is_noop_item(sql: &str, cur_env: Option<nsql_script::ConnEnv>) -> bool {
    match nsql_script::command::parse_command(sql) {
        Ok(Some(Command::Set(nsql_script::SetOption::Other { name, value })))
            if name.eq_ignore_ascii_case("CONNTYPE") =>
        {
            nsql_script::ConnEnv::parse(&value) == Ok(cur_env)
        }
        _ => false,
    }
}

/// `CONNTYPE x`/`SET CONNTYPE x` 명령인가(값 무관 · 순수 판정).
pub(crate) fn is_conntype_cmd(sql: &str) -> bool {
    matches!(
        nsql_script::command::parse_command(sql),
        Ok(Some(Command::Set(nsql_script::SetOption::Other { name, .. }))) if name.eq_ignore_ascii_case("CONNTYPE")
    )
}

/// 작업 단위 전환 문장인가(방언 무관 · 순수): `USE` · `ALTER SESSION SET CURRENT_SCHEMA` · `SET search_path`.
/// ■(중지)가 할 일이 있는가(순수 · MC/DC): 실행 중 · 전체 조회 중 · **페이지 페치 진행 중**(스크롤 끝 자동 페치 · 엄격 재질의) 가운데 하나면 true.
pub(crate) fn stop_applies(busy: bool, fetch_all: bool, fetching: bool) -> bool {
    busy || fetch_all || fetching
}

pub(crate) fn is_context_switch(sql: &str) -> bool {
    [Dialect::Mssql, Dialect::Oracle, Dialect::Postgres]
        .iter()
        .any(|d| nsql_catalog::context_switch_name(*d, sql).is_some())
}

/// ★ 툴바 "작업 단위"(10-01 ⑫ · 사용자 "연결정보 옆에 데이터베이스 항목 · 라벨 없이 값만"): 방언별 (표시 값, 바꿀 수 있는가).
/// Oracle = 로그인 계정의 현재 스키마 · **고정** · SQL Server = 현재 DB · 바꿈 = `USE` · MySQL = 현재 DB(`DATABASE()`) · 바꿈 = `USE` ·
/// PostgreSQL = 접속 DB · 고정(전환은 재접속) · SQLite = 파일 이름 · 고정 · 미연결 = "—". 순수 판정.
pub(crate) fn db_unit(
    dialect: Option<Dialect>,
    spec: Option<&ConnectSpec>,
    current_db: Option<&str>,
    current_schema: Option<&str>,
) -> (String, bool) {
    let nonempty = |s: Option<&str>| {
        s.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let spec_db = spec.and_then(|s| nonempty(s.database.as_deref()));
    match dialect {
        // 값 = 세션 사실(`current_db` = 이 세션이 전환한 스키마 · ⑳) → 서버 메타가 말한 현재 스키마 → 프로필 → 계정.
        Some(Dialect::Oracle) => (
            nonempty(current_db)
                .or_else(|| nonempty(current_schema))
                .or_else(|| spec.and_then(|s| nonempty(s.schema.as_deref())))
                .or_else(|| {
                    spec.and_then(|s| nonempty(s.user.as_deref()))
                        .map(|u| u.to_ascii_uppercase())
                })
                .unwrap_or_else(|| "-".into()),
            // 바꿈 = `ALTER SESSION SET CURRENT_SCHEMA`(사용자 10-01 ⑮ · 처음의 "고정"을 뒤집음).
            true,
        ),
        Some(Dialect::Mssql) => (
            nonempty(current_db)
                .or(spec_db)
                .unwrap_or_else(|| "-".into()),
            true,
        ),
        // Db2(D-359) = 작업 단위는 스키마(`SET SCHEMA`로 바꿀 수 있다 · 기본 = 접속 계정 대문자).
        Some(Dialect::Db2) => (
            nonempty(current_db)
                .or_else(|| nonempty(current_schema))
                .or_else(|| spec.and_then(|s| nonempty(s.schema.as_deref())))
                .or_else(|| {
                    spec.and_then(|s| nonempty(s.user.as_deref()))
                        .map(|u| u.to_ascii_uppercase())
                })
                .unwrap_or_else(|| "-".into()),
            true,
        ),
        Some(Dialect::Mysql) => (
            nonempty(current_db)
                .or_else(|| nonempty(current_schema))
                .or(spec_db)
                .unwrap_or_else(|| "-".into()),
            true,
        ),
        // 파일 이름만(OS 무관 — `/`·`\` 둘 다 구분자 · CI mac/ubuntu에서 Windows 경로 시험이 깨졌다 10-01).
        Some(Dialect::Sqlite) => (
            spec_db
                .map(|p| p.rsplit(['/', '\\']).next().unwrap_or(&p).to_string())
                .unwrap_or_else(|| "-".into()),
            false,
        ),
        Some(
            Dialect::Postgres
            | Dialect::Odbc
            | Dialect::Duckdb
            | Dialect::Clickhouse
            | Dialect::Access,
        ) => (spec_db.unwrap_or_else(|| "-".into()), false),
        None => ("-".into(), false),
    }
}

/// ★ 객체가 **실행 세션의 현재 DB 가 아닌 DB** 의 것인가(SQL Server · 사용자 12-30 "막고 안내" · 순수).
/// 이 프로그램이 만드는 삭제 · 구조 변경 문장은 `스키마.이름`만 쓰고 세션의 DB 를 맞추지 않는다 — 다른 DB 의 객체에 대해
/// 보내면 **현재 DB 의 같은 이름 객체**에 닿는다(백업은 그 DB 에서 받고 DROP 은 현재 DB 로 나간다). 그래서 보내지 않는다.
/// - `obj_db` = 객체가 속한 DB(빈 글 = 모름 → 막지 않는다 · DB 층이 없는 방언은 늘 빈 글).
/// - `sess_db` = 실행할 세션의 현재 DB(`current_db` → 없으면 `default_unit`). **모르면 막는다**(안전 쪽).
pub(crate) fn other_db(dialect: Dialect, obj_db: &str, sess_db: Option<&str>) -> bool {
    dialect == Dialect::Mssql
        && !obj_db.is_empty()
        && !sess_db.is_some_and(|d| d.eq_ignore_ascii_case(obj_db))
}

/// 표 표기의 이름 부분 수(순수) — `[a.b].[c]` · `"a.b".c` 처럼 인용 안의 점은 세지 않는다. `DB.dbo.T` = 3.
pub(crate) fn name_parts(table: &str) -> usize {
    let (mut n, mut close) = (1, None::<char>);
    for ch in table.chars() {
        match close {
            Some(c) if ch == c => close = None,
            Some(_) => {}
            None => match ch {
                '[' => close = Some(']'),
                '"' | '`' => close = Some(ch),
                '.' => n += 1,
                _ => {}
            },
        }
    }
    n
}

/// 이름으로 끝나는 글(`… FROM [B].dbo.T` 의 `T` 까지)에서 그 이름의 **DB 한정자**(순수 · SQL Server 3부 이름 · 12-31):
/// `[B].dbo.T` · `B..T` · `srv.B.dbo.T` → `B` · `dbo.T` · `T` → 없음. 인용(`[…]` · `"…"`)은 벗긴다.
/// 편집기 링크는 DB 부분을 들고 있지 않아(스키마 · 이름만) 본문에서 다시 읽는다 — 다른 DB 차단 판정용.
pub(crate) fn qualified_db(through_name: &str) -> Option<String> {
    let c: Vec<char> = through_name.chars().collect();
    // 뒤에서 이름 조각 하나를 읽는다 → (조각 글, 그 앞 위치). 인용이 안 닫혔으면 None.
    let part = |end: usize| -> Option<(String, usize)> {
        if end > 0 && (c[end - 1] == ']' || c[end - 1] == '"') {
            let open = if c[end - 1] == ']' { '[' } else { '"' };
            let j = c[..end - 1].iter().rposition(|&x| x == open)?;
            Some((c[j + 1..end - 1].iter().collect(), j))
        } else {
            let mut i = end;
            while i > 0 && (c[i - 1].is_alphanumeric() || matches!(c[i - 1], '_' | '$' | '#' | '@'))
            {
                i -= 1;
            }
            Some((c[i..end].iter().collect(), i))
        }
    };
    let (_, mut i) = part(c.len())?;
    let mut quals: Vec<String> = Vec::new(); // 가까운 것부터: 스키마 · DB · 서버
    while i > 0 && c[i - 1] == '.' {
        let (q, at) = part(i - 1)?;
        quals.push(q);
        i = at;
    }
    quals.get(1).filter(|d| !d.is_empty()).cloned()
}

/// ★ 그리드 편집 적용 · 키 읽기를 막을 것인가(순수 · SQL Server · 12-30): 결과를 만든 DB 를 알고 · 표 표기에 DB 가 없고(2부 이하) ·
/// 세션의 지금 DB 가 그것과 다를 때(모르면 막는다 = [`other_db`]). 3부 이름은 문장이 DB 를 스스로 적으므로 막지 않는다.
pub(crate) fn grid_other_db(
    dialect: Dialect,
    table: &str,
    result_db: Option<&str>,
    sess_db: Option<&str>,
) -> bool {
    name_parts(table) < 3 && result_db.is_some_and(|db| other_db(dialect, db, sess_db))
}

/// ★ 탭 전환 때 세션에 맞출 작업 단위(10-01 ⑯ · 순수): 탭이 기억한 값 → 없으면 연결 기본값 → 지금 값과 같으면 `None`(할 일 없음).
pub(crate) fn unit_to_apply(
    tab_unit: Option<&str>,
    default_unit: Option<&str>,
    have: Option<&str>,
) -> Option<String> {
    let want = tab_unit.or(default_unit)?;
    if want.is_empty() || have.is_some_and(|h| h.eq_ignore_ascii_case(want)) {
        return None;
    }
    Some(want.to_string())
}

/// 툴바 작업 단위에서 고른 DB로 바꾸는 문장(편집기 `USE`와 같은 길 · SQL Server `[x]` · MySQL `` `x` ``).
pub(crate) fn use_sql(dialect: Dialect, db: &str) -> Option<String> {
    match dialect {
        Dialect::Mssql => Some(format!("USE [{}]", db.replace(']', "]]"))),
        Dialect::Mysql => Some(format!("USE `{}`", db.replace('`', "``"))),
        // Oracle = 스키마(단순 대문자 식별자면 그대로 · 아니면 따옴표).
        Dialect::Oracle => {
            let simple = db.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && db.chars().all(|c| {
                    c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '_' | '$' | '#')
                });
            Some(if simple {
                format!("ALTER SESSION SET CURRENT_SCHEMA = {db}")
            } else {
                format!(
                    "ALTER SESSION SET CURRENT_SCHEMA = \"{}\"",
                    db.replace('"', "\"\"")
                )
            })
        }
        _ => None,
    }
}

/// ★ 유형 변경에 2단 확인이 필요한가(10-01 · 사용자 "운영에서 테스트로 바꿀 때 2번 실행 제약"): **운영에서 다른 유형으로 내릴 때**만
/// (설정 `run.prod_confirm` 켬). 운영 → 운영은 변경 없음(앞 단계에서 걸러짐) · 운영이 아닌 유형 간 이동 · 운영으로 올리기 = 바로. 순수 판정.
pub(crate) fn env_change_needs_confirm(
    cur: Option<nsql_script::ConnEnv>,
    new: Option<nsql_script::ConnEnv>,
    setting_on: bool,
) -> bool {
    setting_on && cur == Some(nsql_script::ConnEnv::Prod) && new != Some(nsql_script::ConnEnv::Prod)
}

/// 저장된 프로필의 유형을 바꾸려 할 때의 다음 걸음(T-357 G8 · 12-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileEnvStep {
    /// 값이 같다 — 아무것도 쓰지 않는다.
    Noop,
    /// 운영을 내리는 첫 시도 — 무장만 하고 저장하지 않는다.
    Arm,
    /// 저장한다.
    Apply,
}

/// ★ 프로필 영속 유형 변경의 2단 확인(T-357 G8 · docs/114 E4와 같은 길): **저장된 운영 프로필을 다른 유형으로 내릴 때**만
/// 첫 시도는 무장(`Arm`) · 확인 창 안의 같은 선택(`armed_same`)이나 토스트 [실행](`forced`)이면 저장(`Apply`). 운영으로 올리기 ·
/// 운영이 아닌 유형 간 이동 · 설정 `run.prod_confirm` 끔 = 바로 저장. 순수 판정(MC/DC = `profile_env_step_mcdc`).
pub(crate) fn profile_env_step(
    cur: Option<nsql_script::ConnEnv>,
    new: Option<nsql_script::ConnEnv>,
    setting_on: bool,
    armed_same: bool,
    forced: bool,
) -> ProfileEnvStep {
    if cur == new {
        ProfileEnvStep::Noop
    } else if env_change_needs_confirm(cur, new, setting_on) && !armed_same && !forced {
        ProfileEnvStep::Arm
    } else {
        ProfileEnvStep::Apply
    }
}

/// 실행할 항목만 남긴다(변경 없는 항목 제외) — 운영 확인·실행은 이 결과로 판단한다.
pub(crate) fn run_needed_items(
    items: &[String],
    cur_env: Option<nsql_script::ConnEnv>,
) -> Vec<String> {
    items
        .iter()
        .filter(|s| !is_noop_item(s, cur_env))
        .cloned()
        .collect()
}

/// 운영 접속에서 **변경 문장**(DML·DDL·PL/SQL 블록 등 SELECT가 아닌 것 · 서버로 가는 것)을 실행하려 한다 → 한 번 더 확인할 것인가(순수 판정).
/// 클라이언트 전용 명령(`is_client_only`)은 서버를 바꾸지 않으므로 세지 않는다(10-01) — 단 **`CONNTYPE`는 센다**: 변경 없는 것은
/// 앞 단계(`run_needed_items`)에서 빠졌으므로 여기 남은 `CONNTYPE`는 운영 유형을 **해제**하는 것 = 보호를 내리는 변경(사용자 10-01).
/// ★ 명백한 구문 오류(사용자 10-30 · D-424): 첫 낱말이 어느 방언에서도 문장을 시작할 수 없으면(`;` 빠져 앞 조각이 붙은 `… abc SELECT …` 등)
///   서버가 그대로 거절할 문장이므로 확인 대상이 아니다(`nsql_core::is_statement_start` · SQL Server·ODBC·Access는 프로시저 이름 호출이
///   가능해 늘 확인) · PL/SQL 라벨 `<<x>>`로 시작하는 블록은 문장이다.
/// ★ D-434(10-31 · T-457): 그 방언의 **추가 조회 머리**(`Caps.syntax.query_heads` · PG `TABLE t` · DuckDB·ClickHouse `FROM t`)는 조회 =
///   확인 없음 · 다른 방언에서 같은 낱말은 종전(문장 시작 목록에 있으면 확인).
pub(crate) fn prod_confirm_needed(
    prod: bool,
    setting_on: bool,
    dialect: nsql_core::Dialect,
    items: &[String],
) -> bool {
    prod && setting_on
        && items.iter().any(|sql| {
            let k = nsql_core::first_keyword(sql);
            let labeled = sql.trim_start().starts_with("<<");
            !k.is_empty()
                && (labeled || is_client_only(sql) || nsql_core::is_statement_start(dialect, &k))
                && (!is_client_only(sql) || is_conntype_cmd(sql))
                // 작업 단위 전환(`ALTER SESSION SET CURRENT_SCHEMA` · `SET search_path`)은 데이터 변경이 아니다(10-01 ⑮).
                && !is_context_switch(sql)
                && !nsql_core::is_query_head(dialect, &k)
                && !matches!(
                    k.as_str(),
                    "SELECT"
                        | "WITH"
                        | "EXPLAIN"
                        | "SHOW"
                        | "DESC"
                        | "DESCRIBE"
                        | "VALUES"
                        | "PRAGMA"
                        // `USE db` = 세션 문맥 전환(데이터 변경 아님 · 10-01 ⑫ 툴바 작업 단위).
                        | "USE"
                )
        })
}

/// 실행한 DDL의 탐색기 반영을 **커밋까지 미루는가**(docs/57 D-107 · 순수 판정): 트랜잭션 DDL 방언 · 수동 커밋 · 설정 켬이
/// 모두 참일 때만. 하나라도 거짓이면 실행이 끝난 직후 반영한다.
pub(crate) fn ddl_waits_for_commit(transactional: bool, autocommit: bool, on_commit: bool) -> bool {
    transactional && !autocommit && on_commit
}

#[cfg(test)]
mod tab_conn_label_tests {
    use super::{path_file_name, short_dir, status_conn_desc, tab_conn_label};

    fn spec(user: Option<&str>, host: Option<&str>, db: Option<&str>) -> nsql_script::ConnectSpec {
        nsql_script::ConnectSpec {
            user: user.map(str::to_string),
            host: host.map(str::to_string),
            database: db.map(str::to_string),
            ..Default::default()
        }
    }

    /// 프로필 이름 > 계정@호스트 > 호스트 > 계정 > DB > 설명(09-28).
    #[test]
    fn label_priority() {
        let s = spec(Some("APPDB"), Some("172.16.1.58"), Some("APPDB"));
        assert_eq!(tab_conn_label("Repository", Some(&s), "x"), "Repository");
        assert_eq!(tab_conn_label("  ", Some(&s), "x"), "APPDB@172.16.1.58");
        assert_eq!(
            tab_conn_label("", Some(&spec(None, Some("h"), None)), "x"),
            "h"
        );
        assert_eq!(
            tab_conn_label("", Some(&spec(Some("u"), None, None)), "x"),
            "u"
        );
        assert_eq!(
            tab_conn_label("", Some(&spec(None, None, Some("mem"))), "x"),
            "mem"
        );
        assert_eq!(
            tab_conn_label("", None, "sqlite://:memory:"),
            "sqlite://:memory:"
        );
    }

    /// 파일 기반 DB 직접 연결(프로필 없음) = 파일 이름만 · 폴더는 대폭 줄임(사용자 10-04).
    #[test]
    fn file_db_labels_are_short() {
        let long = "/private/tmp/claude-501/x/406c4fd4/scratchpad/cap.sqlite";
        assert_eq!(
            tab_conn_label("", Some(&spec(None, None, Some(long))), "x"),
            "cap.sqlite"
        );
        assert_eq!(path_file_name(r"C:\data\app\shop.db"), "shop.db");
        assert_eq!(path_file_name("mem"), "mem");
        assert_eq!(path_file_name(":memory:"), ":memory:");
        assert_eq!(path_file_name("sqlite:///a/b/c.db"), "c.db");
        assert_eq!(status_conn_desc(true, "sqlite:///a/b/c.db"), "c.db");
        assert_eq!(status_conn_desc(false, "u@h:1521/svc"), "u@h:1521/svc");
        // 폴더: 홈 = `~` · 가운데 생략 · 마지막 폴더만.
        let home = Some("/Users/kim");
        assert_eq!(short_dir("/Users/kim", home, 1), "~");
        assert_eq!(short_dir("/Users/kim/data", home, 1), "~/data");
        assert_eq!(short_dir("/Users/kim/a/b/data", home, 1), "~/…/data");
        // 홈과 앞 글자만 같은 폴더는 홈이 아니다.
        assert_eq!(short_dir("/Users/kimchi/data", home, 1), "/Users/…/data");
        assert_eq!(
            short_dir("/private/tmp/claude-501/x/406c4fd4/scratchpad", home, 1),
            "/private/…/scratchpad"
        );
        assert_eq!(short_dir("/var/db", None, 1), "/var/db");
        assert_eq!(
            short_dir(r"C:\Users\kim\a\b\db", Some(r"C:\Users\kim"), 1),
            r"~\…\db"
        );
        assert_eq!(short_dir(r"D:\data\a\b\db", None, 1), r"D:\…\db");
    }
}

#[cfg(test)]
mod tests {
    /// 딸린 결과 탭 판정(MC/DC) — 첫 결과인가 · 같은 문장인가 · 문장마다 탭 설정인가.
    #[test]
    fn extra_result_slot_rules() {
        use super::extra_result_slot as f;
        assert_eq!(f(None, 0, 0, true), None, "첫 결과 = 시작 탭(설정과 무관)");
        assert_eq!(f(None, 0, 0, false), None);
        assert_eq!(f(Some(0), 0, 0, false), Some(0), "같은 문장의 두 번째 결과");
        assert_eq!(f(Some(0), 0, 1, false), Some(1), "세 번째 = 둘째 딸린 탭");
        assert_eq!(
            f(Some(0), 1, 1, false),
            None,
            "다른 문장 · 설정 끔 = 덮는다(종전)"
        );
        assert_eq!(
            f(Some(0), 1, 1, true),
            Some(1),
            "다른 문장 · 설정 켬 = 딸린 탭(D-138)"
        );
    }

    /// 오류 표기 방언(MC/DC) — 조건 둘(접속됨 · 대상 방언 있음)이 각각 혼자 결과를 바꾼다.
    #[test]
    fn error_dialect_mcdc() {
        use super::error_dialect as f;
        use nsql_core::Dialect::{Oracle, Sqlite};
        // 기준: 미접속 + 대상 있음 → 대상.
        assert_eq!(f(false, Oracle, Some(Sqlite)), Sqlite);
        // 접속됨만 뒤집음 → 세션.
        assert_eq!(f(true, Oracle, Some(Sqlite)), Oracle);
        // 대상 없음만 뒤집음 → 세션.
        assert_eq!(f(false, Oracle, None), Oracle);
    }

    /// 접속 유형: 운영 = 더 엄격한 쪽 · 그 외 = 전역 그대로 / 실행 확인 = 운영 · 설정 · 변경 문장 셋이 모두 참일 때만.
    #[test]
    fn conn_env_rules() {
        use super::{prod_confirm_needed as need, tx_limits_for as lim};
        assert_eq!(lim(false, (10, 30), (5, 10)), (10, 30));
        assert_eq!(lim(true, (10, 30), (5, 10)), (5, 10));
        assert_eq!(
            lim(true, (3, 8), (5, 10)),
            (3, 8),
            "전역이 더 엄격하면 전역"
        );
        use nsql_core::Dialect as D;
        let need = |p: bool, s: bool, items: &[String]| need(p, s, D::Oracle, items);
        let dml = vec!["select 1".to_string(), "update t set a = 1".to_string()];
        let ro = vec![
            "select 1".to_string(),
            "with x as (select 1) select * from x".to_string(),
        ];
        assert!(need(true, true, &dml));
        assert!(!need(false, true, &dml), "운영 아님");
        assert!(!need(true, false, &dml), "설정 끔");
        assert!(!need(true, true, &ro), "조회만");
        // ★ D-424(10-30): 명백한 구문 오류(첫 낱말이 문장 시작이 아님) = 확인 없이 서버로 → 서버 오류 · 라벨 블록·DuckDB FROM-first는 문장.
        let broken = vec!["abc select 1 from dual".to_string()];
        assert!(!need(true, true, &broken), "구문 오류 = 확인 없음");
        assert!(
            !need(true, true, &["1 update t set a = 1".to_string()]),
            "숫자로 시작 = 구문 오류"
        );
        assert!(
            super::prod_confirm_needed(true, true, D::Mssql, &broken),
            "SQL Server = 프로시저 이름 호출일 수 있어 확인"
        );
        assert!(
            super::prod_confirm_needed(true, true, D::Odbc, &broken),
            "ODBC = 모름 = 확인"
        );
        assert!(
            need(true, true, &["<<lbl>> begin null; end;".to_string()]),
            "PL/SQL 라벨 블록 = 문장"
        );
        // ★ D-434(10-31 · T-457): 방언의 추가 조회 머리 = 조회 = 확인 없음 · 다른 방언에서 같은 낱말 = 종전(문장 시작 = 확인) —
        //   조건별 독립 영향 쌍 = (낱말 FROM/TABLE) × (방언 맞음/다름).
        let from_t = vec!["from t".to_string()];
        let table_t = vec!["table t".to_string()];
        assert!(
            !super::prod_confirm_needed(true, true, D::Duckdb, &from_t),
            "DuckDB FROM-first = 조회 = 확인 없음"
        );
        assert!(
            !super::prod_confirm_needed(true, true, D::Clickhouse, &from_t),
            "ClickHouse FROM-first = 조회"
        );
        assert!(
            !super::prod_confirm_needed(true, true, D::Postgres, &table_t),
            "PG TABLE t = 조회"
        );
        assert!(
            need(true, true, &from_t),
            "Oracle `from t` = 문장 시작 목록에 있음 = 종전대로 확인"
        );
        assert!(
            need(true, true, &table_t),
            "Oracle `table t` = 종전대로 확인"
        );
        assert!(
            super::prod_confirm_needed(true, true, D::Duckdb, &table_t),
            "DuckDB `table t` = 추가 머리 아님 = 종전대로 확인"
        );
        assert!(
            super::prod_confirm_needed(true, true, D::Postgres, &from_t),
            "PG `from t` = 추가 머리 아님 = 종전대로 확인"
        );
        assert!(
            !super::prod_confirm_needed(true, true, D::Duckdb, &["from t select a".to_string()]),
            "머리만 본다(FROM-first 뒤 SELECT)"
        );
        assert!(
            !need(true, true, &["-- note\nabc select 1".to_string()]),
            "주석 뒤 첫 낱말로 판정"
        );
        // ★ 10-01: 클라이언트 전용 명령은 서버를 바꾸지 않는다 → 운영 확인 없음 · EXEC는 서버로 간다 → 확인.
        let client = vec![
            "SET AUTOCOMMIT OFF".to_string(),
            "SHOW CONN".to_string(),
            "DEFINE x = 1".to_string(),
            "PROMPT hello".to_string(),
        ];
        assert!(!need(true, true, &client), "클라이언트 전용 명령");
        assert!(
            need(true, true, &["EXEC p_run()".to_string()]),
            "EXEC = 서버"
        );
        // 운영에서 유형을 내리는 `CONNTYPE`(같은 값은 앞 단계에서 빠진다) = 확인(사용자 10-01).
        assert!(
            need(true, true, &["CONNTYPE tst".to_string()]),
            "운영 해제 = 확인"
        );
        assert!(
            need(true, true, &["set conntype none".to_string()]),
            "SET 형도"
        );
        assert!(
            !need(false, true, &["CONNTYPE prd".to_string()]),
            "운영 아닌 곳에서 올리기 = 바로"
        );
        assert!(
            need(
                true,
                true,
                &["CONNTYPE tst".to_string(), "delete from t".to_string()]
            ),
            "섞이면 확인"
        );
    }

    /// 12-31 실서버(링크 카드): 3부 이름의 DB 한정자를 본문에서 읽는다 · 2부 이하 = 없음 · 인용은 벗긴다.
    #[test]
    fn qualified_db_reads_the_database_part_of_three_part_names() {
        let q = qualified_db;
        assert_eq!(
            q("SELECT * FROM [APPDB_B].dbo.T1").as_deref(),
            Some("APPDB_B")
        );
        assert_eq!(q("from APPDB_B..T1").as_deref(), Some("APPDB_B"));
        assert_eq!(q("from srv.APPDB_B.dbo.[T 1]").as_deref(), Some("APPDB_B"));
        assert_eq!(
            q("from \"APPDB_B\".\"dbo\".\"T1\"").as_deref(),
            Some("APPDB_B")
        );
        assert_eq!(q("from dbo.T1"), None);
        assert_eq!(q("from T1"), None);
        assert_eq!(
            q("select a.b, x from T1"),
            None,
            "앞 낱말의 점은 이 이름의 한정자가 아니다"
        );
        assert_eq!(q(""), None);
        assert_eq!(q("from B].dbo.T1"), None, "안 닫힌 인용 = 모름");
    }

    /// ★ 탭 전환 판정 MC/DC(10-01 ⑯): 탭 값 > 기본값 · 같으면 없음 · 둘 다 없으면 없음.
    /// 그리드 편집의 DB 판정 MC/DC(12-30): 방언 · 결과 DB 를 앎 · 이름 부분 수 · 세션 DB 일치 — 하나씩만 바꿔 결과가 뒤집힌다.
    #[test]
    fn grid_other_db_blocks_two_part_names_after_a_db_switch() {
        let f = grid_other_db;
        let ms = Dialect::Mssql;
        assert!(
            f(ms, "dbo.T", Some("APPDB_A"), Some("APPDB_B")),
            "기준 = 막음"
        );
        assert!(
            !f(Dialect::Mysql, "dbo.T", Some("APPDB_A"), Some("APPDB_B")),
            "방언"
        );
        assert!(!f(ms, "dbo.T", None, Some("APPDB_B")), "결과 DB 모름");
        assert!(
            !f(ms, "APPDB_A.dbo.T", Some("APPDB_A"), Some("APPDB_B")),
            "3부 이름"
        );
        assert!(
            !f(ms, "dbo.T", Some("APPDB_A"), Some("appdb_a")),
            "같은 DB(대소문자 무시)"
        );
        assert!(f(ms, "T", Some("APPDB_A"), None), "세션 DB 모름 = 막음");
        assert!(
            f(ms, "[dbo].[a.b]", Some("APPDB_A"), Some("APPDB_B")),
            "인용 안의 점은 부분이 아님"
        );
        assert_eq!(name_parts("[x.y].[dbo].[T]"), 3);
        assert_eq!(name_parts("\"a.b\".c"), 2);
        assert_eq!(name_parts("T"), 1);
    }

    #[test]
    fn other_db_blocks_only_a_known_mismatch_on_sql_server() {
        use Dialect::*;
        // 조건 셋(방언 · 객체 DB 있음 · 세션 DB 와 다름)을 하나씩 뒤집는다(MC/DC).
        assert!(other_db(Mssql, "APPDB_B", Some("APPDB_A")), "다른 DB");
        assert!(!other_db(Oracle, "APPDB_B", Some("APPDB_A")), "방언");
        assert!(!other_db(Mssql, "", Some("APPDB_A")), "객체 DB 모름");
        assert!(!other_db(Mssql, "APPDB_A", Some("APPDB_A")), "같은 DB");
        assert!(
            !other_db(Mssql, "appdb_a", Some("APPDB_A")),
            "대소문자만 다름"
        );
        assert!(other_db(Mssql, "APPDB_A", None), "세션 DB 를 모르면 막는다");
        assert!(!other_db(Mssql, "", None));
    }

    #[test]
    fn unit_to_apply_rules() {
        use super::unit_to_apply as f;
        assert_eq!(
            f(Some("A"), Some("D"), Some("D")).as_deref(),
            Some("A"),
            "탭이 기억한 값 우선"
        );
        assert_eq!(
            f(None, Some("D"), Some("A")).as_deref(),
            Some("D"),
            "새 탭 = 기본값으로 되돌림"
        );
        assert_eq!(
            f(None, Some("D"), Some("d")),
            None,
            "같으면(대소문자 무관) 없음"
        );
        assert_eq!(f(Some("A"), None, Some("A")), None);
        assert_eq!(
            f(None, None, Some("A")),
            None,
            "기본값 모르면 건드리지 않음"
        );
        assert_eq!(f(Some(""), Some("D"), Some("A")), None, "빈 값 = 없음");
    }

    /// ★ 툴바 작업 단위(10-01 ⑫): 방언별 값·편집 가능 여부 · USE 문장 인용.
    /// ★ 10-11 ■ 문지기 — 조건 3의 독립 영향 쌍(페이지 페치만 진행 중이어도 ■가 동작해야 한다).
    #[test]
    fn stop_applies_covers_page_fetch() {
        use super::stop_applies;
        assert!(!stop_applies(false, false, false), "아무것도 없으면 무시");
        assert!(stop_applies(true, false, false), "실행 중");
        assert!(stop_applies(false, true, false), "전체 조회 중");
        assert!(
            stop_applies(false, false, true),
            "페이지 페치 중(스크롤 끝 자동 · 엄격 재질의)"
        );
    }

    #[test]
    fn db_unit_by_dialect() {
        use super::{db_unit, use_sql};
        let sp =
            |db: Option<&str>, schema: Option<&str>, user: Option<&str>| nsql_script::ConnectSpec {
                database: db.map(str::to_string),
                schema: schema.map(str::to_string),
                user: user.map(str::to_string),
                ..Default::default()
            };
        let o = sp(Some("APPDB"), None, Some("appdb"));
        assert_eq!(
            db_unit(Some(Dialect::Oracle), Some(&o), None, Some("APPDB_SB")),
            ("APPDB_SB".into(), true),
            "서버가 말한 스키마 · 바꿀 수 있음(⑮)"
        );
        assert_eq!(
            db_unit(
                Some(Dialect::Oracle),
                Some(&o),
                Some("EDU01"),
                Some("APPDB_SB")
            ),
            ("EDU01".into(), true),
            "세션이 전환한 값이 메타보다 먼저(⑳)"
        );
        assert_eq!(
            db_unit(Some(Dialect::Oracle), Some(&o), None, None),
            ("APPDB".into(), true),
            "없으면 계정 대문자"
        );
        assert_eq!(
            use_sql(Dialect::Oracle, "APPDB_SB").as_deref(),
            Some("ALTER SESSION SET CURRENT_SCHEMA = APPDB_SB")
        );
        assert_eq!(
            use_sql(Dialect::Oracle, "Sb").as_deref(),
            Some("ALTER SESSION SET CURRENT_SCHEMA = \"Sb\"")
        );
        assert!(super::is_context_switch(
            "ALTER SESSION SET CURRENT_SCHEMA = X"
        ));
        assert!(!super::is_context_switch("ALTER TABLE t ADD c INT"));
        let m = sp(Some("PLANDB_MS"), None, Some("APPDB_MS"));
        assert_eq!(
            db_unit(Some(Dialect::Mssql), Some(&m), Some("APPDB_MS"), None),
            ("APPDB_MS".into(), true),
            "USE 뒤 현재 DB"
        );
        assert_eq!(
            db_unit(Some(Dialect::Mssql), Some(&m), None, None),
            ("PLANDB_MS".into(), true),
            "아직 모르면 프로필 DB"
        );
        assert_eq!(
            db_unit(
                Some(Dialect::Mssql),
                Some(&sp(None, None, None)),
                None,
                None
            ),
            ("-".into(), true)
        );
        assert_eq!(
            db_unit(
                Some(Dialect::Mysql),
                Some(&sp(Some("shop"), None, None)),
                None,
                Some("sales")
            ),
            ("sales".into(), true)
        );
        assert_eq!(
            db_unit(
                Some(Dialect::Postgres),
                Some(&sp(Some("repodb"), None, None)),
                None,
                Some("public")
            ),
            ("repodb".into(), false),
            "PG = DB 고정"
        );
        assert_eq!(
            db_unit(
                Some(Dialect::Sqlite),
                Some(&sp(Some("C:\\x\\demo.sqlite"), None, None)),
                None,
                None
            ),
            ("demo.sqlite".into(), false)
        );
        assert_eq!(db_unit(None, None, None, None), ("-".into(), false));
        assert_eq!(
            use_sql(Dialect::Mssql, "a]b").as_deref(),
            Some("USE [a]]b]")
        );
        assert_eq!(
            use_sql(Dialect::Mysql, "a`b").as_deref(),
            Some("USE `a``b`")
        );
        assert!(use_sql(Dialect::Postgres, "x").is_none());
    }

    /// ★ 유형 변경 2단 확인 MC/DC(10-01): 설정 · 지금 = 운영 · 새 값 ≠ 운영 셋이 모두 참일 때만.
    #[test]
    fn env_change_confirm_mcdc() {
        use super::env_change_needs_confirm as f;
        use nsql_script::ConnEnv as E;
        assert!(f(Some(E::Prod), Some(E::Test), true));
        assert!(f(Some(E::Prod), None, true), "운영 → 없음");
        assert!(!f(Some(E::Prod), Some(E::Test), false), "설정 끔");
        assert!(!f(Some(E::Test), Some(E::Dev), true), "운영 아님");
        assert!(!f(None, Some(E::Prod), true), "올리기");
        assert!(
            !f(Some(E::Prod), Some(E::Prod), true),
            "같은 값(앞 단계에서 변경 없음)"
        );
    }

    /// ★ 프로필 유형 변경 걸음 MC/DC(T-357 G8): 무장 = "운영을 내림 · 설정 켬 · 무장 안 됨 · 강제 아님" 넷이 모두 참일 때만.
    #[test]
    fn profile_env_step_mcdc() {
        use super::{profile_env_step as f, ProfileEnvStep as S};
        use nsql_script::ConnEnv as E;
        // 기준: 넷 모두 참 → 무장.
        assert_eq!(f(Some(E::Prod), Some(E::Dev), true, false, false), S::Arm);
        assert_eq!(
            f(Some(E::Prod), None, true, false, false),
            S::Arm,
            "운영 → 없음"
        );
        // 조건을 하나씩 뒤집으면 저장.
        assert_eq!(
            f(Some(E::Test), Some(E::Dev), true, false, false),
            S::Apply,
            "운영 아님"
        );
        assert_eq!(
            f(Some(E::Prod), Some(E::Dev), false, false, false),
            S::Apply,
            "설정 끔"
        );
        assert_eq!(
            f(Some(E::Prod), Some(E::Dev), true, true, false),
            S::Apply,
            "확인 창 안의 같은 선택"
        );
        assert_eq!(
            f(Some(E::Prod), Some(E::Dev), true, false, true),
            S::Apply,
            "토스트 [실행]"
        );
        // 올리기 = 바로 · 같은 값 = 쓰지 않음(무장 · 강제여도).
        assert_eq!(
            f(None, Some(E::Prod), true, false, false),
            S::Apply,
            "올리기"
        );
        assert_eq!(f(Some(E::Prod), Some(E::Prod), true, false, false), S::Noop);
        assert_eq!(f(Some(E::Prod), Some(E::Prod), true, true, true), S::Noop);
    }

    /// ★ 실행 필요 판단(10-01): 지금 유형과 같은 `CONNTYPE`만 변경 없음 · 다른 값·모르는 값·SQL은 실행 대상.
    #[test]
    fn noop_items_rules() {
        use super::{is_noop_item as noop, run_needed_items as needed};
        use nsql_script::ConnEnv as E;
        assert!(noop("CONNTYPE prd", Some(E::Prod)));
        assert!(
            noop("set conntype production;", Some(E::Prod)),
            "SET 형 · 정식 용어 · 끝 세미콜론"
        );
        assert!(noop("CONNTYPE none", None));
        assert!(noop("CONNTYPE -", None));
        assert!(!noop("CONNTYPE tst", Some(E::Prod)), "다른 값 = 변경");
        assert!(
            !noop("CONNTYPE bogus", Some(E::Prod)),
            "모르는 값 = 실행해서 오류를 낸다"
        );
        assert!(!noop("CONNTYPE prd", None), "없음 → 운영 = 변경");
        assert!(!noop("SHOW CONN", Some(E::Prod)));
        assert!(!noop("update t set a = 1", Some(E::Prod)));
        let items = vec![
            "CONNTYPE prd".to_string(),
            "SHOW CONN".to_string(),
            "SET CONNTYPE PRD".to_string(),
        ];
        assert_eq!(needed(&items, Some(E::Prod)), vec!["SHOW CONN".to_string()]);
        assert!(
            needed(&items[..1], Some(E::Prod)).is_empty(),
            "전부 변경 없음 = 실행할 것 없음"
        );
        assert_eq!(
            needed(&items, Some(E::Test)).len(),
            3,
            "유형이 다르면 전부 실행"
        );
    }

    /// MC/DC: 세 조건 각각이 혼자서 결과를 뒤집는 쌍.
    #[test]
    fn ddl_waits_for_commit_mcdc() {
        use super::ddl_waits_for_commit as f;
        assert!(f(true, false, true));
        assert!(!f(false, false, true), "방언");
        assert!(!f(true, true, true), "자동 커밋");
        assert!(!f(true, false, false), "설정");
    }

    /// docs/56 L2 — 유휴 미커밋 판정 MC/DC.
    #[test]
    fn tx_guard_step_mcdc() {
        use super::{tx_guard_step, TxGuardIn, TxGuardStep, TxIdleAction};
        use std::time::Duration;
        let min = |m: u64| Duration::from_secs(m * 60);
        let base = TxGuardIn {
            pending: true,
            blocked: false,
            idle: min(12),
            stale_min: 10,
            remind_min: 10,
            action: TxIdleAction::Rollback,
            limit_min: 30,
            since_warn: None,
            snoozed: false,
            counting: None,
        };
        assert_eq!(
            tx_guard_step(base),
            TxGuardStep::Warn,
            "10분 넘음 · 첫 경고"
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                pending: false,
                ..base
            }),
            TxGuardStep::None
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                blocked: true,
                ..base
            }),
            TxGuardStep::None
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                idle: min(9),
                ..base
            }),
            TxGuardStep::None,
            "아직"
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                snoozed: true,
                ..base
            }),
            TxGuardStep::None,
            "미룸"
        );
        let warned = TxGuardIn {
            since_warn: Some(min(3)),
            ..base
        };
        assert_eq!(tx_guard_step(warned), TxGuardStep::None, "재알림 간격 전");
        assert_eq!(
            tx_guard_step(TxGuardIn {
                since_warn: Some(min(10)),
                idle: min(22),
                ..base
            }),
            TxGuardStep::Warn,
            "재알림"
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                since_warn: Some(min(50)),
                remind_min: 0,
                idle: min(25),
                ..base
            }),
            TxGuardStep::None,
            "remind 0 = 한 번만"
        );
        let over = TxGuardIn {
            idle: min(31),
            since_warn: Some(min(1)),
            ..base
        };
        assert_eq!(tx_guard_step(over), TxGuardStep::StartCountdown);
        assert_eq!(
            tx_guard_step(TxGuardIn {
                action: TxIdleAction::Warn,
                since_warn: Some(min(1)),
                ..over
            }),
            TxGuardStep::None,
            "경고만 = 자동 처리 없음"
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                snoozed: true,
                ..over
            }),
            TxGuardStep::None,
            "연장 중에는 카운트다운도 쉼"
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                counting: Some(Duration::from_secs(20)),
                ..over
            }),
            TxGuardStep::Counting
        );
        assert_eq!(
            tx_guard_step(TxGuardIn {
                counting: Some(Duration::ZERO),
                ..over
            }),
            TxGuardStep::Fire
        );
        assert_eq!(TxIdleAction::parse("warn"), TxIdleAction::Warn);
        assert_eq!(TxIdleAction::parse("bogus"), TxIdleAction::Rollback);
    }

    /// D16 — 전용/공유 · 묶인 탭 수: 조건별 독립 영향.
    /// 이름 하나뿐인 스펙만 프로필 이름이다 — 호스트·DB·방언·비밀번호 중 하나라도 있으면 아니다.
    #[test]
    fn bare_profile_name_is_a_lone_name() {
        let p = |s: &str| nsql_script::ConnectSpec::parse(s).expect("spec");
        assert_eq!(bare_profile_name(&p("PLANDB")), Some("PLANDB"));
        assert_eq!(bare_profile_name(&p("DEMO-DB")), Some("DEMO-DB"));
        assert_eq!(bare_profile_name(&p("scott@orcl")), None, "호스트가 있다");
        assert_eq!(
            bare_profile_name(&p("scott/tiger")),
            None,
            "비밀번호가 있다"
        );
        assert_eq!(bare_profile_name(&p("oracle://u@h:1521/s")), None);
    }

    /// MC/DC: 셋이 (같은 서버 · 재접속 설정 끔 · 자격 그대로)일 때만 유지 — 하나씩 뒤집으면 다시 접속.
    #[test]
    fn keep_same_session_mcdc() {
        assert!(keep_same_session(true, false, false));
        assert!(!keep_same_session(false, false, false), "다른 서버");
        assert!(!keep_same_session(true, true, false), "명시적 재접속 설정");
        assert!(!keep_same_session(true, false, true), "자격이 바뀌었다");
    }

    /// MC/DC: 다섯 조건이 모두 맞을 때만 거둔다 — 하나씩 뒤집으면 남긴다.
    /// 전용 세션 해제의 첫 판정(MC/DC) — 미커밋 유무가 묻기/거부를 켜고 · "지금 세션인가"가 둘을 가른다.
    #[test]
    fn private_disconnect_step_mcdc() {
        use super::{private_disconnect_step as f, PrivateDisc as D};
        assert_eq!(f(true, false), D::Proceed);
        assert_eq!(f(false, false), D::Proceed, "미커밋 없음 = 세션 무관");
        assert_eq!(f(true, true), D::Ask, "has_pending 단독으로 Proceed → Ask");
        assert_eq!(
            f(false, true),
            D::Refuse,
            "is_current 단독으로 Ask → Refuse"
        );
    }

    /// ★ 문지기 우회 방지(T-122): 호스트 소스 어디에도 워커 큐에 직접 넣는 호출이 없어야 한다 — DB 작업은
    /// `Sess::submit(증표)` · 통제 명령은 `Sess::control`뿐. 문지기를 일부러 지나지 않는 `pass_queued`는 접속 넷으로 고정한다
    /// (늘려야 하면 이유를 적고 이 수를 고친다 · docs/52 §3).
    #[test]
    fn no_host_code_bypasses_the_gate() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).expect("src").flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        walk(&root, &mut files);
        assert!(files.len() > 20, "소스를 못 찾았다: {}", root.display());
        // 낱말을 쪼개 적는다 — 이 시험 파일 자신이 걸리지 않게.
        let direct = [concat!("worker", ".dispatch("), concat!("worker", ".send(")];
        let queued = concat!(".pass_", "queued(");
        let mut queued_uses = 0;
        for f in &files {
            let text = std::fs::read_to_string(f).expect("read");
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let squeezed: String = text.split_whitespace().collect();
            for d in direct {
                let n = squeezed.matches(d).count();
                // `sessions.rs`의 `submit`·`control` 두 곳만 허용.
                let allowed = if name == "sessions.rs" && d.ends_with("dispatch(") {
                    2
                } else {
                    0
                };
                assert_eq!(
                    n,
                    allowed,
                    "{} 에 `{d}` {n}곳 - Sess::submit/control을 쓴다",
                    f.display()
                );
            }
            queued_uses += squeezed.matches(queued).count();
        }
        assert_eq!(
            queued_uses, 4,
            "pass_queued 사용처(접속 넷: login_place · connect_quietly · 기동 인자 2)"
        );
    }

    #[test]
    fn reap_on_disconnect_mcdc() {
        assert!(reap_on_disconnect(true, false, false, true, false));
        assert!(
            !reap_on_disconnect(false, false, false, true, false),
            "공유 세션"
        );
        assert!(
            !reap_on_disconnect(true, true, false, true, false),
            "유휴로 닫힘"
        );
        assert!(
            !reap_on_disconnect(true, false, true, true, false),
            "사용자가 미연결로"
        );
        assert!(
            !reap_on_disconnect(true, false, false, false, false),
            "개별 모드"
        );
        assert!(
            !reap_on_disconnect(true, false, false, true, true),
            "CONNECT 실패로 잃음"
        );
    }

    #[test]
    fn disconnect_plan_mcdc() {
        use super::{disconnect_plan, DisconnectPlan};
        assert_eq!(
            disconnect_plan(true, 5),
            DisconnectPlan::Private,
            "전용이면 탭 수 무관"
        );
        assert_eq!(disconnect_plan(false, 1), DisconnectPlan::SharedAlone);
        assert_eq!(disconnect_plan(false, 0), DisconnectPlan::SharedAlone);
        assert_eq!(disconnect_plan(false, 2), DisconnectPlan::SharedAsk);
    }

    use super::*;

    #[test]
    fn mode_parses_with_shared_default() {
        assert_eq!(SessionMode::parse(None), SessionMode::Shared);
        assert_eq!(SessionMode::parse(Some("shared")), SessionMode::Shared);
        assert_eq!(
            SessionMode::parse(Some("per-editor")),
            SessionMode::PerEditor
        );
        assert_eq!(SessionMode::parse(Some("per-tab")), SessionMode::PerEditor);
        assert_eq!(SessionMode::parse(Some("?")), SessionMode::Shared);
    }

    /// 프로필 이름 · 접속 문자열(따옴표) 둘 다 · 첫 접속 명령만 본다 · `CONNECT BY` 조각은 접속이 아니다.
    #[test]
    fn connect_intent_finds_first_connection_command() {
        assert_eq!(connect_intent("select 1 from dual;"), None);
        let Some(ConnectIntent::Connect(s)) = connect_intent("CONNECT prod\nselect 1;") else {
            panic!("profile name");
        };
        assert_eq!(s.user.as_deref(), Some("prod"));
        assert!(s.host.is_none());
        let Some(ConnectIntent::Connect(s)) =
            connect_intent("select 1;\nconnect \"oracle:192.0.0.1:1521/DB\"\n")
        else {
            panic!("connection string");
        };
        assert_eq!(s.dialect, Some(Dialect::Oracle));
        assert_eq!(s.host.as_deref(), Some("192.0.0.1"));
        assert_eq!(
            connect_intent("disconnect\nconnect prod\n"),
            Some(ConnectIntent::Disconnect)
        );
        assert_eq!(
            connect_intent("SELECT 1 FROM t\nSTART WITH a IS NULL\nCONNECT BY PRIOR a = b;"),
            None
        );
        assert_eq!(connect_intent("CONNECT BY PRIOR a = b;"), None);
    }

    /// D1 MC/DC: private · bound · bound_alive 각각이 단독으로 결과를 바꾼다.
    #[test]
    fn mcdc_route_tab() {
        // 기준: 전용 없음 · 묶임 있음 · 살아 있음 → 묶인 세션.
        assert_eq!(route_tab(None, Some(7), true, 1), 7);
        assert_eq!(route_tab(Some(9), Some(7), true, 1), 9, "private만 뒤집음");
        assert_eq!(route_tab(None, None, true, 1), 1, "bound만 뒤집음");
        assert_eq!(
            route_tab(None, Some(7), false, 1),
            1,
            "bound_alive만 뒤집음"
        );
    }

    fn sv(id: u64) -> SharedView {
        SharedView {
            id,
            same_server: false,
            connected: true,
            blocked: false,
            idle_closed: false,
            bound_tabs: 0,
        }
    }

    /// D2 MC/DC: 같은 서버(중복 금지) · 바쁨 · 재활용 조건 4개 · 상한.
    #[test]
    fn mcdc_login_plan() {
        let with = |f: fn(&mut SharedView)| {
            let mut s = sv(1);
            f(&mut s);
            s
        };
        // ① 같은 서버 + 접속됨 → Use · same_server만 끄면 New · blocked만 켜면 Busy.
        assert_eq!(
            login_plan(&[with(|s| s.same_server = true)], 4),
            LoginPlan::Use(1)
        );
        assert_eq!(login_plan(&[sv(1)], 4), LoginPlan::New);
        assert_eq!(
            login_plan(
                &[with(|s| {
                    s.same_server = true;
                    s.blocked = true;
                })],
                4
            ),
            LoginPlan::Busy(1)
        );
        // 같은 서버라도 "살아 있는 근거"(connected ∨ idle_closed ∨ blocked)가 하나도 없으면 중복이 아니다 → 재활용.
        let dead_same = with(|s| {
            s.same_server = true;
            s.connected = false;
        });
        assert_eq!(login_plan(&[dead_same], 4), LoginPlan::Recycle(1));
        let idle_same = with(|s| {
            s.same_server = true;
            s.connected = false;
            s.idle_closed = true;
        });
        assert_eq!(
            login_plan(&[idle_same], 4),
            LoginPlan::Use(1),
            "idle_closed만 뒤집음"
        );
        // ② 재활용: 기준 = 끊김·한가·유휴 아님·묶인 탭 0(세션 둘) → Recycle(2).
        let dead = |f: fn(&mut SharedView)| {
            let mut s = sv(2);
            s.connected = false;
            f(&mut s);
            s
        };
        assert_eq!(login_plan(&[sv(1), dead(|_| {})], 4), LoginPlan::Recycle(2));
        assert_eq!(
            login_plan(&[sv(1), dead(|s| s.connected = true)], 4),
            LoginPlan::New
        );
        assert_eq!(
            login_plan(&[sv(1), dead(|s| s.blocked = true)], 4),
            LoginPlan::New
        );
        assert_eq!(
            login_plan(&[sv(1), dead(|s| s.idle_closed = true)], 4),
            LoginPlan::New
        );
        assert_eq!(
            login_plan(&[sv(1), dead(|s| s.bound_tabs = 2)], 4),
            LoginPlan::New
        );
        // 묶인 탭이 있어도 세션이 하나뿐이면 재활용(종전 동작: 모든 탭이 새 접속을 따른다) — only만 뒤집음.
        assert_eq!(
            login_plan(&[dead(|s| s.bound_tabs = 2)], 4),
            LoginPlan::Recycle(2)
        );
        // ③ 상한: len < max만 뒤집음.
        assert_eq!(login_plan(&[sv(1), sv(2)], 3), LoginPlan::New);
        assert_eq!(login_plan(&[sv(1), sv(2)], 2), LoginPlan::Limit);
    }

    /// D3 MC/DC: intent 종류 · is_private · private_connect.
    #[test]
    fn mcdc_placement() {
        let c = ConnectIntent::Connect(Box::default());
        let d = ConnectIntent::Disconnect;
        assert_eq!(
            placement(Some(&c), false, true, false),
            Placement::NewPrivate
        );
        assert_eq!(
            placement(Some(&c), true, true, false),
            Placement::Retarget,
            "is_private만"
        );
        assert_eq!(
            placement(Some(&c), false, false, false),
            Placement::Run,
            "private_connect만"
        );
        assert_eq!(
            placement(None, false, true, false),
            Placement::Run,
            "intent만"
        );
        assert_eq!(
            placement(Some(&c), false, true, true),
            Placement::Refuse,
            "preceded만(D-99)"
        );
        assert_eq!(
            placement(Some(&c), true, true, true),
            Placement::Retarget,
            "전용 탭은 앞 문장 허용"
        );
        assert_eq!(
            placement(Some(&c), false, false, true),
            Placement::Run,
            "설정이 꺼져 있으면 종전대로"
        );
        assert_eq!(
            placement(Some(&d), true, true, false),
            Placement::ClosePrivate
        );
        assert_eq!(
            placement(Some(&d), false, true, false),
            Placement::Run,
            "공유 탭의 DISCONNECT는 워커가"
        );
        assert_eq!(
            placement(Some(&d), true, false, false),
            Placement::ClosePrivate,
            "설정과 무관"
        );
    }

    #[test]
    fn strip_first_connect_keeps_lines_and_rest() {
        let src = "CONNECT prod\nselect 1;\nCONNECT other\n";
        let out = strip_first_connect(src);
        assert_eq!(out.lines().count(), src.lines().count());
        assert!(out.starts_with("            \nselect 1;"), "{out:?}");
        assert!(out.contains("CONNECT other"), "두 번째는 그대로");
        assert_eq!(strip_first_connect("select 1;"), "select 1;");
    }

    #[test]
    fn statements_before_connect_detects_only_server_bound_items() {
        assert!(!statements_before_connect("CONNECT prod\nselect 1;"));
        assert!(statements_before_connect("select 1;\nCONNECT prod\n"));
        assert!(statements_before_connect("EXEC :v := 1\nCONNECT prod\n"));
        // 클라이언트 명령(REM · PROMPT · DEFINE)은 서버로 가지 않는다.
        assert!(!statements_before_connect(
            "REM hi\nPROMPT x\nDEFINE a=1\nCONNECT prod\n"
        ));
        // 접속 명령이 없는 스크립트는 호출자가 intent로 먼저 거른다(여기서는 참이어도 쓰이지 않는다).
        assert!(statements_before_connect("select 1;"));
    }

    /// §6-4: 세션에 남는 것을 만드는 문장 = 참 · 평범한 조회/DML/영구 DDL = 거짓.
    #[test]
    fn session_state_classifier() {
        for s in [
            "ALTER SESSION SET NLS_DATE_FORMAT='YYYY-MM-DD'",
            "alter session set current_schema = HR",
            "SET search_path TO app",
            "SET NOCOUNT ON",
            "USE master",
            "CREATE TEMP TABLE t(a int)",
            "CREATE GLOBAL TEMPORARY TABLE g(a int) ON COMMIT PRESERVE ROWS",
            "CREATE PRIVATE TEMPORARY TABLE ora$ptt_x(a int)",
            "SELECT * INTO #t FROM emp",
            "INSERT INTO #t VALUES (1)",
            "PREPARE p AS SELECT 1",
            "LISTEN ch",
            "BEGIN pkg.init; END;",
            "DECLARE v NUMBER; BEGIN v := 1; END;",
            "EXEC sp_set_session_context 'k', 1",
            "CALL set_ctx()",
            "SELECT set_config('app.user', 'x', false)",
            "SELECT pg_advisory_lock(1)",
            "SELECT GET_LOCK('a', 1)",
            "SELECT @x := 1",
            "SET @x = 1",
            "PRAGMA foreign_keys = ON",
            "ATTACH 'a.db' AS a",
            "SELECT * INTO #tmp FROM emp",
            "INSERT INTO ##g VALUES (1)",
            "CREATE TABLE #t(a int)",
        ] {
            assert!(alters_session_state(s), "{s}");
        }
        for s in [
            "SELECT * FROM emp",
            // 접속 명령 = 클라이언트 지시(비밀번호의 `#`·`:=`는 문장이 아니다 · 사용자 09-30).
            "CONNECT oracle://EDU01:Pw#Demo2026@172.16.1.58:1521/APPDB",
            "CONNECT mssql://u:a:=b@h:1433/db",
            "DISCONNECT",
            // `#`이 이름 첫 글자가 아니면 임시 테이블이 아니다.
            "SELECT emp#, dept# FROM emp",
            "SELECT 'a#b' FROM dual",
            "UPDATE emp SET sal = sal + 1",
            "INSERT INTO t VALUES (1)",
            "DELETE FROM t",
            "CREATE TABLE t(a int)",
            "ALTER TABLE t ADD b int",
            "DROP TABLE t",
            "COMMIT",
            "WITH x AS (SELECT 1 a FROM dual) SELECT * FROM x",
        ] {
            assert!(!alters_session_state(s), "{s}");
        }
    }

    /// ★ T-123(219차): INSERT/MERGE 대상 표 추출 — 스키마 유무 · 괄호 붙은 컬럼 목록 · 따옴표 · 그 밖 문장은 None.
    #[test]
    fn insert_target_parse() {
        use super::insert_target;
        assert_eq!(
            insert_target("INSERT INTO hr.gtt_emp (id) VALUES (1)"),
            Some((Some("hr".into()), "gtt_emp".into()))
        );
        assert_eq!(
            insert_target("insert into gtt_emp(id) values (1)"),
            Some((None, "gtt_emp".into()))
        );
        assert_eq!(
            insert_target(
                "MERGE INTO \"HR\".\"T\" d USING s ON (1=1) WHEN MATCHED THEN UPDATE SET a = 1"
            ),
            Some((Some("HR".into()), "T".into()))
        );
        assert_eq!(
            insert_target("INSERT ALL INTO t1 VALUES (1) SELECT 1 FROM dual"),
            None
        );
        assert_eq!(insert_target("UPDATE t SET a = 1"), None);
        assert_eq!(insert_target("SELECT 1"), None);
    }

    /// D4 MC/DC: 다섯 조건 각각이 단독으로 "거두지 않음"을 만든다.
    #[test]
    fn mcdc_reap_shared() {
        assert!(reap_shared(false, false, false, false, 0));
        assert!(!reap_shared(true, false, false, false, 0));
        assert!(!reap_shared(false, true, false, false, 0));
        assert!(!reap_shared(false, false, true, false, 0));
        assert!(!reap_shared(false, false, false, true, 0));
        assert!(!reap_shared(false, false, false, false, 1));
    }

    /// D5 MC/DC.
    #[test]
    fn mcdc_badge_kind() {
        assert_eq!(
            badge_kind(false, false, true),
            BadgeKind::Shared,
            "공유 하나뿐이어도 보인다"
        );
        assert_eq!(
            badge_kind(true, false, true),
            BadgeKind::Private,
            "private만"
        );
        assert_eq!(
            badge_kind(false, true, true),
            BadgeKind::Shared,
            "multi_shared는 표시를 가르지 않는다"
        );
        assert_eq!(
            badge_kind(true, false, false),
            BadgeKind::Off,
            "connected만(전용)"
        );
        assert_eq!(
            badge_kind(false, true, false),
            BadgeKind::Off,
            "connected만(공유)"
        );
        assert_eq!(
            badge_kind(false, false, false),
            BadgeKind::Off,
            "미연결은 늘 보인다"
        );
    }

    /// D6 MC/DC: busy · aux · multi_caret · has_pending.
    #[test]
    fn mcdc_gate_view() {
        let open = gate_view(false, 0, false, true);
        assert_eq!(
            open,
            GateView {
                run_statement: true,
                run_other: true,
                commit: true,
                stop: false
            }
        );
        let busy = gate_view(true, 0, false, true);
        assert_eq!(
            busy,
            GateView {
                run_statement: false,
                run_other: false,
                commit: false,
                stop: true
            }
        );
        assert_eq!(
            gate_view(false, 1, false, true),
            busy,
            "aux만으로도 똑같이 막힌다"
        );
        let multi = gate_view(false, 0, true, true);
        assert!(!multi.run_statement && multi.run_other && multi.commit && !multi.stop);
        let nopend = gate_view(false, 0, false, false);
        assert!(nopend.run_statement && nopend.run_other && !nopend.commit);
    }

    /// D15 MC/DC: probe = 네 조건의 OR(각각 단독으로 켠다) · reconnect = (suspect ∨ dead) ∧ allow ∧ auto(각각 단독으로 끈다).
    #[test]
    fn mcdc_live_plan() {
        let off = live_plan(false, false, false, false, true, true);
        assert_eq!(
            off,
            LivePlan {
                probe: false,
                reconnect: false
            }
        );
        assert!(
            live_plan(true, false, false, false, true, true).probe,
            "preflight만"
        );
        assert!(
            live_plan(false, false, false, true, true, true).probe,
            "stale만"
        );
        let s = live_plan(false, true, false, false, true, true);
        assert!(s.probe && s.reconnect, "suspect = 판정 + 재접속");
        let d = live_plan(false, false, true, false, true, true);
        assert!(d.probe && d.reconnect, "dead_hint = 판정 + 재접속");
        assert!(
            !live_plan(false, true, false, false, false, true).reconnect,
            "allow만 끔(커밋/롤백)"
        );
        assert!(
            !live_plan(false, true, false, false, true, false).reconnect,
            "auto만 끔"
        );
        assert!(
            !live_plan(false, false, false, true, true, true).reconnect,
            "stale만으로는 재접속 안 함"
        );
    }

    fn input() -> IdleInput {
        IdleInput {
            dialect: Dialect::Oracle,
            private: true,
            connected: true,
            blocked: false,
            tx_open: false,
            stateful: false,
            idle: Duration::from_secs(3600),
            limit_secs: 1800,
            include_shared: false,
        }
    }

    #[test]
    fn idle_close_only_when_safe() {
        assert_eq!(idle_action(input()), IdleAction::Close);
        // 끔 · 아직 · 바쁨 · 트랜잭션 열림 · 미접속 = 유지.
        for f in [
            (|i: &mut IdleInput| i.limit_secs = 0) as fn(&mut IdleInput),
            |i| i.idle = Duration::from_secs(10),
            |i| i.blocked = true,
            |i| i.tx_open = true,
            // 세션 상태(설정·임시 데이터·패키지 상태)가 있는 세션은 닫지 않는다(D-103).
            |i| i.stateful = true,
            |i| i.connected = false,
            // SQLite는 닫지 않는다(:memory: 데이터 소실 · 서버 부하 0).
            |i| i.dialect = Dialect::Sqlite,
            // 공유 세션은 설정을 켰을 때만.
            |i| i.private = false,
        ] {
            let mut i = input();
            f(&mut i);
            assert_eq!(idle_action(i), IdleAction::Keep, "{i:?}");
        }
        let mut i = input();
        i.private = false;
        i.include_shared = true;
        assert_eq!(idle_action(i), IdleAction::Close);
    }
}

/// ★ 실행 카드 정책(docs/43 §11 · 사용자 09-22 "서버에 새 SQL이 가면 카드 · 커서 이어 읽기는 상태줄/로그만"):
/// 전체 조회는 길 수 있어 커서여도 카드 · 건수는 늘 새 SQL · 다음 페이지는 재질의일 때만.
pub(crate) fn fetch_card_policy(all: bool, count: bool, via_cursor: bool) -> bool {
    all || count || !via_cursor
}

#[cfg(test)]
mod fetch_card_tests {
    /// 09-27: 직접 실행한 COMMIT/ROLLBACK 판정 — 조건 둘(종료문 여부 · 되돌림 계열)이 각각 결과를 바꾼다.
    #[test]
    fn user_tx_end_mcdc() {
        use super::user_tx_end as f;
        assert_eq!(f("COMMIT;"), Some(true));
        assert_eq!(f("commit work"), Some(true));
        assert_eq!(f("  END TRANSACTION"), Some(true));
        assert_eq!(f("ROLLBACK;"), Some(false));
        assert_eq!(f("rollback"), Some(false));
        assert_eq!(f("ABORT"), Some(false));
        assert_eq!(
            f("ROLLBACK TO SAVEPOINT s1"),
            None,
            "세이브포인트 복귀는 트랜잭션을 끝내지 않는다"
        );
        assert_eq!(f("SAVEPOINT s1"), None);
        assert_eq!(f("UPDATE t SET a = 1"), None);
        assert_eq!(f("BEGIN"), None);
    }

    use super::fetch_card_policy;

    /// MC/DC: 전체 조회(커서여도 참) · 건수(참) · 다음 페이지 = 커서면 거짓 · 재질의면 참.
    #[test]
    fn fetch_card_policy_rules() {
        assert!(fetch_card_policy(true, false, true));
        assert!(fetch_card_policy(false, true, true));
        assert!(!fetch_card_policy(false, false, true));
        assert!(fetch_card_policy(false, false, false));
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;

    /// ★ T-31b(D-458) MC/DC: 읽기 전용 × 조회 아님 — 각 조건이 단독으로 결과를 뒤집는다 · 분류 = 조회/CTE/EXPLAIN 통과 · 변경·DDL·CALL 차단.
    #[test]
    fn read_only_gate_mcdc() {
        assert!(read_only_blocks(true, true));
        assert!(!read_only_blocks(false, true), "읽기 전용 아님 = 통과");
        assert!(!read_only_blocks(true, false), "조회만 = 통과");
        let d = Some(nsql_core::Dialect::Oracle);
        assert!(
            read_only_ok("SELECT 1 FROM dual", d)
                && read_only_ok("WITH x AS (SELECT 1 FROM dual) SELECT * FROM x", d)
        );
        assert!(read_only_ok("EXPLAIN PLAN FOR SELECT 1 FROM dual", d) && read_only_ok("  ", d));
        for s in [
            "UPDATE t SET a = 1",
            "DELETE FROM t",
            "INSERT INTO t VALUES (1)",
            "CREATE TABLE t(a INT)",
            "DROP TABLE t",
            "BEGIN NULL; END;",
            "CALL p()",
            "TRUNCATE TABLE t",
        ] {
            assert!(!read_only_ok(s, d), "{s}");
        }
    }

    #[test]
    fn hold_blocks_run_mcdc() {
        // held가 거짓이면 아무것도 안 막는다.
        assert!(!hold_blocks_run(false, false, true, true));
        // DDL = 같은 탭이든 다른 탭이든.
        assert!(hold_blocks_run(true, true, false, true));
        // 변경 = 다른 탭만.
        assert!(hold_blocks_run(true, false, true, false));
        assert!(!hold_blocks_run(true, true, true, false));
        // 조회 = 허용.
        assert!(!hold_blocks_run(true, false, false, false));
    }

    #[test]
    fn ddl_guard_blocks_mcdc() {
        assert!(ddl_guard_blocks(true, true, true));
        assert!(!ddl_guard_blocks(false, true, true));
        assert!(!ddl_guard_blocks(true, false, true));
        assert!(!ddl_guard_blocks(true, true, false));
    }

    #[test]
    /// 대기 등재 MC/DC — 조건 셋이 각각 홀로 결과를 뒤집는 쌍.
    fn tx_pending_due_mcdc() {
        // 기준: 조회·영향 0행 = 올리지 않는다.
        assert!(!tx_pending_due(false, false, Some(0)));
        assert!(!tx_pending_due(false, true, Some(0)), "0행으로 확인된 DML");
        // 트랜잭션 DDL만 참.
        assert!(tx_pending_due(true, false, Some(0)));
        // 영향 행 > 0만 참(분류와 무관).
        assert!(tx_pending_due(false, false, Some(3)));
        // DML + 행 수 모름 = 올린다 · 같은 모름이라도 DML이 아니면(호출·조회) 올리지 않는다.
        assert!(tx_pending_due(false, true, None));
        assert!(!tx_pending_due(false, false, None));
    }

    #[test]
    /// Rollback 활성 MC/DC — 조건 셋(문지기 · 확인됨 · 대기 수)이 각각 홀로 결과를 뒤집는 쌍.
    fn rollback_enabled_mcdc() {
        // 기준: 문지기 허용 · 확인 안 됨 · 대기 0 = 켜짐(종전 동작).
        assert!(rollback_enabled(true, false, 0));
        // 문지기만 뒤집음 → 꺼짐.
        assert!(!rollback_enabled(false, false, 0));
        // 확인됨만 뒤집음 → 꺼짐(되돌릴 것 없음).
        assert!(!rollback_enabled(true, true, 0));
        // 그 상태에서 대기 수만 뒤집음 → 켜짐(확인 뒤 새 변경).
        assert!(rollback_enabled(true, true, 1));
        // 문지기가 막으면 나머지와 무관.
        assert!(!rollback_enabled(false, true, 1));
    }

    #[test]
    /// 무장 게이지 진척률: 반 = 0.5 · 만료 = None · 총 0 = None.
    fn arm_ratio_progress_and_expiry() {
        let r = arm_ratio(Duration::from_millis(1500), Duration::from_millis(3000)).expect("mid");
        assert!((r - 0.5).abs() < 1e-3, "{r}");
        assert_eq!(
            arm_ratio(Duration::from_millis(3000), Duration::from_millis(3000)),
            None
        );
        assert_eq!(arm_ratio(Duration::ZERO, Duration::ZERO), None);
        assert_eq!(arm_ratio(Duration::ZERO, Duration::from_secs(1)), Some(0.0));
    }

    #[test]
    /// 운영 유형 해제(`CONNTYPE`)는 "대입·클라이언트 명령만"이 아니다 → 2단 확인을 건너뛰지 않는다(11-14 회귀).
    fn conntype_is_not_assign_only() {
        let v = |a: &[&str]| a.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
        assert!(assign_only_items(&v(&["DEFINE X = 1"])));
        assert!(!assign_only_items(&v(&["CONNTYPE tst"])));
        assert!(!assign_only_items(&v(&["SET CONNTYPE dev"])));
        assert!(!assign_only_items(&v(&["DEFINE X = 1", "CONNTYPE tst"])));
        assert!(!assign_only_items(&[]));
    }

    #[test]
    /// 무장은 건 쪽 버튼 하나만 · 유형 해제 무장(tool = false)은 어느 쪽도 아님 · 키는 방식이 다르면 다르다.
    fn prod_arm_is_per_run_mode() {
        assert_eq!(prod_arm_targets(true, false), (true, false));
        assert_eq!(prod_arm_targets(true, true), (false, true));
        assert_eq!(prod_arm_targets(false, false), (false, false));
        assert_eq!(prod_arm_targets(false, true), (false, false));
        for h in [0u64, 1, 0x8000_0000_0000_0000, u64::MAX, 0xDEAD_BEEF] {
            assert_ne!(prod_arm_key(h, false), prod_arm_key(h, true), "{h:#x}");
            assert_eq!(prod_arm_key(h, true), prod_arm_key(h, true));
        }
        assert_ne!(prod_arm_key(1, false), prod_arm_key(2, false));
    }

    #[test]
    fn commit_armed_window() {
        assert!(!commit_armed_ok(None, 5000));
        assert!(commit_armed_ok(Some(Duration::from_millis(4999)), 5000));
        assert!(!commit_armed_ok(Some(Duration::from_millis(5001)), 5000));
    }

    #[test]
    fn e3_items_skip_dml_only_when_hold() {
        let items: Vec<String> = [
            "UPDATE t SET a=1",
            "DROP TABLE x",
            "BEGIN NULL; END;",
            "DELETE FROM t",
            "COMMIT",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(e3_items(false, &items).len(), 5);
        let kept = e3_items(true, &items);
        assert_eq!(
            kept,
            vec!["DROP TABLE x".to_string(), "BEGIN NULL; END;".to_string()]
        );
        assert!(is_change_sql("UPDATE t SET a=1", None) && is_change_sql("DROP TABLE x", None));
        assert!(
            !is_change_sql("SELECT 1", None)
                && !is_change_sql("COMMIT", None)
                && !is_change_sql("SET DEFINE OFF", None)
        );
        // ★ D-434: 방언의 추가 조회 머리 = 변경 아님 · 모르는 방언·다른 방언 = 종전(Other = 변경).
        assert!(!is_change_sql("from t", Some(nsql_core::Dialect::Duckdb)));
        assert!(is_change_sql("from t", Some(nsql_core::Dialect::Oracle)));
        assert!(is_change_sql("from t", None));
    }
}
