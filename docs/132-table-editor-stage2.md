# 132 · 구조 편집기 2단계 — 저장 옵션 · 시퀀스 · 뷰 · 파티션 · SQLite 재생성 (2026-12-06 · 설계 초안 · 구현 없음)

> **요구(사용자 12-06 · D-585 ⑩)**: 테이블 구조 편집기([119](119-table-editor-design.md) · T-525)의 2단계(E-5)를 **전부** 착수한다 — 저장 옵션 · 뷰 · 시퀀스 · 파티션 · SQLite 테이블 재생성.
> **번복되는 결정**: D-318(재생성 금지) · D-320(SQLite 재생성 제외)을 번복하고 D-319(2단계는 결정 뒤)를 해제한다. 번복은 **SQLite 재생성 한 곳에만** 미친다 — 다른 방언의 drop-recreate 금지는 그대로다(§8-1).
> **상태**: 개발 초안(12-06 · 개발 세션 작성 · 협업 번호 배정 · [journal 12-06 §6](journal/2026-12-06.md)). **§12 = ✅ 사용자 확정 12-06 D-586**(a~g · i = 질문 창 · 전부 권장안 · h · j = 권장안으로 두고 사용자 확인 대기) → 조각별로 구현한다(S-1부터). 수치(크기 · 시간)는 전부 [미측정]이다.
> **근거 조사**: 협업 세션 코드 조사 A~H(12-06 · 읽기만) — 이 문서의 "지금" 서술은 그 조사의 파일:줄에 기댄다(§2).

## 0. 한 줄 결론

2단계는 **다섯 조각을 위험이 낮은 순서로** 넣는다: 저장 옵션 → 시퀀스 → 뷰 → 파티션 → SQLite 재생성. 공통 바탕은 셋이다 — ① 구조 편집기 탭이 **객체 종류**를 알게 한다(지금은 테이블 고정) ② 카탈로그가 옵션 · 시퀀스 · 파티션을 **글이 아니라 칸으로** 읽는다(지금은 서버 DDL 글뿐) ③ 방언별 가부를 `nsql-ddl` 안 **능력표 한 곳**에 모은다(지금은 렌더러 분기에 흩어져 있다). 데이터를 다시 쓰는 변경(테이블스페이스 이동 · 엔진 변경 · 파티션 삭제 · SQLite 재생성)은 전부 **위험 등급 + 사전 검사 + 재확인**을 거치고, SQLite 재생성은 **한 트랜잭션 · 행 수 대조 · 외래키 검사** 세 겹을 통과하지 못하면 통째로 되돌린다.

## 1. 범위

| 조각 | 넣는 것 | 넣지 않는 것 |
|---|---|---|
| 저장 옵션 | 테이블 수준 옵션 읽기 · 표시 · 변경(방언별 §4 표) · 새 테이블에서 지정 | 세그먼트 세부 저장 절(Oracle `STORAGE(…)` · `PCTFREE`) · 인덱스의 테이블스페이스 |
| 시퀀스 | 속성 편집 · 새 시퀀스 · 이름 변경 · 코멘트(§5) | 식별 열(identity)에 딸린 내부 시퀀스 · MySQL(시퀀스 없음) · SQLite |
| 뷰 | 이름 변경 · 뷰/컬럼 코멘트 · `WITH CHECK OPTION` 표시 · 정의 SQL은 **소스 열기 탭으로 잇는다**(§6) | 구체화 뷰 · 정의 SQL을 편집기 안에서 따로 고치는 화면(중복 편집기) |
| 파티션 | 방식 · 키 · 파티션 목록 읽기 · 파티션 추가 · 삭제 · 새 테이블에서 `PARTITION BY`(§7) | 기존 일반 테이블을 파티션 테이블로 바꾸기(재생성) · 분할/병합/교환 · 서브파티션 편집 |
| SQLite 재생성 | 지금 "재생성 필요"로 막는 변경을 공식 12단계로 적용(§8) · 기본 꺼짐 | 다른 방언의 재생성 · `WITHOUT ROWID` ↔ rowid 전환 |

**범위 밖으로 명시**(119가 2단계 후보로 적었으나 D-585 ⑩에 들어 있지 않은 것): 시노님 · 인덱스 단독 편집 · 트리거 목록 링크 · 권한(GRANT) · 엔진 별도 프로세스(D-329). 요청이 오면 새 번호로 연다.

## 2. 지금 상태(조사 요약)

| 자리 | 지금 | 2단계에 뜻하는 것 |
|---|---|---|
| 모델 `nsql_ddl::Table` | `schema · name · comment · columns · keys · indexes` — 테이블 옵션은 코멘트뿐 · `Change`에 옵션 변이 없음 | 옵션 · 파티션 칸과 변이를 더한다 |
| 방언 가부 | 능력표 없음 — 렌더러의 `match d` 분기에서 `block(Reason::NeedsRebuild / NotSupported)` | 새 조각은 능력표로(§3-3) · 기존 분기는 옮기지 않는다 |
| 탭 | `enum Section { Columns, Keys, Indexes, History }` · 탭 키 `tbl:` · 제목 · 적재 · 응답 매칭 · diff 전부 테이블 고정 | 객체 종류와 종류별 섹션 집합(§3-1) |
| 카탈로그 | 저장 옵션 · 시퀀스 속성 · 파티션 방식/키 · 뷰 check option을 칸으로 읽는 곳이 거의 없다(서버 DDL 글 · SQL 안 이어 붙이기) | 구조화 읽기를 새로(§3-2) |
| 생성 DDL의 빈 곳 | PostgreSQL 테이블 DDL에 `PARTITION BY/OF` · `WITH(…)` · `TABLESPACE` 없음 · SQL Server에 `ON <스킴>` · 압축 없음 · SQL Server 시퀀스에 `CACHE` 없음 · MariaDB 시퀀스가 목록에 없음 | **보수적 생성 원칙(100 §5) 위반 후보** — 2단계 읽기를 넣으면서 함께 메운다(§3-2 끝) |
| 실행 | 위험 검사 `risk_checks` · 서버 재확인(D-325) · 문장 하나씩 · 첫 문장에서 객체 백업 · 중간 실패 = 중단(D-321) · 트랜잭션 묶음 없음 | SQLite 재생성만 묶음 실행이 필요하다(§8-3) |
| 시험 | `tbledit` · `nsql-ddl` · 객체 백업에 MC/DC 시험 0 | 새 판정 함수는 MC/DC로(§10) |
| SQLite | 재생성 코드 0 · `PRAGMA foreign_keys` 등 처리 0 · 테이블에 기대는 뷰를 찾는 함수 없음 | 전부 새로(§8) |
| 진입 가드 | 우클릭 · 상세 · 카드는 테이블만 · **팔레트 경로는 종류 검사 없이 구조 편집기를 열었다** | 12-06 수정(테이블만) — 2단계에서 종류별 진입으로 바뀐다 |

## 3. 공통 바탕

### 3-1. 탭이 객체 종류를 안다

- 탭 상태에 `kind: EditKind { Table, View, Sequence }`를 둔다. 섹션 집합은 종류가 정한다.

| 종류 | 섹션 | 머리 줄 |
|---|---|---|
| Table | Columns · Keys · Indexes · **Options** · **Partitions**(파티션 테이블 · 새 테이블만) · History | 이름 · 코멘트 |
| View | Columns(이름 · 타입 읽기 전용 · 코멘트만 편집) · **Options**(check option 읽기) · History | 이름 · 코멘트 · [정의 열기] |
| Sequence | **Properties**(속성 · 값 두 열 · 구현 = `Section::Options` 라벨 "Properties" · S-3) · History | 이름 · 코멘트 |

- **새 위젯을 만들지 않는다.** Options · Properties는 기존 섹션 그리드에 "속성 · 값 · 설명" 세 열을 쓰는 **행 = 속성 하나** 꼴이다(값 칸의 편집기는 기존 것 = 글 · 체크 · 고르기 목록). 시퀀스 속성 폼도 이 그리드다.
- 섹션 탭 버튼의 고정 배열(그리기)을 종류별 목록으로 바꾼다. 탭 키는 `tbl:` · `vw:` · `seq:`로 나눈다(같은 이름의 테이블과 시퀀스가 한 스키마에 있을 수 있다) — **S-3 정정** = 접두는 `tbl:` 하나로 두고 경로로 나눈다(`tbl:<host>/seq/<s>.<q>` · 뷰는 `view/` 예정 · 뷰 탭 판별이 `tbl:` 접두에 걸려 있다).
- 진입: 우클릭 · 상세 패널 · 카드 · 팔레트가 **같은 판정 함수 하나**(`edit_kind_of(ObjectKind, Dialect) -> Option<EditKind>`)를 쓴다. 지금처럼 자리마다 `kind == Table`을 따로 쓰지 않는다(12-06 결함의 원인).
- 기동 명령: `tbledit.open:<s.t>`는 그대로 테이블 · `tbledit.open_view:<s.v>` · `tbledit.open_seq:<s.q>` · `tbledit.new_seq:<s>`를 더한다. `tbledit.section:<id>`에 `options` · `partitions` · `props`.

### 3-2. 카탈로그 — 칸으로 읽기

