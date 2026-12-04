# 77. 데이터 작업대 구조 — 객체 정보·바로가기·그리드 편집·필터·내보내기를 관통하는 설계 (2026-09-23)

> **요청**(사용자 09-23): *"할일 정리 — 1) 개발 중인 기능 점검·완성도 향상 2) 인텔리센스 완성 3) 객체 추가 정보 조회(컬럼 타입 · 테이블/컬럼 정보 바로 확인) 4) 객체 탐색·바로가기(Ctrl+클릭 = 테이블 정보) 5) 그리드 데이터 편집/추가/삭제 6) 그리드 필터 · 조회용 Query 복사 7) Excel 인스턴스/파일로 내보내기 — 프로그램 전체를 관통하는 개념과 구조가 만들어지도록 설계에 반영하고 할 일에 추가."*
>
> 관련: [47 인텔리센스 메타](47-intellisense-metadata.md) · [76 IntelliSense·아웃라인](76-intellisense-and-outline.md) · [43 페치 모델·결과 탭](43-fetch-model-and-result-tabs.md)(DR-33) · [41 결과 → SQL 키 규칙](41-sql-copy-key-rules.md) · [34 트랜잭션 UX](34-transaction-ux.md) · [52 세션 모드](52-session-modes.md)(DR-34) · [28 오브젝트 탐색기](28-object-explorer.md) · [30 아키텍처 패턴](30-architecture-patterns.md) · [39 자원 거버넌스](39-resource-governance.md) · [72 제약 원장](72-size-limits-and-large-file-constraints.md).

## 0. 한 줄 결론

7가지 요구는 **두 개의 척추**로 묶인다. **① 객체 척추** — "편집기의 이름 · 탐색기의 노드 · 결과 그리드의 열"이 모두 같은 **객체 참조(`ObjectRef`)** 로 풀리고, 그 참조 하나로 **메타 저장소(`MetaStore`)** 에서 정보를 꺼내 **같은 동작 목록(`ObjectAction`)** 을 어디서나(완성 팝업 · hover 카드 · Ctrl+클릭 · 우클릭 · 팔레트 · F4) 낸다. **② 데이터 척추** — 결과는 **한 세트(`ResultData`) + 투영(`View`)** (DR-33)이고, 그 위에 **필터 술어**와 **변경 집합(`ChangeSet`)** 을 얹어 "보기 · 거르기 · 고치기 · 문장으로 만들기(`SqlGen`) · 실행(gate) · 내보내기(`Export` 싱크)"가 **한 파이프라인**을 탄다. 새 기능은 이 두 척추의 어느 마디에 붙는지 먼저 정한다(30 §1-2 체크리스트에 추가).

```
객체 척추   이름/노드/열 ──▶ ObjectRef ──▶ MetaStore(단일 원천 · 지연 채움) ──▶ ObjectAction(정보 · DDL · 데이터 · 열 · 탐색기 표시 · 이름 복사)
                                       ▲                                      ▲
                     탐색기 feed · 완성 · 아웃라인 · hover · Ctrl+클릭 · 객체 정보 탭 · 팔레트 — 전부 같은 두 문을 통과
데이터 척추 실행 ──▶ ResultData(세트) ──▶ View(정렬·필터 투영) ──▶ ChangeSet(행 편집 버퍼) ──▶ SqlGen(방언 Caps · 키 규칙 41) ──▶ gate_open 실행(34 · 52)
                                          │                                                  └──▶ 미리보기 SQL(복사 · 편집기로)
                                          └──▶ Export 싱크(클립보드 · CSV/TSV/JSON/SQL/XLSX 파일 · Excel 인스턴스)
                                          └──▶ "조회용 Query 복사" = 결과 출처 문장 + 필터 술어 → WHERE 합성
```

## 1. 객체 척추

### 1-1. `ObjectRef` — 객체를 가리키는 한 값

| 필드 | 뜻 | 원천 |
|---|---|---|
| `conn` | 접속 좌표(방언 · 호스트 · 포트 · DB · 프로필 이름) | `ConnectSpec`(52) · 북마크 `DocKey::Object`와 같은 규칙(69 §2-2) |
| `schema` `kind` `name` | 스키마 · 종류(테이블·뷰·프로시저·패키지·시퀀스·컬럼…) · 이름 | 탐색기 `NodeKind` · nsql-core `ddl_target`(57) |
| `part` | 부분(패키지 body · 인덱스 · 컬럼 이름 · 트리거) | 선택 |

