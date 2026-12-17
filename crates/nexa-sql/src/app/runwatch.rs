//! ★ 실행 감시(docs/134 · 사용자 12-18 "프로시저가 끝났는데 실행 토스트가 남는다"): 워커가 드라이버 호출 안에서 응답을 기다리는 동안은
//! 워커 스스로 끊김을 알 수 없다(방화벽/NAT가 조용한 연결을 버림 · 다른 도구의 KILL). 그래서 **다른 접속**(탐색기 메타 세션)으로
//! "서버에서 내 세션이 지금 그 호출을 돌리고 있는가"를 묻는다 — 서버가 더는 돌리지 않는 것이 두 번 이어 확인되면 실행을 끝낸다.
//!
//! 부하(26 §8): 실행 중 + 사건이 `run.watch_secs`(30) 동안 없을 때만 그 간격으로 한 문장 · 0 = 끔 · 권한이 없으면 그 세션에서 끈다.
//! 오탐 방지: 세션 식별 = SID + AUDSID + 인스턴스(SID 재사용 · RAC 다른 노드) · 이번 실행에서 본 적 없는 세션의 "없음"은 믿지 않는다 ·
//! 수동 커밋에서 응답만 유실된 경우(서버 세션은 살아 있음)는 **끊지 않고 알리기만** 한다(미커밋 변경의 처분은 사용자 몫).

use crate::sessions::{DiscPath, Sess};
use crate::{runtoast, toast, App};
use nsql_core::{Dialect, Session};
use nsql_i18n::area::RunWatchMsg;
use nsql_i18n::{t, tf};
use nsql_log::{LogEntry, LogKind};
use std::time::{Duration, Instant};

/// 판정을 확정하는 데 필요한 연속 관찰 수(응답이 막 오는 중인 찰나를 거른다).
const CONFIRM: u8 = 2;

/// 이 인스턴스의 번호(숫자만 · RAC 노드 번호 + DB 이름의 해시) — 세션 식별과 감시 물음이 **같은 식**을 쓴다. DB 이름까지 보는 이유:
/// 스크립트 `CONNECT`로 다른 DB에 붙은 전용 세션은 물음이 원래 서버의 메타 세션으로 간다(노드 번호는 대개 둘 다 1).
pub(crate) const INSTANCE_SQL: &str =
    "SYS_CONTEXT('USERENV','INSTANCE') || ORA_HASH(SYS_CONTEXT('USERENV','DB_UNIQUE_NAME'))";

/// 서버 세션 식별(접속 직후 `worker::session_id_sql`의 Oracle 답 `SID|AUDSID|인스턴스`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WatchKey {
    sid: String,
    audsid: String,
    inst: String,
}

impl WatchKey {
    /// 숫자만 받는다(문장에 그대로 들어간다) — 꼴이 다르면 감시하지 않는다.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        let mut p = s.split('|').map(str::trim);
        let (sid, audsid, inst) = (p.next()?, p.next()?, p.next()?);
        let num = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit());
        (p.next().is_none() && num(sid) && num(audsid) && num(inst)).then(|| WatchKey {
            sid: sid.into(),
            audsid: audsid.into(),
            inst: inst.into(),
        })
    }

    /// 늘 한 행 — `메타 세션의 인스턴스|상태|마지막 상태 변화 뒤 초`(행이 없으면 뒤 두 칸이 빈다).
    pub(crate) fn sql(&self) -> String {
        format!(
            "SELECT {INSTANCE_SQL} || '|' || (SELECT status || '|' || last_call_et FROM v$session WHERE sid = {} AND audsid = {}) FROM dual",
            self.sid, self.audsid
        )
    }

    fn read(&self, row: &str) -> ServerCall {
        let mut p = row.split('|').map(str::trim);
        // 메타 세션이 RAC의 다른 노드에 붙었으면 v$session에 안 보이는 것이 당연하다.
        if p.next() != Some(self.inst.as_str()) {
            return ServerCall::Unknown;
        }
        match p.next().unwrap_or("") {
            "" => ServerCall::Absent,
            "ACTIVE" => ServerCall::Active,
            "INACTIVE" => match p.next().and_then(|s| s.parse().ok()) {
                Some(secs) => ServerCall::Idle(secs),
                None => ServerCall::Unknown,
            },
            "KILLED" | "SNIPED" => ServerCall::Killed,
            _ => ServerCall::Unknown,
        }
    }
}