`nsql-catalog`에 읽기 함수 셋을 더한다. 전부 **구조 편집기를 열 때만** 돈다(지연 로딩 · 기동 0 · 탐색기 트리 펼침과 무관).

| 함수 | 돌려주는 것 | 원천(방언별) |
|---|---|---|
| `table_options(schema, table)` | `Vec<(OptKey, String)>` | Oracle `all_tables`(tablespace · compression · logging · IOT 여부) / PostgreSQL `pg_class`(reltablespace · reloptions · relam · relpersistence) / MySQL · MariaDB `information_schema.tables`(engine · row_format · table_collation · create_options) + **auto_increment = `SHOW CREATE TABLE` 글**(S-2 정정 · `information_schema.tables.auto_increment`는 통계 캐시라 ALTER 뒤에도 옛 값 = 61 §3) / SQL Server `sys.partitions.data_compression` + `sys.indexes`·`sys.data_spaces`(파일 그룹 · 스킴) / SQLite `sqlite_master.sql` 꼬리(`WITHOUT ROWID` · `STRICT`) |
| `sequence_props(schema, name)` | start · increment · min · max · cache · cycle · order(Oracle) · 타입(PG · SQL Server) · 마지막 값(읽기 전용) | Oracle `all_sequences` / PostgreSQL `pg_sequences` / SQL Server `sys.sequences`(**cache 포함**) / MariaDB `information_schema.sequences`(없으면 시퀀스 테이블 직접 조회) |
| `partitioning(schema, table)` | 방식(range · list · hash · interval · key) · 키 식 · 파티션 목록(이름 · 경계 · 테이블스페이스) | Oracle `all_part_tables` · `all_part_key_columns` · `all_tab_partitions.high_value` / PostgreSQL `pg_partitioned_table` + `pg_get_partkeydef` + 자식의 `pg_get_expr(relpartbound)` / MySQL · MariaDB `information_schema.partitions` / SQL Server 파티션 함수 · 스킴 · 분할 열 · 경계값(`sys.partition_range_values`) |

- Oracle `all_tab_partitions.high_value`는 LONG 칸이다 — 이어 붙이거나 `WHERE`에 쓸 수 없으므로 칸 그대로 SELECT해 클라이언트에서 읽는다(LONG 칸 = 이어 붙이기 · WHERE 불가 · 12-06 Oracle 시나리오에서 `user_ind_expressions.column_expression`으로 확인한 제약).
- 뷰의 check option: Oracle `all_constraints`(type `V`) · PostgreSQL `information_schema.views.check_option` · MySQL `information_schema.views.check_option` · SQL Server `sys.views.with_check_option`. 읽기 전용 표시다.
- **생성 DDL의 빈 곳 메우기**(§2 표): 같은 읽기 결과를 `gen.rs`의 앱 조립 길이 쓰게 한다 — PostgreSQL 테이블 DDL의 `PARTITION BY` · `WITH(…)` · `TABLESPACE` · 자식의 `PARTITION OF … FOR VALUES` · SQL Server의 `ON <스킴>(<열>)` · `DATA_COMPRESSION` · 시퀀스 `CACHE` · MariaDB 시퀀스 목록. 객체 백업이 이 DDL을 쓰므로 **파티션 조각보다 먼저** 들어가야 한다(백업이 파티션 절을 잃으면 되살릴 수 없다). — **✅ 12-06 ccec2ee6(S-5 선행 · §11-5)** = PostgreSQL `PARTITION BY` · `WITH(…)` · `TABLESPACE` · `UNLOGGED` · 자식 `PARTITION OF` · SQL Server `ON <스킴>(<열>)` / `ON <그룹>` · `DATA_COMPRESSION` · 시퀀스 `CACHE` · 남음 = MariaDB 시퀀스 목록 · PG 접근 방식(`USING`).

### 3-3. 능력표

`nsql-ddl`에 `fn caps(d: Dialect) -> &'static DdlCaps`를 둔다(의존 0 · 상수 표). 새 조각의 가부는 전부 여기서 읽는다.

```
struct DdlCaps {
    options: &'static [OptSpec],        // 이 방언이 아는 테이블 옵션과 변경 등급
    sequences: SeqCaps,                 // 있음/없음 · restart · cache · cycle · order · 타입 — S-3 정정 = `&[OptSpec]`(빈 표 = 없음) · `options_of(kind)`
    view_replace: ViewReplace,          // OrReplace · OrAlter · DropCreateInTx
    partition: PartCaps,                // 방식 · add/drop · 새 테이블 지정
    rebuild: bool,                      // SQLite만 true
}
struct OptSpec { key: OptKey, input: OptInput /* Text · Bool · Choice(&[..]) */, change: OptChange }
enum OptChange { Cheap, Rewrites, CreateOnly, ReadOnly }
```

- 화면은 능력표로 행을 만든다 — `CreateOnly`는 기존 테이블에서 잠금(사유 툴팁) · `ReadOnly`는 늘 잠금 · `Rewrites`는 위험 등급 **경고**와 재확인.
- 기존 렌더러의 `match d` 분기는 **옮기지 않는다**(회귀 위험 대비 이득 없음 · 30 "두 번째 만나면 부품" = 새로 만나는 다섯 조각부터).

## 4. 저장 옵션

| 방언 | 옵션 | 변경 등급 | 문장 |
|---|---|---|---|
| Oracle | 테이블스페이스 | Rewrites | `ALTER TABLE t MOVE TABLESPACE x UPDATE INDEXES` 한 문장(**S-2 정정** · 인덱스 REBUILD 문장을 덧붙이지 않는다 — 제약이 만든 인덱스 이름을 추측하다 중간에 멈추면 UNUSABLE 인덱스가 남는다 · 12.2↑ · 그 아래 판은 문장 거절 = 무변경 · [실서버 미확인]) |
| | 압축 | Cheap(새 행부터 · **S-2 정정**) | `ALTER TABLE t COMPRESS / NOCOMPRESS`(새 행부터) |
| | 로깅 | Cheap | `ALTER TABLE t LOGGING / NOLOGGING` |
| PostgreSQL | 테이블스페이스 | Rewrites(배타 잠금) | `ALTER TABLE t SET TABLESPACE x` |
| | fillfactor(**S-2 = fillfactor만** · 그 밖 reloptions 없음) | Cheap(새 페이지부터) | `ALTER TABLE t SET (fillfactor = n)` · 값을 비우면 `RESET (fillfactor)` |
| | UNLOGGED | Rewrites | `ALTER TABLE t SET LOGGED / UNLOGGED` |
| | 접근 방식(AM) | CreateOnly | 새 테이블 `USING …` |
| MySQL · MariaDB | 엔진 | Rewrites | `ALTER TABLE t ENGINE = x` |
| | 행 형식 | Rewrites | `ALTER TABLE t ROW_FORMAT = x` |
| | 기본 문자셋 · 정렬 | Cheap(**기존 컬럼은 안 바뀜**) | `ALTER TABLE t DEFAULT CHARACTER SET x COLLATE y` — `CONVERT TO`는 넣지 않는다(데이터 변환 · 손실 가능) |
| | AUTO_INCREMENT 다음 값 | Cheap | `ALTER TABLE t AUTO_INCREMENT = n` |
| SQL Server | 데이터 압축 | Rewrites | `ALTER TABLE t REBUILD WITH (DATA_COMPRESSION = x)` |
| | 파일 그룹 · 파티션 스킴 | ReadOnly(기존) · CreateOnly(새 테이블 `ON`) | — (이동 = 클러스터형 인덱스 재생성 = 넣지 않음) |
| SQLite | `WITHOUT ROWID` · `STRICT` | CreateOnly | 새 테이블 꼬리 |

- 모델: `Table.options: Vec<(OptKey, String)>` · 변이 `Change::TableOption { key, from, to }`. `diff`는 값이 달라진 옵션만 낸다.
- 위험 검사: `Rewrites` 옵션은 `risk_checks`에 **테이블 행 수**(`TableRows`)를 더해 미리보기에 "N행을 다시 씁니다"를 보인다. 운영 프로필은 종전 규칙(D-326) 그대로 검사 강제.
- 보수적 원칙: 화면에 없는 옵션(읽지 않은 것)은 **건드리지 않는다** — 문장은 바뀐 옵션 하나만 싣는다(전체 옵션을 다시 쓰는 `ALTER`를 만들지 않는다).

## 5. 시퀀스

| 속성 | Oracle | PostgreSQL | SQL Server | MariaDB |
|---|---|---|---|---|
| INCREMENT · MIN · MAX · CYCLE · CACHE | ✓ | ✓ | ✓ | ✓ |
| 다음 값 다시 잡기 | `RESTART START WITH n`(18c↑ · 그 아래는 잠금) | `RESTART WITH n` | `RESTART WITH n` | `RESTART WITH n` |
| ORDER | ✓ | — | — | — |
| 타입 | — | ✓(`AS bigint` 등) | 새 시퀀스만 | — |
| 이름 변경 | `RENAME a TO b` | `ALTER SEQUENCE … RENAME TO` | `sp_rename` | `RENAME TABLE` |
| 코멘트 | — | `COMMENT ON SEQUENCE` | — | — |

