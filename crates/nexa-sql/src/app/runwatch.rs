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

    /// 늘 한 행 — `메타 세션의 인스턴스|상태|마지막 상태 변화 뒤 초|serial#|노드 번호`(세션이 없으면 첫 칸만).
    pub(crate) fn sql(&self) -> String {
        format!(
            "SELECT {INSTANCE_SQL} || '|' || (SELECT status || '|' || last_call_et || '|' || serial# || '|' || SYS_CONTEXT('USERENV','INSTANCE') FROM v$session WHERE sid = {} AND audsid = {}) FROM dual",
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

/// 서버 세션을 끝내는 데 필요한 나머지(D-596) — `serial#`과 RAC 노드 번호.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ServerId {
    serial: u64,
    node: u64,
}

impl ServerId {
    /// [`WatchKey::sql`]의 행에서(세션이 없거나 꼴이 다르면 None).
    fn read(row: &str) -> Option<Self> {
        let mut p = row.split('|').skip(3).map(|s| s.trim().parse().ok());
        Some(ServerId {
            serial: p.next()??,
            node: p.next()??,
        })
    }
}

/// 토스트 [종료 문장 열기]의 동작 접두 — 뒤는 `앱 세션 id:sid:serial#:audsid:노드`(접속을 버린 뒤에도 누를 수 있게 값을 싣는다).
pub(crate) const KILL_ACT: &str = "runwatch.kill:";

/// 동작 글 → (앱 세션 id, 새 탭에 넣을 스크립트). 숫자만 받는다.
fn kill_script(act: &str) -> Option<(u64, String)> {
    let v: Vec<u64> = act
        .strip_prefix(KILL_ACT)?
        .split(':')
        .map(|s| s.parse().ok())
        .collect::<Option<_>>()?;
    let [sess, sid, serial, audsid, node] = v[..] else {
        return None;
    };
    Some((
        sess,
        format!(
            "-- {}\nSELECT sid, serial#, status, last_call_et, username, program\n  FROM v$session\n WHERE sid = {sid} AND serial# = {serial} AND audsid = {audsid};\n\n-- {}\nALTER SYSTEM KILL SESSION '{sid},{serial},@{node}' IMMEDIATE;\n",
            t(RunWatchMsg::KillCheck.into()),
            t(RunWatchMsg::KillNote.into()),
        ),
    ))
}

/// 안에서 스스로 커밋했을 수 있는 문장인가 — 프로시저 호출 · 익명 블록(D-595). 일반 DML은 COMMIT이 따로 가므로 아니다.
fn self_commits(stmt: &str) -> bool {
    stmt.trim_start().starts_with("<<")
        || matches!(
            nsql_core::first_keyword(stmt).as_str(),
            "BEGIN" | "DECLARE" | "CALL" | "EXEC" | "EXECUTE"
        )
}

/// 같은 문장인지 견줄 꼴(끝의 `;` · `/` · 공백 차이는 같은 문장).
fn stmt_key(stmt: &str) -> &str {
    stmt.trim()
        .trim_end_matches(|c: char| c.is_whitespace() || c == ';' || c == '/')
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
pub(crate) type WatchResult = (u64, u64, Result<(ServerCall, Option<ServerId>), String>);

/// 메타 스레드에서 한 문장.
pub(crate) fn watch_query(
    s: &mut dyn Session,
    key: &WatchKey,
) -> Result<(ServerCall, Option<ServerId>), String> {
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
        .map_or((ServerCall::Unknown, None), |v| {
            let row = v.display();
            (key.read(&row), ServerId::read(&row))
        }))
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
    /// 지금 도는 문장(스스로 커밋할 수 있는 것만).
    cur: Option<String>,
    /// 응답이 유실된 그런 문장 — 같은 문장의 첫 재실행은 한 번 더 묻는다(D-595). 접속을 버려도 남는다.
    lost: Option<String>,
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
            cur: None,
            lost: None,
        }
    }

    /// 서버행 문장 시작 — [`Self::event`] 뒤에.
    pub(crate) fn begin(&mut self, stmt: Option<&String>) {
        self.cur = stmt
            .filter(|s| self_commits(s))
            .map(|s| stmt_key(s).to_string());
    }

    /// 응답이 유실됐다 — 재실행 때 물을 문장으로 적어 둔다.
    fn mark_lost(&mut self) {
        if self.cur.is_some() {
            self.lost = self.cur.take();
        }
    }

    /// 이 실행이 응답이 유실된 문장을 다시 보내는가(`whole` = 한 항목으로 보낼 때의 본문).
    pub(crate) fn repeats_lost(&self, items: &[String], whole: &str) -> bool {
        self.lost
            .as_deref()
            .is_some_and(|l| stmt_key(whole) == l || items.iter().any(|i| stmt_key(i) == l))
    }

    /// 사용자가 확인하고 다시 실행했다.
    pub(crate) fn lost_confirmed(&mut self) {
        self.lost = None;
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
            // 문장이 끝났다 = 결과를 안다(늦게라도 온 응답이면 물을 것이 없다).
            let ended = self.cur.take();
            if ended.is_some() && !c && self.lost == ended {
                self.lost = None;
            }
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
        r: Result<(ServerCall, Option<ServerId>), String>,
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
        let (seen, server) = match r {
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
                // 응답이 늦게라도 오면 문장 끝 사건이 지운다 · 사용자가 접속을 끊으면 재실행 때 묻는다.
                let cur = self.sess.watch.cur.clone();
                self.sess.watch.mark_lost();
                self.sess.watch.cur = cur;
                let kill = self.kill_act(server);
                let body = tf(RunWatchMsg::ReplyLostManual.into(), &[&self.sess.desc]);
                self.log_win
                    .push(LogEntry::new(LogKind::Error, body.clone()));
                self.sess.status = body.clone();
                self.lost_toast(t(RunWatchMsg::Title.into()), body, kill);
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
                // 서버에 남는 세션은 응답 유실뿐이다(없음 · KILL은 서버가 이미 치운다).
                let kill = match lost {
                    Lost::Reply => self.kill_act(server),
                    Lost::Gone | Lost::Killed => None,
                };
                // 세션이 사라진 것도 응답을 못 받은 것이다 — 그 전에 끝나 커밋했을 수 있다.
                self.sess.watch.mark_lost();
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
                self.lost_toast(short, body, kill);
                self.sync_run_stmt_button();
                self.sync_sess_ui();
            }
        }
        self.redraw();
        true
    }

    /// 남은 서버 세션의 [종료 문장 열기] 동작 글(serial#을 모르면 None).
    fn kill_act(&self, server: Option<ServerId>) -> Option<String> {
        let (k, s) = (self.sess.watch.key.as_ref()?, server?);
        Some(format!(
            "{KILL_ACT}{}:{}:{}:{}:{}",
            self.sess.id, k.sid, s.serial, k.audsid, s.node
        ))
    }

    fn lost_toast(&mut self, title: &str, body: String, kill: Option<String>) {
        let kind = toast::ToastKind::Warn;
        match kill {
            Some(act) => {
                self.toasts
                    .push_button(kind, title, body, t(RunWatchMsg::BtnKill.into()), &act)
            }
            None => self.toasts.push(kind, title, body),
        }
    }

    /// 토스트 [종료 문장 열기](D-596): 확인 조회 + 종료 문장을 **새 탭에 넣기만** 한다(실행은 사용자).
    pub(crate) fn open_kill_script(&mut self, act: &str) {
        let Some((sess, text)) = kill_script(act) else {
            return;
        };
        let Some(spec) = self
            .all_sess()
            .find(|s| s.id == sess)
            .and_then(|s| s.spec.clone())
        else {
            return;
        };
        let before = self.editors.active_id();
        self.new_tab_on(&spec);
        // 탭 상한에 걸려 새 탭이 안 생겼으면 보던 탭의 글을 건드리지 않는다.
        if self.editors.active_id() == before {
            return;
        }
        self.ed_mut()
            .replace_range(0, 0, &text, &mut crate::Invalidations::default());
        self.sess.status = t(RunWatchMsg::KillOpened.into()).to_string();
        self.redraw();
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
        assert_eq!(k.read("1|INACTIVE|45|77|2"), ServerCall::Idle(45));
        assert_eq!(
            ServerId::read("1|INACTIVE|45|77|2"),
            Some(ServerId {
                serial: 77,
                node: 2
            })
        );
        assert_eq!(ServerId::read("1|"), None);
    }

    #[test]
    fn kill_script_takes_numbers_only() {
        let (sess, text) = kill_script("runwatch.kill:4:513:77:35378:2").expect("act");
        assert_eq!(sess, 4);
        assert!(text.contains("ALTER SYSTEM KILL SESSION '513,77,@2' IMMEDIATE;"));
        assert!(text.contains("sid = 513 AND serial# = 77 AND audsid = 35378;"));
        for bad in [
            "runwatch.kill:4:513:77:35378",
            "runwatch.kill:4:513:77:35378:2:9",
            "runwatch.kill:4:513:7' OR:35378:2",
            "other:4:513:77:35378:2",
        ] {
            assert!(kill_script(bad).is_none(), "{bad}");
        }
    }

    /// D-595: 응답이 유실된 프로시저·블록만 다시 보낼 때 묻는다 · 결과를 알게 되면 묻지 않는다.
    #[test]
    fn lost_procedure_is_asked_again_until_its_result_is_known() {
        let run = |w: &mut RunWatch, s: &str| {
            w.start(&[s.into()], Instant::now());
            w.event(Some(true), Instant::now());
            w.begin(Some(&s.to_string()));
        };
        let again = |w: &RunWatch, s: &str| w.repeats_lost(&[s.to_string()], "");
        let mut w = watch();
        for dml in [
            "UPDATE t SET a = 1",
            "SELECT 1 FROM dual",
            "CREATE PROCEDURE p IS",
        ] {
            run(&mut w, dml);
            w.mark_lost();
            assert!(!again(&w, dml), "{dml}");
        }
        for p in [
            "EXEC p(1)",
            "begin p; end;",
            "/* c */ DECLARE x INT; BEGIN NULL; END;",
            "call p()",
        ] {
            run(&mut w, p);
            w.mark_lost();
            w.forget(); // 접속을 버려도 남는다
            assert!(again(&w, p) && again(&w, &format!("  {p};\n/")), "{p}");
            assert!(w.repeats_lost(&[], p), "{p}");
            assert!(!again(&w, "EXEC other"), "{p}");
        }
        // 다른 문장이 끝나도 남고 · 같은 문장의 결과가 오면 지운다.
        run(&mut w, "EXEC other");
        w.event(Some(false), Instant::now());
        assert!(again(&w, "call p()"));
        run(&mut w, "call p()");
        w.event(Some(false), Instant::now());
        assert!(!again(&w, "call p()"));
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
