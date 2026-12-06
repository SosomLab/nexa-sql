//! 방언별 문장 렌더(순수). 규칙 표 = docs/119 §3-3.

use crate::{
    Blocked, Change, Column, Dialect, Index, Key, KeyKind, Plan, Reason, Risk, Stmt, Table,
};

/// 인용 없이 쓰면 안 되는 흔한 예약어(전 방언 공통의 작은 집합 — 호스트의 방언 표가 더 넓다 · 여기는 안전망).
const RESERVED: &[&str] = &[
    "ALL",
    "ALTER",
    "AND",
    "AS",
    "ASC",
    "BETWEEN",
    "BY",
    "CASE",
    "CHECK",
    "COLUMN",
    "COMMENT",
    "CONSTRAINT",
    "CREATE",
    "DATE",
    "DEFAULT",
    "DELETE",
    "DESC",
    "DISTINCT",
    "DROP",
    "ELSE",
    "END",
    "EXISTS",
    "FOREIGN",
    "FROM",
    "GRANT",
    "GROUP",
    "HAVING",
    "IN",
    "INDEX",
    "INSERT",
    "INTO",
    "IS",
    "JOIN",
    "KEY",
    "LEVEL",
    "LIKE",
    "NOT",
    "NULL",
    "NUMBER",
    "ON",
    "OR",
    "ORDER",
    "PRIMARY",
    "REFERENCES",
    "ROW",
    "ROWS",
    "SELECT",
    "SET",
    "SIZE",
    "TABLE",
    "THEN",
    "TO",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USER",
    "VALUES",
    "VIEW",
    "WHEN",
    "WHERE",
    "WITH",
];

