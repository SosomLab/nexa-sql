//! 구조 편집기 2단계의 방언별 능력표(docs/132 §3-3 · 의존 0 · 상수 표).
//!
//! 저장 옵션 · 시퀀스 · 뷰 · 파티션 · SQLite 재생성의 가부는 전부 여기서 읽는다. 1단계(컬럼 · 키 · 인덱스)의 가부는
//! 종전대로 `render.rs`의 방언 분기에 있다 — 옮기지 않는다(회귀 위험 대비 이득 없음).

use crate::Dialect;

/// 구조 편집기가 여는 객체 종류. 섹션 집합과 탭 열쇠가 이것으로 갈린다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Table,
    View,
    Sequence,
}

/// 테이블 수준 저장 옵션의 열쇠(방언 공통 이름 · 화면 라벨은 호스트가 정한다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptKey {
    Tablespace,
    Compression,
    Logging,
    /// PostgreSQL `fillfactor`(reloptions).
    FillFactor,
    /// PostgreSQL 접근 방식(`USING heap`).
    AccessMethod,
    Engine,
    RowFormat,
    /// 기본 문자셋 · 정렬 — 앞으로 더하는 컬럼의 기본값만 바꾼다(기존 컬럼 데이터 변환 = 넣지 않음 · D-586 f).
    DefaultCharset,
    DefaultCollation,
    AutoIncrement,
    /// SQL Server 파일 그룹 · 파티션 스킴.
    Filegroup,
    WithoutRowid,
    Strict,
    // ── 시퀀스 속성(132 §5 — 시퀀스도 "이름 · 코멘트 · 옵션 목록"으로 다룬다 · 그릇 = [`crate::Table`]).
    SeqIncrement,
    SeqMin,
    SeqMax,
    /// 캐시 크기(0 = 캐시 없음).
    SeqCache,
    SeqCycle,
    /// Oracle `ORDER`.
    SeqOrder,
    SeqType,
    /// 마지막으로 내준 값(읽기 전용 · 위험 판정에 쓴다).
    SeqLast,
    /// 파티션 방식과 키(`RANGE (yr)` — 서버가 돌려준 글 그대로 · 새 테이블에서만 정한다 · 132 §7).
    PartitionBy,
    /// 뷰의 `WITH CHECK OPTION`(읽기 전용 표시 · 132 §6).
    ViewCheckOption,
    /// 다음 값 다시 잡기(쓰기 전용 — 서버에서 읽는 값이 없다 · 비어 있으면 건드리지 않는다).
    SeqRestart,
}

impl OptKey {
    /// 기동 명령 · 덤프 · 설정에 쓰는 고정 이름.
    pub fn id(self) -> &'static str {
        match self {
            Self::Tablespace => "tablespace",
            Self::Compression => "compression",
            Self::Logging => "logging",
            Self::FillFactor => "fillfactor",
            Self::AccessMethod => "access_method",
            Self::Engine => "engine",
            Self::RowFormat => "row_format",
            Self::DefaultCharset => "default_charset",
            Self::DefaultCollation => "default_collation",
            Self::AutoIncrement => "auto_increment",
            Self::Filegroup => "filegroup",
            Self::WithoutRowid => "without_rowid",
            Self::Strict => "strict",
            Self::SeqIncrement => "increment",
            Self::SeqMin => "min_value",
            Self::SeqMax => "max_value",
            Self::SeqCache => "cache",
            Self::SeqCycle => "cycle",
            Self::SeqOrder => "order",
            Self::SeqType => "data_type",
            Self::SeqLast => "last_value",
            Self::SeqRestart => "restart",
            Self::ViewCheckOption => "check_option",
            Self::PartitionBy => "partition_by",
        }
    }
}

/// 옵션 값을 받는 칸의 꼴.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptInput {
    Text,
    Bool,
    Choice(&'static [&'static str]),
}