**해석기(resolver)** = "지금 커서/클릭/열이 가리키는 것 → `ObjectRef`". 입력 셋: ① 편집기 = nsql-script `intel::context_at`의 낱말·alias 표(76 §3)로 `schema.table.column`까지 · ② 탐색기 노드 = 그대로 · ③ 그리드 열 = 결과 출처 문장(DR-33 `Grid.source`)의 FROM/alias 표 + 드라이버가 준 열 메타(테이블·스키마가 오면 우선). 해석이 애매하면(같은 이름 여럿) 후보 목록을 팝업으로 — 억지로 고르지 않는다.

### 1-2. `MetaStore` — 단일 원천(47 · 98차 §117에서 시작)

지금: 탐색기 응답이 스키마/객체/컬럼을 저장 · `Req::ColumnsMeta` 즉시 채움 · 접속 해제 시 비움 · 64 MB 상한. 더할 것:

| 정보 | 용도 | 채우는 때 |
|---|---|---|
| 컬럼 **타입 · 길이/정밀도 · NULL 허용 · 기본값 · 순서 · 코멘트** | 완성 상세 열 · hover 카드 · 객체 정보 탭 · 그리드 편집의 타입 검사 | 컬럼 요청 때 한 번(드라이버 `columns_of`에 항목 추가) |
| **키**(PK · UK · FK 대상) | 그리드 편집의 행 식별(41 키 규칙) · hover "PK" 표식 · 바로가기(FK → 대상 테이블) | 테이블 정보 요청 때 |
| 테이블 코멘트 · 행 수 추정 · 생성/변경 시각 | 객체 정보 탭 머리 | 요청 때(비싼 것은 버튼으로) |
| 프로시저/함수 **시그니처**(인자 이름·타입·방향) | 완성 시그니처 도움 · hover · 실행 창 | 요청 때 |
| 지연 채움 `Pending` 표식 + 완료 알림 | 팝업/카드가 "불러오는 중…" → 도착하면 갱신(98차 `NeedColumns`와 같은 길) | — |

> ✅ **11-04 T-178 종결**(59d2f518 · [journal 11-04 §18](journal/2026-11-04.md)) = 위 표의 컬럼 타입·NULL·기본값·코멘트 · 키(PK/UK/FK 대상 · 컬럼 키 비트 `key_bits_for`) · 루틴 시그니처(`ArgState` 지연 채움) 채움 · 미확인(11-21 조사) = 행 수 추정·생성/변경 시각 · 컬럼/상세 `Pending` 표식. ⚠ 아래 원칙과 실제 구현이 다르다 — 실제 = 탐색기·nsql-catalog 질의 → `MetaStore::set_columns`/`set_detail` · `Session::describe()` = 접속 설명 `String`(nsql-core) · 서버 판·세션 정보 확장 = T-466(P2) · **사용자 결정(11-21 · [D-482](10-decision-record.md)) = 아래 원칙 폐기** — 채우는 길은 구현 그대로(탐색기·nsql-catalog 질의 → MetaStore) · T-466은 별개 유지.

원칙(⚠ 앞부분 11-21 폐기 · D-482): ~~**드라이버 포트 하나**(`Session::describe(ObjectRef) -> ObjectInfo` · 4 드라이버 + 확장 ABI 22)로 채우고~~, UI는 `MetaStore`만 읽는다. **100차(mac · 09-23) 구현분** = 접속 직후 현재 스키마·권한 반영 사전 미리 읽기 · `스키마.` 시점 즉시 채움 · 미사용 버킷 즉시 회수([76 §9](76-intellisense-and-outline.md)) — 사용자 요구 "단일 원천 · 중복 0 · 유니버설 어댑터 · 미사용 즉시 회수"의 첫 적용. 남은 중복 = 트리 노드의 `ObjectInfo` 복사(T-184). 세션 통제(DR-34 `gate_open`)를 지나며, 실행 중이면 큐에 넣고 상태줄에 안내.

### 1-3. `ObjectAction` — 어디서나 같은 동작 목록

