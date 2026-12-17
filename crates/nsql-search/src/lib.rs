//! `nsql-search` — 파일 검색 엔진(docs/36 §2 · T-81b). GUI 파일 검색 패널(T-81a)과 CLI `nsql grep`이 같은 코어를 쓴다(DR-6).
//!
//! - **열거**: 병렬 폴더 걷기([`walk`] · std 스레드 풀 · 폴더 단위 큐 · 링크 루프 차단) · 무시 규칙([`ignore`] · 기본 + `.gitignore` 부분집합) ·
//!   이진 제외(첫 8KB NUL) · 크기 상한 `max_file_kb`.
//! - **제외 로그**: 건너뛴 파일은 전부 [`Batch::Skipped`]로 **이유와 함께**([`SkipReason`] — 크기 초과 · 이진 · 읽기 실패 · UTF-8 아닌 이름)
//!   같은 채널에 실려 온다(워커가 여럿이어도 채널이 하나라 로그는 도착 순으로 **병합**된다 · 사용자 09-23 "제외된 파일과 이유를 검색 로그에").
//! - **매칭**: [`Matcher`] — 리터럴(SWAR 후보 스캔) · 대소문자 무시(ASCII 빠른 길 + 비ASCII `char` 경로) · 단어 단위 · 정규식(`regex` · 리터럴 접두 사전 필터).
//! - **줄 번호**: 일치 파일에서만 계산([`lines`]) · 앞뒤 문맥 1줄.
//! - **인코딩**: UTF-8 그대로 · UTF-16 BOM 변환 · EUC-KR은 T-79 뒤.
//! - **스트리밍**: `mpsc` 채널로 파일 단위 [`Batch`](≤ [`BATCH_MAX`] 일치) · 취소 [`CancelHandle`] · 진행 통계 [`Progress`].
//! - **열린 탭**: [`search_text`] — 편집기 버퍼(저장 안 된 본문)를 같은 매처로.
//!
//! 외부 crate = `regex`만(D-76 예외) · 네트워크 0 · 자원 = 스레드 `threads`(0 = 코어의 절반 · 상한 16) · 파일당 읽기 1회.
//!
//! ```no_run
//! use nsql_search::{Batch, Search, SearchOpts};
//! let opts = SearchOpts { query: "SELECT".into(), roots: vec!["/proj".into()], ..SearchOpts::default() };
//! let (rx, cancel) = Search::spawn(opts).expect("regex ok");
//! for b in rx {
//!     match b {
//!         Batch::Matches(ms) => println!("{}: {}", ms[0].path.display(), ms.len()),
//!         Batch::Error { path, message } => eprintln!("{}: {message}", path.display()),
//!         Batch::Skipped { path, reason } => eprintln!("skipped {}: {}", path.display(), reason.code()),
//!         Batch::Done(p) => println!("{} files · {} matches · {:?}", p.files_searched, p.matches, p.elapsed),
//!     }
//! }
//! let _ = cancel;
//! ```

mod bytes;
mod decode;
mod ignore;
mod lines;
mod matcher;
mod walk;

pub use ignore::DEFAULT_EXCLUDES;
pub use matcher::{Error, Matcher};
pub use walk::MAX_THREADS;

/// ★ T-290(216차 · 11-01): 루트 폴더의 **최상위 `.gitignore` 하나**만 읽는 간이 판정 — Goto Anything 색인(`parwalk`)이 쓴다 ·
///   깊은 폴더의 `.gitignore`는 보지 않는다(파일 검색은 [`SearchOpts::gitignore`]로 전부 본다). 파일이 없거나 규칙이 비면 `None`.
#[derive(Debug, Clone)]
pub struct RootIgnore(Arc<ignore::IgnoreNode>);

impl RootIgnore {
    #[must_use]
    pub fn load(root: &Path) -> Option<RootIgnore> {
        let base = Arc::new(ignore::IgnoreNode::from_lines(std::iter::empty(), 0, None));
        ignore::IgnoreNode::load_child(root, 0, &base).map(RootIgnore)
    }

    /// 루트 기준 상대 성분(마지막 = 이름)이 무시되는가.
    #[must_use]
    pub fn is_ignored(&self, rel_comps: &[&str], is_dir: bool) -> bool {
        self.0.is_ignored(rel_comps, is_dir)
    }
}

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 한 배치의 최대 일치 수(파일 단위 · 큰 파일은 여러 배치).
pub const BATCH_MAX: usize = 64;

/// ★ T-81e(10-30): 레거시 인코딩 변환기 — 본문이 **올바른 UTF-8이 아닐 때만** 호출된다 · `Some(utf8 바이트)` = 변환 성공(그 본문으로 매칭) ·
/// `None` = 바이트 그대로 매칭(종전). 호스트(nexa-sql)가 EUC-KR 등 `encoding_rs` 경로를 넣는다 — 이 크레이트는 std + regex만(D-76).
#[derive(Clone)]
pub struct Transcoder(pub Arc<TranscodeFn>);

/// [`Transcoder`]의 함수 꼴(바이트 → UTF-8 바이트 · 실패 = None).
pub type TranscodeFn = dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync;

impl std::fmt::Debug for Transcoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Transcoder")
    }
}