/// 방언 식별자(필요할 때만 인용): 글자·숫자·`_`·`$`만이고 그 방언의 접힘 대소문자와 같으며 예약어가 아니면 그대로.
#[must_use]
pub fn ident(d: Dialect, name: &str) -> String {
    let mut chars = name.chars();
    let head_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    let rest_ok = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    let case_ok = match d {
        Dialect::Oracle => !name.chars().any(|c| c.is_ascii_lowercase()),
        Dialect::Postgres => !name.chars().any(|c| c.is_ascii_uppercase()),
        Dialect::Mssql | Dialect::Mysql | Dialect::Sqlite => true,
    };
    let reserved = RESERVED.iter().any(|r| r.eq_ignore_ascii_case(name));
    if head_ok && rest_ok && case_ok && !reserved {
        return name.to_string();
    }
    match d {
        Dialect::Mssql => format!("[{}]", name.replace(']', "]]")),
        Dialect::Mysql => format!("`{}`", name.replace('`', "``")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

/// 사용자가 새로 친 이름을 그 방언의 기본 접힘으로(Oracle 대문자 · PostgreSQL 소문자) — `"…"`로 감쌌으면 벗기고 그대로.
#[must_use]
pub fn fold_new_name(d: Dialect, typed: &str) -> String {
    let t = typed.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        return t[1..t.len() - 1].replace("\"\"", "\"");
    }
    match d {
        Dialect::Oracle => t.to_uppercase(),
        Dialect::Postgres => t.to_lowercase(),
        _ => t.to_string(),
    }
}

/// 새 인덱스의 기본 이름 틀(DataGrip 도움말 "Code Generation"의 예시 틀과 같은 문법·같은 값 · 설정 `tbledit.index_name`).
pub const INDEX_NAME_TEMPLATE: &str = "{table}_{columns}_{unique?u:}index";

/// 인덱스 이름 틀을 푼다: `{table}` = 테이블 이름 · `{columns}` = 컬럼 이름을 `_`로 이은 것 · `{unique?A:B}` = 유니크면 `A`,
/// 아니면 `B` · 그 밖의 글자는 그대로(모르는 `{…}`도 그대로). 컬럼이 아직 없으면 겹친 `_`를 하나로 줄인다. 순수.
#[must_use]
pub fn index_name(template: &str, table: &str, cols: &[String], unique: bool) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let token = &rest[open + 1..open + close];
        match token {
            "table" => out.push_str(table),
            "columns" => out.push_str(&cols.join("_")),
            t if t.starts_with("unique?") => {
                let (yes, no) = t["unique?".len()..]
                    .split_once(':')
                    .unwrap_or((&t[7..], ""));
                out.push_str(if unique { yes } else { no });
            }
            _ => out.push_str(&rest[open..=open + close]),
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    if cols.is_empty() {
        while out.contains("__") {
            out = out.replace("__", "_");
        }
    }
    out
}

/// `스키마.이름`(스키마가 비면 이름만).
#[must_use]
pub fn qualified(d: Dialect, schema: &str, name: &str) -> String {
    if schema.is_empty() {
        ident(d, name)
    } else {
        format!("{}.{}", ident(d, schema), ident(d, name))
    }
}

fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// SQL Server N'…' 리터럴.
fn nlit(s: &str) -> String {
    format!("N'{}'", s.replace('\'', "''"))
}

fn cols(d: Dialect, names: &[String]) -> String {
    names
        .iter()
        .map(|c| ident(d, c))
        .collect::<Vec<_>>()
        .join(", ")
}

/// 인덱스 컬럼 목록 — 항목의 꼬리(`이름 [COLLATE 콜레이션] [DESC]`)를 떼어 이름만 인용한 뒤 다시 붙인다.
fn index_cols(d: Dialect, items: &[String]) -> String {
    items
        .iter()
        .map(|c| {
            let (name, coll, desc) = crate::split_index_col(c);
            let mut out = ident(d, name);
            if let Some(cl) = coll {
                out.push_str(" COLLATE ");
                out.push_str(&collation_name(d, cl));
            }
            crate::with_order(&out, desc)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// 콜레이션 이름의 표기(T-525 · 12-01): PostgreSQL은 늘 인용(`"C"` · `"en_US"` — 대소문자를 지킨다) · 그 밖은 단순 식별자
/// (영문자·숫자·`_`)면 그대로(SQLite `NOCASE`) · 아니면 인용.
fn collation_name(d: Dialect, name: &str) -> String {
    let simple = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    if d != Dialect::Postgres && simple {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

/// 외래 키 대상(`스키마.이름` 또는 `이름`).
fn ref_name(d: Dialect, s: &str) -> String {
    match s.split_once('.') {
        Some((sc, n)) => qualified(d, sc, n),
        None => ident(d, s),
    }
}

fn key_body(d: Dialect, k: &Key) -> String {
    match k.kind {
        KeyKind::Primary => format!("PRIMARY KEY ({})", cols(d, &k.cols)),
        KeyKind::Unique => format!("UNIQUE ({})", cols(d, &k.cols)),
        KeyKind::Check => format!("CHECK ({})", k.check.trim()),
        KeyKind::Foreign => {
            let mut s = format!(
                "FOREIGN KEY ({}) REFERENCES {}",
                cols(d, &k.cols),
                ref_name(d, &k.ref_table)
            );
            if !k.ref_cols.is_empty() {
                s.push_str(&format!(" ({})", cols(d, &k.ref_cols)));
            }
            let od = k.on_delete.trim();
            if !od.is_empty() && !od.eq_ignore_ascii_case("NO ACTION") {
                s.push_str(&format!(" ON DELETE {}", od.to_uppercase()));
            }
            let ou = k.on_update.trim();
            if !ou.is_empty() && !ou.eq_ignore_ascii_case("NO ACTION") && d != Dialect::Oracle {
                s.push_str(&format!(" ON UPDATE {}", ou.to_uppercase()));
            }
            s
        }
    }
}

fn key_clause(d: Dialect, k: &Key) -> String {
    if k.name.is_empty() {
        key_body(d, k)
    } else {
        format!("CONSTRAINT {} {}", ident(d, &k.name), key_body(d, k))
    }
}

/// 컬럼 정의(이름 타입 기본값 NULL) — `mysql_full` = MySQL `MODIFY`용 전체 정의(코멘트 포함).
fn col_def(d: Dialect, c: &Column, table: &str) -> String {
    let mut s = format!("{} {}", ident(d, &c.name), c.data_type.trim());
    let def = c.default.trim();
    match d {
        Dialect::Mssql => {
            if !def.is_empty() {
                s.push_str(&format!(
                    " CONSTRAINT {} DEFAULT {def}",
                    ident(d, &df_name(table, &c.name))
                ));
            }
            s.push_str(if c.nullable { " NULL" } else { " NOT NULL" });
        }
        Dialect::Mysql => {
            s.push_str(if c.nullable { " NULL" } else { " NOT NULL" });
            if !def.is_empty() {
                s.push_str(&format!(" DEFAULT {def}"));
            }
            if !c.comment.is_empty() {
                s.push_str(&format!(" COMMENT {}", lit(&c.comment)));
            }
        }
        Dialect::Oracle | Dialect::Postgres | Dialect::Sqlite => {
            if !def.is_empty() {
                s.push_str(&format!(" DEFAULT {def}"));
            }
            if !c.nullable {
                s.push_str(" NOT NULL");
            }
        }
    }
    s
}

/// SQL Server 기본값 제약 이름 관례.
fn df_name(table: &str, col: &str) -> String {
    format!("DF_{table}_{col}")
}

/// SQL Server: 그 컬럼의 기본값 제약(이름을 모른다)을 찾아 지우는 배치 한 덩어리.
fn mssql_drop_default(schema: &str, table: &str, col: &str) -> String {
    let obj = format!(
        "{}.{}",
        brack(if schema.is_empty() { "dbo" } else { schema }),
        brack(table)
    );
    // `EXEC( )` 안에는 리터럴·변수만 올 수 있다(함수 호출 불가 — 11-27 실서버 "'QUOTENAME' 근처의 구문") → 문장을 변수에 먼저 만든다.
    // 제약이 없으면 `+`가 NULL을 내어 실행하지 않는다.
    format!(
        "DECLARE @nsql_df sysname = (SELECT dc.name FROM sys.default_constraints dc JOIN sys.columns c ON c.object_id = dc.parent_object_id AND c.column_id = dc.parent_column_id WHERE dc.parent_object_id = OBJECT_ID({}) AND c.name = {}); DECLARE @nsql_sql nvarchar(max) = N'ALTER TABLE {} DROP CONSTRAINT ' + QUOTENAME(@nsql_df); IF @nsql_sql IS NOT NULL EXEC(@nsql_sql)",
        nlit(&obj),
        nlit(col),
        obj.replace('\'', "''")
    )
}

fn brack(s: &str) -> String {
    format!("[{}]", s.replace(']', "]]"))
}

/// SQL Server 코멘트(MS_Description) — 원래 있었는지에 따라 추가/수정/삭제.
fn mssql_comment(
    schema: &str,
    table: &str,
    level2: Option<(&str, &str)>,
    from: &str,
    to: &str,
) -> Option<String> {
    mssql_comment_on("TABLE", schema, table, level2, from, to)
}

/// 위와 같되 1단계 객체 종류를 정한다(`TABLE` · `VIEW`).
fn mssql_comment_on(
    level1: &str,
    schema: &str,
    table: &str,
    level2: Option<(&str, &str)>,
    from: &str,
    to: &str,
) -> Option<String> {
    let proc_ = match (from.is_empty(), to.is_empty()) {
        (true, true) => return None,
        (true, false) => "sp_addextendedproperty",
        (false, false) => "sp_updateextendedproperty",
        (false, true) => "sp_dropextendedproperty",
    };
    let mut s = format!("EXEC sys.{proc_} @name = N'MS_Description'");
    if !to.is_empty() {
        s.push_str(&format!(", @value = {}", nlit(to)));
    }
    s.push_str(&format!(
        ", @level0type = N'SCHEMA', @level0name = {}, @level1type = N'{level1}', @level1name = {}",
        nlit(if schema.is_empty() { "dbo" } else { schema }),
        nlit(table)
    ));
    if let Some((kind, name)) = level2 {
        s.push_str(&format!(
            ", @level2type = N'{kind}', @level2name = {}",
            nlit(name)
        ));
    }
    Some(s)
}

/// 인덱스 하나의 `CREATE INDEX`(재생성 계획이 쓴다 · 132 §8).
pub(crate) fn index_create_public(d: Dialect, t: &Table, i: &Index) -> String {
    let tq = qualified(d, &t.schema, &t.name);
    index_create(d, t, &tq, i)
}

fn index_create(d: Dialect, t: &Table, tq: &str, i: &Index) -> String {
    let name = match d {
        Dialect::Oracle | Dialect::Sqlite => qualified(d, &t.schema, &i.name),
        _ => ident(d, &i.name),
    };
    let on = if d == Dialect::Sqlite {
        ident(d, &t.name)
    } else {
        tq.to_string()
    };
    // 방언별 옵션(T-525 12-03): PostgreSQL = `USING` · `INCLUDE` · `WHERE` / SQL Server = `CLUSTERED` · `INCLUDE` · `WHERE`.
    //   그 밖 방언의 옵션 글은 편집기가 받지 않는다(여기 오면 무시).
    let opt = match d {
        Dialect::Postgres | Dialect::Mssql => {
            crate::parse_index_options(&i.options).unwrap_or_default()
        }
        _ => crate::IndexOptions::default(),
    };
    let mut sql = format!(
        "CREATE {}{}INDEX {name} ON {on}{} ({})",
        if i.unique { "UNIQUE " } else { "" },
        if opt.clustered && d == Dialect::Mssql {
            "CLUSTERED "
        } else {
            ""
        },
        if !opt.method.is_empty() && d == Dialect::Postgres {
            format!(" USING {}", opt.method)
        } else {
            String::new()
        },
        index_cols(d, &i.cols)
    );
    if !opt.include.is_empty() {
        let cols: Vec<String> = opt.include.iter().map(|c| ident(d, c)).collect();
        sql.push_str(&format!(" INCLUDE ({})", cols.join(", ")));
    }
    if !opt.filter.is_empty() {
        sql.push_str(&format!(" WHERE {}", opt.filter));
    }
    // MySQL 계열 = 코멘트가 인덱스 정의의 일부(따로 바꾸는 문장이 없다).
    if d == Dialect::Mysql && !i.comment.is_empty() {
        sql.push_str(&format!(" COMMENT {}", lit(&i.comment)));
    }
    sql
}

/// 인덱스 코멘트 한 건(T-525 12-02) — `from` = 원래 코멘트(새 인덱스면 빈 값).
/// PostgreSQL `COMMENT ON INDEX`(빈 값 = NULL) · SQL Server 확장 속성(level2 INDEX · 추가/수정/삭제) · MySQL 계열 = 코멘트만 바꾸는
/// 문장이 없어 **한 `ALTER TABLE`에서 지우고 다시 만든다**(원자적) · Oracle · SQLite = 인덱스 코멘트가 없다(막힘).
fn index_comment(d: Dialect, t: &Table, tq: &str, i: &Index, from: &str, o: &mut Out) {
    match d {
        Dialect::Postgres => o.push(
            format!(
                "COMMENT ON INDEX {} IS {}",
                qualified(d, &t.schema, &i.name),
                if i.comment.is_empty() {
                    "NULL".to_string()
                } else {
                    lit(&i.comment)
                }
            ),
            Risk::Safe,
        ),
        Dialect::Mssql => {
            if let Some(s) = mssql_comment(
                &t.schema,
                &t.name,
                Some(("INDEX", &i.name)),
                from,
                &i.comment,
            ) {
                o.push(s, Risk::Safe);
            }
        }
        Dialect::Mysql => o.push(
            format!(
                "ALTER TABLE {tq} DROP INDEX {name}, ADD {}INDEX {name} ({}){}",
                if i.unique { "UNIQUE " } else { "" },
                index_cols(d, &i.cols),
                if i.comment.is_empty() {
                    String::new()
                } else {
                    format!(" COMMENT {}", lit(&i.comment))
                },
                name = ident(d, &i.name),
            ),
            Risk::Warn,
        ),
        Dialect::Oracle | Dialect::Sqlite => o.block(&i.name, Reason::NotSupported),
    }
}

fn index_drop(d: Dialect, t: &Table, tq: &str, name: &str) -> String {
    match d {
        Dialect::Mssql | Dialect::Mysql => format!("DROP INDEX {} ON {tq}", ident(d, name)),
        _ => format!("DROP INDEX {}", qualified(d, &t.schema, name)),
    }
}

struct Out {
    plan: Plan,
}

impl Out {
    fn push(&mut self, sql: String, risk: Risk) {
        self.plan.stmts.push(Stmt { sql, risk });
    }
    fn block(&mut self, what: &str, reason: Reason) {
        let b = Blocked {
            what: what.to_string(),
            reason,
        };
        if !self.plan.blocked.contains(&b) {
            self.plan.blocked.push(b);
        }
    }
}

fn drop_key(d: Dialect, tq: &str, k: &Key, o: &mut Out) {
    let sql = match (d, k.kind) {
        (Dialect::Sqlite, _) => return o.block(&k.name, Reason::NeedsRebuild),
        (Dialect::Mysql, KeyKind::Primary) => format!("ALTER TABLE {tq} DROP PRIMARY KEY"),
        (Dialect::Mysql, KeyKind::Unique) => {
            format!("ALTER TABLE {tq} DROP INDEX {}", ident(d, &k.name))
        }
        (Dialect::Mysql, KeyKind::Foreign) => {
            format!("ALTER TABLE {tq} DROP FOREIGN KEY {}", ident(d, &k.name))
        }
        (Dialect::Mysql, KeyKind::Check) => {
            // `DROP CHECK`는 MySQL만 받는다(MariaDB 11.4 = 구문 오류 · 12-05 실서버) → 둘 다 받는 `DROP CONSTRAINT`(MySQL 8.0.19+).
            format!("ALTER TABLE {tq} DROP CONSTRAINT {}", ident(d, &k.name))
        }
        _ => format!("ALTER TABLE {tq} DROP CONSTRAINT {}", ident(d, &k.name)),
    };
    o.push(sql, Risk::Warn);
}

fn add_key(d: Dialect, tq: &str, k: &Key, o: &mut Out) {
    if d == Dialect::Sqlite {
        return o.block(&k.name, Reason::NeedsRebuild);
    }
    o.push(
        format!("ALTER TABLE {tq} ADD {}", key_clause(d, k)),
        Risk::Warn,
    );
}

pub(crate) fn plan(d: Dialect, t: &Table, changes: &[Change]) -> Plan {
    let tq = qualified(d, &t.schema, &t.name);
    let mut o = Out {
        plan: Plan::default(),
    };

    // 1) 제약·인덱스 삭제(외래 키 먼저).
    for fk_pass in [true, false] {
        for c in changes {
            if let Change::DropKey(k) = c {
                if (k.kind == KeyKind::Foreign) == fk_pass {
                    drop_key(d, &tq, k, &mut o);
                }
            }
        }
    }
    for c in changes {
        if let Change::DropIndex(i) = c {
            o.push(index_drop(d, t, &tq, &i.name), Risk::Safe);
        }
    }
    // 2) 컬럼 이름.
    for c in changes {
        if let Change::RenameColumn { from, to } = c {
            let sql = match d {
                Dialect::Mssql => format!(
                    "EXEC sp_rename {}, {}, N'COLUMN'",
                    nlit(&format!(
                        "{}.{}.{}",
                        brack(if t.schema.is_empty() {
                            "dbo"
                        } else {
                            &t.schema
                        }),
                        brack(&t.name),
                        brack(from)
                    )),
                    nlit(to)
                ),
                _ => format!(
                    "ALTER TABLE {tq} RENAME COLUMN {} TO {}",
                    ident(d, from),
                    ident(d, to)
                ),
            };
            o.push(sql, Risk::Safe);
        }
    }
    // 3) 컬럼 추가.
    for c in changes {
        if let Change::AddColumn { col, after, at_end } = c {
            let def = col_def(d, col, &t.name);
            let risk = if !col.nullable && col.default.trim().is_empty() {
                Risk::Warn
            } else {
                Risk::Safe
            };
            let sql = match d {
                Dialect::Oracle => format!("ALTER TABLE {tq} ADD ({def})"),
                Dialect::Mssql => format!("ALTER TABLE {tq} ADD {def}"),
                Dialect::Mysql => {
                    let pos = match (at_end, after) {
                        (true, _) => String::new(),
                        (false, Some(a)) => format!(" AFTER {}", ident(d, a)),
                        (false, None) => " FIRST".to_string(),
                    };
                    format!("ALTER TABLE {tq} ADD COLUMN {def}{pos}")
                }
                Dialect::Postgres | Dialect::Sqlite => format!("ALTER TABLE {tq} ADD COLUMN {def}"),
            };
            o.push(sql, risk);
            // 가운데에 넣기는 MySQL만 — 다른 방언은 끝에 더해지고 그 사실을 알린다.
            if !at_end && d != Dialect::Mysql {
                o.block(&col.name, Reason::NeedsRebuild);
            }
        }
    }
    // 4) 타입 · NULL · 기본값.
    alter_columns(d, t, &tq, changes, &mut o);
    // 5) 컬럼 삭제.
    for c in changes {
        if let Change::DropColumn { name, had_default } = c {
            if d == Dialect::Mssql && *had_default {
                o.push(mssql_drop_default(&t.schema, &t.name, name), Risk::Danger);
            }
            o.push(
                format!("ALTER TABLE {tq} DROP COLUMN {}", ident(d, name)),
                Risk::Danger,
            );
        }
    }
    // 6) 제약 이름 · 추가(외래 키 마지막).
    for c in changes {
        if let Change::RenameKey { key, from } = c {
            match d {
                Dialect::Oracle | Dialect::Postgres => o.push(
                    format!(
                        "ALTER TABLE {tq} RENAME CONSTRAINT {} TO {}",
                        ident(d, from),
                        ident(d, &key.name)
                    ),
                    Risk::Safe,
                ),
                Dialect::Mssql => o.push(
                    format!(
                        "EXEC sp_rename {}, {}, N'OBJECT'",
                        nlit(&format!(
                            "{}.{}",
                            brack(if t.schema.is_empty() {
                                "dbo"
                            } else {
                                &t.schema
                            }),
                            brack(from)
                        )),
                        nlit(&key.name)
                    ),
                    Risk::Safe,
                ),
                Dialect::Mysql => {
                    let mut old = key.clone();
                    old.name.clone_from(from);
                    drop_key(d, &tq, &old, &mut o);
                    add_key(d, &tq, key, &mut o);
                }
                Dialect::Sqlite => o.block(&key.name, Reason::NeedsRebuild),
            }
        }
    }
    for fk_pass in [false, true] {
        for c in changes {
            if let Change::AddKey(k) = c {
                if (k.kind == KeyKind::Foreign) == fk_pass {
                    add_key(d, &tq, k, &mut o);
                }
            }
        }
    }
    // 7) 인덱스.
    for c in changes {
        match c {
            Change::RenameIndex { index, from } => match d {
                Dialect::Oracle | Dialect::Postgres => o.push(
                    format!(
                        "ALTER INDEX {} RENAME TO {}",
                        qualified(d, &t.schema, from),
                        ident(d, &index.name)
                    ),
                    Risk::Safe,
                ),
                Dialect::Mssql => o.push(
                    format!(
                        "EXEC sp_rename {}, {}, N'INDEX'",
                        nlit(&format!(
                            "{}.{}.{}",
                            brack(if t.schema.is_empty() {
                                "dbo"
                            } else {
                                &t.schema
                            }),
                            brack(&t.name),
                            brack(from)
                        )),
                        nlit(&index.name)
                    ),
                    Risk::Safe,
                ),
                Dialect::Mysql => o.push(
                    format!(
                        "ALTER TABLE {tq} RENAME INDEX {} TO {}",
                        ident(d, from),
                        ident(d, &index.name)
                    ),
                    Risk::Safe,
                ),
                Dialect::Sqlite => {
                    o.push(index_drop(d, t, &tq, from), Risk::Safe);
                    o.push(index_create(d, t, &tq, index), Risk::Safe);
                }
            },
            Change::AddIndex(i) => {
                o.push(
                    index_create(d, t, &tq, i),
                    if i.unique { Risk::Warn } else { Risk::Safe },
                );
                // 새로(또는 다시) 만든 인덱스의 코멘트 — MySQL 계열은 위 문장에 이미 들어 있다.
                if !i.comment.is_empty() && d != Dialect::Mysql {
                    index_comment(d, t, &tq, i, "", &mut o);
                }
            }
            _ => {}
        }
    }
    // 8) 코멘트(MySQL 컬럼 코멘트는 4)의 MODIFY에 들어갔다).
    for c in changes {
        match c {
            Change::ColumnComment { col, from } => comment_col(d, t, &tq, col, from, &mut o),
            Change::IndexComment { index, from } => index_comment(d, t, &tq, index, from, &mut o),
            Change::AddColumn { col, .. } if !col.comment.is_empty() => {
                comment_col(d, t, &tq, col, "", &mut o)
            }
            Change::TableComment { to, from } => match d {
                Dialect::Oracle => {
                    o.push(format!("COMMENT ON TABLE {tq} IS {}", lit(to)), Risk::Safe)
                }
                Dialect::Postgres => o.push(
                    format!(
                        "COMMENT ON TABLE {tq} IS {}",
                        if to.is_empty() {
                            "NULL".to_string()
                        } else {
                            lit(to)
                        }
                    ),
                    Risk::Safe,
                ),
                Dialect::Mssql => {
                    if let Some(s) = mssql_comment(&t.schema, &t.name, None, from, to) {
                        o.push(s, Risk::Safe);
                    }
                }
                Dialect::Mysql => o.push(
                    format!("ALTER TABLE {tq} COMMENT = {}", lit(to)),
                    Risk::Safe,
                ),
                Dialect::Sqlite => o.block(&t.name, Reason::NotSupported),
            },
            _ => {}
        }
    }
    // 8-0) 파티션(132 §7) — 이름 변경 → 추가 → 삭제(삭제가 맨 뒤 = 앞 문장이 실패하면 데이터는 그대로 남는다).
    partitions(d, t, &tq, changes, &mut o);
    // 8-1) 저장 옵션(132 §4) — 바뀐 옵션 하나에 문장 하나. 다시 쓰는 옵션은 다른 변경이 끝난 뒤에 온다.
    table_options(d, t, &tq, changes, &mut o);
    // 9) 테이블 이름(맨 끝 — 앞의 문장은 모두 옛 이름을 쓴다).
    for c in changes {
        if let Change::RenameTable { to } = c {
            let sql = match d {
                Dialect::Mssql => format!(
                    "EXEC sp_rename {}, {}",
                    nlit(&format!(
                        "{}.{}",
                        brack(if t.schema.is_empty() {
                            "dbo"
                        } else {
                            &t.schema
                        }),
                        brack(&t.name)
                    )),
                    nlit(to)
                ),
                Dialect::Mysql => format!("RENAME TABLE {tq} TO {}", qualified(d, &t.schema, to)),
                _ => format!("ALTER TABLE {tq} RENAME TO {}", ident(d, to)),
            };
            o.push(sql, Risk::Safe);
        }
    }
    o.plan
}

fn comment_col(d: Dialect, t: &Table, tq: &str, col: &Column, from: &str, o: &mut Out) {
    match d {
        Dialect::Oracle => o.push(
            format!(
                "COMMENT ON COLUMN {tq}.{} IS {}",
                ident(d, &col.name),
                lit(&col.comment)
            ),
            Risk::Safe,
        ),
        Dialect::Postgres => o.push(
            format!(
                "COMMENT ON COLUMN {tq}.{} IS {}",
                ident(d, &col.name),
                if col.comment.is_empty() {
                    "NULL".to_string()
                } else {
                    lit(&col.comment)
                }
            ),
            Risk::Safe,
        ),
        Dialect::Mssql => {
            if let Some(s) = mssql_comment(
                &t.schema,
                &t.name,
                Some(("COLUMN", &col.name)),
                from,
                &col.comment,
            ) {
                o.push(s, Risk::Safe);
            }
        }
        Dialect::Mysql => {} // MODIFY/ADD에 포함
        Dialect::Sqlite => o.block(&col.name, Reason::NotSupported),
    }
}

/// 4단계: 타입 · NULL · 기본값(+ MySQL은 코멘트·순서까지 한 `MODIFY`) · 다른 방언의 순서 변경 = 막힘.
fn alter_columns(d: Dialect, t: &Table, tq: &str, changes: &[Change], o: &mut Out) {
    // 컬럼별로 모은다(등장 순서 유지).
    struct Acc<'a> {
        col: &'a Column,
        ty: Option<&'a str>,
        null: bool,
        default: Option<&'a str>,
        comment: bool,
        mv: Option<&'a Option<String>>,
    }
    let mut accs: Vec<Acc> = Vec::new();
    fn slot<'a, 'b>(accs: &'b mut Vec<Acc<'a>>, col: &'a Column) -> &'b mut Acc<'a> {
        let i = match accs.iter().position(|a| a.col.name == col.name) {
            Some(i) => i,
            None => {
                accs.push(Acc {
                    col,
                    ty: None,
                    null: false,
                    default: None,
                    comment: false,
                    mv: None,
                });
                accs.len() - 1
            }
        };
        &mut accs[i]
    }
    for c in changes {
        match c {
            Change::AlterType { col, from, .. } => slot(&mut accs, col).ty = Some(from),
            Change::AlterNull { col, .. } => slot(&mut accs, col).null = true,
            Change::AlterDefault { col, from, .. } => slot(&mut accs, col).default = Some(from),
            Change::ColumnComment { col, .. } if d == Dialect::Mysql => {
                slot(&mut accs, col).comment = true
            }
            Change::MoveColumn { col, after } => slot(&mut accs, col).mv = Some(after),
            _ => {}
        }
    }
    for a in &accs {
        let c = a.col;
        let name = ident(d, &c.name);
        let ty_risk = a.ty.map(|from| crate::type_change_risk(from, &c.data_type));
        let null_risk = (a.null && !c.nullable).then_some(Risk::Warn);
        if a.mv.is_some() && d != Dialect::Mysql {
            o.block(&c.name, Reason::NeedsRebuild);
        }
        match d {
            Dialect::Sqlite => {
                if a.ty.is_some() || a.null || a.default.is_some() {
                    o.block(&c.name, Reason::NeedsRebuild);
                }
            }
            Dialect::Mysql => {
                let pos = match a.mv {
                    None => String::new(),
                    Some(Some(x)) => format!(" AFTER {}", ident(d, x)),
                    Some(None) => " FIRST".to_string(),
                };
                let risk = ty_risk
                    .into_iter()
                    .chain(null_risk)
                    .max()
                    .unwrap_or(Risk::Safe);
                o.push(
                    format!(
                        "ALTER TABLE {tq} MODIFY COLUMN {}{pos}",
                        col_def(d, c, &t.name)
                    ),
                    risk,
                );
            }
            Dialect::Mssql => {
                if a.ty.is_some() || a.null {
                    let risk = ty_risk
                        .into_iter()
                        .chain(null_risk)
                        .max()
                        .unwrap_or(Risk::Safe);
                    o.push(
                        format!(
                            "ALTER TABLE {tq} ALTER COLUMN {name} {} {}",
                            c.data_type.trim(),
                            if c.nullable { "NULL" } else { "NOT NULL" }
                        ),
                        risk,
                    );
                }
                if let Some(from) = a.default {
                    if !from.trim().is_empty() {
                        o.push(mssql_drop_default(&t.schema, &t.name, &c.name), Risk::Safe);
                    }
                    if !c.default.trim().is_empty() {
                        o.push(
                            format!(
                                "ALTER TABLE {tq} ADD CONSTRAINT {} DEFAULT {} FOR {name}",
                                ident(d, &df_name(&t.name, &c.name)),
                                c.default.trim()
                            ),
                            Risk::Safe,
                        );
                    }
                }
            }
            Dialect::Oracle => {
                if a.ty.is_some() {
                    o.push(
                        format!("ALTER TABLE {tq} MODIFY ({name} {})", c.data_type.trim()),
                        ty_risk.unwrap_or(Risk::Warn),
                    );
                }
                if a.default.is_some() {
                    let v = if c.default.trim().is_empty() {
                        "NULL"
                    } else {
                        c.default.trim()
                    };
                    o.push(
                        format!("ALTER TABLE {tq} MODIFY ({name} DEFAULT {v})"),
                        Risk::Safe,
                    );
                }
                if a.null {
                    o.push(
                        format!(
                            "ALTER TABLE {tq} MODIFY ({name} {})",
                            if c.nullable { "NULL" } else { "NOT NULL" }
                        ),
                        null_risk.unwrap_or(Risk::Safe),
                    );
                }
            }
            Dialect::Postgres => {
                if a.ty.is_some() {
                    o.push(
                        format!(
                            "ALTER TABLE {tq} ALTER COLUMN {name} TYPE {}",
                            c.data_type.trim()
                        ),
                        ty_risk.unwrap_or(Risk::Warn),
                    );
                }
                if a.default.is_some() {
                    let sql = if c.default.trim().is_empty() {
                        format!("ALTER TABLE {tq} ALTER COLUMN {name} DROP DEFAULT")
                    } else {
                        format!(
                            "ALTER TABLE {tq} ALTER COLUMN {name} SET DEFAULT {}",
                            c.default.trim()
                        )
                    };
                    o.push(sql, Risk::Safe);
                }
                if a.null {
                    o.push(
                        format!(
                            "ALTER TABLE {tq} ALTER COLUMN {name} {} NOT NULL",
                            if c.nullable { "DROP" } else { "SET" }
                        ),
                        null_risk.unwrap_or(Risk::Safe),
                    );
                }
            }
        }
    }
}

/// 파티션 변경 → 문장(132 §7 · D-586 c · d). 읽기만 하는 방언(SQL Server) · 파티션이 없는 방언은 전부 막는다.
fn partitions(d: Dialect, t: &Table, tq: &str, changes: &[Change], o: &mut Out) {
    use crate::PartCaps;
    let caps = crate::caps(d).partition;
    let blocked = |c: &Change| match c {
        Change::AddPartition(p) => Some(p.name.clone()),
        Change::DropPartition { name } => Some(name.clone()),
        Change::RenamePartition { from, .. } => Some(from.clone()),
        _ => None,
    };
    let PartCaps::Edit { rename } = caps else {
        for c in changes {
            if let Some(name) = blocked(c) {
                o.block(&name, Reason::NotSupported);
            }
        }
        return;
    };
    for c in changes {
        if let Change::RenamePartition { from, to } = c {
            match (d, rename) {
                (Dialect::Oracle, true) => o.push(
                    format!(
                        "ALTER TABLE {tq} RENAME PARTITION {} TO {}",
                        ident(d, from),
                        ident(d, to)
                    ),
                    Risk::Safe,
                ),
                (Dialect::Postgres, true) => o.push(
                    format!(
                        "ALTER TABLE {} RENAME TO {}",
                        qualified(d, &t.schema, from),
                        ident(d, to)
                    ),
                    Risk::Safe,
                ),
                _ => o.block(from, Reason::NotSupported),
            }
        }
    }
    for c in changes {
        if let Change::AddPartition(p) = c {
            if p.name.trim().is_empty() {
                continue;
            }
            let bound = p.bound.trim();
            let sep = if bound.is_empty() { "" } else { " " };
            let sql = match d {
                Dialect::Postgres => format!(
                    "CREATE TABLE {} PARTITION OF {tq}{sep}{bound}",
                    qualified(d, &t.schema, &p.name)
                ),
                Dialect::Mysql => format!(
                    "ALTER TABLE {tq} ADD PARTITION (PARTITION {}{sep}{bound})",
                    ident(d, &p.name)
                ),
                _ => format!(
                    "ALTER TABLE {tq} ADD PARTITION {}{sep}{bound}",
                    ident(d, &p.name)
                ),
            };
            o.push(sql, Risk::Safe);
        }
    }
    for c in changes {
        if let Change::DropPartition { name } = c {
            let sql = match d {
                Dialect::Postgres => format!("DROP TABLE {}", qualified(d, &t.schema, name)),
                // 전역 인덱스를 쓸 수 있는 채로 둔다(없으면 삭제 뒤 UNUSABLE이 된다).
                Dialect::Oracle => format!(
                    "ALTER TABLE {tq} DROP PARTITION {} UPDATE INDEXES",
                    ident(d, name)
                ),
                _ => format!("ALTER TABLE {tq} DROP PARTITION {}", ident(d, name)),
            };
            o.push(sql, Risk::Danger);
        }
    }
}

/// 새 테이블의 파티션 절과 뒤따르는 문장(132 §7): Oracle · MySQL = `PARTITION BY 방식 (파티션들)`을 한 문장 안에 ·
/// PostgreSQL = 부모의 `PARTITION BY` + 파티션마다 `CREATE TABLE … PARTITION OF`. 방식이 비어 있으면 아무것도 없다.
fn create_partitions(d: Dialect, t: &Table, tq: &str) -> (String, Vec<String>) {
    use crate::{OptKey, PartCaps};
    let by = t.option(OptKey::PartitionBy).trim();
    if by.is_empty() || !matches!(crate::caps(d).partition, PartCaps::Edit { .. }) {
        return (String::new(), Vec::new());
    }
    let parts: Vec<&crate::Partition> = t
        .partitions
        .iter()
        .filter(|p| !p.name.trim().is_empty())
        .collect();
    let one = |p: &crate::Partition| {
        let bound = p.bound.trim();
        let sep = if bound.is_empty() { "" } else { " " };
        format!("PARTITION {}{sep}{bound}", ident(d, &p.name))
    };
    match d {
        Dialect::Postgres => (
            format!(" PARTITION BY {by}"),
            parts
                .iter()
                .map(|p| {
                    let bound = p.bound.trim();
                    let sep = if bound.is_empty() { "" } else { " " };
                    format!(
                        "CREATE TABLE {} PARTITION OF {tq}{sep}{bound}",
                        qualified(d, &t.schema, &p.name)
                    )
                })
                .collect(),
        ),
        _ if parts.is_empty() => (format!(" PARTITION BY {by}"), Vec::new()),
        _ => (
            format!(
                " PARTITION BY {by} (\n    {}\n)",
                parts
                    .iter()
                    .map(|p| one(p))
                    .collect::<Vec<_>>()
                    .join(",\n    ")
            ),
            Vec::new(),
        ),
    }
}

/// 옵션 값으로 받아도 되는 낱말(엔진 · 문자셋 · 정렬 이름) — 영숫자 · `_` · `$`뿐. 그 밖은 문장에 넣지 않는다.
fn word(v: &str) -> Option<&str> {
    let v = v.trim();
    (!v.is_empty()
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$'))
    .then_some(v)
}

/// 양의 정수 글.
fn digits(v: &str) -> Option<&str> {
    let v = v.trim();
    (!v.is_empty() && v.len() <= 19 && v.chars().all(|c| c.is_ascii_digit())).then_some(v)
}

fn truthy(v: &str) -> bool {
    v.trim().eq_ignore_ascii_case("true")
}

/// 고르기 목록 안의 값(대소문자 무시 → 목록의 표기로).
fn choice(spec: &crate::OptSpec, v: &str) -> Option<&'static str> {
    match spec.input {
        crate::OptInput::Choice(list) => list
            .iter()
            .copied()
            .find(|c| c.eq_ignore_ascii_case(v.trim())),
        _ => None,
    }
}

/// 기존 테이블의 저장 옵션 변경 → 문장. 새 테이블에서만 정할 수 있는 옵션 · 읽기 전용 옵션은 막고(재생성 필요),
/// 받을 수 없는 값은 막는다(지원 안 함). MySQL의 기본 문자셋 · 정렬은 한 문장으로 묶는다.
fn table_options(d: Dialect, t: &Table, tq: &str, changes: &[Change], o: &mut Out) {
    use crate::{OptChange, OptKey};
    let caps = crate::caps(d);
    let mut charset: Option<&str> = None;
    let mut collation: Option<&str> = None;
    for c in changes {
        let Change::TableOption { key, to, .. } = c else {
            continue;
        };
        let what = format!("{} · {}", t.name, key.id());
        let Some(spec) = caps.option(*key) else {
            o.block(&what, Reason::NotSupported);
            continue;
        };
        if matches!(spec.change, OptChange::CreateOnly | OptChange::ReadOnly) {
            o.block(&what, Reason::NeedsRebuild);
            continue;
        }
        let risk = if spec.change == OptChange::Rewrites {
            Risk::Warn
        } else {
            Risk::Safe
        };
        let sql = match (d, key) {
            // 인덱스를 쓸 수 있는 채로 옮긴다(12.2↑ · 그 아래 판은 이 문장을 거절한다 = 아무것도 바뀌지 않는다).
            (Dialect::Oracle, OptKey::Tablespace) if !to.trim().is_empty() => Some(format!(
                "ALTER TABLE {tq} MOVE TABLESPACE {} UPDATE INDEXES",
                ident(d, to.trim())
            )),
            (Dialect::Oracle, OptKey::Compression) => Some(format!(
                "ALTER TABLE {tq} {}",
                if truthy(to) { "COMPRESS" } else { "NOCOMPRESS" }
            )),
            (Dialect::Oracle, OptKey::Logging) => Some(format!(
                "ALTER TABLE {tq} {}",
                if truthy(to) { "LOGGING" } else { "NOLOGGING" }
            )),
            (Dialect::Postgres, OptKey::Tablespace) if !to.trim().is_empty() => Some(format!(
                "ALTER TABLE {tq} SET TABLESPACE {}",
                ident(d, to.trim())
            )),
            (Dialect::Postgres, OptKey::FillFactor) => {
                if to.trim().is_empty() {
                    Some(format!("ALTER TABLE {tq} RESET (fillfactor)"))
                } else {
                    digits(to).map(|n| format!("ALTER TABLE {tq} SET (fillfactor = {n})"))
                }
            }
            (Dialect::Postgres, OptKey::Logging) => Some(format!(
                "ALTER TABLE {tq} SET {}",
                if truthy(to) { "LOGGED" } else { "UNLOGGED" }
            )),
            (Dialect::Mssql, OptKey::Compression) => choice(spec, to)
                .map(|v| format!("ALTER TABLE {tq} REBUILD WITH (DATA_COMPRESSION = {v})")),
            (Dialect::Mysql, OptKey::Engine) => {
                word(to).map(|v| format!("ALTER TABLE {tq} ENGINE = {v}"))
            }
            (Dialect::Mysql, OptKey::RowFormat) => {
                choice(spec, to).map(|v| format!("ALTER TABLE {tq} ROW_FORMAT = {v}"))
            }
            (Dialect::Mysql, OptKey::AutoIncrement) => {
                digits(to).map(|n| format!("ALTER TABLE {tq} AUTO_INCREMENT = {n}"))
            }
            (Dialect::Mysql, OptKey::DefaultCharset) => match word(to) {
                Some(v) => {
                    charset = Some(v);
                    continue;
                }
                None => None,
            },
            (Dialect::Mysql, OptKey::DefaultCollation) => match word(to) {
                Some(v) => {
                    collation = Some(v);
                    continue;
                }
                None => None,
            },
            _ => None,
        };
        match sql {
            Some(s) => o.push(s, risk),
            None => o.block(&what, Reason::NotSupported),
        }
    }
    // 기본 문자셋 · 정렬 — 앞으로 더하는 컬럼의 기본값만 바꾼다(`CONVERT TO` 아님 · D-586 f).
    let tail = match (charset, collation) {
        (Some(cs), Some(co)) => Some(format!("DEFAULT CHARACTER SET {cs} COLLATE {co}")),
        (Some(cs), None) => Some(format!("DEFAULT CHARACTER SET {cs}")),
        (None, Some(co)) => Some(format!("DEFAULT COLLATE {co}")),
        (None, None) => None,
    };
    if let Some(tail) = tail {
        o.push(format!("ALTER TABLE {tq} {tail}"), Risk::Safe);
    }
}

/// 새 테이블의 옵션 절: (`CREATE` 뒤 낱말 · 닫는 괄호 뒤 꼬리). 받을 수 없는 값은 싣지 않는다.
fn create_options(d: Dialect, t: &Table) -> (&'static str, String) {
    use crate::OptKey as K;
    let caps = crate::caps(d);
    let has = |k: K| caps.option(k).is_some();
    let val = |k: K| t.option(k).trim();
    let mut head = "";
    let mut tail = String::new();
    match d {
        Dialect::Oracle => {
            if !val(K::Tablespace).is_empty() {
                tail.push_str(&format!(" TABLESPACE {}", ident(d, val(K::Tablespace))));
            }
            if truthy(val(K::Compression)) {
                tail.push_str(" COMPRESS");
            }
            if val(K::Logging).eq_ignore_ascii_case("false") {
                tail.push_str(" NOLOGGING");
            }
        }
        Dialect::Postgres => {
            if val(K::Logging).eq_ignore_ascii_case("false") {
                head = "UNLOGGED ";
            }
            if let Some(am) = word(val(K::AccessMethod)) {
                tail.push_str(&format!(" USING {am}"));
            }
            if let Some(n) = digits(val(K::FillFactor)) {
                tail.push_str(&format!(" WITH (fillfactor = {n})"));
            }
            if !val(K::Tablespace).is_empty() {
                tail.push_str(&format!(" TABLESPACE {}", ident(d, val(K::Tablespace))));
            }
        }
        Dialect::Mssql => {
            if !val(K::Filegroup).is_empty() {
                tail.push_str(&format!(" ON {}", brack(val(K::Filegroup))));
            }
            let comp = caps
                .option(K::Compression)
                .and_then(|s| choice(s, val(K::Compression)));
            if let Some(v) = comp.filter(|v| *v != "NONE") {
                tail.push_str(&format!(" WITH (DATA_COMPRESSION = {v})"));
            }
        }
        Dialect::Mysql => {
            if let Some(v) = word(val(K::Engine)) {
                tail.push_str(&format!(" ENGINE = {v}"));
            }
            let rf = caps
                .option(K::RowFormat)
                .and_then(|s| choice(s, val(K::RowFormat)));
            if let Some(v) = rf.filter(|v| *v != "DEFAULT") {
                tail.push_str(&format!(" ROW_FORMAT = {v}"));
            }
            if let Some(v) = word(val(K::DefaultCharset)) {
                tail.push_str(&format!(" DEFAULT CHARACTER SET {v}"));
            }
            if let Some(v) = word(val(K::DefaultCollation)) {
                tail.push_str(&format!(" COLLATE {v}"));
            }
            if let Some(n) = digits(val(K::AutoIncrement)) {
                tail.push_str(&format!(" AUTO_INCREMENT = {n}"));
            }
        }
        Dialect::Sqlite => {
            let mut parts = Vec::new();
            if has(K::WithoutRowid) && truthy(val(K::WithoutRowid)) {
                parts.push("WITHOUT ROWID");
            }
            if has(K::Strict) && truthy(val(K::Strict)) {
                parts.push("STRICT");
            }
            if !parts.is_empty() {
                tail.push_str(&format!(" {}", parts.join(", ")));
            }
        }
    }
    (head, tail)
}

/// 새 테이블: `CREATE TABLE` 한 문장 + 인덱스 + 코멘트.
#[must_use]
pub fn create_table(d: Dialect, t: &Table) -> Vec<Stmt> {
    let tq = qualified(d, &t.schema, &t.name);
    let mut lines: Vec<String> = t
        .columns
        .iter()
        .map(|c| format!("    {}", col_def(d, c, &t.name)))
        .collect();
    // 외래 키는 뒤에.
    for fk_pass in [false, true] {
        for k in t
            .keys
            .iter()
            .filter(|k| (k.kind == KeyKind::Foreign) == fk_pass)
        {
            lines.push(format!("    {}", key_clause(d, k)));
        }
    }
    let (head, tail) = create_options(d, t);
    let (part_tail, part_stmts) = create_partitions(d, t, &tq);
    // 파티션 절의 자리: PostgreSQL = 닫는 괄호 바로 뒤(저장 옵션 앞) · Oracle · MySQL = 테이블 옵션 뒤.
    let mut sql = if d == Dialect::Postgres {
        format!(
            "CREATE {head}TABLE {tq} (\n{}\n){part_tail}{tail}",
            lines.join(",\n")
        )
    } else {
        format!("CREATE {head}TABLE {tq} (\n{}\n){tail}", lines.join(",\n"))
    };
    if d == Dialect::Mysql && !t.comment.is_empty() {
        sql.push_str(&format!(" COMMENT = {}", lit(&t.comment)));
    }
    // Oracle · MySQL의 파티션 절은 그 방언의 테이블 옵션(코멘트 포함) 뒤 = 문장의 맨 끝.
    if d != Dialect::Postgres {
        sql.push_str(&part_tail);
    }
    let mut o = Out {
        plan: Plan::default(),
    };
    o.push(sql, Risk::Safe);
    for st in part_stmts {
        o.push(st, Risk::Safe);
    }
    for i in &t.indexes {
        o.push(index_create(d, t, &tq, i), Risk::Safe);
        // 인덱스 코멘트(MySQL 계열은 위 문장 안 · Oracle · SQLite에는 없다 = 싣지 않는다).
        if !i.comment.is_empty() && matches!(d, Dialect::Postgres | Dialect::Mssql) {
            index_comment(d, t, &tq, i, "", &mut o);
        }
    }
    if !t.comment.is_empty() {
        match d {
            Dialect::Oracle | Dialect::Postgres => o.push(
                format!("COMMENT ON TABLE {tq} IS {}", lit(&t.comment)),
                Risk::Safe,
            ),
            Dialect::Mssql => {
                if let Some(s) = mssql_comment(&t.schema, &t.name, None, "", &t.comment) {
                    o.push(s, Risk::Safe);
                }
            }
            Dialect::Mysql | Dialect::Sqlite => {}
        }
    }
    for c in t.columns.iter().filter(|c| !c.comment.is_empty()) {
        if matches!(d, Dialect::Oracle | Dialect::Postgres | Dialect::Mssql) {
            comment_col(d, t, &tq, c, "", &mut o);
        }
    }
    o.plan.stmts
}

/// 문장 목록 → 스크립트 글(SQL Server = `GO` 배치 · 그 밖 = `;`).
#[must_use]
pub fn script(d: Dialect, stmts: &[Stmt]) -> String {
    let mut s = String::new();
    for st in stmts {
        s.push_str(&st.sql);
        s.push_str(if d == Dialect::Mssql { "\nGO\n" } else { ";\n" });
    }
    s
}

/// 타입 완성 목록(자주 쓰는 순).
#[must_use]
pub fn type_names(d: Dialect) -> &'static [&'static str] {
    match d {
        Dialect::Oracle => &[
            "VARCHAR2(100)",
            "NUMBER",
            "NUMBER(10)",
            "NUMBER(18,2)",
            "DATE",
            "TIMESTAMP",
            "CHAR(1)",
            "NVARCHAR2(100)",
            "CLOB",
            "BLOB",
            "INTEGER",
            "FLOAT",
            "TIMESTAMP WITH TIME ZONE",
            "RAW(16)",
        ],
        Dialect::Postgres => &[
            "varchar(100)",
            "text",
            "integer",
            "bigint",
            "numeric(18,2)",
            "boolean",
            "date",
            "timestamp",
            "timestamptz",
            "smallint",
            "real",
            "double precision",
            "uuid",
            "jsonb",
            "bytea",
            "char(1)",
            "serial",
            "bigserial",
        ],
        Dialect::Mssql => &[
            "nvarchar(100)",
            "varchar(100)",
            "int",
            "bigint",
            "decimal(18,2)",
            "bit",
            "date",
            "datetime2",
            "datetime",
            "smallint",
            "tinyint",
            "float",
            "uniqueidentifier",
            "nvarchar(max)",
            "varbinary(max)",
            "char(1)",
            "money",
        ],
        Dialect::Mysql => &[
            "varchar(100)",
            "int",
            "bigint",
            "decimal(18,2)",
            "tinyint(1)",
            "date",
            "datetime",
            "timestamp",
            "text",
            "char(1)",
            "double",
            "json",
            "blob",
            "longtext",
            "smallint",
        ],
        Dialect::Sqlite => &["TEXT", "INTEGER", "REAL", "NUMERIC", "BLOB"],
    }
}

// ── 시퀀스(132 §5) — 그릇은 [`Table`](이름 · 코멘트 · 옵션 목록만 쓴다).

/// 부호 있는 정수 글(시퀀스의 증가값 · 경계 · 다시 잡을 값).
fn signed(v: &str) -> Option<&str> {
    let v = v.trim();
    let body = v.strip_prefix('-').unwrap_or(v);
    (!body.is_empty() && body.len() <= 38 && body.chars().all(|c| c.is_ascii_digit())).then_some(v)
}

/// 시퀀스 속성 하나의 절(`INCREMENT BY 5`). `None` = 받을 수 없는 값.
fn seq_clause(d: Dialect, key: crate::OptKey, to: &str, creating: bool) -> Option<String> {
    use crate::OptKey as K;
    // 띄어 쓰는 부정형(PostgreSQL · SQL Server) 대 붙여 쓰는 부정형(Oracle).
    let no = |word: &str| match d {
        Dialect::Oracle => format!("NO{word}"),
        _ => format!("NO {word}"),
    };
    let v = to.trim();
    match key {
        K::SeqIncrement => signed(v).map(|n| format!("INCREMENT BY {n}")),
        K::SeqMin if v.is_empty() => Some(no("MINVALUE")),
        K::SeqMin => signed(v).map(|n| format!("MINVALUE {n}")),
        K::SeqMax if v.is_empty() => Some(no("MAXVALUE")),
        K::SeqMax => signed(v).map(|n| format!("MAXVALUE {n}")),
        K::SeqCache => match (d, digits(v)) {
            // 0 = 캐시 없음. Oracle은 1도 캐시 없음과 같다(CACHE의 최소 = 2) · PostgreSQL의 최소는 1(= 캐시 없음).
            (Dialect::Oracle, Some("0" | "1")) => Some("NOCACHE".to_string()),
            (Dialect::Postgres, Some("0")) => Some("CACHE 1".to_string()),
            (Dialect::Mssql, Some("0")) => Some("NO CACHE".to_string()),
            (_, Some(n)) => Some(format!("CACHE {n}")),
            (Dialect::Mssql, None) if v.is_empty() => Some("CACHE".to_string()),
            _ => None,
        },
        K::SeqCycle => Some(if truthy(v) {
            "CYCLE".to_string()
        } else {
            no("CYCLE")
        }),
        K::SeqOrder if d == Dialect::Oracle => Some(if truthy(v) {
            "ORDER".to_string()
        } else {
            "NOORDER".to_string()
        }),
        K::SeqType => {
            let ok = !v.is_empty()
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '(' | ')' | ','));
            ok.then(|| format!("AS {v}"))
        }
        K::SeqRestart => signed(v).map(|n| match (creating, d) {
            (true, _) => format!("START WITH {n}"),
            (false, Dialect::Oracle) => format!("RESTART START WITH {n}"),
            (false, _) => format!("RESTART WITH {n}"),
        }),
        _ => None,
    }
}

/// 기존 시퀀스의 변경 → 문장. 속성 변경은 **한 문장에 묶는다**(경계와 증가값이 서로 기대므로 따로 보내면 중간 상태에서
/// 거절될 수 있다) · 코멘트 · 이름 변경은 따로(이름이 맨 끝). 위험 = 다음 값을 다시 잡거나 최댓값을 마지막 값 아래로
/// 내리면 경고(중복 키 가능).
#[must_use]
pub fn sequence_plan(d: Dialect, orig: &Table, edit: &Table) -> Plan {
    use crate::{OptChange, OptKey as K};
    let sq = qualified(d, &orig.schema, &orig.name);
    let specs = crate::caps(d).sequences;
    let mut o = Out {
        plan: Plan::default(),
    };
    let mut clauses: Vec<String> = Vec::new();
    let mut risk = Risk::Safe;
    let last: Option<i128> = orig.option(K::SeqLast).trim().parse().ok();
    for e in &edit.options {
        let from = orig.option(e.key);
        if from.trim().eq_ignore_ascii_case(e.value.trim()) {
            continue;
        }
        let what = format!("{} · {}", orig.name, e.key.id());
        let Some(spec) = specs.iter().find(|s| s.key == e.key) else {
            o.block(&what, Reason::NotSupported);
            continue;
        };
        match spec.change {
            OptChange::ReadOnly => continue,
            OptChange::CreateOnly => {
                o.block(&what, Reason::NeedsRebuild);
                continue;
            }
            OptChange::Cheap | OptChange::Rewrites => {}
        }
        // 다시 잡을 값을 비운 것은 "건드리지 않음"이다(서버에서 읽는 값이 없다).
        if e.key == K::SeqRestart && e.value.trim().is_empty() {
            continue;
        }
        match seq_clause(d, e.key, &e.value, false) {
            Some(c) => {
                let lowers_max = e.key == K::SeqMax
                    && matches!((e.value.trim().parse::<i128>(), last), (Ok(m), Some(l)) if m < l);
                if e.key == K::SeqRestart || lowers_max {
                    risk = Risk::Warn;
                }
                clauses.push(c);
            }
            None => o.block(&what, Reason::NotSupported),
        }
    }
    if !clauses.is_empty() {
        o.push(format!("ALTER SEQUENCE {sq} {}", clauses.join(" ")), risk);
    }
    if orig.comment != edit.comment {
        match d {
            Dialect::Postgres => o.push(
                format!(
                    "COMMENT ON SEQUENCE {sq} IS {}",
                    if edit.comment.is_empty() {
                        "NULL".to_string()
                    } else {
                        lit(&edit.comment)
                    }
                ),
                Risk::Safe,
            ),
            _ => o.block(&orig.name, Reason::NotSupported),
        }
    }
    if orig.name != edit.name && !edit.name.trim().is_empty() {
        let sql = match d {
            // Oracle `RENAME`은 자기 스키마의 객체만 — 스키마를 붙이지 않는다(다른 스키마면 서버가 거절한다).
            Dialect::Oracle => format!(
                "RENAME {} TO {}",
                ident(d, &orig.name),
                ident(d, &edit.name)
            ),
            Dialect::Mssql => format!(
                "EXEC sp_rename {}, {}",
                nlit(&format!(
                    "{}.{}",
                    brack(if orig.schema.is_empty() {
                        "dbo"
                    } else {
                        &orig.schema
                    }),
                    brack(&orig.name)
                )),
                nlit(&edit.name)
            ),
            _ => format!("ALTER SEQUENCE {sq} RENAME TO {}", ident(d, &edit.name)),
        };
        if crate::caps(d).sequences.is_empty() {
            o.block(&orig.name, Reason::NotSupported);
        } else {
            o.push(sql, Risk::Safe);
        }
    }
    o.plan
}

/// 새 시퀀스: `CREATE SEQUENCE` 한 문장(값을 적은 속성만 · 다시 잡을 값 = 시작 값) + 코멘트(PostgreSQL).
#[must_use]
pub fn create_sequence(d: Dialect, t: &Table) -> Vec<Stmt> {
    use crate::{OptChange, OptKey as K};
    let sq = qualified(d, &t.schema, &t.name);
    let mut sql = format!("CREATE SEQUENCE {sq}");
    // 타입 → 시작 값 → 나머지(표 순서).
    let order = |k: K| match k {
        K::SeqType => 0,
        K::SeqRestart => 1,
        _ => 2,
    };
    let mut specs: Vec<&crate::OptSpec> = crate::caps(d).sequences.iter().collect();
    specs.sort_by_key(|s| order(s.key));
    for spec in specs {
        let v = t.option(spec.key).trim();
        if v.is_empty() || spec.change == OptChange::ReadOnly {
            continue;
        }
        // 꺼진 켬/끔 속성은 기본값이다 — 싣지 않는다.
        if spec.input == crate::OptInput::Bool && !truthy(v) {
            continue;
        }
        if let Some(c) = seq_clause(d, spec.key, v, true) {
            sql.push(' ');
            sql.push_str(&c);
        }
    }
    let mut out = vec![Stmt {
        sql,
        risk: Risk::Safe,
    }];
    if d == Dialect::Postgres && !t.comment.is_empty() {
        out.push(Stmt {
            sql: format!("COMMENT ON SEQUENCE {sq} IS {}", lit(&t.comment)),
            risk: Risk::Safe,
        });
    }
    out
}

// ── 뷰(132 §6) — 정의 SQL은 소스 탭이 고친다(D-586 a). 여기는 이름 · 코멘트 · 컬럼 코멘트만.

/// 기존 뷰의 변경 → 문장(그릇 = [`Table`] · 컬럼은 이름으로 잇는다). 컬럼의 이름 · 타입 변경은 문장이 되지 않는다(막음).
/// 순서 = 컬럼 코멘트 → 뷰 코멘트 → 이름(맨 끝 — 앞 문장은 옛 이름을 쓴다).
#[must_use]
pub fn view_plan(d: Dialect, orig: &Table, edit: &Table) -> Plan {
    use crate::ViewRename;
    let caps = crate::caps(d).view;
    let vq = qualified(d, &orig.schema, &orig.name);
    let mut o = Out {
        plan: Plan::default(),
    };
    for c in &edit.columns {
        let from = c
            .origin
            .as_deref()
            .and_then(|n| orig.columns.iter().find(|x| x.name == n));
        let Some(from) = from else {
            // 뷰의 컬럼은 정의가 정한다 — 더하거나 이름을 바꾼 줄은 문장이 되지 않는다.
            o.block(&c.name, Reason::NotSupported);
            continue;
        };
        if from.name != c.name || from.data_type != c.data_type {
            o.block(&from.name, Reason::NotSupported);
            continue;
        }
        if from.comment == c.comment {
            continue;
        }
        if !caps.column_comment {
            o.block(&c.name, Reason::NotSupported);
            continue;
        }
        match d {
            Dialect::Mssql => {
                if let Some(s) = mssql_comment_on(
                    "VIEW",
                    &orig.schema,
                    &orig.name,
                    Some(("COLUMN", &c.name)),
                    &from.comment,
                    &c.comment,
                ) {
                    o.push(s, Risk::Safe);
                }
            }
            _ => o.push(
                format!(
                    "COMMENT ON COLUMN {vq}.{} IS {}",
                    ident(d, &c.name),
                    if c.comment.is_empty() && d == Dialect::Postgres {
                        "NULL".to_string()
                    } else {
                        lit(&c.comment)
                    }
                ),
                Risk::Safe,
            ),
        }
    }
    if orig.comment != edit.comment {
        if !caps.comment {
            o.block(&orig.name, Reason::NotSupported);
        } else {
            match d {
                // Oracle은 뷰 코멘트도 `COMMENT ON TABLE`이다.
                Dialect::Oracle => o.push(
                    format!("COMMENT ON TABLE {vq} IS {}", lit(&edit.comment)),
                    Risk::Safe,
                ),
                Dialect::Postgres => o.push(
                    format!(
                        "COMMENT ON VIEW {vq} IS {}",
                        if edit.comment.is_empty() {
                            "NULL".to_string()
                        } else {
                            lit(&edit.comment)
                        }
                    ),
                    Risk::Safe,
                ),
                Dialect::Mssql => {
                    if let Some(s) = mssql_comment_on(
                        "VIEW",
                        &orig.schema,
                        &orig.name,
                        None,
                        &orig.comment,
                        &edit.comment,
                    ) {
                        o.push(s, Risk::Safe);
                    }
                }
                Dialect::Mysql | Dialect::Sqlite => o.block(&orig.name, Reason::NotSupported),
            }
        }
    }
    if orig.name != edit.name && !edit.name.trim().is_empty() {
        match (caps.rename, d) {
            // 지우고 다시 만드는 길은 한 트랜잭션 묶음 실행이 있어야 한다(132 S-6에서 함께) — 그때까지 막는다.
            (ViewRename::DropCreateInTx, _) => o.block(&orig.name, Reason::NeedsRebuild),
            (_, Dialect::Oracle) => o.push(
                format!(
                    "RENAME {} TO {}",
                    ident(d, &orig.name),
                    ident(d, &edit.name)
                ),
                Risk::Warn,
            ),
            (_, Dialect::Mysql) => o.push(
                format!(
                    "RENAME TABLE {vq} TO {}",
                    qualified(d, &orig.schema, &edit.name)
                ),
                Risk::Warn,
            ),
            // 정의 글 안의 이름은 그대로 남는다 · 이 뷰에 기대는 객체가 깨질 수 있다 = 경고.
            (_, Dialect::Mssql) => o.push(
                format!(
                    "EXEC sp_rename {}, {}",
                    nlit(&format!(
                        "{}.{}",
                        brack(if orig.schema.is_empty() {
                            "dbo"
                        } else {
                            &orig.schema
                        }),
                        brack(&orig.name)
                    )),
                    nlit(&edit.name)
                ),
                Risk::Warn,
            ),
            _ => o.push(
                format!("ALTER VIEW {vq} RENAME TO {}", ident(d, &edit.name)),
                Risk::Warn,
            ),
        }
    }
    o.plan
}
