# 28 · 오브젝트 탐색기(Object Explorer) — 지연 1단계 로드 · 노드별 병렬 스레드 · 오류 비확산 · 수동 갱신 기본

> **요청**(사용자 09-14 · DBeaver 캡처): *"DBMS의 Object 탐색 기능. 자동 갱신은 사용자가 직접 설정했을 때만(기본 없음). 조회 시점 = 해당 항목이 확장된 시점에 **단일 레벨(그 수준)만** 메타 정보 조회. 각 구성별 별도 Thread(Tables 확장 진행 중에 Procedures를 확장하면 병렬) · 각 동작의 오류가 escalation 되지 않게."*
> **선행**: [01 아키텍처](01-architecture.md)(4계층 · 어댑터는 `Session` 포트만) · [22](22-driver-extensions.md)(드라이버 확장 — 카탈로그도 같은 경계) · [26 성능](26-performance-architecture.md)(단계 계측 · 경량) · [nexa-ui 21 그리드 계열](../../nexa-ui/docs/21-grid-family.md)(FileGrid와 같은 계층 그리드) · TODO T-20(`Catalog` 포트).
> **상태**: ✅ **구현**(T-56 ✅ 10-29 마감 · D-393 = 현행을 설계로 승격 · 1차 09-15 → 필터 §7 · 서버 전체 검색 §7-5 · 설명 검색 §7-6 · 상세 패널 §8([86](86-object-details-panel.md)) · 드라이버 카탈로그 훅 §8-1 · 삭제 §9 · 헤더 툴팁 §10 · DnD·이름 복사 §11 = 10-15까지) · 남음 = T-209(검색창 2차 · 대기) · T-347(설명 검색 후속) · nexa-grid `CatalogSource` = 철회(D-393) · 11-01 정합
> (이력) 🚧 **1차 구현 09-15**(`nsql-catalog` + `explorer.rs` + `nsql cat` — 메타 세션 스레드 1개 순차 · 지연 1단계 · 노드별 ⚠ · 소스/SELECT 새 탭). 잔여 = 스레드 풀·취소·툴팁·자동 갱신·nexa-grid. 작업 **T-56**. 결정 **D-46·D-47**(1차 = separate 고정).

---

## 0. 원칙 다섯 줄

1. **확장한 노드의 자식만, 그때만 읽는다.** 트리는 처음에 접속 → 스키마 목록만 안다. 손자는 절대 미리 읽지 않는다(캐시는 "읽은 것"의 기록일 뿐).
2. **요청 하나 = 스레드 하나(상한 있음).** Tables를 펼치는 중에 Procedures를 펼치면 둘이 동시에 간다. 같은 노드의 중복 요청은 합친다.
3. **오류는 그 노드에 머문다.** 실패한 노드는 ⚠ + 사유 + [다시 시도]. 다른 노드·편집기 세션·앱 상태에 영향 0. 로그 창에 한 줄.
4. **메타 조회는 사용자 트랜잭션과 다른 세션으로.** 편집기가 쓰는 세션에 끼어들지 않는다(잠금·트랜잭션·세션 변수 오염 방지).
5. **갱신은 사용자가 시킬 때.** F5/우클릭 "새로 고침"이 기본. 자동 갱신은 설정을 켠 사용자에게만, 펼쳐진 노드만, 유휴 때만.

---

## 1. 화면(DBeaver 캡처 대응 · 기본 UI)

```
┌ Connections ─────────────────── [🔍 filter] [⟳] ┐
│ ▸ 🔴 APPDB@PRD          172.16.0.214:1521      │  ← 프로필(접속 안 됨 = 흐리게 · ● 상태)
│ ▾ 🔴 APPDB_SB@DEV       172.16.1.58:1521       │
│   ▾ 📁 Schemas                                  │  ← 접속 시 1단계(스키마 목록)만
│     ▸ ADMIN                                     │
│     ▾ APPDB_SB                                  │  ← 펼침 = 그 스키마의 "구성" 폴더만
│       ▾ 📁 Tables            (loading… ◌)       │  ← 펼침 = 테이블 목록 1단계 · 스피너
│         ▸ ANTI_KR_ITEM                          │
│         ▸ ANTI_KR_ITEM_NEW                      │
│       ▸ 📁 Views                                │  ← Tables 로딩 중에도 즉시 펼침 가능(별도 스레드)
│       ▸ 📁 Procedures     ⚠ ORA-00942 [retry]   │  ← 실패는 그 노드에만
│       ▸ 📁 Functions · Packages · Sequences · Triggers · Indexes · Synonyms · Types │
└──────────────────────────────────────────────────┘
```

