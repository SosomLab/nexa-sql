//! SQLite 테이블 재생성의 실행(docs/132 §8 · T-525 S-6) — **전부 아니면 전무**.
//!
//! SQLite는 컬럼 타입 · NULL · 기본값 · 제약을 `ALTER`로 바꾸지 못한다. 공식 절차(새 테이블을 만들어 행을 옮기고 원본을 지운 뒤
//! 이름을 바꾼다)를 **한 트랜잭션** 안에서 돌리고, 데이터 보호 세 겹(61 §1-7)을 이 경로에 맞춰 건다:
//!
//! - 사전: 재생성할 수 있는 세션인가([`rebuild_allowed`]) · 외래키 강제를 실제로 껐는가(켜진 채 `DROP TABLE`을 하면 원본의 행을
//!   지우면서 **자식 테이블의 `ON DELETE CASCADE`가 돈다** = 다른 테이블의 행이 사라진다)
//! - 실행 중: 옮긴 뒤 새 테이블의 행 수 = 원본의 행 수 · 외래키 위반 0 · 다시 만든 뷰가 열린다([`rebuild_verdict`]) ·
//!   문장 하나라도 실패하거나 판정이 어긋나면 `ROLLBACK` = 원본이 그대로 남는다
//! - 사후: 껐던 외래키 강제를 **성공 · 실패 어느 쪽이든** 되돌리고 되돌렸는지 확인한다
//!
//! 판정은 순수 함수 둘(MC/DC 시험)이고, 실행기는 그 판정을 따르기만 한다.

use crate::Runner;
use nsql_core::{Dialect, ExecRequest, ExecResult, Session, Value};

/// 재생성 한 번에 보낼 문장들(호스트의 `nsql-ddl`이 만든다 · 이 크레이트는 뜻을 모른다).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RebuildScript {
    /// 원본 테이블(인용된 이름 · 행 수 조회용).
    pub table: String,
    /// 새 구조의 임시 테이블(인용된 이름).
    pub temp: String,
    /// 원본에 기대는 뷰를 지우는 문장들(원본을 지우기 전에).
    pub drop_views: Vec<String>,
    /// `CREATE TABLE <임시> (…)`.
    pub create: String,
    /// `INSERT INTO <임시> (…) SELECT … FROM <원본>`.
    pub copy: String,
    /// `DROP TABLE <원본>`.
    pub drop: String,
    /// `ALTER TABLE <임시> RENAME TO <원본 이름>`.
    pub rename: String,
    /// 인덱스 · 트리거 · 뷰를 다시 만드는 문장들(순서대로).
    pub recreate: Vec<String>,
    /// 테이블 이름도 바꿀 때만: 다 되살린 뒤 `ALTER TABLE <원본> RENAME TO <새 이름>`(없으면 빈 글).
    pub final_rename: String,
    /// 끝난 뒤의 테이블(인용된 이름 · 마지막 행 수 조회용) — 비어 있으면 `table`.
    pub final_table: String,
    /// 다시 만든 뷰를 열어 보는 문장들(`SELECT 1 FROM <뷰> LIMIT 0`).
    pub view_checks: Vec<String>,
}

/// 재생성을 시작하지 않는 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebuildDenied {
    /// SQLite 세션이 아니다.
    NotSqlite,
    /// 읽기 전용 프로필.
    ReadOnly,
    /// 열린 트랜잭션이 있다(이 절차는 자기 트랜잭션을 연다 · 외래키 설정은 트랜잭션 안에서 바뀌지 않는다).
    TxOpen,
    /// 접속이 없다.
    NoSession,
}