/// 검색 옵션. 설정 키 후보(nsql-settings): `search.max_file_kb`(1024) · `search.threads`(0) · `search.gitignore`(true) · `search.excludes`.
#[derive(Debug, Clone)]
pub struct SearchOpts {
    /// 검색어(리터럴 또는 `regex`가 참이면 정규식).
    pub query: String,
    /// 대소문자 구분.
    pub case: bool,
    /// 단어 단위(ASCII 영숫자·`_`·비ASCII = 단어 문자).
    pub word: bool,
    /// `query`를 정규식으로(`regex` crate 문법 · 여러 줄 모드).
    pub regex: bool,
    /// 검색 루트(폴더 또는 파일 · 여러 개 · 겹치면 한 번만).
    pub roots: Vec<PathBuf>,
    /// 추가 제외 패턴(gitignore 문법 · 루트 기준) — 기본 [`DEFAULT_EXCLUDES`]에 더한다.
    pub excludes: Vec<String>,
    /// **포함** 패턴(gitignore 문법 · 파일에만) — 비어 있지 않으면 하나라도 맞는 파일만 읽는다(`*.sql` · `*.txt` = OR ·
    /// 제외는 그 뒤에 AND NOT · 폴더는 늘 내려간다 · 사용자 09-23 "특정 확장자만 조회 · 2개 이상 조건").
    pub includes: Vec<String>,
    /// 파일 크기 상한(KB · 0 = 무제한).
    pub max_file_kb: usize,
    /// 워커 스레드 수(0 = 코어의 절반 · 상한 [`MAX_THREADS`]).
    pub threads: usize,
    /// `.gitignore` 적용(D-55 기본 예).
    pub gitignore: bool,
    /// ★ 포함/제외 **패턴**의 대소문자 구분(사용자 10-13 "OS를 구분하지 않고 Where는 대소문자를 구별하지 않게"): 기본 `false` =
    ///   OS 무관 ASCII 접기(`*.gwf` ↔ `.GWF`) · `true` = 바이트 그대로. `.gitignore`는 이 값과 무관(git 의미론).
    pub pattern_case: bool,
    /// ★ T-81e: UTF-8이 아닌 본문의 변환기(없으면 바이트 그대로).
    pub transcode: Option<Transcoder>,
    /// 결과 줄의 길이 상한(바이트 · 0 = 줄 전체 + 앞뒤 문맥). 화면은 0이 아닌 값으로 — 몇 MB짜리 한 줄에서 일치마다 줄을 통째로
    /// 들지 않게(docs/135). 넘는 줄은 일치 둘레만 담고 문맥 줄은 비운다.
    pub line_clip: usize,
    /// 일치 수 상한(0 = 없음) — 넘으면 나머지를 버리고 검색을 멈춘다([`Progress::truncated`]).
    pub max_matches: usize,
}

impl Default for SearchOpts {
    fn default() -> Self {
        SearchOpts {
            query: String::new(),
            case: false,
            word: false,
            regex: false,
            roots: Vec::new(),
            excludes: Vec::new(),
            includes: Vec::new(),
            max_file_kb: 1024,
            threads: 0,
            gitignore: true,
            pattern_case: false,
            transcode: None,
            line_clip: 0,
            max_matches: 0,
        }
    }
}

/// 일치 하나.
#[derive(Debug, Clone)]
pub struct Match {
    /// 파일 경로(루트에서 이어 붙인 형태) · [`search_text`]에서는 호출자가 준 라벨.
    pub path: Arc<Path>,
    /// 1부터.
    pub line_no: usize,
    /// 줄 안의 바이트 열(1부터 · ripgrep `--column` 규약).
    pub col: usize,
    /// 줄 안의 글자 열(0부터 · 줄 전체 기준 — `line`이 잘렸어도)과 일치 길이(글자).
    pub char_col: usize,
    pub char_len: usize,
    /// `line`이 잘렸으면([`SearchOpts::line_clip`]) 앞에서 뺀 글자 수 — `char_col - cut_chars` = `line` 안의 글자 위치.
    pub cut_chars: usize,
    /// `line` 안의 일치 바이트 범위(강조용 · 여러 줄에 걸친 정규식 일치는 줄 끝에서 자른다).
    pub span: (usize, usize),
    /// 일치 줄(개행·`\r` 제외 · 잘못된 UTF-8은 U+FFFD).
    pub line: Arc<str>,
    /// 앞 줄 문맥(첫 줄이면 `None`).
    pub before: Option<Arc<str>>,
    /// 뒤 줄 문맥(마지막 줄이면 `None`).
    pub after: Option<Arc<str>>,
}

/// 진행 통계(검색 중 [`CancelHandle::progress`] · 끝에 [`Batch::Done`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    /// 열거되어 읽기 대상이 된 파일 수.
    pub files_seen: u64,
    /// 실제로 매칭한 파일 수(이진·읽기 실패 제외).
    pub files_searched: u64,
    /// 일치가 있는 파일 수.
    pub matches_files: u64,
    /// 일치 수.
    pub matches: u64,
    /// 폴더 읽기 실패 수([`Batch::Error`]).
    pub errors: u64,
    /// 건너뛴 파일 수([`Batch::Skipped`] · 크기·이진·읽기 실패·이름).
    pub skipped: u64,
    pub elapsed: Duration,
    pub cancelled: bool,
    /// 상한([`SearchOpts::max_matches`])에서 멈췄다 — 찾은 것이 더 있다.
    pub truncated: bool,
    pub done: bool,
}