> **진행(10-05 · T-180)**: ✅ F4·팔레트 `obj.reveal`(캐럿 아래 객체 → 탐색기) · ✅ 결과 열 머리 ▸ 탐색기에서 보기(단일 테이블만) · ✅ Ctrl+좌클릭 동작 `objlink.click` · ✅ **참조 행 보기**(FK 셀 → 부모 행 새 결과 탭 · `grid.fk_follow`) · ✅ 시그니처 카드(T-178) — 구현 요지는 [96 §7](96-object-links.md) · 남음 = 후보 팝업 · 탐색기 우클릭 id의 `obj.*` 이관 · `ObjectRef` 통일 · hover 카드(T-179).
>
> **진행(10-06 · T-179 완료)**: ✅ **동작 버튼 hover 카드**(`objlink.card_buttons` 기본 on · 머무름 툴팁 아래 버튼 셋 = 객체 탐색기에서 보기 · 데이터 200행 보기 · 설명 복사 · 관계가 아니면 데이터 버튼 비활성 · 버튼 실행 뒤 카드 닫힘) · 🔧 카드 버튼 클릭이 편집기로 가던 결함(`route_dispatch`가 MouseDown마다 hover를 먼저 걷음 → 카드 안 좌클릭 보존) · ✅ FK 참조 컬럼 `ref_cols`(§1-2 키 행 "FK 대상" = 참조 컬럼까지) · 남음 = `ObjectRef` 통일(T-180) · `Session::describe`(~~T-178~~ → T-466 · 11-21 정정).

| id | 뜻 | 어디서 |
|---|---|---|
| `obj.info` | **객체 정보 탭**(뷰 탭 `ext_view`와 같은 자리 · 열 표(타입·NULL·기본값·키·코멘트) · 인덱스 · 제약 · DDL 미리보기 · "데이터 200행" 버튼) | Ctrl+클릭 · F4 · hover 카드 버튼 · 탐색기 더블클릭 옵션 · 우클릭 · 팔레트 |
| `obj.ddl` | DDL을 편집기 탭으로(북마크 `DocKey::Object` 대상) | 탐색기 · 정보 탭 |
| `obj.data` | `SELECT * … 200`(페치 모델 43) | 탐색기 · 정보 탭 · hover |
| `obj.columns` | 완성 팝업에 열 목록 즉시 | 편집기 |
| `obj.reveal` | 탐색기에서 펼쳐 보이기(project `auto_reveal`과 같은 규칙) | 편집기 · 그리드 열 |
| `obj.copy_name` / `obj.copy_qualified` | 이름 / `schema.name` 복사 | 전부 |
| `obj.goto_fk` | FK 대상 테이블 정보로 | 정보 탭 · 그리드 열 |
| `obj.copy_desc` | 설명(코멘트) 복사 — ✅ 09-29 **T-256 Ctrl 객체 링크**([96](96-object-links.md) · `app/objlink.rs` · 편집기 마디의 첫 구현 = Ctrl 동안 링크 · 툴팁 · 좌클릭 복사 · 우클릭 메뉴 · 좌클릭은 뒤에 `obj.info`로 바뀔 예정 T-257) | 편집기 |

레지스트리 = 포트(`ObjectAction` trait) + 목록 + 설정 선택(30 §1). **Ctrl+클릭**은 편집기에서 `resolver → obj.info`(설정 `intel.ctrl_click` = info/reveal/columns 중 선택) · 그리드 열 머리 Ctrl+클릭도 같은 길. **hover 카드**(설정 `intel.hover_ms`)는 `MetaStore` 요약 + 동작 버튼 두어 개(정보 · 데이터 · 탐색기) — nexa-ctl `draw_tooltip` 규칙(팝업 규칙 §2-2) 위에 버튼을 두려면 `HoverCard` 부품(30 §2) 하나를 만든다.

## 2. 데이터 척추

### 2-1. 지금 있는 것(DR-33 · 43 · 41)

`ResultData`(Arc 세그먼트) → `View`(행·열 인덱스 투영 · 정렬) → 그리드 · 복사(41 키 규칙) · 텍스트 보기 · CLI 렌더러 하나. 결과 탭마다 **출처 문장**(`Grid.source` · Σ 건수의 근거). 실행 통제 = `Sess::blocked`/`gate_open`(52).