/// 서버가 본 내 세션.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServerCall {
    Active,
    /// 호출 없이 클라이언트를 기다린 지 n초.
    Idle(u64),
    /// KILL 표시됨(롤백 중이거나 클라이언트가 알기를 기다림) — 이 호출은 성공할 수 없다.
    Killed,
    Absent,
    /// 판단할 수 없음.
    Unknown,
}

/// 감시 응답 — (세션 id, 실행 번호, 본 것 또는 오류).
pub(crate) type WatchResult = (u64, u64, Result<ServerCall, String>);

/// 메타 스레드에서 한 문장.
pub(crate) fn watch_query(s: &mut dyn Session, key: &WatchKey) -> Result<ServerCall, String> {
    let r = s
        .execute(&nsql_core::ExecRequest {
            sql: key.sql(),
            params: vec![],
        })
        .map_err(|e| e.message)?;
    Ok(r.result_sets
        .first()
        .and_then(|rs| rs.rows.first())
        .and_then(|row| row.first())
        .map_or(ServerCall::Unknown, |v| key.read(&v.display())))
}

/// 실행을 끝내는 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lost {
    /// 서버에 세션이 없다.
    Gone,
    Killed,
    /// 서버는 호출을 돌리지 않는데 응답이 오지 않았다.
    Reply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    None,
    /// 실행을 끝내고 접속을 버린다(다음 실행 때 재접속).
    Release(Lost),
    /// 알리기만(수동 커밋 · 한 실행에 한 번).
    Tell,
}

/// 세션 하나의 감시 상태 — 실행마다 새로(`start`).
#[derive(Debug)]
pub(crate) struct RunWatch {
    pub key: Option<WatchKey>,
    /// 이번 접속이 자동 커밋인가(접속 프로필이 전역 설정과 다를 수 있다).
    pub autocommit: bool,
    /// 스크립트가 `SET AUTOCOMMIT`을 말했다 — 러너만 그 값을 알아 화면의 미커밋 추적을 믿을 수 없다 → 수동 커밋처럼 다룬다(끊지 않음).
    script_tx: bool,
    /// 이 접속에서 끔(권한 없음).
    off: bool,
    run: u64,
    /// 서버로 간 문장이 도는 중.
    in_call: bool,
    /// 스크립트 안에서 접속이 바뀔 수 있는 실행(식별자가 낡는다).
    skip: bool,
    last_event: Instant,
    next: Instant,
    seen: bool,
    strikes: u8,
    told: bool,
}

impl RunWatch {
    pub(crate) fn new(now: Instant) -> Self {
        RunWatch {
            key: None,
            autocommit: false,
            script_tx: false,
            off: false,
            run: 0,
            in_call: false,
            skip: false,
            last_event: now,
            next: now,
            seen: false,
            strikes: 0,
            told: false,
        }
    }

    pub(crate) fn set_key(&mut self, id: &str) {
        self.key = WatchKey::parse(id);
        self.off = false;
    }

    /// 워커를 버렸다 — 옛 접속의 식별자로 새 접속을 판정하지 않게.
    pub(crate) fn forget(&mut self) {
        self.key = None;
        self.script_tx = false;
    }

    pub(crate) fn start(&mut self, items: &[String], now: Instant) {
        self.run += 1;
        self.in_call = false;
        self.skip = items.iter().any(|s| may_reconnect(s));
        self.script_tx |= items.iter().any(|s| sets_autocommit(s));
        self.last_event = now;
        self.seen = false;
        self.strikes = 0;
        self.told = false;
    }

    /// 러너 사건마다 — `call` = 문장 시작(서버행인가) / 끝(`Some(false)`) / 그 밖(None).
    pub(crate) fn event(&mut self, call: Option<bool>, now: Instant) {
        if let Some(c) = call {
            self.in_call = c;
        }
        self.last_event = now;
        self.strikes = 0;
    }

