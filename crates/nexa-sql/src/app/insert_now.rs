//! ★ 편집기 "지금 넣기"(T-331 · 사용자 12-10 "방언별 리터럴"): 캐럿(선택)마다 지금 일자 · 시간 · 일시 · 타임스탬프를
//! **그 방언에서 바로 실행되는 리터럴**로 넣는다 — 그리드 · 값 창의 "지금으로"(87 §4-1)는 칸 값(평문)이고, 여기는 SQL 글이다.
//! 글자(`YYYY-MM-DD` · `HH:MM:SS` · 소수 초)는 그리드와 같은 [`crate::grid::now_text`]에서 나온다.

use crate::grid::now_text;
use crate::sessions;
use nexa_ctl::gridedit::CellKind;
use nsql_core::Dialect;

/// 지금 리터럴(순수): `what` = `date` · `time` · `datetime` · `ts`(소수 초 3자리).
/// 표준 꼴(`DATE '…'` · `TIME '…'` · `TIMESTAMP '…'`)이 그대로 되는 방언은 그것을 쓰고, 안 되는 방언만 갈린다 —
/// Oracle 일시 = `TO_DATE`(DATE 컬럼과 견줄 때 `TIMESTAMP` 리터럴은 컬럼 쪽을 변환시켜 인덱스를 못 탄다) · 시간 타입이 없어 글 ·
/// SQL Server = `CAST('…' AS date/time/datetime2)`(리터럴 머리 낱말이 없다) · SQLite = 글(타입이 글) · Db2 = 함수 꼴 ·
/// ClickHouse = `toDate` 류 · Access = `#…#`(소수 초 없음).
pub(crate) fn now_literal(dialect: Dialect, what: &str, now: &nsql_log::LocalTime) -> String {
    let date = now_text("date", CellKind::Date, 0, now, None);
    let time = now_text("time", CellKind::Time, 0, now, None);
    let dt = format!("{date} {time}");
    let ts = now_text("ts", CellKind::DateTime, 3, now, None);
    let q = |s: &str| format!("'{s}'");
    match (dialect, what) {
        (Dialect::Sqlite, "date") => q(&date),
        (Dialect::Sqlite, "time") => q(&time),
        (Dialect::Sqlite, "ts") => q(&ts),
        (Dialect::Sqlite, _) => q(&dt),
        (Dialect::Mssql, "date") => format!("CAST('{date}' AS date)"),
        (Dialect::Mssql, "time") => format!("CAST('{time}' AS time(0))"),
        (Dialect::Mssql, "ts") => format!("CAST('{ts}' AS datetime2(3))"),
        (Dialect::Mssql, _) => format!("CAST('{dt}' AS datetime2(0))"),
        (Dialect::Oracle, "date") => format!("DATE '{date}'"),
        (Dialect::Oracle, "time") => q(&time),
        (Dialect::Oracle, "ts") => format!("TIMESTAMP '{ts}'"),
        (Dialect::Oracle, _) => format!("TO_DATE('{dt}', 'YYYY-MM-DD HH24:MI:SS')"),
        (Dialect::Db2, "date") => format!("DATE('{date}')"),
        (Dialect::Db2, "time") => format!("TIME('{time}')"),
        (Dialect::Db2, "ts") => format!("TIMESTAMP('{ts}')"),
        (Dialect::Db2, _) => format!("TIMESTAMP('{dt}')"),
        (Dialect::Clickhouse, "date") => format!("toDate('{date}')"),
        (Dialect::Clickhouse, "time") => q(&time),
        (Dialect::Clickhouse, "ts") => format!("toDateTime64('{ts}', 3)"),
        (Dialect::Clickhouse, _) => format!("toDateTime('{dt}')"),
        (Dialect::Access, "date") => format!("#{date}#"),
        (Dialect::Access, "time") => format!("#{time}#"),
        (Dialect::Access, _) => format!("#{dt}#"),
        (Dialect::Postgres | Dialect::Mysql | Dialect::Duckdb | Dialect::Odbc, "date") => {
            format!("DATE '{date}'")
        }
        (Dialect::Postgres | Dialect::Mysql | Dialect::Duckdb | Dialect::Odbc, "time") => {
            format!("TIME '{time}'")
        }
        (Dialect::Postgres | Dialect::Mysql | Dialect::Duckdb | Dialect::Odbc, "ts") => {
            format!("TIMESTAMP '{ts}'")
        }
        (Dialect::Postgres | Dialect::Mysql | Dialect::Duckdb | Dialect::Odbc, _) => {
            format!("TIMESTAMP '{dt}'")
        }
    }
}