/// 실행 중 판정이 어긋난 까닭.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RebuildFail {
    /// 외래키 강제를 끄지 못했다(아무것도 바꾸지 않았다).
    ForeignKeysStillOn,
    /// 옮긴 행 수가 다르다.
    RowCount { before: u64, after: u64 },
    /// 행 수를 세지 못했다.
    CountUnknown,
    /// 외래키 위반이 생겼다(위반 행 수).
    ForeignKeyViolations(u64),
    /// 다시 만든 뷰가 열리지 않는다.
    ViewBroken(String),
    /// 문장이 실패했다(단계 이름 · 서버 글).
    Statement { step: &'static str, message: String },
}

/// 재생성 결과.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RebuildReport {
    /// 커밋했다 = 새 구조가 적용됐다.
    pub committed: bool,
    /// 되돌렸다 = 원본 그대로다.
    pub rolled_back: bool,
    /// ★ 되돌리지 못했다 — 트랜잭션이 열린 채다(사용자가 ROLLBACK 해야 한다).
    pub rollback_needed: bool,
    /// 옮긴 행 수(커밋했을 때).
    pub rows: u64,
    /// 이 절차가 외래키 강제를 껐는가.
    pub fk_was_on: bool,
    /// ★ 껐던 외래키 강제를 되돌리지 못했다 — 이 접속은 외래키를 검사하지 않는 상태다.
    pub fk_restore_failed: bool,
    pub denied: Option<RebuildDenied>,
    pub fail: Option<RebuildFail>,
    /// 보낸 문장(순서대로 · 로그용).
    pub sent: Vec<String>,
}

/// 재생성을 시작해도 되는가. 조건마다 독립으로 결과를 바꾼다(MC/DC 시험 `rebuild_allowed_mcdc`).
pub const fn rebuild_allowed(
    is_sqlite: bool,
    has_session: bool,
    read_only: bool,
    tx_open: bool,
) -> Result<(), RebuildDenied> {
    if !is_sqlite {
        return Err(RebuildDenied::NotSqlite);
    }
    if !has_session {
        return Err(RebuildDenied::NoSession);
    }
    if read_only {
        return Err(RebuildDenied::ReadOnly);
    }
    if tx_open {
        return Err(RebuildDenied::TxOpen);
    }
    Ok(())
}

/// 커밋해도 되는가 — 행 수가 같고(둘 다 셀 수 있었고) · 외래키 위반이 없고 · 뷰가 전부 열린다. 하나라도 어긋나면 되돌린다
/// (MC/DC 시험 `rebuild_verdict_mcdc`).
pub fn rebuild_verdict(
    before: Option<u64>,
    after: Option<u64>,
    fk_violations: u64,
    broken_view: Option<&str>,
) -> Result<u64, RebuildFail> {
    let (Some(before), Some(after)) = (before, after) else {
        return Err(RebuildFail::CountUnknown);
    };
    if before != after {
        return Err(RebuildFail::RowCount { before, after });
    }
    if fk_violations > 0 {
        return Err(RebuildFail::ForeignKeyViolations(fk_violations));
    }
    if let Some(v) = broken_view {
        return Err(RebuildFail::ViewBroken(v.to_string()));
    }
    Ok(after)
}

fn first_int(r: &ExecResult) -> Option<u64> {
    match r.result_sets.first()?.rows.first()?.first()? {
        Value::Int(i) => u64::try_from(*i).ok(),
        Value::Float(f) => Some(*f as u64),
        Value::Decimal(d) | Value::Str(d) => d.trim().parse().ok(),
        _ => None,
    }
}

struct Exec<'a> {
    sess: &'a mut Box<dyn Session>,
    sent: Vec<String>,
}

impl Exec<'_> {
    fn run(&mut self, sql: &str) -> Result<ExecResult, String> {
        self.sent.push(sql.to_string());
        self.sess
            .execute(&ExecRequest {
                sql: sql.to_string(),
                params: Vec::new(),
            })
            .map_err(|e| e.message)
    }
    fn int(&mut self, sql: &str) -> Option<u64> {
        self.run(sql).ok().as_ref().and_then(first_int)
    }
}