    /// 다음에 물을 시각(감시할 것이 없으면 None).
    fn due(&self, every: Duration) -> Option<Instant> {
        (self.in_call && !self.skip && !self.off && self.key.is_some())
            .then(|| self.next.max(self.last_event + every))
    }

    /// ★ 순수 판정(시험 = 아래): 관찰 하나 → 할 일. `quiet` = 마지막 사건 뒤 지난 초 · `safe` = 끊어도 잃을 미커밋 변경이 없다.
    fn judge(&mut self, seen: ServerCall, quiet: u64, every: u64, safe: bool) -> Act {
        let lost = match seen {
            ServerCall::Active => {
                self.seen = true;
                None
            }
            ServerCall::Idle(secs) => {
                self.seen = true;
                (secs >= every && quiet >= every).then_some(Lost::Reply)
            }
            ServerCall::Killed => Some(Lost::Killed),
            ServerCall::Absent => self.seen.then_some(Lost::Gone),
            ServerCall::Unknown => None,
        };
        let Some(lost) = lost else {
            self.strikes = 0;
            return Act::None;
        };
        self.strikes = self.strikes.saturating_add(1);
        if self.strikes < CONFIRM {
            return Act::None;
        }
        if lost == Lost::Reply && !safe {
            return if std::mem::replace(&mut self.told, true) {
                Act::None
            } else {
                Act::Tell
            };
        }
        Act::Release(lost)
    }
}

/// 이 문장이 스크립트 안에서 접속을 바꿀 수 있는가(`CONNECT` · `DISCONNECT` · 파일 실행) — 넓게 잡는다(감시를 안 할 뿐이다).
fn may_reconnect(stmt: &str) -> bool {
    let s = stmt.trim_start();
    let w: String = s
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .take(5)
        .collect::<String>()
        .to_ascii_lowercase();
    s.starts_with('@') || w.starts_with("conn") || w.starts_with("disc") || w == "start"
}

/// `SET AUTO[COMMIT] …`(SQL*Plus 줄임 포함 · `AUTOTRACE`·`AUTOPRINT`는 아님).
fn sets_autocommit(stmt: &str) -> bool {
    let mut w = stmt.split_whitespace().map(str::to_ascii_lowercase);
    w.next().is_some_and(|s| s == "set")
        && w.next()
            .is_some_and(|s| s.len() >= 4 && "autocommit".starts_with(s.as_str()))
}

fn watching(s: &Sess) -> bool {
    s.busy
        && s.run_tracking
        && s.connected
        && !s.closing
        && !s.broken
        && s.dialect == Dialect::Oracle
}

impl App {
    fn run_watch_every(&self) -> Option<Duration> {
        match self.settings.int("run.watch_secs") {
            n if n > 0 => Some(Duration::from_secs(n as u64)),
            _ => None,
        }
    }

    /// 물을 때가 된 실행마다 메타 세션에 한 문장. 반환 = 다음에 깰 시각.
    pub(crate) fn run_watch_tick(&mut self, now: Instant) -> Option<Instant> {
        let every = self.run_watch_every()?;
        let due: Vec<u64> = self
            .all_sess()
            .filter(|s| watching(s) && s.watch.due(every).is_some_and(|t| now >= t))
            .map(|s| s.id)
            .collect();
        for id in due {
            self.with_sess(id, |a| {
                a.sess.watch.next = now + every;
                let (run, key) = (a.sess.watch.run, a.sess.watch.key.clone());
                if let Some(key) = key {
                    a.explorer.run_watch(a.sess.spec.as_ref(), id, run, key);
                }
            });
        }
        self.all_sess()
            .filter(|s| watching(s))
            .filter_map(|s| s.watch.due(every))
            .min()
    }

    pub(crate) fn run_watch_drain(&mut self) -> bool {
        let mut changed = false;
        let front = self.sess.id;
        for (id, run, r) in self.explorer.take_run_watch() {
            let every = self.run_watch_every().map_or(0, |d| d.as_secs());
            let auto = self.settings.flag("session.autocommit");
            changed |= self
                .with_sess(id, |a| a.run_watch_apply(run, r, every, auto, id == front))
                .unwrap_or(false);
        }
        changed
    }