### 2-2. 필터 술어 — `View`의 두 번째 투영

| 항목 | 설계 |
|---|---|
| 모델 | `Predicate { col, op, value }`의 AND 목록(OR는 2차) · op = `=` `≠` `<` `≤` `>` `≥` `contains` `starts` `ends` `regex` `is null` `is not null` `in(…)` |
| 적용 | 클라이언트 측 `View` 재계산(세트는 그대로 · DR-33 복사 0) · 페치가 더 오면 다시 적용 · 상한(72)은 세트 크기 규칙 그대로 |
| UI | 열 머리 깔때기 아이콘 → 값 목록(distinct 상위 N + 검색 상자 = `FilterBar` 부품 재사용 · 한글 자모) · 필터 줄(그리드 위 한 줄 · 칩 · × 지우기) · 상태줄 "n / N 행" |
| **조회용 Query 복사** | `source` 문장을 서브쿼리로 감싸 술어를 방언 문법으로 합성: `SELECT * FROM ( <source> ) q WHERE q."COL" = '…'`(리터럴 인용 = 41 §키 규칙 · 바인드 대신 리터럴) · "필터를 서버에 다시 조회"(`Requery` 43 §11)도 같은 합성 |

✅ **09-29 1차(T-181)**: `grid::Predicate{col, op, value}` AND 목록(op = `=` `≠` `contains` `is null` `is not null` · 대소문자 무시) · `apply_sort` 뒤 `row_order.retain`(세트 복사 0 · 페치가 더 오면 재적용) · 우클릭 **필터 ▸**(우클릭한 셀의 값으로 "이 값만/제외" · "포함하는 글…" = 팔레트 입력 · NULL만/아닌 것만 · 열/전체 지우기 · **필터 조회 SQL 복사** = `SELECT * FROM ( <source> ) q WHERE 1=1 AND q."COL" = '…'`) · 헤더 **▽** 배지 · 상태줄 **n / N행**. **2차~4차(09-29)**: 헤더 우클릭 필터·정렬 메뉴 · 헤더 표식 통합(정렬 ▲/▼ · 필터 빗금 ○ · 둘 다 빗금 화살표) · **타입별** 연산(`ColKind` 문자/숫자/날짜/불리언 · 시작·크기·범위·이후/이전·참/거짓) · **정규식**(`regex` 크레이트 · `(?i)` 기본 · 컴파일 캐시 `Predicate.rx` · 오류 = 상태줄) · **값 목록 IN**(`a, b` · "이 값만" 반복 = 목록에 합침) · 정규식 조회 SQL **3단계** = 방언 정규식(Oracle `REGEXP_LIKE` · PG `~*` · MySQL `REGEXP`) → LIKE 번역(`regex_to_like` · `^ $ . .* (a|b)`) → 통과한 distinct 값 `IN (…)`(≤ 1,000 · 주석으로 단계·개수 표시). 남음 = 깔때기 아이콘 + distinct 목록(`FilterBar`) · 필터 줄(칩) · 열 사이 OR · 서버 재조회 연동.

✅ **10-05 필터 줄(T-181 · 112차 win)**: 결과에 필터가 걸려 있는 동안 그리드 **위에 한 줄**(26 px × 배율) — 술어마다 칩 하나(`열이름 조건 ×` · 옅은 강조색 둥근 채움 · 외곽선 없음 = 머티리얼 칩) · 칩의 × = 그 열 필터만 지움 · 오른쪽 끝 × = 모두 지움 · 넘치면 `+N` · 필터가 없어지면 줄이 사라지고 그리드가 원래 높이로. 설정 `grid.filter_strip`(기본 on). 구현 = `grid.rs` `strip_h` · `sync_strip` · `paint_filter_strip` · `strip_event` · `remove_filter` · `pred_text` · `dump_chips` · 기동 명령 `grid.addfilter:<열>;<연산 코드>;<값>` · `grid.rmfilter:<열>` · `grid.chips:<파일>`. 시험 = `grid::tests::filter_strip_takes_a_row_and_chips_remove_filters` + 격리 캡처(journal 10-05 §8). 상태줄 n/N은 그 전부터 있었다(`filter_summary`). **10-05 서버 재조회 ✅** = 필터 메뉴 맨 아래 "필터로 서버 재조회"(`filter.requery`) → `filter_query()`를 새 결과 탭으로(`run_in_fresh_tab` 공용 부품 · 문지기) · **10-05 OR 결합 ✅** = 필터 메뉴 체크 "필터 중 하나만 맞아도(OR)"(술어 2개 이상) · 투영 any/all · `filter_query` = `WHERE 1=1 AND ( a OR b )` · 칩 사이 "OR" · **10-05 값 고르기 ✅** = 필터 메뉴 하위 "값 고르기 ▸"(그 열의 고유값 체크 항목 · NULL 제외 · `grid.filter_pick_max` 30 · 여러 개 = IN · 다시 고르면 뺌) — 위 UI 줄의 "깔때기 아이콘 → 값 목록 + FilterBar 검색"은 새 팝업 부품이 필요해 **메뉴 판으로 축소** · **T-181 완료** · 후속 메모 = 열 머리 깔때기 아이콘 · 값 검색 상자(한글 자모).