- ★ **10-29 현행 승격(사용자 · T-56 마감 · D-393)** = 컨트롤 = `explorer.rs` **전용 트리**(nexa-grid `CatalogSource` 이식 **철회**) · 아래 원안은 기록으로 남김.
- (원안) 컨트롤 = **nexa-grid 계층 그리드**(nexa-ui 21 · FileGrid와 같은 `RowSource` + depth 글리프) · `CatalogSource` 하나 추가. 컬럼 = 이름 · (선택) 종류/행 수/수정 시각(펼친 뒤 채움).
- 위치 = 접속 패널 아래(왼쪽 사이드바 · 접기 가능) · 폭 조절. 더블클릭 = 테이블이면 편집기에 `SELECT * FROM …` 템플릿 · 프로시저면 `DESC`/소스(후속).
- 탐색기 노드도 [nexa-ui 21 §3-3](../../nexa-ui/docs/21-grid-family.md)와 같은 **툴팁 카드**(종류 · 스키마 · 소유자 · 행 수 · 마지막 조회 시각 · 설정 `tabs.tooltip`과 같은 토글 `explorer.tooltip`). · **10-08 객체 노드 툴팁 = 한 줄**(`종류 · 스키마.이름 · 상태 · 수정일` · 이름만 있던 첫 줄 제거 · 5a89b7e · 스키마/폴더/DB 노드는 그대로)
- **멤버 찾기 폴더**(10-08 T-315 · 96 §10): "객체 탐색기에서 보기"가 제약 이름이면 테이블 › Constraints / Keys / Foreign Keys / Indexes 중 그 이름이 든 폴더의 멤버까지 선택(방언마다 폴더 이름이 다름 · 컬럼 = Columns · 패키지 멤버 = Procedures/Functions).

---

### 1-1. 키보드(DBeaver 내비게이터 · SWT/Windows 트리 관례 · 단축키 제외 · 사용자 09-19)

| 키 | 동작 |
|---|---|
| ↑ / ↓ | 위/아래 행 |
| → | 접힌 노드 = 펼침 · 펼쳐진 노드 = **첫 자식으로** |
| ← | 펼쳐진 노드 = 접기 · 잎/접힌 노드 = **상위로**(루트는 그대로) |
| Backspace | 상위로 |
| Home / End | 첫 / 마지막 행 |
| PageUp / PageDown | 보이는 행 수만큼 |
| Enter | 기본 동작(테이블 = SELECT 템플릿 탭 · 소스 있는 객체 = 소스 · 컬럼 = 이름 복사 · 그 밖 = 펼침/접힘) |
| `+` / `-` | 펼침 / 접힘 |
| `*` | 선택 노드 아래 **읽어 둔** 하위 전부 펼침(안 읽은 폴더는 요청만 · 다음 `*`로 이어서) |
| 글자 | **타입어헤드**(nexa-beep 이식 · nexa-ctl 부품 · 설정 `explorer.typeahead*`): 접두 누적(타임아웃 2000ms · 설정) · 한글은 앱이 직접 조합(IME 탈피 · Windows는 한/영 키로 모드 전환 · 상태줄 고지) · 공백·특수문자 포함 여부 설정 · **↑/↓ = 접두 매치 안에서 순환**(순환 중 타임아웃 유지) · Backspace = 접두 축소(자모 단위) · Esc = 초기화 · HUD(3×3 위치 설정) · 대소문자 무시 |
| Backspace · `+` `-` `*` | 접두가 **비어 있을 때만** 위 표의 트리 명령 · 접두 입력 중엔 글자/축소로 |
| Esc | 열린 메뉴 닫기 |

nexa-ctl `TreeControl`(파일 대화상자·설정 창 트리)도 ←/→는 같은 규칙.

- **F5** = 선택 노드 하위를 조용히 다시 읽기(읽어 둔 것만 · 펼침·선택·스크롤 보존) · **Shift+F5** = 캐시를 버리고 새로 · 자동 갱신 규칙은 [57](57-explorer-refresh-after-ddl.md)(실행한 DDL · 커밋 시점 · 객체 없음 신호 · 유휴 워터마크).

### 1-2. 우클릭 ▸ 새로 고침 — 계층형(사용자 09-19 · journal 83차)

모든 노드의 우클릭 메뉴 끝에 **Refresh**(구분선 아래 · F5와 같은 함수 `refresh_selected`). 범위는 **누른 자리가 정한다**:

| 누른 곳 | 다시 읽는 것 |
|---|---|
| 서버(루트) | 스키마 목록 + **읽어 둔** 폴더·객체 전부 |
| 스키마 | 그 아래 읽어 둔 폴더·객체 전부 |
| 종류 폴더(Tables 등) | 그 목록 + 그 아래 읽어 둔 객체(컬럼 등) 전부 |
| 객체(테이블 등) | **그 객체만**(컬럼) — 형제는 건드리지 않는다 · ★ 테이블·뷰는 메타(컬럼·상세·코멘트)도 그 객체만 비우고 **즉시** 다시 읽는다(10-21 · [79 §3](79-metadata-ownership-and-refresh.md)) |
| 컬럼·잎 | 속한 객체만 |
| 아직 안 읽은 폴더 | 새로 읽기(Loading) |