impl Progress {
    /// 일치가 있는 파일 수(옛 이름 호환).
    #[must_use]
    pub fn files_matched(&self) -> u64 {
        self.matches_files
    }
}

/// 파일을 건너뛴 이유(검색 로그 · 사용자 09-23).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// 크기 상한 초과(`bytes` > `limit` · `max_file_kb`).
    TooLarge { bytes: u64, limit: u64 },
    /// 이진 파일(첫 8KB에 NUL · 텍스트 검색 불가).
    Binary,
    /// 열기/읽기 실패(권한 · 잠김 · 사라짐).
    Unreadable(String),
    /// UTF-8이 아닌 이름(무시 규칙을 맞출 수 없어 건너뜀).
    NonUtf8Name,
}

impl SkipReason {
    /// 짧은 코드(로그 · CLI).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            SkipReason::TooLarge { .. } => "too_large",
            SkipReason::Binary => "binary",
            SkipReason::Unreadable(_) => "unreadable",
            SkipReason::NonUtf8Name => "non_utf8_name",
        }
    }
}

/// 채널로 오는 조각.
#[derive(Debug, Clone)]
pub enum Batch {
    /// 한 파일의 일치(같은 `path` · 오름차순 · ≤ [`BATCH_MAX`]).
    Matches(Vec<Match>),
    /// 폴더 읽기 실패 — 검색은 계속된다.
    Error { path: PathBuf, message: String },
    /// 파일 하나를 건너뛰었다(이유 포함) — 검색 로그. 워커가 여럿이어도 채널 하나라 도착 순으로 병합된다.
    Skipped { path: PathBuf, reason: SkipReason },
    /// 끝(취소 포함) · 마지막 메시지.
    Done(Progress),
}

#[derive(Debug)]
struct Shared {
    cancel: AtomicBool,
    /// 일치 수 상한(`u64::MAX` = 없음)과 거기서 멈췄는가. 멈출 때 `cancel`도 켜서 폴더 걷기를 끝낸다.
    max: u64,
    full: AtomicBool,
    done: AtomicBool,
    files_seen: AtomicU64,
    files_searched: AtomicU64,
    files_matched: AtomicU64,
    matches: AtomicU64,
    errors: AtomicU64,
    skipped: AtomicU64,
    started: Instant,
}

impl Shared {
    /// 일치 `n`건의 자리를 잡는다 — 반환 = 담아도 되는 수(상한을 넘긴 순간 검색을 멈춘다).
    fn reserve(&self, n: usize) -> usize {
        let before = self.matches.fetch_add(n as u64, Ordering::Relaxed);
        let room = self.max.saturating_sub(before);
        if n as u64 > room {
            self.full.store(true, Ordering::Relaxed);
            // Release = `cancel`을 본 워커는 `full`도 본다(`may_send` — 상한을 취소로 잘못 읽으면 자리 잡은 일치를 버린다).
            self.cancel.store(true, Ordering::Release);
        }
        room.min(n as u64) as usize
    }

    /// 이미 자리를 잡은 일치를 마저 보낼 것인가 — 상한으로 멈춘 것은 사용자 취소가 아니다.
    fn may_send(&self) -> bool {
        !self.cancel.load(Ordering::Acquire) || self.full.load(Ordering::Relaxed)
    }

    fn snapshot(&self) -> Progress {
        Progress {
            files_seen: self.files_seen.load(Ordering::Relaxed),
            files_searched: self.files_searched.load(Ordering::Relaxed),
            matches_files: self.files_matched.load(Ordering::Relaxed),
            matches: self.matches.load(Ordering::Relaxed).min(self.max),
            errors: self.errors.load(Ordering::Relaxed),
            skipped: self.skipped.load(Ordering::Relaxed),
            elapsed: self.started.elapsed(),
            cancelled: self.cancel.load(Ordering::Relaxed) && !self.full.load(Ordering::Relaxed),
            truncated: self.full.load(Ordering::Relaxed),
            done: self.done.load(Ordering::Relaxed),
        }
    }
}

/// 취소 토큰 + 진행 조회(복제 가능 · UI 스레드가 든다).
#[derive(Debug, Clone)]
pub struct CancelHandle {
    shared: Arc<Shared>,
}

impl CancelHandle {
    /// 취소 — 워커는 다음 폴더/파일/256 일치 단위에서 멈추고 [`Batch::Done`]을 보낸다.
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.shared.cancel.load(Ordering::Relaxed)
    }

    /// 지금까지의 통계(잠금 없음 · 16ms 틱마다 읽어도 비용 0).
    #[must_use]
    pub fn progress(&self) -> Progress {
        self.shared.snapshot()
    }
}

/// 검색 시작점.
#[derive(Debug)]
pub struct Search;

impl Matcher {
    /// 옵션에서 매처를(정규식 오류는 `Err`).
    pub fn from_opts(o: &SearchOpts) -> Result<Matcher, Error> {
        Matcher::new(&o.query, o.case, o.word, o.regex)
    }
}

