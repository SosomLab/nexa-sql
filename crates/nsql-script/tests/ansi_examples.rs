//! docs/109 §16 점검 자동화(T-326 · 12-05) — 표준 문법 예문(`examples/ansi/*.sql`)을 두 층에서 본다. 키 · 마우스 · 접속 없음.
//!
//! - ① 분리 · 어휘: 예문 머리의 `-- statements: N`과 실제 문장 수가 **모든 방언에서** 같다(문자열 · 주석 안의 `;`가 문장을 끊지 않는다).
//! - ② 완성(문법 표 수준): 절마다 "다음에 올 수 있는 낱말"에 표준 절이 있고, **그 방언에 없는 문법은 없다**(틀린 후보 = 고르면 구문 오류).
//!
//! ③ 강조 · ④ 실서버 실행은 여기서 보지 않는다(109 §16 표).
#![allow(clippy::unwrap_used)]

use nsql_core::Dialect;
use nsql_script::grammar::for_dialect;
use nsql_script::split::{split_script_in, ItemKind};

const DIALECTS: &[Option<Dialect>] = &[
    None,
    Some(Dialect::Oracle),
    Some(Dialect::Mssql),
    Some(Dialect::Postgres),
    Some(Dialect::Sqlite),
    Some(Dialect::Mysql),
    Some(Dialect::Clickhouse),
    Some(Dialect::Db2),
    Some(Dialect::Access),
];

fn examples() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/ansi");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "sql"))
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                // Windows 체크아웃의 CRLF로 결과가 갈리지 않게.
                std::fs::read_to_string(e.path())
                    .unwrap()
                    .replace("\r\n", "\n"),
            )
        })
        .collect();
    out.sort();
    assert!(!out.is_empty(), "examples/ansi 에 예문이 없다");
    out
}

/// ① 문장 수 = 머리에 적은 수 — 방언을 가리지 않는다 · 해석 실패(Invalid) 0.
#[test]
fn example_statement_counts_match_in_every_dialect() {
    for (name, text) in examples() {
        let want: usize = text
            .lines()
            .find_map(|l| l.strip_prefix("-- statements:"))
            .unwrap_or_else(|| panic!("{name}: `-- statements: N` 머리가 없다"))
            .trim()
            .parse()
            .unwrap();
        for d in DIALECTS {
            let items = split_script_in(&text, *d);
            let invalid: Vec<&str> = items
                .iter()
                .filter(|i| matches!(i.kind, ItemKind::Invalid(_)))
                .map(|i| i.text.as_str())
                .collect();
            assert!(invalid.is_empty(), "{name} {d:?}: 해석 실패 {invalid:?}");
            assert_eq!(
                items.len(),
                want,
                "{name} {d:?}: {:?}",
                items
                    .iter()
                    .map(|i| i.text.lines().next().unwrap_or(""))
                    .collect::<Vec<_>>()
            );
        }
    }
}

/// ② 절 뒤 후보 표 — (자리, 낱말, 그 문법이 있는 방언들). 표에 없는 방언에서는 그 낱말이 **나오지 않아야** 한다.
/// 자리 = `start`(문장 시작) 또는 절 이름. 방언별 유무는 기억에 의한 판정이다(공식 문법 대조 전 · 109 §16 결과 표에 적는다).
#[test]
fn standard_clauses_are_offered_only_where_the_dialect_has_them() {
    use Dialect::{Access, Clickhouse, Db2, Mssql, Mysql, Oracle, Postgres, Sqlite};
    let all = [
        Oracle, Mssql, Postgres, Sqlite, Mysql, Clickhouse, Db2, Access,
    ];
    let table: &[(&str, &str, &[Dialect])] = &[
        ("start", "CALL", &[Oracle, Postgres, Mysql, Db2]),
        ("start", "START TRANSACTION", &[Postgres, Mysql]),
        ("FROM", "LATERAL", &[Oracle, Postgres, Mysql, Db2]),
        ("JOIN", "LATERAL", &[Oracle, Postgres, Mysql, Db2]),
        (
            "GROUP BY",
            "GROUPING SETS",
            &[Oracle, Mssql, Postgres, Clickhouse, Db2],
        ),
        (
            "GROUP BY",
            "ROLLUP",
            &[Oracle, Mssql, Postgres, Clickhouse, Db2],
        ),
        (
            "GROUP BY",
            "CUBE",
            &[Oracle, Mssql, Postgres, Clickhouse, Db2],
        ),
        ("WHERE", "WINDOW", &[Postgres, Sqlite, Mysql, Clickhouse]),
        ("GROUP BY", "WINDOW", &[Postgres, Sqlite, Mysql, Clickhouse]),
        ("HAVING", "WINDOW", &[Postgres, Sqlite, Mysql, Clickhouse]),
    ];
    let words = |d: Option<Dialect>, place: &str| -> Vec<String> {
        let g = for_dialect(d);
        if place == "start" {
            g.start().to_vec()
        } else {
            g.next(place).map(<[String]>::to_vec).unwrap_or_default()
        }
    };
    for (place, word, has) in table {
        // 방언을 모르면(ansi) 표준 절은 전부 나온다.
        assert!(
            words(None, place).iter().any(|w| w == word),
            "ansi {place}: {word} 없음"
        );
        for d in all {
            let got = words(Some(d), place).iter().any(|w| w == word);
            assert_eq!(got, has.contains(&d), "{d:?} {place}: {word}");
        }
    }
    // WINDOW 절 안: 창 정의에 쓰는 낱말 · 컬럼 자리.
    let pg = for_dialect(Some(Postgres));
    let w = pg.next("WINDOW").expect("window clause");
    assert!(w.iter().any(|k| k == "PARTITION BY") && w.iter().any(|k| k == "ORDER BY"));
    assert!(for_dialect(None)
        .objects("CALL")
        .expect("call")
        .contains(&"function".to_string()));
}