읽지 않은 가지는 펼치지 않는다(비확산 원칙 §3) · 조용한 디프 갱신([57](57-explorer-refresh-after-ddl.md))이라 펼침·선택·스크롤이 유지된다 · Shift+F5 = 캐시를 버리고 새로.


## 2. 모델 — 4계층 경계

| 층 | 무엇 | 위치 |
|---|---|---|
| **Core 포트** | `trait Catalog { fn kinds(&self) -> &[NodeKind]; fn children(&mut self, parent: &NodePath) -> Result<Vec<CatalogNode>, DbError>; }` · `NodeKind { Database, Schema, Folder(ObjectType), Table, View, MaterializedView, Procedure, Function, Package, Sequence, Trigger, Index, Synonym, Type, Column, Parameter }` · `CatalogNode { kind, name, path, has_children: Option<bool>, meta: Vec<(String, String)> }` | `nsql-core`(의존 0 · 타입만) |
| **어댑터** | 방언별 구현 — 메타 조회 SQL을 어댑터가 안다(앱은 모른다): Oracle `ALL_USERS/ALL_OBJECTS/ALL_TAB_COLUMNS/ALL_ARGUMENTS` · MSSQL `sys.databases/schemas/objects/columns/parameters` · SQLite `sqlite_master`/`pragma_table_info` · PG `information_schema`/`pg_catalog` · ODBC `SQLTables/SQLColumns` · 드라이버 확장은 RPC 메서드 `catalog.children`([22](22-driver-extensions.md)) | `nsql-driver-*` |
| **Run** | `Explorer` 서비스 — 메타 전용 세션(프로필당 1개 · 지연 생성) · **요청 큐 + 스레드 풀(상한 N=4/프로필)** · 노드별 상태 머신 · 캐시(경로 → 자식 + 읽은 시각) · 취소 토큰 | `nsql-run::explorer` |
| **호스트** | 트리 그리드 · 스피너/⚠ · 이벤트 수신 · CLI `nsql cat` | GUI · CLI |

**CLI 동등**([27](27-cli-conventions.md) 규약): `nsql cat schemas` · `nsql cat tables [schema]` · `nsql cat columns <table>` · `nsql cat procs [schema]` — 같은 `Catalog` 포트 · 셸 `DESC`(T-52)도 이것을 쓴다.

---

## 3. 로딩 — 단일 레벨 · 병렬 · 비확산

> ★ **10-29 현행 승격(사용자 · T-56 마감 · D-393)** = 스레드 = **전경 `nsql-explorer` + 배경 `nsql-explorer-bg` 메타 스레드 2개 · 각자 순차 큐**(아래 도식·표의 "풀 ≤ 4 · 요청별 스레드"는 원안 · [26 §8](26-performance-architecture.md) 대상당 동시성 상한에 맞춰 2로 확정) · 취소 = 접히면 **늦게 온 결과를 버림**(취소 토큰·어댑터 `cancel` 없음) · 메타 세션 = 프로필당 **separate 고정**(D-46) · 공유 시 **대기**(D-47).

```
사용자: 노드 펼침 ─▶ Explorer::expand(path)
   ├─ 캐시 있음 & 만료 아님 ──▶ 즉시 표시(재조회 없음 — 수동 갱신 전까지)
   ├─ 같은 path 진행 중 ────────▶ 합류(중복 요청 0)
   └─ 새 요청 ──▶ 스레드 풀(프로필당 ≤ 4 · 초과분은 큐) ──▶ 메타 세션 `Catalog::children(path)` ──▶ 이벤트
                                 ├─ Ok(children)  → 노드 = Loaded{n, at} · 자식 삽입(1단계만 · has_children은 "폴더면 true · 객체면 컬럼/파라미터 = lazy")
                                 ├─ Err(e)        → 노드 = Error{message} · 로그 창 1줄(Error) · **다른 노드·세션 무영향**
                                 ├─ 취소(접힘)     → 결과 버림 · 노드 = Idle
                                 └─ 패닉/스레드 죽음 → catch_unwind · 노드 = Error("internal") · 풀은 재보충
```