- 모델: ~~`nsql_ddl::Sequence { schema, name, comment, props: Vec<(SeqKey, String)> }` · `diff_sequence`~~ → **S-3 정정 = `nsql_ddl::Table`을 그릇으로**(schema · name · comment · options만 채움 · 되돌리기 · dirty · 서버 재확인 D-325가 `Table` 비교에 걸려 있어 그대로 탄다) · `OptKey` 시퀀스 열쇠 9 · `sequence_plan(d, orig, edit)` · `create_sequence(d, t)`(§11-3).
- 위험: **다음 값 다시 잡기**와 MAX를 현재 값 아래로 내리는 변경 = 경고(중복 키 가능) — 미리보기에 현재 마지막 값과 함께 보인다. 그 밖은 정보 등급.
- 문장은 **바뀐 속성만** 싣는다(`ALTER SEQUENCE s INCREMENT BY 5`).
- MySQL · SQLite: 능력표 `sequences` 빈 표 → 진입 자체가 없다. MariaDB 시퀀스 = **나중**(S-3에 넣지 않음 · 위 표의 MariaDB 열은 후속 조각 · `MARIADB_SEQUENCES` 삭제) → **12-08 cce3e0b4 = 탐색기 폴더 · 목록 · 생성 DDL**(편집은 여전히 없음 · §11-8).
- 코멘트 = PostgreSQL만(그 밖은 Blocked NotSupported) · Oracle 이름 변경 `RENAME a TO b`는 스키마 없이(자기 스키마만).

## 6. 뷰

- 뷰 정의 SQL은 이미 **소스 열기 탭**(100)에서 고치고 실행한다(스키마 한정 · `CREATE OR REPLACE/ALTER` 변환 포함). 구조 편집기에 정의 편집기를 또 두면 같은 본문에 편집 길이 둘이 된다 → **두지 않는다**. 머리 줄의 [정의 열기]가 그 탭을 연다.
- 구조 편집기가 뷰에 더하는 것:
  - 이름 변경: Oracle `RENAME a TO b` · PostgreSQL `ALTER VIEW … RENAME TO` · MySQL `RENAME TABLE` · SQL Server `sp_rename`(**정의 글 안의 이름은 안 바뀐다** → 경고) · SQLite = 없음(DROP + CREATE = 트랜잭션 안 · 능력표 `DropCreateInTx`).
  - 코멘트: 뷰 코멘트 · 컬럼 코멘트(Oracle · PostgreSQL · SQL Server 확장 속성). MySQL 뷰는 코멘트 없음.
  - 컬럼 목록(이름 · 타입) 읽기 전용 · check option 읽기 전용.
- 모델: `nsql_ddl::View { schema, name, comment, columns: Vec<ViewColumn { name, data_type, comment }>, check_option }` · 변이 = RenameView · ViewComment · ViewColumnComment 셋.
- 위험: 이름 변경은 **기대는 객체가 깨질 수 있다** → 경고 + 의존 객체 수(이미 있는 `dependencies` 읽기 · SQLite는 §8-2의 새 함수) — **S-4 정정 = 경고 등급만**(의존 객체 수 표시는 하지 않음 · 남은 일) → **✅ 12-08 46efa533**(§11-8 · ★ 정정 = "이미 있는 `dependencies` 읽기"는 코드와 달랐다 — `dependencies()`는 방향이 반대(이 객체가 참조하는 것)라 기대는 쪽을 세는 질의를 새로 썼다) · SQLite 뷰 이름 변경 = S-6(묶음 실행과 함께) — **✅ 12-06 54454051**(지우고 새 이름으로 다시 만들기 · §11-7).

## 7. 파티션

### 7-1. 읽기와 표시
Partitions 섹션 = 머리(방식 · 키 식 — 읽기 전용) + 파티션 행(이름 · 경계 · 테이블스페이스 · 행 수[통계 값]). — **S-5 정정** = 행은 **이름 · 경계 둘**(테이블스페이스 · 통계 행 수 칸 없음) · 방식 · 키는 옵션 섹션의 `partition_by` 줄(§11-6).

### 7-2. 넣는 연산

| 연산 | Oracle | PostgreSQL | MySQL · MariaDB | SQL Server |
|---|---|---|---|---|
| 새 테이블에서 방식 · 키 · 첫 파티션 지정 | ✓ | ✓(부모 + 자식 `PARTITION OF`) | ✓ | 읽기만(함수 · 스킴은 별도 객체) |
| 파티션 추가 | `ADD PARTITION` | `CREATE TABLE … PARTITION OF … FOR VALUES` | `ADD PARTITION` | 읽기만 |
| 파티션 삭제 | `DROP PARTITION` | `DROP TABLE <자식>` | `DROP PARTITION` | 읽기만 |
| 이름 변경 | `RENAME PARTITION` | `ALTER TABLE <자식> RENAME TO` | — | — |

- **파티션 삭제 = 그 파티션의 행이 전부 사라진다** → 위험 등급 **위험** · 사전 검사 = 그 파티션의 실제 행 수(`COUNT(*)` — Oracle `PARTITION (p)` · PostgreSQL 자식 테이블 · MySQL `PARTITION (p)`) · 미리보기에 "N행 삭제" · 운영 프로필은 종전 2단 확인. 객체 백업은 DDL만 담는다는 점을 재확인 문구에 밝힌다(데이터는 백업되지 않는다).
- Oracle 전역 인덱스: `DROP PARTITION` 뒤 UNUSABLE이 된다 → 문장에 `UPDATE INDEXES`를 붙인다.
- 기존 일반 테이블 → 파티션 테이블은 넣지 않는다(재생성 = D-318의 남은 범위).
- 모델: ~~`Table.partitioning: Option<Partitioning { method, key, parts: Vec<Partition { name, bound, tablespace, origin }> }>`~~ → **S-5 정정 = `Table.partitions: Vec<Partition{name, bound, origin}>` + 방식 · 키는 옵션 `OptKey::PartitionBy`(`partition_by` · 글 그대로 예 `RANGE (yr)`)** — 옵션 장치(읽기 · 잠금 · 새 테이블 지정)를 그대로 쓴다 · 변이 AddPartition · DropPartition · RenamePartition.
- 운영 프로필 2단 확인 = 종전 위험 등급 장치 그대로(파티션용으로 따로 만든 것 없음 · S-5).
- 경계 칸은 **글 그대로** 다룬다(서버가 돌려준 식 · 사용자가 친 식을 해석하지 않는다).

## 8. SQLite 재생성

> **구현 = §11-7(12-06 · fef4c29a · 67cdfda9 · acaa9776 · fix 00e903e8 = 원본 제약은 이름 없이 다시 만든다 · 이 절보다 우선)** — 기대는 뷰는 `nsql-catalog`의 새 함수가 아니라 계획기 `mentions`(토큰)로 고르고 · 사후 검사 = 다시 만든 뷰마다 `SELECT 1 FROM <뷰> LIMIT 0` · 모델이 담지 못하는 원본(CHECK · COLLATE · AUTOINCREMENT · 생성 컬럼 …)은 충실도 관문 `fidelity`가 거절 · 테이블 이름 변경과 동시 = 거절 · `legacy_alter_table`은 건드리지 않음.

### 8-1. 번복의 범위
D-318의 "재생성 금지"는 **SQLite에 한해** 푼다. 다른 방언은 그대로 금지다(서버가 `ALTER`로 할 수 있고, 재생성은 권한 · 의존 객체 · 큰 테이블에서 위험하다). 설정 `tbledit.sqlite_rebuild`(Bool · **기본 꺼짐** = D-320 원안의 기본값)를 켰을 때만 지금 "재생성 필요"로 막던 변경이 계획에 들어간다.

### 8-2. 절차(SQLite 공식 문서의 12단계 그대로)

1. `PRAGMA foreign_keys`를 읽어 켜져 있으면 끈다(이 PRAGMA는 트랜잭션 안에서는 효과가 없다 → **트랜잭션 밖에서**).
2. `BEGIN IMMEDIATE`.
3. 그 테이블에 딸린 인덱스 · 트리거 · **기대는 뷰**의 `CREATE` 글을 `sqlite_master`에서 모은다.
4. 새 구조로 `CREATE TABLE "<이름>__nsql_new"`.
5. `INSERT INTO "<이름>__nsql_new" (<공통 컬럼>) SELECT <공통 컬럼> FROM "<이름>"`.
6. 기대는 뷰 `DROP VIEW` → `DROP TABLE "<이름>"`.
7. `ALTER TABLE "<이름>__nsql_new" RENAME TO "<이름>"`.
8. 인덱스 · 트리거 다시 만들기(컬럼 이름이 바뀌었으면 119의 이름 따라가기 도우미로 글을 고친다).
9. 뷰 다시 만들기.
10. `PRAGMA foreign_key_check` — **행이 하나라도 나오면 실패**.
11. `COMMIT`.
12. 1에서 껐으면 `PRAGMA foreign_keys = ON`으로 되돌린다(**성공 · 실패 어느 쪽이든**).

