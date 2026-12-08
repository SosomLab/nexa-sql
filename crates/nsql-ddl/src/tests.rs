use super::*;

#[test]
fn index_column_order_survives_render_and_column_rename() {
    assert_eq!(split_order("A DESC"), ("A", true));
    assert_eq!(split_order("A"), ("A", false));
    assert_eq!(split_order(" DESC"), (" DESC", false));
    assert_eq!(with_order("A", true), "A DESC");
    let col = |n: &str| Column {
        name: n.into(),
        data_type: "int".into(),
        nullable: true,
        ..Column::default()
    };
    let orig = Table {
        schema: "s".into(),
        name: "t".into(),
        columns: vec![col("a"), col("b")],
        ..Table::default()
    };
    // 새 인덱스: 이름만 인용하고 DESC는 밖에.
    let mut edit = orig.editable();
    edit.indexes.push(Index {
        name: "t_ix".into(),
        cols: vec!["a DESC".into(), "b".into()],
        ..Index::default()
    });
    let p = plan(Dialect::Postgres, &orig, &diff(&orig, &edit));
    assert_eq!(p.stmts.len(), 1);
    assert!(
        p.stmts[0].sql.ends_with("(a DESC, b)"),
        "{}",
        p.stmts[0].sql
    );
    // 서버에 있는 내림차순 인덱스: 그 컬럼의 이름만 바꾸면 인덱스는 다시 만들지 않는다(꼬리를 떼고 이름을 옮긴다).
    let mut server = orig;
    server.indexes.push(Index {
        name: "t_ix".into(),
        cols: vec!["a DESC".into()],
        ..Index::default()
    });
    let mut e2 = server.editable();
    e2.columns[0].name = "a2".into();
    e2.indexes[0].cols = vec!["a2 DESC".into()];
    let ch = diff(&server, &e2);
    assert!(
        !ch.iter()
            .any(|c| matches!(c, Change::DropIndex(_) | Change::AddIndex(_))),
        "{ch:?}"
    );
    // 정렬만 바꾸면 다시 만든다.
    let mut e3 = server.editable();
    e3.indexes[0].cols = vec!["a".into()];
    let ch = diff(&server, &e3);
    assert!(ch.iter().any(|c| matches!(c, Change::DropIndex(_))));
}

#[test]
fn index_name_template_expands_like_the_documented_example() {
    let t = INDEX_NAME_TEMPLATE;
    let cols = vec!["FirstName".to_string(), "LastName".to_string()];
    assert_eq!(
        index_name(t, "persons", &cols, false),
        "persons_FirstName_LastName_index"
    );
    assert_eq!(
        index_name(t, "persons", &cols, true),
        "persons_FirstName_LastName_uindex"
    );
    // 컬럼이 아직 없으면 겹친 밑줄을 줄인다 · 모르는 중괄호와 닫히지 않은 중괄호는 그대로.
    assert_eq!(index_name(t, "persons", &[], false), "persons_index");
    assert_eq!(index_name("IX_{table}_{n}", "T", &[], false), "IX_T_{n}");
    assert_eq!(
        index_name("{table}_{unique?UQ:IX}", "T", &cols, true),
        "T_UQ"
    );
    assert_eq!(index_name("{table", "T", &[], false), "{table");
}

fn col(name: &str, ty: &str, nullable: bool) -> Column {
    Column {
        name: name.into(),
        data_type: ty.into(),
        nullable,
        ..Column::default()
    }
}