| 규칙 | 내용 |
|---|---|
| 단일 레벨 | `children(path)`는 **직계 자식만**. 폴더(Tables)의 자식 = 테이블 이름 목록. 테이블의 자식(컬럼)은 테이블을 펼칠 때. 행 수·크기 같은 무거운 메타는 **툴팁/속성 패널에서 요청 시** |
| 병렬 | 노드 종류별이 아니라 **요청별** 스레드(상한). Tables·Procedures를 연달아 펼치면 2 스레드. 상한 초과는 큐(FIFO) · 접히면 큐에서 제거 |
| 메타 세션 | 프로필당 별도 접속 1개(지연) · 편집기 세션과 분리(트랜잭션·`SET` 오염 0) · 접속 실패 = 탐색기 루트에 ⚠(편집기는 계속 됨) · 접속 해제 시 함께 닫음 · SQLite `:memory:`는 세션 공유 불가 → 편집기 세션에 **짧은 읽기만**(D-47) |
| 오류 비확산 | 어댑터 오류 · 타임아웃(기본 15s · `explorer.timeout`) · 패닉 전부 그 노드의 상태로만. 요청 스레드는 `catch_unwind` · 결과 채널 `try_send` · UI는 이벤트 드레인만(로그 허브와 같은 격리 원칙 · [26 §3](26-performance-architecture.md)) |
| 취소 | 노드를 접으면 취소 토큰 set → 어댑터가 지원하면 `cancel`(T-3) · 아니면 결과를 버림 |
| 계측 | 각 로드 = `Timeline`(Send/Execute/Fetch · note "catalog") → 로그 창 · 툴팁에 "마지막 조회 123ms" |
| 정렬·필터 | 이름 자연 정렬 · 필터 상자 = 로드된 노드 이름 부분 일치(서버 재조회 없음) · 대량(테이블 1만+)은 그리드 가상화가 감당 |
| 캐시 | 프로필·경로 키 · 메모리만(세션 동안) · 접속 해제 시 비움 · 수동 갱신 = 그 노드 하위 캐시 무효화 |

---

## 4. 갱신 정책(설정)

| 키 | 기본 | 뜻 |
|---|---|---|
| `explorer.auto_refresh` | **off** | on이면 **펼쳐진 노드**만 주기 재조회(접힌 노드·자식은 안 함) |
| `explorer.refresh_secs` | 300 | 자동 갱신 주기(60~3600) · 앱이 유휴(입력·실행 없음 5s)일 때만 · 실행 중 세션과 분리돼 있어도 서버 부하를 위해 순차(동시 1) |
| `explorer.timeout` | 15 | 노드 로드 타임아웃(초) ✅ 09-29 T-249 구현·재등록 |
| `explorer.tooltip` | on | 노드 툴팁 카드 ✅ 09-29 T-249 구현·재등록 |
| 수동 | — | 노드 F5 · 우클릭 "새로 고침(이 노드)" / "하위 전체 새로 고침" · 루트 ⟳ = 스키마 목록 |

---

## 5. 방언별 노드 종류(1차)

> ★ 09-25 갱신: 2차 트리(DBeaver 대조 · 폴더 순서 · 객체 아래 하위 폴더 18종 · DB 수준 폴더 · 유효성 배지 · Generate SQL)는 **[83](83-object-explorer-dbms-trees-and-generate-sql.md) §1~§2가 원장**이다 — 아래 표는 1차 기록.

| 방언 | 루트 아래 | 스키마 폴더 |
|---|---|---|
| Oracle | Schemas(`ALL_USERS`) | Tables · Views · Materialized Views · Sequences · Procedures · Functions · Packages · Triggers · Indexes · Synonyms · Types · DB Links |

> **패키지 멤버**(사용자 09-29): Packages ▸ 패키지 ▸ Procedures/Functions의 잎은 독립 프로시저처럼 펼쳐져 **Arguments** 폴더를 가진다(`member_sub_kinds`/`member_object` · 주인 `패키지.멤버` · `all_arguments.package_name`). 의존(Dependencies)은 패키지 단위라 멤버에는 없다.
| SQL Server | Databases → Schemas | Tables · Views · Procedures · Functions · Triggers · Indexes · Types · Synonyms |
| PostgreSQL | Databases → Schemas | Tables · Views · Materialized Views · Sequences · Functions · Types · Extensions |
| MySQL | Databases(=Schemas) | Tables · Views · Procedures · Functions · Triggers · Events |
| SQLite | (파일) | Tables · Views · Indexes · Triggers |
| ODBC/확장 | 어댑터가 `kinds()`로 신고 | 어댑터가 정한다(manifest) |

객체 아래: Table → Columns · Indexes · Constraints · Triggers(각각 지연) · Procedure → Parameters · Source(요청 시).

---

## 6. 결정 · 작업

| # | 결정 | 권장 |
|---|---|---|
| **D-46** | 메타 전용 세션 — 프로필당 별도 접속(권장 · 트랜잭션 분리) / 편집기 세션 공유(접속 수 1 · DBA 계정 제한 환경) — 설정 `explorer.session = separate\|shared`로 둘 다 두되 기본은? | `separate` 기본 · 공유는 설정 |
| **D-47** | 세션 공유가 불가피한 방언(SQLite `:memory:`)·설정에서 **편집기 실행 중 메타 요청은 대기**(끼어들지 않음) / 거부 | 대기(큐) |