- `PRAGMA legacy_alter_table`은 **건드리지 않는 것을 기본**으로 한다. 3.26↑ 기본값(꺼짐)에서는 7단계 `RENAME`이 스키마 전체를 다시 검사하므로, 원본을 지운 뒤 그 이름을 가리키는 뷰 · 다른 테이블의 트리거가 남아 있으면 `RENAME`이 실패할 수 있다 [미확인 · 구현 조각에서 실제 SQLite 판으로 확인] → 기대는 뷰는 **6단계 전에 DROP**하고 9단계에서 다시 만든다(3단계에서 글을 모아 둠). 다른 테이블의 트리거가 걸리면 그때 '절차 안에서만 켰다가 12단계에서 되돌림'을 검토한다.

- 기대는 뷰 찾기: 지금 함수가 없다 → `nsql-catalog`에 `sqlite_dependent_views(table)`을 새로 둔다(뷰 본문을 토큰으로 갈라 그 이름이 식별자로 나오는지 본다 · 문자열 · 주석 안은 제외 · 순수 함수 + 시험). 못 찾는 경우(뷰 안의 뷰)는 6단계 뒤 `sqlite_master`의 뷰 전부를 `SELECT 1 FROM <뷰> LIMIT 0`으로 열어 보는 **사후 검사**가 잡는다.

### 8-3. 데이터 보호 — 세 겹(61 §1-7을 이 경로에 맞춰)

| 겹 | 무엇 | 실패하면 |
|---|---|---|
| 사전 | 켜기 조건 = 설정 켬 · 그 세션에 열린 트랜잭션 없음 · 읽기 전용 아님 · 원본 행 수 `COUNT(*)` 기록 · 임시 이름이 비어 있음 · 가상 테이블 · `WITHOUT ROWID` 전환 아님 | 계획에 넣지 않고 사유를 보인다 |
| 실행 중 | 5단계 뒤 새 테이블 행 수 = 원본 행 수 · 10단계 외래키 검사 0행 · 뷰 사후 검사 통과 · 문장마다 오류 없음 | **`ROLLBACK`** — 2~10이 한 트랜잭션이므로 원본이 그대로 남는다 |
| 사후 | `COMMIT` 뒤 구조를 다시 읽어 기대 모델과 대조(종전 다시 읽기) · `PRAGMA foreign_keys` 원래 값 복구 확인 | 상태줄 "⚠ 외래키 설정 복구 실패"(값을 못 되돌린 경우) + 기록 탭 |

- 실행은 **묶음 하나**로 보낸다 — 지금의 "문장 하나씩 · 실패하면 중단"(D-321) 대신 이 경로만 "전부 아니면 전무"다. D-321은 비트랜잭션 DDL을 위한 규칙이고 SQLite의 DDL은 트랜잭션에 들어간다(`ddl_transactional() = true`).
- 판정 함수 = `sessions.rs` 식 순수 함수(`rebuild_allowed(설정, 트랜잭션 열림, 읽기 전용, 가상 테이블, rowid 전환) -> Result<(), Reason>` · `rebuild_verdict(원본 행 수, 새 행 수, fk 위반 수, 뷰 검사) -> Commit | Rollback(사유)`) + **MC/DC 시험**(52 §12).
- 컬럼 삭제 · 타입 변경처럼 값이 달라질 수 있는 변경은 종전 위험 검사(값 있는 행 수 · NULL 행 수)를 그대로 거친 뒤에 이 경로로 온다.
- 객체 백업: 첫 문장 전에 원본 `CREATE` 글 + 인덱스 · 트리거 글을 종전 길로 저장한다(이미 있는 원천). **데이터 백업 파일은 만들지 않는다**(트랜잭션 되돌리기가 그 역할 · 파일 사본은 큰 DB에서 비용이 크다) — 원하면 §12 결정 g.
- 다중 연결: 같은 파일에 공유 연결이 더 있으면 `BEGIN IMMEDIATE`가 `SQLITE_BUSY`로 실패할 수 있다 → 그대로 실패로 보이고 아무것도 바꾸지 않는다(재시도 없음).

## 9. 설정 · 부하 · 문구

| 항목 | 내용 |
|---|---|
| 새 설정 | `tbledit.sqlite_rebuild`(Bool · 기본 꺼짐) — 그 밖 새 키 없음(옵션 · 시퀀스 · 뷰 · 파티션은 `tbledit.enabled` 아래) |
| 열지 않는 것 | 세 겹 검사(§8-3)는 설정으로 끌 수 없다 · 파티션 삭제 행 수 검사는 `tbledit.risk_check`를 따르되 운영은 강제(D-326 그대로) |
| 부하원(39 §3) | 새 스레드 · 타이머 · 캐시 없음 — 읽기는 탭을 열 때 한 번 · 등재 = 카탈로그 질의 3종(끄는 키 = `tbledit.enabled`) |
| 네트워크(26 §8) | 탭 열기 왕복 +1(옵션 · MySQL은 +2 = `SHOW CREATE TABLE` · S-2 실제) · 파티션 테이블이면 +1 · 재접속 · 백그라운드 트래픽 없음 → §8 표에 한 줄 |
| 문구 | 새 영역 파일 `area/tbe2.rs`(`area_msgs!`) — 큰 `Msg`에 더하지 않는다(D-581 · D-582) |
| 지연 로딩 | 섹션 내용은 그 섹션을 처음 열 때 채운다(Partitions · Options) · 탭을 열지 않으면 비용 0 |
| 크기 · 메모리 | [미측정] — 조각마다 `size.gui_bytes` 증가를 perf.sh로 적는다(목표 = 다섯 조각 합 +0.3 MB 이하 [추정 목표]) |

## 10. 시험

| 층 | 무엇 |
|---|---|
| 순수 함수(`nsql-ddl`) | 옵션 · 시퀀스 · 뷰 · 파티션 diff/렌더 골든(5방언) · SQLite 재생성 계획 글 골든 · 인덱스/트리거 글의 이름 따라가기 |
| MC/DC | `rebuild_allowed` · `rebuild_verdict` · 옵션 변경 등급 판정 |
| 전수 | `edit_kind_of`(조건 하나 = 종류의 사상 → MC/DC 대상 아님 · 전 종류 열거 시험 · S-2 정정) |
| 왕복(보수적 원칙) | 만든 DDL로 다시 만들어 카탈로그를 대조 — 로컬 SQLite는 단위 시험에서, 서버 방언은 통합 시험(`nsql-drivers` integration) |
| V1 헤드리스 | `tbledit-options` · `tbledit-seq` · `tbledit-view` · `tbledit-part` · `tbledit-sqlite-rebuild`(성공 · 행 수 불일치 강제 · 외래키 위반 → 되돌림 확인 · 원본 그대로) |
| 실서버 | 방언마다 임시 객체가 필요하다(`nsqlt_` 접두 · 이름 명시 삭제 · 전후 건수 대조) — **프로필별 허락을 그때 다시 묻는다**(D-584 ①의 허락은 그 작업에 한함) · 정리 trap에 `DROP VIEW` · `DROP SEQUENCE` · 남은 수 검사 추가 |

## 11. 단계

| 순서 | 조각 | 크기 | 선행 |
|---|---|---|---|
| S-0 ✅ | 팔레트 경로의 종류 검사(12-06 결함 수정) | 소 | — |
| S-1 ✅ | 공통 바탕 = `EditKind` · 종류별 섹션 · 진입 판정 함수 하나 · 능력표 뼈대 · 문구 영역 — **12-06 fadd9fd0**(§11-1) | 중 | — |
| S-2 ✅ | 저장 옵션(읽기 → 모델 · diff · 렌더 → Options 섹션) — **12-06 9876d5da**(§11-2) · 생성 DDL의 옵션 빈 곳 메우기는 떼어 S-5 선행으로 | 중 | S-1 |
| S-3 ✅ | 시퀀스(읽기 · 모델 · Properties 섹션 · 새 시퀀스) — **12-06 b9c1c3fd**(§11-3) · SQL Server `CACHE`는 편집기 읽기에 들어감(생성 DDL `gen.rs`의 CACHE 빈 곳은 S-5 선행과 함께) · MariaDB 목록 · 시퀀스 = 나중 | 중 | S-1 |
| S-4 ✅ | 뷰(이름 · 코멘트 · 읽기 전용 컬럼 · [정의 열기]) — **12-06 297adbd2**(§11-4) · 남음 = 이름 변경 경고의 의존 객체 수 · SQLite 뷰 이름 변경 = ✅ 12-06 54454051(§11-7) | 소~중 | S-1 |
| S-5 ✅ | (선행 ✅ 12-06 ccec2ee6 · §11-5 · **본체 ✅ 12-06 6e135fde · §11-6**) 생성 DDL의 옵션 빈 곳 메우기(gen.rs의 PG `WITH` · `TABLESPACE` · SQL Server 압축 · `ON` = S-2에서 뗌) → 파티션 = 먼저 읽기 + 생성 DDL의 파티션 절(백업 원천) → 그다음 추가 · 삭제 · 새 테이블 | 대 | S-2 |
| S-6 ✅ | SQLite 재생성(판정 함수 · 계획 · 묶음 실행 · 세 겹 · 기대는 뷰 찾기) — **12-06 fef4c29a · 67cdfda9 · acaa9776**(§11-7) · SQLite 뷰 이름 변경 = ✅ 54454051 · 남음 = 재생성 + 테이블 이름 변경 동시 | 대 | S-1 |

