//! 카탈로그(docs/28 · 사용자 09-15 "객체 탐색기 · 객체 생성/수정") — **`Session` 포트 위에서** 방언별 메타 SQL을 실행해
//! 스키마 · 오브젝트 목록 · 컬럼 · 소스(DDL) · 컴파일 오류를 돌려준다. GUI 탐색기와 CLI `nsql cat`이 같은 함수를 부른다.
//!
//! - 드라이버는 바뀌지 않는다(메타 조회 = 일반 SQL). 어댑터가 카탈로그를 직접 제공하는 확장(RPC `catalog.*`)은 후속.
//! - 한 호출 = 한 단계만(직계 자식 · docs/28 §0). 무거운 것(행 수 · DDL)은 요청 시.
//! - 문자열 리터럴은 `'` 이스케이프 · 식별자는 방언 인용으로 감싼다(`"NAME"` · `[name]`).

#![cfg_attr(test, allow(clippy::unwrap_used))]

use nsql_core::{DbError, Dialect, ExecRequest, KeyInfo, ResultSet, Session, Value};

/// 오브젝트 종류(트리 폴더 = 종류).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Table,
    View,
    MaterializedView,
    Procedure,
    Function,
    Package,
    PackageBody,
    Sequence,
    Trigger,
    Index,
    Synonym,
    Type,
    // ── 83 §1(09-25 · DBeaver 트리 대조) — 방언 고유 종류.
    /// SQL Server External Table(PolyBase) · 관계(컬럼 있음).
    ExternalTable,
    /// PostgreSQL Foreign Table · 관계.
    ForeignTable,
    /// PostgreSQL Aggregate Function(`prokind = 'a'`).
    Aggregate,
    /// Oracle AQ 큐(`ALL_QUEUES`).
    Queue,
    /// Oracle Database Link(`ALL_DB_LINKS`).
    DbLink,
    /// Oracle Java Class(`ALL_OBJECTS` `JAVA CLASS`).
    JavaClass,
    /// Oracle DBMS_JOB(`ALL_JOBS`).
    Job,
    /// Oracle Scheduler Job(`ALL_SCHEDULER_JOBS`).
    SchedulerJob,
    /// Oracle Scheduler Program(`ALL_SCHEDULER_PROGRAMS`).
    SchedulerProgram,
    /// Oracle 스키마/DB 트리거(`ALL_TRIGGERS` base_object_type SCHEMA·DATABASE) — `Trigger`는 테이블·뷰 트리거.
    SchemaTrigger,
    /// PostgreSQL Extension(DB 수준 · `pg_extension`).
    Extension,
    /// PostgreSQL Event Trigger(DB 수준 · `pg_event_trigger`).
    EventTrigger,
    // ── 101(10-01 · SSMS 골격 · SQL Server) — 서버·DB 수준 종류.
    /// 데이터베이스(`sys.databases` · 완성 `USE` 뒤 · 탐색기 Databases 층) · `extra` = `SYSTEM`(database_id ≤ 4).
    Database,
    /// DB 사용자(`sys.database_principals` S/U/G/…) · `extra` = type_desc.
    DbUser,
    /// DB 역할(`sys.database_principals` R) · `status` = FIXED.
    DbRole,
    /// 연결된 서버(`sys.servers WHERE is_linked = 1`) · `extra` = 제품 · 데이터 원본.
    LinkedServer,
    /// 스키마(10-01 ⑭ · 완성 `DB.` 뒤 · SSMS 보안 ▸ 스키마 · SQL Server `sys.schemas`) — 다른 방언은 `schemas_opt`.
    Schema,
    // ── 서버 수준 보안·서버 개체(10-01 ㉖ · SSMS · SQL Server · 101 §6) — 스키마 없음(빈 문자열) · 목록 + 상세(sys 뷰 열 전부) + 삭제.
    /// 로그인(`sys.server_principals` S/U/G/C/K · `##` 제외) · `extra` = type_desc · `status` = DISABLED.
    Login,
    /// 서버 역할(`sys.server_principals` R) · `status` = FIXED.
    ServerRole,
    /// 자격 증명(`sys.credentials`) · `extra` = identity.
    Credential,
    /// 암호화 공급자(`sys.cryptographic_providers`).
    CryptoProvider,
    /// 감사(`sys.server_audits`) · `extra` = 대상 유형 · `status` = DISABLED.
    ServerAudit,
    /// 서버 감사 사양(`sys.server_audit_specifications`) · `extra` = 감사 이름.
    AuditSpec,
    /// 백업 디바이스(`sys.backup_devices`) · `extra` = 유형 · 물리 이름.
    BackupDevice,
    /// 엔드포인트(`sys.endpoints`) · `extra` = 유형 · 프로토콜 · `status` = STOPPED/DISABLED.
    Endpoint,
    /// 서버 트리거(`sys.server_triggers` · DDL/LOGON · 소스 = `sys.server_sql_modules`).
    ServerTrigger,
    // ── 스토리지(T-272 · 11-21 · SSMS DB ▸ 스토리지 · SQL Server) — DB 수준 · 스키마 없음 · 목록만(상세·소스·삭제 없음).
    /// 파일 그룹(`sys.filegroups`) · `extra` = 유형(· DEFAULT · READ_ONLY).
    Filegroup,
    /// 파티션 구성표(`sys.partition_schemes`) · `extra` = 파티션 함수 이름.
    PartitionScheme,
    /// 파티션 함수(`sys.partition_functions`) · `extra` = 파티션 수 · 경계 방향.
    PartitionFunction,
    /// 데이터베이스 스냅샷(T-272 · 11-21 · `sys.databases.source_database_id` · 서버 수준 · 목록 + 속성만) · `extra` = 원본 DB.
    DbSnapshot,
}

impl ObjectKind {
    pub const ALL: [ObjectKind; 42] = [
        ObjectKind::Table,
        ObjectKind::View,
        ObjectKind::MaterializedView,
        ObjectKind::Procedure,
        ObjectKind::Function,
        ObjectKind::Package,
        ObjectKind::PackageBody,
        ObjectKind::Sequence,
        ObjectKind::Trigger,
        ObjectKind::Index,
        ObjectKind::Synonym,
        ObjectKind::Type,
        ObjectKind::ExternalTable,
        ObjectKind::ForeignTable,
        ObjectKind::Aggregate,
        ObjectKind::Queue,
        ObjectKind::DbLink,
        ObjectKind::JavaClass,
        ObjectKind::Job,
        ObjectKind::SchedulerJob,
        ObjectKind::SchedulerProgram,
        ObjectKind::SchemaTrigger,
        ObjectKind::Extension,
        ObjectKind::EventTrigger,
        ObjectKind::Database,
        ObjectKind::DbUser,
        ObjectKind::DbRole,
        ObjectKind::LinkedServer,
        ObjectKind::Schema,
        ObjectKind::Login,
        ObjectKind::ServerRole,
        ObjectKind::Credential,
        ObjectKind::CryptoProvider,
        ObjectKind::ServerAudit,
        ObjectKind::AuditSpec,
        ObjectKind::BackupDevice,
        ObjectKind::Endpoint,
        ObjectKind::ServerTrigger,
        ObjectKind::Filegroup,
        ObjectKind::PartitionScheme,
        ObjectKind::PartitionFunction,
        ObjectKind::DbSnapshot,
    ];

    /// CLI 인자 · 설정용 코드.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            ObjectKind::Table => "table",
            ObjectKind::View => "view",
            ObjectKind::MaterializedView => "mview",
            ObjectKind::Procedure => "procedure",
            ObjectKind::Function => "function",
            ObjectKind::Package => "package",
            ObjectKind::PackageBody => "package_body",
            ObjectKind::Sequence => "sequence",
            ObjectKind::Trigger => "trigger",
            ObjectKind::Index => "index",
            ObjectKind::Synonym => "synonym",
            ObjectKind::Type => "type",
            ObjectKind::ExternalTable => "external_table",
            ObjectKind::ForeignTable => "foreign_table",
            ObjectKind::Aggregate => "aggregate",
            ObjectKind::Queue => "queue",
            ObjectKind::DbLink => "dblink",
            ObjectKind::JavaClass => "java",
            ObjectKind::Job => "job",
            ObjectKind::SchedulerJob => "scheduler_job",
            ObjectKind::SchedulerProgram => "scheduler_program",
            ObjectKind::SchemaTrigger => "schema_trigger",
            ObjectKind::Extension => "extension",
            ObjectKind::EventTrigger => "event_trigger",
            ObjectKind::Database => "database",
            ObjectKind::DbUser => "db_user",
            ObjectKind::DbRole => "db_role",
            ObjectKind::LinkedServer => "linked_server",
            ObjectKind::Schema => "schema",
            ObjectKind::Login => "login",
            ObjectKind::ServerRole => "server_role",
            ObjectKind::Credential => "credential",
            ObjectKind::CryptoProvider => "crypto_provider",
            ObjectKind::ServerAudit => "audit",
            ObjectKind::AuditSpec => "audit_spec",
            ObjectKind::BackupDevice => "backup_device",
            ObjectKind::Endpoint => "endpoint",
            ObjectKind::ServerTrigger => "server_trigger",
            ObjectKind::Filegroup => "filegroup",
            ObjectKind::PartitionScheme => "partition_scheme",
            ObjectKind::PartitionFunction => "partition_function",
            ObjectKind::DbSnapshot => "db_snapshot",
        }
    }

    /// 폴더 라벨(영어 · i18n은 호스트가 `Msg`로 덮는다).
    #[must_use]
    pub fn folder(self) -> &'static str {
        match self {
            ObjectKind::Table => "Tables",
            ObjectKind::View => "Views",
            ObjectKind::MaterializedView => "Materialized Views",
            ObjectKind::Procedure => "Procedures",
            ObjectKind::Function => "Functions",
            ObjectKind::Package => "Packages",
            ObjectKind::PackageBody => "Package Bodies",
            ObjectKind::Sequence => "Sequences",
            ObjectKind::Trigger => "Triggers",
            ObjectKind::Index => "Indexes",
            ObjectKind::Synonym => "Synonyms",
            ObjectKind::Type => "Types",
            ObjectKind::ExternalTable => "External Tables",
            ObjectKind::ForeignTable => "Foreign Tables",
            ObjectKind::Aggregate => "Aggregate Functions",
            ObjectKind::Queue => "Queues",
            ObjectKind::DbLink => "Database Links",
            ObjectKind::JavaClass => "Java",
            ObjectKind::Job => "Jobs",
            ObjectKind::SchedulerJob => "Scheduler Jobs",
            ObjectKind::SchedulerProgram => "Scheduler Programs",
            ObjectKind::SchemaTrigger => "Schema Triggers",
            ObjectKind::Extension => "Extensions",
            ObjectKind::EventTrigger => "Event Triggers",
            ObjectKind::Database => "Databases",
            ObjectKind::DbUser => "Users",
            ObjectKind::DbRole => "Roles",
            ObjectKind::LinkedServer => "Linked Servers",
            ObjectKind::Schema => "Schemas",
            ObjectKind::Login => "Logins",
            ObjectKind::ServerRole => "Server Roles",
            ObjectKind::Credential => "Credentials",
            ObjectKind::CryptoProvider => "Cryptographic Providers",
            ObjectKind::ServerAudit => "Audits",
            ObjectKind::AuditSpec => "Server Audit Specifications",
            ObjectKind::BackupDevice => "Backup Devices",
            ObjectKind::Endpoint => "Endpoints",
            ObjectKind::ServerTrigger => "Triggers",
            ObjectKind::Filegroup => "Filegroups",
            ObjectKind::PartitionScheme => "Partition Schemes",
            ObjectKind::PartitionFunction => "Partition Functions",
            ObjectKind::DbSnapshot => "Database Snapshots",
        }
    }

    /// 코드·별칭(`tables` · `procs` · `funcs` …) → 종류.
    #[must_use]
    pub fn parse(s: &str) -> Option<ObjectKind> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "table" | "tables" | "tab" => ObjectKind::Table,
            "view" | "views" => ObjectKind::View,
            "mview" | "mviews" | "materialized" | "matview" => ObjectKind::MaterializedView,
            "procedure" | "procedures" | "proc" | "procs" | "sp" => ObjectKind::Procedure,
            "function" | "functions" | "func" | "funcs" | "fn" => ObjectKind::Function,
            "package" | "packages" | "pkg" | "pkgs" => ObjectKind::Package,
            "package_body" | "package-body" | "body" | "bodies" | "pkgbody" => {
                ObjectKind::PackageBody
            }
            "sequence" | "sequences" | "seq" => ObjectKind::Sequence,
            "trigger" | "triggers" | "trg" => ObjectKind::Trigger,
            "index" | "indexes" | "idx" => ObjectKind::Index,
            "synonym" | "synonyms" | "syn" => ObjectKind::Synonym,
            "type" | "types" => ObjectKind::Type,
            "external_table" | "external_tables" | "external" => ObjectKind::ExternalTable,
            "foreign_table" | "foreign_tables" | "foreign" => ObjectKind::ForeignTable,
            "aggregate" | "aggregates" | "agg" => ObjectKind::Aggregate,
            "queue" | "queues" => ObjectKind::Queue,
            "dblink" | "dblinks" | "db_link" | "links" => ObjectKind::DbLink,
            "java" | "java_class" => ObjectKind::JavaClass,
            "job" | "jobs" => ObjectKind::Job,
            "scheduler_job" | "scheduler_jobs" | "sjobs" => ObjectKind::SchedulerJob,
            "scheduler_program" | "scheduler_programs" | "programs" => ObjectKind::SchedulerProgram,
            "schema_trigger" | "schema_triggers" => ObjectKind::SchemaTrigger,
            "extension" | "extensions" | "ext" => ObjectKind::Extension,
            "event_trigger" | "event_triggers" => ObjectKind::EventTrigger,
            "database" | "databases" | "db" | "dbs" => ObjectKind::Database,
            "user" | "users" | "db_user" | "db_users" => ObjectKind::DbUser,
            "role" | "roles" | "db_role" | "db_roles" => ObjectKind::DbRole,
            "linked_server" | "linked_servers" | "linked" | "lnk" => ObjectKind::LinkedServer,
            "schema" | "schemas" => ObjectKind::Schema,
            "login" | "logins" => ObjectKind::Login,
            "server_role" | "server_roles" => ObjectKind::ServerRole,
            "credential" | "credentials" => ObjectKind::Credential,
            "crypto_provider" | "crypto_providers" | "cryptographic_provider" => {
                ObjectKind::CryptoProvider
            }
            "audit" | "audits" | "server_audit" => ObjectKind::ServerAudit,
            "audit_spec" | "audit_specs" | "server_audit_specification" => ObjectKind::AuditSpec,
            "backup_device" | "backup_devices" => ObjectKind::BackupDevice,
            "endpoint" | "endpoints" => ObjectKind::Endpoint,
            "server_trigger" | "server_triggers" => ObjectKind::ServerTrigger,
            "filegroup" | "filegroups" => ObjectKind::Filegroup,
            "partition_scheme" | "partition_schemes" => ObjectKind::PartitionScheme,
            "partition_function" | "partition_functions" => ObjectKind::PartitionFunction,
            "db_snapshot" | "db_snapshots" | "database_snapshots" => ObjectKind::DbSnapshot,
            _ => return None,
        })
    }

    /// 소스(본문)를 가진 종류 — 편집기에서 열어 `CREATE OR REPLACE`로 다시 컴파일할 수 있는 것.
    #[must_use]
    pub fn has_source(self) -> bool {
        matches!(
            self,
            ObjectKind::View
                | ObjectKind::MaterializedView
                | ObjectKind::Procedure
                | ObjectKind::Function
                | ObjectKind::Package
                | ObjectKind::PackageBody
                | ObjectKind::Trigger
                | ObjectKind::Type
                | ObjectKind::SchemaTrigger
                | ObjectKind::EventTrigger
                | ObjectKind::LinkedServer
                | ObjectKind::ServerTrigger
        )
    }

    /// ★ 서버 수준 종류(10-01 ㉖ · SQL Server · 스키마·DB 없음 · 보안/서버 개체 묶음).
    #[must_use]
    pub fn is_server_level(self) -> bool {
        matches!(
            self,
            ObjectKind::LinkedServer
                | ObjectKind::Login
                | ObjectKind::ServerRole
                | ObjectKind::Credential
                | ObjectKind::CryptoProvider
                | ObjectKind::ServerAudit
                | ObjectKind::AuditSpec
                | ObjectKind::BackupDevice
                | ObjectKind::Endpoint
                | ObjectKind::ServerTrigger
                | ObjectKind::DbSnapshot
        )
    }

    /// 행 데이터를 가진 종류(`SELECT *` 템플릿 · 컬럼 폴더).
    #[must_use]
    pub fn is_relation(self) -> bool {
        matches!(
            self,
            ObjectKind::Table
                | ObjectKind::View
                | ObjectKind::MaterializedView
                | ObjectKind::ExternalTable
                | ObjectKind::ForeignTable
        )
    }

    /// 실행 가능한 루틴(CALL 생성 대상).
    #[must_use]
    pub fn is_routine(self) -> bool {
        matches!(
            self,
            ObjectKind::Procedure | ObjectKind::Function | ObjectKind::Aggregate
        )
    }
}

/// 오브젝트 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectInfo {
    /// ★ 소속 데이터베이스(101 · SQL Server Databases 층) — 빈 문자열 = 연결의 현재 DB(다른 방언은 늘 빈 문자열).
    pub db: String,
    pub schema: String,
    pub name: String,
    pub kind: ObjectKind,
    /// Oracle `VALID`/`INVALID` · 그 외 빈 문자열.
    pub status: String,
    /// 마지막 변경 시각(방언 표기 그대로 · 없으면 빈 문자열).
    pub modified: String,
    /// 부가(PG 함수의 인자 서명 · 시퀀스 현재값 …).
    pub extra: String,
}

/// 컬럼 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnInfo {
    pub name: String,
    /// 표시용 타입(`VARCHAR2(20)` · `numeric(10,2)` · `int`).
    pub data_type: String,
    pub nullable: bool,
    pub position: i64,
    pub default: String,
}

/// 컴파일 오류(Oracle `ALL_ERRORS`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError {
    pub line: i64,
    pub col: i64,
    pub text: String,
    /// `ERROR` · `WARNING`.
    pub severity: String,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}/{} {}: {}",
            self.line, self.col, self.severity, self.text
        )
    }
}

/// 서버 판 글이 MariaDB인가(`VERSION()` = `11.4.14-MariaDB-…` · 순수). MySQL과 방언은 같지만 시퀀스처럼 한쪽에만 있는 것을 가른다.
#[must_use]
pub fn is_mariadb(version: &str) -> bool {
    version.to_ascii_lowercase().contains("mariadb")
}

/// 서버 판까지 본 종류 목록(트리 폴더 순서 · 순수) — MariaDB만 시퀀스 폴더가 더해진다(T-525 · 12-08 · MySQL에는 시퀀스가 없어
/// 빈 폴더를 보이지 않는다). 그 밖은 [`kinds_for`] 그대로. 판을 모르면(빈 글) MySQL로 본다.
#[must_use]
pub fn kinds_for_server(dialect: Dialect, version: &str) -> &'static [ObjectKind] {
    use ObjectKind::*;
    if dialect == Dialect::Mysql && is_mariadb(version) {
        return &[Table, View, Sequence, Procedure, Function, Trigger];
    }
    kinds_for(dialect)
}

/// 방언이 가진 종류(트리 폴더 순서).
#[must_use]
pub fn kinds_for(dialect: Dialect) -> &'static [ObjectKind] {
    use ObjectKind::*;
    // ★ 순서·이름 = DBeaver 항해자(83 §1 · 09-25) — Package Bodies 폴더는 뗀다(D-202 · 본문은 패키지 노드의 소스/DDL).
    match dialect {
        Dialect::Oracle => &[
            Table,
            View,
            MaterializedView,
            Index,
            Sequence,
            Queue,
            Type,
            Package,
            Procedure,
            Function,
            Synonym,
            SchemaTrigger,
            Trigger,
            DbLink,
            JavaClass,
            Job,
            SchedulerJob,
            SchedulerProgram,
        ],
        Dialect::Mssql => &[
            Table,
            ExternalTable,
            View,
            Index,
            Procedure,
            Function,
            Sequence,
            Synonym,
            Trigger,
            Type,
        ],
        Dialect::Postgres => &[
            Table,
            ForeignTable,
            View,
            MaterializedView,
            Index,
            Procedure,
            Function,
            Aggregate,
            Sequence,
            Type,
        ],
        Dialect::Mysql => &[Table, View, Procedure, Function, Trigger],
        Dialect::Sqlite => &[Table, View, Index, Trigger],
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => &[Table, View],
        // ★ Db2(10-24 · D-359 · SYSCAT): 별칭 = Synonym · MQT = MaterializedView.
        Dialect::Db2 => &[
            Table,
            View,
            MaterializedView,
            Procedure,
            Function,
            Sequence,
            Trigger,
            Index,
            Synonym,
        ],
    }
}

/// DB 수준(스키마에 속하지 않는) 폴더 — 루트 아래 스키마 목록 뒤에 붙는다(83 §1 · `objects(s, "", kind)`).
#[must_use]
pub fn db_kinds_for(dialect: Dialect) -> &'static [ObjectKind] {
    match dialect {
        Dialect::Postgres => &[ObjectKind::Extension, ObjectKind::EventTrigger],
        _ => &[],
    }
}

/// ★ 이름 인덱스 한 줄(84 §2) — 탐색기 검색의 **선별** 단계 입력: 서버 전체 객체의 (스키마, 종류, 이름)만(상태·시각은 없다 · 가볍게).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEntry {
    pub schema: String,
    pub kind: ObjectKind,
    pub name: String,
    /// 부가(10-02 ㉜ · SQL Server 테이블 반환 함수 `IF`/`TF`/`FT` 코드 — L1 이름 층에서도 FROM 자리 테이블 함수 판정이 되게 · 그 밖 빈 값).
    pub extra: String,
}

/// ★ 서버 전체 이름 인덱스(84 §2 · 09-25) — `schemas`(보이는 스키마 · 비면 전부)의 트리 폴더 종류를 **왕복 한 번**으로 읽는다.
/// 반환 = (항목, 잘림) · `max` 줄에서 끊는다(0 = 무제한). 검색 판정(대소문자·단어·정규식)은 클라이언트가 하므로 여기는 LIKE가 없다.
pub fn name_index(
    s: &mut dyn Session,
    schemas: &[String],
    max: usize,
) -> Result<(Vec<NameEntry>, bool), DbError> {
    let dialect = s.dialect();
    let lim = if max == 0 { usize::MAX } else { max + 1 };
    let in_list = |col: &str| -> String {
        if schemas.is_empty() {
            String::new()
        } else {
            let l: Vec<String> = schemas.iter().map(|x| lit(x)).collect();
            format!(" AND {col} IN ({})", l.join(","))
        }
    };
    // 종류 문자 → ObjectKind(방언별 · 모르는 것은 버린다).
    let kinds = kinds_for(dialect);
    let rows: Vec<(String, String, String, String)> = match dialect {
        Dialect::Oracle => {
            // ★ 84 §2-1(09-25 실측 APPDB_SB 1,4xx 객체): `ALL_OBJECTS` 3.3 s(행마다 권한 판정) · `DBA_OBJECTS` 0.09 s · 자기 스키마 `USER_OBJECTS` 0.05 s.
            //   → DBA 뷰를 먼저(접근 불가 = 이 스레드에서 한 번만 시도 · 메타 스레드 = 세션 하나) → 자기 스키마는 USER_ → 그 밖 ALL_.
            //   DBA 뷰는 권한 없는 객체도 나오지만(1441 vs 1422) 완성 단계(전체 목록 = ALL_OBJECTS)의 디프가 걸러낸다 — 트리의 권한 반영 규칙은 그대로.
            let types: Vec<String> = kinds
                .iter()
                .map(|k| oracle_type(*k))
                .filter(|t| !t.is_empty())
                .map(lit)
                .collect();
            let top = if lim == usize::MAX {
                String::new()
            } else {
                format!(" AND ROWNUM <= {lim}")
            };
            let body = format!(
                "object_type IN ({}) AND object_name NOT LIKE 'BIN$%'{top}",
                types.join(",")
            );
            // ★ T-123(219차 · 11-01): `temporary`(Y = 전역 임시 테이블 · GTT)를 부가로 — INSERT가 세션 상태(PRESERVE ROWS)가 되는지 판정(52 §6-4).
            let to_rows = |rs: &ResultSet| -> Vec<(String, String, String, String)> {
                rs.rows
                    .iter()
                    .map(|r| {
                        let temp = if col(r, 3) == "Y" {
                            "TEMPORARY".to_string()
                        } else {
                            String::new()
                        };
                        (col(r, 0), col(r, 1), col(r, 2), temp)
                    })
                    .collect()
            };
            let mut rows: Option<Vec<(String, String, String, String)>> = None;
            if ORACLE_DBA_OK.with(|c| c.get() != Some(false)) {
                let sql = format!(
                    "SELECT owner, object_type, object_name, temporary FROM dba_objects WHERE {body}{}",
                    in_list("owner")
                );
                match query(s, &sql) {
                    Ok(rs) => {
                        ORACLE_DBA_OK.with(|c| c.set(Some(true)));
                        rows = Some(to_rows(&rs));
                    }
                    Err(_) => ORACLE_DBA_OK.with(|c| c.set(Some(false))),
                }
            }
            if rows.is_none() && schemas.len() == 1 {
                // 자기 스키마인가 — USER 한 번(권한 판정 없는 USER_OBJECTS로).
                let me = query(s, "SELECT USER FROM dual")
                    .ok()
                    .and_then(|rs| rs.rows.first().map(|r| col(r, 0)));
                if me
                    .as_deref()
                    .is_some_and(|u| u.eq_ignore_ascii_case(&schemas[0]))
                {
                    let sql = format!(
                        "SELECT {} AS owner, object_type, object_name, temporary FROM user_objects WHERE {body}",
                        lit(&schemas[0])
                    );
                    rows = Some(to_rows(&query(s, &sql)?));
                }
            }
            match rows {
                Some(r) => r,
                None => {
                    let sql = format!(
                        "SELECT owner, object_type, object_name, temporary FROM all_objects WHERE {body}{}",
                        in_list("owner")
                    );
                    to_rows(&query(s, &sql)?)
                }
            }
        }
        Dialect::Mssql => {
            let top = if lim == usize::MAX {
                String::new()
            } else {
                format!("TOP ({lim}) ")
            };
            let sql = format!(
                "SELECT {top}* FROM (SELECT s.name AS sc, o.type AS ty, o.name AS nm FROM sys.objects o JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE o.type IN ('U','V','P','PC','FN','IF','TF','AF','FS','FT','TR','TA','SO','SN'){sch} \
                 UNION ALL SELECT s.name, 'IX', i.name FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE i.index_id > 0 AND i.is_hypothetical = 0 AND i.name IS NOT NULL AND o.type IN ('U','V'){sch} \
                 UNION ALL SELECT s.name, 'TY', t.name FROM sys.types t JOIN sys.schemas s ON s.schema_id = t.schema_id WHERE t.is_user_defined = 1{sch}) x",
                sch = in_list("s.name")
            );
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| {
                    (
                        col(r, 0),
                        col(r, 1).trim().to_string(),
                        col(r, 2),
                        String::new(),
                    )
                })
                .collect()
        }
        Dialect::Postgres => {
            let top = if lim == usize::MAX {
                String::new()
            } else {
                format!(" LIMIT {lim}")
            };
            let sql = format!(
                "SELECT n.nspname, c.relkind::text, c.relname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind IN ('r','p','f','v','m','S','i','I'){sch} \
                 UNION ALL SELECT n.nspname, 'proc:' || p.prokind::text, p.proname FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE p.prokind IN ('p','f','a'){sch} \
                 UNION ALL SELECT n.nspname, 'type', t.typname FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace WHERE t.typtype IN ('c','e','d','r') AND NOT EXISTS (SELECT 1 FROM pg_class c WHERE c.reltype = t.oid AND c.relkind <> 'c'){sch}{top}",
                sch = in_list("n.nspname")
            );
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), String::new()))
                .collect()
        }
        // ★ Db2(10-24 · D-359): SYSCAT 다섯 뷰 합집합 · 종류 코드 = TABLES.type(T/V/S/A) · proc:P/F · TRIGGER · SEQUENCE · INDEX.
        Dialect::Db2 => {
            let top = if lim == usize::MAX {
                String::new()
            } else {
                format!(" FETCH FIRST {lim} ROWS ONLY")
            };
            let sql = format!(
                "SELECT * FROM (SELECT TRIM(tabschema) AS s, type AS k, TRIM(tabname) AS n FROM SYSCAT.TABLES WHERE type IN ('T','V','S','A'){a} \
                 UNION ALL SELECT TRIM(routineschema), 'proc:' || routinetype, TRIM(routinename) FROM SYSCAT.ROUTINES WHERE routinetype IN ('P','F') AND routinemodulename IS NULL{b} \
                 UNION ALL SELECT TRIM(trigschema), 'TRIGGER', TRIM(trigname) FROM SYSCAT.TRIGGERS WHERE 1 = 1{c} \
                 UNION ALL SELECT TRIM(seqschema), 'SEQUENCE', TRIM(seqname) FROM SYSCAT.SEQUENCES WHERE seqtype = 'S'{d} \
                 UNION ALL SELECT TRIM(indschema), 'INDEX', TRIM(indname) FROM SYSCAT.INDEXES WHERE 1 = 1{e}) x{top}",
                a = in_list("tabschema"),
                b = in_list("routineschema"),
                c = in_list("trigschema"),
                d = in_list("seqschema"),
                e = in_list("indschema")
            );
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), String::new()))
                .collect()
        }
        Dialect::Mysql => {
            let top = if lim == usize::MAX {
                String::new()
            } else {
                format!(" LIMIT {lim}")
            };
            let sql = format!(
                "SELECT table_schema, table_type, table_name FROM information_schema.tables WHERE table_type IN ('BASE TABLE','VIEW','SEQUENCE'){a} \
                 UNION ALL SELECT routine_schema, routine_type, routine_name FROM information_schema.routines WHERE routine_type IN ('PROCEDURE','FUNCTION'){b} \
                 UNION ALL SELECT trigger_schema, 'TRIGGER', trigger_name FROM information_schema.triggers WHERE 1 = 1{c}{top}",
                a = in_list("table_schema"),
                b = in_list("routine_schema"),
                c = in_list("trigger_schema")
            );
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), String::new()))
                .collect()
        }
        Dialect::Sqlite => {
            let top = if lim == usize::MAX {
                String::new()
            } else {
                format!(" LIMIT {lim}")
            };
            let sql = format!(
                "SELECT 'main', type, name FROM sqlite_master WHERE type IN ('table','view','index','trigger') AND name NOT LIKE 'sqlite_%'{top}"
            );
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), String::new()))
                .collect()
        }
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => {
            // ★ 드라이버 카탈로그(SQLTables)가 있으면 그것이 원천(스키마 라벨 규칙 = `odbc_schema_label`).
            if let Some(ts) = s.catalog_tables(None)? {
                ts.into_iter()
                    .filter(|t| {
                        schemas.is_empty()
                            || schemas.iter().any(|w| *w == odbc_schema_label(&t.schema))
                    })
                    .take(lim)
                    .map(|t| {
                        let ty = if t.kind.to_ascii_uppercase().contains("VIEW") {
                            "VIEW"
                        } else {
                            "BASE TABLE"
                        };
                        (
                            odbc_schema_label(&t.schema),
                            ty.to_string(),
                            t.name,
                            String::new(),
                        )
                    })
                    .collect()
            } else {
                let sql = format!(
                    "SELECT table_schema, table_type, table_name FROM information_schema.tables WHERE table_type IN ('BASE TABLE','VIEW'){}",
                    in_list("table_schema")
                );
                query(s, &sql)?
                    .rows
                    .iter()
                    .take(lim)
                    .map(|r| (col(r, 0), col(r, 1), col(r, 2), String::new()))
                    .collect()
            }
        }
    };
    let truncated = rows.len() >= lim && lim != usize::MAX;
    let mut out = Vec::with_capacity(rows.len().min(max.max(1)));
    for (schema, ty, name, hint) in rows
        .into_iter()
        .take(if truncated { max } else { usize::MAX })
    {
        let Some(kind) = index_kind(dialect, &ty) else {
            continue;
        };
        if !kinds.contains(&kind) {
            continue;
        }
        // 부가 = SQL Server 테이블 반환 함수 코드 · Oracle 임시 객체 `TEMPORARY`(T-123) · 그 밖 빈 값.
        let extra = if dialect == Dialect::Mssql && matches!(ty.as_str(), "IF" | "TF" | "FT") {
            ty
        } else {
            hint
        };
        out.push(NameEntry {
            schema,
            kind,
            name,
            extra,
        });
    }
    Ok((out, truncated))
}

thread_local! {
    /// Oracle `DBA_OBJECTS` 접근 가능 여부(이 스레드의 세션 · None = 아직 모름) — 실패는 한 번만 겪는다.
    static ORACLE_DBA_OK: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// 인덱스 질의의 종류 문자 → 트리 폴더 종류(방언별 · `objects()`와 같은 판정).
fn index_kind(dialect: Dialect, ty: &str) -> Option<ObjectKind> {
    use ObjectKind::*;
    Some(match dialect {
        Dialect::Oracle => match ty {
            // ★ T-209 구멍 1(12-29): 한 종류 문자를 두 폴더가 나눠 쓰는 둘은 **폴더 질의가 실제로 그 이름을 돌려주는 쪽**으로 —
            //   종전엔 `kinds_for` 순서의 첫 종류(SchemaTrigger · Job)로 가서, 폴더 완성 디프가 일치를 지웠다(검색 일치 0).
            //   `TRIGGER` = 대다수가 표·뷰 트리거(스키마·DB 트리거는 이름 인덱스로 가를 수 없다 — 그 폴더를 읽어야 검색된다) ·
            //   `JOB` = 스케줄러 작업(DBMS_JOB 작업은 `ALL_OBJECTS` 에 없다).
            "TRIGGER" => Trigger,
            "JOB" => SchedulerJob,
            _ => *kinds_for(dialect).iter().find(|k| oracle_type(**k) == ty)?,
        },
        Dialect::Mssql => match ty {
            "U" => Table,
            "V" => View,
            "P" | "PC" => Procedure,
            "FN" | "IF" | "TF" | "AF" | "FS" | "FT" => Function,
            "TR" | "TA" => Trigger,
            "SO" => Sequence,
            "SN" => Synonym,
            "IX" => Index,
            "TY" => Type,
            _ => return None,
        },
        Dialect::Postgres => match ty {
            "r" | "p" => Table,
            "f" => ForeignTable,
            "v" => View,
            "m" => MaterializedView,
            "S" => Sequence,
            "i" | "I" => Index,
            "proc:p" => Procedure,
            "proc:f" => Function,
            "proc:a" => Aggregate,
            "type" => Type,
            _ => return None,
        },
        Dialect::Db2 => match ty {
            "T" => Table,
            "V" => View,
            "S" => MaterializedView,
            "A" => Synonym,
            "proc:P" => Procedure,
            "proc:F" => Function,
            "TRIGGER" => Trigger,
            "SEQUENCE" => Sequence,
            "INDEX" => Index,
            _ => return None,
        },
        Dialect::Mysql => match ty {
            "BASE TABLE" => Table,
            "VIEW" => View,
            "PROCEDURE" => Procedure,
            "FUNCTION" => Function,
            "TRIGGER" => Trigger,
            // MariaDB만 낸다(MySQL에는 이 값이 없다).
            "SEQUENCE" => Sequence,
            _ => return None,
        },
        Dialect::Sqlite => match ty {
            "table" => Table,
            "view" => View,
            "index" => Index,
            "trigger" => Trigger,
            _ => return None,
        },
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => match ty {
            "BASE TABLE" => Table,
            "VIEW" => View,
            _ => return None,
        },
    })
}

pub mod detail;
pub use detail::{
    column_details, object_details, render_table, DetailSection, HeaderId, SectionId,
};
pub mod tree;
pub use tree::{
    member_object, member_sub_kinds, private_members, sub_items, sub_kinds, SubIcon, SubItem,
    SubKind, PRIVATE_MEMBER,
};
/// ★ 객체 찾기 창의 컬럼·소스 본문 검색(docs/113 §4 · 10-15).
pub mod find;
pub mod gen;
pub use gen::{gen_whats, generate, BindNote, GenOpts, GenSpec, GenWhat};

// ───────────────────────────────────────────── 공통 도우미

fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// 방언 식별자 인용.
#[must_use]
pub fn quote_ident(dialect: Dialect, name: &str) -> String {
    match dialect {
        Dialect::Mssql => format!("[{}]", name.replace(']', "]]")),
        Dialect::Mysql => format!("`{}`", name.replace('`', "``")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

/// `schema.name`(둘 다 인용).
#[must_use]
pub fn qualified(dialect: Dialect, schema: &str, name: &str) -> String {
    if schema.is_empty() {
        quote_ident(dialect, name)
    } else {
        format!(
            "{}.{}",
            quote_ident(dialect, schema),
            quote_ident(dialect, name)
        )
    }
}

fn query(s: &mut dyn Session, sql: &str) -> Result<ResultSet, DbError> {
    let r = s.execute(&ExecRequest {
        sql: sql.to_string(),
        params: vec![],
    })?;
    // 메타 질의는 추가 페치를 안 한다 — 드라이버가 상한에서 커서를 열어 뒀으면 바로 닫는다(핸들 누수 방지 · T-48a).
    if let Some(h) = r.pending {
        let _ = s.close_cursor(h);
    }
    Ok(r.result_sets.into_iter().next().unwrap_or_default())
}

fn cell_str(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Str(s) | Value::Decimal(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
        Value::Cursor(_) => String::new(),
    }
}

fn cell_i64(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::Float(f) => *f as i64,
        Value::Str(s) | Value::Decimal(s) => s.trim().parse().unwrap_or(0),
        Value::Bool(b) => i64::from(*b),
        _ => 0,
    }
}

fn col(row: &[Value], i: usize) -> String {
    row.get(i).map(cell_str).unwrap_or_default()
}

fn truthy(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_uppercase().as_str(),
        "Y" | "YES" | "TRUE" | "T" | "1"
    )
}

// ───────────────────────────────────────────── 스키마

/// 스키마(소유자) 목록.
pub fn schemas(s: &mut dyn Session) -> Result<Vec<String>, DbError> {
    schemas_opt(s, SchemaOpts::default())
}

/// 스키마 목록 옵션(사용자 09-25 · DBeaver 대조): 시스템 스키마 표시(기본 숨김) · 빈 스키마 숨김(기본 표시 = DBeaver 기본).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SchemaOpts {
    /// Oracle `SYSTEM_SCHEMAS`(DBeaver `OracleConstants`) · SQL Server `sys`/`INFORMATION_SCHEMA`/`guest` · PG `pg_*`/`information_schema` ·
    /// MySQL `mysql`/`sys`/`information_schema`/`performance_schema`.
    pub show_system: bool,
    /// 객체가 하나도 없는 스키마를 뺀다(DBeaver "Hide empty schemas" · Oracle `OWNER FROM ALL_OBJECTS`).
    pub hide_empty: bool,
}

/// DBeaver `OracleConstants.SYSTEM_SCHEMAS`(09-25 원격 대조) — 기본 숨김.
pub const ORACLE_SYSTEM_SCHEMAS: &[&str] = &[
    // 12c+ 유지 계정(ORACLE_MAINTAINED · 10-15 객체 찾기 V1 ② = GSMADMIN_INTERNAL 등이 사용자 스키마로 셈).
    "ANONYMOUS",
    "APEX_PUBLIC_USER",
    "APPQOSSYS",
    "AUDSYS",
    "DBSFWUSER",
    "DIP",
    "DVF",
    "DVSYS",
    "FLOWS_FILES",
    "GGSYS",
    "GSMADMIN_INTERNAL",
    "GSMCATUSER",
    "GSMROOTUSER",
    "GSMUSER",
    "LBACSYS",
    "OJVMSYS",
    "REMOTE_SCHEDULER_AGENT",
    "SPATIAL_CSW_ADMIN_USR",
    "SPATIAL_WFS_ADMIN_USR",
    "SYS$UMF",
    "SYSBACKUP",
    "SYSDG",
    "SYSKM",
    "SYSRAC",
    "WKPROXY",
    "WKSYS",
    "XS$NULL",
    "CTXSYS",
    "DBSNMP",
    "DMSYS",
    "EXFSYS",
    "IX",
    "MDDATA",
    "MDSYS",
    "MGMT_VIEW",
    "OLAPSYS",
    "ORDPLUGINS",
    "ORDSYS",
    "ORDDATA",
    "SI_INFORMTN_SCHEMA",
    "OWBSYS",
    "OWBSYS_AUDIT",
    "OUTLN",
    "ORACLE_OCM",
    "SYS",
    "SYSMAN",
    "SYSTEM",
    "TSMSYS",
    "WMSYS",
    "XDB",
];

pub fn schemas_opt(s: &mut dyn Session, o: SchemaOpts) -> Result<Vec<String>, DbError> {
    let sql = match s.dialect() {
        Dialect::Oracle => {
            let mut w: Vec<String> = Vec::new();
            if !o.show_system {
                let list: Vec<String> = ORACLE_SYSTEM_SCHEMAS.iter().map(|n| lit(n)).collect();
                w.push(format!("username NOT IN ({})", list.join(",")));
            }
            if o.hide_empty {
                w.push("username IN (SELECT DISTINCT owner FROM all_objects)".into());
            }
            let wh = if w.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", w.join(" AND "))
            };
            format!("SELECT username FROM all_users{wh} ORDER BY username")
        }
        Dialect::Mssql => {
            let mut w: Vec<String> = vec!["s.schema_id < 16384".into()];
            if !o.show_system {
                w.push("s.name NOT IN ('sys','INFORMATION_SCHEMA','guest')".into());
            }
            if o.hide_empty {
                w.push(
                    "EXISTS (SELECT 1 FROM sys.objects ob WHERE ob.schema_id = s.schema_id)".into(),
                );
            }
            format!(
                "SELECT s.name FROM sys.schemas s WHERE {} ORDER BY s.name",
                w.join(" AND ")
            )
        }
        Dialect::Postgres => {
            let mut w: Vec<String> = Vec::new();
            if !o.show_system {
                w.push("n.nspname NOT LIKE 'pg\\_%' AND n.nspname <> 'information_schema'".into());
            }
            if o.hide_empty {
                w.push("EXISTS (SELECT 1 FROM pg_class c WHERE c.relnamespace = n.oid)".into());
            }
            let wh = if w.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", w.join(" AND "))
            };
            format!("SELECT n.nspname FROM pg_namespace n{wh} ORDER BY n.nspname")
        }
        // ★ Db2(10-24): SYSCAT.SCHEMATA · 시스템 = SYS*·NULLID·SQLJ.
        Dialect::Db2 => {
            let mut w: Vec<String> = Vec::new();
            if !o.show_system {
                w.push("schemaname NOT LIKE 'SYS%' AND schemaname NOT IN ('NULLID','SQLJ')".into());
            }
            if o.hide_empty {
                w.push("schemaname IN (SELECT DISTINCT tabschema FROM SYSCAT.TABLES)".into());
            }
            let wh = if w.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", w.join(" AND "))
            };
            format!("SELECT TRIM(schemaname) FROM SYSCAT.SCHEMATA{wh} ORDER BY 1")
        }
        Dialect::Mysql => {
            let mut w: Vec<String> = Vec::new();
            if !o.show_system {
                w.push(
                    "schema_name NOT IN ('mysql','sys','information_schema','performance_schema')"
                        .into(),
                );
            }
            if o.hide_empty {
                w.push(
                    "schema_name IN (SELECT DISTINCT table_schema FROM information_schema.tables)"
                        .into(),
                );
            }
            let wh = if w.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", w.join(" AND "))
            };
            format!("SELECT schema_name FROM information_schema.schemata{wh} ORDER BY schema_name")
        }
        Dialect::Sqlite => return Ok(vec!["main".into()]),
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => {
            // ★ 드라이버 카탈로그(SQLTables · T-383 2차): Access·Excel처럼 information_schema가 없는 곳 → 없으면 일반 SQL.
            if let Some(ts) = s.catalog_tables(None)? {
                let mut v: Vec<String> = ts.iter().map(|t| odbc_schema_label(&t.schema)).collect();
                v.sort();
                v.dedup();
                return Ok(v);
            }
            "SELECT DISTINCT table_schema FROM information_schema.tables ORDER BY 1".to_string()
        }
    };
    let rs = query(s, &sql)?;
    Ok(rs.rows.iter().map(|r| col(r, 0)).collect())
}

/// ★ ODBC(T-383 2차): 스키마가 없는 드라이버(Access · Excel)는 빈 문자열 → 탐색기 라벨 [`ODBC_NO_SCHEMA`] · 되돌릴 때 빈 문자열.
/// ★ Db2 막힘 조회(docs/56 · 협업 조사 10-26 · 9.7 FP1~12.1 공통 2인자 호출): `{sid}` = `MON_GET_APPLICATION_HANDLE()` 값 · 한 열
/// "대기 핸들 사용자 프로그램 N s"(다른 방언 `blockers_sql`과 같은 꼴) · 권한 = EXECUTE/DATAACCESS(없으면 −551 → 그 세션에서 기능 끔).
pub const DB2_BLOCKERS_SQL: &str = "SELECT TRIM(CHAR(w.REQ_APPLICATION_HANDLE)) || ' ' || COALESCE(c.SESSION_AUTH_ID, '?') || ' ' || COALESCE(c.APPLICATION_NAME, '') || ' ' || TRIM(CHAR(TIMESTAMPDIFF(2, CHAR(CURRENT TIMESTAMP - w.LOCK_WAIT_START_TIME)))) || 's' FROM TABLE(SYSPROC.MON_GET_APPL_LOCKWAIT(NULL, -2)) w LEFT JOIN TABLE(SYSPROC.MON_GET_CONNECTION(NULL, -2)) c ON c.APPLICATION_HANDLE = w.REQ_APPLICATION_HANDLE AND c.MEMBER = w.REQ_MEMBER WHERE w.HLD_APPLICATION_HANDLE = {sid}";

pub const ODBC_NO_SCHEMA: &str = "(default)";

#[must_use]
pub fn odbc_schema_label(schema: &str) -> String {
    if schema.trim().is_empty() {
        ODBC_NO_SCHEMA.to_string()
    } else {
        schema.to_string()
    }
}

#[must_use]
pub fn odbc_schema_arg(label: &str) -> &str {
    if label == ODBC_NO_SCHEMA {
        ""
    } else {
        label
    }
}

/// ★ ODBC 컬럼 타입 표시(`SQLColumns`): 이름 + 크기(문자·이진·소수만 · 정수·날짜·불리언은 이름만) · 소수는 `(p,s)`.
#[must_use]
pub fn odbc_type_label(c: &nsql_core::CatalogColumn) -> String {
    let up = c.type_name.to_ascii_uppercase();
    let whole = matches!(
        up.as_str(),
        "INT"
            | "INTEGER"
            | "BIGINT"
            | "SMALLINT"
            | "TINYINT"
            | "BIT"
            | "BOOLEAN"
            | "DATE"
            | "TIME"
            | "DATETIME"
            | "DATETIME2"
            | "TIMESTAMP"
            | "FLOAT"
            | "REAL"
            | "DOUBLE"
            | "DOUBLE PRECISION"
            | "TEXT"
            | "NTEXT"
            | "IMAGE"
            | "LONGTEXT"
            | "COUNTER"
            | "LONGBINARY"
            | "LONGCHAR"
    );
    match (c.size, c.decimal_digits) {
        _ if whole || c.type_name.contains('(') => c.type_name.clone(),
        (Some(p), Some(d)) if d > 0 && (up.contains("DEC") || up.contains("NUM")) => {
            format!("{}({p},{d})", c.type_name)
        }
        (Some(n), _) if n > 0 && n < 1_000_000 => format!("{}({n})", c.type_name),
        _ => c.type_name.clone(),
    }
}

/// ★ 서버 한 줄 정보(101 §2 · D-253 · 접속 직후 1회): 버전 · 로그인 · 현재 DB · 에디션(없으면 빈 문자열).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerInfo {
    pub version: String,
    pub login: String,
    pub current_db: String,
    pub edition: String,
}

pub fn server_info(s: &mut dyn Session) -> Result<ServerInfo, DbError> {
    let sql = match s.dialect() {
        Dialect::Mssql => "SELECT CONVERT(varchar(64), SERVERPROPERTY('ProductVersion')), SUSER_SNAME(), DB_NAME(), CONVERT(varchar(128), SERVERPROPERTY('Edition'))",
        Dialect::Oracle => "SELECT (SELECT version FROM product_component_version WHERE product LIKE 'Oracle%' AND ROWNUM = 1), SYS_CONTEXT('USERENV','SESSION_USER'), SYS_CONTEXT('USERENV','DB_NAME'), '' FROM dual",
        Dialect::Postgres => "SELECT current_setting('server_version'), current_user, current_database(), ''",
        Dialect::Mysql => "SELECT VERSION(), CURRENT_USER(), IFNULL(DATABASE(), ''), ''",
        // Db2(10-24): 서비스 수준 · 접속 사용자 · 서버(DB) 이름 · 픽스팩.
        Dialect::Db2 => "SELECT TRIM(service_level), TRIM(CURRENT USER), TRIM(CURRENT SERVER), 'FP' || TRIM(CHAR(fixpack_num)) FROM SYSIBMADM.ENV_INST_INFO",
        Dialect::Sqlite => "SELECT sqlite_version(), '', 'main', ''",
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => return Ok(ServerInfo::default()),
    };
    let rs = query(s, sql)?;
    let r = rs.rows.first();
    Ok(ServerInfo {
        version: r.map(|r| col(r, 0)).unwrap_or_default(),
        login: r.map(|r| col(r, 1)).unwrap_or_default(),
        current_db: r.map(|r| col(r, 2)).unwrap_or_default(),
        edition: r.map(|r| col(r, 3)).unwrap_or_default(),
    })
}

/// ★ `USE 이름` 문장의 DB 이름(SQL Server·MySQL · 101 §3 · 순수): `USE [x]` · `USE "x"` · `USE x;` · 뒤 `GO`는 무시 · 아니면 `None`.
#[must_use]
pub fn use_db_name(sql: &str) -> Option<String> {
    let t = sql.trim_start().trim_start_matches('\u{feff}');
    let mut it = t.split_whitespace();
    if !it.next()?.eq_ignore_ascii_case("USE") {
        return None;
    }
    let raw = it.next()?.trim_end_matches(';');
    let name = raw
        .trim_start_matches(['[', '"', '`'])
        .trim_end_matches([']', '"', '`', ';']);
    (!name.is_empty() && !name.eq_ignore_ascii_case("GO")).then(|| name.to_string())
}

/// PG 함수/프로시저 소스 본문 합치기(순수 · 108 #16): `(정의, 서명)` 목록 → 하나면 그대로 · 둘 이상이면 `-- overload k/n: 이름(서명)`
/// 머리 주석 + 빈 줄로 가른다 · 비면 `None`. 각 정의 끝은 `;` 하나.
fn pg_overloads_text(name: &str, bodies: &[(String, String)]) -> Option<String> {
    match bodies {
        [] => None,
        [(body, _)] => Some(format!("{};\n", body.trim_end().trim_end_matches(';'))),
        many => {
            let n = many.len();
            let mut out = String::new();
            for (k, (body, sig)) in many.iter().enumerate() {
                out.push_str(&format!(
                    "-- overload {}/{n}: {name}({})\n{};\n\n",
                    k + 1,
                    sig.trim(),
                    body.trim_end().trim_end_matches(';')
                ));
            }
            Some(out.trim_end().to_string() + "\n")
        }
    }
}

/// `search_path` 목록에서 첫 실제 스키마(`"$user"`·빈 항목은 건너뜀 · 인용 부호 제거).
fn first_schema<'a>(
    names: impl Iterator<Item = &'a str>,
    unq: &dyn Fn(&str) -> String,
) -> Option<String> {
    names
        .map(|n| unq(n.split_whitespace().next().unwrap_or("")))
        .find(|n| !n.is_empty() && !n.starts_with('$'))
}

/// ★ 세션 작업 단위를 바꾸는 문장의 **대상 이름**(10-01 ⑮ · 순수): SQL Server·MySQL `USE x` · Oracle `ALTER SESSION SET CURRENT_SCHEMA = x` ·
/// PostgreSQL `SET search_path TO x[, …]`(첫 스키마). 데이터 변경이 아니므로 운영 2단 확인 대상이 아니다. 아니면 `None`.
#[must_use]
pub fn context_switch_name(dialect: Dialect, sql: &str) -> Option<String> {
    let unq = |raw: &str| {
        raw.trim_end_matches(';')
            .trim_start_matches(['[', '"', '`', '\''])
            .trim_end_matches([']', '"', '`', '\'', ';', ','])
            .to_string()
    };
    let t = sql.trim_start().trim_start_matches('\u{feff}');
    let w: Vec<&str> = t.split_whitespace().collect();
    match dialect {
        Dialect::Mssql | Dialect::Mysql => use_db_name(sql),
        // Db2(10-24): `SET [CURRENT] SCHEMA [=] x`.
        Dialect::Db2 => {
            if w.len() >= 3 && w[0].eq_ignore_ascii_case("SET") {
                let i = if w[1].eq_ignore_ascii_case("CURRENT") {
                    2
                } else {
                    1
                };
                if w.get(i).is_some_and(|k| k.eq_ignore_ascii_case("SCHEMA")) {
                    let rest = w[i + 1..].join(" ");
                    let name = unq(rest.trim_start_matches('=').split_whitespace().next()?);
                    return (!name.is_empty()).then_some(name);
                }
            }
            None
        }
        Dialect::Oracle => {
            // ALTER SESSION SET CURRENT_SCHEMA = x  (`=`가 붙어 있을 수도)
            if w.len() >= 4
                && w[0].eq_ignore_ascii_case("ALTER")
                && w[1].eq_ignore_ascii_case("SESSION")
                && w[2].eq_ignore_ascii_case("SET")
            {
                let rest = w[3..].join(" ");
                let (k, v) = rest.split_once('=')?;
                if !k.trim().eq_ignore_ascii_case("CURRENT_SCHEMA") {
                    return None;
                }
                let name = unq(v.split_whitespace().next()?);
                return (!name.is_empty()).then_some(name);
            }
            None
        }
        // ★ T-327 ⑤ #24(11-06): `SET [SESSION|LOCAL] search_path [TO|=] a, b` · `SET [SESSION|LOCAL] SCHEMA 'a'` · 공백 없는
        //   `search_path='a'` · 작은따옴표 · `"$user"`는 건너뛰고 첫 실제 스키마(종전엔 `SET search_path` 뒤 첫 낱말만 · `$user`를 이름으로).
        //   `LOCAL`은 트랜잭션 범위지만 호스트 표시용 이름이라 같이 따라간다.
        Dialect::Postgres => {
            if !w.first().is_some_and(|k| k.eq_ignore_ascii_case("SET")) {
                return None;
            }
            let mut i = 1;
            if w.get(i).is_some_and(|k| {
                k.eq_ignore_ascii_case("SESSION") || k.eq_ignore_ascii_case("LOCAL")
            }) {
                i += 1;
            }
            let joined = w.get(i..)?.join(" ");
            let key_end = joined
                .find(|c: char| c == '=' || c.is_whitespace())
                .unwrap_or(joined.len());
            let (key, val) = joined.split_at(key_end);
            let val = val.trim_start_matches(|c: char| c == '=' || c.is_whitespace());
            if key.eq_ignore_ascii_case("search_path") {
                let mut parts = val.split(',').map(str::trim).peekable();
                if let Some(first) = parts.peek() {
                    if let Some(rest) = first
                        .get(..2)
                        .filter(|p| p.eq_ignore_ascii_case("TO"))
                        .and_then(|_| first.get(2..))
                        .filter(|r| r.starts_with(char::is_whitespace) || r.starts_with('='))
                    {
                        let rest = rest
                            .trim_start_matches(|c: char| c == '=' || c.is_whitespace())
                            .to_string();
                        let mut names: Vec<String> = vec![rest];
                        parts.next();
                        names.extend(parts.map(str::to_string));
                        return first_schema(names.iter().map(String::as_str), &unq);
                    }
                }
                return first_schema(parts, &unq);
            }
            if key.eq_ignore_ascii_case("SCHEMA") {
                let name = unq(val.split_whitespace().next()?);
                return (!name.is_empty()).then_some(name);
            }
            None
        }
        Dialect::Sqlite
        | Dialect::Odbc
        | Dialect::Duckdb
        | Dialect::Clickhouse
        | Dialect::Access => None,
    }
}

/// 현재 스키마(접속 사용자의 기본).
pub fn current_schema(s: &mut dyn Session) -> Result<String, DbError> {
    let sql = match s.dialect() {
        Dialect::Oracle => "SELECT SYS_CONTEXT('USERENV','CURRENT_SCHEMA') FROM dual",
        Dialect::Mssql => "SELECT SCHEMA_NAME()",
        Dialect::Postgres => "SELECT current_schema()",
        Dialect::Mysql => "SELECT DATABASE()",
        Dialect::Db2 => "VALUES TRIM(CURRENT SCHEMA)",
        Dialect::Sqlite => return Ok("main".into()),
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => {
            return Ok(String::new())
        }
    };
    let rs = query(s, sql)?;
    Ok(rs.rows.first().map(|r| col(r, 0)).unwrap_or_default())
}

/// 사전 버킷에 올리는 SYS 패키지 이름의 상한(T-257 · 19c 실측 SYS 패키지는 천 개 안팎 — 넉넉히).
pub const DICT_PACKAGE_MAX: usize = 5000;

/// Oracle 사전 버킷(순수 — 질의는 `q`가 한다 · 시험은 가짜 `q`로).
/// ① `ALL_OBJECTS`(owner SYS · VIEW · `ALL_`/`DBA_`/`USER_`/`CDB_`) ② `V$FIXED_TABLE`(`V$`/`GV$` · 권한 없으면 건너뜀) ③ `DUAL`
/// ④ ★ T-257: SYS **패키지** 이름(kind = Package · Ctrl 링크가 정적 표 22개 밖의 `DBMS_*`·`UTL_*`도 알아보게) — 같은 요청 안의 질의
///    하나 · 실패(권한 없음 등)는 조용히 0개(①~③은 그대로 성공) · 상한 [`DICT_PACKAGE_MAX`].
fn oracle_dictionary(
    q: &mut dyn FnMut(&str) -> Result<Vec<String>, DbError>,
) -> Result<Vec<ObjectInfo>, DbError> {
    let mut out = oracle_dict_views(q)?;
    out.extend(oracle_dict_packages(q));
    Ok(out)
}

fn dict_obj(kind: ObjectKind) -> impl Fn(String) -> ObjectInfo {
    move |name: String| ObjectInfo {
        db: String::new(),
        schema: DICT_SCHEMA.into(),
        name,
        kind,
        status: String::new(),
        modified: String::new(),
        extra: String::new(),
    }
}

/// 사전 버킷의 **뷰 쪽**(①~③ · T-595 요청 나누기 12-31): 계정에 따라 패키지 질의가 수십 초라(19c 실측 46 s) 따로 청한다.
fn oracle_dict_views(
    q: &mut dyn FnMut(&str) -> Result<Vec<String>, DbError>,
) -> Result<Vec<ObjectInfo>, DbError> {
    let mk = dict_obj;
    // ★ 09-24 실측(APPDB 19c): `ALL_VIEWS` + LIKE 4개 = **121 s**(앱 로그 `[meta] dictionary`) ↔ `ALL_OBJECTS`(owner SYS · VIEW · LIKE)
    //   3,078행 ≈ 0.1 s · `V$FIXED_TABLE` 1,518행 ≈ 0.1 s → 그것으로. 둘 다 접근 가능한 것만 보인다(권한 반영 유지).
    //   `ALL_SYNONYMS`는 수 초라 쓰지 않는다(09-23 — 메타 워커 큐를 막아 컬럼 로딩이 늦어졌다).
    let mut out: Vec<ObjectInfo> = q("SELECT object_name FROM all_objects WHERE owner = 'SYS' AND object_type = 'VIEW' AND (object_name LIKE 'ALL\\_%' ESCAPE '\\' OR object_name LIKE 'DBA\\_%' ESCAPE '\\' OR object_name LIKE 'USER\\_%' ESCAPE '\\' OR object_name LIKE 'CDB\\_%' ESCAPE '\\') ORDER BY object_name")?
        .into_iter()
        .filter(|n| !n.is_empty())
        .map(mk(ObjectKind::View))
        .collect();
    // V$/GV$ 이름 — SELECT ANY DICTIONARY·SELECT_CATALOG_ROLE이 없으면 실패 = 그 계정은 V$도 못 읽는다 → 건너뜀.
    if let Ok(names) = q(
        "SELECT name FROM v$fixed_table WHERE name LIKE 'V$%' OR name LIKE 'GV$%' ORDER BY name",
    ) {
        out.extend(
            names
                .into_iter()
                .filter(|n| !n.is_empty())
                .map(mk(ObjectKind::View)),
        );
    }
    // `DUAL`(SYS 테이블 · 위 LIKE에 안 걸림) — 사전 버킷이 읽히면 정적 표가 숨으므로 여기 넣는다(09-24 4-DBMS 검토).
    out.push(mk(ObjectKind::View)("DUAL".to_string()));
    Ok(out)
}

/// 사전 버킷의 **패키지 쪽**(④) — 실패(권한 없음 등)는 조용히 0개.
fn oracle_dict_packages(
    q: &mut dyn FnMut(&str) -> Result<Vec<String>, DbError>,
) -> Vec<ObjectInfo> {
    q(ORACLE_DICT_PACKAGES_SQL)
        .map(|names| {
            names
                .into_iter()
                .filter(|n| !n.is_empty())
                .take(DICT_PACKAGE_MAX)
                .map(dict_obj(ObjectKind::Package))
                .collect()
        })
        .unwrap_or_default()
}

/// 사전 요청의 조각(T-595 · 12-31): 뷰와 패키지를 따로 청해, 느린 쪽이 다른 쪽과 그 사이의 다른 메타 요청을 막지 않게 한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DictPart {
    /// 사전 뷰(완성 후보의 원천) — 모든 방언.
    Views,
    /// SYS 패키지 이름(Ctrl 링크 판정) — Oracle 만 · 그 밖은 빈 목록.
    Packages,
}

/// [`dictionary`] 를 조각으로(Oracle 만 실제로 갈린다 · 그 밖의 방언은 뷰 = 전부 · 패키지 = 빈 목록).
pub fn dictionary_part(s: &mut dyn Session, part: DictPart) -> Result<Vec<ObjectInfo>, DbError> {
    match (s.dialect(), part) {
        (Dialect::Oracle, DictPart::Views) => oracle_dict_views(&mut oracle_timed(s)),
        (Dialect::Oracle, DictPart::Packages) => Ok(oracle_dict_packages(&mut oracle_timed(s))),
        (_, DictPart::Views) => dictionary(s),
        (_, DictPart::Packages) => Ok(Vec::new()),
    }
}

/// Oracle 사전 질의 실행기 — 질의마다 걸린 시간을 남긴다(300 ms 이상만 · T-594 — 어느 질의가 느린지 보려고).
fn oracle_timed(s: &mut dyn Session) -> impl FnMut(&str) -> Result<Vec<String>, DbError> + '_ {
    move |sql| {
        let t0 = std::time::Instant::now();
        let r = query(s, sql);
        let ms = t0.elapsed().as_millis();
        if ms >= 300 {
            let what = if sql.contains("v$fixed_table") {
                "v$fixed_table"
            } else if sql.contains("'PACKAGE'") {
                "sys packages"
            } else {
                "sys views"
            };
            let rows = r.as_ref().map_or(0, |x| x.rows.len());
            eprintln!(
                "[meta] dictionary query ({what}) took {ms} ms · rows {rows} · ok {}",
                r.is_ok()
            );
        }
        Ok(r?.rows.iter().map(|r| col(r, 0)).collect::<Vec<String>>())
    }
}

/// SYS 패키지 이름(접근 가능한 것만 = `ALL_OBJECTS` · 상한은 서버에서도 건다).
const ORACLE_DICT_PACKAGES_SQL: &str = "SELECT object_name FROM (SELECT object_name FROM all_objects WHERE owner = 'SYS' AND object_type = 'PACKAGE' ORDER BY object_name) WHERE ROWNUM <= 5000";

/// 사전 뷰 버킷의 가짜 스키마 이름(메타 저장소 열쇠 · 자동 완성 전용 · docs/76 §8).
pub const DICT_SCHEMA: &str = "$dict";

/// ★ 접속 계정이 **지금 권한으로 읽을 수 있는** 사전 뷰(사용자 09-23 "권한에 맞춰 ALL_/DBA_ 등 · 다른 DBMS도 같은 개념").
/// 정적 표(nsql-script `builtins::system_objects`)는 접속 전 폴백이고, 접속 뒤에는 이 결과가 후보의 원천이다.
/// - Oracle: `ALL_VIEWS`(접근 가능한 뷰만 — `DBA_*`는 SELECT ANY DICTIONARY·SELECT_CATALOG_ROLE이 있을 때만 보인다)
///   + PUBLIC 시노님 `V$`/`GV$`(`ALL_SYNONYMS`도 접근 가능한 것만).
/// - PostgreSQL: `pg_catalog`·`information_schema`에서 `has_table_privilege(SELECT)`인 것.
/// - SQL Server: `sys`·`INFORMATION_SCHEMA`의 뷰·테이블·테이블 값 함수(메타데이터 가시성 규칙이 거른다).
/// - MySQL: `information_schema.tables`의 시스템 스키마(권한 있는 것만 보인다).
/// - SQLite: 내장 표(권한 개념 없음). ODBC: 없음.
///
/// 이름은 Oracle만 맨이름(`ALL_TABLES`) · 그 밖은 `스키마.이름`(FROM 뒤에 그대로 쓰는 꼴).
pub fn dictionary(s: &mut dyn Session) -> Result<Vec<ObjectInfo>, DbError> {
    let mk = |name: String| ObjectInfo {
        db: String::new(),
        schema: DICT_SCHEMA.into(),
        name,
        kind: ObjectKind::View,
        status: String::new(),
        modified: String::new(),
        extra: String::new(),
    };
    // Oracle은 질의 둘로(09-23 실측: `ALL_SYNONYMS`가 수 초 — 메타 워커 큐를 막아 컬럼 로딩이 늦어졌다): ① `ALL_VIEWS`(접근 가능한
    //   사전 뷰만) ② `V$FIXED_TABLE`(V$/GV$ 이름 · SELECT ANY DICTIONARY·SELECT_CATALOG_ROLE이 없으면 실패 = 그 계정은 V$도 못 읽는다 → 건너뜀).
    if s.dialect() == Dialect::Oracle {
        return oracle_dictionary(&mut oracle_timed(s));
    }
    let sql = match s.dialect() {
        Dialect::Oracle => unreachable!(),
        Dialect::Mssql => "SELECT s.name + '.' + o.name FROM sys.all_objects o JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE s.name IN ('sys','INFORMATION_SCHEMA') AND o.type IN ('V','U','S','IF','TF') ORDER BY 1",
        Dialect::Postgres => "SELECT n.nspname || '.' || c.relname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname IN ('pg_catalog','information_schema') AND c.relkind IN ('r','v') AND has_table_privilege(c.oid, 'SELECT') ORDER BY 1",
        Dialect::Mysql => "SELECT CONCAT(table_schema, '.', table_name) FROM information_schema.tables WHERE table_schema IN ('information_schema','performance_schema','mysql','sys') ORDER BY 1",
        Dialect::Db2 => "SELECT TRIM(tabschema) || '.' || TRIM(tabname) FROM SYSCAT.TABLES WHERE tabschema IN ('SYSCAT','SYSIBMADM','SYSSTAT') ORDER BY 1",
        Dialect::Sqlite => {
            return Ok([
                "sqlite_master",
                "sqlite_schema",
                "sqlite_temp_master",
                "sqlite_temp_schema",
                "sqlite_sequence",
                "sqlite_stat1",
                "sqlite_stat4",
            ]
            .iter()
            .map(|n| mk((*n).to_string()))
            .collect());
        }
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => return Ok(Vec::new()),
    };
    let rs = query(s, sql)?;
    Ok(rs
        .rows
        .iter()
        .map(|r| col(r, 0))
        .filter(|n| !n.is_empty())
        .map(mk)
        .collect())
}

// ───────────────────────────────────────────── 키(PK · 유니크)

/// (종류 'P'/'U', 이름, 컬럼) 행을 [`KeyInfo`]로 — 같은 이름은 한 묶음 · PK가 앞.
fn fold_keys(rows: &[Vec<Value>]) -> KeyInfo {
    let mut info = KeyInfo::default();
    for r in rows {
        let (kind, name, column) = (col(r, 0), col(r, 1), col(r, 2));
        if column.is_empty() {
            continue;
        }
        if kind == "P" {
            info.pk.push(column);
        } else if let Some((_, cols)) = info.unique.iter_mut().find(|(n, _)| *n == name) {
            cols.push(column);
        } else {
            info.unique.push((name, vec![column]));
        }
    }
    info
}

/// 테이블의 기본 키·유니크 제약/인덱스(순서 유지 · docs/41 키 규칙의 원천). 없으면 빈 [`KeyInfo`].
pub fn keys(s: &mut dyn Session, schema: &str, table: &str) -> Result<KeyInfo, DbError> {
    let dialect = s.dialect();
    match dialect {
        Dialect::Oracle => {
            let cons = query(s, &format!(
                "SELECT c.constraint_type, c.constraint_name, cc.column_name FROM all_constraints c JOIN all_cons_columns cc ON cc.owner = c.owner AND cc.constraint_name = c.constraint_name WHERE c.owner = {} AND c.table_name = {} AND c.constraint_type IN ('P','U') AND c.status = 'ENABLED' ORDER BY DECODE(c.constraint_type, 'P', 0, 1), c.constraint_name, cc.position",
                lit(schema), lit(table)
            ))?;
            let idx = query(s, &format!(
                "SELECT 'U', i.index_name, ic.column_name FROM all_indexes i JOIN all_ind_columns ic ON ic.index_owner = i.owner AND ic.index_name = i.index_name WHERE i.table_owner = {} AND i.table_name = {} AND i.uniqueness = 'UNIQUE' ORDER BY i.index_name, ic.column_position",
                lit(schema), lit(table)
            ))?;
            let mut rows = cons.rows;
            rows.extend(idx.rows);
            Ok(fold_keys(&rows))
        }
        Dialect::Mssql => {
            let rs = query(s, &format!(
                "SELECT CASE WHEN i.is_primary_key = 1 THEN 'P' ELSE 'U' END, i.name, c.name FROM sys.indexes i JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE i.object_id = OBJECT_ID({}) AND (i.is_primary_key = 1 OR i.is_unique = 1) AND ic.is_included_column = 0 ORDER BY CASE WHEN i.is_primary_key = 1 THEN 0 ELSE 1 END, i.index_id, ic.key_ordinal",
                lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)))
            ))?;
            Ok(fold_keys(&rs.rows))
        }
        Dialect::Postgres => {
            let rs = query(s, &format!(
                "SELECT CASE WHEN i.indisprimary THEN 'P' ELSE 'U' END, ic.relname, a.attname FROM pg_index i JOIN pg_class c ON c.oid = i.indrelid JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_class ic ON ic.oid = i.indexrelid JOIN unnest(i.indkey) WITH ORDINALITY k(attnum, ord) ON true JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum WHERE n.nspname = {} AND c.relname = {} AND (i.indisprimary OR i.indisunique) ORDER BY CASE WHEN i.indisprimary THEN 0 ELSE 1 END, ic.relname, k.ord",
                lit(schema), lit(table)
            ))?;
            Ok(fold_keys(&rs.rows))
        }
        // Db2(10-24): TABCONST(P/U) + KEYCOLUSE.
        Dialect::Db2 => {
            let rs = query(s, &format!(
                "SELECT tc.type, TRIM(tc.constname), TRIM(k.colname) FROM SYSCAT.TABCONST tc JOIN SYSCAT.KEYCOLUSE k ON k.tabschema = tc.tabschema AND k.tabname = tc.tabname AND k.constname = tc.constname WHERE tc.tabschema = {} AND tc.tabname = {} AND tc.type IN ('P','U') ORDER BY tc.constname, k.colseq",
                lit(schema), lit(table)
            ))?;
            Ok(fold_keys(&rs.rows))
        }
        Dialect::Mysql
        | Dialect::Odbc
        | Dialect::Duckdb
        | Dialect::Clickhouse
        | Dialect::Access => {
            let rs = query(s, &format!(
                "SELECT CASE WHEN tc.constraint_type = 'PRIMARY KEY' THEN 'P' ELSE 'U' END, tc.constraint_name, kcu.column_name FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON kcu.constraint_schema = tc.constraint_schema AND kcu.constraint_name = tc.constraint_name AND kcu.table_name = tc.table_name WHERE tc.table_schema = {} AND tc.table_name = {} AND tc.constraint_type IN ('PRIMARY KEY','UNIQUE') ORDER BY CASE WHEN tc.constraint_type = 'PRIMARY KEY' THEN 0 ELSE 1 END, tc.constraint_name, kcu.ordinal_position",
                lit(schema), lit(table)
            ))?;
            Ok(fold_keys(&rs.rows))
        }
        Dialect::Sqlite => {
            let mut info = KeyInfo::default();
            // PRAGMA table_info: cid, name, type, notnull, dflt_value, pk(복합이면 1,2,…)
            let ti = query(
                s,
                &format!("PRAGMA table_info({})", quote_ident(dialect, table)),
            )?;
            let mut pk: Vec<(i64, String)> = ti
                .rows
                .iter()
                .filter(|r| cell_i64(&r[5]) > 0)
                .map(|r| (cell_i64(&r[5]), col(r, 1)))
                .collect();
            pk.sort();
            info.pk = pk.into_iter().map(|(_, n)| n).collect();
            // PRAGMA index_list: seq, name, unique, origin, partial
            let il = query(
                s,
                &format!("PRAGMA index_list({})", quote_ident(dialect, table)),
            )?;
            for r in &il.rows {
                if cell_i64(&r[2]) != 1 || col(r, 3) == "pk" {
                    continue;
                }
                let name = col(r, 1);
                let ii = query(
                    s,
                    &format!("PRAGMA index_info({})", quote_ident(dialect, &name)),
                )?;
                let mut cols: Vec<(i64, String)> = ii
                    .rows
                    .iter()
                    .map(|r| (cell_i64(&r[0]), col(r, 2)))
                    .collect();
                cols.sort();
                info.unique
                    .push((name, cols.into_iter().map(|(_, n)| n).collect()));
            }
            Ok(info)
        }
    }
}

// ───────────────────────────────────────────── 테이블 상세(키·인덱스·제약 — 완성 상세 카드 · T-179 hover 카드 · 09-24)

/// 제약 하나(종류 = `P` 기본 키 · `U` 유니크 · `R` 외래 키 · `C` 체크).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyDef {
    pub name: String,
    pub kind: char,
    pub cols: Vec<String>,
    /// 외래 키가 가리키는 테이블(`R`만).
    pub ref_table: Option<String>,
    /// 외래 키가 가리키는 컬럼들(`R`만 · `cols`와 같은 순서 · T-178 10-06). 비면 모름 — 소비자는 부모 PK 순서로 폴백한다.
    pub ref_cols: Vec<String>,
}

/// 인덱스 하나.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexDef {
    pub name: String,
    pub unique: bool,
    pub cols: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableDetail {
    pub keys: Vec<KeyDef>,
    pub indexes: Vec<IndexDef>,
    /// 테이블 코멘트(Description · 없으면 None · 09-24).
    pub comment: Option<String>,
    /// 컬럼 코멘트(이름, 코멘트) — 있는 것만.
    pub col_comments: Vec<(String, String)>,
}

/// 코멘트 질의 SQL(테이블, 컬럼) — `raw` = NULL·공백도 그대로 돌려주는 판(객체 상세 패널 · 사용자 09-25 "조회되는 데이터 그대로").
fn comment_sqls(
    dialect: Dialect,
    schema: &str,
    table: &str,
    raw: bool,
) -> (Option<String>, Option<String>) {
    let f = |cond: &str| {
        if raw {
            String::new()
        } else {
            format!(" AND {cond}")
        }
    };
    match dialect {
        Dialect::Oracle => (
            Some(format!("SELECT comments FROM all_tab_comments WHERE owner = {} AND table_name = {}", lit(schema), lit(table))),
            Some(format!("SELECT column_name, comments FROM all_col_comments WHERE owner = {} AND table_name = {}{}", lit(schema), lit(table), f("comments IS NOT NULL"))),
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            (
                Some(format!("SELECT CAST(value AS NVARCHAR(4000)) FROM sys.extended_properties WHERE major_id = OBJECT_ID({obj}) AND minor_id = 0 AND name = 'MS_Description'")),
                Some(format!("SELECT c.name, CAST(ep.value AS NVARCHAR(4000)) FROM sys.extended_properties ep JOIN sys.columns c ON c.object_id = ep.major_id AND c.column_id = ep.minor_id WHERE ep.major_id = OBJECT_ID({obj}) AND ep.name = 'MS_Description'")),
            )
        }
        Dialect::Postgres => (
            Some(format!("SELECT obj_description(c.oid, 'pg_class') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relname = {}", lit(schema), lit(table))),
            Some(format!("SELECT a.attname, col_description(a.attrelid, a.attnum) FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relname = {} AND a.attnum > 0 AND NOT a.attisdropped{}", lit(schema), lit(table), f("col_description(a.attrelid, a.attnum) IS NOT NULL"))),
        ),
        Dialect::Db2 => (
            Some(format!("SELECT remarks FROM SYSCAT.TABLES WHERE tabschema = {} AND tabname = {}", lit(schema), lit(table))),
            Some(format!("SELECT TRIM(colname), remarks FROM SYSCAT.COLUMNS WHERE tabschema = {} AND tabname = {}{}", lit(schema), lit(table), f("remarks IS NOT NULL"))),
        ),
        Dialect::Mysql | Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => (
            Some(format!("SELECT table_comment FROM information_schema.tables WHERE table_schema = {} AND table_name = {}", lit(schema), lit(table))),
            Some(format!("SELECT column_name, column_comment FROM information_schema.columns WHERE table_schema = {} AND table_name = {}{}", lit(schema), lit(table), f("column_comment <> ''"))),
        ),
        Dialect::Sqlite => (None, None),
    }
}

/// ★ 객체 용량(사용자 09-30 · DBeaver식 · 객체 탐색기 오른쪽): 한 스키마의 `kind`(Table · MaterializedView · Index) 객체별 바이트.
///   Oracle = `dba_segments`(권한 없으면 자기 스키마만 `user_segments`) · PostgreSQL = `pg_total_relation_size`(인덱스는
///   `pg_relation_size`) · SQL Server = `sys.allocation_units` 페이지 합 · MySQL = `information_schema.tables` · SQLite = `dbstat`
///   (컴파일 안 됐으면 빈 목록) · ODBC = 빈 목록. 지연 로딩(폴더가 읽힐 때 한 번) · 설정 `explorer.sizes` · 향상 모드 끔.
pub fn object_sizes(
    s: &mut dyn Session,
    schema: &str,
    kind: ObjectKind,
) -> Result<Vec<(String, u64)>, DbError> {
    let dialect = s.dialect();
    let sqls: Vec<String> = match (dialect, kind) {
        (Dialect::Oracle, ObjectKind::Table | ObjectKind::MaterializedView) => {
            // ★ MV의 컨테이너 테이블도 TABLE 세그먼트다 — 테이블 폴더는 MV를 빼고 · MV 폴더는 `all_mviews`에 있는 것만(사용자 09-30
            //   "MV 0개인데 용량이 잡힌다" = 테이블 용량이 MV로 중복 집계).
            let types = "('TABLE', 'TABLE PARTITION', 'TABLE SUBPARTITION', 'NESTED TABLE')";
            let not = if kind == ObjectKind::MaterializedView { "" } else { "NOT " };
            let dba = format!("SELECT s.segment_name, SUM(s.bytes) FROM dba_segments s WHERE s.owner = {sc} AND s.segment_type IN {types} AND s.segment_name {not}IN (SELECT m.mview_name FROM all_mviews m WHERE m.owner = {sc}) GROUP BY s.segment_name", sc = lit(schema));
            let usr = format!("SELECT s.segment_name, SUM(s.bytes) FROM user_segments s WHERE s.segment_type IN {types} AND USER = {sc} AND s.segment_name {not}IN (SELECT m.mview_name FROM user_mviews m) GROUP BY s.segment_name", sc = lit(schema));
            // ★ 세그먼트가 아직 없는 테이블(지연 세그먼트 생성 · 11.2+ 기본 = 방금 만든 빈 테이블)은 `*_segments`에 행이 없다 →
            //   `segment_created = 'NO'`를 0바이트로 붙인다(사용자 11-27 "새로 만든 테이블을 갱신해도 용량이 보이지 않음").
            //   그 열이 없는 옛 서버(11.1 이하)는 질의가 실패하므로 종전 질의를 뒤에 그대로 둔다(차례로 시도).
            let dba0 = format!("{dba} UNION ALL SELECT t.table_name, 0 FROM all_tables t WHERE t.owner = {sc} AND t.segment_created = 'NO' AND t.table_name {not}IN (SELECT m.mview_name FROM all_mviews m WHERE m.owner = {sc})", sc = lit(schema));
            let usr0 = format!("{usr} UNION ALL SELECT t.table_name, 0 FROM user_tables t WHERE USER = {sc} AND t.segment_created = 'NO' AND t.table_name {not}IN (SELECT m.mview_name FROM user_mviews m)", sc = lit(schema));
            vec![dba0, usr0, dba, usr]
        }
        (Dialect::Oracle, ObjectKind::Index) => {
            let dba = format!("SELECT segment_name, SUM(bytes) FROM dba_segments WHERE owner = {} AND segment_type IN ('INDEX', 'INDEX PARTITION', 'INDEX SUBPARTITION', 'LOBINDEX') GROUP BY segment_name", lit(schema));
            let usr = format!("SELECT segment_name, SUM(bytes) FROM user_segments WHERE segment_type IN ('INDEX', 'INDEX PARTITION', 'INDEX SUBPARTITION', 'LOBINDEX') AND USER = {} GROUP BY segment_name", lit(schema));
            // 세그먼트 없는 인덱스(빈 테이블의 PK 등)도 같은 규칙 = 0바이트.
            let dba0 = format!("{dba} UNION ALL SELECT index_name, 0 FROM all_indexes WHERE owner = {} AND segment_created = 'NO'", lit(schema));
            let usr0 = format!("{usr} UNION ALL SELECT index_name, 0 FROM user_indexes WHERE USER = {} AND segment_created = 'NO'", lit(schema));
            vec![dba0, usr0, dba, usr]
        }
        (Dialect::Postgres, ObjectKind::Table) => vec![format!(
            "SELECT c.relname, pg_total_relation_size(c.oid) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind IN ('r', 'p')",
            lit(schema)
        )],
        (Dialect::Postgres, ObjectKind::MaterializedView) => vec![format!(
            "SELECT c.relname, pg_total_relation_size(c.oid) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind = 'm'",
            lit(schema)
        )],
        (Dialect::Postgres, ObjectKind::Index) => vec![format!(
            "SELECT c.relname, pg_relation_size(c.oid) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind IN ('i', 'I')",
            lit(schema)
        )],
        // ★ SQL Server(㉕-c · SSMS 트리): 스키마가 빈 값이면 **현재 DB 전 스키마**를 `스키마.이름`으로(호스트가 키를 `DB.스키마`로 쪼갠다).
        (Dialect::Mssql, ObjectKind::Table) if schema.is_empty() => vec![
            "SELECT s.name + '.' + t.name, SUM(a.total_pages) * 8 * 1024 FROM sys.tables t JOIN sys.schemas s ON s.schema_id = t.schema_id JOIN sys.indexes i ON i.object_id = t.object_id JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id JOIN sys.allocation_units a ON a.container_id = p.partition_id GROUP BY s.name, t.name".to_string(),
        ],
        (Dialect::Mssql, ObjectKind::Index) if schema.is_empty() => vec![
            "SELECT s.name + '.' + i.name, SUM(a.total_pages) * 8 * 1024 FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id JOIN sys.allocation_units a ON a.container_id = p.partition_id WHERE i.name IS NOT NULL GROUP BY s.name, i.name".to_string(),
        ],
        (Dialect::Mssql, ObjectKind::Table) => vec![format!(
            "SELECT t.name, SUM(a.total_pages) * 8 * 1024 FROM sys.tables t JOIN sys.schemas s ON s.schema_id = t.schema_id JOIN sys.indexes i ON i.object_id = t.object_id JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id JOIN sys.allocation_units a ON a.container_id = p.partition_id WHERE s.name = {} GROUP BY t.name",
            lit(schema)
        )],
        (Dialect::Mssql, ObjectKind::Index) => vec![format!(
            "SELECT i.name, SUM(a.total_pages) * 8 * 1024 FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id JOIN sys.allocation_units a ON a.container_id = p.partition_id WHERE s.name = {} AND i.name IS NOT NULL GROUP BY i.name",
            lit(schema)
        )],
        (Dialect::Mysql, ObjectKind::Table) => vec![format!(
            "SELECT table_name, COALESCE(data_length, 0) + COALESCE(index_length, 0) FROM information_schema.tables WHERE table_schema = {} AND table_type = 'BASE TABLE'",
            lit(schema)
        )],
        (Dialect::Sqlite, ObjectKind::Table | ObjectKind::Index) => vec![format!(
            "SELECT name, SUM(pgsize) FROM dbstat WHERE name IN (SELECT name FROM sqlite_master WHERE type = {}) GROUP BY name",
            if kind == ObjectKind::Index { "'index'" } else { "'table'" }
        )],
        _ => Vec::new(),
    };
    let mut last_err: Option<DbError> = None;
    for sql in sqls {
        match query(s, &sql) {
            Ok(rs) => {
                return Ok(rs
                    .rows
                    .iter()
                    .filter_map(|r| {
                        let name = col(r, 0);
                        let bytes = r.get(1).and_then(value_u64)?;
                        (!name.is_empty()).then_some((name, bytes))
                    })
                    .collect());
            }
            Err(e) => last_err = Some(e),
        }
    }
    match last_err {
        Some(e) => Err(e),
        None => Ok(Vec::new()),
    }
}

/// ★ 객체 하나의 용량 상세(사용자 09-30 상세 패널): (바이트, 블록 수, 블록 크기) — 블록은 DBMS가 알려 줄 때만
///   (Oracle `dba_segments.blocks` + `DB_BLOCK_SIZE` · PG `relpages`×8 KB · SQL Server 페이지 8 KB · SQLite `dbstat` 페이지 · MySQL 없음).
pub fn object_size_detail(
    s: &mut dyn Session,
    schema: &str,
    name: &str,
    kind: ObjectKind,
) -> Option<(u64, Option<u64>, Option<u64>)> {
    let dialect = s.dialect();
    // 각 질의 = (bytes, blocks, block_size) 세 열(없으면 NULL).
    let sqls: Vec<String> = match (dialect, kind) {
        (Dialect::Oracle, _) => {
            // 끝의 둘 = 세그먼트가 아직 없는 객체(지연 세그먼트 생성 · `object_sizes`와 같은 규칙) → 0바이트. 앞의 둘이 값을 주면 거기서 끝난다
            // (`SUM`은 행이 없으면 NULL 한 줄 → 다음 질의로 넘어간다). 그 열이 없는 옛 서버 = 질의 실패 = 종전대로 None.
            let (view, col) = if kind == ObjectKind::Index {
                ("indexes", "index_name")
            } else {
                ("tables", "table_name")
            };
            vec![
                format!("SELECT SUM(s.bytes), SUM(s.blocks), MAX(t.block_size) FROM dba_segments s JOIN dba_tablespaces t ON t.tablespace_name = s.tablespace_name WHERE s.owner = {} AND s.segment_name = {}", lit(schema), lit(name)),
                format!("SELECT SUM(s.bytes), SUM(s.blocks), MAX(t.block_size) FROM user_segments s JOIN user_tablespaces t ON t.tablespace_name = s.tablespace_name WHERE s.segment_name = {} AND USER = {}", lit(name), lit(schema)),
                format!("SELECT 0, NULL, NULL FROM all_{view} WHERE owner = {} AND {col} = {} AND segment_created = 'NO'", lit(schema), lit(name)),
                format!("SELECT 0, NULL, NULL FROM user_{view} WHERE USER = {} AND {col} = {} AND segment_created = 'NO'", lit(schema), lit(name)),
            ]
        }
        (Dialect::Postgres, ObjectKind::Index) => vec![format!(
            "SELECT pg_relation_size(c.oid), c.relpages, current_setting('block_size')::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relname = {}",
            lit(schema), lit(name)
        )],
        (Dialect::Postgres, _) => vec![format!(
            "SELECT pg_total_relation_size(c.oid), c.relpages, current_setting('block_size')::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relname = {}",
            lit(schema), lit(name)
        )],
        (Dialect::Mssql, ObjectKind::Index) => vec![format!(
            "SELECT SUM(a.total_pages) * 8 * 1024, SUM(a.total_pages), 8192 FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id JOIN sys.allocation_units a ON a.container_id = p.partition_id WHERE s.name = {} AND i.name = {}",
            lit(schema), lit(name)
        )],
        (Dialect::Mssql, _) => vec![format!(
            "SELECT SUM(a.total_pages) * 8 * 1024, SUM(a.total_pages), 8192 FROM sys.tables t JOIN sys.schemas s ON s.schema_id = t.schema_id JOIN sys.indexes i ON i.object_id = t.object_id JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id JOIN sys.allocation_units a ON a.container_id = p.partition_id WHERE s.name = {} AND t.name = {}",
            lit(schema), lit(name)
        )],
        (Dialect::Mysql, _) => vec![format!(
            "SELECT COALESCE(data_length, 0) + COALESCE(index_length, 0), NULL, NULL FROM information_schema.tables WHERE table_schema = {} AND table_name = {}",
            lit(schema), lit(name)
        )],
        (Dialect::Sqlite, _) => vec![format!(
            "SELECT SUM(pgsize), COUNT(*), MAX(pgsize) FROM dbstat WHERE name = {}",
            lit(name)
        )],
        _ => Vec::new(),
    };
    for sql in sqls {
        if let Ok(rs) = query(s, &sql) {
            let Some(r) = rs.rows.first() else { continue };
            let Some(bytes) = r.first().and_then(value_u64) else {
                continue;
            };
            let blocks = r.get(1).and_then(value_u64);
            let bs = r.get(2).and_then(value_u64);
            return Some((bytes, blocks, bs));
        }
    }
    None
}

/// 테이블 구조 편집기(docs/119)가 한 번에 읽는 것: 컬럼 · 제약/인덱스/코멘트 · 위험 검사 질의의 행 수(질의와 같은 순서 ·
/// 실패한 질의 = `None`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableEditData {
    pub cols: Vec<ColumnInfo>,
    pub detail: TableDetail,
    pub counts: Vec<Option<u64>>,
    /// 외래 키의 삭제 규칙 · 체크 제약의 식(`table_detail`이 읽지 않는 것) — `None` = 읽지 못했다(그 방언은 지원하지 않거나 질의
    /// 실패) → 편집기는 서버에서 읽은 외래 키·체크 제약을 이름·삭제만 허용한다(모르는 속성을 잃지 않게).
    pub key_extra: Option<Vec<KeyExtra>>,
    /// ★ 인덱스의 덧붙은 속성(컬럼별 정렬 · 편집기가 표현하지 못하는 것의 사유) — `None` = 읽지 못했다(SQLite 등 · 질의 실패) →
    /// 편집기는 서버에서 읽은 인덱스를 이름·삭제만 허용한다(SQLite는 종전대로).
    pub index_extra: Option<Vec<IndexExtra>>,
    /// ★ 인덱스 코멘트(이름, 코멘트 — 있는 것만 · T-525 12-02). `None` = 그 방언에 인덱스 코멘트가 없거나(Oracle · SQLite) 읽지
    /// 못했다 → 편집기는 코멘트 칸을 잠근다(모르는 것을 덮어쓰지 않게).
    pub index_comment: Option<Vec<(String, String)>>,
    /// ★ 편집 모델 밖에서 컬럼에 기대는 것(컬럼 이름, 무엇 — 영어 글 · SQL Server만 · T-525 12-03): 이 테이블을 가리키는 외래 키 ·
    /// 사용자가 만든 통계 · 그 컬럼을 쓰는 계산 열. 이런 것이 있으면 서버가 `ALTER COLUMN`을 거절한다 → 미리보기에서 알린다.
    /// `None` = 다른 방언이거나 읽지 못했다(알리지 못할 뿐 막지 않는다).
    pub col_deps: Option<Vec<(String, String)>>,
    /// ★ 컬럼의 덧붙은 속성(이름, 글자 묶음 — `I` 자동 증가(identity) · `G` 생성(계산) 컬럼 · `M` MySQL에서 정의를 통째로 다시
    /// 써야 지켜지는 속성이 있다) — 편집기가 그 컬럼의 일부 칸을 잠그는 데 쓴다. `None` = 읽지 못했다(종전대로 잠그지 않는다).
    pub col_extra: Option<Vec<(String, String)>>,
    /// ★ 테이블 수준 저장 옵션(132 §4 · 열쇠 = nsql-ddl `OptKey::id()` · 값 = 글 · 체크 칸은 `true`/`false`). `None` = 읽지
    /// 못했다 → 편집기는 옵션 섹션을 잠근다(모르는 값을 덮어쓰지 않게).
    pub options: Option<Vec<(String, String)>>,
    /// ★ 파티션(132 §7): 방식과 키 글(`RANGE (yr)`) + 파티션 목록(이름, 경계 절 글). `None` = 파티션 테이블이 아니거나
    /// 그 방언에 파티션이 없거나 읽지 못했다.
    pub partitions: Option<(String, Vec<(String, String)>)>,
    /// ★ SQLite 테이블 재생성의 원천(132 §8 · `sqlite_master`의 글 그대로). `None` = SQLite가 아니거나 `main`이 아닌
    /// 데이터베이스이거나 읽지 못했다 → 편집기는 재생성하지 않는다(종전처럼 "재생성 필요"로 막는다).
    pub rebuild_src: Option<SqliteSource>,
}

/// SQLite 테이블 하나를 다시 만드는 데 필요한 원본 정의(nsql-ddl `RebuildSource`와 같은 칸 — 호스트가 옮겨 담는다).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SqliteSource {
    /// 그 테이블의 `CREATE TABLE` 글.
    pub create_sql: String,
    /// 그 테이블의 인덱스(이름, 글) — 자동 인덱스(글 없음)는 뺀다.
    pub indexes: Vec<(String, String)>,
    /// 그 테이블의 트리거 글.
    pub triggers: Vec<String>,
    /// 데이터베이스의 뷰 전부(이름, 글).
    pub views: Vec<(String, String)>,
}

/// `sqlite_master`의 줄들(종류, 이름, 딸린 테이블, 글)에서 `table`의 재생성 원천을 고른다. 순수.
/// 테이블 글이 없으면 `None`(그 테이블이 없다 · 가상 테이블의 그림자 등).
pub fn sqlite_source_of(
    rows: &[(String, String, String, String)],
    table: &str,
) -> Option<SqliteSource> {
    let mut src = SqliteSource::default();
    let mut found = false;
    for (ty, name, tbl, sql) in rows {
        if sql.trim().is_empty() {
            continue;
        }
        let mine = tbl.eq_ignore_ascii_case(table);
        match ty.as_str() {
            "table" if name.eq_ignore_ascii_case(table) => {
                src.create_sql.clone_from(sql);
                found = true;
            }
            "index" if mine => src.indexes.push((name.clone(), sql.clone())),
            "trigger" if mine => src.triggers.push(sql.clone()),
            "view" => src.views.push((name.clone(), sql.clone())),
            _ => {}
        }
    }
    found.then_some(src)
}

/// `sqlite_master`의 줄들에서 **뷰** `view`를 지우고 다시 만드는 데 필요한 원천(뷰 이름 변경 · 132 §6). 순수.
/// `create_sql` = 그 뷰의 글 · `views` = 다른 뷰 전부 · `triggers` = 데이터베이스의 트리거 전부(그 뷰에 기대는 것이 있는지는
/// 계획기가 본다). 뷰가 없으면 `None`.
pub fn sqlite_view_source_of(
    rows: &[(String, String, String, String)],
    view: &str,
) -> Option<SqliteSource> {
    let mut src = SqliteSource::default();
    let mut found = false;
    for (ty, name, _, sql) in rows {
        if sql.trim().is_empty() {
            continue;
        }
        match ty.as_str() {
            "view" if name.eq_ignore_ascii_case(view) => {
                src.create_sql.clone_from(sql);
                found = true;
            }
            "view" => src.views.push((name.clone(), sql.clone())),
            "trigger" => src.triggers.push(sql.clone()),
            _ => {}
        }
    }
    found.then_some(src)
}

/// SQLite 재생성 원천을 한 질의로(구조 편집기를 열 때만 · `main` 데이터베이스만 — 재생성 문장은 이름을 한정하지 않는다).
fn sqlite_rebuild_source(s: &mut dyn Session, schema: &str, table: &str) -> Option<SqliteSource> {
    sqlite_source_of(&sqlite_master_rows(s, schema)?, table)
}

/// `sqlite_master`의 글 있는 줄 전부(종류, 이름, 딸린 테이블, 글) — SQLite `main`이 아니면 `None`.
fn sqlite_master_rows(
    s: &mut dyn Session,
    schema: &str,
) -> Option<Vec<(String, String, String, String)>> {
    if s.dialect() != Dialect::Sqlite || !(schema.is_empty() || schema.eq_ignore_ascii_case("main"))
    {
        return None;
    }
    let rs = query(
        s,
        "SELECT type, name, tbl_name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY rowid",
    )
    .ok()?;
    Some(
        rs.rows
            .iter()
            .map(|r| (col(r, 0), col(r, 1), col(r, 2), col(r, 3)))
            .collect(),
    )
}

/// 파티션의 경계 절 글(nsql-ddl `Partition.bound`와 같은 꼴) — 사전의 방식 이름과 경계 값에서. 순수.
/// Oracle · MySQL: 범위 = `VALUES LESS THAN (값)`(MySQL의 `MAXVALUE`는 괄호 없이도 같지만 괄호를 붙여도 받는다) ·
/// 목록 = Oracle `VALUES (값)` · MySQL `VALUES IN (값)` · 해시 · 키 = 빈 글.
pub fn partition_bound(dialect: Dialect, method: &str, value: &str) -> String {
    let m = method.trim().to_ascii_uppercase();
    let v = value.trim();
    if v.is_empty() {
        return String::new();
    }
    if m.starts_with("RANGE") {
        format!("VALUES LESS THAN ({v})")
    } else if m.starts_with("LIST") {
        match dialect {
            Dialect::Mysql => format!("VALUES IN ({v})"),
            _ => format!("VALUES ({v})"),
        }
    } else {
        String::new()
    }
}

/// 테이블의 파티션 방식 · 키 · 목록(132 §3-2 · 구조 편집기를 열 때만). 파티션 테이블이 아니면 `None`.
pub(crate) fn table_partitions(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> Option<(String, Vec<(String, String)>)> {
    let dialect = s.dialect();
    match dialect {
        Dialect::Postgres => {
            let by = query(
                s,
                &format!(
                    "SELECT COALESCE(pg_get_partkeydef(c.oid), '') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relname = {} AND c.relkind = 'p'",
                    lit(schema),
                    lit(table)
                ),
            )
            .ok()?
            .rows
            .first()
            .map(|r| col(r, 0))
            .filter(|b| !b.is_empty())?;
            let parts = query(
                s,
                &format!(
                    "SELECT ch.relname, pg_get_expr(ch.relpartbound, ch.oid) FROM pg_inherits i JOIN pg_class ch ON ch.oid = i.inhrelid JOIN pg_class p ON p.oid = i.inhparent JOIN pg_namespace pn ON pn.oid = p.relnamespace WHERE pn.nspname = {} AND p.relname = {} AND ch.relispartition ORDER BY ch.relname",
                    lit(schema),
                    lit(table)
                ),
            )
            .ok()?;
            Some((
                by,
                parts.rows.iter().map(|r| (col(r, 0), col(r, 1))).collect(),
            ))
        }
        Dialect::Mysql => {
            let rs = query(
                s,
                &format!(
                    "SELECT partition_name, partition_method, partition_expression, partition_description FROM information_schema.partitions WHERE table_schema = {} AND table_name = {} AND partition_name IS NOT NULL ORDER BY partition_ordinal_position",
                    lit(schema),
                    lit(table)
                ),
            )
            .ok()?;
            let first = rs.rows.first()?;
            let method = col(first, 1);
            let by = format!("{} ({})", method, col(first, 2));
            Some((
                by,
                rs.rows
                    .iter()
                    .map(|r| (col(r, 0), partition_bound(dialect, &method, &col(r, 3))))
                    .collect(),
            ))
        }
        Dialect::Oracle => {
            let method = query(
                s,
                &format!(
                    "SELECT partitioning_type FROM all_part_tables WHERE owner = {} AND table_name = {}",
                    lit(schema),
                    lit(table)
                ),
            )
            .ok()?
            .rows
            .first()
            .map(|r| col(r, 0))
            .filter(|m| !m.is_empty())?;
            let keys = query(
                s,
                &format!(
                    "SELECT column_name FROM all_part_key_columns WHERE owner = {} AND name = {} AND object_type = 'TABLE' ORDER BY column_position",
                    lit(schema),
                    lit(table)
                ),
            )
            .ok()?;
            let key_list: Vec<String> = keys.rows.iter().map(|r| col(r, 0)).collect();
            // `high_value`는 LONG 칸 — 이어 붙이거나 조건에 쓸 수 없다 → 칸 그대로 읽어 여기서 절로 만든다.
            let parts = query(
                s,
                &format!(
                    "SELECT partition_name, high_value FROM all_tab_partitions WHERE table_owner = {} AND table_name = {} ORDER BY partition_position",
                    lit(schema),
                    lit(table)
                ),
            )
            .ok()?;
            Some((
                format!("{method} ({})", key_list.join(", ")),
                parts
                    .rows
                    .iter()
                    .map(|r| (col(r, 0), partition_bound(dialect, &method, &col(r, 1))))
                    .collect(),
            ))
        }
        Dialect::Mssql => {
            let obj = lit(&format!(
                "{}.{}",
                quote_ident(dialect, schema),
                quote_ident(dialect, table)
            ));
            let head = query(
                s,
                &format!(
                    "SELECT ps.name, pf.name, CASE WHEN pf.boundary_value_on_right = 1 THEN 'RIGHT' ELSE 'LEFT' END, c.name, pf.function_id FROM sys.indexes i JOIN sys.partition_schemes ps ON ps.data_space_id = i.data_space_id JOIN sys.partition_functions pf ON pf.function_id = ps.function_id JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.partition_ordinal = 1 JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE i.object_id = OBJECT_ID({obj}) AND i.index_id IN (0, 1)"
                ),
            )
            .ok()?;
            let h = head.rows.first()?;
            let side = col(h, 2);
            let by = format!(
                "RANGE {side} ({}) · scheme {} · function {}",
                col(h, 3),
                col(h, 0),
                col(h, 1)
            );
            let parts = query(
                s,
                &format!(
                    "SELECT CAST(p.partition_number AS varchar(12)), COALESCE(CONVERT(nvarchar(200), rv.value), '') FROM sys.partitions p LEFT JOIN sys.partition_range_values rv ON rv.function_id = {} AND rv.boundary_id = p.partition_number WHERE p.object_id = OBJECT_ID({obj}) AND p.index_id IN (0, 1) ORDER BY p.partition_number",
                    col(h, 4)
                ),
            )
            .ok()?;
            // 경계 = 이 파티션의 위쪽 끝(LEFT = 그 값까지 · RIGHT = 그 값 앞까지) · 마지막 파티션은 끝이 없다.
            let op = if side == "RIGHT" { "<" } else { "<=" };
            Some((
                by,
                parts
                    .rows
                    .iter()
                    .map(|r| {
                        let v = col(r, 1);
                        let bound = if v.is_empty() {
                            String::new()
                        } else {
                            format!("{op} {v}")
                        };
                        (col(r, 0), bound)
                    })
                    .collect(),
            ))
        }
        _ => None,
    }
}

/// SQLite `CREATE TABLE` 글의 꼬리 옵션(`WITHOUT ROWID` · `STRICT`) — 마지막 닫는 괄호 뒤만 본다. 순수.
pub fn sqlite_table_flags(create_sql: &str) -> (bool, bool) {
    let tail = create_sql
        .rfind(')')
        .map_or("", |i| &create_sql[i + 1..])
        .to_ascii_uppercase();
    let words: Vec<&str> = tail
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .collect();
    let without_rowid = words.windows(2).any(|w| w == ["WITHOUT", "ROWID"]);
    (without_rowid, words.contains(&"STRICT"))
}

/// MySQL `SHOW CREATE TABLE` 글의 `AUTO_INCREMENT=n`(닫는 괄호 뒤 꼬리에서만 · 없으면 빈 글). 순수.
/// `information_schema.tables.auto_increment`는 통계 캐시(`information_schema_stats_expiry` · 기본 하루)라 방금 바꾼 값이
/// 안 보인다(12-06 MySQL 8.4 컨테이너 = `ALTER … AUTO_INCREMENT = 500` 뒤에도 3) → 이 글에서 읽는다.
pub fn mysql_auto_increment(create_sql: &str) -> String {
    let tail = create_sql.rfind(')').map_or("", |i| &create_sql[i + 1..]);
    let upper = tail.to_ascii_uppercase();
    let Some(i) = upper.find("AUTO_INCREMENT=") else {
        return String::new();
    };
    tail[i + "AUTO_INCREMENT=".len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect()
}

/// 테이블 수준 저장 옵션을 한 질의로(132 §3-2 · 구조 편집기를 열 때만). 그 방언이 아는 옵션을 **전부** 돌려준다(값이 없으면
/// 빈 글). 질의 실패 · 테이블을 못 찾음 = `None`.
pub(crate) fn table_options(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> Option<Vec<(String, String)>> {
    let dialect = s.dialect();
    let yes = |b: bool| if b { "true" } else { "false" }.to_string();
    let sql = match dialect {
        Dialect::Oracle => format!(
            "SELECT tablespace_name, compression, logging FROM all_tables WHERE owner = {} AND table_name = {}",
            lit(schema),
            lit(table)
        ),
        Dialect::Postgres => format!(
            "SELECT COALESCE(ts.spcname, ''), COALESCE((SELECT o.option_value FROM pg_options_to_table(c.reloptions) o WHERE o.option_name = 'fillfactor'), ''), c.relpersistence::text, COALESCE(am.amname, '') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace LEFT JOIN pg_tablespace ts ON ts.oid = c.reltablespace LEFT JOIN pg_am am ON am.oid = c.relam WHERE n.nspname = {} AND c.relname = {}",
            lit(schema),
            lit(table)
        ),
        Dialect::Mysql => format!(
            "SELECT t.engine, t.row_format, ccsa.character_set_name, t.table_collation FROM information_schema.tables t LEFT JOIN information_schema.collation_character_set_applicability ccsa ON ccsa.collation_name = t.table_collation WHERE t.table_schema = {} AND t.table_name = {}",
            lit(schema),
            lit(table)
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            format!(
                "SELECT TOP 1 p.data_compression_desc, ds.name FROM sys.indexes i JOIN sys.partitions p ON p.object_id = i.object_id AND p.index_id = i.index_id JOIN sys.data_spaces ds ON ds.data_space_id = i.data_space_id WHERE i.object_id = OBJECT_ID({obj}) AND i.index_id IN (0, 1) ORDER BY p.partition_number"
            )
        }
        Dialect::Sqlite => format!(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = {}",
            lit(table)
        ),
        _ => return None,
    };
    let rs = query(s, &sql).ok()?;
    let r = rs.rows.first()?;
    let kv = |k: &str, v: String| (k.to_string(), v);
    Some(match dialect {
        Dialect::Oracle => vec![
            kv("tablespace", col(r, 0)),
            kv(
                "compression",
                yes(col(r, 1).eq_ignore_ascii_case("ENABLED")),
            ),
            // 파티션 테이블은 테이블 수준 값이 비어 있다 — 모르는 것을 "꺼짐"으로 보이지 않는다.
            kv(
                "logging",
                match col(r, 2).to_ascii_uppercase().as_str() {
                    "YES" => yes(true),
                    "NO" => yes(false),
                    _ => String::new(),
                },
            ),
        ],
        Dialect::Postgres => vec![
            kv("tablespace", col(r, 0)),
            kv("fillfactor", col(r, 1)),
            kv("logging", yes(col(r, 2) != "u")),
            kv("access_method", col(r, 3)),
        ],
        Dialect::Mysql => {
            let head = [col(r, 0), col(r, 1), col(r, 2), col(r, 3)];
            // 다음 AUTO_INCREMENT 값은 사전이 아니라 `SHOW CREATE TABLE` 글에서(위 함수의 까닭) — 못 읽으면 빈 글.
            let auto = query(
                s,
                &format!(
                    "SHOW CREATE TABLE {}.{}",
                    quote_ident(dialect, schema),
                    quote_ident(dialect, table)
                ),
            )
            .ok()
            .and_then(|rs| rs.rows.first().map(|r| mysql_auto_increment(&col(r, 1))))
            .unwrap_or_default();
            let [engine, row_format, charset, collation] = head;
            vec![
                kv("engine", engine),
                kv("row_format", row_format.to_ascii_uppercase()),
                kv("default_charset", charset),
                kv("default_collation", collation),
                kv("auto_increment", auto),
            ]
        }
        Dialect::Mssql => vec![
            kv("compression", col(r, 0).to_ascii_uppercase()),
            kv("filegroup", col(r, 1)),
        ],
        Dialect::Sqlite => {
            let (without_rowid, strict) = sqlite_table_flags(&col(r, 0));
            vec![
                kv("without_rowid", yes(without_rowid)),
                kv("strict", yes(strict)),
            ]
        }
        _ => return None,
    })
}

/// 컬럼의 자동 증가 · 생성 컬럼 여부를 한 질의로(방언별 사전 · T-525 · 11-29) — 속성이 있는 컬럼만 돌려준다.
/// 옛 서버(그 사전 열이 없는 판) · SQLite · 질의 실패 = `None`.
pub(crate) fn col_extras(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> Option<Vec<(String, String)>> {
    let dialect = s.dialect();
    let sql = match dialect {
        Dialect::Oracle => format!(
            "SELECT column_name, CASE WHEN identity_column = 'YES' THEN 'I' END || CASE WHEN virtual_column = 'YES' THEN 'G' END FROM all_tab_cols WHERE owner = {} AND table_name = {} AND hidden_column = 'NO'",
            lit(schema),
            lit(table)
        ),
        Dialect::Postgres => format!(
            "SELECT a.attname, CASE WHEN a.attidentity <> '' THEN 'I' ELSE '' END || CASE WHEN a.attgenerated <> '' THEN 'G' ELSE '' END FROM pg_attribute a JOIN pg_class t ON t.oid = a.attrelid JOIN pg_namespace n ON n.oid = t.relnamespace WHERE n.nspname = {} AND t.relname = {} AND a.attnum > 0 AND NOT a.attisdropped",
            lit(schema),
            lit(table)
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            format!(
                "SELECT c.name, CASE WHEN c.is_identity = 1 THEN 'I' ELSE '' END + CASE WHEN c.is_computed = 1 THEN 'G' ELSE '' END FROM sys.columns c WHERE c.object_id = OBJECT_ID({obj})"
            )
        }
        // MySQL: 타입·NULL·기본값·코멘트 가운데 하나만 바꿔도 `MODIFY COLUMN <정의 전체>`가 나간다 — 편집기가 읽지 않는 속성
        // (AUTO_INCREMENT · 생성 식 · ON UPDATE · UNSIGNED/ZEROFILL · ENUM/SET 값 목록)이 있으면 그 문장이 속성을 지운다 → `M`.
        Dialect::Mysql => format!(
            "SELECT column_name, CONCAT(CASE WHEN extra LIKE '%auto_increment%' THEN 'I' ELSE '' END, CASE WHEN extra LIKE '%GENERATED%' THEN 'G' ELSE '' END, CASE WHEN extra <> '' OR column_type LIKE '%unsigned%' OR column_type LIKE '%zerofill%' OR column_type LIKE 'enum%' OR column_type LIKE 'set%' THEN 'M' ELSE '' END) FROM information_schema.columns WHERE table_schema = {} AND table_name = {}",
            lit(schema),
            lit(table)
        ),
        // SQLite(T-530): 생성 컬럼 = `table_xinfo`의 hidden 2(VIRTUAL) · 3(STORED).
        Dialect::Sqlite => {
            let rs = query(s, &format!("PRAGMA table_xinfo({})", quote_ident(dialect, table))).ok()?;
            return Some(
                rs.rows
                    .iter()
                    .filter(|r| matches!(r.get(6).map_or(0, cell_i64), 2 | 3))
                    .map(|r| (col(r, 1), "G".to_string()))
                    .collect(),
            );
        }
        _ => return None,
    };
    let rs = query(s, &sql).ok()?;
    Some(
        rs.rows
            .iter()
            .map(|r| (col(r, 0), col(r, 1).trim().to_string()))
            .filter(|(_, f)| !f.is_empty())
            .collect(),
    )
}

/// 생성(계산) 컬럼 이름만(T-537 · 그리드 편집이 그 칸을 잠근다) — [`col_extras`]의 `G`. 읽지 못했으면 빈 목록.
pub fn generated_columns(s: &mut dyn Session, schema: &str, table: &str) -> Vec<String> {
    col_extras(s, schema, table)
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, f)| f.contains('G'))
        .map(|(n, _)| n)
        .collect()
}

/// SQLite 생성 컬럼의 타입 글 다듬기(T-530): 옛 판은 `INTEGER GENERATED ALWAYS`처럼 선언 꼬리를 타입에 붙여 낸다 → 떼어 낸다. 순수.
fn sqlite_plain_type(ty: &str) -> String {
    let t = ty.trim();
    let u = t.to_ascii_uppercase();
    match u.find("GENERATED ALWAYS") {
        Some(i) => t[..i].trim().to_string(),
        None => t.to_string(),
    }
}

/// SQL Server: 편집 모델(이 테이블의 컬럼 · 제약 · 인덱스) 밖에서 컬럼에 기대는 것 — 서버가 `ALTER COLUMN`을 거절하는 흔한 사유
/// (T-525 12-03). 들어오는 외래 키(다른 테이블 · 자기 참조 포함) · 사용자가 만든 통계(자동 통계는 서버가 알아서 지운다) ·
/// 그 컬럼을 쓰는 계산 열. 그 밖 방언 · 질의 실패 = `None`.
pub(crate) fn column_dependents(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> Option<Vec<(String, String)>> {
    let dialect = s.dialect();
    if dialect != Dialect::Mssql {
        return None;
    }
    let obj = lit(&format!(
        "{}.{}",
        quote_ident(dialect, schema),
        quote_ident(dialect, table)
    ));
    let sql = format!(
        "SELECT c.name, 'foreign key ' + fk.name + ' on ' + OBJECT_SCHEMA_NAME(fk.parent_object_id) + '.' + OBJECT_NAME(fk.parent_object_id) FROM sys.foreign_key_columns fkc JOIN sys.foreign_keys fk ON fk.object_id = fkc.constraint_object_id JOIN sys.columns c ON c.object_id = fkc.referenced_object_id AND c.column_id = fkc.referenced_column_id WHERE fkc.referenced_object_id = OBJECT_ID({obj}) \
         UNION ALL SELECT c.name, 'statistics ' + st.name FROM sys.stats st JOIN sys.stats_columns sc ON sc.object_id = st.object_id AND sc.stats_id = st.stats_id JOIN sys.columns c ON c.object_id = sc.object_id AND c.column_id = sc.column_id WHERE st.object_id = OBJECT_ID({obj}) AND st.user_created = 1 \
         UNION ALL SELECT c.name, 'computed column ' + cc.name FROM sys.sql_expression_dependencies d JOIN sys.computed_columns cc ON cc.object_id = d.referencing_id AND cc.column_id = d.referencing_minor_id JOIN sys.columns c ON c.object_id = d.referenced_id AND c.column_id = d.referenced_minor_id WHERE d.referencing_id = OBJECT_ID({obj}) AND d.referenced_id = OBJECT_ID({obj}) AND d.referenced_minor_id > 0"
    );
    let rs = query(s, &sql).ok()?;
    Some(
        rs.rows
            .iter()
            .map(|r| (col(r, 0), col(r, 1)))
            .filter(|(n, w)| !n.is_empty() && !w.is_empty())
            .collect(),
    )
}

/// 테이블에 딸린 인덱스의 코멘트(T-525 12-02) — PostgreSQL `obj_description` · SQL Server 확장 속성 `MS_Description`(class 7 =
/// 인덱스) · MySQL 계열 `statistics.index_comment`. 코멘트가 있는 인덱스만 돌려준다. 그 밖 방언 · 질의 실패 = `None`.
pub(crate) fn index_comments(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> Option<Vec<(String, String)>> {
    let dialect = s.dialect();
    let sql = match dialect {
        Dialect::Postgres => format!(
            "SELECT ic.relname, obj_description(ix.indexrelid, 'pg_class') FROM pg_index ix JOIN pg_class t ON t.oid = ix.indrelid JOIN pg_namespace n ON n.oid = t.relnamespace JOIN pg_class ic ON ic.oid = ix.indexrelid WHERE n.nspname = {} AND t.relname = {} AND obj_description(ix.indexrelid, 'pg_class') IS NOT NULL",
            lit(schema),
            lit(table)
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            format!(
                "SELECT i.name, CAST(ep.value AS nvarchar(4000)) FROM sys.indexes i JOIN sys.extended_properties ep ON ep.class = 7 AND ep.major_id = i.object_id AND ep.minor_id = i.index_id AND ep.name = N'MS_Description' WHERE i.object_id = OBJECT_ID({obj}) AND i.name IS NOT NULL"
            )
        }
        Dialect::Mysql => format!(
            "SELECT DISTINCT index_name, index_comment FROM information_schema.statistics WHERE table_schema = {} AND table_name = {} AND index_comment <> ''",
            lit(schema),
            lit(table)
        ),
        _ => return None,
    };
    let rs = query(s, &sql).ok()?;
    Some(
        rs.rows
            .iter()
            .map(|r| (col(r, 0), col(r, 1)))
            .filter(|(n, c)| !n.is_empty() && !c.is_empty())
            .collect(),
    )
}

/// 인덱스 하나의 덧붙은 속성(구조 편집기용 · T-525 · 11-29).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexExtra {
    pub name: String,
    /// 키 컬럼(포함 컬럼 제외) — 항목 = `이름 [COLLATE 콜레이션] [DESC]`(nsql-ddl 모델과 같은 꼴). `locked`가 비어 있을 때만 믿는다.
    pub cols: Vec<String>,
    /// 편집기가 표현하지 못하는 속성의 사유 글자: `X` 식(함수 기반) · `I` 포함 컬럼 · `W` 필터(부분 인덱스) · `K` 종류(비트맵 ·
    /// 클러스터 · 해시 등) · `P` 앞머리 길이(MySQL) · `N` NULL 순서가 기본과 다름 · `O` 연산자 클래스 · `C` 콜레이션 ·
    /// `A` 그 밖의 상태·저장 속성(비활성 · 숨김 · 압축 · 파티션 · 제약이 만든 것 등). 빈 글 = 이름 · 유니크 · 컬럼(정렬)만으로 다시 만들 수 있다.
    pub locked: String,
    /// 유니크인가(질의가 알려 준 때만 — 인덱스 목록 질의가 못 본 인덱스(식만으로 된 것)를 보일 때 쓴다).
    pub unique: Option<bool>,
    /// ★ 방언별 옵션 글(T-525 12-03 · nsql-ddl `Index.options`와 같은 정규 꼴 `[CLUSTERED] [USING 메서드] [INCLUDE (a, b)]
    /// [WHERE 조건]`) — PostgreSQL(메서드 · 포함 컬럼 · 조건) · SQL Server(CLUSTERED · 포함 컬럼 · 조건)만. 글로 옮길 수 있는
    /// 속성은 `locked`에 넣지 않는다(다시 만들어도 잃지 않으므로).
    pub options: String,
}

/// 옵션 글에 그대로 실을 수 있는 이름인가(쉼표 · 괄호 · 빈칸이 없다) — 아니면 그 속성은 종전처럼 잠근다.
fn option_name_ok(n: &str) -> bool {
    !n.is_empty() && !n.contains(|c: char| c == ',' || c == '(' || c == ')' || c.is_whitespace())
}

/// 인덱스 속성 행들 → 인덱스별 묶음. 행 = (이름, 순번, 컬럼 이름, `DESC`|그 밖, 종류, 깃발 글자, [Oracle 식], [유니크 Y/N],
/// [콜레이션 이름]). 순수.
/// ★ 콜레이션(12-01 · T-525): 깃발 `C`에 이름이 함께 오면(빈칸 없는 이름) 잠그지 않고 항목에 `COLLATE 이름`으로 싣는다 —
///   이름을 모르면 종전처럼 잠근다(모르는 속성을 잃지 않게).
pub(crate) fn fold_index_extras(dialect: Dialect, rows: &[Vec<String>]) -> Vec<IndexExtra> {
    let kind_ok = |k: &str| {
        let k = k.trim().to_ascii_uppercase();
        match dialect {
            Dialect::Oracle => k == "NORMAL" || k == "FUNCTION-BASED NORMAL",
            Dialect::Postgres | Dialect::Mysql => k == "BTREE",
            Dialect::Mssql => k == "NONCLUSTERED",
            _ => true,
        }
    };
    let mut sorted: Vec<&Vec<String>> = rows.iter().collect();
    let at = |r: &Vec<String>, i: usize| r.get(i).map_or("", |s| s.trim()).to_string();
    sorted.sort_by(|a, b| {
        at(a, 0).cmp(&at(b, 0)).then(
            at(a, 1)
                .parse::<u32>()
                .unwrap_or(0)
                .cmp(&at(b, 1).parse::<u32>().unwrap_or(0)),
        )
    });
    let mut out: Vec<IndexExtra> = Vec::new();
    // 옵션 조각(인덱스마다 · `out`과 같은 자리): (CLUSTERED, 메서드, 포함 컬럼, 조건).
    let opts_dialect = matches!(dialect, Dialect::Postgres | Dialect::Mssql);
    let mut acc: Vec<(bool, String, Vec<String>, String)> = Vec::new();
    for r in sorted {
        let name = at(r, 0);
        if out.last().is_none_or(|e| e.name != name) {
            out.push(IndexExtra {
                name,
                ..IndexExtra::default()
            });
            acc.push(Default::default());
        }
        let Some(e) = out.last_mut() else { continue };
        let Some(a) = acc.last_mut() else { continue };
        match at(r, 7).as_str() {
            "Y" => e.unique = Some(true),
            "N" => e.unique = Some(false),
            _ => {}
        }
        let mut flag = |c: char| {
            if !e.locked.contains(c) {
                e.locked.push(c);
            }
        };
        if !kind_ok(&at(r, 4)) {
            // 글로 옮길 수 있는 종류 = PostgreSQL 접근 메서드(`USING hash` …) · SQL Server 클러스터 인덱스.
            let kind = at(r, 4);
            match dialect {
                Dialect::Postgres if option_name_ok(&kind) => a.1 = kind.to_ascii_lowercase(),
                Dialect::Mssql if kind.eq_ignore_ascii_case("CLUSTERED") => a.0 = true,
                _ => flag('K'),
            }
        }
        let flags = at(r, 5);
        // 포함 컬럼 · 조건(부분 인덱스)을 글로 옮길 수 있는가.
        let include_ok = opts_dialect && option_name_ok(&at(r, 2));
        let filter = at(r, 9);
        let filter_ok = opts_dialect && !filter.is_empty();
        let coll = Some(at(r, 8))
            .filter(|c| flags.contains('C') && !c.is_empty() && !c.contains(char::is_whitespace));
        for c in flags.chars().filter(|c| "XIWPNOCA".contains(*c)) {
            if c == 'C' && coll.is_some() {
                continue; // 이름을 아는 콜레이션은 표현할 수 있다.
            }
            if (c == 'I' && include_ok) || (c == 'W' && filter_ok) {
                continue; // 옵션 글로 옮긴다(아래).
            }
            flag(c);
        }
        if flags.contains('W') && filter_ok {
            a.3 = filter;
        }
        if flags.contains('I') {
            if include_ok {
                a.2.push(at(r, 2));
            }
            continue; // 포함 컬럼은 키 컬럼 목록에 넣지 않는다.
        }
        let desc = at(r, 3).eq_ignore_ascii_case("DESC");
        let mut col_name = at(r, 2);
        if dialect == Dialect::Oracle {
            // Oracle: 내림차순·함수 기반 컬럼은 `SYS_NC…$` 숨은 컬럼으로 보이고 진짜 글은 식에 있다 — 식이 `"이름"` 하나면
            // 그 컬럼의 내림차순, 그 밖의 식이면 함수 기반(표현 못 함).
            let expr = at(r, 6);
            if !expr.is_empty() {
                let simple = expr
                    .strip_prefix('"')
                    .and_then(|x| x.strip_suffix('"'))
                    .filter(|x| !x.is_empty() && !x.contains('"'));
                match simple {
                    Some(n) => col_name = n.to_string(),
                    None => {
                        // 함수 기반: 숨은 컬럼 이름 대신 식을 보인다(잠긴 줄이라 문장으로 나가지 않는다).
                        flag('X');
                        col_name = expr;
                    }
                }
            }
        }
        if col_name.is_empty() {
            flag('X');
            col_name = "(expression)".to_string();
        }
        if let Some(cl) = coll {
            col_name = format!("{col_name} COLLATE {cl}");
        }
        e.cols.push(if desc {
            format!("{col_name} DESC")
        } else {
            col_name
        });
    }
    for (e, (clustered, method, include, filter)) in out.iter_mut().zip(acc) {
        let mut parts: Vec<String> = Vec::new();
        if clustered {
            parts.push("CLUSTERED".into());
        }
        if !method.is_empty() {
            parts.push(format!("USING {method}"));
        }
        if !include.is_empty() {
            parts.push(format!("INCLUDE ({})", include.join(", ")));
        }
        if !filter.is_empty() {
            parts.push(format!("WHERE {filter}"));
        }
        e.options = parts.join(" ");
    }
    out
}

/// 인덱스의 컬럼별 정렬과 표현 못 하는 속성을 한 질의로(방언별 사전) — SQLite·그 밖 = `None` · 질의 실패 = `None`.
pub(crate) fn index_extras(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> Option<Vec<IndexExtra>> {
    let dialect = s.dialect();
    let sql = match dialect {
        // 정렬은 코드에서 한다(식 열이 LONG이라 질의에 ORDER BY를 두지 않는다).
        Dialect::Oracle => format!(
            "SELECT ic.index_name, ic.column_position, ic.column_name, ic.descend, i.index_type, CASE WHEN i.visibility = 'INVISIBLE' OR i.compression <> 'DISABLED' OR i.partitioned = 'YES' THEN 'A' END, ie.column_expression, CASE WHEN i.uniqueness = 'UNIQUE' THEN 'Y' ELSE 'N' END FROM all_ind_columns ic JOIN all_indexes i ON i.owner = ic.index_owner AND i.index_name = ic.index_name LEFT JOIN all_ind_expressions ie ON ie.index_owner = ic.index_owner AND ie.index_name = ic.index_name AND ie.column_position = ic.column_position WHERE i.table_owner = {} AND i.table_name = {}",
            lit(schema),
            lit(table)
        ),
        Dialect::Postgres => format!(
            "SELECT ic.relname, k.ord, COALESCE(a.attname, ''), CASE WHEN (ix.indoption[(k.ord - 1)::int] & 1) = 1 THEN 'DESC' ELSE 'ASC' END, am.amname, CASE WHEN k.attnum = 0 THEN 'X' ELSE '' END || CASE WHEN k.ord > ix.indnkeyatts THEN 'I' ELSE '' END || CASE WHEN ix.indpred IS NOT NULL THEN 'W' ELSE '' END || CASE WHEN ((ix.indoption[(k.ord - 1)::int] & 1) = 1) <> ((ix.indoption[(k.ord - 1)::int] & 2) = 2) THEN 'N' ELSE '' END || CASE WHEN k.ord <= ix.indnkeyatts AND NOT EXISTS (SELECT 1 FROM pg_opclass oc WHERE oc.oid = ix.indclass[(k.ord - 1)::int] AND oc.opcdefault) THEN 'O' ELSE '' END || CASE WHEN k.ord <= ix.indnkeyatts AND a.attcollation IS NOT NULL AND ix.indcollation[(k.ord - 1)::int] <> 0 AND ix.indcollation[(k.ord - 1)::int] <> a.attcollation THEN 'C' ELSE '' END, '', CASE WHEN ix.indisunique THEN 'Y' ELSE 'N' END, COALESCE((SELECT cl.collname::text FROM pg_collation cl WHERE cl.oid = ix.indcollation[(k.ord - 1)::int]), ''), COALESCE(pg_get_expr(ix.indpred, ix.indrelid), '') FROM pg_index ix JOIN pg_class t ON t.oid = ix.indrelid JOIN pg_namespace n ON n.oid = t.relnamespace JOIN pg_class ic ON ic.oid = ix.indexrelid JOIN pg_am am ON am.oid = ic.relam CROSS JOIN LATERAL unnest(ix.indkey) WITH ORDINALITY k(attnum, ord) LEFT JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.attnum AND k.attnum > 0 WHERE n.nspname = {} AND t.relname = {}",
            lit(schema),
            lit(table)
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            format!(
                "SELECT i.name, CASE WHEN ic.is_included_column = 1 THEN 1000 + ic.index_column_id ELSE ic.key_ordinal END, c.name, CASE WHEN ic.is_descending_key = 1 THEN 'DESC' ELSE 'ASC' END, i.type_desc, CASE WHEN ic.is_included_column = 1 THEN 'I' ELSE '' END + CASE WHEN i.has_filter = 1 THEN 'W' ELSE '' END + CASE WHEN c.is_computed = 1 THEN 'X' ELSE '' END + CASE WHEN i.is_disabled = 1 OR i.ignore_dup_key = 1 OR i.fill_factor NOT IN (0, 100) THEN 'A' ELSE '' END, '', CASE WHEN i.is_unique = 1 THEN 'Y' ELSE 'N' END, '', COALESCE(i.filter_definition, '') FROM sys.indexes i JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE i.object_id = OBJECT_ID({obj}) AND i.name IS NOT NULL"
            )
        }
        Dialect::Mysql => format!(
            "SELECT index_name, seq_in_index, COALESCE(column_name, ''), CASE WHEN collation = 'D' THEN 'DESC' ELSE 'ASC' END, index_type, CONCAT(CASE WHEN sub_part IS NOT NULL THEN 'P' ELSE '' END, CASE WHEN column_name IS NULL THEN 'X' ELSE '' END), '', CASE WHEN non_unique = 0 THEN 'Y' ELSE 'N' END FROM information_schema.statistics WHERE table_schema = {} AND table_name = {}",
            lit(schema),
            lit(table)
        ),
        // SQLite: 표 값 pragma(3.16+)로 컬럼별 정렬 · 식(`cid = -2`) · 부분 인덱스 · 콜레이션 · 제약이 만든 자동 인덱스(origin ≠ c).
        Dialect::Sqlite => {
            let sc = if schema.trim().is_empty() { "main" } else { schema };
            format!(
                "SELECT il.name, xi.seqno, COALESCE(xi.name, ''), CASE WHEN xi.\"desc\" = 1 THEN 'DESC' ELSE 'ASC' END, 'BTREE', CASE WHEN xi.cid = -2 THEN 'X' ELSE '' END || CASE WHEN il.partial = 1 THEN 'W' ELSE '' END || CASE WHEN UPPER(COALESCE(xi.coll, 'BINARY')) <> 'BINARY' THEN 'C' ELSE '' END || CASE WHEN il.origin <> 'c' THEN 'A' ELSE '' END, '', CASE WHEN il.\"unique\" = 1 THEN 'Y' ELSE 'N' END, COALESCE(xi.coll, '') FROM pragma_index_list({tb}, {sc}) il, pragma_index_xinfo(il.name, {sc}) xi WHERE xi.key = 1",
                tb = lit(table),
                sc = lit(sc)
            )
        }
        _ => return None,
    };
    let rs = query(s, &sql).ok()?;
    let rows: Vec<Vec<String>> = rs
        .rows
        .iter()
        .map(|r| (0..10).map(|i| col(r, i)).collect())
        .collect();
    Some(fold_index_extras(dialect, &rows))
}

/// 제약 하나의 덧붙은 속성(`kind` = `R` 외래 키 · `C` 체크).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyExtra {
    pub name: String,
    pub kind: char,
    /// `CASCADE` · `SET NULL` · `SET DEFAULT` · `RESTRICT` · 빈 글(= 기본 NO ACTION).
    pub on_delete: String,
    /// 갱신 규칙(같은 낱말 · Oracle은 늘 빈 글).
    pub on_update: String,
    /// 체크 식(`CHECK` 낱말 없이).
    pub check: String,
    /// 외래 키의 대상이 **다른 스키마**면 `스키마.테이블`(같은 스키마 = 빈 글 → 제약 목록의 이름을 쓴다).
    pub ref_table: String,
    /// ★ 편집기가 표현하지 못하는 속성이 있다(지연 검사 DEFERRABLE · 비활성/NOT VALID/NOCHECK · MATCH FULL · NOT FOR REPLICATION) —
    /// 이 제약을 지우고 다시 만들면 그 속성이 조용히 사라지므로 편집기는 **이름·삭제만** 허용한다(11-28 실서버 3방언 확인).
    pub locked: bool,
    /// 제약 상태 글자 묶음(SQL Server만 · 생성 DDL이 상태를 그대로 다시 만들 때 쓴다 T-527): `D` 비활성 · `T` 신뢰 안 됨 ·
    /// `R` NOT FOR REPLICATION. 다른 방언 = 빈 글.
    pub state: String,
    /// ★ 잠금 사유 글자 묶음(편집기 안내용 · 생성 DDL은 쓰지 않는다): `F` 지연 검사 · `D` 비활성 · `V` 미검증 · `M` MATCH FULL ·
    /// `T` 신뢰 안 됨 · `R` NOT FOR REPLICATION · `E` 강제 안 함. Oracle·PostgreSQL = 질의의 9번째 열 · SQL Server = `state` ·
    /// MySQL = 잠긴 체크면 `E`.
    pub why: String,
}

/// 외래 키 규칙 · 체크 식을 한 질의로(방언별 사전) — 행 = (이름, 종류 R/C, 삭제 규칙, 식, 갱신 규칙, 잠금 Y/N, 다른 스키마 대상,
/// 상태 글자).
/// SQLite·그 밖 = `None`.
pub(crate) fn key_extras(s: &mut dyn Session, schema: &str, table: &str) -> Option<Vec<KeyExtra>> {
    let dialect = s.dialect();
    // SQLite(132 §8 · 재생성의 충실도 관문이 삭제 · 갱신 규칙을 모델과 대조한다): 외래 키의 규칙만 읽는다(이름 = `table_detail`과
    // 같은 `FK_<id>` · 체크 제약은 사전에 없다 = 원본 글에 있으면 재생성 계획기가 거절한다).
    if dialect == Dialect::Sqlite {
        let rs = query(
            s,
            &format!("PRAGMA foreign_key_list({})", quote_ident(dialect, table)),
        )
        .ok()?;
        return Some(sqlite_fk_extras(
            &rs.rows
                .iter()
                .map(|r| (cell_i64(&r[0]), cell_i64(&r[1]), col(r, 5), col(r, 6)))
                .collect::<Vec<_>>(),
        ));
    }
    let sql = match dialect {
        Dialect::Oracle => format!(
            "SELECT constraint_name, constraint_type, delete_rule, search_condition, '', CASE WHEN deferrable = 'DEFERRABLE' OR status = 'DISABLED' OR validated = 'NOT VALIDATED' THEN 'Y' ELSE 'N' END, '', '', CASE WHEN deferrable = 'DEFERRABLE' THEN 'F' END || CASE WHEN status = 'DISABLED' THEN 'D' END || CASE WHEN validated = 'NOT VALIDATED' THEN 'V' END FROM all_constraints WHERE owner = {} AND table_name = {} AND constraint_type IN ('R', 'C') AND generated = 'USER NAME'",
            lit(schema),
            lit(table)
        ),
        Dialect::Postgres => format!(
            "SELECT con.conname, CASE con.contype WHEN 'f' THEN 'R' ELSE 'C' END, CASE con.confdeltype WHEN 'c' THEN 'CASCADE' WHEN 'n' THEN 'SET NULL' WHEN 'd' THEN 'SET DEFAULT' WHEN 'r' THEN 'RESTRICT' ELSE '' END, CASE WHEN con.contype = 'c' THEN pg_get_expr(con.conbin, con.conrelid) ELSE '' END, CASE con.confupdtype WHEN 'c' THEN 'CASCADE' WHEN 'n' THEN 'SET NULL' WHEN 'd' THEN 'SET DEFAULT' WHEN 'r' THEN 'RESTRICT' ELSE '' END, CASE WHEN con.condeferrable OR NOT con.convalidated OR con.confmatchtype = 'f' THEN 'Y' ELSE 'N' END, CASE WHEN con.contype = 'f' AND rn.nspname <> n.nspname THEN rn.nspname || '.' || rt.relname ELSE '' END, '', CASE WHEN con.condeferrable THEN 'F' ELSE '' END || CASE WHEN NOT con.convalidated THEN 'V' ELSE '' END || CASE WHEN con.confmatchtype = 'f' THEN 'M' ELSE '' END FROM pg_constraint con JOIN pg_class t ON t.oid = con.conrelid JOIN pg_namespace n ON n.oid = t.relnamespace LEFT JOIN pg_class rt ON rt.oid = con.confrelid LEFT JOIN pg_namespace rn ON rn.oid = rt.relnamespace WHERE n.nspname = {} AND t.relname = {} AND con.contype IN ('f', 'c')",
            lit(schema),
            lit(table)
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            format!(
                "SELECT fk.name, 'R', REPLACE(fk.delete_referential_action_desc, '_', ' '), '', REPLACE(fk.update_referential_action_desc, '_', ' '), CASE WHEN fk.is_disabled = 1 OR fk.is_not_trusted = 1 OR fk.is_not_for_replication = 1 THEN 'Y' ELSE 'N' END, CASE WHEN OBJECT_SCHEMA_NAME(fk.referenced_object_id) <> OBJECT_SCHEMA_NAME(fk.parent_object_id) THEN OBJECT_SCHEMA_NAME(fk.referenced_object_id) + '.' + OBJECT_NAME(fk.referenced_object_id) ELSE '' END, CASE WHEN fk.is_disabled = 1 THEN 'D' ELSE '' END + CASE WHEN fk.is_not_trusted = 1 THEN 'T' ELSE '' END + CASE WHEN fk.is_not_for_replication = 1 THEN 'R' ELSE '' END FROM sys.foreign_keys fk WHERE fk.parent_object_id = OBJECT_ID({obj}) UNION ALL SELECT cc.name, 'C', '', cc.definition, '', CASE WHEN cc.is_disabled = 1 OR cc.is_not_trusted = 1 OR cc.is_not_for_replication = 1 THEN 'Y' ELSE 'N' END, '', CASE WHEN cc.is_disabled = 1 THEN 'D' ELSE '' END + CASE WHEN cc.is_not_trusted = 1 THEN 'T' ELSE '' END + CASE WHEN cc.is_not_for_replication = 1 THEN 'R' ELSE '' END FROM sys.check_constraints cc WHERE cc.parent_object_id = OBJECT_ID({obj})"
            )
        }
        Dialect::Mysql => format!(
            "SELECT rc.constraint_name, 'R', rc.delete_rule, '', rc.update_rule, 'N', CASE WHEN rc.unique_constraint_schema <> rc.constraint_schema THEN CONCAT(rc.unique_constraint_schema, '.', rc.referenced_table_name) ELSE '' END, '' FROM information_schema.referential_constraints rc WHERE rc.constraint_schema = {sc} AND rc.table_name = {tb} UNION ALL SELECT tc.constraint_name, 'C', '', cc.check_clause, '', CASE WHEN tc.enforced = 'NO' THEN 'Y' ELSE 'N' END, '', '' FROM information_schema.table_constraints tc JOIN information_schema.check_constraints cc ON cc.constraint_schema = tc.constraint_schema AND cc.constraint_name = tc.constraint_name WHERE tc.table_schema = {sc} AND tc.table_name = {tb} AND tc.constraint_type = 'CHECK'",
            sc = lit(schema),
            tb = lit(table)
        ),
        _ => return None,
    };
    // ★ MariaDB(T-528 · 12-05): `table_constraints.enforced` 열이 없어 위 MySQL 질의가 통째로 실패했다(= 속성 없음 → 제약 전부 잠김 ·
    //   체크 식 모름) → 실패하면 그 열 없이 다시 묻는다(체크 제약 이름은 테이블 안에서만 유일하므로 `table_name`도 맞춘다).
    let rs = match query(s, &sql) {
        Ok(rs) => rs,
        Err(_) if dialect == Dialect::Mysql => query(
            s,
            &format!(
                "SELECT rc.constraint_name, 'R', rc.delete_rule, '', rc.update_rule, 'N', CASE WHEN rc.unique_constraint_schema <> rc.constraint_schema THEN CONCAT(rc.unique_constraint_schema, '.', rc.referenced_table_name) ELSE '' END, '' FROM information_schema.referential_constraints rc WHERE rc.constraint_schema = {sc} AND rc.table_name = {tb} UNION ALL SELECT cc.constraint_name, 'C', '', cc.check_clause, '', 'N', '', '' FROM information_schema.check_constraints cc WHERE cc.constraint_schema = {sc} AND cc.table_name = {tb}",
                sc = lit(schema),
                tb = lit(table)
            ),
        )
        .ok()?,
        Err(_) => return None,
    };
    let rule = |v: String| {
        let v = v.trim().to_uppercase();
        if v == "NO ACTION" {
            String::new()
        } else {
            v
        }
    };
    Some(
        rs.rows
            .iter()
            .map(|r| {
                let kind = if col(r, 1).trim() == "R" { 'R' } else { 'C' };
                let locked = col(r, 5).trim() == "Y";
                let state = col(r, 7).trim().to_string();
                // 사유: 9번째 열(Oracle · PostgreSQL) → 없으면 상태 글자(SQL Server) → MySQL의 잠긴 체크 = 강제 안 함.
                let mut why = col(r, 8).trim().to_string();
                if why.is_empty() {
                    why = state.clone();
                }
                if why.is_empty() && locked && kind == 'C' && dialect == Dialect::Mysql {
                    why = "E".to_string();
                }
                KeyExtra {
                    name: col(r, 0),
                    kind,
                    on_delete: rule(col(r, 2)),
                    check: col(r, 3).trim().to_string(),
                    on_update: rule(col(r, 4)),
                    locked,
                    ref_table: col(r, 6).trim().to_string(),
                    state,
                    why,
                }
            })
            .collect(),
    )
}

/// SQLite `PRAGMA foreign_key_list` 줄들(id, seq, 갱신 규칙, 삭제 규칙)을 외래 키마다 한 줄로(여러 컬럼 키는 seq 0만). 순수.
pub fn sqlite_fk_extras(rows: &[(i64, i64, String, String)]) -> Vec<KeyExtra> {
    let rule = |v: &str| {
        let v = v.trim().to_uppercase();
        if v == "NO ACTION" {
            String::new()
        } else {
            v
        }
    };
    rows.iter()
        .filter(|(_, seq, _, _)| *seq == 0)
        .map(|(id, _, upd, del)| KeyExtra {
            name: format!("FK_{id}"),
            kind: 'R',
            on_delete: rule(del),
            on_update: rule(upd),
            ..KeyExtra::default()
        })
        .collect()
}

/// ★ 구조 편집기의 읽기 한 묶음(열기 · 새로 고침 · 적용 직전 재확인): `columns` + `table_detail` + `checks`의 `SELECT COUNT(*)`
/// 들. 컬럼이 하나도 없으면(테이블이 없거나 볼 수 없다) 오류 — 빈 모델로 편집을 시작하게 두지 않는다.
pub fn table_edit_load(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
    checks: &[String],
) -> Result<TableEditData, DbError> {
    let mut cols = columns(s, schema, table)?;
    if cols.is_empty() {
        return Err(DbError {
            code: None,
            message: format!("table {schema}.{table} not found or not visible"),
            position: None,
        });
    }
    // Oracle: `columns()`는 기본값을 읽지 않는다(`data_default`가 LONG이라 목록 질의에서 뺐다) — 편집기는 기본값이 있어야
    // "지금 값"을 보이고 지우기를 표현할 수 있으므로 테이블 하나 분량만 따로 읽는다(실패 = 빈 글 그대로 · 11-27 실서버).
    if s.dialect() == Dialect::Oracle {
        if let Ok(rs) = query(
            s,
            &format!(
                "SELECT column_name, data_default FROM all_tab_columns WHERE owner = {} AND table_name = {}",
                lit(schema),
                lit(table)
            ),
        ) {
            for r in &rs.rows {
                let (name, def) = (col(r, 0), col(r, 1));
                if let Some(c) = cols.iter_mut().find(|c| c.name == name) {
                    // `MODIFY (c DEFAULT NULL)`로 지운 기본값은 사전에 글자 `NULL`로 남는다 = 기본값 없음과 같다.
                    let def = def.trim();
                    c.default = if def.eq_ignore_ascii_case("NULL") {
                        String::new()
                    } else {
                        def.to_string()
                    };
                }
            }
        }
    }
    let detail = table_detail(s, schema, table)?;
    let counts = checks
        .iter()
        .map(|sql| {
            query(s, sql)
                .ok()
                .and_then(|rs| rs.rows.first().and_then(|r| r.first().and_then(value_u64)))
        })
        .collect();
    let key_extra = key_extras(s, schema, table);
    let index_extra = index_extras(s, schema, table);
    let col_extra = col_extras(s, schema, table);
    let index_comment = index_comments(s, schema, table);
    let col_deps = column_dependents(s, schema, table);
    let mut options = table_options(s, schema, table);
    let partitions = table_partitions(s, schema, table);
    // 파티션 방식 · 키는 옵션 줄로도 보인다(`partition_by` · 읽기 전용 표시 · 새 테이블에서만 정한다).
    if let (Some(o), Some((by, _))) = (options.as_mut(), partitions.as_ref()) {
        o.push(("partition_by".to_string(), by.clone()));
    }
    Ok(TableEditData {
        cols,
        detail,
        counts,
        key_extra,
        index_extra,
        index_comment,
        col_deps,
        col_extra,
        options,
        partitions,
        rebuild_src: sqlite_rebuild_source(s, schema, table),
    })
}

/// 뷰 구조 편집기(132 §6)가 한 번에 읽는 것 — 컬럼 · 코멘트는 테이블과 같은 길([`table_edit_load`]) · 옵션은 뷰의
/// `WITH CHECK OPTION` 하나(`check_option` = `NONE` · `LOCAL` · `CASCADED` · `YES` · 못 읽으면 빈 글)로 갈아 끼운다.
pub fn view_edit_load(
    s: &mut dyn Session,
    schema: &str,
    view: &str,
) -> Result<TableEditData, DbError> {
    let mut data = table_edit_load(s, schema, view, &[])?;
    let dialect = s.dialect();
    let sql = match dialect {
        Dialect::Oracle => Some(format!(
            "SELECT CASE WHEN COUNT(*) > 0 THEN 'YES' ELSE 'NONE' END FROM all_constraints WHERE owner = {} AND table_name = {} AND constraint_type = 'V'",
            lit(schema),
            lit(view)
        )),
        Dialect::Postgres | Dialect::Mysql => Some(format!(
            "SELECT check_option FROM information_schema.views WHERE table_schema = {} AND table_name = {}",
            lit(schema),
            lit(view)
        )),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, view)));
            Some(format!(
                "SELECT CASE WHEN with_check_option = 1 THEN 'YES' ELSE 'NONE' END FROM sys.views WHERE object_id = OBJECT_ID({obj})"
            ))
        }
        _ => None,
    };
    let check = sql
        .and_then(|q| query(s, &q).ok())
        .and_then(|rs| {
            rs.rows
                .first()
                .map(|r| col(r, 0).trim().to_ascii_uppercase())
        })
        .unwrap_or_default();
    data.options = Some(vec![("check_option".to_string(), check)]);
    // SQLite 뷰 이름 변경(지우고 다시 만들기)의 원천 — 테이블용 읽기는 뷰에서 `None`이라 여기서 따로 채운다.
    data.rebuild_src =
        sqlite_master_rows(s, schema).and_then(|rows| sqlite_view_source_of(&rows, view));
    Ok(data)
}

/// 시퀀스 구조 편집기(132 §5)가 한 번에 읽는 것 — 속성(`options` · 열쇠 = nsql-ddl `OptKey::id()`)과 코멘트(`detail.comment`).
/// 그릇은 [`TableEditData`](컬럼 · 제약은 비어 있다). 시퀀스가 없거나 보이지 않으면 오류.
pub fn sequence_edit_load(
    s: &mut dyn Session,
    schema: &str,
    name: &str,
) -> Result<TableEditData, DbError> {
    let dialect = s.dialect();
    let sql = match dialect {
        Dialect::Oracle => format!(
            "SELECT increment_by, min_value, max_value, cache_size, cycle_flag, order_flag, last_number FROM all_sequences WHERE sequence_owner = {} AND sequence_name = {}",
            lit(schema),
            lit(name)
        ),
        Dialect::Postgres => format!(
            "SELECT s.increment_by::text, s.min_value::text, s.max_value::text, s.cache_size::text, s.cycle::text, s.data_type::text, COALESCE(s.last_value::text, ''), COALESCE(obj_description(c.oid, 'pg_class'), '') FROM pg_sequences s JOIN pg_namespace n ON n.nspname = s.schemaname JOIN pg_class c ON c.relnamespace = n.oid AND c.relname = s.sequencename WHERE s.schemaname = {} AND s.sequencename = {}",
            lit(schema),
            lit(name)
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, name)));
            format!(
                "SELECT CAST(increment AS varchar(40)), CAST(minimum_value AS varchar(40)), CAST(maximum_value AS varchar(40)), CASE WHEN is_cached = 0 THEN '0' ELSE COALESCE(CAST(cache_size AS varchar(20)), '') END, CAST(is_cycling AS int), TYPE_NAME(user_type_id), COALESCE(CAST(current_value AS varchar(40)), '') FROM sys.sequences WHERE object_id = OBJECT_ID({obj})"
            )
        }
        _ => {
            return Err(DbError {
                code: None,
                message: "sequences are not supported for this database".to_string(),
                position: None,
            })
        }
    };
    let rs = query(s, &sql)?;
    let Some(r) = rs.rows.first() else {
        return Err(DbError {
            code: None,
            message: format!("sequence {schema}.{name} not found or not visible"),
            position: None,
        });
    };
    let yes = |v: String| {
        let on = matches!(
            v.trim().to_ascii_uppercase().as_str(),
            "Y" | "1" | "TRUE" | "T"
        );
        if on { "true" } else { "false" }.to_string()
    };
    let kv = |k: &str, v: String| (k.to_string(), v.trim().to_string());
    let mut comment = None;
    let options = match dialect {
        Dialect::Oracle => vec![
            kv("increment", col(r, 0)),
            kv("min_value", col(r, 1)),
            kv("max_value", col(r, 2)),
            kv("cache", col(r, 3)),
            kv("cycle", yes(col(r, 4))),
            kv("order", yes(col(r, 5))),
            // `last_number` = 다음에 디스크에서 꺼낼 값(캐시를 쓰면 실제로 내준 값보다 앞선다) — 위험 판정에는 더 보수적이다.
            kv("last_value", col(r, 6)),
        ],
        Dialect::Postgres => {
            comment = Some(col(r, 7)).filter(|c| !c.is_empty());
            vec![
                kv("increment", col(r, 0)),
                kv("min_value", col(r, 1)),
                kv("max_value", col(r, 2)),
                kv("cache", col(r, 3)),
                kv("cycle", yes(col(r, 4))),
                kv("data_type", col(r, 5)),
                kv("last_value", col(r, 6)),
            ]
        }
        _ => vec![
            kv("increment", col(r, 0)),
            kv("min_value", col(r, 1)),
            kv("max_value", col(r, 2)),
            kv("cache", col(r, 3)),
            kv("cycle", yes(col(r, 4))),
            kv("data_type", col(r, 5)),
            kv("last_value", col(r, 6)),
        ],
    };
    Ok(TableEditData {
        detail: TableDetail {
            comment,
            ..TableDetail::default()
        },
        options: Some(options),
        ..TableEditData::default()
    })
}

/// ★ 데이터베이스 용량(사용자 10-01 · SQL Server Databases 층 · 101 §4-1): 서버의 DB마다 (이름, 데이터 파일 바이트, 로그 파일 바이트).
///   SQL Server = `sys.master_files`(모든 DB · 페이지 8 KB · `VIEW ANY DEFINITION` 필요) → 권한 없으면 `sys.database_files`(현재 DB 하나).
///   MySQL = 스키마가 DB라 `object_sizes`가 맡는다 · 그 밖 방언 = 빈 목록(트리에 DB 층이 없다). 지연 로딩(우클릭 "용량 확인"에서만).
pub fn database_sizes(s: &mut dyn Session) -> Result<Vec<(String, u64, u64)>, DbError> {
    if s.dialect() != Dialect::Mssql {
        return Ok(Vec::new());
    }
    const COLS: &str = "SUM(CASE WHEN type = 1 THEN 0 ELSE CAST(size AS bigint) END) * 8192, SUM(CASE WHEN type = 1 THEN CAST(size AS bigint) ELSE 0 END) * 8192";
    let parse = |rs: &nsql_core::ResultSet| -> Vec<(String, u64, u64)> {
        rs.rows
            .iter()
            .filter_map(|r| {
                let name = col(r, 0);
                let data = r.get(1).and_then(value_u64).unwrap_or(0);
                let log = r.get(2).and_then(value_u64).unwrap_or(0);
                (!name.is_empty()).then_some((name, data, log))
            })
            .collect()
    };
    // ① 한 번에(권한 `VIEW ANY DEFINITION` · 없으면 **0행**이지 오류가 아니다 — 실서버 APPDB_MS 10-01).
    let all = query(
        s,
        &format!("SELECT DB_NAME(database_id), {COLS} FROM sys.master_files GROUP BY database_id"),
    )?;
    let list = parse(&all);
    if !list.is_empty() {
        return Ok(list);
    }
    // ② 접근 가능한 DB마다 `[db].sys.database_files`(그 DB 접근 권한만 필요) — 실패한 DB는 건너뛴다.
    let names = query(
        s,
        "SELECT name FROM sys.databases WHERE HAS_DBACCESS(name) = 1 ORDER BY name",
    )?;
    let mut out = Vec::new();
    for r in &names.rows {
        let db = col(r, 0);
        if db.is_empty() {
            continue;
        }
        let sql = format!(
            "SELECT {}, {COLS} FROM {}.sys.database_files",
            lit(&db),
            quote_ident(Dialect::Mssql, &db)
        );
        if let Ok(rs) = query(s, &sql) {
            out.extend(parse(&rs));
        }
    }
    Ok(out)
}

/// 숫자 값 → u64(정수·실수·문자 숫자 · 음수/NULL = None).
fn value_u64(v: &Value) -> Option<u64> {
    match v {
        Value::Int(i) => u64::try_from(*i).ok(),
        Value::Float(f) if *f >= 0.0 => Some(f.round() as u64),
        Value::Decimal(s) | Value::Str(s) => s
            .trim()
            .split('.')
            .next()
            .and_then(|p| p.parse::<u64>().ok()),
        _ => None,
    }
}

/// ★ 코멘트 **그대로**(객체 상세 · 09-25): 테이블 = 행이 있고 NULL이 아니면 그 값(공백 포함) · 컬럼 = (이름, NULL이면 None · 아니면 그대로) — 컬럼 행이 없는 것(SQL Server 확장 속성 없음)은 목록에 없다 = NULL로 본다.
pub fn comments_raw(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> (Option<String>, Vec<(String, Option<String>)>) {
    let (tsql, csql) = comment_sqls(s.dialect(), schema, table, true);
    let tc = tsql
        .and_then(|q| query(s, &q).ok())
        .and_then(|rs| rs.rows.first().and_then(|r| r.first()).cloned())
        .and_then(|v| {
            if matches!(v, Value::Null) {
                None
            } else {
                Some(cell_str(&v))
            }
        });
    let cc = csql
        .and_then(|q| query(s, &q).ok())
        .map(|rs| {
            rs.rows
                .iter()
                .map(|r| {
                    let c = r.get(1).filter(|v| !matches!(v, Value::Null)).map(cell_str);
                    (col(r, 0), c)
                })
                .filter(|(n, _)| !n.is_empty())
                .collect()
        })
        .unwrap_or_default();
    (tc, cc)
}

/// ★ 스키마 전체의 테이블·컬럼 코멘트 **그대로**(86 §5 · 09-26 "기본 목록 뒤 백그라운드에서 설명을 순서대로 채운다") — 질의 2(관계 전부 ·
/// NULL = None · 공백 = Some("")). 반환 = (테이블별, 컬럼별(테이블, 컬럼, 코멘트)). 코멘트 기능이 없는 DB(SQLite·ODBC) = 빈 목록.
pub type SchemaComments = (
    Vec<(String, Option<String>)>,
    Vec<(String, String, Option<String>)>,
);

pub fn schema_comments_raw(s: &mut dyn Session, schema: &str) -> SchemaComments {
    let dialect = s.dialect();
    let (tsql, csql): (Option<String>, Option<String>) = match dialect {
        Dialect::Oracle => (
            Some(format!("SELECT table_name, comments FROM all_tab_comments WHERE owner = {}", lit(schema))),
            Some(format!("SELECT table_name, column_name, comments FROM all_col_comments WHERE owner = {}", lit(schema))),
        ),
        // ★ 전 DB 검색(10-15 · T-351): 스키마가 비면 DB 전체 — 이름은 `스키마.이름`(검색 스레드의 DB 단위 사본 열쇠) · 컬럼 코멘트는 읽지 않는다.
        Dialect::Mssql if schema.is_empty() => (
            Some("SELECT s.name + '.' + o.name, CAST(ep.value AS NVARCHAR(4000)) FROM sys.objects o JOIN sys.schemas s ON s.schema_id = o.schema_id LEFT JOIN sys.extended_properties ep ON ep.major_id = o.object_id AND ep.minor_id = 0 AND ep.name = 'MS_Description' WHERE o.type IN ('U','V')".to_string()),
            None,
        ),
        Dialect::Mssql => (
            Some(format!("SELECT o.name, CAST(ep.value AS NVARCHAR(4000)) FROM sys.objects o JOIN sys.schemas s ON s.schema_id = o.schema_id LEFT JOIN sys.extended_properties ep ON ep.major_id = o.object_id AND ep.minor_id = 0 AND ep.name = 'MS_Description' WHERE s.name = {} AND o.type IN ('U','V')", lit(schema))),
            Some(format!("SELECT o.name, c.name, CAST(ep.value AS NVARCHAR(4000)) FROM sys.columns c JOIN sys.objects o ON o.object_id = c.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id LEFT JOIN sys.extended_properties ep ON ep.major_id = c.object_id AND ep.minor_id = c.column_id AND ep.name = 'MS_Description' WHERE s.name = {} AND o.type IN ('U','V')", lit(schema))),
        ),
        Dialect::Postgres => (
            Some(format!("SELECT c.relname, obj_description(c.oid, 'pg_class') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind IN ('r','p','v','m','f')", lit(schema))),
            Some(format!("SELECT c.relname, a.attname, col_description(a.attrelid, a.attnum) FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind IN ('r','p','v','m','f') AND a.attnum > 0 AND NOT a.attisdropped", lit(schema))),
        ),
        Dialect::Mysql => (
            Some(format!("SELECT table_name, table_comment FROM information_schema.tables WHERE table_schema = {}", lit(schema))),
            Some(format!("SELECT table_name, column_name, column_comment FROM information_schema.columns WHERE table_schema = {}", lit(schema))),
        ),
        Dialect::Db2 => (
            Some(format!("SELECT TRIM(tabname), remarks FROM SYSCAT.TABLES WHERE tabschema = {}", lit(schema))),
            Some(format!("SELECT TRIM(tabname), TRIM(colname), remarks FROM SYSCAT.COLUMNS WHERE tabschema = {} AND remarks IS NOT NULL", lit(schema))),
        ),
        Dialect::Sqlite | Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => (None, None),
    };
    let val = |v: Option<&Value>| v.filter(|v| !matches!(v, Value::Null)).map(cell_str);
    let tables = tsql
        .and_then(|q| query(s, &q).ok())
        .map(|rs| {
            rs.rows
                .iter()
                .map(|r| (col(r, 0), val(r.get(1))))
                .filter(|(n, _)| !n.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let cols = csql
        .and_then(|q| query(s, &q).ok())
        .map(|rs| {
            rs.rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), val(r.get(2))))
                .filter(|(t, c, _)| !t.is_empty() && !c.is_empty())
                .collect()
        })
        .unwrap_or_default();
    (tables, cols)
}

/// 테이블·컬럼 코멘트(Description · 사용자 09-24) — 실패는 없음으로(코멘트 기능이 없는 DB · 권한) · 비거나 NULL은 뺀다(DDL·카드용).
pub fn comments(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> (Option<String>, Vec<(String, String)>) {
    let dialect = s.dialect();
    let (tsql, csql): (Option<String>, Option<String>) = match dialect {
        Dialect::Oracle => (
            Some(format!("SELECT comments FROM all_tab_comments WHERE owner = {} AND table_name = {}", lit(schema), lit(table))),
            Some(format!("SELECT column_name, comments FROM all_col_comments WHERE owner = {} AND table_name = {} AND comments IS NOT NULL", lit(schema), lit(table))),
        ),
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            (
                Some(format!("SELECT CAST(value AS NVARCHAR(4000)) FROM sys.extended_properties WHERE major_id = OBJECT_ID({obj}) AND minor_id = 0 AND name = 'MS_Description'")),
                Some(format!("SELECT c.name, CAST(ep.value AS NVARCHAR(4000)) FROM sys.extended_properties ep JOIN sys.columns c ON c.object_id = ep.major_id AND c.column_id = ep.minor_id WHERE ep.major_id = OBJECT_ID({obj}) AND ep.name = 'MS_Description'")),
            )
        }
        Dialect::Postgres => (
            Some(format!("SELECT obj_description(c.oid, 'pg_class') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relname = {}", lit(schema), lit(table))),
            Some(format!("SELECT a.attname, col_description(a.attrelid, a.attnum) FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relname = {} AND a.attnum > 0 AND NOT a.attisdropped AND col_description(a.attrelid, a.attnum) IS NOT NULL", lit(schema), lit(table))),
        ),
        Dialect::Db2 => (
            Some(format!("SELECT remarks FROM SYSCAT.TABLES WHERE tabschema = {} AND tabname = {}", lit(schema), lit(table))),
            Some(format!("SELECT TRIM(colname), remarks FROM SYSCAT.COLUMNS WHERE tabschema = {} AND tabname = {} AND remarks IS NOT NULL", lit(schema), lit(table))),
        ),
        Dialect::Mysql | Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => (
            Some(format!("SELECT table_comment FROM information_schema.tables WHERE table_schema = {} AND table_name = {}", lit(schema), lit(table))),
            Some(format!("SELECT column_name, column_comment FROM information_schema.columns WHERE table_schema = {} AND table_name = {} AND column_comment <> ''", lit(schema), lit(table))),
        ),
        Dialect::Sqlite => (None, None),
    };
    let tc = tsql
        .and_then(|q| query(s, &q).ok())
        .and_then(|rs| rs.rows.first().map(|r| col(r, 0)))
        .filter(|c| !c.trim().is_empty());
    let cc = csql
        .and_then(|q| query(s, &q).ok())
        .map(|rs| {
            rs.rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1)))
                .filter(|(n, c)| !n.is_empty() && !c.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    (tc, cc)
}

/// (종류, 이름, 컬럼, 참조 테이블[, 참조 컬럼]) 행을 접는다 — 같은 이름은 한 묶음 · 순서 유지. 5열이 있으면 FK 참조 컬럼.
fn fold_defs(rows: &[Vec<Value>]) -> Vec<KeyDef> {
    let mut out: Vec<KeyDef> = Vec::new();
    for r in rows {
        let (kind, name, column, rf) = (col(r, 0), col(r, 1), col(r, 2), col(r, 3));
        let rc = if r.len() > 4 {
            col(r, 4)
        } else {
            String::new()
        };
        let kind = kind.chars().next().unwrap_or('C');
        if let Some(k) = out.iter_mut().find(|k| k.name == name) {
            if !column.is_empty() {
                k.cols.push(column);
            }
            if !rc.is_empty() {
                k.ref_cols.push(rc);
            }
        } else {
            out.push(KeyDef {
                name,
                kind,
                cols: if column.is_empty() {
                    Vec::new()
                } else {
                    vec![column]
                },
                ref_table: (!rf.is_empty()).then_some(rf),
                ref_cols: if rc.is_empty() { Vec::new() } else { vec![rc] },
            });
        }
    }
    out
}

fn fold_indexes(rows: &[Vec<Value>]) -> Vec<IndexDef> {
    let mut out: Vec<IndexDef> = Vec::new();
    for r in rows {
        let (name, uniq, column) = (col(r, 0), col(r, 1), col(r, 2));
        if let Some(i) = out.iter_mut().find(|i| i.name == name) {
            if !column.is_empty() {
                i.cols.push(column);
            }
        } else {
            out.push(IndexDef {
                name,
                unique: truthy(&uniq) || uniq.eq_ignore_ascii_case("UNIQUE"),
                cols: if column.is_empty() {
                    Vec::new()
                } else {
                    vec![column]
                },
            });
        }
    }
    out
}

/// ★ 테이블 하나의 제약(PK·UK·FK·CHECK)과 인덱스 전부(완성 상세 카드 "이 컬럼이 든 객체" · 객체 정보 · 09-24).
/// 질의 둘(제약 · 인덱스) · 테이블 단위라 가볍다(`keys()`는 PK/UK만이라 남겨 둔다).
pub fn table_detail(
    s: &mut dyn Session,
    schema: &str,
    table: &str,
) -> Result<TableDetail, DbError> {
    let dialect = s.dialect();
    let (cons_sql, idx_sql): (String, String) = match dialect {
        Dialect::Oracle => {
            // ★ 09-24 실측(APPDB · 접속 제외): 제약 + FK 대상 테이블 **자기 조인** ≈ 1,155 ms ↔ 조인 없이 ≈ 315 ms · 인덱스 ≈ 91 ms →
            //   조인을 빼고, FK가 있을 때만 대상 테이블 이름을 한 번 더 묻는다(보통 0~1회).
            let cons = query(s, &format!(
                "SELECT c.constraint_type, c.constraint_name, cc.column_name, '', c.r_owner, c.r_constraint_name FROM all_constraints c JOIN all_cons_columns cc ON cc.owner = c.owner AND cc.constraint_name = c.constraint_name WHERE c.owner = {} AND c.table_name = {} AND c.constraint_type IN ('P','U','R','C') AND c.generated = 'USER NAME' ORDER BY DECODE(c.constraint_type, 'P', 0, 'U', 1, 'R', 2, 3), c.constraint_name, cc.position",
                lit(schema), lit(table)
            ))?;
            let mut keys = fold_defs(&cons.rows);
            // ★ 이 질의의 5번째 열은 참조 **소유자**(`r_owner`)다 — `fold_defs`는 그 자리를 참조 컬럼으로 읽으므로 여기서 비운다
            //   (11-28 실서버: 참조 컬럼 맨 앞에 스키마 이름이 섞여 `부모(스키마, ID)`로 보였다 · 진짜 참조 컬럼은 아래 질의가 채운다).
            for k in &mut keys {
                k.ref_cols.clear();
            }
            // FK → (r_owner, r_constraint_name) → 대상 테이블(제약 이름별 1행).
            let mut refs: Vec<(String, String, String)> = Vec::new();
            for r in &cons.rows {
                if col(r, 0) == "R" {
                    let (name, ro, rc) = (col(r, 1), col(r, 4), col(r, 5));
                    if !rc.is_empty() && !refs.iter().any(|(n, _, _)| *n == name) {
                        refs.push((name, ro, rc));
                    }
                }
            }
            if !refs.is_empty() {
                let list = refs
                    .iter()
                    .map(|(_, ro, rc)| format!("({}, {})", lit(ro), lit(rc)))
                    .collect::<Vec<_>>()
                    .join(",");
                // 대상 테이블 + 참조 컬럼(위치순 · T-178 10-06) — 제약 이름별 컬럼 수 행 · 보통 1~2행.
                if let Ok(rs) = query(s, &format!(
                    "SELECT c.owner, c.constraint_name, c.table_name, cc.column_name FROM all_constraints c JOIN all_cons_columns cc ON cc.owner = c.owner AND cc.constraint_name = c.constraint_name WHERE (c.owner, c.constraint_name) IN ({list}) ORDER BY c.owner, c.constraint_name, cc.position"
                )) {
                    for r in &rs.rows {
                        let (ro, rc, tn, cn) = (col(r, 0), col(r, 1), col(r, 2), col(r, 3));
                        for (name, o, c) in &refs {
                            if *o == ro && *c == rc {
                                if let Some(k) = keys.iter_mut().find(|k| k.name == *name) {
                                    // 다른 스키마의 테이블이면 `소유자.테이블`(Db2 질의와 같은 규칙 · 같은 스키마 = 이름만).
                                    k.ref_table = Some(if ro == schema {
                                        tn.clone()
                                    } else {
                                        format!("{ro}.{tn}")
                                    });
                                    if !cn.is_empty() {
                                        k.ref_cols.push(cn.clone());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let idx = query(s, &format!(
                "SELECT i.index_name, i.uniqueness, ic.column_name FROM all_indexes i JOIN all_ind_columns ic ON ic.index_owner = i.owner AND ic.index_name = i.index_name WHERE i.table_owner = {} AND i.table_name = {} ORDER BY i.index_name, ic.column_position",
                lit(schema), lit(table)
            ))?;
            let (comment, col_comments) = comments(s, schema, table);
            return Ok(TableDetail {
                keys,
                indexes: fold_indexes(&idx.rows),
                comment,
                col_comments,
            });
        }
        Dialect::Mssql => {
            let obj = lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)));
            (
                format!(
                    "SELECT x.k, x.n, x.c, x.r, x.rc FROM (SELECT CASE WHEN kc.type = 'PK' THEN 'P' ELSE 'U' END AS k, kc.name AS n, c.name AS c, '' AS r, '' AS rc, ic.key_ordinal AS o FROM sys.key_constraints kc JOIN sys.index_columns ic ON ic.object_id = kc.parent_object_id AND ic.index_id = kc.unique_index_id JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE kc.parent_object_id = OBJECT_ID({obj}) UNION ALL SELECT 'R', fk.name, c.name, OBJECT_NAME(fk.referenced_object_id), rc.name, fkc.constraint_column_id FROM sys.foreign_keys fk JOIN sys.foreign_key_columns fkc ON fkc.constraint_object_id = fk.object_id JOIN sys.columns c ON c.object_id = fkc.parent_object_id AND c.column_id = fkc.parent_column_id JOIN sys.columns rc ON rc.object_id = fkc.referenced_object_id AND rc.column_id = fkc.referenced_column_id WHERE fk.parent_object_id = OBJECT_ID({obj}) UNION ALL SELECT 'C', ck.name, ISNULL(c.name, ''), '', '', 1 FROM sys.check_constraints ck LEFT JOIN sys.columns c ON c.object_id = ck.parent_object_id AND c.column_id = ck.parent_column_id WHERE ck.parent_object_id = OBJECT_ID({obj})) x ORDER BY CASE x.k WHEN 'P' THEN 0 WHEN 'U' THEN 1 WHEN 'R' THEN 2 ELSE 3 END, x.n, x.o"
                ),
                format!(
                    "SELECT i.name, CASE WHEN i.is_unique = 1 THEN 'Y' ELSE 'N' END, c.name FROM sys.indexes i JOIN sys.index_columns ic ON ic.object_id = i.object_id AND ic.index_id = i.index_id AND ic.is_included_column = 0 JOIN sys.columns c ON c.object_id = ic.object_id AND c.column_id = ic.column_id WHERE i.object_id = OBJECT_ID({obj}) AND i.name IS NOT NULL ORDER BY i.index_id, ic.key_ordinal"
                ),
            )
        }
        Dialect::Postgres => (
            format!(
                "SELECT CASE con.contype WHEN 'f' THEN 'R' ELSE UPPER(con.contype::text) END, con.conname, a.attname, COALESCE(rt.relname, ''), COALESCE(ra.attname, '') FROM pg_constraint con JOIN pg_class t ON t.oid = con.conrelid JOIN pg_namespace n ON n.oid = t.relnamespace LEFT JOIN pg_class rt ON rt.oid = con.confrelid CROSS JOIN LATERAL unnest(con.conkey) WITH ORDINALITY k(attnum, ord) JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.attnum LEFT JOIN pg_attribute ra ON ra.attrelid = con.confrelid AND ra.attnum = con.confkey[k.ord] WHERE n.nspname = {} AND t.relname = {} AND con.contype IN ('p','u','f','c') ORDER BY CASE con.contype WHEN 'p' THEN 0 WHEN 'u' THEN 1 WHEN 'f' THEN 2 ELSE 3 END, con.conname, k.ord",
                lit(schema), lit(table)
            ),
            format!(
                "SELECT ic.relname, CASE WHEN ix.indisunique THEN 'Y' ELSE 'N' END, a.attname FROM pg_index ix JOIN pg_class t ON t.oid = ix.indrelid JOIN pg_namespace n ON n.oid = t.relnamespace JOIN pg_class ic ON ic.oid = ix.indexrelid CROSS JOIN LATERAL unnest(ix.indkey) WITH ORDINALITY k(attnum, ord) JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.attnum WHERE n.nspname = {} AND t.relname = {} ORDER BY ic.relname, k.ord",
                lit(schema), lit(table)
            ),
        ),
        // Db2(10-24): TABCONST(P/U/F/K) + KEYCOLUSE + REFERENCES(참조 표) · 인덱스 = INDEXES + INDEXCOLUSE.
        Dialect::Db2 => (
            format!(
                "SELECT CASE tc.type WHEN 'P' THEN 'P' WHEN 'U' THEN 'U' WHEN 'F' THEN 'R' ELSE 'C' END, TRIM(tc.constname), COALESCE(TRIM(k.colname), ''), COALESCE(CASE WHEN r.reftabschema <> tc.tabschema THEN TRIM(r.reftabschema) || '.' ELSE '' END || TRIM(r.reftabname), ''), COALESCE(TRIM(rk.colname), '') FROM SYSCAT.TABCONST tc LEFT JOIN SYSCAT.KEYCOLUSE k ON k.tabschema = tc.tabschema AND k.tabname = tc.tabname AND k.constname = tc.constname LEFT JOIN SYSCAT.REFERENCES r ON r.tabschema = tc.tabschema AND r.tabname = tc.tabname AND r.constname = tc.constname LEFT JOIN SYSCAT.KEYCOLUSE rk ON rk.tabschema = r.reftabschema AND rk.tabname = r.reftabname AND rk.constname = r.refkeyname AND rk.colseq = k.colseq WHERE tc.tabschema = {} AND tc.tabname = {} AND tc.type IN ('P', 'U', 'F', 'K') ORDER BY tc.constname, k.colseq",
                lit(schema), lit(table)
            ),
            format!(
                "SELECT TRIM(i.indname), CASE WHEN i.uniquerule IN ('P','U') THEN 'Y' ELSE 'N' END, TRIM(c.colname) FROM SYSCAT.INDEXES i JOIN SYSCAT.INDEXCOLUSE c ON c.indschema = i.indschema AND c.indname = i.indname WHERE i.tabschema = {} AND i.tabname = {} AND c.colorder <> 'I' ORDER BY i.indname, c.colseq",
                lit(schema), lit(table)
            ),
        ),
        // ★ MySQL 계열(T-528 · 12-05 실서버 재현): 체크 제약은 `key_column_usage`에 행이 없어 안쪽 조인에서 빠졌다 = 제약 목록(탐색기 ·
        //   단일 제약 DDL)에 아예 없었다 → 체크 제약 행을 따로 더한다(컬럼 없음 · 식은 `key_extras`). MySQL 8.0.16+ · MariaDB 10.2+.
        Dialect::Mysql => (
            format!(
                "SELECT x.k, x.n, x.c, x.rt, x.rc FROM (SELECT CASE tc.constraint_type WHEN 'PRIMARY KEY' THEN 'P' WHEN 'UNIQUE' THEN 'U' WHEN 'FOREIGN KEY' THEN 'R' ELSE 'C' END AS k, tc.constraint_name AS n, kcu.column_name AS c, IFNULL(kcu.referenced_table_name, '') AS rt, IFNULL(kcu.referenced_column_name, '') AS rc, kcu.ordinal_position AS pos FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON kcu.constraint_schema = tc.constraint_schema AND kcu.constraint_name = tc.constraint_name AND kcu.table_name = tc.table_name WHERE tc.table_schema = {sc} AND tc.table_name = {tb} UNION ALL SELECT 'C', tc.constraint_name, '', '', '', 0 FROM information_schema.table_constraints tc WHERE tc.table_schema = {sc} AND tc.table_name = {tb} AND tc.constraint_type = 'CHECK') x ORDER BY x.k, x.n, x.pos",
                sc = lit(schema), tb = lit(table)
            ),
            format!(
                "SELECT index_name, CASE WHEN non_unique = 0 THEN 'Y' ELSE 'N' END, column_name FROM information_schema.statistics WHERE table_schema = {} AND table_name = {} ORDER BY index_name, seq_in_index",
                lit(schema), lit(table)
            ),
        ),
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => (
            format!(
                "SELECT CASE tc.constraint_type WHEN 'PRIMARY KEY' THEN 'P' WHEN 'UNIQUE' THEN 'U' WHEN 'FOREIGN KEY' THEN 'R' ELSE 'C' END, tc.constraint_name, kcu.column_name, IFNULL(kcu.referenced_table_name, ''), IFNULL(kcu.referenced_column_name, '') FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON kcu.constraint_schema = tc.constraint_schema AND kcu.constraint_name = tc.constraint_name AND kcu.table_name = tc.table_name WHERE tc.table_schema = {} AND tc.table_name = {} ORDER BY 1, 2, kcu.ordinal_position",
                lit(schema), lit(table)
            ),
            format!(
                "SELECT index_name, CASE WHEN non_unique = 0 THEN 'Y' ELSE 'N' END, column_name FROM information_schema.statistics WHERE table_schema = {} AND table_name = {} ORDER BY index_name, seq_in_index",
                lit(schema), lit(table)
            ),
        ),
        Dialect::Sqlite => {
            let mut d = TableDetail::default();
            let k = keys(s, schema, table)?;
            if !k.pk.is_empty() {
                d.keys.push(KeyDef {
                    name: "PRIMARY KEY".into(),
                    kind: 'P',
                    cols: k.pk,
                    ref_table: None,
                    ref_cols: Vec::new(),
                });
            }
            let fk = query(
                s,
                &format!("PRAGMA foreign_key_list({})", quote_ident(dialect, table)),
            )?;
            // id, seq, table, from, to, … — `to`가 비면(부모 PK 암시) 참조 컬럼 모름 = 폴백.
            for r in &fk.rows {
                let name = format!("FK_{}", cell_i64(&r[0]));
                let (from, to) = (col(r, 3), col(r, 4));
                if let Some(e) = d.keys.iter_mut().find(|e| e.name == name) {
                    e.cols.push(from);
                    if !to.is_empty() {
                        e.ref_cols.push(to);
                    }
                } else {
                    d.keys.push(KeyDef {
                        name,
                        kind: 'R',
                        cols: vec![from],
                        ref_table: Some(col(r, 2)),
                        ref_cols: if to.is_empty() { Vec::new() } else { vec![to] },
                    });
                }
            }
            let il = query(
                s,
                &format!("PRAGMA index_list({})", quote_ident(dialect, table)),
            )?;
            for r in &il.rows {
                let name = col(r, 1);
                let ii = query(
                    s,
                    &format!("PRAGMA index_info({})", quote_ident(dialect, &name)),
                )?;
                let mut cols: Vec<(i64, String)> = ii
                    .rows
                    .iter()
                    .map(|r| (cell_i64(&r[0]), col(r, 2)))
                    .collect();
                cols.sort();
                d.indexes.push(IndexDef {
                    name,
                    unique: cell_i64(&r[2]) == 1,
                    cols: cols.into_iter().map(|(_, n)| n).collect(),
                });
            }
            return Ok(d);
        }
    };
    let cons = query(s, &cons_sql)?;
    let idx = query(s, &idx_sql)?;
    let (comment, col_comments) = comments(s, schema, table);
    Ok(TableDetail {
        keys: fold_defs(&cons.rows),
        indexes: fold_indexes(&idx.rows),
        comment,
        col_comments,
    })
}

// ───────────────────────────────────────────── 오브젝트 목록

/// ★ 테이블처럼 FROM 뒤에 쓸 수 있는 함수인가(`objects()`의 `extra`로 판정 · 09-24): Oracle = `PIPELINED` · SQL Server = 테이블 반환
/// 함수 `IF`/`TF`/`FT` · PostgreSQL = 집합 반환(`SETOF …`). 그 밖·프로시저 = 거짓.
#[must_use]
pub fn table_function(dialect: Dialect, kind: ObjectKind, extra: &str) -> bool {
    if kind != ObjectKind::Function {
        return false;
    }
    match dialect {
        Dialect::Oracle => extra == "PIPELINED",
        // 코드(`IF`/`TF`/`FT` · 이름 인덱스) 또는 `type_desc`(목록 · 10-02 ㉛).
        Dialect::Mssql => matches!(
            extra,
            "IF" | "TF"
                | "FT"
                | "SQL_INLINE_TABLE_VALUED_FUNCTION"
                | "SQL_TABLE_VALUED_FUNCTION"
                | "CLR_TABLE_VALUED_FUNCTION"
        ),
        Dialect::Postgres => extra.starts_with("SETOF"),
        _ => false,
    }
}

fn oracle_type(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Table => "TABLE",
        ObjectKind::View => "VIEW",
        ObjectKind::MaterializedView => "MATERIALIZED VIEW",
        ObjectKind::Procedure => "PROCEDURE",
        ObjectKind::Function => "FUNCTION",
        ObjectKind::Package => "PACKAGE",
        ObjectKind::PackageBody => "PACKAGE BODY",
        ObjectKind::Sequence => "SEQUENCE",
        ObjectKind::Trigger => "TRIGGER",
        ObjectKind::Index => "INDEX",
        ObjectKind::Synonym => "SYNONYM",
        ObjectKind::Type => "TYPE",
        ObjectKind::JavaClass => "JAVA CLASS",
        ObjectKind::Queue => "QUEUE",
        ObjectKind::DbLink => "DATABASE LINK",
        ObjectKind::Job | ObjectKind::SchedulerJob => "JOB",
        ObjectKind::SchedulerProgram => "PROGRAM",
        ObjectKind::SchemaTrigger => "TRIGGER",
        // Oracle에 없는 종류 — 질의는 빈 목록을 낸다.
        ObjectKind::ExternalTable
        | ObjectKind::ForeignTable
        | ObjectKind::Aggregate
        | ObjectKind::Extension
        | ObjectKind::EventTrigger
        | ObjectKind::Database
        | ObjectKind::DbUser
        | ObjectKind::DbRole
        | ObjectKind::LinkedServer
        | ObjectKind::Schema
        | ObjectKind::Login
        | ObjectKind::ServerRole
        | ObjectKind::Credential
        | ObjectKind::CryptoProvider
        | ObjectKind::ServerAudit
        | ObjectKind::AuditSpec
        | ObjectKind::BackupDevice
        | ObjectKind::Endpoint
        | ObjectKind::ServerTrigger
        | ObjectKind::Filegroup
        | ObjectKind::PartitionScheme
        | ObjectKind::PartitionFunction
        | ObjectKind::DbSnapshot => "",
    }
}

/// 스키마의 한 종류 오브젝트 목록(이름 순).
pub fn objects(
    s: &mut dyn Session,
    schema: &str,
    kind: ObjectKind,
) -> Result<Vec<ObjectInfo>, DbError> {
    let dialect = s.dialect();
    let rows: Vec<(String, String, String, String)> = match dialect {
        Dialect::Oracle => {
            // ★ 83 §1 방언 고유 종류(09-25) — 사전 뷰 하나씩 · 상태는 있는 것만.
            let special: Option<String> = match kind {
                ObjectKind::Queue => Some(format!(
                    "SELECT name, '', '', queue_type || ' · ' || queue_table FROM all_queues WHERE owner = {} ORDER BY name",
                    lit(schema)
                )),
                ObjectKind::DbLink => Some(format!(
                    "SELECT db_link, '', TO_CHAR(created, 'YYYY-MM-DD HH24:MI:SS'), NVL(host, '') FROM all_db_links WHERE owner = {} ORDER BY db_link",
                    lit(schema)
                )),
                ObjectKind::Job => Some(format!(
                    "SELECT TO_CHAR(job), CASE WHEN broken = 'Y' THEN 'BROKEN' ELSE '' END, TO_CHAR(last_date, 'YYYY-MM-DD HH24:MI:SS'), SUBSTR(what, 1, 80) FROM all_jobs WHERE schema_user = {} ORDER BY job",
                    lit(schema)
                )),
                ObjectKind::SchedulerJob => Some(format!(
                    "SELECT job_name, CASE WHEN enabled = 'FALSE' THEN 'DISABLED' ELSE NVL(state, '') END, TO_CHAR(last_start_date, 'YYYY-MM-DD HH24:MI:SS'), NVL(job_type, '') FROM all_scheduler_jobs WHERE owner = {} ORDER BY job_name",
                    lit(schema)
                )),
                ObjectKind::SchedulerProgram => Some(format!(
                    "SELECT program_name, CASE WHEN enabled = 'FALSE' THEN 'DISABLED' ELSE '' END, '', NVL(program_type, '') FROM all_scheduler_programs WHERE owner = {} ORDER BY program_name",
                    lit(schema)
                )),
                // 테이블·뷰 트리거 / 스키마·DB 트리거 — 유효성은 ALL_OBJECTS · ENABLED/DISABLED는 부가.
                ObjectKind::Trigger | ObjectKind::SchemaTrigger => Some(format!(
                    "SELECT t.trigger_name, o.status, TO_CHAR(o.last_ddl_time, 'YYYY-MM-DD HH24:MI:SS'), CASE WHEN t.status = 'DISABLED' THEN 'DISABLED · ' ELSE '' END || t.base_object_type || CASE WHEN t.table_name IS NOT NULL THEN ' ' || t.table_name ELSE '' END FROM all_triggers t JOIN all_objects o ON o.owner = t.owner AND o.object_name = t.trigger_name AND o.object_type = 'TRIGGER' WHERE t.owner = {} AND t.base_object_type {} IN ('SCHEMA', 'DATABASE') ORDER BY t.trigger_name",
                    lit(schema),
                    if kind == ObjectKind::SchemaTrigger { "" } else { "NOT" }
                )),
                ObjectKind::ExternalTable
                | ObjectKind::ForeignTable
                | ObjectKind::Aggregate
                | ObjectKind::Extension
                | ObjectKind::EventTrigger
                | ObjectKind::Database
                | ObjectKind::DbUser
                | ObjectKind::DbRole
                | ObjectKind::LinkedServer
                | ObjectKind::Schema
                | ObjectKind::Login
                | ObjectKind::ServerRole
                | ObjectKind::Credential
                | ObjectKind::CryptoProvider
                | ObjectKind::ServerAudit
                | ObjectKind::AuditSpec
                | ObjectKind::BackupDevice
                | ObjectKind::Endpoint
                | ObjectKind::ServerTrigger
                | ObjectKind::Filegroup | ObjectKind::PartitionScheme | ObjectKind::PartitionFunction | ObjectKind::DbSnapshot => return Ok(Vec::new()),
                // ★ 인덱스 = 부가에 **테이블 이름**(탐색기 라벨 `테이블.인덱스` · 사용자 09-30 · PG/MSSQL과 같게) · 유효성은 ALL_OBJECTS.
                ObjectKind::Index => Some(format!(
                    "SELECT i.index_name, NVL(o.status, ''), TO_CHAR(o.last_ddl_time, 'YYYY-MM-DD HH24:MI:SS'), i.table_name FROM all_indexes i LEFT JOIN all_objects o ON o.owner = i.owner AND o.object_name = i.index_name AND o.object_type = 'INDEX' WHERE i.owner = {} AND (i.index_name NOT LIKE 'BIN$%') ORDER BY i.index_name",
                    lit(schema)
                )),
                _ => None,
            };
            // ★ 함수는 `ALL_PROCEDURES.PIPELINED`를 부가에(FROM 자리의 테이블 함수 판정 · 09-24 · 독립 함수 = procedure_name NULL).
            let sql = if let Some(sp) = special {
                sp
            } else if kind == ObjectKind::Function {
                format!(
                    "SELECT o.object_name, o.status, TO_CHAR(o.last_ddl_time, 'YYYY-MM-DD HH24:MI:SS'), CASE WHEN p.pipelined = 'YES' THEN 'PIPELINED' ELSE '' END FROM all_objects o LEFT JOIN all_procedures p ON p.owner = o.owner AND p.object_name = o.object_name AND p.object_type = 'FUNCTION' AND p.procedure_name IS NULL WHERE o.owner = {} AND o.object_type = 'FUNCTION' AND (o.object_name NOT LIKE 'BIN$%') ORDER BY o.object_name",
                    lit(schema)
                )
            } else {
                format!(
                    "SELECT object_name, status, TO_CHAR(last_ddl_time, 'YYYY-MM-DD HH24:MI:SS'), '' FROM all_objects WHERE owner = {} AND object_type = {} AND (object_name NOT LIKE 'BIN$%') ORDER BY object_name",
                    lit(schema),
                    lit(oracle_type(kind))
                )
            };
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), col(r, 3)))
                .collect()
        }
        Dialect::Mssql => {
            // ★ 101 §2(SSMS 골격): 스키마 "" = **모든 스키마**(객체의 schema는 행의 `s.name`) · 그 외 = 그 스키마만.
            //   모든 질의가 5열(이름 · 상태 · 변경 시각 · 부가 · 스키마)로 끝나 한 길로 ObjectInfo가 된다.
            let sch = if schema.is_empty() {
                "1 = 1".to_string()
            } else {
                format!("s.name = {}", lit(schema))
            };
            let sql = match kind {
                ObjectKind::Table | ObjectKind::View | ObjectKind::Procedure | ObjectKind::Function
                | ObjectKind::Trigger | ObjectKind::Sequence | ObjectKind::Synonym => {
                    let types: &str = match kind {
                        ObjectKind::Table => "'U'",
                        ObjectKind::View => "'V'",
                        ObjectKind::Procedure => "'P','PC'",
                        ObjectKind::Function => "'FN','IF','TF','AF','FS','FT'",
                        ObjectKind::Trigger => "'TR','TA'",
                        ObjectKind::Sequence => "'SO'",
                        _ => "'SN'",
                    };
                    format!(
                        "SELECT o.name, '', CONVERT(varchar(19), o.modify_date, 120), o.type_desc, s.name FROM sys.objects o JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE {sch} AND o.type IN ({types}) ORDER BY s.name, o.name"
                    )
                }
                // 인덱스 = 테이블별이 아니라 스키마 전체(DBeaver Indexes 가상 폴더) · 부가 = 테이블 · 유니크.
                ObjectKind::Index => format!(
                    "SELECT i.name, '', '', o.name + CASE WHEN i.is_unique = 1 THEN ' · UNIQUE' ELSE '' END + CASE WHEN i.is_primary_key = 1 THEN ' · PK' ELSE '' END, s.name FROM sys.indexes i JOIN sys.objects o ON o.object_id = i.object_id JOIN sys.schemas s ON s.schema_id = o.schema_id WHERE {sch} AND i.index_id > 0 AND i.is_hypothetical = 0 AND o.type IN ('U','V') ORDER BY s.name, i.name"
                ),
                ObjectKind::ExternalTable => format!(
                    "SELECT t.name, '', CONVERT(varchar(19), t.modify_date, 120), '', s.name FROM sys.external_tables t JOIN sys.schemas s ON s.schema_id = t.schema_id WHERE {sch} ORDER BY s.name, t.name"
                ),
                ObjectKind::Type => format!(
                    "SELECT t.name, '', '', '', s.name FROM sys.types t JOIN sys.schemas s ON s.schema_id = t.schema_id WHERE t.is_user_defined = 1 AND {sch} ORDER BY s.name, t.name"
                ),
                // ★ 101: DDL(데이터베이스) 트리거 · 데이터베이스 · DB 사용자/역할 · 연결된 서버 — 스키마 없음(빈 문자열).
                ObjectKind::SchemaTrigger => "SELECT t.name, CASE WHEN t.is_disabled = 1 THEN 'DISABLED' ELSE '' END, CONVERT(varchar(19), t.modify_date, 120), '', '' FROM sys.triggers t WHERE t.parent_class = 0 ORDER BY t.name".to_string(),
                ObjectKind::Database => "SELECT d.name, d.state_desc, CONVERT(varchar(19), d.create_date, 120), CASE WHEN d.database_id <= 4 THEN 'SYSTEM' ELSE '' END, '' FROM sys.databases d ORDER BY d.name".to_string(),
                ObjectKind::DbUser => "SELECT p.name, '', CONVERT(varchar(19), p.modify_date, 120), p.type_desc, '' FROM sys.database_principals p WHERE p.type IN ('S','U','G','C','K','E','X') AND p.name NOT IN ('sys','INFORMATION_SCHEMA') ORDER BY p.name".to_string(),
                ObjectKind::DbRole => "SELECT p.name, CASE WHEN p.is_fixed_role = 1 THEN 'FIXED' ELSE '' END, CONVERT(varchar(19), p.modify_date, 120), '', '' FROM sys.database_principals p WHERE p.type = 'R' ORDER BY p.is_fixed_role, p.name".to_string(),
                ObjectKind::LinkedServer => "SELECT v.name, '', CONVERT(varchar(19), v.modify_date, 120), ISNULL(v.product, '') + CASE WHEN v.data_source IS NOT NULL AND v.data_source <> '' THEN ' · ' + v.data_source ELSE '' END, '' FROM sys.servers v WHERE v.is_linked = 1 ORDER BY v.name".to_string(),
                // ★ 서버 수준 보안·서버 개체(10-01 ㉖ · 101 §6) — 5열(이름 · 상태 · 수정 · 부가 · '') · 스키마 없음.
                ObjectKind::Login => "SELECT p.name, CASE WHEN p.is_disabled = 1 THEN 'DISABLED' ELSE '' END, CONVERT(varchar(19), p.modify_date, 120), p.type_desc, '' FROM sys.server_principals p WHERE p.type IN ('S','U','G','C','K') AND p.name NOT LIKE '##%' ORDER BY p.name".to_string(),
                ObjectKind::ServerRole => "SELECT p.name, CASE WHEN p.is_fixed_role = 1 THEN 'FIXED' ELSE '' END, CONVERT(varchar(19), p.modify_date, 120), '', '' FROM sys.server_principals p WHERE p.type = 'R' ORDER BY p.is_fixed_role DESC, p.name".to_string(),
                ObjectKind::Credential => "SELECT c.name, '', CONVERT(varchar(19), c.modify_date, 120), ISNULL(c.credential_identity, ''), '' FROM sys.credentials c ORDER BY c.name".to_string(),
                ObjectKind::CryptoProvider => "SELECT p.name, CASE WHEN p.is_enabled = 1 THEN '' ELSE 'DISABLED' END, '', ISNULL(CONVERT(varchar(40), p.version), ''), '' FROM sys.cryptographic_providers p ORDER BY p.name".to_string(),
                ObjectKind::ServerAudit => "SELECT a.name, CASE WHEN a.is_state_enabled = 1 THEN '' ELSE 'DISABLED' END, CONVERT(varchar(19), a.modify_date, 120), a.type_desc, '' FROM sys.server_audits a ORDER BY a.name".to_string(),
                ObjectKind::AuditSpec => "SELECT sp.name, CASE WHEN sp.is_state_enabled = 1 THEN '' ELSE 'DISABLED' END, CONVERT(varchar(19), sp.modify_date, 120), ISNULL(a.name, ''), '' FROM sys.server_audit_specifications sp LEFT JOIN sys.server_audits a ON a.audit_guid = sp.audit_guid ORDER BY sp.name".to_string(),
                ObjectKind::BackupDevice => "SELECT d.name, '', '', d.type_desc + CASE WHEN d.physical_name IS NOT NULL AND d.physical_name <> '' THEN ' · ' + d.physical_name ELSE '' END, '' FROM sys.backup_devices d ORDER BY d.name".to_string(),
                ObjectKind::Endpoint => "SELECT e.name, CASE WHEN e.state_desc = 'STARTED' THEN '' ELSE e.state_desc END, '', e.type_desc + ' · ' + e.protocol_desc, '' FROM sys.endpoints e ORDER BY e.name".to_string(),
                ObjectKind::ServerTrigger => "SELECT t.name, CASE WHEN t.is_disabled = 1 THEN 'DISABLED' ELSE '' END, CONVERT(varchar(19), t.modify_date, 120), t.type_desc, '' FROM sys.server_triggers t ORDER BY t.name".to_string(),
                // ★ 스토리지(T-272 · 11-21) — 메타 세션이 그 DB로 `USE`한 뒤 읽는다 · 5열(이름 · 상태 · 수정 · 부가 · '').
                ObjectKind::Filegroup => "SELECT f.name, '', '', f.type_desc + CASE WHEN f.is_default = 1 THEN ' · DEFAULT' ELSE '' END + CASE WHEN f.is_read_only = 1 THEN ' · READ_ONLY' ELSE '' END, '' FROM sys.filegroups f ORDER BY f.name".to_string(),
                ObjectKind::PartitionScheme => "SELECT ps.name, '', '', ISNULL(pf.name, ''), '' FROM sys.partition_schemes ps LEFT JOIN sys.partition_functions pf ON pf.function_id = ps.function_id ORDER BY ps.name".to_string(),
                ObjectKind::PartitionFunction => "SELECT pf.name, '', CONVERT(varchar(19), pf.modify_date, 120), CONVERT(varchar(12), pf.fanout) + ' partitions · ' + CASE WHEN pf.boundary_value_on_right = 1 THEN 'RIGHT' ELSE 'LEFT' END, '' FROM sys.partition_functions pf ORDER BY pf.name".to_string(),
                // ★ 데이터베이스 스냅샷(T-272 · 11-21 · 서버 수준) = 원본이 있는 DB · 수정 칸 = 뜬 시각 · 부가 = 원본 DB. 실서버 미검증(스냅샷 0).
                ObjectKind::DbSnapshot => "SELECT d.name, CASE WHEN d.state_desc = 'ONLINE' THEN '' ELSE d.state_desc END, CONVERT(varchar(19), d.create_date, 120), ISNULL(src.name, ''), '' FROM sys.databases d LEFT JOIN sys.databases src ON src.database_id = d.source_database_id WHERE d.source_database_id IS NOT NULL ORDER BY d.name".to_string(),
                // 스키마 목록(⑭ · 완성 `DB.` 뒤 · 보안 ▸ 스키마) — 메타 세션이 그 DB로 `USE`한 뒤 읽는다.
                ObjectKind::Schema => "SELECT s.name, '', '', '', '' FROM sys.schemas s WHERE s.schema_id < 16384 AND s.name NOT IN ('sys','INFORMATION_SCHEMA','guest') ORDER BY s.name".to_string(),
                _ => return Ok(Vec::new()),
            };
            return Ok(query(s, &sql)?
                .rows
                .iter()
                .map(|r| {
                    info(
                        &col(r, 4),
                        kind,
                        col(r, 0),
                        col(r, 1),
                        col(r, 2),
                        col(r, 3).trim().to_string(),
                    )
                })
                .collect());
        }
        Dialect::Postgres => {
            let sql = match kind {
                ObjectKind::Table => format!("SELECT c.relname, '', '', c.relkind FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind IN ('r','p') ORDER BY c.relname", lit(schema)),
                ObjectKind::ForeignTable => format!("SELECT c.relname, '', '', COALESCE(fs.srvname, '') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace LEFT JOIN pg_foreign_table ft ON ft.ftrelid = c.oid LEFT JOIN pg_foreign_server fs ON fs.oid = ft.ftserver WHERE n.nspname = {} AND c.relkind = 'f' ORDER BY c.relname", lit(schema)),
                ObjectKind::Aggregate => format!("SELECT p.proname, '', '', pg_get_function_identity_arguments(p.oid) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {} AND p.prokind = 'a' ORDER BY p.proname", lit(schema)),
                // DB 수준(스키마 무관 · 루트 아래 폴더).
                ObjectKind::Extension => "SELECT e.extname, '', '', e.extversion || ' · ' || n.nspname FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace ORDER BY e.extname".to_string(),
                ObjectKind::EventTrigger => "SELECT evtname, CASE WHEN evtenabled = 'D' THEN 'DISABLED' ELSE '' END, '', evtevent FROM pg_event_trigger ORDER BY evtname".to_string(),
                ObjectKind::View => format!("SELECT c.relname, '', '', '' FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind = 'v' ORDER BY c.relname", lit(schema)),
                ObjectKind::MaterializedView => format!("SELECT c.relname, '', '', '' FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind = 'm' ORDER BY c.relname", lit(schema)),
                ObjectKind::Sequence => format!("SELECT c.relname, '', '', '' FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND c.relkind = 'S' ORDER BY c.relname", lit(schema)),
                ObjectKind::Index => format!("SELECT c.relname, '', '', t.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid JOIN pg_class t ON t.oid = i.indrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} ORDER BY c.relname", lit(schema)),
                ObjectKind::Procedure | ObjectKind::Function => format!(
                    "SELECT p.proname, '', '', CASE WHEN p.proretset THEN 'SETOF ' ELSE '' END || pg_get_function_identity_arguments(p.oid) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {} AND p.prokind = '{}' ORDER BY p.proname",
                    lit(schema),
                    if kind == ObjectKind::Procedure { 'p' } else { 'f' }
                ),
                ObjectKind::Trigger => format!("SELECT t.tgname, '', '', c.relname FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {} AND NOT t.tgisinternal ORDER BY t.tgname", lit(schema)),
                ObjectKind::Type => format!("SELECT t.typname, '', '', t.typtype FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace WHERE n.nspname = {} AND t.typtype IN ('c','e','d','r') AND NOT EXISTS (SELECT 1 FROM pg_class c WHERE c.reltype = t.oid AND c.relkind <> 'c') ORDER BY t.typname", lit(schema)),
                _ => return Ok(Vec::new()),
            };
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), col(r, 3)))
                .collect()
        }
        // ★ Db2(10-24 · D-359): SYSCAT — 표/뷰/MQT/별칭 = TABLES.type · 루틴 = ROUTINES(상태 valid · 부가 = specificname) · 트리거 · 시퀀스 · 인덱스.
        Dialect::Db2 => {
            let tables = |t: &str| {
                format!(
                    "SELECT TRIM(tabname), CASE status WHEN 'X' THEN 'INOPERATIVE' WHEN 'C' THEN 'CHECK PENDING' ELSE '' END, VARCHAR_FORMAT(alter_time, 'YYYY-MM-DD HH24:MI:SS'), CASE WHEN type = 'A' THEN TRIM(base_tabschema) || '.' || TRIM(base_tabname) ELSE '' END FROM SYSCAT.TABLES WHERE tabschema = {} AND type = '{t}' ORDER BY tabname",
                    lit(schema)
                )
            };
            let sql = match kind {
                ObjectKind::Table => tables("T"),
                ObjectKind::View => tables("V"),
                ObjectKind::MaterializedView => tables("S"),
                ObjectKind::Synonym => tables("A"),
                ObjectKind::Procedure | ObjectKind::Function => format!(
                    "SELECT TRIM(routinename), CASE valid WHEN 'N' THEN 'INVALID' WHEN 'X' THEN 'INOPERATIVE' ELSE '' END, VARCHAR_FORMAT(alter_time, 'YYYY-MM-DD HH24:MI:SS'), TRIM(specificname) FROM SYSCAT.ROUTINES WHERE routineschema = {} AND routinetype = {} AND routinemodulename IS NULL ORDER BY routinename, specificname",
                    lit(schema),
                    lit(if kind == ObjectKind::Procedure { "P" } else { "F" })
                ),
                ObjectKind::Trigger => format!(
                    "SELECT TRIM(trigname), CASE valid WHEN 'N' THEN 'INVALID' WHEN 'X' THEN 'INOPERATIVE' ELSE '' END, VARCHAR_FORMAT(create_time, 'YYYY-MM-DD HH24:MI:SS'), TRIM(tabname) FROM SYSCAT.TRIGGERS WHERE trigschema = {} ORDER BY trigname",
                    lit(schema)
                ),
                ObjectKind::Sequence => format!(
                    "SELECT TRIM(seqname), '', VARCHAR_FORMAT(alter_time, 'YYYY-MM-DD HH24:MI:SS'), '' FROM SYSCAT.SEQUENCES WHERE seqschema = {} AND seqtype = 'S' ORDER BY seqname",
                    lit(schema)
                ),
                ObjectKind::Index => format!(
                    "SELECT TRIM(indname), '', VARCHAR_FORMAT(create_time, 'YYYY-MM-DD HH24:MI:SS'), TRIM(tabname) || CASE uniquerule WHEN 'P' THEN ' · PK' WHEN 'U' THEN ' · UNIQUE' ELSE '' END FROM SYSCAT.INDEXES WHERE indschema = {} ORDER BY indname",
                    lit(schema)
                ),
                _ => return Ok(Vec::new()),
            };
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), col(r, 3)))
                .collect()
        }
        Dialect::Mysql => {
            let sql = match kind {
                ObjectKind::Table => format!("SELECT table_name, '', DATE_FORMAT(update_time, '%Y-%m-%d %H:%i:%s'), '' FROM information_schema.tables WHERE table_schema = {} AND table_type = 'BASE TABLE' ORDER BY table_name", lit(schema)),
                ObjectKind::View => format!("SELECT table_name, '', '', '' FROM information_schema.views WHERE table_schema = {} ORDER BY table_name", lit(schema)),
                ObjectKind::Procedure | ObjectKind::Function => format!("SELECT routine_name, '', DATE_FORMAT(last_altered, '%Y-%m-%d %H:%i:%s'), '' FROM information_schema.routines WHERE routine_schema = {} AND routine_type = '{}' ORDER BY routine_name", lit(schema), if kind == ObjectKind::Procedure { "PROCEDURE" } else { "FUNCTION" }),
                ObjectKind::Trigger => format!("SELECT trigger_name, '', '', event_object_table FROM information_schema.triggers WHERE trigger_schema = {} ORDER BY trigger_name", lit(schema)),
                // MariaDB 시퀀스(T-525 · 12-08 · MariaDB 11.4 실서버로 확인): 사전에는 `TABLE_TYPE = 'SEQUENCE'`인 테이블로 나온다 · MySQL = 0행.
                ObjectKind::Sequence => format!("SELECT table_name, '', '', '' FROM information_schema.tables WHERE table_schema = {} AND table_type = 'SEQUENCE' ORDER BY table_name", lit(schema)),
                _ => return Ok(Vec::new()),
            };
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), col(r, 3)))
                .collect()
        }
        Dialect::Sqlite => {
            let ty = match kind {
                ObjectKind::Table => "table",
                ObjectKind::View => "view",
                ObjectKind::Index => "index",
                ObjectKind::Trigger => "trigger",
                _ => return Ok(Vec::new()),
            };
            let sql = format!(
                "SELECT name, '', '', tbl_name FROM sqlite_master WHERE type = '{ty}' AND name NOT LIKE 'sqlite_%' ORDER BY name"
            );
            query(s, &sql)?
                .rows
                .iter()
                .map(|r| (col(r, 0), col(r, 1), col(r, 2), col(r, 3)))
                .collect()
        }
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => {
            let tt = match kind {
                ObjectKind::Table => "BASE TABLE",
                ObjectKind::View => "VIEW",
                _ => return Ok(Vec::new()),
            };
            // ★ 드라이버 카탈로그(SQLTables)가 있으면 그것이 원천: `SYSTEM TABLE`도 표로(extra = 드라이버 종류 표기).
            if let Some(ts) = s.catalog_tables(Some(odbc_schema_arg(schema)))? {
                let want_view = matches!(kind, ObjectKind::View);
                let mut rows: Vec<(String, String, String, String)> = ts
                    .into_iter()
                    .filter(|t| odbc_schema_label(&t.schema) == schema)
                    .filter(|t| t.kind.to_ascii_uppercase().contains("VIEW") == want_view)
                    .map(|t| (t.name, String::new(), String::new(), t.kind))
                    .collect();
                rows.sort();
                rows
            } else {
                let sql = format!(
                "SELECT table_name, '', '', '' FROM information_schema.tables WHERE table_schema = {} AND table_type = '{tt}' ORDER BY table_name",
                lit(schema)
            );
                query(s, &sql)?
                    .rows
                    .iter()
                    .map(|r| (col(r, 0), col(r, 1), col(r, 2), col(r, 3)))
                    .collect()
            }
        }
    };
    Ok(rows
        .into_iter()
        .map(|(name, status, modified, extra)| info(schema, kind, name, status, modified, extra))
        .collect())
}

fn info(
    schema: &str,
    kind: ObjectKind,
    name: String,
    status: String,
    modified: String,
    extra: String,
) -> ObjectInfo {
    ObjectInfo {
        db: String::new(),
        schema: schema.to_string(),
        name,
        kind,
        status,
        modified,
        extra,
    }
}

// ───────────────────────────────────────────── 컬럼

/// 기저 타입 + 길이/정밀도/scale → 표시·DDL·적재가 같이 쓰는 타입 글(`decimal(12,2)` · `nvarchar(30)` · T-309 nsql-run 적재 경로도 재사용).
pub fn fmt_type(base: &str, len: &str, prec: &str, scale: &str) -> String {
    let up = base.to_ascii_uppercase();
    let (len, prec, scale) = (len.trim(), prec.trim(), scale.trim());
    if !prec.is_empty() && prec != "0" && (up.contains("NUM") || up.contains("DEC")) {
        if !scale.is_empty() && scale != "0" {
            format!("{base}({prec},{scale})")
        } else {
            format!("{base}({prec})")
        }
    } else if !len.is_empty()
        && len != "0"
        && len != "-1"
        && (up.contains("CHAR") || up.contains("BINARY") || up.contains("RAW"))
    {
        format!("{base}({len})")
    } else {
        base.to_string()
    }
}

/// 테이블/뷰의 컬럼(위치 순).
pub fn columns(s: &mut dyn Session, schema: &str, table: &str) -> Result<Vec<ColumnInfo>, DbError> {
    // ★ ODBC 드라이버 카탈로그(SQLColumns · T-383 2차) — 있으면 그것이 원천.
    if matches!(
        s.dialect(),
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access
    ) {
        if let Some(cs) = s.catalog_columns(Some(odbc_schema_arg(schema)), table)? {
            return Ok(cs
                .into_iter()
                .map(|c| ColumnInfo {
                    data_type: odbc_type_label(&c),
                    name: c.name,
                    nullable: c.nullable.unwrap_or(true),
                    position: c.position,
                    default: c.default,
                })
                .collect());
        }
    }
    let dialect = s.dialect();
    let sql = match dialect {
        Dialect::Oracle => format!(
            "SELECT column_name, data_type, CASE WHEN char_used = 'C' THEN char_length ELSE data_length END, data_precision, data_scale, nullable, column_id, '' FROM all_tab_columns WHERE owner = {} AND table_name = {} ORDER BY column_id",
            lit(schema),
            lit(table)
        ),
        Dialect::Mssql => format!(
            "SELECT c.name, t.name, CASE WHEN t.name IN ('nchar','nvarchar') AND c.max_length > 0 THEN c.max_length / 2 ELSE c.max_length END, c.precision, c.scale, CASE WHEN c.is_nullable = 1 THEN 'Y' ELSE 'N' END, c.column_id, ISNULL(d.definition, '') FROM sys.all_columns c JOIN sys.types t ON t.user_type_id = c.user_type_id LEFT JOIN sys.default_constraints d ON d.object_id = c.default_object_id WHERE c.object_id = OBJECT_ID({}) ORDER BY c.column_id",
            lit(&format!("{}.{}", quote_ident(dialect, schema), quote_ident(dialect, table)))
        ),
        // Db2(10-24): SYSCAT.COLUMNS(length = 문자 길이이자 정밀도 · "DEFAULT"는 예약어라 인용).
        Dialect::Db2 => format!(
            "SELECT TRIM(colname), TRIM(typename), length, length, scale, CASE nulls WHEN 'Y' THEN 'YES' ELSE 'NO' END, colno + 1, COALESCE(VARCHAR(\"DEFAULT\", 4000), '') FROM SYSCAT.COLUMNS WHERE tabschema = {} AND tabname = {} ORDER BY colno",
            lit(schema),
            lit(table)
        ),
        Dialect::Postgres | Dialect::Mysql | Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => format!(
            "SELECT column_name, data_type, character_maximum_length, numeric_precision, numeric_scale, is_nullable, ordinal_position, column_default FROM information_schema.columns WHERE table_schema = {} AND table_name = {} ORDER BY ordinal_position",
            lit(schema),
            lit(table)
        ),
        Dialect::Sqlite => {
            // ★ T-530: `table_info`는 생성 컬럼을 내지 않는다 → `table_xinfo`(끝에 hidden: 0 보통 · 1 가상 테이블의 숨은 컬럼 ·
            //   2 VIRTUAL 생성 · 3 STORED 생성) — 가상 테이블의 숨은 컬럼(1)만 뺀다(`SELECT *`에 나오는 것과 같은 목록).
            let rs = query(s, &format!("PRAGMA table_xinfo({})", quote_ident(dialect, table)))?;
            // cid, name, type, notnull, dflt_value, pk, hidden
            return Ok(rs
                .rows
                .iter()
                .filter(|r| r.get(6).map_or(0, cell_i64) != 1)
                .map(|r| ColumnInfo {
                    name: col(r, 1),
                    data_type: sqlite_plain_type(&col(r, 2)),
                    nullable: col(r, 3) == "0",
                    position: cell_i64(&r[0]) + 1,
                    default: col(r, 4),
                })
                .collect());
        }
    };
    let rs = query(s, &sql)?;
    Ok(rs
        .rows
        .iter()
        .map(|r| ColumnInfo {
            name: col(r, 0),
            data_type: fmt_type(&col(r, 1), &col(r, 2), &col(r, 3), &col(r, 4)),
            nullable: truthy(&col(r, 5)),
            position: r.get(6).map(cell_i64).unwrap_or(0),
            default: col(r, 7),
        })
        .collect())
}

/// ★ 패키지 멤버(Oracle · 09-24 패키지 테이블 함수 ②): 이름 · 종류(`PROCEDURE` · `FUNCTION → 타입` · `TABLE FUNCTION → 타입` =
/// `PIPELINED` 또는 컬렉션 반환 = FROM 뒤에 쓸 수 있음) · 순번 = `subprogram_id`. 메타에는 그 패키지의 "컬럼"으로 든다(단일 원천 ·
/// 지연 적재·회수 그대로). 패키지가 없는 DBMS = 빈 목록.
pub fn package_members(
    s: &mut dyn Session,
    owner: &str,
    package: &str,
) -> Result<Vec<PackageMember>, DbError> {
    if s.dialect() != Dialect::Oracle {
        return Ok(Vec::new());
    }
    // ★ `p.overload`(10-10 사용자 "오버로드된 PRC_RUN_ALL 둘이 같은 인자로 보인다"): 같은 이름의 멤버는 `subprogram_id`와 `overload`
    //   ('1' · '2' …)로 갈린다 — `ALL_ARGUMENTS.overload`와 같은 번호라 멤버별 인자는 이 값으로 고른다(`tree.rs` Arguments).
    let sql = format!(
        "SELECT p.procedure_name, CASE WHEN a.data_type IS NULL THEN 'PROCEDURE' WHEN p.pipelined = 'YES' OR a.data_type IN ('TABLE', 'PL/SQL TABLE', 'VARRAY') THEN 'TABLE FUNCTION → ' || a.data_type ELSE 'FUNCTION → ' || a.data_type END, p.subprogram_id, NVL(p.overload, ' ') FROM all_procedures p LEFT JOIN all_arguments a ON a.owner = p.owner AND a.package_name = p.object_name AND a.subprogram_id = p.subprogram_id AND a.position = 0 AND a.argument_name IS NULL WHERE p.owner = {} AND p.object_name = {} AND p.object_type = 'PACKAGE' AND p.procedure_name IS NOT NULL ORDER BY p.subprogram_id",
        lit(owner),
        lit(package)
    );
    Ok(query(s, &sql)?
        .rows
        .iter()
        .map(|r| PackageMember {
            name: col(r, 0),
            data_type: col(r, 1),
            subprogram_id: r.get(2).map(cell_i64).unwrap_or(0),
            overload: col(r, 3).trim().to_string(),
        })
        .collect())
}

/// Oracle 패키지 공개 멤버 하나(`package_members`). `overload` = `ALL_PROCEDURES.OVERLOAD`('1' · '2' … · 오버로드가 아니면 빈 글) —
/// 같은 이름 멤버를 가르는 열쇠(`ALL_ARGUMENTS.overload`와 같은 번호).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageMember {
    pub name: String,
    /// `PROCEDURE` · `FUNCTION → 타입` · `TABLE FUNCTION → 타입`.
    pub data_type: String,
    pub subprogram_id: i64,
    pub overload: String,
}

impl PackageMember {
    /// 메타(인텔리센스 "패키지의 컬럼")용 모양 — 순번 = `subprogram_id`.
    #[must_use]
    pub fn as_column(&self) -> ColumnInfo {
        ColumnInfo {
            name: self.name.clone(),
            data_type: self.data_type.clone(),
            nullable: false,
            position: self.subprogram_id,
            default: String::new(),
        }
    }
}

// ───────────────────────────────────────────── 소스(DDL)

/// 오브젝트 소스 — 프로시저/함수/패키지/트리거/타입은 `CREATE OR REPLACE …` 전문, 뷰는 `CREATE OR REPLACE VIEW … AS …`,
/// 테이블은 DDL(Oracle `DBMS_METADATA` · 그 외 컬럼으로 생성). 편집기에 열어 고친 뒤 실행하면 곧 재컴파일.
pub fn source(
    s: &mut dyn Session,
    schema: &str,
    kind: ObjectKind,
    name: &str,
) -> Result<String, DbError> {
    source_with(s, schema, kind, name, SourceOpts::default())
}

/// 소스 열기 옵션(09-30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceOpts {
    /// ★ 머리 줄에 **소유 스키마를 붙인다**(`CREATE OR REPLACE PROCEDURE APPDB_SB.SP_X` · DBeaver와 같음 · 기본 켬 · 사용자 09-30):
    /// 같은 이름이 여러 스키마에 있을 때 현재 스키마에 덮어쓰는 사고를 막는다. 끄면 `ALL_SOURCE` 이름 그대로.
    pub qualify: bool,
}

impl Default for SourceOpts {
    fn default() -> Self {
        Self { qualify: true }
    }
}

/// 꺼 둔 SQL Server 트리거를 다시 끄는 문장(순수 · 12-31): DML 트리거 = `DISABLE TRIGGER [s].[t] ON [ps].[pt];` ·
/// DDL(데이터베이스) 트리거 = `… ON DATABASE;`. 부모 표를 모르면 빈 글(틀린 문장을 내지 않는다). 끝에 `GO`.
fn mssql_disable_trigger(
    ddl_trigger: bool,
    schema: &str,
    name: &str,
    parent_schema: &str,
    parent_table: &str,
) -> String {
    let d = Dialect::Mssql;
    if ddl_trigger {
        return format!(
            "DISABLE TRIGGER {} ON DATABASE;\nGO\n",
            quote_ident(d, name)
        );
    }
    if parent_schema.is_empty() || parent_table.is_empty() {
        return String::new();
    }
    format!(
        "DISABLE TRIGGER {}.{} ON {}.{};\nGO\n",
        quote_ident(d, schema),
        quote_ident(d, name),
        quote_ident(d, parent_schema),
        quote_ident(d, parent_table)
    )
}

/// SQL Server 모듈의 저장된 세션 옵션을 DDL 에 보존(순수 · 12-31): `ANSI_NULLS` · `QUOTED_IDENTIFIER` 는 **만들 때의 세션 값**이
/// 모듈에 박힌다 — OFF 로 만든 모듈을 그냥 다시 만들면 ON 이 된다. OFF 인 것만 앞에 `SET … OFF` · 뒤에 `SET … ON`(세션 원복)을 두른다.
/// 둘 다 ON(대부분)이면 본문 그대로.
#[must_use]
pub fn mssql_wrap_set_options(body: &str, ansi_nulls: bool, quoted_identifier: bool) -> String {
    let off: Vec<&str> = [
        (ansi_nulls, "ANSI_NULLS"),
        (quoted_identifier, "QUOTED_IDENTIFIER"),
    ]
    .into_iter()
    .filter(|(on, _)| !on)
    .map(|(_, n)| n)
    .collect();
    if off.is_empty() {
        return body.to_string();
    }
    let mut out = String::new();
    for n in &off {
        out.push_str(&format!("SET {n} OFF\nGO\n"));
    }
    out.push_str(body);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    for n in &off {
        out.push_str(&format!("SET {n} ON\nGO\n"));
    }
    out
}

/// ★ Oracle PL/SQL 머리 줄 정규화(09-30 · 사용자 "중간 공백 없이 Space 1개 · 원본 스키마를 붙여서"): `ALL_SOURCE` 1행
/// `PROCEDURE          SP_X(` → `PROCEDURE APPDB_SB.SP_X(`. 종류 단어(`PACKAGE BODY` · `TYPE BODY` 포함)와 이름 사이 공백 = 1칸 ·
/// 이름 뒤는 원문 그대로(`(`가 붙어 있으면 붙인 채 · 공백이면 1칸). 이미 `A.B`로 한정돼 있으면 스키마를 덧붙이지 않는다 ·
/// 순수 함수(시험 대상) — 나머지 줄은 손대지 않는다.
#[must_use]
pub fn normalize_plsql_header(body: &str, schema: &str, qualify: bool) -> String {
    let (first, rest) = match body.split_once('\n') {
        Some((f, r)) => (f, Some(r)),
        None => (body, None),
    };
    let first = first.trim_end_matches('\r');
    let t = first.trim_start();
    // 종류 단어: 1개 또는 `PACKAGE BODY`/`TYPE BODY` 2개.
    let mut words = t.split_whitespace();
    let Some(k1) = words.next() else {
        return body.to_string();
    };
    let k1u = k1.to_ascii_uppercase();
    if !matches!(
        k1u.as_str(),
        "PROCEDURE" | "FUNCTION" | "PACKAGE" | "TRIGGER" | "TYPE"
    ) {
        return body.to_string();
    }
    let mut kind = k1.to_string();
    let mut after = t[k1.len()..].trim_start();
    if matches!(k1u.as_str(), "PACKAGE" | "TYPE") {
        if let Some(w2) = after.split_whitespace().next() {
            if w2.eq_ignore_ascii_case("BODY") {
                kind.push(' ');
                kind.push_str(w2);
                after = after[w2.len()..].trim_start();
            }
        }
    }
    // 이름 = 공백·`(` 전까지(따옴표 이름 포함 · `A.B`도 한 토큰).
    let name_end = after
        .find(|c: char| c.is_whitespace() || c == '(')
        .unwrap_or(after.len());
    let name = &after[..name_end];
    if name.is_empty() {
        return body.to_string();
    }
    let tail = &after[name_end..];
    let qualified = if qualify && !name.contains('.') && !schema.is_empty() {
        let plain = schema
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '_' | '$' | '#'));
        if plain {
            format!("{schema}.{name}")
        } else {
            format!("\"{schema}\".{name}")
        }
    } else {
        name.to_string()
    };
    let tail = if tail.starts_with('(') || tail.is_empty() {
        tail.to_string()
    } else {
        format!(" {}", tail.trim_start())
    };
    let head = format!("{kind} {qualified}{tail}");
    match rest {
        Some(r) => format!("{head}\n{r}"),
        None => head,
    }
}

/// Oracle 식별자 표기: 대문자 식별자면 그대로 · 아니면 따옴표.
fn oracle_ident(name: &str) -> String {
    let plain = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '_' | '$' | '#'));
    if plain {
        name.to_string()
    } else {
        format!("\"{name}\"")
    }
}

/// 따옴표·백틱·대괄호를 벗긴 맨 이름.
fn bare_ident(tok: &str) -> &str {
    tok.trim_matches(|c| matches!(c, '"' | '`' | '[' | ']'))
}

/// ★ 트리거 본문의 `ON <테이블>`을 소유 스키마로 한정(09-30 보수적 생성 · Oracle/PG/MySQL 공통 · 순수 함수): 첫 번째로 만나는
/// 단어 `ON` 뒤의 이름이 `table`(대소문자 무시 · 따옴표 무시)이고 `.`이 없으면 `ON {owner}.{원래 표기}`. 그 밖은 그대로.
#[must_use]
pub fn qualify_on_table(body: &str, owner: &str, table: &str) -> String {
    let up = body.to_ascii_uppercase();
    let mut from = 0usize;
    while let Some(p) = up[from..].find("ON") {
        let at = from + p;
        let before_ok = at == 0
            || !up.as_bytes()[at - 1].is_ascii_alphanumeric() && up.as_bytes()[at - 1] != b'_';
        let after = &body[at + 2..];
        let ws = after.len() - after.trim_start().len();
        if before_ok && ws > 0 {
            let rest = after.trim_start();
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '(' || c == ';')
                .unwrap_or(rest.len());
            let tok = &rest[..end];
            if !tok.contains('.') && bare_ident(tok).eq_ignore_ascii_case(table) {
                let start = at + 2 + ws;
                let stop = start + end;
                return format!("{}{owner}.{}{}", &body[..start], tok, &body[stop..]);
            }
            // `ON` 뒤가 테이블이 아니면(`ON SCHEMA` · 조인 `ON a.b = c`) 다음 `ON`으로.
        }
        from = at + 2;
    }
    body.to_string()
}

/// ★ PG 트리거의 `EXECUTE FUNCTION|PROCEDURE <이름>(`을 함수 스키마로 한정(10-01 · 순수 함수): 이름에 `.`이 없을 때만.
#[must_use]
pub fn qualify_exec_function(body: &str, owner: &str, fname: &str) -> String {
    let up = body.to_ascii_uppercase();
    for kw in ["EXECUTE FUNCTION ", "EXECUTE PROCEDURE "] {
        if let Some(p) = up.find(kw) {
            let start = p + kw.len();
            let rest = &body[start..];
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '(')
                .unwrap_or(rest.len());
            let tok = &rest[..end];
            if !tok.contains('.') && bare_ident(tok).eq_ignore_ascii_case(fname) {
                return format!("{}{owner}.{}{}", &body[..start], tok, &body[start + end..]);
            }
            return body.to_string();
        }
    }
    body.to_string()
}

/// ★ T-SQL 머리 줄 스키마 한정(09-30 · 순수 함수): 첫 `CREATE [OR ALTER] PROCEDURE|PROC|FUNCTION|VIEW|TRIGGER <이름>`의 이름에
/// `.`이 없으면 `[schema].<이름>`. 주석·앞 문장은 건드리지 않는다.
#[must_use]
pub fn qualify_tsql_header(body: &str, schema: &str) -> String {
    let up = body.to_ascii_uppercase();
    let mut from = 0usize;
    while let Some(p) = up[from..].find("CREATE") {
        let at = from + p;
        let before_ok = at == 0
            || !(up.as_bytes()[at - 1].is_ascii_alphanumeric() || up.as_bytes()[at - 1] == b'_');
        let mut pos = at + 6;
        if before_ok {
            let mut toks: Vec<(usize, usize)> = Vec::new();
            // 최대 4 토큰(OR ALTER KIND NAME)
            let mut cur = pos;
            for _ in 0..4 {
                let rest = &body[cur..];
                let ws = rest.len() - rest.trim_start().len();
                let t0 = cur + ws;
                let rest = &body[t0..];
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '(')
                    .unwrap_or(rest.len());
                if end == 0 {
                    break;
                }
                toks.push((t0, t0 + end));
                cur = t0 + end;
            }
            let word = |i: usize| toks.get(i).map(|(a, b)| up[*a..*b].to_string());
            let mut k = 0;
            if word(0).as_deref() == Some("OR") && word(1).as_deref() == Some("ALTER") {
                k = 2;
            }
            if let Some(kind) = word(k) {
                if matches!(
                    kind.as_str(),
                    "PROCEDURE" | "PROC" | "FUNCTION" | "VIEW" | "TRIGGER"
                ) {
                    if let Some((a, b)) = toks.get(k + 1).copied() {
                        let name = &body[a..b];
                        if !name.contains('.') {
                            return format!("{}[{schema}].{}{}", &body[..a], name, &body[b..]);
                        }
                        return body.to_string();
                    }
                }
            }
            pos = at + 6;
        }
        from = pos;
    }
    body.to_string()
}

/// ★ MySQL `SHOW CREATE PROCEDURE|FUNCTION|TRIGGER` 머리 줄 스키마 한정(09-30 · 순수 함수): `PROCEDURE \`p\`(` → `PROCEDURE \`db\`.\`p\`(` ·
/// 트리거는 `ON \`t\``도 `ON \`db\`.\`t\``(다음 단어 `FOR` 앞까지의 이름).
#[must_use]
pub fn qualify_mysql_header(body: &str, schema: &str) -> String {
    let up = body.to_ascii_uppercase();
    let mut out = body.to_string();
    for kw in ["PROCEDURE ", "FUNCTION ", "TRIGGER "] {
        if let Some(p) = up.find(kw) {
            let start = p + kw.len();
            let rest = &body[start..];
            let ws = rest.len() - rest.trim_start().len();
            let t0 = start + ws;
            let rest = &body[t0..];
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '(')
                .unwrap_or(rest.len());
            let name = &body[t0..t0 + end];
            if !name.is_empty() && !name.contains('.') {
                out = format!("{}`{schema}`.{}{}", &body[..t0], name, &body[t0 + end..]);
            }
            break;
        }
    }
    if up.contains("TRIGGER ") {
        // ON <table> — 트리거 본문의 첫 `ON`(FOR EACH ROW 앞).
        let up2 = out.to_ascii_uppercase();
        if let Some(p) = up2.find(" ON ") {
            let start = p + 4;
            let rest = &out[start..];
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '(')
                .unwrap_or(rest.len());
            let name = &out[start..start + end];
            if !name.is_empty() && !name.contains('.') {
                out = format!(
                    "{}`{schema}`.{}{}",
                    &out[..start],
                    name,
                    &out[start + end..]
                );
            }
        }
    }
    out
}

/// ★ 객체 삭제 문(10-01 · 탐색기 ▸ Delete… · D-234 보수형 = CASCADE/PURGE 없음 · 종속이 있으면 서버 오류 그대로). 지원 안 하는
/// 종류 = `None`. PG 트리거는 `ON 표`(`extra` = 표 이름) · SQL Server 인덱스는 `ON 표`(`extra` 첫 조각) · PG 루틴은 서명(`extra`)이 있으면 붙인다.
#[must_use]
pub fn drop_sql(dialect: Dialect, o: &ObjectInfo) -> Option<String> {
    let q = qualified(dialect, &o.schema, &o.name);
    let qn = quote_ident(dialect, &o.name);
    let table_of_extra = || o.extra.split(" · ").next().unwrap_or("").trim().to_string();
    let sql = match o.kind {
        ObjectKind::Table | ObjectKind::ExternalTable | ObjectKind::ForeignTable => {
            if o.kind == ObjectKind::ForeignTable {
                format!("DROP FOREIGN TABLE {q}")
            } else {
                format!("DROP TABLE {q}")
            }
        }
        ObjectKind::View => format!("DROP VIEW {q}"),
        ObjectKind::MaterializedView => match dialect {
            Dialect::Mssql => format!("DROP VIEW {q}"),
            _ => format!("DROP MATERIALIZED VIEW {q}"),
        },
        ObjectKind::Procedure | ObjectKind::Function => {
            let kw = if o.kind == ObjectKind::Procedure {
                "PROCEDURE"
            } else {
                "FUNCTION"
            };
            if dialect == Dialect::Postgres && !o.extra.is_empty() && !o.extra.contains('.') {
                format!("DROP {kw} {q}({})", o.extra)
            } else {
                format!("DROP {kw} {q}")
            }
        }
        ObjectKind::Package => format!("DROP PACKAGE {q}"),
        ObjectKind::PackageBody => format!("DROP PACKAGE BODY {q}"),
        ObjectKind::Sequence => format!("DROP SEQUENCE {q}"),
        ObjectKind::Synonym => format!("DROP SYNONYM {q}"),
        ObjectKind::Type => format!("DROP TYPE {q}"),
        ObjectKind::Trigger => match dialect {
            Dialect::Postgres => {
                let t = table_of_extra();
                if t.is_empty() {
                    return None;
                }
                format!("DROP TRIGGER {qn} ON {}", qualified(dialect, &o.schema, &t))
            }
            Dialect::Sqlite => format!("DROP TRIGGER {qn}"),
            _ => format!("DROP TRIGGER {q}"),
        },
        ObjectKind::Index => match dialect {
            Dialect::Mssql | Dialect::Mysql => {
                let t = table_of_extra();
                if t.is_empty() {
                    return None;
                }
                format!("DROP INDEX {qn} ON {}", qualified(dialect, &o.schema, &t))
            }
            Dialect::Sqlite => format!("DROP INDEX {qn}"),
            _ => format!("DROP INDEX {q}"),
        },
        // ★ 서버 수준 보안·서버 개체(10-01 ㉖ · SQL Server): 서버 삭제 문장(감사는 먼저 STATE = OFF).
        ObjectKind::Login if dialect == Dialect::Mssql => format!("DROP LOGIN {qn}"),
        ObjectKind::ServerRole if dialect == Dialect::Mssql => format!("DROP SERVER ROLE {qn}"),
        ObjectKind::Credential if dialect == Dialect::Mssql => format!("DROP CREDENTIAL {qn}"),
        ObjectKind::CryptoProvider if dialect == Dialect::Mssql => {
            format!("DROP CRYPTOGRAPHIC PROVIDER {qn}")
        }
        ObjectKind::ServerAudit if dialect == Dialect::Mssql => format!(
            "ALTER SERVER AUDIT {qn} WITH (STATE = OFF);\nDROP SERVER AUDIT {qn}"
        ),
        ObjectKind::AuditSpec if dialect == Dialect::Mssql => format!(
            "ALTER SERVER AUDIT SPECIFICATION {qn} WITH (STATE = OFF);\nDROP SERVER AUDIT SPECIFICATION {qn}"
        ),
        ObjectKind::BackupDevice if dialect == Dialect::Mssql => {
            format!("EXEC master.dbo.sp_dropdevice @logicalname = N{}", lit(&o.name))
        }
        ObjectKind::Endpoint if dialect == Dialect::Mssql => format!("DROP ENDPOINT {qn}"),
        ObjectKind::ServerTrigger if dialect == Dialect::Mssql => {
            format!("DROP TRIGGER {qn} ON ALL SERVER")
        }
        // ★ 연결된 서버(101 §5): 로그인 매핑까지(`droplogins`).
        ObjectKind::LinkedServer if dialect == Dialect::Mssql => format!(
            "EXEC master.dbo.sp_dropserver @server = N{}, @droplogins = 'droplogins'",
            lit(&o.name)
        ),
        _ => return None,
    };
    Some(sql)
}

/// ★ 서버 수준 객체 속성(10-01 ㉖ · 101 §6 · SQL Server): 그 종류의 `sys` 뷰 행 **열 전부**를 (열 이름, 값) 쌍으로(NULL·빈 값 제외) +
///   감사 = 파일 대상(`sys.server_file_audits`) · 감사 사양 = 동작 목록(`sys.server_audit_specification_details`) · 로그인 = 서버 역할 소속.
pub fn server_object_props(
    s: &mut dyn Session,
    kind: ObjectKind,
    name: &str,
) -> Result<Vec<(String, String)>, DbError> {
    let view = match kind {
        ObjectKind::Login | ObjectKind::ServerRole => "sys.server_principals",
        ObjectKind::Credential => "sys.credentials",
        ObjectKind::CryptoProvider => "sys.cryptographic_providers",
        ObjectKind::ServerAudit => "sys.server_audits",
        ObjectKind::AuditSpec => "sys.server_audit_specifications",
        ObjectKind::BackupDevice => "sys.backup_devices",
        ObjectKind::Endpoint => "sys.endpoints",
        ObjectKind::ServerTrigger => "sys.server_triggers",
        ObjectKind::DbSnapshot => "sys.databases",
        _ => return Ok(Vec::new()),
    };
    let rs = query(
        s,
        &format!("SELECT * FROM {view} WHERE name = {}", lit(name)),
    )?;
    let mut out: Vec<(String, String)> = Vec::new();
    if let Some(r) = rs.rows.first() {
        for (i, c) in rs.columns.iter().enumerate() {
            let v = col(r, i);
            if !v.is_empty() && !matches!(c.name.as_str(), "sid" | "audit_guid" | "guid") {
                out.push((c.name.clone(), v));
            }
        }
    }
    let extra: Option<(&str, String)> = match kind {
        ObjectKind::Login => Some(("server roles", format!("SELECT r.name FROM sys.server_role_members m JOIN sys.server_principals r ON r.principal_id = m.role_principal_id JOIN sys.server_principals p ON p.principal_id = m.member_principal_id WHERE p.name = {} ORDER BY r.name", lit(name)))),
        ObjectKind::ServerRole => Some(("members", format!("SELECT p.name FROM sys.server_role_members m JOIN sys.server_principals r ON r.principal_id = m.role_principal_id JOIN sys.server_principals p ON p.principal_id = m.member_principal_id WHERE r.name = {} ORDER BY p.name", lit(name)))),
        ObjectKind::ServerAudit => Some(("file", format!("SELECT ISNULL(log_file_path, '') + ISNULL(log_file_name, '') FROM sys.server_file_audits WHERE name = {}", lit(name)))),
        ObjectKind::AuditSpec => Some(("action", format!("SELECT d.audit_action_name FROM sys.server_audit_specification_details d JOIN sys.server_audit_specifications sp ON sp.server_specification_id = d.server_specification_id WHERE sp.name = {} ORDER BY d.audit_action_name", lit(name)))),
        _ => None,
    };
    if let Some((label, sql)) = extra {
        if let Ok(rs) = query(s, &sql) {
            for r in &rs.rows {
                let v = col(r, 0);
                if !v.is_empty() {
                    out.push((label.to_string(), v));
                }
            }
        }
    }
    Ok(out)
}

/// ★ 연결된 서버 한 벌(101 §5 · T-271): `sys.servers` 행 + 옵션 + 로그인 매핑(`sys.linked_logins`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkedServerInfo {
    pub name: String,
    pub product: String,
    pub provider: String,
    pub data_source: String,
    pub location: String,
    pub provider_string: String,
    pub catalog: String,
    /// `sp_serveroption` 이름 · 값(`true`/`false`/숫자/문자열) — 서버가 준 순서.
    pub options: Vec<(String, String)>,
    /// (로컬 로그인 · 빈 = 모든 로그인, 자기 자격 사용, 원격 사용자).
    pub logins: Vec<(String, bool, String)>,
    pub modified: String,
}

/// 연결된 서버 읽기(SQL Server만 · 없으면 `not_found`).
pub fn linked_server(s: &mut dyn Session, name: &str) -> Result<LinkedServerInfo, DbError> {
    if s.dialect() != Dialect::Mssql {
        return Err(not_found("", name));
    }
    let sql = format!(
        "SELECT v.name, ISNULL(v.product, ''), ISNULL(v.provider, ''), ISNULL(v.data_source, ''), ISNULL(v.location, ''), ISNULL(v.provider_string, ''), ISNULL(v.catalog, ''), v.is_collation_compatible, v.is_data_access_enabled, v.is_remote_login_enabled, v.is_rpc_out_enabled, v.uses_remote_collation, ISNULL(v.collation_name, ''), v.connect_timeout, v.query_timeout, v.lazy_schema_validation, v.is_remote_proc_transaction_promotion_enabled, CONVERT(varchar(19), v.modify_date, 120) FROM sys.servers v WHERE v.is_linked = 1 AND v.name = {}",
        lit(name)
    );
    let rs = query(s, &sql)?;
    let Some(r) = rs.rows.first() else {
        return Err(not_found("", name));
    };
    let b = |i: usize| matches!(col(r, i).as_str(), "1" | "true" | "True");
    let tf = |v: bool| if v { "true" } else { "false" }.to_string();
    let mut options = vec![
        ("collation compatible".to_string(), tf(b(7))),
        ("data access".to_string(), tf(b(8))),
        ("rpc".to_string(), tf(b(9))),
        ("rpc out".to_string(), tf(b(10))),
        ("use remote collation".to_string(), tf(b(11))),
    ];
    let coll = col(r, 12);
    if !coll.is_empty() {
        options.push(("collation name".to_string(), coll));
    }
    options.push(("connect timeout".to_string(), col(r, 13)));
    options.push(("query timeout".to_string(), col(r, 14)));
    options.push(("lazy schema validation".to_string(), tf(b(15))));
    options.push(("remote proc transaction promotion".to_string(), tf(b(16))));
    let mut info = LinkedServerInfo {
        name: col(r, 0),
        product: col(r, 1),
        provider: col(r, 2),
        data_source: col(r, 3),
        location: col(r, 4),
        provider_string: col(r, 5),
        catalog: col(r, 6),
        options,
        logins: Vec::new(),
        modified: col(r, 17),
    };
    let sql = format!(
        "SELECT ISNULL(p.name, ''), l.uses_self_credential, ISNULL(l.remote_name, '') FROM sys.linked_logins l LEFT JOIN sys.server_principals p ON p.principal_id = l.local_principal_id WHERE l.server_id = (SELECT TOP 1 server_id FROM sys.servers WHERE name = {}) ORDER BY l.local_principal_id",
        lit(name)
    );
    if let Ok(rs) = query(s, &sql) {
        info.logins = rs
            .rows
            .iter()
            .map(|r| {
                (
                    col(r, 0),
                    matches!(col(r, 1).as_str(), "1" | "true" | "True"),
                    col(r, 2),
                )
            })
            .collect();
    }
    Ok(info)
}

/// ★ 연결된 서버 재생성 스크립트(101 §5 · 순수 · 보수적 생성 100 §5): 그대로 실행하면 "이미 있음"으로 끝난다 — DROP 줄은 주석 ·
/// 비밀번호는 서버가 주지 않으므로 `********` 자리표시. `@srvproduct = 'SQL Server'`면 데이터 원본은 이름과 같아야 하므로 생략.
#[must_use]
pub fn linked_server_script(i: &LinkedServerInfo) -> String {
    let n = |s: &str| format!("N'{}'", s.replace('\'', "''"));
    let mut out = format!(
        "-- Linked server [{}] - {}{}\n",
        i.name,
        if i.product.is_empty() {
            "?"
        } else {
            &i.product
        },
        if i.provider.is_empty() {
            String::new()
        } else {
            format!(" · {}", i.provider)
        }
    );
    out.push_str("-- Nexa SQL: script that re-creates this linked server from sys.servers and sys.linked_logins. Run as is, it ends with \"already exists\" (conservative generation).\n");
    out.push_str("-- To change it: (1) uncomment the DROP line below, (2) fill in @rmtpassword (********), then run (the server does not return passwords).\n");
    out.push_str("-- sp_serveroption cannot run inside a transaction - in manual commit mode, run with autocommit (SET AUTOCOMMIT ON).\n");
    out.push_str(&format!(
        "-- EXEC master.dbo.sp_dropserver @server = {}, @droplogins = 'droplogins';\n",
        n(&i.name)
    ));
    let mut add = format!(
        "EXEC master.dbo.sp_addlinkedserver @server = {}",
        n(&i.name)
    );
    let native = i.product.eq_ignore_ascii_case("SQL Server")
        && (i.data_source.is_empty() || i.data_source.eq_ignore_ascii_case(&i.name));
    if native {
        add.push_str(", @srvproduct = N'SQL Server'");
    } else {
        add.push_str(&format!(", @srvproduct = {}", n(&i.product)));
        for (k, v) in [
            ("@provider", &i.provider),
            ("@datasrc", &i.data_source),
            ("@location", &i.location),
            ("@provstr", &i.provider_string),
            ("@catalog", &i.catalog),
        ] {
            if !v.is_empty() {
                add.push_str(&format!(", {k} = {}", n(v)));
            }
        }
    }
    out.push_str(&add);
    out.push_str(";\n");
    for (local, self_cred, remote) in &i.logins {
        let ll = if local.is_empty() {
            "NULL".to_string()
        } else {
            n(local)
        };
        if *self_cred {
            out.push_str(&format!(
                "EXEC master.dbo.sp_addlinkedsrvlogin @rmtsrvname = {}, @useself = N'True', @locallogin = {ll};\n",
                n(&i.name)
            ));
        } else {
            out.push_str(&format!(
                "EXEC master.dbo.sp_addlinkedsrvlogin @rmtsrvname = {}, @useself = N'False', @locallogin = {ll}, @rmtuser = {}, @rmtpassword = N'********';\n",
                n(&i.name),
                n(remote)
            ));
        }
    }
    for (opt, val) in &i.options {
        out.push_str(&format!(
            "EXEC master.dbo.sp_serveroption @server = {}, @optname = {}, @optvalue = {};\n",
            n(&i.name),
            n(opt),
            n(val)
        ));
    }
    out.push_str("GO\n");
    out
}

/// [`source`] + 옵션.
pub fn source_with(
    s: &mut dyn Session,
    schema: &str,
    kind: ObjectKind,
    name: &str,
    opts: SourceOpts,
) -> Result<String, DbError> {
    let dialect = s.dialect();
    match dialect {
        Dialect::Oracle => match kind {
            ObjectKind::Procedure
            | ObjectKind::Function
            | ObjectKind::Package
            | ObjectKind::PackageBody
            | ObjectKind::Type => {
                let sql = format!(
                    "SELECT text FROM all_source WHERE owner = {} AND name = {} AND type = {} ORDER BY line",
                    lit(schema),
                    lit(name),
                    lit(oracle_type(kind))
                );
                let rs = query(s, &sql)?;
                let body: String = rs.rows.iter().map(|r| col(r, 0)).collect();
                if body.is_empty() {
                    return Err(not_found(schema, name));
                }
                let body = normalize_plsql_header(body.trim_end(), schema, opts.qualify);
                Ok(format!("CREATE OR REPLACE {body}\n/\n"))
            }
            // ★ 트리거(09-30 보수적 생성): `ALL_SOURCE` 본문 + 이름 한정 + **`ON 테이블`도 소유 스키마 한정**(`ALL_TRIGGERS.TABLE_OWNER`) —
            //   Oracle은 `ON` 뒤 스키마가 없으면 **실행하는 사용자**의 스키마로 풀기 때문에 다른 세션에서 돌리면 엉뚱한 표에 붙는다.
            //   DISABLED 트리거는 `ALTER TRIGGER … DISABLE;`을 덧붙여 상태를 보존한다(CREATE OR REPLACE = 기본 ENABLED).
            ObjectKind::Trigger => {
                let sql = format!(
                    "SELECT text FROM all_source WHERE owner = {} AND name = {} AND type = 'TRIGGER' ORDER BY line",
                    lit(schema),
                    lit(name)
                );
                let rs = query(s, &sql)?;
                let body: String = rs.rows.iter().map(|r| col(r, 0)).collect();
                if body.is_empty() {
                    return Err(not_found(schema, name));
                }
                let mut body = normalize_plsql_header(body.trim_end(), schema, opts.qualify);
                let meta = query(
                    s,
                    &format!(
                        "SELECT NVL(table_owner, ''), NVL(table_name, ''), status, base_object_type FROM all_triggers WHERE owner = {} AND trigger_name = {}",
                        lit(schema),
                        lit(name)
                    ),
                )
                .ok();
                let mut tail = String::new();
                if let Some(m) = meta.as_ref().and_then(|m| m.rows.first()) {
                    let (owner, table, status, base) = (col(m, 0), col(m, 1), col(m, 2), col(m, 3));
                    if opts.qualify
                        && !owner.is_empty()
                        && !table.is_empty()
                        && (base == "TABLE" || base == "VIEW")
                    {
                        body = qualify_on_table(&body, &oracle_ident(&owner), &table);
                    }
                    if status.eq_ignore_ascii_case("DISABLED") {
                        let qn = if opts.qualify {
                            format!("{}.{}", oracle_ident(schema), oracle_ident(name))
                        } else {
                            oracle_ident(name)
                        };
                        tail = format!("ALTER TRIGGER {qn} DISABLE;\n");
                    }
                }
                Ok(format!("CREATE OR REPLACE {body}\n/\n{tail}"))
            }
            // ★ 뷰 = 사전 정의 `GET_DDL('VIEW')`(09-30 · DBeaver와 같음 · 사용자 "FORCE NONEDITIONABLE이 없다"): `ALL_VIEWS.TEXT`는
            //   `AS` 뒤 SELECT만이라 **컬럼 목록·FORCE·NONEDITIONABLE**이 빠지고, 컬럼 목록을 주고 만든 뷰는 목록 없이 다시 만들면 컬럼
            //   이름이 바뀐다. 스키마 한정은 옵션(`EMIT_SCHEMA`) · 종결자 `;`.
            ObjectKind::View => {
                let set = |s: &mut dyn Session, p: &str, on: bool| {
                    gen::exec_ignore(
                        s,
                        &format!(
                            "BEGIN DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, '{p}', {}); END;",
                            if on { "TRUE" } else { "FALSE" }
                        ),
                    );
                };
                set(s, "EMIT_SCHEMA", opts.qualify);
                set(s, "PRETTY", true);
                set(s, "SQLTERMINATOR", true);
                let sql = format!(
                    "SELECT DBMS_METADATA.GET_DDL('VIEW', {}, {}) FROM dual",
                    lit(name),
                    lit(schema)
                );
                let r = query(s, &sql);
                gen::exec_ignore(
                    s,
                    "BEGIN DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'DEFAULT'); END;",
                );
                // ★ GET_DDL 실패(권한 없음 등 · 10-01 폴백): `ALL_VIEWS.TEXT` + 사전의 컬럼 목록(`ALL_TAB_COLUMNS`)으로 조립 —
                //   컬럼 이름이 바뀌지 않게 목록은 붙인다(보수 원칙 · 100 §5).
                let body = match r {
                    Ok(rs) => rs.rows.first().map(|r| col(r, 0)).unwrap_or_default(),
                    Err(_) => String::new(),
                };
                let body = body.trim().to_string();
                if body.is_empty() {
                    let text = query(
                        s,
                        &format!(
                            "SELECT text FROM all_views WHERE owner = {} AND view_name = {}",
                            lit(schema),
                            lit(name)
                        ),
                    )?;
                    let sel = text.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                    if sel.trim().is_empty() {
                        return Err(not_found(schema, name));
                    }
                    let cols = query(
                        s,
                        &format!(
                            "SELECT column_name FROM all_tab_columns WHERE owner = {} AND table_name = {} ORDER BY column_id",
                            lit(schema),
                            lit(name)
                        ),
                    )
                    .map(|rs| rs.rows.iter().map(|r| format!("\"{}\"", col(r, 0))).collect::<Vec<_>>())
                    .unwrap_or_default();
                    let head = if opts.qualify {
                        qualified(dialect, schema, name)
                    } else {
                        oracle_ident(name)
                    };
                    let list = if cols.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", cols.join(", "))
                    };
                    return Ok(format!(
                        "CREATE OR REPLACE FORCE VIEW {head}{list} AS\n{};\n",
                        sel.trim_end()
                    ));
                }
                let mut out = body;
                if !out.ends_with(';') {
                    out.push(';');
                }
                out.push('\n');
                Ok(out)
            }
            _ => {
                let sql = format!(
                    "SELECT DBMS_METADATA.GET_DDL({}, {}, {}) FROM dual",
                    lit(oracle_type(kind)),
                    lit(name),
                    lit(schema)
                );
                let rs = query(s, &sql)?;
                let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                Ok(format!("{}\n", body.trim()))
            }
        },
        Dialect::Mssql => match kind {
            ObjectKind::Table => table_ddl(s, schema, name),
            // ★ 연결된 서버(101 §5 · T-271) = 재생성 스크립트(비밀번호 자리표시 · 그대로 실행하면 "이미 있음").
            ObjectKind::LinkedServer => Ok(linked_server_script(&linked_server(s, name)?)),
            // ★ 서버 트리거(10-01 ㉖): T-SQL 본문은 `sys.server_sql_modules`(CLR 트리거 = 본문 없음 → 못 찾음).
            ObjectKind::ServerTrigger => {
                let sql = format!(
                    "SELECT m.definition FROM sys.server_sql_modules m JOIN sys.server_triggers t ON t.object_id = m.object_id WHERE t.name = {}",
                    lit(name)
                );
                let rs = query(s, &sql)?;
                let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                if body.trim().is_empty() {
                    return Err(not_found(schema, name));
                }
                Ok(format!("{}\n", to_create_or_alter(body.trim_end())))
            }
            _ => {
                // ★ DDL(데이터베이스) 트리거는 스키마가 없다(`sys.triggers.parent_class = 0` · 101 §2).
                let oid = if kind == ObjectKind::SchemaTrigger {
                    format!(
                        "(SELECT TOP 1 object_id FROM sys.triggers WHERE parent_class = 0 AND name = {})",
                        lit(name)
                    )
                } else {
                    format!(
                        "OBJECT_ID({})",
                        lit(&format!(
                            "{}.{}",
                            quote_ident(dialect, schema),
                            quote_ident(dialect, name)
                        ))
                    )
                };
                let sql = format!("SELECT OBJECT_DEFINITION({oid})");
                let rs = query(s, &sql)?;
                let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                if body.trim().is_empty() {
                    return Err(not_found(schema, name));
                }
                // `CREATE PROC` → `CREATE OR ALTER PROC`(2016 SP1+) — 다시 실행하면 곧 수정.
                // ★ 보수적 생성(09-30): 저장된 정의가 스키마 없이 `CREATE PROC p`면 기본 스키마(dbo)에 만들어진다 → `[schema].` 한정.
                let body = to_create_or_alter(body.trim_end());
                let mut body = if opts.qualify && kind != ObjectKind::SchemaTrigger {
                    qualify_tsql_header(&body, schema)
                } else {
                    body
                };
                // ★ 트리거의 `ON 표`도 부모 표의 스키마로 한정(`sys.triggers.parent_id` · 10-01 · T-268).
                if opts.qualify && kind == ObjectKind::Trigger {
                    let parent = query(
                        s,
                        &format!(
                            "SELECT OBJECT_SCHEMA_NAME(parent_id), OBJECT_NAME(parent_id) FROM sys.triggers WHERE object_id = OBJECT_ID({})",
                            lit(&format!(
                                "{}.{}",
                                quote_ident(dialect, schema),
                                quote_ident(dialect, name)
                            ))
                        ),
                    )
                    .ok();
                    if let Some(row) = parent.as_ref().and_then(|p| p.rows.first()) {
                        let (ps, pt) = (col(row, 0), col(row, 1));
                        if !ps.is_empty() && !pt.is_empty() {
                            body = qualify_on_table(&body, &format!("[{ps}]"), &pt);
                        }
                    }
                }
                // ★ 보수적 생성(100 §5 · 12-31 실서버 왕복): 꺼 둔 트리거는 `CREATE OR ALTER` 로 다시 만들면 켜진다 →
                //   Oracle 의 `ALTER TRIGGER … DISABLE` 처럼 끄는 문장을 덧붙여 상태를 보존한다.
                let mut tail = String::new();
                if matches!(kind, ObjectKind::Trigger | ObjectKind::SchemaTrigger) {
                    let st = query(
                        s,
                        &format!(
                            "SELECT CASE WHEN t.is_disabled = 1 THEN 'Y' ELSE 'N' END, ISNULL(OBJECT_SCHEMA_NAME(t.parent_id), ''), ISNULL(OBJECT_NAME(t.parent_id), '') FROM sys.triggers t WHERE t.object_id = {oid}"
                        ),
                    )
                    .ok();
                    if let Some(row) = st.as_ref().and_then(|p| p.rows.first()) {
                        if col(row, 0) == "Y" {
                            tail = mssql_disable_trigger(
                                kind == ObjectKind::SchemaTrigger,
                                schema,
                                name,
                                &col(row, 1),
                                &col(row, 2),
                            );
                        }
                    }
                }
                Ok(format!("{body}\nGO\n{tail}"))
            }
        },
        Dialect::Postgres => match kind {
            ObjectKind::Table => table_ddl(s, schema, name),
            ObjectKind::View | ObjectKind::MaterializedView => {
                let sql = format!(
                    "SELECT pg_get_viewdef({}::regclass, true)",
                    lit(&qualified(dialect, schema, name))
                );
                let rs = query(s, &sql)?;
                let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                let kw = if kind == ObjectKind::View {
                    "CREATE OR REPLACE VIEW"
                } else {
                    "CREATE MATERIALIZED VIEW"
                };
                Ok(format!(
                    "{kw} {} AS\n{}\n",
                    qualified(dialect, schema, name),
                    body.trim_end()
                ))
            }
            ObjectKind::Procedure | ObjectKind::Function => {
                // `name(args)` = 그 오버로드 하나 · `name`만 = **모든 오버로드**(oid 순 · 108 #16 · 11-06 — 종전 `LIMIT 1`은 첫 오버로드를
                //   조용히 열어 그대로 컴파일하면 엉뚱한 오버로드를 덮어썼다). 둘 이상이면 `-- overload k/n: 서명` 머리 주석으로 가른다 ·
                //   각 `CREATE OR REPLACE`는 자기 서명만 바꾸므로 그대로 실행해도 보수적(100 §5).
                if let Some((head, sig)) = name.split_once('(') {
                    // ★ T-470(11-06 · 협업 V1): 탐색기 서명(`pg_get_function_identity_arguments` 원문 = `a integer` 이름 포함)은 `::regprocedure`
                    //   입력이 아니다(42601) → **같은 함수로 서명 일치**로 oid를 찾는다 · 비면 이름 없는 서명(`integer`)일 수 있으니 종전 regprocedure.
                    let head = head.trim().trim_matches('"');
                    let sig = sig.trim_end();
                    let sig = sig.strip_suffix(')').unwrap_or(sig).trim();
                    let by_sig = format!(
                        "SELECT pg_get_functiondef(p.oid) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {} AND p.proname = {} AND pg_get_function_identity_arguments(p.oid) = {} ORDER BY p.oid LIMIT 1",
                        lit(schema),
                        lit(head),
                        lit(sig)
                    );
                    let mut body = query(s, &by_sig)?
                        .rows
                        .first()
                        .map(|r| col(r, 0))
                        .unwrap_or_default();
                    if body.trim().is_empty() {
                        let sql = format!(
                            "SELECT pg_get_functiondef({}::regprocedure)",
                            lit(&format!("{}.{}", quote_ident(dialect, schema), name))
                        );
                        body = query(s, &sql)
                            .ok()
                            .and_then(|rs| rs.rows.first().map(|r| col(r, 0)))
                            .unwrap_or_default();
                    }
                    if body.trim().is_empty() {
                        return Err(not_found(schema, name));
                    }
                    return Ok(format!("{};\n", body.trim_end().trim_end_matches(';')));
                }
                let sql = format!(
                    "SELECT pg_get_functiondef(p.oid), pg_get_function_identity_arguments(p.oid) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {} AND p.proname = {} ORDER BY p.oid",
                    lit(schema),
                    lit(name)
                );
                let rs = query(s, &sql)?;
                let bodies: Vec<(String, String)> = rs
                    .rows
                    .iter()
                    .map(|r| (col(r, 0), col(r, 1)))
                    .filter(|(b, _)| !b.trim().is_empty())
                    .collect();
                pg_overloads_text(name, &bodies).ok_or_else(|| not_found(schema, name))
            }
            ObjectKind::Trigger => {
                // ★ 보수적 생성(09-30): `pg_get_triggerdef`는 search_path에 있는 표를 스키마 없이 찍는다 → `ON schema.table`로 한정.
                let sql = format!(
                    "SELECT pg_get_triggerdef(t.oid, true), c.relname, fn.nspname, f.proname FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_proc f ON f.oid = t.tgfoid JOIN pg_namespace fn ON fn.oid = f.pronamespace WHERE n.nspname = {} AND t.tgname = {} LIMIT 1",
                    lit(schema),
                    lit(name)
                );
                let rs = query(s, &sql)?;
                let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
                let table = rs.rows.first().map(|r| col(r, 1)).unwrap_or_default();
                if body.trim().is_empty() {
                    return Err(not_found(schema, name));
                }
                let (fschema, fname) = rs
                    .rows
                    .first()
                    .map(|r| (col(r, 2), col(r, 3)))
                    .unwrap_or_default();
                let body = if opts.qualify && !table.is_empty() {
                    let b = qualify_on_table(&body, &quote_ident(dialect, schema), &table);
                    // ★ `EXECUTE FUNCTION f()`도 search_path 의존 → 함수 스키마로 한정(10-01 · T-268).
                    if fname.is_empty() {
                        b
                    } else {
                        qualify_exec_function(&b, &quote_ident(dialect, &fschema), &fname)
                    }
                } else {
                    body
                };
                Ok(format!("{};\n", body.trim_end()))
            }
            _ => Err(no_source(kind)),
        },
        // ★ Db2(10-24): SYSCAT.VIEWS/ROUTINES/TRIGGERS의 text(= 원문 CREATE 문 · 중복 정의(오버로드)는 specificname 순으로 이어 붙임).
        Dialect::Db2 => {
            let sql = match kind {
                ObjectKind::View => format!(
                    "SELECT text FROM SYSCAT.VIEWS WHERE viewschema = {} AND viewname = {}",
                    lit(schema),
                    lit(name)
                ),
                ObjectKind::Procedure | ObjectKind::Function => format!(
                    "SELECT text FROM SYSCAT.ROUTINES WHERE routineschema = {} AND routinename = {} AND routinetype = {} AND routinemodulename IS NULL ORDER BY specificname",
                    lit(schema),
                    lit(name),
                    lit(if kind == ObjectKind::Procedure { "P" } else { "F" })
                ),
                ObjectKind::Trigger => format!(
                    "SELECT text FROM SYSCAT.TRIGGERS WHERE trigschema = {} AND trigname = {}",
                    lit(schema),
                    lit(name)
                ),
                _ => return Err(no_source(kind)),
            };
            let rs = query(s, &sql)?;
            let bodies: Vec<String> = rs
                .rows
                .iter()
                .map(|r| col(r, 0))
                .filter(|t| !t.trim().is_empty())
                .collect();
            if bodies.is_empty() {
                return Err(not_found(schema, name));
            }
            Ok(bodies
                .iter()
                .map(|b| format!("{}\n", b.trim_end()))
                .collect::<Vec<_>>()
                .join("\n"))
        }
        Dialect::Mysql => {
            let what = match kind {
                ObjectKind::Table => "TABLE",
                ObjectKind::View => "VIEW",
                ObjectKind::Procedure => "PROCEDURE",
                ObjectKind::Function => "FUNCTION",
                ObjectKind::Trigger => "TRIGGER",
                _ => return Err(no_source(kind)),
            };
            let rs = query(
                s,
                &format!("SHOW CREATE {what} {}", qualified(dialect, schema, name)),
            )?;
            let idx = if kind == ObjectKind::Procedure || kind == ObjectKind::Function {
                2
            } else {
                1
            };
            let body = rs.rows.first().map(|r| col(r, idx)).unwrap_or_default();
            if body.trim().is_empty() {
                return Err(not_found(schema, name));
            }
            // ★ 보수적 생성(09-30): `SHOW CREATE PROCEDURE/FUNCTION/TRIGGER`는 이름을 DB 없이 찍는다(현재 DB에 만들어짐) →
            //   `\`db\`.\`name\`` 한정 · 트리거의 `ON \`table\``도 한정. 뷰·테이블은 이미 한정돼 나온다.
            let body = if opts.qualify
                && matches!(
                    kind,
                    ObjectKind::Procedure | ObjectKind::Function | ObjectKind::Trigger
                ) {
                qualify_mysql_header(&body, schema)
            } else {
                body
            };
            Ok(format!("{};\n", body.trim_end()))
        }
        Dialect::Sqlite => {
            let rs = query(
                s,
                &format!(
                    "SELECT sql FROM sqlite_master WHERE name = {} AND sql IS NOT NULL",
                    lit(name)
                ),
            )?;
            let body = rs.rows.first().map(|r| col(r, 0)).unwrap_or_default();
            if body.is_empty() {
                return Err(not_found(schema, name));
            }
            Ok(format!("{};\n", body.trim_end()))
        }
        Dialect::Odbc | Dialect::Duckdb | Dialect::Clickhouse | Dialect::Access => {
            Err(no_source(kind))
        }
    }
}

fn not_found(schema: &str, name: &str) -> DbError {
    DbError {
        code: None,
        message: format!("object not found: {schema}.{name}"),
        position: None,
    }
}

fn no_source(kind: ObjectKind) -> DbError {
    DbError {
        code: None,
        message: format!("no source for {}", kind.code()),
        position: None,
    }
}

/// T-SQL `CREATE PROC|PROCEDURE|FUNCTION|VIEW|TRIGGER` → `CREATE OR ALTER …`(이미 그러면 그대로).
fn to_create_or_alter(body: &str) -> String {
    let trimmed = body.trim_start();
    let up = trimmed.to_ascii_uppercase();
    if up.starts_with("CREATE OR ALTER") || !up.starts_with("CREATE") {
        return body.to_string();
    }
    let rest = &trimmed["CREATE".len()..];
    format!("CREATE OR ALTER{rest}")
}

/// 컬럼 목록으로 만든 `CREATE TABLE`(MSSQL·PG·MySQL — 제약·인덱스는 제외 · 골격용).
fn table_ddl(s: &mut dyn Session, schema: &str, name: &str) -> Result<String, DbError> {
    let dialect = s.dialect();
    let cols = columns(s, schema, name)?;
    if cols.is_empty() {
        return Err(not_found(schema, name));
    }
    let mut out = format!("CREATE TABLE {} (\n", qualified(dialect, schema, name));
    let n = cols.len();
    for (i, c) in cols.iter().enumerate() {
        out.push_str("    ");
        out.push_str(&quote_ident(dialect, &c.name));
        out.push(' ');
        out.push_str(&c.data_type);
        if !c.default.is_empty() {
            out.push_str(" DEFAULT ");
            out.push_str(&c.default);
        }
        if !c.nullable {
            out.push_str(" NOT NULL");
        }
        if i + 1 < n {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str(");\n");
    Ok(out)
}

// ───────────────────────────────────────────── 컴파일 오류

/// 저장 루틴의 인자 하나(`position` 0 = 함수 반환값 · `name`은 대문자 · 반환값이면 빈 글).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutineArg {
    pub overload: String,
    pub position: i64,
    pub name: String,
    /// 서버가 말한 타입 글자(`REF CURSOR` · `NUMBER` · `VARCHAR2` …).
    pub data_type: String,
    /// `IN` | `OUT` | `IN/OUT`.
    pub in_out: String,
    /// 기본값이 있는 인자(생략 가능 · T-327 ④ 11-06): Oracle `ALL_ARGUMENTS.DEFAULTED` · PG `pronargdefaults`(입력 인자의 끝 N개) ·
    /// SQL Server·MySQL = 모름(거짓). 오버로드 고르기의 **최소 인자 수** 근거.
    pub has_default: Option<bool>,
}

/// 호출 이름(`proc` · `pkg.proc` · `schema.proc` · `schema.pkg.proc`)의 인자 목록 — **선언 없이 쓴 바인드의 타입을 서명에서
/// 정하려고**(REF CURSOR OUT을 문자열로 바인드하면 PLS-00306 · 변수 관리 09-21). Oracle(`ALL_ARGUMENTS`) · **PostgreSQL(`pg_proc`
/// — T-151: 어느 자리가 OUT/INOUT인지 알아야 돌아온 값을 그 자리의 바인드로 받는다)** · SQL Server(`sys.parameters`) ·
/// MySQL(`information_schema.PARAMETERS` · T-149 ③) · 그 외 = 빈 목록.
/// 이름이 여러 해석에 맞으면 전부 돌려준다(호출자가 인자 수·이름으로 오버로드를 고른다). 동의어는 풀지 않는다.
pub fn routine_args(s: &mut dyn Session, call_name: &str) -> Result<Vec<RoutineArg>, DbError> {
    if s.dialect() == Dialect::Postgres {
        return pg_routine_args(s, call_name);
    }
    if s.dialect() == Dialect::Mssql {
        return mssql_routine_args(s, call_name);
    }
    if s.dialect() == Dialect::Mysql {
        return mysql_routine_args(s, call_name);
    }
    if s.dialect() != Dialect::Oracle {
        return Ok(Vec::new());
    }
    let parts: Vec<String> = call_name
        .split('.')
        .map(|p| p.trim().trim_matches('"').to_ascii_uppercase())
        .filter(|p| !p.is_empty())
        .collect();
    let schema = current_schema(s).unwrap_or_default();
    // (소유자, 패키지 또는 없음, 객체) 후보.
    let mut cands: Vec<(String, Option<String>, String)> = Vec::new();
    match parts.as_slice() {
        [n] => cands.push((schema, None, n.clone())),
        [a, b] => {
            cands.push((schema, Some(a.clone()), b.clone()));
            cands.push((a.clone(), None, b.clone()));
        }
        [a, b, c] => cands.push((a.clone(), Some(b.clone()), c.clone())),
        _ => return Ok(Vec::new()),
    }
    let cond: Vec<String> = cands
        .iter()
        .map(|(o, p, n)| {
            let pkg = match p {
                Some(p) => format!("package_name = {}", lit(p)),
                None => "package_name IS NULL".to_string(),
            };
            format!(
                "(owner = {} AND {pkg} AND object_name = {})",
                lit(o),
                lit(n)
            )
        })
        .collect();
    // ★ T-327 ④ #18(11-06): 두 조각 이름(`a.b`)은 후보 둘(패키지 a의 b · 소유자 a의 b)을 한 번에 묻는데, 비오버로드는 둘 다
    //   overload '0'이라 한 묶음으로 섞여 자리 번호가 겹쳤다 → 오버로드 열쇠에 **소유자.패키지#**를 붙여 묶음을 가른다
    //   (`ORDER BY owner, package_name, overload`라 Oracle 이름 해석 순서 = 후보 순서와 같지 않다 · 호출자는 열쇠를 비교만 한다).
    //   `DEFAULTED`(11g+) = 기본값 있는 인자(최소 인자 수).
    let sql = format!(
        "SELECT NVL(overload, '0'), position, NVL(argument_name, ' '), data_type, in_out, \
         NVL(defaulted, 'N'), owner, NVL(package_name, ' ') \
         FROM all_arguments WHERE data_level = 0 AND ({}) ORDER BY owner, package_name, overload, position",
        cond.join(" OR ")
    );
    let rs = query(s, &sql)?;
    Ok(rs
        .rows
        .iter()
        // 인자 없는 루틴은 `data_type`이 빈 자리표시 행 하나로 온다.
        .filter(|r| !col(r, 3).trim().is_empty())
        .map(|r| RoutineArg {
            overload: format!("{}.{}#{}", col(r, 6).trim(), col(r, 7).trim(), col(r, 0)),
            position: r.get(1).map(cell_i64).unwrap_or(0),
            name: col(r, 2).trim().to_ascii_uppercase(),
            data_type: col(r, 3).trim().to_ascii_uppercase(),
            in_out: col(r, 4).trim().to_ascii_uppercase(),
            has_default: Some(col(r, 5).trim().eq_ignore_ascii_case("Y")),
        })
        .collect())
}

/// SQL Server 서명 조회문(T-151) — `sys.parameters`: 자리 · 이름(`@` 뗌) · 타입 · OUTPUT 여부. 임시 프로시저(`#이름`)는
/// `tempdb`에 산다 · `db.schema.proc`은 그 DB의 카탈로그를 본다 · 이름은 글자 상수로 인용한다(주입 방지). 반환값(자리 0)은 뺀다.
fn mssql_routine_args_sql(call_name: &str) -> Option<String> {
    let name = call_name.trim();
    if name.is_empty() {
        return None;
    }
    let bare = |p: &str| {
        p.trim()
            .trim_matches(|c| c == '[' || c == ']' || c == '"')
            .to_string()
    };
    let parts: Vec<String> = name.split('.').map(bare).collect();
    let last = parts.last()?;
    let (catalog, object) = if last.starts_with('#') {
        ("tempdb.".to_string(), format!("tempdb..{last}"))
    } else if parts.len() == 3 && !parts[0].is_empty() {
        (
            format!("[{}].", parts[0].replace(']', "]]")),
            name.to_string(),
        )
    } else if parts.len() <= 2 {
        (String::new(), name.to_string())
    } else {
        return None;
    };
    Some(format!(
        "SELECT CAST(p.object_id AS VARCHAR(20)), p.parameter_id, p.name, TYPE_NAME(p.user_type_id), \
         CASE WHEN p.is_output = 1 THEN 'IN/OUT' ELSE 'IN' END \
         FROM {catalog}sys.parameters p WHERE p.object_id = OBJECT_ID(N{}) AND p.parameter_id >= 1 \
         ORDER BY p.parameter_id",
        lit(&object)
    ))
}

fn mssql_routine_args(s: &mut dyn Session, call_name: &str) -> Result<Vec<RoutineArg>, DbError> {
    let Some(sql) = mssql_routine_args_sql(call_name) else {
        return Ok(Vec::new());
    };
    let rs = query(s, &sql)?;
    Ok(rs
        .rows
        .iter()
        .map(|r| RoutineArg {
            overload: col(r, 0),
            position: r.get(1).map(cell_i64).unwrap_or(0),
            name: col(r, 2)
                .trim()
                .trim_start_matches('@')
                .to_ascii_uppercase(),
            data_type: col(r, 3).trim().to_ascii_uppercase(),
            in_out: col(r, 4).trim().to_ascii_uppercase(),
            // `sys.parameters.has_default_value`는 CLR만 채운다(T-SQL = 0) → 모름(None = 필수 수 하한을 적용하지 않는다).
            has_default: None,
        })
        .collect())
}

/// PostgreSQL 서명 조회문 — `[스키마.]이름`(인용 부호는 벗기고 소문자로 · 스키마가 없으면 검색 경로에 보이는 것 ·
/// `pg_temp` = 이 세션의 임시 스키마). 인자마다 한 줄: (오버로드 = 함수 oid · 자리 1부터 · 이름 · 타입 · 방향).
/// `proargmodes`가 NULL이면 전부 IN이다(`unnest`가 모자란 배열을 NULL로 채운다). `t`(TABLE 열) = OUT · `v`(VARIADIC) = IN.
fn pg_routine_args_sql(call_name: &str) -> Option<String> {
    // ★ `schema.f(a integer, b text)` = 탐색기 Arguments 잎이 주는 **서명 포함** 이름(tree.rs · `pg_get_function_identity_arguments` 원문) —
    //   종전엔 `f(a integer, b text)`를 통째로 `proname`과 비교해 인자 있는 PG 함수의 Arguments가 늘 비었다(협업 코드 감사 10-10 #15).
    //   괄호를 먼저 떼고(타입 이름의 `.`보다 먼저) 서명은 같은 함수 원문과 등호로 맞춘다 = 오버로드 중 그 하나.
    let (head, sig) = match call_name.split_once('(') {
        // 닫는 괄호는 **하나만** 뗀다(서명이 `)`로 끝나는 형이 있어도 깨지지 않게 · 협업 10-10).
        Some((h, rest)) => {
            let rest = rest.trim_end();
            (
                h,
                Some(rest.strip_suffix(')').unwrap_or(rest).trim().to_string()),
            )
        }
        None => (call_name, None),
    };
    let parts: Vec<String> = head
        .split('.')
        .map(|p| p.trim().trim_matches('"').to_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    let (schema, name) = match parts.as_slice() {
        [n] => (None, n.clone()),
        [s, n] => (Some(s.clone()), n.clone()),
        _ => return None,
    };
    let mut scope = match schema.as_deref() {
        None => "pg_function_is_visible(p.oid)".to_string(),
        Some("pg_temp") => "p.pronamespace = pg_my_temp_schema()".to_string(),
        Some(s) => format!("n.nspname = {}", lit(s)),
    };
    if let Some(sig) = sig {
        scope.push_str(&format!(
            " AND pg_get_function_identity_arguments(p.oid) = {}",
            lit(&sig)
        ));
    }
    // 여섯째 열 = `pronargdefaults`(기본값 있는 **입력** 인자 수 · 입력 인자 끝에서 N개 · T-327 ④).
    Some(format!(
        "SELECT p.oid::text, a.ord, COALESCE(a.name, ''), format_type(a.typ, NULL), \
         CASE a.mode WHEN 'o' THEN 'OUT' WHEN 't' THEN 'OUT' WHEN 'b' THEN 'IN/OUT' ELSE 'IN' END, \
         p.pronargdefaults::text \
         FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace, \
         LATERAL unnest(COALESCE(p.proallargtypes, p.proargtypes::oid[]), p.proargmodes, p.proargnames) \
         WITH ORDINALITY AS a(typ, mode, name, ord) \
         WHERE p.proname = {} AND {scope} ORDER BY p.oid, a.ord",
        lit(&name)
    ))
}

fn pg_routine_args(s: &mut dyn Session, call_name: &str) -> Result<Vec<RoutineArg>, DbError> {
    let Some(sql) = pg_routine_args_sql(call_name) else {
        return Ok(Vec::new());
    };
    let rs = query(s, &sql)?;
    let rows: Vec<(RoutineArg, i64)> = rs
        .rows
        .iter()
        .map(|r| {
            (
                RoutineArg {
                    overload: col(r, 0),
                    position: r.get(1).map(cell_i64).unwrap_or(0),
                    name: col(r, 2).trim().to_ascii_uppercase(),
                    data_type: col(r, 3).trim().to_ascii_uppercase(),
                    in_out: col(r, 4).trim().to_ascii_uppercase(),
                    has_default: Some(false),
                },
                r.get(5).map(cell_i64).unwrap_or(0),
            )
        })
        .collect();
    Ok(pg_mark_defaults(rows))
}

/// PG 기본값 표시(순수 · T-327 ④): 오버로드(oid)마다 **입력 인자(IN · IN/OUT)** 가운데 끝에서 `pronargdefaults`개에 `has_default`.
/// OUT 전용 인자는 세지 않는다(`pronargdefaults`는 입력 인자 기준).
fn pg_mark_defaults(rows: Vec<(RoutineArg, i64)>) -> Vec<RoutineArg> {
    let mut out: Vec<RoutineArg> = Vec::with_capacity(rows.len());
    let mut i = 0;
    while i < rows.len() {
        let ov = rows[i].0.overload.clone();
        let ndef = rows[i].1.max(0) as usize;
        let mut group: Vec<RoutineArg> = Vec::new();
        while i < rows.len() && rows[i].0.overload == ov {
            group.push(rows[i].0.clone());
            i += 1;
        }
        let inputs: Vec<usize> = group
            .iter()
            .enumerate()
            .filter(|(_, a)| a.position >= 1 && a.in_out != "OUT")
            .map(|(k, _)| k)
            .collect();
        for &k in inputs.iter().rev().take(ndef) {
            group[k].has_default = Some(true);
        }
        out.extend(group);
    }
    out
}

/// MySQL 서명 조회문(135차) — `information_schema.parameters`: `[db.]이름`(백틱은 벗긴다 · 오버로드 없음 · 같은 이름의
/// PROCEDURE·FUNCTION이 둘 다 올 수 있어 `routine_type`이 오버로드 키) · 자리 0 = 함수 반환값(뺀다) ·
/// `parameter_mode` IN/OUT/INOUT → `IN`/`OUT`/`IN/OUT`. db가 없으면 `DATABASE()`.
fn mysql_routine_args_sql(call_name: &str) -> Option<String> {
    let bare = |p: &str| p.trim().trim_matches('`').to_string();
    let parts: Vec<String> = call_name.trim().split('.').map(bare).collect();
    let (schema, name) = match parts.as_slice() {
        [n] if !n.is_empty() => ("DATABASE()".to_string(), n.clone()),
        [s, n] if !n.is_empty() => (lit(s), n.clone()),
        _ => return None,
    };
    Some(format!(
        "SELECT routine_type, ordinal_position, IFNULL(parameter_name, ''), data_type, \
         CASE parameter_mode WHEN 'INOUT' THEN 'IN/OUT' ELSE IFNULL(parameter_mode, '') END \
         FROM information_schema.parameters WHERE specific_schema = {schema} AND specific_name = {} AND ordinal_position >= 1 \
         ORDER BY routine_type, ordinal_position",
        lit(&name)
    ))
}

fn mysql_routine_args(s: &mut dyn Session, call_name: &str) -> Result<Vec<RoutineArg>, DbError> {
    let Some(sql) = mysql_routine_args_sql(call_name) else {
        return Ok(Vec::new());
    };
    let rs = query(s, &sql)?;
    Ok(rs
        .rows
        .iter()
        .map(|r| RoutineArg {
            overload: col(r, 0),
            position: r.get(1).map(cell_i64).unwrap_or(0),
            name: col(r, 2).trim().to_ascii_uppercase(),
            data_type: col(r, 3).trim().to_ascii_uppercase(),
            in_out: col(r, 4).trim().to_ascii_uppercase(),
            // `information_schema.PARAMETERS`에 기본값 열이 없다 → 모름(None).
            has_default: None,
        })
        .collect())
}

/// 컴파일 오류(Oracle `ALL_ERRORS` — 그 외 방언은 실행 오류가 곧 컴파일 오류라 빈 목록).
pub fn compile_errors(
    s: &mut dyn Session,
    schema: &str,
    name: &str,
) -> Result<Vec<CompileError>, DbError> {
    if s.dialect() != Dialect::Oracle {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT line, position, text, attribute FROM all_errors WHERE owner = {} AND name = {} ORDER BY sequence",
        lit(schema),
        lit(name)
    );
    let rs = query(s, &sql)?;
    Ok(rs
        .rows
        .iter()
        .map(|r| CompileError {
            line: r.first().map(cell_i64).unwrap_or(0),
            col: r.get(1).map(cell_i64).unwrap_or(0),
            text: col(r, 2).trim_end().to_string(),
            severity: col(r, 3),
        })
        .collect())
}

/// `CREATE [OR REPLACE|OR ALTER] <종류> [schema.]name …` 머리에서 (종류, 스키마, 이름)을 읽는다 — 컴파일 뒤 오류 조회용.
#[must_use]
pub fn parse_create_header(sql: &str) -> Option<(ObjectKind, Option<String>, String)> {
    let mut toks = sql
        .split(|c: char| c.is_whitespace() || c == '(')
        .filter(|t| !t.is_empty());
    if !toks.next()?.eq_ignore_ascii_case("CREATE") {
        return None;
    }
    let mut t = toks.next()?;
    if t.eq_ignore_ascii_case("OR") {
        let _ = toks.next()?; // REPLACE | ALTER
        t = toks.next()?;
    }
    while matches!(
        t.to_ascii_uppercase().as_str(),
        "EDITIONABLE" | "NONEDITIONABLE" | "FORCE" | "NO" | "DEFINER" | "TEMPORARY" | "TEMP"
    ) {
        t = toks.next()?;
    }
    let kind = match t.to_ascii_uppercase().as_str() {
        "PROCEDURE" | "PROC" => ObjectKind::Procedure,
        "FUNCTION" => ObjectKind::Function,
        "PACKAGE" => {
            // PACKAGE BODY?
            let next = toks.next()?;
            if next.eq_ignore_ascii_case("BODY") {
                return name_from(toks.next()?, ObjectKind::PackageBody);
            }
            return name_from(next, ObjectKind::Package);
        }
        "TRIGGER" => ObjectKind::Trigger,
        "VIEW" => ObjectKind::View,
        "TYPE" => {
            let next = toks.next()?;
            if next.eq_ignore_ascii_case("BODY") {
                return name_from(toks.next()?, ObjectKind::Type);
            }
            return name_from(next, ObjectKind::Type);
        }
        "MATERIALIZED" => {
            let _ = toks.next()?; // VIEW
            ObjectKind::MaterializedView
        }
        "TABLE" => ObjectKind::Table,
        "SEQUENCE" => ObjectKind::Sequence,
        "INDEX" => ObjectKind::Index,
        "SYNONYM" => ObjectKind::Synonym,
        _ => return None,
    };
    name_from(toks.next()?, kind)
}

fn name_from(tok: &str, kind: ObjectKind) -> Option<(ObjectKind, Option<String>, String)> {
    let clean = |s: &str| {
        s.trim_matches(|c| c == '"' || c == '[' || c == ']' || c == '`' || c == ';')
            .to_string()
    };
    let tok = tok.trim_end_matches(';');
    if tok.is_empty() {
        return None;
    }
    match tok.split_once('.') {
        Some((sch, nm)) => Some((kind, Some(clean(sch)), clean(nm))),
        None => Some((kind, None, clean(tok))),
    }
}

/// `SELECT *` 템플릿(탐색기 더블클릭 · CLI) — 스키마·이름을 **늘** 인용. GUI는 인용 정책을 거친 한정 글로 [`select_template_q`]를 부른다.
#[must_use]
pub fn select_template(dialect: Dialect, schema: &str, name: &str) -> String {
    select_template_q(dialect, &qualified(dialect, schema, name))
}

/// `SELECT *` 템플릿의 본문 — `q` = 이미 한정·인용 정책을 거친 테이블 글(사용자 10-08 "needed면 스키마·테이블도 필요할 때만").
#[must_use]
pub fn select_template_q(dialect: Dialect, q: &str) -> String {
    match dialect {
        Dialect::Mssql => format!("SELECT TOP 200 * FROM {q};"),
        Dialect::Oracle => format!("SELECT * FROM {q} WHERE ROWNUM <= 200;"),
        _ => format!("SELECT * FROM {q} LIMIT 200;"),
    }
}

#[cfg(test)]
mod tests {
    /// T-257: Oracle 사전 버킷 = 뷰 + V$ + DUAL(View) + SYS 패키지(Package) · 패키지 질의가 실패해도(권한 없음) 나머지는 그대로 ·
    /// V$ 실패도 종전대로 조용히 · 첫 질의(뷰) 실패만 오류 · 패키지 상한.
    #[test]
    fn oracle_dictionary_adds_packages_and_survives_their_failure() {
        use super::{oracle_dictionary, DbError, ObjectKind, DICT_PACKAGE_MAX, DICT_SCHEMA};
        let run = |pkg: Result<Vec<String>, ()>, fixed_ok: bool, views_ok: bool| {
            let mut asked = 0;
            let r = oracle_dictionary(&mut |sql: &str| {
                asked += 1;
                let fail = || {
                    Err(DbError {
                        code: Some(942),
                        message: "ORA-00942".into(),
                        position: None,
                    })
                };
                if sql.contains("'PACKAGE'") {
                    pkg.clone().or_else(|()| fail())
                } else if sql.contains("v$fixed_table") {
                    if fixed_ok {
                        Ok(vec!["V$SESSION".to_string()])
                    } else {
                        fail()
                    }
                } else if views_ok {
                    Ok(vec!["ALL_TABLES".to_string(), String::new()])
                } else {
                    fail()
                }
            });
            (r, asked)
        };
        let names = |r: &[super::ObjectInfo], k: ObjectKind| -> Vec<String> {
            r.iter()
                .filter(|o| o.kind == k)
                .map(|o| o.name.clone())
                .collect()
        };
        let (r, asked) = run(Ok(vec!["DBMS_AQADM".into(), "UTL_SMTP".into()]), true, true);
        let r = r.expect("성공");
        assert_eq!(asked, 3, "질의 셋 · 재시도 없음");
        assert!(r.iter().all(|o| o.schema == DICT_SCHEMA));
        assert_eq!(
            names(&r, ObjectKind::View),
            ["ALL_TABLES", "V$SESSION", "DUAL"]
        );
        assert_eq!(names(&r, ObjectKind::Package), ["DBMS_AQADM", "UTL_SMTP"]);
        // 패키지 질의 실패 = 패키지 0 · 뷰는 그대로 · 다시 묻지 않는다.
        let (r, asked) = run(Err(()), false, true);
        let r = r.expect("뷰 목록은 성공");
        assert_eq!(asked, 3);
        assert_eq!(names(&r, ObjectKind::View), ["ALL_TABLES", "DUAL"]);
        assert!(names(&r, ObjectKind::Package).is_empty());
        // 첫 질의 실패만 오류(종전과 같다).
        assert!(run(Ok(Vec::new()), true, false).0.is_err());
        // 상한.
        let many: Vec<String> = (0..DICT_PACKAGE_MAX + 10)
            .map(|i| format!("P{i}"))
            .collect();
        let (r, _) = run(Ok(many), true, true);
        assert_eq!(
            names(&r.expect("성공"), ObjectKind::Package).len(),
            DICT_PACKAGE_MAX
        );
    }

    #[test]
    fn table_function_flag_per_dialect() {
        use super::{table_function, Dialect, ObjectKind};
        assert!(table_function(
            Dialect::Oracle,
            ObjectKind::Function,
            "PIPELINED"
        ));
        assert!(!table_function(Dialect::Oracle, ObjectKind::Function, ""));
        assert!(table_function(Dialect::Mssql, ObjectKind::Function, "TF"));
        assert!(!table_function(Dialect::Mssql, ObjectKind::Function, "FN"));
        assert!(table_function(
            Dialect::Mssql,
            ObjectKind::Function,
            "SQL_INLINE_TABLE_VALUED_FUNCTION"
        ));
        assert!(!table_function(
            Dialect::Mssql,
            ObjectKind::Function,
            "SQL_SCALAR_FUNCTION"
        ));
        assert!(table_function(
            Dialect::Postgres,
            ObjectKind::Function,
            "SETOF a integer"
        ));
        assert!(!table_function(
            Dialect::Postgres,
            ObjectKind::Procedure,
            "SETOF"
        ));
        assert!(!table_function(Dialect::Sqlite, ObjectKind::Function, "TF"));
    }

    /// 12-01 콜레이션: 이름을 아는 콜레이션은 잠그지 않고 항목에 싣는다 · 이름이 없으면 종전처럼 `C` 잠금.
    #[test]
    fn index_extras_fold_collation_name() {
        let row = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<Vec<String>>();
        let s = fold_index_extras(
            Dialect::Sqlite,
            &[
                row(&["IX1", "0", "name", "DESC", "BTREE", "C", "", "N", "NOCASE"]),
                row(&["IX1", "1", "id", "ASC", "BTREE", "", "", "N", "BINARY"]),
                row(&["IX2", "0", "name", "ASC", "BTREE", "C", "", "N", ""]),
                row(&["IX3", "0", "name", "ASC", "BTREE", "CW", "", "N", "NOCASE"]),
            ],
        );
        assert_eq!(s[0].cols, ["name COLLATE NOCASE DESC", "id"]);
        assert_eq!(s[0].locked, "");
        // 이름을 모름(옛 꼴의 8칸 행 포함) → 잠금.
        assert_eq!(s[1].locked, "C");
        assert_eq!(s[1].cols, ["name"]);
        // 다른 사유(부분 인덱스)는 그대로 잠근다.
        assert_eq!(s[2].locked, "W");
        let p = fold_index_extras(
            Dialect::Postgres,
            &[row(&["ix", "1", "name", "ASC", "btree", "C", "", "N"])],
        );
        assert_eq!(p[0].locked, "C");
    }

    #[test]
    fn index_extras_fold_order_and_lock_reasons() {
        let row = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<Vec<String>>();
        // Oracle: 내림차순 컬럼 = 숨은 이름 + 식 `"B"` → 진짜 이름 · 그 밖의 식 = 함수 기반(X) · 비트맵 = 종류(K).
        let o = fold_index_extras(
            Dialect::Oracle,
            &[
                row(&[
                    "IX1",
                    "2",
                    "SYS_NC00004$",
                    "DESC",
                    "FUNCTION-BASED NORMAL",
                    "",
                    "\"B\"",
                ]),
                row(&["IX1", "1", "A", "ASC", "FUNCTION-BASED NORMAL", "", ""]),
                row(&[
                    "IX2",
                    "1",
                    "SYS_NC00005$",
                    "ASC",
                    "FUNCTION-BASED NORMAL",
                    "",
                    "UPPER(\"A\")",
                ]),
                row(&["IX3", "1", "A", "ASC", "BITMAP", "", ""]),
            ],
        );
        assert_eq!(o[0].cols, vec!["A".to_string(), "B DESC".to_string()]);
        assert_eq!(o[0].locked, "");
        assert_eq!(o[1].locked, "X");
        assert_eq!(o[2].locked, "K");
        // PostgreSQL: 포함 컬럼은 키 목록에서 빠지고 옵션 글로 간다(12-03 · 종전 = 잠금 I) · 조건 글을 모르는 부분 인덱스(W) = 잠금 ·
        //   gin = 옵션 `USING gin`(종전 = 잠금 K) · 식 컬럼(X)은 그대로 잠금.
        let p = fold_index_extras(
            Dialect::Postgres,
            &[
                row(&["i1", "1", "a", "DESC", "btree", ""]),
                row(&["i1", "2", "b", "ASC", "btree", "I"]),
                row(&["i2", "1", "a", "ASC", "btree", "W"]),
                row(&["i3", "1", "", "ASC", "gin", "X"]),
                row(&["i4", "1", "a", "ASC", "btree", ""]),
            ],
        );
        assert_eq!(
            (p[0].cols.clone(), p[0].locked.as_str()),
            (vec!["a DESC".to_string()], "")
        );
        assert_eq!(p[0].options, "INCLUDE (b)");
        assert_eq!(p[1].locked, "W");
        assert_eq!(
            (p[2].locked.as_str(), p[2].options.as_str()),
            ("X", "USING gin")
        );
        assert_eq!(
            (p[3].cols.clone(), p[3].locked.as_str()),
            (vec!["a".to_string()], "")
        );
        // SQL Server: 클러스터 = 옵션 `CLUSTERED`(종전 = 잠금 K) · 그 밖의 종류(컬럼스토어 등)는 잠금 · MySQL: 앞머리 길이.
        let c = fold_index_extras(
            Dialect::Mssql,
            &[row(&["c", "1", "a", "ASC", "CLUSTERED", ""])],
        );
        assert_eq!(
            (c[0].locked.as_str(), c[0].options.as_str()),
            ("", "CLUSTERED")
        );
        assert_eq!(
            fold_index_extras(
                Dialect::Mssql,
                &[row(&["c", "1", "a", "ASC", "NONCLUSTERED COLUMNSTORE", ""])]
            )[0]
            .locked,
            "K"
        );
        // 옵션 글 = 정규 순서(CLUSTERED · USING · INCLUDE · WHERE) · 조건은 서버 글 그대로(10번째 칸) · 포함 컬럼은 순번대로.
        let f = fold_index_extras(
            Dialect::Postgres,
            &[
                row(&["i", "1", "a", "ASC", "hash", "W", "", "N", "", "(qty > 0)"]),
                row(&[
                    "j",
                    "3",
                    "y",
                    "ASC",
                    "btree",
                    "IW",
                    "",
                    "Y",
                    "",
                    "(a IS NOT NULL)",
                ]),
                row(&[
                    "j",
                    "1",
                    "a",
                    "ASC",
                    "btree",
                    "W",
                    "",
                    "Y",
                    "",
                    "(a IS NOT NULL)",
                ]),
                row(&[
                    "j",
                    "2",
                    "x",
                    "ASC",
                    "btree",
                    "IW",
                    "",
                    "Y",
                    "",
                    "(a IS NOT NULL)",
                ]),
            ],
        );
        assert_eq!(
            (f[0].locked.as_str(), f[0].options.as_str()),
            ("", "USING hash WHERE (qty > 0)")
        );
        assert_eq!(f[1].cols, ["a"]);
        assert_eq!(
            (f[1].locked.as_str(), f[1].options.as_str()),
            ("", "INCLUDE (x, y) WHERE (a IS NOT NULL)")
        );
        // 옵션 글로 옮길 수 없는 이름(빈칸) · 옵션이 없는 방언(MySQL · SQLite 부분 인덱스) = 종전처럼 잠금.
        let odd = fold_index_extras(
            Dialect::Mssql,
            &[
                row(&["k", "1", "a", "ASC", "NONCLUSTERED", ""]),
                row(&["k", "1001", "my col", "ASC", "NONCLUSTERED", "I"]),
            ],
        );
        assert_eq!((odd[0].locked.as_str(), odd[0].options.as_str()), ("I", ""));
        let lite = fold_index_extras(
            Dialect::Sqlite,
            &[row(&["s", "0", "a", "ASC", "BTREE", "W", "", "N", "", "x"])],
        );
        assert_eq!(
            (lite[0].locked.as_str(), lite[0].options.as_str()),
            ("W", "")
        );
        assert_eq!(
            fold_index_extras(
                Dialect::Mysql,
                &[row(&["m", "1", "a", "ASC", "BTREE", "P"])]
            )[0]
            .locked,
            "P"
        );
    }

    /// SQL Server 서명 조회문: 보통 이름 = 지금 DB · `#임시` = tempdb · 세 마디 = 그 DB의 카탈로그 · 대괄호 · 인용.
    #[test]
    fn mssql_routine_args_sql_scopes() {
        let q = super::mssql_routine_args_sql("dbo.sp_x").expect("sql");
        assert!(
            q.contains("FROM sys.parameters") && q.contains("OBJECT_ID(N'dbo.sp_x')"),
            "{q}"
        );
        let q = super::mssql_routine_args_sql("#tmp_p").expect("sql");
        assert!(
            q.contains("FROM tempdb.sys.parameters") && q.contains("N'tempdb..#tmp_p'"),
            "{q}"
        );
        let q = super::mssql_routine_args_sql("[Other].[dbo].[p]").expect("sql");
        assert!(q.contains("FROM [Other].sys.parameters"), "{q}");
        let q = super::mssql_routine_args_sql("x'y").expect("sql");
        assert!(q.contains("N'x''y'"), "{q}");
        assert!(super::mssql_routine_args_sql("a.b.c.d").is_none());
    }

    /// PostgreSQL 서명 조회문: 이름만 = 검색 경로 · `스키마.이름` = 그 스키마 · `pg_temp` = 이 세션의 임시 스키마 · 인용·대소문자 ·
    /// 점이 셋 이상이면 조회하지 않는다 · 값은 글자 상수로 인용된다(주입 방지).
    /// 협업 코드 감사 10-10 #15: 서명 포함 이름(`schema.f(a integer, b text)`)은 이름과 서명을 갈라 `proname = 'f'` + 서명 등호 조건 ·
    /// 서명이 없으면 종전과 같다 · 서명 안의 `.`(스키마 한정 타입)은 이름 조각을 가르지 않는다.
    #[test]
    fn mysql_routine_args_sql_scopes() {
        let a = mysql_routine_args_sql("p").unwrap();
        assert!(
            a.contains("specific_schema = DATABASE() AND specific_name = 'p'"),
            "{a}"
        );
        let b = mysql_routine_args_sql("`shop`.`add_item`").unwrap();
        assert!(
            b.contains("specific_schema = 'shop' AND specific_name = 'add_item'"),
            "{b}"
        );
        assert!(b.contains("WHEN 'INOUT' THEN 'IN/OUT'"));
        assert!(mysql_routine_args_sql("a.b.c").is_none());
        assert!(mysql_routine_args_sql("").is_none());
    }

    /// ★ 108 #16(11-06): 서명 없는 PG 소스 열기 = 모든 오버로드 · 머리 주석 `-- overload k/n: f(서명)` · 하나면 주석 없음 · 비면 None.
    #[test]
    fn pg_overloads_text_joins_all() {
        assert_eq!(pg_overloads_text("f", &[]), None);
        assert_eq!(
            pg_overloads_text(
                "f",
                &[("CREATE OR REPLACE FUNCTION f() …;".into(), String::new())]
            )
            .as_deref(),
            Some("CREATE OR REPLACE FUNCTION f() …;\n")
        );
        let two = pg_overloads_text(
            "f",
            &[
                (
                    "CREATE OR REPLACE FUNCTION f(a integer) … ".into(),
                    "a integer".into(),
                ),
                (
                    "CREATE OR REPLACE FUNCTION f(a text);".into(),
                    "a text".into(),
                ),
            ],
        )
        .unwrap();
        assert_eq!(
            two,
            "-- overload 1/2: f(a integer)\nCREATE OR REPLACE FUNCTION f(a integer) …;\n\n-- overload 2/2: f(a text)\nCREATE OR REPLACE FUNCTION f(a text);\n"
        );
    }

    /// ★ T-327 ④: `pronargdefaults` = 오버로드마다 **입력 인자**의 끝 N개 · OUT 전용은 세지 않음 · 묶음이 섞여 와도 묶음 단위.
    #[test]
    fn pg_mark_defaults_marks_trailing_inputs() {
        let a = |ov: &str, pos: i64, name: &str, io: &str, ndef: i64| {
            (
                RoutineArg {
                    overload: ov.into(),
                    position: pos,
                    name: name.into(),
                    data_type: "INTEGER".into(),
                    in_out: io.into(),
                    has_default: Some(false),
                },
                ndef,
            )
        };
        let rows = vec![
            a("10", 1, "A", "IN", 1),
            a("10", 2, "B", "IN", 1),
            a("10", 3, "R", "OUT", 1),
            a("11", 1, "A", "IN", 0),
            a("12", 1, "A", "IN", 2),
            a("12", 2, "B", "IN/OUT", 2),
        ];
        let got = pg_mark_defaults(rows);
        let defs: Vec<(&str, &str, Option<bool>)> = got
            .iter()
            .map(|r| (r.overload.as_str(), r.name.as_str(), r.has_default))
            .collect();
        assert_eq!(
            defs,
            vec![
                ("10", "A", Some(false)),
                ("10", "B", Some(true)),
                ("10", "R", Some(false)),
                ("11", "A", Some(false)),
                ("12", "A", Some(true)),
                ("12", "B", Some(true)),
            ]
        );
    }

    #[test]
    fn pg_routine_args_sql_splits_signature() {
        let sql = pg_routine_args_sql("public.f(a integer, b public.mytype)").expect("sql");
        assert!(sql.contains("p.proname = 'f'"), "{sql}");
        assert!(sql.contains("n.nspname = 'public'"), "{sql}");
        assert!(
            sql.contains(
                "pg_get_function_identity_arguments(p.oid) = 'a integer, b public.mytype'"
            ),
            "{sql}"
        );
        let plain = pg_routine_args_sql("public.f").expect("sql");
        assert!(plain.contains("p.proname = 'f'") && !plain.contains("identity_arguments"));
        let noargs = pg_routine_args_sql("f()").expect("sql");
        assert!(
            noargs.contains("identity_arguments(p.oid) = ''"),
            "{noargs}"
        );
    }

    #[test]
    fn pg_routine_args_sql_scopes() {
        let q = super::pg_routine_args_sql("My_Proc").expect("sql");
        assert!(q.contains("p.proname = 'my_proc'") && q.contains("pg_function_is_visible(p.oid)"));
        let q = super::pg_routine_args_sql("Sales.\"Do_It\"").expect("sql");
        assert!(q.contains("p.proname = 'do_it'") && q.contains("n.nspname = 'sales'"));
        let q = super::pg_routine_args_sql("pg_temp.f").expect("sql");
        assert!(q.contains("pg_my_temp_schema()"));
        assert!(super::pg_routine_args_sql("a.b.c").is_none());
        let q = super::pg_routine_args_sql("x'y").expect("sql");
        assert!(q.contains("'x''y'"), "{q}");
    }

    use super::*;

    /// SQLite 외래 키 규칙: 키마다 한 줄 · NO ACTION = 빈 글 · 여러 컬럼 키의 둘째 줄은 건너뛴다.
    #[test]
    fn sqlite_fk_extras_one_per_key() {
        let rows = vec![
            (0, 0, "NO ACTION".to_string(), "CASCADE".to_string()),
            (1, 0, "cascade".to_string(), "SET NULL".to_string()),
            (1, 1, "cascade".to_string(), "SET NULL".to_string()),
        ];
        let x = sqlite_fk_extras(&rows);
        assert_eq!(x.len(), 2);
        assert_eq!(
            (
                x[0].name.as_str(),
                x[0].on_delete.as_str(),
                x[0].on_update.as_str()
            ),
            ("FK_0", "CASCADE", "")
        );
        assert_eq!(
            (
                x[1].name.as_str(),
                x[1].on_delete.as_str(),
                x[1].on_update.as_str()
            ),
            ("FK_1", "SET NULL", "CASCADE")
        );
    }

    /// 재생성 원천: 그 테이블의 글 · 인덱스(글 있는 것만) · 트리거 · 뷰 전부 — 테이블이 없으면 없음.
    #[test]
    fn sqlite_source_picks_own_objects() {
        let r = |a: &str, b: &str, c: &str, d: &str| {
            (a.to_string(), b.to_string(), c.to_string(), d.to_string())
        };
        let rows = vec![
            r("table", "item", "item", "CREATE TABLE item (id)"),
            r(
                "index",
                "item_i",
                "item",
                "CREATE INDEX item_i ON item (id)",
            ),
            r("index", "sqlite_autoindex_item_1", "item", ""),
            r(
                "index",
                "other_i",
                "other",
                "CREATE INDEX other_i ON other (id)",
            ),
            r(
                "trigger",
                "item_t",
                "item",
                "CREATE TRIGGER item_t AFTER INSERT ON item BEGIN SELECT 1; END",
            ),
            r("view", "v", "v", "CREATE VIEW v AS SELECT 1"),
        ];
        let s = sqlite_source_of(&rows, "ITEM").expect("source");
        assert_eq!(s.create_sql, "CREATE TABLE item (id)");
        assert_eq!(s.indexes.len(), 1);
        assert_eq!(s.triggers.len(), 1);
        assert_eq!(s.views.len(), 1);
        assert!(sqlite_source_of(&rows, "missing").is_none());
        // 뷰의 원천: 자기 글 · 다른 뷰 · 트리거 전부(테이블 글은 뷰가 아니다).
        let v = sqlite_view_source_of(&rows, "V").expect("view source");
        assert_eq!(v.create_sql, "CREATE VIEW v AS SELECT 1");
        assert!(v.views.is_empty() && v.triggers.len() == 1 && v.indexes.is_empty());
        assert!(sqlite_view_source_of(&rows, "item").is_none());
    }

    /// SQLite 꼬리 옵션: 마지막 닫는 괄호 뒤만 본다(컬럼 이름 · 기본값 글 안의 낱말에 속지 않는다).
    #[test]
    fn sqlite_table_flags_read_tail_only() {
        assert_eq!(
            sqlite_table_flags("CREATE TABLE t (id INT)"),
            (false, false)
        );
        assert_eq!(
            sqlite_table_flags("CREATE TABLE t (id INT PRIMARY KEY) WITHOUT ROWID"),
            (true, false)
        );
        assert_eq!(
            sqlite_table_flags("CREATE TABLE t (id INT PRIMARY KEY) strict , without  rowid"),
            (true, true)
        );
        assert_eq!(
            sqlite_table_flags("CREATE TABLE t (strict TEXT DEFAULT 'WITHOUT ROWID')"),
            (false, false)
        );
        assert_eq!(sqlite_table_flags(""), (false, false));
    }

    #[test]
    fn partition_bound_texts() {
        assert_eq!(
            partition_bound(
                Dialect::Oracle,
                "RANGE",
                "TO_DATE(' 2020-01-01', 'SYYYY-MM-DD')"
            ),
            "VALUES LESS THAN (TO_DATE(' 2020-01-01', 'SYYYY-MM-DD'))"
        );
        assert_eq!(
            partition_bound(Dialect::Mysql, "RANGE COLUMNS", "MAXVALUE"),
            "VALUES LESS THAN (MAXVALUE)"
        );
        assert_eq!(
            partition_bound(Dialect::Oracle, "LIST", "'A', 'B'"),
            "VALUES ('A', 'B')"
        );
        assert_eq!(
            partition_bound(Dialect::Mysql, "list", "1,2"),
            "VALUES IN (1,2)"
        );
        assert_eq!(partition_bound(Dialect::Mysql, "HASH", ""), "");
        assert_eq!(partition_bound(Dialect::Oracle, "HASH", "x"), "");
    }

    #[test]
    fn mysql_auto_increment_reads_tail_only() {
        assert_eq!(
            mysql_auto_increment(
                "CREATE TABLE `t` (\n  `id` int NOT NULL AUTO_INCREMENT,\n  PRIMARY KEY (`id`)\n) ENGINE=InnoDB AUTO_INCREMENT=500 DEFAULT CHARSET=utf8mb4"
            ),
            "500"
        );
        // 값이 1이면 서버가 꼬리에 싣지 않는다 · 컬럼의 AUTO_INCREMENT 낱말은 값이 아니다.
        assert_eq!(
            mysql_auto_increment(
                "CREATE TABLE `t` (`id` int NOT NULL AUTO_INCREMENT) ENGINE=InnoDB"
            ),
            ""
        );
        assert_eq!(mysql_auto_increment(""), "");
    }

    /// T-530: 옛 SQLite가 타입에 붙여 내는 생성 선언 꼬리를 뗀다 · 보통 타입은 그대로.
    #[test]
    fn sqlite_generated_type_tail_is_dropped() {
        assert_eq!(sqlite_plain_type("INTEGER GENERATED ALWAYS"), "INTEGER");
        assert_eq!(sqlite_plain_type("text generated always"), "text");
        assert_eq!(sqlite_plain_type(" VARCHAR(10) "), "VARCHAR(10)");
        assert_eq!(sqlite_plain_type(""), "");
    }

    #[test]
    fn kinds_parse_and_labels() {
        assert_eq!(ObjectKind::parse("procs"), Some(ObjectKind::Procedure));
        assert_eq!(ObjectKind::parse("Tables"), Some(ObjectKind::Table));
        assert_eq!(ObjectKind::parse("x"), None);
        assert_eq!(ObjectKind::PackageBody.folder(), "Package Bodies");
        assert!(kinds_for(Dialect::Sqlite).contains(&ObjectKind::Trigger));
    }

    #[test]
    fn create_header_parses_kind_schema_name() {
        assert_eq!(
            parse_create_header(
                "CREATE OR REPLACE PROCEDURE APPDB.SP_X(p IN NUMBER) AS BEGIN NULL; END;"
            ),
            Some((ObjectKind::Procedure, Some("APPDB".into()), "SP_X".into()))
        );
        assert_eq!(
            parse_create_header("create or replace package body pkg_a is end;"),
            Some((ObjectKind::PackageBody, None, "pkg_a".into()))
        );
        assert_eq!(
            parse_create_header("CREATE OR ALTER PROC [dbo].[P1] AS SELECT 1"),
            Some((ObjectKind::Procedure, Some("dbo".into()), "P1".into()))
        );
        assert_eq!(
            parse_create_header(
                "CREATE FUNCTION f(a int) RETURNS int AS $$ SELECT 1 $$ LANGUAGE sql"
            ),
            Some((ObjectKind::Function, None, "f".into()))
        );
        assert_eq!(parse_create_header("SELECT 1"), None);
    }

    #[test]
    fn quoting_and_templates() {
        assert_eq!(qualified(Dialect::Mssql, "dbo", "T"), "[dbo].[T]");
        assert_eq!(qualified(Dialect::Oracle, "APPDB", "T"), "\"APPDB\".\"T\"");
        assert_eq!(fmt_type("VARCHAR2", "20", "", ""), "VARCHAR2(20)");
        assert_eq!(fmt_type("NUMBER", "22", "10", "2"), "NUMBER(10,2)");
        assert_eq!(fmt_type("DATE", "7", "", ""), "DATE");
        assert_eq!(
            to_create_or_alter("CREATE PROC p AS SELECT 1"),
            "CREATE OR ALTER PROC p AS SELECT 1"
        );
        assert!(select_template(Dialect::Postgres, "public", "t").ends_with("LIMIT 200;"));
    }

    /// ★ 소스 열기 머리 줄(09-30): 공백 1칸 · 스키마 한정 · `(` 붙은 이름 · PACKAGE BODY · 따옴표 · 이미 한정 · 끔 · 비대문자 스키마.
    #[test]
    fn plsql_header_is_normalized_and_qualified() {
        let src = "PROCEDURE          SP_X\n(\n  A NUMBER\n) AS\nBEGIN NULL; END;";
        assert_eq!(
            normalize_plsql_header(src, "APPDB_SB", true),
            "PROCEDURE APPDB_SB.SP_X\n(\n  A NUMBER\n) AS\nBEGIN NULL; END;"
        );
        assert_eq!(
            normalize_plsql_header(src, "APPDB_SB", false),
            "PROCEDURE SP_X\n(\n  A NUMBER\n) AS\nBEGIN NULL; END;"
        );
        assert_eq!(
            normalize_plsql_header("FUNCTION   F1(P IN NUMBER) RETURN NUMBER IS", "S", true),
            "FUNCTION S.F1(P IN NUMBER) RETURN NUMBER IS"
        );
        assert_eq!(
            normalize_plsql_header("function f1   return number is", "S", true),
            "function S.f1 return number is"
        );
        assert_eq!(
            normalize_plsql_header("PACKAGE BODY   PKG AS\nEND;", "S", true),
            "PACKAGE BODY S.PKG AS\nEND;"
        );
        assert_eq!(
            normalize_plsql_header("TYPE  T1 AS OBJECT (ID NUMBER)", "S", true),
            "TYPE S.T1 AS OBJECT (ID NUMBER)"
        );
        assert_eq!(
            normalize_plsql_header("TRIGGER \"MyTrg\"\nBEFORE INSERT", "S", true),
            "TRIGGER S.\"MyTrg\"\nBEFORE INSERT"
        );
        assert_eq!(
            normalize_plsql_header("PROCEDURE OTHER.SP_X AS", "S", true),
            "PROCEDURE OTHER.SP_X AS",
            "이미 한정 = 그대로"
        );
        assert_eq!(
            normalize_plsql_header("PROCEDURE SP_X AS", "my_schema", true),
            "PROCEDURE \"my_schema\".SP_X AS",
            "대문자 식별자가 아니면 따옴표"
        );
        assert_eq!(
            normalize_plsql_header("-- 주석\nPROCEDURE X", "S", true),
            "-- 주석\nPROCEDURE X",
            "종류 단어가 아니면 그대로"
        );
        assert_eq!(normalize_plsql_header("", "S", true), "");
    }

    /// ★ 보수적 생성(09-30): 트리거 `ON 테이블` 한정(Oracle/PG/MySQL) · T-SQL 머리 줄 · MySQL 루틴/트리거.
    #[test]
    fn conservative_qualification_helpers() {
        let trg = "TRIGGER APPDB.T1\nBEFORE INSERT ON NSQLT_T\nFOR EACH ROW\nBEGIN\n  NULL;\nEND;";
        assert_eq!(
            qualify_on_table(trg, "APPDB", "NSQLT_T"),
            "TRIGGER APPDB.T1\nBEFORE INSERT ON APPDB.NSQLT_T\nFOR EACH ROW\nBEGIN\n  NULL;\nEND;"
        );
        // 이미 한정 · 다른 이름 · 조인 ON은 그대로 · 따옴표 이름 유지.
        assert_eq!(
            qualify_on_table("AFTER UPDATE ON S.T FOR EACH ROW", "S", "T"),
            "AFTER UPDATE ON S.T FOR EACH ROW"
        );
        assert_eq!(
            qualify_on_table("AFTER UPDATE ON OTHER FOR EACH ROW", "S", "T"),
            "AFTER UPDATE ON OTHER FOR EACH ROW"
        );
        assert_eq!(
            qualify_on_table("SELECT 1 FROM a JOIN b ON a.x = b.x", "S", "T"),
            "SELECT 1 FROM a JOIN b ON a.x = b.x"
        );
        assert_eq!(
            qualify_on_table("BEFORE INSERT ON \"MyT\"\nFOR EACH ROW", "S", "MyT"),
            "BEFORE INSERT ON S.\"MyT\"\nFOR EACH ROW"
        );
        assert_eq!(
            qualify_on_table("BEFORE INSERT ON t1 FOR EACH ROW", "\"public\"", "t1"),
            "BEFORE INSERT ON \"public\".t1 FOR EACH ROW"
        );
        assert_eq!(
            qualify_tsql_header("CREATE OR ALTER PROC p AS SELECT 1", "dbo"),
            "CREATE OR ALTER PROC [dbo].p AS SELECT 1"
        );
        assert_eq!(
            qualify_tsql_header("-- note\nCREATE PROCEDURE [p]\nAS BEGIN END", "s"),
            "-- note\nCREATE PROCEDURE [s].[p]\nAS BEGIN END"
        );
        assert_eq!(
            qualify_tsql_header("CREATE VIEW dbo.v AS SELECT 1", "dbo"),
            "CREATE VIEW dbo.v AS SELECT 1"
        );
        assert_eq!(
            qualify_tsql_header(
                "CREATE FUNCTION f(@a int) RETURNS int AS BEGIN RETURN 1 END",
                "x"
            ),
            "CREATE FUNCTION [x].f(@a int) RETURNS int AS BEGIN RETURN 1 END"
        );
        assert_eq!(
            qualify_mysql_header(
                "CREATE DEFINER=`u`@`%` PROCEDURE `p`(IN a INT)\nBEGIN END",
                "db"
            ),
            "CREATE DEFINER=`u`@`%` PROCEDURE `db`.`p`(IN a INT)\nBEGIN END"
        );
        assert_eq!(qualify_mysql_header("CREATE DEFINER=`u`@`%` TRIGGER `t` BEFORE INSERT ON `tb` FOR EACH ROW SET NEW.a = 1", "db"), "CREATE DEFINER=`u`@`%` TRIGGER `db`.`t` BEFORE INSERT ON `db`.`tb` FOR EACH ROW SET NEW.a = 1");
        assert_eq!(
            qualify_mysql_header("CREATE PROCEDURE `db`.`p`() BEGIN END", "db"),
            "CREATE PROCEDURE `db`.`p`() BEGIN END"
        );
        assert_eq!(
            qualify_exec_function(
                "CREATE TRIGGER t BEFORE INSERT ON public.tb FOR EACH ROW EXECUTE FUNCTION tf()",
                "public",
                "tf"
            ),
            "CREATE TRIGGER t BEFORE INSERT ON public.tb FOR EACH ROW EXECUTE FUNCTION public.tf()"
        );
        assert_eq!(
            qualify_exec_function("… EXECUTE PROCEDURE app.tf()", "public", "tf"),
            "… EXECUTE PROCEDURE app.tf()"
        );
        assert_eq!(
            qualify_on_table(
                "CREATE OR ALTER TRIGGER [dbo].trg ON tbl AFTER INSERT AS BEGIN END",
                "[dbo]",
                "tbl"
            ),
            "CREATE OR ALTER TRIGGER [dbo].trg ON [dbo].tbl AFTER INSERT AS BEGIN END"
        );
    }

    /// ★ 삭제 문(10-01): 종류·방언별 · PG 트리거 ON 표 · MSSQL 인덱스 ON 표 · PG 서명 · 미지원 None.
    #[test]
    fn drop_sql_per_kind_and_dialect() {
        let mk = |kind: ObjectKind, extra: &str| ObjectInfo {
            db: String::new(),
            schema: "S".into(),
            name: "N".into(),
            kind,
            status: String::new(),
            modified: String::new(),
            extra: extra.into(),
        };
        let o = mk(ObjectKind::Table, "");
        assert!(drop_sql(Dialect::Oracle, &o)
            .unwrap()
            .starts_with("DROP TABLE "));
        assert_eq!(
            drop_sql(Dialect::Oracle, &mk(ObjectKind::PackageBody, "")).unwrap(),
            format!("DROP PACKAGE BODY {}", qualified(Dialect::Oracle, "S", "N"))
        );
        assert_eq!(
            drop_sql(Dialect::Mssql, &mk(ObjectKind::MaterializedView, "")).unwrap(),
            format!("DROP VIEW {}", qualified(Dialect::Mssql, "S", "N"))
        );
        assert_eq!(
            drop_sql(Dialect::Postgres, &mk(ObjectKind::Trigger, "tbl")).unwrap(),
            format!(
                "DROP TRIGGER {} ON {}",
                quote_ident(Dialect::Postgres, "N"),
                qualified(Dialect::Postgres, "S", "tbl")
            )
        );
        assert_eq!(
            drop_sql(Dialect::Postgres, &mk(ObjectKind::Trigger, "")),
            None
        );
        assert_eq!(
            drop_sql(Dialect::Mssql, &mk(ObjectKind::Index, "tbl · UNIQUE")).unwrap(),
            format!(
                "DROP INDEX {} ON {}",
                quote_ident(Dialect::Mssql, "N"),
                qualified(Dialect::Mssql, "S", "tbl")
            )
        );
        assert_eq!(
            drop_sql(
                Dialect::Postgres,
                &mk(ObjectKind::Function, "integer, text")
            )
            .unwrap(),
            format!(
                "DROP FUNCTION {}(integer, text)",
                qualified(Dialect::Postgres, "S", "N")
            )
        );
        assert_eq!(drop_sql(Dialect::Oracle, &mk(ObjectKind::DbLink, "")), None);
    }

    /// ★ 101 §5: 연결된 서버 스크립트 = DROP 줄 주석 · SQL Server 제품은 @srvproduct만 · 자기 자격/원격 사용자 매핑 · 옵션마다 한 줄 · 비밀번호 자리표시.
    #[test]
    fn linked_server_script_shape() {
        let mut i = LinkedServerInfo {
            name: "LNK".into(),
            product: "".into(),
            provider: "MSOLEDBSQL".into(),
            data_source: "10.0.0.5,1433".into(),
            catalog: "Sales".into(),
            options: vec![
                ("rpc out".into(), "true".into()),
                ("query timeout".into(), "0".into()),
            ],
            logins: vec![
                (String::new(), true, String::new()),
                ("app".into(), false, "ruser".into()),
            ],
            ..Default::default()
        };
        let sc = linked_server_script(&i);
        assert!(sc.contains(
            "-- EXEC master.dbo.sp_dropserver @server = N'LNK', @droplogins = 'droplogins';"
        ));
        assert!(sc.contains("sp_addlinkedserver @server = N'LNK', @srvproduct = N'', @provider = N'MSOLEDBSQL', @datasrc = N'10.0.0.5,1433', @catalog = N'Sales';"));
        assert!(sc.contains("@useself = N'True', @locallogin = NULL;"));
        assert!(sc.contains("@useself = N'False', @locallogin = N'app', @rmtuser = N'ruser', @rmtpassword = N'********';"));
        assert!(sc.contains("@optname = N'rpc out', @optvalue = N'true';"));
        assert!(sc.trim_end().ends_with("GO"));
        i.product = "SQL Server".into();
        i.data_source = "LNK".into();
        let sc = linked_server_script(&i);
        assert!(sc.contains("@srvproduct = N'SQL Server';"), "{sc}");
        assert!(!sc.contains("@datasrc"));
        let o = ObjectInfo {
            db: String::new(),
            schema: String::new(),
            name: "L'NK".into(),
            kind: ObjectKind::LinkedServer,
            status: String::new(),
            modified: String::new(),
            extra: String::new(),
        };
        assert_eq!(
            drop_sql(Dialect::Mssql, &o).as_deref(),
            Some("EXEC master.dbo.sp_dropserver @server = N'L''NK', @droplogins = 'droplogins'")
        );
        assert!(drop_sql(Dialect::Oracle, &o).is_none());
        assert!(ObjectKind::LinkedServer.has_source());
    }

    /// ★ 10-01 ⑮: 작업 단위 전환 문장의 대상 이름(방언별).
    #[test]
    fn context_switch_names() {
        use super::context_switch_name as f;
        assert_eq!(
            f(Dialect::Mssql, "USE [APPDB_MS]").as_deref(),
            Some("APPDB_MS")
        );
        assert_eq!(f(Dialect::Mysql, "use `shop`;").as_deref(), Some("shop"));
        assert_eq!(
            f(
                Dialect::Oracle,
                "ALTER SESSION SET CURRENT_SCHEMA = APPDB_SB"
            )
            .as_deref(),
            Some("APPDB_SB")
        );
        assert_eq!(
            f(Dialect::Oracle, "alter session set current_schema=\"Sb\";").as_deref(),
            Some("Sb")
        );
        assert_eq!(
            f(
                Dialect::Oracle,
                "ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY'"
            ),
            None
        );
        assert_eq!(
            f(Dialect::Postgres, "SET search_path TO sales, public").as_deref(),
            Some("sales")
        );
        assert_eq!(
            f(Dialect::Postgres, "SET search_path = \"My\"").as_deref(),
            Some("My")
        );
        // ★ T-327 ⑤ #24(11-06): SESSION/LOCAL · `"$user"` 건너뜀 · 작은따옴표 · 공백 없는 `=` · `SET SCHEMA` · 소문자 `to`.
        assert_eq!(
            f(
                Dialect::Postgres,
                "SET SESSION search_path TO \"$user\", public"
            )
            .as_deref(),
            Some("public")
        );
        assert_eq!(
            f(Dialect::Postgres, "set local search_path = 'sales', hr").as_deref(),
            Some("sales")
        );
        assert_eq!(
            f(Dialect::Postgres, "SET search_path='a'").as_deref(),
            Some("a")
        );
        assert_eq!(
            f(Dialect::Postgres, "SET search_path to tools;").as_deref(),
            Some("tools")
        );
        assert_eq!(
            f(Dialect::Postgres, "SET SCHEMA 'hr'").as_deref(),
            Some("hr")
        );
        assert_eq!(
            f(Dialect::Postgres, "SET SESSION SCHEMA \"Hr\";").as_deref(),
            Some("Hr")
        );
        assert_eq!(
            f(Dialect::Postgres, "SET search_path TO \"$user\"").as_deref(),
            None,
            "실제 스키마가 없으면 없음"
        );
        assert_eq!(f(Dialect::Postgres, "SET statement_timeout = 0"), None);
        assert_eq!(
            f(Dialect::Postgres, "SET LOCAL statement_timeout = 0"),
            None
        );
        assert_eq!(f(Dialect::Mssql, "SELECT 1"), None);
    }

    /// T-209 구멍 1: Oracle 이름 인덱스의 `TRIGGER` · `JOB` 은 폴더 질의가 그 이름을 돌려주는 종류로 간다(표 트리거 ·
    /// 스케줄러 작업) — 아니면 검색 일치를 폴더 완성 디프가 지운다. 그 밖의 종류 문자는 종전대로.
    #[test]
    fn oracle_index_kinds_match_the_folder_that_lists_them() {
        assert_eq!(
            index_kind(Dialect::Oracle, "TRIGGER"),
            Some(ObjectKind::Trigger)
        );
        assert_eq!(
            index_kind(Dialect::Oracle, "JOB"),
            Some(ObjectKind::SchedulerJob)
        );
        assert_eq!(
            index_kind(Dialect::Oracle, "TABLE"),
            Some(ObjectKind::Table)
        );
        assert_eq!(
            index_kind(Dialect::Oracle, "PROGRAM"),
            Some(ObjectKind::SchedulerProgram)
        );
        assert_eq!(index_kind(Dialect::Oracle, "LOB"), None);
    }
}