impl Search {
    /// 백그라운드에서 검색을 시작한다. 정규식/빈 검색어 오류는 즉시 `Err`. 수신자를 버리면 검색은 스스로 취소된다.
    pub fn spawn(opts: SearchOpts) -> Result<(Receiver<Batch>, CancelHandle), Error> {
        let matcher = Matcher::from_opts(&opts)?;
        let (tx, rx) = mpsc::channel::<Batch>();
        let shared = Arc::new(Shared {
            cancel: AtomicBool::new(false),
            max: match opts.max_matches {
                0 => u64::MAX,
                n => n as u64,
            },
            full: AtomicBool::new(false),
            done: AtomicBool::new(false),
            files_seen: AtomicU64::new(0),
            files_searched: AtomicU64::new(0),
            files_matched: AtomicU64::new(0),
            matches: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
            started: Instant::now(),
        });
        let handle = CancelHandle {
            shared: Arc::clone(&shared),
        };
        let builder = std::thread::Builder::new().name("nsql-search".into());
        builder
            .spawn(move || run(opts, matcher, tx, shared))
            .map_err(|e| Error::Regex(format!("spawn: {e}")))?;
        Ok((rx, handle))
    }
}

/// 코디네이터 스레드 본체 — 워커를 만들고 끝나면 `Done`.
fn run(opts: SearchOpts, matcher: Matcher, tx: Sender<Batch>, shared: Arc<Shared>) {
    let wopts = walk::WalkOpts {
        threads: opts.threads,
        gitignore: opts.gitignore,
        excludes: opts.excludes.clone(),
        includes: opts.includes.clone(),
        pattern_case: opts.pattern_case,
    };
    let max_bytes = (opts.max_file_kb as u64).saturating_mul(1024);
    let send = |b: Batch| {
        if tx.send(b).is_err() {
            // 수신자가 사라졌다(창 닫힘) → 자기 취소.
            shared.cancel.store(true, Ordering::Relaxed);
        }
    };
    let skip = |path: PathBuf, reason: SkipReason| {
        shared.skipped.fetch_add(1, Ordering::Relaxed);
        send(Batch::Skipped { path, reason });
    };
    let transcode = opts.transcode.clone();
    let visit = |path: PathBuf| {
        search_file(
            path,
            max_bytes,
            opts.line_clip,
            &matcher,
            transcode.as_ref(),
            &shared,
            &send,
            &skip,
        )
    };
    let error = |path: PathBuf, message: String| {
        shared.errors.fetch_add(1, Ordering::Relaxed);
        send(Batch::Error { path, message });
    };
    walk::walk(
        &opts.roots,
        &wopts,
        &shared.cancel,
        &walk::Hooks {
            visit: &visit,
            error: &error,
            skip: &skip,
        },
    );
    shared.done.store(true, Ordering::Relaxed);
    let _ = tx.send(Batch::Done(shared.snapshot()));
}