fn base() -> Table {
    Table {
        schema: "APP".into(),
        name: "ITEM".into(),
        comment: String::new(),
        columns: vec![
            col("ID", "NUMBER(10)", false),
            col("NAME", "VARCHAR2(50)", true),
            col("QTY", "NUMBER", true),
        ],
        keys: vec![Key {
            name: "ITEM_PK".into(),
            kind: KeyKind::Primary,
            cols: vec!["ID".into()],
            ..Key::default()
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
    }
}

fn sqls(d: Dialect, o: &Table, e: &Table) -> Vec<String> {
    plan(d, o, &diff(o, e))
        .stmts
        .into_iter()
        .map(|s| s.sql)
        .collect()
}

#[test]
fn no_change_no_statement() {
    let o = base();
    let e = o.editable();
    assert!(diff(&o, &e).is_empty());
    for d in [
        Dialect::Oracle,
        Dialect::Postgres,
        Dialect::Mssql,
        Dialect::Mysql,
        Dialect::Sqlite,
    ] {
        assert_eq!(plan(d, &o, &diff(&o, &e)), Plan::default());
    }
}

#[test]
fn add_column_per_dialect() {
    let o = base();
    let mut e = o.editable();
    e.columns.push(Column {
        name: "FLAG".into(),
        data_type: "CHAR(1)".into(),
        nullable: true,
        default: "'N'".into(),
        comment: "flag".into(),
        origin: None,
    });
    assert_eq!(
        sqls(Dialect::Oracle, &o, &e),
        [
            "ALTER TABLE APP.ITEM ADD (FLAG CHAR(1) DEFAULT 'N')",
            "COMMENT ON COLUMN APP.ITEM.FLAG IS 'flag'"
        ]
    );
    assert_eq!(
        sqls(Dialect::Mssql, &o, &e),
        [
            "ALTER TABLE APP.ITEM ADD FLAG CHAR(1) CONSTRAINT DF_ITEM_FLAG DEFAULT 'N' NULL",
            "EXEC sys.sp_addextendedproperty @name = N'MS_Description', @value = N'flag', @level0type = N'SCHEMA', @level0name = N'APP', @level1type = N'TABLE', @level1name = N'ITEM', @level2type = N'COLUMN', @level2name = N'FLAG'"
        ]
    );
    assert_eq!(
        sqls(Dialect::Mysql, &o, &e),
        ["ALTER TABLE APP.ITEM ADD COLUMN FLAG CHAR(1) NULL DEFAULT 'N' COMMENT 'flag'"]
    );
    let p = plan(Dialect::Sqlite, &o, &diff(&o, &e));
    assert_eq!(
        p.stmts[0].sql,
        "ALTER TABLE APP.ITEM ADD COLUMN FLAG CHAR(1) DEFAULT 'N'"
    );
    assert_eq!(
        p.blocked,
        [Blocked {
            what: "FLAG".into(),
            reason: Reason::NotSupported
        }]
    );
}

#[test]
fn rename_then_alter_uses_new_name_and_order() {
    let o = base();
    let mut e = o.editable();
    e.columns[1].name = "TITLE".into();
    e.columns[1].data_type = "VARCHAR2(20)".into();
    e.columns[1].nullable = false;
    e.indexes[0].cols = vec!["TITLE".into()]; // 컬럼 이름만 따라 바뀐 인덱스 = 변경 아님
    let ch = diff(&o, &e);
    assert!(!ch
        .iter()
        .any(|c| matches!(c, Change::DropIndex(_) | Change::AddIndex(_))));
    let p = plan(Dialect::Oracle, &o, &ch);
    let s: Vec<&str> = p.stmts.iter().map(|s| s.sql.as_str()).collect();
    assert_eq!(
        s,
        [
            "ALTER TABLE APP.ITEM RENAME COLUMN NAME TO TITLE",
            "ALTER TABLE APP.ITEM MODIFY (TITLE VARCHAR2(20))",
            "ALTER TABLE APP.ITEM MODIFY (TITLE NOT NULL)"
        ]
    );
    assert_eq!(p.stmts[1].risk, Risk::Danger); // 50 → 20 축소
    assert_eq!(p.risk(), Risk::Danger);
    assert_eq!(
        sqls(Dialect::Postgres, &o, &e),
        [
            "ALTER TABLE \"APP\".\"ITEM\" RENAME COLUMN \"NAME\" TO \"TITLE\"",
            "ALTER TABLE \"APP\".\"ITEM\" ALTER COLUMN \"TITLE\" TYPE VARCHAR2(20)",
            "ALTER TABLE \"APP\".\"ITEM\" ALTER COLUMN \"TITLE\" SET NOT NULL"
        ]
    );
    assert_eq!(
        sqls(Dialect::Mssql, &o, &e),
        [
            "EXEC sp_rename N'[APP].[ITEM].[NAME]', N'TITLE', N'COLUMN'",
            "ALTER TABLE APP.ITEM ALTER COLUMN TITLE VARCHAR2(20) NOT NULL"
        ]
    );
    assert_eq!(
        sqls(Dialect::Mysql, &o, &e),
        [
            "ALTER TABLE APP.ITEM RENAME COLUMN NAME TO TITLE",
            "ALTER TABLE APP.ITEM MODIFY COLUMN TITLE VARCHAR2(20) NOT NULL"
        ]
    );
    // 위험 검사는 적용 전 이름으로.
    let rc = risk_checks(Dialect::Oracle, &o, &ch);
    assert_eq!(rc.len(), 1);
    assert_eq!(rc[0].kind, CheckKind::NullRows);
    assert_eq!(
        rc[0].sql,
        "SELECT COUNT(*) FROM APP.ITEM WHERE NAME IS NULL"
    );
}

#[test]
fn drop_column_is_danger_and_checked() {
    let mut o = base();
    o.columns[2].default = "0".into();
    let mut e = o.editable();
    e.columns.remove(2);
    let ch = diff(&o, &e);
    let p = plan(Dialect::Mssql, &o, &ch);
    assert_eq!(p.stmts.len(), 2);
    assert!(p.stmts[0].sql.starts_with("DECLARE @nsql_df sysname"));
    assert!(p.stmts[0].sql.ends_with(
        "DROP CONSTRAINT ' + QUOTENAME(@nsql_df); IF @nsql_sql IS NOT NULL EXEC(@nsql_sql)"
    ));
    assert!(p.stmts[0]
        .sql
        .contains("OBJECT_ID(N'[APP].[ITEM]') AND c.name = N'QTY'"));
    assert_eq!(p.stmts[1].sql, "ALTER TABLE APP.ITEM DROP COLUMN QTY");
    assert_eq!(p.risk(), Risk::Danger);
    assert_eq!(
        sqls(Dialect::Sqlite, &o, &e),
        ["ALTER TABLE APP.ITEM DROP COLUMN QTY"]
    );
    assert_eq!(
        risk_checks(Dialect::Oracle, &o, &ch)[0].sql,
        "SELECT COUNT(*) FROM APP.ITEM WHERE QTY IS NOT NULL"
    );
}

#[test]
fn default_change_per_dialect() {
    let mut o = base();
    o.columns[2].default = "0".into();
    let mut e = o.editable();
    e.columns[2].default = "1".into();
    assert_eq!(
        sqls(Dialect::Oracle, &o, &e),
        ["ALTER TABLE APP.ITEM MODIFY (QTY DEFAULT 1)"]
    );
    let ms = sqls(Dialect::Mssql, &o, &e);
    assert_eq!(ms.len(), 2);
    assert_eq!(
        ms[1],
        "ALTER TABLE APP.ITEM ADD CONSTRAINT DF_ITEM_QTY DEFAULT 1 FOR QTY"
    );
    e.columns[2].default = String::new();
    assert_eq!(
        sqls(Dialect::Oracle, &o, &e),
        ["ALTER TABLE APP.ITEM MODIFY (QTY DEFAULT NULL)"]
    );
    assert_eq!(
        sqls(Dialect::Postgres, &o, &e),
        ["ALTER TABLE \"APP\".\"ITEM\" ALTER COLUMN \"QTY\" DROP DEFAULT"]
    );
    let p = plan(Dialect::Sqlite, &o, &diff(&o, &e));
    assert!(p.stmts.is_empty());
    assert_eq!(
        p.blocked,
        [Blocked {
            what: "QTY".into(),
            reason: Reason::NeedsRebuild
        }]
    );
}

#[test]
fn move_column_only_mysql() {
    let o = base();
    let mut e = o.editable();
    let q = e.columns.remove(2);
    e.columns.insert(0, q); // QTY를 맨 앞으로
    let ch = diff(&o, &e);
    assert_eq!(ch.len(), 1);
    assert!(matches!(&ch[0], Change::MoveColumn { col, after: None } if col.name == "QTY"));
    assert_eq!(
        sqls(Dialect::Mysql, &o, &e),
        ["ALTER TABLE APP.ITEM MODIFY COLUMN QTY NUMBER NULL FIRST"]
    );
    for d in [
        Dialect::Oracle,
        Dialect::Postgres,
        Dialect::Mssql,
        Dialect::Sqlite,
    ] {
        let p = plan(d, &o, &ch);
        assert!(p.stmts.is_empty(), "{d:?}");
        assert_eq!(
            p.blocked,
            [Blocked {
                what: "QTY".into(),
                reason: Reason::NeedsRebuild
            }]
        );
    }
}

#[test]
fn keys_and_indexes() {
    let o = base();
    let mut e = o.editable();
    e.keys.push(Key {
        name: "ITEM_FK1".into(),
        kind: KeyKind::Foreign,
        cols: vec!["QTY".into()],
        ref_table: "APP.UNIT".into(),
        ref_cols: vec!["ID".into()],
        on_delete: "cascade".into(),
        ..Key::default()
    });
    e.keys.push(Key {
        name: "ITEM_UK1".into(),
        kind: KeyKind::Unique,
        cols: vec!["NAME".into()],
        ..Key::default()
    });
    e.indexes[0].unique = true; // 바뀐 인덱스 = 지우고 다시
    e.indexes.push(Index {
        name: "ITEM_IX2".into(),
        unique: false,
        cols: vec!["QTY".into(), "NAME".into()],
        origin: None,
        comment: String::new(),
        options: String::new(),
    });
    let ch = diff(&o, &e);
    assert_eq!(
        sqls(Dialect::Oracle, &o, &e),
        [
            "DROP INDEX APP.ITEM_IX1",
            "ALTER TABLE APP.ITEM ADD CONSTRAINT ITEM_UK1 UNIQUE (NAME)",
            "ALTER TABLE APP.ITEM ADD CONSTRAINT ITEM_FK1 FOREIGN KEY (QTY) REFERENCES APP.UNIT (ID) ON DELETE CASCADE",
            "CREATE UNIQUE INDEX APP.ITEM_IX1 ON APP.ITEM (NAME)",
            "CREATE INDEX APP.ITEM_IX2 ON APP.ITEM (QTY, NAME)"
        ]
    );
    let rc = risk_checks(Dialect::Oracle, &o, &ch);
    assert_eq!(rc.len(), 1);
    assert_eq!(rc[0].kind, CheckKind::DuplicateKeys);
    assert_eq!(rc[0].sql, "SELECT COUNT(*) FROM (SELECT NAME FROM APP.ITEM GROUP BY NAME HAVING COUNT(*) > 1) nsql_dup");
    // 갱신 규칙: 정의에 실리고(Oracle은 문법에 없어 뺀다) · 규칙만 달라져도 변경이다.
    let mut o4 = o.clone();
    o4.keys.push(Key {
        name: "ITEM_FK9".into(),
        kind: KeyKind::Foreign,
        cols: vec!["QTY".into()],
        ref_table: "UNIT".into(),
        ref_cols: vec!["ID".into()],
        on_update: "CASCADE".into(),
        ..Key::default()
    });
    let mut e4 = o4.editable();
    assert!(diff(&o4, &e4).is_empty());
    e4.keys[1].on_update = String::new();
    assert_eq!(
        sqls(Dialect::Postgres, &o4, &e4),
        [
            "ALTER TABLE \"APP\".\"ITEM\" DROP CONSTRAINT \"ITEM_FK9\"",
            "ALTER TABLE \"APP\".\"ITEM\" ADD CONSTRAINT \"ITEM_FK9\" FOREIGN KEY (\"QTY\") REFERENCES \"UNIT\" (\"ID\")"
        ]
    );
    e4.keys[1].on_update = "set null".into();
    assert!(sqls(Dialect::Mssql, &o4, &e4)[1].ends_with("REFERENCES UNIT (ID) ON UPDATE SET NULL"));
    assert!(sqls(Dialect::Oracle, &o4, &e4)[1].ends_with("REFERENCES UNIT (ID)"));
    // 제약 삭제: MySQL은 종류마다 다른 문장 · SQLite는 막힘.
    let mut e2 = o.editable();
    e2.keys.clear();
    assert_eq!(
        sqls(Dialect::Mysql, &o, &e2),
        ["ALTER TABLE APP.ITEM DROP PRIMARY KEY"]
    );
    assert_eq!(
        sqls(Dialect::Postgres, &o, &e2),
        ["ALTER TABLE \"APP\".\"ITEM\" DROP CONSTRAINT \"ITEM_PK\""]
    );
    assert_eq!(plan(Dialect::Sqlite, &o, &diff(&o, &e2)).blocked.len(), 1);
    // 이름만 바뀐 제약·인덱스.
    let mut e3 = o.editable();
    e3.keys[0].name = "PK_ITEM".into();
    e3.indexes[0].name = "IX_ITEM".into();
    assert_eq!(
        sqls(Dialect::Oracle, &o, &e3),
        [
            "ALTER TABLE APP.ITEM RENAME CONSTRAINT ITEM_PK TO PK_ITEM",
            "ALTER INDEX APP.ITEM_IX1 RENAME TO IX_ITEM"
        ]
    );
    assert_eq!(
        sqls(Dialect::Mssql, &o, &e3),
        [
            "EXEC sp_rename N'[APP].[ITEM_PK]', N'PK_ITEM', N'OBJECT'",
            "EXEC sp_rename N'[APP].[ITEM].[ITEM_IX1]', N'IX_ITEM', N'INDEX'"
        ]
    );
}

#[test]
fn comments_and_table_rename_last() {
    let mut o = base();
    o.columns[1].comment = "old".into();
    let mut e = o.editable();
    e.comment = "items".into();
    e.columns[1].comment = String::new();
    e.name = "ITEMS".into();
    assert_eq!(
        sqls(Dialect::Oracle, &o, &e),
        [
            "COMMENT ON COLUMN APP.ITEM.NAME IS ''",
            "COMMENT ON TABLE APP.ITEM IS 'items'",
            "ALTER TABLE APP.ITEM RENAME TO ITEMS"
        ]
    );
    let ms = sqls(Dialect::Mssql, &o, &e);
    assert!(ms[0]
        .starts_with("EXEC sys.sp_dropextendedproperty @name = N'MS_Description', @level0type"));
    assert!(ms[1].starts_with("EXEC sys.sp_addextendedproperty"));
    assert_eq!(ms[2], "EXEC sp_rename N'[APP].[ITEM]', N'ITEMS'");
    assert_eq!(
        sqls(Dialect::Mysql, &o, &e),
        [
            "ALTER TABLE APP.ITEM MODIFY COLUMN NAME VARCHAR2(50) NULL",
            "ALTER TABLE APP.ITEM COMMENT = 'items'",
            "RENAME TABLE APP.ITEM TO APP.ITEMS"
        ]
    );
}

#[test]
fn create_table_script() {
    let mut t = base();
    t.comment = "items".into();
    t.columns[0].comment = "key".into();
    let s = create_table(Dialect::Oracle, &t);
    assert_eq!(
        s[0].sql,
        "CREATE TABLE APP.ITEM (\n    ID NUMBER(10) NOT NULL,\n    NAME VARCHAR2(50),\n    QTY NUMBER,\n    CONSTRAINT ITEM_PK PRIMARY KEY (ID)\n)"
    );
    assert_eq!(s[1].sql, "CREATE INDEX APP.ITEM_IX1 ON APP.ITEM (NAME)");
    assert_eq!(s[2].sql, "COMMENT ON TABLE APP.ITEM IS 'items'");
    assert_eq!(s[3].sql, "COMMENT ON COLUMN APP.ITEM.ID IS 'key'");
    assert_eq!(
        script(Dialect::Oracle, &s[1..2]),
        "CREATE INDEX APP.ITEM_IX1 ON APP.ITEM (NAME);\n"
    );
    assert_eq!(
        script(Dialect::Mssql, &s[1..2]),
        "CREATE INDEX APP.ITEM_IX1 ON APP.ITEM (NAME)\nGO\n"
    );
    let my = create_table(Dialect::Mysql, &t);
    assert!(my[0].sql.ends_with(") COMMENT = 'items'"));
    assert!(my[0].sql.contains("ID NUMBER(10) NOT NULL COMMENT 'key'"));
}

#[test]
fn ident_quoting_and_fold() {
    assert_eq!(ident(Dialect::Oracle, "ITEM_CD"), "ITEM_CD");
    assert_eq!(ident(Dialect::Oracle, "item_cd"), "\"item_cd\"");
    assert_eq!(ident(Dialect::Oracle, "DATE"), "\"DATE\"");
    assert_eq!(ident(Dialect::Postgres, "item_cd"), "item_cd");
    assert_eq!(ident(Dialect::Postgres, "ItemCd"), "\"ItemCd\"");
    assert_eq!(ident(Dialect::Mssql, "Order Detail"), "[Order Detail]");
    assert_eq!(ident(Dialect::Mysql, "user"), "`user`");
    assert_eq!(ident(Dialect::Sqlite, "1st"), "\"1st\"");
    assert_eq!(fold_new_name(Dialect::Oracle, " new_col "), "NEW_COL");
    assert_eq!(fold_new_name(Dialect::Postgres, "NewCol"), "newcol");
    assert_eq!(fold_new_name(Dialect::Oracle, "\"mixedCase\""), "mixedCase");
    assert_eq!(fold_new_name(Dialect::Mssql, "NewCol"), "NewCol");
}

#[test]
fn type_risk_and_lis() {
    assert_eq!(
        type_change_risk("VARCHAR2(50)", "varchar2( 20 )"),
        Risk::Danger
    );
    assert_eq!(
        type_change_risk("VARCHAR2(50)", "VARCHAR2(100)"),
        Risk::Warn
    );
    assert_eq!(type_change_risk("NUMBER", "VARCHAR2(10)"), Risk::Warn);
    // 같은 타입의 다른 이름 = 변경 아님(서버 정규 표기 ↔ 사람이 친 줄임).
    assert_eq!(norm_type("character varying(20)"), norm_type("varchar(20)"));
    assert_eq!(
        norm_type("timestamp without time zone"),
        norm_type("TIMESTAMP")
    );
    assert_eq!(norm_type("int4"), norm_type("integer"));
    assert_ne!(norm_type("varchar(20)"), norm_type("varchar(30)"));
    assert_eq!(
        type_change_risk("character varying(50)", "varchar(20)"),
        Risk::Danger
    );
    assert_eq!(lis_keep(&[0, 1, 2]), [true, true, true]);
    assert_eq!(lis_keep(&[2, 0, 1]), [false, true, true]);
    assert_eq!(lis_keep(&[]), Vec::<bool>::new());
}

#[test]
fn add_not_null_without_default_is_warned() {
    let o = base();
    let mut e = o.editable();
    e.columns.insert(
        1,
        Column {
            name: "CODE".into(),
            data_type: "VARCHAR2(10)".into(),
            nullable: false,
            ..Column::default()
        },
    );
    let ch = diff(&o, &e);
    let p = plan(Dialect::Oracle, &o, &ch);
    assert_eq!(p.stmts[0].risk, Risk::Warn);
    // 가운데 넣기 = MySQL만 자리 지정 · 다른 방언은 끝에 더해짐을 알린다.
    assert_eq!(
        p.blocked,
        [Blocked {
            what: "CODE".into(),
            reason: Reason::NeedsRebuild
        }]
    );
    assert_eq!(
        sqls(Dialect::Mysql, &o, &e),
        ["ALTER TABLE APP.ITEM ADD COLUMN CODE VARCHAR2(10) NOT NULL AFTER ID"]
    );
    assert_eq!(
        risk_checks(Dialect::Oracle, &o, &ch)[0].kind,
        CheckKind::TableRows
    );
}

/// 12-01 콜레이션(T-525): 인덱스 컬럼 항목 `이름 COLLATE x [DESC]` — 이름만 인용 · PostgreSQL은 콜레이션 이름을 인용 ·
/// SQLite는 단순 이름 그대로 · 컬럼 이름이 바뀌어도 꼬리가 남는다.
#[test]
fn index_column_collation_survives_render_and_column_rename() {
    assert_eq!(split_index_col("A"), ("A", None, false));
    assert_eq!(split_index_col("A DESC"), ("A", None, true));
    assert_eq!(
        split_index_col("A COLLATE NOCASE"),
        ("A", Some("NOCASE"), false)
    );
    assert_eq!(
        split_index_col("A COLLATE en_US DESC"),
        ("A", Some("en_US"), true)
    );
    // 꼴이 다르면 이름으로 둔다.
    assert_eq!(split_index_col("A COLLATE "), ("A COLLATE ", None, false));
    assert_eq!(split_index_col(" COLLATE X"), (" COLLATE X", None, false));
    assert_eq!(
        index_col("A", Some("NOCASE"), true),
        "A COLLATE NOCASE DESC"
    );
    assert_eq!(index_col("A", None, false), "A");
    let col = |n: &str| Column {
        name: n.into(),
        data_type: "text".into(),
        nullable: true,
        ..Column::default()
    };
    let orig = Table {
        schema: "main".into(),
        name: "t".into(),
        columns: vec![col("a"), col("b")],
        ..Table::default()
    };
    let mut edit = orig.editable();
    edit.indexes.push(Index {
        name: "t_ix".into(),
        cols: vec!["a COLLATE NOCASE DESC".into(), "b".into()],
        ..Index::default()
    });
    let lite = plan(Dialect::Sqlite, &orig, &diff(&orig, &edit));
    assert_eq!(lite.stmts.len(), 1);
    assert!(
        lite.stmts[0].sql.contains("(a COLLATE NOCASE DESC, b)"),
        "{}",
        lite.stmts[0].sql
    );
    let mut pg_edit = orig.editable();
    pg_edit.indexes.push(Index {
        name: "t_ix".into(),
        cols: vec!["a COLLATE en_US".into()],
        ..Index::default()
    });
    let pg = plan(Dialect::Postgres, &orig, &diff(&orig, &pg_edit));
    assert!(
        pg.stmts[0].sql.contains("(a COLLATE \"en_US\")"),
        "{}",
        pg.stmts[0].sql
    );
    // 원본에 있던 콜레이션 인덱스: 컬럼 이름만 바꾸면 인덱스 항목은 새 이름 + 같은 꼬리(달라진 것으로 보지 않는다).
    let mut with_ix = orig;
    with_ix.indexes.push(Index {
        name: "t_ix".into(),
        cols: vec!["a COLLATE NOCASE".into()],
        origin: Some("t_ix".into()),
        ..Index::default()
    });
    let mut renamed = with_ix.editable();
    renamed.columns[0].name = "a2".into();
    renamed.indexes[0].cols = vec!["a2 COLLATE NOCASE".into()];
    let ch = diff(&with_ix, &renamed);
    assert!(
        !ch.iter()
            .any(|c| matches!(c, Change::AddIndex(_) | Change::DropIndex(_))),
        "{ch:?}"
    );
}

/// T-525(12-02) 인덱스 코멘트: 코멘트만 바뀌면 그것만(다시 만들지 않는다 · MySQL 계열은 한 ALTER에서 지우고 다시) · 정의가 바뀌어
/// 다시 만드는 인덱스는 코멘트를 다시 싣는다(종전 = 조용히 잃음) · 이름 변경과 함께면 새 이름으로 · Oracle · SQLite = 막힘.
#[test]
fn index_comment_change_and_recreate_keep_the_comment() {
    let col = |n: &str| Column {
        name: n.into(),
        data_type: "int".into(),
        nullable: true,
        ..Column::default()
    };
    let server = Table {
        schema: "s".into(),
        name: "t".into(),
        columns: vec![col("a"), col("b")],
        indexes: vec![Index {
            name: "t_ix".into(),
            cols: vec!["a".into()],
            comment: "old".into(),
            ..Index::default()
        }],
        ..Table::default()
    };
    let sqls = |d: Dialect, edit: &Table| -> Vec<String> {
        plan(d, &server, &diff(&server, edit))
            .stmts
            .into_iter()
            .map(|s| s.sql)
            .collect()
    };
    // 코멘트만.
    let mut e = server.editable();
    e.indexes[0].comment = "it's new".into();
    let ch = diff(&server, &e);
    assert!(
        matches!(ch.as_slice(), [Change::IndexComment { from, .. }] if from == "old"),
        "{ch:?}"
    );
    assert_eq!(
        sqls(Dialect::Postgres, &e),
        vec!["COMMENT ON INDEX s.t_ix IS 'it''s new'".to_string()]
    );
    let ms = sqls(Dialect::Mssql, &e);
    assert_eq!(ms.len(), 1);
    assert!(
        ms[0].starts_with("EXEC sys.sp_updateextendedproperty")
            && ms[0].contains("@level1type = N'TABLE', @level1name = N't'")
            && ms[0].ends_with("@level2type = N'INDEX', @level2name = N't_ix'"),
        "{}",
        ms[0]
    );
    assert_eq!(
        sqls(Dialect::Mysql, &e),
        vec!["ALTER TABLE s.t DROP INDEX t_ix, ADD INDEX t_ix (a) COMMENT 'it''s new'".to_string()]
    );
    // 지우기: PostgreSQL = NULL · SQL Server = drop · MySQL = 코멘트 없이 다시.
    let mut e = server.editable();
    e.indexes[0].comment.clear();
    assert_eq!(
        sqls(Dialect::Postgres, &e),
        vec!["COMMENT ON INDEX s.t_ix IS NULL".to_string()]
    );
    assert!(sqls(Dialect::Mssql, &e)[0].starts_with("EXEC sys.sp_dropextendedproperty"));
    assert_eq!(
        sqls(Dialect::Mysql, &e),
        vec!["ALTER TABLE s.t DROP INDEX t_ix, ADD INDEX t_ix (a)".to_string()]
    );
    // 정의를 바꿔 다시 만드는 인덱스 = 코멘트를 다시 싣는다(손대지 않은 코멘트도).
    let mut e = server.editable();
    e.indexes[0].cols = vec!["a".into(), "b".into()];
    let pg = sqls(Dialect::Postgres, &e);
    assert_eq!(pg.len(), 3, "{pg:?}");
    assert!(pg[1].starts_with("CREATE INDEX t_ix"), "{pg:?}");
    assert_eq!(pg[2], "COMMENT ON INDEX s.t_ix IS 'old'");
    let ms = sqls(Dialect::Mssql, &e);
    assert!(
        ms.last()
            .is_some_and(|s| s.starts_with("EXEC sys.sp_addextendedproperty")),
        "{ms:?}"
    );
    let my = sqls(Dialect::Mysql, &e);
    assert!(
        my.last()
            .is_some_and(|s| s.ends_with("(a, b) COMMENT 'old'")),
        "{my:?}"
    );
    // 이름 변경 + 코멘트 = 이름 먼저 · 코멘트는 새 이름에.
    let mut e = server.editable();
    e.indexes[0].name = "t_ix2".into();
    e.indexes[0].comment = "c".into();
    let pg = sqls(Dialect::Postgres, &e);
    assert_eq!(
        pg,
        vec![
            "ALTER INDEX s.t_ix RENAME TO t_ix2".to_string(),
            "COMMENT ON INDEX s.t_ix2 IS 'c'".to_string()
        ]
    );
    // 인덱스 코멘트가 없는 방언 = 막힘(문장을 내지 않는다).
    let mut e = server.editable();
    e.indexes[0].comment = "x".into();
    for d in [Dialect::Oracle, Dialect::Sqlite] {
        let p = plan(d, &server, &diff(&server, &e));
        assert!(p.stmts.is_empty() && !p.blocked.is_empty(), "{d:?} {p:?}");
    }
    // 새 테이블: 인덱스 뒤에 코멘트(MySQL 계열은 인덱스 문장 안).
    let fresh = Table {
        indexes: vec![Index {
            name: "t_ix".into(),
            cols: vec!["a".into()],
            comment: "c".into(),
            ..Index::default()
        }],
        ..server.clone()
    };
    let pg: Vec<String> = create_table(Dialect::Postgres, &fresh)
        .into_iter()
        .map(|s| s.sql)
        .collect();
    assert!(
        pg.contains(&"COMMENT ON INDEX s.t_ix IS 'c'".to_string()),
        "{pg:?}"
    );
    let my: Vec<String> = create_table(Dialect::Mysql, &fresh)
        .into_iter()
        .map(|s| s.sql)
        .collect();
    assert!(my.iter().any(|s| s.ends_with("(a) COMMENT 'c'")), "{my:?}");
}

/// T-525(12-03) 인덱스 옵션: 글 ↔ 조각 왕복 · 방언별로 받는 절만 · 옵션이 바뀌면 다시 만든다 · 문장 자리(메서드 = 테이블 뒤 ·
/// CLUSTERED = INDEX 앞 · INCLUDE · WHERE = 컬럼 뒤) · 포함 컬럼은 방언 규칙으로 인용.
#[test]
fn index_options_parse_normalize_and_render() {
    let o = parse_index_options("using GIN include ( a , b ) where (qty > 0) AND x = 'USING y'")
        .expect("parse");
    assert_eq!(o.method, "gin");
    assert_eq!(o.include, ["a", "b"]);
    assert_eq!(o.filter, "(qty > 0) AND x = 'USING y'");
    assert_eq!(
        o.text(),
        "USING gin INCLUDE (a, b) WHERE (qty > 0) AND x = 'USING y'"
    );
    assert_eq!(parse_index_options("  "), Some(IndexOptions::default()));
    for bad in [
        "FOO",
        "INCLUDE a",
        "INCLUDE (a",
        "INCLUDE (a,)",
        "USING",
        "WHERE",
        "CLUSTERED CLUSTERED",
        "CLUSTEREDX",
    ] {
        assert!(parse_index_options(bad).is_none(), "{bad}");
    }
    // 방언이 받는 절만.
    assert_eq!(
        normalize_index_options(Dialect::Postgres, "include(a) using hash").as_deref(),
        Some("USING hash INCLUDE (a)")
    );
    assert!(normalize_index_options(Dialect::Postgres, "CLUSTERED").is_none());
    assert_eq!(
        normalize_index_options(Dialect::Mssql, "clustered where ([qty]>(0))").as_deref(),
        Some("CLUSTERED WHERE ([qty]>(0))")
    );
    assert!(normalize_index_options(Dialect::Mssql, "USING hash").is_none());
    for d in [Dialect::Oracle, Dialect::Mysql, Dialect::Sqlite] {
        assert!(normalize_index_options(d, "INCLUDE (a)").is_none(), "{d:?}");
        assert_eq!(normalize_index_options(d, "").as_deref(), Some(""));
    }
    let col = |n: &str| Column {
        name: n.into(),
        data_type: "int".into(),
        nullable: true,
        ..Column::default()
    };
    let server = Table {
        schema: "s".into(),
        name: "t".into(),
        columns: vec![col("a"), col("b"), col("Qty")],
        indexes: vec![Index {
            name: "t_ix".into(),
            cols: vec!["a".into()],
            options: "INCLUDE (b)".into(),
            comment: "c".into(),
            ..Index::default()
        }],
        ..Table::default()
    };
    // 옵션만 바꿔도 다시 만든다(코멘트도 다시 싣는다).
    let mut e = server.editable();
    e.indexes[0].options = "USING hash WHERE (a > 0)".into();
    let ch = diff(&server, &e);
    assert!(
        matches!(ch.as_slice(), [Change::DropIndex(_), Change::AddIndex(_)]),
        "{ch:?}"
    );
    let pg: Vec<String> = plan(Dialect::Postgres, &server, &ch)
        .stmts
        .into_iter()
        .map(|s| s.sql)
        .collect();
    assert_eq!(
        pg[1],
        "CREATE INDEX t_ix ON s.t USING hash (a) WHERE (a > 0)"
    );
    assert_eq!(pg[2], "COMMENT ON INDEX s.t_ix IS 'c'");
    // 손대지 않으면 변경 없음.
    assert!(diff(&server, &server.editable()).is_empty());
    // SQL Server: CLUSTERED = INDEX 앞 · 포함 컬럼 인용(대소문자 섞인 이름) · 조건 그대로.
    let mut e = server.editable();
    e.indexes[0].unique = true;
    e.indexes[0].options = "CLUSTERED INCLUDE (b, Qty) WHERE ([a]>(0))".into();
    let ms: Vec<String> = plan(Dialect::Mssql, &server, &diff(&server, &e))
        .stmts
        .into_iter()
        .map(|s| s.sql)
        .collect();
    assert!(
        ms.iter().any(|s| s
            .starts_with("CREATE UNIQUE CLUSTERED INDEX t_ix ON s.t (a) INCLUDE (b, ")
            && s.ends_with(" WHERE ([a]>(0))")),
        "{ms:?}"
    );
    // 옵션이 없는 방언에서는 문장에 싣지 않는다(편집기가 입력을 받지 않는다).
    let my: Vec<String> = plan(Dialect::Mysql, &server, &diff(&server, &e))
        .stmts
        .into_iter()
        .map(|s| s.sql)
        .collect();
    assert!(
        my.iter()
            .all(|s| !s.contains("INCLUDE") && !s.contains("CLUSTERED")),
        "{my:?}"
    );
}

/// T-525(12-04) 컬럼 이름을 바꾸면 인덱스 옵션 글(포함 컬럼 · 조건)의 이름도 따라간다 — 이름만 바뀐 인덱스는 다시 만들지 않고,
/// 다시 만들 때는 새 이름으로 만든다. 문자열 리터럴 · `::타입` · 함수 이름 · 첨자는 건드리지 않는다.
#[test]
fn index_options_follow_column_rename() {
    let one =
        |from: &'static str, to: &'static str| move |c: &str| (c == from).then(|| to.to_string());
    let r = |text: &str, from: &'static str, to: &'static str| {
        rename_index_option_columns(text, &one(from, to))
    };
    // 포함 컬럼 = 정확히 같은 항목만 · 조건 = 식별자 낱말만.
    assert_eq!(
        r(
            "USING btree INCLUDE (qty, qty2) WHERE (qty > 0) AND note = 'qty'",
            "qty",
            "amount"
        ),
        "USING btree INCLUDE (amount, qty2) WHERE (amount > 0) AND note = 'qty'"
    );
    // PostgreSQL 꼴: 형 변환의 타입 이름 · 함수 이름 · 배열 첨자는 그대로 · 인용된 이름은 같은 인용으로.
    assert_eq!(
        r(
            "WHERE ((text)::text = 'a'::text) AND text(x) IS NOT NULL",
            "text",
            "body"
        ),
        "WHERE ((body)::text = 'a'::text) AND text(x) IS NOT NULL"
    );
    assert_eq!(
        r("WHERE (\"Qty\" > 0) AND tags[1] = 'x'", "Qty", "Amount"),
        "WHERE (\"Amount\" > 0) AND tags[1] = 'x'"
    );
    // 맨 이름 자리에 단순 소문자가 아닌 새 이름이 오면 인용한다(대문자가 접히지 않게).
    assert_eq!(
        r("WHERE qty > 0", "qty", "Order Qty"),
        "WHERE \"Order Qty\" > 0"
    );
    // SQL Server 꼴: 대괄호 이름(안의 `]`는 겹친다).
    assert_eq!(
        r("CLUSTERED INCLUDE (b) WHERE ([b]>(0))", "b", "b]2"),
        "CLUSTERED INCLUDE (b]2) WHERE ([b]]2]>(0))"
    );
    // 서로 맞바꾼 이름도 한 번에(차례로 바꾸면 섞인다).
    let swap = |c: &str| match c {
        "a" => Some("b".to_string()),
        "b" => Some("a".to_string()),
        _ => None,
    };
    assert_eq!(
        rename_index_option_columns("INCLUDE (a, b) WHERE a > b", &swap),
        "INCLUDE (b, a) WHERE b > a"
    );
    // 풀 수 없는 글 · 해당 없는 글은 그대로.
    assert_eq!(r("INCLUDE (qty", "qty", "x"), "INCLUDE (qty");
    assert_eq!(r("WHERE other > 0", "qty", "x"), "WHERE other > 0");

    let orig = Table {
        schema: "s".into(),
        name: "t".into(),
        columns: vec![
            col("id", "int", false),
            col("qty", "int", true),
            col("note", "text", true),
        ],
        indexes: vec![Index {
            name: "t_ix".into(),
            cols: vec!["id".into()],
            options: "INCLUDE (qty) WHERE qty > 0".into(),
            ..Index::default()
        }],
        ..Table::default()
    };
    // ① 이름만 바꿈(편집기가 옵션 글을 옮겨 둔 상태) = 인덱스는 다시 만들지 않는다 · 문장은 컬럼 이름 바꾸기 하나.
    let mut e = orig.editable();
    e.columns[1].name = "amount".into();
    e.indexes[0].options = "INCLUDE (amount) WHERE amount > 0".into();
    let ch = diff(&orig, &e);
    assert!(
        !ch.iter()
            .any(|c| matches!(c, Change::DropIndex(_) | Change::AddIndex(_))),
        "{ch:?}"
    );
    assert_eq!(sqls(Dialect::Postgres, &orig, &e).len(), 1);
    // ② 이름도 바꾸고 인덱스 컬럼도 고침 = 다시 만들되 새 이름으로(옛 이름이 문장에 남지 않는다).
    e.indexes[0].cols = vec!["id".into(), "note".into()];
    let all = sqls(Dialect::Postgres, &orig, &e).join("\n");
    assert!(all.contains("INCLUDE (amount) WHERE amount > 0"), "{all}");
    assert!(!all.contains("(qty)") && !all.contains("qty > 0"), "{all}");
    // ③ 옵션 글을 옮기지 않은 채 두면(옛 이름) 달라진 것으로 본다 = 조용히 넘어가지 않는다.
    let mut stale = orig.editable();
    stale.columns[1].name = "amount".into();
    assert!(diff(&orig, &stale)
        .iter()
        .any(|c| matches!(c, Change::DropIndex(_))));
}

/// T-525(12-04) SQL Server: 필터 인덱스의 조건이 쓰는 컬럼은 `sp_rename`이 거절한다(Msg 5074) → 이름 바꾸기 앞에서 지우고 뒤에서
/// 새 이름으로 다시 만든다. 포함 컬럼만 걸린 인덱스 · 다른 방언은 그대로(이름 바꾸기 한 문장).
#[test]
fn mssql_recreates_filtered_index_around_column_rename() {
    let orig = Table {
        schema: "dbo".into(),
        name: "t".into(),
        columns: vec![
            col("id", "int", false),
            col("qty", "int", true),
            col("n2", "int", true),
        ],
        indexes: vec![
            Index {
                name: "t_flt".into(),
                cols: vec!["id".into()],
                comment: "keep me".into(),
                options: "INCLUDE (n2) WHERE ([qty]>(0))".into(),
                ..Index::default()
            },
            Index {
                name: "t_inc".into(),
                cols: vec!["id".into()],
                options: "INCLUDE (qty)".into(),
                ..Index::default()
            },
        ],
        ..Table::default()
    };
    // 편집기가 해 두는 것과 같게: 이름을 바꾸고 옵션 글도 옮겨 둔다.
    let mut e = orig.editable();
    e.columns[1].name = "amount".into();
    e.indexes[0].options = "INCLUDE (n2) WHERE ([amount]>(0))".into();
    e.indexes[1].options = "INCLUDE (amount)".into();
    let ms = sqls(Dialect::Mssql, &orig, &e);
    let pos = |needle: &str| {
        ms.iter()
            .position(|s| s.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {ms:?}"))
    };
    let (drop, ren, add) = (pos("DROP INDEX"), pos("sp_rename"), pos("CREATE INDEX"));
    assert!(drop < ren && ren < add, "{ms:?}");
    assert!(
        ms[drop].contains("t_flt") && ms[add].contains("WHERE ([amount]>(0))"),
        "{ms:?}"
    );
    // 포함 컬럼만 걸린 인덱스는 건드리지 않는다 · 코멘트는 다시 만들 때 실린다.
    assert!(!ms.iter().any(|s| s.contains("t_inc")), "{ms:?}");
    assert!(ms.iter().any(|s| s.contains("keep me")), "{ms:?}");
    // 그 인덱스의 이름도 함께 바꿨으면: 따로 이름 바꾸는 문장 없이 새 이름으로 다시 만든다.
    e.indexes[0].name = "t_flt2".into();
    let ms2 = sqls(Dialect::Mssql, &orig, &e);
    assert!(
        ms2.iter().any(|s| s.contains("CREATE INDEX t_flt2")),
        "{ms2:?}"
    );
    assert_eq!(
        ms2.iter().filter(|s| s.contains("sp_rename")).count(),
        1,
        "{ms2:?}"
    );
    // PostgreSQL은 서버가 조건 글을 따라 고친다 = 이름 바꾸기 한 문장.
    e.indexes[0].name = "t_flt".into();
    e.indexes[0].options = "INCLUDE (n2) WHERE ([amount]>(0))".into();
    assert_eq!(sqls(Dialect::Postgres, &orig, &e).len(), 1);
}

/// T-525(12-05) 체크 제약 식 안의 컬럼 이름도 이름 변경을 따라간다 — 이름만 바뀐 제약은 다시 만들지 않고(PostgreSQL = 이름 바꾸기
/// 한 문장), SQL Server는 서버가 거절하므로(실서버 확인) 그 제약만 앞에서 지우고 뒤에서 새 이름의 식으로 다시 만든다 ·
/// 잠근 제약(`keep`)은 건드리지 않는다.
#[test]
fn check_constraint_follows_column_rename() {
    let orig = Table {
        schema: "dbo".into(),
        name: "t".into(),
        columns: vec![col("id", "int", false), col("qty", "int", true)],
        keys: vec![
            Key {
                name: "t_ck".into(),
                kind: KeyKind::Check,
                cols: vec!["qty".into()],
                check: "([qty]>(0))".into(),
                ..Key::default()
            },
            Key {
                name: "t_ck2".into(),
                kind: KeyKind::Check,
                cols: vec!["id".into()],
                check: "([id]>(0))".into(),
                ..Key::default()
            },
        ],
        ..Table::default()
    };
    // 편집기가 해 두는 것과 같게: 이름을 바꾸고 제약의 컬럼 · 식도 옮겨 둔다.
    let mut e = orig.editable();
    e.columns[1].name = "amount".into();
    e.keys[0].cols = vec!["amount".into()];
    e.keys[0].check = "([amount]>(0))".into();
    let ch = diff(&orig, &e);
    assert!(
        !ch.iter()
            .any(|c| matches!(c, Change::DropKey(_) | Change::AddKey(_))),
        "{ch:?}"
    );
    // PostgreSQL: 이름 바꾸기 한 문장(서버가 식을 따라 고친다).
    assert_eq!(sqls(Dialect::Postgres, &orig, &e).len(), 1);
    // SQL Server: 그 제약만 지우기 → 이름 바꾸기 → 새 식으로 다시 만들기.
    let ms = sqls(Dialect::Mssql, &orig, &e);
    let pos = |needle: &str| {
        ms.iter()
            .position(|s| s.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {ms:?}"))
    };
    let (drop, ren, add) = (
        pos("DROP CONSTRAINT"),
        pos("sp_rename"),
        pos("ADD CONSTRAINT"),
    );
    assert!(drop < ren && ren < add, "{ms:?}");
    assert!(
        ms[drop].contains("t_ck") && ms[add].contains("([amount]>(0))"),
        "{ms:?}"
    );
    assert!(
        !ms.iter().any(|s| s.contains("t_ck2")),
        "다른 제약은 그대로: {ms:?}"
    );
    // MySQL 계열도 같다(MySQL 8.4가 #3959로 거절 · 실서버 확인): 지우기 → 이름 바꾸기 → 새 식으로 다시 만들기.
    let my = sqls(Dialect::Mysql, &orig, &e);
    let mpos = |needle: &str| {
        my.iter()
            .position(|s| s.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {my:?}"))
    };
    let (md, mr, ma) = (
        mpos("DROP CONSTRAINT"),
        mpos("RENAME COLUMN"),
        mpos("ADD CONSTRAINT"),
    );
    assert!(md < mr && mr < ma, "{my:?}");
    // 잠근 제약은 자동으로 다시 만들지 않는다(이름 바꾸기만 = 서버가 거절하면 사용자가 본다).
    let kept = plan_keeping(Dialect::Mssql, &orig, &ch, &["t_ck".to_string()]);
    assert_eq!(kept.stmts.len(), 1, "{:?}", kept.stmts);
    // 식을 옮기지 않은 채 두면(옛 이름) 달라진 것으로 본다 = 조용히 넘어가지 않는다.
    let mut stale = orig.editable();
    stale.columns[1].name = "amount".into();
    stale.keys[0].cols = vec!["amount".into()];
    assert!(diff(&orig, &stale)
        .iter()
        .any(|c| matches!(c, Change::DropKey(_))));
}

/// T-525(12-05) Oracle: 내림차순 인덱스 컬럼의 이름 변경은 서버가 거절한다(19c 실서버 = `ORA-00900` · 숨은 함수 기반 컬럼) →
/// 그 인덱스만 앞에서 지우고 뒤에서 새 이름으로 다시 만든다. 보통 인덱스 · 체크 제약은 그대로(서버가 따라간다).
#[test]
fn oracle_recreates_desc_index_around_column_rename() {
    let orig = Table {
        schema: "APP".into(),
        name: "T".into(),
        columns: vec![
            col("ID", "NUMBER(10)", false),
            col("NAME", "VARCHAR2(20)", true),
            col("QTY", "NUMBER(10)", true),
        ],
        keys: vec![Key {
            name: "T_CK".into(),
            kind: KeyKind::Check,
            cols: vec!["QTY".into()],
            check: "QTY > 0".into(),
            ..Key::default()
        }],
        indexes: vec![
            Index {
                name: "T_I1".into(),
                cols: vec!["NAME".into(), "QTY".into()],
                ..Index::default()
            },
            Index {
                name: "T_I2".into(),
                cols: vec!["QTY DESC".into()],
                ..Index::default()
            },
            Index {
                name: "T_I3".into(),
                cols: vec!["NAME DESC".into()],
                ..Index::default()
            },
        ],
        ..Table::default()
    };
    // 편집기가 해 두는 것과 같게: 이름을 바꾸고 인덱스 · 제약의 컬럼 글도 옮겨 둔다.
    let mut e = orig.editable();
    e.columns[2].name = "AMOUNT".into();
    e.keys[0].cols = vec!["AMOUNT".into()];
    e.keys[0].check = "\"AMOUNT\" > 0".into();
    e.indexes[0].cols = vec!["NAME".into(), "AMOUNT".into()];
    e.indexes[1].cols = vec!["AMOUNT DESC".into()];
    let ora = sqls(Dialect::Oracle, &orig, &e);
    let pos = |needle: &str| {
        ora.iter()
            .position(|s| s.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {ora:?}"))
    };
    let (drop, ren, add) = (pos("DROP INDEX"), pos("RENAME COLUMN"), pos("CREATE INDEX"));
    assert!(drop < ren && ren < add, "{ora:?}");
    assert!(
        ora[drop].contains("T_I2") && ora[add].contains("T_I2") && ora[add].contains("AMOUNT DESC"),
        "{ora:?}"
    );
    // 보통 인덱스 · 다른 컬럼의 내림차순 인덱스 · 체크 제약은 건드리지 않는다(문장 셋뿐).
    assert_eq!(ora.len(), 3, "{ora:?}");
    assert!(
        !ora.iter()
            .any(|s| s.contains("T_I1") || s.contains("T_I3") || s.contains("T_CK")),
        "{ora:?}"
    );
    // 이름 변경이 없으면 보정도 없다.
    assert!(sqls(Dialect::Oracle, &orig, &orig.editable()).is_empty());
}

// ── 저장 옵션(132 §4)

fn opt_table(schema: &str, opts: &[(OptKey, &str)]) -> Table {
    let mut t = Table {
        schema: schema.to_string(),
        name: "T1".to_string(),
        ..Table::default()
    };
    for (k, v) in opts {
        t.set_option(*k, v);
    }
    t
}

fn opt_sqls(d: Dialect, orig: &Table, edit: &Table) -> Vec<String> {
    plan(d, orig, &diff(orig, edit))
        .stmts
        .into_iter()
        .map(|s| s.sql)
        .collect()
}

/// 바뀐 옵션 하나에 문장 하나 — 안 바뀐 옵션 · 화면에 없는 옵션은 문장에 싣지 않는다.
#[test]
fn table_option_changes_render_one_statement_each() {
    // PostgreSQL: fillfactor만 바꾼다(테이블스페이스는 그대로).
    let orig = opt_table(
        "public",
        &[(OptKey::Tablespace, "pg_default"), (OptKey::FillFactor, "")],
    );
    let mut edit = orig.editable();
    edit.name = "T1".into();
    edit.set_option(OptKey::FillFactor, "80");
    assert_eq!(
        opt_sqls(Dialect::Postgres, &orig, &edit),
        vec!["ALTER TABLE public.\"T1\" SET (fillfactor = 80)"]
    );
    // 값을 비우면 RESET.
    let mut back = edit.editable();
    back.set_option(OptKey::FillFactor, "");
    assert_eq!(
        opt_sqls(Dialect::Postgres, &edit, &back),
        vec!["ALTER TABLE public.\"T1\" RESET (fillfactor)"]
    );
    // 대소문자 · 공백만 다른 값은 변경이 아니다.
    let o2 = opt_table("", &[(OptKey::Engine, "InnoDB")]);
    let mut e2 = o2.editable();
    e2.set_option(OptKey::Engine, " innodb ");
    assert!(diff(&o2, &e2).is_empty());
}

/// 다시 쓰는 옵션 = 경고 등급 + 행 수 검사 · 가벼운 옵션 = 안전 · 검사 없음.
#[test]
fn rewriting_options_warn_and_count_rows() {
    let orig = opt_table(
        "",
        &[(OptKey::Engine, "MyISAM"), (OptKey::AutoIncrement, "10")],
    );
    let mut edit = orig.editable();
    edit.set_option(OptKey::Engine, "InnoDB");
    edit.set_option(OptKey::AutoIncrement, "500");
    let ch = diff(&orig, &edit);
    let p = plan(Dialect::Mysql, &orig, &ch);
    let by = |needle: &str| {
        p.stmts
            .iter()
            .find(|s| s.sql.contains(needle))
            .map(|s| s.risk)
    };
    assert_eq!(by("ENGINE = InnoDB"), Some(Risk::Warn));
    assert_eq!(by("AUTO_INCREMENT = 500"), Some(Risk::Safe));
    let checks = risk_checks(Dialect::Mysql, &orig, &ch);
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].kind, CheckKind::RewriteRows);
    assert_eq!(checks[0].target, "engine");
    assert_eq!(checks[0].sql, "SELECT COUNT(*) FROM T1");
}

/// 방언별 문장 꼴(골든).
#[test]
fn table_option_statements_by_dialect() {
    let one = |d: Dialect, k: OptKey, from: &str, to: &str| {
        let orig = opt_table("S", &[(k, from)]);
        let mut edit = orig.editable();
        edit.set_option(k, to);
        opt_sqls(d, &orig, &edit)
    };
    assert_eq!(
        one(Dialect::Oracle, OptKey::Tablespace, "USERS", "DATA01"),
        vec!["ALTER TABLE S.T1 MOVE TABLESPACE DATA01 UPDATE INDEXES"]
    );
    assert_eq!(
        one(Dialect::Oracle, OptKey::Compression, "false", "true"),
        vec!["ALTER TABLE S.T1 COMPRESS"]
    );
    assert_eq!(
        one(Dialect::Oracle, OptKey::Logging, "true", "false"),
        vec!["ALTER TABLE S.T1 NOLOGGING"]
    );
    assert_eq!(
        one(Dialect::Postgres, OptKey::Logging, "true", "false"),
        vec!["ALTER TABLE \"S\".\"T1\" SET UNLOGGED"]
    );
    assert_eq!(
        one(Dialect::Postgres, OptKey::Tablespace, "pg_default", "fast"),
        vec!["ALTER TABLE \"S\".\"T1\" SET TABLESPACE fast"]
    );
    assert_eq!(
        one(Dialect::Mssql, OptKey::Compression, "NONE", "page"),
        vec!["ALTER TABLE S.T1 REBUILD WITH (DATA_COMPRESSION = PAGE)"]
    );
    assert_eq!(
        one(Dialect::Mysql, OptKey::RowFormat, "DYNAMIC", "compressed"),
        vec!["ALTER TABLE S.T1 ROW_FORMAT = COMPRESSED"]
    );
}

/// MySQL 기본 문자셋 · 정렬은 한 문장으로 묶이고 `CONVERT TO`는 쓰지 않는다(D-586 f).
#[test]
fn mysql_default_charset_and_collation_merge() {
    let orig = opt_table(
        "",
        &[
            (OptKey::DefaultCharset, "latin1"),
            (OptKey::DefaultCollation, "latin1_swedish_ci"),
        ],
    );
    let mut edit = orig.editable();
    edit.set_option(OptKey::DefaultCharset, "utf8mb4");
    edit.set_option(OptKey::DefaultCollation, "utf8mb4_unicode_ci");
    let sqls = opt_sqls(Dialect::Mysql, &orig, &edit);
    assert_eq!(
        sqls,
        vec!["ALTER TABLE T1 DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"]
    );
    assert!(!sqls[0].contains("CONVERT"));
    let mut only = orig.editable();
    only.set_option(OptKey::DefaultCollation, "latin1_bin");
    assert_eq!(
        opt_sqls(Dialect::Mysql, &orig, &only),
        vec!["ALTER TABLE T1 DEFAULT COLLATE latin1_bin"]
    );
}

/// 문장으로 풀지 않는 것: 새 테이블 전용 옵션 · 받을 수 없는 값 · 그 방언에 없는 옵션.
#[test]
fn table_option_blocks() {
    let blocked = |d: Dialect, k: OptKey, from: &str, to: &str| {
        let orig = opt_table("", &[(k, from)]);
        let mut edit = orig.editable();
        edit.set_option(k, to);
        let p = plan(d, &orig, &diff(&orig, &edit));
        assert!(p.stmts.is_empty(), "{d:?} {k:?}: {:?}", p.stmts);
        p.blocked[0].reason
    };
    assert_eq!(
        blocked(Dialect::Sqlite, OptKey::Strict, "false", "true"),
        Reason::NeedsRebuild
    );
    assert_eq!(
        blocked(Dialect::Postgres, OptKey::AccessMethod, "heap", "columnar"),
        Reason::NeedsRebuild
    );
    assert_eq!(
        blocked(Dialect::Mssql, OptKey::Filegroup, "PRIMARY", "FG2"),
        Reason::NeedsRebuild
    );
    // 낱말이 아닌 값은 문장에 넣지 않는다.
    assert_eq!(
        blocked(Dialect::Mysql, OptKey::Engine, "InnoDB", "x; DROP TABLE t"),
        Reason::NotSupported
    );
    assert_eq!(
        blocked(Dialect::Postgres, OptKey::FillFactor, "", "abc"),
        Reason::NotSupported
    );
    assert_eq!(
        blocked(Dialect::Mssql, OptKey::Compression, "NONE", "ZIP"),
        Reason::NotSupported
    );
    assert_eq!(
        blocked(Dialect::Oracle, OptKey::Engine, "", "InnoDB"),
        Reason::NotSupported
    );
}

/// 새 테이블의 옵션 절(방언별 자리).
#[test]
fn create_table_carries_options() {
    let mk = |opts: &[(OptKey, &str)]| {
        let mut t = opt_table("", opts);
        t.columns.push(Column {
            name: "ID".into(),
            data_type: "INT".into(),
            nullable: false,
            ..Column::default()
        });
        t
    };
    let first = |d: Dialect, opts: &[(OptKey, &str)]| create_table(d, &mk(opts))[0].sql.clone();
    assert!(first(
        Dialect::Oracle,
        &[
            (OptKey::Tablespace, "DATA01"),
            (OptKey::Compression, "true"),
            (OptKey::Logging, "false")
        ]
    )
    .ends_with("\n) TABLESPACE DATA01 COMPRESS NOLOGGING"));
    let pg = first(
        Dialect::Postgres,
        &[
            (OptKey::Logging, "false"),
            (OptKey::FillFactor, "70"),
            (OptKey::Tablespace, "fast"),
        ],
    );
    assert!(pg.starts_with("CREATE UNLOGGED TABLE "), "{pg}");
    assert!(
        pg.ends_with("\n) WITH (fillfactor = 70) TABLESPACE fast"),
        "{pg}"
    );
    assert!(first(
        Dialect::Mssql,
        &[(OptKey::Filegroup, "FG2"), (OptKey::Compression, "ROW")]
    )
    .ends_with("\n) ON [FG2] WITH (DATA_COMPRESSION = ROW)"));
    assert!(first(
        Dialect::Mysql,
        &[
            (OptKey::Engine, "InnoDB"),
            (OptKey::RowFormat, "DEFAULT"),
            (OptKey::DefaultCharset, "utf8mb4")
        ]
    )
    .ends_with("\n) ENGINE = InnoDB DEFAULT CHARACTER SET utf8mb4"));
    assert!(first(
        Dialect::Sqlite,
        &[(OptKey::WithoutRowid, "true"), (OptKey::Strict, "true")]
    )
    .ends_with("\n) WITHOUT ROWID, STRICT"));
    // 옵션이 없으면 종전 글 그대로.
    assert!(first(Dialect::Postgres, &[]).ends_with("\n)"));
    assert!(first(Dialect::Postgres, &[]).starts_with("CREATE TABLE "));
}

// ── 시퀀스(132 §5)

fn seq(schema: &str, name: &str, opts: &[(OptKey, &str)]) -> Table {
    let mut t = Table {
        schema: schema.to_string(),
        name: name.to_string(),
        ..Table::default()
    };
    for (k, v) in opts {
        t.set_option(*k, v);
    }
    t
}

fn seq_sqls(d: Dialect, orig: &Table, edit: &Table) -> Vec<(Risk, String)> {
    sequence_plan(d, orig, edit)
        .stmts
        .into_iter()
        .map(|s| (s.risk, s.sql))
        .collect()
}

/// 바뀐 속성만 · 한 문장에 묶어서 · 안 바뀐 속성과 읽기 전용(마지막 값)은 싣지 않는다.
#[test]
fn sequence_changes_merge_into_one_statement() {
    let orig = seq(
        "APP",
        "S1",
        &[
            (OptKey::SeqIncrement, "1"),
            (OptKey::SeqMin, "1"),
            (OptKey::SeqMax, "9999"),
            (OptKey::SeqCache, "20"),
            (OptKey::SeqCycle, "false"),
            (OptKey::SeqOrder, "false"),
            (OptKey::SeqLast, "41"),
            (OptKey::SeqRestart, ""),
        ],
    );
    let mut edit = orig.editable();
    edit.set_option(OptKey::SeqIncrement, "5");
    edit.set_option(OptKey::SeqCache, "0");
    edit.set_option(OptKey::SeqCycle, "true");
    edit.set_option(OptKey::SeqLast, "999");
    assert_eq!(
        seq_sqls(Dialect::Oracle, &orig, &edit),
        vec![(
            Risk::Safe,
            "ALTER SEQUENCE APP.S1 INCREMENT BY 5 NOCACHE CYCLE".to_string()
        )]
    );
    // 변경이 없으면 문장도 없다.
    assert!(seq_sqls(Dialect::Oracle, &orig, &orig.editable()).is_empty());
}

/// 다음 값 다시 잡기 · 최댓값을 마지막 값 아래로 = 경고 · 방언별 글.
#[test]
fn sequence_restart_and_lowered_max_warn() {
    let orig = seq(
        "s",
        "q",
        &[
            (OptKey::SeqMax, "1000"),
            (OptKey::SeqLast, "500"),
            (OptKey::SeqRestart, ""),
        ],
    );
    let mut r = orig.editable();
    r.set_option(OptKey::SeqRestart, "100");
    assert_eq!(
        seq_sqls(Dialect::Postgres, &orig, &r),
        vec![(
            Risk::Warn,
            "ALTER SEQUENCE s.q RESTART WITH 100".to_string()
        )]
    );
    assert_eq!(
        seq_sqls(Dialect::Oracle, &orig, &r)[0].1,
        "ALTER SEQUENCE \"s\".\"q\" RESTART START WITH 100"
    );
    let mut m = orig.editable();
    m.set_option(OptKey::SeqMax, "400");
    assert_eq!(seq_sqls(Dialect::Mssql, &orig, &m)[0].0, Risk::Warn);
    let mut up = orig.editable();
    up.set_option(OptKey::SeqMax, "2000");
    assert_eq!(
        seq_sqls(Dialect::Mssql, &orig, &up),
        vec![(Risk::Safe, "ALTER SEQUENCE s.q MAXVALUE 2000".to_string())]
    );
    // 경계를 비우면 "없음".
    let mut none = orig.editable();
    none.set_option(OptKey::SeqMax, "");
    assert_eq!(
        seq_sqls(Dialect::Postgres, &orig, &none)[0].1,
        "ALTER SEQUENCE s.q NO MAXVALUE"
    );
    assert_eq!(
        seq_sqls(Dialect::Oracle, &orig, &none)[0].1,
        "ALTER SEQUENCE \"s\".\"q\" NOMAXVALUE"
    );
}

/// 이름 · 코멘트 · 막히는 것.
#[test]
fn sequence_rename_comment_and_blocks() {
    let orig = seq(
        "s",
        "q",
        &[(OptKey::SeqType, "bigint"), (OptKey::SeqIncrement, "1")],
    );
    let mut e = orig.editable();
    e.name = "q2".into();
    e.comment = "order numbers".into();
    assert_eq!(
        seq_sqls(Dialect::Postgres, &orig, &e),
        vec![
            (
                Risk::Safe,
                "COMMENT ON SEQUENCE s.q IS 'order numbers'".to_string()
            ),
            (Risk::Safe, "ALTER SEQUENCE s.q RENAME TO q2".to_string()),
        ]
    );
    assert_eq!(
        seq_sqls(Dialect::Mssql, &orig, &{
            let mut x = orig.editable();
            x.name = "q2".into();
            x
        }),
        vec![(Risk::Safe, "EXEC sp_rename N'[s].[q]', N'q2'".to_string())]
    );
    // SQL Server: 타입은 새 시퀀스에서만 · 코멘트 없음.
    let mut t = orig.editable();
    t.set_option(OptKey::SeqType, "int");
    t.comment = "x".into();
    let p = sequence_plan(Dialect::Mssql, &orig, &t);
    assert!(p.stmts.is_empty());
    assert_eq!(p.blocked.len(), 2);
    assert_eq!(p.blocked[0].reason, Reason::NeedsRebuild);
    // 숫자가 아닌 값은 문장에 넣지 않는다.
    let mut bad = orig.editable();
    bad.set_option(OptKey::SeqIncrement, "1; DROP TABLE t");
    let p = sequence_plan(Dialect::Postgres, &orig, &bad);
    assert!(p.stmts.is_empty());
    assert_eq!(p.blocked[0].reason, Reason::NotSupported);
    // PostgreSQL은 타입을 바꿀 수 있다.
    let mut ty = orig.editable();
    ty.set_option(OptKey::SeqType, "integer");
    assert_eq!(
        seq_sqls(Dialect::Postgres, &orig, &ty)[0].1,
        "ALTER SEQUENCE s.q AS integer"
    );
}

/// 새 시퀀스: 적은 속성만 · 시작 값 = 다시 잡을 값 칸 · 꺼진 켬/끔은 싣지 않는다.
#[test]
fn create_sequence_carries_set_properties_only() {
    let s = seq(
        "s",
        "q",
        &[
            (OptKey::SeqType, "bigint"),
            (OptKey::SeqIncrement, "10"),
            (OptKey::SeqMin, ""),
            (OptKey::SeqCache, "50"),
            (OptKey::SeqCycle, "false"),
            (OptKey::SeqRestart, "1000"),
            (OptKey::SeqLast, "7"),
        ],
    );
    let out = create_sequence(Dialect::Postgres, &s);
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].sql,
        "CREATE SEQUENCE s.q AS bigint START WITH 1000 INCREMENT BY 10 CACHE 50"
    );
    assert_eq!(
        create_sequence(Dialect::Oracle, &seq("APP", "S1", &[]))[0].sql,
        "CREATE SEQUENCE APP.S1"
    );
    let mut c = seq("s", "q", &[(OptKey::SeqCycle, "true")]);
    c.comment = "c".into();
    let out = create_sequence(Dialect::Postgres, &c);
    assert_eq!(out[0].sql, "CREATE SEQUENCE s.q CYCLE");
    assert_eq!(out[1].sql, "COMMENT ON SEQUENCE s.q IS 'c'");
}

// ── 뷰(132 §6)

fn view_model(schema: &str) -> Table {
    Table {
        schema: schema.to_string(),
        name: "V1".to_string(),
        columns: vec![
            Column {
                name: "ID".into(),
                data_type: "NUMBER".into(),
                ..Column::default()
            },
            Column {
                name: "NAME".into(),
                data_type: "VARCHAR2(20)".into(),
                comment: "old".into(),
                ..Column::default()
            },
        ],
        ..Table::default()
    }
}

fn view_sqls(d: Dialect, orig: &Table, edit: &Table) -> Vec<String> {
    view_plan(d, orig, edit)
        .stmts
        .into_iter()
        .map(|s| s.sql)
        .collect()
}

/// 컬럼 코멘트 → 뷰 코멘트 → 이름 순 · 방언별 글.
#[test]
fn view_comments_and_rename_by_dialect() {
    let orig = view_model("APP");
    let mut e = orig.editable();
    e.columns[1].comment = "new".into();
    e.comment = "report".into();
    e.name = "V2".into();
    assert_eq!(
        view_sqls(Dialect::Oracle, &orig, &e),
        vec![
            "COMMENT ON COLUMN APP.V1.NAME IS 'new'",
            "COMMENT ON TABLE APP.V1 IS 'report'",
            "RENAME V1 TO V2",
        ]
    );
    assert_eq!(
        view_sqls(Dialect::Postgres, &orig, &e),
        vec![
            "COMMENT ON COLUMN \"APP\".\"V1\".\"NAME\" IS 'new'",
            "COMMENT ON VIEW \"APP\".\"V1\" IS 'report'",
            "ALTER VIEW \"APP\".\"V1\" RENAME TO \"V2\"",
        ]
    );
    let ms = view_sqls(Dialect::Mssql, &orig, &e);
    assert_eq!(ms.len(), 3);
    assert!(ms[0].contains("sp_updateextendedproperty") && ms[0].contains("@level1type = N'VIEW'"));
    assert!(ms[1].contains("sp_addextendedproperty") && ms[1].contains("@level1type = N'VIEW'"));
    assert_eq!(ms[2], "EXEC sp_rename N'[APP].[V1]', N'V2'");
    // 이름 변경 = 경고(기대는 객체 · 정의 글 안의 이름).
    assert_eq!(view_plan(Dialect::Mssql, &orig, &e).risk(), Risk::Warn);
    // 변경이 없으면 문장도 없다.
    assert!(view_plan(Dialect::Oracle, &orig, &orig.editable())
        .stmts
        .is_empty());
}

/// 문장이 되지 않는 것: 컬럼 이름 · 타입 · 새 컬럼 · MySQL 코멘트 · SQLite 이름 변경.
#[test]
fn view_blocks() {
    let orig = view_model("s");
    let mut e = orig.editable();
    e.columns[0].name = "ID2".into();
    e.columns[1].data_type = "TEXT".into();
    e.columns.push(Column {
        name: "X".into(),
        ..Column::default()
    });
    let p = view_plan(Dialect::Postgres, &orig, &e);
    assert!(p.stmts.is_empty());
    assert_eq!(p.blocked.len(), 3);
    let mut c = orig.editable();
    c.comment = "x".into();
    c.columns[0].comment = "y".into();
    let p = view_plan(Dialect::Mysql, &orig, &c);
    assert!(p.stmts.is_empty());
    assert_eq!(p.blocked.len(), 2);
    let mut r = orig.editable();
    r.name = "V9".into();
    assert_eq!(
        view_sqls(Dialect::Mysql, &orig, &r),
        vec!["RENAME TABLE s.V1 TO s.V9"]
    );
    let p = view_plan(Dialect::Sqlite, &orig, &r);
    assert!(p.stmts.is_empty());
    assert_eq!(p.blocked[0].reason, Reason::NeedsRebuild);
}

// ── 파티션(132 §7)

fn part_table(schema: &str, by: &str, parts: &[(&str, &str)]) -> Table {
    let mut t = Table {
        schema: schema.to_string(),
        name: "SALES".to_string(),
        columns: vec![Column {
            name: "YR".into(),
            data_type: "INT".into(),
            ..Column::default()
        }],
        ..Table::default()
    };
    t.set_option(OptKey::PartitionBy, by);
    for (n, b) in parts {
        t.partitions.push(Partition {
            name: (*n).to_string(),
            bound: (*b).to_string(),
            origin: None,
        });
    }
    t
}

/// 추가 · 삭제 · 이름 변경의 방언별 글과 순서(이름 → 추가 → 삭제) · 삭제 = 위험 + 실제 행 수 검사.
#[test]
fn partition_changes_by_dialect() {
    let orig = part_table(
        "APP",
        "RANGE (YR)",
        &[
            ("P2019", "VALUES LESS THAN (2020)"),
            ("P2020", "VALUES LESS THAN (2021)"),
        ],
    );
    let mut e = orig.editable();
    e.partitions.remove(0);
    e.partitions[0].name = "P20".into();
    e.partitions.push(Partition {
        name: "P2021".into(),
        bound: "VALUES LESS THAN (2022)".into(),
        origin: None,
    });
    let ch = diff(&orig, &e);
    let p = plan(Dialect::Oracle, &orig, &ch);
    let got: Vec<(Risk, &str)> = p.stmts.iter().map(|s| (s.risk, s.sql.as_str())).collect();
    assert_eq!(
        got,
        vec![
            (
                Risk::Safe,
                "ALTER TABLE APP.SALES RENAME PARTITION P2020 TO P20"
            ),
            (
                Risk::Safe,
                "ALTER TABLE APP.SALES ADD PARTITION P2021 VALUES LESS THAN (2022)"
            ),
            (
                Risk::Danger,
                "ALTER TABLE APP.SALES DROP PARTITION P2019 UPDATE INDEXES"
            ),
        ]
    );
    let checks = risk_checks(Dialect::Oracle, &orig, &ch);
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].kind, CheckKind::PartitionRows);
    assert_eq!(
        checks[0].sql,
        "SELECT COUNT(*) FROM APP.SALES PARTITION (P2019)"
    );
    // MySQL: 이름 변경 없음(막음) · 추가는 괄호 안.
    let p = plan(Dialect::Mysql, &orig, &ch);
    let sqls: Vec<&str> = p.stmts.iter().map(|s| s.sql.as_str()).collect();
    assert_eq!(
        sqls,
        vec![
            "ALTER TABLE APP.SALES ADD PARTITION (PARTITION P2021 VALUES LESS THAN (2022))",
            "ALTER TABLE APP.SALES DROP PARTITION P2019",
        ]
    );
    assert_eq!(p.blocked.len(), 1);
    // SQL Server = 읽기만(전부 막음) · 행 수도 묻지 않는다.
    let p = plan(Dialect::Mssql, &orig, &ch);
    assert!(p.stmts.is_empty());
    assert_eq!(p.blocked.len(), 3);
    assert!(risk_checks(Dialect::Mssql, &orig, &ch).is_empty());
}