impl Runner {
    /// SQLite 테이블 재생성을 한 트랜잭션으로 돌린다(모듈 머리 글). 호스트는 `committed`만 믿는다 — 그 밖은 원본 그대로다
    /// (`rollback_needed`가 서면 트랜잭션이 열린 채라는 뜻 = 사용자에게 알린다).
    pub fn sqlite_rebuild(&mut self, script: &RebuildScript) -> RebuildReport {
        let mut rep = RebuildReport::default();
        let tx_open = self.tx_open || self.tx_user;
        if let Err(d) = rebuild_allowed(
            self.engine.dialect == Dialect::Sqlite,
            self.session.is_some(),
            self.read_only,
            tx_open,
        ) {
            rep.denied = Some(d);
            return rep;
        }
        let Some(sess) = self.session.as_mut() else {
            rep.denied = Some(RebuildDenied::NoSession);
            return rep;
        };
        let mut x = Exec {
            sess,
            sent: Vec::new(),
        };
        // ① 외래키 강제: 켜져 있으면 끈다 — 트랜잭션 **밖에서**(안에서는 효과가 없다) · 껐는지 다시 읽어 확인한다.
        //    뷰만 바꾸는 묶음(`table` 빈 글 = 뷰 이름 변경)은 테이블을 지우지 않으므로 건드리지 않는다.
        rep.fk_was_on = !script.table.is_empty() && x.int("PRAGMA foreign_keys") == Some(1);
        if rep.fk_was_on {
            let off = x.run("PRAGMA foreign_keys = OFF").is_ok()
                && x.int("PRAGMA foreign_keys") == Some(0);
            if !off {
                // 못 껐다 = 아무것도 바꾸지 않았다(되돌릴 것도 없다 — 값은 여전히 켜져 있다).
                rep.fail = Some(RebuildFail::ForeignKeysStillOn);
                rep.sent = x.sent;
                return rep;
            }
        }
        // ② ~ ⑪ 한 트랜잭션.
        let outcome = match x.run("BEGIN IMMEDIATE") {
            Err(message) => Err(RebuildFail::Statement {
                step: "begin",
                message,
            }),
            Ok(_) => {
                let r = Self::rebuild_body(&mut x, script);
                match &r {
                    Ok(_) => match x.run("COMMIT") {
                        Ok(_) => rep.committed = true,
                        Err(message) => {
                            // 커밋이 거절됐다 → 되돌린다.
                            rep.fail = Some(RebuildFail::Statement {
                                step: "commit",
                                message,
                            });
                            match x.run("ROLLBACK") {
                                Ok(_) => rep.rolled_back = true,
                                Err(_) => rep.rollback_needed = true,
                            }
                        }
                    },
                    Err(_) => match x.run("ROLLBACK") {
                        Ok(_) => rep.rolled_back = true,
                        Err(_) => rep.rollback_needed = true,
                    },
                }
                r
            }
        };
        match outcome {
            Ok(rows) if rep.committed => rep.rows = rows,
            Ok(_) => {}
            Err(f) => rep.fail = Some(f),
        }
        // ⑫ 껐던 외래키 강제를 되돌린다 — 성공 · 실패 어느 쪽이든 · 트랜잭션이 닫힌 뒤에만 효과가 있다.
        if rep.fk_was_on {
            let on = !rep.rollback_needed
                && x.run("PRAGMA foreign_keys = ON").is_ok()
                && x.int("PRAGMA foreign_keys") == Some(1);
            rep.fk_restore_failed = !on;
        }
        rep.sent = x.sent;
        rep
    }