조각마다 브랜치 하나 · V2 → V1 시나리오 → main. 실서버 판정은 조각이 끝난 뒤 묶어서 허락을 받는다.

### 11-1. S-1 구현 메모(12-06 · fadd9fd0 · 브랜치 `feat/tbledit-stage2-s1` · 앞 절보다 우선)

- **능력표** = `nsql-ddl/src/caps.rs`(신규) — `caps(d) -> &DdlCaps { options: &[OptSpec{key,input,change}], sequences: Option<SeqCaps>, view: ViewCaps{rename,comment,column_comment}, partition: PartCaps{None · ReadOnly · Edit{rename}}, rebuild }` · `EditKind{Table,View,Sequence}` · `OptKey` 13개(`id()`) · `OptChange{Cheap,Rewrites,CreateOnly,ReadOnly}` · `MARIADB_SEQUENCES`. 시험 5(D-586 고정 = 재생성은 SQLite만 · SQL Server 파티션 ReadOnly · MySQL 기본 문자셋 Cheap · SQLite 옵션 CreateOnly).
- **§3-3 초안과 달라진 점** ① `view_replace: ViewReplace` 대신 `view: ViewCaps{rename: ViewRename{Statement · StatementKeepsText · DropCreateInTx}, …}` — 뷰 정의는 소스 탭(D-586 a)이라 구조 편집기에 필요한 것은 이름 변경 길뿐 ② MySQL 표는 `sequences = None` · MariaDB는 호스트가 서버 판을 보고 `MARIADB_SEQUENCES`를 쓴다 ③ §3-1 진입 판정 `edit_kind_of(ObjectKind, Dialect)` 대신 둘로 나눔 = `edit_kind_of(ObjectKind)`(종류 사상) + `edit_entry(ObjectKind)`(지금 = 테이블만) · 방언 인자 없음(우클릭 메뉴 자리는 방언을 모른다 · 방언 가부는 여는 쪽 `caps(d).edits(kind)`).
- **앱** = 진입 자리(탐색기 우클릭 · `menu_pick` · 상세 패널 · 상세 동작 · objlink 카드)가 `app::tbledit::edit_entry` 하나를 쓴다 · 뷰 상태에 `kind` 칸 + `Section::of(kind)` + `set_section` 가드.
- **검증(개발)** = nsql-ddl 26/0 · `cargo test -p nexa-sql tbledit` 31/0 · explorer 37/0 · clippy 1.99.1 ✓ · V1 `tbledit`(SQLite · 헤드리스) 32/0 · check-3os --quick ✓ · **동작 변화 없음**. 미확인 = clippy 1.100(push 직전 검사에서) · 실서버 시나리오 재실행 안 함.

### 11-2. S-2 구현 메모(12-06 · 9876d5da · 브랜치 `feat/tbledit-stage2-s2` · 앞 절보다 우선)

- **nsql-ddl** = `Table.options: Vec<TableOption{key,value}>` · `option()`/`set_option()` · `Change::TableOption{key,from,to}` · diff = 편집 모델에 있는 열쇠만 · 대소문자/공백만 다른 값은 변경 아님 · render `table_options`(계획 8-1단계 = 코멘트 뒤 · 테이블 이름 변경 앞) · `create_options` · `risk_checks` = Rewrites면 `TableRows`(target = 열쇠 id).
- **값 검증** = 엔진 · 문자셋 · 정렬 · 접근 방식 = 영숫자/`_`/`$` 낱말만 · fillfactor · AUTO_INCREMENT = 숫자만 · 압축 · 행 형식 = 목록 안 값만 → 아니면 Blocked(NotSupported) · 새 테이블 전용/읽기 전용 옵션을 기존 테이블에서 바꾸면 Blocked(NeedsRebuild).
- **nsql-catalog** = `table_options`(`TableEditData.options: Option<Vec<(열쇠 id, 값)>>`) · 순수 `sqlite_table_flags` · `mysql_auto_increment`.
- **앱** = `options_model(dialect, read)` · 뷰 `Section::Options`(id `options`) · 값 칸(1열)만 편집 · 행 추가/삭제 없음 · 덤프 줄 `row|n|표식|<속성>|<값>|<설명>` · 문구 영역 `nsql-i18n/src/area/tbe2.rs`(영역 6 · `Tbe2Msg` · S-1 "문구 영역"은 여기서 만듦).
- **§3-2 · §4와 달라진 점** ① Oracle 테이블스페이스 = `MOVE TABLESPACE x UPDATE INDEXES` 한 문장 ② Oracle 압축 = Cheap ③ PostgreSQL = fillfactor만 · 비우면 `RESET` ④ MySQL auto_increment 원천 = `SHOW CREATE TABLE` 글(MySQL 8.4 시험 컨테이너에서 ALTER 뒤에도 `information_schema` 옛 값 3 = 실측 · 61 §3) ⑤ 화면 = 켬/끔 · 고르기 옵션의 값 칸도 글 칸(true/false · 목록 값 직접 입력 · Space 토글만 · 체크 상자/목록 꼴은 남음) ⑥ 생성 DDL의 옵션 빈 곳 메우기 = 이번에 안 함 → S-5 선행.
- **검증(개발)** = 작업공간 1,703/0/9 · clippy 1.99.1 + 1.100.0 ✓ · check-3os --quick ✓ · V1 `tbledit-options`(SQLite) 12/0 · `tbledit-options-srv`(시험용 컨테이너 PG 17 · MySQL 8.4 · SQL Server 2022 · 임시 `nsqlt_opt` · 끝에 DROP · 행 2 유지 확인) 40/0 · 회귀 `tbledit` 32/0 · `tbledit-ixopts` 30/0 · `tbledit-ixrename` 29/0 · `tbledit-ixcomment` 41/0 · 컨테이너 셋 stop 확인.
- **미확인** = Oracle 옵션 실서버(허락 필요) · MariaDB · Windows/Linux · 크기 영향(`size.gui_bytes`) 미측정.

### 11-3. S-3 구현 메모(12-06 · b9c1c3fd · 브랜치 `feat/tbledit-stage2-s3` · 앞 절보다 우선)

- **모델** = §5의 별도 `Sequence` 대신 `nsql_ddl::Table`을 그릇으로(schema · name · comment · options) · `OptKey` 시퀀스 열쇠 9 = `SeqIncrement`(`increment`) · `SeqMin`(`min_value`) · `SeqMax`(`max_value`) · `SeqCache`(`cache`) · `SeqCycle`(`cycle`) · `SeqOrder`(`order`) · `SeqType`(`data_type`) · `SeqLast`(`last_value` · 읽기 전용) · `SeqRestart`(`restart` · 쓰기 전용 · 비우면 그대로).
- **능력표** = `DdlCaps.sequences: &[OptSpec]`(빈 표 = 없음) · `options_of(kind)` · `SeqCaps` · `MARIADB_SEQUENCES` 삭제(§11-1 메모 정정).
- **nsql-ddl** = `sequence_plan(d, orig, edit) -> Plan` · `create_sequence(d, t) -> Vec<Stmt>` · 절 꼴 = Oracle `NOCACHE/NOCYCLE/NOMINVALUE/NOORDER/RESTART START WITH n` · PostgreSQL · SQL Server `NO CYCLE/NO MAXVALUE/RESTART WITH n` · 캐시 0 = Oracle `NOCACHE` · PostgreSQL `CACHE 1` · SQL Server `NO CACHE` · 이름 변경 = Oracle `RENAME a TO b`(스키마 없이) · PostgreSQL `ALTER SEQUENCE … RENAME TO` · SQL Server `sp_rename` · 코멘트 = PostgreSQL만.
- **nsql-catalog** = `sequence_edit_load`(그릇 = `TableEditData.options` + `detail.comment`) · Oracle 마지막 값 = `all_sequences.last_number`(캐시를 쓰면 실제보다 앞선 값 = 위험 판정에 보수적).
- **앱** = `Req::TableEdit.seq` · `request_table_edit(…, seq)` · `ExplorerAction::NewSequence` · 메뉴 `seqnew`(Sequences 폴더 · "New Sequence…") · `edit_entry` = 테이블 · 시퀀스 · `tbledit_open_kind` · 탭 열쇠 `tbl:<host>/seq/<s>.<q>` · 제목 `Sequence: {0}` · 섹션 = Options(라벨 "Properties") · History · 기동 명령 `tbledit.open_seq:<s.q>` · `tbledit.new_seq:<s>` · 위험 검사 질의는 시퀀스에서 0(등급만).
- **검증(개발)** = 작업공간 1,708/0/9 · clippy 1.99.1 + 1.100.0 ✓ · check-3os --quick ✓ · V1 `tbledit-seq`(시험 컨테이너 PG 17 · SQL Server 2022 · 임시 `nsqlt_seq` · `nsqlt_seq2` · 끝에 DROP) 29/0 = 적용 뒤 다른 접속의 다음 값 100 · 새 시퀀스 첫 값 1000 · 회귀 `tbledit` 32/0 · `tbledit-options` 12/0 · `tbledit-options-srv` 40/0 · `tbledit-ixopts` 30/0 · 컨테이너 stop.
- **미확인** = Oracle 실서버(허락 필요 · `RESTART`는 18c↑) · MariaDB 시퀀스(안 넣음) · 우클릭 메뉴 · "새 시퀀스…" 항목의 화면 조작(기동 명령으로 같은 함수만 확인) · Windows/Linux · 크기.