| ID | 항목 | 의존 |
|---|---|---|
| **T-56** | `Catalog` 포트(core) · Oracle/MSSQL/SQLite 어댑터 `children` · `nsql-run::explorer`(메타 세션 · 스레드 풀 · 상태 머신 · 캐시 · 취소 · 계측) · `nsql cat` · 트리 그리드(nexa-grid `CatalogSource` · 스피너 · ⚠ retry · 툴팁) · 설정 4키 · 자동 갱신 | nexa-ui G-1~G-3 · T-3(취소) |

## 7. 검색창(객체 필터 · 사용자 09-25 "객체가 많아 고르기 어렵다 — 상단 검색창? 서버별? 전체?")

### 7-1. 결정 · 근거
- **패널 맨 위 필터 상자 하나**(프로젝트·북마크·확장 패널과 같은 `filterbar` 부품 = Aa · ab · (.*) · × · 검색어 이력 `filter.explorer`) — 다른 층과 같은 자리·같은 손놀림.
- 범위 = **전 서버**(기본 · 설정 `explorer.filter_scope=all`) — 이어 붙인 한 트리에서 상자 하나가 자연스럽고, 서버 헤더가 "연결 N개 · 일치 M"으로 서버별 결과를 보여 주므로 서버별 상자를 따로 둘 이유가 없다. 키보드 대상 서버만 거르고 싶으면 `shown`(마지막으로 누른 서버).
- 서버별 편의 = 헤더의 일치 수 + Enter/⇧Enter로 일치 사이 이동(키보드 대상 서버 안) + 필터 중에도 다른 서버 헤더는 그대로.

### 7-2. 규칙(`Explorer::apply_filter` · 구현 ✅ §192)
- 대상 = 객체·컬럼·잎·스키마 이름(폴더·하위 폴더 라벨은 대상 아님 — "Tables"가 `b`에 걸리지 않게). 매칭 = 부품 규칙(옵션 없음 = 공백으로 나눈 낱말 전부 포함 · 대소문자 무시 · 한글 자모 · 옵션 켜면 정규식).
- 남는 노드 = 일치 **또는** 일치 자손이 있음(조상) **또는** 아직 안 읽은 컨테이너(스키마·폴더·하위 폴더 — 내용을 모르므로 남기고, 펼치면 그 안을 거른다). 객체는 안 읽었어도 이름으로 판정.
- 일치 자손을 품은 읽어 둔 노드는 ~~펼친다~~ → **10-08부터 기본 = 자동 펼침 없음**(설정 `explorer.filter_expand` 기본 끔 · 폴더 라벨 `일치/전체` + 스키마 덧말 `일치 N` · 사용자가 직접 펼침 · 켜면 종전처럼 펼침) · 일치 글자는 옅은 강조 띠 · 헤더에 일치 수.
- 키: ⌘F/Ctrl+F(탐색기 포커스) = 상자로 · Enter = 다음 일치 선택 · ⇧Enter = 이전 · Esc = 지우고 트리로 · 이력 끝 ↓/Tab = 트리로.
- 트리가 새로 읽히면(펼침·갱신) 같은 필터를 다시 적용(`ExplorerSet::drain`).

### 7-3. 2차(T-209)
- ✅ **안 읽은 객체까지 찾기 = §7-5(T-219 · 09-25 · 9ef00b6a · [84](84-explorer-search-index.md))로 구현** — 원안("메타 저장소 버킷에서 이름 일치를 세어 폴더에 '일치 N(안 읽음)'을 붙이고 클릭 시 읽기")은 쓰지 않았고, 이름 인덱스의 일치를 부분 폴더(`n/?`)로 바로 올린 뒤 순차 완성(`n/전체`)하는 방식이 됐다(12-29 정정 — 이 절이 갱신되지 않아 TODO 에 "남음"으로 넘어와 있었다). ✅ 서버별 범위 = 틀 오른쪽 "보이는 서버만" 토글(25088bf7 · `explorer.filter_scope`) · ✅ 일치 없는 서버 헤더 접기(1028909f · §7-4).
- 장면 = `scripts/v1/explorer-search-unread.sh`(안 펼친 폴더 → 검색 → `Tables (1/3)` · 헤더 일치 수 · 지우면 접힘 = 11판정 · 12-29) · `explorer-fold` · `explorer-scope-toggle`.
- **✅ 구멍 다섯 고침(12-29 · 1dda8ff2 · journal 12-29 §27 재현 · §28 검증)**: ① Oracle 이름 인덱스의 `TRIGGER` → 표 트리거 폴더 · `JOB` → 스케줄러 작업 폴더 ② 오프라인 칸(`explorer.keep_offline`)도 읽어 둔 이름으로 안 읽은 객체를 찾는다(끊을 때 메타 저장소의 이름을 검색 스레드에 다시 심음) ③ 검색을 보낸 뒤 답이 올 때까지(상한 3초) · 루트를 아직 읽지 못한 서버는 접지 않는다 ④ 인덱스 읽기 실패 = 헤더 `index failed n`(진단 `explorer.stat` 의 `index_failed` · `index_err`) ⑤ 일치 상한(`explorer.index_hits_max`)을 채우면 헤더 `matches capped`(`hits_capped`). **남는 제약** = 스키마 · DB 트리거는 이름 인덱스(`ALL_OBJECTS` 의 종류 `TRIGGER`)로는 표 트리거와 가를 수 없어 **그 폴더(Schema Triggers)를 읽은 뒤에만** 검색된다 · DBMS_JOB 작업(Jobs 폴더)도 같다(`ALL_OBJECTS` 에 없다).