    /// 트랜잭션 안의 일: 옮기고 · 판정한다. `Err` = 되돌려야 한다.
    fn rebuild_body(x: &mut Exec<'_>, s: &RebuildScript) -> Result<u64, RebuildFail> {
        let step = |x: &mut Exec<'_>, step: &'static str, sql: &str| {
            x.run(sql)
                .map(|_| ())
                .map_err(|message| RebuildFail::Statement { step, message })
        };
        // 뷰만 바꾸는 묶음(뷰 이름 변경 · 132 §6): 옛 뷰를 지우고 · 새 이름으로 만들고 · 열리는지 본다 — 옮길 행이 없다.
        if s.table.is_empty() {
            for v in &s.drop_views {
                step(x, "drop view", v)?;
            }
            for r in &s.recreate {
                step(x, "recreate", r)?;
            }
            return match s.view_checks.iter().find(|q| x.run(q).is_err()) {
                Some(q) => Err(RebuildFail::ViewBroken(q.clone())),
                None => Ok(0),
            };
        }
        let before = x.int(&format!("SELECT COUNT(*) FROM {}", s.table));
        step(x, "create", &s.create)?;
        step(x, "copy", &s.copy)?;
        let after = x.int(&format!("SELECT COUNT(*) FROM {}", s.temp));
        // 옮긴 수가 다르면 원본을 지우기 **전에** 멈춘다.
        rebuild_verdict(before, after, 0, None)?;
        for v in &s.drop_views {
            step(x, "drop view", v)?;
        }
        step(x, "drop", &s.drop)?;
        step(x, "rename", &s.rename)?;
        for r in &s.recreate {
            step(x, "recreate", r)?;
        }
        // 이름도 바꾸는 재생성: 옛 이름으로 다 되살린 뒤에 한 번(서버가 트리거 · 뷰 · 다른 테이블의 외래 키 글을 따라 고친다).
        if !s.final_rename.is_empty() {
            step(x, "rename to new name", &s.final_rename)?;
        }
        // 외래키 위반: 위반 행마다 한 줄이 나온다 — 줄 수를 센다.
        let violations = x
            .run("PRAGMA foreign_key_check")
            .map(|r| {
                r.result_sets
                    .first()
                    .map_or(0, |rs| u64::try_from(rs.rows.len()).unwrap_or(u64::MAX))
            })
            .map_err(|message| RebuildFail::Statement {
                step: "foreign key check",
                message,
            })?;
        let broken = s
            .view_checks
            .iter()
            .find(|q| x.run(q).is_err())
            .map(String::as_str);
        // 이름을 바꾼 뒤의 행 수로 한 번 더 본다(이름 변경 뒤에도 같은 수여야 한다).
        let final_table = if s.final_table.is_empty() {
            &s.table
        } else {
            &s.final_table
        };
        let final_count = x.int(&format!("SELECT COUNT(*) FROM {final_table}"));
        rebuild_verdict(before, final_count, violations, broken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConnectSpec;
    use crate::Opener;
    use nsql_driver_sqlite::SqliteSession;

    fn runner() -> Runner {
        let opener: Opener = Box::new(|spec: &ConnectSpec| {
            let s = SqliteSession::open(spec.database.as_deref().unwrap_or(":memory:"))?;
            Ok(Box::new(s) as Box<dyn Session>)
        });
        let s = SqliteSession::open(":memory:").expect("open");
        Runner::new(Dialect::Sqlite, opener).with_session(Box::new(s), "sqlite :memory:")
    }

    fn exec(r: &mut Runner, sql: &str) -> ExecResult {
        r.session
            .as_mut()
            .expect("session")
            .execute(&ExecRequest {
                sql: sql.to_string(),
                params: Vec::new(),
            })
            .unwrap_or_else(|e| panic!("{sql}: {}", e.message))
    }

    fn int(r: &mut Runner, sql: &str) -> u64 {
        first_int(&exec(r, sql)).unwrap_or_else(|| panic!("no int: {sql}"))
    }

    /// 부모(`p`) · 자식(`c` — 부모를 `ON DELETE CASCADE`로 가리킨다) · 부모에 딸린 인덱스 · 뷰.
    fn seed(r: &mut Runner) {
        for sql in [
            "PRAGMA foreign_keys = ON",
            "CREATE TABLE p (id INTEGER PRIMARY KEY, name TEXT, qty TEXT)",
            "CREATE INDEX p_name ON p (name)",
            "CREATE TABLE c (id INTEGER PRIMARY KEY, pid INTEGER REFERENCES p (id) ON DELETE CASCADE)",
            "CREATE VIEW pv AS SELECT id, name FROM p",
            "INSERT INTO p VALUES (1, 'a', '10'), (2, 'b', '20'), (3, 'c', 'x')",
            "INSERT INTO c VALUES (10, 1), (11, 2), (12, 2)",
        ] {
            exec(r, sql);
        }
    }

    /// `qty`의 타입을 INTEGER로 바꾸는 재생성.
    fn script() -> RebuildScript {
        RebuildScript {
            table: "\"p\"".into(),
            temp: "\"p__nsql_new\"".into(),
            drop_views: vec!["DROP VIEW \"pv\"".into()],
            create: "CREATE TABLE \"p__nsql_new\" (id INTEGER PRIMARY KEY, name TEXT, qty INTEGER)"
                .into(),
            copy: "INSERT INTO \"p__nsql_new\" (id, name, qty) SELECT id, name, qty FROM \"p\""
                .into(),
            drop: "DROP TABLE \"p\"".into(),
            rename: "ALTER TABLE \"p__nsql_new\" RENAME TO \"p\"".into(),
            recreate: vec![
                "CREATE INDEX p_name ON p (name)".into(),
                "CREATE VIEW pv AS SELECT id, name FROM p".into(),
            ],
            view_checks: vec!["SELECT 1 FROM \"pv\" LIMIT 0".into()],
            ..RebuildScript::default()
        }
    }

    fn table_sql(r: &mut Runner, name: &str) -> String {
        let rs = exec(
            r,
            &format!("SELECT sql FROM sqlite_master WHERE name = '{name}'"),
        );
        format!("{:?}", rs.result_sets[0].rows)
    }

    /// 성공: 구조가 바뀌고 · 행이 전부 남고 · **자식 테이블의 행이 그대로**(외래키를 끄지 않았다면 CASCADE로 사라진다) ·
    /// 인덱스 · 뷰가 다시 있고 · 외래키 강제가 다시 켜져 있다.
    #[test]
    fn rebuild_commits_and_keeps_every_row() {
        let mut r = runner();
        seed(&mut r);
        let rep = r.sqlite_rebuild(&script());
        assert!(rep.committed, "{rep:?}");
        assert_eq!(rep.rows, 3);
        assert!(rep.fk_was_on && !rep.fk_restore_failed);
        assert!(table_sql(&mut r, "p").contains("qty INTEGER"));
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM p"), 3);
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM c"), 3);
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM pv"), 3);
        assert_eq!(
            int(
                &mut r,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'p_name'"
            ),
            1
        );
        assert_eq!(int(&mut r, "PRAGMA foreign_keys"), 1);
        // 임시 테이블이 남지 않았다.
        assert_eq!(
            int(
                &mut r,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'p__nsql_new'"
            ),
            0
        );
        // 외래키가 여전히 강제된다(없는 부모를 가리키는 행은 거절).
        let bad = r.session.as_mut().expect("s").execute(&ExecRequest {
            sql: "INSERT INTO c VALUES (99, 999)".into(),
            params: Vec::new(),
        });
        assert!(bad.is_err());
    }

    /// 원본이 그대로인지: 정의 글 · 행 · 자식 행 · 인덱스 · 뷰 · 외래키 설정 · 임시 테이블 없음 · 열린 트랜잭션 없음.
    fn assert_untouched(r: &mut Runner, before_sql: &str) {
        assert_eq!(table_sql(r, "p"), before_sql);
        assert_eq!(int(r, "SELECT COUNT(*) FROM p"), 3);
        assert_eq!(int(r, "SELECT COUNT(*) FROM c"), 3);
        assert_eq!(int(r, "SELECT COUNT(*) FROM pv"), 3);
        assert_eq!(
            int(
                r,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'p_name'"
            ),
            1
        );
        assert_eq!(
            int(
                r,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'p__nsql_new'"
            ),
            0
        );
        assert_eq!(int(r, "PRAGMA foreign_keys"), 1);
        // 트랜잭션이 닫혀 있다 = 새 트랜잭션을 열 수 있다.
        exec(r, "BEGIN");
        exec(r, "ROLLBACK");
    }

    /// 실패 주입 — 어느 단계에서 실패해도 통째로 되돌아가 원본이 그대로다.
    #[test]
    fn any_failure_rolls_everything_back() {
        // (까닭, 스크립트를 망가뜨리는 법, 기대하는 실패 판별)
        type Break = fn(&mut RebuildScript);
        let cases: [(&str, Break); 6] = [
            ("create fails", |s| s.create = "CREATE TABLE".into()),
            ("copy fails", |s| {
                s.copy = "INSERT INTO \"p__nsql_new\" SELECT * FROM nope".into();
            }),
            // 옮긴 행 수가 모자라다(3 → 2).
            ("row count differs", |s| {
                s.copy = "INSERT INTO \"p__nsql_new\" (id, name, qty) SELECT id, name, qty FROM \"p\" WHERE id < 3".into();
            }),
            ("rename fails", |s| {
                s.rename = "ALTER TABLE nope RENAME TO p".into();
            }),
            ("recreate fails", |s| {
                s.recreate
                    .push("CREATE INDEX bad ON p (no_such_column)".into());
            }),
            // 다시 만든 뷰가 열리지 않는다(없는 컬럼을 고른다 · 만들 때는 통과하고 열 때 실패).
            ("view is broken", |s| {
                s.recreate[1] = "CREATE VIEW pv AS SELECT id, gone FROM p".into();
            }),
        ];
        for (why, brk) in cases {
            let mut r = runner();
            seed(&mut r);
            let before = table_sql(&mut r, "p");
            let mut s = script();
            brk(&mut s);
            let rep = r.sqlite_rebuild(&s);
            assert!(!rep.committed, "{why}: {rep:?}");
            assert!(rep.rolled_back, "{why}: {rep:?}");
            assert!(!rep.rollback_needed && !rep.fk_restore_failed, "{why}");
            assert!(rep.fail.is_some(), "{why}");
            assert_untouched(&mut r, &before);
        }
    }

    /// 새 구조가 기존 행을 받지 못하면(NOT NULL에 NULL · 자식이 가리키는 부모가 사라짐) 되돌아간다.
    #[test]
    fn data_that_does_not_fit_rolls_back() {
        // 외래키 위반: 부모의 행 하나를 옮기지 않으면 행 수 판정이 먼저 잡는다 → 대신 부모의 키 값을 바꿔 옮긴다.
        let mut r = runner();
        seed(&mut r);
        let before = table_sql(&mut r, "p");
        let mut s = script();
        s.copy =
            "INSERT INTO \"p__nsql_new\" (id, name, qty) SELECT id + 100, name, qty FROM \"p\""
                .into();
        let rep = r.sqlite_rebuild(&s);
        assert_eq!(
            rep.fail,
            Some(RebuildFail::ForeignKeyViolations(3)),
            "{rep:?}"
        );
        assert!(rep.rolled_back);
        assert_untouched(&mut r, &before);
        // NOT NULL 위반은 옮기는 문장이 실패한다.
        let mut s = script();
        s.create =
            "CREATE TABLE \"p__nsql_new\" (id INTEGER PRIMARY KEY, name TEXT, qty INTEGER NOT NULL)"
                .into();
        s.copy =
            "INSERT INTO \"p__nsql_new\" (id, name, qty) SELECT id, name, NULL FROM \"p\"".into();
        let rep = r.sqlite_rebuild(&s);
        assert!(matches!(
            rep.fail,
            Some(RebuildFail::Statement { step: "copy", .. })
        ));
        assert_untouched(&mut r, &before);
    }

    /// 외래키 강제가 꺼져 있던 접속은 꺼진 채로 둔다(켜지 않는다).
    #[test]
    fn foreign_keys_off_stays_off() {
        let mut r = runner();
        seed(&mut r);
        exec(&mut r, "PRAGMA foreign_keys = OFF");
        let rep = r.sqlite_rebuild(&script());
        assert!(rep.committed && !rep.fk_was_on, "{rep:?}");
        assert_eq!(int(&mut r, "PRAGMA foreign_keys"), 0);
        assert!(!rep.sent.iter().any(|s| s.contains("foreign_keys = ON")));
    }

    /// 시작하지 않는 경우: 열린 트랜잭션 · 읽기 전용 — 문장을 하나도 보내지 않는다.
    #[test]
    fn denied_sends_nothing() {
        let mut r = runner();
        seed(&mut r);
        r.tx_user = true;
        let rep = r.sqlite_rebuild(&script());
        assert_eq!(rep.denied, Some(RebuildDenied::TxOpen));
        assert!(rep.sent.is_empty() && !rep.committed);
        r.tx_user = false;
        r.read_only = true;
        let rep = r.sqlite_rebuild(&script());
        assert_eq!(rep.denied, Some(RebuildDenied::ReadOnly));
        assert!(rep.sent.is_empty());
    }

    /// MC/DC — 조건 넷이 각각 혼자서 결과를 바꾼다(기준 = 전부 통과하는 조합).
    #[test]
    fn rebuild_allowed_mcdc() {
        assert_eq!(rebuild_allowed(true, true, false, false), Ok(()));
        assert_eq!(
            rebuild_allowed(false, true, false, false),
            Err(RebuildDenied::NotSqlite)
        );
        assert_eq!(
            rebuild_allowed(true, false, false, false),
            Err(RebuildDenied::NoSession)
        );
        assert_eq!(
            rebuild_allowed(true, true, true, false),
            Err(RebuildDenied::ReadOnly)
        );
        assert_eq!(
            rebuild_allowed(true, true, false, true),
            Err(RebuildDenied::TxOpen)
        );
    }

    /// MC/DC — 판정의 조건(세기 가능 둘 · 행 수 같음 · 위반 0 · 뷰 열림)이 각각 혼자서 결과를 바꾼다.
    #[test]
    fn rebuild_verdict_mcdc() {
        assert_eq!(rebuild_verdict(Some(5), Some(5), 0, None), Ok(5));
        assert_eq!(
            rebuild_verdict(None, Some(5), 0, None),
            Err(RebuildFail::CountUnknown)
        );
        assert_eq!(
            rebuild_verdict(Some(5), None, 0, None),
            Err(RebuildFail::CountUnknown)
        );
        assert_eq!(
            rebuild_verdict(Some(5), Some(4), 0, None),
            Err(RebuildFail::RowCount {
                before: 5,
                after: 4
            })
        );
        assert_eq!(
            rebuild_verdict(Some(5), Some(5), 1, None),
            Err(RebuildFail::ForeignKeyViolations(1))
        );
        assert_eq!(
            rebuild_verdict(Some(5), Some(5), 0, Some("v")),
            Err(RebuildFail::ViewBroken("v".into()))
        );
        // 빈 테이블도 통과한다(0 = 0).
        assert_eq!(rebuild_verdict(Some(0), Some(0), 0, None), Ok(0));
    }

    /// 재생성 + 테이블 이름 변경(T-525 · 12-08): 옛 이름으로 다 되살린 뒤 맨 끝에서 이름을 바꾼다 — 행이 전부 남고 ·
    /// 자식의 외래 키 · 기대는 뷰가 **새 이름을 가리키고** · 외래 키 강제가 되살아나 새 부모로 동작한다. 마지막 문장이
    /// 실패하면(이미 있는 이름) 통째로 되돌려 원본 그대로.
    #[test]
    fn rebuild_then_rename_follows_dependents() {
        let mut r = runner();
        seed(&mut r);
        exec(&mut r, "CREATE TABLE taken (id INTEGER)");
        let before = table_sql(&mut r, "p");
        // 실패: 새 이름이 이미 있다 → 되돌림.
        let mut bad = script();
        bad.final_rename = "ALTER TABLE \"p\" RENAME TO \"taken\"".into();
        bad.final_table = "\"taken\"".into();
        let rep = r.sqlite_rebuild(&bad);
        assert!(
            !rep.committed && rep.rolled_back && !rep.rollback_needed,
            "{rep:?}"
        );
        assert_untouched(&mut r, &before);
        // 성공.
        let mut s = script();
        s.final_rename = "ALTER TABLE \"p\" RENAME TO \"p2\"".into();
        s.final_table = "\"p2\"".into();
        let rep = r.sqlite_rebuild(&s);
        assert!(rep.committed && rep.fail.is_none(), "{rep:?}");
        assert_eq!(rep.rows, 3);
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM p2"), 3);
        assert_eq!(
            int(
                &mut r,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'p'"
            ),
            0
        );
        assert!(table_sql(&mut r, "p2").contains("qty INTEGER"));
        // 기대는 것들이 새 이름을 따라갔다: 뷰 · 자식의 외래 키 · 인덱스.
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM pv"), 3);
        assert!(
            table_sql(&mut r, "pv").contains("p2"),
            "{}",
            table_sql(&mut r, "pv")
        );
        assert!(
            table_sql(&mut r, "c").contains("p2"),
            "{}",
            table_sql(&mut r, "c")
        );
        assert_eq!(
            int(
                &mut r,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'p_name' AND tbl_name = 'p2'"
            ),
            1
        );
        // 자식 행 그대로 · 외래 키 강제가 새 부모로 산다(부모 행을 지우면 CASCADE).
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM c"), 3);
        assert_eq!(int(&mut r, "PRAGMA foreign_keys"), 1);
        exec(&mut r, "DELETE FROM p2 WHERE id = 2");
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM c"), 1);
    }

    /// 뷰만 바꾸는 묶음(뷰 이름 변경): 성공 = 새 이름만 남는다 · 다시 만들기가 실패하면 옛 뷰가 그대로 · 외래키 설정은 건드리지 않는다.
    #[test]
    fn view_swap_commits_or_restores() {
        let mut r = runner();
        seed(&mut r);
        let swap = |create: &str| RebuildScript {
            drop_views: vec!["DROP VIEW \"pv\"".into()],
            recreate: vec![create.into()],
            view_checks: vec!["SELECT 1 FROM \"pv2\" LIMIT 0".into()],
            ..RebuildScript::default()
        };
        // 실패: 새 정의가 없는 컬럼을 쓴다 → 되돌림 · 옛 뷰 그대로.
        let rep = r.sqlite_rebuild(&swap("CREATE VIEW \"pv2\" AS SELECT nope FROM p"));
        assert!(
            !rep.committed && rep.rolled_back && !rep.rollback_needed,
            "{rep:?}"
        );
        assert!(!rep.fk_was_on && !rep.fk_restore_failed);
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM pv"), 3);
        assert_eq!(int(&mut r, "PRAGMA foreign_keys"), 1);
        // 성공: 새 이름만 남는다.
        let rep = r.sqlite_rebuild(&swap("CREATE VIEW \"pv2\" AS SELECT id, name FROM p"));
        assert!(rep.committed && rep.fail.is_none(), "{rep:?}");
        assert_eq!(int(&mut r, "SELECT COUNT(*) FROM pv2"), 3);
        assert_eq!(
            int(
                &mut r,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'pv'"
            ),
            0
        );
        assert_eq!(int(&mut r, "PRAGMA foreign_keys"), 1);
    }
}