    fn run_watch_apply(
        &mut self,
        run: u64,
        r: Result<ServerCall, String>,
        every: u64,
        auto: bool,
        front: bool,
    ) -> bool {
        // 늦은 답(그 실행은 끝났다) · 그사이 사용자가 끔.
        if every == 0
            || !watching(&self.sess)
            || self.sess.watch.run != run
            || !self.sess.watch.in_call
        {
            return false;
        }
        let seen = match r {
            Ok(s) => s,
            Err(e) => {
                // 메타 세션 쪽 네트워크 오류는 다음 차례에 다시 · 그 밖(권한 없음)은 이 접속에서 끈다.
                if !crate::probe::is_connection_error(None, &e) {
                    self.sess.watch.off = true;
                    self.log_win.push(LogEntry::new(
                        LogKind::Info,
                        tf(RunWatchMsg::LogOff.into(), &[&self.sess.desc, &e]),
                    ));
                }
                return true;
            }
        };
        let w = &self.sess.watch;
        let safe = auto && w.autocommit && !w.script_tx && self.sess.tx_none();
        let quiet = self.sess.watch.last_event.elapsed().as_secs();
        match self.sess.watch.judge(seen, quiet, every, safe) {
            Act::None => return false,
            Act::Tell => {
                let body = tf(RunWatchMsg::ReplyLostManual.into(), &[&self.sess.desc]);
                self.log_win
                    .push(LogEntry::new(LogKind::Error, body.clone()));
                self.sess.status = body.clone();
                self.toasts.push(
                    toast::ToastKind::Warn,
                    t(RunWatchMsg::Title.into()).to_string(),
                    body,
                );
            }
            Act::Release(lost) => {
                let short = t(match lost {
                    Lost::Gone => RunWatchMsg::CardGone.into(),
                    Lost::Killed => RunWatchMsg::CardKilled.into(),
                    Lost::Reply => RunWatchMsg::CardReply.into(),
                });
                let body = tf(
                    match lost {
                        Lost::Gone => RunWatchMsg::BodyGone.into(),
                        Lost::Killed => RunWatchMsg::BodyKilled.into(),
                        Lost::Reply => RunWatchMsg::BodyReply.into(),
                    },
                    &[
                        &self.sess.desc,
                        self.sess.watch.key.as_ref().map_or("?", |k| &k.sid),
                    ],
                );
                // 카드는 "중지됨"이 아니라 이유로 끝낸다(뒤의 마감은 이미 끝난 카드를 건드리지 않는다).
                self.run_toast.finish(
                    self.sess.run_card,
                    runtoast::Phase::Error(short.to_string()),
                );
                self.abandon_worker_via(DiscPath::ServerLost, front);
                self.sess.run_cancel_at = None;
                self.sess.run_tracking = false;
                self.log_win
                    .push(LogEntry::new(LogKind::Error, body.clone()));
                self.output_push(self.sess.run_editor, crate::output::OutKind::Error, &body);
                self.sess.status = body.clone();
                self.toasts
                    .push(toast::ToastKind::Warn, short.to_string(), body);
                self.sync_run_stmt_button();
                self.sync_sess_ui();
            }
        }
        self.redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch() -> RunWatch {
        let mut w = RunWatch::new(Instant::now());
        w.set_key("513|35378|1");
        w.start(&["EXEC p(:a)".into()], Instant::now());
        w
    }

    #[test]
    fn key_accepts_only_three_numbers() {
        assert!(WatchKey::parse("513|35378|1").is_some());
        for bad in [
            "513",
            "513|35378",
            "513|x|1",
            "513||1",
            "1|2|3|4",
            "1 OR 1=1|2|3",
        ] {
            assert!(WatchKey::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn row_is_read_per_status_and_instance() {
        let k = WatchKey::parse("513|35378|1").expect("key");
        assert_eq!(k.read("1|ACTIVE|1300"), ServerCall::Active);
        assert_eq!(k.read("1|INACTIVE|45"), ServerCall::Idle(45));
        assert_eq!(k.read("1|KILLED|3"), ServerCall::Killed);
        assert_eq!(k.read("1|SNIPED|3"), ServerCall::Killed);
        assert_eq!(k.read("1|"), ServerCall::Absent);
        assert_eq!(k.read("1|CACHED|0"), ServerCall::Unknown);
        // 메타 세션이 다른 노드 = "없음"이 아니라 모름.
        assert_eq!(k.read("2|"), ServerCall::Unknown);
    }

    #[test]
    fn release_needs_two_sightings_in_a_row() {
        for (seen, lost) in [
            (ServerCall::Killed, Lost::Killed),
            (ServerCall::Idle(40), Lost::Reply),
        ] {
            let mut w = watch();
            assert_eq!(w.judge(seen, 40, 30, true), Act::None);
            // 사이에 "도는 중"이 끼면 처음부터.
            assert_eq!(w.judge(ServerCall::Active, 40, 30, true), Act::None);
            assert_eq!(w.judge(seen, 70, 30, true), Act::None);
            assert_eq!(w.judge(seen, 100, 30, true), Act::Release(lost));
        }
    }

    #[test]
    fn absent_counts_only_after_the_session_was_seen() {
        let mut w = watch();
        for _ in 0..4 {
            assert_eq!(w.judge(ServerCall::Absent, 90, 30, true), Act::None);
        }
        w.judge(ServerCall::Active, 90, 30, true);
        assert_eq!(w.judge(ServerCall::Absent, 90, 30, true), Act::None);
        // 세션이 없으면 미커밋 변경도 이미 없다 → 수동 커밋이어도 끝낸다.
        assert_eq!(
            w.judge(ServerCall::Absent, 90, 30, false),
            Act::Release(Lost::Gone)
        );
    }

    #[test]
    fn short_idle_or_recent_event_is_not_lost() {
        let mut w = watch();
        for _ in 0..3 {
            assert_eq!(w.judge(ServerCall::Idle(29), 90, 30, true), Act::None);
            assert_eq!(w.judge(ServerCall::Idle(90), 29, 30, true), Act::None);
        }
    }

    #[test]
    fn manual_commit_is_told_once_and_never_released() {
        let mut w = watch();
        assert_eq!(w.judge(ServerCall::Idle(40), 40, 30, false), Act::None);
        assert_eq!(w.judge(ServerCall::Idle(70), 70, 30, false), Act::Tell);
        for _ in 0..3 {
            assert_eq!(w.judge(ServerCall::Idle(99), 99, 30, false), Act::None);
        }
    }

    #[test]
    fn script_autocommit_means_manual_until_the_worker_is_dropped() {
        for s in ["SET AUTOCOMMIT OFF", "set auto on", "  Set  autocom off"] {
            assert!(sets_autocommit(s), "{s}");
        }
        for s in [
            "SET AUTOTRACE ON",
            "set autoprint on",
            "SET AUT ON",
            "SELECT 1",
            "set",
        ] {
            assert!(!sets_autocommit(s), "{s}");
        }
        let mut w = watch();
        w.start(
            &["SET AUTOCOMMIT OFF".into(), "EXEC p".into()],
            Instant::now(),
        );
        // 다음 실행에도 남는다(러너의 값이 이어진다).
        w.start(&["EXEC p".into()], Instant::now());
        assert!(w.script_tx);
        w.forget();
        assert!(!w.script_tx && w.key.is_none());
    }

    #[test]
    fn due_only_during_a_quiet_server_call() {
        let every = Duration::from_secs(30);
        let mut w = watch();
        assert!(w.due(every).is_none(), "문장 시작 전");
        let now = Instant::now();
        w.event(Some(true), now);
        assert!(w.due(every).is_some_and(|t| t >= now + every));
        w.event(Some(false), now);
        assert!(w.due(every).is_none(), "문장 끝");
        for s in ["CONNECT a@b", "  disconnect", "@x.sql", "start x.sql"] {
            w.start(&[s.to_string()], now);
            w.event(Some(true), now);
            assert!(w.due(every).is_none(), "{s}");
        }
        w.start(&["SELECT 1 FROM dual".into()], now);
        w.event(Some(true), now);
        assert!(w.due(every).is_some());
        w.off = true;
        assert!(w.due(every).is_none(), "권한 없음");
    }
}