✅ **10-06 깔때기 + 값 목록 팝업(T-181 후속 · 113차 win)**: 위 표의 UI 행 그대로 완성 — 열 머리 오른쪽 **깔때기 아이콘**(늘 흐리게 · 필터 걸린 열은 빗금 표식이 그 버튼 · `grid.filter_funnel`) → **값 목록 팝업** `valuepick.rs`(`FilterBar` 검색 = 한글 자모·대소문자 무시 · 받은 행의 distinct 값 체크 목록 상한 `grid.filter_values_max` 500 · [모두][지우기][적용] · 하나 = `=` · 여럿 = `IN` · 비면 그 열 필터 제거 · 바깥 클릭 = 닫고 통과 · Esc/Enter) · 우클릭 "값 목록…"(`filter.values`) · 배치 = 열 왼쪽 정렬 · 넘치면 열 오른쪽에 맞춤 · 세로 `place_popup` · 화면 밖 열은 먼저 가로 스크롤. 10-05의 "메뉴 판으로 축소"(값 고르기 ▸ 체크 항목 30개)는 그대로 둔다(빠른 길). journal 10-06 §8.

✅ **10-06 2차(사용자 추가 요구)**: 팝업 크기 고정(`grid.filter_popup_rows` 12행 · 결과 0 = "일치하는 값 없음") · 필터 사용 여부 `grid.filter_enabled` · 깔때기 표시 방법 `grid.filter_funnel` always/hover/none(none = 필터 걸린 열의 빗금 깔때기만) · 표식이 이름을 가리면 열을 그만큼 넓힘 · **값 목록 범위** `grid.filter_values_scope` = `others`(다른 열 필터를 통과한 행의 값만 = 종속 목록 · 기본) / `all` · 값에 쉼표가 있어도 맞게(IN = CSV식 인용 · 하나 = `=` 통째로) · 버튼 = MouseUp 확정. 설정 분류 = 데이터 편집기 ▸ 결과 필터(94 §6-6). journal 10-06 §9.

✅ **10-06 3차 = 엑셀 자동 필터 그대로**(사용자 캡처 기준): 목록 맨 위 **(모두 선택)** 3상태(전부/일부/없음) · 필터 없음 = 전부 체크로 열림 · 전부 체크로 확인 = 필터 없음 · 검색 중 = **(모든 검색 결과 선택)** + **필터에 현재 선택 내용 추가**(검색 결과는 처음 전부 체크 · 확인 = 추가 꺼짐이면 검색 결과로 **바꿈** · 켜짐이면 기존 값에 **더함** · 검색어를 지우면 검색 전 체크로 복귀) · 버튼 = **[필터 해제]** · **[확인] [취소]**(종전 [모두][지우기][적용] · [전체][초기화][적용] 대체) · 검색어는 저장하지 않음. journal 10-06 §10.