/// 기존 테이블에서 그 옵션을 바꾸면 무슨 일이 일어나는가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptChange {
    /// 메타만 바뀐다(새 행 · 새 페이지부터 적용).
    Cheap,
    /// 테이블 전체를 다시 쓴다 — 경고 등급 + 행 수 표시 + 재확인(D-586 e).
    Rewrites,
    /// 새 테이블에서만 정할 수 있다(기존 테이블에서는 잠금).
    CreateOnly,
    /// 읽어 보이기만 한다.
    ReadOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptSpec {
    pub key: OptKey,
    pub input: OptInput,
    pub change: OptChange,
}

/// 뷰 이름을 바꾸는 길.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewRename {
    /// 이름만 바꾸는 문장이 있다.
    Statement,
    /// 문장은 있으나 정의 글 안의 이름은 그대로 남는다(SQL Server `sp_rename`) — 경고.
    StatementKeepsText,
    /// 문장이 없다 — 같은 트랜잭션에서 지우고 다시 만든다(SQLite).
    DropCreateInTx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewCaps {
    pub rename: ViewRename,
    pub comment: bool,
    pub column_comment: bool,
}

/// 파티션 능력(D-586 c · d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartCaps {
    /// 그 방언에 파티션이 없다.
    None,
    /// 읽어 보이기만 한다(SQL Server — 함수 · 스킴은 별도 객체).
    ReadOnly,
    /// 추가 · 삭제 · 새 테이블 지정. `rename` = 파티션 이름 바꾸기 문장이 있는가.
    Edit { rename: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DdlCaps {
    pub options: &'static [OptSpec],
    /// 시퀀스 속성(빈 표 = 그 방언에 시퀀스 편집이 없다 · 132 §5).
    pub sequences: &'static [OptSpec],
    pub view: ViewCaps,
    pub partition: PartCaps,
    /// 테이블 재생성으로 "재생성 필요" 변경을 풀 수 있는가(SQLite만 · 설정 `tbledit.sqlite_rebuild`가 켜졌을 때).
    pub rebuild: bool,
}

impl DdlCaps {
    pub fn option(&self, key: OptKey) -> Option<&OptSpec> {
        self.options.iter().find(|o| o.key == key)
    }

    /// 그 종류의 객체가 갖는 옵션 표(테이블 = 저장 옵션 · 시퀀스 = 속성 · 뷰 = 없음).
    pub fn options_of(&self, kind: EditKind) -> &'static [OptSpec] {
        match kind {
            EditKind::Table => self.options,
            EditKind::Sequence => self.sequences,
            EditKind::View => VIEW_OPTIONS,
        }
    }

    /// 이 방언에서 그 종류의 객체를 구조 편집기로 열 수 있는가.
    pub fn edits(&self, kind: EditKind) -> bool {
        match kind {
            EditKind::Table | EditKind::View => true,
            EditKind::Sequence => !self.sequences.is_empty(),
        }
    }
}

/// 뷰의 옵션 표(방언 공통) — 정의에 딸린 값이라 읽어 보이기만 한다(바꾸려면 정의 SQL을 소스 탭에서 고친다).
const VIEW_OPTIONS: &[OptSpec] = &[opt(
    OptKey::ViewCheckOption,
    OptInput::Text,
    OptChange::ReadOnly,
)];

const fn opt(key: OptKey, input: OptInput, change: OptChange) -> OptSpec {
    OptSpec { key, input, change }
}

const ORACLE: DdlCaps = DdlCaps {
    options: &[
        opt(OptKey::Tablespace, OptInput::Text, OptChange::Rewrites),
        opt(OptKey::Compression, OptInput::Bool, OptChange::Cheap),
        opt(OptKey::Logging, OptInput::Bool, OptChange::Cheap),
        opt(OptKey::PartitionBy, OptInput::Text, OptChange::CreateOnly),
    ],
    sequences: &[
        opt(OptKey::SeqIncrement, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqMin, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqMax, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqCache, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqCycle, OptInput::Bool, OptChange::Cheap),
        opt(OptKey::SeqOrder, OptInput::Bool, OptChange::Cheap),
        opt(OptKey::SeqLast, OptInput::Text, OptChange::ReadOnly),
        opt(OptKey::SeqRestart, OptInput::Text, OptChange::Cheap),
    ],
    view: ViewCaps {
        rename: ViewRename::Statement,
        comment: true,
        column_comment: true,
    },
    partition: PartCaps::Edit { rename: true },
    rebuild: false,
};