### 11-4. S-4 구현 메모(12-06 · 297adbd2 · 브랜치 `feat/tbledit-stage2-s4` · 앞 절보다 우선)

- **nsql-ddl** `view_plan(d, orig, edit)`(그릇 = `Table` · 컬럼은 origin 이름으로 잇는다) — 컬럼 코멘트 = Oracle · PostgreSQL `COMMENT ON COLUMN`(PG 빈 값 = NULL) · SQL Server 확장 속성 `@level1type = N'VIEW'` / 뷰 코멘트 = Oracle `COMMENT ON TABLE` · PostgreSQL `COMMENT ON VIEW` · SQL Server 확장 속성 · MySQL · SQLite = Blocked / 이름 = Oracle `RENAME a TO b` · PostgreSQL `ALTER VIEW … RENAME TO` · MySQL `RENAME TABLE s.a TO s.b` · SQL Server `sp_rename` · 전부 `Risk::Warn` / SQLite 이름 변경 = Blocked(NeedsRebuild · S-6) / 컬럼 이름 · 타입 변경 · 새 컬럼 = Blocked(NotSupported).
- **능력표** = `OptKey::ViewCheckOption`(`check_option` · ReadOnly) · `options_of(View)` = 그 한 줄.
- **nsql-catalog** `view_edit_load` = `table_edit_load` + check option(Oracle `all_constraints` type `V` → YES/NONE · PostgreSQL · MySQL `information_schema.views.check_option` · SQL Server `sys.views.with_check_option`) — `options`를 그 한 줄로 갈아 끼움.
- **앱** = `Req::TableEdit.seq: bool` → `kind: nsql_ddl::EditKind`(§11-3 정정) · `edit_entry` = 종류 사상이 있는 셋 전부 · 탭 열쇠 `tbl:<host>/view/<s>.<v>` · 제목 `View: {0}` · 섹션 Columns(코멘트 칸만 · 그 방언이 뷰 컬럼 코멘트를 받을 때) · Options · History · 버튼 [Open Definition] → `TbAction::OpenSource` → `explorer.open_source_for/_of`(ObjectKind::View) · 기동 명령 `tbledit.open_view:<s.v>` · 새 뷰 만들기는 없음(소스 탭 몫 · D-586 a).
- ★ **결함 수정(기존 · 테이블 포함)** = 적용 뒤 다시 읽기가 `orig().name`(옛 이름)으로 가서 이름 변경 계획 뒤 "not found" → 탭이 미적용(dirty)으로 남던 것 → 계획이 끝까지 성공했고 이름이 달라졌으면 `rename_orig(새 이름)` 뒤 읽기 · `TbTab.renamed_from`에 옛 이름 → 새 이름으로 실패하면 옛 이름으로 한 번 더(고친 스크립트가 이름 변경을 뺀 경우). 관찰 = 탭 열쇠는 옛 이름 그대로(같은 객체를 새 이름으로 다시 열면 탭이 하나 더 생길 수 있다).
- **검증(개발)** = 작업공간 1,711/0/9 · clippy 1.99.1 + 1.100.0 ✓ · check-3os --quick ✓ · V1 `tbledit-view`(시험 컨테이너 PG 17 · MySQL 8.4 · SQL Server 2022 · 임시 `nsqlt_vt` · `nsqlt_v` → `nsqlt_v2` · 끝에 DROP) 35/0 · `tbledit-options` 14/0(⑤ 테이블 이름 변경 뒤 새 이름으로 다시 읽힘 추가) · 회귀 `tbledit` 32/0 · `tbledit-seq` 29/0 · `tbledit-options-srv` 40/0 · `tbledit-ixopts` 30/0 · `tbledit-ixrename` 29/0 · 컨테이너 stop.
- **미확인** = Oracle 실서버 · [정의 열기] 버튼 화면 조작 · Windows/Linux · 크기.

### 11-5. S-5 선행 구현 메모(12-06 · ccec2ee6 `fix(catalog)` · 브랜치 `feat/tbledit-stage2-s5a` · 앞 절보다 우선)

- **gen.rs** = `close_table_body(…, tail, out)`(닫는 괄호 뒤 절) · PostgreSQL `pg_table_storage` → `PgStorage{head, tail, partition_of, children}` · 순수 `pg_storage_tail(part_key, reloptions, tablespace)` = ` PARTITION BY … WITH (…) TABLESPACE …` · `UNLOGGED` · 파티션 테이블 = 뒤에 파티션마다 `CREATE TABLE <자식> PARTITION OF <부모> <경계>;` · 파티션 하나의 DDL = `PARTITION OF` 한 문장(컬럼 줄 없음) · SQL Server `mssql_table_tail` → 순수 `mssql_tail(space, type, is_default, part_col, compression)` = ` ON [스킴]([열])` / 기본이 아닌 ` ON [그룹]` / ` WITH (DATA_COMPRESSION = ROW|PAGE)`(첫 파티션 값) · 시퀀스 DDL에 `CACHE n` / `NO CACHE` · 사전 질의 실패 = 종전 출력 그대로.
- **검증(개발)** = 통합 시험(시험 컨테이너 PG 17 · MySQL 8.4 · MariaDB 11.4 · SQL Server 2022) 59/0/1 — 새 둘 = `pg_generated_ddl_keeps_storage_and_partitions`(지우고 생성 DDL 전체로 되살린 뒤 행이 맞는 파티션에) · `mssql_generated_ddl_keeps_compression_and_sequence_cache`(되살린 뒤 PAGE · 시퀀스 NO CACHE) · 단위 `storage_tails` · 작업공간 1,714/0/9 · clippy 1.99.1 + 1.100.0 ✓ · 컨테이너 넷 stop.
- **미확인 · 한계** = SQL Server 파티션 스킴 · 파일 그룹 절 = 순수 함수 시험만(스킴이 있는 실제 테이블 없음) · ~~파티션별로 다른 압축 = 첫 파티션 값만~~(✅ 12-08 5e174fb6) · PG 파티션 하나만 뽑은 DDL은 그 파티션에만 있는 인덱스 · 제약을 싣지 않음 · ~~PG 접근 방식(`USING`) 미포함~~(✅ 12-08 5e174fb6) · ~~MariaDB 시퀀스 목록 = 여전히 안 함~~(✅ 12-08 cce3e0b4 · §11-8).

### 11-6. S-5 파티션 구현 메모(12-06 · 6e135fde · 브랜치 `feat/tbledit-stage2-s5` · 앞 절보다 우선)

- **모델** = `Table.partitions: Vec<Partition{name,bound,origin}>` + 방식 · 키 = `OptKey::PartitionBy`(`partition_by` · 글 그대로) · 능력표 = Oracle · PostgreSQL · MySQL = CreateOnly · SQL Server = ReadOnly.
- **변경** = `Change::AddPartition(Partition)` · `DropPartition{name}` · `RenamePartition{from,to}` · 계획 8-0단계(저장 옵션 앞) · 순서 = 이름 → 추가 → 삭제 · 삭제 = `Risk::Danger`.
- **문장** = Oracle `ADD PARTITION p <경계>` · `DROP PARTITION p UPDATE INDEXES` · `RENAME PARTITION a TO b` / PostgreSQL `CREATE TABLE s.p PARTITION OF t <경계>` · `DROP TABLE s.p` · `ALTER TABLE s.p RENAME TO q` / MySQL `ADD PARTITION (PARTITION p <경계>)` · `DROP PARTITION p` · 이름 변경 = Blocked / SQL Server · SQLite = 전부 Blocked(NotSupported). 새 테이블 = Oracle · MySQL 문장 맨 끝 ` PARTITION BY <방식> (\n PARTITION …)` · PostgreSQL `) PARTITION BY <방식>` + 파티션마다 CREATE.
- **위험 검사** = `CheckKind::PartitionRows`(Oracle · MySQL `SELECT COUNT(*) FROM t PARTITION (p)` · PostgreSQL `FROM s.p`) → 미리보기 머리 "-- partition p: N row(s) - DROP PARTITION deletes them (the backup holds the definition only, not the rows)" · ★ **fix** `CheckKind::RewriteRows` — S-2의 다시 쓰는 옵션이 `TableRows`를 써서 "adding NOT NULL without a default will fail" 문구가 나오던 것 → "-- <옵션>: the table has N row(s) - this change rewrites all of them and may lock the table".
- **nsql-catalog** = `TableEditData.partitions: Option<(by, Vec<(이름, 경계)>)>` · `table_partitions` · 순수 `partition_bound(dialect, method, value)`(범위 = `VALUES LESS THAN (v)` · 목록 = Oracle `VALUES (v)` · MySQL `VALUES IN (v)`) · `options`에 `partition_by` 줄을 덧붙임 · SQL Server by 글 = `RANGE LEFT|RIGHT (열) · scheme <s> · function <f>` · 파티션 이름 = 번호 · 경계 = `<= v` / `< v`.
- **화면** = `Section::Partitions`(id `partitions`) · `sections()`가 동적으로 거름(그 방언에 파티션이 있고 · 새 테이블이거나 `partition_by`가 비어 있지 않을 때) · 서버의 줄 = 이름만 편집(이름 변경 능력이 있을 때) · 새 줄 = 이름 · 경계 · 추가는 늘 맨 끝 · 덤프 `row|n|표식|<이름>|<경계>`.
- **검증(개발)** = 작업공간 1,719/0/9 · clippy 1.99.1 + 1.100.0 ✓ · check-3os --quick ✓ · 통합 시험 59/0/1 · V1 `tbledit-part`(시험 컨테이너 PG 17 · MySQL 8.4 · 임시 `nsqlt_pt` · 끝에 DROP) 24/0 = 적용 뒤 다른 접속에서 지운 파티션의 2행만 사라짐(3 → 1) · 새 파티션이 2025년 행을 받음 · 회귀 tbledit 32 · options 14 · options-srv 40 · seq 29 · view 35 · ixopts 30 · ixrename 29 · ixcomment 41 전부 0 실패 · 컨테이너 넷 stop.
- **미확인** = Oracle 실서버 · SQL Server 파티션 읽기(실제 파티션 테이블 없음 · 단위 시험만) · PostgreSQL 다른 스키마의 자식 파티션(부모 스키마로 가정) · 미리보기 창의 행 수 안내 글 자체는 시나리오가 판정하지 않음 · Windows/Linux · 크기.