/// PostgreSQL: 파티션 = 자식 테이블(추가 = CREATE … PARTITION OF · 삭제 = DROP TABLE · 행 수는 자식에서).
#[test]
fn postgres_partitions_are_child_tables() {
    let orig = part_table(
        "s",
        "RANGE (yr)",
        &[("sales_a", "FOR VALUES FROM (2000) TO (2010)")],
    );
    let mut e = orig.editable();
    e.partitions[0].name = "sales_old".into();
    e.partitions.push(Partition {
        name: "sales_b".into(),
        bound: "FOR VALUES FROM (2010) TO (2020)".into(),
        origin: None,
    });
    let sqls: Vec<String> = plan(Dialect::Postgres, &orig, &diff(&orig, &e))
        .stmts
        .into_iter()
        .map(|s| s.sql)
        .collect();
    assert_eq!(
        sqls,
        vec![
            "ALTER TABLE s.sales_a RENAME TO sales_old",
            "CREATE TABLE s.sales_b PARTITION OF s.\"SALES\" FOR VALUES FROM (2010) TO (2020)",
        ]
    );
    let mut d = orig.editable();
    d.partitions.clear();
    let ch = diff(&orig, &d);
    assert_eq!(
        plan(Dialect::Postgres, &orig, &ch).stmts[0].sql,
        "DROP TABLE s.sales_a"
    );
    assert_eq!(
        risk_checks(Dialect::Postgres, &orig, &ch)[0].sql,
        "SELECT COUNT(*) FROM s.sales_a"
    );
    // 기존 테이블의 파티션 방식은 못 바꾼다(재생성).
    let mut by = orig.editable();
    by.set_option(OptKey::PartitionBy, "LIST (yr)");
    let p = plan(Dialect::Postgres, &orig, &diff(&orig, &by));
    assert!(p.stmts.is_empty());
    assert_eq!(p.blocked[0].reason, Reason::NeedsRebuild);
}