const POSTGRES: DdlCaps = DdlCaps {
    options: &[
        opt(OptKey::Tablespace, OptInput::Text, OptChange::Rewrites),
        opt(OptKey::FillFactor, OptInput::Text, OptChange::Cheap),
        opt(OptKey::Logging, OptInput::Bool, OptChange::Rewrites),
        opt(OptKey::AccessMethod, OptInput::Text, OptChange::CreateOnly),
        opt(OptKey::PartitionBy, OptInput::Text, OptChange::CreateOnly),
    ],
    sequences: &[
        opt(
            OptKey::SeqType,
            OptInput::Choice(&["smallint", "integer", "bigint"]),
            OptChange::Cheap,
        ),
        opt(OptKey::SeqIncrement, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqMin, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqMax, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqCache, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqCycle, OptInput::Bool, OptChange::Cheap),
        opt(OptKey::SeqLast, OptInput::Text, OptChange::ReadOnly),
        opt(OptKey::SeqRestart, OptInput::Text, OptChange::Cheap),
    ],
    view: ViewCaps {
        rename: ViewRename::Statement,
        comment: true,
        column_comment: true,
    },
    partition: PartCaps::Edit { rename: true },
    rebuild: false,
};

const MSSQL: DdlCaps = DdlCaps {
    options: &[
        opt(
            OptKey::Compression,
            OptInput::Choice(&["NONE", "ROW", "PAGE"]),
            OptChange::Rewrites,
        ),
        opt(OptKey::Filegroup, OptInput::Text, OptChange::CreateOnly),
        opt(OptKey::PartitionBy, OptInput::Text, OptChange::ReadOnly),
    ],
    sequences: &[
        opt(OptKey::SeqType, OptInput::Text, OptChange::CreateOnly),
        opt(OptKey::SeqIncrement, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqMin, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqMax, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqCache, OptInput::Text, OptChange::Cheap),
        opt(OptKey::SeqCycle, OptInput::Bool, OptChange::Cheap),
        opt(OptKey::SeqLast, OptInput::Text, OptChange::ReadOnly),
        opt(OptKey::SeqRestart, OptInput::Text, OptChange::Cheap),
    ],
    view: ViewCaps {
        rename: ViewRename::StatementKeepsText,
        comment: true,
        column_comment: true,
    },
    partition: PartCaps::ReadOnly,
    rebuild: false,
};

/// MySQL · MariaDB 공통. 시퀀스는 MariaDB(10.3↑)에만 있다 — 아직 넣지 않았다(탐색기가 MariaDB 시퀀스를 목록에 내지 않는다).
const MYSQL: DdlCaps = DdlCaps {
    options: &[
        opt(OptKey::Engine, OptInput::Text, OptChange::Rewrites),
        opt(
            OptKey::RowFormat,
            OptInput::Choice(&["DEFAULT", "DYNAMIC", "COMPACT", "REDUNDANT", "COMPRESSED"]),
            OptChange::Rewrites,
        ),
        opt(OptKey::DefaultCharset, OptInput::Text, OptChange::Cheap),
        opt(OptKey::DefaultCollation, OptInput::Text, OptChange::Cheap),
        opt(OptKey::AutoIncrement, OptInput::Text, OptChange::Cheap),
        opt(OptKey::PartitionBy, OptInput::Text, OptChange::CreateOnly),
    ],
    sequences: &[],
    view: ViewCaps {
        rename: ViewRename::Statement,
        comment: false,
        column_comment: false,
    },
    partition: PartCaps::Edit { rename: false },
    rebuild: false,
};

const SQLITE: DdlCaps = DdlCaps {
    options: &[
        opt(OptKey::WithoutRowid, OptInput::Bool, OptChange::CreateOnly),
        opt(OptKey::Strict, OptInput::Bool, OptChange::CreateOnly),
    ],
    sequences: &[],
    view: ViewCaps {
        rename: ViewRename::DropCreateInTx,
        comment: false,
        column_comment: false,
    },
    partition: PartCaps::None,
    rebuild: true,
};