### 11-7. S-6 SQLite 재생성 구현 메모(12-06 · fef4c29a · 67cdfda9 · acaa9776 · 브랜치 `feat/tbledit-stage2-s6` · 앞 절보다 우선)

- **실행기(nsql-run · fef4c29a)** = `Runner::sqlite_rebuild(&RebuildScript) -> RebuildReport` · 문지기 `rebuild_allowed(SQLite인가 · 접속 · 읽기 전용 · 열린 트랜잭션)` → 거절 = `RebuildDenied`(아무것도 보내지 않음) · ① `PRAGMA foreign_keys`가 켜져 있으면 트랜잭션 **밖에서** 끄고 다시 읽어 확인(못 끄면 아무것도 안 바꾸고 실패) · ② `BEGIN IMMEDIATE` ~ 한 트랜잭션 = 임시 테이블 `"<이름>__nsql_new"` 만들기 · 행 옮기기 · 기대는 뷰 DROP · 원본 DROP · RENAME · 인덱스 · 트리거 · 뷰 다시 만들기 · **세 겹 검증** = 옮긴 뒤 행 수 = 원본 행 수 · `PRAGMA foreign_key_check` 0행 · 다시 만든 뷰마다 `SELECT 1 FROM <뷰> LIMIT 0` → 하나라도 어긋나면 `ROLLBACK`(원본 그대로) · 되돌리기도 실패 = `rollback_needed`("⚠ … run ROLLBACK on this connection now") · 끝에 외래 키 강제를 원래대로(성공 · 실패 어느 쪽이든 · 못 켜면 "⚠ … PRAGMA foreign_keys = ON").
- **계획기(nsql-ddl `rebuild.rs` · 67cdfda9)** = `RebuildSource{create_sql, indexes, triggers, views}`(전부 `sqlite_master` 글) → `plan(orig, edit, src) -> RebuildPlan{table, temp, drop_views, create, copy, drop, rename, recreate, view_checks}` · 공통 컬럼만 옮김(origin 이름으로 잇는다 · 컬럼 이름 변경 반영) · 기대는 뷰 = `mentions(뷰 글, 테이블)`(토큰 · 문자열 · 주석 제외) · ★ **충실도 관문 `fidelity`** = 원본 정의 글을 훑어 모델이 담지 못하는 낱말(`CHECK` · `COLLATE` · `AUTOINCREMENT` · `GENERATED` …)이 있거나 원본과 모델의 개수(외래 키 · ON DELETE 등)가 맞지 않으면 거절 — 다시 만든 테이블에서 조용히 사라지는 것이 없게(100 §5 · 61 §1-7).
- **판정** = 순수 `decide(enabled, needs_rebuild, src, orig, edit) -> Option<Result<RebuildPlan, RebuildRefusal>>`(MC/DC 시험) · `None` = 종전 계획 · `Some(Err)` = 막힘 유지 + 사유 · 거절 사유 `NoSource` · `Feature(낱말)` · `Mismatch(무엇)` · `NoColumns` · `Renamed`(테이블 이름 변경과 동시 = 재생성은 원래 이름으로 되돌리므로 거절 · 이름 변경은 따로).
- **배선(acaa9776)** = 설정 `tbledit.sqlite_rebuild`(Bool · 기본 off · 범주 탐색기 · D-586 h 권장안 · 94 §6-49) · 카탈로그 `TableEditData.rebuild_src`(SQLite main만 · `sqlite_master` 한 질의 · 편집기를 열 때만) · SQLite `key_extras` = `PRAGMA foreign_key_list`로 외래 키 삭제 · 갱신 규칙 읽기(종전 None → 관문이 "ON DELETE 개수 불일치"로 거절하던 것) · 편집기 = 계획기 통과면 문장 목록을 재생성 문장으로 갈아 끼우고 막힘을 걷고 안내 줄("This change re-creates the table …") · 거절 = 막힘 유지 + 사유 · 위험 등급 = 원본 컬럼 삭제면 Danger · 그 밖 Warn · 덤프 `rebuild|on` · `rebuild|refused|<사유>` · 실행 = 워커 `Cmd::Rebuild` → `Runner::sqlite_rebuild` → `ConnOutcome::Rebuilt` · `gate_pass` + `Sess::submit` · 미리보기에서 글을 고쳤으면 재생성 거절("runs exactly as generated" · 아무것도 안 보냄) · 객체 백업 = 종전 길 · DB 파일 사본 없음(D-586 g) · 마무리 = `tbledit_finish`(문장 열과 공용) · 문구 = 영역 `tbe2`.
- **D-321과의 관계** = 이 경로만 "문장 하나씩 · 오류에서 멈춤" 대신 **전부 아니면 전무**(§8-3) — 다른 방언 · 재생성 아닌 SQLite 변경은 종전 그대로.
- **검증(개발)** = 작업공간 1,736/0/9 · clippy 1.99.1 + 1.100.0 ✓ · 통합 59/0/1 · check-3os --quick ✓ · V1 tbledit 13종 전부 0 실패 · 새 `tbledit-sqlite-rebuild` 28/0 = 끔 = 막힘 / 켬 성공 = 타입 변경 · 3행 유지 · 자식 2행(ON DELETE CASCADE) · 인덱스 · 뷰 유지 · 임시 테이블 0 / CHECK 테이블 = 거절 / 뷰가 쓰는 컬럼 이름 변경 = 뷰 검사 실패 → 전부 되돌림 · 원본 그대로.
- **SQLite 뷰 이름 변경(12-06 · 54454051 · 브랜치 `feat/tbledit-sqlite-view-rename` · 남음 ① 해소)** = 지우고 새 이름으로 다시 만들기 · 계획 = `nsql_ddl::rebuild::view_rename` · 판정 `decide_view`(원본 `CREATE VIEW` 글의 **이름 자리만** 바꾸고 본문은 그대로) · 거절 = 다른 뷰 · 트리거가 기대는 뷰 · TEMP 뷰 · 머리에 주석이 낀 꼴 · 실행 = `RebuildScript.table`이 빈 글이면 뷰만 바꾸는 묶음(한 트랜잭션 · 새 뷰가 열려야 커밋 · 외래 키 설정은 건드리지 않음) · 카탈로그 `view_edit_load` = SQLite main이면 그 뷰의 글 · 다른 뷰 · 트리거 전부를 원천으로(`sqlite_master` 한 질의 · 뷰 편집기를 열 때만) · 같은 설정 `tbledit.sqlite_rebuild`(라벨 · 설명에 뷰를 덧붙임) · 검증(개발) = 작업공간 1,738/0/9 · clippy 두 판 ✓ · 통합 59/0/1 · check-3os --quick ✓ · V1 tbledit 13종 0 실패(`tbledit-sqlite-rebuild` 37/0 = 이름 변경 뒤 새 이름으로 다시 읽힘 · 기대는 뷰는 거절).
- ★ **fix 00e903e8(12-06 · 브랜치 `fix/sqlite-rebuild-unnamed-keys` · acaa9776에서 들어간 결함 · 미push 구간 안에서 고침)** = 재생성한 테이블의 `CREATE` 글에 카탈로그가 지어 붙인 제약 이름(`CONSTRAINT "PRIMARY KEY"` · `CONSTRAINT FK_0`)이 박혀 원본에 없던 이름이 생기고, 같은 테이블의 **두 번째 재생성이 충실도 관문 "named constraint"로 거절**되던 것 → 계획기가 원본에서 온 제약(origin 있음)은 **이름 없이** 만든다 · 사용자가 새로 적은 이름은 유지 · 발견 = 개발이 남김 ④ 확인 중 · 검증(개발) = fmt · clippy 두 판 · 바뀐 네 크레이트 983/0 · V1 `tbledit-sqlite-rebuild` 40/0(적용 뒤 같은 탭에서 다시 재생성 계획 · DB 글에 CONSTRAINT 없음) · check-3os --quick ✓ · 다른 V1은 다시 돌리지 않음(순수 함수 한 곳 변경).
- **남김 ④ 확인(12-06 · 개발 · 격리 홈 헤드리스 · 일회성 = 시나리오에 넣지 않음)** = 부모 PK 암시 참조(`REFERENCES p` 컬럼 없음) 테이블 재생성 → 규칙 ON DELETE CASCADE 유지 · 행 유지.
- **남음 · 미확인** = ① ~~SQLite 뷰 이름 변경~~ ✅ 54454051 ② ~~재생성 + 테이블 이름 변경 동시~~ ✅ 12-08 66599f43(§11-8) ③ 화면(안내 줄 · 미리보기 글) 눈 확인 없음 · Windows/Linux ④ ~~부모 PK 암시 참조(`REFERENCES p` 컬럼 없음) 테이블의 재생성 시험 없음~~ = 확인됨(12-06 · 위) · 큰 테이블 소요 · 크기 [미측정].