✅ **10-06 4차 = 인라인 조건 입력란(조건 바 · DBeaver)**: 그리드 위 한 줄 상자(`condbar.rs` · `grid.condition_bar` 기본 on · 필터 줄 칩은 끌 때만) · WHERE 뒤 식을 쓰고 Enter → 방언 기준 검증(알 수 없는 열 · 괄호 · 따옴표 · `;` · 문장 · PG `::`) → 통과면 출처를 `SELECT * FROM ( <출처> ) q WHERE 1=1 AND (<조건>)`으로 감싸 **같은 탭 서버 재조회**(클라이언트 `View` 필터와 별개 = 서버 술어) · 실패 = 실행 안 함 + 빨간 테두리 + 상태줄 · 완성 팝업(결과 열 · 낱말 · 방언 함수) · 복사 버튼 = 감싼 SQL. journal 10-06 §11. **5차**: ▾ = 멀티라인(기본 3줄 · 스플리터 2~12줄 · Enter = 줄 바꿈 · **Ctrl+Enter = 실행** · ▴ = 한 줄) · Ctrl+Z/Y = 상자 안 · 실행 오류 = 결과 그리드 유지 · 완성 팝업 = 상자 아래 · 클릭·hover·포커스 영역 = `outer_bounds()`(조건 바 포함). journal 10-06 §11-1.

### 2-3. `ChangeSet` — 그리드 편집 버퍼(데이터 직접 관리)

| 항목 | 설계 |
|---|---|
| 편집 가능 판정 | 출처 문장이 **단일 테이블 SELECT**(JOIN·GROUP·DISTINCT·집합 연산 없음 · nsql-script 분해)이고 **행 식별 키**가 있을 때: PK/UK(MetaStore) → 없으면 Oracle `ROWID`/PG `ctid`/SQLite `rowid`/MSSQL `%%physloc%%`(자동으로 숨은 열 추가해 재조회) → 그것도 없으면 "전체 열 = 값"으로 갱신하되 1행 확인 · 읽기 전용 이유를 상태줄에(뷰 · 식별 불가 · PROD 연결 `tx.prod_*`) |
| 모델 | `ChangeSet { inserts: Vec<Row>, updates: Map<RowKey, Map<Col, (old, new)>>, deletes: Set<RowKey> }` — 세트를 고치지 않고 **덧그린다**(셀 색 = 바뀜/새 행/삭제 취소선 · Esc = 그 셀 되돌림 · Ctrl+Z = 편집 되돌리기 층은 nexa-ctl `Op` 기록과 별개인 그리드 자체 기록) |
| 입력 | 셀 더블클릭/F2/타이핑 = 인라인 `TextBox`(타입에 따라 숫자·날짜 검증 · NULL = Ctrl+0 · 큰 텍스트/CLOB = 값 편집 창) · 행 추가 = `+`(툴바 있음) · 삭제 = `−` · 복제 |
| **`SqlGen`** | `Caps`(89차 · 방언 능력표) + 41 키 규칙으로 `INSERT`/`UPDATE … WHERE 키`/`DELETE` 생성 · 값 리터럴/바인드 · 날짜는 진짜 바인드(T-151) · **미리보기 창**(생성 SQL 전문 · 편집기로 보내기 · 복사) |
| 적용 | ✓(툴바 있음) = 한 트랜잭션으로 순서(delete → update → insert) 실행 · `gate_open` · 자동 커밋 모드면 끝에 커밋(T-155 규칙) · 수동이면 커밋/롤백 UX(34) · 결과 = 갱신 행 수 · 실패 시 그 문장부터 중단 + 셀 표시 · 성공 뒤 **재조회 또는 로컬 반영**(설정 `grid.edit_refresh`) |
| 안전 | PROD 연결 확인(`run.prod_confirm`) · 영향 행 수 0/2+ 이면 중단(`grid.edit_strict`) · 트랜잭션 잠금 방지(56) 규칙 그대로 |

### 2-4. `Export` — 내보내기 싱크