/// 그 방언의 능력표.
pub fn caps(d: Dialect) -> &'static DdlCaps {
    match d {
        Dialect::Oracle => &ORACLE,
        Dialect::Postgres => &POSTGRES,
        Dialect::Mssql => &MSSQL,
        Dialect::Mysql => &MYSQL,
        Dialect::Sqlite => &SQLITE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Dialect; 5] = [
        Dialect::Oracle,
        Dialect::Postgres,
        Dialect::Mssql,
        Dialect::Mysql,
        Dialect::Sqlite,
    ];

    #[test]
    fn option_keys_are_unique_per_dialect() {
        for d in ALL {
            for o in [caps(d).options, caps(d).sequences] {
                for (i, a) in o.iter().enumerate() {
                    assert!(
                        o[i + 1..].iter().all(|b| b.key != a.key),
                        "{d:?}: {:?} 중복",
                        a.key
                    );
                }
            }
            for a in caps(d).options {
                assert_eq!(caps(d).option(a.key), Some(a));
            }
        }
    }

    #[test]
    fn option_ids_are_unique() {
        let keys = [
            OptKey::Tablespace,
            OptKey::Compression,
            OptKey::Logging,
            OptKey::FillFactor,
            OptKey::AccessMethod,
            OptKey::Engine,
            OptKey::RowFormat,
            OptKey::DefaultCharset,
            OptKey::DefaultCollation,
            OptKey::AutoIncrement,
            OptKey::Filegroup,
            OptKey::WithoutRowid,
            OptKey::Strict,
            OptKey::SeqIncrement,
            OptKey::SeqMin,
            OptKey::SeqMax,
            OptKey::SeqCache,
            OptKey::SeqCycle,
            OptKey::SeqOrder,
            OptKey::SeqType,
            OptKey::SeqLast,
            OptKey::SeqRestart,
            OptKey::ViewCheckOption,
            OptKey::PartitionBy,
        ];
        for (i, a) in keys.iter().enumerate() {
            assert!(keys[i + 1..].iter().all(|b| b.id() != a.id()));
        }
    }

    /// 재생성은 SQLite 한 곳뿐이다(D-585 ⑩ — 다른 방언의 재생성 금지는 그대로 · 132 §8-1).
    #[test]
    fn rebuild_is_sqlite_only() {
        for d in ALL {
            assert_eq!(caps(d).rebuild, d == Dialect::Sqlite, "{d:?}");
        }
    }

    /// 종류별 진입: 테이블 · 뷰는 다섯 방언 전부 · 시퀀스는 능력이 있는 방언만.
    #[test]
    fn edits_by_kind() {
        for d in ALL {
            let c = caps(d);
            assert!(c.edits(EditKind::Table));
            assert!(c.edits(EditKind::View));
            let seq = matches!(d, Dialect::Oracle | Dialect::Postgres | Dialect::Mssql);
            assert_eq!(c.edits(EditKind::Sequence), seq, "{d:?}");
        }
    }

    /// 사용자 결정 고정(D-586): SQL Server 파티션 = 읽기만 · SQLite 파티션 없음 · 기존 데이터 변환 옵션 없음.
    #[test]
    fn decided_limits_hold() {
        assert_eq!(caps(Dialect::Mssql).partition, PartCaps::ReadOnly);
        assert_eq!(caps(Dialect::Sqlite).partition, PartCaps::None);
        // 기본 문자셋은 메타만 바꾼다 — 다시 쓰는 등급이면 `CONVERT TO`를 뜻하게 된다.
        assert_eq!(
            caps(Dialect::Mysql)
                .option(OptKey::DefaultCharset)
                .map(|o| o.change),
            Some(OptChange::Cheap)
        );
        // SQLite의 테이블 꼬리 옵션은 새 테이블에서만(rowid 전환 = 재생성 범위 밖 · 132 §1).
        for o in caps(Dialect::Sqlite).options {
            assert_eq!(o.change, OptChange::CreateOnly);
        }
    }
}