thread_local! {
    /// 워커별 읽기 버퍼(파일마다 할당하지 않는다).
    static BUF: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// 파일 하나 — 열기 → `fstat` 크기 상한 → 첫 8KB 이진 판정(이진이면 나머지를 읽지 않는다) → 읽기 → BOM 처리 → 매칭 →
/// 일치 파일만 줄 계산 → 배치 전송. `max_bytes` 0 = 무제한. 건너뛰면 이유와 함께 `skip`(검색 로그).
#[allow(clippy::too_many_arguments)]
fn search_file(
    path: PathBuf,
    max_bytes: u64,
    line_clip: usize,
    matcher: &Matcher,
    transcode: Option<&Transcoder>,
    shared: &Shared,
    send: &dyn Fn(Batch),
    skip: &dyn Fn(PathBuf, SkipReason),
) {
    use std::io::Read;
    BUF.with(|cell| {
        let mut raw = cell.borrow_mut();
        raw.clear();
        let read = std::fs::File::open(&path).and_then(|mut f| {
            let len = f.metadata()?.len();
            if max_bytes != 0 && len > max_bytes {
                return Ok(Some(SkipReason::TooLarge {
                    bytes: len,
                    limit: max_bytes,
                }));
            }
            shared.files_seen.fetch_add(1, Ordering::Relaxed);
            raw.reserve(len as usize);
            (&mut f)
                .take(decode::BINARY_PROBE as u64)
                .read_to_end(&mut raw)?;
            if decode::probe_is_binary(&raw) {
                return Ok(Some(SkipReason::Binary));
            }
            f.read_to_end(&mut raw)?;
            Ok(None)
        });
        match read {
            Ok(None) => {}
            Ok(Some(reason)) => {
                skip(path, reason);
                return;
            }
            Err(e) => {
                skip(path, SkipReason::Unreadable(e.to_string()));
                return;
            }
        }
        let Some(body) = decode::prepare(&raw) else {
            skip(path, SkipReason::Binary); // BOM 뒤 판정에서 이진
            return;
        };
        // ★ T-81e: 올바른 UTF-8이 아니면 호스트 변환기(EUC-KR 등)를 한 번 시도 — 실패면 종전처럼 바이트 그대로.
        let body = match transcode {
            Some(t) if std::str::from_utf8(&body).is_err() => match (t.0)(&body) {
                Some(utf8) => std::borrow::Cow::Owned(utf8),
                None => body,
            },
            _ => body,
        };
        shared.files_searched.fetch_add(1, Ordering::Relaxed);
        let mut spans = Vec::new();
        matcher.find_all(&body, &mut spans, &mut || {
            !shared.cancel.load(Ordering::Relaxed)
        });
        if spans.is_empty() {
            return;
        }
        spans.truncate(shared.reserve(spans.len()));
        if spans.is_empty() {
            return;
        }
        shared.files_matched.fetch_add(1, Ordering::Relaxed);
        let path: Arc<Path> = Arc::from(path);
        let mut batch = Vec::with_capacity(spans.len().min(BATCH_MAX));
        lines::resolve(&path, &body, &spans, line_clip, &mut |m| {
            batch.push(m);
            if batch.len() == BATCH_MAX {
                send(Batch::Matches(std::mem::take(&mut batch)));
            }
            shared.may_send()
        });
        if !batch.is_empty() {
            send(Batch::Matches(batch));
        }
    });
}

/// 포함/제외 패턴이 이 경로(또는 이름)를 허용하는가 — 폴더 걷기와 **같은 글롭 규칙**을 열린 탭(메모리 본문)에도 적용할 때 쓴다
/// (사용자 09-23 "필터가 잘 동작하는지" — 범위 `+*.yaml`인데 열린 `.sql` 탭이 결과에 남던 결함). `rel`은 `/`·`\` 어느 구분자든 · 파일로 본다.
#[must_use]
pub fn path_allowed(includes: &[String], excludes: &[String], rel: &str) -> bool {
    path_allowed_case(includes, excludes, rel, false)
}

/// [`path_allowed`] + 패턴 대소문자 구분 여부(`pattern_case` · [`SearchOpts::pattern_case`]와 같은 뜻 · 10-13).
#[must_use]
pub fn path_allowed_case(
    includes: &[String],
    excludes: &[String],
    rel: &str,
    pattern_case: bool,
) -> bool {
    let fold = !pattern_case;
    let norm = rel.replace('\\', "/");
    let comps: Vec<&str> = norm.split('/').filter(|c| !c.is_empty()).collect();
    if comps.is_empty() {
        return includes.is_empty();
    }
    if !includes.is_empty() {
        let inc =
            ignore::IgnoreNode::from_lines_fold(includes.iter().map(String::as_str), 0, None, fold);
        // 루트 기준 패턴(`docs/**/*.md`)은 절대 경로 성분과 안 맞을 수 있어 **이름만**으로도 한 번 더 본다.
        let name = [*comps.last().unwrap_or(&"")];
        if !(inc.is_ignored(&comps, false) || inc.is_ignored(&name, false)) {
            return false;
        }
    }
    if !excludes.is_empty() {
        let exc =
            ignore::IgnoreNode::from_lines_fold(excludes.iter().map(String::as_str), 0, None, fold);
        let name = [*comps.last().unwrap_or(&"")];
        if exc.is_ignored(&comps, false) || exc.is_ignored(&name, false) {
            return false;
        }
    }
    true
}

/// 메모리 본문 검색(열린 탭 · 저장 안 된 버퍼). `label`은 결과의 `path`에 그대로(파일 탭이면 경로 · 메모리 탭이면 제목).
#[must_use]
pub fn search_text(text: &str, label: impl AsRef<Path>, matcher: &Matcher) -> Vec<Match> {
    search_text_clip(text, label, matcher, 0, usize::MAX).0
}

/// [`search_text`] + 결과 줄의 길이 상한([`SearchOpts::line_clip`]과 같은 뜻) + 일치 수 상한. 둘째 값 = 상한을 넘어 잘렸다.
#[must_use]
pub fn search_text_clip(
    text: &str,
    label: impl AsRef<Path>,
    matcher: &Matcher,
    line_clip: usize,
    max: usize,
) -> (Vec<Match>, bool) {
    let hay = text.as_bytes();
    let mut spans = Vec::new();
    matcher.find_all(hay, &mut spans, &mut || true);
    let cut = spans.len() > max;
    spans.truncate(max);
    let path: Arc<Path> = Arc::from(label.as_ref());
    let mut out = Vec::with_capacity(spans.len());
    lines::resolve(&path, hay, &spans, line_clip, &mut |m| {
        out.push(m);
        true
    });
    (out, cut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicUsize;

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    /// 테스트별 임시 트리(테스트 이름 + 순번 · 끝나면 지운다).
    struct Tree(PathBuf);
    impl Tree {
        fn new(tag: &str) -> Tree {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let p =
                std::env::temp_dir().join(format!("nsql-search-{tag}-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).expect("mkdir");
            Tree(p)
        }
        fn file(&self, rel: &str, body: &[u8]) -> PathBuf {
            let p = self.0.join(rel);
            if let Some(d) = p.parent() {
                fs::create_dir_all(d).expect("mkdir");
            }
            fs::write(&p, body).expect("write");
            p
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn opts(t: &Tree, q: &str) -> SearchOpts {
        SearchOpts {
            query: q.into(),
            roots: vec![t.0.clone()],
            threads: 2,
            ..SearchOpts::default()
        }
    }

    /// 전부 받아 (일치 · 오류 · 끝 통계)로.
    fn collect(o: SearchOpts) -> (Vec<Match>, Vec<PathBuf>, Progress) {
        let (ms, errs, _, p) = collect_all(o);
        (ms, errs, p)
    }

    /// 전부 받아 (일치 · 폴더 오류 · 제외 로그 · 끝 통계)로.
    #[allow(clippy::type_complexity)]
    fn collect_all(
        o: SearchOpts,
    ) -> (
        Vec<Match>,
        Vec<PathBuf>,
        Vec<(PathBuf, SkipReason)>,
        Progress,
    ) {
        let (rx, _h) = Search::spawn(o).expect("spawn");
        let mut ms = Vec::new();
        let mut errs = Vec::new();
        let mut skipped = Vec::new();
        let mut done = None;
        for b in rx {
            match b {
                Batch::Matches(v) => ms.extend(v),
                Batch::Error { path, .. } => errs.push(path),
                Batch::Skipped { path, reason } => skipped.push((path, reason)),
                Batch::Done(p) => done = Some(p),
            }
        }
        (ms, errs, skipped, done.expect("Done은 반드시 온다"))
    }

    /// 상한(D-598): 정확히 그만큼만 오고 "더 있음"을 알린다 · 딱 맞으면 잘린 것이 아니다 · 취소로 보이지 않는다.
    #[test]
    fn max_matches_stops_exactly_at_the_limit() {
        let t = Tree::new("cap");
        for i in 0..50 {
            t.file(&format!("f{i}.sql"), &b"needle\n".repeat(100));
        }
        for (max, want, cut) in [
            (0, 5000, false),
            (130, 130, true),
            (4999, 4999, true),
            (5000, 5000, false),
        ] {
            let mut o = opts(&t, "needle");
            (o.max_matches, o.threads) = (max, 8);
            let (ms, _, p) = collect(o);
            assert_eq!(
                (ms.len(), p.matches, p.truncated, p.cancelled),
                (want, want as u64, cut, false),
                "max={max}"
            );
        }
        let m = Matcher::new("a", true, false, false).expect("m");
        for (max, want) in [(3, (3, true)), (4, (4, false))] {
            let (v, cut) = search_text_clip("a a a a", "x", &m, 0, max);
            assert_eq!((v.len(), cut), want);
        }
    }

    /// 제외 로그: 큰 파일·이진은 이유와 함께 `Skipped`로 오고 통계 `skipped`에 세어진다 · 일치·오류와 같은 채널(병합).
    #[test]
    fn skipped_files_are_logged_with_reason() {
        let t = Tree::new("skip");
        t.file("ok.sql", b"SELECT 1;\n");
        t.file("big.sql", &vec![b'S'; 3000]);
        t.file("bin.dat", b"SELECT\0binary\n");
        let mut o = opts(&t, "SELECT");
        o.max_file_kb = 2;
        let (ms, errs, skipped, p) = collect_all(o);
        assert!(errs.is_empty());
        assert_eq!(ms.len(), 1);
        let mut log: Vec<(String, &'static str)> = skipped
            .iter()
            .map(|(pth, r)| {
                (
                    pth.strip_prefix(&t.0)
                        .expect("under root")
                        .to_string_lossy()
                        .into_owned(),
                    r.code(),
                )
            })
            .collect();
        log.sort();
        assert_eq!(
            log,
            vec![
                ("big.sql".into(), "too_large"),
                ("bin.dat".into(), "binary")
            ]
        );
        assert!(matches!(
            skipped
                .iter()
                .find(|(p, _)| p.ends_with("big.sql"))
                .map(|(_, r)| r),
            Some(SkipReason::TooLarge {
                bytes: 3000,
                limit: 2048
            })
        ));
        assert_eq!(p.skipped, 2);
        assert_eq!(p.files_searched, 1);
    }

    /// 포함 패턴(사용자 09-23 "특정 확장자만 조회 · 제외 · 2개 이상 조건"): `*.sql`·`*.txt` = OR · 제외는 그 뒤 AND NOT · 폴더는 늘 내려간다 ·
    /// 루트가 파일이면 그 이름에도 적용.
    #[test]
    fn include_globs_select_files_only() {
        let t = Tree::new("include");
        t.file("a.sql", b"SELECT 1\n");
        t.file("b.txt", b"SELECT 2\n");
        t.file("c.log", b"SELECT 3\n");
        t.file("sub/d.sql", b"SELECT 4\n");
        t.file("sub/d_test.sql", b"SELECT 5\n");
        let mut o = opts(&t, "SELECT");
        o.includes = vec!["*.sql".into(), "*.txt".into()];
        o.excludes = vec!["*_test.sql".into()];
        let (ms, _, p) = collect(o);
        let mut files: Vec<String> = ms.iter().map(|m| rel(&t, m)).collect();
        files.sort();
        assert_eq!(files, vec!["a.sql", "b.txt", "sub/d.sql"]);
        assert_eq!(p.files_searched, 3, "c.log · d_test.sql은 읽지도 않는다");
        // 루트 = 파일 하나 + 포함 패턴이 안 맞으면 0.
        let mut o = opts(&t, "SELECT");
        o.roots = vec![t.0.join("c.log")];
        o.includes = vec!["*.sql".into()];
        let (ms, _, _) = collect(o);
        assert!(ms.is_empty());
        // 열린 탭용 같은 규칙(경로·이름 · 어느 구분자든 · 이름 없는 탭 제목도).
        let inc = vec!["*.sql".into(), "*.txt".into()];
        let exc = vec!["*_test.sql".into()];
        assert!(path_allowed(&inc, &exc, "D:\\proj\\a.sql"));
        assert!(path_allowed(&inc, &exc, "/proj/b.txt"));
        assert!(!path_allowed(&inc, &exc, "/proj/c.log"));
        assert!(!path_allowed(&inc, &exc, "/proj/d_test.sql"));
        // ★ 패턴 대소문자(10-13): 기본 = 접기(`*.sql` ↔ `.SQL`) · 구분 켬 = 안 맞음.
        assert!(path_allowed(&inc, &exc, "/proj/E.SQL"));
        assert!(!path_allowed_case(&inc, &exc, "/proj/E.SQL", true));
        assert!(
            !path_allowed(&inc, &exc, "Script_2"),
            "이름 없는 탭 = 패턴에 안 맞으면 제외"
        );
        assert!(path_allowed(&[], &exc, "Script_2"));
        assert!(!path_allowed(&[], &["*.sql".into()], "x.sql"));
    }

    fn rel(t: &Tree, m: &Match) -> String {
        m.path
            .strip_prefix(&t.0)
            .expect("under root")
            .to_string_lossy()
            .replace('\\', "/")
    }

    #[test]
    fn ignore_rules_default_gitignore_and_binary() {
        let t = Tree::new("ignore");
        t.file("a.sql", b"SELECT 1;\n");
        t.file("sub/b.sql", b"select 2;\nSELECT 3;\n");
        t.file("target/c.sql", b"SELECT skipped\n");
        t.file(".git/d.sql", b"SELECT skipped\n");
        t.file("node_modules/e.sql", b"SELECT skipped\n");
        t.file("logs/x.log", b"SELECT logged\n");
        t.file("logs/keep.log", b"SELECT kept\n");
        t.file("sub/gen/z.sql", b"SELECT generated\n");
        t.file("bin.dat", b"SELECT\0binary\n");
        t.file(".gitignore", b"*.log\n!keep.log\n");
        t.file("sub/.gitignore", b"gen/\n");
        let (ms, errs, p) = collect(opts(&t, "SELECT"));
        assert!(errs.is_empty());
        let mut files: Vec<String> = ms.iter().map(|m| rel(&t, m)).collect();
        files.sort();
        files.dedup();
        assert_eq!(files, vec!["a.sql", "logs/keep.log", "sub/b.sql"]);
        assert_eq!(p.matches, 4, "대소문자 무시 기본");
        assert_eq!(p.files_matched(), 3);
        assert!(p.done && !p.cancelled);
        assert_eq!(
            p.files_searched,
            p.files_seen - 1,
            "이진 1개는 매칭에서 제외"
        );

        // .gitignore 끄기 + 사용자 제외.
        let mut o = opts(&t, "SELECT");
        o.gitignore = false;
        o.excludes = vec!["sub/".into()];
        let (ms, _, _) = collect(o);
        let mut files: Vec<String> = ms.iter().map(|m| rel(&t, m)).collect();
        files.sort();
        files.dedup();
        assert_eq!(files, vec!["a.sql", "logs/keep.log", "logs/x.log"]);
    }

    #[test]
    fn case_word_regex_and_context() {
        let t = Tree::new("modes");
        t.file(
            "q.sql",
            b"-- header\nSELECT emp_id FROM emp\nselect * from employees\nWHERE emp = 1\n",
        );
        let mut o = opts(&t, "emp");
        o.case = true;
        o.word = true;
        let (ms, _, p) = collect(o);
        assert_eq!(p.matches, 2);
        assert_eq!((ms[0].line_no, ms[0].col), (2, 20));
        assert_eq!(ms[0].before.as_deref(), Some("-- header"));
        assert_eq!(ms[0].after.as_deref(), Some("select * from employees"));
        assert_eq!(&ms[0].line[ms[0].span.0..ms[0].span.1], "emp");
        assert_eq!((ms[1].line_no, ms[1].col), (4, 7));
        assert_eq!(ms[1].after, None);

        let mut o = opts(&t, r"^select\s+\*");
        o.regex = true;
        let (ms, _, _) = collect(o);
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].line_no, 3);

        let mut o = opts(&t, "(");
        o.regex = true;
        assert!(matches!(Search::spawn(o), Err(Error::Regex(_))));
        assert!(matches!(
            Search::spawn(opts(&t, "")),
            Err(Error::EmptyQuery)
        ));
    }

    #[test]
    fn utf16_bom_and_size_limit_and_file_root() {
        let t = Tree::new("enc");
        let mut le = vec![0xFF, 0xFE];
        for u in "한글 SELECT\n".encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        t.file("u16.sql", &le);
        let big = t.file("big.sql", &vec![b'x'; 3000]);
        let (ms, _, _) = collect(opts(&t, "select"));
        assert_eq!(ms.len(), 1);
        assert_eq!(&*ms[0].line, "한글 SELECT");
        // 2KB 상한 → big.sql 제외.
        let mut o = opts(&t, "x");
        o.max_file_kb = 2;
        let (_, _, p) = collect(o);
        assert_eq!(p.files_seen, 1);
        // 루트가 파일이면 그 파일만.
        let mut o = opts(&t, "xxx");
        o.roots = vec![big];
        let (_, _, p) = collect(o);
        assert_eq!((p.files_seen, p.matches), (1, 1000));
    }

    #[test]
    fn streaming_order_batches_and_done_last() {
        let t = Tree::new("stream");
        let body: String = (1..=150).map(|i| format!("row {i} hit\n")).collect();
        t.file("many.txt", body.as_bytes());
        t.file("one.txt", b"hit\n");
        let mut o = opts(&t, "hit");
        o.threads = 1;
        let (rx, _h) = Search::spawn(o).expect("spawn");
        let all: Vec<Batch> = rx.iter().collect();
        assert!(matches!(all.last(), Some(Batch::Done(_))), "Done이 마지막");
        let mut sizes = Vec::new();
        let mut last_path: Option<Arc<Path>> = None;
        let mut seen_paths: Vec<Arc<Path>> = Vec::new();
        for b in &all {
            if let Batch::Matches(v) = b {
                assert!(!v.is_empty() && v.len() <= BATCH_MAX);
                assert!(
                    v.iter().all(|m| Arc::ptr_eq(&m.path, &v[0].path)),
                    "배치 = 한 파일"
                );
                assert!(
                    v.windows(2).all(|w| w[0].line_no <= w[1].line_no),
                    "오름차순"
                );
                if last_path
                    .as_ref()
                    .is_none_or(|p| !Arc::ptr_eq(p, &v[0].path))
                {
                    assert!(
                        !seen_paths.iter().any(|p| **p == *v[0].path),
                        "파일 배치는 연속"
                    );
                    seen_paths.push(Arc::clone(&v[0].path));
                    last_path = Some(Arc::clone(&v[0].path));
                }
                sizes.push(v.len());
            }
        }
        assert_eq!(sizes.iter().sum::<usize>(), 151);
        assert!(
            sizes.contains(&64),
            "150개 파일은 64·64·22로 쪼개진다: {sizes:?}"
        );
    }

    #[test]
    fn cancel_stops_early_and_still_sends_done() {
        let t = Tree::new("cancel");
        for i in 0..200 {
            t.file(&format!("d{}/f{i}.txt", i % 10), b"needle needle\n");
        }
        let mut o = opts(&t, "needle");
        o.threads = 1;
        let (rx, h) = Search::spawn(o).expect("spawn");
        h.cancel();
        let all: Vec<Batch> = rx.iter().collect();
        let Some(Batch::Done(p)) = all.last() else {
            panic!("Done")
        };
        assert!(p.cancelled && p.done);
        assert!(h.progress().cancelled);
        assert!(
            p.files_seen < 200,
            "취소 뒤 전부 읽지 않는다: {}",
            p.files_seen
        );
    }

    #[test]
    fn missing_root_reports_error_and_finishes() {
        let t = Tree::new("missing");
        let mut o = opts(&t, "x");
        o.roots.push(t.0.join("nope"));
        let (_, errs, p) = collect(o);
        assert_eq!(errs.len(), 1);
        assert_eq!(p.errors, 1);
        assert!(p.done);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_loop_is_visited_once() {
        let t = Tree::new("loop");
        t.file("a/x.txt", b"loop\n");
        std::os::unix::fs::symlink(&t.0, t.0.join("a/back")).expect("symlink");
        let (ms, _, p) = collect(opts(&t, "loop"));
        assert_eq!(ms.len(), 1);
        assert_eq!(p.files_seen, 1);
    }

    #[test]
    fn search_text_for_open_tabs() {
        let m = Matcher::new("from", false, true, false).expect("m");
        let v = search_text("SELECT *\nFROM emp\n-- fromage\n", "Script_3", &m);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].line_no, v[0].col), (2, 1));
        assert_eq!(v[0].path.to_str(), Some("Script_3"));
        assert_eq!(v[0].before.as_deref(), Some("SELECT *"));
        assert_eq!(v[0].after.as_deref(), Some("-- fromage"));
    }

    /// CRLF 파일 + 줄 끝까지 닿는 정규식(`cd.*`) — 실제 매처가 준 범위로도 `line` 안이다.
    #[test]
    fn crlf_regex_to_end_of_line_is_sliceable() {
        let m = Matcher::new("cd.*", false, false, true).expect("m");
        let v = search_text("ab cd ef\r\nnext\r\n", "x.sql", &m);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].line.get(v[0].span.0..v[0].span.1), Some("cd ef"));
    }

    /// 벤치 — 이 저장소 전체에서 `cargo`(대소문자 무시) · `cargo test -p nsql-search -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_repo_cargo() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (label, o) in [
            (
                "literal -i",
                SearchOpts {
                    query: "cargo".into(),
                    roots: vec![root.clone()],
                    ..SearchOpts::default()
                },
            ),
            (
                "literal case",
                SearchOpts {
                    query: "cargo".into(),
                    case: true,
                    roots: vec![root.clone()],
                    ..SearchOpts::default()
                },
            ),
            (
                "regex",
                SearchOpts {
                    query: r"cargo\s+\w+".into(),
                    regex: true,
                    roots: vec![root.clone()],
                    ..SearchOpts::default()
                },
            ),
            (
                "literal 1 thread",
                SearchOpts {
                    query: "cargo".into(),
                    threads: 1,
                    roots: vec![root],
                    ..SearchOpts::default()
                },
            ),
        ] {
            let best = (0..3)
                .map(|_| collect(o.clone()).2)
                .min_by_key(|p| p.elapsed)
                .expect("runs");
            eprintln!(
                "{label:16} files_seen={} searched={} matched={} matches={} elapsed={:?}",
                best.files_seen,
                best.files_searched,
                best.files_matched(),
                best.matches,
                best.elapsed
            );
        }
    }
}