### 11-8. 남은 조각 다섯 구현 메모(12-08 · 5e174fb6 · 66599f43 · cce3e0b4 · 46efa533 · 앞 절보다 우선 · [journal 12-08 §3](journal/2026-12-08.md))

- **생성 DDL — PG `USING`(5e174fb6)** = 테이블 접근 방법 · `pg_table_storage`에 `pg_am` 조인 · 기본 `heap`은 생략 · 절 순서 = `PARTITION BY` 뒤 · `WITH` 앞 · 통합 `pg_generated_ddl_keeps_access_method`(`CREATE ACCESS METHOD … HANDLER heap_tableam_handler`로 만든 방법 · PG 17 컨테이너).
- **생성 DDL — SQL Server 파티션별 압축(5e174fb6)** = `DATA_COMPRESSION = X ON PARTITIONS (…)` · 이어진 번호는 `TO`로 묶음 · 전부 같으면 종전 출력(한 줄) · 파티션 테이블일 때만 질의 1 추가 · 통합 `mssql_generated_ddl_keeps_per_partition_compression`(SQL Server 2022 컨테이너 · 스킴 있는 실제 테이블 = §11-5 한계 해소).
- **SQLite 재생성 + 테이블 이름 변경 동시(66599f43)** = 원래 이름으로 재생성(§11-7 그대로)한 뒤 **같은 트랜잭션 끝에서 `ALTER TABLE … RENAME TO` 1회** — 트리거 · 뷰 · 다른 테이블 FK 글을 계획기가 고쳐 쓰지 않고 SQLite에 맡긴다(실행기 시험 `rebuild_then_rename_follows_dependents` = 자식 FK 글 · 뷰 글 · 인덱스가 새 이름을 따라감 · CASCADE 동작 · 이미 있는 이름이면 통째로 되돌림 = §8-2의 "RENAME 스키마 재검사 미확인" 해소) · `RebuildPlan` / `RebuildScript`에 `final_rename` · `final_table` · 세 겹 검증의 마지막 행 수는 새 이름으로 · `RebuildRefusal::Renamed` = "이름이 빔"일 때만 · V1 `tbledit-sqlite-rebuild` ⑥ 판정 13.
- **MariaDB 시퀀스(cce3e0b4)** = 범위 = **탐색기 폴더 · 목록 · 생성 DDL**(구조 편집기 편집은 없음 = 개발 판단 · 보수적 범위 · 능력표 `sequences`는 그대로 빈 표) · 판별 `is_mariadb` · `kinds_for_server(dialect, version)`(MariaDB만 Sequence 종류 · 탐색기 8곳 · intel은 그대로) · 목록 = `information_schema.tables` `TABLE_TYPE='SEQUENCE'`(테이블 목록에는 섞이지 않음 = 실서버 확인) · DDL = `SHOW CREATE SEQUENCE` + 머리 스키마 한정(`mariadb_qualify_sequence` · 100 §5 보수적 생성) · SELECT 조각 = `NEXTVAL(seq)` · 통합 `mariadb_sequences_are_listed_and_regenerated`(MariaDB 11.4.14 · MySQL 8.4 = 빈 목록).
- **뷰 이름 변경 — 기대는 객체 수(46efa533 · §6)** = `CheckKind::Dependents` + `view_rename_checks`(기존 위험 검사 통로 = 적용 전 집계 질의 · `tbledit.risk_check` · 운영은 늘 · 새 설정 키 없음) · 미리보기 머리 줄 `-- view X: N object(s) depend on it - they can break after the rename …` · 방언 = SQL Server `sys.sql_expression_dependencies` · MySQL · MariaDB = 다른 뷰 정의 글 `INSTR`(루틴은 못 셈) · Oracle `ALL_DEPENDENCIES`(~~미실행~~ → ✅ 12-09 f3e297ac 통합 시험 = Oracle OCI · Thin · SQL Server · MySQL · MariaDB에서 0 / 1 · 뷰가 뷰에 기대는 경우만) · PG = 세지 않음(OID 결합이라 이름 변경으로 깨지지 않음 = 개발 지식 · 실서버 미확인) · SQLite = 종전대로 거절(§11-7) · 컨테이너 3종에서 1 / 0 확인.
- **검증** = verify v2 `target/verify/20261208-220448` 실패 0(단위 777/0/6 · V1 `tbledit-sqlite-rebuild` · `tbledit` · `tbledit-ixcoll` · `tbledit-view`) · clippy 1.100.0 ✓.
- **남음 · 미확인** = MariaDB 시퀀스 폴더 화면 · 재생성 + 이름 변경 미리보기 눈 확인 · Oracle 의존 수 질의 실서버 · MariaDB 시퀀스 편집(범위 밖 · 요청 시) · Windows/Linux.

## 12. 사용자 확인이 필요한 결정(✅ 12-06 D-586 · a~g · i = 사용자 확정(전부 권장안) · h · j = 권장안으로 둠 · 사용자 확인 대기)

| # | 결정 | 개발 권장 |
|---|---|---|
| a | 뷰 정의 SQL을 구조 편집기 안에서도 고치게 할지 | 아니오 — 소스 열기 탭으로 잇는다(편집 길 하나) **✅ 확정 12-06 D-586** |
| b | 시퀀스 · 옵션 화면 = 기존 그리드의 "속성 · 값" 행으로 할지, 전용 폼 위젯을 새로 만들지 | 기존 그리드 **✅ 확정 12-06 D-586** |
| c | 파티션 연산 범위 = 추가 · 삭제 · 새 테이블까지(분할 · 병합 · 교환 제외) | 그 범위 **✅ 확정 12-06 D-586** |
| d | SQL Server 파티션 = 읽기만 | 읽기만 **✅ 확정 12-06 D-586** |
| e | 다시 쓰는 옵션(테이블스페이스 이동 · 엔진 변경 · 압축 재구성)을 편집 가능하게 둘지 | 가능 + 경고 · 행 수 표시 · 재확인(운영은 2단) **✅ 확정 12-06 D-586** |
| f | MySQL `CONVERT TO CHARACTER SET`(기존 컬럼 데이터 변환) | 넣지 않음 **✅ 확정 12-06 D-586** |
| g | SQLite 재생성 전에 DB 파일 사본을 뜰지(`VACUUM INTO`) | 뜨지 않음(트랜잭션 되돌리기로 충분 · 큰 파일 비용) — 원하면 설정으로 **✅ 확정 12-06 D-586** |
| h | `tbledit.sqlite_rebuild` 기본값 | 꺼짐(D-320 원안) **⏳ 권장안으로 둠 · 사용자 확인 대기(D-586)** |
| i | 진행 순서 | §11 그대로(위험이 낮은 것부터 · SQLite 재생성이 마지막) **✅ 확정 12-06 D-586** |
| j | 범위 밖 명시(시노님 · 인덱스 단독 · 트리거 링크 · GRANT · 별도 프로세스) | 범위 밖 **⏳ 권장안으로 둠 · 사용자 확인 대기(D-586)** |

## 13. 알려진 한계 · 미확인

- 이 문서의 방언별 문장과 카탈로그 뷰 이름은 설계 시점의 기대값이다 — **구현 조각에서 실서버로 하나씩 확인한다**(12-06 Oracle 내림차순 인덱스 사례처럼 서버가 거절하는 조합이 나올 수 있다).
- Oracle 18c 미만의 시퀀스 다시 잡기 · MariaDB `information_schema.sequences`의 판별 조건 · PostgreSQL 판별 reloptions 목록은 미확인.
- 통계 행 수(파티션 목록의 행 수 칸)는 서버 통계 값이라 실제와 다를 수 있다 — 삭제 재확인은 실제 `COUNT(*)`만 쓴다.
- MySQL 뷰 의존이 `dependencies`에서 실제로 나오는지는 미확인(§6 이름 변경 경고의 의존 객체 수).
- 크기 · 메모리 · 탭 열기 시간 영향은 전부 [미측정].