## 8. 객체 상세 패널(✅ §207 · [86](86-object-details-panel.md))
- 탐색기 아래 독립 영역 · 유형별 섹션(속성·컬럼·제약/인덱스/트리거/인자·소스/DDL) · 읽기 전용 고정폭 본문(선택·복사·스크롤) · 머리 줄 ▾/▴ 축소·확장 · 복사 = 설명 / Shift = 종류-이름-설명 · View ▸ Object Details · `explorer.details*`.

### 7-5. 검색 대상 = 서버 전체(✅ §197 · [84](84-explorer-search-index.md))
- 트리에 읽힌 것만 거르던 한계 제거 — 이름 인덱스(스키마 순차) → 일치를 부분 폴더(`n/?`)로 즉시 → 순차 완성(`n/전체`) · 헤더 `인덱싱 d/T` · 유휴 선적재 · 설정 `explorer.search_index*`.

### 7-4. 규칙 v2(사용자 09-25 · 구현 ✅ §193)
- 남는 노드 = **자기 일치** 또는 **자손 일치**(조상) 또는 일치 노드의 자손 — 그 밖(미일치 · 아직 안 읽은 폴더 포함)은 모두 숨김. 최소 표시 레벨 = 서버 헤더 + 연결 행(루트) · 일치 0이면 헤더에 "일치 0".
- ★ **규칙 변경(2026-12-29 · T-209 "일치 없는 서버 헤더 접기" · 개발 세션 승인)**: 일치 0 인 서버는 **헤더 줄만** 남는다("일치 0" 표시는 그대로 · 연결 행은 높이 0) — 위 "최소 표시 = 서버 헤더 + 연결 행"은 일치가 있거나 아직 모르는 서버에만 해당. 접는 조건(`explorers.rs group_folded` · 순수 · MC/DC) = 검색 중 **그리고** 그 서버의 칸 전부에 필터가 걸림(범위 "보이는 서버만"에서 빠진 서버는 트리가 그대로라 접지 않는다) **그리고** 인덱싱 · 검색이 끝남 **그리고** 일치 0. 상태로 저장하지 않는다 = 검색어를 지우거나 일치가 생기면 저절로 펴지고 스크롤 · 선택은 건드리지 않는다. 키보드 대상이 접힌 서버에 있으면 ↑↓ 는 가장 가까운 펼쳐진 서버로 옮긴다(헤더 자체는 선택 대상이 아니다 · 수동 펼침 없음). 판정 = `explorer.header` 덤프의 `|folded` · 장면 `explorer-fold`.
- 개수 = `일치/전체`(`Tables (3/449)`) · 필터가 대신 펼친 노드는 해제 때 다시 접힘(사용자가 직접 누른 노드는 그대로) · 판정기는 탐색기가 보관하고 자식이 바뀔 때마다 스스로 다시 거른다(새 연결·펼침 포함).