| 싱크 | 설계 |
|---|---|
| 클립보드 | 있음(41) · 탭 구분/CSV/SQL INSERT 선택 |
| 파일 | CSV/TSV/JSON/SQL INSERT/**XLSX**(자체 writer — zip + XML · 의존 0 지향 DR-3 · 셀 타입 숫자/날짜/문자 · 시트 이름 = 결과 탭 이름 · 상한 1,048,576행 안내) · 선택 행/열만 · 헤더 포함 · 인코딩(CJK `encoding_rs`) |
| **Excel 인스턴스**(Windows) | COM 자동화 `Excel.Application`(late binding `IDispatch` · `windows` crate = 드라이버 급 명시 예외로 원장 등재 · Excel 없으면 안내 + 파일 저장으로 폴백) · 새 통합 문서에 붙여 넣기(클립보드 경유 아님 · `Range.Value2` 2차원 배열 · 10만 행은 조각 전송) · 옵션: 헤더 굵게 · 열 폭 자동 · 표(ListObject)로 |
| 공통 | 진행 카드(실행 카드 스택 재사용) · 취소 · 큰 세트는 스트리밍(세그먼트 단위) · 설정 그룹 `export.*` |

## 3. 관통 규칙(30 §1-2 체크리스트에 더한다)

1. 객체를 다루는 새 기능은 **`ObjectRef`로 받고 `MetaStore`에서 읽고 `ObjectAction`으로 낸다** — 자기 조회·자기 메뉴를 만들지 않는다.
2. 결과를 다루는 새 기능은 **`View` 투영 또는 `ChangeSet` 위**에 놓고, 서버에 보내는 문장은 **`SqlGen` 한 곳**에서 만든다(41 키 규칙 · `Caps`).
3. 서버로 가는 길은 전부 `gate_open`(52) · PROD 확인 · 트랜잭션 UX(34) · 로그(48) · 상한(72) · 부하원(39) 등재.
4. 명령 id 규약: `obj.*` `grid.*` `export.*` · 팔레트/메뉴/키/우클릭이 같은 id · 설정 키는 `intel.*` `grid.*` `export.*` 그룹.
5. 실기 확인표(U-*)와 자동 점검(`win-func-check`) 시나리오를 기능마다 하나씩.

## 4. 할 일(순서 · TODO 등재)

| # | 항목 | 척추 | 선행 | 규모 |
|---|---|---|---|---|
| **T-177** | 개발 중 기능 점검·완성도(99차 U-81~U-96 실기 결과 반영 · 검색/이력/필터/아웃라인 마감) · **✗ 12-04 제외(TODO T-177 · 결함은 새 번호)** | — | — | 중 |
| **T-178** | **인텔리센스 완성**(76 §7 2차 = 시스템 객체 패키지 · 시그니처 · alias 자동 · JOIN/INSERT 생성 · 팝업 스크롤(71차 부품) · 디스크 캐시 · 워커) + `MetaStore` 확장(§1-2 타입/키/코멘트/시그니처) | 객체 | — | 중(D-447) · ✅ 11-04 종결 |
| **T-179** | 객체 정보 조회(`Session::describe` 포트 · `ObjectInfo` · **객체 정보 탭** · hover 카드 부품) | 객체 | T-178 메타 | 중 |
| **T-180** | 객체 탐색·바로가기(`resolver` · **Ctrl+클릭** · F4 · `obj.*` 액션 레지스트리 · 그리드 열 머리 → 객체 · FK 따라가기) | 객체 | T-179 | 중 |
| **T-181** | 그리드 필터 + 조회용 Query 복사(`Predicate` 투영 · 열 머리 깔때기 · 필터 줄 · `Requery` 합성) | 데이터 | — | 중 |
| **T-182** | 그리드 데이터 편집/추가/삭제(`ChangeSet` · 편집 가능 판정 · 인라인 편집 · `SqlGen` 미리보기 · 트랜잭션 적용 · 되돌리기) | 데이터 | T-179 키 메타 · T-181 | 대 |
| **T-183** | 내보내기(파일 CSV/TSV/JSON/SQL/**XLSX** 자체 writer · **Excel 인스턴스** COM · 진행 카드 · 설정 `export.*`) | 데이터 | — | 중~대 |

결정 대기: **D-197** `ObjectRef`에 접속 좌표를 넣는 방식(북마크 69 §2-2 재사용 vs 세션 id) · **D-198** 편집 가능 판정에서 키 없는 테이블의 "전체 열 = 값" 허용 여부(기본 = 1행 확인 뒤 허용) · **D-199** Excel COM을 위한 `windows` crate 도입(명시 예외 원장 · Windows 전용 feature · 없으면 파일 폴백) · **D-200** XLSX writer 자체 구현(zip deflate 포함 · 의존 0) vs 외부 crate.