/// 새 테이블의 파티션 절.
#[test]
fn create_table_with_partitions() {
    let t = part_table(
        "",
        "RANGE (YR)",
        &[
            ("P1", "VALUES LESS THAN (2020)"),
            ("P2", "VALUES LESS THAN (MAXVALUE)"),
        ],
    );
    let ora = create_table(Dialect::Oracle, &t);
    assert_eq!(ora.len(), 1);
    assert!(
        ora[0].sql.ends_with(
            ") PARTITION BY RANGE (YR) (\n    PARTITION P1 VALUES LESS THAN (2020),\n    PARTITION P2 VALUES LESS THAN (MAXVALUE)\n)"
        ),
        "{}",
        ora[0].sql
    );
    let my = create_table(Dialect::Mysql, &t);
    assert!(
        my[0]
            .sql
            .contains(") PARTITION BY RANGE (YR) (\n    PARTITION P1"),
        "{}",
        my[0].sql
    );
    let mut pg = part_table(
        "s",
        "RANGE (yr)",
        &[("sales_a", "FOR VALUES FROM (1) TO (10)")],
    );
    pg.set_option(OptKey::FillFactor, "");
    let out = create_table(Dialect::Postgres, &pg);
    assert_eq!(out.len(), 2);
    assert!(
        out[0].sql.ends_with(") PARTITION BY RANGE (yr)"),
        "{}",
        out[0].sql
    );
    assert_eq!(
        out[1].sql,
        "CREATE TABLE s.sales_a PARTITION OF s.\"SALES\" FOR VALUES FROM (1) TO (10)"
    );
    // 방식이 비어 있으면 파티션 줄이 있어도 아무것도 싣지 않는다 · SQL Server · SQLite는 싣지 않는다.
    let none = part_table("", "", &[("P1", "VALUES LESS THAN (1)")]);
    assert!(!create_table(Dialect::Oracle, &none)[0]
        .sql
        .contains("PARTITION"));
    assert!(!create_table(Dialect::Mssql, &t)[0]
        .sql
        .contains("PARTITION"));
    assert!(!create_table(Dialect::Sqlite, &t)[0]
        .sql
        .contains("PARTITION"));
}