### 7-6. 설명 포함 검색("Include Description" · 사용자 10-15 · 127차 · [journal 10-15 §1](journal/2026-10-15.md))
- 필터 틀 오른쪽 토글(프로젝트 탐색기 필터 틀과 같은 자리 · `BtnKind::DescMatch` · 툴팁 "Include Description") = 설정 `explorer.search_desc`(Bool · **기본 off**)와 한 값 — 켜면 이름 **또는** 객체 설명(테이블·뷰 코멘트 · Oracle `ALL_TAB_COMMENTS` · PG `obj_description` · SQL Server `MS_Description` · MySQL · SQLite·ODBC = 코멘트 없음)에 일치하는 객체가 남는다.
- 지연 로딩(61 §1-8): 코멘트는 **토글 켬 + 검색어 있음**일 때만 스키마마다 뒤에서 읽는다(`enqueue_desc_comments` → 메타 스레드 `schema-comments`) · 이미 읽은 스키마는 왕복 없이 바로 판정 · 검색 중 토글을 켜면 같은 글을 다시 판정.
- 판정 = 인덱스 쪽 `Req::Search{desc}`(`l1_comments`) + 트리 쪽 `desc_matches`(UI 사본 `desc_comments` 우선 · 메타 폴백 — 현재 스키마 Tables가 이미 다 읽힌 경우에도 일치하도록 · 127차 2차 수정).
- **검색 범위(10-15 · D-291)** = 설정 `explorer.search_scope` = `all`(기본 · **전체 DBMS** = Oracle/PG 서버 전체 스키마 · SQL Server **전 DB**) | `current`(현재 스키마/데이터베이스만) — 이름·설명 검색 둘 다 · SQL Server 단위 = DB(`db:<DB>` · 현재 DB 먼저 · Lazy) · 다른 DB 일치는 그 DB 노드의 종류 폴더 아래([101 §4](101-mssql-ssms-explorer-databases-layer.md)).
- 자체 시험 = 기동 명령 `explorer.desc:on|off` · 진단 `explorer.stat`(desc · comment_q · comment_inflight · desc_done) · E2E `scripts/win-explorer-desc-e2e.sh`(실서버 임시 표 `nsqlt_desc_probe` · 끝에 DROP).
- 남음 = T-347(컬럼 코멘트 · PG 함수·Oracle 패키지 설명 · 설명에서 일치한 낱말 표시).

### 8-1. 드라이버 카탈로그 훅(10-22 · 136차 · T-383 2차)

카탈로그 SQL이 없는 연결(ODBC · Access/Excel 등 information_schema가 없는 드라이버)은 드라이버가 직접 목록을 준다 = nsql-core `Session::catalog_tables` / `catalog_columns`(기본 `None` = 종전 방언 SQL) · ODBC = `SQLTables` / `SQLColumns` · nsql-catalog가 훅을 먼저 묻고 `None`이면 SQL 경로 · 빈 스키마는 "(default)" 노드 · 타입 라벨 = `odbc_type_label`. 확장 드라이버 자체의 목록·확인·삭제는 탐색기가 아니라 CLI `nsql driver list|path|check|rm`(22 §2-3-1 · T-28).

## 9. 객체 삭제(우클릭 ▸ 삭제… · 10-01 · 사용자)

| 항목 | 내용 |
|---|---|
| 진입 | 객체 노드 우클릭 ▸ **삭제…**(`nsql_catalog::drop_sql`이 문장을 만들 수 있는 종류만 · 테이블·뷰·MV·프로시저·함수·패키지(본문)·시퀀스·트리거·인덱스·시노님·타입) |
| 창 | **모달** `drop_win.rs`(열려 있는 동안 모든 창 잠김 · `App::modal_open`) · 정보 줄(서버 · 접속 유형 · 객체 · 종류 · 상태 · 수정 · 부가 · 실행 문 · 백업 정책) · 단계 안내 |
| 확인 | 삭제 버튼 = **2단 타임아웃**(`TimeoutButton` · `login.delete_confirm_ms`) — 한 번 누르면 "N초 안에 다시" 무장 · 그 안에 다시 누르면 실행 · 지나면 해제 |
| 백업 | 설정 `backup.object_drop`(기본 켬 · 종전 `explorer.drop_backup` → 10-15 RENAMED · 그룹 **Object backup** = [114 §7-2](114-prod-held-commit-and-safeguards.md)): 탐색기 메타 세션으로 DDL(Generate SQL ▸ DDL 전체) → `<설정>/backups/objects/<프로필>_<스키마>.<객체>_<종류>.<yyyyMMddHHmmssSSS>`(D-305) · 보관 = `backup.object_days` 30 + 객체별 `backup.object_keep`(D-302) · **파일이 정상 생성됐을 때만** 삭제 · 편집기 DDL(DROP·CREATE OR REPLACE·ALTER·TRUNCATE·RENAME)도 같은 백업 |
| 백업 실패 | 운영(Prod) 접속 = **삭제 안 함**(Blocked) · 그 밖 = "백업 없이 삭제" 버튼으로 **다시 타임아웃 재확인** 뒤 삭제(Output ⚠ 기록) |
| 실행 | 그 서버의 접속된 세션으로 `DROP …`(옵션 없음 · 보통 실행 길 = Output · 트랜잭션 로그 · DDL 감지 → 폴더 갱신) · 세션이 없으면 "먼저 접속" |
| 자체 시험 | 기동 명령 `explorer.pick:drop` · `drop.confirm`(2단 확인 통과) · `drop.confirm_nobackup` · `drop.dump:<파일>` |
| 결정 | D-240~D-245([journal 10-01 §9](journal/2026-09-30.md)) |

같은 날: 탭 표식 메뉴·팔레트의 **접속 유형 지정**(`session.env:*` · CONNECT 세션 포함 · ~~저장 프로필이면 함께 저장~~ → **임시 적용 · 저장 안 함**(`Sess.env_temp` · 영속 지정 = 로그인 폼 · CLI `conn env` · 11-21 D-243 사용자 확정 · D-488 ⑥))과 **접속 정보 → Output**(`session.info`).