impl crate::App {
    /// 캐럿(선택)마다 지금 리터럴을 넣는다 — 선택이 있으면 바꾼다 · 되돌리기 한 단계 · 캐럿은 넣은 글 뒤.
    /// 방언 = 접속 중이면 그 세션 · 아니면 마지막 접속 대상(오류 요약과 같은 규칙 `sessions::error_dialect`).
    pub(crate) fn editor_insert_now(&mut self, what: &str) {
        if self.editors.active_view().is_some() {
            return;
        }
        let dialect = sessions::error_dialect(
            self.sess.connected,
            self.sess.dialect,
            self.sess.last_spec.as_ref().and_then(|s| s.dialect),
        );
        let lit = now_literal(dialect, what, &nsql_log::now_local());
        let regs = self.editors.cur().regions();
        let edits: Vec<(usize, usize, &str)> =
            regs.iter().map(|&(a, b)| (a, b, lit.as_str())).collect();
        if edits.is_empty() {
            return;
        }
        let n = lit.chars().count() as isize;
        let mut shift = 0isize;
        let carets: Vec<(usize, usize)> = regs
            .iter()
            .map(|&(a, b)| {
                let at = (a as isize + shift + n) as usize;
                shift += n - (b - a) as isize;
                (at, at)
            })
            .collect();
        let mut inv = nexa_ctl::Invalidations::default();
        self.ed_mut().replace_many(&edits, &mut inv);
        self.ed_mut().set_regions_pub(&carets);
        self.redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::now_literal;
    use nsql_core::Dialect;

    #[test]
    fn now_literal_per_dialect() {
        let now = nsql_log::LocalTime {
            year: 2026,
            month: 12,
            day: 10,
            hour: 1,
            min: 2,
            sec: 3,
            ms: 45,
        };
        let l = |d, w| now_literal(d, w, &now);
        // 표준 꼴이 되는 방언.
        for d in [
            Dialect::Postgres,
            Dialect::Mysql,
            Dialect::Duckdb,
            Dialect::Odbc,
        ] {
            assert_eq!(l(d, "date"), "DATE '2026-12-10'");
            assert_eq!(l(d, "time"), "TIME '01:02:03'");
            assert_eq!(l(d, "datetime"), "TIMESTAMP '2026-12-10 01:02:03'");
            assert_eq!(l(d, "ts"), "TIMESTAMP '2026-12-10 01:02:03.045'");
        }
        // Oracle: 일시 = TO_DATE · 시간 타입 없음 = 글.
        assert_eq!(l(Dialect::Oracle, "date"), "DATE '2026-12-10'");
        assert_eq!(l(Dialect::Oracle, "time"), "'01:02:03'");
        assert_eq!(
            l(Dialect::Oracle, "datetime"),
            "TO_DATE('2026-12-10 01:02:03', 'YYYY-MM-DD HH24:MI:SS')"
        );
        assert_eq!(
            l(Dialect::Oracle, "ts"),
            "TIMESTAMP '2026-12-10 01:02:03.045'"
        );
        // SQL Server: CAST.
        assert_eq!(l(Dialect::Mssql, "date"), "CAST('2026-12-10' AS date)");
        assert_eq!(l(Dialect::Mssql, "time"), "CAST('01:02:03' AS time(0))");
        assert_eq!(
            l(Dialect::Mssql, "datetime"),
            "CAST('2026-12-10 01:02:03' AS datetime2(0))"
        );
        assert_eq!(
            l(Dialect::Mssql, "ts"),
            "CAST('2026-12-10 01:02:03.045' AS datetime2(3))"
        );
        // SQLite: 글.
        assert_eq!(l(Dialect::Sqlite, "date"), "'2026-12-10'");
        assert_eq!(l(Dialect::Sqlite, "ts"), "'2026-12-10 01:02:03.045'");
        // 그 밖.
        assert_eq!(
            l(Dialect::Db2, "datetime"),
            "TIMESTAMP('2026-12-10 01:02:03')"
        );
        assert_eq!(
            l(Dialect::Clickhouse, "ts"),
            "toDateTime64('2026-12-10 01:02:03.045', 3)"
        );
        assert_eq!(l(Dialect::Access, "ts"), "#2026-12-10 01:02:03#");
    }
}