/// 뷰 이름 변경 검사(132 §6 · T-525 12-08): 이름이 그대로면 없음 · 방언별 질의 · PostgreSQL은 깨지지 않으므로 없음.
#[test]
fn view_rename_checks_by_dialect() {
    let orig = Table {
        schema: "app".into(),
        name: "v_old".into(),
        ..Table::default()
    };
    let mut edit = orig.clone();
    assert!(view_rename_checks(Dialect::Mssql, &orig, &edit).is_empty());
    edit.name = "v_new".into();
    let ms = view_rename_checks(Dialect::Mssql, &orig, &edit);
    assert_eq!(ms.len(), 1);
    assert_eq!(ms[0].kind, CheckKind::Dependents);
    assert_eq!(ms[0].target, "v_old");
    assert_eq!(
        ms[0].sql,
        "SELECT COUNT(DISTINCT referencing_id) FROM sys.sql_expression_dependencies WHERE referenced_id = OBJECT_ID(N'[app].[v_old]')"
    );
    let my = view_rename_checks(Dialect::Mysql, &orig, &edit);
    assert_eq!(
        my[0].sql,
        "SELECT COUNT(*) FROM information_schema.views WHERE INSTR(view_definition, CONCAT('`', REPLACE('app', '`', '``'), '`.', '`v_old`')) > 0"
    );
    let ora = view_rename_checks(Dialect::Oracle, &orig, &edit);
    assert!(ora[0].sql.contains("all_dependencies") && ora[0].sql.contains("'v_old'"));
    assert!(view_rename_checks(Dialect::Postgres, &orig, &edit).is_empty());
    assert!(view_rename_checks(Dialect::Sqlite, &orig, &edit).is_empty());
    // 이름을 비우면 없음.
    edit.name = " ".into();
    assert!(view_rename_checks(Dialect::Mssql, &orig, &edit).is_empty());
}