## 10. 서버 헤더 글 · 머무름 툴팁(10-13 · 사용자)

- 헤더 글 = **끝점만**(`172.16.1.58:1521` + 흐린 글 "연결 N개" · 10-13 2차 사용자 "툴팁에 있으니 표시하지 않게" · 1차 = `끝점 (DBMS - 로그인)`) · 머무름 700 ms(노드 툴팁과 같은 지연 · `explorer.tooltip` 게이트) → 툴팁 `Explorer::server_tip` = 줄마다 **필드명** `DBMS:` · `버전:` · `에디션:`(있으면) · `로그인:`(여럿이면 "로그인 N") · `현재 DB:` · `끝점:` · `프로필:`(새 Msg 7) · 머무름 상태 = `ExplorerSet.head_tip`(`LatestIntent<usize>`) · 스크롤해 **고정 헤더**가 된 상태에서도 같은 툴팁(원래 커서 위치로 판정).

## 11. 노드 끌어 놓기(DnD) · 모든 노드 "이름 복사" · Shift = 전체 이름(10-15 · 사용자 · 128차)

- **끌기**: 트리 행 본문을 누른 채 4 px를 넘기면 끌기(`Explorer::drag` = `TreeDrag{node, press, cur, active}`) · 펼침 글리프 클릭·더블클릭은 끌기가 아니다 ·
  끄는 동안 hover 꺼짐 · Esc = 취소(열 머리 끌기와 같다) · 놓음 = 호스트가 먼저 놓기를 판정하고 탐색기는 상태만 정리(`cancel_drag`).
- **칩**: 커서 옆 작은 상자에 끌고 있는 **이름**(식별자 노드 = `copy_name_of` · 서버·폴더·묶음 = 행의 주 글자) · **Shift를 누르면 전체 이름**(우클릭 "전체 이름 복사"와 같은 글 ·
  `full_name_of` · 식별자 노드만 `identq::quote` 인용) · 그리기 = 공용 부품 `dragchip::paint`(결과 열 머리 끌기 121차와 **같은 모양** · 팝업 층 · 창 안으로 밀어 넣음 · 30 §2).
- **놓을 곳**(호스트 `app/input.rs` 이름 끌기 블록 = 결과 열 머리와 **한 길** `name_drag_text`/`cancel_name_drag`): ① 편집기 = 캐럿 선 미리보기(`col_drop_hint`) → 그 자리에
  인용된 이름 ② 패널 필터·찾기 상자 = `drop_insert` ③ **결과 그리드 조건 바** = `Grid::cond_drop_insert`(열 머리는 그리드 안에서 스스로) ④ 그 밖(상태줄·탭 바) = 삽입 없이 끝.
- **이름 복사 = 모든 노드**(사용자 10-15 "모든 대상"): 종전 = 객체·컬럼·잎·스키마·DB만 → 서버(연결 행 글자 = 끝점/DB/로그인) · 종류 폴더 · 하위 폴더 · 묶음까지(`name_of` 한 자리 =
  `copy_name_of` → 라벨 폴백). **Shift = 전체 이름** · 종류별 규칙 = `full_name_parts` 순수 함수 한 곳(확장 가능한 형태 · 시험):

  | 노드 | 이름 | 전체 이름(Shift) |
  |---|---|---|
  | 객체 | 이름 | Oracle/PG `스키마.이름` · SQL Server `DB.스키마.이름` · 패키지 멤버 `스키마.패키지.멤버`(인용) |
  | 컬럼 · 잎(제약·인덱스·트리거·인자) | 이름 | 주인 전체 이름 + `.이름`(인용) |
  | 스키마 · DB | 이름 | 같다(인용) |
  | 종류 폴더(Tables …) | 라벨 | `스키마.라벨`(인용 없음) |
  | 하위 폴더(Columns · Indexes …) | 라벨 | `주인 전체 이름.라벨` |
  | 묶음(Databases · Security …) | 라벨 | `DB.라벨` |
  | 서버(연결 행) | 행의 주 글자 | 같다 |
- **자체 시험**: `scripts/win-explorer-dnd-e2e.sh`(SQLite 격리 홈 · 키 주입 0 · `explorer.rowpt:<라벨>:<파일>` = 행 좌표 → `ui.down/move/up`으로 실제 route 경로 · 편집기 놓기 = 삽입 ·
  상태줄 놓기 = 삽입 없음 · 폴더 행 = 라벨 삽입) · 단위 = `full_name_parts_per_kind_and_dialect`(폴더류 포함) · 실기 = Shift 칩 · 조건 바 놓기 · 필터 상자 놓기(사용자).

